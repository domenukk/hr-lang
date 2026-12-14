//! `vibe_check` (`match`) arm lowering, refutable nested sub-pattern tests,
//! and pattern binding extraction into MIR basic blocks (`#![no_std]` + `alloc`).

use alloc::{format, string::ToString, vec, vec::Vec};

use super::{coerce_const_to_ty, FnLower, LocalDropState};
use crate::{
    ast::{types::HrType, BinOp, Expr, MatchArm, Pattern},
    mir::{
        BlockId, LocalId, MirOperand, MirPlace, MirProjection, MirRvalue, MirStmt, MirTerminator,
    },
};

impl<'a> FnLower<'a> {
    pub(super) fn lower_match(
        &mut self,
        scrutinee: &Expr,
        arms: &[MatchArm],
        dest: Option<LocalId>,
        expected_ty: Option<&HrType>,
    ) -> HrType {
        let (s_op, s_ty) = self.lower_expr(scrutinee);
        let scrut_origin = match &s_op {
            MirOperand::Copy(p) | MirOperand::Move(p) if p.projections.is_empty() => Some(p.local),
            _ => None,
        };
        let scrut_loc = self.alloc_temp(s_ty.clone());
        self.emit(MirStmt::Assign {
            place: MirPlace::local(scrut_loc),
            rvalue: MirRvalue::Use(s_op),
        });
        let merge_bb = self.new_block();
        let mut out_ty = HrType::Void;
        let pre_states = self.drop_states.clone();
        let pre_len = pre_states.len();
        let mut merged_states: Option<Vec<LocalDropState>> = None;
        let mut has_irrefutable_arm = false;

        for arm in arms {
            let arm_bb = self.new_block();
            let fail_bb = self.new_block();
            match &arm.pattern {
                Pattern::Wildcard => {
                    has_irrefutable_arm = true;
                    self.terminate(MirTerminator::Goto(arm_bb));
                }
                Pattern::Ident(name) => {
                    if let Some((_, _, tag, 0)) =
                        self.meta.find_variant(core::slice::from_ref(name))
                    {
                        let discr_tmp = self.alloc_temp(HrType::Int);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(discr_tmp),
                            rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(
                                scrut_loc,
                            ))),
                        });
                        self.terminate(MirTerminator::SwitchInt {
                            discr: MirOperand::Copy(MirPlace::local(discr_tmp)),
                            targets: vec![(i64::from(tag), arm_bb)],
                            otherwise: fail_bb,
                        });
                    } else {
                        has_irrefutable_arm = true;
                        self.terminate(MirTerminator::Goto(arm_bb));
                    }
                }
                Pattern::Literal(lit_expr) => {
                    let (lit_op, _) = self.lower_expr(lit_expr);
                    let cmp_tmp = self.alloc_temp(HrType::Bool);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(cmp_tmp),
                        rvalue: MirRvalue::BinaryOp {
                            op: BinOp::Eq,
                            lhs: MirOperand::Copy(MirPlace::local(scrut_loc)),
                            rhs: coerce_const_to_ty(lit_op, &s_ty),
                            ty: s_ty.clone(),
                        },
                    });
                    self.terminate(MirTerminator::SwitchInt {
                        discr: MirOperand::Copy(MirPlace::local(cmp_tmp)),
                        targets: vec![(0, fail_bb)],
                        otherwise: arm_bb,
                    });
                }
                Pattern::None | Pattern::Some(..) | Pattern::Ok(..) | Pattern::Err(..) => {
                    let expected_tag = match &arm.pattern {
                        Pattern::None => 0i64,
                        Pattern::Some(..) => 1i64,
                        Pattern::Ok(..) => 1i64,
                        Pattern::Err(..) => 0i64,
                        _ => 0i64,
                    };
                    let discr_tmp = self.alloc_temp(HrType::Int);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(discr_tmp),
                        rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(
                            scrut_loc,
                        ))),
                    });
                    self.terminate(MirTerminator::SwitchInt {
                        discr: MirOperand::Copy(MirPlace::local(discr_tmp)),
                        targets: vec![(expected_tag, arm_bb)],
                        otherwise: fail_bb,
                    });
                }
                Pattern::Variant { path, .. } => {
                    let expected_tag = match self.meta.find_variant(path) {
                        Some((_, _, tag, _)) => i64::from(tag),
                        None => 0,
                    };
                    let discr_tmp = self.alloc_temp(HrType::Int);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(discr_tmp),
                        rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(
                            scrut_loc,
                        ))),
                    });
                    self.terminate(MirTerminator::SwitchInt {
                        discr: MirOperand::Copy(MirPlace::local(discr_tmp)),
                        targets: vec![(expected_tag, arm_bb)],
                        otherwise: fail_bb,
                    });
                }
                Pattern::Tuple(elems) => {
                    let elem_tys: Vec<HrType> = match &s_ty {
                        HrType::Tuple(ts) => ts.clone(),
                        _ => Vec::new(),
                    };
                    let mut all_irref = true;
                    for (i, sub_pat) in elems.iter().enumerate() {
                        if matches!(sub_pat, Pattern::Wildcard) {
                            continue;
                        }
                        if matches!(sub_pat, Pattern::Ident(n) if self.meta.find_variant(core::slice::from_ref(n)).is_none())
                        {
                            continue;
                        }
                        all_irref = false;
                        let ety = match elem_tys.get(i) {
                            Some(t) => t.clone(),
                            None => HrType::Int,
                        };
                        let field_tmp = self.alloc_temp(ety.clone());
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(field_tmp),
                            rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                                local: scrut_loc,
                                projections: vec![MirProjection::Field(i, format!("{i}"))],
                            })),
                        });
                        let next_bb = self.new_block();
                        self.lower_refutable_subpattern_test(
                            sub_pat, field_tmp, &ety, next_bb, fail_bb,
                        );
                        self.switch_to(next_bb);
                    }
                    if all_irref {
                        has_irrefutable_arm = true;
                    }
                    self.terminate(MirTerminator::Goto(arm_bb));
                }
                Pattern::Struct { path, fields, .. } => {
                    let sname = path.join("::");
                    let schema = self.meta.structs.get(&sname).cloned();
                    let mut all_irref = true;
                    for (fname, sub_pat) in fields {
                        if matches!(sub_pat, Pattern::Wildcard) {
                            continue;
                        }
                        if matches!(sub_pat, Pattern::Ident(n) if self.meta.find_variant(core::slice::from_ref(n)).is_none())
                        {
                            continue;
                        }
                        all_irref = false;
                        let (fidx, fty) = match schema
                            .as_ref()
                            .and_then(|fs| fs.iter().enumerate().find(|(_, (n, _))| n == fname))
                        {
                            Some((idx, (_, ty))) => (idx, ty.clone()),
                            None => (0, HrType::Int),
                        };
                        let field_tmp = self.alloc_temp(fty.clone());
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(field_tmp),
                            rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                                local: scrut_loc,
                                projections: vec![MirProjection::Field(fidx, fname.clone())],
                            })),
                        });
                        let next_bb = self.new_block();
                        self.lower_refutable_subpattern_test(
                            sub_pat, field_tmp, &fty, next_bb, fail_bb,
                        );
                        self.switch_to(next_bb);
                    }
                    if all_irref {
                        has_irrefutable_arm = true;
                    }
                    self.terminate(MirTerminator::Goto(arm_bb));
                }
            }

            self.switch_to(arm_bb);
            self.push_scope();
            self.bind_pattern(&arm.pattern, scrut_loc, &s_ty, scrut_origin);
            let (a_op, a_ty) = self.lower_stmts(&arm.body);
            if out_ty == HrType::Void {
                out_ty = a_ty.clone();
            }
            if let Some(d) = dest {
                if !self.terminated {
                    self.mark_moved_operand(&a_op);
                    let coerced = match expected_ty {
                        Some(exp) => self.coerce_operand_to_ty(a_op, &a_ty, exp),
                        None => a_op,
                    };
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(d),
                        rvalue: MirRvalue::Use(coerced),
                    });
                }
            }
            self.pop_scope();
            if !self.terminated {
                Self::join_drop_states_into(&mut merged_states, &self.drop_states, pre_len);
            }
            self.terminate(MirTerminator::Goto(merge_bb));
            self.drop_states[..pre_len].copy_from_slice(&pre_states);
            self.switch_to(fail_bb);
        }
        if !has_irrefutable_arm {
            Self::join_drop_states_into(&mut merged_states, &pre_states, pre_len);
        }
        self.terminate(MirTerminator::Goto(merge_bb));
        self.switch_to(merge_bb);
        if let Some(acc) = merged_states {
            self.drop_states[..pre_len].copy_from_slice(&acc);
        } else {
            self.drop_states[..pre_len].copy_from_slice(&pre_states);
        }
        match expected_ty {
            Some(exp) => exp.clone(),
            None => out_ty,
        }
    }

    pub(super) fn bind_pattern(
        &mut self,
        pat: &Pattern,
        scrut_loc: LocalId,
        scrut_ty: &HrType,
        scrut_origin: Option<LocalId>,
    ) {
        match pat {
            Pattern::Ident(name) => {
                if self
                    .meta
                    .find_variant(core::slice::from_ref(name))
                    .is_none()
                {
                    if let Some(origin) = scrut_origin {
                        self.mark_moved_local(origin);
                    }
                    let loc = self.alloc_named(name, scrut_ty.clone(), false);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(loc),
                        rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace::local(scrut_loc))),
                    });
                }
            }
            Pattern::Some(inner) | Pattern::Ok(inner) | Pattern::Err(inner) => {
                let payload_ty = match scrut_ty {
                    HrType::Option(t) => (**t).clone(),
                    HrType::Result(ok, _) if matches!(pat, Pattern::Ok(..)) => (**ok).clone(),
                    HrType::Result(_, err) if matches!(pat, Pattern::Err(..)) => (**err).clone(),
                    _ => HrType::Int,
                };
                let tmp = self.alloc_temp(payload_ty.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                        local: scrut_loc,
                        projections: vec![MirProjection::Field(1, "payload".to_string())],
                    })),
                });
                self.bind_pattern(inner, tmp, &payload_ty, None);
            }
            Pattern::Variant { path, bindings } => {
                let field_tys = self.meta.find_variant_fields(path);
                for (i, b) in bindings.iter().enumerate() {
                    let fty = match field_tys.as_ref().and_then(|fs| fs.get(i)) {
                        Some(t) => self.meta.resolve_alias(t.clone()),
                        None => HrType::Int,
                    };
                    let tmp = self.alloc_temp(fty.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(tmp),
                        rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                            local: scrut_loc,
                            projections: vec![MirProjection::Field(i + 1, format!("f{i}"))],
                        })),
                    });
                    self.bind_pattern(b, tmp, &fty, None);
                }
            }
            Pattern::Tuple(elems) => {
                for (i, b) in elems.iter().enumerate() {
                    let ety = match scrut_ty {
                        HrType::Tuple(ts) => match ts.get(i) {
                            Some(t) => t.clone(),
                            None => HrType::Int,
                        },
                        _ => HrType::Int,
                    };
                    let tmp = self.alloc_temp(ety.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(tmp),
                        rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                            local: scrut_loc,
                            projections: vec![MirProjection::Field(i, format!("{i}"))],
                        })),
                    });
                    self.bind_pattern(b, tmp, &ety, None);
                }
            }
            Pattern::Struct { path, fields, .. } => {
                let sname = path.join("::");
                let schema = self.meta.structs.get(&sname).cloned();
                for (fname, fpat) in fields {
                    let (fidx, fty) = match schema
                        .as_ref()
                        .and_then(|fs| fs.iter().enumerate().find(|(_, (n, _))| n == fname))
                    {
                        Some((idx, (_, ty))) => (idx, ty.clone()),
                        None => (0, HrType::Int),
                    };
                    let tmp = self.alloc_temp(fty.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(tmp),
                        rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                            local: scrut_loc,
                            projections: vec![MirProjection::Field(fidx, fname.clone())],
                        })),
                    });
                    self.bind_pattern(fpat, tmp, &fty, None);
                }
            }
            Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
        }
    }

    fn lower_refutable_subpattern_test(
        &mut self,
        pat: &Pattern,
        field_loc: LocalId,
        field_ty: &HrType,
        next_bb: BlockId,
        fail_bb: BlockId,
    ) {
        match pat {
            Pattern::Literal(lit_expr) => {
                let (lit_op, _) = self.lower_expr(lit_expr);
                let cmp_tmp = self.alloc_temp(HrType::Bool);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(cmp_tmp),
                    rvalue: MirRvalue::BinaryOp {
                        op: BinOp::Eq,
                        lhs: MirOperand::Copy(MirPlace::local(field_loc)),
                        rhs: coerce_const_to_ty(lit_op, field_ty),
                        ty: field_ty.clone(),
                    },
                });
                self.terminate(MirTerminator::SwitchInt {
                    discr: MirOperand::Copy(MirPlace::local(cmp_tmp)),
                    targets: vec![(0, fail_bb)],
                    otherwise: next_bb,
                });
            }
            Pattern::Ident(name) => {
                if let Some((_, _, tag, 0)) = self.meta.find_variant(core::slice::from_ref(name)) {
                    let discr_tmp = self.alloc_temp(HrType::Int);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(discr_tmp),
                        rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(
                            field_loc,
                        ))),
                    });
                    self.terminate(MirTerminator::SwitchInt {
                        discr: MirOperand::Copy(MirPlace::local(discr_tmp)),
                        targets: vec![(i64::from(tag), next_bb)],
                        otherwise: fail_bb,
                    });
                } else {
                    self.terminate(MirTerminator::Goto(next_bb));
                }
            }
            Pattern::None | Pattern::Some(..) | Pattern::Ok(..) | Pattern::Err(..) => {
                let expected_tag = match pat {
                    Pattern::None | Pattern::Err(..) => 0i64,
                    _ => 1i64,
                };
                let discr_tmp = self.alloc_temp(HrType::Int);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(discr_tmp),
                    rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(field_loc))),
                });
                self.terminate(MirTerminator::SwitchInt {
                    discr: MirOperand::Copy(MirPlace::local(discr_tmp)),
                    targets: vec![(expected_tag, next_bb)],
                    otherwise: fail_bb,
                });
            }
            Pattern::Variant { path, .. } => {
                let expected_tag = match self.meta.find_variant(path) {
                    Some((_, _, tag, _)) => i64::from(tag),
                    None => 0,
                };
                let discr_tmp = self.alloc_temp(HrType::Int);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(discr_tmp),
                    rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(field_loc))),
                });
                self.terminate(MirTerminator::SwitchInt {
                    discr: MirOperand::Copy(MirPlace::local(discr_tmp)),
                    targets: vec![(expected_tag, next_bb)],
                    otherwise: fail_bb,
                });
            }
            Pattern::Wildcard | Pattern::Tuple(_) | Pattern::Struct { .. } => {
                self.terminate(MirTerminator::Goto(next_bb));
            }
        }
    }
}
