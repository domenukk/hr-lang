//! Comprehensive tests for HR-Lang generics support.
//! Exercises parsing, type-checking, interpretation, and formatting of generic
//! functions, structs, enums, traits, and impl blocks.

use hr_lang::{
    ast::{types::HrType, *},
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
    span::Span,
};

// ── Test Helpers ────────────────────────────────────────────────

pub(crate) fn sp(line: usize) -> Span {
    Span::new(line, 1, 0, 1)
}

/// Run a full pipeline and return captured output lines.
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

/// Parse source code and return the AST.
pub(crate) fn parse_source(source: &str) -> Program {
    let tokens = tokenize(source).expect("lexer failed");
    parse(tokens).expect("parser failed")
}

/// Type-check source and expect success.
pub(crate) fn typecheck_ok(source: &str) {
    let prog = parse_source(source);
    if let Err(errs) = hr_lang::types::check(&prog) {
        let msgs: Vec<String> = errs.iter().map(|e| e.message.clone()).collect();
        panic!(
            "Expected type check to pass, got errors:\n{}\n\nSource:\n{source}",
            msgs.join("\n")
        );
    }
}

/// Type-check source and expect failure.
pub(crate) fn typecheck_err(source: &str) -> Vec<String> {
    let prog = parse_source(source);
    match hr_lang::types::check(&prog) {
        Ok(_) => panic!("Expected type check to fail, but it passed.\n\nSource:\n{source}"),
        Err(errs) => errs.iter().map(|e| e.message.clone()).collect(),
    }
}

// ══════════════════════════════════════════════════════════════════
// 1. Parser: Generic function declaration
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_parse_generic_function_single_param() {
    let src = r#"
        cook identity[T] |T x| ~> T {uwu}
            cooked x >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Function(f) = &prog.items[0] {
        assert_eq!(f.name, "identity");
        assert_eq!(f.type_params, vec!["T"]);
        assert_eq!(f.params.len(), 1);
    } else {
        panic!("Expected function declaration");
    }
}

#[test]
pub(crate) fn test_parse_generic_function_multi_params() {
    let src = r#"
        cook pair[A, B] |A a, B b| ~> (A, B) {uwu}
            cooked (a, b) >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Function(f) = &prog.items[0] {
        assert_eq!(f.name, "pair");
        assert_eq!(f.type_params, vec!["A", "B"]);
        assert_eq!(f.params.len(), 2);
    } else {
        panic!("Expected function declaration");
    }
}

#[test]
pub(crate) fn test_parse_function_no_generics() {
    let src = r#"
        cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
            cooked a +_+ b >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Function(f) = &prog.items[0] {
        assert_eq!(f.name, "add");
        assert!(f.type_params.is_empty());
    } else {
        panic!("Expected function declaration");
    }
}

// ══════════════════════════════════════════════════════════════════
// 2. Parser: Generic struct declaration
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_parse_generic_struct() {
    let src = r#"
        drip Box[T] {uwu}
            T value >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Struct(s) = &prog.items[0] {
        assert_eq!(s.name, "Box");
        assert_eq!(s.type_params, vec!["T"]);
        assert_eq!(s.fields.len(), 1);
        assert_eq!(s.fields[0].name, "value");
    } else {
        panic!("Expected struct declaration");
    }
}

#[test]
pub(crate) fn test_parse_generic_struct_multi_params() {
    let src = r#"
        drip Pair[A, B] {uwu}
            A first >_<
            B second >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Struct(s) = &prog.items[0] {
        assert_eq!(s.name, "Pair");
        assert_eq!(s.type_params, vec!["A", "B"]);
        assert_eq!(s.fields.len(), 2);
    } else {
        panic!("Expected struct declaration");
    }
}

// ══════════════════════════════════════════════════════════════════
// 3. Parser: Generic enum declaration
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_parse_generic_enum() {
    let src = r#"
        mood Maybe[T] {uwu}
            Just(T) >_<
            Nothing >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Enum(e) = &prog.items[0] {
        assert_eq!(e.name, "Maybe");
        assert_eq!(e.type_params, vec!["T"]);
        assert_eq!(e.variants.len(), 2);
    } else {
        panic!("Expected enum declaration");
    }
}

// ══════════════════════════════════════════════════════════════════
// 4. Parser: Generic trait declaration
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_parse_generic_trait() {
    let src = r#"
        aura Container[T] {uwu}
            cook get |me| ~> T >_<
            cook put |me, T item| >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Trait(t) = &prog.items[0] {
        assert_eq!(t.name, "Container");
        assert_eq!(t.type_params, vec!["T"]);
        assert_eq!(t.methods.len(), 2);
    } else {
        panic!("Expected trait declaration");
    }
}

