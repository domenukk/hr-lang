//! Tests for the HR-Lang linter — making sure HR catches every violation.

use hr_lang::{
    lexer::tokenize,
    linter::{lint, LintSeverity},
    parser::parse,
};

/// Helper: lex + parse a source string, returning the program.
fn parse_ok(src: &str) -> hr_lang::ast::Program {
    let tokens = tokenize(src).expect("lexer failed");
    parse(tokens).expect("parser failed")
}

/// Helper: lint source and return only diagnostics matching `rule_name`.
fn lint_rule(src: &str, rule_name: &str) -> Vec<hr_lang::linter::LintDiagnostic> {
    let program = parse_ok(src);
    lint(&program)
        .into_iter()
        .filter(|d| d.rule_name == rule_name)
        .collect()
}

// ── Unused Variables ────────────────────────────────────────────

#[test]
fn test_lint_unused_variable_detected() {
    let src = "cook main || {uwu} fr d-_-b x ~> 5 >_< {owo}";
    let diags = lint_rule(src, "unused-variable");
    assert_eq!(diags.len(), 1, "Expected 1 unused-variable warning");
    assert_eq!(diags[0].severity, LintSeverity::Warning);
    assert!(
        diags[0].message.contains("collecting a paycheck"),
        "Message should be HR-themed: {}",
        diags[0].message
    );
}

#[test]
fn test_lint_used_variable_not_flagged() {
    let src = "cook main || {uwu} fr d-_-b x ~> 5 >_< ngl x >_< {owo}";
    let diags = lint_rule(src, "unused-variable");
    assert!(diags.is_empty(), "Used variable should not trigger lint");
}

#[test]
fn test_lint_underscore_prefixed_variable_ignored() {
    let src = "cook main || {uwu} fr d-_-b _unused ~> 5 >_< {owo}";
    let diags = lint_rule(src, "unused-variable");
    assert!(
        diags.is_empty(),
        "Variables prefixed with _ should not trigger unused-variable lint"
    );
}

// ── Unreachable Code ────────────────────────────────────────────

#[test]
fn test_lint_unreachable_after_return() {
    let src = "cook foo || ~> d-_-b {uwu} cooked 42 >_< ngl 99 >_< {owo}";
    let diags = lint_rule(src, "unreachable-code");
    assert_eq!(diags.len(), 1, "Expected 1 unreachable-code error");
    assert_eq!(diags[0].severity, LintSeverity::Error);
    assert!(
        diags[0].message.contains("called in sick"),
        "Message should be HR-themed: {}",
        diags[0].message
    );
}

#[test]
fn test_lint_unreachable_after_break() {
    let src = "yolo {uwu} dip >_< ngl 1 >_< {owo}";
    let diags = lint_rule(src, "unreachable-code");
    assert_eq!(
        diags.len(),
        1,
        "Expected 1 unreachable-code error after break"
    );
}

#[test]
fn test_lint_no_unreachable_without_terminal() {
    let src = "cook foo || {uwu} ngl 1 >_< ngl 2 >_< {owo}";
    let diags = lint_rule(src, "unreachable-code");
    assert!(diags.is_empty(), "No unreachable code expected");
}

// ── Empty Blocks ────────────────────────────────────────────────

#[test]
fn test_lint_empty_if_block() {
    let src = "vibe love {uwu} {owo}";
    let diags = lint_rule(src, "empty-block");
    assert_eq!(diags.len(), 1, "Expected 1 empty-block warning for if");
    assert_eq!(diags[0].severity, LintSeverity::Warning);
    assert!(
        diags[0].message.contains("no employees"),
        "Message should be HR-themed: {}",
        diags[0].message
    );
}

#[test]
fn test_lint_empty_while_block() {
    let src = "doomscroll love {uwu} {owo}";
    let diags = lint_rule(src, "empty-block");
    assert_eq!(diags.len(), 1, "Expected 1 empty-block warning for while");
}

#[test]
fn test_lint_non_empty_block_not_flagged() {
    let src = "vibe love {uwu} ngl 1 >_< {owo}";
    let diags = lint_rule(src, "empty-block");
    assert!(diags.is_empty(), "Non-empty block should not trigger lint");
}

// ── Overly Long Functions ───────────────────────────────────────

#[test]
fn test_lint_overly_long_function() {
    // Generate a function with >50 print statements.
    let mut stmts = String::new();
    for i in 0..55 {
        stmts.push_str(&format!("ngl {i} >_<\n"));
    }
    let mut src = String::from("cook big_func || {uwu} ");
    src.push_str(&stmts);
    src.push_str(" {owo}");
    let diags = lint_rule(&src, "overly-long-function");
    assert_eq!(diags.len(), 1, "Expected 1 overly-long-function warning");
    assert_eq!(diags[0].severity, LintSeverity::Warning);
    assert!(
        diags[0].message.contains("too many jobs"),
        "Message should be HR-themed: {}",
        diags[0].message
    );
}

