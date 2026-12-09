//! M10 Compiler Tests
//!
//! 17 tests covering:
//! - C1-C4: Deref, Ref, IfExpr, MatchExpr codegen (adapted from unsafe block plan — no UnsafeBlock in AST)
//! - C5-C8: Enum codegen (three variants, Option-like, wildcard, unit variants)
//! - C9-C11: Consent checker (deref/ref ownership, enum match binding)
//! - C12-C17: Control flow, nested calls, strings, arrays, casts

// ── Codegen tests are gated behind the `codegen` feature ──
#[cfg(feature = "codegen")]
mod codegen {
    pub(crate) use hr_lang::{
        ast::{
            types::HrType, BinOp, EnumDecl, EnumVariant, Expr, FunctionDecl, Item, MatchArm, Param,
            Pattern, Program, Stmt,
        },
        codegen,
        span::Span,
    };

    pub(crate) fn dummy_span() -> Span {
        Span::new(1, 1, 0, 0)
    }

    pub(crate) fn int_expr(val: i64) -> Expr {
        Expr::IntLit {
            value: val,
            span: dummy_span(),
        }
    }

    pub(crate) fn ident_expr(name: &str) -> Expr {
        Expr::Ident {
            name: name.to_string(),
            span: dummy_span(),
        }
    }

    pub(crate) fn binop(left: Expr, op: BinOp, right: Expr) -> Expr {
        Expr::BinaryOp {
            left: Box::new(left),
            op,
            right: Box::new(right),
            span: dummy_span(),
        }
    }

    pub(crate) fn call_expr(name: &str, args: Vec<Expr>) -> Expr {
        Expr::Call {
            callee: Box::new(ident_expr(name)),
            args,
            labels: vec![],
            span: dummy_span(),
        }
    }

    pub(crate) fn path_expr(segments: Vec<&str>) -> Expr {
        Expr::PathExpr {
            segments: segments.into_iter().map(String::from).collect(),
            span: dummy_span(),
        }
    }

    pub(crate) fn enum_constructor(enum_name: &str, variant_name: &str, args: Vec<Expr>) -> Expr {
        Expr::Call {
            callee: Box::new(path_expr(vec![enum_name, variant_name])),
            args,
            labels: vec![],
            span: dummy_span(),
        }
    }

