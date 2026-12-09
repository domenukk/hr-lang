//! In-depth test suite for HR-Lang Borrow Checker CFG, path projection aliasing,
//! tuple element projections, dereferenced reborrow suspension, and `fr` mutability guards.

use hr_lang::{
    ast::{types::HrType, Expr, FieldDecl, FunctionDecl, Item, Param, Program, Stmt, StructDecl},
    borrow_checker::{
        self,
        place::{Place, Projection},
    },
    lexer, parser,
    span::Span,
};

fn parse_code(code: &str) -> Program {
    let tokens = lexer::tokenize(code).expect("Lexing failed");
    parser::parse(tokens).expect("Parsing failed")
}

fn sp(line: usize) -> Span {
    Span::new(line, 1, 0, 1)
}

#[test]
fn test_cfg_method_call_does_not_move_receiver() {
    let code = r#"
        drip Employee {uwu}
            $_$ name,
            d-_-b level
        {owo}

        lock_in Employee {uwu}
            cook get_name |&jk me| ~> $_$ {uwu}
                cooked my name >_<
            {owo}
        {owo}

        cook main | | {uwu}
            jk emp ~> Employee {| name: {{Alice}}, level: 5 |} >_<
            jk n1 ~> emp's get_name // >_<
            jk n2 ~> emp's get_name // >_<
            ngl n1 >_<
            ngl n2 >_<
        {owo}
    "#;

    let program = parse_code(code);
    let result = borrow_checker::check_program(&program);
    assert!(
        result.is_ok(),
        "Method calls on receiver should borrow, not move: {:?}",
        result.err()
    );
}

#[test]
fn test_cfg_closure_parameter_scoping() {
    let code = r#"
        cook main | | {uwu}
            jk nums ~> [1, 2, 3] >_<
            jk doubled ~> nums' map \~/ |d-_-b n| => n *_* 2 /~\ // >_<
            jk squared ~> nums' map \~/ |d-_-b n| => n *_* n /~\ // >_<
            ngl doubled@0 >_<
            ngl squared@0 >_<
        {owo}
    "#;

    let program = parse_code(code);
    let result = borrow_checker::check_program(&program);
    assert!(
        result.is_ok(),
        "Closure parameters should be isolated and copyable: {:?}",
        result.err()
    );
}

#[test]
fn test_cfg_array_push_and_pop_in_place() {
    let code = r#"
        cook main | | {uwu}
            jk d-_-b stack ~> [10, 20] >_<
            yeet stack / 30 // >_<
            jk popped ~> withdraw stack // >_<
            ngl #stack >_<
            ngl popped >_<
        {owo}
    "#;

    let program = parse_code(code);
    let result = borrow_checker::check_program(&program);
    assert!(
        result.is_ok(),
        "yeet and withdraw should mutate collections in place without moving: {:?}",
        result.err()
    );
}

#[test]
fn test_cfg_field_and_index_access_borrow() {
    let code = r#"
        drip Point {uwu}
            d-_-b x,
            d-_-b y
        {owo}

        cook main | | {uwu}
            jk p ~> Point {| x: 10, y: 20 |} >_<
            jk a ~> p's x >_<
            jk b ~> p's y >_<
            ngl a +_+ b >_<

            jk arr ~> [100, 200] >_<
            jk v1 ~> arr@0 >_<
            jk v2 ~> arr@1 >_<
            ngl v1 +_+ v2 >_<
        {owo}
    "#;

    let program = parse_code(code);
    let result = borrow_checker::check_program(&program);
    assert!(
        result.is_ok(),
        "Field access and index access should not move owner: {:?}",
        result.err()
    );
}

#[test]
fn test_cfg_immutable_ref_plot_armor() {
    let code = r#"
        cook main | | {uwu}
            jk d-_-b secret ~> 42 >_<
            jk dry_ref ~> &secret >_<
            ngl *dry_ref >_<
            ngl *dry_ref >_<
        {owo}
    "#;

    let program = parse_code(code);
    let result = borrow_checker::check_program(&program);
    assert!(
        result.is_ok(),
        "Immutable references should have Copy/Stamina semantics: {:?}",
        result.err()
    );
}

