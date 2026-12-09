//! Sandboxed WASI Preview 1 filesystem (`path_open`, path normalization, per-context root
//! confinement) and bounded zero-initialized `poll_oneoff` event dispatch.

use alloc::vec::Vec;

use super::{
    ctx, try_active_ctx, WasiFdKind, WasiFdRights, DEFAULT_SANDBOX_ROOT, ERRNO_BADF, ERRNO_FAULT,
    ERRNO_INVAL, ERRNO_NOENT, ERRNO_NOSYS, ERRNO_NOTCAPABLE, ERRNO_SUCCESS, MAX_SANDBOX_ROOT_LEN,
};
use crate::platform;

const MAX_POLL_SUBSCRIPTIONS: usize = 1024;
const WASI_SUBSCRIPTION_BYTES: u64 = 48;
const WASI_EVENT_BYTES: u64 = 32;
const WASI_EVENTTYPE_CLOCK: u8 = 0;
const WASI_EVENTTYPE_FD_READ: u8 = 1;
const WASI_EVENTTYPE_FD_WRITE: u8 = 2;
const WASI_OFLAG_CREAT: i32 = 1 << 0;
const WASI_OFLAG_TRUNC: i32 = 1 << 3;

/// Validate and normalize a sandbox-relative WASI path into a NUL-terminated buffer.
///
/// Rejects NUL bytes (`ERRNO_INVAL`), leading `/` or `\` (`ERRNO_NOTCAPABLE`), and any `..`
/// escape above the preopened root (`depth < 0`) or empty `.` root target.
pub(crate) fn normalize_sandbox_rel_path(raw: &[u8], out: &mut [u8; 256]) -> Result<usize, i32> {
    if raw.is_empty() || raw.len() > 255 || raw.contains(&0) {
        return Err(ERRNO_INVAL);
    }
    if raw[0] == b'/' || raw.contains(&b'\\') {
        return Err(ERRNO_NOTCAPABLE);
    }

    let mut segments: [&[u8]; 128] = [&[]; 128];
    let mut depth: isize = 0;
    for seg in raw.split(|&b| b == b'/') {
        if seg.is_empty() || seg == b"." {
            continue;
        }
        if seg == b".." {
            depth -= 1;
            if depth < 0 {
                return Err(ERRNO_NOTCAPABLE);
            }
            continue;
        }
        if (depth as usize) >= segments.len() {
            return Err(ERRNO_INVAL);
        }
        segments[depth as usize] = seg;
        depth += 1;
    }

    if depth <= 0 {
        return Err(ERRNO_NOTCAPABLE);
    }

    let mut cursor = 0usize;
    for (idx, seg) in segments[..depth as usize].iter().enumerate() {
        if idx > 0 {
            if cursor >= 255 {
                return Err(ERRNO_INVAL);
            }
            out[cursor] = b'/';
            cursor += 1;
        }
        if cursor.saturating_add(seg.len()) > 255 {
            return Err(ERRNO_INVAL);
        }
        out[cursor..cursor + seg.len()].copy_from_slice(seg);
        cursor += seg.len();
    }
    out[cursor] = 0;
    Ok(cursor)
}

/// Resolve a guest-relative path strictly beneath `sandbox_root` (rejecting `"/"` and traversal).
pub fn resolve_sandboxed_host_path(
    sandbox_root: &[u8],
    raw_rel: &[u8],
    out: &mut [u8; 384],
) -> Result<usize, i32> {
    let mut rel_buf = [0u8; 256];
    let rel_len = normalize_sandbox_rel_path(raw_rel, &mut rel_buf)?;
    if sandbox_root.len() < 2
        || sandbox_root[0] != b'/'
        || sandbox_root == b"/"
        || sandbox_root.contains(&0)
        || sandbox_root.contains(&b'\\')
    {
        return Err(ERRNO_NOTCAPABLE);
    }
    let total = sandbox_root
        .len()
        .checked_add(1)
        .and_then(|v| v.checked_add(rel_len))
        .ok_or(ERRNO_INVAL)?;
    if total >= out.len() {
        return Err(ERRNO_INVAL);
    }
    out[..sandbox_root.len()].copy_from_slice(sandbox_root);
    out[sandbox_root.len()] = b'/';
    out[sandbox_root.len() + 1..total].copy_from_slice(&rel_buf[..rel_len]);
    out[total] = 0;
    Ok(total)
}

