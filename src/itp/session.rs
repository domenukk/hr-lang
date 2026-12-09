//! Interactive Proof Session Manager.
//!
//! Maintains interactive goal stack, tactic history, and constructive bottom-up
//! sequent proof certificate generation.

use alloc::{
    collections::VecDeque,
    format,
    string::{String, ToString},
    vec::Vec,
};

use super::{
    ast::Prop,
    goal::Goal,
    kernel::{InferenceRule, ProofCertificate},
    tactic::{apply_tactic, Tactic, TacticResult},
};

#[derive(Debug, Clone)]
struct GoalDerivation {
    goal: Goal,
    tactic: Tactic,
    child_ids: Vec<usize>,
}

/// An interactive proof session for a theorem.
#[derive(Debug, Clone)]
pub struct ProofSession {
    pub theorem_name: String,
    pub statement: Prop,
    pub open_goals: VecDeque<Goal>,
    pub completed_goals: Vec<Goal>,
    pub history: Vec<(usize, Tactic, String)>,
    pub certificate: ProofCertificate,
    root_hypotheses: Option<Vec<Prop>>,
    derivations: Vec<GoalDerivation>,
    next_goal_id: usize,
}

impl ProofSession {
    /// Start a new interactive proof session for a theorem.
    pub fn new(theorem_name: impl Into<String>, statement: Prop) -> Self {
        let name = theorem_name.into();
        let root_goal = Goal::new(1, &name, statement.clone());
        let certificate = ProofCertificate::new(&name, statement.clone());
        Self {
            theorem_name: name,
            statement,
            open_goals: VecDeque::from([root_goal]),
            completed_goals: Vec::new(),
            history: Vec::new(),
            certificate,
            root_hypotheses: None,
            derivations: Vec::new(),
            next_goal_id: 2,
        }
    }

    /// Check if all proof obligations have been discharged.
    pub fn is_proved(&self) -> bool {
        self.open_goals.is_empty()
    }

    /// Return the currently active goal (top of stack).
    pub fn current_goal(&self) -> Option<&Goal> {
        self.open_goals.front()
    }

    /// Apply an interactive tactic to the current goal.
    pub fn step(&mut self, tactic: Tactic) -> Result<String, String> {
        let Some(current) = self.open_goals.pop_front() else {
            return Err("No open goals remaining: proof is already completed (Q.E.D.)".to_string());
        };
        let goal_id = current.id;
        if self.derivations.is_empty() && self.root_hypotheses.is_none() {
            self.root_hypotheses =
                Some(current.hypotheses.iter().map(|h| h.prop.clone()).collect());
        }

        let mut next_id = self.next_goal_id;
        match apply_tactic(&current, &tactic, &mut next_id) {
            Ok(TacticResult {
                mut subgoals,
                message,
            }) => {
                // Ensure every single-subgoal transformation receives a fresh distinct Goal ID
                // so the derivation tree maps each goal ID uniquely.
                for sg in &mut subgoals {
                    if sg.id == current.id {
                        sg.id = next_id;
                        next_id += 1;
                    }
                }
                self.next_goal_id = next_id;

                let child_ids: Vec<usize> = subgoals.iter().map(|sg| sg.id).collect();
                self.derivations.push(GoalDerivation {
                    goal: current.clone(),
                    tactic: tactic.clone(),
                    child_ids,
                });

                if subgoals.is_empty() {
                    self.completed_goals.push(current);
                } else {
                    for sg in subgoals.into_iter().rev() {
                        self.open_goals.push_front(sg);
                    }
                }

                self.history.push((goal_id, tactic, message.clone()));
                Ok(message)
            }
            Err(e) => {
                self.open_goals.push_front(current);
                Err(e)
            }
        }
    }

    /// Formats the interactive session view for REPL or verification diagnostics.
    pub fn render_state(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "Theorem '{}'\nStatement: {}\nStatus: {}\n",
            self.theorem_name,
            self.statement,
            if self.is_proved() {
                "PROVED (Q.E.D.)"
            } else {
                "IN PROGRESS"
            }
        ));
        out.push_str(&format!("Open Goals: {}\n", self.open_goals.len()));
        if let Some(goal) = self.current_goal() {
            out.push_str(&goal.render());
        }
        out
    }

    /// Complete and constructively certify the proof session via the logical kernel.
    pub fn qed(self) -> Result<ProofCertificate, String> {
        if !self.is_proved() {
            return Err(format!(
                "Cannot Q.E.D.: {} goal(s) remain open in theorem '{}'",
                self.open_goals.len(),
                self.theorem_name
            ));
        }

        let root_hyps = match self.root_hypotheses {
            Some(hyps) => hyps,
            None => Vec::with_capacity(0),
        };
        let mut cert = ProofCertificate::with_hypotheses(
            &self.theorem_name,
            root_hyps,
            self.statement.clone(),
        );
        emit_goal_derivation(&self.derivations, 1, &mut cert)?;
        cert.verify_certificate()?;
        Ok(cert)
    }
}

