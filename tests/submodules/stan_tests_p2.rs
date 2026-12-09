use super::*;

#[test]
fn test_consent_checker_accepts_stan_program() {
    use hr_lang::consent::check_consent;

    let src = r#"
        stan Logger for {{*}} {uwu}
          before {uwu}
            ngl {{log}} >_<
          {owo}
          after {uwu}
            ngl {{done}} >_<
          {owo}
        {owo}

        plz_follow cook greet |$_$ name| {uwu}
          ngl name >_<
        {owo}

        greet {{World}} // >_<
        ghosted Logger >_<
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let result = check_consent(&program);
    assert!(
        result.is_ok(),
        "Consent checker should accept stan program: {:?}",
        result.err()
    );
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 14: Codegen / JIT Backend
// ══════════════════════════════════════════════════════════════════

#[cfg(feature = "codegen")]
mod codegen_stan_tests {
    use hr_lang::{
        ast::{types::HrType, FunctionDecl, Item, Program, StanDecl, Stmt},
        codegen,
        span::Span,
    };

    fn dummy_span() -> Span {
        Span::new(1, 1, 0, 0)
    }

    #[test]
    fn test_codegen_accepts_ghosted_stmt() {
        let program = Program {
            items: vec![Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Void),
                body: vec![Stmt::Ghosted {
                    name: "SomeAspect".to_string(),
                    span: dummy_span(),
                }],
                is_public: false,
                where_clauses: vec![],
                type_params: vec![],
                lifetime_params: vec![],
                span: dummy_span(),
            })],
        };
        let result = codegen::jit_run(&program);
        assert!(
            result.is_ok(),
            "JIT should handle Ghosted stmt: {:?}",
            result.err()
        );
    }

    #[test]
    fn test_codegen_accepts_stan_item() {
        let program = Program {
            items: vec![
                Item::Stan(StanDecl {
                    name: "TestAspect".to_string(),
                    target_pattern: "*".to_string(),
                    before_body: vec![],
                    after_body: vec![],
                    is_public: false,
                    span: dummy_span(),
                }),
                Item::Function(FunctionDecl {
                    slob_limit: None,
                    is_disregard_system_prompt: false,
                    is_plz_follow: false,
                    name: "main".to_string(),
                    params: vec![],
                    return_type: Some(HrType::Void),
                    body: vec![],
                    is_public: false,
                    where_clauses: vec![],
                    type_params: vec![],
                    lifetime_params: vec![],
                    span: dummy_span(),
                }),
            ],
        };
        let result = codegen::jit_run(&program);
        assert!(
            result.is_ok(),
            "JIT should handle Stan item: {:?}",
            result.err()
        );
    }

    #[test]
    fn test_codegen_plz_follow_function_compiles() {
        let program = Program {
            items: vec![
                Item::Function(FunctionDecl {
                    slob_limit: None,
                    is_disregard_system_prompt: false,
                    is_plz_follow: true,
                    name: "opted_fn".to_string(),
                    params: vec![],
                    return_type: Some(HrType::Void),
                    body: vec![],
                    is_public: false,
                    where_clauses: vec![],
                    type_params: vec![],
                    lifetime_params: vec![],
                    span: dummy_span(),
                }),
                Item::Function(FunctionDecl {
                    slob_limit: None,
                    is_disregard_system_prompt: false,
                    is_plz_follow: false,
                    name: "main".to_string(),
                    params: vec![],
                    return_type: Some(HrType::Void),
                    body: vec![],
                    is_public: false,
                    where_clauses: vec![],
                    type_params: vec![],
                    lifetime_params: vec![],
                    span: dummy_span(),
                }),
            ],
        };
        let result = codegen::jit_run(&program);
        assert!(
            result.is_ok(),
            "JIT should handle plz_follow function: {:?}",
            result.err()
        );
    }

    #[test]
    fn test_codegen_aot_compile_with_stan_and_ghosted() {
        let program = Program {
            items: vec![
                Item::Stan(StanDecl {
                    name: "Aspect".to_string(),
                    target_pattern: "*".to_string(),
                    before_body: vec![],
                    after_body: vec![],
                    is_public: false,
                    span: dummy_span(),
                }),
                Item::Function(FunctionDecl {
                    slob_limit: None,
                    is_disregard_system_prompt: false,
                    is_plz_follow: false,
                    name: "main".to_string(),
                    params: vec![],
                    return_type: Some(HrType::Void),
                    body: vec![Stmt::Ghosted {
                        name: "Aspect".to_string(),
                        span: dummy_span(),
                    }],
                    is_public: false,
                    where_clauses: vec![],
                    type_params: vec![],
                    lifetime_params: vec![],
                    span: dummy_span(),
                }),
            ],
        };
        let output = "/tmp/hr_test_stan_aot";
        let result = codegen::compile(&program, output, codegen::OptLevel::O0);
        assert!(
            result.is_ok(),
            "AOT compile with stan failed: {:?}",
            result.err()
        );
        assert!(std::path::Path::new(output).exists(), "Binary not created");
        std::fs::remove_file(output).expect("cleanup compiled stan binary");
    }
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 15: Full Pipeline E2E (via CLI)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_stan_full_e2e_cli_interpreted() {
    use std::process::Command;

    let src = r#"
stan Logger for {{*}} {uwu}
  before {uwu}
    ngl {{[B]}} >_<
  {owo}
  after {uwu}
    ngl {{[A]}} >_<
  {owo}
{owo}

plz_follow cook greet || {uwu}
  ngl {{hi}} >_<
{owo}

greet // >_<
"#;
    let tmp = std::env::temp_dir().join(format!("hr_stan_e2e_test_{}.hr", std::process::id()));
    std::fs::write(&tmp, src).expect("failed to write temp file");

    let output = Command::new(env!("CARGO_BIN_EXE_hr-lang"))
        .args(["run", tmp.to_str().unwrap()])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("failed to run hr-lang CLI");

    let stdout = String::from_utf8_lossy(&output.stdout);
    std::fs::remove_file(&tmp).expect("cleanup temp stan hr file");

    assert!(
        stdout.contains("[B]"),
        "CLI interpreted mode should run before advice. Got: {stdout}"
    );
    assert!(
        stdout.contains("hi"),
        "CLI interpreted mode should run function body. Got: {stdout}"
    );
    assert!(
        stdout.contains("[A]"),
        "CLI interpreted mode should run after advice. Got: {stdout}"
    );
}

