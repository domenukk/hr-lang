//! Trait (`aura`) metadata, `lowkey` default-parameter resolution, concrete-to-trait boxing,
//! and multi-implementer dynamic dispatch synthesis for `#![no_std]` + `alloc` MIR lowering.

use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use super::{coerce_const_to_ty, FnLower, FnLowerSpec, ModuleMeta};
use crate::{
    ast::{types::HrType, Expr, Param},
    mir::{
        LocalId, MirAggregateKind, MirConst, MirFunction, MirOperand, MirPlace, MirProjection,
        MirRvalue, MirStmt, MirTerminator,
    },
    span::Span,
};

/// Prefix for synthesized multi-implementer trait dispatch functions.
pub(super) const TRAIT_DISPATCH_PREFIX: &str = "__hr_trait_dispatch_";

/// Synthetic enum name prefix used for tagged trait-object aggregates (`[tag, payload]`).
pub(super) const DYN_TRAIT_ENUM_PREFIX: &str = "__hr_dyn_";

/// Field name of the concrete payload slot (word 1) inside a tagged trait object.
pub(super) const TRAIT_PAYLOAD_FIELD: &str = "data";

/// Word index of the concrete payload slot inside a tagged trait object (word 0 is the type tag).
pub(super) const TRAIT_PAYLOAD_FIELD_IDX: usize = 1;

/// Synthetic receiver parameter name inside a synthesized trait dispatcher.
pub(super) const DISPATCH_RECEIVER_NAME: &str = "__dyn_self";

/// Canonical `self` parameter identifier.
pub(super) const SELF_NAME_SELF: &str = "self";

/// Canonical HR-Lang `me` receiver parameter identifier.
pub(super) const SELF_NAME_ME: &str = "me";

/// Receiver passing convention for an impl or trait method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SelfParamMode {
    /// Static associated function without a `me`/`self` receiver.
    NoSelf,
    /// Owned value receiver (`me` or `jk me`).
    ByVal,
    /// Shared reference receiver (`&me`).
    ByRef,
    /// Mutable reference receiver (`&jk me`).
    ByRefMut,
}

/// Metadata recorded from an `Item::Trait` (`aura`) method declaration.
#[derive(Debug, Clone)]
pub(super) struct TraitMethodMeta {
    pub(super) param_tys: Vec<HrType>,
    pub(super) param_names: Vec<String>,
    pub(super) defaults: Vec<Option<Expr>>,
    pub(super) ret_ty: HrType,
    pub(super) self_mode: SelfParamMode,
    pub(super) span: Span,
}

/// Concrete implementer entry for a `(trait_name, method_name)` pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TraitImplTarget {
    pub(super) concrete_type: String,
    pub(super) mangled_fn: String,
}

fn contains_self_type(ty: &HrType) -> bool {
    match ty {
        HrType::SelfType => true,
        HrType::Ref(inner, _) | HrType::RefMut(inner, _) => contains_self_type(inner),
        _ => false,
    }
}

/// Classifies the receiver convention (`NoSelf`, `ByVal`, `ByRef`, `ByRefMut`) of a method.
pub(super) fn classify_self_param(params: &[Param]) -> SelfParamMode {
    let Some(first) = params.first() else {
        return SelfParamMode::NoSelf;
    };
    let is_self =
        first.name == SELF_NAME_SELF || first.name == SELF_NAME_ME || contains_self_type(&first.ty);
    if !is_self {
        return SelfParamMode::NoSelf;
    }
    match &first.ty {
        HrType::RefMut(..) => SelfParamMode::ByRefMut,
        HrType::Ref(..) => SelfParamMode::ByRef,
        _ => SelfParamMode::ByVal,
    }
}

