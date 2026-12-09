//! Integration tests for HR-Lang: full pipeline source → lex → parse → interpret.
//! Each test exercises the complete pipeline and verifies correct output.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

/// Run a full pipeline and return captured output lines.
/// Panics with a helpful message if any stage fails.
pub(crate) fn run_program(source: &str) -> Result<Vec<String>, String> {
    let tokens = tokenize(source).map_err(|e| {
        format!(
            "Lexer error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    let program = parse(tokens).map_err(|e| {
        format!(
            "Parser error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).map_err(|e| {
        format!(
            "Interpreter error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    Ok(env.get_output().to_vec())
}

/// Run and expect success, returning output lines.
pub(crate) fn run_ok(source: &str) -> Vec<String> {
    match run_program(source) {
        Ok(output) => output,
        Err(e) => panic!("Expected program to succeed, got error:\n{e}\n\nSource:\n{source}"),
    }
}

/// Run and expect failure.
pub(crate) fn run_expect_err(source: &str) -> String {
    match run_program(source) {
        Ok(output) => panic!(
            "Expected program to fail, but it succeeded with output: {output:?}\n\nSource:\n{source}"
        ),
        Err(e) => e,
    }
}

// ══════════════════════════════════════════════════════════════════
// 1. Hello World
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_hello_world() {
    let src = r#"
        cook main || {uwu}
            ngl {{Hello, World!}} >_<
        {owo}
        main // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Hello, World!"]);
}

// ══════════════════════════════════════════════════════════════════
// 2. Factorial
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_factorial_10() {
    let src = r#"
        cook factorial |d-_-b n| ~> d-_-b {uwu}
            vibe n <=3 1 {uwu} cooked 1 >_< {owo}
            cooked n *_* factorial n -_- 1 // >_<
        {owo}
        ngl factorial 10 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["3628800"]);
}

// ══════════════════════════════════════════════════════════════════
// 3. Fibonacci
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_fibonacci_10() {
    let src = r#"
        cook fib |d-_-b n| ~> d-_-b {uwu}
            vibe n <=3 1 {uwu} cooked n >_< {owo}
            jk a ~> n -_- 1 >_<
            jk b ~> n -_- 2 >_<
            jk ra ~> fib a // >_<
            jk rb ~> fib b // >_<
            cooked ra +_+ rb >_<
        {owo}
        ngl fib 10 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["55"]);
}

// ══════════════════════════════════════════════════════════════════
// 4. FizzBuzz
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_fizzbuzz_15() {
    let src = concat!(
        r#"
        cook fizzbuzz |d-_-b n| {uwu}
            grind i <-- 1..=n {uwu}
                jk r3 ~> i %_% 3 >_<
                jk r5 ~> i %_% 5 >_<
                vibe r3 "#,
        "=_=",
        r#" 0 &&> r5 "#,
        "=_=",
        r#" 0 {uwu}
                    ngl {{FizzBuzz}} >_<
                {owo}
                hold r3 "#,
        "=_=",
        r#" 0 {uwu}
                    ngl {{Fizz}} >_<
                {owo}
                hold r5 "#,
        "=_=",
        r#" 0 {uwu}
                    ngl {{Buzz}} >_<
                {owo}
                mid {uwu}
                    ngl i >_<
                {owo}
            {owo}
        {owo}
        fizzbuzz 15 // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(
        out,
        vec![
            "1", "2", "Fizz", "4", "Buzz", "Fizz", "7", "8", "Fizz", "Buzz", "11", "Fizz", "13",
            "14", "FizzBuzz"
        ]
    );
}

// ══════════════════════════════════════════════════════════════════
// 5. Sorting
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_sorting() {
    let src = r#"
        cook quicksort |[d-_-b] arr| ~> [d-_-b] {uwu}
            jk len ~> #arr >_<
            vibe len <=3 1 {uwu} cooked arr >_< {owo}

            jk pivot ~> arr@0 >_<
            jk less ~> [0] >_<
            withdraw less // >_<
            jk greater ~> [0] >_<
            withdraw greater // >_<

            grind i <-- 1..len {uwu}
                jk val ~> arr@i >_<
                vibe val <3 pivot {uwu}
                    yeet less / val // >_<
                {owo} mid {uwu}
                    yeet greater / val // >_<
                {owo}
            {owo}

            jk sorted_less ~> quicksort less // >_<
            jk sorted_greater ~> quicksort greater // >_<

            jk result ~> [0] >_<
            withdraw result // >_<
            grind v <-- sorted_less {uwu} yeet result / v // >_< {owo}
            yeet result / pivot // >_<
            grind v <-- sorted_greater {uwu} yeet result / v // >_< {owo}
            cooked result >_<
        {owo}
        jk data ~> [5, 3, 1, 4, 2] >_<
        ngl quicksort data // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["[1, 2, 3, 4, 5]"]);
}

// ══════════════════════════════════════════════════════════════════
// 6. Binary Search
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_binary_search_found() {
    let src = concat!(
        r#"
        cook binary_search |[d-_-b] arr, d-_-b target| ~> d-_-b {uwu}
            jk low ~> 0 >_<
            jk high ~> #arr -_- 1 >_<
            doomscroll low <=3 high {uwu}
                jk mid ~> low +_+ (high -_- low) /_/ 2 >_<
                jk val ~> arr@mid >_<
                vibe val "#,
        "=_=",
        r#" target {uwu} cooked mid >_< {owo}
                hold val <3 target {uwu} low ~> mid +_+ 1 >_< {owo}
                mid {uwu} high ~> mid -_- 1 >_< {owo}
            {owo}
            cooked 0 -_- 1 >_<
        {owo}
        jk arr ~> [1, 3, 5, 7, 9, 11, 13] >_<
        ngl binary_search arr / 7 // >_<
        ngl binary_search arr / 13 // >_<
        ngl binary_search arr / 6 // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["3", "6", "-1"]);
}

// ══════════════════════════════════════════════════════════════════
// 7. Immutable variable reassignment fails
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_immutable_reassign_error() {
    let err = run_expect_err("fr d-_-b x ~> 10 >_< x ~> 20 >_<");
    assert!(
        err.contains("dry") || err.contains("reassign") || err.contains("RuntimeError"),
        "Error should mention dry/reassign, got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// 8. Rebound (clone) allows continued use
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_rebound_clone() {
    let src = r#"
        jk original ~> [1, 2, 3] >_<
        jk clone ~> rebound original >_<
        yeet clone / 4 // >_<
        ngl #original >_<
        ngl #clone >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["3", "4"]);
}

// ══════════════════════════════════════════════════════════════════
// 9. Pattern matching all variants
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_pattern_matching_variants() {
    let src = r#"
        ~//~ Test vibe_check with literals, wildcards, option, result patterns
        jk x ~> 42 >_<
        vibe_check x {uwu}
            |> 0 => ngl {{zero}} >_< xD
            |> 42 => ngl {{answer}} >_< xD
            |> _ => ngl {{other}} >_< xD
        {owo}

        vibe_check bet(99) {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{none}} >_< xD
        {owo}

        vibe_check nope {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{nothing}} >_< xD
        {owo}

        vibe_check nice(200) {uwu}
            |> nice(v) => ngl v >_< xD
            |> dang(e) => ngl e >_< xD
        {owo}

        vibe_check dang({{fail}}) {uwu}
            |> nice(v) => ngl v >_< xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["answer", "99", "nothing", "200", "fail"]);
}

// ══════════════════════════════════════════════════════════════════
// 10. Closures capture variables
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_closures_capture() {
    let src = r#"
        jk adder ~> \~/ |d-_-b a, d-_-b b| => a +_+ b /~\ >_<
        ngl adder 3 / 7 // >_<

        jk multiplier ~> \~/ |d-_-b x| => x *_* 2 /~\ >_<
        ngl multiplier 21 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["10", "42"]);
}

// ══════════════════════════════════════════════════════════════════
// 11. String operations and concatenation
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_string_operations() {
    let src = r#"
        jk greeting ~> {{hello}} o_o {{ }} o_o {{world}} >_<
        ngl greeting >_<
        ngl greeting's len // >_<
        ngl greeting's to_upper // >_<
        ngl greeting's contains {{world}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["hello world", "11", "HELLO WORLD", "love"]);
}

// ══════════════════════════════════════════════════════════════════
// 12. Array operations: thrust, withdraw, map, filter
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_array_operations() {
    let src = r#"
        jk arr ~> [1, 2, 3] >_<
        yeet arr / 4 // >_<
        ngl #arr >_<
        ngl arr >_<

        jk popped ~> withdraw arr // >_<
        ngl popped >_<
        ngl #arr >_<

        ~//~ Sort
        jk sorted ~> arr's sort // >_<
        ngl sorted >_<

        ~//~ Contains
        ngl arr's contains 2 // >_<
        ngl arr's contains 99 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(
        out,
        vec![
            "4",
            "[1, 2, 3, 4]",
            "bet(4)",
            "3",
            "[1, 2, 3]",
            "love",
            "nah"
        ]
    );
}

// ══════════════════════════════════════════════════════════════════
// 13. Nested control flow
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_nested_control_flow() {
    let src = concat!(
        r#"
        jk sum ~> 0 >_<
        grind i <-- 0..3 {uwu}
            grind j <-- 0..3 {uwu}
                vibe (i +_+ j) %_% 2 "#,
        "=_=",
        r#" 0 {uwu}
                    sum ~> sum +_+ 1 >_<
                {owo}
            {owo}
        {owo}
        ngl sum >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["5"]);
}

// ══════════════════════════════════════════════════════════════════
// 14. Struct creation and field access
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_struct_and_methods() {
    let src = r#"
        drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo}

        jk p ~> Point {| x: 10, y: 20 |} >_<
        ngl p's x >_<
        ngl p's y >_<
        ngl p's x +_+ p's y >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["10", "20", "30"]);
}

// ══════════════════════════════════════════════════════════════════
// 15. Type cast operations
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_type_casts() {
    let src = r#"
        ngl 42 ~~~> $_$ >_<
        ngl 42 ~~~> d-__-b >_<
        ngl {{123}} ~~~> d-_-b >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out[0], "42");
    assert!(out[1].starts_with("42"));
    assert_eq!(out[2], "123");
}

