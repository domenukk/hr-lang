use crate::{consent, lexer::tokenize, parser::parse, types};

fn parse_and_typecheck(src: &str) -> Result<(), Vec<crate::error::HrError>> {
    let tokens = tokenize(src).expect("lex should succeed");
    let prog = parse(tokens).expect("parse should succeed");
    types::check(&prog)
}

#[test]
fn test_side_quest_and_loot_type_inference_and_move_capture_consent() {
    let ok_src = "\
            cook main || {uwu}\n\
                jk h ~> side_quest {uwu}\n\
                    fr d-_-b partial ~> 21 *_* 2 >_<\n\
                    cooked partial >_<\n\
                {owo} >_<\n\
                fr d-_-b answer ~> loot h // >_<\n\
                ngl answer >_<\n\
            {owo}\n";
    assert!(parse_and_typecheck(ok_src).is_ok());

    let mismatch_src = "\
            cook main || {uwu}\n\
                jk h ~> side_quest {uwu}\n\
                    cooked 42 >_<\n\
                {owo} >_<\n\
                fr $_$ wrong ~> loot h // >_<\n\
            {owo}\n";
    assert!(parse_and_typecheck(mismatch_src).is_err());

    let ghost_src = "\
            cook main || {uwu}\n\
                fr $_$ payload ~> {{secret}} >_<\n\
                jk h ~> side_quest {uwu}\n\
                    ngl payload >_<\n\
                    cooked 1 >_<\n\
                {owo} >_<\n\
                ngl payload >_<\n\
            {owo}\n";
    let tokens = tokenize(ghost_src).expect("lex");
    let prog = parse(tokens).expect("parse");
    let errs = consent::check_consent(&prog).expect_err("captured String must be ghosted");
    assert!(errs.iter().any(|e| e.message.contains("side_quest")));
}

#[test]
fn test_reordered_named_arguments_and_method_call_type_check() {
    let valid_kwargs = "\
            cook fold_metric |$_$ tag, d-_-b weight, d-_-b bias lowkey 10| ~> d-_-b {uwu}\n\
                cooked weight +_+ bias >_<\n\
            {owo}\n\
            cook main || {uwu}\n\
                fr d-_-b r ~> fold_metric 32 weight / {{ok}} tag // >_<\n\
                ngl r >_<\n\
            {owo}\n";
    assert!(parse_and_typecheck(valid_kwargs).is_ok());

    let invalid_kwargs = "\
            cook fold_metric |$_$ tag, d-_-b weight| ~> d-_-b {uwu}\n\
                cooked weight >_<\n\
            {owo}\n\
            cook main || {uwu}\n\
                fr d-_-b r ~> fold_metric {{bad}} weight / 42 tag // >_<\n\
            {owo}\n";
    assert!(parse_and_typecheck(invalid_kwargs).is_err());

    let invalid_method = "\
            drip Counter {uwu} d-_-b v >_< {owo}\n\
            lock_in Counter {uwu}\n\
                cook add |&me, d-_-b delta| ~> d-_-b {uwu} cooked my v +_+ delta >_< {owo}\n\
            {owo}\n\
            cook main || {uwu}\n\
                fr c ~> Counter {| v: 1 |} >_<\n\
                fr d-_-b x ~> c's add {{not_an_int}} // >_<\n\
            {owo}\n";
    assert!(parse_and_typecheck(invalid_method).is_err());
}

#[test]
fn test_tuple_possessive_index_type_fr_decl_and_modifier_order() {
    let valid_src = "\
            slob(16) plz_follow cook helper |d-_-b x| ~> d-_-b {uwu}\n\
                cooked x +_+ 1 >_<\n\
            {owo}\n\
            plz_follow slob(16) cook main || {uwu}\n\
                fr d-_-b base ~> 40 >_<\n\
                fr pair ~> (base, {{ok}}) >_<\n\
                fr d-_-b first ~> pair's 0 >_<\n\
                fr $_$ second ~> pair's 1 >_<\n\
                ngl second >_<\n\
                ngl helper first // >_<\n\
            {owo}\n";
    assert!(parse_and_typecheck(valid_src).is_ok());

    let oob_tuple_src = "\
            cook main || {uwu}\n\
                fr pair ~> (1, {{ok}}) >_<\n\
                fr d-_-b bad ~> pair's 5 >_<\n\
            {owo}\n";
    assert!(parse_and_typecheck(oob_tuple_src).is_err());
}

