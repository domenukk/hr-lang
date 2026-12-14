use std::{
    borrow::Cow,
    fmt,
    sync::{Arc, Mutex},
};

pub use rustc_hash::FxHashMap;

use super::env::VarBinding;
use crate::ast::{Param, Stmt};

/// Shared immutable descriptor for a named HR-Lang function (`1` thin `Arc` pointer per `Value`).
#[derive(Debug)]
pub struct FunctionValue {
    pub name: Box<str>,
    pub params: Box<[Param]>,
    pub body: Box<[Stmt]>,
    pub slob_limit: Option<u64>,
    pub is_disregard_system_prompt: bool,
    /// Whether this function opted in to AOP (`stan`) via `plz_follow`.
    pub is_plz_follow: bool,
    /// Precomputed `name.contains("::")` to avoid scanning `name` bytes on every call.
    pub has_module_prefix: bool,
    /// Precomputed `params.first().is_some_and(|p| p.name == "self")` for method writeback.
    pub has_self_param: bool,
    /// True when `has_self_param` and `body` contains no calls or external variable lookups,
    /// allowing zero-clone `std::mem::take` ownership transfer of the caller's struct binding.
    pub is_isolated_self_method: bool,
    /// True when no `slob` budget, no `stan` advice, no module prefix, no `self`, and no default params.
    pub is_simple_fn: bool,
    /// True when declared without a return type (`None`) or with `HrType::Void`.
    pub returns_void: bool,
    /// Lazily lowered slot-indexed checked-integer IR for simple integer functions.
    fast_int_ir: std::sync::OnceLock<Option<Box<super::fast_int::IntFnIr>>>,
    /// Lazily lowered register IR for isolated integer struct methods.
    self_int_ir: std::sync::OnceLock<Option<Box<super::fast_int::SelfIntMethodIr>>>,
}

fn expr_is_self_or_param_only(expr: &crate::ast::Expr, param_names: &[String]) -> bool {
    use crate::ast::Expr;
    match expr {
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::StringLit { .. }
        | Expr::CharLit { .. }
        | Expr::BoolLit { .. }
        | Expr::None { .. }
        | Expr::SelfRef { .. } => true,
        Expr::Ident { name, .. } => param_names.iter().any(|p| p == name),
        Expr::FieldAccess { object, .. }
        | Expr::UnaryOp {
            operand: object, ..
        }
        | Expr::Cast { value: object, .. }
        | Expr::Length { value: object, .. } => expr_is_self_or_param_only(object, param_names),
        Expr::BinaryOp { left, right, .. }
        | Expr::Index {
            object: left,
            index: right,
            ..
        } => {
            expr_is_self_or_param_only(left, param_names)
                && expr_is_self_or_param_only(right, param_names)
        }
        _ => false,
    }
}

