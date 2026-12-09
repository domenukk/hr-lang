use super::*;

/// Test: string .to_lower() converts to lowercase.
#[test]
fn test_codegen_string_to_lower_method() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: str_expr("HELLO"),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::ExprStmt {
            expr: method_call_expr(ident_expr("s"), "to_lower", vec![]),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "String .to_lower() JIT failed: {:?}",
        result.err()
    );
}

/// Test: string .contains() returns true for matching substring.
#[test]
fn test_codegen_string_contains_method_true() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: str_expr("hello world"),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::ExprStmt {
            expr: method_call_expr(ident_expr("s"), "contains", vec![str_expr("world")]),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "String .contains() JIT failed: {:?}",
        result.err()
    );
}

/// Test: string .contains() returns false for non-matching substring.
#[test]
fn test_codegen_string_contains_method_false() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: str_expr("hello world"),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::ExprStmt {
            expr: method_call_expr(ident_expr("s"), "contains", vec![str_expr("xyz")]),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "String .contains(false) JIT failed: {:?}",
        result.err()
    );
}

/// Test: string .split() splits a string and returns an array handle.
#[test]
fn test_codegen_string_split_method() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: str_expr("a,b,c"),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::ExprStmt {
            expr: method_call_expr(ident_expr("s"), "split", vec![str_expr(",")]),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "String .split() JIT failed: {:?}",
        result.err()
    );
}

/// Test: string .replace() replaces substrings.
#[test]
fn test_codegen_string_replace_method() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: str_expr("hello world"),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::ExprStmt {
            expr: method_call_expr(
                ident_expr("s"),
                "replace",
                vec![str_expr("world"), str_expr("HR")],
            ),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "String .replace() JIT failed: {:?}",
        result.err()
    );
}

/// Test: string .len() on empty string returns 0.
#[test]
fn test_codegen_string_len_empty() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: str_expr(""),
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
        "String .len() on empty JIT failed: {:?}",
        result.err()
    );
}

/// Test: string .trim() on already-trimmed string (no-op).
#[test]
fn test_codegen_string_trim_already_trimmed() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: str_expr("clean"),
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
        "String .trim() on trimmed JIT failed: {:?}",
        result.err()
    );
}

/// Test: string .to_uppercase() alias also works.
/// Test: string .to_lowercase() alias also works.
/// Test LANG-01: Monomorphization Engine Specialization for generic functions
#[test]
fn test_monomorphization_engine_specialization() {
    let generic_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "identity".to_string(),
        params: vec![Param {
            name: "val".to_string(),
            ty: HrType::Named("T".to_string()),
            is_mutable: false,
            default_value: None,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Named("T".to_string())),
        body: vec![Stmt::Return {
            value: Some(ident_expr("val")),
            span: dummy_span(),
        }],
        is_public: true,
        where_clauses: vec![],
        type_params: vec!["T".to_string()],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let main_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "main".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(call_expr("identity", vec![int_expr(42)])),
            span: dummy_span(),
        }],
        is_public: true,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = Program {
        items: vec![Item::Function(generic_fn), Item::Function(main_fn)],
    };

    let context = inkwell::context::Context::create();
    let mut cg = codegen::Codegen::new(&context, "test_mono", false);
    let res = cg.compile_program(&program);
    assert!(
        res.is_ok(),
        "Monomorphization codegen failed: {:?}",
        res.err()
    );
}

/// Test LANG-03: Short-Circuit Operator ? with Early Return and Scope Destructor Unwinding
#[test]
fn test_try_propagate_question_mark_with_cleanups() {
    let fn_decl = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "test_try".to_string(),
        params: vec![],
        return_type: Some(HrType::Result(Box::new(HrType::Int), Box::new(HrType::Int))),
        body: vec![
            Stmt::VarDecl {
                name: "temp".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(100),
                is_mutable: false,
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ok {
                    value: Box::new(Expr::TryPropagate {
                        value: Box::new(Expr::Ok {
                            value: Box::new(int_expr(42)),
                            span: dummy_span(),
                        }),
                        span: dummy_span(),
                    }),
                    span: dummy_span(),
                }),
                span: dummy_span(),
            },
        ],
        is_public: true,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = Program {
        items: vec![Item::Function(fn_decl)],
    };

    let context = inkwell::context::Context::create();
    let mut cg = codegen::Codegen::new(&context, "test_try_propagate", false);
    let res = cg.compile_program(&program);
    assert!(res.is_ok(), "Try propagate codegen failed: {:?}", res.err());
}
