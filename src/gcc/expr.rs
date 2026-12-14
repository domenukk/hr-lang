//! Expression code generation for the GCC (`libgccjit`) frontend.

pub(crate) use crate::gcc::expr_calls::{
    compile_array_lit, compile_call, compile_field_access, compile_hashmap_lit, compile_index,
    compile_length, compile_method_call, compile_struct_lit, compile_tuple_lit, resolve_lvalue,
};
use crate::{
    ast::{types::HrType, BinOp, Expr, UnaryOp},
    error::{ErrorKind, HrError},
    gcc::{
        expr_stdlib::{resolve_gcc_alias, unwrap_gcc_hr_type},
        ffi::{
            GccJitBinaryOp, GccJitComparison, GccJitFunction, GccJitRValue, GccJitType,
            GccJitUnaryOp,
        },
        runtime::infer_runtime_return_type,
        stmt::{compile_match, compile_try_propagate},
        GccCodegen, GccVal, GccValKind,
    },
};

#[inline]
fn mk_val(rval: *mut GccJitRValue, ty: *mut GccJitType, kind: GccValKind) -> GccVal {
    GccVal { rval, ty, kind }
}

pub(crate) fn expr_err(msg: String) -> Vec<HrError> {
    vec![HrError::new(ErrorKind::Io, msg, None)]
}

/// Compiles an expression with an optional expected target `HrType` (for empty `[]` literals).
pub(crate) fn compile_expr_with_expected(
    cg: &mut GccCodegen,
    expr: &Expr,
    expected_ty: Option<&HrType>,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    if let Expr::ArrayLit { elements, .. } = expr {
        return compile_array_lit(cg, elements, expected_ty, func);
    }
    if let Expr::Loot { handle, .. } = expr {
        return crate::gcc::side_quest::compile_loot_with_expected(cg, handle, expected_ty, func);
    }
    compile_expr(cg, expr, func)
}

