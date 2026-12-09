//! Milestone 2 Challenger 1: Adversarial Stress Test Battery
//! Multi-Backend Reference Mutation, Struct GEP Access & Differential Parity
//!
//! Objectives:
//! 1. Multi-level dereferences (***r3 ~> val and read ***r3)
//! 2. Reborrow chains with function calls (cook modify |&jk Point r| { r's x ~> r's x +_+ 10 })
//! 3. Passing struct field references (&jk pt's x) into helper functions
//! 4. Structs containing references, nested structs (a.b.c), and arrays of structs
//! 5. Aliasing conflicts and borrow checker rejection parity
//! 6. Differential comparison across Interpreter, Cranelift JIT, and LLVM Native

use std::process::Command;

#[cfg(feature = "codegen")]
use hr_lang::{
    ast::{
        types::HrType, BinOp, Expr, FieldDecl, FunctionDecl, Item, Param, Program, Stmt, StructDecl,
    },
    codegen,
    span::Span,
};
use hr_lang::{
    borrow_checker,
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
};

#[cfg(feature = "codegen")]
pub(crate) fn test_span() -> Span {
    Span::new(1, 1, 0, 0)
}

#[cfg(feature = "codegen")]
pub(crate) fn make_main_fn(body: Vec<Stmt>, return_type: Option<HrType>) -> FunctionDecl {
    FunctionDecl {
        name: "main".to_string(),
        params: vec![],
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

#[cfg(feature = "codegen")]
pub(crate) fn make_program(funcs: Vec<FunctionDecl>) -> Program {
    Program {
        items: funcs.into_iter().map(Item::Function).collect(),
    }
}

#[cfg(feature = "codegen")]
pub(crate) fn make_struct_item(name: &str, fields: Vec<(&str, HrType)>) -> Item {
    Item::Struct(StructDecl {
        name: name.to_string(),
        type_params: vec![],
        fields: fields
            .into_iter()
            .map(|(n, ty)| FieldDecl {
                name: n.to_string(),
                ty,
                is_public: false,
                span: test_span(),
            })
            .collect(),
        is_public: false,
        span: test_span(),
    })
}

pub(crate) fn run_interpreted_source(src: &str) -> (Value, Vec<String>) {
    let tokens = tokenize(src).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("Interpreter failed");
    (val, env.get_output().to_vec())
}

pub(crate) fn check_borrow_errors(src: &str) -> Vec<String> {
    let tokens = tokenize(src).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let res = borrow_checker::check_program(&program);
    match res {
        Ok(_) => vec![],
        Err(errs) => errs.into_iter().map(|e| e.to_string()).collect(),
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// 1. MULTI-LEVEL DEREFERENCES (***r3 ~> val and read ***r3)
// ═════════════════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_adv_m2_interp_multilevel_deref_read_three_levels() {
    let (_, out) = run_interpreted_source(
        "
        fr d-_-b x ~> 42 >_<
        fr d-_-b r1 ~> &x >_<
        fr d-_-b r2 ~> &r1 >_<
        fr d-_-b r3 ~> &r2 >_<
        ngl ***r3 >_<
    ",
    );
    assert_eq!(out, vec!["42"]);
}

#[test]
pub(crate) fn test_adv_m2_interp_multilevel_deref_write_three_levels() {
    let (_, out) = run_interpreted_source(
        "\n        jk mut x ~> 10 >_<\n        jk mut r1 ~> &jk x >_<\n        jk mut r2 ~> &jk r1 >_<\n        jk mut r3 ~> &jk r2 >_<\n        ***r3 ~> 77 >_<\n        ngl x >_<\n        ngl ***r3 >_<\n    ",
    );
    assert_eq!(out, vec!["77", "77"]);
}

#[test]
pub(crate) fn test_adv_m2_interp_multilevel_deref_read_four_levels() {
    let (_, out) = run_interpreted_source(
        "
        fr d-_-b x ~> 100 >_<
        fr d-_-b r1 ~> &x >_<
        fr d-_-b r2 ~> &r1 >_<
        fr d-_-b r3 ~> &r2 >_<
        fr d-_-b r4 ~> &r3 >_<
        ngl ****r4 >_<
    ",
    );
    assert_eq!(out, vec!["100"]);
}

#[test]
pub(crate) fn test_adv_m2_interp_multilevel_deref_write_four_levels() {
    let (_, out) = run_interpreted_source(
        "\n        jk mut x ~> 5 >_<\n        jk mut r1 ~> &jk x >_<\n        jk mut r2 ~> &jk r1 >_<\n        jk mut r3 ~> &jk r2 >_<\n        jk mut r4 ~> &jk r3 >_<\n        ****r4 ~> 250 >_<\n        ngl x >_<\n        ngl ****r4 >_<\n    ",
    );
    assert_eq!(out, vec!["250", "250"]);
}

#[test]
pub(crate) fn test_adv_m2_interp_multilevel_deref_arithmetic_expression() {
    let (_, out) = run_interpreted_source(
        "\n        jk mut a ~> 10 >_<\n        jk mut r1 ~> &jk a >_<\n        jk mut r2 ~> &jk r1 >_<\n        jk mut r3 ~> &jk r2 >_<\n        ***r3 ~> 20 >_<\n        jk sum ~> ***r3 +_+ **r2 +_+ *r1 +_+ a >_<\n        ngl sum >_<\n    ",
    );
    assert_eq!(out, vec!["80"]); // 20 + 20 + 20 + 20 = 80
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_adv_m2_llvm_multilevel_deref_read_three_levels() {
    let main_fn = make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 77,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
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
                name: "r2".into(),
                ty: Some(HrType::Ref(
                    Box::new(HrType::Ref(Box::new(HrType::Int), None)),
                    None,
                )),
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "r1".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r3".into(),
                ty: Some(HrType::Ref(
                    Box::new(HrType::Ref(
                        Box::new(HrType::Ref(Box::new(HrType::Int), None)),
                        None,
                    )),
                    None,
                )),
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "r2".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Deref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Deref {
                            value: Box::new(Expr::Ident {
                                name: "r3".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    );
    let prog = make_program(vec![main_fn]);
    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 77);
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_adv_m2_llvm_multilevel_deref_write_three_levels() {
    let main_fn = make_main_fn(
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
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::RefMut(
                    Box::new(HrType::RefMut(Box::new(HrType::Int), None)),
                    None,
                )),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "r1".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r3".into(),
                ty: Some(HrType::RefMut(
                    Box::new(HrType::RefMut(
                        Box::new(HrType::RefMut(Box::new(HrType::Int), None)),
                        None,
                    )),
                    None,
                )),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "r2".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Deref {
                            value: Box::new(Expr::Ident {
                                name: "r3".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 888,
                    span: test_span(),
                },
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
    let prog = make_program(vec![main_fn]);
    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 888);
}

// ═════════════════════════════════════════════════════════════════════════════
// 2. REBORROW CHAINS WITH FUNCTION CALLS
// ═════════════════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_adv_m2_interp_reborrow_chain_function_call() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook bump_x |&jk Point r| {uwu}\n        r's x ~> r's x +_+ 10 >_<\n    {owo}\n\n    cook bump_y |&jk Point r| {uwu}\n        r's y ~> r's y +_+ 20 >_<\n    {owo}\n\n    jk mut pt ~> Point {| x: 1, y: 2 |} >_<\n    bump_x &jk pt // >_<\n    bump_y &jk pt // >_<\n    ngl pt's x >_<\n    ngl pt's y >_<\n    ";
    let (_, out) = run_interpreted_source(source);
    assert_eq!(out, vec!["11", "22"]);
}

#[test]
pub(crate) fn test_adv_m2_interp_reborrow_chain_multi_hop_subfunction() {
    let source = "\n    cook add_val |&jk d-_-b target, d-_-b delta| {uwu}\n        *target ~> *target +_+ delta >_<\n    {owo}\n\n    cook delegate_add |&jk d-_-b r, d-_-b delta| {uwu}\n        add_val &jk *r / delta // >_<\n    {owo}\n\n    jk mut counter ~> 50 >_<\n    jk mut r_init ~> &jk counter >_<\n    delegate_add &jk *r_init / 25 // >_<\n    ngl counter >_<\n    ";
    let (_, out) = run_interpreted_source(source);
    assert_eq!(out, vec!["75"]);
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_adv_m2_llvm_reborrow_chain_function_call() {
    let pt_struct = make_struct_item("Point", vec![("x", HrType::Int), ("y", HrType::Int)]);
    let modify_fn = FunctionDecl {
        name: "modify".to_string(),
        params: vec![Param {
            name: "r".into(),
            ty: HrType::RefMut(Box::new(HrType::Named("Point".to_string())), None),
            is_mutable: true,
            default_value: None,
            span: test_span(),
        }],
        return_type: Some(HrType::Void),
        body: vec![Stmt::Assignment {
            target: Box::new(Expr::FieldAccess {
                object: Box::new(Expr::Ident {
                    name: "r".into(),
                    span: test_span(),
                }),
                field: "x".into(),
                span: test_span(),
            }),
            value: Expr::BinaryOp {
                left: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "r".into(),
                        span: test_span(),
                    }),
                    field: "x".into(),
                    span: test_span(),
                }),
                op: BinOp::Add,
                right: Box::new(Expr::IntLit {
                    value: 10,
                    span: test_span(),
                }),
                span: test_span(),
            },
            span: test_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: test_span(),
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
    };

    let main_fn = make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "pt".into(),
                ty: Some(HrType::Named("Point".to_string())),
                value: Expr::StructLit {
                    name: "Point".into(),
                    fields: vec![
                        (
                            "x".into(),
                            Expr::IntLit {
                                value: 5,
                                span: test_span(),
                            },
                        ),
                        (
                            "y".into(),
                            Expr::IntLit {
                                value: 20,
                                span: test_span(),
                            },
                        ),
                    ],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::ExprStmt {
                expr: Expr::Call {
                    callee: Box::new(Expr::Ident {
                        name: "modify".into(),
                        span: test_span(),
                    }),
                    args: vec![Expr::RefMut {
                        value: Box::new(Expr::Ident {
                            name: "pt".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }],
                    labels: vec![],
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: test_span(),
                    }),
                    field: "x".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    );

    let prog = Program {
        items: vec![
            pt_struct,
            Item::Function(modify_fn),
            Item::Function(main_fn),
        ],
    };
    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 15);
}

// ═════════════════════════════════════════════════════════════════════════════
// 3. PASSING STRUCT FIELD REFERENCES INTO HELPER FUNCTIONS
// ═════════════════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_adv_m2_interp_pass_struct_field_ref_to_fn() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook increment |&jk d-_-b n| {uwu}\n        *n ~> *n +_+ 1 >_<\n    {owo}\n\n    jk mut pt ~> Point {| x: 10, y: 20 |} >_<\n    increment &jk pt's x // >_<\n    increment &jk pt's y // >_<\n    increment &jk pt's x // >_<\n    ngl pt's x >_<\n    ngl pt's y >_<\n    ";
    let (_, out) = run_interpreted_source(source);
    assert_eq!(out, vec!["12", "21"]);
}

#[test]
pub(crate) fn test_adv_m2_interp_swap_struct_fields_via_references() {
    let source = "\n    drip Pair {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    cook swap |&jk d-_-b x, &jk d-_-b y| {uwu}\n        jk temp ~> *x >_<\n        *x ~> *y >_<\n        *y ~> temp >_<\n    {owo}\n\n    jk mut p ~> Pair {| a: 111, b: 222 |} >_<\n    swap &jk p's a / &jk p's b // >_<\n    ngl p's a >_<\n    ngl p's b >_<\n    ";
    let (_, out) = run_interpreted_source(source);
    assert_eq!(out, vec!["222", "111"]);
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_adv_m2_llvm_pass_struct_field_ref_to_fn() {
    let pt_struct = make_struct_item("Point", vec![("x", HrType::Int), ("y", HrType::Int)]);
    let inc_fn = FunctionDecl {
        name: "inc".to_string(),
        params: vec![Param {
            name: "r".into(),
            ty: HrType::RefMut(Box::new(HrType::Int), None),
            is_mutable: true,
            default_value: None,
            span: test_span(),
        }],
        return_type: Some(HrType::Void),
        body: vec![Stmt::Assignment {
            target: Box::new(Expr::Deref {
                value: Box::new(Expr::Ident {
                    name: "r".into(),
                    span: test_span(),
                }),
                span: test_span(),
            }),
            value: Expr::BinaryOp {
                left: Box::new(Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                op: BinOp::Add,
                right: Box::new(Expr::IntLit {
                    value: 10,
                    span: test_span(),
                }),
                span: test_span(),
            },
            span: test_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: test_span(),
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
    };

    let main_fn = make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "pt".into(),
                ty: Some(HrType::Named("Point".to_string())),
                value: Expr::StructLit {
                    name: "Point".into(),
                    fields: vec![
                        (
                            "x".into(),
                            Expr::IntLit {
                                value: 50,
                                span: test_span(),
                            },
                        ),
                        (
                            "y".into(),
                            Expr::IntLit {
                                value: 70,
                                span: test_span(),
                            },
                        ),
                    ],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::ExprStmt {
                expr: Expr::Call {
                    callee: Box::new(Expr::Ident {
                        name: "inc".into(),
                        span: test_span(),
                    }),
                    args: vec![Expr::RefMut {
                        value: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "pt".into(),
                                span: test_span(),
                            }),
                            field: "x".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }],
                    labels: vec![],
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: test_span(),
                    }),
                    field: "x".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    );

    let prog = Program {
        items: vec![pt_struct, Item::Function(inc_fn), Item::Function(main_fn)],
    };
    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 60);
}

// ═════════════════════════════════════════════════════════════════════════════
// 4. NESTED STRUCTS, ARRAYS OF STRUCTS & REFS IN STRUCTS
// ═════════════════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_adv_m2_interp_nested_structs_three_levels() {
    let source = "\n    drip Inner {uwu}\n        d-_-b val >_<\n    {owo}\n    drip Mid {uwu}\n        Inner inner >_<\n    {owo}\n    drip Outer {uwu}\n        Mid mid >_<\n    {owo}\n\n    jk mut obj ~> Outer {| mid: Mid {| inner: Inner {| val: 100 |} |} |} >_<\n    obj's mid's inner's val ~> 999 >_<\n    ngl obj's mid's inner's val >_<\n\n    jk mut r ~> &jk obj >_<\n    r's mid's inner's val ~> 777 >_<\n    ngl obj's mid's inner's val >_<\n    ngl r's mid's inner's val >_<\n    ";
    let (_, out) = run_interpreted_source(source);
    assert_eq!(out, vec!["999", "777", "777"]);
}

#[test]
pub(crate) fn test_adv_m2_interp_array_of_structs_mutation() {
    let source = "
    drip Point {uwu}
        d-_-b x >_<
        d-_-b y >_<
    {owo}

    jk mut pts ~> [Point {| x: 1, y: 2 |}, Point {| x: 3, y: 4 |}] >_<
    pts@0's x ~> 10 >_<
    pts@1's y ~> 40 >_<
    ngl pts@0's x >_<
    ngl pts@0's y >_<
    ngl pts@1's x >_<
    ngl pts@1's y >_<
    ";
    let (_, out) = run_interpreted_source(source);
    assert_eq!(out, vec!["10", "2", "3", "40"]);
}

#[test]
pub(crate) fn test_adv_m2_interp_array_element_reference_mutation() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    jk mut pts ~> [Point {| x: 10, y: 20 |}, Point {| x: 30, y: 40 |}] >_<\n    jk mut r ~> &jk pts@1 >_<\n    r's x ~> 999 >_<\n    ngl pts@1's x >_<\n    ngl r's x >_<\n    ";
    let (_, out) = run_interpreted_source(source);
    assert_eq!(out, vec!["999", "999"]);
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_adv_m2_llvm_nested_struct_three_levels() {
    let inner_struct = make_struct_item("Inner", vec![("val", HrType::Int)]);
    let mid_struct = make_struct_item("Mid", vec![("inner", HrType::Named("Inner".to_string()))]);
    let outer_struct = make_struct_item("Outer", vec![("mid", HrType::Named("Mid".to_string()))]);

    let main_fn = make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "out".into(),
                ty: Some(HrType::Named("Outer".to_string())),
                value: Expr::StructLit {
                    name: "Outer".into(),
                    fields: vec![(
                        "mid".into(),
                        Expr::StructLit {
                            name: "Mid".into(),
                            fields: vec![(
                                "inner".into(),
                                Expr::StructLit {
                                    name: "Inner".into(),
                                    fields: vec![(
                                        "val".into(),
                                        Expr::IntLit {
                                            value: 123,
                                            span: test_span(),
                                        },
                                    )],
                                    span: test_span(),
                                },
                            )],
                            span: test_span(),
                        },
                    )],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "out".into(),
                                span: test_span(),
                            }),
                            field: "mid".into(),
                            span: test_span(),
                        }),
                        field: "inner".into(),
                        span: test_span(),
                    }),
                    field: "val".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 456,
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::FieldAccess {
                    object: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "out".into(),
                                span: test_span(),
                            }),
                            field: "mid".into(),
                            span: test_span(),
                        }),
                        field: "inner".into(),
                        span: test_span(),
                    }),
                    field: "val".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    );

    let prog = Program {
        items: vec![
            inner_struct,
            mid_struct,
            outer_struct,
            Item::Function(main_fn),
        ],
    };
    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 456);
}

