#![cfg(all(target_arch = "x86_64", unix))]

extern crate alloc;

use hr_codegen_cl::SymbolTable;
use target_lexicon::Triple;

#[cfg(all(target_arch = "x86_64", unix))]
unsafe fn run_jit(source: &str) -> Result<i64, String> {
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
        return Err("mmap failed".to_string());
    }

    let triple = Triple::host();
    let syms = SymbolTable::new();
    let code = match hr_codegen_cl::compile_jit_at(source, triple, &syms, ptr as u64) {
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

// ─────────────────────────────────────────────────────────────────────────────
// 1. Multi-level references-to-references with chained reads and mutations
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_adv_iter3_cl_multilevel_ref_types_and_chained_reads() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Point pt ~> Point {| x: 10, y: 20 |} >_<\n        jk r ~> &jk pt >_<\n        fr rr ~> &jk r >_<\n        (**rr)'s x ~> 77 >_<\n        (**rr)'s y ~> 88 >_<\n        fr d1 ~> (**rr)'s x +_+ (**rr)'s y >_<\n        fr d2 ~> (*r)'s x +_+ (*r)'s y >_<\n        cooked d1 +_+ d2 +_+ pt's x +_+ pt's y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // (77 + 88) * 3 = 165 * 3 = 495
        assert_eq!(res, 495);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. Quadruple-level chained dereference reads and mutations (****r4)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_adv_iter3_cl_quad_level_deref_read_and_mutate() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 1, y: 2 |} >_<\n        jk r1 ~> &jk pt >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n        jk r4 ~> &jk r3 >_<\n        (****r4)'s x ~> 100 >_<\n        (****r4)'s y ~> 200 >_<\n        fr d_sum ~> (****r4)'s x +_+ (****r4)'s y >_<\n        cooked d_sum +_+ pt's x +_+ pt's y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // (100 + 200) * 2 = 600
        assert_eq!(res, 600);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. Penta-level chained dereference reads and mutations (*****r5)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_adv_iter3_cl_penta_level_deref_read_and_mutate() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 5, y: 15 |} >_<\n        jk r1 ~> &jk pt >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n        jk r4 ~> &jk r3 >_<\n        jk r5 ~> &jk r4 >_<\n        (*****r5)'s x ~> 777 >_<\n        (*****r5)'s y ~> 888 >_<\n        fr d_sum ~> (*****r5)'s x +_+ (*****r5)'s y >_<\n        cooked d_sum +_+ pt's x +_+ pt's y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // (777 + 888) * 2 = 1665 * 2 = 3330
        assert_eq!(res, 3330);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. Penta-level scalar dereference and mutation (*****r5 ~> val)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_adv_iter3_cl_multilevel_scalar_deref_mutation() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk x ~> 42 >_<\n        jk r1 ~> &jk x >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n        jk r4 ~> &jk r3 >_<\n        jk r5 ~> &jk r4 >_<\n        *****r5 ~> 1337 >_<\n        fr v5 ~> *****r5 >_<\n        fr v4 ~> ****r4 >_<\n        fr v3 ~> ***r3 >_<\n        fr v2 ~> **r2 >_<\n        fr v1 ~> *r1 >_<\n        cooked x +_+ v1 +_+ v2 +_+ v3 +_+ v4 +_+ v5 >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // 1337 * 6 = 8022
        assert_eq!(res, 8022);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 5. Chained dereference field mutation inside a loop (stress testing CFG/registers)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_adv_iter3_cl_chained_deref_field_mutation_in_loop() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 0, y: 0 |} >_<\n        jk r ~> &jk pt >_<\n        jk rr ~> &jk r >_<\n        jk i ~> 0 >_<\n        doomscroll i <3 500 {uwu}\n            (**rr)'s x ~> (**rr)'s x +_+ 2 >_<\n            (**rr)'s y ~> (**rr)'s y +_+ 3 >_<\n            i ~> i +_+ 1 >_<\n        {owo}\n        fr d_sum ~> (**rr)'s x +_+ (**rr)'s y >_<\n        cooked pt's x +_+ pt's y +_+ d_sum >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // x = 1000, y = 1500; (1000 + 1500) * 2 = 5000
        assert_eq!(res, 5000);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 6. Three structs with different field offsets accessed via chained dereferences
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_adv_iter3_cl_three_structs_different_offsets_chained_deref_mutations() {
    let source = "\n    drip S1 {uwu}\n        d-_-b target >_<\n        d-_-b s1_val >_<\n    {owo}\n\n    drip S2 {uwu}\n        d-_-b pad1 >_<\n        d-_-b target >_<\n        d-_-b s2_val >_<\n    {owo}\n\n    drip S3 {uwu}\n        d-_-b pad1 >_<\n        d-_-b pad2 >_<\n        d-_-b pad3 >_<\n        d-_-b target >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk S1 a ~> S1 {| target: 10, s1_val: 20 |} >_<\n        jk S2 b ~> S2 {| pad1: 100, target: 200, s2_val: 300 |} >_<\n        jk S3 c ~> S3 {| pad1: 1000, pad2: 2000, pad3: 3000, target: 4000 |} >_<\n\n        jk ra ~> &jk a >_<\n        jk rb ~> &jk b >_<\n        jk rc ~> &jk c >_<\n\n        fr rra ~> &jk ra >_<\n        fr rrb ~> &jk rb >_<\n        fr rrc ~> &jk rc >_<\n\n        (**rra)'s target ~> 111 >_<\n        (**rrb)'s target ~> 222 >_<\n        (**rrc)'s target ~> 333 >_<\n\n        fr deref_targets ~> (**rra)'s target +_+ (**rrb)'s target +_+ (**rrc)'s target >_<\n        cooked deref_targets +_+ a's s1_val +_+ b's pad1 +_+ b's s2_val +_+ c's pad3 >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // 111 + 222 + 333 + 20 + 100 + 300 + 3000 = 4086
        assert_eq!(res, 4086);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 7. Function calls with multi-level reference parameters (&wet &wet Point, etc.)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_adv_iter3_cl_function_calls_with_multilevel_reference_parameters() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook mutate_lvl2 |&jk &jk Point rr, d-_-b delta| ~> d-_-b {uwu}\n        (**rr)'s x ~> (**rr)'s x +_+ delta >_<\n        cooked (**rr)'s x >_<\n    {owo}\n\n    cook mutate_lvl3 |&jk &jk &jk Point r3, d-_-b delta| ~> d-_-b {uwu}\n        (***r3)'s y ~> (***r3)'s y +_+ delta >_<\n        cooked (***r3)'s y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Point pt ~> Point {| x: 10, y: 20 |} >_<\n        jk r1 ~> &jk pt >_<\n        jk r2 ~> &jk r1 >_<\n        fr d-_-b new_x ~> mutate_lvl2 r2 / 90 // >_<\n        fr r3 ~> &jk r2 >_<\n        fr d-_-b new_y ~> mutate_lvl3 r3 / 80 // >_<\n\n        cooked new_x +_+ new_y +_+ pt's x +_+ pt's y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // new_x = 100, new_y = 100, pt->x = 100, pt->y = 100 -> 400
        assert_eq!(res, 400);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 8. Boundary values mutated through triple-level chained dereferences
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_adv_iter3_cl_boundary_values_chained_mutations() {
    let source = "\n    drip Limits {uwu}\n        d-_-b min_val >_<\n        d-_-b zero_val >_<\n        d-_-b neg_val >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Limits lim ~> Limits {| min_val: 0, zero_val: 999, neg_val: 999 |} >_<\n        jk r1 ~> &jk lim >_<\n        jk r2 ~> &jk r1 >_<\n        fr r3 ~> &jk r2 >_<\n\n        (***r3)'s min_val ~> 1000000000 >_<\n        (***r3)'s zero_val ~> 0 >_<\n        (***r3)'s neg_val ~> 0 -_- 500000 >_<\n\n        fr d_sum ~> (***r3)'s min_val +_+ (***r3)'s zero_val +_+ (***r3)'s neg_val >_<\n        cooked d_sum +_+ lim's min_val +_+ lim's neg_val >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // (1000000000 + 0 - 500000) * 2 = 999500000 * 2 = 1999000000
        assert_eq!(res, 1999000000);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 9. Nested structs accessed and mutated via chained dereferences
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_adv_iter3_cl_nested_struct_chained_deref_deep_mutation() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Middle {uwu}\n        d-_-b m_id >_<\n        Inner inner >_<\n        d-_-b m_tag >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b o_id >_<\n        Middle mid >_<\n        d-_-b o_tag >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Outer obj ~> Outer {|\n            o_id: 1,\n            mid: Middle {| m_id: 10, inner: Inner {| a: 100, b: 200 |}, m_tag: 300 |},\n            o_tag: 5000\n        |} >_<\n\n        jk r1 ~> &jk obj >_<\n        fr r2 ~> &jk r1 >_<\n\n        (**r2)'s mid's inner's a ~> 1111 >_<\n        (**r2)'s mid's inner's b ~> 2222 >_<\n        (**r2)'s mid's m_tag ~> 3333 >_<\n        (**r2)'s o_tag ~> 4444 >_<\n\n        fr d_sum ~> (**r2)'s mid's inner's a +_+ (**r2)'s mid's inner's b +_+ (**r2)'s mid's m_tag +_+ (**r2)'s o_tag >_<\n        cooked d_sum +_+ obj's mid's inner's a +_+ obj's o_id >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // 1111 + 2222 + 3333 + 4444 + 1111 + 1 = 12222
        assert_eq!(res, 12222);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 10. Interleaved mutations across different reference levels
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_adv_iter3_cl_interleaved_mutations_across_levels() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 10, y: 20 |} >_<\n        jk r ~> &jk pt >_<\n        jk rr ~> &jk r >_<\n        (**rr)'s x ~> 100 >_<\n        fr sum_rr_x ~> (**rr)'s x >_<\n        (*r)'s y ~> 200 >_<\n        (*r)'s x ~> sum_rr_x +_+ (*r)'s y >_<\n        cooked pt's x +_+ pt's y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // (**rr)->x = 100; (*r)->y = 200; (*r)->x = 100 + 200 = 300.
        // pt->x = 300, pt->y = 200. Sum = 500.
        assert_eq!(res, 500);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 11. Multiple reference chains to disjoint fields of the same underlying struct
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_adv_iter3_cl_multiple_reference_chains_to_same_struct() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 1, y: 2 |} >_<\n        jk r1 ~> &jk pt's x >_<\n        jk r2 ~> &jk pt's y >_<\n        fr rr1 ~> &jk r1 >_<\n        fr rr2 ~> &jk r2 >_<\n        **rr1 ~> 50 >_<\n        **rr2 ~> 60 >_<\n        fr d_sum ~> **rr1 +_+ **rr2 >_<\n        cooked d_sum +_+ pt's x +_+ pt's y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // (50 + 60) * 2 = 220
        assert_eq!(res, 220);
    }
}
