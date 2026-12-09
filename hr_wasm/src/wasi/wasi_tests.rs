#[cfg(test)]
mod tests {
    use alloc::{boxed::Box, vec};
    use core::sync::atomic::Ordering;

    use super::super::*;
    use crate::platform::test_stubs::{
        MockPlatformGuard, CLOSE_CALL_COUNT, LAST_CLOSED_HOST_FD, MOCK_NEXT_SOCKET_FD,
        PLATFORM_FD_OP_CALLS, SINK_WRITE_ACCEPT_ALL, TCP_OP_CALLS,
    };

    #[test]
    fn test_wasi_ctx_mem_ptr_bounds_check() {
        let ctx = WasiCtx::new(0x1000, 1024);
        // In-bounds accesses
        let ptr1 = ctx.mem_ptr(0, 1024);
        assert_eq!(ptr1 as u64, 0x1000);

        let ptr2 = ctx.mem_ptr(500, 524);
        assert_eq!(ptr2 as u64, 0x1000 + 500);

        let ptr_mut = ctx.mem_ptr_mut(1000, 24);
        assert_eq!(ptr_mut as u64, 0x1000 + 1000);
    }

    #[test]
    #[should_panic(expected = "out of bounds wasm memory access")]
    fn test_wasi_ctx_mem_ptr_oob_panic() {
        let ctx = WasiCtx::new(0x1000, 1024);
        // Out of bounds: 1000 + 25 > 1024
        let ptr = ctx.mem_ptr(1000, 25);
        assert!(ptr.is_null(), "OOB mem_ptr must panic before returning");
    }

    #[test]
    #[should_panic(expected = "out of bounds wasm memory access")]
    fn test_wasi_ctx_mem_ptr_mut_oob_panic() {
        let ctx = WasiCtx::new(0x1000, 1024);
        // Out of bounds: 1024 + 1 > 1024
        let ptr = ctx.mem_ptr_mut(1024, 1);
        assert!(ptr.is_null(), "OOB mem_ptr_mut must panic before returning");
    }

    #[test]
    fn test_wasi_ctx_validate_mem() {
        let ctx = WasiCtx::new(0x1000, 1024);
        assert_eq!(ctx.validate_mem(0, 1024), Ok(()));
        assert_eq!(ctx.validate_mem(1000, 24), Ok(()));
        assert_eq!(ctx.validate_mem(1000, 25), Err(ERRNO_FAULT));
        assert_eq!(ctx.validate_mem(1024, 1), Err(ERRNO_FAULT));
    }

    #[test]
    fn test_wasi_ctx_memory_ceiling_capped() {
        let large_size = 128 * 1024 * 1024; // 128MB
        let ctx = WasiCtx::new(0x1000, large_size);
        assert_eq!(ctx.memory_size, MAX_WASI_MEMORY_BYTES);
        assert_eq!(ctx.memory_size, 64 * 1024 * 1024);
    }

    #[test]
    fn test_wasi_host_bounds_checks_return_errno_fault() {
        let _guard = MockPlatformGuard::acquire();
        let mut test_mem = vec![0u8; 1024];
        let mem_addr = test_mem.as_mut_ptr() as u64;
        let mut wasi_ctx = Box::new(WasiCtx::new(mem_addr, 1024));
        unsafe {
            set_wasi_ctx(&mut *wasi_ctx as *mut WasiCtx);
        }

        // OOB argv_ptr returns ERRNO_FAULT instead of panicking
        assert_eq!(wasi_args_get(2000, 0), ERRNO_FAULT);
        // Negative pointer returns ERRNO_FAULT
        assert_eq!(wasi_args_sizes_get(-1, 0), ERRNO_FAULT);
        // OOB clock timestamp ptr returns ERRNO_FAULT
        assert_eq!(wasi_clock_time_get(0, 0, 1020), ERRNO_FAULT);
        // OOB random buf returns ERRNO_FAULT
        assert_eq!(wasi_random_get(1000, 50), ERRNO_FAULT);
        // OOB filestat ptr returns ERRNO_FAULT
        assert_eq!(wasi_fd_filestat_get(1, 1000), ERRNO_FAULT);
        // OOB path ptr returns ERRNO_FAULT
        assert_eq!(wasi_path_open(3, 0, 1020, 10, 0, 0, 0, 0, 0), ERRNO_FAULT);
        // Negative/OOB checks for fd_write, fd_read, fd_seek, clock_res_get, poll_oneoff
        assert_eq!(wasi_fd_write(1, -1, 1, 100), ERRNO_FAULT);
        assert_eq!(wasi_fd_write(1, 100, 1, -1), ERRNO_FAULT);
        assert_eq!(wasi_fd_write(1, 1020, 1, 100), ERRNO_FAULT);
        assert_eq!(wasi_fd_read(0, -1, 1, 100), ERRNO_FAULT);
        assert_eq!(wasi_fd_read(0, 100, 1, -1), ERRNO_FAULT);
        assert_eq!(wasi_fd_read(0, 1020, 1, 100), ERRNO_FAULT);
        assert_eq!(wasi_fd_seek(0, 0, 0, -1), ERRNO_FAULT);
        assert_eq!(wasi_fd_seek(0, 0, 0, 1020), ERRNO_FAULT);
        assert_eq!(wasi_clock_res_get(0, -1), ERRNO_FAULT);
        assert_eq!(wasi_clock_res_get(0, 1020), ERRNO_FAULT);
        assert_eq!(wasi_poll_oneoff(0, 0, 1, -1), ERRNO_FAULT);
        assert_eq!(wasi_poll_oneoff(0, 0, 1, 1022), ERRNO_FAULT);
    }