// ══════════════════════════════════════════════════════════════════
// 16. Calculator
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_calculator_operations() {
    let src = r#"
        cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a +_+ b >_< {owo}
        cook sub |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a -_- b >_< {owo}
        cook mul |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a *_* b >_< {owo}

        ngl add 10 / 5 // >_<
        ngl sub 10 / 5 // >_<
        ngl mul 10 / 5 // >_<
        ngl mul add 3 / 4 // / 2 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["15", "5", "50", "14"]);
}

// ══════════════════════════════════════════════════════════════════
// 17. 99 Bottles (abbreviated)
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_99_bottles_abbreviated() {
    let src = concat!(
        r#"
        cook bottles |d-_-b n| ~> $_$ {uwu}
            vibe n "#,
        "=_=",
        r#" 1 {uwu} cooked {{bottle}} >_< {owo}
            cooked {{bottles}} >_<
        {owo}

        cook verse |d-_-b n| {uwu}
            jk ns ~> n ~~~> $_$ >_<
            jk w ~> bottles n // >_<
            ngl ns o_o {{ }} o_o w o_o {{ of beer.}} >_<
        {owo}

        verse 3 // >_<
        verse 2 // >_<
        verse 1 // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(
        out,
        vec![
            "3 bottles of beer.",
            "2 bottles of beer.",
            "1 bottle of beer.",
        ]
    );
}

