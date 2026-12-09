//! Release-readiness behavioral regression tests covering interpreter deadlock safety,
//! runtime FFI memory safety, static-analysis soundness, lexer template braces,
//! WebAssembly bounds trapping, and CLI safety guards.

use std::{
    ffi::{CStr, CString},
    os::raw::c_char,
    process::Command,
    sync::{Arc, Barrier, Mutex},
    time::Duration,
};

use hr_lang::{
    interpreter::{interpret, value::Value},
    lexer::{token::TokenKind, tokenize},
    parser::parse,
    types, wasm_codegen,
};
use rustc_hash::FxHashMap;

fn check_hr(src: &str) -> Result<(), String> {
    let tokens = tokenize(src).map_err(|e| format!("{e:?}"))?;
    let prog = parse(tokens).map_err(|e| format!("{e:?}"))?;
    types::check(&prog).map_err(|e| format!("{e:?}"))?;
    hr_lang::consent::check_consent(&prog).map_err(|e| format!("{e:?}"))?;
    hr_lang::borrow_checker::check_program(&prog).map_err(|e| format!("{e:?}"))?;
    Ok(())
}

#[test]
fn test_release_reg_self_equality_no_deadlock_and_nan_semantics() {
    let src = "
fr a ~> [1, 2, 3] >_<
fr m ~> {| {{k}}: 7 |} >_<
ngl (a =_= a) >_<
ngl (m =_= m) >_<
";
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let tokens = tokenize(src).expect("lex");
        let prog = parse(tokens).expect("parse");
        let mut env = hr_lang::interpreter::env::Env::new();
        hr_lang::interpreter::interpret_with_env(&prog, &mut env).expect("interpret");
        tx.send(env.get_output().to_vec())
            .expect("send test output");
    });
    let output = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("self-equality must not deadlock");
    assert_eq!(output, vec!["love", "love"]);

    // NaN inside a self-compared array must remain unequal (`NaN != NaN`).
    let nan_arr = Value::Array(Arc::new(Mutex::new(vec![Value::Float(f64::NAN)])));
    assert!(!nan_arr.is_equal(&nan_arr));

    // Concurrent opposite-order equality (`a == b` vs `b == a`) must not AB-BA deadlock.
    let a = Value::Array(Arc::new(Mutex::new(vec![Value::Int(1), Value::Int(2)])));
    let b = Value::Array(Arc::new(Mutex::new(vec![Value::Int(1), Value::Int(2)])));
    let mut ma = FxHashMap::default();
    ma.insert("x".to_string(), Value::Int(9));
    let mut mb = FxHashMap::default();
    mb.insert("x".to_string(), Value::Int(9));
    let hm_a = Value::HashMap(Arc::new(Mutex::new(ma)));
    let hm_b = Value::HashMap(Arc::new(Mutex::new(mb)));

    let barrier = Arc::new(Barrier::new(2));
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let (a2, b2, hma2, hmb2, bar2, tx2) = (
        a.clone(),
        b.clone(),
        hm_a.clone(),
        hm_b.clone(),
        Arc::clone(&barrier),
        done_tx.clone(),
    );
    let t1 = std::thread::spawn(move || {
        bar2.wait();
        for _ in 0..2_000 {
            assert!(a2.is_equal(&b2));
            assert!(hma2.is_equal(&hmb2));
        }
        tx2.send(()).expect("signal t1 completion");
    });
    let t2 = std::thread::spawn(move || {
        barrier.wait();
        for _ in 0..2_000 {
            assert!(b.is_equal(&a));
            assert!(hm_b.is_equal(&hm_a));
        }
        done_tx.send(()).expect("signal t2 completion");
    });
    done_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("t1 must not AB-BA deadlock");
    done_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("t2 must not AB-BA deadlock");
    t1.join().expect("t1 join");
    t2.join().expect("t2 join");
}

