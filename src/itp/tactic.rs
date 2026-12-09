//! Interactive Tactics Engine for Goal-Directed Proof Construction.

use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec::Vec,
};

use super::{
    ast::{Prop, Term},
    goal::Goal,
};

/// Direction of an equality rewrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewriteDir {
    LeftToRight,
    RightToLeft,
}

/// Interactive tactics executed during proof construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tactic {
    /// `intro [name]`: introduce antecedent or universal variable
    Intro(Option<String>),
    /// `apply <hyp_or_lemma>`: backward reasoning via implication
    Apply(String),
    /// `exact <hyp_name>`: solve goal with exact hypothesis
    Exact(String),
    /// `assumption`: solve goal by finding matching hypothesis
    Assumption,
    /// `refl`: solve reflexivity of equality or order
    Reflexivity,
    /// `symm`: flip equality conclusion
    Symmetry,
    /// `trans <mid>`: split equality via intermediate term
    Transitivity(Term),
    /// `split`: split conjunction into subgoals
    Split,
    /// `left`: choose left disjunct
    Left,
    /// `right`: choose right disjunct
    Right,
    /// `cases <hyp>`: case analysis on disjunction or predicate
    Cases(String),
    /// `rw <hyp> [dir]`: rewrite using equality hypothesis
    Rewrite(String, RewriteDir),
    /// `simp`: algebraic and propositional simplification
    Simp(Vec<String>),
    /// `contradiction`: close goal if context is contradictory
    Contradiction,
    /// `unfold <def>`: expand predicate definition
    Unfold(String),
}

/// Result of applying an interactive tactic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TacticResult {
    /// New subgoals replacing the current goal. If empty, the goal was solved!
    pub subgoals: Vec<Goal>,
    /// Informational message from tactic application.
    pub message: String,
}

