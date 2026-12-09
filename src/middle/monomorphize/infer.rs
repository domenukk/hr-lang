//! Bidirectional and context-aware expression type inference for monomorphization.

use rustc_hash::FxHashMap as HashMap;

use super::{
    substitute::{mangle_generic_name, substitute_type, unify_types_with_origins},
    MonomorphismEngine,
};
use crate::ast::{types::HrType, BinOp, Expr, Stmt, UnaryOp};

/// Bi-directional expression type inferrer for monomorphization instantiation scanning.
pub fn infer_expr_type(expr: &Expr, var_env: &HashMap<String, HrType>) -> HrType {
    match expr {
        Expr::IntLit { .. } | Expr::Length { .. } => HrType::Int,
        Expr::FloatLit { .. } => HrType::Float,
        Expr::StringLit { .. } | Expr::TemplateLit { .. } | Expr::StringInterpolation { .. } => {
            HrType::Str
        }
        Expr::BoolLit { .. } => HrType::Bool,
        Expr::CharLit { .. } => HrType::Char,
        Expr::Ident { name, .. } => HrType::or_int(var_env.get(name).cloned()),
        Expr::SelfRef { .. } => {
            HrType::or_int(var_env.get("self").or_else(|| var_env.get("me")).cloned())
        }
        Expr::Ref { value, .. } => HrType::Ref(Box::new(infer_expr_type(value, var_env)), None),
        Expr::RefMut { value, .. } => {
            HrType::RefMut(Box::new(infer_expr_type(value, var_env)), None)
        }
        Expr::Deref { value, .. } => match infer_expr_type(value, var_env) {
            HrType::Ref(inner, _) | HrType::RefMut(inner, _) => *inner,
            other => other,
        },
        Expr::Rebound { value, .. } => infer_expr_type(value, var_env),
        Expr::BinaryOp {
            left, op, right, ..
        } => match op {
            BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Gt
            | BinOp::Le
            | BinOp::Ge
            | BinOp::And
            | BinOp::Or => HrType::Bool,
            BinOp::Concat => HrType::Str,
            _ => {
                let lty = infer_expr_type(left, var_env);
                if lty == HrType::Float {
                    HrType::Float
                } else {
                    let rty = infer_expr_type(right, var_env);
                    if rty == HrType::Float {
                        HrType::Float
                    } else {
                        lty
                    }
                }
            }
        },
        Expr::UnaryOp { op, operand, .. } => match op {
            UnaryOp::Not => HrType::Bool,
            _ => infer_expr_type(operand, var_env),
        },
        Expr::Some { value, .. } => HrType::Option(Box::new(infer_expr_type(value, var_env))),
        Expr::None { .. } => HrType::Option(Box::new(HrType::Void)),
        Expr::Ok { value, .. } => HrType::Result(
            Box::new(infer_expr_type(value, var_env)),
            Box::new(HrType::Void),
        ),
        Expr::Err { value, .. } => HrType::Result(
            Box::new(HrType::Void),
            Box::new(infer_expr_type(value, var_env)),
        ),
        Expr::TryPropagate { value, .. } => match infer_expr_type(value, var_env) {
            HrType::Option(inner) | HrType::Result(inner, _) => *inner,
            other => other,
        },
        Expr::ArrayLit { elements, .. } => {
            if let Some(first) = elements.first() {
                HrType::Array(Box::new(infer_expr_type(first, var_env)))
            } else {
                HrType::Array(Box::new(HrType::Int))
            }
        }
        Expr::TupleLit { elements, .. } => HrType::Tuple(
            elements
                .iter()
                .map(|e| infer_expr_type(e, var_env))
                .collect(),
        ),
        Expr::HashMapLit { entries, .. } => {
            if let Some((k, v)) = entries.first() {
                HrType::HashMap(
                    Box::new(infer_expr_type(k, var_env)),
                    Box::new(infer_expr_type(v, var_env)),
                )
            } else {
                HrType::HashMap(Box::new(HrType::Str), Box::new(HrType::Str))
            }
        }
        Expr::Index { object, index, .. } => match infer_expr_type(object, var_env) {
            HrType::Array(inner) => *inner,
            HrType::Str => HrType::Char,
            HrType::HashMap(_, v) => *v,
            HrType::Tuple(elems) => {
                if let Expr::IntLit { value: idx, .. } = index.as_ref() {
                    if *idx >= 0 && (*idx as usize) < elems.len() {
                        return elems[*idx as usize].clone();
                    }
                }
                HrType::Int
            }
            _ => HrType::Int,
        },
        Expr::Withdraw { collection, .. } => match infer_expr_type(collection, var_env) {
            HrType::Array(inner) | HrType::RefMut(inner, _) | HrType::Ref(inner, _) => match *inner
            {
                HrType::Array(elem) => HrType::Option(elem),
                other => HrType::Option(Box::new(other)),
            },
            _ => HrType::Option(Box::new(HrType::Int)),
        },
        Expr::StructLit { name, .. } => HrType::Named(name.clone()),
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => HrType::or_int(
            infer_tail_stmt_type(then_body, var_env)
                .or_else(|| infer_tail_stmt_type(else_body, var_env)),
        ),
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            let scrut_ty = infer_expr_type(scrutinee, var_env);
            HrType::or_int(arms.iter().find_map(|arm| {
                let mut arm_env = var_env.clone();
                bind_pattern_types_plain(&arm.pattern, Some(&scrut_ty), &mut arm_env);
                infer_tail_stmt_type(&arm.body, &arm_env)
            }))
        }
        Expr::Cast { target_type, .. } => target_type.clone(),
        Expr::SideQuest { body, .. } => HrType::Generic(
            "Task".to_string(),
            vec![infer_side_quest_body_type_plain(body, var_env)],
        ),
        Expr::Loot { handle, .. } => match infer_expr_type(handle, var_env) {
            HrType::Generic(ref name, ref args) if name == "Task" && args.len() == 1 => {
                args[0].clone()
            }
            _ => HrType::Int,
        },
        _ => HrType::Int,
    }
}

