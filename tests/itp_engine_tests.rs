//! Comprehensive Integration Tests for the Interactive Theorem Prover (ITP).

use std::{boxed::Box, vec};

use hr_lang::itp::{
    apply_tactic,
    ast::{Prop, Term},
    goal::Goal,
    kernel::{InferenceRule, ProofCertificate},
    session::ProofSession,
    tactic::{RewriteDir, Tactic},
};

#[test]
fn test_itp_terms_and_substitutions() {
    let t = Term::app("Translate", vec![Term::var("ipa"), Term::sym("S2_ROOT")]);
    let subst = t.substitute("ipa", &Term::val(0x8000_1000));
    assert_eq!(
        subst,
        Term::app(
            "Translate",
            vec![Term::val(0x8000_1000), Term::sym("S2_ROOT")]
        )
    );
}

#[test]
fn test_itp_prop_substitutions() {
    let prop = Prop::eq(Term::var("x"), Term::val(42));
    let substituted = prop.substitute("x", &Term::val(100));
    assert_eq!(substituted, Prop::eq(Term::val(100), Term::val(42)));
}

#[test]
fn test_itp_goal_hypothesis_management() {
    let target = Prop::Ge(Term::var("pa"), Term::sym("L1_BASE"));
    let mut goal = Goal::new(1, "test_goal", target.clone());
    assert_eq!(goal.hypotheses.len(), 0);

    goal.add_hypothesis("h0", Prop::Ge(Term::var("pa"), Term::sym("L1_BASE")));
    assert_eq!(goal.hypotheses.len(), 1);
    assert_eq!(goal.find_exact_match(&target), Some("h0".to_string()));
}

#[test]
fn test_itp_tactic_refl() {
    let goal = Goal::new(1, "refl_test", Prop::eq(Term::val(123), Term::val(123)));
    let mut next_id = 2;
    let res = apply_tactic(&goal, &Tactic::Reflexivity, &mut next_id).expect("refl should succeed");
    assert!(res.subgoals.is_empty(), "Refl must solve the goal");
}

#[test]
fn test_itp_tactic_intro_and_assumption() {
    let statement = Prop::Implies(
        Box::new(Prop::eq(Term::var("x"), Term::val(1))),
        Box::new(Prop::eq(Term::var("x"), Term::val(1))),
    );
    let mut session = ProofSession::new("identity_test", statement);
    session
        .step(Tactic::Intro(Some("h_x".to_string())))
        .expect("intro step");
    assert_eq!(session.open_goals.len(), 1);

    session.step(Tactic::Assumption).expect("assumption step");
    assert!(session.is_proved(), "Goal must be fully solved");

    let cert = session.qed().expect("QED verification");
    assert_eq!(cert.steps.len(), 2);
}

#[test]
fn test_itp_tactic_split_and_exact() {
    let p1 = Prop::eq(Term::var("a"), Term::val(10));
    let p2 = Prop::eq(Term::var("b"), Term::val(20));
    let conj = Prop::And(Box::new(p1.clone()), Box::new(p2.clone()));

    let mut session = ProofSession::new("split_test", conj);
    session.open_goals[0].add_hypothesis("h_a", p1);
    session.open_goals[0].add_hypothesis("h_b", p2);

    session.step(Tactic::Split).expect("split conjunction");
    assert_eq!(session.open_goals.len(), 2, "Split produces 2 subgoals");

    session
        .step(Tactic::Exact("h_a".to_string()))
        .expect("exact h_a");
    assert_eq!(session.open_goals.len(), 1, "First subgoal resolved");

    session
        .step(Tactic::Exact("h_b".to_string()))
        .expect("exact h_b");
    assert!(session.is_proved(), "All subgoals resolved");
    session.qed().expect("QED");
}

#[test]
fn test_itp_tactic_rewrite() {
    let h_eq = Prop::eq(Term::var("x"), Term::val(100));
    let target = Prop::eq(Term::var("x"), Term::val(100));
    let mut goal = Goal::new(1, "rw_test", target);
    goal.add_hypothesis("h_eq", h_eq);

    let mut next_id = 2;
    let res = apply_tactic(
        &goal,
        &Tactic::Rewrite("h_eq".to_string(), RewriteDir::LeftToRight),
        &mut next_id,
    )
    .expect("rewrite success");
    assert_eq!(res.subgoals.len(), 1);
    assert_eq!(
        res.subgoals[0].target,
        Prop::eq(Term::val(100), Term::val(100))
    );
}

