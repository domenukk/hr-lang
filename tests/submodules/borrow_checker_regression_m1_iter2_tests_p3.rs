use super::*;

/// 6.1: E2E Source: Root struct mutation during active reborrow (Auditor reproducer).
#[test]
fn test_e2e_source_reborrow_root_mutation_rejected() {
    let code = r#"
        drip Point {uwu}
            d-_-b x,
            d-_-b y
        {owo}

        cook main | | {uwu}
            jk pt ~> Point {| x: 10, y: 20 |} >_<
            jk r1 ~> &jk pt >_<
            jk r2 ~> &jk *r1 >_<
            pt's x ~> 20 >_<
            ngl *r2 >_<
        {owo}
    "#;
    let prog = parse_program(code);
    let res = check_program(&prog);
    assert!(
        res.is_err(),
        "Direct root mutation while reborrow is active must be rejected in source"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Mutation Error") || e.message.contains("borrowed")),
        "Expected Mutation Error, got: {errs:?}"
    );
}

/// 6.2: E2E Source: Root struct move during active field reborrow.
#[test]
fn test_e2e_source_reborrow_root_move_rejected() {
    let code = r#"
        drip Outer {uwu}
            d-_-b a
        {owo}

        cook main | | {uwu}
            jk s ~> Outer {| a: 1 |} >_<
            jk r ~> &jk s >_<
            jk ra ~> &jk *r's a >_<
            jk s2 ~> s >_<
            ngl *ra >_<
        {owo}
    "#;
    let prog = parse_program(code);
    let res = check_program(&prog);
    assert!(
        res.is_err(),
        "Moving root struct while field reborrow is active must be rejected in source"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Move Error") || e.message.contains("borrowed")),
        "Expected Move Error, got: {errs:?}"
    );
}

/// 6.3: E2E Source: Chained reborrow of reference parameter returned (Reviewer 2 reproducer).
#[test]
fn test_e2e_source_chained_param_reborrow_accepted() {
    let code = r#"
        drip Point {uwu}
            d-_-b x
        {owo}

        cook get_ref |&Point p| ~> &Point {uwu}
            jk r1 ~> &*p >_<
            jk r2 ~> &*r1 >_<
            cooked r2 >_<
        {owo}
    "#;
    let prog = parse_program(code);
    let res = check_program(&prog);
    assert!(
        res.is_ok(),
        "Returning chained reborrow of reference parameter must be accepted in source: {:?}",
        res.err()
    );
}

/// 6.4: E2E Source: Transitive ancestor usage in multi-level reborrow.
#[test]
fn test_e2e_source_transitive_ancestor_suspended_rejected() {
    let code = r#"
        cook main | | {uwu}
            fr d-_-b x ~> 10 >_<
            jk r1 ~> &jk x >_<
            jk r2 ~> &jk *r1 >_<
            jk r3 ~> &jk *r2 >_<
            ngl *r1 >_<
            *r3 ~> 20 >_<
        {owo}
    "#;
    let prog = parse_program(code);
    let res = check_program(&prog);
    assert!(
        res.is_err(),
        "Reading ancestor r1 while descendant r3 active must be rejected in source"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Aliasing Violation")),
        "Expected Aliasing Violation in source, got: {errs:?}"
    );
}

/// 6.5: E2E Source: Stack escape via IfExpr returned.
#[test]
fn test_e2e_source_escape_if_expr_rejected() {
    let code = r#"
        cook escape |vibes cond| ~> &d-_-b {uwu}
            fr d-_-b x ~> 42 >_<
            fr d-_-b y ~> 100 >_<
            jk r ~> vibe cond {uwu} &x >_< {owo} mid {uwu} &y >_< {owo} >_<
            cooked r >_<
        {owo}
    "#;
    let prog = parse_program(code);
    let res = check_program(&prog);
    assert!(
        res.is_err(),
        "Returning stack local across IfExpr must be rejected in source"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Dangling Reference")),
        "Expected Dangling Reference in source, got: {errs:?}"
    );
}

/// 6.6: E2E Source: Stack escape via MatchExpr returned.
#[test]
fn test_e2e_source_escape_match_expr_rejected() {
    let code = r#"
        cook escape |d-_-b flag| ~> &d-_-b {uwu}
            fr d-_-b x ~> 42 >_<
            fr d-_-b y ~> 100 >_<
            jk r ~> vibe_check flag {uwu}
                |> 0 => &x >_< xD
                |> _ => &y >_< xD
            {owo} >_<
            cooked r >_<
        {owo}
    "#;
    let prog = parse_program(code);
    let res = check_program(&prog);
    assert!(
        res.is_err(),
        "Returning stack local across MatchExpr must be rejected in source"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Dangling Reference")),
        "Expected Dangling Reference in source, got: {errs:?}"
    );
}
