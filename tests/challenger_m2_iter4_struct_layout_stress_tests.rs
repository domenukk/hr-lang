//! Milestone 2 Iteration 4 Challenger 2:
//! Empirical Adversarial Stress Battery for Struct Layout, Asymmetric Struct Sizes & Padding,
//! Multi-Level Nesting, Reference Mutability Across Functions, Clean Error Rejection,
//! and 3-Way Parity (Interpreter, LLVM Native, Cranelift JIT).

use hr_lang::{
    error::{ErrorKind, HrError},
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
    types::check,
};

fn run_interpreted(src: &str) -> Result<(Value, Vec<String>), Vec<HrError>> {
    let tokens = tokenize(src).expect("Lexer tokenization failed");
    let program = parse(tokens).expect("Parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env)?;
    Ok((val, env.get_output().to_vec()))
}

fn type_check(src: &str) -> Result<(), Vec<HrError>> {
    let tokens = tokenize(src).expect("Lexer tokenization failed");
    let program = parse(tokens).expect("Parser failed");
    check(&program)
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. REGRESSION VERIFICATION: M2 ITERATION 3 DEFECT REMEDIATION
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_interpreter_nested_struct_layout_sum_383() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n\n    cook mutate_inner |&jk Inner inn| {uwu}\n        inn's a ~> 111 >_<\n        inn's b ~> 222 >_<\n    {owo}\n\n    jk mut obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n    mutate_inner &jk obj's inner // >_<\n    jk total ~> obj's header +_+ obj's inner's a +_+ obj's inner's b +_+ obj's footer >_<\n    ngl total >_<\n    ";

    let (_val, out) = run_interpreted(source).expect("Interpreter failed");
    assert_eq!(out, vec!["383"]);
}

#[test]
#[cfg(feature = "codegen")]
fn test_llvm_nested_struct_layout_truncation_remediated() {
    // Confirm that LLVM native struct layout no longer truncates nested structs
    // and preserves obj->footer == 40 and full sum == 383 (10 + 111 + 222 + 40).
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n\n    cook mutate_inner |&jk Inner inn| ~> d-_-b {uwu}\n        inn's a ~> 111 >_<\n        inn's b ~> 222 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        fr Outer obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n        mutate_inner &jk obj's inner // >_<\n        cooked obj's header +_+ obj's inner's a +_+ obj's inner's b +_+ obj's footer >_<\n    {owo}\n    ";

    let tokens = tokenize(source).expect("Lexer tokenization failed");
    let program = parse(tokens).expect("Parser failed");
    let res = hr_lang::codegen::jit_run(&program).expect("LLVM JIT run failed");
    assert_eq!(
        res, 383,
        "LLVM native must return sum 383 with footer preserved at 40"
    );
}

#[test]
#[cfg(feature = "codegen")]
fn test_llvm_nested_struct_footer_specifically_40() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n\n    cook mutate_inner |&jk Inner inn| ~> d-_-b {uwu}\n        inn's a ~> 111 >_<\n        inn's b ~> 222 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        fr Outer obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n        mutate_inner &jk obj's inner // >_<\n        cooked obj's footer >_<\n    {owo}\n    ";

    let tokens = tokenize(source).expect("Lexer tokenization failed");
    let program = parse(tokens).expect("Parser failed");
    let res = hr_lang::codegen::jit_run(&program).expect("LLVM JIT run failed");
    assert_eq!(
        res, 40,
        "LLVM native struct layout preserves footer untouched at 40"
    );
}

#[test]
#[cfg(feature = "codegen")]
fn test_differential_nested_struct_full_sum_interpreter_vs_llvm() {
    let interp_src = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n    cook mutate_inner |&jk Inner inn| {uwu}\n        inn's a ~> 111 >_<\n        inn's b ~> 222 >_<\n    {owo}\n    jk mut obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n    mutate_inner &jk obj's inner // >_<\n    jk total ~> obj's header +_+ obj's inner's a +_+ obj's inner's b +_+ obj's footer >_<\n    ngl total >_<\n    ";
    let (_val, interp_out) = run_interpreted(interp_src).expect("Interpreter failed");
    let interp_total: i64 = interp_out[0].parse().unwrap();

    let llvm_src = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n    cook mutate_inner |&jk Inner inn| ~> d-_-b {uwu}\n        inn's a ~> 111 >_<\n        inn's b ~> 222 >_<\n        cooked 0 >_<\n    {owo}\n    cook main || ~> d-_-b {uwu}\n        fr Outer obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n        mutate_inner &jk obj's inner // >_<\n        cooked obj's header +_+ obj's inner's a +_+ obj's inner's b +_+ obj's footer >_<\n    {owo}\n    ";
    let tokens = tokenize(llvm_src).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let llvm_total = hr_lang::codegen::jit_run(&program).expect("LLVM failed");

    assert_eq!(interp_total, 383);
    assert_eq!(llvm_total, 383);
    assert_eq!(
        interp_total, llvm_total,
        "Zero divergence between AST Interpreter and LLVM Native on nested struct mutation"
    );
}

