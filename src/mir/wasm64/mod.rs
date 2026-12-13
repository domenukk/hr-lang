//! Unified pure-Rust `#![no_std]` + `alloc` WebAssembly binary emitter consuming [`MirProgram`].
//!
//! Lowers verified typed CFG MIR into standards-compliant `\0asm\x01\x00\x00\x00` bytecode across
//! both explicit ABI modes:
//! - [`WasmAbiMode::StandardI64`] (`--emit-wasm64`): native 64-bit `i64` exports & `jailbreak`
//!   imports (`BigInt` in JS), `hr_print_{i64,u64,f64,str}` host hooks, full bare-metal kernel ABI.
//! - [`WasmAbiMode::CompatI32`] (`--emit-wasm`, `hr_frontend.wasm`): identical full 64-bit MIR
//!   execution core internally (native `i64`, `f64`, closures/`call_indirect`, `Crashout`, `&mut`
//!   scalar refs, `u32::MAX`/`u64` consts, string interpolation, `stan`/`ghosted`, `<<<`), wrapped
//!   at module boundaries with `i32`/`f64` JS-number adapters, inline linear-memory intrinsics,
//!   and `env.{ui_set_text, ui_notify, vfs_sync, hr_print_i32, hr_print_str}` host imports.

mod array_helpers;
mod emit;
mod encoding;
mod helpers;
mod intrinsics;
mod places;
mod prep;

use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use array_helpers::{
    build_array_clone_body, build_array_fmt_body, build_array_pop_body, build_array_push_body,
    ArrayFmtStatics,
};
use emit::{CompatExternInfo, HostImportIds, ModuleEmitCtx};
use helpers::{
    build_alloc_helper_body, build_char_to_str_body, build_compat_export_thunk_body,
    build_cstr_len_body, build_cstr_pack_body, build_f64_to_str_body, build_fnref_thunk_body,
    build_i64_to_str_body, build_pow_i64_body, build_read_line_body, build_str_concat_body,
    build_str_eq_body, build_str_len_body, build_u64_to_str_body, compat_valtype,
    FloatFmtStaticStrings, WasmHelperIds,
};
use prep::{
    is_inline_compat_intrinsic, prepare_program_for_wasm, PreparedWasmProgram,
    PSEUDO_GLOBAL_GET_PREFIX, PSEUDO_READ_LINE, STAN_ACTIVE_PREFIX,
};

use super::{
    lower_optimize_and_verify_with_fn_rets, MirConst, MirFunction, MirOperand, MirOverflowMode,
    MirProgram, MirRvalue, MirStmt, MirTerminator,
};
use crate::ast::{
    types::{HrType, IntKind},
    BinOp, Program,
};

/// Explicitly selects the WebAssembly module boundary ABI emitted from shared MIR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasmAbiMode {
    /// Native 64-bit WebAssembly ABI (`--emit-wasm64`, full 64-bit integer/float/closure ABI).
    StandardI64,
    /// JavaScript / Browser-compatible 32-bit boundary ABI (`--emit-wasm`, `hr_frontend.wasm`).
    CompatI32,
}

use encoding::*;

#[derive(Default)]
struct ModuleRequirements {
    needs_print: bool,
    needs_pow: bool,
    needs_cstr_len: bool,
    needs_cstr_pack: bool,
    needs_str_len: bool,
    needs_str_eq: bool,
    needs_str_concat: bool,
    needs_u64_to_str: bool,
    needs_i64_to_str: bool,
    needs_f64_to_str: bool,
    needs_char_to_str: bool,
    needs_read_line: bool,
    needs_array_clone: bool,
    needs_array_push: bool,
    needs_array_pop: bool,
    needs_array_i64_fmt: bool,
    needs_array_u64_fmt: bool,
    needs_array_str_fmt: bool,
}

fn op_is_str(op: &MirOperand, func: &MirFunction) -> bool {
    match op {
        MirOperand::Const(MirConst::Str(_)) => true,
        MirOperand::Copy(p) | MirOperand::Move(p) => {
            p.projections.is_empty()
                && func
                    .locals
                    .get(p.local.0)
                    .is_some_and(|l| l.ty == HrType::Str)
        }
        _ => false,
    }
}

