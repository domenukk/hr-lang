#![cfg(all(target_arch = "x86_64", unix))]

extern crate alloc;

use hr_codegen_cl::SymbolTable;
use target_lexicon::Triple;

#[cfg(all(target_arch = "x86_64", unix))]
unsafe fn run_jit(source: &str) -> i64 {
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
    assert!(!ptr.is_null() && ptr as isize != -1);

    let triple = Triple::host();
    let syms = SymbolTable::new();
    let code = hr_codegen_cl::compile_jit_at(source, triple, &syms, ptr as u64)
        .expect("JIT compile must succeed");

    core::ptr::copy_nonoverlapping(code.as_ptr(), ptr, code.len());
    mprotect(ptr, len, PROT_READ | PROT_EXEC);
    let func: extern "C" fn() -> i64 = core::mem::transmute(ptr);
    let res = func();
    munmap(ptr, len);
    res
}

// ═══════════════════════════════════════════════════════════════════════════
// 1. STRUCTS & FIELD OFFSETS STRESS TESTING
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_adv_struct_eight_fields_offsets_and_mutations() {
    let source = "\n    drip Octo {uwu}\n        d-_-b f0 >_<\n        d-_-b f1 >_<\n        d-_-b f2 >_<\n        d-_-b f3 >_<\n        d-_-b f4 >_<\n        d-_-b f5 >_<\n        d-_-b f6 >_<\n        d-_-b f7 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Octo o ~> Octo {| f0: 100, f1: 200, f2: 300, f3: 400, f4: 500, f5: 600, f6: 700, f7: 800 |} >_<\n        o's f1 ~> 222 >_<\n        o's f3 ~> 444 >_<\n        o's f5 ~> 666 >_<\n        o's f7 ~> 888 >_<\n        cooked o's f0 +_+ o's f1 +_+ o's f2 +_+ o's f3 +_+ o's f4 +_+ o's f5 +_+ o's f6 +_+ o's f7 >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        // 100 + 222 + 300 + 444 + 500 + 666 + 700 + 888 = 3820
        assert_eq!(res, 3820);
    }
}

#[test]
fn test_adv_multiple_struct_instances_isolation() {
    let source = "\n    drip Pair {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Pair p1 ~> Pair {| a: 10, b: 20 |} >_<\n        jk Pair p2 ~> Pair {| a: 30, b: 40 |} >_<\n        p1's a ~> 99 >_<\n        p2's b ~> 88 >_<\n        cooked (p1's a +_+ p1's b) *_* 1000 +_+ (p2's a +_+ p2's b) >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        // p1: 99 + 20 = 119
        // p2: 30 + 88 = 118
        // 119 * 1000 + 118 = 119118
        assert_eq!(res, 119118);
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// 2. REFERENCES & DEREFERENCE MUTATIONS (*r ~> val)
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_adv_deref_mutation_struct_fields() {
    let source = "\n    drip Vec2 {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Vec2 v ~> Vec2 {| x: 10, y: 20 |} >_<\n        fr rx ~> &jk v's x >_<\n        *rx ~> 500 >_<\n        fr ry ~> &jk v's y >_<\n        *ry ~> 700 >_<\n        cooked v's x +_+ v's y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 1200);
    }
}

#[test]
fn test_adv_reborrow_reference_triple_chain() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk d-_-b val ~> 42 >_<\n        jk r1 ~> &jk val >_<\n        jk r2 ~> &jk *r1 >_<\n        fr r3 ~> &jk *r2 >_<\n        *r3 ~> 777 >_<\n        cooked val >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 777);
    }
}

#[test]
fn test_adv_pass_struct_ref_mut_to_fn_complex() {
    let source = "\n    drip Box2D {uwu}\n        d-_-b width >_<\n        d-_-b height >_<\n        d-_-b area >_<\n    {owo}\n\n    cook calc_area |&jk Box2D b| ~> d-_-b {uwu}\n        b's area ~> b's width *_* b's height >_<\n        cooked b's area >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Box2D bx ~> Box2D {| width: 12, height: 8, area: 0 |} >_<\n        calc_area &jk bx // >_<\n        cooked bx' area >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 96);
    }
}

