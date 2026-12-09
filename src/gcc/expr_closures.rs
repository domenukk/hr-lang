//! Closure compilation (`\~/ ... /~\`), per-invocation bit-63 tagged heap capture environments,
//! read-only block-local return-type inference, and eager indirect function-pointer calls for GCC.

use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    sync::OnceLock,
};

use rustc_hash::FxHashMap;

use crate::{
    ast::{types::HrType, BinOp, Expr, FunctionDecl, Param, Pattern, Stmt, UnaryOp},
    error::HrError,
    gcc::{
        expr::{compile_expr, expr_err, infer_hr_type},
        expr_stdlib::{resolve_gcc_alias, unwrap_gcc_hr_type},
        ffi::{
            GccJitBinaryOp, GccJitComparison, GccJitContext, GccJitField, GccJitFunction,
            GccJitFunctionKind, GccJitLValue, GccJitLocation, GccJitRValue, GccJitType,
        },
        runtime::infer_runtime_return_type,
        GccCodegen, GccVal, GccValKind,
    },
    span::Span,
};

const RTLD_LAZY_FLAG: c_int = 0x00001;
const ENV_FALLBACK_FIELD_BYTES: i64 = 32;
const ENV_FALLBACK_HEADER_BYTES: i64 = 64;

#[link(name = "dl")]
extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlerror() -> *mut c_char;
}

type NewFnPtrTypeFn = unsafe extern "C" fn(
    *mut GccJitContext,
    *mut GccJitLocation,
    *mut GccJitType,
    c_int,
    *mut *mut GccJitType,
    c_int,
) -> *mut GccJitType;

type NewCallThroughPtrFn = unsafe extern "C" fn(
    *mut GccJitContext,
    *mut GccJitLocation,
    *mut GccJitRValue,
    c_int,
    *mut *mut GccJitRValue,
) -> *mut GccJitRValue;

struct GccIndirectCallSyms {
    new_fn_ptr_type: NewFnPtrTypeFn,
    new_call_through_ptr: NewCallThroughPtrFn,
}

static GCC_INDIRECT_SYMS: OnceLock<Result<GccIndirectCallSyms, String>> = OnceLock::new();

unsafe fn resolve_gcc_sym<T>(handle: *mut c_void, name: &str) -> Result<T, String> {
    let c_name = CString::new(name).map_err(|e| format!("invalid symbol {name}: {e}"))?;
    let sym = unsafe { dlsym(handle, c_name.as_ptr()) };
    if sym.is_null() {
        let err = unsafe { dlerror() };
        let detail = if err.is_null() {
            "symbol not found".to_string()
        } else {
            unsafe { CStr::from_ptr(err) }
                .to_string_lossy()
                .into_owned()
        };
        return Err(format!("missing libgccjit symbol '{name}': {detail}"));
    }
    Ok(unsafe { std::mem::transmute_copy(&sym) })
}

fn get_indirect_call_syms(loaded_path: &str) -> Result<&'static GccIndirectCallSyms, Vec<HrError>> {
    let res = GCC_INDIRECT_SYMS.get_or_init(|| unsafe {
        let c_path =
            CString::new(loaded_path).map_err(|e| format!("invalid libgccjit path: {e}"))?;
        let handle = dlopen(c_path.as_ptr(), RTLD_LAZY_FLAG);
        if handle.is_null() {
            return Err(format!(
                "dlopen('{loaded_path}') failed for indirect call symbols"
            ));
        }
        Ok(GccIndirectCallSyms {
            new_fn_ptr_type: resolve_gcc_sym(handle, "gcc_jit_context_new_function_ptr_type")?,
            new_call_through_ptr: resolve_gcc_sym(handle, "gcc_jit_context_new_call_through_ptr")?,
        })
    });
    match res {
        Ok(syms) => Ok(syms),
        Err(msg) => Err(expr_err(msg.clone())),
    }
}

/// Retained for signature compatibility with `stmt::compile_function_body_with_captures`.
pub(crate) struct GccClosureCapture {
    pub(crate) name: String,
    pub(crate) global_lval: *mut GccJitLValue,
    pub(crate) ty: *mut GccJitType,
    pub(crate) kind: GccValKind,
    pub(crate) hr_ty: HrType,
}

fn void_ptr_to_u64_i64(cg: &GccCodegen, void_ptr: *mut GccJitRValue) -> *mut GccJitRValue {
    let as_size_t = unsafe {
        (cg.lib.gcc_jit_context_new_bitcast)(cg.ctxt, std::ptr::null_mut(), void_ptr, cg.size_t_ty)
    };
    if cg.size_t_ty == cg.i64_ty {
        as_size_t
    } else {
        let as_u64 = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), as_size_t, cg.u64_ty)
        };
        unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), as_u64, cg.i64_ty)
        }
    }
}

fn i64_to_void_ptr(cg: &GccCodegen, addr_i64: *mut GccJitRValue) -> *mut GccJitRValue {
    let as_size_t = if cg.size_t_ty == cg.i64_ty {
        addr_i64
    } else {
        unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), addr_i64, cg.size_t_ty)
        }
    };
    unsafe {
        (cg.lib.gcc_jit_context_new_bitcast)(cg.ctxt, std::ptr::null_mut(), as_size_t, cg.ptr_ty)
    }
}

