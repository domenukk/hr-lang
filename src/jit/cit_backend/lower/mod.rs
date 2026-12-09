//! Direct `hr-mir` CFG -> Cranelift `0.138` SSA IR lowering for the `cit` Tier-1 JIT backend.
//!
//! Maps each `MirFunction` basic block 1:1 to a native Cranelift `Block`, promoting non-address-taken
//! locals to hardware SSA registers via `FunctionBuilder::declare_var`, placing address-taken locals
//! in native stack slots, and emitting PC-relative direct calls (`ExternalName::User`) patched via
//! `cit::reloc` inside a single `JitPageArena::try_alloc_exec_batch_with` W^X seal.

use std::{borrow::Cow, cell::RefCell};

use cranelift_codegen::{
    binemit::Reloc,
    control::ControlPlane,
    ir::{
        condcodes::{FloatCC, IntCC},
        types, AbiParam, AliasRegionData, Block, ExtFuncData, ExternalName, InstBuilder,
        MemFlagsData, Signature, StackSlot, StackSlotData, StackSlotKind, UserExternalName,
        UserFuncName, Value,
    },
    isa::{CallConv, TargetIsa},
    Context, RelocTarget,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use rustc_hash::FxHashMap;

use super::runtime::{
    cit_rt_alloc_words, cit_rt_array_clone, cit_rt_array_pop, cit_rt_array_push, cit_rt_math_f64,
    cit_rt_pow_i64, cit_rt_print, cit_rt_read_line, cit_rt_slob_enter, cit_rt_slob_exit,
    cit_rt_str_append, cit_rt_str_concat, cit_rt_str_eq, cit_rt_str_len, cit_rt_str_to_float,
    cit_rt_str_to_int, cit_rt_to_str, CitArrayHdr, CitMathOp, CitPrintKind, CitStrConvKind,
    CitStrHdr, CitTrapStatus, CitVmCtx,
};
use crate::{
    ast::{
        types::{HrType, IntKind},
        BinOp, UnaryOp,
    },
    mir::{
        BlockId, LocalId, MirAggregateKind, MirConst, MirFunction, MirOperand, MirOverflowMode,
        MirPlace, MirProjection, MirRvalue, MirStmt, MirTerminator, MIR_FN_ARRAY_CLONE,
        MIR_FN_ARRAY_POP, MIR_FN_ARRAY_PUSH,
    },
};

/// Maximum `shift` value permitted in checked 64-bit shifts (`0..=63`).
const MAX_I64_SHIFT: i64 = 63;
/// Byte width of one uniform MIR word slot.
const WORD_BYTES: i64 = 8;
/// Word count of the 3-word array header (`len`, `cap`, `data_ptr`).
const ARRAY_HDR_WORDS: i64 = 3;
/// Trusted read-only, hoistable memory flags for immutable `CitVmCtx` tables and string pool slots.
pub(super) const MEM_TRUSTED_RO: MemFlagsData = MemFlagsData::trusted()
    .with_readonly(true)
    .with_can_move(true);
/// Alias-region identifier for `CitArrayHdr` metadata loads/stores (`len`, `cap`, `data_ptr`).
const ALIAS_REGION_ARRAY_HDR: u32 = 1;
/// Alias-region identifier for `MirProjection::Index` array payload element loads/stores.
const ALIAS_REGION_ARRAY_ELEM: u32 = 2;
/// Prefix synthesized by `mir::wasm64::prep` for lifted module global loads.
const PSEUDO_GLOBAL_GET_PREFIX: &str = "__hr_wasm_gget_";
/// Prefix synthesized by `mir::wasm64::prep` for lifted module global stores.
const PSEUDO_GLOBAL_SET_PREFIX: &str = "__hr_wasm_gset_";
/// Prefix synthesized by `mir::wasm64::prep` for `<<<` stdin line reads.
const PSEUDO_READ_LINE: &str = "__hr_wasm_read_line";
/// Internal relocation namespace for compiled sibling MIR functions.
const USER_FN_NAMESPACE: u32 = 0;

/// Recorded inter-function relocation to be patched once batch W^X slot RX addresses are reserved.
#[derive(Debug, Clone, Copy)]
pub struct CapturedReloc {
    pub offset: usize,
    pub kind: Reloc,
    pub addend: i64,
    pub target_fn_index: u32,
}

/// Machine code blob + unresolved sibling-function relocations for one compiled MIR function.
pub struct CompiledFnBlob {
    pub name: String,
    pub code: Vec<u8>,
    pub relocs: Vec<CapturedReloc>,
}

/// Shared module metadata passed to per-function lowering.
pub struct LowerModuleMeta<'a> {
    pub overflow_mode: MirOverflowMode,
    pub fn_indices: &'a FxHashMap<String, u32>,
    pub fn_param_counts: &'a FxHashMap<String, usize>,
    pub fn_first_param_is_ref: &'a FxHashMap<String, bool>,
    pub fn_can_trap: &'a [bool],
    pub global_indices: &'a FxHashMap<String, usize>,
    pub slob_exempt_fns: &'a std::collections::BTreeSet<String>,
    pub string_pool: &'a mut Vec<String>,
    pub string_index: &'a mut FxHashMap<String, usize>,
}

