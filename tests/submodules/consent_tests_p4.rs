use super::*;

#[test]
fn test_tenure_parser_multiple_lifetimes() {
    // Function with multiple tenure params
    let src = r#"
        cook @a @b choose_longer |&@a d-_-b x, &@b d-_-b y| ~> &@a d-_-b {uwu}
            cooked x >_<
        {owo}
    "#;
    let tokens = hr_lang::lexer::tokenize(src).unwrap();
    let program = hr_lang::parser::parse(tokens).unwrap();

    if let Item::Function(f) = &program.items[0] {
        assert_eq!(f.lifetime_params.len(), 2, "Should have 2 tenure params");
        assert_eq!(f.lifetime_params[0].name, "a");
        assert_eq!(f.lifetime_params[1].name, "b");
        assert_eq!(f.name, "choose_longer");
    } else {
        panic!("Expected function item");
    }
}

#[test]
fn test_tenure_parser_no_lifetime_still_works() {
    // Regular function without tenure params should still parse
    let src = r#"
        cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
            cooked a +_+ b >_<
        {owo}
    "#;
    let tokens = hr_lang::lexer::tokenize(src).unwrap();
    let program = hr_lang::parser::parse(tokens).unwrap();

    if let Item::Function(f) = &program.items[0] {
        assert!(f.lifetime_params.is_empty(), "No tenure params expected");
    } else {
        panic!("Expected function item");
    }
}

#[test]
fn test_tenure_parser_ref_mut_with_lifetime() {
    // &jk @probation Type should parse as RefMut with lifetime
    let src = r#"
        cook @a mutate |&jk @a d-_-b x| {uwu}
            *x ~> 42 >_<
        {owo}
    "#;
    let tokens = hr_lang::lexer::tokenize(src).unwrap();
    let program = hr_lang::parser::parse(tokens).unwrap();

    if let Item::Function(f) = &program.items[0] {
        assert_eq!(f.lifetime_params.len(), 1);
        assert_eq!(f.lifetime_params[0].name, "a");
        // Check param type is RefMut with lifetime
        let param_ty = &f.params[0].ty;
        match param_ty {
            HrType::RefMut(_, Some(lt)) => assert_eq!(lt.name, "a"),
            _ => panic!("Expected RefMut with lifetime, got: {:?}", param_ty),
        }
    } else {
        panic!("Expected function item");
    }
}

// ── Consent Checker Tenure Validation Tests ─────────────────────

#[test]
fn test_tenure_single_input_ref_elision_passes() {
    // Single input ref, ref return → elision applies, should pass.
    let src = r#"
        cook first |&d-_-b x| ~> &d-_-b {uwu}
            cooked x >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Single-ref elision should pass");
}

#[test]
fn test_tenure_explicit_annotation_passes() {
    // Explicit tenure annotation matching input and output → should pass.
    let src = r#"
        cook @probation identity |&@probation d-_-b x| ~> &@probation d-_-b {uwu}
            cooked x >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Explicit tenure matching should pass");
}

#[test]
fn test_tenure_no_ref_return_no_error() {
    // Function with refs in params but value return → no tenure issues.
    let src = r#"
        cook deref_val |&d-_-b x| ~> d-_-b {uwu}
            cooked *x >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Value return from ref param should pass");
}

#[test]
fn test_tenure_unused_declared_tenure_rejected() {
    // Declaring a tenure but not using it should be rejected.
    use hr_lang::ast::types::Lifetime;
    let prog = program(vec![Item::Function(FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "ghost_tenure".to_string(),
        params: vec![param("x", HrType::Int, 1)],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(ident("x", 2)),
            span: sp(2),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![Lifetime::new("phantom")],
        span: sp(1),
    })]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    let msg = err
        .iter()
        .map(|e| e.message.clone())
        .collect::<Vec<_>>()
        .join("; ");
    assert!(
        msg.contains("UNUSED TENURE") || msg.contains("T-002"),
        "Should reject unused tenure, got: {msg}"
    );
}

