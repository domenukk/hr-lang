//! Embedded HR-Script Lexer, Parser, and Evaluator (`hr::lex`, `hr::parse`, `hr::interpret`).
//!
//! Provides real tokenization, structural AST construction, and expression/statement
//! evaluation for compiled HR-Lang binaries without cyclic crate dependencies.

use std::os::raw::c_char;

use rustc_hash::FxHashMap;

use crate::{from_c_str, to_c_string, HrResult};

const TOKEN_STREAM_HEADER: &str = "HR_TOKENS[v1]";
const AST_STREAM_HEADER: &str = "HR_AST[v1]";

#[derive(Debug, Clone, PartialEq, Eq)]
enum ScriptToken {
    Ident(String),
    Int(i64),
    Str(String),
    Sym(String),
}

fn tokenize_script(src: &str) -> Result<Vec<ScriptToken>, String> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut out = Vec::new();

    while i < len {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if src[i..].starts_with("~//~") {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if src[i..].starts_with("~/~") {
            i += 3;
            let Some(end_rel) = src[i..].find("~\\~") else {
                return Err("Unclosed block comment '~/~'".to_string());
            };
            i += end_rel + 3;
            continue;
        }
        if src[i..].starts_with("{{{") {
            i += 3;
            let Some(end_rel) = src[i..].find("}}}") else {
                return Err("Unclosed triple-brace string literal '{{{'".to_string());
            };
            out.push(ScriptToken::Str(src[i..i + end_rel].to_string()));
            i += end_rel + 3;
            continue;
        }
        if src[i..].starts_with("{{") {
            i += 2;
            let Some(end_rel) = src[i..].find("}}") else {
                return Err("Unclosed string literal '{{'".to_string());
            };
            out.push(ScriptToken::Str(src[i..i + end_rel].to_string()));
            i += end_rel + 2;
            continue;
        }

        let multi_ops = [
            "{uwu}", "{owo}", "~~~>", ">_<", "<--", "+_+", "-_-", "*_*", "/_/", "%_%", "^_^",
            "o_o", "&&>", "||>", "</3", "~>", "<3", "//", "|>", "=>", "xD",
        ];
        if let Some(op) = multi_ops.iter().find(|op| src[i..].starts_with(**op)) {
            out.push(ScriptToken::Sym((*op).to_string()));
            i += op.len();
            continue;
        }

        if bytes[i].is_ascii_digit()
            || (bytes[i] == b'-' && i + 1 < len && bytes[i + 1].is_ascii_digit())
        {
            let start = i;
            if bytes[i] == b'-' {
                i += 1;
            }
            while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                i += 1;
            }
            let raw = src[start..i].replace('_', "");
            let val = raw
                .parse::<i64>()
                .map_err(|err| format!("Invalid integer literal '{raw}': {err}"))?;
            out.push(ScriptToken::Int(val));
            continue;
        }

        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' || bytes[i] == b'$' {
            let start = i;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'$' | b'-'))
            {
                i += 1;
            }
            out.push(ScriptToken::Ident(src[start..i].to_string()));
            continue;
        }

        let ch = src[i..].chars().next().unwrap();
        out.push(ScriptToken::Sym(ch.to_string()));
        i += ch.len_utf8();
    }

    Ok(out)
}

fn escape_script_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

fn unescape_script_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn encode_tokens(tokens: &[ScriptToken]) -> String {
    let mut out = String::from(TOKEN_STREAM_HEADER);
    for tok in tokens {
        out.push('\n');
        match tok {
            ScriptToken::Ident(s) => {
                out.push_str("IDENT\t");
                out.push_str(s);
            }
            ScriptToken::Int(n) => {
                out.push_str("INT\t");
                out.push_str(&n.to_string());
            }
            ScriptToken::Str(s) => {
                out.push_str("STR\t");
                out.push_str(&escape_script_str(s));
            }
            ScriptToken::Sym(s) => {
                out.push_str("SYM\t");
                out.push_str(s);
            }
        }
    }
    out
}

fn decode_or_lex_tokens(input: &str) -> Result<Vec<ScriptToken>, String> {
    if let Some(rest) = input.strip_prefix(TOKEN_STREAM_HEADER) {
        let mut out = Vec::new();
        for line in rest.lines() {
            if line.is_empty() {
                continue;
            }
            let (kind, payload) = line
                .split_once('\t')
                .ok_or_else(|| format!("Malformed token line: {line}"))?;
            match kind {
                "IDENT" => out.push(ScriptToken::Ident(payload.to_string())),
                "INT" => {
                    let n = payload
                        .parse::<i64>()
                        .map_err(|err| format!("Malformed INT token '{payload}': {err}"))?;
                    out.push(ScriptToken::Int(n));
                }
                "STR" => {
                    out.push(ScriptToken::Str(unescape_script_str(payload)));
                }
                "SYM" => out.push(ScriptToken::Sym(payload.to_string())),
                _ => return Err(format!("Unknown token kind '{kind}'")),
            }
        }
        Ok(out)
    } else {
        tokenize_script(input)
    }
}

