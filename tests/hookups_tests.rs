//! Tests for the HR-Lang hookups module system.
//!
//! Covers: manifest parsing, rename engine, bridge handle store,
//! regex crate binding, and full-pipeline integration.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

/// Run a full pipeline and return captured output lines.
fn run_program(source: &str) -> Result<Vec<String>, String> {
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

fn run_ok(source: &str) -> Vec<String> {
    match run_program(source) {
        Ok(output) => output,
        Err(e) => panic!("Expected program to succeed, got error:\n{e}\n\nSource:\n{source}"),
    }
}

// ══════════════════════════════════════════════════════════════════
// Rename Engine
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_rename_engine_builtin() {
    use hr_lang::hookups::rename::RenameEngine;

    let engine = RenameEngine::new();
    assert_eq!(engine.to_hr("new"), "ayo");
    assert_eq!(engine.to_hr("push"), "yeet");
    assert_eq!(engine.to_hr("pop"), "withdraw");
    assert_eq!(engine.to_hr("is_match"), "vibes_with");
    assert_eq!(engine.to_hr("replace_all"), "full_makeover");
}

#[test]
fn test_rename_engine_passthrough() {
    use hr_lang::hookups::rename::RenameEngine;

    let engine = RenameEngine::new();
    assert_eq!(engine.to_hr("my_custom_func"), "my_custom_func");
}

#[test]
fn test_rename_engine_reverse() {
    use hr_lang::hookups::rename::RenameEngine;

    let engine = RenameEngine::new();
    assert_eq!(engine.to_rust("ayo"), "new");
    assert_eq!(engine.to_rust("yeet"), "push");
    assert_eq!(engine.to_rust("full_makeover"), "replace_all");
}

#[test]
fn test_rename_engine_overrides() {
    use std::collections::HashMap;

    use hr_lang::hookups::rename::RenameEngine;

    let mut engine = RenameEngine::new();
    let mut overrides = HashMap::new();
    overrides.insert("new".to_string(), "birth".to_string());
    overrides.insert("zap".to_string(), "electrocute".to_string());
    engine.apply_overrides(&overrides);

    assert_eq!(engine.to_hr("new"), "birth");
    assert_eq!(engine.to_hr("zap"), "electrocute");
    assert_eq!(engine.to_rust("birth"), "new");
}

// ══════════════════════════════════════════════════════════════════
// Manifest Parsing
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_manifest_parse_flings() {
    use hr_lang::hookups::manifest::HookupsManifest;

    let toml_str = r#"
[flings.regex]
version = "1"
as = "rx"

[flings.serde_json]
version = "1"
as = "json"
features = ["preserve_order"]

[rename]
"new" = "ayo"
"#;

    let manifest = HookupsManifest::parse(toml_str).unwrap();
    assert_eq!(manifest.module_alias("regex"), "rx");
    assert_eq!(manifest.module_alias("serde_json"), "json");
    assert_eq!(manifest.module_alias("unknown"), "unknown");
    assert_eq!(manifest.rename.get("new"), Some(&"ayo".to_string()));
}

#[test]
fn test_manifest_parse_exports() {
    use hr_lang::hookups::manifest::HookupsManifest;

    let toml_str = r#"
[exports]
name = "my-hr-lib"
version = "1.0.0"

[exports.modules]
"examples/factorial.hr" = { functions = ["factorial"], as = "math" }
"#;

    let manifest = HookupsManifest::parse(toml_str).unwrap();
    let exports = manifest.exports.unwrap();
    assert_eq!(exports.name.as_deref(), Some("my-hr-lib"));
    let math = exports.modules.get("examples/factorial.hr").unwrap();
    assert_eq!(math.alias.as_deref(), Some("math"));
    assert_eq!(math.functions, vec!["factorial"]);
}

#[test]
fn test_manifest_fling_renames() {
    use hr_lang::hookups::manifest::HookupsManifest;

    let toml_str = r#"
[flings.regex]
version = "1"
as = "rx"
expose = ["new -> ayo", "Regex::is_match -> vibes_with", "just_expose"]
"#;

    let manifest = HookupsManifest::parse(toml_str).unwrap();
    let renames = manifest.fling_renames("regex");
    assert_eq!(renames.get("new"), Some(&"ayo".to_string()));
    assert_eq!(renames.get("is_match"), Some(&"vibes_with".to_string()));
    assert!(!renames.contains_key("just_expose"));
}

// ══════════════════════════════════════════════════════════════════
// Bridge Handle Store
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_bridge_store_and_retrieve() {
    use hr_lang::hookups::bridge;

    let id = bridge::store_object(String::from("test_value"));
    assert!(id >= 1_000_000);
    let retrieved = bridge::get_object::<String>(id).unwrap();
    assert_eq!(*retrieved, "test_value");
    bridge::remove_object(id);
}

#[test]
fn test_bridge_type_mismatch() {
    use hr_lang::hookups::bridge;

    let id = bridge::store_object(42_i32);
    assert!(bridge::get_object::<String>(id).is_none());
    bridge::remove_object(id);
}

// ══════════════════════════════════════════════════════════════════
// Regex Binding — direct API
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_rx_vibes_with_inline_pattern() {
    let src = r#"
        ngl rx' vibes_with {{\d+}} / {{hello 42 world}} // >_<
        ngl rx' vibes_with {{\d+}} / {{no numbers here}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah"]);
}

#[test]
fn test_rx_vibes_with_precompiled() {
    let src = r#"
        jk result ~> rx' ayo {{\d+}} // >_<
        vibe_check result {uwu}
            |> nice(handle) => {uwu}
                ngl rx' vibes_with handle / {{abc 123}} // >_<
                rx' ghost handle // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_rx_sus_find() {
    let src = r#"
        jk m ~> rx' sus {{\d+}} / {{score: 99 points}} // >_<
        vibe_check m {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{none}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["99"]);
}

#[test]
fn test_rx_sus_no_match() {
    let src = r#"
        jk m ~> rx' sus {{\d+}} / {{no numbers}} // >_<
        vibe_check m {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{nothing}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["nothing"]);
}

#[test]
fn test_rx_mega_sus_find_all() {
    let src = r#"
        jk matches ~> rx' mega_sus {{\d+}} / {{a1 b22 c333}} // >_<
        ngl matches >_<
        ngl #matches >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["[1, 22, 333]", "3"]);
}

#[test]
fn test_rx_makeover_replace() {
    let src = r#"
        ngl rx' makeover {{\d+}} / {{hello 42 world}} / {{XX}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["hello XX world"]);
}

#[test]
fn test_rx_full_makeover_replace_all() {
    let src = r#"
        ngl rx' full_makeover {{\d+}} / {{a1 b2 c3}} / {{N}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["aN bN cN"]);
}

#[test]
fn test_rx_break_up_split() {
    let src = r#"
        jk parts ~> rx' break_up {{[,;]\s*}} / {{a, b; c, d}} // >_<
        ngl parts >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["[a, b, c, d]"]);
}

