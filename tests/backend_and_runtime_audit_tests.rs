//! Comprehensive backend (Interpreter, LLVM JIT, LLVM AOT, GCC AOT, Wasm) and `hr-runtime`
//! security, memory-safety, ownership, and performance regression suite (`C3`–`C6`, `H4`, `H5`,
//! `H12`, `M4`, `P1`, `P2`, `P5`).

use std::process::Command;
#[cfg(feature = "codegen")]
use std::{
    ffi::{CStr, CString},
    io::{Read, Write},
    path::PathBuf,
    process::Stdio,
    sync::atomic::{AtomicU64, Ordering},
};

use hr_lang::{
    lexer::{
        token::{LIT_EQUAL, LIT_NOT_EQUAL},
        tokenize,
    },
    middle::analyze_function_ghosting_with_enums,
    parser::parse,
    wasm_codegen::compile_source_to_wasm,
};

#[cfg(feature = "codegen")]
static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "codegen")]
fn unique_temp_dir(tag: &str) -> PathBuf {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("hr_a6_audit_{tag}_{}_{seq}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[cfg(feature = "codegen")]
mod common;

#[cfg(feature = "codegen")]
fn run_hr_cli(args: &[&str], stdin_data: Option<&[u8]>) -> (String, String) {
    let hr_bin = common::hr_binary();
    let mut cmd = Command::new(&hr_bin);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut child = cmd.spawn().expect("spawn hr-lang CLI");
    if let Some(bytes) = stdin_data {
        let mut stdin = child.stdin.take().expect("take child stdin");
        stdin.write_all(bytes).expect("write child stdin");
    }
    let out = child.wait_with_output().expect("wait hr-lang CLI");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "hr-lang {args:?} failed (status {:?}):\nstdout:\n{stdout}\nstderr:\n{stderr}",
        out.status
    );
    (stdout, stderr)
}

#[cfg(feature = "codegen")]
fn run_compiled_bin(bin: &std::path::Path, stdin_data: Option<&[u8]>) -> String {
    let mut cmd = Command::new(bin);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut child = cmd.spawn().expect("spawn compiled binary");
    if let Some(bytes) = stdin_data {
        let mut stdin = child.stdin.take().expect("take binary stdin");
        stdin.write_all(bytes).expect("write binary stdin");
    }
    let out = child.wait_with_output().expect("wait compiled binary");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "compiled binary '{}' failed (status {:?}):\nstdout:\n{stdout}\nstderr:\n{stderr}",
        bin.display(),
        out.status
    );
    stdout
}

/// Runs `src` across Interpreter (`run`), LLVM MCJIT (`jit`), LLVM AOT (`--backend llvm`),
#[cfg(feature = "codegen")]
const REQUIRE_GCCJIT_ENV: &str = "HR_REQUIRE_GCCJIT";

#[cfg(feature = "codegen")]
fn gccjit_available_or_skip(test_name: &str) -> bool {
    if let Err(err) = hr_lang::gcc::ffi::LibGccJit::get() {
        assert!(
            std::env::var_os(REQUIRE_GCCJIT_ENV).is_none(),
            "{test_name}: {REQUIRE_GCCJIT_ENV} is set but libgccjit failed to load: {err:?}"
        );
        eprintln!("note: skipping {test_name} GCC check (libgccjit unavailable)");
        return false;
    }
    true
}

/// and GCC AOT (`--backend gcc`), asserting identical line-by-line stdout across all 4 tiers.
#[cfg(feature = "codegen")]
fn assert_four_tier_stdout(tag: &str, src: &str, expected_lines: &[&str]) {
    let dir = unique_temp_dir(tag);
    let hr_path = dir.join("prog.hr");
    let llvm_bin = dir.join("prog_llvm");
    let gcc_bin = dir.join("prog_gcc");
    std::fs::write(&hr_path, src).expect("write test .hr file");

    let hr_str = hr_path.to_str().expect("utf8 path");
    let llvm_str = llvm_bin.to_str().expect("utf8 path");
    let gcc_str = gcc_bin.to_str().expect("utf8 path");

    let (interp_out, _) = run_hr_cli(&["run", hr_str], None);
    let (jit_out, _) = run_hr_cli(&["jit", hr_str], None);
    run_hr_cli(
        &["build", "--backend", "llvm", "-o", llvm_str, hr_str],
        None,
    );
    let llvm_out = run_compiled_bin(&llvm_bin, None);
    let gcc_out = if gccjit_available_or_skip(tag) {
        run_hr_cli(&["build", "--backend", "gcc", "-o", gcc_str, hr_str], None);
        Some(run_compiled_bin(&gcc_bin, None))
    } else {
        None
    };

    std::fs::remove_dir_all(&dir).expect("cleanup temp dir");

    let expected = expected_lines.join("\n");
    for (tier, actual) in [
        ("interpreter", interp_out.trim()),
        ("llvm-jit", jit_out.trim()),
        ("llvm-aot", llvm_out.trim()),
    ] {
        assert_eq!(
            actual, expected,
            "[{tag}] tier '{tier}' stdout mismatch!\nexpected:\n{expected}\nactual:\n{actual}"
        );
    }
    if let Some(ref g) = gcc_out {
        assert_eq!(
            g.trim(),
            expected,
            "[{tag}] tier 'gcc-aot' stdout mismatch!\nexpected:\n{expected}\nactual:\n{}",
            g.trim()
        );
    }
}

