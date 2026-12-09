//! Trusted Logical Kernel and Proof Certification for the Interactive Theorem Prover.
//!
//! Provides sound, constructive natural-deduction sequent verification without external
//! SMT solvers or catch-all rule bypasses. Every step `Γ, Δ |- C` is checked from first
//! principles against its prior premises and discharged assumption scope.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

use super::{
    ast::{Prop, Term},
    tactic::{rewrite_prop, simplify_prop, unfold_predicate},
};

/// Inference rules supported by the trusted kernel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InferenceRule {
    /// Assumption / Hypothesis lookup from root hypotheses or active local context
    Hypothesis(String),
    /// Reflexivity of equality or reflexive order: `t = t`, `t <= t`, `t >= t`, `True`
    Refl,
    /// Symmetry of equality: `a = b |- b = a`
    Symm,
    /// Transitivity of equality: `a = mid, mid = c |- a = c`
    Trans(Term),
    /// Modus Ponens: `P => Q, P |- Q`
    ModusPonens,
    /// Implication Introduction: `(Γ, P |- Q) => (Γ |- P => Q)`
    IntroImpl,
    /// Universal Generalization: `(Γ |- P[x]) => (Γ |- forall v, P[v])` (`x` not free in `Γ`)
    ForallIntro(String),
    /// Universal Instantiation: `forall x, P(x) |- P(t)`
    ForallElim(Term),
    /// Conjunction / Bi-implication Introduction: `P, Q |- P /\ Q`
    AndIntro,
    /// Conjunction Elimination Left: `P /\ Q |- P`
    AndElimLeft,
    /// Conjunction Elimination Right: `P /\ Q |- Q`
    AndElimRight,
    /// Disjunction Introduction Left: `P |- P \/ Q`
    OrIntroLeft,
    /// Disjunction Introduction Right: `Q |- P \/ Q`
    OrIntroRight,
    /// Disjunction Elimination: `(Γ |- P \/ Q), (Γ, P |- R), (Γ, Q |- R) => (Γ |- R)`
    OrElim,
    /// Equality Substitution: `lhs = rhs, P[lhs] |- P[rhs]` (or reverse direction)
    Subst(String),
    /// Principle of Explosion: `False |- P` or `Q, ~Q |- P`
    ExFalso,
    /// Arithmetic / Inequality Transitivity: `a <= b, b <= c |- a <= c`
    OrderTrans,
    /// Definitional Predicate / Algebraic Identity Unfolding
    Unfold(String),
}

/// A certified natural-deduction sequent step `context |- conclusion`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProofStep {
    pub step_id: usize,
    pub rule: InferenceRule,
    pub premises: Vec<usize>,
    pub context: Vec<Prop>,
    pub conclusion: Prop,
}

/// Complete proof certificate containing root theorem hypotheses, target statement,
/// and an ordered DAG of constructively verified steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProofCertificate {
    pub theorem_name: String,
    pub hypotheses: Vec<Prop>,
    pub statement: Prop,
    pub steps: Vec<ProofStep>,
}

impl ProofCertificate {
    pub fn new(theorem_name: impl Into<String>, statement: Prop) -> Self {
        Self {
            theorem_name: theorem_name.into(),
            hypotheses: Vec::new(),
            statement,
            steps: Vec::new(),
        }
    }

    pub fn with_hypotheses(
        theorem_name: impl Into<String>,
        hypotheses: Vec<Prop>,
        statement: Prop,
    ) -> Self {
        Self {
            theorem_name: theorem_name.into(),
            hypotheses,
            statement,
            steps: Vec::new(),
        }
    }

    /// Add a deduction step with an empty local assumption context.
    pub fn add_step(
        &mut self,
        rule: InferenceRule,
        premises: Vec<usize>,
        conclusion: Prop,
    ) -> usize {
        self.add_step_in_context(rule, premises, Vec::new(), conclusion)
    }

