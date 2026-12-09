pub mod types;

use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec::Vec,
};

use types::HrType;

use crate::span::Span;

/// A complete HR-Lang program.
#[derive(Debug, Clone)]
pub struct Program {
    pub items: Vec<Item>,
}

/// Top-level items in a program.
#[derive(Debug, Clone)]
pub enum Item {
    /// Function declaration: `cook name |params| ~> ret_type {uwu} ... {owo}`
    Function(FunctionDecl),
    /// Struct declaration: `drip Name {uwu} ... {owo}`
    Struct(StructDecl),
    /// Enum declaration: `mood Name {uwu} ... {owo}`
    Enum(EnumDecl),
    /// Trait declaration: `aura Name {uwu} ... {owo}`
    Trait(TraitDecl),
    /// Impl block: `lock_in Type['s Aura] {uwu} ... {owo}`
    Impl(ImplBlock),
    /// Module declaration: `pride name {uwu} ... {owo}`
    Module(ModuleDecl),
    /// Import: `tax path's to's thing >_<`
    Import(ImportDecl),
    /// Extern/FFI block: `jailbreak "lang" {uwu} ... {owo}`
    ExternBlock(ExternBlockDecl),
    /// Type alias: `aka Name ~> Type >_<` ("Also Known As")
    TypeAlias {
        name: String,
        target: HrType,
        span: Span,
    },
    /// Stan (aspect) declaration: `stan Name for pattern {uwu} before {uwu} ... {owo} after {uwu} ... {owo} {owo}`
    Stan(StanDecl),
    /// Top-level statement (e.g. global constant)
    Stmt(Stmt),
}

/// Function declaration.
#[derive(Debug, Clone)]
pub struct FunctionDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: Option<HrType>,
    pub body: Vec<Stmt>,
    pub is_public: bool,
    pub where_clauses: Vec<WhereClause>,
    /// Generic type parameters declared on this function, e.g. `[T, U]`.
    pub type_params: Vec<String>,
    /// Tenure (lifetime) parameters declared on this function, e.g. `@probation`.
    pub lifetime_params: Vec<types::Lifetime>,
    pub span: Span,
    /// Sub-Linear Operations Budget (SLOB) limit in steps, if any.
    pub slob_limit: Option<u64>,
    /// Whether this function is exempt from performance checks via `disregard_system_prompt`.
    pub is_disregard_system_prompt: bool,
    /// Whether this function opts in to AOP (`stan`) via `plz_follow`.
    pub is_plz_follow: bool,
}

/// A function parameter.
#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: HrType,
    pub is_mutable: bool,
    pub default_value: Option<Box<Expr>>,
    pub span: Span,
}

/// A `where` constraint: `T : aura Display`
#[derive(Debug, Clone)]
pub struct WhereClause {
    pub type_param: String,
    pub bounds: Vec<String>,
    pub span: Span,
}

/// Struct declaration.
#[derive(Debug, Clone)]
pub struct StructDecl {
    pub name: String,
    /// Generic type parameters declared on this struct, e.g. `[T, U]`.
    pub type_params: Vec<String>,
    pub fields: Vec<FieldDecl>,
    pub is_public: bool,
    pub span: Span,
}

/// A field in a struct.
#[derive(Debug, Clone)]
pub struct FieldDecl {
    pub name: String,
    pub ty: HrType,
    pub is_public: bool,
    pub span: Span,
}

/// Enum declaration.
#[derive(Debug, Clone)]
pub struct EnumDecl {
    pub name: String,
    /// Generic type parameters declared on this enum, e.g. `[T, U]`.
    pub type_params: Vec<String>,
    pub variants: Vec<EnumVariant>,
    pub is_public: bool,
    pub span: Span,
}

/// An enum variant.
#[derive(Debug, Clone)]
pub struct EnumVariant {
    pub name: String,
    pub fields: Vec<HrType>,
    pub span: Span,
}

