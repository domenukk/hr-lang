use alloc::{format, string::String, vec};

use super::{
    token::{self, Token, TokenKind},
    Lexer,
};
use crate::error::{HrError, HrResult};

impl<'src> Lexer<'src> {
    // ── prefix dispatch helpers ─────────────────────────────

    pub(super) fn lex_lt_prefix(&mut self) -> HrResult<Token> {
        match self.peek_at(1) {
            Some(b'3') => {
                if let Some(tok) =
                    self.try_fixed(token::LIT_LESS_THAN.as_bytes(), TokenKind::LessThan)
                {
                    return Ok(tok);
                }
            }
            Some(b'=') => {
                if let Some(tok) =
                    self.try_fixed(token::LIT_LESS_EQUAL.as_bytes(), TokenKind::LessEqual)
                {
                    return Ok(tok);
                }
                if let Some(tok) =
                    self.try_fixed(token::LIT_GREATER_EQUAL.as_bytes(), TokenKind::GreaterEqual)
                {
                    return Ok(tok);
                }
            }
            Some(b'/') => {
                if let Some(tok) =
                    self.try_fixed(token::LIT_GREATER_THAN.as_bytes(), TokenKind::GreaterThan)
                {
                    return Ok(tok);
                }
            }
            Some(b'-') => {
                if let Some(tok) = self.try_fixed(token::LIT_FOR_IN.as_bytes(), TokenKind::ForIn) {
                    return Ok(tok);
                }
            }
            Some(b'<') => {
                if let Some(tok) = self.try_fixed(token::LIT_READ_IN.as_bytes(), TokenKind::ReadIn)
                {
                    return Ok(tok);
                }
                if let Some(tok) = self.try_fixed(token::LIT_SHL.as_bytes(), TokenKind::ShiftLeft) {
                    return Ok(tok);
                }
            }
            Some(b'>') => {
                if let Some(tok) = self.try_fixed(token::LIT_SHR.as_bytes(), TokenKind::ShiftRight)
                {
                    return Ok(tok);
                }
            }
            _ => {}
        }

        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Err(vec![HrError::lex(
            "😵 Unexpected '<'. Did you mean '<3' (less than), '=_=' (equality), '<<<' (read), or '<<>' (shift)?",
            self.span_from(start_pos, start_line, start_col),
        )])
    }

    pub(super) fn lex_gt_prefix(&mut self) -> HrResult<Token> {
        // >_<  (Terminator, 3 chars) — canonical
        if let Some(tok) = self.try_fixed(token::LIT_TERMINATOR_BYTES, TokenKind::Terminator) {
            return Ok(tok);
        }

        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Err(vec![HrError::lex(
            "😵 Unexpected '>'. Did you mean '>_<' (terminator) or 'xD' (match arm end)?",
            self.span_from(start_pos, start_line, start_col),
        )])
    }

    pub(super) fn lex_tilde_prefix(&mut self) -> HrResult<Token> {
        // Fast path for the overwhelmingly common `~>` assignment operator (excluding `~>~`).
        if self.peek_at(1) == Some(b'>') && self.peek_at(2) != Some(b'~') {
            let start_pos = self.pos;
            let start_line = self.line;
            let start_col = self.col;
            self.pos = start_pos + 2;
            self.col = start_col + 2;
            return Ok(Token::new(
                TokenKind::Assign,
                crate::span::Span::new(start_line, start_col, start_pos, 2),
            ));
        }
        // ~~~>  (Cast, 4 chars)
        // ~>~   (BitwiseNot, 3 chars)
        if let Some(tok) = self.try_fixed(token::LIT_CAST.as_bytes(), TokenKind::Cast) {
            return Ok(tok);
        }
        if let Some(tok) = self.try_fixed(token::LIT_BIT_NOT.as_bytes(), TokenKind::BitwiseNot) {
            return Ok(tok);
        }

        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Err(vec![HrError::lex(
            "😵 Unexpected '~'. Did you mean '~>' (assign), '~>~' (bitwise not), or '~~~>' (cast)?",
            self.span_from(start_pos, start_line, start_col),
        )])
    }