/// Compiles an expression and returns a typed [`GccVal`].
pub(crate) fn compile_expr(
    cg: &mut GccCodegen,
    expr: &Expr,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    match expr {
        Expr::IntLit { value, .. } => Ok(mk_val(cg.const_i64(*value), cg.i64_ty, GccValKind::Int)),
        Expr::CharLit { value, .. } => Ok(mk_val(
            cg.const_i64(*value as i64),
            cg.i64_ty,
            GccValKind::Int,
        )),
        Expr::FloatLit { value, .. } => {
            let f: f64 = value
                .parse()
                .map_err(|e| expr_err(format!("Invalid float literal '{value}': {e}")))?;
            Ok(mk_val(cg.const_f64(f), cg.f64_ty, GccValKind::Float))
        }
        Expr::BoolLit { value, .. } => {
            Ok(mk_val(cg.const_bool(*value), cg.bool_ty, GccValKind::Bool))
        }
        Expr::StringLit { value, .. } => Ok(mk_val(
            cg.const_str(value),
            cg.const_char_ptr_ty,
            GccValKind::Str,
        )),
        Expr::TemplateLit { source, .. } => Ok(mk_val(
            cg.const_str(source),
            cg.const_char_ptr_ty,
            GccValKind::Str,
        )),
        Expr::StringInterpolation { parts, .. } => {
            crate::gcc::expr_stdlib::compile_gcc_string_interpolation(cg, parts, func)
        }
        Expr::Ident { name, .. } => {
            if !cg.locals.contains_key(name) {
                if let Some((ename, tag, _)) = cg.find_variant(std::slice::from_ref(name)) {
                    return Ok(cg.make_unit_enum_val(&ename, tag, func));
                }
            }
            compile_ident(cg, name)
        }
        Expr::SelfRef { .. } => compile_ident(cg, crate::middle::PARAM_SELF)
            .or_else(|_self_err| compile_ident(cg, crate::middle::PARAM_ME)),
        Expr::PathExpr { segments, .. } => {
            if let Some((ename, tag, _)) = cg.find_variant(segments) {
                Ok(cg.make_unit_enum_val(&ename, tag, func))
            } else if segments.len() == 1 {
                compile_ident(cg, &segments[0])
            } else {
                let resolved = cg
                    .resolve_path_alias(segments)
                    .unwrap_or_else(|| format!("hr_{}", segments.join("_")));
                compile_ident(cg, &resolved)
            }
        }
        Expr::BinaryOp {
            left, op, right, ..
        } => compile_binop(cg, left, *op, right, func),
        Expr::UnaryOp { op, operand, .. } => compile_unaryop(cg, *op, operand, func),
        Expr::Call {
            callee,
            args,
            labels,
            ..
        } => compile_call(cg, callee, args, labels, func),
        Expr::MethodCall {
            receiver,
            method,
            args,
            labels,
            ..
        } => compile_method_call(cg, receiver, method, args, labels, func),
        Expr::StructLit { name, fields, .. } => compile_struct_lit(cg, name, fields, func),
        Expr::HashMapLit { entries, .. } => compile_hashmap_lit(cg, entries, func),
        Expr::TupleLit { elements, .. } => compile_tuple_lit(cg, elements, func),
        Expr::FieldAccess { object, field, .. } => compile_field_access(cg, object, field, func),
        Expr::Index { object, index, .. } => compile_index(cg, object, index, func),
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } => {
            let (addr, kind) = match resolve_lvalue(cg, value, func) {
                Ok((lval, _, kind)) => (cg.lvalue_address(lval), kind),
                Err(_not_lval) => {
                    let val = compile_expr(cg, value, func)?;
                    let tmp = cg.new_local(func, val.ty, &cg.unique_name("ref_tmp"));
                    cg.emit_assign(tmp, val.rval);
                    (cg.lvalue_address(tmp), val.kind)
                }
            };
            let inner_struct = match kind {
                GccValKind::Struct(s) => Some(s),
                _ => None,
            };
            let ptr_ty = unsafe { (cg.lib.gcc_jit_rvalue_get_type)(addr) };
            Ok(mk_val(addr, ptr_ty, GccValKind::Ptr(inner_struct)))
        }
        Expr::Deref { .. } => {
            let (lval, ty, kind) = resolve_lvalue(cg, expr, func)?;
            Ok(mk_val(cg.lvalue_as_rvalue(lval), ty, kind))
        }
        Expr::Cast {
            value, target_type, ..
        } => compile_cast(cg, value, target_type, func),
        Expr::Rebound { value, .. } => compile_rebound(cg, value, func),
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => compile_if_expr(cg, condition, then_body, else_body, func),
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => compile_match(cg, scrutinee, arms, true, func),
        Expr::Ok { value, .. } | Expr::Some { value, .. } | Expr::Err { value, .. } => {
            let is_err = matches!(expr, Expr::Err { .. });
            let mut inner = compile_expr(cg, value, func)?;
            let is_str = inner.kind == GccValKind::Str;
            if is_str {
                if let Expr::Ident { name, .. } = value.as_ref() {
                    inner = cg.consume_gcc_str_as_owned(name, inner, func)?;
                } else if cg.functions.contains_key("hr_str_dup")
                    && !crate::gcc::expr_stdlib::gcc_expr_yields_fresh_temp_str(value)
                {
                    inner.rval = cg.emit_call("hr_str_dup", &[inner.rval])?;
                }
            } else {
                cg.check_and_emit_move_ghosting(value);
            }
            let tag = if is_err {
                0
            } else if is_str {
                2
            } else {
                1
            };
            let payload = crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, inner);
            Ok(cg.make_result_pair(cg.const_i64(tag), payload, func))
        }
        Expr::None { .. } => Ok(cg.make_result_pair(cg.const_i64(0), cg.const_i64(0), func)),
        Expr::TryPropagate { value, .. } => compile_try_propagate(cg, value, func),
        Expr::ArrayLit { elements, .. } => compile_array_lit(cg, elements, None, func),
        Expr::Length { value, .. } => compile_length(cg, value, func),
        Expr::Yeet {
            collection, value, ..
        } => {
            let coll_ty = infer_hr_type(cg, collection);
            let raw_arr = compile_expr(cg, collection, func)?;
            let arr = crate::gcc::expr_calls::deref_gcc_refs(cg, raw_arr, coll_ty.clone());
            let val = compile_expr(cg, value, func)?;
            let arr_i64 = cg.coerce_to_i64(arr);
            let elem_is_str = coll_ty.is_some_and(|ct| {
                matches!(
                    unwrap_gcc_hr_type(cg, ct),
                    HrType::Array(ref inner) if resolve_gcc_alias(cg, (**inner).clone()) == HrType::Str
                )
            });
            if elem_is_str || val.kind == GccValKind::Str {
                let s = cg.coerce_to_str_ptr(val)?;
                cg.emit_void_call("hr_array_push_str", &[arr_i64, s])?;
            } else {
                let v_i64 = crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, val);
                cg.check_and_emit_move_ghosting(value);
                if !crate::gcc::fast_array::try_emit_gcc_cached_int_push(
                    cg, collection, arr_i64, v_i64, func,
                )? {
                    cg.emit_void_call("hr_array_push_int", &[arr_i64, v_i64])?;
                }
            }
            Ok(cg.zero_val())
        }
        Expr::Withdraw { collection, .. } => {
            let coll_ty = infer_hr_type(cg, collection);
            let is_fast_int = crate::gcc::fast_array::is_gcc_static_int_array(cg, coll_ty.as_ref())
                && cg.functions.contains_key("hr_array_try_pop_int");
            let raw_arr = compile_expr(cg, collection, func)?;
            let arr = crate::gcc::expr_calls::deref_gcc_refs(cg, raw_arr, coll_ty);
            let arr_i64 = cg.coerce_to_i64(arr);
            if is_fast_int {
                crate::gcc::fast_array::emit_gcc_fast_try_pop_int(cg, arr_i64)
            } else {
                crate::gcc::expr_calls::emit_gcc_array_pop_option(cg, arr_i64, func)
            }
        }
        Expr::SideQuest { body, .. } => crate::gcc::side_quest::compile_side_quest(cg, body, func),
        Expr::Loot { handle, .. } => {
            crate::gcc::side_quest::compile_loot_with_expected(cg, handle, None, func)
        }
        Expr::Closure { params, body, span } => {
            crate::gcc::expr_closures::compile_closure(cg, params, Some(body), None, *span, func)
        }
        Expr::Lambda { params, body, span } => {
            crate::gcc::expr_closures::compile_closure(cg, params, None, Some(body), *span, func)
        }
        Expr::Range { start, end, .. } => {
            crate::gcc::stmt::compile_gcc_range_array(cg, start, end, false, func)
        }
        Expr::RangeInclusive { start, end, .. } => {
            crate::gcc::stmt::compile_gcc_range_array(cg, start, end, true, func)
        }
    }
}