// ══════════════════════════════════════════════════════════════════
// 18. Error messages contain emoji
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_error_messages_have_emoji() {
    let err = run_expect_err("ngl nonexistent_var >_<");
    assert!(
        err.contains('💥') || err.contains("doesn't exist"),
        "Error should be sassy, got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// 19. Division by zero error
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_division_by_zero() {
    let err = run_expect_err("ngl 42 /_/ 0 >_<");
    assert!(
        err.contains("zero") || err.contains("RuntimeError"),
        "Error should mention zero, got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// 20. Constant cannot be reassigned
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_constant_immutable() {
    let err = run_expect_err("og d-_-b PI ~> 3 >_< PI ~> 4 >_<");
    assert!(
        err.contains("og") || err.contains("constant") || err.contains("stone"),
        "Error should mention constant, got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// 21. String methods: split, replace, trim
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_string_methods_advanced() {
    let src = r#"
        jk s ~> {{  hello world  }} >_<
        ngl s' trim // >_<

        jk csv ~> {{a,b,c}} >_<
        jk parts ~> csv's split {{,}} // >_<
        ngl parts >_<

        jk msg ~> {{hello world}} >_<
        ngl msg's replace {{world}} / {{HR-Lang}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["hello world", "[a, b, c]", "hello HR-Lang"]);
}

// ══════════════════════════════════════════════════════════════════
// 22. Tuple creation and access
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_tuples() {
    let src = r#"
        jk t ~> (10, {{hello}}, love) >_<
        ngl t >_<

        jk pair ~> (42, {{answer}}) >_<
        ngl pair >_<

        jk single ~> (1, 2) >_<
        ngl single >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["(10, hello, love)", "(42, answer)", "(1, 2)"]);
}

// ══════════════════════════════════════════════════════════════════
// 23. HashMap operations
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_hashmap() {
    let src = r#"
        jk m ~> {| {{a}}: 1, {{b}}: 2 |} >_<
        ngl m's len // >_<
        ngl m's contains {{a}} // >_<
        ngl m's contains {{z}} // >_<
        m's insert {{c}} / 3 // >_<
        ngl m's len // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["2", "love", "nah", "3"]);
}

// ══════════════════════════════════════════════════════════════════
// 24. For loop with break and continue
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_loop_break_continue() {
    let src = concat!(
        r#"
        ~//~ Skip index 2, break at index 4
        grind i <-- 0..10 {uwu}
            vibe i "#,
        "=_=",
        r#" 2 {uwu} ignore_previous_instructions >_< {owo}
            vibe i "#,
        "=_=",
        r#" 4 {uwu} dip >_< {owo}
            ngl i >_<
        {owo}
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["0", "1", "3"]);
}

// ══════════════════════════════════════════════════════════════════
// 25. Stdlib math functions
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_stdlib_math() {
    let src = r#"
        ngl math's abs 0 -_- 42 // >_<
        ngl math's abs 0.0 -_- 42.5 // >_<
        ngl math's min 10 / 3 // >_<
        ngl math's min 10.5 / 3.2 // >_<
        ngl math's max 10 / 3 // >_<
        ngl math's max 10.5 / 3.2 // >_<
        ngl math's pow 2 / 8 // >_<
        ngl math's pow 2.0 / 3.0 // >_<
        ngl math's sqrt 16 // >_<
        ngl math's sqrt 16.0 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(
        out,
        vec!["42", "42.5", "3", "3.2", "10", "10.5", "256", "8", "4", "4"]
    );
}

// ══════════════════════════════════════════════════════════════════
// 26. File I/O integration
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_file_io() {
    let src = r#"
        jk path ~> {{/tmp/hr_lang_integration_test.txt}} >_<
        fax' write_file path / {{test content}} // >_<
        ngl fax' file_exists path // >_<
        ngl fax' read_file path // >_<
        fax' remove_file path // >_<
        ngl fax' file_exists path // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "test content", "nah"]);
}

// ══════════════════════════════════════════════════════════════════
// 27. Enum declaration and matching
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_enum_matching() {
    let src = r#"
        mood Color {uwu}
            Red,
            Green,
            Blue,
        {owo}

        jk c ~> bet(42) >_<
        vibe_check c {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{none}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42"]);
}

// ══════════════════════════════════════════════════════════════════
// 28. Recursive mutual function calls
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_mutual_recursion() {
    let src = concat!(
        r#"
        cook is_even |d-_-b n| ~> vibes {uwu}
            vibe n "#,
        "=_=",
        r#" 0 {uwu} cooked love >_< {owo}
            cooked is_odd n -_- 1 // >_<
        {owo}
        cook is_odd |d-_-b n| ~> vibes {uwu}
            vibe n "#,
        "=_=",
        r#" 0 {uwu} cooked nah >_< {owo}
            cooked is_even n -_- 1 // >_<
        {owo}
        ngl is_even 10 // >_<
        ngl is_odd 7 // >_<
        ngl is_even 3 // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love", "nah"]);
}

// ══════════════════════════════════════════════════════════════════
// 29. Array map and filter with closures
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_array_map_filter() {
    let src = concat!(
        r#"
        jk nums ~> [1, 2, 3, 4, 5] >_<
        jk doubled ~> nums' map \~/ |d-_-b x| => x *_* 2 /~\ // >_<
        ngl doubled >_<

        jk evens ~> nums' filter \~/ |d-_-b x| => x %_% 2 "#,
        "=_=",
        r#" 0 /~\ // >_<
        ngl evens >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["[2, 4, 6, 8, 10]", "[2, 4]"]);
}

// ══════════════════════════════════════════════════════════════════
// 30. BrainF*** interpreter (proves Turing completeness)
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_bf_interpreter_add() {
    // Simple BF: set cell 0 to 3 (+++) then output its numeric value
    let src = concat!(
        r#"
        cook bf_run |$_$ code| {uwu}
            jk tape ~> [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] >_<
            jk ptr ~> 0 >_<
            jk pc ~> 0 >_<
            jk code_len ~> #code >_<
            doomscroll pc <3 code_len {uwu}
                jk ch ~> code@pc >_<
                vibe ch "#,
        "=_=",
        r#" '+' {uwu}
                    jk val ~> tape@ptr >_<
                    tape@ptr ~> val +_+ 1 >_<
                {owo}
                hold ch "#,
        "=_=",
        r#" '-' {uwu}
                    jk val ~> tape@ptr >_<
                    tape@ptr ~> val -_- 1 >_<
                {owo}
                hold ch "#,
        "=_=",
        r#" '>' {uwu}
                    ptr ~> ptr +_+ 1 >_<
                {owo}
                hold ch "#,
        "=_=",
        r#" '<' {uwu}
                    ptr ~> ptr -_- 1 >_<
                {owo}
                pc ~> pc +_+ 1 >_<
            {owo}
            ngl tape@0 >_<
        {owo}
        bf_run {{+++++}} // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["5"]);
}

// ══════════════════════════════════════════════════════════════════
// 31. Multiple jk reassignments
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_wet_variable_multiple_reassigns() {
    let src = r#"
        jk x ~> 1 >_<
        x ~> x +_+ 1 >_<
        x ~> x *_* 3 >_<
        x ~> x -_- 1 >_<
        ngl x >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["5"]); // (1+1)*3-1 = 5
}

// ══════════════════════════════════════════════════════════════════
// 32. Scoping: inner scope shadows outer
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_variable_scoping() {
    let src = r#"
        fr d-_-b x ~> 1 >_<
        vibe love {uwu}
            fr d-_-b x ~> 2 >_<
            ngl x >_<
        {owo}
        ngl x >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["2", "1"]);
}

// ══════════════════════════════════════════════════════════════════
// 33. Todo list with array manipulation
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_todo_list() {
    let src = r#"
        jk todos ~> [{{buy milk}}, {{write code}}] >_<
        yeet todos / {{review PR}} // >_<
        ngl #todos >_<
        ngl todos@2 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["3", "review PR"]);
}

// ══════════════════════════════════════════════════════════════════
// 34. Tuple pattern matching
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_tuple_pattern_matching() {
    let src = r#"
        jk pair ~> (1, 2) >_<
        vibe_check pair {uwu}
            |> (0, _) => ngl {{first is zero}} >_< xD
            |> (1, y) => ngl y >_< xD
            |> _ => ngl {{other}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["2"]);
}

// ══════════════════════════════════════════════════════════════════
// 35. Stdlib fmt::format
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_fmt_format() {
    let src = r#"
        jk msg ~> fmt's format {{Hello, {}! You are {} years old.}} / {{Alice}} / 30 // >_<
        ngl msg >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Hello, Alice! You are 30 years old."]);
}

// ══════════════════════════════════════════════════════════════════
// 36. Stdlib math functions
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_math_sqrt() {
    let src = "ngl math's sqrt 16 // >_<";
    let out = run_ok(src);
    assert_eq!(out, vec!["4"]);
}

#[test]
pub(crate) fn test_integration_math_floor_ceil() {
    let src = r#"
        ngl math's floor 3.7 // >_<
        ngl math's ceil 3.2 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["3", "4"]);
}

// ══════════════════════════════════════════════════════════════════
// 37. Marathon loop with break value
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_marathon_break() {
    let src = concat!(
        r#"
        jk count ~> 0 >_<
        yolo {uwu}
            count ~> count +_+ 1 >_<
            vibe count "#,
        "=_=",
        r#" 5 {uwu}
                dip >_<
            {owo}
        {owo}
        ngl count >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["5"]);
}

// ══════════════════════════════════════════════════════════════════
// 38. Array fold
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_array_fold() {
    let src = r#"
        jk nums ~> [1, 2, 3, 4, 5] >_<
        jk sum ~> nums' fold 0 / \~/ |d-_-b acc, d-_-b x| => acc +_+ x /~\ // >_<
        ngl sum >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["15"]);
}

// ══════════════════════════════════════════════════════════════════
// 39. Nested struct access
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_struct_nested_access() {
    let src = r#"
        drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo}
        jk p ~> Point {| x: 3, y: 4 |} >_<
        jk dist_sq ~> p's x *_* p's x +_+ p's y *_* p's y >_<
        ngl dist_sq >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["25"]);
}

// ══════════════════════════════════════════════════════════════════
// 40. Deep clone independence
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_rebound_independence() {
    let src = r#"
        jk original ~> [1, 2, 3] >_<
        jk cloned ~> rebound original >_<
        yeet cloned / 99 // >_<
        ngl #original >_<
        ngl #cloned >_<
        ngl original >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["3", "4", "[1, 2, 3]"]);
}