/// Applies a tactic to an active goal.
pub fn apply_tactic(
    goal: &Goal,
    tactic: &Tactic,
    next_goal_id: &mut usize,
) -> Result<TacticResult, String> {
    match tactic {
        Tactic::Intro(opt_name) => match &goal.target {
            Prop::Implies(ante, cons) => {
                let mut new_goal = goal.clone();
                let name = opt_name
                    .clone()
                    .unwrap_or_else(|| format!("h{}", goal.hypotheses.len()));
                new_goal.add_hypothesis(name, *ante.clone());
                new_goal.target = *cons.clone();
                Ok(TacticResult {
                    subgoals: alloc::vec![new_goal],
                    message: "Introduced implication hypothesis".to_string(),
                })
            }
            Prop::Forall(var_name, _, body) => {
                let actual_name = opt_name.clone().unwrap_or_else(|| var_name.clone());
                if let Some(escaping_hyp) = goal
                    .hypotheses
                    .iter()
                    .find(|h| h.prop.free_vars().contains(&actual_name))
                {
                    return Err(format!(
                        "Intro eigenvariable '{actual_name}' is already free in hypothesis '{}': {}",
                        escaping_hyp.name, escaping_hyp.prop
                    ));
                }
                if actual_name != *var_name && body.free_vars().contains(&actual_name) {
                    return Err(format!(
                        "Intro eigenvariable '{actual_name}' already occurs free in forall body {body}"
                    ));
                }
                let mut new_goal = goal.clone();
                new_goal.target = body.substitute(var_name, &Term::var(&actual_name));
                Ok(TacticResult {
                    subgoals: alloc::vec![new_goal],
                    message: format!("Introduced universal variable '{actual_name}'"),
                })
            }
            _ => Err(format!(
                "Intro tactic only applies to implications (P => Q) or forall, got {}",
                goal.target
            )),
        },

        Tactic::Exact(name) => {
            let hyp = goal
                .get_hypothesis(name)
                .ok_or_else(|| format!("Hypothesis '{name}' not found in current goal context"))?;
            if hyp == &goal.target {
                Ok(TacticResult {
                    subgoals: Vec::new(),
                    message: format!("Goal solved by exact hypothesis '{name}'"),
                })
            } else {
                Err(format!(
                    "Hypothesis '{name}' has type {hyp}, but target is {}",
                    goal.target
                ))
            }
        }

        Tactic::Assumption => {
            if let Some(hname) = goal.find_exact_match(&goal.target) {
                Ok(TacticResult {
                    subgoals: Vec::new(),
                    message: format!("Goal solved by assumption '{hname}'"),
                })
            } else {
                Err(format!(
                    "No hypothesis in context exactly matches target {}",
                    goal.target
                ))
            }
        }

        Tactic::Reflexivity => match &goal.target {
            Prop::Eq(lhs, rhs) if lhs == rhs => Ok(TacticResult {
                subgoals: Vec::new(),
                message: "Goal solved by equality reflexivity".to_string(),
            }),
            Prop::Le(lhs, rhs) | Prop::Ge(lhs, rhs) if lhs == rhs => Ok(TacticResult {
                subgoals: Vec::new(),
                message: "Goal solved by order reflexivity".to_string(),
            }),
            _ => Err(format!(
                "Reflexivity only applies to t = t or t <= t, got {}",
                goal.target
            )),
        },

        Tactic::Symmetry => match &goal.target {
            Prop::Eq(lhs, rhs) => {
                let mut new_goal = goal.clone();
                new_goal.target = Prop::Eq(rhs.clone(), lhs.clone());
                Ok(TacticResult {
                    subgoals: alloc::vec![new_goal],
                    message: "Flipped equality conclusion via symmetry".to_string(),
                })
            }
            _ => Err("Symmetry tactic requires equality target".to_string()),
        },

        Tactic::Transitivity(mid_term) => match &goal.target {
            Prop::Eq(lhs, rhs) => {
                let mut g1 = goal.clone();
                g1.id = *next_goal_id;
                *next_goal_id += 1;
                g1.target = Prop::Eq(lhs.clone(), mid_term.clone());

                let mut g2 = goal.clone();
                g2.id = *next_goal_id;
                *next_goal_id += 1;
                g2.target = Prop::Eq(mid_term.clone(), rhs.clone());

                Ok(TacticResult {
                    subgoals: alloc::vec![g1, g2],
                    message: format!("Split equality transitivity via {mid_term}"),
                })
            }
            Prop::Le(lhs, rhs) => {
                let mut g1 = goal.clone();
                g1.id = *next_goal_id;
                *next_goal_id += 1;
                g1.target = Prop::Le(lhs.clone(), mid_term.clone());

                let mut g2 = goal.clone();
                g2.id = *next_goal_id;
                *next_goal_id += 1;
                g2.target = Prop::Le(mid_term.clone(), rhs.clone());

                Ok(TacticResult {
                    subgoals: alloc::vec![g1, g2],
                    message: format!("Split inequality transitivity via {mid_term}"),
                })
            }
            _ => Err("Transitivity requires equality or inequality target".to_string()),
        },

        Tactic::Split => match &goal.target {
            Prop::And(p1, p2) => {
                let mut g1 = goal.clone();
                g1.id = *next_goal_id;
                *next_goal_id += 1;
                g1.name = format!("{}.left", goal.name);
                g1.target = *p1.clone();

                let mut g2 = goal.clone();
                g2.id = *next_goal_id;
                *next_goal_id += 1;
                g2.name = format!("{}.right", goal.name);
                g2.target = *p2.clone();

                Ok(TacticResult {
                    subgoals: alloc::vec![g1, g2],
                    message: "Split conjunction into two independent subgoals".to_string(),
                })
            }
            Prop::Iff(p1, p2) => {
                let mut g1 = goal.clone();
                g1.id = *next_goal_id;
                *next_goal_id += 1;
                g1.target = Prop::Implies(p1.clone(), p2.clone());

                let mut g2 = goal.clone();
                g2.id = *next_goal_id;
                *next_goal_id += 1;
                g2.target = Prop::Implies(p2.clone(), p1.clone());

                Ok(TacticResult {
                    subgoals: alloc::vec![g1, g2],
                    message: "Split bi-implication into forward and backward implications"
                        .to_string(),
                })
            }
            _ => Err(format!(
                "Split tactic applies to conjunction (P /\\ Q) or (P <=> Q), got {}",
                goal.target
            )),
        },

        Tactic::Left => match &goal.target {
            Prop::Or(p1, _) => {
                let mut new_goal = goal.clone();
                new_goal.target = *p1.clone();
                Ok(TacticResult {
                    subgoals: alloc::vec![new_goal],
                    message: "Reduced disjunction to left disjunct".to_string(),
                })
            }
            _ => Err("Left tactic requires disjunction target (P \\/ Q)".to_string()),
        },

        Tactic::Right => match &goal.target {
            Prop::Or(_, p2) => {
                let mut new_goal = goal.clone();
                new_goal.target = *p2.clone();
                Ok(TacticResult {
                    subgoals: alloc::vec![new_goal],
                    message: "Reduced disjunction to right disjunct".to_string(),
                })
            }
            _ => Err("Right tactic requires disjunction target (P \\/ Q)".to_string()),
        },

        Tactic::Apply(hyp_name) => {
            let hyp = goal
                .get_hypothesis(hyp_name)
                .ok_or_else(|| format!("Hypothesis '{hyp_name}' not found"))?;
            match hyp {
                Prop::Implies(ante, cons) => {
                    if **cons == goal.target {
                        let mut new_goal = goal.clone();
                        new_goal.target = *ante.clone();
                        Ok(TacticResult {
                            subgoals: alloc::vec![new_goal],
                            message: format!(
                                "Applied implication '{hyp_name}', new obligation is antecedent"
                            ),
                        })
                    } else {
                        Err(format!(
                            "Consequent of '{hyp_name}' ({cons}) does not match target ({})",
                            goal.target
                        ))
                    }
                }
                other => {
                    if other == &goal.target {
                        Ok(TacticResult {
                            subgoals: Vec::new(),
                            message: format!("Applied hypothesis '{hyp_name}', goal solved"),
                        })
                    } else {
                        Err(format!(
                            "Cannot apply non-implication hypothesis '{hyp_name}': {other}"
                        ))
                    }
                }
            }
        }

        Tactic::Rewrite(hyp_name, dir) => {
            let hyp = goal
                .get_hypothesis(hyp_name)
                .ok_or_else(|| format!("Hypothesis '{hyp_name}' not found"))?;
            match hyp {
                Prop::Eq(lhs, rhs) => {
                    let (from, to) = match dir {
                        RewriteDir::LeftToRight => (lhs, rhs),
                        RewriteDir::RightToLeft => (rhs, lhs),
                    };
                    let rewritten = rewrite_prop(&goal.target, from, to);
                    if rewritten == goal.target {
                        return Err(format!("Term {from} not found in target for rewrite"));
                    }
                    let mut new_goal = goal.clone();
                    new_goal.target = rewritten;
                    Ok(TacticResult {
                        subgoals: alloc::vec![new_goal],
                        message: format!("Rewrote {from} -> {to} via '{hyp_name}'"),
                    })
                }
                _ => Err(format!(
                    "Hypothesis '{hyp_name}' must be an equality for rewrite"
                )),
            }
        }

        Tactic::Cases(hyp_name) => {
            let hyp = goal
                .get_hypothesis(hyp_name)
                .ok_or_else(|| format!("Hypothesis '{hyp_name}' not found"))?;
            match hyp {
                Prop::Or(p1, p2) => {
                    let mut g1 = goal.clone();
                    g1.id = *next_goal_id;
                    *next_goal_id += 1;
                    g1.name = format!("{}.case1", goal.name);
                    g1.add_hypothesis(format!("{hyp_name}_left"), *p1.clone());

                    let mut g2 = goal.clone();
                    g2.id = *next_goal_id;
                    *next_goal_id += 1;
                    g2.name = format!("{}.case2", goal.name);
                    g2.add_hypothesis(format!("{hyp_name}_right"), *p2.clone());

                    Ok(TacticResult {
                        subgoals: alloc::vec![g1, g2],
                        message: format!("Case split on disjunction '{hyp_name}' into 2 branches"),
                    })
                }
                Prop::And(p1, p2) => {
                    let mut new_goal = goal.clone();
                    new_goal.add_hypothesis(format!("{hyp_name}_1"), *p1.clone());
                    new_goal.add_hypothesis(format!("{hyp_name}_2"), *p2.clone());
                    Ok(TacticResult {
                        subgoals: alloc::vec![new_goal],
                        message: format!("Decomposed conjunction '{hyp_name}' into two hypotheses"),
                    })
                }
                _ => Err(format!(
                    "Cases tactic requires disjunction or conjunction hypothesis, got {hyp}"
                )),
            }
        }

        Tactic::Contradiction => {
            // Check for explicit False in hypotheses
            for h in &goal.hypotheses {
                if h.prop == Prop::False {
                    return Ok(TacticResult {
                        subgoals: Vec::new(),
                        message: format!("Contradiction found: hypothesis '{}' is False", h.name),
                    });
                }
            }
            // Check for P and ~P
            for h1 in &goal.hypotheses {
                if let Prop::Not(neg) = &h1.prop {
                    for h2 in &goal.hypotheses {
                        if h2.prop == **neg {
                            return Ok(TacticResult {
                                subgoals: Vec::new(),
                                message: format!(
                                    "Contradiction found between '{}' and '{}'",
                                    h2.name, h1.name
                                ),
                            });
                        }
                    }
                }
            }
            Err("No contradictory hypotheses found in context".to_string())
        }

        Tactic::Simp(_rules) => {
            // Simplify obvious identities in target and hypotheses
            let simplified = simplify_prop(&goal.target);
            let mut new_goal = goal.clone();
            new_goal.target = simplified;
            let mut to_add = Vec::new();
            for h in &mut new_goal.hypotheses {
                let orig = h.prop.clone();
                let s = simplify_prop(&orig);
                if s != orig {
                    h.prop = s.clone();
                    if let Prop::And(left, right) = s {
                        to_add.push((format!("{}.1", h.name), *left));
                        to_add.push((format!("{}.2", h.name), *right));
                    }
                }
            }
            for (name, prop) in to_add {
                new_goal.add_hypothesis(name, prop);
            }
            if new_goal.target == Prop::True {
                Ok(TacticResult {
                    subgoals: Vec::new(),
                    message: "Simplified target to True, goal solved".to_string(),
                })
            } else {
                Ok(TacticResult {
                    subgoals: alloc::vec![new_goal],
                    message: "Simplified target and hypotheses".to_string(),
                })
            }
        }

        Tactic::Unfold(pred_name) => {
            let unfolded = unfold_predicate(&goal.target, pred_name);
            let mut new_goal = goal.clone();
            new_goal.target = unfolded;
            let mut to_add = Vec::new();
            for h in &mut new_goal.hypotheses {
                let orig = h.prop.clone();
                let unf = unfold_predicate(&orig, pred_name);
                if unf != orig {
                    h.prop = unf.clone();
                    if let Prop::And(left, right) = unf {
                        to_add.push((format!("{}.1", h.name), *left));
                        to_add.push((format!("{}.2", h.name), *right));
                    }
                }
            }
            for (name, prop) in to_add {
                new_goal.add_hypothesis(name, prop);
            }
            Ok(TacticResult {
                subgoals: alloc::vec![new_goal],
                message: format!("Unfolded predicate '{pred_name}'"),
            })
        }
    }
}

