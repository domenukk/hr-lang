//! Milestone 4 Challenger 1: Tier 5 Adversarial Hardening Battery
//!
//! Rigorously verifies:
//! 1. Multi-level chained struct field references and mutations across AST Interpreter,
//!    Cranelift JIT, and LLVM Native JIT.
//! 2. Complex borrow checker stress: nested while loop back-edge loans, conditional
//!    early breaks, reborrowing chains, and disjoint field borrow combinations.
//! 3. Extreme integer bound arithmetic and optimizer cascades.
//! 4. 3-way differential execution parity ensuring bit-identical results across all tiers.

use std::{path::PathBuf, process::Command};

#[cfg(feature = "codegen")]
use hr_lang::codegen;
use hr_lang::{
    ast::{types::HrType, BinOp, Expr, FunctionDecl, Item, Param, Program, Stmt},
    borrow_checker::{check_function, check_program},
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    optimizer,
    parser::parse,
    span::Span,
};

pub(crate) fn test_span() -> Span {
    Span::new(1, 1, 0, 0)
}

pub(crate) fn build_test_fn(
    name: &str,
    params: Vec<Param>,
    body: Vec<Stmt>,
    return_type: Option<HrType>,
) -> FunctionDecl {
    FunctionDecl {
        name: name.to_string(),
        params,
        return_type,
        body,
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: test_span(),
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
    }
}

pub(crate) fn build_test_program(funcs: Vec<FunctionDecl>) -> Program {
    Program {
        items: funcs.into_iter().map(Item::Function).collect(),
    }
}

pub(crate) fn run_interp(source: &str) -> i64 {
    let tokens = tokenize(source).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("Interpreter failed");
    match val {
        Value::Int(n) => n,
        Value::Void => {
            let call_tokens = tokenize("main // >_<").expect("Lexer for main call failed");
            let call_prog = parse(call_tokens).expect("Parser for main call failed");
            let call_val = interpret_with_env(&call_prog, &mut env).expect("Calling main failed");
            match call_val {
                Value::Int(n) => n,
                other => panic!("Expected Int from main, got {other:?}"),
            }
        }
        other => panic!("Expected Int, got {other:?}"),
    }
}

#[cfg(feature = "codegen")]
pub(crate) fn run_llvm(source: &str) -> Result<i64, String> {
    let tokens = tokenize(source).map_err(|e| format!("Lexer error: {e:?}"))?;
    let program = parse(tokens).map_err(|e| format!("Parser error: {e:?}"))?;
    codegen::jit_run(&program).map_err(|e| format!("LLVM error: {e:?}"))
}

pub(crate) fn cl_runner_path() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let find_existing = || {
        let mut candidates = Vec::new();
        if let Some(target_dir) = std::env::var_os("CARGO_TARGET_DIR") {
            candidates.push(PathBuf::from(target_dir).join("debug/examples/cl_jit_runner"));
        }
        candidates.push(manifest_dir.join("target/debug/examples/cl_jit_runner"));
        candidates.push(manifest_dir.join("hr-codegen-cl/target/debug/examples/cl_jit_runner"));
        candidates.into_iter().find(|p| p.exists())
    };

    if let Some(p) = find_existing() {
        return p;
    }

    let mut cmd = Command::new("cargo");
    cmd.args([
        "build",
        "--manifest-path",
        "hr-codegen-cl/Cargo.toml",
        "--example",
        "cl_jit_runner",
    ])
    .current_dir(&manifest_dir);
    if let Some(target_dir) = std::env::var_os("CARGO_TARGET_DIR") {
        cmd.env("CARGO_TARGET_DIR", target_dir);
    }
    let status = cmd.status().expect("Failed to build cl_jit_runner");
    assert!(status.success(), "Building cl_jit_runner failed");

    find_existing().unwrap_or_else(|| {
        panic!("cl_jit_runner executable not found after build");
    })
}