fn emit_goal_derivation(
    derivations: &[GoalDerivation],
    goal_id: usize,
    cert: &mut ProofCertificate,
) -> Result<usize, String> {
    let drv = derivations
        .iter()
        .find(|d| d.goal.id == goal_id)
        .ok_or_else(|| format!("Missing derivation record for goal #{goal_id}"))?;

    let ctx: Vec<Prop> = drv.goal.hypotheses.iter().map(|h| h.prop.clone()).collect();
    let target = drv.goal.target.clone();

    match &drv.tactic {
        Tactic::Exact(name) => Ok(cert.add_step_in_context(
            InferenceRule::Hypothesis(name.clone()),
            Vec::new(),
            ctx,
            target,
        )),

        Tactic::Assumption => Ok(cert.add_step_in_context(
            InferenceRule::Hypothesis("assumption".to_string()),
            Vec::new(),
            ctx,
            target,
        )),

        Tactic::Reflexivity => {
            Ok(cert.add_step_in_context(InferenceRule::Refl, Vec::new(), ctx, target))
        }

        Tactic::Contradiction => {
            if drv.goal.hypotheses.iter().any(|h| h.prop == Prop::False) {
                let f_id = cert.add_step_in_context(
                    InferenceRule::Hypothesis("false".to_string()),
                    Vec::new(),
                    ctx.clone(),
                    Prop::False,
                );
                return Ok(cert.add_step_in_context(
                    InferenceRule::ExFalso,
                    alloc::vec![f_id],
                    ctx,
                    target,
                ));
            }
            for h1 in &drv.goal.hypotheses {
                if let Prop::Not(inner) = &h1.prop {
                    if let Some(h2) = drv.goal.hypotheses.iter().find(|h| h.prop == **inner) {
                        let p_id = cert.add_step_in_context(
                            InferenceRule::Hypothesis(h2.name.clone()),
                            Vec::new(),
                            ctx.clone(),
                            h2.prop.clone(),
                        );
                        let np_id = cert.add_step_in_context(
                            InferenceRule::Hypothesis(h1.name.clone()),
                            Vec::new(),
                            ctx.clone(),
                            h1.prop.clone(),
                        );
                        return Ok(cert.add_step_in_context(
                            InferenceRule::ExFalso,
                            alloc::vec![p_id, np_id],
                            ctx,
                            target,
                        ));
                    }
                }
            }
            Err("Contradiction derivation missing contradictory hypotheses".to_string())
        }

        Tactic::Intro(opt_name) => {
            let sub_id = emit_goal_derivation(derivations, drv.child_ids[0], cert)?;
            match &target {
                Prop::Implies(_, _) => Ok(cert.add_step_in_context(
                    InferenceRule::IntroImpl,
                    alloc::vec![sub_id],
                    ctx,
                    target,
                )),
                Prop::Forall(var_name, _, _) => {
                    let eigen = opt_name.clone().unwrap_or_else(|| var_name.clone());
                    Ok(cert.add_step_in_context(
                        InferenceRule::ForallIntro(eigen),
                        alloc::vec![sub_id],
                        ctx,
                        target,
                    ))
                }
                _ => Err("Invalid target for Intro derivation".to_string()),
            }
        }

        Tactic::Symmetry => {
            let sub_id = emit_goal_derivation(derivations, drv.child_ids[0], cert)?;
            Ok(cert.add_step_in_context(InferenceRule::Symm, alloc::vec![sub_id], ctx, target))
        }

        Tactic::Transitivity(mid) => {
            let s1 = emit_goal_derivation(derivations, drv.child_ids[0], cert)?;
            let s2 = emit_goal_derivation(derivations, drv.child_ids[1], cert)?;
            let rule = if matches!(target, Prop::Eq(_, _)) {
                InferenceRule::Trans(mid.clone())
            } else {
                InferenceRule::OrderTrans
            };
            Ok(cert.add_step_in_context(rule, alloc::vec![s1, s2], ctx, target))
        }

        Tactic::Split => {
            let s1 = emit_goal_derivation(derivations, drv.child_ids[0], cert)?;
            let s2 = emit_goal_derivation(derivations, drv.child_ids[1], cert)?;
            Ok(cert.add_step_in_context(InferenceRule::AndIntro, alloc::vec![s1, s2], ctx, target))
        }

        Tactic::Left => {
            let sub_id = emit_goal_derivation(derivations, drv.child_ids[0], cert)?;
            Ok(cert.add_step_in_context(
                InferenceRule::OrIntroLeft,
                alloc::vec![sub_id],
                ctx,
                target,
            ))
        }

        Tactic::Right => {
            let sub_id = emit_goal_derivation(derivations, drv.child_ids[0], cert)?;
            Ok(cert.add_step_in_context(
                InferenceRule::OrIntroRight,
                alloc::vec![sub_id],
                ctx,
                target,
            ))
        }

        Tactic::Apply(hyp_name) => {
            if drv.child_ids.is_empty() {
                return Ok(cert.add_step_in_context(
                    InferenceRule::Hypothesis(hyp_name.clone()),
                    Vec::new(),
                    ctx,
                    target,
                ));
            }
            let sub_id = emit_goal_derivation(derivations, drv.child_ids[0], cert)?;
            let imp_prop = drv
                .goal
                .get_hypothesis(hyp_name)
                .ok_or_else(|| format!("Hypothesis '{hyp_name}' missing during certification"))?
                .clone();
            let imp_id = cert.add_step_in_context(
                InferenceRule::Hypothesis(hyp_name.clone()),
                Vec::new(),
                ctx.clone(),
                imp_prop,
            );
            Ok(cert.add_step_in_context(
                InferenceRule::ModusPonens,
                alloc::vec![imp_id, sub_id],
                ctx,
                target,
            ))
        }

        Tactic::Rewrite(hyp_name, _) => {
            let sub_id = emit_goal_derivation(derivations, drv.child_ids[0], cert)?;
            let eq_prop = drv
                .goal
                .get_hypothesis(hyp_name)
                .ok_or_else(|| format!("Hypothesis '{hyp_name}' missing during rewrite cert"))?
                .clone();
            let eq_id = cert.add_step_in_context(
                InferenceRule::Hypothesis(hyp_name.clone()),
                Vec::new(),
                ctx.clone(),
                eq_prop,
            );
            Ok(cert.add_step_in_context(
                InferenceRule::Subst(hyp_name.clone()),
                alloc::vec![eq_id, sub_id],
                ctx,
                target,
            ))
        }

        Tactic::Cases(hyp_name) => {
            if drv.child_ids.len() == 2 {
                let s1 = emit_goal_derivation(derivations, drv.child_ids[0], cert)?;
                let s2 = emit_goal_derivation(derivations, drv.child_ids[1], cert)?;
                let or_prop = drv
                    .goal
                    .get_hypothesis(hyp_name)
                    .ok_or_else(|| format!("Disjunction '{hyp_name}' missing during cases cert"))?
                    .clone();
                let or_id = cert.add_step_in_context(
                    InferenceRule::Hypothesis(hyp_name.clone()),
                    Vec::new(),
                    ctx.clone(),
                    or_prop,
                );
                Ok(cert.add_step_in_context(
                    InferenceRule::OrElim,
                    alloc::vec![or_id, s1, s2],
                    ctx,
                    target,
                ))
            } else {
                emit_goal_derivation(derivations, drv.child_ids[0], cert)
            }
        }

        Tactic::Simp(_) => {
            if drv.child_ids.is_empty() {
                let t_id = cert.add_step_in_context(
                    InferenceRule::Refl,
                    Vec::new(),
                    ctx.clone(),
                    Prop::True,
                );
                Ok(cert.add_step_in_context(
                    InferenceRule::Unfold("simp".to_string()),
                    alloc::vec![t_id],
                    ctx,
                    target,
                ))
            } else {
                let sub_id = emit_goal_derivation(derivations, drv.child_ids[0], cert)?;
                Ok(cert.add_step_in_context(
                    InferenceRule::Unfold("simp".to_string()),
                    alloc::vec![sub_id],
                    ctx,
                    target,
                ))
            }
        }

        Tactic::Unfold(pred_name) => {
            let sub_id = emit_goal_derivation(derivations, drv.child_ids[0], cert)?;
            Ok(cert.add_step_in_context(
                InferenceRule::Unfold(pred_name.clone()),
                alloc::vec![sub_id],
                ctx,
                target,
            ))
        }
    }
}
