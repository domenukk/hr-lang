use super::*;

#[test]
fn test_expr_06_nested_parenthesized() {
    let src = r#"
        ngl ((3 +_+ 4) *_* (2 -_- 1)) +_+ 5 >_<
    "#;
    // (7 * 1) + 5 = 12
    assert_eq!(run_ok(src), vec!["12"]);
}

#[test]
fn test_expr_07_string_concat_chain() {
    // Like kernel: {{HR-Snake v2.0}}.
    let src = r#"
        jk $_$ name ~> {{HR}} o_o {{-}} o_o {{Snake}} o_o {{ v}} o_o {{2.0}} >_<
        ngl name >_<
    "#;
    assert_eq!(run_ok(src), vec!["HR-Snake v2.0"]);
}

#[test]
fn test_expr_08_comparison_less_than_and_greater_than() {
    let src = r#"
        ngl 3 <3 5 >_<
        ngl 10 </3 5 >_<
        ngl 5 <=3 5 >_<
        ngl 5 <=/3 5 >_<
    "#;
    assert_eq!(run_ok(src), vec!["love", "love", "love", "love"]);
}

#[test]
fn test_expr_09_bitwise_and_or() {
    let src = r#"
        ngl 0b1100 &> 0b1010 >_<
        ngl 0b1100 |> 0b1010 >_<
        ngl 0b1100 ^> 0b1010 >_<
    "#;
    assert_eq!(run_ok(src), vec!["8", "14", "6"]);
}

#[test]
fn test_expr_10_shift_operations() {
    // Like kernel RNG: state <<> 13, state <>> 17, state <<> 5.
    let src = r#"
        ngl 1 <<> 4 >_<
        ngl 256 <>> 4 >_<
    "#;
    assert_eq!(run_ok(src), vec!["16", "16"]);
}

// ═══════════════════════════════════════════════════════════════════
//  8. Struct/method integration (5 tests)
// ═══════════════════════════════════════════════════════════════════

#[test]
fn test_struct_01_complex_struct_with_multiple_types() {
    // Mixed field types — like Snake with length (int) and segments.
    let src = r#"
        drip GameState {uwu}
            d-_-b score >_<
            d-_-b speed >_<
            d-_-b food_x >_<
            d-_-b food_y >_<
            d-_-b game_over >_<
        {owo}

        lock_in GameState {uwu}
            cook on_eat |me| {uwu}
                my score ~> my score +_+ 10 >_<
                vibe my speed </3 300 {uwu}
                    my speed ~> my speed -_- my speed /_/ 10 >_<
                {owo}
            {owo}
        {owo}

        jk g ~> GameState {| score: 0, speed: 2000, food_x: 40, food_y: 6, game_over: 0 |} >_<
        g's on_eat // >_<
        g's on_eat // >_<
        ngl g's score >_<
        ngl g's speed >_<
    "#;
    assert_eq!(run_ok(src), vec!["20", "1620"]);
    // speed: 2000 -> 2000 - 200 = 1800 -> 1800 - 180 = 1620
}

#[test]
fn test_struct_02_while_loop_with_methods() {
    // Simulate game loop with brainrot.
    let src = r#"
        drip Runner {uwu}
            d-_-b steps >_<
            d-_-b pos >_<
        {owo}

        lock_in Runner {uwu}
            cook step |me| {uwu}
                my pos ~> my pos +_+ 1 >_<
                my steps ~> my steps +_+ 1 >_<
            {owo}
        {owo}

        jk r ~> Runner {| steps: 0, pos: 0 |} >_<
        doomscroll r's pos <3 5 {uwu}
            r's step // >_<
        {owo}
        ngl r's steps >_<
        ngl r's pos >_<
    "#;
    assert_eq!(run_ok(src), vec!["5", "5"]);
}

#[test]
fn test_struct_03_method_with_vibe_check() {
    // Method uses conditional logic — like execute_cmd.
    let src = concat!(
        r#"
        drip Dispatcher {uwu}
            d-_-b mode >_<
        {owo}

        lock_in Dispatcher {uwu}
            cook dispatch |me, d-_-b cmd| ~> $_$ {uwu}
                vibe cmd "#,
        "=_=",
        r#" 1 {uwu}
                    cooked {{snake}} >_<
                {owo}
                hold cmd "#,
        "=_=",
        r#" 2 {uwu}
                    cooked {{calc}} >_<
                {owo}
                mid {uwu}
                    cooked {{unknown}} >_<
                {owo}
            {owo}
        {owo}

        jk d ~> Dispatcher {| mode: 0 |} >_<
        ngl d's dispatch 1 // >_<
        ngl d's dispatch 2 // >_<
        ngl d's dispatch 99 // >_<
    "#
    );
    assert_eq!(run_ok(src), vec!["snake", "calc", "unknown"]);
}

#[test]
fn test_struct_04_string_literal_in_method() {
    // Using {{ }} brace strings in methods.
    let src = r#"
        drip UI {uwu} {owo}

        lock_in UI {uwu}
            cook banner |me| ~> $_$ {uwu}
                cooked {{=== GAME OVER ===}} >_<
            {owo}
            cook status |me, d-_-b score| ~> $_$ {uwu}
                jk $_$ s ~> score ~~~> $_$ >_<
                cooked {{Score: }} o_o s >_<
            {owo}
        {owo}

        jk ui ~> UI {||} >_<
        ngl ui's banner // >_<
        ngl ui's status 42 // >_<
    "#;
    assert_eq!(run_ok(src), vec!["=== GAME OVER ===", "Score: 42"]);
}

