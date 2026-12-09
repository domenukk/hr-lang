//! Built-in `$_$` string and `HashMap` method evaluation matching `runtime/src/str_ops.rs` identically.

use std::sync::{Arc, Mutex};

use rustc_hash::FxHashMap;

use super::{expect_int, expect_str_val, runtime_err_eval};
use crate::{
    interpreter::{value::Value, EvalResult},
    span::Span,
};

/// Maximum bytes allocated by a single string `repeat` / `pad_start` / `pad_end` call (64 MiB),
/// matching `runtime/src/str_ops.rs::MAX_RUNTIME_STR_BYTES`.
const MAX_INTERP_STR_BYTES: usize = 64 * 1024 * 1024;

fn slice_str_chars(s: &str, start: i64, end: i64) -> String {
    if end <= 0 {
        return String::new();
    }
    let st_clamped = start.max(0);
    if end <= st_clamped {
        return String::new();
    }
    let sat_usize = |v: i64| match usize::try_from(v) {
        Ok(n) => n,
        Err(_overflow) => usize::MAX,
    };
    if s.is_ascii() {
        let st = sat_usize(st_clamped).min(s.len());
        let en = sat_usize(end.max(st_clamped)).clamp(st, s.len());
        return s[st..en].to_string();
    }
    let st_idx = sat_usize(st_clamped);
    let en_idx = sat_usize(end.max(st_clamped));
    let mut byte_start = s.len();
    let mut byte_end = s.len();
    for (char_pos, (byte_pos, _)) in s.char_indices().enumerate() {
        if char_pos == st_idx {
            byte_start = byte_pos;
        }
        if char_pos == en_idx {
            byte_end = byte_pos;
            break;
        }
    }
    s[byte_start..byte_end.max(byte_start)].to_string()
}

fn repeat_str_bounded(s: &str, count: i64) -> String {
    if count <= 0 || s.is_empty() {
        return String::new();
    }
    let Ok(cnt) = usize::try_from(count) else {
        return String::new();
    };
    let Some(total) = s.len().checked_mul(cnt) else {
        return String::new();
    };
    if total > MAX_INTERP_STR_BYTES {
        return String::new();
    }
    s.repeat(cnt)
}

fn pad_str_chars(s: &str, width: i64, pad: &str, pad_left: bool) -> String {
    let cur_len = if s.is_ascii() {
        s.len() as i64
    } else {
        s.chars().count() as i64
    };
    if cur_len >= width {
        return s.to_string();
    }
    let Some(diff) = width.checked_sub(cur_len) else {
        return String::new();
    };
    let Ok(pad_count) = usize::try_from(diff) else {
        return String::new();
    };
    const DEFAULT_PAD_CHAR: char = ' ';
    let pad_ch = match pad.chars().next() {
        Some(ch) => ch,
        None => DEFAULT_PAD_CHAR,
    };
    let Some(pad_bytes) = pad_count.checked_mul(pad_ch.len_utf8()) else {
        return String::new();
    };
    let Some(total_bytes) = s.len().checked_add(pad_bytes) else {
        return String::new();
    };
    if total_bytes > MAX_INTERP_STR_BYTES {
        return String::new();
    }
    let mut out = String::with_capacity(total_bytes);
    if !pad_left {
        out.push_str(s);
    }
    for _ in 0..pad_count {
        out.push(pad_ch);
    }
    if pad_left {
        out.push_str(s);
    }
    out
}

fn char_code_at_str(s: &str, idx: i64) -> i64 {
    if idx < 0 {
        return 0;
    }
    let Ok(target) = usize::try_from(idx) else {
        return 0;
    };
    if s.is_ascii() {
        return s.as_bytes().get(target).copied().map_or(0, i64::from);
    }
    s.chars().nth(target).map_or(0, |c| c as i64)
}