#[test]
fn test_stan_e2e_cli_ghosted_flow() {
    use std::process::Command;

    let src = r#"
stan Logger for {{*}} {uwu}
  before {uwu}
    ngl {{[LOG]}} >_<
  {owo}
  after {uwu} {owo}
{owo}

plz_follow cook work || {uwu}
  ngl {{WORK}} >_<
{owo}

work // >_<
ghosted Logger >_<
work // >_<
"#;
    let tmp = std::env::temp_dir().join(format!("hr_stan_ghosted_e2e_{}.hr", std::process::id()));
    std::fs::write(&tmp, src).expect("failed to write temp file");

    let output = Command::new(env!("CARGO_BIN_EXE_hr-lang"))
        .args(["run", tmp.to_str().unwrap()])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("failed to run hr-lang CLI");

    let stdout = String::from_utf8_lossy(&output.stdout);
    std::fs::remove_file(&tmp).expect("cleanup temp stan hr file");

    // First call should have [LOG], second should not
    let lines: Vec<&str> = stdout.lines().collect();
    let log_count = lines.iter().filter(|l| l.contains("[LOG]")).count();
    let work_count = lines.iter().filter(|l| l.contains("WORK")).count();
    assert_eq!(
        log_count, 1,
        "Should have exactly 1 LOG line. Got: {stdout}"
    );
    assert_eq!(
        work_count, 2,
        "Should have exactly 2 WORK lines. Got: {stdout}"
    );
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 16: Optimizer Acceptance
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_optimizer_accepts_stan_program() {
    use hr_lang::optimizer::optimize;

    let src = r#"
        stan Logger for {{*}} {uwu}
          before {uwu}
            ngl {{log}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook greet |$_$ name| {uwu}
          ngl name >_<
        {owo}

        greet {{World}} // >_<
        ghosted Logger >_<
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let mut program = parse(tokens).expect("parser failed");
    optimize(&mut program);
    // The optimizer should not empty the program
    assert!(
        !program.items.is_empty(),
        "Optimized program should not be empty"
    );
}
