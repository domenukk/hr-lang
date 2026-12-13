//! LSP, hookups export, nested virtualization, CLI, resolver, nginx, and ITP regression tests.

use std::{
    io::{self, Write},
    process::Command,
};

#[cfg(feature = "lsp")]
use hr_lang::lexer::{self, token};
use hr_lang::{
    ast::Item,
    cli::{self, Cli},
    hookups, interpreter,
    itp::{
        ast::{LogicalType, Prop, Term},
        goal::Goal,
        tactic::{apply_tactic, Tactic},
    },
    middle, resolver,
};

use crate::parse_program;

// ── [H8] LSP UTF-8 Safety, Borrow Diagnostics, Code Actions & Static Method Rename ──

#[cfg(feature = "lsp")]
#[test]
fn test_h8_lsp_utf8_clamping_borrow_diags_code_actions_and_static_rename() {
    use hr_lang::{lsp, span::Span};
    use tower_lsp::lsp_types::{CodeActionOrCommand, Position, Range, Url};

    // 1. Mid-codepoint byte offsets on 4-byte emoji `🗿` must NEVER panic
    let emoji_src = "🗿🗿🗿\ncook main || {uwu} {owo}\n";
    for col in 1..=20 {
        for len in 1..=20 {
            let range = lsp::span_to_range_in_source(Span::new(1, col, col - 1, len), emoji_src);
            assert!(range.start.line <= range.end.line);
        }
    }
    let clamped =
        lsp::span_to_range_in_source(Span::new(1, usize::MAX, usize::MAX, usize::MAX), emoji_src);
    assert!(clamped.start.line <= clamped.end.line);

    // 2. LSP surfaces NLL borrow_checker (linear cap) and template interpolation errors
    let lin_src = "\
drip LinearCap {uwu}
    d-_-b id >_<
{owo}
cook leak || {uwu}
    fr LinearCap c ~> LinearCap {| id: 1 |} >_<
{owo}
";
    let lin_diags = lsp::generate_diagnostics(lin_src);
    assert!(
        lin_diags
            .iter()
            .any(|d| d.message.contains("Unconsumed Linear Capability")),
        "LSP must run borrow_checker::check_program: {lin_diags:?}"
    );
    let tmpl_diags =
        lsp::generate_diagnostics("cook main || {uwu}\n    ngl {{{x={{missing}}!}}} >_<\n{owo}\n");
    assert!(!tmpl_diags.is_empty(), "LSP must catch bad template interp");

    // 3. Code actions: escape `}}` in `"a}}b"`, skip quotes in multi-line `{{{...}}}`, and
    //    never offer `fr -> jk` on non-declaration `fr`
    let uri = Url::parse("file:///audit.hr").expect("url");
    let quote_src = "cook main || {uwu}\n    ngl \"a}}b\" >_<\n{owo}\n";
    let q_actions = lsp::code_actions_at(
        &uri,
        quote_src,
        Range::new(Position::new(1, 0), Position::new(1, 20)),
        &[],
    );
    let Some(CodeActionOrCommand::CodeAction(ca)) = q_actions.first() else {
        panic!("expected double-quote quick-fix");
    };
    let edit_text = &ca
        .edit
        .as_ref()
        .expect("edit")
        .changes
        .as_ref()
        .expect("changes")[&uri][0]
        .new_text;
    let tok = lexer::tokenize(edit_text).expect("converted brace literal must lex cleanly");
    assert_eq!(tok[0].kind, token::TokenKind::StringLit("a}}b".to_string()));

    let ml_tmpl_src =
        "cook main || {uwu}\n    fr s ~> {{{\n        \"inside template\"\n    }}} >_<\n{owo}\n";
    let ml_actions = lsp::code_actions_at(
        &uri,
        ml_tmpl_src,
        Range::new(Position::new(2, 0), Position::new(2, 30)),
        &[],
    );
    assert!(
        ml_actions.is_empty(),
        "Quotes inside multi-line template must not trigger quick-fix: {ml_actions:?}"
    );

    let param_fr_src = "cook f |fr d-_-b x| ~> d-_-b {uwu}\n    cooked x >_<\n{owo}\n";
    let param_actions = lsp::code_actions_at(
        &uri,
        param_fr_src,
        Range::new(Position::new(0, 0), Position::new(0, 30)),
        &[],
    );
    assert!(
        param_actions.is_empty(),
        "Parameter `fr` must not offer variable-binding `fr -> jk` action: {param_actions:?}"
    );

    // 4. Rename synchronizes `lock_in Widget { cook create }` with static `Widget's create //`
    let rename_src = "\
drip Widget {uwu}
    d-_-b id >_<
{owo}
lock_in Widget {uwu}
    cook create |d-_-b id| ~> Widget {uwu}
        cooked Widget {| id: id |} >_<
    {owo}
{owo}
cook main || {uwu}
    fr Widget w ~> Widget's create 5 // >_<
    ngl w's id >_<
{owo}
";
    let edits = lsp::rename_symbol_in_source(rename_src, Position::new(4, 11), "build")
        .expect("rename static method from definition");
    assert_eq!(
        edits.len(),
        2,
        "Both `cook create` and `Widget's create` must be renamed together: {edits:?}"
    );
}

