use super::*;

#[test]
fn bind_and_get() {
    let mut engine = HrEngine::new();
    engine.bind("x", 42i64);
    let val: i64 = engine.get("x").unwrap();
    assert_eq!(val, 42);
}

#[test]
fn bind_string_and_get() {
    let mut engine = HrEngine::new();
    engine.bind("name", "Alice");
    let val: String = engine.get("name").unwrap();
    assert_eq!(val, "Alice");
}

#[test]
fn bind_bool_and_get() {
    let mut engine = HrEngine::new();
    engine.bind("flag", true);
    let val: bool = engine.get("flag").unwrap();
    assert!(val);
}

#[test]
fn simple_hr_program() {
    let mut engine = HrEngine::new();
    // `jk x ~> 10 >_<` is HR-Lang for `let x = 10;`
    let result: i64 = engine.run_and_get("jk x ~> 10 >_<", "x").unwrap();
    assert_eq!(result, 10);
}

#[test]
fn output_capture() {
    let mut engine = HrEngine::new();
    // `ngl` is HR-Lang's print statement
    engine.run("ngl 42 >_<").unwrap();
    let output = engine.output();
    assert_eq!(output, &["42"]);
}

#[test]
fn bind_mut_allows_mutation() {
    let mut engine = HrEngine::new();
    engine.bind_mut("counter", 0i64);
    // HR-Lang assignment: `counter ~> 5 >_<` reassigns counter
    engine.run("counter ~> 5 >_<").unwrap();
    let val: i64 = engine.get("counter").unwrap();
    assert_eq!(val, 5);
}

#[test]
fn error_on_invalid_source() {
    let mut engine = HrEngine::new();
    let result = engine.run("this is not valid HR-Lang @#$%");
    assert!(result.is_err());
}

#[test]
fn error_on_missing_variable() {
    let engine = HrEngine::new();
    let result = engine.get_raw("nonexistent");
    assert!(result.is_err());
    assert!(result.unwrap_err().message.contains("not found"));
}

#[test]
fn multiple_runs_accumulate_state() {
    let mut engine = HrEngine::new();
    engine.run("jk a ~> 1 >_<").unwrap();
    engine.run("jk b ~> 2 >_<").unwrap();
    let a: i64 = engine.get("a").unwrap();
    let b: i64 = engine.get("b").unwrap();
    assert_eq!(a, 1);
    assert_eq!(b, 2);
}

#[test]
fn reset_clears_state() {
    let mut engine = HrEngine::new();
    engine.bind("x", 1i64);
    engine.reset();
    assert!(engine.get_raw("x").is_err());
}

#[test]
fn default_creates_fresh_engine() {
    let engine = HrEngine::default();
    assert!(engine.output().is_empty());
}

#[test]
fn chained_binds() {
    let mut engine = HrEngine::new();
    engine.bind("a", 1i64).bind("b", 2i64).bind("c", 3i64);
    assert_eq!(engine.get::<i64>("a").unwrap(), 1);
    assert_eq!(engine.get::<i64>("b").unwrap(), 2);
    assert_eq!(engine.get::<i64>("c").unwrap(), 3);
}

#[test]
fn register_fn_called_from_hr() {
    let mut engine = HrEngine::new();
    engine.register_fn("double", |args: &[HrValue]| {
        let n = i64::from_hr(args[0].clone())?;
        Ok((n * 2).into_hr())
    });
    let result: i64 = engine
        .run_and_get("jk result ~> double 21 // >_<", "result")
        .unwrap();
    assert_eq!(result, 42);
}

#[test]
fn register_fn_multiple_args() {
    let mut engine = HrEngine::new();
    engine.register_fn("embed_add", |args: &[HrValue]| {
        let a = i64::from_hr(args[0].clone())?;
        let b = i64::from_hr(args[1].clone())?;
        Ok((a + b).into_hr())
    });
    let result: i64 = engine
        .run_and_get("jk result ~> embed_add 3 / 4 // >_<", "result")
        .unwrap();
    assert_eq!(result, 7);
}

#[test]
fn register_fn_string_ops() {
    let mut engine = HrEngine::new();
    engine.register_fn("shout", |args: &[HrValue]| {
        let s = String::from_hr(args[0].clone())?;
        Ok(s.to_uppercase().into_hr())
    });
    let result: String = engine
        .run_and_get("jk result ~> shout {{hello}} // >_<", "result")
        .unwrap();
    assert_eq!(result, "HELLO");
}

