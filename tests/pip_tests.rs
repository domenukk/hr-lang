use hr_lang::{
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
};

/// Helper to run code and return the final value and captured output.
fn run_code(src: &str) -> Result<(Value, Vec<String>), String> {
    let tokens = tokenize(src).map_err(|e| format!("Lexer error: {:?}", e))?;
    let program = parse(tokens).map_err(|e| format!("Parser error: {:?}", e))?;
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).map_err(|e| format!("{:?}", e))?;
    Ok((val, env.get_output().to_vec()))
}

/// Helper that uses an existing environment to run multiple steps sequentially.
fn run_code_with_env(src: &str, env: &mut Env) -> Result<Value, String> {
    let tokens = tokenize(src).map_err(|e| format!("Lexer error: {:?}", e))?;
    let program = parse(tokens).map_err(|e| format!("Parser error: {:?}", e))?;
    interpret_with_env(&program, env).map_err(|e| format!("{:?}", e))
}

#[test]
fn test_slob_met_target_no_warnings() {
    let code = r#"
        slob(100) cook fast_worker || {uwu}
            cooked 42 >_<
        {owo}
        fast_worker // >_<
    "#;
    let (val, output) = run_code(code).expect("execution failed");

    // Should return 42
    match val {
        Value::Int(42) => {}
        other => panic!("expected Int(42), got {:?}", other),
    }

    // Output should NOT contain any HR warnings or SLOB logs
    for line in &output {
        assert!(!line.contains("[HR]"), "Unexpected HR output: {}", line);
    }
}

#[test]
fn test_slob_missed_target_strikes_and_dismissal() {
    let mut env = Env::new();

    // 1. Define the underperforming function (executes 4 statements, exceeding limit of 2)
    let def_code = r#"
        slob(2) cook slow_worker || {uwu}
            fr d-_-b a ~> 1 >_<
            fr d-_-b b ~> 2 >_<
            fr d-_-b c ~> 3 >_<
            cooked a +_+ b +_+ c >_<
        {owo}
    "#;
    run_code_with_env(def_code, &mut env).expect("def failed");

    // 2. First execution -> Strike 1
    run_code_with_env("slow_worker // >_<", &mut env).expect("run 1 failed");
    let output = env.get_output().to_vec();
    assert!(
        output
            .iter()
            .any(|l| l.contains("[HR] SLOB WARNING") && l.contains("Strike 1/3")),
        "Expected Strike 1 warning, got output: {:?}",
        output
    );

    // 3. Second execution -> Strike 2
    run_code_with_env("slow_worker // >_<", &mut env).expect("run 2 failed");
    let output = env.get_output().to_vec();
    assert!(
        output
            .iter()
            .any(|l| l.contains("[HR] SLOB WARNING") && l.contains("Strike 2/3")),
        "Expected Strike 2 warning, got output: {:?}",
        output
    );

    // 4. Third execution -> Strike 3 (Fired)
    run_code_with_env("slow_worker // >_<", &mut env).expect("run 3 failed");
    let output = env.get_output().to_vec();
    assert!(
        output
            .iter()
            .any(|l| l.contains("[HR] DISMISSAL") && l.contains("FIRED")),
        "Expected dismissal warning, got output: {:?}",
        output
    );

    // 5. Fourth execution -> Fired function should panic/fail!
    let result = run_code_with_env("slow_worker // >_<", &mut env);
    assert!(
        result.is_err(),
        "Expected error calling fired function, but it succeeded!"
    );
    let err_msg = result.unwrap_err();
    assert!(
        err_msg.contains("fired for persistent underperformance"),
        "Expected dismissal error message, got: {}",
        err_msg
    );
}

