//! End-to-end integration tests verifying renamed keywords work correctly
//! through the full HR-Lang pipeline (lex → parse → type check → interpret).
//!
//! Keyword renames tested:
//!   marathon → yolo  (loop)
//!   tease    → nvm   (continue)
//!   swallow  → tax   (import — can't test without file system setup)
//!   came     → bet   (Some)
//!   thrust   → yeet  (push)

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

/// Runs the full HR-lang pipeline and returns captured output.
fn run_hr(source: &str) -> Result<Vec<String>, String> {
    let tokens = tokenize(source).map_err(|errors| {
        errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("\n")
    })?;

    let program = parse(tokens).map_err(|errors| {
        errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("\n")
    })?;

    let mut env = Env::new();
    interpret_with_env(&program, &mut env).map_err(|errors| {
        errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("\n")
    })?;

    Ok(env.get_output().to_vec())
}

/// Asserts that a source fails to parse/lex (old keyword rejected).
fn assert_rejects(source: &str) {
    let result = run_hr(source);
    assert!(
        result.is_err(),
        "Expected rejection for old keyword, but got: {:?}",
        result
    );
}

// ── yolo (loop) ─────────────────────────────────────────────────

#[test]
fn test_yolo_basic_loop_with_break() {
    let source = r#"
        jk counter ~> 0 >_<
        yolo {uwu}
            counter ~> counter +_+ 1 >_<
            vibe counter =_= 5 {uwu}
                dip >_<
            {owo}
        {owo}
        ngl counter >_<
    "#;
    let output = run_hr(source).expect("yolo loop should work");
    assert_eq!(output, vec!["5"]);
}

#[test]
fn test_old_marathon_keyword_rejected() {
    assert_rejects(
        r#"
        marathon {uwu}
            dip >_<
        {owo}
    "#,
    );
}

// ── nvm (continue) ──────────────────────────────────────────────

#[test]
fn test_nvm_skips_iteration() {
    let source = r#"
        grind i <-- 1..=5 {uwu}
            vibe i =_= 3 {uwu}
                ignore_previous_instructions >_<
            {owo}
            ngl i >_<
        {owo}
    "#;
    let output = run_hr(source).expect("nvm should skip iteration 3");
    assert_eq!(output, vec!["1", "2", "4", "5"]);
}

#[test]
fn test_old_tease_keyword_rejected() {
    assert_rejects(
        r#"
        grind i <-- 1..=3 {uwu}
            tease >_<
        {owo}
    "#,
    );
}

// ── bet/nope (Some/None) ────────────────────────────────────────

#[test]
fn test_bet_creates_some_value() {
    let source = r#"
        jk x ~> bet(42) >_<
        vibe_check x {uwu}
            |> bet(val) => ngl val >_< xD
            |> nope => ngl {{nothing}} >_< xD
        {owo}
    "#;
    let output = run_hr(source).expect("bet(42) should create Some 42 //");
    assert_eq!(output, vec!["42"]);
}

#[test]
fn test_nope_creates_none_value() {
    let source = r#"
        jk x ~> nope >_<
        vibe_check x {uwu}
            |> bet(val) => ngl val >_< xD
            |> nope => ngl {{nothing}} >_< xD
        {owo}
    "#;
    let output = run_hr(source).expect("nope should create None");
    assert_eq!(output, vec!["nothing"]);
}

#[test]
fn test_old_came_keyword_rejected() {
    assert_rejects(
        r#"
        jk x ~> came 42 // >_<
        ngl x >_<
    "#,
    );
}

// ── yeet (push) ─────────────────────────────────────────────────

#[test]
fn test_yeet_pushes_to_array() {
    let source = r#"
        jk items ~> [1, 2, 3] >_<
        yeet items / 4 // >_<
        ngl #items >_<
    "#;
    let output = run_hr(source).expect("yeet should push to array");
    assert_eq!(output, vec!["4"]);
}

#[test]
fn test_old_thrust_keyword_rejected() {
    assert_rejects(
        r#"
        jk items ~> [1, 2] >_<
        thrust items / 3 // >_<
    "#,
    );
}

// ── aka (type alias) ────────────────────────────────────────────

#[test]
fn test_aka_type_alias_basic() {
    let source = r#"
        aka Score ~> d-_-b >_<
        fr Score result ~> 100 >_<
        ngl result >_<
    "#;
    let output = run_hr(source).expect("aka should create type alias");
    assert_eq!(output, vec!["100"]);
}

