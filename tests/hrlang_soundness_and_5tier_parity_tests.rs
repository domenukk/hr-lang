//! Soundness, optimizer, hypervisor, ITP, and 5-tier backend parity regression tests.

#[cfg(feature = "codegen")]
mod common;

use hr_lang::{borrow_checker, consent, error::HrResult, lexer::tokenize, parser::parse, types};

fn full_static_check(source: &str) -> HrResult<()> {
    let tokens = tokenize(source)?;
    let program = parse(tokens)?;
    types::check(&program)?;
    consent::check_consent(&program)?;
    borrow_checker::check_program(&program)?;
    Ok(())
}

#[test]
fn test_group_a_two_jk_aliases_via_tuple_projection_rejected() {
    let src = "cook main || {uwu} jk x ~> 10 >_< fr tup ~> (&jk x, 0) >_< fr r1 ~> tup's 0 >_< fr r2 ~> &jk x >_< *r1 ~> 20 >_< *r2 ~> 30 >_< {owo}";
    assert!(
        full_static_check(src).is_err(),
        "Two simultaneous &jk aliases smuggled through a tuple projection must be rejected"
    );
}

#[test]
fn test_group_a_two_jk_aliases_inside_same_tuple_lit_rejected() {
    let src = "cook main || {uwu} jk x ~> 10 >_< fr tup ~> (&jk x, 1, &jk x) >_< *(tup's 0) ~> 20 >_< {owo}";
    assert!(
        full_static_check(src).is_err(),
        "Two simultaneous &jk borrows inside a single tuple literal must be rejected"
    );
}

#[test]
fn test_group_a_returning_tuple_projection_of_local_ref_rejected() {
    let src = "cook leak || ~> &d-_-b {uwu} fr local ~> 42 >_< fr tup ~> (&local, 0) >_< cooked tup's 0 >_< {owo}";
    assert!(
        full_static_check(src).is_err(),
        "Returning tup's 0 rooted in a local stack variable must be rejected"
    );
}