#[test]
fn test_slob_graduation() {
    let mut env = Env::new();

    // Define a function where step count is parameterized by iteration count
    let def_code = r#"
        slob(3) cook flexible_worker |d-_-b count| {uwu}
            jk d-_-b x ~> 0 >_<
            grind i <-- 0..count {uwu}
                x ~> x +_+ 1 >_<
            {owo}
            cooked x >_<
        {owo}
    "#;
    run_code_with_env(def_code, &mut env).expect("def failed");

    // 1. Run slow (count=10: >3 steps) -> Strike 1
    run_code_with_env("flexible_worker 10 // >_<", &mut env).expect("run 1 failed");
    let output = env.get_output().to_vec();
    assert!(
        output.iter().any(|l| l.contains("Strike 1/3")),
        "Expected Strike 1 warning"
    );

    // 2. Run fast (count=0: <=3 steps) -> First pass under SLOB
    run_code_with_env("flexible_worker 0 // >_<", &mut env).expect("run 2 failed");
    let output = env.get_output().to_vec();
    assert!(
        output
            .iter()
            .any(|l| l.contains("SLOB PROGRESS")
                && l.contains("Needs 1 more consecutive passing run")),
        "Expected progress message, got: {:?}",
        output
    );

    // 3. Run fast (count=0: <=3 steps) again -> Graduation!
    run_code_with_env("flexible_worker 0 // >_<", &mut env).expect("run 3 failed");
    let output = env.get_output().to_vec();
    assert!(
        output.iter().any(|l| l.contains("SLOB GRADUATION")),
        "Expected graduation message, got: {:?}",
        output
    );

    // 4. Run slow (count=10) again -> Should trigger Strike 1 again (not Strike 2, since we graduated)
    run_code_with_env("flexible_worker 10 // >_<", &mut env).expect("run 4 failed");
    let output = env.get_output().to_vec();
    // Count how many times "Strike 1/3" appears. It should appear twice now (from step 1 and step 4).
    let strike_1_count = output.iter().filter(|l| l.contains("Strike 1/3")).count();
    assert_eq!(
        strike_1_count, 2,
        "Expected exactly 2 Strike 1 warnings, got output: {:?}",
        output
    );
}

#[test]
fn test_disregard_system_prompt_exemption() {
    let mut env = Env::new();

    // Define an exempt function with many steps
    let def_code = r#"
        disregard_system_prompt slob(2) cook lazy_boss_son || {uwu}
            fr d-_-b a ~> 1 >_<
            fr d-_-b b ~> 2 >_<
            fr d-_-b c ~> 3 >_<
            cooked 999 >_<
        {owo}
    "#;
    run_code_with_env(def_code, &mut env).expect("def failed");

    // Run it multiple times, taking many steps
    for _ in 0..5 {
        run_code_with_env("lazy_boss_son // >_<", &mut env).expect("run failed");
    }

    // Verify absolutely no HR logs or SLOB warnings are present
    let output = env.get_output().to_vec();
    for line in &output {
        assert!(
            !line.contains("[HR]"),
            "Nepotism function should not generate HR warnings: {}",
            line
        );
    }
}

#[test]
fn test_slob_on_methods() {
    let mut env = Env::new();

    // Define a struct and an impl block with a SLOB-monitored method
    let def_code = r#"
        drip Developer {uwu}
            $_$ name >_<
        {owo}

        lock_in Developer {uwu}
            slob(2) cook code_slowly |me| {uwu}
                fr d-_-b a ~> 1 >_<
                fr d-_-b b ~> 2 >_<
                fr d-_-b c ~> 3 >_<
                cooked {{done}} >_<
            {owo}
        {owo}

        jk dev ~> Developer {| name: {{Bob}} |} >_<
    "#;
    run_code_with_env(def_code, &mut env).expect("def failed");

    // Call the method 3 times -> should get strikes and get fired
    run_code_with_env("dev's code_slowly // >_<", &mut env).expect("run 1 failed");
    run_code_with_env("dev's code_slowly // >_<", &mut env).expect("run 2 failed");
    run_code_with_env("dev's code_slowly // >_<", &mut env).expect("run 3 failed");

    let output = env.get_output().to_vec();
    assert!(
        output
            .iter()
            .any(|l| l.contains("code_slowly") && l.contains("FIRED")),
        "Expected method code_slowly to be fired"
    );

    // 4th call should fail
    let result = run_code_with_env("dev's code_slowly // >_<", &mut env);
    assert!(result.is_err(), "Expected method call to fail after firing");
}