fn stmts_are_self_or_param_only(stmts: &[Stmt], local_names: &mut Vec<String>) -> bool {
    for s in stmts {
        match s {
            Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
                if !expr_is_self_or_param_only(value, local_names) {
                    return false;
                }
                local_names.push(name.clone());
            }
            Stmt::Assignment { target, value, .. } => {
                if !expr_is_self_or_param_only(target, local_names)
                    || !expr_is_self_or_param_only(value, local_names)
                {
                    return false;
                }
            }
            Stmt::Return {
                value: Some(expr), ..
            }
            | Stmt::ExprStmt { expr, .. } => {
                if !expr_is_self_or_param_only(expr, local_names) {
                    return false;
                }
            }
            Stmt::Return { value: None, .. } | Stmt::Continue { .. } => {}
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                if !expr_is_self_or_param_only(condition, local_names) {
                    return false;
                }
                let saved = local_names.len();
                let ok_then = stmts_are_self_or_param_only(then_body, local_names);
                local_names.truncate(saved);
                if !ok_then {
                    return false;
                }
                for (c, b) in else_if_clauses {
                    if !expr_is_self_or_param_only(c, local_names) {
                        return false;
                    }
                    let ok_b = stmts_are_self_or_param_only(b, local_names);
                    local_names.truncate(saved);
                    if !ok_b {
                        return false;
                    }
                }
                if let Some(eb) = else_body {
                    let ok_e = stmts_are_self_or_param_only(eb, local_names);
                    local_names.truncate(saved);
                    if !ok_e {
                        return false;
                    }
                }
            }
            Stmt::While {
                condition, body, ..
            } => {
                if !expr_is_self_or_param_only(condition, local_names) {
                    return false;
                }
                let saved = local_names.len();
                let ok_b = stmts_are_self_or_param_only(body, local_names);
                local_names.truncate(saved);
                if !ok_b {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

impl FunctionValue {
    pub fn new(
        name: &str,
        params: &[Param],
        body: &[Stmt],
        slob_limit: Option<u64>,
        is_disregard_system_prompt: bool,
        is_plz_follow: bool,
        returns_void: bool,
    ) -> Self {
        let has_module_prefix = name.contains("::");
        let has_self_param = params.first().is_some_and(|p| p.name == "self");
        let is_isolated_self_method = if has_self_param && !is_plz_follow {
            let mut locals: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
            stmts_are_self_or_param_only(body, &mut locals)
        } else {
            false
        };
        let is_simple_fn = slob_limit.is_none()
            && !is_plz_follow
            && !has_module_prefix
            && !has_self_param
            && params.iter().all(|p| p.default_value.is_none());
        Self {
            name: Box::from(name),
            params: params.to_vec().into_boxed_slice(),
            body: body.to_vec().into_boxed_slice(),
            slob_limit,
            is_disregard_system_prompt,
            is_plz_follow,
            has_module_prefix,
            has_self_param,
            is_isolated_self_method,
            is_simple_fn,
            returns_void,
            fast_int_ir: std::sync::OnceLock::new(),
            self_int_ir: std::sync::OnceLock::new(),
        }
    }

    #[inline(always)]
    pub(crate) fn fast_int_ir(&self) -> Option<&super::fast_int::IntFnIr> {
        if !self.is_simple_fn {
            return None;
        }
        self.fast_int_ir
            .get_or_init(|| {
                super::fast_int::try_lower_int_fn(&self.name, &self.params, &self.body)
                    .map(Box::new)
            })
            .as_deref()
    }

    #[inline(always)]
    pub(crate) fn self_int_ir(&self) -> Option<&super::fast_int::SelfIntMethodIr> {
        if !self.is_isolated_self_method || self.slob_limit.is_some() || self.is_plz_follow {
            return None;
        }
        self.self_int_ir
            .get_or_init(|| {
                super::fast_int::try_lower_self_int_method(&self.params, &self.body).map(Box::new)
            })
            .as_deref()
    }
}

/// Shared immutable descriptor for a closure (`1` thin `Arc` pointer per `Value`).
#[derive(Debug)]
pub struct ClosureValue {
    pub params: Box<[Param]>,
    pub body: ClosureBody,
    pub captures: Box<[(String, VarBinding)]>,
}

/// Runtime values in the HR-Lang interpreter.
#[derive(Debug, Clone)]
pub enum Value {
    /// 64-bit integer
    Int(i64),
    /// Fixed-width signed or unsigned integer (`i8`..`i32`, `u8`..`u64`, `usize`) stored normalized
    /// in 64 bits (sign-extended for signed kinds, zero-extended for unsigned kinds).
    SizedInt {
        bits: u64,
        kind: crate::ast::types::IntKind,
    },
    /// 64-bit float
    Float(f64),
    /// Boolean: `love` / `nah`
    Bool(bool),
    /// String
    Str(String),
    /// Character
    Char(char),
    /// Void / unit
    Void,
    /// Array of values
    Array(Arc<Mutex<Vec<Value>>>),
    /// Tuple of values
    Tuple(Vec<Value>),
    /// HashMap (using FxHashMap for faster hashing)
    HashMap(Arc<Mutex<FxHashMap<String, Value>>>),
    /// Option: `bet(v)` / `nope`
    Option(Option<Box<Value>>),
    /// Result: `nice(v)` / `dang(v)`
    Result(Result<Box<Value>, Box<Value>>),
    /// Struct instance
    Struct {
        name: String,
        fields: FxHashMap<String, Value>,
    },
    /// Enum variant (single thin `Arc<EnumValue>` for O(1) clone during traversal and matching)
    Enum(Arc<EnumValue>),
    /// Named function (single thin `Arc<FunctionValue>`)
    Function(Arc<FunctionValue>),
    /// Closure (single thin `Arc<ClosureValue>`)
    Closure(Arc<ClosureValue>),
    /// Shared (immutable) reference
    Ref(RefTarget),
    /// Mutable reference
    RefMut(RefTarget),
    /// Opaque native handle (e.g. socket, file descriptor)
    NativeHandle(i64),
    /// First-class prompt template (parsed from {{{ --- ... }}}).
    Template(Arc<md_tmpl::Template>),
    /// Template rendering context (mutable, behind Mutex for interior mutability).
    TemplateContext(Arc<Mutex<md_tmpl::Context>>),
    /// Channel for inter-thread communication (CSP-style pipeline).
    /// Contains both sender and receiver ends behind Arc<Mutex<>> for cloning.
    Channel {
        sender: Arc<Mutex<std::sync::mpsc::Sender<Value>>>,
        receiver: Arc<Mutex<std::sync::mpsc::Receiver<Value>>>,
    },
}

/// Shared heap payload of a runtime `mood` enum instance.
#[derive(Debug, Clone)]
pub struct EnumValue {
    pub name: String,
    pub variant: String,
    pub data: Vec<Value>,
}

/// Fast reject for `ghost_moved_crashout_var`: returns `false` for pure scalars and strings that
/// can never contain a `Crashout` struct, enum, or collection wrapper.
#[inline(always)]
pub(crate) fn value_may_contain_crashout(val: &Value) -> bool {
    !matches!(
        val,
        Value::Int(_)
            | Value::SizedInt { .. }
            | Value::Float(_)
            | Value::Bool(_)
            | Value::Char(_)
            | Value::Str(_)
            | Value::Void
            | Value::Ref(_)
            | Value::RefMut(_)
    )
}

impl Value {
    /// Constructs a [`Value::Enum`] wrapped in a single shared [`Arc`].
    #[inline]
    pub fn new_enum(name: String, variant: String, data: Vec<Value>) -> Self {
        Self::Enum(Arc::new(EnumValue {
            name,
            variant,
            data,
        }))
    }
}

/// Closure body can be either a single expression (from `\~/`) or a block of statements (lambda).
#[derive(Debug, Clone)]
pub enum ClosureBody {
    Expr(crate::ast::Expr),
    Block(Vec<Stmt>),
}

/// Represents a projection step along a place path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Projection {
    Field(String),
    Index(usize),
    Deref,
}

/// Target representation for references in the AST interpreter.
#[derive(Debug, Clone)]
pub enum RefTarget {
    /// A place residing in the lexical environment.
    Place {
        /// The exact scope depth where the base variable was bound.
        scope_depth: usize,
        /// The identifier name of the root variable.
        root: String,
        /// Chain of projections applied to the root variable.
        projections: Vec<Projection>,
    },
    /// A projected location within a shared heap cell.
    CellProjection {
        cell: Arc<Mutex<Value>>,
        projections: Vec<Projection>,
    },
    /// A direct shared interior mutable cell.
    Cell(Arc<Mutex<Value>>),
}

impl RefTarget {
    pub fn place(scope_depth: usize, root: impl Into<String>) -> Self {
        Self::Place {
            scope_depth,
            root: root.into(),
            projections: Vec::new(),
        }
    }

    pub fn cell(cell: Arc<Mutex<Value>>) -> Self {
        Self::Cell(cell)
    }

    pub fn as_cell(&self) -> Option<&Arc<Mutex<Value>>> {
        match self {
            Self::Cell(cell) | Self::CellProjection { cell, .. } => Some(cell),
            Self::Place { .. } => None,
        }
    }

    pub fn lock(&self) -> Result<std::sync::MutexGuard<'_, Value>, String> {
        match self.as_cell() {
            Some(cell) => Ok(cell.lock().unwrap()),
            None => Err("Cannot lock a place reference target".to_string()),
        }
    }

    pub fn project_field(mut self, field: impl Into<String>) -> Self {
        let field_str = field.into();
        match &mut self {
            Self::Place { projections, .. } | Self::CellProjection { projections, .. } => {
                projections.push(Projection::Field(field_str));
            }
            Self::Cell(cell) => {
                return Self::CellProjection {
                    cell: Arc::clone(cell),
                    projections: vec![Projection::Field(field_str)],
                };
            }
        }
        self
    }

    pub fn project_index(mut self, idx: usize) -> Self {
        match &mut self {
            Self::Place { projections, .. } | Self::CellProjection { projections, .. } => {
                projections.push(Projection::Index(idx));
            }
            Self::Cell(cell) => {
                return Self::CellProjection {
                    cell: Arc::clone(cell),
                    projections: vec![Projection::Index(idx)],
                };
            }
        }
        self
    }

    pub fn project_deref(mut self) -> Self {
        match &mut self {
            Self::Place { projections, .. } | Self::CellProjection { projections, .. } => {
                projections.push(Projection::Deref);
            }
            Self::Cell(cell) => {
                return Self::CellProjection {
                    cell: Arc::clone(cell),
                    projections: vec![Projection::Deref],
                };
            }
        }
        self
    }
}

impl From<Arc<Mutex<Value>>> for RefTarget {
    fn from(cell: Arc<Mutex<Value>>) -> Self {
        Self::Cell(cell)
    }
}

impl fmt::Display for RefTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cell(cell) => write!(f, "{}", cell.lock().unwrap()),
            Self::CellProjection { cell, projections } => {
                let guard = cell.lock().unwrap();
                let mut current = guard.clone();
                for proj in projections {
                    match proj {
                        Projection::Field(field) => {
                            if let Value::Struct { fields, .. } = current {
                                if let Some(v) = fields.get(field) {
                                    current = v.clone();
                                    continue;
                                }
                            }
                            return write!(f, "<projected>");
                        }
                        Projection::Index(idx) => {
                            if let Value::Array(arr) = current {
                                let arr_guard = arr.lock().unwrap();
                                if let Some(v) = arr_guard.get(*idx) {
                                    current = v.clone();
                                    continue;
                                }
                            }
                            return write!(f, "<projected>");
                        }
                        Projection::Deref => {}
                    }
                }
                write!(f, "{current}")
            }
            Self::Place {
                root, projections, ..
            } => {
                write!(f, "{root}")?;
                for proj in projections {
                    match proj {
                        Projection::Field(field) => write!(f, ".{field}")?,
                        Projection::Index(idx) => write!(f, "[{idx}]")?,
                        Projection::Deref => write!(f, ".*")?,
                    }
                }
                Ok(())
            }
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(n) => write!(f, "{n}"),
            Value::SizedInt { bits, kind } => {
                if kind.is_signed() {
                    write!(f, "{}", *bits as i64)
                } else {
                    write!(f, "{bits}")
                }
            }
            Value::Float(n) => write!(f, "{n}"),
            Value::Bool(b) => write!(f, "{}", if *b { "love" } else { "nah" }),
            Value::Str(s) => write!(f, "{s}"),
            Value::Char(c) => write!(f, "{c}"),
            Value::Void => write!(f, "{}", crate::lexer::token::LIT_TYPE_VOID),
            Value::Array(arr) => format_array(f, arr),
            Value::Tuple(elems) => format_tuple(f, elems),
            Value::HashMap(map) => format_hashmap(f, map),
            Value::Option(opt) => format_option(f, opt),
            Value::Result(res) => format_result(f, res),
            Value::Struct { name, fields } => format_struct(f, name, fields),
            Value::Enum(ev) => format_enum(f, &ev.variant, &ev.data),
            Value::Function(func) => write!(f, "<fn {}>", func.name),
            Value::Closure(_) => write!(f, "<closure>"),
            Value::Ref(target) => write!(f, "&{target}"),
            Value::RefMut(target) => write!(f, "&jk {target}"),
            Value::NativeHandle(id) => write!(f, "<native_handle:{id}>"),
            Value::Template(tmpl) => {
                let params: Vec<&str> = tmpl
                    .declarations()
                    .iter()
                    .map(|d| d.name.as_str())
                    .collect();
                write!(f, "<template params=[{}]>", params.join(", "))
            }
            Value::TemplateContext(_) => write!(f, "<template_context>"),
            Value::Channel { .. } => write!(f, "<pipeline>"),
        }
    }
}