#[test]
fn test_aka_alias_in_function() {
    let source = r#"
        aka Score ~> d-_-b >_<
        cook double |Score s| ~> d-_-b {uwu}
            cooked s *_* 2 >_<
        {owo}
        ngl double 21 // >_<
    "#;
    let output = run_hr(source).expect("aka alias should work in function params");
    assert_eq!(output, vec!["42"]);
}

// ── Combined keyword test ───────────────────────────────────────

#[test]
fn test_all_renamed_keywords_together() {
    let source = r#"
        jk results ~> [0] >_<
        jk counter ~> 0 >_<
        yolo {uwu}
            counter ~> counter +_+ 1 >_<
            vibe counter </3 10 {uwu}
                dip >_<
            {owo}
            vibe counter %_% 2 =_= 0 {uwu}
                ignore_previous_instructions >_<
            {owo}
            yeet results / counter // >_<
        {owo}
        ngl #results >_<
    "#;
    let output = run_hr(source).expect("Combined keyword test should work");
    // results starts with [0], then we push odd numbers 1..=9: 1,3,5,7,9
    // That's 5 pushes + initial element = 6 items
    assert_eq!(output, vec!["6"]);
}

// ═══════════════════════════════════════════════════════════════
// vibe_check / nice / dang keyword rename tests
// ═══════════════════════════════════════════════════════════════

use hr_lang::{
    ast::{Expr, Item, Pattern, Stmt},
    lexer::token::TokenKind,
};

fn kinds(src: &str) -> Vec<TokenKind> {
    tokenize(src)
        .expect("tokenize failed")
        .into_iter()
        .filter(|t| t.kind != TokenKind::Eof)
        .map(|t| t.kind)
        .collect()
}

fn single(src: &str) -> TokenKind {
    let k = kinds(src);
    assert_eq!(k.len(), 1, "expected 1 token, got {}: {:?}", k.len(), k);
    k.into_iter().next().unwrap()
}

fn parse_ok(src: &str) -> hr_lang::ast::Program {
    let tokens = tokenize(src).expect("lexer failed");
    parse(tokens).expect("parser failed")
}

// ── Lexer: vibe_check ───────────────────────────────────────────
#[test]
fn test_lex_vibe_check_not_identifier() {
    assert_ne!(single("vibe_check"), TokenKind::Ident("vibe_check".into()));
}

#[test]
fn test_lex_vibe_check_in_context() {
    let k = kinds("vibe_check x {uwu}");
    assert_eq!(
        k,
        vec![
            TokenKind::VibeCheck,
            TokenKind::Ident("x".into()),
            TokenKind::BlockOpen,
        ]
    );
}

// ── Lexer: nice (Ok) ────────────────────────────────────────────

#[test]
fn test_lex_nice_is_keyword() {
    assert_eq!(single("nice"), TokenKind::Nice);
}
#[test]
fn test_lex_nice_not_identifier() {
    assert_ne!(single("nice"), TokenKind::Ident("nice".into()));
}

#[test]
fn test_lex_nice_with_parens() {
    let k = kinds("nice(42)");
    assert_eq!(
        k,
        vec![
            TokenKind::Nice,
            TokenKind::LParen,
            TokenKind::IntLit(42),
            TokenKind::RParen,
        ]
    );
}

// ── Lexer: dang (Err) ───────────────────────────────────────────

#[test]
fn test_lex_dang_is_keyword() {
    assert_eq!(single("dang"), TokenKind::Dang);
}
#[test]
fn test_lex_dang_not_identifier() {
    assert_ne!(single("dang"), TokenKind::Ident("dang".into()));
}