#[test]
fn test_tenure_undeclared_tenure_rejected() {
    // Using a tenure in type annotation that's not declared should error.
    use hr_lang::ast::types::Lifetime;
    let prog = program(vec![Item::Function(FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "mystery_tenure".to_string(),
        params: vec![Param {
            default_value: None,
            name: "x".to_string(),
            ty: HrType::Ref(Box::new(HrType::Int), Some(Lifetime::new("oops"))),
            is_mutable: false,
            span: sp(1),
        }],
        return_type: None,
        body: vec![],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![Lifetime::new("different")], // declared different from used
        span: sp(1),
    })]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    let msg = err
        .iter()
        .map(|e| e.message.clone())
        .collect::<Vec<_>>()
        .join("; ");
    assert!(
        msg.contains("UNDECLARED TENURE") || msg.contains("T-001"),
        "Should reject undeclared tenure, got: {msg}"
    );
}

#[test]
fn test_tenure_return_tenure_not_in_params_rejected() {
    // Return type references a tenure not used by any input param → error.
    use hr_lang::ast::types::Lifetime;
    let prog = program(vec![Item::Function(FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "dangling_tenure".to_string(),
        params: vec![Param {
            default_value: None,
            name: "x".to_string(),
            ty: HrType::Ref(Box::new(HrType::Int), Some(Lifetime::new("a"))),
            is_mutable: false,
            span: sp(1),
        }],
        return_type: Some(HrType::Ref(Box::new(HrType::Int), Some(Lifetime::new("b")))),
        body: vec![Stmt::Return {
            value: Some(ident("x", 2)),
            span: sp(2),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![Lifetime::new("a"), Lifetime::new("b")],
        span: sp(1),
    })]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    let msg = err
        .iter()
        .map(|e| e.message.clone())
        .collect::<Vec<_>>()
        .join("; ");
    assert!(
        msg.contains("TENURE MISMATCH") || msg.contains("T-003"),
        "Should reject return tenure not in params, got: {msg}"
    );
}

#[test]
fn test_tenure_ambiguous_multiple_refs_rejected() {
    // Multiple input refs, ref return, no explicit tenures → ambiguity error.
    let prog = program(vec![Item::Function(FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "ambiguous".to_string(),
        params: vec![
            Param {
                default_value: None,
                name: "x".to_string(),
                ty: HrType::Ref(Box::new(HrType::Int), None),
                is_mutable: false,
                span: sp(1),
            },
            Param {
                default_value: None,
                name: "y".to_string(),
                ty: HrType::Ref(Box::new(HrType::Int), None),
                is_mutable: false,
                span: sp(1),
            },
        ],
        return_type: Some(HrType::Ref(Box::new(HrType::Int), None)),
        body: vec![Stmt::Return {
            value: Some(ident("x", 2)),
            span: sp(2),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: sp(1),
    })]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    let msg = err
        .iter()
        .map(|e| e.message.clone())
        .collect::<Vec<_>>()
        .join("; ");
    assert!(
        msg.contains("TENURE AMBIGUITY") || msg.contains("T-004"),
        "Should reject ambiguous lifetime, got: {msg}"
    );
}

#[test]
fn test_tenure_pipeline_explicit_tenure_function_passes() {
    // Full pipeline: function with explicit tenure annotations should pass.
    let src = r#"
        cook @a first |&@a d-_-b x, &@a d-_-b y| ~> &@a d-_-b {uwu}
            cooked x >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Explicit tenure function should pass");
}

#[test]
fn test_tenure_pipeline_ambiguous_rejected() {
    // Full pipeline: function with 2 ref params and ref return, no tenure → ambiguity.
    let src = r#"
        cook pick |&d-_-b x, &d-_-b y| ~> &d-_-b {uwu}
            cooked x >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("TENURE AMBIGUITY") || err.contains("T-004"),
        "Pipeline should reject ambiguous lifetime, got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// F6: Conditional Ghosting → Hard Error
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_conditional_ghosting_vibe_branch_only_errors() {
    // Ghosting in `vibe` (then) branch but not `vanilla` (else) → error.
    let src = r#"
        cook main || {uwu}
            fr data ~> {{important}} >_<
            vibe love {uwu}
                fr moved ~> data >_<
            {owo} mid {uwu}
                ngl {{nothing}} >_<
            {owo}
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("COMPLIANCE VIOLATION"),
        "Should produce compliance violation for conditional ghosting, got: {err}"
    );
    assert!(
        err.contains("data"),
        "Error should mention the variable name 'data', got: {err}"
    );
}

#[test]
fn test_conditional_ghosting_both_branches_ok() {
    // Ghosting in BOTH branches is fine — consistent state.
    let src = r#"
        cook main || {uwu}
            fr data ~> {{important}} >_<
            vibe love {uwu}
                fr moved1 ~> data >_<
            {owo} mid {uwu}
                fr moved2 ~> data >_<
            {owo}
        {owo}
    "#;
    parse_and_check_consent(src)
        .expect("Ghosting in both branches should be consistent and allowed");
}

#[test]
fn test_conditional_ghosting_no_ghosting_ok() {
    // No ghosting in any branch — variable stays owned, no error.
    let src = r#"
        cook main || {uwu}
            fr data ~> {{important}} >_<
            vibe love {uwu}
                ngl {{branch a}} >_<
            {owo} mid {uwu}
                ngl {{branch b}} >_<
            {owo}
            ngl data >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("No ghosting in any branch should be fine");
}

#[test]
fn test_conditional_ghosting_vanilla_branch_only_errors() {
    // Ghosting in `vanilla` (else) branch but not `vibe` (then) → error.
    let src = r#"
        cook main || {uwu}
            fr data ~> {{important}} >_<
            vibe love {uwu}
                ngl {{no move here}} >_<
            {owo} mid {uwu}
                fr moved ~> data >_<
            {owo}
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("COMPLIANCE VIOLATION"),
        "Should produce compliance violation for ghosting in else only, got: {err}"
    );
    assert!(
        err.contains("data"),
        "Error should mention the variable name 'data', got: {err}"
    );
}

#[test]
fn test_conditional_ghosting_multiple_variables_mixed() {
    // Multiple variables: one ghosted in both branches (ok), one only in vibe (error).
    let src = r#"
        cook main || {uwu}
            fr alpha ~> {{aaa}} >_<
            fr beta ~> {{bbb}} >_<
            vibe love {uwu}
                fr a_moved ~> alpha >_<
                fr b_moved ~> beta >_<
            {owo} mid {uwu}
                fr a_moved2 ~> alpha >_<
                ngl {{beta stays}} >_<
            {owo}
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("COMPLIANCE VIOLATION"),
        "Should produce compliance violation for beta, got: {err}"
    );
    assert!(
        err.contains("beta"),
        "Error should mention 'beta' which was only ghosted in vibe branch, got: {err}"
    );
}

#[test]
fn test_conditional_ghosting_in_if_expression_errors() {
    // Ghosting inside an if-expression (ternary-like) should also error.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("hello", 1), false, 1),
            expr_stmt(
                Expr::IfExpr {
                    condition: Box::new(bool_lit(true, 2)),
                    then_body: vec![var_decl(
                        "moved",
                        Some(HrType::Str),
                        ident("s", 3),
                        false,
                        3,
                    )],
                    else_body: vec![],
                    span: sp(2),
                },
                2,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    let combined: String = err
        .iter()
        .map(|e| e.message.clone())
        .collect::<Vec<_>>()
        .join("; ");
    assert!(
        combined.contains("COMPLIANCE VIOLATION"),
        "If-expression with conditional ghosting should error, got: {combined}"
    );
}

#[test]
fn test_conditional_ghosting_curious_branch_only_errors() {
    // Ghosting only in `curious` (else-if) branch, not in `vibe` → error.
    let src = r#"
        cook main || {uwu}
            fr data ~> {{important}} >_<
            vibe nah {uwu}
                ngl {{no move}} >_<
            {owo} hold love {uwu}
                fr moved ~> data >_<
            {owo} mid {uwu}
                ngl {{also no move}} >_<
            {owo}
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("COMPLIANCE VIOLATION"),
        "Should produce compliance violation for ghosting in curious only, got: {err}"
    );
    assert!(
        err.contains("data"),
        "Error should mention variable 'data', got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// F6: Additional Conditional Ghosting Tests — Negative Cases
// (code that should produce conditional ghosting errors)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_conditional_ghosting_vibe_not_curious_errors() {
    // Move string in vibe branch but not in curious branch → error.
    let src = r#"
        cook main || {uwu}
            fr msg ~> {{secret}} >_<
            vibe love {uwu}
                fr taken ~> msg >_<
            {owo} hold nah {uwu}
                ngl {{kept}} >_<
            {owo} mid {uwu}
                ngl {{also kept}} >_<
            {owo}
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("COMPLIANCE VIOLATION"),
        "Should error when ghosted in vibe but not curious, got: {err}"
    );
    assert!(
        err.contains("msg"),
        "Error should mention 'msg', got: {err}"
    );
}

#[test]
fn test_conditional_ghosting_vibe_check_one_arm_errors() {
    // Move in one vibe_check (match) arm but not another → error.
    let src = r#"
        cook main || {uwu}
            fr payload ~> {{deliver me}} >_<
            jk choice ~> 1 >_<
            vibe_check choice {uwu}
                |> 1 => fr grabbed ~> payload >_< xD
                |> _ => ngl {{kept}} >_< xD
            {owo}
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("COMPLIANCE VIOLATION"),
        "Should error when ghosted in one match arm but not another, got: {err}"
    );
    assert!(
        err.contains("payload"),
        "Error should mention 'payload', got: {err}"
    );
}

#[test]
fn test_conditional_ghosting_nested_vibe_errors() {
    // Move in a nested vibe inside another vibe → conditional ghosting error.
    let src = r#"
        cook main || {uwu}
            fr info ~> {{nested data}} >_<
            vibe love {uwu}
                vibe love {uwu}
                    fr inner_move ~> info >_<
                {owo} mid {uwu}
                    ngl {{inner else}} >_<
                {owo}
            {owo} mid {uwu}
                ngl {{outer else}} >_<
            {owo}
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("COMPLIANCE VIOLATION"),
        "Nested conditional ghosting should error, got: {err}"
    );
    assert!(
        err.contains("info"),
        "Error should mention 'info', got: {err}"
    );
}