// ══════════════════════════════════════════════════════════════════
// 5. Parser: Generic impl block
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_parse_generic_impl() {
    let src = r#"
        drip Wrapper[T] {uwu}
            T inner >_<
        {owo}

        lock_in[T] Wrapper[T] {uwu}
            cook get |me| ~> T {uwu}
                cooked my inner >_<
            {owo}
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Impl(imp) = &prog.items[1] {
        assert_eq!(imp.type_params, vec!["T"]);
        assert_eq!(
            imp.target_type,
            HrType::Generic("Wrapper".to_string(), vec![HrType::Named("T".to_string())])
        );
    } else {
        panic!("Expected impl block");
    }
}

// ══════════════════════════════════════════════════════════════════
// 6. Parser: Generic type usage in type annotations
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_parse_generic_type_usage() {
    let src = r#"
        drip Box[T] {uwu}
            T value >_<
        {owo}
        cook wrap |d-_-b x| ~> Box[d-_-b] {uwu}
            cooked Box {| value: x |} >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Function(f) = &prog.items[1] {
        assert_eq!(f.name, "wrap");
        assert_eq!(
            f.return_type,
            Some(HrType::Generic("Box".to_string(), vec![HrType::Int]))
        );
    } else {
        panic!("Expected function declaration");
    }
}

#[test]
pub(crate) fn test_parse_nested_generic_type() {
    let src = r#"
        drip Box[T] {uwu} T value >_< {owo}
        cook nested || ~> Box[Box[$_$]] {uwu}
            cooked Box {| value: Box {| value: {{hello}} |} |} >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Function(f) = &prog.items[1] {
        let expected = HrType::Generic(
            "Box".to_string(),
            vec![HrType::Generic("Box".to_string(), vec![HrType::Str])],
        );
        assert_eq!(f.return_type, Some(expected));
    } else {
        panic!("Expected function declaration");
    }
}

// ══════════════════════════════════════════════════════════════════
// 7. Interpreter: Generic function execution
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_generic_identity_function_int() {
    let src = r#"
        cook identity[T] |T x| ~> T {uwu}
            cooked x >_<
        {owo}
        ngl identity 42 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42"]);
}

#[test]
pub(crate) fn test_generic_identity_function_string() {
    let src = r#"
        cook identity[T] |T x| ~> T {uwu}
            cooked x >_<
        {owo}
        ngl identity {{hello}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["hello"]);
}

#[test]
pub(crate) fn test_generic_identity_function_bool() {
    let src = r#"
        cook identity[T] |T x| ~> T {uwu}
            cooked x >_<
        {owo}
        ngl identity love // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love"]);
}