/// Casts a `*mut GccJitFunction` address into an untagged (`bit 63 = 0`) `i64` `GccVal`.
pub(crate) fn cast_gcc_fn_to_i64_val(
    cg: &GccCodegen,
    func_ptr: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let fn_addr = cg.function_get_address(func_ptr)?;
    let void_ptr = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), fn_addr, cg.ptr_ty)
    };
    Ok(GccVal {
        rval: void_ptr_to_u64_i64(cg, void_ptr),
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}

fn bind_pat_ro(
    cg: &GccCodegen,
    pat: &Pattern,
    scrut_ty: Option<&HrType>,
    locals: &mut FxHashMap<String, HrType>,
) {
    crate::gcc::side_quest::bind_gcc_pattern_hr_types_ro(cg, pat, scrut_ty, locals);
}

fn record_stmt_decl_ro(cg: &GccCodegen, stmt: &Stmt, locals: &mut FxHashMap<String, HrType>) {
    match stmt {
        Stmt::Destructure {
            pattern,
            ty,
            value,
            is_mutable,
            span,
        } => {
            for s in crate::middle::lower_destructure_stmt(pattern, ty, value, *is_mutable, *span) {
                record_stmt_decl_ro(cg, &s, locals);
            }
        }
        Stmt::VarDecl {
            name, ty, value, ..
        } => {
            let inf = infer_closure_expr_ro(cg, value, locals);
            let eff = match (ty, inf) {
                (Some(t), Some(i)) if *t == HrType::Int => Some(i),
                (Some(t), _) => Some(resolve_gcc_alias(cg, t.clone())),
                (None, i) => i,
            };
            if let Some(et) = eff {
                locals.insert(name.clone(), et);
            }
        }
        Stmt::ConstDecl { name, ty, .. } => {
            locals.insert(name.clone(), resolve_gcc_alias(cg, ty.clone()));
        }
        Stmt::ReadIn { target, .. } => {
            locals.insert(target.clone(), HrType::Str);
        }
        _ => {}
    }
}

fn find_gcc_nested_return_type(
    cg: &GccCodegen,
    stmts: &[Stmt],
    locals: &mut FxHashMap<String, HrType>,
) -> Option<HrType> {
    for stmt in stmts {
        record_stmt_decl_ro(cg, stmt, locals);
        let found = match stmt {
            Stmt::Return {
                value: Some(val), ..
            } => infer_closure_expr_ro(cg, val, locals),
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => find_gcc_nested_return_type(cg, then_body, &mut locals.clone())
                .or_else(|| {
                    else_if_clauses
                        .iter()
                        .find_map(|(_, b)| find_gcc_nested_return_type(cg, b, &mut locals.clone()))
                })
                .or_else(|| {
                    else_body
                        .as_deref()
                        .and_then(|eb| find_gcc_nested_return_type(cg, eb, &mut locals.clone()))
                }),
            Stmt::Block { stmts: inner, .. }
            | Stmt::While { body: inner, .. }
            | Stmt::Loop { body: inner, .. } => {
                find_gcc_nested_return_type(cg, inner, &mut locals.clone())
            }
            Stmt::For {
                variable,
                iterable,
                body,
                ..
            } => {
                let mut fb = locals.clone();
                if let Some(HrType::Array(elem)) =
                    infer_closure_expr_ro(cg, iterable, locals).map(|t| unwrap_gcc_hr_type(cg, t))
                {
                    fb.insert(variable.clone(), resolve_gcc_alias(cg, *elem));
                } else {
                    fb.insert(variable.clone(), HrType::Int);
                }
                find_gcc_nested_return_type(cg, body, &mut fb)
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                let st = infer_closure_expr_ro(cg, scrutinee, locals);
                arms.iter().find_map(|arm| {
                    let mut ab = locals.clone();
                    bind_pat_ro(cg, &arm.pattern, st.as_ref(), &mut ab);
                    find_gcc_nested_return_type(cg, &arm.body, &mut ab)
                })
            }
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

fn infer_closure_stmts_tail_ro(
    cg: &GccCodegen,
    stmts: &[Stmt],
    locals: &mut FxHashMap<String, HrType>,
) -> Option<HrType> {
    let (last, prefix) = stmts.split_last()?;
    for s in prefix {
        record_stmt_decl_ro(cg, s, locals);
    }
    match last {
        Stmt::ExprStmt { expr, .. }
        | Stmt::Return {
            value: Some(expr), ..
        } => infer_closure_expr_ro(cg, expr, locals),
        Stmt::Block { stmts: inner, .. } => {
            infer_closure_stmts_tail_ro(cg, inner, &mut locals.clone())
        }
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body: Some(eb),
            ..
        } => infer_closure_stmts_tail_ro(cg, then_body, &mut locals.clone())
            .or_else(|| {
                else_if_clauses
                    .iter()
                    .find_map(|(_, b)| infer_closure_stmts_tail_ro(cg, b, &mut locals.clone()))
            })
            .or_else(|| infer_closure_stmts_tail_ro(cg, eb, &mut locals.clone())),
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            let st = infer_closure_expr_ro(cg, scrutinee, locals);
            arms.iter().find_map(|arm| {
                let mut ab = locals.clone();
                bind_pat_ro(cg, &arm.pattern, st.as_ref(), &mut ab);
                infer_closure_stmts_tail_ro(cg, &arm.body, &mut ab).filter(|t| *t != HrType::Void)
            })
        }
        _ => None,
    }
}

fn infer_closure_expr_ro(
    cg: &GccCodegen,
    expr: &Expr,
    locals: &FxHashMap<String, HrType>,
) -> Option<HrType> {
    match expr {
        Expr::Ident { name, .. } => {
            if let Some((ename, _, _)) = cg.find_variant(std::slice::from_ref(name)) {
                return Some(HrType::Named(ename));
            }
            locals
                .get(name)
                .cloned()
                .or_else(|| infer_hr_type(cg, expr))
        }
        Expr::SelfRef { .. } => locals
            .get(crate::middle::PARAM_SELF)
            .or_else(|| locals.get(crate::middle::PARAM_ME))
            .cloned()
            .or_else(|| infer_hr_type(cg, expr)),
        Expr::Cast { target_type, .. } => Some(resolve_gcc_alias(cg, target_type.clone())),
        Expr::Rebound { value, .. } => infer_closure_expr_ro(cg, value, locals),
        Expr::UnaryOp { op, operand, .. } => match op {
            UnaryOp::Not => Some(HrType::Bool),
            _ => infer_closure_expr_ro(cg, operand, locals),
        },
        Expr::Ref { value, .. } => Some(HrType::Ref(
            Box::new(infer_closure_expr_ro(cg, value, locals)?),
            None,
        )),
        Expr::RefMut { value, .. } => Some(HrType::RefMut(
            Box::new(infer_closure_expr_ro(cg, value, locals)?),
            None,
        )),
        Expr::Deref { value, .. } => {
            match resolve_gcc_alias(cg, infer_closure_expr_ro(cg, value, locals)?) {
                HrType::Ref(inner, _) | HrType::RefMut(inner, _) => {
                    Some(resolve_gcc_alias(cg, *inner))
                }
                other => Some(other),
            }
        }
        Expr::Some { value, .. } => Some(HrType::Option(Box::new(HrType::or_int(
            infer_closure_expr_ro(cg, value, locals),
        )))),
        Expr::Ok { value, .. } => Some(HrType::Result(
            Box::new(HrType::or_int(infer_closure_expr_ro(cg, value, locals))),
            Box::new(HrType::Str),
        )),
        Expr::Err { value, .. } => Some(HrType::Result(
            Box::new(HrType::Int),
            Box::new(HrType::or_str(infer_closure_expr_ro(cg, value, locals))),
        )),
        Expr::TryPropagate { value, .. } => {
            match resolve_gcc_alias(cg, infer_closure_expr_ro(cg, value, locals)?) {
                HrType::Option(inner) | HrType::Result(inner, _) => {
                    Some(resolve_gcc_alias(cg, *inner))
                }
                HrType::Generic(g, args) if g == "Option" || g == "Result" => {
                    args.first().cloned().map(|a| resolve_gcc_alias(cg, a))
                }
                _ => None,
            }
        }
        Expr::FieldAccess { object, field, .. } => {
            let base = unwrap_gcc_hr_type(cg, infer_closure_expr_ro(cg, object, locals)?);
            match base {
                HrType::Tuple(elems) => match field.parse::<usize>() {
                    Ok(i) => elems.get(i).cloned(),
                    Err(_non_numeric) => None,
                },
                HrType::Named(sname) => cg
                    .lookup_struct_name(&sname)
                    .and_then(|q| cg.struct_field_types.get(&q))
                    .and_then(|m| m.get(field).cloned()),
                _ => None,
            }
        }
        Expr::Index { object, index, .. } => {
            match unwrap_gcc_hr_type(cg, infer_closure_expr_ro(cg, object, locals)?) {
                HrType::Array(elem) => Some(resolve_gcc_alias(cg, *elem)),
                HrType::HashMap(_, val) => Some(resolve_gcc_alias(cg, *val)),
                HrType::Tuple(elems) => crate::middle::eval_const_int(index)
                    .filter(|&i| i >= 0)
                    .and_then(|i| elems.get(i as usize).cloned())
                    .map(|t| resolve_gcc_alias(cg, t)),
                HrType::Str => Some(HrType::Char),
                _ => None,
            }
        }
        Expr::TupleLit { elements, .. } => Some(HrType::Tuple(
            elements
                .iter()
                .map(|e| HrType::or_int(infer_closure_expr_ro(cg, e, locals)))
                .collect(),
        )),
        Expr::ArrayLit { elements, .. } => match elements.first() {
            Some(first) => Some(HrType::Array(Box::new(infer_closure_expr_ro(
                cg, first, locals,
            )?))),
            None => Some(HrType::Array(Box::new(HrType::Int))),
        },
        Expr::Loot { handle, .. } => {
            match infer_closure_expr_ro(cg, handle, locals).map(|t| resolve_gcc_alias(cg, t)) {
                Some(HrType::Generic(ref n, ref args)) if n == "Task" && args.len() == 1 => {
                    Some(resolve_gcc_alias(cg, args[0].clone()))
                }
                _ => Some(HrType::Int),
            }
        }
        Expr::Call { callee, .. } => {
            if let Expr::Ident { name, .. } = callee.as_ref() {
                if let Some((ename, _, _)) = cg.find_variant(std::slice::from_ref(name)) {
                    return Some(HrType::Named(ename));
                }
                if let Some(HrType::Function(_, ret_ty)) =
                    locals.get(name).cloned().map(|t| resolve_gcc_alias(cg, t))
                {
                    return Some(resolve_gcc_alias(cg, *ret_ty));
                }
                let resolved = cg
                    .resolve_function_name(name, &cg.current_namespace)
                    .unwrap_or_else(|| name.clone());
                if let Some(ret) = cg
                    .function_return_types
                    .get(&resolved)
                    .cloned()
                    .or_else(|| infer_runtime_return_type(&resolved))
                {
                    return Some(ret);
                }
            }
            match infer_closure_expr_ro(cg, callee, locals).map(|t| resolve_gcc_alias(cg, t)) {
                Some(HrType::Function(_, ret_ty)) => Some(resolve_gcc_alias(cg, *ret_ty)),
                _ => infer_hr_type(cg, expr),
            }
        }
        Expr::MethodCall {
            receiver, method, ..
        } => match unwrap_gcc_hr_type(cg, infer_closure_expr_ro(cg, receiver, locals)?) {
            HrType::Str => match method.as_str() {
                "split" | "chars" => Some(HrType::Array(Box::new(HrType::Str))),
                "len" | "index_of" | "char_code_at" => Some(HrType::Int),
                "contains" | "starts_with" | "ends_with" | "is_empty" => Some(HrType::Bool),
                _ => Some(HrType::Str),
            },
            HrType::Array(elem) => match method.as_str() {
                "len" => Some(HrType::Int),
                "contains" | "is_empty" => Some(HrType::Bool),
                "join" => Some(HrType::Str),
                "clear" => Some(HrType::Void),
                _ => Some(HrType::Array(elem)),
            },
            HrType::HashMap(k_ty, v_ty) => match method.as_str() {
                "len" => Some(HrType::Int),
                "contains" | "is_empty" => Some(HrType::Bool),
                "get" => Some(HrType::Option(Box::new(resolve_gcc_alias(cg, *v_ty)))),
                "keys" => Some(HrType::Array(Box::new(resolve_gcc_alias(cg, *k_ty)))),
                "values" => Some(HrType::Array(Box::new(resolve_gcc_alias(cg, *v_ty)))),
                _ => Some(HrType::Void),
            },
            HrType::Named(ref sname) => cg
                .function_return_types
                .get(&format!("{sname}_{method}"))
                .cloned(),
            _ => None,
        },
        Expr::BinaryOp {
            left, op, right, ..
        } => match op {
            BinOp::Concat => Some(HrType::Str),
            BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Gt
            | BinOp::Le
            | BinOp::Ge
            | BinOp::And
            | BinOp::Or => Some(HrType::Bool),
            _ => {
                let lt = infer_closure_expr_ro(cg, left, locals);
                let rt = infer_closure_expr_ro(cg, right, locals);
                if matches!(lt, Some(HrType::Float)) || matches!(rt, Some(HrType::Float)) {
                    Some(HrType::Float)
                } else if matches!(lt, Some(HrType::Str)) || matches!(rt, Some(HrType::Str)) {
                    Some(HrType::Str)
                } else {
                    Some(HrType::Int)
                }
            }
        },
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => infer_closure_stmts_tail_ro(cg, then_body, &mut locals.clone())
            .or_else(|| infer_closure_stmts_tail_ro(cg, else_body, &mut locals.clone())),
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            let st = infer_closure_expr_ro(cg, scrutinee, locals);
            arms.iter().find_map(|arm| {
                let mut ab = locals.clone();
                bind_pat_ro(cg, &arm.pattern, st.as_ref(), &mut ab);
                infer_closure_stmts_tail_ro(cg, &arm.body, &mut ab).filter(|t| *t != HrType::Void)
            })
        }
        Expr::Closure { params, body, .. } => {
            let mut sub = cg.local_hr_types.clone();
            sub.extend(locals.iter().map(|(k, v)| (k.clone(), v.clone())));
            Some(infer_gcc_closure_with_scope(
                cg,
                params,
                Some(body),
                None,
                &sub,
            ))
        }
        Expr::Lambda { params, body, .. } => {
            let mut sub = cg.local_hr_types.clone();
            sub.extend(locals.iter().map(|(k, v)| (k.clone(), v.clone())));
            Some(infer_gcc_closure_with_scope(
                cg,
                params,
                None,
                Some(body),
                &sub,
            ))
        }
        _ => infer_hr_type(cg, expr),
    }
}

fn infer_gcc_closure_with_scope(
    cg: &GccCodegen,
    params: &[Param],
    body_expr: Option<&Expr>,
    body_stmts: Option<&[Stmt]>,
    base_scope: &FxHashMap<String, HrType>,
) -> HrType {
    let (body_expr, body_stmts) =
        crate::middle::ghosting::unwrap_closure_block_body(body_expr, body_stmts);
    let param_types: Vec<HrType> = params
        .iter()
        .map(|p| resolve_gcc_alias(cg, p.ty.clone()))
        .collect();
    let mut scoped_types = base_scope.clone();
    for (p, pty) in params.iter().zip(param_types.iter()) {
        scoped_types.insert(p.name.clone(), pty.clone());
    }
    let ret_ty = match (body_expr, body_stmts) {
        (Some(expr), _) => HrType::or_void(infer_closure_expr_ro(cg, expr, &scoped_types)),
        (None, Some(stmts)) => HrType::or_void(
            find_gcc_nested_return_type(cg, stmts, &mut scoped_types.clone())
                .or_else(|| infer_closure_stmts_tail_ro(cg, stmts, &mut scoped_types)),
        ),
        (None, None) => HrType::Void,
    };
    HrType::Function(param_types, Box::new(ret_ty))
}

/// Infers `HrType::Function(params, ret)` for a closure or lambda without mutating `&GccCodegen`.
pub(crate) fn infer_gcc_closure_fn_type(
    cg: &GccCodegen,
    params: &[Param],
    body_expr: Option<&Expr>,
    body_stmts: Option<&[Stmt]>,
) -> HrType {
    infer_gcc_closure_with_scope(cg, params, body_expr, body_stmts, &cg.local_hr_types)
}

fn cast_gcc_if_needed(
    cg: &GccCodegen,
    rval: *mut GccJitRValue,
    target_ty: *mut GccJitType,
) -> *mut GccJitRValue {
    let cur_ty = unsafe { (cg.lib.gcc_jit_rvalue_get_type)(rval) };
    if cur_ty == target_ty {
        rval
    } else {
        unsafe { (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), rval, target_ty) }
    }
}

