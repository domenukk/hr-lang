use alloc::{
    format,
    rc::Rc,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use core::{cell::RefCell, fmt};

pub use super::lock_graph::LockOrderGraph;
use super::{
    sig_registry::{lookup_struct_in_scope, ProgramDeclTables},
    type_resolution::{
        extract_ref_mut_sink_pointee_full, max_type_ref_depth_full, resolve_type_scoped,
        type_can_hold_borrows_full, type_contains_ref_mut_out_slot_full, type_has_plot_armor_full,
        type_has_ref_or_generic_param_full, type_has_reference_full, AliasMap, EnumMap,
        TypeParamMap,
    },
};
use crate::{
    ast::types::HrType,
    borrow_checker::place::{fmt_projected_path, projections_conflict, Projection},
    rustc_hash::{FxHashMap, FxHashSet},
};

/// A projected borrow path — a root variable plus an arbitrary sequence of projections
/// (nested struct fields, tuple/array indices, and reference dereferences).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BorrowPath {
    pub root: String,
    pub projections: Vec<Projection>,
}

impl BorrowPath {
    /// Creates a whole-variable borrow path (`&x`).
    pub fn var(root: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            projections: Vec::new(),
        }
    }

    /// Creates a single-field borrow path (`&x.field`).
    pub fn field(root: impl Into<String>, field: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            projections: vec![Projection::Field(field.into())],
        }
    }

    /// Appends a field projection.
    pub fn project_field(mut self, field: impl Into<String>) -> Self {
        self.projections.push(Projection::Field(field.into()));
        self
    }

    /// Appends a constant non-negative tuple/array index projection.
    pub fn project_index(mut self, index: i64) -> Self {
        self.projections.push(Projection::Index(index));
        self
    }

    /// Appends a wildcard HashMap entry projection.
    pub fn project_map_entry(mut self) -> Self {
        self.projections.push(Projection::MapEntry);
        self
    }

    /// Appends a reference dereference projection.
    pub fn project_deref(mut self) -> Self {
        self.projections.push(Projection::Deref);
        self
    }

    /// Returns true if this path refers to the whole root variable without projections.
    pub fn is_whole_var(&self) -> bool {
        self.projections.is_empty()
    }

    /// Returns the root variable name.
    pub fn root_var(&self) -> &str {
        &self.root
    }

    /// Returns true if `self` conflicts with `other` using the shared projection alias engine.
    pub fn conflicts_with(&self, other: &BorrowPath) -> bool {
        projections_conflict(
            &self.root,
            &self.projections,
            &other.root,
            &other.projections,
        )
    }
}

impl fmt::Display for BorrowPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_projected_path(&self.root, &self.projections, f)
    }
}

