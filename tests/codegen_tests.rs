//! Codegen tests for HR-Lang LLVM backend.
//! All tests are gated behind the `codegen` feature.

#![cfg(feature = "codegen")]

pub(crate) use hr_lang::{
    ast::{
        types::HrType, BinOp, Expr, FieldDecl, FunctionDecl, ImplBlock, Item, MatchArm, Param,
        Pattern, Program, Stmt, StructDecl,
    },
    codegen,
    span::Span,
};

pub(crate) fn dummy_span() -> Span {
    Span::new(1, 1, 0, 0)
}

/// Helper: creates a simple program with a single main function.
pub(crate) fn program_with_main(body: Vec<Stmt>) -> Program {
    Program {
        items: vec![Item::Function(FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "main".to_string(),
            params: vec![],
            return_type: Some(HrType::Void),
            body,
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: dummy_span(),
        })],
    }
}

/// Helper: creates a program with a user function + main that calls it.
pub(crate) fn program_with_func_and_main(func: FunctionDecl, main_body: Vec<Stmt>) -> Program {
    Program {
        items: vec![
            Item::Function(func),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Void),
                body: main_body,
                is_public: false,
                where_clauses: vec![],
                type_params: vec![],
                lifetime_params: vec![],
                span: dummy_span(),
            }),
        ],
    }
}

/// Helper: make an integer literal expression.
pub(crate) fn int_expr(val: i64) -> Expr {
    Expr::IntLit {
        value: val,
        span: dummy_span(),
    }
}

/// Helper: make a float literal expression.
pub(crate) fn float_expr(val: f64) -> Expr {
    Expr::FloatLit {
        value: val.to_string(),
        span: dummy_span(),
    }
}

/// Helper: make an identifier expression.
pub(crate) fn ident_expr(name: &str) -> Expr {
    Expr::Ident {
        name: name.to_string(),
        span: dummy_span(),
    }
}

/// Helper: make a binary operation expression.
pub(crate) fn binop(left: Expr, op: BinOp, right: Expr) -> Expr {
    Expr::BinaryOp {
        left: Box::new(left),
        op,
        right: Box::new(right),
        span: dummy_span(),
    }
}

/// Helper: make a function call expression.
pub(crate) fn call_expr(name: &str, args: Vec<Expr>) -> Expr {
    Expr::Call {
        callee: Box::new(ident_expr(name)),
        args,
        labels: vec![],
        span: dummy_span(),
    }
}

// ── Basic Arithmetic Tests ──────────────────────────────────────

#[test]
pub(crate) fn test_codegen_simple_integer_addition() {
    // main returns 0, with a top-level stmt: 3 + 4
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: binop(int_expr(3), BinOp::Add, int_expr(4)),
        span: dummy_span(),
    }]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok(), "JIT run failed: {:?}", result.err());
    assert_eq!(result.unwrap(), 0); // main returns 0
}

#[test]
pub(crate) fn test_codegen_integer_subtraction() {
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: binop(int_expr(10), BinOp::Sub, int_expr(3)),
        span: dummy_span(),
    }]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

#[test]
pub(crate) fn test_codegen_integer_multiplication() {
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: binop(int_expr(6), BinOp::Mul, int_expr(7)),
        span: dummy_span(),
    }]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

#[test]
pub(crate) fn test_codegen_integer_division() {
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: binop(int_expr(42), BinOp::Div, int_expr(6)),
        span: dummy_span(),
    }]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

#[test]
pub(crate) fn test_codegen_integer_modulo() {
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: binop(int_expr(17), BinOp::Mod, int_expr(5)),
        span: dummy_span(),
    }]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

// ── Variable Tests ──────────────────────────────────────────────

