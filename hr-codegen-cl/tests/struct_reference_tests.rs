#![cfg(all(target_arch = "x86_64", unix))]

extern crate alloc;

use hr_codegen_cl::{compile, SymbolTable};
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

#[test]
fn test_struct_field_read() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        fr Point pt ~> Point {| x: 10, y: 20 |} >_<\n        cooked pt's x +_+ pt's y >_<\n    {owo}\n    ";
    let triple = Triple::host();
    let mod_res = compile(source, triple).expect("AOT compile must succeed");
    assert!(!mod_res.functions.is_empty());

    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 30);
    }
}

#[test]
fn test_struct_field_mutation() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Point pt ~> Point {| x: 10, y: 20 |} >_<\n        pt's x ~> 42 >_<\n        cooked pt's x +_+ pt's y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 62);
    }
}

#[test]
fn test_scalar_reference_deref_read() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        fr d-_-b x ~> 77 >_<\n        fr r ~> &x >_<\n        cooked *r >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 77);
    }
}

#[test]
fn test_scalar_reference_deref_write() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk d-_-b x ~> 10 >_<\n        fr r ~> &jk x >_<\n        *r ~> 55 >_<\n        cooked x >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 55);
    }
}

#[test]
fn test_field_reference_deref_write() {
    let source = "\n    drip Vector {uwu}\n        d-_-b u >_<\n        d-_-b v >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Vector vec ~> Vector {| u: 100, v: 200 |} >_<\n        fr ru ~> &jk vec's u >_<\n        *ru ~> 999 >_<\n        cooked vec's u +_+ vec's v >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 1199);
    }
}

#[test]
fn test_reborrow_reference() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk d-_-b a ~> 123 >_<\n        jk r1 ~> &jk a >_<\n        fr r2 ~> &jk *r1 >_<\n        *r2 ~> 456 >_<\n        cooked a >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 456);
    }
}

#[test]
fn test_optimizer_in_cranelift() {
    // 10 + 20 * 0 should be constant folded to 10
    // dead loop while nah should be eliminated
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk d-_-b x ~> 10 +_+ 20 *_* 0 >_<\n        doomscroll nah {uwu}\n            x ~> 999 >_<\n        {owo}\n        cooked x >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 10);
    }
}

#[test]
fn test_pass_struct_ref_mut_to_fn() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook set_point |&jk Point p| ~> d-_-b {uwu}\n        p's x ~> 33 >_<\n        p's y ~> 44 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Point pt ~> Point {| x: 1, y: 2 |} >_<\n        set_point &jk pt // >_<\n        cooked pt's x +_+ pt's y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 77);
    }
}

#[test]
fn test_pass_scalar_ref_mut_to_fn() {
    let source = "\n    cook incr |&jk d-_-b r| ~> d-_-b {uwu}\n        *r ~> *r +_+ 10 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk d-_-b x ~> 32 >_<\n        incr &jk x // >_<\n        cooked x >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 42);
    }
}

#[test]
fn test_four_field_struct_offsets() {
    let source = "\n    drip Quad {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n        d-_-b c >_<\n        d-_-b d >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Quad q ~> Quad {| a: 1000, b: 200, c: 30, d: 4 |} >_<\n        q's c ~> 70 >_<\n        cooked q's a +_+ q's b +_+ q's c +_+ q's d >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 1274);
    }
}

#[test]
fn test_deref_struct_reference_field_access() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Point pt ~> Point {| x: 15, y: 35 |} >_<\n        fr r ~> &jk pt >_<\n        (*r)'s x ~> 100 >_<\n        cooked (*r)'s x +_+ (*r)'s y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 135);
    }
}

#[test]
fn test_explicit_deref_struct_field_read_and_write() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Point pt ~> Point {| x: 42, y: 100 |} >_<\n        fr r ~> &jk pt >_<\n        (*r)'s y ~> 250 >_<\n        cooked (*r)'s x +_+ (*r)'s y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, 292);
    }
}

#[test]
fn test_ambiguous_field_offset_rejection() {
    let source = "\n    drip A {uwu}\n        d-_-b val >_<\n    {owo}\n    drip B {uwu}\n        d-_-b pad >_<\n        d-_-b val >_<\n    {owo}\n\n    cook test_untyped |d-_-b unknown| ~> d-_-b {uwu}\n        cooked unknown's val >_<\n    {owo}\n    ";
    let triple = Triple::host();
    let res = hr_codegen_cl::compile(source, triple);
    assert!(
        res.is_err(),
        "Compilation must reject field access on unresolvable struct type"
    );
}
