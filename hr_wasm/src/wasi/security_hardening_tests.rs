//! Security regression tests for `hr_wasm` JIT sandbox and WASI P1/P3 capability hardening.

extern crate std;
use alloc::{boxed::Box, string::String, vec, vec::Vec};
use core::sync::atomic::Ordering;

use super::{
    fs_poll::{wasi_path_open, wasi_poll_oneoff},
    set_wasi_ctx, wasi_fd_read, wasi_fd_seek, wasi_fd_write, WasiCtx, WasiFdRights, WasiNetPolicy,
    ERRNO_BADF, ERRNO_INVAL, ERRNO_NOTCAPABLE, ERRNO_SUCCESS,
};
use crate::{
    platform::test_stubs::{
        last_opened_path_bytes, MockPlatformGuard, MOCK_FILE_FD, MOCK_NEXT_SOCKET_FD,
        MOCK_OPEN_RETURN_FD,
    },
    runtime::{run_wasm, set_active_task_context, TaskContext, WasmTrapKind},
    translate::{
        compile_wasm, get_active_call_depth_ptr, get_active_func_addrs_ptr, WASM_CALL_DEPTH,
        WASM_FUNC_ADDRS, WASM_FUNC_ADDRS_LIMIT,
    },
    wasi_p3::{
        fs::{Descriptor, DescriptorFlags, OpenFlags},
        http::{client, Fields, Method, Request, Scheme},
        random,
        sockets::{ip_name_lookup, IpAddressFamily, IpSocketAddress, TcpSocket, UdpSocket},
        tmpl, ErrorCode,
    },
};

fn push_uleb128(out: &mut Vec<u8>, mut val: u64) {
    loop {
        let mut byte = (val & 0x7F) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if val == 0 {
            break;
        }
    }
}

fn push_section(wasm: &mut Vec<u8>, id: u8, payload: &[u8]) {
    wasm.push(id);
    push_uleb128(wasm, payload.len() as u64);
    wasm.extend_from_slice(payload);
}

/// Builds a minimal valid wasm32 module exporting `_start() -> i32` with custom body bytes.
fn build_single_fn_wasm(with_memory: bool, body_ops: &[u8]) -> Vec<u8> {
    let mut wasm = Vec::from(&b"\0asm\x01\x00\x00\x00"[..]);
    // Type 0: () -> i32
    push_section(&mut wasm, 1, &[1, 0x60, 0, 1, 0x7F]);
    // Function 0 -> type 0
    push_section(&mut wasm, 3, &[1, 0]);
    if with_memory {
        // Memory 0: min=1 page, max=2 pages
        push_section(&mut wasm, 5, &[1, 0x01, 1, 2]);
    }
    // Export "_start" -> func 0
    let mut exp = vec![1, 6];
    exp.extend_from_slice(b"_start");
    exp.extend_from_slice(&[0x00, 0]);
    push_section(&mut wasm, 7, &exp);
    // Code section: 0 declared locals + body_ops + End(0x0B)
    let mut fn_body = vec![0u8];
    fn_body.extend_from_slice(body_ops);
    fn_body.push(0x0B);
    let mut code = vec![1u8];
    push_uleb128(&mut code, fn_body.len() as u64);
    code.extend_from_slice(&fn_body);
    push_section(&mut wasm, 10, &code);
    wasm
}