fn parse_tokens_to_ast(tokens: &[ScriptToken]) -> Result<String, String> {
    let mut block_depth = 0i32;
    for tok in tokens {
        if let ScriptToken::Sym(s) = tok {
            if s == "{uwu}" {
                block_depth += 1;
            } else if s == "{owo}" {
                block_depth -= 1;
                if block_depth < 0 {
                    return Err("Unexpected '{owo}' without matching '{uwu}'".to_string());
                }
            }
        }
    }
    if block_depth != 0 {
        return Err(format!("Unclosed '{{uwu}}' block (depth {block_depth})"));
    }

    let mut ast = String::from(AST_STREAM_HEADER);
    let mut stmt_tokens: Vec<&ScriptToken> = Vec::new();
    for tok in tokens {
        match tok {
            ScriptToken::Sym(s) if s == ">_<" => {
                if !stmt_tokens.is_empty() {
                    ast.push_str("\nSTMT\t");
                    ast.push_str(&serialize_stmt_tokens(&stmt_tokens));
                    stmt_tokens.clear();
                }
            }
            ScriptToken::Sym(s) if s == "{uwu}" || s == "{owo}" => {
                if !stmt_tokens.is_empty() {
                    ast.push_str("\nHEAD\t");
                    ast.push_str(&serialize_stmt_tokens(&stmt_tokens));
                    stmt_tokens.clear();
                }
                ast.push_str(if s == "{uwu}" {
                    "\nBLOCK_OPEN"
                } else {
                    "\nBLOCK_CLOSE"
                });
            }
            _ => stmt_tokens.push(tok),
        }
    }
    if !stmt_tokens.is_empty() {
        return Err("Missing statement terminator '>_<'".to_string());
    }
    Ok(ast)
}

fn serialize_stmt_tokens(toks: &[&ScriptToken]) -> String {
    toks.iter()
        .map(|t| match t {
            ScriptToken::Ident(s) => format!("I:{s}"),
            ScriptToken::Int(n) => format!("N:{n}"),
            ScriptToken::Str(s) => format!("S:{}", escape_script_str(s)),
            ScriptToken::Sym(s) => format!("O:{s}"),
        })
        .collect::<Vec<_>>()
        .join("\t")
}

fn deserialize_stmt_tokens(line: &str) -> Result<Vec<ScriptToken>, String> {
    if line.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for part in line.split('\t') {
        let (tag, rest) = part
            .split_once(':')
            .ok_or_else(|| format!("Malformed AST atom '{part}'"))?;
        match tag {
            "I" => out.push(ScriptToken::Ident(rest.to_string())),
            "N" => {
                let n = rest
                    .parse::<i64>()
                    .map_err(|err| format!("Invalid AST integer '{rest}': {err}"))?;
                out.push(ScriptToken::Int(n));
            }
            "S" => out.push(ScriptToken::Str(unescape_script_str(rest))),
            "O" => out.push(ScriptToken::Sym(rest.to_string())),
            _ => return Err(format!("Unknown AST atom tag '{tag}'")),
        }
    }
    Ok(out)
}

#[derive(Clone, Debug)]
enum ScriptVal {
    Int(i64),
    Str(String),
}

impl ScriptVal {
    fn as_text(&self) -> String {
        match self {
            Self::Int(n) => n.to_string(),
            Self::Str(s) => s.clone(),
        }
    }
}

