//! Scoped binding undo-log, struct layout/zero-init, dynamic `baggage_flag` transfers,
//! enum payload drop helpers, and single-pass `hr_str_join_parts` lowering for GCC codegen.

use crate::{
    ast::{types::HrType, Expr},
    error::HrError,
    gcc::{
        ffi::{GccJitComparison, GccJitFunction, GccJitLValue, GccJitRValue, GccJitType},
        GccCodegen, GccVal, GccValKind, SavedGccBinding,
    },
    middle::OwnershipState,
};

const MAX_STRUCT_LAYOUT_DEPTH: usize = 32;
const MAX_JOIN_CHUNK_PARTS: usize = u64::BITS as usize;
const MIN_STRUCT_BOX_BYTES: usize = 8;

/// Emits `__hr_checked_malloc(size: size_t) -> void*`, aborting immediately on `NULL` return.
pub(super) fn emit_internal_checked_malloc(cg: &mut GccCodegen) {
    let Some(&malloc_fn) = cg.functions.get("malloc") else {
        return;
    };
    let size_t_ty = cg.size_t_ty;
    let ptr_ty = cg.ptr_ty;
    let p_sz = cg.new_param(size_t_ty, "size");
    let mut params = [p_sz];
    let func = unsafe {
        let c_name = cg.c_str("__hr_checked_malloc");
        (cg.lib.gcc_jit_context_new_function)(
            cg.ctxt,
            std::ptr::null_mut(),
            crate::gcc::ffi::GccJitFunctionKind::Internal,
            ptr_ty,
            c_name.as_ptr(),
            1,
            params.as_mut_ptr(),
            0,
        )
    };
    cg.functions.insert("__hr_checked_malloc".to_string(), func);
    cg.function_return_types
        .insert("__hr_checked_malloc".to_string(), HrType::Int);
    cg.function_param_types.insert(
        "__hr_checked_malloc".to_string(),
        vec![(size_t_ty, GccValKind::Int)],
    );

    let entry_bb = cg.new_block(func, "entry");
    let oom_bb = cg.new_block(func, "oom");
    let ok_bb = cg.new_block(func, "ok");

    let sz_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_sz) };
    let sz_i64 = if size_t_ty == cg.i64_ty {
        sz_rval
    } else {
        unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), sz_rval, cg.i64_ty)
        }
    };
    let mut m_args = [sz_i64];
    let raw_call = unsafe {
        (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            malloc_fn,
            1,
            m_args.as_mut_ptr(),
        )
    };
    let res_local = cg.new_local(func, ptr_ty, "alloc_ptr");
    cg.add_assign(entry_bb, res_local, raw_call);
    let null_ptr = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, ptr_ty) };
    let is_null = cg.new_comparison(
        GccJitComparison::Eq,
        cg.lvalue_as_rvalue(res_local),
        null_ptr,
    );
    cg.end_with_conditional(entry_bb, is_null, oom_bb, ok_bb);

    if let Some(&abort_fn) = cg.functions.get("abort") {
        let abort_call = unsafe {
            (cg.lib.gcc_jit_context_new_call)(
                cg.ctxt,
                std::ptr::null_mut(),
                abort_fn,
                0,
                std::ptr::null_mut(),
            )
        };
        unsafe {
            (cg.lib.gcc_jit_block_add_eval)(oom_bb, std::ptr::null_mut(), abort_call);
        }
        cg.end_with_return(oom_bb, null_ptr);
    } else {
        cg.end_with_jump(oom_bb, oom_bb);
    }
    cg.end_with_return(ok_bb, cg.lvalue_as_rvalue(res_local));
}

#[inline]
fn align_up(offset: usize, align: usize) -> usize {
    let a = align.max(1);
    (offset.saturating_add(a - 1)) & !(a - 1)
}

impl GccCodegen {
    /// Pushes an empty lexical cleanup scope and shadow-binding undo log frame.
    #[inline]
    pub(crate) fn push_scope(&mut self) {
        self.scope_stack.push(Vec::new());
        self.shadow_stack.push(Vec::new());
    }