#[test]
pub(crate) fn test_generic_swap_function() {
    let src = r#"
        cook first[A, B] |A a, B b| ~> A {uwu}
            cooked a >_<
        {owo}
        cook second[A, B] |A a, B b| ~> B {uwu}
            cooked b >_<
        {owo}
        ngl first 42 / {{hello}} // >_<
        ngl second 42 / {{hello}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42", "hello"]);
}

#[test]
pub(crate) fn test_generic_function_called_multiple_types() {
    // Same generic function called with different concrete types
    let src = r#"
        cook identity[T] |T x| ~> T {uwu}
            cooked x >_<
        {owo}
        ngl identity 42 // >_<
        ngl identity {{world}} // >_<
        ngl identity love // >_<
        ngl identity 3.14 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42", "world", "love", "3.14"]);
}

// ══════════════════════════════════════════════════════════════════
// 8. Interpreter: Generic struct instantiation
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_generic_struct_instantiation() {
    let src = r#"
        drip Box[T] {uwu}
            T value >_<
        {owo}
        jk b ~> Box {| value: 42 |} >_<
        ngl b's value >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42"]);
}

#[test]
pub(crate) fn test_generic_struct_different_types() {
    let src = r#"
        drip Box[T] {uwu}
            T value >_<
        {owo}
        jk intval ~> Box {| value: 42 |} >_<
        jk strval ~> Box {| value: {{hello}} |} >_<
        ngl intval's value >_<
        ngl strval's value >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42", "hello"]);
}

#[test]
pub(crate) fn test_generic_pair_struct() {
    let src = r#"
        drip Pair[A, B] {uwu}
            A first >_<
            B second >_<
        {owo}
        jk p ~> Pair {| first: 42, second: {{answer}} |} >_<
        ngl p's first >_<
        ngl p's second >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42", "answer"]);
}

// ══════════════════════════════════════════════════════════════════
// 9. Interpreter: Generic with methods
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_generic_struct_with_methods() {
    let src = r#"
        drip Wrapper[T] {uwu}
            T inner >_<
        {owo}

        lock_in Wrapper {uwu}
            cook unwrap |me| {uwu}
                cooked my inner >_<
            {owo}
        {owo}

        jk w ~> Wrapper {| inner: 99 |} >_<
        ngl w's unwrap // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["99"]);
}

// ══════════════════════════════════════════════════════════════════
// 10. Type checker: Generic type variable inference
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_typecheck_generic_function_passes() {
    let src = r#"
        cook identity[T] |T x| ~> T {uwu}
            cooked x >_<
        {owo}
        cook main || {uwu}
            jk result ~> identity 42 // >_<
        {owo}
    "#;
    typecheck_ok(src);
}

#[test]
pub(crate) fn test_typecheck_generic_return_type_inferred() {
    let src = r#"
        cook identity[T] |T x| ~> T {uwu}
            cooked x >_<
        {owo}
        cook main || {uwu}
            fr d-_-b x ~> identity 42 // >_<
        {owo}
    "#;
    typecheck_ok(src);
}

#[test]
pub(crate) fn test_typecheck_generic_conflicting_type_params() {
    // Calling identity[T] with T bound to both Int and Str should fail
    let src = r#"
        cook weird[T] |T a, T b| ~> T {uwu}
            cooked a >_<
        {owo}
        cook main || {uwu}
            weird 42 / {{hello}} // >_<
        {owo}
    "#;
    let errs = typecheck_err(src);
    assert!(
        errs.iter().any(|e| e.contains("can't be both")
            || e.contains("type parameter")
            || e.contains("Wrong type")
            || e.contains("expects named type")),
        "Should report conflicting type params, got: {:?}",
        errs
    );
}

// ══════════════════════════════════════════════════════════════════
// 11. Parser: Generic type in array position
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_parse_array_of_generic_type() {
    let src = r#"
        drip Box[T] {uwu} T value >_< {owo}
        cook make_boxes || ~> [Box[d-_-b]] {uwu}
            cooked [Box {| value: 1 |}, Box {| value: 2 |}] >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Function(f) = &prog.items[1] {
        let expected = HrType::Array(Box::new(HrType::Generic(
            "Box".to_string(),
            vec![HrType::Int],
        )));
        assert_eq!(f.return_type, Some(expected));
    } else {
        panic!("Expected function declaration");
    }
}

// ══════════════════════════════════════════════════════════════════
// 12. Formatter: Generic round-trip
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_format_generic_function() {
    let src = r#"cook identity[T] |T x| ~> T {uwu}
    cooked x >_<
{owo}"#;
    let prog = parse_source(src);
    let formatted = hr_lang::formatter::Formatter::new(src).format(&prog);
    assert!(
        formatted.contains("identity[T]"),
        "Formatter should preserve generic params, got:\n{formatted}"
    );
    assert!(formatted.contains("|T x|"));
}

#[test]
pub(crate) fn test_format_generic_struct() {
    let src = r#"drip Box[T] {uwu}
    T value >_<
{owo}"#;
    let prog = parse_source(src);
    let formatted = hr_lang::formatter::Formatter::new(src).format(&prog);
    assert!(
        formatted.contains("drip Box[T]"),
        "Formatter should preserve generic params on struct, got:\n{formatted}"
    );
}

#[test]
pub(crate) fn test_format_generic_enum() {
    let src = r#"mood Maybe[T] {uwu}
    Just(T) >_<
    Nothing >_<
{owo}"#;
    let prog = parse_source(src);
    let formatted = hr_lang::formatter::Formatter::new(src).format(&prog);
    assert!(
        formatted.contains("mood Maybe[T]"),
        "Formatter should preserve generic params on enum, got:\n{formatted}"
    );
}

#[test]
pub(crate) fn test_format_generic_type_annotation() {
    let prog = Program {
        items: vec![Item::Function(FunctionDecl {
            slob_limit: None,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            name: "test".to_string(),
            params: vec![],
            return_type: Some(HrType::Generic("Box".to_string(), vec![HrType::Int])),
            body: vec![],
            is_public: false,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: sp(1),
        })],
    };
    let formatted = hr_lang::formatter::Formatter::new("").format(&prog);
    assert!(
        formatted.contains("Box[d-_-b]"),
        "Formatter should format Generic type as Name[Args], got:\n{formatted}"
    );
}

// ══════════════════════════════════════════════════════════════════
// 13. Integration: Generic stack implementation
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_generic_stack_like_behavior() {
    // Using arrays as a generic stack — demonstrates generic functions
    // operating on different element types
    let src = r#"
        cook wrap[T] |T value| {uwu}
            cooked [value] >_<
        {owo}

        jk ints ~> wrap 42 // >_<
        ngl ints >_<

        jk strs ~> wrap {{hello}} // >_<
        ngl strs >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["[42]", "[hello]"]);
}