fn eval_expr_tokens(
    toks: &[ScriptToken],
    vars: &FxHashMap<String, ScriptVal>,
) -> Result<ScriptVal, String> {
    if toks.is_empty() {
        return Ok(ScriptVal::Str(String::new()));
    }
    let mut pos = 0usize;
    let mut acc = eval_atom(toks, &mut pos, vars)?;
    while pos < toks.len() {
        let ScriptToken::Sym(op) = &toks[pos] else {
            pos += 1;
            continue;
        };
        if op == "//" {
            pos += 1;
            continue;
        }
        pos += 1;
        if op == "~~~>" {
            if pos < toks.len() {
                pos += 1;
            }
            acc = ScriptVal::Str(acc.as_text());
            continue;
        }
        let rhs = eval_atom(toks, &mut pos, vars)?;
        acc = match (op.as_str(), acc, rhs) {
            ("+_+", ScriptVal::Int(a), ScriptVal::Int(b)) => ScriptVal::Int(a.wrapping_add(b)),
            ("-_-", ScriptVal::Int(a), ScriptVal::Int(b)) => ScriptVal::Int(a.wrapping_sub(b)),
            ("*_*", ScriptVal::Int(a), ScriptVal::Int(b)) => ScriptVal::Int(a.wrapping_mul(b)),
            ("/_/", ScriptVal::Int(a), ScriptVal::Int(b)) => {
                if b == 0 {
                    return Err("Division by zero in HR-script".to_string());
                }
                ScriptVal::Int(a.wrapping_div(b))
            }
            ("%_%", ScriptVal::Int(a), ScriptVal::Int(b)) => {
                if b == 0 {
                    return Err("Modulo by zero in HR-script".to_string());
                }
                ScriptVal::Int(a.wrapping_rem(b))
            }
            ("o_o", a, b) => ScriptVal::Str(format!("{}{}", a.as_text(), b.as_text())),
            (other, _, _) => return Err(format!("Unsupported HR-script operator '{other}'")),
        };
    }
    Ok(acc)
}

fn eval_atom(
    toks: &[ScriptToken],
    pos: &mut usize,
    vars: &FxHashMap<String, ScriptVal>,
) -> Result<ScriptVal, String> {
    let Some(tok) = toks.get(*pos) else {
        return Err("Unexpected end of expression in HR-script".to_string());
    };
    *pos += 1;
    match tok {
        ScriptToken::Int(n) => Ok(ScriptVal::Int(*n)),
        ScriptToken::Str(s) => Ok(ScriptVal::Str(s.clone())),
        ScriptToken::Ident(name) => match name.as_str() {
            "love" => Ok(ScriptVal::Str("love".to_string())),
            "nah" => Ok(ScriptVal::Str("nah".to_string())),
            _ => vars
                .get(name)
                .cloned()
                .ok_or_else(|| format!("Undefined variable '{name}' in HR-script")),
        },
        ScriptToken::Sym(s) => Err(format!("Unexpected symbol '{s}' in expression")),
    }
}

fn interpret_ast(input: &str) -> Result<String, String> {
    let ast_text = if input.starts_with(AST_STREAM_HEADER) {
        input.to_string()
    } else {
        let toks = decode_or_lex_tokens(input)?;
        parse_tokens_to_ast(&toks)?
    };

    let mut vars: FxHashMap<String, ScriptVal> = FxHashMap::default();
    let mut output_lines: Vec<String> = Vec::new();
    let mut last_val: Option<ScriptVal> = None;

    for line in ast_text.lines().skip(1) {
        let Some((kind, payload)) = line.split_once('\t') else {
            continue;
        };
        if kind != "STMT" {
            continue;
        }
        let toks = deserialize_stmt_tokens(payload)?;
        if toks.is_empty() {
            continue;
        }
        if let ScriptToken::Ident(kw) = &toks[0] {
            if kw == "ngl" || kw == "cope" {
                let v = eval_expr_tokens(&toks[1..], &vars)?;
                output_lines.push(v.as_text());
                continue;
            }
            if kw == "cooked" {
                let v = eval_expr_tokens(&toks[1..], &vars)?;
                last_val = Some(v);
                continue;
            }
        }
        if let Some(assign_idx) = toks
            .iter()
            .position(|t| matches!(t, ScriptToken::Sym(s) if s == "~>"))
        {
            if assign_idx >= 1 {
                if let ScriptToken::Ident(var_name) = &toks[assign_idx - 1] {
                    let v = eval_expr_tokens(&toks[assign_idx + 1..], &vars)?;
                    vars.insert(var_name.clone(), v.clone());
                    last_val = Some(v);
                    continue;
                }
            }
        }
        last_val = Some(eval_expr_tokens(&toks, &vars)?);
    }

    if !output_lines.is_empty() {
        Ok(output_lines.join("\n"))
    } else if let Some(v) = last_val {
        Ok(v.as_text())
    } else {
        Ok(String::new())
    }
}

/// Safe Rust entry point for `hr::lex` returning `HR_TOKENS[v1]` or an error message.
pub fn script_lex(src: &str) -> Result<String, String> {
    tokenize_script(src).map(|tokens| encode_tokens(&tokens))
}

