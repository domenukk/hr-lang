//! Coverage-guided `LibAFL` havoc fuzzing harness (`fuzz_wasm_translate`) for `hr_wasm`.

use hr_wasm::translate::{compile_wasm, HostFunc, ImportModule};
use libafl::{
    corpus::{Corpus, InMemoryCorpus},
    events::SimpleEventManager,
    executors::{ExitKind, InProcessExecutor},
    feedbacks::{CrashFeedback, MaxMapFeedback},
    fuzzer::{Evaluator, Fuzzer, StdFuzzer},
    inputs::{BytesInput, HasTargetBytes},
    monitors::NopMonitor,
    mutators::{havoc_mutations, HavocScheduledMutator},
    schedulers::QueueScheduler,
    stages::StdMutationalStage,
    state::{HasCorpus, HasExecutions, HasSolutions, StdState},
};
use libafl_bolts::{rands::StdRand, tuples::tuple_list};
use wasmparser::{Operator, Parser, Payload, ValType, Validator};

use crate::{
    count_covered_edges, global_target_lock, inprocess_fuzzer_lock, CoverageBuffer, FuzzRunStats,
    SoftwareEdgeRecorder,
};

const WASM_FUZZ_MAX_INPUT_BYTES: usize = 16 * 1024;
const WASM_FUZZ_BASE_ADDR: u64 = 0x1000_0000;
const WASM_FUZZ_MEM_BASE: u64 = 0x2000_0000;

fn fuzz_host_funcs() -> Vec<HostFunc> {
    vec![
        HostFunc {
            module: ImportModule::WasiPreview1,
            name: "ui_set_text",
            addr: 0xDEAD_1001,
            params: vec![ValType::I32, ValType::I32, ValType::I32],
            results: vec![],
        },
        HostFunc {
            module: ImportModule::WasiPreview1,
            name: "ui_notify",
            addr: 0xDEAD_1002,
            params: vec![ValType::I32, ValType::I32],
            results: vec![],
        },
        HostFunc {
            module: ImportModule::WasiPreview1,
            name: "vfs_sync",
            addr: 0xDEAD_1003,
            params: vec![ValType::I32, ValType::I32, ValType::I32],
            results: vec![],
        },
        HostFunc {
            module: ImportModule::WasiPreview1,
            name: "hr_print_i32",
            addr: 0xDEAD_1004,
            params: vec![ValType::I32],
            results: vec![],
        },
        HostFunc {
            module: ImportModule::WasiPreview1,
            name: "hr_print_str",
            addr: 0xDEAD_1005,
            params: vec![ValType::I32, ValType::I32],
            results: vec![],
        },
        HostFunc {
            module: ImportModule::WasiPreview1,
            name: "print",
            addr: 0xDEAD_1006,
            params: vec![ValType::I32],
            results: vec![],
        },
    ]
}

fn record_wasm_structure(bytes: &[u8], cov: &mut SoftwareEdgeRecorder) {
    if bytes.len() < 8 {
        cov.record_loc(0x2001);
        return;
    }
    if bytes[0..4] == *b"\0asm" {
        cov.record_loc(0x2002);
    }
    if bytes[4..8] == [1, 0, 0, 0] {
        cov.record_loc(0x2003);
    }
    for payload_res in Parser::new(0).parse_all(bytes) {
        let Ok(payload) = payload_res else {
            cov.record_loc(0x20FF);
            break;
        };
        match payload {
            Payload::TypeSection(_) => cov.record_loc(0x2101),
            Payload::ImportSection(_) => cov.record_loc(0x2102),
            Payload::FunctionSection(_) => cov.record_loc(0x2103),
            Payload::TableSection(_) => cov.record_loc(0x2104),
            Payload::MemorySection(_) => cov.record_loc(0x2105),
            Payload::GlobalSection(_) => cov.record_loc(0x2106),
            Payload::ExportSection(_) => cov.record_loc(0x2107),
            Payload::StartSection { .. } => cov.record_loc(0x2108),
            Payload::ElementSection(_) => cov.record_loc(0x2109),
            Payload::DataSection(_) => cov.record_loc(0x210A),
            Payload::CustomSection(_) => cov.record_loc(0x210B),
            Payload::CodeSectionEntry(body) => {
                cov.record_loc(0x210C);
                match body.get_operators_reader() {
                    Ok(ops) => {
                        for op_res in ops.into_iter().take(96) {
                            match op_res {
                                Ok(op) => record_wasm_operator(&op, cov),
                                Err(err) => {
                                    cov.record_bucket(0x20F0, (err.offset() & 0x0F) as usize);
                                    cov.record_loc(0x20FD);
                                    break;
                                }
                            }
                        }
                    }
                    Err(err) => {
                        cov.record_bucket(0x20E0, (err.offset() & 0x0F) as usize);
                    }
                }
            }
            _ => cov.record_loc(0x210F),
        }
    }
}

