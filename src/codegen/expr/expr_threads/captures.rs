//! Free-variable capture analysis and return-type inference for LLVM `side_quest` blocks.

use rustc_hash::FxHashSet as HashSet;

use super::super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CaptureOwnershipKind {
    CopyValue,
    DupString,
    CloneHandle,
    MoveOwned,
}

pub(super) struct CapturedOuterVar<'ctx> {
    pub(super) resolved_name: String,
    pub(super) outer_ptr: PointerValue<'ctx>,
    pub(super) llvm_ty: BasicTypeEnum<'ctx>,
    pub(super) hr_ty: Option<HrType>,
    pub(super) ownership_kind: CaptureOwnershipKind,
}

fn classify_capture_ownership(
    cg: &Codegen<'_>,
    llvm_ty: BasicTypeEnum<'_>,
    hr_ty: Option<&HrType>,
) -> CaptureOwnershipKind {
    match hr_ty.map(|t| resolve_codegen_alias(cg, t)) {
        Some(HrType::Str) => CaptureOwnershipKind::DupString,
        Some(HrType::Array(_) | HrType::HashMap(_, _)) if llvm_ty.is_int_type() => {
            CaptureOwnershipKind::CloneHandle
        }
        Some(HrType::Named(name)) if cg.crashout_types.contains(name) || cg.is_enum(name) => {
            CaptureOwnershipKind::MoveOwned
        }
        None if llvm_ty.is_pointer_type() => CaptureOwnershipKind::DupString,
        _ => CaptureOwnershipKind::CopyValue,
    }
}

struct FreeVarCollector<'a, 'ctx> {
    cg: &'a Codegen<'ctx>,
    seen: HashSet<String>,
    captures: Vec<CapturedOuterVar<'ctx>>,
}

impl<'a, 'ctx> FreeVarCollector<'a, 'ctx> {
    fn record_outer(&mut self, name: &str, bound: &HashSet<String>) {
        if bound.contains(name) {
            return;
        }
        let resolved = self.cg.resolve_var_name(name);
        if bound.contains(&resolved) || self.seen.contains(&resolved) {
            return;
        }
        let Some(&outer_ptr) = self.cg.variables.get(&resolved) else {
            return;
        };
        let llvm_ty = self
            .cg
            .var_types
            .get(&resolved)
            .copied()
            .unwrap_or_else(|| self.cg.i64_type().into());
        let hr_ty = self.cg.var_hr_types.get(&resolved).cloned();
        let ownership_kind = classify_capture_ownership(self.cg, llvm_ty, hr_ty.as_ref());
        self.seen.insert(resolved.clone());
        self.captures.push(CapturedOuterVar {
            resolved_name: resolved,
            outer_ptr,
            llvm_ty,
            hr_ty,
            ownership_kind,
        });
    }

    fn collect_pat_bound(pat: &crate::ast::Pattern, bound: &mut HashSet<String>) {
        use crate::ast::Pattern as P;
        match pat {
            P::Ident(n) => {
                bound.insert(n.clone());
            }
            P::Some(i) | P::Ok(i) | P::Err(i) => Self::collect_pat_bound(i, bound),
            P::Variant { bindings, .. } | P::Tuple(bindings) => {
                bindings
                    .iter()
                    .for_each(|b| Self::collect_pat_bound(b, bound));
            }
            P::Struct { fields, .. } => {
                fields
                    .iter()
                    .for_each(|(_, b)| Self::collect_pat_bound(b, bound));
            }
            P::Wildcard | P::None | P::Literal(_) => {}
        }
    }

    fn scan_arms(&mut self, arms: &[crate::ast::MatchArm], bound: &HashSet<String>) {
        for arm in arms {
            let mut ab = bound.clone();
            Self::collect_pat_bound(&arm.pattern, &mut ab);
            self.scan_stmts(&arm.body, &mut ab);
        }
    }