#[test]
fn test_lint_short_function_not_flagged() {
    let src = "cook small || {uwu} ngl 1 >_< {owo}";
    let diags = lint_rule(src, "overly-long-function");
    assert!(diags.is_empty(), "Short function should not trigger lint");
}

// ── Missing Type Annotations ────────────────────────────────────

#[test]
fn test_lint_missing_type_annotation() {
    // `jk x ~> 10 >_<` has no type annotation (ty: None)
    let src = "jk x ~> 10 >_<";
    let diags = lint_rule(src, "missing-type-annotation");
    assert_eq!(diags.len(), 1, "Expected 1 missing-type-annotation warning");
    assert_eq!(diags[0].severity, LintSeverity::Warning);
    assert!(
        diags[0].message.contains("paperwork"),
        "Message should be HR-themed: {}",
        diags[0].message
    );
}

#[test]
fn test_lint_with_type_annotation_not_flagged() {
    let src = "fr d-_-b x ~> 10 >_<";
    let diags = lint_rule(src, "missing-type-annotation");
    assert!(diags.is_empty(), "Typed variable should not trigger lint");
}

// ── Shadowed Variables ──────────────────────────────────────────

#[test]
fn test_lint_shadowed_variable() {
    let src = "cook main || {uwu} fr d-_-b x ~> 1 >_< fr d-_-b x ~> 2 >_< ngl x >_< {owo}";
    let diags = lint_rule(src, "shadowed-variable");
    assert_eq!(diags.len(), 1, "Expected 1 shadowed-variable warning");
    assert_eq!(diags[0].severity, LintSeverity::Warning);
    assert!(
        diags[0].message.contains("HR nightmare"),
        "Message should be HR-themed: {}",
        diags[0].message
    );
}

#[test]
fn test_lint_no_shadow_different_names() {
    let src =
        "cook main || {uwu} fr d-_-b x ~> 1 >_< fr d-_-b y ~> 2 >_< ngl x >_< ngl y >_< {owo}";
    let diags = lint_rule(src, "shadowed-variable");
    assert!(
        diags.is_empty(),
        "Different names should not trigger shadow lint"
    );
}

#[test]
fn test_lint_underscore_shadow_not_flagged() {
    let src = "cook main || {uwu} fr d-_-b _x ~> 1 >_< fr d-_-b _x ~> 2 >_< {owo}";
    let diags = lint_rule(src, "shadowed-variable");
    assert!(
        diags.is_empty(),
        "Underscore-prefixed variables should not trigger shadow lint"
    );
}

// ── Integration: Multiple rules at once ─────────────────────────

#[test]
fn test_lint_multiple_issues_in_one_program() {
    // Has: unused variable, empty else block, missing type annotation.
    let src = "cook main || {uwu} jk unused_var ~> 5 >_< vibe love {uwu} ngl 1 >_< {owo} mid {uwu} {owo} {owo}";
    let program = parse_ok(src);
    let all_diags = lint(&program);

    let rules_found: Vec<&str> = all_diags.iter().map(|d| d.rule_name).collect();
    assert!(
        rules_found.contains(&"unused-variable"),
        "Should detect unused variable, got rules: {rules_found:?}"
    );
    assert!(
        rules_found.contains(&"missing-type-annotation"),
        "Should detect missing type annotation, got rules: {rules_found:?}"
    );
    assert!(
        rules_found.contains(&"empty-block"),
        "Should detect empty block, got rules: {rules_found:?}"
    );
}

#[test]
fn test_lint_clean_program_no_diagnostics() {
    let src = "cook main || {uwu} ngl 42 >_< {owo}";
    let program = parse_ok(src);
    let diags = lint(&program);
    assert!(
        diags.is_empty(),
        "Clean program should produce no diagnostics"
    );
}

// ── Diagnostics are sorted by location ──────────────────────────

#[test]
fn test_lint_diagnostics_sorted_by_line() {
    // Two issues across multiple lines — verify sorted.
    let src = "jk a ~> 1 >_<\njk b ~> 2 >_<";
    let program = parse_ok(src);
    let diags = lint(&program);

    for window in diags.windows(2) {
        assert!(
            (window[0].span.line, window[0].span.col) <= (window[1].span.line, window[1].span.col),
            "Diagnostics should be sorted by location"
        );
    }
}

// ── Match Arm Reachability & Wildcards ───────────────────────────

