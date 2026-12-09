use super::{Value, VarBinding};

/// 1-entry inline cache for warm `Int -> Int` JIT calls (`Cit` Tier-1 or `Llvm` Tier-2).
#[cfg(any(feature = "codegen", feature = "cit-jit"))]
#[derive(Debug)]
pub(crate) struct WarmJitIc {
    pub(crate) name: Box<str>,
    pub(crate) arity: usize,
    pub(crate) callable: crate::jit::JitCallable,
}

#[inline(always)]
pub(crate) const fn value_is_trivial_drop(val: &Value) -> bool {
    matches!(
        val,
        Value::Int(_)
            | Value::Float(_)
            | Value::Bool(_)
            | Value::Char(_)
            | Value::Void
            | Value::NativeHandle(_)
    )
}

/// Contiguous 64-byte cache-line-aligned lexical scope that recycles variable-name `String`
/// allocations across calls and loops and skips O(N) drop scans when `has_heap_values == false`.
#[derive(Debug, Default)]
pub struct Scope {
    pub(crate) entries: Vec<(String, VarBinding)>,
    pub(crate) active_len: usize,
    pub(crate) has_heap_values: bool,
}

impl Clone for Scope {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries[..self.active_len].to_vec(),
            active_len: self.active_len,
            has_heap_values: self.has_heap_values,
        }
    }
}

impl Scope {
    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.active_len == 0
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        self.active_len
    }

    #[inline(always)]
    pub fn contains_key(&self, name: &str) -> bool {
        self.entries[..self.active_len]
            .iter()
            .any(|(k, _)| k == name)
    }

    #[inline(always)]
    pub fn get(&self, name: &str) -> Option<&VarBinding> {
        self.entries[..self.active_len]
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v)
    }

    #[inline(always)]
    pub fn get_mut(&mut self, name: &str) -> Option<&mut VarBinding> {
        self.has_heap_values = true;
        self.entries[..self.active_len]
            .iter_mut()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v)
    }

    #[inline(always)]
    pub fn push_unique(&mut self, name: &str, binding: VarBinding) {
        if !value_is_trivial_drop(&binding.value) {
            self.has_heap_values = true;
        }
        if self.active_len < self.entries.len() {
            let slot = &mut self.entries[self.active_len];
            if slot.0 != name {
                slot.0.clear();
                slot.0.push_str(name);
            }
            slot.1 = binding;
            self.active_len += 1;
        } else {
            self.entries.push((name.to_string(), binding));
            self.active_len += 1;
        }
    }

    #[inline(always)]
    pub fn insert(&mut self, name: &str, binding: VarBinding) {
        if !value_is_trivial_drop(&binding.value) {
            self.has_heap_values = true;
        }
        if let Some((_, existing)) = self.entries[..self.active_len]
            .iter_mut()
            .find(|(k, _)| k == name)
        {
            *existing = binding;
            return;
        }
        self.push_unique(name, binding);
    }

    #[inline(always)]
    pub fn set_first_val(&mut self, val: Value) {
        if !value_is_trivial_drop(&val) {
            self.has_heap_values = true;
        }
        if self.active_len > 0 {
            self.entries[0].1.value = val;
        }
    }

    #[inline(always)]
    pub fn set_first_int(&mut self, n: i64) {
        if self.active_len > 0 {
            self.entries[0].1.value = Value::Int(n);
        }
    }

    #[inline(always)]
    pub fn truncate_active(&mut self, keep: usize) {
        if self.active_len > keep {
            if self.has_heap_values {
                for (_, binding) in &mut self.entries[keep..self.active_len] {
                    if !value_is_trivial_drop(&binding.value) {
                        binding.value = Value::Void;
                    }
                }
            }
            self.active_len = keep;
        }
    }

    #[inline(always)]
    pub fn clear(&mut self) {
        if self.has_heap_values {
            for (_, binding) in &mut self.entries[..self.active_len] {
                if !value_is_trivial_drop(&binding.value) {
                    binding.value = Value::Void;
                }
            }
            self.has_heap_values = false;
        }
        self.active_len = 0;
        if self.entries.len() > 32 {
            self.entries.truncate(32);
        }
    }

    #[inline(always)]
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.entries[..self.active_len].iter().map(|(k, _)| k)
    }

    #[inline(always)]
    pub fn values(&self) -> impl Iterator<Item = &VarBinding> {
        self.entries[..self.active_len].iter().map(|(_, v)| v)
    }

    #[inline(always)]
    pub fn values_rev_skip(&self, skip: usize) -> impl Iterator<Item = &VarBinding> {
        let start = skip.min(self.active_len);
        self.entries[start..self.active_len]
            .iter()
            .rev()
            .map(|(_, v)| v)
    }

    #[inline(always)]
    pub fn iter(&self) -> impl Iterator<Item = (&String, &VarBinding)> {
        self.entries[..self.active_len].iter().map(|(k, v)| (k, v))
    }
}