    #[test]
    fn test_wasi_path_open_rejects_directory_traversal() {
        let _guard = MockPlatformGuard::acquire();
        let mut test_mem = vec![0u8; 1024];
        let mem_addr = test_mem.as_mut_ptr() as u64;
        let mut wasi_ctx = Box::new(WasiCtx::new(mem_addr, 1024));
        unsafe {
            set_wasi_ctx(&mut *wasi_ctx as *mut WasiCtx);
        }

        let traversal_path = b"../secret.txt";
        test_mem[..traversal_path.len()].copy_from_slice(traversal_path);

        // Path escaping above preopened root ("..") is rejected with ERRNO_NOTCAPABLE
        let res = wasi_path_open(3, 0, 0, traversal_path.len() as i32, 0, 0, 0, 0, 100);
        assert_eq!(res, ERRNO_NOTCAPABLE);

        let nested_traversal = b"foo/bar/../../etc/passwd";
        test_mem[..nested_traversal.len()].copy_from_slice(nested_traversal);
        let res2 = wasi_path_open(3, 0, 0, nested_traversal.len() as i32, 0, 0, 0, 0, 100);
        assert_eq!(res2, ERRNO_NOENT);
    }

    #[test]
    fn test_wasi_fd_write_fast_paths_single_and_multi_iov() {
        let _guard = MockPlatformGuard::acquire();
        let mut test_mem = vec![0u8; 2048];
        let mem_addr = test_mem.as_mut_ptr() as u64;
        let mut wasi_ctx = Box::new(WasiCtx::new(mem_addr, 2048));
        unsafe {
            set_wasi_ctx(&mut *wasi_ctx as *mut WasiCtx);
        }

        // iovs_len == 0 writes 0 and succeeds
        wasi_ctx.write_u32(100, 999);
        assert_eq!(wasi_fd_write(1, 0, 0, 100), ERRNO_SUCCESS);
        assert_eq!(wasi_ctx.read_u32(100), 0);

        // Single iov (iovs_len == 1) OOB payload returns ERRNO_FAULT
        wasi_ctx.write_u32(0, 2000);
        wasi_ctx.write_u32(4, 100);
        assert_eq!(wasi_fd_write(1, 0, 1, 100), ERRNO_FAULT);

        // Valid single iov and multi-iov (stack path) succeed cleanly
        let msg = b"hello wasi fast path\n";
        test_mem[256..256 + msg.len()].copy_from_slice(msg);
        wasi_ctx.write_u32(0, 256);
        wasi_ctx.write_u32(4, msg.len() as u32);
        assert_eq!(wasi_fd_write(1, 0, 1, 100), ERRNO_SUCCESS);

        wasi_ctx.write_u32(8, 256);
        wasi_ctx.write_u32(12, 6);
        assert_eq!(wasi_fd_write(1, 0, 2, 100), ERRNO_SUCCESS);
    }

    #[test]
    fn test_c3_memory_grow_zeroes_pages_and_syncs_wasi_ctx_size() {
        let _guard = MockPlatformGuard::acquire();
        let mut arena = vec![0xAAu8; 3 * 65_536];
        let mem_base = arena.as_mut_ptr() as u64;
        let mut wasi_ctx = Box::new(WasiCtx::new(mem_base, 65_536));
        unsafe {
            crate::runtime::set_active_task_context(core::ptr::null_mut());
            set_wasi_ctx(&mut *wasi_ctx as *mut WasiCtx);
            crate::translate::ACTIVE_MEM_PAGES = 1;
            crate::translate::ACTIVE_MEM_MAX_PAGES = 3;
        }
        // Before grow: page 1 ([65536..131072)) is out of bounds for WASI host calls
        assert_eq!(wasi_random_get(65_536, 16), ERRNO_FAULT);

        let old_pages = crate::translate::hr_wasm_memory_grow(1);
        assert_eq!(old_pages, 1);

        // Grown page [65536..131072) must be zero-filled (zero cross-tenant 0xAA residue)
        assert!(
            arena[65_536..131_072].iter().all(|&b| b == 0),
            "hr_wasm_memory_grow left unzeroed residual bytes in grown page"
        );
        // Active WasiCtx::memory_size must be updated atomically to 131_072
        assert_eq!(wasi_ctx.memory_size, 131_072);
        assert_eq!(wasi_random_get(65_536, 16), ERRNO_SUCCESS);
        assert_eq!(wasi_random_get(131_072, 16), ERRNO_FAULT);
    }