/// Resolve a guest-relative path beneath the active `WasiCtx` sandbox root (or default non-root
/// `DEFAULT_SANDBOX_ROOT` when no `WasiCtx` is active; fails closed if active root was cleared).
pub(crate) fn resolve_active_sandbox_path(
    raw_rel: &[u8],
    out: &mut [u8; 384],
) -> Result<usize, i32> {
    let mut root_copy = [0u8; MAX_SANDBOX_ROOT_LEN];
    let root_slice: &[u8] = if let Some(c) = try_active_ctx() {
        let r = c.sandbox_root();
        root_copy[..r.len()].copy_from_slice(r);
        &root_copy[..r.len()]
    } else {
        DEFAULT_SANDBOX_ROOT
    };
    resolve_sandboxed_host_path(root_slice, raw_rel, out)
}

/// `path_open` — open a file relative to a preopened directory, confining under `c.sandbox_root`
/// and intersecting requested rights strictly with `dir_entry.inheriting_rights`.
pub(super) extern "C" fn wasi_path_open(
    fd: i32,
    _dirflags: i32,
    path_ptr: i32,
    path_len: i32,
    oflags: i32,
    fs_rights_base: i64,
    fs_rights_inheriting: i64,
    _fdflags: i32,
    opened_fd_ptr: i32,
) -> i32 {
    let c = ctx();
    if path_ptr < 0 || path_len < 0 || opened_fd_ptr < 0 {
        return ERRNO_FAULT;
    }
    let Some(path_end) = (path_ptr as u32 as u64).checked_add(path_len as u32 as u64) else {
        return ERRNO_FAULT;
    };
    let Some(fd_out_end) = (opened_fd_ptr as u32 as u64).checked_add(4) else {
        return ERRNO_FAULT;
    };
    if path_end > c.memory_size || fd_out_end > c.memory_size {
        return ERRNO_FAULT;
    }
    let dir_entry = match c.lookup_fd(fd, WasiFdRights::PATH_OPEN) {
        Ok(entry) if entry.kind == WasiFdKind::PreopenDir => entry,
        _ => return ERRNO_BADF,
    };
    if path_len == 0 || path_len > 255 {
        return ERRNO_INVAL;
    }
    if (oflags & (WASI_OFLAG_CREAT | WASI_OFLAG_TRUNC)) != 0
        && !dir_entry.inheriting_rights.contains(WasiFdRights::WRITE)
    {
        return ERRNO_NOTCAPABLE;
    }

    let raw_slice = unsafe {
        core::slice::from_raw_parts(
            c.mem_ptr(path_ptr as u32, path_len as u64),
            path_len as usize,
        )
    };
    let mut host_path = [0u8; 384];
    if let Err(errno) = resolve_sandboxed_host_path(c.sandbox_root(), raw_slice, &mut host_path) {
        return errno;
    }

    let res = platform::path_open(&host_path);
    if res < 0 {
        return ERRNO_NOENT;
    }
    let Ok(host_fd) = i32::try_from(res) else {
        platform::debug(b"[WASI] path_open returned out-of-range host fd\n");
        return ERRNO_BADF;
    };
    let effective_base =
        WasiFdRights::from_wasi_p1_file_rights_clamped(fs_rights_base, dir_entry.inheriting_rights);
    let effective_inheriting = WasiFdRights::from_wasi_p1_file_rights_clamped(
        fs_rights_inheriting,
        dir_entry.inheriting_rights,
    )
    .intersect(dir_entry.inheriting_rights);
    match c.register_host_fd_with_inheriting(
        host_fd,
        WasiFdKind::RegularFile,
        effective_base,
        effective_inheriting,
        true,
    ) {
        Ok(guest_fd) => {
            c.write_u32(opened_fd_ptr as u32, guest_fd as u32);
            ERRNO_SUCCESS
        }
        Err(errno) => {
            if platform::fd_close(host_fd) < 0 {
                platform::debug(b"[WASI] failed to close host fd after registration error\n");
            }
            errno
        }
    }
}

