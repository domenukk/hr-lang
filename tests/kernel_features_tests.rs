//! Tests for ALL language features used by the HR-Lang kernel.
//!
//! Covers:
//! 1. Kink (trait) definition and satisfaction — Canvas, Input, HalTimer, Platform, App
//! 2. Factory pattern — vga_create, snake_create, game_state_create, shell_create
//! 3. Possessive method calls — my field, obj's method, chained calls
//! 4. Kwargs and default values — lowkey, trailing labels, reordering
//! 5. Const (og) declarations — immutable constants, type inference
//! 6. booty_call parsing — FFI blocks with typed signatures
//! 7. Complex expressions — bitwise, logical chains, nested arithmetic
//! 8. Struct/method integration — satisfy blocks, field mutation, self-calls

use hr_lang::{
    interpreter::{env::Env, interpret, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

/// Run a full pipeline and return captured output lines.
pub(crate) fn run_ok(source: &str) -> Vec<String> {
    let tokens = tokenize(source).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("interpreter failed");
    env.get_output().to_vec()
}

/// Run a full pipeline, return joined output.
pub(crate) fn run_trimmed(source: &str) -> String {
    run_ok(source).join("\n")
}

/// Run a full pipeline, expecting a runtime error.
pub(crate) fn run_err(source: &str) -> String {
    let tokens = tokenize(source).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let err = interpret(&program).unwrap_err();
    err.iter()
        .map(|e| format!("{e}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Assert that parsing succeeds.
pub(crate) fn parses_ok(source: &str) {
    let tokens = tokenize(source).expect("lexer failed");
    parse(tokens).expect("parser failed");
}

/// Assert that parsing fails.
pub(crate) fn parse_err(source: &str) {
    let tokens = tokenize(source).expect("lexer failed");
    assert!(parse(tokens).is_err(), "Expected parse error for: {source}");
}

// ═══════════════════════════════════════════════════════════════════
//  1. Kink (trait) definition and satisfaction (15 tests)
// ═══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_kink_01_empty_trait_definition() {
    // A kink with no methods should parse and run fine.
    let src = r#"
        aura Marker {uwu}
        {owo}
        ngl {{ok}} >_<
    "#;
    assert_eq!(run_ok(src), vec!["ok"]);
}

#[test]
pub(crate) fn test_kink_02_trait_with_abstract_method() {
    // A kink with an abstract method (empty body) should parse.
    let src = r#"
        aura Drawable {uwu}
            cook draw |me, d-_-b x, d-_-b y| {uwu} {owo}
        {owo}
        ngl {{parsed}} >_<
    "#;
    assert_eq!(run_ok(src), vec!["parsed"]);
}

#[test]
pub(crate) fn test_kink_03_trait_with_return_type() {
    // Kink method with return type — like Canvas.print_num.
    let src = r#"
        aura Measurable {uwu}
            cook measure |me| ~> d-_-b {uwu} {owo}
        {owo}
        ngl {{ok}} >_<
    "#;
    assert_eq!(run_ok(src), vec!["ok"]);
}

#[test]
pub(crate) fn test_kink_04_satisfy_basic() {
    // Define a kink, then satisfy it with a drip (struct).
    // Note: "Rect" doesn't end in s/x/z so uses 's possessive.
    let src = r#"
        drip Rect {uwu}
            d-_-b width >_<
            d-_-b height >_<
        {owo}

        aura Sizable {uwu}
            cook area |me| ~> d-_-b {uwu} {owo}
        {owo}

        lock_in Rect's Sizable {uwu}
            cook area |me| ~> d-_-b {uwu}
                cooked my width *_* my height >_<
            {owo}
        {owo}

        jk b ~> Rect {| width: 5, height: 10 |} >_<
        ngl b's area // >_<
    "#;
    assert_eq!(run_ok(src), vec!["50"]);
}

#[test]
pub(crate) fn test_kink_05_satisfy_multiple_methods() {
    // Satisfy a kink with multiple abstract methods.
    let src = r#"
        drip Screen {uwu}
            d-_-b w >_<
            d-_-b h >_<
        {owo}

        aura Display {uwu}
            cook width |me| ~> d-_-b {uwu} {owo}
            cook height |me| ~> d-_-b {uwu} {owo}
        {owo}

        lock_in Screen's Display {uwu}
            cook width |me| ~> d-_-b {uwu}
                cooked my w >_<
            {owo}
            cook height |me| ~> d-_-b {uwu}
                cooked my h >_<
            {owo}
        {owo}

        jk s ~> Screen {| w: 80, h: 25 |} >_<
        ngl s's width // >_<
        ngl s's height // >_<
    "#;
    assert_eq!(run_ok(src), vec!["80", "25"]);
}

#[test]
pub(crate) fn test_kink_06_satisfy_inherent_methods_no_trait() {
    // `satisfy Type {uwu}` without a kink — just inherent methods.
    let src = r#"
        drip Counter {uwu}
            d-_-b val >_<
        {owo}

        lock_in Counter {uwu}
            cook increment |me| {uwu}
                my val ~> my val +_+ 1 >_<
            {owo}
            cook get |me| ~> d-_-b {uwu}
                cooked my val >_<
            {owo}
        {owo}

        jk c ~> Counter {| val: 0 |} >_<
        c's increment // >_<
        c's increment // >_<
        c's increment // >_<
        ngl c's get // >_<
    "#;
    assert_eq!(run_ok(src), vec!["3"]);
}

#[test]
pub(crate) fn test_kink_07_canvas_like_trait() {
    // Mimic the Canvas kink pattern from the kernel.
    let src = r#"
        aura Canvas {uwu}
            cook putchar |me, d-_-b col, d-_-b row, d-_-b ch| {uwu} {owo}
            cook clear |me| {uwu} {owo}
        {owo}

        drip TextScreen {uwu}
            d-_-b last_ch >_<
        {owo}

        lock_in TextScreen's Canvas {uwu}
            cook putchar |me, d-_-b col, d-_-b row, d-_-b ch| {uwu}
                my last_ch ~> ch >_<
            {owo}
            cook clear |me| {uwu}
                my last_ch ~> 0 >_<
            {owo}
        {owo}

        jk scr ~> TextScreen {| last_ch: 0 |} >_<
        scr's putchar 5 / 10 / 42 // >_<
        ngl scr's last_ch >_<
        scr's clear // >_<
        ngl scr's last_ch >_<
    "#;
    assert_eq!(run_ok(src), vec!["42", "0"]);
}

#[test]
pub(crate) fn test_kink_08_trait_method_with_string_param() {
    // Like Canvas.print which takes $_$ msg.
    let src = r#"
        aura Printer {uwu}
            cook print_msg |me, $_$ msg| {uwu} {owo}
        {owo}

        drip Console {uwu}
            $_$ buffer >_<
        {owo}

        lock_in Console's Printer {uwu}
            cook print_msg |me, $_$ msg| {uwu}
                my buffer ~> my buffer o_o msg >_<
            {owo}
        {owo}

        jk con ~> Console {| buffer: {{}} |} >_<
        con's print_msg {{hello}} // >_<
        con's print_msg {{ world}} // >_<
        ngl con's buffer >_<
    "#;
    assert_eq!(run_ok(src), vec!["hello world"]);
}

#[test]
pub(crate) fn test_kink_09_satisfy_calls_own_trait_methods() {
    // Method in satisfy block calls another method (like VGA hline calls putchar).
    let src = r#"
        drip Grid {uwu}
            d-_-b total >_<
        {owo}

        lock_in Grid {uwu}
            cook mark |me, d-_-b val| {uwu}
                my total ~> my total +_+ val >_<
            {owo}
            cook fill |me, d-_-b count, d-_-b val| {uwu}
                jk d-_-b i ~> 0 >_<
                doomscroll i <3 count {uwu}
                    my mark val // >_<
                    i ~> i +_+ 1 >_<
                {owo}
            {owo}
        {owo}

        jk g ~> Grid {| total: 0 |} >_<
        g's fill 5 / 10 // >_<
        ngl g's total >_<
    "#;
    assert_eq!(run_ok(src), vec!["50"]);
}

#[test]
pub(crate) fn test_kink_10_two_structs_satisfy_same_kink() {
    // Two different structs satisfy the same kink — polymorphism.
    let src = r#"
        aura Speaker {uwu}
            cook speak |me| ~> $_$ {uwu} {owo}
        {owo}

        drip Dog {uwu} {owo}
        drip Cat {uwu} {owo}

        lock_in Dog's Speaker {uwu}
            cook speak |me| ~> $_$ {uwu}
                cooked {{woof}} >_<
            {owo}
        {owo}

        lock_in Cat's Speaker {uwu}
            cook speak |me| ~> $_$ {uwu}
                cooked {{meow}} >_<
            {owo}
        {owo}

        jk d ~> Dog {||} >_<
        jk c ~> Cat {||} >_<
        ngl d's speak // >_<
        ngl c's speak // >_<
    "#;
    assert_eq!(run_ok(src), vec!["woof", "meow"]);
}

#[test]
pub(crate) fn test_kink_11_trait_method_with_multiple_params() {
    // Kink method with many params — like Canvas.putchar.
    let src = r#"
        aura Renderer {uwu}
            cook render |me, d-_-b x, d-_-b y, d-_-b ch, d-_-b color| {uwu} {owo}
        {owo}

        drip FakeRenderer {uwu}
            d-_-b last_x >_<
            d-_-b last_y >_<
        {owo}

        lock_in FakeRenderer's Renderer {uwu}
            cook render |me, d-_-b x, d-_-b y, d-_-b ch, d-_-b color| {uwu}
                my last_x ~> x >_<
                my last_y ~> y >_<
            {owo}
        {owo}

        jk r ~> FakeRenderer {| last_x: 0, last_y: 0 |} >_<
        r's render 42 / 13 / 65 / 7 // >_<
        ngl r's last_x >_<
        ngl r's last_y >_<
    "#;
    assert_eq!(run_ok(src), vec!["42", "13"]);
}

#[test]
pub(crate) fn test_kink_12_method_returns_bool() {
    // Like GameState.ate_food returning vibes.
    let src = concat!(
        r#"
        drip Checker {uwu}
            d-_-b target >_<
        {owo}

        lock_in Checker {uwu}
            cook matches |me, d-_-b val| ~> vibes {uwu}
                cooked val "#,
        "=_=",
        r#" my target >_<
            {owo}
        {owo}

        jk c ~> Checker {| target: 42 |} >_<
        ngl c's matches 42 // >_<
        ngl c's matches 99 // >_<
    "#
    );
    assert_eq!(run_ok(src), vec!["love", "nah"]);
}

#[test]
pub(crate) fn test_kink_13_inherent_method_mutates_field() {
    // Satisfy block method mutating fields — like Snake.reset.
    let src = r#"
        drip Player {uwu}
            d-_-b x >_<
            d-_-b y >_<
            d-_-b score >_<
        {owo}

        lock_in Player {uwu}
            cook reset |me| {uwu}
                my x ~> 0 >_<
                my y ~> 0 >_<
                my score ~> 0 >_<
            {owo}
        {owo}

        jk p ~> Player {| x: 50, y: 30, score: 999 |} >_<
        ngl p's score >_<
        p's reset // >_<
        ngl p's score >_<
        ngl p's x >_<
    "#;
    assert_eq!(run_ok(src), vec!["999", "0", "0"]);
}

#[test]
pub(crate) fn test_kink_14_method_takes_typed_struct_param() {
    // Like GameState.ate_food |me, Snake snake| — typed struct parameter.
    let src = concat!(
        r#"
        drip Pos {uwu}
            d-_-b x >_<
            d-_-b y >_<
        {owo}

        drip Target {uwu}
            d-_-b tx >_<
            d-_-b ty >_<
        {owo}

        lock_in Target {uwu}
            cook hit_test |me, Pos p| ~> vibes {uwu}
                cooked p's x "#,
        "=_=",
        r#" my tx &&> p's y "#,
        "=_=",
        r#" my ty >_<
            {owo}
        {owo}

        jk t ~> Target {| tx: 5, ty: 10 |} >_<
        jk p1 ~> Pos {| x: 5, y: 10 |} >_<
        jk p2 ~> Pos {| x: 1, y: 2 |} >_<
        ngl t's hit_test p1 // >_<
        ngl t's hit_test p2 // >_<
    "#
    );
    assert_eq!(run_ok(src), vec!["love", "nah"]);
}

#[test]
pub(crate) fn test_kink_15_chained_trait_method_calls() {
    // Chaining possessive method calls like my snake's head_x //.
    let src = r#"
        drip Inner {uwu}
            d-_-b val >_<
        {owo}

        lock_in Inner {uwu}
            cook get_val |me| ~> d-_-b {uwu}
                cooked my val >_<
            {owo}
        {owo}

        drip Outer {uwu}
            Inner child >_<
        {owo}

        lock_in Outer {uwu}
            cook child_val |me| ~> d-_-b {uwu}
                cooked my child's get_val // >_<
            {owo}
        {owo}

        jk inner ~> Inner {| val: 42 |} >_<
        jk outer ~> Outer {| child: inner |} >_<
        ngl outer's child_val // >_<
    "#;
    assert_eq!(run_ok(src), vec!["42"]);
}

// ═══════════════════════════════════════════════════════════════════
//  2. Factory pattern (5 tests)
// ═══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_factory_01_basic_factory_function() {
    // Like vga_create — factory function returning a struct.
    let src = r#"
        drip Vga {uwu}
            d-_-b width >_<
            d-_-b height >_<
        {owo}

        cook vga_create || ~> Vga {uwu}
            cooked Vga {| width: 80, height: 25 |} >_<
        {owo}

        jk v ~> vga_create // >_<
        ngl v's width >_<
        ngl v's height >_<
    "#;
    assert_eq!(run_ok(src), vec!["80", "25"]);
}

#[test]
pub(crate) fn test_factory_02_factory_with_nested_create() {
    // Like snake_create which creates a sub-struct inside.
    let src = r#"
        drip Segment {uwu}
            d-_-b x >_<
            d-_-b y >_<
        {owo}

        drip Snake {uwu}
            d-_-b length >_<
            Segment head >_<
        {owo}

        cook snake_create || ~> Snake {uwu}
            jk h ~> Segment {| x: 40, y: 12 |} >_<
            cooked Snake {| length: 3, head: h |} >_<
        {owo}

        jk s ~> snake_create // >_<
        ngl s's length >_<
        ngl s's head's x >_<
    "#;
    assert_eq!(run_ok(src), vec!["3", "40"]);
}

#[test]
pub(crate) fn test_factory_03_factory_with_const_values() {
    // Factory using og constants — like vga_create using VGA_BASE.
    let src = r#"
        og d-_-b DEFAULT_W ~> 80 >_<
        og d-_-b DEFAULT_H ~> 25 >_<

        drip Window {uwu}
            d-_-b w >_<
            d-_-b h >_<
        {owo}

        cook window_create || ~> Window {uwu}
            cooked Window {| w: DEFAULT_W, h: DEFAULT_H |} >_<
        {owo}

        jk win ~> window_create // >_<
        ngl win's w >_<
        ngl win's h >_<
    "#;
    assert_eq!(run_ok(src), vec!["80", "25"]);
}

#[test]
pub(crate) fn test_factory_04_factory_with_defaults_kwargs() {
    // Like game_state_create with lowkey default params.
    let src = r#"
        drip GameState {uwu}
            d-_-b speed >_<
            d-_-b food_x >_<
            d-_-b food_y >_<
        {owo}

        cook gs_create |d-_-b speed lowkey 2000, d-_-b fx lowkey 40, d-_-b fy lowkey 6| ~> GameState {uwu}
            cooked GameState {| speed: speed, food_x: fx, food_y: fy |} >_<
        {owo}

        jk g1 ~> gs_create // >_<
        ngl g1's speed >_<
        ngl g1's food_x >_<

        jk g2 ~> gs_create 500 // >_<
        ngl g2's speed >_<
        ngl g2's food_x >_<
    "#;
    assert_eq!(run_ok(src), vec!["2000", "40", "500", "40"]);
}

#[test]
pub(crate) fn test_factory_05_factory_returns_struct_with_methods() {
    // Factory creates struct, which then has inherent methods.
    let src = r#"
        drip Shell {uwu}
            d-_-b cursor_x >_<
            d-_-b cmd_len >_<
        {owo}

        cook shell_create || ~> Shell {uwu}
            cooked Shell {| cursor_x: 0, cmd_len: 0 |} >_<
        {owo}

        lock_in Shell {uwu}
            cook clear_cmd |me| {uwu}
                my cmd_len ~> 0 >_<
            {owo}
            cook push_char |me| {uwu}
                my cmd_len ~> my cmd_len +_+ 1 >_<
                my cursor_x ~> my cursor_x +_+ 1 >_<
            {owo}
        {owo}

        jk sh ~> shell_create // >_<
        sh's push_char // >_<
        sh's push_char // >_<
        sh's push_char // >_<
        ngl sh's cmd_len >_<
        sh's clear_cmd // >_<
        ngl sh's cmd_len >_<
    "#;
    assert_eq!(run_ok(src), vec!["3", "0"]);
}

// ═══════════════════════════════════════════════════════════════════
//  3. Possessive method calls (10 tests)
// ═══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_possessive_01_simple_field_access() {
    let src = r#"
        drip P {uwu} d-_-b x >_< d-_-b y >_< {owo}
        jk p ~> P {| x: 10, y: 20 |} >_<
        ngl p's x >_<
        ngl p's y >_<
    "#;
    assert_eq!(run_ok(src), vec!["10", "20"]);
}

#[test]
pub(crate) fn test_possessive_02_method_call_no_args() {
    let src = r#"
        drip Obj {uwu} d-_-b val >_< {owo}
        lock_in Obj {uwu}
            cook get |me| ~> d-_-b {uwu} cooked my val >_< {owo}
        {owo}
        jk o ~> Obj {| val: 99 |} >_<
        ngl o's get // >_<
    "#;
    assert_eq!(run_ok(src), vec!["99"]);
}

#[test]
pub(crate) fn test_possessive_03_method_call_with_args() {
    let src = r#"
        drip Calc {uwu} d-_-b acc >_< {owo}
        lock_in Calc {uwu}
            cook add |me, d-_-b n| {uwu}
                my acc ~> my acc +_+ n >_<
            {owo}
        {owo}
        jk c ~> Calc {| acc: 0 |} >_<
        c's add 5 // >_<
        c's add 3 // >_<
        ngl c's acc >_<
    "#;
    assert_eq!(run_ok(src), vec!["8"]);
}

#[test]
pub(crate) fn test_possessive_04_my_keyword_self_field() {
    // `my` is sugar for self-field access inside satisfy blocks.
    let src = r#"
        drip Bag {uwu} d-_-b count >_< {owo}
        lock_in Bag {uwu}
            cook add_one |me| {uwu}
                my count ~> my count +_+ 1 >_<
            {owo}
            cook show |me| {uwu}
                ngl my count >_<
            {owo}
        {owo}
        jk b ~> Bag {| count: 10 |} >_<
        b's add_one // >_<
        b's show // >_<
    "#;
    assert_eq!(run_ok(src), vec!["11"]);
}

#[test]
pub(crate) fn test_possessive_05_chained_field_access() {
    let src = r#"
        drip A {uwu} d-_-b val >_< {owo}
        drip B {uwu} A inner >_< {owo}
        jk a ~> A {| val: 77 |} >_<
        jk b ~> B {| inner: a |} >_<
        ngl b's inner's val >_<
    "#;
    assert_eq!(run_ok(src), vec!["77"]);
}

#[test]
pub(crate) fn test_possessive_06_chained_method_calls() {
    let src = r#"
        drip Pair {uwu}
            d-_-b first >_<
            d-_-b second >_<
        {owo}

        lock_in Pair {uwu}
            cook sum |me| ~> d-_-b {uwu}
                cooked my first +_+ my second >_<
            {owo}
        {owo}

        drip Wrapper {uwu}
            Pair data >_<
        {owo}

        lock_in Wrapper {uwu}
            cook get_sum |me| ~> d-_-b {uwu}
                cooked my data's sum // >_<
            {owo}
        {owo}

        jk p ~> Pair {| first: 10, second: 20 |} >_<
        jk w ~> Wrapper {| data: p |} >_<
        ngl w's get_sum // >_<
    "#;
    assert_eq!(run_ok(src), vec!["30"]);
}

#[test]
pub(crate) fn test_possessive_07_chained_read_through_nested() {
    // Reading nested fields through chained possessives.
    let src = r#"
        drip Engine {uwu}
            d-_-b hp >_<
            d-_-b rpm >_<
        {owo}

        lock_in Engine {uwu}
            cook power |me| ~> d-_-b {uwu}
                cooked my hp *_* my rpm >_<
            {owo}
        {owo}

        drip Car {uwu}
            Engine engine >_<
            $_$ name >_<
        {owo}

        lock_in Car {uwu}
            cook total_power |me| ~> d-_-b {uwu}
                cooked my engine's power // >_<
            {owo}
            cook info |me| ~> $_$ {uwu}
                jk d-_-b p ~> my engine's power // >_<
                jk $_$ ps ~> p ~~~> $_$ >_<
                cooked my name o_o {{: }} o_o ps o_o {{hp}} >_<
            {owo}
        {owo}

        jk c ~> Car {| engine: Engine {| hp: 200, rpm: 3 |}, name: {{Turbo}} |} >_<
        ngl c's total_power // >_<
        ngl c's engine's hp >_<
        ngl c's info // >_<
    "#;
    assert_eq!(run_ok(src), vec!["600", "200", "Turbo: 600hp"]);
}

#[test]
pub(crate) fn test_possessive_08_method_result_in_expression() {
    // Using method call result in arithmetic — like head_x +_+ 1.
    let src = r#"
        drip Vec2 {uwu}
            d-_-b x >_<
            d-_-b y >_<
        {owo}

        lock_in Vec2 {uwu}
            cook get_x |me| ~> d-_-b {uwu} cooked my x >_< {owo}
            cook get_y |me| ~> d-_-b {uwu} cooked my y >_< {owo}
        {owo}

        jk v ~> Vec2 {| x: 5, y: 10 |} >_<
        ngl v's get_x // +_+ v's get_y // >_<
    "#;
    assert_eq!(run_ok(src), vec!["15"]);
}

#[test]
pub(crate) fn test_possessive_09_passing_struct_to_method() {
    // Like GameState.ate_food |me, Snake snake|.
    // Note: "pos" ends in s — needs bare apostrophe pos'
    let src = concat!(
        r#"
        drip Coord {uwu}
            d-_-b x >_<
            d-_-b y >_<
        {owo}

        drip Food {uwu}
            d-_-b fx >_<
            d-_-b fy >_<
        {owo}

        lock_in Food {uwu}
            cook is_eaten |me, Coord pt| ~> vibes {uwu}
                cooked pt's x "#,
        "=_=",
        r#" my fx &&> pt's y "#,
        "=_=",
        r#" my fy >_<
            {owo}
        {owo}

        jk food ~> Food {| fx: 10, fy: 20 |} >_<
        jk pt1 ~> Coord {| x: 10, y: 20 |} >_<
        jk pt2 ~> Coord {| x: 1, y: 1 |} >_<
        ngl food's is_eaten pt1 // >_<
        ngl food's is_eaten pt2 // >_<
    "#
    );
    assert_eq!(run_ok(src), vec!["love", "nah"]);
}

#[test]
pub(crate) fn test_possessive_10_method_call_with_kwargs_labels() {
    // Method calls with trailing labels — like canvas' putchar x col / y row // .
    let src = r#"
        drip Canvas {uwu}
            d-_-b last_col >_<
            d-_-b last_row >_<
            d-_-b last_ch >_<
        {owo}

        lock_in Canvas {uwu}
            cook putchar |me, d-_-b col, d-_-b row, d-_-b ch| {uwu}
                my last_col ~> col >_<
                my last_row ~> row >_<
                my last_ch ~> ch >_<
            {owo}
        {owo}

        jk cv ~> Canvas {| last_col: 0, last_row: 0, last_ch: 0 |} >_<
        cv's putchar 42 ch / 10 row / 5 col // >_<
        ngl cv's last_col >_<
        ngl cv's last_row >_<
        ngl cv's last_ch >_<
    "#;
    assert_eq!(run_ok(src), vec!["5", "10", "42"]);
}

// ═══════════════════════════════════════════════════════════════════
//  4. Kwargs and default values (10 tests)
// ═══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_kwargs_01_all_defaults_used() {
    // Like game_state_create called with no args.
    let src = r#"
        cook create |d-_-b speed lowkey 2000, d-_-b x lowkey 40, d-_-b y lowkey 6| {uwu}
            ngl speed >_<
            ngl x >_<
            ngl y >_<
        {owo}
        create // >_<
    "#;
    assert_eq!(run_trimmed(src), "2000\n40\n6");
}

#[test]
pub(crate) fn test_kwargs_02_override_first_default() {
    let src = r#"
        cook create |d-_-b speed lowkey 2000, d-_-b x lowkey 40| {uwu}
            ngl speed >_<
            ngl x >_<
        {owo}
        create 500 // >_<
    "#;
    assert_eq!(run_trimmed(src), "500\n40");
}

#[test]
pub(crate) fn test_kwargs_03_override_all_defaults() {
    let src = r#"
        cook create |d-_-b speed lowkey 2000, d-_-b x lowkey 40, d-_-b y lowkey 6| {uwu}
            ngl speed >_<
            ngl x >_<
            ngl y >_<
        {owo}
        create 100 / 10 / 20 // >_<
    "#;
    assert_eq!(run_trimmed(src), "100\n10\n20");
}

#[test]
pub(crate) fn test_kwargs_04_trailing_labels_reorder() {
    // Reorder args using trailing labels — like the kernel's named kwargs.
    let src = r#"
        cook draw |d-_-b x, d-_-b y, d-_-b ch, d-_-b attr| {uwu}
            ngl x >_<
            ngl y >_<
            ngl ch >_<
            ngl attr >_<
        {owo}
        draw 65 ch / 7 attr / 5 x / 10 y // >_<
    "#;
    assert_eq!(run_trimmed(src), "5\n10\n65\n7");
}

#[test]
pub(crate) fn test_kwargs_05_label_with_default_skip() {
    // Skip middle param via label — like render x / color // skipping y.
    let src = r#"
        cook render |d-_-b x, d-_-b y lowkey 0, d-_-b color lowkey 7| {uwu}
            ngl x >_<
            ngl y >_<
            ngl color >_<
        {owo}
        render 42 x / 3 color // >_<
    "#;
    assert_eq!(run_trimmed(src), "42\n0\n3");
}

#[test]
pub(crate) fn test_kwargs_06_mixed_positional_and_named() {
    // First arg positional, rest labeled.
    let src = r#"
        cook draw |d-_-b col, d-_-b row, d-_-b ch| {uwu}
            ngl col >_<
            ngl row >_<
            ngl ch >_<
        {owo}
        draw 5 / 42 ch / 10 row // >_<
    "#;
    assert_eq!(run_trimmed(src), "5\n10\n42");
}

#[test]
pub(crate) fn test_kwargs_07_string_default_value() {
    let src = r#"
        cook greet |$_$ name, $_$ greeting lowkey {{hello}}| {uwu}
            ngl greeting o_o {{ }} o_o name >_<
        {owo}
        greet {{world}} // >_<
    "#;
    assert_eq!(run_trimmed(src), "hello world");
}

#[test]
pub(crate) fn test_kwargs_08_bool_default_value() {
    let src = r#"
        cook check |vibes verbose lowkey nah| {uwu}
            vibe verbose {uwu}
                ngl {{verbose}} >_<
            {owo}
            mid {uwu}
                ngl {{quiet}} >_<
            {owo}
        {owo}
        check // >_<
        check love // >_<
    "#;
    assert_eq!(run_trimmed(src), "quiet\nverbose");
}

#[test]
pub(crate) fn test_kwargs_09_method_with_defaults() {
    let src = r#"
        drip Logger {uwu}
            $_$ prefix >_<
        {owo}

        lock_in Logger {uwu}
            cook log |me, $_$ msg, $_$ level lowkey {{INFO}}| {uwu}
                ngl my prefix o_o {{ [}} o_o level o_o {{] }} o_o msg >_<
            {owo}
        {owo}

        jk l ~> Logger {| prefix: {{APP}} |} >_<
        l's log {{started}} // >_<
        l's log {{failed}} / {{ERROR}} // >_<
    "#;
    assert_eq!(run_trimmed(src), "APP [INFO] started\nAPP [ERROR] failed");
}

#[test]
pub(crate) fn test_kwargs_10_error_duplicate_label() {
    let src = r#"
        cook foo |d-_-b x, d-_-b y| {uwu}
            ngl x >_<
        {owo}
        foo 1 x / 2 x // >_<
    "#;
    let err = run_err(src);
    assert!(!err.is_empty(), "Duplicate label should error");
}

// ═══════════════════════════════════════════════════════════════════
//  5. Const (og) declarations (5 tests)
// ═══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_const_01_basic_int_constant() {
    let src = r#"
        og d-_-b MAX_SIZE ~> 100 >_<
        ngl MAX_SIZE >_<
    "#;
    assert_eq!(run_ok(src), vec!["100"]);
}

