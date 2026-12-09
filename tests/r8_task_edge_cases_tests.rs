//! Round-8 5-tier parity and soundness regression tests for `Task[T]` / `side_quest` / `loot`:
//! - `[BLOCKER-1]`: Single-consumption `Task[T]` move/ghosting on `loot` in `consent` & `borrow_checker`
//! - `[BLOCKER-2]`: Non-trailing loops/branches/matches/blocks never hijack `side_quest` return inference;
//!   trailing exhaustive `vibe`/`mid`, `vibe_check`, and `{uwu}..{owo}` return values cleanly
//! - `[BLOCKER-3]`: Monomorphizer `Expr::SideQuest` & `Expr::Loot` inference (`cook await_any[T]`)
//! - `[HIGH-1]`: Discarded `Stmt::ExprStmt` (`loot hg //`, `make_guard //`) runs `on_crashout` immediately
//! - `[MEDIUM-1]`: `HrType::Void` (`[REDACTED]`) printing parity across all 5 tiers
//! - `[MEDIUM-2]`: Thread registry handle table prevents `pthread_join` UB on forged/double `loot`
//!   and rejects `d-_-b` -> `Task[$_$]` / `Task[Packet]` type forgery

#[cfg(feature = "codegen")]
mod common;

#[cfg(feature = "codegen")]
use hr_lang::{borrow_checker, consent, lexer::tokenize, parser::parse, types};

#[cfg(feature = "codegen")]
fn assert_five_tier_parity(src: &str, expected: &[&str]) {
    let prog = parse(tokenize(src).expect("lex")).expect("parse");
    types::check(&prog).expect("typecheck");
    consent::check_consent(&prog).expect("consent check");
    borrow_checker::check_program(&prog).expect("borrow check");

    let tmp = tempfile::tempdir().expect("tempdir");
    let src_file = tmp.path().join("r8_parity_case.hr");
    std::fs::write(&src_file, src).expect("write parity source");
    let llvm_bin = tmp.path().join("r8_llvm_bin");
    let gcc_bin = tmp.path().join("r8_gcc_bin");
    let hr_bin = common::hr_binary();

    let check_out = std::process::Command::new(&hr_bin)
        .args(["check", src_file.to_str().unwrap()])
        .output()
        .expect("hr-lang check");
    assert!(
        check_out.status.success(),
        "hr-lang check failed: stderr={}",
        String::from_utf8_lossy(&check_out.stderr)
    );

    hr_lang::codegen::compile(
        &prog,
        llvm_bin.to_str().unwrap(),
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
            gcc_bin.to_str().unwrap(),
            hr_lang::gcc::GccOptLevel::O2,
        )
        .expect("GCC AOT compile");
    }

    let s_arg = src_file.to_str().unwrap();
    let run_cli = |args: &[&str]| {
        std::process::Command::new(&hr_bin)
            .args(args)
            .output()
            .expect("hr-lang cli")
    };
    let llvm_out = std::process::Command::new(&llvm_bin)
        .output()
        .expect("run llvm_bin");

    for (tier, out) in [
        ("interpreter (run)", run_cli(&["run", s_arg])),
        (
            "adaptive JIT (run --jit)",
            run_cli(&["run", "--jit", s_arg]),
        ),
        ("LLVM MCJIT (jit)", run_cli(&["jit", s_arg])),
        ("LLVM AOT (-O2)", llvm_out),
    ] {
        assert!(
            out.status.success(),
            "{tier} failed (status {:?}): stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        let lines: Vec<&str> = std::str::from_utf8(&out.stdout)
            .unwrap()
            .lines()
            .map(str::trim_end)
            .collect();
        assert_eq!(lines, expected, "{tier} parity mismatch");
    }

    if has_gccjit {
        let g_out = std::process::Command::new(&gcc_bin)
            .output()
            .expect("run gcc_bin");
        assert!(
            g_out.status.success(),
            "GCC AOT (-O2) failed (status {:?}): stderr={}",
            g_out.status,
            String::from_utf8_lossy(&g_out.stderr)
        );
        let gcc_lines: Vec<&str> = std::str::from_utf8(&g_out.stdout)
            .unwrap()
            .lines()
            .map(str::trim_end)
            .collect();
        assert_eq!(gcc_lines, expected, "GCC AOT (-O2) parity mismatch");
    }
}

