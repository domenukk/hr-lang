//! In-place AST specialization for items, statements, patterns, expressions, and calls.

use rustc_hash::FxHashMap as HashMap;

use super::{
    infer::{infer_expr_type_ctx, unwrap_ref_type},
    substitute::{substitute_type, unify_types_with_origins},
    MonomorphismEngine,
};
use crate::ast::{types::HrType, Expr, Item, MatchArm, Pattern, Stmt, StringPart};

impl MonomorphismEngine {
    pub(crate) fn specialize_item_in_place(&mut self, item: &mut Item) {
        match item {
            Item::Function(f) if f.type_params.is_empty() => {
                for p in &mut f.params {
                    p.ty = self.rewrite_concrete_type(&p.ty);
                    if let Some(def) = &mut p.default_value {
                        let hint = p.ty.clone();
                        self.specialize_expr_in_place(def, Some(&hint));
                    }
                }
                if let Some(ret) = &mut f.return_type {
                    *ret = self.rewrite_concrete_type(ret);
                }
                let prev_env = self.var_env.clone();
                for p in &f.params {
                    self.var_env.insert(p.name.clone(), p.ty.clone());
                }
                let ret_hint = f.return_type.clone();
                for stmt in &mut f.body {
                    self.specialize_stmt_in_place(stmt, ret_hint.as_ref());
                }
                self.var_env = prev_env;
            }
            Item::Struct(s) if s.type_params.is_empty() => {
                for field in &mut s.fields {
                    field.ty = self.rewrite_concrete_type(&field.ty);
                }
            }
            Item::Enum(e) if e.type_params.is_empty() => {
                for v in &mut e.variants {
                    v.fields = v
                        .fields
                        .iter()
                        .map(|ft| self.rewrite_concrete_type(ft))
                        .collect();
                }
            }
            Item::Impl(imp) if !self.is_generic_impl_block(imp) => {
                imp.target_type = self.rewrite_concrete_type(&imp.target_type);
                let target_name = match &imp.target_type {
                    HrType::Named(n) => n.clone(),
                    _ => String::new(),
                };
                for m in &mut imp.methods {
                    if m.type_params.is_empty() && !target_name.is_empty() {
                        self.specialize_method_decl_body(&target_name, m);
                    }
                }
            }
            Item::Module(m) => {
                for it in &mut m.items {
                    self.specialize_item_in_place(it);
                }
            }
            Item::TypeAlias { target, .. } => {
                *target = self.rewrite_concrete_type(target);
            }
            Item::Stmt(s) => {
                self.specialize_stmt_in_place(s, None);
            }
            _ => {}
        }
    }

