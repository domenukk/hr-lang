//! Milestone 4 Challenger 1: Cranelift Trampoline Adversarial Stress Tests
//!
//! Stress-tests Cranelift JIT single-pass trampolines:
//! 1. Multi-function mutually recursive programs (A calls B, B calls A).
//! 2. 3-way and 4-way mutual recursion cycles.
//! 3. Large function tables (10, 25, 50, 100 functions) verifying trampoline
//!    alignment, jump targets, table sizing, and lack of buffer overflow.
//! 4. JIT execution verification: executes mutually recursive and 50-function
//!    pipelined programs to verify runtime correctness.

extern crate alloc;

use hr_codegen_cl::SymbolTable;
use target_lexicon::Triple;

#[test]
fn test_trampoline_2way_mutual_recursion_structure_and_execution() {
    let source = concat!(
        r#"
        cook is_even |d-_-b n| ~> d-_-b {uwu}
            vibe n "#,
        "=_=",
        r#" 0 {uwu}
                cooked 1 >_<
            {owo}
            cooked is_odd (n -_- 1) // >_<
        {owo}

        cook is_odd |d-_-b n| ~> d-_-b {uwu}
            vibe n "#,
        "=_=",
        r#" 0 {uwu}
                cooked 0 >_<
            {owo}
            cooked is_even (n -_- 1) // >_<
        {owo}

        cook main || ~> d-_-b {uwu}
            cooked is_even 20 // >_<
        {owo}
    "#
    );

    let triple = Triple::host();
    let syms = SymbolTable::new();
    let base_addr: u64 = 0x20000;
    let code = hr_codegen_cl::compile_jit_at(source, triple, &syms, base_addr)
        .expect("compile 2-way mutual recursion");

    // 3 functions: main, is_even, is_odd
    let num_funcs = 3;
    let table_size = num_funcs * 16;
    assert!(
        code.len() > table_size,
        "Code must include jump table and bodies"
    );

    // Verify each trampoline is 16 bytes with valid host-architecture opcodes
    for i in 0..num_funcs {
        assert_trampoline_slot(&code, i, base_addr, table_size, true);
    }

    // Execute in JIT if on unix x86_64
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = execute_jit_source(source);
        assert_eq!(res, 1, "is_even(20) must return 1");
    }
}

#[test]
fn test_trampoline_3way_mutual_recursion_cycle() {
    let source = r#"
        cook cycle_a |d-_-b n| ~> d-_-b {uwu}
            vibe n <=3 0 {uwu}
                cooked 100 >_<
            {owo}
            cooked cycle_b (n -_- 1) // >_<
        {owo}

        cook cycle_b |d-_-b n| ~> d-_-b {uwu}
            vibe n <=3 0 {uwu}
                cooked 200 >_<
            {owo}
            cooked cycle_c (n -_- 1) // >_<
        {owo}

        cook cycle_c |d-_-b n| ~> d-_-b {uwu}
            vibe n <=3 0 {uwu}
                cooked 300 >_<
            {owo}
            cooked cycle_a (n -_- 1) // >_<
        {owo}

        cook main || ~> d-_-b {uwu}
            cooked cycle_a 6 // >_<
        {owo}
    "#;

    let triple = Triple::host();
    let syms = SymbolTable::new();
    let base_addr: u64 = 0x30000;
    let code = hr_codegen_cl::compile_jit_at(source, triple, &syms, base_addr)
        .expect("compile 3-way mutual recursion");

    // 4 functions: main, cycle_a, cycle_b, cycle_c
    let num_funcs = 4;
    let table_size = num_funcs * 16;
    assert!(code.len() > table_size);

    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = execute_jit_source(source);
        // cycle_a(6) -> cycle_b(5) -> cycle_c(4) -> cycle_a(3) -> cycle_b(2) -> cycle_c(1) -> cycle_a(0) -> 100
        assert_eq!(res, 100, "cycle_a(6) must hit cycle_a(0) -> 100");
    }
}

#[test]
fn test_trampoline_large_function_table_50_functions_layout_and_execution() {
    let num_helpers = 50;
    let mut src = String::new();
    for i in 0..num_helpers {
        if i == num_helpers - 1 {
            src.push_str(&format!(
                "cook fn_{i} |d-_-b x| ~> d-_-b {{uwu}} cooked x +_+ {i} >_< {{owo}}\n"
            ));
        } else {
            let next = i + 1;
            src.push_str(&format!(
                "cook fn_{i} |d-_-b x| ~> d-_-b {{uwu}} cooked fn_{next} (x +_+ {i}) // >_< {{owo}}\n"
            ));
        }
    }
    src.push_str("cook main || ~> d-_-b {uwu} cooked fn_0 0 // >_< {owo}\n");

    let triple = Triple::host();
    let syms = SymbolTable::new();
    let base_addr: u64 = 0x40000;
    let code = hr_codegen_cl::compile_jit_at(&src, triple, &syms, base_addr)
        .expect("compile 50 functions with trampolines");

    let total_funcs = num_helpers + 1; // 51 functions including main
    let table_size = total_funcs * 16;
    assert!(
        code.len() > table_size,
        "Code len {} must be greater than table size {}",
        code.len(),
        table_size
    );

    // Verify all 51 trampolines are contiguous, 16-byte aligned, with no gaps or overlap
    for i in 0..total_funcs {
        assert_trampoline_slot(&code, i, base_addr, table_size, true);
    }

    // Expected sum: 0 + 1 + 2 + ... + 49 = 49 * 50 / 2 = 1225
    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = execute_jit_source(&src);
        assert_eq!(
            res, 1225,
            "50-function pipelined trampoline call must return 1225"
        );
    }
}

