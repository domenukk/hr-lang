//! Statement, pattern, scope, and type-inference rewriting for Wasm MIR preparation.

use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use super::{
    const_eval::mir_const_to_expr, fmt_span, is_inline_compat_intrinsic,
    is_universal_wasm_intrinsic, resolve_alias, PreparedGlobal, PSEUDO_GLOBAL_GET_PREFIX,
    PSEUDO_GLOBAL_SET_PREFIX, PSEUDO_READ_LINE, STAN_ACTIVE_PREFIX,
};
use crate::{
    ast::{types::HrType, BinOp, Expr, MatchArm, Pattern, Stmt, UnaryOp},
    mir::{wasm64::WasmAbiMode, MirConst},
    span::Span,
};

pub(super) struct RewriteCtx {
    pub(super) mode: WasmAbiMode,
    pub(super) type_aliases: BTreeMap<String, HrType>,
    pub(super) structs: BTreeMap<String, Vec<(String, HrType)>>,
    pub(super) all_struct_fields: BTreeSet<String>,
    pub(super) enum_names: BTreeSet<String>,
    pub(super) unit_variants: BTreeSet<String>,
    pub(super) all_variants: BTreeSet<String>,
    pub(super) declared_fns: BTreeSet<String>,
    pub(super) fn_ret_tys: BTreeMap<String, HrType>,
    pub(super) module_names: BTreeSet<String>,
    pub(super) qualified_fn_aliases: BTreeMap<String, String>,
    pub(super) current_mod_prefix: Option<String>,
    pub(super) consts: BTreeMap<String, (HrType, MirConst)>,
    pub(super) mut_globals: BTreeMap<String, PreparedGlobal>,
    pub(super) mut_global_order: Vec<String>,
    pub(super) scopes: Vec<BTreeMap<String, Option<HrType>>>,
    pub(super) needs_read_line: bool,
}

impl RewriteCtx {
    pub(super) fn register_mut_global(&mut self, glob: PreparedGlobal) {
        if !self.mut_globals.contains_key(&glob.name) {
            self.mut_global_order.push(glob.name.clone());
        }
        self.mut_globals.insert(glob.name.clone(), glob);
    }

    pub(super) fn resolve_intra_module_fn(&self, name: &str) -> Option<&str> {
        let pfx = self.current_mod_prefix.as_deref()?;
        let key = format!("{pfx}::{name}");
        self.qualified_fn_aliases.get(&key).map(String::as_str)
    }

    pub(super) fn push_scope(&mut self) {
        self.scopes.push(BTreeMap::new());
    }

