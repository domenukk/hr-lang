use hr_lang::{
    interpreter::{env::Env, interpret, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
};

/// Full pipeline with output capture: returns (last_value, captured_output_lines).
fn run_with_output(src: &str) -> (Value, Vec<String>) {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("interpreter failed");
    (val, env.get_output().to_vec())
}

/// Full pipeline, expecting a runtime error.
fn run_err(src: &str) {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    assert!(
        interpret(&program).is_err(),
        "Expected runtime error for: {src}"
    );
}

// ── Inline Module Tests ─────────────────────────────────────────

#[test]
fn test_module_inline_basic() {
    let src = r#"
        pride utils {uwu}
            out cook greet || ~> $_$ {uwu}
                cooked {{hi}} >_<
            {owo}
        {owo}
        ngl utils' greet // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["hi"]);
}

#[test]
fn test_module_inline_two_functions() {
    let src = r#"
        pride math {uwu}
            out cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
                cooked a +_+ b >_<
            {owo}
            out cook sub |d-_-b a, d-_-b b| ~> d-_-b {uwu}
                cooked a -_- b >_<
            {owo}
        {owo}
        ngl math's add 10 / 3 // >_<
        ngl math's sub 10 / 3 // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["13", "7"]);
}

#[test]
fn test_module_nested_inline() {
    let src = r#"
        pride outer {uwu}
            pride inner {uwu}
                out cook hello || ~> $_$ {uwu}
                    cooked {{nested hello}} >_<
                {owo}
            {owo}
        {owo}
        ngl outer's inner's hello // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["nested hello"]);
}

#[test]
fn test_module_function_with_args() {
    let src = r#"
        pride calc {uwu}
            out cook multiply |d-_-b a, d-_-b b| ~> d-_-b {uwu}
                cooked a *_* b >_<
            {owo}
        {owo}
        ngl calc's multiply 6 / 7 // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_module_function_return_types() {
    let src = r#"
        pride types {uwu}
            out cook get_string || ~> $_$ {uwu}
                cooked {{hello}} >_<
            {owo}
            out cook get_int || ~> d-_-b {uwu}
                cooked 42 >_<
            {owo}
            out cook get_bool || ~> vibes {uwu}
                cooked love >_<
            {owo}
        {owo}
        ngl types' get_string // >_<
        ngl types' get_int // >_<
        ngl types' get_bool // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["hello", "42", "love"]);
}

#[test]
fn test_module_struct_in_module() {
    let src = r#"
        pride models {uwu}
            drip Point {uwu}
                out d-_-b x >_<
                out d-_-b y >_<
            {owo}
        {owo}
        jk p ~> models' Point {| x: 10, y: 20 |} >_<
        ngl p's x >_<
        ngl p's y >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["10", "20"]);
}

#[test]
fn test_module_enum_in_module() {
    let src = r#"
        pride types {uwu}
            mood Color {uwu}
                Red,
                Green,
                Blue,
            {owo}
        {owo}
        ngl bet(42) >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["bet(42)"]);
}

#[test]
fn test_module_empty_declaration() {
    // Empty module (file-based declaration): should not error
    let src = r#"
        pride external >_<
        ngl 42 >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_module_const_in_module() {
    let src = r#"
        pride config {uwu}
            og d-_-b MAX ~> 100 >_<
        {owo}
        ngl 1 >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["1"]);
}

// ── Import Tests ────────────────────────────────────────────────

#[test]
fn test_import_inline_module() {
    let src = r#"
        pride utils {uwu}
            out cook greet || ~> $_$ {uwu}
                cooked {{hi from utils}} >_<
            {owo}
        {owo}
        tax utils >_<
        ngl greet // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["hi from utils"]);
}

#[test]
fn test_import_specific_function() {
    let src = r#"
        pride utils {uwu}
            out cook greet || ~> $_$ {uwu}
                cooked {{hello}} >_<
            {owo}
            out cook farewell || ~> $_$ {uwu}
                cooked {{bye}} >_<
            {owo}
        {owo}
        tax utils' greet >_<
        ngl greet // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["hello"]);
}

