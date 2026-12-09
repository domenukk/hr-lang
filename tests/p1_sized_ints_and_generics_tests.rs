//! End-to-end Gate R tests for fixed-width signed/unsigned integers (`i8`, `i16`, `i32`,
//! `u8`, `u16`, `u32`, `u64`, `usize`) and upgraded user-defined generics (`Box[T] {| ... |}`,
//! `fn[T] arg //`, and `lock_in[T] Type[T]'s Aura[U] where ...`).

use hr_lang::{
    borrow_checker, consent, formatter,
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
    types,
};

fn check_all(src: &str) -> Result<hr_lang::ast::Program, String> {
    let toks = tokenize(src).map_err(|e| format!("lex: {e:?}"))?;
    let prog = parse(toks).map_err(|e| format!("parse: {e:?}"))?;
    types::check(&prog).map_err(|e| format!("type: {e:?}"))?;
    consent::check_consent(&prog).map_err(|e| format!("consent: {e:?}"))?;
    borrow_checker::check_program(&prog).map_err(|e| format!("borrow: {e:?}"))?;
    Ok(prog)
}

fn run_interp(src: &str) -> Vec<String> {
    let prog = check_all(src).unwrap_or_else(|e| panic!("check_all failed:\n{e}\n\nsrc:\n{src}"));
    let mut env = Env::new();
    interpret_with_env(&prog, &mut env).expect("interpret failed");
    env.get_output().to_vec()
}

#[test]
fn test_sized_unsigned_integers_interpreter_semantics_and_formatting() {
    let src = r#"
cook add_u8 |u8 a, u8 b| ~> u8 {uwu}
    cooked a +_+ b >_<
{owo}

cook main || ~> d-_-b {uwu}
    fr u8 a ~> 200 >_<
    fr u8 b ~> 100 >_<
    fr u8 wrapped ~> add_u8 a / b // >_<
    ngl wrapped >_<
    ngl (a </3 b) >_<

    fr i8 neg_min ~> -_- 128 >_<
    ngl neg_min >_<
    fr u8 as_u8 ~> neg_min ~~~> u8 >_<
    ngl as_u8 >_<
    fr i8 back_i8 ~> (255 ~~~> u8) ~~~> i8 >_<
    ngl back_i8 >_<

    fr u16 wide ~> 0x1234 >_<
    fr u8 low ~> wide ~~~> u8 >_<
    ngl low >_<

    fr u64 max_u ~> 0xFFFF_FFFF_FFFF_FFFF >_<
    ngl max_u >_<
    ngl (max_u </3 1) >_<
    ngl (max_u /_/ 2) >_<
    ngl (max_u %_% 10) >_<
    fr u64 hi_bit ~> 0x8000_0000_0000_0000 >_<
    ngl (hi_bit <>> 1) >_<
    fr $_$ u_str ~> max_u ~~~> $_$ >_<
    ngl u_str >_<
    fr u64 reparsed ~> {{18446744073709551615}} ~~~> u64 >_<
    ngl (reparsed =_= max_u) >_<

    fr usize ptr_sz ~> 4096 >_<
    ngl (ptr_sz +_+ 512) >_<

    fr i16 s16 ~> -_- 32000 >_<
    fr i32 s32 ~> -_- 100000 >_<
    fr u32 u32v ~> 3000000000 >_<
    ngl s16 >_<
    ngl s32 >_<
    ngl u32v >_<
    cooked 0 >_<
{owo}

main // >_<
"#;
    let out = run_interp(src);
    assert_eq!(
        out,
        vec![
            "44",
            "love",
            "-128",
            "128",
            "-1",
            "52",
            "18446744073709551615",
            "love",
            "9223372036854775807",
            "5",
            "4611686018427387904",
            "18446744073709551615",
            "love",
            "4608",
            "-32000",
            "-100000",
            "3000000000",
        ]
    );

    let formatted = formatter::format_source(src);
    assert!(formatted.contains("u8"), "formatted must keep u8");
    assert!(formatted.contains("u64"), "formatted must keep u64");
    assert!(formatted.contains("usize"), "formatted must keep usize");
    assert_eq!(run_interp(&formatted), out);
}