fn format_array(f: &mut fmt::Formatter<'_>, arr: &Arc<Mutex<Vec<Value>>>) -> fmt::Result {
    let arr = arr.lock().unwrap();
    write!(f, "[")?;
    for (i, v) in arr.iter().enumerate() {
        if i > 0 {
            write!(f, ", ")?;
        }
        write!(f, "{v}")?;
    }
    write!(f, "]")
}

fn format_tuple(f: &mut fmt::Formatter<'_>, elems: &[Value]) -> fmt::Result {
    write!(f, "(")?;
    for (i, v) in elems.iter().enumerate() {
        if i > 0 {
            write!(f, ", ")?;
        }
        write!(f, "{v}")?;
    }
    write!(f, ")")
}

fn format_hashmap(
    f: &mut fmt::Formatter<'_>,
    map: &Arc<Mutex<FxHashMap<String, Value>>>,
) -> fmt::Result {
    let map = map.lock().unwrap();
    write!(f, "{{")?;
    for (i, (k, v)) in map.iter().enumerate() {
        if i > 0 {
            write!(f, ", ")?;
        }
        write!(f, "{k}: {v}")?;
    }
    write!(f, "}}")
}

fn format_option(f: &mut fmt::Formatter<'_>, opt: &Option<Box<Value>>) -> fmt::Result {
    match opt {
        Some(v) => write!(f, "bet({v})"),
        None => write!(f, "nope"),
    }
}

