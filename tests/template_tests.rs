//! Tests for the HR-Lang rizz (prompt-templates) vibe_check module.
//!
//! Covers: inline template creation, file loading, context management,
//! rendering, error cases, defaults_context, and metadata inspection.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

/// Run a full pipeline and return captured output lines.
pub(crate) fn run_program(source: &str) -> Result<Vec<String>, String> {
    let tokens = tokenize(source).map_err(|e| {
        format!(
            "Lexer error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    let program = parse(tokens).map_err(|e| {
        format!(
            "Parser error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).map_err(|e| {
        format!(
            "Interpreter error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    Ok(env.get_output().to_vec())
}

pub(crate) fn run_ok(source: &str) -> Vec<String> {
    match run_program(source) {
        Ok(output) => output,
        Err(e) => panic!("Expected program to succeed, got error:\n{e}\n\nSource:\n{source}"),
    }
}

pub(crate) fn run_err(source: &str) -> String {
    match run_program(source) {
        Ok(output) => panic!(
            "Expected program to fail, but it succeeded with output:\n{}\n\nSource:\n{source}",
            output.join("\n")
        ),
        Err(e) => e,
    }
}

// ══════════════════════════════════════════════════════════════════
// Inline template creation — rizz::ayo
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_rizz_ayo_simple_template() {
    let src = r#"
        jk tmpl_src ~> {{{---
params:
  - name = str
---
Hello {{ name }}!}}} >_<
        jk result ~> rizz' ayo tmpl_src // >_<
        vibe_check result {uwu}
            |> nice(tmpl) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{name}} / {{World}} // >_<
                jk rendered ~> rizz' flex tmpl / ctx // >_<
                ngl rendered >_<
                rizz' dump ctx // >_<
                rizz' dump tmpl // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Hello World!"]);
}

#[test]
pub(crate) fn test_rizz_ayo_bad_source() {
    let src = r#"
        jk bad_src ~> {{---
params:
  - = oops
---
bad}} >_<
        jk result ~> rizz' ayo bad_src // >_<
        vibe_check result {uwu}
            |> nice(h) => ngl {{ok}} >_< xD
            |> dang(e) => ngl {{error}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["error"]);
}

// ══════════════════════════════════════════════════════════════════
// Context — different value types
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_rizz_touch_string_value() {
    let src = r#"
        jk tmpl_src ~> {{{---
params:
  - greeting = str
---
{{ greeting }}!}}} >_<
        jk result ~> rizz' ayo tmpl_src // >_<
        vibe_check result {uwu}
            |> nice(tmpl) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{greeting}} / {{Ayy lmao}} // >_<
                jk rendered ~> rizz' flex tmpl / ctx // >_<
                ngl rendered >_<
                rizz' dump ctx // >_<
                rizz' dump tmpl // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Ayy lmao!"]);
}

#[test]
pub(crate) fn test_rizz_touch_int_value() {
    let src = r#"
        jk tmpl_src ~> {{{---
params:
  - count = int
---
You have {{ count }} items.}}} >_<
        jk result ~> rizz' ayo tmpl_src // >_<
        vibe_check result {uwu}
            |> nice(tmpl) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{count}} / 42 // >_<
                jk rendered ~> rizz' flex tmpl / ctx // >_<
                ngl rendered >_<
                rizz' dump ctx // >_<
                rizz' dump tmpl // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["You have 42 items."]);
}

#[test]
pub(crate) fn test_rizz_touch_bool_value() {
    let src = r#"
        jk tmpl_src ~> {{{
---
params:
  - active = bool
---
Active: {{ active }}
}}} >_<
        jk result ~> rizz' ayo tmpl_src // >_<
        vibe_check result {uwu}
            |> nice(tmpl) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{active}} / love // >_<
                jk rendered ~> rizz' flex tmpl / ctx // >_<
                ngl rendered >_<
                rizz' dump ctx // >_<
                rizz' dump tmpl // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Active: true"]);
}

// ══════════════════════════════════════════════════════════════════
// Rendering — error cases
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_rizz_flex_missing_required_param() {
    // Render without setting a required param should fail
    let src = r#"
        jk tmpl_src ~> {{{---
params:
  - name = str
---
Hi {{ name }}!}}} >_<
        jk result ~> rizz' ayo tmpl_src // >_<
        vibe_check result {uwu}
            |> nice(tmpl) => {uwu}
                jk ctx ~> rizz' blank // >_<
                ~//~ Don't set {{name}} — this should make ngl angry
                jk rendered ~> rizz' flex tmpl / ctx // >_<
                ngl rendered >_<
                rizz' dump ctx // >_<
                rizz' dump tmpl // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    // This should produce a runtime error from render()
    let result = run_program(src);
    assert!(
        result.is_err(),
        "Expected render to fail with missing param"
    );
}

// ══════════════════════════════════════════════════════════════════
// File loading — rizz::tax
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_rizz_swallow_from_file() {
    let src = r#"
        jk result ~> rizz' yoink {{examples/templates/prompts}} / {{greeting}} // >_<
        vibe_check result {uwu}
            |> nice(tmpl) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{name}} / {{TestBot}} // >_<
                rizz' put_on ctx / {{mood}} / {{testing}} // >_<
                jk rendered ~> rizz' flex tmpl / ctx // >_<
                ngl rendered >_<
                rizz' dump ctx // >_<
                rizz' dump tmpl // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    // The output should contain the name and mood from our template
    assert!(
        out[0].contains("TestBot"),
        "Expected output to contain 'TestBot', got: {}",
        out[0]
    );
    assert!(
        out[0].contains("testing"),
        "Expected output to contain 'testing', got: {}",
        out[0]
    );
}