#[test]
fn test_group_a_smuggling_tuple_with_jk_ref_into_side_quest_rejected() {
    let src = r#"
cook main || {uwu}
    jk local ~> 42 >_<
    fr tup ~> (&jk local, 0) >_<
    fr h ~> side_quest {uwu}
        *(tup's 0) ~> 99 >_<
        cooked 0 >_<
    {owo} >_<
    fr _ ~> loot h // >_<
{owo}
"#;
    assert!(
        full_static_check(src).is_err(),
        "Smuggling (&jk local, 0) into side_quest must be rejected"
    );
}

#[test]
fn test_group_a_side_quest_moves_non_plot_armor_and_checks_active_borrows() {
    let borrowed_capture = r#"
drip Resource {uwu}
    d-_-b id >_<
{owo}

cook main || {uwu}
    fr Resource res ~> Resource {| id: 7 |} >_<
    fr r ~> &res >_<
    fr h ~> side_quest {uwu}
        cooked res' id >_<
    {owo} >_<
    ngl (*r)'s id >_<
    fr _ ~> loot h // >_<
{owo}
"#;
    assert!(
        consent::check_consent(&parse(tokenize(borrowed_capture).expect("lex")).expect("parse"))
            .is_err(),
        "check_side_quest_consent must reject ghosting a borrowed variable"
    );
    assert!(
        borrow_checker::check_program(
            &parse(tokenize(borrowed_capture).expect("lex")).expect("parse")
        )
        .is_err(),
        "CFG borrow checker must reject moving a borrowed non-PlotArmor variable into side_quest"
    );

    let use_after_side_quest_move = r#"
drip Resource {uwu}
    d-_-b id >_<
{owo}

cook main || {uwu}
    fr Resource res ~> Resource {| id: 7 |} >_<
    fr h ~> side_quest {uwu}
        cooked res' id >_<
    {owo} >_<
    ngl res' id >_<
    fr _ ~> loot h // >_<
{owo}
"#;
    assert!(
        borrow_checker::check_program(
            &parse(tokenize(use_after_side_quest_move).expect("lex")).expect("parse")
        )
        .is_err(),
        "CFG borrow checker must emit Move for non-PlotArmor side_quest captures"
    );
}

#[test]
fn test_group_a_mutable_void_wildcard_option_type_confusion_rejected() {
    let src = r#"
cook main || {uwu}
    jk x ~> nope >_<
    x ~> bet({{s}}) >_<
    fr Option[d-_-b] bad ~> x >_<
{owo}
"#;
    assert!(
        full_static_check(src).is_err(),
        "Coercing Option[Void] mutated to Option[Str] into Option[Int] must be rejected"
    );
}

#[test]
fn test_group_a_cyclic_type_alias_returns_clean_type_error() {
    let src = r#"
aka Loop ~> Loop >_<
cook main || {uwu}
    fr Loop x ~> 1 >_<
{owo}
"#;
    let res = full_static_check(src);
    assert!(
        res.is_err(),
        "Cyclic type alias `aka Loop ~> Loop` must return a TypeError"
    );
}

#[test]
fn test_group_a_immutability_and_borrows_on_readin_yeet_withdraw() {
    for (bad_src, msg) in [
        ("cook main || {uwu} fr $_$ line ~> {{hi}} >_< <<< line >_< {owo}", "<<< into fr Str"),
        ("cook main || {uwu} jk d-_-b n ~> 0 >_< <<< n >_< {owo}", "<<< into Int"),
        ("cook main || {uwu} fr [d-_-b] arr ~> [1, 2] >_< yeet arr / 3 // >_< {owo}", "yeet on fr array"),
        ("cook main || {uwu} fr [d-_-b] arr ~> [1, 2] >_< fr _ ~> withdraw arr // >_< {owo}", "withdraw on fr array"),
        ("cook main || {uwu} jk [d-_-b] arr ~> [1, 2] >_< fr r ~> &arr >_< yeet arr / 3 // >_< ngl #r >_< {owo}", "yeet while borrowed"),
    ] {
        assert!(full_static_check(bad_src).is_err(), "{msg} must be rejected");
    }
}

#[test]
fn test_group_b_optimizer_licm_shadowing_div_pow_fold_and_enum_match() {
    // 1. LICM must NOT hoist `fr x ~> 999` out of a 0-trip loop to shadow parameter `x`
    let licm_shadow_src = r#"
cook keep_param |d-_-b x| ~> d-_-b {uwu}
    jk d-_-b cond ~> 0 >_<
    doomscroll cond </3 0 {uwu}
        fr d-_-b x ~> 999 >_<
        cond ~> cond -_- 1 >_<
    {owo}
    cooked x >_<
{owo}
ngl (keep_param 42 //) >_<
"#;
    let mut prog = parse(tokenize(licm_shadow_src).expect("lex")).expect("parse");
    hr_lang::optimizer::optimize(&mut prog);
    let mut env = hr_lang::interpreter::env::Env::new();
    hr_lang::interpreter::interpret_with_env(&prog, &mut env).expect("eval");
    assert_eq!(
        env.get_output(),
        &["42"],
        "LICM hoisted inner `x` and shadowed parameter `x`!"
    );

    // 2. LICM must NOT hoist `a / -1` or `2 ^_^ exp` out of a 0-trip loop
    let licm_trap_src = r#"
cook zero_trip_safe |d-_-b a, d-_-b exp| ~> d-_-b {uwu}
    jk d-_-b n ~> 0 >_<
    doomscroll n </3 0 {uwu}
        fr d-_-b bad_div ~> a /_/ (0 -_- 1) >_<
        fr d-_-b bad_pow ~> 2 ^_^ exp >_<
        n ~> bad_div +_+ bad_pow >_<
    {owo}
    cooked 77 >_<
{owo}
ngl (zero_trip_safe ((0 -_- 9223372036854775807) -_- 1) / (0 -_- 5) //) >_<
"#;
    let mut prog2 = parse(tokenize(licm_trap_src).expect("lex")).expect("parse");
    hr_lang::optimizer::optimize(&mut prog2);
    let mut env2 = hr_lang::interpreter::env::Env::new();
    hr_lang::interpreter::interpret_with_env(&prog2, &mut env2)
        .expect("0-trip loop must not trap on unexecuted div/-1 or negative pow");
    assert_eq!(env2.get_output(), &["77"]);

    // 3. Fold must NOT rewrite signed `-7 % 4` to `-7 & 3 == 1` (must be `-3`)
    //    and must NOT fold `(x + 1) < x` to `false` at `x = i64::MAX`,
    //    and must NOT erase `1 / 0` in `0 * (1 / 0)`!
    let fold_signed_src = r#"
cook rem4 |d-_-b x| ~> d-_-b {uwu}
    cooked x %_% 4 >_<
{owo}
ngl (rem4 (0 -_- 7) //) >_<
"#;
    let mut prog3 = parse(tokenize(fold_signed_src).expect("lex")).expect("parse");
    hr_lang::optimizer::optimize(&mut prog3);
    let mut env3 = hr_lang::interpreter::env::Env::new();
    hr_lang::interpreter::interpret_with_env(&prog3, &mut env3).expect("eval");
    assert_eq!(env3.get_output(), &["-3"]);

    let wrapped_lt_src = "cook wrapped_lt |d-_-b x| ~> vibes {uwu} cooked (x +_+ 1) <3 x >_< {owo}\nngl (wrapped_lt 9223372036854775807 //) >_<";
    let mut prog_wrap = parse(tokenize(wrapped_lt_src).expect("lex")).expect("parse");
    hr_lang::optimizer::optimize(&mut prog_wrap);
    assert!(
        hr_lang::interpreter::interpret(&prog_wrap).is_err(),
        "(x + 1) < x must not be folded to constant false at i64::MAX"
    );

    let div_zero_mul_src =
        "cook boom |d-_-b a| ~> d-_-b {uwu} cooked 0 *_* (a /_/ 0) >_< {owo}\nngl (boom 5 //) >_<";
    let mut prog4 = parse(tokenize(div_zero_mul_src).expect("lex")).expect("parse");
    hr_lang::optimizer::optimize(&mut prog4);
    assert!(
        hr_lang::interpreter::interpret(&prog4).is_err(),
        "0 * (a / 0) must not fold away division by zero"
    );

    // 4. Optimizer & Linter must NOT treat unqualified unit enum variants (`|> Red =>`) as catch-all Ident bindings!
    let enum_match_src = r#"
mood Light {uwu}
    Red >_<
    Green >_<
    Blue >_<
{owo}

cook pick |Light c| ~> d-_-b {uwu}
    vibe_check c {uwu}
        |> Red => cooked 10 >_< xD
        |> Green => cooked 20 >_< xD
        |> Blue => cooked 30 >_< xD
    {owo}
{owo}
ngl (pick Green //) >_<
ngl (pick Blue //) >_<
"#;
    let mut prog5 = parse(tokenize(enum_match_src).expect("lex")).expect("parse");
    let diags = hr_lang::linter::lint(&prog5);
    assert!(
        !diags.iter().any(|d| d.rule_name == "unreachable-match-arm"),
        "Unit enum variants must not trigger false-positive unreachable-match-arm lints: {diags:?}"
    );
    hr_lang::optimizer::optimize(&mut prog5);
    let mut env5 = hr_lang::interpreter::env::Env::new();
    hr_lang::interpreter::interpret_with_env(&prog5, &mut env5).expect("eval enum match");
    assert_eq!(env5.get_output(), &["20", "30"]);
}

#[test]
fn test_group_c_itp_kernel_soundness_forall_bitand_and_capture() {
    use hr_lang::itp::{
        ast::{LogicalType, Prop, Term},
        kernel::{InferenceRule, ProofCertificate, ProofStep},
    };

    // 1. Attempted `1 = 0` proof via ForallIntro eigenvariable occurring free in body (`forall x, x = y` from `y = y`)
    let y = Term::var("y");
    let step0 = ProofStep {
        step_id: 0,
        context: vec![],
        conclusion: Prop::Eq(y.clone(), y.clone()),
        rule: InferenceRule::Refl,
        premises: vec![],
    };
    let bogus_forall = Prop::Forall(
        "x".to_string(),
        LogicalType::Nat,
        Box::new(Prop::Eq(Term::var("x"), y)),
    );
    let step1 = ProofStep {
        step_id: 1,
        context: vec![],
        conclusion: bogus_forall.clone(),
        rule: InferenceRule::ForallIntro("y".to_string()),
        premises: vec![0],
    };
    let cert = ProofCertificate {
        theorem_name: "bogus_one_eq_zero".to_string(),
        hypotheses: vec![],
        statement: bogus_forall,
        steps: vec![step0, step1],
    };
    assert!(
        cert.verify_certificate().is_err(),
        "ForallIntro must reject eigen_var != bound_var occurring free in body"
    );

    // 2. `(7 & 3) = 3` must NOT simplify via `Simp` to `7 = 3 /\ 3 = 3`
    let lhs_and = Term::BitAnd(Box::new(Term::val(7)), Box::new(Term::val(3)));
    let target_conj = Prop::And(
        Box::new(Prop::Eq(Term::val(7), Term::val(3))),
        Box::new(Prop::Eq(Term::val(3), Term::val(3))),
    );
    let p_prem = ProofStep {
        step_id: 0,
        context: vec![target_conj.clone()],
        conclusion: target_conj.clone(),
        rule: InferenceRule::Hypothesis("h".to_string()),
        premises: vec![],
    };
    let p_simp = ProofStep {
        step_id: 1,
        context: vec![Prop::Eq(lhs_and.clone(), Term::val(3))],
        conclusion: target_conj.clone(),
        rule: InferenceRule::Unfold("simp".to_string()),
        premises: vec![0],
    };
    let bogus_bitand_cert = ProofCertificate {
        theorem_name: "bogus_7_eq_3".to_string(),
        hypotheses: vec![Prop::Eq(lhs_and, Term::val(3))],
        statement: target_conj,
        steps: vec![p_prem, p_simp],
    };
    assert!(
        bogus_bitand_cert.verify_certificate().is_err(),
        "Simp must not deduce lhs = 3 from (lhs & 3) = 3"
    );

    // 3. Capture-avoiding alpha-renaming in Prop::substitute
    let f = Prop::Forall(
        "y".to_string(),
        LogicalType::Nat,
        Box::new(Prop::Eq(Term::var("x"), Term::var("y"))),
    );
    let subbed = f.substitute("x", &Term::var("y"));
    match subbed {
        Prop::Forall(new_bound, _, body) => {
            assert_ne!(
                new_bound, "y",
                "Bound variable must be alpha-renamed to avoid capturing free y"
            );
            assert_eq!(*body, Prop::Eq(Term::var("y"), Term::var(&new_bound)));
        }
        other => panic!("Expected Forall after capture-avoiding substitute, got {other:?}"),
    }
}

#[test]
fn test_group_d_stdlib_sync_blocking_math_http_regex_formatter_and_lexer() {
    // 1. Lexer: `o_offset` must lex as Ident, and 64-bit unsigned hex/bin masks must lex cleanly
    let lex_src = r#"
fr d-_-b o_offset ~> 0x8000_0000_0000_0000 >_<
fr d-_-b all_ones ~> 0xFFFF_FFFF_FFFF_FFFF >_<
ngl (o_offset <3 0) >_<
ngl all_ones >_<
"#;
    let tokens = tokenize(lex_src).expect("o_offset and u64 hex masks must tokenize");
    let prog = parse(tokens).expect("parse");
    let mut env = hr_lang::interpreter::env::Env::new();
    hr_lang::interpreter::interpret_with_env(&prog, &mut env).expect("eval");
    assert_eq!(env.get_output(), &["love", "-1"]);

    // 2. Stdlib: math's abs(i64::MIN) and pow overflow must wrap instead of panicking;
    //    http's format_response must strip CRLF; rx' busted must return Option[Array[Str]]
    let stdlib_src = r#"
fr d-_-b min_i64 ~> 0x8000_0000_0000_0000 >_<
ngl ((math's abs min_i64 //) <3 0) >_<
fr d-_-b big_pow ~> math's pow 2 / 63 // >_<
ngl (big_pow <3 0) >_<
fr $_$ resp ~> http's format_response 200 / {{text/plain\r\nX-Injected: pwn}} / {{ok}} // >_<
ngl (str's contains resp / {{\r\nX-Injected:}} //) >_<
vibe_check (rx' busted {{(a)(b)?(c)}} / {{ac}} //) {uwu}
    |> bet(groups) => ngl (groups@1 o_o {{|}} o_o groups@2 o_o {{|}} o_o groups@3) >_< xD
    |> nope => ngl {{miss}} >_< xD
{owo}
"#;
    let mut env2 = hr_lang::interpreter::env::Env::new();
    let p2 = parse(tokenize(stdlib_src).expect("lex")).expect("parse");
    types::check(&p2).expect("typecheck stdlib_src");
    hr_lang::interpreter::interpret_with_env(&p2, &mut env2).expect("eval stdlib_src");
    assert_eq!(env2.get_output(), &["love", "love", "nah", "a||c"]);

    // 3. sync's mutex_lock must actually block mutual exclusion + mutex_try_lock must return nah while held!
    let mtx_src = r#"
fr d-_-b mtx ~> sync's mutex_new // >_<
sync's mutex_lock mtx // >_<
ngl (sync's mutex_try_lock mtx //) >_<
sync's mutex_unlock mtx // >_<
ngl (sync's mutex_try_lock mtx //) >_<
sync's mutex_unlock mtx // >_<
"#;
    let mut env_mtx = hr_lang::interpreter::env::Env::new();
    let p_mtx = parse(tokenize(mtx_src).expect("lex")).expect("parse");
    types::check(&p_mtx).expect("typecheck mtx_src");
    hr_lang::interpreter::interpret_with_env(&p_mtx, &mut env_mtx).expect("eval mtx_src");
    assert_eq!(env_mtx.get_output(), &["nah", "love"]);

    // 4. Formatter: possessive_form on `where Items' aura: Show`, escape `}}` inside `{{...}}`, and `-_-` on negative IntLit
    let fmt_src = "aura Show {uwu}\n    cook show |&me| ~> $_$ >_<\n{owo}\ncook f[Items] |Items x| ~> $_$ where Items' aura: Show {uwu}\n    cooked {{a\\u{7d}\\u{7d}b}} >_<\n{owo}\n";
    let mut fmt_prog = parse(tokenize(fmt_src).expect("lex fmt_src")).expect("parse fmt_src");
    fmt_prog
        .items
        .push(hr_lang::ast::Item::Stmt(hr_lang::ast::Stmt::Print {
            expr: hr_lang::ast::Expr::IntLit {
                value: -42,
                span: hr_lang::span::Span::new(1, 1, 0, 1),
            },
            span: hr_lang::span::Span::new(1, 1, 0, 1),
        }));
    let formatted = hr_lang::formatter::Formatter::new(fmt_src).format(&fmt_prog);
    assert!(
        formatted.contains("where Items' aura: Show"),
        "Formatter must use possessive_form on where clause type_param, got:\n{formatted}"
    );
    let reparsed = parse(tokenize(&formatted).expect("formatted output must re-tokenize"))
        .expect("formatted output must re-parse");
    let formatted2 = hr_lang::formatter::Formatter::new(&formatted).format(&reparsed);
    assert_eq!(
        formatted, formatted2,
        "Formatter roundtrip must be idempotent"
    );
}

#[test]
fn test_group_e_runtime_md_tmpl_uaf_nan_wasm_and_llvm_parity() {
    // 1. Runtime rizz_ops must render md-tmpl 0.10.7 filters (`| upper`), reject `..` in yoink,
    //    and safely bind integer values in `hr_rizz_put_on_int` / `hr_rizz_put_on` without pointer deref!
    let c_src = std::ffi::CString::new(
        "---\nparams:\n  - name = str\n  - ptr_like = int\n---\n{{ name | upper }}:{{ ptr_like }}",
    )
    .unwrap();
    let ayo = unsafe { hr_runtime::hr_rizz_ayo(c_src.as_ptr()) };
    assert_eq!(ayo.tag, 1);
    let ctx = hr_runtime::hr_rizz_blank();
    let k_name = std::ffi::CString::new("name").unwrap();
    let v_name = std::ffi::CString::new("alice").unwrap();
    let k_num = std::ffi::CString::new("ptr_like").unwrap();
    unsafe {
        hr_runtime::hr_rizz_put_on(ctx, k_num.as_ptr(), 0x2000_0001);
        hr_runtime::hr_rizz_put_on_str(ctx, k_name.as_ptr(), v_name.as_ptr());
    }
    let flex_ptr = hr_runtime::hr_rizz_flex(ayo.payload, ctx);
    assert!(
        !flex_ptr.is_null(),
        "hr_rizz_flex should render md-tmpl 0.10.7 filter"
    );
    let rendered = unsafe { std::ffi::CStr::from_ptr(flex_ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { hr_runtime::hr_str_free(flex_ptr) };
    assert_eq!(rendered.trim(), "ALICE:536870913");
    let dir = std::ffi::CString::new("/tmp").unwrap();
    let trav = std::ffi::CString::new("../etc/passwd").unwrap();
    let yoink_res = unsafe { hr_runtime::hr_rizz_yoink(dir.as_ptr(), trav.as_ptr()) };
    assert_eq!(yoink_res.tag, 0, "hr_rizz_yoink must reject .. traversal");
    hr_runtime::hr_rizz_dump(ctx);
    hr_runtime::hr_rizz_dump(ayo.payload);

    // 2. Interpreter NaN float comparison parity (`NaN <= 1.0` and `NaN >= 1.0` must be `nah`)
    let nan_src = r#"
fr d-__-b nan ~> math's sqrt (0.0 -_- 1.0) // >_<
ngl (nan <=3 1.0) >_<
ngl (nan <=/3 1.0) >_<
ngl (nan <3 1.0) >_<
ngl (nan </3 1.0) >_<
"#;
    let p_nan = parse(tokenize(nan_src).expect("lex")).expect("parse");
    let mut env_nan = hr_lang::interpreter::env::Env::new();
    hr_lang::interpreter::interpret_with_env(&p_nan, &mut env_nan).expect("eval nan");
    assert_eq!(env_nan.get_output(), &["nah", "nah", "nah", "nah"]);

    // 3. WASM codegen: nested StructLit must not clobber `scratch_base + 3`, and arena exhaustion traps!
    let wasm_nested_src = r#"
drip Inner {uwu}
    d-_-b a >_<
    d-_-b b >_<
{owo}
drip Outer {uwu}
    d-_-b head >_<
    Inner inner >_<
    d-_-b tail >_<
{owo}
out cook check_nested || ~> d-_-b {uwu}
    fr Outer o ~> Outer {| head: 100, inner: Inner {| a: 20, b: 3 |}, tail: 7 |} >_<
    cooked o's head +_+ (o's inner)'s a +_+ (o's inner)'s b +_+ o's tail >_<
{owo}
out cook exhaust_arena || ~> d-_-b {uwu}
    jk d-_-b i ~> 0 >_<
    doomscroll i <3 20000 {uwu}
        fr Inner tmp ~> Inner {| a: i, b: i |} >_<
        i ~> i +_+ 1 >_<
    {owo}
    cooked i >_<
{owo}
"#;
    let wasm_prog = parse(tokenize(wasm_nested_src).expect("lex")).expect("parse");
    let wasm_bytes = hr_lang::wasm_codegen::compile_program_to_wasm(&wasm_prog)
        .expect("wasm compile nested struct");
    assert!(wasm_bytes.starts_with(b"\0asm\x01\x00\x00\x00"));
    let hex_wasm: String = wasm_bytes.iter().map(|b| format!("{b:02x}")).collect();
    let node_out = std::process::Command::new("node")
        .arg("-e")
        .arg(format!(
            "const bytes = Buffer.from('{hex_wasm}', 'hex');\
             const inst = new WebAssembly.Instance(new WebAssembly.Module(bytes), {{ env: {{ ui_set_text(){{}}, ui_notify(){{}}, vfs_sync(){{}}, hr_print_i32(){{}}, hr_print_str(){{}} }} }}).exports;\
             const nested = inst.check_nested();\
             const before = inst.memory.buffer.byteLength;\
             const grown_count = inst.exhaust_arena();\
             const grew = inst.memory.buffer.byteLength > before;\
             console.log(nested + ':' + grown_count + ':' + grew);"
        ))
        .output()
        .expect("node wasm execution");
    assert!(
        node_out.status.success(),
        "node err: {}",
        String::from_utf8_lossy(&node_out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&node_out.stdout).trim(),
        "130:20000:true"
    );

    // 4. Adaptive `--jit` must preserve `stan` AOP advice on `plz_follow` hot functions!
    #[cfg(feature = "codegen")]
    {
        let stan_jit_src = r#"
jk d-_-b hits ~> 0 >_<
stan Audit for {{hot_*}} {uwu}
    before {uwu}
        hits ~> hits +_+ 1 >_<
    {owo}
{owo}
plz_follow cook hot_target |d-_-b x| ~> d-_-b {uwu}
    cooked x +_+ 1 >_<
{owo}
jk d-_-b i ~> 0 >_<
jk d-_-b total ~> 0 >_<
doomscroll i <3 150 {uwu}
    total ~> total +_+ (hot_target i //) >_<
    i ~> i +_+ 1 >_<
{owo}
hits >_<
"#;
        let p_stan = parse(tokenize(stan_jit_src).expect("lex")).expect("parse");
        let mut jit_cache = hr_lang::jit::JitCache::new();
        let val = hr_lang::interpreter::interpret_with_jit(&p_stan, &mut jit_cache)
            .expect("eval with jit");
        assert!(
            matches!(val, hr_lang::interpreter::value::Value::Int(150)),
            "expected Int(150), got {val:?}"
        );
    }
}

#[cfg(feature = "codegen")]
fn assert_five_tier_parity(src: &str, expected: &[&str]) -> bool {
    let prog = parse(tokenize(src).expect("lex")).expect("parse");
    types::check(&prog).expect("typecheck parity suite");
    let tmp = tempfile::tempdir().expect("tempdir");
    let src_file = tmp.path().join("parity_case.hr");
    std::fs::write(&src_file, src).expect("write parity_case.hr");
    let llvm_bin = tmp.path().join("llvm_parity_bin");
    let gcc_bin = tmp.path().join("gcc_parity_bin");
    let hr_bin = common::hr_binary();

    hr_lang::codegen::compile(
        &prog,
        llvm_bin.to_str().unwrap(),
        hr_lang::codegen::OptLevel::O2,
    )
    .expect("LLVM compile");
    let has_gccjit = match hr_lang::gcc::ffi::LibGccJit::get() {
        Ok(_) => true,
        Err(err) => {
            assert!(
                std::env::var_os("HR_REQUIRE_GCCJIT").is_none(),
                "HR_REQUIRE_GCCJIT is set but libgccjit failed to load: {err:?}"
            );
            false
        }
    };
    if has_gccjit {
        hr_lang::gcc::compile(
            &prog,
            gcc_bin.to_str().unwrap(),
            hr_lang::gcc::GccOptLevel::O2,
        )
        .expect("GCC compile");
    }

    let s_arg = src_file.to_str().unwrap();
    let run_cli = |args: &[&str]| {
        std::process::Command::new(&hr_bin)
            .args(args)
            .output()
            .expect("hr-lang cli")
    };
    let llvm_out = std::process::Command::new(&llvm_bin)
        .output()
        .expect("run llvm_bin");
    for (tier, out) in [
        ("interpreter (run)", run_cli(&["run", s_arg])),
        (
            "adaptive JIT (run --jit)",
            run_cli(&["run", "--jit", s_arg]),
        ),
        ("LLVM MCJIT (jit)", run_cli(&["jit", s_arg])),
        ("LLVM AOT (-O2)", llvm_out),
    ] {
        assert!(
            out.status.success(),
            "{tier} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let lines: Vec<&str> = std::str::from_utf8(&out.stdout)
            .unwrap()
            .lines()
            .map(str::trim_end)
            .collect();
        assert_eq!(lines, expected, "{tier} parity mismatch");
    }
    if has_gccjit {
        let g_out = std::process::Command::new(&gcc_bin)
            .output()
            .expect("run gcc_bin");
        assert!(g_out.status.success(), "gcc_bin failed: {g_out:?}");
        let gcc_lines: Vec<&str> = std::str::from_utf8(&g_out.stdout)
            .unwrap()
            .lines()
            .map(str::trim_end)
            .collect();
        assert_eq!(gcc_lines, expected, "GCC parity mismatch");
    }
    has_gccjit
}

#[cfg(feature = "codegen")]
#[test]
fn test_group_e_llvm_and_gcc_differential_parity_suite() {
    let src = r#"
drip Guard {uwu} d-_-b val >_< {owo}
lock_in Guard {uwu}
    cook read |Guard me| ~> d-_-b {uwu} cooked my val >_< {owo}
{owo}
cook multi_else |d-_-b x| ~> d-_-b {uwu}
    jk d-_-b a ~> 0 >_<
    vibe x __EQ__ 1 {uwu} a ~> 10 >_< {owo} hold x __EQ__ 2 {uwu} a ~> 20 >_< {owo} mid {uwu} a ~> 30 >_< {owo}
    jk d-_-b b ~> 0 >_<
    vibe x __EQ__ 1 {uwu} b ~> 1 >_< {owo} hold x __EQ__ 2 {uwu} b ~> 2 >_< {owo} mid {uwu} b ~> 3 >_< {owo}
    cooked a +_+ b >_<
{owo}
fr d-_-b neg7 ~> 0 -_- 7 >_<
    ngl (neg7 /_/ 2) >_<
    ngl (neg7 %_% 2) >_<
    ngl (5.5 %_% 2.0) >_<
    ngl (multi_else 9 //) >_<
    fr Guard g ~> Guard {| val: 77 |} >_<
    ngl (g's read //) >_<
    fr $_$ s ~> {{hello}} >_<
    ngl (s's starts_with {{he}} //) >_<
    ngl (s's ends_with {{lo}} //) >_<
    ngl (s's slice 1 / 4 //) >_<
    ngl (s's index_of {{ll}} //) >_<
    ngl (s's repeat 2 //) >_<
    ngl (s's reverse //) >_<
    ngl (s's pad_start 7 / {{0}} //) >_<
    ngl (s's pad_end 7 / {{!}} //) >_<
    fr [$_$] chs ~> s's chars // >_<
    ngl (chs' join {{:}} //) >_<
    ngl (s's char_code_at 1 //) >_<
    fr $_$ u ~> {{héllo🦀}} >_<
    ngl (u's slice 1 / 6 //) >_<
    ngl (u's slice (0 -_- 3) / 2 //) >_<
    ngl (u's slice 4 / 99 //) >_<
    ngl (u's slice 4 / 2 //) >_<
    ngl (u's reverse //) >_<
    ngl (u's pad_start 8 / {{}} //) >_<
    ngl (u's char_code_at 5 //) >_<
    ngl (u's char_code_at (0 -_- 1) //) >_<
    ngl (u's index_of {{missing}} //) >_<
    ngl 549755813888.18 >_<
    ngl 99999999999.18 >_<
    jk [$_$] arr ~> [{{a}}, {{b}}, {{c}}] >_<
    ngl (arr's len //) >_<
    ngl (arr's contains {{b}} //) >_<
    fr [$_$] rev ~> arr's reverse // >_<
    ngl (rev's join {{-}} //) >_<
    jk hm ~> {| {{k1}}: {{v1}}, {{k2}}: {{v2}} |} >_<
    hm's remove {{k1}} // >_<
    ngl (hm's len //) >_<
    fr [$_$] vals ~> hm's values // >_<
    ngl (vals' join {{,}} //) >_<
    jk hm_i ~> {| {{k}}: 42, {{z}}: 0 |} >_<
    hm_i's insert {{k2}} / 99 // >_<
    hm_i's insert {{k}} / 7 // >_<
    hm_i@{{k3}} ~> 12 >_<
    vibe_check (hm_i's get {{k2}} //) {uwu} |> bet(el) => ngl (el +_+ 1) >_< xD |> nope => ngl {{miss}} >_< xD {owo}
    vibe_check (hm_i's get {{z}} //) {uwu} |> bet(el) => ngl (el +_+ 10) >_< xD |> nope => ngl {{miss}} >_< xD {owo}
    vibe_check (hm_i's get {{absent}} //) {uwu} |> bet(el) => ngl el >_< xD |> nope => ngl {{nope}} >_< xD {owo}
    hm_i's remove {{k3}} // >_<
    jk d-_-b iv_sum ~> hm_i@{{k}} >_<
    grind v <-- (hm_i's values //) {uwu} iv_sum ~> iv_sum +_+ v >_< {owo}
    ngl iv_sum >_<
    hm_i's clear // >_<
    ngl (hm_i's is_empty //) >_<
    jk hm_f ~> {| {{pi}}: 3.25, {{zero}}: 0.0 |} >_<
    hm_f's insert {{neg}} / (0.0 -_- 1.5) // >_<
    jk d-__-b fv_sum ~> 0.0 >_<
    grind fv <-- (hm_f's values //) {uwu} fv_sum ~> fv_sum +_+ fv >_< {owo}
    vibe_check (hm_f's get {{pi}} //) {uwu} |> bet(x) => ngl (x +_+ hm_f@{{neg}} +_+ hm_f@{{zero}} +_+ fv_sum) >_< xD |> nope => ngl {{miss}} >_< xD {owo}
    jk hm_b ~> {| {{t}}: love, {{f}}: nah |} >_<
    vibe_check (hm_b's get {{f}} //) {uwu} |> bet(b) => ngl b >_< xD |> nope => ngl {{miss}} >_< xD {owo}
    vibe_check (hm_b's get {{no}} //) {uwu} |> bet(b) => ngl b >_< xD |> nope => ngl {{b_miss}} >_< xD {owo}
    jk hm_a ~> {| {{a}}: [10, 20] |} >_<
    {uwu} fr [d-_-b] loc_arr ~> [30, 40, 50] >_< hm_a's insert {{b}} / loc_arr // >_< {owo}
    vibe_check (hm_a's get {{b}} //) {uwu} |> bet(xs) => ngl (xs@0 +_+ xs@2 +_+ (hm_a@{{a}})@1) >_< xD |> nope => ngl {{miss}} >_< xD {owo}
    jk hm_is ~> {| 1: {{one}}, 0: {{zero}} |} >_<
    hm_is' insert (0 -_- 5) / {{neg5}} // >_<
    hm_is@9 ~> {{nine}} >_<
    hm_is' remove 1 // >_<
    vibe_check (hm_is' get 0 //) {uwu} |> bet(s) => ngl (s o_o {{:}} o_o hm_is@(0 -_- 5) o_o {{:}} o_o hm_is@9) >_< xD |> nope => ngl {{miss}} >_< xD {owo}
    ngl (hm_is' contains (0 -_- 5) //) >_<
    jk d-_-b ks_sum ~> 0 >_<
    grind ik <-- (hm_is' keys //) {uwu} ks_sum ~> ks_sum +_+ ik >_< {owo}
    ngl ks_sum >_<
    jk hm_ii ~> {| 10: 100, 0: 0 |} >_<
    hm_ii's insert (0 -_- 3) / 30 // >_<
    vibe_check (hm_ii's get 0 //) {uwu} |> bet(n) => ngl (n +_+ 5) >_< xD |> nope => ngl {{miss}} >_< xD {owo}
    jk d-_-b kv_sum ~> 0 >_<
    grind kv <-- hm_ii {uwu} kv_sum ~> kv_sum +_+ kv@0 +_+ kv@1 >_< {owo}
    ngl kv_sum >_<
    jk hm_empty ~> {||} >_<
    hm_empty's insert {{dyn}} / 777 // >_<
    vibe_check (hm_empty's get {{dyn}} //) {uwu} |> bet(d) => ngl d >_< xD |> nope => ngl {{miss}} >_< xD {owo}
    fr $_$ tmpl_src ~> {{{---
params:
  - who = str
  - code = int
---
{{ who | upper }}-{{ code }}!}}} >_<
    vibe_check (rizz' ayo tmpl_src //) {uwu}
        |> nice(t) => {uwu}
            jk ctx ~> rizz' blank // >_<
            rizz' put_on ctx / {{who}} / {{bob}} // >_<
            rizz' put_on ctx / {{code}} / 536870913 // >_<
            fr $_$ out_s ~> rizz' flex t / ctx // >_<
            ngl out_s >_<
            rizz' dump ctx // >_<
            rizz' dump t // >_<
        {owo} xD
        |> dang(e) => ngl e >_< xD
    {owo}
"#
    .replace("__EQ__", hr_lang::lexer::token::LIT_EQUAL);

    let expected: Vec<&str> = "-3|-1|1.5|33|77|love|love|ell|2|hellohello|olleh|00hello|\
        hello!!|h:e:l:l:o|101|éllo🦀|hé|o🦀||🦀olléh|  héllo🦀|129408|0|-1|549755813888.18|\
        99999999999.18|3|love|c-b-a|1|v2|100|10|nope|113|love|3.5|nah|b_miss|100|\
        zero:neg5:nine|love|4|5|137|777|BOB-536870913!"
        .split('|')
        .collect();
    let has_gccjit = assert_five_tier_parity(&src, &expected);

    // Native wrapping-mode `i64::MIN / -1` and `i64::MIN % -1` check (LLVM + GCC)
    let tmp = tempfile::tempdir().expect("tempdir");
    let wrap_src = format!(
        "fr d-_-b min_i64 ~> 0x8000_0000_0000_0000 >_<\nfr d-_-b neg1 ~> 0 -_- 1 >_<\nngl ((min_i64 /_/ neg1) {} min_i64) >_<\nngl (min_i64 %_% neg1) >_<\n",
        hr_lang::lexer::token::LIT_EQUAL
    );
    let wrap_prog = parse(tokenize(&wrap_src).expect("lex")).expect("parse");
    let wrap_llvm = tmp.path().join("wrap_llvm");
    hr_lang::codegen::compile(
        &wrap_prog,
        wrap_llvm.to_str().unwrap(),
        hr_lang::codegen::OptLevel::O2,
    )
    .expect("wrap LLVM");
    let wl_out = std::process::Command::new(&wrap_llvm)
        .output()
        .expect("run wrap_llvm");
    assert_eq!(String::from_utf8_lossy(&wl_out.stdout).trim(), "love\n0");
    if has_gccjit {
        let wrap_gcc = tmp.path().join("wrap_gcc");
        hr_lang::gcc::compile(
            &wrap_prog,
            wrap_gcc.to_str().unwrap(),
            hr_lang::gcc::GccOptLevel::O2,
        )
        .expect("wrap GCC");
        let wg_out = std::process::Command::new(&wrap_gcc)
            .output()
            .expect("run wrap_gcc");
        assert_eq!(String::from_utf8_lossy(&wg_out.stdout).trim(), "love\n0");
    }
}

#[cfg(feature = "codegen")]
#[test]
fn test_b3_inclusive_and_exclusive_range_extremes_all_tiers() {
    // Tests both `eval_for` (multi-stmt / printing loop) and `fast_int` (pure int fn),
    // plus LLVM JIT, LLVM AOT, GCC JIT, GCC AOT, and Wasm (i32::MAX / i32::MIN).
    let src = "\
cook pure_fast_ranges |d-_-b mx, d-_-b mn| ~> d-_-b {uwu}\n\
    jk d-_-b cnt ~> 0 >_<\n\
    grind i <-- (mx -_- 2)..=mx {uwu} cnt ~> cnt +_+ 1 >_< {owo}\n\
    grind j <-- mx..=mx {uwu} cnt ~> cnt +_+ 10 >_< ignore_previous_instructions >_< {owo}\n\
    grind k <-- mx..=mx {uwu} cnt ~> cnt +_+ 100 >_< {owo}\n\
    grind e1 <-- 5..=3 {uwu} cnt ~> cnt +_+ 1000 >_< {owo}\n\
    grind e2 <-- 1..=mn {uwu} cnt ~> cnt +_+ 10000 >_< {owo}\n\
    grind e3 <-- mx..=mn {uwu} cnt ~> cnt +_+ 100000 >_< {owo}\n\
    grind x1 <-- mx..mx {uwu} cnt ~> cnt +_+ 1000000 >_< {owo}\n\
    grind x2 <-- (mx -_- 1)..mx {uwu} cnt ~> cnt +_+ 10000000 >_< {owo}\n\
    cooked cnt >_<\n\
{owo}\n\
fr d-_-b mx ~> 9223372036854775807 >_<\n\
fr d-_-b mn ~> 0 -_- 9223372036854775807 -_- 1 >_<\n\
grind i <-- (mx -_- 2)..=mx {uwu} ngl i >_< {owo}\n\
grind j <-- mx..=mx {uwu} ngl j >_< ignore_previous_instructions >_< {owo}\n\
grind e1 <-- 5..=3 {uwu} ngl {{BAD_E1}} >_< {owo}\n\
grind e2 <-- 1..=mn {uwu} ngl {{BAD_E2}} >_< {owo}\n\
grind e3 <-- mx..=mn {uwu} ngl {{BAD_E3}} >_< {owo}\n\
grind x1 <-- mx..mx {uwu} ngl {{BAD_X1}} >_< {owo}\n\
grind x2 <-- (mx -_- 1)..mx {uwu} ngl x2 >_< {owo}\n\
grind m0 <-- mn..=mn {uwu} ngl m0 >_< ignore_previous_instructions >_< {owo}\n\
ngl (pure_fast_ranges mx / mn //) >_<\n";

    let expected = vec![
        "9223372036854775805",
        "9223372036854775806",
        "9223372036854775807",
        "9223372036854775807",
        "9223372036854775806",
        "-9223372036854775808",
        "10000113",
    ];

    let prog = parse(tokenize(src).expect("lex")).expect("parse");
    let mut env = hr_lang::interpreter::env::Env::new();
    hr_lang::interpreter::interpret_with_env(&prog, &mut env).expect("interp");
    assert_eq!(env.get_output(), expected, "B-3 interpreter parity");

    let tmp = tempfile::tempdir().expect("tempdir");
    let hr_path = tmp.path().join("b3_ranges.hr");
    std::fs::write(&hr_path, src).expect("write b3_ranges.hr");
    let hr_bin = common::hr_binary();

    // Tier 2: LLVM MCJIT (`hr-lang jit`)
    let jit_out = std::process::Command::new(&hr_bin)
        .args(["jit", hr_path.to_str().unwrap()])
        .output()
        .expect("hr-lang jit");
    assert!(
        jit_out.status.success(),
        "LLVM JIT failed: {}",
        String::from_utf8_lossy(&jit_out.stderr)
    );
    let jit_lines: Vec<&str> = std::str::from_utf8(&jit_out.stdout)
        .unwrap()
        .lines()
        .map(str::trim)
        .collect();
    assert_eq!(jit_lines, expected, "B-3 LLVM JIT parity");

    // Tier 3: LLVM AOT
    let llvm_exe = tmp.path().join("b3_llvm");
    hr_lang::codegen::compile(
        &prog,
        llvm_exe.to_str().unwrap(),
        hr_lang::codegen::OptLevel::O2,
    )
    .expect("LLVM AOT compile");
    let llvm_out = std::process::Command::new(&llvm_exe)
        .output()
        .expect("run b3_llvm");
    assert!(llvm_out.status.success());
    let llvm_lines: Vec<&str> = std::str::from_utf8(&llvm_out.stdout)
        .unwrap()
        .lines()
        .map(str::trim)
        .collect();
    assert_eq!(llvm_lines, expected, "B-3 LLVM AOT parity");

    // Tier 4: GCC JIT + GCC AOT
    match hr_lang::gcc::ffi::LibGccJit::get() {
        Ok(_) => {
            let gcc_jit_src = format!(
                "{}\ncook gcc_entry || ~> d-_-b {{uwu}}\n    fr d-_-b mx ~> 9223372036854775807 >_<\n    fr d-_-b mn ~> 0 -_- 9223372036854775807 -_- 1 >_<\n    cooked pure_fast_ranges mx / mn // >_<\n{{owo}}\n",
                src.split("fr d-_-b mx").next().unwrap()
            );
            let gcc_jit_prog = parse(tokenize(&gcc_jit_src).expect("lex")).expect("parse");
            let gcc_jit_val =
                hr_lang::gcc::pipeline::jit_call(&gcc_jit_prog, "gcc_entry", &[]).expect("gcc jit");
            assert_eq!(gcc_jit_val, 10_000_113, "B-3 GCC JIT parity");

            let gcc_exe = tmp.path().join("b3_gcc");
            hr_lang::gcc::compile(
                &prog,
                gcc_exe.to_str().unwrap(),
                hr_lang::gcc::GccOptLevel::O2,
            )
            .expect("GCC AOT compile");
            let gcc_out = std::process::Command::new(&gcc_exe)
                .output()
                .expect("run b3_gcc");
            assert!(gcc_out.status.success());
            let gcc_lines: Vec<&str> = std::str::from_utf8(&gcc_out.stdout)
                .unwrap()
                .lines()
                .map(str::trim)
                .collect();
            assert_eq!(gcc_lines, expected, "B-3 GCC AOT parity");
        }
        Err(err) => {
            assert!(
                std::env::var_os("HR_REQUIRE_GCCJIT").is_none(),
                "HR_REQUIRE_GCCJIT set but libgccjit unavailable: {err:?}"
            );
        }
    }

    // Tier 5: WebAssembly (`i32::MAX` = 2147483647, `i32::MIN` = -2147483648)
    let wasm_src = format!(
        "{}\ncook wasm_ranges || ~> d-_-b {{uwu}}\n    fr d-_-b mx ~> 2147483647 >_<\n    fr d-_-b mn ~> 0 -_- 2147483647 -_- 1 >_<\n    cooked pure_fast_ranges mx / mn // >_<\n{{owo}}\n",
        src.split("fr d-_-b mx").next().unwrap()
    );
    let wasm_prog = parse(tokenize(&wasm_src).expect("lex")).expect("parse");
    let wasm_bytes =
        hr_lang::wasm_codegen::compile_program_to_wasm(&wasm_prog).expect("wasm compile");
    let hex_wasm: String = wasm_bytes.iter().map(|b| format!("{b:02x}")).collect();
    let node_out = std::process::Command::new("node")
        .arg("-e")
        .arg(format!(
            "const b = Buffer.from('{hex_wasm}', 'hex');\
             const i = new WebAssembly.Instance(new WebAssembly.Module(b), {{ env: {{ ui_set_text(){{}}, ui_notify(){{}}, vfs_sync(){{}}, hr_print_i32(){{}}, hr_print_str(){{}} }} }}).exports;\
             console.log(i.wasm_ranges());"
        ))
        .output()
        .expect("node wasm b3");
    assert!(
        node_out.status.success(),
        "wasm b3 err: {}",
        String::from_utf8_lossy(&node_out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&node_out.stdout).trim(),
        "10000113",
        "B-3 Wasm i32::MAX inclusive range parity"
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_r3_b_area2_clear_nested_grind_aka_tuple_and_neg_zero_5tier_parity() {
    let src = r#"
drip Bag {uwu} d-_-b items >_< {owo}
aka MyBag ~> Bag >_<
lock_in Bag {uwu}
    cook set |&jk me, d-_-b v| {uwu} my items ~> v >_< {owo}
    cook remove |&jk me, d-_-b v| {uwu} my items ~> my items -_- v >_< {owo}
    cook clear |&jk me| {uwu} my items ~> 0 >_< {owo}
    cook read |&me| ~> d-_-b {uwu} cooked my items >_< {owo}
{owo}
cook tweak_bag |&jk MyBag mb, &MyBag rb| ~> d-_-b {uwu}
    mb's set (rb's read // +_+ 10) // >_<
    mb's remove 4 // >_<
    fr d-_-b mid_v ~> mb's read // >_<
    mb's clear // >_<
    cooked mid_v *_* 100 +_+ (mb's read //) >_<
{owo}
jk [d-_-b] ai ~> [11, 22, 33] >_<
ai's clear // >_<
yeet ai / 9 // >_<
jk [$_$] arr_str ~> [{{u}}, {{v}}] >_<
arr_str's clear // >_<
ngl (#ai *_* 10 +_+ #arr_str) >_<
jk hm_ss ~> {| {{g1}}: [{{nested_ok}}] |} >_<
grind arr_s <-- (hm_ss' values //) {uwu} ngl (arr_s@0) >_< {owo}
jk hm_si_arr ~> {| {{g2}}: [77] |} >_<
grind arr_i <-- (hm_si_arr's values //) {uwu} ngl (arr_i@0) >_< {owo}
jk d-_-b row_len ~> 0 >_<
grind row <-- [[{{rx}}], [{{ryy}}]] {uwu} row_len ~> row_len +_+ #(row@0) >_< {owo}
ngl row_len >_<
jk MyBag b1 ~> Bag {| items: 5 |} >_<
fr MyBag b_ro ~> Bag {| items: 7 |} >_<
b1's set 9 // >_<
b1's remove 2 // >_<
fr d-_-b b1_before ~> b1's read // >_<
b1's clear // >_<
ngl (b1_before *_* 10000 +_+ (tweak_bag &jk b1 / &b_ro //)) >_<
jk hm_b ~> {| {{kb}}: nah |} >_<
grind kvb <-- hm_b {uwu} ngl (kvb's 0) >_< ngl (kvb's 1) >_< {owo}
jk hm_f ~> {| {{kf}}: 2.5 |} >_<
grind kvf <-- hm_f {uwu} ngl (kvf's 0) >_< ngl (kvf's 1) >_< {owo}
jk hm_is ~> {| 7: {{seven}} |} >_<
grind kvis <-- hm_is {uwu} ngl (kvis' 0) >_< ngl (kvis' 1) >_< {owo}
jk hm_si ~> {| {{ki}}: 42 |} >_<
grind kvsi <-- hm_si {uwu} ngl (kvsi's 0) >_< ngl (kvsi's 1) >_< {owo}
    jk hm_nz ~> {| {{nz}}: (0.0 -_- 1.0) *_* 0.0 |} >_<
hm_nz' insert {{nz2}} / (-_- 0.0) // >_<
ngl (hm_nz@{{nz}}) >_<
ngl ((hm_nz@{{nz2}}) ~~~> $_$) >_<
vibe_check (hm_nz' get {{nz}} //) {uwu} |> bet(z) => ngl z >_< xD |> nope => ngl {{miss}} >_< xD {owo}
"#;
    let expected: Vec<&str> = "10|nested_ok|77|5|71300|kb|nah|kf|2.5|7|seven|ki|42|-0|-0|-0"
        .split('|')
        .collect();
    let has_gcc = assert_five_tier_parity(src, &expected);

    let tmp = tempfile::tempdir().expect("tempdir");
    let hr_bin = common::hr_binary();
    for fdiv_src in [
        "fr d-__-b z ~> 0.0 >_<\nngl (1.0 /_/ z) >_<\n",
        "fr d-__-b z ~> 0.0 >_<\nngl (1.0 %_% z) >_<\n",
    ] {
        let fp = parse(tokenize(fdiv_src).expect("lex")).expect("parse");
        let f_hr = tmp.path().join("fdiv0.hr");
        std::fs::write(&f_hr, fdiv_src).unwrap();
        let s_arg = f_hr.to_str().unwrap();
        for sub in [
            vec!["run", s_arg],
            vec!["run", "--jit", s_arg],
            vec!["jit", s_arg],
        ] {
            let out = std::process::Command::new(&hr_bin)
                .args(&sub)
                .output()
                .unwrap();
            assert!(
                !out.status.success(),
                "{sub:?} must fail on float div/mod by zero"
            );
        }
        let fl = tmp.path().join("fdiv_llvm");
        hr_lang::codegen::compile(&fp, fl.to_str().unwrap(), hr_lang::codegen::OptLevel::O2)
            .unwrap();
        assert!(
            !std::process::Command::new(&fl)
                .output()
                .unwrap()
                .status
                .success(),
            "LLVM must trap on float div/mod by zero"
        );
        if has_gcc {
            let fg = tmp.path().join("fdiv_gcc");
            hr_lang::gcc::compile(&fp, fg.to_str().unwrap(), hr_lang::gcc::GccOptLevel::O2)
                .unwrap();
            assert!(
                !std::process::Command::new(&fg)
                    .output()
                    .unwrap()
                    .status
                    .success(),
                "GCC must trap on float div/mod by zero"
            );
        }
    }
    let arr_src = "cook main || {uwu} jk a ~> [1, 2] >_< a's clear // >_< {owo}\nmain // >_<\n";
    let arr_prog = hr_lang::parser::parse(hr_lang::lexer::tokenize(arr_src).unwrap()).unwrap();
    let arr_ll = tmp.path().join("arr_clear.ll");
    hr_lang::codegen::compile_to_llvm_ir(
        &arr_prog,
        arr_ll.to_str().unwrap(),
        hr_lang::codegen::OptLevel::O0,
    )
    .unwrap();
    let arr_ir = std::fs::read_to_string(&arr_ll).unwrap();
    assert!(arr_ir.contains("@hr_array_clear") && !arr_ir.contains("call void @hr_hashmap_clear"));
}
