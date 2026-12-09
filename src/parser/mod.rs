pub mod expr;
mod expr_forms;
pub mod stmt;

/// Maximum nesting / chain depth enforced during parsing to prevent stack overflow DoS.
pub(crate) const MAX_RECURSION_DEPTH: usize = 256;

use alloc::{
    boxed::Box,
    collections::BTreeSet,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use core::cell::Cell;

use crate::{
    ast::{
        types::{HrType, Lifetime},
        MatchArm, Param, Pattern, WhereClause,
    },
    error::{ErrorKind, HrError, HrResult},
    lexer::token::{Token, TokenKind},
    span::Span,
};

static FALLBACK_EOF_TOKEN: Token = Token {
    kind: TokenKind::Eof,
    span: Span {
        line: 1,
        col: 1,
        start: 0,
        len: 0,
    },
};

/// Built-in module names that resolve without a `.hr` file on disk.
///
/// Single source of truth for the parser (possessive paths), the import
/// resolver (missing-file errors), and the language server.
pub const STDLIB_MODULES: &[&str] = &[
    "math", "str", "time", "process", "fmt", "net", "http", "log", "thread", "hr", "rx", "rizz",
    "filing", "sync", "pipeline", "std", "fax",
];

/// Returns true if `name` is a built-in stdlib module.
pub fn is_stdlib_module(name: &str) -> bool {
    STDLIB_MODULES.contains(&name)
}

/// The HR-Lang recursive-descent + Pratt parser.
pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    pub(crate) expected_call_ends: usize,
    pub(crate) in_condition: bool,
    pub(crate) declared_modules: BTreeSet<String>,
    pub(crate) depth: Cell<usize>,
    pub(crate) for_tmp_counter: usize,
}

pub(crate) struct RecursionGuard(*const Cell<usize>);

impl Drop for RecursionGuard {
    #[inline(always)]
    fn drop(&mut self) {
        // SAFETY: `RecursionGuard` is a non-escaping stack local inside a `&mut Parser` method
        // frame, so `self.0` stays live and unmoved until the guard drops on return.
        unsafe {
            let cell = &*self.0;
            cell.set(cell.get().saturating_sub(1));
        }
    }
}

// ── Token navigation ────────────────────────────────────────────

impl Parser {
    /// Creates a new parser from a token stream, synthesizing a trailing `Eof` token if absent.
    pub fn new(mut tokens: Vec<Token>) -> Self {
        if !tokens
            .last()
            .is_some_and(|t| matches!(t.kind, TokenKind::Eof))
        {
            let eof_span = tokens
                .last()
                .map(|t| {
                    Span::new(
                        t.span.line,
                        t.span.col + t.span.len,
                        t.span.start + t.span.len,
                        0,
                    )
                })
                .unwrap_or_else(|| Span::new(1, 1, 0, 0));
            tokens.push(Token {
                kind: TokenKind::Eof,
                span: eof_span,
            });
        }
        Self {
            tokens,
            pos: 0,
            expected_call_ends: 0,
            in_condition: false,
            declared_modules: BTreeSet::new(),
            depth: Cell::new(0),
            for_tmp_counter: 0,
        }
    }

    /// Current token (never panics — returns Eof if past end).
    #[inline(always)]
    pub(crate) fn current(&self) -> &Token {
        match self.tokens.get(self.pos).or_else(|| self.tokens.last()) {
            Some(tok) => tok,
            None => &FALLBACK_EOF_TOKEN,
        }
    }

    /// Peek at the token `offset` positions ahead.
    #[inline(always)]
    pub(crate) fn peek_ahead(&self, offset: usize) -> &Token {
        match self
            .tokens
            .get(self.pos + offset)
            .or_else(|| self.tokens.last())
        {
            Some(tok) => tok,
            None => &FALLBACK_EOF_TOKEN,
        }
    }

    /// Current token kind (convenience).
    #[inline(always)]
    pub(crate) fn current_kind(&self) -> &TokenKind {
        &self.current().kind
    }

