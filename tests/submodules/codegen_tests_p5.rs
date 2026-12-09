use super::*;

#[test]
fn test_codegen_print_multiple_integers() {
    let program = program_with_main(vec![
        Stmt::Print {
            expr: int_expr(1),
            span: dummy_span(),
        },
        Stmt::Print {
            expr: int_expr(2),
            span: dummy_span(),
        },
        Stmt::Print {
            expr: int_expr(3),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

// ── Cast: int to float ──────────────────────────────────────────

#[test]
fn test_codegen_cast_int_to_float() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "x".to_string(),
            ty: Some(HrType::Int),
            value: int_expr(42),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::ExprStmt {
            expr: Expr::Cast {
                value: Box::new(ident_expr("x")),
                target_type: HrType::Float,
                span: dummy_span(),
            },
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "Cast int to float failed: {:?}",
        result.err()
    );
}

// ── Struct and Tuple tests ─────────────────────────────────────

#[test]
fn test_jit_call_struct_creation_and_field_access() {
    let f = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "check_struct".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![
            Stmt::VarDecl {
                name: "p".to_string(),
                ty: Some(HrType::Named("Point".to_string())),
                value: Expr::StructLit {
                    name: "Point".to_string(),
                    fields: vec![
                        (
                            "x".to_string(),
                            Expr::StringLit {
                                value: "hello".to_string(),
                                span: dummy_span(),
                            },
                        ),
                        (
                            "y".to_string(),
                            Expr::StringLit {
                                value: "world".to_string(),
                                span: dummy_span(),
                            },
                        ),
                    ],
                    span: dummy_span(),
                },
                is_mutable: false,
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(binop(
                    Expr::FieldAccess {
                        object: Box::new(ident_expr("p")),
                        field: "x".to_string(),
                        span: dummy_span(),
                    },
                    BinOp::Eq,
                    Expr::StringLit {
                        value: "hello".to_string(),
                        span: dummy_span(),
                    },
                )),
                span: dummy_span(),
            },
        ],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };
    let program = program_with_function(f);
    let result = codegen::jit_call(&program, "check_struct", &[]);
    assert_eq!(result.unwrap(), 1); // should return true (1)
}

#[test]
fn test_jit_call_struct_field_mutation() {
    let f = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "check_struct_mutation".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![
            Stmt::VarDecl {
                name: "p".to_string(),
                ty: Some(HrType::Named("Point".to_string())),
                value: Expr::StructLit {
                    name: "Point".to_string(),
                    fields: vec![(
                        "x".to_string(),
                        Expr::StringLit {
                            value: "hello".to_string(),
                            span: dummy_span(),
                        },
                    )],
                    span: dummy_span(),
                },
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(ident_expr("p")),
                    field: "x".to_string(),
                    span: dummy_span(),
                }),
                value: Expr::StringLit {
                    value: "mutated".to_string(),
                    span: dummy_span(),
                },
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(binop(
                    Expr::FieldAccess {
                        object: Box::new(ident_expr("p")),
                        field: "x".to_string(),
                        span: dummy_span(),
                    },
                    BinOp::Eq,
                    Expr::StringLit {
                        value: "mutated".to_string(),
                        span: dummy_span(),
                    },
                )),
                span: dummy_span(),
            },
        ],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };
    let program = program_with_function(f);
    let result = codegen::jit_call(&program, "check_struct_mutation", &[]);
    assert_eq!(result.unwrap(), 1); // should return true (1)
}

#[test]
fn test_jit_call_tuple_creation_and_access() {
    let f = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "check_tuple".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![
            Stmt::VarDecl {
                name: "t".to_string(),
                ty: Some(HrType::Tuple(vec![HrType::Int, HrType::Float])),
                value: Expr::TupleLit {
                    elements: vec![int_expr(42), float_expr(3.15)],
                    span: dummy_span(),
                },
                is_mutable: false,
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(Expr::FieldAccess {
                    object: Box::new(ident_expr("t")),
                    field: "0".to_string(),
                    span: dummy_span(),
                }),
                span: dummy_span(),
            },
        ],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };
    let program = program_with_function(f);
    let result = codegen::jit_call(&program, "check_tuple", &[]);
    assert_eq!(result.unwrap(), 42); // should return 42
}

fn program_with_enum_and_functions(
    enum_decl: hr_lang::ast::EnumDecl,
    functions: Vec<FunctionDecl>,
) -> Program {
    let mut items = vec![Item::Enum(enum_decl)];
    for f in functions {
        items.push(Item::Function(f));
    }
    items.push(Item::Function(FunctionDecl {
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
    }));
    Program { items }
}

