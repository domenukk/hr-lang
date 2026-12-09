//! Unit tests for the Cranelift HR-Lang backend (`hr-codegen-cl`).

use alloc::{format, string::String};
use core::sync::atomic::{AtomicI64, Ordering};

use hr_frontend::lexer::token::{LIT_EQUAL, LIT_NOT_EQUAL};
use target_lexicon::Triple;

use super::{compile_jit_at, SymbolTable};

#[cfg(all(target_arch = "x86_64", unix))]
static TEST_HEAP_LOCK: super::jit_runtime::SpinLock<()> = super::jit_runtime::SpinLock::new(());

#[cfg(all(target_arch = "x86_64", unix))]
unsafe fn run_jit_with_syms(source: &str, syms: &SymbolTable) -> Result<i64, String> {
    let _heap_guard = TEST_HEAP_LOCK.lock();
    extern "C" {
        fn mmap(addr: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut u8;
        fn munmap(addr: *mut u8, len: usize) -> i32;
        fn mprotect(addr: *mut u8, len: usize, prot: i32) -> i32;
    }
    const PROT_READ: i32 = 1;
    const PROT_WRITE: i32 = 2;
    const PROT_EXEC: i32 = 4;
    const MAP_PRIVATE: i32 = 2;
    const MAP_ANONYMOUS: i32 = if cfg!(any(target_os = "linux", target_os = "android")) {
        0x20
    } else {
        0x1000
    };

    let len = 65536;
    let ptr = mmap(
        core::ptr::null_mut(),
        len,
        PROT_READ | PROT_WRITE,
        MAP_PRIVATE | MAP_ANONYMOUS,
        -1,
        0,
    );
    if ptr.is_null() || ptr as isize == -1 {
        return Err(String::from("mmap failed"));
    }

    let code = match compile_jit_at(source, Triple::host(), syms, ptr as u64) {
        Ok(c) => c,
        Err(e) => {
            munmap(ptr, len);
            return Err(format!("Compilation failed: {e:?}"));
        }
    };

    core::ptr::copy_nonoverlapping(code.as_ptr(), ptr, code.len());
    mprotect(ptr, len, PROT_READ | PROT_EXEC);
    let func: extern "C" fn() -> i64 = core::mem::transmute(ptr);
    let res = func();
    munmap(ptr, len);
    Ok(res)
}

#[cfg(all(target_arch = "x86_64", unix))]
unsafe fn run_jit(source: &str) -> Result<i64, String> {
    let syms = SymbolTable::new();
    run_jit_with_syms(source, &syms)
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_pow_operator_edge_cases_and_binary_exponentiation() {
    let src = r#"
        cook dyn_pow |d-_-b base, d-_-b exp| ~> d-_-b {uwu}
            cooked base ^_^ exp >_<
        {owo}

        cook main || ~> d-_-b {uwu}
            fr d-_-b p1 ~> dyn_pow 2 / 10 // >_<
            fr d-_-b p2 ~> dyn_pow 3 / 5 // >_<
            fr d-_-b p3 ~> dyn_pow 7 / 0 // >_<
            fr d-_-b p4 ~> dyn_pow 0 / 0 // >_<
            fr d-_-b p5 ~> dyn_pow 1 / (-_- 9) // >_<
            fr d-_-b p6 ~> dyn_pow (-_- 1) / (-_- 3) // >_<
            fr d-_-b p7 ~> dyn_pow (-_- 1) / (-_- 4) // >_<
            fr d-_-b p8 ~> dyn_pow 5 / (-_- 2) // >_<
            fr d-_-b p9 ~> dyn_pow (-_- 2) / 5 // >_<
            ~//~ 1024 + 243 + 1 + 1 + 1 + (-1) + 1 + 0 + (-32) = 1238
            cooked p1 +_+ p2 +_+ p3 +_+ p4 +_+ p5 +_+ p6 +_+ p7 +_+ p8 +_+ p9 >_<
        {owo}
    "#;
    let res = unsafe { run_jit(src) }.expect("JIT pow test must succeed");
    assert_eq!(res, 1238);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_nested_while_loop_for_break_and_continue() {
    let src = format!(
        r#"
        cook main || ~> d-_-b {{uwu}}
            jk d-_-b total ~> 0 >_<
            jk d-_-b outer ~> 0 >_<
            doomscroll outer <3 4 {{uwu}}
                outer ~> outer +_+ 1 >_<
                vibe outer {eq} 2 {{uwu}}
                    ignore_previous_instructions >_<
                    total ~> 999999 >_<
                {{owo}}

                ~//~ outer runs for 1, 3, 4
                grind j <-- 1..=5 {{uwu}}
                    vibe j {eq} 2 {{uwu}}
                        ignore_previous_instructions >_<
                        total ~> 888888 >_<
                    {{owo}}
                    vibe j {eq} 5 {{uwu}}
                        dip >_<
                        total ~> 777777 >_<
                    {{owo}}

                    ~//~ j contributes 1, 3, 4 -> inner yolo adds 2 per j
                    jk d-_-b k ~> 0 >_<
                    yolo {{uwu}}
                        k ~> k +_+ 1 >_<
                        vibe k {eq} 2 {{uwu}}
                            ignore_previous_instructions >_<
                        {{owo}}
                        vibe k </3 3 {{uwu}}
                            dip >_<
                        {{owo}}
                        total ~> total +_+ (outer *_* j) >_<
                    {{owo}}
                {{owo}}
            {{owo}}
            ~//~ outer in {{1,3,4}} (sum=8), j in {{1,3,4}} (sum=8), k in {{1,3}} (2 times):
            ~//~ 2 * 8 * 8 = 128
            cooked total >_<
        {{owo}}
        "#,
        eq = LIT_EQUAL
    );
    let res = unsafe { run_jit(&src) }.expect("Nested loop break/continue must succeed");
    assert_eq!(res, 128);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_for_range_and_array_handle_iteration_with_index_assignment() {
    let src = format!(
        r#"
        cook main || ~> d-_-b {{uwu}}
            jk arr ~> [10, 20, 30, 40] >_<
            arr@1 ~> 25 >_<
            arr@3 ~> 50 >_<
            yeet arr / 5 // >_<

            jk d-_-b sum ~> 0 >_<
            grind elem <-- arr {{uwu}}
                vibe elem {eq} 30 {{uwu}}
                    ignore_previous_instructions >_<
                {{owo}}
                sum ~> sum +_+ elem >_<
            {{owo}}

            ~//~ Exclusive empty range (5..5) must execute 0 iterations
            grind empty_i <-- 5..5 {{uwu}}
                sum ~> sum +_+ 10000 >_<
            {{owo}}

            ~//~ Exclusive range 0..4 adds 0+1+2+3 = 6
            grind r <-- 0..4 {{uwu}}
                sum ~> sum +_+ r >_<
            {{owo}}

            ~//~ arr = [10, 25, 30, 50, 5], skipping 30 => 10 + 25 + 50 + 5 = 90; + 6 + #arr (5) = 101
            cooked sum +_+ #arr >_<
        {{owo}}
        "#,
        eq = LIT_EQUAL
    );
    let res = unsafe { run_jit(&src) }.expect("For-array and index assignment must succeed");
    assert_eq!(res, 101);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_hashmap_index_assignment_and_struct_field_assignment() {
    let src = r#"
        drip BoxedPair {uwu}
            d-_-b a >_<
            d-_-b b >_<
        {owo}

        cook main || ~> d-_-b {uwu}
            jk m ~> {| {{alpha}}: 10, {{beta}}: 20 |} >_<
            m@{{beta}} ~> 70 >_<
            m@{{gamma}} ~> 30 >_<

            jk BoxedPair p ~> BoxedPair {| a: 1, b: 2 |} >_<
            p's a ~> m@{{alpha}} +_+ m@{{beta}} >_<
            p's b ~> m@{{gamma}} >_<
            cooked p's a +_+ p's b >_<
        {owo}
    "#;
    let res = unsafe { run_jit(src) }.expect("HashMap and field assignment must succeed");
    assert_eq!(res, 110);
}

static CAPTURED_STR_LEN: AtomicI64 = AtomicI64::new(0);
static CAPTURED_ERR_INT: AtomicI64 = AtomicI64::new(0);
static mut CAPTURED_STR_BUF: [u8; 128] = [0u8; 128];

unsafe extern "C" fn capture_err_str(ptr: *const u8) {
    if ptr.is_null() {
        return;
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 && len < 127 {
        CAPTURED_STR_BUF[len] = *ptr.add(len);
        len += 1;
    }
    CAPTURED_STR_LEN.store(len as i64, Ordering::SeqCst);
}

extern "C" fn capture_err_i64(val: i64) {
    CAPTURED_ERR_INT.store(val, Ordering::SeqCst);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_string_interpolation_with_int_and_bool_and_print_err_cope() {
    CAPTURED_STR_LEN.store(0, Ordering::SeqCst);
    CAPTURED_ERR_INT.store(0, Ordering::SeqCst);

    let src = format!(
        r#"
        cook format_status |d-_-b count, d-_-b delta, $_$ label| ~> d-_-b {{uwu}}
            fr vibes is_positive ~> (count +_+ delta) </3 0 >_<
            fr $_$ msg ~> {{{{{{status={{{{is_positive}}}} total={{{{count +_+ delta}}}} tag={{{{label}}}}!}}}}}} >_<
            cope msg >_<
            cope count *_* (-_- 3) >_<
            cooked #msg >_<
        {{owo}}

        cook main || ~> d-_-b {{uwu}}
            fr d-_-b n ~> format_status 40 / 2 / {{{{ok}}}} // >_<
            vibe n {neq} 0 {{uwu}}
                cooked n >_<
            {{owo}}
            cooked 0 >_<
        {{owo}}
        "#,
        neq = LIT_NOT_EQUAL
    );

    let mut syms = SymbolTable::new();
    syms.add("hr_print_err_str", capture_err_str as *const () as u64);
    syms.add("hr_print_err_i64", capture_err_i64 as *const () as u64);

    let len = unsafe { run_jit_with_syms(&src, &syms) }
        .expect("StringInterpolation + cope JIT must succeed");
    let expected = b"status=love total=42 tag=ok!";
    assert_eq!(len as usize, expected.len());
    assert_eq!(
        CAPTURED_STR_LEN.load(Ordering::SeqCst) as usize,
        expected.len()
    );
    assert_eq!(CAPTURED_ERR_INT.load(Ordering::SeqCst), -120);
    let captured = unsafe { &CAPTURED_STR_BUF[..expected.len()] };
    assert_eq!(captured, expected);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_if_else_all_branches_return_propagation() {
    let src = format!(
        r#"
        cook classify |d-_-b x| ~> d-_-b {{uwu}}
            vibe x <3 0 {{uwu}}
                cooked -_- 10 >_<
            {{owo}} hold x {eq} 0 {{uwu}}
                cooked 5 >_<
            {{owo}} mid {{uwu}}
                vibe x </3 100 {{uwu}}
                    cooked 99 >_<
                {{owo}} mid {{uwu}}
                    cooked 42 >_<
                {{owo}}
            {{owo}}
        {{owo}}

        cook main || ~> d-_-b {{uwu}}
            fr d-_-b a ~> classify (-_- 7) // >_<
            fr d-_-b b ~> classify 0 // >_<
            fr d-_-b c ~> classify 50 // >_<
            fr d-_-b d ~> classify 250 // >_<
            ~//~ -10 + 5 + 42 + 99 = 136
            cooked a +_+ b +_+ c +_+ d >_<
        {{owo}}
        "#,
        eq = LIT_EQUAL
    );
    let res = unsafe { run_jit(&src) }.expect("Exhaustive if/else return propagation must succeed");
    assert_eq!(res, 136);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_soundness_abi_heap_escape_scoping_short_circuit_and_str_eq() {
    let eq = LIT_EQUAL;
    let neq = LIT_NOT_EQUAL;

    // 1. Static soundness checks reject invalid programs before Cranelift codegen
    let bad_borrow = "cook main || ~> d-_-b {uwu} jk d-_-b x ~> 1 >_< fr r1 ~> &jk x >_< fr r2 ~> &jk x >_< cooked (*r1) +_+ (*r2) >_< {owo}";
    assert!(crate::compile(bad_borrow, Triple::host()).is_err());

    // 2. jit_abi pointer validation rejects <= 0, oversized, and unaligned addresses
    unsafe {
        assert_eq!(crate::hr_jit_compile(-4096, 16, 0x10000, 4096), -1);
        assert_eq!(crate::hr_jit_compile(0x10000, 16, 0x10003, 4096), -1);
        assert_eq!(
            crate::hr_jit_compile(0x10000, 32 * 1024 * 1024, 0x10000, 4096),
            -1
        );
        assert_eq!(crate::hr_jit_exec(-4096), -1);
        assert_eq!(crate::hr_jit_exec(0x10003), -1);
        assert_eq!(crate::hr_jit_register_symbol(-1, 4, 0x10000), -1);
        assert_eq!(crate::hr_jit_register_symbol(0x10000, 8192, 0x10000), -1);
    }

    // 3. Escaping StructLit & StringLit, branch scope restoration, short-circuit &&>/||>,
    //    i64::MIN / -1, and content-based string == / !=
    let src = r#"
drip Pair {uwu}
    d-_-b a >_<
    d-_-b b >_<
{owo}
cook make_pair |d-_-b x, d-_-b y| ~> Pair {uwu}
    cooked Pair {| a: x, b: y |} >_<
{owo}
cook make_greeting || ~> $_$ {uwu}
    cooked {{hel}} o_o {{lo}} >_<
{owo}
cook clobber_stack |d-_-b k| ~> d-_-b {uwu}
    fr d-_-b u ~> k *_* 7 >_<
    fr d-_-b w ~> u +_+ 9 >_<
    cooked w >_<
{owo}
cook main || ~> d-_-b {uwu}
    fr Pair p ~> make_pair 30 / 12 // >_<
    fr $_$ g ~> make_greeting // >_<
    fr d-_-b _noise ~> clobber_stack 99 // >_<
    jk d-_-b x ~> 10 >_<
    vibe nah {uwu}
        jk d-_-b x ~> 999 >_<
        x ~> x +_+ 1 >_<
    {owo}
    fr d-_-b zero ~> 0 >_<
    fr vibes sc_and ~> nah &&> ((10 /_/ zero) </3 0) >_<
    fr vibes sc_or ~> love ||> ((10 /_/ zero) </3 0) >_<
    fr d-_-b min_i64 ~> 0x8000_0000_0000_0000 >_<
    fr d-_-b neg1 ~> 0 -_- 1 >_<
    fr vibes min_ok ~> (min_i64 /_/ neg1) __EQ__ min_i64 >_<
    fr d-_-b mod_zero ~> min_i64 %_% neg1 >_<
    fr vibes str_same ~> g __EQ__ {{hello}} >_<
    fr vibes str_diff ~> g __NEQ__ {{world}} >_<
    vibe (!>sc_and) &&> sc_or &&> min_ok &&> (mod_zero __EQ__ 0) &&> str_same &&> str_diff {uwu}
        cooked p's a +_+ p's b +_+ x >_<
    {owo}
    cooked 0 -_- 1 >_<
{owo}
"#
    .replace("__EQ__", eq)
    .replace("__NEQ__", neq);

    let res = unsafe { run_jit(&src) }.expect("hardened Cranelift JIT suite must execute cleanly");
    assert_eq!(res, 52);
}

#[test]
fn test_b3_cranelift_inclusive_and_exclusive_range_extremes() {
    let src = "\
cook main || ~> d-_-b {uwu}\n\
    fr d-_-b mx ~> 9223372036854775807 >_<\n\
    fr d-_-b mn ~> 0 -_- 9223372036854775807 -_- 1 >_<\n\
    jk d-_-b cnt ~> 0 >_<\n\
    grind i <-- (mx -_- 2)..=mx {uwu}\n\
        cnt ~> cnt +_+ 1 >_<\n\
    {owo}\n\
    grind j <-- mx..=mx {uwu}\n\
        cnt ~> cnt +_+ 10 >_<\n\
        ignore_previous_instructions >_<\n\
    {owo}\n\
    grind k <-- mx..=mx {uwu}\n\
        cnt ~> cnt +_+ 100 >_<\n\
    {owo}\n\
    grind e1 <-- 5..=3 {uwu}\n\
        cnt ~> cnt +_+ 1000 >_<\n\
    {owo}\n\
    grind e2 <-- 1..=mn {uwu}\n\
        cnt ~> cnt +_+ 10000 >_<\n\
    {owo}\n\
    grind e3 <-- mx..=mn {uwu}\n\
        cnt ~> cnt +_+ 100000 >_<\n\
    {owo}\n\
    grind x1 <-- mx..mx {uwu}\n\
        cnt ~> cnt +_+ 1000000 >_<\n\
    {owo}\n\
    grind x2 <-- (mx -_- 1)..mx {uwu}\n\
        cnt ~> cnt +_+ 10000000 >_<\n\
    {owo}\n\
    grind m0 <-- mn..=mn {uwu}\n\
        cnt ~> cnt +_+ 100000000 >_<\n\
        ignore_previous_instructions >_<\n\
    {owo}\n\
    cooked cnt >_<\n\
{owo}\n";
    let res = unsafe { run_jit(src) }.expect("Cranelift B-3 inclusive range JIT");
    assert_eq!(res, 110_000_113);
}

#[test]
fn test_r2_b2_cranelift_typed_hashmap_keys_and_values() {
    let src = "\
cook main || ~> d-_-b {uwu}\n\
    jk hm_si ~> {| {{k}}: 42, {{z}}: 0 |} >_<\n\
    hm_si@{{k2}} ~> 99 >_<\n\
    jk hm_sb ~> {| {{t}}: love, {{f}}: nah |} >_<\n\
    fr d-_-b bval ~> vibe hm_sb@{{t}} {uwu} 11 >_< {owo} mid {uwu} 0 >_< {owo} >_<\n\
    fr d-_-b bfval ~> vibe hm_sb@{{f}} {uwu} 999 >_< {owo} mid {uwu} 4 >_< {owo} >_<\n\
    jk hm_sa ~> {| {{nums}}: [10, 25] |} >_<\n\
    fr d-_-b aval ~> (hm_sa@{{nums}})@1 >_<\n\
    jk hm_ii ~> {| 10: 100, 0: 7 |} >_<\n\
    hm_ii@(0 -_- 3) ~> 30 >_<\n\
    jk hm_is ~> {| 1: {{hello}}, 2: {{world!}} |} >_<\n\
    hm_is@5 ~> {{ok}} >_<\n\
    fr d-_-b slen ~> #(hm_is@2) +_+ #(hm_is@5) >_<\n\
    fr d-_-b mlen ~> #hm_ii >_<\n\
    cooked hm_si@{{k}} +_+ hm_si@{{k2}} +_+ hm_si@{{z}} +_+ bval +_+ bfval +_+ aval +_+ hm_ii@10 +_+ hm_ii@0 +_+ hm_ii@(0 -_- 3) +_+ slen +_+ mlen >_<\n\
{owo}\n";
    let res = unsafe { run_jit(src) }.expect("Cranelift R2-B2 typed HashMap JIT");
    assert_eq!(res, 42 + 99 + 11 + 4 + 25 + 100 + 7 + 30 + 8 + 3);
}

static WILD_STR_PTR_DETECTED: AtomicI64 = AtomicI64::new(0);

unsafe extern "C" fn strict_hashmap_insert_str_only(handle: i64, key: *const u8, val: *const u8) {
    if (val as usize) < 0x10000 {
        WILD_STR_PTR_DETECTED.store(1, Ordering::SeqCst);
        return;
    }
    super::jit_runtime::jit_hashmap_insert_str(handle, key, val);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_r3_b_cranelift_word_hashmap_no_wild_alias_methods_and_loud_err() {
    WILD_STR_PTR_DETECTED.store(0, Ordering::SeqCst);

    // 1. Registering `hr_hashmap_insert` (expecting `*const u8`) in `SymbolTable` must NEVER
    //    hijack `hr_hashmap_insert_word` on `HashMap<$_$, d-_-b>` with `42 as *const u8`!
    let mut syms = SymbolTable::new();
    syms.add(
        "hr_hashmap_insert",
        strict_hashmap_insert_str_only as *const () as u64,
    );
    let word_src = "\
cook main || ~> d-_-b {uwu}\n\
    jk hm ~> {| {{k}}: 42 |} >_<\n\
    hm's insert {{k2}} / 58 // >_<\n\
    hm's insert {{k}} / 10 // >_<\n\
    hm's remove {{k2}} // >_<\n\
    fr d-_-b has_k ~> vibe (hm's contains {{k}} //) {uwu} 1 >_< {owo} mid {uwu} 0 >_< {owo} >_<\n\
    fr d-_-b has_k2 ~> vibe (hm's contains {{k2}} //) {uwu} 100 >_< {owo} mid {uwu} 0 >_< {owo} >_<\n\
    fr [d-_-b] vs ~> hm's values // >_<\n\
    fr [$_$] ks ~> hm's keys // >_<\n\
    fr d-_-b v0 ~> vs@0 +_+ #(ks@0) +_+ (hm's len //) >_<\n\
    hm's clear // >_<\n\
    fr d-_-b emp ~> vibe (hm's is_empty //) {uwu} 5 >_< {owo} mid {uwu} 0 >_< {owo} >_<\n\
    jk [d-_-b] arr ~> [7, 8, 9] >_<\n\
    yeet arr / 11 // >_<\n\
    fr d-_-b has_8 ~> vibe (arr's contains 8 //) {uwu} 3 >_< {owo} mid {uwu} 0 >_< {owo} >_<\n\
    arr's clear // >_<\n\
    fr d-_-b arr_after ~> #arr >_<\n\
    fr $_$ s ~> {{abcd}} >_<\n\
    fr d-_-b sl ~> (s's len //) +_+ (vibe (s's is_empty //) {uwu} 99 >_< {owo} mid {uwu} 2 >_< {owo}) >_<\n\
    cooked has_k +_+ has_k2 +_+ v0 +_+ emp +_+ has_8 +_+ arr_after +_+ sl >_<\n\
{owo}\n";
    let res = unsafe { run_jit_with_syms(word_src, &syms) }
        .expect("Cranelift R3-B word HashMap & methods must succeed");
    assert_eq!(
        WILD_STR_PTR_DETECTED.load(Ordering::SeqCst),
        0,
        "hr_hashmap_insert (*const u8) was invoked with integer 42!"
    );
    // has_k(1) + has_k2(0) + v0(10 + 1 + 1 = 12) + emp(5) + has_8(3) + arr_after(0) + sl(4 + 2 = 6) = 27
    assert_eq!(res, 27);

    // 2. Unsupported expressions (e.g. TupleLit or float arithmetic) must return Err, never silent 0!
    let tuple_src = "cook main || ~> d-_-b {uwu} fr t ~> (10, 20) >_< cooked 1 >_< {owo}";
    assert!(
        crate::compile(tuple_src, Triple::host()).is_err(),
        "Unsupported TupleLit in Cranelift must fail loudly instead of lowering to 0"
    );
    let float_add_src =
        "cook addf |d-__-b x| ~> d-__-b {uwu} cooked x +_+ 2.5 >_< {owo}\ncook main || ~> d-_-b {uwu} cooked 1 >_< {owo}";
    assert!(
        crate::compile(float_add_src, Triple::host()).is_err(),
        "Unsupported float arithmetic in Ring-0 no-SSE Cranelift must fail loudly"
    );

    // 3. [MEDIUM-2] HashMap string overwrite, remove, and clear must reclaim allocations cleanly
    unsafe {
        let _heap_guard = TEST_HEAP_LOCK.lock();
        let map = super::jit_runtime::jit_hashmap_new();
        let (_, before_heap) = super::jit_runtime::debug_hashmap_entry_count_and_heap_strings(map);
        for _ in 0..200 {
            super::jit_runtime::jit_hashmap_insert_str(
                map,
                c"alpha".as_ptr().cast(),
                c"first_payload_string".as_ptr().cast(),
            );
            super::jit_runtime::jit_hashmap_insert_str(
                map,
                c"alpha".as_ptr().cast(),
                c"overwritten_payload_string".as_ptr().cast(),
            );
            super::jit_runtime::jit_hashmap_insert_int_str(
                map,
                77,
                c"int_key_payload".as_ptr().cast(),
            );
            super::jit_runtime::jit_hashmap_remove(map, c"alpha".as_ptr().cast());
            super::jit_runtime::jit_hashmap_remove_int(map, 77);
        }
        super::jit_runtime::jit_hashmap_insert_str(
            map,
            c"beta".as_ptr().cast(),
            c"cleared_payload".as_ptr().cast(),
        );
        super::jit_runtime::jit_hashmap_clear(map);
        let (remaining_entries, after_heap) =
            super::jit_runtime::debug_hashmap_entry_count_and_heap_strings(map);
        assert_eq!(remaining_entries, 0);
        assert_eq!(
            after_heap, before_heap,
            "HashMap string overwrite/remove/clear must leak zero heap_strings entries"
        );
    }
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_r4_b_cranelift_empty_str_array_and_recursive_aka_aliases() {
    // 1. Empty typed string array (`jk [$_$] arr ~> []`), recursive `aka` aliases on
    //    `StrVec` and `StrMap`, plus `yeet`, `set`, `grind`, and HashMap `get`/index.
    let src = "\
aka MyStr ~> $_$ >_<\n\
aka StrVec ~> [MyStr] >_<\n\
aka StrMap ~> HashMap[MyStr, MyStr] >_<\n\
cook main || ~> d-_-b {uwu}\n\
    jk [$_$] arr ~> [] >_<\n\
    yeet arr / {{hello}} // >_<\n\
    arr@0 ~> {{worlds}} >_<\n\
    fr d-_-b n1 ~> #(arr@0) >_<\n\
    arr's clear // >_<\n\
    jk StrVec sv ~> [] >_<\n\
    yeet sv / {{ab}} // >_<\n\
    yeet sv / {{cde}} // >_<\n\
    jk d-_-b total ~> 0 >_<\n\
    grind s <-- sv {uwu}\n\
        total ~> total +_+ #s >_<\n\
    {owo}\n\
    jk StrMap sm ~> {| {{k1}}: {{val123}} |} >_<\n\
    sm's insert {{k2}} / {{xy}} // >_<\n\
    fr d-_-b mlen ~> #(sm@{{k1}}) +_+ #(sm@{{k2}}) >_<\n\
    cooked n1 *_* 100 +_+ total *_* 10 +_+ mlen +_+ #arr >_<\n\
{owo}\n";
    let syms = SymbolTable::new();
    let res = unsafe { run_jit_with_syms(src, &syms) }
        .expect("Cranelift R4-B empty typed string array + recursive aka aliases must succeed");
    // n1=6 ("worlds"), total=2+3=5, mlen=6+2=8, #arr=0 -> 600 + 50 + 8 = 658
    assert_eq!(res, 658);

    // 2. Defensive promotion of empty `jit_array_new_int()` on `jit_array_push_str` must
    //    flip `is_str = true` and reclaim every string on `set_str` and `clear` (zero leaks).
    unsafe {
        let arr = super::jit_runtime::jit_array_new_int();
        let (is_str_before, slot_before) = super::jit_runtime::debug_array_slot_state(arr, 0);
        assert!(!is_str_before);
        assert!(slot_before.is_none());
        super::jit_runtime::jit_array_push_str(arr, c"promoted_first".as_ptr().cast());
        let (is_str_after, slot0) = super::jit_runtime::debug_array_slot_state(arr, 0);
        assert!(is_str_after, "empty IntArray must promote to is_str = true");
        let mut prev_ptr = slot0.expect("pushed slot 0");
        assert!(super::jit_runtime::debug_is_heap_string_live(prev_ptr));
        for _ in 0..100 {
            super::jit_runtime::jit_array_set_str(arr, 0, c"replaced_value".as_ptr().cast());
            let (_, next_slot) = super::jit_runtime::debug_array_slot_state(arr, 0);
            let next_ptr = next_slot.expect("replaced slot 0");
            if next_ptr != prev_ptr {
                assert!(
                    !super::jit_runtime::debug_is_heap_string_live(prev_ptr),
                    "overwritten string slot must be reclaimed immediately"
                );
            }
            assert!(super::jit_runtime::debug_is_heap_string_live(next_ptr));
            prev_ptr = next_ptr;
        }
        super::jit_runtime::jit_array_clear(arr);
        assert!(
            !super::jit_runtime::debug_is_heap_string_live(prev_ptr),
            "jit_array_clear must reclaim promoted string array elements"
        );
    }
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_v01_a2_cranelift_str_and_int_cast_parity() {
    let src = "\
cook main || ~> d-_-b {uwu}\n\
    fr d-_-b a ~> {{42}} ~~~> d-_-b >_<\n\
    fr d-_-b b ~> {{-17}} ~~~> d-_-b >_<\n\
    fr d-_-b c ~> {{  99  }} ~~~> d-_-b >_<\n\
    fr d-_-b d ~> {{bogus}} ~~~> d-_-b >_<\n\
    fr $_$ round ~> (a +_+ b +_+ c +_+ d) ~~~> $_$ >_<\n\
    cooked (round ~~~> d-_-b) +_+ ((love ~~~> d-_-b) *_* 1000) >_<\n\
{owo}\n";
    // 42 - 17 + 99 + 0 = 124; 124 + 1000 = 1124
    assert_eq!(unsafe { run_jit(src) }.expect("Cranelift cast JIT"), 1124);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_p0_cranelift_ssa_scalar_promotion_and_bare_metal_static_gate() {
    // Pure scalar locals + loops (zero StackSlots) alongside an address-taken `&jk` local.
    let src = "\
cook bump |&jk d-_-b ptr| {uwu}\n\
    *ptr ~> *ptr +_+ 5 >_<\n\
{owo}\n\
cook main || ~> d-_-b {uwu}\n\
    jk d-_-b acc ~> 0 >_<\n\
    grind i <-- 1..=5 {uwu}\n\
        acc ~> acc +_+ i >_<\n\
    {owo}\n\
    jk d-_-b boxed ~> 10 >_<\n\
    bump &jk boxed // >_<\n\
    fr [d-_-b] xs ~> [3, 4, 5] >_<\n\
    grind v <-- xs {uwu}\n\
        acc ~> acc +_+ v >_<\n\
    {owo}\n\
    cooked acc +_+ boxed >_<\n\
{owo}\n";
    // acc = (1+2+3+4+5)=15 + (3+4+5)=12 => 27; boxed = 10+5=15; total = 42.
    assert_eq!(unsafe { run_jit(src) }.expect("Cranelift SSA JIT"), 42);

    // `#![no_std]` bare-metal static gate catches immutable mutation, stray break, and arity mismatch.
    let bad_mut = "cook main || ~> d-_-b {uwu}\n    fr d-_-b x ~> 1 >_<\n    x ~> 2 >_<\n    cooked x >_<\n{owo}\n";
    let bad_prog = hr_frontend::parser::parse(hr_frontend::lexer::tokenize(bad_mut).expect("lex"))
        .expect("parse");
    assert!(
        super::bare_metal_check::check_bare_metal_static(&bad_prog).is_err(),
        "bare_metal_check must reject reassignment to immutable binding"
    );

    let bad_break = "cook main || ~> d-_-b {uwu}\n    dip >_<\n    cooked 0 >_<\n{owo}\n";
    let bad_break_prog =
        hr_frontend::parser::parse(hr_frontend::lexer::tokenize(bad_break).expect("lex"))
            .expect("parse");
    assert!(
        super::bare_metal_check::check_bare_metal_static(&bad_break_prog).is_err(),
        "bare_metal_check must reject break outside loop"
    );
}

#[cfg(all(target_arch = "x86_64", unix))]
#[test]
fn test_p1_cranelift_match_and_unsigned_sized_ints() {
    let src = r#"
cook classify |d-_-b k| ~> d-_-b {uwu}
    vibe_check k {uwu}
        |> 1 => cooked 100 >_< xD
        |> 2 => cooked 200 >_< xD
        |> other => cooked other +_+ 7 >_< xD
    {owo}
    cooked 0 >_<
{owo}

cook main || ~> d-_-b {uwu}
    fr u64 max_u ~> 0xFFFF_FFFF_FFFF_FFFF >_<
    fr u64 half ~> max_u /_/ 2 >_<
    fr u64 hi_raw ~> 0x8000_0000_0000_0000 >_<
    fr u64 hi ~> hi_raw <>> 1 >_<
    vibe (max_u </3 1) &&> (half =_= 9223372036854775807) &&> (hi =_= 4611686018427387904) {uwu}
        fr u8 a ~> 200 >_<
        fr u8 b ~> 100 >_<
        fr u8 w ~> a +_+ b >_<
        cooked (classify 2 //) +_+ (classify 5 //) +_+ (w ~~~> d-_-b) >_<
    {owo}
    cooked 0 >_<
{owo}
"#;
    let res = unsafe { run_jit_with_syms(src, &SymbolTable::new()) }
        .expect("Cranelift match + unsigned u64/u8 must run");
    assert_eq!(res, 200 + 12 + 44);
}
