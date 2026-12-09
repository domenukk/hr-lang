//! Comprehensive regression suite for compiler frontend, static verification,
//! optimizer, formatter, LSP, CLI, hookups export, ITP, and nested virtualization fixes.

mod compiler_frontend_and_cli_audit_ext;

use hr_lang::{
    ast::{types::HrType, Expr, Item, Stmt, StringPart},
    borrow_checker, cli, consent, formatter, interpreter,
    lexer::{self, token},
    middle, optimizer, parser, types, wasm_codegen,
};

pub(crate) fn parse_program(src: &str) -> hr_lang::ast::Program {
    let tokens = lexer::tokenize(src).expect("tokenize should succeed");
    parser::parse(tokens).expect("parse should succeed")
}

// ── [C1] Template Interpolation Static Checks, Nested Braces, Trait Desugar & Wasm ──

#[test]
fn test_c1_template_interpolation_type_consent_and_borrow_checks() {
    // 1. Direct library `types::check` rejects undefined / ill-typed expressions in `{{{ {{...}} }}}`
    let bad_type = parse_program(
        "cook main || {uwu}\n    fr $_$ msg ~> {{{result: {{1 +_+ {{oops}} }} }}} >_<\n    ngl msg >_<\n{owo}\n",
    );
    assert!(
        types::check(&bad_type).is_err(),
        "types::check must reject ill-typed template interpolation directly"
    );

    let undef_var = parse_program(
        "cook main || {uwu}\n    fr $_$ msg ~> {{{hello {{no_such_var}} }}} >_<\n    ngl msg >_<\n{owo}\n",
    );
    assert!(
        types::check(&undef_var).is_err(),
        "types::check must reject undefined identifier in template interpolation"
    );

    // 2. Direct `consent::check_consent` and `borrow_checker::check_program` reject use-after-move
    //    and aliasing violations inside `{{{ {{expr}} }}}`
    let uam_src = "\
cook main || {uwu}
    fr $_$ secret ~> {{top-secret}} >_<
    fr $_$ moved ~> secret >_<
    fr $_$ leaked ~> {{{val={{secret}} }}} >_<
    ngl moved o_o leaked >_<
{owo}
";
    let uam_prog = parse_program(uam_src);
    assert!(
        consent::check_consent(&uam_prog).is_err(),
        "consent::check_consent must catch use-after-move in TemplateLit"
    );
    assert!(
        borrow_checker::check_program(&uam_prog).is_err(),
        "borrow_checker::check_program must catch use-after-move in TemplateLit"
    );

    let alias_src = "\
cook main || {uwu}
    jk d-_-b count ~> 10 >_<
    fr r ~> &jk count >_<
    fr $_$ snap ~> {{{count={{count}} }}} >_<
    *r ~> 20 >_<
    ngl snap >_<
{owo}
";
    let alias_prog = parse_program(alias_src);
    assert!(
        consent::check_consent(&alias_prog).is_err(),
        "consent must reject reading `count` inside TemplateLit while `&jk count` is live"
    );
    assert!(
        borrow_checker::check_program(&alias_prog).is_err(),
        "borrow_checker must reject reading `count` inside TemplateLit while `&jk count` is live"
    );

    // 3. CLI `compile_pipeline` rejects ill-typed interpolation while preserving `md-tmpl` frontmatter
    assert!(cli::compile_pipeline(
        "cook main || {uwu}\n    ngl {{{bad={{missing_ident}} }}} >_<\n{owo}\n",
        "bad_interp.hr"
    )
    .is_err());

    let frontmatter_src = "\
cook main || {uwu}
    fr tmpl ~> {{{---
params:
  - user_name = str
---
Hello {{ user_name }}!}}} >_<
    ngl {{ok}} >_<
{owo}
";
    assert!(
        cli::compile_pipeline(frontmatter_src, "frontmatter_ok.hr").is_ok(),
        "md-tmpl frontmatter templates must not be treated as inline string interpolations"
    );
}