// ═════════════════════════════════════════════════════════════════════════════
// 5. ALIASING CONFLICTS & BORROW CHECKER REJECTION PARITY
// ═════════════════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_adv_m2_borrow_checker_rejects_overlapping_whole_and_field_borrow() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || {uwu}\n        jk mut pt ~> Point {| x: 1, y: 2 |} >_<\n        jk rx ~> &jk pt's x >_<\n        jk rpt ~> &jk pt >_<\n        *rx ~> 10 >_<\n    {owo}\n    ";
    let errors = check_borrow_errors(source);
    assert!(
        !errors.is_empty(),
        "Borrow checker must reject borrowing &wet pt while pt.x is active"
    );
}

#[test]
pub(crate) fn test_adv_m2_borrow_checker_rejects_double_mutable_field_borrow() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || {uwu}\n        jk mut pt ~> Point {| x: 1, y: 2 |} >_<\n        jk rx1 ~> &jk pt's x >_<\n        jk rx2 ~> &jk pt's x >_<\n        *rx1 ~> 10 >_<\n        *rx2 ~> 20 >_<\n    {owo}\n    ";
    let errors = check_borrow_errors(source);
    assert!(
        !errors.is_empty(),
        "Borrow checker must reject double mutable borrow of the same field"
    );
}