#[test]
fn register_fn_error_propagation() {
    let mut engine = HrEngine::new();
    engine.register_fn("boom", |_args: &[HrValue]| {
        Err(HrEmbedError::new("💣 intentional explosion"))
    });
    let result = engine.run("jk x ~> boom // >_<");
    assert!(result.is_err());
    assert!(result.unwrap_err().message.contains("explosion"));
}

#[test]
fn register_fn_with_bound_values() {
    let mut engine = HrEngine::new();
    engine.bind("base", 100i64);
    engine.register_fn("offset", |args: &[HrValue]| {
        let n = i64::from_hr(args[0].clone())?;
        Ok((n + 10).into_hr())
    });
    // Use the bound value and the registered fn together
    let result: i64 = engine
        .run_and_get("jk result ~> offset base // >_<", "result")
        .unwrap();
    assert_eq!(result, 110);
}

#[test]
fn isolated_engines_reset_cleanup_and_nested_call_arity_discovery() {
    // 1. Two HrEngine instances registering the same callback name never clobber each other
    let mut engine_a = HrEngine::new();
    let mut engine_b = HrEngine::new();
    engine_a.register_fn("calc_tag", |args: &[HrValue]| {
        let n = i64::from_hr(args[0].clone())?;
        Ok((n + 100).into_hr())
    });
    engine_b.register_fn("calc_tag", |args: &[HrValue]| {
        let n = i64::from_hr(args[0].clone())?;
        Ok((n * 10).into_hr())
    });
    assert_eq!(
        engine_a
            .run_and_get::<i64>("jk r ~> calc_tag 5 // >_<", "r")
            .expect("engine_a call"),
        105
    );
    assert_eq!(
        engine_b
            .run_and_get::<i64>("jk r ~> calc_tag 5 // >_<", "r")
            .expect("engine_b call"),
        50
    );
    assert!(
        !hr_lang::stdlib::rust_bridge::is_registered("calc_tag"),
        "Per-engine callbacks must not pollute the global rust_bridge"
    );

    // 2. reset() clears engine_a's callback without affecting engine_b or global rust_bridge
    engine_a.reset();
    assert!(
        engine_a.run("jk r ~> calc_tag 5 // >_<").is_err(),
        "reset() must remove registered engine callbacks"
    );
    assert_eq!(
        engine_b
            .run_and_get::<i64>("jk r ~> calc_tag 7 // >_<", "r")
            .expect("engine_b unaffected by engine_a.reset()"),
        70
    );
    hr_lang::stdlib::rust_bridge::register("global_compat_bridge_fn", |_args| Ok(Value::Int(999)));
    assert_eq!(
        engine_a
            .run_and_get::<i64>("jk g ~> global_compat_bridge_fn // >_<", "g")
            .expect("global rust_bridge remains compatible"),
        999
    );

    // 3. Call arity discovery inside Closure, IfExpr, StructLit, HashMapLit, and TemplateLit
    let mut engine_c = HrEngine::new();
    engine_c.register_fn("cb_pair", |args: &[HrValue]| {
        let a = i64::from_hr(args[0].clone())?;
        let b = i64::from_hr(args[1].clone())?;
        Ok((a + b).into_hr())
    });
    let closure_res: Vec<HrValue> = engine_c
        .run_and_get(
            "jk mapped ~> [10, 20]'s map (\\~/ |d-_-b x| => cb_pair x / 22 // /~\\) // >_<",
            "mapped",
        )
        .expect("callback inside closure must typecheck and execute");
    assert_eq!(closure_res, vec![HrValue::Int(32), HrValue::Int(42)]);

    let if_res: i64 = engine_c
        .run_and_get(
            "jk picked ~> vibe love {uwu} cb_pair 19 / 23 // >_< {owo} mid {uwu} 0 >_< {owo} >_<",
            "picked",
        )
        .expect("callback inside IfExpr must typecheck and execute");
    assert_eq!(if_res, 42);

    let interp_res: String = engine_c
        .run_and_get("jk msg ~> {{{sum={{cb_pair 3 / 4 //}}!}}} >_<", "msg")
        .expect("callback inside TemplateLit must typecheck and execute");
    assert_eq!(interp_res, "sum=7!");
}