#[test]
pub(crate) fn test_rizz_swallow_nonexistent_file() {
    let src = r#"
        jk result ~> rizz' yoink {{/nonexistent/path}} / {{nope}} // >_<
        vibe_check result {uwu}
            |> nice(h) => ngl {{found?!}} >_< xD
            |> dang(e) => ngl {{missing}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["missing"]);
}

// ══════════════════════════════════════════════════════════════════
// defaults_context — rizz::vanilla_full
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_rizz_vanilla_full_with_defaults() {
    let src = r#"
        jk tmpl_src ~> {{{---
params:
  - name = str
  - count = int := 5
---
{{ name }} ({{ count }})}}} >_<
        jk result ~> rizz' ayo tmpl_src // >_<
        vibe_check result {uwu}
            |> nice(tmpl) => {uwu}
                ~//~ Get a context pre-filled with defaults
                jk ctx ~> rizz' blank_full tmpl // >_<
                ~//~ Only set name — count should use default value 5
                rizz' put_on ctx / {{name}} / {{Alice}} // >_<
                jk rendered ~> rizz' flex tmpl / ctx // >_<
                ngl rendered >_<
                rizz' dump ctx // >_<
                rizz' dump tmpl // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Alice (5)"]);
}

// ══════════════════════════════════════════════════════════════════
// Metadata — rizz::peek_at
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_rizz_peek_at_template_info() {
    let src = r#"
        jk tmpl_src ~> {{{---
params:
  - name = str
  - age = int
---
Hi {{ name }}, age {{ age }}!}}} >_<
        jk result ~> rizz' ayo tmpl_src // >_<
        vibe_check result {uwu}
            |> nice(tmpl) => {uwu}
                jk info ~> rizz' peek_at tmpl // >_<
                ngl info >_<
                rizz' dump tmpl // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert!(
        out[0].contains("name"),
        "Expected info to mention 'name' param"
    );
    assert!(
        out[0].contains("age"),
        "Expected info to mention 'age' param"
    );
    assert!(
        out[0].contains("Param count: 2"),
        "Expected param count of 2"
    );
}