    #[test]
    fn test_c5_wasi_path_open_fd_nul_slash_backslash_and_escape_guards() {
        let _guard = MockPlatformGuard::acquire();
        let mut test_mem = vec![0u8; 1024];
        let mem_addr = test_mem.as_mut_ptr() as u64;
        let mut wasi_ctx = Box::new(WasiCtx::new(mem_addr, 1024));
        unsafe {
            crate::runtime::set_active_task_context(core::ptr::null_mut());
            set_wasi_ctx(&mut *wasi_ctx as *mut WasiCtx);
        }

        let safe = b"hello.txt";
        test_mem[..safe.len()].copy_from_slice(safe);
        // Non-preopened directory fd (!= 3) must return ERRNO_BADF
        assert_eq!(
            wasi_path_open(99, 0, 0, safe.len() as i32, 0, 0, 0, 0, 200),
            ERRNO_BADF
        );
        assert_eq!(
            wasi_path_open(0, 0, 0, safe.len() as i32, 0, 0, 0, 0, 200),
            ERRNO_BADF
        );

        // Zero requested rights must grant strictly CLOSE (never STAT/READ/WRITE/SEEK/SYNC)
        let zero_rights =
            WasiFdRights::from_wasi_p1_file_rights_clamped(0, WasiFdRights::FILE_DEFAULT);
        assert!(zero_rights.contains(WasiFdRights::CLOSE));
        assert!(!zero_rights.contains(WasiFdRights::STAT));
        assert!(!zero_rights.contains(WasiFdRights::READ));
        assert!(!zero_rights.contains(WasiFdRights::WRITE));
        assert!(!zero_rights.contains(WasiFdRights::SEEK));
        assert!(!zero_rights.contains(WasiFdRights::SYNC));

        // NUL byte injection must be rejected with ERRNO_INVAL
        let nul_inj = b"safe.txt\0../../etc/passwd";
        test_mem[..nul_inj.len()].copy_from_slice(nul_inj);
        assert_eq!(
            wasi_path_open(3, 0, 0, nul_inj.len() as i32, 0, 0, 0, 0, 200),
            ERRNO_INVAL
        );

        // Absolute path, backslash separator, and depth < 0 traversal must be rejected before path_open
        for bad in [
            &b"/etc/passwd"[..],
            &b"..\\secret.txt"[..],
            &b"a\\b.txt"[..],
            &b"a/b/../../../escape.txt"[..],
            &b"."[..],
            &b"a/.."[..],
        ] {
            test_mem[..bad.len()].copy_from_slice(bad);
            let rc = wasi_path_open(3, 0, 0, bad.len() as i32, 0, 0, 0, 0, 200);
            assert!(
                rc != ERRNO_SUCCESS && rc != ERRNO_NOENT,
                "expected sandbox capability/inval rejection for {bad:?}, got errno={rc}"
            );
        }
    }

    #[test]
    fn test_c2_wasi_tmpl_render_enforces_buf_cap_before_guest_write() {
        let _guard = MockPlatformGuard::acquire();
        let mut test_mem = vec![0xCCu8; 1024];
        let mem_addr = test_mem.as_mut_ptr() as u64;
        let mut wasi_ctx = Box::new(WasiCtx::new(mem_addr, 1024));
        unsafe {
            crate::runtime::set_active_task_context(core::ptr::null_mut());
            set_wasi_ctx(&mut *wasi_ctx as *mut WasiCtx);
        }

        let tmpl_src = b"Hello, HR-OS Secure Template World!";
        test_mem[0..tmpl_src.len()].copy_from_slice(tmpl_src);
        assert_eq!(
            p3_host::wasi_tmpl_parse(0, tmpl_src.len() as i32, 64),
            ERRNO_SUCCESS
        );
        let tmpl_handle = wasi_ctx.read_u32(64) as i32;
        assert_eq!(p3_host::wasi_tmpl_ctx_new(68), ERRNO_SUCCESS);
        let ctx_handle = wasi_ctx.read_u32(68) as i32;

        // Place canary bytes at [128..200) and len_ptr at 200
        test_mem[128..204].fill(0x5A);

        // 1. Negative capacity -> ERRNO_INVAL, zero guest bytes written
        assert_eq!(
            p3_host::wasi_tmpl_render(tmpl_handle, ctx_handle, 128, -1, 200),
            ERRNO_INVAL
        );
        assert!(test_mem[128..204].iter().all(|&b| b == 0x5A));

        // 2. Undersized capacity (8 < 35) -> ERRNO_NOBUFS, zero guest bytes written!
        assert_eq!(
            p3_host::wasi_tmpl_render(tmpl_handle, ctx_handle, 128, 8, 200),
            ERRNO_NOBUFS
        );
        assert!(
            test_mem[128..204].iter().all(|&b| b == 0x5A),
            "undersized tmpl-render must not write a single byte to guest linear memory"
        );

        // 3. Sufficient capacity (64 >= 35) -> ERRNO_SUCCESS and exact rendered bytes
        assert_eq!(
            p3_host::wasi_tmpl_render(tmpl_handle, ctx_handle, 128, 64, 200),
            ERRNO_SUCCESS
        );
        let written_len = wasi_ctx.read_u32(200) as usize;
        assert_eq!(written_len, tmpl_src.len());
        assert_eq!(&test_mem[128..128 + written_len], tmpl_src);
        // Bytes past `written_len` inside [128 + written_len .. 192) remain untouched canary
        assert!(test_mem[128 + written_len..192].iter().all(|&b| b == 0x5A));

        assert_eq!(p3_host::wasi_tmpl_ctx_free(ctx_handle), ERRNO_SUCCESS);
        assert_eq!(p3_host::wasi_tmpl_free(tmpl_handle), ERRNO_SUCCESS);
    }