    /// Advance and return the consumed token.
    #[inline(always)]
    pub(crate) fn advance(&mut self) -> &Token {
        let tok = self.pos;
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        &self.tokens[tok]
    }

    /// True when we've reached the end of input.
    #[inline(always)]
    pub(crate) fn at_end(&self) -> bool {
        matches!(self.current_kind(), TokenKind::Eof)
    }

    /// Current span.
    #[inline(always)]
    pub(crate) fn current_span(&self) -> Span {
        self.current().span
    }

    /// Check whether the current token is `kind`.
    #[inline(always)]
    pub(crate) fn check(&self, kind: &TokenKind) -> bool {
        discriminant_eq(self.current_kind(), kind)
    }

    /// Consume the current token if it matches `kind`, returning `true`.
    #[inline(always)]
    pub(crate) fn match_tok(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    /// Consume the current token if it matches, else return an error (zero `Token` clone).
    #[inline(always)]
    pub(crate) fn expect_unit(&mut self, kind: &TokenKind) -> HrResult<()> {
        if self.check(kind) {
            self.advance();
            Ok(())
        } else {
            Err(self.error_expected(kind.display_name()))
        }
    }

    /// Consume the current token if it matches, else return an error.
    #[inline]
    pub(crate) fn expect(&mut self, kind: &TokenKind) -> HrResult<Token> {
        if self.check(kind) {
            Ok(self.advance().clone())
        } else {
            Err(self.error_expected(kind.display_name()))
        }
    }

    /// Expect a `>_<` statement terminator.
    #[inline(always)]
    pub(crate) fn expect_terminator(&mut self) -> HrResult<()> {
        self.expect_unit(&TokenKind::Terminator)
    }

    /// Expect an identifier and return its name.
    ///
    /// Also accepts `me` and `my` as identifiers — they are only special
    /// in expression position (where `parse_self_ref` / `parse_my_access`
    /// handle them). In binding positions (variable names, parameter names,
    /// field names, etc.) they act as regular identifiers.
    #[inline]
    pub(crate) fn expect_ident(&mut self) -> HrResult<(String, Span)> {
        let span = self.current_span();
        if self.pos + 1 < self.tokens.len() {
            let taken = match &mut self.tokens[self.pos].kind {
                TokenKind::Ident(name) => Some(core::mem::take(name)),
                TokenKind::SelfKw => Some(crate::lexer::token::KW_ME.to_string()),
                TokenKind::MyKw => Some(crate::lexer::token::KW_MY.to_string()),
                TokenKind::Mid => Some(crate::lexer::token::KW_MID.to_string()),
                _ => None,
            };
            if let Some(ident) = taken {
                self.pos += 1;
                return Ok((ident, span));
            }
        }
        Err(self.error_expected("identifier"))
    }

    /// Expect a `{uwu}` block open.
    #[inline(always)]
    pub(crate) fn expect_block_open(&mut self) -> HrResult<()> {
        self.expect_unit(&TokenKind::BlockOpen)
    }

    /// Expect a `{owo}` block close.
    #[inline(always)]
    pub(crate) fn expect_block_close(&mut self) -> HrResult<()> {
        self.expect_unit(&TokenKind::BlockClose)
    }

    /// Check and increment the parser recursion depth (limit: `MAX_RECURSION_DEPTH`).
    #[inline(always)]
    pub(crate) fn check_recursion(&self) -> HrResult<RecursionGuard> {
        let cur = self.depth.get();
        if cur >= MAX_RECURSION_DEPTH {
            return Err(self.recursion_limit_err());
        }
        self.depth.set(cur + 1);
        Ok(RecursionGuard(&raw const self.depth))
    }

    /// Bounds flat left-associative infix/postfix chain length against `MAX_RECURSION_DEPTH`
    /// without inflating `self.depth` for sibling right-hand operands or call arguments (which
    /// sit at `self.depth + 1` in the AST rather than beneath all prior left-spine nodes).
    #[inline(always)]
    pub(crate) fn check_chain_step(&self, steps: &mut usize) -> HrResult<()> {
        *steps = steps.saturating_add(1);
        if self.depth.get().saturating_add(*steps) > MAX_RECURSION_DEPTH {
            return Err(self.recursion_limit_err());
        }
        Ok(())
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn recursion_limit_err(&self) -> Vec<HrError> {
        vec![HrError::new(
            ErrorKind::Parse,
            format!(
                "🤯 Maximum recursion depth ({MAX_RECURSION_DEPTH}) exceeded during parsing! Parser is getting dizzy. 🌀"
            ),
            Some(self.current_span()),
        )]
    }
}

// ── Error helpers ───────────────────────────────────────────────

impl Parser {
    /// Build a "expected X, found Y" parse error.
    pub(crate) fn error_expected(&self, expected: &str) -> Vec<HrError> {
        let tok = self.current();
        let found = tok.kind.display_name();
        let span = tok.span;
        vec![HrError::new(
            ErrorKind::Parse,
            format!(
                "💀 Expected {expected}, found {found} on line {}, col {}",
                span.line, span.col
            ),
            Some(span),
        )
        .with_hint(format!(
            "I was looking for {expected} but got {found} instead. Awkward."
        ))]
    }

    /// Build a generic parse error at the current position.
    pub(crate) fn error_msg(&self, msg: impl Into<String>) -> Vec<HrError> {
        vec![HrError::new(
            ErrorKind::Parse,
            msg,
            Some(self.current_span()),
        )]
    }
}

// ── Type parsing ────────────────────────────────────────────────

impl Parser {
    /// Parse a type annotation, including optional generic parameters.
    /// e.g. `Stack[d-_-b]`, `HashMap[$_$, d-_-b]`, `T`
    pub(crate) fn parse_type(&mut self) -> HrResult<HrType> {
        let _guard = self.check_recursion()?;
        let base = self.parse_base_type()?;
        // Check for generic args: `Name[T, U]`
        if let HrType::Named(ref name) = base {
            if self.check(&TokenKind::LBracket) {
                let name = name.clone();
                self.advance(); // consume `[`
                let mut args = Vec::new();
                while !self.check(&TokenKind::RBracket) && !self.at_end() {
                    args.push(self.parse_type()?);
                    if !self.match_tok(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::RBracket)?;
                return Ok(HrType::Generic(name, args));
            }
        }
        Ok(base)
    }

    fn parse_base_type(&mut self) -> HrResult<HrType> {
        match self.current_kind() {
            TokenKind::TypeInt => {
                self.advance();
                Ok(HrType::Int)
            }
            TokenKind::TypeFloat => {
                self.advance();
                Ok(HrType::Float)
            }
            TokenKind::Vibes => {
                self.advance();
                Ok(HrType::Bool)
            }
            TokenKind::TypeStr => {
                self.advance();
                Ok(HrType::Str)
            }
            TokenKind::TypeChar => {
                self.advance();
                Ok(HrType::Char)
            }
            TokenKind::TypeVoid => {
                self.advance();
                Ok(HrType::Void)
            }
            TokenKind::SelfKw => {
                self.advance();
                Ok(HrType::SelfType)
            }
            TokenKind::Ref => {
                self.advance();
                let lifetime = self.try_parse_tenure();
                let inner = self.parse_type()?;
                Ok(HrType::Ref(Box::new(inner), lifetime))
            }
            TokenKind::RefMut => {
                self.advance();
                let lifetime = self.try_parse_tenure();
                let inner = self.parse_type()?;
                Ok(HrType::RefMut(Box::new(inner), lifetime))
            }
            TokenKind::LBracket => {
                self.advance();
                let elem = self.parse_type()?;
                self.expect(&TokenKind::RBracket)?;
                Ok(HrType::Array(Box::new(elem)))
            }
            TokenKind::LParen => {
                self.advance();
                let mut types = Vec::new();
                while !self.check(&TokenKind::RParen) && !self.at_end() {
                    types.push(self.parse_type()?);
                    if !self.match_tok(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::RParen)?;
                Ok(HrType::Tuple(types))
            }
            TokenKind::Pipe => {
                self.advance(); // consume opening `|` of function type `|T1, T2| ~> R` or `|| ~> R`
                let mut params = Vec::new();
                let is_empty = self.check(&TokenKind::Pipe)
                    && matches!(self.peek_ahead(1).kind, TokenKind::Assign);
                if !is_empty {
                    loop {
                        params.push(self.parse_type()?);
                        if !self.match_tok(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                self.expect(&TokenKind::Pipe)?;
                self.expect(&TokenKind::Assign)?;
                let ret = self.parse_type()?;
                Ok(HrType::Function(params, Box::new(ret)))
            }
            TokenKind::Ident(name) => {
                if let Some(int_kind) = crate::ast::types::IntKind::from_name(name) {
                    self.advance();
                    return Ok(HrType::SizedInt(int_kind));
                }
                let name = name.clone();
                self.advance();
                // Note: generic args `Name[T]` are handled by parse_type() after this returns
                Ok(HrType::Named(name))
            }
            _ => Err(self.error_expected("type")),
        }
    }

    /// Try to consume a `@name` tenure (lifetime) token.
    /// Returns `Some(Lifetime)` if the current token is a `Tenure`, otherwise `None`.
    fn try_parse_tenure(&mut self) -> Option<Lifetime> {
        let name = match self.current_kind() {
            TokenKind::Tenure(name) => Some(name.clone()),
            _ => None,
        }?;
        self.advance();
        Some(Lifetime::new(name))
    }

    /// Parse zero or more tenure (lifetime) parameters before function name.
    /// Syntax: `@probation @fulltime` (space-separated tenure annotations)
    pub(crate) fn parse_tenure_params(&mut self) -> Vec<Lifetime> {
        let mut params = Vec::new();
        while let Some(lt) = self.try_parse_tenure() {
            params.push(lt);
        }
        params
    }

    /// Parse optional generic type parameters: `[T, U, V]`
    /// Used in declarations: `cook swap[T] |...|`, `drip Stack[T] {uwu} ... {owo}`
    pub(crate) fn parse_type_params(&mut self) -> HrResult<Vec<String>> {
        if !self.check(&TokenKind::LBracket) {
            return Ok(vec![]);
        }
        self.advance(); // consume `[`
        let mut params = Vec::new();
        while !self.check(&TokenKind::RBracket) && !self.at_end() {
            let (name, _) = self.expect_ident()?;
            params.push(name);
            if !self.match_tok(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBracket)?;
        Ok(params)
    }
}

// ── Pattern parsing ─────────────────────────────────────────────

impl Parser {
    /// Parse a match pattern.
    pub(crate) fn parse_pattern(&mut self) -> HrResult<Pattern> {
        let _guard = self.check_recursion()?;
        match self.current_kind() {
            TokenKind::Ident(name) if name == "_" => {
                self.advance();
                Ok(Pattern::Wildcard)
            }
            TokenKind::Bet => {
                self.advance();
                self.expect(&TokenKind::LParen)?;
                let inner = self.parse_pattern()?;
                self.expect(&TokenKind::RParen)?;
                Ok(Pattern::Some(Box::new(inner)))
            }
            TokenKind::Nope => {
                self.advance();
                Ok(Pattern::None)
            }
            TokenKind::Nice => {
                self.advance();
                self.expect(&TokenKind::LParen)?;
                let inner = self.parse_pattern()?;
                self.expect(&TokenKind::RParen)?;
                Ok(Pattern::Ok(Box::new(inner)))
            }
            TokenKind::Dang => {
                self.advance();
                self.expect(&TokenKind::LParen)?;
                let inner = self.parse_pattern()?;
                self.expect(&TokenKind::RParen)?;
                Ok(Pattern::Err(Box::new(inner)))
            }
            TokenKind::LParen => {
                self.advance();
                let mut pats = Vec::new();
                while !self.check(&TokenKind::RParen) && !self.at_end() {
                    pats.push(self.parse_pattern()?);
                    if !self.match_tok(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::RParen)?;
                Ok(Pattern::Tuple(pats))
            }
            TokenKind::Sub => {
                let span = self.current_span();
                self.advance();
                match self.current_kind().clone() {
                    TokenKind::IntLit(n) if n != i64::MIN => {
                        self.advance();
                        Ok(Pattern::Literal(crate::ast::Expr::IntLit {
                            value: -n,
                            span,
                        }))
                    }
                    TokenKind::FloatLit(f) => {
                        self.advance();
                        Ok(Pattern::Literal(crate::ast::Expr::FloatLit {
                            value: format!("-{f}"),
                            span,
                        }))
                    }
                    _ => Err(self.error_expected("numeric literal after '-_-' in pattern")),
                }
            }
            TokenKind::IntLit(_)
            | TokenKind::FloatLit(_)
            | TokenKind::StringLit(_)
            | TokenKind::CharLit(_)
            | TokenKind::Love
            | TokenKind::Nah => {
                let lit_expr = self.parse_literal_for_pattern()?;
                Ok(Pattern::Literal(lit_expr))
            }
            TokenKind::TypeChar => {
                let span = self.current_span();
                self.advance();
                Ok(Pattern::Literal(crate::ast::Expr::CharLit {
                    value: '.',
                    span,
                }))
            }
            TokenKind::Ident(_) => {
                let (name, _span) = self.expect_ident()?;
                // Check for variant pattern: Ident(bindings)
                if self.check(&TokenKind::LParen) {
                    self.advance();
                    let mut bindings = Vec::new();
                    while !self.check(&TokenKind::RParen) && !self.at_end() {
                        bindings.push(self.parse_pattern()?);
                        if !self.match_tok(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(&TokenKind::RParen)?;
                    Ok(Pattern::Variant {
                        path: vec![name],
                        bindings,
                    })
                } else if self.check(&TokenKind::StructLitOpen) {
                    self.parse_struct_pattern(vec![name])
                } else if self.check(&TokenKind::Possessive) {
                    // Path pattern: Module's Variant(bindings) or Module's Struct {| fields |}
                    let mut path = vec![name];
                    while self.match_tok(&TokenKind::Possessive) {
                        let (seg, _) = self.expect_ident()?;
                        path.push(seg);
                    }
                    if self.check(&TokenKind::LParen) {
                        self.advance();
                        let mut bindings = Vec::new();
                        while !self.check(&TokenKind::RParen) && !self.at_end() {
                            bindings.push(self.parse_pattern()?);
                            if !self.match_tok(&TokenKind::Comma) {
                                break;
                            }
                        }
                        self.expect(&TokenKind::RParen)?;
                        Ok(Pattern::Variant { path, bindings })
                    } else if self.check(&TokenKind::StructLitOpen) {
                        self.parse_struct_pattern(path)
                    } else {
                        // Just a path with no bindings
                        Ok(Pattern::Variant {
                            path,
                            bindings: vec![],
                        })
                    }
                } else {
                    // Simple identifier binding
                    Ok(Pattern::Ident(name))
                }
            }
            _ => Err(self.error_expected("pattern")),
        }
    }

    /// Parses `{| field: pat, shorthand, .. |}` (struct patterns and brace-delimited variant patterns).
    fn parse_struct_pattern(&mut self, path: Vec<String>) -> HrResult<Pattern> {
        self.advance(); // consume `{|`
        let mut fields = Vec::new();
        let mut has_rest = false;
        while !self.check(&TokenKind::StructLitClose) && !self.at_end() {
            if self.match_tok(&TokenKind::RangeExcl) {
                has_rest = true;
                self.match_tok(&TokenKind::Comma);
                break;
            }
            if matches!(self.current_kind(), TokenKind::Ident(_))
                && self.peek_ahead(1).kind == TokenKind::Colon
            {
                let (field_name, _) = self.expect_ident()?;
                self.expect(&TokenKind::Colon)?;
                let pat = self.parse_pattern()?;
                fields.push((field_name, pat));
            } else if matches!(self.current_kind(), TokenKind::Ident(n) if n != "_")
                && !matches!(
                    self.peek_ahead(1).kind,
                    TokenKind::LParen | TokenKind::StructLitOpen | TokenKind::Possessive
                )
            {
                let (field_name, _) = self.expect_ident()?;
                fields.push((field_name.clone(), Pattern::Ident(field_name)));
            } else {
                let pat = self.parse_pattern()?;
                fields.push((String::new(), pat));
            }
            if !self.match_tok(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::StructLitClose)?;
        Ok(Pattern::Struct {
            path,
            fields,
            has_rest,
        })
    }

    /// Parse a literal expression for use in a pattern context.
    fn parse_literal_for_pattern(&mut self) -> HrResult<crate::ast::Expr> {
        use crate::ast::Expr;
        let tok = self.current().clone();
        match &tok.kind {
            TokenKind::IntLit(v) => {
                let v = *v;
                self.advance();
                Ok(Expr::IntLit {
                    value: v,
                    span: tok.span,
                })
            }
            TokenKind::FloatLit(v) => {
                let v = v.clone();
                self.advance();
                Ok(Expr::FloatLit {
                    value: v,
                    span: tok.span,
                })
            }
            TokenKind::StringLit(v) => {
                let v = v.clone();
                self.advance();
                Ok(Expr::StringLit {
                    value: v,
                    span: tok.span,
                })
            }
            TokenKind::CharLit(v) => {
                let v = *v;
                self.advance();
                Ok(Expr::CharLit {
                    value: v,
                    span: tok.span,
                })
            }
            TokenKind::Love => {
                self.advance();
                Ok(Expr::BoolLit {
                    value: true,
                    span: tok.span,
                })
            }
            TokenKind::Nah => {
                self.advance();
                Ok(Expr::BoolLit {
                    value: false,
                    span: tok.span,
                })
            }
            _ => Err(self.error_expected("literal")),
        }
    }
}

// ── Function param parsing ──────────────────────────────────────

impl Parser {
    /// Parse pipe-delimited parameters: `|Type name, Type name|`
    pub(crate) fn parse_pipe_params(&mut self) -> HrResult<Vec<Param>> {
        self.expect(&TokenKind::Pipe)?;
        let mut params = Vec::new();
        let is_empty_params = self.check(&TokenKind::Pipe)
            && matches!(
                self.peek_ahead(1).kind,
                TokenKind::BlockOpen
                    | TokenKind::FatArrow
                    | TokenKind::Where
                    | TokenKind::Terminator
                    | TokenKind::Assign
                    | TokenKind::Eof
            );
        if !is_empty_params {
            loop {
                let param = self.parse_single_param()?;
                params.push(param);
                if !self.match_tok(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::Pipe)?;
        Ok(params)
    }

    /// Parse a single parameter: `[jk] Type name` or `self`
    fn parse_single_param(&mut self) -> HrResult<Param> {
        let span = self.current_span();

        // Handle `self` keyword
        if self.check(&TokenKind::SelfKw) {
            self.advance();
            return Ok(Param {
                name: "self".to_string(),
                ty: HrType::SelfType,
                is_mutable: true,
                default_value: None,
                span,
            });
        }

        // Handle `&self`, `&jk self`, `&@tenure self`, `&jk @tenure self`
        if self.check(&TokenKind::Ref) || self.check(&TokenKind::RefMut) {
            let is_mut = self.check(&TokenKind::RefMut);
            self.advance();
            let lifetime = self.try_parse_tenure();
            if self.check(&TokenKind::SelfKw) {
                self.advance();
                let ty = if is_mut {
                    HrType::RefMut(Box::new(HrType::SelfType), lifetime)
                } else {
                    HrType::Ref(Box::new(HrType::SelfType), lifetime)
                };
                return Ok(Param {
                    name: "self".to_string(),
                    ty,
                    is_mutable: is_mut,
                    default_value: None,
                    span,
                });
            }
            // Parse ref target type + parameter name (supporting typed `&Type me` and `&jk Type me`)
            let inner = self.parse_type()?;
            let ty = if is_mut {
                HrType::RefMut(Box::new(inner), lifetime)
            } else {
                HrType::Ref(Box::new(inner), lifetime)
            };
            if self.check(&TokenKind::SelfKw) {
                self.advance();
                return Ok(Param {
                    name: crate::middle::PARAM_SELF.to_string(),
                    ty,
                    is_mutable: is_mut,
                    default_value: None,
                    span,
                });
            }
            let (name, _) = self.expect_ident()?;
            let default_value = if self.match_tok(&TokenKind::Lowkey) {
                Some(Box::new(self.parse_expr()?))
            } else {
                None
            };
            return Ok(Param {
                name,
                ty,
                is_mutable: false,
                default_value,
                span,
            });
        }

        let is_mutable = self.match_tok(&TokenKind::Jk);
        let ty = self.parse_type()?;
        let (name, _) = self.expect_ident()?;
        // Check for default value: `lowkey expr`
        let default_value = if self.match_tok(&TokenKind::Lowkey) {
            Some(Box::new(self.parse_expr()?))
        } else {
            None
        };
        Ok(Param {
            name,
            ty,
            is_mutable,
            default_value,
            span,
        })
    }

    /// Parse an optional where clause:
    ///   `where T's aura: Bound [+_+ Bound]* [, U's aura: Bound]*`
    pub(crate) fn parse_where_clauses(&mut self) -> HrResult<Vec<WhereClause>> {
        let mut clauses = Vec::new();
        if !self.match_tok(&TokenKind::Where) {
            return Ok(clauses);
        }
        loop {
            let span = self.current_span();
            let (type_param, _) = self.expect_ident()?;
            self.expect(&TokenKind::Possessive)?;
            self.expect(&TokenKind::Aura)?;
            self.expect(&TokenKind::Colon)?;
            let mut bounds = Vec::new();
            let (bound, _) = self.expect_ident()?;
            bounds.push(bound);
            while self.match_tok(&TokenKind::Add) {
                let (bound, _) = self.expect_ident()?;
                bounds.push(bound);
            }
            clauses.push(WhereClause {
                type_param,
                bounds,
                span,
            });
            if !self.match_tok(&TokenKind::Comma) {
                break;
            }
        }
        Ok(clauses)
    }

    /// Parse a match arm: `|> pattern => body xD `
    pub(crate) fn parse_match_arm(&mut self) -> HrResult<MatchArm> {
        let span = self.current_span();
        self.expect(&TokenKind::BitwiseOr)?; // `|>`
        let pattern = self.parse_pattern()?;
        self.expect(&TokenKind::FatArrow)?; // `=>`
        let body = self.parse_match_arm_body()?;
        self.expect(&TokenKind::MatchArmEnd)?; // `xD`
        Ok(MatchArm {
            pattern,
            body,
            span,
        })
    }

    /// Parse the body of a match arm (statements until `xD`).
    fn parse_match_arm_body(&mut self) -> HrResult<Vec<crate::ast::Stmt>> {
        let mut stmts = Vec::new();
        while !self.check(&TokenKind::MatchArmEnd) && !self.at_end() {
            stmts.push(self.parse_statement()?);
        }
        Ok(stmts)
    }
}

/// Compare two `TokenKind` values by discriminant (ignoring payloads).
fn discriminant_eq(a: &TokenKind, b: &TokenKind) -> bool {
    core::mem::discriminant(a) == core::mem::discriminant(b)
}

// ── Public entry point ──────────────────────────────────────────

/// Parse a token stream into a `Program`.
pub fn parse(tokens: Vec<Token>) -> HrResult<crate::ast::Program> {
    let mut parser = Parser::new(tokens);
    parser.parse_program()
}

#[cfg(test)]
mod tests;