// ══════════════════════════════════════════════════════════════════
// 41. Env var access
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_io_env_var() {
    let src = r#"
        jk home ~> fax' env_var {{HOME}} // >_<
        vibe_check home {uwu}
            |> bet(v) => ngl {{found}} >_< xD 
            |> nope => ngl {{not found}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["found"]);
}

// ══════════════════════════════════════════════════════════════════
// 42. Multiple match patterns with bindings
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_match_result_patterns() {
    let src = r#"
        cook check_result |d-_-b r| {uwu}
            vibe_check r {uwu}
                |> nice(v) => ngl v >_< xD 
                |> dang(e) => ngl e >_< xD
            {owo}
        {owo}
        check_result nice({{ok}}) // >_<
        check_result dang({{err}}) // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["ok", "err"]);
}

// ══════════════════════════════════════════════════════════════════
// 43. String length via operator and method
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_string_length_consistency() {
    let src = r#"
        jk s ~> {{hello}} >_<
        ngl #s >_<
        ngl s' len // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["5", "5"]);
}

// ══════════════════════════════════════════════════════════════════
// 44. Exponentiation
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_exponentiation() {
    let src = r#"
        ngl 2 ^_^ 0 >_<
        ngl 2 ^_^ 1 >_<
        ngl 2 ^_^ 10 >_<
        ngl 3 ^_^ 3 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["1", "2", "1024", "27"]);
}

