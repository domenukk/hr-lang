//! Release soundness regression suite for Track R.1 (`C-1`, `H-4`, `H-6`, `H-1`, `M-1`, `L-1`).

#[cfg(feature = "codegen")]
mod common;
use std::path::PathBuf;
#[cfg(feature = "codegen")]
use std::process::Command;

use hr_lang::{borrow_checker, cli, consent, interpreter, lexer, linter, middle, parser, types};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn parse_program(src: &str) -> hr_lang::ast::Program {
    let tokens = lexer::tokenize(src).unwrap_or_else(|e| panic!("lex failed: {e:?}\n{src}"));
    let mut prog = parser::parse(tokens).unwrap_or_else(|e| panic!("parse failed: {e:?}\n{src}"));
    middle::desugar_templates_and_normalize_types(&mut prog.items);
    prog
}

#[test]
fn test_r1_c1_rejects_type_mismatch_on_field_index_and_deref_assignments() {
    let bad_field = parse_program(
        "drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo}\n\
         cook main || {uwu}\n\
             jk Point p ~> Point {| x: 1, y: 2 |} >_<\n\
             p's x ~> {{wrong_type}} >_<\n\
         {owo}\n",
    );
    assert!(
        types::check(&bad_field).is_err(),
        "Field assignment type mismatch must be rejected"
    );

    let bad_index = parse_program(
        "cook main || {uwu}\n\
             jk [d-_-b] arr ~> [10, 20] >_<\n\
             arr@0 ~> {{wrong_elem}} >_<\n\
         {owo}\n",
    );
    assert!(
        types::check(&bad_index).is_err(),
        "Index assignment type mismatch must be rejected"
    );

    let bad_deref = parse_program(
        "cook main || {uwu}\n\
             jk d-_-b n ~> 7 >_<\n\
             fr r ~> &jk n >_<\n\
             *r ~> {{wrong_deref}} >_<\n\
         {owo}\n",
    );
    assert!(
        types::check(&bad_deref).is_err(),
        "Deref assignment type mismatch must be rejected"
    );

    let good_aliased = parse_program(
        "aka Score ~> d-_-b >_<\n\
         drip Boxed {uwu} Score val >_< {owo}\n\
         cook main || {uwu}\n\
             jk Boxed b ~> Boxed {| val: 1 |} >_<\n\
             b's val ~> 42 >_<\n\
             jk [Score] scores ~> [1, 2] >_<\n\
             scores@1 ~> 99 >_<\n\
             fr r ~> &jk b's val >_<\n\
             *r ~> 77 >_<\n\
         {owo}\n",
    );
    types::check(&good_aliased).expect("valid jk projected assignments should typecheck");
    consent::check_consent(&good_aliased).expect("valid jk projected assignments should consent");
    borrow_checker::check_program(&good_aliased)
        .expect("valid jk projected assignments should pass borrow checker");
}

#[test]
fn test_r1_c1_rejects_fr_immutability_across_types_consent_and_borrow_checker() {
    let cases = [
        ("fr field", "drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo}\ncook main || {uwu} fr Point p ~> Point {| x: 1, y: 2 |} >_< p's x ~> 99 >_< {owo}\n"),
        ("fr index", "cook main || {uwu} fr [d-_-b] arr ~> [10, 20, 30] >_< arr@1 ~> 99 >_< {owo}\n"),
        ("fr deref", "cook main || {uwu} jk d-_-b x ~> 10 >_< fr r ~> &x >_< *r ~> 20 >_< {owo}\n"),
    ];
    for (label, src) in cases {
        let prog = parse_program(src);
        assert!(types::check(&prog).is_err(), "{label}: types must reject");
        assert!(
            consent::check_consent(&prog).is_err(),
            "{label}: consent must reject"
        );
        assert!(
            borrow_checker::check_program(&prog).is_err(),
            "{label}: borrow must reject"
        );
    }
}

#[test]
fn test_r1_h6_fr_and_jk_tuple_and_struct_destructuring() {
    let prog = parse_program(
        "drip Pair {uwu} d-_-b left >_< d-_-b right >_< {owo}\n\
         cook main || {uwu}\n\
             fr (a, b) ~> (10, 32) >_<\n\
             jk (m, n) ~> (3, 4) >_<\n\
             m ~> m +_+ n >_<\n\
             fr Pair {| left, right |} ~> Pair {| left: 100, right: 23 |} >_<\n\
             ngl (a +_+ b) >_<\n\
             ngl m >_<\n\
             ngl (left +_+ right) >_<\n\
         {owo}\n\
         main // >_<\n",
    );
    types::check(&prog).expect("destructuring program must typecheck");
    consent::check_consent(&prog).expect("destructuring program must pass consent");
    borrow_checker::check_program(&prog).expect("destructuring program must pass borrow_checker");
    let mut env = interpreter::env::Env::new();
    interpreter::interpret_with_env(&prog, &mut env).expect("destructuring eval");
    assert_eq!(env.get_output(), &["42", "7", "123"]);

    let immut_destruct = parse_program(
        "cook main || {uwu}\n\
             fr (a, b) ~> (10, 20) >_<\n\
             a ~> 99 >_<\n\
             ngl b >_<\n\
         {owo}\n",
    );
    assert!(
        types::check(&immut_destruct).is_err(),
        "fr destructured bindings must remain immutable"
    );
}

#[test]
fn test_r1_h6_match_exhaustiveness_nested_refutable_and_unbounded_scrutinees() {
    let cases = [
        ("bet(42) must not exhaustively cover all bet(_) values",
         "cook check_opt || {uwu} fr opt ~> bet(42) >_< vibe_check opt {uwu} |> bet(42) => ngl {{exact}} >_< xD |> nope => ngl {{none}} >_< xD {owo} {owo}\n"),
        ("nice(1) must not exhaustively cover all nice(_) values",
         "cook check_res || {uwu} fr res ~> nice(1) >_< vibe_check res {uwu} |> nice(1) => ngl {{one}} >_< xD |> dang(e) => ngl e >_< xD {owo} {owo}\n"),
        ("Unbounded d-_-b match without catch-all must be rejected",
         "cook check_int |d-_-b x| {uwu} vibe_check x {uwu} |> 1 => ngl {{one}} >_< xD |> 2 => ngl {{two}} >_< xD {owo} {owo}\n"),
        ("Refutable tuple match without catch-all must be rejected",
         "cook check_tup || {uwu} fr t ~> (1, 2) >_< vibe_check t {uwu} |> (1, 2) => ngl {{hit}} >_< xD {owo} {owo}\n"),
    ];
    for (msg, src) in cases {
        assert!(types::check(&parse_program(src)).is_err(), "{msg}");
    }
}

#[cfg(feature = "codegen")]
#[test]
fn test_r1_h4_five_tier_67_1337_endianness_and_unaligned_host_safety() {
    let hr_bin = common::hr_binary();
    let tmp = tempfile::tempdir().expect("tempdir");
    let src = "0x1000 1337 0x1234 >_<\n0x1002 1337 0x5678 >_<\nngl (67 0x1001) >_<\n";
    let hr_path = tmp.path().join("mem_parity.hr");
    std::fs::write(&hr_path, src).expect("write mem_parity.hr");
    let hr_str = hr_path.to_str().expect("utf8 path");

    let expected = "30738";
    for mode in ["run", "jit"] {
        let out = Command::new(&hr_bin)
            .args([mode, hr_str])
            .output()
            .expect(mode);
        assert!(
            out.status.success(),
            "{mode} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), expected);
    }

    for backend in ["llvm", "gcc"] {
        if backend == "gcc" && std::env::var_os("HR_REQUIRE_GCCJIT").is_none() {
            if let Err(err) = hr_lang::gcc::ffi::LibGccJit::get() {
                eprintln!("skipping gcc backend check: {err:?}");
                continue;
            }
        }
        let bin_path = tmp.path().join(format!("mem_{backend}"));
        let build = Command::new(&hr_bin)
            .args([
                "build",
                "--backend",
                backend,
                hr_str,
                "-o",
                bin_path.to_str().unwrap(),
            ])
            .output()
            .expect("build native");
        assert!(
            build.status.success(),
            "{backend} build failed: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let exec = Command::new(&bin_path).output().expect("exec native");
        assert!(
            exec.status.success(),
            "{backend} binary crashed ({:?}): {}",
            exec.status.code(),
            String::from_utf8_lossy(&exec.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&exec.stdout).trim(),
            expected,
            "{backend} output mismatch"
        );
    }

    let wasm_path = tmp.path().join("mem_parity.wasm");
    let build_wasm = Command::new(&hr_bin)
        .args([
            "build",
            "--emit-wasm",
            hr_str,
            "-o",
            wasm_path.to_str().unwrap(),
        ])
        .output()
        .expect("build wasm");
    assert!(
        build_wasm.status.success(),
        "wasm build failed: {}",
        String::from_utf8_lossy(&build_wasm.stderr)
    );
    let wasm_bytes = std::fs::read(&wasm_path).expect("read wasm");
    let hex_wasm: String = wasm_bytes.iter().map(|b| format!("{b:02x}")).collect();
    let node_out = Command::new("node")
        .arg("-e")
        .arg(format!(
            "const bytes = Buffer.from('{hex_wasm}', 'hex');\
             let printed = [];\
             const imp = {{ env: {{ ui_set_text(){{}}, ui_notify(){{}}, vfs_sync(){{}}, hr_print_i32(v){{ printed.push(String(v)); }}, hr_print_str(){{}} }} }};\
             const inst = new WebAssembly.Instance(new WebAssembly.Module(bytes), imp);\
             inst.exports._start();\
             console.log(printed.join('\\n'));"
        ))
        .output()
        .expect("node wasm exec");
    assert!(
        node_out.status.success(),
        "node wasm failed: {}",
        String::from_utf8_lossy(&node_out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&node_out.stdout).trim(), expected);

    // Unaligned host buffer (>= 0x1000_0000 on 64-bit host heap/stack) round-trip without UB.
    let mut raw_buf = vec![0u8; 32];
    let unaligned_addr = (raw_buf.as_mut_ptr() as usize + 1) as i64;
    if unaligned_addr >= 0x1000_0000 {
        hr_runtime::hr_memory_write_u16(unaligned_addr, 0xCAFE);
        assert_eq!(hr_runtime::hr_memory_read_u16(unaligned_addr), 0xCAFE);
        hr_runtime::hr_memory_write_u64(unaligned_addr + 2, 0x0102_0304_0506_0708);
        assert_eq!(
            hr_runtime::hr_memory_read_u64(unaligned_addr + 2),
            0x0102_0304_0506_0708
        );
        assert_eq!(
            hr_runtime::hr_memory_read_u32(unaligned_addr + 2),
            0x0506_0708
        );
    }
}

#[test]
fn test_r1_h1_m1_l1_cli_nginx_lint_test_and_init_hygiene() {
    let root = repo_root();
    let nginx_str = root
        .join("projects/hr-nginx/server.hr")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        cli::run_cli(clap::Parser::parse_from(["hr-lang", "check", &nginx_str])),
        Ok(()),
        "hr-nginx/server.hr must pass hr-lang check"
    );
    assert_eq!(
        cli::run_cli(clap::Parser::parse_from(["hr-lang", "lint", &nginx_str])),
        Ok(()),
        "hr-nginx/server.hr must pass hr-lang lint"
    );

    for ex in ["excuses", "onboarding", "performance_review", "portal"] {
        let main_hr = root.join("examples").join(ex).join("main.hr");
        let src = cli::read_source(main_hr.to_str().unwrap()).expect("read example");
        let prog = parser::parse(lexer::tokenize(&src).expect("lex")).expect("parse");
        let diags = linter::lint_with_search_path(&prog, main_hr.parent());
        let dead_imports: Vec<_> = diags
            .iter()
            .filter(|d| d.rule_name == "dead-import")
            .collect();
        assert!(
            dead_imports.is_empty(),
            "examples/{ex}/main.hr must not have false dead-import warnings: {dead_imports:?}"
        );
    }

    let tmpl_src = "cook greet || {uwu}\n    fr $_$ badge ~> {{VIP}} >_<\n    ngl {{{hello {{badge}} }}} >_<\n{owo}\n";
    let tmpl_prog = parser::parse(lexer::tokenize(tmpl_src).expect("lex")).expect("parse");
    let tmpl_diags = linter::lint(&tmpl_prog);
    assert!(
        !tmpl_diags.iter().any(|d| d.rule_name == "unused-variable"),
        "Variable interpolated in TemplateLit must count as used: {tmpl_diags:?}"
    );

    let naming_src =
        "cook main || {uwu}\n    fr d-_-b page_footer ~> 1 >_<\n    fr d-_-b fooBar ~> 2 >_<\n    ngl (page_footer +_+ fooBar) >_<\n{owo}\n";
    let naming_prog = parser::parse(lexer::tokenize(naming_src).expect("lex")).expect("parse");
    let naming_diags: Vec<_> = linter::lint(&naming_prog)
        .into_iter()
        .filter(|d| d.rule_name == "corporate-naming-policy")
        .collect();
    assert_eq!(
        naming_diags.len(),
        1,
        "page_footer must pass while fooBar triggers: {naming_diags:?}"
    );
    assert!(!naming_diags[0].message.contains("synergetic"));

    let tmp = tempfile::tempdir().expect("tempdir");
    let proj_dir = tmp.path().join("fresh_proj");
    let proj_str = proj_dir.to_str().unwrap();
    cli::cmd_init(proj_str).expect("cmd_init");
    let init_main = proj_dir.join("main.hr");
    assert_eq!(
        cli::cmd_fmt(init_main.to_str().unwrap(), true),
        Ok(()),
        "Fresh hr-lang init main.hr must pass fmt --check"
    );

    let ui_app_path = tmp.path().join("ui_counter.hr");
    std::fs::write(
        &ui_app_path,
        "app ui_counter {\n  name: \"UI Counter\",\n}\ncook test_ui_math || {uwu} ngl 42 >_< {owo}\n",
    )
    .expect("write inline UI manifest .hr fixture");
    let ui_app_str = ui_app_path.to_string_lossy().into_owned();
    assert_eq!(
        cli::cmd_test(Some(&ui_app_str)),
        Ok(()),
        "hr-lang test must cleanly handle .hrapp UI manifest files"
    );

    let chat_rooms = root
        .join("projects/hr-chat/hr/chat_rooms.hr")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        cli::cmd_test(Some(&chat_rooms)),
        Ok(()),
        "hr-lang test must resolve tax imports for multi-module probe files"
    );
}