    fn scan_params(
        &mut self,
        params: &[crate::ast::Param],
        bound: &HashSet<String>,
    ) -> HashSet<String> {
        let mut cb = bound.clone();
        for p in params {
            if let Some(ref def) = p.default_value {
                self.scan_expr(def, &cb);
            }
            cb.insert(p.name.clone());
        }
        cb
    }

    fn scan_parts(&mut self, parts: &[crate::ast::StringPart], bound: &HashSet<String>) {
        for part in parts {
            if let crate::ast::StringPart::Expr(inner) = part {
                self.scan_expr(inner, bound);
            }
        }
    }

    fn scan_stmts(&mut self, stmts: &[crate::ast::Stmt], bound: &mut HashSet<String>) {
        use crate::ast::Stmt as S;
        for stmt in stmts {
            match stmt {
                S::VarDecl { name, value, .. } | S::ConstDecl { name, value, .. } => {
                    self.scan_expr(value, bound);
                    bound.insert(name.clone());
                }
                S::Destructure { pattern, value, .. } => {
                    self.scan_expr(value, bound);
                    Self::collect_pat_bound(pattern, bound);
                }
                S::Assignment { target, value, .. } => {
                    self.scan_expr(target, bound);
                    self.scan_expr(value, bound);
                }
                S::ExprStmt { expr, .. } | S::Print { expr, .. } | S::PrintErr { expr, .. } => {
                    self.scan_expr(expr, bound);
                }
                S::ReadIn { target, .. } => {
                    bound.insert(target.clone());
                }
                S::Return { value, .. } | S::Break { value, .. } => {
                    if let Some(e) = value {
                        self.scan_expr(e, bound);
                    }
                }
                S::If {
                    condition: c,
                    then_body: tb,
                    else_if_clauses: eic,
                    else_body: eb,
                    ..
                } => {
                    self.scan_expr(c, bound);
                    self.scan_stmts(tb, &mut bound.clone());
                    for (ec, b) in eic {
                        self.scan_expr(ec, bound);
                        self.scan_stmts(b, &mut bound.clone());
                    }
                    if let Some(b) = eb {
                        self.scan_stmts(b, &mut bound.clone());
                    }
                }
                S::While {
                    condition: c,
                    body: b,
                    ..
                } => {
                    self.scan_expr(c, bound);
                    self.scan_stmts(b, &mut bound.clone());
                }
                S::For {
                    variable: v,
                    iterable: it,
                    body: b,
                    ..
                } => {
                    self.scan_expr(it, bound);
                    let mut fb = bound.clone();
                    fb.insert(v.clone());
                    self.scan_stmts(b, &mut fb);
                }
                S::Loop { body: b, .. } | S::Block { stmts: b, .. } => {
                    self.scan_stmts(b, &mut bound.clone())
                }
                S::Match {
                    scrutinee: s, arms, ..
                } => {
                    self.scan_expr(s, bound);
                    self.scan_arms(arms, bound);
                }
                S::Continue { .. } | S::Ghosted { .. } => {}
            }
        }
    }

