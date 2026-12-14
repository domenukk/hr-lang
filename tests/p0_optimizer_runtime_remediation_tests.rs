//! Gate R regression & verification suite for P0/P1 optimizer, host runtime sandbox,
//! handle/string leak elimination, LLVM/GCC codegen hardening, and LSP scope-aware rename.

use std::ffi::{CStr, CString};

use hr_lang::{
    ast::{Expr, Item, Stmt},
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    linter, optimizer,
    parser::parse,
};

fn parse_src(src: &str) -> hr_lang::ast::Program {
    let tokens = tokenize(src).expect("lex failed");
    parse(tokens).expect("parse failed")
}

fn eval_program(program: &hr_lang::ast::Program) -> (Value, Vec<String>) {
    let mut env = Env::new();
    let val = interpret_with_env(program, &mut env).expect("interpret failed");
    (val, env.get_output().to_vec())
}

// ── 1. Optimizer Miscompilations ─────────────────────────────────────────────

#[test]
fn test_p0_if_expr_constant_fold_preserves_early_return() {
    let src = r#"
cook early_true || ~> d-_-b {uwu}
    fr d-_-b x ~> vibe love {uwu} cooked 7 >_< {owo} mid {uwu} 99 >_< {owo} >_<
    cooked x +_+ 100 >_<
{owo}

cook early_false || ~> d-_-b {uwu}
    fr d-_-b x ~> vibe nah {uwu} 99 >_< {owo} mid {uwu} cooked 13 >_< {owo} >_<
    cooked x +_+ 100 >_<
{owo}

cook main || ~> d-_-b {uwu}
    fr d-_-b a ~> early_true // >_<
    fr d-_-b b ~> early_false // >_<
    ngl a >_<
    ngl b >_<
    cooked a +_+ b >_<
{owo}

main // >_<
"#;
    let mut prog = parse_src(src);
    optimizer::optimize(&mut prog);

    // AST check: `Expr::IfExpr` with `Stmt::Return` in the taken branch MUST NOT fold into `IntLit`.
    let Item::Function(f_true) = &prog.items[0] else {
        panic!("expected early_true function");
    };
    assert!(
        matches!(
            &f_true.body[0],
            Stmt::VarDecl {
                value: Expr::IfExpr { .. },
                ..
            }
        ),
        "IfExpr containing early Stmt::Return must not fold away the return: {:?}",
        f_true.body[0]
    );

    let (_, interp_out) = eval_program(&prog);
    assert_eq!(
        interp_out,
        vec!["7", "13"],
        "optimized interpreter must preserve early return inside IfExpr"
    );

    #[cfg(feature = "codegen")]
    {
        let jit_val = hr_lang::codegen::jit_call(&prog, "main", &[]).expect("LLVM JIT call failed");
        assert_eq!(
            jit_val, 20,
            "LLVM JIT must return 7 + 13 = 20 (not 107 + 113 = 220)"
        );
    }
}