/// Recursively substitutes [`HrType::SelfType`] with `target` inside a type expression.
pub(super) fn substitute_self_type(ty: &HrType, target: &HrType) -> HrType {
    match ty {
        HrType::SelfType => target.clone(),
        HrType::Ref(inner, lt) => {
            HrType::Ref(Box::new(substitute_self_type(inner, target)), lt.clone())
        }
        HrType::RefMut(inner, lt) => {
            HrType::RefMut(Box::new(substitute_self_type(inner, target)), lt.clone())
        }
        HrType::Array(inner) => HrType::Array(Box::new(substitute_self_type(inner, target))),
        HrType::Option(inner) => HrType::Option(Box::new(substitute_self_type(inner, target))),
        HrType::Result(ok, err) => HrType::Result(
            Box::new(substitute_self_type(ok, target)),
            Box::new(substitute_self_type(err, target)),
        ),
        HrType::Tuple(elems) => HrType::Tuple(
            elems
                .iter()
                .map(|e| substitute_self_type(e, target))
                .collect(),
        ),
        HrType::HashMap(k, v) => HrType::HashMap(
            Box::new(substitute_self_type(k, target)),
            Box::new(substitute_self_type(v, target)),
        ),
        HrType::Generic(name, args) => HrType::Generic(
            name.clone(),
            args.iter()
                .map(|a| substitute_self_type(a, target))
                .collect(),
        ),
        HrType::Function(params, ret) => HrType::Function(
            params
                .iter()
                .map(|p| substitute_self_type(p, target))
                .collect(),
            Box::new(substitute_self_type(ret, target)),
        ),
        other => other.clone(),
    }
}

/// Extracts the base nominal type name from a `Named` or `Generic` type.
pub(super) fn extract_named_base(ty: &HrType) -> Option<String> {
    match ty {
        HrType::Named(n) | HrType::Generic(n, _) => Some(n.clone()),
        _ => None,
    }
}

/// Unwraps one layer of `Ref` / `RefMut` after alias resolution.
/// Returns `(inner_resolved_type, is_ref, is_mut_ref)`.
pub(super) fn peel_ref_type(meta: &ModuleMeta, ty: &HrType) -> (HrType, bool, bool) {
    let resolved = meta.resolve_alias(ty.clone());
    match resolved {
        HrType::Ref(inner, _) => (meta.resolve_alias(*inner), true, false),
        HrType::RefMut(inner, _) => (meta.resolve_alias(*inner), true, true),
        other => (other, false, false),
    }
}

impl ModuleMeta {
    /// Returns `true` when `trait_name` has 2 or more distinct concrete implementers.
    pub(super) fn is_multi_impl_trait(&self, trait_name: &str) -> bool {
        match self.trait_impl_types.get(trait_name) {
            Some(types) => types.len() >= 2,
            None => false,
        }
    }

    /// Returns the deterministic 0-based type tag for `concrete_type` implementing `trait_name`.
    pub(super) fn trait_impl_tag(&self, trait_name: &str, concrete_type: &str) -> Option<u32> {
        let impls = self.trait_impl_types.get(trait_name)?;
        impls
            .iter()
            .position(|name| name == concrete_type)
            .map(|idx| idx as u32)
    }

    /// Resolves a qualified `PathExpr` (e.g. `Point's origin`, `Alias's create`, `mod's fn`) to
    /// its registered MIR function name if one exists in `fn_sigs`.
    pub(super) fn resolve_qualified_fn(&self, segments: &[String]) -> Option<String> {
        if segments.len() >= 2 {
            let head = segments[..segments.len() - 1].join("::");
            let tail = &segments[segments.len() - 1];
            let resolved_head = match self.resolve_alias(HrType::Named(head.clone())) {
                HrType::Named(n) | HrType::Generic(n, _) => n,
                _ => head.clone(),
            };
            let alias_mangled = format!("{resolved_head}_{tail}");
            if self.fn_sigs.contains_key(&alias_mangled) {
                return Some(alias_mangled);
            }
            let direct_mangled = format!("{head}_{tail}");
            if self.fn_sigs.contains_key(&direct_mangled) {
                return Some(direct_mangled);
            }
            let joined_colon = segments.join("::");
            if self.fn_sigs.contains_key(&joined_colon) {
                return Some(joined_colon);
            }
            let joined_under = segments.join("_");
            if self.fn_sigs.contains_key(&joined_under) {
                return Some(joined_under);
            }
            None
        } else if let Some(first) = segments.first() {
            if self.fn_sigs.contains_key(first) {
                Some(first.clone())
            } else {
                None
            }
        } else {
            None
        }
    }

