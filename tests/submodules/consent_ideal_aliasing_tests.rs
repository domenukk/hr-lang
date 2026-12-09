use super::*;

fn field_access(object: Expr, field: &str, line: usize) -> Expr {
    Expr::FieldAccess {
        object: Box::new(object),
        field: field.to_string(),
        span: sp(line),
    }
}

fn index_access(object: Expr, index: Expr, line: usize) -> Expr {
    Expr::Index {
        object: Box::new(object),
        index: Box::new(index),
        span: sp(line),
    }
}

fn deref_expr(value: Expr, line: usize) -> Expr {
    Expr::Deref {
        value: Box::new(value),
        span: sp(line),
    }
}

fn ref_expr(value: Expr, line: usize) -> Expr {
    Expr::Ref {
        value: Box::new(value),
        span: sp(line),
    }
}

fn ref_mut_expr(value: Expr, line: usize) -> Expr {
    Expr::RefMut {
        value: Box::new(value),
        span: sp(line),
    }
}

fn assign_stmt(target: Expr, value: Expr, line: usize) -> Stmt {
    Stmt::Assignment {
        target: Box::new(target),
        value,
        span: sp(line),
    }
}

fn struct_item(name: &str, fields: Vec<(&str, HrType)>, line: usize) -> Item {
    Item::Struct(StructDecl {
        name: name.to_string(),
        type_params: vec![],
        fields: fields
            .into_iter()
            .map(|(fname, fty)| FieldDecl {
                name: fname.to_string(),
                ty: fty,
                is_public: true,
                span: sp(line),
            })
            .collect(),
        is_public: false,
        span: sp(line),
    })
}

#[test]
fn test_consent_deep_nested_paths_disjoint_jk_flings_ok() {
    // user.profile.address.city vs user.profile.address.zip are disjoint 4-level paths.
    let city_path = |line| {
        field_access(
            field_access(
                field_access(ident("user", line), "profile", line),
                "address",
                line,
            ),
            "city",
            line,
        )
    };
    let zip_path = |line| {
        field_access(
            field_access(
                field_access(ident("user", line), "profile", line),
                "address",
                line,
            ),
            "zip",
            line,
        )
    };
    let bio_path = |line| {
        field_access(
            field_access(ident("user", line), "profile", line),
            "bio",
            line,
        )
    };

    let prog = program(vec![
        struct_item(
            "Address",
            vec![("city", HrType::Str), ("zip", HrType::Int)],
            1,
        ),
        struct_item(
            "Profile",
            vec![
                ("address", HrType::Named("Address".into())),
                ("bio", HrType::Str),
            ],
            2,
        ),
        struct_item(
            "User",
            vec![("profile", HrType::Named("Profile".into()))],
            3,
        ),
        func(
            "main",
            vec![param("user", HrType::Named("User".into()), 4)],
            None,
            vec![
                var_decl("r_city", None, ref_mut_expr(city_path(5), 5), false, 5),
                var_decl("r_zip", None, ref_mut_expr(zip_path(6), 6), false, 6),
                assign_stmt(bio_path(7), string_lit("updated", 7), 7),
                print_stmt(bio_path(8), 8),
                assign_stmt(deref_expr(ident("r_city", 9), 9), string_lit("Bern", 9), 9),
                assign_stmt(deref_expr(ident("r_zip", 10), 10), int_lit(3000, 10), 10),
            ],
            4,
        ),
    ]);

    let res = hr_lang::consent::check_consent(&prog);
    assert!(
        res.is_ok(),
        "Disjoint 4-level nested struct paths should not conflict in consent checker: {:?}",
        res.err()
    );
}

#[test]
fn test_consent_deep_nested_paths_prefix_conflict_rejected() {
    let city_path = |line| {
        field_access(
            field_access(
                field_access(ident("user", line), "profile", line),
                "address",
                line,
            ),
            "city",
            line,
        )
    };
    let profile_path = |line| field_access(ident("user", line), "profile", line);

    let prog = program(vec![func(
        "main",
        vec![param("user", HrType::Named("User".into()), 1)],
        None,
        vec![
            var_decl("r_city", None, ref_mut_expr(city_path(2), 2), false, 2),
            print_stmt(profile_path(3), 3),
            print_stmt(ident("r_city", 4), 4),
        ],
        1,
    )]);

    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err.iter()
            .any(|e| e.message.contains("WORKPLACE CONFLICT")),
        "Reading prefix user.profile while user.profile.address.city is jk-borrowed must fail: {:?}",
        err
    );
}

