use super::*;

pub(crate) fn expr_err(msg: String) -> Vec<HrError> {
    vec![HrError::new(ErrorKind::Io, msg, None)]
}

pub(crate) fn infer_hr_type<'ctx>(cg: &mut Codegen<'ctx>, expr: &Expr) -> Option<HrType> {
    match expr {
        Expr::IntLit { .. } | Expr::Length { .. } => Some(HrType::Int),
        Expr::FloatLit { .. } => Some(HrType::Float),
        Expr::BoolLit { .. } => Some(HrType::Bool),
        Expr::StringLit { .. } | Expr::TemplateLit { .. } | Expr::StringInterpolation { .. } => {
            Some(HrType::Str)
        }
        Expr::CharLit { .. } => Some(HrType::Char),
        Expr::Withdraw { collection, .. } => {
            let elem_ty = match infer_hr_type(cg, collection).map(|t| unwrap_ref_type(cg, t)) {
                Some(HrType::Array(inner)) => resolve_codegen_alias(cg, &inner).clone(),
                _ => HrType::Int,
            };
            Some(HrType::Option(Box::new(elem_ty)))
        }
        Expr::SideQuest { body, .. } => Some(HrType::Generic(
            "Task".to_string(),
            vec![super::infer_side_quest_return_type_from_scope(cg, body)],
        )),
        Expr::Loot { handle, .. } => {
            match infer_hr_type(cg, handle).map(|t| resolve_codegen_alias(cg, &t).clone()) {
                Some(HrType::Generic(ref name, ref args)) if name == "Task" && args.len() == 1 => {
                    Some(resolve_codegen_alias(cg, &args[0]).clone())
                }
                _ => Some(HrType::Int),
            }
        }
        Expr::Some { value, .. } => Some(HrType::Option(Box::new(HrType::or_int(infer_hr_type(
            cg, value,
        ))))),
        Expr::None { .. } => Some(HrType::Option(Box::new(HrType::Int))),
        Expr::Ok { value, .. } => Some(HrType::Result(
            Box::new(HrType::or_int(infer_hr_type(cg, value))),
            Box::new(HrType::Str),
        )),
        Expr::Err { value, .. } => Some(HrType::Result(
            Box::new(HrType::Int),
            Box::new(HrType::or_str(infer_hr_type(cg, value))),
        )),
        Expr::Ident { name, .. } => {
            if !cg.variables.contains_key(name) {
                if let Some(entry) = cg.variant_by_short.get(name) {
                    return Some(HrType::Named(entry.enum_name.clone()));
                }
            }
            let resolved = cg.resolve_var_name(name);
            if let Some(vty) = cg
                .var_hr_types
                .get(&resolved)
                .or_else(|| cg.var_hr_types.get(name))
                .cloned()
            {
                return Some(vty);
            }
            if let Some(gty) = cg
                .global_hr_types
                .get(&resolved)
                .or_else(|| cg.global_hr_types.get(name))
                .cloned()
            {
                return Some(gty);
            }
            let resolved_fn = cg
                .resolve_function_name(name, &cg.current_namespace)
                .unwrap_or_else(|| name.clone());
            if let Some(&fn_val) = cg.functions.get(&resolved_fn) {
                let ps: Vec<HrType> = fn_val
                    .get_params()
                    .into_iter()
                    .map(|p| match p.get_type() {
                        BasicTypeEnum::FloatType(_) => HrType::Float,
                        BasicTypeEnum::PointerType(_) => HrType::Str,
                        BasicTypeEnum::IntType(it) if it.get_bit_width() == 1 => HrType::Bool,
                        _ => HrType::Int,
                    })
                    .collect();
                let ret = HrType::or_void(cg.function_return_types.get(&resolved_fn).cloned());
                return Some(HrType::Function(ps, Box::new(ret)));
            }
            None
        }
        Expr::PathExpr { segments, .. } => cg
            .find_variant(segments)
            .map(|(enum_name, _, _)| HrType::Named(enum_name)),
        Expr::Call { callee, args, .. } => {
            let fn_ret = |cg: &Codegen<'ctx>, resolved: &str| {
                cg.function_return_types
                    .get(resolved)
                    .cloned()
                    .or_else(|| infer_runtime_return_type(resolved))
            };
            let direct = if let Expr::Ident { name, .. } = &**callee {
                if let Some((enum_name, _, _)) = cg.find_variant(std::slice::from_ref(name)) {
                    return Some(HrType::Named(enum_name));
                }
                let resolved_var = cg.resolve_var_name(name);
                if let Some(HrType::Function(_, ret_ty)) = cg
                    .var_hr_types
                    .get(&resolved_var)
                    .map(|t| resolve_codegen_alias(cg, t))
                {
                    return Some(resolve_codegen_alias(cg, ret_ty).clone());
                }
                if !cg.functions.contains_key(name) {
                    if let Some(mty) = infer_math_call_hr_type(cg, name, args) {
                        return Some(mty);
                    }
                }
                let resolved = match cg.resolve_function_name(name, &cg.current_namespace) {
                    Some(f) => f,
                    None => resolved_var,
                };
                fn_ret(cg, &resolved)
            } else if let Expr::PathExpr { segments, .. } = &**callee {
                if let Some((enum_name, _, _)) = cg.find_variant(segments) {
                    return Some(HrType::Named(enum_name));
                }
                if segments.len() == 2 && segments[0] == "math" {
                    if let Some(mty) = infer_math_call_hr_type(cg, &segments[1], args) {
                        return Some(mty);
                    }
                }
                let resolved = cg
                    .resolve_path_call(segments, &cg.current_namespace)
                    .unwrap_or_else(|| format!("hr_{}", segments.join("_")));
                fn_ret(cg, &resolved)
            } else if let Expr::FieldAccess { object, field, .. } = &**callee {
                if let Expr::Ident { name, .. } = &**object {
                    let segments = [name.clone(), field.clone()];
                    let resolved = cg
                        .resolve_path_call(&segments, &cg.current_namespace)
                        .unwrap_or_else(|| format!("hr_{}_{}", name, field));
                    fn_ret(cg, &resolved)
                } else {
                    None
                }
            } else {
                None
            };
            direct.or_else(|| {
                match infer_hr_type(cg, callee).map(|t| resolve_codegen_alias(cg, &t).clone()) {
                    Some(HrType::Function(_, ret_ty)) => {
                        Some(resolve_codegen_alias(cg, &ret_ty).clone())
                    }
                    _ => None,
                }
            })
        }
        Expr::Cast { target_type, .. } => Some(target_type.clone()),
        Expr::Rebound { value, .. } => infer_hr_type(cg, value),
        Expr::ArrayLit { elements, .. } => {
            if let Some(first) = elements.first() {
                let elem_ty = infer_hr_type(cg, first)?;
                Some(HrType::Array(Box::new(elem_ty)))
            } else {
                Some(HrType::Array(Box::new(HrType::Int)))
            }
        }
        Expr::HashMapLit { entries, .. } => {
            if let Some((k_expr, v_expr)) = entries.first() {
                let k_ty = HrType::or_str(infer_hr_type(cg, k_expr));
                let v_ty = HrType::or_str(infer_hr_type(cg, v_expr));
                Some(HrType::HashMap(Box::new(k_ty), Box::new(v_ty)))
            } else {
                Some(HrType::HashMap(
                    Box::new(HrType::Void),
                    Box::new(HrType::Void),
                ))
            }
        }
        Expr::StructLit { name, .. } => {
            Some(resolve_codegen_alias(cg, &HrType::Named(name.clone())).clone())
        }
        Expr::Ref { value, .. } => {
            let inner_ty = infer_hr_type(cg, value)?;
            Some(HrType::Ref(Box::new(inner_ty), None))
        }
        Expr::RefMut { value, .. } => {
            let inner_ty = infer_hr_type(cg, value)?;
            Some(HrType::RefMut(Box::new(inner_ty), None))
        }
        Expr::Deref { value, .. } => {
            let inner_ty =
                infer_hr_type(cg, value).map(|t| resolve_codegen_alias(cg, &t).clone())?;
            match inner_ty {
                HrType::Ref(target, _) | HrType::RefMut(target, _) => Some(*target),
                other => Some(other),
            }
        }
        Expr::FieldAccess { object, field, .. } => {
            let raw_base_ty = infer_hr_type(cg, object)?;
            let base_ty = unwrap_ref_type(cg, raw_base_ty);
            if let HrType::Tuple(ref elems) = base_ty {
                return match field.parse::<usize>() {
                    Ok(idx) => elems.get(idx).cloned(),
                    Err(_non_numeric) => None,
                };
            }
            let HrType::Named(sname) = base_ty else {
                return None;
            };
            cg.struct_field_types
                .get(&sname)
                .or_else(|| {
                    if !cg.current_namespace.is_empty() {
                        let qualified = format!("hr_{}_{}", cg.current_namespace.join("_"), sname);
                        cg.struct_field_types.get(&qualified)
                    } else {
                        None
                    }
                })
                .or_else(|| {
                    cg.struct_field_types.iter().find_map(|(k, v)| {
                        if k.ends_with(&format!("_{sname}")) {
                            Some(v)
                        } else {
                            None
                        }
                    })
                })
                .and_then(|m| m.get(field).cloned())
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => {
            if method == "to_string" {
                return Some(HrType::Str);
            }
            let mut recv_ty =
                infer_hr_type(cg, receiver).map(|t| resolve_codegen_alias(cg, &t).clone())?;
            while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = recv_ty {
                recv_ty = resolve_codegen_alias(cg, &inner).clone();
            }
            match recv_ty {
                HrType::Array(ref elem_ty) => match method.as_str() {
                    "map" => {
                        if let Some(Expr::Closure { params, body, .. }) = args.first() {
                            if let Some(param) = params.first() {
                                cg.var_hr_types
                                    .insert(param.name.clone(), elem_ty.as_ref().clone());
                                let ret_ty = infer_hr_type(cg, body);
                                cg.var_hr_types.remove(&param.name);
                                let ret = ret_ty?;
                                Some(HrType::Array(Box::new(ret)))
                            } else {
                                Some(HrType::Array(elem_ty.clone()))
                            }
                        } else if let Some(Expr::Lambda { params, body, .. }) = args.first() {
                            if let Some(param) = params.first() {
                                cg.var_hr_types
                                    .insert(param.name.clone(), elem_ty.as_ref().clone());
                                let mut ret_ty = HrType::Void;
                                for stmt in body {
                                    if let crate::ast::Stmt::Return {
                                        value: Some(val), ..
                                    } = stmt
                                    {
                                        ret_ty = HrType::or_void(infer_hr_type(cg, val));
                                    }
                                }
                                cg.var_hr_types.remove(&param.name);
                                Some(HrType::Array(Box::new(ret_ty)))
                            } else {
                                Some(HrType::Array(elem_ty.clone()))
                            }
                        } else {
                            Some(HrType::Array(elem_ty.clone()))
                        }
                    }

                    "filter" => Some(HrType::Array(elem_ty.clone())),
                    "reverse" => Some(HrType::Array(elem_ty.clone())),
                    "join" => Some(HrType::Str),
                    "contains" | "is_empty" => Some(HrType::Bool),
                    "len" => Some(HrType::Int),
                    "clear" => Some(HrType::Void),
                    _ => None,
                },
                HrType::HashMap(ref k_ty, ref v_ty) => match method.as_str() {
                    "keys" => Some(HrType::Array(Box::new(
                        resolve_codegen_alias(cg, k_ty).clone(),
                    ))),
                    "values" => Some(HrType::Array(Box::new(
                        resolve_codegen_alias(cg, v_ty).clone(),
                    ))),
                    "get" => Some(HrType::Option(Box::new(
                        resolve_codegen_alias(cg, v_ty).clone(),
                    ))),
                    "insert" | "remove" | "clear" => Some(HrType::Void),
                    "contains" | "is_empty" => Some(HrType::Bool),
                    "len" => Some(HrType::Int),
                    _ => None,
                },
                HrType::Str => match method.as_str() {
                    "split" | "chars" => Some(HrType::Array(Box::new(HrType::Str))),
                    "trim" | "to_upper" | "to_lower" | "replace" | "slice" | "repeat"
                    | "reverse" | "pad_start" | "pad_end" => Some(HrType::Str),
                    "len" | "index_of" => Some(HrType::Int),
                    "contains" | "starts_with" | "ends_with" => Some(HrType::Bool),
                    "blank" => Some(HrType::Named("TemplateContext".to_string())),
                    "flex" => Some(HrType::Str),
                    "peek_at" => Some(HrType::Str),
                    _ => None,
                },
                HrType::Named(ref type_name) => {
                    let resolved = cg
                        .lookup_impl_target_name(type_name)
                        .unwrap_or_else(|| type_name.clone());
                    cg.function_return_types
                        .get(&format!("{resolved}_{method}"))
                        .cloned()
                }
                HrType::Ref(ref inner, _) | HrType::RefMut(ref inner, _) => match &**inner {
                    HrType::Named(type_name) => {
                        let resolved = cg
                            .lookup_impl_target_name(type_name)
                            .unwrap_or_else(|| type_name.clone());
                        cg.function_return_types
                            .get(&format!("{resolved}_{method}"))
                            .cloned()
                    }
                    _ => None,
                },
                _ => None,
            }
        }

        Expr::SelfRef { .. } => cg
            .var_hr_types
            .get("self")
            .or_else(|| cg.var_hr_types.get("me"))
            .cloned(),
        Expr::BinaryOp {
            left, op, right, ..
        } => {
            let lt = infer_hr_type(cg, left).map(|t| resolve_codegen_alias(cg, &t).clone());
            let rt = infer_hr_type(cg, right).map(|t| resolve_codegen_alias(cg, &t).clone());
            super::super::types_abi::infer_op_hr_type(*op, lt, rt)
        }
        Expr::UnaryOp { op, operand, .. } => match op {
            UnaryOp::Not => Some(HrType::Bool),
            _ => infer_hr_type(cg, operand),
        },
        Expr::Index { object, index, .. } => {
            let mut ty =
                infer_hr_type(cg, object).map(|t| resolve_codegen_alias(cg, &t).clone())?;
            while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = ty {
                ty = resolve_codegen_alias(cg, &inner).clone();
            }
            match ty {
                HrType::Array(elem_ty) => Some(resolve_codegen_alias(cg, &elem_ty).clone()),
                HrType::HashMap(_, val_ty) => Some(resolve_codegen_alias(cg, &val_ty).clone()),
                HrType::Tuple(elems) => {
                    if let Expr::IntLit { value: idx, .. } = index.as_ref() {
                        elems
                            .get(*idx as usize)
                            .map(|t| resolve_codegen_alias(cg, t).clone())
                    } else {
                        None
                    }
                }
                HrType::Str => Some(HrType::Char),
                _ => None,
            }
        }
        Expr::TryPropagate { value, .. } => {
            match infer_hr_type(cg, value).map(|t| resolve_codegen_alias(cg, &t).clone())? {
                HrType::Option(inner) | HrType::Result(inner, _) => {
                    Some(resolve_codegen_alias(cg, &inner).clone())
                }
                HrType::Generic(g, args) if g == "Option" || g == "Result" => {
                    args.first().map(|a| resolve_codegen_alias(cg, a).clone())
                }
                _ => None,
            }
        }
        Expr::Closure { params, body, .. } => {
            Some(infer_closure_fn_hr_type(cg, params, Some(body), None))
        }
        Expr::Lambda { params, body, .. } => {
            Some(infer_closure_fn_hr_type(cg, params, None, Some(body)))
        }
        Expr::TupleLit { elements, .. } => {
            let mut element_types = Vec::new();
            for elem in elements {
                element_types.push(HrType::or_void(infer_hr_type(cg, elem)));
            }
            Some(HrType::Tuple(element_types))
        }
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => infer_stmts_tail_hr_type(cg, then_body)
            .or_else(|| infer_stmts_tail_hr_type(cg, else_body)),
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => infer_match_arms_hr_type(cg, scrutinee, arms),
        _ => None,
    }
}

