//! AST -> Typed CFG MIR lowering (`#![no_std]` + `alloc`).

mod expr;
mod expr_ops;
mod idents;
mod match_arms;
mod stmt;
#[cfg(test)]
mod tests;
mod traits;

use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use traits::{
    classify_self_param, extract_named_base, substitute_self_type, SelfParamMode, TraitImplTarget,
    TraitMethodMeta,
};

use super::{
    BasicBlock, BlockId, LocalId, MirConst, MirEnum, MirError, MirExtern, MirFunction, MirGlobal,
    MirLocal, MirOperand, MirOverflowMode, MirPlace, MirProgram, MirRvalue, MirStmt, MirStruct,
    MirTerminator,
};
use crate::{
    ast::{types::HrType, Expr, FunctionDecl, Item, Param, Program, Stmt, UnaryOp},
    lexer::token::{METHOD_ON_CRASHOUT, TRAIT_CRASHOUT, TRAIT_PLOT_ARMOR},
    span::Span,
};

struct ModuleMeta {
    structs: BTreeMap<String, Vec<(String, HrType)>>,
    struct_drops: BTreeMap<String, String>,
    enums: BTreeMap<String, Vec<(String, Vec<HrType>)>>,
    fn_sigs: BTreeMap<String, (Vec<HrType>, HrType)>,
    fn_param_names: BTreeMap<String, Vec<String>>,
    fn_self_modes: BTreeMap<String, SelfParamMode>,
    fn_defaults: BTreeMap<String, Vec<Option<Expr>>>,
    trait_method_decls: BTreeMap<(String, String), TraitMethodMeta>,
    trait_impl_types: BTreeMap<String, Vec<String>>,
    trait_method_targets: BTreeMap<(String, String), Vec<TraitImplTarget>>,
    synthesized_dispatchers: BTreeMap<(String, String), String>,
    dispatcher_fns: Vec<MirFunction>,
    type_aliases: BTreeMap<String, HrType>,
    globals: BTreeMap<String, (HrType, MirConst)>,
    lifted_closures: Vec<MirFunction>,
    next_closure_id: usize,
    errors: Vec<MirError>,
}

impl ModuleMeta {
    pub(super) fn resolve_alias(&self, mut ty: HrType) -> HrType {
        for _ in 0..32 {
            if let HrType::Named(ref n) = ty {
                if let Some(t) = self.type_aliases.get(n) {
                    ty = t.clone();
                    continue;
                }
            }
            break;
        }
        ty
    }

    pub(super) fn drop_fn_for(&self, ty: &HrType) -> Option<String> {
        match self.resolve_alias(ty.clone()) {
            HrType::Named(n) | HrType::Generic(n, _) => self.struct_drops.get(&n).cloned(),
            _ => None,
        }
    }

    pub(super) fn is_plot_armor_type(&self, type_name: &str) -> bool {
        self.trait_impl_types
            .get(TRAIT_PLOT_ARMOR)
            .is_some_and(|impls| impls.iter().any(|t| t == type_name))
    }

    pub(super) fn is_copy_aggregate_type(&self, raw_ty: &HrType, depth: usize) -> bool {
        if depth >= 32 {
            return false;
        }
        match self.resolve_alias(raw_ty.clone()) {
            HrType::Named(sname) | HrType::Generic(sname, _) => {
                self.structs.contains_key(&sname) && self.is_plot_armor_type(&sname)
            }
            HrType::Tuple(elems) => elems.iter().all(|e| self.is_copy_value_type(e, depth + 1)),
            _ => false,
        }
    }

    fn is_copy_value_type(&self, raw_ty: &HrType, depth: usize) -> bool {
        if depth >= 32 {
            return false;
        }
        match self.resolve_alias(raw_ty.clone()) {
            HrType::Int
            | HrType::SizedInt(_)
            | HrType::Float
            | HrType::Bool
            | HrType::Char
            | HrType::Void
            | HrType::Function(..)
            | HrType::Ref(..) => true,
            HrType::Named(sname) | HrType::Generic(sname, _) => {
                (self.structs.contains_key(&sname) || self.enums.contains_key(&sname))
                    && self.is_plot_armor_type(&sname)
            }
            HrType::Tuple(elems) => elems.iter().all(|e| self.is_copy_value_type(e, depth + 1)),
            _ => false,
        }
    }

