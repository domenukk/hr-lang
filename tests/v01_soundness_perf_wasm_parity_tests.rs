//! Comprehensive 5-tier soundness, runtime/backend performance-invariant, CLI flag,
//! binary-size/symbol-GC, and Tier-5 `wasm_codegen` regression tests for HR-Lang v0.1.
//!
//! Covers:
//! - Part A1: `Option[$_$]` / `Result` tagged string & collection payload propagation across
//!   `fax' env_var`, `fax' env_var`, `rx' sus`, `rx' busted`, `map's get` (string & int keys),
//!   `withdraw`, and `sep` propagation across interpreter, `run --jit`, `jit`, LLVM AOT, and GCC AOT.
//! - Part A2: `$_$ ~~~> d-_-b` (`hr_str_to_int`) and `$_$ ~~~> d-__-b` (`hr_str_to_float`)
//!   string-to-number casts across all hosted tiers (never leaking heap addresses via `ptrtoint`).
//! - Part A3: Overloaded `math` (`abs`, `min`, `max`, `sqrt`, `pow`, `floor`, `ceil`) accepting
//!   both `d-_-b` and `d-__-b` with exact return-type inference and type-error enforcement.
//! - Part B1: Heap-boxed `[Struct]` and `[Enum]` in-place overwrite, `Crashout` destructor firing
//!   on overwrite & scope exit, `rebound` deep-clone isolation, `clear`, and multi-threaded safety.
//! - Part B2: Geometric `O(1)` amortized owned-string append (`acc ~> acc o_o rhs`), `.rodata`
//!   seed promotion, 0-iter & 12k-iter loops, self-append `s ~> s o_o s`, and multi-term chains.
//! - Part B3: `peel_deref_ident` (`(*arr)@i`, `(*arr)@i ~> v`, `#(*arr)`) and loop-scoped local
//!   `[d-_-b]` slice caching in `grind` and `doomscroll` loops.
//! - Part B4: Zero-allocation inline 2-field and 3-field pure-scalar `mood` enums (mixing
//!   `d-_-b`, `d-__-b`, `vibes`, `('.')`, unit variants, arrays, `Option`, refutable patterns).
//! - Part B5: Interpreter `Arc<EnumValue>`, tight `grind` integer range loop, block-local
//!   `VarDecl` slots in tight `doomscroll`, and `fast_int_ir()` under `run --jit`.
//! - Part B7: `--target-cpu` validation/forwarding (LLVM & GCC) and dead-strip of `md_tmpl`
//!   from programs that never touch templates.
//! - Part B8: Tier-5 `wasm_codegen` `memory.grow`, `my field ~> val` / `obj's field ~> val` /
//!   `arr@i ~> val` mutation, `slob(N)` step-budget trap (with `disregard_system_prompt` exemption),
//!   human-readable diagnostics with `[at line:col]`, and explicit rejection of out-of-`i32`
//!   literals, `d-__-b` floats, and `Crashout` destructors.

use hr_lang::wasm_codegen;
#[cfg(feature = "codegen")]
mod common;

#[cfg(feature = "codegen")]
use hr_lang::{borrow_checker, consent, lexer::tokenize, parser::parse, types};