#[test]
fn test_cfg_rebound_cloning() {
    let code = r#"
        drip Department {uwu}
            $_$ title
        {owo}

        cook main | | {uwu}
            jk dept ~> Department {| title: {{Engineering}} |} >_<
            jk dept_clone ~> rebound dept >_<
            ngl dept's title >_<
            ngl dept_clone's title >_<
        {owo}
    "#;

    let program = parse_code(code);
    let result = borrow_checker::check_program(&program);
    assert!(
        result.is_ok(),
        "rebound should clone value without moving original: {:?}",
        result.err()
    );
}

#[test]
fn test_cfg_temporary_borrow_not_attributed_to_subsequent_var() {
    let code = r#"
        cook print_num |&d-_-b n| {uwu}
            ngl *n >_<
        {owo}

        cook main | | {uwu}
            jk d-_-b x ~> 42 >_<
            vibe love {uwu}
                print_num &x // >_<
            {owo}
            jk z ~> 100 >_<
            x ~> 43 >_<
            ngl x >_<
            ngl z >_<
        {owo}
    "#;

    let program = parse_code(code);
    let result = borrow_checker::check_program(&program);
    assert!(
        result.is_ok(),
        "Temporary borrow in scoped block should release borrow on exit: {:?}",
        result.err()
    );
}

#[test]
fn test_cfg_untracked_type_moves_by_default() {
    let code = r#"
        drip CustomType {uwu}
            $_$ val
        {owo}

        cook main | | {uwu}
            jk item ~> CustomType {| val: {{hello}} |} >_<
            jk item2 ~> item >_<
            ngl item's val >_<
        {owo}
    "#;

    let program = parse_code(code);
    let result = borrow_checker::check_program(&program);
    assert!(
        result.is_err(),
        "Untracked custom type should move by default and fail use-after-move"
    );
}

#[test]
fn test_lexer_and_jk_token() {
    let tokens = hr_lang::lexer::tokenize("&jk x").expect("tokenization failed");
    assert_eq!(tokens[0].kind, hr_lang::lexer::token::TokenKind::RefMut);
    assert_eq!(
        tokens[1].kind,
        hr_lang::lexer::token::TokenKind::Ident("x".into())
    );

    let not_greedy = hr_lang::lexer::tokenize("&wetness").expect("tokenization failed");
    assert_eq!(not_greedy[0].kind, hr_lang::lexer::token::TokenKind::Ref);
    assert_eq!(
        not_greedy[1].kind,
        hr_lang::lexer::token::TokenKind::Ident("wetness".into())
    );

    let deref_wet = hr_lang::lexer::tokenize("&jk*r").expect("tokenization failed");
    assert_eq!(deref_wet[0].kind, hr_lang::lexer::token::TokenKind::RefMut);
    assert_eq!(deref_wet[1].kind, hr_lang::lexer::token::TokenKind::Deref);
    assert_eq!(
        deref_wet[2].kind,
        hr_lang::lexer::token::TokenKind::Ident("r".into())
    );
}

#[test]
fn test_plot_armor_ref_vs_refmut() {
    use hr_lang::types::has_plot_armor;

    assert!(has_plot_armor(&HrType::Int));
    assert!(has_plot_armor(&HrType::Ref(Box::new(HrType::Int), None)));
    assert!(!has_plot_armor(&HrType::RefMut(
        Box::new(HrType::Int),
        None
    )));
    assert!(has_plot_armor(&HrType::Tuple(vec![
        HrType::Int,
        HrType::Bool
    ])));
    assert!(!has_plot_armor(&HrType::Tuple(vec![
        HrType::Int,
        HrType::Str
    ])));
}

#[test]
fn test_disjoint_field_borrows_accepted() {
    let code = r#"
        drip Point {uwu}
            d-_-b x,
            d-_-b y
        {owo}

        cook main | | {uwu}
            jk pt ~> Point {| x: 1, y: 2 |} >_<
            jk rx ~> &jk pt's x >_<
            jk ry ~> &jk pt's y >_<
            ngl *rx >_<
            ngl *ry >_<
        {owo}
    "#;
    let program = parse_code(code);
    assert!(borrow_checker::check_program(&program).is_ok());
}

