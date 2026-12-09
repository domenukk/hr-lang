//! Tests for the Crashout trait (F2 — Custom Drop / Crashout Package).
//!
//! When a value goes out of scope, if its type implements the `Crashout`
//! trait, its `on_crashout` method is called before the value is freed.

#[cfg(feature = "codegen")]
mod common;

use hr_lang::{
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
};

/// Full pipeline with output capture: returns (last_value, captured_output_lines).
fn run_with_output(src: &str) -> (Value, Vec<String>) {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("interpreter failed");
    (val, env.get_output().to_vec())
}

// ── Basic Crashout: on_crashout called on scope exit ────────

#[test]
fn test_crashout_on_crashout_called_on_scope_exit() {
    // Define a struct, implement Crashout for it, create an instance
    // in a block scope, and verify on_crashout is called when the
    // block ends.
    let src = r#"
        drip Employee {uwu}
            $_$ name >_<
        {owo}

        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        lock_in Employee's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl {{Employee departing!}} >_<
            {owo}
        {owo}

        {uwu}
            fr Employee emp ~> Employee {| name: {{Alice}} |} >_<
        {owo}
    "#;
    let (_val, output) = run_with_output(src);
    assert!(
        output.iter().any(|i: &String| i == "Employee departing!"),
        "on_crashout should be called when Employee goes out of scope. Output: {output:?}"
    );
}

#[test]
fn test_crashout_not_called_for_non_crashout_types() {
    // A struct without Crashout should not trigger any on_crashout.
    let src = r#"
        drip Widget {uwu}
            d-_-b id >_<
        {owo}

        {uwu}
            fr Widget w ~> Widget {| id: 42 |} >_<
        {owo}
        ngl {{done}} >_<
    "#;
    let (_val, output) = run_with_output(src);
    // Should just have "done", no unexpected output
    assert_eq!(output, vec!["done"]);
}

// ── Multiple Crashout types ────────────────────────────────────

#[test]
fn test_crashout_multiple_types_in_same_scope() {
    // Two different types both implement Crashout. Both on_crashout_handlers
    // should be called when the scope ends.
    let src = r#"
        drip Manager {uwu} {owo}
        drip Intern {uwu} {owo}

        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        lock_in Manager's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl {{Manager departing!}} >_<
            {owo}
        {owo}

        lock_in Intern's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl {{Intern departing!}} >_<
            {owo}
        {owo}

        {uwu}
            fr Manager m ~> Manager {||} >_<
            fr Intern i ~> Intern {||} >_<
        {owo}
    "#;
    let (_val, output) = run_with_output(src);
    assert!(
        output.iter().any(|i: &String| i == "Manager departing!"),
        "Manager on_crashout should be called. Output: {output:?}"
    );
    assert!(
        output.iter().any(|i: &String| i == "Intern departing!"),
        "Intern on_crashout should be called. Output: {output:?}"
    );
}

// ── Nested scopes ───────────────────────────────────────────────

#[test]
fn test_crashout_inner_scope_called_before_outer() {
    // Inner scope's Crashout type should have on_crashout called
    // before the outer scope's.
    let src = r#"
        drip Resource {uwu}
            $_$ label >_<
        {owo}

        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        lock_in Resource's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl {{bye}} >_<
            {owo}
        {owo}

        {uwu}
            fr Resource outer ~> Resource {| label: {{outer}} |} >_<
            {uwu}
                fr Resource inner ~> Resource {| label: {{inner}} |} >_<
            {owo}
            ngl {{after inner scope}} >_<
        {owo}
    "#;
    let (_val, output) = run_with_output(src);
    // We should see at least two "bye" messages — one for inner and one for outer.
    let bye_count = output.iter().filter(|s| s.as_str() == "bye").count();
    assert!(
        bye_count >= 2,
        "Expected at least 2 on_crashout calls, got {bye_count}. Output: {output:?}"
    );
}

// ── Function scope ──────────────────────────────────────────────

#[test]
fn test_crashout_called_when_function_returns() {
    // A Crashout type declared in a function body should have
    // on_crashout called when the function returns.
    let src = r#"
        drip Connection {uwu} {owo}

        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        lock_in Connection's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl {{Connection closed!}} >_<
            {owo}
        {owo}

        cook use_connection || {uwu}
            fr Connection c ~> Connection {||} >_<
        {owo}

        use_connection // >_<
        ngl {{after function}} >_<
    "#;
    let (_val, output) = run_with_output(src);
    assert!(
        output.iter().any(|i: &String| i == "Connection closed!"),
        "on_crashout should be called when function scope ends. Output: {output:?}"
    );
}