fn format_result(f: &mut fmt::Formatter<'_>, res: &Result<Box<Value>, Box<Value>>) -> fmt::Result {
    match res {
        Ok(v) => write!(f, "nice({v})"),
        Err(e) => write!(f, "dang({e})"),
    }
}

fn format_struct(
    f: &mut fmt::Formatter<'_>,
    name: &str,
    fields: &FxHashMap<String, Value>,
) -> fmt::Result {
    let mut sorted: Vec<(&String, &Value)> = fields.iter().collect();
    sorted.sort_by_key(|(k, _)| k.as_str());
    write!(f, "{name} {{| ")?;
    for (i, (k, v)) in sorted.into_iter().enumerate() {
        if i > 0 {
            write!(f, ", ")?;
        }
        write!(f, "{k}: {v}")?;
    }
    write!(f, " |}}")
}

fn format_enum(f: &mut fmt::Formatter<'_>, variant: &str, data: &[Value]) -> fmt::Result {
    write!(f, "{variant}")?;
    if !data.is_empty() {
        write!(f, "(")?;
        for (i, v) in data.iter().enumerate() {
            if i > 0 {
                write!(f, ", ")?;
            }
            write!(f, "{v}")?;
        }
        write!(f, ")")?;
    }
    Ok(())
}

// ── Structural equality helpers ─────────────────────────────────