#[test]
fn test_p0_1_dynamic_wildcard_rejected_while_pipeline_recv_non_ref_allowed() {
    use crate::ast::types::HrType;

    // `HrType::Generic("Dynamic", [])` is no longer a wildcard in `types_compatible`.
    let dyn_ty = HrType::Generic(alloc::string::String::from("Dynamic"), alloc::vec![]);
    assert!(!types::types_compatible(&dyn_ty, &HrType::Str));
    assert!(!types::types_compatible(&HrType::Int, &dyn_ty));

    let bad_dynamic_ann = r#"
cook to_str |d-_-b x| ~> $_$ {uwu}
    fr Dynamic[] d ~> x >_<
    cooked d >_<
{owo}
"#;
    assert!(
        parse_and_typecheck(bad_dynamic_ann).is_err(),
        "empty-arg Dynamic[] annotation must be rejected"
    );

    let bad_dynamic_named = r#"
cook bad |Dynamic x| ~> $_$ {uwu}
    cooked x >_<
{owo}
"#;
    assert!(
        parse_and_typecheck(bad_dynamic_named).is_err(),
        "Dynamic type annotation must be rejected"
    );

    let bad_recv_to_ref = r#"
cook bad || {uwu}
    fr d-_-b pipe ~> pipeline's new // >_<
    fr &jk d-_-b forged ~> pipeline's recv pipe // >_<
    *forged ~> 1 >_<
{owo}
"#;
    assert!(
        parse_and_typecheck(bad_recv_to_ref).is_err(),
        "pipeline::recv must not coerce into &jk reference"
    );

    let ok_recv_to_int = r#"
cook ok || {uwu}
    fr d-_-b pipe ~> pipeline's new // >_<
    pipeline's send pipe / 42 // >_<
    fr d-_-b msg ~> pipeline's recv pipe // >_<
    ngl msg >_<
{owo}
"#;
    assert!(
        parse_and_typecheck(ok_recv_to_int).is_ok(),
        "pipeline::recv to owned d-_-b must stay valid"
    );
}

#[test]
fn test_p0_2_unconstrained_generic_cast_rejected() {
    let bad_cases = [
        r#"
cook transmute[T, U] |T x| ~> U {uwu}
    cooked x ~~~> U >_<
{owo}
"#,
        r#"
cook to_int[T] |T x| ~> d-_-b {uwu}
    cooked x ~~~> d-_-b >_<
{owo}
"#,
        r#"
cook from_int[U] |d-_-b x| ~> U {uwu}
    cooked x ~~~> U >_<
{owo}
"#,
        r#"
cook to_str[T] |T x| ~> $_$ {uwu}
    cooked x ~~~> $_$ >_<
{owo}
"#,
        r#"
cook from_ref[U] |&d-_-b x| ~> U {uwu}
    cooked x ~~~> U >_<
{owo}
"#,
    ];
    for src in bad_cases {
        assert!(
            parse_and_typecheck(src).is_err(),
            "unconstrained generic cast must be rejected:\n{src}"
        );
    }

    let ok_concrete = r#"
cook ok || ~> $_$ {uwu}
    fr d-_-b n ~> 3.14 ~~~> d-_-b >_<
    cooked n ~~~> $_$ >_<
{owo}
"#;
    assert!(parse_and_typecheck(ok_concrete).is_ok());
}

#[test]
fn test_p0_3_ref_mut_invariance_enforced() {
    use crate::ast::types::HrType;
    use alloc::boxed::Box;

    let mut_of_mut = HrType::RefMut(Box::new(HrType::RefMut(Box::new(HrType::Int), None)), None);
    let mut_of_shared = HrType::RefMut(Box::new(HrType::Ref(Box::new(HrType::Int), None)), None);
    assert!(!types::types_compatible(&mut_of_shared, &mut_of_mut));
    assert!(!types::types_equal_invariant(
        &HrType::Ref(Box::new(HrType::Int), None),
        &HrType::RefMut(Box::new(HrType::Int), None),
    ));

    let bad_variance_call = r#"
cook overwrite |&jk &d-_-b slot, &d-_-b ro| {uwu}
    *slot ~> ro >_<
{owo}
cook main || {uwu}
    fr d-_-b immut_x ~> 1 >_<
    jk d-_-b mut_y ~> 2 >_<
    jk &jk d-_-b r_mut ~> &jk mut_y >_<
    overwrite &jk r_mut / &immut_x // >_<
{owo}
"#;
    assert!(
        parse_and_typecheck(bad_variance_call).is_err(),
        "&jk (&jk T) must not coerce to &jk (&T)"
    );

    let bad_variance_generic = r#"
cook overwrite_gen[T] |T ro, &jk T slot| {uwu}
    *slot ~> ro >_<
{owo}
cook main || {uwu}
    fr d-_-b immut_x ~> 1 >_<
    jk d-_-b mut_y ~> 2 >_<
    jk &jk d-_-b r_mut ~> &jk mut_y >_<
    overwrite_gen &immut_x / &jk r_mut // >_<
{owo}
"#;
    assert!(
        parse_and_typecheck(bad_variance_generic).is_err(),
        "generic unification must preserve invariance under &jk"
    );

    let bad_variance_cast = r#"
cook main || {uwu}
    jk d-_-b y ~> 2 >_<
    jk &jk d-_-b r_mut ~> &jk y >_<
    fr &jk &d-_-b bad ~> (&jk r_mut) ~~~> &jk &d-_-b >_<
    ngl **bad >_<
{owo}
"#;
    assert!(
        parse_and_typecheck(bad_variance_cast).is_err(),
        "cast must not downgrade &jk (&jk T) to &jk (&T)"
    );
}