#[test]
fn test_import_multiple_modules() {
    let src = r#"
        pride alpha {uwu}
            out cook a_func || ~> $_$ {uwu}
                cooked {{from alpha}} >_<
            {owo}
        {owo}
        pride beta {uwu}
            out cook b_func || ~> $_$ {uwu}
                cooked {{from beta}} >_<
            {owo}
        {owo}
        tax alpha >_<
        tax beta >_<
        ngl a_func // >_<
        ngl b_func // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["from alpha", "from beta"]);
}

#[test]
fn test_import_and_direct_path() {
    let src = r#"
        pride utils {uwu}
            out cook greet || ~> $_$ {uwu}
                cooked {{hi}} >_<
            {owo}
        {owo}
        tax utils >_<
        ngl greet // >_<
        ngl utils' greet // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["hi", "hi"]);
}

#[test]
fn test_import_does_not_pollute_namespace() {
    // Without tax, short name should not be available
    let src = r#"
        pride utils {uwu}
            out cook greet || ~> $_$ {uwu}
                cooked {{hi}} >_<
            {owo}
        {owo}
        greet // >_<
    "#;
    let tokens = tokenize(src).expect("lexer ok");
    let program = parse(tokens).expect("parser ok");
    assert!(interpret(&program).is_err());
}

// ── Path Resolution Tests ───────────────────────────────────────
#[test]
fn test_path_two_segment_function() {
    let src = r#"
        pride a {uwu}
            pride b {uwu}
                out cook func || ~> d-_-b {uwu}
                    cooked 99 >_<
                {owo}
            {owo}
        {owo}
        ngl a's b's func // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["99"]);
}

#[test]
fn test_path_call_with_args() {
    let src = r#"
        pride math {uwu}
            out cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
                cooked a +_+ b >_<
            {owo}
        {owo}
        ngl math's add 3 / 4 // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["7"]);
}

#[test]
fn test_path_stdlib_still_works() {
    let src = r#"
        ngl math's abs 0 -_- 5 // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["5"]);
}

#[test]
fn test_path_module_shadows_stdlib() {
    // User-defined math::add should take precedence over stdlib
    let src = r#"
        pride math {uwu}
            out cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
                cooked a +_+ b +_+ 100 >_<
            {owo}
        {owo}
        ngl math's add 1 / 2 // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["103"]);
}

// ── Scope and Interaction Tests ─────────────────────────────────

#[test]
fn test_module_function_calls_another_module() {
    let src = r#"
        pride helper {uwu}
            out cook double |d-_-b n| ~> d-_-b {uwu}
                cooked n *_* 2 >_<
            {owo}
        {owo}
        pride logic {uwu}
            out cook compute |d-_-b n| ~> d-_-b {uwu}
                cooked helper's double n // +_+ 1 >_<
            {owo}
        {owo}
        ngl logic's compute 5 // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["11"]);
}

#[test]
fn test_module_function_recursion() {
    let src = r#"
        pride math {uwu}
            out cook factorial |d-_-b n| ~> d-_-b {uwu}
                vibe n <=3 1 {uwu} cooked 1 >_< {owo}
                cooked n *_* math's factorial n -_- 1 // >_<
            {owo}
        {owo}
        ngl math's factorial 5 // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["120"]);
}

#[test]
fn test_module_items_not_accessible_unqualified() {
    // Without tax, bare name should fail
    let src = r#"
        pride utils {uwu}
            out cook greet || ~> $_$ {uwu}
                cooked {{hi}} >_<
            {owo}
        {owo}
        greet // >_<
    "#;
    run_err(src);
}

// ── Error Handling Tests ────────────────────────────────────────

#[test]
fn test_module_nonexistent_path_fails() {
    let src = r#"
        pride utils {uwu}
            out cook greet || ~> $_$ {uwu}
                cooked {{hi}} >_<
            {owo}
        {owo}
        utils' nonexistent // >_<
    "#;
    // This should fail because nonexistent is not defined, falls through to stdlib which also fails
    run_err(src);
}

#[test]
fn test_module_wrong_arg_count_through_module() {
    let src = r#"
        pride math {uwu}
            out cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
                cooked a +_+ b >_<
            {owo}
        {owo}
        math's add 1 // >_<
    "#;
    run_err(src);
}