fn scan_explicit_return_plain(stmts: &[Stmt], var_env: &HashMap<String, HrType>) -> Option<HrType> {
    let mut local_env = var_env.clone();
    for stmt in stmts {
        match stmt {
            Stmt::VarDecl {
                name, ty, value, ..
            } => {
                let eff = match (ty, infer_expr_type(value, &local_env)) {
                    (Some(t), inf) if *t == HrType::Int => inf,
                    (Some(t), _) => t.clone(),
                    (None, inf) => inf,
                };
                local_env.insert(name.clone(), eff);
            }
            Stmt::ConstDecl { name, ty, .. } => {
                local_env.insert(name.clone(), ty.clone());
            }
            Stmt::ReadIn { target, .. } => {
                local_env.insert(target.clone(), HrType::Str);
            }
            Stmt::Return {
                value: Some(expr), ..
            } => {
                let ty = infer_expr_type(expr, &local_env);
                if ty != HrType::Void {
                    return Some(ty);
                }
            }
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                if let Some(t) = scan_explicit_return_plain(then_body, &local_env)
                    .or_else(|| {
                        else_if_clauses
                            .iter()
                            .find_map(|(_, b)| scan_explicit_return_plain(b, &local_env))
                    })
                    .or_else(|| {
                        else_body
                            .as_deref()
                            .and_then(|eb| scan_explicit_return_plain(eb, &local_env))
                    })
                {
                    return Some(t);
                }
            }
            Stmt::While { body, .. }
            | Stmt::Loop { body, .. }
            | Stmt::Block { stmts: body, .. } => {
                if let Some(t) = scan_explicit_return_plain(body, &local_env) {
                    return Some(t);
                }
            }
            Stmt::For { variable, body, .. } => {
                let mut sub = local_env.clone();
                sub.insert(variable.clone(), HrType::Int);
                if let Some(t) = scan_explicit_return_plain(body, &sub) {
                    return Some(t);
                }
            }
            Stmt::Match { arms, .. } => {
                if let Some(t) = arms
                    .iter()
                    .find_map(|a| scan_explicit_return_plain(&a.body, &local_env))
                {
                    return Some(t);
                }
            }
            _ => {}
        }
    }
    None
}