#[test]
fn test_consent_tuple_elements_disjoint_ok_and_canonical_equivalence_conflicts() {
    let ok_prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "t",
                Some(HrType::Tuple(vec![HrType::Int, HrType::Int])),
                Expr::TupleLit {
                    elements: vec![int_lit(1, 1), int_lit(2, 1)],
                    span: sp(1),
                },
                true,
                1,
            ),
            var_decl(
                "r0",
                None,
                ref_mut_expr(index_access(ident("t", 2), int_lit(0, 2), 2), 2),
                false,
                2,
            ),
            var_decl(
                "r1",
                None,
                ref_mut_expr(index_access(ident("t", 3), int_lit(1, 3), 3), 3),
                false,
                3,
            ),
            assign_stmt(deref_expr(ident("r0", 4), 4), int_lit(10, 4), 4),
            assign_stmt(deref_expr(ident("r1", 5), 5), int_lit(20, 5), 5),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&ok_prog).is_ok(),
        "Disjoint tuple elements t@0 and t@1 should allow simultaneous jk flings"
    );

    // t@0 and t's 0 refer to the exact same tuple slot via Projection::same_step.
    let conflict_prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "t",
                Some(HrType::Tuple(vec![HrType::Int, HrType::Int])),
                Expr::TupleLit {
                    elements: vec![int_lit(1, 1), int_lit(2, 1)],
                    span: sp(1),
                },
                true,
                1,
            ),
            var_decl(
                "r0",
                None,
                ref_mut_expr(index_access(ident("t", 2), int_lit(0, 2), 2), 2),
                false,
                2,
            ),
            var_decl(
                "r0_field",
                None,
                ref_mut_expr(field_access(ident("t", 3), "0", 3), 3),
                false,
                3,
            ),
            print_stmt(ident("r0", 4), 4),
            print_stmt(ident("r0_field", 5), 5),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&conflict_prog).is_err(),
        "t@0 and t.0 must conflict in consent checker"
    );
}

#[test]
fn test_consent_reborrow_suspends_parent_and_unsuspends_on_child_expiry() {
    let ok_prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(10, 1), true, 1),
            var_decl("r1", None, ref_mut_expr(ident("x", 2), 2), false, 2),
            var_decl(
                "r2",
                None,
                ref_mut_expr(deref_expr(ident("r1", 3), 3), 3),
                false,
                3,
            ),
            assign_stmt(deref_expr(ident("r2", 4), 4), int_lit(20, 4), 4),
            print_stmt(deref_expr(ident("r2", 5), 5), 5),
            // Line 6: r2 has expired (last use line 5), so r1 is unsuspended!
            assign_stmt(deref_expr(ident("r1", 6), 6), int_lit(30, 6), 6),
            print_stmt(deref_expr(ident("r1", 7), 7), 7),
            // Line 8: r1 has expired (last use line 7), so x is unsuspended!
            assign_stmt(ident("x", 8), int_lit(40, 8), 8),
            print_stmt(ident("x", 9), 9),
        ],
        1,
    )]);
    let res = hr_lang::consent::check_consent(&ok_prog);
    assert!(
        res.is_ok(),
        "Mutable reborrow jk r2 ~> &jk *r1 must suspend r1 without false positives and resume r1 after r2 expires: {:?}",
        res.err()
    );
}

#[test]
fn test_consent_reborrow_rejects_parent_use_while_child_active() {
    let bad_parent_prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(10, 1), true, 1),
            var_decl("r1", None, ref_mut_expr(ident("x", 2), 2), false, 2),
            var_decl(
                "r2",
                None,
                ref_mut_expr(deref_expr(ident("r1", 3), 3), 3),
                false,
                3,
            ),
            // Using r1 on line 4 while r2 is still live (used on line 5) must fail!
            print_stmt(deref_expr(ident("r1", 4), 4), 4),
            assign_stmt(deref_expr(ident("r2", 5), 5), int_lit(20, 5), 5),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&bad_parent_prog).is_err(),
        "Using parent ref r1 while child reborrow r2 is still active must fail"
    );

    // Crucial propagation invariant: r1 has NO lexical uses after line 3,
    // so without propagate_borrower_liveness r1's fling on x would falsely expire at line 3!
    let bad_root_prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(10, 1), true, 1),
            var_decl("r1", None, ref_mut_expr(ident("x", 2), 2), false, 2),
            var_decl(
                "r2",
                None,
                ref_mut_expr(deref_expr(ident("r1", 3), 3), 3),
                false,
                3,
            ),
            assign_stmt(ident("x", 4), int_lit(99, 4), 4),
            print_stmt(deref_expr(ident("r2", 5), 5), 5),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&bad_root_prog).is_err(),
        "Mutating root x while transitive reborrow r2 is still active must fail even when r1 has no later lexical uses"
    );
}