fn record_wasm_operator(op: &Operator<'_>, cov: &mut SoftwareEdgeRecorder) {
    let code: u16 = match op {
        Operator::Unreachable => 0x2200,
        Operator::Nop => 0x2201,
        Operator::Block { .. } => 0x2202,
        Operator::Loop { .. } => 0x2203,
        Operator::If { .. } => 0x2204,
        Operator::Else => 0x2205,
        Operator::End => 0x2206,
        Operator::Br { .. } => 0x2207,
        Operator::BrIf { .. } => 0x2208,
        Operator::BrTable { .. } => 0x2209,
        Operator::Return => 0x220A,
        Operator::Call { .. } => 0x220B,
        Operator::CallIndirect { .. } => 0x220C,
        Operator::Drop | Operator::Select | Operator::TypedSelect { .. } => 0x220D,
        Operator::LocalGet { .. } | Operator::LocalSet { .. } | Operator::LocalTee { .. } => 0x220E,
        Operator::GlobalGet { .. } | Operator::GlobalSet { .. } => 0x220F,
        Operator::I32Load { .. } | Operator::I64Load { .. } | Operator::I32Load8U { .. } => 0x2210,
        Operator::I32Store { .. } | Operator::I64Store { .. } | Operator::I32Store8 { .. } => {
            0x2211
        }
        Operator::MemorySize { .. } | Operator::MemoryGrow { .. } | Operator::MemoryCopy { .. } => {
            0x2212
        }
        Operator::I32Const { .. }
        | Operator::I64Const { .. }
        | Operator::F32Const { .. }
        | Operator::F64Const { .. } => 0x2213,
        Operator::I32Add
        | Operator::I32Sub
        | Operator::I32Mul
        | Operator::I32DivS
        | Operator::I32RemS => 0x2214,
        Operator::I64Add
        | Operator::I64Sub
        | Operator::I64Mul
        | Operator::I64DivS
        | Operator::I64RemS => 0x2215,
        Operator::I32Eqz
        | Operator::I32Eq
        | Operator::I32Ne
        | Operator::I32LtS
        | Operator::I32GtS
        | Operator::I32LeS
        | Operator::I32GeS => 0x2216,
        Operator::I32And
        | Operator::I32Or
        | Operator::I32Xor
        | Operator::I32Shl
        | Operator::I32ShrS
        | Operator::I32ShrU => 0x2217,
        Operator::F32Add | Operator::F32Sub | Operator::F64Add | Operator::F64Sub => 0x2218,
        _ => 0x221F,
    };
    cov.record_loc(code);
}

fn drive_wasm_translate(
    bytes: &[u8],
    hosts: &[HostFunc],
    cov: &mut SoftwareEdgeRecorder,
) -> ExitKind {
    if bytes.len() > WASM_FUZZ_MAX_INPUT_BYTES {
        cov.record_loc(0x20FE);
        return ExitKind::Ok;
    }
    record_wasm_structure(bytes, cov);
    let mut validator = Validator::new_with_features(wasmparser::WasmFeatures::all());
    match validator.validate_all(bytes) {
        Ok(_) => cov.record_loc(0x2301),
        Err(err) => cov.record_bucket(0x2310, (err.offset() & 0x3F) as usize),
    }
    let _guard = global_target_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match compile_wasm(bytes, hosts, WASM_FUZZ_BASE_ADDR, WASM_FUZZ_MEM_BASE) {
        Ok(compiled) => {
            cov.record_loc(0x2401);
            cov.record_bucket(0x2410, compiled.func_addrs.len());
            let code_end = WASM_FUZZ_BASE_ADDR.saturating_add(compiled.code.len() as u64);
            for (_, fidx) in &compiled.export_map {
                if (*fidx as usize) >= compiled.func_addrs.len() {
                    return ExitKind::Crash;
                }
            }
            for &addr in &compiled.func_addrs {
                let is_host = addr == 0 || hosts.iter().any(|h| h.addr == addr);
                let in_code = (WASM_FUZZ_BASE_ADDR..=code_end).contains(&addr);
                if !is_host && !in_code {
                    return ExitKind::Crash;
                }
            }
        }
        Err(msg) => {
            cov.record_bucket(0x2420, msg.len() & 0x1F);
        }
    }
    ExitKind::Ok
}

