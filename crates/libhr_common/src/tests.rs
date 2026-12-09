use super::*;

#[test]
fn test_hr_str_concat_and_dup() {
    let s1 = "Hello, ";
    let s2 = "World!";
    let res = hr_str_concat(s1, s2);
    assert_eq!(res, "Hello, World!");

    let dup = hr_str_dup(s1);
    assert_eq!(dup, "Hello, ");
    hr_str_free(dup);
}

#[test]
fn test_hr_str_len_and_eq() {
    let s = c"test_string";
    unsafe {
        assert_eq!(hr_str_len(s.as_ptr().cast::<u8>()), 11);
        assert!(hr_str_eq(
            s.as_ptr().cast::<u8>(),
            c"test_string".as_ptr().cast::<u8>()
        ));
        assert!(!hr_str_eq(
            s.as_ptr().cast::<u8>(),
            c"other_string".as_ptr().cast::<u8>()
        ));
        assert!(!hr_str_eq(
            s.as_ptr().cast::<u8>(),
            c"test_strin".as_ptr().cast::<u8>()
        ));
    }
}

#[test]
fn test_escape_json_string() {
    assert_eq!(escape_json_string("hello \"world\""), "hello \\\"world\\\"");
    assert_eq!(
        escape_json_string("line1\nline2\t\r\\"),
        "line1\\nline2\\t\\r\\\\"
    );
}

#[test]
fn test_http_request_parsing() {
    let req = "GET /api/v1/status HTTP/1.1\r\nHost: localhost\r\n\r\n{\"ok\":true}";
    let (m, p, v) = parse_request(req).expect("Failed to parse request header");
    assert_eq!(m, "GET");
    assert_eq!(p, "/api/v1/status");
    assert_eq!(v, "HTTP/1.1");

    let (method, path, body) = parse_http_request(req);
    assert_eq!(method, "GET");
    assert_eq!(path, "/api/v1/status");
    assert_eq!(body, "{\"ok\":true}");

    let empty = parse_http_request("");
    assert_eq!(empty.0, "");
    assert_eq!(empty.1, "");
    assert_eq!(empty.2, "");
}

