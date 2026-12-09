//! End-to-end Gate R tests for HR-Lang -> WebAssembly compilation via `--emit-wasm`
//! (`WasmAbiMode::CompatI32`) and `--emit-wasm64` (`WasmAbiMode::StandardI64`) through the
//! unified shared typed CFG MIR backend (`src/mir/wasm64/`).

use std::{path::Path, process::Command};

fn hr_lang_bin() -> &'static str {
    env!("CARGO_BIN_EXE_hr-lang")
}

/// Compiles an HR-Lang source string via `hr-lang build <flag>` and returns the emitted `.wasm` bytes.
fn compile_via_cli(source: &str, name: &str, flag: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("create tempdir for wasm test");
    let src_path = dir.path().join(format!("{name}.hr"));
    let out_base = dir.path().join(name);
    let wasm_path = dir.path().join(format!("{name}.wasm"));

    std::fs::write(&src_path, source).expect("write temp .hr source");
    let output = Command::new(hr_lang_bin())
        .arg("build")
        .arg(&src_path)
        .args([flag, "-o"])
        .arg(&out_base)
        .output()
        .expect("invoke hr-lang build");

    assert!(
        output.status.success(),
        "hr-lang build {flag} failed for '{name}':\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        wasm_path.exists(),
        "expected emitted wasm file at {}",
        wasm_path.display()
    );
    std::fs::read(&wasm_path).expect("read emitted wasm binary")
}

fn is_valid_wasm_header(bytes: &[u8]) -> bool {
    bytes.len() >= 8 && &bytes[0..8] == b"\0asm\x01\x00\x00\x00"
}