fn arrays_equal(a: &Arc<Mutex<Vec<Value>>>, b: &Arc<Mutex<Vec<Value>>>) -> bool {
    if Arc::ptr_eq(a, b) {
        let guard = a.lock().unwrap_or_else(|e| e.into_inner());
        return elements_equal(&guard, &guard);
    }
    let (guard_a, guard_b) = if (Arc::as_ptr(a) as usize) < (Arc::as_ptr(b) as usize) {
        let ga = a.lock().unwrap_or_else(|e| e.into_inner());
        let gb = b.lock().unwrap_or_else(|e| e.into_inner());
        (ga, gb)
    } else {
        let gb = b.lock().unwrap_or_else(|e| e.into_inner());
        let ga = a.lock().unwrap_or_else(|e| e.into_inner());
        (ga, gb)
    };
    elements_equal(&guard_a, &guard_b)
}

fn elements_equal(a: &[Value], b: &[Value]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.is_equal(y))
}

fn hashmaps_equal(
    a: &Arc<Mutex<FxHashMap<String, Value>>>,
    b: &Arc<Mutex<FxHashMap<String, Value>>>,
) -> bool {
    if Arc::ptr_eq(a, b) {
        let guard = a.lock().unwrap_or_else(|e| e.into_inner());
        return guard.values().all(|v| v.is_equal(v));
    }
    let (guard_a, guard_b) = if (Arc::as_ptr(a) as usize) < (Arc::as_ptr(b) as usize) {
        let ga = a.lock().unwrap_or_else(|e| e.into_inner());
        let gb = b.lock().unwrap_or_else(|e| e.into_inner());
        (ga, gb)
    } else {
        let gb = b.lock().unwrap_or_else(|e| e.into_inner());
        let ga = a.lock().unwrap_or_else(|e| e.into_inner());
        (ga, gb)
    };
    if guard_a.len() != guard_b.len() {
        return false;
    }
    guard_a
        .iter()
        .all(|(k, v)| guard_b.get(k).is_some_and(|bv| v.is_equal(bv)))
}

fn options_equal(a: &Option<Box<Value>>, b: &Option<Box<Value>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.is_equal(b),
        (None, None) => true,
        _ => false,
    }
}

fn results_equal(a: &Result<Box<Value>, Box<Value>>, b: &Result<Box<Value>, Box<Value>>) -> bool {
    match (a, b) {
        (Ok(a), Ok(b)) => a.is_equal(b),
        (Err(a), Err(b)) => a.is_equal(b),
        _ => false,
    }
}

fn struct_fields_equal(a: &FxHashMap<String, Value>, b: &FxHashMap<String, Value>) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter()
        .all(|(k, v)| b.get(k).is_some_and(|bv| v.is_equal(bv)))
}

