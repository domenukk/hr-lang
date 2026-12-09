use std::sync::{Arc, Mutex};
mod pipeline;
mod sync;

use crate::{
    error::{ErrorKind, HrError, HrResult},
    interpreter::value::Value,
    span::Span,
};

pub mod filing;
pub mod handles;
pub mod helpers;
mod http;
mod log;
mod net;
pub mod rust_bridge;

/// Calls a stdlib function by module and function name.
pub fn call_stdlib(module: &str, func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match module {
        "math" => call_math(func, args, span),
        "str" => call_str(func, args, span),
        "fax" => call_io(func, args, span),
        "time" => call_time(func, args, span),
        "process" => call_process(func, args, span),
        "fmt" => call_fmt(func, args, span),
        "net" => net::call_net(func, args, span),
        "http" => http::call_http(func, args, span),
        "log" => log::call_log(func, args, span),
        "thread" => call_thread(func, args, span),
        "sync" => sync::call_sync(func, args, span),
        "pipeline" => pipeline::call_pipeline(func, args, span),
        "hr" => call_hr(func, args, span),
        "rizz" => Err(vec![stdlib_err(
            "💥 rizz:: module calls are deprecated — use {{{ ---frontmatter--- }}} template literals or rizz' method calls instead! 📋",
            span,
        )]),
        "filing" => filing::call_filing(func, args, span),
        _ => Err(vec![stdlib_err(
            format!("💥 Unknown stdlib module '{module}'. 📚"),
            span,
        )]),
    }
}

// ── Math ────────────────────────────────────────────────────────

fn call_math(func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "abs" => {
            let v = require_arg(args, 0, span)?;
            match v {
                Value::Int(n) => Ok(Value::Int(n.wrapping_abs())),
                Value::Float(f) => Ok(Value::Float(f.abs())),
                _ => Err(vec![stdlib_err("💥 math::abs needs a number. 🧮", span)]),
            }
        }
        "min" => {
            let a = require_int_or_float(args, 0, span)?;
            let b = require_int_or_float(args, 1, span)?;
            match (a, b) {
                (Value::Int(x), Value::Int(y)) => Ok(Value::Int(x.min(y))),
                (Value::Float(x), Value::Float(y)) => Ok(Value::Float(x.min(y))),
                _ => Err(vec![stdlib_err(
                    "💥 math::min needs matching number types. 🧮",
                    span,
                )]),
            }
        }
        "max" => {
            let a = require_int_or_float(args, 0, span)?;
            let b = require_int_or_float(args, 1, span)?;
            match (a, b) {
                (Value::Int(x), Value::Int(y)) => Ok(Value::Int(x.max(y))),
                (Value::Float(x), Value::Float(y)) => Ok(Value::Float(x.max(y))),
                _ => Err(vec![stdlib_err(
                    "💥 math::max needs matching number types. 🧮",
                    span,
                )]),
            }
        }
        "sqrt" => {
            let v = require_arg(args, 0, span)?;
            match v {
                Value::Int(n) => Ok(Value::Float((*n as f64).sqrt())),
                Value::Float(f) => Ok(Value::Float(f.sqrt())),
                _ => Err(vec![stdlib_err("💥 math::sqrt needs a number. 🧮", span)]),
            }
        }
        "pow" => {
            let base = require_arg(args, 0, span)?;
            let exp = require_arg(args, 1, span)?;
            match (base, exp) {
                (Value::Int(b), Value::Int(e)) => {
                    if *e < 0 {
                        return Err(vec![stdlib_err(
                            "💥 math::pow can't raise integer to negative power. Use floats! 🧮",
                            span,
                        )]);
                    }
                    if *e > u32::MAX as i64 {
                        return Err(vec![stdlib_err(
                            "💥 math::pow exponent too large. Even HR has limits! 🧮",
                            span,
                        )]);
                    }
                    Ok(Value::Int(b.wrapping_pow(*e as u32)))
                }
                (Value::Float(b), Value::Float(e)) => Ok(Value::Float(b.powf(*e))),
                (Value::Int(b), Value::Float(e)) => Ok(Value::Float((*b as f64).powf(*e))),
                (Value::Float(b), Value::Int(e)) => Ok(Value::Float(b.powf(*e as f64))),
                _ => Err(vec![stdlib_err("💥 math::pow needs numbers. 🧮", span)]),
            }
        }
        "floor" => {
            let v = require_arg(args, 0, span)?;
            match v {
                Value::Float(f) => Ok(Value::Int(f.floor() as i64)),
                Value::Int(n) => Ok(Value::Int(*n)),
                _ => Err(vec![stdlib_err("💥 math::floor needs a number. 🧮", span)]),
            }
        }
        "ceil" => {
            let v = require_arg(args, 0, span)?;
            match v {
                Value::Float(f) => Ok(Value::Int(f.ceil() as i64)),
                Value::Int(n) => Ok(Value::Int(*n)),
                _ => Err(vec![stdlib_err("💥 math::ceil needs a number. 🧮", span)]),
            }
        }
        _ => Err(vec![stdlib_err(
            format!("💥 Unknown math function '{func}'. 🧮"),
            span,
        )]),
    }
}