#[test]
fn test_c3_ghosting_analysis_loops_elseif_side_quest_closures_and_args() {
    let eq = LIT_EQUAL;
    let src = format!(
        "drip Token {{uwu}} d-_-b id >_< {{owo}}\n\
         cook sink_tok |Token t| ~> d-_-b {{uwu}} cooked t's id >_< {{owo}}\n\
         cook sink_str |$_$ s| ~> d-_-b {{uwu}} cooked 1 >_< {{owo}}\n\
         cook sink_arr |[d-_-b] a| ~> d-_-b {{uwu}} cooked 1 >_< {{owo}}\n\
         cook probe |d-_-b n, vibes c1, vibes c2| ~> d-_-b {{uwu}}\n\
           fr Token w_tok ~> Token {{| id: 1 |}} >_<\n\
           jk d-_-b i ~> 0 >_<\n\
           doomscroll i <3 n {{uwu}}\n\
             sink_tok w_tok // >_<\n\
             dip >_<\n\
           {{owo}}\n\
           fr Token f_tok ~> Token {{| id: 2 |}} >_<\n\
           grind k <-- 0..n {{uwu}}\n\
             vibe k {eq} 0 {{uwu}} sink_tok f_tok // >_< dip >_< {{owo}}\n\
           {{owo}}\n\
           jk $_$ l_str ~> {{{{static}}}} >_<\n\
           yolo {{uwu}}\n\
             vibe c1 {{uwu}} l_str ~> {{{{dyn}}}} o_o {{{{!}}}} >_< dip >_< {{owo}}\n\
             dip >_<\n\
           {{owo}}\n\
           fr $_$ eif_str ~> {{{{a}}}} o_o {{{{b}}}} >_<\n\
           vibe c1 {{uwu}}\n\
             ngl 1 >_<\n\
           {{owo}} hold (sink_str eif_str //) {eq} 1 {{uwu}}\n\
             ngl 2 >_<\n\
           {{owo}}\n\
           fr [d-_-b] arr_arg ~> [1, 2, 3] >_<\n\
           vibe c2 {{uwu}} sink_arr arr_arg // >_< {{owo}}\n\
           fr Token sq_tok ~> Token {{| id: 3 |}} >_<\n\
           fr h ~> side_quest {{uwu}} cooked sink_tok sq_tok // >_< {{owo}} >_<\n\
           fr Token cl_tok ~> Token {{| id: 4 |}} >_<\n\
           fr f ~> \\~/ |d-_-b _z| => sink_tok cl_tok // /~\\ >_<\n\
           fr d-_-b sq_res ~> loot h // >_<\n\
           f 0 // >_<\n\
           cooked sq_res >_<\n\
         {{owo}}\n"
    );
    let program = parse(tokenize(&src).expect("tokenize")).expect("parse");
    let mut enums = rustc_hash::FxHashMap::default();
    let mut probe_fn = None;
    for item in &program.items {
        match item {
            hr_lang::ast::Item::Enum(e) => {
                enums.insert(e.name.clone(), e.clone());
            }
            hr_lang::ast::Item::Function(f) if f.name == "probe" => {
                probe_fn = Some(f);
            }
            _ => {}
        }
    }
    let cond_vars =
        analyze_function_ghosting_with_enums(probe_fn.expect("probe fn present"), &enums);
    for expected in [
        "w_tok", "f_tok", "l_str", "eif_str", "arr_arg", "sq_tok", "cl_tok",
    ] {
        assert!(
            cond_vars.contains(expected),
            "ghosting analysis must flag '{expected}' in cond_vars, got: {cond_vars:?}"
        );
    }
}

#[test]
#[cfg(feature = "codegen")]
fn test_c3_four_tier_crashout_loop_move_break_zero_iter_and_str_loop() {
    let eq = LIT_EQUAL;
    let src = format!(
        "drip Guard {{uwu}} d-_-b id >_< {{owo}}\n\
         lock_in Guard's Crashout {{uwu}}\n\
           cook on_crashout |&me| {{uwu}}\n\
             ngl {{{{drop:}}}} o_o (my id ~~~> $_$) >_<\n\
           {{owo}}\n\
         {{owo}}\n\
         cook take_guard |Guard g| ~> d-_-b {{uwu}}\n\
           ngl {{{{take:}}}} o_o (g's id ~~~> $_$) >_<\n\
           cooked g's id >_<\n\
         {{owo}}\n\
         cook while_case |d-_-b limit| ~> d-_-b {{uwu}}\n\
           fr Guard g ~> Guard {{| id: 10 +_+ limit |}} >_<\n\
           jk d-_-b i ~> 0 >_<\n\
           doomscroll i <3 limit {{uwu}}\n\
             take_guard g // >_<\n\
             dip >_<\n\
           {{owo}}\n\
           ngl {{{{after_while:}}}} o_o (limit ~~~> $_$) >_<\n\
           cooked 0 >_<\n\
         {{owo}}\n\
         cook for_zero_case |d-_-b hi| ~> d-_-b {{uwu}}\n\
           fr Guard g ~> Guard {{| id: 20 +_+ hi |}} >_<\n\
           grind i <-- 0..hi {{uwu}}\n\
             take_guard g // >_<\n\
             dip >_<\n\
           {{owo}}\n\
           ngl {{{{after_for:}}}} o_o (hi ~~~> $_$) >_<\n\
           cooked 0 >_<\n\
         {{owo}}\n\
         cook loop_str_move |vibes take_it| ~> $_$ {{uwu}}\n\
           jk $_$ s ~> {{{{owned_}}}} o_o {{{{payload}}}} >_<\n\
           yolo {{uwu}}\n\
             vibe take_it {{uwu}}\n\
               fr $_$ moved ~> s >_<\n\
               cooked moved >_<\n\
             {{owo}}\n\
             s ~> {{{{static_fallback}}}} >_<\n\
             dip >_<\n\
           {{owo}}\n\
           cooked s >_<\n\
         {{owo}}\n\
         cook main || ~> d-_-b {{uwu}}\n\
           while_case 0 // >_<\n\
           while_case 1 // >_<\n\
           for_zero_case 0 // >_<\n\
           for_zero_case 2 // >_<\n\
           jk d-_-b r ~> 0 >_<\n\
           doomscroll r <3 20 {{uwu}}\n\
             fr $_$ a ~> loop_str_move love // >_<\n\
             fr $_$ b ~> loop_str_move nah // >_<\n\
             vibe r {eq} 19 {{uwu}}\n\
               ngl a o_o {{{{|}}}} o_o b >_<\n\
             {{owo}}\n\
             r ~> r +_+ 1 >_<\n\
           {{owo}}\n\
           cooked 0 >_<\n\
         {{owo}}\n\
         main // >_<\n"
    );
    assert_four_tier_stdout(
        "c3_loop_crashout",
        &src,
        &[
            "after_while:0",
            "drop:10",
            "take:11",
            "drop:11",
            "after_while:1",
            "after_for:0",
            "drop:20",
            "take:22",
            "drop:22",
            "after_for:2",
            "owned_payload|static_fallback",
        ],
    );
}