#[test]
pub(crate) fn test_codegen_variable_declaration() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "x".to_string(),
            ty: Some(HrType::Int),
            value: int_expr(42),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::ExprStmt {
            expr: ident_expr("x"),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

#[test]
pub(crate) fn test_codegen_variable_assignment() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "x".to_string(),
            ty: Some(HrType::Int),
            value: int_expr(10),
            is_mutable: true,
            span: dummy_span(),
        },
        Stmt::Assignment {
            target: Box::new(ident_expr("x")),
            value: int_expr(20),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

// ── Function Tests ──────────────────────────────────────────────

#[test]
pub(crate) fn test_codegen_function_definition_and_call() {
    let add_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "add".to_string(),
        params: vec![
            Param {
                name: "a".to_string(),
                ty: HrType::Int,
                is_mutable: false,
                default_value: None,
                span: dummy_span(),
            },
            Param {
                name: "b".to_string(),
                ty: HrType::Int,
                is_mutable: false,
                default_value: None,
                span: dummy_span(),
            },
        ],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::Add, ident_expr("b"))),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_func_and_main(
        add_fn,
        vec![Stmt::ExprStmt {
            expr: call_expr("add", vec![int_expr(3), int_expr(4)]),
            span: dummy_span(),
        }],
    );
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

#[test]
pub(crate) fn test_codegen_recursive_factorial() {
    // perform factorial |n: d-_-b| ~> d-_-b {uwu}
    //   vibe n <=3 1 {uwu}
    //     cooked 1 >_<
    //   {owo}
    //   cooked n *_* factorial(n -_- 1) >_<
    // {owo}
    let factorial_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "factorial".to_string(),
        params: vec![Param {
            name: "n".to_string(),
            ty: HrType::Int,
            is_mutable: false,
            default_value: None,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![
            Stmt::If {
                condition: binop(ident_expr("n"), BinOp::Le, int_expr(1)),
                then_body: vec![Stmt::Return {
                    value: Some(int_expr(1)),
                    span: dummy_span(),
                }],
                else_if_clauses: vec![],
                else_body: None,
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(binop(
                    ident_expr("n"),
                    BinOp::Mul,
                    call_expr(
                        "factorial",
                        vec![binop(ident_expr("n"), BinOp::Sub, int_expr(1))],
                    ),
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

    let program = program_with_func_and_main(
        factorial_fn,
        vec![Stmt::ExprStmt {
            expr: call_expr("factorial", vec![int_expr(5)]),
            span: dummy_span(),
        }],
    );
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

#[test]
pub(crate) fn test_codegen_fibonacci() {
    let fib_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "fib".to_string(),
        params: vec![Param {
            name: "n".to_string(),
            ty: HrType::Int,
            is_mutable: false,
            default_value: None,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![
            Stmt::If {
                condition: binop(ident_expr("n"), BinOp::Le, int_expr(1)),
                then_body: vec![Stmt::Return {
                    value: Some(ident_expr("n")),
                    span: dummy_span(),
                }],
                else_if_clauses: vec![],
                else_body: None,
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(binop(
                    call_expr("fib", vec![binop(ident_expr("n"), BinOp::Sub, int_expr(1))]),
                    BinOp::Add,
                    call_expr("fib", vec![binop(ident_expr("n"), BinOp::Sub, int_expr(2))]),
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

    let program = program_with_func_and_main(
        fib_fn,
        vec![Stmt::ExprStmt {
            expr: call_expr("fib", vec![int_expr(10)]),
            span: dummy_span(),
        }],
    );
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

// ── Control Flow Tests ──────────────────────────────────────────

#[test]
pub(crate) fn test_codegen_if_else_control_flow() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "x".to_string(),
            ty: Some(HrType::Int),
            value: int_expr(10),
            is_mutable: true,
            span: dummy_span(),
        },
        Stmt::If {
            condition: Expr::BoolLit {
                value: true,
                span: dummy_span(),
            },
            then_body: vec![Stmt::Assignment {
                target: Box::new(ident_expr("x")),
                value: int_expr(1),
                span: dummy_span(),
            }],
            else_if_clauses: vec![],
            else_body: Some(vec![Stmt::Assignment {
                target: Box::new(ident_expr("x")),
                value: int_expr(2),
                span: dummy_span(),
            }]),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

#[test]
pub(crate) fn test_codegen_while_loop() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "i".to_string(),
            ty: Some(HrType::Int),
            value: int_expr(0),
            is_mutable: true,
            span: dummy_span(),
        },
        Stmt::While {
            condition: binop(ident_expr("i"), BinOp::Lt, int_expr(10)),
            body: vec![Stmt::Assignment {
                target: Box::new(ident_expr("i")),
                value: binop(ident_expr("i"), BinOp::Add, int_expr(1)),
                span: dummy_span(),
            }],
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

// ── Nested Expression Tests ─────────────────────────────────────

#[test]
pub(crate) fn test_codegen_nested_arithmetic() {
    // (3 + 4) * (5 - 2)
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: binop(
            binop(int_expr(3), BinOp::Add, int_expr(4)),
            BinOp::Mul,
            binop(int_expr(5), BinOp::Sub, int_expr(2)),
        ),
        span: dummy_span(),
    }]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

// ── Boolean Expression Tests ────────────────────────────────────

#[test]
pub(crate) fn test_codegen_boolean_expressions() {
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: Expr::BoolLit {
            value: true,
            span: dummy_span(),
        },
        span: dummy_span(),
    }]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

#[test]
pub(crate) fn test_codegen_comparison_operators() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "a".to_string(),
            ty: Some(HrType::Int),
            value: int_expr(5),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::VarDecl {
            name: "b".to_string(),
            ty: Some(HrType::Int),
            value: int_expr(10),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::ExprStmt {
            expr: binop(ident_expr("a"), BinOp::Lt, ident_expr("b")),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

// ── Float Tests ─────────────────────────────────────────────────

#[test]
pub(crate) fn test_codegen_float_arithmetic() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "x".to_string(),
            ty: Some(HrType::Float),
            value: float_expr(3.15),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::VarDecl {
            name: "y".to_string(),
            ty: Some(HrType::Float),
            value: float_expr(2.0),
            is_mutable: false,
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

// ── Multiple Function Tests ─────────────────────────────────────

#[test]
pub(crate) fn test_codegen_multiple_functions() {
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

    let program = Program {
        items: vec![
            Item::Function(double_fn),
            Item::Function(triple_fn),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Void),
                body: vec![
                    Stmt::ExprStmt {
                        expr: call_expr("double", vec![int_expr(5)]),
                        span: dummy_span(),
                    },
                    Stmt::ExprStmt {
                        expr: call_expr("triple", vec![int_expr(3)]),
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
    assert!(result.is_ok());
}

// ── AOT Compilation Tests ───────────────────────────────────────

#[test]
pub(crate) fn test_codegen_compile_produces_binary() {
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: int_expr(42),
        span: dummy_span(),
    }]);
    let output = "/tmp/hr_test_binary";
    let result = codegen::compile(&program, output, codegen::OptLevel::O0);
    assert!(result.is_ok(), "Compile failed: {:?}", result.err());
    assert!(std::path::Path::new(output).exists(), "Binary not created");
    std::fs::remove_file(output).expect("cleanup compiled test binary");
}

#[test]
pub(crate) fn test_codegen_o1_compiles() {
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: binop(int_expr(1), BinOp::Add, int_expr(2)),
        span: dummy_span(),
    }]);
    let output = "/tmp/hr_test_o1";
    let result = codegen::compile(&program, output, codegen::OptLevel::O1);
    assert!(result.is_ok());
    std::fs::remove_file(output).expect("cleanup compiled test binary");
}

// ── LLVM IR Validity Tests ──────────────────────────────────────

#[test]
pub(crate) fn test_codegen_generated_ir_is_valid() {
    // If compile_program + jit_run succeeds, the IR is valid (verify is called internally).
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "x".to_string(),
            ty: Some(HrType::Int),
            value: int_expr(10),
            is_mutable: true,
            span: dummy_span(),
        },
        Stmt::Assignment {
            target: Box::new(ident_expr("x")),
            value: binop(ident_expr("x"), BinOp::Add, int_expr(5)),
            span: dummy_span(),
        },
    ]);

    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "IR verification via JIT failed: {:?}",
        result.err()
    );
}

#[test]
pub(crate) fn test_codegen_empty_main_runs() {
    let program = program_with_main(vec![]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
    assert_eq!(result.unwrap(), 0);
}

// ── Print Tests ─────────────────────────────────────────────────

#[test]
pub(crate) fn test_codegen_print_integer() {
    let program = program_with_main(vec![Stmt::Print {
        expr: int_expr(42),
        span: dummy_span(),
    }]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

// ── Unary Op Tests ──────────────────────────────────────────────

#[test]
pub(crate) fn test_codegen_negation() {
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: Expr::UnaryOp {
            op: hr_lang::ast::UnaryOp::Neg,
            operand: Box::new(int_expr(42)),
            span: dummy_span(),
        },
        span: dummy_span(),
    }]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

// ── Value-Correctness Tests (using jit_call) ────────────────────

/// Helper: creates a program with a single named function (no main needed for jit_call).
pub(crate) fn program_with_function(func: FunctionDecl) -> Program {
    Program {
        items: vec![
            Item::Function(func),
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
        ],
    }
}

/// Helper: creates a function that takes i64 params and returns i64.
pub(crate) fn make_fn(name: &str, params: Vec<&str>, body: Vec<Stmt>) -> FunctionDecl {
    FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: name.to_string(),
        params: params
            .iter()
            .map(|p| Param {
                name: p.to_string(),
                ty: HrType::Int,
                is_mutable: false,
                default_value: None,
                span: dummy_span(),
            })
            .collect(),
        return_type: Some(HrType::Int),
        body,
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    }
}

#[test]
pub(crate) fn test_jit_call_add_returns_correct_value() {
    let f = make_fn(
        "add",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::Add, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    let result = codegen::jit_call(&program, "add", &[3, 4]);
    assert_eq!(result.unwrap(), 7);
}

#[test]
pub(crate) fn test_jit_call_subtraction_returns_correct_value() {
    let f = make_fn(
        "sub",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::Sub, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "sub", &[10, 3]).unwrap(), 7);
}

#[test]
pub(crate) fn test_jit_call_multiplication() {
    let f = make_fn(
        "mul",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::Mul, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "mul", &[6, 7]).unwrap(), 42);
}

#[test]
pub(crate) fn test_jit_call_division() {
    let f = make_fn(
        "div",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::Div, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "div", &[42, 6]).unwrap(), 7);
}

#[test]
pub(crate) fn test_jit_call_modulo() {
    let f = make_fn(
        "modfn",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::Mod, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "modfn", &[17, 5]).unwrap(), 2);
}

// ── COD-01 Tests: Strength Reduction and Zero-Guard Panic Traps ──────

#[test]
pub(crate) fn test_cod01_strength_reduction_multiplication_power_of_two() {
    // Test x * 8 (power of two right operand)
    let f1 = make_fn(
        "mul_pow2_r",
        vec!["x"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("x"), BinOp::Mul, int_expr(8))),
            span: dummy_span(),
        }],
    );
    let p1 = program_with_function(f1);
    assert_eq!(codegen::jit_call(&p1, "mul_pow2_r", &[5]).unwrap(), 40);
    assert_eq!(codegen::jit_call(&p1, "mul_pow2_r", &[-3]).unwrap(), -24);

    // Test 16 * x (power of two left operand)
    let f2 = make_fn(
        "mul_pow2_l",
        vec!["x"],
        vec![Stmt::Return {
            value: Some(binop(int_expr(16), BinOp::Mul, ident_expr("x"))),
            span: dummy_span(),
        }],
    );
    let p2 = program_with_function(f2);
    assert_eq!(codegen::jit_call(&p2, "mul_pow2_l", &[4]).unwrap(), 64);

    // Test x * 1 (power of two shift count 0)
    let f3 = make_fn(
        "mul_pow2_one",
        vec!["x"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("x"), BinOp::Mul, int_expr(1))),
            span: dummy_span(),
        }],
    );
    let p3 = program_with_function(f3);
    assert_eq!(codegen::jit_call(&p3, "mul_pow2_one", &[42]).unwrap(), 42);
}