#[test]
fn test_sized_integer_range_mixing_and_unsigned_negation_rejected() {
    let cases = [
        ("u8 overflow", "fr u8 x ~> 256 >_<"),
        ("u8 negative", "fr u8 x ~> -_- 1 >_<"),
        ("i8 positive overflow", "fr i8 x ~> 128 >_<"),
        ("i8 negative overflow", "fr i8 x ~> -_- 129 >_<"),
        ("u16 overflow", "fr u16 x ~> 70000 >_<"),
        (
            "mix u8 and u16",
            "fr u8 a ~> 1 >_<\nfr u16 b ~> 2 >_<\nfr u8 c ~> a +_+ b >_<",
        ),
        (
            "mix u32 and i64",
            "fr u32 a ~> 1 >_<\nfr d-_-b b ~> 2 >_<\nfr vibes r ~> a <3 b >_<",
        ),
        (
            "negate unsigned u32",
            "fr u32 a ~> 5 >_<\nfr u32 b ~> -_- a >_<",
        ),
        (
            "negate unsigned u64",
            "fr u64 a ~> 5 >_<\nfr u64 b ~> -_- a >_<",
        ),
        (
            "call arg u8 overflow",
            "cook f |u8 x| ~> u8 {uwu} cooked x >_< {owo}\nf 300 // >_<",
        ),
    ];
    for (label, src) in cases {
        let err = check_all(src).expect_err(&format!("case '{label}' must fail type checking"));
        assert!(
            err.contains("Type"),
            "case '{label}' should produce a Type error, got: {err}"
        );
    }
}

#[test]
fn test_sized_ints_have_plot_armor_copy_semantics() {
    let src = r#"
cook take_u32 |u32 v| ~> u32 {uwu}
    cooked v +_+ 1 >_<
{owo}
fr u32 x ~> 10 >_<
fr u32 a ~> take_u32 x // >_<
fr u32 b ~> take_u32 x // >_<
ngl (a +_+ b) >_<
"#;
    assert_eq!(run_interp(src), vec!["22"]);
}

