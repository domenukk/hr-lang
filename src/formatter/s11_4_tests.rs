use super::*;

#[test]
fn test_build_comment_map_groups_comments() {
    let src = "~//~ hello\ncook main || {uwu} {owo}\n~//~ bye\n";
    let map = build_comment_map(src);
    assert_eq!(map.len(), 2);
    assert_eq!(map[0].0, 2);
    assert_eq!(map[0].1, vec!["~//~ hello"]);
    assert_eq!(map[1].1, vec!["~//~ bye"]);
}

#[test]
fn test_normalize_blank_lines_collapses_triples() {
    let input = "a\n\n\n\nb\n";
    let result = normalize_blank_lines(input);
    assert_eq!(result, "a\n\nb\n");
}

#[test]
fn test_format_type_primitives() {
    assert_eq!(format_type(&HrType::Int), "d-_-b");
    assert_eq!(format_type(&HrType::Str), "$_$");
    assert_eq!(format_type(&HrType::Void), token::LIT_TYPE_VOID);
}

#[test]
fn test_format_binop_representations() {
    assert_eq!(format_binop(&BinOp::Add), "+_+");
    assert_eq!(format_binop(&BinOp::Eq), token::LIT_EQUAL);
    assert_eq!(format_binop(&BinOp::Lt), "<3");
}

#[test]
fn test_s11_4_format_mutable_params_trait_signatures_and_stan() {
    let src = r#"
out aura Greeter {uwu}
    cook greet |&me, jk d-_-b times| ~> $_$ >_<
{owo}

out stan AuditBefore for {{*}} {uwu}
    before {uwu}
        ngl {{start}} >_<
    {owo}
{owo}

cook bump |jk d-_-b x| ~> d-_-b {uwu}
    vibe_check x {uwu}
        |> 0 => og d-_-b ZERO ~> 0 >_< xD
        |> _ => <<< x >_< xD
    {owo}
    cooked x >_<
{owo}
"#;
    let formatted = format_source(src);
    assert!(
        formatted.contains("|&me, jk d-_-b times| ~> $_$ >_<"),
        "Trait signature with mutable param should format with jk before type and >_< terminator, got:\n{formatted}"
    );
    assert!(
        formatted.contains("out stan AuditBefore for {{*}} {uwu}"),
        "Public stan should retain 'out', got:\n{formatted}"
    );
    assert!(
        formatted.contains("before {uwu}") && !formatted.contains("after {uwu}"),
        "Stan with only before block should not emit empty after block, got:\n{formatted}"
    );
    assert!(
        formatted.contains("cook bump |jk d-_-b x| ~> d-_-b"),
        "Function mutable param should format as 'jk d-_-b x', got:\n{formatted}"
    );
    assert!(
        formatted.contains("|> 0 => og d-_-b ZERO ~> 0 >_< xD"),
        "Inline ConstDecl should format cleanly, got:\n{formatted}"
    );
    assert!(
        formatted.contains("|> _ => <<< x >_< xD"),
        "Inline ReadIn should format cleanly, got:\n{formatted}"
    );

    let tokens = crate::lexer::tokenize(&formatted).expect("formatted output must tokenize");
    let reparsed = crate::parser::parse(tokens).expect("formatted output must re-parse");
    let formatted_again = Formatter::new(&formatted).format(&reparsed);
    assert_eq!(formatted, formatted_again, "Formatter must be idempotent");
}

#[test]
fn test_nested_block_comments_single_and_multiline_preserved() {
    let src = "\
~/~ outer ~/~ inner ~\\~ tail with {{fake_str and ~//~ fake_line ~\\~
cook first || ~> d-_-b {uwu}
    cooked 1 >_<
{owo}

~/~ multi outer
    ~/~ level 2 ~/~ level 3 ~\\~ still level 2 ~\\~
    still outer with {{{not_a_template
~\\~
cook second || ~> d-_-b {uwu}
    cooked 2 >_<
{owo}
";
    let formatted = format_source(src);
    assert!(
        formatted.contains("~/~ outer ~/~ inner ~\\~ tail with {{fake_str and ~//~ fake_line ~\\~"),
        "Single-line nested block comment must stay intact, got:\n{formatted}"
    );
    assert!(
        formatted.contains("~/~ level 2 ~/~ level 3 ~\\~ still level 2 ~\\~")
            && formatted.contains("still outer with {{{not_a_template"),
        "Multi-line nested block comment must stay intact, got:\n{formatted}"
    );
    assert!(
        formatted.contains("cook first") && formatted.contains("cook second"),
        "Declarations following nested block comments must format cleanly, got:\n{formatted}"
    );
    let second_pass = format_source(&formatted);
    assert_eq!(
        formatted, second_pass,
        "Nested block comments must be idempotent"
    );
}