fn infer_tail_stmt_type(stmts: &[Stmt], var_env: &HashMap<String, HrType>) -> Option<HrType> {
    let (last, prefix) = stmts.split_last()?;
    let mut local_env = var_env.clone();
    for stmt in prefix {
        match stmt {
            Stmt::VarDecl {
                name, ty, value, ..
            } => {
                let eff = match (ty, infer_expr_type(value, &local_env)) {
                    (Some(t), inf) if *t == HrType::Int => inf,
                    (Some(t), _) => t.clone(),
                    (None, inf) => inf,
                };
                local_env.insert(name.clone(), eff);
            }
            Stmt::ConstDecl { name, ty, .. } => {
                local_env.insert(name.clone(), ty.clone());
            }
            Stmt::ReadIn { target, .. } => {
                local_env.insert(target.clone(), HrType::Str);
            }
            _ => {}
        }
    }
    match last {
        Stmt::ExprStmt { expr, .. }
        | Stmt::Return {
            value: Some(expr), ..
        } => Some(infer_expr_type(expr, &local_env)),
        Stmt::Block { stmts: inner, .. } => infer_tail_stmt_type(inner, &local_env),
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body: Some(eb),
            ..
        } => infer_tail_stmt_type(then_body, &local_env)
            .or_else(|| {
                else_if_clauses
                    .iter()
                    .find_map(|(_, b)| infer_tail_stmt_type(b, &local_env))
            })
            .or_else(|| infer_tail_stmt_type(eb, &local_env)),
        Stmt::Match { arms, .. } => arms
            .iter()
            .find_map(|a| infer_tail_stmt_type(&a.body, &local_env)),
        _ => None,
    }
}

fn infer_side_quest_body_type_plain(body: &[Stmt], var_env: &HashMap<String, HrType>) -> HrType {
    HrType::or_void(
        scan_explicit_return_plain(body, var_env).or_else(|| infer_tail_stmt_type(body, var_env)),
    )
}

