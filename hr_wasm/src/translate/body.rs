//! Function-level WebAssembly control-flow, call, and bulk-memory lowering.

use alloc::vec::Vec;

use cranelift_codegen::{
    ir::{
        condcodes::IntCC, types, AbiParam, BlockCall, Function, InstBuilder, JumpTableData,
        MemFlags, Signature, UserFuncName,
    },
    isa::CallConv,
    Context,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use wasmparser::{FuncType, Operator, ValType};

use super::{
    canonical_sig_index, get_active_call_depth_ptr, get_active_func_addrs_ptr, hr_wasm_memory_copy,
    hr_wasm_memory_fill, hr_wasm_memory_grow, hr_wasm_memory_size,
    hr_wasm_trap_call_stack_exhausted, ops::lower_non_control_op, resolve_block_type,
    values_to_block_args, wasm_ty, ControlFrame, ValueStack, MAX_CALL_DEPTH, TRAP_BAD_SIGNATURE,
    TRAP_CALL_STACK_EXHAUSTED, TRAP_INDIRECT_CALL_TO_NULL, TRAP_TABLE_OUT_OF_BOUNDS,
    TRAP_UNREACHABLE, WASM_FUNC_ADDRS_LIMIT, WASM_GLOBALS, WASM_GLOBALS_LIMIT, WASM_TABLE,
    WASM_TABLE_LIMIT, WASM_TABLE_TYPES,
};

/// Maximum number of local variables per Wasm function accepted by the JIT.
const MAX_FUNCTION_LOCALS: usize = 4096;
/// Maximum live WebAssembly operand-stack slots permitted inside a single function body.
const MAX_OPERAND_STACK_SLOTS: usize = 4096;
/// Conservative worst-case native stack bytes represented by 1 `MAX_CALL_DEPTH` budget unit
/// (`512 * 512 B = 256 KiB` total call-stack ceiling across recursive Wasm frames).
const STACK_BYTES_PER_DEPTH_UNIT: usize = 512;
/// Worst-case bytes per declared Wasm local variable when spilled to the stack frame.
const SPILL_BYTES_PER_LOCAL: usize = 8;
/// Worst-case bytes per live operand-stack value held across calls/branches (incl. alignment).
const SPILL_BYTES_PER_OPERAND_SLOT: usize = 16;
/// Worst-case bytes per nested structured control block with merge block-params.
const SPILL_BYTES_PER_CONTROL_SLOT: usize = 8;

/// Computes the conservative call-depth step charged by a single activation of `body`,
/// accounting for declared locals, peak Wasm operand-stack height (including values held live
/// across recursive calls that force Cranelift stack spills), and structured control nesting.
pub(crate) fn compute_frame_budget_step(
    body: &wasmparser::FunctionBody<'_>,
    declared_locals: usize,
    mod_ctx: &ModuleTypeCtx<'_>,
) -> Result<u32, &'static str> {
    let reader = body
        .get_operators_reader()
        .map_err(|err| super::log_compile_err("ops reader error", err))?;
    let mut cur_stack: usize = 0;
    let mut peak_stack: usize = 0;
    let mut peak_live_at_call: usize = 0;
    let mut ctrl_heights: Vec<(usize, usize)> = Vec::new();
    let mut peak_ctrl: usize = 1;
    let mut unreachable_depth: u32 = 0;
    let mut has_calls = false;

    let func_sig = |fidx: u32| -> (usize, usize) {
        let tidx_opt = if fidx < mod_ctx.import_count {
            mod_ctx.import_type_indices.get(fidx as usize)
        } else {
            mod_ctx
                .type_indices
                .get((fidx - mod_ctx.import_count) as usize)
        };
        let Some(&tidx) = tidx_opt else {
            return (0, 0);
        };
        let Some(ft) = mod_ctx.all_types.get(tidx as usize) else {
            return (0, 0);
        };
        (ft.params().len(), ft.results().len())
    };

    for op in reader {
        let op = op.map_err(|err| super::log_compile_err("wasm op decode error", err))?;
        if unreachable_depth > 0 {
            match op {
                Operator::Block { .. } | Operator::Loop { .. } | Operator::If { .. } => {
                    unreachable_depth += 1;
                }
                Operator::Else if unreachable_depth == 1 => {
                    unreachable_depth = 0;
                    if let Some(&(entry_h, _)) = ctrl_heights.last() {
                        cur_stack = entry_h;
                    }
                }
                Operator::End => {
                    unreachable_depth -= 1;
                    if unreachable_depth == 0 {
                        if let Some((entry_h, res_n)) = ctrl_heights.pop() {
                            cur_stack = entry_h.saturating_add(res_n);
                            peak_stack = peak_stack.max(cur_stack);
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let (pops, pushes): (usize, usize) = match op {
            Operator::Nop | Operator::LocalTee { .. } => (0, 0),
            Operator::Unreachable | Operator::Return | Operator::Br { .. } => {
                unreachable_depth = 1;
                continue;
            }
            Operator::BrTable { .. } => {
                cur_stack = cur_stack.saturating_sub(1);
                unreachable_depth = 1;
                continue;
            }
            Operator::Block { blockty } | Operator::Loop { blockty } => {
                let res_n = resolve_block_type(blockty, mod_ctx.all_types)?.len();
                ctrl_heights.push((cur_stack, res_n));
                peak_ctrl = peak_ctrl.max(ctrl_heights.len() + 1);
                continue;
            }
            Operator::If { blockty } => {
                cur_stack = cur_stack.saturating_sub(1);
                let res_n = resolve_block_type(blockty, mod_ctx.all_types)?.len();
                ctrl_heights.push((cur_stack, res_n));
                peak_ctrl = peak_ctrl.max(ctrl_heights.len() + 1);
                continue;
            }
            Operator::Else => {
                if let Some(&(entry_h, _)) = ctrl_heights.last() {
                    cur_stack = entry_h;
                }
                continue;
            }
            Operator::End => {
                if let Some((entry_h, res_n)) = ctrl_heights.pop() {
                    cur_stack = entry_h.saturating_add(res_n);
                    peak_stack = peak_stack.max(cur_stack);
                }
                continue;
            }
            Operator::Call { function_index } => {
                has_calls = true;
                let (p, r) = func_sig(function_index);
                let live_across = cur_stack.saturating_sub(p);
                peak_live_at_call = peak_live_at_call.max(live_across);
                (p, r)
            }
            Operator::CallIndirect { type_index, .. } => {
                has_calls = true;
                let (p, r) = mod_ctx
                    .all_types
                    .get(type_index as usize)
                    .map_or((0, 0), |ft| (ft.params().len(), ft.results().len()));
                let total_pop = p.saturating_add(1);
                let live_across = cur_stack.saturating_sub(total_pop);
                peak_live_at_call = peak_live_at_call.max(live_across);
                (total_pop, r)
            }
            Operator::I32Const { .. }
            | Operator::I64Const { .. }
            | Operator::F32Const { .. }
            | Operator::F64Const { .. }
            | Operator::LocalGet { .. }
            | Operator::GlobalGet { .. }
            | Operator::MemorySize { .. }
            | Operator::RefNull { .. }
            | Operator::RefFunc { .. } => (0, 1),
            Operator::Drop
            | Operator::BrIf { .. }
            | Operator::LocalSet { .. }
            | Operator::GlobalSet { .. } => (1, 0),
            Operator::Select | Operator::TypedSelect { .. } => (3, 1),
            Operator::MemoryFill { .. } | Operator::MemoryCopy { .. } => {
                peak_live_at_call = peak_live_at_call.max(cur_stack.saturating_sub(3));
                (3, 0)
            }
            Operator::I32Store { .. }
            | Operator::I64Store { .. }
            | Operator::F32Store { .. }
            | Operator::F64Store { .. }
            | Operator::I32Store8 { .. }
            | Operator::I32Store16 { .. }
            | Operator::I64Store8 { .. }
            | Operator::I64Store16 { .. }
            | Operator::I64Store32 { .. } => (2, 0),
            Operator::I32Eqz
            | Operator::I64Eqz
            | Operator::I32Clz
            | Operator::I32Ctz
            | Operator::I32Popcnt
            | Operator::I64Clz
            | Operator::I64Ctz
            | Operator::I64Popcnt
            | Operator::F32Abs
            | Operator::F32Neg
            | Operator::F32Ceil
            | Operator::F32Floor
            | Operator::F32Trunc
            | Operator::F32Nearest
            | Operator::F32Sqrt
            | Operator::F64Abs
            | Operator::F64Neg
            | Operator::F64Ceil
            | Operator::F64Floor
            | Operator::F64Trunc
            | Operator::F64Nearest
            | Operator::F64Sqrt
            | Operator::I32WrapI64
            | Operator::I32TruncF32S
            | Operator::I32TruncF32U
            | Operator::I32TruncF64S
            | Operator::I32TruncF64U
            | Operator::I64ExtendI32S
            | Operator::I64ExtendI32U
            | Operator::I64TruncF32S
            | Operator::I64TruncF32U
            | Operator::I64TruncF64S
            | Operator::I64TruncF64U
            | Operator::F32ConvertI32S
            | Operator::F32ConvertI32U
            | Operator::F32ConvertI64S
            | Operator::F32ConvertI64U
            | Operator::F32DemoteF64
            | Operator::F64ConvertI32S
            | Operator::F64ConvertI32U
            | Operator::F64ConvertI64S
            | Operator::F64ConvertI64U
            | Operator::F64PromoteF32
            | Operator::I32ReinterpretF32
            | Operator::I64ReinterpretF64
            | Operator::F32ReinterpretI32
            | Operator::F64ReinterpretI64
            | Operator::I32Extend8S
            | Operator::I32Extend16S
            | Operator::I64Extend8S
            | Operator::I64Extend16S
            | Operator::I64Extend32S
            | Operator::I32TruncSatF32S
            | Operator::I32TruncSatF32U
            | Operator::I32TruncSatF64S
            | Operator::I32TruncSatF64U
            | Operator::I64TruncSatF32S
            | Operator::I64TruncSatF32U
            | Operator::I64TruncSatF64S
            | Operator::I64TruncSatF64U
            | Operator::I32Load { .. }
            | Operator::I64Load { .. }
            | Operator::F32Load { .. }
            | Operator::F64Load { .. }
            | Operator::I32Load8S { .. }
            | Operator::I32Load8U { .. }
            | Operator::I32Load16S { .. }
            | Operator::I32Load16U { .. }
            | Operator::I64Load8S { .. }
            | Operator::I64Load8U { .. }
            | Operator::I64Load16S { .. }
            | Operator::I64Load16U { .. }
            | Operator::I64Load32S { .. }
            | Operator::I64Load32U { .. }
            | Operator::MemoryGrow { .. } => (1, 1),
            _ => (2, 1),
        };
        cur_stack = cur_stack.saturating_sub(pops).saturating_add(pushes);
        peak_stack = peak_stack.max(cur_stack);
        if peak_stack > MAX_OPERAND_STACK_SLOTS {
            return Err("function operand stack depth exceeds MAX_OPERAND_STACK_SLOTS");
        }
    }

    // Account for declared locals, worst-case operand stack height, call-clobbered live spills,
    // and nested block-merge state so neither huge-local nor deep-operand recursive functions can
    // exhaust the native stack before hitting `MAX_CALL_DEPTH`.
    let effective_operand_spills = peak_stack.max(peak_live_at_call.saturating_mul(2));
    let estimated_spill_bytes = declared_locals
        .saturating_mul(SPILL_BYTES_PER_LOCAL)
        .saturating_add(effective_operand_spills.saturating_mul(SPILL_BYTES_PER_OPERAND_SLOT))
        .saturating_add(
            peak_ctrl
                .saturating_sub(1)
                .saturating_mul(SPILL_BYTES_PER_CONTROL_SLOT),
        );
    let extra_units = (estimated_spill_bytes / STACK_BYTES_PER_DEPTH_UNIT) as u32;
    if !has_calls && extra_units == 0 {
        return Ok(0);
    }
    Ok(1u32.saturating_add(extra_units).min(MAX_CALL_DEPTH))
}

/// Emit fast inline decrement of the per-instance call-depth counter on function return.
#[inline]
fn emit_call_depth_leave(builder: &mut FunctionBuilder<'_>, depth_ptr: u64, depth_step: i64) {
    if depth_step == 0 {
        return;
    }
    let addr = builder.ins().iconst(types::I64, depth_ptr as i64);
    let cur = builder.ins().load(types::I32, MemFlags::new(), addr, 0);
    let next = builder.ins().iadd_imm(cur, -depth_step);
    builder.ins().store(MemFlags::new(), next, addr, 0);
}

/// Module-wide type and import metadata passed to [`compile_function_body`].
pub(super) struct ModuleTypeCtx<'a> {
    pub all_types: &'a [FuncType],
    pub type_indices: &'a [u32],
    pub import_type_indices: &'a [u32],
    pub import_count: u32,
    pub memory_base: u64,
    pub global_types: &'a [u8],
}

fn control_frame_at(
    control_stack: &[ControlFrame],
    relative_depth: u32,
) -> Result<&ControlFrame, &'static str> {
    let idx = control_stack
        .len()
        .checked_sub(1 + relative_depth as usize)
        .ok_or("branch relative_depth out of bounds")?;
    control_stack.get(idx).ok_or("branch target frame missing")
}

/// Compile a single wasm function body to native code.
pub(super) fn compile_function_body(
    body: &wasmparser::FunctionBody<'_>,
    func_type: &FuncType,
    mod_ctx: &ModuleTypeCtx<'_>,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    func_base_addr: u64,
) -> Result<Vec<u8>, &'static str> {
    let all_types = mod_ctx.all_types;
    let type_indices = mod_ctx.type_indices;
    let import_type_indices = mod_ctx.import_type_indices;
    let import_count = mod_ctx.import_count;
    let memory_base = mod_ctx.memory_base;
    let ptr_ty = types::I64;

    let mut sig = Signature::new(CallConv::SystemV);
    for param in func_type.params() {
        sig.params.push(AbiParam::new(wasm_ty(*param)));
    }
    for result in func_type.results() {
        sig.returns.push(AbiParam::new(wasm_ty(*result)));
    }

    let mut func = Function::with_name_signature(UserFuncName::default(), sig);
    let mut func_ctx = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut func, &mut func_ctx);

    let entry_block = builder.create_block();
    builder.append_block_params_for_function_params(entry_block);
    builder.switch_to_block(entry_block);
    builder.seal_block(entry_block);

    let mut locals: Vec<Variable> = Vec::new();
    for (i, param) in func_type.params().iter().enumerate() {
        let var = builder.declare_var(wasm_ty(*param));
        let val = builder.block_params(entry_block)[i];
        builder.def_var(var, val);
        locals.push(var);
    }

    let locals_reader = body
        .get_locals_reader()
        .map_err(|err| super::log_compile_err("locals reader error", err))?;
    let mut declared_locals: usize = func_type.params().len();
    for local in locals_reader {
        let (count, ty) = local.map_err(|err| super::log_compile_err("local decl error", err))?;
        declared_locals = declared_locals.saturating_add(count as usize);
        if declared_locals > MAX_FUNCTION_LOCALS {
            return Err("function local count exceeds MAX_FUNCTION_LOCALS");
        }
        let cl_ty = wasm_ty(ty);
        for _ in 0..count {
            let var = builder.declare_var(cl_ty);
            let zero = match cl_ty {
                types::F32 => builder.ins().f32const(0.0),
                types::F64 => builder.ins().f64const(0.0),
                types::I32 => builder.ins().iconst(types::I32, 0),
                _ => builder.ins().iconst(types::I64, 0),
            };
            builder.def_var(var, zero);
            locals.push(var);
        }
    }

    let depth_ptr = get_active_call_depth_ptr();
    let depth_step_u32 = compute_frame_budget_step(body, declared_locals, mod_ctx)?;
    let depth_step = depth_step_u32 as i64;
    if depth_step_u32 > 0 {
        let depth_limit = MAX_CALL_DEPTH.saturating_sub(depth_step_u32 - 1) as i64;
        let depth_addr = builder.ins().iconst(types::I64, depth_ptr as i64);
        let cur_depth = builder
            .ins()
            .load(types::I32, MemFlags::new(), depth_addr, 0);
        let is_stack_overflow =
            builder
                .ins()
                .icmp_imm(IntCC::UnsignedGreaterThanOrEqual, cur_depth, depth_limit);
        let stack_trap_block = builder.create_block();
        let body_start_block = builder.create_block();
        builder.set_cold_block(stack_trap_block);
        builder.ins().brif(
            is_stack_overflow,
            stack_trap_block,
            &[],
            body_start_block,
            &[],
        );

        builder.seal_block(stack_trap_block);
        builder.switch_to_block(stack_trap_block);
        let trap_sig = Signature::new(CallConv::SystemV);
        let trap_fn_addr = hr_wasm_trap_call_stack_exhausted as *const () as u64;
        let trap_fn_val = builder.ins().iconst(types::I64, trap_fn_addr as i64);
        let trap_sigref = builder.import_signature(trap_sig);
        builder.ins().call_indirect(trap_sigref, trap_fn_val, &[]);
        builder.ins().trap(TRAP_CALL_STACK_EXHAUSTED);

        builder.seal_block(body_start_block);
        builder.switch_to_block(body_start_block);
        let inc_depth = builder.ins().iadd_imm(cur_depth, depth_step);
        builder
            .ins()
            .store(MemFlags::new(), inc_depth, depth_addr, 0);
    }

    let mut value_stack = ValueStack::new();
    let mut control_stack: Vec<ControlFrame> = Vec::new();
    let mut unreachable_depth: u32 = 0;

    let func_exit = builder.create_block();
    let func_result_types: Vec<ValType> = func_type.results().to_vec();
    for vt in &func_result_types {
        builder.append_block_param(func_exit, wasm_ty(*vt));
    }
    control_stack.push(ControlFrame::Block {
        exit: func_exit,
        result_types: func_result_types,
        stack_len: 0,
    });

    let ops_reader = body
        .get_operators_reader()
        .map_err(|err| super::log_compile_err("ops reader error", err))?;

    for op in ops_reader {
        let op = op.map_err(|e| {
            let msg = alloc::format!("[WASM-CC] decode err: {:?}\n", e);
            crate::platform::debug(msg.as_bytes());
            "wasm op decode error"
        })?;

        let mut was_unreachable = false;
        if unreachable_depth > 0 {
            match op {
                Operator::Block { .. } | Operator::Loop { .. } | Operator::If { .. } => {
                    unreachable_depth += 1;
                    continue;
                }
                Operator::End => {
                    unreachable_depth -= 1;
                    if unreachable_depth == 0 {
                        was_unreachable = true;
                    } else {
                        continue;
                    }
                }
                Operator::Else => {
                    if unreachable_depth == 1 {
                        unreachable_depth = 0;
                        was_unreachable = true;
                    } else {
                        continue;
                    }
                }
                _ => continue,
            }
        }

        match op {
            // ── Local & global variables ────────────────────────────────
            Operator::LocalGet { local_index } => {
                let var = *locals
                    .get(local_index as usize)
                    .ok_or("local_index out of bounds")?;
                value_stack.push(builder.use_var(var));
            }
            Operator::LocalSet { local_index } => {
                let var = *locals
                    .get(local_index as usize)
                    .ok_or("local_index out of bounds")?;
                let val = value_stack.pop()?;
                builder.def_var(var, val);
            }
            Operator::LocalTee { local_index } => {
                let var = *locals
                    .get(local_index as usize)
                    .ok_or("local_index out of bounds")?;
                let val = value_stack.peek()?;
                builder.def_var(var, val);
            }
            Operator::GlobalGet { global_index } => {
                let gidx = global_index as usize;
                if gidx >= WASM_GLOBALS_LIMIT {
                    return Err("global_index exceeds WASM_GLOBALS_LIMIT");
                }
                let ty = *mod_ctx
                    .global_types
                    .get(gidx)
                    .ok_or("global_index out of bounds")?;
                let addr = core::ptr::addr_of!(WASM_GLOBALS) as u64 + (gidx as u64) * 8;
                let addr_val = builder.ins().iconst(types::I64, addr as i64);
                let load_ty = match ty {
                    0 => types::I32,
                    1 | 4 => types::I64,
                    2 => types::F32,
                    3 => types::F64,
                    _ => types::I64,
                };
                let val = builder.ins().load(load_ty, MemFlags::new(), addr_val, 0);
                value_stack.push(val);
            }
            Operator::GlobalSet { global_index } => {
                let gidx = global_index as usize;
                if gidx >= WASM_GLOBALS_LIMIT || gidx >= mod_ctx.global_types.len() {
                    return Err("global_index exceeds WASM_GLOBALS_LIMIT");
                }
                let val = value_stack.pop()?;
                let addr = core::ptr::addr_of!(WASM_GLOBALS) as u64 + (gidx as u64) * 8;
                let addr_val = builder.ins().iconst(types::I64, addr as i64);
                builder.ins().store(MemFlags::new(), val, addr_val, 0);
            }

            // ── Memory size/grow & bulk memory ──────────────────────────
            Operator::MemorySize { .. } => {
                let mut msig = Signature::new(CallConv::SystemV);
                msig.returns.push(AbiParam::new(types::I32));
                let addr = hr_wasm_memory_size as *const () as u64;
                let addr_val = builder.ins().iconst(types::I64, addr as i64);
                let sigref = builder.import_signature(msig);
                let call = builder.ins().call_indirect(sigref, addr_val, &[]);
                value_stack.push(builder.inst_results(call)[0]);
            }
            Operator::MemoryGrow { .. } => {
                let delta = value_stack.pop()?;
                let mut msig = Signature::new(CallConv::SystemV);
                msig.params.push(AbiParam::new(types::I32));
                msig.returns.push(AbiParam::new(types::I32));
                let addr = hr_wasm_memory_grow as *const () as u64;
                let addr_val = builder.ins().iconst(types::I64, addr as i64);
                let sigref = builder.import_signature(msig);
                let call = builder.ins().call_indirect(sigref, addr_val, &[delta]);
                value_stack.push(builder.inst_results(call)[0]);
            }
            Operator::MemoryFill { .. } => {
                lower_memory_fill(&mut builder, &mut value_stack, memory_base)?;
            }
            Operator::MemoryCopy { .. } => {
                lower_memory_copy(&mut builder, &mut value_stack, memory_base)?;
            }

            // ── Structured control flow ─────────────────────────────────
            Operator::Block { blockty } => {
                let result_types = resolve_block_type(blockty, all_types)?;
                let exit = builder.create_block();
                for vt in &result_types {
                    builder.append_block_param(exit, wasm_ty(*vt));
                }
                control_stack.push(ControlFrame::Block {
                    exit,
                    result_types,
                    stack_len: value_stack.len(),
                });
            }
            Operator::Loop { blockty } => {
                let result_types = resolve_block_type(blockty, all_types)?;
                let header = builder.create_block();
                let exit = builder.create_block();
                for vt in &result_types {
                    builder.append_block_param(exit, wasm_ty(*vt));
                }
                let stack_len = value_stack.len();
                builder.ins().jump(header, &[]);
                builder.switch_to_block(header);
                control_stack.push(ControlFrame::Loop {
                    header,
                    exit,
                    result_types,
                    stack_len,
                });
            }
            Operator::If { blockty } => {
                let cond = value_stack.pop()?;
                let then_block = builder.create_block();
                let else_block = builder.create_block();
                let exit = builder.create_block();
                let result_types = resolve_block_type(blockty, all_types)?;
                for vt in &result_types {
                    builder.append_block_param(exit, wasm_ty(*vt));
                }
                let stack_len = value_stack.len();
                builder.ins().brif(cond, then_block, &[], else_block, &[]);
                builder.seal_block(then_block);
                builder.switch_to_block(then_block);
                control_stack.push(ControlFrame::If {
                    exit,
                    else_block,
                    has_else: false,
                    result_types,
                    stack_len,
                });
            }
            Operator::Else => {
                if let Some(ControlFrame::If {
                    exit,
                    else_block,
                    has_else,
                    result_types,
                    stack_len,
                }) = control_stack.last_mut()
                {
                    if !was_unreachable {
                        let vals = value_stack.pop_n(result_types.len())?;
                        builder.ins().jump(*exit, &values_to_block_args(&vals));
                    }
                    value_stack.truncate(*stack_len);
                    builder.seal_block(*else_block);
                    builder.switch_to_block(*else_block);
                    *has_else = true;
                } else {
                    return Err("else without matching if control frame");
                }
            }
            Operator::Br { relative_depth } => {
                let frame = control_frame_at(&control_stack, relative_depth)?;
                let target = frame.br_target();
                let arity = frame.br_arity();
                let vals = value_stack.pop_n(arity)?;
                builder.ins().jump(target, &values_to_block_args(&vals));
                unreachable_depth = 1;
            }
            Operator::BrIf { relative_depth } => {
                let cond = value_stack.pop()?;
                let frame = control_frame_at(&control_stack, relative_depth)?;
                let target = frame.br_target();
                let arity = frame.br_arity();
                let vals = value_stack.peek_n(arity)?;
                let cont = builder.create_block();
                builder
                    .ins()
                    .brif(cond, target, &values_to_block_args(&vals), cont, &[]);
                builder.seal_block(cont);
                builder.switch_to_block(cont);
            }
            Operator::BrTable { targets } => {
                let index = value_stack.pop()?;
                let default_depth = targets.default();
                let default_frame = control_frame_at(&control_stack, default_depth)?;
                let default_block = default_frame.br_target();
                let arity = default_frame.br_arity();
                let vals = value_stack.pop_n(arity)?;
                let block_args = values_to_block_args(&vals);

                let default_call = BlockCall::new(
                    default_block,
                    block_args.iter().copied(),
                    &mut builder.func.dfg.value_lists,
                );
                let mut blocks = Vec::new();
                for target in targets.targets() {
                    let depth = target
                        .map_err(|err| super::log_compile_err("br_table target error", err))?;
                    let block = control_frame_at(&control_stack, depth)?.br_target();
                    blocks.push(BlockCall::new(
                        block,
                        block_args.iter().copied(),
                        &mut builder.func.dfg.value_lists,
                    ));
                }

                let jt = builder.create_jump_table(JumpTableData::new(default_call, &blocks));
                builder.ins().br_table(index, jt);
                unreachable_depth = 1;
            }
            Operator::End => {
                if let Some(frame) = control_stack.pop() {
                    let is_function_level = control_stack.is_empty();
                    let exit_block = frame.exit_block();
                    let arity = frame.result_types().len();
                    let saved_stack_len = frame.stack_len();

                    if !was_unreachable {
                        let vals = value_stack.pop_n(arity)?;
                        builder.ins().jump(exit_block, &values_to_block_args(&vals));
                    }
                    value_stack.truncate(saved_stack_len);

                    match &frame {
                        ControlFrame::Block { exit, .. } => {
                            builder.seal_block(*exit);
                            builder.switch_to_block(*exit);
                        }
                        ControlFrame::Loop { header, exit, .. } => {
                            builder.seal_block(*header);
                            builder.seal_block(*exit);
                            builder.switch_to_block(*exit);
                        }
                        ControlFrame::If {
                            exit,
                            else_block,
                            has_else,
                            ..
                        } => {
                            if !has_else {
                                builder.seal_block(*else_block);
                                builder.switch_to_block(*else_block);
                                builder.ins().jump(*exit, &[]);
                            }
                            builder.seal_block(*exit);
                            builder.switch_to_block(*exit);
                        }
                    }

                    let param_count = builder.block_params(exit_block).len();
                    for i in 0..param_count {
                        let p = builder.block_params(exit_block)[i];
                        value_stack.push(p);
                    }

                    if is_function_level {
                        let ret_vals = value_stack.pop_n(func_type.results().len())?;
                        emit_call_depth_leave(&mut builder, depth_ptr, depth_step);
                        builder.ins().return_(&ret_vals);
                    }
                } else {
                    return Err("end without matching control frame");
                }
            }
            Operator::Return => {
                let results = value_stack.pop_n(func_type.results().len())?;
                emit_call_depth_leave(&mut builder, depth_ptr, depth_step);
                builder.ins().return_(&results);
                unreachable_depth = 1;
            }

            // ── Direct & indirect function calls ────────────────────────
            Operator::Call { function_index } => {
                let fidx = function_index as usize;
                if fidx >= WASM_FUNC_ADDRS_LIMIT {
                    return Err("function_index exceeds WASM_FUNC_ADDRS_LIMIT");
                }
                let callee_type = get_func_type(
                    fidx,
                    import_count as usize,
                    import_type_indices,
                    all_types,
                    type_indices,
                )?;
                let args = value_stack.pop_n(callee_type.params().len())?;
                let call_sig = build_call_sig(callee_type);

                let table_base = get_active_func_addrs_ptr();
                let slot_offset = (fidx * 8) as i64;
                let table_base_val = builder.ins().iconst(ptr_ty, table_base as i64);
                let offset_val = builder.ins().iconst(ptr_ty, slot_offset);
                let slot_addr = builder.ins().iadd(table_base_val, offset_val);
                let addr_val = builder.ins().load(ptr_ty, MemFlags::new(), slot_addr, 0);
                let is_null = builder.ins().icmp_imm(IntCC::Equal, addr_val, 0);
                builder.ins().trapnz(is_null, TRAP_INDIRECT_CALL_TO_NULL);
                let sigref = builder.import_signature(call_sig);
                let call = builder.ins().call_indirect(sigref, addr_val, &args);

                for i in 0..callee_type.results().len() {
                    value_stack.push(builder.inst_results(call)[i]);
                }
            }
            Operator::CallIndirect {
                type_index,
                table_index,
            } => {
                if table_index != 0 {
                    return Err("multi-table not supported");
                }
                let callee_type = all_types
                    .get(type_index as usize)
                    .ok_or("invalid type index for call_indirect")?;
                let canon_expected_sig = canonical_sig_index(type_index, all_types);

                let slot_idx = value_stack.pop()?;
                let slot_idx_i64 = builder.ins().uextend(types::I64, slot_idx);

                let limit_val = builder.ins().iconst(types::I64, WASM_TABLE_LIMIT as i64);
                let is_oob =
                    builder
                        .ins()
                        .icmp(IntCC::UnsignedGreaterThanOrEqual, slot_idx_i64, limit_val);
                builder.ins().trapnz(is_oob, TRAP_TABLE_OUT_OF_BOUNDS);

                let table_addr = core::ptr::addr_of!(WASM_TABLE) as u64;
                let slot_offset = builder.ins().imul_imm(slot_idx_i64, 8);
                let table_base_val = builder.ins().iconst(types::I64, table_addr as i64);
                let target_ptr_addr = builder.ins().iadd(table_base_val, slot_offset);
                let target_fn_addr =
                    builder
                        .ins()
                        .load(types::I64, MemFlags::new(), target_ptr_addr, 0);

                let is_null = builder.ins().icmp_imm(IntCC::Equal, target_fn_addr, 0);
                builder.ins().trapnz(is_null, TRAP_INDIRECT_CALL_TO_NULL);

                let types_table_addr = core::ptr::addr_of!(WASM_TABLE_TYPES) as u64;
                let types_slot_offset = builder.ins().imul_imm(slot_idx_i64, 4);
                let types_base_val = builder.ins().iconst(types::I64, types_table_addr as i64);
                let types_ptr_addr = builder.ins().iadd(types_base_val, types_slot_offset);
                let actual_sig = builder
                    .ins()
                    .load(types::I32, MemFlags::new(), types_ptr_addr, 0);
                let expected_sig = builder.ins().iconst(types::I32, canon_expected_sig as i64);
                let sig_mismatch = builder
                    .ins()
                    .icmp(IntCC::NotEqual, actual_sig, expected_sig);
                builder.ins().trapnz(sig_mismatch, TRAP_BAD_SIGNATURE);

                let args = value_stack.pop_n(callee_type.params().len())?;
                let call_sig = build_call_sig(callee_type);
                let sigref = builder.import_signature(call_sig);
                let call = builder.ins().call_indirect(sigref, target_fn_addr, &args);

                for i in 0..callee_type.results().len() {
                    value_stack.push(builder.inst_results(call)[i]);
                }
            }

            // ── Stack manipulation & traps ──────────────────────────────
            Operator::Drop => {
                value_stack.pop()?;
            }
            Operator::Select | Operator::TypedSelect { .. } => {
                let cond = value_stack.pop()?;
                let val2 = value_stack.pop()?;
                let val1 = value_stack.pop()?;
                value_stack.push(builder.ins().select(cond, val1, val2));
            }
            Operator::Nop => {}
            Operator::Unreachable => {
                builder.ins().trap(TRAP_UNREACHABLE);
                unreachable_depth = 1;
            }

            other => {
                lower_non_control_op(&mut builder, &mut value_stack, other, memory_base)?;
            }
        }
    }

    builder.seal_all_blocks();
    builder.finalize();

    let mut ctx = Context::for_function(func);

    if let Err(err) = ctx.verify_if(isa) {
        let msg = alloc::format!("[CC] verify_err: {:?}\n", err);
        crate::platform::debug(msg.as_bytes());
        return Err("cranelift verify failed");
    }

    if let Err(err) = ctx.optimize(
        isa,
        &mut cranelift_codegen::control::ControlPlane::default(),
    ) {
        let msg = alloc::format!("[CC] optimize_err: {:?}\n", err);
        crate::platform::debug(msg.as_bytes());
        return Err("cranelift optimize failed");
    }

    let stencil = isa
        .compile_function(
            &ctx.func,
            &ctx.domtree,
            false,
            &mut cranelift_codegen::control::ControlPlane::default(),
        )
        .map_err(|err| {
            let msg = alloc::format!("[CC] lower_err: {:?}\n", err);
            crate::platform::debug(msg.as_bytes());
            "cranelift compile_function failed"
        })?;

    let compiled = stencil.apply_params(&ctx.func.params);
    let mut code_bytes = compiled.code_buffer().to_vec();
    super::libcalls::patch_relocations(&mut code_bytes, compiled.buffer.relocs(), func_base_addr)?;
    Ok(code_bytes)
}

fn build_call_sig(callee_type: &FuncType) -> Signature {
    let mut call_sig = Signature::new(CallConv::SystemV);
    for p in callee_type.params() {
        call_sig.params.push(AbiParam::new(wasm_ty(*p)));
    }
    for r in callee_type.results() {
        call_sig.returns.push(AbiParam::new(wasm_ty(*r)));
    }
    call_sig
}

fn get_func_type<'a>(
    func_idx: usize,
    import_count: usize,
    import_type_indices: &[u32],
    all_types: &'a [FuncType],
    type_indices: &[u32],
) -> Result<&'a FuncType, &'static str> {
    let type_idx = if func_idx < import_count {
        *import_type_indices
            .get(func_idx)
            .ok_or("import_type_indices out of bounds")? as usize
    } else {
        *type_indices
            .get(func_idx - import_count)
            .ok_or("type_indices out of bounds")? as usize
    };
    all_types
        .get(type_idx)
        .ok_or("all_types index out of bounds")
}