#[test]
fn test_adv_pass_two_scalar_ref_mut_swap() {
    let source = "\n    cook swap_vals |&jk d-_-b x, &jk d-_-b y| ~> d-_-b {uwu}\n        fr d-_-b temp ~> *x >_<\n        *x ~> *y >_<\n        *y ~> temp >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk d-_-b a ~> 111 >_<\n        jk d-_-b b ~> 999 >_<\n        swap_vals &jk a / &jk b // >_<\n        cooked a *_* 1000 +_+ b >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        // a becomes 999, b becomes 111 => 999111
        assert_eq!(res, 999111);
    }
}

#[test]
fn test_adv_loop_with_reference_mutation() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk d-_-b sum ~> 0 >_<\n        fr r ~> &jk sum >_<\n        jk d-_-b i ~> 1 >_<\n        doomscroll (i <=3 5) {uwu}\n            *r ~> *r +_+ i >_<\n            i ~> i +_+ 1 >_<\n        {owo}\n        cooked sum >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        // 1 + 2 + 3 + 4 + 5 = 15
        assert_eq!(res, 15);
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// 3. OPTIMIZER PIPELINE IN CRANELIFT JIT
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_adv_dead_loop_with_side_effects_before_and_after() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk d-_-b x ~> 100 >_<\n        x ~> x +_+ 50 >_<\n        doomscroll nah {uwu}\n            x ~> x +_+ 99999 >_<\n        {owo}\n        x ~> x *_* 2 >_<\n        cooked x >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        // (100 + 50) * 2 = 300
        assert_eq!(res, 300);
    }
}

#[test]
fn test_adv_dead_loop_nested_elimination() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk d-_-b x ~> 7 >_<\n        doomscroll nah {uwu}\n            doomscroll nah {uwu}\n                x ~> 999 >_<\n            {owo}\n            x ~> 888 >_<\n        {owo}\n        cooked x >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 7);
    }
}

#[test]
fn test_adv_cascading_constant_folding_in_jit() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        fr d-_-b x ~> (10 +_+ 20) *_* (5 -_- 3) +_+ (100 /_/ 4) %_% 7 >_<\n        cooked x >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        // (30 * 2) + (25 % 7) = 60 + 4 = 64
        assert_eq!(res, 64);
    }
}

#[test]
fn test_adv_algebraic_identities_in_jit() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        fr d-_-b x ~> 42 >_<\n        fr d-_-b r1 ~> x -_- x >_<\n        fr d-_-b r2 ~> x ^> x >_<\n        fr d-_-b r3 ~> x &> x >_<\n        fr d-_-b r4 ~> x |> x >_<\n        cooked r1 +_+ r2 +_+ r3 +_+ r4 >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        // 0 + 0 + 42 + 42 = 84
        assert_eq!(res, 84);
    }
}

#[test]
fn test_adv_strength_reduction_positive_values_in_jit() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        fr d-_-b x ~> 16 >_<\n        fr d-_-b mul ~> x *_* 8 >_<\n        fr d-_-b div ~> x /_/ 4 >_<\n        fr d-_-b rem ~> (x +_+ 5) %_% 16 >_<\n        cooked mul +_+ div +_+ rem >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        // 16 * 8 = 128
        // 16 / 4 = 4
        // 21 % 16 = 5
        // 128 + 4 + 5 = 137
        assert_eq!(res, 137);
    }
}

#[test]
fn test_adv_strength_reduction_negative_values_in_jit() {
    // Stress-test behavior of negative dividend under power-of-two division and modulo
    let source = "\n    cook get_neg_div |d-_-b x| ~> d-_-b {uwu}\n        cooked x /_/ 4 >_<\n    {owo}\n\n    cook get_neg_rem |d-_-b x| ~> d-_-b {uwu}\n        cooked x %_% 16 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        fr d-_-b neg5 ~> 0 -_- 5 >_<\n        fr d-_-b d ~> get_neg_div neg5 // >_<\n        fr d-_-b r ~> get_neg_rem neg5 // >_<\n        cooked d *_* 1000 +_+ r >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        // Signed division and remainder both preserve signed semantics:
        // -5 / 4 = -1, -5 % 16 = -5 => -1000 + (-5) = -1005.
        assert_eq!(res, -1005);
    }
}