#[test]
#[cfg(feature = "codegen")]
fn test_c4_four_tier_conditional_rodata_vs_heap_string_return_and_moves() {
    let eq = LIT_EQUAL;
    let src = format!(
        "drip Holder {{uwu}} $_$ label >_< {{owo}}\n\
         cook pick |vibes cond| ~> $_$ {{uwu}}\n\
           jk $_$ s ~> {{{{static_rodata}}}} >_<\n\
           vibe cond {{uwu}}\n\
             cooked s >_<\n\
           {{owo}}\n\
           s ~> {{{{heap}}}} o_o {{{{_str}}}} >_<\n\
           cooked s >_<\n\
         {{owo}}\n\
         cook branch_reassign |vibes make_heap| ~> $_$ {{uwu}}\n\
           jk $_$ s ~> {{{{const_lit}}}} >_<\n\
           vibe make_heap {{uwu}}\n\
             s ~> {{{{dyn}}}} o_o {{{{_val}}}} >_<\n\
           {{owo}}\n\
           fr $_$ local_copy ~> s >_<\n\
           cooked local_copy >_<\n\
         {{owo}}\n\
         cook wrap_opt |vibes cond| ~> Option[$_$] {{uwu}}\n\
           jk $_$ s ~> {{{{opt_rodata}}}} >_<\n\
           vibe cond {{uwu}}\n\
             s ~> {{{{opt_}}}} o_o {{{{heap}}}} >_<\n\
           {{owo}}\n\
           cooked bet(s) >_<\n\
         {{owo}}\n\
         cook wrap_holder |vibes cond| ~> $_$ {{uwu}}\n\
           jk $_$ s ~> {{{{fld_rodata}}}} >_<\n\
           vibe cond {{uwu}}\n\
             s ~> {{{{fld_}}}} o_o {{{{heap}}}} >_<\n\
           {{owo}}\n\
           fr Holder h ~> Holder {{| label: s |}} >_<\n\
           cooked h's label >_<\n\
         {{owo}}\n\
         cook main || ~> d-_-b {{uwu}}\n\
           jk d-_-b i ~> 0 >_<\n\
           doomscroll i <3 32 {{uwu}}\n\
             fr $_$ r1 ~> pick love // >_<\n\
             fr $_$ r2 ~> pick nah // >_<\n\
             fr $_$ r3 ~> branch_reassign nah // >_<\n\
             fr $_$ r4 ~> branch_reassign love // >_<\n\
             fr $_$ r5 ~> wrap_holder nah // >_<\n\
             fr $_$ r6 ~> wrap_holder love // >_<\n\
             vibe i {eq} 31 {{uwu}}\n\
               ngl r1 >_<\n\
               ngl r2 >_<\n\
               ngl r3 >_<\n\
               ngl r4 >_<\n\
               ngl r5 >_<\n\
               ngl r6 >_<\n\
             {{owo}}\n\
             i ~> i +_+ 1 >_<\n\
           {{owo}}\n\
           vibe_check (wrap_opt nah //) {{uwu}}\n\
             |> bet(v) => ngl v >_< xD\n\
             |> nope => ngl {{{{none}}}} >_< xD\n\
           {{owo}}\n\
           vibe_check (wrap_opt love //) {{uwu}}\n\
             |> bet(v) => ngl v >_< xD\n\
             |> nope => ngl {{{{none}}}} >_< xD\n\
           {{owo}}\n\
           cooked 0 >_<\n\
         {{owo}}\n\
         main // >_<\n"
    );
    assert_four_tier_stdout(
        "c4_rodata_vs_heap",
        &src,
        &[
            "static_rodata",
            "heap_str",
            "const_lit",
            "dyn_val",
            "fld_rodata",
            "fld_heap",
            "opt_rodata",
            "opt_heap",
        ],
    );
}