    fn scan_expr(&mut self, expr: &Expr, bound: &HashSet<String>) {
        use Expr as E;
        match expr {
            E::IntLit { .. }
            | E::FloatLit { .. }
            | E::StringLit { .. }
            | E::CharLit { .. }
            | E::BoolLit { .. }
            | E::None { .. }
            | E::PathExpr { .. } => {}
            E::Ident { name, .. } => {
                if self.cg.find_variant(std::slice::from_ref(name)).is_none() {
                    self.record_outer(name, bound);
                }
            }
            E::SelfRef { .. } => {
                for s in [crate::middle::PARAM_SELF, crate::middle::PARAM_ME] {
                    if self.cg.variables.contains_key(&self.cg.resolve_var_name(s)) {
                        self.record_outer(s, bound);
                        break;
                    }
                }
            }
            E::BinaryOp {
                left: a, right: b, ..
            }
            | E::Index {
                object: a,
                index: b,
                ..
            }
            | E::Range {
                start: a, end: b, ..
            }
            | E::RangeInclusive {
                start: a, end: b, ..
            }
            | E::Yeet {
                collection: a,
                value: b,
                ..
            } => {
                self.scan_expr(a, bound);
                self.scan_expr(b, bound);
            }
            E::UnaryOp { operand: e, .. }
            | E::FieldAccess { object: e, .. }
            | E::Some { value: e, .. }
            | E::Ok { value: e, .. }
            | E::Err { value: e, .. }
            | E::Ref { value: e, .. }
            | E::RefMut { value: e, .. }
            | E::Deref { value: e, .. }
            | E::Rebound { value: e, .. }
            | E::Cast { value: e, .. }
            | E::Length { value: e, .. }
            | E::TryPropagate { value: e, .. }
            | E::Withdraw { collection: e, .. }
            | E::Loot { handle: e, .. } => self.scan_expr(e, bound),
            E::Call { callee, args, .. } => {
                let skip_fn = matches!(callee.as_ref(), E::Ident { name, .. } if !args.is_empty()
                && self.cg.resolve_function_name(name, &self.cg.current_namespace).is_some()
                && !matches!(
                    self.cg
                        .var_hr_types
                        .get(&self.cg.resolve_var_name(name))
                        .map(|t| resolve_codegen_alias(self.cg, t)),
                    Some(HrType::Function(..))
                ));
                if !skip_fn {
                    self.scan_expr(callee, bound);
                }
                args.iter().for_each(|a| self.scan_expr(a, bound));
            }
            E::MethodCall {
                receiver: r, args, ..
            } => {
                self.scan_expr(r, bound);
                args.iter().for_each(|a| self.scan_expr(a, bound));
            }
            E::ArrayLit { elements, .. } | E::TupleLit { elements, .. } => {
                elements.iter().for_each(|e| self.scan_expr(e, bound));
            }
            E::HashMapLit { entries, .. } => {
                entries.iter().for_each(|(k, v)| {
                    self.scan_expr(k, bound);
                    self.scan_expr(v, bound);
                });
            }
            E::StructLit { fields, .. } => {
                fields.iter().for_each(|(_, v)| self.scan_expr(v, bound));
            }
            E::IfExpr {
                condition: c,
                then_body: t,
                else_body: el,
                ..
            } => {
                self.scan_expr(c, bound);
                self.scan_stmts(t, &mut bound.clone());
                self.scan_stmts(el, &mut bound.clone());
            }
            E::MatchExpr {
                scrutinee: s, arms, ..
            } => {
                self.scan_expr(s, bound);
                self.scan_arms(arms, bound);
            }
            E::Closure { params, body, .. } => {
                let cb = self.scan_params(params, bound);
                self.scan_expr(body, &cb);
            }
            E::Lambda { params, body, .. } => {
                let mut cb = self.scan_params(params, bound);
                self.scan_stmts(body, &mut cb);
            }
            E::StringInterpolation { parts, .. } => self.scan_parts(parts, bound),
            E::TemplateLit { source, span } => {
                if let Some(parts) =
                    crate::middle::parse_template_interpolation_parts_with_span(source, *span)
                {
                    self.scan_parts(&parts, bound);
                }
            }
            E::SideQuest { body, .. } => self.scan_stmts(body, &mut bound.clone()),
        }
    }
}

pub(super) fn collect_free_vars_in_stmts<'ctx>(
    cg: &Codegen<'ctx>,
    body: &[crate::ast::Stmt],
) -> Vec<CapturedOuterVar<'ctx>> {
    let mut collector = FreeVarCollector {
        cg,
        seen: HashSet::default(),
        captures: Vec::new(),
    };
    collector.scan_stmts(body, &mut HashSet::default());
    collector.captures
}

fn bind_stmt_local_hr_type<'ctx>(cg: &mut Codegen<'ctx>, stmt: &crate::ast::Stmt) {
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
        Stmt::ConstDecl {
            name, ty, value, ..
        } => {
            let eff = if *ty != HrType::Int {
                ty.clone()
            } else {
                infer_hr_type(cg, value).unwrap_or_else(|| ty.clone())
            };
            cg.var_hr_types.insert(name.clone(), eff);
        }
        Stmt::ReadIn { target, .. } => {
            cg.var_hr_types.insert(target.clone(), HrType::Str);
        }
        _ => {}
    }
}

