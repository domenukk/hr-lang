use super::*;

#[test]
fn test_adv_param_by_value_move_rejected_on_subsequent_use() {
    let func = build_fn(
        "adv_param_move",
        vec![make_param(
            "arr",
            HrType::Array(Box::new(HrType::Int)),
            false,
        )],
        vec![
            Stmt::VarDecl {
                name: "sink".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "arr".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "arr".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "By-value parameter moved must reject subsequent use"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
fn test_adv_program_level_verification() {
    let f1 = build_fn(
        "f_ok",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 10,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "x".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );
    let f2 = build_fn(
        "f_move_err",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "arr".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "sink".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "arr".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "arr".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let prog_ok = Program {
        items: vec![Item::Function(f1)],
    };
    assert!(check_program(&prog_ok).is_ok());

    let prog_err = Program {
        items: vec![Item::Function(f2)],
    };
    assert!(check_program(&prog_err).is_err());
}