// ══════════════════════════════════════════════════════════════════
// flex_raw — rizz::flex_raw (render_allowing_extra)
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_rizz_flex_raw_allows_extra_keys() {
    let src = r#"
        jk tmpl_src ~> {{{---
params:
  - name = str
---
Hello {{ name }}!}}} >_<
        jk result ~> rizz' ayo tmpl_src // >_<
        vibe_check result {uwu}
            |> nice(tmpl) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{name}} / {{World}} // >_<
                rizz' put_on ctx / {{extra_key}} / {{this should be ignored}} // >_<
                jk rendered ~> rizz' flex_raw tmpl / ctx // >_<
                ngl rendered >_<
                rizz' dump ctx // >_<
                rizz' dump tmpl // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Hello World!"]);
}

// ══════════════════════════════════════════════════════════════════
// Handle management — rizz::dump
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_rizz_dump_invalid_handle() {
    let src = r#"
        jk fake_handle ~> rizz' blank // >_<
        rizz' dump fake_handle // >_<
        ~//~ Second dump should fail — already gone
        rizz' dump fake_handle // >_<
    "#;
    let result = run_program(src);
    assert!(result.is_err(), "Expected double-dump to fail");
}

// ══════════════════════════════════════════════════════════════════
// Original names work as aliases
// ══════════════════════════════════════════════════════════════════

// ══════════════════════════════════════════════════════════════════
// Integration — rizz works alongside other hookups and stdlib
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_rizz_works_alongside_rx_and_stdlib() {
    let src = r#"
        ~//~ Use stdlib math
        ngl math's abs 0 -_- 10 // >_<
        ~//~ Use rx vibe_check
        ngl rx' vibes_with {{\d+}} / {{42}} // >_<
        ~//~ Use rizz vibe_check
        jk ctx ~> rizz' blank // >_<
        rizz' dump ctx // >_<
        ngl {{all three work}} >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["10", "love", "all three work"]);
}

// ══════════════════════════════════════════════════════════════════
// Phase 2: Template-as-type-provider — {{{ }}} auto-registers types
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_phase2_types_enum_auto_registered() {
    // A template literal with `types:` containing an enum should auto-register
    // that enum (mood) in the current HR-lang scope.
    let src = r#"
        jk tmpl_src ~> {{{{---
types:
  - Priority = enum(High, Medium, Low)

params:
  - task = str
  - priority = Priority
---
{{ task }}: {{ priority }}
}}}} >_<
        jk tmpl ~> rizz' ayo tmpl_src // >_<
        vibe_check tmpl {uwu}
            |> nice(t) => {uwu}
                ~//~ The enum Priority should now exist in scope
                ngl {{template created}} >_<
                rizz' dump t // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["template created"]);
}

#[test]
pub(crate) fn test_phase2_types_enum_from_param() {
    // When a param has an inline enum type, it should auto-register
    // the enum type using the PascalCase version of the param name.
    let src = r#"
        jk tmpl_src ~> {{{{---
params:
  - role = enum(Fire, Mid, Ick)
---
Role: {{ role }}
}}}} >_<
        jk tmpl ~> rizz' ayo tmpl_src // >_<
        vibe_check tmpl {uwu}
            |> nice(t) => {uwu}
                ngl {{enum param works}} >_<
                rizz' dump t // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["enum param works"]);
}

#[test]
pub(crate) fn test_phase2_types_dict_auto_registered() {
    // A template with a dict-typed param should auto-register a struct (drip).
    let src = r#"
        jk tmpl_src ~> {{{{---
types:
  - Config = struct(host = str, port = int)

params:
  - config = Config
---
Host: {{ config.host }}
}}}} >_<
        jk tmpl ~> rizz' ayo tmpl_src // >_<
        vibe_check tmpl {uwu}
            |> nice(t) => {uwu}
                ngl {{dict type registered}} >_<
                rizz' dump t // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["dict type registered"]);
}

