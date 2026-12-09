//! Milestone 1 Challenger 2 Adversarial Stress Test Suite
//!
//! Rigorously verifies:
//! 1. Use-after-move across complex CFG branch combinations (then, else, multi-way, nested).
//! 2. Re-initialization upon reassignment across loops and conditionals.
//! 3. Partial field moves vs full struct reassignments.
//! 4. Immutable reference copying (`HrType::Ref`) vs mutable reference moving (`HrType::RefMut`).
//! 5. Loop back-edge re-initialization invariants and break/continue handling.
//! 6. Differential fuzzing / oracle harness generating randomized CFG decision trees.

use hr_lang::{
    ast::{types::HrType, Expr, FunctionDecl, Item, Param, Program, Stmt},
    borrow_checker::{check_function, check_program},
    span::Span,
    types::has_plot_armor,
};

pub(crate) fn test_span() -> Span {
    Span::new(1, 1, 0, 0)
}

pub(crate) fn make_param(name: &str, ty: HrType, is_mutable: bool) -> Param {
    Param {
        name: name.to_string(),
        ty,
        is_mutable,
        default_value: None,
        span: test_span(),
    }
}

pub(crate) fn make_if(condition: Expr, then_body: Vec<Stmt>, else_body: Option<Vec<Stmt>>) -> Stmt {
    Stmt::If {
        condition,
        then_body,
        else_if_clauses: vec![],
        else_body,
        span: test_span(),
    }
}

pub(crate) fn make_if_elif(
    condition: Expr,
    then_body: Vec<Stmt>,
    else_if_clauses: Vec<(Expr, Vec<Stmt>)>,
    else_body: Option<Vec<Stmt>>,
) -> Stmt {
    Stmt::If {
        condition,
        then_body,
        else_if_clauses,
        else_body,
        span: test_span(),
    }
}

pub(crate) fn make_break() -> Stmt {
    Stmt::Break {
        value: None,
        span: test_span(),
    }
}

pub(crate) fn make_continue() -> Stmt {
    Stmt::Continue { span: test_span() }
}

