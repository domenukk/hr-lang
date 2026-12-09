extern crate alloc;

use hr_frontend::lexer::token::LIT_EQUAL;
use target_lexicon::Triple;

/// Canonical HR-OS userspace HTTP webserver program exercising FFI (`jailbreak`),
/// string concatenation (`o_o`), conditionals (`vibe`/`mid`), loops (`yolo`),
/// and EOS equality comparisons (`LIT_EQUAL`) on Cranelift.
fn webserver_hros_source() -> String {
    format!(
        r#"~//~ ── Configuration ─────────────────────────────────
og d-_-b PORT ~> 80 >_<
og d-_-b RECV_BUF_SIZE ~> 4096 >_<
og d-_-b RESP_BUF_SIZE ~> 4096 >_<

~//~ ── FFI: kernel runtime functions ─────────────────
jailbreak {{{{rust}}}} {{uwu}}
    cook hr_tcp_listen  |d-_-b port|                              ~> d-_-b >_<
    cook hr_tcp_accept  |d-_-b fd|                                ~> d-_-b >_<
    cook hr_tcp_send    |d-_-b fd, $_$ buf, d-_-b len|            ~> d-_-b >_<
    cook hr_tcp_recv    |d-_-b fd, d-_-b buf, d-_-b len|         ~> d-_-b >_<
    cook hr_tcp_close   |d-_-b fd|                                >_<
    cook hr_print_str   |$_$ ptr|                                 >_<
    cook hr_print_int   |d-_-b val|                               >_<
    cook hr_malloc      |d-_-b size|                              ~> d-_-b >_<
    cook hr_free        |d-_-b ptr|                               >_<
    cook hr_str_concat  |$_$ a, $_$ b|                            ~> $_$ >_<
    cook hr_str_len     |$_$ s|                                   ~> d-_-b >_<
    cook hr_str_dup     |$_$ s|                                   ~> $_$ >_<
    cook hr_str_free    |$_$ s|                                   >_<
    cook hr_memcpy      |d-_-b dst, d-_-b src, d-_-b n|          ~> d-_-b >_<
{{owo}}

cook build_response |$_$ body| ~> $_$ {{uwu}}
    jk $_$ status_line ~> {{{{HTTP/1.0 200 OK}}}} >_<
    jk $_$ content_type ~> {{{{Content-Type: text/html}}}} >_<
    jk $_$ server_hdr ~> {{{{Server: HR-OS/HR-Lang/1.0}}}} >_<
    jk $_$ connection ~> {{{{Connection: close}}}} >_<
    jk $_$ crlf ~> {{{{
}}}} >_<
    jk $_$ resp ~> status_line o_o crlf
        o_o content_type o_o crlf
        o_o server_hdr o_o crlf
        o_o connection o_o crlf
        o_o crlf
        o_o body >_<
    cooked resp >_<
{{owo}}

cook build_page || ~> $_$ {{uwu}}
    jk $_$ html ~> {{{{<!DOCTYPE html>}}}} o_o {{{{<html>}}}}
        o_o {{{{<head><title>HR-OS Webserver</title></head>}}}}
        o_o {{{{<body><h1>HR-OS Webserver</h1></body></html>}}}} >_<
    cooked html >_<
{{owo}}

cook handle_client |d-_-b conn_fd| {{uwu}}
    jk d-_-b req_buf ~> hr_malloc RECV_BUF_SIZE // >_<
    vibe req_buf {eq} 0 {{uwu}}
        hr_print_str {{{{[WS] ERROR: malloc failed for recv buffer}}}} // >_<
        cooked >_<
    {{owo}}
    fr d-_-b req_len ~> hr_tcp_recv conn_fd / req_buf / RECV_BUF_SIZE // >_<
    vibe req_len <=3 0 {{uwu}}
        hr_print_str {{{{[WS] No data received}}}} // >_<
        hr_free req_buf // >_<
        cooked >_<
    {{owo}}
    fr $_$ page ~> build_page // >_<
    fr $_$ response ~> build_response page // >_<
    fr d-_-b resp_len ~> #response >_<
    fr d-_-b sent ~> hr_tcp_send conn_fd / response / resp_len // >_<
    vibe sent <3 0 {{uwu}}
        hr_print_str {{{{[WS] ERROR: send failed}}}} // >_<
    {{owo}} mid {{uwu}}
        hr_print_str {{{{[WS] Response sent successfully}}}} // >_<
    {{owo}}
    hr_free req_buf // >_<
{{owo}}

cook main || ~> d-_-b {{uwu}}
    ngl {{{{HR-OS Webserver}}}} >_<
    fr d-_-b listener ~> hr_tcp_listen PORT // >_<
    vibe listener <3 0 {{uwu}}
        cooked listener >_<
    {{owo}}
    jk d-_-b request_count ~> 0 >_<
    yolo {{uwu}}
        fr d-_-b conn ~> hr_tcp_accept listener // >_<
        vibe conn <3 0 {{uwu}}
            hr_print_str {{{{[WS] Accept failed, retrying...}}}} // >_<
        {{owo}} mid {{uwu}}
            request_count ~> request_count +_+ 1 >_<
            handle_client conn // >_<
            hr_tcp_close conn // >_<
        {{owo}}
    {{owo}}
    cooked 0 >_<
{{owo}}

fr d-_-b _result ~> main // >_<
"#,
        eq = LIT_EQUAL
    )
}