#[test]
pub(crate) fn test_const_02_reassignment_fails() {
    let src = "og d-_-b VGA_WIDTH ~> 80 >_< VGA_WIDTH ~> 100 >_<";
    let err = run_err(src);
    assert!(
        err.contains("og")
            || err.contains("constant")
            || err.contains("stone")
            || err.contains("reassign"),
        "Error should mention constant/og, got: {err}"
    );
}

#[test]
pub(crate) fn test_const_03_multiple_consts_used_in_expression() {
    // Like the kernel uses VGA_WIDTH * VGA_HEIGHT * 2.
    let src = r#"
        og d-_-b W ~> 80 >_<
        og d-_-b H ~> 25 >_<
        ngl W *_* H *_* 2 >_<
    "#;
    assert_eq!(run_ok(src), vec!["4000"]);
}

#[test]
pub(crate) fn test_const_04_const_used_in_function() {
    let src = r#"
        og d-_-b OFFSET ~> 100 >_<
        cook shifted |d-_-b val| ~> d-_-b {uwu}
            cooked val +_+ OFFSET >_<
        {owo}
        ngl shifted 42 // >_<
    "#;
    assert_eq!(run_ok(src), vec!["142"]);
}

#[test]
pub(crate) fn test_const_05_const_used_in_condition() {
    // Like kernel: vibe my direction 69 DIR_UP.
    let src = concat!(
        r#"
        og d-_-b DIR_UP ~> 0 >_<
        og d-_-b DIR_DOWN ~> 1 >_<
        og d-_-b DIR_LEFT ~> 2 >_<
        og d-_-b DIR_RIGHT ~> 3 >_<

        jk d-_-b dir ~> DIR_RIGHT >_<
        vibe dir "#,
        "=_=",
        r#" DIR_UP {uwu} ngl {{up}} >_< {owo}
        hold dir "#,
        "=_=",
        r#" DIR_DOWN {uwu} ngl {{down}} >_< {owo}
        hold dir "#,
        "=_=",
        r#" DIR_LEFT {uwu} ngl {{left}} >_< {owo}
        hold dir "#,
        "=_=",
        r#" DIR_RIGHT {uwu} ngl {{right}} >_< {owo}
    "#
    );
    assert_eq!(run_ok(src), vec!["right"]);
}

