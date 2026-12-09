//! Expression, place, call, and closure-lifting lowering into MIR basic blocks.

use alloc::{
    boxed::Box,
    collections::BTreeSet,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use super::{coerce_const_to_ty, idents::collect_free_in_stmts, FnLower};
use crate::{
    ast::{types::HrType, BinOp, Expr, Param, Stmt, StringPart, UnaryOp},
    mir::{
        LocalId, MirAggregateKind, MirConst, MirOperand, MirPlace, MirProjection, MirRvalue,
        MirStmt, MirTerminator,
    },
    span::Span,
};

impl<'a> FnLower<'a> {
    pub(super) fn lower_place(&mut self, expr: &Expr) -> Option<(MirPlace, HrType)> {
        match expr {
            Expr::Ident { name, .. } => {
                let loc = self.lookup_var(name)?;
                Some((MirPlace::local(loc), self.locals[loc.0].ty.clone()))
            }
            Expr::SelfRef { .. } => {
                let loc = self.lookup_var("self").or_else(|| self.lookup_var("me"))?;
                Some((MirPlace::local(loc), self.locals[loc.0].ty.clone()))
            }
            Expr::Deref { value, .. } => {
                let (mut place, ty) = self.lower_place(value)?;
                place.projections.push(MirProjection::Deref);
                let inner = match ty {
                    HrType::Ref(t, _) | HrType::RefMut(t, _) => *t,
                    other => other,
                };
                Some((place, inner))
            }
            Expr::FieldAccess { object, field, .. } => {
                let (mut place, raw_ty) = self.lower_place_or_temp(object);
                let base_ty = Self::deref_place_refs(&mut place, raw_ty);
                let (fidx, fty) = match &base_ty {
                    HrType::Tuple(ts) => match field.parse::<usize>() {
                        Ok(idx) => {
                            let ty = match ts.get(idx) {
                                Some(t) => t.clone(),
                                None => HrType::Int,
                            };
                            (idx, ty)
                        }
                        Err(_parse_err) => (0, HrType::Int),
                    },
                    HrType::Named(sname) | HrType::Generic(sname, _) => match self
                        .meta
                        .structs
                        .get(sname)
                        .and_then(|fs| fs.iter().enumerate().find(|(_, (n, _))| n == field))
                    {
                        Some((idx, (_, ty))) => (idx, ty.clone()),
                        None => (0, HrType::Int),
                    },
                    _ => (0, HrType::Int),
                };
                place
                    .projections
                    .push(MirProjection::Field(fidx, field.clone()));
                Some((place, fty))
            }
            Expr::Index { object, index, .. } => {
                let (mut place, raw_ty) = self.lower_place_or_temp(object);
                let base_ty = Self::deref_place_refs(&mut place, raw_ty);
                if let HrType::Tuple(ref elems) = base_ty {
                    if let Expr::IntLit { value, .. } = index.as_ref() {
                        if *value >= 0 {
                            let const_idx = *value as usize;
                            if let Some(elem_ty) = elems.get(const_idx) {
                                place
                                    .projections
                                    .push(MirProjection::Field(const_idx, format!("{const_idx}")));
                                return Some((place, elem_ty.clone()));
                            }
                        }
                    }
                }
                let (idx_op, idx_ty) = self.lower_expr(index);
                let idx_loc = self.alloc_temp(idx_ty);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(idx_loc),
                    rvalue: MirRvalue::Use(idx_op),
                });
                place.projections.push(MirProjection::Index(idx_loc));
                let elem_ty = match base_ty {
                    HrType::Array(inner) => *inner,
                    HrType::Str => HrType::Char,
                    HrType::Tuple(elems) => match elems.first() {
                        Some(t) => t.clone(),
                        None => HrType::Int,
                    },
                    _ => HrType::Int,
                };
                Some((place, elem_ty))
            }
            _ => None,
        }
    }

    pub(super) fn lower_expr_with_expected(
        &mut self,
        expr: &Expr,
        expected_ty: Option<&HrType>,
    ) -> (MirOperand, HrType) {
        match expr {
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            } => {
                let dest = self.alloc_temp(HrType::Int);
                let out_ty = self.lower_if_chain(
                    condition,
                    then_body,
                    &[],
                    Some(else_body.as_slice()),
                    Some(dest),
                    expected_ty,
                );
                self.locals[dest.0].ty = out_ty.clone();
                (MirOperand::Copy(MirPlace::local(dest)), out_ty)
            }
            Expr::MatchExpr {
                scrutinee, arms, ..
            } => {
                let dest = self.alloc_temp(HrType::Int);
                let out_ty = self.lower_match(scrutinee, arms, Some(dest), expected_ty);
                self.locals[dest.0].ty = out_ty.clone();
                (MirOperand::Copy(MirPlace::local(dest)), out_ty)
            }
            _ => self.lower_expr(expr),
        }
    }

    pub(super) fn lower_expr(&mut self, expr: &Expr) -> (MirOperand, HrType) {
        match expr {
            Expr::IntLit { value, .. } => (MirOperand::Const(MirConst::Int(*value)), HrType::Int),
            Expr::FloatLit { value, .. } => {
                let c = match value.parse::<f64>() {
                    Ok(v) => MirConst::Float(v),
                    Err(_parse_err) => MirConst::Float(0.0),
                };
                (MirOperand::Const(c), HrType::Float)
            }
            Expr::BoolLit { value, .. } => {
                (MirOperand::Const(MirConst::Bool(*value)), HrType::Bool)
            }
            Expr::CharLit { value, .. } => {
                (MirOperand::Const(MirConst::Char(*value)), HrType::Char)
            }
            Expr::StringLit { value, .. } | Expr::TemplateLit { source: value, .. } => {
                (MirOperand::Const(MirConst::Str(value.clone())), HrType::Str)
            }
            Expr::None { .. } => {
                let tmp = self.alloc_temp(HrType::Option(Box::new(HrType::Void)));
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::Aggregate {
                        kind: MirAggregateKind::OptionNone,
                        operands: Vec::new(),
                    },
                });
                (
                    MirOperand::Move(MirPlace::local(tmp)),
                    HrType::Option(Box::new(HrType::Void)),
                )
            }
            Expr::Some { value, .. } => {
                let (op, ty) = self.lower_expr(value);
                let opt_ty = HrType::Option(Box::new(ty));
                let tmp = self.alloc_temp(opt_ty.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::Aggregate {
                        kind: MirAggregateKind::OptionSome,
                        operands: vec![op],
                    },
                });
                (MirOperand::Move(MirPlace::local(tmp)), opt_ty)
            }
            Expr::Ok { value, .. } => {
                let (op, ty) = self.lower_expr(value);
                let res_ty = HrType::Result(Box::new(ty), Box::new(HrType::Void));
                let tmp = self.alloc_temp(res_ty.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::Aggregate {
                        kind: MirAggregateKind::ResultOk,
                        operands: vec![op],
                    },
                });
                (MirOperand::Move(MirPlace::local(tmp)), res_ty)
            }
            Expr::Err { value, .. } => {
                let (op, ty) = self.lower_expr(value);
                let res_ty = HrType::Result(Box::new(HrType::Void), Box::new(ty));
                let tmp = self.alloc_temp(res_ty.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::Aggregate {
                        kind: MirAggregateKind::ResultErr,
                        operands: vec![op],
                    },
                });
                (MirOperand::Move(MirPlace::local(tmp)), res_ty)
            }
            Expr::Ident { name, .. } => {
                if let Some(loc) = self.lookup_var(name) {
                    let ty = self.locals[loc.0].ty.clone();
                    return (MirOperand::Copy(MirPlace::local(loc)), ty);
                }
                if let Some((gty, gconst)) = self.meta.globals.get(name) {
                    return (MirOperand::Const(gconst.clone()), gty.clone());
                }
                if let Some((ename, vname, tag, 0)) =
                    self.meta.find_variant(core::slice::from_ref(name))
                {
                    let ety = HrType::Named(ename.clone());
                    let tmp = self.alloc_temp(ety.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(tmp),
                        rvalue: MirRvalue::Aggregate {
                            kind: MirAggregateKind::Enum {
                                enum_name: ename,
                                variant: vname,
                                tag,
                            },
                            operands: Vec::new(),
                        },
                    });
                    return (MirOperand::Move(MirPlace::local(tmp)), ety);
                }
                (
                    MirOperand::Const(MirConst::FnRef(name.clone())),
                    HrType::Function(Vec::new(), Box::new(HrType::Int)),
                )
            }
            Expr::SelfRef { .. } => {
                if let Some(loc) = self.lookup_var("self").or_else(|| self.lookup_var("me")) {
                    let ty = self.locals[loc.0].ty.clone();
                    (MirOperand::Copy(MirPlace::local(loc)), ty)
                } else {
                    (MirOperand::Const(MirConst::Unit), HrType::Void)
                }
            }
            Expr::PathExpr { segments, .. } => {
                if let Some((ename, vname, tag, 0)) = self.meta.find_variant(segments) {
                    let ety = HrType::Named(ename.clone());
                    let tmp = self.alloc_temp(ety.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(tmp),
                        rvalue: MirRvalue::Aggregate {
                            kind: MirAggregateKind::Enum {
                                enum_name: ename,
                                variant: vname,
                                tag,
                            },
                            operands: Vec::new(),
                        },
                    });
                    return (MirOperand::Move(MirPlace::local(tmp)), ety);
                }
                let joined = segments.join("::");
                (
                    MirOperand::Const(MirConst::FnRef(joined)),
                    HrType::Function(Vec::new(), Box::new(HrType::Int)),
                )
            }
            Expr::BinaryOp {
                left, op, right, ..
            } => {
                if matches!(op, BinOp::And | BinOp::Or) {
                    let dest = self.alloc_temp(HrType::Bool);
                    let rhs_bb = self.new_block();
                    let short_bb = self.new_block();
                    let merge_bb = self.new_block();
                    let (lop, _) = self.lower_expr(left);
                    let pre_states = self.drop_states.clone();
                    let pre_len = pre_states.len();
                    if *op == BinOp::And {
                        self.terminate(MirTerminator::SwitchInt {
                            discr: lop,
                            targets: vec![(0, short_bb)],
                            otherwise: rhs_bb,
                        });
                    } else {
                        self.terminate(MirTerminator::SwitchInt {
                            discr: lop,
                            targets: vec![(0, rhs_bb)],
                            otherwise: short_bb,
                        });
                    }
                    self.switch_to(short_bb);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(dest),
                        rvalue: MirRvalue::Use(MirOperand::Const(MirConst::Bool(*op == BinOp::Or))),
                    });
                    self.terminate(MirTerminator::Goto(merge_bb));
                    self.switch_to(rhs_bb);
                    let (rop, _) = self.lower_expr(right);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(dest),
                        rvalue: MirRvalue::Use(rop),
                    });
                    let mut merged_states = Some(pre_states);
                    if !self.terminated {
                        Self::join_drop_states_into(&mut merged_states, &self.drop_states, pre_len);
                    }
                    self.terminate(MirTerminator::Goto(merge_bb));
                    self.switch_to(merge_bb);
                    if let Some(st) = merged_states {
                        self.drop_states[..pre_len].copy_from_slice(&st);
                    }
                    return (MirOperand::Copy(MirPlace::local(dest)), HrType::Bool);
                }
                let (lop, lty) = self.lower_expr(left);
                let (rop, rty) = self.lower_expr(right);
                let op_ty = if matches!(lty, HrType::SizedInt(_)) {
                    lty.clone()
                } else if !matches!(op, BinOp::Shl | BinOp::Shr)
                    && matches!(rty, HrType::SizedInt(_))
                {
                    rty.clone()
                } else if lty == HrType::Float || rty == HrType::Float {
                    HrType::Float
                } else if *op == BinOp::Concat {
                    HrType::Str
                } else {
                    lty
                };
                let res_ty = if matches!(
                    op,
                    BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge
                ) {
                    HrType::Bool
                } else {
                    op_ty.clone()
                };
                let tmp = self.alloc_temp(res_ty.clone());
                let l_coerced = coerce_const_to_ty(lop, &op_ty);
                let r_coerced = if matches!(op, BinOp::Shl | BinOp::Shr) {
                    rop
                } else {
                    coerce_const_to_ty(rop, &op_ty)
                };
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::BinaryOp {
                        op: *op,
                        lhs: l_coerced,
                        rhs: r_coerced,
                        ty: op_ty,
                    },
                });
                (MirOperand::Copy(MirPlace::local(tmp)), res_ty)
            }
            Expr::UnaryOp { op, operand, .. } => {
                let (val_op, val_ty) = self.lower_expr(operand);
                let res_ty = if *op == UnaryOp::Not {
                    HrType::Bool
                } else {
                    val_ty.clone()
                };
                let tmp = self.alloc_temp(res_ty.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::UnaryOp {
                        op: *op,
                        operand: val_op,
                        ty: val_ty,
                    },
                });
                (MirOperand::Copy(MirPlace::local(tmp)), res_ty)
            }
            Expr::Cast {
                value, target_type, ..
            } => {
                let (val_op, from_ty) = self.lower_expr(value);
                let to_ty = self.meta.resolve_alias(target_type.clone());
                let tmp = self.alloc_temp(to_ty.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::Cast {
                        operand: val_op,
                        from_ty,
                        to_ty: to_ty.clone(),
                    },
                });
                (MirOperand::Copy(MirPlace::local(tmp)), to_ty)
            }
            Expr::Ref { value, .. } => self.lower_ref(value, false),
            Expr::RefMut { value, .. } => self.lower_ref(value, true),
            Expr::Deref { value, .. } => {
                if let Some((place, ty)) = self.lower_place(expr) {
                    let tmp = self.alloc_temp(ty.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(tmp),
                        rvalue: MirRvalue::Use(MirOperand::Copy(place)),
                    });
                    (MirOperand::Copy(MirPlace::local(tmp)), ty)
                } else {
                    self.lower_expr(value)
                }
            }
            Expr::FieldAccess { .. } | Expr::Index { .. } => {
                if let Some((place, ty)) = self.lower_place(expr) {
                    let tmp = self.alloc_temp(ty.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(tmp),
                        rvalue: MirRvalue::Use(MirOperand::Copy(place)),
                    });
                    (MirOperand::Copy(MirPlace::local(tmp)), ty)
                } else {
                    (MirOperand::Const(MirConst::Int(0)), HrType::Int)
                }
            }
            Expr::Length { value, .. } => {
                let (op, _) = self.lower_deref_value(value);
                let tmp = self.alloc_temp(HrType::Int);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::Len(op),
                });
                (MirOperand::Copy(MirPlace::local(tmp)), HrType::Int)
            }
            Expr::Rebound { value, .. } => {
                let (val_op, val_ty) = self.lower_deref_value(value);
                if matches!(val_ty, HrType::Array(_)) {
                    let dest = self.alloc_temp(val_ty.clone());
                    let next_bb = self.new_block();
                    self.terminate(MirTerminator::Call {
                        callee: MirOperand::Const(MirConst::FnRef(
                            crate::mir::MIR_FN_ARRAY_CLONE.to_string(),
                        )),
                        args: vec![val_op],
                        dest: MirPlace::local(dest),
                        target: next_bb,
                        is_indirect: false,
                    });
                    self.switch_to(next_bb);
                    (MirOperand::Copy(MirPlace::local(dest)), val_ty)
                } else {
                    (val_op, val_ty)
                }
            }
            Expr::TupleLit { elements, .. } => {
                let mut ops = Vec::with_capacity(elements.len());
                let mut tys = Vec::with_capacity(elements.len());
                for e in elements {
                    let (op, ty) = self.lower_expr(e);
                    ops.push(op);
                    tys.push(ty);
                }
                let tuple_ty = HrType::Tuple(tys);
                let tmp = self.alloc_temp(tuple_ty.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::Aggregate {
                        kind: MirAggregateKind::Tuple,
                        operands: ops,
                    },
                });
                (MirOperand::Move(MirPlace::local(tmp)), tuple_ty)
            }
            Expr::ArrayLit { elements, .. } => {
                let mut ops = Vec::with_capacity(elements.len());
                let mut elem_ty = HrType::Int;
                for (i, e) in elements.iter().enumerate() {
                    let (op, ty) = self.lower_expr(e);
                    if i == 0 {
                        elem_ty = ty;
                    }
                    ops.push(op);
                }
                let arr_ty = HrType::Array(Box::new(elem_ty.clone()));
                let tmp = self.alloc_temp(arr_ty.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::Aggregate {
                        kind: MirAggregateKind::Array(elem_ty),
                        operands: ops,
                    },
                });
                (MirOperand::Move(MirPlace::local(tmp)), arr_ty)
            }
            Expr::StructLit { name, fields, .. } => {
                let schema = self.meta.structs.get(name).cloned();
                let mut ops = Vec::with_capacity(fields.len());
                if let Some(decl_fields) = schema {
                    for (df_name, df_ty) in &decl_fields {
                        let resolved_df_ty = self.meta.resolve_alias(df_ty.clone());
                        if let Some((_, fexpr)) = fields.iter().find(|(fnm, _)| fnm == df_name) {
                            let (fop, fty) =
                                self.lower_expr_with_expected(fexpr, Some(&resolved_df_ty));
                            ops.push(self.coerce_operand_to_ty(fop, &fty, &resolved_df_ty));
                        } else {
                            ops.push(MirOperand::Const(MirConst::Int(0)));
                        }
                    }
                } else {
                    for (_, fexpr) in fields {
                        ops.push(self.lower_expr(fexpr).0);
                    }
                }
                let sty = HrType::Named(name.clone());
                let tmp = self.alloc_temp(sty.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::Aggregate {
                        kind: MirAggregateKind::Struct(name.clone()),
                        operands: ops,
                    },
                });
                (MirOperand::Move(MirPlace::local(tmp)), sty)
            }
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            } => {
                let dest = self.alloc_temp(HrType::Int);
                let out_ty = self.lower_if_chain(
                    condition,
                    then_body,
                    &[],
                    Some(else_body.as_slice()),
                    Some(dest),
                    None,
                );
                self.locals[dest.0].ty = out_ty.clone();
                (MirOperand::Copy(MirPlace::local(dest)), out_ty)
            }
            Expr::MatchExpr {
                scrutinee, arms, ..
            } => {
                let dest = self.alloc_temp(HrType::Int);
                let out_ty = self.lower_match(scrutinee, arms, Some(dest), None);
                self.locals[dest.0].ty = out_ty.clone();
                (MirOperand::Copy(MirPlace::local(dest)), out_ty)
            }
            Expr::Call {
                callee,
                args,
                labels,
                ..
            } => self.lower_call(callee, args, labels),
            Expr::MethodCall {
                receiver,
                method,
                args,
                labels,
                ..
            } => self.lower_method_call(receiver, method, args, labels),
            Expr::Closure { params, body, span } => {
                let stmts = vec![Stmt::Return {
                    value: Some((**body).clone()),
                    span: *span,
                }];
                self.lower_closure_like(params, &stmts, *span)
            }
            Expr::Lambda { params, body, span } => self.lower_closure_like(params, body, *span),
            Expr::Yeet {
                collection, value, ..
            } => {
                let (val_op, _) = self.lower_expr(value);
                let (place_opt, handle_op, coll_ty) = self.lower_array_handle(collection);
                let new_loc = self.alloc_temp(coll_ty);
                let next_bb = self.new_block();
                self.terminate(MirTerminator::Call {
                    callee: MirOperand::Const(MirConst::FnRef(
                        crate::mir::MIR_FN_ARRAY_PUSH.to_string(),
                    )),
                    args: vec![handle_op, val_op],
                    dest: MirPlace::local(new_loc),
                    target: next_bb,
                    is_indirect: false,
                });
                self.switch_to(next_bb);
                if let Some(coll_place) = place_opt {
                    self.emit(MirStmt::Assign {
                        place: coll_place,
                        rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace::local(new_loc))),
                    });
                }
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Expr::Withdraw { collection, .. } => {
                let (_, handle_op, coll_ty) = self.lower_array_handle(collection);
                let elem_ty = match coll_ty {
                    HrType::Array(inner) => *inner,
                    _ => HrType::Int,
                };
                let opt_ty = HrType::Option(Box::new(elem_ty.clone()));
                let len_tmp = self.alloc_temp(HrType::Int);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(len_tmp),
                    rvalue: MirRvalue::Len(handle_op.clone()),
                });
                let result = self.alloc_temp(opt_ty.clone());
                let empty_bb = self.new_block();
                let pop_bb = self.new_block();
                let some_bb = self.new_block();
                let merge_bb = self.new_block();
                self.terminate(MirTerminator::SwitchInt {
                    discr: MirOperand::Copy(MirPlace::local(len_tmp)),
                    targets: vec![(0, empty_bb)],
                    otherwise: pop_bb,
                });
                self.switch_to(empty_bb);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(result),
                    rvalue: MirRvalue::Aggregate {
                        kind: MirAggregateKind::OptionNone,
                        operands: Vec::new(),
                    },
                });
                self.terminate(MirTerminator::Goto(merge_bb));
                self.switch_to(pop_bb);
                let popped = self.alloc_temp(elem_ty);
                self.terminate(MirTerminator::Call {
                    callee: MirOperand::Const(MirConst::FnRef(
                        crate::mir::MIR_FN_ARRAY_POP.to_string(),
                    )),
                    args: vec![handle_op],
                    dest: MirPlace::local(popped),
                    target: some_bb,
                    is_indirect: false,
                });
                self.switch_to(some_bb);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(result),
                    rvalue: MirRvalue::Aggregate {
                        kind: MirAggregateKind::OptionSome,
                        operands: vec![MirOperand::Copy(MirPlace::local(popped))],
                    },
                });
                self.terminate(MirTerminator::Goto(merge_bb));
                self.switch_to(merge_bb);
                (MirOperand::Copy(MirPlace::local(result)), opt_ty)
            }
            Expr::StringInterpolation { parts, .. } => {
                let mut acc: Option<MirOperand> = None;
                for part in parts {
                    let piece_op = match part {
                        StringPart::Literal(s) => MirOperand::Const(MirConst::Str(s.clone())),
                        StringPart::Expr(inner) => {
                            let (op, ty) = self.lower_expr(inner);
                            if ty == HrType::Str {
                                op
                            } else {
                                let cast_tmp = self.alloc_temp(HrType::Str);
                                self.emit(MirStmt::Assign {
                                    place: MirPlace::local(cast_tmp),
                                    rvalue: MirRvalue::Cast {
                                        operand: op,
                                        from_ty: ty,
                                        to_ty: HrType::Str,
                                    },
                                });
                                MirOperand::Copy(MirPlace::local(cast_tmp))
                            }
                        }
                    };
                    acc = Some(match acc {
                        None => piece_op,
                        Some(prev) => {
                            let cat_tmp = self.alloc_temp(HrType::Str);
                            self.emit(MirStmt::Assign {
                                place: MirPlace::local(cat_tmp),
                                rvalue: MirRvalue::BinaryOp {
                                    op: BinOp::Concat,
                                    lhs: prev,
                                    rhs: piece_op,
                                    ty: HrType::Str,
                                },
                            });
                            MirOperand::Copy(MirPlace::local(cat_tmp))
                        }
                    });
                }
                let final_op = match acc {
                    Some(op) => op,
                    None => MirOperand::Const(MirConst::Str(String::new())),
                };
                (final_op, HrType::Str)
            }
            Expr::Range { .. }
            | Expr::RangeInclusive { .. }
            | Expr::TryPropagate { .. }
            | Expr::HashMapLit { .. }
            | Expr::SideQuest { .. }
            | Expr::Loot { .. } => {
                let kind_name = match expr {
                    Expr::Range { .. } => "range literal",
                    Expr::RangeInclusive { .. } => "inclusive range literal",
                    Expr::TryPropagate { .. } => "sep try-propagation",
                    Expr::HashMapLit { .. } => "HashMap literal",
                    Expr::SideQuest { .. } => "side_quest concurrency expression",
                    Expr::Loot { .. } => "loot concurrency expression",
                    _ => "expression",
                };
                self.record_error(format!(
                    "Unsupported {kind_name} cannot be lowered directly to MIR"
                ));
                (MirOperand::Const(MirConst::Int(0)), HrType::Int)
            }
        }
    }

    fn deref_place_refs(place: &mut MirPlace, mut ty: HrType) -> HrType {
        while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = ty {
            place.projections.push(MirProjection::Deref);
            ty = *inner;
        }
        ty
    }

    fn lower_deref_value(&mut self, expr: &Expr) -> (MirOperand, HrType) {
        let (op, raw_ty) = self.lower_expr(expr);
        if !matches!(raw_ty, HrType::Ref(_, _) | HrType::RefMut(_, _)) {
            return (op, raw_ty);
        }
        let ref_tmp = self.alloc_temp(raw_ty.clone());
        self.emit(MirStmt::Assign {
            place: MirPlace::local(ref_tmp),
            rvalue: MirRvalue::Use(op),
        });
        let mut place = MirPlace::local(ref_tmp);
        let inner_ty = Self::deref_place_refs(&mut place, raw_ty);
        let out_tmp = self.alloc_temp(inner_ty.clone());
        self.emit(MirStmt::Assign {
            place: MirPlace::local(out_tmp),
            rvalue: MirRvalue::Use(MirOperand::Copy(place)),
        });
        (MirOperand::Copy(MirPlace::local(out_tmp)), inner_ty)
    }

    fn lower_place_or_temp(&mut self, expr: &Expr) -> (MirPlace, HrType) {
        let (_, place, ty) = self.lower_place_or_temp_flagged(expr);
        (place, ty)
    }

    fn lower_place_or_temp_flagged(&mut self, expr: &Expr) -> (bool, MirPlace, HrType) {
        if let Some((place, ty)) = self.lower_place(expr) {
            return (true, place, ty);
        }
        let (op, ty) = self.lower_expr(expr);
        let tmp = self.alloc_temp(ty.clone());
        self.emit(MirStmt::Assign {
            place: MirPlace::local(tmp),
            rvalue: MirRvalue::Use(op),
        });
        (false, MirPlace::local(tmp), ty)
    }

    fn lower_array_handle(&mut self, collection: &Expr) -> (Option<MirPlace>, MirOperand, HrType) {
        let (is_place, mut place, mut coll_ty) = self.lower_place_or_temp_flagged(collection);
        let mut had_ref_mut = false;
        while let HrType::RefMut(inner, _) = coll_ty {
            place.projections.push(MirProjection::Deref);
            coll_ty = *inner;
            had_ref_mut = true;
        }
        let op = MirOperand::Copy(place.clone());
        ((is_place || had_ref_mut).then_some(place), op, coll_ty)
    }

    pub(super) fn lower_ref(&mut self, value: &Expr, mutable: bool) -> (MirOperand, HrType) {
        if let Some((place, inner_ty)) = self.lower_place(value) {
            let ref_ty = if mutable {
                HrType::RefMut(Box::new(inner_ty), None)
            } else {
                HrType::Ref(Box::new(inner_ty), None)
            };
            let tmp = self.alloc_temp(ref_ty.clone());
            self.emit(MirStmt::Assign {
                place: MirPlace::local(tmp),
                rvalue: MirRvalue::Ref { mutable, place },
            });
            (MirOperand::Copy(MirPlace::local(tmp)), ref_ty)
        } else {
            let (op, inner_ty) = self.lower_expr(value);
            let slot = self.alloc_temp(inner_ty.clone());
            self.emit(MirStmt::Assign {
                place: MirPlace::local(slot),
                rvalue: MirRvalue::Use(op),
            });
            let ref_ty = if mutable {
                HrType::RefMut(Box::new(inner_ty), None)
            } else {
                HrType::Ref(Box::new(inner_ty), None)
            };
            let tmp = self.alloc_temp(ref_ty.clone());
            self.emit(MirStmt::Assign {
                place: MirPlace::local(tmp),
                rvalue: MirRvalue::Ref {
                    mutable,
                    place: MirPlace::local(slot),
                },
            });
            (MirOperand::Copy(MirPlace::local(tmp)), ref_ty)
        }
    }

    pub(super) fn lower_call(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        labels: &[Option<String>],
    ) -> (MirOperand, HrType) {
        if let Expr::Ident { name, .. } = callee {
            if name == "hr_memory_read_u16" && args.len() == 1 {
                let (addr_op, _) = self.lower_expr(&args[0]);
                let tmp = self.alloc_temp(HrType::Int);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::MemReadU16(addr_op),
                });
                return (MirOperand::Copy(MirPlace::local(tmp)), HrType::Int);
            }
            if name == "hr_memory_write_u16" && args.len() == 2 {
                let (addr_op, _) = self.lower_expr(&args[0]);
                let (val_op, _) = self.lower_expr(&args[1]);
                self.emit(MirStmt::MemWriteU16 {
                    addr: addr_op,
                    value: val_op,
                });
                return (MirOperand::Const(MirConst::Unit), HrType::Void);
            }
            if let Some((ename, vname, tag, _)) =
                self.meta.find_variant(core::slice::from_ref(name))
            {
                let ops: Vec<MirOperand> = args.iter().map(|a| self.lower_expr(a).0).collect();
                let ety = HrType::Named(ename.clone());
                let tmp = self.alloc_temp(ety.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::Aggregate {
                        kind: MirAggregateKind::Enum {
                            enum_name: ename,
                            variant: vname,
                            tag,
                        },
                        operands: ops,
                    },
                });
                return (MirOperand::Move(MirPlace::local(tmp)), ety);
            }
            if let Some(local_fn) = self.lookup_var(name) {
                let local_ty = self.locals[local_fn.0].ty.clone();
                let ret_ty = match local_ty {
                    HrType::Function(_, r) => *r,
                    _ => HrType::Int,
                };
                let call_args: Vec<MirOperand> =
                    args.iter().map(|a| self.lower_expr(a).0).collect();
                let dest = self.alloc_temp(ret_ty.clone());
                let next_bb = self.new_block();
                self.terminate(MirTerminator::Call {
                    callee: MirOperand::Copy(MirPlace::local(local_fn)),
                    args: call_args,
                    dest: MirPlace::local(dest),
                    target: next_bb,
                    is_indirect: true,
                });
                self.switch_to(next_bb);
                return (MirOperand::Copy(MirPlace::local(dest)), ret_ty);
            }
            let ret_ty = match self.meta.fn_sigs.get(name) {
                Some((_, rt)) => rt.clone(),
                None => HrType::Int,
            };
            let mut call_args = Vec::with_capacity(args.len() + 2);
            self.lower_args_with_defaults(name, 0, args, labels, &mut call_args);
            let dest = self.alloc_temp(ret_ty.clone());
            let next_bb = self.new_block();
            self.terminate(MirTerminator::Call {
                callee: MirOperand::Const(MirConst::FnRef(name.clone())),
                args: call_args,
                dest: MirPlace::local(dest),
                target: next_bb,
                is_indirect: false,
            });
            self.switch_to(next_bb);
            return (MirOperand::Copy(MirPlace::local(dest)), ret_ty);
        }
        if let Expr::PathExpr { segments, .. } = callee {
            if let Some((ename, vname, tag, _)) = self.meta.find_variant(segments) {
                let ops: Vec<MirOperand> = args.iter().map(|a| self.lower_expr(a).0).collect();
                let ety = HrType::Named(ename.clone());
                let tmp = self.alloc_temp(ety.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::Aggregate {
                        kind: MirAggregateKind::Enum {
                            enum_name: ename,
                            variant: vname,
                            tag,
                        },
                        operands: ops,
                    },
                });
                return (MirOperand::Move(MirPlace::local(tmp)), ety);
            }
            if let Some(resolved_fn) = self.meta.resolve_qualified_fn(segments) {
                let ret_ty = match self.meta.fn_sigs.get(&resolved_fn) {
                    Some((_, rt)) => rt.clone(),
                    None => HrType::Int,
                };
                let mut call_args = Vec::with_capacity(args.len() + 2);
                self.lower_args_with_defaults(&resolved_fn, 0, args, labels, &mut call_args);
                let dest = self.alloc_temp(ret_ty.clone());
                let next_bb = self.new_block();
                self.terminate(MirTerminator::Call {
                    callee: MirOperand::Const(MirConst::FnRef(resolved_fn)),
                    args: call_args,
                    dest: MirPlace::local(dest),
                    target: next_bb,
                    is_indirect: false,
                });
                self.switch_to(next_bb);
                return (MirOperand::Copy(MirPlace::local(dest)), ret_ty);
            }
        }
        let (callee_op, callee_ty) = self.lower_expr(callee);
        let ret_ty = match callee_ty {
            HrType::Function(_, r) => *r,
            _ => HrType::Int,
        };
        let call_args: Vec<MirOperand> = args.iter().map(|a| self.lower_expr(a).0).collect();
        let dest = self.alloc_temp(ret_ty.clone());
        let next_bb = self.new_block();
        self.terminate(MirTerminator::Call {
            callee: callee_op,
            args: call_args,
            dest: MirPlace::local(dest),
            target: next_bb,
            is_indirect: true,
        });
        self.switch_to(next_bb);
        (MirOperand::Copy(MirPlace::local(dest)), ret_ty)
    }

    pub(super) fn lower_closure_like(
        &mut self,
        params: &[Param],
        body: &[Stmt],
        span: Span,
    ) -> (MirOperand, HrType) {
        let mut bound: BTreeSet<String> = params.iter().map(|p| p.name.clone()).collect();
        let mut free: Vec<String> = Vec::new();
        collect_free_in_stmts(body, &mut bound, &mut free);

        let mut captures: Vec<(String, LocalId, HrType)> = Vec::new();
        for name in free {
            if let Some(loc) = self.lookup_var(&name) {
                if !captures.iter().any(|(n, _, _)| n == &name) {
                    captures.push((name, loc, self.locals[loc.0].ty.clone()));
                }
            }
        }

        let cid = self.meta.next_closure_id;
        self.meta.next_closure_id += 1;
        let fn_name = format!("__hr_closure_{cid}");

        // Lifted closure signature: `fn(__env: i64, user_params...) -> ret_ty`
        let mut lifted_params = Vec::with_capacity(1 + params.len());
        lifted_params.push(Param {
            name: "__env".to_string(),
            ty: HrType::Int,
            is_mutable: false,
            default_value: None,
            span,
        });
        for p in params {
            lifted_params.push(p.clone());
        }
        let mut sub = FnLower::new(
            self.meta,
            super::FnLowerSpec {
                name: fn_name.clone(),
                is_public: false,
                params: &lifted_params,
                ret_ty: HrType::Int,
                slob_limit: None,
                self_ty: self.self_ty.clone(),
                span,
            },
        );
        // Load captured variables from `__env` struct fields `1..=captures.len()` (field 0 is fn table idx).
        for (idx, (cname, _, cty)) in captures.iter().enumerate() {
            let cap_loc = sub.alloc_named(cname, cty.clone(), false);
            sub.emit(MirStmt::Assign {
                place: MirPlace::local(cap_loc),
                rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                    local: LocalId(1),
                    projections: vec![MirProjection::Field(idx + 1, cname.clone())],
                })),
            });
        }
        let (tail_op, tail_ty) = sub.lower_stmts(body);
        if !sub.terminated {
            if tail_ty != HrType::Void {
                sub.emit(MirStmt::Assign {
                    place: MirPlace::local(LocalId(0)),
                    rvalue: MirRvalue::Use(tail_op),
                });
                sub.ret_ty = tail_ty.clone();
                sub.locals[0].ty = tail_ty;
            }
            sub.emit_drops_down_to(0);
            sub.terminate(MirTerminator::Return);
        }
        let closure_ret = sub.ret_ty.clone();
        let lifted_fn = sub.finish();
        self.meta.lifted_closures.push(lifted_fn);

        let fn_ty = HrType::Function(
            params.iter().map(|p| p.ty.clone()).collect(),
            Box::new(closure_ret),
        );
        let cap_ops: Vec<MirOperand> = captures
            .iter()
            .map(|(_, loc, _)| MirOperand::Copy(MirPlace::local(*loc)))
            .collect();
        let tmp = self.alloc_temp(fn_ty.clone());
        self.emit(MirStmt::Assign {
            place: MirPlace::local(tmp),
            rvalue: MirRvalue::Aggregate {
                kind: MirAggregateKind::Closure { fn_name },
                operands: cap_ops,
            },
        });
        (MirOperand::Move(MirPlace::local(tmp)), fn_ty)
    }
}