    #[test]
    #[cfg(all(target_arch = "x86_64", unix))]
    fn test_h2_nested_run_wasm_preserves_outer_proc_exit_jmp_buf() {
        let _guard = MockPlatformGuard::acquire();
        extern "C" {
            fn mmap(
                addr: *mut u8,
                len: usize,
                prot: i32,
                flags: i32,
                fd: i32,
                offset: i64,
            ) -> *mut u8;
            fn munmap(addr: *mut u8, len: usize) -> i32;
        }
        const MAP_PRIVATE: i32 = 2;
        const MAP_ANONYMOUS: i32 = if cfg!(any(target_os = "linux", target_os = "android")) {
            0x20
        } else {
            0x1000
        };
        const PROT_RW: i32 = 0x1 | 0x2;

        // Minimal Wasm module calling `wasi_snapshot_preview1.proc_exit(7)` followed by `unreachable`
        let exit7_wasm: &[u8] = &[
            0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // magic + version
            0x01, 0x08, 0x02, 0x60, 0x01, 0x7F, 0x00, 0x60, 0x00, 0x00, // (i32)->(), ()->()
            0x02, 0x24, 0x01, 0x16, b'w', b'a', b's', b'i', b'_', b's', b'n', b'a', b'p', b's',
            b'h', b'o', b't', b'_', b'p', b'r', b'e', b'v', b'i', b'e', b'w', b'1', 0x09, b'p',
            b'r', b'o', b'c', b'_', b'e', b'x', b'i', b't', 0x00, 0x00, // import 0
            0x03, 0x02, 0x01, 0x01, // func 1: () -> ()
            0x05, 0x03, 0x01, 0x00, 0x01, // memory min 1 page
            0x07, 0x0A, 0x01, 0x06, b'_', b's', b't', b'a', b'r', b't', 0x00, 0x01, // export
            0x0A, 0x09, 0x01, 0x07, 0x00, 0x41, 0x07, 0x10, 0x00, 0x00,
            0x0B, // proc_exit(7); unreachable
        ];

        unsafe {
            let code_ptr = mmap(
                core::ptr::null_mut(),
                65_536,
                PROT_RW,
                MAP_PRIVATE | MAP_ANONYMOUS,
                -1,
                0,
            );
            let mem_ptr = mmap(
                core::ptr::null_mut(),
                2 * 65_536,
                PROT_RW,
                MAP_PRIVATE | MAP_ANONYMOUS,
                -1,
                0,
            );
            assert!(!code_ptr.is_null() && !mem_ptr.is_null());

            // Pre-populate outer `PROC_EXIT_JMP_BUF` and global tables with sentinels under the
            // re-entrant runtime lock so concurrent `run_wasm` tests cannot clobber them:
            let _rt_lock = crate::runtime::WasmRuntimeLockGuard::acquire();
            let mut outer_jmp =
                core::ptr::read(core::ptr::addr_of!(crate::runtime::PROC_EXIT_JMP_BUF));
            outer_jmp.rip = 0x1122_3344_5566_7788;
            outer_jmp.rsp = 0x8877_6655_4433_2211;
            core::ptr::write(
                core::ptr::addr_of_mut!(crate::runtime::PROC_EXIT_JMP_BUF),
                outer_jmp,
            );
            crate::translate::WASM_GLOBALS[0] = 0xCAFE_BABE_1234_5678;
            crate::translate::WASM_GLOBAL_TYPES[0] = 3;
            crate::translate::WASM_TABLE[0] = 0xDEAD_BEEF_0000_0001;
            crate::translate::WASM_TABLE_TYPES[0] = 7;
            crate::translate::WASM_FUNC_ADDRS[0] = 0xABCD_EF01_2345_6789;

            let res = crate::runtime::run_wasm(
                exit7_wasm,
                (code_ptr as u64, 65_536),
                (mem_ptr as u64, 2 * 65_536),
            )
            .expect("proc_exit(7) wasm must succeed via setjmp/longjmp");
            assert_eq!(res.exit_code, 7);

            // Outer `PROC_EXIT_JMP_BUF` and all 5 WASM_* tables must be restored intact!
            let restored = core::ptr::read(core::ptr::addr_of!(crate::runtime::PROC_EXIT_JMP_BUF));
            assert_eq!(restored.rip, 0x1122_3344_5566_7788);
            assert_eq!(restored.rsp, 0x8877_6655_4433_2211);
            assert_eq!(crate::translate::WASM_GLOBALS[0], 0xCAFE_BABE_1234_5678);
            assert_eq!(crate::translate::WASM_GLOBAL_TYPES[0], 3);
            assert_eq!(crate::translate::WASM_TABLE[0], 0xDEAD_BEEF_0000_0001);
            assert_eq!(crate::translate::WASM_TABLE_TYPES[0], 7);
            assert_eq!(crate::translate::WASM_FUNC_ADDRS[0], 0xABCD_EF01_2345_6789);

            // Also execute a Wasm module using f64.ceil (0x9b), f64.floor (0x9c), f64.trunc (0x9d), f64.nearest (0x9e):
            // () -> i32: i32.trunc_f64_s(f64.ceil(1.2) + f64.floor(2.8) + f64.trunc(-3.9) + f64.nearest(2.5))
            //          = 2.0 + 2.0 + (-3.0) + 2.0 = 3
            let f64_round_wasm: &[u8] = &[
                0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // magic + version
                0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7f, // type 0: () -> i32
                0x03, 0x02, 0x01, 0x00, // func 0: type 0
                0x07, 0x0a, 0x01, 0x06, b'_', b's', b't', b'a', b'r', b't', 0x00,
                0x00, // export _start
                0x0a, 0x30, 0x01, 0x2e, 0x00, // code section (46 bytes body, 0 locals)
                0x44, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0xf3, 0x3f, // f64.const 1.2
                0x9b, // f64.ceil -> 2.0
                0x44, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x06, 0x40, // f64.const 2.8
                0x9c, // f64.floor -> 2.0
                0xa0, // f64.add -> 4.0
                0x44, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x0f, 0xc0, // f64.const -3.9
                0x9d, // f64.trunc -> -3.0
                0xa0, // f64.add -> 1.0
                0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x40, // f64.const 2.5
                0x9e, // f64.nearest (ties-to-even) -> 2.0
                0xa0, // f64.add -> 3.0
                0xaa, // i32.trunc_f64_s -> 3
                0x0b, // end
            ];
            let round_res = crate::runtime::run_wasm(
                f64_round_wasm,
                (code_ptr as u64, 65_536),
                (mem_ptr as u64, 2 * 65_536),
            )
            .expect("f64 rounding libcalls must patch and execute cleanly");
            assert_eq!(round_res.exit_code, 3);

            assert_eq!(munmap(code_ptr, 65_536), 0);
            assert_eq!(munmap(mem_ptr, 2 * 65_536), 0);
        }
    }