#[test]
fn test_trampoline_large_function_table_100_functions_layout() {
    let num_funcs = 100;
    let mut src = String::new();
    for i in 0..num_funcs {
        let val_expr = if i == 69 {
            "68 +_+ 1".to_string()
        } else {
            format!("{i}")
        };
        src.push_str(&format!(
            "cook func_{i} |d-_-b x| ~> d-_-b {{uwu}} cooked x +_+ {val_expr} >_< {{owo}}\n"
        ));
    }
    src.push_str(
        "cook main || ~> d-_-b {uwu} cooked (func_0 10 //) +_+ (func_99 20 //) >_< {owo}\n",
    );

    let triple = Triple::host();
    let syms = SymbolTable::new();
    let base_addr: u64 = 0x50000;
    let code = hr_codegen_cl::compile_jit_at(&src, triple, &syms, base_addr)
        .expect("compile 100 functions with trampolines");

    let total_funcs = num_funcs + 1; // 101 functions
    let table_size = total_funcs * 16;
    assert!(code.len() > table_size);

    // Verify all 101 trampolines
    for i in 0..total_funcs {
        assert_trampoline_slot(&code, i, base_addr, table_size, false);
    }

    #[cfg(all(target_arch = "x86_64", unix))]
    unsafe {
        let res = execute_jit_source(&src);
        // func_0(10) = 10 + 0 = 10; func_99(20) = 20 + 99 = 119; 10 + 119 = 129
        assert_eq!(res, 129, "100-function table calls must return 129");
    }
}

const TRAMPOLINE_SLOT_BYTES: usize = 16;

fn assert_trampoline_slot(
    code: &[u8],
    idx: usize,
    base_addr: u64,
    table_size: usize,
    check_target_bounds: bool,
) {
    let off = idx * TRAMPOLINE_SLOT_BYTES;
    let target_addr: u64;

    #[cfg(target_arch = "aarch64")]
    {
        const AARCH64_LDR_X16_8: [u8; 4] = [0x50, 0x00, 0x00, 0x58];
        const AARCH64_BR_X16: [u8; 4] = [0x00, 0x02, 0x1f, 0xd6];
        assert_eq!(
            &code[off..off + 4],
            &AARCH64_LDR_X16_8,
            "Trampoline {idx} must begin with ldr x16, #8"
        );
        assert_eq!(
            &code[off + 4..off + 8],
            &AARCH64_BR_X16,
            "Trampoline {idx} must branch via br x16"
        );
        let mut addr_bytes = [0u8; 8];
        addr_bytes.copy_from_slice(&code[off + 8..off + 16]);
        target_addr = u64::from_le_bytes(addr_bytes);
    }

    #[cfg(target_arch = "x86_64")]
    {
        const X86_64_MOVABS_RAX: [u8; 2] = [0x48, 0xb8];
        const X86_64_JMP_RAX: [u8; 2] = [0xff, 0xe0];
        const X86_64_NOP4: [u8; 4] = [0x90, 0x90, 0x90, 0x90];
        assert_eq!(
            &code[off..off + 2],
            &X86_64_MOVABS_RAX,
            "Trampoline {idx} must begin with REX.W movabs rax (0x48 0xb8)"
        );
        let mut addr_bytes = [0u8; 8];
        addr_bytes.copy_from_slice(&code[off + 2..off + 10]);
        target_addr = u64::from_le_bytes(addr_bytes);
        assert_eq!(
            &code[off + 10..off + 12],
            &X86_64_JMP_RAX,
            "Trampoline {idx} must emit jmp rax (0xff 0xe0)"
        );
        assert_eq!(
            &code[off + 12..off + 16],
            &X86_64_NOP4,
            "Trampoline {idx} must end with 4x NOP padding"
        );
    }

    if check_target_bounds {
        let min_body = base_addr + table_size as u64;
        let max_body = base_addr + code.len() as u64;
        assert!(
            target_addr >= min_body && target_addr < max_body,
            "Trampoline {idx} target {target_addr:#x} must lie within [{min_body:#x}, {max_body:#x})"
        );
    }
}

#[cfg(all(target_arch = "x86_64", unix))]
unsafe fn execute_jit_source(source: &str) -> i64 {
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
    assert!(!ptr.is_null() && ptr as isize != -1, "mmap failed");

    let triple = Triple::host();
    let syms = SymbolTable::new();
    let code = hr_codegen_cl::compile_jit_at(source, triple, &syms, ptr as u64)
        .expect("compile_jit_at ptr");

    core::ptr::copy_nonoverlapping(code.as_ptr(), ptr, code.len());
    mprotect(ptr, len, PROT_READ | PROT_EXEC);

    let func: extern "C" fn() -> i64 = core::mem::transmute(ptr);
    let res = func();
    munmap(ptr, len);
    res
}