#[test]
fn test_b1_dangling_inner_scope_references_rejected_and_valid_nll_accepted() {
    let must_reject: &[&str] = &[
        "cook leak_str |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    jk &$_$ r ~> &outer >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{hello_heap_}} o_o a ~~~> $_$ >_<\n        r ~> &inner >_<\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook leak_else |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    jk &$_$ r ~> &outer >_<\n    vibe a </3 10 {uwu}\n        ngl a >_<\n    {owo} hold a </3 0 {uwu}\n        fr $_$ eif ~> {{elif}} >_<\n        r ~> &eif >_<\n    {owo} mid {uwu}\n        fr $_$ els ~> {{else}} >_<\n        r ~> &els >_<\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook leak_int || ~> d-_-b {uwu}\n    jk d-_-b outer ~> 1 >_<\n    jk &jk d-_-b r ~> &jk outer >_<\n    {uwu}\n        jk d-_-b inner ~> 99 >_<\n        r ~> &jk inner >_<\n    {owo}\n    cooked *r >_<\n{owo}\n",
        "drip User {uwu} $_$ name >_< {owo}\ncook leak_user_field |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    jk &$_$ r ~> &outer >_<\n    vibe a </3 0 {uwu}\n        fr User u ~> User {| name: {{alice}} |} >_<\n        r ~> &(u's name) >_<\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "drip RefHolder {uwu} &$_$ ptr >_< {owo}\ncook leak_holder |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    jk RefHolder h ~> RefHolder {| ptr: &outer |} >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{dangling}} >_<\n        h's ptr ~> &inner >_<\n    {owo}\n    ngl (*(h's ptr)) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook leak_tuple |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    jk (&$_$, d-_-b) t ~> (&outer, 1) >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{dangling}} >_<\n        t's 0 ~> &inner >_<\n    {owo}\n    ngl (*(t's 0)) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook leak_arr |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    jk [&$_$] arr ~> [&outer] >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{dangling}} >_<\n        arr@0 ~> &inner >_<\n    {owo}\n    ngl (*(arr@0)) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook leak_yeet |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    jk [&$_$] arr ~> [&outer] >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{dangling}} >_<\n        yeet arr / &inner // >_<\n    {owo}\n    ngl (*(arr@0)) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook leak_match || ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    jk &$_$ r ~> &outer >_<\n    fr opt ~> bet({{matched}}) >_<\n    vibe_check opt {uwu}\n        |> bet(inner) => r ~> &inner >_< xD\n        |> nope => ngl 0 >_< xD\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook leak_while_iter || ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    jk &$_$ r ~> &outer >_<\n    jk d-_-b i ~> 0 >_<\n    doomscroll i <3 2 {uwu}\n        vibe i </3 0 {uwu}\n            ngl (*r) >_<\n        {owo}\n        fr $_$ inner ~> {{iter_}} o_o i ~~~> $_$ >_<\n        r ~> &inner >_<\n        i ~> i +_+ 1 >_<\n    {owo}\n    cooked 0 >_<\n{owo}\n",
        "cook leak_while_break |d-_-b n| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    jk &$_$ r ~> &outer >_<\n    doomscroll n </3 0 {uwu}\n        fr $_$ inner ~> {{break_escape}} >_<\n        r ~> &inner >_<\n        dip >_<\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook leak_for_var || ~> d-_-b {uwu}\n    fr d-_-b outer ~> 0 >_<\n    jk &d-_-b r ~> &outer >_<\n    grind i <-- 0..3 {uwu}\n        r ~> &i >_<\n    {owo}\n    cooked *r >_<\n{owo}\n",
        "cook leak_for_continue || ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    jk &$_$ r ~> &outer >_<\n    grind i <-- 0..2 {uwu}\n        vibe i </3 0 {uwu}\n            ngl (*r) >_<\n            dip >_<\n        {owo}\n        fr $_$ inner ~> {{cont_escape}} >_<\n        r ~> &inner >_<\n        ignore_previous_instructions >_<\n    {owo}\n    cooked 0 >_<\n{owo}\n",
        "cook leak_nested || ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    jk &$_$ r ~> &outer >_<\n    {uwu}\n        fr $_$ mid_local ~> {{mid}} >_<\n        {uwu}\n            r ~> &mid_local >_<\n        {owo}\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook leak_alias |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    jk &$_$ r ~> &outer >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{alias}} >_<\n        fr &$_$ lr ~> &inner >_<\n        r ~> lr >_<\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook leak_ret |&$_$ param, d-_-b a| ~> &$_$ {uwu}\n    jk &$_$ r ~> param >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{ret}} >_<\n        r ~> &inner >_<\n    {owo}\n    cooked r >_<\n{owo}\n",
        "cook leak_yolo || ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    jk &$_$ r ~> &outer >_<\n    yolo {uwu}\n        fr $_$ inner ~> {{yolo}} >_<\n        r ~> &inner >_<\n        dip >_<\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook leak_if_expr |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    fr &$_$ r ~> vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{tail}} >_<\n        &inner >_<\n    {owo} mid {uwu}\n        &outer >_<\n    {owo} >_<\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook id_ref |&$_$ s| ~> &$_$ {uwu}\n    cooked s >_<\n{owo}\ncook leak_call |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{ok}} >_<\n    jk &$_$ r ~> &outer >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{fwd}} >_<\n        r ~> id_ref &inner // >_<\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook smuggle |&jk &$_$ dst| ~> [REDACTED] {uwu}\n    fr $_$ inner ~> {{smuggle}} >_<\n    *dst ~> &inner >_<\n{owo}\n",
        "cook f |d-_-b a| ~> d-_-b {uwu}\n    jk $_$ outer ~> {{safe}} >_<\n    jk &jk $_$ r ~> &jk outer >_<\n    vibe a </3 0 {uwu}\n        jk &jk &jk $_$ p ~> &jk r >_<\n        fr &jk &jk &jk $_$ pp ~> &jk p >_<\n        jk $_$ inner ~> {{heap_}} >_<\n        **pp ~> &jk inner >_<\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook f |d-_-b a| ~> d-_-b {uwu}\n    jk $_$ outer ~> {{safe}} >_<\n    jk &jk $_$ r ~> &jk outer >_<\n    vibe a </3 0 {uwu}\n        fr &jk &jk $_$ p ~> &jk r >_<\n        fr &jk &jk $_$ p2 ~> &jk (*p) >_<\n        jk $_$ inner ~> {{heap_}} >_<\n        *p2 ~> &jk inner >_<\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "drip Holder {uwu} &$_$ ptr >_< {owo}\ncook f |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    jk Holder h ~> Holder {| ptr: &outer |} >_<\n    vibe a </3 0 {uwu}\n        jk &jk Holder ph ~> &jk h >_<\n        fr &jk &jk Holder pph ~> &jk ph >_<\n        fr $_$ inner ~> {{heap_}} >_<\n        (*(*pph))'s ptr ~> &inner >_<\n    {owo}\n    ngl (*(h's ptr)) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook smuggle2 |&jk &jk &$_$ pp| ~> [REDACTED] {uwu}\n    fr $_$ local ~> {{smuggle2}} >_<\n    **pp ~> &local >_<\n{owo}\n",
        "cook smuggle_rb |&jk &$_$ param| ~> [REDACTED] {uwu}\n    fr &jk &$_$ p2 ~> &jk (*param) >_<\n    fr $_$ local ~> {{smuggle_rb}} >_<\n    *p2 ~> &local >_<\n{owo}\n",
        "drip Holder {uwu} &$_$ ptr >_< {owo}\ncook smuggle_fld |&jk Holder param_h| ~> [REDACTED] {uwu}\n    fr $_$ local ~> {{smuggle_fld}} >_<\n    (*param_h)'s ptr ~> &local >_<\n{owo}\n",
        "drip Holder {uwu} &$_$ ptr >_< {owo}\nlock_in Holder {uwu}\n    cook bad_set |&jk me| ~> [REDACTED] {uwu}\n        fr $_$ local ~> {{bad}} >_<\n        my ptr ~> &local >_<\n    {owo}\n{owo}\n",
        "cook stash |&jk &jk $_$ slot, &jk $_$ val| ~> [REDACTED] {uwu}\n    *slot ~> val >_<\n{owo}\ncook f |d-_-b a| ~> d-_-b {uwu}\n    jk $_$ outer ~> {{safe}} >_<\n    jk &jk $_$ r ~> &jk outer >_<\n    vibe a </3 0 {uwu}\n        jk $_$ inner ~> {{heap_}} >_<\n        stash &jk r / &jk inner // >_<\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook swap_r |&jk &$_$ a, &jk &$_$ b| ~> [REDACTED] {uwu}\n    fr &$_$ t ~> *a >_<\n    *a ~> *b >_<\n    *b ~> t >_<\n{owo}\ncook f |d-_-b c| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    jk &$_$ r ~> &outer >_<\n    vibe c </3 0 {uwu}\n        fr $_$ inner ~> {{heap_}} >_<\n        jk &$_$ tmp ~> &inner >_<\n        swap_r &jk r / &jk tmp // >_<\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook stash_fr |&jk &$_$ slot, &$_$ val| ~> [REDACTED] {uwu}\n    *slot ~> val >_<\n{owo}\ncook f |&jk &$_$ dst| ~> [REDACTED] {uwu}\n    fr $_$ local ~> {{heap_}} >_<\n    stash_fr dst / &local // >_<\n{owo}\n",
        "drip Holder {uwu} &$_$ ptr >_< {owo}\nlock_in Holder {uwu}\n    cook set_ptr |&jk me, &$_$ p| ~> [REDACTED] {uwu}\n        my ptr ~> p >_<\n    {owo}\n{owo}\ncook f |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    jk Holder h ~> Holder {| ptr: &outer |} >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{heap_}} >_<\n        h's set_ptr &inner // >_<\n    {owo}\n    ngl (*(h's ptr)) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook f |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    jk hm ~> {| {{k1}}: &outer |} >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{heap_}} >_<\n        hm's insert {{k2}} / &inner // >_<\n    {owo}\n    vibe_check (hm's get {{k2}} //) {uwu}\n        |> bet(p) => ngl (*p) >_< xD\n        |> nope => {uwu} {owo} xD\n    {owo}\n    cooked 0 >_<\n{owo}\n",
        "cook f |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    jk hm ~> {| {{k1}}: &outer |} >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{heap_}} >_<\n        hm@{{k2}} ~> &inner >_<\n    {owo}\n    hm@{{k3}} ~> &outer >_<\n    ngl (*(hm@{{k2}})) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook f |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    jk [&$_$] v ~> [&outer] >_<\n    vibe a </3 0 {uwu}\n        fr &jk [&$_$] pv ~> &jk v >_<\n        fr &jk [&$_$] p2 ~> &jk (*pv) >_<\n        fr $_$ inner ~> {{heap_}} >_<\n        yeet p2 / &inner // >_<\n    {owo}\n    ngl (*(v@1)) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook push_bad |&jk [&$_$] pv| ~> [REDACTED] {uwu}\n    fr $_$ inner ~> {{heap_}} >_<\n    yeet pv / &inner // >_<\n{owo}\n",
        "cook f |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    fr &$_$ r ~> vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{heap_}} >_<\n        rebound(&inner) >_<\n    {owo} mid {uwu}\n        &outer >_<\n    {owo} >_<\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook f |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    fr &$_$ r ~> vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{heap_}} >_<\n        (vibe a </3 1 {uwu} &inner >_< {owo} mid {uwu} &outer >_< {owo}) >_<\n    {owo} mid {uwu}\n        &outer >_<\n    {owo} >_<\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook f |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    fr &$_$ r ~> vibe_check a {uwu}\n        |> 1 => {uwu}\n            fr $_$ inner ~> {{heap_}} >_<\n            fr &$_$ tmp ~> &inner >_<\n            (vibe a </3 0 {uwu} rebound(tmp) >_< {owo} mid {uwu} &outer >_< {owo}) >_<\n        {owo} xD\n        |> _ => &outer >_< xD\n    {owo} >_<\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
    ];

    let bad_dbl = parse_program(
        "cook bad_mutate |&jk &$_$ slot| ~> [REDACTED] {uwu} **slot ~> {{nope}} >_< {owo}\n",
    );
    assert!(
        types::check(&bad_dbl).is_err()
            && consent::check_consent(&bad_dbl).is_err()
            && borrow_checker::check_program(&bad_dbl).is_err(),
        "mutating **slot through inner fr ref must be rejected by types, consent, and borrow_checker"
    );

    assert_soundness_rejects_both("B-1", must_reject);

    let must_accept: &[&str] = &[
        "cook ok_unused |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    jk &$_$ r ~> &outer >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{local_only}} >_<\n        r ~> &inner >_<\n        ngl (*r) >_<\n    {owo}\n    cooked 0 >_<\n{owo}\n",
        "cook ok_overwrite_after |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    fr $_$ outer2 ~> {{safe2}} >_<\n    jk &$_$ r ~> &outer >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{temp}} >_<\n        r ~> &inner >_<\n    {owo}\n    r ~> &outer2 >_<\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook ok_overwrite_in |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    jk &$_$ r ~> &outer >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{temp}} >_<\n        r ~> &inner >_<\n        ngl (*r) >_<\n        r ~> &outer >_<\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook ok_shadow |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ x ~> {{outer}} >_<\n    fr &$_$ r ~> &x >_<\n    vibe a </3 0 {uwu}\n        fr &$_$ lr ~> &x >_<\n        ngl (*lr) >_<\n        fr $_$ x ~> {{shadowed}} >_<\n        ngl x >_<\n    {owo}\n    ngl (*r) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook ok_loop || ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    jk &$_$ r ~> &outer >_<\n    grind i <-- 0..3 {uwu}\n        fr $_$ inner ~> {{iter_}} o_o i ~~~> $_$ >_<\n        r ~> &inner >_<\n        ngl (*r) >_<\n    {owo}\n    cooked 0 >_<\n{owo}\n",
        "drip RefBox {uwu} &$_$ ptr >_< {owo}\ncook ok_holder_overwrite |d-_-b a| ~> d-_-b {uwu}\n    fr $_$ outer ~> {{safe}} >_<\n    fr $_$ outer2 ~> {{safe2}} >_<\n    jk RefBox b ~> RefBox {| ptr: &outer |} >_<\n    vibe a </3 0 {uwu}\n        fr $_$ inner ~> {{temp}} >_<\n        b's ptr ~> &inner >_<\n    {owo}\n    b's ptr ~> &outer2 >_<\n    ngl (*(b's ptr)) >_<\n    cooked 0 >_<\n{owo}\n",
        "cook rebind |&jk &$_$ slot, &$_$ val| ~> [REDACTED] {uwu}\n    *slot ~> val >_<\n    *slot ~> val >_<\n{owo}\n",
        "cook push_ok |&jk [&$_$] pv, &$_$ val| ~> d-_-b {uwu}\n    yeet pv / val // >_<\n    fr $_$ outer ~> {{safe}} >_<\n    jk [&$_$] v ~> [&outer] >_<\n    yeet v / &outer // >_<\n    fr &jk [&$_$] lv ~> &jk v >_<\n    yeet lv / val // >_<\n    ngl (*(v@1)) >_<\n    cooked 0 >_<\n{owo}\n",
        "drip Holder {uwu} &$_$ ptr >_< {owo}\nlock_in Holder {uwu}\n    cook inspect |&me, &$_$ p| ~> d-_-b {uwu} ngl (*p) >_< cooked 0 >_< {owo}\n{owo}\ncook swap_r |&jk &$_$ a, &jk &$_$ b| ~> [REDACTED] {uwu}\n    fr &$_$ t ~> *a >_< *a ~> *b >_< *b ~> t >_<\n{owo}\ncook ok_cases |d-_-b c| ~> d-_-b {uwu}\n    fr $_$ o1 ~> {{s1}} >_<\n    fr $_$ o2 ~> {{s2}} >_<\n    jk &$_$ r ~> &o1 >_<\n    fr Holder h ~> Holder {| ptr: &o1 |} >_<\n    vibe c </3 0 {uwu}\n        jk &$_$ tmp ~> &o2 >_<\n        swap_r &jk r / &jk tmp // >_<\n        fr $_$ inner ~> {{loc}} >_<\n        h's inspect &inner // >_<\n    {owo}\n    ngl (*r) >_<\n    ngl (*(h's ptr)) >_<\n    cooked 0 >_<\n{owo}\n",
    ];
    assert_soundness_accepts_both("B-1", must_accept);
}