fn compile_ident(cg: &mut GccCodegen, name: &str) -> Result<GccVal, Vec<HrError>> {
    let resolved = cg.resolve_var_name(name);
    if let Some(&local) = cg.locals.get(&resolved) {
        let (ty, kind) = match cg.local_types.get(&resolved).cloned() {
            Some(pair) => pair,
            None => (cg.i64_ty, GccValKind::Int),
        };
        return Ok(mk_val(cg.lvalue_as_rvalue(local), ty, kind));
    }
    if let Some(&val) = cg.global_const_ints.get(&resolved) {
        return Ok(mk_val(cg.const_i64(val), cg.i64_ty, GccValKind::Int));
    }
    if let Some(s) = cg.global_const_strs.get(&resolved).cloned() {
        return Ok(mk_val(
            cg.const_str(&s),
            cg.const_char_ptr_ty,
            GccValKind::Str,
        ));
    }
    if let Some(&glob) = cg.globals.get(&resolved) {
        let (ty, kind) = match cg.global_types.get(&resolved).cloned() {
            Some(pair) => pair,
            None => (cg.i64_ty, GccValKind::Int),
        };
        return Ok(mk_val(cg.lvalue_as_rvalue(glob), ty, kind));
    }
    let resolved_fn = cg
        .resolve_function_name(name, &cg.current_namespace)
        .unwrap_or_else(|| name.to_string());
    if let Some(&func_ptr) = cg.functions.get(&resolved_fn) {
        return crate::gcc::expr_closures::cast_gcc_fn_to_i64_val(cg, func_ptr);
    }
    Err(expr_err(format!(
        "Variable '{name}' not found in GCC scope"
    )))
}

