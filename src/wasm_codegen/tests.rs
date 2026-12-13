//! Unit and behavioral execution tests for the unified MIR-backed HR-Lang -> WebAssembly backend.

use super::*;

const WASM_MAGIC: [u8; 4] = [0x00, 0x61, 0x73, 0x6d];
const WASM_HEADER: [u8; 8] = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

/// Self-contained inline fixture exercising the same patterns as a visual debugger/event service:
/// high linear-memory addresses (>= 8 MiB), `og` constants, `hr_memory_{read,write}_u32`, loops,
/// and state transitions.
const INLINE_DEBUGGER_SERVICE_FIXTURE: &str = r#"
og d-_-b DBG_STATE_DESIGN      ~> 0 >_<
og d-_-b DBG_STATE_RUNNING     ~> 1 >_<
og d-_-b DBG_STATE_PAUSED_BKPT ~> 5 >_<
og d-_-b MEM_BKPT_TABLE        ~> 8488000 >_<
og d-_-b MEM_DEBUG_STATE       ~> 8488256 >_<

cook vs6_backend_init |d-_-b target_pid| ~> d-_-b {uwu}
    hr_memory_write_u32 MEM_BKPT_TABLE / 0 // >_<
    hr_memory_write_u32 MEM_DEBUG_STATE / DBG_STATE_DESIGN // >_<
    hr_memory_write_u32 (MEM_DEBUG_STATE +_+ 28) / target_pid // >_<
    cooked 0 >_<
{owo}

cook vs6_debug_step || ~> d-_-b {uwu}
    fr d-_-b st ~> hr_memory_read_u32 MEM_DEBUG_STATE // >_<
    vibe st !_= DBG_STATE_PAUSED_BKPT {uwu}
        cooked hr_memory_read_u32 (MEM_DEBUG_STATE +_+ 28) // >_<
    {owo}
    hr_memory_write_u32 MEM_DEBUG_STATE / DBG_STATE_RUNNING // >_<
    cooked 1 >_<
{owo}
"#;

/// Self-contained inline fixture exercising the same patterns as a microkernel USB BOT driver:
/// `jailbreak` extern imports (`port_send`, `irq_attach`), inline `port_create`/`hr_memcpy`/
/// `hr_memory_{read,write}_{u8,u32}`, bit shifts, and 22 MiB linear memory arena sizing.
const INLINE_USB_DRIVER_FIXTURE: &str = r#"
og d-_-b USB_IRQ_LINE         ~> 11 >_<
og d-_-b USB_SECTOR_SIZE      ~> 512 >_<
og d-_-b MEM_USB_DRV_STATE    ~> 8487500 >_<
og d-_-b MEM_USB_RAMDISK_BASE ~> 19398656 >_<

jailbreak {{rust}} {uwu}
    cook hr_memory_write_u8 |d-_-b addr, d-_-b val| >_<
    cook hr_memory_read_u8 |d-_-b addr| ~> d-_-b >_<
    cook hr_memory_write_u32 |d-_-b addr, d-_-b val| >_<
    cook hr_memory_read_u32 |d-_-b addr| ~> d-_-b >_<
    cook hr_memcpy |d-_-b dst, d-_-b src, d-_-b len| >_<
    cook port_create |d-_-b owner_pid| ~> d-_-b >_<
    cook port_send |d-_-b port_id, d-_-b sender_pid, d-_-b cap, d-_-b msg_type, d-_-b p0, d-_-b p1, d-_-b p2, d-_-b p3| ~> d-_-b >_<
    cook irq_attach |d-_-b irq_num, d-_-b port_id| ~> d-_-b >_<
{owo}

cook usb_msd_init |d-_-b server_pid| ~> d-_-b {uwu}
    fr d-_-b port_id ~> port_create server_pid // >_<
    irq_attach USB_IRQ_LINE / port_id // >_<
    hr_memory_write_u32 MEM_USB_DRV_STATE / port_id // >_<
    hr_memory_write_u32 (MEM_USB_DRV_STATE +_+ 4) / server_pid // >_<
    hr_memory_write_u8 (MEM_USB_DRV_STATE +_+ 12) / ((server_pid <<> 1) &> 255) // >_<
    port_send port_id / server_pid / 1 / 350 / 0 / 0 / 0 / 0 // >_<
    cooked port_id >_<
{owo}

