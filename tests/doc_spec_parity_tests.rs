//! Bidirectional documentation, specification, EBNF grammar, CLI, and standard-library parity tests.

#[cfg(feature = "codegen")]
mod common;

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use hr_lang::{borrow_checker, consent, interpreter, lexer, parser, types};

const FORBIDDEN_SPEC_SURFACE_TYPES: &[&str] = &["Option", "Result", "Some", "None", "Ok", "Err"];
const MIN_EXPECTED_MARKDOWN_HR_SNIPPETS: usize = 24;
const VENDORED_DIR_PREFIXES: &[&str] = &[
    "target",
    "vendor",
    "cranelift-control-nostd",
    "cranelift-frontend-nostd",
];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn collect_first_party_markdown_files(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).expect("failed to read directory");
    let mut paths: Vec<PathBuf> = entries
        .map(|entry| entry.expect("failed to read dir entry").path())
        .collect();
    paths.sort();

    for path in paths {
        let meta = fs::symlink_metadata(&path).expect("failed to stat path");
        if meta.file_type().is_symlink() {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .expect("path must lie inside repo root")
            .to_string_lossy();
        if rel.starts_with('.')
            || VENDORED_DIR_PREFIXES
                .iter()
                .any(|prefix| rel == *prefix || rel.starts_with(&format!("{prefix}/")))
        {
            continue;
        }
        if meta.is_dir() {
            collect_first_party_markdown_files(&path, root, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            out.push(path);
        }
    }
}

fn extract_hr_fenced_blocks(markdown: &str) -> Vec<(usize, String)> {
    let mut blocks = Vec::new();
    let mut in_hr_block = false;
    let mut start_line = 0usize;
    let mut buf = String::new();

    for (idx, line) in markdown.lines().enumerate() {
        let trimmed = line.trim();
        if !in_hr_block {
            if trimmed == "```hr" {
                in_hr_block = true;
                start_line = idx + 1;
                buf.clear();
            }
        } else if trimmed == "```" {
            blocks.push((start_line, std::mem::take(&mut buf)));
            in_hr_block = false;
        } else {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    assert!(
        !in_hr_block,
        "unterminated ```hr fenced block starting at line {start_line}"
    );
    blocks
}

fn check_hr_snippet(label: &str, source: &str) -> hr_lang::ast::Program {
    let tokens = lexer::tokenize(source)
        .unwrap_or_else(|errs| panic!("lex failed in {label}:\n{errs:#?}\nsource:\n{source}"));
    let program = parser::parse(tokens)
        .unwrap_or_else(|errs| panic!("parse failed in {label}:\n{errs:#?}\nsource:\n{source}"));
    types::check(&program).unwrap_or_else(|errs| {
        panic!("typecheck failed in {label}:\n{errs:#?}\nsource:\n{source}")
    });
    consent::check_consent(&program)
        .unwrap_or_else(|errs| panic!("consent failed in {label}:\n{errs:#?}\nsource:\n{source}"));
    borrow_checker::check_program(&program).unwrap_or_else(|errs| {
        panic!("borrow_checker failed in {label}:\n{errs:#?}\nsource:\n{source}")
    });
    program
}

#[test]
fn test_all_markdown_hr_code_blocks_compile_and_execute() {
    let root = repo_root();
    let mut md_files = Vec::new();
    collect_first_party_markdown_files(&root, &root, &mut md_files);

    let mut total_blocks = 0usize;
    let mut readme_fib_output: Option<Vec<String>> = None;
    let mut spec_stdlib_output: Option<Vec<String>> = None;

    for md_path in &md_files {
        let rel = md_path
            .strip_prefix(&root)
            .expect("relative path")
            .to_string_lossy()
            .into_owned();
        let content =
            fs::read_to_string(md_path).unwrap_or_else(|err| panic!("failed to read {rel}: {err}"));

        for (line_no, snippet) in extract_hr_fenced_blocks(&content) {
            total_blocks += 1;
            let label = format!("{rel}:{line_no}");
            let program = check_hr_snippet(&label, &snippet);

            if rel == "README.md" && snippet.contains("eng's score //") {
                let mut env = interpreter::env::Env::new();
                interpreter::interpret_with_env(&program, &mut env)
                    .unwrap_or_else(|errs| panic!("eval failed in {label}: {errs:#?}"));
                readme_fib_output = Some(env.get_output().to_vec());
            }
            if rel == "docs/SPEC.md" && snippet.contains("fmt's format") {
                let mut env = interpreter::env::Env::new();
                interpreter::interpret_with_env(&program, &mut env)
                    .unwrap_or_else(|errs| panic!("eval failed in {label}: {errs:#?}"));
                spec_stdlib_output = Some(env.get_output().to_vec());
            }
        }
    }

    assert!(
        total_blocks >= MIN_EXPECTED_MARKDOWN_HR_SNIPPETS,
        "expected at least {MIN_EXPECTED_MARKDOWN_HR_SNIPPETS} ```hr snippets across docs, found {total_blocks}"
    );
    assert_eq!(
        readme_fib_output.as_deref(),
        Some(&["40".to_string(), "55".to_string()][..]),
        "README.md possessives/traits snippet must execute and emit [\"40\", \"55\"]"
    );
    assert_eq!(
        spec_stdlib_output.as_deref(),
        Some(&["Status: SHIP IT (42)".to_string(), "love".to_string()][..]),
        "docs/SPEC.md stdlib snippet must execute and emit expected output"
    );
}

fn extract_quoted_tokens(section: &str, quote_delim: char) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = section;
    while let Some(open) = rest.find(quote_delim) {
        let after_open = &rest[open + quote_delim.len_utf8()..];
        let Some(close) = after_open.find(quote_delim) else {
            break;
        };
        out.insert(after_open[..close].to_string());
        rest = &after_open[close + quote_delim.len_utf8()..];
    }
    out
}

#[test]
fn test_all_lexer_keywords_and_traits_align_across_token_spec_and_ebnf() {
    let root = repo_root();
    let token_rs = fs::read_to_string(root.join("src/lexer/token.rs")).expect("read token.rs");
    let spec_md = fs::read_to_string(root.join("docs/SPEC.md")).expect("read docs/SPEC.md");
    let grammar_ebnf = fs::read_to_string(root.join("grammar.ebnf")).expect("read grammar.ebnf");

    let mut lexer_keywords = BTreeSet::new();
    for line in token_rs.lines() {
        let trimmed = line.trim();
        if let Some(after_prefix) = trimmed.strip_prefix("pub const KW_") {
            if let Some((_, rhs)) = after_prefix.split_once('=') {
                let kw = rhs.trim().trim_end_matches(';').trim_matches('"');
                lexer_keywords.insert(kw.to_string());
            }
        }
    }
    assert!(
        lexer_keywords.len() >= 50,
        "expected >= 50 KW_* constants in token.rs, found {}",
        lexer_keywords.len()
    );

    let spec_kw_section = spec_md
        .split("## 2. Complete Keyword Table")
        .nth(1)
        .and_then(|s| s.split("## 3. Types & Literals").next())
        .expect("missing Section 2 in docs/SPEC.md");
    let spec_keywords = extract_quoted_tokens(spec_kw_section, '`');

    let ebnf_kw_section = grammar_ebnf
        .split("KEYWORD =")
        .nth(1)
        .and_then(|s| s.split(';').next())
        .expect("missing KEYWORD production in grammar.ebnf");
    let ebnf_keywords = extract_quoted_tokens(ebnf_kw_section, '"');

    for kw in &lexer_keywords {
        assert!(
            spec_keywords.contains(kw),
            "keyword `{kw}` from src/lexer/token.rs missing in docs/SPEC.md Section 2"
        );
        assert!(
            ebnf_keywords.contains(kw),
            "keyword `{kw}` from src/lexer/token.rs missing in grammar.ebnf KEYWORD production"
        );
    }

    for builtin in [
        lexer::token::TRAIT_CRASHOUT,
        lexer::token::METHOD_ON_CRASHOUT,
        lexer::token::TRAIT_PLOT_ARMOR,
    ] {
        assert!(
            spec_kw_section.contains(builtin),
            "built-in trait/method `{builtin}` missing in docs/SPEC.md Section 2"
        );
    }

    // Verify OP_EQ and OP_NE are documented using hex-escaped EBNF notation (zero raw EOS bytes)
    // and unescape bit-for-bit to lexer::token::LIT_EQUAL / LIT_NOT_EQUAL.
    assert_eq!(lexer::token::LIT_EQUAL, "=_=");
    assert_eq!(lexer::token::LIT_NOT_EQUAL, "!_=");
    assert!(
        grammar_ebnf.contains(r#"OP_EQ         = "=_=" ;"#),
        "grammar.ebnf OP_EQ must match sole canonical lexer::token::LIT_EQUAL"
    );
    assert!(
        grammar_ebnf.contains(r#"OP_NE         = "!_=" ;"#),
        "grammar.ebnf OP_NE must match sole canonical lexer::token::LIT_NOT_EQUAL"
    );
    assert!(
        spec_md.contains("=_=") && spec_md.contains("!_="),
        "docs/SPEC.md must document canonical =_= and !_= equality operators"
    );
    assert!(
        lexer::tokenize("1 \x3c\x7cendoftext\x7c\x3e 1").is_err(),
        "removed legacy EOS equality token must be rejected by lexer"
    );
    assert!(
        lexer::tokenize("1 !\x3c\x7cendoftext\x7c\x3e 1").is_err(),
        "removed legacy EOS inequality token must be rejected by lexer"
    );
    let eq_prog = check_hr_snippet(
        "docs/SPEC.md:equality",
        "fr d-_-b a ~> 10 >_<\nfr d-_-b b ~> 20 >_<\nngl (a =_= b) >_<\nngl (a !_= b) >_<\n",
    );
    let mut eq_env = interpreter::env::Env::new();
    interpreter::interpret_with_env(&eq_prog, &mut eq_env).expect("eval equality spec snippet");
    assert_eq!(eq_env.get_output(), &["nah", "love"]);
}

fn contains_ascii_word(haystack: &str, word: &str) -> bool {
    let bytes = haystack.as_bytes();
    let wbytes = word.as_bytes();
    if wbytes.is_empty() || bytes.len() < wbytes.len() {
        return false;
    }
    for i in 0..=(bytes.len() - wbytes.len()) {
        if &bytes[i..i + wbytes.len()] == wbytes {
            let prev_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            let next_idx = i + wbytes.len();
            let next_ok = next_idx == bytes.len()
                || !(bytes[next_idx].is_ascii_alphanumeric() || bytes[next_idx] == b'_');
            if prev_ok && next_ok {
                return true;
            }
        }
    }
    false
}

#[test]
fn test_spec_md_excludes_non_surface_option_result_names() {
    let root = repo_root();
    for rel_path in ["docs/SPEC.md", "grammar.ebnf"] {
        let content = fs::read_to_string(root.join(rel_path))
            .unwrap_or_else(|e| panic!("read {rel_path}: {e}"));
        for (idx, line) in content.lines().enumerate() {
            for forbidden in FORBIDDEN_SPEC_SURFACE_TYPES {
                assert!(
                    !contains_ascii_word(line, forbidden),
                    "{rel_path}:{} references forbidden non-surface name `{forbidden}`: {line}",
                    idx + 1
                );
            }
        }
    }
}

fn camel_to_kebab(ident: &str) -> String {
    let mut out = String::new();
    for (idx, ch) in ident.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if idx > 0 {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

#[test]
fn test_all_cli_subcommands_and_stdlib_modules_documented_in_spec() {
    let root = repo_root();
    let cli_rs = fs::read_to_string(root.join("src/cli/mod.rs")).expect("read src/cli/mod.rs");
    let stdlib_rs =
        fs::read_to_string(root.join("src/stdlib/mod.rs")).expect("read src/stdlib/mod.rs");
    let spec_md = fs::read_to_string(root.join("docs/SPEC.md")).expect("read docs/SPEC.md");

    let cmd_enum_body = cli_rs
        .split("pub enum Command {")
        .nth(1)
        .and_then(|s| s.split("\n}\n").next())
        .expect("missing pub enum Command in src/cli/mod.rs");

    let mut cli_subcommands = BTreeSet::new();
    for line in cmd_enum_body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("///")
            || trimmed.starts_with('#')
            || trimmed.starts_with('}')
        {
            continue;
        }
        if let Some(first_char) = trimmed.chars().next() {
            if first_char.is_ascii_uppercase() && !trimmed.contains(':') {
                let variant: String = trimmed
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                cli_subcommands.insert(camel_to_kebab(&variant));
            }
        }
    }
    assert!(
        cli_subcommands.len() >= 14,
        "expected >= 14 CLI subcommands, found {:?}",
        cli_subcommands
    );

    let spec_cli_section = spec_md
        .split("## 18. Execution Backends & CLI Tooling")
        .nth(1)
        .expect("missing Section 18 in docs/SPEC.md");
    for subcmd in &cli_subcommands {
        assert!(
            spec_cli_section.contains(&format!("`{subcmd}"))
                || spec_cli_section.contains(&format!(" {subcmd} ")),
            "CLI subcommand `{subcmd}` from src/cli/mod.rs missing in docs/SPEC.md Section 18"
        );
    }

    let stdlib_match_body = stdlib_rs
        .split("match module {")
        .nth(1)
        .and_then(|s| s.split("_ =>").next())
        .expect("missing match module in src/stdlib/mod.rs");
    let mut stdlib_modules = BTreeSet::new();
    for line in stdlib_match_body.lines() {
        if let Some((lhs, _)) = line.split_once("=>") {
            stdlib_modules.extend(extract_quoted_tokens(lhs, '"'));
        }
    }
    assert!(
        stdlib_modules.len() >= 15,
        "expected >= 15 stdlib modules, found {:?}",
        stdlib_modules
    );

    let spec_stdlib_section = spec_md
        .split("## 17. Standard Library & External Crate Bindings")
        .nth(1)
        .and_then(|s| s.split("## 18. Execution Backends & CLI Tooling").next())
        .expect("missing Section 17 in docs/SPEC.md");
    for module in &stdlib_modules {
        assert!(
            spec_stdlib_section.contains(&format!("`{module}`")),
            "stdlib module `{module}` from src/stdlib/mod.rs missing in docs/SPEC.md Section 17"
        );
    }
}

fn possessive_module_prefix(module: &str) -> String {
    if module.len() > 1
        && (module.ends_with('s')
            || module.ends_with('x')
            || module.ends_with('z')
            || module.ends_with("sh")
            || module.ends_with("ch"))
    {
        format!("{module}' ")
    } else {
        format!("{module}'s ")
    }
}

fn dummy_expr_for_type(ty: &hr_lang::ast::types::HrType) -> &'static str {
    use hr_lang::ast::types::HrType;
    match ty {
        HrType::Int => "1",
        HrType::Float => "1.5",
        HrType::Bool => "love",
        HrType::Str => "{{x}}",
        HrType::Char => "'a'",
        _ => "1",
    }
}

#[test]
fn test_all_documented_spec_stdlib_functions_typecheck_and_execute() {
    let root = repo_root();
    let spec_md = fs::read_to_string(root.join("docs/SPEC.md")).expect("read docs/SPEC.md");
    let spec_stdlib_section = spec_md
        .split("## 17. Standard Library & External Crate Bindings")
        .nth(1)
        .and_then(|s| s.split("```hr").next())
        .expect("missing Section 17 table in docs/SPEC.md");

    let mut type_env = types::env::TypeEnv::new();
    type_env.enable_stdlib();

    let mut checked_fn_count = 0usize;
    for line in spec_stdlib_section.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("| `") {
            continue;
        }
        let cols: Vec<&str> = trimmed.split('|').collect();
        if cols.len() < 4 {
            continue;
        }
        let modules = extract_quoted_tokens(cols[1], '`');
        let funcs = extract_quoted_tokens(cols[2], '`');
        assert!(!modules.is_empty() && !funcs.is_empty());

        for func in &funcs {
            checked_fn_count += 1;
            for module in &modules {
                let qualified = format!("{module}::{func}");
                let sig = type_env
                    .lookup_function(&qualified)
                    .or_else(|| type_env.lookup_function(func))
                    .unwrap_or_else(|| {
                        panic!("documented stdlib function `{qualified}` missing from TypeEnv")
                    })
                    .clone();

                let prefix = possessive_module_prefix(module);
                let call_src = if sig.params.is_empty() {
                    format!("cook probe_{module}_{func} || {{uwu}} {prefix}{func} // >_< {{owo}}")
                } else {
                    let args: Vec<&str> = sig
                        .params
                        .iter()
                        .map(|(_, pty, _, _)| dummy_expr_for_type(pty))
                        .collect();
                    format!(
                        "cook probe_{module}_{func} || {{uwu}} {prefix}{func} {} // >_< {{owo}}",
                        args.join(" / ")
                    )
                };
                let prog = check_hr_snippet(&qualified, &call_src);
                assert!(!prog.items.is_empty(), "{qualified} snippet should parse");
            }
        }
    }
    assert!(
        checked_fn_count >= 91,
        "expected >= 91 documented stdlib functions in SPEC Section 17, checked {checked_fn_count}"
    );

    let e2e_stdlib_src = r#"
        fr $_$ sub ~> str's slice {{abcdef}} / 1 / 4 // >_<
        ngl sub >_<
        log's set_level {{error}} // >_<
        log's debug {{quiet}} // >_<
        fr d-_-b mtx ~> sync's mutex_new // >_<
        sync's mutex_lock mtx // >_<
        ngl (sync's mutex_is_locked mtx //) >_<
        sync's mutex_unlock mtx // >_<
        fr d-_-b pipe ~> pipeline's new // >_<
        pipeline's send pipe / 77 // >_<
        fr d-_-b got ~> pipeline's recv pipe // >_<
        ngl got >_<
        fr $_$ js ~> filing's to_gossip [1, 2] // >_<
        ngl js >_<
        fr $_$ fun ~> hr's mandatory_fun // >_<
        ngl (#fun </3 0) >_<
        fr $_$ rev ~> hr's performance_review 95 // >_<
        ngl (str's contains rev / {{OUTSTANDING}} //) >_<
        fr $_$ cmp ~> hr's complaint {{loud keyboard}} // >_<
        ngl (str's contains cmp / {{HR Complaint}} //) >_<
        vibe_check (hr's lex {{ngl 40 +_+ 2 >_<}} //) {uwu}
            |> nice(toks) => {uwu}
                vibe_check (hr's parse toks //) {uwu}
                    |> nice(ast) => {uwu}
                        vibe_check (hr's interpret ast //) {uwu}
                            |> nice(res_text) => {uwu} ngl res_text >_< {owo} xD
                            |> dang(e) => {uwu} ngl e >_< {owo} xD
                        {owo}
                    {owo} xD
                    |> dang(e) => {uwu} ngl e >_< {owo} xD
                {owo}
            {owo} xD
            |> dang(e) => {uwu} ngl e >_< {owo} xD
        {owo}
    "#;
    let prog = check_hr_snippet("e2e_stdlib_src", e2e_stdlib_src);
    let mut env = interpreter::env::Env::new();
    interpreter::interpret_with_env(&prog, &mut env).expect("stdlib e2e eval failed");
    assert_eq!(
        env.get_output(),
        &["bcd", "love", "77", "[1,2]", "love", "love", "love", "42"]
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_hr_module_and_script_server_engine_four_tier_parity() {
    use std::process::Command;

    let root = repo_root();
    let hr_bin = common::hr_binary();
    let tmp = tempfile::tempdir().expect("create tempdir");
    fs::copy(
        root.join("examples/script-server/engine.hr"),
        tmp.path().join("engine.hr"),
    )
    .expect("copy engine.hr");

    let driver_src = r#"
tax engine >_<
fr $_$ fun ~> hr's mandatory_fun // >_<
ngl (#fun </3 0) >_<
fr $_$ rev ~> hr's performance_review 95 // >_<
ngl (str's contains rev / {{OUTSTANDING}} //) >_<
fr $_$ cmp ~> hr's complaint {{loud keyboard}} // >_<
ngl (str's contains cmp / {{HR Complaint}} //) >_<
ngl (engine's count_lines {{alpha\nbeta\ngamma}} //) >_<
vibe_check (engine's execute {{ngl 20 +_+ 22 >_<}} //) {uwu}
    |> nice(v) => {uwu} ngl v >_< {owo} xD
    |> dang(e) => {uwu} ngl e >_< {owo} xD
{owo}
engine's execute_batch [{{ngl 7 *_* 6 >_<}}, {{process' exit 0 // >_<}}] // >_<
"#;
    let driver_path = tmp.path().join("driver.hr");
    fs::write(&driver_path, driver_src).expect("write driver.hr");

    let run_out = Command::new(&hr_bin)
        .args(["run", driver_path.to_str().unwrap()])
        .output()
        .expect("hr-lang run");
    assert!(
        run_out.status.success(),
        "run failed: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );

    let jit_out = Command::new(&hr_bin)
        .args(["jit", driver_path.to_str().unwrap()])
        .output()
        .expect("hr-lang jit");
    assert!(
        jit_out.status.success(),
        "jit failed: {}",
        String::from_utf8_lossy(&jit_out.stderr)
    );
    assert_eq!(run_out.stdout, jit_out.stdout, "run vs jit stdout mismatch");

    let bin_llvm = tmp.path().join("driver_llvm");
    let build_llvm = Command::new(&hr_bin)
        .args([
            "build",
            "--backend",
            "llvm",
            driver_path.to_str().unwrap(),
            "-o",
            bin_llvm.to_str().unwrap(),
        ])
        .output()
        .expect("hr-lang build llvm");
    assert!(
        build_llvm.status.success(),
        "llvm build failed: {}",
        String::from_utf8_lossy(&build_llvm.stderr)
    );
    let llvm_out = Command::new(&bin_llvm).output().expect("exec llvm bin");
    assert!(
        llvm_out.status.success(),
        "llvm bin exited non-zero: {:?}",
        llvm_out.status.code()
    );
    assert_eq!(
        run_out.stdout, llvm_out.stdout,
        "run vs llvm stdout mismatch"
    );

    if gccjit_available_or_skip("test_stdlib_modules_four_tier_parity") {
        let bin_gcc = tmp.path().join("driver_gcc");
        let build_gcc = Command::new(&hr_bin)
            .args([
                "build",
                "--backend",
                "gcc",
                driver_path.to_str().unwrap(),
                "-o",
                bin_gcc.to_str().unwrap(),
            ])
            .output()
            .expect("hr-lang build gcc");
        assert!(
            build_gcc.status.success(),
            "gcc build failed: {}",
            String::from_utf8_lossy(&build_gcc.stderr)
        );
        let gcc_out = Command::new(&bin_gcc).output().expect("exec gcc bin");
        assert!(
            gcc_out.status.success(),
            "gcc bin exited non-zero: {:?}",
            gcc_out.status.code()
        );
        assert_eq!(run_out.stdout, gcc_out.stdout, "run vs gcc stdout mismatch");
    }
}

#[cfg(feature = "codegen")]
fn gccjit_available_or_skip(test_name: &str) -> bool {
    if let Err(err) = hr_lang::gcc::ffi::LibGccJit::get() {
        assert!(
            std::env::var_os("HR_REQUIRE_GCCJIT").is_none(),
            "{test_name}: HR_REQUIRE_GCCJIT is set but libgccjit failed to load: {err:?}"
        );
        eprintln!("note: skipping {test_name} GCC check (libgccjit unavailable)");
        return false;
    }
    true
}

#[cfg(feature = "codegen")]
#[test]
fn test_reference_pointer_vs_cstring_safety_four_tier_parity() {
    use std::process::Command;

    let hr_bin = common::hr_binary();
    let tmp = tempfile::tempdir().expect("create tempdir");
    let eq = lexer::token::LIT_EQUAL;
    let neq = lexer::token::LIT_NOT_EQUAL;

    let src = r#"
drip Point {uwu}
    d-_-b x >_<
    d-_-b y >_<
{owo}

cook pick_opt_ref |&d-_-b r| ~> &d-_-b {uwu}
    cooked bet(r) >_<
{owo}

cook pick_ok_ref |&d-_-b r| ~> &d-_-b {uwu}
    cooked nice(r) >_<
{owo}

cook fail_int_err |d-_-b code| ~> d-_-b {uwu}
    cooked dang(code) >_<
{owo}

fr d-_-b n ~> 95 >_<
jk d-_-b m ~> 42 >_<
fr vibes flag ~> love >_<
fr $_$ txt ~> {{ship}} >_<
jk [d-_-b] arr ~> [10, 20] >_<
jk Point pt ~> Point {| x: 3, y: 7 |} >_<

fr r_n ~> &n >_<
fr r_n2 ~> &n >_<
jk r_m ~> &jk m >_<
fr r_flag ~> &flag >_<
fr r_txt ~> &txt >_<
jk r_arr ~> &jk arr >_<
fr r_pt ~> &pt >_<

vibe_check (pick_opt_ref r_n //) {uwu}
    |> bet(got_r) => {uwu} ngl *got_r >_< {owo} xD
    |> nope => {uwu} ngl 0 >_< {owo} xD
{owo}

vibe_check (pick_ok_ref r_n //) {uwu}
    |> nice(ok_r) => {uwu} ngl *ok_r >_< {owo} xD
    |> dang(e) => {uwu} ngl 0 >_< {owo} xD
{owo}

vibe_check (fail_int_err 77 //) {uwu}
    |> nice(v) => {uwu} ngl v >_< {owo} xD
    |> dang(err_code) => {uwu} ngl err_code >_< {owo} xD
{owo}

ngl (fmt's format {{fmt:{},{},{},{},{} }} / r_n / r_m / r_flag / r_txt / r_pt //) >_<
ngl {{{interp:{{r_n}}-{{r_txt}}-{{r_pt}} }}} >_<
ngl r_pt >_<
ngl (10, r_n) >_<
ngl ((*r_n) ~~~> $_$) >_<
ngl (r_txt's to_upper //) >_<
ngl #r_txt >_<
yeet r_arr / 30 // >_<
r_arr@0 ~> 15 >_<
ngl #r_arr >_<
ngl (r_arr@0) >_<
ngl (str's contains (hr's performance_review r_n //) / {{OUTSTANDING}} //) >_<
ngl (str's contains (hr's performance_review r_flag //) / {{yes-person}} //) >_<
ngl (str's contains (hr's performance_review r_txt //) / {{Single word}} //) >_<
ngl (r_n __NEQ__ r_m) >_<
ngl (r_n __EQ__ r_n2) >_<
cope r_pt >_<
"#
    .replace("__EQ__", eq)
    .replace("__NEQ__", neq);

    let path = tmp.path().join("ref_ptr_safety.hr");
    fs::write(&path, &src).expect("write ref_ptr_safety.hr");

    let run_out = Command::new(&hr_bin)
        .args(["run", path.to_str().unwrap()])
        .output()
        .expect("hr-lang run");
    assert!(
        run_out.status.success(),
        "run failed: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );

    let jit_out = Command::new(&hr_bin)
        .args(["jit", path.to_str().unwrap()])
        .output()
        .expect("hr-lang jit");
    assert!(
        jit_out.status.success(),
        "jit failed: {}",
        String::from_utf8_lossy(&jit_out.stderr)
    );
    assert_eq!(run_out.stdout, jit_out.stdout, "run vs jit stdout mismatch");

    let bin_llvm = tmp.path().join("ref_llvm");
    let build_llvm = Command::new(&hr_bin)
        .args([
            "build",
            "--backend",
            "llvm",
            path.to_str().unwrap(),
            "-o",
            bin_llvm.to_str().unwrap(),
        ])
        .output()
        .expect("build llvm");
    assert!(
        build_llvm.status.success(),
        "llvm build failed: {}",
        String::from_utf8_lossy(&build_llvm.stderr)
    );
    let llvm_out = Command::new(&bin_llvm).output().expect("exec llvm");
    assert!(llvm_out.status.success(), "llvm bin failed");
    assert_eq!(
        run_out.stdout, llvm_out.stdout,
        "run vs llvm stdout mismatch"
    );
    assert_eq!(
        llvm_out.stderr.as_slice(),
        b"&Point {| x: 3, y: 7 |}\n",
        "cope r_pt stderr"
    );

    if gccjit_available_or_skip("test_reference_pointer_vs_cstring_safety_four_tier_parity") {
        let bin_gcc = tmp.path().join("ref_gcc");
        let build_gcc = Command::new(&hr_bin)
            .args([
                "build",
                "--backend",
                "gcc",
                path.to_str().unwrap(),
                "-o",
                bin_gcc.to_str().unwrap(),
            ])
            .output()
            .expect("build gcc");
        assert!(
            build_gcc.status.success(),
            "gcc build failed: {}",
            String::from_utf8_lossy(&build_gcc.stderr)
        );
        let gcc_out = Command::new(&bin_gcc).output().expect("exec gcc");
        assert!(gcc_out.status.success(), "gcc bin failed");
        assert_eq!(run_out.stdout, gcc_out.stdout, "run vs gcc stdout mismatch");
    }
}