impl LowerModuleMeta<'_> {
    fn intern_string(&mut self, value: &str) -> usize {
        if let Some(&idx) = self.string_index.get(value) {
            return idx;
        }
        let idx = self.string_pool.len();
        let owned = value.to_string();
        self.string_pool.push(owned.clone());
        self.string_index.insert(owned, idx);
        idx
    }
}

struct CraneliftScratch {
    ctx: Context,
    fb_ctx: FunctionBuilderContext,
}

impl CraneliftScratch {
    fn new() -> Self {
        Self {
            ctx: Context::new(),
            fb_ctx: FunctionBuilderContext::new(),
        }
    }
}

thread_local! {
    static CLIF_SCRATCH: RefCell<CraneliftScratch> = RefCell::new(CraneliftScratch::new());
}

struct FbResetGuard<'a> {
    fb_ctx: &'a mut FunctionBuilderContext,
    completed: bool,
}

impl Drop for FbResetGuard<'_> {
    fn drop(&mut self) {
        if !self.completed {
            *self.fb_ctx = FunctionBuilderContext::new();
        }
    }
}

/// Builds the uniform Cranelift signature `(ctx: ptr, p0: i64, ..., p{n-1}: i64) -> i64`.
pub fn build_mir_fn_sig(call_conv: CallConv, ptr_ty: types::Type, param_count: usize) -> Signature {
    let mut sig = Signature::new(call_conv);
    sig.params.push(AbiParam::new(ptr_ty));
    for _ in 0..param_count {
        sig.params.push(AbiParam::new(types::I64));
    }
    sig.returns.push(AbiParam::new(types::I64));
    sig
}

/// Builds a uniform `extern "C" fn(ctx: *mut CitVmCtx, args: *const i64) -> i64` entry trampoline
/// calling compiled MIR function `target_fn_index` (using `CallConv::Tail`) with `param_count`
/// unpacked `i64` arguments.
pub fn compile_entry_trampoline(
    isa: &dyn TargetIsa,
    target_fn_index: u32,
    param_count: usize,
) -> Result<CompiledFnBlob, String> {
    let c_call_conv = isa.default_call_conv();
    let ptr_ty = isa.pointer_type();
    let mut tramp_sig = Signature::new(c_call_conv);
    tramp_sig.params.push(AbiParam::new(ptr_ty));
    tramp_sig.params.push(AbiParam::new(ptr_ty));
    tramp_sig.returns.push(AbiParam::new(types::I64));

    compile_with_scratch(
        isa,
        String::from("__cit_entry_trampoline"),
        u32::MAX - 1,
        tramp_sig,
        |fb| {
            let entry = fb.create_block();
            fb.append_block_params_for_function_params(entry);
            fb.switch_to_block(entry);
            let ctx_ptr = fb.block_params(entry)[0];
            let args_ptr = fb.block_params(entry)[1];

            let callee_sig = build_mir_fn_sig(CallConv::Tail, ptr_ty, param_count);
            let sig_ref = fb.import_signature(callee_sig);
            let uref = fb.func.declare_imported_user_function(UserExternalName {
                namespace: USER_FN_NAMESPACE,
                index: target_fn_index,
            });
            let fref = fb.import_function(ExtFuncData {
                name: ExternalName::User(uref),
                signature: sig_ref,
                colocated: true,
                patchable: false,
            });

            let mut call_args = Vec::with_capacity(1 + param_count);
            call_args.push(ctx_ptr);
            for idx in 0..param_count {
                let off = i32::try_from(idx * (WORD_BYTES as usize))
                    .map_err(|err| format!("trampoline parameter offset overflow: {err}"))?;
                let val = fb.ins().load(types::I64, MEM_TRUSTED_RO, args_ptr, off);
                call_args.push(val);
            }
            let call = fb.ins().call(fref, &call_args);
            let res = fb.inst_results(call)[0];
            fb.ins().return_(&[res]);
            fb.seal_all_blocks();
            Ok(())
        },
    )
}

/// Lowers and compiles a single verified [`MirFunction`] to host machine code.
pub fn compile_mir_function(
    isa: &dyn TargetIsa,
    func: &MirFunction,
    fn_index: u32,
    meta: &mut LowerModuleMeta<'_>,
) -> Result<CompiledFnBlob, String> {
    let call_conv = CallConv::Tail;
    let c_call_conv = isa.default_call_conv();
    let ptr_ty = isa.pointer_type();
    let sig = build_mir_fn_sig(call_conv, ptr_ty, func.param_count);

    compile_with_scratch(isa, func.name.clone(), fn_index, sig, |fb| {
        let mut lowerer = FnLowerer::new(fb, func, fn_index, call_conv, c_call_conv, ptr_ty, meta);
        lowerer.emit_body()
    })
}

