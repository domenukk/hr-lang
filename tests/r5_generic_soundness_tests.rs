//! Gate R soundness regression suite for Track R5 `[BLOCKER-1]`:
//! Generic type parameter `T` borrow/out-param/return/block-escape/`side_quest` soundness.

use hr_lang::{borrow_checker, consent, lexer, middle, parser, types};

fn parse_program(src: &str) -> hr_lang::ast::Program {
    let tokens = lexer::tokenize(src).unwrap_or_else(|e| panic!("lex failed: {e:?}\n{src}"));
    let mut prog = parser::parse(tokens).unwrap_or_else(|e| panic!("parse failed: {e:?}\n{src}"));
    middle::desugar_templates_and_normalize_types(&mut prog.items);
    prog
}

fn assert_rejects_both(tag: &str, cases: &[(&str, &str)]) {
    for (label, src) in cases {
        let prog = parse_program(src);
        types::check(&prog)
            .unwrap_or_else(|e| panic!("{tag} [{label}] must typecheck first: {e:?}\n{src}"));
        assert!(
            consent::check_consent(&prog).is_err(),
            "{tag} [{label}] MUST fail consent::check_consent:\n{src}"
        );
        assert!(
            borrow_checker::check_program(&prog).is_err(),
            "{tag} [{label}] MUST fail borrow_checker::check_program:\n{src}"
        );
    }
}

fn assert_accepts_both(tag: &str, cases: &[(&str, &str)]) {
    for (label, src) in cases {
        let prog = parse_program(src);
        types::check(&prog)
            .unwrap_or_else(|e| panic!("{tag} ok [{label}] types failed: {e:?}\n{src}"));
        consent::check_consent(&prog)
            .unwrap_or_else(|e| panic!("{tag} ok [{label}] consent failed: {e:?}\n{src}"));
        borrow_checker::check_program(&prog)
            .unwrap_or_else(|e| panic!("{tag} ok [{label}] borrow_checker failed: {e:?}\n{src}"));
    }
}

#[test]
fn test_r5_blocker1_repro_1a_generic_out_param_and_aura_mutation() {
    let cases: &[(&str, &str)] = &[
        (
            "1A-called-with-colliding-reader",
            "aura Stashable {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] >_< {owo}\n\
             drip Holder {uwu} &$_$ ptr >_< {owo}\n\
             lock_in Holder's Stashable {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] {uwu} my ptr ~> p >_< {owo} {owo}\n\
             drip Reader {uwu} d-_-b tag >_< {owo}\n\
             lock_in Reader {uwu} cook stash |&me, d-_-b _x| ~> d-_-b {uwu} cooked my tag >_< {owo} {owo}\n\
             cook stash_gen[T] |&jk T target| ~> [REDACTED] where T's aura: Stashable {uwu}\n\
                 fr $_$ loc ~> {{dangling_gen}} >_<\n\
                 target's stash &loc // >_<\n\
             {owo}\n\
             cook main || ~> d-_-b {uwu}\n\
                 fr $_$ outer ~> {{safe}} >_<\n\
                 jk Holder h ~> Holder {| ptr: &outer |} >_<\n\
                 stash_gen &jk h // >_<\n\
                 ngl (*(h's ptr)) >_<\n\
                 cooked 0 >_<\n\
             {owo}\n",
        ),
        (
            "1A-uncalled-library-aura-only",
            "aura Stashable {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] >_< {owo}\n\
             cook stash_gen[T] |&jk T target| ~> [REDACTED] where T's aura: Stashable {uwu}\n\
                 fr $_$ loc ~> {{dangling_lib}} >_<\n\
                 target's stash &loc // >_<\n\
             {owo}\n",
        ),
        (
            "1A-tuple-wrapping-ref-mut-T",
            "aura Stashable {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] >_< {owo}\n\
             cook stash_pair[T] |(&jk T, d-_-b) pair| ~> [REDACTED] where T's aura: Stashable {uwu}\n\
                 fr $_$ loc ~> {{dangling_pair}} >_<\n\
                 (pair's 0)'s stash &loc // >_<\n\
             {owo}\n",
        ),
        (
            "1A-generic-struct-wrapping-ref-mut-T",
            "aura Stashable {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] >_< {owo}\n\
             drip OutWrap[U] {uwu} &jk U slot >_< {owo}\n\
             cook stash_wrap[T] |OutWrap[T] w| ~> [REDACTED] where T's aura: Stashable {uwu}\n\
                 fr $_$ loc ~> {{dangling_wrap}} >_<\n\
                 (w's slot)'s stash &loc // >_<\n\
             {owo}\n",
        ),
        (
            "1A-helper-forwarding-ref-mut-T",
            "aura Stashable {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] >_< {owo}\n\
             cook overwrite_gen[U] |&jk U dst, U val| ~> [REDACTED] {uwu}\n\
                 *dst ~> val >_<\n\
             {owo}\n\
             cook stash_gen[T] |&jk T target, T proto| ~> [REDACTED] where T's aura: Stashable {uwu}\n\
                 jk T slot ~> proto >_<\n\
                 fr $_$ loc ~> {{dangling_fwd}} >_<\n\
                 slot's stash &loc // >_<\n\
                 overwrite_gen target / slot // >_<\n\
             {owo}\n",
        ),
    ];
    assert_rejects_both("R5-BLOCKER-1A", cases);
}