#[test]
fn test_release_reg_growable_str_cross_thread_tls_and_map_snapshot() {
    extern "C" fn append_bang_growable(in_ptr: i64) -> i64 {
        let src = in_ptr as *mut c_char;
        let suffix = c"!";
        // SAFETY: `src` is a valid NUL-terminated C string (`is_owned = 0` borrows without freeing).
        unsafe { hr_runtime::hr_str_append_owned(src, 0, suffix.as_ptr()) as i64 }
    }

    // 1. Closure returning a growable string buffer inside `hr_array_map` must not corrupt heap.
    let arr = hr_runtime::hr_array_new_str();
    let s1 = CString::new("alpha").expect("cstring");
    let s2 = CString::new("beta").expect("cstring");
    // SAFETY: valid NUL-terminated CString pointers passed to runtime push.
    unsafe {
        hr_runtime::hr_array_push_str(arr, s1.as_ptr());
        hr_runtime::hr_array_push_str(arr, s2.as_ptr());
    }
    let fn_ptr = append_bang_growable as *const () as usize as i64;
    // SAFETY: `append_bang_growable` matches `extern "C" fn(i64) -> i64`; `mapped` is a valid string array handle.
    let (mapped, out0, out1) = unsafe {
        let mapped = hr_runtime::hr_array_map(arr, fn_ptr);
        let out0 = hr_runtime::hr_array_get_str(mapped, 0);
        let out1 = hr_runtime::hr_array_get_str(mapped, 1);
        (mapped, out0, out1)
    };
    assert!(!out0.is_null() && !out1.is_null());
    // SAFETY: `hr_array_get_str` returns owned NUL-terminated C strings.
    unsafe {
        assert_eq!(CStr::from_ptr(out0).to_str().expect("utf8"), "alpha!");
        assert_eq!(CStr::from_ptr(out1).to_str().expect("utf8"), "beta!");
        hr_runtime::hr_str_free(out0);
        hr_runtime::hr_str_free(out1);
    }

    // 2. OOB `hr_array_get_str` must panic without poisoning the array mutex.
    let oob_res = std::panic::catch_unwind(|| unsafe { hr_runtime::hr_array_get_str(mapped, 99) });
    assert!(oob_res.is_err(), "OOB index must panic");
    // SAFETY: `mapped` remains a valid handle after OOB panic unwind.
    let after_oob = unsafe { hr_runtime::hr_array_get_str(mapped, 0) };
    assert!(
        !after_oob.is_null(),
        "array mutex must remain unpoisoned after OOB panic"
    );
    // SAFETY: owned string returned by `hr_array_get_str`.
    unsafe {
        assert_eq!(CStr::from_ptr(after_oob).to_str().expect("utf8"), "alpha!");
        hr_runtime::hr_str_free(after_oob);
    }

    // 3. Cross-thread in-place growable append followed by creator-thread free must invalidate TLS.
    // SAFETY: valid static NUL-terminated C strings; ownership transferred strictly one thread at a time.
    let p_addr = unsafe {
        hr_runtime::hr_str_append_owned(std::ptr::null_mut(), 0, c"hello".as_ptr()) as usize
    };
    let p_after = std::thread::spawn(move || unsafe {
        let p = p_addr as *mut c_char;
        let next = hr_runtime::hr_str_append_owned(p, 1, c"!".as_ptr());
        assert_eq!(hr_runtime::hr_str_len(next), 6);
        next as usize
    })
    .join()
    .expect("worker thread join");
    // SAFETY: uniquely owned growable string returned from worker thread.
    unsafe {
        hr_runtime::hr_str_free(p_after as *mut c_char);
    }
    let fresh = CString::new("plain_cstring").expect("cstring");
    // SAFETY: valid CString pointer.
    unsafe {
        assert_eq!(hr_runtime::hr_str_len(fresh.as_ptr()), 13);
    }
}

#[test]
fn test_release_reg_lexer_template_trailing_braces() {
    let tokens = tokenize("{{{Hello {{name}}}}}").expect("lex nested trailing braces");
    let first = tokens.first().expect("first token");
    assert_eq!(
        first.kind,
        TokenKind::TemplateLit("Hello {{name}}".to_string())
    );
}