    pub(super) fn find_variant_fields(&self, path: &[String]) -> Option<Vec<HrType>> {
        if path.len() >= 2 {
            let ename = path[..path.len() - 1].join("::");
            let vname = &path[path.len() - 1];
            if let Some(variants) = self.enums.get(&ename) {
                for (vn, fields) in variants {
                    if vn == vname {
                        return Some(fields.clone());
                    }
                }
            }
        } else if let Some(vname) = path.first() {
            for variants in self.enums.values() {
                for (vn, fields) in variants {
                    if vn == vname {
                        return Some(fields.clone());
                    }
                }
            }
        }
        None
    }

    pub(super) fn find_variant(&self, path: &[String]) -> Option<(String, String, u32, usize)> {
        if path.len() >= 2 {
            let ename = path[..path.len() - 1].join("::");
            let vname = &path[path.len() - 1];
            if let Some(variants) = self.enums.get(&ename) {
                for (tag, (vn, fields)) in variants.iter().enumerate() {
                    if vn == vname {
                        return Some((ename, vn.clone(), tag as u32, fields.len()));
                    }
                }
            }
        } else if let Some(vname) = path.first() {
            for (ename, variants) in &self.enums {
                for (tag, (vn, fields)) in variants.iter().enumerate() {
                    if vn == vname {
                        return Some((ename.clone(), vn.clone(), tag as u32, fields.len()));
                    }
                }
            }
        }
        None
    }
}

/// Compile-time move/drop tracking state for a MIR local.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LocalDropState {
    /// Known live on every control-flow path reaching the current point.
    Live,
    /// Known moved or dropped on every control-flow path reaching the current point.
    Moved,
    /// Live on some incoming paths and moved on others; consult its boolean drop flag.
    Dynamic,
}

impl LocalDropState {
    #[inline]
    pub(super) fn join(self, other: Self) -> Self {
        if self == other {
            self
        } else {
            Self::Dynamic
        }
    }
}

struct LoopCtx {
    break_bb: BlockId,
    continue_bb: BlockId,
    scope_depth: usize,
    break_dest: Option<LocalId>,
    pre_loop_len: usize,
    break_states: Option<Vec<LocalDropState>>,
}

struct FnLower<'a> {
    meta: &'a mut ModuleMeta,
    name: String,
    is_public: bool,
    param_count: usize,
    ret_ty: HrType,
    slob_limit: Option<u64>,
    span: Span,
    locals: Vec<MirLocal>,
    drop_states: Vec<LocalDropState>,
    drop_flags: Vec<Option<LocalId>>,
    blocks: Vec<BasicBlock>,
    cur_bb: BlockId,
    terminated: bool,
    scopes: Vec<Vec<(String, LocalId)>>,
    loops: Vec<LoopCtx>,
    self_ty: Option<HrType>,
}

struct FnLowerSpec<'p> {
    name: String,
    is_public: bool,
    params: &'p [Param],
    ret_ty: HrType,
    slob_limit: Option<u64>,
    self_ty: Option<HrType>,
    span: Span,
}

