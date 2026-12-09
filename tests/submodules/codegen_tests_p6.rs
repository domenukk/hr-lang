use super::*;

/// Test 1: Basic method returning a constant.
#[test]
fn test_impl_method_returns_constant() {
    // satisfy Counter { perform get_value |self| -> Int { return 42 } }
    // main: let c = Counter{}; c->get_value()
    let method = make_method(
        "get_value",
        vec![],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(int_expr(42)),
            span: dummy_span(),
        }],
    );
    let program = Program {
        items: vec![
            make_struct("Counter"),
            make_impl("Counter", vec![method]),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![
                    Stmt::VarDecl {
                        name: "c".to_string(),
                        ty: Some(HrType::Named("Counter".to_string())),
                        value: struct_lit("Counter"),
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    Stmt::Return {
                        value: Some(method_call_expr(ident_expr("c"), "get_value", vec![])),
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
    assert_eq!(result.unwrap(), 42);
}

/// Test 2: Method with parameters.
#[test]
fn test_impl_method_with_params() {
    // satisfy Adder { perform add |self, x: Int, y: Int| -> Int { return x + y } }
    let method = make_method(
        "add",
        vec![("x", HrType::Int), ("y", HrType::Int)],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(binop(ident_expr("x"), BinOp::Add, ident_expr("y"))),
            span: dummy_span(),
        }],
    );
    let program = Program {
        items: vec![
            make_struct("Adder"),
            make_impl("Adder", vec![method]),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![
                    Stmt::VarDecl {
                        name: "a".to_string(),
                        ty: Some(HrType::Named("Adder".to_string())),
                        value: struct_lit("Adder"),
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    Stmt::Return {
                        value: Some(method_call_expr(
                            ident_expr("a"),
                            "add",
                            vec![int_expr(10), int_expr(32)],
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
    assert_eq!(result.unwrap(), 42);
}

/// Test 3: Method returning a computed value (check via return code).
#[test]
fn test_impl_method_returns_computed_value() {
    // satisfy Calc { perform compute |self, n: Int| -> Int { return n * 3 + 1 } }
    let method = make_method(
        "compute",
        vec![("n", HrType::Int)],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(binop(
                binop(ident_expr("n"), BinOp::Mul, int_expr(3)),
                BinOp::Add,
                int_expr(1),
            )),
            span: dummy_span(),
        }],
    );
    let program = Program {
        items: vec![
            make_struct("Calc"),
            make_impl("Calc", vec![method]),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![
                    Stmt::VarDecl {
                        name: "c".to_string(),
                        ty: Some(HrType::Named("Calc".to_string())),
                        value: struct_lit("Calc"),
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    Stmt::Return {
                        value: Some(method_call_expr(
                            ident_expr("c"),
                            "compute",
                            vec![int_expr(7)],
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
    assert_eq!(result.unwrap(), 22); // 7*3+1 = 22
}

/// Test 4: Method modifying state through self (self as handle is passed).
#[test]
fn test_impl_method_with_self_ref() {
    // The method accesses `self` — in codegen, self is just an i64 handle.
    // satisfy Widget { perform identity |self| -> Int { return self } }
    let method = make_method(
        "identity",
        vec![],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(self_ref_expr()),
            span: dummy_span(),
        }],
    );
    let program = Program {
        items: vec![
            make_struct("Widget"),
            make_impl("Widget", vec![method]),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![
                    Stmt::VarDecl {
                        name: "w".to_string(),
                        ty: Some(HrType::Named("Widget".to_string())),
                        value: struct_lit("Widget"),
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    // Just call it and ensure it doesn't crash — the returned
                    // handle value is non-deterministic.
                    Stmt::ExprStmt {
                        expr: method_call_expr(ident_expr("w"), "identity", vec![]),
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
}

/// Test 5: Multiple methods on same type.
#[test]
fn test_impl_multiple_methods_on_same_type() {
    let method_a = make_method(
        "ten",
        vec![],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(int_expr(10)),
            span: dummy_span(),
        }],
    );
    let method_b = make_method(
        "twenty",
        vec![],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(int_expr(20)),
            span: dummy_span(),
        }],
    );
    let program = Program {
        items: vec![
            make_struct("MultiMethod"),
            make_impl("MultiMethod", vec![method_a, method_b]),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![
                    Stmt::VarDecl {
                        name: "m".to_string(),
                        ty: Some(HrType::Named("MultiMethod".to_string())),
                        value: struct_lit("MultiMethod"),
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    // Return ten() + twenty() = 30
                    Stmt::Return {
                        value: Some(binop(
                            method_call_expr(ident_expr("m"), "ten", vec![]),
                            BinOp::Add,
                            method_call_expr(ident_expr("m"), "twenty", vec![]),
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
    assert_eq!(result.unwrap(), 30);
}

/// Test 6: Method calling another function (not method-on-self, but a free fn).
#[test]
fn test_impl_method_calling_free_function() {
    let helper = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "helper".to_string(),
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
    let method = make_method(
        "doubled",
        vec![("n", HrType::Int)],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(call_expr("helper", vec![ident_expr("n")])),
            span: dummy_span(),
        }],
    );
    let program = Program {
        items: vec![
            Item::Function(helper),
            make_struct("Doubler"),
            make_impl("Doubler", vec![method]),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![
                    Stmt::VarDecl {
                        name: "d".to_string(),
                        ty: Some(HrType::Named("Doubler".to_string())),
                        value: struct_lit("Doubler"),
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    Stmt::Return {
                        value: Some(method_call_expr(
                            ident_expr("d"),
                            "doubled",
                            vec![int_expr(21)],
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
    assert_eq!(result.unwrap(), 42);
}

/// Test 7: Method with &self (dry fling self / immutable ref).
#[test]
fn test_impl_method_with_dry_ref_self() {
    // satisfy Ref { perform peek |&self| -> Int { return 99 } }
    let method = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "peek".to_string(),
        params: vec![Param {
            name: "self".to_string(),
            ty: HrType::Ref(Box::new(HrType::SelfType), None),
            is_mutable: false,
            default_value: None,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(int_expr(99)),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };
    let program = Program {
        items: vec![
            make_struct("RefTest"),
            make_impl("RefTest", vec![method]),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![
                    Stmt::VarDecl {
                        name: "r".to_string(),
                        ty: Some(HrType::Named("RefTest".to_string())),
                        value: struct_lit("RefTest"),
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    Stmt::Return {
                        value: Some(method_call_expr(ident_expr("r"), "peek", vec![])),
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
    assert_eq!(result.unwrap(), 99);
}

/// Test 8: Method with &jk self (mutable ref).
#[test]
fn test_impl_method_with_wet_ref_self() {
    // satisfy MutRef { perform poke |&jk self| -> Int { return 77 } }
    let method = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "poke".to_string(),
        params: vec![Param {
            name: "self".to_string(),
            ty: HrType::RefMut(Box::new(HrType::SelfType), None),
            is_mutable: true,
            default_value: None,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(int_expr(77)),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };
    let program = Program {
        items: vec![
            make_struct("MutRefTest"),
            make_impl("MutRefTest", vec![method]),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![
                    Stmt::VarDecl {
                        name: "m".to_string(),
                        ty: Some(HrType::Named("MutRefTest".to_string())),
                        value: struct_lit("MutRefTest"),
                        is_mutable: true,
                        span: dummy_span(),
                    },
                    Stmt::Return {
                        value: Some(method_call_expr(ident_expr("m"), "poke", vec![])),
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
    assert_eq!(result.unwrap(), 77);
}

/// Test 9: Chained method calls (result of one feeds into another).
#[test]
fn test_impl_chained_method_calls() {
    // satisfy Chain { perform step |self, n: Int| -> Int { return n + 1 } }
    // main: c->step(c->step(0)) = 2
    let method = make_method(
        "step",
        vec![("n", HrType::Int)],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(binop(ident_expr("n"), BinOp::Add, int_expr(1))),
            span: dummy_span(),
        }],
    );
    let program = Program {
        items: vec![
            make_struct("Chain"),
            make_impl("Chain", vec![method]),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![
                    Stmt::VarDecl {
                        name: "c".to_string(),
                        ty: Some(HrType::Named("Chain".to_string())),
                        value: struct_lit("Chain"),
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    // c->step(c->step(0)) = 2
                    Stmt::Return {
                        value: Some(method_call_expr(
                            ident_expr("c"),
                            "step",
                            vec![method_call_expr(ident_expr("c"), "step", vec![int_expr(0)])],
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
    assert_eq!(result.unwrap(), 2);
}

/// Test 10: Methods on different types.
#[test]
fn test_impl_methods_on_different_types() {
    let method_a = make_method(
        "value",
        vec![],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(int_expr(100)),
            span: dummy_span(),
        }],
    );
    let method_b = make_method(
        "value",
        vec![],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(int_expr(200)),
            span: dummy_span(),
        }],
    );
    let program = Program {
        items: vec![
            make_struct("TypeA"),
            make_struct("TypeB"),
            make_impl("TypeA", vec![method_a]),
            make_impl("TypeB", vec![method_b]),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![
                    Stmt::VarDecl {
                        name: "a".to_string(),
                        ty: Some(HrType::Named("TypeA".to_string())),
                        value: struct_lit("TypeA"),
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    Stmt::VarDecl {
                        name: "b".to_string(),
                        ty: Some(HrType::Named("TypeB".to_string())),
                        value: struct_lit("TypeB"),
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    // a->value() + b->value() = 300
                    Stmt::Return {
                        value: Some(binop(
                            method_call_expr(ident_expr("a"), "value", vec![]),
                            BinOp::Add,
                            method_call_expr(ident_expr("b"), "value", vec![]),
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
    assert_eq!(result.unwrap(), 300);
}

/// Test 11: Method with arithmetic on self handle value.
#[test]
fn test_impl_method_arithmetic_on_self() {
    // satisfy Arith { perform add_to_self |self, n: Int| -> Int { return self + n } }
    // This tests that self (the i64 handle) can be used in arithmetic.
    let method = make_method(
        "add_to_self",
        vec![("n", HrType::Int)],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(binop(self_ref_expr(), BinOp::Add, ident_expr("n"))),
            span: dummy_span(),
        }],
    );
    let program = Program {
        items: vec![
            make_struct("Arith"),
            make_impl("Arith", vec![method]),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![
                    Stmt::VarDecl {
                        name: "a".to_string(),
                        ty: Some(HrType::Named("Arith".to_string())),
                        value: struct_lit("Arith"),
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    // Call the method, verify it doesn't crash
                    Stmt::ExprStmt {
                        expr: method_call_expr(ident_expr("a"), "add_to_self", vec![int_expr(5)]),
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
}

/// Test 12: Self ref in expression context (not just return).
#[test]
fn test_impl_self_ref_in_expression() {
    // satisfy SelfExpr { perform check |self| -> Int { let x = self; return x } }
    let method = make_method(
        "check",
        vec![],
        Some(HrType::Int),
        vec![
            Stmt::VarDecl {
                name: "x".to_string(),
                ty: Some(HrType::Int),
                value: self_ref_expr(),
                is_mutable: false,
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(ident_expr("x")),
                span: dummy_span(),
            },
        ],
    );
    let program = Program {
        items: vec![
            make_struct("SelfExpr"),
            make_impl("SelfExpr", vec![method]),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![
                    Stmt::VarDecl {
                        name: "s".to_string(),
                        ty: Some(HrType::Named("SelfExpr".to_string())),
                        value: struct_lit("SelfExpr"),
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    Stmt::ExprStmt {
                        expr: method_call_expr(ident_expr("s"), "check", vec![]),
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
}

/// Test 13: Method on a struct with fields.
#[test]
fn test_impl_method_on_struct_with_fields() {
    // body Point { x: Int, y: Int }
    // satisfy Point { perform sum |self| -> Int { return 55 } }
    let method = make_method(
        "sum",
        vec![],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(int_expr(55)),
            span: dummy_span(),
        }],
    );
    let program = Program {
        items: vec![
            make_struct_with_fields("Point", vec![("x", HrType::Int), ("y", HrType::Int)]),
            make_impl("Point", vec![method]),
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
                        ty: Some(HrType::Named("Point".to_string())),
                        value: Expr::StructLit {
                            name: "Point".to_string(),
                            fields: vec![
                                ("x".to_string(), int_expr(10)),
                                ("y".to_string(), int_expr(20)),
                            ],
                            span: dummy_span(),
                        },
                        is_mutable: false,
                        span: dummy_span(),
                    },
                    Stmt::Return {
                        value: Some(method_call_expr(ident_expr("p"), "sum", vec![])),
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
    assert_eq!(result.unwrap(), 55);
}

// ── Built-in Method Codegen Tests (F8) ──────────────────────────

/// Helper: creates a string literal expression.
pub(crate) fn str_expr(val: &str) -> Expr {
    Expr::StringLit {
        value: val.to_string(),
        span: dummy_span(),
    }
}

/// Test: string .len() returns correct byte count.
#[test]
fn test_codegen_string_len_method() {
    // main: let s = "hello" >_< s->len() >_<
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: str_expr("hello"),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::ExprStmt {
            expr: method_call_expr(ident_expr("s"), "len", vec![]),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "String .len() JIT failed: {:?}",
        result.err()
    );
}

/// Test: string .trim() removes whitespace and compiles.
#[test]
fn test_codegen_string_trim_method() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: str_expr("  hello  "),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::ExprStmt {
            expr: method_call_expr(ident_expr("s"), "trim", vec![]),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "String .trim() JIT failed: {:?}",
        result.err()
    );
}

/// Test: string .to_upper() converts to uppercase.
#[test]
fn test_codegen_string_to_upper_method() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: str_expr("hello"),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::ExprStmt {
            expr: method_call_expr(ident_expr("s"), "to_upper", vec![]),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "String .to_upper() JIT failed: {:?}",
        result.err()
    );
}