fn scan_explicit_return_hr_type<'ctx>(
    cg: &mut Codegen<'ctx>,
    stmts: &[crate::ast::Stmt],
) -> Option<HrType> {
    use crate::ast::Stmt;
    let saved_types = cg.var_hr_types.clone();
    let mut found: Option<HrType> = None;

    for stmt in stmts {
        match stmt {
            Stmt::VarDecl { .. } | Stmt::ConstDecl { .. } | Stmt::ReadIn { .. } => {
                bind_stmt_local_hr_type(cg, stmt);
            }
            Stmt::Return {
                value: Some(expr), ..
            } => {
                found = infer_hr_type(cg, expr);
            }
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                found = scan_explicit_return_hr_type(cg, then_body)
                    .or_else(|| {
                        else_if_clauses
                            .iter()
                            .find_map(|(_, b)| scan_explicit_return_hr_type(cg, b))
                    })
                    .or_else(|| {
                        else_body
                            .as_deref()
                            .and_then(|eb| scan_explicit_return_hr_type(cg, eb))
                    });
            }
            Stmt::While { body, .. }
            | Stmt::For { body, .. }
            | Stmt::Loop { body, .. }
            | Stmt::Block { stmts: body, .. } => {
                found = scan_explicit_return_hr_type(cg, body);
            }
            Stmt::Match { arms, .. } => {
                found = arms
                    .iter()
                    .find_map(|a| scan_explicit_return_hr_type(cg, &a.body));
            }
            _ => {}
        }
        if found.is_some() {
            break;
        }
    }

    cg.var_hr_types = saved_types;
    found
}

fn infer_tail_value_hr_type<'ctx>(
    cg: &mut Codegen<'ctx>,
    stmts: &[crate::ast::Stmt],
) -> Option<HrType> {
    use crate::ast::Stmt;
    let (last, prefix) = stmts.split_last()?;
    let saved_types = cg.var_hr_types.clone();
    for stmt in prefix {
        bind_stmt_local_hr_type(cg, stmt);
    }
    let found = match last {
        Stmt::ExprStmt { expr, .. } => infer_hr_type(cg, expr),
        Stmt::Block { stmts: inner, .. } => infer_tail_value_hr_type(cg, inner),
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body: Some(eb),
            ..
        } => infer_tail_value_hr_type(cg, then_body)
            .or_else(|| {
                else_if_clauses
                    .iter()
                    .find_map(|(_, b)| infer_tail_value_hr_type(cg, b))
            })
            .or_else(|| infer_tail_value_hr_type(cg, eb)),
        Stmt::Match { arms, .. } => arms
            .iter()
            .find_map(|a| infer_tail_value_hr_type(cg, &a.body)),
        _ => None,
    };
    cg.var_hr_types = saved_types;
    found
}

pub(super) fn infer_side_quest_return_type<'ctx>(
    cg: &mut Codegen<'ctx>,
    body: &[crate::ast::Stmt],
    captures: &[CapturedOuterVar<'ctx>],
) -> HrType {
    let saved = cg.var_hr_types.clone();
    cg.var_hr_types.clear();
    for cap in captures {
        if let Some(ref hr_ty) = cap.hr_ty {
            cg.var_hr_types
                .insert(cap.resolved_name.clone(), hr_ty.clone());
        }
    }
    let ret_ty = HrType::or_void(
        scan_explicit_return_hr_type(cg, body).or_else(|| infer_tail_value_hr_type(cg, body)),
    );
    cg.var_hr_types = saved;
    ret_ty
}

/// Infers a `side_quest` block's return `HrType` directly from the enclosing codegen scope.
pub(crate) fn infer_side_quest_return_type_from_scope<'ctx>(
    cg: &mut Codegen<'ctx>,
    body: &[crate::ast::Stmt],
) -> HrType {
    let captures = collect_free_vars_in_stmts(cg, body);
    infer_side_quest_return_type(cg, body, &captures)
}
