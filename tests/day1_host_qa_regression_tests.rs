//! Regression tests for all Day-1 Host QA compiler, formatter, typechecker, codegen, and CLI bugs.

#[cfg(feature = "codegen")]
mod common;

use std::{path::PathBuf, process::Command};

use hr_lang::{
    borrow_checker, consent, formatter::format_source, lexer::tokenize, linter, parser::parse,
    resolver::Resolver, types,
};

fn bin_path() -> PathBuf {
    #[cfg(feature = "codegen")]
    {
        common::hr_binary()
    }
    #[cfg(not(feature = "codegen"))]
    {
        PathBuf::from(env!("CARGO_BIN_EXE_hr-lang"))
    }
}

fn run_cli(args: &[&str]) -> std::process::Output {
    Command::new(bin_path())
        .args(args)
        .output()
        .expect("failed to execute hr-lang binary")
}

fn check_source_in_dir(source: &str, search_dir: Option<std::path::PathBuf>) -> Result<(), String> {
    let tokens = tokenize(source).map_err(|e| format!("lex: {e:?}"))?;
    let mut program = parse(tokens).map_err(|e| format!("parse: {e:?}"))?;
    let mut resolver = Resolver::new(search_dir);
    resolver
        .resolve(&mut program)
        .map_err(|e| format!("resolve: {e:?}"))?;
    hr_lang::middle::desugar_templates_and_normalize_types(&mut program.items);
    types::check(&program).map_err(|e| format!("types: {e:?}"))?;
    consent::check_consent(&program).map_err(|e| format!("consent: {e:?}"))?;
    borrow_checker::check_program(&program).map_err(|e| format!("borrow: {e:?}"))?;
    Ok(())
}

fn assert_four_tier_file_parity(src_path: &std::path::Path, expected_stdout: &str) {
    let src_str = src_path.to_str().expect("utf8 path");
    let tmp = tempfile::tempdir().expect("tempdir");

    // 1. check
    let chk = run_cli(&["check", src_str]);
    assert!(
        chk.status.success(),
        "check failed for {src_str}:\nstderr: {}",
        String::from_utf8_lossy(&chk.stderr)
    );

    // 2. run (interpreter)
    let run_out = run_cli(&["run", src_str]);
    assert!(
        run_out.status.success(),
        "run failed for {src_str}:\nstderr: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_out.stdout).trim(),
        expected_stdout,
        "interpreter stdout mismatch for {src_str}"
    );

    // 3. jit + llvm + gcc (when codegen feature is enabled)
    #[cfg(feature = "codegen")]
    {
        let jit_out = run_cli(&["jit", src_str]);
        assert!(
            jit_out.status.success(),
            "jit failed for {src_str}:\nstderr: {}",
            String::from_utf8_lossy(&jit_out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&jit_out.stdout).trim(),
            expected_stdout,
            "jit stdout mismatch for {src_str}"
        );

        let llvm_bin = tmp.path().join("out_llvm");
        let llvm_build = run_cli(&[
            "build",
            "--backend",
            "llvm",
            src_str,
            "-o",
            llvm_bin.to_str().unwrap(),
        ]);
        assert!(
            llvm_build.status.success(),
            "llvm build failed for {src_str}:\nstderr: {}",
            String::from_utf8_lossy(&llvm_build.stderr)
        );
        let llvm_stderr = String::from_utf8_lossy(&llvm_build.stderr);
        assert!(
            !llvm_stderr.contains(".//"),
            "llvm build must not print './/' for absolute -o path:\n{llvm_stderr}"
        );
        let llvm_exec = Command::new(&llvm_bin).output().expect("exec llvm bin");
        assert!(
            llvm_exec.status.success(),
            "llvm bin failed for {src_str}:\nstderr: {}",
            String::from_utf8_lossy(&llvm_exec.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&llvm_exec.stdout).trim(),
            expected_stdout,
            "llvm stdout mismatch for {src_str}"
        );

        let gcc_bin = tmp.path().join("out_gcc");
        let gcc_build = run_cli(&[
            "build",
            "--backend",
            "gcc",
            src_str,
            "-o",
            gcc_bin.to_str().unwrap(),
        ]);
        if gcc_build.status.success() {
            let gcc_exec = Command::new(&gcc_bin).output().expect("exec gcc bin");
            assert!(
                gcc_exec.status.success(),
                "gcc bin failed for {src_str}:\nstderr: {}",
                String::from_utf8_lossy(&gcc_exec.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&gcc_exec.stdout).trim(),
                expected_stdout,
                "gcc stdout mismatch for {src_str}"
            );
        } else {
            let stderr = String::from_utf8_lossy(&gcc_build.stderr);
            let missing_lib = stderr.contains("Could not load libgccjit")
                || (stderr.contains("libgccjit") && stderr.contains("not found"));
            assert!(
                missing_lib && std::env::var_os("HR_REQUIRE_GCCJIT").is_none(),
                "gcc build failed unexpectedly for {src_str}:\n{stderr}"
            );
        }
    }
    drop(tmp);
}