#[test]
fn test_overlapping_whole_and_field_borrow_rejected() {
    let code = r#"
        drip Point {uwu}
            d-_-b x,
            d-_-b y
        {owo}

        cook main | | {uwu}
            jk pt ~> Point {| x: 1, y: 2 |} >_<
            jk r_whole ~> &jk pt >_<
            jk rx ~> &jk pt's x >_<
            ngl *r_whole's y >_<
            ngl *rx >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Aliasing Violation")));
}

#[test]
fn test_use_during_active_mutable_borrow_rejected() {
    let code = r#"
        cook main | | {uwu}
            fr d-_-b x ~> 42 >_<
            jk r ~> &jk x >_<
            ngl x >_<
            *r ~> 100 >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Aliasing Violation") && e.message.contains("Cannot use")));
}

#[test]
fn test_return_local_stack_reference_rejected() {
    let code = r#"
        cook escape | | ~> &d-_-b {uwu}
            fr d-_-b local ~> 42 >_<
            cooked &local >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Dangling Reference")));
}

#[test]
fn test_return_by_value_param_ref_rejected() {
    let code = r#"
        drip Point {uwu}
            d-_-b x
        {owo}

        cook escape |Point p| ~> &d-_-b {uwu}
            cooked &p's x >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Dangling Reference")));
}

#[test]
fn test_return_ref_param_field_accepted() {
    let code = r#"
        drip Point {uwu}
            d-_-b x
        {owo}

        cook extract_x |&Point p| ~> &d-_-b {uwu}
            cooked &p's x >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(
        res.is_ok(),
        "Borrowing field of reference parameter is safe: {:?}",
        res.err()
    );
}

#[test]
fn test_return_address_of_ref_param_rejected() {
    let code = r#"
        drip Point {uwu}
            d-_-b x
        {owo}

        cook escape_slot |&Point p| ~> &&Point {uwu}
            cooked &p >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Dangling Reference")));
}

#[test]
fn test_reborrow_parent_suspended_during_child_loan() {
    let code = r#"
        drip Point {uwu}
            d-_-b x
        {owo}

        cook main | | {uwu}
            jk pt ~> Point {| x: 10 |} >_<
            jk r1 ~> &jk pt >_<
            jk r2 ~> &jk *r1 >_<
            ngl r1's x >_<
            r2's x ~> 20 >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Aliasing Violation")));
}

// ═════════════════════════════════════════════════════════════════════════════
// IDEAL UPGRADE TESTS: Deep Nested Paths, Tuples, Reborrow Suspension, & Guards
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_place_projection_algebra_unit() {
    let city = Place::from_var("user")
        .project_field("profile")
        .project_field("address")
        .project_field("city");
    let zip = Place::from_var("user")
        .project_field("profile")
        .project_field("address")
        .project_field("zip");
    let profile = Place::from_var("user").project_field("profile");

    assert!(!city.conflicts_with(&zip));
    assert!(city.conflicts_with(&profile));
    assert!(profile.conflicts_with(&city));

    let tup_idx = Place::from_var("t").project_index(0);
    let tup_field = Place::from_var("t").project_field("0");
    let tup_other = Place::from_var("t").project_index(1);
    assert!(Projection::Index(0).same_step(&Projection::Field("0".to_string())));
    assert!(tup_idx.conflicts_with(&tup_field));
    assert!(!tup_idx.conflicts_with(&tup_other));
}

#[test]
fn test_deep_nested_struct_disjoint_mutable_borrows_and_mutations_accepted() {
    let code = r#"
        drip Address {uwu}
            $_$ city,
            d-_-b zip
        {owo}

        drip Profile {uwu}
            Address address,
            $_$ bio
        {owo}

        drip User {uwu}
            Profile profile,
            d-_-b id
        {owo}

        cook main | | {uwu}
            jk user ~> User {|
                profile: Profile {|
                    address: Address {| city: {{Zurich}}, zip: 8000 |},
                    bio: {{engineer}}
                |},
                id: 7
            |} >_<
            jk r_city ~> &jk user's profile's address' city >_<
            jk r_zip ~> &jk user's profile's address' zip >_<
            user's profile's bio ~> {{staff engineer}} >_<
            user's id ~> 8 >_<
            *r_city ~> {{Geneva}} >_<
            *r_zip ~> 1200 >_<
            ngl user's profile's address' city >_<
            ngl user's profile's address' zip >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(
        res.is_ok(),
        "Disjoint 4-level nested struct borrows and sibling mutations must succeed: {:?}",
        res.err()
    );
}

