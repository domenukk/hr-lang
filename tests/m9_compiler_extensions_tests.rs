//! M9 Compiler Extensions Tests
//!
//! Tests covering:
//! - Category A: Enum codegen (unit variants, multi-variant match, wildcard, payload, return, loop)
//! - Category B: Generic enum codegen (int payload, string payload, two params)
//! - Category C: FFI / booty_call (i64 address, return values, multiple params, reuse)
//! - Category D: Consent checker edge cases (FFI no ghosting, match binding, cast ownership)
//! - Category E: Match expression (returns value, all arms covered)

// ── Codegen tests are gated behind the `codegen` feature ──
#[cfg(feature = "codegen")]
mod codegen {
    pub(crate) use hr_lang::{
        ast::{
            types::HrType, BinOp, EnumDecl, EnumVariant, Expr, ExternBlockDecl, ExternDecl,
            FunctionDecl, Item, MatchArm, Param, Pattern, Program, Stmt,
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
        // Add main if not present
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
    //  Category A: Enum Codegen (6 tests)
    // ═══════════════════════════════════════════════════════════════

    #[test]
    pub(crate) fn test_m9_enum_unit_variant_match() {
        // Define enum Direction { North, South }
        // Match a unit variant (no payload), verify correct branch taken.
        let direction_enum = EnumDecl {
            name: "Direction".to_string(),
            type_params: vec![],
            variants: vec![
                EnumVariant {
                    name: "North".to_string(),
                    fields: vec![],
                    span: dummy_span(),
                },
                EnumVariant {
                    name: "South".to_string(),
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
            name: "check_dir".to_string(),
            params: vec![Param {
                default_value: None,
                name: "d".to_string(),
                ty: HrType::Named("Direction".to_string()),
                is_mutable: false,
                span: dummy_span(),
            }],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Match {
                scrutinee: ident_expr("d"),
                arms: vec![
                    MatchArm {
                        pattern: Pattern::Variant {
                            path: vec!["Direction".to_string(), "North".to_string()],
                            bindings: vec![],
                        },
                        body: vec![Stmt::Return {
                            value: Some(int_expr(1)),
                            span: dummy_span(),
                        }],
                        span: dummy_span(),
                    },
                    MatchArm {
                        pattern: Pattern::Variant {
                            path: vec!["Direction".to_string(), "South".to_string()],
                            bindings: vec![],
                        },
                        body: vec![Stmt::Return {
                            value: Some(int_expr(2)),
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

        // Wrapper that calls check_dir with North
        let call_north_fn = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "call_north".to_string(),
            params: vec![],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Return {
                value: Some(Expr::Call {
                    callee: Box::new(ident_expr("check_dir")),
                    args: vec![path_expr(vec!["Direction", "North"])],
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

        let program =
            program_with_enum_and_functions(direction_enum, vec![check_fn, call_north_fn]);
        let result = codegen::jit_call(&program, "call_north", &[]);
        assert_eq!(result.unwrap(), 1, "North should return 1");
    }

    #[test]
    pub(crate) fn test_m9_enum_multi_variant_match() {
        // 3+ variants, verify each branch works.
        let traffic_enum = EnumDecl {
            name: "Light".to_string(),
            type_params: vec![],
            variants: vec![
                EnumVariant {
                    name: "Red".to_string(),
                    fields: vec![],
                    span: dummy_span(),
                },
                EnumVariant {
                    name: "Yellow".to_string(),
                    fields: vec![],
                    span: dummy_span(),
                },
                EnumVariant {
                    name: "Green".to_string(),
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
            name: "light_value".to_string(),
            params: vec![Param {
                default_value: None,
                name: "l".to_string(),
                ty: HrType::Named("Light".to_string()),
                is_mutable: false,
                span: dummy_span(),
            }],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Match {
                scrutinee: ident_expr("l"),
                arms: vec![
                    MatchArm {
                        pattern: Pattern::Variant {
                            path: vec!["Light".to_string(), "Red".to_string()],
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
                            path: vec!["Light".to_string(), "Yellow".to_string()],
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
                            path: vec!["Light".to_string(), "Green".to_string()],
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

        // Test each variant
        let make_caller = |variant: &str, fn_name: &str| -> FunctionDecl {
            FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: fn_name.to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![Stmt::Return {
                    value: Some(Expr::Call {
                        callee: Box::new(ident_expr("light_value")),
                        args: vec![path_expr(vec!["Light", variant])],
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
            }
        };

        let program = program_with_enum_and_functions(
            traffic_enum,
            vec![
                check_fn,
                make_caller("Red", "call_red"),
                make_caller("Yellow", "call_yellow"),
                make_caller("Green", "call_green"),
            ],
        );

        assert_eq!(codegen::jit_call(&program, "call_red", &[]).unwrap(), 10);
        assert_eq!(codegen::jit_call(&program, "call_yellow", &[]).unwrap(), 20);
        assert_eq!(codegen::jit_call(&program, "call_green", &[]).unwrap(), 30);
    }

    #[test]
    pub(crate) fn test_m9_enum_wildcard_match() {
        // `_ =>` arm catches unmatched variants.
        let status_enum = EnumDecl {
            name: "Status".to_string(),
            type_params: vec![],
            variants: vec![
                EnumVariant {
                    name: "Active".to_string(),
                    fields: vec![],
                    span: dummy_span(),
                },
                EnumVariant {
                    name: "Inactive".to_string(),
                    fields: vec![],
                    span: dummy_span(),
                },
                EnumVariant {
                    name: "Pending".to_string(),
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
            name: "is_active".to_string(),
            params: vec![Param {
                default_value: None,
                name: "s".to_string(),
                ty: HrType::Named("Status".to_string()),
                is_mutable: false,
                span: dummy_span(),
            }],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Match {
                scrutinee: ident_expr("s"),
                arms: vec![
                    MatchArm {
                        pattern: Pattern::Variant {
                            path: vec!["Status".to_string(), "Active".to_string()],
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

        let call_pending = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "call_pending".to_string(),
            params: vec![],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Return {
                value: Some(Expr::Call {
                    callee: Box::new(ident_expr("is_active")),
                    args: vec![path_expr(vec!["Status", "Pending"])],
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

        let program = program_with_enum_and_functions(status_enum, vec![check_fn, call_pending]);
        assert_eq!(
            codegen::jit_call(&program, "call_pending", &[]).unwrap(),
            0,
            "Pending should match wildcard and return 0"
        );
    }

    #[test]
    pub(crate) fn test_m9_enum_payload_variant() {
        // Variant with (d-_-b, d-_-b) payload, verify data preserved.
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

        let area_fn = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "area".to_string(),
            params: vec![Param {
                default_value: None,
                name: "s".to_string(),
                ty: HrType::Named("Shape".to_string()),
                is_mutable: false,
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
                            value: Some(binop(ident_expr("r"), BinOp::Mul, ident_expr("r"))),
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
                            value: Some(binop(ident_expr("w"), BinOp::Mul, ident_expr("h"))),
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

        let call_rect = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "call_rect".to_string(),
            params: vec![],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Return {
                value: Some(Expr::Call {
                    callee: Box::new(ident_expr("area")),
                    args: vec![enum_constructor(
                        "Shape",
                        "Rect",
                        vec![int_expr(7), int_expr(6)],
                    )],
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

        let program = program_with_enum_and_functions(shape_enum, vec![area_fn, call_rect]);
        assert_eq!(
            codegen::jit_call(&program, "call_rect", &[]).unwrap(),
            42,
            "Rect(7, 6) area should be 42"
        );
    }

    #[test]
    pub(crate) fn test_m9_enum_return_from_function() {
        // Function returns enum value, verify tag+payload preserved across call.
        let wrapper_enum = EnumDecl {
            name: "Wrapper".to_string(),
            type_params: vec![],
            variants: vec![
                EnumVariant {
                    name: "Val".to_string(),
                    fields: vec![HrType::Int],
                    span: dummy_span(),
                },
                EnumVariant {
                    name: "Empty".to_string(),
                    fields: vec![],
                    span: dummy_span(),
                },
            ],
            is_public: false,
            span: dummy_span(),
        };

        let make_val_fn = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "make_val".to_string(),
            params: vec![Param {
                default_value: None,
                name: "n".to_string(),
                ty: HrType::Int,
                is_mutable: false,
                span: dummy_span(),
            }],
            return_type: Some(HrType::Named("Wrapper".to_string())),
            body: vec![Stmt::Return {
                value: Some(enum_constructor("Wrapper", "Val", vec![ident_expr("n")])),
                span: dummy_span(),
            }],
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: dummy_span(),
        };

        let unwrap_fn = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "unwrap_val".to_string(),
            params: vec![Param {
                default_value: None,
                name: "w".to_string(),
                ty: HrType::Named("Wrapper".to_string()),
                is_mutable: false,
                span: dummy_span(),
            }],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Match {
                scrutinee: ident_expr("w"),
                arms: vec![
                    MatchArm {
                        pattern: Pattern::Variant {
                            path: vec!["Wrapper".to_string(), "Val".to_string()],
                            bindings: vec![Pattern::Ident("x".to_string())],
                        },
                        body: vec![Stmt::Return {
                            value: Some(ident_expr("x")),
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

        // round_trip: unwrap(make_val(99))
        let round_trip_fn = FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "round_trip".to_string(),
            params: vec![],
            return_type: Some(HrType::Int),
            body: vec![Stmt::Return {
                value: Some(call_expr(
                    "unwrap_val",
                    vec![call_expr("make_val", vec![int_expr(99)])],
                )),
                span: dummy_span(),
            }],
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: dummy_span(),
        };

        let program = program_with_enum_and_functions(
            wrapper_enum,
            vec![make_val_fn, unwrap_fn, round_trip_fn],
        );
        assert_eq!(
            codegen::jit_call(&program, "round_trip", &[]).unwrap(),
            99,
            "Round-trip through enum should preserve value"
        );
    }
}

#[cfg(feature = "codegen")]
#[path = "submodules/m9_compiler_extensions_tests_p2.rs"]
mod m9_compiler_extensions_tests_p2;

#[path = "submodules/m9_compiler_extensions_tests_p3.rs"]
mod m9_compiler_extensions_tests_p3;