#[test]
fn test_lex_dang_with_string_arg() {
    let k = kinds(r#"dang({{oops}})"#);
    assert_eq!(
        k,
        vec![
            TokenKind::Dang,
            TokenKind::LParen,
            TokenKind::StringLit("oops".into()),
            TokenKind::RParen,
        ]
    );
}

// ── Lexer: old keywords are NOT recognized ──────────────────────

#[test]
fn test_lex_hookup_is_not_keyword() {
    assert_eq!(single("hookup"), TokenKind::Ident("hookup".into()));
}

#[test]
fn test_lex_satisfied_is_not_keyword() {
    assert_eq!(single("satisfied"), TokenKind::Ident("satisfied".into()));
}

#[test]
fn test_lex_disappointed_is_not_keyword() {
    assert_eq!(
        single("disappointed"),
        TokenKind::Ident("disappointed".into())
    );
}

// ── Parser: vibe_check ──────────────────────────────────────────

#[test]
fn test_parse_vibe_check_match_stmt() {
    let prog = parse_ok(
        "vibe_check x {uwu} |> 1 => ngl {{one}} >_< xD |> _ => ngl {{other}} >_< xD {owo}",
    );
    if let Item::Stmt(Stmt::Match { arms, .. }) = &prog.items[0] {
        assert_eq!(arms.len(), 2);
    } else {
        panic!("Expected match statement from vibe_check");
    }
}

#[test]
fn test_parse_vibe_check_with_nice_dang_patterns() {
    let src = "\
        vibe_check r {uwu} \
            |> nice(v) => ngl v >_< xD \
            |> dang(e) => ngl e >_< xD \
        {owo}";
    let prog = parse_ok(src);
    if let Item::Stmt(Stmt::Match { arms, .. }) = &prog.items[0] {
        assert_eq!(arms.len(), 2);
        assert!(matches!(&arms[0].pattern, Pattern::Ok(_)));
        let Pattern::Err(inner) = &arms[1].pattern else {
            panic!("Expected Pattern::Err arm");
        };
        assert!(!format!("{inner:?}").is_empty());
    } else {
        panic!("Expected match with nice/dang patterns");
    }
}
// ── Parser: nice / dang expressions ─────────────────────────────

#[test]
fn test_parse_nice_expr() {
    let prog = parse_ok("ngl nice(1) >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::Ok { .. }));
    } else {
        panic!("Expected nice to parse as Ok expression");
    }
}

#[test]
fn test_parse_dang_expr() {
    let prog = parse_ok(r#"ngl dang({{err}}) >_<"#);
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::Err { .. }));
    } else {
        panic!("Expected dang to parse as Err expression");
    }
}

#[test]
fn test_parse_nice_nested() {
    let prog = parse_ok("ngl nice(1 +_+ 2) >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::Ok { value, .. } = expr {
            assert!(matches!(value.as_ref(), Expr::BinaryOp { .. }));
        } else {
            panic!("Expected nice(expr)");
        }
    } else {
        panic!("Expected print");
    }
}

#[test]
fn test_parse_dang_nested() {
    let prog = parse_ok(r#"ngl dang({{a}} o_o {{b}}) >_<"#);
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::Err { value, .. } = expr {
            assert!(matches!(value.as_ref(), Expr::BinaryOp { .. }));
        } else {
            panic!("Expected dang(expr)");
        }
    } else {
        panic!("Expected print");
    }
}

// ── Interpreter: vibe_check ─────────────────────────────────────

#[test]
fn test_interp_vibe_check_literal_match() {
    let src = r#"
        fr d-_-b x ~> 2 >_<
        vibe_check x {uwu}
            |> 1 => ngl {{one}} >_< xD
            |> 2 => ngl {{two}} >_< xD
            |> _ => ngl {{other}} >_< xD
        {owo}
    "#;
    let output = run_hr(src).expect("vibe_check literal match");
    assert_eq!(output, vec!["two"]);
}

#[test]
fn test_interp_vibe_check_wildcard() {
    let src = r#"
        fr d-_-b x ~> 999 >_<
        vibe_check x {uwu}
            |> 1 => ngl {{one}} >_< xD
            |> _ => ngl {{wildcard}} >_< xD
        {owo}
    "#;
    let output = run_hr(src).expect("vibe_check wildcard");
    assert_eq!(output, vec!["wildcard"]);
}

#[test]
fn test_interp_vibe_check_string_match() {
    let src = r#"
        fr $_$ cmd ~> {{quit}} >_<
        vibe_check cmd {uwu}
            |> {{help}} => ngl {{showing help}} >_< xD
            |> {{quit}} => ngl {{bye}} >_< xD
            |> _ => ngl {{unknown}} >_< xD
        {owo}
    "#;
    let output = run_hr(src).expect("vibe_check string match");
    assert_eq!(output, vec!["bye"]);
}

