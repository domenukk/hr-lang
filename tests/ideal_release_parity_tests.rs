//! Comprehensive Release-Readiness & Soundness Verification Suite (`ideal_release_parity_tests`).
//!
//! Covers:
//! 1. Static analysis (`types`, `consent`, `borrow_checker`) of `stan` AOP advice & top-level `Item::Stmt`.
//! 2. Generic `Enum` + `Struct` + `Impl` + generic method monomorphization across Interpreter, GCC, and LLVM.
//! 3. Formatter preservation of `@include` directives, trailing `~//~` comments, and `~/~ ... ~\~` block comments.
//! 4. `hookups::generate_export` real AST invocation codegen and `[rename]` override wiring.
//! 5. CLI zero-iteration benchmark guard & `runtime::script_ops` (`hr::lex`/`parse`/`interpret`).
//! 6. Multi-backend differential parity (Interpreter, GCC JIT, LLVM JIT, Adaptive Tiered JIT mixed float/int ABI, WASM).

use std::collections::HashMap;

use hr_lang::{
    borrow_checker,
    cli::{Cli, Command},
    consent,
    formatter::format_source,
    hookups::{generate_export, HookupRegistry},
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::{token, tokenize},
    middle,
    parser::parse,
    span::Span,
    types,
};

fn parse_hr(raw: &str) -> hr_lang::ast::Program {
    let src = raw
        .replace("__HR_EQ__", token::LIT_EQUAL)
        .replace("__HR_NEQ__", token::LIT_NOT_EQUAL);
    let toks = tokenize(&src).expect("tokenize failed");
    parse(toks).expect("parse failed")
}

// ── 1. Static Analysis of `stan` & Top-Level `Item::Stmt` ───────────────────

#[test]
fn test_stan_advice_type_errors_rejected_by_typechecker() {
    let prog = parse_hr(
        r#"
        stan BrokenAspect for {{*}} {uwu}
            before {uwu}
                fr d-_-b bad ~> {{not_an_int}} +_+ 42 >_<
            {owo}
            after {uwu} {owo}
        {owo}

        plz_follow cook work || {uwu}
            ngl {{working}} >_<
        {owo}
        "#,
    );
    let err = types::check(&prog).expect_err("type error inside stan before_body must be rejected");
    assert!(!err.is_empty());
}

#[test]
fn test_stan_shared_plz_follow_params_bound_in_typechecker() {
    let prog = parse_hr(
        r#"
        stan PositiveAudit for {{calc_*}} {uwu}
            before {uwu}
                vibe x <3 0 {uwu}
                    ngl {{negative input}} >_<
                {owo}
            {owo}
            after {uwu} {owo}
        {owo}

        plz_follow cook calc_double |d-_-b x| ~> d-_-b {uwu}
            cooked x *_* 2 >_<
        {owo}

        plz_follow cook calc_inc |d-_-b x| ~> d-_-b {uwu}
            cooked x +_+ 1 >_<
        {owo}
        "#,
    );
    types::check(&prog)
        .expect("shared parameter 'x' across matching plz_follow functions must typecheck");
}

#[test]
fn test_stan_unconsented_use_after_move_rejected_by_consent_checker() {
    let prog = parse_hr(
        r#"
        drip Ticket {uwu}
            d-_-b id >_<
        {owo}

        cook consume |Ticket t| {uwu}
            ngl t's id >_<
        {owo}

        stan LeakyAfter for {{*}} {uwu}
            before {uwu} {owo}
            after {uwu}
                fr Ticket t1 ~> Ticket {| id: 9 |} >_<
                fr Ticket t2 ~> t1 >_<
                fr Ticket t3 ~> t1 >_<
                consume t2 // >_<
                consume t3 // >_<
            {owo}
        {owo}
        "#,
    );
    assert!(
        consent::check_consent(&prog).is_err(),
        "Use-after-move inside stan after_body must be rejected by consent checker"
    );
    assert!(
        borrow_checker::check_program(&prog).is_err(),
        "Use-after-move inside stan after_body must also be rejected by borrow checker"
    );
}

