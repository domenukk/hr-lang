//! Scoped binding undo-log and dynamic ownership (`baggage_flag`) transfer helpers for LLVM codegen.

use super::*;

impl<'ctx> Codegen<'ctx> {
    /// Pushes an empty lexical scope and shadow-binding undo log frame.
    #[inline]
    pub(crate) fn push_scope(&mut self) {
        self.scope_stack.push(Vec::new());
        self.shadow_stack.push(Vec::new());
    }

    /// Inserts or shadows a local variable in the active scope, recording its previous binding.
    pub(crate) fn record_scoped_binding(
        &mut self,
        name: String,
        ptr: PointerValue<'ctx>,
        llvm_ty: BasicTypeEnum<'ctx>,
        hr_ty: Option<HrType>,
        ownership: crate::consent::env::OwnershipState,
        push_cleanup: bool,
    ) {
        let prev_var = self.variables.insert(name.clone(), ptr);
        let prev_var_ty = self.var_types.insert(name.clone(), llvm_ty);
        let prev_baggage = self.baggage_flags.remove(&name);
        let prev_ownership = self.static_ownership.insert(name.clone(), ownership);
        let prev_hr_ty = match hr_ty {
            Some(ht) => self.var_hr_types.insert(name.clone(), ht),
            None => self.var_hr_types.remove(&name),
        };
        if let Some(log) = self.shadow_stack.last_mut() {
            log.push(SavedLlvmBinding {
                name: name.clone(),
                prev_var,
                prev_var_ty,
                prev_baggage,
                prev_ownership,
                prev_hr_ty,
            });
        }
        if push_cleanup {
            if let Some(scope) = self.scope_stack.last_mut() {
                scope.push(name);
            }
        }
    }

    /// Unwinds the innermost shadow-binding undo log in reverse declaration order.
    pub(crate) fn pop_and_unwind_shadows(&mut self) {
        let Some(saved) = self.shadow_stack.pop() else {
            return;
        };
        for entry in saved.into_iter().rev() {
            match entry.prev_var {
                Some(ptr) => {
                    self.variables.insert(entry.name.clone(), ptr);
                }
                None => {
                    self.variables.remove(&entry.name);
                }
            }
            match entry.prev_var_ty {
                Some(ty) => {
                    self.var_types.insert(entry.name.clone(), ty);
                }
                None => {
                    self.var_types.remove(&entry.name);
                }
            }
            match entry.prev_baggage {
                Some(flag) => {
                    self.baggage_flags.insert(entry.name.clone(), flag);
                }
                None => {
                    self.baggage_flags.remove(&entry.name);
                }
            }
            match entry.prev_ownership {
                Some(own) => {
                    self.static_ownership.insert(entry.name.clone(), own);
                }
                None => {
                    self.static_ownership.remove(&entry.name);
                }
            }
            match entry.prev_hr_ty {
                Some(hty) => {
                    self.var_hr_types.insert(entry.name, hty);
                }
                None => {
                    self.var_hr_types.remove(&entry.name);
                }
            }
        }
    }

    /// Reconciles `static_ownership` after a 0-or-more-iteration loop (`While`/`For`):
    /// preserves any pre-loop `Owned` state for variables without a `baggage_flag` so a
    /// 0-iteration loop never suppresses scope-exit cleanup.
    pub(crate) fn restore_zero_iter_ownership(
        &mut self,
        pre_loop: &HashMap<String, crate::consent::env::OwnershipState>,
    ) {
        for (name, pre_state) in pre_loop {
            if !self.baggage_flags.contains_key(name) && self.variables.contains_key(name) {
                self.static_ownership
                    .insert(name.clone(), pre_state.clone());
            }
        }
    }