    #[test]
    fn test_wasi_fd_read_rejects_iovec_total_span_u32_overflow() {
        let _guard = MockPlatformGuard::acquire();
        // 1 MiB linear memory; 4097 iovecs each of length 1_048_576 (valid individually!)
        // sum to 4097 MiB > u32::MAX -> must return ERRNO_FAULT via checked_add!
        let mut test_mem = vec![0u8; 1024 * 1024 + 65_536];
        let mem_addr = test_mem.as_mut_ptr() as u64;
        let mem_len = test_mem.len() as u64;
        let mut wasi_ctx = Box::new(WasiCtx::new(mem_addr, mem_len));
        unsafe {
            set_wasi_ctx(&mut *wasi_ctx as *mut WasiCtx);
        }
        for i in 0..4097usize {
            let base = i * 8;
            test_mem[base..base + 4].copy_from_slice(&0u32.to_le_bytes());
            test_mem[base + 4..base + 8].copy_from_slice(&(1024u32 * 1024).to_le_bytes());
        }
        let nread_off: i32 = 4097 * 8;
        assert_eq!(wasi_fd_read(0, 0, 4097, nread_off), ERRNO_FAULT);
    }

    #[test]
    fn test_forged_host_fds_rejected_without_platform_calls_and_owned_fds_close_on_drop() {
        let _guard = MockPlatformGuard::acquire();
        let mut test_mem = vec![0u8; 2048];
        let mem_addr = test_mem.as_mut_ptr() as u64;
        let mut wasi_ctx = Box::new(WasiCtx::new(mem_addr, 2048));
        unsafe {
            crate::runtime::set_active_task_context(core::ptr::null_mut());
            set_wasi_ctx(&mut *wasi_ctx as *mut WasiCtx);
        }
        // Valid single iovec pointing at [512..528)
        wasi_ctx.write_u32(0, 512);
        wasi_ctx.write_u32(4, 16);

        for forged_fd in [4, 99, 100, 500, -1, i32::MAX] {
            assert_eq!(wasi_fd_read(forged_fd, 0, 1, 64), ERRNO_BADF);
            assert_eq!(wasi_fd_write(forged_fd, 0, 1, 64), ERRNO_BADF);
            assert_eq!(wasi_fd_close(forged_fd), ERRNO_BADF);
            assert_eq!(wasi_fd_seek(forged_fd, 0, 0, 64), ERRNO_BADF);
            assert_eq!(wasi_fd_tell(forged_fd, 64), ERRNO_BADF);
            assert_eq!(wasi_fd_filestat_get(forged_fd, 128), ERRNO_BADF);
            assert_eq!(wasi_fd_fdstat_get(forged_fd, 128), ERRNO_BADF);
            assert_eq!(wasi_fd_sync(forged_fd), ERRNO_BADF);
            assert_eq!(wasi_fd_datasync(forged_fd), ERRNO_BADF);
            assert_eq!(
                p3_host::wasi_p3_tcp_bind(forged_fd, 0x7F00_0001, 8080),
                ERRNO_BADF
            );
            assert_eq!(p3_host::wasi_p3_tcp_listen(forged_fd, 8), ERRNO_BADF);
            assert_eq!(p3_host::wasi_p3_tcp_accept(forged_fd, 64), ERRNO_BADF);
            assert_eq!(
                p3_host::wasi_p3_tcp_connect(forged_fd, 0x7F00_0001, 8080),
                ERRNO_BADF
            );
            assert_eq!(p3_host::wasi_p3_tcp_send(forged_fd, 512, 8), -ERRNO_BADF);
            assert_eq!(p3_host::wasi_p3_tcp_recv(forged_fd, 512, 8, 64), ERRNO_BADF);
        }
        // Directional rights: reading stdout (1) or writing stdin (0) is also rejected
        assert_eq!(wasi_fd_read(1, 0, 1, 64), ERRNO_BADF);
        assert_eq!(wasi_fd_write(0, 0, 1, 64), ERRNO_BADF);
        assert_eq!(
            PLATFORM_FD_OP_CALLS.load(Ordering::SeqCst),
            0,
            "forged guest FDs must NEVER reach platform::fd_*"
        );
        assert_eq!(
            TCP_OP_CALLS.load(Ordering::SeqCst),
            0,
            "forged guest socket FDs must NEVER reach platform::tcp_*"
        );

        // Closing guest stdout (fd 1) invalidates virtual slot 1 WITHOUT closing host fd 1
        assert_eq!(wasi_fd_close(1), ERRNO_SUCCESS);
        assert_eq!(CLOSE_CALL_COUNT.load(Ordering::SeqCst), 0);
        assert_eq!(wasi_fd_write(1, 0, 1, 64), ERRNO_BADF);

        // Register an owned host FD (777) -> receives virtual fd 4, closed automatically on Drop!
        let guest_fd = wasi_ctx
            .register_host_fd(
                777,
                WasiFdKind::RegularFile,
                WasiFdRights::FILE_DEFAULT,
                true,
            )
            .expect("dynamic guest fd allocation must succeed");
        assert_eq!(guest_fd, 4);
        unsafe {
            set_wasi_ctx(core::ptr::null_mut());
        }
        drop(wasi_ctx);
        assert_eq!(
            CLOSE_CALL_COUNT.load(Ordering::SeqCst),
            1,
            "dropping WasiCtx must close exactly the 1 owned non-stdio host FD (not stdio 0..=3)"
        );
        assert_eq!(LAST_CLOSED_HOST_FD.load(Ordering::SeqCst), 777);
    }