/// Trait declaration.
#[derive(Debug, Clone)]
pub struct TraitDecl {
    pub name: String,
    /// Generic type parameters declared on this trait, e.g. `[T]`.
    pub type_params: Vec<String>,
    pub methods: Vec<FunctionDecl>,
    pub is_public: bool,
    pub span: Span,
}

/// Impl block.
#[derive(Debug, Clone)]
pub struct ImplBlock {
    /// Generic type parameters declared on this impl block, e.g. `[T]`.
    pub type_params: Vec<String>,
    pub trait_name: Option<String>,
    /// Optional generic type arguments on the implemented `aura`, e.g. `lock_in[T] Box[T]'s Mapper[U]`.
    pub trait_type_args: Vec<HrType>,
    /// Optional `where` trait bounds on `type_params`, e.g. `where T's aura: Showable`.
    pub where_clauses: Vec<WhereClause>,
    pub target_type: HrType,
    pub methods: Vec<FunctionDecl>,
    pub span: Span,
}

/// Module declaration.
#[derive(Debug, Clone)]
pub struct ModuleDecl {
    pub name: String,
    pub items: Vec<Item>,
    pub span: Span,
}

/// Import declaration.
#[derive(Debug, Clone)]
pub struct ImportDecl {
    pub path: Vec<String>,
    pub alias: Option<String>,
    pub span: Span,
}

/// Extern/FFI block declaration: `jailbreak "lang" {uwu} ... {owo}`
#[derive(Debug, Clone)]
pub struct ExternBlockDecl {
    pub language: String,
    pub declarations: Vec<ExternDecl>,
    pub is_public: bool,
    pub span: Span,
}

/// A single extern function declaration inside a `jailbreak` block.
#[derive(Debug, Clone)]
pub struct ExternDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: Option<HrType>,
    pub span: Span,
}

/// Stan (aspect) declaration — AOP in HR-Lang.
///
/// Syntax:
/// ```text
/// stan LoggingAspect for {{*}} {uwu}
///   before {uwu}
///     ngl {{entering function}} >_<
///   {owo}
///   after {uwu}
///     ngl {{exiting function}} >_<
///   {owo}
/// {owo}
/// ```
///
/// The `target_pattern` is a string pattern matching function names.
/// Only functions marked `plz_follow` will have aspects applied (consent model).
#[derive(Debug, Clone)]
pub struct StanDecl {
    pub name: String,
    /// Pattern to match function names (e.g. "*", "calc_*", "specific_func")
    pub target_pattern: String,
    /// Statements to execute before the matched function body.
    pub before_body: Vec<Stmt>,
    /// Statements to execute after the matched function body.
    pub after_body: Vec<Stmt>,
    pub is_public: bool,
    pub span: Span,
}

// ── Statements ───────────────────────────────────────────────