#[test]
fn test_conditional_ghosting_use_after_if_errors() {
    // Move in vibe branch, then try to use the variable after the if → error.
    // The variable becomes ConditionallyGhosted, and using it should fail.
    let src = r#"
        cook main || {uwu}
            fr resource ~> {{valuable}} >_<
            vibe love {uwu}
                fr taken ~> resource >_<
            {owo} mid {uwu}
                ngl {{not taken}} >_<
            {owo}
            ngl resource >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("COMPLIANCE VIOLATION") || err.contains("ghosted"),
        "Using a conditionally ghosted variable should error, got: {err}"
    );
    assert!(
        err.contains("resource"),
        "Error should mention 'resource', got: {err}"
    );
}

#[test]
fn test_conditional_ghosting_vibe_check_two_of_three_arms_errors() {
    // Move in 2 of 3 vibe_check arms → still conditional ghosting error.
    let src = r#"
        cook main || {uwu}
            fr item ~> {{fragile}} >_<
            jk code ~> 2 >_<
            vibe_check code {uwu}
                |> 1 => fr grab1 ~> item >_< xD
                |> 2 => fr grab2 ~> item >_< xD
                |> _ => ngl {{safe}} >_< xD
            {owo}
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("COMPLIANCE VIOLATION"),
        "Should error when ghosted in 2 of 3 match arms, got: {err}"
    );
    assert!(
        err.contains("item"),
        "Error should mention 'item', got: {err}"
    );
}

