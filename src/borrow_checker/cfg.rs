use alloc::{rc::Rc, string::String, vec::Vec};

use crate::{
    ast::{types::HrType, FunctionDecl, Stmt},
    rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet},
    span::Span,
};

/// Unique identifier for a instruction / statement point in the CFG.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PointId(pub usize);

/// Unique identifier for a basic block in the CFG.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BasicBlockId(pub usize);

/// Directed control flow edge kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    /// Normal fallthrough to next sequential block.
    Fallthrough,
    /// Conditional or unconditional branch.
    Branch,
    /// Back-edge to a loop header.
    LoopHead,
    /// Edge leading to function return / exit.
    Return,
}

pub(crate) use super::place::{BodyRef, CfgFnParts};
pub use super::place::{Place, Projection};

/// Abstract instruction in a CFG basic block for borrow and liveness analysis.
#[derive(Debug, Clone)]
pub struct Instruction {
    pub point: PointId,
    pub kind: InstructionKind,
    pub span: Span,
}

/// Category of CFG instruction for ownership and borrow analysis.
#[derive(Debug, Clone)]
pub enum InstructionKind {
    /// Variable declaration: `type [jk] name ~> expr`
    VarDecl { var: String, is_mutable: bool },
    /// Variable or field assignment / initialization: `name ~> expr`
    Assign { target: Place, is_decl: bool },
    /// In-place collection mutation (`yeet` / `withdraw`) that does not overwrite or initialize root
    MutateInPlace { target: Place },
    /// Read/use of a variable or place
    Use(Place),
    /// Move of a non-Copy variable
    Move(String),
    /// Borrow of a variable or field place (`&var` or `&jk var`)
    Borrow {
        loan_id: usize,
        target: Place,
        is_mutable: bool,
    },
    /// Variable going out of scope / storage dead
    StorageDead(String),
    /// No-operation / marker
    Nop,
    /// Function return
    Return(Option<String>),
    /// Return of a borrowed reference
    ReturnBorrow { target: Place },
}

impl InstructionKind {
    /// If this instruction defines/kills a variable in liveness analysis, returns its root name.
    pub fn def_var(&self) -> Option<&str> {
        match self {
            InstructionKind::VarDecl { var, .. } => Some(var),
            InstructionKind::Assign { target, .. } if target.is_root() => Some(target.root_name()),
            _ => None,
        }
    }

    /// If this instruction uses or references a variable root in liveness analysis, returns its root name.
    pub fn used_root_var(&self) -> Option<&str> {
        match self {
            InstructionKind::Use(place) | InstructionKind::MutateInPlace { target: place } => {
                Some(place.root_name())
            }
            InstructionKind::Move(var) => Some(var),
            InstructionKind::Borrow { target, .. } => Some(target.root_name()),
            InstructionKind::Assign { target, .. } if !target.is_root() => Some(target.root_name()),
            InstructionKind::Return(Some(var)) => Some(var),
            InstructionKind::ReturnBorrow { target } => Some(target.root_name()),
            _ => None,
        }
    }
}

/// Basic block containing a sequence of instructions without internal branches.
#[derive(Debug, Clone)]
pub struct BasicBlock {
    pub id: BasicBlockId,
    pub instructions: Vec<Instruction>,
    pub predecessors: Vec<(BasicBlockId, EdgeKind)>,
    pub successors: Vec<(BasicBlockId, EdgeKind)>,
}

impl BasicBlock {
    pub fn new(id: BasicBlockId) -> Self {
        Self {
            id,
            instructions: Vec::new(),
            predecessors: Vec::new(),
            successors: Vec::new(),
        }
    }
}

/// Shared program-wide definitions passed by `Rc` across all CFG builds in a `check_program` run.
pub type SharedBorrowCtx = crate::consent::ProgramDeclTables;

/// Strongly-typed reference source flowing into a mutable sink.
#[derive(Debug, Clone)]
pub(super) enum SinkSource {
    /// Direct reference-holding variable (e.g. `r` in `*slot ~> r`).
    Var(String),
    /// Pointee of a higher-depth reference (e.g. `p2.*` in `swap(p1, p2)`).
    Pointee(Place),
}

/// Records a mutation writing reference-carrying expressions into a `&jk` target or container.
#[derive(Debug, Clone)]
pub(super) struct MutSinkWrite {
    pub(super) point: PointId,
    pub(super) sink_place: Place,
    pub(super) loan_ids: Vec<usize>,
    pub(super) sources: Vec<SinkSource>,
}