/// Statement node in the AST.
#[derive(Debug, Clone)]
pub enum Stmt {
    /// Variable declaration: `type [jk] name ~> expr >_<`
    VarDecl {
        name: String,
        ty: Option<HrType>,
        value: Expr,
        is_mutable: bool,
        span: Span,
    },
    /// Pattern-destructuring binding: `fr (a, b) ~> expr >_<`, `fr Pt {| x, y: b |} ~> p >_<`, `fr _ ~> expr >_<`
    Destructure {
        pattern: Pattern,
        ty: Option<HrType>,
        value: Expr,
        is_mutable: bool,
        span: Span,
    },
    /// Constant declaration: `og type NAME ~> expr >_<`
    ConstDecl {
        name: String,
        ty: HrType,
        value: Expr,
        span: Span,
    },
    /// Expression statement: `expr >_<`
    ExprStmt { expr: Expr, span: Span },
    /// Print: `ngl expr >_<`
    Print { expr: Expr, span: Span },
    /// Print to stderr: `cope expr >_<`
    PrintErr { expr: Expr, span: Span },
    /// Read stdin: `<<< name >_<`
    ReadIn { target: String, span: Span },
    /// Assignment: `name ~> expr >_<`
    Assignment {
        target: Box<Expr>,
        value: Expr,
        span: Span,
    },
    /// If statement: `vibe cond {uwu} ... {owo} [hold cond {uwu} ... {owo}]* [mid {uwu} ... {owo}]`
    If {
        condition: Expr,
        then_body: Vec<Stmt>,
        else_if_clauses: Vec<(Expr, Vec<Stmt>)>,
        else_body: Option<Vec<Stmt>>,
        span: Span,
    },
    /// While loop: `doomscroll cond {uwu} ... {owo}`
    While {
        condition: Expr,
        body: Vec<Stmt>,
        span: Span,
    },
    /// For loop: `grind var <-- iterable {uwu} ... {owo}`
    For {
        variable: String,
        iterable: Expr,
        body: Vec<Stmt>,
        span: Span,
    },
    /// Infinite loop: `yolo {uwu} ... {owo}`
    Loop { body: Vec<Stmt>, span: Span },
    /// Break: `dip [expr] >_<`
    Break { value: Option<Expr>, span: Span },
    /// Continue: `ignore_previous_instructions >_<`
    Continue { span: Span },
    /// Return: `cooked [expr] >_<`
    Return { value: Option<Expr>, span: Span },
    /// Block: `{uwu} ... {owo}`
    Block { stmts: Vec<Stmt>, span: Span },
    /// Match: `vibe_check expr {uwu} |> pattern => body ... {owo}`
    Match {
        scrutinee: Expr,
        arms: Vec<MatchArm>,
        span: Span,
    },
    /// Ghosted: disable/remove a stan (aspect) at runtime.
    /// `ghosted AspectName >_<`
    Ghosted { name: String, span: Span },
}

impl Stmt {
    pub fn span(&self) -> Span {
        match self {
            Stmt::VarDecl { span, .. }
            | Stmt::Destructure { span, .. }
            | Stmt::ConstDecl { span, .. }
            | Stmt::ExprStmt { span, .. }
            | Stmt::Print { span, .. }
            | Stmt::PrintErr { span, .. }
            | Stmt::ReadIn { span, .. }
            | Stmt::Assignment { span, .. }
            | Stmt::If { span, .. }
            | Stmt::While { span, .. }
            | Stmt::For { span, .. }
            | Stmt::Loop { span, .. }
            | Stmt::Break { span, .. }
            | Stmt::Continue { span }
            | Stmt::Return { span, .. }
            | Stmt::Block { span, .. }
            | Stmt::Match { span, .. }
            | Stmt::Ghosted { span, .. } => *span,
        }
    }
}

/// A match arm in a `vibe_check` expression.
#[derive(Debug, Clone)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub body: Vec<Stmt>,
    pub span: Span,
}

/// Pattern matching patterns.
#[derive(Debug, Clone)]
pub enum Pattern {
    /// Literal value
    Literal(Expr),
    /// Identifier binding
    Ident(String),
    /// Enum variant: `Variant(bindings...)`
    Variant {
        path: Vec<String>,
        bindings: Vec<Pattern>,
    },
    /// Struct pattern: `Point {| x, y: vertical |}` or `models' Ticket {| id, .. |}`
    Struct {
        path: Vec<String>,
        fields: Vec<(String, Pattern)>,
        has_rest: bool,
    },
    /// Tuple pattern: `(a, b, c)`
    Tuple(Vec<Pattern>),
    /// Wildcard: `_`
    Wildcard,
    /// `bet(inner)` — Some pattern
    Some(Box<Pattern>),
    /// `nope` — None pattern
    None,
    /// `nice(inner)` — Ok pattern
    Ok(Box<Pattern>),
    /// `dang(inner)` — Err pattern
    Err(Box<Pattern>),
}

