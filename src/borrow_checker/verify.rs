use super::*;

impl<'a> BorrowChecker<'a> {
    pub(crate) fn type_has_plot_armor(&self, ty: &crate::ast::types::HrType) -> bool {
        crate::consent::type_resolution::type_has_plot_armor_full(
            ty,
            &self.cfg.shared_ctx.type_aliases,
            self.plot_armor_types,
        )
    }

    #[inline]
    pub(super) fn is_copy_var_name(&self, name: &str) -> bool {
        !self.cfg.ever_single_use_closures.contains(name)
            && self
                .cfg
                .var_types
                .get(name)
                .is_some_and(|t| self.type_has_plot_armor(t))
    }

    fn push_mut_scope(
        scopes: &mut Vec<HashMap<String, (crate::ast::types::HrType, bool)>>,
        pool: &mut Vec<HashMap<String, (crate::ast::types::HrType, bool)>>,
    ) {
        match pool.pop() {
            Some(scope) => scopes.push(scope),
            None => scopes.push(HashMap::default()),
        }
    }

    fn pop_mut_scope(
        scopes: &mut Vec<HashMap<String, (crate::ast::types::HrType, bool)>>,
        pool: &mut Vec<HashMap<String, (crate::ast::types::HrType, bool)>>,
    ) {
        if let Some(mut s) = scopes.pop() {
            s.clear();
            pool.push(s);
        }
    }

    fn block_has_mut_decls(stmts: &[crate::ast::Stmt]) -> bool {
        stmts.iter().any(|s| {
            matches!(
                s,
                crate::ast::Stmt::VarDecl { .. }
                    | crate::ast::Stmt::ConstDecl { .. }
                    | crate::ast::Stmt::Destructure { .. }
            )
        })
    }

    pub(crate) fn verify_assignment_mutability(&mut self) {
        let has_any_mutation = self.cfg.blocks.iter().any(|b| {
            b.instructions.iter().any(|inst| {
                matches!(
                    inst.kind,
                    InstructionKind::Assign { is_decl: false, .. }
                        | InstructionKind::MutateInPlace { .. }
                )
            })
        });
        if !has_any_mutation {
            return;
        }
        let all_params_mut = self.func_params.iter().all(|p| p.is_mutable);
        let body_has_immut = match self.func_body {
            BodyRef::Slice(stmts) => Self::stmts_introduce_immut_binding(stmts),
            BodyRef::Refs(refs) => refs
                .iter()
                .any(|&s| Self::stmts_introduce_immut_binding(core::slice::from_ref(s))),
        };
        if all_params_mut
            && !body_has_immut
            && !self
                .cfg
                .var_types
                .values()
                .any(|t| self.cfg.type_has_reference(t))
        {
            return;
        }
        let mut scopes: Vec<HashMap<String, (crate::ast::types::HrType, bool)>> =
            vec![HashMap::with_capacity_and_hasher(
                self.func_params.len() + 4,
                Default::default(),
            )];
        let mut pool: Vec<HashMap<String, (crate::ast::types::HrType, bool)>> = Vec::new();
        for param in self.func_params {
            scopes[0].insert(
                param.name.clone(),
                (self.cfg.resolve_type(&param.ty), param.is_mutable),
            );
        }
        let mut new_errors = Vec::new();
        match self.func_body {
            BodyRef::Slice(stmts) => Self::check_stmts_mutability(
                stmts,
                &mut scopes,
                &mut pool,
                &self.cfg,
                &mut new_errors,
                |p| self.place_crosses_fr_ref(p),
            ),
            BodyRef::Refs(refs) => {
                for &stmt in refs {
                    Self::check_stmts_mutability(
                        core::slice::from_ref(stmt),
                        &mut scopes,
                        &mut pool,
                        &self.cfg,
                        &mut new_errors,
                        |p| self.place_crosses_fr_ref(p),
                    );
                }
            }
        }
        self.errors.extend(new_errors);
    }

