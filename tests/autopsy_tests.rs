use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

/// Executes HR-Lang source and returns captured output lines.
fn run_hr(src: &str) -> Vec<String> {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("interpreter failed");
    env.get_output().to_vec()
}

#[test]
fn test_autopsy_example_spec_program() {
    // Example from Autopsy spec: `..;...;...`
    // Cycles registers and increments.
    let src = concat!(
        r#"
cook autopsy_run |d-_-b program_addr, d-_-b program_len, d-_-b max_steps| ~> d-_-b {uwu}
    jk d-_-b reg0 ~> 0 >_<
    jk d-_-b reg1 ~> 0 >_<
    jk d-_-b reg2 ~> 0 >_<
    jk d-_-b reg3 ~> 0 >_<
    jk d-_-b cur ~> 0 >_<
    jk d-_-b ip ~> 0 >_<
    jk d-_-b step ~> 0 >_<

    doomscroll step <3 max_steps {uwu}
        jk d-_-b inst ~> 67 (program_addr +_+ ip *_* 2) >_<

        vibe inst "#,
        "=_=",
        r#" 46 {uwu}
            vibe cur "#,
        "=_=",
        r#" 0 {uwu} reg0 ~> reg0 +_+ 1 >_< {owo}
            vibe cur "#,
        "=_=",
        r#" 1 {uwu} reg1 ~> reg1 +_+ 1 >_< {owo}
            vibe cur "#,
        "=_=",
        r#" 2 {uwu} reg2 ~> reg2 +_+ 1 >_< {owo}
            vibe cur "#,
        "=_=",
        r#" 3 {uwu} reg3 ~> reg3 +_+ 1 >_< {owo}
            ip ~> (ip +_+ 2) %_% program_len >_<
        {owo}

        vibe inst "#,
        "=_=",
        r#" 59 {uwu}
            jk d-_-b cur_val ~> 0 >_<
            vibe cur "#,
        "=_=",
        r#" 0 {uwu} cur_val ~> reg0 >_< {owo}
            vibe cur "#,
        "=_=",
        r#" 1 {uwu} cur_val ~> reg1 >_< {owo}
            vibe cur "#,
        "=_=",
        r#" 2 {uwu} cur_val ~> reg2 >_< {owo}
            vibe cur "#,
        "=_=",
        r#" 3 {uwu} cur_val ~> reg3 >_< {owo}

            vibe cur_val "#,
        "=_=",
        r#" 0 {uwu}
                ip ~> (ip +_+ 3) %_% program_len >_<
            {owo} mid {uwu}
                vibe cur "#,
        "=_=",
        r#" 0 {uwu} reg0 ~> reg0 -_- 1 >_< {owo}
                vibe cur "#,
        "=_=",
        r#" 1 {uwu} reg1 ~> reg1 -_- 1 >_< {owo}
                vibe cur "#,
        "=_=",
        r#" 2 {uwu} reg2 ~> reg2 -_- 1 >_< {owo}
                vibe cur "#,
        "=_=",
        r#" 3 {uwu} reg3 ~> reg3 -_- 1 >_< {owo}
                ip ~> (ip +_+ 2) %_% program_len >_<
            {owo}
            cur ~> (cur +_+ 1) %_% 4 >_<
        {owo}
        step ~> step +_+ 1 >_<
    {owo}

    cooked reg2 >_<
{owo}

    10000 1337 46 >_<
    10002 1337 46 >_<
    10004 1337 59 >_<
    10006 1337 46 >_<
    10008 1337 46 >_<
    10010 1337 46 >_<
    10012 1337 59 >_<
    10014 1337 46 >_<
    10016 1337 46 >_<
    10018 1337 46 >_<

    jk d-_-b res ~> autopsy_run 10000 / 10 / 50 // >_<
    ngl res >_<
"#
    );
    let output = run_hr(src);
    assert!(!output.is_empty());
}

