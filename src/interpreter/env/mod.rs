use std::{path::PathBuf, thread::JoinHandle};

use rustc_hash::{FxHashMap, FxHashSet};

use super::value::Value;
use crate::{
    ast::{ImplBlock, Item},
    error::{ErrorKind, HrError, HrResult},
    span::Span,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlobState {
    Satisfactory,
    OnSlob {
        strikes: usize,
        limit_steps: u64,
        consecutive_passes: usize,
    },
    Fired,
}

/// Tracks where a reference's referent was defined (which scope depth).
/// Used for runtime dangling-reference detection.
#[derive(Debug, Clone)]
pub struct RefOrigin {
    /// The scope depth where the referent was created.
    pub referent_scope: usize,
    /// The name of the variable being referenced.
    pub referent_name: String,
}

/// A single variable binding in the environment.
#[derive(Debug, Clone)]
pub struct VarBinding {
    pub value: Value,
    pub is_mutable: bool,
    pub is_const: bool,
}

pub(crate) mod scope;
pub use scope::Scope;

pub struct CallStackGuard {
    env: *mut Env,
}

impl Drop for CallStackGuard {
    fn drop(&mut self) {
        // SAFETY: The Env instance is guaranteed to outlive this guard
        // because the guard is created and destroyed within the scope of
        // a function call that holds a active mutable reference to Env.
        unsafe {
            (*self.env).call_depth = (*self.env).call_depth.saturating_sub(1);
        }
    }
}

type LocalBridgeFn = std::sync::Arc<dyn Fn(Vec<Value>) -> Result<Value, String> + Send + Sync>;

#[derive(Clone, Default)]
struct LocalBridgeMap(FxHashMap<String, LocalBridgeFn>);

impl std::fmt::Debug for LocalBridgeMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

#[derive(Debug)]
struct ThreadHandleTable {
    next_id: i64,
    handles: FxHashMap<i64, JoinHandle<Result<Value, Vec<HrError>>>>,
}

impl ThreadHandleTable {
    fn new() -> Self {
        Self {
            next_id: 1,
            handles: FxHashMap::default(),
        }
    }
}

/// Runtime environment for the interpreter, with lexical scoping.
#[derive(Debug)]
pub struct Env {
    /// Stack of scopes. Each scope is a contiguous table from variable name to binding.
    scopes: Vec<Scope>,
    /// Whether any variable binding in `scopes` holds a `Value::Function` or `Value::Closure`.
    has_callable_vars: bool,
    /// Registered functions (global).
    functions: FxHashMap<String, Value>,
    /// Struct definitions: name -> field names.
    struct_defs: FxHashMap<String, Vec<String>>,
    /// Enum definitions: name -> list of (variant_name, arity).
    enum_defs: FxHashMap<String, Vec<(String, usize)>>,
    /// Method implementations: type_name → (method_name → Value).
    /// Two-level map avoids allocating (String, String) keys on every lookup.
    methods: FxHashMap<String, FxHashMap<String, Value>>,
    /// Captured output (for testing `ngl` output without actually printing).
    output: Vec<String>,
    /// Maps short names to fully-qualified names (from tax imports).
    imports: FxHashMap<String, String>,
    /// Tracks loaded file modules to prevent circular imports.
    loaded_modules: FxHashSet<String>,
    /// Base directory for resolving file-based module imports.
    module_search_path: Option<PathBuf>,
    /// Call counts per function name for adaptive JIT profiling.
    call_counts: FxHashMap<String, u64>,
    /// Trait implementations: type_name -> set of trait names.
    /// Used for Crashout (custom drop) dispatch.
    trait_impls: FxHashMap<String, FxHashSet<String>>,
    /// Re-entrancy guard: true while inside a Crashout on_crashout call.
    /// Prevents infinite recursion when the self parameter (a Crashout type)
    /// goes out of scope inside its own on_crashout.
    pub in_crashout: bool,
    /// Stashed `self` value from the most recent method call.
    /// Used to propagate struct field mutations back to the caller.
    pub(crate) self_writeback: Option<Value>,
    /// Current module context for visibility checking (R4).
    current_module: Option<String>,
    /// Visibility of functions: qualified_name → is_public (R4).
    function_visibility: FxHashMap<String, bool>,
    /// Visibility of struct fields: struct_name → (field_name → is_public) (R4).
    /// Two-level map avoids allocating (String, String) keys on every lookup.
    field_visibility: FxHashMap<String, FxHashMap<String, bool>>,
    /// Pool of recycled scopes to reduce allocation frequency.
    scope_pool: Vec<Scope>,
    /// Current scope depth (0 = global). Incremented on push_scope, decremented on pop_scope.
    /// Used for tenure (lifetime) runtime tracking.
    scope_depth: usize,
    /// Tracks ref origin info: variable_name → RefOrigin.
    /// When a variable is assigned a reference, we record which scope the
    /// referent lives in. On scope exit, we check for dangling references.
    ref_origins: FxHashMap<String, RefOrigin>,
    /// Sub-Linear Operations Budget (SLOB) states for functions: function_name -> SlobState
    slob_states: FxHashMap<String, SlobState>,
    /// Execution step counter for SLOB budgeting and deterministic profiling.
    pub step_count: u64,
    /// Current call stack depth to prevent stack overflow
    call_depth: usize,
    /// Shared thread handle table for `side_quest` / `loot` (supports returning `Task[T]` across threads).
    thread_handles: std::sync::Arc<std::sync::Mutex<ThreadHandleTable>>,
    /// Registered stan (AOP) aspects: name -> StanDecl.
    stan_registry: FxHashMap<String, crate::ast::StanDecl>,
    /// Per-instance isolated Rust bridge functions taking precedence over global `rust_bridge`.
    local_bridge_fns: Option<Box<LocalBridgeMap>>,
    /// Fast flag set when at least one type implements `Crashout`.
    has_crashout_impls: bool,
    /// Fast flag set when at least one module-scoped struct registers a private field.
    has_module_private_fields: bool,
    /// Cached JIT-active flag avoiding per-call thread-local lookups on pure interpreter runs.
    pub(crate) jit_active: bool,
    /// 1-entry inline cache for direct global `FunctionValue` calls; invalidated on function mutation.
    last_callee: Option<std::sync::Arc<super::value::FunctionValue>>,
    /// 1-entry inline cache for warm `Int -> Int` JIT calls (`Cit` or `Llvm`).
    #[cfg(any(feature = "codegen", feature = "cit-jit"))]
    pub(crate) warm_jit_ic: Option<scope::WarmJitIc>,
}

impl Clone for Env {
    fn clone(&self) -> Self {
        Self {
            scopes: self.scopes.clone(),
            has_callable_vars: self.has_callable_vars,
            functions: self.functions.clone(),
            struct_defs: self.struct_defs.clone(),
            enum_defs: self.enum_defs.clone(),
            methods: self.methods.clone(),
            output: self.output.clone(),
            imports: self.imports.clone(),
            loaded_modules: self.loaded_modules.clone(),
            module_search_path: self.module_search_path.clone(),
            call_counts: self.call_counts.clone(),
            trait_impls: self.trait_impls.clone(),
            in_crashout: self.in_crashout,
            self_writeback: self.self_writeback.clone(),
            current_module: self.current_module.clone(),
            function_visibility: self.function_visibility.clone(),
            field_visibility: self.field_visibility.clone(),
            scope_pool: Vec::new(),
            scope_depth: self.scope_depth,
            ref_origins: self.ref_origins.clone(),
            slob_states: self.slob_states.clone(),
            step_count: self.step_count,
            call_depth: self.call_depth,
            thread_handles: std::sync::Arc::clone(&self.thread_handles),
            stan_registry: self.stan_registry.clone(),
            local_bridge_fns: self.local_bridge_fns.clone(),
            has_crashout_impls: self.has_crashout_impls,
            has_module_private_fields: self.has_module_private_fields,
            jit_active: false,
            last_callee: None,
            #[cfg(any(feature = "codegen", feature = "cit-jit"))]
            warm_jit_ic: None,
        }
    }
}

impl Default for Env {
    fn default() -> Self {
        Self::new()
    }
}

impl Env {
    /// Creates a new empty environment with a global scope.
    pub fn new() -> Self {
        Self {
            scopes: vec![Scope::default()],
            has_callable_vars: false,
            functions: FxHashMap::default(),
            struct_defs: FxHashMap::default(),
            enum_defs: FxHashMap::default(),
            methods: FxHashMap::default(),
            output: Vec::new(),
            imports: FxHashMap::default(),
            loaded_modules: FxHashSet::default(),
            module_search_path: None,
            call_counts: FxHashMap::default(),
            trait_impls: FxHashMap::default(),
            in_crashout: false,
            self_writeback: None,
            current_module: None,
            function_visibility: FxHashMap::default(),
            field_visibility: FxHashMap::default(),
            scope_pool: Vec::new(),
            scope_depth: 0,
            ref_origins: FxHashMap::default(),
            slob_states: FxHashMap::default(),
            step_count: 0,
            call_depth: 0,
            thread_handles: std::sync::Arc::new(std::sync::Mutex::new(ThreadHandleTable::new())),
            stan_registry: FxHashMap::default(),
            local_bridge_fns: None,
            has_crashout_impls: false,
            has_module_private_fields: false,
            jit_active: super::is_jit_active(),
            last_callee: None,
            #[cfg(any(feature = "codegen", feature = "cit-jit"))]
            warm_jit_ic: None,
        }
    }

    /// Registers a per-instance Rust bridge function isolated to this `Env`.
    pub fn register_bridge_fn<F>(&mut self, name: &str, func: F)
    where
        F: Fn(Vec<Value>) -> Result<Value, String> + Send + Sync + 'static,
    {
        let map = self
            .local_bridge_fns
            .get_or_insert_with(|| Box::new(LocalBridgeMap::default()));
        map.0.insert(name.to_string(), std::sync::Arc::new(func));
    }

    pub(crate) fn has_local_bridge_fn(&self, name: &str) -> bool {
        self.local_bridge_fns
            .as_ref()
            .is_some_and(|m| m.0.contains_key(name))
    }

    pub(crate) fn call_local_bridge_fn(
        &self,
        name: &str,
        args: Vec<Value>,
    ) -> Option<Result<Value, String>> {
        let func = self.local_bridge_fns.as_ref()?.0.get(name)?.clone();
        Some(func(args))
    }

    /// Clears all local scopes, leaving only a single empty global-ish scope.
    /// Useful when cloning Env to spawn a new thread.
    pub fn clear_scopes(&mut self) {
        self.scopes.clear();
        self.scopes.push(Scope::default());
        self.scope_depth = 0;
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn recursion_limit_err(span: Span) -> HrError {
        HrError::new(
            ErrorKind::Runtime,
            "💥 Recursion limit exceeded! You've had too many meetings about meetings. This is a recursion of bureaucracy! 📈".to_string(),
            Some(span),
        )
    }

    pub(crate) const MAX_INTERP_CALL_DEPTH: usize = if cfg!(debug_assertions) { 64 } else { 256 };

    #[inline(always)]
    pub(crate) fn enter_call_depth(&mut self, span: Span) -> Result<(), HrError> {
        if self.call_depth >= Self::MAX_INTERP_CALL_DEPTH {
            return Err(Self::recursion_limit_err(span));
        }
        self.call_depth += 1;
        Ok(())
    }

    #[inline(always)]
    pub(crate) fn leave_call_depth(&mut self) {
        self.call_depth = self.call_depth.saturating_sub(1);
    }

    /// Pushes a call onto the call stack, returning a guard that decrements it on drop.
    #[inline(always)]
    pub fn push_call(&mut self, span: Span) -> Result<CallStackGuard, HrError> {
        self.enter_call_depth(span)?;
        Ok(CallStackGuard {
            env: self as *mut Env,
        })
    }

    // ── Scope management ──────────────────────────────────────

    /// Pushes a new scope onto the stack, reusing a recycled map from the pool if available.
    #[inline(always)]
    pub fn push_scope(&mut self) {
        match self.scope_pool.pop() {
            Some(scope) => self.scopes.push(scope),
            None => self.scopes.push(Scope::default()),
        }
        self.scope_depth += 1;
    }

    /// Pops the current scope and returns the bindings that were removed.
    /// This allows callers to inspect values going out of scope (e.g. for Crashout).
    /// Also cleans up ref_origins for variables defined in the popped scope.
    #[inline(always)]
    pub fn pop_scope(&mut self) -> Option<Scope> {
        if self.scopes.len() > 1 {
            let popped = self.scopes.pop();
            // Clean up ref_origins for variables defined in the scope being popped.
            if !self.ref_origins.is_empty() {
                if let Some(ref bindings) = popped {
                    for name in bindings.keys() {
                        self.ref_origins.remove(name);
                    }
                }
            }
            self.scope_depth = self.scope_depth.saturating_sub(1);
            popped
        } else {
            None
        }
    }

    /// Recycles a scope map back into the pool for reuse.
    /// Call this after processing a popped scope's bindings.
    #[inline(always)]
    pub fn recycle_scope(&mut self, mut scope: Scope) {
        scope.clear();
        if self.scope_pool.len() < 32 {
            self.scope_pool.push(scope);
        }
    }

    // ── Variable operations ───────────────────────────────────

    /// Defines a variable in the current (top) scope.
    #[inline(always)]
    pub fn define(&mut self, name: &str, value: Value, is_mutable: bool, is_const: bool) {
        if matches!(value, Value::Function(_) | Value::Closure(_)) {
            self.has_callable_vars = true;
            self.invalidate_call_caches();
        }
        let binding = VarBinding {
            value,
            is_mutable,
            is_const,
        };
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, binding);
        }
    }

    /// Looks up a variable by name, searching from inner scope outward.
    #[inline(always)]
    pub fn get(&self, name: &str) -> Option<&Value> {
        for s in self.scopes.iter().rev() {
            if let Some(binding) = s.get(name) {
                return Some(&binding.value);
            }
        }
        // Also check functions registry.
        self.functions.get(name)
    }

    /// Looks up the binding (value + mutability info) for a variable.
    #[inline(always)]
    pub fn get_binding(&self, name: &str) -> Option<&VarBinding> {
        for s in self.scopes.iter().rev() {
            if let Some(binding) = s.get(name) {
                return Some(binding);
            }
        }
        None
    }

    /// Sets the value of an existing variable. Returns error if not found or not mutable.
    #[inline(always)]
    pub fn set(&mut self, name: &str, value: Value, span: Span) -> HrResult<()> {
        if matches!(value, Value::Function(_) | Value::Closure(_)) {
            self.has_callable_vars = true;
            self.invalidate_call_caches();
        }
        for s in self.scopes.iter_mut().rev() {
            if let Some(binding) = s.get_mut(name) {
                if binding.is_const {
                    return Err(vec![runtime_err(
                        format!(
                            "💥 '{name}' is og (constant). Can't change what's set in stone! 💎"
                        ),
                        span,
                    )]);
                }
                if !binding.is_mutable {
                    return Err(vec![runtime_err(
                        format!(
                            "💥 '{name}' is fr (immutable) — can't reassign it. Commit to your choices! 🧊"
                        ),
                        span,
                    )]);
                }
                binding.value = value;
                return Ok(());
            }
        }
        Err(vec![runtime_err(
            format!("💥 '{name}' doesn't exist. Can't change what was never yours! 👻"),
            span,
        )])
    }

    /// Looks up a variable binding at an explicit scope depth, falling back to outward search.
    pub fn get_binding_at_scope(&self, depth: usize, name: &str) -> Option<&VarBinding> {
        if let Some(binding) = self.scopes.get(depth).and_then(|s| s.get(name)) {
            return Some(binding);
        }
        self.get_binding(name)
    }

    /// Looks up a mutable variable binding at an explicit scope depth, falling back to outward search.
    pub fn get_binding_at_scope_mut(
        &mut self,
        depth: usize,
        name: &str,
    ) -> Option<&mut VarBinding> {
        if depth < self.scopes.len() && self.scopes[depth].contains_key(name) {
            return self.scopes[depth].get_mut(name);
        }
        for scope in self.scopes.iter_mut().rev() {
            if scope.contains_key(name) {
                return scope.get_mut(name);
            }
        }
        None
    }

    /// Sets variable value at an explicit scope depth with const and mutability verification.
    pub fn set_at_scope(
        &mut self,
        depth: usize,
        name: &str,
        value: Value,
        span: Span,
    ) -> HrResult<()> {
        if matches!(value, Value::Function(_) | Value::Closure(_)) {
            self.has_callable_vars = true;
            self.invalidate_call_caches();
        }
        if let Some(binding) = self.scopes.get_mut(depth).and_then(|s| s.get_mut(name)) {
            if binding.is_const {
                return Err(vec![runtime_err(
                    format!("💥 '{name}' is og (constant). Can't change what's set in stone! 💎"),
                    span,
                )]);
            }
            if !binding.is_mutable {
                return Err(vec![runtime_err(
                    format!("💥 '{name}' is fr (immutable) — can't reassign it. Commit to your choices! 🧊"),
                    span,
                )]);
            }
            binding.value = value;
            return Ok(());
        }
        self.set(name, value, span)
    }

    #[inline(always)]
    pub(crate) fn invalidate_call_caches(&mut self) {
        self.last_callee = None;
        #[cfg(any(feature = "codegen", feature = "cit-jit"))]
        {
            self.warm_jit_ic = None;
        }
    }

    // ── Function registry ─────────────────────────────────────
    /// Registers a function in the global function registry.
    pub fn define_function(&mut self, name: &str, value: Value) {
        self.invalidate_call_caches();
        self.functions.insert(name.to_string(), value);
    }

    /// Looks up a function by name (checks vars first when callable vars exist, then functions registry).
    #[inline(always)]
    pub fn get_function(&self, name: &str) -> Option<&Value> {
        if self.has_callable_vars {
            if let Some(val) = self.get(name) {
                if matches!(val, Value::Function(_) | Value::Closure(_)) {
                    return Some(val);
                }
            }
        }
        if let Some(val) = self.lookup_module_scoped_fn(name) {
            return Some(val);
        }
        if let Some(val) = self.functions.get(name) {
            return Some(val);
        }
        if !self.imports.is_empty() {
            if let Some(full_name) = self.imports.get(name) {
                return self.functions.get(full_name);
            }
        }
        None
    }

    // ── Struct/Enum definitions ───────────────────────────────

    /// Registers a struct definition.
    pub fn define_struct(&mut self, name: &str, field_names: Vec<String>) {
        self.struct_defs.insert(name.to_string(), field_names);
    }

    /// Gets struct field names.
    pub fn get_struct_def(&self, name: &str) -> Option<&Vec<String>> {
        self.struct_defs.get(name)
    }

    /// Registers an enum definition.
    pub fn define_enum(&mut self, name: &str, variants: Vec<(String, usize)>) {
        self.enum_defs.insert(name.to_string(), variants);
    }

    // ── Method dispatch ───────────────────────────────────────

    /// Registers a method on a type.
    pub fn define_method(&mut self, type_name: &str, method_name: &str, value: Value) {
        self.methods
            .entry(type_name.to_string())
            .or_default()
            .insert(method_name.to_string(), value);
    }

    /// Looks up a method on a type (zero allocations).
    pub fn get_method(&self, type_name: &str, method_name: &str) -> Option<&Value> {
        self.methods.get(type_name)?.get(method_name)
    }

    /// Iterates over all bindings across all scopes (inner-to-outer).
    /// Used for restoring captured environments into a new scope.
    pub fn all_bindings(&self) -> Vec<(String, VarBinding)> {
        let mut result = Vec::new();
        let mut seen = FxHashSet::default();
        // Iterate from innermost to outermost scope
        for scope in self.scopes.iter().rev() {
            for (name, binding) in scope.iter() {
                // Only include the first (innermost) occurrence of each name
                if seen.insert(name.clone()) {
                    result.push((name.clone(), binding.clone()));
                }
            }
        }
        result
    }

    // ── SLOB operations ───────────────────────────────────────

    /// Gets the SLOB state for a function.
    pub fn get_slob_state(&self, name: &str) -> Option<&SlobState> {
        if self.slob_states.is_empty() {
            return None;
        }
        self.slob_states.get(name)
    }

    /// Updates the SLOB state of a function based on its execution step count.
    pub fn update_slob_state(&mut self, name: &str, limit_steps: u64, elapsed_steps: u64) {
        let current_state = match self.slob_states.get(name).cloned() {
            Some(state) => state,
            None => SlobState::Satisfactory,
        };

        let mut new_state = current_state.clone();
        let mut messages = Vec::new();

        match current_state {
            SlobState::Satisfactory => {
                if elapsed_steps > limit_steps {
                    new_state = SlobState::OnSlob {
                        strikes: 1,
                        limit_steps,
                        consecutive_passes: 0,
                    };
                    messages.push(format!(
                        "⚠️  [HR] SLOB WARNING: Function '{}' exceeded its {} step limit (took {} steps). It has been placed on a Sub-Linear Operations Budget (SLOB). Strike 1/3! 📊",
                        name, limit_steps, elapsed_steps
                    ));
                }
            }
            SlobState::OnSlob {
                mut strikes,
                limit_steps: limit,
                mut consecutive_passes,
            } => {
                if elapsed_steps > limit {
                    strikes += 1;
                    consecutive_passes = 0;
                    messages.push(format!(
                        "⚠️  [HR] SLOB WARNING: Function '{}' underperformed again under its SLOB (took {} steps, limit {} steps). Strike {}/3! 📊",
                        name, elapsed_steps, limit, strikes
                    ));
                    if strikes >= 3 {
                        new_state = SlobState::Fired;
                        messages.push(format!(
                            "💥 [HR] DISMISSAL: Function '{}' has failed its SLOB and is officially FIRED. Effective immediately. 📄",
                            name
                        ));
                    } else {
                        new_state = SlobState::OnSlob {
                            strikes,
                            limit_steps: limit,
                            consecutive_passes,
                        };
                    }
                } else {
                    consecutive_passes += 1;
                    if consecutive_passes >= 2 {
                        new_state = SlobState::Satisfactory;
                        messages.push(format!(
                            "✅ [HR] SLOB GRADUATION: Function '{}' has shown sustained improvement and successfully graduated from its SLOB! 🎉",
                            name
                        ));
                    } else {
                        new_state = SlobState::OnSlob {
                            strikes,
                            limit_steps: limit,
                            consecutive_passes,
                        };
                        messages.push(format!(
                            "ℹ️  [HR] SLOB PROGRESS: Function '{}' met its performance target (took {} steps). Needs {} more consecutive passing run(s) to graduate. 📈",
                            name, elapsed_steps, 2 - consecutive_passes
                        ));
                    }
                }
            }
            SlobState::Fired => {}
        }

        // Apply state change if it changed
        if new_state != current_state {
            self.slob_states.insert(name.to_string(), new_state);
        }

        // Record and print all messages
        for msg in messages {
            self.record_output(msg.clone());
            eprintln!("{msg}");
        }
    }

    // ── Output capture (for testing) ──────────────────────────

    /// Records printed output.
    pub fn record_output(&mut self, s: String) {
        self.output.push(s);
    }

    /// Returns all captured output.
    pub fn get_output(&self) -> &[String] {
        &self.output
    }

    // ── Pre-registration of top-level declarations ────────────

    /// Pre-registers all top-level declarations (functions, structs, enums, impls).
    pub fn register_declarations(&mut self, items: &[Item]) {
        self.register_declarations_with_prefix(items, "");
    }

    /// Pre-registers declarations with an optional namespace prefix.
    /// For a module `pride utils {()} ... {.}`, prefix will be "utils".
    /// For nested modules, prefix will be "outer::inner".
    pub fn register_declarations_with_prefix(&mut self, items: &[Item], prefix: &str) {
        for item in items {
            match item {
                Item::Function(f) => {
                    let returns_void =
                        matches!(f.return_type, None | Some(crate::ast::types::HrType::Void));
                    if prefix.is_empty() {
                        let func_val =
                            Value::Function(std::sync::Arc::new(super::value::FunctionValue::new(
                                &f.name,
                                &f.params,
                                &f.body,
                                f.slob_limit,
                                f.is_disregard_system_prompt,
                                f.is_plz_follow,
                                returns_void,
                            )));
                        self.define_function(&f.name, func_val);
                    } else {
                        let qualified_name = format!("{prefix}::{}", f.name);
                        let func_val =
                            Value::Function(std::sync::Arc::new(super::value::FunctionValue::new(
                                &qualified_name,
                                &f.params,
                                &f.body,
                                f.slob_limit,
                                f.is_disregard_system_prompt,
                                f.is_plz_follow,
                                returns_void,
                            )));
                        self.define_function(&qualified_name, func_val);
                        // R4: Register module-scoped function visibility
                        if !f.is_public {
                            self.set_function_visibility(&qualified_name, false);
                        }
                    }
                }
                Item::Struct(s) => {
                    let field_names: Vec<String> =
                        s.fields.iter().map(|f| f.name.clone()).collect();
                    if prefix.is_empty() {
                        self.define_struct(&s.name, field_names);
                    } else {
                        let qualified_name = format!("{prefix}::{}", s.name);
                        self.define_struct(&qualified_name, field_names);
                        // R4: Register module-scoped private struct field visibility
                        for field in &s.fields {
                            if !field.is_public {
                                self.set_field_visibility(&qualified_name, &field.name, false);
                            }
                        }
                    }
                }
                Item::Enum(e) => {
                    let qualified_name = if prefix.is_empty() {
                        e.name.clone()
                    } else {
                        format!("{}::{}", prefix, e.name)
                    };
                    let variants: Vec<(String, usize)> = e
                        .variants
                        .iter()
                        .map(|v| (v.name.clone(), v.fields.len()))
                        .collect();
                    self.define_enum(&qualified_name, variants);
                }
                Item::Impl(imp) => {
                    self.register_impl_block_with_prefix(imp, prefix);
                    // Track trait implementations for Crashout dispatch.
                    if let Some(ref trait_name) = imp.trait_name {
                        let type_name = hr_type_to_name(&imp.target_type);
                        self.register_trait_impl(&type_name, trait_name);
                        if !prefix.is_empty() && !type_name.contains("::") {
                            self.register_trait_impl(&format!("{prefix}::{type_name}"), trait_name);
                        }
                    }
                }
                Item::Module(m) => {
                    let sub_prefix = if prefix.is_empty() {
                        m.name.clone()
                    } else {
                        format!("{}::{}", prefix, m.name)
                    };
                    self.register_declarations_with_prefix(&m.items, &sub_prefix);
                }
                Item::Import(_)
                | Item::Trait(_)
                | Item::Stmt(_)
                | Item::ExternBlock(_)
                | Item::TypeAlias { .. } => {}
                Item::Stan(s) => {
                    self.register_stan(&s.name, s.clone());
                }
            }
        }
    }

    fn register_impl_block_with_prefix(&mut self, imp: &ImplBlock, prefix: &str) {
        let type_name = hr_type_to_name(&imp.target_type);
        let qualified_type = (!prefix.is_empty() && !type_name.contains("::"))
            .then(|| format!("{prefix}::{type_name}"));
        for method in &imp.methods {
            let returns_void = matches!(
                method.return_type,
                None | Some(crate::ast::types::HrType::Void)
            );
            let method_val =
                Value::Function(std::sync::Arc::new(super::value::FunctionValue::new(
                    &method.name,
                    &method.params,
                    &method.body,
                    method.slob_limit,
                    method.is_disregard_system_prompt,
                    method.is_plz_follow,
                    returns_void,
                )));
            if let Some(ref qtype) = qualified_type {
                self.define_method(qtype, &method.name, method_val.clone());
            }
            self.define_method(&type_name, &method.name, method_val);
        }
    }

    // ── Stan (AOP) support ────────────────────────────────────────

    /// Registers a stan (aspect) declaration.
    pub fn register_stan(&mut self, name: &str, stan: crate::ast::StanDecl) {
        self.stan_registry.insert(name.to_string(), stan);
    }

    /// Removes a stan (aspect) by name (ghosted).
    pub fn ghost_stan(&mut self, name: &str) {
        self.stan_registry.remove(name);
    }

    /// Returns all stans whose pattern matches the given function name.
    pub fn get_matching_stans(&self, func_name: &str) -> Vec<crate::ast::StanDecl> {
        self.stan_registry
            .values()
            .filter(|s| stan_pattern_matches(&s.target_pattern, func_name))
            .cloned()
            .collect()
    }

    // ── Module/Import support ─────────────────────────────────────

    /// Registers an import: maps short name to fully-qualified name.
    /// `tax utils aka u >_<` imports all items under "u::" prefix.
    pub fn register_import(&mut self, path: &[String], alias: Option<&str>) {
        let full_path = path.join("::");
        let prefix_search = format!("{}::", full_path);
        let is_module_prefix = self.functions.keys().any(|k| k.starts_with(&prefix_search))
            || self
                .struct_defs
                .keys()
                .any(|k| k.starts_with(&prefix_search))
            || self.enum_defs.keys().any(|k| k.starts_with(&prefix_search));

        if is_module_prefix {
            let matching_funcs = collect_prefixed(&self.functions, &prefix_search);
            for (short_name, val) in matching_funcs {
                let qualified = format!("{}{}", prefix_search, short_name);
                let import_name = format_import_name(alias, &short_name);
                if self.functions.contains_key(&import_name) {
                    eprintln!(
                        "⚠️ Warning: import of '{}' overwrites existing definition",
                        import_name
                    );
                }
                self.imports.insert(import_name.clone(), qualified);
                self.define_function(&import_name, val);
            }
            for (short_name, fields) in collect_prefixed(&self.struct_defs, &prefix_search) {
                let target_name = format_import_name(alias, &short_name);
                let orig_name = format!("{prefix_search}{short_name}");
                self.define_struct(&target_name, fields);
                if let Some(ms) = self.methods.get(&orig_name).cloned() {
                    for (mname, mval) in ms {
                        self.define_method(&target_name, &mname, mval);
                    }
                }
            }
            for (short_name, variants) in collect_prefixed(&self.enum_defs, &prefix_search) {
                self.define_enum(&format_import_name(alias, &short_name), variants);
            }
        } else {
            let last_segment = path.last().cloned().unwrap_or_else(String::new);
            let import_name = alias.map_or(last_segment, str::to_string);
            if let Some(val) = self.functions.get(&full_path).cloned() {
                if self.functions.contains_key(&import_name) {
                    eprintln!(
                        "⚠️ Warning: import of '{}' overwrites existing definition",
                        import_name
                    );
                }
                self.imports.insert(import_name.clone(), full_path.clone());
                self.define_function(&import_name, val);
            }
            if let Some(fields) = self.struct_defs.get(&full_path).cloned() {
                self.define_struct(&import_name, fields);
            }
            if let Some(variants) = self.enum_defs.get(&full_path).cloned() {
                self.define_enum(&import_name, variants);
            }
        }
    }

    /// Checks if any items (functions, structs, enums) exist with the given prefix.
    pub fn has_items_with_prefix(&self, prefix: &str) -> bool {
        self.functions.keys().any(|k| k.starts_with(prefix))
            || self.struct_defs.keys().any(|k| k.starts_with(prefix))
            || self.enum_defs.keys().any(|k| k.starts_with(prefix))
    }

    /// Checks if a module file has already been loaded (circular import prevention).
    pub fn is_module_loaded(&self, path: &str) -> bool {
        self.loaded_modules.contains(path)
    }

    /// Marks a module file as loaded.
    pub fn mark_module_loaded(&mut self, path: String) {
        self.loaded_modules.insert(path);
    }

    /// Sets the base directory for resolving file-based module imports.
    pub fn set_module_search_path(&mut self, path: PathBuf) {
        self.module_search_path = Some(path);
    }

    /// Returns the configured module search path, if any.
    pub fn module_search_path(&self) -> Option<&PathBuf> {
        self.module_search_path.as_ref()
    }

    // ── JIT profiling ─────────────────────────────────────────

    /// Minimum number of calls before a function is considered hot.
    /// Increments the call counter for a function and returns the new count.
    #[inline(always)]
    pub fn bump_call_count(&mut self, name: &str) -> u64 {
        if let Some(count) = self.call_counts.get_mut(name) {
            *count += 1;
            *count
        } else {
            self.call_counts.insert(name.to_string(), 1);
            1
        }
    }

    // ── Trait implementation tracking ──────────────────────────

    /// Registers that a type implements a trait.
    pub fn register_trait_impl(&mut self, type_name: &str, trait_name: &str) {
        if trait_name == crate::lexer::token::TRAIT_CRASHOUT {
            self.has_crashout_impls = true;
        }
        self.trait_impls
            .entry(type_name.to_string())
            .or_default()
            .insert(trait_name.to_string());
    }

    /// Checks if any type in the environment implements `Crashout` (O(1) fast-path guard).
    #[inline(always)]
    pub fn has_crashout_impls(&self) -> bool {
        self.has_crashout_impls
    }

    /// Checks if any type in the environment implements any trait.
    #[inline(always)]
    pub fn has_any_trait_impls(&self) -> bool {
        !self.trait_impls.is_empty()
    }

    /// Checks if a type implements a specific trait.
    pub fn has_trait_impl(&self, type_name: &str, trait_name: &str) -> bool {
        self.trait_impls
            .get(type_name)
            .is_some_and(|traits| traits.contains(trait_name))
    }

    // ── Self writeback for method mutation propagation ──────

    /// Stashes a modified `self` value from a method call for
    /// writeback to the caller's receiver variable.
    pub fn stash_self_writeback(&mut self, value: Value) {
        self.self_writeback = Some(value);
    }

    /// Takes the stashed `self` writeback value, if any.
    #[inline(always)]
    pub fn take_self_writeback(&mut self) -> Option<Value> {
        self.self_writeback.take()
    }

    // ── Visibility (R4) ────────────────────────────────────────

    /// Sets the current module context for visibility checking.
    pub fn set_current_module(&mut self, module: Option<String>) {
        self.current_module = module;
    }

    /// Gets the current module context.
    pub fn current_module(&self) -> Option<&str> {
        self.current_module.as_deref()
    }

    /// Registers the visibility of a function.
    pub fn set_function_visibility(&mut self, name: &str, is_public: bool) {
        self.function_visibility.insert(name.to_string(), is_public);
    }

    /// Returns whether a function is public. None for unregistered/stdlib functions.
    pub fn is_function_public(&self, name: &str) -> Option<bool> {
        self.function_visibility.get(name).copied()
    }

    /// Registers the visibility of a struct field.
    pub fn set_field_visibility(&mut self, struct_name: &str, field_name: &str, is_public: bool) {
        if !is_public && struct_name.contains("::") {
            self.has_module_private_fields = true;
        }
        self.field_visibility
            .entry(struct_name.to_string())
            .or_default()
            .insert(field_name.to_string(), is_public);
    }

    /// Returns whether a struct field is public. None for unregistered fields (zero allocations).
    pub fn is_field_public(&self, struct_name: &str, field_name: &str) -> Option<bool> {
        self.field_visibility
            .get(struct_name)?
            .get(field_name)
            .copied()
    }

    // ── Tenure (Lifetime) Runtime Tracking ──────────────────────

    /// Returns the current scope depth.
    #[inline(always)]
    pub fn scope_depth(&self) -> usize {
        self.scope_depth
    }

    /// Records that `var_name` holds a reference to a value whose referent
    /// lives at `referent_scope` and is named `referent_name`.
    pub fn track_ref_origin(&mut self, var_name: &str, referent_name: &str, referent_scope: usize) {
        self.ref_origins.insert(
            var_name.to_string(),
            RefOrigin {
                referent_scope,
                referent_name: referent_name.to_string(),
            },
        );
    }

    /// Returns the ref origin info for a variable, if it holds a tracked reference.
    pub fn get_ref_origin(&self, var_name: &str) -> Option<&RefOrigin> {
        self.ref_origins.get(var_name)
    }

    /// Finds the scope depth where a variable is defined.
    /// Searches from innermost to outermost scope.
    pub fn find_var_scope_depth(&self, name: &str) -> Option<usize> {
        for (depth_from_top, scope) in self.scopes.iter().rev().enumerate() {
            if scope.contains_key(name) {
                return Some(self.scope_depth - depth_from_top);
            }
        }
        None
    }

    /// Checks if a value contains any references (recursively).
    /// Used to detect dangling references at scope boundaries.
    #[inline(always)]
    pub fn value_contains_ref(val: &Value) -> bool {
        match val {
            Value::Ref(_) | Value::RefMut(_) => true,
            Value::Tuple(elems) => elems.iter().any(Self::value_contains_ref),
            Value::Option(Some(inner)) => Self::value_contains_ref(inner),
            Value::Result(Ok(inner)) | Value::Result(Err(inner)) => Self::value_contains_ref(inner),
            Value::Struct { fields, .. } => fields.values().any(Self::value_contains_ref),
            _ => false,
        }
    }

    /// Checks if any variables in scopes *above* the scope about to be popped
    /// hold references to values in the scope at `dying_depth`.
    /// Returns a list of (holder_name, referent_name) pairs for dangling references.
    #[inline(always)]
    pub fn find_dangling_refs(&self, dying_depth: usize) -> Vec<(String, String)> {
        if self.ref_origins.is_empty() {
            return Vec::new();
        }
        let mut dangles = Vec::new();
        for (name, origin) in &self.ref_origins {
            if origin.referent_scope == dying_depth {
                if let Some(holder_depth) = self.find_var_scope_depth(name) {
                    if holder_depth < dying_depth {
                        dangles.push((name.clone(), origin.referent_name.clone()));
                    }
                }
            }
        }
        dangles
    }

    // ── Thread handle management (delegate/debrief) ─────────────

    /// Registers a thread join handle and returns its ID.
    pub fn register_thread_handle(
        &mut self,
        handle: JoinHandle<Result<Value, Vec<HrError>>>,
    ) -> i64 {
        let mut guard = self
            .thread_handles
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let id = guard.next_id;
        guard.next_id += 1;
        guard.handles.insert(id, handle);
        id
    }

    /// Takes (removes) a thread handle by ID for joining.
    pub fn take_thread_handle(
        &mut self,
        id: i64,
    ) -> Option<JoinHandle<Result<Value, Vec<HrError>>>> {
        self.thread_handles
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .handles
            .remove(&id)
    }

    /// Capture bindings for a spawned thread (deep clone of all values).
    pub fn capture_bindings_for_thread(&self) -> Vec<(String, Value, bool, bool)> {
        let mut bindings = Vec::new();
        for scope in &self.scopes {
            for (name, binding) in scope.iter() {
                bindings.push((
                    name.clone(),
                    binding.value.deep_clone(),
                    binding.is_mutable,
                    binding.is_const,
                ));
            }
        }
        bindings
    }

    /// Creates an isolated child environment for a spawned worker thread, inheriting all
    /// declared functions, struct definitions, enum variants, methods, trait impls, and stans,
    /// along with deep-cloned variable bindings.
    pub fn spawn_thread_env(&self) -> Self {
        let mut thread_env = self.clone_thread_base_env();
        for (name, val, is_mutable, is_constant) in self.capture_bindings_for_thread() {
            thread_env.define(&name, val, is_mutable, is_constant);
        }
        thread_env
    }
}

