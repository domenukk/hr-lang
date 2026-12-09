//! `wasi:cli@0.3.0` — CLI program world.
//!
//! Provides the `run` entrypoint, stdio streams, environment access,
//! and exit functionality for CLI-style WASI programs.

use alloc::{string::String, vec::Vec};

use super::{ByteStream, ErrorCode, Future, WasiResult};
use crate::platform;

/// `wasi:cli/environment@0.3.0`
pub mod environment {
    use super::*;

    /// `get-environment() -> list<(string, string)>`
    /// Returns the process environment variables.
    /// HR-OS has no environment — returns empty list.
    pub fn get_environment() -> Vec<(String, String)> {
        Vec::new()
    }

    /// `get-arguments() -> list<string>`
    /// Returns the command-line arguments.
    pub fn get_arguments() -> Vec<String> {
        // Default single argument: the program name
        alloc::vec![String::from("wasm")]
    }

    /// `get-initial-cwd() -> option<string>`
    /// Returns the initial working directory.
    pub fn get_initial_cwd() -> Option<String> {
        Some(String::from("/"))
    }
}

/// `wasi:cli/stdin@0.3.0`
pub mod stdin {
    use super::*;

    /// `read-via-stream() -> (stream<u8>, future<result<_, error-code>>)`
    ///
    /// Returns a byte stream connected to serial input and a future
    /// that resolves when the stream ends (EOF or error).
    pub fn read_via_stream() -> (ByteStream, Future<WasiResult<()>>) {
        (ByteStream::from_fd(0), Future::ready(Ok(())))
    }
}

/// `wasi:cli/stdout@0.3.0`
pub mod stdout {
    use super::*;

    /// `write-via-stream(data: stream<u8>) -> future<result<_, error-code>>`
    ///
    /// Consumes the stream, writing all data to serial stdout.
    /// In blocking mode, writes happen immediately.
    pub fn write_via_stream(data: &[u8]) -> Future<WasiResult<()>> {
        platform::serial_write(data);
        Future::ready(Ok(()))
    }
}

/// `wasi:cli/stderr@0.3.0`
pub mod stderr {
    use super::*;

    /// `write-via-stream(data: stream<u8>) -> future<result<_, error-code>>`
    pub fn write_via_stream(data: &[u8]) -> Future<WasiResult<()>> {
        platform::serial_write(data);
        Future::ready(Ok(()))
    }
}

/// `wasi:cli/run@0.3.0`
pub mod run {
    use super::*;

    /// `async func run() -> result`
    ///
    /// This is the main entrypoint for CLI programs.
    /// In HR-OS, we call the wasm _start function synchronously.
    /// The runtime calls this; it's not a host function itself.
    pub fn run_result(exit_code: i32) -> WasiResult<()> {
        if exit_code == 0 {
            Ok(())
        } else {
            Err(ErrorCode::Io)
        }
    }
}

/// `wasi:cli/terminal-input@0.3.0`
pub mod terminal_input {
    /// `resource terminal-input` — opaque handle for terminal input.
    /// HR-OS has no PTY support, so terminal resources are not available.
    pub struct TerminalInput;
}

/// `wasi:cli/terminal-output@0.3.0`
pub mod terminal_output {
    /// `resource terminal-output` — opaque handle for terminal output.
    /// HR-OS has no PTY support, so terminal resources are not available.
    pub struct TerminalOutput;
}

/// `wasi:cli/terminal-stdin@0.3.0`
pub mod terminal_stdin {
    use super::terminal_input::TerminalInput;

    /// `get-terminal-stdin() -> option<terminal-input>`
    /// Returns None — HR-OS has no PTY.
    pub fn get_terminal_stdin() -> Option<TerminalInput> {
        None
    }
}

/// `wasi:cli/terminal-stdout@0.3.0`
pub mod terminal_stdout {
    use super::terminal_output::TerminalOutput;

    /// `get-terminal-stdout() -> option<terminal-output>`
    /// Returns None — HR-OS has no PTY.
    pub fn get_terminal_stdout() -> Option<TerminalOutput> {
        None
    }
}

/// `wasi:cli/terminal-stderr@0.3.0`
pub mod terminal_stderr {
    use super::terminal_output::TerminalOutput;

    /// `get-terminal-stderr() -> option<terminal-output>`
    /// Returns None — HR-OS has no PTY.
    pub fn get_terminal_stderr() -> Option<TerminalOutput> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_environment_returns_empty() {
        let env = environment::get_environment();
        assert!(env.is_empty());
    }

    #[test]
    fn test_get_arguments_returns_program_name() {
        let args = environment::get_arguments();
        assert_eq!(args.len(), 1);
        assert_eq!(args[0], "wasm");
    }