    pub(crate) fn specialize_stmt_in_place(
        &mut self,
        stmt: &mut Stmt,
        fn_ret_hint: Option<&HrType>,
    ) {
        match stmt {
            Stmt::VarDecl {
                name, ty, value, ..
            } => {
                if let Some(decl_ty) = ty {
                    *decl_ty = self.rewrite_concrete_type(decl_ty);
                }
                let unparam_generic = ty
                    .as_ref()
                    .is_some_and(|t| self.is_unparameterized_generic_type(t));
                let expected = if unparam_generic { None } else { ty.clone() };
                self.specialize_expr_in_place(value, expected.as_ref());
                let inferred = if unparam_generic {
                    infer_expr_type_ctx(self, value)
                } else {
                    ty.clone()
                        .unwrap_or_else(|| infer_expr_type_ctx(self, value))
                };
                let rewritten_inferred = self.rewrite_concrete_type(&inferred);
                if ty.is_none() || unparam_generic {
                    if let HrType::Named(ref sname) = rewritten_inferred {
                        if self.table.instantiated_structs.contains_key(sname)
                            || self.table.instantiated_enums.contains_key(sname)
                        {
                            *ty = Some(rewritten_inferred.clone());
                        }
                    }
                }
                self.var_env.insert(name.clone(), rewritten_inferred);
            }
            Stmt::ConstDecl {
                name, ty, value, ..
            } => {
                *ty = self.rewrite_concrete_type(ty);
                let unparam_generic = self.is_unparameterized_generic_type(ty);
                let expected = if unparam_generic {
                    None
                } else {
                    Some(ty.clone())
                };
                self.specialize_expr_in_place(value, expected.as_ref());
                if unparam_generic {
                    let inferred = self.rewrite_concrete_type(&infer_expr_type_ctx(self, value));
                    *ty = inferred;
                }
                self.var_env.insert(name.clone(), ty.clone());
            }
            Stmt::Assignment { target, value, .. } => {
                self.specialize_expr_in_place(target, None);
                let target_ty = infer_expr_type_ctx(self, target);
                self.specialize_expr_in_place(value, Some(&target_ty));
            }
            Stmt::ExprStmt { expr, .. }
            | Stmt::Print { expr, .. }
            | Stmt::PrintErr { expr, .. } => {
                self.specialize_expr_in_place(expr, None);
            }
            Stmt::Return {
                value: Some(expr), ..
            } => {
                self.specialize_expr_in_place(expr, fn_ret_hint);
            }
            Stmt::Break {
                value: Some(expr), ..
            } => {
                self.specialize_expr_in_place(expr, None);
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                self.specialize_expr_in_place(condition, Some(&HrType::Bool));
                let prev = self.var_env.clone();
                for s in then_body {
                    self.specialize_stmt_in_place(s, fn_ret_hint);
                }
                self.var_env = prev.clone();
                for (cond, body) in else_if_clauses {
                    self.specialize_expr_in_place(cond, Some(&HrType::Bool));
                    let sub_prev = self.var_env.clone();
                    for s in body {
                        self.specialize_stmt_in_place(s, fn_ret_hint);
                    }
                    self.var_env = sub_prev;
                }
                if let Some(eb) = else_body {
                    let sub_prev = self.var_env.clone();
                    for s in eb {
                        self.specialize_stmt_in_place(s, fn_ret_hint);
                    }
                    self.var_env = sub_prev;
                }
            }
            Stmt::While {
                condition, body, ..
            } => {
                self.specialize_expr_in_place(condition, Some(&HrType::Bool));
                let prev = self.var_env.clone();
                for s in body {
                    self.specialize_stmt_in_place(s, fn_ret_hint);
                }
                self.var_env = prev;
            }
            Stmt::For {
                variable,
                iterable,
                body,
                ..
            } => {
                self.specialize_expr_in_place(iterable, None);
                let elem_ty = match infer_expr_type_ctx(self, iterable) {
                    HrType::Array(inner) => *inner,
                    HrType::Str => HrType::Char,
                    _ => HrType::Int,
                };
                let prev = self.var_env.clone();
                self.var_env.insert(variable.clone(), elem_ty);
                for s in body {
                    self.specialize_stmt_in_place(s, fn_ret_hint);
                }
                self.var_env = prev;
            }
            Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
                let prev = self.var_env.clone();
                for s in body {
                    self.specialize_stmt_in_place(s, fn_ret_hint);
                }
                self.var_env = prev;
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                self.specialize_expr_in_place(scrutinee, None);
                let scrut_ty = infer_expr_type_ctx(self, scrutinee);
                for arm in arms {
                    self.specialize_match_arm_in_place(arm, &scrut_ty, fn_ret_hint, None);
                }
            }
            Stmt::Destructure {
                pattern, ty, value, ..
            } => {
                if let Some(t) = ty {
                    *t = self.rewrite_concrete_type(t);
                }
                self.specialize_expr_in_place(value, ty.as_ref());
                let val_ty = ty
                    .clone()
                    .unwrap_or_else(|| infer_expr_type_ctx(self, value));
                self.specialize_pattern_in_place(pattern, &val_ty);
            }
            Stmt::Return { value: None, .. }
            | Stmt::Break { value: None, .. }
            | Stmt::Continue { .. }
            | Stmt::ReadIn { .. }
            | Stmt::Ghosted { .. } => {}
        }
    }

    fn specialize_match_arm_in_place(
        &mut self,
        arm: &mut MatchArm,
        scrut_ty: &HrType,
        fn_ret_hint: Option<&HrType>,
        arm_val_hint: Option<&HrType>,
    ) {
        let prev = self.var_env.clone();
        self.specialize_pattern_in_place(&mut arm.pattern, scrut_ty);
        let len = arm.body.len();
        for (idx, s) in arm.body.iter_mut().enumerate() {
            if idx + 1 == len {
                if let (Stmt::ExprStmt { expr, .. }, Some(vh)) = (&mut *s, arm_val_hint) {
                    self.specialize_expr_in_place(expr, Some(vh));
                    continue;
                }
            }
            self.specialize_stmt_in_place(s, fn_ret_hint);
        }
        self.var_env = prev;
    }

    fn specialize_pattern_in_place(&mut self, pattern: &mut Pattern, scrut_ty: &HrType) {
        match pattern {
            Pattern::Ident(name) => {
                self.var_env.insert(name.clone(), scrut_ty.clone());
            }
            Pattern::Literal(expr) => {
                self.specialize_expr_in_place(expr, Some(scrut_ty));
            }
            Pattern::Some(inner) => {
                let inner_ty = match scrut_ty {
                    HrType::Option(t) => (**t).clone(),
                    _ => HrType::Int,
                };
                self.specialize_pattern_in_place(inner, &inner_ty);
            }
            Pattern::Ok(inner) => {
                let ok_ty = match scrut_ty {
                    HrType::Result(ok, _) => (**ok).clone(),
                    _ => HrType::Int,
                };
                self.specialize_pattern_in_place(inner, &ok_ty);
            }
            Pattern::Err(inner) => {
                let err_ty = match scrut_ty {
                    HrType::Result(_, err) => (**err).clone(),
                    _ => HrType::Int,
                };
                self.specialize_pattern_in_place(inner, &err_ty);
            }
            Pattern::Tuple(elems) => {
                if let HrType::Tuple(tys) = scrut_ty {
                    for (p, t) in elems.iter_mut().zip(tys.iter()) {
                        self.specialize_pattern_in_place(p, t);
                    }
                } else {
                    for p in elems {
                        self.specialize_pattern_in_place(p, &HrType::Int);
                    }
                }
            }
            Pattern::Struct { fields, .. } => {
                for (_, p) in fields {
                    self.specialize_pattern_in_place(p, &HrType::Int);
                }
            }
            Pattern::Variant { path, bindings } => {
                if let HrType::Named(concrete_enum) = unwrap_ref_type(scrut_ty.clone()) {
                    if let Some(edecl) = self
                        .table
                        .instantiated_enums
                        .get(&concrete_enum)
                        .or_else(|| self.table.concrete_enums.get(&concrete_enum))
                        .or_else(|| self.table.generic_enums.get(&concrete_enum))
                        .cloned()
                    {
                        let vname = path.last().cloned().unwrap_or_else(String::new);
                        if let Some(vdecl) = edecl.variants.iter().find(|v| v.name == vname) {
                            if path.len() == 2
                                && self.table.instantiated_enums.contains_key(&concrete_enum)
                                && self.table.generic_enums.contains_key(&path[0])
                            {
                                path[0] = concrete_enum.clone();
                            } else if path.len() == 1
                                && self.table.instantiated_enums.contains_key(&concrete_enum)
                            {
                                *path = vec![concrete_enum.clone(), vname];
                            }
                            for (bp, ft) in bindings.iter_mut().zip(vdecl.fields.iter()) {
                                self.specialize_pattern_in_place(bp, ft);
                            }
                            return;
                        }
                    }
                }
                for bp in bindings {
                    self.specialize_pattern_in_place(bp, &HrType::Int);
                }
            }
            Pattern::Wildcard | Pattern::None => {}
        }
    }

    pub(crate) fn specialize_expr_in_place(
        &mut self,
        expr: &mut Expr,
        expected_ty: Option<&HrType>,
    ) {
        match expr {
            Expr::StructLit { name, fields, .. } => {
                if let Some(tmpl) = self.table.generic_structs.get(name).cloned() {
                    let mut subst = HashMap::default();
                    let formal_self = HrType::Generic(
                        name.clone(),
                        tmpl.type_params
                            .iter()
                            .map(|tp| HrType::Named(tp.clone()))
                            .collect(),
                    );
                    if let Some(exp) = expected_ty {
                        unify_types_with_origins(
                            &formal_self,
                            exp,
                            &tmpl.type_params,
                            &self.table.concrete_origins,
                            &mut subst,
                        );
                    }
                    for (idx, (fname, fexpr)) in fields.iter_mut().enumerate() {
                        let formal_field = tmpl
                            .fields
                            .iter()
                            .find(|fd| fd.name == *fname)
                            .or_else(|| tmpl.fields.get(idx));
                        let field_hint = formal_field.map(|fd| substitute_type(&fd.ty, &subst));
                        let concrete_hint = field_hint.as_ref().filter(
                            |ht| !matches!(ht, HrType::Named(n) if tmpl.type_params.contains(n)),
                        );
                        self.specialize_expr_in_place(fexpr, concrete_hint);
                        if let Some(fd) = formal_field {
                            let actual_ty = infer_expr_type_ctx(self, fexpr);
                            unify_types_with_origins(
                                &fd.ty,
                                &actual_ty,
                                &tmpl.type_params,
                                &self.table.concrete_origins,
                                &mut subst,
                            );
                        }
                    }
                    let concrete_args: Vec<HrType> = tmpl
                        .type_params
                        .iter()
                        .map(|tp| HrType::or_int(subst.get(tp).cloned()))
                        .collect();
                    *name = self.instantiate_struct(name, &concrete_args);
                } else {
                    let field_hints: HashMap<String, HrType> = self
                        .table
                        .concrete_structs
                        .get(name)
                        .or_else(|| self.table.instantiated_structs.get(name))
                        .map_or_else(HashMap::default, |s| {
                            s.fields
                                .iter()
                                .map(|f| (f.name.clone(), f.ty.clone()))
                                .collect()
                        });
                    for (fname, fexpr) in fields {
                        self.specialize_expr_in_place(fexpr, field_hints.get(fname));
                    }
                }
            }
            Expr::Call {
                callee, args, span, ..
            } => {
                self.specialize_call_in_place(callee, args, *span, expected_ty);
            }
            Expr::MethodCall {
                receiver,
                method,
                args,
                ..
            } => {
                self.specialize_expr_in_place(receiver, None);
                for arg in args.iter_mut() {
                    self.specialize_expr_in_place(arg, None);
                }
                self.try_specialize_instance_method(receiver, method, args, expected_ty);
            }
            Expr::FieldAccess {
                object,
                field,
                span,
            } => {
                if let Expr::Ident { name: ename, .. } = object.as_ref() {
                    if let Some(mangled_enum) =
                        self.try_specialize_unit_enum_variant(ename, field, expected_ty)
                    {
                        *expr = Expr::PathExpr {
                            segments: vec![mangled_enum, field.clone()],
                            span: *span,
                        };
                        return;
                    }
                }
                self.specialize_expr_in_place(object, None);
            }
            Expr::PathExpr { segments, .. } if segments.len() == 2 => {
                if let Some(mangled_enum) =
                    self.try_specialize_unit_enum_variant(&segments[0], &segments[1], expected_ty)
                {
                    segments[0] = mangled_enum;
                }
            }
            Expr::Cast {
                value, target_type, ..
            } => {
                *target_type = self.rewrite_concrete_type(target_type);
                self.specialize_expr_in_place(value, None);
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
                self.specialize_expr_in_place(left, None);
                self.specialize_expr_in_place(right, None);
            }
            Expr::UnaryOp { operand: inner, .. }
            | Expr::Some { value: inner, .. }
            | Expr::Ok { value: inner, .. }
            | Expr::Err { value: inner, .. }
            | Expr::Ref { value: inner, .. }
            | Expr::RefMut { value: inner, .. }
            | Expr::Deref { value: inner, .. }
            | Expr::Rebound { value: inner, .. }
            | Expr::Length { value: inner, .. }
            | Expr::TryPropagate { value: inner, .. }
            | Expr::Withdraw {
                collection: inner, ..
            }
            | Expr::Loot { handle: inner, .. } => {
                self.specialize_expr_in_place(inner, None);
            }
            Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
                for e in elements {
                    self.specialize_expr_in_place(e, None);
                }
            }
            Expr::HashMapLit { entries, .. } => {
                for (k, v) in entries {
                    self.specialize_expr_in_place(k, None);
                    self.specialize_expr_in_place(v, None);
                }
            }
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            } => {
                self.specialize_expr_in_place(condition, Some(&HrType::Bool));
                let prev = self.var_env.clone();
                for s in then_body {
                    self.specialize_stmt_in_place(s, None);
                }
                self.var_env = prev.clone();
                for s in else_body {
                    self.specialize_stmt_in_place(s, None);
                }
                self.var_env = prev;
            }
            Expr::MatchExpr {
                scrutinee, arms, ..
            } => {
                self.specialize_expr_in_place(scrutinee, None);
                let scrut_ty = infer_expr_type_ctx(self, scrutinee);
                for arm in arms {
                    self.specialize_match_arm_in_place(arm, &scrut_ty, None, expected_ty);
                }
            }
            Expr::Closure { params, body, .. } => {
                let prev = self.var_env.clone();
                for p in params {
                    p.ty = self.rewrite_concrete_type(&p.ty);
                    self.var_env.insert(p.name.clone(), p.ty.clone());
                }
                self.specialize_expr_in_place(body, None);
                self.var_env = prev;
            }
            Expr::Lambda { params, body, .. } => {
                let prev = self.var_env.clone();
                for p in params {
                    p.ty = self.rewrite_concrete_type(&p.ty);
                    self.var_env.insert(p.name.clone(), p.ty.clone());
                }
                for s in body {
                    self.specialize_stmt_in_place(s, None);
                }
                self.var_env = prev;
            }
            Expr::StringInterpolation { parts, .. } => {
                for p in parts {
                    if let StringPart::Expr(e) = p {
                        self.specialize_expr_in_place(e, None);
                    }
                }
            }
            Expr::SideQuest { body, .. } => {
                let prev = self.var_env.clone();
                for s in body {
                    self.specialize_stmt_in_place(s, None);
                }
                self.var_env = prev;
            }
            Expr::IntLit { .. }
            | Expr::FloatLit { .. }
            | Expr::StringLit { .. }
            | Expr::CharLit { .. }
            | Expr::BoolLit { .. }
            | Expr::Ident { .. }
            | Expr::None { .. }
            | Expr::SelfRef { .. }
            | Expr::PathExpr { .. }
            | Expr::TemplateLit { .. } => {}
        }
    }

    fn try_specialize_unit_enum_variant(
        &mut self,
        ename: &str,
        vname: &str,
        expected_ty: Option<&HrType>,
    ) -> Option<String> {
        let tmpl = self.table.generic_enums.get(ename)?.clone();
        let variant = tmpl.variants.iter().find(|v| v.name == *vname)?;
        if !variant.fields.is_empty() {
            return None;
        }
        let mut subst = HashMap::default();
        if let Some(exp) = expected_ty {
            let formal = HrType::Generic(
                ename.to_string(),
                tmpl.type_params
                    .iter()
                    .map(|tp| HrType::Named(tp.clone()))
                    .collect(),
            );
            unify_types_with_origins(
                &formal,
                exp,
                &tmpl.type_params,
                &self.table.concrete_origins,
                &mut subst,
            );
        }
        let concrete_args: Vec<HrType> = tmpl
            .type_params
            .iter()
            .map(|tp| HrType::or_int(subst.get(tp).cloned()))
            .collect();
        Some(self.instantiate_enum(ename, &concrete_args))
    }

    fn specialize_call_in_place(
        &mut self,
        callee: &mut Box<Expr>,
        args: &mut [Expr],
        span: crate::span::Span,
        expected_ty: Option<&HrType>,
    ) {
        let qualified_pair: Option<(String, String)> = match callee.as_ref() {
            Expr::PathExpr { segments, .. } if segments.len() == 2 => {
                Some((segments[0].clone(), segments[1].clone()))
            }
            Expr::FieldAccess { object, field, .. } => {
                if let Expr::Ident { name, .. } = object.as_ref() {
                    if !self.var_env.contains_key(name) {
                        Some((name.clone(), field.clone()))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            _ => None,
        };

        if let Some((owner, member)) = qualified_pair {
            for arg in args.iter_mut() {
                self.specialize_expr_in_place(arg, None);
            }
            if let Some(etmpl) = self.table.generic_enums.get(&owner).cloned() {
                if let Some(vdecl) = etmpl.variants.iter().find(|v| v.name == member) {
                    let mut subst = HashMap::default();
                    if let Some(exp) = expected_ty {
                        let formal = HrType::Generic(
                            owner.clone(),
                            etmpl
                                .type_params
                                .iter()
                                .map(|tp| HrType::Named(tp.clone()))
                                .collect(),
                        );
                        unify_types_with_origins(
                            &formal,
                            exp,
                            &etmpl.type_params,
                            &self.table.concrete_origins,
                            &mut subst,
                        );
                    }
                    for (formal_ft, arg_expr) in vdecl.fields.iter().zip(args.iter()) {
                        let actual_ty = infer_expr_type_ctx(self, arg_expr);
                        unify_types_with_origins(
                            formal_ft,
                            &actual_ty,
                            &etmpl.type_params,
                            &self.table.concrete_origins,
                            &mut subst,
                        );
                    }
                    let concrete_args: Vec<HrType> = etmpl
                        .type_params
                        .iter()
                        .map(|tp| HrType::or_int(subst.get(tp).cloned()))
                        .collect();
                    let mangled_enum = self.instantiate_enum(&owner, &concrete_args);
                    **callee = Expr::PathExpr {
                        segments: vec![mangled_enum, member],
                        span,
                    };
                    return;
                }
            }

            if let Some(stmpl) = self.table.generic_structs.get(&owner).cloned() {
                if let Some((mangled_owner, spec_method)) = self
                    .try_specialize_static_generic_method(
                        &owner,
                        &stmpl.type_params,
                        &member,
                        args,
                        expected_ty,
                    )
                {
                    **callee = Expr::PathExpr {
                        segments: vec![mangled_owner, spec_method],
                        span,
                    };
                    return;
                }
            }

            if self
                .table
                .generic_impl_methods
                .contains_key(&(owner.clone(), member.clone()))
            {
                if let Some(spec_method) =
                    self.specialize_generic_method_on_target(&owner, &member, args, expected_ty)
                {
                    **callee = Expr::PathExpr {
                        segments: vec![owner, spec_method],
                        span,
                    };
                    return;
                }
            }
        }

        if let Expr::Ident { name, .. } = callee.as_mut() {
            if let Some(tmpl) = self.table.generic_functions.get(name).cloned() {
                for arg in args.iter_mut() {
                    let is_untyped_unit_variant = match arg {
                        Expr::PathExpr { segments, .. } if segments.len() == 2 => {
                            self.table.generic_enums.contains_key(&segments[0])
                        }
                        Expr::FieldAccess { object, .. } => matches!(
                            object.as_ref(),
                            Expr::Ident { name: en, .. } if self.table.generic_enums.contains_key(en)
                        ),
                        _ => false,
                    };
                    if !is_untyped_unit_variant {
                        self.specialize_expr_in_place(arg, None);
                    }
                }
                let mut subst = HashMap::default();
                if let (Some(ret_formal), Some(ret_actual)) = (&tmpl.return_type, expected_ty) {
                    unify_types_with_origins(
                        ret_formal,
                        ret_actual,
                        &tmpl.type_params,
                        &self.table.concrete_origins,
                        &mut subst,
                    );
                }
                for (param, arg_expr) in tmpl.params.iter().zip(args.iter()) {
                    let arg_ty = infer_expr_type_ctx(self, arg_expr);
                    unify_types_with_origins(
                        &param.ty,
                        &arg_ty,
                        &tmpl.type_params,
                        &self.table.concrete_origins,
                        &mut subst,
                    );
                }
                for tp in &tmpl.type_params {
                    subst.entry(tp.clone()).or_insert(HrType::Int);
                }
                let concrete_args: Vec<HrType> = tmpl
                    .type_params
                    .iter()
                    .map(|tp| HrType::or_int(subst.get(tp).cloned()))
                    .collect();
                for (param, arg_expr) in tmpl.params.iter().zip(args.iter_mut()) {
                    let expected_param_ty =
                        self.rewrite_concrete_type(&substitute_type(&param.ty, &subst));
                    self.specialize_expr_in_place(arg_expr, Some(&expected_param_ty));
                }
                *name = self.instantiate_function(name, &concrete_args);
                return;
            }
            for arg in args.iter_mut() {
                self.specialize_expr_in_place(arg, None);
            }
            return;
        }

        if let Expr::FieldAccess { object, field, .. } = callee.as_mut() {
            self.specialize_expr_in_place(object, None);
            for arg in args.iter_mut() {
                self.specialize_expr_in_place(arg, None);
            }
            self.try_specialize_instance_method(object, field, args, expected_ty);
            return;
        }

        self.specialize_expr_in_place(callee, None);
        for arg in args.iter_mut() {
            self.specialize_expr_in_place(arg, None);
        }
    }

    fn try_specialize_static_generic_method(
        &mut self,
        owner: &str,
        owner_tps: &[String],
        method_name: &str,
        args: &[Expr],
        expected_ty: Option<&HrType>,
    ) -> Option<(String, String)> {
        let generic_impls = self.table.generic_impls.clone();
        for imp in &generic_impls {
            let matches_owner = match &imp.target_type {
                HrType::Generic(tname, _) | HrType::Named(tname) => tname == owner,
                _ => false,
            };
            if !matches_owner {
                continue;
            }
            let Some(m) = imp.methods.iter().find(|m| m.name == method_name) else {
                continue;
            };
            let mut all_tps: Vec<String> = if imp.type_params.is_empty() {
                owner_tps.to_vec()
            } else {
                imp.type_params.clone()
            };
            for mtp in &m.type_params {
                if !all_tps.contains(mtp) {
                    all_tps.push(mtp.clone());
                }
            }
            let mut subst = HashMap::default();
            if let (Some(ret_formal), Some(ret_actual)) = (&m.return_type, expected_ty) {
                let formal = if *ret_formal == HrType::SelfType {
                    match &imp.target_type {
                        HrType::Generic(_, _) => imp.target_type.clone(),
                        _ => HrType::Generic(
                            owner.to_string(),
                            owner_tps.iter().map(|t| HrType::Named(t.clone())).collect(),
                        ),
                    }
                } else {
                    ret_formal.clone()
                };
                unify_types_with_origins(
                    &formal,
                    ret_actual,
                    &all_tps,
                    &self.table.concrete_origins,
                    &mut subst,
                );
            }
            for (param, arg) in m
                .params
                .iter()
                .filter(|p| p.name != "self")
                .zip(args.iter())
            {
                let arg_ty = infer_expr_type_ctx(self, arg);
                unify_types_with_origins(
                    &param.ty,
                    &arg_ty,
                    &all_tps,
                    &self.table.concrete_origins,
                    &mut subst,
                );
            }
            let struct_args: Vec<HrType> = match &imp.target_type {
                HrType::Generic(_, targs) => targs
                    .iter()
                    .map(|ta| substitute_type(ta, &subst))
                    .map(|ta| match ta {
                        HrType::Named(ref n) if all_tps.contains(n) => HrType::Int,
                        other => other,
                    })
                    .collect(),
                _ => owner_tps
                    .iter()
                    .map(|tp| HrType::or_int(subst.get(tp).cloned()))
                    .collect(),
            };
            let mangled_owner = self.instantiate_struct(owner, &struct_args);
            let final_method = if m.type_params.is_empty() {
                method_name.to_string()
            } else {
                let m_args: Vec<HrType> = m
                    .type_params
                    .iter()
                    .map(|tp| HrType::or_int(subst.get(tp).cloned()))
                    .collect();
                self.instantiate_impl_method(&mangled_owner, method_name, &m_args)
                    .unwrap_or_else(|| method_name.to_string())
            };
            return Some((mangled_owner, final_method));
        }
        None
    }

    fn try_specialize_instance_method(
        &mut self,
        receiver: &Expr,
        method: &mut String,
        args: &[Expr],
        expected_ty: Option<&HrType>,
    ) {
        let recv_ty = unwrap_ref_type(infer_expr_type_ctx(self, receiver));
        if let HrType::Named(concrete_target) = recv_ty {
            if let Some(spec) = self.specialize_generic_method_on_target(
                &concrete_target,
                method,
                args,
                expected_ty,
            ) {
                *method = spec;
            }
        }
    }

    fn specialize_generic_method_on_target(
        &mut self,
        concrete_target: &str,
        method_name: &str,
        args: &[Expr],
        expected_ty: Option<&HrType>,
    ) -> Option<String> {
        let tmpl = self
            .table
            .generic_impl_methods
            .get(&(concrete_target.to_string(), method_name.to_string()))?
            .clone();
        let mut subst = HashMap::default();
        if let (Some(ret_formal), Some(ret_actual)) = (&tmpl.return_type, expected_ty) {
            unify_types_with_origins(
                ret_formal,
                ret_actual,
                &tmpl.type_params,
                &self.table.concrete_origins,
                &mut subst,
            );
        }
        for (param, arg) in tmpl
            .params
            .iter()
            .filter(|p| p.name != "self")
            .zip(args.iter())
        {
            let arg_ty = infer_expr_type_ctx(self, arg);
            unify_types_with_origins(
                &param.ty,
                &arg_ty,
                &tmpl.type_params,
                &self.table.concrete_origins,
                &mut subst,
            );
        }
        let m_args: Vec<HrType> = tmpl
            .type_params
            .iter()
            .map(|tp| HrType::or_int(subst.get(tp).cloned()))
            .collect();
        self.instantiate_impl_method(concrete_target, method_name, &m_args)
    }
}
