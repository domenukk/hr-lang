//! Unit and end-to-end execution tests for the HR-Lang GCC (`libgccjit`) frontend.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use crate::{
    gcc::{
        compile, compile_file_for_megadrive_gcc, compile_to_asm, compile_to_object,
        dump_gimple_to_file, jit_call, jit_run, GccOptLevel, GccTargetArch,
    },
    lexer::tokenize,
    parser::parse,
};

struct TestTempDir {
    path: PathBuf,
}

impl TestTempDir {
    fn new(prefix: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("hr_gcc_test_{prefix}_{pid}_{id}"));
        std::fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TestTempDir {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.path) {
            if err.kind() != std::io::ErrorKind::NotFound {
                eprintln!(
                    "warning: failed to remove GCC temp dir '{}': {err}",
                    self.path.display()
                );
            }
        }
    }
}

const REQUIRE_GCCJIT_ENV: &str = "HR_REQUIRE_GCCJIT";

fn libgccjit_available_or_skip(test_name: &str) -> bool {
    if let Err(err) = crate::gcc::ffi::LibGccJit::get() {
        assert!(
            std::env::var_os(REQUIRE_GCCJIT_ENV).is_none(),
            "{test_name}: {REQUIRE_GCCJIT_ENV} is set but libgccjit failed to load: {err:?}"
        );
        eprintln!("note: skipping {test_name} (libgccjit unavailable)");
        return false;
    }
    true
}