#[test]
fn test_rx_ayo_bad_pattern() {
    let src = r#"
        jk result ~> rx' ayo {{[invalid}} // >_<
        vibe_check result {uwu}
            |> nice(h) => ngl {{ok}} >_< xD
            |> dang(e) => ngl {{error}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["error"]);
}

#[test]
fn test_rx_captures_groups() {
    let src = r#"
        jk caps ~> rx' busted {{(\w+)@(\w+)}} / {{user@host}} // >_<
        vibe_check caps {uwu}
            |> bet(groups) => ngl #groups >_< xD
            |> nope => ngl {{no match}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    // 3 groups: full match + 2 capture groups
    assert_eq!(out, vec!["3"]);
}

// ══════════════════════════════════════════════════════════════════
// Integration — stdlib still works alongside hookups
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_stdlib_still_works_with_hookups() {
    let src = r#"
        ngl math's abs 0 -_- 42 // >_<
        ngl rx' vibes_with {{\d+}} / {{42}} // >_<
        ngl fax' file_exists {{/nonexistent/path}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42", "love", "nah"]);
}

#[test]
fn test_rx_combined_with_string_ops() {
    let src = r#"
        jk text ~> {{Hello World 123 Test 456}} >_<
        jk numbers ~> rx' mega_sus {{\d+}} / text // >_<
        ngl numbers' join {{, }} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["123, 456"]);
}