    /// Inserts or shadows a local variable in the active scope, recording its previous binding.
    pub(crate) fn record_scoped_binding(
        &mut self,
        name: String,
        local: *mut GccJitLValue,
        ty_kind: (*mut GccJitType, GccValKind),
        hr_ty: Option<HrType>,
        ownership: OwnershipState,
        push_cleanup: bool,
    ) {
        let prev_local = self.locals.insert(name.clone(), local);
        let prev_ty = self.local_types.insert(name.clone(), ty_kind);
        let prev_hr_ty = match hr_ty {
            Some(ht) => self.local_hr_types.insert(name.clone(), ht),
            None => self.local_hr_types.remove(&name),
        };
        let prev_baggage = self.baggage_flags.remove(&name);
        let prev_ownership = self.static_ownership.insert(name.clone(), ownership);
        if let Some(log) = self.shadow_stack.last_mut() {
            log.push(SavedGccBinding {
                name: name.clone(),
                prev_local,
                prev_ty,
                prev_hr_ty,
                prev_baggage,
                prev_ownership,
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
            match entry.prev_local {
                Some(lv) => {
                    self.locals.insert(entry.name.clone(), lv);
                }
                None => {
                    self.locals.remove(&entry.name);
                }
            }
            match entry.prev_ty {
                Some(tk) => {
                    self.local_types.insert(entry.name.clone(), tk);
                }
                None => {
                    self.local_types.remove(&entry.name);
                }
            }
            match entry.prev_hr_ty {
                Some(ht) => {
                    self.local_hr_types.insert(entry.name.clone(), ht);
                }
                None => {
                    self.local_hr_types.remove(&entry.name);
                }
            }
            match entry.prev_baggage {
                Some(bf) => {
                    self.baggage_flags.insert(entry.name.clone(), bf);
                }
                None => {
                    self.baggage_flags.remove(&entry.name);
                }
            }
            match entry.prev_ownership {
                Some(own) => {
                    self.static_ownership.insert(entry.name, own);
                }
                None => {
                    self.static_ownership.remove(&entry.name);
                }
            }
        }
    }

    /// Restores compile-time `static_ownership` for outer locals without dynamic `baggage_flags`
    /// across 0-iteration loops (`While`/`For`) and sibling branches (`If`/`Match`).
    pub(crate) fn restore_zero_iter_ownership(
        &mut self,
        pre_state: &rustc_hash::FxHashMap<String, OwnershipState>,
    ) {
        for (name, own) in pre_state {
            if !self.baggage_flags.contains_key(name) && self.locals.contains_key(name) {
                self.static_ownership.insert(name.clone(), own.clone());
            }
        }
    }

    /// Computes a conservative ABI `(byte_size, byte_align)` upper bound (`>= sizeof(S)`) for a struct.
    fn compute_struct_layout(&self, sname: &str, depth: usize) -> (usize, usize) {
        if depth >= MAX_STRUCT_LAYOUT_DEPTH {
            return (MIN_STRUCT_BOX_BYTES, 8);
        }
        let Some(qname) = self.lookup_struct_name(sname) else {
            return (MIN_STRUCT_BOX_BYTES, 8);
        };
        let Some(field_list) = self.struct_field_order.get(&qname) else {
            return (MIN_STRUCT_BOX_BYTES, 8);
        };
        if field_list.is_empty() {
            return (MIN_STRUCT_BOX_BYTES, 8);
        }
        let mut offset = 0usize;
        let mut max_align = 8usize;
        for (_, _, fkind) in field_list {
            let (fsz, falign) = match fkind {
                GccValKind::Bool => (1, 1),
                GccValKind::ResultPair => (16, 8),
                GccValKind::InlineEnum(arity) => ((usize::from(*arity) + 1) * 8, 8),
                GccValKind::Struct(sub) => self.compute_struct_layout(sub, depth + 1),
                GccValKind::Int
                | GccValKind::Float
                | GccValKind::Str
                | GccValKind::Ptr(_)
                | GccValKind::Void => (8, 8),
            };
            max_align = max_align.max(falign);
            offset = align_up(offset, falign).saturating_add(fsz);
        }
        let total = align_up(offset, max_align).max(MIN_STRUCT_BOX_BYTES);
        (total, max_align)
    }

    /// Returns an rvalue of `size_t_ty` equal to (or safely `>=`) `sizeof(struct_ty)`.
    pub(crate) fn struct_alloc_size_rval(
        &self,
        struct_ty: *mut GccJitType,
        sname: &str,
    ) -> *mut GccJitRValue {
        if let Some(new_sizeof) = self.lib.gcc_jit_context_new_sizeof {
            let raw_sz = unsafe { new_sizeof(self.ctxt, struct_ty) };
            let sz_ty = unsafe { (self.lib.gcc_jit_rvalue_get_type)(raw_sz) };
            return if sz_ty == self.size_t_ty {
                raw_sz
            } else {
                unsafe {
                    (self.lib.gcc_jit_context_new_cast)(
                        self.ctxt,
                        std::ptr::null_mut(),
                        raw_sz,
                        self.size_t_ty,
                    )
                }
            };
        }
        let (byte_sz, _) = self.compute_struct_layout(sname, 0);
        let i64_sz = self.const_i64(byte_sz as i64);
        if self.size_t_ty == self.i64_ty {
            i64_sz
        } else {
            unsafe {
                (self.lib.gcc_jit_context_new_cast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    i64_sz,
                    self.size_t_ty,
                )
            }
        }
    }

    /// Zero-initializes every field of `lval` (of struct type `sname`) so uninitialized stack
    /// bytes are never returned or passed to destructors.
    pub(crate) fn zero_init_struct_lval(&self, lval: *mut GccJitLValue, sname: &str, depth: usize) {
        if depth >= MAX_STRUCT_LAYOUT_DEPTH {
            return;
        }
        let Some(qname) = self.lookup_struct_name(sname) else {
            return;
        };
        if let (Some(new_sizeof), true) = (
            self.lib.gcc_jit_context_new_sizeof,
            self.functions.contains_key("memset"),
        ) {
            if let Some(&sty) = self.struct_types.get(&qname) {
                let addr = self.lvalue_address(lval);
                let void_ptr = unsafe {
                    (self.lib.gcc_jit_context_new_cast)(
                        self.ctxt,
                        std::ptr::null_mut(),
                        addr,
                        self.ptr_ty,
                    )
                };
                let zero_i32 = unsafe {
                    (self.lib.gcc_jit_context_new_rvalue_from_int)(self.ctxt, self.i32_ty, 0)
                };
                let raw_sz = unsafe { new_sizeof(self.ctxt, sty) };
                let sz_ty = unsafe { (self.lib.gcc_jit_rvalue_get_type)(raw_sz) };
                let sz_arg = if sz_ty == self.size_t_ty {
                    raw_sz
                } else {
                    unsafe {
                        (self.lib.gcc_jit_context_new_cast)(
                            self.ctxt,
                            std::ptr::null_mut(),
                            raw_sz,
                            self.size_t_ty,
                        )
                    }
                };
                if let Err(err) = self.emit_call("memset", &[void_ptr, zero_i32, sz_arg]) {
                    eprintln!("[gcc] memset zero-init failed for struct '{qname}': {err:?}");
                } else {
                    return;
                }
            }
        }
        let Some(field_list) = self.struct_field_order.get(&qname).cloned() else {
            return;
        };
        for (fptr, fty, fkind) in field_list {
            let flval =
                unsafe { (self.lib.gcc_jit_lvalue_access_field)(lval, std::ptr::null_mut(), fptr) };
            if let GccValKind::Struct(ref sub_name) = fkind {
                self.zero_init_struct_lval(flval, sub_name, depth + 1);
            } else {
                let z = self.default_rvalue_for_type(fty, &fkind);
                self.emit_assign(flval, z);
            }
        }
    }

    /// Allocates a snapshot local holding `src`'s dynamic `baggage_flag` if `expr` is a flagged `Ident`.
    pub(crate) fn load_gcc_source_baggage_flag(
        &self,
        expr: &Expr,
        func: *mut GccJitFunction,
    ) -> Option<*mut GccJitRValue> {
        let Expr::Ident { name, .. } = expr else {
            return None;
        };
        let resolved = self.resolve_var_name(name);
        let &flag_lval = self.baggage_flags.get(&resolved)?;
        let snap = self.new_local(func, self.bool_ty, &self.unique_name("src_bag"));
        self.emit_assign(snap, self.lvalue_as_rvalue(flag_lval));
        Some(self.lvalue_as_rvalue(snap))
    }

    /// Consumes a `$_$` variable into a guaranteed heap-owned `CString` (`hr_str_free`-safe).
    ///
    /// If the variable has a `baggage_flag`, checks it at runtime:
    /// - `flag == true`: clears `flag = false` and returns the owned pointer directly.
    /// - `flag == false`: duplicates the borrowed/static `.rodata` literal via `hr_str_dup`.
    pub(crate) fn consume_gcc_str_as_owned(
        &mut self,
        name: &str,
        raw_val: GccVal,
        func: *mut GccJitFunction,
    ) -> Result<GccVal, Vec<HrError>> {
        let resolved = self.resolve_var_name(name);
        let str_rval = self.coerce_to_type(raw_val, self.const_char_ptr_ty, &GccValKind::Str);
        if !self.functions.contains_key("hr_str_dup") || !self.functions.contains_key("hr_str_free")
        {
            self.static_ownership
                .insert(resolved.clone(), OwnershipState::Ghosted);
            if let Some(&flag) = self.baggage_flags.get(&resolved) {
                self.emit_assign(flag, self.const_bool(false));
            }
            return Ok(GccVal {
                rval: str_rval,
                ty: self.const_char_ptr_ty,
                kind: GccValKind::Str,
            });
        }

        if let Some(&flag_lval) = self.baggage_flags.get(&resolved) {
            let out_local = self.new_local(
                func,
                self.const_char_ptr_ty,
                &self.unique_name("owned_str_out"),
            );
            self.emit_assign(out_local, str_rval);
            let take_bb = self.new_block(func, &self.unique_name("str_take_owned"));
            let dup_bb = self.new_block(func, &self.unique_name("str_dup_rodata"));
            let merge_bb = self.new_block(func, &self.unique_name("str_take_merge"));

            self.emit_cond_br(self.lvalue_as_rvalue(flag_lval), take_bb, dup_bb);

            self.position_at(take_bb);
            self.emit_assign(flag_lval, self.const_bool(false));
            self.emit_jump(merge_bb);

            self.position_at(dup_bb);
            let dup_ptr = self.emit_call("hr_str_dup", &[self.lvalue_as_rvalue(out_local)])?;
            self.emit_assign(out_local, dup_ptr);
            self.emit_jump(merge_bb);

            self.position_at(merge_bb);
            self.static_ownership
                .insert(resolved, OwnershipState::Ghosted);
            return Ok(GccVal {
                rval: self.lvalue_as_rvalue(out_local),
                ty: self.const_char_ptr_ty,
                kind: GccValKind::Str,
            });
        }

        let is_owned_local = self.locals.contains_key(&resolved)
            && self.static_ownership.get(&resolved) == Some(&OwnershipState::Owned);
        if is_owned_local {
            self.static_ownership
                .insert(resolved, OwnershipState::Ghosted);
            return Ok(GccVal {
                rval: str_rval,
                ty: self.const_char_ptr_ty,
                kind: GccValKind::Str,
            });
        }

        let dup_ptr = self.emit_call("hr_str_dup", &[str_rval])?;
        Ok(GccVal {
            rval: dup_ptr,
            ty: self.const_char_ptr_ty,
            kind: GccValKind::Str,
        })
    }

    /// Consumes an `Array`/`HashMap` handle variable into an owned handle, checking `baggage_flag`.
    pub(crate) fn consume_gcc_handle_as_owned(
        &mut self,
        name: &str,
        raw_val: GccVal,
        func: *mut GccJitFunction,
    ) -> Result<GccVal, Vec<HrError>> {
        let resolved = self.resolve_var_name(name);
        let h_rval = self.coerce_to_i64(raw_val);
        if !self.functions.contains_key("hr_clone") {
            self.static_ownership
                .insert(resolved, OwnershipState::Ghosted);
            return Ok(GccVal {
                rval: h_rval,
                ty: self.i64_ty,
                kind: GccValKind::Int,
            });
        }
        if let Some(&flag_lval) = self.baggage_flags.get(&resolved) {
            let out_local = self.new_local(func, self.i64_ty, &self.unique_name("owned_hdl_out"));
            self.emit_assign(out_local, h_rval);
            let take_bb = self.new_block(func, &self.unique_name("hdl_take_owned"));
            let clone_bb = self.new_block(func, &self.unique_name("hdl_clone_bor"));
            let merge_bb = self.new_block(func, &self.unique_name("hdl_take_merge"));

            self.emit_cond_br(self.lvalue_as_rvalue(flag_lval), take_bb, clone_bb);
            self.position_at(take_bb);
            self.emit_assign(flag_lval, self.const_bool(false));
            self.emit_jump(merge_bb);

            self.position_at(clone_bb);
            let cloned = self.emit_call("hr_clone", &[self.lvalue_as_rvalue(out_local)])?;
            self.emit_assign(out_local, cloned);
            self.emit_jump(merge_bb);

            self.position_at(merge_bb);
            self.static_ownership
                .insert(resolved, OwnershipState::Ghosted);
            return Ok(GccVal {
                rval: self.lvalue_as_rvalue(out_local),
                ty: self.i64_ty,
                kind: GccValKind::Int,
            });
        }
        let is_owned_local = self.locals.contains_key(&resolved)
            && self.static_ownership.get(&resolved) == Some(&OwnershipState::Owned);
        if is_owned_local {
            self.static_ownership
                .insert(resolved, OwnershipState::Ghosted);
            return Ok(GccVal {
                rval: h_rval,
                ty: self.i64_ty,
                kind: GccValKind::Int,
            });
        }
        let cloned = self.emit_call("hr_clone", &[h_rval])?;
        Ok(GccVal {
            rval: cloned,
            ty: self.i64_ty,
            kind: GccValKind::Int,
        })
    }

    fn emit_gcc_join_chunk(
        &self,
        chunk: &[(*mut GccJitRValue, bool)],
        func: *mut GccJitFunction,
    ) -> Result<*mut GccJitRValue, Vec<HrError>> {
        debug_assert!(!chunk.is_empty() && chunk.len() <= MAX_JOIN_CHUNK_PARTS);
        if self.functions.contains_key("hr_str_join_parts") {
            let arr_ty = unsafe {
                (self.lib.gcc_jit_context_new_array_type)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    self.const_char_ptr_ty,
                    chunk.len() as std::ffi::c_ulong,
                )
            };
            let arr_local = self.new_local(func, arr_ty, &self.unique_name("join_parts"));
            let arr_rval = self.lvalue_as_rvalue(arr_local);
            let mut owned_mask = 0u64;
            for (idx, &(ptr_rval, is_owned)) in chunk.iter().enumerate() {
                let slot = unsafe {
                    (self.lib.gcc_jit_context_new_array_access)(
                        self.ctxt,
                        std::ptr::null_mut(),
                        arr_rval,
                        self.const_i64(idx as i64),
                    )
                };
                self.emit_assign(slot, ptr_rval);
                if is_owned {
                    owned_mask |= 1u64 << idx;
                }
            }
            let arr_addr = self.lvalue_address(arr_local);
            let ptrs_void = unsafe {
                (self.lib.gcc_jit_context_new_cast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    arr_addr,
                    self.ptr_ty,
                )
            };
            let u32_ty = unsafe {
                (self.lib.gcc_jit_context_get_type)(
                    self.ctxt,
                    crate::gcc::ffi::GccJitTypes::UnsignedInt,
                )
            };
            let lo_i32 = unsafe {
                (self.lib.gcc_jit_context_new_rvalue_from_int)(
                    self.ctxt,
                    self.i32_ty,
                    (owned_mask & 0xFFFF_FFFF) as i32,
                )
            };
            let hi_i32 = unsafe {
                (self.lib.gcc_jit_context_new_rvalue_from_int)(
                    self.ctxt,
                    self.i32_ty,
                    (owned_mask >> 32) as i32,
                )
            };
            let lo_u64 = unsafe {
                let u32_v = (self.lib.gcc_jit_context_new_cast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    lo_i32,
                    u32_ty,
                );
                (self.lib.gcc_jit_context_new_cast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    u32_v,
                    self.u64_ty,
                )
            };
            let hi_u64 = unsafe {
                let u32_v = (self.lib.gcc_jit_context_new_cast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    hi_i32,
                    u32_ty,
                );
                (self.lib.gcc_jit_context_new_cast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    u32_v,
                    self.u64_ty,
                )
            };
            let shift32 = unsafe {
                (self.lib.gcc_jit_context_new_cast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    self.const_i64(32),
                    self.u64_ty,
                )
            };
            let hi_shifted = self.new_binary_op(
                crate::gcc::ffi::GccJitBinaryOp::LShift,
                self.u64_ty,
                hi_u64,
                shift32,
            );
            let mask_rval = self.new_binary_op(
                crate::gcc::ffi::GccJitBinaryOp::BitwiseOr,
                self.u64_ty,
                hi_shifted,
                lo_u64,
            );
            let count_i64 = self.const_i64(chunk.len() as i64);
            let count_sz = if self.size_t_ty == self.i64_ty {
                count_i64
            } else {
                unsafe {
                    (self.lib.gcc_jit_context_new_cast)(
                        self.ctxt,
                        std::ptr::null_mut(),
                        count_i64,
                        self.size_t_ty,
                    )
                }
            };
            return self.emit_call("hr_str_join_parts", &[ptrs_void, mask_rval, count_sz]);
        }

        let mut acc = chunk[0].0;
        if chunk.len() == 1 {
            if !chunk[0].1 && self.functions.contains_key("hr_str_dup") {
                acc = self.emit_call("hr_str_dup", &[acc])?;
            }
            return Ok(acc);
        }
        for &(piece, _) in &chunk[1..] {
            acc = self.emit_call("hr_str_concat", &[acc, piece])?;
        }
        Ok(acc)
    }

    /// Concatenates `parts` in O(N) via `hr_str_join_parts` (chunking at 64 parts), freeing every
    /// flagged temporary string input and eliminating quadratic intermediate allocations.
    pub(crate) fn emit_gcc_join_str_parts(
        &self,
        parts: &[(*mut GccJitRValue, bool)],
        func: *mut GccJitFunction,
    ) -> Result<*mut GccJitRValue, Vec<HrError>> {
        if parts.is_empty() {
            return self.emit_gcc_join_chunk(&[(self.const_str(""), false)], func);
        }
        if parts.len() <= MAX_JOIN_CHUNK_PARTS {
            return self.emit_gcc_join_chunk(parts, func);
        }
        let mut acc = self.emit_gcc_join_chunk(&parts[..MAX_JOIN_CHUNK_PARTS], func)?;
        let mut cursor = MAX_JOIN_CHUNK_PARTS;
        let step = MAX_JOIN_CHUNK_PARTS - 1;
        let mut chunk_buf = Vec::with_capacity(MAX_JOIN_CHUNK_PARTS);
        while cursor < parts.len() {
            let end = (cursor + step).min(parts.len());
            chunk_buf.clear();
            chunk_buf.push((acc, true));
            chunk_buf.extend_from_slice(&parts[cursor..end]);
            acc = self.emit_gcc_join_chunk(&chunk_buf, func)?;
            cursor = end;
        }
        Ok(acc)
    }

    /// Emits heap-payload cleanup for an owned `mood` enum value (`__HrResultPair`), freeing any
    /// boxed struct pointer (`free`) or multi-field variant tuple handle (`hr_array_free`).
    /// Builds the 2-field (`{tag,f0,f1}`) and 3-field (`{tag,f0,f1,f2}`) inline scalar enum structs.
    pub(crate) fn build_inline_enum_struct_tys(
        lib: &'static crate::gcc::ffi::LibGccJit,
        ctxt: *mut crate::gcc::ffi::GccJitContext,
        i64_ty: *mut GccJitType,
    ) -> [(*mut GccJitType, [*mut crate::gcc::ffi::GccJitField; 4]); 2] {
        const NAMES: [&std::ffi::CStr; 2] = [c"__HrInlineEnum2", c"__HrInlineEnum3"];
        const FNAMES: [&std::ffi::CStr; 4] = [c"tag", c"f0", c"f1", c"f2"];
        [2usize, 3usize].map(|arity| {
            let count = arity + 1;
            let mut fields = [std::ptr::null_mut(); 4];
            for slot in 0..count {
                fields[slot] = unsafe {
                    (lib.gcc_jit_context_new_field)(
                        ctxt,
                        std::ptr::null_mut(),
                        i64_ty,
                        FNAMES[slot].as_ptr(),
                    )
                };
            }
            let st = unsafe {
                (lib.gcc_jit_context_new_struct_type)(
                    ctxt,
                    std::ptr::null_mut(),
                    NAMES[arity - 2].as_ptr(),
                    count as i32,
                    fields.as_mut_ptr(),
                )
            };
            let ty = unsafe { (lib.gcc_jit_struct_as_type)(st) };
            (ty, fields)
        })
    }

    /// Returns `Some(2)` or `Some(3)` when `name` is a non-`Crashout` enum whose variants have up
    /// to 2 or 3 pure-Copy scalar fields (`Int`, `Float`, `Bool`, `Char`).
    pub(crate) fn inline_scalar_enum_arity(&self, name: &str) -> Option<u8> {
        if self.target == crate::gcc::GccTargetArch::M68k {
            return None;
        }
        let decl = self
            .enums
            .get(name)
            .or_else(|| {
                (!self.current_namespace.is_empty())
                    .then(|| format!("hr_{}_{name}", self.current_namespace.join("_")))
                    .and_then(|q| self.enums.get(&q))
            })
            .or_else(|| {
                name.contains("::")
                    .then(|| format!("hr_{}", name.replace("::", "_")))
                    .and_then(|m| self.enums.get(&m))
            })
            .or_else(|| {
                let suffix = format!("_{name}");
                self.enums
                    .iter()
                    .find_map(|(k, v)| k.ends_with(&suffix).then_some(v))
            })?;
        if self.crashout_types.contains(name) || self.crashout_types.contains(&decl.name) {
            return None;
        }
        let mut max_arity = 0usize;
        for v in &decl.variants {
            if v.fields.len() > 3 {
                return None;
            }
            if !v.fields.iter().all(|fty| {
                matches!(
                    crate::gcc::expr_stdlib::resolve_gcc_alias(self, fty.clone()),
                    HrType::Int | HrType::Float | HrType::Bool | HrType::Char
                )
            }) {
                return None;
            }
            max_arity = max_arity.max(v.fields.len());
        }
        (max_arity >= 2).then_some(max_arity as u8)
    }

    pub(crate) fn make_inline_enum_val(
        &self,
        arity: u8,
        tag: *mut GccJitRValue,
        payloads: &[*mut GccJitRValue],
        func: *mut GccJitFunction,
    ) -> GccVal {
        let (sty, fields) = self.inline_enum_tys[(arity - 2) as usize];
        let tmp = self.new_local(func, sty, &self.unique_name("inl_enum"));
        let tag_lv =
            unsafe { (self.lib.gcc_jit_lvalue_access_field)(tmp, std::ptr::null_mut(), fields[0]) };
        self.emit_assign(tag_lv, tag);
        let zero = self.const_i64(0);
        for idx in 0..(arity as usize) {
            let flv = unsafe {
                (self.lib.gcc_jit_lvalue_access_field)(tmp, std::ptr::null_mut(), fields[1 + idx])
            };
            let payload_val = match payloads.get(idx).copied() {
                Some(v) => v,
                None => zero,
            };
            self.emit_assign(flv, payload_val);
        }
        GccVal {
            rval: self.lvalue_as_rvalue(tmp),
            ty: sty,
            kind: GccValKind::InlineEnum(arity),
        }
    }

    pub(crate) fn make_unit_enum_val(
        &self,
        enum_name: &str,
        tag: usize,
        func: *mut GccJitFunction,
    ) -> GccVal {
        if let Some(arity @ (2 | 3)) = self.inline_scalar_enum_arity(enum_name) {
            self.make_inline_enum_val(arity, self.const_i64(tag as i64), &[], func)
        } else {
            self.make_result_pair(self.const_i64(tag as i64), self.const_i64(0), func)
        }
    }

    pub(crate) fn zero_inline_enum_rval(
        &self,
        arity: u8,
        func: *mut GccJitFunction,
    ) -> *mut GccJitRValue {
        self.make_inline_enum_val(arity, self.const_i64(0), &[], func)
            .rval
    }

    pub(crate) fn extract_inline_enum_slot(
        &self,
        rval: *mut GccJitRValue,
        arity: u8,
        slot: usize,
    ) -> *mut GccJitRValue {
        let field = self.inline_enum_tys[(arity - 2) as usize].1[slot];
        unsafe { (self.lib.gcc_jit_rvalue_access_field)(rval, std::ptr::null_mut(), field) }
    }

    pub(crate) fn emit_gcc_enum_cleanup(
        &mut self,
        enum_name: &str,
        local_lval: *mut GccJitLValue,
        func: *mut GccJitFunction,
    ) -> Result<(), Vec<HrError>> {
        if self.inline_scalar_enum_arity(enum_name).is_some() {
            return Ok(());
        }
        let edecl = self
            .enums
            .get(enum_name)
            .or_else(|| {
                let suffix = format!("_{enum_name}");
                self.enums
                    .iter()
                    .find_map(|(k, v)| k.ends_with(&suffix).then_some(v))
            })
            .cloned();
        let Some(edecl) = edecl else {
            return Ok(());
        };
        let can_free_mem = self.functions.contains_key("free");
        let can_free_str = self.functions.contains_key("hr_str_free");
        let can_free_hdl = self.functions.contains_key("hr_array_free");
        if !can_free_mem && !can_free_str && !can_free_hdl {
            return Ok(());
        }

        let mut drop_variants: Vec<(i64, Vec<HrType>)> = Vec::new();
        for (idx, v) in edecl.variants.iter().enumerate() {
            let needs_drop = if v.fields.len() > 1 {
                can_free_hdl
            } else if let Some(ft) = v.fields.first() {
                self.enum_single_field_needs_free(ft, can_free_mem, can_free_str, can_free_hdl)
            } else {
                false
            };
            if needs_drop {
                drop_variants.push((idx as i64, v.fields.clone()));
            }
        }
        if drop_variants.is_empty() {
            return Ok(());
        }

        let pair_val = GccVal {
            rval: self.lvalue_as_rvalue(local_lval),
            ty: self.result_struct_ty,
            kind: GccValKind::ResultPair,
        };
        let tag_local = self.new_local(func, self.i64_ty, &self.unique_name("edrop_tag"));
        let pay_local = self.new_local(func, self.i64_ty, &self.unique_name("edrop_pay"));
        self.emit_assign(tag_local, self.extract_result_tag(&pair_val));
        self.emit_assign(pay_local, self.extract_result_payload(&pair_val));

        let non_zero = self.new_comparison(
            GccJitComparison::Ne,
            self.lvalue_as_rvalue(pay_local),
            self.const_i64(0),
        );
        let dispatch_bb = self.new_block(func, &self.unique_name("edrop_dispatch"));
        let done_bb = self.new_block(func, &self.unique_name("edrop_done"));
        self.emit_cond_br(non_zero, dispatch_bb, done_bb);
        self.position_at(dispatch_bb);

        for (tag_idx, fields) in drop_variants {
            let hit_bb = self.new_block(func, &self.unique_name("edrop_hit"));
            let next_bb = self.new_block(func, &self.unique_name("edrop_next"));
            let is_tag = self.new_comparison(
                GccJitComparison::Eq,
                self.lvalue_as_rvalue(tag_local),
                self.const_i64(tag_idx),
            );
            self.emit_cond_br(is_tag, hit_bb, next_bb);
            self.position_at(hit_bb);
            let pay = self.lvalue_as_rvalue(pay_local);
            if fields.len() > 1 {
                if self.functions.contains_key("hr_tuple_get") {
                    for (fidx, fty) in fields.iter().enumerate() {
                        if self.is_boxed_struct_hr_type(fty) && can_free_mem {
                            let elem = self
                                .emit_call("hr_tuple_get", &[pay, self.const_i64(fidx as i64)])?;
                            self.emit_free_i64_ptr_if_nonnull(elem, func)?;
                        }
                    }
                }
                if can_free_hdl {
                    self.emit_void_call("hr_array_free", &[pay])?;
                }
            } else if let Some(fty) = fields.first() {
                self.emit_free_single_enum_payload(fty, pay)?;
            }
            self.emit_jump(done_bb);
            self.position_at(next_bb);
        }
        self.emit_jump(done_bb);
        self.position_at(done_bb);
        Ok(())
    }

    fn is_boxed_struct_hr_type(&self, ty: &HrType) -> bool {
        matches!(ty, HrType::Named(n) if !crate::middle::is_enum_name_in(n, &self.enums) && self.lookup_struct_name(n).is_some())
    }

    fn enum_single_field_needs_free(
        &self,
        ty: &HrType,
        can_free_mem: bool,
        can_free_str: bool,
        can_free_hdl: bool,
    ) -> bool {
        if self.is_boxed_struct_hr_type(ty) {
            return can_free_mem;
        }
        match ty {
            HrType::Str => can_free_str && self.functions.contains_key("hr_str_dup"),
            HrType::Array(_) | HrType::HashMap(_, _) | HrType::Tuple(_) => can_free_hdl,
            _ => false,
        }
    }

    fn emit_free_single_enum_payload(
        &self,
        ty: &HrType,
        payload_i64: *mut GccJitRValue,
    ) -> Result<(), Vec<HrError>> {
        let pay_val = GccVal {
            rval: payload_i64,
            ty: self.i64_ty,
            kind: GccValKind::Int,
        };
        if self.is_boxed_struct_hr_type(ty) {
            let void_ptr = self.coerce_to_type(pay_val, self.ptr_ty, &GccValKind::Ptr(None));
            self.emit_void_call("free", &[void_ptr])?;
        } else if matches!(ty, HrType::Str) {
            let str_ptr = self.coerce_to_type(pay_val, self.const_char_ptr_ty, &GccValKind::Str);
            self.emit_void_call("hr_str_free", &[str_ptr])?;
        } else if matches!(
            ty,
            HrType::Array(_) | HrType::HashMap(_, _) | HrType::Tuple(_)
        ) {
            self.emit_void_call("hr_array_free", &[payload_i64])?;
        }
        Ok(())
    }

    fn emit_free_i64_ptr_if_nonnull(
        &mut self,
        ptr_i64: *mut GccJitRValue,
        func: *mut GccJitFunction,
    ) -> Result<(), Vec<HrError>> {
        let non_zero = self.new_comparison(GccJitComparison::Ne, ptr_i64, self.const_i64(0));
        let do_bb = self.new_block(func, &self.unique_name("efld_free"));
        let cont_bb = self.new_block(func, &self.unique_name("efld_cont"));
        self.emit_cond_br(non_zero, do_bb, cont_bb);
        self.position_at(do_bb);
        let pv = GccVal {
            rval: ptr_i64,
            ty: self.i64_ty,
            kind: GccValKind::Int,
        };
        let void_ptr = self.coerce_to_type(pv, self.ptr_ty, &GccValKind::Ptr(None));
        self.emit_void_call("free", &[void_ptr])?;
        self.emit_jump(cont_bb);
        self.position_at(cont_bb);
        Ok(())
    }

    /// Allocates a heap box of `alloc_sz` bytes, stores `val_rval` of type `val_ty`, and
    /// returns its address as an `i64` word.
    pub(crate) fn box_aggregate_rvalue_to_i64(
        &self,
        val_rval: *mut GccJitRValue,
        val_ty: *mut crate::gcc::ffi::GccJitType,
        alloc_sz: *mut GccJitRValue,
    ) -> *mut GccJitRValue {
        unsafe {
            let raw_ptr = if self.functions.contains_key("__hr_checked_malloc") {
                match self.emit_call("__hr_checked_malloc", &[alloc_sz]) {
                    Ok(p) => p,
                    Err(err) => {
                        eprintln!("[gcc] __hr_checked_malloc emission failed: {err:?}");
                        return self.const_i64(0);
                    }
                }
            } else if self.functions.contains_key("malloc") {
                let sz_i64 = if self.size_t_ty == self.i64_ty {
                    alloc_sz
                } else {
                    (self.lib.gcc_jit_context_new_cast)(
                        self.ctxt,
                        std::ptr::null_mut(),
                        alloc_sz,
                        self.i64_ty,
                    )
                };
                match self.emit_call("malloc", &[sz_i64]) {
                    Ok(p) => p,
                    Err(err) => {
                        eprintln!("[gcc] malloc emission failed: {err:?}");
                        return self.const_i64(0);
                    }
                }
            } else {
                if self.functions.contains_key("abort") {
                    if let Err(err) = self.emit_void_call("abort", &[]) {
                        eprintln!("[gcc] abort emission failed: {err:?}");
                    }
                }
                return self.const_i64(0);
            };
            let struct_ptr_ty = (self.lib.gcc_jit_type_get_pointer)(val_ty);
            let typed_ptr = (self.lib.gcc_jit_context_new_cast)(
                self.ctxt,
                std::ptr::null_mut(),
                raw_ptr,
                struct_ptr_ty,
            );
            let deref_lval = (self.lib.gcc_jit_rvalue_dereference)(typed_ptr, std::ptr::null_mut());
            self.emit_assign(deref_lval, val_rval);
            let as_size_t = (self.lib.gcc_jit_context_new_bitcast)(
                self.ctxt,
                std::ptr::null_mut(),
                raw_ptr,
                self.size_t_ty,
            );
            if self.size_t_ty == self.i64_ty {
                as_size_t
            } else {
                (self.lib.gcc_jit_context_new_cast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    as_size_t,
                    self.i64_ty,
                )
            }
        }
    }

    /// Computes allocation size for `result_struct_ty` (`{i64, i64}`) as `size_t`.
    pub(crate) fn result_pair_alloc_size_rval(&self) -> *mut GccJitRValue {
        if let Some(new_sizeof) = self.lib.gcc_jit_context_new_sizeof {
            let raw_sz = unsafe { new_sizeof(self.ctxt, self.result_struct_ty) };
            let sz_ty = unsafe { (self.lib.gcc_jit_rvalue_get_type)(raw_sz) };
            if sz_ty == self.size_t_ty {
                return raw_sz;
            }
            return unsafe {
                (self.lib.gcc_jit_context_new_cast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    raw_sz,
                    self.size_t_ty,
                )
            };
        }
        let raw = self.const_i64(16);
        if self.size_t_ty == self.i64_ty {
            raw
        } else {
            unsafe {
                (self.lib.gcc_jit_context_new_cast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    raw,
                    self.size_t_ty,
                )
            }
        }
    }

    /// NULL-guarded unbox of an `i64` boxed pointer back into `ty` (`ResultPair` or `Struct`).
    pub(crate) fn unbox_aggregate_word_i64(
        &mut self,
        raw_i64: *mut GccJitRValue,
        ty: *mut crate::gcc::ffi::GccJitType,
        kind: GccValKind,
    ) -> GccVal {
        let Some(func) = self.current_fn else {
            return GccVal {
                rval: self.default_rvalue_for_type(ty, &kind),
                ty,
                kind,
            };
        };
        let ptr_local = self.new_local(func, self.i64_ty, &self.unique_name("unbox_raw"));
        self.emit_assign(ptr_local, raw_i64);
        let out_local = self.new_local(func, ty, &self.unique_name("unbox_agg"));
        self.emit_assign(out_local, self.default_rvalue_for_type(ty, &kind));

        let raw_val = self.lvalue_as_rvalue(ptr_local);
        let is_non_null = self.new_comparison(GccJitComparison::Ne, raw_val, self.const_i64(0));
        let load_bb = self.new_block(func, &self.unique_name("unbox_load"));
        let done_bb = self.new_block(func, &self.unique_name("unbox_done"));
        self.emit_cond_br(is_non_null, load_bb, done_bb);

        self.position_at(load_bb);
        let loaded = unsafe {
            let as_size_t = if self.size_t_ty == self.i64_ty {
                self.lvalue_as_rvalue(ptr_local)
            } else {
                (self.lib.gcc_jit_context_new_cast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    self.lvalue_as_rvalue(ptr_local),
                    self.size_t_ty,
                )
            };
            let ptr_ty = (self.lib.gcc_jit_type_get_pointer)(ty);
            let typed_ptr = (self.lib.gcc_jit_context_new_bitcast)(
                self.ctxt,
                std::ptr::null_mut(),
                as_size_t,
                ptr_ty,
            );
            let deref = (self.lib.gcc_jit_rvalue_dereference)(typed_ptr, std::ptr::null_mut());
            self.lvalue_as_rvalue(deref)
        };
        self.emit_assign(out_local, loaded);
        self.emit_jump(done_bb);

        self.position_at(done_bb);
        GccVal {
            rval: self.lvalue_as_rvalue(out_local),
            ty,
            kind,
        }
    }
}