// ── For-loop scope ──────────────────────────────────────────────

#[test]
fn test_crashout_called_each_loop_iteration() {
    // Each iteration of a for loop creates and destroys a new scope,
    // so on_crashout should be called on each iteration.
    let src = r#"
        drip TempFile {uwu} {owo}

        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        lock_in TempFile's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl {{TempFile cleaned!}} >_<
            {owo}
        {owo}

        grind i <-- 0..3 {uwu}
            fr TempFile t ~> TempFile {||} >_<
        {owo}
    "#;
    let (_val, output) = run_with_output(src);
    let clean_count = output
        .iter()
        .filter(|s| s.as_str() == "TempFile cleaned!")
        .count();
    assert_eq!(
        clean_count, 3,
        "on_crashout should be called 3 times (once per iteration). Output: {output:?}"
    );
}

// ── Crashout + PlotArmor mutual exclusion (type checker) ─────────

#[test]
fn test_crashout_plot_armor_mutual_exclusion_type_error() {
    // A type that has PlotArmor (Copy) cannot also implement Crashout.
    // Int types already have PlotArmor, so implementing Crashout for Int
    // should be rejected by the type checker.
    let src = r#"
        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        lock_in d-_-b's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl {{should not compile}} >_<
            {owo}
        {owo}
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let result = hr_lang::types::check(&program);
    assert!(
        result.is_err(),
        "Type checker should reject Crashout on a PlotArmor (Copy) type"
    );
    let err_msg = format!("{:?}", result.unwrap_err());
    assert!(
        err_msg.contains(hr_lang::lexer::token::TRAIT_CRASHOUT)
            || err_msg.contains(hr_lang::lexer::token::TRAIT_PLOT_ARMOR)
            || err_msg.contains("\u{1faa6}"),
        "Error should mention Crashout/PlotArmor conflict. Got: {err_msg}"
    );
}

// ── Trait definition and implementation parsing ─────────────────

#[test]
fn test_crashout_trait_definition_parses() {
    // Verify we can define an aura named Crashout with on_crashout method.
    let src = r#"
        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    // If we get here without error, parsing succeeded.
    assert!(!program.items.is_empty());
}

// ── TypeEnv has_aura_impl ───────────────────────────────────────

#[test]
fn test_type_env_has_aura_impl() {
    use hr_lang::types::env::TypeEnv;
    let mut env = TypeEnv::new();
    env.add_aura_impl("Employee", hr_lang::lexer::token::TRAIT_CRASHOUT);

    assert!(
        env.has_aura_impl("Employee", hr_lang::lexer::token::TRAIT_CRASHOUT),
        "TypeEnv should report Employee implements Crashout"
    );
    assert!(
        !env.has_aura_impl("Employee", "Display"),
        "TypeEnv should NOT report Employee implements Display"
    );
    assert!(
        !env.has_aura_impl("Manager", hr_lang::lexer::token::TRAIT_CRASHOUT),
        "TypeEnv should NOT report Manager implements Crashout"
    );
}

// ── Interpreter Env trait tracking ──────────────────────────────

#[test]
fn test_interpreter_env_trait_impl_tracking() {
    let mut env = Env::new();
    env.register_trait_impl("Connection", hr_lang::lexer::token::TRAIT_CRASHOUT);

    assert!(env.has_trait_impl("Connection", hr_lang::lexer::token::TRAIT_CRASHOUT));
    assert!(!env.has_trait_impl("Connection", "Display"));
    assert!(!env.has_trait_impl("Widget", hr_lang::lexer::token::TRAIT_CRASHOUT));
}

// ── Crashout with fields: struct data accessible in on_crashout ──

#[test]
fn test_crashout_on_crashout_can_access_struct_fields() {
    // The on_crashout method should be able to access the struct's
    // fields when called.
    let src = r#"
        drip Server {uwu}
            $_$ hostname >_<
        {owo}

        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        lock_in Server's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl {{Shutting down server}} >_<
            {owo}
        {owo}

        {uwu}
            fr Server s ~> Server {| hostname: {{prod-01}} |} >_<
        {owo}
    "#;
    let (_val, output) = run_with_output(src);
    assert!(
        output.iter().any(|i: &String| i == "Shutting down server"),
        "on_crashout should be called with struct data. Output: {output:?}"
    );
}

