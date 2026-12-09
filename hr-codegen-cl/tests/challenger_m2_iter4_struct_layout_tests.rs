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
// 1. REGRESSION VERIFICATION: NESTED STRUCT FIELD MUTATION IN CRANELIFT
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_nested_struct_layout_remediation_sum_383() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n\n    cook mutate_inner |&jk Inner inn| ~> d-_-b {uwu}\n        inn's a ~> 111 >_<\n        inn's b ~> 222 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Outer obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n        mutate_inner &jk obj's inner // >_<\n        cooked obj's header +_+ obj's inner's a +_+ obj's inner's b +_+ obj's footer >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(
            res,
            Ok(383),
            "Nested struct field ref mutation in Cranelift must evaluate to 383 without SIGSEGV"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. ASYMMETRIC MULTI-STRUCT EMBEDDING (1-FIELD, 3-FIELD, 5-FIELD)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_asymmetric_multi_struct_embedding() {
    let source = "\n    drip Single {uwu}\n        d-_-b val >_<\n    {owo}\n\n    drip Triple {uwu}\n        d-_-b t0 >_<\n        d-_-b t1 >_<\n        d-_-b t2 >_<\n    {owo}\n\n    drip Penta {uwu}\n        d-_-b p0 >_<\n        d-_-b p1 >_<\n        d-_-b p2 >_<\n        d-_-b p3 >_<\n        d-_-b p4 >_<\n    {owo}\n\n    drip Composite {uwu}\n        d-_-b header >_<\n        Single s >_<\n        d-_-b sep1 >_<\n        Triple t >_<\n        d-_-b sep2 >_<\n        Penta p >_<\n        d-_-b footer >_<\n    {owo}\n\n    cook mutate_single |&jk Single s| ~> d-_-b {uwu}\n        s's val ~> 199 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook mutate_triple |&jk Triple t| ~> d-_-b {uwu}\n        t's t0 ~> 211 >_<\n        t's t1 ~> 222 >_<\n        t's t2 ~> 233 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook mutate_penta |&jk Penta p| ~> d-_-b {uwu}\n        p's p0 ~> 501 >_<\n        p's p1 ~> 502 >_<\n        p's p2 ~> 503 >_<\n        p's p3 ~> 504 >_<\n        p's p4 ~> 505 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Composite c ~> Composite {|\n            header: 10,\n            s: Single {| val: 100 |},\n            sep1: 20,\n            t: Triple {| t0: 201, t1: 202, t2: 203 |},\n            sep2: 30,\n            p: Penta {| p0: 301, p1: 302, p2: 303, p3: 304, p4: 305 |},\n            footer: 40\n        |} >_<\n\n        mutate_single &jk c's s // >_<\n        mutate_triple &jk c's t // >_<\n        mutate_penta &jk c's p // >_<\n\n        cooked c's header +_+ c's s's val +_+ c's sep1 +_+ c's t's t0 +_+ c's t's t1 +_+ c's t's t2 +_+ c's sep2 +_+ c's p's p0 +_+ c's p's p1 +_+ c's p's p2 +_+ c's p's p3 +_+ c's p's p4 +_+ c's footer >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(
            res,
            Ok(3480),
            "Cranelift correctly evaluates asymmetric composite struct mutation to 3480"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. DEEP 3-LEVEL NESTED STRUCTS & MULTI-LEVEL REFERENCE PASSING
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_deep_three_level_nested_struct() {
    let source = "\n    drip InnerLeaf {uwu}\n        d-_-b val1 >_<\n        d-_-b val2 >_<\n    {owo}\n\n    drip MidBranch {uwu}\n        d-_-b mid_pre >_<\n        InnerLeaf leaf >_<\n        d-_-b mid_post >_<\n    {owo}\n\n    drip TopRoot {uwu}\n        d-_-b root_pre >_<\n        MidBranch branch >_<\n        d-_-b root_post >_<\n    {owo}\n\n    cook mutate_leaf |&jk InnerLeaf leaf| ~> d-_-b {uwu}\n        leaf's val1 ~> 111 >_<\n        leaf's val2 ~> 222 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook mutate_branch |&jk MidBranch branch| ~> d-_-b {uwu}\n        branch' mid_pre ~> 55 >_<\n        branch' mid_post ~> 77 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk TopRoot root ~> TopRoot {|\n            root_pre: 10,\n            branch: MidBranch {|\n                mid_pre: 50,\n                leaf: InnerLeaf {| val1: 1, val2: 2 |},\n                mid_post: 70\n            |},\n            root_post: 90\n        |} >_<\n\n        mutate_leaf &jk root's branch' leaf // >_<\n        mutate_branch &jk root's branch // >_<\n\n        cooked root's root_pre +_+ root's branch' mid_pre +_+ root's branch' leaf's val1 +_+ root's branch' leaf's val2 +_+ root's branch' mid_post +_+ root's root_post >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(
            res,
            Ok(565),
            "Cranelift correctly evaluates 3-level deep struct nesting and reference mutation to 565"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. MULTIPLE IDENTICAL EMBEDDED STRUCTS WITH ISOLATED MUTATIONS
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_multiple_identical_embedded_structs_isolated_mutation() {
    let source = "\n    drip Inner {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    drip Pair {uwu}\n        Inner left >_<\n        d-_-b separator >_<\n        Inner right >_<\n    {owo}\n\n    cook mutate_inner |&jk Inner inn, d-_-b new_x, d-_-b new_y| ~> d-_-b {uwu}\n        inn's x ~> new_x >_<\n        inn's y ~> new_y >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Pair p ~> Pair {|\n            left: Inner {| x: 10, y: 20 |},\n            separator: 999,\n            right: Inner {| x: 30, y: 40 |}\n        |} >_<\n\n        mutate_inner &jk p's right / 300 / 400 // >_<\n\n        cooked p's left's x +_+ p's left's y +_+ p's separator +_+ p's right's x +_+ p's right's y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(
            res,
            Ok(1729),
            "Cranelift preserves untouched embedded structs during isolated mutation"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 5. DIRECT EMBEDDED FIELD ASSIGNMENT IN CRANELIFT
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_direct_nested_field_assignment() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    drip Rect {uwu}\n        Point top_left >_<\n        Point bot_right >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Rect r ~> Rect {|\n            top_left: Point {| x: 1, y: 2 |},\n            bot_right: Point {| x: 10, y: 20 |}\n        |} >_<\n\n        r's top_left's x ~> 100 >_<\n        r's bot_right's y ~> 2000 >_<\n\n        cooked r's top_left's x +_+ r's top_left's y +_+ r's bot_right's x +_+ r's bot_right's y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source);
        assert_eq!(
            res,
            Ok(2112),
            "Cranelift correctly evaluates direct nested field assignment"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 6. ERROR REJECTION: PRIMITIVE & UNKNOWN FIELD ACCESS IN CRANELIFT
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_primitive_field_access_rejection() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        fr d-_-b num ~> 42 >_<\n        cooked num's field >_<\n    {owo}\n    ";
    let triple = Triple::host();
    let res = hr_codegen_cl::compile(source, triple);
    match res {
        Ok(_) => panic!("Expected Cranelift to reject primitive field access"),
        Err(errs) => {
            assert!(!errs.is_empty(), "Must return at least one error");
            assert_eq!(
                errs[0].kind,
                hr_frontend::error::ErrorKind::Type,
                "ErrorKind must be Type"
            );
            assert!(
                errs[0].message.contains("field"),
                "Message: {}",
                errs[0].message
            );
        }
    }
}

#[test]
fn test_cranelift_nested_unknown_field_rejection() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n    {owo}\n    drip Outer {uwu}\n        Inner inner >_<\n    {owo}\n    cook main || ~> d-_-b {uwu}\n        fr Outer obj ~> Outer {| inner: Inner {| a: 1 |} |} >_<\n        cooked obj's inner's unknown_field >_<\n    {owo}\n    ";
    let triple = Triple::host();
    let res = hr_codegen_cl::compile(source, triple);
    match res {
        Ok(_) => panic!("Expected Cranelift to reject unknown field on nested struct"),
        Err(errs) => {
            assert!(!errs.is_empty(), "Must return at least one error");
            assert_eq!(
                errs[0].kind,
                hr_frontend::error::ErrorKind::Type,
                "ErrorKind must be Type"
            );
            assert!(
                errs[0].message.contains("unknown_field") && errs[0].message.contains("Inner"),
                "Message: {}",
                errs[0].message
            );
        }
    }
}
