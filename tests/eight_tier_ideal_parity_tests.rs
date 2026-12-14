//! End-to-end 8-tier parity regression suite (`tests/eight_tier_ideal_parity_tests.rs`)
//! verifying identical execution across AST Interpreter (`run`), Adaptive JIT (`run --jit`),
//! CIT W^X Tier-1 MIR JIT (`jit --tier cit`), LLVM 21 MCJIT (`jit --tier llvm`),
//! LLVM 21 Native AOT (`build --backend llvm`), GCC Native AOT (`build --backend gcc`),
//! Unified MIR Wasm32 (`--emit-wasm`), and Unified MIR Wasm64 (`--emit-wasm64`) for:
//! 1. Possessive (`t's 0 ~> v`), indexed (`t @ 1 ~> v`), and `&jk`-reference tuple mutation.
//! 2. `sep` (`?`) try-propagation on `Option` (`bet`/`nope`) and `Result` (`nice`/`dang`)
//!    with live `Crashout` RAII destructors running along early-return paths.
//! 3. Standalone value-position ranges (`a..b` and `a..=b`).
//! 4. Multi-implementer `aura` trait parameters (`|Scorable s|`, `|&Scorable s|`) with
//!    `aura`-inherited `lowkey` default parameter expressions.
//! 5. Deep `rebound` cloning of `mood` enum variants carrying mutable array payloads.

use std::{path::Path, process::Command};

fn hr_bin() -> &'static str {
    env!("CARGO_BIN_EXE_hr-lang")
}

fn filter_banners(raw: &str) -> Vec<String> {
    raw.lines()
        .filter(|l| {
            !l.starts_with('🗿')
                && !l.starts_with('🔥')
                && !l.starts_with('⚙')
                && !l.starts_with('✅')
                && !l.starts_with('🔍')
                && !l.starts_with('🚀')
        })
        .map(ToString::to_string)
        .collect()
}