#[test]
fn test_compile_webserver_host() {
    let source = webserver_hros_source();
    let result = hr_codegen_cl::compile(&source, Triple::host());
    match result {
        Ok(module) => {
            println!(
                "HOST: Compiled {} functions, {} bytes total",
                module.functions.len(),
                module
                    .functions
                    .iter()
                    .map(|(_, code)| code.len())
                    .sum::<usize>()
            );
        }
        Err(errors) => {
            for e in &errors {
                eprintln!("Error: {}", e);
            }
            panic!("HOST compilation failed");
        }
    }
}

#[test]
fn test_compile_webserver_none() {
    let source = webserver_hros_source();
    let triple: Triple = "x86_64-unknown-none".parse().unwrap();
    let result = hr_codegen_cl::compile(&source, triple);
    match result {
        Ok(module) => {
            println!(
                "NONE: Compiled {} functions, {} bytes total",
                module.functions.len(),
                module
                    .functions
                    .iter()
                    .map(|(_, code)| code.len())
                    .sum::<usize>()
            );
        }
        Err(errors) => {
            for e in &errors {
                eprintln!("Error: {}", e);
            }
            panic!("NONE compilation failed");
        }
    }
}

#[test]
fn test_compile_jit_simple_return() {
    let source = "cooked 42 +_+ 8 >_<";
    let triple: Triple = "x86_64-unknown-none".parse().unwrap();
    let syms = hr_codegen_cl::SymbolTable::new();
    let code = hr_codegen_cl::compile_jit(source, triple, &syms)
        .expect("JIT compile 'cooked 42 +_+ 8 >_<' must succeed");
    assert!(!code.is_empty(), "JIT code must not be empty");
    println!("JIT simple return: {} bytes", code.len());
}

#[test]
fn test_compile_jit_inter_function_calls_trampoline() {
    let source = r#"
        cook helper |d-_-b x| ~> d-_-b {uwu}
            cooked x *_* 2 >_<
        {owo}

        cook main | | ~> d-_-b {uwu}
            cooked helper 21 // >_<
        {owo}
    "#;
    let triple: Triple = "x86_64-unknown-none".parse().unwrap();
    let syms = hr_codegen_cl::SymbolTable::new();
    let code = hr_codegen_cl::compile_jit_at(source, triple, &syms, 0x10000)
        .expect("JIT compile inter-function calls must succeed");
    assert!(!code.is_empty(), "JIT code must not be empty");
    assert!(
        code.len() > 32,
        "JIT code must contain jump table + function bodies"
    );
    assert_eq!(code[0], 0x48, "First trampoline starts with movabs rax");
    assert_eq!(code[1], 0xb8, "First trampoline opcode 0x48 0xb8");
    assert_eq!(code[16], 0x48, "Second trampoline starts with movabs rax");
    assert_eq!(code[17], 0xb8, "Second trampoline opcode 0x48 0xb8");
}