/// Helper to rewrite term occurrences inside a proposition.
pub(crate) fn rewrite_prop(prop: &Prop, from: &Term, to: &Term) -> Prop {
    match prop {
        Prop::Eq(lhs, rhs) => Prop::Eq(rewrite_term(lhs, from, to), rewrite_term(rhs, from, to)),
        Prop::Ne(lhs, rhs) => Prop::Ne(rewrite_term(lhs, from, to), rewrite_term(rhs, from, to)),
        Prop::Le(lhs, rhs) => Prop::Le(rewrite_term(lhs, from, to), rewrite_term(rhs, from, to)),
        Prop::Lt(lhs, rhs) => Prop::Lt(rewrite_term(lhs, from, to), rewrite_term(rhs, from, to)),
        Prop::Ge(lhs, rhs) => Prop::Ge(rewrite_term(lhs, from, to), rewrite_term(rhs, from, to)),
        Prop::Gt(lhs, rhs) => Prop::Gt(rewrite_term(lhs, from, to), rewrite_term(rhs, from, to)),
        Prop::And(lhs, rhs) => Prop::And(
            Box::new(rewrite_prop(lhs, from, to)),
            Box::new(rewrite_prop(rhs, from, to)),
        ),
        Prop::Or(lhs, rhs) => Prop::Or(
            Box::new(rewrite_prop(lhs, from, to)),
            Box::new(rewrite_prop(rhs, from, to)),
        ),
        Prop::Not(inner) => Prop::Not(Box::new(rewrite_prop(inner, from, to))),
        Prop::Implies(lhs, rhs) => Prop::Implies(
            Box::new(rewrite_prop(lhs, from, to)),
            Box::new(rewrite_prop(rhs, from, to)),
        ),
        Prop::Iff(lhs, rhs) => Prop::Iff(
            Box::new(rewrite_prop(lhs, from, to)),
            Box::new(rewrite_prop(rhs, from, to)),
        ),
        Prop::Predicate(name, args) => Prop::Predicate(
            name.clone(),
            args.iter().map(|a| rewrite_term(a, from, to)).collect(),
        ),
        other => other.clone(),
    }
}