// ══════════════════════════════════════════════════════════════════
// 14. Integration: Generic apply/map-like function
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_generic_apply_function() {
    let src = r#"
        cook apply[T] |T x, T y| ~> T {uwu}
            cooked x >_<
        {owo}
        ngl apply 100 / 200 // >_<
        ngl apply {{first}} / {{second}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["100", "first"]);
}

// ══════════════════════════════════════════════════════════════════
// 15. Integration: Generic struct with enum variant values
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_generic_struct_with_option() {
    let src = r#"
        drip Container[T] {uwu}
            T data >_<
            $_$ label >_<
        {owo}

        jk c ~> Container {| data: 42, label: {{int-box}} |} >_<
        ngl c's data >_<
        ngl c's label >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42", "int-box"]);
}

// ══════════════════════════════════════════════════════════════════
// 16. Formatter: Multiple generic params
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_format_multi_generic_params() {
    let src = r#"cook swap[A, B] |A a, B b| {uwu}
    ngl a >_<
    ngl b >_<
{owo}"#;
    let prog = parse_source(src);
    let formatted = hr_lang::formatter::Formatter::new(src).format(&prog);
    assert!(
        formatted.contains("swap[A, B]"),
        "Formatter should preserve multiple generic params, got:\n{formatted}"
    );
}

// ══════════════════════════════════════════════════════════════════
// 17. Type checker: Generic struct declaration
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_typecheck_generic_struct_passes() {
    // Generic struct fields with type variable T should be accepted
    // when the struct is used with concrete types at instantiation.
    // NOTE: The type checker currently treats T as Named("T") which
    // does not unify with concrete types. This is a known limitation.
    // For now, verify the struct declaration itself passes.
    let src = r#"
        drip Box[T] {uwu}
            T value >_<
        {owo}
    "#;
    typecheck_ok(src);
}

// ══════════════════════════════════════════════════════════════════
// 18. Integration: Generic trait implementation
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_generic_kink_declaration() {
    let src = r#"
        aura Stringify[T] {uwu}
            cook to_str |me| ~> $_$ >_<
        {owo}
    "#;
    // Should parse without error
    let prog = parse_source(src);
    if let Item::Trait(t) = &prog.items[0] {
        assert_eq!(t.name, "Stringify");
        assert_eq!(t.type_params, vec!["T"]);
    } else {
        panic!("Expected trait declaration");
    }
}

// ══════════════════════════════════════════════════════════════════
// 19. Integration: Complex generic usage
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_generic_function_with_computation() {
    let src = r#"
        cook double[T] |T x| ~> T {uwu}
            cooked x >_<
        {owo}

        ngl double 21 // >_<
        ngl double {{half}} // >_<
        ngl double love // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["21", "half", "love"]);
}

// ══════════════════════════════════════════════════════════════════
// 20. AST: Direct construction with type_params
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_ast_function_decl_with_type_params() {
    let decl = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "identity".to_string(),
        params: vec![Param {
            default_value: None,
            name: "x".to_string(),
            ty: HrType::Named("T".to_string()),
            is_mutable: false,
            span: sp(1),
        }],
        return_type: Some(HrType::Named("T".to_string())),
        body: vec![],
        is_public: false,
        where_clauses: vec![],
        type_params: vec!["T".to_string()],
        lifetime_params: vec![],
        span: sp(1),
    };
    assert_eq!(decl.type_params, vec!["T"]);
    assert_eq!(decl.name, "identity");
}

