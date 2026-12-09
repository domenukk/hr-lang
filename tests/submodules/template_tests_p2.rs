use super::*;

#[test]
fn test_r9_blank_touch_flex_pipeline() {
    // Test 2: rizz' blank + rizz' put_on + rizz' flex produces correct output
    let src = r#"
        jk tmpl_src ~> {{{
---
params:
  - greeting = str
  - target = str
---
{{ greeting }}, {{ target }}!
        }}} >_<
        jk tmpl ~> rizz' ayo tmpl_src // >_<
        vibe_check tmpl {uwu}
            |> nice(t) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{greeting}} / {{Hey}} // >_<
                rizz' put_on ctx / {{target}} / {{HR-Lang}} // >_<
                jk result ~> rizz' flex t / ctx // >_<
                ngl result >_<
                rizz' dump ctx // >_<
                rizz' dump t // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert!(
        out[0].contains("Hey, HR-Lang!"),
        "Expected 'Hey, HR-Lang!', got: {}",
        out[0]
    );
}

#[test]
fn test_r9_default_parameter_values() {
    // Test 3: Default parameter values work (param = str := default_val)
    let src = r#"
        jk tmpl_src ~> {{{
---
params:
  - name = str
  - greeting = str := "Howdy"
---
{{ greeting }} {{ name }}!
        }}} >_<
        jk tmpl ~> rizz' ayo tmpl_src // >_<
        vibe_check tmpl {uwu}
            |> nice(t) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{name}} / {{Partner}} // >_<
                ~//~ Don't set greeting — should use default "Howdy"
                jk result ~> rizz' flex t / ctx // >_<
                ngl result >_<
                rizz' dump ctx // >_<
                rizz' dump t // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert!(
        out[0].contains("Howdy Partner!"),
        "Expected 'Howdy Partner!', got: {}",
        out[0]
    );
}

#[test]
fn test_r9_bad_template_no_frontmatter_produces_error() {
    // Test 4: Bad templates (no frontmatter) produce clear errors
    let src = r#"
        jk bad_src ~> {{{This has no frontmatter at all}}} >_<
        jk result ~> rizz' ayo bad_src // >_<
        vibe_check result {uwu}
            |> nice(_) => ngl {{unexpected success}} >_< xD
            |> dang(e) => ngl {{correctly rejected}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["correctly rejected"]);
}

#[test]
fn test_r9_template_reuse_with_different_contexts() {
    // Test 5: Template reuse with different contexts works
    let src = r#"
        jk tmpl_src ~> {{{
---
params:
  - item = str
  - price = str
---
{{ item }}: ${{ price }}
        }}} >_<
        jk tmpl ~> rizz' ayo tmpl_src // >_<
        vibe_check tmpl {uwu}
            |> nice(t) => {uwu}
                ~//~ First render
                jk ctx1 ~> rizz' blank // >_<
                rizz' put_on ctx1 / {{item}} / {{Coffee}} // >_<
                rizz' put_on ctx1 / {{price}} / {{5}} // >_<
                jk r1 ~> rizz' flex t / ctx1 // >_<
                ngl r1 >_<
                rizz' dump ctx1 // >_<

                ~//~ Second render with different values
                jk ctx2 ~> rizz' blank // >_<
                rizz' put_on ctx2 / {{item}} / {{Tea}} // >_<
                rizz' put_on ctx2 / {{price}} / {{3}} // >_<
                jk r2 ~> rizz' flex t / ctx2 // >_<
                ngl r2 >_<
                rizz' dump ctx2 // >_<

                rizz' dump t // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out.len(), 2, "Expected 2 outputs, got: {:?}", out);
    assert!(
        out[0].contains("Coffee: $5"),
        "First render should contain 'Coffee: $5', got: {}",
        out[0]
    );
    assert!(
        out[1].contains("Tea: $3"),
        "Second render should contain 'Tea: $3', got: {}",
        out[1]
    );
}

#[test]
fn test_r9_peek_at_returns_template_declarations() {
    // Test 6: rizz' peek_at returns template declarations with types and defaults
    let src = r#"
        jk tmpl_src ~> {{{
---
params:
  - username = str
  - score = int
  - title = str := "Untitled"
---
{{ username }}: {{ title }} ({{ score }})
        }}} >_<
        jk tmpl ~> rizz' ayo tmpl_src // >_<
        vibe_check tmpl {uwu}
            |> nice(t) => {uwu}
                jk info ~> rizz' peek_at t // >_<
                ngl info >_<
                rizz' dump t // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert!(
        out[0].contains("username"),
        "peek_at should list 'username' param, got: {}",
        out[0]
    );
    assert!(
        out[0].contains("score"),
        "peek_at should list 'score' param, got: {}",
        out[0]
    );
    assert!(
        out[0].contains("title"),
        "peek_at should list 'title' param, got: {}",
        out[0]
    );
    assert!(
        out[0].contains("Param count: 3"),
        "peek_at should report 3 params, got: {}",
        out[0]
    );
    assert!(
        out[0].contains("Untitled"),
        "peek_at should show default value 'Untitled', got: {}",
        out[0]
    );
}

