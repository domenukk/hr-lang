//! Module visibility tracking, tenure (lifetime) origin tracking, and `side_quest`/`loot`
//! OS thread environment spawning on [`Env`].

use std::thread::JoinHandle;

use super::{Env, RefOrigin};
use crate::{error::HrError, interpreter::value::Value};

impl Env {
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
