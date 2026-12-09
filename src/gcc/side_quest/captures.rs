//! Free-variable capture analysis and read-only return-type inference for GCC `side_quest`.

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

use crate::{
    ast::{types::HrType, BinOp, Expr, Pattern, Stmt, StringPart, UnaryOp},
    gcc::{
        expr::infer_hr_type,
        expr_stdlib::{resolve_gcc_alias, unwrap_gcc_hr_type},
        GccCodegen,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GccCaptureOwnershipKind {
    CopyValue,
    DupString,
    CloneHandle,
    MoveOwned,
}

pub(super) fn classify_gcc_capture_ownership(
    cg: &GccCodegen,
    cap_ty: &HrType,
) -> GccCaptureOwnershipKind {
    let resolved = resolve_gcc_alias(cg, cap_ty.clone());
    match resolved {
        HrType::Str => GccCaptureOwnershipKind::DupString,
        HrType::Array(_) | HrType::HashMap(_, _) => GccCaptureOwnershipKind::CloneHandle,
        HrType::Named(ref name)
            if cg.crashout_types.contains(name)
                || crate::middle::is_enum_name_in(name, &cg.enums) =>
        {
            GccCaptureOwnershipKind::MoveOwned
        }
        _ => GccCaptureOwnershipKind::CopyValue,
    }
}

pub(super) fn worker_owns_capture(cg: &GccCodegen, kind: GccCaptureOwnershipKind) -> bool {
    match kind {
        GccCaptureOwnershipKind::CopyValue => false,
        GccCaptureOwnershipKind::DupString => {
            cg.functions.contains_key("hr_str_dup") && cg.functions.contains_key("hr_str_free")
        }
        GccCaptureOwnershipKind::CloneHandle => {
            cg.functions.contains_key("hr_clone") && cg.functions.contains_key("hr_array_free")
        }
        GccCaptureOwnershipKind::MoveOwned => true,
    }
}

fn collect_pat_bound(pat: &Pattern, bound: &mut HashSet<String>) {
    match pat {
        Pattern::Ident(n) => {
            bound.insert(n.clone());
        }
        Pattern::Some(i) | Pattern::Ok(i) | Pattern::Err(i) => collect_pat_bound(i, bound),
        Pattern::Variant { bindings, .. } | Pattern::Tuple(bindings) => {
            for b in bindings {
                collect_pat_bound(b, bound);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, b) in fields {
                collect_pat_bound(b, bound);
            }
        }
        Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
    }
}

struct GccCaptureScanner<'a> {
    cg: &'a GccCodegen,
    seen: HashSet<String>,
    ordered: Vec<(String, HrType)>,
}

impl<'a> GccCaptureScanner<'a> {
    fn record_outer(&mut self, name: &str, bound: &HashSet<String>) {
        if bound.contains(name) {
            return;
        }
        let resolved = self.cg.resolve_var_name(name);
        if bound.contains(&resolved) || self.seen.contains(&resolved) {
            return;
        }
        if !self.cg.locals.contains_key(&resolved) {
            return;
        }
        if let Some(ty) = self.cg.local_hr_types.get(&resolved) {
            self.seen.insert(resolved.clone());
            self.ordered.push((resolved, ty.clone()));
        }
    }

    fn scan_expr(&mut self, expr: &Expr, bound: &HashSet<String>) {
        match expr {
            Expr::IntLit { .. }
            | Expr::FloatLit { .. }
            | Expr::StringLit { .. }
            | Expr::CharLit { .. }
            | Expr::BoolLit { .. }
            | Expr::None { .. }
            | Expr::PathExpr { .. } => {}
            Expr::Ident { name, .. } => {
                if crate::middle::find_enum_variant_in(std::slice::from_ref(name), &self.cg.enums)
                    .is_none()
                {
                    self.record_outer(name, bound);
                }
            }
            Expr::SelfRef { .. } => {
                for s in [crate::middle::PARAM_SELF, crate::middle::PARAM_ME] {
                    let resolved = self.cg.resolve_var_name(s);
                    if self.cg.locals.contains_key(&resolved) {
                        self.record_outer(s, bound);
                        break;
                    }
                }
            }
            Expr::BinaryOp { left, right, .. }
            | Expr::Index {
                object: left,
                index: right,
                ..
            }
            | Expr::Range {
                start: left,
                end: right,
                ..
            }
            | Expr::RangeInclusive {
                start: left,
                end: right,
                ..
            }
            | Expr::Yeet {
                collection: left,
                value: right,
                ..
            } => {
                self.scan_expr(left, bound);
                self.scan_expr(right, bound);
            }
            Expr::UnaryOp { operand, .. }
            | Expr::FieldAccess {
                object: operand, ..
            }
            | Expr::Some { value: operand, .. }
            | Expr::Ok { value: operand, .. }
            | Expr::Err { value: operand, .. }
            | Expr::Ref { value: operand, .. }
            | Expr::RefMut { value: operand, .. }
            | Expr::Deref { value: operand, .. }
            | Expr::Rebound { value: operand, .. }
            | Expr::Cast { value: operand, .. }
            | Expr::Length { value: operand, .. }
            | Expr::TryPropagate { value: operand, .. }
            | Expr::Withdraw {
                collection: operand,
                ..
            }
            | Expr::Loot {
                handle: operand, ..
            } => self.scan_expr(operand, bound),
            Expr::Call { callee, args, .. } => {
                let skip_fn = matches!(callee.as_ref(), Expr::Ident { name, .. } if !args.is_empty()
                && self.cg.resolve_function_name(name, &self.cg.current_namespace).is_some()
                && !matches!(
                    self.cg.local_hr_types.get(&self.cg.resolve_var_name(name)).map(|t| resolve_gcc_alias(self.cg, t.clone())),
                    Some(HrType::Function(..))
                ));
                if !skip_fn {
                    self.scan_expr(callee, bound);
                }
                for a in args {
                    self.scan_expr(a, bound);
                }
            }
            Expr::MethodCall { receiver, args, .. } => {
                self.scan_expr(receiver, bound);
                for a in args {
                    self.scan_expr(a, bound);
                }
            }
            Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
                for e in elements {
                    self.scan_expr(e, bound);
                }
            }
            Expr::HashMapLit { entries, .. } => {
                for (k, v) in entries {
                    self.scan_expr(k, bound);
                    self.scan_expr(v, bound);
                }
            }
            Expr::StructLit { fields, .. } => {
                for (_, v) in fields {
                    self.scan_expr(v, bound);
                }
            }
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            } => {
                self.scan_expr(condition, bound);
                self.scan_stmts(then_body, &mut bound.clone());
                self.scan_stmts(else_body, &mut bound.clone());
            }
            Expr::MatchExpr {
                scrutinee, arms, ..
            } => {
                self.scan_expr(scrutinee, bound);
                for arm in arms {
                    let mut arm_b = bound.clone();
                    collect_pat_bound(&arm.pattern, &mut arm_b);
                    self.scan_stmts(&arm.body, &mut arm_b);
                }
            }
            Expr::StringInterpolation { parts, .. } => {
                for p in parts {
                    if let StringPart::Expr(e) = p {
                        self.scan_expr(e, bound);
                    }
                }
            }
            Expr::TemplateLit { source, span } => {
                if let Some(parts) =
                    crate::middle::parse_template_interpolation_parts_with_span(source, *span)
                {
                    for p in &parts {
                        if let StringPart::Expr(e) = p {
                            self.scan_expr(e, bound);
                        }
                    }
                }
            }
            Expr::Closure { params, body, .. } => {
                let mut cb = bound.clone();
                for p in params {
                    if let Some(ref def) = p.default_value {
                        self.scan_expr(def, &cb);
                    }
                    cb.insert(p.name.clone());
                }
                self.scan_expr(body, &cb);
            }
            Expr::Lambda { params, body, .. } => {
                let mut cb = bound.clone();
                for p in params {
                    if let Some(ref def) = p.default_value {
                        self.scan_expr(def, &cb);
                    }
                    cb.insert(p.name.clone());
                }
                self.scan_stmts(body, &mut cb);
            }
            Expr::SideQuest { body, .. } => {
                self.scan_stmts(body, &mut bound.clone());
            }
        }
    }

    fn scan_stmts(&mut self, stmts: &[Stmt], bound: &mut HashSet<String>) {
        for stmt in stmts {
            match stmt {
                Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
                    self.scan_expr(value, bound);
                    bound.insert(name.clone());
                }
                Stmt::Assignment { target, value, .. } => {
                    self.scan_expr(target, bound);
                    self.scan_expr(value, bound);
                }
                Stmt::ExprStmt { expr, .. }
                | Stmt::Print { expr, .. }
                | Stmt::PrintErr { expr, .. } => {
                    self.scan_expr(expr, bound);
                }
                Stmt::Return { value, .. } | Stmt::Break { value, .. } => {
                    if let Some(v) = value {
                        self.scan_expr(v, bound);
                    }
                }
                Stmt::If {
                    condition,
                    then_body,
                    else_if_clauses,
                    else_body,
                    ..
                } => {
                    self.scan_expr(condition, bound);
                    self.scan_stmts(then_body, &mut bound.clone());
                    for (c, b) in else_if_clauses {
                        self.scan_expr(c, bound);
                        self.scan_stmts(b, &mut bound.clone());
                    }
                    if let Some(eb) = else_body {
                        self.scan_stmts(eb, &mut bound.clone());
                    }
                }
                Stmt::While {
                    condition, body, ..
                } => {
                    self.scan_expr(condition, bound);
                    self.scan_stmts(body, &mut bound.clone());
                }
                Stmt::For {
                    variable,
                    iterable,
                    body,
                    ..
                } => {
                    self.scan_expr(iterable, bound);
                    let mut fb = bound.clone();
                    fb.insert(variable.clone());
                    self.scan_stmts(body, &mut fb);
                }
                Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
                    self.scan_stmts(body, &mut bound.clone());
                }
                Stmt::Match {
                    scrutinee, arms, ..
                } => {
                    self.scan_expr(scrutinee, bound);
                    for arm in arms {
                        let mut ab = bound.clone();
                        collect_pat_bound(&arm.pattern, &mut ab);
                        self.scan_stmts(&arm.body, &mut ab);
                    }
                }
                Stmt::ReadIn { target, .. } => {
                    bound.insert(target.clone());
                }
                Stmt::Destructure { pattern, value, .. } => {
                    self.scan_expr(value, bound);
                    collect_pat_bound(pattern, bound);
                }
                Stmt::Continue { .. } | Stmt::Ghosted { .. } => {}
            }
        }
    }
}