#[test]
#[cfg(feature = "codegen")]
fn test_c5_m4_four_tier_40_field_320_byte_struct_option_result_and_gcc_zero_init() {
    let mut fields_decl = String::new();
    let mut fields_init = Vec::new();
    let mut sum_terms = Vec::new();
    let mut expected_sum = 0i64;
    for idx in 0..40i64 {
        let val = (idx + 1) * 100 + idx;
        expected_sum += val;
        fields_decl.push_str(&format!("  d-_-b f{idx:02} >_<\n"));
        fields_init.push(format!("f{idx:02}: base +_+ {val}"));
        sum_terms.push(format!("s's f{idx:02}"));
    }
    let init_joined = fields_init.join(", ");
    let sum_expr = sum_terms.join(" +_+ ");
    let src = format!(
        "drip Wide40 {{uwu}}\n{fields_decl}{{owo}}\n\
         aka WideAlias1 ~> Wide40 >_<\n\
         aka WideAlias2 ~> WideAlias1 >_<\n\
         cook make_opt |d-_-b base, vibes present| ~> Option[WideAlias2] {{uwu}}\n\
           vibe present {{uwu}}\n\
             cooked bet(Wide40 {{| {init_joined} |}}) >_<\n\
           {{owo}}\n\
           cooked nope >_<\n\
         {{owo}}\n\
         cook make_res |d-_-b base| ~> Result[Wide40, $_$] {{uwu}}\n\
           cooked nice(Wide40 {{| {init_joined} |}}) >_<\n\
         {{owo}}\n\
         cook sum_wide |Wide40 s| ~> d-_-b {{uwu}}\n\
           cooked {sum_expr} >_<\n\
         {{owo}}\n\
         cook main || ~> d-_-b {{uwu}}\n\
           jk d-_-b i ~> 0 >_<\n\
           jk d-_-b last_opt ~> 0 >_<\n\
           jk d-_-b last_res ~> 0 >_<\n\
           doomscroll i <3 16 {{uwu}}\n\
             vibe_check (make_opt i / love //) {{uwu}}\n\
               |> bet(w) => last_opt ~> sum_wide w // >_< xD\n\
               |> nope => last_opt ~> 0 -_- 1 >_< xD\n\
             {{owo}}\n\
             vibe_check (make_res (i *_* 2) //) {{uwu}}\n\
               |> nice(w) => last_res ~> sum_wide w // >_< xD\n\
               |> dang(_) => last_res ~> 0 -_- 2 >_< xD\n\
             {{owo}}\n\
             i ~> i +_+ 1 >_<\n\
           {{owo}}\n\
           ngl last_opt >_<\n\
           ngl last_res >_<\n\
           cooked 0 >_<\n\
         {{owo}}\n\
         main // >_<\n"
    );
    let exp_opt = (expected_sum + 40 * 15).to_string();
    let exp_res = (expected_sum + 40 * 30).to_string();
    assert_four_tier_stdout("c5_wide40_struct", &src, &[&exp_opt, &exp_res]);

    // Verify GCC default struct return zero-initializes all 40 fields + guards cyclic aliases.
    let zero_and_cycle_src = format!(
        "drip Wide40 {{uwu}}\n{fields_decl}{{owo}}\n\
         aka CycA ~> CycB >_<\n\
         aka CycB ~> CycA >_<\n\
         cook fallthrough_wide |CycA _unused| ~> Wide40 {{uwu}}\n\
           fr d-_-b _x ~> 1 >_<\n\
         {{owo}}\n\
         cook main || ~> d-_-b {{uwu}}\n\
           fr Wide40 z ~> fallthrough_wide 0 // >_<\n\
           ngl ({}) >_<\n\
           cooked 0 >_<\n\
         {{owo}}\n\
         main // >_<\n",
        sum_terms.join(" +_+ ").replace("s's ", "z's ")
    );
    let zero_prog = parse(tokenize(&zero_and_cycle_src).expect("lex")).expect("parse");
    if gccjit_available_or_skip("c5_gcc_zero_struct") {
        let dir = unique_temp_dir("c5_gcc_zero_struct");
        let bin = dir.join("zero_gcc");
        hr_lang::gcc::compile(
            &zero_prog,
            bin.to_str().expect("utf8"),
            hr_lang::gcc::GccOptLevel::O2,
        )
        .expect("GCC must compile fallthrough Wide40 + cyclic alias without stack overflow");
        let out = run_compiled_bin(&bin, None);
        std::fs::remove_dir_all(&dir).expect("cleanup temp dir");
        assert_eq!(
            out.trim(),
            "0",
            "GCC default Wide40 return must be 100% zero-initialized"
        );
    }
}