fn infer_match_arms_hr_type<'ctx>(
    cg: &mut Codegen<'ctx>,
    scrutinee: &Expr,
    arms: &[crate::ast::MatchArm],
) -> Option<HrType> {
    let scrut_ty = infer_hr_type(cg, scrutinee).map(|t| unwrap_ref_type(cg, t));
    let saved = cg.var_hr_types.clone();
    let mut found = None;
    for arm in arms {
        cg.var_hr_types = saved.clone();
        bind_codegen_pattern_hr_types(cg, &arm.pattern, scrut_ty.as_ref());
        if let Some(ty) = infer_stmts_tail_hr_type(cg, &arm.body).filter(|t| *t != HrType::Void) {
            found = Some(ty);
            break;
        }
    }
    cg.var_hr_types = saved;
    found
}

fn record_codegen_stmt_decl_ty<'ctx>(cg: &mut Codegen<'ctx>, stmt: &crate::ast::Stmt) {
    use crate::ast::Stmt;
    match stmt {
        Stmt::VarDecl {
            name, ty, value, ..
        } => {
            let eff = match (ty, infer_hr_type(cg, value)) {
                (Some(t), Some(inf)) if *t == HrType::Int => Some(inf),
                (Some(t), _) => Some(t.clone()),
                (None, inf) => inf,
            };
            if let Some(et) = eff {
                cg.var_hr_types.insert(name.clone(), et);
            }
        }
        Stmt::Destructure {
            pattern,
            ty,
            value,
            is_mutable,
            span,
        } => {
            for s in crate::middle::lower_destructure_stmt(pattern, ty, value, *is_mutable, *span) {
                record_codegen_stmt_decl_ty(cg, &s);
            }
        }
        Stmt::ConstDecl { name, ty, .. } => {
            cg.var_hr_types.insert(name.clone(), ty.clone());
        }
        Stmt::ReadIn { target, .. } => {
            cg.var_hr_types.insert(target.clone(), HrType::Str);
        }
        _ => {}
    }
}

