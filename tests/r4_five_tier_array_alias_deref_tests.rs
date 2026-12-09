//! Round-4 5-tier parity regression tests covering:
//! - `[BLOCKER-2]`: `withdraw arr //` returning tagged `Option[T]`
//! - `[HIGH-1]`: empty typed string arrays `jk [$_$] arr ~> [] >_<` + runtime promotion
//! - `[HIGH-2]`: recursive `aka` type-alias resolution across arrays, HashMaps, and elements
//! - `[HIGH-3]`: `withdraw pv //` through `&jk [T]` mutable references
//! - `[HIGH-4]`: GCC `resolve_lvalue(Expr::Deref)` for non-struct typed dereferences

#[cfg(feature = "codegen")]
mod common;

#[cfg(feature = "codegen")]
use hr_lang::{borrow_checker, consent, lexer::tokenize, parser::parse, types};

#[cfg(feature = "codegen")]
fn assert_five_tier_parity(src: &str, expected: &[&str]) {
    let prog = parse(tokenize(src).expect("lex")).expect("parse");
    types::check(&prog).expect("typecheck");
    consent::check_consent(&prog).expect("consent check");
    borrow_checker::check_program(&prog).expect("borrow check");

    let tmp = tempfile::tempdir().expect("tempdir");
    let src_file = tmp.path().join("r4_parity_case.hr");
    std::fs::write(&src_file, src).expect("write parity source");
    let llvm_bin = tmp.path().join("r4_llvm_bin");
    let gcc_bin = tmp.path().join("r4_gcc_bin");
    let hr_bin = common::hr_binary();

    hr_lang::codegen::compile(
        &prog,
        llvm_bin.to_str().unwrap(),
        hr_lang::codegen::OptLevel::O2,
    )
    .expect("LLVM AOT compile");

    let has_gccjit = match hr_lang::gcc::ffi::LibGccJit::get() {
        Ok(_) => true,
        Err(err) => {
            assert!(
                std::env::var_os("HR_REQUIRE_GCCJIT").is_none(),
                "HR_REQUIRE_GCCJIT is set but libgccjit failed to load: {err:?}"
            );
            false
        }
    };
    if has_gccjit {
        hr_lang::gcc::compile(
            &prog,
            gcc_bin.to_str().unwrap(),
            hr_lang::gcc::GccOptLevel::O2,
        )
        .expect("GCC AOT compile");
    }

    let s_arg = src_file.to_str().unwrap();
    let run_cli = |args: &[&str]| {
        std::process::Command::new(&hr_bin)
            .args(args)
            .output()
            .expect("hr-lang cli")
    };
    let llvm_out = std::process::Command::new(&llvm_bin)
        .output()
        .expect("run llvm_bin");

    for (tier, out) in [
        ("interpreter (run)", run_cli(&["run", s_arg])),
        (
            "adaptive JIT (run --jit)",
            run_cli(&["run", "--jit", s_arg]),
        ),
        ("LLVM MCJIT (jit)", run_cli(&["jit", s_arg])),
        ("LLVM AOT (-O2)", llvm_out),
    ] {
        assert!(
            out.status.success(),
            "{tier} failed (status {:?}): stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        let lines: Vec<&str> = std::str::from_utf8(&out.stdout)
            .unwrap()
            .lines()
            .map(str::trim_end)
            .collect();
        assert_eq!(lines, expected, "{tier} parity mismatch");
    }

    if has_gccjit {
        let g_out = std::process::Command::new(&gcc_bin)
            .output()
            .expect("run gcc_bin");
        assert!(
            g_out.status.success(),
            "GCC AOT (-O2) failed (status {:?}): stderr={}",
            g_out.status,
            String::from_utf8_lossy(&g_out.stderr)
        );
        let gcc_lines: Vec<&str> = std::str::from_utf8(&g_out.stdout)
            .unwrap()
            .lines()
            .map(str::trim_end)
            .collect();
        assert_eq!(gcc_lines, expected, "GCC AOT (-O2) parity mismatch");
    }
}

#[cfg(feature = "codegen")]
#[test]
fn test_r4_b_blocker2_array_pop_withdraw_option_5tier_parity() {
    let src = r#"
cook show_opt_i |Option[d-_-b] o| {uwu}
    vibe_check o {uwu}
        |> bet(v) => ngl ({{i:}} o_o (v ~~~> $_$)) >_< xD
        |> nope => ngl {{i:none}} >_< xD
    {owo}
{owo}
cook show_opt_s |Option[$_$] o| {uwu}
    vibe_check o {uwu}
        |> bet(v) => ngl ({{s:[}} o_o v o_o {{]}}) >_< xD
        |> nope => ngl {{s:none}} >_< xD
    {owo}
{owo}
cook show_opt_f |Option[d-__-b] o| {uwu}
    vibe_check o {uwu}
        |> bet(v) => ngl ({{f:}} o_o (v ~~~> $_$)) >_< xD
        |> nope => ngl {{f:none}} >_< xD
    {owo}
{owo}
cook show_opt_b |Option[vibes] o| {uwu}
    vibe_check o {uwu}
        |> bet(v) => ngl ({{b:}} o_o (v ~~~> $_$)) >_< xD
        |> nope => ngl {{b:none}} >_< xD
    {owo}
{owo}

jk [d-_-b] vi ~> [0, 42] >_<
show_opt_i (withdraw vi //) // >_<
show_opt_i (withdraw vi //) // >_<
show_opt_i (withdraw vi //) // >_<
show_opt_i (withdraw vi //) // >_<

jk [$_$] vs ~> [{{}}, {{hi}}] >_<
show_opt_s (withdraw vs //) // >_<
show_opt_s (withdraw vs //) // >_<
show_opt_s (withdraw vs //) // >_<
show_opt_s (withdraw vs //) // >_<

jk [d-__-b] vf ~> [0.0, 2.5] >_<
show_opt_f (withdraw vf //) // >_<
show_opt_f (withdraw vf //) // >_<
show_opt_f (withdraw vf //) // >_<
show_opt_f (withdraw vf //) // >_<

jk [vibes] vb ~> [nah, love] >_<
show_opt_b (withdraw vb //) // >_<
show_opt_b (withdraw vb //) // >_<
show_opt_b (withdraw vb //) // >_<
show_opt_b (withdraw vb //) // >_<

jk [$_$] vs_inline ~> [{{direct_s}}] >_<
vibe_check (withdraw vs_inline //) {uwu}
    |> bet(x) => ngl ({{inline:}} o_o x) >_< xD
    |> nope => ngl {{inline:none}} >_< xD
{owo}
vibe_check (withdraw vs_inline //) {uwu}
    |> bet(x) => ngl ({{inline:}} o_o x) >_< xD
    |> nope => ngl {{inline:none}} >_< xD
{owo}
jk [d-_-b] vi_print ~> [7] >_<
ngl (withdraw vi_print //) >_<
ngl (withdraw vi_print //) >_<
jk [$_$] vs_print ~> [{{ok}}] >_<
ngl (withdraw vs_print //) >_<
ngl (withdraw vs_print //) >_<
"#;
    let expected = [
        "i:42",
        "i:0",
        "i:none",
        "i:none",
        "s:[hi]",
        "s:[]",
        "s:none",
        "s:none",
        "f:2.5",
        "f:0",
        "f:none",
        "f:none",
        "b:love",
        "b:nah",
        "b:none",
        "b:none",
        "inline:direct_s",
        "inline:none",
        "bet(7)",
        "nope",
        "bet(ok)",
        "nope",
    ];
    assert_five_tier_parity(src, &expected);
}

#[cfg(feature = "codegen")]
#[test]
fn test_r4_b_high1_empty_typed_string_array_5tier_parity() {
    let src = r#"
aka MyStr ~> $_$ >_<
aka StrVec ~> [MyStr] >_<

drip Bucket {uwu}
    [$_$] items >_<
{owo}

cook mk_empty_strs || ~> [$_$] {uwu}
    cooked [] >_<
{owo}

jk [$_$] arr ~> [] >_<
yeet arr / {{alpha}} // >_<
yeet arr / {{beta}} // >_<
ngl #arr >_<
ngl arr@0 >_<
ngl arr@1 >_<
arr@0 ~> {{ALPHA}} >_<
ngl arr@0 >_<
ngl (arr's contains {{beta}} //) >_<
grind s <-- arr {uwu}
    ngl ({{g:}} o_o s) >_<
{owo}
vibe_check (withdraw arr //) {uwu}
    |> bet(v) => ngl ({{pop:}} o_o v) >_< xD
    |> nope => ngl {{pop:none}} >_< xD
{owo}
arr's clear // >_<
ngl #arr >_<

arr ~> [] >_<
yeet arr / {{reassigned}} // >_<
ngl arr@0 >_<

jk Bucket bk ~> Bucket {| items: [] |} >_<
yeet (bk's items) / {{in_struct}} // >_<
ngl (bk's items)@0 >_<

jk [$_$] from_fn ~> mk_empty_strs // >_<
yeet from_fn / {{from_ret}} // >_<
ngl from_fn@0 >_<

jk StrVec sv ~> [] >_<
yeet sv / {{aliased_empty}} // >_<
ngl sv@0 >_<
"#;
    let expected = [
        "2",
        "alpha",
        "beta",
        "ALPHA",
        "love",
        "g:ALPHA",
        "g:beta",
        "pop:beta",
        "0",
        "reassigned",
        "in_struct",
        "from_ret",
        "aliased_empty",
    ];
    assert_five_tier_parity(src, &expected);

    // Defensive runtime promotion: empty IntArray promoted to MutableStringArray on array_push_str
    let h = hr_runtime::handles::array_new_int();
    assert!(hr_runtime::handles::is_int_array(h));
    hr_runtime::handles::array_push_str(h, "promoted");
    assert!(!hr_runtime::handles::is_int_array(h));
    assert_eq!(hr_runtime::handles::array_len(h), 1);
    let raw = hr_runtime::handles::array_get_str(h, 0);
    assert!(!raw.is_null());
    let s = unsafe { std::ffi::CStr::from_ptr(raw) }
        .to_string_lossy()
        .into_owned();
    unsafe { hr_runtime::hr_str_free(raw) };
    assert_eq!(s, "promoted");
    hr_runtime::handles::array_set_str(h, 0, "updated");
    let popped = hr_runtime::handles::array_pop_str(h);
    assert!(!popped.is_null());
    let ps = unsafe { std::ffi::CStr::from_ptr(popped) }
        .to_string_lossy()
        .into_owned();
    unsafe { hr_runtime::hr_str_free(popped) };
    assert_eq!(ps, "updated");
    assert_eq!(hr_runtime::handles::array_len(h), 0);
    hr_runtime::hr_array_free(h);
}

#[cfg(feature = "codegen")]
#[test]
fn test_r4_b_high2_recursive_aka_alias_arrays_hashmaps_5tier_parity() {
    let src = r#"
aka MyStr ~> $_$ >_<
aka MyStr2 ~> MyStr >_<
aka StrVec ~> [MyStr2] >_<
aka StrMap ~> HashMap[MyStr2, MyStr2] >_<
aka IntKey ~> d-_-b >_<
aka FloatVal ~> d-__-b >_<
aka IntFloatMap ~> HashMap[IntKey, FloatVal] >_<
aka FloatVec ~> [FloatVal] >_<

jk StrVec sv ~> [{{a}}, {{b}}] >_<
ngl sv@0 >_<
yeet sv / {{c}} // >_<
yeet sv / {{d}} // >_<
ngl (sv's contains {{c}} //) >_<
grind s <-- sv {uwu}
    ngl ({{sv:}} o_o s) >_<
{owo}
vibe_check (withdraw sv //) {uwu}
    |> bet(x) => ngl ({{w:}} o_o x) >_< xD
    |> nope => ngl {{w:none}} >_< xD
{owo}
vibe_check (withdraw sv //) {uwu}
    |> bet(x) => ngl ({{p:}} o_o x) >_< xD
    |> nope => ngl {{p:none}} >_< xD
{owo}

jk StrMap sm ~> {| {{k1}}: {{v1}} |} >_<
ngl sm@{{k1}} >_<
sm's insert {{k2}} / {{v2}} // >_<
ngl (sm's contains {{k2}} //) >_<
vibe_check (sm's get {{k2}} //) {uwu}
    |> bet(v) => ngl ({{get:}} o_o v) >_< xD
    |> nope => ngl {{get:none}} >_< xD
{owo}
jk StrMap sm1 ~> {| {{only_k}}: {{only_v}} |} >_<
fr [MyStr] ks ~> sm1's keys // >_<
fr [MyStr] vs ~> sm1's values // >_<
ngl ks@0 >_<
ngl vs@0 >_<
grind kv <-- sm1 {uwu}
    ngl ((kv's 0) o_o {{=}} o_o (kv's 1)) >_<
{owo}

jk IntFloatMap ifm ~> {| 7: 3.5 |} >_<
ngl ifm@7 >_<
vibe_check (ifm's get 7 //) {uwu}
    |> bet(fv) => ngl ({{ifm:}} o_o (fv ~~~> $_$)) >_< xD
    |> nope => ngl {{ifm:none}} >_< xD
{owo}

jk FloatVec fvec ~> [1.25, 2.75] >_<
ngl fvec@1 >_<
grind fv <-- fvec {uwu}
    ngl ({{fv:}} o_o (fv ~~~> $_$)) >_<
{owo}
"#;
    let expected = [
        "a",
        "love",
        "sv:a",
        "sv:b",
        "sv:c",
        "sv:d",
        "w:d",
        "p:c",
        "v1",
        "love",
        "get:v2",
        "only_k",
        "only_v",
        "only_k=only_v",
        "3.5",
        "ifm:3.5",
        "2.75",
        "fv:1.25",
        "fv:2.75",
    ];
    assert_five_tier_parity(src, &expected);
}

#[cfg(feature = "codegen")]
#[test]
fn test_r4_b_high3_withdraw_through_mut_ref_5tier_parity() {
    let src = r#"
aka MyStr ~> $_$ >_<
aka StrVec ~> [MyStr] >_<

cook pop_i |&jk [d-_-b] pv| ~> Option[d-_-b] {uwu}
    cooked withdraw pv // >_<
{owo}
cook pop_s |&jk [$_$] pv| ~> Option[$_$] {uwu}
    cooked withdraw pv // >_<
{owo}
cook pop_f |&jk [d-__-b] pv| ~> Option[d-__-b] {uwu}
    cooked withdraw pv // >_<
{owo}
cook pop_alias |&jk StrVec pv| ~> Option[MyStr] {uwu}
    cooked withdraw pv // >_<
{owo}
cook pop_method_ref |&jk [$_$] pv| ~> Option[$_$] {uwu}
    cooked withdraw pv // >_<
{owo}

jk [d-_-b] vi ~> [10, 20] >_<
vibe_check (pop_i &jk vi //) {uwu}
    |> bet(v) => ngl v >_< xD
    |> nope => ngl {{none_i}} >_< xD
{owo}
vibe_check (pop_i &jk vi //) {uwu}
    |> bet(v) => ngl v >_< xD
    |> nope => ngl {{none_i}} >_< xD
{owo}
vibe_check (pop_i &jk vi //) {uwu}
    |> bet(v) => ngl v >_< xD
    |> nope => ngl {{none_i}} >_< xD
{owo}
ngl #vi >_<

jk [$_$] vs ~> [{{first}}, {{second}}] >_<
vibe_check (pop_s &jk vs //) {uwu}
    |> bet(v) => ngl v >_< xD
    |> nope => ngl {{none_s}} >_< xD
{owo}
vibe_check (pop_s &jk vs //) {uwu}
    |> bet(v) => ngl v >_< xD
    |> nope => ngl {{none_s}} >_< xD
{owo}
vibe_check (pop_s &jk vs //) {uwu}
    |> bet(v) => ngl v >_< xD
    |> nope => ngl {{none_s}} >_< xD
{owo}
ngl #vs >_<

jk [d-__-b] vf ~> [4.5] >_<
vibe_check (pop_f &jk vf //) {uwu}
    |> bet(v) => ngl v >_< xD
    |> nope => ngl {{none_f}} >_< xD
{owo}
vibe_check (pop_f &jk vf //) {uwu}
    |> bet(v) => ngl v >_< xD
    |> nope => ngl {{none_f}} >_< xD
{owo}

jk StrVec sv ~> [{{alias_pop}}] >_<
vibe_check (pop_alias &jk sv //) {uwu}
    |> bet(v) => ngl v >_< xD
    |> nope => ngl {{none_a}} >_< xD
{owo}
vibe_check (pop_alias &jk sv //) {uwu}
    |> bet(v) => ngl v >_< xD
    |> nope => ngl {{none_a}} >_< xD
{owo}
jk [$_$] vm ~> [{{method_ref_pop}}] >_<
vibe_check (pop_method_ref &jk vm //) {uwu}
    |> bet(v) => ngl v >_< xD
    |> nope => ngl {{none_m}} >_< xD
{owo}
vibe_check (pop_method_ref &jk vm //) {uwu}
    |> bet(v) => ngl v >_< xD
    |> nope => ngl {{none_m}} >_< xD
{owo}
"#;
    let expected = [
        "20",
        "10",
        "none_i",
        "0",
        "second",
        "first",
        "none_s",
        "0",
        "4.5",
        "none_f",
        "alias_pop",
        "none_a",
        "method_ref_pop",
        "none_m",
    ];
    assert_five_tier_parity(src, &expected);
}

#[cfg(feature = "codegen")]
#[test]
fn test_r4_b_high4_gcc_typed_non_struct_deref_5tier_parity() {
    let src = r#"
drip RefHolder {uwu}
    &$_$ sp >_<
    &d-__-b fp >_<
    &vibes bp >_<
    &d-_-b ip >_<
{owo}

drip MutRefHolder {uwu}
    &jk $_$ msp >_<
    &jk d-__-b mfp >_<
    &jk vibes mbp >_<
    &jk d-_-b mip >_<
{owo}

cook read_refs |&$_$ rs, &d-__-b rf, &vibes rb, &d-_-b ri| {uwu}
    ngl (*rs) >_<
    ngl (*rf) >_<
    ngl (*rb) >_<
    ngl (*ri) >_<
{owo}

cook mutate_refs |&jk $_$ rs, &jk d-__-b rf, &jk vibes rb, &jk d-_-b ri| {uwu}
    *rs ~> {{mutated_s}} >_<
    *rf ~> 6.25 >_<
    *rb ~> nah >_<
    *ri ~> 99 >_<
{owo}

cook read_double_ptr |&jk &$_$ pp, &$_$ alt| {uwu}
    ngl (**pp) >_<
    *pp ~> alt >_<
    ngl (**pp) >_<
{owo}

jk $_$ s ~> {{hello}} >_<
jk d-__-b f ~> 3.5 >_<
jk vibes b ~> love >_<
jk d-_-b i ~> 42 >_<

read_refs &s / &f / &b / &i // >_<

{uwu}
    fr RefHolder rh ~> RefHolder {| sp: &s, fp: &f, bp: &b, ip: &i |} >_<
    ngl (*(rh's sp)) >_<
    ngl (*(rh's fp)) >_<
    ngl (*(rh's bp)) >_<
    ngl (*(rh's ip)) >_<
{owo}

mutate_refs &jk s / &jk f / &jk b / &jk i // >_<
ngl s >_<
ngl f >_<
ngl b >_<
ngl i >_<

{uwu}
    fr MutRefHolder mh ~> MutRefHolder {| msp: &jk s, mfp: &jk f, mbp: &jk b, mip: &jk i |} >_<
    *(mh's msp) ~> {{via_holder}} >_<
    *(mh's mfp) ~> 9.75 >_<
    *(mh's mbp) ~> love >_<
    *(mh's mip) ~> 777 >_<
{owo}
ngl s >_<
ngl f >_<
ngl b >_<
ngl i >_<

fr $_$ s1 ~> {{ptr_one}} >_<
fr $_$ s2 ~> {{ptr_two}} >_<
jk &$_$ p ~> &s1 >_<
read_double_ptr &jk p / &s2 // >_<
ngl (*p) >_<

jk Option[d-_-b] opt ~> bet(123) >_<
fr &Option[d-_-b] ro ~> &opt >_<
vibe_check (*ro) {uwu}
    |> bet(v) => ngl v >_< xD
    |> nope => ngl {{opt_none}} >_< xD
{owo}

aka AliasStr ~> $_$ >_<
jk AliasStr astr ~> {{alias_ref_before}} >_<
{uwu}
    fr &jk AliasStr ar ~> &jk astr >_<
    ngl (*ar) >_<
    *ar ~> {{alias_ref_after}} >_<
{owo}
ngl astr >_<
"#;
    let expected = [
        "hello",
        "3.5",
        "love",
        "42",
        "hello",
        "3.5",
        "love",
        "42",
        "mutated_s",
        "6.25",
        "nah",
        "99",
        "via_holder",
        "9.75",
        "love",
        "777",
        "ptr_one",
        "ptr_two",
        "ptr_two",
        "123",
        "alias_ref_before",
        "alias_ref_after",
    ];
    assert_five_tier_parity(src, &expected);
}

#[cfg(feature = "codegen")]
#[test]
fn test_r5_b_high1_side_quest_outer_captures_5tier_parity() {
    let src = r#"
drip Stats {uwu}
    d-_-b base >_<
    d-_-b bonus >_<
    $_$ label >_<
{owo}

lock_in Stats {uwu}
    cook total |me| ~> d-_-b {uwu}
        cooked my base +_+ my bonus >_<
    {owo}
    cook spawn_total |me| ~> Task[d-_-b] {uwu}
        cooked (side_quest {uwu}
            cooked my base +_+ my bonus >_<
        {owo}) >_<
    {owo}
{owo}

cook spawn_add |d-_-b base| ~> Task[d-_-b] {uwu}
    fr $_$ owned_tag ~> {{worker_}} o_o {{payload}} >_<
    cooked (side_quest {uwu}
        cooked base +_+ #owned_tag >_<
    {owo}) >_<
{owo}

cook spawn_after_exit |d-_-b seed| ~> Task[d-_-b] {uwu}
    cooked (side_quest {uwu}
        cooked seed +_+ 10 >_<
    {owo}) >_<
{owo}

slob(100)
cook spawn_under_slob |d-_-b base| ~> Task[d-_-b] {uwu}
    cooked (side_quest {uwu}
        cooked base *_* 2 >_<
    {owo}) >_<
{owo}

cook spawn_cond_str |vibes take_it| ~> Task[d-_-b] {uwu}
    fr $_$ s ~> {{cond_}} o_o {{str}} >_<
    cooked (side_quest {uwu}
        vibe take_it {uwu}
            fr $_$ moved ~> s >_<
            cooked #moved >_<
        {owo}
        cooked 1 >_<
    {owo}) >_<
{owo}

fr d-_-b x ~> 41 >_<
fr Task[d-_-b] h_int ~> side_quest {uwu}
    cooked x +_+ 1 >_<
{owo} >_<
ngl (loot h_int //) >_<

fr d-_-b count ~> 7 >_<
fr $_$ greeting ~> {{hello_}} o_o {{world}} >_<
fr d-__-b scale ~> 2.5 >_<
fr vibes boosted ~> love >_<
fr Stats st ~> Stats {| base: 10, bonus: 5, label: {{squad}} |} >_<
fr Option[d-_-b] maybe_extra ~> bet(3) >_<

fr Task[d-_-b] h_multi ~> side_quest {uwu}
    fr d-_-b scaled ~> (scale *_* 4.0) ~~~> d-_-b >_<
    fr d-_-b boost_val ~> vibe boosted {uwu} 100 >_< {owo} mid {uwu} 0 >_< {owo} >_<
    jk d-_-b opt_val ~> 0 >_<
    vibe_check maybe_extra {uwu}
        |> bet(v) => opt_val ~> v >_< xD
        |> nope => opt_val ~> 0 >_< xD
    {owo}
    jk d-_-b loop_acc ~> 0 >_<
    grind i <-- 0..3 {uwu}
        loop_acc ~> loop_acc +_+ i >_<
    {owo}
    fr d-_-b label_len ~> #(st's label) >_<
    cooked count +_+ #greeting +_+ scaled +_+ boost_val +_+ (st's total //) +_+ label_len +_+ opt_val +_+ loop_acc >_<
{owo} >_<
ngl (loot h_multi //) >_<

fr Task[d-_-b] h_after_exit ~> spawn_after_exit 32 // >_<
ngl (loot h_after_exit //) >_<

fr Task[d-_-b] h_owned_str ~> spawn_add 10 // >_<
ngl (loot h_owned_str //) >_<

fr d-_-b outer_n ~> 100 >_<
fr Task[d-_-b] h_nested ~> side_quest {uwu}
    fr Task[d-_-b] inner_h ~> side_quest {uwu}
        cooked outer_n +_+ 23 >_<
    {owo} >_<
    cooked (loot inner_h //) +_+ 7 >_<
{owo} >_<
ngl (loot h_nested //) >_<

fr d-_-b tail_base ~> 20 >_<
fr Task[d-_-b] h_tail ~> side_quest {uwu}
    tail_base *_* 3 >_<
{owo} >_<
ngl (loot h_tail //) >_<

fr d-_-b shadow_var ~> 50 >_<
fr Task[d-_-b] h_shadow ~> side_quest {uwu}
    fr d-_-b captured_before ~> shadow_var >_<
    fr d-_-b shadow_var ~> 5 >_<
    cooked captured_before +_+ shadow_var >_<
{owo} >_<
ngl (loot h_shadow //) >_<

fr $_$ interp_name ~> {{agent}} o_o {{_42}} >_<
fr Task[d-_-b] h_interp ~> side_quest {uwu}
    fr $_$ msg ~> {{{hi:{{interp_name}}!}}} >_<
    cooked #msg >_<
{owo} >_<
ngl (loot h_interp //) >_<

fr Task[d-_-b] h_nocap ~> side_quest {uwu}
    cooked 99 >_<
{owo} >_<
ngl (loot h_nocap //) >_<

fr Task[d-_-b] h_slob ~> spawn_under_slob 21 // >_<
ngl (loot h_slob //) >_<

fr Stats st_self ~> Stats {| base: 13, bonus: 8, label: {{me}} |} >_<
fr Task[d-_-b] h_self ~> st_self's spawn_total // >_<
ngl (loot h_self //) >_<

jk d-_-b loop_sum ~> 0 >_<
grind idx <-- 1..4 {uwu}
    fr Task[d-_-b] h_loop ~> side_quest {uwu}
        cooked idx *_* 10 >_<
    {owo} >_<
    loop_sum ~> loop_sum +_+ (loot h_loop //) >_<
{owo}
ngl loop_sum >_<

fr Task[d-_-b] h_cond_t ~> spawn_cond_str love // >_<
fr Task[d-_-b] h_cond_f ~> spawn_cond_str nah // >_<
ngl (loot h_cond_t //) >_<
ngl (loot h_cond_f //) >_<
"#;
    // h_int: 41 + 1 = 42
    // h_multi: 7 + 11 ("hello_world") + 10 (2.5*4.0) + 100 + 15 (10+5) + 5 ("squad") + 3 + 3 (0+1+2) = 154
    // h_after_exit: 32 + 10 = 42
    // h_owned_str: 10 + 14 ("worker_payload") = 24
    // h_nested: (100 + 23) + 7 = 130
    // h_tail: 20 * 3 = 60
    // h_shadow: 50 + 5 = 55
    // h_interp: #"hi:agent_42!" = 12
    // h_nocap: 99, h_slob: 42, h_self: 21, loop_sum: 10+20+30=60, cond_t: 8, cond_f: 1
    let expected = [
        "42", "154", "42", "24", "130", "60", "55", "12", "99", "42", "21", "60", "8", "1",
    ];
    assert_five_tier_parity(src, &expected);
}

#[cfg(feature = "codegen")]
#[test]
fn test_r6_side_quest_capture_ownership_5tier_parity() {
    let src = r#"
aka IntList ~> [d-_-b] >_<
aka StrList ~> [$_$] >_<
aka ScoreMap ~> HashMap[$_$, d-_-b] >_<
aka StrAlias ~> $_$ >_<

drip Payload {uwu}
    d-_-b a >_<
    d-_-b b >_<
{owo}

mood Packet {uwu}
    Data(Payload) >_<
    Tagged($_$, d-_-b) >_<
    Empty >_<
{owo}

aka PktAlias ~> Packet >_<

drip Guard {uwu}
    d-_-b id >_<
{owo}

aka GuardAlias ~> Guard >_<

aura Crashout {uwu}
    cook on_crashout |me| >_<
{owo}

lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu}
        ngl ({{drop:}} o_o (my id ~~~> $_$)) >_<
    {owo}
{owo}

cook spawn_arrays || ~> Task[d-_-b] {uwu}
    fr IntList nums ~> [10, 20, 30] >_<
    fr StrList words ~> [{{alpha}}, {{beta}}] >_<
    fr StrAlias note ~> {{own_}} o_o {{str}} >_<
    cooked (side_quest {uwu}
        thread's sleep 30 // >_<
        cooked #nums +_+ nums@2 +_+ #(words@1) +_+ #note >_<
    {owo}) >_<
{owo}

cook spawn_hashmap || ~> Task[d-_-b] {uwu}
    jk ScoreMap scores ~> {| {{alice}}: 17, {{bob}}: 25 |} >_<
    cooked (side_quest {uwu}
        thread's sleep 30 // >_<
        cooked scores@{{alice}} +_+ scores@{{bob}} +_+ #scores >_<
    {owo}) >_<
{owo}

cook spawn_pkt |d-_-b x| ~> Task[d-_-b] {uwu}
    fr PktAlias p1 ~> Data (Payload {| a: x, b: 12 |}) // >_<
    fr Packet p2 ~> Tagged ({{msg_}} o_o {{ok}}) / 9 // >_<
    cooked (side_quest {uwu}
        thread's sleep 30 // >_<
        jk d-_-b s1 ~> 0 >_<
        vibe_check p1 {uwu}
            |> Data(pl) => s1 ~> pl's a +_+ pl's b >_< xD
            |> Tagged(_, _) => s1 ~> 0 >_< xD
            |> Empty => s1 ~> 0 >_< xD
        {owo}
        jk d-_-b s2 ~> 0 >_<
        vibe_check p2 {uwu}
            |> Data(_) => s2 ~> 0 >_< xD
            |> Tagged(lbl, k) => s2 ~> #lbl +_+ k >_< xD
            |> Empty => s2 ~> 0 >_< xD
        {owo}
        cooked s1 +_+ s2 >_<
    {owo}) >_<
{owo}

cook spawn_guard |d-_-b id| ~> Task[d-_-b] {uwu}
    fr GuardAlias g ~> Guard {| id: id |} >_<
    fr Guard uncaptured ~> Guard {| id: 999 |} >_<
    cooked (side_quest {uwu}
        thread's sleep 60 // >_<
        ngl ({{work:}} o_o (g's id ~~~> $_$)) >_<
        cooked g's id >_<
    {owo}) >_<
{owo}

fr Task[d-_-b] h_arr ~> spawn_arrays // >_<
ngl ({{arr:}} o_o ((loot h_arr //) ~~~> $_$)) >_<

fr Task[d-_-b] h_map ~> spawn_hashmap // >_<
ngl ({{map:}} o_o ((loot h_map //) ~~~> $_$)) >_<

fr Task[d-_-b] h_pkt ~> spawn_pkt 5 // >_<
ngl ({{pkt:}} o_o ((loot h_pkt //) ~~~> $_$)) >_<

{uwu}
    fr Task[d-_-b] hg ~> spawn_guard 7 // >_<
    ngl {{parent_returned}} >_<
    fr d-_-b gv ~> loot hg // >_<
    ngl ({{done:}} o_o (gv ~~~> $_$)) >_<
{owo}

{uwu}
    fr Guard outer_g ~> Guard {| id: 555 |} >_<
    fr Task[d-_-b] h_ign ~> side_quest {uwu}
        cooked 11 >_<
    {owo} >_<
    ngl ({{ign:}} o_o ((loot h_ign //) ~~~> $_$)) >_<
    ngl ({{outer:}} o_o (outer_g's id ~~~> $_$)) >_<
{owo}
"#;
    let expected = [
        "arr:44",
        "map:44",
        "pkt:32",
        "drop:999",
        "parent_returned",
        "work:7",
        "drop:7",
        "done:7",
        "ign:11",
        "outer:555",
        "drop:555",
    ];
    assert_five_tier_parity(src, &expected);
}

#[cfg(feature = "codegen")]
#[test]
fn test_r7_task_typed_loot_enum_str_float_crashout_5tier_parity() {
    let src = r#"
mood Packet {uwu}
    Pair(d-_-b, $_$) >_<
    Empty >_<
{owo}

drip Guard {uwu}
    d-_-b id >_<
{owo}

aura Crashout {uwu}
    cook on_crashout |me| >_<
{owo}

lock_in Guard's Crashout {uwu}
    cook on_crashout |me| {uwu}
        ngl ({{drop:}} o_o (my id ~~~> $_$)) >_<
    {owo}
{owo}

aka StrTask ~> Task[$_$] >_<

cook spawn_pkt_cooked || ~> Task[Packet] {uwu}
    cooked (side_quest {uwu}
        cooked Pair 42 / ({{enum_}} o_o {{ok}}) // >_<
    {owo}) >_<
{owo}

cook spawn_aliased_str || ~> StrTask {uwu}
    cooked (side_quest {uwu}
        cooked {{alias_}} o_o {{task}} >_<
    {owo}) >_<
{owo}

cook spawn_guard_task |d-_-b id| ~> Task[Guard] {uwu}
    cooked (side_quest {uwu}
        fr Guard g ~> Guard {| id: id |} >_<
        ngl ({{work:}} o_o (g's id ~~~> $_$)) >_<
        cooked g >_<
    {owo}) >_<
{owo}

fr h_pkt1 ~> spawn_pkt_cooked // >_<
fr p1 ~> loot h_pkt1 // >_<
vibe_check p1 {uwu}
    |> Pair(n, s) => ngl ((n ~~~> $_$) o_o {{:}} o_o s) >_< xD
    |> Empty => ngl {{empty}} >_< xD
{owo}

fr h_pkt2 ~> side_quest {uwu}
    Pair 7 / ({{tail_}} o_o {{pkt}}) // >_<
{owo} >_<
fr p2 ~> loot h_pkt2 // >_<
vibe_check p2 {uwu}
    |> Pair(n, s) => ngl ((n ~~~> $_$) o_o {{:}} o_o s) >_< xD
    |> Empty => ngl {{empty}} >_< xD
{owo}

fr h_s1 ~> side_quest {uwu}
    cooked {{hello_}} o_o {{from_task}} >_<
{owo} >_<
fr h_s2 ~> side_quest {uwu}
    ({{hello_}} o_o {{task2!}}) >_<
{owo} >_<
fr $_$ msg1 ~> loot h_s1 // >_<
fr msg2 ~> loot h_s2 // >_<
ngl (msg1 o_o {{|}} o_o msg2) >_<

fr h_as ~> spawn_aliased_str // >_<
fr s_alias ~> loot h_as // >_<
ngl s_alias >_<

fr h_f_neg0 ~> side_quest {uwu}
    cooked -_- 0.0 >_<
{owo} >_<
fr h_f_val ~> side_quest {uwu}
    cooked 3.5 >_<
{owo} >_<
fr h_f_tail ~> side_quest {uwu}
    1.25 >_<
{owo} >_<
fr d-__-b f_neg0 ~> loot h_f_neg0 // >_<
fr f_val ~> loot h_f_val // >_<
fr f_tail ~> loot h_f_tail // >_<
ngl f_neg0 >_<
ngl f_val >_<
ngl f_tail >_<

fr h_b1 ~> side_quest {uwu}
    cooked love >_<
{owo} >_<
fr h_b2 ~> side_quest {uwu}
    cooked nah >_<
{owo} >_<
fr b1 ~> loot h_b1 // >_<
fr vibes b2 ~> loot h_b2 // >_<
ngl b1 >_<
ngl b2 >_<

fr h_arr ~> side_quest {uwu}
    cooked [{{one}}, {{two}}] >_<
{owo} >_<
fr strs ~> loot h_arr // >_<
ngl ((((#strs) ~~~> $_$) o_o {{:}} o_o strs@1)) >_<

fr h_opt1 ~> side_quest {uwu}
    cooked bet({{found}} o_o {{_it}}) >_<
{owo} >_<
fr h_opt2 ~> side_quest {uwu}
    cooked nope >_<
{owo} >_<
fr opt1 ~> loot h_opt1 // >_<
fr Option[$_$] opt2 ~> loot h_opt2 // >_<
vibe_check opt1 {uwu}
    |> bet(s) => ngl ({{opt:}} o_o s) >_< xD
    |> nope => ngl {{opt:none}} >_< xD
{owo}
vibe_check opt2 {uwu}
    |> bet(s) => ngl ({{opt:}} o_o s) >_< xD
    |> nope => ngl {{opt:none}} >_< xD
{owo}

fr h_tup ~> side_quest {uwu}
    cooked (19, {{tup_}} o_o {{ok}}) >_<
{owo} >_<
fr pair ~> loot h_tup // >_<
ngl (((pair's 0) ~~~> $_$) o_o {{:}} o_o (pair's 1)) >_<

fr h_outer ~> side_quest {uwu}
    cooked (side_quest {uwu}
        cooked 77 >_<
    {owo}) >_<
{owo} >_<
fr h_inner ~> loot h_outer // >_<
ngl (loot h_inner //) >_<

{uwu}
    fr h_g1 ~> spawn_guard_task 33 // >_<
    fr _v ~> loot h_g1 // >_<
    ngl {{after_loot}} >_<
{owo}

{uwu}
    fr h_g2 ~> spawn_guard_task 44 // >_<
    fr Guard v ~> loot h_g2 // >_<
    ngl ({{after_loot_ann:}} o_o (v's id ~~~> $_$)) >_<
{owo}
"#;
    let expected = [
        "42:enum_ok",
        "7:tail_pkt",
        "hello_from_task|hello_task2!",
        "alias_task",
        "-0",
        "3.5",
        "1.25",
        "love",
        "nah",
        "2:two",
        "opt:found_it",
        "opt:none",
        "19:tup_ok",
        "77",
        "work:33",
        "after_loot",
        "drop:33",
        "work:44",
        "after_loot_ann:44",
        "drop:44",
    ];
    assert_five_tier_parity(src, &expected);
}