    pub(super) fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    pub(super) fn bind_local(&mut self, name: String, ty: Option<HrType>) {
        let resolved = ty.map(|t| resolve_alias(&self.type_aliases, t));
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, resolved);
        }
    }

    pub(super) fn lookup_local(&self, name: &str) -> Option<&Option<HrType>> {
        for scope in self.scopes.iter().rev() {
            if let Some(ty) = scope.get(name) {
                return Some(ty);
            }
        }
        None
    }

    pub(super) fn is_known_intrinsic(&self, name: &str) -> bool {
        if is_universal_wasm_intrinsic(name) {
            return true;
        }
        self.mode == WasmAbiMode::CompatI32 && is_inline_compat_intrinsic(name)
    }

    pub(super) fn infer_expr_type(&self, expr: &Expr) -> Option<HrType> {
        match expr {
            Expr::IntLit { .. } => Some(HrType::Int),
            Expr::FloatLit { .. } => Some(HrType::Float),
            Expr::BoolLit { .. } => Some(HrType::Bool),
            Expr::CharLit { .. } => Some(HrType::Char),
            Expr::StringLit { .. }
            | Expr::TemplateLit { .. }
            | Expr::StringInterpolation { .. } => Some(HrType::Str),
            Expr::Ident { name, .. } => {
                if let Some(ty_opt) = self.lookup_local(name) {
                    return ty_opt.clone();
                }
                if let Some(g) = self.mut_globals.get(name) {
                    return Some(g.ty.clone());
                }
                if let Some((ty, _)) = self.consts.get(name) {
                    return Some(ty.clone());
                }
                None
            }
            Expr::SelfRef { .. } => self
                .lookup_local("me")
                .or_else(|| self.lookup_local("self"))
                .and_then(Clone::clone),
            Expr::StructLit { name, .. } => Some(HrType::Named(name.clone())),
            Expr::Cast { target_type, .. } => {
                Some(resolve_alias(&self.type_aliases, target_type.clone()))
            }
            Expr::BinaryOp {
                op, left, right, ..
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
                    let lt = self.infer_expr_type(left);
                    if lt == Some(HrType::Float)
                        || self.infer_expr_type(right) == Some(HrType::Float)
                    {
                        Some(HrType::Float)
                    } else {
                        lt
                    }
                }
            },
            Expr::UnaryOp { op, operand, .. } => {
                if *op == UnaryOp::Not {
                    Some(HrType::Bool)
                } else {
                    self.infer_expr_type(operand)
                }
            }
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Ident { name, .. } => {
                    if name == PSEUDO_READ_LINE || name == "hr_str_concat" {
                        Some(HrType::Str)
                    } else if let Some(gname) = name.strip_prefix(PSEUDO_GLOBAL_GET_PREFIX) {
                        self.mut_globals.get(gname).map(|g| g.ty.clone())
                    } else {
                        self.fn_ret_tys.get(name).cloned()
                    }
                }
                _ => None,
            },
            Expr::FieldAccess { object, field, .. } => {
                let base = self.infer_expr_type(object)?;
                let struct_name = match base {
                    HrType::Named(n) | HrType::Generic(n, _) => n,
                    HrType::Ref(inner, _) | HrType::RefMut(inner, _) => match *inner {
                        HrType::Named(n) | HrType::Generic(n, _) => n,
                        _ => return None,
                    },
                    _ => return None,
                };
                self.structs
                    .get(&struct_name)?
                    .iter()
                    .find(|(fname, _)| fname == field)
                    .map(|(_, fty)| resolve_alias(&self.type_aliases, fty.clone()))
            }
            Expr::ArrayLit { elements, .. } => {
                let elem_ty = match elements.first().and_then(|e| self.infer_expr_type(e)) {
                    Some(t) => t,
                    None => HrType::Int,
                };
                Some(HrType::Array(Box::new(elem_ty)))
            }
            Expr::Ref { value, .. } => self
                .infer_expr_type(value)
                .map(|t| HrType::Ref(Box::new(t), None)),
            Expr::RefMut { value, .. } => self
                .infer_expr_type(value)
                .map(|t| HrType::RefMut(Box::new(t), None)),
            Expr::Deref { value, .. } => self.infer_expr_type(value).map(|t| match t {
                HrType::Ref(inner, _) | HrType::RefMut(inner, _) => *inner,
                other => other,
            }),
            Expr::Rebound { value, .. } => self.infer_expr_type(value),
            _ => None,
        }
    }

    fn bind_pattern(&mut self, pat: &Pattern) {
        match pat {
            Pattern::Ident(name) => {
                if !self.consts.contains_key(name) && !self.unit_variants.contains(name) {
                    self.bind_local(name.clone(), None);
                }
            }
            Pattern::Some(inner) | Pattern::Ok(inner) | Pattern::Err(inner) => {
                self.bind_pattern(inner);
            }
            Pattern::Variant { bindings, .. } | Pattern::Tuple(bindings) => {
                for b in bindings {
                    self.bind_pattern(b);
                }
            }
            Pattern::Struct { fields, .. } => {
                for (_, b) in fields {
                    self.bind_pattern(b);
                }
            }
            Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
        }
    }

    fn rewrite_pattern(&mut self, pat: Pattern, span: Span) -> Pattern {
        match pat {
            Pattern::Ident(name) => {
                if !self.unit_variants.contains(&name) {
                    if let Some((_, c)) = self.consts.get(&name) {
                        return Pattern::Literal(mir_const_to_expr(c, span));
                    }
                }
                Pattern::Ident(name)
            }
            Pattern::Some(inner) => Pattern::Some(Box::new(self.rewrite_pattern(*inner, span))),
            Pattern::Ok(inner) => Pattern::Ok(Box::new(self.rewrite_pattern(*inner, span))),
            Pattern::Err(inner) => Pattern::Err(Box::new(self.rewrite_pattern(*inner, span))),
            Pattern::Variant { path, bindings } => Pattern::Variant {
                path,
                bindings: bindings
                    .into_iter()
                    .map(|b| self.rewrite_pattern(b, span))
                    .collect(),
            },
            Pattern::Tuple(elems) => Pattern::Tuple(
                elems
                    .into_iter()
                    .map(|b| self.rewrite_pattern(b, span))
                    .collect(),
            ),
            Pattern::Struct {
                path,
                fields,
                has_rest,
            } => Pattern::Struct {
                path,
                fields: fields
                    .into_iter()
                    .map(|(k, v)| (k, self.rewrite_pattern(v, span)))
                    .collect(),
                has_rest,
            },
            other => other,
        }
    }

    pub(super) fn rewrite_stmts(&mut self, stmts: Vec<Stmt>) -> Result<Vec<Stmt>, String> {
        let mut out = Vec::with_capacity(stmts.len());
        for stmt in stmts {
            out.push(self.rewrite_stmt(stmt)?);
        }
        Ok(out)
    }

    pub(super) fn rewrite_stmt(&mut self, stmt: Stmt) -> Result<Stmt, String> {
        match stmt {
            Stmt::VarDecl {
                name,
                ty,
                value,
                is_mutable,
                span,
            } => {
                let value = self.rewrite_expr(value)?;
                let inferred = ty.clone().or_else(|| self.infer_expr_type(&value));
                self.bind_local(name.clone(), inferred);
                Ok(Stmt::VarDecl {
                    name,
                    ty,
                    value,
                    is_mutable,
                    span,
                })
            }
            Stmt::ConstDecl {
                name,
                ty,
                value,
                span,
            } => {
                let value = self.rewrite_expr(value)?;
                self.bind_local(name.clone(), Some(ty.clone()));
                Ok(Stmt::ConstDecl {
                    name,
                    ty,
                    value,
                    span,
                })
            }
            Stmt::Destructure {
                pattern,
                ty,
                value,
                is_mutable,
                span,
            } => {
                let value = self.rewrite_expr(value)?;
                self.bind_pattern(&pattern);
                Ok(Stmt::Destructure {
                    pattern,
                    ty,
                    value,
                    is_mutable,
                    span,
                })
            }
            Stmt::Assignment {
                target,
                value,
                span,
            } => {
                let value = self.rewrite_expr(value)?;
                match *target {
                    Expr::Ident { name, span: ispan } => {
                        if self.lookup_local(&name).is_none()
                            && self.mut_globals.contains_key(&name)
                        {
                            return Ok(Stmt::ExprStmt {
                                expr: Expr::Call {
                                    callee: Box::new(Expr::Ident {
                                        name: format!("{PSEUDO_GLOBAL_SET_PREFIX}{name}"),
                                        span: ispan,
                                    }),
                                    args: vec![value],
                                    labels: vec![None],
                                    span,
                                },
                                span,
                            });
                        }
                        if self.lookup_local(&name).is_none() {
                            return Err(format!(
                                "Assignment target '{name}' not declared in WASM scope{}",
                                fmt_span(ispan)
                            ));
                        }
                        Ok(Stmt::Assignment {
                            target: Box::new(Expr::Ident { name, span: ispan }),
                            value,
                            span,
                        })
                    }
                    other => {
                        let target = self.rewrite_expr(other)?;
                        Ok(Stmt::Assignment {
                            target: Box::new(target),
                            value,
                            span,
                        })
                    }
                }
            }
            Stmt::ExprStmt { expr, span } => Ok(Stmt::ExprStmt {
                expr: self.rewrite_expr(expr)?,
                span,
            }),
            Stmt::Print { expr, span } => Ok(Stmt::Print {
                expr: self.rewrite_expr(expr)?,
                span,
            }),
            Stmt::PrintErr { expr, span } => Ok(Stmt::PrintErr {
                expr: self.rewrite_expr(expr)?,
                span,
            }),
            Stmt::ReadIn { target, span } => {
                self.needs_read_line = true;
                let read_call = Expr::Call {
                    callee: Box::new(Expr::Ident {
                        name: PSEUDO_READ_LINE.to_string(),
                        span,
                    }),
                    args: Vec::new(),
                    labels: Vec::new(),
                    span,
                };
                if self.lookup_local(&target).is_some() {
                    Ok(Stmt::Assignment {
                        target: Box::new(Expr::Ident { name: target, span }),
                        value: read_call,
                        span,
                    })
                } else if self.mut_globals.contains_key(&target) {
                    Ok(Stmt::ExprStmt {
                        expr: Expr::Call {
                            callee: Box::new(Expr::Ident {
                                name: format!("{PSEUDO_GLOBAL_SET_PREFIX}{target}"),
                                span,
                            }),
                            args: vec![read_call],
                            labels: vec![None],
                            span,
                        },
                        span,
                    })
                } else {
                    self.bind_local(target.clone(), Some(HrType::Str));
                    Ok(Stmt::VarDecl {
                        name: target,
                        ty: Some(HrType::Str),
                        value: read_call,
                        is_mutable: true,
                        span,
                    })
                }
            }
            Stmt::Ghosted { name, span } => {
                let flag_name = format!("{STAN_ACTIVE_PREFIX}{name}");
                self.register_mut_global(PreparedGlobal {
                    name: flag_name.clone(),
                    ty: HrType::Int,
                    mutable: true,
                    init: MirConst::Int(0),
                });
                Ok(Stmt::ExprStmt {
                    expr: Expr::Call {
                        callee: Box::new(Expr::Ident {
                            name: format!("{PSEUDO_GLOBAL_SET_PREFIX}{flag_name}"),
                            span,
                        }),
                        args: vec![Expr::IntLit { value: 1, span }],
                        labels: vec![None],
                        span,
                    },
                    span,
                })
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                span,
            } => {
                let condition = self.rewrite_expr(condition)?;
                self.push_scope();
                let then_body = self.rewrite_stmts(then_body)?;
                self.pop_scope();
                let mut new_eifs = Vec::with_capacity(else_if_clauses.len());
                for (c, b) in else_if_clauses {
                    let c = self.rewrite_expr(c)?;
                    self.push_scope();
                    let b = self.rewrite_stmts(b)?;
                    self.pop_scope();
                    new_eifs.push((c, b));
                }
                let else_body = match else_body {
                    Some(eb) => {
                        self.push_scope();
                        let nb = self.rewrite_stmts(eb)?;
                        self.pop_scope();
                        Some(nb)
                    }
                    None => None,
                };
                Ok(Stmt::If {
                    condition,
                    then_body,
                    else_if_clauses: new_eifs,
                    else_body,
                    span,
                })
            }
            Stmt::While {
                condition,
                body,
                span,
            } => {
                let condition = self.rewrite_expr(condition)?;
                self.push_scope();
                let body = self.rewrite_stmts(body)?;
                self.pop_scope();
                Ok(Stmt::While {
                    condition,
                    body,
                    span,
                })
            }
            Stmt::For {
                variable,
                iterable,
                body,
                span,
            } => {
                let iterable = self.rewrite_expr(iterable)?;
                let loop_var_ty = match self.infer_expr_type(&iterable) {
                    Some(HrType::Array(inner)) => Some(*inner),
                    Some(HrType::Str) => Some(HrType::Str),
                    _ => Some(HrType::Int),
                };
                self.push_scope();
                self.bind_local(variable.clone(), loop_var_ty);
                let body = self.rewrite_stmts(body)?;
                self.pop_scope();
                Ok(Stmt::For {
                    variable,
                    iterable,
                    body,
                    span,
                })
            }
            Stmt::Loop { body, span } => {
                self.push_scope();
                let body = self.rewrite_stmts(body)?;
                self.pop_scope();
                Ok(Stmt::Loop { body, span })
            }
            Stmt::Block { stmts, span } => {
                self.push_scope();
                let stmts = self.rewrite_stmts(stmts)?;
                self.pop_scope();
                Ok(Stmt::Block { stmts, span })
            }
            Stmt::Match {
                scrutinee,
                arms,
                span,
            } => {
                let scrutinee = self.rewrite_expr(scrutinee)?;
                let arms = self.rewrite_match_arms(arms)?;
                Ok(Stmt::Match {
                    scrutinee,
                    arms,
                    span,
                })
            }
            Stmt::Return { value, span } => {
                let value = match value {
                    Some(e) => Some(self.rewrite_expr(e)?),
                    None => None,
                };
                Ok(Stmt::Return { value, span })
            }
            Stmt::Break { value, span } => {
                let value = match value {
                    Some(e) => Some(self.rewrite_expr(e)?),
                    None => None,
                };
                Ok(Stmt::Break { value, span })
            }
            Stmt::Continue { span } => Ok(Stmt::Continue { span }),
        }
    }

    pub(super) fn rewrite_match_arms(
        &mut self,
        arms: Vec<MatchArm>,
    ) -> Result<Vec<MatchArm>, String> {
        let mut out = Vec::with_capacity(arms.len());
        for arm in arms {
            let pattern = self.rewrite_pattern(arm.pattern, arm.span);
            self.push_scope();
            self.bind_pattern(&pattern);
            let body = self.rewrite_stmts(arm.body)?;
            self.pop_scope();
            out.push(MatchArm {
                pattern,
                body,
                span: arm.span,
            });
        }
        Ok(out)
    }

    pub(super) fn validate_ui_host_call(
        &self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<(), String> {
        let expected_arity = if name == "ui_notify" { 1 } else { 2 };
        if args.len() != expected_arity {
            return Err(format!(
                "{name} expects {expected_arity} argument(s) in WASM mode, got {}{}",
                args.len(),
                fmt_span(span)
            ));
        }
        let first_is_str = self.infer_expr_type(&args[0]) == Some(HrType::Str);
        if !first_is_str {
            return Err(format!(
                "{name} requires a string argument as its first argument in WASM mode{}",
                fmt_span(span)
            ));
        }
        Ok(())
    }
}