fn compile_binop(
    cg: &mut GccCodegen,
    left: &Expr,
    op: BinOp,
    right: &Expr,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    if op == BinOp::Concat {
        let l = compile_expr(cg, left, func)?;
        let r = compile_expr(cg, right, func)?;
        let ls = cg.coerce_to_str_ptr(l)?;
        let rs = cg.coerce_to_str_ptr(r)?;
        let res = cg.emit_call("hr_str_concat", &[ls, rs])?;
        return Ok(GccVal {
            rval: res,
            ty: cg.const_char_ptr_ty,
            kind: GccValKind::Str,
        });
    }

    if op == BinOp::And {
        return compile_short_circuit(cg, left, right, true, func);
    }
    if op == BinOp::Or {
        return compile_short_circuit(cg, left, right, false, func);
    }

    let lhs_ty = infer_hr_type(cg, left);
    let rhs_ty = infer_hr_type(cg, right);
    let raw_lhs = compile_expr(cg, left, func)?;
    let raw_rhs = compile_expr(cg, right, func)?;
    let (lhs, rhs) = if matches!(op, BinOp::Eq | BinOp::Ne) {
        (
            crate::gcc::expr_calls::deref_gcc_refs(cg, raw_lhs, lhs_ty.clone()),
            crate::gcc::expr_calls::deref_gcc_refs(cg, raw_rhs, rhs_ty.clone()),
        )
    } else {
        (raw_lhs, raw_rhs)
    };

    if (op == BinOp::Eq || op == BinOp::Ne)
        && (lhs.kind == GccValKind::Str || rhs.kind == GccValKind::Str)
    {
        let ls = cg.coerce_to_str_ptr(lhs)?;
        let rs = cg.coerce_to_str_ptr(rhs)?;
        let eq_i64 = cg.emit_call("hr_str_eq", &[ls, rs])?;
        let cmp_op = if op == BinOp::Eq {
            GccJitComparison::Ne
        } else {
            GccJitComparison::Eq
        };
        let b_rval = cg.new_comparison(cmp_op, eq_i64, cg.const_i64(0));
        return Ok(GccVal {
            rval: b_rval,
            ty: cg.bool_ty,
            kind: GccValKind::Bool,
        });
    }

    if lhs.kind == GccValKind::Float || rhs.kind == GccValKind::Float {
        let lf = cg.coerce_to_f64(lhs);
        let rf = cg.coerce_to_f64(rhs);
        return match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let gop = match op {
                    BinOp::Add => GccJitBinaryOp::Plus,
                    BinOp::Sub => GccJitBinaryOp::Minus,
                    _ => GccJitBinaryOp::Mult,
                };
                Ok(GccVal {
                    rval: cg.new_binary_op(gop, cg.f64_ty, lf, rf),
                    ty: cg.f64_ty,
                    kind: GccValKind::Float,
                })
            }
            BinOp::Div | BinOp::Mod => crate::gcc::expr_calls::compile_checked_float_div_mod(
                cg,
                lf,
                rf,
                op == BinOp::Mod,
                func,
            ),
            BinOp::Pow => Ok(GccVal {
                rval: cg.emit_call("hr_math_pow_float", &[lf, rf])?,
                ty: cg.f64_ty,
                kind: GccValKind::Float,
            }),
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => Ok(GccVal {
                rval: cg.new_comparison(binop_to_gcc_cmp(op), lf, rf),
                ty: cg.bool_ty,
                kind: GccValKind::Bool,
            }),
            _ => Err(expr_err(format!("Unsupported float binary op: {op:?}"))),
        };
    }

    let li = cg.coerce_to_i64(lhs);
    let ri = cg.coerce_to_i64(rhs);

    if let Some(kind) = crate::gcc::sized_int::pick_gcc_sized_int_kind(cg, op, lhs_ty, rhs_ty) {
        return crate::gcc::sized_int::compile_gcc_sized_binop(cg, li, op, ri, kind, func);
    }

    match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => {
            let gop = match op {
                BinOp::Add => GccJitBinaryOp::Plus,
                BinOp::Sub => GccJitBinaryOp::Minus,
                BinOp::Mul => GccJitBinaryOp::Mult,
                BinOp::BitAnd => GccJitBinaryOp::BitwiseAnd,
                BinOp::BitOr => GccJitBinaryOp::BitwiseOr,
                _ => GccJitBinaryOp::BitwiseXor,
            };
            Ok(GccVal {
                rval: cg.new_binary_op(gop, cg.i64_ty, li, ri),
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
        BinOp::Div | BinOp::Mod => {
            let is_mod = op == BinOp::Mod;
            if cg.target != crate::gcc::GccTargetArch::M68k
                && matches!(right, Expr::IntLit { value, .. } if *value != 0 && *value != -1)
            {
                let gop = if is_mod {
                    GccJitBinaryOp::Modulo
                } else {
                    GccJitBinaryOp::Divide
                };
                Ok(GccVal {
                    rval: cg.new_binary_op(gop, cg.i64_ty, li, ri),
                    ty: cg.i64_ty,
                    kind: GccValKind::Int,
                })
            } else {
                compile_checked_int_div_mod(cg, li, ri, is_mod, func)
            }
        }
        BinOp::Shl | BinOp::Shr => Ok(crate::gcc::expr_stdlib::compile_gcc_masked_shift(
            cg,
            li,
            ri,
            op == BinOp::Shl,
        )),
        BinOp::Pow => Ok(GccVal {
            rval: cg.emit_call("__hr_math_pow_int", &[li, ri])?,
            ty: cg.i64_ty,
            kind: GccValKind::Int,
        }),
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => Ok(GccVal {
            rval: cg.new_comparison(binop_to_gcc_cmp(op), li, ri),
            ty: cg.bool_ty,
            kind: GccValKind::Bool,
        }),
        other => Err(expr_err(format!("Unhandled binary op in GCC: {other:?}"))),
    }
}

fn binop_to_gcc_cmp(op: BinOp) -> GccJitComparison {
    match op {
        BinOp::Eq => GccJitComparison::Eq,
        BinOp::Ne => GccJitComparison::Ne,
        BinOp::Lt => GccJitComparison::Lt,
        BinOp::Le => GccJitComparison::Le,
        BinOp::Gt => GccJitComparison::Gt,
        _ => GccJitComparison::Ge,
    }
}

pub(crate) fn compile_checked_int_div_mod(
    cg: &mut GccCodegen,
    li: *mut crate::gcc::GccJitRValue,
    ri: *mut crate::gcc::GccJitRValue,
    is_mod: bool,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let lhs_loc = cg.new_local(func, cg.i64_ty, &cg.unique_name("div_lhs"));
    let rhs_loc = cg.new_local(func, cg.i64_ty, &cg.unique_name("div_rhs"));
    let res_loc = cg.new_local(func, cg.i64_ty, &cg.unique_name("div_res"));
    cg.emit_assign(lhs_loc, li);
    cg.emit_assign(rhs_loc, ri);

    if cg.target != crate::gcc::GccTargetArch::M68k
        && cg.functions.contains_key("hr_zero_div_panic")
    {
        let is_zero = cg.new_comparison(
            GccJitComparison::Eq,
            cg.lvalue_as_rvalue(rhs_loc),
            cg.const_i64(0),
        );
        let panic_bb = cg.new_block(func, &cg.unique_name("div_zero"));
        let ok_bb = cg.new_block(func, &cg.unique_name("div_ok"));
        cg.emit_cond_br(is_zero, panic_bb, ok_bb);
        cg.position_at(panic_bb);
        cg.emit_void_call("hr_zero_div_panic", &[])?;
        cg.emit_jump(ok_bb);
        cg.position_at(ok_bb);
    }

    let is_min = cg.new_comparison(
        GccJitComparison::Eq,
        cg.lvalue_as_rvalue(lhs_loc),
        cg.const_i64(i64::MIN),
    );
    let chk_neg1_bb = cg.new_block(func, &cg.unique_name("div_chk_neg1"));
    let ovf_bb = cg.new_block(func, &cg.unique_name("div_ovf"));
    let norm_bb = cg.new_block(func, &cg.unique_name("div_norm"));
    let merge_bb = cg.new_block(func, &cg.unique_name("div_merge"));

    cg.emit_cond_br(is_min, chk_neg1_bb, norm_bb);
    cg.position_at(chk_neg1_bb);
    let is_neg1 = cg.new_comparison(
        GccJitComparison::Eq,
        cg.lvalue_as_rvalue(rhs_loc),
        cg.const_i64(-1),
    );
    cg.emit_cond_br(is_neg1, ovf_bb, norm_bb);

    cg.position_at(ovf_bb);
    let ovf_val = if is_mod {
        cg.const_i64(0)
    } else {
        cg.const_i64(i64::MIN)
    };
    cg.emit_assign(res_loc, ovf_val);
    cg.emit_jump(merge_bb);

    cg.position_at(norm_bb);
    let gcc_op = if is_mod {
        GccJitBinaryOp::Modulo
    } else {
        GccJitBinaryOp::Divide
    };
    let norm_val = cg.new_binary_op(
        gcc_op,
        cg.i64_ty,
        cg.lvalue_as_rvalue(lhs_loc),
        cg.lvalue_as_rvalue(rhs_loc),
    );
    cg.emit_assign(res_loc, norm_val);
    cg.emit_jump(merge_bb);

    cg.position_at(merge_bb);
    Ok(GccVal {
        rval: cg.lvalue_as_rvalue(res_loc),
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}

fn compile_short_circuit(
    cg: &mut GccCodegen,
    left: &Expr,
    right: &Expr,
    is_and: bool,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let res_local = cg.new_local(func, cg.bool_ty, &cg.unique_name("sc_res"));
    let lhs = compile_expr(cg, left, func)?;
    let lhs_b = cg.coerce_to_bool(lhs);
    cg.emit_assign(res_local, lhs_b);

    let rhs_bb = cg.new_block(func, &cg.unique_name("sc_rhs"));
    let merge_bb = cg.new_block(func, &cg.unique_name("sc_merge"));

    if is_and {
        cg.emit_cond_br(lhs_b, rhs_bb, merge_bb);
    } else {
        cg.emit_cond_br(lhs_b, merge_bb, rhs_bb);
    }

    cg.position_at(rhs_bb);
    let rhs = compile_expr(cg, right, func)?;
    let rhs_b = cg.coerce_to_bool(rhs);
    cg.emit_assign(res_local, rhs_b);
    if !cg.block_terminated {
        cg.emit_jump(merge_bb);
    }

    cg.position_at(merge_bb);
    Ok(GccVal {
        rval: cg.lvalue_as_rvalue(res_local),
        ty: cg.bool_ty,
        kind: GccValKind::Bool,
    })
}

fn compile_unaryop(
    cg: &mut GccCodegen,
    op: UnaryOp,
    operand: &Expr,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let val = compile_expr(cg, operand, func)?;
    match op {
        UnaryOp::Neg => {
            if val.kind == GccValKind::Float {
                Ok(GccVal {
                    rval: cg.new_unary_op(GccJitUnaryOp::Minus, cg.f64_ty, val.rval),
                    ty: cg.f64_ty,
                    kind: GccValKind::Float,
                })
            } else {
                let i_val = cg.coerce_to_i64(val);
                Ok(GccVal {
                    rval: cg.new_unary_op(GccJitUnaryOp::Minus, cg.i64_ty, i_val),
                    ty: cg.i64_ty,
                    kind: GccValKind::Int,
                })
            }
        }
        UnaryOp::Not => {
            let b_val = cg.coerce_to_bool(val);
            let inv = cg.new_comparison(GccJitComparison::Eq, b_val, cg.const_bool(false));
            Ok(GccVal {
                rval: inv,
                ty: cg.bool_ty,
                kind: GccValKind::Bool,
            })
        }
        UnaryOp::BitNot => {
            let i_val = cg.coerce_to_i64(val);
            Ok(GccVal {
                rval: cg.new_unary_op(GccJitUnaryOp::BitwiseNegate, cg.i64_ty, i_val),
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
    }
}

fn compile_cast(
    cg: &mut GccCodegen,
    value: &Expr,
    target_type: &HrType,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let src_ty = infer_hr_type(cg, value);
    let raw_val = compile_expr(cg, value, func)?;
    let val = crate::gcc::expr_calls::deref_gcc_refs(cg, raw_val, src_ty);
    match resolve_gcc_alias(cg, target_type.clone()) {
        HrType::Str => Ok(mk_val(
            cg.coerce_to_str_ptr(val)?,
            cg.const_char_ptr_ty,
            GccValKind::Str,
        )),
        HrType::Float
            if val.kind == GccValKind::Str && cg.functions.contains_key("hr_str_to_float") =>
        {
            Ok(mk_val(
                cg.emit_call("hr_str_to_float", &[val.rval])?,
                cg.f64_ty,
                GccValKind::Float,
            ))
        }
        HrType::Float => Ok(mk_val(cg.coerce_to_f64(val), cg.f64_ty, GccValKind::Float)),
        HrType::SizedInt(kind) => {
            crate::gcc::sized_int::compile_gcc_cast_sized_int(cg, val, kind, func)
        }
        HrType::Bool => Ok(mk_val(cg.coerce_to_bool(val), cg.bool_ty, GccValKind::Bool)),
        _ if val.kind == GccValKind::Str
            && cg.target != crate::gcc::GccTargetArch::M68k
            && cg.functions.contains_key("hr_str_to_int") =>
        {
            Ok(mk_val(
                cg.emit_call("hr_str_to_int", &[val.rval])?,
                cg.i64_ty,
                GccValKind::Int,
            ))
        }
        _ if val.kind == GccValKind::Float => Ok(mk_val(
            crate::gcc::fast_array::emit_gcc_fptosi_sat_i64(cg, val.rval, func),
            cg.i64_ty,
            GccValKind::Int,
        )),
        _ => Ok(mk_val(cg.coerce_to_i64(val), cg.i64_ty, GccValKind::Int)),
    }
}

const MAX_GCC_REBOUND_DEPTH: usize = 32;

fn gcc_type_needs_rebound(cg: &GccCodegen, raw_ty: &HrType, depth: usize) -> bool {
    if depth >= MAX_GCC_REBOUND_DEPTH {
        return false;
    }
    match resolve_gcc_alias(cg, raw_ty.clone()) {
        HrType::Str | HrType::Array(_) | HrType::HashMap(_, _) => true,
        HrType::Named(ref name) => cg
            .lookup_struct_name(name)
            .and_then(|q| cg.struct_field_types.get(&q))
            .is_some_and(|ft| {
                ft.values()
                    .any(|t| gcc_type_needs_rebound(cg, t, depth + 1))
            }),
        _ => false,
    }
}

fn clone_gcc_field_val(
    cg: &mut GccCodegen,
    val: GccVal,
    raw_ty: &HrType,
    func: *mut GccJitFunction,
    depth: usize,
) -> Result<GccVal, Vec<HrError>> {
    if depth >= MAX_GCC_REBOUND_DEPTH {
        return Ok(val);
    }
    match resolve_gcc_alias(cg, raw_ty.clone()) {
        HrType::Str => Ok(mk_val(
            cg.emit_call("hr_str_dup", &[val.rval])?,
            cg.const_char_ptr_ty,
            GccValKind::Str,
        )),
        HrType::Array(_) | HrType::HashMap(_, _) => {
            let h = cg.coerce_to_i64(val);
            Ok(mk_val(
                cg.emit_call("hr_clone", &[h])?,
                cg.i64_ty,
                GccValKind::Int,
            ))
        }
        HrType::Named(ref name) => {
            if let GccValKind::Struct(ref sname) = val.kind {
                let s = sname.clone();
                clone_gcc_struct(cg, val, &s, func, depth + 1)
            } else if let Some(q) = cg.lookup_struct_name(name) {
                clone_gcc_struct(cg, val, &q, func, depth + 1)
            } else {
                Ok(val)
            }
        }
        _ => Ok(val),
    }
}

fn clone_gcc_struct(
    cg: &mut GccCodegen,
    val: GccVal,
    sname: &str,
    func: *mut GccJitFunction,
    depth: usize,
) -> Result<GccVal, Vec<HrError>> {
    if depth >= MAX_GCC_REBOUND_DEPTH {
        return Ok(val);
    }
    let Some(qname) = cg.lookup_struct_name(sname) else {
        return Ok(val);
    };
    let (Some(fields_map), Some(ftypes)) = (
        cg.struct_fields.get(&qname).cloned(),
        cg.struct_field_types.get(&qname).cloned(),
    ) else {
        return Ok(val);
    };
    let mut owned_fields: Vec<_> = fields_map
        .into_iter()
        .filter_map(|(fname, (fptr, fty, fkind))| {
            let hty = ftypes.get(&fname)?;
            gcc_type_needs_rebound(cg, hty, depth + 1)
                .then(|| (fname, fptr, fty, fkind, hty.clone()))
        })
        .collect();
    if owned_fields.is_empty() {
        return Ok(val);
    }
    owned_fields.sort_by(|a, b| a.0.cmp(&b.0));
    let dst = cg.new_local(func, val.ty, &cg.unique_name("rebound_s"));
    cg.emit_assign(dst, val.rval);
    for (_, fptr, fty, fkind, hty) in owned_fields {
        // SAFETY: `dst` has type `val.ty` matching `qname` and `fptr` is a field of `qname`.
        let flval =
            unsafe { (cg.lib.gcc_jit_lvalue_access_field)(dst, std::ptr::null_mut(), fptr) };
        let cur = mk_val(cg.lvalue_as_rvalue(flval), fty, fkind);
        let cloned = clone_gcc_field_val(cg, cur, &hty, func, depth + 1)?;
        cg.emit_assign(flval, cloned.rval);
    }
    Ok(mk_val(cg.lvalue_as_rvalue(dst), val.ty, val.kind))
}

fn compile_rebound(
    cg: &mut GccCodegen,
    value: &Expr,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let val = compile_expr(cg, value, func)?;
    if let GccValKind::Struct(ref sname) = val.kind {
        let s = sname.clone();
        clone_gcc_struct(cg, val, &s, func, 0)
    } else if val.kind == GccValKind::Str {
        Ok(mk_val(
            cg.emit_call("hr_str_dup", &[val.rval])?,
            cg.const_char_ptr_ty,
            GccValKind::Str,
        ))
    } else if val.kind == GccValKind::ResultPair {
        crate::gcc::stmt::clone_gcc_result_pair_enum(cg, val, value, func)
    } else if val.kind == GccValKind::Int {
        Ok(mk_val(
            cg.emit_call("hr_clone", &[val.rval])?,
            cg.i64_ty,
            GccValKind::Int,
        ))
    } else {
        Ok(val)
    }
}

pub(crate) fn compile_if_expr(
    cg: &mut GccCodegen,
    condition: &Expr,
    then_body: &[crate::ast::Stmt],
    else_body: &[crate::ast::Stmt],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let cond = compile_expr(cg, condition, func)?;
    let cond_b = cg.coerce_to_bool(cond);

    let (res_ty, res_kind) = crate::gcc::stmt::infer_gcc_stmts_tail_type(cg, then_body)
        .or_else(|| crate::gcc::stmt::infer_gcc_stmts_tail_type(cg, else_body))
        .filter(|t| *t != HrType::Void)
        .map_or((cg.i64_ty, GccValKind::Int), |t| cg.hr_type_to_gcc(&t));
    let res_local = cg.new_local(func, res_ty, &cg.unique_name("if_expr_res"));
    cg.emit_assign(res_local, cg.default_rvalue_for_type(res_ty, &res_kind));

    let then_bb = cg.new_block(func, &cg.unique_name("ifexpr_then"));
    let else_bb = cg.new_block(func, &cg.unique_name("ifexpr_else"));
    let merge_bb = cg.new_block(func, &cg.unique_name("ifexpr_merge"));

    cg.emit_cond_br(cond_b, then_bb, else_bb);

    cg.position_at(then_bb);
    let t_val = crate::gcc::stmt::compile_gcc_value_block(cg, then_body, func)?;
    if !cg.block_terminated {
        let tc = cg.coerce_to_type(t_val, res_ty, &res_kind);
        cg.emit_assign(res_local, tc);
        cg.emit_jump(merge_bb);
    }

    cg.position_at(else_bb);
    let e_val = crate::gcc::stmt::compile_gcc_value_block(cg, else_body, func)?;
    if !cg.block_terminated {
        let ec = cg.coerce_to_type(e_val, res_ty, &res_kind);
        cg.emit_assign(res_local, ec);
        cg.emit_jump(merge_bb);
    }

    cg.position_at(merge_bb);
    Ok(GccVal {
        rval: cg.lvalue_as_rvalue(res_local),
        ty: res_ty,
        kind: res_kind,
    })
}

/// Infers the HR-Lang [`HrType`] of an expression from current GCC codegen scope.
pub(crate) fn infer_hr_type(cg: &GccCodegen, expr: &Expr) -> Option<HrType> {
    match expr {
        Expr::IntLit { .. } => Some(HrType::Int),
        Expr::FloatLit { .. } => Some(HrType::Float),
        Expr::BoolLit { .. } => Some(HrType::Bool),
        Expr::StringLit { .. } | Expr::TemplateLit { .. } | Expr::StringInterpolation { .. } => {
            Some(HrType::Str)
        }
        Expr::CharLit { .. } => Some(HrType::Char),
        Expr::Range { .. } | Expr::RangeInclusive { .. } => {
            Some(HrType::Array(Box::new(HrType::Int)))
        }
        Expr::Length { .. } => Some(HrType::Int),
        Expr::TryPropagate { value, .. } => {
            match crate::gcc::expr_stdlib::resolve_gcc_alias(cg, infer_hr_type(cg, value)?) {
                HrType::Option(inner) | HrType::Result(inner, _) => {
                    Some(crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *inner))
                }
                HrType::Generic(g, args) if g == "Option" || g == "Result" => args
                    .first()
                    .cloned()
                    .map(|a| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, a)),
                _ => None,
            }
        }
        Expr::Ident { name, .. } => cg.infer_ident_hr_type(name),
        Expr::PathExpr { segments, .. } => {
            if let Some((enum_name, _, _)) = cg.find_variant(segments) {
                return Some(HrType::Named(enum_name));
            }
            None
        }
        Expr::SelfRef { .. } => cg
            .local_hr_types
            .get(crate::middle::PARAM_SELF)
            .or_else(|| cg.local_hr_types.get(crate::middle::PARAM_ME))
            .cloned(),
        Expr::Some { value, .. } => {
            let inner = HrType::or_int(infer_hr_type(cg, value));
            Some(HrType::Option(Box::new(inner)))
        }
        Expr::None { .. } => Some(HrType::Option(Box::new(HrType::Int))),
        Expr::Ok { value, .. } => {
            let inner = HrType::or_int(infer_hr_type(cg, value));
            Some(HrType::Result(Box::new(inner), Box::new(HrType::Str)))
        }
        Expr::Err { value, .. } => {
            let err_ty = HrType::or_str(infer_hr_type(cg, value));
            Some(HrType::Result(Box::new(HrType::Int), Box::new(err_ty)))
        }
        Expr::Rebound { value, .. } => infer_hr_type(cg, value),
        Expr::Withdraw { collection, .. } => {
            let elem_ty = match infer_hr_type(cg, collection)
                .map(|t| crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, t))
            {
                Some(HrType::Array(inner)) => {
                    crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *inner)
                }
                _ => HrType::Int,
            };
            Some(HrType::Option(Box::new(elem_ty)))
        }
        Expr::SideQuest { body, .. } => Some(HrType::Generic(
            "Task".to_string(),
            vec![crate::gcc::side_quest::infer_side_quest_return_type_ro(
                cg, body,
            )],
        )),
        Expr::Loot { handle, .. } => {
            let h_ty = infer_hr_type(cg, handle)
                .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t));
            match h_ty {
                Some(HrType::Generic(ref name, ref args)) if name == "Task" && args.len() == 1 => {
                    Some(crate::gcc::expr_stdlib::resolve_gcc_alias(
                        cg,
                        args[0].clone(),
                    ))
                }
                _ => Some(HrType::Int),
            }
        }
        Expr::UnaryOp { op, operand, .. } => match op {
            UnaryOp::Not => Some(HrType::Bool),
            _ => infer_hr_type(cg, operand),
        },
        Expr::Cast { target_type, .. } => Some(target_type.clone()),
        Expr::StructLit { name, .. } => {
            let resolved =
                crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, HrType::Named(name.clone()));
            let eff_name = match &resolved {
                HrType::Named(s) => s.as_str(),
                _ => name.as_str(),
            };
            let q = cg
                .lookup_struct_name(eff_name)
                .unwrap_or_else(|| eff_name.to_string());
            Some(HrType::Named(q))
        }
        Expr::ArrayLit { elements, .. } => {
            if let Some(first) = elements.first() {
                Some(HrType::Array(Box::new(infer_hr_type(cg, first)?)))
            } else {
                Some(HrType::Array(Box::new(HrType::Int)))
            }
        }
        Expr::HashMapLit { entries, .. } => {
            if let Some((k, v)) = entries.first() {
                let kt = HrType::or_str(infer_hr_type(cg, k));
                let vt = HrType::or_str(infer_hr_type(cg, v));
                Some(HrType::HashMap(Box::new(kt), Box::new(vt)))
            } else {
                Some(HrType::HashMap(
                    Box::new(HrType::Void),
                    Box::new(HrType::Void),
                ))
            }
        }
        Expr::TupleLit { elements, .. } => {
            let tys: Vec<HrType> = elements
                .iter()
                .map(|e| HrType::or_int(infer_hr_type(cg, e)))
                .collect();
            Some(HrType::Tuple(tys))
        }
        Expr::Ref { value, .. } => Some(HrType::Ref(Box::new(infer_hr_type(cg, value)?), None)),
        Expr::RefMut { value, .. } => {
            Some(HrType::RefMut(Box::new(infer_hr_type(cg, value)?), None))
        }
        Expr::Deref { value, .. } => {
            let resolved =
                crate::gcc::expr_stdlib::resolve_gcc_alias(cg, infer_hr_type(cg, value)?);
            match resolved {
                HrType::Ref(inner, _) | HrType::RefMut(inner, _) => {
                    Some(crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *inner))
                }
                other => Some(other),
            }
        }
        Expr::FieldAccess { object, field, .. } => {
            let base = crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, infer_hr_type(cg, object)?);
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
            match crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, infer_hr_type(cg, object)?) {
                HrType::Array(elem) => Some(crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *elem)),
                HrType::HashMap(_, val) => {
                    Some(crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *val))
                }
                HrType::Tuple(elems) => crate::middle::eval_const_int(index)
                    .filter(|&i| i >= 0)
                    .and_then(|i| elems.get(i as usize).cloned())
                    .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t)),
                HrType::Str => Some(HrType::Char),
                _ => None,
            }
        }
        Expr::Call { callee, args, .. } => {
            let direct = if let Expr::Ident { name, .. } = &**callee {
                if let Some((enum_name, _, _)) = cg.find_variant(std::slice::from_ref(name)) {
                    return Some(HrType::Named(enum_name));
                }
                let resolved_var = cg.resolve_var_name(name);
                if let Some(HrType::Function(_, ret_ty)) = cg
                    .local_hr_types
                    .get(&resolved_var)
                    .cloned()
                    .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t))
                {
                    return Some(crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *ret_ty));
                }
                if !cg.functions.contains_key(name) {
                    if let Some(mty) = crate::gcc::expr_stdlib::infer_gcc_math_ret(cg, name, args) {
                        return Some(mty);
                    }
                }
                let resolved = cg
                    .resolve_function_name(name, &cg.current_namespace)
                    .unwrap_or_else(|| name.clone());
                cg.function_return_types
                    .get(&resolved)
                    .cloned()
                    .or_else(|| infer_runtime_return_type(&resolved))
            } else if let Expr::PathExpr { segments, .. } = &**callee {
                if let Some((enum_name, _, _)) = cg.find_variant(segments) {
                    return Some(HrType::Named(enum_name));
                }
                if segments.len() == 2 && segments[0] == "math" {
                    if let Some(mty) =
                        crate::gcc::expr_stdlib::infer_gcc_math_ret(cg, &segments[1], args)
                    {
                        return Some(mty);
                    }
                }
                if segments.len() == 2 && segments[0] == "fmt" && segments[1] == "format" {
                    return Some(HrType::Str);
                }
                let resolved = cg
                    .resolve_path_call(segments)
                    .unwrap_or_else(|| format!("hr_{}", segments.join("_")));
                cg.function_return_types
                    .get(&resolved)
                    .cloned()
                    .or_else(|| infer_runtime_return_type(&resolved))
            } else {
                None
            };
            direct.or_else(|| {
                match infer_hr_type(cg, callee)
                    .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t))
                {
                    Some(HrType::Function(_, ret_ty)) => {
                        Some(crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *ret_ty))
                    }
                    _ => None,
                }
            })
        }
        Expr::MethodCall {
            receiver, method, ..
        } => match crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, infer_hr_type(cg, receiver)?) {
            HrType::Str => match method.as_str() {
                "split" | "chars" => Some(HrType::Array(Box::new(HrType::Str))),
                "len" | "index_of" | "char_code_at" => Some(HrType::Int),
                "contains" | "starts_with" | "ends_with" | "is_empty" => Some(HrType::Bool),
                "blank" => Some(HrType::Named("TemplateContext".to_string())),
                "flex" | "peek_at" | "dump" => Some(HrType::Str),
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
                "get" => Some(HrType::Option(Box::new(
                    crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *v_ty),
                ))),
                "keys" => Some(HrType::Array(Box::new(
                    crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *k_ty),
                ))),
                "values" => Some(HrType::Array(Box::new(
                    crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *v_ty),
                ))),
                _ => Some(HrType::Void),
            },
            HrType::Named(ref sname) => {
                if sname == "TemplateContext" {
                    match method.as_str() {
                        "put_on" => Some(HrType::Void),
                        _ => None,
                    }
                } else {
                    let resolved = cg
                        .lookup_impl_target_name(sname)
                        .unwrap_or_else(|| sname.clone());
                    let mangled = format!("{resolved}_{method}");
                    cg.function_return_types.get(&mangled).cloned()
                }
            }
            _ => None,
        },
        Expr::BinaryOp {
            left, op, right, ..
        } => match op {
            crate::ast::BinOp::Eq
            | crate::ast::BinOp::Ne
            | crate::ast::BinOp::Lt
            | crate::ast::BinOp::Gt
            | crate::ast::BinOp::Le
            | crate::ast::BinOp::Ge
            | crate::ast::BinOp::And
            | crate::ast::BinOp::Or => Some(HrType::Bool),
            crate::ast::BinOp::Concat => Some(HrType::Str),
            crate::ast::BinOp::Add
            | crate::ast::BinOp::Sub
            | crate::ast::BinOp::Mul
            | crate::ast::BinOp::Div
            | crate::ast::BinOp::Mod
            | crate::ast::BinOp::Pow
            | crate::ast::BinOp::Shl
            | crate::ast::BinOp::Shr
            | crate::ast::BinOp::BitAnd
            | crate::ast::BinOp::BitOr
            | crate::ast::BinOp::BitXor => {
                let lt = infer_hr_type(cg, left)
                    .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t));
                let rt = infer_hr_type(cg, right)
                    .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t));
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
        } => crate::gcc::stmt::infer_gcc_stmts_tail_type(cg, then_body)
            .or_else(|| crate::gcc::stmt::infer_gcc_stmts_tail_type(cg, else_body)),
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => crate::gcc::side_quest::infer_gcc_match_expr_type(cg, scrutinee, arms),
        Expr::Closure { params, body, .. } => Some(
            crate::gcc::expr_closures::infer_gcc_closure_fn_type(cg, params, Some(body), None),
        ),
        Expr::Lambda { params, body, .. } => Some(
            crate::gcc::expr_closures::infer_gcc_closure_fn_type(cg, params, None, Some(body)),
        ),
        _ => None,
    }
}