// ═══════════════════════════════════════════════════════════════════
//  6. booty_call parsing (5 tests)
// ═══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_booty_call_01_empty_rust_block_parses() {
    parses_ok("jailbreak {{rust}} {uwu} {owo}");
}

#[test]
pub(crate) fn test_booty_call_02_with_function_declarations() {
    // Like kernel ffi.hr: multiple perform declarations inside booty_call.
    let src = r#"jailbreak {{rust}} {uwu}
    cook mem_write |d-_-b addr, d-_-b val| >_<
    cook mem_read |d-_-b addr| ~> d-_-b >_<
{owo}"#;
    parses_ok(src);
}

#[test]
pub(crate) fn test_booty_call_03_with_u8_like_signatures() {
    // Mimic kernel's hr_io_write_u8, hr_io_read_u8.
    let src = r#"jailbreak {{rust}} {uwu}
    cook io_write |d-_-b port, d-_-b val| >_<
    cook io_read |d-_-b port| ~> d-_-b >_<
    cook mem_write_u16 |d-_-b addr, d-_-b val| >_<
    cook mem_read_u16 |d-_-b addr| ~> d-_-b >_<
    cook mem_write_u8 |d-_-b addr, d-_-b val| >_<
    cook mem_read_u8 |d-_-b addr| ~> d-_-b >_<
{owo}"#;
    parses_ok(src);
}