/// Context-aware expression type inferrer using `MonomorphismEngine` symbol tables.
pub(crate) fn infer_expr_type_ctx(engine: &MonomorphismEngine, expr: &Expr) -> HrType {
    match expr {
        Expr::StructLit { name, fields, .. } => {
            if let Some(tmpl) = engine.table.generic_structs.get(name) {
                let mut subst = HashMap::default();
                for (fname, fexpr) in fields {
                    let actual_ty = infer_expr_type_ctx(engine, fexpr);
                    if let Some(fdecl) = tmpl.fields.iter().find(|fd| fd.name == *fname) {
                        unify_types_with_origins(
                            &fdecl.ty,
                            &actual_ty,
                            &tmpl.type_params,
                            &engine.table.concrete_origins,
                            &mut subst,
                        );
                    }
                }
                let concrete_args: Vec<HrType> = tmpl
                    .type_params
                    .iter()
                    .map(|tp| HrType::or_int(subst.get(tp).cloned()))
                    .collect();
                return HrType::Named(mangle_generic_name(name, &concrete_args));
            }
            HrType::Named(name.clone())
        }
        Expr::FieldAccess { object, field, .. } => {
            if let Expr::Ident { name: ename, .. } = object.as_ref() {
                if let Some(edecl) = engine
                    .table
                    .concrete_enums
                    .get(ename)
                    .or_else(|| engine.table.instantiated_enums.get(ename))
                {
                    if edecl.variants.iter().any(|v| v.name == *field) {
                        return HrType::Named(ename.clone());
                    }
                }
            }
            let obj_ty = unwrap_ref_type(infer_expr_type_ctx(engine, object));
            match obj_ty {
                HrType::Named(sname) => {
                    if let Some(sdecl) = engine
                        .table
                        .concrete_structs
                        .get(&sname)
                        .or_else(|| engine.table.instantiated_structs.get(&sname))
                    {
                        if let Some(fdecl) = sdecl.fields.iter().find(|f| f.name == *field) {
                            return fdecl.ty.clone();
                        }
                    }
                    HrType::Int
                }
                HrType::Tuple(elems) => match field.parse::<usize>() {
                    Ok(idx) => HrType::or_int(elems.get(idx).cloned()),
                    Err(_non_numeric) => HrType::Int,
                },
                _ => HrType::Int,
            }
        }
        Expr::PathExpr { segments, .. } if segments.len() == 2 => {
            let ename = &segments[0];
            let vname = &segments[1];
            if engine.table.concrete_enums.contains_key(ename)
                || engine.table.instantiated_enums.contains_key(ename)
            {
                return HrType::Named(ename.clone());
            }
            if let Some(edecl) = engine.table.generic_enums.get(ename) {
                if edecl.variants.iter().any(|v| v.name == *vname) {
                    return HrType::Generic(
                        ename.clone(),
                        vec![HrType::Void; edecl.type_params.len()],
                    );
                }
            }
            HrType::Int
        }
        Expr::Ident { name, .. } => {
            if let Some(ty) = engine.var_env.get(name) {
                return engine.resolve_alias(ty.clone());
            }
            for (ename, edecl) in &engine.table.concrete_enums {
                if edecl.variants.iter().any(|v| v.name == *name) {
                    return HrType::Named(ename.clone());
                }
            }
            for (ename, edecl) in &engine.table.instantiated_enums {
                if edecl.variants.iter().any(|v| v.name == *name) {
                    return HrType::Named(ename.clone());
                }
            }
            HrType::Int
        }
        Expr::Call { callee, args, .. } => {
            engine.resolve_alias(infer_call_type_ctx(engine, callee, args))
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => infer_method_call_type_ctx(engine, receiver, method, args),
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => HrType::or_int(
            infer_tail_stmt_type_ctx(engine, then_body)
                .or_else(|| infer_tail_stmt_type_ctx(engine, else_body)),
        ),
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            let scrut_ty = engine.resolve_alias(infer_expr_type_ctx(engine, scrutinee));
            HrType::or_int(arms.iter().find_map(|arm| {
                let mut arm_env = engine.var_env.clone();
                bind_pattern_types_ctx(engine, &arm.pattern, Some(&scrut_ty), &mut arm_env);
                infer_tail_stmt_type_ctx_with_env(engine, &arm.body, &arm_env)
            }))
        }
        Expr::BinaryOp {
            left, op, right, ..
        } => match op {
            BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Gt
            | BinOp::Le
            | BinOp::Ge
            | BinOp::And
            | BinOp::Or => HrType::Bool,
            BinOp::Concat => HrType::Str,
            _ => {
                let lty = infer_expr_type_ctx(engine, left);
                if lty == HrType::Float || infer_expr_type_ctx(engine, right) == HrType::Float {
                    HrType::Float
                } else {
                    lty
                }
            }
        },
        Expr::UnaryOp { op, operand, .. } => match op {
            UnaryOp::Not => HrType::Bool,
            _ => infer_expr_type_ctx(engine, operand),
        },
        Expr::Ref { value, .. } => HrType::Ref(Box::new(infer_expr_type_ctx(engine, value)), None),
        Expr::RefMut { value, .. } => {
            HrType::RefMut(Box::new(infer_expr_type_ctx(engine, value)), None)
        }
        Expr::Deref { value, .. } => unwrap_ref_type(infer_expr_type_ctx(engine, value)),
        Expr::Rebound { value, .. } => infer_expr_type_ctx(engine, value),
        Expr::ArrayLit { elements, .. } => {
            if let Some(first) = elements.first() {
                HrType::Array(Box::new(infer_expr_type_ctx(engine, first)))
            } else {
                HrType::Array(Box::new(HrType::Int))
            }
        }
        Expr::TupleLit { elements, .. } => HrType::Tuple(
            elements
                .iter()
                .map(|e| infer_expr_type_ctx(engine, e))
                .collect(),
        ),
        Expr::SideQuest { body, .. } => HrType::Generic(
            "Task".to_string(),
            vec![infer_side_quest_body_type_ctx(engine, body)],
        ),
        Expr::Loot { handle, .. } => {
            match engine.resolve_alias(infer_expr_type_ctx(engine, handle)) {
                HrType::Generic(ref name, ref args) if name == "Task" && args.len() == 1 => {
                    engine.resolve_alias(args[0].clone())
                }
                _ => HrType::Int,
            }
        }
        _ => infer_expr_type(expr, &engine.var_env),
    }
}