pub(crate) fn eval_string_method(s: &str, method: &str, args: &[Value], span: Span) -> EvalResult {
    match method {
        "len" => Ok(Value::Int(s.len() as i64)),
        "is_empty" => Ok(Value::Bool(s.is_empty())),
        "trim" => Ok(Value::Str(s.trim().to_string())),
        "trim_start" => Ok(Value::Str(s.trim_start().to_string())),
        "trim_end" => Ok(Value::Str(s.trim_end().to_string())),
        "to_upper" => Ok(Value::Str(s.to_uppercase())),
        "to_lower" => Ok(Value::Str(s.to_lowercase())),
        "contains" => {
            let sub = expect_str_val(args.first(), span)?;
            Ok(Value::Bool(s.contains(&sub)))
        }
        "starts_with" => {
            let prefix = expect_str_val(args.first(), span)?;
            Ok(Value::Bool(s.starts_with(&prefix)))
        }
        "ends_with" => {
            let suffix = expect_str_val(args.first(), span)?;
            Ok(Value::Bool(s.ends_with(&suffix)))
        }
        "split" => {
            let delim = expect_str_val(args.first(), span)?;
            let parts: Vec<Value> = s.split(&delim).map(|p| Value::Str(p.to_string())).collect();
            Ok(Value::Array(Arc::new(Mutex::new(parts))))
        }
        "replace" => {
            if args.len() < 2 {
                return Err(runtime_err_eval("💥 replace needs from and to. 🔄", span));
            }
            let from = expect_str_val(Some(&args[0]), span)?;
            let to = expect_str_val(Some(&args[1]), span)?;
            Ok(Value::Str(s.replace(&from, &to)))
        }
        "slice" => {
            if args.len() < 2 {
                return Err(runtime_err_eval("💥 slice needs start and end. ✂️", span));
            }
            let start = expect_int(&args[0], span)?;
            let end = expect_int(&args[1], span)?;
            Ok(Value::Str(slice_str_chars(s, start, end)))
        }
        "index_of" => {
            let needle = expect_str_val(args.first(), span)?;
            Ok(Value::Int(s.find(&needle).map_or(-1, |i| i as i64)))
        }
        "repeat" => {
            let arg = args
                .first()
                .ok_or_else(|| runtime_err_eval("💥 repeat needs a count. 🔁", span))?;
            let count = expect_int(arg, span)?;
            Ok(Value::Str(repeat_str_bounded(s, count)))
        }
        "reverse" => Ok(Value::Str(s.chars().rev().collect())),
        "pad_start" => {
            if args.len() < 2 {
                return Err(runtime_err_eval(
                    "💥 pad_start needs width and pad. 📏",
                    span,
                ));
            }
            let width = expect_int(&args[0], span)?;
            let pad = expect_str_val(Some(&args[1]), span)?;
            Ok(Value::Str(pad_str_chars(s, width, &pad, true)))
        }
        "pad_end" => {
            if args.len() < 2 {
                return Err(runtime_err_eval("💥 pad_end needs width and pad. 📏", span));
            }
            let width = expect_int(&args[0], span)?;
            let pad = expect_str_val(Some(&args[1]), span)?;
            Ok(Value::Str(pad_str_chars(s, width, &pad, false)))
        }
        "chars" => {
            let chars: Vec<Value> = s.chars().map(|c| Value::Str(c.to_string())).collect();
            Ok(Value::Array(Arc::new(Mutex::new(chars))))
        }
        "bytes" => {
            let bytes: Vec<Value> = s
                .bytes()
                .map(|b| Value::Str((b as char).to_string()))
                .collect();
            Ok(Value::Array(Arc::new(Mutex::new(bytes))))
        }
        "char_code_at" => {
            let arg = args
                .first()
                .ok_or_else(|| runtime_err_eval("💥 char_code_at needs an index. 🔤", span))?;
            let idx = expect_int(arg, span)?;
            Ok(Value::Int(char_code_at_str(s, idx)))
        }
        "parse" => match s.trim().parse::<i64>() {
            Ok(n) => Ok(Value::Int(n)),
            Err(_not_int) => Ok(Value::Int(0)),
        },
        _ => Err(runtime_err_eval(
            &format!("💥 Unknown string method '{method}'. 🔍"),
            span,
        )),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EvalMapKeyKind {
    Str,
    Int,
    Bool,
    Char,
}

type MapKindEntry = (
    std::sync::Weak<Mutex<FxHashMap<String, Value>>>,
    EvalMapKeyKind,
);

fn map_kind_table() -> &'static Mutex<FxHashMap<usize, MapKindEntry>> {
    static TABLE: std::sync::OnceLock<Mutex<FxHashMap<usize, MapKindEntry>>> =
        std::sync::OnceLock::new();
    TABLE.get_or_init(|| Mutex::new(FxHashMap::default()))
}

pub(crate) fn encode_hashmap_key(
    map: &Arc<Mutex<FxHashMap<String, Value>>>,
    key: Option<&Value>,
    record_kind: bool,
    span: Span,
) -> Result<String, crate::interpreter::EvalError> {
    let (encoded, kind) = match key {
        Some(Value::Str(s)) => (s.clone(), EvalMapKeyKind::Str),
        Some(Value::Int(n)) => (n.to_string(), EvalMapKeyKind::Int),
        Some(Value::Bool(b)) => (i64::from(*b).to_string(), EvalMapKeyKind::Bool),
        Some(Value::Char(c)) => ((*c as u32).to_string(), EvalMapKeyKind::Char),
        _ => {
            return Err(runtime_err_eval(
                "💥 HashMap key must be $_$, d-_-b, bool, or char. 🔑",
                span,
            ));
        }
    };
    if record_kind && kind != EvalMapKeyKind::Str {
        let addr = Arc::as_ptr(map) as usize;
        let mut tbl = map_kind_table().lock().unwrap_or_else(|e| e.into_inner());
        if tbl.len() > 1024 {
            tbl.retain(|_, (w, _)| w.strong_count() > 0);
        }
        tbl.insert(addr, (Arc::downgrade(map), kind));
    }
    Ok(encoded)
}

fn lookup_map_key_kind(map: &Arc<Mutex<FxHashMap<String, Value>>>) -> EvalMapKeyKind {
    let addr = Arc::as_ptr(map) as usize;
    let tbl = map_kind_table().lock().unwrap_or_else(|e| e.into_inner());
    match tbl.get(&addr) {
        Some((weak, kind)) if weak.strong_count() > 0 => *kind,
        _ => EvalMapKeyKind::Str,
    }
}

pub(crate) fn copy_hashmap_key_kind(
    src: &Arc<Mutex<FxHashMap<String, Value>>>,
    dst: &Arc<Mutex<FxHashMap<String, Value>>>,
) {
    let kind = lookup_map_key_kind(src);
    if kind != EvalMapKeyKind::Str {
        let mut tbl = map_kind_table().lock().unwrap_or_else(|e| e.into_inner());
        tbl.insert(Arc::as_ptr(dst) as usize, (Arc::downgrade(dst), kind));
    }
}

pub(crate) fn decode_hashmap_key(map: &Arc<Mutex<FxHashMap<String, Value>>>, raw: &str) -> Value {
    match lookup_map_key_kind(map) {
        EvalMapKeyKind::Str => Value::Str(raw.to_string()),
        EvalMapKeyKind::Int => match raw.parse::<i64>() {
            Ok(n) => Value::Int(n),
            Err(_parse_err) => Value::Str(raw.to_string()),
        },
        EvalMapKeyKind::Bool => Value::Bool(raw != "0"),
        EvalMapKeyKind::Char => match raw.parse::<u32>() {
            Ok(code) => char::from_u32(code)
                .map(Value::Char)
                .unwrap_or_else(|| Value::Str(raw.to_string())),
            Err(_parse_err) => Value::Str(raw.to_string()),
        },
    }
}

pub(crate) fn eval_hashmap_method(
    map: &Arc<Mutex<FxHashMap<String, Value>>>,
    method: &str,
    args: &[Value],
    span: Span,
) -> EvalResult {
    match method {
        "insert" => {
            if args.len() < 2 {
                return Err(runtime_err_eval("💥 insert needs key and value. 🔑", span));
            }
            let key = encode_hashmap_key(map, Some(&args[0]), true, span)?;
            map.lock().unwrap().insert(key, args[1].clone());
            Ok(Value::Void)
        }
        "remove" => {
            let key = encode_hashmap_key(map, args.first(), false, span)?;
            map.lock().unwrap().remove(&key);
            Ok(Value::Void)
        }
        "clear" => {
            map.lock().unwrap().clear();
            Ok(Value::Void)
        }
        "get" => {
            let key = encode_hashmap_key(map, args.first(), false, span)?;
            let val = map.lock().unwrap().get(&key).cloned();
            Ok(Value::Option(val.map(Box::new)))
        }
        "contains" => {
            let key = encode_hashmap_key(map, args.first(), false, span)?;
            Ok(Value::Bool(map.lock().unwrap().contains_key(&key)))
        }
        "keys" => {
            let keys: Vec<Value> = map
                .lock()
                .unwrap()
                .keys()
                .map(|k| decode_hashmap_key(map, k))
                .collect();
            Ok(Value::Array(Arc::new(Mutex::new(keys))))
        }
        "values" => {
            let vals: Vec<Value> = map.lock().unwrap().values().cloned().collect();
            Ok(Value::Array(Arc::new(Mutex::new(vals))))
        }
        "len" => Ok(Value::Int(map.lock().unwrap().len() as i64)),
        "is_empty" => Ok(Value::Bool(map.lock().unwrap().is_empty())),
        _ => Err(runtime_err_eval(
            &format!("💥 Unknown hashmap method '{method}'. 🔍"),
            span,
        )),
    }
}