/// Safe Rust entry point for `hr::parse` returning `HR_AST[v1]` or an error message.
pub fn script_parse(input: &str) -> Result<String, String> {
    decode_or_lex_tokens(input).and_then(|t| parse_tokens_to_ast(&t))
}

/// Safe Rust entry point for `hr::interpret` returning script output/value text or an error message.
pub fn script_interpret(input: &str) -> Result<String, String> {
    interpret_ast(input)
}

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

/// Safe Rust entry point for `hr::mandatory_fun`.
pub fn script_mandatory_fun() -> String {
    let secs = match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_secs(),
        Err(err) => {
            eprintln!("[HR-Runtime] mandatory_fun clock error: {err}");
            0
        }
    };
    let idx = (secs / 10) as usize % MANDATORY_FUN_QUOTES.len();
    MANDATORY_FUN_QUOTES[idx].to_string()
}

/// Safe Rust entry point for `hr::performance_review` on `i64`.
pub fn script_performance_review_int(n: i64) -> String {
    let rating = match n {
        i64::MIN..=-1 => {
            "CRITICAL: Negative performance detected. Employee is actively making things worse."
        }
        0 => {
            "UNSATISFACTORY: Employee output is literally zero. Recommending a Performance Improvement Plan."
        }
        1..=10 => {
            "NEEDS IMPROVEMENT: Showing minimal effort. Like bringing a spoon to a sword fight."
        }
        11..=50 => "MEETS EXPECTATIONS: Adequate. The human equivalent of a placeholder variable.",
        51..=90 => {
            "EXCEEDS EXPECTATIONS: Impressive! HR is suspicious. Please submit to a code review."
        }
        91..=100 => {
            "OUTSTANDING: Perfect score! You're either a genius or the test was too easy. Scheduling audit."
        }
        _ => {
            "OFF THE CHARTS: This value exceeds our performance tracking system. Filing a bug report against reality."
        }
    };
    format!("📊 Performance Review for value {n}: {rating}")
}

/// Safe Rust entry point for `hr::performance_review` on `f64`.
pub fn script_performance_review_float(f: f64) -> String {
    if f.is_nan() {
        "📊 Performance Review: NaN — Not a Number, Not an Employee. Your existence is undefined."
            .to_string()
    } else if f.is_infinite() {
        "📊 Performance Review: Infinite value detected. Nobody is THAT productive. Scheduling timesheet audit."
            .to_string()
    } else {
        let pct = (f * 100.0) as i64;
        format!(
            "📊 Performance Review: {f} ({pct}% effort). HR rates this as 'technically present'."
        )
    }
}

/// Safe Rust entry point for `hr::performance_review` on `bool`.
pub fn script_performance_review_bool(b: bool) -> String {
    if b {
        "📊 Performance Review: 'love' (true). Employee is a yes-person. Promotion potential: high. Innovation potential: zero.".to_string()
    } else {
        "📊 Performance Review: 'nah' (false). Employee has the team spirit of a disconnected VPN. Recommend mandatory fun.".to_string()
    }
}

/// Safe Rust entry point for `hr::performance_review` on `&str`.
pub fn script_performance_review_str(s: &str) -> String {
    let word_count = s.split_whitespace().count();
    match word_count {
        0 => "📊 Performance Review: Empty string. Much like this employee's contribution to the sprint.".to_string(),
        1 => format!("📊 Performance Review: Single word '{s}'. Brevity is the soul of wit, but this is the soul of a Slack message."),
        _ => format!("📊 Performance Review: {word_count}-word string. Length does not equal quality — see also: most standups."),
    }
}

/// Safe Rust entry point for `hr::complaint`.
pub fn script_complaint(msg: &str) -> String {
    let case_num: u32 = msg
        .bytes()
        .fold(42u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32))
        % 90000
        + 10000;
    format!(
        "📋 HR Complaint #{case_num} filed: \"{msg}\". Your case will be reviewed in 4-6 business centuries."
    )
}

#[no_mangle]
pub extern "C" fn hr_hr_mandatory_fun() -> *mut c_char {
    to_c_string(&script_mandatory_fun())
}

#[no_mangle]
pub extern "C" fn hr_hr_performance_review_int(n: i64) -> *mut c_char {
    to_c_string(&script_performance_review_int(n))
}

#[no_mangle]
pub extern "C" fn hr_hr_performance_review_float(f: f64) -> *mut c_char {
    to_c_string(&script_performance_review_float(f))
}

#[no_mangle]
pub extern "C" fn hr_hr_performance_review_bool(b: i64) -> *mut c_char {
    to_c_string(&script_performance_review_bool(b != 0))
}

