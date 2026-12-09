use alloc::{
    boxed::Box,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use super::{is_stdlib_module, Parser};
use crate::{
    ast::{BinOp, Expr, UnaryOp},
    error::HrResult,
    lexer::token::TokenKind,
    span::Span,
};

/// Desugar target for the `67` memory-peek intrinsic (`67 <addr>`).
pub(super) const FN_MEM_READ_U16: &str = "hr_memory_read_u16";
/// Desugar target for the `1337` memory-poke intrinsic (`<addr> 1337 <val>`).
const FN_MEM_WRITE_U16: &str = "hr_memory_write_u16";

/// Integer opcode that, in operator position, denotes the `67` memory-peek
/// intrinsic. In value position it is an ordinary integer literal.
pub(super) const MEM_PEEK_OPCODE: i64 = 67;
/// Integer opcode that, in operator position, denotes the `1337` memory-poke
/// intrinsic. In value position it is an ordinary integer literal.
pub(super) const MEM_POKE_OPCODE: i64 = 1337;

/// Operator precedence levels (lower number = tighter binding).
/// Matches the spec §5 precedence table (highest → lowest).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub(super) enum Prec {
    None = 0,
    MemWrite = 1,        // <addr> 1337 <val> (loosest binding, statement-like)
    LogicalOr = 2,       // ||>
    LogicalAnd = 3,      // &&>
    Equality = 4,        // EOS equality / inequality
    Comparison = 5,      // <3, </3, <=3, <=/3
    BitOr = 6,           // |>
    BitXor = 7,          // ^>
    BitAnd = 8,          // &>
    Shift = 9,           // <<>, <>>
    Additive = 10,       // +_+, -_-, o_o
    Multiplicative = 11, // *_*, /_/, %_%
    Power = 12,          // ^_^ (right-assoc)
    Unary = 13,          // 67, !>, ~>~, &, &jk, *, -_-, #, rebound
    Postfix = 14,        // 's, ', @, / .. //, //, sep, ~~~>
}

/// Map a token to its infix precedence (if it is an infix operator).
fn infix_precedence(kind: &TokenKind) -> Option<Prec> {
    match kind {
        TokenKind::IntLit(v) if *v == MEM_POKE_OPCODE => Some(Prec::MemWrite),
        TokenKind::LogicalOr => Some(Prec::LogicalOr),
        TokenKind::LogicalAnd => Some(Prec::LogicalAnd),
        TokenKind::Equal | TokenKind::NotEqual => Some(Prec::Equality),
        TokenKind::LessThan
        | TokenKind::GreaterThan
        | TokenKind::LessEqual
        | TokenKind::GreaterEqual => Some(Prec::Comparison),
        TokenKind::BitwiseOr => Some(Prec::BitOr),
        TokenKind::BitwiseXor => Some(Prec::BitXor),
        TokenKind::BitwiseAnd => Some(Prec::BitAnd),
        TokenKind::ShiftLeft | TokenKind::ShiftRight => Some(Prec::Shift),
        TokenKind::Add | TokenKind::Sub | TokenKind::Concat => Some(Prec::Additive),
        TokenKind::Mul | TokenKind::Div | TokenKind::Mod => Some(Prec::Multiplicative),
        TokenKind::Pow => Some(Prec::Power),
        TokenKind::Possessive => Some(Prec::Postfix),
        TokenKind::At => Some(Prec::Postfix),
        TokenKind::Cast => Some(Prec::Postfix),
        TokenKind::TryPropagate => Some(Prec::Postfix),
        TokenKind::RangeExcl | TokenKind::RangeIncl => Some(Prec::Additive),
        _ => None,
    }
}