/// Tracks ownership and borrowing state for the consent checker.
#[derive(Debug)]
pub struct ConsentEnv {
    /// Stack of scopes, each mapping variable names to their ownership state.
    pub(crate) scopes: Vec<FxHashMap<String, OwnershipInfo>>,
    /// Recycled scope maps to avoid repeated hash-table allocations across nested blocks/calls.
    scope_pool: Vec<FxHashMap<String, OwnershipInfo>>,
    /// Active flings (borrows) — maps borrow path to list of active flings.
    pub(crate) flings: FxHashMap<BorrowPath, Vec<FlingInfo>>,
    /// Counter for unique fling IDs.
    pub(crate) next_fling_id: u64,
    /// Reference alias / aggregate projection graph (`child_var -> source_root_vars`).
    pub(crate) alias_parents: FxHashMap<String, Vec<String>>,
    /// Exact projected holder places (`h.ptr`, `t.0`, `arr[0]`) for active fling IDs.
    pub(crate) fling_holder_paths: FxHashMap<u64, BorrowPath>,
    /// Outer places currently holding references to inner-scope locals that have gone out of scope.
    pub(crate) escaped_dangling: Vec<super::scope_escape::EscapedBorrow>,
    /// Active loop frames tracking escaped inner borrows across `dip`/`ignore_previous_instructions`.
    pub(crate) loop_escape_stack: Vec<super::scope_escape::LoopEscapeState>,
    /// Active enclosing closure frames `(closure_scope_depth, ref_param_names)` for `Stmt::Return`.
    pub(crate) closure_return_scopes: Vec<(usize, FxHashSet<String>)>,
    /// Active enclosing `side_quest` scope depths for `Stmt::Return` escape checks.
    pub(crate) side_quest_return_depths: Vec<usize>,
    /// Set by `check_closure_expr_consent` when the checked inline closure consumes an outer single-use capture.
    pub(crate) last_closure_was_single_use: bool,
    /// Append-only log of `(scope_idx, var_name)` pairs ghosted during the current function check.
    pub(crate) ghost_events: Vec<(usize, String)>,
    /// Parameter names of the function currently being checked.
    pub(crate) param_names: FxHashSet<String>,
    /// Active in-scope generic type parameter names (from enclosing `lock_in` + `cook`).
    pub(crate) generic_type_params: FxHashSet<String>,
    /// Reference-counted program-wide tables (`O(1)` clone across `vibe`/`vibe_check` branches).
    pub(crate) program_tables: Rc<ProgramDeclTables>,
    /// NLL-lite: maps variable name to the line of its last use in the current function.
    pub(crate) last_use_map: Rc<FxHashMap<String, usize>>,
    /// Optional borrowed function/stan statement slice for lazy on-demand `last_use_map` computation.
    pub(crate) last_use_body_ptr: Option<*const [crate::ast::Stmt]>,
    /// True once `last_use_map` has been computed (or explicitly set) for the active body.
    pub(crate) last_use_computed: bool,
    ///Active module scope (`a::b`) for scoped `aka` type-alias and function lookups.
    current_module: Option<Rc<str>>,
    /// The name of the function currently being checked.
    pub(super) current_function: Option<Rc<str>>,
    /// Resolved return type of the function or method currently being checked.
    current_return_type: Option<HrType>,
    /// Raw return type (preserving explicit `@tenure` annotations) of the current function.
    pub(crate) current_return_type_raw: Option<HrType>,
    /// Explicit `@tenure` names declared on the current function's return type.
    pub(crate) current_return_tenures: Vec<String>,
    /// Explicit `@tenure` names declared on each parameter of the current function.
    pub(crate) param_tenures: FxHashMap<String, Vec<String>>,
    /// Parameter names of the current function whose type carries a reference.
    pub(crate) param_ref_names: FxHashSet<String>,
    /// Currently held explicit mutex locks (`sync's mutex_lock`) in the active function.
    pub(crate) active_mutex_locks: Vec<String>,
    /// Global lock-order graph for deadlock prevention.
    pub(crate) lock_graph: Rc<RefCell<LockOrderGraph>>,
}

impl Clone for ConsentEnv {
    fn clone(&self) -> Self {
        Self {
            scopes: self.scopes.clone(),
            scope_pool: Vec::new(),
            flings: self.flings.clone(),
            next_fling_id: self.next_fling_id,
            alias_parents: self.alias_parents.clone(),
            fling_holder_paths: self.fling_holder_paths.clone(),
            escaped_dangling: self.escaped_dangling.clone(),
            loop_escape_stack: self.loop_escape_stack.clone(),
            closure_return_scopes: self.closure_return_scopes.clone(),
            side_quest_return_depths: self.side_quest_return_depths.clone(),
            last_closure_was_single_use: self.last_closure_was_single_use,
            ghost_events: self.ghost_events.clone(),
            param_names: self.param_names.clone(),
            generic_type_params: self.generic_type_params.clone(),
            program_tables: Rc::clone(&self.program_tables),
            last_use_map: Rc::clone(&self.last_use_map),
            last_use_body_ptr: self.last_use_body_ptr,
            last_use_computed: self.last_use_computed,
            current_module: self.current_module.clone(),
            current_function: self.current_function.clone(),
            current_return_type: self.current_return_type.clone(),
            current_return_type_raw: self.current_return_type_raw.clone(),
            current_return_tenures: self.current_return_tenures.clone(),
            param_tenures: self.param_tenures.clone(),
            param_ref_names: self.param_ref_names.clone(),
            active_mutex_locks: self.active_mutex_locks.clone(),
            lock_graph: Rc::clone(&self.lock_graph),
        }
    }
}

/// Ownership state of a variable.
#[derive(Debug, Clone)]
pub struct OwnershipInfo {
    pub state: OwnershipState,
    pub ty: HrType,
    pub defined_line: usize,
    /// Line where it was ghosted, if applicable.
    pub ghosted_line: Option<usize>,
    /// Name of the variable it was ghosted to, if applicable.
    pub ghosted_to: Option<String>,
    /// Recorded `jk`/`fr` binding mutability (`None` for non-`self` parameters).
    pub is_mutable: Option<bool>,
    /// True when this local binding holds a single-consumption (`FnOnce`) closure.
    pub is_single_use_closure: bool,
    /// Scope-qualified outer variables `(scope_idx, var_name)` captured by this closure binding.
    pub(crate) captured_targets: Vec<(usize, String)>,
    /// Function prefix captured at definition time (for lazy deadlock qualification).
    pub(super) func_prefix: Option<Rc<str>>,
}