pub(super) fn collect_gcc_captures(cg: &GccCodegen, body: &[Stmt]) -> Vec<(String, HrType)> {
    let mut scanner = GccCaptureScanner {
        cg,
        seen: HashSet::default(),
        ordered: Vec::new(),
    };
    scanner.scan_stmts(body, &mut HashSet::default());
    scanner.ordered
}

fn infer_expr_with_locals(
    cg: &GccCodegen,
    expr: &Expr,
    locals: &HashMap<String, HrType>,
) -> Option<HrType> {
    match expr {
        Expr::Ident { name, .. } => {
            if let Some((enum_name, _, _)) = cg.find_variant(std::slice::from_ref(name)) {
                return Some(HrType::Named(enum_name));
            }
            if let Some(ty) = locals.get(name) {
                return Some(ty.clone());
            }
            infer_hr_type(cg, expr)
        }
        Expr::UnaryOp { op, operand, .. } => match op {
            UnaryOp::Not => Some(HrType::Bool),
            _ => infer_expr_with_locals(cg, operand, locals),
        },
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
            | BinOp::Or => Some(HrType::Bool),
            BinOp::Concat => Some(HrType::Str),
            _ => {
                let lt = infer_expr_with_locals(cg, left, locals).map(|t| resolve_gcc_alias(cg, t));
                let rt =
                    infer_expr_with_locals(cg, right, locals).map(|t| resolve_gcc_alias(cg, t));
                if matches!(lt, Some(HrType::Float)) || matches!(rt, Some(HrType::Float)) {
                    Some(HrType::Float)
                } else if matches!(lt, Some(HrType::Str)) || matches!(rt, Some(HrType::Str)) {
                    Some(HrType::Str)
                } else {
                    Some(HrType::Int)
                }
            }
        },
        Expr::Some { value, .. } => Some(HrType::Option(Box::new(HrType::or_int(
            infer_expr_with_locals(cg, value, locals),
        )))),
        Expr::Ok { value, .. } => Some(HrType::Result(
            Box::new(HrType::or_int(infer_expr_with_locals(cg, value, locals))),
            Box::new(HrType::Str),
        )),
        Expr::Err { value, .. } => Some(HrType::Result(
            Box::new(HrType::Int),
            Box::new(HrType::or_str(infer_expr_with_locals(cg, value, locals))),
        )),
        Expr::Rebound { value, .. } => infer_expr_with_locals(cg, value, locals),
        Expr::TryPropagate { value, .. } => {
            match resolve_gcc_alias(cg, infer_expr_with_locals(cg, value, locals)?) {
                HrType::Option(inner) | HrType::Result(inner, _) => {
                    Some(resolve_gcc_alias(cg, *inner))
                }
                _ => None,
            }
        }
        Expr::Ref { value, .. } => Some(HrType::Ref(
            Box::new(infer_expr_with_locals(cg, value, locals)?),
            None,
        )),
        Expr::RefMut { value, .. } => Some(HrType::RefMut(
            Box::new(infer_expr_with_locals(cg, value, locals)?),
            None,
        )),
        Expr::Deref { value, .. } => {
            let resolved = resolve_gcc_alias(cg, infer_expr_with_locals(cg, value, locals)?);
            match resolved {
                HrType::Ref(inner, _) | HrType::RefMut(inner, _) => {
                    Some(resolve_gcc_alias(cg, *inner))
                }
                other => Some(other),
            }
        }
        Expr::ArrayLit { elements, .. } => match elements.first() {
            Some(first) => Some(HrType::Array(Box::new(infer_expr_with_locals(
                cg, first, locals,
            )?))),
            None => Some(HrType::Array(Box::new(HrType::Int))),
        },
        Expr::HashMapLit { entries, .. } => match entries.first() {
            Some((k, v)) => Some(HrType::HashMap(
                Box::new(HrType::or_str(infer_expr_with_locals(cg, k, locals))),
                Box::new(HrType::or_str(infer_expr_with_locals(cg, v, locals))),
            )),
            None => Some(HrType::HashMap(
                Box::new(HrType::Void),
                Box::new(HrType::Void),
            )),
        },
        Expr::TupleLit { elements, .. } => Some(HrType::Tuple(
            elements
                .iter()
                .map(|e| HrType::or_int(infer_expr_with_locals(cg, e, locals)))
                .collect(),
        )),
        Expr::FieldAccess { object, field, .. } => {
            let base = unwrap_gcc_hr_type(cg, infer_expr_with_locals(cg, object, locals)?);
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
            match unwrap_gcc_hr_type(cg, infer_expr_with_locals(cg, object, locals)?) {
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
        Expr::Withdraw { collection, .. } => {
            let elem_ty = match infer_expr_with_locals(cg, collection, locals)
                .map(|t| unwrap_gcc_hr_type(cg, t))
            {
                Some(HrType::Array(inner)) => resolve_gcc_alias(cg, *inner),
                _ => HrType::Int,
            };
            Some(HrType::Option(Box::new(elem_ty)))
        }
        Expr::SideQuest { body, .. } => Some(HrType::Generic(
            "Task".to_string(),
            vec![infer_side_quest_body_with_locals(cg, body, locals)],
        )),
        Expr::Loot { handle, .. } => {
            let h_ty = infer_expr_with_locals(cg, handle, locals).map(|t| resolve_gcc_alias(cg, t));
            match h_ty {
                Some(HrType::Generic(ref name, ref args)) if name == "Task" && args.len() == 1 => {
                    Some(resolve_gcc_alias(cg, args[0].clone()))
                }
                _ => Some(HrType::Int),
            }
        }
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => infer_tail_value_type_ro(cg, then_body, locals)
            .or_else(|| infer_tail_value_type_ro(cg, else_body, locals)),
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => infer_match_arms_tail_ro(cg, scrutinee, arms, locals),
        _ => infer_hr_type(cg, expr),
    }
}

pub(crate) fn bind_gcc_pattern_hr_types_ro(
    cg: &GccCodegen,
    pat: &Pattern,
    scrut_ty: Option<&HrType>,
    locals: &mut HashMap<String, HrType>,
) {
    let resolved = scrut_ty.map(|t| unwrap_gcc_hr_type(cg, t.clone()));
    match pat {
        Pattern::Ident(name) => {
            if let Some(t) = scrut_ty {
                locals.insert(name.clone(), resolve_gcc_alias(cg, t.clone()));
            }
        }
        Pattern::Some(inner) => {
            let elem = match &resolved {
                Some(HrType::Option(e)) => Some(resolve_gcc_alias(cg, (**e).clone())),
                _ => None,
            };
            bind_gcc_pattern_hr_types_ro(cg, inner, elem.as_ref(), locals);
        }
        Pattern::Ok(inner) => {
            let ok = match &resolved {
                Some(HrType::Result(ok, _)) => Some(resolve_gcc_alias(cg, (**ok).clone())),
                _ => None,
            };
            bind_gcc_pattern_hr_types_ro(cg, inner, ok.as_ref(), locals);
        }
        Pattern::Err(inner) => {
            let err = match &resolved {
                Some(HrType::Result(_, err)) => Some(resolve_gcc_alias(cg, (**err).clone())),
                _ => None,
            };
            bind_gcc_pattern_hr_types_ro(cg, inner, err.as_ref(), locals);
        }
        Pattern::Tuple(elems) => {
            let elem_tys = match &resolved {
                Some(HrType::Tuple(ts)) => Some(ts.as_slice()),
                _ => None,
            };
            for (i, p) in elems.iter().enumerate() {
                bind_gcc_pattern_hr_types_ro(cg, p, elem_tys.and_then(|ts| ts.get(i)), locals);
            }
        }
        Pattern::Struct { path, fields, .. } => {
            if let Some(ftypes) = cg
                .lookup_struct_name(&path.join("::"))
                .and_then(|s| cg.struct_field_types.get(&s))
            {
                for (fname, p) in fields {
                    bind_gcc_pattern_hr_types_ro(cg, p, ftypes.get(fname), locals);
                }
            } else if let Some((_, _, vfields)) = cg.find_variant(path) {
                for (i, (_, p)) in fields.iter().enumerate() {
                    bind_gcc_pattern_hr_types_ro(cg, p, vfields.get(i), locals);
                }
            }
        }
        Pattern::Variant { path, bindings } => {
            let fields = cg.find_variant(path).map(|(_, _, fs)| fs);
            for (i, p) in bindings.iter().enumerate() {
                bind_gcc_pattern_hr_types_ro(
                    cg,
                    p,
                    fields.as_ref().and_then(|fs| fs.get(i)),
                    locals,
                );
            }
        }
        Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
    }
}

fn infer_match_arms_tail_ro(
    cg: &GccCodegen,
    scrutinee: &Expr,
    arms: &[crate::ast::MatchArm],
    outer_locals: &HashMap<String, HrType>,
) -> Option<HrType> {
    let scrut_ty =
        infer_expr_with_locals(cg, scrutinee, outer_locals).map(|t| resolve_gcc_alias(cg, t));
    arms.iter().find_map(|arm| {
        let mut arm_locals = outer_locals.clone();
        bind_gcc_pattern_hr_types_ro(cg, &arm.pattern, scrut_ty.as_ref(), &mut arm_locals);
        infer_tail_value_type_ro(cg, &arm.body, &arm_locals).filter(|t| *t != HrType::Void)
    })
}

fn bind_stmt_local_ro(cg: &GccCodegen, stmt: &Stmt, locals: &mut HashMap<String, HrType>) {
    match stmt {
        Stmt::VarDecl {
            name, ty, value, ..
        } => {
            let eff = match (ty, infer_expr_with_locals(cg, value, locals)) {
                (Some(t), Some(inf)) if *t == HrType::Int => Some(inf),
                (Some(t), _) => Some(t.clone()),
                (None, inf) => inf,
            };
            if let Some(et) = eff {
                locals.insert(name.clone(), et);
            }
        }
        Stmt::ConstDecl {
            name, ty, value, ..
        } => {
            let eff = if *ty != HrType::Int {
                ty.clone()
            } else {
                infer_expr_with_locals(cg, value, locals).unwrap_or_else(|| ty.clone())
            };
            locals.insert(name.clone(), eff);
        }
        Stmt::ReadIn { target, .. } => {
            locals.insert(target.clone(), HrType::Str);
        }
        _ => {}
    }
}

fn scan_explicit_return_type_ro(
    cg: &GccCodegen,
    stmts: &[Stmt],
    outer_locals: &HashMap<String, HrType>,
) -> Option<HrType> {
    let mut locals = outer_locals.clone();
    let mut found: Option<HrType> = None;
    for stmt in stmts {
        match stmt {
            Stmt::VarDecl { .. } | Stmt::ConstDecl { .. } | Stmt::ReadIn { .. } => {
                bind_stmt_local_ro(cg, stmt, &mut locals);
            }
            Stmt::Return { value: Some(e), .. } => {
                found = infer_expr_with_locals(cg, e, &locals);
            }
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                found = scan_explicit_return_type_ro(cg, then_body, &locals)
                    .or_else(|| {
                        else_if_clauses
                            .iter()
                            .find_map(|(_, b)| scan_explicit_return_type_ro(cg, b, &locals))
                    })
                    .or_else(|| {
                        else_body
                            .as_deref()
                            .and_then(|eb| scan_explicit_return_type_ro(cg, eb, &locals))
                    });
            }
            Stmt::While { body, .. }
            | Stmt::For { body, .. }
            | Stmt::Loop { body, .. }
            | Stmt::Block { stmts: body, .. } => {
                found = scan_explicit_return_type_ro(cg, body, &locals);
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                let scrut_ty = infer_expr_with_locals(cg, scrutinee, &locals)
                    .map(|t| resolve_gcc_alias(cg, t));
                found = arms.iter().find_map(|a| {
                    let mut arm_locals = locals.clone();
                    bind_gcc_pattern_hr_types_ro(
                        cg,
                        &a.pattern,
                        scrut_ty.as_ref(),
                        &mut arm_locals,
                    );
                    scan_explicit_return_type_ro(cg, &a.body, &arm_locals)
                });
            }
            _ => {}
        }
        if found.is_some() {
            break;
        }
    }
    found
}

