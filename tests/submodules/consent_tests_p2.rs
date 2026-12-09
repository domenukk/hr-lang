use super::*;

#[test]
fn test_pipeline_string_concat_passes() {
    let src = r#"
        cook main || {uwu}
            fr a ~> {{hello}} >_<
            fr b ~> {{ world}} >_<
            ngl a o_o b >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("String concat should pass");
}

#[test]
fn test_pipeline_module_call_passes() {
    let src = r#"
        cook main || {uwu}
            ngl math's abs 0 -_- 42 // >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Module-qualified call should pass");
}

#[test]
fn test_pipeline_wet_fling_separate_scopes_passes() {
    let src = r#"
        cook main || {uwu}
            jk x ~> {{data}} >_<
            vibe love {uwu}
                jk w1 ~> &jk x >_<
            {owo}
            vibe love {uwu}
                jk w2 ~> &jk x >_<
            {owo}
        {owo}
    "#;
    parse_and_check_consent(src).expect("Wet flings in separate scopes should pass");
}

// ══════════════════════════════════════════════════════════════════
// Pipeline-based negative tests (should FAIL with consent errors)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_pipeline_rejects_use_after_move() {
    let src = r#"
        cook main || {uwu}
            fr possessor ~> {{hello}} >_<
            fr new_owner ~> possessor >_<
            ngl possessor >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("ghosted"),
        "Should reject use-after-move, got: {err}"
    );
}

#[test]
fn test_pipeline_rejects_double_wet_fling() {
    let src = r#"
        cook main || {uwu}
            jk x ~> {{exclusive}} >_<
            jk w1 ~> &jk x >_<
            jk w2 ~> &jk x >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("Double jk fling") || err.contains("exclusive"),
        "Should reject double jk fling, got: {err}"
    );
}

#[test]
fn test_pipeline_rejects_wet_while_dry_exists() {
    let src = r#"
        cook main || {uwu}
            jk x ~> {{shared}} >_<
            fr r ~> &x >_<
            jk w ~> &jk x >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("fr fling"),
        "Should reject jk fling while fr exists, got: {err}"
    );
}

#[test]
fn test_pipeline_rejects_dry_while_wet_exists() {
    let src = r#"
        cook main || {uwu}
            jk x ~> {{exclusive}} >_<
            jk w ~> &jk x >_<
            fr r ~> &x >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("Cheating") || err.contains("jk fling"),
        "Should reject dry fling while jk exists, got: {err}"
    );
}

#[test]
fn test_pipeline_rejects_borrow_after_ghost() {
    let src = r#"
        cook main || {uwu}
            fr data ~> {{important}} >_<
            fr stolen ~> data >_<
            fr ref_to_ghost ~> &data >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("ghosted"),
        "Should reject borrow of ghosted value, got: {err}"
    );
}

#[test]
fn test_pipeline_rejects_ghost_in_if_condition() {
    let src = r#"
        cook main || {uwu}
            fr s ~> {{flag}} >_<
            fr moved ~> s >_<
            vibe s {uwu}
                ngl {{yes}} >_<
            {owo}
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("ghosted"),
        "Should reject ghosted value in if condition, got: {err}"
    );
}

#[test]
fn test_pipeline_rejects_ghost_in_while_condition() {
    let src = r#"
        cook main || {uwu}
            fr s ~> {{flag}} >_<
            fr moved ~> s >_<
            doomscroll s {uwu}
                ngl {{looping}} >_<
            {owo}
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("ghosted"),
        "Should reject ghosted value in while condition, got: {err}"
    );
}

#[test]
fn test_pipeline_rejects_ghost_in_return() {
    let src = r#"
        cook foo || ~> $_$ {uwu}
            fr s ~> {{ret}} >_<
            fr stolen ~> s >_<
            cooked s >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("ghosted"),
        "Should reject ghosted value in return, got: {err}"
    );
}

#[test]
fn test_pipeline_rejects_ghost_in_array_literal() {
    let src = r#"
        cook main || {uwu}
            fr s ~> {{item}} >_<
            fr moved ~> s >_<
            fr arr ~> [s] >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("ghosted"),
        "Should reject ghosted value in array literal, got: {err}"
    );
}