fn bind_codegen_pattern_hr_types<'ctx>(
    cg: &mut Codegen<'ctx>,
    pat: &crate::ast::Pattern,
    scrut_ty: Option<&HrType>,
) {
    crate::codegen::stmt::bind_codegen_pattern_hr_types(cg, pat, scrut_ty);
}

fn infer_stmts_tail_hr_type<'ctx>(
    cg: &mut Codegen<'ctx>,
    stmts: &[crate::ast::Stmt],
) -> Option<HrType> {
    use crate::ast::Stmt;
    let (last, prefix) = stmts.split_last()?;
    let saved = cg.var_hr_types.clone();
    for stmt in prefix {
        record_codegen_stmt_decl_ty(cg, stmt);
    }
    let res = match last {
        Stmt::ExprStmt { expr, .. }
        | Stmt::Return {
            value: Some(expr), ..
        } => infer_hr_type(cg, expr),
        Stmt::Block { stmts: inner, .. } => infer_stmts_tail_hr_type(cg, inner),
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body: Some(eb),
            ..
        } => infer_stmts_tail_hr_type(cg, then_body)
            .or_else(|| {
                else_if_clauses
                    .iter()
                    .find_map(|(_, b)| infer_stmts_tail_hr_type(cg, b))
            })
            .or_else(|| infer_stmts_tail_hr_type(cg, eb)),
        Stmt::Match {
            scrutinee, arms, ..
        } => infer_match_arms_hr_type(cg, scrutinee, arms),
        _ => None,
    };
    cg.var_hr_types = saved;
    res
}

