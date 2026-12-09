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
fn test_adversarial_single_deref_field_access() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Point pt ~> Point {| x: 42, y: 100 |} >_<\n        fr r ~> &jk pt >_<\n        (*r)'s y ~> 250 >_<\n        cooked (*r)'s x +_+ (*r)'s y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        assert_eq!(res, 292);
    }
}

#[test]
fn test_adversarial_chained_deref_field_read() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 42, y: 100 |} >_<\n        jk r ~> &jk pt >_<\n        jk rr ~> &jk r >_<\n        cooked (**rr)'s x +_+ (**rr)'s y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        assert_eq!(res, 142);
    }
}

#[test]
fn test_var_a_point_pt_jk_r_jk_rr() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Point pt ~> Point {| x: 42, y: 100 |} >_<\n        jk r ~> &jk pt >_<\n        jk rr ~> &jk r >_<\n        cooked (**rr)'s x +_+ (**rr)'s y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        assert_eq!(res, 142);
    }
}

#[test]
fn test_var_b_jk_pt_d_r_jk_rr() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 42, y: 100 |} >_<\n        fr r ~> &pt >_<\n        jk rr ~> &r >_<\n        cooked (**rr)'s x +_+ (**rr)'s y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        assert_eq!(res, 142);
    }
}

#[test]
fn test_var_c_jk_pt_jk_r_d_rr() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 42, y: 100 |} >_<\n        jk r ~> &jk pt >_<\n        fr rr ~> &jk r >_<\n        cooked (**rr)'s x +_+ (**rr)'s y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        assert_eq!(res, 142);
    }
}

#[test]
fn test_all_d_point_pt_d_r_d_rr() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        fr Point pt ~> Point {| x: 42, y: 100 |} >_<\n        fr r ~> &pt >_<\n        fr rr ~> &r >_<\n        cooked (**rr)'s x +_+ (**rr)'s y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        assert_eq!(res, 142);
    }
}

#[test]
fn test_adversarial_shared_field_names_different_offsets() {
    let source = "\n    drip NodeA {uwu}\n        d-_-b id >_<\n        d-_-b val >_<\n    {owo}\n\n    drip NodeB {uwu}\n        d-_-b extra >_<\n        d-_-b id >_<\n        d-_-b val >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk NodeA a ~> NodeA {| id: 10, val: 20 |} >_<\n        jk NodeB b ~> NodeB {| extra: 100, id: 200, val: 300 |} >_<\n        fr ra ~> &jk a >_<\n        fr rb ~> &jk b >_<\n        (*ra)'s val ~> 77 >_<\n        (*rb)'s val ~> 888 >_<\n        cooked (*ra)'s val +_+ (*rb)'s val +_+ (*ra)'s id +_+ (*rb)'s id >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        assert_eq!(res, 1175);
    }
}

#[test]
fn test_adversarial_chained_deref_fn_param() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook get_field |&jk &jk Point rr| ~> d-_-b {uwu}\n        cooked (**rr)'s x +_+ (**rr)'s y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Point pt ~> Point {| x: 50, y: 150 |} >_<\n        jk r ~> &jk pt >_<\n        fr rr ~> &jk r >_<\n        cooked get_field rr // >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        assert_eq!(res, 200);
    }
}

#[test]
fn test_adversarial_three_structs_shared_fields_different_offsets() {
    let source = "\n    drip Alpha {uwu}\n        d-_-b id >_<\n        d-_-b a_val >_<\n    {owo}\n\n    drip Beta {uwu}\n        d-_-b b_pad >_<\n        d-_-b id >_<\n        d-_-b b_val >_<\n    {owo}\n\n    drip Gamma {uwu}\n        d-_-b c_pad1 >_<\n        d-_-b c_pad2 >_<\n        d-_-b id >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Alpha a ~> Alpha {| id: 10, a_val: 20 |} >_<\n        jk Beta b ~> Beta {| b_pad: 100, id: 200, b_val: 300 |} >_<\n        jk Gamma g ~> Gamma {| c_pad1: 1000, c_pad2: 2000, id: 3000 |} >_<\n        fr ra ~> &jk a >_<\n        fr rb ~> &jk b >_<\n        fr rg ~> &jk g >_<\n        (*ra)'s id ~> 11 >_<\n        (*rb)'s id ~> 222 >_<\n        (*rg)'s id ~> 3333 >_<\n        cooked (*ra)'s id +_+ (*rb)'s id +_+ (*rg)'s id +_+ (*ra)'s a_val +_+ (*rb)'s b_val +_+ (*rg)'s c_pad1 >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // 11 + 222 + 3333 + 20 + 300 + 1000 = 4886
        assert_eq!(res, 4886);
    }
}