fn compile_with_scratch<F>(
    isa: &dyn TargetIsa,
    name: String,
    fn_id: u32,
    sig: Signature,
    build: F,
) -> Result<CompiledFnBlob, String>
where
    F: FnOnce(&mut FunctionBuilder<'_>) -> Result<(), String>,
{
    CLIF_SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        let CraneliftScratch { ctx, fb_ctx } = &mut *scratch;
        ctx.clear();
        ctx.func.name = UserFuncName::user(USER_FN_NAMESPACE, fn_id);
        ctx.func.signature = sig;

        {
            let mut guard = FbResetGuard {
                fb_ctx,
                completed: false,
            };
            let mut fb = FunctionBuilder::new(&mut ctx.func, guard.fb_ctx);
            build(&mut fb)?;
            fb.finalize(isa.frontend_config());
            guard.completed = true;
        }

        let mut ctrl = ControlPlane::default();
        ctx.compile(isa, &mut ctrl)
            .map_err(|err| format!("Cranelift compile failed for '{name}': {err:?}"))?;
        let compiled = ctx
            .compiled_code()
            .ok_or_else(|| format!("Cranelift produced no code buffer for '{name}'"))?;

        let mut relocs = Vec::with_capacity(compiled.buffer.relocs().len());
        for r in compiled.buffer.relocs() {
            let RelocTarget::ExternalName(ExternalName::User(uref)) = r.target else {
                return Err(format!(
                    "unexpected non-user relocation {:?} in '{name}'",
                    r.target
                ));
            };
            let Some(user_ext) = ctx.func.params.user_named_funcs().get(uref) else {
                return Err(format!("missing user relocation descriptor in '{name}'"));
            };
            if user_ext.namespace != USER_FN_NAMESPACE {
                return Err(format!(
                    "unexpected relocation namespace {} in '{name}'",
                    user_ext.namespace
                ));
            }
            relocs.push(CapturedReloc {
                offset: r.offset as usize,
                kind: r.kind,
                addend: r.addend,
                target_fn_index: user_ext.index,
            });
        }
        Ok(CompiledFnBlob {
            name,
            code: compiled.code_buffer().to_vec(),
            relocs,
        })
    })
}

enum LocalStorage {
    Reg(Variable),
    Slot(StackSlot),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlaceAccessKind {
    Word,
    ArrayElemWord,
    StrByte,
}

fn ensure_trap_block_slot(fb: &mut FunctionBuilder<'_>, slot: &mut Option<Block>) -> Block {
    if let Some(tb) = *slot {
        return tb;
    }
    let tb = fb.create_block();
    fb.set_cold_block(tb);
    fb.append_block_param(tb, types::I64);
    *slot = Some(tb);
    tb
}

pub(super) struct FnLowerer<'fb, 'f, 'mir, 'm, 'a> {
    pub(super) fb: &'fb mut FunctionBuilder<'f>,
    pub(super) func: &'mir MirFunction,
    fn_index: u32,
    pub(super) call_conv: CallConv,
    pub(super) c_call_conv: CallConv,
    pub(super) ptr_ty: types::Type,
    pub(super) meta: &'m mut LowerModuleMeta<'a>,
    pub(super) ctx_ptr: Value,
    locals: Vec<LocalStorage>,
    blocks: Vec<Block>,
    trap_block: Option<Block>,
    pub(super) slob_start_var: Option<(Variable, u64)>,
    pub(super) checked_depth: bool,
    pub(super) array_hdr_flags: MemFlagsData,
    pub(super) array_elem_flags: MemFlagsData,
    str_plan: StrAppendPlan,
}