    #[test]
    fn test_get_initial_cwd_is_root() {
        let cwd = environment::get_initial_cwd();
        assert_eq!(cwd, Some(String::from("/")));
    }

    #[test]
    fn test_run_result_success_and_failure() {
        assert!(run::run_result(0).is_ok());
        assert!(run::run_result(1).is_err());
        assert_eq!(run::run_result(42).unwrap_err(), ErrorCode::Io);
    }

    #[test]
    fn test_terminal_stdin_returns_none() {
        assert!(terminal_stdin::get_terminal_stdin().is_none());
    }

    #[test]
    fn test_terminal_stdout_returns_none() {
        assert!(terminal_stdout::get_terminal_stdout().is_none());
    }

    #[test]
    fn test_terminal_stderr_returns_none() {
        assert!(terminal_stderr::get_terminal_stderr().is_none());
    }

    #[test]
    fn test_terminal_input_struct_exists() {
        // Verify the type is constructible (opaque resource handle).
        let _input = terminal_input::TerminalInput;
    }

    #[test]
    fn test_terminal_output_struct_exists() {
        // Verify the type is constructible (opaque resource handle).
        let _output = terminal_output::TerminalOutput;
    }

    #[test]
    fn test_stdin_read_via_stream_returns_fd_zero() {
        let (stream, future) = stdin::read_via_stream();
        assert_eq!(stream.fd, Some(0));
        assert!(future.get().unwrap().is_ok());
    }

    #[test]
    fn test_stdout_write_via_stream_resolves_ok() {
        let future = stdout::write_via_stream(b"test output");
        assert!(future.get().unwrap().is_ok());
    }

    #[test]
    fn test_stderr_write_via_stream_resolves_ok() {
        let future = stderr::write_via_stream(b"test error");
        assert!(future.get().unwrap().is_ok());
    }

    // ── ExitCode custom values ──────────────────────────────────────────

    #[test]
    fn test_run_result_zero_is_success() {
        let result = run::run_result(0);
        assert!(result.is_ok());
    }

    #[test]
    fn test_run_result_one_is_error() {
        let result = run::run_result(1);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), ErrorCode::Io);
    }

    #[test]
    fn test_run_result_negative_is_error() {
        let result = run::run_result(-1);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), ErrorCode::Io);
    }

    #[test]
    fn test_run_result_large_code_is_error() {
        let result = run::run_result(255);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), ErrorCode::Io);
    }

    #[test]
    fn test_run_result_max_i32_is_error() {
        let result = run::run_result(i32::MAX);
        assert!(result.is_err());
    }

    // ── Stdin/Stdout stream creation ────────────────────────────────────

    #[test]
    fn test_stdin_stream_fd_is_zero() {
        let (stream, _future) = stdin::read_via_stream();
        assert_eq!(stream.fd, Some(0));
        assert!(stream.buffer.is_empty());
        assert_eq!(stream.cursor, 0);
    }

    #[test]
    fn test_stdin_future_resolves_ok() {
        let (_stream, future) = stdin::read_via_stream();
        let result = future.get();
        assert!(result.is_some());
        assert!(result.unwrap().is_ok());
    }

    #[test]
    fn test_stdout_write_empty_data() {
        let future = stdout::write_via_stream(b"");
        assert!(future.get().unwrap().is_ok());
    }

    #[test]
    fn test_stdout_write_large_data() {
        let data = alloc::vec![b'X'; 4096];
        let future = stdout::write_via_stream(&data);
        assert!(future.get().unwrap().is_ok());
    }

    #[test]
    fn test_stderr_write_empty_data() {
        let future = stderr::write_via_stream(b"");
        assert!(future.get().unwrap().is_ok());
    }

    #[test]
    fn test_stderr_write_binary_data() {
        let binary = [0x00, 0xFF, 0xFE, 0x01];
        let future = stderr::write_via_stream(&binary);
        assert!(future.get().unwrap().is_ok());
    }

    // ── Environment stability ───────────────────────────────────────────

    #[test]
    fn test_environment_returns_empty_consistently() {
        let env1 = environment::get_environment();
        let env2 = environment::get_environment();
        assert_eq!(env1, env2);
        assert!(env1.is_empty());
    }

    #[test]
    fn test_arguments_returns_consistent_program_name() {
        let args1 = environment::get_arguments();
        let args2 = environment::get_arguments();
        assert_eq!(args1, args2);
        assert_eq!(args1[0], "wasm");
    }

    #[test]
    fn test_initial_cwd_is_always_root() {
        let cwd1 = environment::get_initial_cwd();
        let cwd2 = environment::get_initial_cwd();
        assert_eq!(cwd1, cwd2);
        assert_eq!(cwd1.unwrap(), "/");
    }
}
