use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    sync::{Arc, Mutex},
};

use hr_lang::{error::HrError, interpreter::value::Value};

// ── HrValue ─────────────────────────────────────────────────────

/// A Rust-friendly representation of HR-Lang values, used as the bridge
/// between the interpreter's internal `Value` type and Rust host code.
#[derive(Debug, Clone, PartialEq)]
pub enum HrValue {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Array(Vec<HrValue>),
    Map(BTreeMap<String, HrValue>),
    Void,
}

impl fmt::Display for HrValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HrValue::Int(n) => write!(f, "{n}"),
            HrValue::Float(n) => write!(f, "{n}"),
            HrValue::Str(s) => write!(f, "{s}"),
            HrValue::Bool(b) => write!(f, "{}", if *b { "love" } else { "nah" }),
            HrValue::Array(arr) => {
                write!(f, "[")?;
                for (i, v) in arr.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{v}")?;
                }
                write!(f, "]")
            }
            HrValue::Map(map) => {
                write!(f, "{{")?;
                for (i, (k, v)) in map.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{k}: {v}")?;
                }
                write!(f, "}}")
            }
            HrValue::Void => write!(f, "(_!_)"),
        }
    }
}

// ── HrEmbedError ────────────────────────────────────────────────

/// Error type for the embedding layer.
#[derive(Debug, Clone)]
pub struct HrEmbedError {
    pub message: String,
}

impl HrEmbedError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for HrEmbedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HrEmbedError: {}", self.message)
    }
}

impl std::error::Error for HrEmbedError {}

impl From<String> for HrEmbedError {
    fn from(s: String) -> Self {
        Self::new(s)
    }
}

impl From<Vec<HrError>> for HrEmbedError {
    fn from(errors: Vec<HrError>) -> Self {
        let messages: Vec<String> = errors.iter().map(|e| e.message.clone()).collect();
        Self::new(messages.join("; "))
    }
}

// ── IntoHr trait ────────────────────────────────────────────────

/// Convert a Rust value into an `HrValue`.
pub trait IntoHr {
    fn into_hr(self) -> HrValue;
}

impl IntoHr for i64 {
    fn into_hr(self) -> HrValue {
        HrValue::Int(self)
    }
}

impl IntoHr for i32 {
    fn into_hr(self) -> HrValue {
        HrValue::Int(i64::from(self))
    }
}

impl IntoHr for u32 {
    fn into_hr(self) -> HrValue {
        HrValue::Int(i64::from(self))
    }
}

impl IntoHr for u64 {
    fn into_hr(self) -> HrValue {
        // Potential overflow for very large u64 values, but acceptable for
        // the embedding use-case where values are typically in-range.
        HrValue::Int(self as i64)
    }
}

impl IntoHr for usize {
    fn into_hr(self) -> HrValue {
        HrValue::Int(self as i64)
    }
}

impl IntoHr for f64 {
    fn into_hr(self) -> HrValue {
        HrValue::Float(self)
    }
}

impl IntoHr for f32 {
    fn into_hr(self) -> HrValue {
        HrValue::Float(f64::from(self))
    }
}

impl IntoHr for bool {
    fn into_hr(self) -> HrValue {
        HrValue::Bool(self)
    }
}

impl IntoHr for String {
    fn into_hr(self) -> HrValue {
        HrValue::Str(self)
    }
}

impl IntoHr for &str {
    fn into_hr(self) -> HrValue {
        HrValue::Str(self.to_string())
    }
}

impl<T: IntoHr> IntoHr for Vec<T> {
    fn into_hr(self) -> HrValue {
        HrValue::Array(self.into_iter().map(IntoHr::into_hr).collect())
    }
}

impl<V: IntoHr> IntoHr for BTreeMap<String, V> {
    fn into_hr(self) -> HrValue {
        HrValue::Map(self.into_iter().map(|(k, v)| (k, v.into_hr())).collect())
    }
}

impl<V: IntoHr> IntoHr for HashMap<String, V> {
    fn into_hr(self) -> HrValue {
        HrValue::Map(self.into_iter().map(|(k, v)| (k, v.into_hr())).collect())
    }
}

impl<T: IntoHr> IntoHr for Option<T> {
    fn into_hr(self) -> HrValue {
        match self {
            Some(v) => v.into_hr(),
            None => HrValue::Void,
        }
    }
}

impl IntoHr for () {
    fn into_hr(self) -> HrValue {
        HrValue::Void
    }
}

impl IntoHr for HrValue {
    fn into_hr(self) -> HrValue {
        self
    }
}

// ── FromHr trait ────────────────────────────────────────────────

/// Convert an `HrValue` back into a Rust type.
pub trait FromHr: Sized {
    fn from_hr(val: HrValue) -> Result<Self, HrEmbedError>;
}

