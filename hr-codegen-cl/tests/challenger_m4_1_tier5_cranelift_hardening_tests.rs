//! Milestone 4 Challenger 1: Cranelift JIT Tier 5 Hardening Battery
//!
//! Validates Cranelift JIT compilation and execution on:
//! 1. 5-level nested struct leaf mutations through references.
//! 2. Disjoint sibling branches with independent mutations.
//! 3. Nested struct field mutations in while loops.
//! 4. Reference swapping across function calls.
//! 5. Chained dereference reads and mutations (***r3).
//! 6. Extreme integer arithmetic, shifts, and bitwise operations.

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
#[cfg(all(target_arch = "x86_64", unix))]
fn test_cl_tier5_5level_nested_struct_leaf_mutation() {
    let source = "\n    drip L1 {uwu}\n        d-_-b val1 >_<\n        d-_-b val2 >_<\n    {owo}\n\n    drip L2 {uwu}\n        d-_-b pad2 >_<\n        L1 l1 >_<\n    {owo}\n\n    drip L3 {uwu}\n        d-_-b pad3 >_<\n        L2 l2 >_<\n    {owo}\n\n    drip L4 {uwu}\n        d-_-b pad4 >_<\n        L3 l3 >_<\n    {owo}\n\n    drip L5 {uwu}\n        d-_-b root_tag >_<\n        L4 l4 >_<\n    {owo}\n\n    cook mutate_deep |&jk L1 l1_ref| ~> d-_-b {uwu}\n        l1_ref's val1 ~> 1111 >_<\n        l1_ref's val2 ~> 2222 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk L5 obj ~> L5 {|\n            root_tag: 99,\n            l4: L4 {|\n                pad4: 400,\n                l3: L3 {|\n                    pad3: 300,\n                    l2: L2 {|\n                        pad2: 200,\n                        l1: L1 {| val1: 10, val2: 20 |}\n                    |}\n                |}\n            |}\n        |} >_<\n\n        mutate_deep &jk obj's l4's l3's l2's l1 // >_<\n\n        cooked obj's root_tag +_+ obj's l4's pad4 +_+ obj's l4's l3's pad3 +_+ obj's l4's l3's l2's pad2 +_+ obj's l4's l3's l2's l1's val1 +_+ obj's l4's l3's l2's l1's val2 >_<\n    {owo}\n    ";
    let res = unsafe { run_jit(source) }.expect("JIT execution failed");
    assert_eq!(res, 4332);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_cl_tier5_disjoint_sibling_deep_struct_branches() {
    let source = "\n    drip Leaf {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    drip BranchA {uwu}\n        d-_-b tag_a >_<\n        Leaf leaf_a >_<\n    {owo}\n\n    drip BranchB {uwu}\n        d-_-b tag_b >_<\n        Leaf leaf_b >_<\n    {owo}\n\n    drip SiblingRoot {uwu}\n        d-_-b header >_<\n        BranchA branch_a >_<\n        BranchB branch_b >_<\n    {owo}\n\n    cook mutate_leaf_a |&jk Leaf a| ~> d-_-b {uwu}\n        a's x ~> 77 >_<\n        a's y ~> 88 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook mutate_leaf_b |&jk Leaf b| ~> d-_-b {uwu}\n        b's x ~> 101 >_<\n        b's y ~> 202 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk SiblingRoot obj ~> SiblingRoot {|\n            header: 1000,\n            branch_a: BranchA {| tag_a: 10, leaf_a: Leaf {| x: 1, y: 2 |} |},\n            branch_b: BranchB {| tag_b: 20, leaf_b: Leaf {| x: 3, y: 4 |} |}\n        |} >_<\n\n        mutate_leaf_a &jk obj's branch_a's leaf_a // >_<\n        mutate_leaf_b &jk obj's branch_b's leaf_b // >_<\n\n        cooked obj's header +_+ obj's branch_a's tag_a +_+ obj's branch_a's leaf_a's x +_+ obj's branch_a's leaf_a's y +_+ obj's branch_b's tag_b +_+ obj's branch_b's leaf_b's x +_+ obj's branch_b's leaf_b's y >_<\n    {owo}\n    ";
    let res = unsafe { run_jit(source) }.expect("JIT execution failed");
    assert_eq!(res, 1498);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_cl_tier5_deep_struct_field_mutation_in_while_loop() {
    let source = "\n    drip InnerCounter {uwu}\n        d-_-b count >_<\n        d-_-b accum >_<\n    {owo}\n\n    drip OuterContainer {uwu}\n        d-_-b tag >_<\n        InnerCounter counter >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk OuterContainer obj ~> OuterContainer {|\n            tag: 55,\n            counter: InnerCounter {| count: 0, accum: 0 |}\n        |} >_<\n\n        jk r_container ~> &jk obj >_<\n        jk i ~> 0 >_<\n        doomscroll i <3 10 {uwu}\n            (*r_container)'s counter's count ~> (*r_container)'s counter's count +_+ 1 >_<\n            (*r_container)'s counter's accum ~> (*r_container)'s counter's accum +_+ (*r_container)'s counter's count >_<\n            i ~> i +_+ 1 >_<\n        {owo}\n\n        cooked obj's tag +_+ obj's counter's count +_+ obj's counter's accum >_<\n    {owo}\n    ";
    let res = unsafe { run_jit(source) }.expect("JIT execution failed");
    assert_eq!(res, 120);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_cl_tier5_swap_nested_fields_via_function_references() {
    let source = "\n    drip Pair {uwu}\n        d-_-b left >_<\n        d-_-b right >_<\n    {owo}\n\n    cook swap_vals |&jk d-_-b a, &jk d-_-b b| ~> d-_-b {uwu}\n        jk temp ~> *a >_<\n        *a ~> *b >_<\n        *b ~> temp >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Pair p ~> Pair {| left: 100, right: 200 |} >_<\n        swap_vals &jk p's left / &jk p's right // >_<\n        cooked (p's left *_* 10) +_+ p's right >_<\n    {owo}\n    ";
    let res = unsafe { run_jit(source) }.expect("JIT execution failed");
    assert_eq!(res, 2100);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_cl_tier5_triple_chained_deref_scalar_and_struct_interleaved() {
    let source = "\n    drip Score {uwu}\n        d-_-b pts >_<\n        d-_-b bonus >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Score s ~> Score {| pts: 50, bonus: 25 |} >_<\n        jk r1 ~> &jk s >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n\n        (***r3)'s pts ~> (***r3)'s pts +_+ 150 >_<\n        (**r2)'s bonus ~> (**r2)'s bonus +_+ 75 >_<\n        (*r1)'s pts ~> (*r1)'s pts +_+ 300 >_<\n\n        cooked s's pts +_+ s's bonus >_<\n    {owo}\n    ";
    let res = unsafe { run_jit(source) }.expect("JIT execution failed");
    assert_eq!(res, 600);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_cl_tier5_extreme_shifts_and_modulo() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk one ~> 1 >_<\n        jk shifted ~> one <<> 60 >_<\n        jk unshifted ~> shifted <>> 60 >_<\n        jk rem ~> 987654321 %_% 16 >_<\n        cooked unshifted +_+ rem >_<\n    {owo}\n    ";
    let res = unsafe { run_jit(source) }.expect("JIT execution failed");
    assert_eq!(res, 2);
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn test_cl_tier5_dead_loop_elimination_and_algebraic_identities() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk base ~> 15 >_<\n        jk dead_iter ~> 0 >_<\n        doomscroll nah {uwu}\n            dead_iter ~> 9999 >_<\n        {owo}\n        jk folded ~> ((base *_* 1 +_+ 0 -_- 0) *_* 0) +_+ (base /_/ 1) >_<\n        cooked folded +_+ dead_iter >_<\n    {owo}\n    ";
    let res = unsafe { run_jit(source) }.expect("JIT execution failed");
    assert_eq!(res, 15);
}