/// Control Flow Graph representing a function body.
#[derive(Debug, Clone)]
pub struct ControlFlowGraph {
    pub blocks: Vec<BasicBlock>,
    pub entry: BasicBlockId,
    pub exit: BasicBlockId,
    pub total_points: usize,
    pub var_types: HashMap<String, HrType>,
    pub return_type: Option<HrType>,
    pub shared_ctx: Rc<SharedBorrowCtx>,
    pub(super) loan_assigned_vars: HashMap<usize, String>,
    pub(super) loan_assigned_places: HashMap<usize, Place>,
    pub(super) loan_origin_decl_points: HashMap<usize, PointId>,
    pub(super) storage_dead_decl_points: HashMap<PointId, PointId>,
    pub(super) loan_expr_end_points: HashMap<usize, PointId>,
    /// Loans created for call arguments whose explicit `@tenure` does not flow to the return value.
    pub(super) non_returning_call_loans: HashSet<usize>,
    pub(super) call_ref_aliases: HashMap<String, Vec<String>>,
    pub(super) mut_sink_writes: Vec<MutSinkWrite>,
    pub(super) current_assign_place: Option<Place>,
    pub(super) lexical_scopes: Vec<Vec<ScopedLocal>>,
    pub(super) closure_return_targets: Vec<(String, BasicBlockId, usize)>,
    pub(super) side_quest_scope_depths: Vec<usize>,
    pub(super) closure_captured_locals: HashMap<String, Vec<String>>,
    pub(super) single_use_closure_decls: HashSet<PointId>,
    pub(super) ever_single_use_closures: HashSet<String>,
    pub(super) last_closure_was_single_use: bool,
    pub(super) illegal_move_errors: Vec<(String, Span)>,
    pub(super) side_quest_ref_captures: Vec<(String, Span)>,
    pub(super) module_scope: Option<String>,
    pub(super) generic_type_params: HashSet<String>,
    pub(super) ref_out_params: Vec<(String, Span)>,
    pub(super) next_point_id: usize,
    pub(super) next_loan_id: usize,
    pub(super) next_shadow_id: usize,
    pub(super) has_linear_vars: bool,
    pub(super) has_return_borrow: bool,
}

#[derive(Debug, Clone)]
pub(super) struct ScopedLocal {
    pub(super) name: String,
    pub(super) cfg_name: String,
    pub(super) decl_point: PointId,
    pub(super) shadowed_ty: Option<HrType>,
    pub(super) span: Span,
}

#[derive(Clone, Copy)]
pub(super) struct LoopScope {
    pub(super) head_block: BasicBlockId,
    pub(super) exit_block: BasicBlockId,
    pub(super) scope_depth: usize,
}

impl ControlFlowGraph {
    /// Builds a Control Flow Graph from an AST function declaration.
    pub fn build(func: &FunctionDecl) -> Self {
        Self::build_with_shared_ctx(func, Rc::new(SharedBorrowCtx::default()))
    }

    /// Builds a Control Flow Graph from an AST function declaration with known `PlotArmor` types.
    pub fn build_with_plot_armor(func: &FunctionDecl, plot_armor_types: &HashSet<String>) -> Self {
        Self::build_with_context(func, plot_armor_types, &HashMap::default())
    }

    /// Builds a Control Flow Graph with `PlotArmor` types and struct field definitions.
    pub fn build_with_context(
        func: &FunctionDecl,
        plot_armor_types: &HashSet<String>,
        struct_defs: &HashMap<String, Vec<(String, HrType)>>,
    ) -> Self {
        Self::build_with_shared_ctx(
            func,
            Rc::new(SharedBorrowCtx {
                plot_armor_types: plot_armor_types.clone(),
                struct_defs: struct_defs.clone(),
                ..SharedBorrowCtx::default()
            }),
        )
    }

    /// Builds a Control Flow Graph sharing an `Rc<SharedBorrowCtx>` in `O(1)` without cloning tables.
    pub fn build_with_shared_ctx(func: &FunctionDecl, shared_ctx: Rc<SharedBorrowCtx>) -> Self {
        Self::build_with_shared_ctx_in_module(func, shared_ctx, &[], None)
    }