#[test]
#[cfg(feature = "codegen")]
fn test_c6_array_map_reentrant_callback_null_guard_str_map_and_process_command() {
    static REENTRANT_ARR_HANDLE: AtomicU64 = AtomicU64::new(0);
    extern "C" fn map_reading_source(x: i64) -> i64 {
        let h = REENTRANT_ARR_HANDLE.load(Ordering::Acquire) as i64;
        let len = hr_runtime::hr_array_len(h);
        let first = hr_runtime::hr_array_get_int(h, 0);
        let has_x = hr_runtime::hr_array_contains_int(h, x);
        x * len + first + has_x
    }
    extern "C" fn filter_reading_source(x: i64) -> i64 {
        let h = REENTRANT_ARR_HANDLE.load(Ordering::Acquire) as i64;
        i64::from(x >= hr_runtime::hr_array_len(h))
    }

    let arr = hr_runtime::hr_array_new_int();
    for v in [2i64, 4, 6] {
        hr_runtime::hr_array_push_int(arr, v);
    }
    REENTRANT_ARR_HANDLE.store(arr as u64, Ordering::Release);

    unsafe {
        // Null closure guard must return empty array handle without segfaulting.
        let empty_mapped = hr_runtime::hr_array_map(arr, 0);
        assert_eq!(hr_runtime::hr_array_len(empty_mapped), 0);
        hr_runtime::hr_array_free(empty_mapped);

        let empty_filtered = hr_runtime::hr_array_filter(arr, 0);
        assert_eq!(hr_runtime::hr_array_len(empty_filtered), 0);
        hr_runtime::hr_array_free(empty_filtered);

        // Re-entrant callback inspecting `arr` must never deadlock!
        let mapped = hr_runtime::hr_array_map(arr, map_reading_source as *const () as usize as i64);
        assert_eq!(hr_runtime::hr_array_len(mapped), 3);
        assert_eq!(hr_runtime::hr_array_get_int(mapped, 0), 2 * 3 + 2 + 1);
        assert_eq!(hr_runtime::hr_array_get_int(mapped, 1), 4 * 3 + 2 + 1);
        assert_eq!(hr_runtime::hr_array_get_int(mapped, 2), 6 * 3 + 2 + 1);
        hr_runtime::hr_array_free(mapped);

        let filtered =
            hr_runtime::hr_array_filter(arr, filter_reading_source as *const () as usize as i64);
        assert_eq!(hr_runtime::hr_array_len(filtered), 2);
        assert_eq!(hr_runtime::hr_array_get_int(filtered, 0), 4);
        assert_eq!(hr_runtime::hr_array_get_int(filtered, 1), 6);
        hr_runtime::hr_array_free(filtered);
    }
    hr_runtime::hr_array_free(arr);

    // Verify string array map + process::command direct execution (zero `sh -c` injection) on all 4 tiers.
    let src = "\
        cook main || ~> d-_-b {uwu}\n\
          fr [$_$] words ~> [{{alpha}}, {{beta}}] >_<\n\
          fr [$_$] lit_mapped ~> words' map \\~/ |$_$ _w| => {{const_tag}} /~\\ // >_<\n\
          fr [$_$] cat_mapped ~> words' map \\~/ |$_$ w| => w o_o {{!}} /~\\ // >_<\n\
          fr [$_$] id_mapped ~> words' map \\~/ |$_$ w| => w /~\\ // >_<\n\
          ngl lit_mapped's join {{,}} // >_<\n\
          ngl cat_mapped's join {{,}} // >_<\n\
          ngl id_mapped's join {{,}} // >_<\n\
          fr $_$ safe_out ~> process' command {{/bin/echo}} / {{safe; echo INJECTED}} // >_<\n\
          ngl safe_out's trim // >_<\n\
          cooked 0 >_<\n\
        {owo}\n\
        main // >_<\n";
    assert_four_tier_stdout(
        "c6_str_map_and_proc",
        src,
        &[
            "const_tag,const_tag",
            "alpha!,beta!",
            "alpha,beta",
            "safe; echo INJECTED",
        ],
    );
}