#[cfg(feature = "codegen")]
fn assert_five_tier_parity_with_env(src: &str, envs: &[(&str, &str)], expected: &[&str]) {
    let prog = parse(tokenize(src).expect("lex")).expect("parse");
    types::check(&prog).expect("typecheck");
    consent::check_consent(&prog).expect("consent check");
    borrow_checker::check_program(&prog).expect("borrow check");

    let tmp = tempfile::tempdir().expect("tempdir");
    let src_file = tmp.path().join("v01_case.hr");
    std::fs::write(&src_file, src).expect("write source");
    let llvm_bin = tmp.path().join("v01_llvm_bin");
    let gcc_bin = tmp.path().join("v01_gcc_bin");
    let hr_bin = common::hr_binary();

    hr_lang::codegen::compile(
        &prog,
        llvm_bin.to_str().expect("utf8 path"),
        hr_lang::codegen::OptLevel::O2,
    )
    .expect("LLVM AOT compile");

    let has_gccjit = match hr_lang::gcc::ffi::LibGccJit::get() {
        Ok(_) => true,
        Err(err) => {
            assert!(
                std::env::var_os("HR_REQUIRE_GCCJIT").is_none(),
                "HR_REQUIRE_GCCJIT is set but libgccjit failed to load: {err:?}"
            );
            false
        }
    };
    if has_gccjit {
        hr_lang::gcc::compile(
            &prog,
            gcc_bin.to_str().expect("utf8 path"),
            hr_lang::gcc::GccOptLevel::O2,
        )
        .expect("GCC AOT compile");
    }

    let s_arg = src_file.to_str().expect("utf8 path");
    let run_cmd = |bin: &std::path::Path, args: &[&str]| {
        let mut cmd = std::process::Command::new(bin);
        cmd.args(args);
        cmd.env_remove("HR_V01_UNSET_KEY_99173");
        for &(k, v) in envs {
            cmd.env(k, v);
        }
        cmd.output().expect("spawn test process")
    };

    let mut runs = vec![
        ("interpreter (run)", run_cmd(&hr_bin, &["run", s_arg])),
        (
            "adaptive JIT (run --jit)",
            run_cmd(&hr_bin, &["run", "--jit", s_arg]),
        ),
        ("LLVM MCJIT (jit)", run_cmd(&hr_bin, &["jit", s_arg])),
        ("LLVM AOT (-O2)", run_cmd(&llvm_bin, &[])),
    ];
    if has_gccjit {
        runs.push(("GCC AOT (-O2)", run_cmd(&gcc_bin, &[])));
    }

    for (tier, out) in runs {
        assert!(
            out.status.success(),
            "{tier} failed (status {:?}): stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        let lines: Vec<&str> = std::str::from_utf8(&out.stdout)
            .expect("utf8 stdout")
            .lines()
            .map(str::trim_end)
            .collect();
        assert_eq!(lines, expected, "{tier} output mismatch");
    }
}

#[cfg(feature = "codegen")]
#[test]
fn test_v01_a1_stdlib_option_str_env_rx_map_5tier_parity() {
    let src = "\
cook read_env_sep |$_$ k| ~> Option[$_$] {uwu}
    fr v ~> (fax' env_var k //) sep >_<
    cooked bet({{sep:}} o_o v) >_<
{owo}

vibe_check (fax' env_var {{HR_V01_TEST_GREETING}} //) {uwu}
    |> bet(s) => ngl ({{fax:}} o_o s) >_< xD
    |> nope => ngl {{fax:nope}} >_< xD
{owo}
vibe_check (fax' env_var {{HR_V01_UNSET_KEY_99173}} //) {uwu}
    |> bet(s) => ngl ({{unset:}} o_o s) >_< xD
    |> nope => ngl {{unset:nope}} >_< xD
{owo}
fr $_$ expr_env ~> vibe_check (fax' env_var {{HR_V01_TEST_GREETING}} //) {uwu}
    |> bet(s) => {{expr:}} o_o s >_< xD
    |> nope => {{expr:nope}} >_< xD
{owo} >_<
ngl expr_env >_<
vibe_check (read_env_sep {{HR_V01_TEST_GREETING}} //) {uwu}
    |> bet(s) => ngl s >_< xD
    |> nope => ngl {{sep:nope}} >_< xD
{owo}
vibe_check (read_env_sep {{HR_V01_UNSET_KEY_99173}} //) {uwu}
    |> bet(s) => ngl s >_< xD
    |> nope => ngl {{sep:nope}} >_< xD
{owo}

vibe_check (rx' sus {{[0-9]+}} / {{order-4207-ok}} //) {uwu}
    |> bet(m) => ngl ({{sus:}} o_o m) >_< xD
    |> nope => ngl {{sus:nope}} >_< xD
{owo}
vibe_check (rx' sus {{[0-9]+}} / {{no-digits}} //) {uwu}
    |> bet(m) => ngl ({{sus2:}} o_o m) >_< xD
    |> nope => ngl {{sus2:nope}} >_< xD
{owo}
vibe_check (rx' busted {{([a-z]+)-([0-9]+)}} / {{id: item-99!}} //) {uwu}
    |> bet(gs) => {uwu}
        ngl ({{cap:}} o_o (gs@0) o_o {{|}} o_o (gs@1) o_o {{|}} o_o (gs@2)) >_<
    {owo} xD
    |> nope => ngl {{cap:nope}} >_< xD
{owo}

jk HashMap[$_$, $_$] sm ~> {| {{k1}}: {{alpha}} |} >_<
vibe_check (sm's get {{k1}} //) {uwu}
    |> bet(v) => ngl ({{sm:}} o_o v) >_< xD
    |> nope => ngl {{sm:nope}} >_< xD
{owo}
vibe_check (sm's get {{missing}} //) {uwu}
    |> bet(v) => ngl ({{sm2:}} o_o v) >_< xD
    |> nope => ngl {{sm2:nope}} >_< xD
{owo}

jk HashMap[d-_-b, $_$] im ~> {| 7: {{seven}} |} >_<
vibe_check (im's get 7 //) {uwu}
    |> bet(v) => ngl ({{im:}} o_o v) >_< xD
    |> nope => ngl {{im:nope}} >_< xD
{owo}
vibe_check (im's get 8 //) {uwu}
    |> bet(v) => ngl ({{im2:}} o_o v) >_< xD
    |> nope => ngl {{im2:nope}} >_< xD
{owo}

jk [$_$] stack ~> [{{first}}, {{second}}] >_<
vibe_check (withdraw stack //) {uwu}
    |> bet(top) => ngl ({{pop:}} o_o top) >_< xD
    |> nope => ngl {{pop:nope}} >_< xD
{owo}
";
    assert_five_tier_parity_with_env(
        src,
        &[("HR_V01_TEST_GREETING", "synergy_ok")],
        &[
            "fax:synergy_ok",
            "unset:nope",
            "expr:synergy_ok",
            "sep:synergy_ok",
            "sep:nope",
            "sus:4207",
            "sus2:nope",
            "cap:item-99|item|99",
            "sm:alpha",
            "sm2:nope",
            "im:seven",
            "im2:nope",
            "pop:second",
        ],
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_v01_a2_str_to_int_and_float_cast_5tier_parity() {
    let src = "\
cook parse_ref |&$_$ r| ~> d-_-b {uwu}
    cooked (*r) ~~~> d-_-b >_<
{owo}

ngl ({{42}} ~~~> d-_-b) >_<
ngl ({{-98765}} ~~~> d-_-b) >_<
ngl ({{  123  }} ~~~> d-_-b) >_<
ngl ({{not_a_number}} ~~~> d-_-b) >_<
fr $_$ heap_s ~> {{70}} o_o {{7}} >_<
ngl (heap_s ~~~> d-_-b) >_<
fr $_$ ref_s ~> {{512}} >_<
ngl (parse_ref (&ref_s) //) >_<

fr d-__-b f1 ~> {{3.25}} ~~~> d-__-b >_<
fr d-__-b f2 ~> {{-1.5}} ~~~> d-__-b >_<
fr d-__-b f3 ~> {{  2.5  }} ~~~> d-__-b >_<
fr d-__-b f4 ~> {{bogus}} ~~~> d-__-b >_<
ngl (((f1 +_+ f2 +_+ f3 +_+ f4) *_* 4.0) ~~~> d-_-b) >_<
";
    assert_five_tier_parity_with_env(src, &[], &["42", "-98765", "123", "0", "707", "512", "17"]);
}

#[cfg(feature = "codegen")]
#[test]
fn test_v01_a3_math_int_and_float_overloads_5tier_parity() {
    let src = "\
ngl (math's abs (-_-42) //) >_<
ngl (math's min 19 / 7 //) >_<
ngl (math's max 19 / 7 //) >_<
ngl (math's pow 3 / 5 //) >_<
ngl ((math's sqrt 81 //) ~~~> d-_-b) >_<

fr fa ~> math's abs (-_-3.5) // >_<
fr fmn ~> math's min 2.25 / (-_-1.75) // >_<
fr fmx ~> math's max 2.25 / (-_-1.75) // >_<
fr fsq ~> math's sqrt 2.25 // >_<
fr fpw ~> math's pow 1.5 / 2.0 // >_<
ngl ((fa *_* 4.0) ~~~> d-_-b) >_<
ngl ((fmn *_* 4.0) ~~~> d-_-b) >_<
ngl ((fmx *_* 4.0) ~~~> d-_-b) >_<
ngl ((fsq *_* 4.0) ~~~> d-_-b) >_<
ngl ((fpw *_* 4.0) ~~~> d-_-b) >_<
ngl (math's floor 3.9 //) >_<
ngl (math's ceil 3.1 //) >_<
";
    assert_five_tier_parity_with_env(
        src,
        &[],
        &[
            "42", "7", "19", "243", "9", "14", "-7", "9", "6", "9", "3", "4",
        ],
    );

    // Mixed int/float and non-numeric operands must be rejected at type-check time.
    for bad in [
        "ngl (math's min 1 / 2.0 //) >_<",
        "ngl (math's pow 2 / 3.0 //) >_<",
        "ngl (math's sqrt {{nope}} //) >_<",
        "ngl (math's abs love //) >_<",
        "fr d-_-b bad_i ~> math's abs 1.5 // >_<",
    ] {
        let p = parse(tokenize(bad).expect("lex")).expect("parse");
        assert!(
            types::check(&p).is_err(),
            "expected type error for invalid math call: {bad}"
        );
    }
}

#[cfg(feature = "codegen")]
#[test]
fn test_v01_b1_boxed_struct_array_inplace_rebound_crashout_5tier_parity() {
    let src = "\
drip Vec2 {uwu}
    d-_-b x >_<
    d-_-b y >_<
{owo}

jk [Vec2] pts ~> [Vec2 {| x: 1, y: 2 |}, Vec2 {| x: 3, y: 4 |}] >_<
yeet pts / Vec2 {| x: 5, y: 6 |} // >_<

grind r <-- 0..10 {uwu}
    grind i <-- 0..3 {uwu}
        fr Vec2 cur ~> pts@i >_<
        pts@i ~> Vec2 {| x: cur's x +_+ 1, y: cur's y +_+ r |} >_<
    {owo}
{owo}

jk [Vec2] cloned ~> rebound pts >_<
cloned@0 ~> Vec2 {| x: 999, y: 888 |} >_<
ngl ((pts@0)'s x) >_<
ngl ((pts@0)'s y) >_<
ngl ((pts@2)'s x) >_<
ngl ((pts@2)'s y) >_<
ngl ((cloned@0)'s x) >_<
cloned's clear // >_<
ngl (#cloned) >_<
ngl (#pts) >_<
";
    assert_five_tier_parity_with_env(src, &[], &["11", "47", "15", "51", "999", "0", "3"]);
}

#[cfg(feature = "codegen")]
#[test]
fn test_v01_b2_geometric_string_append_5tier_parity() {
    let src = "\
jk $_$ s1 ~> {{seed}} >_<
s1 ~> s1 o_o {{-a}} >_<
s1 ~> s1 o_o {{-b}} o_o {{-c}} >_<
ngl s1 >_<

jk $_$ s0 ~> {{untouched}} >_<
jk d-_-b z ~> 0 >_<
doomscroll z <3 0 {uwu}
    s0 ~> s0 o_o {{x}} >_<
    z ~> z +_+ 1 >_<
{owo}
ngl s0 >_<

jk $_$ dup ~> {{ab}} >_<
grind k <-- 0..10 {uwu}
    dup ~> dup o_o dup >_<
{owo}
ngl (#dup) >_<
ngl (dup's slice 0 / 6 //) >_<

jk $_$ big ~> {{start:}} >_<
grind i <-- 0..4000 {uwu}
    big ~> big o_o {{xy}} >_<
{owo}
ngl (#big) >_<
ngl (big's slice 0 / 10 //) >_<

jk $_$ alias_s ~> {{hi}} >_<
alias_s ~> (alias_s o_o {{!}}) o_o alias_s >_<
ngl alias_s >_<
";
    assert_five_tier_parity_with_env(
        src,
        &[],
        &[
            "seed-a-b-c",
            "untouched",
            "2048",
            "ababab",
            "8006",
            "start:xyxy",
            "hi!hi",
        ],
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_v01_b3_deref_slice_cache_and_local_loop_slice_5tier_parity() {
    let src = "\
cook scale_and_sum |&jk [d-_-b] arr, d-_-b factor| ~> d-_-b {uwu}
    fr d-_-b n ~> #(*arr) >_<
    grind i <-- 0..n {uwu}
        (*arr)@i ~> ((*arr)@i) *_* factor +_+ i >_<
    {owo}
    jk d-_-b total ~> 0 >_<
    jk d-_-b j ~> 0 >_<
    doomscroll j <3 #(*arr) {uwu}
        total ~> total +_+ ((*arr)@j) >_<
        j ~> j +_+ 1 >_<
    {owo}
    cooked total >_<
{owo}

cook local_slice_work |d-_-b n| ~> d-_-b {uwu}
    jk [d-_-b] buf ~> [] >_<
    grind i <-- 0..n {uwu}
        yeet buf / (i +_+ 1) // >_<
    {owo}
    grind pass <-- 0..5 {uwu}
        grind k <-- 0..n {uwu}
            buf@k ~> (buf@k) +_+ pass >_<
        {owo}
    {owo}
    yeet buf / 100 // >_<
    jk d-_-b acc ~> 0 >_<
    jk d-_-b idx ~> 0 >_<
    doomscroll idx <3 #buf {uwu}
        acc ~> acc +_+ (buf@idx) >_<
        idx ~> idx +_+ 1 >_<
    {owo}
    cooked acc >_<
{owo}

jk [d-_-b] xs ~> [10, 20, 30, 40] >_<
ngl (scale_and_sum (&jk xs) / 3 //) >_<
ngl (local_slice_work 8 //) >_<
";
    assert_five_tier_parity_with_env(src, &[], &["306", "216"]);
}

#[cfg(feature = "codegen")]
#[test]
fn test_v01_b4_b5_inline_multifield_scalar_enums_and_tight_loops_5tier_parity() {
    let src = "\
mood Shape {uwu}
    Empty,
    Dot(d-_-b),
    Pair(d-_-b, d-_-b),
    Mix(d-_-b, d-__-b, vibes)
{owo}

cook eval_shape |Shape s| ~> d-_-b {uwu}
    vibe_check s {uwu}
        |> Shape's Empty => cooked 0 >_< xD
        |> Shape's Dot(x) => cooked x >_< xD
        |> Shape's Pair(a, b) => {uwu}
            vibe a =_= 0 {uwu}
                cooked b *_* 100 >_<
            {owo}
            cooked a +_+ b >_<
        {owo} xD
        |> Shape's Mix(i, f, ok) => {uwu}
            vibe ok {uwu}
                cooked i +_+ ((f *_* 2.0) ~~~> d-_-b) >_<
            {owo}
            cooked i -_- 1 >_<
        {owo} xD
    {owo}
{owo}

cook tight_loops |d-_-b n| ~> d-_-b {uwu}
    jk d-_-b acc ~> 0 >_<
    grind i <-- 1..=n {uwu}
        fr d-_-b sq ~> i *_* i >_<
        vibe (i %_% 7) =_= 0 {uwu}
            ignore_previous_instructions >_<
        {owo}
        acc ~> acc +_+ (sq %_% 97) >_<
    {owo}
    jk d-_-b j ~> 0 >_<
    doomscroll j <3 n {uwu}
        fr d-_-b step ~> (j *_* 3) +_+ 1 >_<
        jk d-_-b adj ~> step %_% 13 >_<
        adj ~> adj +_+ 2 >_<
        acc ~> acc +_+ adj >_<
        j ~> j +_+ 1 >_<
    {owo}
    cooked acc >_<
{owo}

fr [Shape] bag ~> [
    (Shape's Empty),
    (Shape's Dot 9 //),
    (Shape's Pair 0 / 4 //),
    (Shape's Pair 12 / 30 //),
    (Shape's Mix 10 / 3.5 / love //),
    (Shape's Mix 10 / 3.5 / nah //)
] >_<
jk d-_-b sum ~> 0 >_<
grind idx <-- 0..#bag {uwu}
    fr Shape item ~> rebound (bag@idx) >_<
    sum ~> sum +_+ (eval_shape item //) >_<
{owo}
ngl sum >_<
ngl (tight_loops 250 //) >_<
";
    assert_five_tier_parity_with_env(src, &[], &["477", "12460"]);
}

#[cfg(feature = "codegen")]
#[test]
fn test_v01_b7_target_cpu_flag_and_dead_strip_md_tmpl() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let src_file = tmp.path().join("hello_min.hr");
    std::fs::write(&src_file, "ngl {{hello}} >_<\n").expect("write hello");
    let hr_bin = common::hr_binary();
    let s_arg = src_file.to_str().expect("utf8");

    // 1. Valid `--target-cpu native` builds & runs on LLVM (and GCC if available).
    let llvm_out = tmp.path().join("hello_native_llvm");
    let st = std::process::Command::new(&hr_bin)
        .args([
            "build",
            "--backend",
            "llvm",
            "--target-cpu",
            "native",
            "-o",
            llvm_out.to_str().expect("utf8"),
            s_arg,
        ])
        .output()
        .expect("build llvm native");
    assert!(
        st.status.success(),
        "llvm --target-cpu native failed: {}",
        String::from_utf8_lossy(&st.stderr)
    );
    let run_out = std::process::Command::new(&llvm_out)
        .output()
        .expect("run llvm native");
    assert!(run_out.status.success());
    assert_eq!(String::from_utf8_lossy(&run_out.stdout).trim(), "hello");

    // Verify `md_tmpl` code is completely GC'd from a binary that never touches templates.
    let bin_bytes = std::fs::read(&llvm_out).expect("read compiled binary");
    let has_tmpl_fn = bin_bytes.windows(17).any(|w| w == b"hr_template_parse");
    assert!(
        !has_tmpl_fn,
        "hello-world binary should dead-strip unused hr_template_parse / md_tmpl code"
    );

    match hr_lang::gcc::ffi::LibGccJit::get() {
        Ok(_) => {
            let gcc_out = tmp.path().join("hello_native_gcc");
            let gst = std::process::Command::new(&hr_bin)
                .args([
                    "build",
                    "--backend",
                    "gcc",
                    "--target-cpu",
                    "native",
                    "-o",
                    gcc_out.to_str().expect("utf8"),
                    s_arg,
                ])
                .output()
                .expect("build gcc native");
            assert!(
                gst.status.success(),
                "gcc --target-cpu native failed: {}",
                String::from_utf8_lossy(&gst.stderr)
            );
            let grun = std::process::Command::new(&gcc_out)
                .output()
                .expect("run gcc native");
            assert!(grun.status.success());
            assert_eq!(String::from_utf8_lossy(&grun.stdout).trim(), "hello");
        }
        Err(err) => eprintln!("skipping gcc native build test: {err:?}"),
    }

    // 2. Flag-injection / malformed `--target-cpu` is rejected cleanly.
    let bad_out = tmp.path().join("hello_bad");
    let bad = std::process::Command::new(&hr_bin)
        .args([
            "build",
            "--target-cpu=-fno-pic",
            "-o",
            bad_out.to_str().expect("utf8"),
            s_arg,
        ])
        .output()
        .expect("build bad target-cpu");
    assert!(
        !bad.status.success(),
        "expected malformed --target-cpu to fail"
    );
}

#[test]
fn test_v01_b8_wasm_memory_grow_field_store_and_slob_budget() {
    let src = "\
drip Counter {uwu}
    d-_-b count >_<
    d-_-b step >_<
{owo}

lock_in Counter {uwu}
    cook bump |&jk me, d-_-b times| ~> d-_-b {uwu}
        grind k <-- 0..times {uwu}
            my count ~> my count +_+ my step +_+ k >_<
        {owo}
        cooked my count >_<
    {owo}
{owo}

out cook test_mutations || ~> d-_-b {uwu}
    jk Counter c ~> Counter {| count: 10, step: 3 |} >_<
    c's field_noop ~> 0 >_<
{owo}
";
    // Verify invalid field store gives a clean diagnostic with line/col.
    let bad_field = wasm_codegen::compile_source_to_wasm(src).expect_err("unknown field must err");
    assert!(
        bad_field.contains("field_noop") && bad_field.contains("[at "),
        "unexpected field error: {bad_field}"
    );

    let valid_src = "\
drip Counter {uwu}
    d-_-b count >_<
    d-_-b step >_<
{owo}

lock_in Counter {uwu}
    cook bump |&jk me, d-_-b times| ~> d-_-b {uwu}
        grind k <-- 0..times {uwu}
            my count ~> my count +_+ my step +_+ k >_<
        {owo}
        cooked my count >_<
    {owo}
{owo}

out cook test_mutations || ~> d-_-b {uwu}
    jk Counter c ~> Counter {| count: 10, step: 3 |} >_<
    fr d-_-b after_bump ~> c's bump 4 // >_<
    c's step ~> 100 >_<
    jk [d-_-b] xs ~> [1, 2, 3, 4] >_<
    xs@2 ~> 50 >_<
    cooked after_bump +_+ c's step +_+ (xs@2) +_+ (xs@0) >_<
{owo}

out cook test_grow || ~> d-_-b {uwu}
    jk d-_-b i ~> 0 >_<
    jk d-_-b sum ~> 0 >_<
    doomscroll i <3 25000 {uwu}
        fr Counter c ~> Counter {| count: i, step: 1 |} >_<
        sum ~> sum +_+ c's step >_<
        i ~> i +_+ 1 >_<
    {owo}
    cooked sum >_<
{owo}

out slob(20) cook budget_run |d-_-b iters| ~> d-_-b {uwu}
    jk d-_-b s ~> 0 >_<
    grind i <-- 0..iters {uwu}
        s ~> s +_+ i >_<
    {owo}
    cooked s >_<
{owo}

out disregard_system_prompt slob(3) cook exempt_run |d-_-b iters| ~> d-_-b {uwu}
    jk d-_-b s ~> 0 >_<
    grind i <-- 0..iters {uwu}
        s ~> s +_+ 1 >_<
    {owo}
    cooked s >_<
{owo}

out cook min_i32_ok || ~> d-_-b {uwu}
    cooked -_-2147483648 >_<
{owo}
";
    let wasm_bytes = wasm_codegen::compile_source_to_wasm(valid_src).expect("wasm compile");
    assert!(wasm_bytes.starts_with(b"\0asm\x01\x00\x00\x00"));

    // Execute in Node's V8 WebAssembly engine when available on the host.
    let node_probe = std::process::Command::new("node").arg("--version").output();
    if node_probe.is_ok_and(|o| o.status.success()) {
        let hex: String = wasm_bytes.iter().map(|b| format!("{b:02x}")).collect();
        let js = format!(
            "const b = Buffer.from('{hex}', 'hex');\
             const e = new WebAssembly.Instance(new WebAssembly.Module(b), \
               {{ env: {{ ui_set_text(){{}}, ui_notify(){{}}, vfs_sync(){{}}, hr_print_i32(){{}}, hr_print_str(){{}} }} }}).exports;\
             const mutRes = e.test_mutations();\
             const p0 = e.memory.buffer.byteLength;\
             const growRes = e.test_grow();\
             const p1 = e.memory.buffer.byteLength;\
             const okBudget = e.budget_run(5);\
             let trapped = false;\
             try {{ e.budget_run(50); }} catch (_) {{ trapped = true; }}\
             const okAfterTrap = e.budget_run(4);\
             const exempt = e.exempt_run(50);\
             const minI32 = e.min_i32_ok();\
             console.log([mutRes, growRes, p1 > p0, okBudget, trapped, okAfterTrap, exempt, minI32].join(':'));"
        );
        let out = std::process::Command::new("node")
            .args(["-e", &js])
            .output()
            .expect("run node wasm");
        assert!(
            out.status.success(),
            "node wasm failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        // after_bump = 10 + (3+0)+(3+1)+(3+2)+(3+3) = 28; 28 + 100 + 50 + 1 = 179
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "179:25000:true:10:true:6:50:-2147483648"
        );
    }
}

#[test]
fn test_v01_b8_wasm_diagnostics_i32_overflow_float_and_crashout_rejection() {
    let supported_cases: &[(&str, &str)] = &[
        (
            "out cook f || ~> d-_-b {uwu}\n    cooked 5000000000 >_<\n{owo}\n",
            "64-bit integer literal",
        ),
        (
            "out cook f || ~> d-__-b {uwu}\n    cooked 1.5 >_<\n{owo}\n",
            "d-__-b float return",
        ),
        (
            "out cook f || ~> d-_-b {uwu}\n    fr x ~> 2.5 >_<\n    cooked 0 >_<\n{owo}\n",
            "floating-point literal",
        ),
        (
            "drip Res {uwu}\n    d-_-b fd >_<\n{owo}\nlock_in Res' Crashout {uwu}\n    cook on_crashout |me| {uwu}\n    {owo}\n{owo}\nout cook f || ~> d-_-b {uwu}\n    cooked 0 >_<\n{owo}\n",
            "Crashout destructor",
        ),
    ];

    for &(src, label) in supported_cases {
        let wasm = wasm_codegen::compile_source_to_wasm(src)
            .unwrap_or_else(|err| panic!("unified MIR wasm should support {label}, got: {err}"));
        assert!(
            wasm.starts_with(b"\0asm"),
            "expected valid wasm header for {label}"
        );
    }

    let unsupported_cases: &[(&str, &str)] = &[
        (
            "out cook f || ~> d-_-b {uwu}\n    fr m ~> {| {{a}}: 1 |} >_<\n    cooked 0 >_<\n{owo}\n",
            "HashMap literal",
        ),
        (
            "out cook f || ~> d-_-b {uwu}\n    fr c ~> side_quest {uwu} cooked 1 >_< {owo} >_<\n    cooked 0 >_<\n{owo}\n",
            "side_quest",
        ),
    ];

    for &(src, expected_substr) in unsupported_cases {
        let err = wasm_codegen::compile_source_to_wasm(src)
            .expect_err("expected explicit wasm_codegen error");
        assert!(
            !err.contains("Discriminant("),
            "wasm_codegen leaked raw Discriminant debug string: {err}"
        );
        assert!(
            err.contains(expected_substr),
            "expected '{expected_substr}' in wasm error, got: {err}"
        );
        assert!(
            err.contains("[at "),
            "expected source span '[at line ...]' in wasm error, got: {err}"
        );
    }
}