fn infer_call_type_ctx(engine: &MonomorphismEngine, callee: &Expr, args: &[Expr]) -> HrType {
    match callee {
        Expr::Ident { name, .. } => {
            if let Some(f) = engine
                .table
                .instantiated_functions
                .get(name)
                .or_else(|| engine.table.concrete_functions.get(name))
            {
                return HrType::or_void(f.return_type.clone());
            }
            if let Some(tmpl) = engine.table.generic_functions.get(name) {
                let mut subst = HashMap::default();
                for (param, arg) in tmpl.params.iter().zip(args.iter()) {
                    let arg_ty = infer_expr_type_ctx(engine, arg);
                    unify_types_with_origins(
                        &param.ty,
                        &arg_ty,
                        &tmpl.type_params,
                        &engine.table.concrete_origins,
                        &mut subst,
                    );
                }
                return tmpl
                    .return_type
                    .as_ref()
                    .map_or(HrType::Void, |ret| substitute_type(ret, &subst));
            }
            for (ename, edecl) in &engine.table.concrete_enums {
                if edecl.variants.iter().any(|v| v.name == *name) {
                    return HrType::Named(ename.clone());
                }
            }
            for (ename, edecl) in &engine.table.instantiated_enums {
                if edecl.variants.iter().any(|v| v.name == *name) {
                    return HrType::Named(ename.clone());
                }
            }
            HrType::Int
        }
        Expr::PathExpr { segments, .. } if segments.len() == 2 => {
            let first = &segments[0];
            let second = &segments[1];
            if engine.table.concrete_enums.contains_key(first)
                || engine.table.instantiated_enums.contains_key(first)
            {
                return HrType::Named(first.clone());
            }
            if let Some(m) = engine.lookup_concrete_method(first, second) {
                if let Some(ret) = &m.return_type {
                    return ret.clone();
                }
            }
            HrType::Int
        }
        Expr::FieldAccess { object, field, .. } => {
            infer_method_call_type_ctx(engine, object, field, args)
        }
        _ => HrType::Int,
    }
}