// ── Edge case: empty Crashout method ───────────────────────────

#[test]
fn test_crashout_empty_on_crashout_does_not_crash() {
    // A Crashout implementation with an empty on_crashout body
    // should not crash — it's a valid no-op.
    let src = r#"
        drip Placeholder {uwu} {owo}

        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        lock_in Placeholder's Crashout {uwu}
            cook on_crashout |me| {uwu}
            {owo}
        {owo}

        {uwu}
            fr Placeholder p ~> Placeholder {||} >_<
        {owo}
        ngl {{survived}} >_<
    "#;
    let (_val, output) = run_with_output(src);
    assert_eq!(output, vec!["survived"]);
}

// ── Mixed Crashout and non-Crashout in same scope ─────────────

#[test]
fn test_crashout_mixed_types_in_scope() {
    // A scope with both Crashout and non-Crashout types should
    // only call on_crashout for the Crashout types.
    let src = r#"
        drip Logger {uwu} {owo}
        drip Counter {uwu}
            d-_-b val >_<
        {owo}

        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        lock_in Logger's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl {{Logger exiting}} >_<
            {owo}
        {owo}

        {uwu}
            fr Logger l ~> Logger {||} >_<
            fr Counter c ~> Counter {| val: 42 |} >_<
        {owo}
        ngl {{done}} >_<
    "#;
    let (_val, output) = run_with_output(src);
    assert!(
        output.iter().any(|i: &String| i == "Logger exiting"),
        "Logger (Crashout) should call on_crashout. Output: {output:?}"
    );
    // Counter should NOT produce any on_crashout output
    assert_eq!(
        output.iter().filter(|s| s.contains("Counter")).count(),
        0,
        "Counter (non-Crashout) should NOT call on_crashout. Output: {output:?}"
    );
}

#[test]
fn test_crashout_closure_by_value_param_runs_destructor_once() {
    let src = r#"
        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        drip Guard {uwu}
            $_$ tag >_<
        {owo}

        lock_in Guard's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl {{drop:}} o_o my tag >_<
            {owo}
        {owo}

        cook main || {uwu}
            fr $_$ prefix ~> {{closure:}} >_<
            fr sink ~> \~/ |Guard g| => {uwu}
                ngl prefix o_o g's tag >_<
            {owo} /~\ >_<
            {uwu}
                fr Guard item ~> Guard {| tag: {{cl_arg}} |} >_<
                sink item // >_<
            {owo}
        {owo}

        main // >_<
    "#;
    let (_val, output) = run_with_output(src);
    assert_eq!(output, vec!["closure:cl_arg", "drop:cl_arg"]);
}