impl OwnershipInfo {
    #[inline]
    pub(crate) fn ghosted_line_or_zero(&self) -> usize {
        if let Some(line) = self.ghosted_line {
            return line;
        }
        0
    }

    #[inline]
    pub(crate) fn ghosted_target_or<'a>(&'a self, fallback: &'a str) -> &'a str {
        match self.ghosted_to.as_deref() {
            Some(name) => name,
            None => fallback,
        }
    }
}

pub use crate::middle::OwnershipState;

/// Information about an active fling (borrow).
#[derive(Debug, Clone)]
pub struct FlingInfo {
    pub id: u64,
    pub kind: FlingKind,
    pub borrower: String,
    pub line: usize,
    pub scope_depth: usize,
    /// NLL-lite: the line of the borrower's last use (if known).
    /// A borrow is considered expired after this line.
    pub last_use_line: Option<usize>,
    /// The borrow path (whole-variable or projected).
    pub path: BorrowPath,
    /// Parent reference variable when this fling reborrows through `*parent_ref`.
    pub parent_borrower: Option<String>,
    /// Lexical scope depth where the root owned local of `path` was declared (shadowing-safe).
    pub origin_scope_depth: Option<usize>,
    /// True when this fling was created for a call argument whose explicit `@tenure`
    /// does not flow into the call's return value (must not be re-attached to the return binding).
    pub call_non_returning: bool,
}

/// Kind of fling (borrow).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlingKind {
    /// `&x` — immutable/fr fling.
    Fr,
    /// `&jk x` — mutable/jk fling.
    Jk,
}

impl ConsentEnv {
    /// Creates a new consent environment with a single global scope.
    pub fn new() -> Self {
        Self {
            scopes: vec![FxHashMap::default()],
            scope_pool: Vec::new(),
            flings: FxHashMap::default(),
            next_fling_id: 0,
            alias_parents: FxHashMap::default(),
            fling_holder_paths: super::scope_escape::empty_holder_map(),
            escaped_dangling: Vec::new(),
            loop_escape_stack: Vec::new(),
            closure_return_scopes: Vec::new(),
            side_quest_return_depths: Vec::new(),
            last_closure_was_single_use: false,
            ghost_events: Vec::new(),
            param_names: FxHashSet::default(),
            generic_type_params: FxHashSet::default(),
            program_tables: Rc::new(ProgramDeclTables::default()),
            last_use_map: Rc::new(FxHashMap::default()),
            last_use_body_ptr: None,
            last_use_computed: true,
            current_module: None,
            current_function: None,
            current_return_type: None,
            current_return_type_raw: None,
            current_return_tenures: Vec::new(),
            param_tenures: FxHashMap::default(),
            param_ref_names: FxHashSet::default(),
            active_mutex_locks: Vec::new(),
            lock_graph: Rc::new(RefCell::new(LockOrderGraph::default())),
        }
    }

    pub(crate) fn set_program_tables_rc(&mut self, tables: Rc<ProgramDeclTables>) {
        self.program_tables = tables;
    }

    #[inline]
    pub(crate) fn program_tables_rc(&self) -> Rc<ProgramDeclTables> {
        Rc::clone(&self.program_tables)
    }

    #[inline]
    pub(crate) fn type_aliases(&self) -> &AliasMap {
        &self.program_tables.type_aliases
    }

    #[inline]
    pub(crate) fn enums(&self) -> &EnumMap {
        &self.program_tables.enum_defs
    }

    #[inline]
    pub(crate) fn enum_type_params(&self) -> &TypeParamMap {
        &self.program_tables.enum_type_params
    }

    #[inline]
    pub(crate) fn current_return_may_hold_ref(&self) -> bool {
        self.current_return_type
            .as_ref()
            .is_some_and(|rt| self.type_is_non_static_for_thread(rt))
    }

    pub(crate) fn set_current_module(&mut self, module: Option<Rc<str>>) {
        self.current_module = module;
    }

    #[inline]
    pub(crate) fn current_module(&self) -> Option<&str> {
        self.current_module.as_deref()
    }

    pub(crate) fn set_current_return_type(&mut self, ret: Option<HrType>) {
        self.current_return_type = ret;
    }

    #[inline]
    pub(crate) fn resolve_type(&self, ty: &HrType) -> HrType {
        resolve_type_scoped(ty, &self.program_tables.type_aliases, self.current_module())
    }

    /// Registers a struct definition's field types.
    pub fn define_struct(&mut self, name: &str, fields: Vec<(String, HrType)>) {
        Rc::make_mut(&mut self.program_tables)
            .struct_defs
            .insert(name.to_string(), fields);
    }