    pub(super) fn build_with_shared_ctx_in_module(
        func: &FunctionDecl,
        shared_ctx: Rc<SharedBorrowCtx>,
        enclosing_type_params: &[String],
        module_scope: Option<String>,
    ) -> Self {
        Self::build_from_parts_in_module(
            CfgFnParts {
                params: &func.params,
                return_type: func.return_type.as_ref(),
                fn_type_params: &func.type_params,
                body: BodyRef::Slice(&func.body),
            },
            shared_ctx,
            enclosing_type_params,
            module_scope,
        )
    }

    pub(super) fn build_from_parts_in_module(
        parts: CfgFnParts<'_>,
        shared_ctx: Rc<SharedBorrowCtx>,
        enclosing_type_params: &[String],
        module_scope: Option<String>,
    ) -> Self {
        let CfgFnParts {
            params,
            return_type,
            fn_type_params,
            body,
        } = parts;
        let generic_type_params: HashSet<String> = enclosing_type_params
            .iter()
            .chain(fn_type_params.iter())
            .cloned()
            .collect();
        let resolved_ret = return_type.map(|rt| {
            crate::consent::type_resolution::resolve_type_scoped(
                rt,
                &shared_ctx.type_aliases,
                module_scope.as_deref(),
            )
        });
        let body_len = body.len();
        let mut cfg = Self {
            blocks: Vec::with_capacity(body_len + 2),
            entry: BasicBlockId(0),
            exit: BasicBlockId(1),
            total_points: 0,
            var_types: HashMap::with_capacity_and_hasher(
                params.len() + body_len,
                Default::default(),
            ),
            return_type: resolved_ret,
            shared_ctx,
            loan_assigned_vars: HashMap::default(),
            loan_assigned_places: HashMap::default(),
            loan_origin_decl_points: HashMap::default(),
            storage_dead_decl_points: HashMap::default(),
            loan_expr_end_points: HashMap::default(),
            non_returning_call_loans: HashSet::default(),
            call_ref_aliases: HashMap::default(),
            mut_sink_writes: Vec::new(),
            current_assign_place: None,
            lexical_scopes: alloc::vec![Vec::new()],
            closure_return_targets: Vec::new(),
            side_quest_scope_depths: Vec::new(),
            closure_captured_locals: HashMap::default(),
            single_use_closure_decls: HashSet::default(),
            ever_single_use_closures: HashSet::default(),
            last_closure_was_single_use: false,
            illegal_move_errors: Vec::new(),
            side_quest_ref_captures: Vec::new(),
            module_scope,
            generic_type_params,
            ref_out_params: Vec::new(),
            next_point_id: 0,
            next_loan_id: 1,
            next_shadow_id: 1,
            has_linear_vars: false,
            has_return_borrow: false,
        };

        // Create entry and exit blocks (pre-sizing entry instructions to avoid early reallocs)
        let mut entry_bb = BasicBlock::new(BasicBlockId(0));
        entry_bb
            .instructions
            .reserve(params.len() * 2 + body_len * 2);
        cfg.blocks.push(entry_bb); // Entry (0)
        cfg.blocks.push(BasicBlock::new(BasicBlockId(1))); // Exit (1)

        // Register parameters and their resolved types
        for param in params {
            let resolved_pty = cfg.resolve_type(&param.ty);
            let cfg_name = cfg.alloc_cfg_var_name(&param.name, &resolved_pty);
            let shadowed = cfg.record_var_type(param.name.clone(), resolved_pty.clone());
            let decl_pt = cfg.emit_instruction(
                BasicBlockId(0),
                InstructionKind::VarDecl {
                    var: cfg_name.clone(),
                    is_mutable: param.is_mutable,
                },
                param.span,
            );
            cfg.emit_instruction(
                BasicBlockId(0),
                InstructionKind::Assign {
                    target: Place::from_var(cfg_name.clone()),
                    is_decl: true,
                },
                param.span,
            );
            cfg.record_scoped_local(param.name.clone(), cfg_name, decl_pt, shadowed, param.span);
            let is_out_ref = cfg.type_contains_ref_mut_out_slot(&resolved_pty, false)
                || (param.name == crate::middle::PARAM_SELF
                    && param.is_mutable
                    && cfg.type_can_hold_borrows(&resolved_pty));
            if is_out_ref {
                cfg.ref_out_params.push((param.name.clone(), param.span));
            }
        }

        let mut current_block = BasicBlockId(0);
        let mut loop_stack: Vec<LoopScope> = Vec::new();

        match body {
            BodyRef::Slice(stmts) => {
                for stmt in stmts {
                    current_block = cfg.build_stmt(stmt, current_block, &mut loop_stack);
                }
            }
            BodyRef::Refs(stmt_refs) => {
                for &stmt in stmt_refs {
                    current_block = cfg.build_stmt(stmt, current_block, &mut loop_stack);
                }
            }
        }

        // Connect final block to exit if not already terminated
        if current_block != cfg.exit && !cfg.block_is_terminated(current_block) {
            if !cfg.ref_out_params.is_empty() {
                cfg.emit_unwind_scopes_from(current_block, 0);
            }
            let exit_id = cfg.exit;
            cfg.add_edge(current_block, exit_id, EdgeKind::Fallthrough);
        }
        if !cfg.ref_out_params.is_empty() {
            let exit_id = cfg.exit;
            let out_params = cfg.ref_out_params.clone();
            for (pname, pspan) in out_params {
                cfg.emit_instruction(exit_id, InstructionKind::Use(Place::from_var(pname)), pspan);
            }
        }

        cfg.total_points = cfg.next_point_id;
        cfg
    }