    pub(super) fn lex_amp_prefix(&mut self) -> HrResult<Token> {
        // &&>   (LogicalAnd, 3 chars)
        // &jk   (RefMut, 3 chars) — only if NOT followed by alphanumeric
        // &>    (BitwiseAnd, 2 chars)
        // &     (Ref, 1 char)
        if let Some(tok) = self.try_fixed(token::LIT_AND.as_bytes(), TokenKind::LogicalAnd) {
            return Ok(tok);
        }
        // &jk — check it's exactly `&jk` not `&jkness`
        if self.starts_with(token::LIT_REF_MUT.as_bytes())
            && !self
                .source
                .get(self.pos + token::LIT_REF_MUT.len())
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
        {
            let start_pos = self.pos;
            let start_line = self.line;
            let start_col = self.col;
            self.advance_n(token::LIT_REF_MUT.len());
            return Ok(self.make_token(TokenKind::RefMut, start_pos, start_line, start_col));
        }
        if let Some(tok) = self.try_fixed(token::LIT_BIT_AND.as_bytes(), TokenKind::BitwiseAnd) {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Ok(self.make_token(TokenKind::Ref, start_pos, start_line, start_col))
    }

    pub(super) fn lex_pipe_prefix(&mut self) -> HrResult<Token> {
        // ||>  (LogicalOr, 3 chars)
        // |}   (StructLitClose, 2 chars)
        // |>   (BitwiseOr, 2 chars)
        // |    (Pipe, 1 char)
        if let Some(tok) = self.try_fixed(token::LIT_OR.as_bytes(), TokenKind::LogicalOr) {
            return Ok(tok);
        }
        if let Some(tok) = self.try_fixed(
            token::LIT_STRUCT_CLOSE.as_bytes(),
            TokenKind::StructLitClose,
        ) {
            return Ok(tok);
        }
        if let Some(tok) = self.try_fixed(token::LIT_BIT_OR.as_bytes(), TokenKind::BitwiseOr) {
            return Ok(tok);
        }
        // Bare `|` — now a valid pipe delimiter for function params
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Ok(self.make_token(TokenKind::Pipe, start_pos, start_line, start_col))
    }

    pub(super) fn lex_bang_prefix(&mut self) -> HrResult<Token> {
        // !_=  (NotEqual, 3 chars)
        // !>   (LogicalNot, 2 chars)
        if let Some(tok) = self.try_fixed(token::LIT_NOT_EQUAL_BYTES, TokenKind::NotEqual) {
            return Ok(tok);
        }
        if let Some(tok) = self.try_fixed(token::LIT_NOT.as_bytes(), TokenKind::LogicalNot) {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Err(vec![HrError::lex(
            "😵 Unexpected '!'. Did you mean '!>' (logical not) or '!_=' (not equal)?",
            self.span_from(start_pos, start_line, start_col),
        )])
    }

    pub(super) fn lex_dollar_prefix(&mut self) -> HrResult<Token> {
        // $_$  (TypeStr, 3 chars)
        if let Some(tok) = self.try_fixed(token::LIT_TYPE_STR.as_bytes(), TokenKind::TypeStr) {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Err(vec![HrError::lex(
            "😵 Unexpected '$'. Did you mean '$_$' (string type)?",
            self.span_from(start_pos, start_line, start_col),
        )])
    }

    pub(super) fn lex_paren_prefix(&mut self) -> HrResult<Token> {
        // ('.')   (TypeChar, 5 chars)
        // (       (LParen, 1 char)
        if let Some(tok) = self.try_fixed(token::LIT_TYPE_CHAR_BYTES, TokenKind::TypeChar) {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Ok(self.make_token(TokenKind::LParen, start_pos, start_line, start_col))
    }

    pub(super) fn lex_bracket_prefix(&mut self) -> HrResult<Token> {
        // [REDACTED] (TypeVoid, 10 chars)
        // [          (LBracket, 1 char)
        if let Some(tok) = self.try_fixed(token::LIT_TYPE_VOID_BYTES, TokenKind::TypeVoid) {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Ok(self.make_token(TokenKind::LBracket, start_pos, start_line, start_col))
    }

    pub(super) fn lex_brace_prefix(&mut self) -> HrResult<Token> {
        // {{{ ... }}} (TemplateLit, 3+ braces) — check FIRST, before block tokens
        // Count consecutive opening braces — if 3+, it's a template literal
        let brace_count = self.count_consecutive(b'{');
        if brace_count >= 3 {
            return self.lex_template_literal(brace_count);
        }
        // {{ ... }} (raw string literal, 2 braces) — before block tokens
        if brace_count == 2 {
            return self.lex_double_brace_string();
        }
        // {uwu}  (BlockOpen, 5 chars)
        // {owo}  (BlockClose, 5 chars)
        // {|    (StructLitOpen, 2 chars)
        // {     (LBrace, 1 char)
        if let Some(tok) = self.try_fixed(token::LIT_BLOCK_OPEN.as_bytes(), TokenKind::BlockOpen) {
            return Ok(tok);
        }
        if let Some(tok) = self.try_fixed(token::LIT_BLOCK_CLOSE.as_bytes(), TokenKind::BlockClose)
        {
            return Ok(tok);
        }
        if let Some(tok) =
            self.try_fixed(token::LIT_STRUCT_OPEN.as_bytes(), TokenKind::StructLitOpen)
        {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Ok(self.make_token(TokenKind::LBrace, start_pos, start_line, start_col))
    }

    /// Lex a `{{...}}` string literal. Scans until `}}` is found.
    /// Supports escape sequences: `\n`, `\t`, `\r`, `\\`, `\"`, `\'`, `\0`, `\u{XXXX}`.
    /// Unknown escape sequences (e.g. `\d` for regex) are preserved verbatim.
    fn lex_double_brace_string(&mut self) -> HrResult<Token> {
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;

        // Consume the two opening braces
        self.pos += 2;
        self.col += 2;

        // Fast path: bulk-scan contiguous unescaped single-line ASCII literal content.
        let bytes = self.source;
        let len = bytes.len();
        let mut content = String::new();

        loop {
            let run_start = self.pos;
            let mut p = run_start;
            while p < len {
                let b = bytes[p];
                if b >= 0x80 || b == b'}' || b == b'{' || b == b'\\' || b == b'\n' {
                    break;
                }
                p += 1;
            }
            if p > run_start {
                let run_len = p - run_start;
                self.pos = p;
                self.col += run_len;
                // SAFETY: Every byte in `run_start..p` is ASCII (`< 0x80`).
                let chunk = unsafe { core::str::from_utf8_unchecked(&bytes[run_start..p]) };
                if content.is_empty() && p + 1 < len && bytes[p] == b'}' && bytes[p + 1] == b'}' {
                    self.pos = p + 2;
                    self.col += 2;
                    return Ok(self.make_token(
                        TokenKind::StringLit(String::from(chunk)),
                        start_pos,
                        start_line,
                        start_col,
                    ));
                }
                content.push_str(chunk);
            }

            if self.at_end() {
                return Err(vec![HrError::lex(
                    "😩 Unterminated {{...}} string literal! You opened with {{ but never closed with }}.",
                    self.span_from(start_pos, start_line, start_col),
                )]);
            }

            if self.peek() == Some(b'}') && self.peek_at(1) == Some(b'}') {
                self.pos += 2;
                self.col += 2;
                return Ok(self.make_token(
                    TokenKind::StringLit(content),
                    start_pos,
                    start_line,
                    start_col,
                ));
            }

            // Empty interpolation placeholder `{}` — consume both bytes as
            // literal content so the placeholder's `}` cannot be mistaken for
            // the first brace of the closing `}}` terminator. This makes
            // `{{ERROR: {}}}` lex to `ERROR: {}` while leaving raw fragments
            // that contain unbalanced braces (e.g. CSS `{{body { ... }}`)
            // terminating at the first `}}` as before.
            if self.peek() == Some(b'{') && self.peek_at(1) == Some(b'}') {
                content.push('{');
                content.push('}');
                self.advance_n(2);
                continue;
            }

            if self.peek() == Some(b'\\') {
                // Check if the next byte is a recognized escape character
                match self.peek_at(1) {
                    Some(b'n') | Some(b't') | Some(b'r') | Some(b'\\') | Some(b'"')
                    | Some(b'\'') | Some(b'0') | Some(b'u') | Some(b'{') | Some(b'}') => {
                        let ch = self.lex_escape_sequence(start_pos, start_line, start_col)?;
                        content.push(ch);
                    }
                    _ => {
                        // Unknown escape — preserve backslash and character verbatim
                        content.push('\\');
                        self.advance(); // consume backslash
                        if let Some(byte) = self.peek() {
                            if byte < 0x80 {
                                content.push(byte as char);
                                self.advance();
                            } else {
                                let ch =
                                    self.consume_utf8_char(start_pos, start_line, start_col)?;
                                content.push(ch);
                            }
                        }
                    }
                }
            } else {
                // Regular character — consume as UTF-8
                let byte = self.source[self.pos];
                if byte < 0x80 {
                    content.push(byte as char);
                    self.advance();
                } else {
                    // Multi-byte UTF-8 — consume the whole character
                    let ch = self.consume_utf8_char(start_pos, start_line, start_col)?;
                    content.push(ch);
                }
            }
        }
    }

    /// Count consecutive occurrences of `byte` starting at current position,
    /// without advancing the cursor.
    fn count_consecutive(&self, byte: u8) -> usize {
        let mut count = 0;
        while self.source.get(self.pos + count) == Some(&byte) {
            count += 1;
        }
        count
    }

    /// Lex a template literal `{{{...}}}` with variable brace count.
    /// `brace_count` is the number of opening `{` characters (must be >= 3).
    /// Scans until exactly `brace_count` consecutive `}` are found.
    fn lex_template_literal(&mut self, brace_count: usize) -> HrResult<Token> {
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;

        // Consume the opening braces
        self.advance_n(brace_count);

        // Strip optional leading newline after opening braces
        if self.peek() == Some(b'\n') {
            self.advance();
        } else if self.peek() == Some(b'\r') && self.peek_at(1) == Some(b'\n') {
            self.advance_n(2);
        }

        let content_start = self.pos;

        // Scan for exactly `brace_count` consecutive closing braces
        loop {
            if self.at_end() {
                return Err(vec![HrError::lex(
                    format!(
                        "😩 Unterminated template literal! You opened with {} braces but never closed. \
                         That's commitment issues right there.",
                        brace_count
                    ),
                    self.span_from(start_pos, start_line, start_col),
                )]);
            }

            // Check if we have at least `brace_count` closing braces; keep any excess leading `}`
            // inside the literal so `{{{Hello {{name}}}}}` preserves the inner `}}`.
            let closing = self.count_consecutive(b'}');
            if closing >= brace_count {
                let content_end = self.pos + (closing - brace_count);

                // Strip optional trailing newline before closing braces
                let mut trimmed_end = content_end;
                if trimmed_end > content_start && self.source[trimmed_end - 1] == b'\n' {
                    trimmed_end -= 1;
                    if trimmed_end > content_start && self.source[trimmed_end - 1] == b'\r' {
                        trimmed_end -= 1;
                    }
                }

                let content =
                    String::from_utf8_lossy(&self.source[content_start..trimmed_end]).into_owned();

                // Consume the closing brace run (excess leading braces were already copied above)
                self.advance_n(closing);

                return Ok(self.make_token(
                    TokenKind::TemplateLit(content),
                    start_pos,
                    start_line,
                    start_col,
                ));
            }

            self.advance();
        }
    }

    pub(super) fn lex_slash_prefix(&mut self) -> HrResult<Token> {
        // /_/  (Div, 3 chars)
        // /~\  (ClosureClose, 3 chars)
        // //   (CallEnd, 2 chars)
        // /    (ArgSep, 1 char)
        if let Some(tok) = self.try_fixed(token::LIT_DIV.as_bytes(), TokenKind::Div) {
            return Ok(tok);
        }
        if let Some(tok) =
            self.try_fixed(token::LIT_CLOSURE_CLOSE.as_bytes(), TokenKind::ClosureClose)
        {
            return Ok(tok);
        }
        if let Some(tok) = self.try_fixed(token::LIT_CALL_END.as_bytes(), TokenKind::CallEnd) {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Ok(self.make_token(TokenKind::ArgSep, start_pos, start_line, start_col))
    }

    pub(super) fn lex_dot_prefix(&mut self) -> HrResult<Token> {
        // ..=  (RangeIncl, 3 chars)
        // ..   (RangeExcl, 2 chars)
        if let Some(tok) = self.try_fixed(token::LIT_RANGE_INCL.as_bytes(), TokenKind::RangeIncl) {
            return Ok(tok);
        }
        if let Some(tok) = self.try_fixed(token::LIT_RANGE_EXCL.as_bytes(), TokenKind::RangeExcl) {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Err(vec![HrError::lex(
            "😵 Unexpected '.'. Did you mean '..' (range) or '..=' (inclusive range)?",
            self.span_from(start_pos, start_line, start_col),
        )])
    }

    pub(super) fn lex_colon_prefix(&mut self) -> HrResult<Token> {
        // `:` (Colon, 1 char)
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Ok(self.make_token(TokenKind::Colon, start_pos, start_line, start_col))
    }

    pub(super) fn lex_dash_prefix(&mut self) -> HrResult<Token> {
        // -_-  (Sub, 3 chars)
        if let Some(tok) = self.try_fixed(token::LIT_SUB.as_bytes(), TokenKind::Sub) {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Err(vec![HrError::lex(
            "😵 Unexpected '-'. Did you mean '-_-' (subtraction)?",
            self.span_from(start_pos, start_line, start_col),
        )])
    }

    pub(super) fn lex_plus_prefix(&mut self) -> HrResult<Token> {
        // +_+  (Add, 3 chars)
        if let Some(tok) = self.try_fixed(token::LIT_ADD.as_bytes(), TokenKind::Add) {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Err(vec![HrError::lex(
            "😵 Unexpected '+'. Did you mean '+_+' (addition)?",
            self.span_from(start_pos, start_line, start_col),
        )])
    }

    pub(super) fn lex_star_prefix(&mut self) -> HrResult<Token> {
        // *_*  (Mul, 3 chars)
        // *    (Deref, 1 char)
        if let Some(tok) = self.try_fixed(token::LIT_MUL.as_bytes(), TokenKind::Mul) {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Ok(self.make_token(TokenKind::Deref, start_pos, start_line, start_col))
    }

    pub(super) fn lex_percent_prefix(&mut self) -> HrResult<Token> {
        // %_%  (Mod, 3 chars)
        if let Some(tok) = self.try_fixed(token::LIT_MOD.as_bytes(), TokenKind::Mod) {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Err(vec![HrError::lex(
            "😵 Unexpected '%'. Did you mean '%_%' (modulo)?",
            self.span_from(start_pos, start_line, start_col),
        )])
    }

    pub(super) fn lex_eq_prefix(&mut self) -> HrResult<Token> {
        // =_= (Equal, 3 chars)
        // =>  (FatArrow, 2 chars)
        if let Some(tok) = self.try_fixed(token::LIT_EQUAL_BYTES, TokenKind::Equal) {
            return Ok(tok);
        }
        if let Some(tok) = self.try_fixed(token::LIT_FAT_ARROW.as_bytes(), TokenKind::FatArrow) {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Err(vec![HrError::lex(
            "😵 Unexpected '='. Did you mean '=>' (fat arrow) or '=_=' (equality)?",
            self.span_from(start_pos, start_line, start_col),
        )])
    }

    pub(super) fn lex_backslash_prefix(&mut self) -> HrResult<Token> {
        // \~/  (ClosureOpen, 3 chars)
        if let Some(tok) =
            self.try_fixed(token::LIT_CLOSURE_OPEN.as_bytes(), TokenKind::ClosureOpen)
        {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Err(vec![HrError::lex(
            "😵 Unexpected '\\'. Did you mean '\\~/' (closure open)?",
            self.span_from(start_pos, start_line, start_col),
        )])
    }

    pub(super) fn lex_caret_prefix(&mut self) -> HrResult<Token> {
        // ^_^  (Pow, 3 chars)
        if let Some(tok) = self.try_fixed(token::LIT_POW.as_bytes(), TokenKind::Pow) {
            return Ok(tok);
        }
        // ^>  (BitwiseXor, 2 chars)
        if let Some(tok) = self.try_fixed(token::LIT_BIT_XOR.as_bytes(), TokenKind::BitwiseXor) {
            return Ok(tok);
        }
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        self.advance();
        Err(vec![HrError::lex(
            "😵 Unexpected '^'. Did you mean '^>' (bitwise xor)?",
            self.span_from(start_pos, start_line, start_col),
        )])
    }

    pub(super) fn lex_at_prefix(&mut self) -> HrResult<Token> {
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;

        // Disambiguate: if `@` is preceded by an identifier char, `)`, `]`, `}`, `"`, `'`,
        // it's the index operator (e.g. `arr@idx`). Tenure annotations only
        // appear after whitespace or at expression-start (e.g. `&@a $_$`).
        let is_index = start_pos > 0
            && self.source.get(start_pos - 1).is_some_and(|&c| {
                c.is_ascii_alphanumeric()
                    || c == b'_'
                    || c == b')'
                    || c == b']'
                    || c == b'}'
                    || c == b'"'
                    || c == b'\''
            });

        self.advance(); // consume '@'

        // If followed by an alphabetic char or underscore AND preceded by
        // whitespace/start, it's a tenure (lifetime) annotation.
        if !is_index
            && self
                .peek()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
        {
            let name_start = self.pos;
            while self
                .peek()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
            {
                self.advance();
            }
            let name = String::from_utf8_lossy(&self.source[name_start..self.pos]).into_owned();
            return Ok(self.make_token(TokenKind::Tenure(name), start_pos, start_line, start_col));
        }

        // Otherwise, plain '@' index operator.
        Ok(self.make_token(TokenKind::At, start_pos, start_line, start_col))
    }
}