    /// Add a deduction step under explicit local assumptions `context`.
    pub fn add_step_in_context(
        &mut self,
        rule: InferenceRule,
        premises: Vec<usize>,
        context: Vec<Prop>,
        conclusion: Prop,
    ) -> usize {
        let step_id = self.steps.len();
        self.steps.push(ProofStep {
            step_id,
            rule,
            premises,
            context,
            conclusion,
        });
        step_id
    }

    /// Verify the entire certificate from first principles using the trusted kernel.
    pub fn verify_certificate(&self) -> Result<(), String> {
        if self.steps.is_empty() {
            return Err("Proof certificate contains zero deduction steps".to_string());
        }

        for (idx, step) in self.steps.iter().enumerate() {
            if step.step_id != idx {
                return Err(format!(
                    "Step index mismatch: expected #{idx}, got #{}",
                    step.step_id
                ));
            }
            for &premise_id in &step.premises {
                if premise_id >= step.step_id {
                    return Err(format!(
                        "Step #{} references non-prior premise #{}",
                        step.step_id, premise_id
                    ));
                }
            }
            self.verify_step(step)?;
        }

        let last = self
            .steps
            .last()
            .ok_or_else(|| "Empty certificate".to_string())?;
        if last.conclusion != self.statement {
            return Err(format!(
                "Certificate conclusion mismatch: expected {}, got {}",
                self.statement, last.conclusion
            ));
        }
        if !context_subsumed(&last.context, &self.hypotheses) {
            return Err(format!(
                "Final step retains undischarged local assumptions outside root hypotheses in '{}'",
                self.theorem_name
            ));
        }

        Ok(())
    }