#[test]
fn test_default_deny_net_policy_blocks_all_wasi_p3_http_sockets_and_dns() {
    let _guard = MockPlatformGuard::acquire();
    let mut mem = vec![0u8; 1024];
    let mut ctx = Box::new(WasiCtx::new(mem.as_mut_ptr() as u64, mem.len() as u64));
    assert_eq!(ctx.net_policy, WasiNetPolicy::DENY_ALL);
    unsafe {
        set_active_task_context(core::ptr::null_mut());
        set_wasi_ctx(&mut *ctx as *mut WasiCtx);
    }
    MOCK_NEXT_SOCKET_FD.store(88, Ordering::SeqCst);

    // TCP, UDP, and DNS all fail closed with ErrorCode::Perm under default DENY_ALL.
    assert_eq!(
        TcpSocket::create(IpAddressFamily::Ipv4).err(),
        Some(ErrorCode::Perm)
    );
    assert_eq!(
        UdpSocket::create(IpAddressFamily::Ipv4).err(),
        Some(ErrorCode::Perm)
    );
    assert_eq!(
        ip_name_lookup::resolve_addresses("example.com").err(),
        Some(ErrorCode::Perm)
    );

    // HTTP client denies loopback, private RFC 1918, public IP, and hostname under DENY_ALL.
    for auth in [
        "127.0.0.1:8080",
        "10.0.2.2:80",
        "93.184.216.34:80",
        "example.com:80",
    ] {
        let mut req = Request::get("/");
        req.set_authority(Some(String::from(auth)));
        assert_eq!(
            client::send(req).err(),
            Some(ErrorCode::Perm),
            "authority {auth} must be denied by default WasiNetPolicy::DENY_ALL"
        );
    }

    // Opting into LOOPBACK_ONLY allows TcpSocket creation + narrows 0.0.0.0 bind to 127.0.0.1,
    // while still blocking RFC 1918, public IPs, and external DNS resolver queries.
    ctx.set_net_policy(WasiNetPolicy::LOOPBACK_ONLY);
    let mut sock = TcpSocket::create(IpAddressFamily::Ipv4).expect("loopback policy allows create");
    assert_eq!(
        sock.bind(IpSocketAddress::ipv4(192, 168, 1, 10, 8080))
            .err(),
        Some(ErrorCode::Perm)
    );
    assert_eq!(
        sock.connect(IpSocketAddress::ipv4(93, 184, 216, 34, 80))
            .err(),
        Some(ErrorCode::Perm)
    );
    assert_eq!(
        sock.connect(IpSocketAddress::ipv4(10, 0, 0, 1, 80)).err(),
        Some(ErrorCode::Perm)
    );
    assert_eq!(
        ip_name_lookup::resolve_addresses("example.com").err(),
        Some(ErrorCode::Perm)
    );

    let mut pub_req = Request::get("/index.html");
    pub_req.set_authority(Some(String::from("93.184.216.34:80")));
    assert_eq!(client::send(pub_req).err(), Some(ErrorCode::Perm));

    unsafe {
        set_wasi_ctx(core::ptr::null_mut());
    }
}

#[test]
fn test_http_cl_te_smuggling_rejected_by_client() {
    let _guard = MockPlatformGuard::acquire();
    let mut mem = vec![0u8; 512];
    let mut ctx = Box::new(WasiCtx::with_net_policy(
        mem.as_mut_ptr() as u64,
        mem.len() as u64,
        WasiNetPolicy::LOOPBACK_ONLY,
    ));
    unsafe {
        set_active_task_context(core::ptr::null_mut());
        set_wasi_ctx(&mut *ctx as *mut WasiCtx);
    }

    // Body + Transfer-Encoding: chunked MUST be rejected with ErrorCode::Inval.
    let mut cl_te_headers = Fields::new();
    cl_te_headers.append(String::from("Transfer-Encoding"), b"chunked".to_vec());
    let req_body_te = Request {
        method: Method::Post,
        path_with_query: Some(String::from("/submit")),
        scheme: Some(Scheme::Http),
        authority: Some(String::from("127.0.0.1:8080")),
        headers: cl_te_headers,
        body: b"0\r\n\r\nGET /admin HTTP/1.1\r\n\r\n".to_vec(),
    };
    assert_eq!(client::send(req_body_te).err(), Some(ErrorCode::Inval));

    // Explicit Content-Length header + Transfer-Encoding MUST also be rejected.
    let mut hdr_both = Fields::new();
    hdr_both.append(String::from("Content-Length"), b"4".to_vec());
    hdr_both.append(String::from("transfer-encoding"), b"chunked".to_vec());
    let req_both = Request {
        method: Method::Post,
        path_with_query: Some(String::from("/")),
        scheme: Some(Scheme::Http),
        authority: Some(String::from("127.0.0.1:8080")),
        headers: hdr_both,
        body: Vec::new(),
    };
    assert_eq!(client::send(req_both).err(), Some(ErrorCode::Inval));

    unsafe {
        set_wasi_ctx(core::ptr::null_mut());
    }
}

