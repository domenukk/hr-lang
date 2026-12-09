use super::*;

#[test]
fn test_typecheck_generic_struct_inconsistent_type_var() {
    // Struct Pair[T] has two fields of type T — passing different types should fail
    let src = r#"
        drip Same[T] {uwu}
            T first >_<
            T second >_<
        {owo}
        cook main || {uwu}
            jk s ~> Same {| first: 42, second: {{hello}} |} >_<
        {owo}
    "#;
    let errs = typecheck_err(src);
    assert!(
        errs.iter().any(|e| e.contains("can't be both")),
        "Should report inconsistent type param, got: {:?}",
        errs
    );
}

// ══════════════════════════════════════════════════════════════════
// R2: Generic struct with type var fields passes type check
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_typecheck_generic_struct_consistent_type_var() {
    // Struct Box[T] with one T field — any concrete type should pass
    let src = r#"
        drip Box[T] {uwu}
            T value >_<
        {owo}
        cook main || {uwu}
            jk b ~> Box {| value: 42 |} >_<
        {owo}
    "#;
    typecheck_ok(src);
}

// ══════════════════════════════════════════════════════════════════
// R2: Generic struct with mixed concrete and generic fields
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_typecheck_generic_struct_mixed_fields() {
    // Struct with both generic (T) and concrete ($_$) fields
    let src = r#"
        drip Labeled[T] {uwu}
            T data >_<
            $_$ name >_<
        {owo}
        cook main || {uwu}
            jk x ~> Labeled {| data: 42, name: {{hello}} |} >_<
        {owo}
    "#;
    typecheck_ok(src);
}

// ══════════════════════════════════════════════════════════════════
// R2: Generic struct mixed fields — wrong concrete type fails
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_typecheck_generic_struct_mixed_wrong_concrete() {
    // The $_$ (string) field gets an integer — should fail
    let src = r#"
        drip Labeled[T] {uwu}
            T data >_<
            $_$ name >_<
        {owo}
        cook main || {uwu}
            jk x ~> Labeled {| data: 42, name: 99 |} >_<
        {owo}
    "#;
    let errs = typecheck_err(src);
    assert!(
        errs.iter()
            .any(|e| e.contains("name") && (e.contains("$_$") || e.contains("Struct"))),
        "Should report wrong concrete field type, got: {:?}",
        errs
    );
}

// ══════════════════════════════════════════════════════════════════
// R2: Where clause end-to-end with possessive syntax
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_where_clause_possessive_syntax_end_to_end() {
    let src = r#"
        aura Describable {uwu}
            cook describe |me| ~> $_$ >_<
        {owo}

        drip Product {uwu}
            $_$ title >_<
        {owo}

        lock_in Product's Describable {uwu}
            cook describe |me| ~> $_$ {uwu}
                cooked my title >_<
            {owo}
        {owo}

        cook info[T] |T item| ~> $_$ where T's aura: Describable {uwu}
            cooked item's describe // >_<
        {owo}

        jk p ~> Product {| title: {{widget}} |} >_<
        jk result ~> info p // >_<
        ngl result >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["widget"]);
}

// ══════════════════════════════════════════════════════════════════
// R2: Legacy where clause syntax still works
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_legacy_where_clause_syntax() {
    let src = r#"
        aura Nameable {uwu}
            cook get_name |me| ~> $_$ >_<
        {owo}

        drip Person {uwu}
            $_$ name >_<
        {owo}

        lock_in Person's Nameable {uwu}
            cook get_name |me| ~> $_$ {uwu}
                cooked my name >_<
            {owo}
        {owo}

        cook greet[T] |T who| where T's aura: Nameable {uwu}
            jk n ~> who's get_name // >_<
            ngl n >_<
        {owo}

        jk p ~> Person {| name: {{Alice}} |} >_<
        greet p // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Alice"]);
}

// ══════════════════════════════════════════════════════════════════
// R2: Generic struct Pair[K, V] consistent types
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_typecheck_generic_multi_param_struct_consistent() {
    let src = r#"
        drip Mapping[K, V] {uwu}
            K key >_<
            V val >_<
        {owo}
        cook main || {uwu}
            jk m ~> Mapping {| key: {{age}}, val: 30 |} >_<
        {owo}
    "#;
    typecheck_ok(src);
}

#[test]
fn test_where_keyword_with_possessive_syntax() {
    let src = r#"
        aura Nameable {uwu}
            cook get_name |me| ~> $_$ >_<
        {owo}

        drip Person {uwu}
            $_$ name >_<
        {owo}

        lock_in Person's Nameable {uwu}
            cook get_name |me| ~> $_$ {uwu}
                cooked my name >_<
            {owo}
        {owo}

        cook greet[T] |T who| where T's aura: Nameable {uwu}
            jk n ~> who's get_name // >_<
            ngl n >_<
        {owo}

        cook main || {uwu}
            jk p ~> Person {| name: {{Alice}} |} >_<
            greet p // >_<
        {owo}
    "#;
    let prog = parse_source(src);
    assert_eq!(prog.items.len(), 5);
}