/// Builds a diverse initial `\0asm\x01\x00\x00\x00` seed corpus for `fuzz_wasm_translate`.
pub fn build_wasm_seed_corpus() -> Vec<Vec<u8>> {
    let empty_wasm = b"\0asm\x01\x00\x00\x00".to_vec();
    let minimal_func_wasm = vec![
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7f,
        0x03, 0x02, 0x01, 0x00, 0x05, 0x03, 0x01, 0x00, 0x01, 0x07, 0x09, 0x01, 0x05, b'e', b'n',
        b't', b'r', b'y', 0x00, 0x00, 0x0a, 0x06, 0x01, 0x04, 0x00, 0x41, 0x2a, 0x0b,
    ];
    let loop_wasm = hr_lang::wasm_codegen::compile_source_to_wasm(
        "cook fib_iter |d-_-b n| ~> d-_-b {uwu} \
         jk a ~> 0 >_< jk b ~> 1 >_< jk i ~> 0 >_< \
         doomscroll i <3 n {uwu} jk t ~> a +_+ b >_< a ~> b >_< b ~> t >_< i ~> i +_+ 1 >_< {owo} \
         cooked a >_< {owo}",
    )
    .expect("loop seed must compile to wasm");
    let match_wasm = hr_lang::wasm_codegen::compile_source_to_wasm(
        "cook classify |d-_-b x| ~> d-_-b {uwu} \
         jk opt ~> bet(x) >_< \
         vibe_check opt {uwu} |> bet(v) => cooked v *_* 3 >_< xD |> nope => cooked 0 >_< xD {owo} \
         cooked 0 >_< {owo}",
    )
    .expect("match seed must compile to wasm");
    let table_wasm = vec![
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x06, 0x01, 0x60, 0x01, 0x7f, 0x01,
        0x7f, 0x03, 0x02, 0x01, 0x00, 0x04, 0x04, 0x01, 0x70, 0x00, 0x02, 0x06, 0x06, 0x01, 0x7f,
        0x01, 0x41, 0x07, 0x0b, 0x07, 0x07, 0x01, 0x03, b'r', b'u', b'n', 0x00, 0x00, 0x09, 0x07,
        0x01, 0x00, 0x41, 0x00, 0x0b, 0x01, 0x00, 0x0a, 0x09, 0x01, 0x07, 0x00, 0x20, 0x00, 0x23,
        0x00, 0x6a, 0x0b,
    ];
    let canonical_eq_wasm = hr_lang::wasm_codegen::compile_source_to_wasm(
        "cook check_eq |d-_-b a, d-_-b b| ~> d-_-b {uwu} \
         vibe (a =_= b) {uwu} cooked 1 >_< {owo} \
         hold (a !_= 0) {uwu} cooked 2 >_< {owo} \
         mid {uwu} cooked 0 >_< {owo} {owo}",
    )
    .expect("canonical =_= / !_= seed must compile to wasm");
    let i64_br_table_wasm = vec![
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x06, 0x01, 0x60, 0x01, 0x7f, 0x01,
        0x7e, 0x03, 0x02, 0x01, 0x00, 0x07, 0x0c, 0x01, 0x08, b'd', b'i', b's', b'p', b'a', b't',
        b'c', b'h', 0x00, 0x00, 0x0a, 0x1d, 0x01, 0x1b, 0x00, 0x02, 0x7e, 0x02, 0x40, 0x02, 0x40,
        0x20, 0x00, 0x0e, 0x02, 0x00, 0x01, 0x01, 0x0b, 0x42, 0x0a, 0x42, 0x14, 0x7c, 0x0c, 0x01,
        0x0b, 0x42, 0x63, 0x0b, 0x0b,
    ];
    let call_indirect_mem_data_wasm = vec![
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x0a, 0x02, 0x60, 0x01, 0x7f, 0x00,
        0x60, 0x01, 0x7f, 0x01, 0x7f, 0x02, 0x0d, 0x01, 0x03, b'e', b'n', b'v', 0x05, b'p', b'r',
        b'i', b'n', b't', 0x00, 0x00, 0x03, 0x03, 0x02, 0x01, 0x01, 0x04, 0x04, 0x01, 0x70, 0x00,
        0x02, 0x05, 0x03, 0x01, 0x00, 0x01, 0x07, 0x07, 0x01, 0x03, b'r', b'u', b'n', 0x00, 0x02,
        0x09, 0x07, 0x01, 0x00, 0x41, 0x00, 0x0b, 0x01, 0x01, 0x0a, 0x21, 0x02, 0x07, 0x00, 0x20,
        0x00, 0x41, 0x01, 0x6a, 0x0b, 0x17, 0x00, 0x41, 0x00, 0x20, 0x00, 0x36, 0x02, 0x00, 0x41,
        0x00, 0x28, 0x02, 0x00, 0x10, 0x00, 0x20, 0x00, 0x41, 0x00, 0x11, 0x01, 0x00, 0x0b, 0x0b,
        0x08, 0x01, 0x00, 0x41, 0x10, 0x0b, 0x02, b'H', b'R',
    ];
    vec![
        empty_wasm,
        minimal_func_wasm,
        loop_wasm,
        match_wasm,
        table_wasm,
        canonical_eq_wasm,
        i64_br_table_wasm,
        call_indirect_mem_data_wasm,
    ]
}