// ── String ──────────────────────────────────────────────────────

fn call_str(func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "len" => {
            let s = require_str(args, 0, span)?;
            Ok(Value::Int(s.len() as i64))
        }
        "trim" => {
            let s = require_str(args, 0, span)?;
            Ok(Value::Str(s.trim().to_string()))
        }
        "split" => {
            let s = require_str(args, 0, span)?;
            let delim = require_str(args, 1, span)?;
            let parts: Vec<Value> = s
                .split(&*delim)
                .map(|p| Value::Str(p.to_string()))
                .collect();
            Ok(Value::Array(Arc::new(Mutex::new(parts))))
        }
        "contains" => {
            let s = require_str(args, 0, span)?;
            let sub = require_str(args, 1, span)?;
            Ok(Value::Bool(s.contains(&*sub)))
        }
        "replace" => {
            let s = require_str(args, 0, span)?;
            let from = require_str(args, 1, span)?;
            let to = require_str(args, 2, span)?;
            Ok(Value::Str(s.replace(&*from, &to)))
        }
        "to_upper" => {
            let s = require_str(args, 0, span)?;
            Ok(Value::Str(s.to_uppercase()))
        }
        "to_lower" => {
            let s = require_str(args, 0, span)?;
            Ok(Value::Str(s.to_lowercase()))
        }
        "slice" => {
            let s = require_str(args, 0, span)?;
            let start = match args.get(1) {
                Some(Value::Int(n)) => *n as usize,
                _ => {
                    return Err(vec![stdlib_err(
                        "💥 str::slice start index must be d-_-b. 🧮",
                        span,
                    )])
                }
            };
            let end = match args.get(2) {
                Some(Value::Int(n)) => *n as usize,
                _ => {
                    return Err(vec![stdlib_err(
                        "💥 str::slice end index must be d-_-b. 🧮",
                        span,
                    )])
                }
            };
            let char_count = s.chars().count();
            if start > char_count || end > char_count || start > end {
                return Err(vec![stdlib_err(
                    format!(
                        "💥 Slice indices out of bounds: 0..{} sliced with {}..{}",
                        char_count, start, end
                    ),
                    span,
                )]);
            }
            let sliced: String = s.chars().skip(start).take(end - start).collect();
            Ok(Value::Str(sliced))
        }
        _ => Err(vec![stdlib_err(
            format!("💥 Unknown str function '{func}'. 🧵"),
            span,
        )]),
    }
}

// ── I/O ─────────────────────────────────────────────────────────