#[test]
fn test_path_open_rights_intersection_sandbox_root_and_poll_oneoff_zeroing() {
    let _guard = MockPlatformGuard::acquire();
    let mut mem = vec![0u8; 4096];
    let mem_base = mem.as_mut_ptr() as u64;
    let mut ctx = Box::new(WasiCtx::new(mem_base, mem.len() as u64));

    // Host "/" and traversal roots are strictly forbidden.
    assert_eq!(ctx.set_sandbox_root(b"/"), Err(ERRNO_NOTCAPABLE));
    assert_eq!(ctx.set_sandbox_root(b"///"), Err(ERRNO_NOTCAPABLE));
    assert_eq!(ctx.set_sandbox_root(b"relative/dir"), Err(ERRNO_NOTCAPABLE));
    assert_eq!(
        ctx.set_sandbox_root(b"/sandbox/../etc"),
        Err(ERRNO_NOTCAPABLE)
    );
    assert_eq!(ctx.set_sandbox_root(b"/sandbox/tenant_alpha/"), Ok(()));
    assert_eq!(ctx.sandbox_root(), b"/sandbox/tenant_alpha");

    // Restrict directory FD 3 inheriting rights strictly to READ | CLOSE (no WRITE, no SEEK).
    assert_eq!(
        ctx.set_dir_inheriting_rights(
            3,
            WasiFdRights(WasiFdRights::READ.0 | WasiFdRights::CLOSE.0),
        ),
        Ok(())
    );
    unsafe {
        set_active_task_context(core::ptr::null_mut());
        set_wasi_ctx(&mut *ctx as *mut WasiCtx);
    }

    let rel = b"dir/./report.txt";
    mem[0..rel.len()].copy_from_slice(rel);
    MOCK_OPEN_RETURN_FD.store(55, Ordering::SeqCst);
    MOCK_FILE_FD.store(55, Ordering::SeqCst);

    // O_CREAT (1) and O_TRUNC (8) are rejected when parent lacks WRITE inheriting right.
    assert_eq!(
        wasi_path_open(3, 0, 0, rel.len() as i32, 1, -1, -1, 0, 128),
        ERRNO_NOTCAPABLE
    );
    assert_eq!(
        wasi_path_open(3, 0, 0, rel.len() as i32, 8, -1, -1, 0, 128),
        ERRNO_NOTCAPABLE
    );

    // Guest requests ALL rights (`-1`), but opened FD only receives intersected READ | CLOSE!
    assert_eq!(
        wasi_path_open(3, 0, 0, rel.len() as i32, 0, -1, -1, 0, 128),
        ERRNO_SUCCESS
    );
    assert_eq!(
        last_opened_path_bytes(),
        b"/sandbox/tenant_alpha/dir/report.txt"
    );
    let opened_fd = u32::from_le_bytes(mem[128..132].try_into().unwrap()) as i32;
    assert_eq!(opened_fd, 4);

    // Setup valid iovec at 256 -> [512..520): write and seek MUST fail with ERRNO_BADF, read succeeds.
    mem[256..260].copy_from_slice(&512u32.to_le_bytes());
    mem[260..264].copy_from_slice(&8u32.to_le_bytes());
    assert_eq!(wasi_fd_write(opened_fd, 256, 1, 300), ERRNO_BADF);
    assert_eq!(wasi_fd_seek(opened_fd, 0, 0, 300), ERRNO_BADF);
    assert_eq!(wasi_fd_read(opened_fd, 256, 1, 300), ERRNO_SUCCESS);

    // WASI P3 Descriptor::open_at also confines under the active sandbox root and fails when cleared.
    let dir = Descriptor::preopened_root();
    MOCK_OPEN_RETURN_FD.store(-1, Ordering::SeqCst);
    assert_eq!(
        dir.open_at(
            b"notes.bin",
            OpenFlags::default(),
            DescriptorFlags::READ_ONLY
        )
        .err(),
        Some(ErrorCode::NoEnt)
    );
    assert_eq!(last_opened_path_bytes(), b"/sandbox/tenant_alpha/notes.bin");

    ctx.clear_sandbox_root();
    assert_eq!(
        wasi_path_open(3, 0, 0, rel.len() as i32, 0, 0, 0, 0, 128),
        ERRNO_NOTCAPABLE
    );
    assert_eq!(
        dir.open_at(
            b"notes.bin",
            OpenFlags::default(),
            DescriptorFlags::READ_ONLY
        )
        .err(),
        Some(ErrorCode::Perm)
    );

    // poll_oneoff zero-initializes all 32-byte events (wiping 0xAA canary padding) and validates FDs.
    assert_eq!(wasi_poll_oneoff(1024, 2048, 0, 3072), ERRNO_INVAL);
    // Sub 0: clock (tag=0, userdata=0x1122334455667788); Sub 1: fd_write on read-only opened_fd -> BADF!
    mem[1024..1120].fill(0);
    mem[1024..1032].copy_from_slice(&0x1122_3344_5566_7788u64.to_le_bytes());
    mem[1032] = 0;
    mem[1072..1080].copy_from_slice(&0xAABB_CCDD_EEFF_0011u64.to_le_bytes());
    mem[1080] = 2; // FD_WRITE
    mem[1088..1092].copy_from_slice(&opened_fd.to_le_bytes());
    mem[2048..2112].fill(0xAA);
    assert_eq!(wasi_poll_oneoff(1024, 2048, 2, 3072), ERRNO_SUCCESS);
    assert_eq!(u32::from_le_bytes(mem[3072..3076].try_into().unwrap()), 2);
    assert_eq!(
        u64::from_le_bytes(mem[2048..2056].try_into().unwrap()),
        0x1122_3344_5566_7788
    );
    assert_eq!(u16::from_le_bytes(mem[2056..2058].try_into().unwrap()), 0);
    assert_eq!(&mem[2059..2064], &[0u8; 5]); // padding zeroed!
    assert_eq!(&mem[2074..2080], &[0u8; 6]); // padding zeroed!
    assert_eq!(
        u64::from_le_bytes(mem[2080..2088].try_into().unwrap()),
        0xAABB_CCDD_EEFF_0011
    );
    assert_eq!(
        u16::from_le_bytes(mem[2088..2090].try_into().unwrap()),
        ERRNO_BADF as u16
    );
    assert_eq!(mem[2090], 2);

    unsafe {
        set_wasi_ctx(core::ptr::null_mut());
    }
}