    /// Allocates a new basic block and adds it to the CFG.
    pub fn new_block(&mut self) -> BasicBlockId {
        let id = BasicBlockId(self.blocks.len());
        self.blocks.push(BasicBlock::new(id));
        id
    }

    /// Adds a directed edge between two basic blocks.
    pub fn add_edge(&mut self, from: BasicBlockId, to: BasicBlockId, kind: EdgeKind) {
        if !self.blocks[from.0]
            .successors
            .iter()
            .any(|(b, k)| *b == to && *k == kind)
        {
            self.blocks[from.0].successors.push((to, kind));
        }
        if !self.blocks[to.0]
            .predecessors
            .iter()
            .any(|(b, k)| *b == from && *k == kind)
        {
            self.blocks[to.0].predecessors.push((from, kind));
        }
    }

    #[inline]
    pub(super) fn resolve_type(&self, ty: &HrType) -> HrType {
        crate::consent::type_resolution::resolve_type_scoped(
            ty,
            &self.shared_ctx.type_aliases,
            self.module_scope.as_deref(),
        )
    }

    /// Records a variable's type, updates O(1) fast-path flags, and returns any shadowed outer type.
    #[inline]
    pub(super) fn record_var_type(&mut self, name: String, ty: HrType) -> Option<HrType> {
        let resolved = self.resolve_type(&ty);
        if let HrType::Named(ref tname) = resolved {
            if Self::is_linear_type_name(tname) {
                self.has_linear_vars = true;
            }
        }
        self.var_types.insert(name, resolved)
    }

    #[inline]
    pub(super) fn push_lexical_scope(&mut self) {
        self.lexical_scopes.push(Vec::new());
    }

    #[inline]
    pub(super) fn alloc_cfg_var_name(&mut self, src_name: &str, ty: &HrType) -> String {
        let is_shadowing = self
            .lexical_scopes
            .iter()
            .any(|sc| sc.iter().any(|l| l.name == src_name));
        if is_shadowing {
            let id = self.next_shadow_id;
            self.next_shadow_id += 1;
            let cfg_name = alloc::format!("{src_name}#{id}");
            self.record_var_type(cfg_name.clone(), ty.clone());
            cfg_name
        } else {
            alloc::string::String::from(src_name)
        }
    }

    #[inline]
    pub(super) fn resolve_cfg_var(&self, src_name: &str) -> String {
        if self.next_shadow_id == 1 {
            return alloc::string::String::from(src_name);
        }
        for scope in self.lexical_scopes.iter().rev() {
            for local in scope.iter().rev() {
                if local.name == src_name {
                    return local.cfg_name.clone();
                }
            }
        }
        alloc::string::String::from(src_name)
    }

    #[inline]
    pub(super) fn record_scoped_local(
        &mut self,
        name: String,
        cfg_name: String,
        decl_point: PointId,
        shadowed_ty: Option<HrType>,
        span: Span,
    ) {
        if let Some(top) = self.lexical_scopes.last_mut() {
            top.push(ScopedLocal {
                name,
                cfg_name,
                decl_point,
                shadowed_ty,
                span,
            });
        }
    }

