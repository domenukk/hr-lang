//! Statement and control-flow translation for the Cranelift HR-Lang backend.

use super::*;

impl<'a, 'b, 'syms> FuncTransCtx<'a, 'b, 'syms> {
    /// Translates a sequence of statements, stopping early once a terminator
    /// (`return`, `break`, `continue`, or exhaustive `if/else`) fills the block.
    pub(crate) fn translate_stmt_list(
        &mut self,
        stmts: &[Stmt],
        fn_has_return: bool,
    ) -> HrResult<bool> {
        for s in stmts {
            if self.is_current_block_filled() {
                return Ok(true);
            }
            if self.translate_stmt(s, fn_has_return)? {
                return Ok(true);
            }
        }
        Ok(self.is_current_block_filled())
    }

    pub(crate) fn translate_scoped_stmt_list(
        &mut self,
        stmts: &[Stmt],
        fn_has_return: bool,
    ) -> HrResult<bool> {
        let saved_slots = self.local_slots.clone();
        let saved_locals = self.locals.clone();
        let saved_types = self.local_types.clone();
        let res = self.translate_stmt_list(stmts, fn_has_return);
        self.local_slots = saved_slots;
        self.locals = saved_locals;
        self.local_types = saved_types;
        res
    }

    pub(crate) fn translate_stmt(&mut self, stmt: &Stmt, fn_has_return: bool) -> HrResult<bool> {
        if self.is_current_block_filled() {
            return Ok(true);
        }

        match stmt {
            Stmt::VarDecl {
                name, value, ty, ..
            } => {
                let val = self.translate_expr_with_expected(value, ty.as_ref())?;
                if self.addr_taken_vars.contains(name) {
                    let slot = self.builder.create_sized_stack_slot(StackSlotData::new(
                        StackSlotKind::ExplicitSlot,
                        8,
                        3,
                    ));
                    let addr = self.builder.ins().stack_addr(I64, slot, 0);
                    self.builder.ins().store(MemFlagsData::new(), val, addr, 0);
                    self.local_slots.insert(name.clone(), slot);
                } else {
                    self.local_slots.remove(name.as_str());
                }

                let var = self.builder.declare_var(I64);
                self.builder.def_var(var, val);
                self.locals.insert(name.clone(), var);

                let inferred_ty = if let Some(inferred) = self.infer_expr_type(value) {
                    match ty {
                        Some(t) if *t != HrType::Int => t.clone(),
                        _ => inferred,
                    }
                } else {
                    match ty {
                        Some(t) => t.clone(),
                        None => HrType::Int,
                    }
                };
                self.local_types.insert(name.clone(), inferred_ty);
                Ok(false)
            }

            Stmt::Destructure {
                pattern,
                ty,
                value,
                is_mutable,
                span,
            } => {
                let lowered = hr_frontend::middle::lower_destructure_stmt(
                    pattern,
                    ty,
                    value,
                    *is_mutable,
                    *span,
                );
                for s in &lowered {
                    if self.translate_stmt(s, fn_has_return)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Stmt::ConstDecl {
                name, value, ty, ..
            } => {
                let val = self.translate_expr_with_expected(value, Some(ty))?;
                if self.addr_taken_vars.contains(name) {
                    let slot = self.builder.create_sized_stack_slot(StackSlotData::new(
                        StackSlotKind::ExplicitSlot,
                        8,
                        3,
                    ));
                    let addr = self.builder.ins().stack_addr(I64, slot, 0);
                    self.builder.ins().store(MemFlagsData::new(), val, addr, 0);
                    self.local_slots.insert(name.clone(), slot);
                } else {
                    self.local_slots.remove(name.as_str());
                }

                let var = self.builder.declare_var(I64);
                self.builder.def_var(var, val);
                self.locals.insert(name.clone(), var);
                self.local_types.insert(name.clone(), ty.clone());
                Ok(false)
            }

            Stmt::Assignment { target, value, .. } => {
                self.translate_assignment(target, value)?;
                Ok(false)
            }

            Stmt::ExprStmt { expr, .. } => {
                self.translate_expr(expr)?;
                Ok(false)
            }

            Stmt::Print { expr, .. } => {
                let val = self.translate_expr(expr)?;
                if self.expr_is_string(expr) {
                    self.call_extern("hr_print_str", &[val])?;
                } else {
                    self.call_extern("hr_print_int", &[val])?;
                }
                Ok(false)
            }

            Stmt::PrintErr { expr, .. } => {
                let val = self.translate_expr(expr)?;
                if self.expr_is_string(expr) {
                    self.call_extern("hr_print_err_str", &[val])?;
                } else if self.expr_is_bool(expr) {
                    let s_ptr = self.call_extern_ret("hr_bool_to_str", &[val])?;
                    self.call_extern("hr_print_err_str", &[s_ptr])?;
                } else {
                    self.call_extern("hr_print_err_i64", &[val])?;
                }
                Ok(false)
            }

            Stmt::Return { value, .. } => {
                if let Some(val_expr) = value {
                    let expected = self.current_return_type.clone();
                    let val = self.translate_expr_with_expected(val_expr, expected.as_ref())?;
                    self.builder.ins().return_(&[val]);
                } else if fn_has_return {
                    let zero = self.builder.ins().iconst(I64, 0);
                    self.builder.ins().return_(&[zero]);
                } else {
                    self.builder.ins().return_(&[]);
                }
                Ok(true)
            }

            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => self.translate_if(
                condition,
                then_body,
                else_if_clauses,
                else_body,
                fn_has_return,
            ),

            Stmt::While {
                condition, body, ..
            } => self.translate_while(condition, body, fn_has_return),

            Stmt::Loop { body, .. } => self.translate_loop(body, fn_has_return),

            Stmt::For {
                variable,
                iterable,
                body,
                ..
            } => self.translate_for(variable, iterable, body, fn_has_return),

            Stmt::Break { .. } => {
                if let Some(&(break_block, _)) = self.loop_stack.last() {
                    self.builder.ins().jump(break_block, &[]);
                    Ok(true)
                } else {
                    Ok(false)
                }
            }

            Stmt::Continue { .. } => {
                if let Some(&(_, continue_block)) = self.loop_stack.last() {
                    self.builder.ins().jump(continue_block, &[]);
                    Ok(true)
                } else {
                    Ok(false)
                }
            }

            Stmt::Block { stmts, .. } => self.translate_scoped_stmt_list(stmts, fn_has_return),

            Stmt::Match {
                scrutinee, arms, ..
            } => self.translate_match_stmt(scrutinee, arms, fn_has_return),

            other => Err(vec![HrError::new(
                hr_frontend::error::ErrorKind::Runtime,
                format!("Unsupported statement in Cranelift JIT backend: {other:?}"),
                Some(other.span()),
            )]),
        }
    }

    fn translate_match_stmt(
        &mut self,
        scrutinee: &Expr,
        arms: &[hr_frontend::ast::MatchArm],
        fn_has_return: bool,
    ) -> HrResult<bool> {
        use hr_frontend::ast::Pattern;
        let scrut_val = self.translate_expr(scrutinee)?;
        let merge_block = self.builder.create_block();

        for arm in arms {
            let arm_block = self.builder.create_block();
            let next_block = self.builder.create_block();
            match &arm.pattern {
                Pattern::Wildcard | Pattern::Ident(_) => {
                    self.builder.ins().jump(arm_block, &[]);
                }
                Pattern::Literal(lit_expr) => {
                    let lit_val = self.translate_expr(lit_expr)?;
                    let eq = self.builder.ins().icmp(IntCC::Equal, scrut_val, lit_val);
                    self.builder.ins().brif(eq, arm_block, &[], next_block, &[]);
                }
                other => {
                    return Err(vec![HrError::new(
                        hr_frontend::error::ErrorKind::Runtime,
                        format!("Unsupported match pattern in Cranelift JIT backend: {other:?}"),
                        Some(arm.span),
                    )]);
                }
            }
            self.builder.switch_to_block(arm_block);
            self.builder.seal_block(arm_block);
            let saved_locals = self.locals.clone();
            let saved_slots = self.local_slots.clone();
            if let Pattern::Ident(name) = &arm.pattern {
                let var = self.builder.declare_var(I64);
                self.builder.def_var(var, scrut_val);
                self.locals.insert(name.clone(), var);
            }
            let arm_term = self.translate_scoped_stmt_list(&arm.body, fn_has_return)?;
            self.locals = saved_locals;
            self.local_slots = saved_slots;
            if !arm_term {
                self.builder.ins().jump(merge_block, &[]);
            }
            self.builder.switch_to_block(next_block);
            self.builder.seal_block(next_block);
        }
        self.builder.ins().jump(merge_block, &[]);
        self.builder.switch_to_block(merge_block);
        self.builder.seal_block(merge_block);
        Ok(false)
    }

    fn translate_assignment(&mut self, target: &Expr, value: &Expr) -> HrResult<()> {
        let expected_ty = self.infer_expr_type(target);
        match target {
            Expr::Ident { name, .. } => {
                let val = self.translate_expr_with_expected(value, expected_ty.as_ref())?;
                if let Some(&slot) = self.local_slots.get(name.as_str()) {
                    let addr = self.builder.ins().stack_addr(I64, slot, 0);
                    self.builder.ins().store(MemFlagsData::new(), val, addr, 0);
                }
                if let Some(&var) = self.locals.get(name.as_str()) {
                    self.builder.def_var(var, val);
                }
            }
            Expr::FieldAccess { object, field, .. } => {
                let val = self.translate_expr_with_expected(value, expected_ty.as_ref())?;
                let base_addr = self.translate_field_base_addr(object)?;
                let offset = self.lookup_field_offset(object, field)?;
                let field_addr = if offset != 0 {
                    self.builder.ins().iadd_imm_s(base_addr, offset as i64)
                } else {
                    base_addr
                };
                self.builder
                    .ins()
                    .store(MemFlagsData::new(), val, field_addr, 0);
            }
            Expr::Deref {
                value: ptr_expr, ..
            } => {
                let val = self.translate_expr_with_expected(value, expected_ty.as_ref())?;
                let ptr = self.translate_expr(ptr_expr)?;
                self.builder.ins().store(MemFlagsData::new(), val, ptr, 0);
            }
            Expr::Index { object, index, .. } => {
                let effective_index = match index.as_ref() {
                    Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
                    other => other,
                };
                let obj_val = self.translate_expr(object)?;
                let idx_val = self.translate_expr(effective_index)?;
                let val = self.translate_expr_with_expected(value, expected_ty.as_ref())?;

                let obj_ty = self.infer_expr_type(object).map(|t| self.unwrap_cl_type(t));
                let is_hashmap = self.expr_is_string(effective_index)
                    || matches!(obj_ty, Some(HrType::HashMap(..)));
                if is_hashmap {
                    let k_is_str = matches!(
                        obj_ty,
                        Some(HrType::HashMap(ref k, _))
                            if *self.compiler.resolve_type_alias(k) == HrType::Str
                    ) || self.expr_is_string(effective_index);
                    let v_is_str = matches!(
                        obj_ty,
                        Some(HrType::HashMap(_, ref v))
                            if *self.compiler.resolve_type_alias(v) == HrType::Str
                    ) || self.expr_is_string(value);
                    if let Some(HrType::HashMap(ref k, ref v)) = obj_ty {
                        if **k == HrType::Void && **v == HrType::Void {
                            if let Expr::Ident { name, .. } = object.as_ref() {
                                let kt = if k_is_str { HrType::Str } else { HrType::Int };
                                let vt = match self.infer_expr_type(value) {
                                    Some(t) => t,
                                    None if v_is_str => HrType::Str,
                                    None => HrType::Int,
                                };
                                self.local_types.insert(
                                    name.clone(),
                                    HrType::HashMap(Box::new(kt), Box::new(vt)),
                                );
                            }
                        }
                    }
                    let sym = match (k_is_str, v_is_str) {
                        (true, true) => "hr_hashmap_insert",
                        (true, false) => "hr_hashmap_insert_word",
                        (false, true) => "hr_hashmap_insert_int_str",
                        (false, false) => "hr_hashmap_insert_int_word",
                    };
                    self.call_extern(sym, &[obj_val, idx_val, val])?;
                } else if self.expr_is_string(value) {
                    self.call_extern("hr_array_set_str", &[obj_val, idx_val, val])?;
                } else {
                    self.call_extern("hr_array_set_int", &[obj_val, idx_val, val])?;
                }
            }
            _ => {
                return Err(vec![HrError::new(
                    hr_frontend::error::ErrorKind::Type,
                    "Unsupported assignment target in Cranelift backend",
                    None,
                )]);
            }
        }
        Ok(())
    }

    fn translate_if(
        &mut self,
        condition: &Expr,
        then_body: &[Stmt],
        else_if_clauses: &[(Expr, Vec<Stmt>)],
        else_body: &Option<Vec<Stmt>>,
        fn_has_return: bool,
    ) -> HrResult<bool> {
        let cond = self.translate_expr(condition)?;
        let then_block = self.builder.create_block();
        let merge_block = self.builder.create_block();

        if else_if_clauses.is_empty() && else_body.is_none() {
            self.builder
                .ins()
                .brif(cond, then_block, &[], merge_block, &[]);

            self.builder.switch_to_block(then_block);
            self.builder.seal_block(then_block);
            let then_term = self.translate_scoped_stmt_list(then_body, fn_has_return)?;
            if !then_term && !self.is_current_block_filled() {
                self.builder.ins().jump(merge_block, &[]);
            }

            self.builder.switch_to_block(merge_block);
            self.builder.seal_block(merge_block);
            return Ok(false);
        }

        let mut merge_reachable = false;
        let first_else = self.builder.create_block();
        self.builder
            .ins()
            .brif(cond, then_block, &[], first_else, &[]);

        self.builder.switch_to_block(then_block);
        self.builder.seal_block(then_block);
        let then_term = self.translate_scoped_stmt_list(then_body, fn_has_return)?;
        if !then_term && !self.is_current_block_filled() {
            self.builder.ins().jump(merge_block, &[]);
            merge_reachable = true;
        }

        let mut cur_else = first_else;
        for (idx, (eif_cond, eif_body)) in else_if_clauses.iter().enumerate() {
            self.builder.switch_to_block(cur_else);
            self.builder.seal_block(cur_else);
            let eif_cond_val = self.translate_expr(eif_cond)?;
            let eif_then = self.builder.create_block();
            let has_more = idx + 1 < else_if_clauses.len() || else_body.is_some();
            let next_else = if has_more {
                self.builder.create_block()
            } else {
                merge_reachable = true;
                merge_block
            };

            self.builder
                .ins()
                .brif(eif_cond_val, eif_then, &[], next_else, &[]);

            self.builder.switch_to_block(eif_then);
            self.builder.seal_block(eif_then);
            let eif_term = self.translate_scoped_stmt_list(eif_body, fn_has_return)?;
            if !eif_term && !self.is_current_block_filled() {
                self.builder.ins().jump(merge_block, &[]);
                merge_reachable = true;
            }
            cur_else = next_else;
        }

        if let Some(eb) = else_body {
            self.builder.switch_to_block(cur_else);
            self.builder.seal_block(cur_else);
            let else_term = self.translate_scoped_stmt_list(eb, fn_has_return)?;
            if !else_term && !self.is_current_block_filled() {
                self.builder.ins().jump(merge_block, &[]);
                merge_reachable = true;
            }
        }

        if merge_reachable {
            self.builder.switch_to_block(merge_block);
            self.builder.seal_block(merge_block);
            Ok(false)
        } else {
            self.builder.seal_block(merge_block);
            Ok(true)
        }
    }

    fn translate_while(
        &mut self,
        condition: &Expr,
        body: &[Stmt],
        fn_has_return: bool,
    ) -> HrResult<bool> {
        let header_block = self.builder.create_block();
        let body_block = self.builder.create_block();
        let exit_block = self.builder.create_block();

        self.builder.ins().jump(header_block, &[]);

        self.builder.switch_to_block(header_block);
        let cond = self.translate_expr(condition)?;
        self.builder
            .ins()
            .brif(cond, body_block, &[], exit_block, &[]);

        self.loop_stack.push((exit_block, header_block));

        self.builder.switch_to_block(body_block);
        self.builder.seal_block(body_block);
        let body_res = self.translate_scoped_stmt_list(body, fn_has_return);
        self.loop_stack.pop();
        let body_term = body_res?;

        if !body_term && !self.is_current_block_filled() {
            self.builder.ins().jump(header_block, &[]);
        }

        self.builder.seal_block(header_block);
        self.builder.switch_to_block(exit_block);
        self.builder.seal_block(exit_block);
        Ok(false)
    }

    fn translate_loop(&mut self, body: &[Stmt], fn_has_return: bool) -> HrResult<bool> {
        let loop_block = self.builder.create_block();
        let exit_block = self.builder.create_block();

        self.builder.ins().jump(loop_block, &[]);
        self.builder.switch_to_block(loop_block);

        self.loop_stack.push((exit_block, loop_block));
        let body_res = self.translate_scoped_stmt_list(body, fn_has_return);
        self.loop_stack.pop();
        let body_term = body_res?;

        if !body_term && !self.is_current_block_filled() {
            self.builder.ins().jump(loop_block, &[]);
        }

        self.builder.seal_block(loop_block);
        self.builder.switch_to_block(exit_block);
        self.builder.seal_block(exit_block);
        Ok(false)
    }

    fn translate_for(
        &mut self,
        variable: &str,
        iterable: &Expr,
        body: &[Stmt],
        fn_has_return: bool,
    ) -> HrResult<bool> {
        let prev_slot = self.local_slots.get(variable).copied();
        let prev_var = self.locals.get(variable).copied();
        let prev_ty = self.local_types.get(variable).cloned();

        let res = match iterable {
            Expr::Range { start, end, .. } => {
                self.translate_for_range(variable, start, end, false, body, fn_has_return)
            }
            Expr::RangeInclusive { start, end, .. } => {
                self.translate_for_range(variable, start, end, true, body, fn_has_return)
            }
            _ => self.translate_for_array(variable, iterable, body, fn_has_return),
        };

        if let Some(s) = prev_slot {
            self.local_slots.insert(String::from(variable), s);
        } else {
            self.local_slots.remove(variable);
        }
        if let Some(v) = prev_var {
            self.locals.insert(String::from(variable), v);
        } else {
            self.locals.remove(variable);
        }
        if let Some(t) = prev_ty {
            self.local_types.insert(String::from(variable), t);
        } else {
            self.local_types.remove(variable);
        }

        res
    }

    fn translate_for_range(
        &mut self,
        variable: &str,
        start: &Expr,
        end: &Expr,
        inclusive: bool,
        body: &[Stmt],
        fn_has_return: bool,
    ) -> HrResult<bool> {
        let start_val = self.translate_expr(start)?;
        let end_val = self.translate_expr(end)?;

        let idx_slot = if self.addr_taken_vars.contains(variable) {
            let slot = self.builder.create_sized_stack_slot(StackSlotData::new(
                StackSlotKind::ExplicitSlot,
                8,
                3,
            ));
            let idx_addr_init = self.builder.ins().stack_addr(I64, slot, 0);
            self.builder
                .ins()
                .store(MemFlagsData::new(), start_val, idx_addr_init, 0);
            self.local_slots.insert(String::from(variable), slot);
            Some(slot)
        } else {
            self.local_slots.remove(variable);
            None
        };

        let loop_var = self.builder.declare_var(I64);
        self.builder.def_var(loop_var, start_val);
        self.locals.insert(String::from(variable), loop_var);
        self.local_types.insert(String::from(variable), HrType::Int);

        let header_blk = self.builder.create_block();
        let body_blk = self.builder.create_block();
        let step_blk = self.builder.create_block();
        let exit_blk = self.builder.create_block();

        if inclusive {
            let entry_cmp =
                self.builder
                    .ins()
                    .icmp(IntCC::SignedLessThanOrEqual, start_val, end_val);
            self.builder
                .ins()
                .brif(entry_cmp, body_blk, &[], exit_blk, &[]);
            self.builder.seal_block(header_blk);

            self.loop_stack.push((exit_blk, step_blk));
            self.builder.switch_to_block(body_blk);
            if let Some(slot) = idx_slot {
                let addr_body = self.builder.ins().stack_addr(I64, slot, 0);
                let cur_val = self
                    .builder
                    .ins()
                    .load(I64, MemFlagsData::new(), addr_body, 0);
                self.builder.def_var(loop_var, cur_val);
            }
            let body_res = self.translate_scoped_stmt_list(body, fn_has_return);
            self.loop_stack.pop();
            let body_term = body_res?;

            if !body_term && !self.is_current_block_filled() {
                self.builder.ins().jump(step_blk, &[]);
            }

            let adv_blk = self.builder.create_block();
            self.builder.switch_to_block(step_blk);
            self.builder.seal_block(step_blk);
            let prev_val = match idx_slot {
                Some(slot) => {
                    let addr_step = self.builder.ins().stack_addr(I64, slot, 0);
                    self.builder
                        .ins()
                        .load(I64, MemFlagsData::new(), addr_step, 0)
                }
                None => self.builder.use_var(loop_var),
            };
            let done = self
                .builder
                .ins()
                .icmp(IntCC::SignedGreaterThanOrEqual, prev_val, end_val);
            self.builder.ins().brif(done, exit_blk, &[], adv_blk, &[]);

            self.builder.switch_to_block(adv_blk);
            self.builder.seal_block(adv_blk);
            let next_val = self.builder.ins().iadd_imm_s(prev_val, 1);
            if let Some(slot) = idx_slot {
                let addr_adv = self.builder.ins().stack_addr(I64, slot, 0);
                self.builder
                    .ins()
                    .store(MemFlagsData::new(), next_val, addr_adv, 0);
            }
            self.builder.def_var(loop_var, next_val);
            self.builder.ins().jump(body_blk, &[]);

            self.builder.seal_block(body_blk);
            self.builder.switch_to_block(exit_blk);
            self.builder.seal_block(exit_blk);
            return Ok(false);
        }

        self.builder.ins().jump(header_blk, &[]);

        self.builder.switch_to_block(header_blk);
        let cur_val = match idx_slot {
            Some(slot) => {
                let addr_hdr = self.builder.ins().stack_addr(I64, slot, 0);
                let v = self
                    .builder
                    .ins()
                    .load(I64, MemFlagsData::new(), addr_hdr, 0);
                self.builder.def_var(loop_var, v);
                v
            }
            None => self.builder.use_var(loop_var),
        };
        let cmp = self
            .builder
            .ins()
            .icmp(IntCC::SignedLessThan, cur_val, end_val);
        self.builder.ins().brif(cmp, body_blk, &[], exit_blk, &[]);

        self.loop_stack.push((exit_blk, step_blk));
        self.builder.switch_to_block(body_blk);
        self.builder.seal_block(body_blk);
        let body_res = self.translate_scoped_stmt_list(body, fn_has_return);
        self.loop_stack.pop();
        let body_term = body_res?;

        if !body_term && !self.is_current_block_filled() {
            self.builder.ins().jump(step_blk, &[]);
        }

        self.builder.switch_to_block(step_blk);
        self.builder.seal_block(step_blk);
        let prev_val = match idx_slot {
            Some(slot) => {
                let addr_step = self.builder.ins().stack_addr(I64, slot, 0);
                self.builder
                    .ins()
                    .load(I64, MemFlagsData::new(), addr_step, 0)
            }
            None => self.builder.use_var(loop_var),
        };
        let next_val = self.builder.ins().iadd_imm_s(prev_val, 1);
        if let Some(slot) = idx_slot {
            let addr_step = self.builder.ins().stack_addr(I64, slot, 0);
            self.builder
                .ins()
                .store(MemFlagsData::new(), next_val, addr_step, 0);
        }
        self.builder.def_var(loop_var, next_val);
        self.builder.ins().jump(header_blk, &[]);

        self.builder.seal_block(header_blk);
        self.builder.switch_to_block(exit_blk);
        self.builder.seal_block(exit_blk);
        Ok(false)
    }

    fn translate_for_array(
        &mut self,
        variable: &str,
        iterable: &Expr,
        body: &[Stmt],
        fn_has_return: bool,
    ) -> HrResult<bool> {
        let elem_hr_ty = match self
            .infer_expr_type(iterable)
            .map(|t| self.unwrap_cl_type(t))
        {
            Some(HrType::Array(inner)) => self.compiler.resolve_type_alias(&inner).clone(),
            _ => HrType::Int,
        };
        let is_str_elem = elem_hr_ty == HrType::Str;
        let mut arr_handle = self.translate_expr(iterable)?;
        let mut iter_cur_ty = self
            .infer_expr_type(iterable)
            .map(|t| self.compiler.resolve_type_alias(&t).clone());
        while let Some(HrType::Ref(inner, _) | HrType::RefMut(inner, _)) = iter_cur_ty {
            arr_handle = self
                .builder
                .ins()
                .load(I64, MemFlagsData::new(), arr_handle, 0);
            iter_cur_ty = Some(self.compiler.resolve_type_alias(&inner).clone());
        }
        let arr_len = self.call_extern_ret("hr_array_len", &[arr_handle])?;

        let zero = self.builder.ins().iconst(I64, 0);
        let cursor_var = self.builder.declare_var(I64);
        self.builder.def_var(cursor_var, zero);

        let elem_slot = if self.addr_taken_vars.contains(variable) {
            let slot = self.builder.create_sized_stack_slot(StackSlotData::new(
                StackSlotKind::ExplicitSlot,
                8,
                3,
            ));
            let e_addr_init = self.builder.ins().stack_addr(I64, slot, 0);
            self.builder
                .ins()
                .store(MemFlagsData::new(), zero, e_addr_init, 0);
            self.local_slots.insert(String::from(variable), slot);
            Some(slot)
        } else {
            self.local_slots.remove(variable);
            None
        };

        let elem_var = self.builder.declare_var(I64);
        self.builder.def_var(elem_var, zero);
        self.locals.insert(String::from(variable), elem_var);
        self.local_types.insert(String::from(variable), elem_hr_ty);

        let header_blk = self.builder.create_block();
        let body_blk = self.builder.create_block();
        let step_blk = self.builder.create_block();
        let exit_blk = self.builder.create_block();

        self.builder.ins().jump(header_blk, &[]);

        self.builder.switch_to_block(header_blk);
        let cur_idx = self.builder.use_var(cursor_var);
        let cmp = self
            .builder
            .ins()
            .icmp(IntCC::SignedLessThan, cur_idx, arr_len);
        self.builder.ins().brif(cmp, body_blk, &[], exit_blk, &[]);

        self.loop_stack.push((exit_blk, step_blk));
        self.builder.switch_to_block(body_blk);
        self.builder.seal_block(body_blk);

        let idx_val = self.builder.use_var(cursor_var);
        let elem_val = if is_str_elem {
            self.call_extern_ret("hr_array_get_str", &[arr_handle, idx_val])?
        } else {
            self.call_extern_ret("hr_array_get_int", &[arr_handle, idx_val])?
        };
        if let Some(slot) = elem_slot {
            let e_addr_body = self.builder.ins().stack_addr(I64, slot, 0);
            self.builder
                .ins()
                .store(MemFlagsData::new(), elem_val, e_addr_body, 0);
        }
        self.builder.def_var(elem_var, elem_val);

        let body_res = self.translate_scoped_stmt_list(body, fn_has_return);
        self.loop_stack.pop();
        let body_term = body_res?;

        if !body_term && !self.is_current_block_filled() {
            self.builder.ins().jump(step_blk, &[]);
        }

        self.builder.switch_to_block(step_blk);
        self.builder.seal_block(step_blk);
        let prev_idx = self.builder.use_var(cursor_var);
        let next_idx = self.builder.ins().iadd_imm_s(prev_idx, 1);
        self.builder.def_var(cursor_var, next_idx);
        self.builder.ins().jump(header_blk, &[]);

        self.builder.seal_block(header_blk);
        self.builder.switch_to_block(exit_blk);
        self.builder.seal_block(exit_blk);
        Ok(false)
    }
}