#[test]
fn test_tmpl_per_context_isolation_and_csprng_random_quality() {
    let _guard = MockPlatformGuard::acquire();
    let mut mem_a = vec![0u8; 256];
    let mut mem_b = vec![0u8; 256];
    let mut ctx_a = Box::new(WasiCtx::new(mem_a.as_mut_ptr() as u64, mem_a.len() as u64));
    let mut ctx_b = Box::new(WasiCtx::new(mem_b.as_mut_ptr() as u64, mem_b.len() as u64));

    unsafe {
        set_active_task_context(core::ptr::null_mut());
        set_wasi_ctx(&mut *ctx_a as *mut WasiCtx);
    }
    let t_a = tmpl::template_parse("---\nparams:\n  - secret = str\n---\nA={{ secret }}");
    let c_a = tmpl::context_new();
    assert_eq!(t_a, 0);
    assert_eq!(c_a, 0);
    assert_eq!(
        tmpl::context_set_str(c_a, "secret", "TOP_SECRET_TENANT_A"),
        0
    );

    // Switch to tenant B: handle 0 must NOT exist or expose tenant A's template/context!
    unsafe {
        set_wasi_ctx(&mut *ctx_b as *mut WasiCtx);
    }
    assert!(tmpl::template_render(t_a, c_a).is_err());
    assert_eq!(tmpl::template_param_count(t_a), -1);
    assert_eq!(tmpl::context_set_str(c_a, "secret", "overwrite"), -1);

    // Switch back to tenant A: secret remains intact until drop clears it.
    unsafe {
        set_wasi_ctx(&mut *ctx_a as *mut WasiCtx);
    }
    assert_eq!(
        tmpl::template_render(t_a, c_a).unwrap(),
        "A=TOP_SECRET_TENANT_A"
    );
    unsafe {
        set_wasi_ctx(core::ptr::null_mut());
    }
    drop(ctx_a);
    drop(ctx_b);

    // CSPRNG outputs must be high-entropy and non-repeating across consecutive draws.
    let r1 = random::random::get_random_bytes(64);
    let r2 = random::random::get_random_bytes(64);
    assert_eq!(r1.len(), 64);
    assert_ne!(r1, r2);
    assert_ne!(&r1[..32], &r1[32..]);
}