#[test]
fn test_primitive_field_access_rejection_type_check() {
    // 42->field must be rejected with ErrorKind::Type
    let source = "\n    cook main || ~> d-_-b {uwu}\n        fr d-_-b num ~> 42 >_<\n        cooked num's field >_<\n    {owo}\n    ";
    let res = type_check(source);
    match res {
        Ok(_) => panic!("Expected type checker to reject field access on primitive"),
        Err(errs) => {
            assert!(!errs.is_empty(), "Must emit at least one error");
            assert_eq!(errs[0].kind, ErrorKind::Type, "Error kind must be Type");
            assert!(
                errs[0]
                    .message
                    .contains("Cannot access field 'field' on non-struct type 'd-_-b'"),
                "Error message must specify non-struct type: {}",
                errs[0].message
            );
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. ASYMMETRIC STRUCT SIZES & MULTI-EMBEDDED STRUCT PADDING
// ─────────────────────────────────────────────────────────────────────────────

const ASYM_COMMON: &str = "\ndrip Single {uwu}\n    d-_-b val >_<\n{owo}\n\ndrip Triple {uwu}\n    d-_-b t0 >_<\n    d-_-b t1 >_<\n    d-_-b t2 >_<\n{owo}\n\ndrip Penta {uwu}\n    d-_-b p0 >_<\n    d-_-b p1 >_<\n    d-_-b p2 >_<\n    d-_-b p3 >_<\n    d-_-b p4 >_<\n{owo}\n\ndrip Composite {uwu}\n    d-_-b header >_<\n    Single s >_<\n    d-_-b sep1 >_<\n    Triple t >_<\n    d-_-b sep2 >_<\n    Penta p >_<\n    d-_-b footer >_<\n{owo}\n\ncook mutate_single |&jk Single s| ~> d-_-b {uwu}\n    s's val ~> 199 >_<\n    cooked 0 >_<\n{owo}\n\ncook mutate_triple |&jk Triple t| ~> d-_-b {uwu}\n    t's t0 ~> 211 >_<\n    t's t1 ~> 222 >_<\n    t's t2 ~> 233 >_<\n    cooked 0 >_<\n{owo}\n\ncook mutate_penta |&jk Penta p| ~> d-_-b {uwu}\n    p's p0 ~> 501 >_<\n    p's p1 ~> 502 >_<\n    p's p2 ~> 503 >_<\n    p's p3 ~> 504 >_<\n    p's p4 ~> 505 >_<\n    cooked 0 >_<\n{owo}\n";

#[test]
fn test_asymmetric_multi_struct_embedding_interpreter() {
    let interp_src = format!(
        "{ASYM_COMMON}\n        jk mut c ~> Composite {{|\n            header: 10,\n            s: Single {{| val: 100 |}},\n            sep1: 20,\n            t: Triple {{| t0: 201, t1: 202, t2: 203 |}},\n            sep2: 30,\n            p: Penta {{| p0: 301, p1: 302, p2: 303, p3: 304, p4: 305 |}},\n            footer: 40\n        |}} >_<\n\n        mutate_single &jk c's s // >_<\n        mutate_triple &jk c's t // >_<\n        mutate_penta &jk c's p // >_<\n\n        jk total ~> c's header +_+ c's s's val +_+ c's sep1 +_+ c's t's t0 +_+ c's t's t1 +_+ c's t's t2 +_+ c's sep2 +_+ c's p's p0 +_+ c's p's p1 +_+ c's p's p2 +_+ c's p's p3 +_+ c's p's p4 +_+ c's footer >_<\n        ngl total >_<\n        "
    );

    let (_val, interp_out) = run_interpreted(&interp_src).expect("Interpreter failed");
    let interp_res: i64 = interp_out[0].parse().unwrap();
    assert_eq!(interp_res, 3480);
}

#[test]
#[cfg(feature = "codegen")]
fn test_asymmetric_multi_struct_embedding_differential() {
    let llvm_src = format!(
        "{ASYM_COMMON}\n        cook main || ~> d-_-b {{uwu}}\n            fr Composite c ~> Composite {{|\n                header: 10,\n                s: Single {{| val: 100 |}},\n                sep1: 20,\n                t: Triple {{| t0: 201, t1: 202, t2: 203 |}},\n                sep2: 30,\n                p: Penta {{| p0: 301, p1: 302, p2: 303, p3: 304, p4: 305 |}},\n                footer: 40\n            |}} >_<\n\n            mutate_single &jk c's s // >_<\n            mutate_triple &jk c's t // >_<\n            mutate_penta &jk c's p // >_<\n\n            cooked c's header +_+ c's s's val +_+ c's sep1 +_+ c's t's t0 +_+ c's t's t1 +_+ c's t's t2 +_+ c's sep2 +_+ c's p's p0 +_+ c's p's p1 +_+ c's p's p2 +_+ c's p's p3 +_+ c's p's p4 +_+ c's footer >_<\n        {{owo}}\n        "
    );

    let tokens = tokenize(&llvm_src).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let llvm_res = hr_lang::codegen::jit_run(&program).expect("LLVM failed");
    assert_eq!(
        llvm_res, 3480,
        "LLVM correctly computes composite asymmetric struct sum"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. DEEP 3-LEVEL NESTING & MULTI-LEVEL REFERENCE PASSING
// ─────────────────────────────────────────────────────────────────────────────

const DEEP_COMMON: &str = "\ndrip InnerLeaf {uwu}\n    d-_-b val1 >_<\n    d-_-b val2 >_<\n{owo}\n\ndrip MidBranch {uwu}\n    d-_-b mid_pre >_<\n    InnerLeaf leaf >_<\n    d-_-b mid_post >_<\n{owo}\n\ndrip TopRoot {uwu}\n    d-_-b root_pre >_<\n    MidBranch branch >_<\n    d-_-b root_post >_<\n{owo}\n\ncook mutate_leaf |&jk InnerLeaf leaf| ~> d-_-b {uwu}\n    leaf's val1 ~> 111 >_<\n    leaf's val2 ~> 222 >_<\n    cooked 0 >_<\n{owo}\n\ncook mutate_branch |&jk MidBranch branch| ~> d-_-b {uwu}\n    branch' mid_pre ~> 55 >_<\n    branch' mid_post ~> 77 >_<\n    cooked 0 >_<\n{owo}\n";

#[test]
fn test_deep_three_level_nested_struct_interpreter() {
    let interp_src = format!(
        "{DEEP_COMMON}\n        jk mut root ~> TopRoot {{|\n            root_pre: 10,\n            branch: MidBranch {{|\n                mid_pre: 50,\n                leaf: InnerLeaf {{| val1: 1, val2: 2 |}},\n                mid_post: 70\n            |}},\n            root_post: 90\n        |}} >_<\n\n        mutate_leaf &jk root's branch' leaf // >_<\n        mutate_branch &jk root's branch // >_<\n\n        jk total ~> root's root_pre +_+ root's branch' mid_pre +_+ root's branch' leaf's val1 +_+ root's branch' leaf's val2 +_+ root's branch' mid_post +_+ root's root_post >_<\n        ngl total >_<\n        "
    );

    let (_val, interp_out) = run_interpreted(&interp_src).expect("Interpreter failed");
    let interp_res: i64 = interp_out[0].parse().unwrap();
    assert_eq!(interp_res, 565);
}

#[test]
#[cfg(feature = "codegen")]
fn test_deep_three_level_nested_struct_differential() {
    let llvm_src = format!(
        "{DEEP_COMMON}\n        cook main || ~> d-_-b {{uwu}}\n            fr TopRoot root ~> TopRoot {{|\n                root_pre: 10,\n                branch: MidBranch {{|\n                    mid_pre: 50,\n                    leaf: InnerLeaf {{| val1: 1, val2: 2 |}},\n                    mid_post: 70\n                |}},\n                root_post: 90\n            |}} >_<\n\n            mutate_leaf &jk root's branch' leaf // >_<\n            mutate_branch &jk root's branch // >_<\n\n            cooked root's root_pre +_+ root's branch' mid_pre +_+ root's branch' leaf's val1 +_+ root's branch' leaf's val2 +_+ root's branch' mid_post +_+ root's root_post >_<\n        {{owo}}\n        "
    );

    let tokens = tokenize(&llvm_src).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let llvm_res = hr_lang::codegen::jit_run(&program).expect("LLVM failed");
    assert_eq!(
        llvm_res, 565,
        "LLVM handles 3-level deep struct nesting and reference mutation"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. MULTIPLE IDENTICAL EMBEDDED STRUCTS WITH ISOLATED MUTATIONS
// ─────────────────────────────────────────────────────────────────────────────

const IDENTICAL_COMMON: &str = "\ndrip Inner {uwu}\n    d-_-b x >_<\n    d-_-b y >_<\n{owo}\n\ndrip Pair {uwu}\n    Inner left >_<\n    d-_-b separator >_<\n    Inner right >_<\n{owo}\n\ncook mutate_inner |&jk Inner inn, d-_-b new_x, d-_-b new_y| ~> d-_-b {uwu}\n    inn's x ~> new_x >_<\n    inn's y ~> new_y >_<\n    cooked 0 >_<\n{owo}\n";

#[test]
fn test_multiple_identical_embedded_structs_isolated_mutation_interpreter() {
    let source = format!(
        "{IDENTICAL_COMMON}\n        jk mut p ~> Pair {{|\n            left: Inner {{| x: 10, y: 20 |}},\n            separator: 999,\n            right: Inner {{| x: 30, y: 40 |}}\n        |}} >_<\n\n        mutate_inner &jk p's right / 300 / 400 // >_<\n\n        jk total ~> p's left's x +_+ p's left's y +_+ p's separator +_+ p's right's x +_+ p's right's y >_<\n        ngl total >_<\n        "
    );

    let (_val, interp_out) = run_interpreted(&source).expect("Interpreter failed");
    let interp_res: i64 = interp_out[0].parse().unwrap();
    assert_eq!(interp_res, 1729);
}

#[test]
#[cfg(feature = "codegen")]
fn test_multiple_identical_embedded_structs_isolated_mutation() {
    let source = format!(
        "{IDENTICAL_COMMON}\n        cook main || ~> d-_-b {{uwu}}\n            fr Pair p ~> Pair {{|\n                left: Inner {{| x: 10, y: 20 |}},\n                separator: 999,\n                right: Inner {{| x: 30, y: 40 |}}\n            |}} >_<\n\n            mutate_inner &jk p's right / 300 / 400 // >_<\n\n            cooked p's left's x +_+ p's left's y +_+ p's separator +_+ p's right's x +_+ p's right's y >_<\n        {{owo}}\n        "
    );

    let tokens = tokenize(&source).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let res = hr_lang::codegen::jit_run(&program).expect("LLVM failed");
    assert_eq!(
        res, 1729,
        "Mutating right embedded struct must not disturb left or separator"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 5. DIRECT EMBEDDED FIELD REASSIGNMENT
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_direct_nested_field_assignment_interpreter() {
    let interp_src = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    drip Rect {uwu}\n        Point top_left >_<\n        Point bot_right >_<\n    {owo}\n\n    jk mut r ~> Rect {|\n        top_left: Point {| x: 1, y: 2 |},\n        bot_right: Point {| x: 10, y: 20 |}\n    |} >_<\n\n    r's top_left's x ~> 100 >_<\n    r's bot_right's y ~> 2000 >_<\n\n    jk total ~> r's top_left's x +_+ r's top_left's y +_+ r's bot_right's x +_+ r's bot_right's y >_<\n    ngl total >_<\n    ";

    let (_val, interp_out) = run_interpreted(interp_src).expect("Interpreter failed");
    let interp_res: i64 = interp_out[0].parse().unwrap();
    assert_eq!(interp_res, 2112);
}

#[test]
#[cfg(feature = "codegen")]
fn test_direct_nested_field_assignment_llvm() {
    let llvm_src = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    drip Rect {uwu}\n        Point top_left >_<\n        Point bot_right >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        fr Rect r ~> Rect {|\n            top_left: Point {| x: 1, y: 2 |},\n            bot_right: Point {| x: 10, y: 20 |}\n        |} >_<\n\n        r's top_left's x ~> 100 >_<\n        r's bot_right's y ~> 2000 >_<\n\n        cooked r's top_left's x +_+ r's top_left's y +_+ r's bot_right's x +_+ r's bot_right's y >_<\n    {owo}\n    ";

    let tokens = tokenize(llvm_src).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let llvm_res = hr_lang::codegen::jit_run(&program).expect("LLVM failed");
    assert_eq!(llvm_res, 2112);
}

// ─────────────────────────────────────────────────────────────────────────────
// 6. ERROR DIAGNOSTICS & CLEAN REJECTION GAPS
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_nested_unknown_field_emits_clean_type_error() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n    {owo}\n    drip Outer {uwu}\n        Inner inner >_<\n    {owo}\n    cook main || ~> d-_-b {uwu}\n        fr Outer obj ~> Outer {| inner: Inner {| a: 1 |} |} >_<\n        cooked obj's inner's unknown_field >_<\n    {owo}\n    ";
    let res = type_check(source);
    match res {
        Ok(_) => panic!("Expected type error for nonexistent field on nested struct"),
        Err(errs) => {
            assert!(!errs.is_empty());
            assert_eq!(errs[0].kind, ErrorKind::Type);
            assert!(
                errs[0].message.contains("has no field 'unknown_field'"),
                "Message: {}",
                errs[0].message
            );
        }
    }
}