#[test]
pub(crate) fn test_cod01_strength_reduction_division_power_of_two() {
    // Test x / 4 (signed division by power of two -> ashr)
    let f1 = make_fn(
        "div_pow2",
        vec!["x"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("x"), BinOp::Div, int_expr(4))),
            span: dummy_span(),
        }],
    );
    let p1 = program_with_function(f1);
    assert_eq!(codegen::jit_call(&p1, "div_pow2", &[32]).unwrap(), 8);
    assert_eq!(codegen::jit_call(&p1, "div_pow2", &[100]).unwrap(), 25);

    // Test x / 64
    let f2 = make_fn(
        "div_pow2_large",
        vec!["x"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("x"), BinOp::Div, int_expr(64))),
            span: dummy_span(),
        }],
    );
    let p2 = program_with_function(f2);
    assert_eq!(codegen::jit_call(&p2, "div_pow2_large", &[512]).unwrap(), 8);
}

#[test]
pub(crate) fn test_cod01_strength_reduction_modulo_power_of_two() {
    // Test x % 8 (modulo power of two -> bitwise and with 7)
    let f1 = make_fn(
        "mod_pow2",
        vec!["x"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("x"), BinOp::Mod, int_expr(8))),
            span: dummy_span(),
        }],
    );
    let p1 = program_with_function(f1);
    assert_eq!(codegen::jit_call(&p1, "mod_pow2", &[19]).unwrap(), 3); // 19 % 8 = 3, 19 & 7 = 3
    assert_eq!(codegen::jit_call(&p1, "mod_pow2", &[64]).unwrap(), 0);

    // Test x % 16
    let f2 = make_fn(
        "mod_pow2_16",
        vec!["x"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("x"), BinOp::Mod, int_expr(16))),
            span: dummy_span(),
        }],
    );
    let p2 = program_with_function(f2);
    assert_eq!(codegen::jit_call(&p2, "mod_pow2_16", &[31]).unwrap(), 15);
}