    /// Ensures the synthesized dispatcher `__hr_trait_dispatch_<Trait>_<method>` exists and
    /// returns its MIR function name.
    pub(super) fn ensure_trait_dispatcher(&mut self, trait_name: &str, method: &str) -> String {
        let key = (trait_name.to_string(), method.to_string());
        if let Some(existing) = self.synthesized_dispatchers.get(&key) {
            return existing.clone();
        }

        let dispatch_name = format!("{TRAIT_DISPATCH_PREFIX}{trait_name}_{method}");
        self.synthesized_dispatchers
            .insert(key.clone(), dispatch_name.clone());

        let targets = match self.trait_method_targets.get(&key) {
            Some(list) => list.clone(),
            None => Vec::new(),
        };

        let trait_ty = HrType::Named(trait_name.to_string());
        let (param_tys, param_names, defaults, ret_ty, span) =
            if let Some(decl) = self.trait_method_decls.get(&key).cloned() {
                let mut ptys = Vec::with_capacity(decl.param_tys.len() + 1);
                let mut pnames = Vec::with_capacity(decl.param_names.len() + 1);
                let mut defs = Vec::with_capacity(decl.defaults.len() + 1);
                ptys.push(trait_ty.clone());
                pnames.push(DISPATCH_RECEIVER_NAME.to_string());
                defs.push(None);
                let start_idx = if decl.self_mode == SelfParamMode::NoSelf {
                    0
                } else {
                    1
                };
                let first_impl_defaults = targets
                    .first()
                    .and_then(|t| self.fn_defaults.get(&t.mangled_fn))
                    .cloned();
                for i in start_idx..decl.param_tys.len() {
                    let resolved_ty =
                        self.resolve_alias(substitute_self_type(&decl.param_tys[i], &trait_ty));
                    ptys.push(resolved_ty);
                    let pname = match decl.param_names.get(i) {
                        Some(n) => n.clone(),
                        None => format!("arg{i}"),
                    };
                    pnames.push(pname);
                    let decl_def = decl.defaults.get(i).cloned().flatten();
                    let eff_def = match decl_def {
                        Some(expr) => Some(expr),
                        None => first_impl_defaults
                            .as_ref()
                            .and_then(|v| v.get(i))
                            .cloned()
                            .flatten(),
                    };
                    defs.push(eff_def);
                }
                let rty = self.resolve_alias(substitute_self_type(&decl.ret_ty, &trait_ty));
                (ptys, pnames, defs, rty, decl.span)
            } else if let Some(first) = targets.first() {
                let (first_ptys, first_ret) = match self.fn_sigs.get(&first.mangled_fn) {
                    Some(sig) => sig.clone(),
                    None => (vec![trait_ty.clone()], HrType::Int),
                };
                let first_pnames = match self.fn_param_names.get(&first.mangled_fn) {
                    Some(ns) => ns.clone(),
                    None => Vec::new(),
                };
                let first_defs = match self.fn_defaults.get(&first.mangled_fn) {
                    Some(ds) => ds.clone(),
                    None => Vec::new(),
                };
                let first_mode = match self.fn_self_modes.get(&first.mangled_fn) {
                    Some(&mode) => mode,
                    None => SelfParamMode::ByVal,
                };
                let mut ptys = Vec::with_capacity(first_ptys.len() + 1);
                let mut pnames = Vec::with_capacity(first_ptys.len() + 1);
                let mut defs = Vec::with_capacity(first_ptys.len() + 1);
                ptys.push(trait_ty.clone());
                pnames.push(DISPATCH_RECEIVER_NAME.to_string());
                defs.push(None);
                let start_idx = if first_mode == SelfParamMode::NoSelf {
                    0
                } else {
                    1
                };
                for (i, pty) in first_ptys.iter().enumerate().skip(start_idx) {
                    ptys.push(pty.clone());
                    let pname = match first_pnames.get(i) {
                        Some(n) => n.clone(),
                        None => format!("arg{i}"),
                    };
                    pnames.push(pname);
                    defs.push(first_defs.get(i).cloned().flatten());
                }
                (ptys, pnames, defs, first_ret, Span::new(1, 1, 0, 0))
            } else {
                (
                    vec![trait_ty],
                    vec![DISPATCH_RECEIVER_NAME.to_string()],
                    vec![None],
                    HrType::Int,
                    Span::new(1, 1, 0, 0),
                )
            };

        self.fn_sigs
            .insert(dispatch_name.clone(), (param_tys.clone(), ret_ty.clone()));
        self.fn_param_names
            .insert(dispatch_name.clone(), param_names.clone());
        self.fn_self_modes
            .insert(dispatch_name.clone(), SelfParamMode::ByVal);
        if defaults.iter().any(Option::is_some) {
            self.fn_defaults.insert(dispatch_name.clone(), defaults);
        }

        let mut tagged_arms: Vec<(u32, String, String, SelfParamMode)> = Vec::new();
        for target in &targets {
            if let Some(tag) = self.trait_impl_tag(trait_name, &target.concrete_type) {
                if self.fn_sigs.contains_key(&target.mangled_fn) {
                    let impl_mode = match self.fn_self_modes.get(&target.mangled_fn) {
                        Some(&m) => m,
                        None => SelfParamMode::ByVal,
                    };
                    tagged_arms.push((
                        tag,
                        target.concrete_type.clone(),
                        target.mangled_fn.clone(),
                        impl_mode,
                    ));
                }
            }
        }
        tagged_arms.sort_by_key(|(tag, _, _, _)| *tag);

        let dispatcher_fn = build_trait_dispatcher_fn(
            self,
            &dispatch_name,
            &param_tys,
            &param_names,
            &ret_ty,
            &tagged_arms,
            span,
        );
        self.dispatcher_fns.push(dispatcher_fn);
        dispatch_name
    }
}