impl<'fb, 'f, 'mir, 'm, 'a> FnLowerer<'fb, 'f, 'mir, 'm, 'a> {
    fn new(
        fb: &'fb mut FunctionBuilder<'f>,
        func: &'mir MirFunction,
        fn_index: u32,
        call_conv: CallConv,
        c_call_conv: CallConv,
        ptr_ty: types::Type,
        meta: &'m mut LowerModuleMeta<'a>,
    ) -> Self {
        let entry = fb.create_block();
        fb.append_block_params_for_function_params(entry);
        let mut blocks = Vec::with_capacity(func.blocks.len());
        for _ in 0..func.blocks.len() {
            blocks.push(fb.create_block());
        }
        let mut trap_block: Option<Block> = None;

        let (array_hdr_flags, array_elem_flags) = if !func_has_deref_or_indexed_ref(func) {
            let hdr_region = fb.func.dfg.alias_regions.insert(AliasRegionData {
                user_id: ALIAS_REGION_ARRAY_HDR,
                description: Cow::Borrowed("cit_array_hdr"),
            });
            let elem_region = fb.func.dfg.alias_regions.insert(AliasRegionData {
                user_id: ALIAS_REGION_ARRAY_ELEM,
                description: Cow::Borrowed("cit_array_elem"),
            });
            (
                MemFlagsData::trusted().with_alias_region(Some(hdr_region)),
                MemFlagsData::trusted().with_alias_region(Some(elem_region)),
            )
        } else {
            (MemFlagsData::trusted(), MemFlagsData::trusted())
        };

        fb.switch_to_block(entry);
        let ctx_ptr = fb.block_params(entry)[0];
        let zero = fb.ins().iconst(types::I64, 0);

        let addr_taken = collect_addr_taken_locals(func);
        let str_plan = analyze_str_appends(func, &addr_taken);
        let mut locals = Vec::with_capacity(func.locals.len());
        for (idx, &is_taken) in addr_taken.iter().enumerate() {
            if is_taken {
                let ss = fb.create_sized_stack_slot(StackSlotData::new(
                    StackSlotKind::ExplicitSlot,
                    WORD_BYTES as u32,
                    3,
                ));
                let init = if idx >= 1 && idx <= func.param_count {
                    fb.block_params(entry)[idx]
                } else {
                    zero
                };
                fb.ins().stack_store(ptr_ty, init, ss, 0);
                locals.push(LocalStorage::Slot(ss));
            } else {
                let var = fb.declare_var(types::I64);
                let init = if idx >= 1 && idx <= func.param_count {
                    fb.block_params(entry)[idx]
                } else {
                    zero
                };
                fb.def_var(var, init);
                locals.push(LocalStorage::Reg(var));
            }
        }

        let is_slob_exempt = meta.slob_exempt_fns.contains(&func.name);
        let slob_start_var = match func.slob_limit {
            Some(limit) if !is_slob_exempt => {
                let start_var = fb.declare_var(types::I64);
                let mut enter_sig = Signature::new(c_call_conv);
                enter_sig.params.push(AbiParam::new(ptr_ty));
                enter_sig.params.push(AbiParam::new(types::I64));
                enter_sig.returns.push(AbiParam::new(types::I64));
                let sig_ref = fb.import_signature(enter_sig);
                let callee = fb
                    .ins()
                    .iconst(ptr_ty, cit_rt_slob_enter as *const () as usize as i64);
                let fid = fb.ins().iconst(types::I64, i64::from(fn_index));
                let call = fb.ins().call_indirect(sig_ref, callee, &[ctx_ptr, fid]);
                let start_steps = fb.inst_results(call)[0];
                fb.def_var(start_var, start_steps);
                let st = fb.ins().load(
                    types::I64,
                    MemFlagsData::trusted(),
                    ctx_ptr,
                    CitVmCtx::STATUS_OFFSET,
                );
                let failed = fb.ins().icmp_imm_s(IntCC::NotEqual, st, 0);
                let fail_bb = fb.create_block();
                let ok_bb = fb.create_block();
                fb.set_cold_block(fail_bb);
                fb.ins().brif(failed, fail_bb, &[], ok_bb, &[]);
                fb.switch_to_block(fail_bb);
                let tb = ensure_trap_block_slot(fb, &mut trap_block);
                fb.ins().jump(tb, &[st.into()]);
                fb.switch_to_block(ok_bb);
                Some((start_var, limit))
            }
            _ => None,
        };

        let checked_depth = meta.overflow_mode == MirOverflowMode::Checked;
        if checked_depth {
            let cur_depth = fb.ins().load(
                types::I64,
                MemFlagsData::trusted(),
                ctx_ptr,
                CitVmCtx::CALL_DEPTH_OFFSET,
            );
            let max_depth = fb.ins().load(
                types::I64,
                MEM_TRUSTED_RO,
                ctx_ptr,
                CitVmCtx::MAX_CALL_DEPTH_OFFSET,
            );
            let has_limit = fb
                .ins()
                .icmp_imm_s(IntCC::UnsignedGreaterThan, max_depth, 0);
            let at_limit = fb
                .ins()
                .icmp(IntCC::UnsignedGreaterThanOrEqual, cur_depth, max_depth);
            let exceeded = fb.ins().band(has_limit, at_limit);
            let ok_bb = fb.create_block();
            let fail_bb = fb.create_block();
            fb.set_cold_block(fail_bb);
            fb.ins().brif(exceeded, fail_bb, &[], ok_bb, &[]);

            fb.switch_to_block(fail_bb);
            let code = fb
                .ins()
                .iconst(types::I64, CitTrapStatus::RecursionLimit as i64);
            fb.ins().store(
                MemFlagsData::trusted(),
                code,
                ctx_ptr,
                CitVmCtx::STATUS_OFFSET,
            );
            fb.ins().return_(&[zero]);

            fb.switch_to_block(ok_bb);
            let next_depth = fb.ins().iadd_imm_s(cur_depth, 1);
            fb.ins().store(
                MemFlagsData::trusted(),
                next_depth,
                ctx_ptr,
                CitVmCtx::CALL_DEPTH_OFFSET,
            );
        }

        if let Some(&first_bb) = blocks.first() {
            fb.ins().jump(first_bb, &[]);
        } else {
            fb.ins().return_(&[zero]);
        }

        Self {
            fb,
            func,
            fn_index,
            call_conv,
            c_call_conv,
            ptr_ty,
            meta,
            ctx_ptr,
            locals,
            blocks,
            trap_block,
            slob_start_var,
            checked_depth,
            array_hdr_flags,
            array_elem_flags,
            str_plan,
        }
    }