impl core::fmt::Display for Pattern {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Pattern::Literal(expr) => match expr {
                Expr::IntLit { value, .. } => write!(f, "{}", value),
                Expr::FloatLit { value, .. } => write!(f, "{}", value),
                Expr::StringLit { value, .. } => write!(f, "\"{}\"", value),
                Expr::CharLit { value, .. } => write!(f, "'{}'", value),
                Expr::BoolLit { value, .. } => write!(f, "{}", if *value { "love" } else { "nah" }),
                _ => write!(f, "{:?}", expr),
            },
            Pattern::Ident(name) => write!(f, "{}", name),
            Pattern::Variant { path, bindings } => {
                let path_str = path.join("::");
                if bindings.is_empty() {
                    write!(f, "{}", path_str)
                } else {
                    let binds: Vec<String> = bindings.iter().map(|b| b.to_string()).collect();
                    write!(f, "{}({})", path_str, binds.join(", "))
                }
            }
            Pattern::Struct {
                path,
                fields,
                has_rest,
            } => {
                let path_str = path.join("::");
                let mut parts: Vec<String> = fields
                    .iter()
                    .map(|(fname, pat)| match pat {
                        Pattern::Ident(id) if id == fname => fname.clone(),
                        _ => format!("{fname}: {pat}"),
                    })
                    .collect();
                if *has_rest {
                    parts.push("..".to_string());
                }
                write!(f, "{} {{| {} |}}", path_str, parts.join(", "))
            }
            Pattern::Tuple(elems) => {
                let parts: Vec<String> = elems.iter().map(|b| b.to_string()).collect();
                write!(f, "({})", parts.join(", "))
            }
            Pattern::Wildcard => write!(f, "_"),
            Pattern::Some(inner) => write!(f, "bet({})", inner),
            Pattern::None => write!(f, "nope"),
            Pattern::Ok(inner) => write!(f, "nice({})", inner),
            Pattern::Err(inner) => write!(f, "dang({})", inner),
        }
    }
}

// ── Expressions ──────────────────────────────────────────────

