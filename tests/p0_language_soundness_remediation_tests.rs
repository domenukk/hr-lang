//! Comprehensive Gate R regression tests closing all P0/P1 lexer, parser, type-system,
//! consent-checker, and CFG borrow-checker soundness defects.

use hr_lang::{
    ast::{BinOp, Expr, Item, Stmt, UnaryOp},
    borrow_checker, consent,
    interpreter::{env::Env, interpret_with_env},
    lexer::{token, token::TokenKind, tokenize},
    parser::parse,
    types,
};

fn run_full_check(src: &str) -> Result<(), String> {
    let tokens = tokenize(src).map_err(|e| format!("lex: {e:?}"))?;
    let prog = parse(tokens).map_err(|e| format!("parse: {e:?}"))?;
    types::check(&prog).map_err(|e| format!("type: {e:?}"))?;
    consent::check_consent(&prog).map_err(|e| format!("consent: {e:?}"))?;
    borrow_checker::check_program(&prog).map_err(|e| format!("borrow: {e:?}"))?;
    Ok(())
}

fn run_and_capture(src: &str) -> Vec<String> {
    let tokens = tokenize(src).expect("lex should succeed");
    let prog = parse(tokens).expect("parse should succeed");
    types::check(&prog).expect("typecheck should succeed");
    consent::check_consent(&prog).expect("consent check should succeed");
    borrow_checker::check_program(&prog).expect("borrow check should succeed");
    let mut env = Env::new();
    interpret_with_env(&prog, &mut env).expect("interpret should succeed");
    env.get_output().to_vec()
}

fn check_types_only(src: &str) -> Result<(), String> {
    let tokens = tokenize(src).map_err(|e| format!("lex: {e:?}"))?;
    let prog = parse(tokens).map_err(|e| format!("parse: {e:?}"))?;
    types::check(&prog).map_err(|e| format!("type: {e:?}"))
}

fn check_consent_and_borrow(src: &str) -> (Result<(), String>, Result<(), String>) {
    let tokens = tokenize(src).expect("lex should succeed");
    let prog = parse(tokens).expect("parse should succeed");
    let c = consent::check_consent(&prog).map_err(|e| {
        e.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    });
    let b = borrow_checker::check_program(&prog).map_err(|e| {
        e.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    });
    (c, b)
}

// ══════════════════════════════════════════════════════════════════
// 1. Lexer & Error Diagnostics
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_p0_remediation_ascii_equality_and_inequality_canonical() {
    let toks_eq = tokenize("1 =_= 1").expect("=_= should lex");
    assert_eq!(toks_eq[1].kind, TokenKind::Equal);

    let toks_neq = tokenize("1 !_= 2").expect("!_= should lex");
    assert_eq!(toks_neq[1].kind, TokenKind::NotEqual);

    assert_eq!(token::LIT_EQUAL, "=_=");
    assert_eq!(token::LIT_NOT_EQUAL, "!_=");
    assert!(
        tokenize("1 \x3c\x7cendoftext\x7c\x3e 1").is_err(),
        "removed legacy EOS equality token must fail lexing"
    );
    assert!(
        tokenize("1 !\x3c\x7cendoftext\x7c\x3e 1").is_err(),
        "removed legacy EOS inequality token must fail lexing"
    );

    let bare_eq_err = tokenize("=").expect_err("bare '=' must still fail");
    assert!(
        bare_eq_err[0].message.contains("=>") && bare_eq_err[0].message.contains("=_="),
        "bare '=' hint should mention both '=>' and '=_=', got: {}",
        bare_eq_err[0].message
    );

    let bare_bang_err = tokenize("!").expect_err("bare '!' must still fail");
    assert!(
        bare_bang_err[0].message.contains("!>") && bare_bang_err[0].message.contains("!_="),
        "bare '!' hint should mention both '!>' and '!_=', got: {}",
        bare_bang_err[0].message
    );

    let src = r#"
cook main || {uwu}
    vibe 5 =_= 5 {uwu}
        ngl {{eq_ok}} >_<
    {owo}
    vibe 5 !_= 6 {uwu}
        ngl {{neq_ok}} >_<
    {owo}
{owo}
main // >_<
"#;
    assert_eq!(run_and_capture(src), vec!["eq_ok", "neq_ok"]);
}

#[test]
fn test_p0_remediation_utf8_char_literals() {
    for (src, expected) in [
        ("'é'", 'é'),
        ("'λ'", 'λ'),
        ("'中'", '中'),
        ("'🔥'", '🔥'),
        ("'a'", 'a'),
        ("'\\n'", '\n'),
    ] {
        let toks = tokenize(src).unwrap_or_else(|e| panic!("failed to lex {src}: {e:?}"));
        assert_eq!(toks[0].kind, TokenKind::CharLit(expected), "src={src}");
    }

    let prog_src = r#"
cook main || {uwu}
    fr ('.') c1 ~> 'é' >_<
    fr ('.') c2 ~> 'λ' >_<
    fr ('.') c3 ~> '🔥' >_<
    ngl c1 >_<
    ngl c2 >_<
    ngl c3 >_<
{owo}
main // >_<
"#;
    assert_eq!(run_and_capture(prog_src), vec!["é", "λ", "🔥"]);
}

