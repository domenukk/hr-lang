//! Comprehensive tests ensuring ALL .hr files in the repository can at least
//! be lexed and parsed. This is a regression guard — if any .hr file is added
//! or modified in a way that breaks lexing or parsing, these tests will catch it.

use std::path::{Path, PathBuf};

use hr_lang::{lexer::tokenize, parser::parse};

/// Lex and parse a source string, returning Ok(()) on success or a descriptive error.
fn lex_and_parse(source: &str, label: &str) -> Result<(), String> {
    let tokens = tokenize(source).map_err(|errors| {
        let msg = errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("\n  ");
        format!("Lexer errors in {label}:\n  {msg}")
    })?;
    parse(tokens).map_err(|errors| {
        let msg = errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("\n  ");
        format!("Parser errors in {label}:\n  {msg}")
    })?;
    Ok(())
}

/// Recursively collect all .hr files under a directory.
fn collect_hr_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if !dir.is_dir() {
        return files;
    }
    for entry in std::fs::read_dir(dir).expect("Failed to read directory") {
        let entry = entry.expect("Failed to read directory entry");
        let path = entry.path();
        if path.is_dir() {
            // Skip target directory
            if path.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            files.extend(collect_hr_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "hr") {
            files.push(path);
        }
    }
    files.sort();
    files
}

// ══════════════════════════════════════════════════════════════════
// 1. All examples/*.hr files must lex and parse
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_all_example_hr_files_parse() {
    let files = collect_hr_files(Path::new("examples"));
    assert!(
        !files.is_empty(),
        "Should find .hr files in the examples/ directory"
    );

    let mut failures = Vec::new();
    for path in &files {
        let label = path.display().to_string();
        let source =
            std::fs::read_to_string(path).unwrap_or_else(|e| panic!("Failed to read {label}: {e}"));
        if let Err(e) = lex_and_parse(&source, &label) {
            failures.push(e);
        }
    }

    if !failures.is_empty() {
        panic!(
            "{} of {} example .hr files failed to parse:\n\n{}",
            failures.len(),
            files.len(),
            failures.join("\n\n")
        );
    }
}

#[test]
fn test_example_file_count_is_substantial() {
    let files = collect_hr_files(Path::new("examples"));
    assert!(
        files.len() >= 20,
        "Should have at least 20 example .hr files, found {}",
        files.len()
    );
}

// ══════════════════════════════════════════════════════════════════
// 3. All projects/*.hr files must lex and parse
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_all_project_hr_files_parse() {
    let files = collect_hr_files(Path::new("projects"));
    assert!(
        !files.is_empty(),
        "Should find .hr files in the projects/ directory"
    );

    let mut failures = Vec::new();
    for path in &files {
        let label = path.display().to_string();
        let source =
            std::fs::read_to_string(path).unwrap_or_else(|e| panic!("Failed to read {label}: {e}"));
        if let Err(e) = lex_and_parse(&source, &label) {
            failures.push(e);
        }
    }

    if !failures.is_empty() {
        panic!(
            "{} of {} project .hr files failed to parse:\n\n{}",
            failures.len(),
            files.len(),
            failures.join("\n\n")
        );
    }
}

// ══════════════════════════════════════════════════════════════════
// 4. All megadrive/tests/*.hr files must lex and parse
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_all_megadrive_hr_files_parse() {
    let dir = Path::new("megadrive/tests");
    assert!(dir.is_dir(), "tracked directory megadrive/tests must exist");
    let files = collect_hr_files(dir);
    assert!(
        !files.is_empty(),
        "megadrive/tests must contain tracked .hr test programs"
    );

    let mut failures = Vec::new();
    for path in &files {
        let label = path.display().to_string();
        let source =
            std::fs::read_to_string(path).unwrap_or_else(|e| panic!("Failed to read {label}: {e}"));
        if let Err(e) = lex_and_parse(&source, &label) {
            failures.push(e);
        }
    }

    if !failures.is_empty() {
        panic!(
            "{} of {} megadrive .hr files failed to parse:\n\n{}",
            failures.len(),
            files.len(),
            failures.join("\n\n")
        );
    }
}

// ══════════════════════════════════════════════════════════════════
// 4. Comprehensive: ALL .hr files in the repository must parse
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_all_hr_files_in_repo_parse() {
    let all_files = collect_hr_files(Path::new("."));
    assert!(
        !all_files.is_empty(),
        "Should find .hr files in the repository"
    );

    let mut failures = Vec::new();
    let mut success_count = 0;
    for path in &all_files {
        let label = path.display().to_string();
        let source =
            std::fs::read_to_string(path).unwrap_or_else(|e| panic!("Failed to read {label}: {e}"));
        match lex_and_parse(&source, &label) {
            Ok(()) => success_count += 1,
            Err(e) => failures.push(e),
        }
    }

    if !failures.is_empty() {
        panic!(
            "{} of {} .hr files failed to lex/parse ({success_count} succeeded):\n\n{}",
            failures.len(),
            all_files.len(),
            failures.join("\n\n")
        );
    }

    // Ensure we're actually testing a meaningful number of files
    assert!(
        success_count >= 50,
        "Should successfully parse at least 50 .hr files, only parsed {success_count}"
    );
}

// ══════════════════════════════════════════════════════════════════
// 5. No .hr file should contain possessive grammar violations
//    (bare ' after words not ending in s/x/z/sh/ch)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_no_possessive_grammar_violations_in_parseable_files() {
    let all_files = collect_hr_files(Path::new("."));

    // For every parseable file, verify tokenization succeeds
    // (the lexer enforces possessive grammar rules)
    let mut lex_failures = Vec::new();
    for path in &all_files {
        let source = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("Failed to read tracked file {}: {e}", path.display()));
        if let Err(errors) = tokenize(&source) {
            let has_possessive_error = errors.iter().any(|e| {
                let msg = format!("{e}");
                msg.contains("possessive") || msg.contains("doesn't end in s/x/z")
            });
            if has_possessive_error {
                lex_failures.push(format!("{}: possessive grammar violation", path.display()));
            }
        }
    }

    if !lex_failures.is_empty() {
        panic!(
            "Found possessive grammar violations in {} files:\n  {}",
            lex_failures.len(),
            lex_failures.join("\n  ")
        );
    }
}