#[test]
fn test_consent_reborrow_disjoint_fields_through_mutable_ref_ok() {
    let prog = program(vec![
        struct_item("Pair", vec![("x", HrType::Int), ("y", HrType::Int)], 1),
        func(
            "main",
            vec![param("pair", HrType::Named("Pair".into()), 2)],
            None,
            vec![
                var_decl("r1", None, ref_mut_expr(ident("pair", 3), 3), false, 3),
                var_decl(
                    "rx",
                    None,
                    ref_mut_expr(field_access(deref_expr(ident("r1", 4), 4), "x", 4), 4),
                    false,
                    4,
                ),
                assign_stmt(
                    field_access(deref_expr(ident("r1", 5), 5), "y", 5),
                    int_lit(20, 5),
                    5,
                ),
                assign_stmt(deref_expr(ident("rx", 6), 6), int_lit(10, 6), 6),
            ],
            2,
        ),
    ]);
    let res = hr_lang::consent::check_consent(&prog);
    assert!(
        res.is_ok(),
        "Mutating (*r1).y while (*r1).x is reborrowed in rx must pass consent checks: {:?}",
        res.err()
    );
}

#[test]
fn test_consent_rejects_fr_deref_mutation_and_fr_to_jk_reborrow_upgrade() {
    let upgrade_prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(1, 1), true, 1),
            var_decl("r_fr", None, ref_expr(ident("x", 2), 2), false, 2),
            var_decl(
                "r_jk",
                None,
                ref_mut_expr(deref_expr(ident("r_fr", 3), 3), 3),
                false,
                3,
            ),
            print_stmt(ident("r_jk", 4), 4),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&upgrade_prog).unwrap_err();
    assert!(
        err.iter().any(|e| e.message.contains("ILLEGAL UPGRADE")),
        "Expected ILLEGAL UPGRADE on &jk *r_fr, got: {:?}",
        err
    );

    let mutate_prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(1, 1), true, 1),
            var_decl("r_fr", None, ref_expr(ident("x", 2), 2), false, 2),
            assign_stmt(deref_expr(ident("r_fr", 3), 3), int_lit(99, 3), 3),
        ],
        1,
    )]);
    let mut_err = hr_lang::consent::check_consent(&mutate_prog).unwrap_err();
    assert!(
        mut_err.iter().any(|e| e.message.contains("ILLEGAL UPGRADE")
            && e.message
                .contains("Cannot mutate 'r_fr.*' through a read-only (fr) reference")),
        "Expected ILLEGAL UPGRADE on *r_fr ~> 99, got: {:?}",
        mut_err
    );
}

#[test]
fn test_consent_move_while_borrowed_rejected_and_local_reborrow_return_rejected() {
    let move_borrowed_prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("secret", 1), false, 1),
            var_decl("r", None, ref_expr(ident("s", 2), 2), false, 2),
            var_decl("moved", Some(HrType::Str), ident("s", 3), false, 3),
            print_stmt(ident("r", 4), 4),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&move_borrowed_prog).is_err(),
        "Moving non-PlotArmor variable s while r holds an active fling must fail"
    );

    let escape_reborrow_prog = program(vec![func(
        "escape",
        vec![],
        Some(HrType::RefMut(Box::new(HrType::Int), None)),
        vec![
            var_decl("local", Some(HrType::Int), int_lit(7, 1), true, 1),
            var_decl("r1", None, ref_mut_expr(ident("local", 2), 2), false, 2),
            var_decl(
                "r2",
                None,
                ref_mut_expr(deref_expr(ident("r1", 3), 3), 3),
                false,
                3,
            ),
            Stmt::Return {
                value: Some(ident("r2", 4)),
                span: sp(4),
            },
        ],
        1,
    )]);
    let escape_err = hr_lang::consent::check_consent(&escape_reborrow_prog).unwrap_err();
    assert!(
        escape_err
            .iter()
            .any(|e| e.message.contains("RESTRAINING ORDER")
                && e.message.contains("cannot take a reference to 'local'")),
        "Returning transitive reborrow r2 originating from local must fail: {:?}",
        escape_err
    );
}