/// Helper to rewrite occurrences of `from` to `to` in a term.
fn rewrite_term(term: &Term, from: &Term, to: &Term) -> Term {
    if term == from {
        return to.clone();
    }
    match term {
        Term::App(name, args) => Term::App(
            name.clone(),
            args.iter().map(|a| rewrite_term(a, from, to)).collect(),
        ),
        Term::Add(lhs, rhs) => Term::Add(
            Box::new(rewrite_term(lhs, from, to)),
            Box::new(rewrite_term(rhs, from, to)),
        ),
        Term::Sub(lhs, rhs) => Term::Sub(
            Box::new(rewrite_term(lhs, from, to)),
            Box::new(rewrite_term(rhs, from, to)),
        ),
        Term::BitAnd(lhs, rhs) => Term::BitAnd(
            Box::new(rewrite_term(lhs, from, to)),
            Box::new(rewrite_term(rhs, from, to)),
        ),
        _ => term.clone(),
    }
}

/// Helper to simplify boolean and arithmetic identities.
pub(crate) fn simplify_prop(prop: &Prop) -> Prop {
    match prop {
        Prop::Eq(lhs, rhs) if lhs == rhs => Prop::True,
        Prop::Le(lhs, rhs) if lhs == rhs => Prop::True,
        Prop::And(lhs, rhs) => {
            let l_s = simplify_prop(lhs);
            let r_s = simplify_prop(rhs);
            match (l_s, r_s) {
                (Prop::True, r) => r,
                (l, Prop::True) => l,
                (Prop::False, _) | (_, Prop::False) => Prop::False,
                (l, r) => Prop::And(Box::new(l), Box::new(r)),
            }
        }
        Prop::Or(lhs, rhs) => {
            let l_s = simplify_prop(lhs);
            let r_s = simplify_prop(rhs);
            match (l_s, r_s) {
                (Prop::True, _) | (_, Prop::True) => Prop::True,
                (Prop::False, r) => r,
                (l, Prop::False) => l,
                (l, r) => Prop::Or(Box::new(l), Box::new(r)),
            }
        }
        // Sound Boolean-algebra mask law: ((a & b) & mask) = mask <=> ((a & mask) = mask /\ (b & mask) = mask)
        Prop::Eq(Term::BitAnd(inner, mask), rhs) if **mask == *rhs => match inner.as_ref() {
            Term::BitAnd(a, b) => Prop::And(
                Box::new(Prop::Eq(Term::BitAnd(a.clone(), mask.clone()), rhs.clone())),
                Box::new(Prop::Eq(Term::BitAnd(b.clone(), mask.clone()), rhs.clone())),
            ),
            _ => prop.clone(),
        },
        Prop::Implies(lhs, rhs) => {
            let l_s = simplify_prop(lhs);
            let r_s = simplify_prop(rhs);
            match (l_s, r_s) {
                (Prop::False, _) | (_, Prop::True) => Prop::True,
                (Prop::True, r) => r,
                (l, r) => Prop::Implies(Box::new(l), Box::new(r)),
            }
        }
        _ => prop.clone(),
    }
}