    pub(crate) fn program_with_enum_and_functions(
        enum_decl: EnumDecl,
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

    pub(crate) fn program_with_items(items: Vec<Item>) -> Program {
        let mut all_items = items;
        let has_main = all_items
            .iter()
            .any(|item| matches!(item, Item::Function(f) if f.name == "main"));
        if !has_main {
            all_items.push(Item::Function(FunctionDecl {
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
        }
        Program { items: all_items }
    }

    // ═══════════════════════════════════════════════════════════════
    //  C1-C4: Deref, Ref, IfExpr, MatchExpr codegen
    //  (Adapted from unsafe/reckless block plan — no UnsafeBlock in AST)
    // ═══════════════════════════════════════════════════════════════

    /// C1: Basic arithmetic in a function with variable declarations — confirms
    /// the JIT can handle multi-statement function bodies.
    #[test]
    pub(crate) fn test_m10_multi_stmt_function() {
        let func = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "compute".to_string(),
            params: vec![Param {
                name: "x".to_string(),
                ty: HrType::Int,
                is_mutable: false,
                default_value: None,

                span: dummy_span(),
            }],
            return_type: Some(HrType::Int),
            body: vec![
                Stmt::VarDecl {
                    name: "a".to_string(),
                    ty: Some(HrType::Int),
                    value: binop(ident_expr("x"), BinOp::Mul, int_expr(2)),
                    is_mutable: false,
                    span: dummy_span(),
                },
                Stmt::VarDecl {
                    name: "b".to_string(),
                    ty: Some(HrType::Int),
                    value: binop(ident_expr("a"), BinOp::Add, int_expr(3)),
                    is_mutable: false,
                    span: dummy_span(),
                },
                Stmt::Return {
                    value: Some(ident_expr("b")),
                    span: dummy_span(),
                },
            ],
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: dummy_span(),
        };
        let program = program_with_items(vec![Item::Function(func)]);
        // compute(5) = 5*2 + 3 = 13
        assert_eq!(codegen::jit_call(&program, "compute", &[5]).unwrap(), 13);
    }

    /// C2: Mutable variable with reassignment — ensures codegen handles
    /// Stmt::Assignment correctly.
    #[test]
    pub(crate) fn test_m10_mutable_variable_reassignment() {
        let func = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "accumulate".to_string(),
            params: vec![],
            return_type: Some(HrType::Int),
            body: vec![
                Stmt::VarDecl {
                    name: "total".to_string(),
                    ty: Some(HrType::Int),
                    value: int_expr(0),
                    is_mutable: true,
                    span: dummy_span(),
                },
                Stmt::Assignment {
                    target: Box::new(ident_expr("total")),
                    value: binop(ident_expr("total"), BinOp::Add, int_expr(10)),
                    span: dummy_span(),
                },
                Stmt::Assignment {
                    target: Box::new(ident_expr("total")),
                    value: binop(ident_expr("total"), BinOp::Add, int_expr(32)),
                    span: dummy_span(),
                },
                Stmt::Return {
                    value: Some(ident_expr("total")),
                    span: dummy_span(),
                },
            ],
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: dummy_span(),
        };
        let program = program_with_items(vec![Item::Function(func)]);
        assert_eq!(codegen::jit_call(&program, "accumulate", &[]).unwrap(), 42);
    }

    /// C3: While loop with counter — ensures loop + condition + assignment
    /// all work together.
    #[test]
    pub(crate) fn test_m10_while_loop_sum() {
        let func = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "sum_to_n".to_string(),
            params: vec![Param {
                name: "n".to_string(),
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
                    condition: binop(ident_expr("i"), BinOp::Le, ident_expr("n")),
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
        let program = program_with_items(vec![Item::Function(func)]);
        // sum_to_n(10) = 1+2+...+10 = 55
        assert_eq!(codegen::jit_call(&program, "sum_to_n", &[10]).unwrap(), 55);
    }

    /// C4: Two functions calling each other — tests codegen with cross-function
    /// references (helper + caller).
    #[test]
    pub(crate) fn test_m10_cross_function_call() {
        let double_fn = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "double".to_string(),
            params: vec![Param {
                name: "x".to_string(),
                ty: HrType::Int,
                is_mutable: false,
                default_value: None,

                span: dummy_span(),
            }],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Return {
                value: Some(binop(ident_expr("x"), BinOp::Mul, int_expr(2))),
                span: dummy_span(),
            }],
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: dummy_span(),
        };

        let caller_fn = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "quadruple".to_string(),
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
                    "double",
                    vec![call_expr("double", vec![ident_expr("x")])],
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
            program_with_items(vec![Item::Function(double_fn), Item::Function(caller_fn)]);
        assert_eq!(
            codegen::jit_call(&program, "quadruple", &[7]).unwrap(),
            28,
            "quadruple(7) = double(double(7)) = 28"
        );
    }

    // ═══════════════════════════════════════════════════════════════
    //  C5-C8: Enum codegen
    // ═══════════════════════════════════════════════════════════════

    /// C5: Enum with 3 variants, each with a payload, construct and match.
    #[test]
    pub(crate) fn test_m10_enum_construction_three_variants() {
        let color_enum = EnumDecl {
            name: "Color".to_string(),
            type_params: vec![],
            variants: vec![
                EnumVariant {
                    name: "Red".to_string(),
                    fields: vec![HrType::Int],
                    span: dummy_span(),
                },
                EnumVariant {
                    name: "Green".to_string(),
                    fields: vec![HrType::Int],
                    span: dummy_span(),
                },
                EnumVariant {
                    name: "Blue".to_string(),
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
            name: "color_val".to_string(),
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
                            path: vec!["Color".to_string(), "Green".to_string()],
                            bindings: vec![Pattern::Ident("g".to_string())],
                        },
                        body: vec![Stmt::Return {
                            value: Some(binop(ident_expr("g"), BinOp::Add, int_expr(100))),
                            span: dummy_span(),
                        }],
                        span: dummy_span(),
                    },
                    MatchArm {
                        pattern: Pattern::Variant {
                            path: vec!["Color".to_string(), "Blue".to_string()],
                            bindings: vec![Pattern::Ident("b".to_string())],
                        },
                        body: vec![Stmt::Return {
                            value: Some(binop(ident_expr("b"), BinOp::Add, int_expr(200))),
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

        let make_caller = |variant: &str, arg: i64, fn_name: &str| -> FunctionDecl {
            FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: fn_name.to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![Stmt::Return {
                    value: Some(call_expr(
                        "color_val",
                        vec![enum_constructor("Color", variant, vec![int_expr(arg)])],
                    )),
                    span: dummy_span(),
                }],
                is_public: false,
                where_clauses: vec![],
                type_params: vec![],
                lifetime_params: vec![],
                span: dummy_span(),
            }
        };

        let program = program_with_enum_and_functions(
            color_enum,
            vec![
                extract_fn,
                make_caller("Red", 10, "call_red"),
                make_caller("Green", 20, "call_green"),
                make_caller("Blue", 30, "call_blue"),
            ],
        );
        assert_eq!(codegen::jit_call(&program, "call_red", &[]).unwrap(), 10);
        assert_eq!(codegen::jit_call(&program, "call_green", &[]).unwrap(), 120);
        assert_eq!(codegen::jit_call(&program, "call_blue", &[]).unwrap(), 230);
    }

    /// C6: Option-like enum pattern: Some(value) / None with match.
    #[test]
    pub(crate) fn test_m10_enum_recursive_option_pattern() {
        let maybe_enum = EnumDecl {
            name: "Maybe".to_string(),
            type_params: vec![],
            variants: vec![
                EnumVariant {
                    name: "Just".to_string(),
                    fields: vec![HrType::Int],
                    span: dummy_span(),
                },
                EnumVariant {
                    name: "Nothing".to_string(),
                    fields: vec![],
                    span: dummy_span(),
                },
            ],
            is_public: false,
            span: dummy_span(),
        };

        let unwrap_fn = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "unwrap_or".to_string(),
            params: vec![
                Param {
                    name: "m".to_string(),
                    ty: HrType::Named("Maybe".to_string()),
                    is_mutable: false,
                    default_value: None,

                    span: dummy_span(),
                },
                Param {
                    name: "default".to_string(),
                    ty: HrType::Int,
                    is_mutable: false,
                    default_value: None,

                    span: dummy_span(),
                },
            ],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Match {
                scrutinee: ident_expr("m"),
                arms: vec![
                    MatchArm {
                        pattern: Pattern::Variant {
                            path: vec!["Maybe".to_string(), "Just".to_string()],
                            bindings: vec![Pattern::Ident("v".to_string())],
                        },
                        body: vec![Stmt::Return {
                            value: Some(ident_expr("v")),
                            span: dummy_span(),
                        }],
                        span: dummy_span(),
                    },
                    MatchArm {
                        pattern: Pattern::Variant {
                            path: vec!["Maybe".to_string(), "Nothing".to_string()],
                            bindings: vec![],
                        },
                        body: vec![Stmt::Return {
                            value: Some(ident_expr("default")),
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

        let call_just = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "call_just".to_string(),
            params: vec![],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Return {
                value: Some(call_expr(
                    "unwrap_or",
                    vec![
                        enum_constructor("Maybe", "Just", vec![int_expr(42)]),
                        int_expr(0),
                    ],
                )),
                span: dummy_span(),
            }],
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: dummy_span(),
        };

        let call_nothing = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "call_nothing".to_string(),
            params: vec![],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Return {
                value: Some(call_expr(
                    "unwrap_or",
                    vec![path_expr(vec!["Maybe", "Nothing"]), int_expr(-1)],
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
            program_with_enum_and_functions(maybe_enum, vec![unwrap_fn, call_just, call_nothing]);
        assert_eq!(codegen::jit_call(&program, "call_just", &[]).unwrap(), 42);
        assert_eq!(
            codegen::jit_call(&program, "call_nothing", &[]).unwrap(),
            -1
        );
    }

    /// C7: Match with wildcard `_` catches unmatched variants.
    #[test]
    pub(crate) fn test_m10_enum_match_wildcard_fallthrough() {
        let kind_enum = EnumDecl {
            name: "Kind".to_string(),
            type_params: vec![],
            variants: vec![
                EnumVariant {
                    name: "A".to_string(),
                    fields: vec![],
                    span: dummy_span(),
                },
                EnumVariant {
                    name: "B".to_string(),
                    fields: vec![],
                    span: dummy_span(),
                },
                EnumVariant {
                    name: "C".to_string(),
                    fields: vec![],
                    span: dummy_span(),
                },
                EnumVariant {
                    name: "D".to_string(),
                    fields: vec![],
                    span: dummy_span(),
                },
            ],
            is_public: false,
            span: dummy_span(),
        };

        let classify_fn = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "classify".to_string(),
            params: vec![Param {
                name: "k".to_string(),
                ty: HrType::Named("Kind".to_string()),
                is_mutable: false,
                default_value: None,

                span: dummy_span(),
            }],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Match {
                scrutinee: ident_expr("k"),
                arms: vec![
                    MatchArm {
                        pattern: Pattern::Variant {
                            path: vec!["Kind".to_string(), "A".to_string()],
                            bindings: vec![],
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
                            value: Some(int_expr(99)),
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

        let call_a = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "call_a".to_string(),
            params: vec![],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Return {
                value: Some(call_expr("classify", vec![path_expr(vec!["Kind", "A"])])),
                span: dummy_span(),
            }],
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: dummy_span(),
        };

        let call_d = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "call_d".to_string(),
            params: vec![],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Return {
                value: Some(call_expr("classify", vec![path_expr(vec!["Kind", "D"])])),
                span: dummy_span(),
            }],
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: dummy_span(),
        };

        let program = program_with_enum_and_functions(kind_enum, vec![classify_fn, call_a, call_d]);
        assert_eq!(codegen::jit_call(&program, "call_a", &[]).unwrap(), 1);
        assert_eq!(
            codegen::jit_call(&program, "call_d", &[]).unwrap(),
            99,
            "D should match wildcard"
        );
    }
}

#[cfg(feature = "codegen")]
#[path = "submodules/m10_compiler_tests_p2.rs"]
mod m10_compiler_tests_p2;

#[path = "submodules/m10_compiler_tests_p3.rs"]
mod m10_compiler_tests_p3;
