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

#[test]
fn run_raw_nested_struct_hypothesis() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n\n    cook mutate_inner |&jk Inner inn| ~> d-_-b {uwu}\n        inn's a ~> 111 >_<\n        inn's b ~> 222 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Outer obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n        mutate_inner &jk obj's inner // >_<\n        cooked obj's header +_+ obj's inner's a +_+ obj's inner's b +_+ obj's footer >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(res, Ok(383));
    }
}

#[test]
fn test_cranelift_nested_struct_field_ref_mutation_sigsegv_reproduced() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n\n    cook mutate_inner |&jk Inner inn| ~> d-_-b {uwu}\n        inn's a ~> 111 >_<\n        inn's b ~> 222 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Outer obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n        mutate_inner &jk obj's inner // >_<\n        cooked obj's header +_+ obj's inner's a +_+ obj's inner's b +_+ obj's footer >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(
            res,
            Ok(383),
            "Nested struct field ref mutation in Cranelift must succeed with 383 without SIGSEGV"
        );
    }
}

#[test]
fn test_shared_field_names_different_offsets_cranelift() {
    let source = "\n    drip ConfigA {uwu}\n        d-_-b f0 >_<\n        d-_-b f1 >_<\n        d-_-b f2 >_<\n        d-_-b f3 >_<\n        d-_-b tag >_<\n        d-_-b f5 >_<\n        d-_-b f6 >_<\n    {owo}\n\n    drip ConfigB {uwu}\n        d-_-b tag >_<\n        d-_-b b1 >_<\n        d-_-b b2 >_<\n        d-_-b b3 >_<\n        d-_-b b4 >_<\n    {owo}\n\n    drip ConfigC {uwu}\n        d-_-b c0 >_<\n        d-_-b c1 >_<\n        d-_-b c2 >_<\n        d-_-b c3 >_<\n        d-_-b c4 >_<\n        d-_-b c5 >_<\n        d-_-b tag >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk ConfigA a ~> ConfigA {| f0: 1, f1: 2, f2: 3, f3: 4, tag: 500, f5: 6, f6: 7 |} >_<\n        jk ConfigB b ~> ConfigB {| tag: 100, b1: 10, b2: 20, b3: 30, b4: 40 |} >_<\n        jk ConfigC c ~> ConfigC {| c0: 1000, c1: 2000, c2: 3000, c3: 4000, c4: 5000, c5: 6000, tag: 9999 |} >_<\n\n        a's tag ~> a's tag +_+ 1 >_<\n        b's tag ~> b's tag +_+ 2 >_<\n        c's tag ~> c's tag +_+ 3 >_<\n\n        cooked a's tag +_+ b's tag +_+ c's tag +_+ a's f3 +_+ a's f5 +_+ b's b1 +_+ c's c5 >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // 501 + 102 + 10002 + 4 + 6 + 10 + 6000 = 16625
        assert_eq!(
            res, 16625,
            "Cranelift must disambiguate shared field names at differing offsets"
        );
    }
}

#[test]
fn test_field_ref_across_function_boundaries_cranelift() {
    let source = "\n    drip BigStruct {uwu}\n        d-_-b f0 >_<\n        d-_-b f1 >_<\n        d-_-b f2 >_<\n        d-_-b f3 >_<\n        d-_-b f4 >_<\n        d-_-b f5 >_<\n        d-_-b f6 >_<\n    {owo}\n\n    cook add_50 |&jk d-_-b x| ~> d-_-b {uwu}\n        *x ~> *x +_+ 50 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook add_100 |&jk d-_-b y| ~> d-_-b {uwu}\n        add_50 &jk *y // >_<\n        *y ~> *y +_+ 50 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook mutate_struct_fields |&jk BigStruct s| ~> d-_-b {uwu}\n        add_100 &jk s's f4 // >_<\n        add_50 &jk s's f6 // >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk BigStruct s ~> BigStruct {| f0: 10, f1: 20, f2: 30, f3: 40, f4: 50, f5: 60, f6: 70 |} >_<\n        mutate_struct_fields &jk s // >_<\n        cooked s's f0 +_+ s's f1 +_+ s's f2 +_+ s's f3 +_+ s's f4 +_+ s's f5 +_+ s's f6 >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // 10 + 20 + 30 + 40 + 150 + 60 + 120 = 430
        assert_eq!(
            res, 430,
            "Passing scalar struct field references across call frames must correctly mutate"
        );
    }
}

#[test]
fn test_unknown_field_access_emits_clean_type_error_cranelift() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        fr Point pt ~> Point {| x: 1, y: 2 |} >_<\n        cooked pt's nonexistent >_<\n    {owo}\n    ";
    let triple = Triple::host();
    let res = hr_codegen_cl::compile(source, triple);
    match res {
        Ok(_) => panic!("Expected compilation to fail on nonexistent struct field"),
        Err(errs) => {
            assert!(!errs.is_empty(), "Must return at least one error");
            assert_eq!(
                errs[0].kind,
                hr_frontend::error::ErrorKind::Type,
                "Must emit ErrorKind::Type for unknown field access"
            );
            assert!(
                errs[0].message.contains("nonexistent") && errs[0].message.contains("Point"),
                "Error message should be descriptive: {}",
                errs[0].message
            );
        }
    }
}

#[test]
fn test_ambiguous_untyped_field_access_emits_clean_type_error_cranelift() {
    let source = "\n    drip Alpha {uwu}\n        d-_-b a >_<\n        d-_-b tag >_<\n    {owo}\n\n    drip Beta {uwu}\n        d-_-b b1 >_<\n        d-_-b b2 >_<\n        d-_-b tag >_<\n    {owo}\n\n    cook foo |d-_-b untyped_val| ~> d-_-b {uwu}\n        cooked untyped_val's tag >_<\n    {owo}\n    ";
    let triple = Triple::host();
    let res = hr_codegen_cl::compile(source, triple);
    match res {
        Ok(_) => panic!("Expected compilation to fail on ambiguous/untyped field access"),
        Err(errs) => {
            assert!(!errs.is_empty(), "Must return at least one error");
            assert_eq!(
                errs[0].kind,
                hr_frontend::error::ErrorKind::Type,
                "Must emit ErrorKind::Type for ambiguous field access"
            );
            assert!(
                errs[0].message.contains("tag"),
                "Error message should be descriptive: {}",
                errs[0].message
            );
        }
    }
}

#[test]
fn test_field_mutation_on_unknown_field_emits_clean_type_error_cranelift() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        fr Point pt ~> Point {| x: 1, y: 2 |} >_<\n        pt's invalid_field ~> 99 >_<\n        cooked pt's x >_<\n    {owo}\n    ";
    let triple = Triple::host();
    let res = hr_codegen_cl::compile(source, triple);
    match res {
        Ok(_) => panic!("Expected compilation to fail on invalid field mutation"),
        Err(errs) => {
            assert!(!errs.is_empty(), "Must return at least one error");
            assert_eq!(
                errs[0].kind,
                hr_frontend::error::ErrorKind::Type,
                "Must emit ErrorKind::Type for invalid field mutation"
            );
        }
    }
}