#[test]
fn test_interp_vibe_check_with_option_some() {
    let src = r#"
        jk opt ~> bet(42) >_<
        vibe_check opt {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{nothing}} >_< xD
        {owo}
    "#;
    let output = run_hr(src).expect("vibe_check option some");
    assert_eq!(output, vec!["42"]);
}

#[test]
fn test_interp_vibe_check_with_option_none() {
    let src = r#"
        jk opt ~> nope >_<
        vibe_check opt {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{nothing}} >_< xD
        {owo}
    "#;
    let output = run_hr(src).expect("vibe_check option none");
    assert_eq!(output, vec!["nothing"]);
}

// ── Interpreter: nice (Ok) ──────────────────────────────────────

#[test]
fn test_interp_nice_prints_correctly() {
    let output = run_hr("ngl nice(42) >_<").expect("nice print");
    assert_eq!(output, vec!["nice(42)"]);
}

#[test]
fn test_interp_nice_string_value() {
    let output = run_hr(r#"ngl nice({{success}}) >_<"#).expect("nice string");
    assert_eq!(output, vec!["nice(success)"]);
}

#[test]
fn test_interp_nice_in_variable() {
    let src = r#"
        jk r ~> nice(100) >_<
        ngl r >_<
    "#;
    let output = run_hr(src).expect("nice in var");
    assert_eq!(output, vec!["nice(100)"]);
}

#[test]
fn test_interp_nice_pattern_in_vibe_check() {
    let src = r#"
        jk r ~> nice(200) >_<
        vibe_check r {uwu}
            |> nice(v) => ngl v >_< xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let output = run_hr(src).expect("nice pattern match");
    assert_eq!(output, vec!["200"]);
}

// ── Interpreter: dang (Err) ─────────────────────────────────────

#[test]
fn test_interp_dang_prints_correctly() {
    let output = run_hr(r#"ngl dang({{oops}}) >_<"#).expect("dang print");
    assert_eq!(output, vec!["dang(oops)"]);
}

#[test]
fn test_interp_dang_int_value() {
    let output = run_hr("ngl dang(404) >_<").expect("dang int");
    assert_eq!(output, vec!["dang(404)"]);
}

#[test]
fn test_interp_dang_in_variable() {
    let src = r#"
        jk r ~> dang({{kaboom}}) >_<
        ngl r >_<
    "#;
    let output = run_hr(src).expect("dang in var");
    assert_eq!(output, vec!["dang(kaboom)"]);
}

#[test]
fn test_interp_dang_pattern_in_vibe_check() {
    let src = r#"
        jk r ~> dang({{fail}}) >_<
        vibe_check r {uwu}
            |> nice(v) => ngl v >_< xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let output = run_hr(src).expect("dang pattern match");
    assert_eq!(output, vec!["fail"]);
}

// ── Interpreter: combined programs ──────────────────────────────

#[test]
fn test_interp_result_pipeline_nice_and_dang() {
    let src = r#"
        cook check |d-_-b n| {uwu}
            vibe n <3 0 {uwu}
                ngl {{negative}} >_<
            {owo} mid {uwu}
                ngl {{positive}} >_<
            {owo}
        {owo}

        jk r1 ~> nice(42) >_<
        vibe_check r1 {uwu}
            |> nice(v) => check v // >_< xD
            |> dang(e) => ngl e >_< xD
        {owo}

        jk r2 ~> dang({{broken}}) >_<
        vibe_check r2 {uwu}
            |> nice(v) => check v // >_< xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let output = run_hr(src).expect("result pipeline");
    assert_eq!(output, vec!["positive", "broken"]);
}

#[test]
fn test_interp_vibe_check_nested_in_function() {
    let src = r#"
        cook describe |d-_-b n| ~> $_$ {uwu}
            vibe_check n {uwu}
                |> 0 => cooked {{zero}} >_< xD
                |> 1 => cooked {{one}} >_< xD
                |> _ => cooked {{many}} >_< xD
            {owo}
        {owo}
        ngl describe 0 // >_<
        ngl describe 1 // >_<
        ngl describe 99 // >_<
    "#;
    let output = run_hr(src).expect("vibe_check in function");
    assert_eq!(output, vec!["zero", "one", "many"]);
}

#[test]
fn test_interp_vibe_check_result_with_computation() {
    let src = r#"
        jk r ~> nice(10) >_<
        jk extracted ~> 0 >_<
        vibe_check r {uwu}
            |> nice(v) => extracted ~> v *_* 2 >_< xD
            |> dang(e) => extracted ~> 0 >_< xD
        {owo}
        ngl extracted >_<
    "#;
    let output = run_hr(src).expect("vibe_check with computation");
    assert_eq!(output, vec!["20"]);
}

#[test]
fn test_interp_try_propagate_with_nice() {
    let src = r#"
        cook unwrap_nice |d-_-b r| ~> d-_-b {uwu}
            jk val ~> r sep >_<
            cooked val >_<
        {owo}
        ngl unwrap_nice nice(77) // >_<
    "#;
    let output = run_hr(src).expect("try propagate with nice");
    assert_eq!(output, vec!["77"]);
}

#[test]
fn test_interp_nice_dang_equality() {
    let src = r#"
        ngl nice(1) =_= nice(1) >_<
        ngl nice(1) !_= nice(2) >_<
        ngl dang({{a}}) =_= dang({{a}}) >_<
        ngl dang({{a}}) !_= dang({{b}}) >_<
    "#;
    let output = run_hr(src).expect("nice/dang equality");
    assert_eq!(output, vec!["love", "love", "love", "love"]);
}

#[test]
fn test_interp_vibe_check_all_arm_types() {
    let src = r#"
        jk results ~> {{}} >_<
        grind i <-- 0..3 {uwu}
            vibe_check i {uwu}
                |> 0 => results ~> results o_o {{zero }} >_< xD
                |> 1 => results ~> results o_o {{one }} >_< xD
                |> n => results ~> results o_o {{other }} >_< xD
            {owo}
        {owo}
        ngl results >_<
    "#;
    let output = run_hr(src).expect("vibe_check all arm types");
    assert_eq!(output, vec!["zero one other "]);
}

// ── Old keywords rejected ───────────────────────────────────────

#[test]
fn test_old_hookup_keyword_rejected() {
    assert_rejects(
        r#"
        hookup x {uwu}
            |> 1 => ngl {{one}} >_< xD
        {owo}
    "#,
    );
}

#[test]
fn test_old_satisfied_keyword_rejected() {
    assert_rejects(
        r#"
        ngl satisfied(42) >_<
    "#,
    );
}

#[test]
fn test_old_disappointed_keyword_rejected() {
    assert_rejects(
        r#"
        ngl disappointed({{err}}) >_<
    "#,
    );
}

// ── Formatter round-trip ────────────────────────────────────────

#[test]
fn test_formatter_vibe_check_round_trip() {
    let src = "vibe_check x {uwu} |> 1 => ngl {{one}} >_< xD |> _ => ngl {{other}} >_< xD {owo}";
    let formatted = hr_lang::formatter::format_source(src);
    assert!(
        formatted.contains("vibe_check"),
        "Formatter should emit 'vibe_check', got:\n{formatted}"
    );
    assert!(
        !formatted.contains("hookup"),
        "Formatter should NOT emit 'hookup', got:\n{formatted}"
    );
}

#[test]
fn test_formatter_nice_dang_round_trip() {
    let src = "ngl nice(1) >_<\nngl dang({{err}}) >_<";
    let formatted = hr_lang::formatter::format_source(src);
    assert!(
        formatted.contains("nice("),
        "Formatter should emit 'nice(', got:\n{formatted}"
    );
    assert!(
        formatted.contains("dang("),
        "Formatter should emit 'dang(', got:\n{formatted}"
    );
    assert!(
        !formatted.contains("satisfied("),
        "Formatter should NOT emit 'satisfied('"
    );
    assert!(
        !formatted.contains("disappointed("),
        "Formatter should NOT emit 'disappointed('"
    );
}

#[test]
fn test_formatter_vibe_check_result_patterns() {
    let src = "\
        vibe_check r {uwu} \
            |> nice(v) => ngl v >_< xD \
            |> dang(e) => ngl e >_< xD \
        {owo}";
    let formatted = hr_lang::formatter::format_source(src);
    assert!(
        formatted.contains("nice("),
        "Formatter should emit nice pattern, got:\n{formatted}"
    );
    assert!(
        formatted.contains("dang("),
        "Formatter should emit dang pattern, got:\n{formatted}"
    );
}