    /// Looks up a struct definition's field types (checking the active module scope first).
    pub fn lookup_struct(&self, name: &str) -> Option<&Vec<(String, HrType)>> {
        lookup_struct_in_scope(
            &self.program_tables.struct_defs,
            self.current_module(),
            name,
        )
    }

    /// Looks up a struct definition's generic type parameters.
    pub fn lookup_struct_type_params(&self, name: &str) -> Option<&Vec<String>> {
        self.sig_ctx().lookup_struct_type_params(name)
    }

    /// Looks up an enum definition's variant payload types (checking the active module scope first).
    pub fn lookup_enum(&self, name: &str) -> Option<&Vec<(String, Vec<HrType>)>> {
        self.sig_ctx().lookup_enum(name)
    }

    /// Looks up an enum definition's generic type parameters.
    pub fn lookup_enum_type_params(&self, name: &str) -> Option<&Vec<String>> {
        self.sig_ctx().lookup_enum_type_params(name)
    }

    /// Returns true if the innermost enclosing return target is a `side_quest` body.
    #[inline]
    pub(crate) fn is_innermost_return_side_quest(&self) -> bool {
        let Some(&sq_depth) = self.side_quest_return_depths.last() else {
            return false;
        };
        self.closure_return_scopes
            .last()
            .is_none_or(|(cl_depth, _)| sq_depth >= *cl_depth)
    }

    /// Marks a user-defined type as implementing `PlotArmor` (`Copy`).
    pub fn register_plot_armor(&mut self, type_name: &str) {
        Rc::make_mut(&mut self.program_tables)
            .plot_armor_types
            .insert(type_name.to_string());
    }

    /// Returns true if a named type implements `PlotArmor`.
    pub fn has_plot_armor_impl(&self, type_name: &str) -> bool {
        self.program_tables.plot_armor_types.contains(type_name)
    }

    /// Marks a user-defined type as implementing `Crashout` (`Drop`).
    pub fn register_crashout(&mut self, type_name: &str) {
        Rc::make_mut(&mut self.program_tables)
            .crashout_types
            .insert(type_name.to_string());
    }

    /// Returns true if a named type implements `Crashout`.
    pub fn has_crashout_impl(&self, type_name: &str) -> bool {
        self.program_tables.crashout_types.contains(type_name)
    }

    /// Returns true if `ty` has `PlotArmor` (built-in primitive/ref, user-defined `PlotArmor`, or tuple/alias thereof).
    pub fn type_has_plot_armor(&self, ty: &HrType) -> bool {
        type_has_plot_armor_full(
            ty,
            &self.program_tables.type_aliases,
            &self.program_tables.plot_armor_types,
        )
    }

    /// Checks whether `ty` contains any reference using this environment's alias, struct, and enum tables.
    #[inline]
    pub fn type_has_reference_in_env(&self, ty: &HrType) -> bool {
        type_has_reference_full(ty, self.sig_ctx())
    }

    /// Returns true if `ty` contains a reference or an unbounded active generic type parameter `T`.
    #[inline]
    pub(crate) fn type_is_non_static_for_thread(&self, ty: &HrType) -> bool {
        type_has_ref_or_generic_param_full(ty, self.sig_ctx())
    }

    /// Returns true if a variable of type `ty` can hold references or closure captures.
    #[inline]
    pub(crate) fn type_can_hold_borrows(&self, ty: &HrType) -> bool {
        type_can_hold_borrows_full(ty, self.sig_ctx())
    }

    /// Returns true if `ty` is or wraps a `&jk T` out-slot carrying references.
    #[inline]
    pub(crate) fn type_contains_ref_mut_out_slot(&self, ty: &HrType, allow_unk: bool) -> bool {
        type_contains_ref_mut_out_slot_full(ty, self.sig_ctx(), allow_unk)
    }

    /// Returns true if `ty` is or wraps `Task[_]`, a linear capability, or a `Crashout` struct.
    #[inline]
    pub(crate) fn type_is_single_use_or_crashout(&self, ty: &HrType) -> bool {
        super::type_resolution::type_is_single_use_or_crashout_full(
            ty,
            self.sig_ctx(),
            &self.program_tables.plot_armor_types,
            &self.program_tables.crashout_types,
        )
    }

    /// Returns true if matching `scrut_ty` with `arms` extracts a single-use/Crashout payload.
    #[inline]
    pub(crate) fn match_arms_extract_single_use(
        &self,
        scrut_ty: &HrType,
        arms: &[crate::ast::MatchArm],
    ) -> bool {
        super::type_resolution::match_arms_extract_single_use_payload(
            scrut_ty,
            arms,
            self.sig_ctx(),
            &self.program_tables.plot_armor_types,
            &self.program_tables.crashout_types,
        )
    }

