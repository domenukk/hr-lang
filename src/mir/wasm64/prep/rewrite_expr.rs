//! Expression rewriting, desugaring, and loud diagnostic validation for Wasm MIR preparation.

use alloc::{boxed::Box, format, string::String, vec, vec::Vec};

use super::{
    const_eval::mir_const_to_expr, fmt_span, rewrite::RewriteCtx, PSEUDO_GLOBAL_GET_PREFIX,
    PSEUDO_GLOBAL_SET_PREFIX, PSEUDO_READ_LINE,
};
use crate::{
    ast::{types::HrType, BinOp, Expr, MatchArm, Pattern, Stmt, StringPart},
    mir::wasm64::WasmAbiMode,
};

impl RewriteCtx {
    pub(super) fn rewrite_expr(&mut self, expr: Expr) -> Result<Expr, String> {
        match expr {
            Expr::HashMapLit { span, .. } => Err(format!(
                "Unsupported HashMap literal in WASM codegen{}",
                fmt_span(span)
            )),
            Expr::SideQuest { span, .. } => Err(format!(
                "Unsupported side_quest concurrent task in WASM codegen{}",
                fmt_span(span)
            )),
            Expr::Loot { span, .. } => Err(format!(
                "Unsupported loot task join in WASM codegen{}",
                fmt_span(span)
            )),
            Expr::Ident { name, span } => {
                if self.lookup_local(&name).is_some() {
                    return Ok(Expr::Ident { name, span });
                }
                if self.mut_globals.contains_key(&name) {
                    return Ok(Expr::Call {
                        callee: Box::new(Expr::Ident {
                            name: format!("{PSEUDO_GLOBAL_GET_PREFIX}{name}"),
                            span,
                        }),
                        args: Vec::new(),
                        labels: Vec::new(),
                        span,
                    });
                }
                if self.consts.contains_key(&name)
                    || self.declared_fns.contains(&name)
                    || self.all_variants.contains(&name)
                    || self.enum_names.contains(&name)
                    || self.structs.contains_key(&name)
                    || self.module_names.contains(&name)
                    || self.is_known_intrinsic(&name)
                    || name == "str"
                    || name == "me"
                    || name == "self"
                {
                    return Ok(Expr::Ident { name, span });
                }
                Err(format!(
                    "Undefined identifier '{name}' in WASM codegen{}",
                    fmt_span(span)
                ))
            }
            Expr::PathExpr { segments, span } => {
                let joined = segments.join("::");
                if let Some(target) = self.qualified_fn_aliases.get(&joined) {
                    return Ok(Expr::Ident {
                        name: target.clone(),
                        span,
                    });
                }
                if let Some((_, c)) = self.consts.get(&joined) {
                    return Ok(mir_const_to_expr(c, span));
                }
                if segments.len() >= 2 && !self.enum_names.contains(&segments[0]) {
                    if let Some(last) = segments.last() {
                        if let Some((_, c)) = self.consts.get(last) {
                            return Ok(mir_const_to_expr(c, span));
                        }
                    }
                }
                Ok(Expr::PathExpr { segments, span })
            }
            Expr::StringInterpolation { parts, span } => {
                if parts.is_empty() {
                    return Ok(Expr::StringLit {
                        value: String::new(),
                        span,
                    });
                }
                let mut acc: Option<Expr> = None;
                for part in parts {
                    let piece = match part {
                        StringPart::Literal(s) => Expr::StringLit { value: s, span },
                        StringPart::Expr(sub) => {
                            let rewritten = self.rewrite_expr(sub)?;
                            if self.infer_expr_type(&rewritten) == Some(HrType::Str) {
                                rewritten
                            } else {
                                Expr::Cast {
                                    value: Box::new(rewritten),
                                    target_type: HrType::Str,
                                    span,
                                }
                            }
                        }
                    };
                    acc = Some(match acc {
                        None => piece,
                        Some(lhs) => Expr::BinaryOp {
                            left: Box::new(lhs),
                            op: BinOp::Concat,
                            right: Box::new(piece),
                            span,
                        },
                    });
                }
                match acc {
                    Some(e) => Ok(e),
                    None => Ok(Expr::StringLit {
                        value: String::new(),
                        span,
                    }),
                }
            }
            Expr::TryPropagate { value, span } => {
                let inner = self.rewrite_expr(*value)?;
                let ok_name = String::from("__hr_sep_ok");
                let err_name = String::from("__hr_sep_err");
                Ok(Expr::MatchExpr {
                    scrutinee: Box::new(inner),
                    arms: vec![
                        MatchArm {
                            pattern: Pattern::Ok(Box::new(Pattern::Ident(ok_name.clone()))),
                            body: vec![Stmt::ExprStmt {
                                expr: Expr::Ident {
                                    name: ok_name,
                                    span,
                                },
                                span,
                            }],
                            span,
                        },
                        MatchArm {
                            pattern: Pattern::Ident(err_name.clone()),
                            body: vec![Stmt::Return {
                                value: Some(Expr::Ident {
                                    name: err_name,
                                    span,
                                }),
                                span,
                            }],
                            span,
                        },
                    ],
                    span,
                })
            }
            Expr::Call {
                callee,
                args,
                labels,
                span,
            } => {
                if args.is_empty()
                    && matches!(
                        callee.as_ref(),
                        Expr::StringLit { .. } | Expr::TemplateLit { .. }
                    )
                {
                    return Ok(*callee);
                }
                let mut new_args = Vec::with_capacity(args.len());
                for a in args {
                    new_args.push(self.rewrite_expr(a)?);
                }
                match *callee {
                    Expr::Ident {
                        mut name,
                        span: cspan,
                    } => {
                        if self.lookup_local(&name).is_none() {
                            if let Some(resolved) = self.resolve_intra_module_fn(&name) {
                                name = String::from(resolved);
                            }
                        }
                        if new_args.is_empty() && !self.declared_fns.contains(&name) {
                            let is_non_fn_local = self
                                .lookup_local(&name)
                                .is_some_and(|ty| !matches!(ty, Some(HrType::Function(..))));
                            let is_non_fn_global = self
                                .mut_globals
                                .get(&name)
                                .is_some_and(|g| !matches!(g.ty, HrType::Function(..)));
                            let is_const = self.consts.contains_key(&name);
                            if is_non_fn_local || is_non_fn_global || is_const {
                                return self.rewrite_expr(Expr::Ident { name, span: cspan });
                            }
                        }
                        if self.mode == WasmAbiMode::CompatI32
                            && matches!(name.as_str(), "ui_set_text" | "ui_notify" | "vfs_sync")
                        {
                            self.validate_ui_host_call(&name, &new_args, span)?;
                        }
                        if self.lookup_local(&name).is_none()
                            && !self.declared_fns.contains(&name)
                            && !self.all_variants.contains(&name)
                            && !self.is_known_intrinsic(&name)
                            && !name.starts_with(PSEUDO_GLOBAL_GET_PREFIX)
                            && !name.starts_with(PSEUDO_GLOBAL_SET_PREFIX)
                            && name != PSEUDO_READ_LINE
                        {
                            return Err(format!(
                                "Unknown function '{name}' in WASM codegen{}",
                                fmt_span(cspan)
                            ));
                        }
                        Ok(Expr::Call {
                            callee: Box::new(Expr::Ident { name, span: cspan }),
                            args: new_args,
                            labels,
                            span,
                        })
                    }
                    Expr::PathExpr {
                        segments,
                        span: pspan,
                    } => {
                        if segments.len() == 2 && segments[0] == "str" && segments[1] == "len" {
                            return Ok(Expr::Call {
                                callee: Box::new(Expr::Ident {
                                    name: String::from("hr_str_len"),
                                    span: pspan,
                                }),
                                args: new_args,
                                labels,
                                span,
                            });
                        }
                        let joined = segments.join("::");
                        if let Some(target) = self.qualified_fn_aliases.get(&joined) {
                            return Ok(Expr::Call {
                                callee: Box::new(Expr::Ident {
                                    name: target.clone(),
                                    span: pspan,
                                }),
                                args: new_args,
                                labels,
                                span,
                            });
                        }
                        Ok(Expr::Call {
                            callee: Box::new(Expr::PathExpr {
                                segments,
                                span: pspan,
                            }),
                            args: new_args,
                            labels,
                            span,
                        })
                    }
                    other => {
                        let new_callee = self.rewrite_expr(other)?;
                        Ok(Expr::Call {
                            callee: Box::new(new_callee),
                            args: new_args,
                            labels,
                            span,
                        })
                    }
                }
            }
            Expr::MethodCall {
                receiver,
                method,
                args,
                labels,
                span,
            } => {
                let mut new_args = Vec::with_capacity(args.len());
                for a in args {
                    new_args.push(self.rewrite_expr(a)?);
                }
                if let Expr::Ident { name, span: rspan } = receiver.as_ref() {
                    if name == "str" && method == "len" {
                        return Ok(Expr::Call {
                            callee: Box::new(Expr::Ident {
                                name: String::from("hr_str_len"),
                                span: *rspan,
                            }),
                            args: new_args,
                            labels,
                            span,
                        });
                    }
                    let key = format!("{name}::{method}");
                    if let Some(target) = self.qualified_fn_aliases.get(&key) {
                        return Ok(Expr::Call {
                            callee: Box::new(Expr::Ident {
                                name: target.clone(),
                                span: *rspan,
                            }),
                            args: new_args,
                            labels,
                            span,
                        });
                    }
                }
                let new_recv = self.rewrite_expr(*receiver)?;
                if method == "len"
                    && new_args.is_empty()
                    && self.infer_expr_type(&new_recv) == Some(HrType::Str)
                {
                    return Ok(Expr::Call {
                        callee: Box::new(Expr::Ident {
                            name: String::from("hr_str_len"),
                            span,
                        }),
                        args: vec![new_recv],
                        labels: vec![None],
                        span,
                    });
                }
                Ok(Expr::MethodCall {
                    receiver: Box::new(new_recv),
                    method,
                    args: new_args,
                    labels,
                    span,
                })
            }
            Expr::FieldAccess {
                object,
                field,
                span,
            } => {
                if let Expr::Ident { name, .. } = object.as_ref() {
                    let key = format!("{name}::{field}");
                    if let Some((_, c)) = self.consts.get(&key) {
                        return Ok(mir_const_to_expr(c, span));
                    }
                }
                let new_obj = self.rewrite_expr(*object)?;
                let is_tuple_idx = !field.is_empty() && field.bytes().all(|b| b.is_ascii_digit());
                if !is_tuple_idx {
                    let known_struct = self.infer_expr_type(&new_obj).and_then(|ty| match ty {
                        HrType::Named(n) | HrType::Generic(n, _) => Some(n),
                        HrType::Ref(inner, _) | HrType::RefMut(inner, _) => match *inner {
                            HrType::Named(n) | HrType::Generic(n, _) => Some(n),
                            _ => None,
                        },
                        _ => None,
                    });
                    if let Some(sname) = known_struct {
                        if let Some(sfields) = self.structs.get(&sname) {
                            if !sfields.iter().any(|(fnm, _)| fnm == &field) {
                                return Err(format!(
                                    "Unknown struct field '{sname}.{field}' in WASM codegen{}",
                                    fmt_span(span)
                                ));
                            }
                        }
                    } else if !self.all_struct_fields.contains(&field) {
                        return Err(format!(
                            "Unknown struct field '{field}' in WASM codegen{}",
                            fmt_span(span)
                        ));
                    }
                }
                Ok(Expr::FieldAccess {
                    object: Box::new(new_obj),
                    field,
                    span,
                })
            }
            Expr::Index {
                object,
                index,
                span,
            } => {
                let unwrapped_idx = match *index {
                    Expr::ArrayLit { mut elements, .. } if elements.len() == 1 => {
                        elements.swap_remove(0)
                    }
                    other => other,
                };
                Ok(Expr::Index {
                    object: Box::new(self.rewrite_expr(*object)?),
                    index: Box::new(self.rewrite_expr(unwrapped_idx)?),
                    span,
                })
            }
            Expr::BinaryOp {
                left,
                op,
                right,
                span,
            } => Ok(Expr::BinaryOp {
                left: Box::new(self.rewrite_expr(*left)?),
                op,
                right: Box::new(self.rewrite_expr(*right)?),
                span,
            }),
            Expr::UnaryOp { op, operand, span } => Ok(Expr::UnaryOp {
                op,
                operand: Box::new(self.rewrite_expr(*operand)?),
                span,
            }),
            Expr::ArrayLit { elements, span } => {
                let mut out = Vec::with_capacity(elements.len());
                for e in elements {
                    out.push(self.rewrite_expr(e)?);
                }
                Ok(Expr::ArrayLit {
                    elements: out,
                    span,
                })
            }
            Expr::TupleLit { elements, span } => {
                let mut out = Vec::with_capacity(elements.len());
                for e in elements {
                    out.push(self.rewrite_expr(e)?);
                }
                Ok(Expr::TupleLit {
                    elements: out,
                    span,
                })
            }
            Expr::StructLit { name, fields, span } => {
                let mut out = Vec::with_capacity(fields.len());
                for (fname, fexpr) in fields {
                    out.push((fname, self.rewrite_expr(fexpr)?));
                }
                Ok(Expr::StructLit {
                    name,
                    fields: out,
                    span,
                })
            }
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                span,
            } => {
                let condition = self.rewrite_expr(*condition)?;
                self.push_scope();
                let then_body = self.rewrite_stmts(then_body)?;
                self.pop_scope();
                self.push_scope();
                let else_body = self.rewrite_stmts(else_body)?;
                self.pop_scope();
                Ok(Expr::IfExpr {
                    condition: Box::new(condition),
                    then_body,
                    else_body,
                    span,
                })
            }
            Expr::MatchExpr {
                scrutinee,
                arms,
                span,
            } => Ok(Expr::MatchExpr {
                scrutinee: Box::new(self.rewrite_expr(*scrutinee)?),
                arms: self.rewrite_match_arms(arms)?,
                span,
            }),
            Expr::Closure { params, body, span } => {
                self.push_scope();
                for p in &params {
                    self.bind_local(p.name.clone(), Some(p.ty.clone()));
                }
                let body = self.rewrite_expr(*body)?;
                self.pop_scope();
                Ok(Expr::Closure {
                    params,
                    body: Box::new(body),
                    span,
                })
            }
            Expr::Lambda { params, body, span } => {
                self.push_scope();
                for p in &params {
                    self.bind_local(p.name.clone(), Some(p.ty.clone()));
                }
                let body = self.rewrite_stmts(body)?;
                self.pop_scope();
                Ok(Expr::Lambda { params, body, span })
            }
            Expr::Some { value, span } => Ok(Expr::Some {
                value: Box::new(self.rewrite_expr(*value)?),
                span,
            }),
            Expr::Ok { value, span } => Ok(Expr::Ok {
                value: Box::new(self.rewrite_expr(*value)?),
                span,
            }),
            Expr::Err { value, span } => Ok(Expr::Err {
                value: Box::new(self.rewrite_expr(*value)?),
                span,
            }),
            Expr::Ref { value, span } => Ok(Expr::Ref {
                value: Box::new(self.rewrite_expr(*value)?),
                span,
            }),
            Expr::RefMut { value, span } => Ok(Expr::RefMut {
                value: Box::new(self.rewrite_expr(*value)?),
                span,
            }),
            Expr::Deref { value, span } => Ok(Expr::Deref {
                value: Box::new(self.rewrite_expr(*value)?),
                span,
            }),
            Expr::Rebound { value, span } => Ok(Expr::Rebound {
                value: Box::new(self.rewrite_expr(*value)?),
                span,
            }),
            Expr::Cast {
                value,
                target_type,
                span,
            } => Ok(Expr::Cast {
                value: Box::new(self.rewrite_expr(*value)?),
                target_type,
                span,
            }),
            Expr::Range { start, end, span } => Ok(Expr::Range {
                start: Box::new(self.rewrite_expr(*start)?),
                end: Box::new(self.rewrite_expr(*end)?),
                span,
            }),
            Expr::RangeInclusive { start, end, span } => Ok(Expr::RangeInclusive {
                start: Box::new(self.rewrite_expr(*start)?),
                end: Box::new(self.rewrite_expr(*end)?),
                span,
            }),
            Expr::Length { value, span } => Ok(Expr::Length {
                value: Box::new(self.rewrite_expr(*value)?),
                span,
            }),
            Expr::Yeet {
                collection,
                value,
                span,
            } => Ok(Expr::Yeet {
                collection: Box::new(self.rewrite_expr(*collection)?),
                value: Box::new(self.rewrite_expr(*value)?),
                span,
            }),
            Expr::Withdraw { collection, span } => Ok(Expr::Withdraw {
                collection: Box::new(self.rewrite_expr(*collection)?),
                span,
            }),
            other => Ok(other),
        }
    }
}