#[test]
fn test_conditional_ghosting_no_vanilla_branch_errors() {
    // Move in vibe branch with no vanilla (implicit empty else) → conditional ghosting.
    let src = r#"
        cook main || {uwu}
            fr ephemeral ~> {{maybe gone}} >_<
            vibe love {uwu}
                fr vanished ~> ephemeral >_<
            {owo}
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("COMPLIANCE VIOLATION"),
        "Should error when ghosted in vibe with no vanilla (implicit else), got: {err}"
    );
    assert!(
        err.contains("ephemeral"),
        "Error should mention 'ephemeral', got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// F6: Additional Conditional Ghosting Tests — Positive Cases
// (valid code that should compile without errors)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_conditional_ghosting_all_vibe_check_arms_ok() {
    // Move in ALL vibe_check arms → consistent ghosting, no error.
    let src = r#"
        cook main || {uwu}
            fr packet ~> {{data}} >_<
            jk signal ~> 1 >_<
            vibe_check signal {uwu}
                |> 1 => fr a ~> packet >_< xD
                |> 2 => fr b ~> packet >_< xD
                |> _ => fr c ~> packet >_< xD
            {owo}
        {owo}
    "#;
    parse_and_check_consent(src)
        .expect("Ghosting in all match arms should be consistently ghosted");
}