    #[test]
    fn test_tcp_port_overflow_65616_and_prohibited_outbound_ips_rejected() {
        let _guard = MockPlatformGuard::acquire();
        let mut test_mem = vec![0u8; 512];
        let mem_addr = test_mem.as_mut_ptr() as u64;
        // Default WasiCtx::new() is DENY_ALL -> tcp_create fails closed with ERRNO_NOTCAPABLE.
        let mut deny_ctx = Box::new(WasiCtx::new(mem_addr, 512));
        unsafe {
            crate::runtime::set_active_task_context(core::ptr::null_mut());
            set_wasi_ctx(&mut *deny_ctx as *mut WasiCtx);
        }
        MOCK_NEXT_SOCKET_FD.store(120, Ordering::SeqCst);
        assert_eq!(p3_host::wasi_p3_tcp_create(0), ERRNO_NOTCAPABLE);
        assert_eq!(p3_host::wasi_p3_http_handle(0), ERRNO_NOTCAPABLE);

        // Explicit with_net_policy(LOOPBACK_ONLY) enables loopback while blocking non-loopback.
        let mut wasi_ctx = Box::new(WasiCtx::with_net_policy(
            mem_addr,
            512,
            WasiNetPolicy::LOOPBACK_ONLY,
        ));
        unsafe {
            crate::runtime::set_active_task_context(core::ptr::null_mut());
            set_wasi_ctx(&mut *wasi_ctx as *mut WasiCtx);
        }

        MOCK_NEXT_SOCKET_FD.store(120, Ordering::SeqCst);
        assert_eq!(p3_host::wasi_p3_tcp_create(0), ERRNO_SUCCESS);
        let sock_fd = wasi_ctx.read_u32(0) as i32;
        assert_eq!(sock_fd, 4, "host socket 120 must map to virtual guest FD 4");

        // Port truncation defense: 65616 (= 65536 + 80), 65536, 0, and -1 MUST fail with ERRNO_INVAL
        for bad_port in [65_616, 65_536, 0, -1, i32::MIN, i32::MAX] {
            assert_eq!(
                p3_host::wasi_p3_tcp_connect(sock_fd, 0x7F00_0001, bad_port),
                ERRNO_INVAL,
                "port {bad_port} must be rejected with ERRNO_INVAL"
            );
            assert_eq!(
                p3_host::wasi_p3_tcp_bind(sock_fd, 0x7F00_0001, bad_port),
                ERRNO_INVAL,
                "bind port {bad_port} must be rejected with ERRNO_INVAL"
            );
        }

        // Prohibited SSRF/metadata/unspecified/multicast/reserved IPs blocked across ALL policies
        let metadata_ip = u32::from_be_bytes([169, 254, 169, 254]) as i32;
        let unspecified_ip = 0i32;
        let multicast_ip = u32::from_be_bytes([224, 0, 0, 1]) as i32;
        let reserved_ip = u32::from_be_bytes([240, 0, 0, 1]) as i32;
        let broadcast_ip = u32::from_be_bytes([255, 255, 255, 255]) as i32;
        let rfc1918_ip = u32::from_be_bytes([10, 0, 0, 1]) as i32;
        let public_ip = u32::from_be_bytes([93, 184, 216, 34]) as i32;

        for blocked in [
            metadata_ip,
            unspecified_ip,
            multicast_ip,
            reserved_ip,
            broadcast_ip,
            rfc1918_ip,
            public_ip,
        ] {
            assert_eq!(
                p3_host::wasi_p3_tcp_connect(sock_fd, blocked, 80),
                ERRNO_NOTCAPABLE
            );
        }
        // Even under PUBLIC_EGRESS_ONLY, cloud metadata, loopback, RFC1918, and 0.0.0.0 stay blocked
        wasi_ctx.set_net_policy(WasiNetPolicy::PUBLIC_EGRESS_ONLY);
        for blocked in [
            metadata_ip,
            unspecified_ip,
            multicast_ip,
            reserved_ip,
            broadcast_ip,
            rfc1918_ip,
            0x7F00_0001,
        ] {
            assert_eq!(
                p3_host::wasi_p3_tcp_connect(sock_fd, blocked, 443),
                ERRNO_NOTCAPABLE
            );
        }
        assert_eq!(
            TCP_OP_CALLS.load(Ordering::SeqCst),
            0,
            "invalid ports and prohibited IPs must never invoke platform::tcp_*"
        );
        unsafe {
            set_wasi_ctx(core::ptr::null_mut());
        }
    }