fn run_compat_wasm_in_node(wasm: &[u8], js_expr: &str) -> String {
    let dir = tempfile::tempdir().expect("tempdir for node");
    let wasm_path = dir.path().join("mod.wasm");
    std::fs::write(&wasm_path, wasm).expect("write wasm");
    let script = format!(
        r#"
const fs = require('fs');
const bytes = fs.readFileSync({:?});
const logs = [];
let mem = null;
const env = {{
  ui_set_text(p, l, v) {{ logs.push('ui:' + Buffer.from(mem.buffer, p >>> 0, l >>> 0).toString('utf8') + '=' + v); }},
  ui_notify(p, l) {{ logs.push('notify:' + Buffer.from(mem.buffer, p >>> 0, l >>> 0).toString('utf8')); }},
  vfs_sync() {{}},
  hr_print_i32(v) {{ logs.push(String(v)); }},
  hr_print_str(p, l) {{ logs.push(Buffer.from(mem.buffer, p >>> 0, l >>> 0).toString('utf8')); }},
  hr_read_line(p, maxLen) {{
    const s = Buffer.from('wasm-stdin', 'utf8');
    new Uint8Array(mem.buffer, p >>> 0, s.length).set(s);
    return s.length;
  }},
}};
const mod = new WebAssembly.Module(bytes);
const inst = new WebAssembly.Instance(mod, {{ env }});
mem = inst.exports.memory;
const out = ({js_expr});
process.stdout.write(JSON.stringify({{ out, logs }}));
"#,
        wasm_path.to_string_lossy()
    );
    let out = Command::new("node")
        .arg("-e")
        .arg(script)
        .output()
        .expect("run node");
    assert!(
        out.status.success(),
        "node compat wasm execution failed:\nstderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn run_wasm64_in_node(wasm: &[u8], js_expr: &str) -> String {
    let dir = tempfile::tempdir().expect("tempdir for node64");
    let wasm_path = dir.path().join("mod64.wasm");
    std::fs::write(&wasm_path, wasm).expect("write wasm64");
    let script = format!(
        r#"
const fs = require('fs');
const bytes = fs.readFileSync({:?});
const logs = [];
let mem = null;
const env = {{
  hr_print_i64(v) {{ logs.push(v.toString()); }},
  hr_print_u64(v) {{ logs.push(BigInt.asUintN(64, v).toString()); }},
  hr_print_f64(v) {{ logs.push(String(v)); }},
  hr_print_str(p, l) {{ logs.push(Buffer.from(mem.buffer, p >>> 0, l >>> 0).toString('utf8')); }},
  hr_read_line(p, maxLen) {{
    const s = Buffer.from('wasm64-stdin', 'utf8');
    new Uint8Array(mem.buffer, p >>> 0, s.length).set(s);
    return s.length;
  }},
}};
const mod = new WebAssembly.Module(bytes);
const inst = new WebAssembly.Instance(mod, {{ env }});
mem = inst.exports.memory;
const raw = ({js_expr});
const out = typeof raw === 'bigint' ? raw.toString() : raw;
process.stdout.write(JSON.stringify({{ out, logs }}));
"#,
        wasm_path.to_string_lossy()
    );
    let out = Command::new("node")
        .arg("-e")
        .arg(script)
        .output()
        .expect("run node64");
    assert!(
        out.status.success(),
        "node wasm64 execution failed:\nstderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn has_tool(name: &str) -> bool {
    match Command::new("which").arg(name).output() {
        Ok(o) => o.status.success(),
        Err(err) => {
            eprintln!("which {name} failed: {err}");
            false
        }
    }
}

#[test]
fn test_wasm_simple_function() {
    let wasm = compile_via_cli(
        "cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a +_+ b >_< {owo}",
        "simple_fn",
        "--emit-wasm",
    );
    assert!(is_valid_wasm_header(&wasm), "output must be valid WASM");
    assert!(
        wasm.len() < 10_000,
        "simple function WASM should be small, got {} bytes",
        wasm.len()
    );
    let res = run_compat_wasm_in_node(&wasm, "inst.exports.add(19, 23)");
    assert!(res.contains("\"out\":42"), "got: {res}");
}

#[test]
fn test_wasm_hello_world() {
    let source = r#"
cook main || {uwu}
    ngl {{Hello from WASM!}} >_<
{owo}

main // >_<
"#;
    let wasm = compile_via_cli(source, "hello", "--emit-wasm");
    assert!(is_valid_wasm_header(&wasm), "output must be valid WASM");
    let res = run_compat_wasm_in_node(&wasm, "inst.exports._start()");
    assert!(res.contains("Hello from WASM!"), "got: {res}");
}

#[test]
fn test_wasm_arithmetic_and_conditionals() {
    let source = r#"
cook fib |d-_-b n| ~> d-_-b {uwu}
    vibe n <3 2 {uwu}
        cooked n >_<
    {owo}
    fr d-_-b a ~> n -_- 1 >_<
    fr d-_-b b ~> n -_- 2 >_<
    fr d-_-b r1 ~> fib a // >_<
    fr d-_-b r2 ~> fib b // >_<
    cooked r1 +_+ r2 >_<
{owo}
"#;
    let wasm = compile_via_cli(source, "fib", "--emit-wasm");
    assert!(is_valid_wasm_header(&wasm), "output must be valid WASM");
    let res = run_compat_wasm_in_node(&wasm, "inst.exports.fib(12)");
    assert!(res.contains("\"out\":144"), "got: {res}");
}

#[test]
fn test_wasm_loops() {
    let source = r#"
cook sum_to |d-_-b n| ~> d-_-b {uwu}
    jk d-_-b total ~> 0 >_<
    jk d-_-b i ~> 1 >_<
    doomscroll i <3 n +_+ 1 {uwu}
        total ~> total +_+ i >_<
        i ~> i +_+ 1 >_<
    {owo}
    cooked total >_<
{owo}
"#;
    let wasm = compile_via_cli(source, "loops", "--emit-wasm");
    assert!(is_valid_wasm_header(&wasm), "output must be valid WASM");
    let res = run_compat_wasm_in_node(&wasm, "inst.exports.sum_to(10)");
    assert!(res.contains("\"out\":55"), "got: {res}");
}

#[test]
fn test_wasm_strings() {
    let source = r#"
cook greet |$_$ name| ~> $_$ {uwu}
    cooked {{Hello, }} o_o name o_o {{!}} >_<
{owo}

cook demo || ~> d-_-b {uwu}
    fr $_$ g ~> greet {{HR}} // >_<
    ngl g >_<
    cooked #g >_<
{owo}
"#;
    let wasm = compile_via_cli(source, "strings", "--emit-wasm");
    assert!(is_valid_wasm_header(&wasm), "output must be valid WASM");
    let res = run_compat_wasm_in_node(&wasm, "inst.exports.demo()");
    assert!(res.contains("\"out\":10"), "got: {res}");
    assert!(res.contains("Hello, HR!"), "got: {res}");
}

#[test]
fn test_wasm_multiple_functions() {
    let source = r#"
cook square |d-_-b x| ~> d-_-b {uwu}
    cooked x *_* x >_<
{owo}

cook cube |d-_-b x| ~> d-_-b {uwu}
    fr d-_-b sq ~> square x // >_<
    cooked sq *_* x >_<
{owo}

cook hypotenuse_sq |d-_-b a, d-_-b b| ~> d-_-b {uwu}
    fr d-_-b sa ~> square a // >_<
    fr d-_-b sb ~> square b // >_<
    cooked sa +_+ sb >_<
{owo}
"#;
    let wasm = compile_via_cli(source, "multi_fn", "--emit-wasm");
    assert!(is_valid_wasm_header(&wasm), "output must be valid WASM");
    let res = run_compat_wasm_in_node(
        &wasm,
        "[inst.exports.square(5), inst.exports.cube(3), inst.exports.hypotenuse_sq(3, 4)]",
    );
    assert!(res.contains("[25,27,25]"), "got: {res}");

    if has_tool("wasm-objdump") {
        let dir = tempfile::tempdir().expect("tempdir objdump");
        let path = dir.path().join("multi.wasm");
        std::fs::write(&path, &wasm).expect("write multi.wasm");
        let output = Command::new("wasm-objdump")
            .args(["-x"])
            .arg(Path::new(&path))
            .output()
            .expect("wasm-objdump must run");
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            text.contains("square") && text.contains("cube") && text.contains("hypotenuse_sq"),
            "WASM must export HR-Lang functions"
        );
    }
}

#[test]
fn test_mir_unified_emit_wasm_and_emit_wasm64_full_feature_parity() {
    let source = r#"
og u32 MAX_U32 ~> 4294967295 >_<
og u64 MAX_U64 ~> 0xFFFF_FFFF_FFFF_FFFF >_<

jk d-_-b stan_calls ~> 0 >_<
stan Trace for {{traced_*}} {uwu}
    before {uwu}
        stan_calls ~> stan_calls +_+ 1 >_<
    {owo}
{owo}

plz_follow cook traced_inc |d-_-b n| ~> d-_-b {uwu}
    cooked n +_+ 1 >_<
{owo}

drip Cleanup {uwu}
    d-_-b addr >_<
{owo}

lock_in Cleanup's Crashout {uwu}
    cook on_crashout |&jk me| {uwu}
        (my addr) 1337 31337 >_<
    {owo}
{owo}

cook float_fma |d-__-b a, d-__-b b, d-__-b c| ~> d-__-b {uwu}
    cooked (a *_* b) +_+ c >_<
{owo}

cook triple |d-_-b x| ~> d-_-b {uwu}
    cooked x *_* 3 >_<
{owo}

cook run_cb ||d-_-b| ~> d-_-b f, d-_-b x| ~> d-_-b {uwu}
    cooked f x // >_<
{owo}

cook verify_all || ~> d-_-b {uwu}
    fr d-__-b fval ~> float_fma 2.5 / 6.0 / 0.75 // >_<
    fr d-_-b fn_val ~> run_cb triple / 14 // >_<
    fr d-_-b bias ~> 10 >_<
    fr d-_-b clos_val ~> run_cb (\~/ |d-_-b k| => k +_+ bias /~\) / 5 // >_<
    fr u32 u32_hi ~> MAX_U32 >_<
    fr u64 u64_half ~> MAX_U64 /_/ 2 >_<
    fr vibes consts_ok ~> (u32_hi =_= 4294967295) &&> (u64_half =_= 9223372036854775807) >_<
    fr d-_-b shift_val ~> (1 <<> 10) <>> 3 >_<
    ngl {{{f={{fval}}|fn={{fn_val}}|u32={{u32_hi}}|ok={{consts_ok}}}}} >_<
    {uwu}
        fr Cleanup c ~> Cleanup {| addr: 2048 |} >_<
    {owo}
    fr d-_-b drop_marker ~> 67 2048 >_<
    traced_inc 1 // >_<
    ghosted Trace >_<
    traced_inc 2 // >_<
    jk $_$ user_line ~> {{}} >_<
    <<< user_line >_<
    ngl ({{got:}} o_o user_line) >_<
    cooked fn_val +_+ clos_val +_+ shift_val +_+ drop_marker +_+ (stan_calls *_* 100) >_<
{owo}
"#;

    // 1. --emit-wasm (CompatI32 boundary ABI on shared MIR)
    let wasm32 = compile_via_cli(source, "unified_compat", "--emit-wasm");
    assert!(is_valid_wasm_header(&wasm32));
    let out32 = run_compat_wasm_in_node(
        &wasm32,
        "({ fma: inst.exports.float_fma(1.5, 4.0, 0.5), total: inst.exports.verify_all() })",
    );
    // total = 42 + 15 + 128 + 31337 + 100 = 31622
    assert!(out32.contains("\"fma\":6.5"), "compat32 got: {out32}");
    assert!(out32.contains("\"total\":31622"), "compat32 got: {out32}");
    assert!(
        out32.contains("f=15.75|fn=42|u32=4294967295|ok=love"),
        "compat32 interp got: {out32}"
    );
    assert!(
        out32.contains("got:wasm-stdin"),
        "compat32 readin got: {out32}"
    );

    // 2. --emit-wasm64 (StandardI64 native ABI on shared MIR)
    let wasm64 = compile_via_cli(source, "unified_std64", "--emit-wasm64");
    assert!(is_valid_wasm_header(&wasm64));
    let out64 = run_wasm64_in_node(&wasm64, "inst.exports.verify_all()");
    assert!(out64.contains("\"out\":\"31622\""), "std64 got: {out64}");
    assert!(
        out64.contains("f=15.75|fn=42|u32=4294967295|ok=love"),
        "std64 interp got: {out64}"
    );
    assert!(
        out64.contains("got:wasm64-stdin"),
        "std64 readin got: {out64}"
    );
}