#[test]
#[cfg(feature = "codegen")]
fn test_h4_four_tier_dynamic_shifts_readin_branch_and_gcc_enum_crashout() {
    let shift_src = "\
        mood Payload {uwu}\n\
          Empty,\n\
          Text($_$),\n\
          Pair(d-_-b, d-_-b)\n\
        {owo}\n\
        drip ByValDrop {uwu} d-_-b code >_< {owo}\n\
        lock_in ByValDrop's Crashout {uwu}\n\
          cook on_crashout |me| {uwu}\n\
            ngl {{bvdrop:}} o_o (my code ~~~> $_$) >_<\n\
          {owo}\n\
        {owo}\n\
        cook shl_dyn |d-_-b x, d-_-b n| ~> d-_-b {uwu} cooked x <<> n >_< {owo}\n\
        cook shr_dyn |d-_-b x, d-_-b n| ~> d-_-b {uwu} cooked x <>> n >_< {owo}\n\
        cook use_enum |d-_-b k| ~> d-_-b {uwu}\n\
          jk Payload p ~> Payload's Empty >_<\n\
          vibe k </3 0 {uwu}\n\
            p ~> Payload's Text {{hello_enum}} // >_<\n\
          {owo} mid {uwu}\n\
            p ~> Payload's Pair 7 / 9 // >_<\n\
          {owo}\n\
          vibe_check p {uwu}\n\
            |> Payload's Text(s) => ngl s >_< xD\n\
            |> Payload's Pair(a, b) => ngl a +_+ b >_< xD\n\
            |> Payload's Empty => ngl 0 >_< xD\n\
          {owo}\n\
          cooked 0 >_<\n\
        {owo}\n\
        cook main || ~> d-_-b {uwu}\n\
          ngl shl_dyn 5 / 3 // >_<\n\
          ngl shl_dyn (0 -_- 3) / 2 // >_<\n\
          ngl shl_dyn (0 -_- 1) / 1 // >_<\n\
          ngl shr_dyn (0 -_- 16) / 2 // >_<\n\
          use_enum 1 // >_<\n\
          use_enum 0 // >_<\n\
          {uwu}\n\
            fr ByValDrop d ~> ByValDrop {| code: 77 |} >_<\n\
          {owo}\n\
          cooked 0 >_<\n\
        {owo}\n\
        main // >_<\n";
    assert_four_tier_stdout(
        "h4_shifts_and_enum",
        shift_src,
        &["40", "-12", "-2", "-4", "hello_enum", "16", "bvdrop:77"],
    );

    // Runtime dynamic oversized/negative shift counts (`n = 65`, `n = -1`) with positive and
    // negative `x`: verify exact `& 63` wrap parity across LLVM JIT, LLVM AOT, and GCC AOT!
    let oversized_shift_src = "\
        cook shl_dyn |d-_-b x, d-_-b n| ~> d-_-b {uwu} cooked x <<> n >_< {owo}\n\
        cook shr_dyn |d-_-b x, d-_-b n| ~> d-_-b {uwu} cooked x <>> n >_< {owo}\n\
        cook main || ~> d-_-b {uwu}\n\
          ngl shl_dyn 5 / 65 // >_<\n\
          ngl shl_dyn (0 -_- 3) / 65 // >_<\n\
          ngl shl_dyn 1 / (0 -_- 1) // >_<\n\
          ngl shr_dyn (0 -_- 16) / 65 // >_<\n\
          cooked 0 >_<\n\
        {owo}\n\
        main // >_<\n";
    let shift_dir = unique_temp_dir("h4_oversized_shift");
    let shift_hr = shift_dir.join("shift.hr");
    let shift_llvm = shift_dir.join("shift_llvm");
    let shift_gcc = shift_dir.join("shift_gcc");
    std::fs::write(&shift_hr, oversized_shift_src).expect("write shift.hr");
    let shift_hr_s = shift_hr.to_str().expect("utf8");
    let (jit_sh, _) = run_hr_cli(&["jit", shift_hr_s], None);
    run_hr_cli(
        &[
            "build",
            "--backend",
            "llvm",
            "-o",
            shift_llvm.to_str().expect("utf8"),
            shift_hr_s,
        ],
        None,
    );
    let llvm_sh = run_compiled_bin(&shift_llvm, None);
    let has_gccjit = gccjit_available_or_skip("test_h4_oversized_shift_and_readin");
    let gcc_sh = if has_gccjit {
        run_hr_cli(
            &[
                "build",
                "--backend",
                "gcc",
                "-o",
                shift_gcc.to_str().expect("utf8"),
                shift_hr_s,
            ],
            None,
        );
        Some(run_compiled_bin(&shift_gcc, None))
    } else {
        None
    };
    std::fs::remove_dir_all(&shift_dir).expect("cleanup shift temp dir");
    let exp_sh = format!("10\n-6\n{}\n-8", i64::MIN);
    assert_eq!(jit_sh.trim(), exp_sh, "llvm-jit oversized shift mismatch");
    assert_eq!(llvm_sh.trim(), exp_sh, "llvm-aot oversized shift mismatch");
    if let Some(ref gs) = gcc_sh {
        assert_eq!(gs.trim(), exp_sh, "gcc-aot oversized shift mismatch");
    }

    // Test `<<<` (`ReadIn`) inside a `vibe` branch updating an outer `jk $_$` variable (no shadowing,
    // no leak of previous heap value, and no `.rodata` free when branch is not taken!).
    let readin_src = "\
        cook read_cond |vibes do_read| ~> $_$ {uwu}\n\
          jk $_$ buf ~> {{initial_rodata}} >_<\n\
          vibe do_read {uwu}\n\
            buf ~> {{prev_}} o_o {{heap}} >_<\n\
            <<< buf >_<\n\
          {owo}\n\
          cooked buf >_<\n\
        {owo}\n\
        cook main || ~> d-_-b {uwu}\n\
          ngl read_cond nah // >_<\n\
          ngl read_cond love // >_<\n\
          cooked 0 >_<\n\
        {owo}\n\
        main // >_<\n";
    let dir = unique_temp_dir("h4_readin_branch");
    let hr_path = dir.join("readin.hr");
    let llvm_bin = dir.join("readin_llvm");
    let gcc_bin = dir.join("readin_gcc");
    std::fs::write(&hr_path, readin_src).expect("write readin.hr");

    let hr_s = hr_path.to_str().expect("utf8");
    let llvm_s = llvm_bin.to_str().expect("utf8");
    let gcc_s = gcc_bin.to_str().expect("utf8");

    run_hr_cli(&["build", "--backend", "llvm", "-o", llvm_s, hr_s], None);
    let llvm_out = run_compiled_bin(&llvm_bin, Some(b"from_stdin_line\n"));
    let gcc_out = if has_gccjit {
        run_hr_cli(&["build", "--backend", "gcc", "-o", gcc_s, hr_s], None);
        Some(run_compiled_bin(&gcc_bin, Some(b"from_stdin_line\n")))
    } else {
        None
    };
    std::fs::remove_dir_all(&dir).expect("cleanup readin temp dir");

    let expected = "initial_rodata\nfrom_stdin_line";
    assert_eq!(llvm_out.trim(), expected, "llvm-aot ReadIn mismatch");
    if let Some(ref go) = gcc_out {
        assert_eq!(go.trim(), expected, "gcc-aot ReadIn mismatch");
    }
}