// ── HIGH-1: sep-propagated dang($_$) & multi-hop sep chains ─────

#[test]
fn test_day1_high1_sep_propagated_dang_str_and_int_all_tiers() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let src_path = tmp.path().join("high1_sep.hr");
    let src = r#"
cook hop_before_decl || ~> d-_-b {uwu}
    fr d-_-b v ~> (via_sep //) sep >_<
    cooked nice(v +_+ 1) >_<
{owo}

cook direct_err || ~> d-_-b {uwu}
    cooked dang({{direct boom}}) >_<
{owo}

cook via_sep || ~> d-_-b {uwu}
    fr d-_-b v ~> (direct_err //) sep >_<
    cooked nice(v) >_<
{owo}

cook direct_int_err || ~> d-_-b {uwu}
    cooked dang(42) >_<
{owo}

cook via_sep_int || ~> d-_-b {uwu}
    fr d-_-b v ~> (direct_int_err //) sep >_<
    cooked nice(v) >_<
{owo}

vibe_check (via_sep //) {uwu}
    |> nice(v) => ngl v >_< xD
    |> dang(e) => {uwu}
        ngl e >_<
        ngl {{{err={{e}}.}}} >_<
    {owo} xD
{owo}

vibe_check (hop_before_decl //) {uwu}
    |> nice(v) => ngl v >_< xD
    |> dang(e) => ngl {{{hop={{e}}!}}} >_< xD
{owo}

vibe_check (via_sep_int //) {uwu}
    |> nice(v) => ngl v >_< xD
    |> dang(code) => ngl code >_< xD
{owo}
"#;
    std::fs::write(&src_path, src).expect("write high1");
    assert_four_tier_file_parity(
        &src_path,
        "direct boom\nerr=direct boom.\nhop=direct boom!\n42",
    );
}

// ── HIGH-2: fmt preserves fr/jk on generic var decls ────────────

#[test]
fn test_day1_high2_fmt_generic_var_decls_roundtrip_idempotent() {
    let src = r#"
drip PairBox[T] {uwu}
    T first >_<
    T second >_<
{owo}

cook g || {uwu}
    jk HashMap[$_$, d-_-b] m ~> {| {{a}}: 1 |} >_<
    fr Task[d-_-b] q ~> side_quest {uwu} cooked 7 >_< {owo} >_<
    fr PairBox[d-_-b] b ~> PairBox {| first: 1, second: 2 |} >_<
    ngl (m@{{a}}) +_+ (loot q //) +_+ b's first +_+ b's second >_<
{owo}
"#;
    let formatted = format_source(src);
    let tokens = tokenize(&formatted).expect("formatted generic var decls must lex");
    let _ast = parse(tokens).expect("formatted generic var decls must parse");
    let formatted_twice = format_source(&formatted);
    assert_eq!(
        formatted, formatted_twice,
        "fmt must be idempotent on generic var decls:\n{formatted}"
    );
    assert!(
        formatted.contains("jk HashMap[$_$, d-_-b] m ~>"),
        "must keep leading jk on HashMap var decl:\n{formatted}"
    );
    assert!(
        formatted.contains("fr Task[d-_-b] q ~>"),
        "must keep leading fr on Task var decl:\n{formatted}"
    );
    assert!(
        formatted.contains("fr PairBox[d-_-b] b ~>"),
        "must keep leading fr on PairBox var decl:\n{formatted}"
    );
}

// ── HIGH-3: fmt preserves possessive syntax on qualified struct lit ─

#[test]
fn test_day1_high3_fmt_module_qualified_struct_literal() {
    let src = r#"
tax models >_<

cook make_it || {uwu}
    jk t ~> models' Ticket {| id: 1, score: 10 |} >_<
    ngl t's id >_<
{owo}
"#;
    let formatted = format_source(src);
    assert!(
        !formatted.contains("::"),
        "formatted output must never leak '::':\n{formatted}"
    );
    assert!(
        formatted.contains("models' Ticket {| id: 1, score: 10 |}"),
        "must preserve possessive module-qualified struct literal:\n{formatted}"
    );
    let tokens = tokenize(&formatted).expect("formatted qualified struct lit must lex");
    let _ast = parse(tokens).expect("formatted qualified struct lit must parse");
    assert_eq!(
        formatted,
        format_source(&formatted),
        "fmt must be idempotent"
    );
}

// ── HIGH-4: cross-module struct construction & lock_in methods ──

#[test]
fn test_day1_high4_cross_module_struct_and_factory_methods_all_tiers() {
    let tmp = tempfile::tempdir().expect("tempdir");

    let models_hr = r#"
out aura Scorable {uwu}
    cook score_val |&me| ~> d-_-b >_<
{owo}

out drip Ticket {uwu}
    out d-_-b id >_<
    out d-_-b points >_<
{owo}

lock_in Ticket {uwu}
    cook boost |&jk me, d-_-b delta| {uwu}
        my points ~> my points +_+ delta >_<
    {owo}
{owo}

lock_in Ticket's Scorable {uwu}
    cook score_val |&me| ~> d-_-b {uwu}
        cooked my id *_* 10 +_+ my points >_<
    {owo}
{owo}
"#;

    let modb_hr = r#"
out drip Item {uwu}
    out $_$ label >_<
    out d-_-b weight >_<
{owo}

lock_in Item {uwu}
    cook bump |&jk me, d-_-b add| ~> d-_-b {uwu}
        my weight ~> my weight +_+ add >_<
        cooked my weight >_<
    {owo}
{owo}

out cook make_item |$_$ name, d-_-b w| ~> Item {uwu}
    cooked Item {| label: name, weight: w |} >_<
{owo}
"#;

    let main_hr = r#"
tax models >_<
tax modb >_<

cook main || {uwu}
    jk t ~> models' Ticket {| id: 3, points: 7 |} >_<
    t's boost 5 // >_<
    ngl (t's score_val //) >_<

    jk it ~> modb's make_item {{auth}} / 8 // >_<
    fr d-_-b updated ~> it's bump 5 // >_<
    ngl it's label >_<
    ngl updated >_<
{owo}

main // >_<
"#;

    std::fs::write(tmp.path().join("models.hr"), models_hr).expect("write models.hr");
    std::fs::write(tmp.path().join("modb.hr"), modb_hr).expect("write modb.hr");
    let main_path = tmp.path().join("main.hr");
    std::fs::write(&main_path, main_hr).expect("write main.hr");

    assert_four_tier_file_parity(&main_path, "42\nauth\n13");
}

// ── HIGH-5: vibe_check struct patterns ──────────────────────────

#[test]
fn test_day1_high5_vibe_check_struct_patterns_all_tiers_and_fmt() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let src_path = tmp.path().join("high5_struct_pat.hr");
    let src = r#"
drip Pt {uwu}
    d-_-b x >_<
    d-_-b y >_<
{owo}

cook show |Pt p| ~> d-_-b {uwu}
    vibe_check p {uwu}
        |> Pt {| y: second, x: first |} => cooked first *_* 10 +_+ second >_< xD
    {owo}
{owo}

cook shorthand_and_lit |Pt p| ~> d-_-b {uwu}
    vibe_check p {uwu}
        |> Pt {| x: 0, y |} => cooked y +_+ 100 >_< xD
        |> Pt {| y: b, x: a |} => cooked a *_* 100 +_+ b >_< xD
    {owo}
{owo}

ngl (show (Pt {| x: 4, y: 2 |}) //) >_<
ngl (shorthand_and_lit (Pt {| x: 0, y: 7 |}) //) >_<
ngl (shorthand_and_lit (Pt {| x: 3, y: 9 |}) //) >_<
"#;
    std::fs::write(&src_path, src).expect("write high5");
    assert_four_tier_file_parity(&src_path, "42\n107\n309");

    // Formatter must preserve field names and order (not positional Pt(second, first))
    let formatted = format_source(src);
    assert!(
        formatted.contains("Pt {| y: second, x: first |}"),
        "formatter must preserve struct pattern field names and order:\n{formatted}"
    );
    assert!(
        !formatted.contains("Pt(second, first)"),
        "formatter must never convert struct pattern into positional tuple syntax:\n{formatted}"
    );
    assert_eq!(
        formatted,
        format_source(&formatted),
        "struct pattern formatting must be idempotent"
    );

    // Exhaustiveness error on non-exhaustive struct match must show actual struct name, not "named type"
    let bad_src = r#"
drip Pt {uwu}
    d-_-b x >_<
    d-_-b y >_<
{owo}

cook bad |Pt p| ~> d-_-b {uwu}
    vibe_check p {uwu}
        |> Pt {| x: 0, y |} => cooked y >_< xD
    {owo}
{owo}
"#;
    let err =
        check_source_in_dir(bad_src, None).expect_err("non-exhaustive struct match must fail");
    assert!(
        err.contains("Pt") && !err.contains("named type"),
        "exhaustiveness error must name 'Pt' instead of 'named type', got: {err}"
    );
}

// ── HIGH-6: --backend llvm --emit-asm emits assembly text ───────

#[cfg(feature = "codegen")]
#[test]
fn test_day1_high6_llvm_emit_asm_writes_assembly_not_elf() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let src_path = tmp.path().join("asm_test.hr");
    let asm_path = tmp.path().join("asm_test.s");
    std::fs::write(
        &src_path,
        "cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a +_+ b >_< {owo}\nngl (add 20 / 22 //) >_<\n",
    )
    .expect("write asm_test.hr");

    let out = run_cli(&[
        "build",
        "--backend",
        "llvm",
        "--emit-asm",
        src_path.to_str().unwrap(),
        "-o",
        asm_path.to_str().unwrap(),
    ]);
    assert!(
        out.status.success(),
        "--backend llvm --emit-asm failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let raw = std::fs::read(&asm_path).expect("read emitted .s");
    assert!(
        !raw.starts_with(b"\x7fELF"),
        "--backend llvm --emit-asm must NOT write an ELF binary!"
    );
    let asm_text = String::from_utf8(raw).expect("emitted .s must be valid UTF-8 assembly text");
    assert!(
        asm_text.contains(".text") || asm_text.contains("add:"),
        "emitted .s must contain real assembly directives/labels:\n{}",
        &asm_text[..asm_text.len().min(400)]
    );
}

// ── MEDIUM-1: Qualified enum variant name collision across moods ─

#[test]
fn test_day1_med1_qualified_enum_variant_no_collision_and_type_names() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let models_hr = r#"
out mood TicketKind {uwu}
    Bug(d-_-b) >_<
    Feature(d-_-b, $_$) >_<
    Chore >_<
{owo}

out cook kind_weight |TicketKind k| ~> d-_-b {uwu}
    vibe_check k {uwu}
        |> TicketKind's Bug(sev) => cooked sev *_* 10 >_< xD
        |> TicketKind's Feature(pts, area) => cooked pts +_+ #area >_< xD
        |> TicketKind's Chore => cooked 1 >_< xD
    {owo}
{owo}
"#;
    let main_hr = r#"
tax models >_<

mood TicketKindLocal {uwu}
    Bug(d-_-b) >_<
    Feature(d-_-b, $_$) >_<
    Chore >_<
{owo}

cook main || {uwu}
    fr d-_-b w ~> models' kind_weight (models' TicketKind's Feature 4 / {{core}} //) // >_<
    fr d-_-b c ~> models' kind_weight (models' TicketKind's Chore) // >_<
    ngl w >_<
    ngl c >_<
{owo}

main // >_<
"#;
    std::fs::write(tmp.path().join("models.hr"), models_hr).expect("write models.hr");
    let main_path = tmp.path().join("main.hr");
    std::fs::write(&main_path, main_hr).expect("write main.hr");

    assert_four_tier_file_parity(&main_path, "8\n1");

    // Passing TicketKindLocal to models' kind_weight must report real type names, not "named type"
    let bad_main = r#"
tax models >_<

mood TicketKindLocal {uwu}
    Bug(d-_-b) >_<
    Feature(d-_-b, $_$) >_<
    Chore >_<
{owo}

cook main || {uwu}
    fr d-_-b w ~> models' kind_weight (TicketKindLocal's Feature 4 / {{core}} //) // >_<
    ngl w >_<
{owo}
"#;
    let err = check_source_in_dir(bad_main, Some(tmp.path().to_path_buf()))
        .expect_err("wrong enum type must fail typecheck");
    assert!(
        !err.contains("named type"),
        "type mismatch error must print concrete type names instead of 'named type', got: {err}"
    );
}

// ── MEDIUM-2: fmt preserves tuple/struct destructuring cleanly ──

#[test]
fn test_day1_med2_fmt_no_hr_destruct_leak_and_executes() {
    let src = r#"
drip Point {uwu}
    d-_-b x >_<
    d-_-b y >_<
{owo}

cook main || {uwu}
    fr (lo, hi) ~> (10, 20) >_<
    fr pt ~> Point {| x: lo, y: hi |} >_<
    fr Point {| y: vertical, x |} ~> pt >_<
    ngl x +_+ vertical >_<
{owo}

main // >_<
"#;
    let formatted = format_source(src);
    assert!(
        !formatted.contains("_hr_destruct_"),
        "fmt must never leak _hr_destruct_ temporaries:\n{formatted}"
    );
    assert!(
        !formatted.contains("_hr_discard_"),
        "fmt must never leak _hr_discard_ temporaries:\n{formatted}"
    );
    assert!(
        formatted.contains("fr (lo, hi) ~> (10, 20) >_<"),
        "fmt must preserve tuple destructuring:\n{formatted}"
    );
    assert!(
        formatted.contains("fr Point {| y: vertical, x |} ~> pt >_<"),
        "fmt must preserve struct destructuring:\n{formatted}"
    );
    assert_eq!(
        formatted,
        format_source(&formatted),
        "fmt must be idempotent"
    );

    let tmp = tempfile::tempdir().expect("tempdir");
    let src_path = tmp.path().join("med2_destruct.hr");
    std::fs::write(&src_path, &formatted).expect("write med2");
    assert_four_tier_file_parity(&src_path, "30");
}

// ── MEDIUM-3: i64::MIN /_/ -1 tier parity across all 4 tiers ────

#[test]
fn test_day1_med3_i64_min_div_neg1_all_four_tiers_parity() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let src_path = tmp.path().join("med3_min_div.hr");
    let src = r#"
fr d-_-b min_i64 ~> 0x8000_0000_0000_0000 >_<
fr d-_-b neg1 ~> 0 -_- 1 >_<
ngl (min_i64 /_/ neg1) >_<
ngl (min_i64 %_% neg1) >_<
"#;
    std::fs::write(&src_path, src).expect("write med3");
    let expected = format!("{}\n0", i64::MIN);
    assert_four_tier_file_parity(&src_path, &expected);
}

// ── LOW-1, LOW-2, LOW-4, LOW-5, LOW-6 quick wins ────────────────

#[test]
fn test_day1_low_cli_doc_lint_init_and_path_display() {
    let tmp = tempfile::tempdir().expect("tempdir");

    // LOW-1: doc does not print `|me self|` and uses possessive_form for Metrics' Inspector
    let doc_src_path = tmp.path().join("doc_sample.hr");
    let doc_src = r#"
out aura Inspector {uwu}
    cook inspect |&me, d-_-b scale| ~> d-_-b >_<
{owo}

drip Metrics {uwu}
    d-_-b val >_<
{owo}

lock_in Metrics' Inspector {uwu}
    cook inspect |&me, d-_-b scale| ~> d-_-b {uwu}
        cooked my val *_* scale >_<
    {owo}
{owo}
"#;
    std::fs::write(&doc_src_path, doc_src).expect("write doc_sample");
    let doc_out = run_cli(&["doc", doc_src_path.to_str().unwrap()]);
    assert!(doc_out.status.success(), "hr-lang doc failed");
    let doc_md = String::from_utf8_lossy(&doc_out.stdout);
    assert!(
        !doc_md.contains("me self"),
        "hr-lang doc must not print 'me self':\n{doc_md}"
    );
    assert!(
        doc_md.contains("Metrics' Inspector") && !doc_md.contains("Metrics's Inspector"),
        "hr-lang doc must use possessive_form:\n{doc_md}"
    );

    // LOW-2: linter skips dead-function on aura decls & out cook, unused-variable on Crashout guards, no "(Err)"
    let lint_src = r#"
out aura Speaker {uwu}
    cook speak |&me| ~> $_$ >_<
{owo}

drip Guard {uwu}
    d-_-b id >_<
{owo}

lock_in Guard's Crashout {uwu}
    cook on_crashout |&jk me| {uwu}
        ngl my id >_<
    {owo}
{owo}

out cook public_lib_fn || ~> d-_-b {uwu}
    fr Guard _guard_holder ~> Guard {| id: 1 |} >_<
    fr Guard guard ~> Guard {| id: 2 |} >_<
    cooked 42 >_<
{owo}

cook handle_res || {uwu}
    fr r ~> nice(1) >_<
    vibe_check r {uwu}
        |> nice(v) => ngl v >_< xD
        |> _ => ngl 0 >_< xD
    {owo}
{owo}
"#;
    let tokens = tokenize(lint_src).expect("lex lint_src");
    let prog = parse(tokens).expect("parse lint_src");
    let diags = linter::lint(&prog);
    assert!(
        !diags.iter().any(|d| d.rule_name == "dead-function"
            && (d.message.contains("speak") || d.message.contains("public_lib_fn"))),
        "aura methods and out cook functions must not trigger dead-function: {diags:?}"
    );
    assert!(
        !diags
            .iter()
            .any(|d| d.rule_name == "unused-variable" && d.message.contains("`guard`")),
        "Crashout guard bindings must not trigger unused-variable: {diags:?}"
    );
    assert!(
        !diags.iter().any(|d| d.message.contains("(Err)")),
        "linter diagnostics must use HR-Lang 'dang' wording without '(Err)': {diags:?}"
    );

    // LOW-4: --help includes aarch64 and absolute -o does not print .//abs/path
    let help_out = run_cli(&["build", "--help"]);
    assert!(help_out.status.success());
    let help_text = String::from_utf8_lossy(&help_out.stdout);
    assert!(
        help_text.contains("aarch64"),
        "build --help must list aarch64 target:\n{help_text}"
    );

    // LOW-5: hr-lang init emits edition = "2024" matching root hookups.toml
    let proj_dir = tmp.path().join("init_proj");
    let init_out = run_cli(&["init", proj_dir.to_str().unwrap()]);
    assert!(init_out.status.success(), "hr-lang init failed");
    let hookups = std::fs::read_to_string(proj_dir.join("hookups.toml")).expect("read hookups");
    assert!(
        hookups.contains("edition = \"2024\""),
        "hr-lang init hookups.toml must use edition = \"2024\":\n{hookups}"
    );

    // LOW-6: LSP hover uses HR-Lang `|T item|` param formatting instead of Rust `|item: T|`
    #[cfg(feature = "lsp")]
    {
        let hover_src = "cook greet |$_$ name, d-_-b times| ~> $_$ {uwu} cooked name >_< {owo}\n";
        let h_prog = parse(tokenize(hover_src).expect("lex")).expect("parse");
        let hover = hr_lang::lsp::hover_info(&h_prog, "greet").expect("hover greet");
        assert!(
            hover.contains("|$_$ name, d-_-b times|"),
            "LSP hover must format params as `|T name|`: {hover}"
        );
    }
}