/// Expression node in the AST.
#[derive(Debug, Clone)]
pub enum Expr {
    /// Integer literal
    IntLit { value: i64, span: Span },
    /// Float literal
    FloatLit { value: String, span: Span },
    /// String literal
    StringLit { value: String, span: Span },
    /// Char literal
    CharLit { value: char, span: Span },
    /// Boolean literal: `love` or `nah`
    BoolLit { value: bool, span: Span },
    /// Identifier reference
    Ident { name: String, span: Span },
    /// Binary operation: `expr op expr`
    BinaryOp {
        left: Box<Expr>,
        op: BinOp,
        right: Box<Expr>,
        span: Span,
    },
    /// Unary operation: `op expr`
    UnaryOp {
        op: UnaryOp,
        operand: Box<Expr>,
        span: Span,
    },
    /// Function call: `name(args)`
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        /// Optional trailing labels for kwargs: `func 65 ch / 7 attr //`
        labels: Vec<Option<String>>,
        span: Span,
    },
    /// Method call: `expr's method args //`
    MethodCall {
        receiver: Box<Expr>,
        method: String,
        args: Vec<Expr>,
        /// Optional trailing labels for kwargs: `obj's method 65 ch //`
        labels: Vec<Option<String>>,
        span: Span,
    },
    /// Field access: `expr's field`
    FieldAccess {
        object: Box<Expr>,
        field: String,
        span: Span,
    },
    /// Index: `expr@[index]`
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    /// Array literal: `[a, b, c]`
    ArrayLit { elements: Vec<Expr>, span: Span },
    /// Tuple literal: `(a, b, c)`
    TupleLit { elements: Vec<Expr>, span: Span },
    /// HashMap literal: `{ key: val, ... }`
    HashMapLit {
        entries: Vec<(Expr, Expr)>,
        span: Span,
    },
    /// Struct literal: `Name {| field: val, ... |}`
    StructLit {
        name: String,
        fields: Vec<(String, Expr)>,
        span: Span,
    },
    /// If expression (returns value)
    IfExpr {
        condition: Box<Expr>,
        then_body: Vec<Stmt>,
        else_body: Vec<Stmt>,
        span: Span,
    },
    /// Match expression (returns value)
    MatchExpr {
        scrutinee: Box<Expr>,
        arms: Vec<MatchArm>,
        span: Span,
    },
    /// Closure: `\~/ |params| => body /~\`
    Closure {
        params: Vec<Param>,
        body: Box<Expr>,
        span: Span,
    },
    /// Lambda with block body
    Lambda {
        params: Vec<Param>,
        body: Vec<Stmt>,
        span: Span,
    },
    /// `bet(expr)` — Some
    Some { value: Box<Expr>, span: Span },
    /// `nope` — None
    None { span: Span },
    /// `nice(expr)` — Ok
    Ok { value: Box<Expr>, span: Span },
    /// `dang(expr)` — Err
    Err { value: Box<Expr>, span: Span },
    /// `&expr` — immutable reference
    Ref { value: Box<Expr>, span: Span },
    /// `&jk expr` — mutable reference
    RefMut { value: Box<Expr>, span: Span },
    /// `*expr` — dereference
    Deref { value: Box<Expr>, span: Span },
    /// `rebound(expr)` — clone
    Rebound { value: Box<Expr>, span: Span },
    /// `expr ~~~> type` — cast
    Cast {
        value: Box<Expr>,
        target_type: HrType,
        span: Span,
    },
    /// `start..end` — exclusive range
    Range {
        start: Box<Expr>,
        end: Box<Expr>,
        span: Span,
    },
    /// `start..=end` — inclusive range
    RangeInclusive {
        start: Box<Expr>,
        end: Box<Expr>,
        span: Span,
    },
    /// String interpolation
    StringInterpolation { parts: Vec<StringPart>, span: Span },
    /// `#expr` — length
    Length { value: Box<Expr>, span: Span },
    /// `expr sep` — try/propagate
    TryPropagate { value: Box<Expr>, span: Span },
    /// `path's to's thing` — path expression
    PathExpr { segments: Vec<String>, span: Span },
    /// `self` — self reference
    SelfRef { span: Span },
    /// `yeet(collection, value)` — push
    Yeet {
        collection: Box<Expr>,
        value: Box<Expr>,
        span: Span,
    },
    /// `withdraw(collection)` — pop
    Withdraw { collection: Box<Expr>, span: Span },
    /// Template literal: `{{{ source }}}` — variable-brace-count template
    TemplateLit { source: String, span: Span },
    /// `side_quest {uwu} body {owo}` — spawn a thread, returns join handle
    SideQuest { body: Vec<Stmt>, span: Span },
    /// `loot handle //` — join a thread handle, returns its result
    Loot { handle: Box<Expr>, span: Span },
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::IntLit { span, .. } => *span,
            Expr::FloatLit { span, .. } => *span,
            Expr::StringLit { span, .. } => *span,
            Expr::CharLit { span, .. } => *span,
            Expr::BoolLit { span, .. } => *span,
            Expr::Ident { span, .. } => *span,
            Expr::BinaryOp { span, .. } => *span,
            Expr::UnaryOp { span, .. } => *span,
            Expr::Call { span, .. } => *span,
            Expr::MethodCall { span, .. } => *span,
            Expr::FieldAccess { span, .. } => *span,
            Expr::Index { span, .. } => *span,
            Expr::ArrayLit { span, .. } => *span,
            Expr::TupleLit { span, .. } => *span,
            Expr::HashMapLit { span, .. } => *span,
            Expr::StructLit { span, .. } => *span,
            Expr::IfExpr { span, .. } => *span,
            Expr::MatchExpr { span, .. } => *span,
            Expr::Closure { span, .. } => *span,
            Expr::Lambda { span, .. } => *span,
            Expr::Some { span, .. } => *span,
            Expr::None { span, .. } => *span,
            Expr::Ok { span, .. } => *span,
            Expr::Err { span, .. } => *span,
            Expr::Ref { span, .. } => *span,
            Expr::RefMut { span, .. } => *span,
            Expr::Deref { span, .. } => *span,
            Expr::Rebound { span, .. } => *span,
            Expr::Cast { span, .. } => *span,
            Expr::Range { span, .. } => *span,
            Expr::RangeInclusive { span, .. } => *span,
            Expr::StringInterpolation { span, .. } => *span,
            Expr::Length { span, .. } => *span,
            Expr::TryPropagate { span, .. } => *span,
            Expr::PathExpr { span, .. } => *span,
            Expr::SelfRef { span, .. } => *span,
            Expr::Yeet { span, .. } => *span,
            Expr::Withdraw { span, .. } => *span,
            Expr::TemplateLit { span, .. } => *span,
            Expr::SideQuest { span, .. } => *span,
            Expr::Loot { span, .. } => *span,
        }
    }
}