fn run_cli_checked(args: &[&str]) -> String {
    let out = Command::new(hr_bin())
        .args(args)
        .output()
        .expect("spawn hr-lang");
    assert!(
        out.status.success(),
        "hr-lang {:?} failed:\nstdout:\n{}\nstderr:\n{}",
        args,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn run_wasm_in_node(wasm_path: &Path) -> Vec<String> {
    let script = r#"
const fs = require('fs');
const bytes = fs.readFileSync(process.argv[1]);
const logs = [];
let mem = null;
const env = {
  ui_set_text() {},
  ui_notify() {},
  vfs_sync() {},
  hr_print_i32(v) { logs.push(String(v)); },
  hr_print_i64(v) { logs.push(v.toString()); },
  hr_print_u64(v) { logs.push(BigInt.asUintN(64, v).toString()); },
  hr_print_f64(v) { logs.push(String(v)); },
  hr_print_str(p, l) {
    logs.push(Buffer.from(mem.buffer, p >>> 0, l >>> 0).toString('utf8'));
  },
  hr_read_line() { return 0; },
};
const inst = new WebAssembly.Instance(new WebAssembly.Module(bytes), { env });
mem = inst.exports.memory;
if (typeof inst.exports.main === 'function') {
  inst.exports.main();
} else {
  inst.exports.__hr_main();
}
process.stdout.write(logs.join('\n'));
"#;
    let out = Command::new("node")
        .arg("-e")
        .arg(script)
        .arg(wasm_path)
        .output()
        .expect("spawn node");
    assert!(
        out.status.success(),
        "node wasm run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let txt = String::from_utf8_lossy(&out.stdout);
    if txt.is_empty() {
        Vec::new()
    } else {
        txt.lines().map(ToString::to_string).collect()
    }
}

fn assert_all_tiers_equal(name: &str, src: &str, include_wasm32: bool, expected: &[&str]) {
    let dir = tempfile::tempdir().expect("tempdir");
    let hr_path = dir.path().join(format!("{name}.hr"));
    std::fs::write(&hr_path, src).expect("write .hr");
    let hr_s = hr_path.to_str().expect("utf8 path");

    run_cli_checked(&["check", hr_s]);

    let expected_vec: Vec<String> = expected.iter().map(|s| (*s).to_string()).collect();

    let interp = filter_banners(&run_cli_checked(&["run", hr_s]));
    assert_eq!(interp, expected_vec, "[{name}] interp mismatch");

    #[cfg(any(feature = "cit-jit", feature = "codegen"))]
    {
        let adaptive = filter_banners(&run_cli_checked(&["run", "--jit", hr_s]));
        assert_eq!(adaptive, expected_vec, "[{name}] run --jit mismatch");
    }

    #[cfg(feature = "cit-jit")]
    {
        let cit = filter_banners(&run_cli_checked(&["jit", "--tier", "cit", hr_s]));
        assert_eq!(cit, expected_vec, "[{name}] cit-jit mismatch");
    }

    #[cfg(feature = "codegen")]
    {
        let llvm_jit = filter_banners(&run_cli_checked(&["jit", "--tier", "llvm", hr_s]));
        assert_eq!(llvm_jit, expected_vec, "[{name}] llvm-jit mismatch");

        let llvm_bin = dir.path().join(format!("{name}_llvm"));
        let llvm_bin_s = llvm_bin.to_str().expect("utf8 path");
        run_cli_checked(&["build", "--backend", "llvm", hr_s, "-o", llvm_bin_s]);
        let aot_out = Command::new(&llvm_bin).output().expect("run llvm aot");
        assert!(
            aot_out.status.success(),
            "[{name}] llvm aot exited non-zero"
        );
        let aot_lines: Vec<String> = String::from_utf8_lossy(&aot_out.stdout)
            .lines()
            .map(ToString::to_string)
            .collect();
        assert_eq!(aot_lines, expected_vec, "[{name}] llvm-aot mismatch");
    }

    if std::env::var_os("HR_GCCJIT_PATH").is_some()
        || std::env::var("HR_REQUIRE_GCCJIT").as_deref() == Ok("1")
    {
        let gcc_bin = dir.path().join(format!("{name}_gcc"));
        let gcc_bin_s = gcc_bin.to_str().expect("utf8 path");
        run_cli_checked(&["build", "--backend", "gcc", hr_s, "-o", gcc_bin_s]);
        let gcc_out = Command::new(&gcc_bin).output().expect("run gcc aot");
        assert!(gcc_out.status.success(), "[{name}] gcc aot exited non-zero");
        let gcc_lines: Vec<String> = String::from_utf8_lossy(&gcc_out.stdout)
            .lines()
            .map(ToString::to_string)
            .collect();
        assert_eq!(gcc_lines, expected_vec, "[{name}] gcc-aot mismatch");
    }

    if include_wasm32 {
        let w32_base = dir.path().join(format!("{name}_w32"));
        run_cli_checked(&[
            "build",
            "--emit-wasm",
            hr_s,
            "-o",
            w32_base.to_str().expect("utf8"),
        ]);
        let w32_path = if w32_base.is_file() {
            w32_base
        } else {
            dir.path().join(format!("{name}_w32.wasm"))
        };
        assert_eq!(
            run_wasm_in_node(&w32_path),
            expected_vec,
            "[{name}] wasm32 mismatch"
        );
    }

    let w64_base = dir.path().join(format!("{name}_w64"));
    run_cli_checked(&[
        "build",
        "--emit-wasm64",
        hr_s,
        "-o",
        w64_base.to_str().expect("utf8"),
    ]);
    let w64_path = if w64_base.is_file() {
        w64_base
    } else {
        dir.path().join(format!("{name}_w64.wasm"))
    };
    assert_eq!(
        run_wasm_in_node(&w64_path),
        expected_vec,
        "[{name}] wasm64 mismatch"
    );
}

#[test]
fn test_eight_tier_tuple_mutation_possessive_indexed_and_refmut() {
    let src = r#"
cook bump_tuple_ref |&jk (d-_-b, d-_-b) r| {uwu}
    r's 0 ~> r's 0 +_+ 10 >_<
{owo}

cook main || ~> d-_-b {uwu}
    jk (d-_-b, d-_-b) t ~> (10, 20) >_<
    t's 0 ~> 77 >_<
    t @ 1 ~> 88 >_<
    bump_tuple_ref &jk t // >_<
    ngl t's 0 >_<
    ngl t's 1 >_<
    cooked 0 >_<
{owo}
"#;
    assert_all_tiers_equal("tuple_mut", src, true, &["87", "88"]);
}

#[test]
fn test_eight_tier_sep_try_propagation_with_crashout_guards() {
    let src = r#"
drip Guard {uwu}
    d-_-b id >_<
{owo}

lock_in Guard's Crashout {uwu}
    cook on_crashout |&jk me| {uwu}
        ngl my id >_<
    {owo}
{owo}

cook half_even |d-_-b n| ~> d-_-b {uwu}
    vibe n %_% 2 =_= 0 {uwu}
        cooked bet(n /_/ 2) >_<
    {owo}
    cooked nope >_<
{owo}

cook chain_opt |d-_-b n| ~> d-_-b {uwu}
    fr Guard g ~> Guard {| id: 901 |} >_<
    fr d-_-b a ~> (half_even n //) sep >_<
    fr d-_-b b ~> (half_even a //) sep >_<
    cooked bet(b +_+ 100) >_<
{owo}

cook div_res |d-_-b a, d-_-b b| ~> d-_-b {uwu}
    vibe b =_= 0 {uwu}
        cooked dang(404) >_<
    {owo}
    cooked nice(a /_/ b) >_<
{owo}

cook chain_res |d-_-b x, d-_-b y| ~> d-_-b {uwu}
    fr Guard g ~> Guard {| id: 902 |} >_<
    fr d-_-b q ~> (div_res x / y //) sep >_<
    cooked nice(q +_+ 10) >_<
{owo}

cook main || ~> d-_-b {uwu}
    vibe_check chain_opt 20 // {uwu}
        |> bet(v) => ngl v >_< xD
        |> nope => ngl 999 >_< xD
    {owo}
    vibe_check chain_opt 10 // {uwu}
        |> bet(v) => ngl v >_< xD
        |> nope => ngl 999 >_< xD
    {owo}
    vibe_check chain_res 50 / 5 // {uwu}
        |> nice(v) => ngl v >_< xD
        |> dang(e) => ngl e >_< xD
    {owo}
    vibe_check chain_res 50 / 0 // {uwu}
        |> nice(v) => ngl v >_< xD
        |> dang(e) => ngl e >_< xD
    {owo}
    cooked 0 >_<
{owo}
"#;
    assert_all_tiers_equal(
        "sep_crashout",
        src,
        false,
        &["901", "105", "901", "999", "902", "20", "902", "404"],
    );
}

#[test]
fn test_eight_tier_value_position_exclusive_and_inclusive_ranges() {
    let src = r#"
cook main || ~> d-_-b {uwu}
    fr [d-_-b] r1 ~> 1..5 >_<
    fr [d-_-b] r2 ~> 1..=5 >_<
    ngl #r1 >_<
    ngl #r2 >_<
    ngl (r1 @ 3) >_<
    ngl (r2 @ 4) >_<
    cooked 0 >_<
{owo}
"#;
    assert_all_tiers_equal("range_val", src, true, &["4", "5", "4", "5"]);
}

#[test]
fn test_eight_tier_multi_impl_aura_trait_params_and_default_inheritance() {
    let src = r#"
aura Scorable {uwu}
    cook score |&me, d-_-b bonus lowkey 10| ~> d-_-b >_<
{owo}

drip Alpha {uwu}
    d-_-b a >_<
{owo}

drip Beta {uwu}
    d-_-b b >_<
{owo}

lock_in Alpha's Scorable {uwu}
    cook score |&me, d-_-b bonus| ~> d-_-b {uwu}
        cooked my a *_* 2 +_+ bonus >_<
    {owo}
{owo}

lock_in Beta's Scorable {uwu}
    cook score |&me, d-_-b bonus| ~> d-_-b {uwu}
        cooked my b *_* 3 +_+ bonus >_<
    {owo}
{owo}

cook eval_scorable |Scorable s| ~> d-_-b {uwu}
    cooked s's score // >_<
{owo}

cook eval_scorable_ref |&Scorable s, d-_-b extra| ~> d-_-b {uwu}
    cooked s's score extra // >_<
{owo}

cook main || ~> d-_-b {uwu}
    fr Alpha al ~> Alpha {| a: 5 |} >_<
    fr Beta be ~> Beta {| b: 5 |} >_<
    ngl (eval_scorable_ref &al / 7 //) >_<
    ngl (eval_scorable_ref &be / 7 //) >_<
    ngl (eval_scorable al //) >_<
    ngl (eval_scorable be //) >_<
    cooked 0 >_<
{owo}
"#;
    assert_all_tiers_equal("aura_multi", src, true, &["17", "22", "20", "25"]);
}

#[test]
fn test_eight_tier_enum_rebound_deep_array_payload_independence() {
    let src = r#"
mood Bag {uwu}
    Items([d-_-b]) >_<
    Empty >_<
{owo}

cook main || ~> d-_-b {uwu}
    fr Bag b1 ~> Bag's Items [10, 20] // >_<
    fr Bag b2 ~> rebound b1 >_<
    vibe_check b2 {uwu}
        |> Items(xs) => {uwu}
            jk [d-_-b] m ~> xs >_<
            m @ 0 ~> 88 >_<
        {owo} xD
        |> Empty => ngl 0 >_< xD
    {owo}
    vibe_check b1 {uwu}
        |> Items(orig) => ngl (orig @ 0) >_< xD
        |> Empty => ngl 0 >_< xD
    {owo}
    cooked 0 >_<
{owo}
"#;
    assert_all_tiers_equal("enum_rebound", src, true, &["10"]);
}