    /// Loads `src`'s dynamic ownership bit if `src` is a local `Ident` with a `baggage_flag`.
    pub(crate) fn load_source_baggage_flag(
        &self,
        expr: &Expr,
    ) -> Result<Option<inkwell::values::IntValue<'ctx>>, Vec<HrError>> {
        let Expr::Ident { name, .. } = expr else {
            return Ok(None);
        };
        let resolved = self.resolve_var_name(name);
        let Some(&src_flag_ptr) = self.baggage_flags.get(&resolved) else {
            return Ok(None);
        };
        let flag = self
            .builder
            .build_load(self.context.bool_type(), src_flag_ptr, "src_baggage")
            .map_err(|e| codegen_errors(format!("load source baggage flag failed: {e}")))?
            .into_int_value();
        Ok(Some(flag))
    }

    /// Consumes a `$_$` local variable into a guaranteed heap-owned `CString` pointer.
    ///
    /// When the variable carries a dynamic `baggage_flag`, emits a runtime branch:
    /// - `flag != 0`: transfers the owned `CString` directly and stores `flag = 0`.
    /// - `flag == 0`: duplicates the borrowed/static `.rodata` string via `hr_str_dup`.
    pub(crate) fn consume_ident_str_as_owned(
        &mut self,
        name: &str,
        raw_val: BasicValueEnum<'ctx>,
        function: FunctionValue<'ctx>,
    ) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
        let resolved = self.resolve_var_name(name);
        let ptr_val = super::expr::coerce_to_ptr(self, raw_val)?.into_pointer_value();
        let Some(dup_fn) = self.module.get_function("hr_str_dup") else {
            self.static_ownership.insert(
                resolved.clone(),
                crate::consent::env::OwnershipState::Ghosted,
            );
            if let Some(&flag_ptr) = self.baggage_flags.get(&resolved) {
                let zero = self.context.bool_type().const_int(0, false);
                self.builder
                    .build_store(flag_ptr, zero)
                    .map_err(|e| codegen_errors(format!("clear str baggage failed: {e}")))?;
            }
            return Ok(ptr_val.into());
        };

        if let Some(&flag_ptr) = self.baggage_flags.get(&resolved) {
            let bool_ty = self.context.bool_type();
            let flag_val = self
                .builder
                .build_load(bool_ty, flag_ptr, "str_baggage_chk")
                .map_err(|e| codegen_errors(format!("load str baggage flag failed: {e}")))?
                .into_int_value();
            let take_bb = self.context.append_basic_block(function, "str_take_owned");
            let dup_bb = self
                .context
                .append_basic_block(function, "str_dup_borrowed");
            let merge_bb = self.context.append_basic_block(function, "str_take_merge");

            self.builder
                .build_conditional_branch(flag_val, take_bb, dup_bb)
                .map_err(|e| codegen_errors(format!("str baggage cond_br failed: {e}")))?;

            self.builder.position_at_end(take_bb);
            self.builder
                .build_store(flag_ptr, bool_ty.const_int(0, false))
                .map_err(|e| codegen_errors(format!("clear str baggage flag failed: {e}")))?;
            self.builder
                .build_unconditional_branch(merge_bb)
                .map_err(|e| codegen_errors(format!("str take br failed: {e}")))?;

            self.builder.position_at_end(dup_bb);
            let dup_call = self
                .builder
                .build_call(dup_fn, &[ptr_val.into()], "baggage_str_dup")
                .map_err(|e| codegen_errors(format!("hr_str_dup call failed: {e}")))?;
            let dup_ptr = dup_call
                .try_as_basic_value()
                .basic()
                .map_or(ptr_val, |v| v.into_pointer_value());
            self.builder
                .build_unconditional_branch(merge_bb)
                .map_err(|e| codegen_errors(format!("str dup br failed: {e}")))?;

            self.builder.position_at_end(merge_bb);
            let ptr_ty = self.context.ptr_type(AddressSpace::default());
            let phi = self
                .builder
                .build_phi(ptr_ty, "owned_str_res")
                .map_err(|e| codegen_errors(format!("owned str phi failed: {e}")))?;
            phi.add_incoming(&[(&ptr_val, take_bb), (&dup_ptr, dup_bb)]);
            self.static_ownership
                .insert(resolved, crate::consent::env::OwnershipState::Ghosted);
            return Ok(phi.as_basic_value());
        }

        let is_owned_local = self.variables.contains_key(&resolved)
            && self.static_ownership.get(&resolved)
                == Some(&crate::consent::env::OwnershipState::Owned);
        if is_owned_local {
            self.static_ownership
                .insert(resolved, crate::consent::env::OwnershipState::Ghosted);
            return Ok(ptr_val.into());
        }

        let dup_call = self
            .builder
            .build_call(dup_fn, &[ptr_val.into()], "borrowed_str_dup")
            .map_err(|e| codegen_errors(format!("hr_str_dup failed: {e}")))?;
        Ok(dup_call
            .try_as_basic_value()
            .basic()
            .unwrap_or_else(|| ptr_val.into()))
    }

    /// Consumes an `Array`/`HashMap` handle local into a guaranteed owned handle, respecting `baggage_flag`.
    pub(crate) fn consume_ident_handle_as_owned(
        &mut self,
        name: &str,
        raw_val: BasicValueEnum<'ctx>,
        function: FunctionValue<'ctx>,
    ) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
        let resolved = self.resolve_var_name(name);
        if !raw_val.is_int_value() {
            return Ok(raw_val);
        }
        let handle_iv = raw_val.into_int_value();
        let Some(clone_fn) = self.module.get_function("hr_clone") else {
            self.static_ownership
                .insert(resolved, crate::consent::env::OwnershipState::Ghosted);
            return Ok(raw_val);
        };
        if let Some(&flag_ptr) = self.baggage_flags.get(&resolved) {
            let bool_ty = self.context.bool_type();
            let flag_val = self
                .builder
                .build_load(bool_ty, flag_ptr, "hdl_baggage_chk")
                .map_err(|e| codegen_errors(format!("load handle baggage failed: {e}")))?
                .into_int_value();
            let take_bb = self.context.append_basic_block(function, "hdl_take_owned");
            let clone_bb = self
                .context
                .append_basic_block(function, "hdl_clone_borrowed");
            let merge_bb = self.context.append_basic_block(function, "hdl_take_merge");

            self.builder
                .build_conditional_branch(flag_val, take_bb, clone_bb)
                .map_err(|e| codegen_errors(format!("hdl cond_br failed: {e}")))?;

            self.builder.position_at_end(take_bb);
            self.builder
                .build_store(flag_ptr, bool_ty.const_int(0, false))
                .map_err(|e| codegen_errors(format!("clear hdl baggage failed: {e}")))?;
            self.builder
                .build_unconditional_branch(merge_bb)
                .map_err(|e| codegen_errors(format!("hdl take br failed: {e}")))?;

            self.builder.position_at_end(clone_bb);
            let cloned_call = self
                .builder
                .build_call(clone_fn, &[handle_iv.into()], "baggage_hdl_clone")
                .map_err(|e| codegen_errors(format!("hr_clone failed: {e}")))?;
            let cloned_iv = cloned_call
                .try_as_basic_value()
                .basic()
                .map_or(handle_iv, |v| v.into_int_value());
            self.builder
                .build_unconditional_branch(merge_bb)
                .map_err(|e| codegen_errors(format!("hdl clone br failed: {e}")))?;

            self.builder.position_at_end(merge_bb);
            let phi = self
                .builder
                .build_phi(handle_iv.get_type(), "owned_hdl_res")
                .map_err(|e| codegen_errors(format!("owned hdl phi failed: {e}")))?;
            phi.add_incoming(&[(&handle_iv, take_bb), (&cloned_iv, clone_bb)]);
            self.static_ownership
                .insert(resolved, crate::consent::env::OwnershipState::Ghosted);
            return Ok(phi.as_basic_value());
        }
        let is_owned_local = self.variables.contains_key(&resolved)
            && self.static_ownership.get(&resolved)
                == Some(&crate::consent::env::OwnershipState::Owned);
        if is_owned_local {
            self.static_ownership
                .insert(resolved, crate::consent::env::OwnershipState::Ghosted);
            return Ok(raw_val);
        }
        let cloned_call = self
            .builder
            .build_call(clone_fn, &[handle_iv.into()], "ret_handle_clone")
            .map_err(|e| codegen_errors(format!("hr_clone failed: {e}")))?;
        Ok(match cloned_call.try_as_basic_value().basic() {
            Some(v) => v,
            None => raw_val,
        })
    }
}