// ── [H10] `hr-lang export` Security, Escaping, Keyword Sanitization & Build ─────

#[test]
fn test_h10_export_path_traversal_rejection_and_out_of_tree_compilation() {
    let dir = tempfile::tempdir().expect("tempdir");

    // 1. Reject path traversal and flag-injection export crate names
    for bad_name in ["../escape", "a/b", "a\\b", "-flag", "", "bad name", "a\"b"] {
        let m_path = dir.path().join("bad_hookups.toml");
        std::fs::write(
            &m_path,
            format!(
                "[project]\nname = \"p\"\n\n[exports]\nname = {bad_name:?}\nversion = \"0.1.0\"\n"
            ),
        )
        .expect("write bad manifest");
        assert!(
            hookups::generate_export(m_path.to_str().expect("utf8")).is_err(),
            "Export must reject unsafe crate name {bad_name:?}"
        );
    }

    // 2. Valid out-of-tree export with subdirectory hyphenated source, Rust keyword fn name,
    //    TOML-special description, stan advice, and template interpolation compiles and runs!
    let proj_dir = dir.path().join("ext_proj");
    let sub_dir = proj_dir.join("sub");
    std::fs::create_dir_all(&sub_dir).expect("create sub dir");
    std::fs::write(
        sub_dir.join("my-mod.hr"),
        "\
cook match |$_$ who| ~> $_$ {uwu}
    cooked {{{hello {{who}}!}}} >_<
{owo}
",
    )
    .expect("write my-mod.hr");

    let manifest_path = proj_dir.join("hookups.toml");
    std::fs::write(
        &manifest_path,
        "\
[project]
name = \"ext_proj\"

[exports]
name = \"safe-export_1\"
version = \"0.1.0\"
description = 'Quotes \"here\" and \\backslash\\ safely escaped'

[exports.modules.\"sub/my-mod.hr\"]
functions = [\"match\"]
",
    )
    .expect("write manifest");

    let out_dir =
        hookups::generate_export(manifest_path.to_str().expect("utf8")).expect("generate_export");
    let out_path = std::path::Path::new(&out_dir);
    assert!(out_path.starts_with(&proj_dir));

    let cargo_toml = std::fs::read_to_string(out_path.join("Cargo.toml")).expect("read Cargo.toml");
    let parsed_toml: toml::Value =
        toml::from_str(&cargo_toml).expect("generated Cargo.toml must be valid TOML");
    assert_eq!(
        parsed_toml["dependencies"]["hr-lang"]["version"].as_str(),
        Some("0.1.0")
    );

    let lib_rs = std::fs::read_to_string(out_path.join("src/lib.rs")).expect("read lib.rs");
    assert!(lib_rs.contains("pub mod sub_my_mod {"));
    assert!(lib_rs.contains("pub fn r#match("));
    assert!(lib_rs.contains("desugar_templates_and_normalize_types"));
    assert!(lib_rs.contains("weave_stans_in_items"));

    // Compile the generated crate sharing the workspace dependency cache
    let use_offline = std::env::var("CARGO_NET_OFFLINE").as_deref() == Ok("true")
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/.cargo_home_mirror")
            .exists();
    let mut check_cmd = Command::new("cargo");
    check_cmd.arg("check");
    if use_offline {
        check_cmd.arg("--offline");
    }
    let check_out = check_cmd
        .args([
            "-j",
            "2",
            "--manifest-path",
            out_path.join("Cargo.toml").to_str().expect("utf8"),
        ])
        .env(
            "CARGO_TARGET_DIR",
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target"),
        )
        .output()
        .expect("spawn cargo check on exported crate");
    assert!(
        check_out.status.success(),
        "Exported crate failed to compile:\n{}",
        String::from_utf8_lossy(&check_out.stderr)
    );
}

// ── [M1 + M2 + M5 + M6] CLI, Nested `tax`, `server.hr` & ITP `Intro` Capture ────

struct BrokenPipeSink;

impl Write for BrokenPipeSink {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "simulated broken pipe",
        ))
    }
    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "simulated broken pipe",
        ))
    }
}

