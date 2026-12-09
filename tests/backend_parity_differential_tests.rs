//! E2E Test Suite: Compiler Backend Parity, Differential Execution & Optimizer Pipeline
//!
//! Covers PROJECT.md Features 8–12 and Feature 15 across Tiers 1, 2, and 3:
//! - Tier 1: Backend Feature Coverage (Interpreter, LLVM Native, Cranelift JIT, Optimizer)
//! - Tier 2: Boundary & Corner Cases (Deep recursion, empty structs, strength reduction, zero-trip loops)
//! - Tier 3: 3-Way Differential Execution Harness (Bit-identical output across engines)

use std::process::Command;

use hr_lang::{
    ast::{types::HrType, BinOp, Expr, FunctionDecl, Item, Program, Stmt},
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    optimizer,
    parser::parse,
    span::Span,
};
#[cfg(feature = "codegen")]
use hr_lang::{
    ast::{FieldDecl, Param, StructDecl},
    codegen,
};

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

pub(crate) fn test_span() -> Span {
    Span::new(1, 1, 0, 0)
}

pub(crate) fn assert_int_lit(expr: &Expr, expected: i64) {
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(*value, expected),
        other => panic!("Expected IntLit({expected}), found {other:?}"),
    }
}

pub(crate) fn assert_ident(expr: &Expr, expected: &str) {
    match expr {
        Expr::Ident { name, .. } => assert_eq!(name, expected),
        other => panic!("Expected Ident({expected}), found {other:?}"),
    }
}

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

pub(crate) fn make_program(funcs: Vec<FunctionDecl>) -> Program {
    Program {
        items: funcs.into_iter().map(Item::Function).collect(),
    }
}

pub(crate) fn run_interpreted_source(src: &str) -> (Value, Vec<String>) {
    let tokens = tokenize(src).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("Interpreter failed");
    (val, env.get_output().to_vec())
}

// ═════════════════════════════════════════════════════════════════════════════
// TIER 1: FEATURE COVERAGE (>=5 tests per feature)
// ═════════════════════════════════════════════════════════════════════════════

// ── Feature 8: Interpreter Reference & Pointer Semantics ────────────────────

#[test]
pub(crate) fn test_tier1_feat8_interp_immutable_ref_deref_read() {
    let (val, out) = run_interpreted_source("fr d-_-b x ~> 42 >_< fr d-_-b r ~> &x >_< ngl *r >_<");
    assert_eq!(out, vec!["42"]);
    assert!(matches!(val, Value::Void));
}

#[test]
pub(crate) fn test_tier1_feat8_interp_mutable_ref_creation_and_deref() {
    let (_, out) = run_interpreted_source("jk x ~> 100 >_< jk r ~> &jk x >_< ngl *r >_<");
    assert_eq!(out, vec!["100"]);
}

#[test]
pub(crate) fn test_tier1_feat8_interp_ref_display_formats() {
    let (_, out) = run_interpreted_source(
        "fr d-_-b a ~> 10 >_< jk b ~> 20 >_< fr d-_-b r1 ~> &a >_< jk r2 ~> &jk b >_< ngl r1 >_< ngl r2 >_<",
    );
    assert_eq!(out, vec!["&10", "&jk 20"]);
}

#[test]
pub(crate) fn test_tier1_feat8_interp_multiple_references_read_consistent() {
    let (_, out) = run_interpreted_source(
        "fr d-_-b x ~> 77 >_< fr d-_-b r1 ~> &x >_< fr d-_-b r2 ~> &x >_< ngl *r1 >_< ngl *r2 >_<",
    );
    assert_eq!(out, vec!["77", "77"]);
}

#[test]
pub(crate) fn test_tier1_feat8_interp_ref_to_string_and_array() {
    let (_, out) = run_interpreted_source(
        "fr d-_-b s ~> {{hr-os}} >_< fr d-_-b rs ~> &s >_< fr d-_-b arr ~> [1, 2] >_< fr d-_-b ra ~> &arr >_< ngl *rs >_< ngl *ra >_<",
    );
    assert_eq!(out, vec!["hr-os", "[1, 2]"]);
}

