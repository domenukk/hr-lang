use super::*;

#[test]
fn test_reborrow_ref_to_refmut_not_compatible() {
    // Ref(Int) should NOT be compatible where RefMut(Int) is expected.
    // Can't upgrade a dry reference to jk — that would be unsafe.
    use hr_lang::{ast::types::HrType, types::types_compatible};

    let ref_int = HrType::Ref(Box::new(HrType::Int), None);
    let refmut_int = HrType::RefMut(Box::new(HrType::Int), None);
    assert!(
        !types_compatible(&refmut_int, &ref_int),
        "Ref Int // should NOT be compatible with RefMut Int // — can't upgrade dry→jk"
    );
}

#[test]
fn test_reborrow_is_jk_to_fr_not_reversed() {
    // is_jk_to_fr_reborrow should return false when expected is RefMut.
    use hr_lang::{ast::types::HrType, types::is_jk_to_fr_reborrow};

    let ref_int = HrType::Ref(Box::new(HrType::Int), None);
    let refmut_int = HrType::RefMut(Box::new(HrType::Int), None);
    assert!(
        !is_jk_to_fr_reborrow(&refmut_int, &ref_int),
        "Should NOT detect reborrow in the wrong direction (fr→jk)"
    );
}

#[test]
fn test_reborrow_different_inner_types_not_compatible() {
    // RefMut(Str) should NOT be compatible with Ref(Int) — inner types differ.
    use hr_lang::{ast::types::HrType, types::types_compatible};

    let ref_int = HrType::Ref(Box::new(HrType::Int), None);
    let refmut_str = HrType::RefMut(Box::new(HrType::Str), None);
    assert!(
        !types_compatible(&ref_int, &refmut_str),
        "RefMut Str // should NOT be compatible with Ref Int // — different inner types"
    );
}

#[test]
fn test_reborrow_is_jk_to_fr_not_plain_types() {
    // is_jk_to_fr_reborrow should return false for non-ref types.
    use hr_lang::{ast::types::HrType, types::is_jk_to_fr_reborrow};

    assert!(
        !is_jk_to_fr_reborrow(&HrType::Int, &HrType::Int),
        "Should NOT detect reborrow for plain Int types"
    );
    assert!(
        !is_jk_to_fr_reborrow(&HrType::Str, &HrType::Str),
        "Should NOT detect reborrow for plain Str types"
    );
}

#[test]
fn test_reborrow_refmut_to_refmut_not_a_reborrow() {
    // RefMut(T) to RefMut(T) is identity, not reborrow.
    use hr_lang::{ast::types::HrType, types::is_jk_to_fr_reborrow};

    let refmut_int = HrType::RefMut(Box::new(HrType::Int), None);
    assert!(
        !is_jk_to_fr_reborrow(&refmut_int, &refmut_int),
        "RefMut→RefMut is identity, not a jk→fr reborrow"
    );
}

#[test]
fn test_reborrow_ref_to_ref_not_a_reborrow() {
    // Ref(T) to Ref(T) is identity, not reborrow.
    use hr_lang::{ast::types::HrType, types::is_jk_to_fr_reborrow};

    let ref_int = HrType::Ref(Box::new(HrType::Int), None);
    assert!(
        !is_jk_to_fr_reborrow(&ref_int, &ref_int),
        "Ref→Ref is identity, not a jk→fr reborrow"
    );
}

// ── F3: Consent Checker Reborrow Tests ──────────────────────────

#[test]
fn test_consent_reborrow_wet_to_dry_allowed() {
    // Passing &jk x to a function expecting &T should pass consent checking.
    // This is a safe downgrade (jk → dry reborrow).
    let prog = program(vec![
        func(
            "read_val",
            vec![param("x", HrType::Ref(Box::new(HrType::Int), None), 1)],
            None,
            vec![print_stmt(ident("x", 2), 2)],
            1,
        ),
        func(
            "main",
            vec![],
            None,
            vec![
                var_decl("data", Some(HrType::Int), int_lit(42, 5), true, 5),
                // Pass &jk data to a function expecting &Int.
                expr_stmt(
                    Expr::Call {
                        callee: Box::new(ident("read_val", 6)),
                        args: vec![Expr::RefMut {
                            value: Box::new(ident("data", 6)),
                            span: sp(6),
                        }],
                        labels: vec![],
                        span: sp(6),
                    },
                    6,
                ),
            ],
            5,
        ),
    ]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "Passing &jk T where &T is expected should be allowed (reborrow)"
    );
}