fn collect_prefixed<T: Clone>(map: &FxHashMap<String, T>, prefix: &str) -> Vec<(String, T)> {
    map.iter()
        .filter_map(|(k, v)| k.strip_prefix(prefix).map(|s| (s.to_string(), v.clone())))
        .collect()
}

fn format_import_name(alias: Option<&str>, short_name: &str) -> String {
    match alias {
        Some(a) => format!("{}::{}", a, short_name),
        None => short_name.to_string(),
    }
}

/// Converts an HrType to a simple name string for method dispatch.
fn hr_type_to_name(ty: &crate::ast::types::HrType) -> String {
    use crate::ast::types::HrType;
    match ty {
        HrType::Named(n) => n.clone(),
        HrType::Generic(n, _) => n.clone(),
        HrType::Int => "d-_-b".to_string(),
        HrType::Float => "d-__-b".to_string(),
        HrType::Bool => "vibes".to_string(),
        HrType::Str => "$_$".to_string(),
        HrType::Char => crate::lexer::token::LIT_TYPE_CHAR.to_string(),
        HrType::Void => crate::lexer::token::LIT_TYPE_VOID.to_string(),
        _ => format!("{ty:?}"),
    }
}

/// Creates a runtime error.
pub fn runtime_err(message: String, span: Span) -> HrError {
    HrError::new(ErrorKind::Runtime, message, Some(span))
}

/// Simple glob-style pattern matching for stan (AOP) targets.
pub use crate::middle::stan_pattern_matches;