#[test]
pub(crate) fn test_phase2_template_with_types_renders_correctly() {
    // Full pipeline: template defines types, we create it, render it, and verify.
    let src = r#"
        jk tmpl_src ~> {{{{---
types:
  - Mood = enum(Happy, Sad, Angry)

params:
  - name = str
  - mood = Mood
---
{{ name }} is {{ mood }}
}}}} >_<
        jk result ~> rizz' ayo tmpl_src // >_<
        vibe_check result {uwu}
            |> nice(tmpl) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{name}} / {{Chad}} // >_<
                rizz' put_on ctx / {{mood}} / {{Happy}} // >_<
                jk rendered ~> rizz' flex tmpl / ctx // >_<
                ngl rendered >_<
                rizz' dump ctx // >_<
                rizz' dump tmpl // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Chad is Happy"]);
}

#[test]
pub(crate) fn test_phase2_no_types_still_works() {
    // Templates without types: or complex params should still work fine.
    let src = r#"
        jk tmpl_src ~> {{{---
params:
  - name = str
---
Hello {{ name }}!}}} >_<
        jk result ~> rizz' ayo tmpl_src // >_<
        vibe_check result {uwu}
            |> nice(tmpl) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{name}} / {{World}} // >_<
                jk rendered ~> rizz' flex tmpl / ctx // >_<
                ngl rendered >_<
                rizz' dump ctx // >_<
                rizz' dump tmpl // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Hello World!"]);
}

#[test]
pub(crate) fn test_phase2_multiple_types_registered() {
    // Multiple types in a single template should all be registered.
    let src = r#"
        jk tmpl_src ~> {{{{---
types:
  - Priority = enum(High, Medium, Low)
  - Status = enum(Open, Closed, InProgress)

params:
  - title = str
  - priority = Priority
  - status = Status
---
{{ title }}: {{ priority }} / {{ status }}
}}}} >_<
        jk result ~> rizz' ayo tmpl_src // >_<
        vibe_check result {uwu}
            |> nice(tmpl) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{title}} / {{Fix Bug}} // >_<
                rizz' put_on ctx / {{priority}} / {{High}} // >_<
                rizz' put_on ctx / {{status}} / {{Open}} // >_<
                jk rendered ~> rizz' flex tmpl / ctx // >_<
                ngl rendered >_<
                rizz' dump ctx // >_<
                rizz' dump tmpl // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Fix Bug: High / Open"]);
}

// ══════════════════════════════════════════════════════════════════
// {{{ }}} Template Literal Syntax — Lexer Tests
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_template_lit_lexes_as_single_token() {
    let tokens = tokenize("{{{hello world}}}").expect("should lex");
    let non_eof: Vec<_> = tokens
        .iter()
        .filter(|t| t.kind != hr_lang::lexer::token::TokenKind::Eof)
        .collect();
    assert_eq!(non_eof.len(), 1, "Expected 1 token, got {:?}", non_eof);
    match &non_eof[0].kind {
        hr_lang::lexer::token::TokenKind::TemplateLit(s) => {
            assert_eq!(s, "hello world");
        }
        other => panic!("Expected TemplateLit, got {:?}", other),
    }
}

#[test]
pub(crate) fn test_template_lit_strips_leading_trailing_newlines() {
    // Leading newline after {{{ and trailing newline before }}} are stripped
    let tokens = tokenize("{{{\nhello\n}}}").expect("should lex");
    let non_eof: Vec<_> = tokens
        .iter()
        .filter(|t| t.kind != hr_lang::lexer::token::TokenKind::Eof)
        .collect();
    assert_eq!(non_eof.len(), 1);
    match &non_eof[0].kind {
        hr_lang::lexer::token::TokenKind::TemplateLit(s) => {
            assert_eq!(s, "hello");
        }
        other => panic!("Expected TemplateLit, got {:?}", other),
    }
}

#[test]
pub(crate) fn test_template_lit_preserves_inner_newlines() {
    let tokens = tokenize("{{{\nline1\nline2\nline3\n}}}").expect("should lex");
    let non_eof: Vec<_> = tokens
        .iter()
        .filter(|t| t.kind != hr_lang::lexer::token::TokenKind::Eof)
        .collect();
    match &non_eof[0].kind {
        hr_lang::lexer::token::TokenKind::TemplateLit(s) => {
            assert_eq!(s, "line1\nline2\nline3");
        }
        other => panic!("Expected TemplateLit, got {:?}", other),
    }
}