#[test]
pub(crate) fn test_ast_struct_decl_with_type_params() {
    let decl = StructDecl {
        name: "Pair".to_string(),
        type_params: vec!["A".to_string(), "B".to_string()],
        fields: vec![
            FieldDecl {
                name: "first".to_string(),
                ty: HrType::Named("A".to_string()),
                is_public: false,
                span: sp(1),
            },
            FieldDecl {
                name: "second".to_string(),
                ty: HrType::Named("B".to_string()),
                is_public: false,
                span: sp(2),
            },
        ],
        is_public: false,
        span: sp(1),
    };
    assert_eq!(decl.type_params, vec!["A", "B"]);
    assert_eq!(decl.fields.len(), 2);
}

#[test]
pub(crate) fn test_ast_impl_block_with_type_params() {
    let imp = ImplBlock {
        type_params: vec!["T".to_string()],
        trait_name: None,
        trait_type_args: vec![],
        where_clauses: vec![],
        target_type: HrType::Generic("Box".to_string(), vec![HrType::Named("T".to_string())]),
        methods: vec![],
        span: sp(1),
    };
    assert_eq!(imp.type_params, vec!["T"]);
    assert_eq!(
        imp.target_type,
        HrType::Generic("Box".to_string(), vec![HrType::Named("T".to_string())])
    );
}

// ══════════════════════════════════════════════════════════════════
// 21. Parser: Generic type in various positions
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_parse_generic_type_in_param() {
    let src = r#"
        drip Stack[T] {uwu} T top >_< {owo}
        cook push_all |Stack[d-_-b] s| {uwu}
            ngl s's top >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Function(f) = &prog.items[1] {
        assert_eq!(
            f.params[0].ty,
            HrType::Generic("Stack".to_string(), vec![HrType::Int])
        );
    } else {
        panic!("Expected function declaration");
    }
}

// ══════════════════════════════════════════════════════════════════
// 22. Integration: Multiple generic structs
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_multiple_generic_struct_instances() {
    let src = r#"
        drip Entry[K, V] {uwu}
            K key >_<
            V val >_<
        {owo}
        jk e1 ~> Entry {| key: {{name}}, val: 42 |} >_<
        jk e2 ~> Entry {| key: 1, val: {{one}} |} >_<
        ngl e1's key >_<
        ngl e1's val >_<
        ngl e2's key >_<
        ngl e2's val >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["name", "42", "1", "one"]);
}

// ══════════════════════════════════════════════════════════════════
// 23. Consent checker: Generic functions pass consent
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_consent_generic_function() {
    let src = r#"
        cook identity[T] |T x| ~> T {uwu}
            cooked x >_<
        {owo}
        cook main || {uwu}
            fr d-_-b result ~> identity 42 // >_<
            ngl result >_<
        {owo}
    "#;
    let prog = parse_source(src);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "Generic function should pass consent check"
    );
}

// ══════════════════════════════════════════════════════════════════
// 24. HrType::Generic equality
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_hrtype_generic_equality() {
    let t1 = HrType::Generic("Box".to_string(), vec![HrType::Int]);
    let t2 = HrType::Generic("Box".to_string(), vec![HrType::Int]);
    let t3 = HrType::Generic("Box".to_string(), vec![HrType::Str]);
    assert_eq!(t1, t2);
    assert_ne!(t1, t3);
}

#[test]
pub(crate) fn test_hrtype_generic_nested_equality() {
    let t1 = HrType::Generic("Pair".to_string(), vec![HrType::Int, HrType::Str]);
    let t2 = HrType::Generic("Pair".to_string(), vec![HrType::Int, HrType::Str]);
    assert_eq!(t1, t2);
}

// ══════════════════════════════════════════════════════════════════
// 25. Integration: Generic function with array wrapping
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_generic_singleton_array() {
    let src = r#"
        cook singleton[T] |T x| {uwu}
            cooked [x] >_<
        {owo}

        jk a ~> singleton 42 // >_<
        ngl a >_<
        jk b ~> singleton {{hi}} // >_<
        ngl b >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["[42]", "[hi]"]);
}

// ══════════════════════════════════════════════════════════════════
// 26. Integration: Generic function returning tuple
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_generic_pair_function() {
    let src = r#"
        cook make_pair[A, B] |A a, B b| {uwu}
            cooked (a, b) >_<
        {owo}

        jk p ~> make_pair 42 / {{answer}} // >_<
        ngl p >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["(42, answer)"]);
}

// ══════════════════════════════════════════════════════════════════
// 27. Integration: Generic function in loop
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_generic_function_in_loop() {
    let src = r#"
        cook echo[T] |T x| ~> T {uwu}
            cooked x >_<
        {owo}

        grind i <-- 0..3 {uwu}
            ngl echo i // >_<
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["0", "1", "2"]);
}

