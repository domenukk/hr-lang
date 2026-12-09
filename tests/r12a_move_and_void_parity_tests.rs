//! Round-12A soundness and 5-tier parity regression tests:
//! - `[BLOCKER-1]`: Single-consumption move/ghosting enforcement on `Task[T]` and `Crashout`/linear-cap
//!   wrappers (`Option[Guard]`, `Result[Guard, E]`, `mood` enums wrapping `Guard`/`Task`, `(d-_-b, Guard)`,
//!   rvalue `bet(g)`/`nice(g)`/`(1, g)`, `sep`, and `vibe_check` destructuring) across both `consent`
//!   and `borrow_checker`.
//! - `[BLOCKER-2]`: Monomorphization and 5-tier execution parity on `Task[[REDACTED]]` (`await_any` on
//!   void tasks -> `"[REDACTED]"`) and `[REDACTED]` call arguments (`id_val (make_void //) //`),
//!   without breaking `unwrap_or nope / {{fallback}} //` type-hole upgrading or `lowkey` kwargs defaults.

#[cfg(feature = "codegen")]
mod common;

#[cfg(feature = "codegen")]
use hr_lang::{borrow_checker, consent, lexer::tokenize, parser::parse, types};

#[cfg(feature = "codegen")]
fn assert_rejected_by_both_consent_and_borrow(label: &str, src: &str) {
    let prog = parse(tokenize(src).expect("lex")).expect("parse");
    types::check(&prog).unwrap_or_else(|e| panic!("{label}: unexpected type error: {e:#?}"));
    assert!(
        consent::check_consent(&prog).is_err(),
        "{label}: consent::check_consent must reject double consumption:\n{src}"
    );
    assert!(
        borrow_checker::check_program(&prog).is_err(),
        "{label}: borrow_checker::check_program must reject double consumption:\n{src}"
    );
}

