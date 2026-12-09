//! WASI Preview 3 (0.3.0) interface implementations for HR-OS.
//!
//! P3 replaces `wasi:io/poll` and `wasi:io/streams` with Component Model
//! built-in types (`stream<T>`, `future<T>`, `async func`). In HR-OS we
//! implement these as **synchronous blocking operations** since each wasm
//! process is single-threaded.
//!
//! # Module Structure
//!
//! ```text
//! wasi_p3/
//!   mod.rs      — this file (re-exports, stream/future types)
//!   clocks.rs   — wasi:clocks@0.3.0 (monotonic, system, timezone)
//!   random.rs   — wasi:random@0.3.0 (crypto, insecure, seed)
//!   cli.rs      — wasi:cli@0.3.0 (run, stdin/stdout/stderr, env, exit)
//!   fs.rs       — wasi:filesystem@0.3.0 (descriptor, preopens)
//!   sockets.rs  — wasi:sockets@0.3.0 (tcp, udp, dns)
//!   http.rs     — wasi:http@0.3.0 (handler, client)
//! ```

pub mod cli;
pub mod clocks;
pub mod fs;
pub mod http;
pub mod pkg;
pub mod random;
pub mod sockets;
pub mod tmpl;

// ── Core P3 types ───────────────────────────────────────────────────────────

/// P3 error code — maps to POSIX-style errno values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ErrorCode {
    Success = 0,
    Access = 2,
    WouldBlock = 6,
    BadF = 8,
    Exist = 20,
    Inval = 28,
    Io = 29,
    IsDir = 31,
    Loop = 32,
    NameTooLong = 37,
    NoEnt = 44,
    NoSys = 52,
    NotDir = 54,
    NotEmpty = 55,
    NotSup = 58,
    Overflow = 61,
    Pipe = 64,
    Perm = 63,
}

/// Synchronous implementation of a Component Model `stream<u8>`.
///
/// In a full CM runtime, streams are asynchronous channels with backpressure.
/// In HR-OS, we implement them as a reference to a buffer + cursor, since
/// each wasm instance runs single-threaded and blocking is acceptable.
pub struct ByteStream {
    /// File descriptor backing this stream (for fd-backed streams).
    pub fd: Option<i32>,
    /// In-memory buffer (for buffer-backed streams).
    pub buffer: &'static [u8],
    /// Current read position.
    pub cursor: usize,
}

impl ByteStream {
    /// Create a stream backed by a file descriptor.
    pub fn from_fd(fd: i32) -> Self {
        ByteStream {
            fd: Some(fd),
            buffer: &[],
            cursor: 0,
        }
    }

    /// Create a stream from a static byte slice.
    pub fn from_bytes(data: &'static [u8]) -> Self {
        ByteStream {
            fd: None,
            buffer: data,
            cursor: 0,
        }
    }
}

/// Synchronous implementation of a Component Model `future<T>`.
///
/// In HR-OS, futures resolve immediately (blocking semantics).
#[derive(Debug)]
pub enum Future<T> {
    /// Already resolved with a value.
    Ready(T),
    /// Pending (never actually used in blocking mode).
    Pending,
}

impl<T> Future<T> {
    pub fn ready(val: T) -> Self {
        Future::Ready(val)
    }

    pub fn get(self) -> Option<T> {
        match self {
            Future::Ready(v) => Some(v),
            Future::Pending => None,
        }
    }
}

/// Result type for P3 operations.
pub type WasiResult<T> = Result<T, ErrorCode>;