#[test]
fn test_codegen_enum_tag_matching() {
    use hr_lang::ast::{EnumDecl, EnumVariant, MatchArm, Pattern};

    let color_enum = EnumDecl {
        name: "Color".to_string(),
        type_params: vec![],
        variants: vec![
            EnumVariant {
                name: "Red".to_string(),
                fields: vec![],
                span: dummy_span(),
            },
            EnumVariant {
                name: "Green".to_string(),
                fields: vec![],
                span: dummy_span(),
            },
            EnumVariant {
                name: "Blue".to_string(),
                fields: vec![],
                span: dummy_span(),
            },
        ],
        is_public: false,
        span: dummy_span(),
    };

    let test_match_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "test_match".to_string(),
        params: vec![Param {
            name: "c".to_string(),
            ty: HrType::Named("Color".to_string()),
            is_mutable: false,
            default_value: None,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Match {
            scrutinee: ident_expr("c"),
            arms: vec![
                MatchArm {
                    pattern: Pattern::Variant {
                        path: vec!["Color".to_string(), "Red".to_string()],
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
                        path: vec!["Color".to_string(), "Green".to_string()],
                        bindings: vec![],
                    },
                    body: vec![Stmt::Return {
                        value: Some(int_expr(20)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Variant {
                        path: vec!["Color".to_string(), "Blue".to_string()],
                        bindings: vec![],
                    },
                    body: vec![Stmt::Return {
                        value: Some(int_expr(30)),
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

    let call_green_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "call_green".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(Expr::Call {
                callee: Box::new(ident_expr("test_match")),
                args: vec![Expr::PathExpr {
                    segments: vec!["Color".to_string(), "Green".to_string()],
                    span: dummy_span(),
                }],
                labels: vec![],
                span: dummy_span(),
            }),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_enum_and_functions(color_enum, vec![test_match_fn, call_green_fn]);
    let result = codegen::jit_call(&program, "call_green", &[]);
    assert_eq!(result.unwrap(), 20);
}

#[test]
fn test_codegen_enum_payload_destructuring() {
    use hr_lang::ast::{EnumDecl, EnumVariant, MatchArm, Pattern};

    let shape_enum = EnumDecl {
        name: "Shape".to_string(),
        type_params: vec![],
        variants: vec![
            EnumVariant {
                name: "Circle".to_string(),
                fields: vec![HrType::Int],
                span: dummy_span(),
            },
            EnumVariant {
                name: "Rect".to_string(),
                fields: vec![HrType::Int, HrType::Int],
                span: dummy_span(),
            },
        ],
        is_public: false,
        span: dummy_span(),
    };

    let test_match_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "test_match".to_string(),
        params: vec![Param {
            name: "s".to_string(),
            ty: HrType::Named("Shape".to_string()),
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
                        path: vec!["Shape".to_string(), "Circle".to_string()],
                        bindings: vec![Pattern::Ident("r".to_string())],
                    },
                    body: vec![Stmt::Return {
                        value: Some(ident_expr("r")),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Variant {
                        path: vec!["Shape".to_string(), "Rect".to_string()],
                        bindings: vec![
                            Pattern::Ident("w".to_string()),
                            Pattern::Ident("h".to_string()),
                        ],
                    },
                    body: vec![Stmt::Return {
                        value: Some(binop(ident_expr("w"), BinOp::Add, ident_expr("h"))),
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

    let call_circle_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "call_circle".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(Expr::Call {
                callee: Box::new(ident_expr("test_match")),
                args: vec![Expr::Call {
                    callee: Box::new(Expr::PathExpr {
                        segments: vec!["Shape".to_string(), "Circle".to_string()],
                        span: dummy_span(),
                    }),
                    args: vec![int_expr(42)],
                    labels: vec![],
                    span: dummy_span(),
                }],
                labels: vec![],
                span: dummy_span(),
            }),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let call_rect_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "call_rect".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(Expr::Call {
                callee: Box::new(ident_expr("test_match")),
                args: vec![Expr::Call {
                    callee: Box::new(Expr::PathExpr {
                        segments: vec!["Shape".to_string(), "Rect".to_string()],
                        span: dummy_span(),
                    }),
                    args: vec![int_expr(10), int_expr(20)],
                    labels: vec![],
                    span: dummy_span(),
                }],
                labels: vec![],
                span: dummy_span(),
            }),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_enum_and_functions(
        shape_enum,
        vec![test_match_fn, call_circle_fn, call_rect_fn],
    );

    let result_circle = codegen::jit_call(&program, "call_circle", &[]);
    assert_eq!(result_circle.unwrap(), 42);

    let result_rect = codegen::jit_call(&program, "call_rect", &[]);
    assert_eq!(result_rect.unwrap(), 30);
}

#[test]
fn test_codegen_inline_module_namespaces() {
    let src = r#"
        pride utils {uwu}
            cook greet || ~> d-_-b {uwu}
                cooked 42 >_<
            {owo}
        {owo}
        cook main || ~> d-_-b {uwu}
            cooked utils' greet // >_<
        {owo}
    "#;
    let tokens = hr_lang::lexer::tokenize(src).expect("lexer failed");
    let program = hr_lang::parser::parse(tokens).expect("parser failed");
    let result = codegen::jit_run(&program);
    assert!(result.is_ok(), "JIT run failed: {:?}", result.err());
    assert_eq!(result.unwrap(), 42);
}

#[test]
fn test_codegen_inline_module_imports() {
    let src = r#"
        pride utils {uwu}
            cook greet || ~> d-_-b {uwu}
                cooked 100 >_<
            {owo}
        {owo}
        tax utils >_<
        cook main || ~> d-_-b {uwu}
            cooked greet // >_<
        {owo}
    "#;
    let tokens = hr_lang::lexer::tokenize(src).expect("lexer failed");
    let program = hr_lang::parser::parse(tokens).expect("parser failed");
    let result = codegen::jit_run(&program);
    assert!(result.is_ok(), "JIT run failed: {:?}", result.err());
    assert_eq!(result.unwrap(), 100);
}

#[test]
fn test_codegen_file_module_imports() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("hr_codegen_test_module_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp codegen module dir");
    let module_path = dir.join("helpers.hr");
    let mut f = std::fs::File::create(&module_path).expect("create temp file");
    write!(
        f,
        "cook helper_func || ~> d-_-b {{uwu}} cooked 500 >_< {{owo}}"
    )
    .unwrap();
    drop(f);

    let src = r#"
        tax helpers >_<
        cook main || ~> d-_-b {uwu}
            cooked helper_func // >_<
        {owo}
    "#;

    let tokens = hr_lang::lexer::tokenize(src).expect("lexer failed");
    let program = hr_lang::parser::parse(tokens).expect("parser failed");

    let result = codegen::jit_run_with_search_path(&program, dir.clone());
    std::fs::remove_dir_all(&dir).expect("cleanup temp codegen module dir");

    assert!(result.is_ok(), "JIT run failed: {:?}", result.err());
    assert_eq!(result.unwrap(), 500);
}

#[test]
fn test_codegen_booty_call_jit() {
    // Register a Rust bridge function
    hr_lang::stdlib::rust_bridge::register("custom_rust_multiply", |args| {
        if args.len() == 2 {
            if let (
                hr_lang::interpreter::value::Value::Int(a),
                hr_lang::interpreter::value::Value::Int(b),
            ) = (&args[0], &args[1])
            {
                return Ok(hr_lang::interpreter::value::Value::Int(a * b));
            }
        }
        Err("Invalid arguments".to_string())
    });

    let src = r#"
        jailbreak {{rust}} {uwu}
            cook custom_rust_multiply |d-_-b a, d-_-b b| ~> d-_-b >_<
        {owo}

        cook main || ~> d-_-b {uwu}
            cooked custom_rust_multiply 6 / 7 // >_<
        {owo}
    "#;

    let tokens = hr_lang::lexer::tokenize(src).expect("lexer failed");
    let program = hr_lang::parser::parse(tokens).expect("parser failed");
    let result = codegen::jit_run(&program);
    assert!(result.is_ok(), "JIT run failed: {:?}", result.err());
    assert_eq!(result.unwrap(), 42);
}

#[test]
fn test_codegen_print_err_compiles() {
    let program = program_with_main(vec![Stmt::PrintErr {
        expr: int_expr(123),
        span: dummy_span(),
    }]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

#[test]
fn test_codegen_rebound_int() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "x".to_string(),
            ty: Some(HrType::Int),
            value: int_expr(42),
            is_mutable: true,
            span: dummy_span(),
        },
        Stmt::VarDecl {
            name: "y".to_string(),
            ty: Some(HrType::Int),
            value: Expr::Rebound {
                value: Box::new(ident_expr("x")),
                span: dummy_span(),
            },
            is_mutable: true,
            span: dummy_span(),
        },
        Stmt::Return {
            value: Some(ident_expr("y")),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert_eq!(result.unwrap(), 42);
}

#[test]
fn test_jit_call_struct_rebound_independence() {
    let f = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "check_struct_rebound".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![
            Stmt::VarDecl {
                name: "p1".to_string(),
                ty: Some(HrType::Named("Point".to_string())),
                value: Expr::StructLit {
                    name: "Point".to_string(),
                    fields: vec![(
                        "x".to_string(),
                        Expr::StringLit {
                            value: "hello".to_string(),
                            span: dummy_span(),
                        },
                    )],
                    span: dummy_span(),
                },
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::VarDecl {
                name: "p2".to_string(),
                ty: Some(HrType::Named("Point".to_string())),
                value: Expr::Rebound {
                    value: Box::new(ident_expr("p1")),
                    span: dummy_span(),
                },
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(ident_expr("p2")),
                    field: "x".to_string(),
                    span: dummy_span(),
                }),
                value: Expr::StringLit {
                    value: "mutated".to_string(),
                    span: dummy_span(),
                },
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(Expr::Cast {
                    value: Box::new(binop(
                        binop(
                            Expr::FieldAccess {
                                object: Box::new(ident_expr("p1")),
                                field: "x".to_string(),
                                span: dummy_span(),
                            },
                            BinOp::Eq,
                            Expr::StringLit {
                                value: "hello".to_string(),
                                span: dummy_span(),
                            },
                        ),
                        BinOp::And,
                        binop(
                            Expr::FieldAccess {
                                object: Box::new(ident_expr("p2")),
                                field: "x".to_string(),
                                span: dummy_span(),
                            },
                            BinOp::Eq,
                            Expr::StringLit {
                                value: "mutated".to_string(),
                                span: dummy_span(),
                            },
                        ),
                    )),
                    target_type: HrType::Int,
                    span: dummy_span(),
                }),
                span: dummy_span(),
            },
        ],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };
    let program = program_with_function(f);
    let result = codegen::jit_call(&program, "check_struct_rebound", &[]);
    assert_eq!(result.unwrap(), 1);
}

// ── Impl Block Codegen Tests ────────────────────────────────────

/// Helper: creates a minimal struct declaration with no fields.
pub(crate) fn make_struct(name: &str) -> Item {
    Item::Struct(StructDecl {
        name: name.to_string(),
        type_params: vec![],
        fields: vec![],
        is_public: false,
        span: dummy_span(),
    })
}

/// Helper: creates a struct declaration with named fields.
pub(crate) fn make_struct_with_fields(name: &str, fields: Vec<(&str, HrType)>) -> Item {
    Item::Struct(StructDecl {
        name: name.to_string(),
        type_params: vec![],
        fields: fields
            .into_iter()
            .map(|(n, ty)| FieldDecl {
                name: n.to_string(),
                ty,
                is_public: false,
                span: dummy_span(),
            })
            .collect(),
        is_public: false,
        span: dummy_span(),
    })
}

/// Helper: creates an impl block for a named type.
pub(crate) fn make_impl(type_name: &str, methods: Vec<FunctionDecl>) -> Item {
    Item::Impl(ImplBlock {
        type_params: vec![],
        trait_name: None,
        trait_type_args: vec![],
        where_clauses: vec![],
        target_type: HrType::Named(type_name.to_string()),
        methods,
        span: dummy_span(),
    })
}

/// Helper: creates a method declaration with self parameter.
pub(crate) fn make_method(
    name: &str,
    extra_params: Vec<(&str, HrType)>,
    return_type: Option<HrType>,
    body: Vec<Stmt>,
) -> FunctionDecl {
    let mut params = vec![Param {
        name: "self".to_string(),
        ty: HrType::SelfType,
        is_mutable: false,
        default_value: None,
        span: dummy_span(),
    }];
    for (pname, pty) in extra_params {
        params.push(Param {
            name: pname.to_string(),
            ty: pty,
            is_mutable: false,
            default_value: None,
            span: dummy_span(),
        });
    }
    FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: name.to_string(),
        params,
        return_type,
        body,
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    }
}

/// Helper: creates a method call expression.
pub(crate) fn method_call_expr(receiver: Expr, method: &str, args: Vec<Expr>) -> Expr {
    Expr::MethodCall {
        receiver: Box::new(receiver),
        method: method.to_string(),
        args,
        labels: vec![],
        span: dummy_span(),
    }
}

/// Helper: creates a struct literal expression (no fields).
pub(crate) fn struct_lit(name: &str) -> Expr {
    Expr::StructLit {
        name: name.to_string(),
        fields: vec![],
        span: dummy_span(),
    }
}

/// Helper: creates a self-ref expression.
pub(crate) fn self_ref_expr() -> Expr {
    Expr::SelfRef { span: dummy_span() }
}