impl FromHr for i64 {
    fn from_hr(val: HrValue) -> Result<Self, HrEmbedError> {
        match val {
            HrValue::Int(n) => Ok(n),
            other => Err(HrEmbedError::new(format!("expected Int, got {other:?}"))),
        }
    }
}

impl FromHr for f64 {
    fn from_hr(val: HrValue) -> Result<Self, HrEmbedError> {
        match val {
            HrValue::Float(n) => Ok(n),
            HrValue::Int(n) => Ok(n as f64),
            other => Err(HrEmbedError::new(format!("expected Float, got {other:?}"))),
        }
    }
}

impl FromHr for bool {
    fn from_hr(val: HrValue) -> Result<Self, HrEmbedError> {
        match val {
            HrValue::Bool(b) => Ok(b),
            other => Err(HrEmbedError::new(format!("expected Bool, got {other:?}"))),
        }
    }
}

impl FromHr for String {
    fn from_hr(val: HrValue) -> Result<Self, HrEmbedError> {
        match val {
            HrValue::Str(s) => Ok(s),
            other => Err(HrEmbedError::new(format!("expected Str, got {other:?}"))),
        }
    }
}

impl FromHr for Vec<HrValue> {
    fn from_hr(val: HrValue) -> Result<Self, HrEmbedError> {
        match val {
            HrValue::Array(arr) => Ok(arr),
            other => Err(HrEmbedError::new(format!("expected Array, got {other:?}"))),
        }
    }
}

impl FromHr for BTreeMap<String, HrValue> {
    fn from_hr(val: HrValue) -> Result<Self, HrEmbedError> {
        match val {
            HrValue::Map(map) => Ok(map),
            other => Err(HrEmbedError::new(format!("expected Map, got {other:?}"))),
        }
    }
}

impl FromHr for () {
    fn from_hr(val: HrValue) -> Result<Self, HrEmbedError> {
        match val {
            HrValue::Void => Ok(()),
            other => Err(HrEmbedError::new(format!("expected Void, got {other:?}"))),
        }
    }
}

impl FromHr for HrValue {
    fn from_hr(val: HrValue) -> Result<Self, HrEmbedError> {
        Ok(val)
    }
}

// ── Bridge: interpreter Value <-> HrValue ───────────────────────

impl From<Value> for HrValue {
    fn from(val: Value) -> Self {
        match val {
            Value::Int(n) => HrValue::Int(n),
            Value::SizedInt { bits, .. } => HrValue::Int(bits as i64),
            Value::Float(n) => HrValue::Float(n),
            Value::Str(s) => HrValue::Str(s),
            Value::Char(c) => HrValue::Str(c.to_string()),
            Value::Bool(b) => HrValue::Bool(b),
            Value::Void => HrValue::Void,
            Value::Array(arr) => {
                let items: Vec<HrValue> = arr
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .iter()
                    .map(|v| HrValue::from(v.clone()))
                    .collect();
                HrValue::Array(items)
            }
            Value::HashMap(map) => {
                let entries: BTreeMap<String, HrValue> = map
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .iter()
                    .map(|(k, v)| (k.clone(), HrValue::from(v.clone())))
                    .collect();
                HrValue::Map(entries)
            }
            Value::Tuple(elems) => HrValue::Array(elems.into_iter().map(HrValue::from).collect()),
            Value::Option(opt) => match opt {
                Some(v) => HrValue::from(*v),
                None => HrValue::Void,
            },
            Value::Result(res) => match res {
                Ok(v) => HrValue::from(*v),
                Err(v) => HrValue::from(*v),
            },
            Value::Ref(inner) | Value::RefMut(inner) => match inner.as_cell() {
                Some(cell) => {
                    let guard = cell.lock().unwrap_or_else(|e| e.into_inner());
                    HrValue::from(guard.clone())
                }
                None => HrValue::Void,
            },
            Value::NativeHandle(id) => HrValue::Int(id),
            // Functions, closures, structs, enums — represent as
            // Void in the embedding bridge since they don't have a clean Rust equivalent.
            Value::Function(_)
            | Value::Closure(_)
            | Value::Struct { .. }
            | Value::Enum { .. }
            | Value::Channel { .. }
            | Value::Template(_)
            | Value::TemplateContext(_) => HrValue::Void,
        }
    }
}

impl From<HrValue> for Value {
    fn from(val: HrValue) -> Self {
        match val {
            HrValue::Int(n) => Value::Int(n),
            HrValue::Float(n) => Value::Float(n),
            HrValue::Str(s) => Value::Str(s),
            HrValue::Bool(b) => Value::Bool(b),
            HrValue::Void => Value::Void,
            HrValue::Array(arr) => {
                let items: Vec<Value> = arr.into_iter().map(Value::from).collect();
                Value::Array(Arc::new(Mutex::new(items)))
            }
            HrValue::Map(map) => {
                let entries: hr_lang::interpreter::value::FxHashMap<String, Value> =
                    map.into_iter().map(|(k, v)| (k, Value::from(v))).collect();
                Value::HashMap(Arc::new(Mutex::new(entries)))
            }
        }
    }
}