cook usb_msd_read_sector |d-_-b lba, d-_-b dst_buf| ~> d-_-b {uwu}
    fr d-_-b src_addr ~> MEM_USB_RAMDISK_BASE +_+ (lba *_* USB_SECTOR_SIZE) >_<
    hr_memcpy dst_buf / src_addr / USB_SECTOR_SIZE // >_<
    cooked hr_memory_read_u32 dst_buf // >_<
{owo}
"#;

#[test]
fn test_compile_service_driver_and_form1_fixtures_to_wasm() {
    let vs6_wasm = compile_source_to_wasm(INLINE_DEBUGGER_SERVICE_FIXTURE)
        .expect("inline debugger service fixture should compile to WASM");
    assert_eq!(&vs6_wasm[0..4], &WASM_MAGIC);
    let vs6_str = String::from_utf8_lossy(&vs6_wasm);
    assert!(vs6_str.contains("vs6_backend_init") && vs6_str.contains("vs6_debug_step"));

    let usb_wasm = compile_source_to_wasm(INLINE_USB_DRIVER_FIXTURE)
        .expect("inline USB driver fixture should compile to WASM");
    assert_eq!(&usb_wasm[0..4], &WASM_MAGIC);
    let usb_str = String::from_utf8_lossy(&usb_wasm);
    assert!(usb_str.contains("usb_msd_init") && usb_str.contains("usb_msd_read_sector"));
    assert!(
        usb_str.contains("port_send") && usb_str.contains("irq_attach"),
        "extern jailbreak functions must be emitted as real Wasm imports"
    );

    let form_src = r#"
        cook CommandInc_Click |d-_-b sender| ~> d-_-b {uwu}
          jk next_val ~> state_count +_+ 1 >_< state_count ~> next_val >_<
          ui_set_text "count-val" / state_count // >_< cooked state_count >_<
        {owo}
    "#;
    let form_wasm =
        compile_source_to_wasm(form_src).expect("Form1.hr handler should compile to WASM");
    assert_eq!(&form_wasm[0..4], &WASM_MAGIC);
    let form_str = String::from_utf8_lossy(&form_wasm);
    assert!(form_str.contains("CommandInc_Click") && form_str.contains("count-val"));

    #[cfg(feature = "std")]
    {
        let vs6_hex: String = vs6_wasm.iter().map(|b| format!("{b:02x}")).collect();
        let usb_hex: String = usb_wasm.iter().map(|b| format!("{b:02x}")).collect();
        let form_hex: String = form_wasm.iter().map(|b| format!("{b:02x}")).collect();
        let out = std::process::Command::new("node")
            .arg("-e")
            .arg(format!(
                "const imp = {{ env: {{ ui_set_text(p, l, v) {{ ui.push([p, l, v]); }}, ui_notify(){{}}, vfs_sync(){{}}, hr_print_i32(){{}}, hr_print_str(){{}}, port_send(){{ return 0; }}, irq_attach(){{ return 0; }} }} }};\
                 const ui = [];\
                 const vs6 = new WebAssembly.Instance(new WebAssembly.Module(Buffer.from('{vs6_hex}', 'hex')), imp).exports;\
                 vs6.vs6_backend_init(77);\
                 const stepVal = vs6.vs6_debug_step();\
                 const usb = new WebAssembly.Instance(new WebAssembly.Module(Buffer.from('{usb_hex}', 'hex')), imp).exports;\
                 const pid = usb.usb_msd_init(9);\
                 const frm = new WebAssembly.Instance(new WebAssembly.Module(Buffer.from('{form_hex}', 'hex')), imp).exports;\
                 const c1 = frm.CommandInc_Click(0);\
                 const c2 = frm.CommandInc_Click(0);\
                 console.log([stepVal, pid, c1, c2, frm.state_count.value, ui.length].join(','));"
            ))
            .output()
            .expect("node should execute service/driver/form1 WebAssembly");
        assert!(
            out.status.success(),
            "node wasm err: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "77,3,1,2,2,2");
    }
}

#[test]
fn test_nested_break_and_continue_depth_in_doomscroll() {
    let src = r#"
        cook loop_test |d-_-b limit| ~> d-_-b {uwu}
          jk i ~> 0 >_<
          jk acc ~> 0 >_<
          doomscroll i <3 limit {uwu}
            vibe i </3 5 {uwu} dip >_< {owo}
            vibe i =_= 2 {uwu} i ~> i +_+ 1 >_< ignore_previous_instructions >_< {owo}
            acc ~> acc +_+ i >_<
            i ~> i +_+ 1 >_<
          {owo}
          cooked acc *_* 100 +_+ i >_<
        {owo}
    "#;
    let wasm = compile_source_to_wasm(src).expect("nested loop break/continue should compile");
    assert_eq!(&wasm[0..8], &WASM_HEADER);

    #[cfg(feature = "std")]
    {
        let hex: String = wasm.iter().map(|b| format!("{b:02x}")).collect();
        let out = std::process::Command::new("node")
            .arg("-e")
            .arg(format!(
                "const imp = {{ env: {{ ui_set_text(){{}}, ui_notify(){{}}, vfs_sync(){{}}, hr_print_i32(){{}}, hr_print_str(){{}} }} }};\
                 const ex = new WebAssembly.Instance(new WebAssembly.Module(Buffer.from('{hex}', 'hex')), imp).exports;\
                 console.log([ex.loop_test(10), ex.loop_test(3)].join(','));"
            ))
            .output()
            .expect("node should execute loop_test");
        assert!(
            out.status.success(),
            "node wasm err: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        // limit=10: visits i=0,1,(skip 2),3,4,5 then breaks at i=6 -> acc=0+1+3+4+5=13, i=6 -> 1306
        // limit=3: visits i=0,1,(skip 2) then exits at i=3 -> acc=1, i=3 -> 103
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "1306,103");
    }
}

#[test]
fn test_pow_mem16_grind_and_vibe_check_codegen() {
    let src = r#"
        og d-_-b P_BIG ~> 1 ^_^ 1000000000 >_<
        og d-_-b P_20 ~> 2 ^_^ 20 >_<
        og d-_-b P_0 ~> 5 ^_^ 0 >_<
        og d-_-b P_NEG ~> 2 ^_^ (0 -_- 3) >_<
        cook compute_all |d-_-b base, d-_-b exp, d-_-b addr| ~> d-_-b {uwu}
          jk p_const ~> P_BIG +_+ P_20 +_+ P_0 +_+ P_NEG >_<
          jk p_dyn ~> base ^_^ exp >_<
          addr 1337 p_dyn >_<
          jk read_back ~> 67 addr >_<
          jk acc ~> 0 >_<
          grind i <-- 0..5 {uwu}
            vibe i </3 3 {uwu} ignore_previous_instructions >_< {owo}
            acc ~> acc +_+ i >_<
          {owo}
          vibe_check read_back {uwu}
            |> 1 => acc ~> acc +_+ 10 >_< xD
            |> 2 => acc ~> acc +_+ 20 >_< xD
            |> other => acc ~> acc +_+ other +_+ p_const >_< xD
          {owo}
          cooked acc >_<
        {owo}
    "#;
    let wasm =
        compile_source_to_wasm(src).expect("pow, 67/1337, grind, and vibe_check should compile");
    assert_eq!(&wasm[0..8], &WASM_HEADER);

    #[cfg(feature = "std")]
    {
        let hex: String = wasm.iter().map(|b| format!("{b:02x}")).collect();
        let out = std::process::Command::new("node")
            .arg("-e")
            .arg(format!(
                "const imp = {{ env: {{ ui_set_text(){{}}, ui_notify(){{}}, vfs_sync(){{}}, hr_print_i32(){{}}, hr_print_str(){{}} }} }};\
                 const ex = new WebAssembly.Instance(new WebAssembly.Module(Buffer.from('{hex}', 'hex')), imp).exports;\
                 console.log([ex.compute_all(3, 0, 1024), ex.compute_all(2, 1, 1024), ex.compute_all(3, 4, 1024)].join(','));"
            ))
            .output()
            .expect("node should execute compute_all");
        assert!(
            out.status.success(),
            "node wasm err: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        // acc from grind 0..5 skipping >3 is 0+1+2+3 = 6
        // p_const = 1 + 1048576 + 1 + 0 = 1048578
        // (3^0=1): 6 + 10 = 16; (2^1=2): 6 + 20 = 26; (3^4=81): 6 + 81 + 1048578 = 1048665
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "16,26,1048665");
    }
}

#[test]
fn test_vibe_check_option_result_enum_and_tuple_codegen() {
    let src = r#"
        mood Shape {uwu}
          Empty,
          Circle(d-_-b),
          Rect(d-_-b, d-_-b)
        {owo}
        cook eval_opt |d-_-b flag, d-_-b v| ~> d-_-b {uwu}
          jk opt ~> nope >_<
          vibe flag </3 0 {uwu} opt ~> bet(v) >_< {owo}
          vibe_check opt {uwu}
            |> bet(x) => cooked x +_+ 1 >_< xD
            |> nope => cooked 99 >_< xD
          {owo}
          cooked 0 >_<
        {owo}
        cook eval_res |d-_-b ok_flag, d-_-b v| ~> d-_-b {uwu}
          jk res ~> dang(7) >_<
          vibe ok_flag </3 0 {uwu} res ~> nice(v) >_< {owo}
          vibe_check res {uwu}
            |> nice(n) => cooked n *_* 2 >_< xD
            |> dang(e) => cooked 0 -_- e >_< xD
          {owo}
          cooked 0 >_<
        {owo}
        cook eval_shape |d-_-b kind, d-_-b w, d-_-b h| ~> d-_-b {uwu}
          jk s ~> Shape's Empty >_<
          vibe kind </3 1 {uwu}
            s ~> Shape's Rect w / h // >_<
          {owo} hold kind </3 0 {uwu}
            s ~> Shape's Circle w // >_<
          {owo}
          vibe_check s {uwu}
            |> Shape's Empty => cooked 11 >_< xD
            |> Shape's Circle(r) => cooked r *_* r >_< xD
            |> Shape's Rect(a, b) => cooked a *_* b >_< xD
          {owo}
          cooked 0 >_<
        {owo}
    "#;
    let wasm =
        compile_source_to_wasm(src).expect("Option, Result, and Enum vibe_check should compile");
    assert_eq!(&wasm[0..4], &WASM_MAGIC);

    #[cfg(feature = "std")]
    {
        let out = std::process::Command::new("node")
            .arg("-e")
            .arg(format!(
                "const bytes = new Uint8Array({wasm:?});\
                 const imp = {{ env: {{ ui_set_text(){{}}, ui_notify(){{}}, vfs_sync(){{}}, hr_print_i32(){{}}, hr_print_str(){{}} }} }};\
                 const inst = new WebAssembly.Instance(new WebAssembly.Module(bytes), imp).exports;\
                 const r = [inst.eval_opt(0, 41), inst.eval_opt(1, 41), inst.eval_res(0, 10), inst.eval_res(1, 10), inst.eval_shape(0, 5, 6), inst.eval_shape(1, 5, 6), inst.eval_shape(2, 5, 6)];\
                 console.log(r.join(','));"
            ))
            .output()
            .expect("node should execute option/result/enum WebAssembly");
        assert!(
            out.status.success(),
            "node wasm err: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "99,42,-7,20,11,25,30"
        );
    }
}

#[test]
#[cfg(feature = "std")]
fn test_wasm_short_circuit_runtime_side_effects() {
    let src = r#"
        cook bump || ~> d-_-b {uwu}
          state_count ~> state_count +_+ 1 >_<
          cooked 5 >_<
        {owo}
        cook run_and |d-_-b lhs| ~> d-_-b {uwu}
          cooked lhs &&> (bump //) >_<
        {owo}
        cook run_or |d-_-b lhs| ~> d-_-b {uwu}
          cooked lhs ||> (bump //) >_<
        {owo}
    "#;
    let wasm = compile_source_to_wasm(src).expect("short-circuit WASM module should compile");
    let out = std::process::Command::new("node")
        .arg("-e")
        .arg(format!(
            "const bytes = new Uint8Array({wasm:?});\
             const imp = {{ env: {{ ui_set_text(){{}}, ui_notify(){{}}, vfs_sync(){{}}, hr_print_i32(){{}}, hr_print_str(){{}} }} }};\
             const ex = new WebAssembly.Instance(new WebAssembly.Module(bytes), imp).exports;\
             const a0 = ex.run_and(0); const c0 = ex.state_count.value;\
             const a1 = ex.run_and(2); const c1 = ex.state_count.value;\
             const o1 = ex.run_or(7);  const c2 = ex.state_count.value;\
             const o0 = ex.run_or(0);  const c3 = ex.state_count.value;\
             console.log([a0, c0, a1, c1, o1, c2, o0, c3].join(','));"
        ))
        .output()
        .expect("node should execute WebAssembly");
    assert!(
        out.status.success(),
        "node wasm err: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "0,0,1,1,1,1,1,2"
    );
}

#[test]
fn test_loud_errors_on_unknown_identifiers_calls_and_malformed_ui_intrinsics() {
    let bad_ident = "cook f || ~> d-_-b {uwu} cooked missing_var >_< {owo}";
    let err1 = compile_source_to_wasm(bad_ident).expect_err("unknown ident must error");
    assert!(err1.contains("missing_var"), "unexpected error: {err1}");

    let bad_fn = "cook f || ~> d-_-b {uwu} cooked undeclared_fn 1 // >_< {owo}";
    let err2 = compile_source_to_wasm(bad_fn).expect_err("unknown fn must error");
    assert!(err2.contains("undeclared_fn"), "unexpected error: {err2}");

    let bad_ui = "cook f |d-_-b id| ~> d-_-b {uwu} ui_set_text id / 1 // >_< cooked 0 >_< {owo}";
    let err3 = compile_source_to_wasm(bad_ui).expect_err("non-string ui_set_text must error");
    assert!(err3.contains("ui_set_text"), "unexpected error: {err3}");
}

#[test]
fn test_struct_trait_and_method_wasm_execution() {
    let src = "drip Packet {uwu}\n    d-_-b count >_<\n    d-_-b size >_<\n{owo}\naura Measurable {uwu}\n    cook total |me| ~> d-_-b >_<\n{owo}\nlock_in Packet's Measurable {uwu}\n    cook total |me| ~> d-_-b {uwu}\n        cooked my count *_* my size >_<\n    {owo}\n{owo}\ncook run_pkt |d-_-b c, d-_-b s| ~> d-_-b {uwu}\n    fr Packet p ~> Packet {| count: c, size: s |} >_<\n    cooked p's total // >_<\n{owo}\n";
    let wasm = compile_source_to_wasm(src).expect("struct/aura/lock_in wasm codegen should pass");
    #[cfg(feature = "std")]
    {
        let hex_bytes: String = wasm.iter().map(|b| format!("{b:02x}")).collect();
        let out = std::process::Command::new("node")
            .arg("-e")
            .arg(format!(
                "const bytes = Buffer.from('{hex_bytes}', 'hex');\
                 const mod = new WebAssembly.Module(bytes);\
                 const inst = new WebAssembly.Instance(mod, {{ env: {{ ui_set_text:()=>{{}}, ui_notify:()=>{{}}, vfs_sync:()=>{{}}, hr_print_i32:()=>{{}}, hr_print_str:()=>{{}} }} }});\
                 console.log(inst.exports.run_pkt(64, 1460));"
            ))
            .output()
            .expect("node should execute struct/method WebAssembly");
        assert!(
            out.status.success(),
            "node wasm err: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "93440");
    }
}

#[test]
fn test_wasm_export_dedup_string_pool_limit_and_parser_utf8_hardening() {
    let src = "jk d-_-b memory ~> 1 >_<\njk d-_-b dup ~> 2 >_<\ncook dup || ~> d-_-b {uwu} cooked 10 >_< {owo}\npride m1 {uwu} cook helper || ~> d-_-b {uwu} cooked 20 >_< {owo} {owo}\npride m2 {uwu} cook helper || ~> d-_-b {uwu} cooked 30 >_< {owo} {owo}\ncook entry || ~> d-_-b {uwu} cooked (dup //) +_+ (m1's helper //) +_+ (m2's helper //) >_< {owo}\n";
    let wasm = compile_source_to_wasm(src).expect("colliding export candidates must deduplicate");
    #[cfg(feature = "std")]
    {
        let hex_bytes: String = wasm.iter().map(|b| format!("{b:02x}")).collect();
        let out = std::process::Command::new("node")
            .arg("-e")
            .arg(format!(
                "const bytes = Buffer.from('{hex_bytes}', 'hex');\
                 const mod = new WebAssembly.Module(bytes);\
                 const inst = new WebAssembly.Instance(mod, {{ env: {{ ui_set_text:()=>{{}}, ui_notify:()=>{{}}, vfs_sync:()=>{{}}, hr_print_i32:()=>{{}}, hr_print_str:()=>{{}} }} }});\
                 console.log(inst.exports.entry());"
            ))
            .output()
            .expect("node should instantiate deduplicated wasm");
        assert!(
            out.status.success(),
            "node wasm err: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "60");
    }

    let huge_lit = "Z".repeat(36_000);
    let huge_src = format!(
        "drip Boxed {{uwu}} d-_-b v >_< {{owo}}\n\
         cook f || ~> d-_-b {{uwu}}\n\
           ngl {{{{{huge_lit}}}}} >_<\n\
           fr Boxed b ~> Boxed {{| v: 1337 |}} >_<\n\
           fr $_$ cat ~> {{{{ok:}}}} o_o {{{{done}}}} >_<\n\
           ngl cat >_<\n\
           cooked b's v >_<\n\
         {{owo}}"
    );
    let huge_wasm =
        compile_source_to_wasm(&huge_src).expect(">32 KiB StringPool must dynamically grow arena");
    #[cfg(feature = "std")]
    {
        let huge_hex: String = huge_wasm.iter().map(|b| format!("{b:02x}")).collect();
        let huge_out = std::process::Command::new("node")
            .arg("-e")
            .arg(format!(
                "const bytes = Buffer.from('{huge_hex}', 'hex');\
                 const seen = []; let mem;\
                 const inst = new WebAssembly.Instance(new WebAssembly.Module(bytes), {{ env: {{\
                   ui_set_text(){{}}, ui_notify(){{}}, vfs_sync(){{}}, hr_print_i32(){{}},\
                   hr_print_str(p, l) {{ seen.push(Buffer.from(mem.buffer, p, l).toString('utf8')); }}\
                 }} }});\
                 mem = inst.exports.memory;\
                 const rv = inst.exports.f();\
                 const roOk = seen[0].length === 36000 && seen[0][0] === 'Z' && seen[0][35999] === 'Z';\
                 const postRo = Buffer.from(mem.buffer, 4096, 36000).toString('utf8');\
                 const uncorrupted = postRo === seen[0];\
                 console.log([rv, roOk, uncorrupted, seen[1], inst.exports.__hr_arena_ptr.value > 40096].join(','));"
            ))
            .output()
            .expect("node should execute >32 KiB string pool wasm");
        assert!(
            huge_out.status.success(),
            "huge wasm err: {}",
            String::from_utf8_lossy(&huge_out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&huge_out.stdout).trim(),
            "1337,true,true,ok:done,true"
        );
    }

    let empty_prog = crate::parser::parse(Vec::new()).expect("empty token vec must parse cleanly");
    assert!(empty_prog.items.is_empty());

    let utf8_tokens = crate::lexer::tokenize("ngl {{\\é}} >_<")
        .expect("multi-byte UTF-8 after unknown backslash escape must lex cleanly");
    assert!(matches!(
        &utf8_tokens[1].kind,
        crate::lexer::token::TokenKind::StringLit(s) if s == "\\é"
    ));
}

#[test]
#[cfg(feature = "std")]
fn test_mir_unified_wasm_floats_crashout_closures_interp_u32max_readin_and_ghosted() {
    let src = r#"
og u32 U32_TOP ~> 4294967295 >_<
og u64 U64_MASK ~> 0xFFFF_FFFF_FFFF_FFFF >_<

jk d-_-b audit_hits ~> 0 >_<
stan Audit for {{watched_*}} {uwu}
    before {uwu}
        audit_hits ~> audit_hits +_+ 1 >_<
    {owo}
{owo}

plz_follow cook watched_work |d-_-b x| ~> d-_-b {uwu}
    cooked x +_+ 1 >_<
{owo}

drip Dropper {uwu}
    d-_-b slot >_<
{owo}

lock_in Dropper's Crashout {uwu}
    cook on_crashout |&jk me| {uwu}
        (my slot) 1337 777 >_<
    {owo}
{owo}

cook add_floats |d-__-b a, d-__-b b| ~> d-__-b {uwu}
    cooked (a *_* b) +_+ 0.25 >_<
{owo}

cook double_fn |d-_-b x| ~> d-_-b {uwu}
    cooked x *_* 2 >_<
{owo}

cook apply_fn ||d-_-b| ~> d-_-b f, d-_-b v| ~> d-_-b {uwu}
    cooked f v // >_<
{owo}

cook test_all || ~> d-_-b {uwu}
    fr d-__-b fv ~> add_floats 3.5 / 4.0 // >_<
    fr d-_-b fn_res ~> apply_fn double_fn / 21 // >_<
    fr d-_-b offset ~> 100 >_<
    fr d-_-b clos_res ~> apply_fn (\~/ |d-_-b v| => offset +_+ v /~\) / 7 // >_<
    fr u32 top32 ~> U32_TOP >_<
    fr u64 top64 ~> U64_MASK /_/ 2 >_<
    fr vibes u_ok ~> (top32 =_= 4294967295) &&> (top64 </3 1000000000) >_<
    fr d-_-b sh ~> ((1 <<> 8) <>> 2) >_<
    ngl {{{fv={{fv}},n={{fn_res}},ok={{u_ok}}}}} >_<
    {uwu}
        fr Dropper d ~> Dropper {| slot: 1024 |} >_<
    {owo}
    fr d-_-b dropped ~> 67 1024 >_<
    watched_work 1 // >_<
    ghosted Audit >_<
    watched_work 2 // >_<
    <<< line_in >_<
    ngl ({{in:}} o_o line_in) >_<
    cooked fn_res +_+ clos_res +_+ dropped +_+ sh +_+ (audit_hits *_* 1000) >_<
{owo}
"#;
    let wasm =
        compile_source_to_wasm(src).expect("unified MIR CompatI32 wasm must compile all features");
    let hex: String = wasm.iter().map(|b| format!("{b:02x}")).collect();
    let out = std::process::Command::new("node")
        .arg("-e")
        .arg(format!(
            "const bytes = Buffer.from('{hex}', 'hex');\
             const logs = []; let mem;\
             const inst = new WebAssembly.Instance(new WebAssembly.Module(bytes), {{ env: {{\
               ui_set_text(){{}}, ui_notify(){{}}, vfs_sync(){{}},\
               hr_print_i32(v) {{ logs.push(String(v)); }},\
               hr_print_str(p, l) {{ logs.push(Buffer.from(mem.buffer, p, l).toString('utf8')); }},\
               hr_read_line(p, maxLen) {{\
                 const msg = Buffer.from('hello-stdin', 'utf8');\
                 new Uint8Array(mem.buffer, p, msg.length).set(msg);\
                 return msg.length;\
               }}\
             }} }});\
             mem = inst.exports.memory;\
             const fRet = inst.exports.add_floats(2.5, 4.0);\
             const res = inst.exports.test_all();\
             console.log(JSON.stringify({{ fRet, res, logs }}));"
        ))
        .output()
        .expect("node must execute unified MIR CompatI32 wasm");
    assert!(
        out.status.success(),
        "node err: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    // fRet = 2.5*4.0 + 0.25 = 10.25
    // res = 42 + 107 + 777 + 64 + 1000 = 1990
    assert!(stdout.contains("\"fRet\":10.25"), "got: {stdout}");
    assert!(stdout.contains("\"res\":1990"), "got: {stdout}");
    assert!(
        stdout.contains("fv=14.25,n=42,ok=love"),
        "non-string interpolation mismatch: {stdout}"
    );
    assert!(
        stdout.contains("in:hello-stdin"),
        "ReadIn (<<<) mismatch: {stdout}"
    );
}

#[test]
fn test_wasm_print_bool_and_char_parity() {
    let src = r#"
cook main || ~> d-_-b {uwu}
    fr vibes yes_v ~> love >_<
    fr vibes no_v ~> nah >_<
    ngl yes_v >_<
    ngl no_v >_<
    ngl (3 <3 5) >_<
    ngl (5 <3 3) >_<
    ngl 'A' >_<
    cooked 0 >_<
{owo}
main // >_<
"#;
    let wasm =
        compile_source_to_wasm(src).expect("bool and char printing must compile cleanly to Wasm");
    let hex: String = wasm.iter().map(|b| format!("{b:02x}")).collect();
    let script = r#"
const bytes = Buffer.from("__HEX__", "hex");
const logs = [];
let mem;
const inst = new WebAssembly.Instance(new WebAssembly.Module(bytes), {
  env: {
    ui_set_text() {},
    ui_notify() {},
    vfs_sync() {},
    hr_print_i32(v) { logs.push("i32:" + String(v)); },
    hr_print_str(p, l) { logs.push(Buffer.from(mem.buffer, p, l).toString("utf8")); },
  },
});
mem = inst.exports.memory;
inst.exports.main();
console.log(JSON.stringify(logs));
"#
    .replace("__HEX__", &hex);
    let out = std::process::Command::new("node")
        .arg("-e")
        .arg(script)
        .output()
        .expect("node must execute bool/char Wasm module");
    assert!(
        out.status.success(),
        "node err: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        stdout.trim(),
        r#"["love","nah","love","nah","A"]"#,
        "Wasm bool/char printing must match native love/nah/char output: {stdout}"
    );
}