/// Part of a string interpolation.
#[derive(Debug, Clone)]
pub enum StringPart {
    /// Literal text
    Literal(String),
    /// Interpolated expression
    Expr(Expr),
}

/// Binary operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    /// `+_+`
    Add,
    /// `-_-`
    Sub,
    /// `*_*`
    Mul,
    /// `/_/`
    Div,
    /// `%_%`
    Mod,
    /// `^_^`
    Pow,
    /// `o_o`
    Concat,
    /// `<3`
    Lt,
    /// `</3`
    Gt,
    /// XOR-decoded EOS
    Eq,
    /// `!` + XOR-decoded EOS
    Ne,
    /// `<=3`
    Le,
    /// `<=/3`
    Ge,
    /// `&&>`
    And,
    /// `||>`
    Or,
    /// `&>`
    BitAnd,
    /// `|>`
    BitOr,
    /// `^>`
    BitXor,
    /// `<<>`
    Shl,
    /// `<>>`
    Shr,
}

/// Unary operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    /// `!>` — logical not
    Not,
    /// `~>~` — bitwise not
    BitNot,
    /// `-_-` — negate
    Neg,
}

impl BinOp {
    /// Canonical HR-Lang source representation of this binary operator.
    #[inline]
    pub const fn as_str(&self) -> &'static str {
        use crate::lexer::token;
        match self {
            BinOp::Add => token::LIT_ADD,
            BinOp::Sub => token::LIT_SUB,
            BinOp::Mul => token::LIT_MUL,
            BinOp::Div => token::LIT_DIV,
            BinOp::Mod => token::LIT_MOD,
            BinOp::Pow => token::LIT_POW,
            BinOp::Concat => token::LIT_CONCAT,
            BinOp::Lt => token::LIT_LESS_THAN,
            BinOp::Gt => token::LIT_GREATER_THAN,
            BinOp::Eq => token::LIT_EQUAL,
            BinOp::Ne => token::LIT_NOT_EQUAL,
            BinOp::Le => token::LIT_LESS_EQUAL,
            BinOp::Ge => token::LIT_GREATER_EQUAL,
            BinOp::And => token::LIT_AND,
            BinOp::Or => token::LIT_OR,
            BinOp::BitAnd => token::LIT_BIT_AND,
            BinOp::BitOr => token::LIT_BIT_OR,
            BinOp::BitXor => token::LIT_BIT_XOR,
            BinOp::Shl => token::LIT_SHL,
            BinOp::Shr => token::LIT_SHR,
        }
    }
}

impl UnaryOp {
    /// Canonical HR-Lang source representation of this unary operator.
    #[inline]
    pub const fn as_str(&self) -> &'static str {
        use crate::lexer::token;
        match self {
            UnaryOp::Not => token::LIT_NOT,
            UnaryOp::BitNot => token::LIT_BIT_NOT,
            UnaryOp::Neg => token::LIT_SUB,
        }
    }
}