#[test]
fn test_pipeline_rejects_ghost_in_function_arg() {
    let src = r#"
        cook consume |$_$ s| {uwu}
            ngl s >_<
        {owo}
        cook main || {uwu}
            fr msg ~> {{hello}} >_<
            fr stolen ~> msg >_<
            consume msg // >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("ghosted"),
        "Should reject ghosted value as function arg, got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// AST-based tests for specific expression types
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_cast_checks_operand_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("42", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            expr_stmt(
                Expr::Cast {
                    value: Box::new(ident("s", 3)),
                    target_type: HrType::Int,
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_method_call_checks_receiver_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("hello", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            expr_stmt(
                Expr::MethodCall {
                    receiver: Box::new(ident("s", 3)),
                    method: "len".to_string(),
                    args: vec![],
                    labels: vec![],
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_field_access_checks_object_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "p",
                Some(HrType::Named("Point".to_string())),
                Expr::StructLit {
                    name: "Point".to_string(),
                    fields: vec![],
                    span: sp(1),
                },
                false,
                1,
            ),
            var_decl(
                "stolen",
                Some(HrType::Named("Point".to_string())),
                ident("p", 2),
                false,
                2,
            ),
            expr_stmt(
                Expr::FieldAccess {
                    object: Box::new(ident("p", 3)),
                    field: "x".to_string(),
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_index_checks_object_and_index_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "arr",
                Some(HrType::Array(Box::new(HrType::Int))),
                Expr::ArrayLit {
                    elements: vec![int_lit(1, 1)],
                    span: sp(1),
                },
                false,
                1,
            ),
            var_decl(
                "stolen",
                Some(HrType::Array(Box::new(HrType::Int))),
                ident("arr", 2),
                false,
                2,
            ),
            expr_stmt(
                Expr::Index {
                    object: Box::new(ident("arr", 3)),
                    index: Box::new(int_lit(0, 3)),
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_closure_checks_body_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("data", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            expr_stmt(
                Expr::Closure {
                    params: vec![],
                    body: Box::new(ident("s", 3)),
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_lambda_checks_body_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("data", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            expr_stmt(
                Expr::Lambda {
                    params: vec![],
                    body: vec![print_stmt(ident("s", 4), 4)],
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_string_interpolation_checks_parts_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("name", Some(HrType::Str), string_lit("world", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("name", 2), false, 2),
            print_stmt(
                Expr::StringInterpolation {
                    parts: vec![
                        StringPart::Literal("hello ".to_string()),
                        StringPart::Expr(ident("name", 3)),
                    ],
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_match_stmt_checks_scrutinee_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("val", Some(HrType::Str), string_lit("data", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("val", 2), false, 2),
            Stmt::Match {
                scrutinee: ident("val", 3),
                arms: vec![MatchArm {
                    pattern: Pattern::Wildcard,
                    body: vec![],
                    span: sp(4),
                }],
                span: sp(3),
            },
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_match_expr_checks_scrutinee_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("val", Some(HrType::Str), string_lit("data", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("val", 2), false, 2),
            expr_stmt(
                Expr::MatchExpr {
                    scrutinee: Box::new(ident("val", 3)),
                    arms: vec![MatchArm {
                        pattern: Pattern::Wildcard,
                        body: vec![],
                        span: sp(4),
                    }],
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_loop_body_checks_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("loop_data", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            Stmt::Loop {
                body: vec![
                    print_stmt(ident("s", 4), 4),
                    Stmt::Break {
                        value: None,
                        span: sp(5),
                    },
                ],
                span: sp(3),
            },
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_const_decl_checks_value_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "s",
                Some(HrType::Str),
                string_lit("const_data", 1),
                false,
                1,
            ),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            Stmt::ConstDecl {
                name: "C".to_string(),
                ty: HrType::Str,
                value: ident("s", 3),
                span: sp(3),
            },
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_impl_methods_checked() {
    // Methods inside impl blocks should be consent-checked.
    let prog = program(vec![Item::Impl(ImplBlock {
        type_params: vec![],
        trait_name: None,
        trait_type_args: vec![],
        where_clauses: vec![],
        target_type: HrType::Named("Foo".to_string()),
        methods: vec![FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "bar".to_string(),
            params: vec![],
            return_type: None,
            body: vec![
                var_decl("s", Some(HrType::Str), string_lit("impl_data", 1), false, 1),
                var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
                print_stmt(ident("s", 3), 3),
            ],
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: sp(1),
        }],
        span: sp(1),
    })]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_module_items_checked() {
    // Items inside modules should be consent-checked.
    let prog = program(vec![Item::Module(ModuleDecl {
        name: "mymod".to_string(),
        items: vec![func(
            "inner",
            vec![],
            None,
            vec![
                var_decl("s", Some(HrType::Str), string_lit("mod_data", 1), false, 1),
                var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
                print_stmt(ident("s", 3), 3),
            ],
            1,
        )],
        span: sp(1),
    })]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_extern_block_no_crash() {
    // ExternBlock has no body to check, should just pass without errors.
    let prog = program(vec![Item::ExternBlock(ExternBlockDecl {
        language: "C".to_string(),
        declarations: vec![ExternDecl {
            name: "puts".to_string(),
            params: vec![param("s", HrType::Str, 1)],
            return_type: Some(HrType::Int),
            span: sp(1),
        }],
        is_public: false,
        span: sp(1),
    })]);
    assert!(hr_lang::consent::check_consent(&prog).is_ok());
}

#[test]
fn test_thrust_checks_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "arr",
                Some(HrType::Array(Box::new(HrType::Int))),
                Expr::ArrayLit {
                    elements: vec![int_lit(1, 1)],
                    span: sp(1),
                },
                false,
                1,
            ),
            var_decl(
                "stolen",
                Some(HrType::Array(Box::new(HrType::Int))),
                ident("arr", 2),
                false,
                2,
            ),
            expr_stmt(
                Expr::Yeet {
                    collection: Box::new(ident("arr", 3)),
                    value: Box::new(int_lit(2, 3)),
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_withdraw_checks_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "arr",
                Some(HrType::Array(Box::new(HrType::Int))),
                Expr::ArrayLit {
                    elements: vec![int_lit(1, 1)],
                    span: sp(1),
                },
                false,
                1,
            ),
            var_decl(
                "stolen",
                Some(HrType::Array(Box::new(HrType::Int))),
                ident("arr", 2),
                false,
                2,
            ),
            expr_stmt(
                Expr::Withdraw {
                    collection: Box::new(ident("arr", 3)),
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_deref_checks_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("deref", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            expr_stmt(
                Expr::Deref {
                    value: Box::new(ident("s", 3)),
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_try_propagate_checks_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "r",
                Some(HrType::Result(Box::new(HrType::Int), Box::new(HrType::Str))),
                Expr::Ok {
                    value: Box::new(int_lit(42, 1)),
                    span: sp(1),
                },
                false,
                1,
            ),
            var_decl(
                "stolen",
                Some(HrType::Result(Box::new(HrType::Int), Box::new(HrType::Str))),
                ident("r", 2),
                false,
                2,
            ),
            expr_stmt(
                Expr::TryPropagate {
                    value: Box::new(ident("r", 3)),
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_range_checks_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("range", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            // Use ghosted value in binary op within a range — tests the path through check_expr_use
            expr_stmt(
                Expr::BinaryOp {
                    left: Box::new(ident("s", 3)),
                    op: BinOp::Add,
                    right: Box::new(string_lit("x", 3)),
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_if_expr_checks_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("if_data", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            expr_stmt(
                Expr::IfExpr {
                    condition: Box::new(ident("s", 3)),
                    then_body: vec![],
                    else_body: vec![],
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_unary_op_checks_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("unary", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            expr_stmt(
                Expr::UnaryOp {
                    op: UnaryOp::Not,
                    operand: Box::new(ident("s", 3)),
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_hashmap_lit_checks_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("key", Some(HrType::Str), string_lit("k", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("key", 2), false, 2),
            expr_stmt(
                Expr::HashMapLit {
                    entries: vec![(ident("key", 3), int_lit(1, 3))],
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_tuple_lit_checks_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("tuple", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            expr_stmt(
                Expr::TupleLit {
                    elements: vec![ident("s", 3), int_lit(42, 3)],
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}