// ── Feature 9: LLVM Native Codegen Reference & GEP Semantics ────────────────

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_tier1_feat9_llvm_basic_arithmetic_jit() {
    let prog = make_program(vec![make_main_fn(
        vec![Stmt::Return {
            value: Some(Expr::BinaryOp {
                left: Box::new(Expr::IntLit {
                    value: 15,
                    span: test_span(),
                }),
                op: BinOp::Add,
                right: Box::new(Expr::IntLit {
                    value: 27,
                    span: test_span(),
                }),
                span: test_span(),
            }),
            span: test_span(),
        }],
        Some(HrType::Int),
    )]);

    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 42);
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_tier1_feat9_llvm_conditional_branch_jit() {
    let prog = make_program(vec![make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "flag".into(),
                ty: Some(HrType::Bool),
                value: Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::If {
                condition: Expr::Ident {
                    name: "flag".into(),
                    span: test_span(),
                },
                then_body: vec![Stmt::Return {
                    value: Some(Expr::IntLit {
                        value: 100,
                        span: test_span(),
                    }),
                    span: test_span(),
                }],
                else_if_clauses: vec![],
                else_body: Some(vec![Stmt::Return {
                    value: Some(Expr::IntLit {
                        value: 200,
                        span: test_span(),
                    }),
                    span: test_span(),
                }]),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    )]);

    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 100);
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_tier1_feat9_llvm_while_loop_accumulator_jit() {
    let prog = make_program(vec![make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "sum".into(),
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
                    value: 1,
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
                    op: BinOp::Le,
                    right: Box::new(Expr::IntLit {
                        value: 5,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                body: vec![
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "sum".into(),
                            span: test_span(),
                        }),
                        value: Expr::BinaryOp {
                            left: Box::new(Expr::Ident {
                                name: "sum".into(),
                                span: test_span(),
                            }),
                            op: BinOp::Add,
                            right: Box::new(Expr::Ident {
                                name: "i".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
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
                    name: "sum".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    )]);

    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 15); // 1 + 2 + 3 + 4 + 5 = 15
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_tier1_feat9_llvm_function_call_trampoline_jit() {
    let helper_fn = FunctionDecl {
        name: "square".to_string(),
        params: vec![Param {
            name: "n".into(),
            ty: HrType::Int,
            is_mutable: false,
            default_value: None,
            span: test_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(Expr::BinaryOp {
                left: Box::new(Expr::Ident {
                    name: "n".into(),
                    span: test_span(),
                }),
                op: BinOp::Mul,
                right: Box::new(Expr::Ident {
                    name: "n".into(),
                    span: test_span(),
                }),
                span: test_span(),
            }),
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
        vec![Stmt::Return {
            value: Some(Expr::Call {
                callee: Box::new(Expr::Ident {
                    name: "square".into(),
                    span: test_span(),
                }),
                args: vec![Expr::IntLit {
                    value: 7,
                    span: test_span(),
                }],
                labels: vec![],
                span: test_span(),
            }),
            span: test_span(),
        }],
        Some(HrType::Int),
    );

    let prog = make_program(vec![helper_fn, main_fn]);
    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 49);
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_tier1_feat9_llvm_bitwise_operators_jit() {
    let prog = make_program(vec![make_main_fn(
        vec![Stmt::Return {
            value: Some(Expr::BinaryOp {
                left: Box::new(Expr::BinaryOp {
                    left: Box::new(Expr::IntLit {
                        value: 0b1100,
                        span: test_span(),
                    }),
                    op: BinOp::BitAnd,
                    right: Box::new(Expr::IntLit {
                        value: 0b1010,
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                op: BinOp::BitOr,
                right: Box::new(Expr::IntLit {
                    value: 0b0001,
                    span: test_span(),
                }),
                span: test_span(),
            }),
            span: test_span(),
        }],
        Some(HrType::Int),
    )]);

    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 0b1001); // (0b1100 & 0b1010) | 0b0001 = 0b1000 | 1 = 9
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_tier1_feat9_llvm_immutable_ref_deref_read() {
    let main_fn = make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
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
            Stmt::Return {
                value: Some(Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r".into(),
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
    assert_eq!(res, 42);
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_tier1_feat9_llvm_mutable_ref_deref_store() {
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
                name: "r".into(),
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
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r".into(),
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
    assert_eq!(res, 100);
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_tier1_feat9_llvm_fn_param_ref_mutation() {
    let incr_fn = FunctionDecl {
        name: "incr".to_string(),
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
                    value: 1,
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
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 41,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::ExprStmt {
                expr: Expr::Call {
                    callee: Box::new(Expr::Ident {
                        name: "incr".into(),
                        span: test_span(),
                    }),
                    args: vec![Expr::RefMut {
                        value: Box::new(Expr::Ident {
                            name: "x".into(),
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
                value: Some(Expr::Ident {
                    name: "x".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    );

    let prog = make_program(vec![incr_fn, main_fn]);
    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 42);
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_tier1_feat9_llvm_native_struct_field_mutation() {
    let pt_struct = make_struct_item("Point", vec![("x", HrType::Int), ("y", HrType::Int)]);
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
                                value: 10,
                                span: test_span(),
                            },
                        ),
                    ],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: test_span(),
                    }),
                    field: "x".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 42,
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
        items: vec![pt_struct, Item::Function(main_fn)],
    };
    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 42);
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_tier1_feat9_llvm_ref_to_struct_field_mutation() {
    let pt_struct = make_struct_item("Point", vec![("x", HrType::Int), ("y", HrType::Int)]);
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
                                value: 10,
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
            Stmt::VarDecl {
                name: "ry".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "pt".into(),
                            span: test_span(),
                        }),
                        field: "y".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "ry".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 88,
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
                    field: "y".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    );

    let prog = Program {
        items: vec![pt_struct, Item::Function(main_fn)],
    };
    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 88);
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_tier1_feat9_llvm_nested_struct_field_gep() {
    let pt_struct = make_struct_item("Point", vec![("x", HrType::Int), ("y", HrType::Int)]);
    let rect_struct = make_struct_item(
        "Rect",
        vec![
            ("origin", HrType::Named("Point".to_string())),
            ("width", HrType::Int),
        ],
    );
    let main_fn = make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "r".into(),
                ty: Some(HrType::Named("Rect".to_string())),
                value: Expr::StructLit {
                    name: "Rect".into(),
                    fields: vec![
                        (
                            "origin".into(),
                            Expr::StructLit {
                                name: "Point".into(),
                                fields: vec![
                                    (
                                        "x".into(),
                                        Expr::IntLit {
                                            value: 1,
                                            span: test_span(),
                                        },
                                    ),
                                    (
                                        "y".into(),
                                        Expr::IntLit {
                                            value: 2,
                                            span: test_span(),
                                        },
                                    ),
                                ],
                                span: test_span(),
                            },
                        ),
                        (
                            "width".into(),
                            Expr::IntLit {
                                value: 100,
                                span: test_span(),
                            },
                        ),
                    ],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "r".into(),
                            span: test_span(),
                        }),
                        field: "origin".into(),
                        span: test_span(),
                    }),
                    field: "x".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 99,
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::FieldAccess {
                    object: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "r".into(),
                            span: test_span(),
                        }),
                        field: "origin".into(),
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
        items: vec![pt_struct, rect_struct, Item::Function(main_fn)],
    };
    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 99);
}

#[test]
#[cfg(feature = "codegen")]
pub(crate) fn test_tier1_feat9_llvm_multi_level_deref() {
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
            Stmt::Return {
                value: Some(Expr::Deref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r2".into(),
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
pub(crate) fn test_tier1_feat9_llvm_pass_struct_ref_mut() {
    let pt_struct = make_struct_item("Point", vec![("x", HrType::Int), ("y", HrType::Int)]);
    let set_point_fn = FunctionDecl {
        name: "set_point".to_string(),
        params: vec![Param {
            name: "p".into(),
            ty: HrType::RefMut(Box::new(HrType::Named("Point".to_string())), None),
            is_mutable: true,
            default_value: None,
            span: test_span(),
        }],
        return_type: Some(HrType::Void),
        body: vec![
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "p".into(),
                        span: test_span(),
                    }),
                    field: "x".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 33,
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "p".into(),
                        span: test_span(),
                    }),
                    field: "y".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 44,
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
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
                                value: 1,
                                span: test_span(),
                            },
                        ),
                        (
                            "y".into(),
                            Expr::IntLit {
                                value: 2,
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
                        name: "set_point".into(),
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
                value: Some(Expr::BinaryOp {
                    left: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "pt".into(),
                            span: test_span(),
                        }),
                        field: "x".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Add,
                    right: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "pt".into(),
                            span: test_span(),
                        }),
                        field: "y".into(),
                        span: test_span(),
                    }),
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
            Item::Function(set_point_fn),
            Item::Function(main_fn),
        ],
    };
    let res = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(res, 77);
}

// ── Feature 10: Cranelift JIT Codegen Structs & References ──────────────────

#[test]
pub(crate) fn test_tier1_feat10_cranelift_workspace_compilation() {
    let use_offline = std::env::var("CARGO_NET_OFFLINE").as_deref() == Ok("true")
        || std::path::Path::new("target/.cargo_home_mirror").exists();
    let mut cmd = Command::new("cargo");
    cmd.arg("test");
    if use_offline {
        cmd.arg("--offline");
    }
    let output = cmd
        .args([
            "-j",
            "2",
            "--manifest-path",
            "hr-codegen-cl/Cargo.toml",
            "--",
            "--test-threads=2",
        ])
        .output()
        .expect("Failed to execute cargo test for hr-codegen-cl");

    assert!(
        output.status.success(),
        "Cranelift backend test runner failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
pub(crate) fn test_tier1_feat10_cranelift_manifest_presence() {
    let cargo_toml = std::fs::read_to_string("hr-codegen-cl/Cargo.toml")
        .expect("Failed to read hr-codegen-cl/Cargo.toml");
    assert!(cargo_toml.contains("name = \"hr-codegen-cl\""));
    assert!(cargo_toml.contains("cranelift-codegen"));
}

#[test]
pub(crate) fn test_tier1_feat10_cranelift_frontend_integration() {
    let lib_src = std::fs::read_to_string("hr-codegen-cl/src/lib.rs")
        .expect("Failed to read hr-codegen-cl/src/lib.rs");
    assert!(lib_src.contains("pub fn compile("));
    assert!(lib_src.contains("pub fn compile_jit("));
    assert!(lib_src.contains("pub struct SymbolTable"));
}

#[test]
pub(crate) fn test_tier1_feat10_cranelift_no_std_compliance() {
    let lib_src = std::fs::read_to_string("hr-codegen-cl/src/lib.rs")
        .expect("Failed to read hr-codegen-cl/src/lib.rs");
    assert!(
        lib_src.contains("#![no_std]"),
        "Cranelift backend must be #![no_std]"
    );
}

#[test]
pub(crate) fn test_tier1_feat10_cranelift_compiled_module_struct() {
    let lib_src = std::fs::read_to_string("hr-codegen-cl/src/lib.rs")
        .expect("Failed to read hr-codegen-cl/src/lib.rs");
    assert!(lib_src.contains("pub struct CompiledModule"));
}

// ── Feature 11: Optimizer Pipeline Integration ──────────────────────────────

#[path = "submodules/backend_parity_differential_tests_p2.rs"]
mod backend_parity_differential_tests_p2;