/// `poll_oneoff` — validates subscription and event buffers, zero-initializes every 32-byte
/// `event` record, copies each `userdata` + `eventtype`, and checks FD read/write capabilities.
pub(super) extern "C" fn wasi_poll_oneoff(
    in_ptr: i32,
    out_ptr: i32,
    nsubscriptions: i32,
    nevents_ptr: i32,
) -> i32 {
    let c = ctx();
    if in_ptr < 0 || out_ptr < 0 || nevents_ptr < 0 {
        return ERRNO_FAULT;
    }
    let Some(nevents_end) = (nevents_ptr as u32 as u64).checked_add(4) else {
        return ERRNO_FAULT;
    };
    if nevents_end > c.memory_size {
        return ERRNO_FAULT;
    }
    if nsubscriptions <= 0 || (nsubscriptions as usize) > MAX_POLL_SUBSCRIPTIONS {
        c.write_u32(nevents_ptr as u32, 0);
        return ERRNO_INVAL;
    }
    let count = nsubscriptions as u64;
    let Some(in_bytes) = count.checked_mul(WASI_SUBSCRIPTION_BYTES) else {
        return ERRNO_FAULT;
    };
    let Some(out_bytes) = count.checked_mul(WASI_EVENT_BYTES) else {
        return ERRNO_FAULT;
    };
    let Some(in_end) = (in_ptr as u32 as u64).checked_add(in_bytes) else {
        return ERRNO_FAULT;
    };
    let Some(out_end) = (out_ptr as u32 as u64).checked_add(out_bytes) else {
        return ERRNO_FAULT;
    };
    if in_end > c.memory_size || out_end > c.memory_size {
        return ERRNO_FAULT;
    }

    let mut subs: Vec<(u64, u8, i32)> = Vec::with_capacity(nsubscriptions as usize);
    unsafe {
        let base_in = c.mem_ptr(in_ptr as u32, in_bytes);
        for i in 0..(nsubscriptions as usize) {
            let sub = base_in.add(i * (WASI_SUBSCRIPTION_BYTES as usize));
            let userdata = core::ptr::read_unaligned(sub.cast::<u64>());
            let tag = *sub.add(8);
            let sub_fd = core::ptr::read_unaligned(sub.add(16).cast::<i32>());
            subs.push((userdata, tag, sub_fd));
        }
        let base_out = c.mem_ptr_mut(out_ptr as u32, out_bytes);
        core::ptr::write_bytes(base_out, 0, out_bytes as usize);
    }

    for (i, (userdata, tag, sub_fd)) in subs.into_iter().enumerate() {
        let (ev_err, nbytes): (u16, u64) = match tag {
            WASI_EVENTTYPE_CLOCK => (ERRNO_SUCCESS as u16, 0),
            WASI_EVENTTYPE_FD_READ => match c.lookup_fd(sub_fd, WasiFdRights::READ) {
                Ok(_) => (ERRNO_SUCCESS as u16, 0),
                Err(e) => (e as u16, 0),
            },
            WASI_EVENTTYPE_FD_WRITE => match c.lookup_fd(sub_fd, WasiFdRights::WRITE) {
                Ok(_) => (ERRNO_SUCCESS as u16, 4096),
                Err(e) => (e as u16, 0),
            },
            _ => (ERRNO_INVAL as u16, 0),
        };
        unsafe {
            let ev = c
                .mem_ptr_mut(out_ptr as u32, out_bytes)
                .add(i * (WASI_EVENT_BYTES as usize));
            core::ptr::write_unaligned(ev.cast::<u64>(), userdata);
            core::ptr::write_unaligned(ev.add(8).cast::<u16>(), ev_err);
            *ev.add(10) = tag;
            core::ptr::write_unaligned(ev.add(16).cast::<u64>(), nbytes);
        }
    }
    c.write_u32(nevents_ptr as u32, nsubscriptions as u32);
    ERRNO_SUCCESS
}

pub(super) extern "C" fn wasi_fd_readdir(
    fd: i32,
    _buf: i32,
    _buf_len: i32,
    _cookie: i64,
    _bufused_ptr: i32,
) -> i32 {
    match ctx().lookup_fd(fd, WasiFdRights::NONE) {
        Ok(entry) if entry.kind == WasiFdKind::PreopenDir => ERRNO_NOSYS,
        _ => ERRNO_BADF,
    }
}

pub(super) extern "C" fn wasi_path_create_directory(
    fd: i32,
    _path_ptr: i32,
    _path_len: i32,
) -> i32 {
    match ctx().lookup_fd(fd, WasiFdRights::PATH_OPEN) {
        Ok(entry) if entry.kind == WasiFdKind::PreopenDir => ERRNO_NOSYS,
        _ => ERRNO_BADF,
    }
}

pub(super) extern "C" fn wasi_path_remove_directory(
    fd: i32,
    _path_ptr: i32,
    _path_len: i32,
) -> i32 {
    match ctx().lookup_fd(fd, WasiFdRights::PATH_OPEN) {
        Ok(entry) if entry.kind == WasiFdKind::PreopenDir => ERRNO_NOSYS,
        _ => ERRNO_BADF,
    }
}

pub(super) extern "C" fn wasi_path_unlink_file(fd: i32, _path_ptr: i32, _path_len: i32) -> i32 {
    match ctx().lookup_fd(fd, WasiFdRights::PATH_OPEN) {
        Ok(entry) if entry.kind == WasiFdKind::PreopenDir => ERRNO_NOSYS,
        _ => ERRNO_BADF,
    }
}