impl<'ctx> super::Codegen<'ctx> {
    /// Resolves a raw/qualified/aliased struct name to its canonical key in `self.struct_types`.
    pub(crate) fn lookup_struct_canonical_name(&self, name: &str) -> Option<String> {
        if self.struct_types.contains_key(name) {
            return Some(name.to_string());
        }
        if !self.current_namespace.is_empty() && !name.contains("::") {
            let qualified = format!("hr_{}_{}", self.current_namespace.join("_"), name);
            if self.struct_types.contains_key(&qualified) {
                return Some(qualified);
            }
        }
        if name.contains("::") {
            let segs: Vec<String> = name.split("::").map(ToString::to_string).collect();
            if let Some(aliased) = self.resolve_path_alias(&segs) {
                let mangled = format!("hr_{}", aliased.replace("::", "_"));
                if self.struct_types.contains_key(&mangled) {
                    return Some(mangled);
                }
            }
            let mangled = format!("hr_{}", name.replace("::", "_"));
            if self.struct_types.contains_key(&mangled) {
                return Some(mangled);
            }
        }
        let short = match name.rsplit("::").next() {
            Some(tail) => tail,
            None => name,
        };
        self.struct_types
            .keys()
            .find(|k| k.ends_with(&format!("_{short}")))
            .cloned()
    }