    fn emit_body(&mut self) -> Result<(), String> {
        let is_slob_exempt = self.meta.slob_exempt_fns.contains(&self.func.name);
        for (bb_idx, bb) in self.func.blocks.iter().enumerate() {
            self.fb.switch_to_block(self.blocks[bb_idx]);
            let mut stmt_idx = 0usize;
            while stmt_idx < bb.stmts.len() {
                if let Some((target, concat_stmts, end_stmt)) = self
                    .str_plan
                    .action_at(bb_idx, stmt_idx)
                    .map(|a| (a.target, a.concat_stmts.clone(), a.end_stmt))
                {
                    let mut cur = self.emit_load_local(target);
                    for &ci in &concat_stmts {
                        let MirStmt::Assign {
                            rvalue: MirRvalue::BinaryOp { rhs, .. },
                            ..
                        } = &bb.stmts[ci]
                        else {
                            return Err(String::from("internal CIT str-append plan mismatch"));
                        };
                        let rhs_val = self.emit_operand(rhs)?;
                        cur = self.emit_helper_call(
                            cit_rt_str_append as *const () as usize,
                            &[self.ctx_ptr, cur, rhs_val],
                        );
                        self.emit_propagate_trap();
                    }
                    self.emit_store_local(target, cur);
                    stmt_idx = end_stmt + 1;
                    continue;
                }
                let stmt = &bb.stmts[stmt_idx];
                match stmt {
                    MirStmt::StorageLive(_) | MirStmt::StorageDead(_) | MirStmt::Nop => {}
                    MirStmt::SlobStep { .. } => {
                        if !is_slob_exempt {
                            let cur = self.fb.ins().load(
                                types::I64,
                                MemFlagsData::trusted(),
                                self.ctx_ptr,
                                CitVmCtx::SLOB_STEPS_OFFSET,
                            );
                            let next = self.fb.ins().iadd_imm_s(cur, 1);
                            self.fb.ins().store(
                                MemFlagsData::trusted(),
                                next,
                                self.ctx_ptr,
                                CitVmCtx::SLOB_STEPS_OFFSET,
                            );
                        }
                    }
                    MirStmt::Assign { place, rvalue } => {
                        let mut val = self.emit_rvalue(rvalue)?;
                        if place.projections.is_empty()
                            && self
                                .func
                                .locals
                                .get(place.local.0)
                                .is_some_and(|l| l.ty == HrType::Bool)
                            && !rvalue_is_canonical_bool(rvalue)
                        {
                            let nz = self.fb.ins().icmp_imm_s(IntCC::NotEqual, val, 0);
                            val = self.fb.ins().uextend(types::I64, nz);
                        }
                        self.emit_store_place(place, val)?;
                    }
                    MirStmt::Drop { local, drop_fn } => {
                        if let Some(&target_idx) = self.meta.fn_indices.get(drop_fn) {
                            let wants_ref =
                                self.meta.fn_first_param_is_ref.get(drop_fn).copied() == Some(true);
                            let arg_val = if wants_ref {
                                self.emit_local_addr_or_box(*local)
                            } else {
                                let v = self.emit_load_local(*local);
                                if self.str_plan.is_append_local(*local) {
                                    self.emit_freeze_str_cap(v);
                                }
                                v
                            };
                            let _drop_ret = self.emit_direct_call(target_idx, &[arg_val]);
                            if self.meta.fn_can_trap.get(target_idx as usize).copied()
                                != Some(false)
                            {
                                self.emit_propagate_trap();
                            }
                        }
                    }
                    MirStmt::Print {
                        operand,
                        ty,
                        stderr,
                    } => {
                        self.emit_print(operand, ty, *stderr)?;
                    }
                    MirStmt::MemWriteU16 { .. } => {
                        return Err(String::from(
                            "raw MemWriteU16 is unsupported in host CIT JIT",
                        ));
                    }
                }
                stmt_idx += 1;
            }

            match &bb.terminator {
                MirTerminator::Goto(target) => {
                    self.fb.ins().jump(self.blocks[target.0], &[]);
                }
                MirTerminator::SwitchInt {
                    discr,
                    targets,
                    otherwise,
                } => {
                    let dv = self.emit_operand(discr)?;
                    for (val, tgt) in targets {
                        let cmp_v = self.fb.ins().iconst(types::I64, *val);
                        let eq = self.fb.ins().icmp(IntCC::Equal, dv, cmp_v);
                        let next_chk = self.fb.create_block();
                        self.fb
                            .ins()
                            .brif(eq, self.blocks[tgt.0], &[], next_chk, &[]);
                        self.fb.switch_to_block(next_chk);
                    }
                    self.fb.ins().jump(self.blocks[otherwise.0], &[]);
                }
                MirTerminator::Call {
                    callee,
                    args,
                    dest,
                    target,
                    is_indirect,
                } => {
                    let is_tail = self.emit_call(callee, args, dest, *target, *is_indirect)?;
                    if !is_tail {
                        self.fb.ins().jump(self.blocks[target.0], &[]);
                    }
                }
                MirTerminator::Return => {
                    self.emit_epilogue();
                    let ret = self.emit_load_local(LocalId(0));
                    self.fb.ins().return_(&[ret]);
                }
                MirTerminator::Unreachable => {
                    self.emit_jump_trap(CitTrapStatus::AssertFailed);
                }
            }
        }

        // Emit cold shared trap exit block only when at least one trap path was emitted.
        if let Some(tb) = self.trap_block {
            self.fb.switch_to_block(tb);
            let code = self.fb.block_params(tb)[0];
            let cur_status = self.fb.ins().load(
                types::I64,
                MemFlagsData::trusted(),
                self.ctx_ptr,
                CitVmCtx::STATUS_OFFSET,
            );
            let was_ok = self.fb.ins().icmp_imm_s(IntCC::Equal, cur_status, 0);
            let final_status = self.fb.ins().select(was_ok, code, cur_status);
            self.fb.ins().store(
                MemFlagsData::trusted(),
                final_status,
                self.ctx_ptr,
                CitVmCtx::STATUS_OFFSET,
            );
            self.emit_epilogue();
            let zero = self.fb.ins().iconst(types::I64, 0);
            self.fb.ins().return_(&[zero]);
        }

        self.fb.seal_all_blocks();
        Ok(())
    }