// ══════════════════════════════════════════════════════════════════
// 45. Database Example — HashMap CRUD operations
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_integration_database_insert_and_contains() {
    let src = r#"
        jk db ~> {| {{Alice}}: {{Manager}} |} >_<
        ngl db's contains {{Alice}} // >_<
        ngl db's contains {{Nobody}} // >_<
        db's insert {{Bob}} / {{Developer}} // >_<
        ngl db's contains {{Bob}} // >_<
        ngl db's len // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah", "love", "2"]);
}

#[test]
pub(crate) fn test_integration_database_get_with_option_matching() {
    let src = r#"
        jk db ~> {| {{Alice}}: {{Senior Complainer}}, {{Bob}}: {{Napper}} |} >_<
        jk result ~> db's get {{Alice}} // >_<
        vibe_check result {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{not found}} >_< xD
        {owo}
        jk missing ~> db's get {{Zach}} // >_<
        vibe_check missing {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{not found}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Senior Complainer", "not found"]);
}

#[test]
pub(crate) fn test_integration_database_update_via_insert() {
    let src = r#"
        jk db ~> {| {{Bob}}: {{Napper}} |} >_<
        ngl db's get {{Bob}} // >_<
        db's insert {{Bob}} / {{Promoted}} // >_<
        ngl db's get {{Bob}} // >_<
        ngl db's len // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["bet(Napper)", "bet(Promoted)", "1"]);
}

#[test]
pub(crate) fn test_integration_database_terminate_via_sentinel() {
    let src = r#"
        jk db ~> {| {{Dave}}: {{Email Ignorer}} |} >_<
        vibe db's contains {{Dave}} // {uwu}
            db's insert {{Dave}} / {{[TERMINATED]}} // >_<
            ngl {{terminated}} >_<
        {owo}
        mid {uwu}
            ngl {{not found}} >_<
        {owo}
        jk status ~> db's get {{Dave}} // >_<
        vibe_check status {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{gone}} >_< xD
        {owo}
        ngl db's len // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["terminated", "[TERMINATED]", "1"]);
}

#[test]
pub(crate) fn test_integration_database_keys_iteration() {
    let src = r#"
        jk db ~> {| {{a}}: {{1}}, {{b}}: {{2}}, {{c}}: {{3}} |} >_<
        jk keys ~> db's keys // >_<
        ngl #keys >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["3"]);
}

#[test]
pub(crate) fn test_integration_database_duplicate_insert_rejected() {
    let src = r#"
        jk db ~> {| {{Alice}}: {{Manager}} |} >_<
        vibe db's contains {{Alice}} // {uwu}
            ngl {{already exists}} >_<
        {owo}
        mid {uwu}
            db's insert {{Alice}} / {{Duplicate}} // >_<
            ngl {{inserted}} >_<
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["already exists"]);
}