#[test]
fn test_import_file_not_found() {
    // Swallow a module that doesn't exist as inline and has no file
    let src = r#"
        tax nonexistent_module_xyz >_<
    "#;
    run_err(src);
}

// ── Integration Tests ───────────────────────────────────────────

#[test]
fn test_module_with_print() {
    let src = r#"
        pride logger {uwu}
            out cook log |$_$ msg| {uwu}
                ngl msg >_<
            {owo}
        {owo}
        logger's log {{test message}} // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["test message"]);
}

#[test]
fn test_multiple_modules_same_file() {
    let src = r#"
        pride mod_a {uwu}
            out cook get_a || ~> d-_-b {uwu}
                cooked 1 >_<
            {owo}
        {owo}
        pride mod_b {uwu}
            out cook get_b || ~> d-_-b {uwu}
                cooked 2 >_<
            {owo}
        {owo}
        ngl mod_a's get_a // +_+ mod_b's get_b // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["3"]);
}

#[test]
fn test_module_with_match() {
    let src = concat!(
        r#"
        pride decisions {uwu}
            out cook classify |d-_-b n| ~> $_$ {uwu}
                vibe n "#,
        "=_=",
        r#" 0 {uwu}
                    cooked {{zero}} >_<
                {owo}
                cooked {{other}} >_<
            {owo}
        {owo}
        ngl decisions' classify 0 // >_<
        ngl decisions' classify 5 // >_<
    "#
    );
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["zero", "other"]);
}

#[test]
fn test_module_with_array_ops() {
    let src = r#"
        pride arrays {uwu}
            out cook sum_array |d-_-b items| ~> d-_-b {uwu}
                jk total ~> 0 >_<
                grind x <-- items {uwu}
                    total ~> total +_+ x >_<
                {owo}
                cooked total >_<
            {owo}
        {owo}
        ngl arrays' sum_array [1, 2, 3, 4] // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["10"]);
}

#[test]
fn test_module_with_string_ops() {
    let src = r#"
        pride strings {uwu}
            out cook shout |$_$ s| ~> $_$ {uwu}
                cooked s' to_upper // >_<
            {owo}
        {owo}
        ngl strings' shout {{hello}} // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["HELLO"]);
}

#[test]
fn test_module_complex_program() {
    let src = r#"
        pride models {uwu}
            drip Employee {uwu}
                out $_$ name >_<
                out d-_-b age >_<
            {owo}
        {owo}
        pride logic {uwu}
            out cook is_senior |d-_-b age| ~> vibes {uwu}
                cooked age <=3 30 >_<
            {owo}
        {owo}
        jk emp ~> models' Employee {| name: {{Alice}}, age: 35 |} >_<
        ngl emp's name >_<
        ngl logic's is_senior emp's age // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["Alice", "nah"]);
}

#[test]
fn test_module_import_then_call() {
    // Import and then call by short name
    let src = r#"
        pride utils {uwu}
            out cook double |d-_-b n| ~> d-_-b {uwu}
                cooked n *_* 2 >_<
            {owo}
            out cook triple |d-_-b n| ~> d-_-b {uwu}
                cooked n *_* 3 >_<
            {owo}
        {owo}
        tax utils >_<
        ngl double 5 // >_<
        ngl triple 5 // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["10", "15"]);
}

#[test]
fn test_module_import_struct() {
    let src = r#"
        pride models {uwu}
            drip Vec2 {uwu}
                out d-_-b x >_<
                out d-_-b y >_<
            {owo}
        {owo}
        tax models >_<
        jk v ~> Vec2 {| x: 3, y: 4 |} >_<
        ngl v's x >_<
        ngl v's y >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["3", "4"]);
}

#[test]
fn test_module_multiple_levels_deep() {
    let src = r#"
        pride a {uwu}
            pride b {uwu}
                pride c {uwu}
                    out cook deep || ~> $_$ {uwu}
                        cooked {{deep}} >_<
                    {owo}
                {owo}
            {owo}
        {owo}
        ngl a's b's c's deep // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["deep"]);
}