fn deref_gcc_field(
    cg: &GccCodegen,
    struct_ptr: *mut GccJitRValue,
    field: *mut GccJitField,
) -> *mut GccJitLValue {
    unsafe { (cg.lib.gcc_jit_rvalue_dereference_field)(struct_ptr, std::ptr::null_mut(), field) }
}

fn alloc_gcc_env_bytes(
    cg: &GccCodegen,
    env_struct_ty: *mut GccJitType,
    num_fields: usize,
) -> Result<*mut GccJitRValue, Vec<HrError>> {
    let fallback = (num_fields as i64) * ENV_FALLBACK_FIELD_BYTES + ENV_FALLBACK_HEADER_BYTES;
    let raw_sz = match cg.lib.gcc_jit_context_new_sizeof {
        Some(new_sizeof) => unsafe { new_sizeof(cg.ctxt, env_struct_ty) },
        None => cg.const_i64(fallback),
    };
    if cg.functions.contains_key("__hr_checked_malloc") {
        cg.emit_call(
            "__hr_checked_malloc",
            &[cast_gcc_if_needed(cg, raw_sz, cg.size_t_ty)],
        )
    } else {
        cg.emit_call("malloc", &[cast_gcc_if_needed(cg, raw_sz, cg.i64_ty)])
    }
}