#[test]
fn test_struct_05_method_calls_free_function() {
    // Methods calling free functions — like VGA calling delay.
    let src = r#"
        cook compute |d-_-b x, d-_-b y| ~> d-_-b {uwu}
            cooked x *_* y +_+ 1 >_<
        {owo}

        drip Processor {uwu}
            d-_-b base >_<
        {owo}

        lock_in Processor {uwu}
            cook process |me, d-_-b val| ~> d-_-b {uwu}
                cooked compute my base / val // >_<
            {owo}
        {owo}

        jk p ~> Processor {| base: 10 |} >_<
        ngl p's process 5 // >_<
    "#;
    // compute(10, 5) = 10*5+1 = 51
    assert_eq!(run_ok(src), vec!["51"]);
}

// ═══════════════════════════════════════════════════════════════════
//  Bonus: Full kernel-pattern integration tests
// ═══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_mini_snake_game_loop() {
    // Simplified version of the kernel's snake game logic.
    let src = concat!(
        r#"
        og d-_-b DIR_UP ~> 0 >_<
        og d-_-b DIR_DOWN ~> 1 >_<
        og d-_-b DIR_LEFT ~> 2 >_<
        og d-_-b DIR_RIGHT ~> 3 >_<

        drip Snake {uwu}
            d-_-b x >_<
            d-_-b y >_<
            d-_-b length >_<
            d-_-b direction >_<
        {owo}

        cook snake_create || ~> Snake {uwu}
            cooked Snake {| x: 40, y: 12, length: 3, direction: DIR_RIGHT |} >_<
        {owo}

        lock_in Snake {uwu}
            cook advance |me| {uwu}
                vibe my direction "#,
        "=_=",
        r#" DIR_UP    {uwu} my y ~> my y -_- 1 >_< {owo}
                vibe my direction "#,
        "=_=",
        r#" DIR_DOWN  {uwu} my y ~> my y +_+ 1 >_< {owo}
                vibe my direction "#,
        "=_=",
        r#" DIR_LEFT  {uwu} my x ~> my x -_- 1 >_< {owo}
                vibe my direction "#,
        "=_=",
        r#" DIR_RIGHT {uwu} my x ~> my x +_+ 1 >_< {owo}
            {owo}

            cook grow |me| {uwu}
                my length ~> my length +_+ 1 >_<
            {owo}

            cook reset |me| {uwu}
                my x ~> 40 >_<
                my y ~> 12 >_<
                my length ~> 3 >_<
                my direction ~> DIR_RIGHT >_<
            {owo}
        {owo}

        jk s ~> snake_create // >_<
        s's advance // >_<
        s's advance // >_<
        ngl s's x >_<
        ngl s's y >_<

        s's direction ~> DIR_DOWN >_<
        s's advance // >_<
        ngl s's y >_<

        s's grow // >_<
        ngl s's length >_<

        s's reset // >_<
        ngl s's x >_<
    "#
    );
    assert_eq!(
        run_ok(src),
        vec![
            "42", // x after 2 RIGHT moves
            "12", // y unchanged
            "13", // y after 1 DOWN move
            "4",  // length after grow
            "40", // x after reset
        ]
    );
}

#[test]
fn test_integration_mini_shell_dispatcher() {
    // Simplified version of kernel's shell command dispatch.
    let src = concat!(
        r#"
        og d-_-b APP_SHELL ~> 0 >_<
        og d-_-b APP_SNAKE ~> 1 >_<
        og d-_-b APP_CALC ~> 2 >_<

        drip Shell {uwu}
            d-_-b active_app >_<
        {owo}

        cook shell_create || ~> Shell {uwu}
            cooked Shell {| active_app: APP_SHELL |} >_<
        {owo}

        lock_in Shell {uwu}
            cook execute |me, $_$ cmd| ~> d-_-b {uwu}
                vibe cmd "#,
        "=_=",
        r#" {{snake}} {uwu}
                    cooked APP_SNAKE >_<
                {owo}
                hold cmd "#,
        "=_=",
        r#" {{calc}} {uwu}
                    cooked APP_CALC >_<
                {owo}
                mid {uwu}
                    cooked APP_SHELL >_<
                {owo}
            {owo}
        {owo}

        jk sh ~> shell_create // >_<
        ngl sh's execute {{snake}} // >_<
        ngl sh's execute {{calc}} // >_<
        ngl sh's execute {{unknown}} // >_<
    "#
    );
    assert_eq!(run_ok(src), vec!["1", "2", "0"]);
}

#[test]
fn test_integration_kink_with_factory_and_consts() {
    // Combine all kernel patterns: og + kink + satisfy + factory + kwargs.
    let src = r#"
        og d-_-b DEFAULT_ATTR ~> 15 >_<

        aura Renderable {uwu}
            cook render |me, d-_-b attr| {uwu} {owo}
        {owo}

        drip Sprite {uwu}
            d-_-b x >_<
            d-_-b y >_<
            d-_-b ch >_<
            d-_-b rendered >_<
        {owo}

        cook sprite_create |d-_-b x lowkey 0, d-_-b y lowkey 0, d-_-b ch lowkey 42| ~> Sprite {uwu}
            cooked Sprite {| x: x, y: y, ch: ch, rendered: 0 |} >_<
        {owo}

        lock_in Sprite's Renderable {uwu}
            cook render |me, d-_-b attr| {uwu}
                my rendered ~> my rendered +_+ 1 >_<
            {owo}
        {owo}

        jk s1 ~> sprite_create // >_<
        jk s2 ~> sprite_create 10 x / 5 y // >_<

        s1's render DEFAULT_ATTR // >_<
        s2's render DEFAULT_ATTR // >_<
        s2's render DEFAULT_ATTR // >_<

        ngl s1's rendered >_<
        ngl s2's rendered >_<
        ngl s2's x >_<
        ngl s1's ch >_<
    "#;
    assert_eq!(run_ok(src), vec!["1", "2", "10", "42"]);
}