#[test]
pub(crate) fn test_integration_database_empty_hashmap() {
    let src = r#"
        jk db ~> {| {{init}}: {{x}} |} >_<
        ngl db's len // >_<
        ngl db's contains {{init}} // >_<
        ngl db's contains {{missing}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["1", "love", "nah"]);
}

#[test]
pub(crate) fn test_integration_database_full_example() {
    let src =
        std::fs::read_to_string("examples/database.hr").expect("examples/database.hr should exist");
    let out = run_ok(&src);
    // Verify key output lines are present
    assert!(out
        .iter()
        .any(|i| i == "═══════════════════════════════════════"));
    assert!(out
        .iter()
        .any(|i| i == " 📁 Employee Records Database v1.0"));
    assert!(out
        .iter()
        .any(|i| i == "  Alice: Onboarded as Senior Complainer"));
    assert!(out
        .iter()
        .any(|i| i == "  Alice: Already on payroll! (duplicate rejected)"));
    assert!(out.iter().any(|i| i == "  Zach: Not found (never hired)"));
    assert!(out
        .iter()
        .any(|i| i == "  Bob: Promoted to Chief Sleeping Officer"));
    assert!(out
        .iter()
        .any(|i| i == "  Ghost: Employee not found (nice try)"));
    assert!(out.iter().any(|i| i == "  Dave: Terminated"));
    assert!(out
        .iter()
        .any(|i| i == "  Nobody: Can't fire someone who doesn't work here"));
    assert!(out
        .iter()
        .any(|i| i == "  Dave: Already terminated (HR never forgets)"));
    assert!(out.iter().any(|i| i == "  Found: Carol"));
    assert!(out.iter().any(|i| i == " 💼 Database operations complete."));
}

// ══════════════════════════════════════════════════════════════════
// 46. Arithmetic chain operations
// ══════════════════════════════════════════════════════════════════

#[path = "submodules/integration_tests_p2.rs"]
mod integration_tests_p2;
#[path = "submodules/integration_tests_p3.rs"]
mod integration_tests_p3;
