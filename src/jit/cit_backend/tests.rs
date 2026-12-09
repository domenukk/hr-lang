//! Differential & safety tests for the `cit` + Cranelift `0.138` MIR Tier-1 JIT backend.

use super::*;
use crate::{
    borrow_checker, consent,
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
    types,
};

fn parse_and_check(src: &str) -> Program {
    let tokens = tokenize(src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");
    types::check(&prog).expect("type check failed");
    consent::check_consent(&prog).expect("consent check failed");
    borrow_checker::check_program(&prog).expect("borrow check failed");
    prog
}

fn run_interp_output(prog: &Program) -> Vec<String> {
    let mut env = Env::new();
    interpret_with_env(prog, &mut env).expect("interpreter failed");
    env.get_output().to_vec()
}

fn run_cit_output(prog: &Program, mode: MirOverflowMode) -> HrResult<(i64, Vec<String>)> {
    let entry = resolve_program_entry_name(prog)
        .expect("entry resolution")
        .expect("expected executable entry");
    let compiled = compile_program_entry(prog, &entry, mode).expect("CIT compile failed");
    let depth = if mode == MirOverflowMode::Checked {
        DEFAULT_CHECKED_CALL_DEPTH_LIMIT
    } else {
        0
    };
    let (val, stdout, _stderr) = compiled.call_captured(&[], depth)?;
    Ok((val, stdout))
}

#[test]
fn cit_matches_interpreter_on_recursion_loops_floats_and_arrays() {
    let src = r#"
cook fib |d-_-b n| ~> d-_-b {uwu}
    vibe n <=3 1 {uwu}
        cooked n >_<
    {owo}
    cooked (fib (n -_- 1) //) +_+ (fib (n -_- 2) //) >_<
{owo}

cook is_even |d-_-b n| ~> vibes {uwu}
    vibe n =_= 0 {uwu} cooked love >_< {owo}
    cooked is_odd (n -_- 1) // >_<
{owo}

cook is_odd |d-_-b n| ~> vibes {uwu}
    vibe n =_= 0 {uwu} cooked nah >_< {owo}
    cooked is_even (n -_- 1) // >_<
{owo}

cook mutate_arr |&jk [d-_-b] xs| ~> d-_-b {uwu}
    yeet xs / 40 // >_<
    yeet xs / 50 // >_<
    xs@1 ~> xs@1 +_+ 100 >_<
    jk d-_-b popped ~> 0 -_- 1 >_<
    vibe_check (withdraw xs //) {uwu}
        |> bet(v) => popped ~> v >_< xD
        |> nope => popped ~> 0 -_- 1 >_< xD
    {owo}
    cooked (#xs *_* 1000) +_+ popped +_+ xs@1 >_<
{owo}

cook main || {uwu}
    ngl (fib 14 //) >_<
    ngl (is_even 12 //) >_<
    ngl (is_odd 12 //) >_<
    ngl ((0 -_- 7) /_/ 3) >_<
    ngl ((0 -_- 7) %_% 3) >_<
    jk d-__-b f ~> (2.5 *_* 4.0) +_+ 1.25 >_<
    ngl f >_<
    jk [d-_-b] a ~> [10, 20, 30] >_<
    fr [d-_-b] snap ~> rebound a >_<
    ngl (mutate_arr &jk a //) >_<
    ngl a >_<
    ngl snap >_<
{owo}
main // >_<
"#;
    let prog = parse_and_check(src);
    let expected = run_interp_output(&prog);
    let (_, got_wrap) =
        run_cit_output(&prog, MirOverflowMode::Wrapping).expect("wrapping run failed");
    let (_, got_chk) = run_cit_output(&prog, MirOverflowMode::Checked).expect("checked run failed");
    assert_eq!(got_wrap, expected);
    assert_eq!(got_chk, expected);
    #[cfg(target_os = "linux")]
    assert!(
        verify_zero_rwx_mappings().expect("rwx scan"),
        "CIT JIT must never leave RWX memory mappings"
    );
}

#[test]
fn cit_checked_mode_traps_overflow_shifts_and_recursion_while_wrapping_wraps() {
    let add_ovf_src = r#"
cook add1 |d-_-b x| ~> d-_-b {uwu}
    cooked x +_+ 1 >_<
{owo}
cook main || ~> d-_-b {uwu}
    fr d-_-b hi ~> (1 <<> 62) +_+ ((1 <<> 62) -_- 1) >_<
    cooked add1 hi // >_<
{owo}
main // >_<
"#;
    let prog = parse_and_check(add_ovf_src);
    let chk_err = run_cit_output(&prog, MirOverflowMode::Checked).expect_err("must trap overflow");
    assert!(
        chk_err[0].message.contains("overflow"),
        "unexpected checked error: {}",
        chk_err[0].message
    );
    let (wrapped, _) = run_cit_output(&prog, MirOverflowMode::Wrapping).expect("wrapping must ok");
    assert_eq!(wrapped, i64::MIN);

    let shift_src = r#"
cook sh |d-_-b a, d-_-b b| ~> d-_-b {uwu}
    cooked a <<> b >_<
{owo}
sh 1 / 64 // >_<
"#;
    let shift_prog = parse_and_check(shift_src);
    let sh_err =
        run_cit_output(&shift_prog, MirOverflowMode::Checked).expect_err("shift >= 64 must trap");
    assert!(sh_err[0].message.contains("Shift amount"));

    let rec_src = r#"
cook inf |d-_-b n| ~> d-_-b {uwu}
    cooked 1 +_+ (inf (n +_+ 1) //) >_<
{owo}
inf 0 // >_<
"#;
    let rec_prog = parse_and_check(rec_src);
    let rec_err = run_cit_output(&rec_prog, MirOverflowMode::Checked)
        .expect_err("unbounded recursion must trap in checked mode");
    assert!(rec_err[0].message.contains("Recursion limit"));
}

#[test]
fn cit_handles_mutable_globals_crashout_closures_and_oob_bounds() {
    let globals_crashout_src = r#"
jk d-_-b LOG ~> 0 >_<

drip Guard {uwu}
    d-_-b tag >_<
{owo}

lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu}
        LOG ~> (LOG *_* 10) +_+ (my tag) >_<
    {owo}
{owo}

cook run_scope || {uwu}
    fr g1 ~> Guard {| tag: 1 |} >_<
    fr g2 ~> Guard {| tag: 2 |} >_<
    grind i <-- 0..5 {uwu}
        fr g3 ~> Guard {| tag: 3 |} >_<
        vibe i =_= 1 {uwu}
            dip >_<
        {owo}
    {owo}
{owo}

cook main || {uwu}
    run_scope // >_<
    fr d-_-b bias ~> 7 >_<
    fr step ~> \~/ |d-_-b v| => (v *_* 3) -_- bias /~\ >_<
    ngl LOG >_<
    ngl (step (step 10 //) //) >_<
{owo}
main // >_<
"#;
    let prog = parse_and_check(globals_crashout_src);
    let expected = run_interp_output(&prog);
    let (_, got) = run_cit_output(&prog, MirOverflowMode::Wrapping).expect("run ok");
    assert_eq!(got, expected);

    let oob_src = r#"
cook pick |[d-_-b] xs, d-_-b idx| ~> d-_-b {uwu}
    cooked xs@idx >_<
{owo}
fr [d-_-b] xs ~> [10, 20, 30] >_<
ngl (pick xs / 5 //) >_<
"#;
    let oob_prog = parse_and_check(oob_src);
    let err = run_cit_output(&oob_prog, MirOverflowMode::Wrapping).expect_err("OOB must trap");
    assert!(err[0].message.contains("bounds"));
}

#[test]
fn cit_rejects_implicit_parameterized_main() {
    let src = r#"
drip Boxed {uwu}
    d-_-b val >_<
{owo}
cook main |&Boxed b| {uwu}
    ngl (b's val) >_<
{owo}
"#;
    let tokens = tokenize(src).expect("tokenize");
    let prog = parse(tokens).expect("parse");
    let err = resolve_program_entry_name(&prog).expect_err("parameterized main must fail closed");
    assert!(err.contains("parameter"));
}

#[test]
fn cit_str_append_aliasing_self_append_and_large_build() {
    let src = r#"
cook build_ret |d-_-b n| ~> $_$ {uwu}
    jk $_$ buf ~> {{}} >_<
    grind i <-- 0..n {uwu}
        buf ~> buf o_o {{ab}} >_<
    {owo}
    cooked buf >_<
{owo}

cook main || {uwu}
    ~//~ 1. Alias snapshot soundness: snap must stay "ab" after s appends "c".
    jk $_$ s ~> {{a}} >_<
    s ~> s o_o {{b}} >_<
    fr $_$ snap ~> rebound s >_<
    s ~> s o_o {{c}} >_<
    ngl snap >_<
    ngl s >_<

    ~//~ 2. Pushing a growable string into an array must freeze prior snapshots.
    jk $_$ acc ~> {{}} >_<
    jk [$_$] hist ~> [] >_<
    grind k <-- 0..4 {uwu}
        acc ~> acc o_o {{x}} >_<
        yeet hist / rebound acc // >_<
    {owo}
    ngl hist >_<

    ~//~ 3. Self-append doubling from literal and across growable reallocations.
    jk $_$ dbl ~> {{hi}} >_<
    grind j <-- 0..5 {uwu}
        dbl ~> dbl o_o dbl >_<
    {owo}
    ngl #dbl >_<
    ngl (dbl =_= ((build_ret 0 //) o_o dbl)) >_<

    ~//~ 4. Returned growable string aliased by caller + integer/bool to_str formatting.
    jk $_$ r ~> build_ret 10 // >_<
    fr $_$ r_snap ~> rebound r >_<
    r ~> r o_o {{!}} >_<
    ngl r_snap >_<
    ngl r >_<
    ngl ((0 -_- 9876543210) ~~~> $_$) >_<
    ngl (0 ~~~> $_$) >_<
    ngl (love ~~~> $_$) >_<
    ngl (nah ~~~> $_$) >_<

    ~//~ 5. Large 10k-iteration in-place string build (amortized O(N)).
    jk $_$ big ~> {{}} >_<
    grind n <-- 0..10000 {uwu}
        big ~> big o_o {{abcd}} >_<
    {owo}
    ngl #big >_<
{owo}
main // >_<
"#;
    let prog = parse_and_check(src);
    let expected = run_interp_output(&prog);
    let (_, got_wrap) =
        run_cit_output(&prog, MirOverflowMode::Wrapping).expect("wrapping str append failed");
    let (_, got_chk) =
        run_cit_output(&prog, MirOverflowMode::Checked).expect("checked str append failed");
    assert_eq!(got_wrap, expected);
    assert_eq!(got_chk, expected);
}

#[test]
fn cit_scalar_fast_tail_call_and_inline_sieve() {
    let scalar_src = r#"
cook mix_add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
    cooked (a *_* 3) +_+ b >_<
{owo}
"#;
    let scalar_prog = parse_and_check(scalar_src);
    let compiled_chk =
        compile_checked_hot_function(&scalar_prog, "mix_add").expect("compile mix_add failed");
    assert!(
        compiled_chk.is_pure_scalar_fast(),
        "pure scalar function must qualify for zero-alloc call_scalar_fast"
    );
    let ok_val = compiled_chk
        .call_scalar_fast(&[10, 12], DEFAULT_CHECKED_CALL_DEPTH_LIMIT)
        .expect("call_scalar_fast ok");
    assert_eq!(ok_val, 42);
    let ovf_err = compiled_chk
        .call_scalar_fast(&[i64::MAX, 1], DEFAULT_CHECKED_CALL_DEPTH_LIMIT)
        .expect_err("checked call_scalar_fast must trap overflow");
    assert!(ovf_err[0].message.contains("overflow"));

    // Deep mutual tail recursion (50,000 frames) verifies CallConv::Tail + return_call.
    let tail_src = r#"
cook is_even_deep |d-_-b n| ~> vibes {uwu}
    vibe n =_= 0 {uwu} cooked love >_< {owo}
    cooked is_odd_deep (n -_- 1) // >_<
{owo}

cook is_odd_deep |d-_-b n| ~> vibes {uwu}
    vibe n =_= 0 {uwu} cooked nah >_< {owo}
    cooked is_even_deep (n -_- 1) // >_<
{owo}

cook main || ~> d-_-b {uwu}
    vibe (is_even_deep 50000 //) {uwu}
        cooked 1 >_<
    {owo}
    cooked 0 >_<
{owo}
main // >_<
"#;
    let tail_prog = parse_and_check(tail_src);
    let (tail_val, _) =
        run_cit_output(&tail_prog, MirOverflowMode::Wrapping).expect("deep tail call failed");
    assert_eq!(tail_val, 1);

    // Sieve of Eratosthenes exercises inline array_push fast-path + alias-region bounds checks.
    let sieve_src = r#"
cook sieve_sum |d-_-b limit| ~> d-_-b {uwu}
    jk [d-_-b] prime ~> [] >_<
    grind i <-- 0..limit {uwu}
        yeet prime / 1 // >_<
    {owo}
    prime@0 ~> 0 >_<
    prime@1 ~> 0 >_<
    jk d-_-b p ~> 2 >_<
    doomscroll (p *_* p) <3 limit {uwu}
        vibe prime@p =_= 1 {uwu}
            jk d-_-b j ~> p *_* p >_<
            doomscroll j <3 limit {uwu}
                prime@j ~> 0 >_<
                j ~> j +_+ p >_<
            {owo}
        {owo}
        p ~> p +_+ 1 >_<
    {owo}
    jk d-_-b total ~> 0 >_<
    grind k <-- 2..limit {uwu}
        vibe prime@k =_= 1 {uwu}
            total ~> total +_+ k >_<
        {owo}
    {owo}
    cooked total >_<
{owo}
cook main || {uwu}
    ngl (sieve_sum 1000 //) >_<
{owo}
main // >_<
"#;
    let sieve_prog = parse_and_check(sieve_src);
    let expected_sieve = run_interp_output(&sieve_prog);
    let (_, got_wrap) =
        run_cit_output(&sieve_prog, MirOverflowMode::Wrapping).expect("sieve wrapping failed");
    let (_, got_chk) =
        run_cit_output(&sieve_prog, MirOverflowMode::Checked).expect("sieve checked failed");
    assert_eq!(got_wrap, expected_sieve);
    assert_eq!(got_chk, expected_sieve);
}