#[test]
pub(crate) fn test_booty_call_04_missing_language_fails() {
    // booty_call without a language string should fail.
    parse_err("jailbreak {uwu} {owo}");
}

#[test]
pub(crate) fn test_booty_call_05_c_language_block_parses() {
    let src = r#"jailbreak {{c}} {uwu}
    cook c_malloc |d-_-b size| ~> d-_-b >_<
    cook c_free |d-_-b ptr| >_<
{owo}"#;
    parses_ok(src);
}

// ═══════════════════════════════════════════════════════════════════
//  7. Complex expressions (10 tests)
// ═══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_expr_01_bitwise_xor_shift_combo() {
    // Kernel RNG uses: state ^> (state <<> 13).
    let src = r#"
        jk d-_-b state ~> 42069 >_<
        state ~> state ^> (state <<> 13) >_<
        ngl state >_<
    "#;
    let out = run_ok(src);
    assert!(!out.is_empty(), "Should produce output");
    // Verify it's a valid integer
    let val: i64 = out[0].parse().expect("Should be a number");
    assert_ne!(val, 42069, "XOR-shift should change the value");
}

#[test]
pub(crate) fn test_expr_02_compound_arithmetic() {
    // Like VGA offset calc: (row * width + col) * 2.
    let src = r#"
        og d-_-b W ~> 80 >_<
        og d-_-b BASE ~> 753664 >_<
        fr d-_-b row ~> 5 >_<
        fr d-_-b col ~> 10 >_<
        fr d-_-b offset ~> BASE +_+ (row *_* W +_+ col) *_* 2 >_<
        ngl offset >_<
    "#;
    // 753664 + (5*80 + 10) * 2 = 753664 + 820 = 754484
    assert_eq!(run_ok(src), vec!["754484"]);
}