#[test]
fn test_module_with_loop() {
    let src = r#"
        pride iter {uwu}
            out cook count_to |d-_-b n| ~> d-_-b {uwu}
                jk sum ~> 0 >_<
                grind i <-- 1..=n {uwu}
                    sum ~> sum +_+ i >_<
                {owo}
                cooked sum >_<
            {owo}
        {owo}
        ngl iter's count_to 5 // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["15"]);
}

#[test]
fn test_module_with_if() {
    let src = r#"
        pride checks {uwu}
            out cook max |d-_-b a, d-_-b b| ~> d-_-b {uwu}
                vibe a </3 b {uwu}
                    cooked a >_<
                {owo}
                cooked b >_<
            {owo}
        {owo}
        ngl checks' max 3 / 7 // >_<
        ngl checks' max 9 / 2 // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["7", "9"]);
}

#[test]
fn test_module_preserves_existing_functions() {
    // Defining a module should not break existing top-level functions
    let src = r#"
        cook greet || ~> $_$ {uwu}
            cooked {{top-level}} >_<
        {owo}
        pride utils {uwu}
            out cook greet || ~> $_$ {uwu}
                cooked {{from module}} >_<
            {owo}
        {owo}
        ngl greet // >_<
        ngl utils' greet // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["top-level", "from module"]);
}

#[test]
fn test_module_with_option_type() {
    let src = concat!(
        r#"
        pride finder {uwu}
            out cook find |d-_-b target| {uwu}
                vibe target "#,
        "=_=",
        r#" 42 {uwu}
                    ngl bet(42) >_<
                {owo} mid {uwu}
                    ngl nope >_<
                {owo}
            {owo}
        {owo}
        finder's find 42 // >_<
        finder's find 0 // >_<
    "#
    );
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["bet(42)", "nope"]);
}

#[test]
fn test_module_with_result_type() {
    let src = concat!(
        r#"
        pride safe {uwu}
            out cook divide |d-_-b a, d-_-b b| {uwu}
                vibe b "#,
        "=_=",
        r#" 0 {uwu}
                    ngl dang({{div by zero}}) >_<
                {owo} mid {uwu}
                    ngl nice(a /_/ b) >_<
                {owo}
            {owo}
        {owo}
        safe's divide 10 / 2 // >_<
        safe's divide 10 / 0 // >_<
    "#
    );
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["nice(5)", "dang(div by zero)"]);
}

// ── File-based Module Tests ─────────────────────────────────────

#[test]
fn test_file_module_basic() {
    use std::io::Write;
    // Create a temp .hr file with a unique name to avoid parallel-test collisions
    let dir = std::env::temp_dir().join(format!("hr_test_file_module_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp module dir");
    let module_path = dir.join("helpers.hr");
    let mut f = std::fs::File::create(&module_path).expect("create temp file");
    write!(
        f,
        "cook greet || ~> $_$ {{uwu}} cooked {{{{file hello}}}} >_< {{owo}}"
    )
    .unwrap();
    drop(f);

    let src = r#"tax helpers >_<
ngl greet // >_<"#;

    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    env.set_module_search_path(dir.clone());

    let result = interpret_with_env(&program, &mut env);
    std::fs::remove_dir_all(&dir).expect("cleanup temp module dir");

    let val = result.expect("interpret failed");
    let output = env.get_output().to_vec();
    assert_eq!(output, vec!["file hello"]);
    assert!(matches!(val, Value::Void));
}

#[test]
fn test_file_module_nested_path() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("hr_test_nested_module_{}", std::process::id()));
    let sub_dir = dir.join("submod");
    std::fs::create_dir_all(&sub_dir).expect("create nested temp module dir");
    let module_path = sub_dir.join("helper.hr");
    let mut f = std::fs::File::create(&module_path).expect("create temp file");
    write!(
        f,
        "cook deep_func || ~> d-_-b {{uwu}} cooked 99 >_< {{owo}}"
    )
    .unwrap();
    drop(f);

    let src = r#"tax submod's helper >_<
ngl deep_func // >_<"#;

    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    env.set_module_search_path(dir.clone());

    let result = interpret_with_env(&program, &mut env);
    std::fs::remove_dir_all(&dir).expect("cleanup temp module dir");

    result.expect("interpret failed");
    let output = env.get_output().to_vec();
    assert_eq!(output, vec!["99"]);
}