/// Map a token to its BinOp.
fn token_to_binop(kind: &TokenKind) -> Option<BinOp> {
    match kind {
        TokenKind::Add => Some(BinOp::Add),
        TokenKind::Sub => Some(BinOp::Sub),
        TokenKind::Mul => Some(BinOp::Mul),
        TokenKind::Div => Some(BinOp::Div),
        TokenKind::Mod => Some(BinOp::Mod),
        TokenKind::Pow => Some(BinOp::Pow),
        TokenKind::Concat => Some(BinOp::Concat),
        TokenKind::LessThan => Some(BinOp::Lt),
        TokenKind::GreaterThan => Some(BinOp::Gt),
        TokenKind::Equal => Some(BinOp::Eq),
        TokenKind::NotEqual => Some(BinOp::Ne),
        TokenKind::LessEqual => Some(BinOp::Le),
        TokenKind::GreaterEqual => Some(BinOp::Ge),
        TokenKind::LogicalAnd => Some(BinOp::And),
        TokenKind::LogicalOr => Some(BinOp::Or),
        TokenKind::BitwiseAnd => Some(BinOp::BitAnd),
        TokenKind::BitwiseOr => Some(BinOp::BitOr),
        TokenKind::BitwiseXor => Some(BinOp::BitXor),
        TokenKind::ShiftLeft => Some(BinOp::Shl),
        TokenKind::ShiftRight => Some(BinOp::Shr),
        _ => None,
    }
}

/// Is this operator right-associative?
fn is_right_assoc(kind: &TokenKind) -> bool {
    matches!(kind, TokenKind::Pow)
}

// ── Expression parsing ──────────────────────────────────────────

impl Parser {
    /// Parse an expression with the given minimum precedence (Pratt entry).
    pub(crate) fn parse_expr(&mut self) -> HrResult<Expr> {
        self.parse_expr_prec(Prec::None)
    }

    /// Pratt parser core: parse expressions at or above `min_prec`.
    pub(super) fn parse_expr_prec(&mut self, min_prec: Prec) -> HrResult<Expr> {
        let _guard = self.check_recursion()?;
        let mut left = self.parse_prefix()?;
        left = self.parse_postfix(left)?;
        let mut chain_steps: usize = 0;

        loop {
            let kind = self.current_kind();
            let prec = match infix_precedence(kind) {
                Some(p) if p > min_prec || (p == min_prec && is_right_assoc(kind)) => p,
                Some(p) if p == min_prec => break,
                Some(_) => break,
                None => break,
            };

            self.check_chain_step(&mut chain_steps)?;
            left = self.parse_infix(left, prec)?;
            left = self.parse_postfix(left)?;
        }
        Ok(left)
    }

    /// Parse a prefix / atom expression.
    fn parse_prefix(&mut self) -> HrResult<Expr> {
        match self.current_kind() {
            &TokenKind::IntLit(v) => self.parse_int_lit_or_mem_peek(v),
            TokenKind::FloatLit(_) => self.parse_float_lit(),
            TokenKind::StringLit(_) => self.parse_string_lit(),
            TokenKind::TemplateLit(_) => self.parse_template_lit(),
            TokenKind::CharLit(_) => self.parse_char_lit(),
            TokenKind::TypeChar => {
                let span = self.current_span();
                self.advance();
                Ok(Expr::CharLit { value: '.', span })
            }
            TokenKind::Love => self.parse_bool_lit(true),
            TokenKind::Nah => self.parse_bool_lit(false),
            TokenKind::Nope => self.parse_none_lit(),
            TokenKind::Bet => self.parse_some_expr(),
            TokenKind::Nice => self.parse_ok_expr(),
            TokenKind::Dang => self.parse_err_expr(),
            TokenKind::Ident(_) | TokenKind::Mid => self.parse_ident_or_path(),
            TokenKind::SelfKw => self.parse_self_ref(),
            TokenKind::MyKw => self.parse_my_access(),
            TokenKind::LParen => self.parse_paren_or_tuple(),
            TokenKind::LBracket => self.parse_array_lit(),
            TokenKind::StructLitOpen => self.parse_hashmap_lit(),
            TokenKind::ClosureOpen => self.parse_closure(),
            TokenKind::LogicalNot => self.parse_unary(UnaryOp::Not),
            TokenKind::BitwiseNot => self.parse_unary(UnaryOp::BitNot),
            TokenKind::Sub => self.parse_unary(UnaryOp::Neg),
            TokenKind::Ref => self.parse_ref_expr(false),
            TokenKind::RefMut => self.parse_ref_expr(true),
            TokenKind::Deref => self.parse_deref_expr(),
            TokenKind::Hash => self.parse_length_expr(),
            TokenKind::Rebound => self.parse_rebound_expr(),
            TokenKind::Vibe => self.parse_if_expr(),
            TokenKind::VibeCheck => self.parse_match_expr(),
            TokenKind::BlockOpen => self.parse_block_expr(),
            TokenKind::Yeet => self.parse_yeet_expr(),
            TokenKind::Withdraw => self.parse_withdraw_expr(),
            TokenKind::SideQuest => self.parse_delegate_expr(),
            TokenKind::Loot => self.parse_debrief_expr(),
            _ => Err(self.error_expected("expression")),
        }
    }