fn build_trait_dispatcher_fn(
    meta: &mut ModuleMeta,
    dispatch_name: &str,
    param_tys: &[HrType],
    param_names: &[String],
    ret_ty: &HrType,
    tagged_arms: &[(u32, String, String, SelfParamMode)],
    span: Span,
) -> MirFunction {
    let synth_params: Vec<Param> = param_tys
        .iter()
        .enumerate()
        .map(|(idx, ty)| Param {
            name: match param_names.get(idx) {
                Some(n) => n.clone(),
                None => format!("p{idx}"),
            },
            ty: ty.clone(),
            is_mutable: false,
            default_value: None,
            span,
        })
        .collect();

    let mut lowerer = FnLower::new(
        meta,
        FnLowerSpec {
            name: dispatch_name.to_string(),
            is_public: false,
            params: &synth_params,
            ret_ty: ret_ty.clone(),
            slob_limit: None,
            self_ty: None,
            span,
        },
    );

    let discr_local = lowerer.alloc_temp(HrType::Int);
    lowerer.emit(MirStmt::Assign {
        place: MirPlace::local(discr_local),
        rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(LocalId(1)))),
    });

    let ret_bb = lowerer.new_block();
    let unreach_bb = lowerer.new_block();
    let mut switch_targets = Vec::with_capacity(tagged_arms.len());
    let mut arm_blocks = Vec::with_capacity(tagged_arms.len());
    for (tag, _, _, _) in tagged_arms {
        let arm_bb = lowerer.new_block();
        switch_targets.push((i64::from(*tag), arm_bb));
        arm_blocks.push(arm_bb);
    }

    lowerer.terminate(MirTerminator::SwitchInt {
        discr: MirOperand::Copy(MirPlace::local(discr_local)),
        targets: switch_targets,
        otherwise: unreach_bb,
    });

    for ((_, concrete_type, mangled_fn, impl_mode), arm_bb) in tagged_arms.iter().zip(arm_blocks) {
        lowerer.switch_to(arm_bb);
        let mut call_args = Vec::with_capacity(param_tys.len());
        let payload_place = MirPlace {
            local: LocalId(1),
            projections: vec![MirProjection::Field(
                TRAIT_PAYLOAD_FIELD_IDX,
                TRAIT_PAYLOAD_FIELD.to_string(),
            )],
        };
        match impl_mode {
            SelfParamMode::ByVal => {
                let concrete_ty = HrType::Named(concrete_type.clone());
                let payload_loc = lowerer.alloc_temp(concrete_ty);
                lowerer.emit(MirStmt::Assign {
                    place: MirPlace::local(payload_loc),
                    rvalue: MirRvalue::Use(MirOperand::Copy(payload_place)),
                });
                call_args.push(MirOperand::Copy(MirPlace::local(payload_loc)));
            }
            SelfParamMode::ByRef | SelfParamMode::ByRefMut => {
                let is_mut = *impl_mode == SelfParamMode::ByRefMut;
                let concrete_ty = HrType::Named(concrete_type.clone());
                let ref_ty = if is_mut {
                    HrType::RefMut(Box::new(concrete_ty), None)
                } else {
                    HrType::Ref(Box::new(concrete_ty), None)
                };
                let ref_loc = lowerer.alloc_temp(ref_ty);
                lowerer.emit(MirStmt::Assign {
                    place: MirPlace::local(ref_loc),
                    rvalue: MirRvalue::Ref {
                        mutable: is_mut,
                        place: payload_place,
                    },
                });
                call_args.push(MirOperand::Copy(MirPlace::local(ref_loc)));
            }
            SelfParamMode::NoSelf => {}
        }
        for arg_idx in 2..=param_tys.len() {
            call_args.push(MirOperand::Copy(MirPlace::local(LocalId(arg_idx))));
        }
        lowerer.terminate(MirTerminator::Call {
            callee: MirOperand::Const(MirConst::FnRef(mangled_fn.clone())),
            args: call_args,
            dest: MirPlace::local(LocalId(0)),
            target: ret_bb,
            is_indirect: false,
        });
    }

    lowerer.switch_to(unreach_bb);
    lowerer.terminate(MirTerminator::Unreachable);

    lowerer.switch_to(ret_bb);
    lowerer.terminate(MirTerminator::Return);

    lowerer.finish()
}