fn call_io(func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "println" => {
            let val = require_arg(args, 0, span)?;
            // Write to real stdout — NOT the captured env output buffer.
            // This is io::println (real I/O), distinct from ngl (captured output).
            println!("{val}");
            Ok(Value::Void)
        }
        "eprintln" => {
            let val = require_arg(args, 0, span)?;
            // Write to real stderr — NOT the captured env output buffer.
            eprintln!("{val}");
            Ok(Value::Void)
        }
        "read_line" => {
            let mut input = String::new();
            std::io::stdin().read_line(&mut input).map_err(|e| {
                vec![HrError::new(
                    ErrorKind::Io,
                    format!("📁 Failed to read stdin: {e}"),
                    Some(span),
                )]
            })?;
            Ok(Value::Str(input.trim_end_matches('\n').to_string()))
        }
        "read_file" => {
            let path = require_str(args, 0, span)?;
            let content = std::fs::read_to_string(&*path).map_err(|e| {
                vec![HrError::new(
                    ErrorKind::Io,
                    format!("📁 Failed to read file '{path}': {e}"),
                    Some(span),
                )]
            })?;
            Ok(Value::Str(content))
        }
        "write_file" => {
            let path = require_str(args, 0, span)?;
            let content = require_str(args, 1, span)?;
            std::fs::write(&*path, &*content).map_err(|e| {
                vec![HrError::new(
                    ErrorKind::Io,
                    format!("📁 Failed to write file '{path}': {e}"),
                    Some(span),
                )]
            })?;
            Ok(Value::Void)
        }
        "file_exists" => {
            let path = require_str(args, 0, span)?;
            Ok(Value::Bool(std::path::Path::new(&*path).exists()))
        }
        "list_dir" => {
            let path = require_str(args, 0, span)?;
            let entries = std::fs::read_dir(&*path).map_err(|e| {
                vec![HrError::new(
                    ErrorKind::Io,
                    format!("📁 Failed to list dir '{path}': {e}"),
                    Some(span),
                )]
            })?;
            let mut names = Vec::new();
            for entry in entries {
                let entry = entry.map_err(|e| {
                    vec![HrError::new(
                        ErrorKind::Io,
                        format!("📁 Dir entry error: {e}"),
                        Some(span),
                    )]
                })?;
                names.push(Value::Str(entry.file_name().to_string_lossy().into_owned()));
            }
            Ok(Value::Array(Arc::new(Mutex::new(names))))
        }
        "create_dir" => {
            let path = require_str(args, 0, span)?;
            std::fs::create_dir_all(&*path).map_err(|e| {
                vec![HrError::new(
                    ErrorKind::Io,
                    format!("📁 Failed to create dir '{path}': {e}"),
                    Some(span),
                )]
            })?;
            Ok(Value::Void)
        }
        "remove_file" => {
            let path = require_str(args, 0, span)?;
            std::fs::remove_file(&*path).map_err(|e| {
                vec![HrError::new(
                    ErrorKind::Io,
                    format!("📁 Failed to remove '{path}': {e}"),
                    Some(span),
                )]
            })?;
            Ok(Value::Void)
        }
        "env_var" => {
            let name = require_str(args, 0, span)?;
            match std::env::var(&*name) {
                Ok(val) => Ok(Value::Option(Some(Box::new(Value::Str(val))))),
                Err(std::env::VarError::NotPresent) => Ok(Value::Option(None)),
                Err(std::env::VarError::NotUnicode(raw)) => {
                    eprintln!("warning: env var '{name}' contains non-UTF-8 data: {raw:?}");
                    Ok(Value::Option(None))
                }
            }
        }
        "args" => {
            let a: Vec<Value> = std::env::args().map(Value::Str).collect();
            Ok(Value::Array(Arc::new(Mutex::new(a))))
        }
        "file_size" => {
            let path = require_str(args, 0, span)?;
            let meta = std::fs::metadata(&*path).map_err(|e| {
                vec![HrError::new(
                    ErrorKind::Io,
                    format!("📁 Failed to get metadata for '{path}': {e}"),
                    Some(span),
                )]
            })?;
            Ok(Value::Int(meta.len() as i64))
        }
        "mime_type" => {
            let path = require_str(args, 0, span)?;
            let mime = mime_from_extension(&path);
            Ok(Value::Str(mime.to_string()))
        }
        _ => Err(vec![stdlib_err(
            format!("💥 Unknown io function '{func}'. 📁"),
            span,
        )]),
    }
}