#[test]
fn test_r5_blocker1_repro_1b_generic_return_escape_and_call_propagation() {
    let cases: &[(&str, &str)] = &[
        (
            "1B-direct-return-stashed-T",
            "aura Stashable {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] >_< {owo}\n\
             cook return_stashed_gen[T] |T proto| ~> T where T's aura: Stashable {uwu}\n\
                 jk T slot ~> proto >_<\n\
                 fr $_$ loc ~> {{dangling_ret}} >_<\n\
                 slot's stash &loc // >_<\n\
                 cooked slot >_<\n\
             {owo}\n",
        ),
        (
            "1B-return-stashed-via-local-mut-ref",
            "aura Stashable {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] >_< {owo}\n\
             cook return_stashed_ref[T] |T proto| ~> T where T's aura: Stashable {uwu}\n\
                 jk T slot ~> proto >_<\n\
                 fr $_$ loc ~> {{dangling_ref}} >_<\n\
                 fr &jk T p ~> &jk slot >_<\n\
                 p's stash &loc // >_<\n\
                 cooked slot >_<\n\
             {owo}\n",
        ),
        (
            "1B-return-stashed-after-move-to-local",
            "aura Stashable {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] >_< {owo}\n\
             cook return_stashed_moved[T] |T proto| ~> T where T's aura: Stashable {uwu}\n\
                 jk T slot ~> proto >_<\n\
                 fr $_$ loc ~> {{dangling_move}} >_<\n\
                 slot's stash &loc // >_<\n\
                 fr T moved_slot ~> slot >_<\n\
                 cooked moved_slot >_<\n\
             {owo}\n",
        ),
        (
            "1B-generic-id-call-return-direct-ref",
            "cook id[T] |T x| ~> T {uwu} cooked x >_< {owo}\n\
             cook bad_call_id || ~> &$_$ {uwu}\n\
                 fr $_$ loc ~> {{dangling_id}} >_<\n\
                 cooked (id &loc //) >_<\n\
             {owo}\n",
        ),
        (
            "1B-generic-id-call-return-ref-var",
            "cook id[T] |T x| ~> T {uwu} cooked x >_< {owo}\n\
             cook bad_call_id_var || ~> &$_$ {uwu}\n\
                 fr $_$ loc ~> {{dangling_id_var}} >_<\n\
                 fr &$_$ r ~> &loc >_<\n\
                 cooked (id r //) >_<\n\
             {owo}\n",
        ),
        (
            "1B-generic-id-call-from-generic-stashed",
            "aura Stashable {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] >_< {owo}\n\
             cook id[U] |U x| ~> U {uwu} cooked x >_< {owo}\n\
             cook bad_wrap[T] |T proto| ~> T where T's aura: Stashable {uwu}\n\
                 jk T slot ~> proto >_<\n\
                 fr $_$ loc ~> {{dangling_wrap_id}} >_<\n\
                 slot's stash &loc // >_<\n\
                 cooked (id slot //) >_<\n\
             {owo}\n",
        ),
        (
            "1B-generic-trait-method-borrows-local-T",
            "aura Boxed {uwu} cook get_ref |&me| ~> &$_$ >_< {owo}\n\
             cook bad_get_ref[T] |T proto| ~> &$_$ where T's aura: Boxed {uwu}\n\
                 fr T local_copy ~> proto >_<\n\
                 cooked (local_copy's get_ref //) >_<\n\
             {owo}\n",
        ),
    ];
    assert_rejects_both("R5-BLOCKER-1B", cases);
}