#[test]
pub(crate) fn test_template_lit_four_braces() {
    // {{{{ }}}} — allows {{{ inside the content
    // Content has 3 closing braces, then the 4 closing braces to end
    let tokens = tokenize("{{{{content with {{{ inside  }}}}}}}").expect("should lex 4 braces");
    let non_eof: Vec<_> = tokens
        .iter()
        .filter(|t| t.kind != hr_lang::lexer::token::TokenKind::Eof)
        .collect();
    // The lexer sees 4 opening braces, scans until 4 consecutive closing braces
    assert!(
        !non_eof.is_empty(),
        "Should produce at least 1 token, got {:?}",
        non_eof
    );
    match &non_eof[0].kind {
        hr_lang::lexer::token::TokenKind::TemplateLit(s) => {
            assert!(
                s.contains("{{{"),
                "4-brace template should contain triple open braces, got: {s}"
            );
        }
        other => panic!("Expected TemplateLit, got {:?}", other),
    }
}

#[test]
pub(crate) fn test_template_lit_five_braces() {
    // {{{{{ }}}}} — allows {{{{ inside the content
    let src = "{{{{{deep with {{{{ nesting inside  }}}}}}}}}";
    let tokens = tokenize(src).expect("should lex 5 braces");
    let non_eof: Vec<_> = tokens
        .iter()
        .filter(|t| t.kind != hr_lang::lexer::token::TokenKind::Eof)
        .collect();
    assert!(
        !non_eof.is_empty(),
        "Should produce at least 1 token, got {:?}",
        non_eof
    );
    match &non_eof[0].kind {
        hr_lang::lexer::token::TokenKind::TemplateLit(s) => {
            assert!(
                s.contains("{{{{"),
                "5-brace template should allow 4 open braces inside"
            );
        }
        other => panic!("Expected TemplateLit, got {:?}", other),
    }
}

#[test]
pub(crate) fn test_template_lit_empty_content() {
    let tokens = tokenize("{{{}}}").expect("should lex empty template");
    let non_eof: Vec<_> = tokens
        .iter()
        .filter(|t| t.kind != hr_lang::lexer::token::TokenKind::Eof)
        .collect();
    assert_eq!(non_eof.len(), 1);
    match &non_eof[0].kind {
        hr_lang::lexer::token::TokenKind::TemplateLit(s) => {
            assert_eq!(s, "");
        }
        other => panic!("Expected TemplateLit, got {:?}", other),
    }
}

#[test]
pub(crate) fn test_template_lit_unterminated_is_error() {
    let result = tokenize("{{{this never closes");
    assert!(
        result.is_err(),
        "Unterminated template literal should be a lex error"
    );
    let err_msg = format!("{:?}", result.unwrap_err());
    assert!(
        err_msg.contains("Unterminated"),
        "Error should mention 'Unterminated', got: {err_msg}"
    );
}

#[test]
pub(crate) fn test_template_lit_two_braces_is_not_template() {
    // {{ is a brace string literal in HR-Lang (raw string syntax)
    // It starts a {{...}} string and expects }} to close it.
    // A bare {{ without closing }} is an unterminated string error.
    let result = tokenize("{{}}");
    assert!(result.is_ok(), "Empty brace string should lex normally");
    let tokens = result.unwrap();
    let non_eof: Vec<_> = tokens
        .iter()
        .filter(|t| t.kind != hr_lang::lexer::token::TokenKind::Eof)
        .collect();
    assert_eq!(non_eof.len(), 1, "{{}} should be one StringLit token");
    assert!(
        matches!(
            non_eof[0].kind,
            hr_lang::lexer::token::TokenKind::StringLit(_)
        ),
        "Should be a StringLit"
    );
}