/// Unfold domain predicates into their explicit logical formulas.
pub(crate) fn unfold_predicate(prop: &Prop, pred_name: &str) -> Prop {
    match prop {
        Prop::Predicate(name, args) if name == pred_name => {
            match pred_name {
                "InBounds" if args.len() == 3 => {
                    // InBounds(pa, base, limit) <=> (pa >= base /\ pa < limit)
                    Prop::And(
                        Box::new(Prop::Ge(args[0].clone(), args[1].clone())),
                        Box::new(Prop::Lt(args[0].clone(), args[2].clone())),
                    )
                }
                "IsIsolated" if args.len() == 3 => {
                    // IsIsolated(pa, hyp_base, hyp_limit) <=> (pa < hyp_base \/ pa >= hyp_limit)
                    Prop::Or(
                        Box::new(Prop::Lt(args[0].clone(), args[1].clone())),
                        Box::new(Prop::Ge(args[0].clone(), args[2].clone())),
                    )
                }
                "InTableBounds" if args.len() == 2 => {
                    // InTableBounds(lvl, idx) <=> (lvl < 4 /\ idx < 512)
                    Prop::And(
                        Box::new(Prop::Lt(args[0].clone(), Term::val(4))),
                        Box::new(Prop::Lt(args[1].clone(), Term::val(512))),
                    )
                }
                "InvalidateIPA" if args.len() == 1 => Prop::Eq(
                    Term::app("IsMappedShadow", alloc::vec![args[0].clone()]),
                    Term::sym("FALSE"),
                ),
                "IsL1Table" if args.len() == 1 => Prop::And(
                    Box::new(Prop::Eq(
                        Term::app("L0Perm", alloc::vec![args[0].clone()]),
                        Term::sym("S2_AP_RO"),
                    )),
                    Box::new(Prop::predicate(
                        "TrapsOnWrite",
                        alloc::vec![args[0].clone()],
                    )),
                ),
                _ => prop.clone(),
            }
        }
        Prop::And(lhs, rhs) => Prop::And(
            Box::new(unfold_predicate(lhs, pred_name)),
            Box::new(unfold_predicate(rhs, pred_name)),
        ),
        Prop::Or(lhs, rhs) => Prop::Or(
            Box::new(unfold_predicate(lhs, pred_name)),
            Box::new(unfold_predicate(rhs, pred_name)),
        ),
        Prop::Implies(lhs, rhs) => Prop::Implies(
            Box::new(unfold_predicate(lhs, pred_name)),
            Box::new(unfold_predicate(rhs, pred_name)),
        ),
        _ => prop.clone(),
    }
}