impl ModuleRequirements {
    fn scan(
        mir: &MirProgram,
        mode: WasmAbiMode,
        prepared_read_line: bool,
        compat_externs: &BTreeMap<String, CompatExternInfo>,
    ) -> Self {
        let mut req = Self {
            needs_read_line: prepared_read_line,
            ..Self::default()
        };
        if mode == WasmAbiMode::CompatI32 {
            for f in &mir.functions {
                if f.name.starts_with(CLOSURE_FN_PREFIX) {
                    continue;
                }
                for loc in f.locals.iter().skip(1).take(f.param_count) {
                    if loc.ty == HrType::Str {
                        req.needs_cstr_pack = true;
                    }
                }
            }
            for ext in compat_externs.values() {
                if ext.ret_ty == HrType::Str {
                    req.needs_cstr_pack = true;
                }
            }
        }
        for f in &mir.functions {
            for bb in &f.blocks {
                for stmt in &bb.stmts {
                    match stmt {
                        MirStmt::Assign { rvalue, .. } => match rvalue {
                            MirRvalue::BinaryOp { op, lhs, rhs, ty } => match op {
                                BinOp::Pow => req.needs_pow = true,
                                BinOp::Concat => req.needs_str_concat = true,
                                BinOp::Eq | BinOp::Ne
                                    if *ty == HrType::Str
                                        || op_is_str(lhs, f)
                                        || op_is_str(rhs, f) =>
                                {
                                    req.needs_str_eq = true;
                                }
                                _ => {}
                            },
                            MirRvalue::Len(op) if op_is_str(op, f) => req.needs_str_len = true,
                            MirRvalue::Cast {
                                from_ty,
                                to_ty: HrType::Str,
                                ..
                            } => {
                                if *from_ty == HrType::Float {
                                    req.needs_f64_to_str = true;
                                } else if *from_ty == HrType::Char {
                                    req.needs_char_to_str = true;
                                } else if from_ty.is_unsigned_int() {
                                    req.needs_u64_to_str = true;
                                } else if *from_ty != HrType::Str && *from_ty != HrType::Bool {
                                    req.needs_i64_to_str = true;
                                }
                            }
                            _ => {}
                        },
                        MirStmt::Print { operand, ty, .. } => {
                            req.needs_print = true;
                            if *ty == HrType::Str
                                && !matches!(operand, MirOperand::Const(MirConst::Str(_)))
                            {
                                req.needs_str_len = true;
                            }
                            match ty {
                                HrType::Array(inner) if **inner == HrType::Str => {
                                    req.needs_str_concat = true;
                                    req.needs_array_str_fmt = true;
                                }
                                HrType::Array(inner) if inner.is_unsigned_int() => {
                                    req.needs_str_concat = true;
                                    req.needs_u64_to_str = true;
                                    req.needs_array_u64_fmt = true;
                                }
                                HrType::Array(inner)
                                    if matches!(
                                        inner.as_ref(),
                                        HrType::Int | HrType::SizedInt(_)
                                    ) =>
                                {
                                    req.needs_str_concat = true;
                                    req.needs_i64_to_str = true;
                                    req.needs_array_i64_fmt = true;
                                }
                                HrType::Ref(inner, _) | HrType::RefMut(inner, _)
                                    if matches!(
                                        inner.as_ref(),
                                        HrType::Int
                                            | HrType::SizedInt(_)
                                            | HrType::Float
                                            | HrType::Bool
                                            | HrType::Char
                                            | HrType::Str
                                    ) =>
                                {
                                    req.needs_str_concat = true;
                                    match inner.as_ref() {
                                        HrType::Float => req.needs_f64_to_str = true,
                                        HrType::Char => req.needs_char_to_str = true,
                                        HrType::Str | HrType::Bool => {}
                                        t if t.is_unsigned_int() => req.needs_u64_to_str = true,
                                        _ => req.needs_i64_to_str = true,
                                    }
                                }
                                HrType::Char => {
                                    req.needs_char_to_str = true;
                                }
                                HrType::Bool => {}
                                _ if mode == WasmAbiMode::CompatI32 => {
                                    if *ty == HrType::Float {
                                        req.needs_f64_to_str = true;
                                    } else if matches!(
                                        ty,
                                        HrType::SizedInt(IntKind::U64 | IntKind::Usize)
                                    ) {
                                        req.needs_u64_to_str = true;
                                    } else if *ty != HrType::Str {
                                        req.needs_i64_to_str = true;
                                    }
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
                if let MirTerminator::Call {
                    callee: MirOperand::Const(MirConst::FnRef(fname)),
                    args,
                    is_indirect: false,
                    ..
                } = &bb.terminator
                {
                    match fname.as_str() {
                        PSEUDO_READ_LINE => req.needs_read_line = true,
                        "hr_str_len" | "_len" => req.needs_str_len = true,
                        "hr_str_eq" => req.needs_str_eq = true,
                        "hr_str_concat" => req.needs_str_concat = true,
                        super::MIR_FN_ARRAY_CLONE => req.needs_array_clone = true,
                        super::MIR_FN_ARRAY_PUSH => req.needs_array_push = true,
                        super::MIR_FN_ARRAY_POP => req.needs_array_pop = true,
                        "ui_set_text" | "ui_notify" | "vfs_sync"
                            if mode == WasmAbiMode::CompatI32
                                && !matches!(
                                    args.first(),
                                    Some(MirOperand::Const(MirConst::Str(_)))
                                ) =>
                        {
                            req.needs_str_len = true;
                        }
                        _ => {}
                    }
                }
            }
        }
        if req.needs_str_eq || req.needs_str_concat {
            req.needs_str_len = true;
        }
        if req.needs_str_len || req.needs_cstr_pack {
            req.needs_cstr_len = true;
        }
        req
    }
}

fn visit_operand_fnrefs(op: &MirOperand, out: &mut BTreeSet<String>) {
    if let MirOperand::Const(MirConst::FnRef(name)) = op {
        out.insert(name.clone());
    }
}

fn collect_fnref_value_targets(mir: &MirProgram) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for f in &mir.functions {
        for bb in &f.blocks {
            for stmt in &bb.stmts {
                match stmt {
                    MirStmt::Assign { rvalue, .. } => match rvalue {
                        MirRvalue::Use(op)
                        | MirRvalue::UnaryOp { operand: op, .. }
                        | MirRvalue::Cast { operand: op, .. }
                        | MirRvalue::Len(op)
                        | MirRvalue::Discriminant(op)
                        | MirRvalue::MemReadU16(op) => visit_operand_fnrefs(op, &mut out),
                        MirRvalue::BinaryOp { lhs, rhs, .. } => {
                            visit_operand_fnrefs(lhs, &mut out);
                            visit_operand_fnrefs(rhs, &mut out);
                        }
                        MirRvalue::Aggregate { operands, .. } => {
                            for op in operands {
                                visit_operand_fnrefs(op, &mut out);
                            }
                        }
                        MirRvalue::Ref { .. } => {}
                    },
                    MirStmt::Print { operand, .. } => visit_operand_fnrefs(operand, &mut out),
                    MirStmt::MemWriteU16 { addr, value } => {
                        visit_operand_fnrefs(addr, &mut out);
                        visit_operand_fnrefs(value, &mut out);
                    }
                    MirStmt::StorageLive(_)
                    | MirStmt::StorageDead(_)
                    | MirStmt::Drop { .. }
                    | MirStmt::SlobStep { .. }
                    | MirStmt::Nop => {}
                }
            }
            match &bb.terminator {
                MirTerminator::SwitchInt { discr, .. } => visit_operand_fnrefs(discr, &mut out),
                MirTerminator::Call {
                    callee,
                    args,
                    is_indirect,
                    ..
                } => {
                    if *is_indirect {
                        visit_operand_fnrefs(callee, &mut out);
                    }
                    for arg in args {
                        visit_operand_fnrefs(arg, &mut out);
                    }
                }
                MirTerminator::Goto(_) | MirTerminator::Return | MirTerminator::Unreachable => {}
            }
        }
    }
    out
}

fn compile_mir_inner(
    mir: &MirProgram,
    mode: WasmAbiMode,
    prepared: Option<&PreparedWasmProgram>,
) -> Result<Vec<u8>, String> {
    let mut types = TypePool::default();
    let mut imports: Vec<(&str, &str, u32)> = Vec::new();
    let mut host_imports = HostImportIds::default();
    let mut compat_externs: BTreeMap<String, CompatExternInfo> = BTreeMap::new();
    let defined_names: BTreeSet<&str> = mir.functions.iter().map(|f| f.name.as_str()).collect();
    let mut fn_indices = BTreeMap::new();
    let mut fn_param_counts = BTreeMap::new();
    let mut fn_first_param_is_ref = BTreeMap::new();

    // First-pass scan for print/read_line/compat_extern requirements before building import table.
    let prepared_read_line = prepared.is_some_and(|p| p.needs_read_line);
    let pre_reqs = ModuleRequirements::scan(mir, mode, prepared_read_line, &compat_externs);

    let mut host_read_line_idx = None;
    match mode {
        WasmAbiMode::StandardI64 => {
            if pre_reqs.needs_print {
                let t_i64 = types.intern(vec![VALTYPE_I64], vec![]);
                let t_f64 = types.intern(vec![VALTYPE_F64], vec![]);
                let t_str = types.intern(vec![VALTYPE_I32, VALTYPE_I32], vec![]);
                host_imports.print_i64_idx = Some(imports.len() as u32);
                imports.push(("env", "hr_print_i64", t_i64));
                host_imports.print_u64_idx = Some(imports.len() as u32);
                imports.push(("env", "hr_print_u64", t_i64));
                host_imports.print_f64_idx = Some(imports.len() as u32);
                imports.push(("env", "hr_print_f64", t_f64));
                host_imports.print_str_idx = Some(imports.len() as u32);
                imports.push(("env", "hr_print_str", t_str));
            }
            if pre_reqs.needs_read_line {
                let t_rl = types.intern(vec![VALTYPE_I32, VALTYPE_I32], vec![VALTYPE_I32]);
                host_read_line_idx = Some(imports.len() as u32);
                imports.push(("env", "hr_read_line", t_rl));
            }
            for ext in &mir.externs {
                if defined_names.contains(ext.name.as_str()) || fn_indices.contains_key(&ext.name) {
                    continue;
                }
                let ext_idx = imports.len() as u32;
                let sig = types.intern(vec![VALTYPE_I64; ext.params.len()], vec![VALTYPE_I64]);
                let mod_name = if imports
                    .iter()
                    .any(|(m, n, _)| *m == "env" && *n == ext.name)
                {
                    "ffi"
                } else {
                    "env"
                };
                imports.push((mod_name, ext.name.as_str(), sig));
                fn_indices.insert(ext.name.clone(), ext_idx);
                fn_param_counts.insert(ext.name.clone(), ext.params.len());
                fn_first_param_is_ref.insert(ext.name.clone(), false);
            }
        }
        WasmAbiMode::CompatI32 => {
            let t_3i32 = types.intern(vec![VALTYPE_I32, VALTYPE_I32, VALTYPE_I32], vec![]);
            let t_2i32 = types.intern(vec![VALTYPE_I32, VALTYPE_I32], vec![]);
            let t_1i32 = types.intern(vec![VALTYPE_I32], vec![]);
            host_imports.ui_set_text_idx = Some(imports.len() as u32);
            imports.push(("env", "ui_set_text", t_3i32));
            host_imports.ui_notify_idx = Some(imports.len() as u32);
            imports.push(("env", "ui_notify", t_2i32));
            host_imports.vfs_sync_idx = Some(imports.len() as u32);
            imports.push(("env", "vfs_sync", t_3i32));
            host_imports.print_i32_idx = Some(imports.len() as u32);
            imports.push(("env", "hr_print_i32", t_1i32));
            host_imports.print_str_idx = Some(imports.len() as u32);
            imports.push(("env", "hr_print_str", t_2i32));
            if pre_reqs.needs_read_line {
                let t_rl = types.intern(vec![VALTYPE_I32, VALTYPE_I32], vec![VALTYPE_I32]);
                host_read_line_idx = Some(imports.len() as u32);
                imports.push(("env", "hr_read_line", t_rl));
            }
            for ext in &mir.externs {
                if is_inline_compat_intrinsic(&ext.name)
                    || defined_names.contains(ext.name.as_str())
                    || compat_externs.contains_key(&ext.name)
                {
                    continue;
                }
                let ext_idx = imports.len() as u32;
                let p_vts: Vec<u8> = ext.params.iter().map(compat_valtype).collect();
                let r_vt = compat_valtype(&ext.ret_ty);
                let sig = types.intern(p_vts, vec![r_vt]);
                imports.push(("env", ext.name.as_str(), sig));
                compat_externs.insert(
                    ext.name.clone(),
                    CompatExternInfo {
                        fidx: ext_idx,
                        param_tys: ext.params.clone(),
                        ret_ty: ext.ret_ty.clone(),
                    },
                );
            }
        }
    }

    let reqs = ModuleRequirements::scan(mir, mode, prepared_read_line, &compat_externs);

    // Register local defined functions:
    //   [0]: __hr_alloc
    //   [1..=M]: mir.functions
    //   [M+1..]: on-demand synthesized helpers
    //   [..]: FnRef closure thunks
    //   [..]: CompatI32 export wrapper thunks
    let alloc_fn_idx = imports.len() as u32;
    let alloc_sig = types.intern(vec![VALTYPE_I32], vec![VALTYPE_I64]);
    let mut fn_type_indices = vec![alloc_sig];
    let mut fn_table_slots = BTreeMap::new();
    let mut table_funcs = Vec::new();

    for (i, f) in mir.functions.iter().enumerate() {
        let fidx = alloc_fn_idx + 1 + (i as u32);
        fn_indices.insert(f.name.clone(), fidx);
        fn_param_counts.insert(f.name.clone(), f.param_count);
        let first_is_ref = f.param_count >= 1
            && f.locals
                .get(1)
                .is_some_and(|l| matches!(l.ty, HrType::Ref(..) | HrType::RefMut(..)));
        fn_first_param_is_ref.insert(f.name.clone(), first_is_ref);
        let sig = types.intern(vec![VALTYPE_I64; f.param_count], vec![VALTYPE_I64]);
        fn_type_indices.push(sig);
        let slot = table_funcs.len() as u32;
        fn_table_slots.insert(f.name.clone(), slot);
        table_funcs.push(fidx);
    }

    let mut helpers = WasmHelperIds {
        alloc_idx: alloc_fn_idx,
        ..WasmHelperIds::default()
    };
    let mut alloc_helper = |params: Vec<u8>, results: Vec<u8>| -> u32 {
        let fidx = alloc_fn_idx + (fn_type_indices.len() as u32);
        let sig = types.intern(params, results);
        fn_type_indices.push(sig);
        fidx
    };
    if reqs.needs_pow {
        helpers.pow_i64_idx = Some(alloc_helper(
            vec![VALTYPE_I64, VALTYPE_I64],
            vec![VALTYPE_I64],
        ));
    }
    if reqs.needs_cstr_len {
        helpers.cstr_len_idx = Some(alloc_helper(vec![VALTYPE_I32], vec![VALTYPE_I32]));
    }
    if reqs.needs_cstr_pack {
        helpers.cstr_pack_idx = Some(alloc_helper(vec![VALTYPE_I32], vec![VALTYPE_I64]));
    }
    if reqs.needs_str_len {
        helpers.str_len_idx = Some(alloc_helper(vec![VALTYPE_I64], vec![VALTYPE_I64]));
    }
    if reqs.needs_str_eq {
        helpers.str_eq_idx = Some(alloc_helper(
            vec![VALTYPE_I64, VALTYPE_I64],
            vec![VALTYPE_I64],
        ));
    }
    if reqs.needs_str_concat {
        helpers.str_concat_idx = Some(alloc_helper(
            vec![VALTYPE_I64, VALTYPE_I64],
            vec![VALTYPE_I64],
        ));
    }
    if reqs.needs_u64_to_str {
        helpers.u64_to_str_idx = Some(alloc_helper(vec![VALTYPE_I64], vec![VALTYPE_I64]));
    }
    if reqs.needs_i64_to_str {
        helpers.i64_to_str_idx = Some(alloc_helper(vec![VALTYPE_I64], vec![VALTYPE_I64]));
    }
    if reqs.needs_f64_to_str {
        helpers.f64_to_str_idx = Some(alloc_helper(vec![VALTYPE_I64], vec![VALTYPE_I64]));
    }
    if reqs.needs_char_to_str {
        helpers.char_to_str_idx = Some(alloc_helper(vec![VALTYPE_I64], vec![VALTYPE_I64]));
    }
    if reqs.needs_read_line {
        helpers.read_line_idx = Some(alloc_helper(vec![], vec![VALTYPE_I64]));
    }
    if reqs.needs_array_clone {
        helpers.array_clone_idx = Some(alloc_helper(vec![VALTYPE_I64], vec![VALTYPE_I64]));
    }
    if reqs.needs_array_push {
        helpers.array_push_idx = Some(alloc_helper(
            vec![VALTYPE_I64, VALTYPE_I64],
            vec![VALTYPE_I64],
        ));
    }
    if reqs.needs_array_pop {
        helpers.array_pop_idx = Some(alloc_helper(vec![VALTYPE_I64], vec![VALTYPE_I64]));
    }
    if reqs.needs_array_i64_fmt {
        helpers.array_i64_fmt_idx = Some(alloc_helper(vec![VALTYPE_I64], vec![VALTYPE_I64]));
    }
    if reqs.needs_array_u64_fmt {
        helpers.array_u64_fmt_idx = Some(alloc_helper(vec![VALTYPE_I64], vec![VALTYPE_I64]));
    }
    if reqs.needs_array_str_fmt {
        helpers.array_str_fmt_idx = Some(alloc_helper(vec![VALTYPE_I64], vec![VALTYPE_I64]));
    }

    // Synthesize 0-capture closure-ABI thunks + static env cells for referenced named functions.
    let mut strings = StringPool::new();
    let mut fnref_env_addrs = BTreeMap::new();
    let mut fnref_thunk_bodies = Vec::new();
    for target_name in collect_fnref_value_targets(mir) {
        if let (Some(&target_fidx), Some(&param_count)) = (
            fn_indices.get(&target_name),
            fn_param_counts.get(&target_name),
        ) {
            let thunk_fidx = alloc_fn_idx + (fn_type_indices.len() as u32);
            let thunk_sig = types.intern(vec![VALTYPE_I64; 1 + param_count], vec![VALTYPE_I64]);
            fn_type_indices.push(thunk_sig);
            let thunk_slot = table_funcs.len() as u32;
            table_funcs.push(thunk_fidx);
            let env_addr = strings.intern_i64_word(i64::from(thunk_slot));
            fnref_env_addrs.insert(target_name, env_addr);
            fnref_thunk_bodies.push(build_fnref_thunk_body(target_fidx, param_count));
        }
    }

    // Collect module-level user globals (Globals 3..).
    let mut user_globals_list: Vec<(String, WasmGlobalEntry)> = Vec::new();
    let mut user_globals_map: BTreeMap<String, WasmGlobalEntry> = BTreeMap::new();
    if let Some(prep) = prepared {
        for g in &prep.mut_globals {
            let idx = RESERVED_GLOBAL_COUNT + (user_globals_list.len() as u32);
            let entry = lower_prepared_global(g, idx, mode, &mut strings);
            user_globals_list.push((g.name.clone(), entry));
            user_globals_map.insert(g.name.clone(), entry);
        }
        if mode == WasmAbiMode::CompatI32 {
            for g in &prep.const_globals {
                if user_globals_map.contains_key(&g.name) {
                    continue;
                }
                let idx = RESERVED_GLOBAL_COUNT + (user_globals_list.len() as u32);
                let entry = lower_prepared_global(g, idx, mode, &mut strings);
                user_globals_list.push((g.name.clone(), entry));
                user_globals_map.insert(g.name.clone(), entry);
            }
        }
    }

    let slob_exempt_fns = match prepared {
        Some(p) => p.slob_exempt_fns.clone(),
        None => BTreeSet::new(),
    };

    let mut struct_field_tys: BTreeMap<String, Vec<HrType>> = BTreeMap::new();
    for s in &mir.structs {
        struct_field_tys.insert(
            s.name.clone(),
            s.fields.iter().map(|(_, ty)| ty.clone()).collect(),
        );
    }

    let mut ctx = ModuleEmitCtx {
        mode,
        types,
        strings,
        fn_indices,
        fn_first_param_is_ref,
        fn_table_slots,
        fnref_env_addrs,
        table_funcs,
        compat_externs,
        user_globals: user_globals_map,
        struct_field_tys,
        slob_exempt_fns,
        host_imports,
        helpers,
    };

    // Emit user function bodies BEFORE helper static strings so user strings start at DATA_BASE_ADDR.
    let mut user_bodies = Vec::with_capacity(mir.functions.len());
    for f in &mir.functions {
        user_bodies.push(ctx.emit_function(f)?);
    }

    // Build on-demand helper bodies in the exact order registered above.
    let mut helper_bodies = Vec::new();
    if ctx.helpers.pow_i64_idx.is_some() {
        helper_bodies.push(build_pow_i64_body());
    }
    if ctx.helpers.cstr_len_idx.is_some() {
        helper_bodies.push(build_cstr_len_body());
    }
    if ctx.helpers.cstr_pack_idx.is_some() {
        let Some(cstr_len_idx) = ctx.helpers.cstr_len_idx else {
            return Err(String::from("Internal error: cstr_pack missing cstr_len"));
        };
        helper_bodies.push(build_cstr_pack_body(cstr_len_idx));
    }
    if ctx.helpers.str_len_idx.is_some() {
        let Some(cstr_len_idx) = ctx.helpers.cstr_len_idx else {
            return Err(String::from("Internal error: str_len missing cstr_len"));
        };
        helper_bodies.push(build_str_len_body(cstr_len_idx));
    }
    if ctx.helpers.str_eq_idx.is_some() {
        let Some(str_len_idx) = ctx.helpers.str_len_idx else {
            return Err(String::from("Internal error: str_eq missing str_len"));
        };
        helper_bodies.push(build_str_eq_body(str_len_idx));
    }
    if ctx.helpers.str_concat_idx.is_some() {
        let Some(str_len_idx) = ctx.helpers.str_len_idx else {
            return Err(String::from("Internal error: str_concat missing str_len"));
        };
        helper_bodies.push(build_str_concat_body(str_len_idx, alloc_fn_idx));
    }
    if ctx.helpers.u64_to_str_idx.is_some() {
        helper_bodies.push(build_u64_to_str_body(alloc_fn_idx));
    }
    if ctx.helpers.i64_to_str_idx.is_some() {
        helper_bodies.push(build_i64_to_str_body(alloc_fn_idx));
    }
    if ctx.helpers.f64_to_str_idx.is_some() {
        let statics = FloatFmtStaticStrings {
            nan_packed: ctx.strings.intern_packed("NaN"),
            inf_packed: ctx.strings.intern_packed("inf"),
            neg_inf_packed: ctx.strings.intern_packed("-inf"),
            zero_packed: ctx.strings.intern_packed("0"),
            neg_zero_packed: ctx.strings.intern_packed("-0"),
        };
        helper_bodies.push(build_f64_to_str_body(alloc_fn_idx, statics));
    }
    if ctx.helpers.char_to_str_idx.is_some() {
        helper_bodies.push(build_char_to_str_body(alloc_fn_idx));
    }
    if ctx.helpers.read_line_idx.is_some() {
        let Some(host_rl) = host_read_line_idx else {
            return Err(String::from(
                "Internal error: read_line missing host import",
            ));
        };
        helper_bodies.push(build_read_line_body(alloc_fn_idx, host_rl));
    }
    if ctx.helpers.array_clone_idx.is_some() {
        helper_bodies.push(build_array_clone_body(alloc_fn_idx));
    }
    if ctx.helpers.array_push_idx.is_some() {
        helper_bodies.push(build_array_push_body(alloc_fn_idx));
    }
    if ctx.helpers.array_pop_idx.is_some() {
        helper_bodies.push(build_array_pop_body());
    }
    if ctx.helpers.array_i64_fmt_idx.is_some()
        || ctx.helpers.array_u64_fmt_idx.is_some()
        || ctx.helpers.array_str_fmt_idx.is_some()
    {
        let Some(cat_idx) = ctx.helpers.str_concat_idx else {
            return Err(String::from("Internal error: array_fmt missing str_concat"));
        };
        let statics = ArrayFmtStatics {
            lbracket_packed: ctx.strings.intern_packed("["),
            sep_packed: ctx.strings.intern_packed(", "),
            rbracket_packed: ctx.strings.intern_packed("]"),
        };
        if ctx.helpers.array_i64_fmt_idx.is_some() {
            let Some(i64_idx) = ctx.helpers.i64_to_str_idx else {
                return Err(String::from(
                    "Internal error: array_i64_fmt missing i64_to_str",
                ));
            };
            helper_bodies.push(build_array_fmt_body(cat_idx, Some(i64_idx), statics));
        }
        if ctx.helpers.array_u64_fmt_idx.is_some() {
            let Some(u64_idx) = ctx.helpers.u64_to_str_idx else {
                return Err(String::from(
                    "Internal error: array_u64_fmt missing u64_to_str",
                ));
            };
            helper_bodies.push(build_array_fmt_body(cat_idx, Some(u64_idx), statics));
        }
        if ctx.helpers.array_str_fmt_idx.is_some() {
            helper_bodies.push(build_array_fmt_body(cat_idx, None, statics));
        }
    }

    // Build CompatI32 export wrapper thunks & final export list.
    let mut compat_export_bodies = Vec::new();
    let mut seen_export_names: BTreeSet<String> = BTreeSet::new();
    let mut export_entries: Vec<(String, u8, u32)> = Vec::new();
    seen_export_names.insert(String::from("memory"));
    export_entries.push((String::from("memory"), EXPORT_KIND_MEMORY, 0));

    let has_exec_top_stmts = prepared.is_none_or(|p| p.has_exec_top_stmts);
    let user_has_start = mir.functions.iter().any(|f| f.name == COMPAT_START_EXPORT);

    match mode {
        WasmAbiMode::StandardI64 => {
            for f in &mir.functions {
                if f.name == MIR_MAIN_FN_NAME && (!has_exec_top_stmts || f.param_count > 0) {
                    continue;
                }
                if let Some(&fidx) = ctx.fn_indices.get(&f.name) {
                    if seen_export_names.insert(f.name.clone()) {
                        export_entries.push((f.name.clone(), EXPORT_KIND_FUNC, fidx));
                    }
                }
            }
        }
        WasmAbiMode::CompatI32 => {
            for f in &mir.functions {
                if f.name.starts_with(CLOSURE_FN_PREFIX) {
                    continue;
                }
                let export_name = if f.name == MIR_MAIN_FN_NAME {
                    if !has_exec_top_stmts || user_has_start || f.param_count > 0 {
                        continue;
                    }
                    String::from(COMPAT_START_EXPORT)
                } else {
                    f.name.clone()
                };
                let Some(&internal_fidx) = ctx.fn_indices.get(&f.name) else {
                    continue;
                };
                if !seen_export_names.insert(export_name.clone()) {
                    continue;
                }
                let param_tys: Vec<HrType> = f
                    .locals
                    .iter()
                    .skip(1)
                    .take(f.param_count)
                    .map(|l| l.ty.clone())
                    .collect();
                let ext_params: Vec<u8> = param_tys.iter().map(compat_valtype).collect();
                let ext_ret = compat_valtype(&f.ret_ty);
                let wrapper_fidx = alloc_fn_idx + (fn_type_indices.len() as u32);
                let wrapper_sig = ctx.types.intern(ext_params, vec![ext_ret]);
                fn_type_indices.push(wrapper_sig);
                compat_export_bodies.push(build_compat_export_thunk_body(
                    internal_fidx,
                    &param_tys,
                    &f.ret_ty,
                    ctx.helpers.cstr_pack_idx,
                ));
                export_entries.push((export_name, EXPORT_KIND_FUNC, wrapper_fidx));
            }
            if seen_export_names.insert(String::from(ARENA_PTR_EXPORT)) {
                export_entries.push((
                    String::from(ARENA_PTR_EXPORT),
                    EXPORT_KIND_GLOBAL,
                    GLOBAL_HEAP_PTR,
                ));
            }
            for (gname, entry) in &user_globals_list {
                if gname.starts_with(STAN_ACTIVE_PREFIX) {
                    continue;
                }
                if seen_export_names.insert(gname.clone()) {
                    export_entries.push((gname.clone(), EXPORT_KIND_GLOBAL, entry.idx));
                }
            }
        }
    }

    let mut bodies = Vec::with_capacity(
        1 + user_bodies.len()
            + helper_bodies.len()
            + fnref_thunk_bodies.len()
            + compat_export_bodies.len(),
    );
    bodies.push(build_alloc_helper_body());
    bodies.extend(user_bodies);
    bodies.extend(helper_bodies);
    bodies.extend(fnref_thunk_bodies);
    bodies.extend(compat_export_bodies);

    // Derive non-overlapping heap base and sufficient initial memory pages from final data size.
    let data_end = DATA_BASE_ADDR.saturating_add(ctx.strings.bytes.len() as u32);
    let heap_base = (data_end.saturating_add(7) & !7).max(MIN_HEAP_BASE_ADDR);
    let dynamic_pages = heap_base
        .saturating_add(WASM_PAGE_SIZE)
        .saturating_add(WASM_PAGE_SIZE - 1)
        / WASM_PAGE_SIZE;
    let initial_mem_pages =
        if mode == WasmAbiMode::CompatI32 && prepared.is_some_and(|p| p.needs_kernel_arena) {
            dynamic_pages.max(KERNEL_WASM_MEMORY_PAGES)
        } else {
            dynamic_pages
        };

    let mut wasm = Vec::with_capacity(1024);
    wasm.extend_from_slice(&WASM_MAGIC);
    wasm.extend_from_slice(&WASM_VERSION);

    // Section 1: Types
    let mut sec_type = Vec::new();
    push_u32_leb(&mut sec_type, ctx.types.sigs.len() as u32);
    for (params, results) in &ctx.types.sigs {
        sec_type.push(FUNC_TYPE_TAG);
        push_u32_leb(&mut sec_type, params.len() as u32);
        sec_type.extend_from_slice(params);
        push_u32_leb(&mut sec_type, results.len() as u32);
        sec_type.extend_from_slice(results);
    }
    push_section(&mut wasm, SEC_TYPE, &sec_type);

    // Section 2: Imports
    if !imports.is_empty() {
        let mut sec_imp = Vec::new();
        push_u32_leb(&mut sec_imp, imports.len() as u32);
        for (mod_name, name, tidx) in &imports {
            push_str(&mut sec_imp, mod_name);
            push_str(&mut sec_imp, name);
            sec_imp.push(0x00);
            push_u32_leb(&mut sec_imp, *tidx);
        }
        push_section(&mut wasm, SEC_IMPORT, &sec_imp);
    }

    // Section 3: Functions
    let mut sec_fn = Vec::new();
    push_u32_leb(&mut sec_fn, fn_type_indices.len() as u32);
    for &tidx in &fn_type_indices {
        push_u32_leb(&mut sec_fn, tidx);
    }
    push_section(&mut wasm, SEC_FUNCTION, &sec_fn);

    // Section 4: Indirect Function Table (for closures / first-class functions)
    if !ctx.table_funcs.is_empty() {
        let mut sec_tbl = Vec::new();
        push_u32_leb(&mut sec_tbl, 1);
        sec_tbl.push(FUNCREF_TYPE);
        sec_tbl.push(0x00);
        push_u32_leb(&mut sec_tbl, ctx.table_funcs.len() as u32);
        push_section(&mut wasm, SEC_TABLE, &sec_tbl);
    }

    // Section 5: Linear Memory
    let mut sec_mem = Vec::new();
    push_u32_leb(&mut sec_mem, 1);
    sec_mem.push(0x00);
    push_u32_leb(&mut sec_mem, initial_mem_pages);
    push_section(&mut wasm, SEC_MEMORY, &sec_mem);

    // Section 6: Globals (heap_ptr: mut i32, slob_steps: mut i64, slob_active: mut i32, user globals...)
    let mut sec_glob = Vec::new();
    push_u32_leb(
        &mut sec_glob,
        RESERVED_GLOBAL_COUNT + (user_globals_list.len() as u32),
    );
    sec_glob.extend_from_slice(&[VALTYPE_I32, 0x01]);
    emit_i32_const(&mut sec_glob, heap_base as i32);
    sec_glob.push(OP_END);
    sec_glob.extend_from_slice(&[VALTYPE_I64, 0x01]);
    emit_i64_const(&mut sec_glob, 0);
    sec_glob.push(OP_END);
    sec_glob.extend_from_slice(&[VALTYPE_I32, 0x01]);
    emit_i32_const(&mut sec_glob, 0);
    sec_glob.push(OP_END);
    for (_, entry) in &user_globals_list {
        let mut_flag = u8::from(entry.mutable);
        match entry.init {
            WasmGlobalInit::I32(v) => {
                sec_glob.extend_from_slice(&[VALTYPE_I32, mut_flag]);
                emit_i32_const(&mut sec_glob, v);
            }
            WasmGlobalInit::I64(v) => {
                sec_glob.extend_from_slice(&[VALTYPE_I64, mut_flag]);
                emit_i64_const(&mut sec_glob, v);
            }
            WasmGlobalInit::F64(f) => {
                sec_glob.extend_from_slice(&[VALTYPE_F64, mut_flag]);
                emit_f64_const(&mut sec_glob, f);
            }
        }
        sec_glob.push(OP_END);
    }
    push_section(&mut wasm, SEC_GLOBAL, &sec_glob);

    // Section 7: Exports
    let mut sec_exp = Vec::new();
    push_u32_leb(&mut sec_exp, export_entries.len() as u32);
    for (name, kind, idx) in &export_entries {
        push_str(&mut sec_exp, name);
        sec_exp.push(*kind);
        push_u32_leb(&mut sec_exp, *idx);
    }
    push_section(&mut wasm, SEC_EXPORT, &sec_exp);

    // Section 9: Elements (populate funcref table 0 starting at slot 0)
    if !ctx.table_funcs.is_empty() {
        let mut sec_elem = Vec::new();
        push_u32_leb(&mut sec_elem, 1);
        push_u32_leb(&mut sec_elem, 0);
        emit_i32_const(&mut sec_elem, 0);
        sec_elem.push(OP_END);
        push_u32_leb(&mut sec_elem, ctx.table_funcs.len() as u32);
        for &fidx in &ctx.table_funcs {
            push_u32_leb(&mut sec_elem, fidx);
        }
        push_section(&mut wasm, SEC_ELEMENT, &sec_elem);
    }

    // Section 10: Code
    let mut sec_code = Vec::new();
    push_u32_leb(&mut sec_code, bodies.len() as u32);
    for body in &bodies {
        push_u32_leb(&mut sec_code, body.len() as u32);
        sec_code.extend_from_slice(body);
    }
    push_section(&mut wasm, SEC_CODE, &sec_code);

    // Section 11: Data (interned UTF-8 string literals and static FnRef env cells)
    if !ctx.strings.bytes.is_empty() {
        let mut sec_data = Vec::new();
        push_u32_leb(&mut sec_data, 1);
        push_u32_leb(&mut sec_data, 0);
        emit_i32_const(&mut sec_data, DATA_BASE_ADDR as i32);
        sec_data.push(OP_END);
        push_u32_leb(&mut sec_data, ctx.strings.bytes.len() as u32);
        sec_data.extend_from_slice(&ctx.strings.bytes);
        push_section(&mut wasm, SEC_DATA, &sec_data);
    }

    Ok(wasm)
}

/// Compiles a verified [`MirProgram`] into a WebAssembly binary module using `mode`.
pub fn compile_mir_to_wasm(mir: &MirProgram, mode: WasmAbiMode) -> Result<Vec<u8>, String> {
    compile_mir_inner(mir, mode, None)
}

/// Compiles a verified [`MirProgram`] into a 64-bit WebAssembly binary module.
pub fn compile_mir_to_wasm64(mir: &MirProgram) -> Result<Vec<u8>, String> {
    compile_mir_to_wasm(mir, WasmAbiMode::StandardI64)
}

/// Prepares an HR-Lang [`Program`] for MIR lowering by downstream JIT/Wasm backends.
pub(crate) fn prepare_program_for_jit(
    program: &Program,
    mode: WasmAbiMode,
) -> Result<prep::PreparedWasmProgram, String> {
    prepare_program_for_wasm(program, mode)
}

/// Prepares, lowers to typed CFG MIR, optimizes, verifies, and compiles an HR-Lang [`Program`]
/// into WebAssembly using the requested [`WasmAbiMode`].
pub fn compile_program_to_wasm(program: &Program, mode: WasmAbiMode) -> Result<Vec<u8>, String> {
    let prepared = prepare_program_for_jit(program, mode)?;
    let extra_fn_rets: Vec<(String, HrType)> = prepared
        .mut_globals
        .iter()
        .map(|g| {
            (
                format!("{PSEUDO_GLOBAL_GET_PREFIX}{}", g.name),
                g.ty.clone(),
            )
        })
        .collect();
    let mir = lower_optimize_and_verify_with_fn_rets(
        &prepared.program,
        MirOverflowMode::Wrapping,
        &extra_fn_rets,
    )
    .map_err(|errs| {
        errs.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    compile_mir_inner(&mir, mode, Some(&prepared))
}

/// Lowers, optimizes, verifies, and compiles an HR-Lang [`Program`] into 64-bit WebAssembly.
pub fn compile_program_to_wasm64(program: &Program) -> Result<Vec<u8>, String> {
    compile_program_to_wasm(program, WasmAbiMode::StandardI64)
}

/// Parses and compiles HR-Lang source code through typed CFG MIR into WebAssembly using `mode`.
pub fn compile_source_to_wasm(source: &str, mode: WasmAbiMode) -> Result<Vec<u8>, String> {
    let tokens = crate::lexer::tokenize(source).map_err(|e| format!("lex error: {e:?}"))?;
    let program = crate::parser::parse(tokens).map_err(|e| format!("parse error: {e:?}"))?;
    compile_program_to_wasm(&program, mode)
}

/// Parses and compiles HR-Lang source code through typed CFG MIR into 64-bit WebAssembly.
pub fn compile_source_to_wasm64(source: &str) -> Result<Vec<u8>, String> {
    compile_source_to_wasm(source, WasmAbiMode::StandardI64)
}