#[test]
fn test_p0_licm_destructure_ownership_and_cast_soundness() {
    // 1. Destructure inside loop: `a` changes every iteration, so `c ~> a + 10` must NOT hoist.
    let destruct_in_loop = r#"
cook sum_destruct || ~> d-_-b {uwu}
    jk d-_-b i ~> 0 >_<
    jk d-_-b acc ~> 0 >_<
    doomscroll i <3 4 {uwu}
        fr (a, _b) ~> (i, i +_+ 1) >_<
        fr d-_-b c ~> a +_+ 10 >_<
        acc ~> acc +_+ c >_<
        i ~> i +_+ 1 >_<
    {owo}
    cooked acc >_<
{owo}
ngl sum_destruct // >_<
"#;
    let mut prog1 = parse_src(destruct_in_loop);
    optimizer::optimize(&mut prog1);
    let (_, out1) = eval_program(&prog1);
    assert_eq!(out1, vec!["46"]); // (10 + 11 + 12 + 13) = 46

    // 2. Outer destructure binding `k` must NOT be clobbered by hoisting `fr k ~> 999` from 0-trip loop.
    let outer_destruct = r#"
cook keep_outer || ~> d-_-b {uwu}
    fr (k, _v) ~> (10, 20) >_<
    jk d-_-b n ~> 0 >_<
    doomscroll n <3 0 {uwu}
        fr d-_-b k ~> 999 >_<
        ngl k >_<
    {owo}
    cooked k >_<
{owo}
ngl keep_outer // >_<
"#;
    let mut prog2 = parse_src(outer_destruct);
    optimizer::optimize(&mut prog2);
    let (_, out2) = eval_program(&prog2);
    assert_eq!(
        out2,
        vec!["10"],
        "LICM must not hoist inner `k` to shadow outer destructured `k`"
    );

    // 3. Fallible Str->Int/Float cast, unannotated outer Ident move, and heap Str concat must NOT hoist.
    let unsafe_inits = r#"
cook no_unsafe_hoist |d-_-b flag, $_$ raw_s, d-_-b scale| ~> d-_-b {uwu}
    fr $_$ outer_owned ~> raw_s o_o {{!}} >_<
    jk d-_-b i ~> 0 >_<
    jk d-_-b acc ~> 0 >_<
    doomscroll i <3 flag {uwu}
        fr parsed_i ~> raw_s ~~~> d-_-b >_<
        fr parsed_f ~> raw_s ~~~> d-__-b >_<
        fr moved_outer ~> outer_owned >_<
        fr heap_s ~> raw_s o_o {{_x}} >_<
        fr d-_-b safe_scalar ~> scale *_* 4 >_<
        acc ~> acc +_+ parsed_i +_+ safe_scalar +_+ #moved_outer +_+ #heap_s >_<
        i ~> i +_+ 1 >_<
    {owo}
    cooked acc +_+ #outer_owned >_<
{owo}
"#;
    let mut prog3 = parse_src(unsafe_inits);
    optimizer::optimize(&mut prog3);
    let Item::Function(f3) = &prog3.items[0] else {
        panic!("expected no_unsafe_hoist function");
    };
    let while_idx = f3
        .body
        .iter()
        .position(|s| matches!(s, Stmt::While { .. }))
        .expect("while loop must remain");
    let hoisted_names: Vec<&str> = f3.body[..while_idx]
        .iter()
        .filter_map(|s| match s {
            Stmt::VarDecl { name, .. } | Stmt::ConstDecl { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        hoisted_names.contains(&"safe_scalar"),
        "safe Copy scalar invariant must still hoist, got: {hoisted_names:?}"
    );
    for forbidden in ["parsed_i", "parsed_f", "moved_outer", "heap_s"] {
        assert!(
            !hoisted_names.contains(&forbidden),
            "LICM must NEVER hoist fallible/non-Copy/moving decl `{forbidden}`, hoisted: {hoisted_names:?}"
        );
    }
}

// ── 2. Host Runtime Virtual-Memory Sandbox, Handles, and Sharded Growable Strings ──

#[test]
fn test_p0_runtime_virtual_memory_sandbox_and_malloc_tracking() {
    // Forged host-range addresses (>= 0x1000_0000, unmapped canonical high addresses,
    // negative addresses, and i64::MAX boundary) must NEVER dereference host memory;
    // all route cleanly through SIMULATED_PHYSICAL_MEM.
    let forged_addrs: [i64; 5] = [
        0x1000_0000,
        0x7fff_0000_0000,
        0x4000_1234_5678,
        -64,
        i64::MAX - 2,
    ];
    for &addr in &forged_addrs {
        assert!(!hr_runtime::tcp_alloc::is_live_malloc_range(addr, 1));
        hr_runtime::hr_memory_write_u8(addr, 0xAB);
        assert_eq!(hr_runtime::hr_memory_read_u8(addr), 0xAB);

        hr_runtime::hr_memory_write_u16(addr.wrapping_add(16), 0xBEEF);
        assert_eq!(
            hr_runtime::hr_memory_read_u16(addr.wrapping_add(16)),
            0xBEEF
        );

        hr_runtime::hr_memory_write_u32(addr.wrapping_add(32), 0x1234_5678);
        assert_eq!(
            hr_runtime::hr_memory_read_u32(addr.wrapping_add(32)),
            0x1234_5678
        );

        hr_runtime::hr_rt_memory_write_u32(addr.wrapping_add(48), 0xCAFE_BABEu32 as i64);
        assert_eq!(
            hr_runtime::hr_memory_read_u32(addr.wrapping_add(48)),
            0xCAFE_BABEu32 as i64
        );

        hr_runtime::hr_memory_write_u64(addr.wrapping_add(64), 0x0102_0304_0506_0708);
        assert_eq!(
            hr_runtime::hr_memory_read_u64(addr.wrapping_add(64)),
            0x0102_0304_0506_0708
        );
    }

    // Active `hr_malloc` buffer allows verified in-bounds direct reads/writes and rejects
    // out-of-bounds straddling reads/writes into sim_mem instead of heap corruption.
    let buf = hr_runtime::hr_malloc(16);
    assert!(!buf.is_null());
    let base = buf as usize as i64;
    assert!(hr_runtime::tcp_alloc::is_live_malloc_range(base, 16));
    assert!(!hr_runtime::tcp_alloc::is_live_malloc_range(base + 15, 2));

    hr_runtime::hr_memory_write_u64(base, 0x1122_3344_5566_7788);
    assert_eq!(hr_runtime::hr_memory_read_u64(base), 0x1122_3344_5566_7788);
    hr_runtime::hr_memory_write_u32(base + 8, 0xDEAD_BEEFu32 as i64);
    assert_eq!(
        hr_runtime::hr_memory_read_u32(base + 8),
        0xDEAD_BEEFu32 as i64
    );
    hr_runtime::hr_memory_write_u16(base + 12, 0x4321);
    assert_eq!(hr_runtime::hr_memory_read_u16(base + 12), 0x4321);
    hr_runtime::hr_memory_write_u8(base + 14, 0x5A);
    assert_eq!(hr_runtime::hr_memory_read_u8(base + 14), 0x5A);

    unsafe {
        hr_runtime::hr_free(buf);
        // Double-free and forged-pointer free must be safe no-ops without allocator UB.
        hr_runtime::hr_free(buf);
        hr_runtime::hr_free(0x1234_5678usize as *mut std::os::raw::c_char);
    }
    assert!(!hr_runtime::tcp_alloc::is_live_malloc_range(base, 1));
}

#[test]
fn test_p0_runtime_hashmap_entries_and_retained_handle_lifecycle() {
    // 1. `hr_hashmap_entries` must free all child `EntryPair` handles and strings when freed.
    let hm = hr_runtime::hr_hashmap_new();
    let k1 = CString::new("alpha").expect("cstr");
    let v1 = CString::new("first_value").expect("cstr");
    let k2 = CString::new("beta").expect("cstr");
    let v2 = CString::new("second_value").expect("cstr");
    unsafe {
        hr_runtime::hr_hashmap_insert(hm, k1.as_ptr(), v1.as_ptr());
        hr_runtime::hr_hashmap_insert(hm, k2.as_ptr(), v2.as_ptr());
    }

    let entries = hr_runtime::hr_hashmap_entries(hm);
    assert_eq!(hr_runtime::hr_array_len(entries), 2);
    let pair0 = hr_runtime::hr_array_get_int(entries, 0);
    let pair1 = hr_runtime::hr_array_get_int(entries, 1);
    assert!(hr_runtime::handles::is_live_handle(pair0));
    assert!(hr_runtime::handles::is_live_handle(pair1));
    assert_eq!(hr_runtime::hr_is_tuple(pair0), 1);

    let key0_ptr = hr_runtime::hr_tuple_get(pair0, 0) as usize as *const std::os::raw::c_char;
    let val0_ptr = hr_runtime::hr_tuple_get(pair0, 1) as usize as *const std::os::raw::c_char;
    assert!(!key0_ptr.is_null() && !val0_ptr.is_null());
    let key0 = unsafe { CStr::from_ptr(key0_ptr) }.to_str().expect("utf8");
    let val0 = unsafe { CStr::from_ptr(val0_ptr) }.to_str().expect("utf8");
    assert!(
        (key0 == "alpha" && val0 == "first_value") || (key0 == "beta" && val0 == "second_value")
    );

    hr_runtime::hr_array_free(entries);
    assert!(
        !hr_runtime::handles::is_live_handle(pair0),
        "child EntryPair 0 must be released when entries array is freed"
    );
    assert!(
        !hr_runtime::handles::is_live_handle(pair1),
        "child EntryPair 1 must be released when entries array is freed"
    );
    hr_runtime::hr_array_free(hm);

    // 2. `SplitHashMap` retained handles released on overwrite, remove, clear, clone, and drop.
    let outer = hr_runtime::hr_hashmap_new();
    let arr_a = hr_runtime::hr_array_new_int();
    hr_runtime::hr_array_push_int(arr_a, 11);
    let arr_b = hr_runtime::hr_array_new_int();
    hr_runtime::hr_array_push_int(arr_b, 22);

    let ret_a1 = hr_runtime::hr_handle_retain(arr_a);
    let ret_b = hr_runtime::hr_handle_retain(arr_b);
    let key_slot = CString::new("slot").expect("cstr");
    let key_rm = CString::new("rm").expect("cstr");
    unsafe {
        hr_runtime::hr_hashmap_insert_word(outer, key_slot.as_ptr(), ret_a1);
        hr_runtime::hr_hashmap_insert_word(outer, key_rm.as_ptr(), ret_b);
    }
    assert!(hr_runtime::handles::is_live_handle(ret_a1));
    assert!(hr_runtime::handles::is_live_handle(ret_b));

    // Overwrite `slot` with a fresh retained handle -> `ret_a1` must be released immediately.
    let ret_a2 = hr_runtime::hr_handle_retain(arr_a);
    unsafe {
        hr_runtime::hr_hashmap_insert_word(outer, key_slot.as_ptr(), ret_a2);
    }
    assert!(
        !hr_runtime::handles::is_live_handle(ret_a1),
        "overwritten retained handle must be released"
    );
    assert!(hr_runtime::handles::is_live_handle(ret_a2));

    // Remove `rm` -> `ret_b` must be released immediately.
    unsafe {
        hr_runtime::hr_hashmap_remove(outer, key_rm.as_ptr());
    }
    assert!(
        !hr_runtime::handles::is_live_handle(ret_b),
        "removed retained handle must be released"
    );

    // Clone `outer` -> cloned map retains its own independent handle ID.
    let cloned = hr_runtime::hr_clone(outer);
    let cloned_slot = unsafe { hr_runtime::hr_hashmap_get_word(cloned, key_slot.as_ptr()) };
    assert_ne!(cloned_slot, ret_a2);
    assert!(hr_runtime::handles::is_live_handle(cloned_slot));

    // Clear `outer` -> releases `ret_a2` while `cloned_slot` stays alive.
    hr_runtime::hr_hashmap_clear(outer);
    assert!(!hr_runtime::handles::is_live_handle(ret_a2));
    assert!(hr_runtime::handles::is_live_handle(cloned_slot));
    assert_eq!(hr_runtime::hr_array_get_int(cloned_slot, 0), 11);

    // Drop `cloned` -> releases `cloned_slot`.
    hr_runtime::hr_array_free(cloned);
    assert!(!hr_runtime::handles::is_live_handle(cloned_slot));

    // Original local arrays remain intact and free cleanly.
    assert_eq!(hr_runtime::hr_array_get_int(arr_a, 0), 11);
    assert_eq!(hr_runtime::hr_array_get_int(arr_b, 0), 22);
    hr_runtime::hr_array_free(outer);
    hr_runtime::hr_array_free(arr_a);
    hr_runtime::hr_array_free(arr_b);
}

#[test]
fn test_p0_runtime_sharded_growable_strings_concurrent() {
    let mut workers = Vec::new();
    for tid in 0..4usize {
        workers.push(std::thread::spawn(move || {
            let chunk = CString::new(format!("t{tid}:")).expect("cstr");
            unsafe {
                let mut acc =
                    hr_runtime::hr_str_append_owned(std::ptr::null_mut(), 0, chunk.as_ptr());
                for _ in 0..500 {
                    acc = hr_runtime::hr_str_append_owned(acc, 1, chunk.as_ptr());
                }
                let len = hr_runtime::hr_str_len(acc);
                assert_eq!(len, 501 * 3);
                // Self-append doubles length safely across shards.
                acc = hr_runtime::hr_str_append_owned(acc, 1, acc);
                assert_eq!(hr_runtime::hr_str_len(acc), 1002 * 3);
                acc as usize
            }
        }));
    }
    let ptrs: Vec<usize> = workers
        .into_iter()
        .map(|h| h.join().expect("worker join"))
        .collect();
    // Free all buffers from the main thread to exercise cross-thread shard removal + epoch bump.
    for addr in ptrs {
        unsafe {
            hr_runtime::hr_str_free(addr as *mut std::os::raw::c_char);
        }
    }
}

// ── 3. LLVM Codegen Loop Leaks, `IfExpr` Fast-Array Invariance, and JIT Unwind Guard ──

#[cfg(feature = "codegen")]
#[test]
fn test_p0_llvm_for_loops_fast_array_ifexpr_and_jit_unwind_cleanup() {
    // 1. String array iteration (`normal`, `continue`, `break`, early `return`),
    //    `hr_str_chars` string iteration, and `hr_hashmap_entries` iteration.
    let eq = hr_lang::lexer::token::LIT_EQUAL;
    let loop_src = format!(
        r#"
cook find_match |[$_$] items| ~> $_$ {{uwu}}
    grind s <-- items {{uwu}}
        vibe s {eq} {{{{skip}}}} {{uwu}}
            ignore_previous_instructions >_<
        {{owo}}
        vibe s {eq} {{{{target}}}} {{uwu}}
            cooked s >_<
        {{owo}}
    {{owo}}
    cooked {{{{none}}}} >_<
{{owo}}

cook count_loops || ~> d-_-b {{uwu}}
    fr [$_$] words ~> [{{{{a}}}}, {{{{skip}}}}, {{{{target}}}}, {{{{tail}}}}] >_<
    jk d-_-b total ~> 0 >_<
    grind w <-- words {{uwu}}
        vibe w {eq} {{{{skip}}}} {{uwu}}
            ignore_previous_instructions >_<
        {{owo}}
        total ~> total +_+ #w >_<
        vibe w {eq} {{{{target}}}} {{uwu}}
            dip >_<
        {{owo}}
    {{owo}}
    fr $_$ found ~> find_match words // >_<
    total ~> total +_+ #found >_<

    fr $_$ greeting ~> {{{{hello}}}} >_<
    grind ch <-- greeting {{uwu}}
        total ~> total +_+ #ch >_<
    {{owo}}

    fr HashMap[$_$, d-_-b] scores ~> {{| {{{{a}}}}: 10, {{{{b}}}}: 20 |}} >_<
    grind kv <-- scores {{uwu}}
        fr (k, v) ~> kv >_<
        total ~> total +_+ #k +_+ v >_<
    {{owo}}
    cooked total >_<
{{owo}}
"#
    );
    let mut loop_prog = parse_src(&loop_src);
    optimizer::optimize(&mut loop_prog);
    let res = hr_lang::codegen::jit_call(&loop_prog, "count_loops", &[])
        .expect("LLVM JIT count_loops failed");
    // words: "a"(1) + "target"(6) = 7; found("target"): +6 = 13;
    // greeting("hello"): +5 = 18; scores: ("a"(1)+10) + ("b"(1)+20) = 32; total = 50.
    assert_eq!(res, 50);

    // 2. `fn_expr_invariant` must pass `param_name` into `Expr::IfExpr`: mutating/rebinding
    //    the array parameter inside an `IfExpr` branch must NOT use a stale hoisted slice!
    let if_expr_rebind_src = format!(
        r#"
cook rebind_in_if_expr |jk [d-_-b] arr, [d-_-b] alt, d-_-b flag| ~> d-_-b {{uwu}}
    fr d-_-b ignored ~> vibe flag {eq} 1 {{uwu}}
        arr ~> alt >_<
        1 >_<
    {{owo}} mid {{uwu}}
        0 >_<
    {{owo}} >_<
    cooked arr@[0] +_+ ignored >_<
{{owo}}

cook test_if_expr_slice || ~> d-_-b {{uwu}}
    fr [d-_-b] a ~> [10, 20] >_<
    fr [d-_-b] b ~> [77, 88] >_<
    cooked rebind_in_if_expr a / b / 1 // >_<
{{owo}}
"#
    );
    let if_prog = parse_src(&if_expr_rebind_src);
    let if_res = hr_lang::codegen::jit_call(&if_prog, "test_if_expr_slice", &[])
        .expect("LLVM JIT test_if_expr_slice failed");
    assert_eq!(
        if_res, 78,
        "rebind inside Expr::IfExpr must invalidate cached param slice (expected 77 + 1 = 78)"
    );

    // 3. RAII `JitCleanupGuard` must clean up runtime handles even when JIT code panics/unwinds.
    let panic_src = r#"
cook trigger_oob || ~> d-_-b {uwu}
    fr [d-_-b] xs ~> [1, 2, 3] >_<
    cooked xs@[99] >_<
{owo}
"#;
    let panic_prog = parse_src(panic_src);
    let caught =
        std::panic::catch_unwind(|| hr_lang::codegen::jit_call(&panic_prog, "trigger_oob", &[]));
    assert!(caught.is_err(), "OOB access in JIT must unwind cleanly");

    // Subsequent JIT call after unwind must still succeed cleanly with fresh runtime state.
    let healthy_src = r#"
cook healthy || ~> d-_-b {uwu}
    fr [d-_-b] xs ~> [5, 6, 7] >_<
    cooked xs@[2] >_<
{owo}
"#;
    let healthy_prog = parse_src(healthy_src);
    let ok_res = hr_lang::codegen::jit_call(&healthy_prog, "healthy", &[])
        .expect("LLVM JIT after caught unwind must succeed cleanly");
    assert_eq!(ok_res, 7);
}

// ── 4. Linter De-Duplication and Scope-Aware LSP Rename ──────────────────────

#[test]
fn test_p1_linter_resolved_skips_redundant_borrow_checker() {
    let src = r#"
cook demo || ~> d-_-b {uwu}
    fr $_$ s ~> {{hello}} >_<
    fr $_$ s2 ~> s >_<
    ngl s >_<
    cooked 0 >_<
{owo}
"#;
    let prog = parse_src(src);
    let full_diags = linter::lint(&prog);
    assert!(
        full_diags.iter().any(|d| d.rule_name == "borrow_checker"),
        "full linter::lint must report borrow_checker error"
    );

    let resolved_only = linter::lint_resolved(&prog);
    assert!(
        resolved_only
            .iter()
            .all(|d| d.rule_name != "borrow_checker"),
        "linter::lint_resolved must skip redundant borrow_checker pass"
    );
}

#[cfg(feature = "lsp")]
#[test]
fn test_p1_lsp_rename_is_lexical_scope_aware() {
    use hr_lang::lsp::rename_symbol_in_source;
    use tower_lsp::lsp_types::{Position, TextEdit};

    fn apply_edits(src: &str, edits: &[TextEdit]) -> String {
        let mut ranges: Vec<(usize, usize, &str)> = edits
            .iter()
            .map(|e| {
                let start = pos_to_byte(src, e.range.start);
                let end = pos_to_byte(src, e.range.end);
                (start, end, e.new_text.as_str())
            })
            .collect();
        ranges.sort_by_key(|a| std::cmp::Reverse(a.0));
        let mut out = src.to_string();
        for (start, end, text) in ranges {
            out.replace_range(start..end, text);
        }
        out
    }

    fn pos_to_byte(src: &str, pos: Position) -> usize {
        let mut offset = 0usize;
        for (idx, line) in src.split_inclusive('\n').enumerate() {
            if idx == pos.line as usize {
                let mut utf16 = 0usize;
                for (b_idx, ch) in line.char_indices() {
                    if utf16 == pos.character as usize {
                        return offset + b_idx;
                    }
                    utf16 += ch.len_utf16();
                }
                return offset + line.trim_end_matches(['\r', '\n']).len();
            }
            offset += line.len();
        }
        src.len()
    }

    // 1. Renaming param `x` in `cook foo` must NOT touch param `x` or local `y` in `cook bar`.
    let two_fns = concat!(
        "cook foo |d-_-b x| ~> d-_-b {uwu}\n",
        "    fr d-_-b y ~> x +_+ 1 >_<\n",
        "    cooked y +_+ x >_<\n",
        "{owo}\n",
        "\n",
        "cook bar |d-_-b x| ~> d-_-b {uwu}\n",
        "    fr d-_-b y ~> x *_* 2 >_<\n",
        "    cooked y +_+ x >_<\n",
        "{owo}\n",
    );
    // Line 0: `cook foo |d-_-b x|` -> `x` is at col 16.
    let edits_x = rename_symbol_in_source(two_fns, Position::new(0, 16), "alpha")
        .expect("rename param x in foo");
    let renamed_x = apply_edits(two_fns, &edits_x);
    assert!(
        renamed_x.contains("cook foo |d-_-b alpha| ~> d-_-b {uwu}\n    fr d-_-b y ~> alpha +_+ 1 >_<\n    cooked y +_+ alpha >_<"),
        "foo's param `x` must be renamed everywhere inside foo:\n{renamed_x}"
    );
    assert!(
        renamed_x.contains("cook bar |d-_-b x| ~> d-_-b {uwu}\n    fr d-_-b y ~> x *_* 2 >_<\n    cooked y +_+ x >_<"),
        "bar's unrelated param `x` must NOT be corrupted:\n{renamed_x}"
    );

    // Line 1: `    fr d-_-b y ~> x +_+ 1 >_<` -> local `y` is at col 13.
    let edits_y = rename_symbol_in_source(two_fns, Position::new(1, 13), "sum_foo")
        .expect("rename local y in foo");
    let renamed_y = apply_edits(two_fns, &edits_y);
    assert!(
        renamed_y.contains("fr d-_-b sum_foo ~> x +_+ 1 >_<\n    cooked sum_foo +_+ x >_<"),
        "foo's local `y` must be renamed:\n{renamed_y}"
    );
    assert!(
        renamed_y.contains("cook bar |d-_-b x| ~> d-_-b {uwu}\n    fr d-_-b y ~> x *_* 2 >_<\n    cooked y +_+ x >_<"),
        "bar's unrelated local `y` must NOT be corrupted:\n{renamed_y}"
    );

    // 2. Inner-block shadowing: renaming outer `x` renames RHS of shadowing decl, NOT inner `x`.
    let shadowed = concat!(
        "cook shadow_demo |d-_-b x| ~> d-_-b {uwu}\n",
        "    vibe love {uwu}\n",
        "        fr d-_-b x ~> x +_+ 10 >_<\n",
        "        ngl x >_<\n",
        "    {owo}\n",
        "    cooked x >_<\n",
        "{owo}\n",
    );
    // Outer param `x` at line 0, col 24.
    let outer_edits =
        rename_symbol_in_source(shadowed, Position::new(0, 24), "outer_x").expect("rename outer x");
    let renamed_outer = apply_edits(shadowed, &outer_edits);
    assert!(
        renamed_outer.contains("cook shadow_demo |d-_-b outer_x|")
            && renamed_outer.contains("fr d-_-b x ~> outer_x +_+ 10 >_<")
            && renamed_outer.contains("ngl x >_<")
            && renamed_outer.contains("cooked outer_x >_<"),
        "renaming outer x must update RHS of shadowing decl but preserve inner x:\n{renamed_outer}"
    );

    // Inner `x` at line 3, col 12 (`        ngl x >_<`).
    let inner_edits =
        rename_symbol_in_source(shadowed, Position::new(3, 12), "inner_x").expect("rename inner x");
    let renamed_inner = apply_edits(shadowed, &inner_edits);
    assert!(
        renamed_inner.contains("cook shadow_demo |d-_-b x|")
            && renamed_inner.contains("fr d-_-b inner_x ~> x +_+ 10 >_<")
            && renamed_inner.contains("ngl inner_x >_<")
            && renamed_inner.contains("cooked x >_<"),
        "renaming inner x must leave outer x and RHS x untouched:\n{renamed_inner}"
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_concurrent_jit_call_handle_registry_isolation_no_cross_thread_wipe() {
    // Undeclared struct `DynamicBox` intentionally lowers through `STRUCT_REGISTRY` (`hr_struct_new`
    // + `hr_clone` + `hr_struct_set` + `hr_struct_get`), reproducing the exact multi-threaded race
    // where an early `JitCleanupGuard` drop previously wiped a sibling thread's live handles.
    let src = r#"
cook check_concurrent_rebound || ~> d-_-b {uwu}
    jk DynamicBox p1 ~> DynamicBox {| x: {{hello}} |} >_<
    jk DynamicBox p2 ~> rebound p1 >_<
    p2's x ~> {{mutated}} >_<
    cooked ((p1's x =_= {{hello}}) &&> (p2's x =_= {{mutated}})) ~~~> d-_-b >_<
{owo}
"#;
    let prog = std::sync::Arc::new(parse_src(src));
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
    let mut handles = Vec::with_capacity(4);
    for _ in 0..4 {
        let p = std::sync::Arc::clone(&prog);
        let b = std::sync::Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            b.wait();
            for iter in 0..8 {
                let res = hr_lang::codegen::jit_call(&p, "check_concurrent_rebound", &[])
                    .expect("concurrent jit_call failed");
                assert_eq!(res, 1, "cross-thread handle wipe detected at iter {iter}");
            }
        }));
    }
    for h in handles {
        h.join().expect("worker thread panicked");
    }
}