    #[test]
    fn test_wasi_fd_write_aliased_iovecs_over_2gib_stream_without_oom() {
        let _guard = MockPlatformGuard::acquire();
        // 1 MiB backing memory; 2560 aliased iovecs each covering [65536 .. 65536 + 1 MiB)
        // => total declared write = 2.5 GiB (> 2 GiB), zero Vec allocation, capped cleanly at 4 MiB!
        const CHUNK: u32 = 1024 * 1024;
        const IOV_COUNT: i32 = 2560;
        let mut test_mem = vec![0x41u8; 65_536 + CHUNK as usize];
        let mem_addr = test_mem.as_mut_ptr() as u64;
        let mem_len = test_mem.len() as u64;
        let mut wasi_ctx = Box::new(WasiCtx::new(mem_addr, mem_len));
        unsafe {
            crate::runtime::set_active_task_context(core::ptr::null_mut());
            set_wasi_ctx(&mut *wasi_ctx as *mut WasiCtx);
        }
        for i in 0..IOV_COUNT as usize {
            let base = i * 8;
            test_mem[base..base + 4].copy_from_slice(&65_536u32.to_le_bytes());
            test_mem[base + 4..base + 8].copy_from_slice(&CHUNK.to_le_bytes());
        }
        SINK_WRITE_ACCEPT_ALL.store(true, Ordering::SeqCst);
        let nwritten_off: i32 = IOV_COUNT * 8;
        assert_eq!(
            wasi_fd_write(1, 0, IOV_COUNT, nwritten_off),
            ERRNO_SUCCESS,
            "aliased 2.5 GiB iovec array must stream cleanly without OOM or ERRNO_FAULT"
        );
        assert_eq!(
            wasi_ctx.read_u32(nwritten_off as u32),
            MAX_WASI_SINGLE_IO_BYTES,
            "single fd_write must cap transferred bytes at MAX_WASI_SINGLE_IO_BYTES and report exact nwritten"
        );
        // Excessive iovs_len (> MAX_WASI_IOVECS) rejected immediately with ERRNO_INVAL
        assert_eq!(
            wasi_fd_write(1, 0, MAX_WASI_IOVECS + 1, nwritten_off),
            ERRNO_INVAL
        );
        unsafe {
            set_wasi_ctx(core::ptr::null_mut());
        }
    }

    #[test]
    fn test_infinite_recursion_traps_cleanly_and_recovers() {
        let _guard = MockPlatformGuard::acquire();
        // (module (func $f (export "_start") (call $f)))
        let inf_rec_wasm: &[u8] = &[
            0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // magic + version
            0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type 0: () -> ()
            0x03, 0x02, 0x01, 0x00, // func 0: type 0
            0x07, 0x0A, 0x01, 0x06, b'_', b's', b't', b'a', b'r', b't', 0x00, 0x00, 0x0A, 0x06,
            0x01, 0x04, 0x00, 0x10, 0x00, 0x0B, // call 0; end
        ];
        let mut code_buf = vec![0u8; 65_536];
        let mut mem_buf = vec![0u8; 65_536];
        let err = unsafe {
            crate::runtime::run_wasm(
                inf_rec_wasm,
                (code_buf.as_mut_ptr() as u64, code_buf.len()),
                (mem_buf.as_mut_ptr() as u64, mem_buf.len()),
            )
        }
        .err()
        .expect("infinite recursion must return a deterministic trap Err");
        assert_eq!(err, "wasm trap: call stack exhausted");
        assert_eq!(unsafe { crate::translate::WASM_CALL_DEPTH }, 0);
    }

    #[test]
    fn test_start_section_executes_before_export_start_and_wx_drop_preserves_heap() {
        let _guard = MockPlatformGuard::acquire();
        // (module
        //   (type () -> ())        ;; type 0
        //   (type () -> i32)       ;; type 1
        //   (memory 1)
        //   (global (mut i32) (i32.const 1))
        //   (export "_start" (func 1))
        //   (start 0)
        //   (func 0 (type 0) ;; runs on instantiation: global[0] = global[0] + 40 = 41
        //     global.get 0; i32.const 40; i32.add; global.set 0)
        //   (func 1 (type 1) ;; runs as _start: returns global[0] + 1 = 42
        //     global.get 0; i32.const 1; i32.add))
        let start_then_main_wasm: &[u8] = &[
            0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // magic + version
            0x01, 0x08, 0x02, 0x60, 0x00, 0x00, 0x60, 0x00, 0x01, 0x7F, // types
            0x03, 0x03, 0x02, 0x00, 0x01, // func 0: type 0, func 1: type 1
            0x05, 0x03, 0x01, 0x00, 0x01, // memory 1
            0x06, 0x06, 0x01, 0x7F, 0x01, 0x41, 0x01, 0x0B, // global 0 = mut i32(1)
            0x07, 0x0A, 0x01, 0x06, b'_', b's', b't', b'a', b'r', b't', 0x00, 0x01, 0x08, 0x01,
            0x00, // start 0
            0x0A, 0x13, 0x02, // 2 bodies
            0x09, 0x00, 0x23, 0x00, 0x41, 0x28, 0x6A, 0x24, 0x00, 0x0B, // g0 = g0 + 40
            0x07, 0x00, 0x23, 0x00, 0x41, 0x01, 0x6A, 0x0B, // g0 + 1
        ];

        // Deliberately allocate small unaligned heap Vecs around `heap_code` to prove `run_wasm`
        // NEVER calls `mprotect(RX)` on heap pages and `JitCodeBuffer::drop` cleans up cleanly!
        let mut neighbor_a = vec![0x11u8; 512];
        let mut heap_code = vec![0x22u8; 8192];
        let mut neighbor_b = vec![0x33u8; 512];
        let mut mem_buf = vec![0u8; 65_536];

        let res = unsafe {
            crate::runtime::run_wasm(
                start_then_main_wasm,
                (heap_code.as_mut_ptr() as u64, heap_code.len()),
                (mem_buf.as_mut_ptr() as u64, mem_buf.len()),
            )
        }
        .expect("StartSection + _start module must execute cleanly");
        assert_eq!(res.exit_code, 42, "StartSection must run before _start");

        // All three heap allocations must remain untouched and freely writable after execution!
        assert!(heap_code.iter().all(|&b| b == 0x22));
        neighbor_a.fill(0xAA);
        heap_code.fill(0xBB);
        neighbor_b.fill(0xCC);
        assert_eq!(
            neighbor_a[0] ^ heap_code[0] ^ neighbor_b[0],
            0xAA ^ 0xBB ^ 0xCC
        );

        // Directly verify JitCodeBuffer page alignment, RW -> RX transition, and clean Drop munmap
        for _ in 0..8 {
            let mut jb = crate::runtime::JitCodeBuffer::allocate(5000).unwrap();
            assert_eq!(jb.base_addr() as usize & libhr_common::PAGE_MASK, 0);
            assert_eq!(jb.mapped_len(), 8192);
            assert!(!jb.is_executable());
            jb.write_and_seal_rx(&[0xC3]).unwrap();
            assert!(jb.is_executable());
            drop(jb);
        }
    }