#[test]
fn test_itp_tactic_cases() {
    let p1 = Prop::eq(Term::var("x"), Term::val(1));
    let p2 = Prop::eq(Term::var("x"), Term::val(2));
    let disj = Prop::Or(Box::new(p1), Box::new(p2));

    let mut goal = Goal::new(1, "cases_test", Prop::True);
    goal.add_hypothesis("h_or", disj);

    let mut next_id = 2;
    let res = apply_tactic(&goal, &Tactic::Cases("h_or".to_string()), &mut next_id)
        .expect("cases success");
    assert_eq!(res.subgoals.len(), 2, "Cases split into 2 branches");
    assert!(res.subgoals[0].get_hypothesis("h_or_left").is_some());
    assert!(res.subgoals[1].get_hypothesis("h_or_right").is_some());
}

#[test]
fn test_itp_tactic_contradiction() {
    let mut goal = Goal::new(
        1,
        "contra_test",
        Prop::eq(Term::var("impossible"), Term::val(0)),
    );
    goal.add_hypothesis("h_false", Prop::False);

    let mut next_id = 2;
    let res = apply_tactic(&goal, &Tactic::Contradiction, &mut next_id).expect("contradiction");
    assert!(
        res.subgoals.is_empty(),
        "Contradiction closes goal immediately"
    );
}

#[test]
fn test_itp_sound_certificate_verification() {
    let stmt = Prop::eq(Term::val(7), Term::val(7));
    let mut cert = ProofCertificate::new("sound_test", stmt.clone());
    cert.add_step(InferenceRule::Refl, Vec::new(), stmt);
    assert!(cert.verify_certificate().is_ok());
}

#[test]
fn test_itp_invalid_certificate_rejected() {
    let stmt = Prop::eq(Term::val(7), Term::val(8));
    let mut cert = ProofCertificate::new("bogus_test", stmt.clone());
    cert.add_step(InferenceRule::Refl, Vec::new(), stmt);
    assert!(
        cert.verify_certificate().is_err(),
        "Invalid refl must be rejected by kernel"
    );
}

#[test]
fn test_itp_adversarial_forged_certificates_rejected_by_kernel() {
    // 1. Forged Hypothesis claiming False without any root hypothesis
    let mut c_hyp = ProofCertificate::new("forged_hyp", Prop::False);
    c_hyp.add_step(
        InferenceRule::Hypothesis("fake_assumption".to_string()),
        Vec::new(),
        Prop::False,
    );
    assert!(
        c_hyp.verify_certificate().is_err(),
        "Forged Hypothesis for False must be rejected"
    );

    // 2. Forged ExFalso from True instead of False
    let mut c_exfalso = ProofCertificate::new("forged_exfalso", Prop::False);
    let t_id = c_exfalso.add_step(InferenceRule::Refl, Vec::new(), Prop::True);
    c_exfalso.add_step(InferenceRule::ExFalso, vec![t_id], Prop::False);
    assert!(
        c_exfalso.verify_certificate().is_err(),
        "ExFalso from True must be rejected"
    );

    // 3. Forged Symm with non-swapped terms
    let bad_eq = Prop::eq(Term::val(1), Term::val(2));
    let mut c_symm = ProofCertificate::new("forged_symm", bad_eq.clone());
    let r_id = c_symm.add_step(
        InferenceRule::Refl,
        Vec::new(),
        Prop::eq(Term::val(1), Term::val(1)),
    );
    c_symm.add_step(InferenceRule::Symm, vec![r_id], bad_eq);
    assert!(
        c_symm.verify_certificate().is_err(),
        "Forged Symm must be rejected"
    );

    // 4. Undischarged local context assumption leaking to root statement
    let mut c_leak = ProofCertificate::new("forged_leak", Prop::False);
    c_leak.add_step_in_context(
        InferenceRule::Hypothesis("leaked".to_string()),
        Vec::new(),
        vec![Prop::False],
        Prop::False,
    );
    assert!(
        c_leak.verify_certificate().is_err(),
        "Undischarged local assumption at root must be rejected"
    );

    // 5. All 6 shadow page-table theorems certify cleanly under the strict kernel
    let report = hr_lang::itp::verify_shadow_page_tables().expect("shadow theorems must certify");
    assert_eq!(report.total_theorems, 6);
    assert_eq!(report.passed_theorems, 6);
}
