use alloc::{boxed::Box, string::String, vec::Vec};

/// A lifetime annotation in HR-Lang — referred to as a "tenure" in HR-speak.
///
/// Syntax: `@tenure_name` (e.g. `@probation`, `@fulltime`)
/// Analogous to Rust's `'a` lifetime parameters.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Lifetime {
    /// The tenure name (without the `@` prefix), e.g. `"probation"`.
    pub name: String,
}

impl Lifetime {
    /// Creates a new lifetime with the given name.
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

impl core::fmt::Display for Lifetime {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "@{}", self.name)
    }
}

/// Fixed-width signed and unsigned integer primitive kinds (distinct from default `d-_-b` = `i64`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntKind {
    /// 8-bit signed integer (`-128..=127`)
    I8,
    /// 16-bit signed integer (`-32_768..=32_767`)
    I16,
    /// 32-bit signed integer (`-2_147_483_648..=2_147_483_647`)
    I32,
    /// 8-bit unsigned integer (`0..=255`)
    U8,
    /// 16-bit unsigned integer (`0..=65_535`)
    U16,
    /// 32-bit unsigned integer (`0..=4_294_967_295`)
    U32,
    /// 64-bit unsigned integer (`0..=18_446_744_073_709_551_615`)
    U64,
    /// Pointer-sized unsigned integer (64-bit on HR-Lang targets)
    Usize,
}

impl IntKind {
    /// Parses a fixed-width integer type name (`i8`, `i16`, `i32`, `u8`, `u16`, `u32`, `u64`, `usize`).
    #[inline]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "i8" => Some(Self::I8),
            "i16" => Some(Self::I16),
            "i32" => Some(Self::I32),
            "u8" => Some(Self::U8),
            "u16" => Some(Self::U16),
            "u32" => Some(Self::U32),
            "u64" => Some(Self::U64),
            "usize" => Some(Self::Usize),
            _ => None,
        }
    }

    /// Canonical HR-Lang source spelling of this integer kind.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::I32 => "i32",
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::Usize => "usize",
        }
    }

    /// Bit width of this integer primitive (`8`, `16`, `32`, or `64`).
    #[inline]
    pub const fn bit_width(self) -> u32 {
        match self {
            Self::I8 | Self::U8 => 8,
            Self::I16 | Self::U16 => 16,
            Self::I32 | Self::U32 => 32,
            Self::U64 | Self::Usize => 64,
        }
    }

    /// Returns `true` for signed widths (`i8`, `i16`, `i32`) and `false` for unsigned widths.
    #[inline]
    pub const fn is_signed(self) -> bool {
        matches!(self, Self::I8 | Self::I16 | Self::I32)
    }

    /// Low-bit mask covering `self.bit_width()` bits.
    #[inline]
    pub const fn mask_u64(self) -> u64 {
        match self {
            Self::I8 | Self::U8 => 0xFF,
            Self::I16 | Self::U16 => 0xFFFF,
            Self::I32 | Self::U32 => 0xFFFF_FFFF,
            Self::U64 | Self::Usize => u64::MAX,
        }
    }

    /// Inclusive minimum representable value as `i128`.
    #[inline]
    pub const fn min_i128(self) -> i128 {
        match self {
            Self::I8 => i8::MIN as i128,
            Self::I16 => i16::MIN as i128,
            Self::I32 => i32::MIN as i128,
            Self::U8 | Self::U16 | Self::U32 | Self::U64 | Self::Usize => 0,
        }
    }

    /// Inclusive maximum representable value as `i128`.
    #[inline]
    pub const fn max_i128(self) -> i128 {
        match self {
            Self::I8 => i8::MAX as i128,
            Self::I16 => i16::MAX as i128,
            Self::I32 => i32::MAX as i128,
            Self::U8 => u8::MAX as i128,
            Self::U16 => u16::MAX as i128,
            Self::U32 => u32::MAX as i128,
            Self::U64 | Self::Usize => u64::MAX as i128,
        }
    }

    /// Returns `true` when `val` fits without loss in `self`.
    #[inline]
    pub const fn fits_i128(self, val: i128) -> bool {
        val >= self.min_i128() && val <= self.max_i128()
    }

    /// Truncates raw two's-complement bits to `self`'s width (sign-extending signed kinds,
    /// zero-extending unsigned kinds) into canonical 64-bit register storage.
    #[inline]
    pub const fn normalize_bits(self, raw: u64) -> u64 {
        match self {
            Self::I8 => (raw as i8) as i64 as u64,
            Self::I16 => (raw as i16) as i64 as u64,
            Self::I32 => (raw as i32) as i64 as u64,
            Self::U8 => raw & 0xFF,
            Self::U16 => raw & 0xFFFF,
            Self::U32 => raw & 0xFFFF_FFFF,
            Self::U64 | Self::Usize => raw,
        }
    }
}