#[test]
fn static_type_and_consent_errors_rejected_in_run_and_jit() {
    let mut engine = HrEngine::new();
    assert!(
        engine.run("fr d-_-b wrong ~> {{not_an_int}} >_<").is_err(),
        "HrEngine::run must reject static type mismatches"
    );
    assert!(
        engine
            .run("fr $_$ s1 ~> {{secret}} >_<\nfr $_$ s2 ~> s1 >_<\nngl s1 >_<")
            .is_err(),
        "HrEngine::run must reject use-after-move consent violations"
    );
    engine.bind("locked_val", 10i64);
    assert!(
        engine.run("locked_val ~> 99 >_<").is_err(),
        "HrEngine::run must statically reject mutating immutable bound vars"
    );
    #[cfg(feature = "codegen")]
    {
        assert!(
            engine
                .run_jit("fr d-_-b wrong ~> {{not_an_int}} >_<")
                .is_err(),
            "HrEngine::run_jit must reject static type mismatches"
        );
    }
}

// ── JIT mode tests ──────────────────────────────────────────

#[cfg(feature = "codegen")]
mod jit_tests {
    use super::*;

    #[test]
    fn jit_simple_program() {
        let mut engine = HrEngine::new();
        // Simple JIT execution — ngl prints to stdout, returns exit code 0
        let exit_code = engine.run_jit("ngl 42 >_<").unwrap();
        assert_eq!(exit_code, 0);
    }

    #[test]
    fn jit_arithmetic() {
        let mut engine = HrEngine::new();
        let exit_code = engine.run_jit("jk x ~> 10 +_+ 32 >_< ngl x >_<").unwrap();
        assert_eq!(exit_code, 0);
    }

    #[test]
    fn jit_register_fn_called() {
        let mut engine = HrEngine::new();
        engine.register_fn("jit_triple", |args: &[HrValue]| {
            let n = i64::from_hr(args[0].clone())?;
            Ok((n * 3).into_hr())
        });
        let exit_code = engine
            .run_jit("jk result ~> jit_triple 14 // >_<\nngl result >_<")
            .unwrap();
        assert_eq!(exit_code, 0);
    }

    #[test]
    fn jit_register_fn_string_result() {
        let mut engine = HrEngine::new();
        engine.register_fn("jit_greet", |args: &[HrValue]| {
            let name = String::from_hr(args[0].clone())?;
            Ok(format!("Hello, {name}!").into_hr())
        });
        let exit_code = engine
            .run_jit("jk msg ~> jit_greet {{World}} // >_<\nngl msg >_<")
            .unwrap();
        assert_eq!(exit_code, 0);
    }

    #[test]
    fn jit_register_fn_multi_args() {
        let mut engine = HrEngine::new();
        engine.register_fn("jit_add_two", |args: &[HrValue]| {
            let a = i64::from_hr(args[0].clone())?;
            let b = i64::from_hr(args[1].clone())?;
            Ok((a + b).into_hr())
        });
        let exit_code = engine
            .run_jit("jk result ~> jit_add_two 20 / 22 // >_<\nngl result >_<")
            .unwrap();
        assert_eq!(exit_code, 0);
    }

    #[test]
    fn jit_same_fn_works_in_both_modes() {
        let mut engine = HrEngine::new();
        engine.register_fn("dual_mode_fn", |args: &[HrValue]| {
            let n = i64::from_hr(args[0].clone())?;
            Ok((n * 10).into_hr())
        });

        // Test interpreter mode
        let interp_result: i64 = engine
            .run_and_get("jk result ~> dual_mode_fn 5 // >_<", "result")
            .unwrap();
        assert_eq!(interp_result, 50);

        // Test JIT mode — same function, different execution path
        let exit_code = engine
            .run_jit("jk x ~> dual_mode_fn 5 // >_<\nngl x >_<")
            .unwrap();
        assert_eq!(exit_code, 0);
    }

    #[test]
    fn jit_register_fn_with_jailbreak() {
        // Explicit jailbreak FFI blocks work alongside auto-registered functions.
        let mut engine = HrEngine::new();
        engine.register_fn("bc_double", |args: &[HrValue]| {
            let n = i64::from_hr(args[0].clone())?;
            Ok((n * 2).into_hr())
        });
        let exit_code = engine
                .run_jit(
                    "jailbreak {{rust}} {uwu}\n    cook bc_double |d-_-b n| ~> d-_-b >_<\n{owo}\njk result ~> bc_double 21 // >_<\nngl result >_<",
                )
                .unwrap();
        assert_eq!(exit_code, 0);
    }
}