// ── Time ────────────────────────────────────────────────────────

fn call_time(func: &str, _args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "now" => {
            let duration = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| vec![stdlib_err(format!("💥 time::now failed: {e}"), span)])?;
            Ok(Value::Int(duration.as_millis() as i64))
        }
        "elapsed" => {
            // elapsed(start_ms) -> returns ms since start
            if let Some(Value::Int(start)) = _args.first() {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|e| vec![stdlib_err(format!("💥 time error: {e}"), span)])?;
                Ok(Value::Int(now.as_millis() as i64 - start))
            } else {
                Err(vec![stdlib_err(
                    "💥 time::elapsed needs a start timestamp. ⏱️",
                    span,
                )])
            }
        }
        _ => Err(vec![stdlib_err(
            format!("💥 Unknown time function '{func}'. ⏱️"),
            span,
        )]),
    }
}

// ── Process ─────────────────────────────────────────────────────

fn call_process(func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "exit" => {
            let code = match args.first() {
                Some(Value::Int(n)) => *n as i32,
                _ => 0,
            };
            std::process::exit(code);
        }
        "command" => {
            let cmd = require_str(args, 0, span)?;
            let cmd_args: Vec<String> = args.iter().skip(1).map(|a| format!("{a}")).collect();
            let output = std::process::Command::new(&*cmd)
                .args(&cmd_args)
                .output()
                .map_err(|e| {
                    vec![stdlib_err(
                        format!("💥 Failed to run command '{cmd}': {e}"),
                        span,
                    )]
                })?;
            Ok(Value::Str(
                String::from_utf8_lossy(&output.stdout).into_owned(),
            ))
        }
        _ => Err(vec![stdlib_err(
            format!("💥 Unknown process function '{func}'. ⚙️"),
            span,
        )]),
    }
}

// ── Format ──────────────────────────────────────────────────────

fn call_fmt(func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "format" => {
            if args.is_empty() {
                return Err(vec![stdlib_err(
                    "💥 fmt::format needs a template string. 📝",
                    span,
                )]);
            }
            let template = match &args[0] {
                Value::Str(s) => s.as_str(),
                _ => {
                    return Err(vec![stdlib_err(
                        "💥 fmt::format first arg must be $_$. 📝",
                        span,
                    )])
                }
            };
            if args.len() == 1 || !template.contains("{}") {
                return Ok(Value::Str(template.to_owned()));
            }
            // Single-pass `{}` substitution with pre-sized output buffer.
            use std::fmt::Write as _;
            let mut result =
                String::with_capacity(template.len().saturating_add((args.len() - 1) * 8));
            let mut rest = template;
            for arg in &args[1..] {
                let Some(pos) = rest.find("{}") else {
                    break;
                };
                result.push_str(&rest[..pos]);
                match arg {
                    Value::Str(s) => result.push_str(s),
                    other => {
                        if let Err(err) = write!(result, "{other}") {
                            unreachable!("formatting into String cannot fail: {err}");
                        }
                    }
                }
                rest = &rest[pos + 2..];
            }
            result.push_str(rest);
            Ok(Value::Str(result))
        }
        _ => Err(vec![stdlib_err(
            format!("💥 Unknown fmt function '{func}'. 📝"),
            span,
        )]),
    }
}

// ── Helpers ─────────────────────────────────────────────────────

fn require_arg(args: &[Value], idx: usize, span: Span) -> HrResult<&Value> {
    args.get(idx).ok_or_else(|| {
        vec![stdlib_err(
            format!("💥 Missing argument at position {idx}. 🎯"),
            span,
        )]
    })
}