/// Format an HR performance review for a C string.
///
/// # Safety
/// `s` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_hr_performance_review_str(s: *const c_char) -> *mut c_char {
    let text = unsafe { from_c_str(s) };
    to_c_string(&script_performance_review_str(text))
}

/// Format an HR complaint string with deterministic case number.
///
/// # Safety
/// `msg` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_hr_complaint(msg: *const c_char) -> *mut c_char {
    let text = unsafe { from_c_str(msg) };
    to_c_string(&script_complaint(text))
}

/// Tokenize HR source code, returning a structured `HR_TOKENS[v1]` stream in `HrResult`.
///
/// # Safety
/// `code` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_hr_lex(code: *const c_char) -> HrResult {
    if code.is_null() {
        return HrResult::err("hr::lex received null source pointer");
    }
    let src = unsafe { from_c_str(code) };
    match script_lex(src) {
        Ok(encoded) => HrResult::ok_str(to_c_string(&encoded)),
        Err(msg) => HrResult::err(&msg),
    }
}

/// Parse a token stream (or raw HR source) into an `HR_AST[v1]` program in `HrResult`.
///
/// # Safety
/// `tokens` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_hr_parse(tokens: *const c_char) -> HrResult {
    if tokens.is_null() {
        return HrResult::err("hr::parse received null input pointer");
    }
    let input = unsafe { from_c_str(tokens) };
    match script_parse(input) {
        Ok(ast) => HrResult::ok_str(to_c_string(&ast)),
        Err(msg) => HrResult::err(&msg),
    }
}

/// Interpret an `HR_AST[v1]` program (or raw HR source), returning output or final value.
///
/// # Safety
/// `ast` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_hr_interpret(ast: *const c_char) -> HrResult {
    if ast.is_null() {
        return HrResult::err("hr::interpret received null AST pointer");
    }
    let input = unsafe { from_c_str(ast) };
    match script_interpret(input) {
        Ok(out) => HrResult::ok_str(to_c_string(&out)),
        Err(msg) => HrResult::err(&msg),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::{CStr, CString};

    use super::*;

    #[test]
    fn test_script_ops_lex_parse_interpret_roundtrip_and_errors() {
        let src =
            CString::new("jk x ~> 20 +_+ 22 >_< ngl {{answer=}} o_o (x ~~~> $_$) >_<").unwrap();
        // Also test direct arithmetic + string concat
        let src2 = CString::new("jk x ~> 20 +_+ 22 >_< ngl {{hello }} o_o {{world}} >_<").unwrap();
        let lexed = unsafe { hr_hr_lex(src2.as_ptr()) };
        assert_eq!(lexed.tag, 2);
        let parsed = unsafe { hr_hr_parse(lexed.payload as usize as *const c_char) };
        assert_eq!(parsed.tag, 2);
        let evaled = unsafe { hr_hr_interpret(parsed.payload as usize as *const c_char) };
        assert_eq!(evaled.tag, 2);
        let out_str = unsafe { CStr::from_ptr(evaled.payload as usize as *const c_char) }
            .to_str()
            .unwrap();
        assert_eq!(out_str, "hello world");

        // Unclosed string literal must fail loudly
        let bad = CString::new("ngl {{unclosed >_<").unwrap();
        let bad_lex = unsafe { hr_hr_lex(bad.as_ptr()) };
        assert_eq!(bad_lex.tag, 0);
        let lexed_src = unsafe { hr_hr_lex(src.as_ptr()) };
        assert_eq!(lexed_src.tag, 2);
        unsafe { crate::hr_str_free(lexed_src.payload as usize as *mut c_char) };
    }

    #[test]
    fn test_script_ops_escape_unescape_ordering() {
        // Literal `\n` (backslash followed by `n`) must not turn into `\<newline>`.
        assert_eq!(unescape_script_str(&escape_script_str(r"\n")), r"\n");
        assert_eq!(
            unescape_script_str(&escape_script_str(r"\t\r\\n")),
            r"\t\r\\n"
        );
        assert_eq!(
            unescape_script_str(&escape_script_str("line1\nline2\r\t\\end")),
            "line1\nline2\r\t\\end"
        );
        // Full lex -> parse -> interpret roundtrip with literal `\n` and real tab/CR/LF.
        let src = "ngl {{\\n}} o_o {{\t\r\n\\\\}} >_<";
        let toks = script_lex(src).expect("lex");
        let ast = script_parse(&toks).expect("parse");
        let out = script_interpret(&ast).expect("interpret");
        assert_eq!(out, "\\n\t\r\n\\\\");
    }
}