#[test]
#[should_panic(expected = "Attempted to divide by zero!")]
pub(crate) fn test_cod01_zero_division_guard_panic() {
    // Test dynamic division by zero triggers runtime panic trap cleanly
    let f = make_fn(
        "div_dynamic",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::Div, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);

    // Non-zero division should work normally
    assert_eq!(
        codegen::jit_call(&program, "div_dynamic", &[42, 6]).unwrap(),
        7
    );

    // Zero division should trigger panic trap without SIGFPE crash
    let res = codegen::jit_call(&program, "div_dynamic", &[42, 0]);
    panic!("expected division-by-zero panic, got {res:?}");
}

#[test]
#[should_panic(expected = "Attempted to divide by zero!")]
pub(crate) fn test_cod01_zero_modulo_guard_panic() {
    // Test dynamic modulo by zero triggers runtime panic trap cleanly
    let f = make_fn(
        "mod_dynamic",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::Mod, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);

    // Non-zero modulo should work normally
    assert_eq!(
        codegen::jit_call(&program, "mod_dynamic", &[17, 5]).unwrap(),
        2
    );

    // Zero modulo should trigger panic trap without SIGFPE crash
    let res = codegen::jit_call(&program, "mod_dynamic", &[17, 0]);
    panic!("expected modulo-by-zero panic, got {res:?}");
}