#[test]
fn test_m1_cli_unknown_backend_broken_pipe_doc_line1_init_test_and_bench() {
    use clap::Parser;

    let dir = tempfile::tempdir().expect("tempdir");
    let ok_hr = dir.path().join("ok.hr");
    std::fs::write(
        &ok_hr,
        "cook main || {uwu}\n    ngl 1 >_<\n{owo}\nmain // >_<\n",
    )
    .expect("write ok.hr");
    let ok_str = ok_hr.to_str().expect("utf8");

    // 1. Unknown `--backend` and `--target` fail cleanly with `Err(1)`
    assert_eq!(
        cli::run_cli(Cli::parse_from([
            "hr-lang",
            "build",
            ok_str,
            "--backend",
            "bogus"
        ])),
        Err(1)
    );
    assert_eq!(
        cli::run_cli(Cli::parse_from([
            "hr-lang", "build", ok_str, "--target", "sparc99"
        ])),
        Err(1)
    );

    // 2. Without `codegen` or `cit-jit`, `jit` and `run --jit` return `Err(1)` instead of
    //    silently interpreting; with `cit-jit`, both execute cleanly via CIT Cranelift W^X.
    #[cfg(not(any(feature = "codegen", feature = "cit-jit")))]
    {
        assert_eq!(
            cli::run_cli(Cli::parse_from(["hr-lang", "jit", ok_str])),
            Err(1)
        );
        assert_eq!(
            cli::run_cli(Cli::parse_from(["hr-lang", "run", "--jit", ok_str])),
            Err(1)
        );
    }
    #[cfg(all(not(feature = "codegen"), feature = "cit-jit"))]
    {
        assert_eq!(
            cli::run_cli(Cli::parse_from(["hr-lang", "jit", ok_str])),
            Ok(())
        );
        assert_eq!(
            cli::run_cli(Cli::parse_from(["hr-lang", "run", "--jit", ok_str])),
            Ok(())
        );
    }

    // 3. `BrokenPipe` handled gracefully without panicking
    let mut pipe = BrokenPipeSink;
    assert_eq!(
        cli::write_stream_gracefully(&mut pipe, "ast dump\n"),
        Ok(false)
    );

    // 4. `extract_doc_comments` on line 1 returns empty rather than duplicating line 1
    let lines = ["~//~ trailing or line 1", "cook second || {uwu} {owo}"];
    assert!(cli::extract_doc_comments(&lines, 1).is_empty());
    assert_eq!(
        cli::extract_doc_comments(&lines, 2),
        vec!["trailing or line 1"]
    );

    // 5. `cmd_init` produces valid escaped `hookups.toml` even when path has subdirs/quotes
    let init_dir = dir.path().join("my\"quoted_proj");
    assert_eq!(cli::cmd_init(init_dir.to_str().expect("utf8")), Ok(()));
    let init_toml =
        std::fs::read_to_string(init_dir.join("hookups.toml")).expect("read hookups.toml");
    let parsed: toml::Value =
        toml::from_str(&init_toml).expect("cmd_init hookups.toml must parse cleanly");
    assert_eq!(parsed["project"]["name"].as_str(), Some("my\"quoted_proj"));

    // 6. `cmd_test` enforces static checks and executes nested `pride` module probes
    let bad_probe = dir.path().join("bad_probe.hr");
    std::fs::write(
        &bad_probe,
        "cook test_bad || {uwu}\n    fr d-_-b x ~> {{wrong}} >_<\n{owo}\n",
    )
    .expect("write bad_probe");
    assert_eq!(cli::cmd_test(bad_probe.to_str()), Err(1));

    let nested_probe = dir.path().join("nested_probe.hr");
    std::fs::write(
        &nested_probe,
        "pride math_suite {uwu}\n    out cook test_inner || {uwu}\n        fr d-_-b x ~> 2 +_+ 2 >_<\n        ngl x >_<\n    {owo}\n{owo}\n",
    )
    .expect("write nested_probe");
    assert_eq!(cli::cmd_test(nested_probe.to_str()), Ok(()));

    // 7. `cmd_bench` enforces static checks
    assert_eq!(
        cli::run_cli(Cli::parse_from([
            "hr-lang",
            "bench",
            bad_probe.to_str().expect("utf8"),
            "-i",
            "1"
        ])),
        Err(1)
    );

    // 8. `repl` evaluates template interpolation and exits cleanly on `dip`
    let repl_out = Command::new(env!("CARGO_BIN_EXE_hr-lang"))
        .arg("repl")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            if let Some(mut sin) = child.stdin.take() {
                sin.write_all(b"jk n ~> 40 +_+ 2 >_<\nngl {{{val={{n}}!}}} >_<\ndip\n")?;
            }
            child.wait_with_output()
        })
        .expect("run hr-lang repl");
    assert!(repl_out.status.success(), "repl must exit 0 on `dip`");
    let repl_stdout = String::from_utf8_lossy(&repl_out.stdout);
    assert!(
        repl_stdout.contains("val=42"),
        "repl should evaluate desugared template interpolation, got: {repl_stdout}"
    );
}