fn require_int_or_float(args: &[Value], idx: usize, span: Span) -> HrResult<Value> {
    let v = require_arg(args, idx, span)?;
    match v {
        Value::Int(_) | Value::Float(_) => Ok(v.clone()),
        _ => Err(vec![stdlib_err(
            format!("💥 Expected number at position {idx}. 🧮"),
            span,
        )]),
    }
}

fn require_str(args: &[Value], idx: usize, span: Span) -> HrResult<String> {
    let v = require_arg(args, idx, span)?;
    match v {
        Value::Str(s) => Ok(s.clone()),
        _ => Err(vec![stdlib_err(
            format!("💥 Expected $_$ at position {idx}. 🧵"),
            span,
        )]),
    }
}

fn stdlib_err(msg: impl Into<String>, span: Span) -> HrError {
    HrError::new(ErrorKind::Runtime, msg, Some(span))
}

// ── Thread ──────────────────────────────────────────────────────

fn call_thread(func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "sleep" => {
            let ms = match args.first() {
                Some(Value::Int(n)) => *n,
                _ => {
                    return Err(vec![stdlib_err(
                        "💥 thread::sleep needs milliseconds (d-_-b). 💤",
                        span,
                    )])
                }
            };
            if ms < 0 {
                return Err(vec![stdlib_err(
                    "💥 thread::sleep can't sleep for negative time. Time travel isn't supported! ⏰",
                    span,
                )]);
            }
            std::thread::sleep(std::time::Duration::from_millis(ms as u64));
            Ok(Value::Void)
        }
        _ => Err(vec![stdlib_err(
            format!("💥 Unknown thread function '{func}'. 🧵"),
            span,
        )]),
    }
}

fn mime_from_extension(path: &str) -> &'static str {
    hr_runtime::io_ops::mime_type_str(path)
}

// ── HR Module ───────────────────────────────────────────────────

/// Motivational quotes for `hr::mandatory_fun()`.
const MANDATORY_FUN_QUOTES: &[&str] = &[
    "Remember: there's no 'I' in 'team', but there are five in 'individual accountability'.",
    "Synergy is just friendship with KPIs. 📊",
    "Your code doesn't have bugs — it has 'undocumented features awaiting stakeholder alignment'.",
    "Let's circle back, take this offline, and regroup after we've aligned on our core competencies.",
    "Every line of code you write is a gift to the next developer. Make it a regift they'll want to return.",
    "Failure is not an option — it's a quarterly deliverable. 📈",
    "Think outside the box, but make sure to file a change request first.",
    "Your potential is unlimited! (Subject to annual budget approval.)",
    "We're all on the same page. Unfortunately, that page is on fire. 🔥",
    "Innovation is just a fancy word for 'breaking things the boss hasn't noticed yet'.",
    "Teamwork makes the dream work! The dream is to leave by 5pm.",
    "Your code review feedback has been noted and will be addressed in Q7.",
];

/// Deterministic quote selection based on current time-of-day bucket.
/// We avoid `rand` to keep dependencies minimal but still provide variety.
fn select_quote_index(quote_count: usize) -> usize {
    let duration = match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d,
        Err(err) => {
            eprintln!("warning: system clock precedes UNIX_EPOCH: {err}");
            std::time::Duration::ZERO
        }
    };
    // Change quote roughly every 10 seconds
    (duration.as_secs() / 10) as usize % quote_count
}