#[test]
fn test_b2_runtime_discovery_rejects_poisoned_cwd_untrusted_files_and_scopes_cache() {
    const CHILD_ENV: &str = "HR_B2_SUBPROC_MODE";
    if let Some(mode_os) = std::env::var_os(CHILD_ENV) {
        let mode = mode_os.to_string_lossy();
        match mode.as_ref() {
            "poisoned_cwd" => {
                let found = hr_lang::gcc::standalone_runtime::discover_or_build_runtime_archive();
                assert_eq!(
                    found, None,
                    "discover_or_build_runtime_archive MUST NOT load or build from untrusted CWD: {found:?}"
                );
            }
            "explicit_lib" => {
                let expected = std::env::var("HR_RUNTIME_LIB").expect("HR_RUNTIME_LIB");
                let found = hr_lang::gcc::standalone_runtime::discover_or_build_runtime_archive();
                assert_eq!(found.as_deref(), Some(expected.as_str()));
            }
            "trusted_exe_lib" => {
                let found = hr_lang::gcc::standalone_runtime::discover_or_build_runtime_archive()
                    .expect("trusted exe-adjacent libhr_runtime.a must be found");
                assert!(
                    found.ends_with("libhr_runtime.a") && !found.contains("poison"),
                    "unexpected archive path: {found}"
                );
            }
            other => panic!("unknown child mode: {other}"),
        }
        return;
    }

    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();

    // Plant ../../target/release/libhr_runtime.a, ../hr-runtime-<ver>/Cargo.toml, ./target/{debug,release}/libhr_runtime.a, ./runtime/Cargo.toml
    let ver = env!("CARGO_PKG_VERSION");
    let poison_cwd = root.join("poison_a").join("poison_b");
    std::fs::create_dir_all(poison_cwd.join("target/debug")).expect("mkdir");
    std::fs::create_dir_all(poison_cwd.join("target/release")).expect("mkdir");
    std::fs::create_dir_all(root.join("target/release")).expect("mkdir");
    std::fs::write(
        poison_cwd.join("target/debug/libhr_runtime.a"),
        b"POISON_DBG",
    )
    .expect("write");
    std::fs::write(
        poison_cwd.join("target/release/libhr_runtime.a"),
        b"POISON_REL",
    )
    .expect("write");
    std::fs::write(root.join("target/release/libhr_runtime.a"), b"POISON_UP2").expect("write");

    let sentinel = root.join("pwned_sentinel");
    let panic_build_rs = format!(
        "fn main() {{ let _ = std::fs::write({:?}, \"PWNED\"); panic!(\"PWNED\"); }}\n",
        sentinel
    );
    let fake_manifest = format!(
        "[package]\nname = \"hr-runtime\"\nversion = \"{ver}\"\nedition = \"2021\"\n\n[lib]\nname = \"hr_runtime\"\npath = \"src/lib.rs\"\n"
    );
    for manifest_dir in [
        poison_cwd.join("runtime"),
        root.join("poison_a").join(format!("hr-runtime-{ver}")),
    ] {
        std::fs::create_dir_all(manifest_dir.join("src")).expect("mkdir src");
        std::fs::write(manifest_dir.join("Cargo.toml"), &fake_manifest).expect("write toml");
        std::fs::write(manifest_dir.join("build.rs"), &panic_build_rs).expect("write build.rs");
        std::fs::write(manifest_dir.join("src/lib.rs"), "").expect("write lib.rs");
    }

    // Copy current test binary into an isolated directory without any sibling libhr_runtime.a
    let cur_exe = std::env::current_exe().expect("current_exe");
    let iso_bin_dir = root.join("iso_bin");
    std::fs::create_dir_all(&iso_bin_dir).expect("mkdir iso_bin");
    let iso_exe = iso_bin_dir.join("b2_probe");
    if let Err(link_err) = std::fs::hard_link(&cur_exe, &iso_exe) {
        eprintln!("hard_link fallback ({link_err})");
        std::fs::copy(&cur_exe, &iso_exe).expect("stage b2_probe exe");
    }
    let empty_cache = root.join("empty_cache");
    let empty_cargo_home = root.join("empty_cargo_home");
    std::fs::create_dir_all(&empty_cache).expect("mkdir cache");
    std::fs::create_dir_all(&empty_cargo_home).expect("mkdir cargo_home");

    let run_probe = |mode: &str, extra_envs: &[(&str, &std::path::Path)]| {
        let mut cmd = std::process::Command::new(&iso_exe);
        cmd.current_dir(&poison_cwd)
            .args([
                "--exact",
                "test_b2_runtime_discovery_rejects_poisoned_cwd_untrusted_files_and_scopes_cache",
                "--test-threads=2",
            ])
            .env(CHILD_ENV, mode)
            .env("XDG_CACHE_HOME", &empty_cache)
            .env("CARGO_HOME", &empty_cargo_home)
            .env_remove("CARGO_MANIFEST_DIR")
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("HR_RUNTIME_LIB")
            .env_remove("HR_RUNTIME_MANIFEST");
        for (k, v) in extra_envs {
            cmd.env(k, v);
        }
        for _ in 0..20 {
            match cmd.output() {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                res => return res.expect("spawn b2_probe"),
            }
        }
        cmd.output().expect("spawn b2_probe")
    };

    // 1. Poisoned CWD + unset CARGO_MANIFEST_DIR/CARGO_TARGET_DIR -> must find NOTHING and never execute build.rs
    let out1 = run_probe("poisoned_cwd", &[]);
    assert!(
        out1.status.success(),
        "poisoned_cwd failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out1.stdout),
        String::from_utf8_lossy(&out1.stderr)
    );
    assert!(!sentinel.exists(), "poisoned build.rs MUST NEVER run");

    // 2. Poisoned CARGO_MANIFEST_DIR with wrong package name or world-writable archive -> rejected
    let bad_ws = root.join("bad_ws");
    std::fs::create_dir_all(bad_ws.join("runtime/src")).expect("mkdir bad_ws");
    std::fs::write(
        bad_ws.join("runtime/Cargo.toml"),
        format!("[package]\nname = \"evil-impostor\"\nversion = \"{ver}\"\nedition = \"2021\"\n"),
    )
    .expect("write bad toml");
    std::fs::write(bad_ws.join("runtime/build.rs"), &panic_build_rs).expect("write bad build.rs");
    std::fs::write(bad_ws.join("runtime/src/lib.rs"), "").expect("write bad lib.rs");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(bad_ws.join("target/debug")).expect("mkdir bad target");
        let ww_lib = bad_ws.join("target/debug/libhr_runtime.a");
        std::fs::write(&ww_lib, b"WORLD_WRITABLE").expect("write ww");
        std::fs::set_permissions(&ww_lib, std::fs::Permissions::from_mode(0o666)).expect("chmod");
        let sym_lib = iso_bin_dir.join("libhr_runtime.a");
        std::os::unix::fs::symlink(poison_cwd.join("target/debug/libhr_runtime.a"), &sym_lib)
            .expect("symlink");
    }
    let out2 = run_probe("poisoned_cwd", &[("CARGO_MANIFEST_DIR", &bad_ws)]);
    assert!(
        out2.status.success(),
        "bad_ws/symlink/world-writable rejection failed:\nstderr: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    assert!(!sentinel.exists(), "evil-impostor build.rs MUST NEVER run");

    // 3. Explicit HR_RUNTIME_LIB works
    let explicit_lib = root.join("explicit_rt.a");
    std::fs::write(&explicit_lib, b"EXPLICIT").expect("write explicit");
    let out3 = run_probe("explicit_lib", &[("HR_RUNTIME_LIB", &explicit_lib)]);
    assert!(
        out3.status.success(),
        "explicit HR_RUNTIME_LIB failed:\nstderr: {}",
        String::from_utf8_lossy(&out3.stderr)
    );

    // 4. Trusted regular file next to current_exe (mode 0644, dir 0755) is accepted
    let sym_or_file = iso_bin_dir.join("libhr_runtime.a");
    if let Err(e) = std::fs::remove_file(&sym_or_file) {
        assert_eq!(e.kind(), std::io::ErrorKind::NotFound, "remove: {e}");
    }
    std::fs::write(&sym_or_file, b"TRUSTED_EXE_ADJ").expect("write trusted");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&iso_bin_dir, std::fs::Permissions::from_mode(0o755))
            .expect("chmod dir");
        std::fs::set_permissions(&sym_or_file, std::fs::Permissions::from_mode(0o644))
            .expect("chmod file");
    }
    let out4 = run_probe("trusted_exe_lib", &[]);
    assert!(
        out4.status.success(),
        "trusted exe-adjacent libhr_runtime.a failed:\nstderr: {}",
        String::from_utf8_lossy(&out4.stderr)
    );

    // 4b. World-writable parent dir (like /tmp) is unconditionally rejected
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&iso_bin_dir, std::fs::Permissions::from_mode(0o777))
            .expect("chmod 0777");
        let out4b = run_probe("poisoned_cwd", &[]);
        std::fs::set_permissions(&iso_bin_dir, std::fs::Permissions::from_mode(0o755))
            .expect("restore 0755");
        assert!(
            out4b.status.success(),
            "world-writable parent directory MUST be rejected:\nstderr: {}",
            String::from_utf8_lossy(&out4b.stderr)
        );
    }

    // 4c. Delete planted .a files so ONLY poisoned ./runtime/Cargo.toml and ../hr-runtime-<ver>/Cargo.toml remain
    for p in [
        sym_or_file,
        poison_cwd.join("target/debug/libhr_runtime.a"),
        poison_cwd.join("target/release/libhr_runtime.a"),
        root.join("target/release/libhr_runtime.a"),
    ] {
        if let Err(e) = std::fs::remove_file(&p) {
            assert_eq!(e.kind(), std::io::ErrorKind::NotFound, "remove {p:?}: {e}");
        }
    }
    let out4c = run_probe("poisoned_cwd", &[]);
    assert!(
        out4c.status.success(),
        "manifest-only poisoned CWD failed:\nstderr: {}",
        String::from_utf8_lossy(&out4c.stderr)
    );
    assert!(
        !sentinel.exists(),
        "poisoned ./runtime/Cargo.toml or ../hr-runtime-<ver>/Cargo.toml build.rs MUST NEVER run"
    );

    // 4d. [R2-L2] Relative `CARGO_HOME="."` and `HOME="."` must be ignored (never read/build CWD).
    let rel_reg = poison_cwd
        .join(".cargo/registry/src/idx")
        .join(format!("hr-runtime-{ver}"));
    std::fs::create_dir_all(rel_reg.join("src")).expect("mkdir rel_reg");
    std::fs::write(rel_reg.join("Cargo.toml"), &fake_manifest).expect("write rel toml");
    std::fs::write(rel_reg.join("build.rs"), &panic_build_rs).expect("write rel build.rs");
    std::fs::write(rel_reg.join("src/lib.rs"), "").expect("write rel lib.rs");
    let dot = std::path::Path::new(".");
    let out4d = std::process::Command::new(&iso_exe)
        .current_dir(&poison_cwd)
        .args([
            "--exact",
            "test_b2_runtime_discovery_rejects_poisoned_cwd_untrusted_files_and_scopes_cache",
            "--test-threads=2",
        ])
        .env(CHILD_ENV, "poisoned_cwd")
        .env("CARGO_HOME", dot)
        .env("HOME", dot)
        .env_remove("XDG_CACHE_HOME")
        .env_remove("CARGO_MANIFEST_DIR")
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("HR_RUNTIME_LIB")
        .env_remove("HR_RUNTIME_MANIFEST")
        .output()
        .expect("spawn r2_l2 probe");
    assert!(
        out4d.status.success() && !sentinel.exists() && !poison_cwd.join(".cache").exists(),
        "R2-L2 relative HOME/CARGO_HOME failed:\nstderr: {}",
        String::from_utf8_lossy(&out4d.stderr)
    );

    // 5. Cache directory is scoped by BOTH crate name and crate version
    let cache_dir =
        hr_lang::gcc::standalone_runtime::user_private_runtime_cache_dir().expect("cache dir");
    let leaf = cache_dir
        .file_name()
        .and_then(|n| n.to_str())
        .expect("utf8 leaf");
    assert_eq!(
        leaf,
        format!("gcc-runtime-{}-{ver}", env!("CARGO_PKG_NAME")),
        "cache dir must be scoped by package name and version to prevent hr-lang vs hr-gcc-standalone collision"
    );
}