#[cfg(feature = "codegen")]
fn assert_runtime_invalid_handle_fails_cleanly(src: &str) {
    let prog = parse(tokenize(src).expect("lex")).expect("parse");
    let tmp = tempfile::tempdir().expect("tempdir");
    let src_file = tmp.path().join("r8_invalid_handle.hr");
    std::fs::write(&src_file, src).expect("write source");
    let llvm_bin = tmp.path().join("r8_inv_llvm_bin");
    let gcc_bin = tmp.path().join("r8_inv_gcc_bin");
    let hr_bin = common::hr_binary();

    hr_lang::codegen::compile(
        &prog,
        llvm_bin.to_str().unwrap(),
        hr_lang::codegen::OptLevel::O2,
    )
    .expect("LLVM AOT compile");

    let has_gccjit = match hr_lang::gcc::ffi::LibGccJit::get() {
        Ok(_) => true,
        Err(err) => {
            eprintln!("skipping GCC AOT in r8 task test: {err:?}");
            false
        }
    };
    if has_gccjit {
        hr_lang::gcc::compile(
            &prog,
            gcc_bin.to_str().unwrap(),
            hr_lang::gcc::GccOptLevel::O2,
        )
        .expect("GCC AOT compile");
    }

    let s_arg = src_file.to_str().unwrap();
    let run_cli = |args: &[&str]| {
        std::process::Command::new(&hr_bin)
            .args(args)
            .output()
            .expect("hr-lang cli")
    };
    let llvm_out = std::process::Command::new(&llvm_bin)
        .output()
        .expect("run llvm_bin");

    let mut cases = vec![
        ("interpreter (run)", run_cli(&["run", s_arg])),
        ("LLVM MCJIT (jit)", run_cli(&["jit", s_arg])),
        ("LLVM AOT (-O2)", llvm_out),
    ];
    if has_gccjit {
        cases.push((
            "GCC AOT (-O2)",
            std::process::Command::new(&gcc_bin)
                .output()
                .expect("run gcc_bin"),
        ));
    }

    for (tier, out) in cases {
        assert!(
            !out.status.success(),
            "{tier} unexpectedly succeeded on invalid/forged handle!"
        );
        // Must exit cleanly with an error code (NOT SIGSEGV / signal termination!).
        assert!(
            out.status.code().is_some(),
            "{tier} died from a signal ({:?}) instead of exiting cleanly! stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[cfg(feature = "codegen")]
#[test]
fn test_r8_double_loot_non_trailing_loop_monomorphize_discard_and_void_parity() {
    // 1. Static soundness: double `loot` on `Task[T]` rejected by BOTH consent & borrow_checker.
    let double_loot_src = r#"
fr h ~> side_quest {uwu}
    cooked 42 >_<
{owo} >_<
fr a ~> loot h // >_<
fr b ~> loot h // >_<
ngl (a +_+ b) >_<
"#;
    let dl_prog = parse(tokenize(double_loot_src).expect("lex")).expect("parse");
    types::check(&dl_prog).expect("double loot should typecheck");
    assert!(
        consent::check_consent(&dl_prog).is_err(),
        "consent checker must reject double loot on Task[T]"
    );
    assert!(
        borrow_checker::check_program(&dl_prog).is_err(),
        "borrow checker must reject double loot on Task[T]"
    );

    // 2. Static soundness: forged `d-_-b` cannot satisfy `Task[$_$]` or `Task[Packet]`.
    let forged_str_task_src = r#"
cook take_str |Task[$_$] t| ~> $_$ {uwu}
    cooked loot t // >_<
{owo}
ngl (take_str 42 //) >_<
"#;
    let forged_str_prog = parse(tokenize(forged_str_task_src).expect("lex")).expect("parse");
    assert!(
        types::check(&forged_str_prog).is_err(),
        "typechecker must reject passing d-_-b 42 to Task[$_$]"
    );

    let forged_pkt_task_src = r#"
mood Packet {uwu}
    Pair(d-_-b, $_$) >_<
    Empty >_<
{owo}
cook take_pkt |Task[Packet] t| ~> Packet {uwu}
    cooked loot t // >_<
{owo}
fr p ~> take_pkt 42 // >_<
vibe_check p {uwu}
    |> Pair(n, _) => ngl n >_< xD
    |> Empty => ngl 0 >_< xD
{owo}
"#;
    let forged_pkt_prog = parse(tokenize(forged_pkt_task_src).expect("lex")).expect("parse");
    assert!(
        types::check(&forged_pkt_prog).is_err(),
        "typechecker must reject passing d-_-b 42 to Task[Packet]"
    );

    // 3. Runtime safety (`[MEDIUM-2]`): forged `loot 42 //` and legacy `d-_-b` double-loot fail
    //    cleanly with non-zero exit code (ZERO SIGSEGV / pthread_join UB) across tiers.
    assert_runtime_invalid_handle_fails_cleanly(
        r#"
fr d-_-b forged ~> 42 >_<
ngl (loot forged //) >_<
"#,
    );
    assert_runtime_invalid_handle_fails_cleanly(
        r#"
fr d-_-b legacy_h ~> side_quest {uwu}
    cooked 7 >_<
{owo} >_<
fr d-_-b first ~> loot legacy_h // >_<
ngl first >_<
fr d-_-b second ~> loot legacy_h // >_<
ngl second >_<
"#,
    );

    // 4. Full 5-tier parity covering `[BLOCKER-2]`, `[BLOCKER-3]`, `[HIGH-1]`, `[MEDIUM-1]`.
    let parity_src = r#"
mood Packet {uwu}
    Pair(d-_-b, $_$) >_<
    Empty >_<
{owo}

drip Guard {uwu}
    d-_-b id >_<
{owo}

aura Crashout {uwu}
    cook on_crashout |me| >_<
{owo}

lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu}
        ngl ({{drop:}} o_o (my id ~~~> $_$)) >_<
    {owo}
{owo}

aka StrTask ~> Task[$_$] >_<

cook await_any[T] |Task[T] t| ~> T {uwu}
    cooked loot t // >_<
{owo}

cook make_guard |d-_-b id| ~> Guard {uwu}
    cooked Guard {| id: id |} >_<
{owo}

cook spawn_guard_task |d-_-b id| ~> Task[Guard] {uwu}
    cooked (side_quest {uwu}
        fr Guard g ~> Guard {| id: id |} >_<
        ngl ({{work:}} o_o (g's id ~~~> $_$)) >_<
        cooked g >_<
    {owo}) >_<
{owo}

cook spawn_alias_str || ~> StrTask {uwu}
    cooked (side_quest {uwu}
        cooked {{alias_}} o_o {{mono}} >_<
    {owo}) >_<
{owo}

fr $_$ seed ~> {{hi}} >_<
fr h_loop_pkt ~> side_quest {uwu}
    grind i <-- 0..2 {uwu}
        seed's to_upper // >_<
    {owo}
    vibe love {uwu}
        {{ignored_branch_str}} >_<
    {owo}
    {uwu}
        {{ignored_block_str}} >_<
    {owo}
    cooked Pair 42 / {{ok_pkt}} // >_<
{owo} >_<
fr lp ~> loot h_loop_pkt // >_<
vibe_check lp {uwu}
    |> Pair(n, s) => ngl ((n ~~~> $_$) o_o {{:}} o_o s) >_< xD
    |> Empty => ngl {{empty}} >_< xD
{owo}

fr vibes cond_t ~> love >_<
fr vibes cond_f ~> nah >_<
fr h_if_t ~> side_quest {uwu}
    vibe cond_t {uwu}
        ({{yes_}} o_o {{branch}}) >_<
    {owo} mid {uwu}
        ({{no_}} o_o {{branch}}) >_<
    {owo}
{owo} >_<
fr h_if_f ~> side_quest {uwu}
    vibe cond_f {uwu}
        ({{yes_}} o_o {{branch}}) >_<
    {owo} mid {uwu}
        ({{no_}} o_o {{branch}}) >_<
    {owo}
{owo} >_<
ngl ((loot h_if_t //) o_o {{|}} o_o (loot h_if_f //)) >_<

fr d-_-b sel ~> 2 >_<
fr h_match_tail ~> side_quest {uwu}
    vibe_check sel {uwu}
        |> 1 => ({{m_}} o_o {{one}}) >_< xD
        |> _ => ({{m_}} o_o {{other}}) >_< xD
    {owo}
{owo} >_<
ngl (loot h_match_tail //) >_<

fr h_blk_tail ~> side_quest {uwu}
    {uwu}
        fr $_$ tmp ~> {{blk_}} o_o {{ok}} >_<
        tmp >_<
    {owo}
{owo} >_<
ngl (loot h_blk_tail //) >_<

fr hs_mono ~> side_quest {uwu} cooked {{mono_}} o_o {{str}} >_< {owo} >_<
fr s_mono ~> await_any hs_mono // >_<
ngl s_mono >_<

fr h_alias_s ~> spawn_alias_str // >_<
fr s_alias_mono ~> await_any h_alias_s // >_<
ngl s_alias_mono >_<

fr hp_mono ~> side_quest {uwu} cooked Pair 9 / {{mpkt}} // >_< {owo} >_<
fr p_mono ~> await_any hp_mono // >_<
vibe_check p_mono {uwu}
    |> Pair(n, s) => ngl ((n ~~~> $_$) o_o {{:}} o_o s) >_< xD
    |> Empty => ngl {{empty}} >_< xD
{owo}

fr hi_mono ~> side_quest {uwu} cooked 123 >_< {owo} >_<
fr i_mono ~> await_any hi_mono // >_<
ngl i_mono >_<

fr hf_mono ~> side_quest {uwu} cooked -_- 0.0 >_< {owo} >_<
fr f_mono ~> await_any hf_mono // >_<
ngl f_mono >_<

{uwu}
    fr hg ~> spawn_guard_task 33 // >_<
    loot hg // >_<
    ngl {{after_discard_loot}} >_<
{owo}

{uwu}
    make_guard 55 // >_<
    ngl {{after_discard_call}} >_<
{owo}

{uwu}
    fr Guard alive_g ~> Guard {| id: 88 |} >_<
    alive_g >_<
    ngl {{still_alive}} >_<
{owo}

{uwu}
    fr h_disc_s ~> side_quest {uwu} cooked {{drop_}} o_o {{me}} >_< {owo} >_<
    loot h_disc_s // >_<
    fr h_disc_p ~> side_quest {uwu} cooked Pair 1 / {{bye}} // >_< {owo} >_<
    loot h_disc_p // >_<
    ngl {{disc_ok}} >_<
{owo}

fr h_void1 ~> side_quest {uwu}
    ngl {{void_side_effect}} >_<
{owo} >_<
fr v_res ~> loot h_void1 // >_<
ngl v_res >_<

fr h_void2 ~> side_quest {uwu}
    fr d-_-b _unused ~> 1 >_<
{owo} >_<
ngl (loot h_void2 //) >_<
"#;
    let expected = [
        "42:ok_pkt",
        "yes_branch|no_branch",
        "m_other",
        "blk_ok",
        "mono_str",
        "alias_mono",
        "9:mpkt",
        "123",
        "-0",
        "work:33",
        "drop:33",
        "after_discard_loot",
        "drop:55",
        "after_discard_call",
        "still_alive",
        "drop:88",
        "disc_ok",
        "void_side_effect",
        "[REDACTED]",
        "[REDACTED]",
    ];
    assert_five_tier_parity(parity_src, &expected);
}

#[cfg(feature = "codegen")]
#[test]
fn test_r9_match_expr_loot_uaf_crashout_single_drop_and_interp_discard_parity() {
    let src = r#"
mood Boxed {uwu}
    Tag(d-_-b) >_<
    Nil >_<
{owo}

drip Guard {uwu}
    d-_-b id >_<
{owo}

aura Crashout {uwu}
    cook on_crashout |me| >_<
{owo}

lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu}
        ngl ({{drop:}} o_o (my id ~~~> $_$)) >_<
    {owo}
{owo}

cook make_guard |d-_-b id| ~> Guard {uwu}
    cooked Guard {| id: id |} >_<
{owo}

cook spawn_str |$_$ suffix| ~> Task[$_$] {uwu}
    cooked (side_quest {uwu}
        cooked ({{match_}} o_o suffix) >_<
    {owo}) >_<
{owo}

cook void_fn || {uwu}
    make_guard 99 // >_<
{owo}

cook test_dyn_if |vibes cond, d-_-b k| {uwu}
    vibe cond {uwu}
        make_guard 61 // >_<
    {owo}
    ngl {{after_dyn_if}} >_<
    vibe_check k {uwu}
        |> 1 => make_guard 62 // >_< xD
        |> _ => ngl {{other}} >_< xD
    {owo}
    ngl {{after_dyn_match}} >_<
{owo}

{uwu}
    fr d-_-b sel2 ~> 2 >_<
    fr $_$ msg2 ~> vibe_check sel2 {uwu}
        |> 1 => ({{static_one}}) >_< xD
        |> _ => loot (spawn_str {{loot_uaf}} //) // >_< xD
    {owo} >_<
    ngl msg2 >_<
{owo}

{uwu}
    fr d-_-b sel1 ~> 1 >_<
    fr $_$ msg1 ~> vibe_check sel1 {uwu}
        |> 1 => ({{static_one}}) >_< xD
        |> _ => loot (spawn_str {{unused}} //) // >_< xD
    {owo} >_<
    ngl msg1 >_<
{owo}

{uwu}
    fr Boxed bx ~> Tag 7 // >_<
    fr $_$ vmsg ~> vibe_check bx {uwu}
        |> Tag(_) => loot (spawn_str {{variant_ok}} //) // >_< xD
        |> Nil => ({{nil}}) >_< xD
    {owo} >_<
    ngl vmsg >_<
{owo}

{uwu}
    fr d-_-b sel ~> 2 >_<
    fr Guard g ~> vibe_check sel {uwu}
        |> 1 => make_guard 10 // >_< xD
        |> _ => make_guard 20 // >_< xD
    {owo} >_<
    ngl ({{got:}} o_o (g's id ~~~> $_$)) >_<
{owo}

{uwu}
    fr Option[d-_-b] ov ~> bet(5) >_<
    fr Guard opt_g ~> vibe_check ov {uwu}
        |> bet(_) => make_guard 25 // >_< xD
        |> nope => make_guard 26 // >_< xD
    {owo} >_<
    ngl ({{opt_got:}} o_o (opt_g's id ~~~> $_$)) >_<
{owo}

ngl {{survived}} >_<

test_dyn_if love / 1 // >_<
void_fn // >_<
ngl {{after_void_fn}} >_<
"#;
    let expected = [
        "match_loot_uaf",
        "static_one",
        "match_variant_ok",
        "got:20",
        "drop:20",
        "opt_got:25",
        "drop:25",
        "survived",
        "drop:61",
        "after_dyn_if",
        "drop:62",
        "after_dyn_match",
        "drop:99",
        "after_void_fn",
    ];
    assert_five_tier_parity(src, &expected);
}

#[cfg(feature = "codegen")]
#[test]
fn test_r10_match_expr_pattern_bindings_and_ownership_5tier_parity() {
    let src = r#"
mood Packet {uwu}
    Pair(d-_-b, $_$) >_<
    Empty >_<
{owo}

mood Msg {uwu}
    Left($_$) >_<
    Right($_$) >_<
{owo}

cook make_opt |vibes some_flag| ~> Option[$_$] {uwu}
    vibe some_flag {uwu}
        cooked bet({{rval_}} o_o {{opt}}) >_<
    {owo}
    cooked nope >_<
{owo}

cook make_msg |vibes left_flag| ~> Msg {uwu}
    vibe left_flag {uwu}
        cooked Left ({{rval_}} o_o {{left}}) // >_<
    {owo}
    cooked Right ({{rval_}} o_o {{right}}) // >_<
{owo}

cook unwrap_or[T] |Option[T] o, T def| ~> T {uwu}
    cooked (vibe_check o {uwu}
        |> bet(v) => v >_< xD
        |> nope => def >_< xD
    {owo}) >_<
{owo}

{uwu}
    fr Option[$_$] opt_s ~> bet({{opt_}} o_o {{val}}) >_<
    fr $_$ a1 ~> vibe_check opt_s {uwu}
        |> bet(s) => s >_< xD
        |> nope => {{fallback}} >_< xD
    {owo} >_<
    fr $_$ a2 ~> vibe_check opt_s {uwu}
        |> bet(s) => s >_< xD
        |> nope => {{fallback}} >_< xD
    {owo} >_<
    ngl (a1 o_o {{|}} o_o a2) >_<

    fr Option[$_$] opt_n ~> nope >_<
    fr $_$ an ~> vibe_check opt_n {uwu}
        |> bet(s) => s >_< xD
        |> nope => {{fallback}} >_< xD
    {owo} >_<
    ngl an >_<

    fr $_$ rv1 ~> vibe_check (make_opt love //) {uwu}
        |> bet(s) => s >_< xD
        |> nope => {{none_rv}} >_< xD
    {owo} >_<
    fr $_$ rv2 ~> vibe_check (make_opt nah //) {uwu}
        |> bet(s) => s >_< xD
        |> nope => {{none_rv}} >_< xD
    {owo} >_<
    ngl (rv1 o_o {{|}} o_o rv2) >_<
{owo}

{uwu}
    fr Result[$_$, $_$] r_ok ~> nice({{res_}} o_o {{ok}}) >_<
    fr r1 ~> vibe_check r_ok {uwu}
        |> nice(s) => s >_< xD
        |> dang(e) => e >_< xD
    {owo} >_<
    fr Result[$_$, $_$] r_err ~> dang({{res_}} o_o {{err}}) >_<
    fr r2 ~> vibe_check r_err {uwu}
        |> nice(s) => s >_< xD
        |> dang(e) => e >_< xD
    {owo} >_<
    ngl (r1 o_o {{|}} o_o r2) >_<
{owo}

{uwu}
    fr Packet p1 ~> Pair 42 / ({{pkt_}} o_o {{ok}}) // >_<
    fr p_out ~> vibe_check p1 {uwu}
        |> Pair(n, s) => (n ~~~> $_$) o_o {{:}} o_o s >_< xD
        |> Empty => {{empty}} >_< xD
    {owo} >_<
    ngl p_out >_<
{owo}

{uwu}
    fr Msg m1 ~> Left ({{msg_}} o_o {{left}}) // >_<
    fr m_out1 ~> vibe_check m1 {uwu}
        |> Left(a) => a >_< xD
        |> Right(b) => b >_< xD
    {owo} >_<
    fr Msg m2 ~> Right ({{msg_}} o_o {{right}}) // >_<
    fr m_out2 ~> vibe_check m2 {uwu}
        |> Left(a) => a >_< xD
        |> Right(b) => b >_< xD
    {owo} >_<
    fr m_rv ~> vibe_check (make_msg love //) {uwu}
        |> Left(a) => a >_< xD
        |> Right(b) => b >_< xD
    {owo} >_<
    ngl (m_out1 o_o {{|}} o_o m_out2 o_o {{|}} o_o m_rv) >_<
{owo}

{uwu}
    fr (d-_-b, $_$) pair ~> (7, {{tup_}} o_o {{lbl}}) >_<
    fr t_fmt ~> vibe_check pair {uwu}
        |> (x, label) => (x ~~~> $_$) o_o {{:}} o_o label >_< xD
    {owo} >_<
    fr t_lbl ~> vibe_check pair {uwu}
        |> (_, label) => label >_< xD
    {owo} >_<
    ngl (t_fmt o_o {{|}} o_o t_lbl) >_<
{owo}

{uwu}
    fr Option[$_$] u_s1 ~> bet({{gen_}} o_o {{str}}) >_<
    fr Option[$_$] u_s2 ~> nope >_<
    fr $_$ us1 ~> unwrap_or u_s1 / {{def_s}} // >_<
    fr $_$ us2 ~> unwrap_or u_s2 / {{def_s}} // >_<
    ngl (us1 o_o {{|}} o_o us2) >_<

    fr Option[d-_-b] u_i1 ~> bet(91) >_<
    fr Option[d-_-b] u_i2 ~> nope >_<
    fr d-_-b ui1 ~> unwrap_or u_i1 / 5 // >_<
    fr d-_-b ui2 ~> unwrap_or u_i2 / 5 // >_<
    ngl ((ui1 ~~~> $_$) o_o {{|}} o_o (ui2 ~~~> $_$)) >_<
{owo}

ngl {{survived}} >_<
"#;
    let expected = [
        "opt_val|opt_val",
        "fallback",
        "rval_opt|none_rv",
        "res_ok|res_err",
        "42:pkt_ok",
        "msg_left|msg_right|rval_left",
        "7:tup_lbl|tup_lbl",
        "gen_str|def_s",
        "91|5",
        "survived",
    ];
    assert_five_tier_parity(src, &expected);
}

#[cfg(feature = "codegen")]
#[test]
fn test_r11_option_result_enum_boxing_and_crashout_conditional_move_5tier_parity() {
    let src = r#"
mood Packet {uwu}
    Pair(d-_-b, $_$) >_<
    Empty >_<
{owo}

drip Guard {uwu}
    d-_-b id >_<
{owo}

aura Crashout {uwu}
    cook on_crashout |me| >_<
{owo}

lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu}
        ngl ({{drop:}} o_o (my id ~~~> $_$)) >_<
    {owo}
{owo}

cook unwrap_or[T] |Option[T] o, T def| ~> T {uwu}
    cooked (vibe_check o {uwu}
        |> bet(v) => v >_< xD
        |> nope => def >_< xD
    {owo}) >_<
{owo}

cook pick_guard |vibes take_first, Guard a, Guard b| ~> Guard {uwu}
    cooked (vibe take_first {uwu}
        a >_<
    {owo} mid {uwu}
        b >_<
    {owo}) >_<
{owo}

cook show_pkt |Packet p| {uwu}
    vibe_check p {uwu}
        |> Pair(n, s) => ngl ((n ~~~> $_$) o_o {{:}} o_o s) >_< xD
        |> Empty => ngl {{empty}} >_< xD
    {owo}
{owo}

cook show_nested_opt |Option[Option[$_$]] oo| {uwu}
    vibe_check oo {uwu}
        |> bet(inner) => vibe_check inner {uwu}
            |> bet(s) => ngl ({{some_some:}} o_o s) >_< xD
            |> nope => ngl {{some_none}} >_< xD
        {owo} xD
        |> nope => ngl {{outer_none}} >_< xD
    {owo}
{owo}

cook try_opt_pkt |Option[Packet] op| ~> Option[Packet] {uwu}
    fr Packet p ~> op sep >_<
    cooked bet(p) >_<
{owo}

{uwu}
    fr Option[Packet] op1 ~> bet(Pair 77 / ({{gen_}} o_o {{pkt}}) //) >_<
    fr Option[Packet] op2 ~> nope >_<
    fr p_got1 ~> unwrap_or op1 / Empty // >_<
    fr p_got2 ~> unwrap_or op2 / Empty // >_<
    show_pkt p_got1 // >_<
    show_pkt p_got2 // >_<
    fr Option[Packet] op3 ~> try_opt_pkt (bet(Pair 33 / ({{try_}} o_o {{pkt}}) //)) // >_<
    fr p_try ~> unwrap_or op3 / Empty // >_<
    show_pkt p_try // >_<
{owo}

{uwu}
    fr [Packet] pkts ~> [Pair 55 / ({{arr_}} o_o {{pkt}}) //, Empty] >_<
    show_pkt (pkts@0) // >_<
    show_pkt (pkts@1) // >_<
    fr HashMap[$_$, Packet] pmap ~> {| {{k}}: Pair 44 / ({{map_}} o_o {{pkt}}) // |} >_<
    show_pkt (pmap@{{k}}) // >_<
{owo}

{uwu}
    fr Result[Packet, $_$] rp1 ~> nice(Pair 88 / ({{res_}} o_o {{pkt}}) //) >_<
    fr Result[Packet, $_$] rp2 ~> dang({{err_}} o_o {{pkt}}) >_<
    vibe_check rp1 {uwu}
        |> nice(p) => show_pkt p // >_< xD
        |> dang(e) => ngl e >_< xD
    {owo}
    vibe_check rp2 {uwu}
        |> nice(p) => show_pkt p // >_< xD
        |> dang(e) => ngl e >_< xD
    {owo}
{owo}

{uwu}
    fr (d-_-b, Packet) tp ~> (5, Pair 66 / ({{tup_}} o_o {{pkt}}) //) >_<
    fr $_$ tfmt ~> vibe_check tp {uwu}
        |> (k, pkt) => (k ~~~> $_$) o_o {{=}} o_o (vibe_check pkt {uwu}
            |> Pair(n, s) => (n ~~~> $_$) o_o {{:}} o_o s >_< xD
            |> Empty => {{empty}} >_< xD
        {owo}) >_< xD
    {owo} >_<
    ngl tfmt >_<
{owo}

{uwu}
    fr Option[$_$] inner_s ~> bet({{deep_}} o_o {{ok}}) >_<
    fr Option[$_$] inner_n ~> nope >_<
    fr Option[Option[$_$]] oo1 ~> bet(inner_s) >_<
    fr Option[Option[$_$]] oo2 ~> bet(inner_n) >_<
    fr Option[Option[$_$]] oo3 ~> nope >_<
    show_nested_opt oo1 // >_<
    show_nested_opt oo2 // >_<
    show_nested_opt oo3 // >_<
{owo}

{uwu}
    fr Option[Guard] og1 ~> bet(Guard {| id: 81 |}) >_<
    fr Guard g1 ~> unwrap_or og1 / (Guard {| id: 82 |}) // >_<
    ngl ({{g1:}} o_o (g1's id ~~~> $_$)) >_<
{owo}

{uwu}
    fr Option[Guard] og2 ~> nope >_<
    fr Guard g2 ~> unwrap_or og2 / (Guard {| id: 83 |}) // >_<
    ngl ({{g2:}} o_o (g2's id ~~~> $_$)) >_<
{owo}

{uwu}
    fr Guard p1 ~> pick_guard love / (Guard {| id: 91 |}) / (Guard {| id: 92 |}) // >_<
    ngl ({{p1:}} o_o (p1's id ~~~> $_$)) >_<
{owo}

{uwu}
    fr Guard p2 ~> pick_guard nah / (Guard {| id: 93 |}) / (Guard {| id: 94 |}) // >_<
    ngl ({{p2:}} o_o (p2's id ~~~> $_$)) >_<
{owo}

ngl {{r11_survived}} >_<
"#;
    let expected = [
        "77:gen_pkt",
        "empty",
        "33:try_pkt",
        "55:arr_pkt",
        "empty",
        "44:map_pkt",
        "88:res_pkt",
        "err_pkt",
        "5=66:tup_pkt",
        "some_some:deep_ok",
        "some_none",
        "outer_none",
        "drop:82",
        "g1:81",
        "drop:81",
        "g2:83",
        "drop:83",
        "drop:92",
        "p1:91",
        "drop:91",
        "drop:93",
        "p2:94",
        "drop:94",
        "r11_survived",
    ];
    assert_five_tier_parity(src, &expected);
}