    #[test]
    fn test_bulk_memory_fill_overlap_copy_and_oob_trap() {
        let _guard = MockPlatformGuard::acquire();
        // (module
        //   (memory 1)
        //   (data (i32.const 0) "ABCDEFGH")
        //   (func (export "_start") (result i32)
        //     ;; memory.copy(dest=2, src=0, len=6) -> mem[0..8] = "ABABCDEF" (backward overlap!)
        //     i32.const 2; i32.const 0; i32.const 6; memory.copy 0 0
        //     ;; memory.fill(dest=16, val=0x5A, len=100)
        //     i32.const 16; i32.const 0x5A; i32.const 100; memory.fill 0
        //     ;; return mem[7] ('F' = 70) + mem[115] (0x5A = 90) = 160
        //     i32.const 7; i32.load8_u; i32.const 115; i32.load8_u; i32.add))
        let bulk_ok_wasm: &[u8] = &[
            0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
            0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7F, // type 0: () -> i32
            0x03, 0x02, 0x01, 0x00, // func 0
            0x05, 0x03, 0x01, 0x00, 0x01, // memory 1
            0x07, 0x0A, 0x01, 0x06, b'_', b's', b't', b'a', b'r', b't', 0x00, 0x00, 0x0A, 0x25,
            0x01, 0x23, 0x00, // body (35 bytes)
            0x41, 0x02, 0x41, 0x00, 0x41, 0x06, 0xFC, 0x0A, 0x00, 0x00, // memory.copy
            0x41, 0x10, 0x41, 0xDA, 0x00, 0x41, 0xE4, 0x00, 0xFC, 0x0B, 0x00, // memory.fill
            0x41, 0x07, 0x2D, 0x00, 0x00, // i32.load8_u [7]
            0x41, 0xF3, 0x00, 0x2D, 0x00, 0x00, // i32.load8_u [115]
            0x6A, 0x0B, // i32.add; end
            0x0B, 0x0E, 0x01, 0x00, 0x41, 0x00, 0x0B, 0x08, b'A', b'B', b'C', b'D', b'E', b'F',
            b'G', b'H',
        ];
        let mut code_buf = vec![0u8; 65_536];
        let mut mem_buf = vec![0u8; 65_536];
        let ok = unsafe {
            crate::runtime::run_wasm(
                bulk_ok_wasm,
                (code_buf.as_mut_ptr() as u64, code_buf.len()),
                (mem_buf.as_mut_ptr() as u64, mem_buf.len()),
            )
        }
        .expect("bulk memory.copy + memory.fill must succeed");
        assert_eq!(ok.exit_code, 160);
        assert_eq!(&mem_buf[..8], b"ABABCDEF");
        assert!(mem_buf[16..116].iter().all(|&b| b == 0x5A));

        // OOB memory.fill(dest=65500, val=1, len=100) must trap cleanly!
        let oob_fill_wasm: &[u8] = &[
            0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
            0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type 0: () -> ()
            0x03, 0x02, 0x01, 0x00, // func 0
            0x05, 0x03, 0x01, 0x00, 0x01, // memory 1
            0x07, 0x0A, 0x01, 0x06, b'_', b's', b't', b'a', b'r', b't', 0x00, 0x00, 0x0A, 0x10,
            0x01, 0x0E, 0x00, 0x41, 0xDC, 0xFF, 0x03, 0x41, 0x01, 0x41, 0xE4, 0x00, 0xFC, 0x0B,
            0x00, 0x0B,
        ];
        let oob_err = unsafe {
            crate::runtime::run_wasm(
                oob_fill_wasm,
                (code_buf.as_mut_ptr() as u64, code_buf.len()),
                (mem_buf.as_mut_ptr() as u64, mem_buf.len()),
            )
        }
        .err()
        .expect("OOB memory.fill must trap cleanly");
        assert_eq!(oob_err, "wasm trap: out of bounds memory access");
    }
}
