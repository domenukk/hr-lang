//! MIR lowering helpers for `sep` (`Expr::TryPropagate`), value-position ranges
//! (`Expr::Range` / `Expr::RangeInclusive`), deep `rebound` cloning, and `PlotArmor`
//! aggregate value materialization (`#![no_std]` + `alloc`).

use alloc::{boxed::Box, format, string::ToString, vec, vec::Vec};

use super::FnLower;
use crate::{
    ast::{types::HrType, BinOp, Expr},
    mir::{
        LocalId, MirAggregateKind, MirConst, MirOperand, MirPlace, MirProjection, MirRvalue,
        MirStmt, MirTerminator, MIR_FN_ARRAY_CLONE, MIR_FN_ARRAY_PUSH,
    },
};

const MAX_MIR_REBOUND_DEPTH: usize = 32;
const PAYLOAD_FIELD_NAME: &str = "payload";

impl<'a> FnLower<'a> {
    /// Lowers `expr sep` (`Expr::TryPropagate`) on `Option<T>` (`bet`/`nope`) and
    /// `Result<T, E>` (`nice`/`dang`), executing any active `Crashout` destructors in
    /// LIFO order along the early-return `nope`/`dang` branch.
    pub(super) fn lower_try_propagate(&mut self, value: &Expr) -> (MirOperand, HrType) {
        let (inner_op, raw_inner_ty) = self.lower_expr(value);
        let inner_ty = self.meta.resolve_alias(raw_inner_ty);
        let scrut_loc = self.alloc_temp(inner_ty.clone());
        self.emit(MirStmt::Assign {
            place: MirPlace::local(scrut_loc),
            rvalue: MirRvalue::Use(inner_op),
        });

        let (ok_ty, err_ty_opt, is_option) = match &inner_ty {
            HrType::Option(inner) => (self.meta.resolve_alias((**inner).clone()), None, true),
            HrType::Result(ok, err) => (
                self.meta.resolve_alias((**ok).clone()),
                Some(self.meta.resolve_alias((**err).clone())),
                false,
            ),
            _ => match &self.ret_ty {
                HrType::Option(inner) => (self.meta.resolve_alias((**inner).clone()), None, true),
                HrType::Result(ok, err) => (
                    self.meta.resolve_alias((**ok).clone()),
                    Some(self.meta.resolve_alias((**err).clone())),
                    false,
                ),
                other => (other.clone(), None, true),
            },
        };

        let tag_loc = self.alloc_temp(HrType::Int);
        self.emit(MirStmt::Assign {
            place: MirPlace::local(tag_loc),
            rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(scrut_loc))),
        });

        let early_ret_bb = self.new_block();
        let ok_bb = self.new_block();
        self.terminate(MirTerminator::SwitchInt {
            discr: MirOperand::Copy(MirPlace::local(tag_loc)),
            targets: vec![(0, early_ret_bb)],
            otherwise: ok_bb,
        });

        let saved_len = self.drop_states.len();
        let saved_drop_states = self.drop_states.clone();

        self.switch_to(early_ret_bb);
        let ret_is_option =
            matches!(self.ret_ty, HrType::Option(_)) || (is_option && err_ty_opt.is_none());
        if ret_is_option {
            self.emit(MirStmt::Assign {
                place: MirPlace::local(LocalId(0)),
                rvalue: MirRvalue::Aggregate {
                    kind: MirAggregateKind::OptionNone,
                    operands: Vec::new(),
                },
            });
        } else {
            let err_ty = HrType::or_int(err_ty_opt);
            let err_loc = self.alloc_temp(err_ty);
            self.emit(MirStmt::Assign {
                place: MirPlace::local(err_loc),
                rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                    local: scrut_loc,
                    projections: vec![MirProjection::Field(1, PAYLOAD_FIELD_NAME.to_string())],
                })),
            });
            self.emit(MirStmt::Assign {
                place: MirPlace::local(LocalId(0)),
                rvalue: MirRvalue::Aggregate {
                    kind: MirAggregateKind::ResultErr,
                    operands: vec![MirOperand::Copy(MirPlace::local(err_loc))],
                },
            });
        }
        self.emit_drops_down_to(0);
        self.terminate(MirTerminator::Return);

        self.switch_to(ok_bb);
        self.drop_states[..saved_len].copy_from_slice(&saved_drop_states);
        let ok_tmp = self.alloc_temp(ok_ty.clone());
        self.emit(MirStmt::Assign {
            place: MirPlace::local(ok_tmp),
            rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                local: scrut_loc,
                projections: vec![MirProjection::Field(1, PAYLOAD_FIELD_NAME.to_string())],
            })),
        });
        (MirOperand::Copy(MirPlace::local(ok_tmp)), ok_ty)
    }

    /// Lowers a standalone value-position range (`start..end` or `start..=end`) into a
    /// materialized `[d-_-b]` array matching the AST interpreter's range evaluation.
    pub(super) fn lower_range_array(
        &mut self,
        start: &Expr,
        end: &Expr,
        inclusive: bool,
    ) -> (MirOperand, HrType) {
        let (start_op, _) = self.lower_expr(start);
        let (end_op, _) = self.lower_expr(end);
        let arr_ty = HrType::Array(Box::new(HrType::Int));
        let arr_loc = self.alloc_temp(arr_ty.clone());
        self.locals[arr_loc.0].mutable = true;
        self.emit(MirStmt::Assign {
            place: MirPlace::local(arr_loc),
            rvalue: MirRvalue::Aggregate {
                kind: MirAggregateKind::Array(HrType::Int),
                operands: Vec::new(),
            },
        });

        let cur_loc = self.alloc_temp(HrType::Int);
        self.locals[cur_loc.0].mutable = true;
        let end_loc = self.alloc_temp(HrType::Int);
        self.emit(MirStmt::Assign {
            place: MirPlace::local(cur_loc),
            rvalue: MirRvalue::Use(start_op),
        });
        self.emit(MirStmt::Assign {
            place: MirPlace::local(end_loc),
            rvalue: MirRvalue::Use(end_op),
        });

        let cond_bb = self.new_block();
        let body_bb = self.new_block();
        let step_bb = self.new_block();
        let exit_bb = self.new_block();
        self.terminate(MirTerminator::Goto(cond_bb));

        self.switch_to(cond_bb);
        let cmp_loc = self.alloc_temp(HrType::Bool);
        self.emit(MirStmt::Assign {
            place: MirPlace::local(cmp_loc),
            rvalue: MirRvalue::BinaryOp {
                op: if inclusive { BinOp::Le } else { BinOp::Lt },
                lhs: MirOperand::Copy(MirPlace::local(cur_loc)),
                rhs: MirOperand::Copy(MirPlace::local(end_loc)),
                ty: HrType::Int,
            },
        });
        self.terminate(MirTerminator::SwitchInt {
            discr: MirOperand::Copy(MirPlace::local(cmp_loc)),
            targets: vec![(0, exit_bb)],
            otherwise: body_bb,
        });

        self.switch_to(body_bb);
        let next_arr_loc = self.alloc_temp(arr_ty.clone());
        self.terminate(MirTerminator::Call {
            callee: MirOperand::Const(MirConst::FnRef(MIR_FN_ARRAY_PUSH.to_string())),
            args: vec![
                MirOperand::Copy(MirPlace::local(arr_loc)),
                MirOperand::Copy(MirPlace::local(cur_loc)),
            ],
            dest: MirPlace::local(next_arr_loc),
            target: step_bb,
            is_indirect: false,
        });

        self.switch_to(step_bb);
        self.emit(MirStmt::Assign {
            place: MirPlace::local(arr_loc),
            rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace::local(next_arr_loc))),
        });
        self.emit(MirStmt::Assign {
            place: MirPlace::local(cur_loc),
            rvalue: MirRvalue::BinaryOp {
                op: BinOp::Add,
                lhs: MirOperand::Copy(MirPlace::local(cur_loc)),
                rhs: MirOperand::Const(MirConst::Int(1)),
                ty: HrType::Int,
            },
        });
        self.terminate(MirTerminator::Goto(cond_bb));

        self.switch_to(exit_bb);
        (MirOperand::Move(MirPlace::local(arr_loc)), arr_ty)
    }

    pub(super) fn materialize_copy_aggregate(&mut self, op: MirOperand, ty: &HrType) -> MirOperand {
        if matches!(op, MirOperand::Copy(_)) && self.meta.is_copy_aggregate_type(ty, 0) {
            self.lower_rebound_value(op, ty.clone(), 0).0
        } else {
            op
        }
    }

    fn type_contains_mutable_aggregate(&self, raw_ty: &HrType, depth: usize) -> bool {
        if depth >= MAX_MIR_REBOUND_DEPTH {
            return false;
        }
        match self.meta.resolve_alias(raw_ty.clone()) {
            HrType::Array(_) | HrType::Tuple(_) => true,
            HrType::Option(inner) => self.type_contains_mutable_aggregate(&inner, depth + 1),
            HrType::Result(ok, err) => {
                self.type_contains_mutable_aggregate(&ok, depth + 1)
                    || self.type_contains_mutable_aggregate(&err, depth + 1)
            }
            HrType::Named(name) | HrType::Generic(name, _) => {
                if self.meta.structs.contains_key(&name) {
                    return true;
                }
                if let Some(variants) = self.meta.enums.get(&name) {
                    return variants.iter().any(|(_, fields)| {
                        fields
                            .iter()
                            .any(|f| self.type_contains_mutable_aggregate(f, depth + 1))
                    });
                }
                false
            }
            _ => false,
        }
    }

    pub(super) fn lower_rebound_value(
        &mut self,
        val_op: MirOperand,
        raw_ty: HrType,
        depth: usize,
    ) -> (MirOperand, HrType) {
        let val_ty = self.meta.resolve_alias(raw_ty);
        if depth >= MAX_MIR_REBOUND_DEPTH {
            return (val_op, val_ty);
        }
        match &val_ty {
            HrType::Array(_) => {
                let dest = self.alloc_temp(val_ty.clone());
                let next_bb = self.new_block();
                self.terminate(MirTerminator::Call {
                    callee: MirOperand::Const(MirConst::FnRef(MIR_FN_ARRAY_CLONE.to_string())),
                    args: vec![val_op],
                    dest: MirPlace::local(dest),
                    target: next_bb,
                    is_indirect: false,
                });
                self.switch_to(next_bb);
                (MirOperand::Move(MirPlace::local(dest)), val_ty)
            }
            HrType::Named(sname) | HrType::Generic(sname, _) => {
                if let Some(decl_fields) = self.meta.structs.get(sname).cloned() {
                    let sname_owned = sname.clone();
                    let src_loc = self.alloc_temp(val_ty.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(src_loc),
                        rvalue: MirRvalue::Use(val_op),
                    });
                    let mut ops = Vec::with_capacity(decl_fields.len());
                    for (idx, (fname, fty)) in decl_fields.iter().enumerate() {
                        let resolved_fty = self.meta.resolve_alias(fty.clone());
                        let fld_tmp = self.alloc_temp(resolved_fty.clone());
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(fld_tmp),
                            rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                                local: src_loc,
                                projections: vec![MirProjection::Field(idx, fname.clone())],
                            })),
                        });
                        let (cloned_op, _) = self.lower_rebound_value(
                            MirOperand::Copy(MirPlace::local(fld_tmp)),
                            resolved_fty,
                            depth + 1,
                        );
                        ops.push(cloned_op);
                    }
                    let dst = self.alloc_temp(val_ty.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(dst),
                        rvalue: MirRvalue::Aggregate {
                            kind: MirAggregateKind::Struct(sname_owned),
                            operands: ops,
                        },
                    });
                    return (MirOperand::Move(MirPlace::local(dst)), val_ty);
                }

                let Some(variants) = self.meta.enums.get(sname).cloned() else {
                    return (val_op, val_ty);
                };
                if !self.type_contains_mutable_aggregate(&val_ty, depth) {
                    return (val_op, val_ty);
                }
                let ename_owned = sname.clone();
                let src_loc = self.alloc_temp(val_ty.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(src_loc),
                    rvalue: MirRvalue::Use(val_op),
                });
                let dst_loc = self.alloc_temp(val_ty.clone());
                self.locals[dst_loc.0].mutable = true;
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(dst_loc),
                    rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace::local(src_loc))),
                });
                let tag_loc = self.alloc_temp(HrType::Int);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tag_loc),
                    rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(src_loc))),
                });
                let merge_bb = self.new_block();
                let mut targets = Vec::new();
                let mut arm_meta = Vec::new();
                for (tag_idx, (vname, fields)) in variants.into_iter().enumerate() {
                    if fields
                        .iter()
                        .any(|f| self.type_contains_mutable_aggregate(f, depth + 1))
                    {
                        let arm_bb = self.new_block();
                        targets.push((tag_idx as i64, arm_bb));
                        arm_meta.push((tag_idx as u32, vname, fields, arm_bb));
                    }
                }
                self.terminate(MirTerminator::SwitchInt {
                    discr: MirOperand::Copy(MirPlace::local(tag_loc)),
                    targets,
                    otherwise: merge_bb,
                });
                for (tag_u32, vname, fields, arm_bb) in arm_meta {
                    self.switch_to(arm_bb);
                    let mut ops = Vec::with_capacity(fields.len());
                    for (fidx, fty) in fields.into_iter().enumerate() {
                        let resolved_fty = self.meta.resolve_alias(fty);
                        let fld_tmp = self.alloc_temp(resolved_fty.clone());
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(fld_tmp),
                            rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                                local: src_loc,
                                projections: vec![MirProjection::Field(
                                    fidx + 1,
                                    format!("f{fidx}"),
                                )],
                            })),
                        });
                        let (cloned_op, _) = self.lower_rebound_value(
                            MirOperand::Copy(MirPlace::local(fld_tmp)),
                            resolved_fty,
                            depth + 1,
                        );
                        ops.push(cloned_op);
                    }
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(dst_loc),
                        rvalue: MirRvalue::Aggregate {
                            kind: MirAggregateKind::Enum {
                                enum_name: ename_owned.clone(),
                                variant: vname,
                                tag: tag_u32,
                            },
                            operands: ops,
                        },
                    });
                    self.terminate(MirTerminator::Goto(merge_bb));
                }
                self.switch_to(merge_bb);
                (MirOperand::Move(MirPlace::local(dst_loc)), val_ty)
            }
            HrType::Tuple(elem_tys) => {
                let elem_tys_owned = elem_tys.clone();
                let src_loc = self.alloc_temp(val_ty.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(src_loc),
                    rvalue: MirRvalue::Use(val_op),
                });
                let mut ops = Vec::with_capacity(elem_tys_owned.len());
                for (idx, ety) in elem_tys_owned.iter().enumerate() {
                    let resolved_ety = self.meta.resolve_alias(ety.clone());
                    let elem_tmp = self.alloc_temp(resolved_ety.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(elem_tmp),
                        rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                            local: src_loc,
                            projections: vec![MirProjection::Field(idx, format!("{idx}"))],
                        })),
                    });
                    let (cloned_op, _) = self.lower_rebound_value(
                        MirOperand::Copy(MirPlace::local(elem_tmp)),
                        resolved_ety,
                        depth + 1,
                    );
                    ops.push(cloned_op);
                }
                let dst = self.alloc_temp(val_ty.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(dst),
                    rvalue: MirRvalue::Aggregate {
                        kind: MirAggregateKind::Tuple,
                        operands: ops,
                    },
                });
                (MirOperand::Move(MirPlace::local(dst)), val_ty)
            }
            _ => (val_op, val_ty),
        }
    }
}