#[test]
fn test_http_response_formatting() {
    let resp = http_response(HTTP_OK, "application/json", "{\"status\":\"ok\"}");
    assert!(resp.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(resp.contains("Content-Type: application/json\r\n"));
    assert!(resp.contains("Content-Length: 15\r\n"));
    assert!(resp.ends_with("\r\n\r\n{\"status\":\"ok\"}"));

    assert_eq!(status_reason(HTTP_NOT_FOUND), "Not Found");
    assert_eq!(
        status_reason(HTTP_INTERNAL_SERVER_ERROR),
        "Internal Server Error"
    );
    assert_eq!(status_reason(999), "Unknown");
}

#[test]
fn test_mem_alignment_and_paging() {
    assert_eq!(align_up(0, 4096), 0);
    assert_eq!(align_up(1, 4096), 4096);
    assert_eq!(align_up(4095, 4096), 4096);
    assert_eq!(align_up(4096, 4096), 4096);
    assert_eq!(align_up(4097, 4096), 8192);

    assert_eq!(align_down(0, 4096), 0);
    assert_eq!(align_down(4095, 4096), 0);
    assert_eq!(align_down(4096, 4096), 4096);
    assert_eq!(align_down(8191, 4096), 4096);

    assert_eq!(page_count(0), 0);
    assert_eq!(page_count(1), 1);
    assert_eq!(page_count(4096), 1);
    assert_eq!(page_count(4097), 2);
}

#[test]
fn test_hr_memcpy() {
    let src = [1u8, 2, 3, 4, 5];
    let mut dst = [0u8; 5];
    unsafe {
        hr_memcpy(dst.as_mut_ptr(), src.as_ptr(), 5);
    }
    assert_eq!(dst, src);
}

#[test]
fn test_struct_sizes_and_abi() {
    use core::mem::{offset_of, size_of};
    assert_eq!(size_of::<IoUringSqe>(), 64);
    assert_eq!(size_of::<IoUringCqe>(), 32);
    assert_eq!(size_of::<VmoLeaseRecord>(), 48);
    assert_eq!(size_of::<VmoMapEntry>(), 16);

    assert_eq!(size_of::<Ring3BlkInfo>(), 48);
    assert_eq!(offset_of!(Ring3BlkInfo, sector_bytes), 0);
    assert_eq!(offset_of!(Ring3BlkInfo, flags), 4);
    assert_eq!(offset_of!(Ring3BlkInfo, capacity_sectors), 8);
    assert_eq!(offset_of!(Ring3BlkInfo, read_ops), 16);
    assert_eq!(offset_of!(Ring3BlkInfo, write_ops), 24);
    assert_eq!(offset_of!(Ring3BlkInfo, read_sectors), 32);
    assert_eq!(offset_of!(Ring3BlkInfo, write_sectors), 40);

    assert_eq!(size_of::<Ring3BlkIoReq>(), 24);
    assert_eq!(offset_of!(Ring3BlkIoReq, lba), 0);
    assert_eq!(offset_of!(Ring3BlkIoReq, sector_count), 8);
    assert_eq!(offset_of!(Ring3BlkIoReq, flags), 12);
    assert_eq!(offset_of!(Ring3BlkIoReq, buf_ptr), 16);

    assert_eq!(size_of::<Ring3DriverEntry>(), 80);
    assert_eq!(offset_of!(Ring3DriverEntry, name), 0);
    assert_eq!(offset_of!(Ring3DriverEntry, transport), 24);
    assert_eq!(offset_of!(Ring3DriverEntry, ring), 48);
    assert_eq!(offset_of!(Ring3DriverEntry, status), 49);
    assert_eq!(offset_of!(Ring3DriverEntry, cap_mask), 52);
    assert_eq!(offset_of!(Ring3DriverEntry, pid), 56);
    assert_eq!(offset_of!(Ring3DriverEntry, ipc_port), 60);
    assert_eq!(offset_of!(Ring3DriverEntry, ops_count), 64);
    assert_eq!(offset_of!(Ring3DriverEntry, bytes_count), 72);

    assert_eq!(size_of::<Ring3VirtioDevInfo>(), 64);
    assert_eq!(offset_of!(Ring3VirtioDevInfo, common_va), 0);
    assert_eq!(offset_of!(Ring3VirtioDevInfo, notify_va), 8);
    assert_eq!(offset_of!(Ring3VirtioDevInfo, isr_va), 16);
    assert_eq!(offset_of!(Ring3VirtioDevInfo, device_va), 24);
    assert_eq!(offset_of!(Ring3VirtioDevInfo, capacity_sectors), 32);
    assert_eq!(offset_of!(Ring3VirtioDevInfo, notify_off_mult), 40);
    assert_eq!(offset_of!(Ring3VirtioDevInfo, vendor_id), 44);
    assert_eq!(offset_of!(Ring3VirtioDevInfo, device_id), 46);
    assert_eq!(offset_of!(Ring3VirtioDevInfo, flags), 48);
    assert_eq!(offset_of!(Ring3VirtioDevInfo, common_len), 56);
    assert_eq!(offset_of!(Ring3VirtioDevInfo, notify_len), 60);

    assert_eq!(size_of::<Ring3DmaBufInfo>(), 24);
    assert_eq!(offset_of!(Ring3DmaBufInfo, user_va), 0);
    assert_eq!(offset_of!(Ring3DmaBufInfo, phys_addr), 8);
    assert_eq!(offset_of!(Ring3DmaBufInfo, byte_len), 16);

    assert_eq!(RING3_IO_CAP_DESKTOP_ALL, 31);
}

#[test]
fn test_syscall_and_server_constants() {
    assert_eq!(SYS_ARCH_PRCTL, 158);
    assert_eq!(ARCH_SET_GS, 4097);
    assert_eq!(ARCH_SET_FS, 4098);
    assert_eq!(ARCH_GET_FS, 4099);
    assert_eq!(ARCH_GET_GS, 4100);
    assert_eq!(ARCH_GET_GS_ALT, 4101);

    assert_eq!(FS_SERVER_BASE_ADDR, 0x830800);
    assert_eq!(FS_SERVER_PORT_ADDR, 0x830804);
    assert_eq!(FS_SERVER_CAP_ADDR, 0x830808);
}

#[test]
fn test_c_mem_and_str_primitives() {
    unsafe {
        let mut buf = [0u8; 32];
        c_memset(buf.as_mut_ptr(), b'X' as i32, 16);
        assert_eq!(&buf[..16], b"XXXXXXXXXXXXXXXX");

        c_memcpy(buf.as_mut_ptr(), b"0123456789abcdef".as_ptr(), 16);
        assert_eq!(&buf[..16], b"0123456789abcdef");

        c_memmove(buf.as_mut_ptr().add(2), buf.as_ptr(), 12);
        assert_eq!(&buf[..14], b"010123456789ab");

        assert_eq!(c_memcmp(b"abcdefghi".as_ptr(), b"abcdefghi".as_ptr(), 9), 0);
        assert!(c_memcmp(b"abcdefghi".as_ptr(), b"abcdefghj".as_ptr(), 9) < 0);

        let s = c"Hello, HR-OS!";
        assert_eq!(c_strlen(s.as_ptr().cast::<u8>()), 13);
        assert_eq!(c_strnlen(s.as_ptr().cast::<u8>(), 5), 5);
        assert_eq!(
            c_strcmp(
                s.as_ptr().cast::<u8>(),
                c"Hello, HR-OS!".as_ptr().cast::<u8>()
            ),
            0
        );
        assert_eq!(
            c_strncmp(
                s.as_ptr().cast::<u8>(),
                c"Hello, World!".as_ptr().cast::<u8>(),
                7
            ),
            0
        );
        assert_eq!(
            c_strcasecmp(
                s.as_ptr().cast::<u8>(),
                c"hello, hr-os!".as_ptr().cast::<u8>()
            ),
            0
        );

        let mut num_buf = [0u8; 32];
        assert_eq!(format_i64_into(0, &mut num_buf), b"0");
        assert_eq!(format_i64_into(-12345, &mut num_buf), b"-12345");
        assert_eq!(
            format_i64_into(i64::MAX, &mut num_buf),
            b"9223372036854775807"
        );
        assert_eq!(
            format_i64_into(i64::MIN, &mut num_buf),
            b"-9223372036854775808"
        );
    }
}

#[test]
fn test_c_memchr_memrchr_bcmp_and_overlapping_memmove() {
    unsafe {
        let data = b"abracadabra";
        let first_a = c_memchr(data.as_ptr(), b'a' as i32, data.len());
        assert_eq!(first_a, data.as_ptr() as *mut u8);
        let last_a = c_memrchr(data.as_ptr(), b'a' as i32, data.len());
        assert_eq!(last_a, data.as_ptr().add(10) as *mut u8);
        assert!(c_memchr(data.as_ptr(), b'z' as i32, data.len()).is_null());
        assert!(c_memrchr(data.as_ptr(), b'z' as i32, data.len()).is_null());

        assert_eq!(c_bcmp(b"same1234".as_ptr(), b"same1234".as_ptr(), 8), 0);
        assert_ne!(c_bcmp(b"same1234".as_ptr(), b"diff1234".as_ptr(), 8), 0);

        // Forward overlap (dest < src)
        let mut buf = *b"0123456789abcdef";
        c_memmove(buf.as_mut_ptr(), buf.as_ptr().add(4), 12);
        assert_eq!(&buf[..12], b"456789abcdef");

        // Backward overlap (dest > src)
        let mut buf2 = *b"0123456789abcdef";
        c_memmove(buf2.as_mut_ptr().add(4), buf2.as_ptr(), 12);
        assert_eq!(&buf2, b"01230123456789ab");
    }
}

#[test]
fn test_c_strcpy_strcat_strstr_strchr_and_spans() {
    unsafe {
        let mut dst = [b'~'; 32];
        c_strcpy(dst.as_mut_ptr(), c"hello".as_ptr().cast::<u8>());
        assert_eq!(c_strlen(dst.as_ptr()), 5);
        assert_eq!(&dst[..6], b"hello\0");

        c_strcat(dst.as_mut_ptr(), c" world".as_ptr().cast::<u8>());
        assert_eq!(&dst[..12], b"hello world\0");

        c_strncat(dst.as_mut_ptr(), c"!!!EXTRA".as_ptr().cast::<u8>(), 3);
        assert_eq!(&dst[..15], b"hello world!!!\0");

        let mut padded = [b'X'; 12];
        c_strncpy(padded.as_mut_ptr(), c"abc".as_ptr().cast::<u8>(), 8);
        assert_eq!(&padded[..8], b"abc\0\0\0\0\0");

        let hay = c"bare-metal-servo-kernel";
        let hay_ptr = hay.as_ptr().cast::<u8>();
        assert_eq!(c_strchr(hay_ptr, b'-' as i32), hay_ptr.add(4) as *mut u8);
        assert_eq!(c_strrchr(hay_ptr, b'-' as i32), hay_ptr.add(16) as *mut u8);
        assert_eq!(c_strchr(hay_ptr, 0), hay_ptr.add(23) as *mut u8);
        assert_eq!(
            c_strstr(hay_ptr, c"servo".as_ptr().cast::<u8>()),
            hay_ptr.add(11) as *mut u8
        );
        assert_eq!(
            c_strstr(hay_ptr, c"".as_ptr().cast::<u8>()),
            hay_ptr as *mut u8
        );
        assert!(c_strstr(hay_ptr, c"missing".as_ptr().cast::<u8>()).is_null());

        assert_eq!(
            c_strspn(
                c"12345abc".as_ptr().cast::<u8>(),
                c"0123456789".as_ptr().cast::<u8>()
            ),
            5
        );
        assert_eq!(
            c_strcspn(
                c"hello:world".as_ptr().cast::<u8>(),
                c":;/".as_ptr().cast::<u8>()
            ),
            5
        );
    }
}

#[test]
fn test_http_response_rejects_crlf_nul_and_control_chars() {
    for bad_ct in [
        "",
        "text/html\r\nX-Injected: pwned",
        "text/plain\nSet-Cookie: a=b",
        "text/plain\rEvil: 1",
        "application/json\0extra",
        "text/\x07bell",
        "text/\x7fdel",
    ] {
        assert!(!is_valid_http_header_value(bad_ct), "accepted {bad_ct:?}");
        let err = try_http_response(HTTP_OK, bad_ct, "payload");
        assert!(err.is_err(), "try_http_response accepted {bad_ct:?}");
        let safe = http_response(HTTP_OK, bad_ct, "payload");
        assert!(safe.starts_with("HTTP/1.1 400 Bad Request\r\n"));
        assert!(!safe.contains("X-Injected"));
        assert!(!safe.contains("Set-Cookie"));
        assert!(!safe.contains('\0'));
    }

    assert!(is_valid_http_header_value("text/html; charset=utf-8"));
    let ok = try_http_response(HTTP_OK, "text/html; charset=utf-8", "<p>hi</p>").unwrap();
    assert!(ok.contains("Content-Type: text/html; charset=utf-8\r\n"));
}

#[test]
fn test_checked_align_up_page_count_and_layout_non_overlap() {
    assert_eq!(checked_align_up(0, 4096), Some(0));
    assert_eq!(checked_align_up(4097, 4096), Some(8192));
    assert_eq!(checked_align_up(usize::MAX, 4096), None);
    assert_eq!(checked_align_up(usize::MAX - 10, 4096), None);
    assert_eq!(checked_align_up(16, 0), None);
    assert_eq!(checked_align_up(16, 3), None);

    assert_eq!(page_count(usize::MAX), (usize::MAX / PAGE_SIZE) + 1);
    assert_eq!(
        checked_page_count(usize::MAX),
        Some((usize::MAX / PAGE_SIZE) + 1)
    );

    assert_eq!(FS_SERVER_BASE_ADDR, MEM_FS_SERVER);
    assert_eq!(FS_SERVER_PORT_OFFSET, FS_SERVER_OFF_PORT);
    assert_eq!(FS_SERVER_CAP_OFFSET, FS_SERVER_OFF_CAP);

    const {
        assert!(MEM_VMO_LOAN_TABLE >= MEM_VMO_MAP_TABLE + VMO_MAP_TABLE_SIZE);
        assert!(MEM_VMO_LOAN_TABLE + VMO_LOAN_TABLE_SIZE <= MEM_VMO_LOAN_COUNT);
        assert!(MEM_NEXT_LOAN_ID + 4 <= MEM_IPC_QUEUE);
    }
    assert_eq!(VMO_MAP_TABLE_SIZE, 16_384);

    // VMO loan VA range must be completely disjoint from [0x6000_0000, 0x7000_0000).
    let loan_end = VMO_LOAN_VADDR_BASE
        .checked_add(crate::vmo::VMO_LOAN_VADDR_SLOTS * VMO_LOAN_STRIDE)
        .unwrap();
    assert!(loan_end <= 0x6000_0000 || VMO_LOAN_VADDR_BASE >= 0x7000_0000);

    // 32 KiB per-process kernel stacks must be sorted and pairwise non-overlapping.
    assert_eq!(KERNEL_STACK_SIZE, 32_768);
    let regions: &[(&str, usize, usize)] = &[
        ("vmo_table", MEM_VMO_TABLE, MAX_VMOS * VMO_ENTRY_SIZE),
        ("vmo_map", MEM_VMO_MAP_TABLE, VMO_MAP_TABLE_SIZE),
        ("vmo_loan", MEM_VMO_LOAN_TABLE, VMO_LOAN_TABLE_SIZE),
        ("vmo_loan_cnt", MEM_VMO_LOAN_COUNT, 8),
        ("ipc_queue", MEM_IPC_QUEUE, 1024),
        ("user_pml4_pool", MEM_USER_PML4_POOL, MAX_USER_PML4 * 4096),
        (
            "trapframes",
            MEM_TRAPFRAME_TABLE,
            MAX_PROCS * TRAPFRAME_SIZE,
        ),
        ("frame_refcnt", MEM_FRAME_REFCOUNT, MEM_FRAME_REFCOUNT_SIZE),
        ("wasm_code", MEM_WASM_CODE, MEM_WASM_CODE_MAX),
        ("cap_table", MEM_CAP_TABLE, MAX_CAPS * CAP_ENTRY_SIZE),
        ("pfndb", MEM_PFNDB_BASE, PFNDB_MAX_FRAMES * PFN_ENTRY_SIZE),
        (
            "kstacks_32k",
            MEM_KERNEL_STACK_BASE,
            MAX_PROCS * KERNEL_STACK_SIZE,
        ),
    ];
    for pair in regions.windows(2) {
        let (n0, start0, len0) = pair[0];
        let (n1, start1, _len1) = pair[1];
        let end0 = start0.checked_add(len0).unwrap();
        assert!(
            end0 <= start1,
            "kernel region {n0} [{start0:#x}..{end0:#x}) overlaps {n1} at {start1:#x}"
        );
    }
}

#[test]
fn test_virtio_gpu_wire_abi_and_ring3_syscalls() {
    use core::mem::size_of;
    assert_eq!(VIRTIO_PCI_VENDOR_ID, 0x1AF4);
    assert_eq!(VIRTIO_PCI_DEVICE_ID_GPU, 0x1050);
    assert_eq!(VIRTIO_GPU_RESP_OK_NODATA, 0x1100);
    assert_eq!(VIRTIO_GPU_RESP_OK_DISPLAY_INFO, 0x1101);
    assert_eq!(VIRTIO_GPU_RESP_OK_CAPSET_INFO, 0x1102);
    assert_eq!(VIRTIO_GPU_RESP_OK_CAPSET, 0x1103);
    assert_eq!(VIRTIO_GPU_RESP_ERR_UNSPEC, 0x1200);
    assert_eq!(size_of::<VirtioGpuCtrlHdr>(), 24);
    assert_eq!(size_of::<VirtioGpuUpdateCursor>(), 56);
    assert_eq!(size_of::<VirtioGpuResourceCreate2d>(), 40);
    assert_eq!(size_of::<VirtioGpuCtxCreate>(), 96);
    assert_eq!(size_of::<VirtioGpuResourceCreate3d>(), 72);
    assert_eq!(size_of::<VirtioGpuTransferHost3d>(), 72);
    assert_eq!(size_of::<VirtioGpuResourceCreateBlob>(), 56);
    assert_eq!(size_of::<VirtioGpuRespDisplayInfo>(), 408);

    // Double-buffered 1080p32 scanout fits strictly inside the 16 MiB reserved window.
    let frame_1080p = 1920usize * 1080 * 4;
    assert!(frame_1080p <= MEM_VIRTIO_GPU_FB_BUFFER_STRIDE);
    assert_eq!(MEM_VIRTIO_GPU_FB_BUFFER_STRIDE * 2, MEM_VIRTIO_GPU_FB_SIZE);
    assert_eq!(MEM_VIRTIO_GPU_FB_BASE + MEM_VIRTIO_GPU_FB_SIZE, 0xC000_0000);

    // Virgl3D header encoding matches upstream VIRGL_CMD0(cmd, obj, len).
    assert_eq!(
        virgl_cmd0(VIRGL_CCMD_CLEAR, VIRGL_OBJECT_NULL, 8),
        7 | (8 << 16)
    );
    assert_eq!(
        virgl_cmd0(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SHADER, 12),
        1 | (4 << 8) | (12 << 16)
    );

    // Backend kind round-trip and capability predicates.
    for raw in 0..=6u32 {
        let k = GpuBackendKind::from_u32(raw);
        assert_eq!(k.is_virtio(), matches!(raw, 3..=5));
        assert_eq!(k.has_3d(), matches!(raw, 4 | 5));
    }

    // Disjoint Ring-3 GPU extension syscall numbers.
    let syscalls = [
        HROS_SYS_FB_INFO,
        HROS_SYS_FB_PRESENT,
        HROS_SYS_HID_POLL,
        HROS_SYS_TICKS,
        HROS_SYS_NET_SEND,
        HROS_SYS_NET_RECV,
        HROS_SYS_EXFAT_OP,
        HROS_SYS_GPU_INFO,
        HROS_SYS_GPU_CREATE_CTX,
        HROS_SYS_GPU_IMPORT_VMO,
        HROS_SYS_GPU_SUBMIT,
        HROS_SYS_GPU_WAIT_FENCE,
        HROS_SYS_GPU_DESTROY,
        HROS_SYS_GPU_TRANSFER,
        HROS_SYS_GPU_CAPSET,
        HROS_SYS_FB_PRESENT_RECT,
        HROS_SYS_AVF_HTTP_FETCH,
        HROS_SYS_BLK_OP,
        HROS_SYS_DRV_INFO,
        HROS_SYS_DEV_MAP,
        HROS_SYS_DMA_ALLOC,
    ];
    for i in 0..syscalls.len() {
        for j in (i + 1)..syscalls.len() {
            assert_ne!(syscalls[i], syscalls[j]);
        }
    }
    assert_eq!(SERVICE_ID_GPU, 4);
    assert_eq!(RING3_IO_CAP_DESKTOP_ALL, 0x1F);
    assert_eq!(RING3_IO_CAP_DEV_DMA, 0x20);
    assert_eq!(RING3_IO_CAP_ALL_VALID, 0x3F);
    assert_eq!(RING3_IO_CAP_DESKTOP_ALL & RING3_IO_CAP_DEV_DMA, 0);
    assert_eq!(MAX_RING3_AVF_URL_BYTES, 65_536);
}

#[repr(align(16))]
struct AlignedTestBuf {
    bytes: [u8; 128],
}

#[test]
fn test_c_strlen_and_strnlen_all_alignments_lengths_and_high_bytes() {
    const PAYLOAD_BYTES: [u8; 8] = [0x01, 0x7F, 0x80, 0x81, 0xFE, 0xFF, b'A', b'z'];
    unsafe {
        assert_eq!(c_strlen(core::ptr::null()), 0);
        assert_eq!(c_strnlen(core::ptr::null(), 32), 0);

        let mut buf = AlignedTestBuf { bytes: [0u8; 128] };
        for align_off in 0..16usize {
            for len in 0..=64usize {
                buf.bytes.fill(0x55);
                // Poison pre-pointer bytes with NUL to verify masking & zero borrow into `s[0]`.
                buf.bytes[..align_off].fill(0x00);
                for i in 0..len {
                    buf.bytes[align_off + i] = PAYLOAD_BYTES[i % PAYLOAD_BYTES.len()];
                }
                buf.bytes[align_off + len] = 0x00;

                let ptr = buf.bytes.as_ptr().add(align_off);
                assert_eq!(
                    c_strlen(ptr),
                    len,
                    "c_strlen mismatch at align_off={align_off}, len={len}"
                );
                #[cfg(target_endian = "little")]
                assert_eq!(
                    crate::str::c_strlen_swar(ptr),
                    len,
                    "c_strlen_swar mismatch at align_off={align_off}, len={len}"
                );
                assert_eq!(c_strnlen(ptr, 0), 0);
                assert_eq!(c_strnlen(ptr, len), len);
                assert_eq!(c_strnlen(ptr, len + 1), len);
                assert_eq!(c_strnlen(ptr, len + 17), len);
                if len > 0 {
                    assert_eq!(c_strnlen(ptr, len - 1), len - 1);
                }
            }
        }
    }
}

#[test]
fn test_c_memchr_all_alignments_offsets_and_high_bytes() {
    const TARGETS: [u8; 8] = [0x00, 0x01, 0x7F, 0x80, 0x81, 0xFE, 0xFF, b'X'];
    const LENGTHS: [usize; 17] = [0, 1, 2, 7, 8, 9, 15, 16, 17, 23, 24, 31, 32, 33, 48, 63, 64];

    unsafe {
        assert!(c_memchr(core::ptr::null(), 0, 16).is_null());
        let mut buf = AlignedTestBuf { bytes: [0u8; 128] };

        for &target in &TARGETS {
            // `target ^ 0x01` yields `0x01` after XOR (the strict SWAR borrow-propagation edge case).
            let fill = target ^ 0x01;
            for align_off in 0..16usize {
                for &len in &LENGTHS {
                    // Poison both pre-pointer and post-end regions with `target` to catch over-reads.
                    buf.bytes.fill(target);
                    buf.bytes[align_off..align_off + len].fill(fill);

                    let ptr = buf.bytes.as_ptr().add(align_off);
                    assert!(
                        c_memchr(ptr, i32::from(target), len).is_null(),
                        "unexpected hit at target={target:#x} align_off={align_off} len={len}"
                    );
                    #[cfg(target_endian = "little")]
                    if len > 0 {
                        assert!(
                            crate::mem::c_memchr_swar(ptr, target, len).is_null(),
                            "unexpected SWAR hit at target={target:#x} align_off={align_off} len={len}"
                        );
                    }

                    for hit in 0..len {
                        buf.bytes[align_off + hit] = target;
                        let expected = ptr.add(hit);
                        assert_eq!(
                            c_memchr(ptr, i32::from(target), len),
                            expected,
                            "c_memchr miss target={target:#x} align={align_off} len={len} hit={hit}"
                        );
                        #[cfg(target_endian = "little")]
                        assert_eq!(
                            crate::mem::c_memchr_swar(ptr, target, len),
                            expected,
                            "c_memchr_swar miss target={target:#x} align={align_off} len={len} hit={hit}"
                        );
                        buf.bytes[align_off + hit] = fill;
                    }
                }
            }
        }
    }
}

#[test]
fn test_c_strcmp_and_strncmp_all_alignment_pairs_and_high_bytes() {
    const SEED: [u8; 8] = [0x01, 0x41, 0x7F, 0x80, 0x81, 0xFE, 0xFF, 0x33];
    const TEST_LENS: [usize; 8] = [0, 1, 7, 8, 9, 15, 16, 35];

    unsafe {
        let single_a = c"a".as_ptr().cast::<u8>();
        assert_eq!(c_strcmp(core::ptr::null(), core::ptr::null()), 0);
        assert_eq!(c_strcmp(core::ptr::null(), single_a), -1);
        assert_eq!(c_strcmp(single_a, core::ptr::null()), 1);
        assert_eq!(c_strncmp(core::ptr::null(), single_a, 0), 0);
        assert_eq!(c_strncmp(core::ptr::null(), single_a, 1), -1);
        assert_eq!(c_strncmp(single_a, core::ptr::null(), 1), 1);

        let mut b1 = AlignedTestBuf { bytes: [0u8; 128] };
        let mut b2 = AlignedTestBuf { bytes: [0u8; 128] };

        for a1 in 0..8usize {
            for a2 in 0..8usize {
                for &len in &TEST_LENS {
                    b1.bytes.fill(0xAA);
                    b2.bytes.fill(0xBB);
                    for i in 0..len {
                        let v = SEED[i % SEED.len()];
                        b1.bytes[a1 + i] = v;
                        b2.bytes[a2 + i] = v;
                    }
                    b1.bytes[a1 + len] = 0;
                    b2.bytes[a2 + len] = 0;
                    // Distinct bytes after NUL must never affect strcmp or strncmp.
                    b1.bytes[a1 + len + 1] = 0x11;
                    b2.bytes[a2 + len + 1] = 0xEE;

                    let p1 = b1.bytes.as_ptr().add(a1);
                    let p2 = b2.bytes.as_ptr().add(a2);
                    assert_eq!(c_strcmp(p1, p2), 0);
                    assert_eq!(c_strcmp(p1, p1), 0);
                    assert_eq!(c_strncmp(p1, p2, len + 10), 0);

                    if len > 0 {
                        for diff_pos in [0, len / 2, len - 1] {
                            let saved1 = b1.bytes[a1 + diff_pos];
                            let saved2 = b2.bytes[a2 + diff_pos];
                            // Unsigned byte comparison: 0x7F < 0x80 and 0xFF > 0x01.
                            b1.bytes[a1 + diff_pos] = 0x7F;
                            b2.bytes[a2 + diff_pos] = 0x80;
                            assert_eq!(c_strcmp(p1, p2), 0x7F - 0x80);
                            assert_eq!(c_strncmp(p1, p2, diff_pos), 0);
                            assert_eq!(c_strncmp(p1, p2, diff_pos + 1), 0x7F - 0x80);

                            b1.bytes[a1 + diff_pos] = 0xFF;
                            b2.bytes[a2 + diff_pos] = 0x01;
                            assert_eq!(c_strcmp(p1, p2), 0xFF - 0x01);
                            assert_eq!(c_strncmp(p1, p2, diff_pos + 1), 0xFF - 0x01);

                            b1.bytes[a1 + diff_pos] = saved1;
                            b2.bytes[a2 + diff_pos] = saved2;
                        }
                    }
                }
            }
        }
    }
}