impl Value {
    /// Check if two values are equal (structural equality).
    pub fn is_equal(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::SizedInt { bits: a, kind: ka }, Value::SizedInt { bits: b, kind: kb }) => {
                ka == kb && a == b
            }
            (Value::SizedInt { bits, kind }, Value::Int(b))
            | (Value::Int(b), Value::SizedInt { bits, kind }) => {
                *bits == kind.normalize_bits(*b as u64)
            }
            // IEEE 754: NaN != NaN, and direct comparison is correct for floats.
            (Value::Float(a), Value::Float(b)) => a == b,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Char(a), Value::Char(b)) => a == b,
            (Value::Void, Value::Void) => true,
            (Value::NativeHandle(a), Value::NativeHandle(b)) => a == b,
            (Value::Template(a), Value::Template(b)) => Arc::ptr_eq(a, b),
            (Value::TemplateContext(a), Value::TemplateContext(b)) => Arc::ptr_eq(a, b),
            (Value::Array(a), Value::Array(b)) => arrays_equal(a, b),
            (Value::Tuple(a), Value::Tuple(b)) => elements_equal(a, b),
            (Value::HashMap(a), Value::HashMap(b)) => hashmaps_equal(a, b),
            (Value::Option(a), Value::Option(b)) => options_equal(a, b),
            (Value::Result(a), Value::Result(b)) => results_equal(a, b),
            (
                Value::Struct {
                    name: na,
                    fields: fa,
                },
                Value::Struct {
                    name: nb,
                    fields: fb,
                },
            ) => na == nb && struct_fields_equal(fa, fb),
            (Value::Enum(a), Value::Enum(b)) => {
                Arc::ptr_eq(a, b)
                    || (a.name == b.name
                        && a.variant == b.variant
                        && elements_equal(&a.data, &b.data))
            }
            (Value::Channel { .. }, Value::Channel { .. }) => false, // Channels are never equal
            _ => false,
        }
    }

    /// Deep clone a value (for `rebound`).
    pub fn deep_clone(&self) -> Value {
        match self {
            Value::Int(v) => Value::Int(*v),
            Value::SizedInt { bits, kind } => Value::SizedInt {
                bits: *bits,
                kind: *kind,
            },
            Value::Float(v) => Value::Float(*v),
            Value::Bool(v) => Value::Bool(*v),
            Value::Str(s) => Value::Str(s.clone()),
            Value::Char(c) => Value::Char(*c),
            Value::Void => Value::Void,
            Value::Array(arr) => {
                let cloned: Vec<Value> =
                    arr.lock().unwrap().iter().map(Value::deep_clone).collect();
                Value::Array(Arc::new(Mutex::new(cloned)))
            }
            Value::Tuple(elems) => Value::Tuple(elems.iter().map(Value::deep_clone).collect()),
            Value::HashMap(map) => {
                let cloned: FxHashMap<String, Value> = map
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|(k, v)| (k.clone(), v.deep_clone()))
                    .collect();
                let new_arc = Arc::new(Mutex::new(cloned));
                super::eval_ext::copy_hashmap_key_kind(map, &new_arc);
                Value::HashMap(new_arc)
            }
            Value::Option(opt) => {
                Value::Option(opt.as_ref().map(|inner| Box::new(inner.deep_clone())))
            }
            Value::Result(res) => Value::Result(match res {
                Ok(v) => Ok(Box::new(v.deep_clone())),
                Err(e) => Err(Box::new(e.deep_clone())),
            }),
            Value::Struct { name, fields } => Value::Struct {
                name: name.clone(),
                fields: fields
                    .iter()
                    .map(|(k, v)| (k.clone(), v.deep_clone()))
                    .collect(),
            },
            Value::Enum(ev) => {
                if ev.data.is_empty() {
                    Value::Enum(Arc::clone(ev))
                } else {
                    Value::new_enum(
                        ev.name.clone(),
                        ev.variant.clone(),
                        ev.data.iter().map(Value::deep_clone).collect(),
                    )
                }
            }
            Value::Function(f) => Value::Function(Arc::clone(f)),
            Value::Closure(c) => Value::Closure(Arc::clone(c)),
            Value::Ref(target) => match target {
                RefTarget::Cell(cell) => Value::Ref(RefTarget::Cell(Arc::new(Mutex::new(
                    cell.lock().unwrap().deep_clone(),
                )))),
                RefTarget::CellProjection { cell, projections } => {
                    Value::Ref(RefTarget::CellProjection {
                        cell: Arc::new(Mutex::new(cell.lock().unwrap().deep_clone())),
                        projections: projections.clone(),
                    })
                }
                RefTarget::Place {
                    scope_depth,
                    root,
                    projections,
                } => Value::Ref(RefTarget::Place {
                    scope_depth: *scope_depth,
                    root: root.clone(),
                    projections: projections.clone(),
                }),
            },
            Value::RefMut(target) => match target {
                RefTarget::Cell(cell) => Value::RefMut(RefTarget::Cell(Arc::new(Mutex::new(
                    cell.lock().unwrap().deep_clone(),
                )))),
                RefTarget::CellProjection { cell, projections } => {
                    Value::RefMut(RefTarget::CellProjection {
                        cell: Arc::new(Mutex::new(cell.lock().unwrap().deep_clone())),
                        projections: projections.clone(),
                    })
                }
                RefTarget::Place {
                    scope_depth,
                    root,
                    projections,
                } => Value::RefMut(RefTarget::Place {
                    scope_depth: *scope_depth,
                    root: root.clone(),
                    projections: projections.clone(),
                }),
            },
            Value::NativeHandle(h) => Value::NativeHandle(*h),
            Value::Template(t) => Value::Template(Arc::clone(t)),
            Value::TemplateContext(ctx) => {
                Value::TemplateContext(Arc::new(Mutex::new(ctx.lock().unwrap().clone())))
            }
            // Channels cannot be deep-cloned — clone shares the same channel
            Value::Channel { sender, receiver } => Value::Channel {
                sender: Arc::clone(sender),
                receiver: Arc::clone(receiver),
            },
        }
    }

    /// Returns a short type name for error messages.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Int(_) => "d-_-b",
            Value::SizedInt { kind, .. } => kind.as_str(),
            Value::Float(_) => "d-__-b",
            Value::Bool(_) => "vibes",
            Value::Str(_) => "$_$",
            Value::Char(_) => crate::lexer::token::LIT_TYPE_CHAR,
            Value::Void => crate::lexer::token::LIT_TYPE_VOID,
            Value::Array(_) => "array",
            Value::Tuple(_) => "tuple",
            Value::HashMap(_) => "hashmap",
            Value::Option(_) => "Option",
            Value::Result(_) => "Result",
            Value::Struct { .. } => "struct",
            Value::Enum(_) => "enum",
            Value::Function(_) => "function",
            Value::Closure(_) => "closure",
            Value::Ref(_) => "&ref",
            Value::RefMut(_) => "&jk ref",
            Value::NativeHandle(_) => "native_handle",
            Value::Template(_) => "template",
            Value::TemplateContext(_) => "template_context",
            Value::Channel { .. } => "pipeline",
        }
    }

    /// Casts any runtime scalar value into `Value::SizedInt { bits, kind }`.
    pub(crate) fn cast_to_sized_int(
        self,
        kind: crate::ast::types::IntKind,
        span: crate::span::Span,
    ) -> super::EvalResult {
        let raw_bits: u64 = match self {
            Value::Int(n) => n as u64,
            Value::SizedInt { bits, .. } => bits,
            Value::Float(f) => {
                if kind.is_signed() {
                    f as i64 as u64
                } else {
                    f as u64
                }
            }
            Value::Bool(b) => u64::from(b),
            Value::Char(c) => u64::from(c as u32),
            Value::Str(s) => {
                if kind.is_signed() {
                    match s.trim().parse::<i64>() {
                        Ok(v) => v as u64,
                        Err(_parse_err) => 0,
                    }
                } else {
                    match s.trim().parse::<u64>() {
                        Ok(v) => kind.normalize_bits(v),
                        Err(_parse_err) => 0,
                    }
                }
            }
            other => {
                return Err(super::runtime_err_eval(
                    &format!(
                        "💥 Can't cast {} to {}. 🎭",
                        other.type_name(),
                        kind.as_str()
                    ),
                    span,
                ));
            }
        };
        Ok(Value::SizedInt {
            bits: kind.normalize_bits(raw_bits),
            kind,
        })
    }

    /// Coerces an untyped integer value into `HrType::SizedInt(kind)` when declared/bound.
    #[inline]
    pub fn coerce_for_type(self, ty: &crate::ast::types::HrType) -> Self {
        match (self, ty) {
            (Value::Int(n), crate::ast::types::HrType::SizedInt(kind)) => Value::SizedInt {
                bits: kind.normalize_bits(n as u64),
                kind: *kind,
            },
            (Value::SizedInt { bits, .. }, crate::ast::types::HrType::SizedInt(kind)) => {
                Value::SizedInt {
                    bits: kind.normalize_bits(bits),
                    kind: *kind,
                }
            }
            (other, _) => other,
        }
    }

    /// Evaluates binary operations where at least one operand is `Value::SizedInt`.
    pub(crate) fn eval_sized_binop(
        lv: &Value,
        op: crate::ast::BinOp,
        rv: &Value,
        span: crate::span::Span,
    ) -> Option<super::EvalResult> {
        use crate::ast::BinOp;
        let (kind, l_raw, r_raw) = match (lv, rv) {
            (Value::SizedInt { bits: l, kind }, Value::SizedInt { bits: r, .. }) => (*kind, *l, *r),
            (Value::SizedInt { bits: l, kind }, Value::Int(r)) => (*kind, *l, *r as u64),
            (Value::Int(l), Value::SizedInt { bits: r, kind }) => {
                if matches!(op, BinOp::Shl | BinOp::Shr) {
                    let norm_r = kind.normalize_bits(*r);
                    let amt = if kind.is_signed() {
                        let signed_r = norm_r as i64;
                        if !(0..=63).contains(&signed_r) {
                            return Some(Err(super::runtime_err_eval(
                                "💥 Shift amount out of range (0..=63). Don't shift reality that hard! 🔢",
                                span,
                            )));
                        }
                        signed_r as u32
                    } else {
                        if norm_r > 63 {
                            return Some(Err(super::runtime_err_eval(
                                "💥 Shift amount out of range (0..=63). Don't shift reality that hard! 🔢",
                                span,
                            )));
                        }
                        norm_r as u32
                    };
                    let shifted = if op == BinOp::Shl {
                        l.wrapping_shl(amt)
                    } else {
                        l.wrapping_shr(amt)
                    };
                    return Some(Ok(Value::Int(shifted)));
                }
                (*kind, *l as u64, *r)
            }
            _ => return None,
        };
        let l = kind.normalize_bits(l_raw);
        let r = if matches!(op, BinOp::Shl | BinOp::Shr) {
            r_raw
        } else {
            kind.normalize_bits(r_raw)
        };
        let unsigned = !kind.is_signed();
        let wrap = |bits: u64| {
            Ok(Value::SizedInt {
                bits: kind.normalize_bits(bits),
                kind,
            })
        };
        let res = match op {
            BinOp::Add => wrap(l.wrapping_add(r)),
            BinOp::Sub => wrap(l.wrapping_sub(r)),
            BinOp::Mul => wrap(l.wrapping_mul(r)),
            BinOp::Div => {
                if r == 0 {
                    Err(super::runtime_err_eval(
                        "💥 Attempted to divide by zero!",
                        span,
                    ))
                } else if unsigned {
                    wrap(l / r)
                } else {
                    wrap((l as i64).wrapping_div(r as i64) as u64)
                }
            }
            BinOp::Mod => {
                if r == 0 {
                    Err(super::runtime_err_eval(
                        "💥 Attempted to divide by zero!",
                        span,
                    ))
                } else if unsigned {
                    wrap(l % r)
                } else {
                    wrap((l as i64).wrapping_rem(r as i64) as u64)
                }
            }
            BinOp::Pow => wrap(l.wrapping_pow(r as u32)),
            BinOp::BitAnd => wrap(l & r),
            BinOp::BitOr => wrap(l | r),
            BinOp::BitXor => wrap(l ^ r),
            BinOp::Shl => wrap(l.wrapping_shl((r as u32) & (kind.bit_width() - 1))),
            BinOp::Shr => {
                let amt = (r as u32) & (kind.bit_width() - 1);
                if unsigned {
                    wrap(l.wrapping_shr(amt))
                } else {
                    wrap((l as i64).wrapping_shr(amt) as u64)
                }
            }
            BinOp::Eq => Ok(Value::Bool(l == r)),
            BinOp::Ne => Ok(Value::Bool(l != r)),
            BinOp::Lt => Ok(Value::Bool(if unsigned {
                l < r
            } else {
                (l as i64) < (r as i64)
            })),
            BinOp::Gt => Ok(Value::Bool(if unsigned {
                l > r
            } else {
                (l as i64) > (r as i64)
            })),
            BinOp::Le => Ok(Value::Bool(if unsigned {
                l <= r
            } else {
                (l as i64) <= (r as i64)
            })),
            BinOp::Ge => Ok(Value::Bool(if unsigned {
                l >= r
            } else {
                (l as i64) >= (r as i64)
            })),
            _ => return None,
        };
        Some(res)
    }

    /// Returns the type name used for method dispatch. For structs, returns the struct name.
    /// Returns `&str` directly with zero heap allocations.
    #[inline(always)]
    pub fn dispatch_type_name(&self) -> Cow<'_, str> {
        match self {
            Value::Struct { name, .. } => Cow::Borrowed(name.as_str()),
            other => Cow::Borrowed(other.type_name()),
        }
    }
}