#[test]
fn test_m2_nested_sibling_tax_resolution_and_string_safe_mem8_translation() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sub = dir.path().join("sub");
    std::fs::create_dir_all(&sub).expect("create sub");

    std::fs::write(
        sub.join("helper.hr"),
        "out cook secret_num || ~> d-_-b {uwu}\n    cooked 42 >_<\n{owo}\n",
    )
    .expect("write helper.hr");
    std::fs::write(
        sub.join("entry.hr"),
        "tax helper >_<\nout cook get_val || ~> d-_-b {uwu}\n    cooked helper's secret_num // >_<\n{owo}\n",
    )
    .expect("write entry.hr");
    let main_path = dir.path().join("main.hr");
    let main_src =
        "tax sub's entry >_<\ncook main || {uwu}\n    ngl entry's get_val // >_<\n{owo}\n";
    std::fs::write(&main_path, main_src).expect("write main.hr");

    let resolved = cli::compile_pipeline(main_src, main_path.to_str().expect("utf8"))
        .expect("nested sibling `tax helper` inside `sub/entry.hr` must resolve");
    assert!(resolved
        .items
        .iter()
        .any(|i| matches!(i, Item::Module(m) if m.name == "entry")));

    let (mid_items, _) = middle::prepare_program(&parse_program(main_src), Some(dir.path()))
        .expect("middle::prepare_program must resolve nested sibling `tax`");
    assert!(mid_items
        .iter()
        .any(|i| matches!(i, Item::Module(m) if m.name == "entry")));

    // `translate_builtin_line` must preserve `can_haz_mem8` and `iz_mem8` inside strings/templates
    let str_line = "    ngl {{keep can_haz_mem8 and iz_mem8 verbatim}} >_<\n";
    assert_eq!(resolver::translate_builtin_line(str_line), str_line);
    let tmpl_line = "    fr s ~> {{{can_haz_mem8 iz_mem8}}} >_<\n";
    assert_eq!(resolver::translate_builtin_line(tmpl_line), tmpl_line);
    let code_line = "    jk b ~> can_haz_mem8 addr // >_<\n";
    assert_eq!(
        resolver::translate_builtin_line(code_line),
        "    jk b ~> hr_memory_read_u8 addr // >_<\n"
    );
}