#[test]
fn test_r9_blank_full_creates_context_with_defaults() {
    // Test 7: rizz' blank_full creates context with defaults
    let src = r#"
        jk tmpl_src ~> {{{
---
params:
  - name = str
  - role = str := "Engineer"
  - level = int := 5
---
{{ name }} ({{ role }}, L{{ level }})
        }}} >_<
        jk tmpl ~> rizz' ayo tmpl_src // >_<
        vibe_check tmpl {uwu}
            |> nice(t) => {uwu}
                ~//~ blank_full pre-fills defaults
                jk ctx ~> rizz' blank_full t // >_<
                ~//~ Only set name — role and level should use defaults
                rizz' put_on ctx / {{name}} / {{Alice}} // >_<
                jk result ~> rizz' flex t / ctx // >_<
                ngl result >_<
                rizz' dump ctx // >_<
                rizz' dump t // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert!(
        out[0].contains("Alice"),
        "Expected 'Alice', got: {}",
        out[0]
    );
    assert!(
        out[0].contains("Engineer"),
        "Expected default 'Engineer', got: {}",
        out[0]
    );
    assert!(
        out[0].contains("L5"),
        "Expected default 'L5', got: {}",
        out[0]
    );
}

#[test]
fn test_r9_template_literal_source_correctly_captured() {
    // Test 8: Template literal source is correctly captured from {{{ }}}
    // and passed to ayo without extra whitespace mangling
    let _src = r#"
        jk tmpl_src ~> {{{
---
params:
  - x = str
---
Value: {{ x }}
        }}} >_<
        ~//~ The template literal should be a string containing the frontmatter
        jk contains_params ~> tmpl_src vibes_with {{params:}} >_<
        ngl contains_params >_<
        jk contains_placeholder ~> tmpl_src vibes_with {{{{ x }}}} >_<
        ngl contains_placeholder >_<
    "#;
    // We need a different approach - check if the source string looks right
    // by feeding it to ayo and rendering successfully
    let src2 = r#"
        jk tmpl_src ~> {{{
---
params:
  - x = str
---
[{{ x }}]
        }}} >_<
        jk tmpl ~> rizz' ayo tmpl_src // >_<
        vibe_check tmpl {uwu}
            |> nice(t) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{x}} / {{CAPTURED}} // >_<
                jk result ~> rizz' flex t / ctx // >_<
                ngl result >_<
                rizz' dump ctx // >_<
                rizz' dump t // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src2);
    assert!(
        out[0].contains("[CAPTURED]"),
        "Template literal source should be captured correctly and renderable, got: {}",
        out[0]
    );
}

#[test]
fn test_r9_multi_param_template_with_int_values() {
    // Test 9: Multiple params including non-string values rendered through the pipeline
    let src = r#"
        jk tmpl_src ~> {{{
---
params:
  - name = str
  - count = int
  - active = bool
---
{{ name }} has {{ count }} items (active: {{ active }})
        }}} >_<
        jk tmpl ~> rizz' ayo tmpl_src // >_<
        vibe_check tmpl {uwu}
            |> nice(t) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{name}} / {{Bob}} // >_<
                rizz' put_on ctx / {{count}} / 7 // >_<
                rizz' put_on ctx / {{active}} / love // >_<
                jk result ~> rizz' flex t / ctx // >_<
                ngl result >_<
                rizz' dump ctx // >_<
                rizz' dump t // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert!(out[0].contains("Bob"), "Expected 'Bob', got: {}", out[0]);
    assert!(
        out[0].contains("7"),
        "Expected '7' for count, got: {}",
        out[0]
    );
    assert!(
        out[0].contains("true"),
        "Expected 'true' for active (PT uses standard booleans), got: {}",
        out[0]
    );
}

#[test]
fn test_r9_flex_raw_lenient_rendering_with_template_literal() {
    // Test 10: flex_raw allows missing params without error (lenient mode)
    // Note: prompt-templates requires all declared params to be referenced in the body
    // or have `allow_unused: true`. Use allow_unused here.
    let src = r#"
        jk tmpl_src ~> {{{
---
allow_unused: true
params:
  - required = str
  - optional = str := "none"
---
Got: {{ required }}
        }}} >_<
        jk tmpl ~> rizz' ayo tmpl_src // >_<
        vibe_check tmpl {uwu}
            |> nice(t) => {uwu}
                jk ctx ~> rizz' blank // >_<
                rizz' put_on ctx / {{required}} / {{yes}} // >_<
                ~//~ Don't set "optional" — flex_raw should still work
                jk result ~> rizz' flex_raw t / ctx // >_<
                ngl result >_<
                rizz' dump ctx // >_<
                rizz' dump t // >_<
            {owo} xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert!(
        out[0].contains("Got: yes"),
        "flex_raw should render with available params, got: {}",
        out[0]
    );
}