    fn emit_epilogue(&mut self) {
        if let Some((start_var, limit)) = self.slob_start_var {
            let start_steps = self.fb.use_var(start_var);
            let fid = self.fb.ins().iconst(types::I64, i64::from(self.fn_index));
            let lim = self.fb.ins().iconst(types::I64, limit as i64);
            let _exit_ret = self.emit_helper_call(
                cit_rt_slob_exit as *const () as usize,
                &[self.ctx_ptr, fid, lim, start_steps],
            );
        }
        if self.checked_depth {
            let cur = self.fb.ins().load(
                types::I64,
                MemFlagsData::trusted(),
                self.ctx_ptr,
                CitVmCtx::CALL_DEPTH_OFFSET,
            );
            let dec = self.fb.ins().iadd_imm_s(cur, -1);
            self.fb.ins().store(
                MemFlagsData::trusted(),
                dec,
                self.ctx_ptr,
                CitVmCtx::CALL_DEPTH_OFFSET,
            );
        }
    }

    fn ensure_trap_block(&mut self) -> Block {
        ensure_trap_block_slot(self.fb, &mut self.trap_block)
    }

    fn emit_jump_trap(&mut self, status: CitTrapStatus) {
        let code = self.fb.ins().iconst(types::I64, status as i64);
        let tb = self.ensure_trap_block();
        self.fb.ins().jump(tb, &[code.into()]);
    }

    fn emit_trap_if(&mut self, cond: Value, status: CitTrapStatus) {
        let fail_bb = self.fb.create_block();
        let ok_bb = self.fb.create_block();
        self.fb.set_cold_block(fail_bb);
        self.fb.ins().brif(cond, fail_bb, &[], ok_bb, &[]);
        self.fb.switch_to_block(fail_bb);
        self.emit_jump_trap(status);
        self.fb.switch_to_block(ok_bb);
    }

    fn emit_propagate_trap(&mut self) {
        let st = self.fb.ins().load(
            types::I64,
            MemFlagsData::trusted(),
            self.ctx_ptr,
            CitVmCtx::STATUS_OFFSET,
        );
        let failed = self.fb.ins().icmp_imm_s(IntCC::NotEqual, st, 0);
        let fail_bb = self.fb.create_block();
        let ok_bb = self.fb.create_block();
        self.fb.set_cold_block(fail_bb);
        self.fb.ins().brif(failed, fail_bb, &[], ok_bb, &[]);
        self.fb.switch_to_block(fail_bb);
        let tb = self.ensure_trap_block();
        self.fb.ins().jump(tb, &[st.into()]);
        self.fb.switch_to_block(ok_bb);
    }

    /// Clears `CitStrHdr::cap` to `0` when a growable string local escapes into another binding,
    /// aggregate, return value, global, or callee so subsequent appends copy-on-write safely.
    pub(super) fn emit_freeze_str_cap(&mut self, ptr: Value) {
        let is_null = self.fb.ins().icmp_imm_s(IntCC::Equal, ptr, 0);
        let freeze_bb = self.fb.create_block();
        let done_bb = self.fb.create_block();
        self.fb.ins().brif(is_null, done_bb, &[], freeze_bb, &[]);
        self.fb.switch_to_block(freeze_bb);
        let zero = self.fb.ins().iconst(types::I64, 0);
        self.fb
            .ins()
            .store(MemFlagsData::trusted(), zero, ptr, CitStrHdr::CAP_OFFSET);
        self.fb.ins().jump(done_bb, &[]);
        self.fb.switch_to_block(done_bb);
    }

    pub(super) fn maybe_freeze_escaping_str(&mut self, op: &MirOperand, val: Value) {
        if let MirOperand::Copy(p) | MirOperand::Move(p) = op {
            if p.projections.is_empty() && self.str_plan.is_append_local(p.local) {
                self.emit_freeze_str_cap(val);
            }
        }
    }

    fn emit_load_local(&mut self, id: LocalId) -> Value {
        match self.locals[id.0] {
            LocalStorage::Reg(v) => self.fb.use_var(v),
            LocalStorage::Slot(ss) => self.fb.ins().stack_load(self.ptr_ty, types::I64, ss, 0),
        }
    }

    fn emit_store_local(&mut self, id: LocalId, val: Value) {
        match self.locals[id.0] {
            LocalStorage::Reg(v) => self.fb.def_var(v, val),
            LocalStorage::Slot(ss) => {
                self.fb.ins().stack_store(self.ptr_ty, val, ss, 0);
            }
        }
    }

    fn emit_local_addr_or_box(&mut self, id: LocalId) -> Value {
        match self.locals[id.0] {
            LocalStorage::Slot(ss) => self.fb.ins().stack_addr(self.ptr_ty, ss, 0),
            LocalStorage::Reg(v) => {
                let val = self.fb.use_var(v);
                let ss = self.fb.create_sized_stack_slot(StackSlotData::new(
                    StackSlotKind::ExplicitSlot,
                    WORD_BYTES as u32,
                    3,
                ));
                self.fb.ins().stack_store(self.ptr_ty, val, ss, 0);
                self.fb.ins().stack_addr(self.ptr_ty, ss, 0)
            }
        }
    }