#[test]
fn test_autopsy_crackme_1337_solver() {
    // Solves target [1, 3, 3, 7] using `.....;;;.;.`
    let src = concat!(
        r#"
cook autopsy_check |d-_-b program_addr, d-_-b program_len, d-_-b max_steps| ~> d-_-b {uwu}
    jk d-_-b reg0 ~> 0 >_<
    jk d-_-b reg1 ~> 0 >_<
    jk d-_-b reg2 ~> 0 >_<
    jk d-_-b reg3 ~> 0 >_<
    jk d-_-b cur ~> 0 >_<
    jk d-_-b ip ~> 0 >_<
    jk d-_-b step ~> 0 >_<

    doomscroll step <3 max_steps {uwu}
        jk d-_-b inst ~> 67 (program_addr +_+ ip *_* 2) >_<

        vibe inst "#,
        "=_=",
        r#" 46 {uwu}
            vibe cur "#,
        "=_=",
        r#" 0 {uwu} reg0 ~> reg0 +_+ 1 >_< {owo}
            vibe cur "#,
        "=_=",
        r#" 1 {uwu} reg1 ~> reg1 +_+ 1 >_< {owo}
            vibe cur "#,
        "=_=",
        r#" 2 {uwu} reg2 ~> reg2 +_+ 1 >_< {owo}
            vibe cur "#,
        "=_=",
        r#" 3 {uwu} reg3 ~> reg3 +_+ 1 >_< {owo}
            ip ~> (ip +_+ 2) %_% program_len >_<
        {owo}

        vibe inst "#,
        "=_=",
        r#" 59 {uwu}
            jk d-_-b cur_val ~> 0 >_<
            vibe cur "#,
        "=_=",
        r#" 0 {uwu} cur_val ~> reg0 >_< {owo}
            vibe cur "#,
        "=_=",
        r#" 1 {uwu} cur_val ~> reg1 >_< {owo}
            vibe cur "#,
        "=_=",
        r#" 2 {uwu} cur_val ~> reg2 >_< {owo}
            vibe cur "#,
        "=_=",
        r#" 3 {uwu} cur_val ~> reg3 >_< {owo}

            vibe cur_val "#,
        "=_=",
        r#" 0 {uwu}
                ip ~> (ip +_+ 3) %_% program_len >_<
            {owo} mid {uwu}
                vibe cur "#,
        "=_=",
        r#" 0 {uwu} reg0 ~> reg0 -_- 1 >_< {owo}
                vibe cur "#,
        "=_=",
        r#" 1 {uwu} reg1 ~> reg1 -_- 1 >_< {owo}
                vibe cur "#,
        "=_=",
        r#" 2 {uwu} reg2 ~> reg2 -_- 1 >_< {owo}
                vibe cur "#,
        "=_=",
        r#" 3 {uwu} reg3 ~> reg3 -_- 1 >_< {owo}
                ip ~> (ip +_+ 2) %_% program_len >_<
            {owo}
            cur ~> (cur +_+ 1) %_% 4 >_<
        {owo}

        vibe reg0 "#,
        "=_=",
        r#" 1 {uwu}
            vibe reg1 "#,
        "=_=",
        r#" 3 {uwu}
                vibe reg2 "#,
        "=_=",
        r#" 3 {uwu}
                    vibe reg3 "#,
        "=_=",
        r#" 7 {uwu}
                        cooked 1 >_<
                    {owo}
                {owo}
            {owo}
        {owo}

        step ~> step +_+ 1 >_<
    {owo}

    cooked 0 >_<
{owo}

~//~ Load `.....;;;.;.` (length 11)
~//~ 46 = ., 59 = ;
20000 1337 46 >_<
20002 1337 46 >_<
20004 1337 46 >_<
20006 1337 46 >_<
20008 1337 46 >_<
20010 1337 59 >_<
20012 1337 59 >_<
20014 1337 59 >_<
20016 1337 46 >_<
20018 1337 59 >_<
20020 1337 46 >_<

jk d-_-b solved ~> autopsy_check 20000 / 11 / 500 // >_<
vibe solved "#,
        "=_=",
        r#" 1 {uwu}
    ngl {{SOLVED_1337}} >_<
{owo} mid {uwu}
    ngl {{FAILED}} >_<
{owo}
"#
    );
    let output = run_hr(src);
    assert_eq!(output, vec!["SOLVED_1337"]);
}

#[test]
fn test_aurora_optical_lattice_solver() {
    let src = concat!(
        r#"
cook get_aurora_color |d-_-b phase| ~> d-_-b {uwu}
    jk d-_-b idx ~> phase %_% 4 >_<
    vibe idx "#,
        "=_=",
        r#" 0 {uwu} cooked 238 >_< {owo}
    vibe idx "#,
        "=_=",
        r#" 1 {uwu} cooked 3808 >_< {owo}
    vibe idx "#,
        "=_=",
        r#" 2 {uwu} cooked 3598 >_< {owo}
    cooked 226 >_<
{owo}

cook hr_aurora_tick |d-_-b frame, d-_-b player_x, d-_-b player_y, d-_-b pad| ~> d-_-b {uwu}
    jk d-_-b stage ~> 67 30000 >_<

    jk d-_-b current_pillar ~> 99 >_<
    vibe player_x <=/3 266 {uwu}
        vibe player_x <=3 270 {uwu}
            current_pillar ~> 0 >_<
        {owo}
    {owo}
    vibe player_x <=/3 272 {uwu}
        vibe player_x <=3 276 {uwu}
            current_pillar ~> 1 >_<
        {owo}
    {owo}
    vibe player_x <=/3 278 {uwu}
        vibe player_x <=3 282 {uwu}
            current_pillar ~> 2 >_<
        {owo}
    {owo}
    vibe player_x <=/3 284 {uwu}
        vibe player_x <=3 288 {uwu}
            current_pillar ~> 3 >_<
        {owo}
    {owo}

    vibe current_pillar "#,
        "=_=",
        r#" stage {uwu}
        stage ~> stage +_+ 1 >_<
        30000 1337 stage >_<
        vibe stage "#,
        "=_=",
        r#" 4 {uwu}
            30002 1337 1 >_<
            cooked 1 >_<
        {owo}
    {owo}

    cooked (67 30002) >_<
{owo}

~//~ Initialize stage and solved flags in RAM
30000 1337 0 >_<
30002 1337 0 >_<

~//~ Player spawns at 268 (Pillar 0) -> stage becomes 1
hr_aurora_tick 0 / 268 / 312 / 0 // >_<

~//~ Player skates right to Pillar 1 (274) -> stage becomes 2
hr_aurora_tick 10 / 274 / 312 / 0 // >_<

~//~ Player skates right to Pillar 2 (280) -> stage becomes 3
hr_aurora_tick 20 / 280 / 312 / 0 // >_<

~//~ Player skates right to Pillar 3 (286) -> stage becomes 4 (SOLVED!)
jk d-_-b res ~> hr_aurora_tick 30 / 286 / 312 / 0 // >_<

vibe res "#,
        "=_=",
        r#" 1 {uwu}
    ngl {{AURORA_SOLVED}} >_<
{owo} mid {uwu}
    ngl {{FAILED}} >_<
{owo}
"#
    );
    let output = run_hr(src);
    assert_eq!(output, vec!["AURORA_SOLVED"]);
}