fn infer_method_call_type_ctx(
    engine: &MonomorphismEngine,
    receiver: &Expr,
    method: &str,
    args: &[Expr],
) -> HrType {
    if let Expr::Ident { name, .. } = receiver {
        if let Some(m) = engine.lookup_concrete_method(name, method) {
            if let Some(ret) = &m.return_type {
                return ret.clone();
            }
        }
    }
    let recv_ty = unwrap_ref_type(infer_expr_type_ctx(engine, receiver));
    if let HrType::Named(sname) = recv_ty {
        if let Some(m) = engine.lookup_concrete_method(&sname, method) {
            if let Some(ret) = &m.return_type {
                return ret.clone();
            }
        }
        if let Some(tmpl) = engine
            .table
            .generic_impl_methods
            .get(&(sname.clone(), method.to_string()))
        {
            let mut subst = HashMap::default();
            subst.insert("Self".to_string(), HrType::Named(sname));
            let non_self_params = tmpl.params.iter().filter(|p| p.name != "self");
            for (param, arg) in non_self_params.zip(args.iter()) {
                let arg_ty = infer_expr_type_ctx(engine, arg);
                unify_types_with_origins(
                    &param.ty,
                    &arg_ty,
                    &tmpl.type_params,
                    &engine.table.concrete_origins,
                    &mut subst,
                );
            }
            if let Some(ret) = &tmpl.return_type {
                return substitute_type(ret, &subst);
            }
        }
    }
    HrType::Int
}

fn infer_tail_stmt_type_ctx_with_env(
    engine: &MonomorphismEngine,
    stmts: &[Stmt],
    outer_env: &HashMap<String, HrType>,
) -> Option<HrType> {
    let (last, prefix) = stmts.split_last()?;
    let mut local_env = outer_env.clone();
    for stmt in prefix {
        match stmt {
            Stmt::VarDecl {
                name, ty, value, ..
            } => {
                let eff = match (ty, infer_expr_with_local_env(engine, value, &local_env)) {
                    (Some(t), inf) if *t == HrType::Int => inf,
                    (Some(t), _) => engine.resolve_alias(t.clone()),
                    (None, inf) => inf,
                };
                local_env.insert(name.clone(), eff);
            }
            Stmt::ConstDecl { name, ty, .. } => {
                local_env.insert(name.clone(), engine.resolve_alias(ty.clone()));
            }
            Stmt::ReadIn { target, .. } => {
                local_env.insert(target.clone(), HrType::Str);
            }
            _ => {}
        }
    }
    match last {
        Stmt::ExprStmt { expr, .. }
        | Stmt::Return {
            value: Some(expr), ..
        } => Some(infer_expr_with_local_env(engine, expr, &local_env)),
        Stmt::Block { stmts: inner, .. } => {
            infer_tail_stmt_type_ctx_with_env(engine, inner, &local_env)
        }
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body: Some(eb),
            ..
        } => infer_tail_stmt_type_ctx_with_env(engine, then_body, &local_env)
            .or_else(|| {
                else_if_clauses
                    .iter()
                    .find_map(|(_, b)| infer_tail_stmt_type_ctx_with_env(engine, b, &local_env))
            })
            .or_else(|| infer_tail_stmt_type_ctx_with_env(engine, eb, &local_env)),
        Stmt::Match { arms, .. } => arms
            .iter()
            .find_map(|a| infer_tail_stmt_type_ctx_with_env(engine, &a.body, &local_env)),
        _ => None,
    }
}

fn infer_tail_stmt_type_ctx(engine: &MonomorphismEngine, stmts: &[Stmt]) -> Option<HrType> {
    infer_tail_stmt_type_ctx_with_env(engine, stmts, &engine.var_env)
}

fn infer_side_quest_body_type_ctx(engine: &MonomorphismEngine, body: &[Stmt]) -> HrType {
    HrType::or_void(
        infer_body_return_type(engine, body).or_else(|| infer_tail_stmt_type_ctx(engine, body)),
    )
}

pub(crate) fn unwrap_ref_type(ty: HrType) -> HrType {
    match ty {
        HrType::Ref(inner, _) | HrType::RefMut(inner, _) => unwrap_ref_type(*inner),
        other => other,
    }
}

/// Scans specialized statements for an explicit `cooked expr >_<` (`Stmt::Return`) to infer
/// omitted return types on monomorphized generic functions and `lock_in` methods.
pub(crate) fn infer_body_return_type(
    engine: &MonomorphismEngine,
    stmts: &[Stmt],
) -> Option<HrType> {
    let mut local_env = engine.var_env.clone();
    infer_stmts_return_with_env(engine, stmts, &mut local_env)
}