#[cfg(feature = "codegen")]
fn assert_five_tier_parity(src: &str, expected: &[&str]) {
    let prog = parse(tokenize(src).expect("lex")).expect("parse");
    types::check(&prog).expect("typecheck");
    consent::check_consent(&prog).expect("consent check");
    borrow_checker::check_program(&prog).expect("borrow check");

    let tmp = tempfile::tempdir().expect("tempdir");
    let src_file = tmp.path().join("r12a_parity.hr");
    std::fs::write(&src_file, src).expect("write source");
    let llvm_bin = tmp.path().join("r12a_llvm");
    let gcc_bin = tmp.path().join("r12a_gcc");
    let hr_bin = common::hr_binary();

    let check_out = std::process::Command::new(&hr_bin)
        .args(["check", src_file.to_str().unwrap()])
        .output()
        .expect("hr-lang check");
    assert!(
        check_out.status.success(),
        "hr-lang check failed: {}",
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
                "HR_REQUIRE_GCCJIT set but libgccjit failed: {err:?}"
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
        .expect("run llvm");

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
            "{tier} failed ({:?}): stderr={}",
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
            .expect("run gcc");
        assert!(
            g_out.status.success(),
            "GCC AOT (-O2) failed ({:?}): stderr={}",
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
#[test]
fn test_r12_blocker1_single_consumption_task_and_crashout_wrappers() {
    // 1. Generic `await_any[T]` consuming `Task[T]` twice.
    assert_rejected_by_both_consent_and_borrow(
        "double await_any on Task[$_$]",
        r#"
cook await_any[T] |Task[T] t| ~> T {uwu}
    cooked loot t // >_<
{owo}
fr h ~> side_quest {uwu} cooked ({{once_}} o_o {{only}}) >_< {owo} >_<
fr a ~> await_any h // >_<
fr b ~> await_any h // >_<
ngl (a o_o b) >_<
"#,
    );

    // 2. Concrete `consume_task` consuming `Task[$_$]` twice.
    assert_rejected_by_both_consent_and_borrow(
        "double concrete consume_task",
        r#"
cook consume_task |Task[$_$] t| ~> $_$ {uwu}
    cooked loot t // >_<
{owo}
fr Task[$_$] h ~> side_quest {uwu} cooked {{hi}} >_< {owo} >_<
ngl (consume_task h //) >_<
ngl (consume_task h //) >_<
"#,
    );

    let guard_preamble = r#"
drip Guard {uwu} d-_-b id >_< {owo}
aura Crashout {uwu} cook on_crashout |me| >_< {owo}
lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu} ngl ({{drop:}} o_o (my id ~~~> $_$)) >_< {owo}
{owo}
cook unwrap_or[T] |Option[T] o, T def| ~> T {uwu}
    cooked (vibe_check o {uwu}
        |> bet(v) => v >_< xD
        |> nope => def >_< xD
    {owo}) >_<
{owo}
"#;

    // 3. Double `unwrap_or` on `Option[Guard]`.
    assert_rejected_by_both_consent_and_borrow(
        "double unwrap_or on Option[Guard]",
        &format!(
            "{guard_preamble}
fr Option[Guard] og1 ~> bet(Guard {{| id: 81 |}}) >_<
fr Guard g1 ~> unwrap_or og1 / (Guard {{| id: 82 |}}) // >_<
fr Guard g2 ~> unwrap_or og1 / (Guard {{| id: 83 |}}) // >_<
ngl (g1's id +_+ g2's id) >_<
"
        ),
    );

    // 4. Double rvalue `bet(g)` wrapping the same `Guard`.
    assert_rejected_by_both_consent_and_borrow(
        "double rvalue bet(g)",
        &format!(
            "{guard_preamble}
fr Guard g ~> Guard {{| id: 95 |}} >_<
fr Guard g1 ~> unwrap_or (bet(g)) / (Guard {{| id: 96 |}}) // >_<
fr Guard g2 ~> unwrap_or (bet(g)) / (Guard {{| id: 97 |}}) // >_<
ngl (g1's id +_+ g2's id) >_<
"
        ),
    );

    // 5. Double `Result[Guard, $_$]` consumption.
    assert_rejected_by_both_consent_and_borrow(
        "double Result[Guard, $_$] consumption",
        &format!(
            "{guard_preamble}
cook unwrap_res |Result[Guard, $_$] r| ~> d-_-b {{uwu}}
    vibe_check r {{uwu}}
        |> nice(g) => cooked g's id >_< xD
        |> dang(_) => cooked 0 >_< xD
    {{owo}}
{{owo}}
fr Result[Guard, $_$] rg ~> nice(Guard {{| id: 61 |}}) >_<
ngl (unwrap_res rg //) >_<
ngl (unwrap_res rg //) >_<
"
        ),
    );

    // 6. Double `mood BoxG { Hold(Guard), Nil }` consumption + double `vibe_check` destructuring.
    assert_rejected_by_both_consent_and_borrow(
        "double mood BoxG consumption",
        &format!(
            "{guard_preamble}
mood BoxG {{uwu}}
    Hold(Guard) >_<
    Nil >_<
{{owo}}
cook take_box |BoxG b| ~> d-_-b {{uwu}}
    vibe_check b {{uwu}}
        |> Hold(g) => cooked g's id >_< xD
        |> Nil => cooked 0 >_< xD
    {{owo}}
{{owo}}
fr BoxG bg ~> Hold (Guard {{| id: 71 |}}) // >_<
ngl (take_box bg //) >_<
ngl (take_box bg //) >_<
"
        ),
    );

    assert_rejected_by_both_consent_and_borrow(
        "double vibe_check destructuring on Option[Guard]",
        &format!(
            "{guard_preamble}
fr Option[Guard] og_val ~> bet(Guard {{| id: 505 |}}) >_<
vibe_check og_val {{uwu}}
    |> bet(v) => ngl v's id >_< xD
    |> nope => ngl 0 >_< xD
{{owo}}
vibe_check og_val {{uwu}}
    |> bet(v2) => ngl v2's id >_< xD
    |> nope => ngl 0 >_< xD
{{owo}}
"
        ),
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_r12_blocker2_void_task_monomorphization_and_void_kwargs_5tier_parity() {
    let src = r#"
cook await_any[T] |Task[T] t| ~> T {uwu}
    cooked loot t // >_<
{owo}

cook id_val[T] |T x| ~> T {uwu}
    cooked x >_<
{owo}

cook make_void || {uwu}
    ngl {{made_void}} >_<
{owo}

cook unwrap_or[T] |Option[T] o, T def| ~> T {uwu}
    cooked (vibe_check o {uwu}
        |> bet(v) => v >_< xD
        |> nope => def >_< xD
    {owo}) >_<
{owo}

cook kw_demo |d-_-b a lowkey 10, d-_-b b lowkey 20| ~> d-_-b {uwu}
    cooked (a *_* 100 +_+ b) >_<
{owo}

fr tv1 ~> side_quest {uwu}
    ngl {{side_effect_1}} >_<
{owo} >_<
fr v1 ~> await_any tv1 // >_<
ngl v1 >_<

fr tv2 ~> side_quest {uwu}
    fr d-_-b _unused ~> 1 >_<
{owo} >_<
ngl (await_any tv2 //) >_<

ngl (id_val (make_void //) //) >_<
ngl (unwrap_or nope / ({{upgraded_}} o_o {{ok}}) //) >_<
ngl (kw_demo 7 b //) >_<
"#;

    assert_five_tier_parity(
        src,
        &[
            "side_effect_1",
            "[REDACTED]",
            "[REDACTED]",
            "made_void",
            "[REDACTED]",
            "upgraded_ok",
            "1007",
        ],
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_r13_projected_moves_and_single_use_closures_rejected_in_both_checkers() {
    let guard_preamble = r#"
drip Guard {uwu} d-_-b id >_< {owo}
aura Crashout {uwu} cook on_crashout |me| >_< {owo}
lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu} ngl ({{drop:}} o_o (my id ~~~> $_$)) >_< {owo}
{owo}
cook unwrap_or[T] |Option[T] o, T def| ~> T {uwu}
    cooked (vibe_check o {uwu}
        |> bet(v) => v >_< xD
        |> nope => def >_< xD
    {owo}) >_<
{owo}
"#;

    // 1. Projected tuple move (`pair's 0`) of `Task[T]` twice.
    assert_rejected_by_both_consent_and_borrow(
        "double tuple projection loot (pair's 0)",
        r#"
fr t1 ~> side_quest {uwu} cooked 10 >_< {owo} >_<
fr t2 ~> side_quest {uwu} cooked 20 >_< {owo} >_<
fr pair ~> (t1, t2) >_<
fr a ~> loot (pair's 0) // >_<
fr b ~> loot (pair's 0) // >_<
ngl (a +_+ b) >_<
"#,
    );

    // 2. Projected struct field move (`h's g`) of `Guard` twice.
    assert_rejected_by_both_consent_and_borrow(
        "double struct field move (h's g)",
        &format!(
            "{guard_preamble}
drip Holder {{uwu}} Guard g >_< {{owo}}
fr Holder h ~> Holder {{| g: Guard {{| id: 11 |}} |}} >_<
fr Guard g1 ~> h's g >_<
fr Guard g2 ~> h's g >_<
ngl (g1's id +_+ g2's id) >_<
"
        ),
    );

    // 3. Indexed collection move (`gs@0`, `ogs@0`, `tasks@0`) rejected on first attempt.
    assert_rejected_by_both_consent_and_borrow(
        "indexed array move of Guard (gs@0)",
        &format!(
            "{guard_preamble}
fr [Guard] gs ~> [Guard {{| id: 21 |}}] >_<
fr Guard g1 ~> gs@0 >_<
ngl g1's id >_<
"
        ),
    );
    assert_rejected_by_both_consent_and_borrow(
        "indexed array move of Option[Guard] (ogs@0)",
        &format!(
            "{guard_preamble}
fr [Option[Guard]] ogs ~> [bet(Guard {{| id: 22 |}})] >_<
fr Guard g1 ~> unwrap_or (ogs@0) / (Guard {{| id: 23 |}}) // >_<
ngl g1's id >_<
"
        ),
    );
    assert_rejected_by_both_consent_and_borrow(
        "indexed array move of Task (tasks@0)",
        r#"
fr t1 ~> side_quest {uwu} cooked 42 >_< {owo} >_<
fr tasks ~> [t1] >_<
ngl (loot (tasks@0) //) >_<
"#,
    );

    // 4. Move behind reference (`*rg`, `(&h)'s g`) rejected on first attempt.
    assert_rejected_by_both_consent_and_borrow(
        "move Guard behind reference (*rg)",
        &format!(
            "{guard_preamble}
fr Guard g ~> Guard {{| id: 31 |}} >_<
fr rg ~> &g >_<
fr Guard g2 ~> *rg >_<
ngl g2's id >_<
"
        ),
    );

    // 5. Closure moving outer `Task` (`\~/ || => loot t // /~\`) called twice.
    assert_rejected_by_both_consent_and_borrow(
        "double call of Task-consuming closure",
        r#"
fr t ~> side_quest {uwu} cooked 77 >_< {owo} >_<
fr consume_cl ~> \~/ || => loot t // /~\ >_<
fr a ~> consume_cl // >_<
fr b ~> consume_cl // >_<
ngl (a +_+ b) >_<
"#,
    );

    // 6. Closure moving outer `Option[Guard]` called twice.
    assert_rejected_by_both_consent_and_borrow(
        "double call of Option[Guard]-consuming closure",
        &format!(
            "{guard_preamble}
fr Option[Guard] og1 ~> bet(Guard {{| id: 41 |}}) >_<
fr grab_cl ~> \\~/ || => unwrap_or og1 / (Guard {{| id: 42 |}}) // /~\\ >_<
fr Guard g1 ~> grab_cl // >_<
fr Guard g2 ~> grab_cl // >_<
ngl (g1's id +_+ g2's id) >_<
"
        ),
    );

    // 7. Passing a single-use consuming closure to a higher-order function / `.map()`.
    assert_rejected_by_both_consent_and_borrow(
        "passing single-use closure to higher-order function",
        r#"
cook run_twice[F] |F f| ~> d-_-b {uwu}
    cooked ((f //) +_+ (f //)) >_<
{owo}
fr t ~> side_quest {uwu} cooked 9 >_< {owo} >_<
fr consume_cl ~> \~/ || => loot t // /~\ >_<
ngl (run_twice consume_cl //) >_<
"#,
    );
    assert_rejected_by_both_consent_and_borrow(
        "passing inline single-use closure to array map",
        r#"
fr t ~> side_quest {uwu} cooked 9 >_< {owo} >_<
fr [d-_-b] xs ~> [1, 2] >_<
fr [d-_-b] ys ~> xs' map \~/ |d-_-b x| => x +_+ (loot t //) /~\ // >_<
ngl ys >_<
"#,
    );

    // 8. `rebound` on `Guard`, `Task`, `Option[Guard]`, and single-use closures rejected by both.
    assert_rejected_by_both_consent_and_borrow(
        "rebound Guard",
        &format!(
            "{guard_preamble}
fr Guard g1 ~> Guard {{| id: 50 |}} >_<
fr Guard g2 ~> rebound g1 >_<
ngl (g1's id +_+ g2's id) >_<
"
        ),
    );
    assert_rejected_by_both_consent_and_borrow(
        "rebound Task",
        r#"
fr t1 ~> side_quest {uwu} cooked 51 >_< {owo} >_<
fr t2 ~> rebound t1 >_<
ngl ((loot t1 //) +_+ (loot t2 //)) >_<
"#,
    );
    assert_rejected_by_both_consent_and_borrow(
        "rebound Option[Guard]",
        &format!(
            "{guard_preamble}
fr Option[Guard] opt1 ~> bet(Guard {{| id: 52 |}}) >_<
fr Option[Guard] opt2 ~> rebound opt1 >_<
fr Guard g1 ~> unwrap_or opt1 / (Guard {{| id: 53 |}}) // >_<
fr Guard g2 ~> unwrap_or opt2 / (Guard {{| id: 54 |}}) // >_<
ngl (g1's id +_+ g2's id) >_<
"
        ),
    );
    assert_rejected_by_both_consent_and_borrow(
        "rebound single-use closure",
        r#"
fr t ~> side_quest {uwu} cooked 71 >_< {owo} >_<
fr c1 ~> \~/ || => loot t // /~\ >_<
fr c2 ~> rebound c1 >_<
ngl ((c1 //) +_+ (c2 //)) >_<
"#,
    );

    // 9. Block-body (`{uwu} cooked ... {owo}`) single-use closure called twice or passed to higher-order fn.
    assert_rejected_by_both_consent_and_borrow(
        "block-body single-use closure called twice",
        r#"
fr t ~> side_quest {uwu} cooked 75 >_< {owo} >_<
fr c1 ~> \~/ || => {uwu}
    cooked loot t // >_<
{owo} /~\ >_<
fr a ~> c1 // >_<
fr b ~> c1 // >_<
ngl (a +_+ b) >_<
"#,
    );
    assert_rejected_by_both_consent_and_borrow(
        "block-body single-use closure passed to run_twice",
        r#"
cook run_twice[F] |F f| ~> d-_-b {uwu}
    cooked ((f //) +_+ (f //)) >_<
{owo}
fr t ~> side_quest {uwu} cooked 76 >_< {owo} >_<
fr c1 ~> \~/ || => {uwu}
    cooked loot t // >_<
{owo} /~\ >_<
ngl (run_twice c1 //) >_<
"#,
    );

    // 10. `IfExpr` and `MatchExpr` escaping single-use closure rejected by both.
    assert_rejected_by_both_consent_and_borrow(
        "if_expr escaping single-use closure",
        r#"
fr t ~> side_quest {uwu} cooked 78 >_< {owo} >_<
fr c1 ~> \~/ || => loot t // /~\ >_<
fr c2 ~> vibe love {uwu} c1 >_< {owo} mid {uwu} \~/ || => 0 /~\ >_< {owo} >_<
ngl ((c2 //) +_+ (c2 //)) >_<
"#,
    );
    assert_rejected_by_both_consent_and_borrow(
        "match_expr escaping single-use closure",
        r#"
fr t ~> side_quest {uwu} cooked 79 >_< {owo} >_<
fr c1 ~> \~/ || => loot t // /~\ >_<
fr c2 ~> vibe_check 1 {uwu}
    |> 1 => c1 >_< xD
    |> _ => \~/ || => 0 /~\ >_< xD
{owo} >_<
ngl ((c2 //) +_+ (c2 //)) >_<
"#,
    );

    // 11. Moving single-use / Crashout / FnOnce closure inside `grind`, `doomscroll`, and `yolo` loops.
    assert_rejected_by_both_consent_and_borrow(
        "grind loop moving Task",
        r#"
fr t ~> side_quest {uwu} cooked 61 >_< {owo} >_<
grind i <-- 0..2 {uwu}
    ngl (loot t //) >_<
{owo}
"#,
    );
    assert_rejected_by_both_consent_and_borrow(
        "doomscroll loop calling single-use closure",
        r#"
fr t ~> side_quest {uwu} cooked 74 >_< {owo} >_<
fr c1 ~> \~/ || => loot t // /~\ >_<
jk d-_-b i ~> 0 >_<
doomscroll i <3 2 {uwu}
    ngl (c1 //) >_<
    i ~> i +_+ 1 >_<
{owo}
"#,
    );
    assert_rejected_by_both_consent_and_borrow(
        "yolo loop moving Guard",
        &format!(
            "{guard_preamble}
cook take_guard |Guard g| ~> d-_-b {{uwu}} cooked g's id >_< {{owo}}
fr Guard g ~> Guard {{| id: 62 |}} >_<
jk d-_-b i ~> 0 >_<
yolo {{uwu}}
    ngl (take_guard g //) >_<
    i ~> i +_+ 1 >_<
    vibe i </3 1 {{uwu}} dip >_< {{owo}}
{{owo}}
"
        ),
    );

    // 12. Moving out of Crashout-implementing struct/enum or `my g` receiver rejected by both.
    assert_rejected_by_both_consent_and_borrow(
        "move field out of Crashout struct",
        &format!(
            "{guard_preamble}
drip OuterHolder {{uwu}} Guard g >_< {{owo}}
lock_in OuterHolder's Crashout {{uwu}}
    cook on_crashout |me| {{uwu}} ngl {{{{outer_drop}}}} >_< {{owo}}
{{owo}}
fr OuterHolder oc ~> OuterHolder {{| g: Guard {{| id: 40 |}} |}} >_<
fr Guard g2 ~> oc's g >_<
ngl g2's id >_<
"
        ),
    );
    assert_rejected_by_both_consent_and_borrow(
        "move my field inside method",
        &format!(
            "{guard_preamble}
drip OuterHolder {{uwu}} Guard g >_< {{owo}}
lock_in OuterHolder's Crashout {{uwu}}
    cook on_crashout |me| {{uwu}}
        fr Guard stolen ~> my g >_<
        ngl stolen's id >_<
    {{owo}}
{{owo}}
"
        ),
    );
    assert_rejected_by_both_consent_and_borrow(
        "destructure Crashout enum",
        &format!(
            "{guard_preamble}
mood CrashBag {{uwu}}
    Hold(Guard) >_<
    Empty >_<
{{owo}}
lock_in CrashBag's Crashout {{uwu}}
    cook on_crashout |me| {{uwu}} ngl {{{{enum_drop}}}} >_< {{owo}}
{{owo}}
fr CrashBag cb ~> Hold (Guard {{| id: 42 |}}) // >_<
vibe_check cb {{uwu}}
    |> Hold(g) => ngl g's id >_< xD
    |> Empty => ngl 0 >_< xD
{{owo}}
"
        ),
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_r13_high2_top_level_discarded_struct_and_single_use_closure_exit_zero_parity() {
    let src = r#"
drip Guard {uwu} d-_-b id >_< {owo}
aura Crashout {uwu} cook on_crashout |me| >_< {owo}
lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu} ngl ({{drop:}} o_o (my id ~~~> $_$)) >_< {owo}
{owo}
cook make_guard |d-_-b id| ~> Guard {uwu}
    cooked Guard {| id: id |} >_<
{owo}

fr t ~> side_quest {uwu} cooked 55 >_< {owo} >_<
fr once_cl ~> \~/ || => loot t // /~\ >_<
ngl (once_cl //) >_<

make_guard 701 // >_<
ngl {{after_discard}} >_<
make_guard 702 // >_<
"#;

    assert_five_tier_parity(src, &["55", "drop:701", "after_discard", "drop:702"]);
}

#[cfg(feature = "codegen")]
#[test]
fn test_r15_block_tails_shadowing_og_moves_and_while_cond_rejected_in_both_checkers() {
    let guard_preamble = r#"
aura Crashout {uwu} cook on_crashout |me| >_< {owo}
drip Guard {uwu} d-_-b id >_< {owo}
lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu} ngl ({{drop:}} o_o (my id ~~~> $_$)) >_< {owo}
{owo}
cook take_guard |Guard g| ~> d-_-b {uwu} cooked g's id >_< {owo}
cook check_guard |Guard g| ~> vibes {uwu} cooked (g's id </3 0) >_< {owo}
"#;

    // 1. [R15-BLOCKER-1A] Block-closure implicit tail smuggling FnOnce closure.
    assert_rejected_by_both_consent_and_borrow(
        "block-closure implicit tail smuggling inner FnOnce closure",
        &format!(
            "{guard_preamble}
fr Guard g ~> Guard {{| id: 777 |}} >_<
fr make_once ~> \\~/ || => {{uwu}}
    fr inner_once ~> \\~/ || => take_guard g // /~\\ >_<
    inner_once >_<
{{owo}} /~\\ >_<
fr escaped ~> make_once // >_<
ngl ((escaped //) +_+ (escaped //)) >_<
"
        ),
    );

    // 2. [R15-BLOCKER-1B] Nested Stmt::If / Stmt::Match tails inside IfExpr moving behind ref / smuggling FnOnce.
    assert_rejected_by_both_consent_and_borrow(
        "nested Stmt::If inside IfExpr stealing *rg",
        &format!(
            "{guard_preamble}
fr Guard g ~> Guard {{| id: 1 |}} >_<
fr &Guard rg ~> &g >_<
fr Guard stolen ~> vibe love {{uwu}}
    vibe love {{uwu}} *rg >_< {{owo}} mid {{uwu}} *rg >_< {{owo}}
{{owo}} mid {{uwu}}
    vibe love {{uwu}} *rg >_< {{owo}} mid {{uwu}} *rg >_< {{owo}}
{{owo}} >_<
ngl (g's id +_+ stolen's id) >_<
"
        ),
    );

    // 3. [R15-BLOCKER-2] Lexical shadowing, one-sided branch reassignment, and block-expr inner_once.
    assert_rejected_by_both_consent_and_borrow(
        "lexical shadowing of FnOnce closure variable",
        &format!(
            "{guard_preamble}
fr Guard g ~> Guard {{| id: 952 |}} >_<
fr d-_-b k ~> 0 >_<
fr c ~> \\~/ || => take_guard g // /~\\ >_<
{{uwu}}
    fr c ~> \\~/ || => k /~\\ >_<
    ngl (c //) >_<
{{owo}}
ngl (c //) >_<
ngl (c //) >_<
"
        ),
    );
    assert_rejected_by_both_consent_and_borrow(
        "one-sided branch reassignment of FnOnce closure variable",
        &format!(
            "{guard_preamble}
fr Guard g ~> Guard {{| id: 953 |}} >_<
jk c ~> \\~/ || => take_guard g // /~\\ >_<
vibe nah {{uwu}}
    c ~> \\~/ || => 0 /~\\ >_<
{{owo}}
ngl (c //) >_<
ngl (c //) >_<
"
        ),
    );
    assert_rejected_by_both_consent_and_borrow(
        "unconditional block-expr returning inner_once called twice",
        &format!(
            "{guard_preamble}
fr Guard g ~> Guard {{| id: 954 |}} >_<
fr escaped ~> vibe love {{uwu}}
    fr inner_once ~> \\~/ || => take_guard g // /~\\ >_<
    inner_once >_<
{{owo}} >_<
ngl (escaped //) >_<
ngl (escaped //) >_<
"
        ),
    );

    // 4. [R15-HIGH-1] `og` (`ConstDecl`) moving Task / *rg / gs@0 rejected in both checkers.
    assert_rejected_by_both_consent_and_borrow(
        "og Task move followed by double loot",
        r#"
fr t1 ~> side_quest {uwu} cooked 10 >_< {owo} >_<
og Task[d-_-b] t2 ~> t1 >_<
ngl ((loot t1 //) +_+ (loot t2 //)) >_<
"#,
    );
    assert_rejected_by_both_consent_and_borrow(
        "og Guard move from *rg",
        &format!(
            "{guard_preamble}
fr Guard g ~> Guard {{| id: 602 |}} >_<
fr &Guard rg ~> &g >_<
og Guard stolen ~> *rg >_<
ngl stolen's id >_<
"
        ),
    );

    // 5. [R15-HIGH-2] IfExpr/MatchExpr branch-tail moves and doomscroll condition moves.
    assert_rejected_by_both_consent_and_borrow(
        "IfExpr branch-tail Guard move reused afterwards",
        &format!(
            "{guard_preamble}
fr Guard g ~> Guard {{| id: 701 |}} >_<
fr Guard g1 ~> vibe love {{uwu}} g >_< {{owo}} mid {{uwu}} g >_< {{owo}} >_<
fr Guard g2 ~> g >_<
ngl (g1's id +_+ g2's id) >_<
"
        ),
    );
    assert_rejected_by_both_consent_and_borrow(
        "doomscroll condition moving Guard",
        &format!(
            "{guard_preamble}
fr Guard g ~> Guard {{| id: 702 |}} >_<
doomscroll (check_guard g //) {{uwu}}
    ngl 1 >_<
{{owo}}
"
        ),
    );
    assert_rejected_by_both_consent_and_borrow(
        "doomscroll condition calling FnOnce closure",
        r#"
fr t ~> side_quest {uwu} cooked 1 >_< {owo} >_<
fr once_cl ~> \~/ || => (loot t //) </3 0 /~\ >_<
doomscroll (once_cl //) {uwu}
    ngl 1 >_<
{owo}
"#,
    );

    // 6. [R16-HIGH-1] Pre-shadow consumption of Task, Guard, and FnOnce closure (with yolo+dip).
    assert_rejected_by_both_consent_and_borrow(
        "pre-shadow loot of Task followed by inner shadow and second loot",
        r#"
cook main || {uwu}
    fr Task[d-_-b] t ~> side_quest {uwu} cooked 7 >_< {owo} >_<
    ngl (loot t //) >_<
    {uwu}
        fr d-_-b t ~> 0 >_<
        ngl t >_<
    {owo}
    ngl (loot t //) >_<
{owo}
"#,
    );
    assert_rejected_by_both_consent_and_borrow(
        "pre-shadow move of Guard followed by inner shadow and second move",
        &format!(
            "{guard_preamble}
cook main || {{uwu}}
    fr Guard g ~> Guard {{| id: 1 |}} >_<
    ngl (take_guard g //) >_<
    {{uwu}}
        fr Guard g ~> Guard {{| id: 2 |}} >_<
        ngl g's id >_<
    {{owo}}
    ngl (take_guard g //) >_<
{{owo}}
"
        ),
    );
    assert_rejected_by_both_consent_and_borrow(
        "pre-shadow call of FnOnce closure across yolo+dip shadow and second call",
        &format!(
            "{guard_preamble}
cook main || {{uwu}}
    fr Guard g ~> Guard {{| id: 1 |}} >_<
    fr d-_-b k ~> 0 >_<
    fr c ~> \\~/ || => take_guard g // /~\\ >_<
    ngl (c //) >_<
    yolo {{uwu}}
        fr c ~> \\~/ || => k /~\\ >_<
        ngl (c //) >_<
        dip >_<
    {{owo}}
    ngl (c //) >_<
{{owo}}
"
        ),
    );

    // 7. [R17-MEDIUM-1] Shadowed dangling ref return and shadowed ref-capturing closure in thread::spawn / side_quest.
    assert_rejected_by_both_consent_and_borrow(
        "returning shadowed dangling local reference",
        r#"
cook dangle |&d-_-b ok| ~> &d-_-b {uwu}
    fr d-_-b r ~> 0 >_<
    {uwu}
        fr d-_-b local ~> 42 >_<
        fr &d-_-b r ~> &local >_<
        cooked r >_<
    {owo}
    cooked ok >_<
{owo}
"#,
    );
    assert_rejected_by_both_consent_and_borrow(
        "thread::spawn with shadowed ref-capturing closure",
        r#"
cook main || {uwu}
    fr d-_-b c ~> 0 >_<
    fr d-_-b x ~> 42 >_<
    fr &d-_-b r ~> &x >_<
    {uwu}
        fr c ~> \~/ || => *r /~\ >_<
        thread's spawn c // >_<
    {owo}
    ngl c >_<
{owo}
"#,
    );
    assert_rejected_by_both_consent_and_borrow(
        "side_quest invoking shadowed ref-capturing closure",
        r#"
cook main || {uwu}
    fr d-_-b c ~> 0 >_<
    fr d-_-b x ~> 42 >_<
    fr &d-_-b r ~> &x >_<
    {uwu}
        fr c ~> \~/ || => *r /~\ >_<
        fr h ~> side_quest {uwu}
            cooked (c //) >_<
        {owo} >_<
        ngl (loot h //) >_<
    {owo}
    ngl c >_<
{owo}
"#,
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_r15_top_level_block_once_closure_and_og_const_move_5tier_parity() {
    let src = r#"
aura Crashout {uwu} cook on_crashout |me| >_< {owo}
drip Guard {uwu} d-_-b id >_< {owo}
lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu} ngl ({{drop:}} o_o (my id ~~~> $_$)) >_< {owo}
{owo}
cook take_guard |Guard g| ~> d-_-b {uwu} cooked g's id >_< {owo}

{uwu}
    fr Guard g_called ~> Guard {| id: 401 |} >_<
    fr consume_once ~> \~/ || => take_guard g_called // /~\ >_<
    ngl (consume_once //) >_<

    fr Guard g_uncalled ~> Guard {| id: 402 |} >_<
    fr _never_called ~> \~/ || => take_guard g_uncalled // /~\ >_<
    ngl {{after_top_block}} >_<
{owo}

cook test_og_and_block_once || {uwu}
    fr Guard g1 ~> Guard {| id: 601 |} >_<
    og Guard g2 ~> g1 >_<
    ngl g2's id >_<

    fr Guard g3 ~> Guard {| id: 603 |} >_<
    fr once_c ~> vibe love {uwu}
        \~/ || => take_guard g3 // /~\ >_<
    {owo} >_<
    ngl (once_c //) >_<
{owo}
test_og_and_block_once // >_<
"#;

    assert_five_tier_parity(
        src,
        &[
            "drop:401",
            "401",
            "after_top_block",
            "drop:402",
            "601",
            "drop:603",
            "603",
            "drop:601",
        ],
    );

    // [R16-MEDIUM-1] Valid lexical shadowing of Guard and FnOnce closures across blocks, loops, and closures.
    let shadow_ok_src = r#"
aura Crashout {uwu} cook on_crashout |me| >_< {owo}
drip Guard {uwu} d-_-b id >_< {owo}
lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu} ngl ({{drop:}} o_o (my id ~~~> $_$)) >_< {owo}
{owo}
cook take_guard |Guard g| ~> d-_-b {uwu} cooked g's id >_< {owo}

cook main || {uwu}
    fr Guard g1 ~> Guard {| id: 801 |} >_<
    fr Guard g2 ~> Guard {| id: 802 |} >_<
    fr c ~> \~/ || => take_guard g1 // /~\ >_<
    ngl (c //) >_<
    {uwu}
        fr c ~> \~/ || => take_guard g2 // /~\ >_<
        ngl (c //) >_<
    {owo}

    fr Guard g ~> Guard {| id: 803 |} >_<
    {uwu}
        fr Guard g ~> Guard {| id: 804 |} >_<
        ngl (take_guard g //) >_<
    {owo}
    grind i <-- 0..2 {uwu}
        fr Guard g ~> Guard {| id: 810 +_+ i |} >_<
        ngl (take_guard g //) >_<
    {owo}
    fr make_local ~> \~/ |d-_-b n| => {uwu}
        fr Guard g ~> Guard {| id: n |} >_<
        cooked (take_guard g //) >_<
    {owo} /~\ >_<
    ngl (make_local 820 //) >_<
    ngl (make_local 821 //) >_<
    ngl g's id >_<
{owo}
main // >_<
"#;

    assert_five_tier_parity(
        shadow_ok_src,
        &[
            "drop:801", "801", "drop:802", "802", "drop:804", "804", "drop:810", "810", "drop:811",
            "811", "drop:820", "820", "drop:821", "821", "803", "drop:803",
        ],
    );
}