    fn verify_step(&self, step: &ProofStep) -> Result<(), String> {
        let mut allowed_scope = self.hypotheses.clone();
        allowed_scope.extend(step.context.iter().cloned());

        let check_premise_ctx = |p: &ProofStep| -> Result<(), String> {
            if context_subsumed(&p.context, &allowed_scope) {
                Ok(())
            } else {
                Err(format!(
                    "Step #{} premise #{} uses undischarged assumption outside step context",
                    step.step_id, p.step_id
                ))
            }
        };

        match &step.rule {
            InferenceRule::Hypothesis(name) => {
                if !step.premises.is_empty() {
                    return Err(format!("Hypothesis '{name}' must have 0 premises"));
                }
                if step.conclusion != Prop::True
                    && !prop_in_closure(&step.conclusion, &allowed_scope)
                {
                    return Err(format!(
                        "Unverified hypothesis '{name}': {} is not present in active context",
                        step.conclusion
                    ));
                }
                Ok(())
            }

            InferenceRule::Refl => {
                if !step.premises.is_empty() {
                    return Err("Refl requires 0 premises".to_string());
                }
                match &step.conclusion {
                    Prop::True => Ok(()),
                    Prop::Eq(lhs, rhs) | Prop::Le(lhs, rhs) | Prop::Ge(lhs, rhs) if lhs == rhs => {
                        Ok(())
                    }
                    Prop::Iff(lhs, rhs) if lhs == rhs => Ok(()),
                    _ => Err(format!(
                        "Reflexivity rule invalid for conclusion {}",
                        step.conclusion
                    )),
                }
            }

            InferenceRule::Symm => {
                if step.premises.len() != 1 {
                    return Err("Symm requires 1 equality premise".to_string());
                }
                let p = &self.steps[step.premises[0]];
                check_premise_ctx(p)?;
                match (&p.conclusion, &step.conclusion) {
                    (Prop::Eq(a, b), Prop::Eq(b_out, a_out)) if a == a_out && b == b_out => Ok(()),
                    _ => Err(format!(
                        "Symm mismatch: premise {}, conclusion {}",
                        p.conclusion, step.conclusion
                    )),
                }
            }

            InferenceRule::Trans(mid) => {
                if step.premises.len() != 2 {
                    return Err("Trans requires 2 equality premises".to_string());
                }
                let p1 = &self.steps[step.premises[0]];
                let p2 = &self.steps[step.premises[1]];
                check_premise_ctx(p1)?;
                check_premise_ctx(p2)?;
                match (&p1.conclusion, &p2.conclusion, &step.conclusion) {
                    (Prop::Eq(a, m1), Prop::Eq(m2, c), Prop::Eq(a_out, c_out))
                        if m1 == mid && m2 == mid && a == a_out && c == c_out =>
                    {
                        Ok(())
                    }
                    _ => Err(format!(
                        "Transitivity mismatch via {mid}: {}, {} |- {}",
                        p1.conclusion, p2.conclusion, step.conclusion
                    )),
                }
            }

            InferenceRule::ModusPonens => {
                if step.premises.len() != 2 {
                    return Err("ModusPonens requires implication and antecedent".to_string());
                }
                let p1 = &self.steps[step.premises[0]];
                let p2 = &self.steps[step.premises[1]];
                check_premise_ctx(p1)?;
                check_premise_ctx(p2)?;
                match (&p1.conclusion, &p2.conclusion) {
                    (Prop::Implies(ante, cons), actual) if **ante == *actual => {
                        if **cons == step.conclusion {
                            Ok(())
                        } else {
                            Err("ModusPonens conclusion mismatch".to_string())
                        }
                    }
                    (actual, Prop::Implies(ante, cons)) if *actual == **ante => {
                        if **cons == step.conclusion {
                            Ok(())
                        } else {
                            Err("ModusPonens conclusion mismatch".to_string())
                        }
                    }
                    _ => Err("ModusPonens premise shape mismatch".to_string()),
                }
            }

            InferenceRule::IntroImpl => {
                if step.premises.len() != 1 {
                    return Err("IntroImpl requires 1 subproof premise".to_string());
                }
                let p = &self.steps[step.premises[0]];
                match &step.conclusion {
                    Prop::Implies(ante, cons) => {
                        if p.conclusion != **cons {
                            return Err(format!(
                                "IntroImpl consequent mismatch: expected {cons}, got {}",
                                p.conclusion
                            ));
                        }
                        let mut extended = allowed_scope.clone();
                        extended.push(*ante.clone());
                        if !context_subsumed(&p.context, &extended) {
                            return Err(
                                "IntroImpl premise uses undischarged assumptions beyond antecedent"
                                    .to_string(),
                            );
                        }
                        Ok(())
                    }
                    _ => Err(format!(
                        "IntroImpl conclusion must be an implication, got {}",
                        step.conclusion
                    )),
                }
            }

            InferenceRule::ForallIntro(eigen_var) => {
                if step.premises.len() != 1 {
                    return Err("ForallIntro requires 1 subproof premise".to_string());
                }
                let p = &self.steps[step.premises[0]];
                check_premise_ctx(p)?;
                for hyp in &allowed_scope {
                    if prop_has_free_var(hyp, eigen_var) {
                        return Err(format!(
                            "ForallIntro eigenvariable '{eigen_var}' escapes in active hypothesis {hyp}"
                        ));
                    }
                }
                match &step.conclusion {
                    Prop::Forall(bound_var, _, body) => {
                        if bound_var != eigen_var && body.free_vars().contains(eigen_var) {
                            return Err(format!(
                                "ForallIntro eigenvariable '{eigen_var}' occurs free in target body {body}"
                            ));
                        }
                        let expected = body.substitute(bound_var, &Term::var(eigen_var));
                        if p.conclusion == expected {
                            Ok(())
                        } else {
                            Err(format!(
                                "ForallIntro body mismatch: expected {expected}, got {}",
                                p.conclusion
                            ))
                        }
                    }
                    _ => Err("ForallIntro conclusion must be Forall".to_string()),
                }
            }

            InferenceRule::ForallElim(term) => {
                if step.premises.len() != 1 {
                    return Err("ForallElim requires 1 universal premise".to_string());
                }
                let p = &self.steps[step.premises[0]];
                check_premise_ctx(p)?;
                match &p.conclusion {
                    Prop::Forall(var_name, _, body) => {
                        let specialized = body.substitute(var_name, term);
                        if specialized == step.conclusion {
                            Ok(())
                        } else {
                            Err(format!(
                                "ForallElim instantiation mismatch: expected {specialized}, got {}",
                                step.conclusion
                            ))
                        }
                    }
                    _ => Err("ForallElim premise must be Forall".to_string()),
                }
            }

            InferenceRule::AndIntro => {
                if step.premises.len() != 2 {
                    return Err("AndIntro requires exactly two premises".to_string());
                }
                let p1 = &self.steps[step.premises[0]];
                let p2 = &self.steps[step.premises[1]];
                check_premise_ctx(p1)?;
                check_premise_ctx(p2)?;
                match &step.conclusion {
                    Prop::And(l, r) if **l == p1.conclusion && **r == p2.conclusion => Ok(()),
                    Prop::Iff(l, r)
                        if p1.conclusion == Prop::Implies(l.clone(), r.clone())
                            && p2.conclusion == Prop::Implies(r.clone(), l.clone()) =>
                    {
                        Ok(())
                    }
                    _ => Err(format!(
                        "AndIntro conclusion mismatch for {}, {} => {}",
                        p1.conclusion, p2.conclusion, step.conclusion
                    )),
                }
            }

            InferenceRule::AndElimLeft => {
                if step.premises.len() != 1 {
                    return Err("AndElimLeft requires 1 premise".to_string());
                }
                let p = &self.steps[step.premises[0]];
                check_premise_ctx(p)?;
                match &p.conclusion {
                    Prop::And(left, _) if **left == step.conclusion => Ok(()),
                    _ => Err(format!(
                        "AndElimLeft invalid: premise {} doesn't match {}",
                        p.conclusion, step.conclusion
                    )),
                }
            }

            InferenceRule::AndElimRight => {
                if step.premises.len() != 1 {
                    return Err("AndElimRight requires 1 premise".to_string());
                }
                let p = &self.steps[step.premises[0]];
                check_premise_ctx(p)?;
                match &p.conclusion {
                    Prop::And(_, right) if **right == step.conclusion => Ok(()),
                    _ => Err(format!(
                        "AndElimRight invalid: premise {} doesn't match {}",
                        p.conclusion, step.conclusion
                    )),
                }
            }

            InferenceRule::OrIntroLeft => {
                if step.premises.len() != 1 {
                    return Err("OrIntroLeft requires 1 premise".to_string());
                }
                let p = &self.steps[step.premises[0]];
                check_premise_ctx(p)?;
                match &step.conclusion {
                    Prop::Or(left, _) if **left == p.conclusion => Ok(()),
                    _ => Err(format!(
                        "OrIntroLeft mismatch: premise {}, conclusion {}",
                        p.conclusion, step.conclusion
                    )),
                }
            }

            InferenceRule::OrIntroRight => {
                if step.premises.len() != 1 {
                    return Err("OrIntroRight requires 1 premise".to_string());
                }
                let p = &self.steps[step.premises[0]];
                check_premise_ctx(p)?;
                match &step.conclusion {
                    Prop::Or(_, right) if **right == p.conclusion => Ok(()),
                    _ => Err(format!(
                        "OrIntroRight mismatch: premise {}, conclusion {}",
                        p.conclusion, step.conclusion
                    )),
                }
            }

            InferenceRule::OrElim => {
                if step.premises.len() != 3 {
                    return Err("OrElim requires 3 premises (disjunction + 2 branches)".to_string());
                }
                let p_or = &self.steps[step.premises[0]];
                let p_left = &self.steps[step.premises[1]];
                let p_right = &self.steps[step.premises[2]];
                check_premise_ctx(p_or)?;
                match &p_or.conclusion {
                    Prop::Or(left, right) => {
                        if p_left.conclusion != step.conclusion
                            || p_right.conclusion != step.conclusion
                        {
                            return Err("OrElim branch conclusions must match target".to_string());
                        }
                        let mut left_scope = allowed_scope.clone();
                        left_scope.push(*left.clone());
                        let mut right_scope = allowed_scope;
                        right_scope.push(*right.clone());
                        if !context_subsumed(&p_left.context, &left_scope)
                            || !context_subsumed(&p_right.context, &right_scope)
                        {
                            return Err(
                                "OrElim branch uses undischarged assumptions outside case split"
                                    .to_string(),
                            );
                        }
                        Ok(())
                    }
                    _ => Err("OrElim first premise must be a disjunction".to_string()),
                }
            }

            InferenceRule::Subst(_) => {
                if step.premises.len() != 2 {
                    return Err("Subst requires 2 premises (equality + proposition)".to_string());
                }
                let p1 = &self.steps[step.premises[0]];
                let p2 = &self.steps[step.premises[1]];
                check_premise_ctx(p1)?;
                check_premise_ctx(p2)?;
                let (eq_lhs, eq_rhs, base_prop) = match (&p1.conclusion, &p2.conclusion) {
                    (Prop::Eq(l, r), other) => (l, r, other),
                    (other, Prop::Eq(l, r)) => (l, r, other),
                    _ => return Err("Subst requires at least one equality premise".to_string()),
                };
                let valid = rewrite_prop(base_prop, eq_lhs, eq_rhs) == step.conclusion
                    || rewrite_prop(base_prop, eq_rhs, eq_lhs) == step.conclusion
                    || rewrite_prop(&step.conclusion, eq_lhs, eq_rhs) == *base_prop
                    || rewrite_prop(&step.conclusion, eq_rhs, eq_lhs) == *base_prop;
                if valid {
                    Ok(())
                } else {
                    Err(format!(
                        "Subst invalid for equality ({eq_lhs} = {eq_rhs}) between {base_prop} and {}",
                        step.conclusion
                    ))
                }
            }

            InferenceRule::ExFalso => match step.premises.len() {
                1 => {
                    let p = &self.steps[step.premises[0]];
                    check_premise_ctx(p)?;
                    if p.conclusion == Prop::False {
                        Ok(())
                    } else {
                        Err(format!(
                            "Single-premise ExFalso requires False, got {}",
                            p.conclusion
                        ))
                    }
                }
                2 => {
                    let p1 = &self.steps[step.premises[0]];
                    let p2 = &self.steps[step.premises[1]];
                    check_premise_ctx(p1)?;
                    check_premise_ctx(p2)?;
                    let contradicts = matches!(&p1.conclusion, Prop::Not(inner) if **inner == p2.conclusion)
                        || matches!(&p2.conclusion, Prop::Not(inner) if **inner == p1.conclusion);
                    if contradicts {
                        Ok(())
                    } else {
                        Err("Two-premise ExFalso requires contradictory P and ~P".to_string())
                    }
                }
                _ => Err("ExFalso requires 1 (False) or 2 (P, ~P) premises".to_string()),
            },

            InferenceRule::OrderTrans => {
                if step.premises.len() != 2 {
                    return Err("OrderTrans requires two inequality premises".to_string());
                }
                let p1 = &self.steps[step.premises[0]];
                let p2 = &self.steps[step.premises[1]];
                check_premise_ctx(p1)?;
                check_premise_ctx(p2)?;
                match (&p1.conclusion, &p2.conclusion, &step.conclusion) {
                    (Prop::Le(a, b1), Prop::Le(b2, c), Prop::Le(a_out, c_out))
                    | (Prop::Lt(a, b1), Prop::Le(b2, c), Prop::Lt(a_out, c_out))
                    | (Prop::Le(a, b1), Prop::Lt(b2, c), Prop::Lt(a_out, c_out))
                        if b1 == b2 && a == a_out && c == c_out =>
                    {
                        Ok(())
                    }
                    _ => Err(format!(
                        "OrderTrans failed for premises {}, {} => {}",
                        p1.conclusion, p2.conclusion, step.conclusion
                    )),
                }
            }

            InferenceRule::Unfold(def_name) => {
                if step.premises.len() != 1 {
                    return Err("Unfold requires 1 premise".to_string());
                }
                let p = &self.steps[step.premises[0]];
                if def_name == "simp" {
                    let mut unfolded_scope = allowed_scope.clone();
                    for h in &allowed_scope {
                        unfolded_scope.push(simplify_prop(h));
                    }
                    if !context_subsumed(&p.context, &unfolded_scope) {
                        return Err(
                            "Simp step introduces unverified context assumption".to_string()
                        );
                    }
                    if simplify_prop(&step.conclusion) == simplify_prop(&p.conclusion) {
                        Ok(())
                    } else {
                        Err(format!(
                            "Simp conclusion mismatch: {} vs {}",
                            p.conclusion, step.conclusion
                        ))
                    }
                } else {
                    let mut unfolded_scope = allowed_scope.clone();
                    for h in &allowed_scope {
                        unfolded_scope.push(unfold_predicate(h, def_name));
                    }
                    if !context_subsumed(&p.context, &unfolded_scope) {
                        return Err(format!(
                            "Unfold('{def_name}') introduces unverified context assumption"
                        ));
                    }
                    if unfold_predicate(&step.conclusion, def_name)
                        == unfold_predicate(&p.conclusion, def_name)
                    {
                        Ok(())
                    } else {
                        Err(format!(
                            "Unfold('{def_name}') conclusion mismatch: {} vs {}",
                            p.conclusion, step.conclusion
                        ))
                    }
                }
            }
        }
    }
}