    fn expr_introduces_immut_binding(expr: &crate::ast::Expr) -> bool {
        use crate::ast::Expr;
        match expr {
            Expr::Closure { params, body, .. } => {
                params.iter().any(|p| !p.is_mutable) || Self::expr_introduces_immut_binding(body)
            }
            Expr::Lambda { params, body, .. } => {
                params.iter().any(|p| !p.is_mutable) || Self::stmts_introduce_immut_binding(body)
            }
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            } => {
                Self::expr_introduces_immut_binding(condition)
                    || Self::stmts_introduce_immut_binding(then_body)
                    || Self::stmts_introduce_immut_binding(else_body)
            }
            Expr::MatchExpr { .. } => true,
            Expr::SideQuest { body, .. } => Self::stmts_introduce_immut_binding(body),
            Expr::BinaryOp { left, right, .. }
            | Expr::Index {
                object: left,
                index: right,
                ..
            }
            | Expr::Yeet {
                collection: left,
                value: right,
                ..
            } => {
                Self::expr_introduces_immut_binding(left)
                    || Self::expr_introduces_immut_binding(right)
            }
            Expr::UnaryOp { operand: e, .. }
            | Expr::Ref { value: e, .. }
            | Expr::RefMut { value: e, .. }
            | Expr::Deref { value: e, .. }
            | Expr::Rebound { value: e, .. }
            | Expr::Length { value: e, .. }
            | Expr::Some { value: e, .. }
            | Expr::Ok { value: e, .. }
            | Expr::Err { value: e, .. }
            | Expr::Cast { value: e, .. }
            | Expr::TryPropagate { value: e, .. }
            | Expr::Loot { handle: e, .. }
            | Expr::FieldAccess { object: e, .. }
            | Expr::Withdraw { collection: e, .. } => Self::expr_introduces_immut_binding(e),
            Expr::Call { callee, args, .. } => {
                Self::expr_introduces_immut_binding(callee)
                    || args.iter().any(Self::expr_introduces_immut_binding)
            }
            Expr::MethodCall { receiver, args, .. } => {
                Self::expr_introduces_immut_binding(receiver)
                    || args.iter().any(Self::expr_introduces_immut_binding)
            }
            Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
                elements.iter().any(Self::expr_introduces_immut_binding)
            }
            Expr::StructLit { fields, .. } => fields
                .iter()
                .any(|(_, v)| Self::expr_introduces_immut_binding(v)),
            Expr::HashMapLit { entries, .. } => entries.iter().any(|(k, v)| {
                Self::expr_introduces_immut_binding(k) || Self::expr_introduces_immut_binding(v)
            }),
            _ => false,
        }
    }

    fn stmts_introduce_immut_binding(stmts: &[crate::ast::Stmt]) -> bool {
        use crate::ast::Stmt;
        stmts.iter().any(|s| match s {
            Stmt::VarDecl {
                is_mutable, value, ..
            }
            | Stmt::Destructure {
                is_mutable, value, ..
            } => !*is_mutable || Self::expr_introduces_immut_binding(value),
            Stmt::ConstDecl { .. } | Stmt::For { .. } | Stmt::Match { .. } => true,
            Stmt::Assignment { target, value, .. } => {
                Self::expr_introduces_immut_binding(target)
                    || Self::expr_introduces_immut_binding(value)
            }
            Stmt::ExprStmt { expr, .. }
            | Stmt::Print { expr, .. }
            | Stmt::PrintErr { expr, .. }
            | Stmt::Return {
                value: Some(expr), ..
            }
            | Stmt::Break {
                value: Some(expr), ..
            } => Self::expr_introduces_immut_binding(expr),
            Stmt::While {
                condition, body, ..
            } => {
                Self::expr_introduces_immut_binding(condition)
                    || Self::stmts_introduce_immut_binding(body)
            }
            Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
                Self::stmts_introduce_immut_binding(body)
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                Self::expr_introduces_immut_binding(condition)
                    || Self::stmts_introduce_immut_binding(then_body)
                    || else_if_clauses.iter().any(|(c, b)| {
                        Self::expr_introduces_immut_binding(c)
                            || Self::stmts_introduce_immut_binding(b)
                    })
                    || else_body
                        .as_deref()
                        .is_some_and(Self::stmts_introduce_immut_binding)
            }
            _ => false,
        })
    }

    fn check_stmts_mutability<F>(
        stmts: &[crate::ast::Stmt],
        scopes: &mut Vec<HashMap<String, (crate::ast::types::HrType, bool)>>,
        pool: &mut Vec<HashMap<String, (crate::ast::types::HrType, bool)>>,
        cfg: &ControlFlowGraph,
        errors: &mut Vec<HrError>,
        crosses_fr: F,
    ) where
        F: Fn(&Place) -> bool + Copy,
    {
        use crate::ast::{types::HrType, Stmt};
        for stmt in stmts {
            match stmt {
                Stmt::VarDecl {
                    name,
                    ty,
                    value,
                    is_mutable,
                    ..
                } => {
                    Self::check_expr_mutability(value, scopes, pool, cfg, errors, crosses_fr);
                    let resolved = if let Some(t) = ty {
                        cfg.resolve_type(t)
                    } else if cfg.next_shadow_id == 1 {
                        cfg.var_types
                            .get(name)
                            .cloned()
                            .unwrap_or_else(|| cfg.resolve_type(&cfg.infer_expr_type_basic(value)))
                    } else {
                        cfg.resolve_type(&cfg.infer_expr_type_basic(value))
                    };
                    if let Some(top) = scopes.last_mut() {
                        top.insert(name.clone(), (resolved, *is_mutable));
                    }
                }
                Stmt::ConstDecl {
                    name, ty, value, ..
                } => {
                    Self::check_expr_mutability(value, scopes, pool, cfg, errors, crosses_fr);
                    if let Some(top) = scopes.last_mut() {
                        top.insert(name.clone(), (cfg.resolve_type(ty), false));
                    }
                }
                Stmt::Assignment {
                    target,
                    value,
                    span,
                } => {
                    Self::check_expr_mutability(target, scopes, pool, cfg, errors, crosses_fr);
                    Self::check_expr_mutability(value, scopes, pool, cfg, errors, crosses_fr);
                    if let Some((false, label, is_shared_ref)) =
                        Self::eval_ast_place_mutability(scopes, cfg, target)
                    {
                        let already_reported = is_shared_ref
                            && cfg.extract_place(target).is_some_and(|pl| crosses_fr(&pl));
                        if !already_reported {
                            errors.push(HrError::new(
                                ErrorKind::Consent,
                                format!(
                                    "🚫 Mutation Error: Cannot assign through fr (immutable) binding '{label}'"
                                ),
                                Some(*span),
                            ));
                        }
                    }
                }
                Stmt::ReadIn { target, span } => {
                    if let Some((_, false)) = scopes.iter().rev().find_map(|s| s.get(target)) {
                        errors.push(HrError::new(
                            ErrorKind::Consent,
                            format!(
                                "🚫 Mutation Error: Cannot read into fr (immutable) binding '{target}'"
                            ),
                            Some(*span),
                        ));
                    }
                }
                Stmt::ExprStmt { expr, .. }
                | Stmt::Print { expr, .. }
                | Stmt::PrintErr { expr, .. } => {
                    Self::check_expr_mutability(expr, scopes, pool, cfg, errors, crosses_fr);
                }
                Stmt::Return {
                    value: Some(expr), ..
                }
                | Stmt::Break {
                    value: Some(expr), ..
                } => {
                    Self::check_expr_mutability(expr, scopes, pool, cfg, errors, crosses_fr);
                }
                Stmt::While {
                    condition,
                    body: inner,
                    ..
                } => {
                    Self::check_expr_mutability(condition, scopes, pool, cfg, errors, crosses_fr);
                    let push = Self::block_has_mut_decls(inner);
                    if push {
                        Self::push_mut_scope(scopes, pool);
                    }
                    Self::check_stmts_mutability(inner, scopes, pool, cfg, errors, crosses_fr);
                    if push {
                        Self::pop_mut_scope(scopes, pool);
                    }
                }
                Stmt::Block { stmts: inner, .. } | Stmt::Loop { body: inner, .. } => {
                    let push = Self::block_has_mut_decls(inner);
                    if push {
                        Self::push_mut_scope(scopes, pool);
                    }
                    Self::check_stmts_mutability(inner, scopes, pool, cfg, errors, crosses_fr);
                    if push {
                        Self::pop_mut_scope(scopes, pool);
                    }
                }
                Stmt::For {
                    variable,
                    iterable,
                    body,
                    ..
                } => {
                    Self::check_expr_mutability(iterable, scopes, pool, cfg, errors, crosses_fr);
                    Self::push_mut_scope(scopes, pool);
                    if let Some(top) = scopes.last_mut() {
                        top.insert(variable.clone(), (HrType::Int, false));
                    }
                    Self::check_stmts_mutability(body, scopes, pool, cfg, errors, crosses_fr);
                    Self::pop_mut_scope(scopes, pool);
                }
                Stmt::If {
                    condition,
                    then_body,
                    else_if_clauses,
                    else_body,
                    ..
                } => {
                    Self::check_expr_mutability(condition, scopes, pool, cfg, errors, crosses_fr);
                    let p_then = Self::block_has_mut_decls(then_body);
                    if p_then {
                        Self::push_mut_scope(scopes, pool);
                    }
                    Self::check_stmts_mutability(then_body, scopes, pool, cfg, errors, crosses_fr);
                    if p_then {
                        Self::pop_mut_scope(scopes, pool);
                    }
                    for (cond, b) in else_if_clauses {
                        Self::check_expr_mutability(cond, scopes, pool, cfg, errors, crosses_fr);
                        let p_b = Self::block_has_mut_decls(b);
                        if p_b {
                            Self::push_mut_scope(scopes, pool);
                        }
                        Self::check_stmts_mutability(b, scopes, pool, cfg, errors, crosses_fr);
                        if p_b {
                            Self::pop_mut_scope(scopes, pool);
                        }
                    }
                    if let Some(eb) = else_body {
                        let p_e = Self::block_has_mut_decls(eb);
                        if p_e {
                            Self::push_mut_scope(scopes, pool);
                        }
                        Self::check_stmts_mutability(eb, scopes, pool, cfg, errors, crosses_fr);
                        if p_e {
                            Self::pop_mut_scope(scopes, pool);
                        }
                    }
                }
                Stmt::Match {
                    scrutinee, arms, ..
                } => {
                    Self::check_expr_mutability(scrutinee, scopes, pool, cfg, errors, crosses_fr);
                    let scrut_ty = Self::eval_ast_place_step(scopes, cfg, scrutinee)
                        .map(|(t, _, _, _)| t)
                        .unwrap_or_else(|| cfg.infer_expr_type_basic(scrutinee));
                    for arm in arms {
                        Self::push_mut_scope(scopes, pool);
                        Self::bind_pattern_immut(&arm.pattern, Some(&scrut_ty), cfg, scopes);
                        Self::check_stmts_mutability(
                            &arm.body, scopes, pool, cfg, errors, crosses_fr,
                        );
                        Self::pop_mut_scope(scopes, pool);
                    }
                }
                Stmt::Destructure {
                    pattern,
                    ty,
                    value,
                    is_mutable,
                    span,
                } => {
                    let lowered = crate::middle::lower_destructure_stmt(
                        pattern,
                        ty,
                        value,
                        *is_mutable,
                        *span,
                    );
                    Self::check_stmts_mutability(&lowered, scopes, pool, cfg, errors, crosses_fr);
                }
                _ => {}
            }
        }
    }

    fn check_expr_mutability<F>(
        expr: &crate::ast::Expr,
        scopes: &mut Vec<HashMap<String, (crate::ast::types::HrType, bool)>>,
        pool: &mut Vec<HashMap<String, (crate::ast::types::HrType, bool)>>,
        cfg: &ControlFlowGraph,
        errors: &mut Vec<HrError>,
        crosses_fr: F,
    ) where
        F: Fn(&Place) -> bool + Copy,
    {
        use crate::ast::Expr;
        match expr {
            Expr::Yeet {
                collection,
                value,
                span,
            } => {
                Self::check_collection_receiver_mutability(
                    collection, *span, scopes, cfg, errors, crosses_fr,
                );
                Self::check_expr_mutability(collection, scopes, pool, cfg, errors, crosses_fr);
                Self::check_expr_mutability(value, scopes, pool, cfg, errors, crosses_fr);
            }
            Expr::Withdraw { collection, span } => {
                Self::check_collection_receiver_mutability(
                    collection, *span, scopes, cfg, errors, crosses_fr,
                );
                Self::check_expr_mutability(collection, scopes, pool, cfg, errors, crosses_fr);
            }
            Expr::BinaryOp { left, right, .. } => {
                Self::check_expr_mutability(left, scopes, pool, cfg, errors, crosses_fr);
                Self::check_expr_mutability(right, scopes, pool, cfg, errors, crosses_fr);
            }
            Expr::UnaryOp { operand: e, .. }
            | Expr::Ref { value: e, .. }
            | Expr::RefMut { value: e, .. }
            | Expr::Deref { value: e, .. }
            | Expr::Rebound { value: e, .. }
            | Expr::Length { value: e, .. }
            | Expr::Some { value: e, .. }
            | Expr::Ok { value: e, .. }
            | Expr::Err { value: e, .. }
            | Expr::Cast { value: e, .. }
            | Expr::TryPropagate { value: e, .. }
            | Expr::Loot { handle: e, .. }
            | Expr::FieldAccess { object: e, .. } => {
                Self::check_expr_mutability(e, scopes, pool, cfg, errors, crosses_fr);
            }
            Expr::Index { object, index, .. } => {
                Self::check_expr_mutability(object, scopes, pool, cfg, errors, crosses_fr);
                Self::check_expr_mutability(index, scopes, pool, cfg, errors, crosses_fr);
            }
            Expr::Call { callee, args, .. } => {
                Self::check_expr_mutability(callee, scopes, pool, cfg, errors, crosses_fr);
                for a in args {
                    Self::check_expr_mutability(a, scopes, pool, cfg, errors, crosses_fr);
                }
            }
            Expr::MethodCall {
                receiver,
                method,
                args,
                span,
                ..
            } => {
                let recv_ty = Self::eval_ast_place_step(scopes, cfg, receiver)
                    .map(|(t, _, _, _)| t)
                    .unwrap_or_else(|| cfg.infer_expr_type_basic(receiver));
                let resolved = cfg.resolve_method_call(receiver, method);
                let mut inner_recv = cfg.resolve_type(&recv_ty);
                while let crate::ast::types::HrType::Ref(inner, _)
                | crate::ast::types::HrType::RefMut(inner, _) = inner_recv
                {
                    inner_recv = cfg.resolve_type(&inner);
                }
                let is_builtin_or_unk = matches!(
                    resolved,
                    crate::consent::sig_registry::ResolvedMethod::Builtin(_)
                        | crate::consent::sig_registry::ResolvedMethod::Unknown
                );
                let mutates_recv = !resolved.is_module_fn()
                    && (resolved.self_is_mut_ref()
                        || (is_builtin_or_unk
                            && crate::consent::is_mutating_builtin_method_for_type(
                                &inner_recv,
                                method,
                            )));
                if mutates_recv {
                    Self::check_collection_receiver_mutability(
                        receiver, *span, scopes, cfg, errors, crosses_fr,
                    );
                }
                Self::check_expr_mutability(receiver, scopes, pool, cfg, errors, crosses_fr);
                for a in args {
                    Self::check_expr_mutability(a, scopes, pool, cfg, errors, crosses_fr);
                }
            }
            Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
                for el in elements {
                    Self::check_expr_mutability(el, scopes, pool, cfg, errors, crosses_fr);
                }
            }
            Expr::StructLit { fields, .. } => {
                for (_, val) in fields {
                    Self::check_expr_mutability(val, scopes, pool, cfg, errors, crosses_fr);
                }
            }
            Expr::HashMapLit { entries, .. } => {
                for (k, v) in entries {
                    Self::check_expr_mutability(k, scopes, pool, cfg, errors, crosses_fr);
                    Self::check_expr_mutability(v, scopes, pool, cfg, errors, crosses_fr);
                }
            }
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            } => {
                Self::check_expr_mutability(condition, scopes, pool, cfg, errors, crosses_fr);
                Self::push_mut_scope(scopes, pool);
                Self::check_stmts_mutability(then_body, scopes, pool, cfg, errors, crosses_fr);
                Self::pop_mut_scope(scopes, pool);
                Self::push_mut_scope(scopes, pool);
                Self::check_stmts_mutability(else_body, scopes, pool, cfg, errors, crosses_fr);
                Self::pop_mut_scope(scopes, pool);
            }
            Expr::MatchExpr {
                scrutinee, arms, ..
            } => {
                Self::check_expr_mutability(scrutinee, scopes, pool, cfg, errors, crosses_fr);
                let scrut_ty = Self::eval_ast_place_step(scopes, cfg, scrutinee)
                    .map(|(t, _, _, _)| t)
                    .unwrap_or_else(|| cfg.infer_expr_type_basic(scrutinee));
                for arm in arms {
                    Self::push_mut_scope(scopes, pool);
                    Self::bind_pattern_immut(&arm.pattern, Some(&scrut_ty), cfg, scopes);
                    Self::check_stmts_mutability(&arm.body, scopes, pool, cfg, errors, crosses_fr);
                    Self::pop_mut_scope(scopes, pool);
                }
            }
            Expr::SideQuest { body, .. } => {
                Self::push_mut_scope(scopes, pool);
                Self::check_stmts_mutability(body, scopes, pool, cfg, errors, crosses_fr);
                Self::pop_mut_scope(scopes, pool);
            }
            Expr::Lambda { params, body, .. } => {
                Self::push_mut_scope(scopes, pool);
                if let Some(top) = scopes.last_mut() {
                    for p in params {
                        top.insert(p.name.clone(), (cfg.resolve_type(&p.ty), p.is_mutable));
                    }
                }
                Self::check_stmts_mutability(body, scopes, pool, cfg, errors, crosses_fr);
                Self::pop_mut_scope(scopes, pool);
            }
            Expr::Closure { params, body, .. } => {
                Self::push_mut_scope(scopes, pool);
                if let Some(top) = scopes.last_mut() {
                    for p in params {
                        top.insert(p.name.clone(), (cfg.resolve_type(&p.ty), p.is_mutable));
                    }
                }
                Self::check_expr_mutability(body, scopes, pool, cfg, errors, crosses_fr);
                Self::pop_mut_scope(scopes, pool);
            }
            _ => {}
        }
    }

    fn check_collection_receiver_mutability<F>(
        collection: &crate::ast::Expr,
        span: Span,
        scopes: &[HashMap<String, (crate::ast::types::HrType, bool)>],
        cfg: &ControlFlowGraph,
        errors: &mut Vec<HrError>,
        crosses_fr: F,
    ) where
        F: Fn(&Place) -> bool,
    {
        use crate::ast::types::HrType;
        let Some((col_ty, can_mut, label, is_shared_ref)) =
            Self::eval_ast_place_step(scopes, cfg, collection)
        else {
            return;
        };
        let col_ty = cfg.resolve_type(&col_ty);
        if matches!(col_ty, HrType::Ref(..)) {
            let already_reported = cfg
                .extract_place(collection)
                .is_some_and(|pl| crosses_fr(&pl.project_deref()));
            if !already_reported {
                errors.push(HrError::new(
                    ErrorKind::Consent,
                    format!(
                        "🚫 Mutation Error: Cannot mutate through fr (immutable) reference '{label}'"
                    ),
                    Some(span),
                ));
            }
        } else if !matches!(col_ty, HrType::RefMut(..)) && !can_mut {
            let already_reported = is_shared_ref
                && cfg
                    .extract_place(collection)
                    .is_some_and(|pl| crosses_fr(&pl));
            if !already_reported {
                errors.push(HrError::new(
                    ErrorKind::Consent,
                    format!(
                        "🚫 Mutation Error: Cannot mutate through fr (immutable) binding '{label}'"
                    ),
                    Some(span),
                ));
            }
        }
    }

    fn bind_pattern_immut(
        pat: &crate::ast::Pattern,
        scrut_ty: Option<&crate::ast::types::HrType>,
        cfg: &ControlFlowGraph,
        scopes: &mut [HashMap<String, (crate::ast::types::HrType, bool)>],
    ) {
        use crate::ast::types::HrType;
        if let Some(top) = scopes.last_mut() {
            crate::consent::type_resolution::walk_typed_pattern(
                pat,
                scrut_ty,
                &cfg.shared_ctx.type_aliases,
                &cfg.shared_ctx.enum_defs,
                &cfg.shared_ctx.enum_type_params,
                &mut |name, bty| {
                    top.insert(String::from(name), (HrType::or_void(bty), false));
                },
            );
        }
    }

    fn eval_ast_place_mutability<'b>(
        scopes: &[HashMap<String, (crate::ast::types::HrType, bool)>],
        cfg: &ControlFlowGraph,
        expr: &'b crate::ast::Expr,
    ) -> Option<(bool, &'b str, bool)> {
        let (_, can_mut, label, is_shared_ref) = Self::eval_ast_place_step(scopes, cfg, expr)?;
        Some((can_mut, label, is_shared_ref))
    }

    fn eval_ast_place_step<'b>(
        scopes: &[HashMap<String, (crate::ast::types::HrType, bool)>],
        cfg: &ControlFlowGraph,
        e: &'b crate::ast::Expr,
    ) -> Option<(crate::ast::types::HrType, bool, &'b str, bool)> {
        use crate::ast::{types::HrType, Expr};
        match e {
            Expr::Ident { name, .. } => {
                let (ty, is_mut) = scopes.iter().rev().find_map(|s| s.get(name))?;
                Some((cfg.resolve_type(ty), *is_mut, name.as_str(), false))
            }
            Expr::SelfRef { .. } => {
                let (ty, is_mut) = scopes
                    .iter()
                    .rev()
                    .find_map(|s| s.get(crate::middle::PARAM_SELF))?;
                Some((
                    cfg.resolve_type(ty),
                    *is_mut,
                    crate::lexer::token::KW_ME,
                    false,
                ))
            }
            Expr::Deref { value, .. } => {
                let (inner_ty, _, label, _) = Self::eval_ast_place_step(scopes, cfg, value)?;
                match cfg.resolve_type(&inner_ty) {
                    HrType::Ref(p, _) => Some((cfg.resolve_type(&p), false, label, true)),
                    HrType::RefMut(p, _) => Some((cfg.resolve_type(&p), true, label, false)),
                    other => Some((other, false, label, false)),
                }
            }
            Expr::FieldAccess { object, field, .. } => {
                let (obj_raw, mut can_mut, label, mut sh) =
                    Self::eval_ast_place_step(scopes, cfg, object)?;
                let mut obj_ty = cfg.resolve_type(&obj_raw);
                while let HrType::Ref(..) | HrType::RefMut(..) = obj_ty {
                    match obj_ty {
                        HrType::Ref(p, _) => {
                            sh = true;
                            can_mut = false;
                            obj_ty = cfg.resolve_type(&p);
                        }
                        HrType::RefMut(p, _) => {
                            if !sh {
                                can_mut = true;
                            }
                            obj_ty = cfg.resolve_type(&p);
                        }
                        _ => unreachable!(),
                    }
                }
                let fty = match obj_ty {
                    HrType::Named(sn) => {
                        HrType::or_void(cfg.sig_ctx().lookup_struct_field_resolved(&sn, &[], field))
                    }
                    HrType::Generic(sn, args) => HrType::or_void(
                        cfg.sig_ctx()
                            .lookup_struct_field_resolved(&sn, &args, field),
                    ),
                    HrType::Tuple(ts) => match field.parse::<usize>() {
                        Ok(i) => ts.get(i).map_or(HrType::Void, |t| cfg.resolve_type(t)),
                        Err(_non_numeric) => HrType::Void,
                    },
                    _ => HrType::Void,
                };
                Some((fty, can_mut, label, sh))
            }
            Expr::Index { object, index, .. } => {
                let (obj_raw, mut can_mut, label, mut sh) =
                    Self::eval_ast_place_step(scopes, cfg, object)?;
                let mut obj_ty = cfg.resolve_type(&obj_raw);
                while let HrType::Ref(..) | HrType::RefMut(..) = obj_ty {
                    match obj_ty {
                        HrType::Ref(p, _) => {
                            sh = true;
                            can_mut = false;
                            obj_ty = cfg.resolve_type(&p);
                        }
                        HrType::RefMut(p, _) => {
                            if !sh {
                                can_mut = true;
                            }
                            obj_ty = cfg.resolve_type(&p);
                        }
                        _ => unreachable!(),
                    }
                }
                let ety = match obj_ty {
                    HrType::Array(i) => cfg.resolve_type(&i),
                    HrType::HashMap(_, v) => cfg.resolve_type(&v),
                    HrType::Tuple(ts) => match index.as_ref() {
                        Expr::IntLit { value, .. } if *value >= 0 => ts
                            .get(*value as usize)
                            .map_or(HrType::Void, |t| cfg.resolve_type(t)),
                        _ => HrType::Void,
                    },
                    _ => HrType::Void,
                };
                Some((ety, can_mut, label, sh))
            }
            _ => None,
        }
    }
}