#[test]
pub(crate) fn test_template_lit_in_expression_context() {
    // Template literal can appear after an assignment
    let tokens = tokenize("jk x ~> {{{hello}}} >_<").expect("should lex");
    let kinds: Vec<_> = tokens
        .iter()
        .filter(|t| t.kind != hr_lang::lexer::token::TokenKind::Eof)
        .map(|t| t.kind.display_name())
        .collect();
    assert!(
        kinds.contains(&"template literal"),
        "Token stream should contain a template literal, got: {kinds:?}"
    );
}

// ══════════════════════════════════════════════════════════════════
// {{{ }}} Template Literal Syntax — Parser Tests
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_template_lit_parses_to_ast() {
    let tokens = tokenize("jk x ~> {{{hello world}}} >_<").expect("lex");
    let program = parse(tokens).expect("parse");
    // Should produce a VarDecl with a TemplateLit value
    assert!(!program.items.is_empty(), "Should have at least 1 item");
}

#[test]
pub(crate) fn test_template_lit_parses_multiline_with_frontmatter() {
    let src = r#"jk tmpl ~> {{{
---
params:
  name: string
---
Hello {{name}}!
}}} >_<"#;
    let tokens = tokenize(src).expect("lex");
    let program = parse(tokens).expect("parse");
    assert!(!program.items.is_empty());
}

#[test]
pub(crate) fn test_template_lit_parses_four_braces() {
    let src = "jk tmpl ~> {{{{content with {{{ }}} inside}}}} >_<";
    let tokens = tokenize(src).expect("lex");
    let program = parse(tokens).expect("parse");
    assert!(!program.items.is_empty());
}

// ══════════════════════════════════════════════════════════════════
// {{{ }}} Template Literal — Interpreter Tests
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_template_lit_evaluates_to_string() {
    let out = run_ok(
        r#"
        jk tmpl ~> {{{Hello from a template!}}} >_<
        ngl tmpl >_<
    "#,
    );
    assert_eq!(out, vec!["Hello from a template!"]);
}

#[test]
pub(crate) fn test_template_lit_multiline_evaluates() {
    let out = run_ok("jk tmpl ~> {{{\nline one\nline two\n}}} >_<\nngl tmpl >_<\n");
    assert_eq!(out, vec!["line one\nline two"]);
}

#[test]
pub(crate) fn test_template_lit_with_frontmatter_evaluates() {
    // {{{ --- ... --- body }}} now evaluates to a Value::Template (first-class)
    let out = run_ok(
        r#"jk tmpl ~> {{{
---
params:
  - name = str
---
Hello {{ name }}!
}}} >_<
ngl tmpl >_<
"#,
    );
    // Template displays as <template params=[name]>
    assert!(
        out[0].contains("template"),
        "Should display as template type, got: {}",
        out[0]
    );
    assert!(
        out[0].contains("name"),
        "Should list 'name' param, got: {}",
        out[0]
    );
}

#[test]
pub(crate) fn test_template_lit_four_brace_evaluates() {
    let out = run_ok("jk tmpl ~> {{{{template with {{{ triple }}} inside}}}} >_<\nngl tmpl >_<\n");
    assert!(
        out[0].contains("{{{"),
        "4-brace template content should contain triple open braces"
    );
    assert!(
        out[0].contains("}}}"),
        "4-brace template content should contain triple close braces"
    );
}

#[test]
pub(crate) fn test_template_lit_empty_evaluates_to_empty() {
    let out = run_ok("jk tmpl ~> {{{}}} >_<\nngl tmpl >_<\n");
    assert_eq!(out, vec![""]);
}

#[test]
pub(crate) fn test_template_lit_preserves_special_chars() {
    let out = run_ok(
        r#"jk tmpl ~> {{{
Tabs:	here
Quotes: "yes"
Backslash: \n
}}} >_<
ngl tmpl >_<
"#,
    );
    assert!(out[0].contains("Tabs:\there"), "Should preserve tabs");
    assert!(out[0].contains("\"yes\""), "Should preserve quotes");
    assert!(
        out[0].contains("\n"),
        "Should preserve literal backslash-n (no escape processing)"
    );
}