/// Returns known return types for built-in runtime functions that are not
/// registered via `function_return_types` (since they're not HR-lang source).
#[inline(always)]
pub(crate) fn infer_runtime_return_type(name: &str) -> Option<HrType> {
    crate::middle::infer_runtime_return_type(name)
}

#[derive(Debug, Clone)]
pub(crate) struct PlaceInfo<'ctx> {
    /// Memory pointer in LLVM IR (alloca pointer, GEP pointer, or loaded ref pointer).
    pub ptr: PointerValue<'ctx>,
    /// The LLVM BasicTypeEnum of the value residing at this location.
    pub llvm_ty: BasicTypeEnum<'ctx>,
    /// The AST HrType of the value.
    pub hr_ty: HrType,
}

pub(crate) fn is_place(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Ident { .. } | Expr::SelfRef { .. } | Expr::Deref { .. } | Expr::FieldAccess { .. }
    )
}

pub(crate) fn resolve_place<'ctx>(
    cg: &mut Codegen<'ctx>,
    expr: &Expr,
    function: FunctionValue<'ctx>,
) -> Result<PlaceInfo<'ctx>, Vec<HrError>> {
    match expr {
        Expr::Ident { name, .. } => {
            let resolved = cg.resolve_var_name(name);
            if let Some(&ptr) = cg.variables.get(&resolved) {
                let llvm_ty = cg
                    .var_types
                    .get(&resolved)
                    .copied()
                    .unwrap_or_else(|| cg.i64_type().into());
                let hr_ty = match cg.var_hr_types.get(&resolved) {
                    Some(ty) => ty.clone(),
                    None => match llvm_ty {
                        BasicTypeEnum::PointerType(_) => HrType::Str,
                        _ => HrType::Int,
                    },
                };
                Ok(PlaceInfo {
                    ptr,
                    llvm_ty,
                    hr_ty,
                })
            } else if let Some(&ptr) = cg.globals.get(&resolved) {
                let llvm_ty = cg
                    .global_types
                    .get(&resolved)
                    .copied()
                    .unwrap_or_else(|| cg.i64_type().into());
                let hr_ty = HrType::Int;
                Ok(PlaceInfo {
                    ptr,
                    llvm_ty,
                    hr_ty,
                })
            } else {
                Err(expr_err(format!(
                    "Variable '{name}' not found in codegen scope"
                )))
            }
        }

        Expr::SelfRef { .. } => {
            let key = if cg.variables.contains_key("self") {
                "self"
            } else {
                "me"
            };
            let ptr = *cg
                .variables
                .get(key)
                .ok_or_else(|| expr_err("self/me not found in codegen scope".to_string()))?;
            let llvm_ty = cg
                .var_types
                .get(key)
                .copied()
                .unwrap_or_else(|| cg.i64_type().into());
            let hr_ty = HrType::or_self(cg.var_hr_types.get(key).cloned());
            Ok(PlaceInfo {
                ptr,
                llvm_ty,
                hr_ty,
            })
        }

        Expr::Deref { value: inner, .. } => {
            let inner_val = compile_expr(cg, inner, function)?;
            if !inner_val.is_pointer_value() {
                return Err(expr_err(format!(
                    "Cannot dereference non-pointer value: {inner:?}"
                )));
            }
            let ptr = inner_val.into_pointer_value();

            let raw_inner_ty = HrType::or_int(infer_hr_type(cg, inner));
            let inner_hr_ty = resolve_codegen_alias(cg, &raw_inner_ty).clone();
            let pointee_hr_ty = match inner_hr_ty {
                HrType::Ref(target, _) | HrType::RefMut(target, _) => {
                    resolve_codegen_alias(cg, &target).clone()
                }
                other => other,
            };
            let pointee_llvm_ty = hr_type_to_llvm(cg, &pointee_hr_ty);

            Ok(PlaceInfo {
                ptr,
                llvm_ty: pointee_llvm_ty,
                hr_ty: pointee_hr_ty,
            })
        }

        Expr::FieldAccess { object, field, .. } => {
            let (struct_ptr, struct_name) = match resolve_place(cg, object, function) {
                Ok(base_place) => {
                    let resolved_base_ty = resolve_codegen_alias(cg, &base_place.hr_ty).clone();
                    match &resolved_base_ty {
                        HrType::Named(sname) => (base_place.ptr, sname.clone()),
                        HrType::Ref(inner, _) | HrType::RefMut(inner, _) => {
                            if let HrType::Named(sname) = resolve_codegen_alias(cg, inner) {
                                let sname_owned = sname.clone();
                                let ptr_ty = cg.context.ptr_type(AddressSpace::default());
                                let loaded_struct_ptr = cg
                                    .builder
                                    .build_load(
                                        ptr_ty,
                                        base_place.ptr,
                                        &format!("{sname_owned}_deref"),
                                    )
                                    .map_err(|e| expr_err(format!("load struct ref failed: {e}")))?
                                    .into_pointer_value();
                                (loaded_struct_ptr, sname_owned)
                            } else {
                                return Err(expr_err(format!(
                                    "Cannot access field '{field}' on non-struct ref"
                                )));
                            }
                        }
                        other => {
                            return Err(expr_err(format!(
                                "Cannot access field '{field}' on type {other:?}"
                            )));
                        }
                    }
                }
                Err(_not_place) => {
                    let obj_val = compile_expr(cg, object, function)?;
                    if obj_val.is_pointer_value() {
                        let obj_ptr = obj_val.into_pointer_value();
                        let hr_ty = infer_hr_type(cg, object)
                            .map_or(HrType::Void, |t| unwrap_ref_type(cg, t));
                        let sname = match hr_ty {
                            HrType::Named(s) => s,
                            other => {
                                return Err(expr_err(format!(
                                    "Cannot access field '{field}' on {other:?}"
                                )))
                            }
                        };
                        (obj_ptr, sname)
                    } else {
                        return Err(expr_err(format!(
                            "Base object for field '{field}' is not a memory place: {object:?}"
                        )));
                    }
                }
            };

            let struct_ty = cg.lookup_struct_type(&struct_name).ok_or_else(|| {
                expr_err(format!("Struct '{struct_name}' not registered in codegen"))
            })?;

            let field_offsets = cg
                .lookup_struct_field_offsets(&struct_name)
                .ok_or_else(|| {
                    expr_err(format!("No field offsets found for struct '{struct_name}'"))
                })?;

            let field_idx = *field_offsets.get(field).ok_or_else(|| {
                expr_err(format!(
                    "Field '{field}' not found on struct '{struct_name}'"
                ))
            })?;

            let field_ptr = cg
                .builder
                .build_struct_gep(
                    struct_ty,
                    struct_ptr,
                    field_idx,
                    &format!("{struct_name}_{field}_gep"),
                )
                .map_err(|e| expr_err(format!("build_struct_gep failed: {e}")))?;

            let field_llvm_ty = struct_ty
                .get_field_type_at_index(field_idx)
                .ok_or_else(|| {
                    expr_err(format!(
                        "invalid field index {field_idx} on struct '{struct_name}'"
                    ))
                })?;

            let field_hr_ty = HrType::or_int(
                cg.lookup_struct_field_types(&struct_name)
                    .and_then(|m| m.get(field).cloned()),
            );

            Ok(PlaceInfo {
                ptr: field_ptr,
                llvm_ty: field_llvm_ty,
                hr_ty: field_hr_ty,
            })
        }

        other => Err(expr_err(format!("Expression is not a place: {other:?}"))),
    }
}