#[test]
fn test_lint_unreachable_match_arm_after_wildcard() {
    let src = r#"
        cook main || {uwu}
            fr d-_-b x ~> 42 >_<
            vibe_check x {uwu}
                |> _ => ngl 1 >_< xD
                |> 42 => ngl 2 >_< xD
            {owo}
        {owo}
    "#;
    let program = parse_ok(src);
    let diags = lint(&program);
    let unreachable_arms: Vec<_> = diags
        .iter()
        .filter(|d| d.rule_name == "unreachable-match-arm")
        .collect();
    assert_eq!(
        unreachable_arms.len(),
        1,
        "Expected 1 unreachable match arm error"
    );
    assert_eq!(unreachable_arms[0].severity, LintSeverity::Error);
}

#[test]
fn test_lint_unreachable_match_arm_after_ident() {
    let src = r#"
        cook main || {uwu}
            fr d-_-b x ~> 42 >_<
            vibe_check x {uwu}
                |> val => ngl val >_< xD
                |> 42 => ngl 2 >_< xD
            {owo}
        {owo}
    "#;
    let program = parse_ok(src);
    let diags = lint(&program);
    let unreachable_arms: Vec<_> = diags
        .iter()
        .filter(|d| d.rule_name == "unreachable-match-arm")
        .collect();
    assert_eq!(
        unreachable_arms.len(),
        1,
        "Expected 1 unreachable match arm error"
    );
}

// ── Corporate Naming Policy ─────────────────────────────────────

#[test]
fn test_lint_corporate_naming_policy() {
    let src = "cook main || {uwu} fr d-_-b foo ~> 42 >_< {owo}";
    let diags = lint_rule(src, "corporate-naming-policy");
    assert_eq!(diags.len(), 1, "Expected 1 corporate-naming-policy warning");
    assert!(
        diags[0].message.contains("unprofessional language"),
        "Message should mention HR policy: {}",
        diags[0].message
    );
}

// ── Workload Balance ────────────────────────────────────────────

#[test]
fn test_lint_workload_balance() {
    let mut src = String::from("drip HugeStruct {uwu}\n");
    for i in 0..12 {
        src.push_str(&format!("    d-_-b field{i} >_<\n"));
    }
    src.push_str("{owo}\n");
    let diags = lint_rule(&src, "workload-balance");
    assert_eq!(diags.len(), 1, "Expected 1 workload-balance warning");
    assert!(
        diags[0].message.contains("too many responsibilities"),
        "Message should mention HR workload alert: {}",
        diags[0].message
    );
}

// ── Excessive Complaints & Unhandled Dang ────────────────────────

#[test]
fn test_lint_excessive_complaints() {
    let src = r#"
        drip TroubledDepartment {uwu}
            d-_-b complaint1,
            d-_-b complaint2,
            d-_-b complaint3,
            d-_-b complaint4
        {owo}
    "#;
    let diags = lint_rule(src, "excessive-complaints");
    assert_eq!(diags.len(), 1, "Expected 1 excessive-complaints warning");
    assert!(diags[0].message.contains("Excessive grievance tracking"));
}

#[test]
fn test_lint_unhandled_dang() {
    let src = r#"
        cook main || {uwu}
            jk res ~> dang({{critical error}}) >_<
            vibe_check res {uwu}
                |> dang(_) => {uwu} {owo} xD
            {owo}
        {owo}
    "#;
    let diags = lint_rule(src, "unhandled-dang");
    assert_eq!(diags.len(), 1, "Expected 1 unhandled-dang warning");
    assert!(diags[0].message.contains("Unhandled 'dang'"));
}

#[test]
fn test_lint_mandatory_vacation_policy() {
    // Unbounded yolo loop with no exit
    let src_unbounded = r#"
        cook workaholic || {uwu}
            yolo {uwu}
                ngl {{working forever}} >_<
            {owo}
        {owo}
    "#;
    let diags = lint_rule(src_unbounded, "mandatory-vacation-policy");
    assert_eq!(
        diags.len(),
        1,
        "Expected 1 mandatory-vacation-policy warning"
    );
    assert!(diags[0].message.contains("Unbounded shift detected"));

    // Bounded yolo loop with dip (break)
    let src_bounded = concat!(
        r#"
        cook responsible_employee || {uwu}
            jk hours ~> 0 >_<
            yolo {uwu}
                vibe hours "#,
        "=_=",
        r#" 8 {uwu}
                    dip >_<
                {owo}
                hours ~> hours +_+ 1 >_<
            {owo}
        {owo}
    "#
    );
    let diags_bounded = lint_rule(src_bounded, "mandatory-vacation-policy");
    assert!(
        diags_bounded.is_empty(),
        "Loop with dip should not be flagged"
    );
}
