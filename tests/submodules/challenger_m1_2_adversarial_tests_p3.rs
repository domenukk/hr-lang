use super::*;

#[test]
fn test_adv_ref_immutable_copy_allows_both_usages() {
    let func = build_fn(
        "adv_ref_copy_both_usable",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ident {
                    name: "r1".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            // Both r1 and r2 can be used because &T has Copy stamina
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r1".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r2".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(
        check_function(&func).is_ok(),
        "HrType::Ref has stamina; r1 is copied and remains valid"
    );
}

#[test]
fn test_adv_ref_immutable_copy_in_loop_reusable() {
    let func = build_fn(
        "adv_ref_copy_loop",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 100,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::While {
                condition: Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                body: vec![
                    Stmt::VarDecl {
                        name: "r_iter".into(),
                        ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                        value: Expr::Ident {
                            name: "r1".into(),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    Stmt::Print {
                        expr: Expr::Ident {
                            name: "r_iter".into(),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    make_break(),
                ],
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r1".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(
        check_function(&func).is_ok(),
        "HrType::Ref can be copied repeatedly inside loops"
    );
}

#[test]
fn test_adv_ref_immutable_copy_multiple_aliases() {
    let func = build_fn(
        "adv_ref_copy_tree",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 7,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ident {
                    name: "r1".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r3".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ident {
                    name: "r2".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r4".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ident {
                    name: "r1".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r1".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r2".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r3".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r4".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_adv_refmut_mutable_assignment_moves_and_invalidates() {
    let func = build_fn(
        "adv_refmut_move_invalidates",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::Ident {
                    name: "r1".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            // r1 was moved to r2; using r1 must be rejected!
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r1".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "HrType::RefMut does NOT have stamina; assigning r1 to r2 moves r1"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
fn test_adv_refmut_cannot_be_copied_in_loop_without_reassignment() {
    let func = build_fn(
        "adv_refmut_loop_move",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 10,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::While {
                condition: Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                body: vec![Stmt::VarDecl {
                    name: "r_iter".into(),
                    ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                    value: Expr::Ident {
                        name: "r1".into(),
                        span: test_span(),
                    },
                    is_mutable: false,
                    span: test_span(),
                }],
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Moving RefMut in loop without reassignment fails on back-edge"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
fn test_adv_refmut_reassignment_restores_ownership() {
    let func = build_fn(
        "adv_refmut_reassign_restores",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 1,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "y".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 2,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            // Move r to sink
            Stmt::VarDecl {
                name: "sink".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::Ident {
                    name: "r".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            // Reassign r to y
            Stmt::Assignment {
                target: Box::new(Expr::Ident {
                    name: "r".into(),
                    span: test_span(),
                }),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "y".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                span: test_span(),
            },
            // r can now be used
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(
        check_function(&func).is_ok(),
        "Reassigning mutable reference variable restores ownership"
    );
}

#[test]
fn test_adv_refmut_move_followed_by_borrow_rejected() {
    let func = build_fn(
        "adv_refmut_borrow_moved",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::Ident {
                    name: "r1".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "borrow_of_moved".into(),
                ty: Some(HrType::Ref(
                    Box::new(HrType::RefMut(Box::new(HrType::Int), None)),
                    None,
                )),
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "r1".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Borrowing a moved mutable reference variable must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
fn test_adv_ref_primitive_copy_plot_armor_invariants() {
    // Exact PlotArmor classification check for all primitive and compound types
    assert!(has_plot_armor(&HrType::Int));
    assert!(has_plot_armor(&HrType::Float));
    assert!(has_plot_armor(&HrType::Bool));
    assert!(has_plot_armor(&HrType::Char));
    assert!(has_plot_armor(&HrType::Ref(Box::new(HrType::Int), None)));
    assert!(has_plot_armor(&HrType::Ref(
        Box::new(HrType::Named("Any".into())),
        None
    )));

    assert!(!has_plot_armor(&HrType::RefMut(
        Box::new(HrType::Int),
        None
    )));
    assert!(!has_plot_armor(&HrType::Str));
    assert!(!has_plot_armor(&HrType::Array(Box::new(HrType::Int))));
    assert!(has_plot_armor(&HrType::Tuple(vec![HrType::Int])));
    assert!(!has_plot_armor(&HrType::Tuple(vec![HrType::Str])));
    assert!(!has_plot_armor(&HrType::Named("Point".into())));
    assert!(!has_plot_armor(&HrType::Option(Box::new(HrType::Int))));
    assert!(!has_plot_armor(&HrType::Result(
        Box::new(HrType::Int),
        Box::new(HrType::Str)
    )));
}

// ═════════════════════════════════════════════════════════════════════════════
// SUITE 5: DIFFERENTIAL FUZZING / STRESS GENERATOR WITH ORACLE HARNESS
// ═════════════════════════════════════════════════════════════════════════════

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OracleVarState {
    Owned,
    Moved,
}

#[derive(Clone, Debug)]
enum FuzzAction {
    Move,
    Reassign,
    Use,
    Nop,
}

#[derive(Clone, Debug)]
enum FuzzNode {
    Leaf(FuzzAction),
    Branch(Box<FuzzNode>, Box<FuzzNode>),
}

impl FuzzNode {
    fn generate(depth: usize, seed: &mut u64) -> Self {
        if depth == 0 {
            *seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let action = match (*seed >> 32) % 4 {
                0 => FuzzAction::Move,
                1 => FuzzAction::Reassign,
                2 => FuzzAction::Use,
                _ => FuzzAction::Nop,
            };
            FuzzNode::Leaf(action)
        } else {
            let left = FuzzNode::generate(depth - 1, seed);
            let right = FuzzNode::generate(depth - 1, seed);
            FuzzNode::Branch(Box::new(left), Box::new(right))
        }
    }

    fn to_stmts(&self, var_name: &str) -> Vec<Stmt> {
        match self {
            FuzzNode::Leaf(act) => match act {
                FuzzAction::Move => vec![Stmt::VarDecl {
                    name: format!("sink_{}", var_name),
                    ty: Some(HrType::Array(Box::new(HrType::Int))),
                    value: Expr::Ident {
                        name: var_name.to_string(),
                        span: test_span(),
                    },
                    is_mutable: false,
                    span: test_span(),
                }],
                FuzzAction::Reassign => vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: var_name.to_string(),
                        span: test_span(),
                    }),
                    value: Expr::ArrayLit {
                        elements: vec![],
                        span: test_span(),
                    },
                    span: test_span(),
                }],
                FuzzAction::Use => vec![Stmt::Print {
                    expr: Expr::Ident {
                        name: var_name.to_string(),
                        span: test_span(),
                    },
                    span: test_span(),
                }],
                FuzzAction::Nop => vec![],
            },
            FuzzNode::Branch(left, right) => {
                let left_stmts = left.to_stmts(var_name);
                let right_stmts = right.to_stmts(var_name);
                vec![make_if(
                    Expr::BoolLit {
                        value: true,
                        span: test_span(),
                    },
                    left_stmts,
                    Some(right_stmts),
                )]
            }
        }
    }

    /// Pure mathematical oracle: returns (whether_error_occurred, final_possible_states)
    fn evaluate_oracle(&self, initial_state: OracleVarState) -> (bool, Vec<OracleVarState>) {
        match self {
            FuzzNode::Leaf(act) => match act {
                FuzzAction::Move => match initial_state {
                    OracleVarState::Owned => (false, vec![OracleVarState::Moved]),
                    _ => (true, vec![OracleVarState::Moved]), // illegal move
                },
                FuzzAction::Reassign => (false, vec![OracleVarState::Owned]),
                FuzzAction::Use => match initial_state {
                    OracleVarState::Owned => (false, vec![OracleVarState::Owned]),
                    _ => (true, vec![initial_state]), // illegal use
                },
                FuzzAction::Nop => (false, vec![initial_state]),
            },
            FuzzNode::Branch(left, right) => {
                let (err_l, states_l) = left.evaluate_oracle(initial_state);
                let (err_r, states_r) = right.evaluate_oracle(initial_state);
                let mut combined_states = states_l;
                combined_states.extend(states_r);
                (err_l || err_r, combined_states)
            }
        }
    }
}

#[test]
fn test_adv_fuzz_cfg_random_branch_trees_oracle() {
    let mut seed = 0xCAFEBABE12345678u64;

    for i in 0..200 {
        let tree = FuzzNode::generate(3, &mut seed);
        let mut stmts = vec![Stmt::VarDecl {
            name: "v".into(),
            ty: Some(HrType::Array(Box::new(HrType::Int))),
            value: Expr::ArrayLit {
                elements: vec![],
                span: test_span(),
            },
            is_mutable: true,
            span: test_span(),
        }];
        stmts.extend(tree.to_stmts("v"));

        let (tree_err, exit_states) = tree.evaluate_oracle(OracleVarState::Owned);

        // Add a final read of v at join point
        stmts.push(Stmt::Print {
            expr: Expr::Ident {
                name: "v".into(),
                span: test_span(),
            },
            span: test_span(),
        });

        // If any branch leaves v as Moved or Uninit, the join use MUST fail
        let expected_join_err = exit_states.iter().any(|st| *st != OracleVarState::Owned);
        let expected_err = tree_err || expected_join_err;

        let func = build_fn(&format!("fuzz_fn_{i}"), vec![], stmts);
        let res = check_function(&func);

        if expected_err {
            assert!(
                res.is_err(),
                "Case {} expected Error (tree_err={}, exit_states={:?}) but borrow checker succeeded!",
                i, tree_err, exit_states
            );
        } else {
            assert!(
                res.is_ok(),
                "Case {} expected Ok (exit_states={:?}) but borrow checker failed: {:?}",
                i,
                exit_states,
                res.err()
            );
        }
    }
}

#[test]
fn test_adv_fuzz_adversarial_reassignment_cycles() {
    // 50 sequential move-reassign cycles: ownership must consistently toggle between Moved and Owned
    let mut stmts = vec![Stmt::VarDecl {
        name: "target".into(),
        ty: Some(HrType::Array(Box::new(HrType::Int))),
        value: Expr::ArrayLit {
            elements: vec![],
            span: test_span(),
        },
        is_mutable: true,
        span: test_span(),
    }];

    for c in 0..50 {
        // Move
        stmts.push(Stmt::VarDecl {
            name: format!("sink_{c}"),
            ty: Some(HrType::Array(Box::new(HrType::Int))),
            value: Expr::Ident {
                name: "target".into(),
                span: test_span(),
            },
            is_mutable: false,
            span: test_span(),
        });
        // Reassign
        stmts.push(Stmt::Assignment {
            target: Box::new(Expr::Ident {
                name: "target".into(),
                span: test_span(),
            }),
            value: Expr::ArrayLit {
                elements: vec![],
                span: test_span(),
            },
            span: test_span(),
        });
        // Use
        stmts.push(Stmt::Print {
            expr: Expr::Ident {
                name: "target".into(),
                span: test_span(),
            },
            span: test_span(),
        });
    }

    let func = build_fn("adv_reassign_cycles", vec![], stmts);
    assert!(
        check_function(&func).is_ok(),
        "50 sequential move-reassign cycles must all succeed cleanly"
    );
}

#[test]
fn test_adv_fuzz_multi_variable_interleaved_moves_and_reinits() {
    // Interleave operations across 3 variables: a, b, c
    let func = build_fn(
        "adv_interleaved_vars",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "a".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "b".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "c".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            // Move a
            Stmt::VarDecl {
                name: "s_a".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "a".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            // Read b (valid)
            Stmt::Print {
                expr: Expr::Ident {
                    name: "b".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            // Reassign a
            Stmt::Assignment {
                target: Box::new(Expr::Ident {
                    name: "a".into(),
                    span: test_span(),
                }),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                span: test_span(),
            },
            // Read a (valid now)
            Stmt::Print {
                expr: Expr::Ident {
                    name: "a".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            // Move b
            Stmt::VarDecl {
                name: "s_b".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "b".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            // Move c
            Stmt::VarDecl {
                name: "s_c".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "c".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            // Reassign c
            Stmt::Assignment {
                target: Box::new(Expr::Ident {
                    name: "c".into(),
                    span: test_span(),
                }),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                span: test_span(),
            },
            // Read c (valid)
            Stmt::Print {
                expr: Expr::Ident {
                    name: "c".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}
