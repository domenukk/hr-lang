use super::codegen::*;

/// C8: Enum with unit variants (no payload) used in a match returning discriminant-like values.
#[test]
fn test_m10_enum_variant_no_payload() {
    let season_enum = EnumDecl {
        name: "Season".to_string(),
        type_params: vec![],
        variants: vec![
            EnumVariant {
                name: "Spring".to_string(),
                fields: vec![],
                span: dummy_span(),
            },
            EnumVariant {
                name: "Summer".to_string(),
                fields: vec![],
                span: dummy_span(),
            },
            EnumVariant {
                name: "Autumn".to_string(),
                fields: vec![],
                span: dummy_span(),
            },
            EnumVariant {
                name: "Winter".to_string(),
                fields: vec![],
                span: dummy_span(),
            },
        ],
        is_public: false,
        span: dummy_span(),
    };

    let temp_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "temp".to_string(),
        params: vec![Param {
            name: "s".to_string(),
            ty: HrType::Named("Season".to_string()),
            is_mutable: false,
            default_value: None,

            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Match {
            scrutinee: ident_expr("s"),
            arms: vec![
                MatchArm {
                    pattern: Pattern::Variant {
                        path: vec!["Season".to_string(), "Spring".to_string()],
                        bindings: vec![],
                    },
                    body: vec![Stmt::Return {
                        value: Some(int_expr(15)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Variant {
                        path: vec!["Season".to_string(), "Summer".to_string()],
                        bindings: vec![],
                    },
                    body: vec![Stmt::Return {
                        value: Some(int_expr(30)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Variant {
                        path: vec!["Season".to_string(), "Autumn".to_string()],
                        bindings: vec![],
                    },
                    body: vec![Stmt::Return {
                        value: Some(int_expr(10)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Variant {
                        path: vec!["Season".to_string(), "Winter".to_string()],
                        bindings: vec![],
                    },
                    body: vec![Stmt::Return {
                        value: Some(int_expr(-5)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
            ],
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let call_winter = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "call_winter".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(call_expr("temp", vec![path_expr(vec!["Season", "Winter"])])),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_enum_and_functions(season_enum, vec![temp_fn, call_winter]);
    assert_eq!(codegen::jit_call(&program, "call_winter", &[]).unwrap(), -5);
}

// ═══════════════════════════════════════════════════════════════
//  C12-C17: Control flow, nested calls, strings, arrays, casts
// ═══════════════════════════════════════════════════════════════

/// C12: If/else as statement returning value via both branches.
#[test]
fn test_m10_if_else_expression_codegen() {
    let abs_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "abs_val".to_string(),
        params: vec![Param {
            name: "n".to_string(),
            ty: HrType::Int,
            is_mutable: false,
            default_value: None,

            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::If {
            condition: binop(ident_expr("n"), BinOp::Ge, int_expr(0)),
            then_body: vec![Stmt::Return {
                value: Some(ident_expr("n")),
                span: dummy_span(),
            }],
            else_if_clauses: vec![],
            else_body: Some(vec![Stmt::Return {
                value: Some(binop(int_expr(0), BinOp::Sub, ident_expr("n"))),
                span: dummy_span(),
            }]),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_items(vec![Item::Function(abs_fn)]);
    assert_eq!(codegen::jit_call(&program, "abs_val", &[5]).unwrap(), 5);
    assert_eq!(codegen::jit_call(&program, "abs_val", &[-3]).unwrap(), 3);
    assert_eq!(codegen::jit_call(&program, "abs_val", &[0]).unwrap(), 0);
}

/// C13: Loop (yolo) with early return via a condition — tests loop termination.
#[test]
fn test_m10_loop_with_early_return() {
    // Use a while loop with a condition that returns from within the body
    // to simulate loop-with-break semantics.
    let find_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "find_sum_threshold".to_string(),
        params: vec![Param {
            name: "threshold".to_string(),
            ty: HrType::Int,
            is_mutable: false,
            default_value: None,

            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![
            Stmt::VarDecl {
                name: "sum".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(0),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::VarDecl {
                name: "i".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(1),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::While {
                condition: binop(ident_expr("sum"), BinOp::Lt, ident_expr("threshold")),
                body: vec![
                    Stmt::Assignment {
                        target: Box::new(ident_expr("sum")),
                        value: binop(ident_expr("sum"), BinOp::Add, ident_expr("i")),
                        span: dummy_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(ident_expr("i")),
                        value: binop(ident_expr("i"), BinOp::Add, int_expr(1)),
                        span: dummy_span(),
                    },
                ],
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(ident_expr("i")),
                span: dummy_span(),
            },
        ],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_items(vec![Item::Function(find_fn)]);
    // threshold=10: sum=0+1+2+3+4=10 (>=10), i=5 after final increment
    let result = codegen::jit_call(&program, "find_sum_threshold", &[10]).unwrap();
    assert_eq!(result, 5, "Should iterate until sum >= 10, i will be 5");
}

/// C14: Nested function calls f(g(h(x))).
#[test]
fn test_m10_nested_function_calls() {
    let inc_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "inc".to_string(),
        params: vec![Param {
            name: "x".to_string(),
            ty: HrType::Int,
            is_mutable: false,
            default_value: None,

            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(binop(ident_expr("x"), BinOp::Add, int_expr(1))),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let triple_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "triple".to_string(),
        params: vec![Param {
            name: "x".to_string(),
            ty: HrType::Int,
            is_mutable: false,
            default_value: None,

            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(binop(ident_expr("x"), BinOp::Mul, int_expr(3))),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    // nested(x) = inc(triple(inc(x)))
    let nested_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "nested".to_string(),
        params: vec![Param {
            name: "x".to_string(),
            ty: HrType::Int,
            is_mutable: false,
            default_value: None,

            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(call_expr(
                "inc",
                vec![call_expr(
                    "triple",
                    vec![call_expr("inc", vec![ident_expr("x")])],
                )],
            )),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_items(vec![
        Item::Function(inc_fn),
        Item::Function(triple_fn),
        Item::Function(nested_fn),
    ]);
    // nested(4) = inc(triple(inc(4))) = inc(triple(5)) = inc(15) = 16
    assert_eq!(codegen::jit_call(&program, "nested", &[4]).unwrap(), 16);
}

/// C15: String concatenation via `o_o` operator — verifies JIT compile_concat.
#[test]
fn test_m10_string_concat_codegen() {
    // Compile a program that concatenates two strings; since JIT returns i64,
    // we test that the compilation succeeds without error.
    let main_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "main".to_string(),
        params: vec![],
        return_type: Some(HrType::Void),
        body: vec![
            Stmt::VarDecl {
                name: "greeting".to_string(),
                ty: Some(HrType::Str),
                value: binop(
                    Expr::StringLit {
                        value: "hello ".to_string(),
                        span: dummy_span(),
                    },
                    BinOp::Concat,
                    Expr::StringLit {
                        value: "world".to_string(),
                        span: dummy_span(),
                    },
                ),
                is_mutable: false,
                span: dummy_span(),
            },
            Stmt::Print {
                expr: ident_expr("greeting"),
                span: dummy_span(),
            },
        ],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_items(vec![Item::Function(main_fn)]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "String concat should compile: {:?}",
        result.err()
    );
}

/// C16: Array creation and index access — verifies JIT compile_array_lit + compile_index.
#[test]
fn test_m10_array_index_codegen() {
    let main_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "main".to_string(),
        params: vec![],
        return_type: Some(HrType::Void),
        body: vec![
            Stmt::VarDecl {
                name: "arr".to_string(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![int_expr(10), int_expr(20), int_expr(30)],
                    span: dummy_span(),
                },
                is_mutable: false,
                span: dummy_span(),
            },
            Stmt::VarDecl {
                name: "elem".to_string(),
                ty: Some(HrType::Int),
                value: Expr::Index {
                    object: Box::new(ident_expr("arr")),
                    index: Box::new(int_expr(1)),
                    span: dummy_span(),
                },
                is_mutable: false,
                span: dummy_span(),
            },
            Stmt::Print {
                expr: ident_expr("elem"),
                span: dummy_span(),
            },
        ],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_items(vec![Item::Function(main_fn)]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "Array index should compile: {:?}",
        result.err()
    );
}

/// C17: Integer to float cast — verifies JIT compile_cast.
#[test]
fn test_m10_type_cast_int_to_float() {
    let main_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "main".to_string(),
        params: vec![],
        return_type: Some(HrType::Void),
        body: vec![
            Stmt::VarDecl {
                name: "x".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(42),
                is_mutable: false,
                span: dummy_span(),
            },
            Stmt::VarDecl {
                name: "y".to_string(),
                ty: Some(HrType::Float),
                value: Expr::Cast {
                    value: Box::new(ident_expr("x")),
                    target_type: HrType::Float,
                    span: dummy_span(),
                },
                is_mutable: false,
                span: dummy_span(),
            },
            Stmt::Print {
                expr: ident_expr("y"),
                span: dummy_span(),
            },
        ],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_items(vec![Item::Function(main_fn)]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok(), "Cast should compile: {:?}", result.err());
}