impl<'a> FnLower<'a> {
    pub(super) fn new(meta: &'a mut ModuleMeta, spec: FnLowerSpec<'_>) -> Self {
        let FnLowerSpec {
            name,
            is_public,
            params,
            ret_ty,
            slob_limit,
            self_ty,
            span,
        } = spec;
        let mut locals = Vec::with_capacity(params.len() + 8);
        let ret_resolved = match &self_ty {
            Some(st) => meta.resolve_alias(substitute_self_type(&ret_ty, st)),
            None => meta.resolve_alias(ret_ty),
        };
        locals.push(MirLocal {
            id: LocalId(0),
            ty: ret_resolved.clone(),
            mutable: true,
            name: Some("_return".to_string()),
            drop_fn: None,
        });
        let mut root_scope = Vec::with_capacity(params.len());
        for (idx, p) in params.iter().enumerate() {
            let pty = match &self_ty {
                Some(st) => meta.resolve_alias(substitute_self_type(&p.ty, st)),
                None => meta.resolve_alias(substitute_self_type(&p.ty, &HrType::Int)),
            };
            let id = LocalId(idx + 1);
            let drop_fn = if matches!(pty, HrType::Ref(..) | HrType::RefMut(..)) {
                None
            } else {
                meta.drop_fn_for(&pty)
            };
            locals.push(MirLocal {
                id,
                ty: pty,
                mutable: p.is_mutable,
                name: Some(p.name.clone()),
                drop_fn,
            });
            root_scope.push((p.name.clone(), id));
        }
        let entry = BasicBlock {
            id: BlockId(0),
            stmts: Vec::new(),
            terminator: MirTerminator::Return,
        };
        let init_len = locals.len();
        let drop_states = vec![LocalDropState::Live; init_len];
        let drop_flags = vec![None; init_len];
        let mut lower = Self {
            meta,
            name,
            is_public,
            param_count: params.len(),
            ret_ty: ret_resolved,
            slob_limit,
            span,
            locals,
            drop_states,
            drop_flags,
            blocks: vec![entry],
            cur_bb: BlockId(0),
            terminated: false,
            scopes: vec![root_scope],
            loops: Vec::new(),
            self_ty,
        };
        for idx in 1..=params.len() {
            let needs_flag = lower
                .locals
                .get(idx)
                .and_then(|l| l.drop_fn.as_deref())
                .is_some_and(|dfn| dfn != lower.name.as_str());
            if needs_flag {
                let flag_loc = lower.alloc_temp(HrType::Bool);
                lower.drop_flags[idx] = Some(flag_loc);
                lower.emit(MirStmt::Assign {
                    place: MirPlace::local(flag_loc),
                    rvalue: MirRvalue::Use(MirOperand::Const(MirConst::Bool(true))),
                });
            }
        }
        lower
    }

    pub(super) fn new_block(&mut self) -> BlockId {
        let id = BlockId(self.blocks.len());
        self.blocks.push(BasicBlock {
            id,
            stmts: Vec::new(),
            terminator: MirTerminator::Return,
        });
        id
    }

    pub(super) fn switch_to(&mut self, bb: BlockId) {
        self.cur_bb = bb;
        self.terminated = false;
    }

    pub(super) fn record_error(&mut self, message: String) {
        self.meta.errors.push(MirError {
            function: self.name.clone(),
            block: Some(self.cur_bb),
            message,
        });
    }

    pub(super) fn has_any_drop_flag(&self) -> bool {
        self.drop_flags.iter().any(Option::is_some)
    }

    pub(super) fn promote_loop_crashout_locals(
        &mut self,
        pre_len: usize,
        mentioned: &BTreeSet<String>,
    ) {
        for i in 0..pre_len {
            if self.drop_flags[i].is_some()
                && self.drop_states[i] != LocalDropState::Dynamic
                && self.locals[i]
                    .name
                    .as_ref()
                    .is_some_and(|n| mentioned.contains(n))
            {
                self.drop_states[i] = LocalDropState::Dynamic;
            }
        }
    }

    pub(super) fn join_drop_states_into(
        acc: &mut Option<Vec<LocalDropState>>,
        cur: &[LocalDropState],
        pre_len: usize,
    ) {
        match acc {
            Some(prev) => {
                for (slot, &state) in prev.iter_mut().zip(cur.iter()).take(pre_len) {
                    *slot = slot.join(state);
                }
            }
            None => {
                *acc = Some(cur[..pre_len].to_vec());
            }
        }
    }

    pub(super) fn mark_moved_local(&mut self, loc: LocalId) {
        let has_drop = match self.locals.get(loc.0) {
            Some(local) => local.drop_fn.is_some(),
            None => false,
        };
        if has_drop {
            if let Some(slot) = self.drop_states.get_mut(loc.0) {
                *slot = LocalDropState::Moved;
            }
            if let Some(flag_loc) = self.drop_flags.get(loc.0).copied().flatten() {
                if !self.terminated {
                    self.blocks[self.cur_bb.0].stmts.push(MirStmt::Assign {
                        place: MirPlace::local(flag_loc),
                        rvalue: MirRvalue::Use(MirOperand::Const(MirConst::Bool(false))),
                    });
                }
            }
        }
    }

    pub(super) fn mark_moved_operand(&mut self, op: &MirOperand) {
        if let MirOperand::Copy(place) | MirOperand::Move(place) = op {
            if place.projections.is_empty() {
                self.mark_moved_local(place.local);
            }
        }
    }

