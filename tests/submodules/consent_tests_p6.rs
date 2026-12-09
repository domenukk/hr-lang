use super::*;

#[test]
fn test_field_borrow_different_fields_ok() {
    // F4: Borrow x.a and x.b simultaneously — should pass.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "x",
                Some(HrType::Named("Employee".to_string())),
                Expr::StructLit {
                    name: "Employee".to_string(),
                    fields: vec![
                        ("name".to_string(), string_lit("Alice", 1)),
                        ("salary".to_string(), int_lit(50000, 1)),
                    ],
                    span: sp(1),
                },
                true,
                1,
            ),
            // Borrow x.name
            var_decl(
                "r1",
                None,
                Expr::Ref {
                    value: Box::new(field_access("x", "name", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // Borrow x.salary — different field, should be OK
            var_decl(
                "r2",
                None,
                Expr::Ref {
                    value: Box::new(field_access("x", "salary", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
            print_stmt(ident("r1", 4), 4),
            print_stmt(ident("r2", 5), 5),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "F4: Dry borrows of different fields should not conflict"
    );
}

#[test]
fn test_field_borrow_same_field_one_wet_fail() {
    // F4: Borrow &x.a (dry) and &jk x.a — should fail (same field conflict).
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "x",
                Some(HrType::Named("Employee".to_string())),
                Expr::StructLit {
                    name: "Employee".to_string(),
                    fields: vec![("name".to_string(), string_lit("Alice", 1))],
                    span: sp(1),
                },
                true,
                1,
            ),
            // Dry borrow x.name
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(field_access("x", "name", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // Wet borrow x.name — same field, should FAIL
            var_decl(
                "w",
                None,
                Expr::RefMut {
                    value: Box::new(field_access("x", "name", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
            print_stmt(ident("r", 4), 4),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err[0].message.contains("dry fling") || err[0].message.contains("POLICY BREACH"),
        "F4: Same-field dry+jk should conflict: {}",
        err[0].message
    );
}

#[test]
fn test_field_borrow_whole_var_conflicts_with_field() {
    // F4: Borrow &x (whole var) and &x.a — should fail.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "x",
                Some(HrType::Named("Employee".to_string())),
                Expr::StructLit {
                    name: "Employee".to_string(),
                    fields: vec![("name".to_string(), string_lit("Alice", 1))],
                    span: sp(1),
                },
                true,
                1,
            ),
            // Wet borrow whole x
            var_decl(
                "w",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // Dry borrow x.name — should fail (whole-var jk conflicts with field)
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(field_access("x", "name", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
            print_stmt(ident("w", 4), 4),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err[0].message.contains("jk fling") || err[0].message.contains("WORKPLACE AFFAIR"),
        "F4: Whole-var jk should conflict with field dry: {}",
        err[0].message
    );
}

#[test]
fn test_field_wet_different_fields_ok() {
    // F4: Wet borrow &jk x.a, then use x.b — should pass (different fields).
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "x",
                Some(HrType::Named("Employee".to_string())),
                Expr::StructLit {
                    name: "Employee".to_string(),
                    fields: vec![
                        ("name".to_string(), string_lit("Alice", 1)),
                        ("salary".to_string(), int_lit(50000, 1)),
                    ],
                    span: sp(1),
                },
                true,
                1,
            ),
            // Wet borrow x.name
            var_decl(
                "w",
                None,
                Expr::RefMut {
                    value: Box::new(field_access("x", "name", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // Dry borrow x.salary — different field, should pass
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(field_access("x", "salary", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
            print_stmt(ident("w", 4), 4),
            print_stmt(ident("r", 5), 5),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "F4: Wet borrow on one field, dry borrow on different field — should pass"
    );
}

#[test]
fn test_field_wet_same_field_fail() {
    // F4: Wet borrow &jk x.a, then try &x.a — should fail (same field).
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "x",
                Some(HrType::Named("Employee".to_string())),
                Expr::StructLit {
                    name: "Employee".to_string(),
                    fields: vec![("name".to_string(), string_lit("Alice", 1))],
                    span: sp(1),
                },
                true,
                1,
            ),
            // Wet borrow x.name
            var_decl(
                "w",
                None,
                Expr::RefMut {
                    value: Box::new(field_access("x", "name", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // Dry borrow x.name — same field, should FAIL
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(field_access("x", "name", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
            print_stmt(ident("w", 4), 4),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err[0].message.contains("jk fling") || err[0].message.contains("WORKPLACE AFFAIR"),
        "F4: Same-field jk+dry should conflict: {}",
        err[0].message
    );
}

#[test]
fn test_field_two_wet_same_field_fail() {
    // F4: Two jk borrows on the same field — should fail.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "x",
                Some(HrType::Named("Employee".to_string())),
                Expr::StructLit {
                    name: "Employee".to_string(),
                    fields: vec![("name".to_string(), string_lit("Alice", 1))],
                    span: sp(1),
                },
                true,
                1,
            ),
            // First jk borrow x.name
            var_decl(
                "w1",
                None,
                Expr::RefMut {
                    value: Box::new(field_access("x", "name", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // Second jk borrow x.name — should fail
            var_decl(
                "w2",
                None,
                Expr::RefMut {
                    value: Box::new(field_access("x", "name", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
            print_stmt(ident("w1", 4), 4),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err[0].message.contains("Double jk fling") || err[0].message.contains("exclusive"),
        "F4: Two jk borrows on same field should fail: {}",
        err[0].message
    );
}

#[test]
fn test_field_two_wet_different_fields_ok() {
    // F4: Two jk borrows on different fields — should pass.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "x",
                Some(HrType::Named("Employee".to_string())),
                Expr::StructLit {
                    name: "Employee".to_string(),
                    fields: vec![
                        ("name".to_string(), string_lit("Alice", 1)),
                        ("salary".to_string(), int_lit(50000, 1)),
                    ],
                    span: sp(1),
                },
                true,
                1,
            ),
            // Wet borrow x.name
            var_decl(
                "w1",
                None,
                Expr::RefMut {
                    value: Box::new(field_access("x", "name", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // Wet borrow x.salary — different field, should pass
            var_decl(
                "w2",
                None,
                Expr::RefMut {
                    value: Box::new(field_access("x", "salary", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
            print_stmt(ident("w1", 4), 4),
            print_stmt(ident("w2", 5), 5),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "F4: Wet borrows on different fields should not conflict"
    );
}

// ── F7: NLL-lite (Non-Lexical Lifetimes) Tests ─────────────────

#[test]
fn test_nll_wet_fling_used_then_new_wet_fling_after_last_use() {
    // ref1 = &jk x, use *ref1, then ref2 = &jk x → should pass (NLL)
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(42, 1), true, 1),
            var_decl(
                "ref1",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // Use ref1 via deref — this is ref1's last use.
            expr_stmt(
                Expr::Deref {
                    value: Box::new(ident("ref1", 3)),
                    span: sp(3),
                },
                3,
            ),
            // ref1 is no longer used; fling should expire.
            // Creating a new jk fling should succeed.
            var_decl(
                "ref2",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 5)),
                    span: sp(5),
                },
                false,
                5,
            ),
            expr_stmt(
                Expr::Deref {
                    value: Box::new(ident("ref2", 6)),
                    span: sp(6),
                },
                6,
            ),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL: ref1's last use is line 3, so ref2 on line 5 should be allowed"
    );
}

#[test]
fn test_nll_dry_fling_used_then_wet_fling_after_last_use() {
    // ref1 = &x (dry), use ref1, then ref2 = &jk x → should pass (NLL)
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(42, 1), true, 1),
            var_decl(
                "ref1",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // Use ref1 — last use
            print_stmt(ident("ref1", 3), 3),
            // ref1 expired, now jk fling should succeed
            var_decl(
                "ref2",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 5)),
                    span: sp(5),
                },
                false,
                5,
            ),
            expr_stmt(
                Expr::Deref {
                    value: Box::new(ident("ref2", 6)),
                    span: sp(6),
                },
                6,
            ),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL: dry ref1 last used at line 3, so jk ref2 at line 5 should be allowed"
    );
}

#[test]
fn test_nll_multiple_sequential_borrows_non_overlapping() {
    // ref1 = &jk x, use ref1, ref2 = &jk x, use ref2, ref3 = &jk x, use ref3
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(0, 1), true, 1),
            // First borrow
            var_decl(
                "r1",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            print_stmt(ident("r1", 3), 3), // last use of r1
            // Second borrow
            var_decl(
                "r2",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 5)),
                    span: sp(5),
                },
                false,
                5,
            ),
            print_stmt(ident("r2", 6), 6), // last use of r2
            // Third borrow
            var_decl(
                "r3",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 8)),
                    span: sp(8),
                },
                false,
                8,
            ),
            print_stmt(ident("r3", 9), 9), // last use of r3
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL: Three sequential non-overlapping jk borrows should all pass"
    );
}

#[test]
fn test_nll_borrow_in_if_then_new_borrow_after() {
    // ref1 = &jk x used inside if, then ref2 = &jk x after if
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(42, 1), true, 1),
            var_decl(
                "ref1",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // Use ref1 inside an if condition — this is ref1's last use
            Stmt::If {
                condition: Expr::BinaryOp {
                    left: Box::new(Expr::Deref {
                        value: Box::new(ident("ref1", 3)),
                        span: sp(3),
                    }),
                    op: BinOp::Gt,
                    right: Box::new(int_lit(0, 3)),
                    span: sp(3),
                },
                then_body: vec![print_stmt(int_lit(1, 4), 4)],
                else_if_clauses: vec![],
                else_body: None,
                span: sp(3),
            },
            // ref1's last use was line 3, new borrow should work
            var_decl(
                "ref2",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 6)),
                    span: sp(6),
                },
                false,
                6,
            ),
            print_stmt(ident("ref2", 7), 7),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL: ref1 used inside if (line 3), new jk fling at line 6 should pass"
    );
}

#[test]
fn test_nll_function_call_using_borrow_then_new_borrow() {
    // ref1 = &x, use ref1 in print, then ref2 = &jk x
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(10, 1), true, 1),
            var_decl(
                "ref1",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // Use ref1 via print — this is the last use
            print_stmt(ident("ref1", 3), 3),
            // New jk borrow should succeed after ref1's last use
            var_decl(
                "ref2",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 5)),
                    span: sp(5),
                },
                false,
                5,
            ),
            print_stmt(ident("ref2", 6), 6),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL: ref1 (dry) last used at line 3, jk ref2 at line 5 should pass"
    );
}

#[test]
fn test_nll_wet_fling_replaced_by_dry_fling_after_last_use() {
    // ref1 = &jk x, use ref1, then ref2 = &x (dry) → should pass
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(42, 1), true, 1),
            var_decl(
                "ref1",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            print_stmt(ident("ref1", 3), 3), // last use of ref1
            // New dry borrow after jk expired
            var_decl(
                "ref2",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 5)),
                    span: sp(5),
                },
                false,
                5,
            ),
            print_stmt(ident("ref2", 6), 6),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL: jk ref1 last used at line 3, dry ref2 at line 5 should pass"
    );
}

// ── NLL Negative Tests (should still error) ─────────────────────

#[test]
fn test_nll_two_wet_flings_both_actively_used() {
    // ref1 = &jk x, ref2 = &jk x, then use both — should error
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(42, 1), true, 1),
            var_decl(
                "ref1",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // ref1 is used AFTER ref2 is created, so it's still active at line 3
            var_decl(
                "ref2",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
            // Use both — ref1's last use is line 5, so at line 3 it's still active
            print_stmt(ident("ref1", 5), 5),
            print_stmt(ident("ref2", 6), 6),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err.iter().any(|e| e.message.contains("jk fling")
            || e.message.contains("exclusive")
            || e.message.contains("Double")),
        "NLL: Two jk flings both active should still error: {:?}",
        err.iter().map(|e| &e.message).collect::<Vec<_>>()
    );
}

#[test]
fn test_nll_wet_fling_used_after_new_wet_fling_created() {
    // ref1 = &jk x, use ref1, ref2 = &jk x (but ref1 used AFTER ref2 creation) — error
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(42, 1), true, 1),
            var_decl(
                "ref1",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // ref2 created before ref1's last use
            var_decl(
                "ref2",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
            // ref1 used after ref2 — overlapping!
            print_stmt(ident("ref1", 4), 4),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err.iter()
            .any(|e| e.message.contains("fling") || e.message.contains("exclusive")),
        "NLL: Overlapping jk flings should still error: {:?}",
        err.iter().map(|e| &e.message).collect::<Vec<_>>()
    );
}

#[test]
fn test_nll_dry_fling_used_alongside_wet_fling() {
    // ref1 = &x (dry), ref2 = &jk x, use both — should error
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(42, 1), true, 1),
            var_decl(
                "ref1",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // jk fling while dry is still active (ref1 used at line 5)
            var_decl(
                "ref2",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
            print_stmt(ident("ref1", 5), 5),
            print_stmt(ident("ref2", 6), 6),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err.iter()
            .any(|e| e.message.contains("fling") || e.message.contains("consent")),
        "NLL: Dry + jk overlapping should still error: {:?}",
        err.iter().map(|e| &e.message).collect::<Vec<_>>()
    );
}

#[test]
fn test_nll_use_after_move_still_errors() {
    // NLL-lite does NOT change move/ghosting semantics.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), false, 1),
            var_decl("y", Some(HrType::Str), ident("x", 2), false, 2),
            print_stmt(ident("x", 3), 3), // x was ghosted, should still error
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err[0].message.contains("ghosted"),
        "NLL does not change move semantics: {:?}",
        err[0].message
    );
}

#[test]
fn test_nll_borrow_never_used_still_blocks() {
    // ref1 = &jk x but never used — conservative: no last-use found, so fling active until scope end
    // Actually, `ref1` is never used, so last_use for ref1 is never recorded (or is 0).
    // A borrow that is never used at all should still be active (conservative).
    // However, our pre-scan records the definition as a use via the ident in RefMut.
    // Let's check that the second jk fling is blocked when ref1 has no uses after creation
    // but ref1's definition itself counts as its use.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(42, 1), true, 1),
            var_decl(
                "ref1",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // ref1 never used after declaration, but another jk fling at line 3
            // should be allowed by NLL since ref1's last use is line 2 (definition).
            var_decl(
                "ref2",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
            print_stmt(ident("ref2", 4), 4),
        ],
        1,
    )]);
    // With NLL: ref1's last use is at line 2 (the ident("x", 2) inside RefMut).
    // Actually, the last_use for "ref1" is never recorded because "ref1" doesn't appear
    // as an Ident anywhere — only "x" does. So ref1 has no last_use → conservative → active.
    // But wait — we update the fling's borrower to "ref1" via update_fling_borrower.
    // The last_use_map has no entry for "ref1" → last_use_line = None → conservative → stays active.
    // So this SHOULD error (conservative behavior).
    let result = hr_lang::consent::check_consent(&prog);
    // This test documents the conservative behavior: if a borrow is created but the borrower
    // variable is never used, we can't determine its last use, so we conservatively keep it active.
    // The expire_stale_flings however uses `last_use_map` which won't have "ref1" in it,
    // so it falls back to the source var "x" for _anon handling. Since update_fling_borrower
    // changed the borrower from "_anon" to "ref1", expire_stale_flings will use "ref1" as
    // the key and find no entry → map_or(true) → retain the fling → error.
    assert!(
        result.is_err(),
        "NLL conservative: borrow with no uses should remain active until scope end"
    );
}