#[test]
fn test_deep_nested_struct_prefix_conflict_rejected() {
    let code = r#"
        drip Address {uwu}
            $_$ city,
            d-_-b zip
        {owo}

        drip Profile {uwu}
            Address address
        {owo}

        drip User {uwu}
            Profile profile
        {owo}

        cook main | | {uwu}
            jk user ~> User {|
                profile: Profile {|
                    address: Address {| city: {{Zurich}}, zip: 8000 |}
                |}
            |} >_<
            jk r_city ~> &jk user's profile's address' city >_<
            jk r_profile ~> &jk user's profile >_<
            ngl *r_city >_<
            r_profile's address' zip ~> 8001 >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Aliasing Violation")));
}

#[test]
fn test_tuple_element_disjoint_borrows_and_mutations_accepted() {
    let code = r#"
        cook main | | {uwu}
            jk t ~> (10, 20, {{tag}}) >_<
            jk r0 ~> &jk t@0 >_<
            jk r1 ~> &jk t@1 >_<
            t@2 ~> {{updated}} >_<
            *r0 ~> 100 >_<
            *r1 ~> 200 >_<
            ngl t@0 +_+ t@1 >_<
            ngl t@2 >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(
        res.is_ok(),
        "Disjoint tuple element borrows t@0, t@1 and mutation t@2 must succeed: {:?}",
        res.err()
    );
}

#[test]
fn test_tuple_element_overlapping_borrow_rejected() {
    let code = r#"
        cook main | | {uwu}
            jk t ~> (10, 20) >_<
            jk r0 ~> &jk t@0 >_<
            jk r0_dup ~> &jk t@0 >_<
            *r0 ~> 11 >_<
            *r0_dup ~> 12 >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Aliasing Violation")));
}

#[test]
fn test_tuple_index_and_numeric_field_projection_canonical_conflict() {
    let prog = Program {
        items: vec![Item::Function(FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "main".into(),
            params: vec![],
            return_type: None,
            body: vec![
                Stmt::VarDecl {
                    name: "t".into(),
                    ty: Some(HrType::Tuple(vec![HrType::Int, HrType::Int])),
                    value: Expr::TupleLit {
                        elements: vec![
                            Expr::IntLit {
                                value: 1,
                                span: sp(1),
                            },
                            Expr::IntLit {
                                value: 2,
                                span: sp(1),
                            },
                        ],
                        span: sp(1),
                    },
                    is_mutable: true,
                    span: sp(1),
                },
                Stmt::VarDecl {
                    name: "r_idx".into(),
                    ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                    value: Expr::RefMut {
                        value: Box::new(Expr::Index {
                            object: Box::new(Expr::Ident {
                                name: "t".into(),
                                span: sp(2),
                            }),
                            index: Box::new(Expr::IntLit {
                                value: 0,
                                span: sp(2),
                            }),
                            span: sp(2),
                        }),
                        span: sp(2),
                    },
                    is_mutable: false,
                    span: sp(2),
                },
                Stmt::VarDecl {
                    name: "r_field".into(),
                    ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                    value: Expr::RefMut {
                        value: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "t".into(),
                                span: sp(3),
                            }),
                            field: "0".into(),
                            span: sp(3),
                        }),
                        span: sp(3),
                    },
                    is_mutable: false,
                    span: sp(3),
                },
                Stmt::Print {
                    expr: Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r_idx".into(),
                            span: sp(4),
                        }),
                        span: sp(4),
                    },
                    span: sp(4),
                },
                Stmt::Print {
                    expr: Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r_field".into(),
                            span: sp(5),
                        }),
                        span: sp(5),
                    },
                    span: sp(5),
                },
            ],
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: sp(1),
        })],
    };

    let res = borrow_checker::check_program(&prog);
    assert!(
        res.is_err(),
        "t@0 and t.0 refer to the same tuple element and must conflict"
    );
}

#[test]
fn test_dynamic_index_fallback_conflicts_with_constant_index() {
    let code = r#"
        cook main | | {uwu}
            jk arr ~> [10, 20, 30] >_<
            fr d-_-b idx ~> 1 >_<
            jk r0 ~> &jk arr@0 >_<
            jk r_dyn ~> &jk arr@idx >_<
            *r0 ~> 99 >_<
            *r_dyn ~> 88 >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(
        res.is_err(),
        "Dynamic index arr@idx may alias arr@0 at runtime and must conservatively conflict"
    );
}