    pub(super) fn clear_moved_local(&mut self, loc: LocalId) {
        if let Some(slot) = self.drop_states.get_mut(loc.0) {
            *slot = LocalDropState::Live;
        }
        if let Some(flag_loc) = self.drop_flags.get(loc.0).copied().flatten() {
            if !self.terminated {
                self.blocks[self.cur_bb.0].stmts.push(MirStmt::Assign {
                    place: MirPlace::local(flag_loc),
                    rvalue: MirRvalue::Use(MirOperand::Const(MirConst::Bool(true))),
                });
            }
        }
    }

    pub(super) fn emit_drop_if_live(&mut self, id: LocalId) {
        if self.terminated {
            return;
        }
        let Some(dfn) = self.locals.get(id.0).and_then(|l| l.drop_fn.clone()) else {
            return;
        };
        if dfn == self.name {
            return;
        }
        let state = match self.drop_states.get(id.0).copied() {
            Some(s) => s,
            None => return,
        };
        match state {
            LocalDropState::Moved => {}
            LocalDropState::Live => {
                if let Some(flag_loc) = self.drop_flags.get(id.0).copied().flatten() {
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(flag_loc),
                        rvalue: MirRvalue::Use(MirOperand::Const(MirConst::Bool(false))),
                    });
                }
                self.emit(MirStmt::Drop {
                    local: id,
                    drop_fn: dfn,
                });
                self.drop_states[id.0] = LocalDropState::Moved;
            }
            LocalDropState::Dynamic => {
                if let Some(flag_loc) = self.drop_flags.get(id.0).copied().flatten() {
                    let drop_bb = self.new_block();
                    let cont_bb = self.new_block();
                    self.terminate(MirTerminator::SwitchInt {
                        discr: MirOperand::Copy(MirPlace::local(flag_loc)),
                        targets: vec![(0, cont_bb)],
                        otherwise: drop_bb,
                    });
                    self.switch_to(drop_bb);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(flag_loc),
                        rvalue: MirRvalue::Use(MirOperand::Const(MirConst::Bool(false))),
                    });
                    self.emit(MirStmt::Drop {
                        local: id,
                        drop_fn: dfn,
                    });
                    self.terminate(MirTerminator::Goto(cont_bb));
                    self.switch_to(cont_bb);
                } else {
                    self.emit(MirStmt::Drop {
                        local: id,
                        drop_fn: dfn,
                    });
                }
                self.drop_states[id.0] = LocalDropState::Moved;
            }
        }
    }

    pub(super) fn emit(&mut self, stmt: MirStmt) {
        if !self.terminated {
            if let MirStmt::Assign { place, rvalue } = &stmt {
                match rvalue {
                    MirRvalue::Use(op)
                        if place.local == LocalId(0) && place.projections.is_empty() =>
                    {
                        self.mark_moved_operand(op);
                    }
                    MirRvalue::Aggregate { operands, .. } => {
                        let moved: Vec<LocalId> = operands
                            .iter()
                            .filter_map(|op| match op {
                                MirOperand::Copy(p) | MirOperand::Move(p)
                                    if p.projections.is_empty() =>
                                {
                                    Some(p.local)
                                }
                                _ => None,
                            })
                            .collect();
                        for loc in moved {
                            self.mark_moved_local(loc);
                        }
                    }
                    _ => {}
                }
            }
            self.blocks[self.cur_bb.0].stmts.push(stmt);
        }
    }

    pub(super) fn terminate(&mut self, term: MirTerminator) {
        if !self.terminated {
            if let MirTerminator::Call {
                callee,
                args,
                dest,
                is_indirect,
                ..
            } = &term
            {
                let param_tys_opt = if !*is_indirect {
                    match callee {
                        MirOperand::Const(MirConst::FnRef(fname)) => {
                            self.meta.fn_sigs.get(fname).map(|(ps, _)| ps.clone())
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                let mut moved_args: Vec<LocalId> = Vec::new();
                for (idx, arg) in args.iter().enumerate() {
                    let param_is_ref = match param_tys_opt.as_ref().and_then(|ps| ps.get(idx)) {
                        Some(pty) => matches!(
                            self.meta.resolve_alias(pty.clone()),
                            HrType::Ref(..) | HrType::RefMut(..)
                        ),
                        None => false,
                    };
                    if !param_is_ref {
                        if let MirOperand::Copy(place) | MirOperand::Move(place) = arg {
                            if place.projections.is_empty() {
                                moved_args.push(place.local);
                            }
                        }
                    }
                }
                for loc in moved_args {
                    self.mark_moved_local(loc);
                }
                if dest.projections.is_empty() {
                    self.clear_moved_local(dest.local);
                }
            }
            self.blocks[self.cur_bb.0].terminator = term;
            self.terminated = true;
        }
    }

    pub(super) fn alloc_temp(&mut self, ty: HrType) -> LocalId {
        let id = LocalId(self.locals.len());
        self.locals.push(MirLocal {
            id,
            ty,
            mutable: true,
            name: None,
            drop_fn: None,
        });
        self.drop_states.push(LocalDropState::Live);
        self.drop_flags.push(None);
        id
    }

    pub(super) fn alloc_named(&mut self, name: &str, ty: HrType, mutable: bool) -> LocalId {
        let resolved = self.meta.resolve_alias(ty);
        let drop_fn = self.meta.drop_fn_for(&resolved);
        let needs_flag = drop_fn
            .as_deref()
            .is_some_and(|dfn| dfn != self.name.as_str());
        let id = LocalId(self.locals.len());
        self.locals.push(MirLocal {
            id,
            ty: resolved,
            mutable,
            name: Some(name.to_string()),
            drop_fn,
        });
        self.drop_states.push(LocalDropState::Live);
        self.drop_flags.push(None);
        self.emit(MirStmt::StorageLive(id));
        if needs_flag {
            let flag_loc = self.alloc_temp(HrType::Bool);
            self.drop_flags[id.0] = Some(flag_loc);
            self.emit(MirStmt::Assign {
                place: MirPlace::local(flag_loc),
                rvalue: MirRvalue::Use(MirOperand::Const(MirConst::Bool(true))),
            });
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.push((name.to_string(), id));
        }
        id
    }

    pub(super) fn lookup_var(&self, name: &str) -> Option<LocalId> {
        for scope in self.scopes.iter().rev() {
            for (n, id) in scope.iter().rev() {
                if n == name {
                    return Some(*id);
                }
            }
        }
        None
    }

    pub(super) fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    pub(super) fn emit_drops_down_to(&mut self, target_depth: usize) {
        let mut to_drop: Vec<LocalId> = Vec::new();
        for scope in self.scopes[target_depth..].iter().rev() {
            for (_, id) in scope.iter().rev() {
                to_drop.push(*id);
            }
        }
        for id in to_drop {
            self.emit_drop_if_live(id);
            self.emit(MirStmt::StorageDead(id));
        }
    }

    pub(super) fn pop_scope(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            if !self.terminated {
                for (_, id) in scope.into_iter().rev() {
                    self.emit_drop_if_live(id);
                    self.emit(MirStmt::StorageDead(id));
                }
            }
        }
    }

    pub(super) fn maybe_emit_slob(&mut self) {
        if let Some(limit) = self.slob_limit {
            self.emit(MirStmt::SlobStep { limit });
        }
    }

    pub(super) fn finish(mut self) -> MirFunction {
        if !self.terminated {
            self.emit_drops_down_to(0);
            self.terminate(MirTerminator::Return);
        }
        MirFunction {
            name: self.name,
            is_public: self.is_public,
            param_count: self.param_count,
            ret_ty: self.ret_ty,
            slob_limit: self.slob_limit,
            locals: self.locals,
            blocks: self.blocks,
            span: self.span,
        }
    }
}

pub(super) fn coerce_const_to_ty(op: MirOperand, ty: &HrType) -> MirOperand {
    match (op, ty) {
        (MirOperand::Const(MirConst::Int(v)), HrType::SizedInt(kind)) => {
            MirOperand::Const(MirConst::SizedInt {
                bits: kind.normalize_bits(v as u64),
                kind: *kind,
            })
        }
        (other, _) => other,
    }
}

fn eval_simple_const(expr: &Expr, ty: &HrType) -> Option<MirConst> {
    let raw = match expr {
        Expr::IntLit { value, .. } => MirConst::Int(*value),
        Expr::UnaryOp {
            op: UnaryOp::Neg,
            operand,
            ..
        } => match operand.as_ref() {
            Expr::IntLit { value, .. } => MirConst::Int(value.wrapping_neg()),
            _ => return None,
        },
        Expr::FloatLit { value, .. } => match value.parse::<f64>() {
            Ok(f) => MirConst::Float(f),
            Err(_e) => return None,
        },
        Expr::BoolLit { value, .. } => MirConst::Bool(*value),
        Expr::CharLit { value, .. } => MirConst::Char(*value),
        Expr::StringLit { value, .. } => MirConst::Str(value.clone()),
        _ => return None,
    };
    Some(match (raw, ty) {
        (MirConst::Int(v), HrType::SizedInt(kind)) => MirConst::SizedInt {
            bits: kind.normalize_bits(v as u64),
            kind: *kind,
        },
        (other, _) => other,
    })
}

fn lower_fn_decl(
    meta: &mut ModuleMeta,
    f: &FunctionDecl,
    override_name: Option<String>,
    self_ty: Option<HrType>,
) -> MirFunction {
    let name = match override_name {
        Some(n) => n,
        None => f.name.clone(),
    };
    let ret_ty = HrType::or_void(f.return_type.clone());
    let mut lowerer = FnLower::new(
        meta,
        FnLowerSpec {
            name,
            is_public: f.is_public,
            params: &f.params,
            ret_ty: ret_ty.clone(),
            slob_limit: f.slob_limit,
            self_ty,
            span: f.span,
        },
    );
    let (tail_op, tail_ty) = lowerer.lower_stmts(&f.body);
    let expected_ret = lowerer.ret_ty.clone();
    if !lowerer.terminated && expected_ret != HrType::Void && tail_ty != HrType::Void {
        let coerced = lowerer.coerce_operand_to_ty(tail_op, &tail_ty, &expected_ret);
        lowerer.emit(MirStmt::Assign {
            place: MirPlace::local(LocalId(0)),
            rvalue: MirRvalue::Use(coerced),
        });
    }
    lowerer.finish()
}

/// Lowers an HR-Lang AST [`Program`] into a [`MirProgram`].
pub fn lower_program(program: &Program, overflow_mode: MirOverflowMode) -> MirProgram {
    lower_program_checked(program, overflow_mode, &[]).0
}

/// Lowers an HR-Lang AST [`Program`] into a [`MirProgram`] and collects any MIR lowering errors.
pub(crate) fn lower_program_checked(
    program: &Program,
    overflow_mode: MirOverflowMode,
    extra_fn_rets: &[(String, HrType)],
) -> (MirProgram, Vec<MirError>) {
    let mut meta = ModuleMeta {
        structs: BTreeMap::new(),
        struct_drops: BTreeMap::new(),
        enums: BTreeMap::new(),
        fn_sigs: BTreeMap::new(),
        fn_param_names: BTreeMap::new(),
        fn_self_modes: BTreeMap::new(),
        fn_defaults: BTreeMap::new(),
        trait_method_decls: BTreeMap::new(),
        trait_impl_types: BTreeMap::new(),
        trait_method_targets: BTreeMap::new(),
        synthesized_dispatchers: BTreeMap::new(),
        dispatcher_fns: Vec::new(),
        type_aliases: BTreeMap::new(),
        globals: BTreeMap::new(),
        lifted_closures: Vec::new(),
        next_closure_id: 0,
        errors: Vec::new(),
    };

    // Pass 1: type aliases, structs, enums, and trait (`aura`) method declarations.
    for item in &program.items {
        match item {
            Item::TypeAlias { name, target, .. } => {
                meta.type_aliases.insert(name.clone(), target.clone());
            }
            Item::Struct(s) => {
                let fields: Vec<(String, HrType)> = s
                    .fields
                    .iter()
                    .map(|f| (f.name.clone(), f.ty.clone()))
                    .collect();
                meta.structs.insert(s.name.clone(), fields);
            }
            Item::Enum(e) => {
                let variants: Vec<(String, Vec<HrType>)> = e
                    .variants
                    .iter()
                    .map(|v| (v.name.clone(), v.fields.clone()))
                    .collect();
                meta.enums.insert(e.name.clone(), variants);
            }
            Item::Trait(tr) => {
                for m in &tr.methods {
                    let self_mode = classify_self_param(&m.params);
                    meta.trait_method_decls.insert(
                        (tr.name.clone(), m.name.clone()),
                        TraitMethodMeta {
                            param_tys: m.params.iter().map(|p| p.ty.clone()).collect(),
                            param_names: m.params.iter().map(|p| p.name.clone()).collect(),
                            defaults: m
                                .params
                                .iter()
                                .map(|p| p.default_value.as_deref().cloned())
                                .collect(),
                            ret_ty: HrType::or_void(m.return_type.clone()),
                            self_mode,
                            span: m.span,
                        },
                    );
                }
            }
            _ => {}
        }
    }

    for (name, ret_ty) in extra_fn_rets {
        let resolved = meta.resolve_alias(ret_ty.clone());
        meta.fn_sigs.insert(name.clone(), (Vec::new(), resolved));
    }

    // Pass 2: free functions, `lock_in` impl methods, externs, and module constants.
    let mut externs = Vec::new();
    for item in &program.items {
        match item {
            Item::Function(f) => {
                let param_tys: Vec<HrType> = f
                    .params
                    .iter()
                    .map(|p| meta.resolve_alias(p.ty.clone()))
                    .collect();
                let ret_ty = meta.resolve_alias(HrType::or_void(f.return_type.clone()));
                meta.fn_sigs.insert(f.name.clone(), (param_tys, ret_ty));
                meta.fn_param_names.insert(
                    f.name.clone(),
                    f.params.iter().map(|p| p.name.clone()).collect(),
                );
                meta.fn_self_modes
                    .insert(f.name.clone(), SelfParamMode::NoSelf);
                if f.params.iter().any(|p| p.default_value.is_some()) {
                    meta.fn_defaults.insert(
                        f.name.clone(),
                        f.params
                            .iter()
                            .map(|p| p.default_value.as_deref().cloned())
                            .collect(),
                    );
                }
            }
            Item::Impl(imp) => {
                let resolved_target = meta.resolve_alias(imp.target_type.clone());
                let target_name = match extract_named_base(&resolved_target) {
                    Some(n) => n,
                    None => format!("{resolved_target}"),
                };
                if let Some(ref tr_name) = imp.trait_name {
                    let impls = meta.trait_impl_types.entry(tr_name.clone()).or_default();
                    if !impls.contains(&target_name) {
                        impls.push(target_name.clone());
                    }
                }
                for m in &imp.methods {
                    let mangled = format!("{target_name}_{}", m.name);
                    let self_mode = classify_self_param(&m.params);
                    let param_tys: Vec<HrType> = m
                        .params
                        .iter()
                        .map(|p| meta.resolve_alias(substitute_self_type(&p.ty, &resolved_target)))
                        .collect();
                    let ret_ty = meta.resolve_alias(substitute_self_type(
                        &HrType::or_void(m.return_type.clone()),
                        &resolved_target,
                    ));
                    meta.fn_sigs.insert(mangled.clone(), (param_tys, ret_ty));
                    meta.fn_param_names.insert(
                        mangled.clone(),
                        m.params.iter().map(|p| p.name.clone()).collect(),
                    );
                    meta.fn_self_modes.insert(mangled.clone(), self_mode);

                    let trait_decl_defaults = imp.trait_name.as_ref().and_then(|tr_name| {
                        meta.trait_method_decls
                            .get(&(tr_name.clone(), m.name.clone()))
                            .map(|d| d.defaults.clone())
                    });
                    let merged_defaults: Vec<Option<Expr>> = m
                        .params
                        .iter()
                        .enumerate()
                        .map(|(i, p)| match p.default_value.as_deref().cloned() {
                            Some(expr) => Some(expr),
                            None => trait_decl_defaults
                                .as_ref()
                                .and_then(|ds| ds.get(i))
                                .cloned()
                                .flatten(),
                        })
                        .collect();
                    if merged_defaults.iter().any(Option::is_some) {
                        meta.fn_defaults.insert(mangled.clone(), merged_defaults);
                    }

                    if let Some(ref tr_name) = imp.trait_name {
                        let list = meta
                            .trait_method_targets
                            .entry((tr_name.clone(), m.name.clone()))
                            .or_default();
                        if !list.iter().any(|t| t.concrete_type == target_name) {
                            list.push(TraitImplTarget {
                                concrete_type: target_name.clone(),
                                mangled_fn: mangled.clone(),
                            });
                        }
                    }
                    if imp.trait_name.as_deref() == Some(TRAIT_CRASHOUT)
                        && m.name == METHOD_ON_CRASHOUT
                    {
                        meta.struct_drops.insert(target_name.clone(), mangled);
                    }
                }
            }
            Item::ExternBlock(eb) => {
                for ext in &eb.declarations {
                    let ret_ty = meta.resolve_alias(HrType::or_void(ext.return_type.clone()));
                    let param_tys: Vec<HrType> = ext
                        .params
                        .iter()
                        .map(|p| meta.resolve_alias(p.ty.clone()))
                        .collect();
                    meta.fn_sigs
                        .insert(ext.name.clone(), (param_tys.clone(), ret_ty.clone()));
                    meta.fn_param_names.insert(
                        ext.name.clone(),
                        ext.params.iter().map(|p| p.name.clone()).collect(),
                    );
                    meta.fn_self_modes
                        .insert(ext.name.clone(), SelfParamMode::NoSelf);
                    externs.push(MirExtern {
                        name: ext.name.clone(),
                        params: param_tys,
                        ret_ty,
                    });
                }
            }
            Item::Stmt(Stmt::ConstDecl {
                name, ty, value, ..
            }) => {
                let resolved = meta.resolve_alias(ty.clone());
                if let Some(c) = eval_simple_const(value, &resolved) {
                    meta.globals.insert(name.clone(), (resolved, c));
                }
            }
            _ => {}
        }
    }

    // Sort concrete implementers deterministically so runtime type tags match everywhere.
    for impls in meta.trait_impl_types.values_mut() {
        impls.sort();
    }
    for targets in meta.trait_method_targets.values_mut() {
        targets.sort_by(|a, b| a.concrete_type.cmp(&b.concrete_type));
    }

    let mut functions = Vec::new();
    let mut top_level_stmts = Vec::new();
    let mut emitted_names: BTreeSet<String> = BTreeSet::new();

    for item in &program.items {
        match item {
            Item::Function(f) if f.type_params.is_empty() => {
                if emitted_names.insert(f.name.clone()) {
                    functions.push(lower_fn_decl(&mut meta, f, None, None));
                }
            }
            Item::Impl(imp) if imp.type_params.is_empty() => {
                let resolved_target = meta.resolve_alias(imp.target_type.clone());
                let target_name = match extract_named_base(&resolved_target) {
                    Some(n) => n,
                    None => format!("{resolved_target}"),
                };
                for m in &imp.methods {
                    if m.type_params.is_empty() {
                        let mangled = format!("{target_name}_{}", m.name);
                        if emitted_names.insert(mangled.clone()) {
                            functions.push(lower_fn_decl(
                                &mut meta,
                                m,
                                Some(mangled),
                                Some(resolved_target.clone()),
                            ));
                        }
                    }
                }
            }
            Item::Stmt(stmt) => top_level_stmts.push(stmt.clone()),
            _ => {}
        }
    }

    let has_exec_top_stmts = top_level_stmts
        .iter()
        .any(|s| !matches!(s, Stmt::ConstDecl { .. }));
    if has_exec_top_stmts && emitted_names.insert("__hr_main".to_string()) {
        let mut main_lower = FnLower::new(
            &mut meta,
            FnLowerSpec {
                name: "__hr_main".to_string(),
                is_public: true,
                params: &[],
                ret_ty: HrType::Int,
                slob_limit: None,
                self_ty: None,
                span: Span::new(1, 1, 0, 0),
            },
        );
        let (tail_op, tail_ty) = main_lower.lower_stmts(&top_level_stmts);
        if !main_lower.terminated && tail_ty != HrType::Void {
            main_lower.emit(MirStmt::Assign {
                place: MirPlace::local(LocalId(0)),
                rvalue: MirRvalue::Use(tail_op),
            });
        }
        functions.push(main_lower.finish());
    }

    functions.extend(meta.lifted_closures);
    functions.extend(meta.dispatcher_fns);
    let errors = meta.errors;

    let structs = meta
        .structs
        .into_iter()
        .map(|(name, fields)| {
            let drop_fn = meta.struct_drops.get(&name).cloned();
            MirStruct {
                name,
                fields,
                drop_fn,
            }
        })
        .collect();
    let enums = meta
        .enums
        .into_iter()
        .map(|(name, variants)| MirEnum { name, variants })
        .collect();
    let globals = meta
        .globals
        .into_iter()
        .map(|(name, (ty, init))| MirGlobal { name, ty, init })
        .collect();

    (
        MirProgram {
            overflow_mode,
            structs,
            enums,
            globals,
            externs,
            functions,
        },
        errors,
    )
}