#[test]
fn test_h5_wasm_string_concat_equality_large_rodata_and_extern_imports() {
    let eq = LIT_EQUAL;
    let ne = LIT_NOT_EQUAL;
    let big_rodata = "M".repeat(34_000);
    let src = format!(
        "jailbreak {{{{rust}}}} {{uwu}}\n\
           cook ext_mul_add |d-_-b a, d-_-b b, d-_-b c| ~> d-_-b >_<\n\
         {{owo}}\n\
         drip Pair {{uwu}} d-_-b x >_< d-_-b y >_< {{owo}}\n\
         cook greet |$_$ who| ~> $_$ {{uwu}}\n\
           cooked {{{{hello }}}} o_o who >_<\n\
         {{owo}}\n\
         cook run_checks || ~> d-_-b {{uwu}}\n\
           ngl {{{{{big_rodata}}}}} >_<\n\
           fr $_$ hw ~> greet {{{{world}}}} // >_<\n\
           ngl hw >_<\n\
           jk d-_-b score ~> 0 >_<\n\
           vibe hw {eq} {{{{hello world}}}} {{uwu}} score ~> score +_+ 1 >_< {{owo}}\n\
           vibe hw {ne} {{{{hello mars}}}} {{uwu}} score ~> score +_+ 2 >_< {{owo}}\n\
           vibe !>(hw {eq} {{{{hello world!}}}}) {{uwu}} score ~> score +_+ 4 >_< {{owo}}\n\
           vibe (hw's len //) {eq} 11 {{uwu}} score ~> score +_+ 8 >_< {{owo}}\n\
           vibe_check hw {{uwu}}\n\
             |> {{{{nope}}}} => score ~> score -_- 100 >_< xD\n\
             |> {{{{hello world}}}} => score ~> score +_+ 16 >_< xD\n\
             |> _ => score ~> score -_- 50 >_< xD\n\
           {{owo}}\n\
           fr Pair p ~> Pair {{| x: 100, y: 23 |}} >_<\n\
           fr d-_-b host_val ~> ext_mul_add 6 / 7 / 8 // >_<\n\
           cooked score +_+ p's x +_+ p's y +_+ host_val >_<\n\
         {{owo}}\n"
    );
    let wasm = compile_source_to_wasm(&src).expect("wasm string ops + >32 KiB rodata + extern");
    let hex_bytes: String = wasm.iter().map(|b| format!("{b:02x}")).collect();
    let out = Command::new("node")
        .arg("-e")
        .arg(format!(
            "const bytes = Buffer.from('{hex_bytes}', 'hex');\
             const printed = []; let mem;\
             const inst = new WebAssembly.Instance(new WebAssembly.Module(bytes), {{ env: {{\
               ui_set_text(){{}}, ui_notify(){{}}, vfs_sync(){{}}, hr_print_i32(){{}},\
               hr_print_str(p, l) {{ printed.push(Buffer.from(mem.buffer, p, l).toString('utf8')); }},\
               ext_mul_add(a, b, c) {{ return a * b + c; }}\
             }} }});\
             mem = inst.exports.memory;\
             const res = inst.exports.run_checks();\
             const roSlice = Buffer.from(mem.buffer, 4096, 35000).toString('utf8');\
             const roIntact = roSlice.includes('M'.repeat(34000));\
             const arenaSafe = inst.exports.__hr_arena_ptr.value > 38096;\
             console.log([res, printed[0].length, printed[1], roIntact, arenaSafe].join('|'));"
        ))
        .output()
        .expect("node must execute generated Wasm module");
    assert!(
        out.status.success(),
        "node wasm execution failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // score = 1+2+4+8+16 = 31; p.x+p.y = 123; ext_mul_add(6,7,8) = 50; total = 204
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "204|34000|hello world|true|true"
    );
}

#[test]
#[cfg(feature = "codegen")]
fn test_h12_http_status_text_static_tcp_listen_no_fallback_raw_send_and_regex_cap() {
    // 1. `hr_http_status_text` returns identical static NUL-terminated pointers with zero allocation.
    let p200_a = hr_runtime::hr_http_status_text(200);
    let p200_b = hr_runtime::hr_http_status_text(200);
    let p404 = hr_runtime::hr_http_status_text(404);
    let p999 = hr_runtime::hr_http_status_text(999);
    assert_eq!(p200_a, p200_b, "status_text must return static pointer");
    unsafe {
        assert_eq!(CStr::from_ptr(p200_a).to_str().expect("utf8"), "OK");
        assert_eq!(CStr::from_ptr(p404).to_str().expect("utf8"), "Not Found");
        assert_eq!(CStr::from_ptr(p999).to_str().expect("utf8"), "Unknown");
    }

    // 4-tier `http's status_text` including returning and binding to a local (no `.rodata` free!).
    let http_src = "\
        cook code_label |d-_-b code| ~> $_$ {uwu}\n\
          fr $_$ txt ~> http's status_text code // >_<\n\
          cooked txt >_<\n\
        {owo}\n\
        cook main || ~> d-_-b {uwu}\n\
          ngl code_label 200 // >_<\n\
          ngl code_label 404 // >_<\n\
          ngl code_label 503 // >_<\n\
          cooked 0 >_<\n\
        {owo}\n\
        main // >_<\n";
    assert_four_tier_stdout(
        "h12_http_status",
        http_src,
        &["OK", "Not Found", "Service Unavailable"],
    );

    // 2. `hr_tcp_listen` rejects invalid ports and returns `-1` when a port is already bound.
    assert_eq!(hr_runtime::hr_tcp_listen(-1), -1);
    assert_eq!(hr_runtime::hr_tcp_listen(65_536), -1);
    assert_eq!(hr_runtime::hr_tcp_listen(i64::MAX), -1);

    let occupied = std::net::TcpListener::bind("0.0.0.0:0").expect("bind ephemeral listener");
    let busy_port = i64::from(occupied.local_addr().expect("local_addr").port());
    assert_eq!(
        hr_runtime::hr_tcp_listen(busy_port),
        -1,
        "hr_tcp_listen must return -1 on busy port without silent fallback"
    );
    drop(occupied);

    // 3. `hr_tcp_send` sends raw non-UTF-8 binary frames intact.
    let srv = std::net::TcpListener::bind("127.0.0.1:0").expect("bind raw test server");
    let srv_addr = srv.local_addr().expect("srv addr").to_string();
    let client_handle = hr_runtime::handles::connect_to(&srv_addr).expect("connect client");
    let (mut peer, _) = srv.accept().expect("accept client");
    let raw_frame: [u8; 6] = [0xFF, 0x00, 0xFE, 0x80, 0x42, 0xC0];
    let sent = unsafe {
        hr_runtime::hr_tcp_send(
            client_handle,
            raw_frame.as_ptr() as *const std::os::raw::c_char,
            raw_frame.len() as i64,
        )
    };
    assert_eq!(sent, raw_frame.len() as i64);
    hr_runtime::hr_tcp_close(client_handle);
    let mut recv_buf = Vec::new();
    peer.read_to_end(&mut recv_buf).expect("read raw bytes");
    assert_eq!(recv_buf, raw_frame);

    // 4. `REGEX_CACHE` handles >256 distinct dynamic patterns cleanly without failure.
    let sample = CString::new("item_299").expect("cstring");
    for idx in 0..300 {
        let pat = CString::new(format!("^item_{idx}$")).expect("pat cstring");
        let matched = unsafe { hr_runtime::hr_rx_vibes_with(pat.as_ptr(), sample.as_ptr()) };
        assert_eq!(matched, i64::from(idx == 299));
    }
}