#[test]
fn test_m5_hr_nginx_server_check_fmt_and_path_traversal_guards() {
    let server_path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("projects/hr-nginx/server.hr");
    let server_str = server_path.to_str().expect("utf8");
    let source = std::fs::read_to_string(&server_path).expect("read server.hr");

    // Passes full static check AND `fmt --check`
    let program = cli::compile_pipeline(&source, server_str).expect("server.hr must pass check");
    assert_eq!(cli::cmd_fmt(server_str, true), Ok(()));

    // Dynamically invoke `serve_file` on traversal payloads (`\\`, `%5C`, missing leading `/`)
    let mut env = interpreter::env::Env::new();
    interpreter::load_module_into_env(&program, &mut env).expect("load server.hr");
    for malicious in [
        "/..\\secret.txt",
        "/%5csecret.txt",
        "/%5C..%5Cetc",
        "_secret/passwd",
        "index.html",
        "/../Cargo.toml",
        "/%2e%2e/Cargo.toml",
    ] {
        let res = interpreter::call_function_in_env(
            &mut env,
            "serve_file",
            &[interpreter::value::Value::Str(malicious.to_string())],
        )
        .expect("serve_file call");
        let rendered = format!("{res:?}");
        assert!(
            rendered.contains("Forbidden"),
            "Expected 403 Forbidden for malicious path {malicious:?}, got: {rendered}"
        );
    }
}

#[test]
fn test_m6_itp_intro_rejects_variable_capture_immediately() {
    // 1. Rejects introducing `x` when `x` is already free in goal hypotheses
    let mut goal_hyp = Goal::new(
        0,
        "hyp_capture",
        Prop::Forall(
            "x".to_string(),
            LogicalType::Address,
            Box::new(Prop::eq(Term::var("x"), Term::var("x"))),
        ),
    );
    goal_hyp.add_hypothesis("h_free", Prop::eq(Term::var("x"), Term::val(0)));
    let mut next_id = 1usize;
    assert!(
        apply_tactic(&goal_hyp, &Tactic::Intro(None), &mut next_id).is_err(),
        "Intro must immediately reject default name `x` when `x` is free in hypotheses"
    );
    assert!(
        apply_tactic(
            &goal_hyp,
            &Tactic::Intro(Some("x_fresh".to_string())),
            &mut next_id
        )
        .is_ok(),
        "Intro with a fresh eigenvariable name must succeed"
    );

    // 2. Rejects renaming bound `x` to `y` when `y` already occurs free in the `Forall` body
    let goal_body = Goal::new(
        0,
        "body_capture",
        Prop::Forall(
            "x".to_string(),
            LogicalType::Nat,
            Box::new(Prop::eq(Term::var("x"), Term::var("y"))),
        ),
    );
    assert!(
        apply_tactic(
            &goal_body,
            &Tactic::Intro(Some("y".to_string())),
            &mut next_id
        )
        .is_err(),
        "Intro(Some(\"y\")) must reject capturing free `y` inside `forall x, x = y`"
    );
}