#[test]
fn test_conditional_ghosting_rebound_one_branch_move_other_ok() {
    // Clone (rebound) in one branch, move in the other → both branches
    // produce a value from the variable, so it's consistent.
    // In vibe: we rebound (clone) — original stays owned.
    // In vanilla: we move — original becomes ghosted.
    // Since the variable ends up ghosted in vanilla but owned in vibe,
    // this is actually conditional ghosting. Let's verify the rebound
    // doesn't ghost the source, but the move does → mixed state → error.
    //
    // HOWEVER, if we define new locals from both, the *source* var state
    // differs: Owned in vibe (rebound doesn't ghost), Ghosted in vanilla.
    // This should actually ERROR. Let's test the positive case differently:
    // rebound in BOTH branches → no ghosting at all.
    let src = r#"
        cook main || {uwu}
            fr original ~> {{keep me}} >_<
            vibe love {uwu}
                fr copy1 ~> rebound original >_<
            {owo} mid {uwu}
                fr copy2 ~> rebound original >_<
            {owo}
            ngl original >_<
        {owo}
    "#;
    parse_and_check_consent(src)
        .expect("Rebound (clone) in both branches should keep original owned");
}

#[test]
fn test_conditional_ghosting_stamina_type_one_branch_ok() {
    // Move a Copy type (d-_-b integer, which has Stamina) in only one branch.
    // Stamina types are copied, not ghosted, so no conditional ghosting error.
    let src = r#"
        cook main || {uwu}
            fr d-_-b counter ~> 42 >_<
            vibe love {uwu}
                fr d-_-b local_copy ~> counter >_<
            {owo} mid {uwu}
                ngl {{no copy}} >_<
            {owo}
            ngl counter >_<
        {owo}
    "#;
    parse_and_check_consent(src)
        .expect("Stamina (Copy) type in one branch should not cause conditional ghosting");
}

#[test]
fn test_conditional_ghosting_bool_stamina_vibe_check_ok() {
    // Bool has Stamina → assigning in one match arm should be fine.
    let src = r#"
        cook main || {uwu}
            fr vibes flag ~> love >_<
            jk selector ~> 1 >_<
            vibe_check selector {uwu}
                |> 1 => fr vibes copy ~> flag >_< xD
                |> _ => ngl {{no copy}} >_< xD
            {owo}
            ngl flag >_<
        {owo}
    "#;
    parse_and_check_consent(src)
        .expect("Bool (Stamina) in one match arm should not cause conditional ghosting");
}

#[test]
fn test_conditional_ghosting_move_both_curious_branches_ok() {
    // Ghosting in vibe, curious, AND vanilla → all branches consistent.
    let src = r#"
        cook main || {uwu}
            fr secret ~> {{classified}} >_<
            vibe nah {uwu}
                fr dest1 ~> secret >_<
            {owo} hold love {uwu}
                fr dest2 ~> secret >_<
            {owo} mid {uwu}
                fr dest3 ~> secret >_<
            {owo}
        {owo}
    "#;
    parse_and_check_consent(src).expect(
        "Ghosting in all branches (vibe + curious + vanilla) should be consistently ghosted",
    );
}

#[test]
fn test_conditional_ghosting_nested_both_branches_ok() {
    // Nested if where both inner branches ghost → consistently ghosted at inner level.
    let src = r#"
        cook main || {uwu}
            fr nested_data ~> {{deep}} >_<
            vibe love {uwu}
                vibe love {uwu}
                    fr m1 ~> nested_data >_<
                {owo} mid {uwu}
                    fr m2 ~> nested_data >_<
                {owo}
            {owo} mid {uwu}
                fr m3 ~> nested_data >_<
            {owo}
        {owo}
    "#;
    parse_and_check_consent(src)
        .expect("Consistent ghosting in all nested branches should be fine");
}

