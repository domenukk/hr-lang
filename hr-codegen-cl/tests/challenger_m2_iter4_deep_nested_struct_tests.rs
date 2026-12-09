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
// 1. 4-Level Deep Symmetrical Sandwich Layout Mutation
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_4_level_nested_struct_sandwich_mutation() {
    let source = "\n    drip LevelD {uwu}\n        d-_-b d1 >_<\n        d-_-b d2 >_<\n    {owo}\n\n    drip LevelC {uwu}\n        d-_-b c_head >_<\n        LevelD d >_<\n        d-_-b c_tail >_<\n    {owo}\n\n    drip LevelB {uwu}\n        d-_-b b_head >_<\n        LevelC c >_<\n        d-_-b b_tail >_<\n    {owo}\n\n    drip LevelA {uwu}\n        d-_-b a_head >_<\n        LevelB b >_<\n        d-_-b a_tail >_<\n    {owo}\n\n    cook mutate_d |&jk LevelD d_ref| ~> d-_-b {uwu}\n        d_ref's d1 ~> 111 >_<\n        d_ref's d2 ~> 222 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook mutate_c |&jk LevelC c_ref| ~> d-_-b {uwu}\n        c_ref's c_head ~> 333 >_<\n        c_ref's c_tail ~> 444 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook mutate_b |&jk LevelB b_ref| ~> d-_-b {uwu}\n        b_ref's b_head ~> 555 >_<\n        b_ref's b_tail ~> 666 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk LevelA obj ~> LevelA {|\n            a_head: 10,\n            b: LevelB {|\n                b_head: 20,\n                c: LevelC {|\n                    c_head: 30,\n                    d: LevelD {| d1: 40, d2: 50 |},\n                    c_tail: 60\n                |},\n                b_tail: 70\n            |},\n            a_tail: 80\n        |} >_<\n\n        mutate_d &jk obj's b's c's d // >_<\n        mutate_c &jk obj's b's c // >_<\n        mutate_b &jk obj's b // >_<\n\n        cooked obj's a_head +_+ obj's b's b_head +_+ obj's b's c's c_head +_+ obj's b's c's d's d1 +_+ obj's b's c's d's d2 +_+ obj's b's c's c_tail +_+ obj's b's b_tail +_+ obj's a_tail >_<\n    {owo}\n    ";

    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), Ok(2421));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. Isolated Leaf Mutation Preserves All Ancestor Header/Footer Fields
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_isolated_deepest_leaf_mutation_preserves_ancestor_fields() {
    let source = "\n    drip LevelD {uwu}\n        d-_-b d1 >_<\n        d-_-b d2 >_<\n    {owo}\n\n    drip LevelC {uwu}\n        d-_-b c_head >_<\n        LevelD d >_<\n        d-_-b c_tail >_<\n    {owo}\n\n    drip LevelB {uwu}\n        d-_-b b_head >_<\n        LevelC c >_<\n        d-_-b b_tail >_<\n    {owo}\n\n    drip LevelA {uwu}\n        d-_-b a_head >_<\n        LevelB b >_<\n        d-_-b a_tail >_<\n    {owo}\n\n    cook mutate_d_only |&jk LevelD d_ref| ~> d-_-b {uwu}\n        d_ref's d1 ~> 9999 >_<\n        d_ref's d2 ~> 8888 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk LevelA obj ~> LevelA {|\n            a_head: 10,\n            b: LevelB {|\n                b_head: 20,\n                c: LevelC {|\n                    c_head: 30,\n                    d: LevelD {| d1: 40, d2: 50 |},\n                    c_tail: 60\n                |},\n                b_tail: 70\n            |},\n            a_tail: 80\n        |} >_<\n\n        mutate_d_only &jk obj's b's c's d // >_<\n\n        cooked obj's a_head +_+ obj's a_tail +_+ obj's b's b_head +_+ obj's b's b_tail +_+ obj's b's c's c_head +_+ obj's b's c's c_tail >_<\n    {owo}\n    ";

    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), Ok(270));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. Asymmetric Nested Struct Layouts with Varied Sizing (1, 3, 5 Fields)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_asymmetric_nested_struct_layouts_varied_field_counts() {
    let source = "\n    drip Core {uwu}\n        d-_-b cx >_<\n        d-_-b cy >_<\n        d-_-b cz >_<\n    {owo}\n\n    drip Subsystem {uwu}\n        d-_-b s_pre >_<\n        Core core >_<\n        d-_-b s_post1 >_<\n        d-_-b s_post2 >_<\n    {owo}\n\n    drip Module {uwu}\n        d-_-b m1 >_<\n        d-_-b m2 >_<\n        d-_-b m3 >_<\n        Subsystem sub >_<\n        d-_-b m4 >_<\n    {owo}\n\n    drip System {uwu}\n        d-_-b sys_id >_<\n        Module module >_<\n        d-_-b sys_status >_<\n    {owo}\n\n    cook mutate_core |&jk Core c| ~> d-_-b {uwu}\n        c's cx ~> 111 >_<\n        c's cy ~> 222 >_<\n        c's cz ~> 333 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook mutate_sub |&jk Subsystem s| ~> d-_-b {uwu}\n        s's s_pre ~> 444 >_<\n        s's s_post1 ~> 555 >_<\n        s's s_post2 ~> 666 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk System sys ~> System {|\n            sys_id: 1,\n            module: Module {|\n                m1: 10,\n                m2: 20,\n                m3: 30,\n                sub: Subsystem {|\n                    s_pre: 40,\n                    core: Core {| cx: 50, cy: 60, cz: 70 |},\n                    s_post1: 80,\n                    s_post2: 90\n                |},\n                m4: 100\n            |},\n            sys_status: 2\n        |} >_<\n\n        mutate_core &jk sys' module's sub's core // >_<\n        mutate_sub &jk sys' module's sub // >_<\n\n        cooked sys' sys_id +_+ sys' sys_status +_+ sys' module's m1 +_+ sys' module's m2 +_+ sys' module's m3 +_+ sys' module's m4 +_+ sys' module's sub's s_pre +_+ sys' module's sub's s_post1 +_+ sys' module's sub's s_post2 +_+ sys' module's sub's core's cx +_+ sys' module's sub's core's cy +_+ sys' module's sub's core's cz >_<\n    {owo}\n    ";

    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), Ok(2494));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. Sibling Branching Nested Structs at Deep Levels
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_branching_sibling_nested_structs() {
    let source = "\n    drip Leaf {uwu}\n        d-_-b l1 >_<\n        d-_-b l2 >_<\n    {owo}\n\n    drip Branch {uwu}\n        d-_-b tag >_<\n        Leaf left >_<\n        Leaf right >_<\n        d-_-b marker >_<\n    {owo}\n\n    drip Trunk {uwu}\n        d-_-b t_head >_<\n        Branch b1 >_<\n        Branch b2 >_<\n        d-_-b t_tail >_<\n    {owo}\n\n    drip Tree {uwu}\n        d-_-b root_id >_<\n        Trunk trunk >_<\n        d-_-b status >_<\n    {owo}\n\n    cook mutate_leaf |&jk Leaf lf, d-_-b v1, d-_-b v2| ~> d-_-b {uwu}\n        lf's l1 ~> v1 >_<\n        lf's l2 ~> v2 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook mutate_branch |&jk Branch br, d-_-b tag_val, d-_-b mark_val| ~> d-_-b {uwu}\n        br's tag ~> tag_val >_<\n        br's marker ~> mark_val >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Tree t ~> Tree {|\n            root_id: 1,\n            trunk: Trunk {|\n                t_head: 10,\n                b1: Branch {|\n                    tag: 100,\n                    left: Leaf {| l1: 110, l2: 120 |},\n                    right: Leaf {| l1: 130, l2: 140 |},\n                    marker: 150\n                |},\n                b2: Branch {|\n                    tag: 200,\n                    left: Leaf {| l1: 210, l2: 220 |},\n                    right: Leaf {| l1: 230, l2: 240 |},\n                    marker: 250\n                |},\n                t_tail: 20\n            |},\n            status: 2\n        |} >_<\n\n        mutate_leaf &jk t's trunk's b1's right / 930 / 940 // >_<\n        mutate_leaf &jk t's trunk's b2's left / 810 / 820 // >_<\n        mutate_branch &jk t's trunk's b1 / 700 / 750 // >_<\n\n        cooked t's root_id +_+ t's status +_+ t's trunk's t_head +_+ t's trunk's t_tail +_+ t's trunk's b1's tag +_+ t's trunk's b1's left's l1 +_+ t's trunk's b1's left's l2 +_+ t's trunk's b1's right's l1 +_+ t's trunk's b1's right's l2 +_+ t's trunk's b1's marker +_+ t's trunk's b2's tag +_+ t's trunk's b2's left's l1 +_+ t's trunk's b2's left's l2 +_+ t's trunk's b2's right's l1 +_+ t's trunk's b2's right's l2 +_+ t's trunk's b2's marker >_<\n    {owo}\n    ";

    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), Ok(6133));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 5. 5-Level Deep Nested Struct Mutation
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_penta_level_5_deep_nested_struct_mutation() {
    let source = "\n    drip L5 {uwu}\n        d-_-b val5_a >_<\n        d-_-b val5_b >_<\n    {owo}\n\n    drip L4 {uwu}\n        d-_-b h4 >_<\n        L5 l5 >_<\n        d-_-b t4 >_<\n    {owo}\n\n    drip L3 {uwu}\n        d-_-b h3 >_<\n        L4 l4 >_<\n        d-_-b t3 >_<\n    {owo}\n\n    drip L2 {uwu}\n        d-_-b h2 >_<\n        L3 l3 >_<\n        d-_-b t2 >_<\n    {owo}\n\n    drip L1 {uwu}\n        d-_-b h1 >_<\n        L2 l2 >_<\n        d-_-b t1 >_<\n    {owo}\n\n    cook mutate_l5 |&jk L5 p5| ~> d-_-b {uwu}\n        p5's val5_a ~> 551 >_<\n        p5's val5_b ~> 552 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk L1 root ~> L1 {|\n            h1: 1,\n            l2: L2 {|\n                h2: 2,\n                l3: L3 {|\n                    h3: 3,\n                    l4: L4 {|\n                        h4: 4,\n                        l5: L5 {| val5_a: 50, val5_b: 60 |},\n                        t4: 40\n                    |},\n                    t3: 30\n                |},\n                t2: 20\n            |},\n            t1: 10\n        |} >_<\n\n        mutate_l5 &jk root's l2's l3's l4's l5 // >_<\n\n        cooked root's h1 +_+ root's t1 +_+ root's l2's h2 +_+ root's l2's t2 +_+ root's l2's l3's h3 +_+ root's l2's l3's t3 +_+ root's l2's l3's l4's h4 +_+ root's l2's l3's l4's t4 +_+ root's l2's l3's l4's l5's val5_a +_+ root's l2's l3's l4's l5's val5_b >_<\n    {owo}\n    ";

    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), Ok(1213));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 6. Grandchild Mutation Through Intermediate Reference
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_grandchild_mutation_through_intermediate_reference() {
    let source = "\n    drip LevelD {uwu}\n        d-_-b d1 >_<\n        d-_-b d2 >_<\n    {owo}\n\n    drip LevelC {uwu}\n        d-_-b c_head >_<\n        LevelD d >_<\n        d-_-b c_tail >_<\n    {owo}\n\n    drip LevelB {uwu}\n        d-_-b b_head >_<\n        LevelC c >_<\n        d-_-b b_tail >_<\n    {owo}\n\n    drip LevelA {uwu}\n        d-_-b a_head >_<\n        LevelB b >_<\n        d-_-b a_tail >_<\n    {owo}\n\n    cook mutate_c_and_grandchild |&jk LevelC c_ref| ~> d-_-b {uwu}\n        c_ref's c_head ~> 300 >_<\n        c_ref's c_tail ~> 400 >_<\n        c_ref's d's d1 ~> 500 >_<\n        c_ref's d's d2 ~> 600 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk LevelA obj ~> LevelA {|\n            a_head: 10,\n            b: LevelB {|\n                b_head: 20,\n                c: LevelC {|\n                    c_head: 30,\n                    d: LevelD {| d1: 40, d2: 50 |},\n                    c_tail: 60\n                |},\n                b_tail: 70\n            |},\n            a_tail: 80\n        |} >_<\n\n        mutate_c_and_grandchild &jk obj's b's c // >_<\n\n        cooked obj's a_head +_+ obj's b's b_head +_+ obj's b's c's c_head +_+ obj's b's c's d's d1 +_+ obj's b's c's d's d2 +_+ obj's b's c's c_tail +_+ obj's b's b_tail +_+ obj's a_tail >_<\n    {owo}\n    ";

    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), Ok(1980));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 7. Leaf & Middle Scalar Field Reference Mutation
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_leaf_scalar_field_reference_mutation_all_levels() {
    let source = "\n    drip LevelD {uwu}\n        d-_-b d1 >_<\n        d-_-b d2 >_<\n    {owo}\n\n    drip LevelC {uwu}\n        d-_-b c_head >_<\n        LevelD d >_<\n        d-_-b c_tail >_<\n    {owo}\n\n    drip LevelB {uwu}\n        d-_-b b_head >_<\n        LevelC c >_<\n        d-_-b b_tail >_<\n    {owo}\n\n    drip LevelA {uwu}\n        d-_-b a_head >_<\n        LevelB b >_<\n        d-_-b a_tail >_<\n    {owo}\n\n    cook mutate_scalar |&jk d-_-b s_ref, d-_-b val| ~> d-_-b {uwu}\n        *s_ref ~> val >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk LevelA obj ~> LevelA {|\n            a_head: 10,\n            b: LevelB {|\n                b_head: 20,\n                c: LevelC {|\n                    c_head: 30,\n                    d: LevelD {| d1: 40, d2: 50 |},\n                    c_tail: 60\n                |},\n                b_tail: 70\n            |},\n            a_tail: 80\n        |} >_<\n\n        mutate_scalar &jk obj's b's c's d's d1 / 777 // >_<\n        mutate_scalar &jk obj's b's c's c_tail / 888 // >_<\n        mutate_scalar &jk obj's b's b_head / 999 // >_<\n        mutate_scalar &jk obj's a_tail / 1111 // >_<\n\n        cooked obj's a_head +_+ obj's b's b_head +_+ obj's b's c's c_head +_+ obj's b's c's d's d1 +_+ obj's b's c's d's d2 +_+ obj's b's c's c_tail +_+ obj's b's b_tail +_+ obj's a_tail >_<\n    {owo}\n    ";

    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), Ok(3935));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 8. Reverse Struct Declaration Order
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_reverse_struct_declaration_topological_resolution() {
    let source = "\n    drip System {uwu}\n        d-_-b sys_id >_<\n        Module module >_<\n        d-_-b sys_status >_<\n    {owo}\n\n    drip Module {uwu}\n        d-_-b m1 >_<\n        d-_-b m2 >_<\n        Subsystem sub >_<\n        d-_-b m3 >_<\n    {owo}\n\n    drip Subsystem {uwu}\n        d-_-b s1 >_<\n        Core core >_<\n        d-_-b s2 >_<\n    {owo}\n\n    drip Core {uwu}\n        d-_-b cx >_<\n        d-_-b cy >_<\n    {owo}\n\n    cook mutate_core |&jk Core c| ~> d-_-b {uwu}\n        c's cx ~> 77 >_<\n        c's cy ~> 88 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk System sys ~> System {|\n            sys_id: 1,\n            module: Module {|\n                m1: 10,\n                m2: 20,\n                sub: Subsystem {|\n                    s1: 30,\n                    core: Core {| cx: 40, cy: 50 |},\n                    s2: 60\n                |},\n                m3: 70\n            |},\n            sys_status: 2\n        |} >_<\n\n        mutate_core &jk sys' module's sub's core // >_<\n\n        cooked sys' sys_id +_+ sys' sys_status +_+ sys' module's m1 +_+ sys' module's m2 +_+ sys' module's m3 +_+ sys' module's sub's s1 +_+ sys' module's sub's s2 +_+ sys' module's sub's core's cx +_+ sys' module's sub's core's cy >_<\n    {owo}\n    ";

    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), Ok(358));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 9. Disjoint Multi-Level Reference Arguments in Single Call
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_disjoint_multi_level_reference_mutation() {
    let source = "\n    drip LevelD {uwu}\n        d-_-b d1 >_<\n        d-_-b d2 >_<\n    {owo}\n\n    drip LevelC {uwu}\n        d-_-b c_head >_<\n        LevelD d >_<\n        d-_-b c_tail >_<\n    {owo}\n\n    drip LevelB {uwu}\n        d-_-b b_head >_<\n        LevelC c >_<\n        d-_-b b_tail >_<\n    {owo}\n\n    drip LevelA {uwu}\n        d-_-b a_head >_<\n        LevelB b >_<\n        d-_-b a_tail >_<\n    {owo}\n\n    cook mutate_disjoint |&jk LevelD d_ref, &jk d-_-b a_head_ref, &jk d-_-b b_tail_ref| ~> d-_-b {uwu}\n        d_ref's d1 ~> 111 >_<\n        d_ref's d2 ~> 222 >_<\n        *a_head_ref ~> 333 >_<\n        *b_tail_ref ~> 444 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk LevelA obj ~> LevelA {|\n            a_head: 10,\n            b: LevelB {|\n                b_head: 20,\n                c: LevelC {|\n                    c_head: 30,\n                    d: LevelD {| d1: 40, d2: 50 |},\n                    c_tail: 60\n                |},\n                b_tail: 70\n            |},\n            a_tail: 80\n        |} >_<\n\n        mutate_disjoint &jk obj's b's c's d / &jk obj's a_head / &jk obj's b's b_tail // >_<\n\n        cooked obj's a_head +_+ obj's b's b_head +_+ obj's b's c's c_head +_+ obj's b's c's d's d1 +_+ obj's b's c's d's d2 +_+ obj's b's c's c_tail +_+ obj's b's b_tail +_+ obj's a_tail >_<\n    {owo}\n    ";

    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), Ok(1300));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 10. Repeated Deep Nested Struct Mutation in a Loop
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_cranelift_deep_nested_struct_in_loop_repeated_mutation() {
    let source = "\n    drip LevelD {uwu}\n        d-_-b d1 >_<\n        d-_-b d2 >_<\n    {owo}\n\n    drip LevelC {uwu}\n        d-_-b c_head >_<\n        LevelD d >_<\n        d-_-b c_tail >_<\n    {owo}\n\n    drip LevelB {uwu}\n        d-_-b b_head >_<\n        LevelC c >_<\n        d-_-b b_tail >_<\n    {owo}\n\n    drip LevelA {uwu}\n        d-_-b a_head >_<\n        LevelB b >_<\n        d-_-b a_tail >_<\n    {owo}\n\n    cook step_d |&jk LevelD d_ref, d-_-b inc| ~> d-_-b {uwu}\n        d_ref's d1 ~> d_ref's d1 +_+ inc >_<\n        d_ref's d2 ~> d_ref's d2 +_+ inc *_* 2 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk LevelA obj ~> LevelA {|\n            a_head: 0,\n            b: LevelB {|\n                b_head: 0,\n                c: LevelC {|\n                    c_head: 0,\n                    d: LevelD {| d1: 10, d2: 20 |},\n                    c_tail: 0\n                |},\n                b_tail: 0\n            |},\n            a_tail: 0\n        |} >_<\n\n        jk d-_-b i ~> 0 >_<\n        doomscroll i <3 5 {uwu}\n            step_d &jk obj's b's c's d / 3 // >_<\n            i ~> i +_+ 1 >_<\n        {owo}\n\n        cooked obj's b's c's d's d1 +_+ obj's b's c's d's d2 >_<\n    {owo}\n    ";

    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        assert_eq!(run_jit(source), Ok(75));
    }
}