#[test]
fn test_static_offset_u32_limit_operand_spill_budget_and_no_dangling_stack_ptrs() {
    let _guard = MockPlatformGuard::acquire();
    // 1. Verify active JIT global pointers NEVER point into stack-local TaskContext frames.
    let mut dummy_task = TaskContext {
        task_id: 77,
        call_depth: 0,
        trap_kind: WasmTrapKind::None,
        jmp_buf_armed: false,
        wasi_ctx: core::ptr::null_mut(),
        func_addrs: [0; WASM_FUNC_ADDRS_LIMIT],
        jit_code_base: 0,
        jit_code_size: 0,
    };
    unsafe {
        let _rt = crate::runtime::WasmRuntimeLockGuard::acquire();
        set_active_task_context(&mut dummy_task as *mut TaskContext);
        assert_eq!(
            get_active_func_addrs_ptr(),
            core::ptr::addr_of!(WASM_FUNC_ADDRS) as u64
        );
        assert_eq!(
            get_active_call_depth_ptr(),
            core::ptr::addr_of_mut!(WASM_CALL_DEPTH) as u64
        );
        set_active_task_context(core::ptr::null_mut());
    }

    // 2. Reject memarg.offset > u32::MAX (e.g., 0x1_0000_0000) in wasm32 i32.load (0x28).
    let mut bad_mem_ops = vec![0x41, 0x00, 0x28, 0x02]; // i32.const 0; i32.load align=4
    push_uleb128(&mut bad_mem_ops, (u32::MAX as u64) + 1);
    let bad_wasm = build_single_fn_wasm(true, &bad_mem_ops);
    let err = compile_wasm(&bad_wasm, &[], 0x1000_0000, 0x2000_0000)
        .err()
        .expect("memarg.offset > u32::MAX must be rejected");
    assert!(
        err.contains("u32::MAX") || err.contains("validation") || err.contains("offset"),
        "unexpected error for >32-bit memarg.offset: {err}"
    );

    // 3. Zero-local recursive function that keeps 128 live i64 values across `call 0` MUST be
    // charged a large frame budget (> 8 units/frame) and unwind cleanly with CallStackExhausted!
    let mut spill_ops = Vec::new();
    for k in 0..128i32 {
        spill_ops.push(0x42); // i64.const
        push_uleb128(&mut spill_ops, (k & 0x3F) as u64);
    }
    spill_ops.extend_from_slice(&[0x10, 0x00, 0x1A]); // call 0; drop
    spill_ops.extend(core::iter::repeat_n(0x7C, 127)); // i64.add
    spill_ops.push(0xA7); // i32.wrap_i64
    let spill_wasm = build_single_fn_wasm(false, &spill_ops);
    let mut dummy_mem = vec![0u8; 65_536];
    let res = unsafe {
        run_wasm(
            &spill_wasm,
            (0x1000, 256 * 1024),
            (dummy_mem.as_mut_ptr() as u64, dummy_mem.len()),
        )
    };
    assert_eq!(res.err(), Some("wasm trap: call stack exhausted"));

    // 4. Concurrent multi-thread `run_wasm` is serialized cleanly without table/global races.
    let ret42_wasm = build_single_fn_wasm(false, &[0x41, 42]);
    let ret99_wasm = build_single_fn_wasm(false, &[0x41, 0xE3, 0x00]); // i32.const 99
    std::thread::scope(|s| {
        let w1 = &ret42_wasm;
        let w2 = &ret99_wasm;
        let t1 = s.spawn(move || {
            let mut m = vec![0u8; 65_536];
            for _ in 0..8 {
                let r = unsafe { run_wasm(w1, (0x1000, 65_536), (m.as_mut_ptr() as u64, m.len())) }
                    .unwrap();
                assert_eq!(r.exit_code, 42);
            }
        });
        let t2 = s.spawn(move || {
            let mut m = vec![0u8; 65_536];
            for _ in 0..8 {
                let r = unsafe { run_wasm(w2, (0x1000, 65_536), (m.as_mut_ptr() as u64, m.len())) }
                    .unwrap();
                assert_eq!(r.exit_code, 99);
            }
        });
        t1.join().unwrap();
        t2.join().unwrap();
    });
}