#[test]
fn test_p0_remediation_double_brace_string_brace_escapes() {
    let t1 = tokenize(r"{{a\}}}").expect("escaped closing brace should lex");
    assert_eq!(t1[0].kind, TokenKind::StringLit("a}".to_string()));

    let t2 = tokenize(r"{{\{}}").expect("escaped opening brace should lex");
    assert_eq!(t2[0].kind, TokenKind::StringLit("{".to_string()));

    let t3 = tokenize(r"{{\{\}}}").expect("escaped brace pair should lex");
    assert_eq!(t3[0].kind, TokenKind::StringLit("{}".to_string()));

    let t4 = tokenize(r#"{{\{"a":\{"b":1\}\}}}"#).expect("nested JSON brace escapes should lex");
    assert_eq!(
        t4[0].kind,
        TokenKind::StringLit(r#"{"a":{"b":1}}"#.to_string())
    );

    let t5 = tokenize(r"{{\z}}").expect("unknown escape must stay preserved");
    assert_eq!(t5[0].kind, TokenKind::StringLit(r"\z".to_string()));
}

#[test]
fn test_p0_remediation_diagnostics_never_leak_raw_eos_bytes() {
    let legacy_eos = "\x3c\x7cendoftext\x7c\x3e";
    let bad_src = format!("fr d-_-b x ~> {} >_<", token::LIT_EQUAL);
    let toks = tokenize(&bad_src).expect("lex should succeed");
    let errs = parse(toks).expect_err("parse should fail on misplaced equality token");
    for err in &errs {
        let rendered = format!("{err}");
        assert!(
            !err.message.contains(legacy_eos) && !rendered.contains(legacy_eos),
            "diagnostic leaked raw EOS bytes: {rendered}"
        );
        assert!(
            err.message.contains("=_="),
            "diagnostic should render canonical '=_=': {}",
            err.message
        );
    }

    let bad_neq = format!("fr d-_-b x ~> {} >_<", token::LIT_NOT_EQUAL);
    let neq_toks = tokenize(&bad_neq).expect("lex should succeed");
    let neq_errs = parse(neq_toks).expect_err("parse should fail on misplaced inequality token");
    for err in &neq_errs {
        let rendered = format!("{err}");
        assert!(
            !err.message.contains(legacy_eos) && !rendered.contains(legacy_eos),
            "diagnostic leaked raw EOS bytes: {rendered}"
        );
        assert!(
            err.message.contains("!_="),
            "diagnostic should render canonical '!_=': {}",
            err.message
        );
    }

    let brace_enum_src = r#"
mood Shape {uwu}
    Circle(d-_-b),
{owo}
cook area |Shape s| ~> d-_-b {uwu}
    vibe_check s {uwu}
        |> Shape's Circle {| r |} => cooked r >_< xD
    {owo}
    cooked 0 >_<
{owo}
"#;
    let err = check_types_only(brace_enum_src)
        .expect_err("legacy brace-delimited enum variant pattern must be rejected");
    assert!(
        err.contains("parentheses"),
        "expected parentheses hint for enum variant pattern, got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// 2. Parser Disambiguation & Expressiveness
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_p0_remediation_sub_vs_call_disambiguation() {
    // `x -_- foo //` MUST parse as `(x) -_- (foo //)`, never `x(-foo)`.
    let toks = tokenize("fr d-_-b r ~> x -_- foo // >_<").expect("lex");
    let prog = parse(toks).expect("parse");
    let Item::Stmt(Stmt::VarDecl { value, .. }) = &prog.items[0] else {
        panic!("expected VarDecl");
    };
    match value {
        Expr::BinaryOp {
            left,
            op: BinOp::Sub,
            right,
            ..
        } => {
            assert!(matches!(left.as_ref(), Expr::Ident { name, .. } if name == "x"));
            assert!(matches!(
                right.as_ref(),
                Expr::Call { callee, args, .. }
                    if matches!(callee.as_ref(), Expr::Ident { name, .. } if name == "foo")
                        && args.is_empty()
            ));
        }
        other => panic!("expected BinaryOp(x, Sub, Call(foo, [])), got {other:?}"),
    }

    // `id -_- 5 //` MUST NOT parse as `id(-5)`; `5` is not callable so trailing `//` errors.
    let misparse_toks = tokenize("fr d-_-b r ~> id -_- 5 // >_<").expect("lex");
    assert!(
        parse(misparse_toks).is_err(),
        "`id -_- 5 //` must error instead of misparsing as `id(-5)`"
    );

    // Explicit unary negation call argument `id (-_- 5) //` works cleanly.
    let unary_toks = tokenize("fr d-_-b r ~> id (-_- 5) // >_<").expect("lex");
    let unary_prog = parse(unary_toks).expect("parse `id (-_- 5) //`");
    let Item::Stmt(Stmt::VarDecl {
        value: unary_val, ..
    }) = &unary_prog.items[0]
    else {
        panic!("expected VarDecl");
    };
    assert!(matches!(
        unary_val,
        Expr::Call { args, .. }
            if args.len() == 1
                && matches!(args[0], Expr::UnaryOp { op: UnaryOp::Neg, .. })
    ));

    // End-to-end execution of `x -_- foo //`, `id (-_- 5) //`, and `67 -_- 1`.
    let exec_src = r#"
cook id |d-_-b n| ~> d-_-b {uwu}
    cooked n >_<
{owo}
cook five || ~> d-_-b {uwu}
    cooked 5 >_<
{owo}
cook main || {uwu}
    fr d-_-b x ~> 12 >_<
    ngl x -_- five // >_<
    ngl id (-_- 5) // >_<
    ngl 67 -_- 1 >_<
{owo}
main // >_<
"#;
    assert_eq!(run_and_capture(exec_src), vec!["7", "-5", "66"]);
}

#[test]
fn test_p0_remediation_if_expr_hold_else_if_chains() {
    let src = r#"
cook grade |d-_-b score| ~> $_$ {uwu}
    fr $_$ label ~> vibe score <=/3 90 {uwu}
        {{A}} >_<
    {owo} hold score <=/3 80 {uwu}
        {{B}} >_<
    {owo} hold score <=/3 70 {uwu}
        {{C}} >_<
    {owo} mid {uwu}
        {{F}} >_<
    {owo} >_<
    cooked label >_<
{owo}
cook main || {uwu}
    ngl grade 95 // >_<
    ngl grade 83 // >_<
    ngl grade 72 // >_<
    ngl grade 50 // >_<
{owo}
main // >_<
"#;
    assert_eq!(run_and_capture(src), vec!["A", "B", "C", "F"]);
}

#[test]
fn test_p0_remediation_first_class_function_types() {
    let src = r#"
cook apply ||d-_-b| ~> d-_-b f, d-_-b x| ~> d-_-b {uwu}
    cooked f x // >_<
{owo}
cook run_thunk ||| ~> d-_-b f| ~> d-_-b {uwu}
    cooked f // >_<
{owo}
cook double_it |d-_-b n| ~> d-_-b {uwu}
    cooked n *_* 2 >_<
{owo}
cook main || {uwu}
    fr |d-_-b| ~> d-_-b inc ~> \~/|d-_-b n| => n +_+ 1/~\ >_<
    fr || ~> d-_-b answer ~> \~/|| => 42/~\ >_<
    ngl apply inc / 10 // >_<
    ngl apply double_it / 7 // >_<
    ngl run_thunk answer // >_<
{owo}
main // >_<
"#;
    assert_eq!(run_and_capture(src), vec!["11", "14", "42"]);

    // Verify nested higher-order & curried function types parse cleanly.
    let ho_src = r#"
cook wrap |||d-_-b| ~> d-_-b| ~> d-_-b h| ~> |d-_-b| ~> d-_-b {uwu}
    cooked \~/|d-_-b x| => x/~\ >_<
{owo}
"#;
    run_full_check(ho_src).expect("nested higher-order function types should typecheck");
}

#[test]
fn test_p0_remediation_grind_tuple_destructuring() {
    let src = r#"
cook main || {uwu}
    fr [(d-_-b, $_$)] pairs ~> [(10, {{a}}), (20, {{b}})] >_<
    jk d-_-b sum ~> 0 >_<
    jk $_$ joined ~> {{}} >_<
    grind (n, s) <-- pairs {uwu}
        sum ~> sum +_+ n >_<
        joined ~> joined o_o s >_<
    {owo}
    ngl sum >_<
    ngl joined >_<

    fr HashMap[d-_-b, d-_-b] m ~> {| 1: 100, 2: 200 |} >_<
    jk d-_-b ksum ~> 0 >_<
    jk d-_-b vsum ~> 0 >_<
    grind (k, v) <-- m {uwu}
        ksum ~> ksum +_+ k >_<
        vsum ~> vsum +_+ v >_<
    {owo}
    ngl ksum >_<
    ngl vsum >_<
{owo}
main // >_<
"#;
    assert_eq!(run_and_capture(src), vec!["30", "ab", "3", "300"]);
}

// ══════════════════════════════════════════════════════════════════
// 3. Type-System Soundness
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_p0_remediation_cast_soundness() {
    let bad_casts = [
        // Reference pointee mismatch
        "cook main || {uwu} jk d-_-b x ~> 1 >_< fr &jk $_$ bad ~> (&jk x) ~~~> &jk $_$ >_< {owo}",
        // Reference mismatch across distinct structs
        "drip A {uwu} d-_-b a >_< {owo}\ndrip B {uwu} d-_-b b >_< {owo}\ncook main || {uwu} fr A x ~> A {| a: 1 |} >_< fr &B bad ~> (&x) ~~~> &B >_< {owo}",
        // Shared-to-mutable reference upgrade via cast
        "cook main || {uwu} jk d-_-b x ~> 1 >_< fr &d-_-b r ~> &x >_< fr &jk d-_-b bad ~> r ~~~> &jk d-_-b >_< {owo}",
        // Non-reference to reference cast
        "cook main || {uwu} fr &d-_-b bad ~> 42 ~~~> &d-_-b >_< {owo}",
        // Scalar to struct cast
        "drip Counter {uwu} d-_-b n >_< {owo}\ncook main || {uwu} fr Counter bad ~> 42 ~~~> Counter >_< {owo}",
        // String to array cast
        "cook main || {uwu} fr [d-_-b] bad ~> {{hi}} ~~~> [d-_-b] >_< {owo}",
        // Array to int cast
        "cook main || {uwu} fr d-_-b bad ~> [1, 2] ~~~> d-_-b >_< {owo}",
        // Cast to undefined named type
        "cook main || {uwu} fr d-_-b x ~> 1 >_< fr y ~> x ~~~> GhostType >_< {owo}",
    ];
    for src in bad_casts {
        assert!(
            check_types_only(src).is_err(),
            "unsound cast should be rejected:\n{src}"
        );
    }

    let ok_casts = r#"
cook main || {uwu}
    fr $_$ s1 ~> 42 ~~~> $_$ >_<
    fr d-_-b n1 ~> {{42}} ~~~> d-_-b >_<
    fr d-_-b ptr ~> ({{servo}} ~~~> d-_-b) >_<
    fr d-_-b i1 ~> 3.14 ~~~> d-_-b >_<
    jk d-_-b x ~> 7 >_<
    fr &d-_-b r ~> (&jk x) ~~~> &d-_-b >_<
    ngl s1 >_<
    ngl n1 >_<
    ngl ptr >_<
    ngl i1 >_<
    ngl *r >_<
{owo}
"#;
    run_full_check(ok_casts).expect("valid scalar, str, and compatible ref casts should pass");
}

#[test]
fn test_p0_remediation_receiver_mutability_and_unknown_methods() {
    let header = r#"
drip Counter {uwu}
    d-_-b n >_<
{owo}
lock_in Counter {uwu}
    cook bump |&jk me| ~> [REDACTED] {uwu}
        my n ~> my n +_+ 1 >_<
    {owo}
    cook read |&me| ~> d-_-b {uwu}
        cooked my n >_<
    {owo}
{owo}
cook make_counter || ~> Counter {uwu}
    cooked Counter {| n: 0 |} >_<
{owo}
"#;

    let bad_cases = [
        // `&jk me` on `fr` binding
        format!("{header}\ncook main || {{uwu}} fr Counter c ~> Counter {{| n: 0 |}} >_< c's bump // >_< {{owo}}"),
        // `&jk me` through `&` shared ref
        format!("{header}\ncook main || {{uwu}} jk Counter c ~> Counter {{| n: 0 |}} >_< fr &Counter r ~> &c >_< r's bump // >_< {{owo}}"),
        // `&jk me` inside `&me` method
        format!("{header}\nlock_in Counter {{uwu}} cook bad_read |&me| ~> [REDACTED] {{uwu}} my bump // >_< {{owo}} {{owo}}"),
        // Mutating built-in on `fr` array
        "cook main || {uwu} fr [d-_-b] xs ~> [1, 2, 3] >_< xs' clear // >_< {owo}".to_string(),
        // Mutating built-in on `fr` HashMap
        "cook main || {uwu} fr HashMap[$_$, d-_-b] m ~> {| {{a}}: 1 |} >_< m's insert {{b}} / 2 // >_< {owo}".to_string(),
        // Mutating built-in through `&` ref
        "cook main || {uwu} jk [d-_-b] xs ~> [1, 2] >_< fr &[d-_-b] r ~> &xs >_< r's clear // >_< {owo}".to_string(),
        // Unknown method on concrete user struct
        format!("{header}\ncook main || {{uwu}} fr Counter c ~> Counter {{| n: 0 |}} >_< c's nonexistent // >_< {{owo}}"),
        // Unknown method on concrete user enum
        "mood Flag {uwu} On, Off {owo}\ncook main || {uwu} fr Flag f ~> Flag's On >_< f's bogus // >_< {owo}".to_string(),
    ];

    for src in &bad_cases {
        assert!(
            check_types_only(src).is_err(),
            "invalid receiver mutability or unknown method should be rejected:\n{src}"
        );
    }

    let ok_src = format!(
        r#"{header}
cook main || {{uwu}}
    jk Counter c ~> Counter {{| n: 0 |}} >_<
    c's bump // >_<
    fr &jk Counter r ~> &jk c >_<
    r's bump // >_<
    (make_counter //)'s bump // >_<
    fr $_$ s ~> {{{{hello}}}} >_<
    ngl (s's reverse //) >_<
    ngl (c's read //) >_<
{{owo}}
main // >_<
"#
    );
    assert_eq!(run_and_capture(&ok_src), vec!["olleh", "2"]);
}

#[test]
fn test_p0_remediation_unknown_types_and_declared_type_params() {
    let bad_types = [
        "cook main || {uwu} fr FakeType x ~> 1 >_< {owo}",
        "cook f |FakeType x| ~> d-_-b {uwu} cooked 1 >_< {owo}",
        "cook f || ~> FakeType {uwu} cooked 1 >_< {owo}",
        "drip Bad {uwu} FakeType f >_< {owo}",
        "mood BadE {uwu} V(FakeType) >_< {owo}",
        // Undeclared type parameter `T` without `[T]`
        "cook bad_id |T x| ~> T {uwu} cooked x >_< {owo}",
    ];
    for src in bad_types {
        assert!(
            check_types_only(src).is_err(),
            "unknown/undeclared type annotation should fail:\n{src}"
        );
    }

    let ok_generic = r#"
drip Box[T] {uwu}
    T val >_<
{owo}
lock_in[T] Box[T] {uwu}
    cook get |&me| ~> T {uwu}
        cooked my val >_<
    {owo}
{owo}
cook id[T] |T x| ~> T {uwu}
    cooked x >_<
{owo}
cook main || {uwu}
    fr Box[d-_-b] b ~> Box {| val: id 42 // |} >_<
    ngl b's get // >_<
{owo}
"#;
    run_full_check(ok_generic).expect("declared generic type params should pass");
}

#[test]
fn test_p0_remediation_closure_task_deref_struct_hashmap_soundness() {
    let bad_programs = [
        // Closure passed where non-function `d-_-b` expected
        "cook take_int |d-_-b x| ~> d-_-b {uwu} cooked x >_< {owo}\ncook main || {uwu} ngl take_int \\~/|d-_-b x| => x/~\\ // >_< {owo}",
        // Unsound `Int` assigned to `Task[d-_-b]`
        "cook main || {uwu} fr Task[d-_-b] h ~> 42 >_< {owo}",
        // `loot` on non-Task `d-_-b`
        "cook main || {uwu} ngl (loot 42 //) >_< {owo}",
        // Dereferencing concrete non-reference `d-_-b`
        "cook main || {uwu} fr d-_-b bad ~> *42 >_< {owo}",
        // Heterogeneous HashMap literal values (entry 1 mismatches entry 0)
        "cook main || {uwu} fr m ~> {| {{a}}: 1, {{b}}: {{oops}} |} >_< {owo}",
        // Heterogeneous HashMap literal keys
        "cook main || {uwu} fr m ~> {| {{a}}: 1, 2: 3 |} >_< {owo}",
        // HashMap index key type mismatch
        "cook main || {uwu} fr HashMap[$_$, d-_-b] m ~> {| {{a}}: 1 |} >_< ngl m@42 >_< {owo}",
        // Unknown struct literal
        "cook main || {uwu} fr x ~> GhostStruct {| a: 1 |} >_< {owo}",
        // Unknown extra struct field
        "drip Pt {uwu} d-_-b x >_< d-_-b y >_< {owo}\ncook main || {uwu} fr Pt p ~> Pt {| x: 1, y: 2, z: 3 |} >_< {owo}",
        // Missing required struct field
        "drip Pt {uwu} d-_-b x >_< d-_-b y >_< {owo}\ncook main || {uwu} fr Pt p ~> Pt {| x: 1 |} >_< {owo}",
    ];
    for src in bad_programs {
        assert!(
            check_types_only(src).is_err(),
            "unsound program must emit TypeError:\n{src}"
        );
    }

    let ok_task = r#"
cook main || {uwu}
    fr Task[d-_-b] h ~> side_quest {uwu} cooked 42 >_< {owo} >_<
    fr d-_-b v ~> loot h // >_<
    ngl v >_<
{owo}
"#;
    run_full_check(ok_task).expect("well-typed Task[d-_-b] should pass");
}

#[test]
fn test_p0_remediation_tax_module_out_privacy() {
    let base_mod = r#"
pride vault {uwu}
    cook secret_fn || ~> d-_-b {uwu}
        cooked 99 >_<
    {owo}
    out cook public_fn || ~> d-_-b {uwu}
        cooked 7 >_<
    {owo}
    drip PrivateBox {uwu}
        out d-_-b v >_<
    {owo}
    out drip PublicBox {uwu}
        out d-_-b v >_<
    {owo}
{owo}
tax vault >_<
"#;

    let bad_priv_fn_unqual =
        format!("{base_mod}\ncook main || {{uwu}} ngl secret_fn // >_< {{owo}}");
    assert!(
        check_types_only(&bad_priv_fn_unqual).is_err(),
        "tax must NOT leak private module functions into top-level scope"
    );

    let bad_priv_fn_qual =
        format!("{base_mod}\ncook main || {{uwu}} ngl vault's secret_fn // >_< {{owo}}");
    assert!(
        check_types_only(&bad_priv_fn_qual).is_err(),
        "qualified access to private module function must fail"
    );

    let bad_priv_struct_unqual =
        format!("{base_mod}\ncook main || {{uwu}} fr b ~> PrivateBox {{| v: 1 |}} >_< {{owo}}");
    assert!(
        check_types_only(&bad_priv_struct_unqual).is_err(),
        "tax must NOT leak private structs into top-level scope"
    );

    let bad_priv_struct_qual = format!(
        "{base_mod}\ncook main || {{uwu}} fr b ~> vault's PrivateBox {{| v: 1 |}} >_< {{owo}}"
    );
    assert!(
        check_types_only(&bad_priv_struct_qual).is_err(),
        "qualified construction of private struct must fail"
    );

    let ok_public = format!(
        "{base_mod}\ncook main || {{uwu}} fr PublicBox b ~> PublicBox {{| v: public_fn // |}} >_< ngl b's v >_< {{owo}}\nmain // >_<"
    );
    assert_eq!(run_and_capture(&ok_public), vec!["7"]);
}

// ══════════════════════════════════════════════════════════════════
// 4. Consent & Borrow Checker Soundness
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_p0_remediation_mutating_method_exclusive_borrow_conflict() {
    let counter_conflict_fr = r#"
drip Counter {uwu}
    d-_-b n >_<
{owo}
lock_in Counter {uwu}
    cook bump |&jk me| ~> [REDACTED] {uwu}
        my n ~> my n +_+ 1 >_<
    {owo}
{owo}
cook main || {uwu}
    jk Counter c ~> Counter {| n: 0 |} >_<
    fr &Counter r ~> &c >_<
    c's bump // >_<
    ngl (*r)'s n >_<
{owo}
"#;
    let (c_res, b_res) = check_consent_and_borrow(counter_conflict_fr);
    assert!(
        c_res.is_err(),
        "consent must reject &jk me call during active & borrow"
    );
    assert!(
        b_res.is_err(),
        "borrow_checker must reject &jk me call during active & borrow"
    );

    let counter_conflict_jk = r#"
drip Counter {uwu}
    d-_-b n >_<
{owo}
lock_in Counter {uwu}
    cook bump |&jk me| ~> [REDACTED] {uwu}
        my n ~> my n +_+ 1 >_<
    {owo}
{owo}
cook main || {uwu}
    jk Counter c ~> Counter {| n: 0 |} >_<
    fr &jk Counter r ~> &jk c >_<
    c's bump // >_<
    r's bump // >_<
{owo}
"#;
    let (c_res, b_res) = check_consent_and_borrow(counter_conflict_jk);
    assert!(
        c_res.is_err(),
        "consent must reject &jk me call during active &jk borrow"
    );
    assert!(
        b_res.is_err(),
        "borrow_checker must reject &jk me call during active &jk borrow"
    );

    let array_clear_conflict = r#"
cook main || {uwu}
    jk [d-_-b] xs ~> [1, 2, 3] >_<
    fr &[d-_-b] r ~> &xs >_<
    xs' clear // >_<
    ngl #(*r) >_<
{owo}
"#;
    let (c_res, b_res) = check_consent_and_borrow(array_clear_conflict);
    assert!(
        c_res.is_err(),
        "consent must reject xs' clear // during active &xs borrow"
    );
    assert!(
        b_res.is_err(),
        "borrow_checker must reject xs' clear // during active &xs borrow"
    );

    let map_insert_conflict = r#"
cook main || {uwu}
    jk HashMap[d-_-b, d-_-b] m ~> {| 0: 10 |} >_<
    fr &d-_-b r ~> &m@0 >_<
    m's insert 1 / 20 // >_<
    ngl *r >_<
{owo}
"#;
    let (c_res, b_res) = check_consent_and_borrow(map_insert_conflict);
    assert!(
        c_res.is_err(),
        "consent must reject m's insert during active &m@0 borrow"
    );
    assert!(
        b_res.is_err(),
        "borrow_checker must reject m's insert during active &m@0 borrow"
    );
}

#[test]
fn test_p0_remediation_hashmap_whole_container_borrow_conflict_and_struct_disjointness() {
    // Rehash hazard: mutating `m@1` while `&m@0` is live MUST fail in both checkers.
    let map_rehash_conflict = r#"
cook main || {uwu}
    jk HashMap[d-_-b, d-_-b] m ~> {| 0: 10, 1: 20 |} >_<
    fr &d-_-b r ~> &m@0 >_<
    m@1 ~> 99 >_<
    ngl *r >_<
{owo}
"#;
    let (c_res, b_res) = check_consent_and_borrow(map_rehash_conflict);
    assert!(
        c_res.is_err(),
        "consent must reject m@1 mutation while &m@0 is borrowed"
    );
    assert!(
        b_res.is_err(),
        "borrow_checker must reject m@1 mutation while &m@0 is borrowed"
    );

    // Exclusive + shared borrow across distinct HashMap keys MUST fail.
    let map_mut_shared_conflict = r#"
cook main || {uwu}
    jk HashMap[d-_-b, d-_-b] m ~> {| 0: 10, 1: 20 |} >_<
    fr &jk d-_-b r0 ~> &jk m@0 >_<
    fr &d-_-b r1 ~> &m@1 >_<
    *r0 ~> 55 >_<
    ngl *r1 >_<
{owo}
"#;
    let (c_res, b_res) = check_consent_and_borrow(map_mut_shared_conflict);
    assert!(
        c_res.is_err(),
        "consent must reject &jk m@0 overlapping with &m@1"
    );
    assert!(
        b_res.is_err(),
        "borrow_checker must reject &jk m@0 overlapping with &m@1"
    );

    // Two shared borrows on HashMap + disjoint sibling struct fields MUST pass!
    let disjoint_ok = r#"
drip Pair {uwu}
    d-_-b a >_<
    d-_-b b >_<
{owo}
drip BoxedMap {uwu}
    HashMap[d-_-b, d-_-b] data >_<
    d-_-b count >_<
{owo}
cook main || {uwu}
    jk HashMap[d-_-b, d-_-b] m ~> {| 0: 10, 1: 20 |} >_<
    fr &d-_-b r0 ~> &m@0 >_<
    fr &d-_-b r1 ~> &m@1 >_<
    ngl (*r0 +_+ *r1) >_<

    jk Pair p ~> Pair {| a: 1, b: 2 |} >_<
    fr &jk d-_-b pa ~> &jk p's a >_<
    fr &jk d-_-b pb ~> &jk p's b >_<
    *pa ~> 10 >_<
    *pb ~> 20 >_<
    ngl (p's a +_+ p's b) >_<

    jk BoxedMap bm ~> BoxedMap {| data: {| 0: 7 |}, count: 1 |} >_<
    fr &d-_-b dm ~> &bm's data@0 >_<
    bm's count ~> 2 >_<
    ngl (*dm +_+ bm's count) >_<
{owo}
"#;
    run_full_check(disjoint_ok)
        .expect("shared map borrows and disjoint struct sibling fields must pass");
}

#[test]
fn test_p0_remediation_tenure_body_conformance_and_call_site_precision() {
    // 1. Body conformance: returning `@b` parameter when signature promises `@a` MUST fail.
    let bad_body_direct = r#"
cook @a @b pick |&@a d-_-b x, &@b d-_-b y| ~> &@a d-_-b {uwu}
    cooked y >_<
{owo}
"#;
    let (c_res, _) = check_consent_and_borrow(bad_body_direct);
    assert!(
        c_res.is_err(),
        "consent must reject returning @b param when return tenure is @a"
    );
    let err_msg = c_res.expect_err("expected tenure body mismatch");
    assert!(
        err_msg.contains("T-006"),
        "expected CASE #T-006 diagnostic, got: {err_msg}"
    );

    // 2. Body conformance through local alias variable.
    let bad_body_alias = r#"
cook @a @b pick_alias |&@a d-_-b x, &@b d-_-b y| ~> &@a d-_-b {uwu}
    fr &d-_-b tmp ~> y >_<
    cooked tmp >_<
{owo}
"#;
    let (c_res, _) = check_consent_and_borrow(bad_body_alias);
    assert!(
        c_res.is_err(),
        "consent must reject returning local alias of @b param as @a"
    );

    // 3. Call-site precision: `first &outer / &inner //` ties returned loan ONLY to `outer` (`@a`).
    let ok_call_site_inner_dies = r#"
cook @a @b first |&@a d-_-b x, &@b d-_-b y| ~> &@a d-_-b {uwu}
    cooked x >_<
{owo}
cook main || {uwu}
    fr d-_-b outer ~> 10 >_<
    jk &d-_-b res ~> &outer >_<
    {uwu}
        fr d-_-b inner ~> 20 >_<
        res ~> first &outer / &inner // >_<
    {owo}
    ngl *res >_<
{owo}
main // >_<
"#;
    assert_eq!(run_and_capture(ok_call_site_inner_dies), vec!["10"]);

    let ok_call_site_mutate_non_returned = r#"
cook @a @b first |&@a d-_-b x, &@b d-_-b y| ~> &@a d-_-b {uwu}
    cooked x >_<
{owo}
cook main || {uwu}
    jk d-_-b outer ~> 10 >_<
    jk d-_-b inner ~> 20 >_<
    fr &d-_-b r ~> first &outer / &inner // >_<
    inner ~> 99 >_<
    ngl (*r +_+ inner) >_<
{owo}
main // >_<
"#;
    assert_eq!(
        run_and_capture(ok_call_site_mutate_non_returned),
        vec!["109"]
    );

    // 4. Meanwhile mutating the `@a`-tied `outer` while `r` is live MUST STILL FAIL!
    let bad_call_site_mutate_returned = r#"
cook @a @b first |&@a d-_-b x, &@b d-_-b y| ~> &@a d-_-b {uwu}
    cooked x >_<
{owo}
cook main || {uwu}
    jk d-_-b outer ~> 10 >_<
    jk d-_-b inner ~> 20 >_<
    fr &d-_-b r ~> first &outer / &inner // >_<
    outer ~> 99 >_<
    ngl *r >_<
{owo}
"#;
    let (c_res, b_res) = check_consent_and_borrow(bad_call_site_mutate_returned);
    assert!(
        c_res.is_err(),
        "consent must reject mutating @a-returned outer while r is live"
    );
    assert!(
        b_res.is_err(),
        "borrow_checker must reject mutating @a-returned outer while r is live"
    );

    // 5. Passing short-lived `inner` in `@a` slot MUST STILL FAIL as dangling!
    let bad_call_site_dangling_a = r#"
cook @a @b first |&@a d-_-b x, &@b d-_-b y| ~> &@a d-_-b {uwu}
    cooked x >_<
{owo}
cook main || {uwu}
    fr d-_-b outer ~> 10 >_<
    jk &d-_-b res ~> &outer >_<
    {uwu}
        fr d-_-b inner ~> 20 >_<
        res ~> first &inner / &outer // >_<
    {owo}
    ngl *res >_<
{owo}
"#;
    let (c_res, b_res) = check_consent_and_borrow(bad_call_site_dangling_a);
    assert!(
        c_res.is_err(),
        "consent must reject escaping @a-tied inner reference"
    );
    assert!(
        b_res.is_err(),
        "borrow_checker must reject escaping @a-tied inner reference"
    );
}

#[test]
fn test_p0_remediation_lock_graph_no_false_positive_on_plain_refs_but_catches_mutex_abba() {
    // Plain non-mutex borrows in opposite orders MUST NOT trigger deadlock cycle errors!
    let plain_refs_ok = r#"
cook main || {uwu}
    fr d-_-b a ~> 1 >_<
    fr d-_-b b ~> 2 >_<
    fr (&d-_-b, &d-_-b) p1 ~> (&a, &b) >_<
    ngl (*(p1's 0) +_+ *(p1's 1)) >_<
    fr (&d-_-b, &d-_-b) p2 ~> (&b, &a) >_<
    ngl (*(p2's 0) +_+ *(p2's 1)) >_<

    fr &d-_-b rx ~> &a >_<
    fr &d-_-b ry ~> &b >_<
    ngl (*rx +_+ *ry) >_<
    fr &d-_-b ry2 ~> &b >_<
    fr &d-_-b rx2 ~> &a >_<
    ngl (*rx2 +_+ *ry2) >_<
{owo}
main // >_<
"#;
    assert_eq!(run_and_capture(plain_refs_ok), vec!["3", "3", "3", "3"]);

    // Actual AB-BA `sync's mutex_lock` cycle MUST STILL BE CAUGHT!
    let mutex_deadlock = r#"
cook process || {uwu}
    fr d-_-b m1 ~> sync's mutex_new // >_<
    fr d-_-b m2 ~> sync's mutex_new // >_<
    sync's mutex_lock m1 // >_<
    sync's mutex_lock m2 // >_<
    sync's mutex_unlock m2 // >_<
    sync's mutex_unlock m1 // >_<
    sync's mutex_lock m2 // >_<
    sync's mutex_lock m1 // >_<
    sync's mutex_unlock m1 // >_<
    sync's mutex_unlock m2 // >_<
{owo}
"#;
    let (c_res, _) = check_consent_and_borrow(mutex_deadlock);
    let err = c_res.expect_err("actual AB-BA mutex lock cycle must be rejected");
    assert!(
        err.contains("DramaAlert") && err.contains("process' m1") && err.contains("process' m2"),
        "expected DramaAlert with possessive mutex names, got: {err}"
    );
}