// ══════════════════════════════════════════════════════════════════
// R2: Where clause enforcement — type satisfies trait bound
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_where_clause_type_satisfies_bound() {
    // Define a trait and implement it for a struct, then call a
    // generic function with a where clause requiring the trait.
    let src = r#"
        aura Showable {uwu}
            cook show |me| ~> $_$ >_<
        {owo}

        drip Widget {uwu}
            $_$ label >_<
        {owo}

        lock_in Widget's Showable {uwu}
            cook show |me| ~> $_$ {uwu}
                cooked my label >_<
            {owo}
        {owo}

        cook display[T] |T item| where T's aura: Showable {uwu}
            ngl item's show // >_<
        {owo}

        jk w ~> Widget {| label: {{button}} |} >_<
        display w // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["button"]);
}

// ══════════════════════════════════════════════════════════════════
// R2: Where clause enforcement — type violates trait bound
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_where_clause_type_violates_bound() {
    // Call a generic function with a where clause but pass a type
    // that does NOT implement the required trait.
    let src = r#"
        aura Printable {uwu}
            cook print_it |me| ~> $_$ >_<
        {owo}

        drip Gadget {uwu}
            d-_-b id >_<
        {owo}

        cook render[T] |T item| where T's aura: Printable {uwu}
            ngl item's print_it // >_<
        {owo}

        cook main || {uwu}
            jk g ~> Gadget {| id: 1 |} >_<
            render g // >_<
        {owo}
    "#;
    let errs = typecheck_err(src);
    assert!(
        errs.iter()
            .any(|e| e.contains("aura") && e.contains("Printable")),
        "Should report missing aura impl, got: {:?}",
        errs
    );
}

// ══════════════════════════════════════════════════════════════════
// R2: Possessive where clause syntax parsing
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_parse_possessive_where_clause() {
    let src = r#"
        aura Display {uwu}
            cook show |me| ~> $_$ >_<
        {owo}
        cook render[T] |T item| ~> $_$ where T's aura: Display {uwu}
            cooked item's show // >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Function(f) = &prog.items[1] {
        assert_eq!(f.name, "render");
        assert_eq!(f.where_clauses.len(), 1);
        assert_eq!(f.where_clauses[0].type_param, "T");
        assert_eq!(f.where_clauses[0].bounds, vec!["Display"]);
    } else {
        panic!("Expected function declaration");
    }
}

// ══════════════════════════════════════════════════════════════════
// R2: Possessive where clause with multiple bounds
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_parse_possessive_where_clause_multi_bounds() {
    let src = r#"
        aura Readable {uwu}
            cook read |me| ~> $_$ >_<
        {owo}
        aura Printable {uwu}
            cook print_it |me| >_<
        {owo}
        cook process[T] |T item| where T's aura: Readable +_+ Printable {uwu}
            ngl item's read // >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Function(f) = &prog.items[2] {
        assert_eq!(f.name, "process");
        assert_eq!(f.where_clauses.len(), 1);
        assert_eq!(f.where_clauses[0].type_param, "T");
        assert_eq!(f.where_clauses[0].bounds, vec!["Readable", "Printable"]);
    } else {
        panic!("Expected function declaration");
    }
}

// ══════════════════════════════════════════════════════════════════
// R2: Possessive where clause with multiple type params
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_parse_possessive_where_clause_multi_params() {
    let src = r#"
        aura Showable {uwu}
            cook show |me| ~> $_$ >_<
        {owo}
        aura Countable {uwu}
            cook count |me| ~> d-_-b >_<
        {owo}
        cook combine[A, B] |A a, B b| where A's aura: Showable, B's aura: Countable {uwu}
            ngl a's show // >_<
        {owo}
    "#;
    let prog = parse_source(src);
    if let Item::Function(f) = &prog.items[2] {
        assert_eq!(f.name, "combine");
        assert_eq!(f.where_clauses.len(), 2);
        assert_eq!(f.where_clauses[0].type_param, "A");
        assert_eq!(f.where_clauses[0].bounds, vec!["Showable"]);
        assert_eq!(f.where_clauses[1].type_param, "B");
        assert_eq!(f.where_clauses[1].bounds, vec!["Countable"]);
    } else {
        panic!("Expected function declaration");
    }
}

// ══════════════════════════════════════════════════════════════════
// R2: Generic struct type variable consistency (same T, different types → error)
// ══════════════════════════════════════════════════════════════════

#[path = "submodules/generics_tests_p2.rs"]
mod generics_tests_p2;
