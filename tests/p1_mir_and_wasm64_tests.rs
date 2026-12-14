//! End-to-end Gate R tests for shared typed CFG MIR (`src/mir/`) and 64-bit WebAssembly
//! lowering (`src/mir/wasm64.rs`) verified live under Node.js `WebAssembly.instantiate`.

use std::process::Command;

use hr_lang::{
    ast::types::HrType,
    borrow_checker, consent,
    lexer::tokenize,
    mir::{
        display::format_mir_program, lower::lower_program, lower_optimize_and_verify,
        verify::verify_mir_program, wasm64::compile_source_to_wasm64, BlockId, LocalId,
        MirOverflowMode, MirStmt, MirTerminator,
    },
    parser::parse,
    types,
};

fn run_wasm64_node(wasm: &[u8], js_expr: &str) -> Result<String, String> {
    let dir = tempfile::tempdir().map_err(|e| format!("tempdir: {e}"))?;
    let wasm_path = dir.path().join("mod.wasm");
    std::fs::write(&wasm_path, wasm).map_err(|e| format!("write wasm: {e}"))?;
    let script = format!(
        r#"
const fs = require('fs');
const bytes = fs.readFileSync({:?});
(async () => {{
  const logs = [];
  const imports = {{
    env: {{
      hr_print_i64: (v) => logs.push(v.toString()),
      hr_print_u64: (v) => logs.push(BigInt.asUintN(64, v).toString()),
      hr_print_f64: (v) => logs.push(String(v)),
      hr_print_str: (ptr, len) => {{
        const mem = new Uint8Array(inst.exports.memory.buffer, ptr >>> 0, len >>> 0);
        logs.push(new TextDecoder('utf-8').decode(mem));
      }},
    }},
  }};
  let inst;
  const res = await WebAssembly.instantiate(bytes, imports);
  inst = res.instance;
  const out = await ({js_expr});
  process.stdout.write(JSON.stringify({{ out: typeof out === 'bigint' ? out.toString() : out, logs }}));
}})().catch((e) => {{
  process.stderr.write(String(e));
  process.exit(2);
}});
"#,
        wasm_path.to_string_lossy()
    );
    let output = Command::new("node")
        .arg("-e")
        .arg(script)
        .output()
        .map_err(|e| format!("spawn node: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[test]
fn test_mir_lowering_optimization_prunes_dead_blocks_and_formats() {
    let src = r#"
cook branchy |d-_-b x| ~> d-_-b {uwu}
    fr d-_-b c ~> 2 +_+ 3 >_<
    vibe c =_= 5 {uwu}
        cooked x *_* 10 >_<
    {owo} mid {uwu}
        cooked x +_+ 999 >_<
    {owo}
{owo}
"#;
    let prog = parse(tokenize(src).expect("lex")).expect("parse");
    types::check(&prog).expect("types");
    consent::check_consent(&prog).expect("consent");
    borrow_checker::check_program(&prog).expect("borrow");

    let unopt = lower_program(&prog, MirOverflowMode::Checked);
    verify_mir_program(&unopt).expect("unoptimized MIR must verify");
    let unopt_blocks = unopt.functions[0].blocks.len();

    let opt = lower_optimize_and_verify(&prog, MirOverflowMode::Checked).expect("opt MIR");
    let opt_blocks = opt.functions[0].blocks.len();
    assert!(
        opt_blocks < unopt_blocks,
        "MIR constant switch folding + unreachable block pruning must shrink blocks ({unopt_blocks} -> {opt_blocks})"
    );

    let text = format_mir_program(&opt);
    assert!(
        text.contains("fn @branchy("),
        "MIR dump missing fn header:\n{text}"
    );
    assert!(text.contains("return;"), "MIR dump missing return:\n{text}");
}

#[test]
fn test_mir_verifier_rejects_corrupted_cfg_locals_and_drop_handlers() {
    let src = "cook id |d-_-b x| ~> d-_-b {uwu} cooked x >_< {owo}";
    let prog = parse(tokenize(src).expect("lex")).expect("parse");

    // 1. Out-of-bounds BlockId target
    let mut bad_bb = lower_program(&prog, MirOverflowMode::Wrapping);
    bad_bb.functions[0].blocks[0].terminator = MirTerminator::Goto(BlockId(999));
    let errs = verify_mir_program(&bad_bb).expect_err("OOB BlockId must fail verify");
    assert!(errs[0].message.contains("out of bounds"));

    // 2. Out-of-bounds LocalId
    let mut bad_loc = lower_program(&prog, MirOverflowMode::Wrapping);
    bad_loc.functions[0].blocks[0]
        .stmts
        .push(MirStmt::StorageLive(LocalId(777)));
    let errs = verify_mir_program(&bad_loc).expect_err("OOB LocalId must fail verify");
    assert!(errs[0].message.contains("out of bounds"));

    // 3. Missing Drop handler function
    let mut bad_drop = lower_program(&prog, MirOverflowMode::Wrapping);
    bad_drop.functions[0].blocks[0].stmts.push(MirStmt::Drop {
        local: LocalId(1),
        drop_fn: "NonExistent_on_crashout".to_string(),
    });
    let errs = verify_mir_program(&bad_drop).expect_err("missing drop_fn must fail verify");
    assert!(errs[0].message.contains("drop handler"));

    // 4. Duplicate function definition
    let mut dup_fn = lower_program(&prog, MirOverflowMode::Wrapping);
    let cloned = dup_fn.functions[0].clone();
    dup_fn.functions.push(cloned);
    let errs = verify_mir_program(&dup_fn).expect_err("duplicate fn must fail verify");
    assert!(errs[0].message.contains("duplicate MIR function"));
    assert_eq!(dup_fn.functions[0].ret_ty, HrType::Int);
}

#[test]
fn test_wasm64_executes_64bit_signed_unsigned_f64_closures_and_crashout_live() {
    let src = r#"
drip Guard {uwu}
    d-_-b slot >_<
{owo}

lock_in Guard's Crashout {uwu}
    cook on_crashout |&jk me| {uwu}
        (my slot) 1337 4242 >_<
    {owo}
{owo}

cook big_i64 |d-_-b a, d-_-b b| ~> d-_-b {uwu}
    cooked a *_* b >_<
{owo}

cook unsigned_u64_div_and_shr || ~> u64 {uwu}
    fr u64 max_u ~> 0xFFFF_FFFF_FFFF_FFFF >_<
    fr u64 half ~> max_u /_/ 2 >_<
    fr u64 hi_raw ~> 0x8000_0000_0000_0000 >_<
    fr u64 hi ~> hi_raw <>> 1 >_<
    vibe (max_u </3 1) &&> (hi =_= 4611686018427387904) {uwu}
        cooked half >_<
    {owo}
    cooked 0 >_<
{owo}

cook sized_u8_i8_math || ~> d-_-b {uwu}
    fr u8 a ~> 200 >_<
    fr u8 b ~> 100 >_<
    fr u8 w ~> a +_+ b >_<
    fr i8 s ~> (255 ~~~> u8) ~~~> i8 >_<
    cooked (w ~~~> d-_-b) *_* 10 +_+ (s ~~~> d-_-b) >_<
{owo}

cook float_f64_math || ~> d-_-b {uwu}
    fr d-__-b x ~> 3.5 >_<
    fr d-__-b y ~> 4.0 >_<
    fr d-__-b z ~> (x *_* y) +_+ 1.75 >_<
    vibe z </3 15.5 {uwu}
        cooked z ~~~> d-_-b >_<
    {owo}
    cooked 0 >_<
{owo}

cook closure_capture |d-_-b base, d-_-b x| ~> d-_-b {uwu}
    fr f ~> \~/ |d-_-b v| => base +_+ (v *_* 2) /~\ >_<
    cooked f x // >_<
{owo}

cook trigger_drop |d-_-b addr| ~> d-_-b {uwu}
    fr g ~> Guard {| slot: addr |} >_<
    vibe addr </3 0 {uwu}
        cooked 99 >_<
    {owo}
    cooked 0 >_<
{owo}

cook read_slot |d-_-b addr| ~> d-_-b {uwu}
    cooked 67 addr >_<
{owo}

cook print_demo || {uwu}
    fr u64 max_u ~> 0xFFFF_FFFF_FFFF_FFFF >_<
    ngl max_u >_<
    ngl {{wasm64-ok}} >_<
{owo}
"#;
    let prog = parse(tokenize(src).expect("lex")).expect("parse");
    types::check(&prog).expect("types");
    let wasm = compile_source_to_wasm64(src).expect("wasm64 compile failed");
    assert_eq!(&wasm[0..4], b"\0asm");

    let res = run_wasm64_node(
        &wasm,
        r#"(() => {
            const big = inst.exports.big_i64(5000000000n, 3n);
            const udiv = inst.exports.unsigned_u64_div_and_shr();
            const u8i8 = inst.exports.sized_u8_i8_math();
            const f64v = inst.exports.float_f64_math();
            const clos = inst.exports.closure_capture(100n, 21n);
            const dropRet = inst.exports.trigger_drop(1024n);
            const dropMem = inst.exports.read_slot(1024n);
            inst.exports.print_demo();
            return {
              big: big.toString(),
              udiv: udiv.toString(),
              u8i8: u8i8.toString(),
              f64v: f64v.toString(),
              clos: clos.toString(),
              dropRet: dropRet.toString(),
              dropMem: dropMem.toString(),
            };
        })()"#,
    )
    .expect("node wasm64 execution failed");

    assert!(res.contains(r#""big":"15000000000""#), "got: {res}");
    assert!(
        res.contains(r#""udiv":"9223372036854775807""#),
        "got: {res}"
    );
    assert!(res.contains(r#""u8i8":"439""#), "got: {res}");
    assert!(res.contains(r#""f64v":"15""#), "got: {res}");
    assert!(res.contains(r#""clos":"142""#), "got: {res}");
    assert!(res.contains(r#""dropRet":"99""#), "got: {res}");
    assert!(res.contains(r#""dropMem":"4242""#), "got: {res}");
    assert!(res.contains("18446744073709551615"), "got: {res}");
    assert!(res.contains("wasm64-ok"), "got: {res}");
}

#[test]
fn test_wasm64_slob_budget_traps_on_overflow() {
    let src = r#"
slob(5) cook runaway || ~> d-_-b {uwu}
    jk d-_-b i ~> 0 >_<
    doomscroll i <3 100 {uwu}
        i ~> i +_+ 1 >_<
    {owo}
    cooked i >_<
{owo}
"#;
    let wasm = compile_source_to_wasm64(src).expect("wasm64 compile failed");
    let err = run_wasm64_node(&wasm, "inst.exports.runaway()")
        .expect_err("exceeding slob(5) must trap in wasm64");
    assert!(
        err.contains("unreachable") || err.contains("RuntimeError"),
        "expected WebAssembly unreachable trap, got: {err}"
    );
}

#[test]
fn test_wasm64_refmut_scalar_fnref_crashout_move_inclusive_range_and_shift() {
    let src = r#"
drip CounterGuard {uwu}
    d-_-b counter_addr >_<
{owo}

lock_in CounterGuard's Crashout {uwu}
    cook on_crashout |&jk me| {uwu}
        fr d-_-b prev ~> 67 (my counter_addr) >_<
        (my counter_addr) 1337 (prev +_+ 1) >_<
    {owo}
{owo}

cook make_guard |d-_-b addr| ~> CounterGuard {uwu}
    fr g ~> CounterGuard {| counter_addr: addr |} >_<
    cooked g >_<
{owo}

cook test_return_crashout |d-_-b addr| ~> d-_-b {uwu}
    addr 1337 0 >_<
    fr g ~> make_guard addr // >_<
    fr d-_-b after_ret ~> 67 addr >_<
    fr g2 ~> g >_<
    fr d-_-b after_move ~> 67 addr >_<
    cooked after_ret *_* 100 +_+ after_move >_<
{owo}

cook read_slot |d-_-b addr| ~> d-_-b {uwu}
    cooked 67 addr >_<
{owo}

cook bump_ref |&jk d-_-b r| ~> d-_-b {uwu}
    *r ~> 99 >_<
    cooked *r >_<
{owo}

cook test_refmut_scalar || ~> d-_-b {uwu}
    jk d-_-b x ~> 10 >_<
    fr d-_-b ret ~> bump_ref &jk x // >_<
    jk d-_-b y ~> 5 >_<
    fr r ~> &jk y >_<
    *r ~> 77 >_<
    cooked x *_* 10000 +_+ ret *_* 100 +_+ y >_<
{owo}

cook double_val |d-_-b x| ~> d-_-b {uwu}
    cooked x *_* 2 >_<
{owo}

cook apply_fn ||d-_-b| ~> d-_-b f, d-_-b v| ~> d-_-b {uwu}
    cooked f v // >_<
{owo}

cook test_fnref_and_closure || ~> d-_-b {uwu}
    fr d-_-b a ~> apply_fn double_val / 21 // >_<
    fr d-_-b base ~> 100 >_<
    fr d-_-b b ~> apply_fn (\~/ |d-_-b x| => base +_+ x /~\) / 7 // >_<
    cooked a *_* 1000 +_+ b >_<
{owo}

cook test_inclusive_ranges || ~> d-_-b {uwu}
    jk d-_-b u8_iters ~> 0 >_<
    jk d-_-b u8_sum ~> 0 >_<
    fr u8 u0 ~> 0 >_<
    fr u8 umax ~> 255 >_<
    grind i <-- u0..=umax {uwu}
        u8_iters ~> u8_iters +_+ 1 >_<
        u8_sum ~> u8_sum +_+ (i ~~~> d-_-b) >_<
    {owo}
    jk d-_-b i8_iters ~> 0 >_<
    fr i8 s0 ~> 0 >_<
    fr i8 smax ~> 127 >_<
    grind j <-- s0..=smax {uwu}
        i8_iters ~> i8_iters +_+ 1 >_<
    {owo}
    fr u8 hi ~> 5 >_<
    fr u8 lo ~> 3 >_<
    grind k <-- hi..=lo {uwu}
        u8_iters ~> u8_iters +_+ 10000 >_<
    {owo}
    cooked u8_iters *_* 1000000 +_+ i8_iters *_* 1000 +_+ (u8_sum %_% 1000) >_<
{owo}

cook test_shift_lhs_i64 || ~> d-_-b {uwu}
    fr d-_-b s1 ~> 1000 <<> (2 ~~~> u8) >_<
    fr u8 s2 ~> (1 ~~~> u8) <<> 7 >_<
    cooked s1 *_* 1000 +_+ (s2 ~~~> d-_-b) >_<
{owo}
"#;
    let prog = parse(tokenize(src).expect("lex")).expect("parse");
    types::check(&prog).expect("types");
    let wasm = compile_source_to_wasm64(src).expect("wasm64 compile failed");
    let res = run_wasm64_node(
        &wasm,
        r#"(() => {
            const refmut = inst.exports.test_refmut_scalar();
            const fnref = inst.exports.test_fnref_and_closure();
            const midDrops = inst.exports.test_return_crashout(2048n);
            const finalDrops = inst.exports.read_slot(2048n);
            const ranges = inst.exports.test_inclusive_ranges();
            const shifts = inst.exports.test_shift_lhs_i64();
            return {
              refmut: refmut.toString(),
              fnref: fnref.toString(),
              midDrops: midDrops.toString(),
              finalDrops: finalDrops.toString(),
              ranges: ranges.toString(),
              shifts: shifts.toString(),
            };
        })()"#,
    )
    .expect("node wasm64 execution failed");

    assert!(res.contains(r#""refmut":"999977""#), "got: {res}");
    assert!(res.contains(r#""fnref":"42107""#), "got: {res}");
    assert!(res.contains(r#""midDrops":"0""#), "got: {res}");
    assert!(res.contains(r#""finalDrops":"1""#), "got: {res}");
    assert!(res.contains(r#""ranges":"256128640""#), "got: {res}");
    assert!(res.contains(r#""shifts":"4000128""#), "got: {res}");
}

#[test]
fn test_wasm64_large_static_strings_and_over_300kib_dynamic_heap_growth() {
    use hr_lang::mir::{
        wasm64::compile_mir_to_wasm64, BasicBlock, MirAggregateKind, MirConst, MirFunction,
        MirLocal, MirOperand, MirPlace, MirProgram, MirRvalue,
    };

    // 1. Static string table > 72 KiB (exceeds legacy 65536 heap_base!) + > 320 KiB heap writes
    //    must instantiate cleanly with zero static-data / heap overlap.
    let big_str = "A".repeat(74_000);
    let src = format!(
        r#"
drip Chunk {{uwu}}
    d-_-b a >_<
    d-_-b b >_<
    d-_-b c >_<
    d-_-b d >_<
    d-_-b e >_<
    d-_-b f >_<
    d-_-b g >_<
    d-_-b h >_<
{{owo}}

cook alloc_many_and_check || ~> d-_-b {{uwu}}
    ngl {{{{{big_str}}}}} >_<
    jk d-_-b i ~> 0 >_<
    jk d-_-b acc ~> 0 >_<
    doomscroll i <3 5200 {{uwu}}
        fr c ~> Chunk {{| a: i, b: i +_+ 1, c: i +_+ 2, d: i +_+ 3, e: i +_+ 4, f: i +_+ 5, g: i +_+ 6, h: i +_+ 7 |}} >_<
        acc ~> acc +_+ c's h >_<
        i ~> i +_+ 1 >_<
    {{owo}}
    ngl {{{{{big_str}}}}} >_<
    cooked acc >_<
{{owo}}
"#
    );
    let wasm = compile_source_to_wasm64(&src).expect("wasm64 large string + heap compile");
    let res = run_wasm64_node(
        &wasm,
        r#"(() => {
            const acc = inst.exports.alloc_many_and_check();
            return {
              acc: acc.toString(),
              memBytes: inst.exports.memory.buffer.byteLength,
            };
        })()"#,
    )
    .expect("node wasm64 large string + >320 KiB heap run failed");
    #[derive(serde::Deserialize)]
    struct LargeAllocOut {
        #[serde(rename = "memBytes")]
        mem_bytes: u64,
    }
    #[derive(serde::Deserialize)]
    struct LargeAllocResp {
        out: LargeAllocOut,
        logs: Vec<String>,
    }
    let parsed: LargeAllocResp = serde_json::from_str(&res).expect("parse node json");
    assert_eq!(parsed.logs.len(), 2);
    assert_eq!(parsed.logs[0], big_str);
    assert_eq!(
        parsed.logs[1], big_str,
        "heap allocations must NEVER overlap or corrupt static string table"
    );
    assert!(
        parsed.out.mem_bytes > 400_000,
        "memory must dynamically grow past 400 KiB, got {}",
        parsed.out.mem_bytes
    );

    // 2. Single > 300 KiB allocation (40,000 i64 words = 320,008 bytes) in one __hr_alloc call
    //    must compute exact needed pages (> 4 pages) instead of trapping OOB.
    let n_elems = 40_000usize;
    let operands = vec![MirOperand::Const(MirConst::Int(42)); n_elems];
    let mir = MirProgram {
        overflow_mode: MirOverflowMode::Wrapping,
        structs: Vec::new(),
        enums: Vec::new(),
        globals: Vec::new(),
        externs: Vec::new(),
        functions: vec![MirFunction {
            name: "single_big_alloc".to_string(),
            is_public: true,
            param_count: 0,
            ret_ty: HrType::Int,
            slob_limit: None,
            locals: vec![MirLocal {
                id: LocalId(0),
                ty: HrType::Int,
                mutable: true,
                name: Some("_return".to_string()),
                drop_fn: None,
            }],
            blocks: vec![BasicBlock {
                id: BlockId(0),
                stmts: vec![
                    MirStmt::Assign {
                        place: MirPlace::local(LocalId(0)),
                        rvalue: MirRvalue::Aggregate {
                            kind: MirAggregateKind::Array(HrType::Int),
                            operands,
                        },
                    },
                    MirStmt::Assign {
                        place: MirPlace::local(LocalId(0)),
                        rvalue: MirRvalue::Len(MirOperand::Copy(MirPlace::local(LocalId(0)))),
                    },
                ],
                terminator: MirTerminator::Return,
            }],
            span: hr_lang::span::Span::new(1, 1, 0, 0),
        }],
    };
    let big_wasm = compile_mir_to_wasm64(&mir).expect("compile single 320 KiB alloc");
    let big_res = run_wasm64_node(&big_wasm, "inst.exports.single_big_alloc()")
        .expect("single 320 KiB allocation must grow exact pages cleanly");
    assert!(big_res.contains(r#""out":"40000""#), "got: {big_res}");
}

#[test]
fn test_wasm64_rebound_and_plot_armor_struct_tuple_deep_clone_independence() {
    let src = r#"
drip Inner {uwu}
    d-_-b x >_<
{owo}

drip Outer {uwu}
    Inner inner >_<
    [d-_-b] arr >_<
    $_$ tag >_<
{owo}

drip Vec2 {uwu}
    d-_-b x >_<
    d-_-b y >_<
{owo}

lock_in Vec2's PlotArmor {uwu}
{owo}

cook mutate_vec_by_val |jk Vec2 v| ~> d-_-b {uwu}
    v's x ~> 777 >_<
    cooked v's x >_<
{owo}

cook check_rebound_and_plot_armor || ~> d-_-b {uwu}
    jk Outer orig ~> Outer {| inner: Inner {| x: 10 |}, arr: [7, 8], tag: {{hello}} |} >_<
    jk Outer cloned ~> rebound orig >_<
    cloned's inner's x ~> 99 >_<
    cloned's arr @ 0 ~> 55 >_<
    cloned's tag ~> {{mutated}} >_<

    jk Vec2 a ~> Vec2 {| x: 11, y: 22 |} >_<
    jk Vec2 b ~> a >_<
    b's x ~> 88 >_<
    fr d-_-b called ~> mutate_vec_by_val a // >_<

    jk (d-_-b, d-_-b) t1 ~> (3, 4) >_<
    jk (d-_-b, d-_-b) t2 ~> t1 >_<
    t2's 0 ~> 66 >_<

    jk (d-_-b, [d-_-b]) tp1 ~> (5, [12, 13]) >_<
    jk (d-_-b, [d-_-b]) tp2 ~> rebound tp1 >_<
    tp2's 0 ~> 44 >_<
    tp2's 1 @ 0 ~> 91 >_<

    vibe (orig's inner's x =_= 10)
        &&> (orig's arr @ 0 =_= 7)
        &&> (orig's tag =_= {{hello}})
        &&> (cloned's inner's x =_= 99)
        &&> (cloned's arr @ 0 =_= 55)
        &&> (cloned's tag =_= {{mutated}})
        &&> (a's x =_= 11)
        &&> (b's x =_= 88)
        &&> (called =_= 777)
        &&> (t1's 0 =_= 3)
        &&> (t2's 0 =_= 66)
        &&> (tp1's 0 =_= 5)
        &&> (tp1's 1 @ 0 =_= 12)
        &&> (tp2's 0 =_= 44)
        &&> (tp2's 1 @ 0 =_= 91) {uwu}
        cooked 42 >_<
    {owo}
    cooked 0 >_<
{owo}
"#;
    let prog = parse(tokenize(src).expect("lex")).expect("parse");
    types::check(&prog).expect("types");
    consent::check_consent(&prog).expect("consent");
    borrow_checker::check_program(&prog).expect("borrow");

    let wasm = compile_source_to_wasm64(src).expect("wasm64 compile failed");
    let res = run_wasm64_node(&wasm, "inst.exports.check_rebound_and_plot_armor()")
        .expect("node wasm64 execution failed");
    assert!(
        res.contains(r#""out":"42""#),
        "expected deep rebound + PlotArmor copy independence (42), got: {res}"
    );

    // Also assert AST interpreter parity (`Value::deep_clone` on nested Struct/Tuple/Array).
    let interp_src = format!("{src}\nngl (check_rebound_and_plot_armor //) >_<\n");
    let interp_prog = parse(tokenize(&interp_src).expect("lex")).expect("parse");
    let mut env = hr_lang::interpreter::env::Env::new();
    hr_lang::interpreter::interpret_with_env(&interp_prog, &mut env)
        .expect("interpreter execution failed");
    assert_eq!(env.get_output(), &["42"]);
}