/// Compiles a closure or lambda (`\~/ |...| => ... /~\`), allocating a bit-63 tagged heap capture
/// record (`{ fn_ptr, cap_0, ... }`) whenever free outer local variables are captured.
pub(crate) fn compile_closure(
    cg: &mut GccCodegen,
    params: &[Param],
    body_expr: Option<&Expr>,
    body_stmts: Option<&[Stmt]>,
    span: Span,
    caller_func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let (body_expr, body_stmts) =
        crate::middle::ghosting::unwrap_closure_block_body(body_expr, body_stmts);
    let fn_name = cg.unique_name("hr_closure_anon");
    let ret_hr = match infer_gcc_closure_fn_type(cg, params, body_expr, body_stmts) {
        HrType::Function(_, r) => *r,
        _ => HrType::Void,
    };

    let free_names = crate::middle::ghosting::collect_closure_free_var_names(
        params, body_expr, body_stmts, &cg.enums,
    );
    let bool_ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(cg.bool_ty) };
    type GccCapEntry = (
        String,
        *mut GccJitLValue,
        *mut GccJitType,
        GccValKind,
        HrType,
        Option<*mut GccJitLValue>,
    );
    let mut cap_entries: Vec<GccCapEntry> = Vec::new();
    for cap_name in &free_names {
        let resolved = cg.resolve_var_name(cap_name);
        let Some(&outer_lval) = cg.locals.get(&resolved) else {
            continue;
        };
        let (cap_ty, cap_kind) = match cg.local_types.get(&resolved).cloned() {
            Some(pair) => pair,
            None => (cg.i64_ty, GccValKind::Int),
        };
        let cap_hr_ty = HrType::or_int(cg.local_hr_types.get(&resolved).cloned());
        let resolved_hr = resolve_gcc_alias(cg, cap_hr_ty.clone());
        let outer_flag = if matches!(
            resolved_hr,
            HrType::Str | HrType::Array(_) | HrType::HashMap(_, _)
        ) {
            None
        } else {
            cg.baggage_flags.get(&resolved).copied()
        };
        cap_entries.push((
            cap_name.clone(),
            outer_lval,
            cap_ty,
            cap_kind,
            cap_hr_ty,
            outer_flag,
        ));
    }

    let ret_type_decl = if ret_hr == HrType::Bool {
        Some(HrType::Int)
    } else {
        Some(ret_hr.clone())
    };
    let body = match (body_expr, body_stmts) {
        (Some(expr), _) => vec![Stmt::Return {
            value: Some(expr.clone()),
            span,
        }],
        (None, Some(stmts)) => {
            if matches!(ret_hr, HrType::Void) {
                stmts.to_vec()
            } else {
                crate::middle::rewrite_tail_stmt_to_return(stmts)
            }
        }
        (None, None) => Vec::new(),
    };
    let synth_decl = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: true,
        is_plz_follow: false,
        name: fn_name.clone(),
        type_params: Vec::new(),
        lifetime_params: Vec::new(),
        params: params.to_vec(),
        return_type: ret_type_decl.clone(),
        where_clauses: Vec::new(),
        body,
        is_public: false,
        span,
    };

    if cap_entries.is_empty() {
        crate::gcc::stmt::register_function_with_name(cg, &synth_decl, &fn_name)?;
        crate::gcc::stmt::compile_function_body_with_name(cg, &synth_decl, &fn_name)?;
        let func_ptr = *cg.functions.get(&fn_name).unwrap();
        return cast_gcc_fn_to_i64_val(cg, func_ptr);
    }

    // Define `struct __HrClosureEnv_<fn_name> { void* fn_ptr, cap_0, [flag_0], ... }`.
    let fn_field_c = cg.c_str("fn_ptr");
    let fn_field = unsafe {
        (cg.lib.gcc_jit_context_new_field)(
            cg.ctxt,
            std::ptr::null_mut(),
            cg.ptr_ty,
            fn_field_c.as_ptr(),
        )
    };
    let mut env_fields: Vec<*mut GccJitField> = vec![fn_field];
    let mut cap_field_indices: Vec<(usize, Option<usize>)> = Vec::with_capacity(cap_entries.len());
    for (idx, (_, _, cap_ty, _, _, outer_flag)) in cap_entries.iter().enumerate() {
        let f_c = cg.c_str(&format!("cap_{idx}"));
        let val_f = unsafe {
            (cg.lib.gcc_jit_context_new_field)(cg.ctxt, std::ptr::null_mut(), *cap_ty, f_c.as_ptr())
        };
        let val_idx = env_fields.len();
        env_fields.push(val_f);
        let flag_idx = outer_flag.map(|_| {
            let fl_c = cg.c_str(&format!("cap_flag_{idx}"));
            let fl_f = unsafe {
                (cg.lib.gcc_jit_context_new_field)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    bool_ptr_ty,
                    fl_c.as_ptr(),
                )
            };
            let fi = env_fields.len();
            env_fields.push(fl_f);
            fi
        });
        cap_field_indices.push((val_idx, flag_idx));
    }
    let env_struct_c = cg.c_str(&format!("__HrClosureEnv_{fn_name}"));
    let env_struct = unsafe {
        (cg.lib.gcc_jit_context_new_struct_type)(
            cg.ctxt,
            std::ptr::null_mut(),
            env_struct_c.as_ptr(),
            env_fields.len() as c_int,
            env_fields.as_mut_ptr(),
        )
    };
    let env_struct_ty = unsafe { (cg.lib.gcc_jit_struct_as_type)(env_struct) };
    let env_struct_ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(env_struct_ty) };

    let effective_ret_hr = HrType::or_void(ret_type_decl.clone());
    // Widen `Bool` fat-closure return type to `i64` to match LLVM and `handles_ext::hr_array_filter`
    // (avoids 1-byte `AL` vs 64-bit `RAX` ABI UB across indirect calls).
    let (ret_gcc_ty, ret_kind) = match &ret_type_decl {
        Some(HrType::Bool) => (cg.i64_ty, GccValKind::Int),
        Some(ty) if *ty != HrType::Void => cg.hr_type_to_gcc(ty),
        _ => (cg.i64_ty, GccValKind::Int),
    };
    let mut entry_params = Vec::with_capacity(1 + params.len());
    entry_params.push(cg.new_param(cg.ptr_ty, "__env_ptr"));
    for p in params {
        let (pty, _) = cg.hr_type_to_gcc(&p.ty);
        entry_params.push(cg.new_param(pty, &p.name));
    }
    let entry_c = cg.c_str(&fn_name);
    let entry_fn = unsafe {
        (cg.lib.gcc_jit_context_new_function)(
            cg.ctxt,
            std::ptr::null_mut(),
            GccJitFunctionKind::Internal,
            ret_gcc_ty,
            entry_c.as_ptr(),
            entry_params.len() as c_int,
            entry_params.as_mut_ptr(),
            0,
        )
    };
    cg.functions.insert(fn_name.clone(), entry_fn);
    cg.function_return_types
        .insert(fn_name.clone(), effective_ret_hr.clone());

    let prev_locals = std::mem::take(&mut cg.locals);
    let prev_local_types = std::mem::take(&mut cg.local_types);
    let prev_local_hr_types = cg.local_hr_types.clone();
    let prev_baggage = std::mem::take(&mut cg.baggage_flags);
    let prev_cond_ghosted = std::mem::replace(
        &mut cg.cond_ghosted_vars,
        crate::middle::analyze_function_ghosting_with_enums(&synth_decl, &cg.enums),
    );
    let prev_closure_caps = std::mem::replace(
        &mut cg.closure_captured_vars,
        crate::middle::ghosting::collect_stmts_closure_captured_names(&synth_decl.body, &cg.enums),
    );
    let prev_scope_stack = std::mem::replace(&mut cg.scope_stack, vec![Vec::new()]);
    let prev_shadow_stack = std::mem::replace(&mut cg.shadow_stack, vec![Vec::new()]);
    let prev_ownership = std::mem::take(&mut cg.static_ownership);
    let prev_loop_stack = std::mem::take(&mut cg.loop_stack);
    let prev_fn = cg.current_fn;
    let prev_bb = cg.current_block;
    let prev_term = cg.block_terminated;
    let prev_ret_ty = cg.current_fn_ret_ty.clone();
    let prev_fn_slob = cg.current_fn_slob.take();
    let prev_cached_slices = std::mem::take(&mut cg.cached_int_slices);
    let prev_loop_mut = std::mem::take(&mut cg.loop_mut_caches);

    cg.current_fn = Some(entry_fn);
    cg.current_fn_ret_ty = Some((ret_gcc_ty, ret_kind.clone(), effective_ret_hr));
    let entry_bb = cg.new_block(entry_fn, "entry");
    cg.position_at(entry_bb);

    let raw_env_rval = unsafe {
        (cg.lib.gcc_jit_param_as_rvalue)((cg.lib.gcc_jit_function_get_param)(entry_fn, 0))
    };
    let typed_env_ptr = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(
            cg.ctxt,
            std::ptr::null_mut(),
            raw_env_rval,
            env_struct_ptr_ty,
        )
    };
    for ((cap_name, _, cap_ty, cap_kind, cap_hr_ty, _), &(val_idx, flag_idx)) in
        cap_entries.iter().zip(cap_field_indices.iter())
    {
        let f_lval = deref_gcc_field(cg, typed_env_ptr, env_fields[val_idx]);
        let cap_local = cg.new_local(entry_fn, *cap_ty, cap_name);
        cg.emit_assign(cap_local, cg.lvalue_as_rvalue(f_lval));
        cg.record_scoped_binding(
            cap_name.clone(),
            cap_local,
            (*cap_ty, cap_kind.clone()),
            Some(cap_hr_ty.clone()),
            crate::middle::OwnershipState::Borrowed,
            false,
        );
        if let Some(fi) = flag_idx {
            let fl_field = deref_gcc_field(cg, typed_env_ptr, env_fields[fi]);
            let fl_ptr_local =
                cg.new_local(entry_fn, bool_ptr_ty, &format!("{cap_name}_outer_flag_ptr"));
            cg.emit_assign(fl_ptr_local, cg.lvalue_as_rvalue(fl_field));
            let deref_flag = unsafe {
                (cg.lib.gcc_jit_rvalue_dereference)(
                    cg.lvalue_as_rvalue(fl_ptr_local),
                    std::ptr::null_mut(),
                )
            };
            cg.baggage_flags.insert(cap_name.clone(), deref_flag);
        }
    }

    for (i, param) in params.iter().enumerate() {
        let (pty, pkind) = cg.hr_type_to_gcc(&param.ty);
        let p_rval = unsafe {
            (cg.lib.gcc_jit_param_as_rvalue)((cg.lib.gcc_jit_function_get_param)(
                entry_fn,
                (i + 1) as c_int,
            ))
        };
        let p_local = cg.new_local(entry_fn, pty, &param.name);
        cg.emit_assign(p_local, p_rval);
        let resolved_pty = resolve_gcc_alias(cg, param.ty.clone());
        let owns_param = matches!(&resolved_pty, HrType::Named(s) if cg.crashout_types.contains(s));
        cg.record_scoped_binding(
            param.name.clone(),
            p_local,
            (pty, pkind),
            Some(param.ty.clone()),
            if owns_param {
                crate::middle::OwnershipState::Owned
            } else {
                crate::middle::OwnershipState::Ghosted
            },
            owns_param,
        );
        if cg.cond_ghosted_vars.contains(&param.name) {
            let fl = crate::gcc::stmt::alloc_gcc_baggage_flag(
                cg,
                entry_fn,
                &param.name,
                cg.const_bool(owns_param),
            );
            cg.baggage_flags.insert(param.name.clone(), fl);
        }
    }

    for stmt in &synth_decl.body {
        if cg.block_terminated {
            break;
        }
        crate::gcc::stmt::compile_stmt(cg, stmt, entry_fn)?;
    }
    if !cg.block_terminated {
        for scope in cg.scope_stack.clone().iter().rev() {
            crate::gcc::stmt::emit_cleanups(cg, scope, entry_fn)?;
        }
        cg.emit_return(cg.default_rvalue_for_type(ret_gcc_ty, &ret_kind));
    }

    cg.locals = prev_locals;
    cg.local_types = prev_local_types;
    cg.local_hr_types = prev_local_hr_types;
    cg.baggage_flags = prev_baggage;
    cg.cond_ghosted_vars = prev_cond_ghosted;
    cg.closure_captured_vars = prev_closure_caps;
    cg.scope_stack = prev_scope_stack;
    cg.shadow_stack = prev_shadow_stack;
    cg.static_ownership = prev_ownership;
    cg.loop_stack = prev_loop_stack;
    cg.current_fn = prev_fn;
    cg.current_block = prev_bb;
    cg.block_terminated = prev_term;
    cg.current_fn_ret_ty = prev_ret_ty;
    cg.current_fn_slob = prev_fn_slob;
    cg.cached_int_slices = prev_cached_slices;
    cg.loop_mut_caches = prev_loop_mut;

    // Allocate & populate the heap closure record in `caller_func`, then set bit 63.
    let raw_rec_ptr = alloc_gcc_env_bytes(cg, env_struct_ty, env_fields.len())?;
    let rec_local = cg.new_local(caller_func, env_struct_ptr_ty, &cg.unique_name("cl_env"));
    let casted_rec = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(
            cg.ctxt,
            std::ptr::null_mut(),
            raw_rec_ptr,
            env_struct_ptr_ty,
        )
    };
    cg.emit_assign(rec_local, casted_rec);
    let rec_rval = cg.lvalue_as_rvalue(rec_local);

    let entry_fn_addr = cg.function_get_address(entry_fn)?;
    let entry_void_ptr = cast_gcc_if_needed(cg, entry_fn_addr, cg.ptr_ty);
    cg.emit_assign(deref_gcc_field(cg, rec_rval, env_fields[0]), entry_void_ptr);

    for ((_, outer_lval, _, _, _, outer_flag), &(val_idx, flag_idx)) in
        cap_entries.iter().zip(cap_field_indices.iter())
    {
        cg.emit_assign(
            deref_gcc_field(cg, rec_rval, env_fields[val_idx]),
            cg.lvalue_as_rvalue(*outer_lval),
        );
        if let (Some(outer_fl), Some(fi)) = (outer_flag, flag_idx) {
            cg.emit_assign(
                deref_gcc_field(cg, rec_rval, env_fields[fi]),
                cg.lvalue_address(*outer_fl),
            );
        }
    }

    let rec_void_ptr = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), rec_rval, cg.ptr_ty)
    };
    let raw_i64 = void_ptr_to_u64_i64(cg, rec_void_ptr);
    let tagged_i64 = cg.new_binary_op(
        GccJitBinaryOp::BitwiseOr,
        cg.i64_ty,
        raw_i64,
        cg.const_i64(i64::MIN),
    );
    Ok(GccVal {
        rval: tagged_i64,
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}

/// Compiles an indirect call through a thin function pointer (`>= 0`) or bit-63 fat closure (`< 0`),
/// eagerly anchoring the call into a block-level local assignment so `Void` side effects execute.
pub(crate) fn compile_gcc_indirect_call(
    cg: &mut GccCodegen,
    callee: &Expr,
    args: &[Expr],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let syms = get_indirect_call_syms(&cg.lib.loaded_path)?;
    let callee_hr = infer_hr_type(cg, callee).map(|t| resolve_gcc_alias(cg, t));
    let (param_hr_tys, ret_hr_ty) = match callee_hr {
        Some(HrType::Function(ps, ret)) => (Some(ps), resolve_gcc_alias(cg, *ret)),
        _ => (None, HrType::Int),
    };

    let raw_callee = compile_expr(cg, callee, func)?;
    let callee_i64 = cg.coerce_to_i64(raw_callee);

    let mut param_gcc_tys = Vec::with_capacity(args.len());
    let mut raw_args = Vec::with_capacity(args.len());
    for (i, arg) in args.iter().enumerate() {
        let val = compile_expr(cg, arg, func)?;
        cg.check_and_emit_call_arg_ghosting(arg);
        let (expected_ty, expected_kind) = match param_hr_tys.as_ref().and_then(|ps| ps.get(i)) {
            Some(pty) => cg.hr_type_to_gcc(pty),
            None => (val.ty, val.kind.clone()),
        };
        raw_args.push(cg.coerce_to_type(val, expected_ty, &expected_kind));
        param_gcc_tys.push(expected_ty);
    }

    let (ret_gcc_ty, ret_kind) = match &ret_hr_ty {
        HrType::Void => (cg.i64_ty, GccValKind::Int),
        other => cg.hr_type_to_gcc(other),
    };
    let call_ret_gcc_ty = if matches!(ret_hr_ty, HrType::Bool | HrType::Void) {
        cg.i64_ty
    } else {
        ret_gcc_ty
    };
    let call_ret_kind = if matches!(ret_hr_ty, HrType::Bool | HrType::Void) {
        GccValKind::Int
    } else {
        ret_kind.clone()
    };

    let ind_res_local = cg.new_local(func, call_ret_gcc_ty, &cg.unique_name("ind_call_res"));
    cg.emit_assign(
        ind_res_local,
        cg.default_rvalue_for_type(call_ret_gcc_ty, &call_ret_kind),
    );

    let is_fat = cg.new_comparison(GccJitComparison::Lt, callee_i64, cg.const_i64(0));
    let fat_bb = cg.new_block(func, &cg.unique_name("ind_fat"));
    let thin_bb = cg.new_block(func, &cg.unique_name("ind_thin"));
    let merge_bb = cg.new_block(func, &cg.unique_name("ind_merge"));
    cg.emit_cond_br(is_fat, fat_bb, thin_bb);

    // Fat closure branch (`callee_i64 < 0`): unmask bit 63, load `fn_ptr` at offset 0, pass `rec_ptr`.
    cg.position_at(fat_bb);
    let unmasked = cg.new_binary_op(
        GccJitBinaryOp::BitwiseAnd,
        cg.i64_ty,
        callee_i64,
        cg.const_i64(i64::MAX),
    );
    let rec_void_ptr = i64_to_void_ptr(cg, unmasked);
    let void_ptr_ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(cg.ptr_ty) };
    let fn_slot_ptr = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(
            cg.ctxt,
            std::ptr::null_mut(),
            rec_void_ptr,
            void_ptr_ptr_ty,
        )
    };
    let fn_slot_lval =
        unsafe { (cg.lib.gcc_jit_rvalue_dereference)(fn_slot_ptr, std::ptr::null_mut()) };
    let fat_fn_void_ptr = cg.lvalue_as_rvalue(fn_slot_lval);

    let mut fat_param_tys = Vec::with_capacity(1 + param_gcc_tys.len());
    fat_param_tys.push(cg.ptr_ty);
    fat_param_tys.extend_from_slice(&param_gcc_tys);
    let fat_fn_ptr_ty = unsafe {
        (syms.new_fn_ptr_type)(
            cg.ctxt,
            std::ptr::null_mut(),
            call_ret_gcc_ty,
            fat_param_tys.len() as c_int,
            fat_param_tys.as_mut_ptr(),
            0,
        )
    };
    let fat_fn_ptr = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(
            cg.ctxt,
            std::ptr::null_mut(),
            fat_fn_void_ptr,
            fat_fn_ptr_ty,
        )
    };
    let mut fat_args = Vec::with_capacity(1 + raw_args.len());
    fat_args.push(rec_void_ptr);
    fat_args.extend_from_slice(&raw_args);
    let fat_call_rval = unsafe {
        (syms.new_call_through_ptr)(
            cg.ctxt,
            std::ptr::null_mut(),
            fat_fn_ptr,
            fat_args.len() as c_int,
            fat_args.as_mut_ptr(),
        )
    };
    cg.emit_assign(ind_res_local, fat_call_rval);
    cg.emit_jump(merge_bb);

    // Thin function-pointer branch (`callee_i64 >= 0`): direct C ABI call without `__env_ptr`.
    cg.position_at(thin_bb);
    let thin_fn_ptr_ty = unsafe {
        (syms.new_fn_ptr_type)(
            cg.ctxt,
            std::ptr::null_mut(),
            call_ret_gcc_ty,
            param_gcc_tys.len() as c_int,
            if param_gcc_tys.is_empty() {
                std::ptr::null_mut()
            } else {
                param_gcc_tys.as_mut_ptr()
            },
            0,
        )
    };
    let thin_void_ptr = i64_to_void_ptr(cg, callee_i64);
    let thin_fn_ptr = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(
            cg.ctxt,
            std::ptr::null_mut(),
            thin_void_ptr,
            thin_fn_ptr_ty,
        )
    };
    let thin_call_rval = unsafe {
        (syms.new_call_through_ptr)(
            cg.ctxt,
            std::ptr::null_mut(),
            thin_fn_ptr,
            raw_args.len() as c_int,
            if raw_args.is_empty() {
                std::ptr::null_mut()
            } else {
                raw_args.as_mut_ptr()
            },
        )
    };
    cg.emit_assign(ind_res_local, thin_call_rval);
    cg.emit_jump(merge_bb);

    cg.position_at(merge_bb);
    let merged_rval = cg.lvalue_as_rvalue(ind_res_local);
    if ret_hr_ty == HrType::Bool {
        let bit0 = cg.new_binary_op(
            GccJitBinaryOp::BitwiseAnd,
            cg.i64_ty,
            merged_rval,
            cg.const_i64(1),
        );
        let b_rval = cg.new_comparison(GccJitComparison::Ne, bit0, cg.const_i64(0));
        return Ok(GccVal {
            rval: b_rval,
            ty: cg.bool_ty,
            kind: GccValKind::Bool,
        });
    }
    Ok(GccVal {
        rval: merged_rval,
        ty: ret_gcc_ty,
        kind: ret_kind,
    })
}