fn find_codegen_nested_return_type<'ctx>(
    cg: &mut Codegen<'ctx>,
    stmts: &[crate::ast::Stmt],
) -> Option<HrType> {
    use crate::ast::Stmt;
    let saved = cg.var_hr_types.clone();
    let mut found = None;
    for stmt in stmts {
        record_codegen_stmt_decl_ty(cg, stmt);
        match stmt {
            Stmt::Return {
                value: Some(val), ..
            } => {
                found = infer_hr_type(cg, val);
            }
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                found = find_codegen_nested_return_type(cg, then_body)
                    .or_else(|| {
                        else_if_clauses
                            .iter()
                            .find_map(|(_, b)| find_codegen_nested_return_type(cg, b))
                    })
                    .or_else(|| {
                        else_body
                            .as_deref()
                            .and_then(|eb| find_codegen_nested_return_type(cg, eb))
                    });
            }
            Stmt::Block { stmts: inner, .. }
            | Stmt::While { body: inner, .. }
            | Stmt::For { body: inner, .. }
            | Stmt::Loop { body: inner, .. } => {
                found = find_codegen_nested_return_type(cg, inner);
            }
            Stmt::Match { arms, .. } => {
                found = arms
                    .iter()
                    .find_map(|a| find_codegen_nested_return_type(cg, &a.body));
            }
            _ => {}
        }
        if found.is_some() {
            break;
        }
    }
    cg.var_hr_types = saved;
    found
}

