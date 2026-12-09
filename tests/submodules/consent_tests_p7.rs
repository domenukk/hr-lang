use super::*;

#[test]
fn test_nll_assignment_through_deref_then_new_borrow() {
    // Comprehensive test matching the spec example:
    // jk x = 42
    // ref1 = &jk x      (jk fling)
    // *ref1 = 100         (last use of ref1, via assignment target deref)
    // ref2 = &jk x       (should work — ref1's fling expired)
    // *ref2 = 200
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
            // *ref1 ~> 100  (assignment through deref — last use of ref1)
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(ident("ref1", 3)),
                    span: sp(3),
                }),
                value: int_lit(100, 3),
                span: sp(3),
            },
            // ref1's fling has expired — new jk borrow should succeed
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
            // *ref2 ~> 200
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(ident("ref2", 6)),
                    span: sp(6),
                }),
                value: int_lit(200, 6),
                span: sp(6),
            },
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "NLL spec example: sequential jk flings with non-overlapping usage should pass"
    );
}

// ── Thread Consent Verification Tests ───────────────────────────

#[test]
fn test_thread_spawn_capturing_reference_fails() {
    let src = r#"
        cook main |me| {uwu}
            fr d-_-b x ~> 42 >_<
            fr &d-_-b r ~> &x >_<
            jk t_func ~> \~/ || => {uwu}
                ngl r >_<
            {owo} /~\ >_<
            thread's spawn t_func // >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("THREAD SHARING VIOLATION"),
        "Actual error was: {}",
        err
    );
    assert!(
        err.contains("captures reference 'r'"),
        "Actual error was: {}",
        err
    );
}

#[test]
fn test_thread_spawn_capturing_stamina_passes() {
    let src = r#"
        cook main |me| {uwu}
            fr d-_-b x ~> 42 >_<
            jk t_func ~> \~/ || => {uwu}
                ngl x >_<
            {owo} /~\ >_<
            thread's spawn t_func // >_<
            ngl x >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Stamina capture should not ghost");
}

#[test]
fn test_thread_spawn_capturing_non_stamina_ghosts_parent() {
    let src = r#"
        cook main |me| {uwu}
            fr $_$ s ~> {{hello}} >_<
            jk t_func ~> \~/ || => {uwu}
                ngl s >_<
            {owo} /~\ >_<
            thread's spawn t_func // >_<
            ngl s >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(err.contains("ghosted"), "Actual error was: {}", err);
    assert!(err.contains("s"), "Actual error was: {}", err);
}

#[test]
fn test_thread_spawn_passing_reference_fails() {
    let src = r#"
        cook main |me| {uwu}
            fr d-_-b x ~> 42 >_<
            fr &d-_-b r ~> &x >_<
            jk t_func ~> \~/ |&d-_-b ref_arg| => {uwu}
                ngl ref_arg >_<
            {owo} /~\ >_<
            thread's spawn t_func / r // >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("THREAD SHARING VIOLATION"),
        "Actual error was: {}",
        err
    );
    assert!(
        err.contains("passed to thread is a reference"),
        "Actual error was: {}",
        err
    );
}

#[test]
fn test_thread_spawn_passing_non_stamina_ghosts_parent() {
    let src = r#"
        cook main |me| {uwu}
            fr $_$ s ~> {{hello}} >_<
            jk t_func ~> \~/ |$_$ str_arg| => {uwu}
                ngl str_arg >_<
            {owo} /~\ >_<
            thread's spawn t_func / s // >_<
            ngl s >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(err.contains("ghosted"), "Actual error was: {}", err);
    assert!(err.contains("s"), "Actual error was: {}", err);
}

#[test]
fn test_thread_spawn_passing_stamina_passes() {
    let src = r#"
        cook main |me| {uwu}
            fr d-_-b x ~> 42 >_<
            jk t_func ~> \~/ |d-_-b int_arg| => {uwu}
                ngl int_arg >_<
            {owo} /~\ >_<
            thread's spawn t_func / x // >_<
            ngl x >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Passing stamina should not ghost");
}

// ── Static Deadlock Prevention (DramaAlert / Toxic Cycle) Tests ──

#[test]
fn test_deadlock_detection_single_function_cycle() {
    let src = r#"
        drip Mutex {uwu}
            d-_-b id >_<
        {owo}
        cook main |me| {uwu}
            fr Mutex x ~> Mutex {| id: 42 |} >_<
            fr Mutex y ~> Mutex {| id: 24 |} >_<
            
            ~//~ 1. Lock x then y
            fr &Mutex rx ~> &x >_<
            fr &Mutex ry ~> &y >_<
            ngl (*rx)'s id >_<
            ngl (*ry)'s id >_<
            
            ~//~ rx and ry expire here because NLL sees no further uses
            
            ~//~ 2. Lock y then x (Cycle!)
            fr &Mutex ry2 ~> &y >_<
            fr &Mutex rx2 ~> &x >_<
            ngl (*rx2)'s id >_<
            ngl (*ry2)'s id >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(err.contains("DramaAlert"), "Actual error was: {}", err);
    assert!(
        err.contains("main's x") && err.contains("main's y"),
        "Actual error was: {}",
        err
    );

    // Plain non-mutex integer references MUST NOT trigger false-positive deadlock errors.
    let plain_int_src = r#"
        cook plain_refs || {uwu}
            fr d-_-b a ~> 1 >_<
            fr d-_-b b ~> 2 >_<
            fr &d-_-b ra ~> &a >_<
            fr &d-_-b rb ~> &b >_<
            ngl *ra +_+ *rb >_<
            fr &d-_-b rb2 ~> &b >_<
            fr &d-_-b ra2 ~> &a >_<
            ngl *ra2 +_+ *rb2 >_<
        {owo}
    "#;
    parse_and_check_consent(plain_int_src)
        .expect("Plain non-mutex integer borrows in opposite order must not report deadlock");
}

#[test]
fn test_deadlock_no_false_positive_separate_functions() {
    let src = r#"
        cook func_a || {uwu}
            fr d-_-b x ~> 42 >_<
            fr d-_-b y ~> 24 >_<
            fr &d-_-b rx ~> &x >_<
            fr &d-_-b ry ~> &y >_<
            ngl rx >_<
            ngl ry >_<
        {owo}

        cook func_b || {uwu}
            fr d-_-b x ~> 42 >_<
            fr d-_-b y ~> 24 >_<
            fr &d-_-b ry ~> &y >_<
            fr &d-_-b rx ~> &x >_<
            ngl rx >_<
            ngl ry >_<
        {owo}
        
        cook main |me| {uwu}
            func_a // >_<
            func_b // >_<
        {owo}
    "#;
    parse_and_check_consent(src)
        .expect("Separate functions with same local names should not conflict");
}

#[test]
fn test_deadlock_possessive_s_ending_function() {
    let src = r#"
        drip Mutex {uwu}
            d-_-b id >_<
        {owo}
        cook process || {uwu}
            fr Mutex x ~> Mutex {| id: 42 |} >_<
            fr Mutex y ~> Mutex {| id: 24 |} >_<
            
            fr &Mutex rx ~> &x >_<
            fr &Mutex ry ~> &y >_<
            ngl (*rx)'s id >_<
            ngl (*ry)'s id >_<
            
            fr &Mutex ry2 ~> &y >_<
            fr &Mutex rx2 ~> &x >_<
            ngl (*rx2)'s id >_<
            ngl (*ry2)'s id >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("process' x") && err.contains("process' y"),
        "Actual error was: {}",
        err
    );
}
