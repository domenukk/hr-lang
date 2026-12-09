//! Challenger M2 Adversarial Stress Tests: Cranelift JIT Reference Mutation & Struct Codegen
//!
//! Validates:
//! 1. Multi-level dereferences (***r3 ~> val and read)
//! 2. Reborrow chains with function calls
//! 3. Passing struct field references into helper functions (&jk pt's x)
//! 4. Multi-field struct mutations in loops
//! 5. Disjoint struct field borrows and mutations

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
        .expect("Cranelift JIT compilation must succeed");

    core::ptr::copy_nonoverlapping(code.as_ptr(), ptr, code.len());
    mprotect(ptr, len, PROT_READ | PROT_EXEC);
    let func: extern "C" fn() -> i64 = core::mem::transmute(ptr);
    let res = func();
    munmap(ptr, len);
    res
}

// ── 1. Multi-Level Dereferences ─────────────────────────────────────────────

#[test]
fn test_cranelift_adv_multilevel_deref_read_three_levels() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        fr d-_-b x ~> 123 >_<\n        fr r1 ~> &x >_<\n        fr r2 ~> &r1 >_<\n        fr r3 ~> &r2 >_<\n        cooked ***r3 >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), 123);
    }
}

#[test]
fn test_cranelift_adv_multilevel_deref_write_three_levels() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk x ~> 10 >_<\n        jk r1 ~> &jk x >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n        ***r3 ~> 777 >_<\n        cooked x >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), 777);
    }
}

#[test]
fn test_cranelift_adv_multilevel_deref_read_four_levels() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        fr d-_-b x ~> 404 >_<\n        fr r1 ~> &x >_<\n        fr r2 ~> &r1 >_<\n        fr r3 ~> &r2 >_<\n        fr r4 ~> &r3 >_<\n        cooked ****r4 >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), 404);
    }
}

#[test]
fn test_cranelift_adv_multilevel_deref_write_four_levels() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk x ~> 100 >_<\n        jk r1 ~> &jk x >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n        jk r4 ~> &jk r3 >_<\n        ****r4 ~> 999 >_<\n        cooked x >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), 999);
    }
}

// ── 2. Passing Struct Field References into Functions ──────────────────────

#[test]
fn test_cranelift_adv_pass_struct_field_ref_to_fn() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook bump |&jk d-_-b val, d-_-b delta| ~> d-_-b {uwu}\n        *val ~> *val +_+ delta >_<\n        cooked *val >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Point pt ~> Point {| x: 100, y: 200 |} >_<\n        bump &jk pt's x / 15 // >_<\n        bump &jk pt's y / 25 // >_<\n        cooked pt's x +_+ pt's y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), 340); // 115 + 225 = 340
    }
}

// ── 3. Reborrow Chains with Function Calls ─────────────────────────────────

#[test]
fn test_cranelift_adv_reborrow_chain_function_call() {
    let source = "\n    drip Counter {uwu}\n        d-_-b count >_<\n    {owo}\n\n    cook add_ten |&jk d-_-b v| {uwu}\n        *v ~> *v +_+ 10 >_<\n    {owo}\n\n    cook update_counter |&jk Counter c| {uwu}\n        add_ten &jk c's count // >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Counter c ~> Counter {| count: 50 |} >_<\n        update_counter &jk c // >_<\n        update_counter &jk c // >_<\n        cooked c's count >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), 70);
    }
}

// ── 4. Struct Multi-Field Loop Mutation ─────────────────────────────────────

#[test]
fn test_cranelift_adv_struct_field_loop_mutation() {
    let source = "\n    drip Accum {uwu}\n        d-_-b sum >_<\n        d-_-b factor >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Accum acc ~> Accum {| sum: 0, factor: 3 |} >_<\n        jk i ~> 1 >_<\n        doomscroll i <=3 5 {uwu}\n            acc's sum ~> acc's sum +_+ (i *_* acc's factor) >_<\n            i ~> i +_+ 1 >_<\n        {owo}\n        cooked acc's sum >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), 45); // (1+2+3+4+5)*3 = 45
    }
}

// ── 5. Disjoint Field References Concurrent Read & Store ────────────────────

#[test]
fn test_cranelift_adv_disjoint_field_references() {
    let source = "\n    drip Pair {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Pair p ~> Pair {| a: 11, b: 22 |} >_<\n        jk ra ~> &jk p's a >_<\n        jk rb ~> &jk p's b >_<\n        *ra ~> *ra +_+ 100 >_<\n        *rb ~> *rb +_+ 200 >_<\n        cooked p's a +_+ p's b >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), 333); // 111 + 222 = 333
    }
}
