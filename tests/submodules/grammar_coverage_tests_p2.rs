use super::*;

#[test]
fn test_yeet_push() {
    let out = run_ok(
        r#"
        jk arr ~> [1, 2] >_<
        yeet arr / 3 // >_<
        ngl arr >_<
    "#,
    );
    assert_eq!(out, vec!["[1, 2, 3]"]);
}

#[test]
fn test_withdraw_pop() {
    let out = run_ok(
        r#"
        jk arr ~> [1, 2, 3] >_<
        jk popped ~> withdraw arr // >_<
        ngl popped >_<
        ngl arr >_<
    "#,
    );
    assert_eq!(out, vec!["bet(3)", "[1, 2]"]);
}

#[test]
fn test_withdraw_empty_array() {
    let out = run_ok(
        r#"
        jk arr ~> [1] >_<
        withdraw arr // >_<
        jk result ~> withdraw arr // >_<
        ngl result >_<
    "#,
    );
    assert_eq!(out, vec!["nope"]);
}

// ══════════════════════════════════════════════════════════════════
// 25. TRY PROPAGATE
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_try_propagate_ok() {
    let out = run_ok(
        r#"
        cook safe || ~> d-_-b {uwu}
            jk val ~> nice(42) >_<
            vibe_check val {uwu}
                |> nice(v) => cooked v >_< xD
                |> dang(e) => cooked 0 >_< xD
            {owo}
        {owo}
        ngl safe // >_<
    "#,
    );
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_try_propagate_parses() {
    parse_ok(
        r#"
        cook risky || ~> d-_-b {uwu}
            jk val ~> nice(42) sep >_<
            cooked val >_<
        {owo}
    "#,
    );
}

// ══════════════════════════════════════════════════════════════════
// 26. STRING CONCAT
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_string_concat_operator() {
    let out = run_ok(r#"ngl {{hello}} o_o {{ }} o_o {{world}} >_<"#);
    assert_eq!(out, vec!["hello world"]);
}

#[test]
fn test_int_to_string_cast_concat() {
    let out = run_ok(r#"ngl {{val: }} o_o 42 ~~~> $_$ >_<"#);
    assert_eq!(out, vec!["val: 42"]);
}

#[test]
fn test_string_concat_in_loop() {
    let out = run_ok(
        r#"
        jk result ~> {{}} >_<
        grind i <-- 0..3 {uwu}
            result ~> result o_o i ~~~> $_$ >_<
        {owo}
        ngl result >_<
    "#,
    );
    assert_eq!(out, vec!["012"]);
}

// ══════════════════════════════════════════════════════════════════
// 27. OPERATOR PRECEDENCE
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_precedence_mul_over_add() {
    let out = run_ok("ngl 2 +_+ 3 *_* 4 >_<");
    assert_eq!(out, vec!["14"]); // 2 + (3*4) = 14
}

#[test]
fn test_precedence_comparison_over_logical() {
    let out = run_ok("ngl 1 <3 2 &&> 3 <3 4 >_<");
    assert_eq!(out, vec!["love"]); // (1<2) && (3<4) = true
}

#[test]
fn test_precedence_grouping() {
    let out = run_ok("ngl (2 +_+ 3) *_* 4 >_<");
    assert_eq!(out, vec!["20"]); // (2+3)*4 = 20
}

#[test]
fn test_precedence_power_right_assoc() {
    let out = run_ok("ngl 2 ^_^ 3 ^_^ 2 >_<");
    // Right-associative: 2^(3^2) = 2^9 = 512
    assert_eq!(out, vec!["512"]);
}

// ══════════════════════════════════════════════════════════════════
// 28. PAR-01 PATTERN DESTRUCTURING IN BINDINGS & FOR LOOPS
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_fr_tuple_pattern_destructuring() {
    parse_ok("fr (a, b) ~> (10, 20) >_<");
}

#[test]
fn test_fr_struct_pattern_destructuring() {
    parse_ok("fr Point {| x, y |} ~> p >_<");
}

#[test]
fn test_for_tuple_pattern_destructuring() {
    parse_ok("grind (a, b) <-- pairs {uwu} ngl a >_< {owo}");
}

#[test]
fn test_for_struct_pattern_destructuring() {
    parse_ok("grind Point {| x, y |} <-- points {uwu} ngl x >_< {owo}");
}