pub(crate) fn run_cranelift(source: &str) -> i64 {
    let runner = cl_runner_path();
    let mut child = Command::new(runner)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Failed to spawn cl_jit_runner");

    use std::io::Write;
    {
        let stdin = child.stdin.as_mut().expect("Failed to open stdin");
        stdin
            .write_all(source.as_bytes())
            .expect("Failed to write to stdin");
    }

    let output = child
        .wait_with_output()
        .expect("Failed to wait on cl_jit_runner");
    assert!(
        output.status.success(),
        "Cranelift JIT execution failed (status: {:?}):\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let out_str = String::from_utf8_lossy(&output.stdout);
    out_str.trim().parse::<i64>().unwrap_or_else(|err| {
        panic!("Failed to parse Cranelift JIT output as i64: '{out_str}' ({err})")
    })
}

pub(crate) fn assert_3way_parity(source: &str, expected: i64) {
    let interp_val = run_interp(source);
    assert_eq!(
        interp_val, expected,
        "Interpreter mismatch: got {interp_val}, expected {expected}"
    );

    let cl_val = run_cranelift(source);
    assert_eq!(
        cl_val, expected,
        "Cranelift JIT mismatch: got {cl_val}, expected {expected}"
    );

    #[cfg(feature = "codegen")]
    {
        let llvm_res = run_llvm(source).expect("LLVM Native execution failed");
        assert_eq!(
            llvm_res, expected,
            "LLVM Native mismatch: got {llvm_res}, expected {expected}"
        );
        assert_eq!(
            interp_val, llvm_res,
            "Parity failure: Interpreter ({interp_val}) != LLVM ({llvm_res})"
        );
    }

    assert_eq!(
        interp_val, cl_val,
        "Parity failure: Interpreter ({interp_val}) != Cranelift ({cl_val})"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// VECTOR 1: MULTI-LEVEL CHAINED STRUCT FIELD REFERENCES & MUTATIONS
// ═════════════════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_tier5_adv_chained_5level_nested_struct_leaf_mutation_parity() {
    let source = "\n    drip L1 {uwu}\n        d-_-b val1 >_<\n        d-_-b val2 >_<\n    {owo}\n\n    drip L2 {uwu}\n        d-_-b pad2 >_<\n        L1 l1 >_<\n    {owo}\n\n    drip L3 {uwu}\n        d-_-b pad3 >_<\n        L2 l2 >_<\n    {owo}\n\n    drip L4 {uwu}\n        d-_-b pad4 >_<\n        L3 l3 >_<\n    {owo}\n\n    drip L5 {uwu}\n        d-_-b root_tag >_<\n        L4 l4 >_<\n    {owo}\n\n    cook mutate_deep |&jk L1 l1_ref| ~> d-_-b {uwu}\n        l1_ref's val1 ~> 1111 >_<\n        l1_ref's val2 ~> 2222 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk L5 obj ~> L5 {|\n            root_tag: 99,\n            l4: L4 {|\n                pad4: 400,\n                l3: L3 {|\n                    pad3: 300,\n                    l2: L2 {|\n                        pad2: 200,\n                        l1: L1 {| val1: 10, val2: 20 |}\n                    |}\n                |}\n            |}\n        |} >_<\n\n        mutate_deep &jk obj's l4's l3's l2's l1 // >_<\n\n        cooked obj's root_tag +_+ obj's l4's pad4 +_+ obj's l4's l3's pad3 +_+ obj's l4's l3's l2's pad2 +_+ obj's l4's l3's l2's l1's val1 +_+ obj's l4's l3's l2's l1's val2 >_<\n    {owo}\n    ";
    // 99 + 400 + 300 + 200 + 1111 + 2222 = 4332
    assert_3way_parity(source, 4332);
}

#[test]
pub(crate) fn test_tier5_adv_disjoint_sibling_deep_struct_branches_parity() {
    let source = "\n    drip Leaf {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    drip BranchA {uwu}\n        d-_-b tag_a >_<\n        Leaf leaf_a >_<\n    {owo}\n\n    drip BranchB {uwu}\n        d-_-b tag_b >_<\n        Leaf leaf_b >_<\n    {owo}\n\n    drip SiblingRoot {uwu}\n        d-_-b header >_<\n        BranchA branch_a >_<\n        BranchB branch_b >_<\n    {owo}\n\n    cook mutate_leaf_a |&jk Leaf a| ~> d-_-b {uwu}\n        a's x ~> 77 >_<\n        a's y ~> 88 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook mutate_leaf_b |&jk Leaf b| ~> d-_-b {uwu}\n        b's x ~> 101 >_<\n        b's y ~> 202 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk SiblingRoot obj ~> SiblingRoot {|\n            header: 1000,\n            branch_a: BranchA {| tag_a: 10, leaf_a: Leaf {| x: 1, y: 2 |} |},\n            branch_b: BranchB {| tag_b: 20, leaf_b: Leaf {| x: 3, y: 4 |} |}\n        |} >_<\n\n        mutate_leaf_a &jk obj's branch_a's leaf_a // >_<\n        mutate_leaf_b &jk obj's branch_b's leaf_b // >_<\n\n        cooked obj's header +_+ obj's branch_a's tag_a +_+ obj's branch_a's leaf_a's x +_+ obj's branch_a's leaf_a's y +_+ obj's branch_b's tag_b +_+ obj's branch_b's leaf_b's x +_+ obj's branch_b's leaf_b's y >_<\n    {owo}\n    ";
    // 1000 + 10 + 77 + 88 + 20 + 101 + 202 = 1498
    assert_3way_parity(source, 1498);
}

#[test]
pub(crate) fn test_tier5_adv_deep_struct_field_mutation_in_while_loop_parity() {
    let source = "\n    drip InnerCounter {uwu}\n        d-_-b count >_<\n        d-_-b accum >_<\n    {owo}\n\n    drip OuterContainer {uwu}\n        d-_-b tag >_<\n        InnerCounter counter >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk OuterContainer obj ~> OuterContainer {|\n            tag: 55,\n            counter: InnerCounter {| count: 0, accum: 0 |}\n        |} >_<\n\n        jk r_container ~> &jk obj >_<\n        jk i ~> 0 >_<\n        doomscroll i <3 10 {uwu}\n            (*r_container)'s counter's count ~> (*r_container)'s counter's count +_+ 1 >_<\n            (*r_container)'s counter's accum ~> (*r_container)'s counter's accum +_+ (*r_container)'s counter's count >_<\n            i ~> i +_+ 1 >_<\n        {owo}\n\n        cooked obj's tag +_+ obj's counter's count +_+ obj's counter's accum >_<\n    {owo}\n    ";
    // count = 10; accum = 1 + 2 + ... + 10 = 55; tag = 55; sum = 55 + 10 + 55 = 120
    assert_3way_parity(source, 120);
}

#[test]
pub(crate) fn test_tier5_adv_swap_nested_fields_via_function_references_parity() {
    let source = "\n    drip Pair {uwu}\n        d-_-b left >_<\n        d-_-b right >_<\n    {owo}\n\n    cook swap_vals |&jk d-_-b a, &jk d-_-b b| ~> d-_-b {uwu}\n        jk temp ~> *a >_<\n        *a ~> *b >_<\n        *b ~> temp >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Pair p ~> Pair {| left: 100, right: 200 |} >_<\n        swap_vals &jk p's left / &jk p's right // >_<\n        cooked (p's left *_* 10) +_+ p's right >_<\n    {owo}\n    ";
    // left was 100, right was 200. After swap: left=200, right=100. (200 * 10) + 100 = 2100
    assert_3way_parity(source, 2100);
}

#[test]
pub(crate) fn test_tier5_adv_triple_chained_deref_scalar_and_struct_interleaved_parity() {
    let source = "\n    drip Score {uwu}\n        d-_-b pts >_<\n        d-_-b bonus >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Score s ~> Score {| pts: 50, bonus: 25 |} >_<\n        jk r1 ~> &jk s >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n\n        (***r3)'s pts ~> (***r3)'s pts +_+ 150 >_<\n        (**r2)'s bonus ~> (**r2)'s bonus +_+ 75 >_<\n        (*r1)'s pts ~> (*r1)'s pts +_+ 300 >_<\n\n        cooked s's pts +_+ s's bonus >_<\n    {owo}\n    ";
    // pts: 50 + 150 + 300 = 500; bonus: 25 + 75 = 100; total = 600
    assert_3way_parity(source, 600);
}

// ═════════════════════════════════════════════════════════════════════════════
// VECTOR 2: COMPLEX BORROW CHECKER STRESS
// ═════════════════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_tier5_nll_nested_loops_back_edge_loan_expiry_valid() {
    // Outer while loop, inner while loop.
    // Inner loop creates a temporary loan of x, uses it, and it dies before the back-edge.
    // In next iteration, x can be borrowed again.
    let func = build_test_fn(
        "nested_loop_nll_valid",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "i".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::While {
                condition: Expr::BinaryOp {
                    left: Box::new(Expr::Ident {
                        name: "i".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Lt,
                    right: Box::new(Expr::IntLit {
                        value: 3,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                body: vec![
                    Stmt::VarDecl {
                        name: "j".into(),
                        ty: Some(HrType::Int),
                        value: Expr::IntLit {
                            value: 0,
                            span: test_span(),
                        },
                        is_mutable: true,
                        span: test_span(),
                    },
                    Stmt::While {
                        condition: Expr::BinaryOp {
                            left: Box::new(Expr::Ident {
                                name: "j".into(),
                                span: test_span(),
                            }),
                            op: BinOp::Lt,
                            right: Box::new(Expr::IntLit {
                                value: 3,
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        body: vec![
                            // Borrow x mutably
                            Stmt::VarDecl {
                                name: "rx".into(),
                                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                                value: Expr::RefMut {
                                    value: Box::new(Expr::Ident {
                                        name: "x".into(),
                                        span: test_span(),
                                    }),
                                    span: test_span(),
                                },
                                is_mutable: false,
                                span: test_span(),
                            },
                            // Use rx
                            Stmt::Assignment {
                                target: Box::new(Expr::Deref {
                                    value: Box::new(Expr::Ident {
                                        name: "rx".into(),
                                        span: test_span(),
                                    }),
                                    span: test_span(),
                                }),
                                value: Expr::BinaryOp {
                                    left: Box::new(Expr::Deref {
                                        value: Box::new(Expr::Ident {
                                            name: "rx".into(),
                                            span: test_span(),
                                        }),
                                        span: test_span(),
                                    }),
                                    op: BinOp::Add,
                                    right: Box::new(Expr::IntLit {
                                        value: 1,
                                        span: test_span(),
                                    }),
                                    span: test_span(),
                                },
                                span: test_span(),
                            },
                            // rx is NOT used after this point. Its loan expires via NLL before back-edge.
                            Stmt::Assignment {
                                target: Box::new(Expr::Ident {
                                    name: "j".into(),
                                    span: test_span(),
                                }),
                                value: Expr::BinaryOp {
                                    left: Box::new(Expr::Ident {
                                        name: "j".into(),
                                        span: test_span(),
                                    }),
                                    op: BinOp::Add,
                                    right: Box::new(Expr::IntLit {
                                        value: 1,
                                        span: test_span(),
                                    }),
                                    span: test_span(),
                                },
                                span: test_span(),
                            },
                        ],
                        span: test_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "i".into(),
                            span: test_span(),
                        }),
                        value: Expr::BinaryOp {
                            left: Box::new(Expr::Ident {
                                name: "i".into(),
                                span: test_span(),
                            }),
                            op: BinOp::Add,
                            right: Box::new(Expr::IntLit {
                                value: 1,
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                ],
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "x".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    );

    assert!(
        check_function(&func).is_ok(),
        "Nested loop NLL loan expiry must be valid"
    );
}

#[test]
pub(crate) fn test_tier5_nll_nested_loops_escaping_loan_conflict_rejected() {
    // Escaping loan: outer reference variable assigned inside loop, but loop body tries to mutate x
    // while outer reference is still live across loop iterations.
    let func = build_test_fn(
        "nested_loop_escaping_rejected",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "outer_ref".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::While {
                condition: Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                body: vec![
                    // Direct mutation of x while outer_ref is active
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "x".into(),
                            span: test_span(),
                        }),
                        value: Expr::IntLit {
                            value: 42,
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    // outer_ref is used here
                    Stmt::Assignment {
                        target: Box::new(Expr::Deref {
                            value: Box::new(Expr::Ident {
                                name: "outer_ref".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        }),
                        value: Expr::IntLit {
                            value: 100,
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                ],
                span: test_span(),
            },
        ],
        None,
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Mutating x while outer_ref is active must be rejected"
    );
}

#[test]
pub(crate) fn test_tier5_nll_loop_conditional_break_loan_drop_valid() {
    // Loop with conditional break. When breaking, the borrow ends and x can be mutated after loop.
    let func = build_test_fn(
        "loop_break_nll_valid",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 10,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::While {
                condition: Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                body: vec![
                    Stmt::VarDecl {
                        name: "r".into(),
                        ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                        value: Expr::RefMut {
                            value: Box::new(Expr::Ident {
                                name: "x".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(Expr::Deref {
                            value: Box::new(Expr::Ident {
                                name: "r".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        }),
                        value: Expr::IntLit {
                            value: 20,
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    Stmt::Break {
                        value: None,
                        span: test_span(),
                    },
                ],
                span: test_span(),
            },
            // After loop exits via break, r is dead. Mutating x directly is valid!
            Stmt::Assignment {
                target: Box::new(Expr::Ident {
                    name: "x".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 30,
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
        None,
    );

    assert!(
        check_function(&func).is_ok(),
        "Post-break mutation after loan expiry must be valid"
    );
}

#[test]
pub(crate) fn test_tier5_nll_loop_continue_edge_loan_liveness_valid() {
    let func = build_test_fn(
        "loop_continue_nll_valid",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "i".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::While {
                condition: Expr::BinaryOp {
                    left: Box::new(Expr::Ident {
                        name: "i".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Lt,
                    right: Box::new(Expr::IntLit {
                        value: 5,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                body: vec![
                    Stmt::VarDecl {
                        name: "r".into(),
                        ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                        value: Expr::RefMut {
                            value: Box::new(Expr::Ident {
                                name: "x".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(Expr::Deref {
                            value: Box::new(Expr::Ident {
                                name: "r".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        }),
                        value: Expr::IntLit {
                            value: 7,
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    // Loan r ends here. Continue should cleanly jump to loop head without carrying loan.
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "i".into(),
                            span: test_span(),
                        }),
                        value: Expr::BinaryOp {
                            left: Box::new(Expr::Ident {
                                name: "i".into(),
                                span: test_span(),
                            }),
                            op: BinOp::Add,
                            right: Box::new(Expr::IntLit {
                                value: 1,
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    Stmt::Continue { span: test_span() },
                ],
                span: test_span(),
            },
        ],
        None,
    );

    assert!(
        check_function(&func).is_ok(),
        "Loop continue edge with expired loan must be valid"
    );
}

#[test]
pub(crate) fn test_tier5_reborrow_triple_chain_sequential_release_valid() {
    let func = build_test_fn(
        "reborrow_triple_valid",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 10,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r1".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r3".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r2".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            // Mutate r3 first
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r3".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 30,
                    span: test_span(),
                },
                span: test_span(),
            },
            // r3 dies. Now mutate r2
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r2".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 20,
                    span: test_span(),
                },
                span: test_span(),
            },
            // r2 dies. Now mutate r1
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r1".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 15,
                    span: test_span(),
                },
                span: test_span(),
            },
            // r1 dies. Now mutate x directly
            Stmt::Assignment {
                target: Box::new(Expr::Ident {
                    name: "x".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 5,
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
        None,
    );

    assert!(
        check_function(&func).is_ok(),
        "Triple reborrow chain with sequential release must be valid"
    );
}

#[test]
pub(crate) fn test_tier5_reborrow_parent_use_while_child_active_rejected() {
    let func = build_test_fn(
        "reborrow_parent_conflict_rejected",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 10,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r1".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            // Accessing parent r1 while child r2 is active
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r1".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 99,
                    span: test_span(),
                },
                span: test_span(),
            },
            // Child r2 used later
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r2".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 100,
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
        None,
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Accessing parent r1 while child r2 is active must be rejected"
    );
}

#[test]
pub(crate) fn test_tier5_reborrow_mutable_from_immutable_rejected() {
    let func = build_test_fn(
        "reborrow_mut_from_immut_rejected",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 10,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r_dry".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r_wet".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r_dry".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
        ],
        None,
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Borrowing wet from dry parent must be rejected"
    );
}

#[path = "submodules/tier5_adversarial_m4_challenger_tests_p2.rs"]
mod tier5_adversarial_m4_challenger_tests_p2;
