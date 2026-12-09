//! # HR-Lang Embed Demo
//!
//! Demonstrates all the ways to embed HR-Lang in Rust:
//! 1. **`HrEngine`** — Runtime embedding with value bridge and Rust FFI
//! 2. **`hr!{}`** — Compile-time validated, runtime executed HR programs
//! 3. **`hr_eval!{}`** — Inline HR expressions with type conversion
//! 4. **`hr_fn!{}`** — HR functions callable from Rust
//! 5. **`register_fn`** — Rust functions callable from HR

use hr_embed::{FromHr, HrEngine, HrValue, IntoHr};
use hr_macros::{hr, hr_eval, hr_fn};

fn main() {
    println!("═══════════════════════════════════════════════════");
    println!("  HR-Lang Rust Embedding Demo 🦀");
    println!("═══════════════════════════════════════════════════\n");

    demo_engine_basics();
    demo_register_fn();
    demo_bidirectional();
    demo_proc_macros();
}

/// Demonstrates the basic `HrEngine` API: bind, run, get.
fn demo_engine_basics() {
    println!("── 1. HrEngine Basics ──────────────────────────────\n");

    let mut engine = HrEngine::new();

    // Bind Rust values into HR scope
    engine
        .bind("company", "HR-Lang Corp")
        .bind("employee_count", 42i64)
        .bind("is_public", false);

    // Run HR code that uses the bound values
    let output = engine
        .run(
            r#"
            ngl company >_<
            jk emp_str ~> employee_count ~~~> $_$ >_<
            ngl {{Employees: }} o_o emp_str >_<
            jk total_salary ~> employee_count *_* 50000 >_<
            jk total_str ~> total_salary ~~~> $_$ >_<
            ngl {{Total payroll: $}} o_o total_str >_<
        "#,
        )
        .expect("HR execution failed");

    for line in &output {
        println!("  HR says: {line}");
    }

    // Extract values back to Rust
    let total: i64 = engine.get("total_salary").expect("missing total_salary");
    println!("  Rust got back: total_salary = {total}\n");
}

/// Demonstrates registering Rust functions callable from HR code.
fn demo_register_fn() {
    println!("── 2. Rust→HR Function Bridge ─────────────────────\n");

    let mut engine = HrEngine::new();

    // Register a Rust function that HR code can call
    engine.register_fn("rust_hash", |args: &[HrValue]| {
        let s = String::from_hr(args[0].clone())?;
        let hash = s
            .bytes()
            .fold(0i64, |acc, b| acc.wrapping_mul(31).wrapping_add(b as i64));
        Ok(hash.into_hr())
    });

    // Register a multi-arg Rust function
    engine.register_fn("rust_clamp", |args: &[HrValue]| {
        let val = i64::from_hr(args[0].clone())?;
        let min = i64::from_hr(args[1].clone())?;
        let max = i64::from_hr(args[2].clone())?;
        Ok(val.clamp(min, max).into_hr())
    });

    let output = engine
        .run(
            r#"
            jk hash ~> rust_hash {{hello world}} // >_<
            jk hash_str ~> hash ~~~> $_$ >_<
            ngl {{Hash of 'hello world': }} o_o hash_str >_<

            jk clamped ~> rust_clamp 150 / 0 / 100 // >_<
            jk clamped_str ~> clamped ~~~> $_$ >_<
            ngl {{Clamped 150 to [0,100]: }} o_o clamped_str >_<
        "#,
        )
        .expect("HR execution failed");

    for line in &output {
        println!("  HR says: {line}");
    }
    println!();
}

/// Demonstrates bidirectional data flow: Rust → HR → Rust.
fn demo_bidirectional() {
    println!("── 3. Bidirectional Data Flow ──────────────────────\n");

    let mut engine = HrEngine::new();

    // Pass an array from Rust to HR
    let salaries: Vec<i64> = vec![50000, 75000, 60000, 90000, 45000];
    engine.bind("salaries", salaries.into_hr());

    // HR code processes the data
    engine
        .run(
            r#"
            jk total ~> 0 >_<
            jk i ~> 0 >_<
            jk count ~> #salaries >_<
            doomscroll i <3 count {uwu}
                total ~> total +_+ salaries@i >_<
                i ~> i +_+ 1 >_<
            {owo}
            jk average ~> total /_/ count >_<
            jk avg_str ~> average ~~~> $_$ >_<
            ngl {{Average salary: $}} o_o avg_str >_<
        "#,
        )
        .expect("HR execution failed");

    // Extract the computed result back to Rust
    let average: i64 = engine.get("average").expect("missing average");
    println!("  Rust received average = ${average}");
    assert_eq!(average, 64000);
    println!("  ✅ Round-trip verified!\n");
}