pub(crate) fn build_fn(name: &str, params: Vec<Param>, body: Vec<Stmt>) -> FunctionDecl {
    FunctionDecl {
        name: name.to_string(),
        params,
        return_type: None,
        body,
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: test_span(),
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// SUITE 1: COMPLEX CFG BRANCHING & JOIN INVARIANTS
// ═════════════════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_adv_branch_move_then_use_at_join_rejected() {
    let func = build_fn(
        "adv_move_then",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_if(
                Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                vec![Stmt::VarDecl {
                    name: "sink".into(),
                    ty: Some(HrType::Array(Box::new(HrType::Int))),
                    value: Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    },
                    is_mutable: false,
                    span: test_span(),
                }],
                Some(vec![]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Move in then branch must invalidate join point"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
pub(crate) fn test_adv_branch_move_else_use_at_join_rejected() {
    let func = build_fn(
        "adv_move_else",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_if(
                Expr::BoolLit {
                    value: false,
                    span: test_span(),
                },
                vec![],
                Some(vec![Stmt::VarDecl {
                    name: "sink".into(),
                    ty: Some(HrType::Array(Box::new(HrType::Int))),
                    value: Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    },
                    is_mutable: false,
                    span: test_span(),
                }]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Move in else branch must invalidate join point"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
pub(crate) fn test_adv_branch_move_both_use_at_join_rejected() {
    let func = build_fn(
        "adv_move_both",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_if(
                Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                vec![Stmt::VarDecl {
                    name: "s1".into(),
                    ty: Some(HrType::Array(Box::new(HrType::Int))),
                    value: Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    },
                    is_mutable: false,
                    span: test_span(),
                }],
                Some(vec![Stmt::VarDecl {
                    name: "s2".into(),
                    ty: Some(HrType::Array(Box::new(HrType::Int))),
                    value: Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    },
                    is_mutable: false,
                    span: test_span(),
                }]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
pub(crate) fn test_adv_branch_move_and_reassign_both_branches_accepted() {
    let func = build_fn(
        "adv_reassign_both",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "sink".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_if(
                Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    value: Expr::ArrayLit {
                        elements: vec![],
                        span: test_span(),
                    },
                    span: test_span(),
                }],
                Some(vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    value: Expr::ArrayLit {
                        elements: vec![],
                        span: test_span(),
                    },
                    span: test_span(),
                }]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(
        check_function(&func).is_ok(),
        "Reassignment in both branches restores ownership"
    );
}

#[test]
pub(crate) fn test_adv_branch_reassign_only_then_use_at_join_rejected() {
    let func = build_fn(
        "adv_reassign_then_only",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "sink".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_if(
                Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    value: Expr::ArrayLit {
                        elements: vec![],
                        span: test_span(),
                    },
                    span: test_span(),
                }],
                Some(vec![]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
pub(crate) fn test_adv_branch_reassign_only_else_use_at_join_rejected() {
    let func = build_fn(
        "adv_reassign_else_only",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "sink".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_if(
                Expr::BoolLit {
                    value: false,
                    span: test_span(),
                },
                vec![],
                Some(vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    value: Expr::ArrayLit {
                        elements: vec![],
                        span: test_span(),
                    },
                    span: test_span(),
                }]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
pub(crate) fn test_adv_multiway_branch_three_elif_one_moves_rejected() {
    let func = build_fn(
        "adv_multiway_one_moves",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_if_elif(
                Expr::BoolLit {
                    value: false,
                    span: test_span(),
                },
                vec![],
                vec![
                    (
                        Expr::BoolLit {
                            value: false,
                            span: test_span(),
                        },
                        vec![],
                    ),
                    (
                        Expr::BoolLit {
                            value: true,
                            span: test_span(),
                        },
                        vec![Stmt::VarDecl {
                            name: "sink".into(),
                            ty: Some(HrType::Array(Box::new(HrType::Int))),
                            value: Expr::Ident {
                                name: "v".into(),
                                span: test_span(),
                            },
                            is_mutable: false,
                            span: test_span(),
                        }],
                    ),
                ],
                Some(vec![]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Move in any elif branch must invalidate variable at join"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
pub(crate) fn test_adv_multiway_branch_all_four_reassign_accepted() {
    let func = build_fn(
        "adv_multiway_all_reassign",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "sink".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_if_elif(
                Expr::BoolLit {
                    value: false,
                    span: test_span(),
                },
                vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    value: Expr::ArrayLit {
                        elements: vec![],
                        span: test_span(),
                    },
                    span: test_span(),
                }],
                vec![
                    (
                        Expr::BoolLit {
                            value: false,
                            span: test_span(),
                        },
                        vec![Stmt::Assignment {
                            target: Box::new(Expr::Ident {
                                name: "v".into(),
                                span: test_span(),
                            }),
                            value: Expr::ArrayLit {
                                elements: vec![],
                                span: test_span(),
                            },
                            span: test_span(),
                        }],
                    ),
                    (
                        Expr::BoolLit {
                            value: true,
                            span: test_span(),
                        },
                        vec![Stmt::Assignment {
                            target: Box::new(Expr::Ident {
                                name: "v".into(),
                                span: test_span(),
                            }),
                            value: Expr::ArrayLit {
                                elements: vec![],
                                span: test_span(),
                            },
                            span: test_span(),
                        }],
                    ),
                ],
                Some(vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    value: Expr::ArrayLit {
                        elements: vec![],
                        span: test_span(),
                    },
                    span: test_span(),
                }]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(
        check_function(&func).is_ok(),
        "All 4 multiway branches reassigning variable restores ownership"
    );
}

#[test]
pub(crate) fn test_adv_multiway_branch_three_reassign_one_misses_rejected() {
    let func = build_fn(
        "adv_multiway_one_misses",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "sink".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_if_elif(
                Expr::BoolLit {
                    value: false,
                    span: test_span(),
                },
                vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    value: Expr::ArrayLit {
                        elements: vec![],
                        span: test_span(),
                    },
                    span: test_span(),
                }],
                vec![
                    (
                        Expr::BoolLit {
                            value: false,
                            span: test_span(),
                        },
                        vec![Stmt::Assignment {
                            target: Box::new(Expr::Ident {
                                name: "v".into(),
                                span: test_span(),
                            }),
                            value: Expr::ArrayLit {
                                elements: vec![],
                                span: test_span(),
                            },
                            span: test_span(),
                        }],
                    ),
                    (
                        Expr::BoolLit {
                            value: true,
                            span: test_span(),
                        },
                        vec![], // Misses reassignment!
                    ),
                ],
                Some(vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    value: Expr::ArrayLit {
                        elements: vec![],
                        span: test_span(),
                    },
                    span: test_span(),
                }]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Missing reassignment on 1 of 4 branches must reject use at join"
    );
}

#[test]
pub(crate) fn test_adv_nested_branches_inner_move_propagates_to_outer_join() {
    let func = build_fn(
        "adv_nested_inner_move",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_if(
                Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                vec![make_if(
                    Expr::BoolLit {
                        value: false,
                        span: test_span(),
                    },
                    vec![],
                    Some(vec![Stmt::VarDecl {
                        name: "sink".into(),
                        ty: Some(HrType::Array(Box::new(HrType::Int))),
                        value: Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    }]),
                )],
                Some(vec![]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Inner nested branch move must propagate to outer join point"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
pub(crate) fn test_adv_nested_branches_all_leaves_reassign_accepted() {
    let func = build_fn(
        "adv_nested_all_leaves_reassign",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "sink".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_if(
                Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                vec![make_if(
                    Expr::BoolLit {
                        value: true,
                        span: test_span(),
                    },
                    vec![Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        value: Expr::ArrayLit {
                            elements: vec![],
                            span: test_span(),
                        },
                        span: test_span(),
                    }],
                    Some(vec![Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        value: Expr::ArrayLit {
                            elements: vec![],
                            span: test_span(),
                        },
                        span: test_span(),
                    }]),
                )],
                Some(vec![make_if(
                    Expr::BoolLit {
                        value: false,
                        span: test_span(),
                    },
                    vec![Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        value: Expr::ArrayLit {
                            elements: vec![],
                            span: test_span(),
                        },
                        span: test_span(),
                    }],
                    Some(vec![Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        value: Expr::ArrayLit {
                            elements: vec![],
                            span: test_span(),
                        },
                        span: test_span(),
                    }]),
                )]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(
        check_function(&func).is_ok(),
        "Reassignment on all 4 nested leaf branches restores ownership"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// SUITE 2: ADVERSARIAL LOOP BACK-EDGE INVARIANTS & RE-INITIALIZATION
// ═════════════════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_adv_loop_move_without_reinit_rejected() {
    let func = build_fn(
        "adv_loop_move_no_reinit",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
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
                    name: "sink".into(),
                    ty: Some(HrType::Array(Box::new(HrType::Int))),
                    value: Expr::Ident {
                        name: "v".into(),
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
        "Moving a variable in a loop without reinit must fail on loop back-edge"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
pub(crate) fn test_adv_loop_move_and_reinit_before_backedge_accepted() {
    let func = build_fn(
        "adv_loop_move_and_reinit",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::While {
                condition: Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                body: vec![
                    Stmt::VarDecl {
                        name: "sink".into(),
                        ty: Some(HrType::Array(Box::new(HrType::Int))),
                        value: Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        value: Expr::ArrayLit {
                            elements: vec![],
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                ],
                span: test_span(),
            },
        ],
    );

    assert!(
        check_function(&func).is_ok(),
        "Moving and reassigning in loop body before back-edge is valid"
    );
}

#[test]
pub(crate) fn test_adv_loop_conditional_move_inside_loop_rejected() {
    let func = build_fn(
        "adv_loop_conditional_move",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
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
                    make_if(
                        Expr::BoolLit {
                            value: true,
                            span: test_span(),
                        },
                        vec![Stmt::VarDecl {
                            name: "sink".into(),
                            ty: Some(HrType::Array(Box::new(HrType::Int))),
                            value: Expr::Ident {
                                name: "v".into(),
                                span: test_span(),
                            },
                            is_mutable: false,
                            span: test_span(),
                        }],
                        None,
                    ),
                    Stmt::Print {
                        expr: Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                ],
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Conditional move inside loop must trigger use-after-move"
    );
}

#[test]
pub(crate) fn test_adv_loop_reinit_only_in_then_rejected_on_backedge() {
    let func = build_fn(
        "adv_loop_reinit_then_only",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::While {
                condition: Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                body: vec![
                    Stmt::VarDecl {
                        name: "sink".into(),
                        ty: Some(HrType::Array(Box::new(HrType::Int))),
                        value: Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    make_if(
                        Expr::BoolLit {
                            value: true,
                            span: test_span(),
                        },
                        vec![Stmt::Assignment {
                            target: Box::new(Expr::Ident {
                                name: "v".into(),
                                span: test_span(),
                            }),
                            value: Expr::ArrayLit {
                                elements: vec![],
                                span: test_span(),
                            },
                            span: test_span(),
                        }],
                        Some(vec![]), // else branch does NOT reassign!
                    ),
                ],
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Reassigning only in then branch leaves back-edge moved and must be rejected"
    );
}

#[path = "submodules/challenger_m1_2_adversarial_tests_p2.rs"]
mod challenger_m1_2_adversarial_tests_p2;
#[path = "submodules/challenger_m1_2_adversarial_tests_p3.rs"]
mod challenger_m1_2_adversarial_tests_p3;
#[path = "submodules/challenger_m1_2_adversarial_tests_p4.rs"]
mod challenger_m1_2_adversarial_tests_p4;