#[test]
fn test_reborrow_mutable_ref_suspends_parent_without_false_positive_and_resumes_after_expiry() {
    let code = r#"
        cook main | | {uwu}
            jk d-_-b x ~> 10 >_<
            jk r1 ~> &jk x >_<
            jk r2 ~> &jk *r1 >_<
            *r2 ~> 20 >_<
            ngl *r2 >_<
            *r1 ~> 30 >_<
            ngl *r1 >_<
            x ~> 40 >_<
            ngl x >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(
        res.is_ok(),
        "Mutable reborrow jk r2 ~> &jk *r1 should suspend r1 without false positives and resume r1 after r2 expires: {:?}",
        res.err()
    );
}

#[test]
fn test_reborrow_three_level_chain_sequential_expiry_accepted() {
    let code = r#"
        cook main | | {uwu}
            jk d-_-b x ~> 1 >_<
            jk r1 ~> &jk x >_<
            jk r2 ~> &jk *r1 >_<
            jk r3 ~> &jk *r2 >_<
            *r3 ~> 2 >_<
            *r2 ~> 3 >_<
            *r1 ~> 4 >_<
            x ~> 5 >_<
            ngl x >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(
        res.is_ok(),
        "3-level mutable reborrow chain should unsuspend sequentially: {:?}",
        res.err()
    );
}

#[test]
fn test_reborrow_extends_root_loan_when_parent_unused_after_child() {
    let code = r#"
        cook main | | {uwu}
            jk d-_-b x ~> 10 >_<
            jk r1 ~> &jk x >_<
            jk r2 ~> &jk *r1 >_<
            x ~> 99 >_<
            ngl *r2 >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(
        res.is_err(),
        "Root x must remain borrowed by r1 while child reborrow r2 is still live"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Mutation Error")
                && e.message.contains("while 'x' is borrowed")),
        "Expected Mutation Error while 'x' is borrowed, got: {errs:?}"
    );
}

#[test]
fn test_reborrow_disjoint_fields_through_mutable_ref_accepted_and_same_field_rejected() {
    let ok_code = r#"
        drip Pair {uwu}
            d-_-b x,
            d-_-b y
        {owo}

        cook main | | {uwu}
            jk pair ~> Pair {| x: 1, y: 2 |} >_<
            jk r1 ~> &jk pair >_<
            jk rx ~> &jk (*r1)'s x >_<
            (*r1)'s y ~> 20 >_<
            *rx ~> 10 >_<
            ngl (*r1)'s x +_+ (*r1)'s y >_<
        {owo}
    "#;
    let ok_prog = parse_code(ok_code);
    let ok_res = borrow_checker::check_program(&ok_prog);
    assert!(
        ok_res.is_ok(),
        "Mutating sibling field (*r1)'s y while (*r1)'s x is reborrowed must succeed: {:?}",
        ok_res.err()
    );

    let bad_code = r#"
        drip Pair {uwu}
            d-_-b x,
            d-_-b y
        {owo}

        cook main | | {uwu}
            jk pair ~> Pair {| x: 1, y: 2 |} >_<
            jk r1 ~> &jk pair >_<
            jk rx ~> &jk (*r1)'s x >_<
            (*r1)'s x ~> 99 >_<
            ngl *rx >_<
        {owo}
    "#;
    let bad_prog = parse_code(bad_code);
    assert!(
        borrow_checker::check_program(&bad_prog).is_err(),
        "Mutating (*r1)'s x while rx reborrows (*r1)'s x must fail"
    );
}

#[test]
fn test_reborrow_mutable_inside_loop_expires_per_iteration() {
    let code = r#"
        cook main | | {uwu}
            jk d-_-b count ~> 0 >_<
            jk r1 ~> &jk count >_<
            doomscroll *r1 <3 3 {uwu}
                jk r2 ~> &jk *r1 >_<
                *r2 ~> *r2 +_+ 1 >_<
            {owo}
            *r1 ~> *r1 +_+ 10 >_<
            ngl count >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(
        res.is_ok(),
        "Loop-local mutable reborrow r2 should expire at end of each iteration so loop condition and post-loop *r1 succeed: {:?}",
        res.err()
    );
}