#[test]
fn test_release_reg_static_analysis_soundness_rejections() {
    // 1. Taking `&jk` mutable reference to immutable `fr` binding.
    let err = check_hr("fr d-_-b x ~> 10 >_<\njk r ~> &jk x >_<\n").unwrap_err();
    assert!(
        err.contains("immutable binding"),
        "unexpected error for &jk on fr: {err}"
    );

    // 2. `mood` enum containing non-Copy `$_$` cannot implement `PlotArmor`.
    let err =
        check_hr("mood Msg {uwu} Text($_$), Empty {owo}\nlock_in Msg's PlotArmor {uwu} {owo}\n")
            .unwrap_err();
    assert!(
        err.contains("PlotArmor"),
        "unexpected error for enum PlotArmor: {err}"
    );

    // 3. Casting integer or shared `&` ref to `&jk` reference via `~~~>` is rejected.
    assert!(check_hr("fr r ~> 42 ~~~> &jk d-_-b >_<\n").is_err());
    assert!(
        check_hr("fr d-_-b x ~> 1 >_<\nfr s ~> &x >_<\njk m ~> s ~~~> &jk d-_-b >_<\n").is_err()
    );

    // 4. Non-integer range bounds and undefined `#length` operand are rejected.
    assert!(check_hr("fr r ~> {{a}}..{{b}} >_<\n").is_err());
    assert!(check_hr("fr n ~> #definitely_undefined_var >_<\n").is_err());
}

#[test]
fn test_release_reg_wasm_index_out_of_bounds_traps() {
    let src = "
cook main || ~> d-_-b {uwu}
    fr arr ~> [10, 20, 30] >_<
    jk i ~> 5 >_<
    cooked arr@i >_<
{owo}
";
    let tokens = tokenize(src).expect("lex");
    let prog = parse(tokens).expect("parse");
    let wasm = wasm_codegen::compile_program_to_wasm(&prog).expect("emit wasm");
    let tmp = tempfile::NamedTempFile::new().expect("tempfile");
    std::fs::write(tmp.path(), &wasm).expect("write wasm");

    let node = Command::new("node")
        .args([
            "-e",
            "const fs = require('fs'); \
             const mod = new WebAssembly.Module(fs.readFileSync(process.argv[1])); \
             const env = new Proxy({}, { get: () => () => 0 }); \
             const inst = new WebAssembly.Instance(mod, { env }); \
             try { inst.exports.main(); process.exit(2); } \
             catch (e) { if (e instanceof WebAssembly.RuntimeError) process.exit(0); throw e; }",
            tmp.path().to_str().expect("utf8 path"),
        ])
        .output()
        .expect("run node");
    assert!(
        node.status.success(),
        "expected Wasm OOB index to trap with RuntimeError, got status={:?}, stderr={}",
        node.status,
        String::from_utf8_lossy(&node.stderr)
    );
}

#[test]
fn test_release_reg_cli_build_refuses_source_overwrite_and_unsupported_gcc_target() {
    let bin = env!("CARGO_BIN_EXE_hr-lang");
    let dir = tempfile::tempdir().expect("tempdir");
    let src_path = dir.path().join("noext_program");
    let original = "ngl 42 >_<\n";
    std::fs::write(&src_path, original).expect("write source");

    let overwrite = Command::new(bin)
        .args(["build", src_path.to_str().expect("utf8")])
        .output()
        .expect("spawn hr-lang build");
    assert!(
        !overwrite.status.success(),
        "build without -o on extensionless file must fail instead of overwriting input"
    );
    assert_eq!(
        std::fs::read_to_string(&src_path).expect("read source"),
        original,
        "input file must remain unmodified"
    );

    let hr_path = dir.path().join("hello.hr");
    std::fs::write(&hr_path, original).expect("write hello.hr");
    let gcc_aa64 = Command::new(bin)
        .args([
            "build",
            "--backend",
            "gcc",
            "--target",
            "aarch64",
            hr_path.to_str().expect("utf8"),
            "-o",
            dir.path().join("out_bin").to_str().expect("utf8"),
        ])
        .output()
        .expect("spawn hr-lang build --backend gcc --target aarch64");
    assert!(
        !gcc_aa64.status.success(),
        "--backend gcc --target aarch64 must fail loudly"
    );
}

#[test]
fn test_release_reg_interpreter_basic_smoke_after_fixes() {
    let tokens = tokenize(
        "cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a +_+ b >_< {owo}\nadd 20 / 22 // >_<\n",
    )
    .expect("lex");
    let prog = parse(tokens).expect("parse");
    let val = interpret(&prog).expect("interpret");
    assert!(val.is_equal(&Value::Int(42)));
}