impl super::Env {
    #[inline(always)]
    pub fn has_callable_vars_flag(&self) -> bool {
        self.has_callable_vars
    }

    #[inline(always)]
    pub fn has_slob_states(&self) -> bool {
        !self.slob_states.is_empty()
    }

    #[inline(always)]
    pub fn can_push_call_fast(&self) -> bool {
        self.call_depth < Self::MAX_INTERP_CALL_DEPTH
    }

    #[inline(always)]
    pub(crate) fn call_depth(&self) -> usize {
        self.call_depth
    }

    /// Pops and recycles the innermost scope in O(1) when no `Crashout` destructors are active.
    #[inline(always)]
    pub fn pop_and_recycle_scope_fast(&mut self) {
        if self.scopes.len() > 1 {
            if let Some(mut popped) = self.scopes.pop() {
                if !self.ref_origins.is_empty() {
                    for name in popped.keys() {
                        self.ref_origins.remove(name);
                    }
                }
                self.scope_depth = self.scope_depth.saturating_sub(1);
                popped.clear();
                if self.scope_pool.len() < 32 {
                    self.scope_pool.push(popped);
                }
            }
        }
    }

    /// Marks a moved `Crashout` struct binding as `Value::Void` so `on_crashout` runs once on the
    /// new owner rather than double-dropping the moved-from slot.
    #[inline(always)]
    pub fn ghost_moved_crashout_var(&mut self, expr: &crate::ast::Expr) {
        if let crate::ast::Expr::Ident { name, .. } = expr {
            self.ghost_moved_crashout_name(name);
        }
    }

    /// Marks a named `Crashout` struct binding as `Value::Void` from innermost scope outward.
    #[inline(always)]
    pub fn ghost_moved_crashout_name(&mut self, name: &str) {
        if !self.has_crashout_impls() {
            return;
        }
        let is_crashout = self.get_binding(name).is_some_and(|b| match &b.value {
            Value::Struct { name: sname, .. } => {
                self.has_trait_impl(sname, crate::lexer::token::TRAIT_CRASHOUT)
            }
            _ => false,
        });
        if !is_crashout {
            return;
        }
        for scope in self.scopes.iter_mut().rev() {
            if let Some(binding) = scope.get_mut(name) {
                binding.value = Value::Void;
                return;
            }
        }
    }

    /// Fast reset of a `for`-loop scope to keep only the loop induction variable at index 0
    /// and update its value in-place with zero `String` allocations.
    #[inline(always)]
    pub fn reset_for_loop_scope(&mut self, item: Value) {
        if let Some(scope) = self.scopes.last_mut() {
            if scope.len() > 1 {
                if !self.ref_origins.is_empty() {
                    for (name, _) in &scope.entries[1..scope.active_len] {
                        self.ref_origins.remove(name);
                    }
                }
                scope.truncate_active(1);
            }
            scope.set_first_val(item);
        }
    }

