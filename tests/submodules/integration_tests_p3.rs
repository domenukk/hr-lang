use super::*;

#[test]
fn test_integration_complex_expression() {
    let src = r#"
        jk result ~> (10 +_+ 20) *_* 2 -_- 5 >_<
        ngl result >_<
    "#;
    let out = run_ok(src);
    // (10+20) * 2 - 5 = 60 - 5 = 55
    assert_eq!(out, vec!["55"]);
}

// ══════════════════════════════════════════════════════════════════
// 76. Curious (else-if) chains
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_curious_chain() {
    let src = r#"
        cook grade |d-_-b score| {uwu}
            vibe score <=/3 90 {uwu}
                cooked {{A}} >_<
            {owo}
            hold score <=/3 80 {uwu}
                cooked {{B}} >_<
            {owo}
            hold score <=/3 70 {uwu}
                cooked {{C}} >_<
            {owo}
            mid {uwu}
                cooked {{F}} >_<
            {owo}
        {owo}
        ngl grade 95 // >_<
        ngl grade 85 // >_<
        ngl grade 75 // >_<
        ngl grade 50 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["A", "B", "C", "F"]);
}

// ══════════════════════════════════════════════════════════════════
// 77. Multiple struct instances
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_multiple_struct_instances() {
    let src = r#"
        drip Vec2 {uwu} d-_-b x >_< d-_-b y >_< {owo}
        jk a ~> Vec2 {| x: 1, y: 2 |} >_<
        jk b ~> Vec2 {| x: 3, y: 4 |} >_<
        ngl a's x +_+ b's x >_<
        ngl a's y +_+ b's y >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["4", "6"]);
}

// ══════════════════════════════════════════════════════════════════
// 78. String split
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_string_to_upper_and_lower() {
    let src = r#"
        jk s ~> {{Hello World}} >_<
        ngl s' to_upper // >_<
        ngl s' to_lower // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["HELLO WORLD", "hello world"]);
}

// ══════════════════════════════════════════════════════════════════
// 79. GCD algorithm via recursion
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_gcd_recursive() {
    let src = concat!(
        r#"
        cook gcd |d-_-b a, d-_-b b| {uwu}
            vibe b "#,
        "=_=",
        r#" 0 {uwu}
                cooked a >_<
            {owo}
            cooked gcd b / a %_% b // >_<
        {owo}
        ngl gcd 12 / 8 // >_<
        ngl gcd 100 / 75 // >_<
        ngl gcd 17 / 13 // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["4", "25", "1"]);
}

// ══════════════════════════════════════════════════════════════════
// 80. Power function iterative
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_power_iterative() {
    let src = r#"
        cook power |d-_-b base, d-_-b exp| {uwu}
            jk result ~> 1 >_<
            grind _ <-- 0..exp {uwu}
                result ~> result *_* base >_<
            {owo}
            cooked result >_<
        {owo}
        ngl power 2 / 10 // >_<
        ngl power 3 / 0 // >_<
        ngl power 5 / 3 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["1024", "1", "125"]);
}

// ══════════════════════════════════════════════════════════════════
// 81. Collatz in interpreter
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_collatz_steps() {
    let src = concat!(
        r#"
        cook collatz_steps |d-_-b n| {uwu}
            jk steps ~> 0 >_<
            jk val ~> n >_<
            doomscroll val "#,
        "!_=",
        r#" 1 {uwu}
                vibe val %_% 2 "#,
        "=_=",
        r#" 0 {uwu}
                    val ~> val /_/ 2 >_<
                {owo}
                mid {uwu}
                    val ~> 3 *_* val +_+ 1 >_<
                {owo}
                steps ~> steps +_+ 1 >_<
            {owo}
            cooked steps >_<
        {owo}
        ngl collatz_steps 1 // >_<
        ngl collatz_steps 6 // >_<
        ngl collatz_steps 27 // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["0", "8", "111"]);
}

// ══════════════════════════════════════════════════════════════════
// 82. Multiple variable declarations
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_multiple_var_decls() {
    let src = r#"
        jk a ~> 1 >_<
        jk b ~> 2 >_<
        jk c ~> 3 >_<
        jk d ~> a +_+ b +_+ c >_<
        ngl d >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["6"]);
}

// ══════════════════════════════════════════════════════════════════
// 83. Fibonacci iterative
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_fibonacci_iterative() {
    let src = r#"
        cook fib_iter |d-_-b n| {uwu}
            vibe n <=3 1 {uwu}
                cooked n >_<
            {owo}
            jk a ~> 0 >_<
            jk b ~> 1 >_<
            grind _ <-- 2..=n {uwu}
                jk temp ~> b >_<
                b ~> a +_+ b >_<
                a ~> temp >_<
            {owo}
            cooked b >_<
        {owo}
        ngl fib_iter 0 // >_<
        ngl fib_iter 1 // >_<
        ngl fib_iter 10 // >_<
        ngl fib_iter 20 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["0", "1", "55", "6765"]);
}

// ══════════════════════════════════════════════════════════════════
// 84. Print boolean values directly
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_print_booleans() {
    let src = r#"
        ngl love >_<
        ngl nah >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah"]);
}

// ══════════════════════════════════════════════════════════════════
// 85. Exponentiation operator
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_exponentiation_edge_cases() {
    let src = r#"
        ngl 0 ^_^ 0 >_<
        ngl 1 ^_^ 100 >_<
        ngl 10 ^_^ 3 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["1", "1", "1000"]);
}