#[test]
fn test_explicit_generic_struct_call_and_trait_impl_args() {
    let src = r#"
aura Showable {uwu}
    cook label |me| ~> $_$ >_<
{owo}

aura Mapper[Out] {uwu}
    cook map_out |me| ~> Out >_<
{owo}

drip Holder[T] {uwu}
    T val >_<
{owo}

drip Tag {uwu}
    u32 id >_<
{owo}

lock_in Tag's Showable {uwu}
    cook label |me| ~> $_$ {uwu}
        cooked my id ~~~> $_$ >_<
    {owo}
{owo}

lock_in[T] Holder[T]'s Mapper[u64] where T's aura: Showable {uwu}
    cook map_out |me| ~> u64 {uwu}
        cooked 99 >_<
    {owo}
{owo}

cook id_fn[T] |T x| ~> T {uwu}
    cooked x >_<
{owo}

fr h ~> Holder[u32] {| val: 42 |} >_<
ngl h's val >_<
fr v ~> id_fn[u16] 123 // >_<
ngl v >_<
"#;
    assert_eq!(run_interp(src), vec!["42", "123"]);

    let formatted = formatter::format_source(src);
    assert!(
        formatted.contains("Mapper[u64]"),
        "formatted impl must preserve generic trait type args:\n{formatted}"
    );
    assert!(
        formatted.contains("where T's aura: Showable"),
        "formatted impl must preserve where clause:\n{formatted}"
    );

    let bad_struct = r#"
drip Holder[T] {uwu}
    T val >_<
{owo}
fr h ~> Holder[u8] {| val: 300 |} >_<
"#;
    let err = check_all(bad_struct).expect_err("Holder[u8] {| val: 300 |} must fail range check");
    assert!(
        err.contains("out of range"),
        "expected out-of-range error, got: {err}"
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_sized_unsigned_integers_llvm_jit_parity() {
    let src = r#"
cook u64_ops || ~> d-_-b {uwu}
    fr u64 max_u ~> 0xFFFF_FFFF_FFFF_FFFF >_<
    fr u64 half ~> max_u /_/ 2 >_<
    fr u64 hi_raw ~> 0x8000_0000_0000_0000 >_<
    fr u64 shifted ~> hi_raw <>> 1 >_<
    vibe (max_u </3 1) &&> (half =_= 9223372036854775807) &&> (shifted =_= 4611686018427387904) {uwu}
        fr u8 a ~> 200 >_<
        fr u8 b ~> 100 >_<
        fr u8 wrap8 ~> a +_+ b >_<
        fr i8 signed8 ~> (255 ~~~> u8) ~~~> i8 >_<
        vibe (wrap8 =_= 44) &&> (signed8 =_= -_- 1) {uwu}
            cooked 777 >_<
        {owo}
    {owo}
    cooked 0 >_<
{owo}
"#;
    let prog = check_all(src).expect("check_all failed");
    let ret = hr_lang::codegen::jit_call(&prog, "u64_ops", &[]).expect("LLVM jit_call failed");
    assert_eq!(ret, 777);
}

#[test]
fn test_shift_i64_by_sized_int_preserves_64bit_lhs_and_sized_lhs_shifts() {
    let src = r#"
cook shift_check || ~> d-_-b {uwu}
    fr d-_-b shifted_l ~> 1000 <<> (2 ~~~> u8) >_<
    fr d-_-b shifted_r ~> 4000 <>> (2 ~~~> u8) >_<
    fr u8 one_u8 ~> 1 >_<
    fr u8 hi_u8 ~> one_u8 <<> 7 >_<
    fr u8 hi_u8_sized ~> one_u8 <<> (7 ~~~> u16) >_<
    fr i8 neg_i8 ~> -_- 128 >_<
    fr i8 arith_r ~> neg_i8 <>> 1 >_<
    vibe (shifted_l =_= 4000) &&> (shifted_r =_= 1000) &&> (hi_u8 =_= 128) &&> (hi_u8_sized =_= 128) &&> (arith_r =_= -_- 64) {uwu}
        cooked shifted_l >_<
    {owo}
    cooked 0 >_<
{owo}

ngl shift_check // >_<
"#;
    assert_eq!(run_interp(src), vec!["4000"]);

    #[cfg(feature = "codegen")]
    {
        let prog = check_all(src).expect("check_all failed");
        let ret =
            hr_lang::codegen::jit_call(&prog, "shift_check", &[]).expect("LLVM jit_call failed");
        assert_eq!(ret, 4000);
    }
}

#[test]
fn test_decimal_u64_max_literal_and_symmetric_generic_comparison() {
    let toks = tokenize("18446744073709551615 18_446_744_073_709_551_615")
        .expect("decimal u64::MAX must lex");
    assert_eq!(
        toks[0].kind,
        hr_lang::lexer::token::TokenKind::IntLit(u64::MAX as i64)
    );
    assert_eq!(
        toks[1].kind,
        hr_lang::lexer::token::TokenKind::IntLit(u64::MAX as i64)
    );
    assert!(
        tokenize("18446744073709551616").is_err(),
        "decimal u64::MAX + 1 must still fail lexing"
    );

    let src = r#"
cook is_pos[T] |T x| ~> d-_-b {uwu}
    vibe (0 <3 x) &&> (x </3 0) &&> (0 <=3 x) &&> (x <=/3 0) {uwu}
        cooked 1 >_<
    {owo}
    cooked 0 >_<
{owo}

cook main || ~> d-_-b {uwu}
    fr u64 max_dec ~> 18446744073709551615 >_<
    fr u64 max_sep ~> 18_446_744_073_709_551_615 >_<
    ngl max_dec >_<
    ngl (max_dec =_= max_sep) >_<
    ngl (max_dec =_= 0xFFFF_FFFF_FFFF_FFFF) >_<
    ngl (max_dec /_/ 2) >_<
    ngl (is_pos[d-_-b] 5 //) >_<
    ngl (is_pos[d-_-b] (-_- 3) //) >_<
    ngl (is_pos[u8] 7 //) >_<
    cooked 0 >_<
{owo}

main // >_<
"#;
    assert_eq!(
        run_interp(src),
        vec![
            "18446744073709551615",
            "love",
            "love",
            "9223372036854775807",
            "1",
            "0",
            "1",
        ]
    );

    let bad_u32 = check_all("fr u32 x ~> 18446744073709551615 >_<")
        .expect_err("u64::MAX decimal literal must fail u32 range check");
    assert!(bad_u32.contains("out of range"), "got: {bad_u32}");

    let bad_neg = check_all("fr i8 x ~> -_- 18446744073709551615 >_<")
        .expect_err("negated u64::MAX decimal literal must fail i8 range check");
    assert!(bad_neg.contains("out of range"), "got: {bad_neg}");
}
