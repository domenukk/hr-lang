// ═══════════════════════════════════════════════════════════════
//  Category D: Consent Checker Edge Cases (3 tests)
//  These use the consent checker directly (no codegen feature needed).
// ═══════════════════════════════════════════════════════════════

mod consent {
    use hr_lang::{
        ast::{types::HrType, *},
        span::Span,
    };

    fn sp(line: usize) -> Span {
        Span::new(line, 1, 0, 1)
    }

    fn int_lit(val: i64, line: usize) -> Expr {
        Expr::IntLit {
            value: val,
            span: sp(line),
        }
    }

    fn ident(name: &str, line: usize) -> Expr {
        Expr::Ident {
            name: name.to_string(),
            span: sp(line),
        }
    }

    fn var_decl(name: &str, ty: Option<HrType>, value: Expr, mutable: bool, line: usize) -> Stmt {
        Stmt::VarDecl {
            name: name.to_string(),
            ty,
            value,
            is_mutable: mutable,
            span: sp(line),
        }
    }

    fn func(
        name: &str,
        params: Vec<Param>,
        ret: Option<HrType>,
        body: Vec<Stmt>,
        line: usize,
    ) -> Item {
        Item::Function(FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: name.to_string(),
            params,
            return_type: ret,
            body,
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: sp(line),
        })
    }

    fn program(items: Vec<Item>) -> Program {
        Program { items }
    }

    fn print_stmt(expr: Expr, line: usize) -> Stmt {
        Stmt::Print {
            expr,
            span: sp(line),
        }
    }

    fn expr_stmt(expr: Expr, line: usize) -> Stmt {
        Stmt::ExprStmt {
            expr,
            span: sp(line),
        }
    }

    #[test]
    fn test_m9_consent_ffi_no_ghosting() {
        // i64 passed to function call is NOT ghosted (has Stamina/Copy).
        let prog = program(vec![
            func(
                "consume",
                vec![Param {
                    default_value: None,
                    name: "n".to_string(),
                    ty: HrType::Int,
                    is_mutable: false,
                    span: sp(1),
                }],
                None,
                vec![print_stmt(ident("n", 2), 2)],
                1,
            ),
            func(
                "main",
                vec![],
                None,
                vec![
                    var_decl("addr", Some(HrType::Int), int_lit(0xB8000, 1), false, 1),
                    // Pass addr to a function — should NOT ghost it (Int has Stamina)
                    expr_stmt(
                        Expr::Call {
                            callee: Box::new(ident("consume", 2)),
                            args: vec![ident("addr", 2)],
                            labels: vec![],
                            span: sp(2),
                        },
                        2,
                    ),
                    // addr should still be usable
                    print_stmt(ident("addr", 3), 3),
                ],
                1,
            ),
        ]);
        assert!(
            hr_lang::consent::check_consent(&prog).is_ok(),
            "i64 address passed to function should not be ghosted"
        );
    }

    #[test]
    fn test_m9_consent_enum_match_binding() {
        // Variable bound in match arm is usable within that arm.
        let prog = program(vec![func(
            "main",
            vec![],
            None,
            vec![
                var_decl("x", Some(HrType::Int), int_lit(42, 1), false, 1),
                Stmt::Match {
                    scrutinee: ident("x", 2),
                    arms: vec![MatchArm {
                        pattern: Pattern::Ident("bound".to_string()),
                        body: vec![print_stmt(ident("bound", 3), 3)],
                        span: sp(2),
                    }],
                    span: sp(2),
                },
            ],
            1,
        )]);
        assert!(
            hr_lang::consent::check_consent(&prog).is_ok(),
            "Variable bound in match arm should be usable"
        );
    }

    #[test]
    fn test_m9_consent_cast_preserves_ownership() {
        // Casting a variable doesn't change its ownership state.
        let prog = program(vec![func(
            "main",
            vec![],
            None,
            vec![
                var_decl("x", Some(HrType::Int), int_lit(42, 1), false, 1),
                // Cast x to float — should not affect ownership
                var_decl(
                    "y",
                    Some(HrType::Float),
                    Expr::Cast {
                        value: Box::new(ident("x", 2)),
                        target_type: HrType::Float,
                        span: sp(2),
                    },
                    false,
                    2,
                ),
                // x should still be usable after cast
                print_stmt(ident("x", 3), 3),
            ],
            1,
        )]);
        assert!(
            hr_lang::consent::check_consent(&prog).is_ok(),
            "Casting should not change ownership of source variable"
        );
    }
}