/// Demonstrates compile-time validated `hr!`, `hr_eval!`, and `hr_fn!` proc macros.
fn demo_proc_macros() {
    println!("── 4. Compile-Time Proc Macros ─────────────────────\n");

    hr! {
        jk x ~> 21 >_<
        jk y ~> x *_* 2 >_<
    };

    let evaluated: i64 = hr_eval! { 40 +_+ 2 };
    println!("  hr_eval! returned: {evaluated}");
    assert_eq!(evaluated, 42);

    let bonus_fn = hr_fn! {
        cook compute_bonus |d-_-b base, d-_-b mult| ~> d-_-b {uwu}
            cooked base *_* mult >_<
        {owo}
    };
    let bonus_val = bonus_fn
        .call(&[250i64.into_hr(), 4i64.into_hr()])
        .expect("bonus_fn call failed");
    let bonus = i64::from_hr(bonus_val).expect("bonus i64 conversion failed");
    println!("  hr_fn! compute_bonus(250, 4) = {bonus}\n");
    assert_eq!(bonus, 1000);
}

// ── Integration Tests ───────────────────────────────────────────

#[cfg(test)]
mod tests {
    use hr_embed::HrEmbedError;

    use super::*;

    #[test]
    fn engine_bind_and_get() {
        let mut engine = HrEngine::new();
        engine.bind("x", 42i64);
        let result: i64 = engine.get("x").unwrap();
        assert_eq!(result, 42);
    }

    #[test]
    fn engine_run_and_get() {
        let mut engine = HrEngine::new();
        let result: i64 = engine
            .run_and_get("jk answer ~> 6 *_* 7 >_<", "answer")
            .unwrap();
        assert_eq!(result, 42);
    }

    #[test]
    fn engine_register_fn_works() {
        let mut engine = HrEngine::new();
        engine.register_fn("triple", |args: &[HrValue]| {
            let n = i64::from_hr(args[0].clone())?;
            Ok((n * 3).into_hr())
        });
        let result: i64 = engine
            .run_and_get("jk result ~> triple 14 // >_<", "result")
            .unwrap();
        assert_eq!(result, 42);
    }

    #[test]
    fn engine_rust_fn_error_propagation() {
        let mut engine = HrEngine::new();
        engine.register_fn("safe_div", |args: &[HrValue]| {
            let a = i64::from_hr(args[0].clone())?;
            let b = i64::from_hr(args[1].clone())?;
            if b == 0 {
                return Err(HrEmbedError::new("division by zero is an HR violation"));
            }
            Ok((a / b).into_hr())
        });

        // Valid call
        let result: i64 = engine
            .run_and_get("jk r ~> safe_div 10 / 2 // >_<", "r")
            .unwrap();
        assert_eq!(result, 5);

        // Error call
        engine.reset();
        engine.register_fn("safe_div", |args: &[HrValue]| {
            let a = i64::from_hr(args[0].clone())?;
            let b = i64::from_hr(args[1].clone())?;
            if b == 0 {
                return Err(HrEmbedError::new("division by zero"));
            }
            Ok((a / b).into_hr())
        });
        let err = engine.run("jk r ~> safe_div 10 / 0 // >_<");
        assert!(err.is_err());
    }

    #[test]
    fn engine_array_roundtrip() {
        let mut engine = HrEngine::new();
        engine.bind("nums", vec![1i64, 2, 3].into_hr());
        let result: i64 = engine
            .run_and_get("jk first ~> nums@0 >_<", "first")
            .unwrap();
        assert_eq!(result, 1);
    }

    #[test]
    fn engine_string_roundtrip() {
        let mut engine = HrEngine::new();
        engine.bind("greeting", "hello");
        let result: String = engine
            .run_and_get(r#"jk msg ~> greeting o_o {{ world}} >_<"#, "msg")
            .unwrap();
        assert_eq!(result, "hello world");
    }

    #[test]
    fn engine_multiple_rust_fns() {
        let mut engine = HrEngine::new();
        engine.register_fn("add_one", |args: &[HrValue]| {
            let n = i64::from_hr(args[0].clone())?;
            Ok((n + 1).into_hr())
        });
        engine.register_fn("mul_two", |args: &[HrValue]| {
            let n = i64::from_hr(args[0].clone())?;
            Ok((n * 2).into_hr())
        });
        // Chain: mul_two (add_one 20 //) // = (20+1)*2 = 42
        let result: i64 = engine
            .run_and_get("jk result ~> mul_two (add_one 20 //) // >_<", "result")
            .unwrap();
        assert_eq!(result, 42);
    }

    #[test]
    fn proc_macros_hr_eval_and_hr_fn_work() {
        hr! {
            jk v ~> 7 *_* 6 >_<
        };
        let evaluated: i64 = hr_eval! { 20 +_+ 22 };
        assert_eq!(evaluated, 42);

        let double_fn = hr_fn! {
            cook double_it |d-_-b n| ~> d-_-b {uwu}
                cooked n *_* 2 >_<
            {owo}
        };
        let out = double_fn.call(&[21i64.into_hr()]).unwrap();
        assert_eq!(i64::from_hr(out).unwrap(), 42);
    }
}