#[test]
pub(crate) fn test_adv_m2_borrow_checker_accepts_disjoint_field_borrows() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || {uwu}\n        jk mut pt ~> Point {| x: 1, y: 2 |} >_<\n        jk rx ~> &jk pt's x >_<\n        jk ry ~> &jk pt's y >_<\n        *rx ~> 10 >_<\n        *ry ~> 20 >_<\n    {owo}\n    ";
    let errors = check_borrow_errors(source);
    assert!(
        errors.is_empty(),
        "Borrow checker must accept concurrent disjoint field borrows: {errors:?}"
    );
}

#[test]
pub(crate) fn test_adv_m2_borrow_checker_rejects_returning_local_field_reference() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook leak || ~> &d-_-b {uwu}\n        fr Point pt ~> Point {| x: 42, y: 84 |} >_<\n        cooked &pt's x >_<\n    {owo}\n    ";
    let errors = check_borrow_errors(source);
    assert!(
        !errors.is_empty(),
        "Borrow checker must reject returning reference to local struct field"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// 6. DIFFERENTIAL EXECUTION PARITY (INTERPRETER vs CRANELIFT vs LLVM)
// ═════════════════════════════════════════════════════════════════════════════

#[path = "submodules/challenger_m2_backend_parity_stress_tests_p2.rs"]
mod challenger_m2_backend_parity_stress_tests_p2;