#[test]
fn test_adversarial_shared_field_arrow_access_on_reference() {
    let source = "\n    drip Alpha {uwu}\n        d-_-b id >_<\n        d-_-b a_val >_<\n    {owo}\n\n    drip Beta {uwu}\n        d-_-b b_pad >_<\n        d-_-b id >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Alpha a ~> Alpha {| id: 7, a_val: 8 |} >_<\n        jk Beta b ~> Beta {| b_pad: 90, id: 100 |} >_<\n        fr ra ~> &jk a >_<\n        fr rb ~> &jk b >_<\n        ra's id ~> 17 >_<\n        rb's id ~> 200 >_<\n        cooked ra's id +_+ rb's id >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        assert_eq!(res, 217);
    }
}

#[test]
fn test_adversarial_nested_struct_field_access() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n        jk r ~> &jk obj >_<\n        cooked (*r)'s inner's a +_+ (*r)'s footer >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        assert_eq!(res, 60);
    }
}

#[test]
fn test_adversarial_nested_struct_field_mutation() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n        jk r ~> &jk obj >_<\n        (*r)'s inner's a ~> 222 >_<\n        (*r)'s inner's b ~> 333 >_<\n        (*r)'s footer ~> 444 >_<\n        fr sum_r ~> (*r)'s inner's a +_+ (*r)'s inner's b +_+ (*r)'s footer >_<\n        cooked sum_r +_+ obj's header >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // 222 + 333 + 444 + 10 = 1009
        assert_eq!(res, 1009);
    }
}

#[test]
fn test_adversarial_triple_chained_deref_struct_field() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 10, y: 20 |} >_<\n        jk r1 ~> &jk pt >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n        (***r3)'s x ~> 777 >_<\n        cooked (***r3)'s x +_+ (***r3)'s y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        assert_eq!(res, 797);
    }
}

#[test]
fn test_adversarial_shared_field_in_functions() {
    let source = "\n    drip Alpha {uwu}\n        d-_-b id >_<\n        d-_-b val >_<\n    {owo}\n\n    drip Beta {uwu}\n        d-_-b pad >_<\n        d-_-b id >_<\n        d-_-b val >_<\n    {owo}\n\n    cook mutate_alpha |&jk Alpha a| ~> d-_-b {uwu}\n        (*a)'s id ~> 100 >_<\n        (*a)'s val ~> 200 >_<\n        cooked (*a)'s id +_+ (*a)'s val >_<\n    {owo}\n\n    cook mutate_beta |&jk Beta b| ~> d-_-b {uwu}\n        (*b)'s id ~> 1000 >_<\n        (*b)'s val ~> 2000 >_<\n        cooked (*b)'s id +_+ (*b)'s val >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk Alpha a ~> Alpha {| id: 1, val: 2 |} >_<\n        jk Beta b ~> Beta {| pad: 999, id: 3, val: 4 |} >_<\n        fr d-_-b sum_a ~> mutate_alpha &jk a // >_<\n        fr d-_-b sum_b ~> mutate_beta &jk b // >_<\n        cooked sum_a +_+ sum_b +_+ a's id +_+ b's pad >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        // sum_a = 300, sum_b = 3000, a->id = 100, b->pad = 999
        // total = 300 + 3000 + 100 + 999 = 4399
        assert_eq!(res, 4399);
    }
}

#[test]
fn test_adversarial_chained_deref_field_mutation() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 10, y: 20 |} >_<\n        jk r ~> &jk pt >_<\n        jk rr ~> &jk r >_<\n        (**rr)'s x ~> 99 >_<\n        (**rr)'s y ~> 88 >_<\n        cooked pt's x +_+ pt's y >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        assert_eq!(res, 187);
    }
}

#[test]
fn test_adversarial_nested_struct_ref_field_mutation() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b header >_<\n        &jk Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk inn ~> Inner {| a: 20, b: 30 |} >_<\n        jk obj ~> Outer {| header: 10, inner: &jk inn, footer: 40 |} >_<\n        jk r ~> &jk obj >_<\n        (*r)'s inner's a ~> 222 >_<\n        (*r)'s inner's b ~> 333 >_<\n        (*r)'s footer ~> 444 >_<\n        fr sum_r ~> (*r)'s inner's a +_+ (*r)'s inner's b +_+ (*r)'s footer >_<\n        cooked sum_r +_+ obj's header >_<\n    {owo}\n    ";
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = run_jit(source).expect("JIT run must succeed");
        assert_eq!(res, 1009);
    }
}