#[test]
pub(crate) fn test_expr_03_modulo_and_addition() {
    // Like RNG range: lo + (raw % (hi - lo)).
    let src = r#"
        fr d-_-b lo ~> 5 >_<
        fr d-_-b hi ~> 15 >_<
        fr d-_-b raw ~> 42 >_<
        ngl lo +_+ (raw %_% (hi -_- lo)) >_<
    "#;
    // 5 + (42 % 10) = 5 + 2 = 7
    assert_eq!(run_ok(src), vec!["7"]);
}

#[test]
pub(crate) fn test_expr_04_logical_or_chain() {
    // Like wall collision: hx <=3 PLAY_X ||> hx >=/3 (PLAY_X + PLAY_W - 1).
    let src = r#"
        fr d-_-b hx ~> 0 >_<
        fr d-_-b left ~> 1 >_<
        fr d-_-b right ~> 78 >_<
        ngl hx <=3 left ||> hx <=/3 right >_<
    "#;
    // 0 <= 1 is true → love
    assert_eq!(run_ok(src), vec!["love"]);
}

#[test]
pub(crate) fn test_expr_05_logical_and_equality() {
    // Like collision: hx 69 _sx &&> hy 69 _sy.
    let src = concat!(
        r#"
        fr d-_-b hx ~> 10 >_<
        fr d-_-b hy ~> 20 >_<
        fr d-_-b sx ~> 10 >_<
        fr d-_-b sy ~> 20 >_<
        ngl hx "#,
        "=_=",
        r#" sx &&> hy "#,
        "=_=",
        r#" sy >_<
    "#
    );
    assert_eq!(run_ok(src), vec!["love"]);
}

#[path = "submodules/kernel_features_tests_p2.rs"]
mod kernel_features_tests_p2;