#[test]
fn test_c1_nested_brace_interpolation_trait_normalize_and_wasm_desugar() {
    // Nested `{{...}}` string inside `{{{hi {{greet {{world}} //}} }}}`
    let nested_src = "\
cook greet |$_$ who| ~> $_$ {uwu}
    cooked {{hello, }} o_o who >_<
{owo}
cook main || {uwu}
    fr $_$ out_msg ~> {{{hi {{greet {{world}} //}}!}}} >_<
    ngl out_msg >_<
{owo}
main // >_<
";
    let mut prog = cli::compile_pipeline(nested_src, "nested_tmpl.hr")
        .expect("nested template interpolation must pass compile_pipeline");
    middle::desugar_templates_and_normalize_types(&mut prog.items);

    let mut env = interpreter::env::Env::new();
    interpreter::interpret_with_env(&prog, &mut env).expect("interpret nested interpolation");
    assert_eq!(env.get_output(), &["hi hello, world!"]);

    // Verify `parse_template_interpolation_parts` handles `hi {{greet {{world}} //}}` with zero trailing space
    let parts = middle::parse_template_interpolation_parts_with_span(
        "hi {{greet {{world}} //}}",
        hr_lang::span::Span::new(0, 0, 0, 0),
    )
    .expect("nested double-brace call should parse");
    assert_eq!(parts.len(), 2);
    assert!(matches!(&parts[0], StringPart::Literal(s) if s == "hi "));
    assert!(matches!(&parts[1], StringPart::Expr(Expr::Call { .. })));

    // Verify `Item::Trait` method signatures normalize `Option[T]` / `Result[T, E]` / `Array[T]`
    let mut trait_prog = parse_program(
        "aura Repo {uwu}\n    cook fetch |me, Array[d-_-b] ids| ~> Option[$_$] >_<\n{owo}\n",
    );
    middle::desugar_templates_and_normalize_types(&mut trait_prog.items);
    let Item::Trait(tr) = &trait_prog.items[0] else {
        panic!("expected trait item");
    };
    assert_eq!(
        tr.methods[0].params[1].ty,
        HrType::Array(Box::new(HrType::Int))
    );
    assert_eq!(
        tr.methods[0].return_type,
        Some(HrType::Option(Box::new(HrType::Str)))
    );

    // Verify desugared `StringInterpolation` reaches `wasm_codegen` cleanly
    let wasm_prog = cli::compile_pipeline(
        "cook demo || ~> d-_-b {uwu}\n    fr $_$ tag ~> {{world}} >_<\n    ngl {{{hi={{tag}}!}}} >_<\n    cooked 7 >_<\n{owo}\n",
        "wasm_interp.hr",
    )
    .expect("compile_pipeline for wasm interpolation");
    let wasm_bytes = wasm_codegen::compile_program_to_wasm(&wasm_prog)
        .expect("wasm_codegen should compile desugared template interpolation");
    assert!(wasm_bytes.starts_with(b"\0asm\x01\x00\x00\x00"));
}

// ── [C2] Dangling Stack Pointer via Returned Call/MethodCall & Multi-Loan Return ──

#[test]
fn test_c2_rejects_dangling_ref_via_call_method_and_multi_branch_return() {
    // 1. Returning `id &local //` (both with 0 input refs and with an unrelated `&d-_-b ext` param)
    let call_leak_zero_in = "\
cook id |&d-_-b r| ~> &d-_-b {uwu}
    cooked r >_<
{owo}
cook leak || ~> &d-_-b {uwu}
    fr d-_-b local ~> 42 >_<
    cooked id &local // >_<
{owo}
";
    let p1 = parse_program(call_leak_zero_in);
    assert!(consent::check_consent(&p1).is_err());
    assert!(borrow_checker::check_program(&p1).is_err());

    let call_leak_with_ext = "\
cook id |&d-_-b r| ~> &d-_-b {uwu}
    cooked r >_<
{owo}
cook leak |&d-_-b ext| ~> &d-_-b {uwu}
    fr d-_-b local ~> 42 >_<
    cooked id &local // >_<
{owo}
";
    let p2 = parse_program(call_leak_with_ext);
    assert!(consent::check_consent(&p2).is_err());
    assert!(borrow_checker::check_program(&p2).is_err());

    // 2. Returning `local's as_ref //` method call borrowing a local struct
    let method_leak = "\
drip Boxed {uwu}
    d-_-b val >_<
{owo}
lock_in Boxed {uwu}
    cook as_ref |&me| ~> &d-_-b {uwu}
        cooked &my val >_<
    {owo}
{owo}
cook leak |&d-_-b ext| ~> &d-_-b {uwu}
    fr Boxed b ~> Boxed {| val: 9 |} >_<
    cooked b's as_ref // >_<
{owo}
";
    let p3 = parse_program(method_leak);
    assert!(consent::check_consent(&p3).is_err());
    assert!(borrow_checker::check_program(&p3).is_err());

    // 3. Returning non-ref call taking `&local` MUST still succeed!
    let safe_int_call = "\
cook read_it |&d-_-b r| ~> d-_-b {uwu}
    cooked *r +_+ 1 >_<
{owo}
cook ok_caller || ~> d-_-b {uwu}
    fr d-_-b local ~> 41 >_<
    cooked read_it &local // >_<
{owo}
";
    let p_safe = parse_program(safe_int_call);
    assert!(consent::check_consent(&p_safe).is_ok());
    assert!(borrow_checker::check_program(&p_safe).is_ok());

    // 4. Multi-loan return (`&*r` where one branch borrows a stack local and the other borrows a ref param)
    let multi_loan_src = "\
drip Pair {uwu}
    d-_-b x >_<
{owo}
cook bad_branch |&Pair ext, vibes pick_local| ~> &d-_-b {uwu}
    fr Pair local ~> Pair {| x: 1 |} >_<
    jk &Pair r ~> &local >_<
    vibe !> pick_local {uwu}
        r ~> &*ext >_<
    {owo}
    cooked &(*r)'s x >_<
{owo}
";
    let p_multi = parse_program(multi_loan_src);
    assert!(
        borrow_checker::check_program(&p_multi).is_err(),
        "Multi-loan return must be rejected when ANY branch originates from a stack local"
    );

    // 5. Consent `IfExpr` dangling reference detection
    let if_expr_leak = "\
cook bad_if |&d-_-b ext, vibes cond| ~> &d-_-b {uwu}
    fr d-_-b local ~> 7 >_<
    cooked vibe cond {uwu} ext >_< {owo} mid {uwu} &local >_< {owo} >_<
{owo}
";
    let p_if = parse_program(if_expr_leak);
    assert!(consent::check_consent(&p_if).is_err());
    assert!(borrow_checker::check_program(&p_if).is_err());
}

// ── [H1 & M4] Trait (`aura`) Impl Signatures, Default Params & Nested Aliases ──

#[test]
fn test_h1_and_m4_trait_signatures_default_params_and_nested_alias_validation() {
    // 1. Wrong non-self parameter type in trait impl rejected
    let bad_param_ty = parse_program(
        "\
aura Greeter {uwu}
    cook greet |&me, $_$ name| ~> $_$ >_<
{owo}
drip Bot {uwu}
    d-_-b id >_<
{owo}
lock_in Bot's Greeter {uwu}
    cook greet |&me, d-_-b name| ~> $_$ {uwu}
        cooked {{hi}} >_<
    {owo}
{owo}
",
    );
    assert!(
        types::check(&bad_param_ty).is_err(),
        "Trait impl with wrong parameter type must be rejected"
    );

    // 2. Wrong receiver mutability (`&me` vs `&jk me`) and missing receiver (static vs `&me`) rejected
    let bad_recv_mut = parse_program(
        "\
aura Reader {uwu}
    cook read |&me| ~> d-_-b >_<
{owo}
drip Cell {uwu}
    d-_-b v >_<
{owo}
lock_in Cell's Reader {uwu}
    cook read |&jk me| ~> d-_-b {uwu}
        cooked my v >_<
    {owo}
{owo}
",
    );
    assert!(
        types::check(&bad_recv_mut).is_err(),
        "Trait impl changing `&me` to `&jk me` must be rejected"
    );

    let bad_recv_static = parse_program(
        "\
aura Reader {uwu}
    cook read |&me| ~> d-_-b >_<
{owo}
drip Cell {uwu}
    d-_-b v >_<
{owo}
lock_in Cell's Reader {uwu}
    cook read || ~> d-_-b {uwu}
        cooked 0 >_<
    {owo}
{owo}
",
    );
    assert!(
        types::check(&bad_recv_static).is_err(),
        "Trait impl omitting `&me` receiver must be rejected"
    );

    // 3. Valid alias return type & `SelfType` substitution accepted
    let ok_alias_trait = parse_program(
        "\
aka Count ~> d-_-b >_<
aura Cloneable {uwu}
    cook dup |&me, Count scale| ~> me >_<
{owo}
drip Num {uwu}
    d-_-b n >_<
{owo}
lock_in Num's Cloneable {uwu}
    cook dup |&me, d-_-b scale| ~> Num {uwu}
        cooked Num {| n: my n *_* scale |} >_<
    {owo}
{owo}
",
    );
    assert!(
        types::check(&ok_alias_trait).is_ok(),
        "Trait impl matching via type alias and SelfType substitution must succeed"
    );

    // 4. Function default parameter type mismatch rejected
    let bad_default = parse_program(
        "cook add_offset |d-_-b x, d-_-b off lowkey {{not_an_int}}| ~> d-_-b {uwu}\n    cooked x +_+ off >_<\n{owo}\n",
    );
    assert!(
        types::check(&bad_default).is_err(),
        "Default parameter expression of wrong type must be rejected"
    );

    // 5. Nested unknown type inside `aka Bad ~> [NonExistent] >_<` and tuple/ref/hashmap rejected
    for bad_alias_src in [
        "aka Bad ~> [NonExistent] >_<\n",
        "aka Bad ~> (d-_-b, GhostType) >_<\n",
        "aka Bad ~> &GhostType >_<\n",
        "aka Bad ~> HashMap[$_$, GhostType] >_<\n",
        "aka Bad ~> Option[GhostType] >_<\n",
    ] {
        let mut p = parse_program(bad_alias_src);
        middle::desugar_templates_and_normalize_types(&mut p.items);
        assert!(
            types::check(&p).is_err(),
            "Nested unknown alias target must be rejected: {bad_alias_src}"
        );
    }
}

// ── [H2] Path-Sensitive Linear Capability Verification ──────────────────────────

#[test]
fn test_h2_path_sensitive_linear_capability_must_consume() {
    let single_branch_leak = parse_program(
        "\
drip LinearCap {uwu}
    d-_-b id >_<
{owo}
cook consume |LinearCap c| {uwu}
    fr LinearCap moved ~> c >_<
    cooked >_<
{owo}
cook bad_one_branch |vibes flag| {uwu}
    fr LinearCap cap ~> LinearCap {| id: 1 |} >_<
    vibe flag {uwu}
        consume cap // >_<
    {owo}
{owo}
",
    );
    let err = borrow_checker::check_program(&single_branch_leak)
        .expect_err("Consuming LinearCap on only one branch must fail");
    assert!(err
        .iter()
        .any(|e| e.message.contains("Unconsumed Linear Capability")));

    let dead_branch_leak = parse_program(
        "\
drip LinearCap {uwu}
    d-_-b id >_<
{owo}
cook consume |LinearCap c| ~> d-_-b {uwu}
    cooked c's id >_<
{owo}
cook bad_dead_branch || {uwu}
    fr LinearCap cap ~> LinearCap {| id: 2 |} >_<
    vibe nah {uwu}
        consume cap // >_<
    {owo}
{owo}
",
    );
    assert!(
        borrow_checker::check_program(&dead_branch_leak).is_err(),
        "Consuming LinearCap inside `vibe nah` without else consumption must fail"
    );

    let both_branches_ok = parse_program(
        "\
drip LinearCap {uwu}
    d-_-b id >_<
{owo}
cook consume_a |LinearCap c| ~> LinearCap {uwu}
    cooked c >_<
{owo}
cook good_both |vibes flag, LinearCap cap| ~> LinearCap {uwu}
    vibe flag {uwu}
        cooked consume_a cap // >_<
    {owo}
    mid {uwu}
        cooked cap >_<
    {owo}
{owo}
",
    );
    assert!(
        borrow_checker::check_program(&both_branches_ok).is_ok(),
        "Consuming LinearCap on every control-flow path must pass"
    );
}

// ── [H3] All 4 Optimizer Miscompilation Fixes ───────────────────────────────────

#[test]
fn test_h3_optimizer_nan_safety_licm_closure_shifts_and_crashout_struct_lit() {
    // 1. Float `NaN`: `nan -_- nan`, `nan == nan`, `nan != nan`, `nan <= nan` preserve IEEE-754 semantics
    let nan_src = format!(
        "\
cook check_nan |d-__-b nan| {{uwu}}
    fr d-__-b diff ~> nan -_- nan >_<
    fr vibes eq ~> nan {eq} nan >_<
    fr vibes ne ~> nan {ne} nan >_<
    fr vibes le ~> nan <=3 nan >_<
    fr vibes gt ~> nan </3 nan >_<
    fr vibes diff_is_nan ~> diff {ne} diff >_<
    ngl eq >_<
    ngl ne >_<
    ngl le >_<
    ngl gt >_<
    ngl diff_is_nan >_<
{{owo}}
",
        eq = token::LIT_EQUAL,
        ne = token::LIT_NOT_EQUAL,
    );
    let mut nan_prog = parse_program(&nan_src);
    types::check(&nan_prog).expect("typecheck NaN program");
    optimizer::optimize(&mut nan_prog);
    // Re-typechecking after `optimize` proves `nan -_- nan` was NOT turned into `IntLit(0)`!
    types::check(&nan_prog).expect("optimized NaN program must remain type-correct");
    let mut nan_env = interpreter::env::Env::new();
    interpreter::load_module_into_env(&nan_prog, &mut nan_env).expect("load NaN module");
    interpreter::call_function_in_env(
        &mut nan_env,
        "check_nan",
        &[interpreter::value::Value::Float(f64::NAN)],
    )
    .expect("eval check_nan(NaN)");
    assert_eq!(nan_env.get_output(), &["nah", "love", "nah", "nah", "love"]);

    // 2. LICM must NOT treat a variable mutated inside Lambda, Closure, HashMapLit, or StringInterpolation as invariant
    let licm_lambda_src = "\
cook inc_ref |&jk d-_-b r| ~> d-_-b {uwu}
    *r ~> *r +_+ 1 >_<
    cooked *r >_<
{owo}
cook check_lambda || ~> d-_-b {uwu}
    jk d-_-b k ~> 1 >_<
    jk d-_-b total ~> 0 >_<
    grind i <-- 0..3 {uwu}
        fr d-_-b snap ~> k *_* 10 >_<
        total ~> total +_+ snap >_<
        fr bump ~> \\~/ || => {uwu} k ~> k +_+ 1 >_< {owo} /~\\ >_<
        bump // >_<
    {owo}
    cooked total >_<
{owo}
cook main || {uwu}
    jk d-_-b k ~> 1 >_<
    jk d-_-b total ~> 0 >_<
    grind i <-- 0..3 {uwu}
        fr d-_-b snap ~> k *_* 10 >_<
        total ~> total +_+ snap >_<
        fr m ~> {| {{next}}: inc_ref &jk k // |} >_<
        fr $_$ interp ~> {{{after={{inc_ref &jk k //}}!}}} >_<
        ngl interp >_<
    {owo}
    ngl total >_<
{owo}
main // >_<
";
    let mut licm_prog = parse_program(licm_lambda_src);
    middle::desugar_templates_and_normalize_types(&mut licm_prog.items);
    optimizer::optimize(&mut licm_prog);
    let Item::Function(lambda_fn) = &licm_prog.items[1] else {
        panic!("expected check_lambda");
    };
    assert!(
        !lambda_fn
            .body
            .iter()
            .any(|s| matches!(s, Stmt::VarDecl { name, .. } if name == "snap")),
        "LICM must NOT hoist `snap ~> k *_* 10` when `k` is mutated inside a Lambda"
    );
    let mut licm_env = interpreter::env::Env::new();
    interpreter::interpret_with_env(&licm_prog, &mut licm_env).expect("eval LICM hashmap+interp");
    // k starts at 1 -> snap=10, inc->2, inc->3; snap=30, inc->4, inc->5; snap=50, inc->6, inc->7 => total=90!
    assert_eq!(
        licm_env.get_output(),
        &["after=3!", "after=5!", "after=7!", "90"]
    );

    // 3. LICM must NOT hoist `x <<> shift` when `shift` is non-constant or out of `0..64`
    let shift_src = "\
cook bad_shift |d-_-b n, d-_-b amt| ~> d-_-b {uwu}
    jk d-_-b acc ~> 0 >_<
    doomscroll acc <3 n {uwu}
        fr d-_-b shifted ~> 1 <<> amt >_<
        acc ~> acc +_+ shifted >_<
    {owo}
    cooked acc >_<
{owo}
";
    let mut shift_prog = parse_program(shift_src);
    optimizer::optimize(&mut shift_prog);
    let Item::Function(f) = &shift_prog.items[0] else {
        panic!("expected fn");
    };
    assert!(
        !f.body
            .iter()
            .any(|s| matches!(s, Stmt::VarDecl { name, .. } if name == "shifted")),
        "Dynamic shift `1 <<> amt` must NOT be hoisted above a zero-trip loop guard"
    );
    let mut oob_shift_prog = parse_program(
        "cook f |d-_-b n| ~> d-_-b {uwu}\n    jk d-_-b a ~> 0 >_<\n    doomscroll a <3 n {uwu}\n        fr d-_-b bad ~> 1 <<> 64 >_<\n        a ~> a +_+ bad >_<\n    {owo}\n    cooked a >_<\n{owo}\n",
    );
    optimizer::optimize(&mut oob_shift_prog);
    let Item::Function(oob_fn) = &oob_shift_prog.items[0] else {
        panic!("expected fn");
    };
    assert!(
        !oob_fn
            .body
            .iter()
            .any(|s| matches!(s, Stmt::VarDecl { name, .. } if name == "bad")),
        "Out-of-range shift `1 <<> 64` must NOT be hoisted"
    );

    // 4. `Stmt::ExprStmt { expr: StructLit }` must NOT be eliminated (preserves Crashout destructor)
    let struct_stmt_src = "\
aura Crashout {uwu}
    cook on_crashout |me| >_<
{owo}
drip Guard {uwu}
    d-_-b tag >_<
{owo}
lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu}
        ngl my tag >_<
    {owo}
{owo}
cook main || {uwu}
    Guard {| tag: 77 |} >_<
    ngl 88 >_<
{owo}
";
    let mut guard_prog = parse_program(struct_stmt_src);
    optimizer::optimize(&mut guard_prog);
    let Item::Function(main_fn) = guard_prog
        .items
        .iter()
        .find(|i| matches!(i, Item::Function(f) if f.name == "main"))
        .expect("main fn")
    else {
        panic!("expected fn");
    };
    assert!(
        main_fn
            .body
            .iter()
            .any(|s| matches!(s, Stmt::ExprStmt { expr: Expr::StructLit { name, .. }, .. } if name == "Guard")),
        "Optimizer must preserve standalone StructLit expression statement for Crashout semantics"
    );
}

// ── [H7] Formatter Multi-Line Template Preservation & Embedded `~//~` Idempotence ──

#[test]
fn test_h7_formatter_preserves_multiline_template_blanks_cr_and_embedded_comments() {
    let src = "\
~//~ real header comment
cook main || {uwu}
    fr $_$ doc ~> {{{line one



    
~//~ not a comment inside template
~/~ not a block comment ~\\~
line\rtwo}}} >_<
    fr $_$ esc ~> {{escaped \\}} ~//~ still inside string}} >_<
    ngl doc o_o esc >_<
{owo}
";
    let once = formatter::format_source(src);
    let twice = formatter::format_source(&once);
    assert_eq!(once, twice, "Formatter must be strictly idempotent");

    let reparsed = parse_program(&twice);
    let Item::Function(f) = &reparsed.items[0] else {
        panic!("expected main fn");
    };
    let Stmt::VarDecl {
        value: Expr::TemplateLit {
            source: doc_val, ..
        },
        ..
    } = &f.body[0]
    else {
        panic!("expected doc TemplateLit");
    };
    assert_eq!(
        doc_val,
        "line one\n\n\n\n    \n~//~ not a comment inside template\n~/~ not a block comment ~\\~\nline\rtwo"
    );
    assert_eq!(
        twice.matches("~//~ not a comment inside template").count(),
        1,
        "Embedded `~//~` inside template literal must never be duplicated as a comment"
    );
    assert_eq!(
        twice.matches("~//~ still inside string").count(),
        1,
        "Embedded `~//~` after escaped brace must never be duplicated as a comment"
    );
}