#[test]
fn test_consent_reborrow_dry_to_wet_rejected() {
    // Passing &x (dry) to a function expecting &jk T should fail.
    // Can't upgrade a shared reference to exclusive.
    let prog = program(vec![
        func(
            "mutate_val",
            vec![param("x", HrType::RefMut(Box::new(HrType::Int), None), 1)],
            None,
            vec![print_stmt(ident("x", 2), 2)],
            1,
        ),
        func(
            "main",
            vec![],
            None,
            vec![
                var_decl("data", Some(HrType::Int), int_lit(42, 5), false, 5),
                // Pass &data (dry) to a function expecting &jk Int.
                expr_stmt(
                    Expr::Call {
                        callee: Box::new(ident("mutate_val", 6)),
                        args: vec![Expr::Ref {
                            value: Box::new(ident("data", 6)),
                            span: sp(6),
                        }],
                        labels: vec![],
                        span: sp(6),
                    },
                    6,
                ),
            ],
            5,
        ),
    ]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err[0].message.contains("ILLEGAL UPGRADE"),
        "Should mention 'ILLEGAL UPGRADE' in error: {}",
        err[0].message
    );
    assert!(
        err[0].message.contains("proper consent"),
        "Should mention 'proper consent' in error: {}",
        err[0].message
    );
}

#[test]
fn test_consent_reborrow_matching_ref_kinds_ok() {
    // Passing &x to &T and &jk x to &jk T — matching kinds should always pass.
    let prog = program(vec![
        func(
            "dry_fn",
            vec![param("x", HrType::Ref(Box::new(HrType::Str), None), 1)],
            None,
            vec![],
            1,
        ),
        func(
            "wet_fn",
            vec![param("x", HrType::RefMut(Box::new(HrType::Str), None), 1)],
            None,
            vec![],
            1,
        ),
        func(
            "main",
            vec![],
            None,
            vec![
                var_decl("s", Some(HrType::Str), string_lit("hello", 5), true, 5),
                // &s to &T param — matching dry→dry.
                expr_stmt(
                    Expr::Call {
                        callee: Box::new(ident("dry_fn", 6)),
                        args: vec![Expr::Ref {
                            value: Box::new(ident("s", 6)),
                            span: sp(6),
                        }],
                        labels: vec![],
                        span: sp(6),
                    },
                    6,
                ),
                // &jk s to &jk T param — matching jk→jk.
                expr_stmt(
                    Expr::Call {
                        callee: Box::new(ident("wet_fn", 7)),
                        args: vec![Expr::RefMut {
                            value: Box::new(ident("s", 7)),
                            span: sp(7),
                        }],
                        labels: vec![],
                        span: sp(7),
                    },
                    7,
                ),
            ],
            5,
        ),
    ]);
    // Note: This may fail at the consent level due to conflicting flings (jk after dry),
    // which is a separate check. The reborrow check itself should NOT fire here.
    let result = hr_lang::consent::check_consent(&prog);
    // If it fails, it should NOT be due to reborrow validation.
    if let Err(ref errs) = result {
        for err in errs {
            assert!(
                !err.message.contains("ILLEGAL UPGRADE"),
                "Should not get reborrow error for matching ref kinds: {}",
                err.message
            );
        }
    }
}

