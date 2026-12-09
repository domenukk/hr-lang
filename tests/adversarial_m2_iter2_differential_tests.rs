#[cfg(feature = "codegen")]
use hr_lang::codegen;
use hr_lang::{
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
};

fn run_interp(source: &str) -> i64 {
    let tokens = tokenize(source).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("Interpreter failed");
    match val {
        Value::Int(n) => n,
        other => panic!("Expected Int, got {other:?}"),
    }
}

#[cfg(feature = "codegen")]
fn run_llvm(source: &str) -> Result<i64, String> {
    let tokens = tokenize(source).map_err(|e| format!("Lexer error: {e:?}"))?;
    let program = parse(tokens).map_err(|e| format!("Parser error: {e:?}"))?;
    codegen::jit_run(&program).map_err(|e| format!("LLVM error: {e:?}"))
}

#[test]
fn test_diff_single_deref_field_access() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 42, y: 100 |} >_<\n        jk r ~> &jk pt >_<\n        (*r)'s y ~> 250 >_<\n        cooked (*r)'s x +_+ (*r)'s y >_<\n    {owo}\n    main // >_<\n    ";

    let interp_val = run_interp(source);
    assert_eq!(interp_val, 292);

    #[cfg(feature = "codegen")]
    {
        let llvm_res = run_llvm(source);
        assert_eq!(llvm_res, Ok(292));
    }
}

#[test]
fn test_diff_shared_field_names_different_offsets() {
    let source = "\n    drip NodeA {uwu}\n        d-_-b id >_<\n        d-_-b val >_<\n    {owo}\n\n    drip NodeB {uwu}\n        d-_-b extra >_<\n        d-_-b id >_<\n        d-_-b val >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk a ~> NodeA {| id: 10, val: 20 |} >_<\n        jk b ~> NodeB {| extra: 100, id: 200, val: 300 |} >_<\n        jk ra ~> &jk a >_<\n        jk rb ~> &jk b >_<\n        (*ra)'s val ~> 77 >_<\n        (*rb)'s val ~> 888 >_<\n        cooked (*ra)'s val +_+ (*rb)'s val +_+ (*ra)'s id +_+ (*rb)'s id >_<\n    {owo}\n    main // >_<\n    ";

    let interp_val = run_interp(source);
    assert_eq!(interp_val, 1175);

    #[cfg(feature = "codegen")]
    {
        let llvm_res = run_llvm(source);
        assert_eq!(llvm_res, Ok(1175));
    }
}

#[test]
fn test_diff_three_structs_shared_fields() {
    let source = "\n    drip Alpha {uwu}\n        d-_-b id >_<\n        d-_-b a_val >_<\n    {owo}\n\n    drip Beta {uwu}\n        d-_-b b_pad >_<\n        d-_-b id >_<\n        d-_-b b_val >_<\n    {owo}\n\n    drip Gamma {uwu}\n        d-_-b c_pad1 >_<\n        d-_-b c_pad2 >_<\n        d-_-b id >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk a ~> Alpha {| id: 10, a_val: 20 |} >_<\n        jk b ~> Beta {| b_pad: 100, id: 200, b_val: 300 |} >_<\n        jk g ~> Gamma {| c_pad1: 1000, c_pad2: 2000, id: 3000 |} >_<\n        jk ra ~> &jk a >_<\n        jk rb ~> &jk b >_<\n        jk rg ~> &jk g >_<\n        (*ra)'s id ~> 11 >_<\n        (*rb)'s id ~> 222 >_<\n        (*rg)'s id ~> 3333 >_<\n        cooked (*ra)'s id +_+ (*rb)'s id +_+ (*rg)'s id +_+ (*ra)'s a_val +_+ (*rb)'s b_val +_+ (*rg)'s c_pad1 >_<\n    {owo}\n    main // >_<\n    ";

    let interp_val = run_interp(source);
    assert_eq!(interp_val, 4886);

    #[cfg(feature = "codegen")]
    {
        let llvm_res = run_llvm(source);
        assert_eq!(llvm_res, Ok(4886));
    }
}

#[test]
fn test_diff_shared_field_in_functions() {
    let source = "\n    drip Alpha {uwu}\n        d-_-b id >_<\n        d-_-b val >_<\n    {owo}\n\n    drip Beta {uwu}\n        d-_-b pad >_<\n        d-_-b id >_<\n        d-_-b val >_<\n    {owo}\n\n    cook mutate_alpha |&jk Alpha a| ~> d-_-b {uwu}\n        (*a)'s id ~> 100 >_<\n        (*a)'s val ~> 200 >_<\n        cooked (*a)'s id +_+ (*a)'s val >_<\n    {owo}\n\n    cook mutate_beta |&jk Beta b| ~> d-_-b {uwu}\n        (*b)'s id ~> 1000 >_<\n        (*b)'s val ~> 2000 >_<\n        cooked (*b)'s id +_+ (*b)'s val >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk a ~> Alpha {| id: 1, val: 2 |} >_<\n        jk b ~> Beta {| pad: 999, id: 3, val: 4 |} >_<\n        fr d-_-b sum_a ~> mutate_alpha &jk a // >_<\n        fr d-_-b sum_b ~> mutate_beta &jk b // >_<\n        cooked sum_a +_+ sum_b +_+ a's id +_+ b's pad >_<\n    {owo}\n    main // >_<\n    ";

    let interp_val = run_interp(source);
    assert_eq!(interp_val, 4399);

    #[cfg(feature = "codegen")]
    {
        let llvm_res = run_llvm(source);
        assert_eq!(llvm_res, Ok(4399));
    }
}

#[test]
fn test_diff_chained_deref_field_access() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 42, y: 100 |} >_<\n        jk r ~> &jk pt >_<\n        jk rr ~> &jk r >_<\n        cooked (**rr)'s x +_+ (**rr)'s y >_<\n    {owo}\n    main // >_<\n    ";

    let interp_val = run_interp(source);
    assert_eq!(interp_val, 142);

    #[cfg(feature = "codegen")]
    {
        let llvm_res = run_llvm(source);
        assert_eq!(llvm_res, Ok(142));
    }
}

#[test]
fn test_diff_nested_struct_ref_field_mutation() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b header >_<\n        &jk Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk inn ~> Inner {| a: 20, b: 30 |} >_<\n        jk obj ~> Outer {| header: 10, inner: &jk inn, footer: 40 |} >_<\n        jk r ~> &jk obj >_<\n        (*r)'s inner's a ~> 222 >_<\n        (*r)'s inner's b ~> 333 >_<\n        (*r)'s footer ~> 444 >_<\n        cooked (*r)'s inner's a +_+ (*r)'s inner's b +_+ (*r)'s footer +_+ obj's header >_<\n    {owo}\n    main // >_<\n    ";

    let interp_val = run_interp(source);
    assert_eq!(interp_val, 1009);

    #[cfg(feature = "codegen")]
    {
        let llvm_res = run_llvm(source);
        assert_eq!(llvm_res, Ok(1009));
    }
}

#[test]
fn test_diff_triple_chained_deref_struct_field() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 10, y: 20 |} >_<\n        jk r1 ~> &jk pt >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n        (***r3)'s x ~> 777 >_<\n        cooked (***r3)'s x +_+ (***r3)'s y >_<\n    {owo}\n    main // >_<\n    ";

    let interp_val = run_interp(source);
    assert_eq!(interp_val, 797);

    #[cfg(feature = "codegen")]
    {
        let llvm_res = run_llvm(source);
        assert_eq!(llvm_res, Ok(797));
    }
}