    /// Resolves a receiver type name (including `mod::Type` or `alias::Type`) to its canonical
    /// impl target name in `self.impl_methods`.
    pub(crate) fn lookup_impl_target_name(&self, name: &str) -> Option<String> {
        if let Some(canon) = self.lookup_struct_canonical_name(name) {
            if self.impl_methods.contains_key(&canon) {
                return Some(canon);
            }
        }
        if self.impl_methods.contains_key(name) {
            return Some(name.to_string());
        }
        if !self.current_namespace.is_empty() && !name.contains("::") {
            let qualified = format!("hr_{}_{}", self.current_namespace.join("_"), name);
            if self.impl_methods.contains_key(&qualified) {
                return Some(qualified);
            }
        }
        if name.contains("::") {
            let segs: Vec<String> = name.split("::").map(ToString::to_string).collect();
            if let Some(aliased) = self.resolve_path_alias(&segs) {
                let mangled = format!("hr_{}", aliased.replace("::", "_"));
                if self.impl_methods.contains_key(&mangled) {
                    return Some(mangled);
                }
            }
            let mangled = format!("hr_{}", name.replace("::", "_"));
            if self.impl_methods.contains_key(&mangled) {
                return Some(mangled);
            }
        }
        let short = match name.rsplit("::").next() {
            Some(tail) => tail,
            None => name,
        };
        self.impl_methods
            .keys()
            .find(|k| k.as_str() == short || k.ends_with(&format!("_{short}")))
            .cloned()
    }

    /// Qualifies module-local struct/enum names in `ty` to their `hr_<ns>_<name>` canonical keys.
    pub(crate) fn qualify_module_hr_type(&self, ty: &HrType, namespace: &[String]) -> HrType {
        if namespace.is_empty() {
            return ty.clone();
        }
        let ns_prefix = format!("hr_{}_", namespace.join("_"));
        match ty {
            HrType::Named(n) if !n.contains("::") && !n.starts_with("hr_") => {
                let q = format!("{ns_prefix}{n}");
                if self.struct_types.contains_key(&q) || self.enums.contains_key(&q) {
                    HrType::Named(q)
                } else {
                    ty.clone()
                }
            }
            HrType::Option(inner) => {
                HrType::Option(Box::new(self.qualify_module_hr_type(inner, namespace)))
            }
            HrType::Result(ok, err) => HrType::Result(
                Box::new(self.qualify_module_hr_type(ok, namespace)),
                Box::new(self.qualify_module_hr_type(err, namespace)),
            ),
            HrType::Array(inner) => {
                HrType::Array(Box::new(self.qualify_module_hr_type(inner, namespace)))
            }
            HrType::HashMap(k, v) => HrType::HashMap(
                Box::new(self.qualify_module_hr_type(k, namespace)),
                Box::new(self.qualify_module_hr_type(v, namespace)),
            ),
            HrType::Tuple(elems) => HrType::Tuple(
                elems
                    .iter()
                    .map(|e| self.qualify_module_hr_type(e, namespace))
                    .collect(),
            ),
            HrType::Ref(inner, lt) => HrType::Ref(
                Box::new(self.qualify_module_hr_type(inner, namespace)),
                lt.clone(),
            ),
            HrType::RefMut(inner, lt) => HrType::RefMut(
                Box::new(self.qualify_module_hr_type(inner, namespace)),
                lt.clone(),
            ),
            _ => ty.clone(),
        }
    }

    /// Resolves an `Item::Impl` target type inside `namespace` to `(resolved_hr_type, canonical_name)`.
    pub(crate) fn resolve_impl_target_type(
        &self,
        target_ty: &HrType,
        namespace: &[String],
    ) -> (HrType, String) {
        let resolved = super::expr::resolve_codegen_alias(self, target_ty).clone();
        let qualified = self.qualify_module_hr_type(&resolved, namespace);
        let type_name = match &qualified {
            HrType::Named(n) => n.clone(),
            other => format!("{other:?}"),
        };
        (qualified, type_name)
    }

    pub(crate) fn lookup_struct_type(
        &self,
        name: &str,
    ) -> Option<inkwell::types::StructType<'ctx>> {
        let canon = self.lookup_struct_canonical_name(name)?;
        self.struct_types.get(&canon).copied()
    }

    pub(crate) fn lookup_struct_field_offsets(&self, name: &str) -> Option<&HashMap<String, u32>> {
        let canon = self.lookup_struct_canonical_name(name)?;
        self.struct_field_offsets.get(&canon)
    }

    pub(crate) fn lookup_struct_field_types(&self, name: &str) -> Option<&HashMap<String, HrType>> {
        let canon = self.lookup_struct_canonical_name(name)?;
        self.struct_field_types.get(&canon)
    }
}