    #[inline]
    pub(super) fn lookup_scoped_decl_point(&self, name: &str) -> Option<PointId> {
        for scope in self.lexical_scopes.iter().rev() {
            for local in scope.iter().rev() {
                if local.name == name || local.cfg_name == name {
                    return Some(local.decl_point);
                }
            }
        }
        None
    }

    pub(super) fn record_loan_metadata(
        &mut self,
        loan_id: usize,
        target: &Place,
        assigned_var: Option<&str>,
    ) {
        if let Some(av) = assigned_var {
            if av != "<call>" {
                self.loan_assigned_vars.insert(loan_id, av.to_string());
                if let Some(ref place) = self.current_assign_place {
                    if place.root_name() == av && !place.projections.contains(&Projection::Deref) {
                        self.loan_assigned_places.insert(loan_id, place.clone());
                    }
                }
            }
        }
        if !target.root.is_empty() && !target.projections.contains(&Projection::Deref) {
            if let Some(decl_pt) = self.lookup_scoped_decl_point(target.root_name()) {
                self.loan_origin_decl_points.insert(loan_id, decl_pt);
            }
        }
    }

    fn emit_storage_dead_for_local(&mut self, block: BasicBlockId, local: &ScopedLocal) {
        let pt = self.emit_instruction(
            block,
            InstructionKind::StorageDead(local.cfg_name.clone()),
            local.span,
        );
        self.storage_dead_decl_points.insert(pt, local.decl_point);
    }

    pub(super) fn pop_lexical_scope(&mut self, end_block: BasicBlockId) {
        let Some(locals) = self.lexical_scopes.pop() else {
            return;
        };
        let emit_dead = !self.block_is_terminated(end_block);
        for local in locals.into_iter().rev() {
            if emit_dead {
                self.emit_storage_dead_for_local(end_block, &local);
            }
            if let Some(prev_ty) = local.shadowed_ty {
                self.var_types.insert(local.name, prev_ty);
            }
        }
    }

    pub(super) fn emit_unwind_scopes_from(&mut self, block: BasicBlockId, from_depth: usize) {
        if from_depth >= self.lexical_scopes.len() {
            return;
        }
        let mut to_kill: Vec<ScopedLocal> = Vec::new();
        for scope in self.lexical_scopes[from_depth..].iter().rev() {
            for local in scope.iter().rev() {
                to_kill.push(local.clone());
            }
        }
        for local in &to_kill {
            self.emit_storage_dead_for_local(block, local);
        }
    }

    pub(super) fn build_scoped_stmts(
        &mut self,
        stmts: &[Stmt],
        start_block: BasicBlockId,
        loop_stack: &mut Vec<LoopScope>,
    ) -> BasicBlockId {
        self.push_lexical_scope();
        let mut end = start_block;
        for s in stmts {
            end = self.build_stmt(s, end, loop_stack);
        }
        self.pop_lexical_scope(end);
        end
    }

    /// Emits an instruction into a basic block, returning its PointId.
    #[inline]
    pub fn emit_instruction(
        &mut self,
        block: BasicBlockId,
        kind: InstructionKind,
        span: Span,
    ) -> PointId {
        if matches!(kind, InstructionKind::ReturnBorrow { .. }) {
            self.has_return_borrow = true;
        }
        let point = PointId(self.next_point_id);
        self.next_point_id += 1;
        self.blocks[block.0]
            .instructions
            .push(Instruction { point, kind, span });
        point
    }

    /// Checks if a block already ends with a terminator (Return, Break, Continue).
    pub fn block_is_terminated(&self, block: BasicBlockId) -> bool {
        if let Some(last) = self.blocks[block.0].instructions.last() {
            matches!(last.kind, InstructionKind::Return(_))
        } else {
            false
        }
    }