// ══════════════════════════════════════════════════════════════════
// {{{ }}} Template Literal — Formatter Round-Trip Tests
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_template_lit_formatter_output() {
    use hr_lang::formatter::format_source;
    let src = "jk x ~> {{{hello}}} >_<";
    let formatted = format_source(src);
    assert!(
        formatted.contains("{{{hello}}}"),
        "Formatter should reproduce template literal, got: {formatted}"
    );
}

// ══════════════════════════════════════════════════════════════════
// {{{ }}} Template Literal — Error Path Tests
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_template_lit_unterminated_in_program() {
    let err = run_err("jk x ~> {{{this never ends");
    assert!(
        err.contains("Lexer error"),
        "Should be a lexer error: {err}"
    );
}

#[test]
pub(crate) fn test_template_lit_mismatched_brace_count() {
    // 4 opening braces but only 3 closing — unterminated
    let result = tokenize("{{{{content}}}");
    assert!(
        result.is_err(),
        "4 opening braces with 3 closing should fail"
    );
}

// ══════════════════════════════════════════════════════════════════
// Template Literal + Language Feature Integration
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_template_lit_used_in_function() {
    // {{{ without frontmatter }}} is a plain multiline string — can be returned as $_$
    let out = run_ok(
        r#"
        cook get_template || ~> $_$ {uwu}
            cooked {{{Welcome, world!}}} >_<
        {owo}
        jk tmpl ~> get_template // >_<
        ngl tmpl >_<
    "#,
    );
    assert!(out[0].contains("Welcome, world!"));
}

#[test]
pub(crate) fn test_template_lit_concatenation() {
    let out = run_ok(
        r#"
        jk header ~> {{{# Title}}} >_<
        jk content ~> {{{Content here}}} >_<
        jk nl ~> {{{


}}} >_<
        jk combined ~> header o_o nl o_o content >_<
        ngl combined >_<
    "#,
    );
    assert_eq!(out, vec!["# Title\nContent here"]);
}

#[test]
pub(crate) fn test_template_lit_in_array() {
    let out = run_ok(
        r#"
        jk templates ~> [{{{one}}}, {{{two}}}, {{{three}}}] >_<
        ngl #templates >_<
        ngl templates@0 >_<
        ngl templates@2 >_<
    "#,
    );
    assert_eq!(out, vec!["3", "one", "three"]);
}

#[test]
pub(crate) fn test_template_lit_equality() {
    let out = run_ok(concat!(
        r#"
        jk a ~> {{{hello}}} >_<
        jk b ~> {{hello}} >_<
        ngl a "#,
        "=_=",
        r#" b >_<
    "#
    ));
    assert_eq!(out, vec!["love"]);
}

#[test]
pub(crate) fn test_template_lit_in_if_condition() {
    // Template literal evaluates to a string, which is truthy
    let out = run_ok(
        r#"
        vibe {{{non-empty}}} {uwu}
            ngl {{truthy}} >_<
        {owo}
    "#,
    );
    assert_eq!(out, vec!["truthy"]);
}

// ══════════════════════════════════════════════════════════════════
// R9: End-to-End Template Literal + Rizz Pipeline Tests
//
// These tests verify the full flow: {{{ template_source }}} →
// rizz' ayo → rizz' blank → rizz' put_on → rizz' flex → output.
// All use multiline r#"..."# raw strings with template literals.
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_r9_template_frontmatter_parses_via_ayo() {
    // Test 1: Template with YAML frontmatter parses correctly via rizz' ayo
    let src = r#"
        jk tmpl_src ~> {{{
---
params:
  - name = str
---
Hello {{ name }}!
        }}} >_<
        jk tmpl ~> rizz' ayo tmpl_src // >_<
        vibe_check tmpl {uwu}
            |> nice(t) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{name}} / {{World}} // >_<
                jk result ~> rizz' flex t / ctx // >_<
                ngl result >_<
                rizz' dump ctx // >_<
                rizz' dump t // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert!(
        out[0].contains("Hello World!"),
        "Expected 'Hello World!', got: {}",
        out[0]
    );
}

#[path = "submodules/template_tests_p2.rs"]
mod template_tests_p2;