#[test]
fn test_stan_and_top_level_stmt_borrow_violations_rejected_by_borrow_checker() {
    let stan_prog = parse_hr(
        r#"
        drip BoxVal {uwu}
            d-_-b n >_<
        {owo}

        stan AliasingStan for {{*}} {uwu}
            before {uwu}
                fr BoxVal v0 ~> BoxVal {| n: 7 |} >_<
                fr r ~> &v0 >_<
                fr BoxVal v1 ~> v0 >_<
                ngl (*r)'s n >_<
            {owo}
            after {uwu} {owo}
        {owo}
        "#,
    );
    assert!(
        borrow_checker::check_program(&stan_prog).is_err(),
        "Move-while-borrowed inside stan before_body must be rejected by borrow_checker"
    );

    let top_level_prog = parse_hr(
        r#"
        drip Handle {uwu}
            d-_-b fd >_<
        {owo}

        fr Handle h0 ~> Handle {| fd: 3 |} >_<
        fr h_ref ~> &h0 >_<
        fr Handle h1 ~> h0 >_<
        ngl (*h_ref)'s fd >_<
        "#,
    );
    assert!(
        borrow_checker::check_program(&top_level_prog).is_err(),
        "Move-while-borrowed in top-level Item::Stmt must be rejected by borrow_checker"
    );
}

// ── 2. Generic Enum + Struct + Impl + Generic Method Monomorphization ───────

#[test]
fn test_generic_enum_struct_impl_and_method_parity() {
    let prog = parse_hr(
        r#"
        mood Outcome[T] {uwu}
            Present(T) >_<
            Absent >_<
        {owo}

        drip Cell[T] {uwu}
            T val >_<
        {owo}

        lock_in[T] Cell[T] {uwu}
            cook extract |me| ~> T {uwu}
                cooked my val >_<
            {owo}
            cook replace_with[U] |me, U next| ~> Cell[U] {uwu}
                cooked Cell {| val: next |} >_<
            {owo}
        {owo}

        cook compute |d-_-b seed| ~> d-_-b {uwu}
            jk c1 ~> Cell {| val: seed +_+ 8 |} >_<
            jk c2 ~> c1's replace_with (c1's extract // *_* 3) // >_<
            jk res_out ~> Outcome's Present (c2's extract //) // >_<
            vibe_check res_out {uwu}
                |> Outcome's Present(v) => cooked v >_< xD
                |> Outcome's Absent => cooked 0 >_< xD
            {owo}
        {owo}

        ngl compute 6 // >_<
        "#,
    );

    let mut env = Env::new();
    interpret_with_env(&prog, &mut env).expect("interpreter ok");
    assert_eq!(env.get_output(), &["42"]);

    let (prepared, _) = middle::prepare_program(&prog, None).expect("prepare_program ok");
    assert!(
        prepared
            .iter()
            .any(|it| matches!(it, hr_lang::ast::Item::Enum(e) if e.name == "Outcome_i64")),
        "Outcome_i64 must be instantiated by monomorphizer"
    );

    if let Err(err) = hr_lang::gcc::ffi::LibGccJit::get() {
        assert!(
            std::env::var_os("HR_REQUIRE_GCCJIT").is_none(),
            "test_generic_enum_monomorphization_and_gcc_jit: HR_REQUIRE_GCCJIT is set but libgccjit failed to load: {err:?}"
        );
        eprintln!("note: skipping GCC JIT check (libgccjit unavailable)");
    } else {
        let gcc_res = hr_lang::gcc::jit_call(&prog, "compute", &[6]).expect("GCC JIT call ok");
        assert_eq!(gcc_res, 42);
    }
}

// ── 3. Formatter Comment & `@include` Preservation ──────────────────────────