#[test]
fn test_r5_blocker1_repro_1c_generic_side_quest_and_thread_spawn() {
    let cases: &[(&str, &str)] = &[
        (
            "1C-side-quest-captures-T",
            "aura Readable {uwu} cook read_str |&me| ~> $_$ >_< {owo}\n\
             cook spawn_reader[T] |T item| ~> d-_-b where T's aura: Readable {uwu}\n\
                 fr h ~> side_quest {uwu}\n\
                     ngl (item's read_str //) >_<\n\
                     cooked 0 >_<\n\
                 {owo} >_<\n\
                 cooked loot h // >_<\n\
             {owo}\n",
        ),
        (
            "1C-side-quest-captures-GenBox-T",
            "drip GenBox[U] {uwu} U val >_< {owo}\n\
             cook spawn_boxed[T] |GenBox[T] w| ~> d-_-b {uwu}\n\
                 fr h ~> side_quest {uwu}\n\
                     ngl (w's val) >_<\n\
                     cooked 0 >_<\n\
                 {owo} >_<\n\
                 cooked loot h // >_<\n\
             {owo}\n",
        ),
        (
            "1C-side-quest-captures-unannotated-GenBox-lit-T",
            "drip GenBox[U] {uwu} U val >_< {owo}\n\
             cook spawn_boxed_lit[T] |T item| ~> d-_-b {uwu}\n\
                 fr w ~> GenBox {| val: item |} >_<\n\
                 fr h ~> side_quest {uwu}\n\
                     ngl (w's val) >_<\n\
                     cooked 0 >_<\n\
                 {owo} >_<\n\
                 cooked loot h // >_<\n\
             {owo}\n",
        ),
        (
            "1C-side-quest-captures-tuple-T",
            "cook spawn_tup[T] |(T, d-_-b) p| ~> d-_-b {uwu}\n\
                 fr h ~> side_quest {uwu}\n\
                     ngl (p's 0) >_<\n\
                     cooked 0 >_<\n\
                 {owo} >_<\n\
                 cooked loot h // >_<\n\
             {owo}\n",
        ),
        (
            "1C-side-quest-captures-impl-self-T",
            "drip GenBox[T] {uwu} T val >_< {owo}\n\
             lock_in[T] GenBox[T] {uwu}\n\
                 cook spawn_me |me| ~> d-_-b {uwu}\n\
                     fr h ~> side_quest {uwu}\n\
                         ngl (my val) >_<\n\
                         cooked 0 >_<\n\
                     {owo} >_<\n\
                     cooked loot h // >_<\n\
                 {owo}\n\
             {owo}\n",
        ),
        (
            "1C-thread-spawn-closure-captures-T",
            "aura Readable {uwu} cook read_str |&me| ~> $_$ >_< {owo}\n\
             cook spawn_t[T] |T item| where T's aura: Readable {uwu}\n\
                 jk cb ~> \\~/ || => {uwu}\n\
                     ngl (item's read_str //) >_<\n\
                 {owo} /~\\ >_<\n\
                 thread's spawn cb // >_<\n\
             {owo}\n",
        ),
        (
            "1C-thread-spawn-arg-T",
            "aura Readable {uwu} cook read_str |&me| ~> $_$ >_< {owo}\n\
             cook spawn_arg[T] |T item| where T's aura: Readable {uwu}\n\
                 jk cb ~> \\~/ |T x| => {uwu}\n\
                     ngl (x's read_str //) >_<\n\
                 {owo} /~\\ >_<\n\
                 thread's spawn cb / item // >_<\n\
             {owo}\n",
        ),
    ];
    assert_rejects_both("R5-BLOCKER-1C", cases);
}