    /// Direct O(1) integer induction variable update when the `for`-loop body declares no locals.
    #[inline(always)]
    pub fn set_for_loop_int_fast(&mut self, n: i64) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.set_first_int(n);
        }
    }

    /// Fast in-place assignment of `Value::Int(new_int)` to `self.fields[field]` on the innermost method scope.
    #[inline(always)]
    pub fn try_set_self_int_field(&mut self, field: &str, new_int: i64) -> bool {
        if let Some(top) = self.scopes.last_mut() {
            if top.active_len > 0 && top.entries[0].0 == "self" {
                let binding = &mut top.entries[0].1;
                if binding.is_const || !binding.is_mutable {
                    return false;
                }
                if let Value::Struct { fields, .. } = &mut binding.value {
                    if let Some(slot) = fields.get_mut(field) {
                        *slot = Value::Int(new_int);
                    } else {
                        fields.insert(field.to_string(), Value::Int(new_int));
                    }
                    return true;
                }
            }
        }
        false
    }

    /// Updates a mutable struct variable's field in-place in a single scope lookup without
    /// allocating `RefTarget`, `Projection`, or cloning field-name `String` keys when the field
    /// already exists.
    #[inline]
    pub fn try_set_struct_field_in_place(
        &mut self,
        var_name: &str,
        field: &str,
        val: Value,
        span: crate::span::Span,
    ) -> Result<bool, Vec<crate::error::HrError>> {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(binding) = scope.get_mut(var_name) {
                if !matches!(binding.value, Value::Struct { .. }) {
                    return Ok(false);
                }
                if binding.is_const {
                    return Err(vec![super::runtime_err(
                        format!(
                            "💥 '{var_name}' is og (constant). Can't change what's set in stone! 💎"
                        ),
                        span,
                    )]);
                }
                if !binding.is_mutable {
                    return Err(vec![super::runtime_err(
                        format!(
                            "💥 '{var_name}' is fr (immutable) — can't reassign its fields. Commit to your choices! 🧊"
                        ),
                        span,
                    )]);
                }
                if let Value::Struct { fields, .. } = &mut binding.value {
                    if let Some(slot) = fields.get_mut(field) {
                        *slot = val;
                    } else {
                        fields.insert(field.to_string(), val);
                    }
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Stashes the current method scope's `self` value for caller writeback, moving it out of the
    /// dying scope without cloning `Struct` `FxHashMap`s when no `Crashout` trait impls exist.
    #[inline(always)]
    pub fn capture_self_writeback(&mut self) {
        let can_move = !self.has_crashout_impls();
        if let Some(scope) = self.scopes.last_mut() {
            if scope.active_len > 0 && scope.entries[0].0 == "self" {
                let val = if can_move {
                    std::mem::replace(&mut scope.entries[0].1.value, Value::Void)
                } else {
                    scope.entries[0].1.value.clone()
                };
                self.self_writeback = Some(val);
                return;
            }
            if let Some(binding) = scope.get_mut("self") {
                let val = if can_move {
                    std::mem::replace(&mut binding.value, Value::Void)
                } else {
                    binding.value.clone()
                };
                self.self_writeback = Some(val);
                return;
            }
        }
        if let Some(binding) = self.get_binding("self") {
            let val = binding.value.clone();
            self.self_writeback = Some(val);
        }
    }

    /// Appends `rhs` onto an existing mutable `Value::Str` variable `name` in-place when possible.
    #[inline(always)]
    pub fn try_concat_assign_in_place(
        &mut self,
        name: &str,
        rhs: &Value,
        assign_span: crate::span::Span,
    ) -> Option<crate::error::HrResult<()>> {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(binding) = scope.get_mut(name) {
                if binding.is_const {
                    return Some(Err(vec![super::runtime_err(
                        format!(
                            "💥 '{name}' is og (constant). Can't change what's set in stone! 💎"
                        ),
                        assign_span,
                    )]));
                }
                if !binding.is_mutable {
                    return Some(Err(vec![super::runtime_err(
                        format!(
                            "💥 '{name}' is fr (immutable) — can't reassign it. Commit to your choices! 🧊"
                        ),
                        assign_span,
                    )]));
                }
                if let Value::Str(ref mut s) = binding.value {
                    match rhs {
                        Value::Str(r) => {
                            s.push_str(r);
                            return Some(Ok(()));
                        }
                        Value::Char(c) => {
                            s.push(*c);
                            return Some(Ok(()));
                        }
                        _ => return None,
                    }
                }
                return None;
            }
        }
        None
    }

    /// Overwrites an existing mutable `Value::Int` variable in-place without marking `has_heap_values`.
    #[inline(always)]
    pub fn try_set_int_in_place(
        &mut self,
        name: &str,
        new_int: i64,
        assign_span: crate::span::Span,
    ) -> Option<crate::error::HrResult<()>> {
        for scope in self.scopes.iter_mut().rev() {
            if let Some((_, binding)) = scope.entries[..scope.active_len]
                .iter_mut()
                .find(|(k, _)| k == name)
            {
                if binding.is_const {
                    return Some(Err(vec![super::runtime_err(
                        format!(
                            "💥 '{name}' is og (constant). Can't change what's set in stone! 💎"
                        ),
                        assign_span,
                    )]));
                }
                if !binding.is_mutable {
                    return Some(Err(vec![super::runtime_err(
                        format!(
                            "💥 '{name}' is fr (immutable) — can't reassign it. Commit to your choices! 🧊"
                        ),
                        assign_span,
                    )]));
                }
                if let Value::Int(ref mut slot) = binding.value {
                    *slot = new_int;
                    return Some(Ok(()));
                }
                binding.value = Value::Int(new_int);
                return Some(Ok(()));
            }
        }
        None
    }

    /// Performs in-place checked integer arithmetic or bitwise compound assignment on an existing
    /// mutable variable (`+_+`, `-_-`, `*_*`, `^>`, `&>`, `|>`, `<<>`, `<>>`).
    #[inline(always)]
    pub fn try_int_arith_assign_in_place(
        &mut self,
        name: &str,
        op: crate::ast::BinOp,
        r_int: i64,
        assign_span: crate::span::Span,
        op_span: crate::span::Span,
    ) -> Option<crate::error::HrResult<()>> {
        for scope in self.scopes.iter_mut().rev() {
            if let Some((_, binding)) = scope.entries[..scope.active_len]
                .iter_mut()
                .find(|(k, _)| k == name)
            {
                if binding.is_const {
                    return Some(Err(vec![super::runtime_err(
                        format!(
                            "💥 '{name}' is og (constant). Can't change what's set in stone! 💎"
                        ),
                        assign_span,
                    )]));
                }
                if !binding.is_mutable {
                    return Some(Err(vec![super::runtime_err(
                        format!(
                            "💥 '{name}' is fr (immutable) — can't reassign it. Commit to your choices! 🧊"
                        ),
                        assign_span,
                    )]));
                }
                if let Value::Int(ref mut l_int) = binding.value {
                    match op {
                        crate::ast::BinOp::Add => match l_int.checked_add(r_int) {
                            Some(new_val) => {
                                *l_int = new_val;
                                return Some(Ok(()));
                            }
                            None => {
                                return Some(Err(vec![super::runtime_err(
                                    "💥 Integer overflow during addition! HR is auditing your ambition. 📈"
                                        .to_string(),
                                    op_span,
                                )]));
                            }
                        },
                        crate::ast::BinOp::Sub => match l_int.checked_sub(r_int) {
                            Some(new_val) => {
                                *l_int = new_val;
                                return Some(Ok(()));
                            }
                            None => {
                                return Some(Err(vec![super::runtime_err(
                                    "💥 Integer overflow during subtraction! HR is auditing your ambition. 📈"
                                        .to_string(),
                                    op_span,
                                )]));
                            }
                        },
                        crate::ast::BinOp::Mul => match l_int.checked_mul(r_int) {
                            Some(new_val) => {
                                *l_int = new_val;
                                return Some(Ok(()));
                            }
                            None => {
                                return Some(Err(vec![super::runtime_err(
                                    "💥 Integer overflow during multiplication! HR is auditing your ambition. 📈"
                                        .to_string(),
                                    op_span,
                                )]));
                            }
                        },
                        crate::ast::BinOp::BitXor => {
                            *l_int ^= r_int;
                            return Some(Ok(()));
                        }
                        crate::ast::BinOp::BitAnd => {
                            *l_int &= r_int;
                            return Some(Ok(()));
                        }
                        crate::ast::BinOp::BitOr => {
                            *l_int |= r_int;
                            return Some(Ok(()));
                        }
                        crate::ast::BinOp::Shl => {
                            if !(0..=crate::interpreter::MAX_SHIFT_AMOUNT).contains(&r_int) {
                                return Some(Err(vec![super::runtime_err(
                                    "💥 Shift amount out of range (0..=63). Don't shift reality that hard! 🔢"
                                        .to_string(),
                                    op_span,
                                )]));
                            }
                            *l_int = l_int.wrapping_shl(r_int as u32);
                            return Some(Ok(()));
                        }
                        crate::ast::BinOp::Shr => {
                            if !(0..=crate::interpreter::MAX_SHIFT_AMOUNT).contains(&r_int) {
                                return Some(Err(vec![super::runtime_err(
                                    "💥 Shift amount out of range (0..=63). Don't shift reality that hard! 🔢"
                                        .to_string(),
                                    op_span,
                                )]));
                            }
                            *l_int >>= r_int;
                            return Some(Ok(()));
                        }
                        _ => return None,
                    }
                }
                return None;
            }
        }
        None
    }

    /// Binds a function parameter into a freshly pushed scope without scanning existing entries.
    #[inline(always)]
    pub fn define_param(&mut self, name: &str, value: Value, is_mutable: bool) {
        if matches!(value, Value::Function(_) | Value::Closure(_)) {
            self.has_callable_vars = true;
            self.invalidate_call_caches();
        }
        let binding = VarBinding {
            value,
            is_mutable,
            is_const: false,
        };
        if let Some(scope) = self.scopes.last_mut() {
            scope.push_unique(name, binding);
        }
    }

    /// Fast lookup of an integer variable without cloning `Value`.
    #[inline(always)]
    pub fn get_int(&self, name: &str) -> Option<i64> {
        for scope in self.scopes.iter().rev() {
            if let Some(binding) = scope.get(name) {
                return match binding.value {
                    Value::Int(n) => Some(n),
                    _ => None,
                };
            }
        }
        None
    }

    /// Fast lookup of an integer struct field (`obj's field` or `my field`) without cloning `Value::Struct`.
    #[inline(always)]
    pub fn get_int_struct_field(&self, var_opt: Option<&str>, field: &str) -> Option<i64> {
        if self.has_module_private_fields {
            return None;
        }
        if let Some(var_name) = var_opt {
            for scope in self.scopes.iter().rev() {
                if let Some(binding) = scope.get(var_name) {
                    return match &binding.value {
                        Value::Struct { fields, .. } => match fields.get(field) {
                            Some(Value::Int(n)) => Some(*n),
                            _ => None,
                        },
                        _ => None,
                    };
                }
            }
            None
        } else {
            if let Some(top) = self.scopes.last() {
                if top.active_len > 0 && top.entries[0].0 == "self" {
                    if let Value::Struct { fields, .. } = &top.entries[0].1.value {
                        if let Some(Value::Int(n)) = fields.get(field) {
                            return Some(*n);
                        }
                    }
                    return None;
                }
            }
            self.get_int_struct_field(Some("self"), field)
                .or_else(|| self.get_int_struct_field(Some("me"), field))
        }
    }

    /// Takes a mutable struct out of `Scope` for an isolated method call with zero `FxHashMap` clones.
    #[inline]
    pub fn try_take_isolated_struct_method(
        &mut self,
        var_name: &str,
        method: &str,
    ) -> Option<(
        Value,
        std::sync::Arc<crate::interpreter::value::FunctionValue>,
        usize,
    )> {
        if self.has_crashout_impls() {
            return None;
        }
        let mut found_depth = None;
        let mut func_arc = None;
        for (depth, scope) in self.scopes.iter().enumerate().rev() {
            if let Some(binding) = scope.get(var_name) {
                if !binding.is_mutable || binding.is_const {
                    return None;
                }
                let Value::Struct { name: sname, .. } = &binding.value else {
                    return None;
                };
                let Some(Value::Function(f)) = self.methods.get(sname).and_then(|m| m.get(method))
                else {
                    return None;
                };
                if !f.is_isolated_self_method {
                    return None;
                }
                found_depth = Some(depth);
                func_arc = Some(std::sync::Arc::clone(f));
                break;
            }
        }
        let depth = found_depth?;
        let f = func_arc?;
        let binding = self.scopes[depth].get_mut(var_name)?;
        let taken = std::mem::replace(&mut binding.value, Value::Void);
        Some((taken, f, depth))
    }

    #[inline(always)]
    pub fn restore_isolated_struct_method(&mut self, depth: usize, var_name: &str, val: Value) {
        if let Some(binding) = self.scopes[depth].get_mut(var_name) {
            binding.value = val;
        }
    }

    /// Returns true if any `impl` (`lock_in`) methods are registered in the environment.
    #[inline(always)]
    pub fn has_methods(&self) -> bool {
        !self.methods.is_empty()
    }

    /// Looks up `{cur_mod}::{name}` in the exact current module before falling back to top-level scope,
    /// matching native LLVM and GCC module name resolution.
    pub(crate) fn lookup_module_scoped_fn(&self, name: &str) -> Option<&Value> {
        let cur_mod = self.current_module.as_deref()?;
        if name.contains("::") {
            return None;
        }
        let qualified = format!("{cur_mod}::{name}");
        self.functions.get(&qualified)
    }

    /// Resolves a direct global function call using a 1-entry inline cache before hitting `functions`,
    /// always preferring intra-module `{current_module}::{name}` bindings when inside a module.
    #[inline(always)]
    pub(crate) fn get_global_fn_cached(
        &mut self,
        name: &str,
    ) -> Option<std::sync::Arc<crate::interpreter::value::FunctionValue>> {
        if self.has_callable_vars {
            return None;
        }
        if self.current_module.is_some() {
            if let Some(Value::Function(mod_fn)) = self.lookup_module_scoped_fn(name) {
                return Some(std::sync::Arc::clone(mod_fn));
            }
        }
        if let Some(ref cached) = self.last_callee {
            if cached.name.as_ref() == name {
                return Some(std::sync::Arc::clone(cached));
            }
        }
        let val = self.functions.get(name).or_else(|| {
            if self.imports.is_empty() {
                None
            } else {
                self.imports.get(name).and_then(|q| self.functions.get(q))
            }
        })?;
        let Value::Function(f) = val else {
            return None;
        };
        let cloned = std::sync::Arc::clone(f);
        if !f.has_module_prefix {
            self.last_callee = Some(std::sync::Arc::clone(&cloned));
        }
        Some(cloned)
    }

    #[inline]
    pub(crate) fn resolve_self_int_method(
        &self,
        var_name: &str,
        method: &str,
        extra_arity: usize,
    ) -> Option<(
        usize,
        usize,
        std::sync::Arc<crate::interpreter::value::FunctionValue>,
    )> {
        if self.has_module_private_fields || self.methods.is_empty() {
            return None;
        }
        for (depth, scope) in self.scopes.iter().enumerate().rev() {
            if let Some(entry_idx) = scope.entries[..scope.active_len]
                .iter()
                .position(|(k, _)| k == var_name)
            {
                let binding = &scope.entries[entry_idx].1;
                if !binding.is_mutable || binding.is_const {
                    return None;
                }
                let Value::Struct { name: sname, .. } = &binding.value else {
                    return None;
                };
                let Value::Function(f) = self.methods.get(sname)?.get(method)? else {
                    return None;
                };
                let ir = f.self_int_ir()?;
                if usize::from(ir.extra_params) != extra_arity {
                    return None;
                }
                return Some((depth, entry_idx, std::sync::Arc::clone(f)));
            }
        }
        None
    }

    #[inline]
    pub(crate) fn load_self_int_regs(
        &self,
        scope_idx: usize,
        entry_idx: usize,
        field_names: &[Box<str>],
    ) -> Option<[i64; 8]> {
        let Value::Struct { fields, .. } = &self.scopes[scope_idx].entries[entry_idx].1.value
        else {
            return None;
        };
        let mut out = [0i64; 8];
        for (idx, fname) in field_names.iter().enumerate() {
            match fields.get(fname.as_ref()) {
                Some(Value::Int(v)) => out[idx] = *v,
                _ => return None,
            }
        }
        Some(out)
    }

    #[inline]
    pub(crate) fn store_self_int_regs(
        &mut self,
        scope_idx: usize,
        entry_idx: usize,
        field_names: &[Box<str>],
        mut written_mask: u8,
        self_regs: &[i64; 8],
    ) {
        if let Value::Struct { fields, .. } = &mut self.scopes[scope_idx].entries[entry_idx].1.value
        {
            while written_mask != 0 {
                let idx = written_mask.trailing_zeros() as usize;
                written_mask &= written_mask - 1;
                if let Some(slot) = fields.get_mut(field_names[idx].as_ref()) {
                    *slot = Value::Int(self_regs[idx]);
                }
            }
        }
    }

    /// Executes an isolated integer struct method directly against the receiver's `fields` map.
    #[inline]
    pub(crate) fn try_call_self_int_method_in_place(
        &mut self,
        var_name: &str,
        method: &str,
        args: &[i64],
        span: crate::span::Span,
    ) -> Option<Result<i64, crate::interpreter::EvalError>> {
        let (depth, entry_idx, fn_arc) =
            self.resolve_self_int_method(var_name, method, args.len())?;
        let mut taken_fields = {
            let Value::Struct { fields, .. } = &mut self.scopes[depth].entries[entry_idx].1.value
            else {
                return None;
            };
            std::mem::take(fields)
        };
        let res = crate::interpreter::fast_int::try_exec_self_int_method(
            self,
            &fn_arc,
            &mut taken_fields,
            args,
            span,
        );
        if let Value::Struct { fields, .. } = &mut self.scopes[depth].entries[entry_idx].1.value {
            *fields = taken_fields;
        }
        res
    }

    #[inline(always)]
    pub(crate) fn resolve_int_slot(&self, name: &str) -> Option<(usize, usize, bool)> {
        for (s_idx, scope) in self.scopes.iter().enumerate().rev() {
            if let Some(e_idx) = scope.entries[..scope.active_len]
                .iter()
                .position(|(k, _)| k == name)
            {
                let b = &scope.entries[e_idx].1;
                if matches!(b.value, Value::Int(_)) {
                    return Some((s_idx, e_idx, b.is_mutable && !b.is_const));
                }
                return None;
            }
        }
        None
    }

    #[inline(always)]
    pub(crate) fn is_slot_mutable_int(&self, scope_idx: usize, entry_idx: usize) -> bool {
        let b = &self.scopes[scope_idx].entries[entry_idx].1;
        b.is_mutable && !b.is_const && matches!(b.value, Value::Int(_))
    }

    #[inline(always)]
    pub(crate) fn read_int_at_slot(&self, scope_idx: usize, entry_idx: usize) -> Option<i64> {
        match self.scopes[scope_idx].entries[entry_idx].1.value {
            Value::Int(n) => Some(n),
            _ => None,
        }
    }

    #[inline(always)]
    pub(crate) fn write_int_at_slot(&mut self, scope_idx: usize, entry_idx: usize, val: i64) {
        self.scopes[scope_idx].entries[entry_idx].1.value = Value::Int(val);
    }

    /// Resolves an enum variant path (`[EnumName, VariantName]` or unqualified `[VariantName]`),
    /// returning `(enum_name, variant_name, arity)`.
    pub fn find_enum_variant(&self, segments: &[String]) -> Option<(String, String, usize)> {
        if self.enum_defs.is_empty() {
            return None;
        }
        if segments.len() >= 2 {
            let enum_name = segments[..segments.len() - 1].join("::");
            let variant_name = &segments[segments.len() - 1];
            let variants = self.enum_defs.get(&enum_name)?;
            let (_, arity) = variants.iter().find(|(v, _)| v == variant_name)?;
            Some((enum_name, variant_name.clone(), *arity))
        } else if segments.len() == 1 {
            let variant_name = &segments[0];
            for (enum_name, variants) in &self.enum_defs {
                if let Some((_, arity)) = variants.iter().find(|(v, _)| v == variant_name) {
                    return Some((enum_name.clone(), variant_name.clone(), *arity));
                }
            }
            None
        } else {
            None
        }
    }

    #[inline(always)]
    pub(crate) fn is_crashout_value(&self, val: &Value) -> bool {
        if !self.has_crashout_impls() {
            return false;
        }
        matches!(
            val,
            Value::Struct { name: sname, .. }
                if self.has_trait_impl(sname, crate::lexer::token::TRAIT_CRASHOUT)
        )
    }

    pub(super) fn clone_thread_base_env(&self) -> Self {
        Self {
            scopes: vec![Scope::default()],
            has_callable_vars: self.has_callable_vars,
            functions: self.functions.clone(),
            struct_defs: self.struct_defs.clone(),
            enum_defs: self.enum_defs.clone(),
            methods: self.methods.clone(),
            output: Vec::new(),
            imports: self.imports.clone(),
            loaded_modules: self.loaded_modules.clone(),
            module_search_path: self.module_search_path.clone(),
            call_counts: rustc_hash::FxHashMap::default(),
            trait_impls: self.trait_impls.clone(),
            in_crashout: false,
            self_writeback: None,
            current_module: self.current_module.clone(),
            function_visibility: self.function_visibility.clone(),
            field_visibility: self.field_visibility.clone(),
            scope_pool: Vec::new(),
            scope_depth: 0,
            ref_origins: rustc_hash::FxHashMap::default(),
            slob_states: self.slob_states.clone(),
            step_count: 0,
            call_depth: 0,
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

    /// Creates an isolated child environment for a `side_quest` body:
    /// - Seeds root `scopes[0]` with non-`Crashout` top-level bindings (e.g. `og` constants).
    /// - Pushes a dedicated worker scope containing only the free variables referenced by `body`.
    /// - Moves any captured live `Crashout` struct out of `self` (ghosting the parent slot to
    ///   `Value::Void`) into the worker scope so `on_crashout` runs once on worker exit and never
    ///   on uncaptured outer `Crashout` values.
    pub fn spawn_thread_env_for_body(&mut self, free_vars: &[String]) -> Self {
        let mut thread_env = self.clone_thread_base_env();
        if let Some(global_scope) = self.scopes.first() {
            for (name, binding) in global_scope.iter() {
                if !self.is_crashout_value(&binding.value) {
                    thread_env.define(
                        name,
                        binding.value.deep_clone(),
                        binding.is_mutable,
                        binding.is_const,
                    );
                }
            }
        }
        thread_env.push_scope();
        for name in free_vars {
            let is_crashout = self
                .get_binding(name)
                .is_some_and(|b| self.is_crashout_value(&b.value));
            let mut captured = None;
            for scope in self.scopes.iter_mut().rev() {
                if let Some(binding) = scope.get_mut(name) {
                    let val = if is_crashout {
                        std::mem::replace(&mut binding.value, Value::Void)
                    } else {
                        binding.value.deep_clone()
                    };
                    captured = Some((val, binding.is_mutable, binding.is_const));
                    break;
                }
            }
            if let Some((val, is_mutable, is_const)) = captured {
                thread_env.define(name, val, is_mutable, is_const);
            }
        }
        thread_env
    }
}