// ══════════════════════════════════════════════════════════════════
// Reborrowing tests (implicit jk→dry downgrade)
// ══════════════════════════════════════════════════════════════════

// ── Positive tests (should pass) ─────────────────────────────────

#[test]
fn test_reborrow_types_compatible_refmut_to_ref() {
    // RefMut(Int) should be compatible where Ref(Int) is expected.
    use hr_lang::{ast::types::HrType, types::types_compatible};

    let ref_int = HrType::Ref(Box::new(HrType::Int), None);
    let refmut_int = HrType::RefMut(Box::new(HrType::Int), None);
    assert!(
        types_compatible(&ref_int, &refmut_int),
        "RefMut Int // should be compatible with Ref Int // — jk→dry reborrow"
    );
}

#[test]
fn test_reborrow_types_compatible_refmut_to_ref_str() {
    // RefMut(Str) should be compatible where Ref(Str) is expected.
    use hr_lang::{ast::types::HrType, types::types_compatible};

    let ref_str = HrType::Ref(Box::new(HrType::Str), None);
    let refmut_str = HrType::RefMut(Box::new(HrType::Str), None);
    assert!(
        types_compatible(&ref_str, &refmut_str),
        "RefMut Str // should be compatible with Ref Str // — jk→dry reborrow"
    );
}

#[test]
fn test_reborrow_is_jk_to_fr_detected() {
    // is_jk_to_fr_reborrow should return true for Ref(T) vs RefMut(T).
    use hr_lang::{ast::types::HrType, types::is_jk_to_fr_reborrow};

    let ref_int = HrType::Ref(Box::new(HrType::Int), None);
    let refmut_int = HrType::RefMut(Box::new(HrType::Int), None);
    assert!(
        is_jk_to_fr_reborrow(&ref_int, &refmut_int),
        "Should detect jk→fr reborrow"
    );
}

#[test]
fn test_reborrow_types_compatible_with_lifetimes() {
    // RefMut(Int, Some("a")) should be compatible with Ref(Int, Some("b")).
    // The reborrow checks inner types, lifetime annotations are separate.
    use hr_lang::{ast::types::HrType, types::types_compatible};

    let ref_int = HrType::Ref(
        Box::new(HrType::Int),
        Some(hr_lang::ast::types::Lifetime {
            name: "a".to_string(),
        }),
    );
    let refmut_int = HrType::RefMut(
        Box::new(HrType::Int),
        Some(hr_lang::ast::types::Lifetime {
            name: "b".to_string(),
        }),
    );
    assert!(
        types_compatible(&ref_int, &refmut_int),
        "RefMut with lifetime should be compatible with Ref — jk→dry reborrow"
    );
}

#[test]
fn test_reborrow_var_decl_wet_ref_to_dry_type() {
    // Assigning &jk x to a variable should pass consent checking (implicit downgrade).
    // This tests the consent checker allows jk→dry reborrow at variable declaration.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(42, 1), true, 1),
            // Create a jk fling (&jk x)
            var_decl(
                "w",
                Some(HrType::RefMut(Box::new(HrType::Int), None)),
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "Creating a jk fling should pass consent check"
    );
}

#[test]
fn test_reborrow_function_arg_wet_to_dry_param() {
    // Passing &jk T argument where function expects &T should pass type checking.
    let src = r#"
        cook read_val |&d-_-b x| ~> d-_-b {uwu}
            cooked *x >_<
        {owo}
        cook main || {uwu}
            jk data ~> 42 >_<
            fr d-_-b result ~> read_val &jk data // >_<
            ngl result >_<
        {owo}
    "#;
    let tokens = hr_lang::lexer::tokenize(src).unwrap();
    let program = hr_lang::parser::parse(tokens).unwrap();
    let result = hr_lang::types::check(&program);
    assert!(
        result.is_ok(),
        "Passing &jk T to &T param should pass type check (reborrow), got: {:?}",
        result.err()
    );
}

// ── Negative tests (should fail) ─────────────────────────────────