/// Performance review feedback for `hr::performance_review(value)`.
fn generate_performance_review(val: &Value) -> String {
    match val {
        Value::Int(n) => {
            let rating = match *n {
                i64::MIN..=-1 => "CRITICAL: Negative performance detected. Employee is actively making things worse.",
                0 => "UNSATISFACTORY: Employee output is literally zero. Recommending a Performance Improvement Plan.",
                1..=10 => "NEEDS IMPROVEMENT: Showing minimal effort. Like bringing a spoon to a sword fight.",
                11..=50 => "MEETS EXPECTATIONS: Adequate. The human equivalent of a placeholder variable.",
                51..=90 => "EXCEEDS EXPECTATIONS: Impressive! HR is suspicious. Please submit to a code review.",
                91..=100 => "OUTSTANDING: Perfect score! You're either a genius or the test was too easy. Scheduling audit.",
                _ => "OFF THE CHARTS: This value exceeds our performance tracking system. Filing a bug report against reality.",
            };
            format!("📊 Performance Review for value {n}: {rating}")
        }
        Value::Float(f) => {
            if f.is_nan() {
                "📊 Performance Review: NaN — Not a Number, Not an Employee. Your existence is undefined.".to_string()
            } else if f.is_infinite() {
                "📊 Performance Review: Infinite value detected. Nobody is THAT productive. Scheduling timesheet audit.".to_string()
            } else {
                let pct = (f * 100.0) as i64;
                format!("📊 Performance Review: {f} ({pct}% effort). HR rates this as 'technically present'.")
            }
        }
        Value::Bool(b) => {
            if *b {
                "📊 Performance Review: 'love' (true). Employee is a yes-person. Promotion potential: high. Innovation potential: zero.".to_string()
            } else {
                "📊 Performance Review: 'nah' (false). Employee has the team spirit of a disconnected VPN. Recommend mandatory fun.".to_string()
            }
        }
        Value::Str(s) => {
            let word_count = s.split_whitespace().count();
            match word_count {
                0 => "📊 Performance Review: Empty string. Much like this employee's contribution to the sprint.".to_string(),
                1 => format!("📊 Performance Review: Single word '{s}'. Brevity is the soul of wit, but this is the soul of a Slack message."),
                _ => format!("📊 Performance Review: {word_count}-word string. Length does not equal quality — see also: most standups."),
            }
        }
        Value::Void => {
            "📊 Performance Review: Void. Employee exists in a quantum state of doing nothing. Schrodinger's worker.".to_string()
        }
        Value::Array(arr) => {
            let len = arr.lock().unwrap().len();
            format!("📊 Performance Review: Array of {len} items. That's {len} more things than most people accomplish before noon.")
        }
        other => {
            format!("📊 Performance Review for {}: Type '{}' detected. HR doesn't have a review template for this. Improvising.", other, other.type_name())
        }
    }
}

fn call_hr(func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "lex" => {
            let src = require_str(args, 0, span)?;
            Ok(match hr_runtime::script_lex(&src) {
                Ok(tokens) => Value::Result(Ok(Box::new(Value::Str(tokens)))),
                Err(err) => Value::Result(Err(Box::new(Value::Str(err)))),
            })
        }
        "parse" => {
            let input = require_str(args, 0, span)?;
            Ok(match hr_runtime::script_parse(&input) {
                Ok(ast) => Value::Result(Ok(Box::new(Value::Str(ast)))),
                Err(err) => Value::Result(Err(Box::new(Value::Str(err)))),
            })
        }
        "interpret" => {
            let input = require_str(args, 0, span)?;
            Ok(match hr_runtime::script_interpret(&input) {
                Ok(out) => Value::Result(Ok(Box::new(Value::Str(out)))),
                Err(err) => Value::Result(Err(Box::new(Value::Str(err)))),
            })
        }
        "mandatory_fun" => {
            let idx = select_quote_index(MANDATORY_FUN_QUOTES.len());
            Ok(Value::Str(MANDATORY_FUN_QUOTES[idx].to_string()))
        }
        "performance_review" => {
            let val = require_arg(args, 0, span)?;
            Ok(Value::Str(generate_performance_review(val)))
        }
        "complaint" => {
            let msg = require_str(args, 0, span)?;
            // Generate a deterministic case number from the message
            let case_num: u32 = msg
                .bytes()
                .fold(42u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32))
                % 90000
                + 10000;
            Ok(Value::Str(format!("📋 HR Complaint #{case_num} filed: \"{msg}\". Your case will be reviewed in 4-6 business centuries.")))
        }
        _ => Err(vec![stdlib_err(
            format!("💥 Unknown hr function '{func}'. Have you tried submitting a ticket? 🎫"),
            span,
        )]),
    }
}