// ── Tests ───────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── IntoHr / FromHr round-trips ─────────────────────────────

    #[test]
    fn roundtrip_i64() {
        let val: HrValue = 42i64.into_hr();
        assert_eq!(val, HrValue::Int(42));
        let back: i64 = FromHr::from_hr(val).unwrap();
        assert_eq!(back, 42);
    }

    #[test]
    fn roundtrip_i32() {
        let val: HrValue = 7i32.into_hr();
        assert_eq!(val, HrValue::Int(7));
    }

    #[test]
    fn roundtrip_u32() {
        let val: HrValue = 100u32.into_hr();
        assert_eq!(val, HrValue::Int(100));
    }

    #[test]
    fn roundtrip_u64() {
        let val: HrValue = 999u64.into_hr();
        assert_eq!(val, HrValue::Int(999));
    }

    #[test]
    fn roundtrip_usize() {
        let val: HrValue = 50usize.into_hr();
        assert_eq!(val, HrValue::Int(50));
    }

    #[test]
    fn roundtrip_f64() {
        let val: HrValue = 3.25f64.into_hr();
        assert_eq!(val, HrValue::Float(3.25));
        let back: f64 = FromHr::from_hr(val).unwrap();
        assert!((back - 3.25).abs() < f64::EPSILON);
    }

    #[test]
    fn roundtrip_f32() {
        let val: HrValue = 2.5f32.into_hr();
        assert_eq!(val, HrValue::Float(2.5));
    }

    #[test]
    fn roundtrip_bool() {
        let val: HrValue = true.into_hr();
        assert_eq!(val, HrValue::Bool(true));
        let back: bool = FromHr::from_hr(val).unwrap();
        assert!(back);
    }

    #[test]
    fn roundtrip_string() {
        let val: HrValue = "hello".to_string().into_hr();
        assert_eq!(val, HrValue::Str("hello".to_string()));
        let back: String = FromHr::from_hr(val).unwrap();
        assert_eq!(back, "hello");
    }

    #[test]
    fn roundtrip_str_ref() {
        let val: HrValue = "world".into_hr();
        assert_eq!(val, HrValue::Str("world".to_string()));
    }

    #[test]
    fn roundtrip_vec() {
        let val: HrValue = vec![1i64, 2, 3].into_hr();
        assert_eq!(
            val,
            HrValue::Array(vec![HrValue::Int(1), HrValue::Int(2), HrValue::Int(3)])
        );
        let back: Vec<HrValue> = FromHr::from_hr(val).unwrap();
        assert_eq!(back.len(), 3);
    }

    #[test]
    fn roundtrip_btreemap() {
        let mut map = BTreeMap::new();
        map.insert("key".to_string(), 42i64);
        let val: HrValue = map.into_hr();
        let mut expected = BTreeMap::new();
        expected.insert("key".to_string(), HrValue::Int(42));
        assert_eq!(val, HrValue::Map(expected));
    }

    #[test]
    fn roundtrip_hashmap() {
        let mut map = HashMap::new();
        map.insert("a".to_string(), true);
        let val: HrValue = map.into_hr();
        match val {
            HrValue::Map(m) => assert_eq!(m.get("a"), Some(&HrValue::Bool(true))),
            other => panic!("expected Map, got {other:?}"),
        }
    }

    #[test]
    fn roundtrip_option_some() {
        let val: HrValue = Some(10i64).into_hr();
        assert_eq!(val, HrValue::Int(10));
    }

    #[test]
    fn roundtrip_option_none() {
        let val: HrValue = Option::<i64>::None.into_hr();
        assert_eq!(val, HrValue::Void);
    }

    #[test]
    fn roundtrip_unit() {
        let val: HrValue = ().into_hr();
        assert_eq!(val, HrValue::Void);
        let back: () = FromHr::from_hr(val).unwrap();
        assert_eq!(back, ());
    }

    #[test]
    fn roundtrip_hrvalue_identity() {
        let val = HrValue::Str("pass-through".to_string());
        let converted: HrValue = val.clone().into_hr();
        assert_eq!(converted, val);
        let back: HrValue = FromHr::from_hr(converted).unwrap();
        assert_eq!(back, val);
    }

    // ── FromHr error cases ──────────────────────────────────────

    #[test]
    fn from_hr_int_type_mismatch() {
        let result = i64::from_hr(HrValue::Str("nope".to_string()));
        assert!(result.is_err());
    }

    #[test]
    fn from_hr_bool_type_mismatch() {
        let result = bool::from_hr(HrValue::Int(0));
        assert!(result.is_err());
    }

    // ── Value <-> HrValue conversions ───────────────────────────

    #[test]
    fn interp_int_to_hrvalue() {
        let v = Value::Int(42);
        let hv = HrValue::from(v);
        assert_eq!(hv, HrValue::Int(42));
    }

    #[test]
    fn interp_float_to_hrvalue() {
        let v = Value::Float(2.625);
        let hv = HrValue::from(v);
        assert_eq!(hv, HrValue::Float(2.625));
    }

    #[test]
    fn interp_str_to_hrvalue() {
        let v = Value::Str("hi".to_string());
        let hv = HrValue::from(v);
        assert_eq!(hv, HrValue::Str("hi".to_string()));
    }

    #[test]
    fn interp_char_to_hrvalue() {
        let v = Value::Char('x');
        let hv = HrValue::from(v);
        assert_eq!(hv, HrValue::Str("x".to_string()));
    }

    #[test]
    fn interp_bool_to_hrvalue() {
        let v = Value::Bool(true);
        let hv = HrValue::from(v);
        assert_eq!(hv, HrValue::Bool(true));
    }

    #[test]
    fn interp_void_to_hrvalue() {
        let v = Value::Void;
        let hv = HrValue::from(v);
        assert_eq!(hv, HrValue::Void);
    }

    #[test]
    fn interp_array_to_hrvalue() {
        let arr = Arc::new(Mutex::new(vec![Value::Int(1), Value::Int(2)]));
        let v = Value::Array(arr);
        let hv = HrValue::from(v);
        assert_eq!(hv, HrValue::Array(vec![HrValue::Int(1), HrValue::Int(2)]));
    }

    #[test]
    fn interp_hashmap_to_hrvalue() {
        let mut map = rustc_hash::FxHashMap::default();
        map.insert("k".to_string(), Value::Bool(false));
        let v = Value::HashMap(Arc::new(Mutex::new(map)));
        let hv = HrValue::from(v);
        let mut expected = BTreeMap::new();
        expected.insert("k".to_string(), HrValue::Bool(false));
        assert_eq!(hv, HrValue::Map(expected));
    }

    #[test]
    fn hrvalue_to_interp_int() {
        let hv = HrValue::Int(7);
        let v: Value = hv.into();
        assert!(matches!(v, Value::Int(7)));
    }

    #[test]
    fn hrvalue_to_interp_array() {
        let hv = HrValue::Array(vec![HrValue::Str("a".to_string())]);
        let v: Value = hv.into();
        if let Value::Array(arr) = v {
            let borrowed = arr.lock().unwrap();
            assert_eq!(borrowed.len(), 1);
            assert!(matches!(&borrowed[0], Value::Str(s) if s == "a"));
        } else {
            panic!("expected Array");
        }
    }

    #[test]
    fn hrvalue_to_interp_map() {
        let mut map = BTreeMap::new();
        map.insert("x".to_string(), HrValue::Int(99));
        let hv = HrValue::Map(map);
        let v: Value = hv.into();
        if let Value::HashMap(m) = v {
            let borrowed = m.lock().unwrap();
            assert!(matches!(borrowed.get("x"), Some(Value::Int(99))));
        } else {
            panic!("expected HashMap");
        }
    }

    // ── Display formatting ──────────────────────────────────────

    #[test]
    fn display_int() {
        assert_eq!(format!("{}", HrValue::Int(42)), "42");
    }

    #[test]
    fn display_float() {
        assert_eq!(format!("{}", HrValue::Float(1.5)), "1.5");
    }

    #[test]
    fn display_str() {
        assert_eq!(format!("{}", HrValue::Str("hello".to_string())), "hello");
    }

    #[test]
    fn display_bool_love() {
        assert_eq!(format!("{}", HrValue::Bool(true)), "love");
    }

    #[test]
    fn display_bool_nah() {
        assert_eq!(format!("{}", HrValue::Bool(false)), "nah");
    }

    #[test]
    fn display_void() {
        assert_eq!(format!("{}", HrValue::Void), "(_!_)");
    }

    #[test]
    fn display_array() {
        let val = HrValue::Array(vec![HrValue::Int(1), HrValue::Int(2)]);
        assert_eq!(format!("{val}"), "[1, 2]");
    }

    #[test]
    fn display_map() {
        let mut map = BTreeMap::new();
        map.insert("a".to_string(), HrValue::Int(1));
        let val = HrValue::Map(map);
        assert_eq!(format!("{val}"), "{a: 1}");
    }

    #[test]
    fn display_empty_array() {
        assert_eq!(format!("{}", HrValue::Array(vec![])), "[]");
    }

    #[test]
    fn display_empty_map() {
        assert_eq!(format!("{}", HrValue::Map(BTreeMap::new())), "{}");
    }
}