fn infer_tail_value_type_ro(
    cg: &GccCodegen,
    stmts: &[Stmt],
    outer_locals: &HashMap<String, HrType>,
) -> Option<HrType> {
    let (last, prefix) = stmts.split_last()?;
    let mut locals = outer_locals.clone();
    for stmt in prefix {
        bind_stmt_local_ro(cg, stmt, &mut locals);
    }
    match last {
        Stmt::ExprStmt { expr, .. } => infer_expr_with_locals(cg, expr, &locals),
        Stmt::Block { stmts: inner, .. } => infer_tail_value_type_ro(cg, inner, &locals),
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body: Some(eb),
            ..
        } => infer_tail_value_type_ro(cg, then_body, &locals)
            .or_else(|| {
                else_if_clauses
                    .iter()
                    .find_map(|(_, b)| infer_tail_value_type_ro(cg, b, &locals))
            })
            .or_else(|| infer_tail_value_type_ro(cg, eb, &locals)),
        Stmt::Match {
            scrutinee, arms, ..
        } => infer_match_arms_tail_ro(cg, scrutinee, arms, &locals),
        _ => None,
    }
}

/// Infers a `vibe_check` (`MatchExpr` / `Stmt::Match`) result `HrType` with pattern bindings in scope.
pub(crate) fn infer_gcc_match_expr_type(
    cg: &GccCodegen,
    scrutinee: &Expr,
    arms: &[crate::ast::MatchArm],
) -> Option<HrType> {
    infer_match_arms_tail_ro(cg, scrutinee, arms, &HashMap::default())
}

fn infer_side_quest_body_with_locals(
    cg: &GccCodegen,
    body: &[Stmt],
    locals: &HashMap<String, HrType>,
) -> HrType {
    HrType::or_void(
        scan_explicit_return_type_ro(cg, body, locals)
            .or_else(|| infer_tail_value_type_ro(cg, body, locals)),
    )
}

/// Infers a `side_quest` block's return `HrType` without mutating `GccCodegen`.
pub(crate) fn infer_side_quest_return_type_ro(cg: &GccCodegen, body: &[Stmt]) -> HrType {
    infer_side_quest_body_with_locals(cg, body, &HashMap::default())
}
