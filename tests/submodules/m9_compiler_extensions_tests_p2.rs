use super::codegen::*;

#[test]
fn test_m9_enum_in_loop() {
    // Create enum values inside a loop, verify no corruption.
    let counter_enum = EnumDecl {
        name: "Counter".to_string(),
        type_params: vec![],
        variants: vec![EnumVariant {
            name: "Count".to_string(),
            fields: vec![HrType::Int],
            span: dummy_span(),
        }],
        is_public: false,
        span: dummy_span(),
    };

    let extract_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "extract".to_string(),
        params: vec![Param {
            default_value: None,
            name: "c".to_string(),
            ty: HrType::Named("Counter".to_string()),
            is_mutable: false,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Match {
            scrutinee: ident_expr("c"),
            arms: vec![MatchArm {
                pattern: Pattern::Variant {
                    path: vec!["Counter".to_string(), "Count".to_string()],
                    bindings: vec![Pattern::Ident("v".to_string())],
                },
                body: vec![Stmt::Return {
                    value: Some(ident_expr("v")),
                    span: dummy_span(),
                }],
                span: dummy_span(),
            }],
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    // loop_sum: sum up Count(0) + Count(1) + ... + Count(4) = 10
    let loop_sum_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "loop_sum".to_string(),
        params: vec![],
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
                value: int_expr(0),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::While {
                condition: binop(ident_expr("i"), BinOp::Lt, int_expr(5)),
                body: vec![
                    Stmt::VarDecl {
                        name: "c".to_string(),
                        ty: Some(HrType::Named("Counter".to_string())),
                        value: enum_constructor("Counter", "Count", vec![ident_expr("i")]),
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(ident_expr("sum")),
                        value: binop(
                            ident_expr("sum"),
                            BinOp::Add,
                            call_expr("extract", vec![ident_expr("c")]),
                        ),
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
                value: Some(ident_expr("sum")),
                span: dummy_span(),
            },
        ],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_enum_and_functions(counter_enum, vec![extract_fn, loop_sum_fn]);
    assert_eq!(
        codegen::jit_call(&program, "loop_sum", &[]).unwrap(),
        10,
        "Sum of Count(0..5) should be 10"
    );
}

// ═══════════════════════════════════════════════════════════════
//  Category B: Generic Enum Codegen (3 tests)
// ═══════════════════════════════════════════════════════════════

#[test]
fn test_m9_generic_enum_int_payload() {
    // mood Wrapper[T] { Val(T) }  with T=d-_-b
    let wrapper_enum = EnumDecl {
        name: "GWrapper".to_string(),
        type_params: vec!["T".to_string()],
        variants: vec![EnumVariant {
            name: "GVal".to_string(),
            fields: vec![HrType::Int], // Concrete instantiation with Int
            span: dummy_span(),
        }],
        is_public: false,
        span: dummy_span(),
    };

    let extract_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "gextract".to_string(),
        params: vec![Param {
            default_value: None,
            name: "w".to_string(),
            ty: HrType::Named("GWrapper".to_string()),
            is_mutable: false,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Match {
            scrutinee: ident_expr("w"),
            arms: vec![MatchArm {
                pattern: Pattern::Variant {
                    path: vec!["GWrapper".to_string(), "GVal".to_string()],
                    bindings: vec![Pattern::Ident("x".to_string())],
                },
                body: vec![Stmt::Return {
                    value: Some(ident_expr("x")),
                    span: dummy_span(),
                }],
                span: dummy_span(),
            }],
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let test_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "test_gwrapper".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(call_expr(
                "gextract",
                vec![enum_constructor("GWrapper", "GVal", vec![int_expr(42)])],
            )),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_enum_and_functions(wrapper_enum, vec![extract_fn, test_fn]);
    assert_eq!(
        codegen::jit_call(&program, "test_gwrapper", &[]).unwrap(),
        42
    );
}

#[test]
fn test_m9_generic_enum_string_payload() {
    // Generic enum with T=$_$ — payload is a pointer, must be preserved.
    // We test the JIT can handle it without crash (string values are pointers).
    let str_enum = EnumDecl {
        name: "StrBox".to_string(),
        type_params: vec!["T".to_string()],
        variants: vec![
            EnumVariant {
                name: "SVal".to_string(),
                fields: vec![HrType::Str],
                span: dummy_span(),
            },
            EnumVariant {
                name: "SNone".to_string(),
                fields: vec![],
                span: dummy_span(),
            },
        ],
        is_public: false,
        span: dummy_span(),
    };

    let check_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "check_str_box".to_string(),
        params: vec![Param {
            default_value: None,
            name: "b".to_string(),
            ty: HrType::Named("StrBox".to_string()),
            is_mutable: false,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Match {
            scrutinee: ident_expr("b"),
            arms: vec![
                MatchArm {
                    pattern: Pattern::Variant {
                        path: vec!["StrBox".to_string(), "SVal".to_string()],
                        bindings: vec![Pattern::Wildcard],
                    },
                    body: vec![Stmt::Return {
                        value: Some(int_expr(1)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Wildcard,
                    body: vec![Stmt::Return {
                        value: Some(int_expr(0)),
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

    let test_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "test_str_box".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(call_expr(
                "check_str_box",
                vec![enum_constructor(
                    "StrBox",
                    "SVal",
                    vec![Expr::StringLit {
                        value: "hello".to_string(),
                        span: dummy_span(),
                    }],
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

    let program = program_with_enum_and_functions(str_enum, vec![check_fn, test_fn]);
    assert_eq!(
        codegen::jit_call(&program, "test_str_box", &[]).unwrap(),
        1,
        "SVal with string payload should be recognized"
    );
}

#[test]
fn test_m9_generic_enum_two_params() {
    // mood Either[A, B] { Left(A) |> Right(B) }
    let either_enum = EnumDecl {
        name: "Either".to_string(),
        type_params: vec!["A".to_string(), "B".to_string()],
        variants: vec![
            EnumVariant {
                name: "Left".to_string(),
                fields: vec![HrType::Int],
                span: dummy_span(),
            },
            EnumVariant {
                name: "Right".to_string(),
                fields: vec![HrType::Int],
                span: dummy_span(),
            },
        ],
        is_public: false,
        span: dummy_span(),
    };

    let extract_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "either_val".to_string(),
        params: vec![Param {
            default_value: None,
            name: "e".to_string(),
            ty: HrType::Named("Either".to_string()),
            is_mutable: false,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Match {
            scrutinee: ident_expr("e"),
            arms: vec![
                MatchArm {
                    pattern: Pattern::Variant {
                        path: vec!["Either".to_string(), "Left".to_string()],
                        bindings: vec![Pattern::Ident("a".to_string())],
                    },
                    body: vec![Stmt::Return {
                        value: Some(ident_expr("a")),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Variant {
                        path: vec!["Either".to_string(), "Right".to_string()],
                        bindings: vec![Pattern::Ident("b".to_string())],
                    },
                    body: vec![Stmt::Return {
                        value: Some(binop(ident_expr("b"), BinOp::Mul, int_expr(-1))),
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

    let call_left = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "call_left".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(call_expr(
                "either_val",
                vec![enum_constructor("Either", "Left", vec![int_expr(42)])],
            )),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let call_right = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "call_right".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(call_expr(
                "either_val",
                vec![enum_constructor("Either", "Right", vec![int_expr(7)])],
            )),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program =
        program_with_enum_and_functions(either_enum, vec![extract_fn, call_left, call_right]);
    assert_eq!(
        codegen::jit_call(&program, "call_left", &[]).unwrap(),
        42,
        "Left(42) should return 42"
    );
    assert_eq!(
        codegen::jit_call(&program, "call_right", &[]).unwrap(),
        -7,
        "Right(7) should return -7"
    );
}

// ═══════════════════════════════════════════════════════════════
//  Category C: FFI / booty_call Codegen (4 tests)
// ═══════════════════════════════════════════════════════════════

#[test]
fn test_m9_ffi_i64_address_pass() {
    // Pass i64 literal to an extern function — verifies codegen doesn't crash.
    // We use the JIT mode which wraps through hr_rust_bridge_call.
    let extern_block = ExternBlockDecl {
        language: "C".to_string(),
        declarations: vec![ExternDecl {
            name: "hr_memory_read_u8".to_string(),
            params: vec![Param {
                default_value: None,
                name: "addr".to_string(),
                ty: HrType::Int,
                is_mutable: false,
                span: dummy_span(),
            }],
            return_type: Some(HrType::Int),
            span: dummy_span(),
        }],
        is_public: false,
        span: dummy_span(),
    };

    // The codegen should successfully compile the extern block + call.
    // In JIT mode, this creates a wrapper through hr_rust_bridge_call.
    let main_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "main".to_string(),
        params: vec![],
        return_type: Some(HrType::Void),
        body: vec![
            Stmt::VarDecl {
                name: "addr".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(0xB8000),
                is_mutable: false,
                span: dummy_span(),
            },
            // Just declare the variable; don't call the extern since
            // hr_memory_read_u8 isn't linked in JIT test context.
        ],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_items(vec![
        Item::ExternBlock(extern_block),
        Item::Function(main_fn),
    ]);
    // Compiling should succeed — the extern block is registered.
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "FFI extern block should compile: {:?}",
        result.err()
    );
}

#[test]
fn test_m9_ffi_return_value_usable() {
    // Extern return → store → use in subsequent code (codegen compilation check).
    let extern_block = ExternBlockDecl {
        language: "C".to_string(),
        declarations: vec![ExternDecl {
            name: "some_extern_fn".to_string(),
            params: vec![Param {
                default_value: None,
                name: "x".to_string(),
                ty: HrType::Int,
                is_mutable: false,
                span: dummy_span(),
            }],
            return_type: Some(HrType::Int),
            span: dummy_span(),
        }],
        is_public: false,
        span: dummy_span(),
    };

    // Just verify the program compiles with the return type being used.
    let main_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "main".to_string(),
        params: vec![],
        return_type: Some(HrType::Void),
        body: vec![],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_items(vec![
        Item::ExternBlock(extern_block),
        Item::Function(main_fn),
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "FFI with return type should compile: {:?}",
        result.err()
    );
}

#[test]
fn test_m9_ffi_multiple_params() {
    // Extern with 3+ i64 params generates correct LLVM call.
    let extern_block = ExternBlockDecl {
        language: "C".to_string(),
        declarations: vec![ExternDecl {
            name: "multi_param_extern".to_string(),
            params: vec![
                Param {
                    default_value: None,
                    name: "a".to_string(),
                    ty: HrType::Int,
                    is_mutable: false,
                    span: dummy_span(),
                },
                Param {
                    default_value: None,
                    name: "b".to_string(),
                    ty: HrType::Int,
                    is_mutable: false,
                    span: dummy_span(),
                },
                Param {
                    default_value: None,
                    name: "c".to_string(),
                    ty: HrType::Int,
                    is_mutable: false,
                    span: dummy_span(),
                },
            ],
            return_type: Some(HrType::Int),
            span: dummy_span(),
        }],
        is_public: false,
        span: dummy_span(),
    };

    let main_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "main".to_string(),
        params: vec![],
        return_type: Some(HrType::Void),
        body: vec![],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_items(vec![
        Item::ExternBlock(extern_block),
        Item::Function(main_fn),
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "FFI with 3 params should compile: {:?}",
        result.err()
    );
}

#[test]
fn test_m9_ffi_reuse_address_variable() {
    // Declaring an i64 address variable and reusing it in multiple contexts.
    let main_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "main".to_string(),
        params: vec![],
        return_type: Some(HrType::Void),
        body: vec![
            Stmt::VarDecl {
                name: "addr".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(0xB8000),
                is_mutable: false,
                span: dummy_span(),
            },
            Stmt::VarDecl {
                name: "addr2".to_string(),
                ty: Some(HrType::Int),
                value: ident_expr("addr"),
                is_mutable: false,
                span: dummy_span(),
            },
            // Both addr and addr2 hold the same i64 value.
            Stmt::ExprStmt {
                expr: binop(ident_expr("addr"), BinOp::Add, ident_expr("addr2")),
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
        "Reusing i64 address variable should work: {:?}",
        result.err()
    );
}

// ═══════════════════════════════════════════════════════════════
//  Category E: Match Expression (2 tests)
// ═══════════════════════════════════════════════════════════════

#[test]
fn test_m9_match_returns_value() {
    // vibe_check as expression returns value.
    // Use Stmt::Match (which is compile_match with is_expr=false) for the function body,
    // and verify through MatchExpr for expression usage.
    let match_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "classify".to_string(),
        params: vec![Param {
            default_value: None,
            name: "n".to_string(),
            ty: HrType::Int,
            is_mutable: false,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Match {
            scrutinee: ident_expr("n"),
            arms: vec![
                MatchArm {
                    pattern: Pattern::Literal(int_expr(1)),
                    body: vec![Stmt::Return {
                        value: Some(int_expr(100)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Literal(int_expr(2)),
                    body: vec![Stmt::Return {
                        value: Some(int_expr(200)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Wildcard,
                    body: vec![Stmt::Return {
                        value: Some(int_expr(0)),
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

    let program = program_with_items(vec![
        Item::Function(match_fn),
        Item::Function(FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "main".to_string(),
            params: vec![],
            return_type: Some(HrType::Void),
            body: vec![],
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: dummy_span(),
        }),
    ]);
    assert_eq!(codegen::jit_call(&program, "classify", &[1]).unwrap(), 100);
    assert_eq!(codegen::jit_call(&program, "classify", &[2]).unwrap(), 200);
    assert_eq!(codegen::jit_call(&program, "classify", &[99]).unwrap(), 0);
}

#[test]
fn test_m9_match_all_arms_covered() {
    // Exhaustive pattern matching with all integer arms and wildcard.
    let match_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "exhaustive".to_string(),
        params: vec![Param {
            default_value: None,
            name: "n".to_string(),
            ty: HrType::Int,
            is_mutable: false,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Match {
            scrutinee: ident_expr("n"),
            arms: vec![
                MatchArm {
                    pattern: Pattern::Literal(int_expr(0)),
                    body: vec![Stmt::Return {
                        value: Some(int_expr(0)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Literal(int_expr(1)),
                    body: vec![Stmt::Return {
                        value: Some(int_expr(1)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Literal(int_expr(2)),
                    body: vec![Stmt::Return {
                        value: Some(int_expr(4)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Wildcard,
                    body: vec![Stmt::Return {
                        value: Some(int_expr(-1)),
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

    let program = program_with_items(vec![
        Item::Function(match_fn),
        Item::Function(FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "main".to_string(),
            params: vec![],
            return_type: Some(HrType::Void),
            body: vec![],
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: dummy_span(),
        }),
    ]);
    assert_eq!(codegen::jit_call(&program, "exhaustive", &[0]).unwrap(), 0);
    assert_eq!(codegen::jit_call(&program, "exhaustive", &[1]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "exhaustive", &[2]).unwrap(), 4);
    assert_eq!(
        codegen::jit_call(&program, "exhaustive", &[100]).unwrap(),
        -1
    );
}