// ══════════════════════════════════════════════════════════════════
// 86. Array any/all patterns
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_array_find_with_filter() {
    // Find even numbers using filter
    let src = concat!(
        r#"
        jk nums ~> [1, 2, 3, 4, 5] >_<
        jk evens ~> nums' filter \~/ |d-_-b x| => x %_% 2 "#,
        "=_=",
        r#" 0 /~\ // >_<
        ngl #evens >_<
        ngl evens >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["2", "[2, 4]"]);
}

#[test]
fn test_integration_array_chained_map_filter() {
    // Map then filter
    let src = r#"
        jk nums ~> [1, 2, 3, 4, 5, 6] >_<
        jk result ~> nums' map \~/ |d-_-b x| => x *_* 2 /~\ //'s filter \~/ |d-_-b x| => x </3 6 /~\ // >_<
        ngl result >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["[8, 10, 12]"]);
}

// ══════════════════════════════════════════════════════════════════
// satisfy + my keyword + native call syntax
// Mirrors nested struct and array mutation patterns
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_satisfy_my_field_access() {
    // `my field` reads a struct field via the self keyword
    let src = r#"
        drip Counter {uwu} d-_-b value >_< {owo}
        lock_in Counter {uwu}
            cook get_value |me| ~> d-_-b {uwu}
                cooked my value >_<
            {owo}
        {owo}
        jk c ~> Counter {| value: 42 |} >_<
        ngl c's get_value // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_integration_satisfy_my_field_assign() {
    // `my field ~> val` writes a struct field via the self keyword.
    let src = r#"
        drip Counter {uwu} d-_-b value >_< {owo}
        lock_in Counter {uwu}
            cook set_value |me, d-_-b v| {uwu}
                my value ~> v >_<
            {owo}
        {owo}
        jk c ~> Counter {| value: 0 |} >_<
        c's set_value 99 // >_<
    "#;
    run_ok(src);
}

#[test]
fn test_integration_satisfy_my_method_call() {
    // `my method //` calls another method on self inside satisfy
    let src = r#"
        drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo}
        lock_in Point {uwu}
            cook get_x |me| ~> d-_-b {uwu}
                cooked my x >_<
            {owo}
            cook get_y |me| ~> d-_-b {uwu}
                cooked my y >_<
            {owo}
            cook sum |me| ~> d-_-b {uwu}
                cooked my get_x // +_+ my get_y // >_<
            {owo}
        {owo}
        jk p ~> Point {| x: 10, y: 20 |} >_<
        ngl p's sum // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["30"]);
}

#[test]
fn test_integration_satisfy_my_method_with_args() {
    // `my method arg //` calls a method on self with an argument and
    // mutates self's fields.
    let src = r#"
        drip Acc {uwu} d-_-b total >_< {owo}
        lock_in Acc {uwu}
            cook add |me, d-_-b n| {uwu}
                my total ~> my total +_+ n >_<
            {owo}
        {owo}
        jk a ~> Acc {| total: 0 |} >_<
        a's add 10 // >_<
    "#;
    run_ok(src);
}

#[test]
fn test_integration_satisfy_chained_possessive_method_calls() {
    // `obj's field's method arg //` — chained possessive access then method call
    // Mirrors: `my segments' set 0 / hx / hy //` from snake.hr
    let src = r#"
        drip Inner {uwu} d-_-b val >_< {owo}
        lock_in Inner {uwu}
            cook doubled |me| ~> d-_-b {uwu}
                cooked my val *_* 2 >_<
            {owo}
        {owo}
        drip Outer {uwu} Inner part >_< {owo}
        lock_in Outer {uwu}
            cook inner_doubled |me| ~> d-_-b {uwu}
                cooked my part's doubled // >_<
            {owo}
        {owo}
        jk o ~> Outer {| part: Inner {| val: 7 |} |} >_<
        ngl o's inner_doubled // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["14"]);
}

#[test]
fn test_integration_satisfy_my_method_as_arg() {
    // Using return value of `my method //` as an argument to another call
    // Mirrors: `my segments' get_x i //` as condition in snake.hr
    let src = concat!(
        r#"
        drip Vec2 {uwu} d-_-b x >_< d-_-b y >_< {owo}
        lock_in Vec2 {uwu}
            cook get_x |me| ~> d-_-b {uwu}
                cooked my x >_<
            {owo}
            cook get_y |me| ~> d-_-b {uwu}
                cooked my y >_<
            {owo}
            cook matches |me, d-_-b ox, d-_-b oy| ~> vibes {uwu}
                cooked my get_x // "#,
        "=_=",
        r#" ox &&> my get_y // "#,
        "=_=",
        r#" oy >_<
            {owo}
        {owo}
        jk v ~> Vec2 {| x: 5, y: 10 |} >_<
        ngl v's matches 5 / 10 // >_<
        ngl v's matches 5 / 99 // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah"]);
}

#[test]
fn test_integration_satisfy_loop_with_my_field() {
    // Loop using `my field` as bound, similar to snake.hr's collision detection loop
    // Mirrors: `brainrot i <3 my length { ... my segments' get_x i // ... }`
    let src = r#"
        drip Numbers {uwu} d-_-b count >_< {owo}
        lock_in Numbers {uwu}
            cook sum_up_to |me| ~> d-_-b {uwu}
                jk d-_-b total ~> 0 >_<
                jk d-_-b i ~> 1 >_<
                doomscroll i <=3 my count {uwu}
                    total ~> total +_+ i >_<
                    i ~> i +_+ 1 >_<
                {owo}
                cooked total >_<
            {owo}
        {owo}
        jk n ~> Numbers {| count: 5 |} >_<
        ngl n's sum_up_to // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["15"]);
}