    /// Extracts the pointee `HrType` of any reference-carrying `&jk` slot inside `ty`.
    #[inline]
    pub(crate) fn extract_ref_mut_sink_pointee(&self, ty: &HrType) -> Option<HrType> {
        extract_ref_mut_sink_pointee_full(ty, self.sig_ctx(), true)
    }

    /// Computes maximum reference-nesting depth inside `ty`.
    #[inline]
    pub(crate) fn max_type_ref_depth(&self, ty: &HrType) -> Option<usize> {
        max_type_ref_depth_full(ty, self.sig_ctx())
    }

    /// Returns the current scope depth (0-based).
    pub fn scope_depth(&self) -> usize {
        self.scopes.len().saturating_sub(1)
    }

    /// Returns the current next-fling-ID counter.
    pub fn next_fling_id(&self) -> u64 {
        self.next_fling_id
    }

    /// Pushes a new scope.
    pub fn push_scope(&mut self) {
        match self.scope_pool.pop() {
            Some(scope) => self.scopes.push(scope),
            None => self.scopes.push(FxHashMap::default()),
        }
    }

    /// Pops the innermost scope, recording any inner-local borrows escaping into outer holders.
    pub fn pop_scope(&mut self) {
        let depth = self.scope_depth();
        if !self.flings.is_empty()
            || !self.escaped_dangling.is_empty()
            || !self.alias_parents.is_empty()
        {
            self.finalize_flings_on_pop(depth);
        }
        if let Some(mut popped) = self.scopes.pop() {
            popped.clear();
            self.scope_pool.push(popped);
        }
    }

    /// Defines a new variable with Owned state.
    pub fn define(&mut self, name: &str, ty: HrType, line: usize) {
        self.define_with_state(name, ty, line, OwnershipState::Owned);
    }

    /// Defines a new variable with Borrowed state (data owned by someone else).
    pub fn define_borrowed(&mut self, name: &str, ty: HrType, line: usize) {
        self.define_with_state(name, ty, line, OwnershipState::Borrowed);
    }