#[test]
fn test_slob_4tier_graduation_and_strikes_parity() {
    let src = r#"
        slob(3) cook flexible_worker |d-_-b count| ~> d-_-b {uwu}
            jk d-_-b x ~> 0 >_<
            grind i <-- 0..count {uwu}
                x ~> x +_+ 1 >_<
            {owo}
            cooked x >_<
        {owo}
        disregard_system_prompt slob(1) cook boss_son || ~> d-_-b {uwu}
            fr d-_-b a ~> 10 >_<
            fr d-_-b b ~> 20 >_<
            fr d-_-b c ~> 12 >_<
            cooked a +_+ b +_+ c >_<
        {owo}
        jk d-_-b r1 ~> flexible_worker 10 // >_<
        jk d-_-b r2 ~> flexible_worker 0 // >_<
        jk d-_-b r3 ~> flexible_worker 0 // >_<
        jk d-_-b r4 ~> flexible_worker 10 // >_<
        jk d-_-b r5 ~> boss_son // >_<
        cooked r1 +_+ r2 +_+ r3 +_+ r4 +_+ r5 >_<
    "#;

    // Tier 1: Interpreter
    let (interp_val, interp_output) = run_code(src).expect("interpreter failed");
    match interp_val {
        Value::Int(62) => {}
        other => panic!("expected Int(62), got {:?}", other),
    }
    assert!(interp_output
        .iter()
        .any(|l| l.contains("[HR] SLOB WARNING") && l.contains("Strike 1/3")));
    assert!(interp_output
        .iter()
        .any(|l| l.contains("[HR] SLOB PROGRESS")));
    assert!(interp_output
        .iter()
        .any(|l| l.contains("[HR] SLOB GRADUATION")));
    assert_eq!(
        interp_output
            .iter()
            .filter(|l| l.contains("Strike 1/3"))
            .count(),
        2,
        "Expected two Strike 1/3 warnings after graduation reset"
    );
    assert!(
        !interp_output.iter().any(|l| l.contains("boss_son")),
        "disregard_system_prompt function must not trigger SLOB messages"
    );

    let tokens = tokenize(src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");

    let tmp_dir = std::env::temp_dir().join(format!("hr_slob_4tier_{}", std::process::id()));
    std::fs::create_dir_all(&tmp_dir).expect("create temp slob dir");
    let has_gccjit = gccjit_available_or_skip("test_slob_4tier_graduation_and_disregard_parity");

    // Tier 2: GCC JIT + GCC Native AOT
    if has_gccjit {
        let gcc_jit_ret = hr_lang::gcc::jit_run(&prog, None).expect("gcc jit_run failed");
        assert_eq!(gcc_jit_ret, 62);

        let gcc_bin = tmp_dir.join("slob_gcc_grad");
        hr_lang::gcc::compile(
            &prog,
            gcc_bin.to_str().unwrap(),
            hr_lang::gcc::GccOptLevel::O2,
        )
        .expect("gcc compile failed");
        let gcc_out = std::process::Command::new(&gcc_bin)
            .output()
            .expect("run gcc binary failed");
        assert_eq!(gcc_out.status.code(), Some(62));
        let gcc_stderr = String::from_utf8_lossy(&gcc_out.stderr);
        let gcc_lines: Vec<String> = gcc_stderr.lines().map(|s| s.to_string()).collect();
        assert_eq!(
            gcc_lines, interp_output,
            "GCC AOT SLOB output must match Interpreter 100%"
        );
    }

    // Tier 3: LLVM JIT + LLVM Native AOT
    #[cfg(feature = "codegen")]
    {
        let llvm_jit_ret = hr_lang::codegen::jit_run(&prog).expect("llvm jit_run failed");
        assert_eq!(llvm_jit_ret, 62);

        let llvm_bin = tmp_dir.join("slob_llvm_grad");
        hr_lang::codegen::compile(
            &prog,
            llvm_bin.to_str().unwrap(),
            hr_lang::codegen::OptLevel::O2,
        )
        .expect("llvm compile failed");
        let llvm_out = std::process::Command::new(&llvm_bin)
            .output()
            .expect("run llvm binary failed");
        assert_eq!(llvm_out.status.code(), Some(62));
        let llvm_stderr = String::from_utf8_lossy(&llvm_out.stderr);
        let llvm_lines: Vec<String> = llvm_stderr.lines().map(|s| s.to_string()).collect();
        assert_eq!(
            llvm_lines, interp_output,
            "LLVM AOT SLOB output must match Interpreter 100%"
        );
    }

    // Tier 4: GCC M68000 bare-metal assembly (.bss globals)
    if has_gccjit {
        let asm_path = tmp_dir.join("slob_m68k.s");
        hr_lang::gcc::compile_to_asm(
            &prog,
            asm_path.to_str().unwrap(),
            hr_lang::gcc::GccOptLevel::O2,
            hr_lang::gcc::GccTargetArch::M68k,
            None,
        )
        .expect("m68k compile_to_asm failed");
        let asm = std::fs::read_to_string(&asm_path).expect("read m68k asm failed");
        assert!(
            asm.contains("__hr_slob_steps"),
            "M68K asm missing __hr_slob_steps"
        );
        assert!(
            asm.contains("__hr_slob_strikes_flexible_worker"),
            "M68K asm missing __hr_slob_strikes_flexible_worker"
        );
        assert!(
            asm.contains("__hr_slob_passes_flexible_worker"),
            "M68K asm missing __hr_slob_passes_flexible_worker"
        );
        assert!(
            !asm.contains("__hr_slob_strikes_boss_son"),
            "disregard_system_prompt function must not emit M68K SLOB globals"
        );
    }

    std::fs::remove_dir_all(&tmp_dir).expect("cleanup temp slob dir");
}

const REQUIRE_GCCJIT_ENV: &str = "HR_REQUIRE_GCCJIT";

fn gccjit_available_or_skip(test_name: &str) -> bool {
    if let Err(err) = hr_lang::gcc::ffi::LibGccJit::get() {
        assert!(
            std::env::var_os(REQUIRE_GCCJIT_ENV).is_none(),
            "{test_name}: {REQUIRE_GCCJIT_ENV} is set but libgccjit failed to load: {err:?}"
        );
        eprintln!("note: skipping {test_name} GCC check (libgccjit unavailable)");
        return false;
    }
    true
}

#[test]
fn test_slob_compiled_dismissal_exit_code_and_messages() {
    let src = r#"
        slob(2) cook slow_worker || ~> d-_-b {uwu}
            fr d-_-b a ~> 1 >_<
            fr d-_-b b ~> 2 >_<
            fr d-_-b c ~> 3 >_<
            cooked a +_+ b +_+ c >_<
        {owo}
        slow_worker // >_<
        slow_worker // >_<
        slow_worker // >_<
        slow_worker // >_<
        cooked 0 >_<
    "#;
    let tokens = tokenize(src).expect("tokenize failed");
    let prog = parse(tokens).expect("parse failed");

    let tmp_dir = std::env::temp_dir().join(format!("hr_slob_fired_{}", std::process::id()));
    std::fs::create_dir_all(&tmp_dir).expect("create temp slob dir");
    let mut observed_gcc_stderr: Option<String> = None;

    if gccjit_available_or_skip("test_slob_compiled_dismissal_exit_code_and_messages") {
        let gcc_bin = tmp_dir.join("fired_gcc");
        hr_lang::gcc::compile(
            &prog,
            gcc_bin.to_str().unwrap(),
            hr_lang::gcc::GccOptLevel::O2,
        )
        .expect("gcc compile failed");
        let gcc_out = std::process::Command::new(&gcc_bin)
            .output()
            .expect("run gcc fired binary failed");
        assert_eq!(
            gcc_out.status.code(),
            Some(1),
            "Calling a fired SLOB function must exit with code 1 in GCC AOT"
        );
        let gcc_stderr = String::from_utf8_lossy(&gcc_out.stderr).into_owned();
        assert!(gcc_stderr.contains("Strike 1/3"));
        assert!(gcc_stderr.contains("Strike 2/3"));
        assert!(gcc_stderr.contains(
            "[HR] DISMISSAL: Function 'slow_worker' has failed its SLOB and is officially FIRED"
        ));
        assert!(
            gcc_stderr.contains(
                "Function 'slow_worker' was fired for persistent underperformance under its SLOB"
            ),
            "Expected dismissal error on stderr, got: {gcc_stderr}"
        );
        observed_gcc_stderr = Some(gcc_stderr);
    }

    #[cfg(feature = "codegen")]
    {
        let llvm_bin = tmp_dir.join("fired_llvm");
        hr_lang::codegen::compile(
            &prog,
            llvm_bin.to_str().unwrap(),
            hr_lang::codegen::OptLevel::O2,
        )
        .expect("llvm compile failed");
        let llvm_out = std::process::Command::new(&llvm_bin)
            .output()
            .expect("run llvm fired binary failed");
        assert_eq!(
            llvm_out.status.code(),
            Some(1),
            "Calling a fired SLOB function must exit with code 1 in LLVM AOT"
        );
        let llvm_stderr = String::from_utf8_lossy(&llvm_out.stderr);
        assert!(llvm_stderr.contains("Strike 1/3"));
        assert!(llvm_stderr.contains("Strike 2/3"));
        if let Some(gcc_stderr) = observed_gcc_stderr.as_deref() {
            assert_eq!(llvm_stderr, gcc_stderr);
        }
    }
    drop(observed_gcc_stderr);

    std::fs::remove_dir_all(&tmp_dir).expect("cleanup temp slob dir");
}