    fn emit_bounds_checked_elem_addr(&mut self, arr_hdr_ptr: Value, idx_local: LocalId) -> Value {
        let is_null = self.fb.ins().icmp_imm_s(IntCC::Equal, arr_hdr_ptr, 0);
        self.emit_trap_if(is_null, CitTrapStatus::BoundsOutOfRange);
        let len = self.fb.ins().load(
            types::I64,
            self.array_hdr_flags,
            arr_hdr_ptr,
            CitArrayHdr::LEN_OFFSET,
        );
        let idx = self.emit_load_local(idx_local);
        let oob = self
            .fb
            .ins()
            .icmp(IntCC::UnsignedGreaterThanOrEqual, idx, len);
        self.emit_trap_if(oob, CitTrapStatus::BoundsOutOfRange);
        let data_ptr = self.fb.ins().load(
            self.ptr_ty,
            self.array_hdr_flags,
            arr_hdr_ptr,
            CitArrayHdr::DATA_OFFSET,
        );
        let byte_off = self.fb.ins().ishl_imm_u(idx, 3);
        self.fb.ins().iadd(data_ptr, byte_off)
    }

    fn emit_bounds_checked_str_byte_addr(
        &mut self,
        str_hdr_ptr: Value,
        idx_local: LocalId,
    ) -> Value {
        let is_null = self.fb.ins().icmp_imm_s(IntCC::Equal, str_hdr_ptr, 0);
        self.emit_trap_if(is_null, CitTrapStatus::BoundsOutOfRange);
        let len = self.fb.ins().load(
            types::I64,
            MemFlagsData::trusted(),
            str_hdr_ptr,
            CitStrHdr::LEN_OFFSET,
        );
        let idx = self.emit_load_local(idx_local);
        let oob = self
            .fb
            .ins()
            .icmp(IntCC::UnsignedGreaterThanOrEqual, idx, len);
        self.emit_trap_if(oob, CitTrapStatus::BoundsOutOfRange);
        let data_ptr = self.fb.ins().load(
            self.ptr_ty,
            MemFlagsData::trusted(),
            str_hdr_ptr,
            CitStrHdr::PTR_OFFSET,
        );
        self.fb.ins().iadd(data_ptr, idx)
    }

    fn emit_bounds_checked_tuple_elem_addr(
        &mut self,
        tuple_ptr: Value,
        arity: usize,
        idx_local: LocalId,
    ) -> Value {
        let is_null = self.fb.ins().icmp_imm_s(IntCC::Equal, tuple_ptr, 0);
        self.emit_trap_if(is_null, CitTrapStatus::BoundsOutOfRange);
        let idx = self.emit_load_local(idx_local);
        let len = self.fb.ins().iconst(types::I64, arity as i64);
        let oob = self
            .fb
            .ins()
            .icmp(IntCC::UnsignedGreaterThanOrEqual, idx, len);
        self.emit_trap_if(oob, CitTrapStatus::BoundsOutOfRange);
        let byte_off = self.fb.ins().ishl_imm_u(idx, 3);
        self.fb.ins().iadd(tuple_ptr, byte_off)
    }