#[test]
fn test_r5_blocker1_repro_inner_block_generic_escape() {
    let cases: &[(&str, &str)] = &[
        (
            "bad-block-vibe-T",
            "aura Stashable {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] >_< {owo}\n\
             cook bad_block[T] |T proto, d-_-b flag| ~> [REDACTED] where T's aura: Stashable {uwu}\n\
                 jk T slot ~> proto >_<\n\
                 vibe flag </3 0 {uwu}\n\
                     fr $_$ inner ~> {{dangling_blk}} >_<\n\
                     slot's stash &inner // >_<\n\
                 {owo}\n\
                 ngl slot >_<\n\
             {owo}\n",
        ),
        (
            "bad-block-plain-T",
            "aura Stashable {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] >_< {owo}\n\
             cook bad_block_plain[T] |T proto| ~> [REDACTED] where T's aura: Stashable {uwu}\n\
                 jk T slot ~> proto >_<\n\
                 {uwu}\n\
                     fr $_$ inner ~> {{dangling_plain}} >_<\n\
                     slot's stash &inner // >_<\n\
                 {owo}\n\
                 ngl slot >_<\n\
             {owo}\n",
        ),
    ];
    assert_rejects_both("R5-BLOCKER-1-BLOCK", cases);
}

#[test]
fn test_r5_blocker1_valid_generics_accepted() {
    let cases: &[(&str, &str)] = &[
        (
            "valid-max-val-no-T004",
            "cook max_val[T] |T a, T b| ~> T {uwu}\n\
                 vibe a </3 b {uwu}\n\
                     cooked a >_<\n\
                 {owo}\n\
                 cooked b >_<\n\
             {owo}\n",
        ),
        (
            "valid-id-and-callers",
            "cook id[T] |T x| ~> T {uwu} cooked x >_< {owo}\n\
             cook ok_int || ~> d-_-b {uwu} fr d-_-b n ~> 42 >_< cooked (id n //) >_< {owo}\n\
             cook ok_ref |&$_$ p| ~> &$_$ {uwu} cooked (id p //) >_< {owo}\n\
             cook ok_gen[U] |U x| ~> U {uwu} cooked (id x //) >_< {owo}\n",
        ),
        (
            "valid-shared-trait-method-with-local-ref",
            "aura Inspector {uwu} cook inspect |&me, &$_$ p| ~> d-_-b >_< {owo}\n\
             cook ok_inspect[T] |T x| ~> d-_-b where T's aura: Inspector {uwu}\n\
                 fr $_$ loc ~> {{tmp}} >_<\n\
                 cooked (x's inspect &loc //) >_<\n\
             {owo}\n",
        ),
        (
            "valid-trait-method-returning-Self",
            "aura Cloner {uwu} cook duplicate |&me| ~> Self >_< {owo}\n\
             cook ok_dup[T] |T x| ~> T where T's aura: Cloner {uwu}\n\
                 fr T y ~> x >_<\n\
                 cooked (y's duplicate //) >_<\n\
             {owo}\n",
        ),
        (
            "valid-block-nll-overwrite-before-use",
            "aura Stashable {uwu} cook stash |&jk me, &$_$ p| ~> [REDACTED] >_< {owo}\n\
             cook ok_nll[T] |T proto, T fallback, d-_-b flag| ~> [REDACTED] where T's aura: Stashable {uwu}\n\
                 jk T slot ~> proto >_<\n\
                 vibe flag </3 0 {uwu}\n\
                     fr $_$ inner ~> {{tmp}} >_<\n\
                     slot's stash &inner // >_<\n\
                 {owo}\n\
                 slot ~> fallback >_<\n\
                 ngl slot >_<\n\
             {owo}\n",
        ),
        (
            "valid-side-quest-concrete-and-shadowed-Box-int",
            "drip GenBox[T] {uwu} T val >_< {owo}\n\
             cook ok_sq[T] |T _unused| ~> d-_-b {uwu}\n\
                 fr d-_-b n ~> 41 >_<\n\
                 fr $_$ msg ~> {{ok}} >_<\n\
                 fr GenBox[d-_-b] b ~> GenBox {| val: 1 |} >_<\n\
                 fr h ~> side_quest {uwu}\n\
                     ngl msg >_<\n\
                     cooked n +_+ (b's val) >_<\n\
                 {owo} >_<\n\
                 cooked loot h // >_<\n\
             {owo}\n",
        ),
    ];
    assert_accepts_both("R5-BLOCKER-1-VALID", cases);
}