impl core::fmt::Display for IntKind {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// HR-Lang type representation in the AST.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HrType {
    /// `d-_-b` — 64-bit signed integer
    Int,
    /// Explicit fixed-width signed/unsigned integer (`i8`, `i16`, `i32`, `u8`, `u16`, `u32`, `u64`, `usize`)
    SizedInt(IntKind),
    /// `d-__-b` — 64-bit float
    Float,
    /// `vibes` — boolean
    Bool,
    /// `$_$` — string
    Str,
    /// `('.')` — character
    Char,
    /// `[REDACTED]` — void/unit
    Void,
    /// Array of a given element type
    Array(Box<HrType>),
    /// Tuple of types
    Tuple(Vec<HrType>),
    /// HashMap with key and value types
    HashMap(Box<HrType>, Box<HrType>),
    /// Option of a type — `bet`/`nope`
    Option(Box<HrType>),
    /// Result of a type — `nice`/`dang`
    Result(Box<HrType>, Box<HrType>),
    /// Immutable reference `&` with optional lifetime (tenure)
    Ref(Box<HrType>, Option<Lifetime>),
    /// Mutable reference `&jk` with optional lifetime (tenure)
    RefMut(Box<HrType>, Option<Lifetime>),
    /// Named type (user-defined struct, enum, etc.)
    Named(String),
    /// Generic type with type parameters
    Generic(String, Vec<HrType>),
    /// Function type: param types → return type
    Function(Vec<HrType>, Box<HrType>),
    /// `me` type
    SelfType,
}

impl HrType {
    /// Returns the inner type or [`HrType::Void`] when omitted (e.g., unannotated return type).
    #[inline]
    pub fn or_void(opt: Option<Self>) -> Self {
        match opt {
            Some(ty) => ty,
            None => Self::Void,
        }
    }

    /// Returns the inner type or [`HrType::Int`] when omitted.
    #[inline]
    pub fn or_int(opt: Option<Self>) -> Self {
        match opt {
            Some(ty) => ty,
            None => Self::Int,
        }
    }

    /// Returns the inner type or [`HrType::Str`] when omitted.
    #[inline]
    pub fn or_str(opt: Option<Self>) -> Self {
        match opt {
            Some(ty) => ty,
            None => Self::Str,
        }
    }

    /// Returns the inner type or [`HrType::SelfType`] when omitted.
    #[inline]
    pub fn or_self(opt: Option<Self>) -> Self {
        match opt {
            Some(ty) => ty,
            None => Self::SelfType,
        }
    }

    /// Returns `true` for default signed 64-bit `d-_-b` (`Int`) and all fixed-width integer kinds.
    #[inline]
    pub const fn is_integer(&self) -> bool {
        matches!(self, Self::Int | Self::SizedInt(_))
    }

    /// Returns `true` for unsigned fixed-width integers (`u8`, `u16`, `u32`, `u64`, `usize`).
    #[inline]
    pub const fn is_unsigned_int(&self) -> bool {
        matches!(self, Self::SizedInt(k) if !k.is_signed())
    }

    /// Returns the fixed-width [`IntKind`] when `self` is `HrType::SizedInt(k)`.
    #[inline]
    pub const fn sized_int_kind(&self) -> Option<IntKind> {
        match self {
            Self::SizedInt(k) => Some(*k),
            _ => None,
        }
    }

    /// Returns the bit width (`8`, `16`, `32`, or `64`) for any integer type.
    #[inline]
    pub const fn int_bit_width(&self) -> Option<u32> {
        match self {
            Self::Int => Some(64),
            Self::SizedInt(k) => Some(k.bit_width()),
            _ => None,
        }
    }
}

impl core::fmt::Display for HrType {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        use crate::lexer::token;
        match self {
            HrType::Int => f.write_str(token::LIT_TYPE_INT),
            HrType::SizedInt(kind) => f.write_str(kind.as_str()),
            HrType::Float => f.write_str(token::LIT_TYPE_FLOAT),
            HrType::Bool => f.write_str(token::KW_VIBES),
            HrType::Str => f.write_str(token::LIT_TYPE_STR),
            HrType::Char => f.write_str(token::LIT_TYPE_CHAR),
            HrType::Void => f.write_str(token::LIT_TYPE_VOID),
            HrType::Array(inner) => write!(f, "[{inner}]"),
            HrType::Tuple(elems) => {
                f.write_str("(")?;
                for (i, elem) in elems.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{elem}")?;
                }
                f.write_str(")")
            }
            HrType::HashMap(k, v) => write!(f, "HashMap[{k}, {v}]"),
            HrType::Option(inner) => write!(f, "Option[{inner}]"),
            HrType::Result(ok, err) => write!(f, "Result[{ok}, {err}]"),
            HrType::Ref(inner, lt) => match lt {
                Some(l) => write!(f, "{}{l} {inner}", token::LIT_REF),
                None => write!(f, "{}{inner}", token::LIT_REF),
            },
            HrType::RefMut(inner, lt) => match lt {
                Some(l) => write!(f, "{} {l} {inner}", token::LIT_REF_MUT),
                None => write!(f, "{} {inner}", token::LIT_REF_MUT),
            },
            HrType::Named(name) => f.write_str(name),
            HrType::Generic(name, args) => {
                write!(f, "{name}[")?;
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{arg}")?;
                }
                f.write_str("]")
            }
            HrType::Function(params, ret) => {
                f.write_str("|")?;
                for (i, param) in params.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{param}")?;
                }
                write!(f, "| {} {ret}", token::LIT_ASSIGN)
            }
            HrType::SelfType => f.write_str(token::KW_ME),
        }
    }
}