fn lower_memory_fill(
    builder: &mut FunctionBuilder<'_>,
    value_stack: &mut ValueStack,
    memory_base: u64,
) -> Result<(), &'static str> {
    let len = value_stack.pop()?;
    let val = value_stack.pop()?;
    let dest = value_stack.pop()?;

    let mut sig = Signature::new(CallConv::SystemV);
    sig.params.push(AbiParam::new(types::I64));
    sig.params.push(AbiParam::new(types::I32));
    sig.params.push(AbiParam::new(types::I32));
    sig.params.push(AbiParam::new(types::I32));
    sig.returns.push(AbiParam::new(types::I32));

    let base_val = builder.ins().iconst(types::I64, memory_base as i64);
    let fn_addr = hr_wasm_memory_fill as *const () as u64;
    let fn_val = builder.ins().iconst(types::I64, fn_addr as i64);
    let sigref = builder.import_signature(sig);
    let call = builder
        .ins()
        .call_indirect(sigref, fn_val, &[base_val, dest, val, len]);
    let trapped = builder.inst_results(call)[0];
    builder.ins().trapnz(trapped, TRAP_TABLE_OUT_OF_BOUNDS);
    Ok(())
}

fn lower_memory_copy(
    builder: &mut FunctionBuilder<'_>,
    value_stack: &mut ValueStack,
    memory_base: u64,
) -> Result<(), &'static str> {
    let len = value_stack.pop()?;
    let src = value_stack.pop()?;
    let dest = value_stack.pop()?;

    let mut sig = Signature::new(CallConv::SystemV);
    sig.params.push(AbiParam::new(types::I64));
    sig.params.push(AbiParam::new(types::I32));
    sig.params.push(AbiParam::new(types::I32));
    sig.params.push(AbiParam::new(types::I32));
    sig.returns.push(AbiParam::new(types::I32));

    let base_val = builder.ins().iconst(types::I64, memory_base as i64);
    let fn_addr = hr_wasm_memory_copy as *const () as u64;
    let fn_val = builder.ins().iconst(types::I64, fn_addr as i64);
    let sigref = builder.import_signature(sig);
    let call = builder
        .ins()
        .call_indirect(sigref, fn_val, &[base_val, dest, src, len]);
    let trapped = builder.inst_results(call)[0];
    builder.ins().trapnz(trapped, TRAP_TABLE_OUT_OF_BOUNDS);
    Ok(())
}
