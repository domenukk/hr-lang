//! Process operations module — `extern "C"` wrappers for HR-Lang `process::*` functions.

use std::os::raw::c_char;

use crate::{from_c_str, to_c_string};

/// `process::exit(code)` — terminate the process with the given exit code.
#[no_mangle]
pub extern "C" fn hr_process_exit(code: i64) {
    std::process::exit(code as i32);
}

/// Split a single command line into direct `argv` tokens without invoking a shell.
///
/// Handles single/double quotes and backslash escapes while never evaluating
/// shell metacharacters (`;`, `|`, `&&`, `` ` ``, `$()`, redirections).
fn split_direct_argv(command: &str) -> Result<Vec<String>, &'static str> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut escaped = false;

    for ch in command.chars() {
        if escaped {
            current.push(ch);
            in_token = true;
            escaped = false;
            continue;
        }
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    current.push(ch);
                }
            }
            Some('"') => match ch {
                '"' => quote = None,
                '\\' => escaped = true,
                _ => current.push(ch),
            },
            Some(_) => unreachable!(),
            None => match ch {
                '\\' => {
                    escaped = true;
                    in_token = true;
                }
                '\'' | '"' => {
                    quote = Some(ch);
                    in_token = true;
                }
                c if c.is_whitespace() => {
                    if in_token {
                        tokens.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                }
                _ => {
                    current.push(ch);
                    in_token = true;
                }
            },
        }
    }
    if escaped || quote.is_some() {
        return Err("unterminated escape or quote in command");
    }
    if in_token {
        tokens.push(current);
    }
    Ok(tokens)
}

fn run_direct_command<I, S>(program: &str, args: I) -> *mut c_char
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    if program.is_empty() {
        return to_c_string("command failed: empty command");
    }
    match std::process::Command::new(program).args(args).output() {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            to_c_string(&stdout)
        }
        Err(e) => to_c_string(&format!("command failed: {e}")),
    }
}

/// `process::command(prog, args...)` — execute `prog` directly with explicit `argv` (no shell).
///
/// Returns the captured stdout as a heap-allocated C string (caller must free).
///
/// # Safety
/// `prog` must be null or point to a valid NUL-terminated C string. If `argc > 0`, `argv`
/// must point to `argc` contiguous `*const c_char` pointers, each null or NUL-terminated.
#[no_mangle]
pub unsafe extern "C" fn hr_process_command_argv(
    prog: *const c_char,
    argv: *const *const c_char,
    argc: usize,
) -> *mut c_char {
    let program = unsafe { from_c_str(prog) };
    let args: Vec<&str> = if argv.is_null() || argc == 0 {
        Vec::new()
    } else {
        let raw_args = unsafe { std::slice::from_raw_parts(argv, argc) };
        raw_args.iter().map(|&p| unsafe { from_c_str(p) }).collect()
    };
    run_direct_command(program, args)
}

/// `process::command(cmd)` — execute a program directly without spawning a shell (`sh -c`).
///
/// If `cmd` names an existing path directly (or has no whitespace), it is executed as `argv[0]`;
/// otherwise `cmd` is split into direct `argv` tokens without shell metacharacter evaluation.
/// Returns the stdout output as a heap-allocated string (caller must free).
///
/// # Safety
/// `cmd` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_process_command(cmd: *const c_char) -> *mut c_char {
    let command = unsafe { from_c_str(cmd) };
    if command.is_empty() {
        return to_c_string("command failed: empty command");
    }
    if (!command.chars().any(char::is_whitespace)
        && !command.chars().any(|c| matches!(c, '\'' | '"' | '\\')))
        || std::path::Path::new(command).is_file()
    {
        return run_direct_command(command, std::iter::empty::<&str>());
    }
    match split_direct_argv(command) {
        Ok(tokens) => match tokens.split_first() {
            Some((prog, rest)) => run_direct_command(prog, rest),
            None => to_c_string("command failed: empty command"),
        },
        Err(msg) => to_c_string(&format!("command failed: {msg}")),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;

    use super::*;

    #[test]
    fn test_process_command() {
        let cmd = CString::new("echo hello").unwrap();
        let result = unsafe { hr_process_command(cmd.as_ptr()) };
        let output = unsafe { from_c_str(result) };
        assert_eq!(output.trim(), "hello");
        unsafe { crate::hr_str_free(result) };
    }

    #[test]
    fn test_process_command_quoted_and_escaped_single_token() {
        let quoted = CString::new("\"echo\"").unwrap();
        let result = unsafe { hr_process_command(quoted.as_ptr()) };
        let output = unsafe { from_c_str(result) };
        assert_eq!(output, "\n");
        unsafe { crate::hr_str_free(result) };

        let unclosed = CString::new("'unterminated").unwrap();
        let err_res = unsafe { hr_process_command(unclosed.as_ptr()) };
        let err_out = unsafe { from_c_str(err_res) };
        assert!(
            err_out.starts_with("command failed:"),
            "expected quote parse error, got {err_out:?}"
        );
        unsafe { crate::hr_str_free(err_res) };
    }
}