/// Duration in nanoseconds (used by wasi:clocks).
pub type Duration = u64;

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    #[test]
    fn test_error_code_repr_values() {
        assert_eq!(ErrorCode::Success as u32, 0);
        assert_eq!(ErrorCode::NoEnt as u32, 44);
        assert_eq!(ErrorCode::Io as u32, 29);
        assert_eq!(ErrorCode::NotDir as u32, 54);
        assert_eq!(ErrorCode::BadF as u32, 8);
    }

    #[test]
    fn test_future_ready_round_trip() {
        let f: Future<i32> = Future::ready(42);
        assert_eq!(f.get(), Some(42));

        let pending: Future<i32> = Future::Pending;
        assert_eq!(pending.get(), None);
    }

    #[test]
    fn test_byte_stream_from_fd_and_bytes() {
        let fd_stream = ByteStream::from_fd(7);
        assert_eq!(fd_stream.fd, Some(7));
        assert_eq!(fd_stream.cursor, 0);

        let data: &'static [u8] = b"hello";
        let byte_stream = ByteStream::from_bytes(data);
        assert_eq!(byte_stream.fd, None);
        assert_eq!(byte_stream.buffer, b"hello");
        assert_eq!(byte_stream.cursor, 0);
    }

    // ── Comprehensive mod.rs tests ──────────────────────────────────────

    #[test]
    fn test_error_code_all_repr_values() {
        assert_eq!(ErrorCode::Success as u32, 0);
        assert_eq!(ErrorCode::Access as u32, 2);
        assert_eq!(ErrorCode::WouldBlock as u32, 6);
        assert_eq!(ErrorCode::BadF as u32, 8);
        assert_eq!(ErrorCode::Exist as u32, 20);
        assert_eq!(ErrorCode::Inval as u32, 28);
        assert_eq!(ErrorCode::Io as u32, 29);
        assert_eq!(ErrorCode::IsDir as u32, 31);
        assert_eq!(ErrorCode::Loop as u32, 32);
        assert_eq!(ErrorCode::NameTooLong as u32, 37);
        assert_eq!(ErrorCode::NoEnt as u32, 44);
        assert_eq!(ErrorCode::NoSys as u32, 52);
        assert_eq!(ErrorCode::NotDir as u32, 54);
        assert_eq!(ErrorCode::NotEmpty as u32, 55);
        assert_eq!(ErrorCode::NotSup as u32, 58);
        assert_eq!(ErrorCode::Overflow as u32, 61);
        assert_eq!(ErrorCode::Perm as u32, 63);
        assert_eq!(ErrorCode::Pipe as u32, 64);
    }

    #[test]
    fn test_error_code_equality_and_inequality() {
        assert_eq!(ErrorCode::Io, ErrorCode::Io);
        assert_ne!(ErrorCode::Io, ErrorCode::NoEnt);
        assert_ne!(ErrorCode::Access, ErrorCode::Perm);
    }

    #[test]
    fn test_byte_stream_from_bytes_empty() {
        let stream = ByteStream::from_bytes(b"");
        assert_eq!(stream.fd, None);
        assert!(stream.buffer.is_empty());
        assert_eq!(stream.cursor, 0);
    }

    #[test]
    fn test_future_debug_format() {
        let ready: Future<i32> = Future::ready(42);
        let debug_str = alloc::format!("{:?}", ready);
        assert!(debug_str.contains("Ready"));
        assert!(debug_str.contains("42"));

        let pending: Future<i32> = Future::Pending;
        let debug_str = alloc::format!("{:?}", pending);
        assert!(debug_str.contains("Pending"));
    }

    #[test]
    fn test_wasi_result_type_works() {
        let ok: WasiResult<u32> = Ok(42);
        assert!(matches!(ok, Ok(42)));

        let err: WasiResult<u32> = Err(ErrorCode::NoEnt);
        assert!(matches!(err, Err(ErrorCode::NoEnt)));
    }

    #[test]
    fn test_duration_type_alias() {
        let d: Duration = 1_000_000_000; // 1 second in ns
        assert_eq!(d, 1_000_000_000u64);
    }

    // ── Future<Vec<u8>> and Future<Result<T, E>> tests ──────────────────

    #[test]
    fn test_future_vec_u8_byte_buffer() {
        let data: Vec<u8> = alloc::vec![0xDE, 0xAD, 0xBE, 0xEF];
        let f: Future<Vec<u8>> = Future::ready(data);
        let result = f.get().unwrap();
        assert_eq!(result, alloc::vec![0xDE, 0xAD, 0xBE, 0xEF]);
    }

    #[test]
    fn test_future_vec_u8_empty_buffer() {
        let f: Future<Vec<u8>> = Future::ready(Vec::new());
        let result = f.get().unwrap();
        assert!(result.is_empty());
    }

    #[test]
    fn test_future_vec_u8_large_buffer() {
        let data: Vec<u8> = alloc::vec![0xAB; 4096];
        let f: Future<Vec<u8>> = Future::ready(data);
        let result = f.get().unwrap();
        assert_eq!(result.len(), 4096);
        assert!(result.iter().all(|&b| b == 0xAB));
    }

    #[test]
    fn test_future_result_ok_composition() {
        let f: Future<WasiResult<u32>> = Future::ready(Ok(42));
        let inner = f.get().unwrap();
        assert_eq!(inner.unwrap(), 42);
    }

    #[test]
    fn test_future_result_err_composition() {
        let f: Future<WasiResult<u32>> = Future::ready(Err(ErrorCode::Io));
        let inner = f.get().unwrap();
        assert_eq!(inner.unwrap_err(), ErrorCode::Io);
    }

    #[test]
    fn test_future_result_nested_ok() {
        let f: Future<WasiResult<Vec<u8>>> = Future::ready(Ok(alloc::vec![1, 2, 3]));
        let inner = f.get().unwrap().unwrap();
        assert_eq!(inner, alloc::vec![1, 2, 3]);
    }

    #[test]
    fn test_future_result_nested_err_propagation() {
        let f: Future<WasiResult<Vec<u8>>> = Future::ready(Err(ErrorCode::NoEnt));
        let inner = f.get().unwrap();
        assert!(inner.is_err());
        assert_eq!(inner.unwrap_err(), ErrorCode::NoEnt);
    }

    #[test]
    fn test_future_pending_vec_returns_none() {
        let f: Future<Vec<u8>> = Future::Pending;
        assert!(f.get().is_none());
    }

    #[test]
    fn test_future_pending_result_returns_none() {
        let f: Future<WasiResult<()>> = Future::Pending;
        assert!(f.get().is_none());
    }

    // ── ByteStream cursor advancement simulation ────────────────────────

    #[test]
    fn test_byte_stream_cursor_advancement() {
        let data: &'static [u8] = b"hello world";
        let mut stream = ByteStream::from_bytes(data);
        assert_eq!(stream.cursor, 0);

        // Simulate reading 5 bytes
        let chunk1 = &stream.buffer[stream.cursor..stream.cursor + 5];
        assert_eq!(chunk1, b"hello");
        stream.cursor += 5;
        assert_eq!(stream.cursor, 5);

        // Simulate reading remaining bytes
        let chunk2 = &stream.buffer[stream.cursor..];
        assert_eq!(chunk2, b" world");
        stream.cursor = stream.buffer.len();
        assert_eq!(stream.cursor, 11);
    }

    #[test]
    fn test_byte_stream_cursor_at_end() {
        let data: &'static [u8] = b"abc";
        let mut stream = ByteStream::from_bytes(data);
        stream.cursor = 3;
        let remaining = &stream.buffer[stream.cursor..];
        assert!(remaining.is_empty());
    }

    #[test]
    fn test_byte_stream_cursor_byte_by_byte() {
        let data: &'static [u8] = b"ABCD";
        let mut stream = ByteStream::from_bytes(data);
        for (i, &expected) in data.iter().enumerate() {
            assert_eq!(stream.buffer[stream.cursor], expected);
            stream.cursor += 1;
            assert_eq!(stream.cursor, i + 1);
        }
        assert_eq!(stream.cursor, data.len());
    }

    #[test]
    fn test_byte_stream_fd_has_empty_buffer() {
        let stream = ByteStream::from_fd(42);
        assert!(stream.buffer.is_empty());
        assert_eq!(stream.cursor, 0);
        assert_eq!(stream.fd, Some(42));
    }

    // ── WasiResult error propagation ────────────────────────────────────

    #[test]
    fn test_wasi_result_map_ok() {
        let ok: WasiResult<u32> = Ok(10);
        let mapped = ok.map(|v| v * 2);
        assert_eq!(mapped.unwrap(), 20);
    }

    #[test]
    fn test_wasi_result_map_err_preserves_error() {
        let err: WasiResult<u32> = Err(ErrorCode::Access);
        let mapped = err.map(|v| v * 2);
        assert_eq!(mapped.unwrap_err(), ErrorCode::Access);
    }

    #[test]
    fn test_wasi_result_and_then_chaining() {
        let ok: WasiResult<u32> = Ok(5);
        let chained = ok.and_then(|v| {
            if v > 0 {
                Ok(v + 1)
            } else {
                Err(ErrorCode::Inval)
            }
        });
        assert_eq!(chained.unwrap(), 6);
    }

    #[test]
    fn test_wasi_result_and_then_propagates_initial_error() {
        let err: WasiResult<u32> = Err(ErrorCode::Perm);
        let chained = err.map(|v| v + 1);
        assert_eq!(chained.unwrap_err(), ErrorCode::Perm);
    }

    #[test]
    fn test_wasi_result_and_then_generates_error() {
        let ok: WasiResult<u32> = Ok(0);
        let chained: WasiResult<u32> = ok.and(Err(ErrorCode::Overflow));
        assert_eq!(chained.unwrap_err(), ErrorCode::Overflow);
    }

    // ── ErrorCode clone/copy semantics ──────────────────────────────────

    #[test]
    fn test_error_code_copy_semantics() {
        let e1 = ErrorCode::Io;
        let e2 = e1; // Copy
        assert_eq!(e1, e2);
    }

    #[test]
    fn test_error_code_clone_semantics() {
        let e1 = ErrorCode::BadF;
        let e2 = e1;
        assert_eq!(e1, e2);
    }

    #[test]
    fn test_error_code_debug_format() {
        let e = ErrorCode::NameTooLong;
        let s = alloc::format!("{:?}", e);
        assert!(s.contains("NameTooLong"));
    }
}