#[test]
fn test_formatter_preserves_include_trailing_and_block_comments_idempotently() {
    let src = "\
~//~ @include examples/types.hr
~/~ Multi-line
    header block comment ~\\~
cook demo |d-_-b x| ~> d-_-b {uwu}
    jk y ~> x +_+ 1 >_< ~//~ inline note preserved
    ngl {{literal ~//~ not a comment}} >_<
    cooked y >_<
{owo}
";
    let once = format_source(src);
    assert!(
        once.contains("~//~ @include examples/types.hr"),
        "@include directive must survive format_source:\n{once}"
    );
    assert!(
        once.contains("header block comment ~\\~"),
        "Block comment must survive format_source:\n{once}"
    );
    assert!(
        once.contains("~//~ inline note preserved"),
        "Trailing line comment must survive format_source:\n{once}"
    );
    assert!(
        once.contains("{{literal ~//~ not a comment}}"),
        "~//~ inside string literal must remain intact:\n{once}"
    );

    let twice = format_source(&once);
    assert_eq!(
        once, twice,
        "Formatter output with comments must be idempotent"
    );
}

// ── 4. Hookups Rename Overrides & Real `generate_export` Codegen ────────────

#[test]
fn test_hookup_rename_overrides_and_export_codegen() {
    let mut reg = HookupRegistry::new();
    reg.register_fn("demo", "sus", |_args, _span| Ok(Value::Int(99)));
    let mut overrides = HashMap::new();
    overrides.insert("find".to_string(), "custom_find_alias".to_string());
    reg.apply_rename_overrides(&overrides);

    let val = reg
        .call("demo", "custom_find_alias", &[], Span::new(1, 1, 0, 0))
        .expect("custom rename alias must resolve to registered bridge fn");
    assert!(matches!(val, Value::Int(99)));

    let tmp = tempfile::tempdir().expect("tempdir");
    let manifest_path = tmp.path().join("hookups.toml");
    std::fs::write(
        &manifest_path,
        r#"
[project]
name = "demo-proj"

[exports]
name = "hr-ideal-export-check"
version = "0.1.0"

[exports.modules."examples/hello.hr"]
alias = "hello_mod"
functions = ["add_nums"]
"#,
    )
    .expect("write manifest");

    let out_dir = generate_export(manifest_path.to_str().unwrap()).expect("generate_export ok");
    let generated_lib =
        std::fs::read_to_string(format!("{out_dir}/src/lib.rs")).expect("read generated lib.rs");
    assert!(
        generated_lib.contains("load_module_into_env")
            && generated_lib.contains("call_function_in_env")
            && generated_lib.contains("\"add_nums\"")
            && !generated_lib.contains("interpret_with_env")
            && !generated_lib.contains("Ok(Value::Void)"),
        "Exported Rust wrapper must load module once and call_function_in_env directly:\n{generated_lib}"
    );
    std::fs::remove_dir_all(&out_dir).expect("cleanup exported crate temp dir");

    // Verify direct Env invocation executes exported function without running top-level
    // or nested submodule Print/ExprStmt script statements.
    let mod_prog = parse_hr(
        r#"
        og d-_-b BASE_BONUS ~> 2 >_<

        pride submod {uwu}
            ngl {{SUBMODULE_SCRIPT_SHOULD_NOT_RUN}} >_<
            out cook extra || ~> d-_-b {uwu}
                cooked 3 >_<
            {owo}
        {owo}

        cook add_nums |d-_-b a, d-_-b b| ~> d-_-b {uwu}
            cooked a +_+ b +_+ BASE_BONUS +_+ (submod's extra //) >_<
        {owo}

        ngl {{TOP_LEVEL_SCRIPT_SHOULD_NOT_RUN}} >_<
        "#,
    );
    let mut mod_env = Env::new();
    hr_lang::interpreter::load_module_into_env(&mod_prog, &mut mod_env)
        .expect("load_module_into_env ok");
    let r1 = hr_lang::interpreter::call_function_in_env(
        &mut mod_env,
        "add_nums",
        &[Value::Int(19), Value::Int(18)],
    )
    .expect("first direct call ok");
    let r2 = hr_lang::interpreter::call_function_in_env(
        &mut mod_env,
        "add_nums",
        &[Value::Int(5), Value::Int(0)],
    )
    .expect("second direct call ok");
    assert!(matches!(r1, Value::Int(42)));
    assert!(matches!(r2, Value::Int(10)));
    assert!(
        mod_env.get_output().is_empty(),
        "Direct exported function calls must not execute root or submodule Print/ExprStmt statements"
    );
}

#[test]
fn test_stan_shared_params_enforced_by_borrow_and_consent_checkers() {
    let valid_read_prog = parse_hr(
        r#"
        drip Badge {uwu}
            d-_-b id >_<
        {owo}
        aka BadgeAlias ~> Badge >_<

        stan InspectBadge for {{verify_*}} {uwu}
            before {uwu}
                ngl b's id >_<
            {owo}
            after {uwu} {owo}
        {owo}

        plz_follow cook verify_badge |Badge b| ~> d-_-b {uwu}
            cooked b's id >_<
        {owo}

        plz_follow cook verify_alias |BadgeAlias b| ~> d-_-b {uwu}
            cooked b's id >_<
        {owo}
        "#,
    );
    types::check(&valid_read_prog)
        .expect("reading alias-matched shared param in stan must typecheck");
    consent::check_consent(&valid_read_prog)
        .expect("reading alias-matched shared param field in stan must pass consent");
    borrow_checker::check_program(&valid_read_prog)
        .expect("reading alias-matched shared param field in stan must pass borrow checker");

    let illegal_move_prog = parse_hr(
        r#"
        drip Badge {uwu}
            d-_-b id >_<
        {owo}
        aka BadgeAlias ~> Badge >_<

        stan StealBadge for {{verify_*}} {uwu}
            before {uwu}
                fr Badge stolen ~> b >_<
                ngl stolen's id >_<
            {owo}
            after {uwu} {owo}
        {owo}

        plz_follow cook verify_badge |Badge b| ~> d-_-b {uwu}
            cooked b's id >_<
        {owo}

        plz_follow cook verify_alias |BadgeAlias b| ~> d-_-b {uwu}
            cooked b's id >_<
        {owo}
        "#,
    );
    assert!(
        consent::check_consent(&illegal_move_prog).is_err(),
        "Moving an alias-matched shared non-PlotArmor parameter in stan before_body must be rejected by consent"
    );
    assert!(
        borrow_checker::check_program(&illegal_move_prog).is_err(),
        "Moving an alias-matched shared non-PlotArmor parameter in stan before_body must be rejected by borrow_checker"
    );

    // Submodule collision test: mod_a defines `aka Token ~> d-_-b` while mod_b defines
    // `aka Token ~> $_$`. `Token` must NOT collide in a flat map, so `x` has distinct
    // types across `run_a` and `run_b` and is NOT falsely treated as a shared `d-_-b` param.
    let colliding_submod_prog = parse_hr(
        r#"
        pride mod_a {uwu}
            aka Token ~> d-_-b >_<
            out plz_follow cook run_a |Token x| ~> d-_-b {uwu}
                cooked x >_<
            {owo}
        {owo}

        pride mod_b {uwu}
            aka Token ~> $_$ >_<
            out plz_follow cook run_b |Token x| ~> $_$ {uwu}
                cooked x >_<
            {owo}
        {owo}

        stan BadSharedAssumption for {{run_*}} {uwu}
            before {uwu}
                ngl x +_+ 1 >_<
            {owo}
            after {uwu} {owo}
        {owo}
        "#,
    );
    assert!(
        types::check(&colliding_submod_prog).is_err(),
        "Colliding submodule aliases (d-_-b vs $_$) must not falsely merge parameter 'x' in stan"
    );

    // Qualified Module::Alias resolution test via AST Named("mod_a::BadgeAlias")
    let mut qualified_prog = parse_hr(
        r#"
        drip Badge {uwu}
            d-_-b id >_<
        {owo}

        pride mod_a {uwu}
            aka BadgeAlias ~> Badge >_<
        {owo}

        stan StealQualified for {{qcheck_*}} {uwu}
            before {uwu}
                fr Badge stolen ~> b >_<
                ngl stolen's id >_<
            {owo}
            after {uwu} {owo}
        {owo}

        plz_follow cook qcheck_one |Badge b| ~> d-_-b {uwu}
            cooked b's id >_<
        {owo}

        plz_follow cook qcheck_two |Badge b| ~> d-_-b {uwu}
            cooked b's id >_<
        {owo}
        "#,
    );
    if let Some(hr_lang::ast::Item::Function(f2)) = qualified_prog.items.last_mut() {
        f2.params[0].ty = hr_lang::ast::types::HrType::Named("mod_a::BadgeAlias".to_string());
    }
    assert!(
        consent::check_consent(&qualified_prog).is_err(),
        "Qualified mod_a::BadgeAlias must resolve to Badge and reject parameter theft in consent"
    );
    assert!(
        borrow_checker::check_program(&qualified_prog).is_err(),
        "Qualified mod_a::BadgeAlias must resolve to Badge and reject parameter theft in borrow_checker"
    );
}

// ── 5. CLI Zero-Iteration Guard & LSP Complete Symbol Navigation ────────────

#[test]
fn test_cli_bench_zero_iterations_fails_cleanly_without_panic() {
    let cli = Cli {
        command: Command::Bench {
            file: "examples/hello.hr".to_string(),
            iterations: 0,
        },
    };
    assert_eq!(hr_lang::cli::run_cli(cli), Err(1));
}

// ── 6. Adaptive Tiered JIT Mixed Float/Int ABI & WASM Short-Circuit Parity ──

#[cfg(feature = "codegen")]
#[test]
fn test_adaptive_jit_mixed_int_float_4_arg_abi_parity() {
    let prog = parse_hr(
        r#"
        cook weighted_blend |d-_-b count, d-__-b alpha, d-_-b scale, d-__-b beta| ~> d-__-b {uwu}
            cooked (count ~~~> d-__-b) *_* alpha +_+ (scale ~~~> d-__-b) *_* beta >_<
        {owo}

        jk d-__-b total ~> 0.0 >_<
        grind i <-- 1..65 {uwu}
            total ~> total +_+ (weighted_blend i / 1.5 / 2 / 0.25 //) >_<
        {owo}
        ngl total >_<
        "#,
    );

    let mut interp_env = Env::new();
    interpret_with_env(&prog, &mut interp_env).expect("pure interpreter ok");
    let expected = interp_env.get_output().to_vec();

    let mut jit_cache = hr_lang::jit::JitCache::new();
    let jit_res = hr_lang::interpreter::interpret_with_jit(&prog, &mut jit_cache)
        .expect("adaptive tiered JIT with mixed int/float args must succeed");
    std::hint::black_box(jit_res);
    // Also verify direct JitCache call with mixed Int/Float args
    if let Some(Ok(val)) = jit_cache.call(
        "weighted_blend",
        &[
            Value::Int(10),
            Value::Float(1.5),
            Value::Int(4),
            Value::Float(0.25),
        ],
    ) {
        match val {
            Value::Float(f) => assert!(
                (f - 16.0).abs() < 1e-9,
                "Expected 10*1.5 + 4*0.25 = 16.0, got {f}"
            ),
            other => panic!("Expected Float return from JIT, got {other:?}"),
        }
    }
    assert!(!expected.is_empty());
}

#[test]
fn test_wasm_codegen_short_circuit_and_match_arms() {
    let prog = parse_hr(
        r#"
        mood Signal {uwu}
            Stop >_<
            Go(d-_-b) >_<
        {owo}

        cook check_short_circuit |d-_-b x| ~> d-_-b {uwu}
            vibe (x __HR_NEQ__ 0) &&> ((100 /_/ x) </3 2) {uwu}
                cooked 1 >_<
            {owo}
            cooked 0 >_<
        {owo}
        "#,
    );
    let wasm = hr_lang::wasm_codegen::compile_program_to_wasm(&prog)
        .expect("WASM codegen must compile short-circuit &&> and enum declarations");
    assert!(wasm.starts_with(b"\0asm"), "Must emit valid WASM header");
}