/// Runs Harness 2 (`fuzz_wasm_translate`) in-process using `LibAFL` `havoc_mutations()`.
pub fn run_wasm_translate_fuzzer(
    iterations: usize,
    rng_seed: u64,
) -> Result<FuzzRunStats, libafl::Error> {
    let _fuzzer_guard = inprocess_fuzzer_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let cov_buf = CoverageBuffer::new();
    let observer = unsafe { cov_buf.make_observer("edges") };
    let mut feedback = MaxMapFeedback::new(&observer);
    let mut objective = CrashFeedback::new();

    let mut state = StdState::new(
        StdRand::with_seed(rng_seed),
        InMemoryCorpus::<BytesInput>::new(),
        InMemoryCorpus::<BytesInput>::new(),
        &mut feedback,
        &mut objective,
    )?;
    let mut mgr = SimpleEventManager::new(NopMonitor::new());
    let mut fuzzer = StdFuzzer::new(QueueScheduler::new(), feedback, objective);
    let hosts = fuzz_host_funcs();

    let mut harness = |input: &BytesInput| {
        let mut recorder = cov_buf.recorder();
        let target = input.target_bytes();
        drive_wasm_translate(&target, &hosts, &mut recorder)
    };
    let mut executor = InProcessExecutor::builder()
        .crashdump(false)
        .harness(&mut harness)
        .observers(tuple_list!(observer))
        .fuzzer(&mut fuzzer)
        .state(&mut state)
        .event_mgr(&mut mgr)
        .build()?;

    let seeds = build_wasm_seed_corpus();
    let seed_count = seeds.len();
    for seed in seeds {
        fuzzer.add_input(&mut state, &mut executor, &mut mgr, BytesInput::new(seed))?;
    }

    let max_stage_iters = core::num::NonZeroUsize::new(8).expect("non-zero stage iters");
    let mut stages = tuple_list!(StdMutationalStage::with_max_iterations(
        HavocScheduledMutator::new(havoc_mutations()),
        max_stage_iters,
    ));
    for _ in 0..iterations {
        fuzzer.fuzz_one(&mut stages, &mut executor, &mut state, &mut mgr)?;
    }

    Ok(FuzzRunStats {
        seed_count,
        rounds: iterations,
        executions: *state.executions(),
        corpus_size: state.corpus().count(),
        covered_edges: count_covered_edges(&state),
        objectives: state.solutions().count(),
        differential_checks: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wasm_seeds_validate_and_compile_through_real_hr_wasm() {
        let hosts = fuzz_host_funcs();
        let seeds = build_wasm_seed_corpus();
        assert!(seeds.len() >= 8);
        for (idx, seed) in seeds.iter().enumerate() {
            let mut validator = Validator::new_with_features(wasmparser::WasmFeatures::all());
            validator
                .validate_all(seed)
                .unwrap_or_else(|e| panic!("Wasm seed #{idx} failed wasmparser validation: {e}"));
            let mut cov = SoftwareEdgeRecorder::detached();
            assert_eq!(
                drive_wasm_translate(seed, &hosts, &mut cov),
                ExitKind::Ok,
                "Wasm seed #{idx} triggered crash in drive_wasm_translate"
            );
            if idx > 0 {
                let _guard = global_target_lock()
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let compiled = compile_wasm(seed, &hosts, WASM_FUZZ_BASE_ADDR, WASM_FUZZ_MEM_BASE)
                    .unwrap_or_else(|e| {
                        panic!("Wasm seed #{idx} failed real hr_wasm::compile_wasm: {e}")
                    });
                assert!(
                    !compiled.code.is_empty(),
                    "Wasm seed #{idx} compiled to empty machine code"
                );
            }
        }
    }
}