impl<'a> FnLower<'a> {
    /// Boxes a concrete value into a 2-word tagged trait object `[tag, payload]`.
    fn box_trait_value(
        &mut self,
        trait_name: &str,
        concrete_name: &str,
        tag: u32,
        val_op: MirOperand,
    ) -> (LocalId, HrType) {
        let trait_ty = HrType::Named(trait_name.to_string());
        let tmp = self.alloc_temp(trait_ty.clone());
        self.emit(MirStmt::Assign {
            place: MirPlace::local(tmp),
            rvalue: MirRvalue::Aggregate {
                kind: MirAggregateKind::Enum {
                    enum_name: format!("{DYN_TRAIT_ENUM_PREFIX}{trait_name}"),
                    variant: concrete_name.to_string(),
                    tag,
                },
                operands: vec![val_op],
            },
        });
        (tmp, trait_ty)
    }

    /// Coerces an operand from `actual_ty` to `expected_ty`, handling integer literal
    /// sizing AND concrete-to-trait boxing (`T -> Trait`, `&T / &jk T -> &Trait / &jk Trait`)
    /// whenever `expected_ty` targets a multi-implementer trait.
    pub(super) fn coerce_operand_to_ty(
        &mut self,
        op: MirOperand,
        actual_ty: &HrType,
        expected_ty: &HrType,
    ) -> MirOperand {
        let exp_resolved = self.meta.resolve_alias(expected_ty.clone());
        let act_resolved = self.meta.resolve_alias(actual_ty.clone());
        let op = coerce_const_to_ty(op, &exp_resolved);

        let (exp_inner, exp_is_ref, exp_is_mut) = peel_ref_type(self.meta, &exp_resolved);
        let op = if !exp_is_ref {
            self.materialize_copy_aggregate(op, &act_resolved)
        } else {
            op
        };
        let Some(trait_name) = extract_named_base(&exp_inner) else {
            return op;
        };
        if !self.meta.is_multi_impl_trait(&trait_name) {
            return op;
        }

        let (act_inner, act_is_ref, _) = peel_ref_type(self.meta, &act_resolved);
        let Some(concrete_name) = extract_named_base(&act_inner) else {
            return op;
        };
        let Some(tag) = self.meta.trait_impl_tag(&trait_name, &concrete_name) else {
            return op;
        };

        if !exp_is_ref && !act_is_ref {
            let (boxed, _) = self.box_trait_value(&trait_name, &concrete_name, tag, op);
            return MirOperand::Move(MirPlace::local(boxed));
        }

        if exp_is_ref && act_is_ref {
            let val_tmp = self.alloc_temp(act_inner);
            let deref_place = match op {
                MirOperand::Copy(mut place) | MirOperand::Move(mut place) => {
                    place.projections.push(MirProjection::Deref);
                    place
                }
                MirOperand::Const(c) => {
                    let ref_slot = self.alloc_temp(act_resolved);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(ref_slot),
                        rvalue: MirRvalue::Use(MirOperand::Const(c)),
                    });
                    MirPlace {
                        local: ref_slot,
                        projections: vec![MirProjection::Deref],
                    }
                }
            };
            self.emit(MirStmt::Assign {
                place: MirPlace::local(val_tmp),
                rvalue: MirRvalue::Use(MirOperand::Copy(deref_place)),
            });
            let (boxed, trait_ty) = self.box_trait_value(
                &trait_name,
                &concrete_name,
                tag,
                MirOperand::Copy(MirPlace::local(val_tmp)),
            );
            let ref_ty = if exp_is_mut {
                HrType::RefMut(Box::new(trait_ty), None)
            } else {
                HrType::Ref(Box::new(trait_ty), None)
            };
            let ref_tmp = self.alloc_temp(ref_ty);
            self.emit(MirStmt::Assign {
                place: MirPlace::local(ref_tmp),
                rvalue: MirRvalue::Ref {
                    mutable: exp_is_mut,
                    place: MirPlace::local(boxed),
                },
            });
            return MirOperand::Copy(MirPlace::local(ref_tmp));
        }

        op
    }

    /// Lowers explicit call arguments (reordering named kwargs when `labels` are present),
    /// pads omitted trailing `lowkey` default expressions, and coerces every operand to its
    /// declared parameter type.
    pub(super) fn lower_args_with_defaults(
        &mut self,
        fn_name: &str,
        arg_offset: usize,
        args: &[Expr],
        labels: &[Option<String>],
        out_args: &mut Vec<MirOperand>,
    ) {
        let param_tys = match self.meta.fn_sigs.get(fn_name) {
            Some((ps, _)) => ps.clone(),
            None => Vec::new(),
        };
        let defaults = self.meta.fn_defaults.get(fn_name).cloned();
        let has_labels = labels.iter().any(Option::is_some);

        if has_labels {
            if let Some(param_names) = self.meta.fn_param_names.get(fn_name).cloned() {
                if arg_offset <= param_names.len() {
                    let target_names = &param_names[arg_offset..];
                    let mut ordered: Vec<Option<Expr>> = vec![None; target_names.len()];
                    let mut pos_cursor = 0usize;
                    for (idx, arg_expr) in args.iter().enumerate() {
                        let lbl_opt = labels.get(idx).and_then(|l| l.as_deref());
                        if let Some(lbl) = lbl_opt {
                            if let Some(pos) = target_names.iter().position(|p| p == lbl) {
                                ordered[pos] = Some(arg_expr.clone());
                            }
                        } else {
                            while pos_cursor < ordered.len() && ordered[pos_cursor].is_some() {
                                pos_cursor += 1;
                            }
                            if pos_cursor < ordered.len() {
                                ordered[pos_cursor] = Some(arg_expr.clone());
                                pos_cursor += 1;
                            }
                        }
                    }
                    if let Some(ref def_list) = defaults {
                        for (slot_idx, slot) in ordered.iter_mut().enumerate() {
                            if slot.is_none() {
                                if let Some(Some(def_expr)) = def_list.get(arg_offset + slot_idx) {
                                    *slot = Some(def_expr.clone());
                                }
                            }
                        }
                    }
                    for (slot_idx, slot_expr) in ordered.into_iter().enumerate() {
                        if let Some(expr) = slot_expr {
                            let param_idx = arg_offset + slot_idx;
                            let expected = param_tys.get(param_idx);
                            let (op, ty) = self.lower_expr_with_expected(&expr, expected);
                            let coerced = match expected {
                                Some(pty) => self.coerce_operand_to_ty(op, &ty, pty),
                                None => op,
                            };
                            out_args.push(coerced);
                        }
                    }
                    return;
                }
            }
        }

        for (i, arg_expr) in args.iter().enumerate() {
            let param_idx = arg_offset + i;
            let expected = param_tys.get(param_idx);
            let (op, ty) = self.lower_expr_with_expected(arg_expr, expected);
            let coerced = match expected {
                Some(pty) => self.coerce_operand_to_ty(op, &ty, pty),
                None => op,
            };
            out_args.push(coerced);
        }

        if let Some(def_list) = defaults {
            let start_idx = arg_offset + args.len();
            for (param_idx, def_opt) in def_list.iter().enumerate().skip(start_idx) {
                if let Some(def_expr) = def_opt {
                    let expected = param_tys.get(param_idx);
                    let (op, ty) = self.lower_expr_with_expected(def_expr, expected);
                    let coerced = match expected {
                        Some(pty) => self.coerce_operand_to_ty(op, &ty, pty),
                        None => op,
                    };
                    out_args.push(coerced);
                }
            }
        }
    }

    /// Lowers a method call (`receiver's method args //`) with:
    /// - Single-evaluation receiver lowering + auto-ref / auto-deref matching `me` / `&me` / `&jk me`
    /// - Zero-overhead direct dispatch for concrete receivers and single-implementer traits
    /// - Synthesized `SwitchInt` dynamic dispatch (`__hr_trait_dispatch_<Trait>_<method>`) for
    ///   multi-implementer polymorphic trait receivers
    /// - Full `lowkey` default-parameter padding and kwargs reordering.
    pub(super) fn lower_method_call(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        labels: &[Option<String>],
    ) -> (MirOperand, HrType) {
        enum RecvSource {
            Place(MirPlace, HrType),
            Value(MirOperand, HrType),
        }

        let recv_src = match self.lower_place(receiver) {
            Some((place, ty)) => RecvSource::Place(place, ty),
            None => {
                let (op, ty) = self.lower_expr(receiver);
                RecvSource::Value(op, ty)
            }
        };

        let raw_recv_ty = match &recv_src {
            RecvSource::Place(_, ty) | RecvSource::Value(_, ty) => ty.clone(),
        };
        let (inner_recv_ty, recv_is_ref, _) = peel_ref_type(self.meta, &raw_recv_ty);
        let base_name_opt = extract_named_base(&inner_recv_ty);
        let base_name_ref = base_name_opt.as_deref();
        let direct_mangled = match base_name_ref {
            Some(name) => format!("{name}_{method}"),
            None => format!("_{method}"),
        };
        let (callee_name, is_poly_dispatch) = if self.meta.fn_sigs.contains_key(&direct_mangled) {
            (direct_mangled, false)
        } else if let Some(base_name) = base_name_ref {
            if let Some(targets) = self
                .meta
                .trait_method_targets
                .get(&(base_name.to_string(), method.to_string()))
                .cloned()
            {
                if targets.len() == 1 {
                    (targets[0].mangled_fn.clone(), false)
                } else if targets.len() >= 2 {
                    let disp = self.meta.ensure_trait_dispatcher(base_name, method);
                    (disp, true)
                } else {
                    (direct_mangled, false)
                }
            } else {
                (direct_mangled, false)
            }
        } else {
            (direct_mangled, false)
        };

        let callee_self_mode = if is_poly_dispatch {
            SelfParamMode::ByVal
        } else {
            match self.meta.fn_self_modes.get(&callee_name) {
                Some(&mode) => mode,
                None => SelfParamMode::ByVal,
            }
        };

        let mut call_args = Vec::with_capacity(args.len() + 2);
        let arg_offset = match callee_self_mode {
            SelfParamMode::NoSelf => 0,
            SelfParamMode::ByVal => {
                let val_op = match recv_src {
                    RecvSource::Place(mut place, _) => {
                        if recv_is_ref {
                            place.projections.push(MirProjection::Deref);
                            let tmp = self.alloc_temp(inner_recv_ty);
                            self.emit(MirStmt::Assign {
                                place: MirPlace::local(tmp),
                                rvalue: MirRvalue::Use(MirOperand::Copy(place)),
                            });
                            MirOperand::Copy(MirPlace::local(tmp))
                        } else {
                            MirOperand::Copy(place)
                        }
                    }
                    RecvSource::Value(op, _) => {
                        if recv_is_ref {
                            let deref_place = match op {
                                MirOperand::Copy(mut p) | MirOperand::Move(mut p) => {
                                    p.projections.push(MirProjection::Deref);
                                    p
                                }
                                MirOperand::Const(c) => {
                                    let slot = self.alloc_temp(raw_recv_ty);
                                    self.emit(MirStmt::Assign {
                                        place: MirPlace::local(slot),
                                        rvalue: MirRvalue::Use(MirOperand::Const(c)),
                                    });
                                    MirPlace {
                                        local: slot,
                                        projections: vec![MirProjection::Deref],
                                    }
                                }
                            };
                            let tmp = self.alloc_temp(inner_recv_ty);
                            self.emit(MirStmt::Assign {
                                place: MirPlace::local(tmp),
                                rvalue: MirRvalue::Use(MirOperand::Copy(deref_place)),
                            });
                            MirOperand::Copy(MirPlace::local(tmp))
                        } else {
                            op
                        }
                    }
                };
                call_args.push(val_op);
                1
            }
            SelfParamMode::ByRef | SelfParamMode::ByRefMut => {
                let wants_mut = callee_self_mode == SelfParamMode::ByRefMut;
                let ref_op = match recv_src {
                    RecvSource::Place(place, _) => {
                        if recv_is_ref {
                            MirOperand::Copy(place)
                        } else {
                            let ref_ty = if wants_mut {
                                HrType::RefMut(Box::new(inner_recv_ty), None)
                            } else {
                                HrType::Ref(Box::new(inner_recv_ty), None)
                            };
                            let tmp = self.alloc_temp(ref_ty);
                            self.emit(MirStmt::Assign {
                                place: MirPlace::local(tmp),
                                rvalue: MirRvalue::Ref {
                                    mutable: wants_mut,
                                    place,
                                },
                            });
                            MirOperand::Copy(MirPlace::local(tmp))
                        }
                    }
                    RecvSource::Value(op, _) => {
                        if recv_is_ref {
                            op
                        } else {
                            let slot = self.alloc_temp(inner_recv_ty.clone());
                            self.emit(MirStmt::Assign {
                                place: MirPlace::local(slot),
                                rvalue: MirRvalue::Use(op),
                            });
                            let ref_ty = if wants_mut {
                                HrType::RefMut(Box::new(inner_recv_ty), None)
                            } else {
                                HrType::Ref(Box::new(inner_recv_ty), None)
                            };
                            let tmp = self.alloc_temp(ref_ty);
                            self.emit(MirStmt::Assign {
                                place: MirPlace::local(tmp),
                                rvalue: MirRvalue::Ref {
                                    mutable: wants_mut,
                                    place: MirPlace::local(slot),
                                },
                            });
                            MirOperand::Copy(MirPlace::local(tmp))
                        }
                    }
                };
                call_args.push(ref_op);
                1
            }
        };

        self.lower_args_with_defaults(&callee_name, arg_offset, args, labels, &mut call_args);

        let ret_ty = match self.meta.fn_sigs.get(&callee_name) {
            Some((_, rt)) => rt.clone(),
            None => HrType::Int,
        };
        let dest = self.alloc_temp(ret_ty.clone());
        let next_bb = self.new_block();
        self.terminate(MirTerminator::Call {
            callee: MirOperand::Const(MirConst::FnRef(callee_name)),
            args: call_args,
            dest: MirPlace::local(dest),
            target: next_bb,
            is_indirect: false,
        });
        self.switch_to(next_bb);
        (MirOperand::Copy(MirPlace::local(dest)), ret_ty)
    }
}