#[test]
fn test_immutable_ref_reborrow_to_mutable_and_deref_mutation_rejected() {
    let upgrade_code = r#"
        cook main | | {uwu}
            jk d-_-b x ~> 42 >_<
            jk r_fr ~> &x >_<
            jk r_jk ~> &jk *r_fr >_<
            *r_jk ~> 99 >_<
        {owo}
    "#;
    let upgrade_res = borrow_checker::check_program(&parse_code(upgrade_code));
    assert!(
        upgrade_res.is_err(),
        "Upgrading &T to &jk T via &jk *r_fr must be rejected"
    );
    assert!(upgrade_res
        .unwrap_err()
        .iter()
        .any(|e| e.message.contains("immutable")));

    let mutate_code = r#"
        cook main | | {uwu}
            jk d-_-b x ~> 42 >_<
            jk r_fr ~> &x >_<
            *r_fr ~> 99 >_<
        {owo}
    "#;
    let mutate_res = borrow_checker::check_program(&parse_code(mutate_code));
    assert!(
        mutate_res.is_err(),
        "Mutating through immutable reference *r_fr ~> 99 must be rejected"
    );
    assert!(mutate_res
        .unwrap_err()
        .iter()
        .any(|e| e.message.contains("immutable")));
}

#[test]
fn test_struct_holding_fr_ref_blocks_deref_mutation_but_allows_field_rebinding() {
    let deref_mut_prog = Program {
        items: vec![
            Item::Struct(StructDecl {
                name: "Holder".into(),
                type_params: vec![],
                fields: vec![FieldDecl {
                    name: "shared".into(),
                    ty: HrType::Ref(Box::new(HrType::Int), None),
                    is_public: true,
                    span: sp(1),
                }],
                is_public: false,
                span: sp(1),
            }),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "bad_mutate".into(),
                params: vec![Param {
                    default_value: None,
                    name: "h".into(),
                    ty: HrType::Named("Holder".into()),
                    is_mutable: true,
                    span: sp(2),
                }],
                return_type: None,
                body: vec![Stmt::Assignment {
                    target: Box::new(Expr::Deref {
                        value: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "h".into(),
                                span: sp(3),
                            }),
                            field: "shared".into(),
                            span: sp(3),
                        }),
                        span: sp(3),
                    }),
                    value: Expr::IntLit {
                        value: 99,
                        span: sp(3),
                    },
                    span: sp(3),
                }],
                is_public: false,
                where_clauses: vec![],
                type_params: vec![],
                lifetime_params: vec![],
                span: sp(2),
            }),
        ],
    };
    assert!(
        borrow_checker::check_program(&deref_mut_prog).is_err(),
        "Mutating *(h.shared) when h.shared is &Int must be rejected"
    );

    let rebind_code = r#"
        drip Holder {uwu}
            &d-_-b shared
        {owo}

        cook rebind_ok |&d-_-b a, &d-_-b b| {uwu}
            jk h ~> Holder {| shared: a |} >_<
            h's shared ~> b >_<
            ngl *(h's shared) >_<
        {owo}
    "#;
    let rebind_res = borrow_checker::check_program(&parse_code(rebind_code));
    assert!(
        rebind_res.is_ok(),
        "Rebinding mutable field h's shared to another &d-_-b without mutating referent is safe: {:?}",
        rebind_res.err()
    );
}

#[test]
fn test_if_expr_multi_branch_return_catches_dangling_else_origin() {
    let code = r#"
        cook sneaky |&d-_-b ok_ref, d-_-b cond| ~> &d-_-b {uwu}
            fr d-_-b local ~> 99 >_<
            jk chosen ~> vibe cond </3 0 {uwu}
                ok_ref >_<
            {owo} mid {uwu}
                &local >_<
            {owo} >_<
            cooked chosen >_<
        {owo}
    "#;
    let program = parse_code(code);
    let res = borrow_checker::check_program(&program);
    assert!(
        res.is_err(),
        "Returning an if-expression reference that borrows a local stack variable in the else branch must fail"
    );
    assert!(res
        .unwrap_err()
        .iter()
        .any(|e| e.message.contains("Dangling Reference")));
}