#[test]
pub(crate) fn test_jit_call_factorial_value() {
    let factorial_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "factorial".to_string(),
        params: vec![Param {
            name: "n".to_string(),
            ty: HrType::Int,
            is_mutable: false,
            default_value: None,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![
            Stmt::If {
                condition: binop(ident_expr("n"), BinOp::Le, int_expr(1)),
                then_body: vec![Stmt::Return {
                    value: Some(int_expr(1)),
                    span: dummy_span(),
                }],
                else_if_clauses: vec![],
                else_body: None,
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(binop(
                    ident_expr("n"),
                    BinOp::Mul,
                    call_expr(
                        "factorial",
                        vec![binop(ident_expr("n"), BinOp::Sub, int_expr(1))],
                    ),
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

    let program = program_with_function(factorial_fn);
    assert_eq!(codegen::jit_call(&program, "factorial", &[5]).unwrap(), 120);
    assert_eq!(codegen::jit_call(&program, "factorial", &[1]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "factorial", &[0]).unwrap(), 1);
}

#[test]
pub(crate) fn test_jit_call_fibonacci_value() {
    let fib_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "fib".to_string(),
        params: vec![Param {
            name: "n".to_string(),
            ty: HrType::Int,
            is_mutable: false,
            default_value: None,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![
            Stmt::If {
                condition: binop(ident_expr("n"), BinOp::Le, int_expr(1)),
                then_body: vec![Stmt::Return {
                    value: Some(ident_expr("n")),
                    span: dummy_span(),
                }],
                else_if_clauses: vec![],
                else_body: None,
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(binop(
                    call_expr("fib", vec![binop(ident_expr("n"), BinOp::Sub, int_expr(1))]),
                    BinOp::Add,
                    call_expr("fib", vec![binop(ident_expr("n"), BinOp::Sub, int_expr(2))]),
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

    let program = program_with_function(fib_fn);
    assert_eq!(codegen::jit_call(&program, "fib", &[10]).unwrap(), 55);
    assert_eq!(codegen::jit_call(&program, "fib", &[0]).unwrap(), 0);
    assert_eq!(codegen::jit_call(&program, "fib", &[1]).unwrap(), 1);
}

// ── While Loop Value Tests ──────────────────────────────────────

#[test]
pub(crate) fn test_jit_call_while_loop_accumulates() {
    // sum(n) { var acc = 0; while (i < n) { acc += i; i++ } return acc }
    let f = make_fn(
        "sum_to",
        vec!["n"],
        vec![
            Stmt::VarDecl {
                name: "acc".to_string(),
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
                condition: binop(ident_expr("i"), BinOp::Lt, ident_expr("n")),
                body: vec![
                    Stmt::Assignment {
                        target: Box::new(ident_expr("acc")),
                        value: binop(ident_expr("acc"), BinOp::Add, ident_expr("i")),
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
                value: Some(ident_expr("acc")),
                span: dummy_span(),
            },
        ],
    );

    let program = program_with_function(f);
    // 0+1+2+3+4 = 10
    assert_eq!(codegen::jit_call(&program, "sum_to", &[5]).unwrap(), 10);
    // 0+1+...+9 = 45
    assert_eq!(codegen::jit_call(&program, "sum_to", &[10]).unwrap(), 45);
}

// ── Loop + Break Tests ──────────────────────────────────────────

#[path = "submodules/codegen_tests_p2.rs"]
mod codegen_tests_p2;
#[path = "submodules/codegen_tests_p3.rs"]
mod codegen_tests_p3;
#[path = "submodules/codegen_tests_p4.rs"]
mod codegen_tests_p4;
#[path = "submodules/codegen_tests_p5.rs"]
mod codegen_tests_p5;
pub(crate) use codegen_tests_p5::*;
#[path = "submodules/codegen_tests_p6.rs"]
mod codegen_tests_p6;
pub(crate) use codegen_tests_p6::*;
#[path = "submodules/codegen_tests_p7.rs"]
mod codegen_tests_p7;