#[test]
fn test_consent_reborrow_multiple_args_mixed() {
    // Function with two params: one &T and one &jk T.
    // First arg: &jk x (jk→dry reborrow — allowed)
    // Second arg: &y (dry→jk upgrade — rejected)
    let prog = program(vec![
        func(
            "mixed_fn",
            vec![
                param("a", HrType::Ref(Box::new(HrType::Int), None), 1),
                param("b", HrType::RefMut(Box::new(HrType::Int), None), 1),
            ],
            None,
            vec![],
            1,
        ),
        func(
            "main",
            vec![],
            None,
            vec![
                var_decl("x", Some(HrType::Int), int_lit(1, 5), true, 5),
                var_decl("y", Some(HrType::Int), int_lit(2, 6), false, 6),
                expr_stmt(
                    Expr::Call {
                        callee: Box::new(ident("mixed_fn", 7)),
                        args: vec![
                            // &jk x → &T: valid reborrow (downgrade)
                            Expr::RefMut {
                                value: Box::new(ident("x", 7)),
                                span: sp(7),
                            },
                            // &y → &jk T: invalid upgrade
                            Expr::Ref {
                                value: Box::new(ident("y", 7)),
                                span: sp(7),
                            },
                        ],
                        labels: vec![],
                        span: sp(7),
                    },
                    7,
                ),
            ],
            5,
        ),
    ]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    // Should have exactly one reborrow error (for the second arg).
    let reborrow_errors: Vec<_> = err
        .iter()
        .filter(|e| e.message.contains("ILLEGAL UPGRADE"))
        .collect();
    assert_eq!(
        reborrow_errors.len(),
        1,
        "Should have exactly 1 reborrow error, got {}: {:?}",
        reborrow_errors.len(),
        reborrow_errors
    );
}

#[test]
fn test_consent_reborrow_non_ref_args_unaffected() {
    // Non-reference arguments should not trigger reborrow checks.
    let prog = program(vec![
        func(
            "plain_fn",
            vec![param("x", HrType::Int, 1)],
            None,
            vec![],
            1,
        ),
        func(
            "main",
            vec![],
            None,
            vec![
                var_decl("v", Some(HrType::Int), int_lit(42, 5), false, 5),
                expr_stmt(
                    Expr::Call {
                        callee: Box::new(ident("plain_fn", 6)),
                        args: vec![ident("v", 6)],
                        labels: vec![],
                        span: sp(6),
                    },
                    6,
                ),
            ],
            5,
        ),
    ]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "Non-reference args should not trigger reborrow validation"
    );
}

#[test]
fn test_consent_reborrow_error_message_exact() {
    // Verify the exact error message content matches the F3 spec.
    let prog = program(vec![
        func(
            "needs_wet",
            vec![param("x", HrType::RefMut(Box::new(HrType::Str), None), 1)],
            None,
            vec![],
            1,
        ),
        func(
            "main",
            vec![],
            None,
            vec![
                var_decl("s", Some(HrType::Str), string_lit("test", 5), false, 5),
                expr_stmt(
                    Expr::Call {
                        callee: Box::new(ident("needs_wet", 6)),
                        args: vec![Expr::Ref {
                            value: Box::new(ident("s", 6)),
                            span: sp(6),
                        }],
                        labels: vec![],
                        span: sp(6),
                    },
                    6,
                ),
            ],
            5,
        ),
    ]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    let reborrow_err = err.iter().find(|e| e.message.contains("ILLEGAL UPGRADE"));
    assert!(
        reborrow_err.is_some(),
        "Should have a reborrow error, got: {:?}",
        err
    );
    let msg = &reborrow_err.unwrap().message;
    assert!(
        msg.contains("You're attempting to pass a read-only (fr) reference where a mutable (jk) reference is required"),
        "Error message should contain spec text: {}",
        msg
    );
    assert!(
        msg.contains("proper consent"),
        "Error message should contain 'proper consent': {}",
        msg
    );
}

// ── F7: NLL-lite Tests ──────────────────────────────────────────

#[test]
fn test_nll_borrow_then_use_then_wet_borrow_ok() {
    // F7: Borrow x, use x (via borrower r), then mutably borrow x.
    // The dry fling on x through 'r' should expire after r's last use (line 3).
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), true, 1),
            // Line 2: dry borrow of x into r
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // Line 3: last use of r
            print_stmt(ident("r", 3), 3),
            // Line 4: jk borrow of x — should be OK since r's last use was line 3
            var_decl(
                "w",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 4)),
                    span: sp(4),
                },
                false,
                4,
            ),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL-lite: dry fling should expire after last use, allowing subsequent jk fling"
    );
}

#[test]
fn test_nll_overlapping_borrows_fail() {
    // F7: Borrow x (dry), use the borrow on the SAME line as jk borrow attempt — should fail.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), true, 1),
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // r is used on line 4 (after the jk borrow attempt on line 3)
            var_decl(
                "w",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 3)),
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
        "Should fail: dry fling still active when jk attempted: {}",
        err[0].message
    );
}

#[test]
fn test_nll_multiple_sequential_borrows_ok() {
    // F7: Borrow x, use it, then borrow x again (different kind) — should pass.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), true, 1),
            // First jk borrow
            var_decl(
                "w1",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            print_stmt(ident("w1", 3), 3),
            // Second jk borrow — w1 expired at line 3
            var_decl(
                "w2",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 4)),
                    span: sp(4),
                },
                false,
                4,
            ),
            print_stmt(ident("w2", 5), 5),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL-lite: sequential jk borrows should pass when previous borrow's last use is before"
    );
}