fn infer_stmts_return_with_env(
    engine: &MonomorphismEngine,
    stmts: &[Stmt],
    local_env: &mut HashMap<String, HrType>,
) -> Option<HrType> {
    for stmt in stmts {
        match stmt {
            Stmt::VarDecl {
                name, ty, value, ..
            } => {
                let inferred = ty.clone().unwrap_or_else(|| {
                    if let Some(t) = local_env.get(name) {
                        t.clone()
                    } else {
                        infer_expr_with_local_env(engine, value, local_env)
                    }
                });
                local_env.insert(name.clone(), inferred);
            }
            Stmt::ConstDecl { name, ty, .. } => {
                local_env.insert(name.clone(), ty.clone());
            }
            Stmt::Return {
                value: Some(expr), ..
            } => {
                let ty = infer_expr_with_local_env(engine, expr, local_env);
                if ty != HrType::Void {
                    return Some(ty);
                }
            }
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                if let Some(t) =
                    infer_stmts_return_with_env(engine, then_body, &mut local_env.clone())
                {
                    return Some(t);
                }
                for (_, b) in else_if_clauses {
                    if let Some(t) = infer_stmts_return_with_env(engine, b, &mut local_env.clone())
                    {
                        return Some(t);
                    }
                }
                if let Some(eb) = else_body {
                    if let Some(t) = infer_stmts_return_with_env(engine, eb, &mut local_env.clone())
                    {
                        return Some(t);
                    }
                }
            }
            Stmt::While { body, .. }
            | Stmt::Loop { body, .. }
            | Stmt::Block { stmts: body, .. } => {
                if let Some(t) = infer_stmts_return_with_env(engine, body, &mut local_env.clone()) {
                    return Some(t);
                }
            }
            Stmt::For { variable, body, .. } => {
                let mut sub = local_env.clone();
                sub.insert(variable.clone(), HrType::Int);
                if let Some(t) = infer_stmts_return_with_env(engine, body, &mut sub) {
                    return Some(t);
                }
            }
            Stmt::Match { arms, .. } => {
                for arm in arms {
                    if let Some(t) =
                        infer_stmts_return_with_env(engine, &arm.body, &mut local_env.clone())
                    {
                        return Some(t);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn bind_pattern_types_plain(
    pat: &crate::ast::Pattern,
    scrut_ty: Option<&HrType>,
    out: &mut HashMap<String, HrType>,
) {
    use crate::ast::Pattern;
    let unwrapped = scrut_ty.map(|t| unwrap_ref_type(t.clone()));
    match pat {
        Pattern::Ident(name) => {
            if let Some(t) = scrut_ty {
                out.insert(name.clone(), t.clone());
            }
        }
        Pattern::Some(inner) => {
            let elem = match &unwrapped {
                Some(HrType::Option(e)) => Some(e.as_ref()),
                _ => None,
            };
            bind_pattern_types_plain(inner, elem, out);
        }
        Pattern::Ok(inner) => {
            let ok = match &unwrapped {
                Some(HrType::Result(ok, _)) => Some(ok.as_ref()),
                _ => None,
            };
            bind_pattern_types_plain(inner, ok, out);
        }
        Pattern::Err(inner) => {
            let err = match &unwrapped {
                Some(HrType::Result(_, err)) => Some(err.as_ref()),
                _ => None,
            };
            bind_pattern_types_plain(inner, err, out);
        }
        Pattern::Tuple(elems) => {
            let elem_tys = match &unwrapped {
                Some(HrType::Tuple(ts)) => Some(ts.as_slice()),
                _ => None,
            };
            for (i, p) in elems.iter().enumerate() {
                bind_pattern_types_plain(p, elem_tys.and_then(|ts| ts.get(i)), out);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, p) in fields {
                bind_pattern_types_plain(p, None, out);
            }
        }
        Pattern::Variant { .. } | Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
    }
}

fn bind_pattern_types_ctx(
    engine: &MonomorphismEngine,
    pat: &crate::ast::Pattern,
    scrut_ty: Option<&HrType>,
    out: &mut HashMap<String, HrType>,
) {
    use crate::ast::Pattern;
    let resolved = scrut_ty.map(|t| unwrap_ref_type(engine.resolve_alias(t.clone())));
    match pat {
        Pattern::Ident(name) => {
            if let Some(t) = scrut_ty {
                out.insert(name.clone(), engine.resolve_alias(t.clone()));
            }
        }
        Pattern::Some(inner) => {
            let elem = match &resolved {
                Some(HrType::Option(e)) => Some(engine.resolve_alias((**e).clone())),
                _ => None,
            };
            bind_pattern_types_ctx(engine, inner, elem.as_ref(), out);
        }
        Pattern::Ok(inner) => {
            let ok = match &resolved {
                Some(HrType::Result(ok, _)) => Some(engine.resolve_alias((**ok).clone())),
                _ => None,
            };
            bind_pattern_types_ctx(engine, inner, ok.as_ref(), out);
        }
        Pattern::Err(inner) => {
            let err = match &resolved {
                Some(HrType::Result(_, err)) => Some(engine.resolve_alias((**err).clone())),
                _ => None,
            };
            bind_pattern_types_ctx(engine, inner, err.as_ref(), out);
        }
        Pattern::Tuple(elems) => {
            let elem_tys = match &resolved {
                Some(HrType::Tuple(ts)) => Some(ts.as_slice()),
                _ => None,
            };
            for (i, p) in elems.iter().enumerate() {
                bind_pattern_types_ctx(engine, p, elem_tys.and_then(|ts| ts.get(i)), out);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, p) in fields {
                bind_pattern_types_ctx(engine, p, None, out);
            }
        }
        Pattern::Variant { path, bindings } => {
            let vname = path.last().map_or("", String::as_str);
            let enum_hint = if path.len() >= 2 {
                Some(path[path.len() - 2].as_str())
            } else if let Some(HrType::Named(en)) = &resolved {
                Some(en.as_str())
            } else {
                None
            };
            let fields = enum_hint
                .and_then(|en| {
                    engine
                        .table
                        .concrete_enums
                        .get(en)
                        .or_else(|| engine.table.instantiated_enums.get(en))
                })
                .and_then(|ed| ed.variants.iter().find(|v| v.name == vname))
                .map(|v| &v.fields)
                .or_else(|| {
                    engine
                        .table
                        .concrete_enums
                        .values()
                        .chain(engine.table.instantiated_enums.values())
                        .find_map(|ed| ed.variants.iter().find(|v| v.name == vname))
                        .map(|v| &v.fields)
                });
            for (i, p) in bindings.iter().enumerate() {
                bind_pattern_types_ctx(engine, p, fields.and_then(|fs| fs.get(i)), out);
            }
        }
        Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
    }
}

fn infer_expr_with_local_env(
    engine: &MonomorphismEngine,
    expr: &Expr,
    local_env: &HashMap<String, HrType>,
) -> HrType {
    match expr {
        Expr::Ident { name, .. } => local_env
            .get(name)
            .cloned()
            .unwrap_or_else(|| infer_expr_type_ctx(engine, expr)),
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            let scrut_ty =
                engine.resolve_alias(infer_expr_with_local_env(engine, scrutinee, local_env));
            HrType::or_int(arms.iter().find_map(|arm| {
                let mut arm_env = local_env.clone();
                bind_pattern_types_ctx(engine, &arm.pattern, Some(&scrut_ty), &mut arm_env);
                infer_tail_stmt_type_ctx_with_env(engine, &arm.body, &arm_env)
            }))
        }
        _ => infer_expr_type_ctx(engine, expr),
    }
}
