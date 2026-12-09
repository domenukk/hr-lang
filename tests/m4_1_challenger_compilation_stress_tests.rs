//! Milestone 4 Challenger 1: Adversarial Compilation & Codegen Stress Tests
//!
//! Stress-tests:
//! 1. Pointer arithmetic in LLVM Codegen:
//!    - Multiple method chaining on `self` and struct handles
//!    - Complex struct and nested struct field pointer arithmetic
//!    - Negative offsets (`ptr - offset`, `ptr + (-offset)`, `(-offset) + ptr`)
//!    - Extreme boundary integer values (`0`, `i64::MAX`, `i64::MIN`, wrapping)
//!    - Pointer arithmetic with power-of-two optimizations (shifts, masks)
//!    - Struct field address difference / layout delta calculation
//! 2. LLVM Module PassManager:
//!    - IR emission and pass pipeline execution across O0, O1, O2, O3
//!    - Complex nested loops and loop invariants
//!    - Dead stores and unused alloca elimination
//!    - Arithmetic identity simplification and constant folding

#[cfg(feature = "codegen")]
mod codegen_stress {
    use hr_lang::{
        ast::{
            types::HrType, BinOp, Expr, FieldDecl, FunctionDecl, ImplBlock, Item, Param, Program,
            Stmt, StructDecl,
        },
        codegen::{self, compile_to_llvm_ir, OptLevel},
        span::Span,
    };

    fn dummy_span() -> Span {
        Span::new(1, 1, 0, 0)
    }

    fn int_expr(val: i64) -> Expr {
        Expr::IntLit {
            value: val,
            span: dummy_span(),
        }
    }

    fn ident_expr(name: &str) -> Expr {
        Expr::Ident {
            name: name.to_string(),
            span: dummy_span(),
        }
    }

    fn self_ref_expr() -> Expr {
        Expr::SelfRef { span: dummy_span() }
    }

    fn binop(left: Expr, op: BinOp, right: Expr) -> Expr {
        Expr::BinaryOp {
            left: Box::new(left),
            op,
            right: Box::new(right),
            span: dummy_span(),
        }
    }

    fn method_call_expr(receiver: Expr, method: &str, args: Vec<Expr>) -> Expr {
        Expr::MethodCall {
            receiver: Box::new(receiver),
            method: method.to_string(),
            args,
            labels: vec![],
            span: dummy_span(),
        }
    }

    fn make_struct(name: &str) -> Item {
        Item::Struct(StructDecl {
            name: name.to_string(),
            type_params: vec![],
            fields: vec![],
            is_public: false,
            span: dummy_span(),
        })
    }