    /// Parse postfix operators: function call, try `sep`, cast `~~~>`.
    fn parse_postfix(&mut self, mut expr: Expr) -> HrResult<Expr> {
        let mut chain_steps: usize = 0;
        loop {
            // Zero-arg call: `func //` — only at the top level (not inside
            // another call's arguments). Inside a call, `//` always terminates
            // the enclosing call. For nested zero-arg calls as arguments,
            // the args-with-// path handles them naturally.
            if Self::can_be_callee(&expr)
                && self.check(&TokenKind::CallEnd)
                && self.count_call_ends_ahead() > self.expected_call_ends
            {
                self.check_chain_step(&mut chain_steps)?;
                let span = expr.span();
                self.advance();
                expr = Expr::Call {
                    callee: Box::new(expr),
                    args: vec![],
                    labels: vec![],
                    span,
                };
                continue;
            }

            if Self::can_be_callee(&expr)
                && self.is_start_of_expr()
                && self.count_call_ends_ahead() > self.expected_call_ends
            {
                self.check_chain_step(&mut chain_steps)?;
                let (args, labels) = self.parse_call_args()?;
                let span = expr.span();
                expr = Expr::Call {
                    callee: Box::new(expr),
                    args,
                    labels,
                    span,
                };
                continue;
            }

            if matches!(self.current_kind(), TokenKind::TryPropagate) {
                self.check_chain_step(&mut chain_steps)?;
                let span = self.current_span();
                self.advance();
                expr = Expr::TryPropagate {
                    value: Box::new(expr),
                    span,
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    /// Parse an infix expression (binary op, access, index, range, cast, assign).
    fn parse_infix(&mut self, left: Expr, prec: Prec) -> HrResult<Expr> {
        let span = self.current_span();

        match self.current_kind() {
            TokenKind::Possessive => self.parse_access(left),
            TokenKind::At => self.parse_index(left),
            TokenKind::Cast => self.parse_cast(left),
            TokenKind::RangeExcl => self.parse_range(left, false),
            TokenKind::RangeIncl => self.parse_range(left, true),
            TokenKind::IntLit(v) if *v == MEM_POKE_OPCODE => {
                // `<addr> 1337 <val>` desugars to `hr_memory_write_u16(addr, val)`.
                self.advance();
                let value = self.parse_expr_prec(prec)?;
                Ok(self.make_intrinsic_call(FN_MEM_WRITE_U16, vec![left, value], span))
            }
            _ => {
                if let Some(op) = token_to_binop(self.current_kind()) {
                    self.advance();
                    let right = self.parse_expr_prec(prec)?;
                    Ok(Expr::BinaryOp {
                        left: Box::new(left),
                        op,
                        right: Box::new(right),
                        span,
                    })
                } else {
                    Err(self.error_expected("operator"))
                }
            }
        }
    }
}

// ── Individual expression parsers ───────────────────────────────

impl Parser {
    /// Parse call arguments with `/` separators and `//` terminator.
    /// Supports optional trailing labels (kwargs): `65 ch / 7 attr //`
    /// Returns (args, labels) where labels[i] is Some(name) if that arg
    /// has a trailing label, or None if positional.
    pub(super) fn parse_call_args(&mut self) -> HrResult<(Vec<Expr>, Vec<Option<String>>)> {
        struct CallEndsGuard(*mut usize);
        impl Drop for CallEndsGuard {
            fn drop(&mut self) {
                unsafe {
                    *self.0 = (*self.0).saturating_sub(1);
                }
            }
        }
        self.expected_call_ends += 1;
        let _guard = CallEndsGuard(&mut self.expected_call_ends as *mut usize);

        let mut args = Vec::new();
        let mut labels: Vec<Option<String>> = Vec::new();
        loop {
            let arg = self.parse_expr()?;
            // Check for trailing label: `expr label /` or `expr label //`
            // An identifier (or contextual keyword `mid`, `me`, `my`) followed by
            // ArgSep or CallEnd is a named-argument label.
            let label = if Self::is_arg_label_kind(self.current_kind())
                && matches!(
                    self.peek_ahead(1).kind,
                    TokenKind::ArgSep | TokenKind::CallEnd
                ) {
                Some(self.expect_ident()?.0)
            } else {
                None
            };
            args.push(arg);
            labels.push(label);
            if self.match_tok(&TokenKind::ArgSep) {
                continue;
            } else if self.match_tok(&TokenKind::CallEnd) {
                break;
            } else {
                return Err(self.error_expected("'/' or '//'"));
            }
        }
        Ok((args, labels))
    }

    /// Returns true if `kind` is valid as a named-argument trailing label (including
    /// contextual identifiers `mid`, `me`, `my` accepted by `expect_ident`).
    #[inline]
    pub(super) fn is_arg_label_kind(kind: &TokenKind) -> bool {
        matches!(
            kind,
            TokenKind::Ident(_) | TokenKind::Mid | TokenKind::SelfKw | TokenKind::MyKw
        )
    }

    /// Returns true if `expr` is syntactically eligible to be invoked as a callee.
    fn can_be_callee(expr: &Expr) -> bool {
        matches!(
            expr,
            Expr::Ident { .. }
                | Expr::PathExpr { .. }
                | Expr::FieldAccess { .. }
                | Expr::Index { .. }
                | Expr::Call { .. }
                | Expr::MethodCall { .. }
                | Expr::Closure { .. }
                | Expr::IfExpr { .. }
                | Expr::MatchExpr { .. }
                | Expr::Deref { .. }
                | Expr::TryPropagate { .. }
        )
    }

    pub(super) fn is_start_of_expr(&self) -> bool {
        if self.in_condition && self.check(&TokenKind::BlockOpen) {
            return false;
        }
        Self::is_start_of_expr_kind(self.current_kind())
    }

    pub(super) fn is_start_of_expr_kind(kind: &TokenKind) -> bool {
        // Note: `TokenKind::Sub` (`-_-`) is deliberately excluded so `x -_- y //`
        // parses as binary subtraction `(x) -_- (y //)` rather than `x(-y)`.
        // Negative call arguments use explicit parentheses: `id (-_- 5) //`.
        matches!(
            kind,
            TokenKind::Ident(_)
                | TokenKind::IntLit(_)
                | TokenKind::FloatLit(_)
                | TokenKind::StringLit(_)
                | TokenKind::Love
                | TokenKind::Nah
                | TokenKind::CharLit(_)
                | TokenKind::TypeChar
                | TokenKind::TemplateLit(_)
                | TokenKind::SelfKw
                | TokenKind::MyKw
                | TokenKind::Deref
                | TokenKind::Ref
                | TokenKind::RefMut
                | TokenKind::LogicalNot
                | TokenKind::BitwiseNot
                | TokenKind::LParen
                | TokenKind::LBracket
                | TokenKind::StructLitOpen
                | TokenKind::BlockOpen
                | TokenKind::Bet
                | TokenKind::Nope
                | TokenKind::Nice
                | TokenKind::Dang
                | TokenKind::Vibe
                | TokenKind::Mid
                | TokenKind::VibeCheck
                | TokenKind::Yeet
                | TokenKind::Withdraw
                | TokenKind::SideQuest
                | TokenKind::Loot
                | TokenKind::ClosureOpen
                | TokenKind::Rebound
                | TokenKind::Hash
        )
    }

    pub(super) fn count_call_ends_ahead(&self) -> usize {
        let mut offset = 0;
        let mut count = 0;
        let mut paren_depth = 0;
        let mut bracket_depth = 0;
        let mut brace_depth = 0;
        let mut block_depth = 0;
        loop {
            let tok = self.peek_ahead(offset);
            match tok.kind {
                TokenKind::CallEnd => {
                    if paren_depth == 0
                        && bracket_depth == 0
                        && brace_depth == 0
                        && block_depth == 0
                    {
                        count += 1;
                        if self.peek_ahead(offset + 1).kind == TokenKind::Possessive {
                            break;
                        }
                        if count > self.expected_call_ends {
                            return count;
                        }
                    }
                }
                TokenKind::LParen => paren_depth += 1,
                TokenKind::RParen => {
                    if paren_depth > 0 {
                        paren_depth -= 1;
                    } else {
                        break;
                    }
                }
                TokenKind::LBracket => bracket_depth += 1,
                TokenKind::RBracket => {
                    if bracket_depth > 0 {
                        bracket_depth -= 1;
                    } else {
                        break;
                    }
                }
                TokenKind::LBrace | TokenKind::StructLitOpen => brace_depth += 1,
                TokenKind::RBrace | TokenKind::StructLitClose => {
                    if brace_depth > 0 {
                        brace_depth -= 1;
                    } else {
                        break;
                    }
                }
                TokenKind::BlockOpen => {
                    if self.in_condition
                        && paren_depth == 0
                        && bracket_depth == 0
                        && brace_depth == 0
                        && block_depth == 0
                    {
                        break;
                    }
                    block_depth += 1;
                }
                TokenKind::BlockClose => {
                    if block_depth > 0 {
                        block_depth -= 1;
                    } else {
                        break;
                    }
                }
                TokenKind::MatchArmEnd | TokenKind::Terminator => {
                    if paren_depth == 0
                        && bracket_depth == 0
                        && brace_depth == 0
                        && block_depth == 0
                    {
                        break;
                    }
                }
                TokenKind::Eof => break,
                _ => {}
            }
            offset += 1;
        }
        count
    }

    pub(super) fn parse_int_lit(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        if let TokenKind::IntLit(v) = *self.current_kind() {
            self.advance();
            Ok(Expr::IntLit { value: v, span })
        } else {
            Err(self.error_expected("integer literal"))
        }
    }

    fn parse_float_lit(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        if let TokenKind::FloatLit(v) = &mut self.tokens[self.pos].kind {
            let value = core::mem::take(v);
            self.advance();
            Ok(Expr::FloatLit { value, span })
        } else {
            Err(self.error_expected("float literal"))
        }
    }

    fn parse_string_lit(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        if let TokenKind::StringLit(v) = &mut self.tokens[self.pos].kind {
            let value = core::mem::take(v);
            self.advance();
            Ok(Expr::StringLit { value, span })
        } else {
            Err(self.error_expected("string literal"))
        }
    }

    fn parse_char_lit(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        if let TokenKind::CharLit(v) = *self.current_kind() {
            self.advance();
            Ok(Expr::CharLit { value: v, span })
        } else {
            Err(self.error_expected("char literal"))
        }
    }

    fn parse_template_lit(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        if let TokenKind::TemplateLit(source) = &mut self.tokens[self.pos].kind {
            let source = core::mem::take(source);
            self.advance();
            Ok(Expr::TemplateLit { source, span })
        } else {
            Err(self.error_expected("template literal"))
        }
    }

    fn parse_bool_lit(&mut self, value: bool) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        Ok(Expr::BoolLit { value, span })
    }

    fn parse_none_lit(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        Ok(Expr::None { span })
    }

    fn parse_some_expr(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        self.expect(&TokenKind::LParen)?;
        let value = self.parse_expr()?;
        self.expect(&TokenKind::RParen)?;
        Ok(Expr::Some {
            value: Box::new(value),
            span,
        })
    }

    fn parse_ok_expr(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        self.expect(&TokenKind::LParen)?;
        let value = self.parse_expr()?;
        self.expect(&TokenKind::RParen)?;
        Ok(Expr::Ok {
            value: Box::new(value),
            span,
        })
    }

    fn parse_err_expr(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        self.expect(&TokenKind::LParen)?;
        let value = self.parse_expr()?;
        self.expect(&TokenKind::RParen)?;
        Ok(Expr::Err {
            value: Box::new(value),
            span,
        })
    }

    fn parse_self_ref(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        // Reject `me's` — user should write `my` instead
        if self.check(&TokenKind::Possessive) {
            return Err(self.error_msg(
                "💅 It's not me's, it's ✨my✨! We don't do possessives the basic way around here.",
            ));
        }
        Ok(Expr::SelfRef { span })
    }

    /// Parse `my` as self-possessive sugar: `my field` = `me's field`
    fn parse_my_access(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `my`
                        // If not followed by an identifier, treat `my` as a plain variable
        if !matches!(
            self.current_kind(),
            TokenKind::Ident(_) | TokenKind::SelfKw | TokenKind::MyKw
        ) {
            return Ok(Expr::Ident {
                name: "my".to_string(),
                span,
            });
        }
        let self_expr = Expr::SelfRef { span };
        // `my` must be followed by a field/method name
        let (member, _) = self.expect_ident()?;

        // Check for method call: `my method args //`
        if self.check(&TokenKind::CallEnd) && self.count_call_ends_ahead() > self.expected_call_ends
        {
            self.advance();
            Ok(Expr::MethodCall {
                receiver: Box::new(self_expr),
                method: member,
                args: vec![],
                labels: vec![],
                span,
            })
        } else if self.is_start_of_expr() && self.count_call_ends_ahead() > self.expected_call_ends
        {
            let (args, labels) = self.parse_call_args()?;
            Ok(Expr::MethodCall {
                receiver: Box::new(self_expr),
                method: member,
                args,
                labels,
                span,
            })
        } else {
            Ok(Expr::FieldAccess {
                object: Box::new(self_expr),
                field: member,
                span,
            })
        }
    }

    fn parse_ident_or_path(&mut self) -> HrResult<Expr> {
        if matches!(self.current_kind(), TokenKind::SelfKw) {
            return Err(self.error_expected("identifier. Oh my! `me` is a reserved word! 💅"));
        }
        let (name, span) = self.expect_ident()?;

        // Check for path: `Name's...` (possessive).
        // The possessive form is gated to module/class-like names so it doesn't
        // shadow value field access.
        let is_module_like = is_class_name(&name)
            || is_stdlib_module(&name)
            || self.declared_modules.contains(&name);
        if self.check(&TokenKind::Possessive)
            && is_module_like
            && !matches!(self.peek_ahead(1).kind, TokenKind::IntLit(_))
        {
            return self.parse_path_continuation(name, span);
        }

        // Explicit generic struct literal: `Box[u32] {| val: 42 |}`
        if let Some(type_args) = self.try_parse_explicit_type_args(true) {
            let lit = self.parse_struct_lit(name.clone(), span)?;
            return Ok(Expr::Cast {
                value: Box::new(lit),
                target_type: crate::ast::types::HrType::Generic(name, type_args),
                span,
            });
        }

        // Check for struct literal: `Name {| ... |}`
        if self.check(&TokenKind::StructLitOpen) {
            return self.parse_struct_lit(name, span);
        }

        // Explicit generic call syntax: `identity[u32] 42 //` or `zero[u32] //`
        if let Some(type_args) = self.try_parse_explicit_type_args(false) {
            let (args, labels) = if self.check(&TokenKind::CallEnd) {
                self.advance();
                (vec![], vec![])
            } else {
                self.parse_call_args()?
            };
            let call = Expr::Call {
                callee: Box::new(Expr::Ident { name, span }),
                args,
                labels,
                span,
            };
            if let [only_arg] = type_args.as_slice() {
                return Ok(Expr::Cast {
                    value: Box::new(call),
                    target_type: only_arg.clone(),
                    span,
                });
            }
            return Ok(call);
        }

        Ok(Expr::Ident { name, span })
    }

    fn try_parse_explicit_type_args(
        &mut self,
        for_struct_lit: bool,
    ) -> Option<Vec<crate::ast::types::HrType>> {
        if !self.check(&TokenKind::LBracket) {
            return None;
        }
        let starts_like_type = match &self.peek_ahead(1).kind {
            TokenKind::TypeInt
            | TokenKind::TypeFloat
            | TokenKind::TypeStr
            | TokenKind::TypeChar
            | TokenKind::TypeVoid
            | TokenKind::Vibes
            | TokenKind::Ref
            | TokenKind::RefMut
            | TokenKind::Pipe => true,
            TokenKind::Ident(n) => {
                crate::ast::types::IntKind::from_name(n).is_some() || is_class_name(n)
            }
            _ => false,
        };
        if !starts_like_type {
            return None;
        }
        let saved_pos = self.pos;
        self.advance(); // consume `[`
        let mut args = Vec::new();
        while !self.check(&TokenKind::RBracket) && !self.at_end() {
            match self.parse_type() {
                Ok(ty) => args.push(ty),
                Err(_speculative_err) => {
                    self.pos = saved_pos;
                    return None;
                }
            }
            if !self.match_tok(&TokenKind::Comma) {
                break;
            }
        }
        if args.is_empty() || !self.match_tok(&TokenKind::RBracket) {
            self.pos = saved_pos;
            return None;
        }
        let valid_follow = if for_struct_lit {
            self.check(&TokenKind::StructLitOpen)
        } else {
            (self.check(&TokenKind::CallEnd) || self.is_start_of_expr())
                && self.count_call_ends_ahead() > self.expected_call_ends
        };
        if valid_follow {
            Some(args)
        } else {
            self.pos = saved_pos;
            None
        }
    }

    fn parse_path_continuation(&mut self, first: String, span: Span) -> HrResult<Expr> {
        let mut segments = vec![first];
        while self.check(&TokenKind::Possessive)
            && !matches!(self.peek_ahead(1).kind, TokenKind::IntLit(_))
        {
            self.advance();
            let (seg, _) = self.expect_ident()?;
            segments.push(seg);
        }
        // Check for qualified struct literal: `Module's Struct {| ... |}`
        if self.check(&TokenKind::StructLitOpen) {
            let full_name = segments.join("::");
            return self.parse_struct_lit(full_name, span);
        }
        Ok(Expr::PathExpr { segments, span })
    }

    /// Parse a bare condition expression (no parens) — stops at `{uwu}`.
    pub(crate) fn parse_condition(&mut self) -> HrResult<Expr> {
        let saved_cond = self.in_condition;
        self.in_condition = true;
        let res = self.parse_expr_prec(Prec::None);
        self.in_condition = saved_cond;
        res
    }
}

fn is_class_name(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}