fn expand_conjunctions(props: &[Prop], out: &mut Vec<Prop>) {
    for p in props {
        expand_single_prop(p, out);
    }
}

fn expand_single_prop(prop: &Prop, out: &mut Vec<Prop>) {
    if !out.contains(prop) {
        out.push(prop.clone());
    }
    if let Prop::And(left, right) = prop {
        expand_single_prop(left, out);
        expand_single_prop(right, out);
    }
}

fn prop_in_closure(target: &Prop, base: &[Prop]) -> bool {
    let mut closure = Vec::new();
    expand_conjunctions(base, &mut closure);
    closure.contains(target)
}

fn context_subsumed(sub_ctx: &[Prop], allowed_base: &[Prop]) -> bool {
    let mut closure = Vec::new();
    expand_conjunctions(allowed_base, &mut closure);
    sub_ctx.iter().all(|p| closure.contains(p))
}

fn term_has_free_var(term: &Term, var: &str) -> bool {
    match term {
        Term::Var(v) => v == var,
        Term::Const(_) | Term::Symbol(_) => false,
        Term::App(_, args) => args.iter().any(|a| term_has_free_var(a, var)),
        Term::Add(l, r) | Term::Sub(l, r) | Term::BitAnd(l, r) => {
            term_has_free_var(l, var) || term_has_free_var(r, var)
        }
    }
}

fn prop_has_free_var(prop: &Prop, var: &str) -> bool {
    match prop {
        Prop::True | Prop::False => false,
        Prop::Eq(l, r)
        | Prop::Ne(l, r)
        | Prop::Le(l, r)
        | Prop::Lt(l, r)
        | Prop::Ge(l, r)
        | Prop::Gt(l, r) => term_has_free_var(l, var) || term_has_free_var(r, var),
        Prop::And(l, r) | Prop::Or(l, r) | Prop::Implies(l, r) | Prop::Iff(l, r) => {
            prop_has_free_var(l, var) || prop_has_free_var(r, var)
        }
        Prop::Not(inner) => prop_has_free_var(inner, var),
        Prop::Forall(bound, _, body) | Prop::Exists(bound, _, body) => {
            bound != var && prop_has_free_var(body, var)
        }
        Prop::Predicate(_, args) => args.iter().any(|a| term_has_free_var(a, var)),
    }
}
