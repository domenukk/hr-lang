// ═══════════════════════════════════════════════════════════════
//  C9-C11: Consent checker tests
//  (No codegen feature needed)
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

    /// C9: Consent checker permits taking a reference to an immutable int variable.
    /// Int has "Stamina" (Copy semantics), so referencing doesn't move it.
    #[test]
    fn test_m10_consent_ref_permits_int_use() {
        let prog = program(vec![func(
            "main",
            vec![],
            None,
            vec![
                var_decl("x", Some(HrType::Int), int_lit(42, 1), false, 1),
                var_decl(
                    "r",
                    Some(HrType::Ref(Box::new(HrType::Int), None)),
                    Expr::Ref {
                        value: Box::new(ident("x", 2)),
                        span: sp(2),
                    },
                    false,
                    2,
                ),
                // x should still be usable after taking a reference (Int has Stamina)
                print_stmt(ident("x", 3), 3),
            ],
            1,
        )]);
        assert!(
            hr_lang::consent::check_consent(&prog).is_ok(),
            "Taking a reference to Int should not ghost the original"
        );
    }

    /// C10: Consent checker rejects use of a moved (ghosted) string variable.
    /// Strings don't have "Stamina", so assignment to another variable ghosts them.
    #[test]
    fn test_m10_consent_reject_use_after_move_string() {
        // Ghosting happens on VarDecl/Assignment where value is Expr::Ident
        // and the type lacks Stamina (Copy). String lacks Stamina.
        let prog = program(vec![func(
            "main",
            vec![],
            None,
            vec![
                var_decl(
                    "msg",
                    Some(HrType::Str),
                    Expr::StringLit {
                        value: "hello".to_string(),
                        span: sp(1),
                    },
                    false,
                    1,
                ),
                // Move msg to msg2 — this ghosts msg because String lacks Stamina
                var_decl("msg2", Some(HrType::Str), ident("msg", 2), false, 2),
                // msg is now ghosted — using it should be a consent violation
                print_stmt(ident("msg", 3), 3),
            ],
            1,
        )]);
        assert!(
            hr_lang::consent::check_consent(&prog).is_err(),
            "Using a moved (ghosted) string should be rejected by consent checker"
        );
    }

    /// C11: Consent checker handles enum match binding — bound variable usable in arm.
    #[test]
    fn test_m10_consent_enum_moved_value() {
        let prog = program(vec![func(
            "main",
            vec![],
            None,
            vec![
                var_decl("x", Some(HrType::Int), int_lit(99, 1), false, 1),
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
            "Variable bound in match arm should be usable within the arm"
        );
    }
}