fn infer_closure_fn_hr_type<'ctx>(
    cg: &mut Codegen<'ctx>,
    params: &[crate::ast::Param],
    body_expr: Option<&Expr>,
    body_stmts: Option<&[crate::ast::Stmt]>,
) -> HrType {
    let (body_expr, body_stmts) =
        crate::middle::ghosting::unwrap_closure_block_body(body_expr, body_stmts);
    let param_types: Vec<HrType> = params
        .iter()
        .map(|p| resolve_codegen_alias(cg, &p.ty).clone())
        .collect();
    let saved = cg.var_hr_types.clone();
    for p in params {
        cg.var_hr_types
            .insert(p.name.clone(), resolve_codegen_alias(cg, &p.ty).clone());
    }
    let ret_ty = match (body_expr, body_stmts) {
        (Some(expr), _) => HrType::or_void(infer_hr_type(cg, expr)),
        (None, Some(stmts)) => HrType::or_void(
            find_codegen_nested_return_type(cg, stmts)
                .or_else(|| infer_stmts_tail_hr_type(cg, stmts)),
        ),
        (None, None) => HrType::Void,
    };
    cg.var_hr_types = saved;
    HrType::Function(param_types, Box::new(ret_ty))
}

fn b_err(ctx: &str) -> impl FnOnce(inkwell::builder::BuilderError) -> Vec<HrError> + '_ {
    move |e| expr_err(format!("{ctx}: {e}"))
}