#[test]
#[cfg(feature = "codegen")]
fn test_p1_four_tier_20_part_string_interpolation_join_parts_and_char_code_at() {
    let interp_src = "\
        drip Tag {uwu} d-_-b id >_< $_$ name >_< {owo}\n\
        cook build_banner |d-_-b n, $_$ user, vibes ok| ~> $_$ {uwu}\n\
          fr d-_-b a ~> n +_+ 1 >_<\n\
          fr d-_-b b ~> n +_+ 2 >_<\n\
          fr d-_-b c ~> n +_+ 3 >_<\n\
          fr d-_-b d ~> n +_+ 4 >_<\n\
          fr d-_-b e ~> n +_+ 5 >_<\n\
          fr d-_-b f ~> n +_+ 6 >_<\n\
          fr d-_-b g ~> n +_+ 7 >_<\n\
          fr $_$ dyn_s ~> {{[}} o_o user o_o {{]}} >_<\n\
          cooked {{{u={{user}}|d={{dyn_s}}|ok={{ok}}|a={{a}}|b={{b}}|c={{c}}|d={{d}}|e={{e}}|f={{f}}|g={{g}}!}}} >_<\n\
        {owo}\n\
        cook main || ~> d-_-b {uwu}\n\
          ngl build_banner 10 / {{ada}} / love // >_<\n\
          fr Tag t ~> Tag {| id: 9, name: {{core}} |} >_<\n\
          ngl t >_<\n\
          fr $_$ ascii ~> {{Az09}} >_<\n\
          ngl (ascii@0 ~~~> d-_-b) >_<\n\
          ngl (ascii@1 ~~~> d-_-b) >_<\n\
          ngl (ascii@3 ~~~> d-_-b) >_<\n\
          fr $_$ utf8 ~> {{é🦀X}} >_<\n\
          ngl (utf8@0 ~~~> d-_-b) >_<\n\
          ngl (utf8@1 ~~~> d-_-b) >_<\n\
          ngl (utf8@2 ~~~> d-_-b) >_<\n\
          cooked 0 >_<\n\
        {owo}\n\
        main // >_<\n";
    assert_four_tier_stdout(
        "p1_interp20_and_char_code",
        interp_src,
        &[
            "u=ada|d=[ada]|ok=love|a=11|b=12|c=13|d=14|e=15|f=16|g=17!",
            "Tag {| id: 9, name: core |}",
            "65",
            "122",
            "57",
            "233",
            "129408",
            "88",
        ],
    );

    // Direct FFI test of `hr_str_join_parts` with mixed static + heap parts and `owned_mask`,
    // plus `hr_str_char_code_at` negative/null edge cases.
    unsafe {
        let p0 = c"start:".as_ptr();
        let p1 = hr_runtime::hr_int_to_str(42);
        let p2 = c":".as_ptr();
        let p3 = hr_runtime::hr_bool_to_str(1);
        let p4 = std::ptr::null();
        let p5 = c":end".as_ptr();
        let parts = [p0, p1 as *const _, p2, p3 as *const _, p4, p5];
        let mask: u64 = (1u64 << 1) | (1u64 << 3);
        let joined = hr_runtime::hr_str_join_parts(parts.as_ptr(), mask, parts.len());
        assert_eq!(
            CStr::from_ptr(joined).to_str().expect("utf8"),
            "start:42:love:end"
        );
        hr_runtime::hr_str_free(joined);

        assert_eq!(hr_runtime::hr_str_char_code_at(std::ptr::null(), 0), 0);
        assert_eq!(hr_runtime::hr_str_char_code_at(c"abc".as_ptr(), -5), 0);
        assert_eq!(hr_runtime::hr_str_char_code_at(c"abc".as_ptr(), 0), 97);
        assert_eq!(hr_runtime::hr_str_char_code_at(c"abc".as_ptr(), 2), 99);
        assert_eq!(hr_runtime::hr_str_char_code_at(c"abc".as_ptr(), 3), 0);
        assert_eq!(hr_runtime::hr_str_char_code_at(c"é🦀X".as_ptr(), 0), 233);
        assert_eq!(
            hr_runtime::hr_str_char_code_at(c"é🦀X".as_ptr(), 1),
            129_408
        );
        assert_eq!(hr_runtime::hr_str_char_code_at(c"é🦀X".as_ptr(), 2), 88);
        assert_eq!(hr_runtime::hr_str_char_code_at(c"é🦀X".as_ptr(), 3), 0);

        // >64-part `hr_str_join_parts` verifying both in-mask freeing (`0..64`) and >64 copy.
        let mut owned_70: Vec<*mut std::os::raw::c_char> =
            (0..70).map(|i| hr_runtime::hr_int_to_str(i)).collect();
        let const_70: Vec<*const std::os::raw::c_char> =
            owned_70.iter().map(|&p| p.cast_const()).collect();
        let joined_70 = hr_runtime::hr_str_join_parts(const_70.as_ptr(), u64::MAX, const_70.len());
        let expected_70: String = (0..70).map(|i| i.to_string()).collect();
        assert_eq!(
            CStr::from_ptr(joined_70).to_str().expect("utf8"),
            expected_70
        );
        hr_runtime::hr_str_free(joined_70);
        for tail_ptr in owned_70.drain(64..) {
            hr_runtime::hr_str_free(tail_ptr);
        }
    }
}