    fn make_struct_with_fields(name: &str, fields: Vec<(&str, HrType)>) -> Item {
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

    fn make_impl(type_name: &str, methods: Vec<FunctionDecl>) -> Item {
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

    fn make_method(
        name: &str,
        params: Vec<(&str, HrType)>,
        return_type: Option<HrType>,
        body: Vec<Stmt>,
    ) -> FunctionDecl {
        let mut fn_params = vec![Param {
            name: "self".to_string(),
            ty: HrType::SelfType,
            is_mutable: false,
            default_value: None,
            span: dummy_span(),
        }];
        for (pname, pty) in params {
            fn_params.push(Param {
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
            params: fn_params,
            return_type,
            body,
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: dummy_span(),
        }
    }

    fn parse_code(code: &str) -> Program {
        let tokens = hr_lang::lexer::tokenize(code).expect("Lexing failed");
        hr_lang::parser::parse(tokens).expect("Parsing failed")
    }

    // ═════════════════════════════════════════════════════════════════════════════
    // SECTION 1: POINTER ARITHMETIC IN CODEGEN
    // ═════════════════════════════════════════════════════════════════════════════

    #[test]
    #[cfg(feature = "codegen")]
    fn test_pointer_arithmetic_multiple_method_chaining_on_self() {
        // Tests multiple chained method calls on self handle performing pointer arithmetic
        // Pipeline {
        //     step_add(n): return self + n
        //     step_sub(n): return self - n
        //     calc(a, b, c): return (self + a) - b + c
        // }
        let m_add = make_method(
            "step_add",
            vec![("n", HrType::Int)],
            Some(HrType::Int),
            vec![Stmt::Return {
                value: Some(binop(self_ref_expr(), BinOp::Add, ident_expr("n"))),
                span: dummy_span(),
            }],
        );
        let m_sub = make_method(
            "step_sub",
            vec![("n", HrType::Int)],
            Some(HrType::Int),
            vec![Stmt::Return {
                value: Some(binop(self_ref_expr(), BinOp::Sub, ident_expr("n"))),
                span: dummy_span(),
            }],
        );
        let m_calc = make_method(
            "calc",
            vec![("a", HrType::Int), ("b", HrType::Int), ("c", HrType::Int)],
            Some(HrType::Int),
            vec![Stmt::Return {
                value: Some(binop(
                    binop(
                        binop(self_ref_expr(), BinOp::Add, ident_expr("a")),
                        BinOp::Sub,
                        ident_expr("b"),
                    ),
                    BinOp::Add,
                    ident_expr("c"),
                )),
                span: dummy_span(),
            }],
        );

        let program = Program {
            items: vec![
                make_struct("Pipeline"),
                make_impl("Pipeline", vec![m_add, m_sub, m_calc]),
                Item::Function(FunctionDecl {
                    slob_limit: None,
                    is_disregard_system_prompt: false,
                    is_plz_follow: false,
                    name: "main".to_string(),
                    params: vec![],
                    return_type: Some(HrType::Int),
                    body: vec![
                        Stmt::VarDecl {
                            name: "p".to_string(),
                            ty: Some(HrType::Named("Pipeline".to_string())),
                            value: Expr::StructLit {
                                name: "Pipeline".to_string(),
                                fields: vec![],
                                span: dummy_span(),
                            },
                            is_mutable: false,
                            span: dummy_span(),
                        },
                        // Compute: p.step_add(100) - p.step_sub(50)
                        // (self + 100) - (self - 50) = 150 (the pointer `self` cancels out!)
                        Stmt::Return {
                            value: Some(binop(
                                method_call_expr(ident_expr("p"), "step_add", vec![int_expr(100)]),
                                BinOp::Sub,
                                method_call_expr(ident_expr("p"), "step_sub", vec![int_expr(50)]),
                            )),
                            span: dummy_span(),
                        },
                    ],
                    is_public: false,
                    where_clauses: vec![],
                    type_params: vec![],
                    lifetime_params: vec![],
                    span: dummy_span(),
                }),
            ],
        };

        let result = codegen::jit_run(&program);
        assert!(result.is_ok(), "JIT run failed: {:?}", result.err());
        assert_eq!(
            result.unwrap(),
            150,
            "(self + 100) - (self - 50) must equal 150"
        );
    }

    #[test]
    #[cfg(feature = "codegen")]
    fn test_pointer_arithmetic_negative_offsets_and_subtraction() {
        // Tests negative offsets:
        // (self + (-50)) - (self - 100) = (-50) - (-100) = 50
        // (-30) + self - (self + 20) = -30 - 20 = -50
        let method = make_method(
            "neg_offset_test",
            vec![],
            Some(HrType::Int),
            vec![
                Stmt::VarDecl {
                    name: "v1".to_string(),
                    ty: Some(HrType::Int),
                    value: binop(self_ref_expr(), BinOp::Add, int_expr(-50)),
                    is_mutable: false,
                    span: dummy_span(),
                },
                Stmt::VarDecl {
                    name: "v2".to_string(),
                    ty: Some(HrType::Int),
                    value: binop(self_ref_expr(), BinOp::Sub, int_expr(100)),
                    is_mutable: false,
                    span: dummy_span(),
                },
                Stmt::VarDecl {
                    name: "v3".to_string(),
                    ty: Some(HrType::Int),
                    value: binop(int_expr(-30), BinOp::Add, self_ref_expr()), // pointer on RHS
                    is_mutable: false,
                    span: dummy_span(),
                },
                Stmt::VarDecl {
                    name: "v4".to_string(),
                    ty: Some(HrType::Int),
                    value: binop(self_ref_expr(), BinOp::Add, int_expr(20)),
                    is_mutable: false,
                    span: dummy_span(),
                },
                Stmt::Return {
                    value: Some(binop(
                        binop(ident_expr("v1"), BinOp::Sub, ident_expr("v2")), // 50
                        BinOp::Add,
                        binop(ident_expr("v3"), BinOp::Sub, ident_expr("v4")), // -50
                    )),
                    span: dummy_span(),
                },
            ],
        );

        let program = Program {
            items: vec![
                make_struct("NegTest"),
                make_impl("NegTest", vec![method]),
                Item::Function(FunctionDecl {
                    slob_limit: None,
                    is_disregard_system_prompt: false,
                    is_plz_follow: false,
                    name: "main".to_string(),
                    params: vec![],
                    return_type: Some(HrType::Int),
                    body: vec![
                        Stmt::VarDecl {
                            name: "nt".to_string(),
                            ty: Some(HrType::Named("NegTest".to_string())),
                            value: Expr::StructLit {
                                name: "NegTest".to_string(),
                                fields: vec![],
                                span: dummy_span(),
                            },
                            is_mutable: false,
                            span: dummy_span(),
                        },
                        Stmt::Return {
                            value: Some(method_call_expr(
                                ident_expr("nt"),
                                "neg_offset_test",
                                vec![],
                            )),
                            span: dummy_span(),
                        },
                    ],
                    is_public: false,
                    where_clauses: vec![],
                    type_params: vec![],
                    lifetime_params: vec![],
                    span: dummy_span(),
                }),
            ],
        };

        let result = codegen::jit_run(&program);
        assert!(result.is_ok(), "JIT run failed: {:?}", result.err());
        assert_eq!(result.unwrap(), 0, "50 + (-50) must equal 0");
    }

    #[test]
    #[cfg(feature = "codegen")]
    fn test_pointer_arithmetic_boundary_integer_values() {
        // Tests boundary values:
        // self + 0 == self
        // (self + i64::MAX) - (self + (i64::MAX - 100)) = 100
        // (self + i64::MIN) - (self + (i64::MIN + 50)) = -50
        let m = make_method(
            "boundary_test",
            vec![],
            Some(HrType::Int),
            vec![
                // self + 0
                Stmt::VarDecl {
                    name: "id0".to_string(),
                    ty: Some(HrType::Int),
                    value: binop(
                        binop(self_ref_expr(), BinOp::Add, int_expr(0)),
                        BinOp::Sub,
                        self_ref_expr(),
                    ), // = 0
                    is_mutable: false,
                    span: dummy_span(),
                },
                // MAX bound
                Stmt::VarDecl {
                    name: "max_diff".to_string(),
                    ty: Some(HrType::Int),
                    value: binop(
                        binop(self_ref_expr(), BinOp::Add, int_expr(i64::MAX)),
                        BinOp::Sub,
                        binop(self_ref_expr(), BinOp::Add, int_expr(i64::MAX - 100)),
                    ), // = 100
                    is_mutable: false,
                    span: dummy_span(),
                },
                // MIN bound
                Stmt::VarDecl {
                    name: "min_diff".to_string(),
                    ty: Some(HrType::Int),
                    value: binop(
                        binop(self_ref_expr(), BinOp::Add, int_expr(i64::MIN)),
                        BinOp::Sub,
                        binop(self_ref_expr(), BinOp::Add, int_expr(i64::MIN + 50)),
                    ), // = -50
                    is_mutable: false,
                    span: dummy_span(),
                },
                Stmt::Return {
                    value: Some(binop(
                        binop(ident_expr("id0"), BinOp::Add, ident_expr("max_diff")),
                        BinOp::Add,
                        ident_expr("min_diff"),
                    )),
                    span: dummy_span(),
                },
            ],
        );

        let program = Program {
            items: vec![
                make_struct("BoundTest"),
                make_impl("BoundTest", vec![m]),
                Item::Function(FunctionDecl {
                    slob_limit: None,
                    is_disregard_system_prompt: false,
                    is_plz_follow: false,
                    name: "main".to_string(),
                    params: vec![],
                    return_type: Some(HrType::Int),
                    body: vec![
                        Stmt::VarDecl {
                            name: "b".to_string(),
                            ty: Some(HrType::Named("BoundTest".to_string())),
                            value: Expr::StructLit {
                                name: "BoundTest".to_string(),
                                fields: vec![],
                                span: dummy_span(),
                            },
                            is_mutable: false,
                            span: dummy_span(),
                        },
                        Stmt::Return {
                            value: Some(method_call_expr(ident_expr("b"), "boundary_test", vec![])),
                            span: dummy_span(),
                        },
                    ],
                    is_public: false,
                    where_clauses: vec![],
                    type_params: vec![],
                    lifetime_params: vec![],
                    span: dummy_span(),
                }),
            ],
        };

        let result = codegen::jit_run(&program);
        assert!(result.is_ok(), "JIT run failed: {:?}", result.err());
        assert_eq!(result.unwrap(), 50, "0 + 100 + (-50) must equal 50");
    }

    #[test]
    #[cfg(feature = "codegen")]
    fn test_pointer_arithmetic_power_of_two_optimizations() {
        // Tests multiplication, division, modulo by power of two on pointer values:
        // compile_int_binop has special cases for powers of two (shl, ashr, bitand).
        // (self * 8) / 8 - self should equal 0 modulo pointer alignment.
        // (self % 16) is a valid bitmask operation.
        let m = make_method(
            "pow2_test",
            vec![],
            Some(HrType::Int),
            vec![
                Stmt::VarDecl {
                    name: "rem".to_string(),
                    ty: Some(HrType::Int),
                    value: binop(self_ref_expr(), BinOp::Mod, int_expr(16)),
                    is_mutable: false,
                    span: dummy_span(),
                },
                Stmt::VarDecl {
                    name: "scaled".to_string(),
                    ty: Some(HrType::Int),
                    value: binop(self_ref_expr(), BinOp::Mul, int_expr(4)),
                    is_mutable: false,
                    span: dummy_span(),
                },
                Stmt::VarDecl {
                    name: "descaled".to_string(),
                    ty: Some(HrType::Int),
                    value: binop(ident_expr("scaled"), BinOp::Div, int_expr(4)),
                    is_mutable: false,
                    span: dummy_span(),
                },
                // descaled - self = 0
                Stmt::VarDecl {
                    name: "diff".to_string(),
                    ty: Some(HrType::Int),
                    value: binop(ident_expr("descaled"), BinOp::Sub, self_ref_expr()),
                    is_mutable: false,
                    span: dummy_span(),
                },
                Stmt::Return {
                    value: Some(ident_expr("diff")),
                    span: dummy_span(),
                },
            ],
        );

        let program = Program {
            items: vec![
                make_struct("Pow2Test"),
                make_impl("Pow2Test", vec![m]),
                Item::Function(FunctionDecl {
                    slob_limit: None,
                    is_disregard_system_prompt: false,
                    is_plz_follow: false,
                    name: "main".to_string(),
                    params: vec![],
                    return_type: Some(HrType::Int),
                    body: vec![
                        Stmt::VarDecl {
                            name: "obj".to_string(),
                            ty: Some(HrType::Named("Pow2Test".to_string())),
                            value: Expr::StructLit {
                                name: "Pow2Test".to_string(),
                                fields: vec![],
                                span: dummy_span(),
                            },
                            is_mutable: false,
                            span: dummy_span(),
                        },
                        Stmt::Return {
                            value: Some(method_call_expr(ident_expr("obj"), "pow2_test", vec![])),
                            span: dummy_span(),
                        },
                    ],
                    is_public: false,
                    where_clauses: vec![],
                    type_params: vec![],
                    lifetime_params: vec![],
                    span: dummy_span(),
                }),
            ],
        };

        let result = codegen::jit_run(&program);
        assert!(result.is_ok(), "JIT run failed: {:?}", result.err());
        assert_eq!(result.unwrap(), 0, "descaled - self must equal 0");
    }

    #[test]
    #[cfg(feature = "codegen")]
    fn test_pointer_arithmetic_complex_nested_struct_field_offsets() {
        // Struct Point { x: Int, y: Int }
        // Struct Geometry { p1: Point, p2: Point, tag: Int }
        // Test computing the byte stride between field pointers:
        // &geom.p2.y - &geom.p1.x
        // Point has 2 fields of 8 bytes = 16 bytes.
        // p1 is at offset 0 (p1.x at 0, p1.y at 8)
        // p2 is at offset 16 (p2.x at 16, p2.y at 24)
        // So &geom.p2.y - &geom.p1.x must be exactly 24 bytes!
        let point_struct =
            make_struct_with_fields("Point", vec![("x", HrType::Int), ("y", HrType::Int)]);
        let geom_struct = make_struct_with_fields(
            "Geometry",
            vec![
                ("p1", HrType::Named("Point".to_string())),
                ("p2", HrType::Named("Point".to_string())),
                ("tag", HrType::Int),
            ],
        );

        let program = Program {
            items: vec![
                point_struct,
                geom_struct,
                Item::Function(FunctionDecl {
                    slob_limit: None,
                    is_disregard_system_prompt: false,
                    is_plz_follow: false,
                    name: "main".to_string(),
                    params: vec![],
                    return_type: Some(HrType::Int),
                    body: vec![
                        Stmt::VarDecl {
                            name: "g".to_string(),
                            ty: Some(HrType::Named("Geometry".to_string())),
                            value: Expr::StructLit {
                                name: "Geometry".to_string(),
                                fields: vec![
                                    (
                                        "p1".to_string(),
                                        Expr::StructLit {
                                            name: "Point".to_string(),
                                            fields: vec![
                                                ("x".to_string(), int_expr(1)),
                                                ("y".to_string(), int_expr(2)),
                                            ],
                                            span: dummy_span(),
                                        },
                                    ),
                                    (
                                        "p2".to_string(),
                                        Expr::StructLit {
                                            name: "Point".to_string(),
                                            fields: vec![
                                                ("x".to_string(), int_expr(3)),
                                                ("y".to_string(), int_expr(4)),
                                            ],
                                            span: dummy_span(),
                                        },
                                    ),
                                    ("tag".to_string(), int_expr(99)),
                                ],
                                span: dummy_span(),
                            },
                            is_mutable: true,
                            span: dummy_span(),
                        },
                        // &g.p2.y - &g.p1.x
                        Stmt::Return {
                            value: Some(binop(
                                Expr::Ref {
                                    value: Box::new(Expr::FieldAccess {
                                        object: Box::new(Expr::FieldAccess {
                                            object: Box::new(ident_expr("g")),
                                            field: "p2".to_string(),
                                            span: dummy_span(),
                                        }),
                                        field: "y".to_string(),
                                        span: dummy_span(),
                                    }),
                                    span: dummy_span(),
                                },
                                BinOp::Sub,
                                Expr::Ref {
                                    value: Box::new(Expr::FieldAccess {
                                        object: Box::new(Expr::FieldAccess {
                                            object: Box::new(ident_expr("g")),
                                            field: "p1".to_string(),
                                            span: dummy_span(),
                                        }),
                                        field: "x".to_string(),
                                        span: dummy_span(),
                                    }),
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
                }),
            ],
        };

        let result = codegen::jit_run(&program);
        assert!(result.is_ok(), "JIT run failed: {:?}", result.err());
        assert_eq!(
            result.unwrap(),
            24,
            "Byte offset delta &g.p2.y - &g.p1.x must be 24"
        );
    }

    // ═════════════════════════════════════════════════════════════════════════════
    // SECTION 2: LLVM MODULE PASSMANAGER ACROSS O0, O1, O2, O3
    // ═════════════════════════════════════════════════════════════════════════════

    #[test]
    #[cfg(feature = "codegen")]
    fn test_llvm_passmanager_dead_stores_and_allocas_across_opt_levels() {
        // Code with multiple dead stores and redundant allocas:
        // x is initialized to 1, then overwritten with 2, then overwritten with 3
        // dead_alloca is allocated and set to 999, never used
        // y = x + 10
        // return y
        let code = r#"
        cook dead_store_test || ~> d-_-b {uwu}
            jk x ~> 1 >_<
            x ~> 2 >_<
            x ~> 3 >_<
            jk dead_var ~> 999 >_<
            jk y ~> x +_+ 10 >_<
            cooked y >_<
        {owo}

        cook main || ~> d-_-b {uwu}
            cooked dead_store_test // >_<
        {owo}
    "#;

        let program = parse_code(code);

        let path_o0 = "/tmp/adv_test_o0.ll";
        let path_o1 = "/tmp/adv_test_o1.ll";
        let path_o2 = "/tmp/adv_test_o2.ll";
        let path_o3 = "/tmp/adv_test_o3.ll";

        compile_to_llvm_ir(&program, path_o0, OptLevel::O0).expect("O0 compile");
        compile_to_llvm_ir(&program, path_o1, OptLevel::O1).expect("O1 compile");
        compile_to_llvm_ir(&program, path_o2, OptLevel::O2).expect("O2 compile");
        compile_to_llvm_ir(&program, path_o3, OptLevel::O3).expect("O3 compile");

        let ir_o0 = std::fs::read_to_string(path_o0).expect("read O0");
        let ir_o1 = std::fs::read_to_string(path_o1).expect("read O1");
        let ir_o2 = std::fs::read_to_string(path_o2).expect("read O2");
        let ir_o3 = std::fs::read_to_string(path_o3).expect("read O3");

        for p in [path_o0, path_o1, path_o2, path_o3] {
            std::fs::remove_file(p).expect("cleanup temp IR file");
        }

        // O0 retains allocas and stores
        assert!(ir_o0.contains("alloca"), "O0 must retain stack allocas");
        assert!(ir_o0.contains("store"), "O0 must retain stores");

        // O1 / O2 / O3 eliminate all allocas in dead_store_test via SROA
        assert!(
            !ir_o1.contains("%x = alloca") && !ir_o1.contains("%dead_var = alloca"),
            "O1 must eliminate local allocas"
        );
        assert!(!ir_o2.contains("alloca"), "O2 must eliminate allocas");
        assert!(!ir_o3.contains("alloca"), "O3 must eliminate allocas");

        // In O3, constant propagation and dead store elimination should fold return to 13
        assert!(
            ir_o3.contains("13"),
            "O3 must fold result (3 + 10 = 13) into constant"
        );
    }

    #[test]
    #[cfg(feature = "codegen")]
    fn test_llvm_passmanager_complex_loops_and_invariants() {
        // Nested while loops with loop-invariant calculation:
        let code = r#"
        cook loop_opt |d-_-b n| ~> d-_-b {uwu}
            jk i ~> 0 >_<
            jk total ~> 0 >_<
            doomscroll i <3 n {uwu}
                jk inv ~> 42 *_* 10 >_<
                total ~> total +_+ inv >_<
                i ~> i +_+ 1 >_<
            {owo}
            cooked total >_<
        {owo}

        cook main || ~> d-_-b {uwu}
            cooked loop_opt 5 // >_<
        {owo}
    "#;

        let program = parse_code(code);

        let path_o0 = "/tmp/adv_loop_o0.ll";
        let path_o3 = "/tmp/adv_loop_o3.ll";

        compile_to_llvm_ir(&program, path_o0, OptLevel::O0).expect("O0 loop compile");
        compile_to_llvm_ir(&program, path_o3, OptLevel::O3).expect("O3 loop compile");

        let ir_o0 = std::fs::read_to_string(path_o0).expect("read O0 loop");
        let ir_o3 = std::fs::read_to_string(path_o3).expect("read O3 loop");

        for p in [path_o0, path_o3] {
            std::fs::remove_file(p).expect("cleanup temp IR file");
        }

        // O0 IR has loop branch blocks and allocas
        assert!(ir_o0.contains("alloca"), "O0 must have allocas");

        // O3 IR hoists or constant-folds the invariant multiplication
        assert!(
            !ir_o3.contains("alloca"),
            "O3 loop must eliminate stack allocas via SROA"
        );
    }

    #[test]
    #[cfg(feature = "codegen")]
    fn test_llvm_passmanager_algebraic_identities_and_instcombine() {
        // Expressions containing algebraic identities:
        // ((x * 1 + 0) * 0) + (x / 1) - (x - x)
        // In O0, multiplication by 1, addition of 0, etc. emit instructions.
        // In O3, InstCombine simplifies to x!
        let code = r#"
        cook simplify_expr |d-_-b x| ~> d-_-b {uwu}
            jk a ~> x *_* 1 >_<
            jk b ~> a +_+ 0 >_<
            jk c ~> b *_* 0 >_<
            jk d ~> x /_/ 1 >_<
            jk e ~> x -_- x >_<
            cooked c +_+ d -_- e >_<
        {owo}

        cook main || ~> d-_-b {uwu}
            cooked simplify_expr 77 // >_<
        {owo}
    "#;

        let program = parse_code(code);

        let path_o0 = "/tmp/adv_id_o0.ll";
        let path_o3 = "/tmp/adv_id_o3.ll";

        compile_to_llvm_ir(&program, path_o0, OptLevel::O0).expect("O0 identities");
        compile_to_llvm_ir(&program, path_o3, OptLevel::O3).expect("O3 identities");

        let ir_o0 = std::fs::read_to_string(path_o0).expect("read O0 id");
        let ir_o3 = std::fs::read_to_string(path_o3).expect("read O3 id");

        for p in [path_o0, path_o3] {
            std::fs::remove_file(p).expect("cleanup temp IR file");
        }

        // In O0, no LLVM passes are run: all variables are stack-allocated with alloca,
        // and every read/write produces load and store instructions in LLVM IR.
        assert!(ir_o0.contains("alloca"), "O0 must contain stack allocas");
        assert!(ir_o0.contains("store"), "O0 must contain memory stores");
        assert!(ir_o0.contains("load"), "O0 must contain memory loads");

        // In O3, LLVM PassManager executes SROA, GVN, and Mem2Reg pipelines:
        // All allocas, stores, and loads are promoted into pure SSA register operations.
        assert!(
            !ir_o3.contains("alloca"),
            "O3 must eliminate stack allocas via SROA"
        );
        assert!(
            !ir_o3.contains("store"),
            "O3 must eliminate memory stores via Mem2Reg/DSE"
        );
        assert!(
            !ir_o3.contains("load"),
            "O3 must eliminate memory loads via Mem2Reg"
        );
    }
} // end mod codegen_stress