#[test]
fn test_gcc_jit_arithmetic_and_control_flow() {
    if !libgccjit_available_or_skip("test_gcc_jit_arithmetic_and_control_flow") {
        return;
    }
    let src = "\
        cook fib |d-_-b n| ~> d-_-b {uwu}\n\
            jk d-_-b a ~> 0 >_<\n\
            jk d-_-b b ~> 1 >_<\n\
            jk d-_-b i ~> 0 >_<\n\
            doomscroll i <3 n {uwu}\n\
                jk d-_-b tmp ~> a +_+ b >_<\n\
                a ~> b >_<\n\
                b ~> tmp >_<\n\
                i ~> i +_+ 1 >_<\n\
            {owo}\n\
            cooked a >_<\n\
        {owo}\n\
    ";
    let tokens = tokenize(src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");

    let r10 = jit_call(&prog, "fib", &[10]).expect("gcc jit_call failed");
    assert_eq!(r10, 55);
}

#[test]
fn test_gcc_stan_aop_and_crashout_raii_destructor() {
    if !libgccjit_available_or_skip("test_gcc_stan_aop_and_crashout_raii_destructor") {
        return;
    }
    let src = "\
        stan AuditAspect for {{step_*}} {uwu}\n\
            after {uwu}\n\
                vibe (1 __HR_EQ__ 1) {uwu}\n\
                {owo}\n\
            {owo}\n\
        {owo}\n\
        aura Crashout {uwu}\n\
            cook on_crashout |me| >_<\n\
        {owo}\n\
        drip Packet {uwu}\n\
            d-_-b val >_<\n\
        {owo}\n\
        lock_in Packet's Crashout {uwu}\n\
            cook on_crashout |me| {uwu}\n\
                my val ~> my val +_+ 100 >_<\n\
            {owo}\n\
        {owo}\n\
        plz_follow cook step_eval |d-_-b x| ~> d-_-b {uwu}\n\
            jk d-_-b res ~> 0 >_<\n\
            {uwu}\n\
                jk Packet p ~> Packet {| val: x |} >_<\n\
                p's val ~> p's val *_* 2 >_<\n\
                res ~> p's val >_<\n\
            {owo}\n\
            ghosted AuditAspect >_<\n\
            cooked res +_+ 7 >_<\n\
        {owo}\n\
    "
    .replace("__HR_EQ__", crate::lexer::token::LIT_EQUAL);

    let tokens = tokenize(&src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");

    let res = jit_call(&prog, "step_eval", &[10]).expect("gcc jit_call failed");
    assert_eq!(res, 27);

    let tmp_dir = TestTempDir::new("stan_aop");
    let asm_path = tmp_dir.path().join("stan_aop.s");
    compile_to_asm(
        &prog,
        asm_path.to_str().unwrap(),
        GccOptLevel::O2,
        GccTargetArch::Native,
        None,
    )
    .expect("compile_to_asm failed");
    let asm_text = std::fs::read_to_string(&asm_path).expect("read asm");
    assert!(
        asm_text.contains("__hr_stan_active_AuditAspect"),
        "Expected __hr_stan_active_AuditAspect in GCC assembly"
    );
    assert!(
        asm_text.contains("Packet_on_crashout"),
        "Expected Packet_on_crashout in GCC assembly"
    );
}

#[test]
fn test_gcc_m68k_game_addon_compilation() {
    if !libgccjit_available_or_skip("test_gcc_m68k_game_addon_compilation") {
        return;
    }
    let src = "\
        jailbreak {{c}} {uwu}\n\
            cook hr_memory_read_u16 |d-_-b addr| ~> d-_-b >_<\n\
            cook hr_memory_write_u16 |d-_-b addr, d-_-b val| >_<\n\
            cook slay_color |d-_-b slot, d-_-b color| >_<\n\
            cook spill_vdp_text |d-_-b x, d-_-b y, $_$ text| >_<\n\
        {owo}\n\
        stan TelemetryAudit for {{update_hud_*}} {uwu}\n\
            after {uwu}\n\
                vibe (67 16711680) </3 3 {uwu}\n\
                    16711680 1337 0 >_<\n\
                {owo}\n\
            {owo}\n\
        {owo}\n\
        plz_follow cook update_hud_score |d-_-b target, d-_-b a, d-_-b b| ~> d-_-b {uwu}\n\
            vibe (a +_+ b) __HR_EQ__ target {uwu}\n\
                16711680 1337 ((67 16711680) +_+ 1) >_<\n\
                slay_color 40 / 226 // >_<\n\
                spill_vdp_text 1 / 1 / {{OK}} // >_<\n\
                cooked 1 >_<\n\
            {owo}\n\
            cooked 0 >_<\n\
        {owo}\n\
    "
    .replace("__HR_EQ__", crate::lexer::token::LIT_EQUAL);

    let tmp_dir = TestTempDir::new("m68k_addon");
    let hr_path = tmp_dir.path().join("addon.hr");
    let obj_path = tmp_dir.path().join("addon.o");
    let asm_path = tmp_dir.path().join("addon.S");
    std::fs::write(&hr_path, &src).expect("write addon.hr");

    let has_mega_hr_gcc = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("crates/hr-gcc/Cargo.toml")
        .is_file()
        || super::standalone_runtime::trusted_mega_cached_hr_gcc_bin().is_some();
    let use_megadrive_driver = super::LibGccJit::get().is_ok_and(|lib| lib.is_m68k_target_lib())
        || (has_mega_hr_gcc
            && ["podman", "docker"].iter().any(|engine| {
                std::process::Command::new(engine)
                    .args(["image", "inspect", "mega"])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
            }));

    if use_megadrive_driver {
        compile_file_for_megadrive_gcc(
            hr_path.to_str().unwrap(),
            obj_path.to_str().unwrap(),
            GccOptLevel::O2,
            false,
        )
        .expect("compile_file_for_megadrive_gcc (.o) failed");
    } else {
        let program = parse(tokenize(&src).expect("tokenize addon")).expect("parse addon");
        compile_to_object(
            &program,
            obj_path.to_str().unwrap(),
            GccOptLevel::O2,
            GccTargetArch::M68k,
            None,
        )
        .expect("direct GccTargetArch::M68k compile_to_object (.o) failed");
    }

    let obj_bytes = std::fs::read(&obj_path).expect("read object");
    assert_eq!(
        &obj_bytes[0..4],
        b"\x7fELF",
        "Output must be a valid ELF object"
    );

    if use_megadrive_driver {
        compile_file_for_megadrive_gcc(
            hr_path.to_str().unwrap(),
            asm_path.to_str().unwrap(),
            GccOptLevel::O2,
            true,
        )
        .expect("compile_file_for_megadrive_gcc (.S) failed");
    } else {
        let program = parse(tokenize(&src).expect("tokenize addon")).expect("parse addon");
        compile_to_asm(
            &program,
            asm_path.to_str().unwrap(),
            GccOptLevel::O2,
            GccTargetArch::M68k,
            None,
        )
        .expect("direct GccTargetArch::M68k compile_to_asm (.S) failed");
    }

    let asm_text = std::fs::read_to_string(&asm_path).expect("read asm");
    assert!(
        asm_text.contains("update_hud_score"),
        "Assembly must contain update_hud_score symbol"
    );
    assert!(
        asm_text.contains("__hr_stan_active_TelemetryAudit"),
        "Assembly must contain __hr_stan_active_TelemetryAudit symbol"
    );
}

#[test]
fn test_gcc_for_iterable_hashmap_strings_math_and_fmt() {
    if !libgccjit_available_or_skip("test_gcc_for_iterable_hashmap_strings_math_and_fmt") {
        return;
    }
    let math_only_src = "\
        cook compute_math |d-_-b x| ~> d-_-b {uwu}\n\
            jk d-_-b a ~> math's abs x // >_<\n\
            jk d-_-b b ~> math's min a / 20 // >_<\n\
            jk d-_-b c ~> math's max b / 5 // >_<\n\
            jk d-_-b p ~> math's pow 2 / 4 // >_<\n\
            cooked c +_+ p >_<\n\
        {owo}\n\
    ";
    let math_tokens = tokenize(math_only_src).expect("tokenize math failed");
    let math_prog = parse(math_tokens).expect("parse math failed");
    let math_res = jit_call(&math_prog, "compute_math", &[-12]).expect("math jit_call failed");
    assert_eq!(math_res, 12 + 16);

    let src = "\
        cook compute_math |d-_-b x| ~> d-_-b {uwu}\n\
            jk d-_-b a ~> math's abs x // >_<\n\
            jk d-_-b b ~> math's min a / 20 // >_<\n\
            jk d-_-b c ~> math's max b / 5 // >_<\n\
            jk d-_-b p ~> math's pow 2 / 4 // >_<\n\
            cooked c +_+ p >_<\n\
        {owo}\n\
        cook test_collections || ~> d-_-b {uwu}\n\
            jk arr ~> [10, 20, 30] >_<\n\
            yeet arr / 40 // >_<\n\
            jk d-_-b sum ~> 0 >_<\n\
            grind item <-- arr {uwu}\n\
                sum ~> sum +_+ item >_<\n\
            {owo}\n\
            jk s_arr ~> [{{alpha}}, {{beta}}] >_<\n\
            jk $_$ first_s ~> s_arr@0 >_<\n\
            jk $_$ upper_s ~> first_s' to_upper // >_<\n\
            jk hm ~> {| {{k}}: upper_s |} >_<\n\
            jk $_$ from_hm ~> hm@{{k}} >_<\n\
            jk $_$ interp ~> ({{TAG:}} o_o from_hm o_o {{!}}) >_<\n\
            cooked sum +_+ (interp's len //) >_<\n\
        {owo}\n\
        ngl (compute_math (-_- 12) //) >_<\n\
        ngl (test_collections //) >_<\n\
    ";
    let tokens = tokenize(src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");

    let tmp_dir = TestTempDir::new("collections");
    assert_eq!(
        jit_call(&prog, "test_collections", &[]).expect("jit_call test_collections failed"),
        110
    );

    let bin_path_buf = tmp_dir.path().join("test_collections_bin");
    let bin_path = bin_path_buf.to_str().unwrap();
    compile(&prog, bin_path, GccOptLevel::O2).expect("gcc compile executable failed");

    let out = std::process::Command::new(bin_path)
        .output()
        .expect("run gcc compiled binary");
    assert!(out.status.success(), "binary exited with error: {:?}", out);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines, vec!["28", "110"]);
}

#[test]
fn test_gcc_mood_enums_and_exhaustive_vibe_check() {
    if !libgccjit_available_or_skip("test_gcc_mood_enums_and_exhaustive_vibe_check") {
        return;
    }
    let src = "\
        mood Phase {uwu}\n\
            Dormant >_<\n\
            Active >_<\n\
            Critical >_<\n\
        {owo}\n\
        cook phase_weight |Phase p| ~> d-_-b {uwu}\n\
            vibe_check p {uwu}\n\
                |> Phase's Dormant => {uwu} cooked 10 >_< {owo} xD\n\
                |> Phase's Active => {uwu} cooked 25 >_< {owo} xD\n\
                |> _ => {uwu} cooked 99 >_< {owo} xD\n\
            {owo}\n\
        {owo}\n\
        cook classify |d-_-b x| ~> d-_-b {uwu}\n\
            vibe x <3 0 {uwu}\n\
                cooked (phase_weight Phase's Dormant //) >_<\n\
            {owo} hold x __HR_EQ__ 0 {uwu}\n\
                cooked (phase_weight Phase's Active //) >_<\n\
            {owo} mid {uwu}\n\
                cooked (phase_weight Phase's Critical //) >_<\n\
            {owo}\n\
        {owo}\n\
    "
    .replace("__HR_EQ__", crate::lexer::token::LIT_EQUAL);

    let tokens = tokenize(&src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");

    assert_eq!(jit_call(&prog, "classify", &[-5]).expect("jit -5"), 10);
    assert_eq!(jit_call(&prog, "classify", &[0]).expect("jit 0"), 25);
    assert_eq!(jit_call(&prog, "classify", &[7]).expect("jit 7"), 99);
}

#[test]
fn test_gcc_aura_traits_lock_in_and_generics_monomorphization() {
    if !libgccjit_available_or_skip("test_gcc_aura_traits_lock_in_and_generics_monomorphization") {
        return;
    }
    let src = "\
        aura Scorable {uwu}\n\
            cook score |me, d-_-b bonus| ~> d-_-b >_<\n\
        {owo}\n\
        drip Boxed[T] {uwu}\n\
            T item >_<\n\
        {owo}\n\
        drip Counter {uwu}\n\
            d-_-b base >_<\n\
        {owo}\n\
        lock_in Counter's Scorable {uwu}\n\
            cook score |me, d-_-b bonus| ~> d-_-b {uwu}\n\
                my base ~> my base +_+ bonus >_<\n\
                cooked my base >_<\n\
            {owo}\n\
        {owo}\n\
        cook identity[T] |T val| ~> T {uwu}\n\
            cooked val >_<\n\
        {owo}\n\
        cook eval_traits_and_generics |d-_-b start| ~> d-_-b {uwu}\n\
            jk Counter c ~> Counter {| base: identity start // |} >_<\n\
            jk d-_-b s1 ~> c's score 15 // >_<\n\
            jk d-_-b s2 ~> c's score 5 // >_<\n\
            jk Boxed b ~> Boxed {| item: s1 +_+ s2 |} >_<\n\
            cooked b's item >_<\n\
        {owo}\n\
    ";
    let tokens = tokenize(src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");

    let res = jit_call(&prog, "eval_traits_and_generics", &[10]).expect("jit failed");
    // s1 = 25, s2 = 30 -> b.item = 55
    assert_eq!(res, 55);
}

#[test]
fn test_gcc_rebound_clone_rx_signals_and_rizz_templates() {
    if !libgccjit_available_or_skip("test_gcc_rebound_clone_rx_signals_and_rizz_templates") {
        return;
    }
    let src = r#"
        cook main || {uwu}
            jk tmpl_src ~> {{{---
params:
  - user = str
  - pts = int
---
Hello {{ user }}, score={{ pts }}!}}} >_<
            jk $_$ masked ~> rx' makeover {{\d+}} / {{Neo42}} / {{99}} // >_<
            jk parsed ~> rizz' ayo tmpl_src // >_<
            vibe_check parsed {uwu}
                |> nice(t) => {uwu}
                    jk ctx ~> rizz' blank // >_<
                    rizz' put_on ctx / {{user}} / masked // >_<
                    rizz' put_on ctx / {{pts}} / 42 // >_<
                    fr rendered ~> rizz' flex t / ctx // >_<
                    fr cloned ~> rebound rendered >_<
                    ngl cloned >_<
                    rizz' dump ctx // >_<
                    rizz' dump t // >_<
                {owo} xD
                |> dang(e) => ngl {{ERROR}} >_< xD
            {owo}
        {owo}
    "#;
    let tokens = tokenize(src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");

    let tmp_dir = TestTempDir::new("rizz_rx");
    let jit_rc = jit_run(&prog, None).expect("jit_run rizz/rx failed");
    assert_eq!(jit_rc, 0);

    let bin_path = tmp_dir.path().join("test_rizz_rx");
    compile(&prog, bin_path.to_str().unwrap(), GccOptLevel::O2)
        .expect("gcc compile rizz/rx binary failed");

    let out = std::process::Command::new(&bin_path)
        .output()
        .expect("run rizz/rx binary");
    assert!(out.status.success(), "binary exited non-zero: {:?}", out);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "Hello Neo99, score=42!"
    );
}

#[test]
fn test_gcc_gimple_dump_and_optimization_levels() {
    if !libgccjit_available_or_skip("test_gcc_gimple_dump_and_optimization_levels") {
        return;
    }
    let src = "\
        cook square_plus_one |d-_-b n| ~> d-_-b {uwu}\n\
            cooked (n *_* n) +_+ 1 >_<\n\
        {owo}\n\
    ";
    let tokens = tokenize(src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");

    let tmp_dir = TestTempDir::new("gimple");
    let gimple_path = tmp_dir.path().join("out.gimple");
    dump_gimple_to_file(
        &prog,
        gimple_path.to_str().unwrap(),
        GccOptLevel::O2,
        GccTargetArch::Native,
        None,
    )
    .expect("dump_gimple_to_file failed");

    let gimple_text = std::fs::read_to_string(&gimple_path).expect("read gimple");
    assert!(
        gimple_text.contains("square_plus_one"),
        "GIMPLE dump must contain square_plus_one function"
    );

    for opt in [
        GccOptLevel::O0,
        GccOptLevel::O1,
        GccOptLevel::O2,
        GccOptLevel::O3,
    ] {
        let obj_path = tmp_dir.path().join(format!("out_{opt:?}.o"));
        compile_to_object(
            &prog,
            obj_path.to_str().unwrap(),
            opt,
            GccTargetArch::Native,
            None,
        )
        .expect("compile_to_object across opt levels failed");
        assert!(obj_path.exists());
    }
}

#[test]
fn test_gcc_unknown_method_fails_loudly() {
    if !libgccjit_available_or_skip("test_gcc_unknown_method_fails_loudly") {
        return;
    }
    let src = "\
        cook bad_fn || ~> d-_-b {uwu}\n\
            jk $_$ s ~> {{hello}} >_<\n\
            jk $_$ r ~> s's totally_nonexistent_method // >_<\n\
            cooked 0 >_<\n\
        {owo}\n\
    ";
    let tokens = tokenize(src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");
    let tmp_dir = TestTempDir::new("unknown_method");
    let obj_path = tmp_dir.path().join("bad.o");
    let res = compile_to_object(
        &prog,
        obj_path.to_str().unwrap(),
        GccOptLevel::O2,
        GccTargetArch::Native,
        None,
    );
    assert!(
        res.is_err(),
        "Calling an unknown method must return a compilation error, never silently return 0"
    );

    let jit_res = jit_run(&prog, None);
    assert!(jit_res.is_err());
}

#[test]
fn test_gcc_jit_and_standalone_native_printing_and_strings() {
    if !libgccjit_available_or_skip("test_gcc_jit_and_standalone_native_printing_and_strings") {
        return;
    }
    let src = "\
        cook make_msg |vibes b| ~> $_$ {uwu}\n\
            jk $_$ tmp ~> ({{Status: }} o_o b) >_<\n\
            cooked (rebound tmp) >_<\n\
        {owo}\n\
        jk $_$ greeting ~> {{Hello}} o_o {{ }} o_o {{HR-GCC}} >_<\n\
        jk $_$ status_msg ~> make_msg love // >_<\n\
        ngl greeting >_<\n\
        ngl status_msg >_<\n\
        ngl (40 +_+ 2) >_<\n\
        ngl love >_<\n\
        cooked (greeting's len //) >_<\n\
    ";
    let tokens = tokenize(src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");
    let ret = jit_run(&prog, None).expect("jit_run with ngl and string concat failed");
    assert_eq!(ret, 12);

    let dir = TestTempDir::new("hr_gcc_standalone_native_print");
    let bin_path = dir.path().join("standalone_print_bin");
    compile(&prog, bin_path.to_str().unwrap(), GccOptLevel::O2)
        .expect("standalone native compile failed");
    let output = std::process::Command::new(&bin_path)
        .output()
        .expect("failed to execute standalone native binary");
    assert_eq!(output.status.code(), Some(12));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout, "Hello HR-GCC\nStatus: love\n42\nlove\n");
}

/// Compiles `src` against the self-contained libc-backed runtime helpers
/// (the same `spill*`/print wrappers the M68000 target uses), links it with
/// the host `gcc`, and returns the finished process output.
fn run_with_standalone_libc_runtime(src: &str, temp_dir_label: &str) -> std::process::Output {
    let tokens = tokenize(src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");

    let mut cg = crate::gcc::GccCodegen::new(GccOptLevel::O2, GccTargetArch::Native, false)
        .expect("GccCodegen::new failed");
    crate::gcc::m68k_runtime::emit_host_standalone_runtime(&mut cg);
    cg.compile_program(&prog)
        .expect("compile_program with standalone libc runtime failed");

    let dir = TestTempDir::new(temp_dir_label);
    let obj_path = dir.path().join("standalone.o");
    let bin_path = dir.path().join("standalone_bin");
    cg.write_output(
        crate::gcc::ffi::GccJitOutputKind::ObjectFile,
        obj_path.to_str().unwrap(),
    )
    .expect("write_output failed");

    let status = std::process::Command::new("gcc")
        .args([
            obj_path.to_str().unwrap(),
            "-o",
            bin_path.to_str().unwrap(),
            "-lm",
        ])
        .status()
        .expect("gcc link standalone binary failed");
    assert!(status.success());

    std::process::Command::new(&bin_path)
        .output()
        .expect("run standalone binary failed")
}

#[test]
fn test_gcc_standalone_print_wrappers_format_refs_and_tagged_strings() {
    if !libgccjit_available_or_skip(
        "test_gcc_standalone_print_wrappers_format_refs_and_tagged_strings",
    ) {
        return;
    }
    let src = "\
        cook make_opt_str || ~> $_$ {uwu}\n\
            cooked bet({{ready}}) >_<\n\
        {owo}\n\
        cook make_err_str || ~> d-_-b {uwu}\n\
            cooked dang({{denied}}) >_<\n\
        {owo}\n\
        fr $_$ s ~> {{hello}} >_<\n\
        jk $_$ ms ~> {{mut_hello}} >_<\n\
        fr r_s ~> &s >_<\n\
        jk r_ms ~> &jk ms >_<\n\
        ngl r_s >_<\n\
        ngl r_ms >_<\n\
        ngl (make_opt_str //) >_<\n\
        ngl (make_err_str //) >_<\n\
    ";
    let output = run_with_standalone_libc_runtime(src, "hr_gcc_standalone_print_wrappers");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout, "&hello\n&jk mut_hello\nbet(ready)\ndang(denied)\n");
}

#[test]
fn test_gcc_standalone_libc_runtime_bool_to_str_and_free() {
    if !libgccjit_available_or_skip("test_gcc_standalone_libc_runtime_bool_to_str_and_free") {
        return;
    }
    let src = "\
        cook make_bool_str |vibes flag| ~> $_$ {uwu}\n\
            jk $_$ bstr ~> ({{flag=}} o_o flag) >_<\n\
            jk $_$ copy ~> rebound bstr >_<\n\
            cooked copy >_<\n\
        {owo}\n\
        jk $_$ a ~> make_bool_str love // >_<\n\
        jk $_$ b ~> make_bool_str nah // >_<\n\
        ngl a >_<\n\
        ngl b >_<\n\
        cooked ((a's len //) +_+ (b's len //)) >_<\n\
    ";
    let output = run_with_standalone_libc_runtime(src, "hr_gcc_pure_libc_runtime");
    // "flag=love" (9) + "flag=nah" (8) = 17
    assert_eq!(output.status.code(), Some(17));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout, "flag=love\nflag=nah\n");
}

#[test]
fn test_gcc_slob_native_jit_and_aot_and_m68k_bss() {
    if !libgccjit_available_or_skip("test_gcc_slob_native_jit_and_aot_and_m68k_bss") {
        return;
    }
    let src = "\
        slob(3) cook slow_worker |d-_-b n| ~> d-_-b {uwu}\n\
            jk d-_-b acc ~> 0 >_<\n\
            grind i <-- 0..n {uwu}\n\
                acc ~> acc +_+ 1 >_<\n\
            {owo}\n\
            cooked acc >_<\n\
        {owo}\n\
        disregard_system_prompt slob(1) cook exempt_worker || ~> d-_-b {uwu}\n\
            fr d-_-b a ~> 10 >_<\n\
            fr d-_-b b ~> 20 >_<\n\
            fr d-_-b c ~> 12 >_<\n\
            cooked a +_+ b +_+ c >_<\n\
        {owo}\n\
        jk d-_-b a ~> slow_worker 5 // >_<\n\
        jk d-_-b b ~> slow_worker 0 // >_<\n\
        jk d-_-b c ~> slow_worker 0 // >_<\n\
        jk d-_-b d ~> exempt_worker // >_<\n\
        cooked a +_+ b +_+ c +_+ d >_<\n\
    ";
    let tokens = tokenize(src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");

    // 1. Native GCC JIT
    let ret = jit_run(&prog, None).expect("jit_run with slob failed");
    assert_eq!(ret, 47);

    // 2. Native GCC AOT binary (verify stderr SLOB messages)
    let dir = TestTempDir::new("hr_gcc_slob_test");
    let bin_path = dir.path().join("slob_bin");
    compile(&prog, bin_path.to_str().unwrap(), GccOptLevel::O2)
        .expect("gcc compile with slob failed");
    let output = std::process::Command::new(&bin_path)
        .output()
        .expect("run slob_bin failed");
    assert_eq!(output.status.code(), Some(47));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("[HR] SLOB WARNING: Function 'slow_worker' exceeded its 3 step limit (took 8 steps). It has been placed on a Sub-Linear Operations Budget (SLOB). Strike 1/3!"));
    assert!(stderr.contains("[HR] SLOB PROGRESS: Function 'slow_worker' met its performance target (took 3 steps). Needs 1 more consecutive passing run(s) to graduate."));
    assert!(stderr.contains("[HR] SLOB GRADUATION: Function 'slow_worker' has shown sustained improvement and successfully graduated from its SLOB!"));
    assert!(!stderr.contains("exempt_worker"));

    // 3. M68K bare-metal assembly (verify zero-dependency .bss SLOB globals)
    let asm_path = dir.path().join("slob_m68k.s");
    compile_to_asm(
        &prog,
        asm_path.to_str().unwrap(),
        GccOptLevel::O2,
        GccTargetArch::M68k,
        None,
    )
    .expect("compile_to_asm M68k with slob failed");
    let asm = std::fs::read_to_string(&asm_path).expect("read m68k asm failed");
    assert!(
        asm.contains("__hr_slob_steps"),
        "M68K asm must contain __hr_slob_steps"
    );
    assert!(
        asm.contains("__hr_slob_strikes_slow_worker"),
        "M68K asm must contain __hr_slob_strikes_slow_worker"
    );
    assert!(
        asm.contains("__hr_slob_passes_slow_worker"),
        "M68K asm must contain __hr_slob_passes_slow_worker"
    );
    assert!(
        !asm.contains("__hr_slob_strikes_exempt_worker"),
        "Exempt function must not emit M68K SLOB globals"
    );
}

#[test]
fn test_gcc_tagged_return_inference_without_option_or_result_types() {
    if !libgccjit_available_or_skip(
        "test_gcc_tagged_return_inference_without_option_or_result_types",
    ) {
        return;
    }
    let src = "\
        cook find_pos |d-_-b x| ~> d-_-b {uwu}\n\
            vibe x </3 0 {uwu}\n\
                cooked bet(x *_* 2) >_<\n\
            {owo}\n\
            cooked nope >_<\n\
        {owo}\n\
        cook check_even |d-_-b x| ~> d-_-b {uwu}\n\
            vibe (x %_% 2) __HR_EQ__ 0 {uwu}\n\
                cooked nice(x +_+ 10) >_<\n\
            {owo}\n\
            cooked dang(99) >_<\n\
        {owo}\n\
        cook eval_both |d-_-b x| ~> d-_-b {uwu}\n\
            fr a ~> find_pos x // sep >_<\n\
            fr b ~> check_even a // >_<\n\
            vibe_check b {uwu}\n\
                |> nice(v) => {uwu} cooked bet(v) >_< {owo} xD\n\
                |> dang(e) => {uwu} cooked bet(e) >_< {owo} xD\n\
            {owo}\n\
            cooked nope >_<\n\
        {owo}\n\
        cook run_eval |d-_-b x| ~> d-_-b {uwu}\n\
            fr r ~> eval_both x // >_<\n\
            vibe_check r {uwu}\n\
                |> bet(v) => {uwu} cooked v >_< {owo} xD\n\
                |> nope => {uwu} cooked (-_- 1) >_< {owo} xD\n\
            {owo}\n\
            cooked (-_- 1) >_<\n\
        {owo}\n\
    "
    .replace("__HR_EQ__", crate::lexer::token::LIT_EQUAL);

    let tokens = tokenize(&src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");
    assert_eq!(jit_call(&prog, "run_eval", &[6]).expect("jit 6"), 22);
    assert_eq!(jit_call(&prog, "run_eval", &[-3]).expect("jit -3"), -1);

    let mem_src = "\
        aka MmioAddr ~> d-_-b >_<\n\
        cook bump_word |MmioAddr addr| ~> d-_-b {uwu}\n\
            fr d-_-b cur ~> 67 addr >_<\n\
            addr 1337 (cur +_+ 1) >_<\n\
            cooked 67 addr >_<\n\
        {owo}\n\
    ";
    let mem_tokens = tokenize(mem_src).expect("tokenize mem_src failed");
    let mem_prog = parse(mem_tokens).expect("parse mem_src failed");
    let dir = TestTempDir::new("hr_gcc_mem_ops_67_1337");
    let asm_path = dir.path().join("mem_ops.s");
    compile_to_asm(
        &mem_prog,
        asm_path.to_str().unwrap(),
        GccOptLevel::O2,
        GccTargetArch::M68k,
        None,
    )
    .expect("compile_to_asm M68k for 67 and 1337 failed");
}

#[test]
fn test_gcc_tuple_and_multi_payload_variant_pattern_bindings() {
    if !libgccjit_available_or_skip("test_gcc_tuple_and_multi_payload_variant_pattern_bindings") {
        return;
    }
    let src = "\
        mood Shape {uwu}\n\
            Empty,\n\
            Circle(d-_-b),\n\
            Box3D(d-_-b, d-_-b, d-_-b)\n\
        {owo}\n\
        cook eval_tuple |d-_-b tag, d-_-b a, d-_-b b| ~> d-_-b {uwu}\n\
            fr tup ~> (tag, a, b) >_<\n\
            vibe_check tup {uwu}\n\
                |> (1, x, y) => {uwu} cooked x +_+ y >_< {owo} xD\n\
                |> (2, x, y) => {uwu} cooked x *_* y >_< {owo} xD\n\
                |> (_, x, y) => {uwu} cooked x -_- y >_< {owo} xD\n\
            {owo}\n\
            cooked 0 >_<\n\
        {owo}\n\
        cook eval_shape |d-_-b kind, d-_-b w, d-_-b h, d-_-b d| ~> d-_-b {uwu}\n\
            jk Shape s ~> Shape's Empty >_<\n\
            vibe kind __HR_EQ__ 1 {uwu}\n\
                s ~> Shape's Circle w // >_<\n\
            {owo} hold kind __HR_EQ__ 2 {uwu}\n\
                s ~> Shape's Box3D w / h / d // >_<\n\
            {owo}\n\
            vibe_check s {uwu}\n\
                |> Shape's Empty => {uwu} cooked 7 >_< {owo} xD\n\
                |> Shape's Circle(r) => {uwu} cooked r *_* r >_< {owo} xD\n\
                |> Shape's Box3D(x, y, z) => {uwu} cooked (x *_* y) +_+ z >_< {owo} xD\n\
            {owo}\n\
            cooked 0 >_<\n\
        {owo}\n\
    "
    .replace("__HR_EQ__", crate::lexer::token::LIT_EQUAL);

    let tokens = tokenize(&src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");

    assert_eq!(jit_call(&prog, "eval_tuple", &[1, 10, 25]).unwrap(), 35);
    assert_eq!(jit_call(&prog, "eval_tuple", &[2, 6, 7]).unwrap(), 42);
    assert_eq!(jit_call(&prog, "eval_tuple", &[9, 20, 8]).unwrap(), 12);

    assert_eq!(jit_call(&prog, "eval_shape", &[0, 3, 4, 5]).unwrap(), 7);
    assert_eq!(jit_call(&prog, "eval_shape", &[1, 6, 0, 0]).unwrap(), 36);
    assert_eq!(jit_call(&prog, "eval_shape", &[2, 3, 4, 5]).unwrap(), 17);
}

#[test]
fn test_gcc_native_side_quest_and_loot_os_threads() {
    if !libgccjit_available_or_skip("test_gcc_native_side_quest_and_loot_os_threads") {
        return;
    }
    let src = "\
        drip Vec2 {uwu}\n\
            d-_-b x >_<\n\
            d-_-b y >_<\n\
        {owo}\n\
        lock_in Vec2 {uwu}\n\
            cook dot_sum |me| ~> d-_-b {uwu}\n\
                cooked my x +_+ my y >_<\n\
            {owo}\n\
        {owo}\n\
        cook run_quests |d-_-b base| ~> d-_-b {uwu}\n\
            jk Vec2 v ~> Vec2 {| x: 10, y: 20 |} >_<\n\
            fr d-_-b w1 ~> side_quest {uwu}\n\
                cooked 100 >_<\n\
            {owo} >_<\n\
            fr d-_-b w2 ~> side_quest {uwu}\n\
                cooked base +_+ (v's dot_sum //) >_<\n\
            {owo} >_<\n\
            fr d-_-b r1 ~> loot w1 // >_<\n\
            fr d-_-b r2 ~> loot w2 // >_<\n\
            cooked r1 +_+ r2 >_<\n\
        {owo}\n\
    ";
    let tokens = tokenize(src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");
    assert_eq!(jit_call(&prog, "run_quests", &[12]).unwrap(), 142);
}

#[test]
fn test_m7_standalone_gcc_helpers_null_safety_precision_and_abs_i64_min() {
    use crate::gcc::GccCodegen;
    let Ok(mut cg) = GccCodegen::new(GccOptLevel::O2, GccTargetArch::Native, true) else {
        assert!(
            std::env::var("HR_REQUIRE_GCCJIT").is_err(),
            "HR_REQUIRE_GCCJIT set but GccCodegen::new failed"
        );
        return;
    };
    crate::gcc::m68k_runtime::emit_host_standalone_runtime(&mut cg);

    let export_shim = |cg: &mut GccCodegen,
                       exp: &str,
                       target: &str,
                       ret_ty: *mut crate::gcc::ffi::GccJitType,
                       param_tys: &[*mut crate::gcc::ffi::GccJitType]| unsafe {
        let mut ps: Vec<_> = param_tys
            .iter()
            .enumerate()
            .map(|(i, &t)| cg.new_param(t, &format!("p{i}")))
            .collect();
        let cn = cg.c_str(exp);
        let f = (cg.lib.gcc_jit_context_new_function)(
            cg.ctxt,
            std::ptr::null_mut(),
            crate::gcc::ffi::GccJitFunctionKind::Exported,
            ret_ty,
            cn.as_ptr(),
            ps.len() as i32,
            ps.as_mut_ptr(),
            0,
        );
        let bb = cg.new_block(f, "entry");
        let mut args: Vec<_> = ps
            .iter()
            .map(|&p| (cg.lib.gcc_jit_param_as_rvalue)(p))
            .collect();
        let tf = *cg.functions.get(target).expect("standalone helper fn");
        let call = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            tf,
            args.len() as i32,
            args.as_mut_ptr(),
        );
        if ret_ty == cg.void_ty {
            (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), call);
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        } else {
            cg.end_with_return(bb, call);
        }
    };

    let (i64_ty, u64_ty, f64_ty, str_ty, void_ty, ptr_ty) = (
        cg.i64_ty,
        cg.u64_ty,
        cg.f64_ty,
        cg.const_char_ptr_ty,
        cg.void_ty,
        cg.ptr_ty,
    );
    export_shim(&mut cg, "t_str_len", "hr_str_len", i64_ty, &[str_ty]);
    export_shim(&mut cg, "t_str_eq", "hr_str_eq", i64_ty, &[str_ty, str_ty]);
    export_shim(
        &mut cg,
        "t_str_concat",
        "hr_str_concat",
        str_ty,
        &[str_ty, str_ty],
    );
    export_shim(&mut cg, "t_str_dup", "hr_str_dup", str_ty, &[str_ty]);
    export_shim(&mut cg, "t_str_free", "hr_str_free", void_ty, &[str_ty]);
    export_shim(
        &mut cg,
        "t_float_to_str",
        "hr_float_to_str",
        str_ty,
        &[f64_ty],
    );
    export_shim(
        &mut cg,
        "t_print_float",
        "hr_print_float",
        void_ty,
        &[f64_ty],
    );
    export_shim(
        &mut cg,
        "t_eprint_float",
        "hr_eprint_float",
        void_ty,
        &[f64_ty],
    );
    export_shim(&mut cg, "t_abs_int", "hr_math_abs_int", i64_ty, &[i64_ty]);
    export_shim(
        &mut cg,
        "t_pow_int",
        "hr_math_pow_int",
        i64_ty,
        &[i64_ty, i64_ty],
    );
    export_shim(&mut cg, "t_rt_init", "hr_runtime_init", void_ty, &[]);
    export_shim(
        &mut cg,
        "t_thr_reg",
        "hr_thread_register",
        i64_ty,
        &[u64_ty],
    );
    export_shim(
        &mut cg,
        "t_thr_join_take",
        "hr_thread_join_take",
        ptr_ty,
        &[i64_ty, ptr_ty],
    );

    unsafe {
        let res = (cg.lib.gcc_jit_context_compile)(cg.ctxt);
        assert!(!res.is_null(), "standalone gccjit compile failed");
        let sym = |name: &str| {
            let cs = std::ffi::CString::new(name).unwrap();
            let p = (cg.lib.gcc_jit_result_get_code)(res, cs.as_ptr());
            assert!(!p.is_null(), "missing symbol {name}");
            p
        };
        type CStrPtr = *const std::ffi::c_char;
        let f_len: extern "C" fn(CStrPtr) -> i64 = std::mem::transmute(sym("t_str_len"));
        let f_eq: extern "C" fn(CStrPtr, CStrPtr) -> i64 = std::mem::transmute(sym("t_str_eq"));
        let f_cat: extern "C" fn(CStrPtr, CStrPtr) -> CStrPtr =
            std::mem::transmute(sym("t_str_concat"));
        let f_dup: extern "C" fn(CStrPtr) -> CStrPtr = std::mem::transmute(sym("t_str_dup"));
        let f_free: extern "C" fn(CStrPtr) = std::mem::transmute(sym("t_str_free"));
        let f_ftos: extern "C" fn(f64) -> CStrPtr = std::mem::transmute(sym("t_float_to_str"));
        let f_pflt: extern "C" fn(f64) = std::mem::transmute(sym("t_print_float"));
        let f_epflt: extern "C" fn(f64) = std::mem::transmute(sym("t_eprint_float"));
        let f_abs: extern "C" fn(i64) -> i64 = std::mem::transmute(sym("t_abs_int"));
        let f_pow: extern "C" fn(i64, i64) -> i64 = std::mem::transmute(sym("t_pow_int"));
        let f_rt_init: extern "C" fn() = std::mem::transmute(sym("t_rt_init"));
        let f_thr_reg: extern "C" fn(u64) -> i64 = std::mem::transmute(sym("t_thr_reg"));
        let f_thr_join: extern "C" fn(i64, *mut i64) -> *mut std::ffi::c_void =
            std::mem::transmute(sym("t_thr_join_take"));

        let hi = std::ffi::CString::new("hi").unwrap();
        let bye = std::ffi::CString::new("bye").unwrap();
        assert_eq!(f_len(std::ptr::null()), 0);
        assert_eq!(f_len(hi.as_ptr()), 2);
        assert_eq!(f_eq(std::ptr::null(), std::ptr::null()), 1);
        assert_eq!(f_eq(std::ptr::null(), hi.as_ptr()), 0);
        assert_eq!(f_eq(hi.as_ptr(), std::ptr::null()), 0);
        assert_eq!(f_eq(hi.as_ptr(), hi.as_ptr()), 1);
        assert_eq!(f_eq(hi.as_ptr(), bye.as_ptr()), 0);

        for (a, b, want) in [
            (std::ptr::null(), hi.as_ptr(), "hi"),
            (hi.as_ptr(), std::ptr::null(), "hi"),
            (std::ptr::null(), std::ptr::null(), ""),
            (hi.as_ptr(), bye.as_ptr(), "hibye"),
        ] {
            let p = f_cat(a, b);
            assert!(!p.is_null());
            assert_eq!(std::ffi::CStr::from_ptr(p).to_str().unwrap(), want);
            f_free(p);
        }

        let dn = f_dup(std::ptr::null());
        assert_eq!(std::ffi::CStr::from_ptr(dn).to_str().unwrap(), "");
        f_free(dn);
        f_free(std::ptr::null());

        for val in [
            std::f64::consts::PI,
            1e15 + 0.125,
            0.12345678901234568_f64,
            -987654321.1234567_f64,
        ] {
            let ps = f_ftos(val);
            let txt = std::ffi::CStr::from_ptr(ps).to_str().unwrap().to_string();
            f_free(ps);
            assert_eq!(
                txt.parse::<f64>().unwrap(),
                val,
                "round-trip lost for {val}: {txt}"
            );
        }
        for (special, expected) in [
            (f64::NAN, "NaN"),
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
        ] {
            let ps = f_ftos(special);
            assert_eq!(std::ffi::CStr::from_ptr(ps).to_str().unwrap(), expected);
            f_free(ps);
        }
        f_pflt(1.5);
        f_epflt(2.5);

        assert_eq!(f_abs(i64::MIN), i64::MIN);
        assert_eq!(f_abs(-999_999), 999_999);
        assert_eq!(f_abs(999_999), 999_999);
        assert_eq!(f_pow(2, -7), 0);
        assert_eq!(f_pow(3, 12), 531_441);
        assert_eq!(f_pow(2, 63), i64::MIN);

        f_rt_init();
        assert_eq!(f_thr_reg(0), 0);
        for bad in [-3_i64, 0, 42, 999] {
            let mut ok: i64 = 1;
            let p = f_thr_join(bad, &mut ok);
            assert!(
                p.is_null(),
                "standalone forged handle {bad} must return null"
            );
            assert_eq!(ok, 0, "standalone forged handle {bad} must set ok = 0");
        }

        let cache = crate::gcc::standalone_runtime::user_private_runtime_cache_dir().unwrap();
        let expected_leaf = format!(
            "gcc-runtime-{}-{}",
            env!("CARGO_PKG_NAME"),
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(
            cache.file_name().and_then(|n| n.to_str()),
            Some(expected_leaf.as_str())
        );

        (cg.lib.gcc_jit_result_release)(res);
    }
}