#[test]
fn test_p0_4_plot_armor_alias_and_enum_validation() {
    let alias_non_copy_struct = r#"
drip Secret {uwu}
    $_$ text >_<
{owo}
aka SecretAlias ~> Secret >_<
lock_in SecretAlias' PlotArmor {uwu} {owo}
"#;
    assert!(parse_and_typecheck(alias_non_copy_struct).is_err());
    let prog = parse(tokenize(alias_non_copy_struct).expect("lex")).expect("parse");
    assert!(consent::check_consent(&prog).is_err());

    let alias_crashout_conflict = r#"
drip Guard {uwu}
    d-_-b id >_<
{owo}
aka GuardAlias ~> Guard >_<
lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu} {owo}
{owo}
lock_in GuardAlias' PlotArmor {uwu} {owo}
"#;
    assert!(parse_and_typecheck(alias_crashout_conflict).is_err());
    let prog_conflict = parse(tokenize(alias_crashout_conflict).expect("lex")).expect("parse");
    assert!(consent::check_consent(&prog_conflict).is_err());

    let enum_with_mut_ref = r#"
mood BadEnum {uwu}
    MutRef(&jk d-_-b),
    Unit
{owo}
lock_in BadEnum's PlotArmor {uwu} {owo}
"#;
    assert!(parse_and_typecheck(enum_with_mut_ref).is_err());
    let prog_enum = parse(tokenize(enum_with_mut_ref).expect("lex")).expect("parse");
    assert!(
        consent::check_consent(&prog_enum).is_err(),
        "consent checker must reject PlotArmor on enum carrying &jk T"
    );

    let enum_with_task = r#"
mood TaskEnum {uwu}
    Pending(Task[d-_-b]),
    Done(d-_-b)
{owo}
lock_in TaskEnum's PlotArmor {uwu} {owo}
"#;
    assert!(parse_and_typecheck(enum_with_task).is_err());
    let prog_task_enum = parse(tokenize(enum_with_task).expect("lex")).expect("parse");
    assert!(
        consent::check_consent(&prog_task_enum).is_err(),
        "consent checker must reject PlotArmor on enum carrying Task[T]"
    );
}

#[test]
fn test_p1_1_vibe_if_expr_without_mid_rejected_in_value_position() {
    let missing_mid = r#"
cook bad |vibes flag| ~> d-_-b {uwu}
    fr d-_-b x ~> vibe flag {uwu}
        42 >_<
    {owo} >_<
    cooked x >_<
{owo}
"#;
    assert!(
        parse_and_typecheck(missing_mid).is_err(),
        "vibe expression producing non-Void value without mid must be rejected"
    );

    let ok_block_expr = r#"
cook ok || ~> d-_-b {uwu}
    fr d-_-b x ~> {uwu}
        fr d-_-b a ~> 40 >_<
        a +_+ 2 >_<
    {owo} >_<
    cooked x >_<
{owo}
"#;
    assert!(
        parse_and_typecheck(ok_block_expr).is_ok(),
        "block expression without mid must remain valid"
    );
}

#[test]
fn test_p1_2_sep_on_non_option_or_result_rejected() {
    let bad_int_sep = r#"
cook bad || ~> d-_-b {uwu}
    fr d-_-b x ~> 42 sep >_<
    cooked x >_<
{owo}
"#;
    assert!(
        parse_and_typecheck(bad_int_sep).is_err(),
        "`sep` on concrete d-_-b must produce TypeError"
    );

    let bad_str_sep = r#"
cook bad || ~> $_$ {uwu}
    fr $_$ s ~> {{hello}} sep >_<
    cooked s >_<
{owo}
"#;
    assert!(
        parse_and_typecheck(bad_str_sep).is_err(),
        "`sep` on concrete $_$ must produce TypeError"
    );

    let ok_opt_sep = r#"
cook find |d-_-b x| ~> d-_-b {uwu}
    vibe x </3 0 {uwu}
        cooked bet(x) >_<
    {owo}
    cooked nope >_<
{owo}
cook use_find |d-_-b x| ~> d-_-b {uwu}
    fr d-_-b v ~> (find x //) sep >_<
    cooked bet(v +_+ 1) >_<
{owo}
"#;
    assert!(
        parse_and_typecheck(ok_opt_sep).is_ok(),
        "`sep` on tagged-return Option function must stay valid"
    );
}