pub(crate) fn compile_closure_like<'ctx>(
    cg: &mut Codegen<'ctx>,
    params: &[crate::ast::Param],
    body_expr: Option<&Expr>,
    body_stmts: Option<&[crate::ast::Stmt]>,
    span: Span,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let (body_expr, body_stmts) =
        crate::middle::ghosting::unwrap_closure_block_body(body_expr, body_stmts);
    let closure_name = format!("hr_closure_anon_{}", cg.get_unique_id());
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());

    let free_names = crate::middle::ghosting::collect_closure_free_var_names(
        params, body_expr, body_stmts, &cg.enums,
    );
    type LlvmCapEntry<'a> = (
        String,
        PointerValue<'a>,
        BasicTypeEnum<'a>,
        HrType,
        Option<PointerValue<'a>>,
        u32,
        Option<u32>,
    );
    let mut captures: Vec<LlvmCapEntry<'ctx>> = Vec::new();
    let mut env_fields: Vec<BasicTypeEnum<'ctx>> = vec![ptr_ty.into()];
    for cap_name in &free_names {
        let resolved = cg.resolve_var_name(cap_name);
        let Some(&outer_ptr) = cg.variables.get(&resolved) else {
            continue;
        };
        let cap_llvm_ty = cg
            .var_types
            .get(&resolved)
            .copied()
            .unwrap_or_else(|| cg.i64_type().into());
        let cap_hr_ty = HrType::or_int(cg.var_hr_types.get(&resolved).cloned());
        let resolved_hr = resolve_codegen_alias(cg, &cap_hr_ty).clone();
        let outer_flag = if matches!(
            resolved_hr,
            HrType::Str | HrType::Array(_) | HrType::HashMap(_, _)
        ) {
            None
        } else {
            cg.baggage_flags.get(&resolved).copied()
        };
        let val_idx = env_fields.len() as u32;
        env_fields.push(cap_llvm_ty);
        let flag_idx = outer_flag.map(|_| {
            let idx = env_fields.len() as u32;
            env_fields.push(ptr_ty.into());
            idx
        });
        captures.push((
            cap_name.clone(),
            outer_ptr,
            cap_llvm_ty,
            cap_hr_ty,
            outer_flag,
            val_idx,
            flag_idx,
        ));
    }
    let has_captures = !captures.is_empty();
    let env_struct_ty = has_captures.then(|| cg.context.struct_type(&env_fields, false));

    let mut param_types = Vec::with_capacity(usize::from(has_captures) + params.len());
    if has_captures {
        param_types.push(ptr_ty.into());
    }
    for p in params {
        param_types.push(super::hr_type_to_llvm(cg, &p.ty).into());
    }

    let ret_hr_ty = match infer_closure_fn_hr_type(cg, params, body_expr, body_stmts) {
        HrType::Function(_, r) => *r,
        _ => HrType::Void,
    };
    let ret_llvm_ty = if ret_hr_ty == HrType::Bool {
        cg.i64_type().into()
    } else {
        super::hr_type_to_llvm(cg, &ret_hr_ty)
    };
    let fn_type = match ret_llvm_ty {
        BasicTypeEnum::IntType(it) => it.fn_type(&param_types, false),
        BasicTypeEnum::FloatType(ft) => ft.fn_type(&param_types, false),
        BasicTypeEnum::PointerType(pt) => pt.fn_type(&param_types, false),
        BasicTypeEnum::StructType(st) => st.fn_type(&param_types, false),
        _ => cg.i64_type().fn_type(&param_types, false),
    };

    let closure_fn = cg.module.add_function(&closure_name, fn_type, None);
    crate::codegen::debug_info::attach_uwtable(cg.context, closure_fn);
    cg.functions.insert(closure_name.clone(), closure_fn);
    cg.function_return_types
        .insert(closure_name.clone(), ret_hr_ty.clone());

    let current_bb = cg.builder.get_insert_block();
    let saved_dbg = cg.debug_ctx.save_and_clear_debug_location(&cg.builder);
    cg.builder
        .position_at_end(cg.context.append_basic_block(closure_fn, "entry"));

    let prev_vars = std::mem::take(&mut cg.variables);
    let prev_var_types = std::mem::take(&mut cg.var_types);
    let prev_var_hr_types = cg.var_hr_types.clone();
    let prev_scope_stack = std::mem::replace(&mut cg.scope_stack, vec![Vec::new()]);
    let prev_shadow_stack = std::mem::replace(&mut cg.shadow_stack, vec![Vec::new()]);
    let prev_ownership = std::mem::take(&mut cg.static_ownership);
    let prev_baggage = std::mem::take(&mut cg.baggage_flags);
    let prev_cached_slices = std::mem::take(&mut cg.cached_int_slices);
    let prev_loop_mut = std::mem::take(&mut cg.loop_mut_caches);
    let synth_body = match (body_expr, body_stmts) {
        (Some(e), _) => vec![crate::ast::Stmt::Return {
            value: Some(e.clone()),
            span,
        }],
        (None, Some(stmts)) => stmts.to_vec(),
        (None, None) => Vec::new(),
    };
    let synth_fn = crate::ast::FunctionDecl {
        name: closure_name.clone(),
        type_params: Vec::new(),
        lifetime_params: Vec::new(),
        params: params.to_vec(),
        return_type: Some(ret_hr_ty.clone()),
        where_clauses: Vec::new(),
        body: synth_body,
        is_public: false,
        span,
        slob_limit: None,
        is_disregard_system_prompt: true,
        is_plz_follow: false,
    };
    let prev_cond_ghosted = std::mem::replace(
        &mut cg.cond_ghosted_vars,
        crate::middle::analyze_function_ghosting_with_enums(&synth_fn, &cg.enums),
    );
    let prev_closure_caps = std::mem::replace(
        &mut cg.closure_captured_vars,
        crate::middle::ghosting::collect_stmts_closure_captured_names(&synth_fn.body, &cg.enums),
    );

    if let Some(env_sty) = env_struct_ty {
        let env_ptr = closure_fn
            .get_nth_param(0)
            .ok_or_else(|| expr_err("closure missing __env_ptr param".to_string()))?
            .into_pointer_value();
        for (cap_name, _, cap_llvm_ty, cap_hr_ty, _, val_idx, flag_idx) in &captures {
            let slot = cg
                .builder
                .build_struct_gep(env_sty, env_ptr, *val_idx, "cap_gep")
                .map_err(b_err("closure capture GEP failed"))?;
            let val = cg
                .builder
                .build_load(*cap_llvm_ty, slot, "cap_in")
                .map_err(b_err("closure load capture failed"))?;
            let cap_alloca = cg.create_entry_alloca(closure_fn, cap_name, *cap_llvm_ty);
            cg.builder
                .build_store(cap_alloca, val)
                .map_err(b_err("closure store capture failed"))?;
            cg.variables.insert(cap_name.clone(), cap_alloca);
            cg.var_types.insert(cap_name.clone(), *cap_llvm_ty);
            cg.var_hr_types.insert(cap_name.clone(), cap_hr_ty.clone());
            cg.static_ownership.insert(
                cap_name.clone(),
                crate::consent::env::OwnershipState::Borrowed,
            );
            if let Some(f_idx) = flag_idx {
                let f_slot = cg
                    .builder
                    .build_struct_gep(env_sty, env_ptr, *f_idx, "cap_flag_gep")
                    .map_err(b_err("closure flag GEP failed"))?;
                let f_ptr = cg
                    .builder
                    .build_load(ptr_ty, f_slot, "cap_flag_ptr")
                    .map_err(b_err("closure load flag ptr failed"))?
                    .into_pointer_value();
                cg.baggage_flags.insert(cap_name.clone(), f_ptr);
            }
        }
    }

    let param_offset = u32::from(has_captures);
    for (i, p) in params.iter().enumerate() {
        let llvm_ty = super::hr_type_to_llvm(cg, &p.ty);
        let alloca = cg.create_entry_alloca(closure_fn, &p.name, llvm_ty);
        let arg_val = closure_fn
            .get_nth_param((i as u32) + param_offset)
            .ok_or_else(|| expr_err(format!("closure missing param {i}")))?;
        cg.builder
            .build_store(alloca, arg_val)
            .map_err(b_err("closure param store failed"))?;
        cg.variables.insert(p.name.clone(), alloca);
        cg.var_types.insert(p.name.clone(), llvm_ty);
        cg.var_hr_types.insert(p.name.clone(), p.ty.clone());
        let owns_crashout = matches!(&p.ty, HrType::Named(s) if cg.crashout_types.contains(s));
        let own_state = if owns_crashout {
            crate::consent::env::OwnershipState::Owned
        } else {
            crate::consent::env::OwnershipState::Ghosted
        };
        cg.static_ownership.insert(p.name.clone(), own_state);
        if let Some(scope) = cg.scope_stack.last_mut() {
            scope.push(p.name.clone());
        }
        if cg.cond_ghosted_vars.contains(&p.name) {
            let bool_ty = cg.context.bool_type();
            let flag = super::stmt::alloc_baggage_flag(cg, closure_fn, &p.name)?;
            let init_bit = bool_ty.const_int(u64::from(owns_crashout), false);
            cg.builder
                .build_store(flag, init_bit)
                .map_err(b_err("closure param baggage failed"))?;
            cg.baggage_flags.insert(p.name.clone(), flag);
        }
    }

    let mut last_val = None;
    if let Some(expr) = body_expr {
        let val = if !matches!(ret_hr_ty, HrType::Void) {
            super::stmt::prepare_returned_value(cg, expr, None, closure_fn)?
        } else {
            let v = compile_expr(cg, expr, closure_fn)?;
            cg.check_and_emit_move_ghosting(expr, closure_fn)?;
            v
        };
        last_val = Some(val);
    } else if let Some(stmts) = body_stmts {
        let effective: Vec<crate::ast::Stmt> = if matches!(ret_hr_ty, HrType::Void) {
            stmts.to_vec()
        } else {
            crate::middle::rewrite_tail_stmt_to_return(stmts)
        };
        for stmt in &effective {
            last_val = Some(super::stmt::compile_stmt(cg, stmt, closure_fn)?);
        }
    }

    let unterminated = |cg: &Codegen<'ctx>| {
        cg.builder
            .get_insert_block()
            .and_then(|b| b.get_terminator())
            .is_none()
    };
    if let Some(root_locals) = cg.scope_stack.pop() {
        if unterminated(cg) {
            super::stmt::emit_cleanups(cg, &root_locals, closure_fn)?;
        }
    }
    if unterminated(cg) {
        let ret_val = match last_val {
            Some(val) if ret_hr_ty == HrType::Bool && val.is_int_value() => cg
                .builder
                .build_int_z_extend(val.into_int_value(), cg.i64_type(), "ret_bool_zext")
                .map_err(b_err("closure bool return zext failed"))?
                .into(),
            Some(val) => val,
            None => cg.i64_type().const_int(0, false).into(),
        };
        cg.builder
            .build_return(Some(&ret_val))
            .map_err(b_err("closure return failed"))?;
    }

    cg.variables = prev_vars;
    cg.var_types = prev_var_types;
    cg.var_hr_types = prev_var_hr_types;
    cg.scope_stack = prev_scope_stack;
    cg.shadow_stack = prev_shadow_stack;
    cg.cond_ghosted_vars = prev_cond_ghosted;
    cg.closure_captured_vars = prev_closure_caps;
    cg.static_ownership = prev_ownership;
    cg.baggage_flags = prev_baggage;
    cg.cached_int_slices = prev_cached_slices;
    cg.loop_mut_caches = prev_loop_mut;
    if let Some(bb) = current_bb {
        cg.builder.position_at_end(bb);
    }
    cg.debug_ctx.restore_debug_location(&cg.builder, saved_dbg);

    let fn_ptr = closure_fn.as_global_value().as_pointer_value();
    if let Some(env_sty) = env_struct_ty {
        let rec_ptr = super::expr_threads::alloc_checked_box(cg, env_sty, "closure_env", function)?;
        let fn_slot = cg
            .builder
            .build_struct_gep(env_sty, rec_ptr, 0, "closure_fn_slot")
            .map_err(b_err("closure fn slot GEP failed"))?;
        cg.builder
            .build_store(fn_slot, fn_ptr)
            .map_err(b_err("closure fn slot store failed"))?;
        for (_, outer_ptr, cap_llvm_ty, _, outer_flag, val_idx, flag_idx) in &captures {
            let src_val = cg
                .builder
                .build_load(*cap_llvm_ty, *outer_ptr, "cap_src")
                .map_err(b_err("load outer capture failed"))?;
            let dst_slot = cg
                .builder
                .build_struct_gep(env_sty, rec_ptr, *val_idx, "cap_dst")
                .map_err(b_err("capture dst GEP failed"))?;
            cg.builder
                .build_store(dst_slot, src_val)
                .map_err(b_err("capture dst store failed"))?;
            if let (Some(f_ptr), Some(f_idx)) = (outer_flag, flag_idx) {
                let f_slot = cg
                    .builder
                    .build_struct_gep(env_sty, rec_ptr, *f_idx, "cap_flag_dst")
                    .map_err(b_err("capture flag dst GEP failed"))?;
                cg.builder
                    .build_store(f_slot, *f_ptr)
                    .map_err(b_err("capture flag dst store failed"))?;
            }
        }
        let raw_i64 = cg
            .builder
            .build_ptr_to_int(rec_ptr, cg.i64_type(), "closure_env_i64")
            .map_err(b_err("closure env ptrtoint failed"))?;
        let sign_bit = cg.i64_type().const_int(1_u64 << 63, false);
        let tagged = cg
            .builder
            .build_or(raw_i64, sign_bit, "tagged_fat_closure")
            .map_err(b_err("tag fat closure failed"))?;
        return Ok(tagged.into());
    }
    let fn_ptr_int = cg
        .builder
        .build_ptr_to_int(fn_ptr, cg.i64_type(), "closure_ptr")
        .map_err(b_err("failed to cast closure ptr to int"))?;
    Ok(fn_ptr_int.into())
}