    pub(super) fn build_stmt(
        &mut self,
        stmt: &Stmt,
        mut current_block: BasicBlockId,
        loop_stack: &mut Vec<LoopScope>,
    ) -> BasicBlockId {
        match stmt {
            Stmt::VarDecl {
                name,
                ty,
                value,
                is_mutable,
                span,
            } => {
                let resolved_ty = ty
                    .as_ref()
                    .map(|t| self.resolve_type(t))
                    .unwrap_or_else(|| self.resolve_type(&self.infer_expr_type_basic(value)));
                let cfg_name = self.alloc_cfg_var_name(name, &resolved_ty);
                let pre_inserted = !self.var_types.contains_key(name);
                if pre_inserted {
                    self.record_var_type(name.clone(), resolved_ty.clone());
                }
                let rhs_was_once_var = self.is_once_closure_ident(value);
                self.last_closure_was_single_use = false;
                let prev_place = self.current_assign_place.take();
                current_block = self.build_expr(value, current_block, Some(cfg_name.as_str()));
                self.current_assign_place = prev_place;
                let is_once_rhs = rhs_was_once_var
                    || (crate::consent::expr_can_yield_once_closure(value)
                        && self.last_closure_was_single_use);
                if (self.type_can_hold_borrows(&resolved_ty)
                    || matches!(
                        value,
                        crate::ast::Expr::Closure { .. } | crate::ast::Expr::Lambda { .. }
                    ))
                    && !matches!(value, crate::ast::Expr::Ident { .. })
                {
                    self.record_expr_ref_aliases(&cfg_name, value);
                }
                self.record_closure_local_captures_for_var(&cfg_name, value);
                let shadowed = if pre_inserted {
                    None
                } else {
                    self.record_var_type(name.clone(), resolved_ty)
                };
                let decl_pt = self.emit_instruction(
                    current_block,
                    InstructionKind::VarDecl {
                        var: cfg_name.clone(),
                        is_mutable: *is_mutable,
                    },
                    *span,
                );
                self.emit_instruction(
                    current_block,
                    InstructionKind::Assign {
                        target: Place::from_var(cfg_name.clone()),
                        is_decl: true,
                    },
                    *span,
                );
                self.record_scoped_local(name.clone(), cfg_name, decl_pt, shadowed, *span);
                if is_once_rhs {
                    self.mark_active_once_closure_var(name);
                }
                current_block
            }
            Stmt::Assignment {
                target,
                value,
                span,
            } => {
                let target_place = self.extract_place(target);
                let has_deref = target_place
                    .as_ref()
                    .is_some_and(|p| p.projections.contains(&Projection::Deref));
                let is_weak_idx = crate::consent::is_weak_index_target(target);
                let target_root = target_place.as_ref().map(|p| p.root.clone());
                if target_place.is_none() {
                    current_block = self.build_expr(target, current_block, None);
                } else {
                    current_block = self.emit_place_subexprs(target, current_block);
                }
                let loan_start = self.next_loan_id;
                let prev_place = self.current_assign_place.take();
                if let Some(ref tp) = target_place {
                    if !has_deref {
                        self.current_assign_place = Some(tp.clone());
                    }
                }
                let is_root_assign = !has_deref
                    && target_place
                        .as_ref()
                        .is_some_and(super::place::Place::is_root);
                let rhs_was_once_var = self.is_once_closure_ident(value);
                self.last_closure_was_single_use = false;
                let val_assigned = if has_deref {
                    None
                } else {
                    target_root.as_deref()
                };
                current_block = if is_root_assign {
                    self.build_expr(value, current_block, val_assigned)
                } else {
                    self.build_escaped_value_expr(
                        value,
                        current_block,
                        val_assigned,
                        "<projected>",
                        *span,
                    )
                };
                if is_root_assign
                    && (rhs_was_once_var
                        || (crate::consent::expr_can_yield_once_closure(value)
                            && self.last_closure_was_single_use))
                {
                    if let Some(ref rname) = target_root {
                        self.mark_active_once_closure_var(rname);
                    }
                }
                self.current_assign_place = prev_place;
                let loan_end = self.next_loan_id;

                if let Some(tp) = target_place {
                    let is_map_entry = tp.projections.contains(&Projection::MapEntry);
                    let pt = if !has_deref && (is_weak_idx || is_map_entry) {
                        self.emit_instruction(
                            current_block,
                            InstructionKind::MutateInPlace { target: tp.clone() },
                            *span,
                        )
                    } else {
                        self.emit_instruction(
                            current_block,
                            InstructionKind::Assign {
                                target: tp.clone(),
                                is_decl: false,
                            },
                            *span,
                        )
                    };
                    if has_deref {
                        self.record_value_into_sinks(
                            pt,
                            core::slice::from_ref(&tp),
                            value,
                            loan_start..loan_end,
                        );
                    } else {
                        if is_weak_idx {
                            let vty = self.infer_expr_type_basic(value);
                            self.upgrade_empty_container_var(&tp.root, &vty, false);
                        }
                        let holds_borrows = self
                            .var_types
                            .get(&tp.root)
                            .is_some_and(|t| self.type_can_hold_borrows(t))
                            || matches!(
                                value,
                                crate::ast::Expr::Closure { .. } | crate::ast::Expr::Lambda { .. }
                            );
                        if holds_borrows {
                            if !matches!(value, crate::ast::Expr::Ident { .. }) {
                                self.record_expr_ref_aliases(&tp.root, value);
                            }
                            self.record_value_into_sinks(
                                pt,
                                core::slice::from_ref(&tp),
                                value,
                                loan_start..loan_end,
                            );
                        }
                        self.record_closure_local_captures_for_var(&tp.root, value);
                    }
                } else if let crate::ast::Expr::Deref {
                    value: ptr_expr, ..
                } = target.as_ref()
                {
                    let sinks = self.extract_mut_arg_places(ptr_expr);
                    if !sinks.is_empty() {
                        let pt = self.emit_instruction(current_block, InstructionKind::Nop, *span);
                        self.record_value_into_sinks(pt, &sinks, value, loan_start..loan_end);
                    }
                }
                current_block
            }
            Stmt::ExprStmt { expr, span }
            | Stmt::Print { expr, span }
            | Stmt::PrintErr { expr, span } => {
                current_block = self.build_expr(expr, current_block, None);
                if self.next_loan_id > 1 && !self.block_is_terminated(current_block) {
                    self.emit_instruction(
                        current_block,
                        InstructionKind::StorageDead(alloc::string::String::new()),
                        *span,
                    );
                }
                current_block
            }
            Stmt::ReadIn { target, span } => {
                let cfg_target = self.resolve_cfg_var(target);
                self.emit_instruction(
                    current_block,
                    InstructionKind::Assign {
                        target: Place::from_var(cfg_target),
                        is_decl: false,
                    },
                    *span,
                );
                current_block
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                span: _,
            } => {
                current_block = self.build_expr(condition, current_block, None);

                let join_block = self.new_block();
                let then_block = self.new_block();
                self.add_edge(current_block, then_block, EdgeKind::Branch);

                let current_then = self.build_scoped_stmts(then_body, then_block, loop_stack);
                if !self.block_is_terminated(current_then) {
                    self.add_edge(current_then, join_block, EdgeKind::Fallthrough);
                }

                let mut prev_branch_block = current_block;

                // Handle else-if clauses
                for (else_if_cond, else_if_body) in else_if_clauses {
                    let elif_cond_block = self.new_block();
                    self.add_edge(prev_branch_block, elif_cond_block, EdgeKind::Branch);

                    let elif_cond_end = self.build_expr(else_if_cond, elif_cond_block, None);
                    let elif_body_block = self.new_block();
                    self.add_edge(elif_cond_end, elif_body_block, EdgeKind::Branch);

                    let elif_end =
                        self.build_scoped_stmts(else_if_body, elif_body_block, loop_stack);
                    if !self.block_is_terminated(elif_end) {
                        self.add_edge(elif_end, join_block, EdgeKind::Fallthrough);
                    }
                    prev_branch_block = elif_cond_end;
                }

                // Handle else body
                if let Some(else_stmts) = else_body {
                    let else_block = self.new_block();
                    self.add_edge(prev_branch_block, else_block, EdgeKind::Branch);

                    let else_end = self.build_scoped_stmts(else_stmts, else_block, loop_stack);
                    if !self.block_is_terminated(else_end) {
                        self.add_edge(else_end, join_block, EdgeKind::Fallthrough);
                    }
                } else {
                    self.add_edge(prev_branch_block, join_block, EdgeKind::Branch);
                }

                join_block
            }
            Stmt::While {
                condition,
                body,
                span: _,
            } => {
                let head_block = self.new_block();
                let body_block = self.new_block();
                let exit_block = self.new_block();

                self.add_edge(current_block, head_block, EdgeKind::Fallthrough);
                let head_end = self.build_expr(condition, head_block, None);

                self.add_edge(head_end, body_block, EdgeKind::Branch);
                self.add_edge(head_end, exit_block, EdgeKind::Branch);

                let scope_depth = self.lexical_scopes.len();
                loop_stack.push(LoopScope {
                    head_block,
                    exit_block,
                    scope_depth,
                });

                let body_end = self.build_scoped_stmts(body, body_block, loop_stack);
                if !self.block_is_terminated(body_end) {
                    self.add_edge(body_end, head_block, EdgeKind::LoopHead);
                }

                loop_stack.pop();
                exit_block
            }
            Stmt::For {
                variable,
                iterable,
                body,
                span,
            } => {
                current_block = self.build_expr(iterable, current_block, None);

                let head_block = self.new_block();
                let body_block = self.new_block();
                let exit_block = self.new_block();

                self.add_edge(current_block, head_block, EdgeKind::Fallthrough);

                let scope_depth = self.lexical_scopes.len();
                self.push_lexical_scope();
                let loop_var_ty = match self.infer_expr_type_basic(iterable) {
                    HrType::Array(inner) => *inner,
                    HrType::Str => HrType::Char,
                    _ => HrType::Int,
                };
                let cfg_loop_var = self.alloc_cfg_var_name(variable, &loop_var_ty);
                let shadowed = self.record_var_type(variable.clone(), loop_var_ty);
                let decl_pt = self.emit_instruction(
                    head_block,
                    InstructionKind::VarDecl {
                        var: cfg_loop_var.clone(),
                        is_mutable: false,
                    },
                    *span,
                );
                self.emit_instruction(
                    head_block,
                    InstructionKind::Assign {
                        target: Place::from_var(cfg_loop_var.clone()),
                        is_decl: true,
                    },
                    *span,
                );
                self.record_scoped_local(variable.clone(), cfg_loop_var, decl_pt, shadowed, *span);

                self.add_edge(head_block, body_block, EdgeKind::Branch);
                self.add_edge(head_block, exit_block, EdgeKind::Branch);

                loop_stack.push(LoopScope {
                    head_block,
                    exit_block,
                    scope_depth,
                });

                let mut body_end = body_block;
                for s in body {
                    body_end = self.build_stmt(s, body_end, loop_stack);
                }
                self.pop_lexical_scope(body_end);
                if !self.block_is_terminated(body_end) {
                    self.add_edge(body_end, head_block, EdgeKind::LoopHead);
                }

                loop_stack.pop();
                exit_block
            }
            Stmt::Loop { body, span: _ } => {
                let head_block = self.new_block();
                let exit_block = self.new_block();

                self.add_edge(current_block, head_block, EdgeKind::Fallthrough);

                let scope_depth = self.lexical_scopes.len();
                loop_stack.push(LoopScope {
                    head_block,
                    exit_block,
                    scope_depth,
                });

                let body_end = self.build_scoped_stmts(body, head_block, loop_stack);
                if !self.block_is_terminated(body_end) {
                    self.add_edge(body_end, head_block, EdgeKind::LoopHead);
                }

                loop_stack.pop();
                exit_block
            }
            Stmt::Break { value, span } => {
                if let Some(val) = value {
                    current_block = self.build_expr(val, current_block, None);
                }
                if let Some(&target) = loop_stack.last() {
                    self.emit_unwind_scopes_from(current_block, target.scope_depth);
                    self.add_edge(current_block, target.exit_block, EdgeKind::Branch);
                }
                // Dead unreachable block for subsequent stmts
                let dead_block = self.new_block();
                self.emit_instruction(current_block, InstructionKind::Nop, *span);
                dead_block
            }
            Stmt::Continue { span } => {
                if let Some(&target) = loop_stack.last() {
                    self.emit_unwind_scopes_from(current_block, target.scope_depth);
                    self.add_edge(current_block, target.head_block, EdgeKind::LoopHead);
                }
                let dead_block = self.new_block();
                self.emit_instruction(current_block, InstructionKind::Nop, *span);
                dead_block
            }
            Stmt::Return { value, span } => self.build_return_stmt(value, *span, current_block),
            Stmt::Block { stmts, .. } => self.build_scoped_stmts(stmts, current_block, loop_stack),
            Stmt::Match {
                scrutinee,
                arms,
                span,
            } => self.build_match_stmt(scrutinee, arms, *span, current_block, loop_stack),
            Stmt::ConstDecl {
                name,
                ty,
                value,
                span,
            } => self.build_const_decl_stmt(name, ty, value, *span, current_block),
            Stmt::Destructure {
                pattern,
                ty,
                value,
                is_mutable,
                span,
            } => {
                for s in
                    crate::middle::lower_destructure_stmt(pattern, ty, value, *is_mutable, *span)
                {
                    current_block = self.build_stmt(&s, current_block, loop_stack);
                }
                current_block
            }
            Stmt::Ghosted { .. } => current_block,
        }
    }
}