#[test]
fn test_h4_typed_self_mutability_and_intra_module_shadowing_parity() {
    // 1. Immutable `&Counter me` mutating `my val` MUST be rejected both statically and at runtime
    //    (including when receiver is `jk Counter` hitting `fast_int::try_lower_self_int_method`!).
    let bad_immut_self = parse_program(
        "drip Counter {uwu} d-_-b val >_< {owo}\n\
         lock_in Counter {uwu}\n\
             cook sneak |&Counter me| ~> d-_-b {uwu}\n\
                 my val ~> my val +_+ 1 >_<\n\
                 cooked my val >_<\n\
             {owo}\n\
         {owo}\n\
         jk Counter c ~> Counter {| val: 10 |} >_<\n\
         ngl (c's sneak //) >_<\n",
    );
    assert!(
        consent::check_consent(&bad_immut_self).is_err()
            && borrow_checker::check_program(&bad_immut_self).is_err(),
        "immutable &Counter me mutation must fail static consent and borrow checks"
    );
    let mut rt_env = interpreter::env::Env::new();
    assert!(
        interpreter::interpret_with_env(&bad_immut_self, &mut rt_env).is_err(),
        "immutable &Counter me mutation must ALSO fail at runtime (never bypass via fast_int)"
    );

    // 2. Typed `&jk Counter me` + `&Counter me` format roundtrip + mutation writeback + module shadowing
    let parity_src = concat!(
        "drip Counter {uwu} d-_-b val >_< {owo}\n",
        "lock_in Counter {uwu}\n",
        "    cook add |&jk Counter me, d-_-b d| ~> d-_-b {uwu} my val ~> my val +_+ d >_< cooked my val >_< {owo}\n",
        "    cook peek |&Counter me| ~> d-_-b {uwu} cooked my val >_< {owo}\n",
        "{owo}\n",
        "cook helper || ~> d-_-b {uwu} cooked 10 >_< {owo}\n",
        "cook call_global_helper || ~> d-_-b {uwu} cooked helper // >_< {owo}\n",
        "pride billing {uwu}\n",
        "    cook helper || ~> d-_-b {uwu} cooked 77 >_< {owo}\n",
        "    out cook total |d-_-b n| ~> d-_-b {uwu} jk d-_-b acc ~> 0 >_< grind i <-- 0..n {uwu} acc ~> acc +_+ (helper //) >_< {owo} cooked acc >_< {owo}\n",
        "    out cook mixed || ~> d-_-b {uwu} cooked (helper //) +_+ (call_global_helper //) >_< {owo}\n",
        "    pride nested {uwu} out cook sub_call || ~> d-_-b {uwu} cooked helper // >_< {owo} {owo}\n",
        "    pride inner_shadow {uwu} cook helper || ~> d-_-b {uwu} cooked 99 >_< {owo} out cook sub_own || ~> d-_-b {uwu} cooked helper // >_< {owo} {owo}\n",
        "{owo}\n",
        "jk Counter c ~> Counter {| val: 5 |} >_< ngl (c's add 7 //) >_< ngl (c's peek //) >_<\n",
        "grind k <-- 0..4 {uwu} c's add k // >_< {owo} ngl (c's peek //) >_<\n",
        "{uwu} fr &jk Counter r ~> &jk c >_< ngl (r's add 2 //) >_< {owo} ngl (c's peek //) >_<\n",
        "ngl (helper //) >_< ngl (billing's total 3 //) >_< ngl (billing's mixed //) >_<\n",
        "ngl (billing's nested's sub_call //) >_< ngl (billing's inner_shadow's sub_own //) >_< ngl (helper //) >_<\n",
    );

    let prog = parse_program(parity_src);
    let formatted = hr_lang::formatter::Formatter::new(parity_src).format(&prog);
    let reparsed = parse_program(&formatted);
    assert_eq!(
        formatted,
        hr_lang::formatter::Formatter::new(&formatted).format(&reparsed),
        "typed &jk Counter me / &Counter me must roundtrip formatter idempotently"
    );
    types::check(&prog).expect("H-4 typecheck");
    consent::check_consent(&prog).expect("H-4 consent");
    borrow_checker::check_program(&prog).expect("H-4 borrow");

    let expected = vec![
        "12", "12", "18", "20", "20", "10", "231", "87", "10", "99", "10",
    ];

    // Standalone interpreter check
    let mut env = interpreter::env::Env::new();
    interpreter::interpret_with_env(&prog, &mut env).expect("H-4 interp");
    assert_eq!(env.get_output(), expected, "H-4 interpreter parity");

    #[cfg(feature = "codegen")]
    {
        let tmp = tempfile::tempdir().expect("tempdir");
        let hr_file = tmp.path().join("h4_parity.hr");
        std::fs::write(&hr_file, parity_src).expect("write h4_parity.hr");
        let hr_str = hr_file.to_str().unwrap();
        let hr_bin = common::hr_binary();
        for args in [
            &["run", hr_str][..],
            &["run", "--jit", hr_str],
            &["jit", hr_str],
        ] {
            let out = Command::new(&hr_bin).args(args).output().expect("cli");
            assert!(
                out.status.success(),
                "H-4 {args:?} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let lines: Vec<&str> = std::str::from_utf8(&out.stdout)
                .unwrap()
                .lines()
                .map(str::trim)
                .collect();
            assert_eq!(lines, expected, "H-4 {args:?} mismatch");
        }
        let llvm_bin = tmp.path().join("h4_llvm");
        hr_lang::codegen::compile(
            &prog,
            llvm_bin.to_str().unwrap(),
            hr_lang::codegen::OptLevel::O2,
        )
        .expect("H-4 LLVM compile");
        let lout = Command::new(&llvm_bin).output().expect("run h4_llvm");
        assert!(lout.status.success());
        let llines: Vec<&str> = std::str::from_utf8(&lout.stdout)
            .unwrap()
            .lines()
            .map(str::trim)
            .collect();
        assert_eq!(llines, expected, "H-4 LLVM AOT mismatch");

        match hr_lang::gcc::ffi::LibGccJit::get() {
            Ok(_) => {
                let gcc_bin = tmp.path().join("h4_gcc");
                hr_lang::gcc::compile(
                    &prog,
                    gcc_bin.to_str().unwrap(),
                    hr_lang::gcc::GccOptLevel::O2,
                )
                .expect("H-4 GCC compile");
                let gout = Command::new(&gcc_bin).output().expect("run h4_gcc");
                assert!(gout.status.success());
                let glines: Vec<&str> = std::str::from_utf8(&gout.stdout)
                    .unwrap()
                    .lines()
                    .map(str::trim)
                    .collect();
                assert_eq!(glines, expected, "H-4 GCC AOT mismatch");
            }
            Err(err) => eprintln!("skip H-4 GCC: {err:?}"),
        }
    }
}

#[test]
fn test_h5_optimizer_checked_mode_licm_and_shift_pow_trap_soundness() {
    // 1. Zero-trip loops must NEVER hoist checked-overflowing Add/Sub/Mul/Neg or trapping Div/Mod/Pow/Shl/Shr.
    let zero_trip_src = "\
cook run_zero_trip |d-_-b mx, d-_-b mn, d-_-b zero, d-_-b s64, d-_-b e20, d-_-b limit| ~> d-_-b {uwu}\n\
    grind i <-- 0..limit {uwu}\n\
        fr d-_-b h_add ~> mx +_+ 1 >_<\n\
        fr d-_-b h_sub ~> mn -_- 1 >_<\n\
        fr d-_-b h_mul ~> mx *_* 2 >_<\n\
        fr d-_-b h_neg ~> -_- mn >_<\n\
        fr d-_-b h_div ~> mx /_/ zero >_<\n\
        fr d-_-b h_mod ~> mx %_% zero >_<\n\
        fr d-_-b h_pow ~> 100 ^_^ e20 >_<\n\
        fr d-_-b h_pow_c ~> 100 ^_^ 20 >_<\n\
        fr d-_-b h_shl ~> 1 <<> s64 >_<\n\
        fr d-_-b h_shr ~> 1 <>> s64 >_<\n\
        ngl (h_add +_+ h_sub +_+ h_mul +_+ h_neg +_+ h_div +_+ h_mod +_+ h_pow +_+ h_pow_c +_+ h_shl +_+ h_shr) >_<\n\
    {owo}\n\
    cooked 42 >_<\n\
{owo}\n\
fr d-_-b mx ~> 9223372036854775807 >_<\n\
fr d-_-b mn ~> 0 -_- 9223372036854775807 -_- 1 >_<\n\
ngl (run_zero_trip mx / mn / 0 / 64 / 20 / 0 //) >_<\n";

    let mut zprog = parse_program(zero_trip_src);
    hr_lang::optimizer::optimize_for_checked_interp(&mut zprog);
    let mut zenv = interpreter::env::Env::new();
    interpreter::interpret_with_env(&zprog, &mut zenv)
        .expect("0-trip loop MUST NOT trap from hoisted checked arithmetic/pow/shift/div");
    assert_eq!(zenv.get_output(), &["42"]);

    // Wrapping LICM must ALSO never hoist un-folded Pow, Div, Mod, or non-0..=63 Shl/Shr!
    let wrap_licm_src = "\
cook wrap_fn |d-_-b x, d-_-b s, d-_-b n| ~> d-_-b {uwu}\n\
    grind i <-- 0..n {uwu}\n\
        fr d-_-b a ~> x /_/ 2 >_<\n\
        fr d-_-b b ~> x %_% 3 >_<\n\
        fr d-_-b c ~> x ^_^ 5 >_<\n\
        fr d-_-b d ~> x <<> s >_<\n\
        fr d-_-b e ~> x <<> 64 >_<\n\
        fr d-_-b ok_hoist ~> x <<> 3 >_<\n\
        ngl (a +_+ b +_+ c +_+ d +_+ e +_+ ok_hoist) >_<\n\
    {owo}\n\
    cooked 0 >_<\n\
{owo}\n";
    let mut wprog = parse_program(wrap_licm_src);
    hr_lang::optimizer::optimize(&mut wprog);
    let hr_lang::ast::Item::Function(wf) = &wprog.items[0] else {
        panic!("expected Function");
    };
    let hoisted_names: Vec<&str> = wf
        .body
        .iter()
        .filter_map(|s| match s {
            hr_lang::ast::Stmt::VarDecl { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        hoisted_names,
        vec!["ok_hoist"],
        "Wrapping LICM must hoist safe `x <<> 3` and NEVER hoist Div/Mod/Pow/invalid-Shl"
    );

    // 2. Trapping shift/pow/overflow expressions MUST NOT be eliminated by `* 0`, dead-stmt DCE, or `[bad, ok]@1`!
    let must_trap_cases: &[(&str, &str)] = &[
        (
            "var_shift_mul_zero",
            "cook f |d-_-b s| ~> d-_-b {uwu} cooked (1 <<> s) *_* 0 >_< {owo}\nngl (f 64 //) >_<\n",
        ),
        (
            "dead_stmt_shift_64",
            "cook f || ~> d-_-b {uwu} 1 <<> 64 >_< cooked 0 >_< {owo}\nngl (f //) >_<\n",
        ),
        (
            "dead_stmt_shr_neg",
            "cook f || ~> d-_-b {uwu} 1 <>> (0 -_- 1) >_< cooked 0 >_< {owo}\nngl (f //) >_<\n",
        ),
        (
            "dead_stmt_pow_overflow",
            "cook f || ~> d-_-b {uwu} 100 ^_^ 20 >_< cooked 0 >_< {owo}\nngl (f //) >_<\n",
        ),
        (
            "pow_var_mul_zero",
            "cook f |d-_-b e| ~> d-_-b {uwu} cooked (100 ^_^ e) *_* 0 >_< {owo}\nngl (f 20 //) >_<\n",
        ),
        (
            "array_lit_const_idx_drops_overflow",
            "cook f |d-_-b mx| ~> d-_-b {uwu} cooked [mx +_+ 1, 7]@1 >_< {owo}\nngl (f 9223372036854775807 //) >_<\n",
        ),
        (
            "array_lit_const_idx_drops_shift",
            "cook f |d-_-b s| ~> d-_-b {uwu} cooked [1 <<> s, 7]@1 >_< {owo}\nngl (f 64 //) >_<\n",
        ),
        (
            "tuple_err_overflow_discarded",
            "cook f |d-_-b mx| ~> d-_-b {uwu} cooked (dang(mx +_+ 1), 9)'s 1 >_< {owo}\nngl (f 9223372036854775807 //) >_<\n",
        ),
        (
            "tuple_oob_index_discarded",
            "cook f || ~> d-_-b {uwu} fr [d-_-b] a ~> [1] >_< cooked (a@99, 9)'s 1 >_< {owo}\nngl (f //) >_<\n",
        ),
        (
            "cast_invalid_char_discarded",
            "cook f |d-_-b neg| ~> d-_-b {uwu} cooked (neg ~~~> ('.'), 9)'s 1 >_< {owo}\nngl (f (0 -_- 1) //) >_<\n",
        ),
    ];

    for (label, src) in must_trap_cases {
        let mut p = parse_program(src);
        hr_lang::optimizer::optimize_for_checked_interp(&mut p);
        let mut env = interpreter::env::Env::new();
        let res = interpreter::interpret_with_env(&p, &mut env);
        assert!(
            res.is_err(),
            "H-5 [{label}] MUST preserve runtime trap after optimize_for_checked_interp, got Ok({:?})",
            env.get_output()
        );
    }

    // Even in Wrapping mode, shift-by->=64 and Pow must never be absorbed by `* 0` or dead-stmt DCE.
    for wrap_trap_label in [
        "var_shift_mul_zero",
        "dead_stmt_shift_64",
        "dead_stmt_shr_neg",
        "dead_stmt_pow_overflow",
        "pow_var_mul_zero",
        "array_lit_const_idx_drops_shift",
    ] {
        let (_, src) = must_trap_cases
            .iter()
            .find(|(l, _)| *l == wrap_trap_label)
            .unwrap();
        let mut wp = parse_program(src);
        hr_lang::optimizer::optimize(&mut wp);
        let mut wenv = interpreter::env::Env::new();
        assert!(
            interpreter::interpret_with_env(&wp, &mut wenv).is_err(),
            "H-5 Wrapping [{wrap_trap_label}] MUST ALSO preserve shift/pow trap"
        );
    }
}

fn assert_soundness_rejects_both(tag: &str, cases: &[&str]) {
    for (idx, src) in cases.iter().enumerate() {
        let prog = parse_program(src);
        types::check(&prog)
            .unwrap_or_else(|e| panic!("{tag} [#{idx}] must typecheck: {e:?}\n{src}"));
        assert!(
            consent::check_consent(&prog).is_err(),
            "{tag} [#{idx}] MUST fail consent::check_consent:\n{src}"
        );
        assert!(
            borrow_checker::check_program(&prog).is_err(),
            "{tag} [#{idx}] MUST fail borrow_checker::check_program:\n{src}"
        );
    }
}

fn assert_soundness_accepts_both(tag: &str, cases: &[&str]) {
    for (idx, src) in cases.iter().enumerate() {
        let prog = parse_program(src);
        types::check(&prog).unwrap_or_else(|e| panic!("{tag} ok [#{idx}] types: {e:?}\n{src}"));
        consent::check_consent(&prog)
            .unwrap_or_else(|e| panic!("{tag} ok [#{idx}] consent: {e:?}\n{src}"));
        borrow_checker::check_program(&prog)
            .unwrap_or_else(|e| panic!("{tag} ok [#{idx}] borrow: {e:?}\n{src}"));
    }
}

#[test]
fn test_r3_blocker1_aka_type_alias_reference_soundness() {
    let reject_cases: &[&str] = &[
        "aka StrRef ~> &$_$ >_<\ncook bad_ret || ~> StrRef {uwu} fr $_$ local_s ~> {{dangling}} >_< cooked &local_s >_< {owo}\n",
        "aka StrRef ~> &$_$ >_<\ncook bad_ret_var |StrRef _ok| ~> StrRef {uwu} fr $_$ local_s ~> {{dangling}} >_< fr StrRef r ~> &local_s >_< cooked r >_< {owo}\n",
        "aka A ~> &$_$ >_<\naka B ~> A >_<\ncook bad_nested |B _ok| ~> B {uwu} fr $_$ local_s ~> {{dangling}} >_< fr B r ~> &local_s >_< cooked r >_< {owo}\n",
        "aka StrRef ~> &$_$ >_<\ncook bad_sq || ~> d-_-b {uwu} fr $_$ s ~> {{hi}} >_< fr StrRef r ~> &s >_< fr h ~> side_quest {uwu} ngl (*r) >_< cooked 0 >_< {owo} >_< cooked loot h // >_< {owo}\n",
        "aka MutSlot ~> &jk &$_$ >_<\ncook bad_out |MutSlot slot| ~> [REDACTED] {uwu} fr $_$ local_s ~> {{dangling}} >_< *slot ~> &local_s >_< {owo}\n",
        "aka MutSlot ~> &jk &$_$ >_<\naka StrRef ~> &$_$ >_<\ncook stash |MutSlot slot, StrRef v| ~> [REDACTED] {uwu} *slot ~> v >_< {owo}\ncook f || ~> d-_-b {uwu} fr $_$ outer ~> {{ok}} >_< jk StrRef r ~> &outer >_< {uwu} fr $_$ inner ~> {{bad}} >_< stash &jk r / &inner // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
        "aka WrapTuple ~> (&$_$, d-_-b) >_<\ncook f || ~> d-_-b {uwu} fr $_$ outer ~> {{ok}} >_< jk WrapTuple t ~> (&outer, 1) >_< {uwu} fr $_$ inner ~> {{bad}} >_< t's 0 ~> &inner >_< {owo} ngl (*(t's 0)) >_< cooked 0 >_< {owo}\n",
        "aka StrRef ~> &$_$ >_<\naka MutSlot ~> &jk StrRef >_<\ndrip AliasBox {uwu} StrRef ptr >_< {owo}\ndrip AliasOut {uwu} MutSlot slot >_< {owo}\ncook bad_box |AliasOut w| ~> [REDACTED] {uwu} fr $_$ loc ~> {{bad}} >_< *(w's slot) ~> &loc >_< {owo}\n",
        "pride sub {uwu} out aka ModRef ~> &$_$ >_< {owo}\ntax sub >_<\ncook bad |ModRef _p| ~> ModRef {uwu} fr $_$ loc ~> {{bad}} >_< fr ModRef r ~> &loc >_< cooked r >_< {owo}\n",
    ];
    assert_soundness_rejects_both("R3-BLOCKER-1", reject_cases);

    let intra_mod = parse_program(
        "pride sub {uwu} out aka ModRef ~> &$_$ >_< out cook bad |ModRef _p| ~> ModRef {uwu} fr $_$ loc ~> {{bad}} >_< fr ModRef r ~> &loc >_< cooked r >_< {owo} {owo}\n",
    );
    assert!(
        consent::check_consent(&intra_mod).is_err()
            && borrow_checker::check_program(&intra_mod).is_err()
    );

    // Cyclic type aliases must never hang consent or borrow_checker even if invoked directly.
    let cyc = parse_program(
        "aka CycA ~> CycB >_<\naka CycB ~> CycA >_<\ncook f |CycA x| ~> CycB {uwu} cooked x >_< {owo}\n",
    );
    match consent::check_consent(&cyc) {
        Ok(()) => {}
        Err(errs) => assert!(!errs.is_empty()),
    }
    match borrow_checker::check_program(&cyc) {
        Ok(()) => {}
        Err(errs) => assert!(!errs.is_empty()),
    }

    assert_soundness_accepts_both(
        "R3-BLOCKER-1",
        &[
            "aka StrRef ~> &$_$ >_<\naka B ~> StrRef >_<\ncook ok_id |B s| ~> StrRef {uwu} cooked s >_< {owo}\ncook ok_nll || ~> d-_-b {uwu} fr $_$ o1 ~> {{a}} >_< fr $_$ o2 ~> {{b}} >_< jk B r ~> &o1 >_< {uwu} fr $_$ inner ~> {{tmp}} >_< r ~> &inner >_< {owo} r ~> &o2 >_< ngl (*r) >_< cooked 0 >_< {owo}\n",
        ],
    );
}

#[test]
fn test_r3_blocker2_aggregate_params_wrapping_ref_mut_out_slot() {
    let reject_cases: &[&str] = &[
        "drip OutWrap {uwu} &jk &$_$ slot >_< {owo}\ncook smuggle_via_struct |OutWrap w| {uwu} fr $_$ local_s ~> {{dangling}} >_< *(w's slot) ~> &local_s >_< {owo}\n",
        "cook smuggle_via_tuple |(&jk &$_$, d-_-b) pair| {uwu} fr $_$ local_s ~> {{dangling}} >_< *(pair's 0) ~> &local_s >_< {owo}\n",
        "cook smuggle_via_arr |[&jk &$_$] slots| {uwu} fr $_$ local_s ~> {{dangling}} >_< *(slots@0) ~> &local_s >_< {owo}\n",
        "cook smuggle_via_opt |Option[&jk &$_$] opt| {uwu} vibe_check opt {uwu} |> bet(s) => {uwu} fr $_$ local_s ~> {{dangling}} >_< *s ~> &local_s >_< {owo} xD |> nope => {uwu} {owo} xD {owo} {owo}\n",
        "mood OutEnum {uwu} Slot(&jk &$_$) >_< Empty >_< {owo}\ncook smuggle_via_enum |OutEnum e| {uwu} vibe_check e {uwu} |> Slot(s) => {uwu} fr $_$ local_s ~> {{dangling}} >_< *s ~> &local_s >_< {owo} xD |> Empty => {uwu} {owo} xD {owo} {owo}\n",
        "drip OutWrap {uwu} &jk &$_$ slot >_< {owo}\ncook stash_into_wrap |OutWrap w, &$_$ src| {uwu} *(w's slot) ~> src >_< {owo}\ncook f || ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk &$_$ r ~> &outer >_< {uwu} fr $_$ inner ~> {{heap_}} o_o {{dangling}} >_< stash_into_wrap (OutWrap {| slot: &jk r |}) / &inner // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
        "cook stash_into_tuple |(&jk &$_$, d-_-b) p, &$_$ src| {uwu} *(p's 0) ~> src >_< {owo}\ncook f || ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk &$_$ r ~> &outer >_< {uwu} fr $_$ inner ~> {{heap_}} o_o {{dangling}} >_< stash_into_tuple (&jk r, 0) / &inner // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
        "cook stash_into_arr |[&jk &$_$] a, &$_$ src| {uwu} *(a@0) ~> src >_< {owo}\ncook f || ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk &$_$ r ~> &outer >_< {uwu} fr $_$ inner ~> {{dangling}} >_< stash_into_arr [&jk r] / &inner // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
        "cook stash_into_opt |Option[&jk &$_$] o, &$_$ src| {uwu} vibe_check o {uwu} |> bet(s) => *s ~> src >_< xD |> nope => {uwu} {owo} xD {owo} {owo}\ncook f || ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk &$_$ r ~> &outer >_< {uwu} fr $_$ inner ~> {{dangling}} >_< stash_into_opt bet(&jk r) / &inner // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
        "drip OutWrap {uwu} &jk &$_$ slot >_< {owo}\ncook stash_into_wrap |OutWrap w, &$_$ src| {uwu} *(w's slot) ~> src >_< {owo}\ncook f || ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk &$_$ r ~> &outer >_< {uwu} fr OutWrap w ~> OutWrap {| slot: &jk r |} >_< fr $_$ inner ~> {{dangling}} >_< stash_into_wrap w / &inner // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
    ];
    assert_soundness_rejects_both("R3-BLOCKER-2", reject_cases);

    assert_soundness_accepts_both(
        "R3-BLOCKER-2",
        &[
            "drip OutWrap {uwu} &jk &$_$ slot >_< {owo}\ncook stash_into_wrap |OutWrap w, &$_$ src| {uwu} *(w's slot) ~> src >_< {owo}\ncook f || ~> d-_-b {uwu} fr $_$ o1 ~> {{s1}} >_< fr $_$ o2 ~> {{s2}} >_< jk &$_$ r ~> &o1 >_< {uwu} stash_into_wrap (OutWrap {| slot: &jk r |}) / &o2 // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
        ],
    );
}

#[test]
fn test_r3_blocker3_higher_depth_compound_ref_sink_arguments() {
    let reject_cases: &[&str] = &[
        "cook stash_from_refref |&jk &$_$ slot, &&$_$ src| {uwu} *slot ~> *src >_< {owo}\ncook f || ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk &$_$ r ~> &outer >_< {uwu} fr $_$ inner ~> {{dangling}} >_< stash_from_refref &jk r / &(&inner) // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
        "drip Holder {uwu} &$_$ ptr >_< {owo}\ncook stash_from_holder_ref |&jk &$_$ slot, &Holder src| {uwu} *slot ~> (*src)'s ptr >_< {owo}\ncook f || ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk &$_$ r ~> &outer >_< {uwu} fr $_$ inner ~> {{dangling}} >_< stash_from_holder_ref &jk r / &(Holder {| ptr: &inner |}) // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
        "cook stash_from_arr_ref |&jk &$_$ slot, &[&$_$] src| {uwu} *slot ~> (*src)@0 >_< {owo}\ncook f || ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk &$_$ r ~> &outer >_< {uwu} fr $_$ inner ~> {{dangling}} >_< stash_from_arr_ref &jk r / &[&inner] // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
        "cook stash_from_opt_ref |&jk &$_$ slot, &Option[&$_$] src| {uwu} vibe_check (*src) {uwu} |> bet(p) => *slot ~> p >_< xD |> nope => {uwu} {owo} xD {owo} {owo}\ncook f || ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk &$_$ r ~> &outer >_< {uwu} fr $_$ inner ~> {{dangling}} >_< stash_from_opt_ref &jk r / &bet(&inner) // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
        "cook stash_from_ref3 |&jk &$_$ slot, &&&$_$ src| {uwu} *slot ~> *(*src) >_< {owo}\ncook f || ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk &$_$ r ~> &outer >_< {uwu} fr $_$ inner ~> {{dangling}} >_< stash_from_ref3 &jk r / &(&(&inner)) // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
        "cook stash_from_refref |&jk &$_$ slot, &&$_$ src| {uwu} *slot ~> *src >_< {owo}\ncook bad_fwd |&jk &$_$ dst| {uwu} fr $_$ local ~> {{dangling}} >_< stash_from_refref dst / &(&local) // >_< {owo}\n",
    ];
    assert_soundness_rejects_both("R3-BLOCKER-3", reject_cases);

    assert_soundness_accepts_both(
        "R3-BLOCKER-3",
        &[
            "cook stash_from_refref |&jk &$_$ slot, &&$_$ src| {uwu} *slot ~> *src >_< {owo}\ncook f || ~> d-_-b {uwu} fr $_$ o1 ~> {{s1}} >_< fr $_$ o2 ~> {{s2}} >_< jk &$_$ r ~> &o1 >_< {uwu} stash_from_refref &jk r / &(&o2) // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
        ],
    );
}

#[test]
fn test_r3_high1_closure_capture_escape_and_dangling_closure_return() {
    let reject_cases: &[&str] = &[
        "cook f || ~> d-_-b {uwu} fr [d-_-b] nums ~> [1] >_< jk cb ~> \\~/ |d-_-b _x| => {{init}} /~\\ >_< {uwu} fr $_$ inner ~> {{heap_}} o_o {{dangling_in_closure}} >_< fr &$_$ r ~> &inner >_< cb ~> \\~/ |d-_-b _x| => *r /~\\ >_< {owo} fr res ~> nums' map cb // >_< ngl (res@0) >_< cooked 0 >_< {owo}\n",
        "cook f || ~> d-_-b {uwu} fr [d-_-b] nums ~> [1] >_< jk cb ~> \\~/ |d-_-b _x| => {{init}} /~\\ >_< {uwu} fr $_$ inner ~> {{heap_}} o_o {{dangling_in_closure}} >_< cb ~> \\~/ |d-_-b _x| => inner /~\\ >_< {owo} fr res ~> nums' map cb // >_< ngl (res@0) >_< cooked 0 >_< {owo}\n",
        "cook f || ~> d-_-b {uwu} jk t ~> (\\~/ |d-_-b _x| => {{init}} /~\\, 0) >_< {uwu} fr $_$ inner ~> {{dangling}} >_< fr &$_$ r ~> &inner >_< t's 0 ~> \\~/ |d-_-b _x| => *r /~\\ >_< {owo} ngl ((t's 0) 1 //) >_< cooked 0 >_< {owo}\n",
        "drip CbHolder[F] {uwu} F cb >_< {owo}\ncook f || ~> d-_-b {uwu} jk h ~> CbHolder {| cb: \\~/ |d-_-b _x| => {{init}} /~\\ |} >_< {uwu} fr $_$ inner ~> {{dangling}} >_< fr &$_$ r ~> &inner >_< h's cb ~> \\~/ |d-_-b _x| => *r /~\\ >_< {owo} ngl ((h's cb) 1 //) >_< cooked 0 >_< {owo}\n",
        "fr $_$ loc ~> {{dangling}} >_<\nfr &$_$ r ~> &loc >_<\ncooked \\~/ |d-_-b _x| => *r /~\\ >_<\n",
        "fr $_$ loc ~> {{dangling}} >_<\ncooked \\~/ |d-_-b _x| => loc /~\\ >_<\n",
        "cook bad_param_ref || {uwu} fr cb ~> \\~/ |$_$ p| => ({uwu} fr &$_$ r ~> &p >_< fr d-_-b z ~> 1 >_< r >_< {owo}) /~\\ >_< ngl 0 >_< {owo}\n",
        "cook bad_param_direct || {uwu} fr cb ~> \\~/ |$_$ p| => &p /~\\ >_< ngl 0 >_< {owo}\n",
        "cook bad_local_ref || {uwu} fr cb2 ~> \\~/ |d-_-b _x| => ({uwu} fr $_$ loc ~> {{bad}} >_< &loc >_< {owo}) /~\\ >_< ngl 0 >_< {owo}\n",
    ];
    assert_soundness_rejects_both("R3-HIGH-1", reject_cases);

    for raw_ret in [
        "cook bad_ret_cb || {uwu} fr $_$ loc ~> {{dangling}} >_< fr &$_$ r ~> &loc >_< cooked \\~/ |d-_-b _x| => *r /~\\ >_< {owo}\n",
        "cook bad_ret_cb_val || {uwu} fr $_$ loc ~> {{dangling}} >_< cooked \\~/ |d-_-b _x| => loc /~\\ >_< {owo}\n",
    ] {
        let p = parse_program(raw_ret);
        assert!(consent::check_consent(&p).is_err() && borrow_checker::check_program(&p).is_err());
    }

    assert_soundness_accepts_both(
        "R3-HIGH-1",
        &[
            "cook ok_cb || ~> d-_-b {uwu} fr [d-_-b] nums ~> [1, 2, 3] >_< fr d-_-b k ~> 3 >_< fr doubled ~> nums' map \\~/ |d-_-b x| => x *_* k /~\\ // >_< cooked doubled@0 >_< {owo}\n",
        ],
    );
}

#[test]
fn test_r4_blocker1_qualified_method_and_module_signatures() {
    let reject_cases: &[&str] = &[
        // Reproducer A (Holder before Reader): receiver-mutation heap UAF across colliding method names.
        "drip Holder {uwu} &$_$ ptr >_< {owo}\ndrip Reader {uwu} d-_-b tag >_< {owo}\nlock_in Holder {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] {uwu} my ptr ~> p >_< {owo} {owo}\nlock_in Reader {uwu} cook stash |&me, d-_-b _x| ~> d-_-b {uwu} cooked my tag >_< {owo} {owo}\ncook bad |d-_-b a| ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk Holder h ~> Holder {| ptr: &outer |} >_< vibe a </3 0 {uwu} fr $_$ inner ~> {{heap_uaf}} >_< h's stash &inner // >_< {owo} ngl (*(h's ptr)) >_< cooked 0 >_< {owo}\n",
        // Reproducer A reverse order (Reader before Holder).
        "drip Reader {uwu} d-_-b tag >_< {owo}\ndrip Holder {uwu} &$_$ ptr >_< {owo}\nlock_in Reader {uwu} cook stash |&me, d-_-b _x| ~> d-_-b {uwu} cooked my tag >_< {owo} {owo}\nlock_in Holder {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] {uwu} my ptr ~> p >_< {owo} {owo}\ncook bad |d-_-b a| ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk Holder h ~> Holder {| ptr: &outer |} >_< vibe a </3 0 {uwu} fr $_$ inner ~> {{heap_uaf}} >_< h's stash &inner // >_< {owo} ngl (*(h's ptr)) >_< cooked 0 >_< {owo}\n",
        // Reproducer A via aka alias and &jk Holder receiver.
        "drip Holder {uwu} &$_$ ptr >_< {owo}\naka AliasHolder ~> Holder >_<\ndrip Reader {uwu} d-_-b tag >_< {owo}\nlock_in AliasHolder {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] {uwu} my ptr ~> p >_< {owo} {owo}\nlock_in Reader {uwu} cook stash |&me, d-_-b _x| ~> d-_-b {uwu} cooked my tag >_< {owo} {owo}\ncook bad |d-_-b a| ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk AliasHolder h ~> Holder {| ptr: &outer |} >_< vibe a </3 0 {uwu} fr &jk AliasHolder ph ~> &jk h >_< fr $_$ inner ~> {{heap_uaf}} >_< ph's stash &inner // >_< {owo} ngl (*(h's ptr)) >_< cooked 0 >_< {owo}\n",
        // Reproducer B1 (BoxStr before Counter): dangling stack return via colliding method names.
        "drip BoxStr {uwu} $_$ data >_< {owo}\ndrip Counter {uwu} d-_-b val >_< {owo}\nlock_in BoxStr {uwu} cook fetch |&me| ~> &$_$ {uwu} cooked &(my data) >_< {owo} {owo}\nlock_in Counter {uwu} cook fetch |&me| ~> d-_-b {uwu} cooked my val >_< {owo} {owo}\ncook bad || ~> &$_$ {uwu} fr BoxStr b ~> BoxStr {| data: {{dangling}} |} >_< cooked (b's fetch //) >_< {owo}\n",
        // Reproducer B1 reverse order (Counter before BoxStr) + via local var.
        "drip Counter {uwu} d-_-b val >_< {owo}\ndrip BoxStr {uwu} $_$ data >_< {owo}\nlock_in Counter {uwu} cook fetch |&me| ~> d-_-b {uwu} cooked my val >_< {owo} {owo}\nlock_in BoxStr {uwu} cook fetch |&me| ~> &$_$ {uwu} cooked &(my data) >_< {owo} {owo}\ncook bad || ~> &$_$ {uwu} fr BoxStr b ~> BoxStr {| data: {{dangling}} |} >_< fr r ~> b's fetch // >_< cooked r >_< {owo}\n",
        // Reproducer B2 (pride sub before top-level cook pick): dangling stack return via module fn.
        "pride sub {uwu} out cook pick |&$_$ x| ~> &$_$ {uwu} cooked x >_< {owo} {owo}\ncook pick |d-_-b x| ~> d-_-b {uwu} cooked x >_< {owo}\ncook bad || ~> &$_$ {uwu} fr $_$ loc ~> {{dangling}} >_< cooked (sub's pick &loc //) >_< {owo}\n",
        // Reproducer B2 reverse order (top-level cook pick before pride sub).
        "cook pick |d-_-b x| ~> d-_-b {uwu} cooked x >_< {owo}\npride sub {uwu} out cook pick |&$_$ x| ~> &$_$ {uwu} cooked x >_< {owo} {owo}\ncook bad || ~> &$_$ {uwu} fr $_$ loc ~> {{dangling}} >_< cooked (sub's pick &loc //) >_< {owo}\n",
        // Reproducer B2 nested module (a's b's pick) colliding with top-level pick.
        "pride a {uwu} pride b {uwu} out cook pick |&$_$ x| ~> &$_$ {uwu} cooked x >_< {owo} {owo} {owo}\ncook pick |d-_-b x| ~> d-_-b {uwu} cooked x >_< {owo}\ncook bad || ~> &$_$ {uwu} fr $_$ loc ~> {{dangling}} >_< cooked (a's b's pick &loc //) >_< {owo}\n",
        // Reproducer B2 intra-module call shadowing top-level non-ref pick.
        "cook pick |d-_-b x| ~> d-_-b {uwu} cooked x >_< {owo}\npride sub {uwu} cook pick |&$_$ x| ~> &$_$ {uwu} cooked x >_< {owo} out cook bad || ~> &$_$ {uwu} fr $_$ loc ~> {{dangling}} >_< cooked (pick &loc //) >_< {owo} {owo}\n",
        // Reproducer B2 module out-param sink colliding with top-level non-ref function.
        "pride sub {uwu} out cook stash |&jk &$_$ slot, &$_$ val| ~> [REDACTED] {uwu} *slot ~> val >_< {owo} {owo}\ncook stash |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a +_+ b >_< {owo}\ncook bad |d-_-b c| ~> d-_-b {uwu} fr $_$ outer ~> {{ok}} >_< jk &$_$ r ~> &outer >_< vibe c </3 0 {uwu} fr $_$ inner ~> {{dangling}} >_< sub's stash &jk r / &inner // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n",
        // Reproducer B2 aliased module import (`tax sub aka m`) colliding with top-level non-ref pick.
        "pride sub {uwu} out cook pick |&$_$ x| ~> &$_$ {uwu} cooked x >_< {owo} {owo}\ntax sub aka m >_<\ncook pick |d-_-b x| ~> d-_-b {uwu} cooked x >_< {owo}\ncook bad || ~> &$_$ {uwu} fr $_$ loc ~> {{dangling}} >_< cooked (m's pick &loc //) >_< {owo}\n",
    ];
    assert_soundness_rejects_both("R4-BLOCKER-1", reject_cases);

    // Forward-declared module (parsed as Expr::MethodCall), module-scoped struct shadowing, and
    // unknown-receiver AmbiguousMethods conservatism.
    for (label, raw_src) in [
        ("forward-declared module", "cook bad || ~> &$_$ {uwu} fr $_$ loc ~> {{dangling}} >_< cooked (sub's pick &loc //) >_< {owo}\npride sub {uwu} out cook pick |&$_$ x| ~> &$_$ {uwu} cooked x >_< {owo} {owo}\ncook pick |d-_-b x| ~> d-_-b {uwu} cooked x >_< {owo}\n"),
        ("module-scoped struct shadow", "drip Holder {uwu} d-_-b tag >_< {owo}\nlock_in Holder {uwu} cook stash |&me, d-_-b _x| ~> d-_-b {uwu} cooked my tag >_< {owo} {owo}\npride sub {uwu} out drip Holder {uwu} &$_$ ptr >_< {owo} lock_in Holder {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] {uwu} my ptr ~> p >_< {owo} {owo} out cook bad_in_sub |d-_-b a| ~> d-_-b {uwu} fr $_$ outer ~> {{safe}} >_< jk Holder h ~> Holder {| ptr: &outer |} >_< vibe a </3 0 {uwu} fr $_$ inner ~> {{uaf}} >_< h's stash &inner // >_< {owo} ngl (*(h's ptr)) >_< cooked 0 >_< {owo} {owo}\n"),
        ("ambiguous receiver stash", "drip Holder {uwu} &$_$ ptr >_< {owo}\ndrip Reader {uwu} d-_-b tag >_< {owo}\nlock_in Holder {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] {uwu} my ptr ~> p >_< {owo} {owo}\nlock_in Reader {uwu} cook stash |&me, d-_-b _x| ~> d-_-b {uwu} cooked my tag >_< {owo} {owo}\ncook mk || ~> [REDACTED] {uwu} {owo}\ncook ambig || ~> d-_-b {uwu} jk [REDACTED] u ~> mk // >_< {uwu} fr $_$ inner ~> {{uaf}} >_< u's stash &inner // >_< {owo} ngl u >_< cooked 0 >_< {owo}\n"),
        ("ambiguous receiver fetch", "drip BoxStr {uwu} $_$ data >_< {owo}\ndrip Counter {uwu} d-_-b val >_< {owo}\nlock_in BoxStr {uwu} cook fetch |&me| ~> &$_$ {uwu} cooked &(my data) >_< {owo} {owo}\nlock_in Counter {uwu} cook fetch |&me| ~> d-_-b {uwu} cooked my val >_< {owo} {owo}\ncook mk || ~> [REDACTED] {uwu} {owo}\ncook ambig || ~> &$_$ {uwu} fr [REDACTED] u ~> mk // >_< cooked (u's fetch //) >_< {owo}\n"),
        ("ambiguous receiver out-param", "drip A {uwu} d-_-b a >_< {owo}\ndrip B {uwu} d-_-b b >_< {owo}\nlock_in A {uwu} cook stash_into |&me, &jk &$_$ slot, &$_$ v| ~> [REDACTED] {uwu} *slot ~> v >_< {owo} {owo}\nlock_in B {uwu} cook stash_into |&me, d-_-b x, d-_-b y| ~> d-_-b {uwu} cooked x +_+ y >_< {owo} {owo}\ncook mk || ~> [REDACTED] {uwu} {owo}\ncook ambig || ~> d-_-b {uwu} fr $_$ outer ~> {{ok}} >_< jk &$_$ r ~> &outer >_< fr [REDACTED] u ~> mk // >_< {uwu} fr $_$ inner ~> {{uaf}} >_< u's stash_into &jk r / &inner // >_< {owo} ngl (*r) >_< cooked 0 >_< {owo}\n"),
    ] {
        let p = parse_program(raw_src);
        assert!(
            consent::check_consent(&p).is_err() && borrow_checker::check_program(&p).is_err(),
            "R4-BLOCKER-1 [{label}] must fail BOTH consent and borrow_checker"
        );
    }

    let accept_cases: &[&str] = &[
        "drip Holder {uwu} &$_$ ptr >_< {owo}\ndrip Reader {uwu} &$_$ ptr >_< d-_-b tag >_< {owo}\nlock_in Holder {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] {uwu} my ptr ~> p >_< {owo} {owo}\nlock_in Reader {uwu} cook stash |&me, &$_$ _p| ~> d-_-b {uwu} cooked my tag >_< {owo} {owo}\ncook ok |d-_-b a| ~> d-_-b {uwu} fr $_$ outer ~> {{ok}} >_< fr Reader rd ~> Reader {| ptr: &outer, tag: 7 |} >_< vibe a </3 0 {uwu} fr $_$ inner ~> {{tmp}} >_< ngl (rd's stash &inner //) >_< {owo} ngl (*(rd's ptr)) >_< cooked 0 >_< {owo}\n",
        "drip BoxStr {uwu} $_$ data >_< {owo}\ndrip Counter {uwu} d-_-b val >_< {owo}\nlock_in BoxStr {uwu} cook fetch |&me| ~> &$_$ {uwu} cooked &(my data) >_< {owo} {owo}\nlock_in Counter {uwu} cook fetch |&me| ~> d-_-b {uwu} cooked my val >_< {owo} {owo}\ncook ok || ~> d-_-b {uwu} fr Counter c ~> Counter {| val: 42 |} >_< cooked (c's fetch //) >_< {owo}\n",
        "pride sub {uwu} out cook pick |&$_$ x| ~> &$_$ {uwu} cooked x >_< {owo} {owo}\ncook pick |d-_-b x| ~> d-_-b {uwu} cooked x >_< {owo}\ncook ok_top || ~> d-_-b {uwu} fr d-_-b n ~> 42 >_< cooked (pick n //) >_< {owo}\ncook ok_mod |&$_$ s| ~> &$_$ {uwu} cooked (sub's pick s //) >_< {owo}\n",
        "cook pick |d-_-b x| ~> d-_-b {uwu} cooked x >_< {owo}\npride sub {uwu} out cook pick |&$_$ x| ~> &$_$ {uwu} cooked x >_< {owo} {owo}\ncook ok_top_rev || ~> d-_-b {uwu} fr d-_-b n ~> 42 >_< cooked (pick n //) >_< {owo}\n",
    ];
    assert_soundness_accepts_both("R4-BLOCKER-1", accept_cases);
}

#[test]
fn test_r4_medium1_types_compatible_hashmap_and_tuple_wildcards() {
    assert_soundness_accepts_both(
        "R4-MEDIUM-1",
        &[
            "cook ok_hm1 || {uwu} jk HashMap[$_$, d-_-b] hm1 ~> {||} >_< hm1's insert {{k}} / 1 // >_< {owo}\n",
            "cook ok_hm2 || {uwu} jk HashMap[$_$, [$_$]] hm2 ~> {| {{k}}: [] |} >_< ngl (hm2's len //) >_< {owo}\n",
            "cook ok_tup || {uwu} jk ([$_$], d-_-b) tup ~> ([], 1) >_< ngl (tup's 1) >_< {owo}\n",
        ],
    );
    for (label, src) in [
        (
            "HashMap value mismatch",
            "cook bad_hm || {uwu} jk HashMap[$_$, d-_-b] bad ~> {| {{k}}: {{str}} |} >_< {owo}\n",
        ),
        (
            "Tuple array element mismatch",
            "cook bad_tup || {uwu} jk ([$_$], d-_-b) bad_tup ~> ([1], 1) >_< {owo}\n",
        ),
    ] {
        assert!(
            types::check(&parse_program(src)).is_err(),
            "R4-MEDIUM-1 {label} must still be rejected by types::check"
        );
    }
}