#[test]
fn test_nll_two_dry_borrows_overlapping_ok() {
    // F7: Two dry borrows overlapping — should pass (dry borrows can coexist).
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), false, 1),
            var_decl(
                "r1",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            var_decl(
                "r2",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
            // Both r1 and r2 still active — but dry+dry is OK
            print_stmt(ident("r1", 4), 4),
            print_stmt(ident("r2", 5), 5),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "Two overlapping dry borrows should always be OK"
    );
}

#[test]
fn test_nll_dry_expires_then_wet_ok() {
    // F7: Dry borrow expires, then jk borrow — should pass.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), true, 1),
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // r last used on line 3
            print_stmt(ident("r", 3), 3),
            // jk borrow on line 5 — r expired at line 3
            var_decl(
                "w",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 5)),
                    span: sp(5),
                },
                false,
                5,
            ),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL-lite: dry fling expires before jk borrow — should pass"
    );
}

#[test]
fn test_nll_wet_expires_then_dry_ok() {
    // F7: Wet borrow expires, then dry borrow — should pass.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), true, 1),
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
            // w last used on line 3
            print_stmt(ident("w", 3), 3),
            // dry borrow on line 5 — w expired at line 3
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 5)),
                    span: sp(5),
                },
                false,
                5,
            ),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL-lite: jk fling expires before dry borrow — should pass"
    );
}

#[test]
fn test_nll_wet_still_active_when_another_wet_attempted_fail() {
    // F7: Wet borrow still active when another jk attempted — should fail.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), true, 1),
            var_decl(
                "w1",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // w1 used on line 4 (after w2 attempt on line 3)
            var_decl(
                "w2",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 3)),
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
        "Should fail: jk fling still active: {}",
        err[0].message
    );
}

#[test]
fn test_nll_borrow_across_function_call_ok() {
    // F7: Borrow used in a function call — should still work correctly.
    let prog = program(vec![
        func(
            "use_val",
            vec![param("val", HrType::Ref(Box::new(HrType::Str), None), 1)],
            None,
            vec![print_stmt(ident("val", 2), 2)],
            1,
        ),
        func(
            "main",
            vec![],
            None,
            vec![
                var_decl("x", Some(HrType::Str), string_lit("hello", 5), true, 5),
                var_decl(
                    "r",
                    None,
                    Expr::Ref {
                        value: Box::new(ident("x", 6)),
                        span: sp(6),
                    },
                    false,
                    6,
                ),
                // Use r in a function call — this is r's last use
                expr_stmt(
                    Expr::Call {
                        callee: Box::new(ident("use_val", 7)),
                        args: vec![ident("r", 7)],
                        labels: vec![],
                        span: sp(7),
                    },
                    7,
                ),
                // After r's last use, jk borrow should be OK
                var_decl(
                    "w",
                    None,
                    Expr::RefMut {
                        value: Box::new(ident("x", 8)),
                        span: sp(8),
                    },
                    false,
                    8,
                ),
            ],
            5,
        ),
    ]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL-lite: borrow used in function call then expired — subsequent jk borrow should pass"
    );
}

#[test]
fn test_nll_wet_borrow_then_use_then_dry_ok() {
    // F7: Wet borrow, use it, then dry borrow — should pass after jk expires.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("data", 1), true, 1),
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
            print_stmt(ident("w", 3), 3),
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 4)),
                    span: sp(4),
                },
                false,
                4,
            ),
            print_stmt(ident("r", 5), 5),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL-lite: jk borrow expired, then dry borrow should pass"
    );
}

#[test]
fn test_nll_assignment_after_borrow_expires_ok() {
    // F7: Borrow x, use it, then assign to x — should pass after borrow expires.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), true, 1),
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            print_stmt(ident("r", 3), 3),
            // Assignment to x — r expired at line 3
            Stmt::Assignment {
                target: Box::new(ident("x", 4)),
                value: string_lit("world", 4),
                span: sp(4),
            },
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL-lite: borrow expired before assignment — should pass"
    );
}

#[test]
fn test_nll_assignment_while_borrow_active_fail() {
    // F7: Assignment to x while borrow is still active — should fail.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), true, 1),
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            // Assignment on line 3, but r used on line 4
            Stmt::Assignment {
                target: Box::new(ident("x", 3)),
                value: string_lit("world", 3),
                span: sp(3),
            },
            print_stmt(ident("r", 4), 4),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err[0].message.contains("CEASE AND DESIST") || err[0].message.contains("active"),
        "Should fail: borrow still active during assignment: {}",
        err[0].message
    );
}

// ── F4: Field-Level Borrowing Tests ─────────────────────────────