    /// Defines a new variable with an explicit ownership state.
    pub fn define_with_state(
        &mut self,
        name: &str,
        ty: HrType,
        line: usize,
        state: OwnershipState,
    ) {
        let info = OwnershipInfo {
            state,
            ty,
            defined_line: line,
            ghosted_line: None,
            ghosted_to: None,
            is_mutable: None,
            is_single_use_closure: false,
            captured_targets: Vec::new(),
            func_prefix: self.current_function.clone(),
        };
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), info);
        }
    }

    /// Sets `is_mutable` on the innermost binding for `name` with zero extra allocations.
    #[inline(always)]
    pub fn set_var_mutability(&mut self, name: &str, is_mutable: bool) {
        if let Some(info) = self.scopes.last_mut().and_then(|s| s.get_mut(name)) {
            info.is_mutable = Some(is_mutable);
        }
    }

    /// Returns true if all active bindings across all scopes are non-`Void` `PlotArmor` (`Copy`)
    /// values and no active borrows, captures, or reference aliases exist.
    #[inline]
    pub fn can_check_branches_in_place(&self) -> bool {
        self.flings.is_empty()
            && self.alias_parents.is_empty()
            && self.escaped_dangling.is_empty()
            && self.loop_escape_stack.is_empty()
            && !self
                .program_tables
                .sigs
                .any_signature_returns_ref(self.sig_ctx())
            && self.scopes.iter().all(|sc| {
                sc.values().all(|info| {
                    info.state == OwnershipState::Owned
                        && !info.is_single_use_closure
                        && info.captured_targets.is_empty()
                        && !matches!(info.ty, HrType::Void)
                        && !self.type_can_hold_borrows(&info.ty)
                        && self.type_has_plot_armor(&info.ty)
                })
            })
    }

    /// Looks up recorded `jk`/`fr` mutability for `name` from innermost scope outward.
    #[inline(always)]
    pub fn lookup_mutability(&self, name: &str) -> Option<bool> {
        for scope in self.scopes.iter().rev() {
            if let Some(info) = scope.get(name) {
                if info.is_mutable.is_some() {
                    return info.is_mutable;
                }
            }
        }
        None
    }

    /// Looks up ownership info for a variable.
    pub fn lookup(&self, name: &str) -> Option<&OwnershipInfo> {
        for scope in self.scopes.iter().rev() {
            if let Some(info) = scope.get(name) {
                return Some(info);
            }
        }
        None
    }

    /// Looks up mutable ownership info for a variable.
    pub fn lookup_mut(&mut self, name: &str) -> Option<&mut OwnershipInfo> {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(name) {
                return Some(info);
            }
        }
        None
    }

    /// Marks a variable as ghosted (moved).
    pub fn ghost(&mut self, name: &str, line: usize, to: &str) -> bool {
        let mut target_scope_idx = None;
        for (idx, scope) in self.scopes.iter_mut().enumerate().rev() {
            if let Some(info) = scope.get_mut(name) {
                info.state = OwnershipState::Ghosted;
                info.ghosted_line = Some(line);
                info.ghosted_to = Some(to.to_string());
                target_scope_idx = Some(idx);
                break;
            }
        }
        let Some(s_idx) = target_scope_idx else {
            return false;
        };
        self.ghost_events.push((s_idx, name.to_string()));
        for scope in &mut self.scopes {
            for cinfo in scope.values_mut() {
                if cinfo.state == OwnershipState::Owned
                    && cinfo
                        .captured_targets
                        .iter()
                        .any(|(cs, cn)| *cs == s_idx && cn == name)
                {
                    cinfo.state = OwnershipState::Ghosted;
                    cinfo.ghosted_line = Some(line);
                    cinfo.ghosted_to =
                        Some(format!("<invalidated: captured '{name}' was ghosted>"));
                }
            }
        }
        true
    }

    /// Returns the ownership info for a variable, if tracked.
    pub fn get_ownership(&self, var_name: &str) -> Option<&OwnershipInfo> {
        self.lookup(var_name)
    }

    fn resolve_parent_borrower(&self, path: &BorrowPath) -> Option<String> {
        if path.projections.first() == Some(&Projection::Deref)
            && self.lookup(&path.root).is_some_and(|info| {
                matches!(
                    self.resolve_type(&info.ty),
                    HrType::Ref(..) | HrType::RefMut(..)
                )
            })
        {
            Some(path.root.clone())
        } else {
            None
        }
    }

    /// Registers an immutable (`fr`) fling on a whole variable.
    pub fn add_fr_fling(&mut self, source: &str, borrower: &str, line: usize) -> u64 {
        self.add_fr_fling_path(BorrowPath::var(source), borrower, line)
    }

    /// Registers an immutable (`fr`) fling on a borrow path.
    pub fn add_fr_fling_path(&mut self, path: BorrowPath, borrower: &str, line: usize) -> u64 {
        if path.is_whole_var() {
            let root_var = path.root_var().to_string();
            self.record_mutex_fling_dependencies(&root_var, line);
        }

        let id = self.next_fling_id;
        self.next_fling_id += 1;
        let last_use = self.last_use_of(borrower);
        let parent_borrower = self.resolve_parent_borrower(&path);
        let origin_scope_depth = self
            .resolve_fling_local_origin(&path, parent_borrower.as_deref())
            .and_then(|orig| self.lookup_scope_depth(&orig));
        let fling = FlingInfo {
            id,
            kind: FlingKind::Fr,
            borrower: borrower.to_string(),
            line,
            scope_depth: self.scope_depth(),
            last_use_line: last_use,
            path: path.clone(),
            parent_borrower,
            origin_scope_depth,
            call_non_returning: false,
        };
        self.flings.entry(path).or_default().push(fling);
        id
    }

    /// Registers a mutable (`jk`) fling on a whole variable.
    pub fn add_jk_fling(&mut self, source: &str, borrower: &str, line: usize) -> u64 {
        self.add_jk_fling_path(BorrowPath::var(source), borrower, line)
    }

    /// Registers a mutable (`jk`) fling on a borrow path.
    pub fn add_jk_fling_path(&mut self, path: BorrowPath, borrower: &str, line: usize) -> u64 {
        if path.is_whole_var() {
            let root_var = path.root_var().to_string();
            self.record_mutex_fling_dependencies(&root_var, line);
        }

        let id = self.next_fling_id;
        self.next_fling_id += 1;
        let last_use = self.last_use_of(borrower);
        let parent_borrower = self.resolve_parent_borrower(&path);
        let origin_scope_depth = self
            .resolve_fling_local_origin(&path, parent_borrower.as_deref())
            .and_then(|orig| self.lookup_scope_depth(&orig));
        let fling = FlingInfo {
            id,
            kind: FlingKind::Jk,
            borrower: borrower.to_string(),
            line,
            scope_depth: self.scope_depth(),
            last_use_line: last_use,
            path: path.clone(),
            parent_borrower,
            origin_scope_depth,
            call_non_returning: false,
        };
        self.flings.entry(path).or_default().push(fling);
        id
    }

    /// Marks flings in `range` as belonging to a non-returning call argument under explicit
    /// `@tenure` annotations so they expire at `line` and are never attached to the call result.
    pub fn mark_call_non_returning_flings(&mut self, range: core::ops::Range<u64>, line: usize) {
        if range.is_empty() {
            return;
        }
        for fling_list in self.flings.values_mut() {
            for fling in fling_list.iter_mut() {
                if range.contains(&fling.id) {
                    fling.call_non_returning = true;
                    if fling.borrower == "_anon" && fling.last_use_line.is_none() {
                        fling.last_use_line = Some(line);
                    }
                }
            }
        }
    }

    /// Returns all flings conflicting with a variable (including projected sub-paths).
    pub fn active_flings(&self, name: &str) -> Vec<&FlingInfo> {
        let path = BorrowPath::var(name);
        self.conflicting_flings(&path)
    }

    /// NLL-lite: updates the borrower name and last-use line for a fling by ID,
    /// and propagates the child borrow's liveness up any reborrow parent chain.
    pub fn update_fling_borrower(&mut self, fling_id: u64, borrower: &str) {
        let last_use = self.last_use_of(borrower);
        let mut parent_to_extend: Option<String> = None;

        for fling_list in self.flings.values_mut() {
            for fling in fling_list.iter_mut() {
                if fling.id == fling_id {
                    if fling.call_non_returning {
                        return;
                    }
                    fling.borrower = borrower.to_string();
                    fling.last_use_line = last_use;
                    parent_to_extend = fling.parent_borrower.clone();
                    break;
                }
            }
        }

        if let Some(parent_name) = parent_to_extend {
            self.propagate_borrower_liveness(&parent_name, last_use);
        }
    }

    /// Extends ancestor fling `last_use_line` so parent loans remain active
    /// for at least as long as any active child reborrow.
    fn propagate_borrower_liveness(&mut self, start_parent: &str, child_last_use: Option<usize>) {
        let mut curr = Some(start_parent.to_string());
        let mut visited = FxHashSet::default();

        while let Some(target_borrower) = curr.take() {
            if !visited.insert(target_borrower.clone()) {
                break;
            }
            for fling_list in self.flings.values_mut() {
                for fling in fling_list.iter_mut() {
                    if fling.borrower == target_borrower {
                        match (fling.last_use_line, child_last_use) {
                            (_, None) => fling.last_use_line = None,
                            (Some(parent_lu), Some(child_lu)) if child_lu > parent_lu => {
                                fling.last_use_line = Some(child_lu);
                            }
                            _ => {}
                        }
                        if curr.is_none() {
                            curr = fling.parent_borrower.clone();
                        }
                    }
                }
            }
        }
    }

    /// Expires temporary anonymous call-site borrows (`_anon`) created at `[start_id..)`
    /// immediately after `line` (so they remain active across all arguments of the call on `line`
    /// and expire on subsequent lines).
    pub fn expire_anon_flings_from(&mut self, start_id: u64, line: usize) {
        let mut parents = Vec::new();
        for fling_list in self.flings.values_mut() {
            for fling in fling_list.iter_mut() {
                if fling.id >= start_id
                    && fling.borrower == "_anon"
                    && fling.last_use_line.is_none()
                {
                    fling.last_use_line = Some(line);
                    if let Some(ref p) = fling.parent_borrower {
                        parents.push(p.clone());
                    }
                }
            }
        }
        for p in parents {
            self.propagate_borrower_liveness(&p, Some(line));
        }
    }

    /// Links `borrower` (e.g. `fr r ~> tup's 0`) to `source_root` (`tup`), extending any flings
    /// held by `source_root` across `borrower`'s lifetime.
    pub fn register_ref_projection_alias(&mut self, borrower: &str, source_root: &str) {
        if borrower == source_root || borrower.is_empty() || source_root.is_empty() {
            return;
        }
        let parents = self.alias_parents.entry(borrower.to_string()).or_default();
        if !parents.iter().any(|p| p == source_root) {
            parents.push(source_root.to_string());
        }
        let child_last_use = self.last_use_of(borrower);
        let mut stack = vec![source_root.to_string()];
        let mut seen = FxHashSet::default();
        while let Some(cur) = stack.pop() {
            if !seen.insert(cur.clone()) {
                continue;
            }
            self.propagate_borrower_liveness(&cur, child_last_use);
            if let Some(ancs) = self.alias_parents.get(&cur) {
                for anc in ancs {
                    if !seen.contains(anc) {
                        stack.push(anc.clone());
                    }
                }
            }
        }
    }

    /// Collects all `(local_root_name, origin_scope_depth)` pairs transitively borrowed by
    /// `borrower_name` via direct flings, reborrow parent chains, and `alias_parents`.
    pub(crate) fn borrower_all_local_origins(
        &self,
        borrower_name: &str,
    ) -> Vec<(String, Option<usize>)> {
        let mut stack = vec![borrower_name.to_string()];
        let mut visited = FxHashSet::default();
        let mut out: Vec<(String, Option<usize>)> = Vec::new();

        while let Some(curr) = stack.pop() {
            if !visited.insert(curr.clone()) {
                continue;
            }
            for list in self.flings.values() {
                for fling in list {
                    if fling.borrower != curr {
                        continue;
                    }
                    if let Some(ref parent) = fling.parent_borrower {
                        if !visited.contains(parent) {
                            stack.push(parent.clone());
                        }
                        continue;
                    }
                    if fling.path.projections.first() == Some(&Projection::Deref) {
                        continue;
                    }
                    let root = fling.path.root_var().to_string();
                    let depth = fling
                        .origin_scope_depth
                        .or_else(|| self.lookup_scope_depth(&root));
                    if !out.iter().any(|(r, d)| r == &root && *d == depth) {
                        out.push((root, depth));
                    }
                }
            }
            if let Some(parents) = self.alias_parents.get(&curr) {
                for ap in parents {
                    if !visited.contains(ap) {
                        stack.push(ap.clone());
                    }
                }
            }
        }
        out
    }

    /// If `borrower_name` holds a borrow (directly or via reborrows/aggregate projections) originating
    /// from a local non-reference value in the current function, returns that local variable's name.
    pub fn borrower_originates_from_local_value(&self, borrower_name: &str) -> Option<String> {
        self.borrower_all_local_origins(borrower_name)
            .into_iter()
            .next()
            .map(|(name, _)| name)
    }

    /// Returns true if the fling has expired under NLL-lite rules.
    pub(super) fn is_fling_expired(fling: &FlingInfo, current_line: usize) -> bool {
        if let Some(last_use) = fling.last_use_line {
            current_line > last_use
        } else {
            false
        }
    }

    /// Returns true if `borrower` holds any read-only (`fr`) fling.
    pub(crate) fn flings_by_borrower_are_fr(&self, borrower: &str) -> bool {
        let mut stack = vec![borrower];
        let mut visited = FxHashSet::default();
        while let Some(curr) = stack.pop() {
            if !visited.insert(curr) {
                continue;
            }
            if self
                .flings
                .values()
                .flat_map(|list| list.iter())
                .any(|f| f.borrower == curr && f.kind == FlingKind::Fr)
            {
                return true;
            }
            if let Some(parents) = self.alias_parents.get(curr) {
                for next in parents {
                    if !visited.contains(next.as_str()) {
                        stack.push(next.as_str());
                    }
                }
            }
        }
        false
    }

    /// Checks if a variable has any active (non-expired) jk flings at the given line.
    /// Returns the name of the function currently being checked, if any.
    pub fn current_function_name(&self) -> Option<&str> {
        self.current_function.as_deref()
    }

    /// NLL-lite: sets the last-use map for the current function scope.
    pub fn set_last_uses(&mut self, last_uses: FxHashMap<String, usize>) {
        self.last_use_body_ptr = None;
        self.last_use_computed = true;
        self.last_use_map = Rc::new(last_uses);
    }

    /// NLL-lite: clears the last-use map (called after checking a function body).
    pub fn clear_last_uses(&mut self) {
        self.last_use_body_ptr = None;
        self.last_use_computed = true;
        if !self.last_use_map.is_empty() {
            self.last_use_map = Rc::new(FxHashMap::default());
        }
    }

    /// Enters a function context, establishing a namespace for variables.
    pub fn enter_function(&mut self, name: &str) {
        self.current_function = Some(Rc::from(name));
    }

    /// Exits the current function context.
    pub fn exit_function(&mut self) {
        self.current_function = None;
        self.current_return_type = None;
        self.current_return_type_raw = None;
        self.current_return_tenures.clear();
        self.param_tenures.clear();
        self.param_ref_names.clear();
        self.active_mutex_locks.clear();
        self.last_use_body_ptr = None;
        self.last_use_computed = true;
        self.param_names.clear();
        self.closure_return_scopes.clear();
        self.side_quest_return_depths.clear();
        self.escaped_dangling.clear();
        self.loop_escape_stack.clear();
    }
}

impl Default for ConsentEnv {
    fn default() -> Self {
        Self::new()
    }
}