    fn emit_place_addr_with_kind(
        &mut self,
        place: &MirPlace,
    ) -> Result<(Value, PlaceAccessKind), String> {
        if place.projections.is_empty() {
            return Ok((
                self.emit_local_addr_or_box(place.local),
                PlaceAccessKind::Word,
            ));
        }
        let mut cur = self.emit_load_local(place.local);
        let mut cur_ty = self
            .func
            .locals
            .get(place.local.0)
            .map_or(HrType::Int, |l| l.ty.clone());
        let last = place.projections.len() - 1;
        for proj in &place.projections[..last] {
            let (next_val, next_ty) = match proj {
                MirProjection::Deref => {
                    let is_null = self.fb.ins().icmp_imm_s(IntCC::Equal, cur, 0);
                    self.emit_trap_if(is_null, CitTrapStatus::BoundsOutOfRange);
                    let loaded = self
                        .fb
                        .ins()
                        .load(types::I64, MemFlagsData::trusted(), cur, 0);
                    let inner = match cur_ty {
                        HrType::Ref(i, _) | HrType::RefMut(i, _) => *i,
                        other => other,
                    };
                    (loaded, inner)
                }
                MirProjection::Field(idx, _field_name) => {
                    let is_null = self.fb.ins().icmp_imm_s(IntCC::Equal, cur, 0);
                    self.emit_trap_if(is_null, CitTrapStatus::BoundsOutOfRange);
                    let off = i32::try_from(*idx * (WORD_BYTES as usize))
                        .map_err(|err| format!("field offset overflow: {err}"))?;
                    let loaded = self
                        .fb
                        .ins()
                        .load(types::I64, MemFlagsData::trusted(), cur, off);
                    let next_ty = match cur_ty {
                        HrType::Tuple(ref elems) => match elems.get(*idx) {
                            Some(t) => t.clone(),
                            None => HrType::Int,
                        },
                        _ => HrType::Int,
                    };
                    (loaded, next_ty)
                }
                MirProjection::Index(idx_local) => match cur_ty {
                    HrType::Str => {
                        let addr = self.emit_bounds_checked_str_byte_addr(cur, *idx_local);
                        let byte_val =
                            self.fb
                                .ins()
                                .uload8(types::I64, MemFlagsData::trusted(), addr, 0);
                        (byte_val, HrType::Char)
                    }
                    HrType::Tuple(ref elems) => {
                        let addr =
                            self.emit_bounds_checked_tuple_elem_addr(cur, elems.len(), *idx_local);
                        let loaded =
                            self.fb
                                .ins()
                                .load(types::I64, MemFlagsData::trusted(), addr, 0);
                        let elem_ty = match elems.first() {
                            Some(t) => t.clone(),
                            None => HrType::Int,
                        };
                        (loaded, elem_ty)
                    }
                    HrType::Array(inner) => {
                        let addr = self.emit_bounds_checked_elem_addr(cur, *idx_local);
                        let loaded = self
                            .fb
                            .ins()
                            .load(types::I64, self.array_elem_flags, addr, 0);
                        (loaded, *inner)
                    }
                    _ => {
                        let addr = self.emit_bounds_checked_elem_addr(cur, *idx_local);
                        let loaded = self
                            .fb
                            .ins()
                            .load(types::I64, self.array_elem_flags, addr, 0);
                        (loaded, HrType::Int)
                    }
                },
            };
            cur = next_val;
            cur_ty = next_ty;
        }
        match &place.projections[last] {
            MirProjection::Deref => {
                let is_null = self.fb.ins().icmp_imm_s(IntCC::Equal, cur, 0);
                self.emit_trap_if(is_null, CitTrapStatus::BoundsOutOfRange);
                Ok((cur, PlaceAccessKind::Word))
            }
            MirProjection::Field(idx, _) => {
                let is_null = self.fb.ins().icmp_imm_s(IntCC::Equal, cur, 0);
                self.emit_trap_if(is_null, CitTrapStatus::BoundsOutOfRange);
                if *idx == 0 {
                    Ok((cur, PlaceAccessKind::Word))
                } else {
                    let off = (*idx as i64) * WORD_BYTES;
                    Ok((self.fb.ins().iadd_imm_s(cur, off), PlaceAccessKind::Word))
                }
            }
            MirProjection::Index(idx_local) => match cur_ty {
                HrType::Str => Ok((
                    self.emit_bounds_checked_str_byte_addr(cur, *idx_local),
                    PlaceAccessKind::StrByte,
                )),
                HrType::Tuple(ref elems) => Ok((
                    self.emit_bounds_checked_tuple_elem_addr(cur, elems.len(), *idx_local),
                    PlaceAccessKind::Word,
                )),
                _ => Ok((
                    self.emit_bounds_checked_elem_addr(cur, *idx_local),
                    PlaceAccessKind::ArrayElemWord,
                )),
            },
        }
    }

    fn emit_place_addr(&mut self, place: &MirPlace) -> Result<Value, String> {
        let (addr, kind) = self.emit_place_addr_with_kind(place)?;
        if kind == PlaceAccessKind::StrByte {
            return Err(String::from(
                "cannot take mutable word address of string byte in CIT JIT",
            ));
        }
        Ok(addr)
    }

    fn emit_load_place(&mut self, place: &MirPlace) -> Result<Value, String> {
        if place.projections.is_empty() {
            return Ok(self.emit_load_local(place.local));
        }
        let (addr, kind) = self.emit_place_addr_with_kind(place)?;
        match kind {
            PlaceAccessKind::StrByte => {
                Ok(self
                    .fb
                    .ins()
                    .uload8(types::I64, MemFlagsData::trusted(), addr, 0))
            }
            PlaceAccessKind::ArrayElemWord => {
                Ok(self
                    .fb
                    .ins()
                    .load(types::I64, self.array_elem_flags, addr, 0))
            }
            PlaceAccessKind::Word => {
                Ok(self
                    .fb
                    .ins()
                    .load(types::I64, MemFlagsData::trusted(), addr, 0))
            }
        }
    }

    fn emit_store_place(&mut self, place: &MirPlace, val: Value) -> Result<(), String> {
        if place.projections.is_empty() {
            self.emit_store_local(place.local, val);
            return Ok(());
        }
        let (addr, kind) = self.emit_place_addr_with_kind(place)?;
        match kind {
            PlaceAccessKind::StrByte => Err(String::from(
                "cannot store word into string byte place in CIT JIT",
            )),
            PlaceAccessKind::ArrayElemWord => {
                self.fb.ins().store(self.array_elem_flags, val, addr, 0);
                Ok(())
            }
            PlaceAccessKind::Word => {
                self.fb.ins().store(MemFlagsData::trusted(), val, addr, 0);
                Ok(())
            }
        }
    }
}

mod analysis;
mod calls;
mod ops;

pub(crate) use analysis::compute_fn_can_trap;
use analysis::{
    analyze_str_appends, collect_addr_taken_locals, func_has_deref_or_indexed_ref,
    is_tail_return_target, rvalue_is_canonical_bool, StrAppendPlan,
};