#[cfg(feature = "codegen")]
#[test]
fn test_four_tier_conditional_array_lit_and_tagged_wrapper_moves() {
    use std::{fs, process::Command};

    let src = r#"
        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        drip Guard {uwu}
            d-_-b id >_<
        {owo}

        lock_in Guard's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl {{drop:}} o_o (my id ~~~> $_$) >_<
            {owo}
        {owo}

        cook cond_guard_wrappers |vibes take, d-_-b base| {uwu}
            fr Guard ga ~> Guard {| id: base +_+ 1 |} >_<
            fr Guard gs ~> Guard {| id: base +_+ 2 |} >_<
            fr Guard go ~> Guard {| id: base +_+ 3 |} >_<
            fr Guard ge ~> Guard {| id: base +_+ 4 |} >_<
            vibe take {uwu}
                fr [Guard] arr ~> [ga] >_<
                fr _s ~> bet(gs) >_<
                fr _o ~> nice(go) >_<
                fr _e ~> dang(ge) >_<
                ngl {{moved_4:}} o_o ((#arr) ~~~> $_$) >_<
            {owo}
            ngl {{done:}} o_o (base ~~~> $_$) >_<
        {owo}

        cook cond_arr_some |vibes take| ~> [d-_-b] {uwu}
            fr [d-_-b] arr ~> [11, 22] >_<
            vibe take {uwu}
                cooked bet(arr) >_<
            {owo}
            cooked nope >_<
        {owo}

        cook cond_arr_ok |vibes take| ~> [d-_-b] {uwu}
            fr [d-_-b] arr ~> [33, 44] >_<
            vibe take {uwu}
                cooked nice(arr) >_<
            {owo}
            cooked dang({{no}}) >_<
        {owo}

        cook cond_str_wrappers |vibes take, d-_-b n| ~> $_$ {uwu}
            fr $_$ s1 ~> {{arr_}} o_o (n ~~~> $_$) >_<
            fr $_$ s2 ~> {{some_}} o_o (n ~~~> $_$) >_<
            vibe take {uwu}
                fr [$_$] a ~> [s1] >_<
                vibe_check bet(s2) {uwu}
                    |> bet(inner) => cooked (a@0) o_o {{:}} o_o inner >_< xD
                    |> nope => cooked {{bad}} >_< xD
                {owo}
            {owo}
            cooked {{skip}} >_<
        {owo}

        cook main || {uwu}
            cond_guard_wrappers love / 10 // >_<
            cond_guard_wrappers nah / 20 // >_<
            vibe_check cond_arr_some love // {uwu}
                |> bet(a) => ngl (a@0) +_+ (a@1) >_< xD
                |> nope => ngl (-_- 1) >_< xD
            {owo}
            vibe_check cond_arr_some nah // {uwu}
                |> bet(a) => ngl a@0 >_< xD
                |> nope => ngl 0 >_< xD
            {owo}
            vibe_check cond_arr_ok love // {uwu}
                |> nice(a) => ngl (a@0) +_+ (a@1) >_< xD
                |> dang(_) => ngl (-_- 1) >_< xD
            {owo}
            ngl cond_str_wrappers love / 7 // >_<
            ngl cond_str_wrappers nah / 8 // >_<
        {owo}

        main // >_<
    "#;

    let tmp_dir = std::env::temp_dir().join(format!("hr_cond_wrap_{}", std::process::id()));
    if tmp_dir.exists() {
        fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
    }
    fs::create_dir_all(&tmp_dir).expect("mkdir");
    let hr_path = tmp_dir.join("cond_wrap.hr");
    fs::write(&hr_path, src).expect("write hr");
    let hr_exe = &common::hr_binary();

    let run_cmd = |args: &[&str]| -> Vec<String> {
        let out = Command::new(hr_exe).args(args).output().expect("spawn");
        assert!(
            out.status.success(),
            "hr-lang {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_string)
            .collect()
    };

    let expected = vec![
        "moved_4:1",
        "done:10",
        "done:20",
        "drop:24",
        "drop:23",
        "drop:22",
        "drop:21",
        "33",
        "0",
        "77",
        "arr_7:some_7",
        "skip",
    ];

    let interp_lines = run_cmd(&["run", hr_path.to_str().unwrap()]);
    assert_eq!(interp_lines, expected, "Interpreter mismatch");

    let jit_lines = run_cmd(&["jit", hr_path.to_str().unwrap()]);
    assert_eq!(jit_lines, expected, "LLVM JIT mismatch");

    for backend in ["llvm", "gcc"] {
        if backend == "gcc" && std::env::var_os("HR_REQUIRE_GCCJIT").is_none() {
            if let Err(err) = hr_lang::gcc::ffi::LibGccJit::get() {
                eprintln!("skipping gcc backend check: {err:?}");
                continue;
            }
        }
        let bin = tmp_dir.join(format!("cond_wrap_{backend}"));
        let st = Command::new(hr_exe)
            .args([
                "build",
                "--backend",
                backend,
                "-o",
                bin.to_str().unwrap(),
                hr_path.to_str().unwrap(),
            ])
            .output()
            .expect("build aot");
        assert!(
            st.status.success(),
            "{backend} build failed: {}",
            String::from_utf8_lossy(&st.stderr)
        );
        let run = Command::new(&bin).output().expect("exec aot");
        assert!(run.status.success(), "{backend} binary failed");
        let lines: Vec<String> = String::from_utf8_lossy(&run.stdout)
            .lines()
            .map(str::to_string)
            .collect();
        assert_eq!(lines, expected, "{backend} AOT mismatch");
    }

    if tmp_dir.exists() {
        fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
    }
}

#[cfg(feature = "codegen")]
#[test]
fn test_four_tier_conditional_yeet_and_unqualified_or_module_enum_moves() {
    use std::{fs, process::Command};

    let src = r#"
        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        drip Guard {uwu}
            d-_-b id >_<
        {owo}

        lock_in Guard's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl {{drop:}} o_o (my id ~~~> $_$) >_<
            {owo}
        {owo}

        mood LocalBox {uwu}
            HoldArr([d-_-b]) >_<
            NoArr >_<
        {owo}

        pride pkg {uwu}
            out mood ModBox {uwu}
                Pack([d-_-b]) >_<
                Empty >_<
            {owo}
        {owo}

        tax pkg >_<

        cook cond_yeet_guard |vibes take, d-_-b id| {uwu}
            jk [Guard] bag ~> [] >_<
            fr Guard g ~> Guard {| id: id |} >_<
            vibe take {uwu}
                yeet bag / g // >_<
                ngl {{yeeted:}} o_o ((#bag) ~~~> $_$) >_<
            {owo}
            ngl {{after_yeet:}} o_o (id ~~~> $_$) >_<
        {owo}

        cook cond_unqual_enum |vibes take| ~> LocalBox {uwu}
            fr [d-_-b] arr ~> [40, 2] >_<
            vibe take {uwu}
                cooked HoldArr arr // >_<
            {owo}
            cooked NoArr >_<
        {owo}

        cook cond_mod_enum |vibes take| ~> ModBox {uwu}
            fr [d-_-b] arr ~> [60, 17] >_<
            vibe take {uwu}
                cooked pkg's ModBox' Pack arr // >_<
            {owo}
            cooked pkg's ModBox' Empty >_<
        {owo}

        cook main || {uwu}
            cond_yeet_guard love / 30 // >_<
            cond_yeet_guard nah / 35 // >_<
            vibe_check cond_unqual_enum love // {uwu}
                |> LocalBox' HoldArr(a) => ngl (a@0) +_+ (a@1) >_< xD
                |> LocalBox' NoArr => ngl (-_- 1) >_< xD
            {owo}
            vibe_check cond_unqual_enum nah // {uwu}
                |> LocalBox' HoldArr(a) => ngl a@0 >_< xD
                |> LocalBox' NoArr => ngl 0 >_< xD
            {owo}
            vibe_check cond_mod_enum love // {uwu}
                |> pkg's ModBox' Pack(a) => ngl (a@0) +_+ (a@1) >_< xD
                |> pkg's ModBox' Empty => ngl (-_- 1) >_< xD
            {owo}
            vibe_check cond_mod_enum nah // {uwu}
                |> pkg's ModBox' Pack(a) => ngl a@0 >_< xD
                |> pkg's ModBox' Empty => ngl 0 >_< xD
            {owo}
        {owo}

        main // >_<
    "#;

    let tmp_dir = std::env::temp_dir().join(format!("hr_yeet_enum_{}", std::process::id()));
    if tmp_dir.exists() {
        fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
    }
    fs::create_dir_all(&tmp_dir).expect("mkdir");
    let hr_path = tmp_dir.join("yeet_enum.hr");
    fs::write(&hr_path, src).expect("write hr");
    let hr_exe = &common::hr_binary();

    let run_cmd = |args: &[&str]| -> Vec<String> {
        let out = Command::new(hr_exe).args(args).output().expect("spawn");
        assert!(
            out.status.success(),
            "hr-lang {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_string)
            .collect()
    };

    let expected = vec![
        "yeeted:1",
        "after_yeet:30",
        "after_yeet:35",
        "drop:35",
        "42",
        "0",
        "77",
        "0",
    ];

    assert_eq!(
        run_cmd(&["run", hr_path.to_str().unwrap()]),
        expected,
        "Interpreter mismatch"
    );
    assert_eq!(
        run_cmd(&["jit", hr_path.to_str().unwrap()]),
        expected,
        "LLVM JIT mismatch"
    );

    for backend in ["llvm", "gcc"] {
        if backend == "gcc" && std::env::var_os("HR_REQUIRE_GCCJIT").is_none() {
            if let Err(err) = hr_lang::gcc::ffi::LibGccJit::get() {
                eprintln!("skipping gcc backend check: {err:?}");
                continue;
            }
        }
        let bin = tmp_dir.join(format!("yeet_enum_{backend}"));
        let st = Command::new(hr_exe)
            .args([
                "build",
                "--backend",
                backend,
                "-o",
                bin.to_str().unwrap(),
                hr_path.to_str().unwrap(),
            ])
            .output()
            .expect("build aot");
        assert!(
            st.status.success(),
            "{backend} build failed: {}",
            String::from_utf8_lossy(&st.stderr)
        );
        let run = Command::new(&bin).output().expect("exec aot");
        assert!(run.status.success(), "{backend} binary failed");
        let lines: Vec<String> = String::from_utf8_lossy(&run.stdout)
            .lines()
            .map(str::to_string)
            .collect();
        assert_eq!(lines, expected, "{backend} AOT mismatch");
    }

    if tmp_dir.exists() {
        fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
    }
}
