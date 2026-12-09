mod ops;
pub mod token;

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use token::{Token, TokenKind};

use crate::{
    error::{HrError, HrResult},
    span::Span,
};

/// The HR-Lang lexer. Converts source text into a stream of tokens.
pub struct Lexer<'src> {
    source: &'src [u8],
    pos: usize,
    line: usize,
    col: usize,
}

impl<'src> Lexer<'src> {
    /// Creates a new Lexer for the given source string.
    fn new(source: &'src str) -> Self {
        Self {
            source: source.as_bytes(),
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    // ── helpers ──────────────────────────────────────────────

    fn at_end(&self) -> bool {
        self.pos >= self.source.len()
    }

    fn peek(&self) -> Option<u8> {
        self.source.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.source.get(self.pos + offset).copied()
    }

    fn advance(&mut self) -> Option<u8> {
        let ch = self.peek()?;
        self.pos += 1;
        if ch == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(ch)
    }

    /// Check if the remaining source starts with `prefix`.
    fn starts_with(&self, prefix: &[u8]) -> bool {
        self.source[self.pos..].starts_with(prefix)
    }

    /// Advance `n` bytes, updating line/col correctly.
    /// Uses a fast path when no newlines are present in the skipped range,
    /// which is the common case for multi-character operator tokens.
    fn advance_n(&mut self, n: usize) {
        let end = (self.pos + n).min(self.source.len());
        let slice = &self.source[self.pos..end];
        if !slice.contains(&b'\n') {
            // Fast path: no newlines means we just bump pos and col.
            self.col += end - self.pos;
            self.pos = end;
        } else {
            // Slow path: contains newlines, track line/col per byte.
            for _ in 0..n {
                self.advance();
            }
        }
    }

    fn span_from(&self, start_pos: usize, start_line: usize, start_col: usize) -> Span {
        Span::new(start_line, start_col, start_pos, self.pos - start_pos)
    }

    #[inline(always)]
    fn slice_str(&self, start: usize, end: usize) -> &str {
        match core::str::from_utf8(&self.source[start..end]) {
            Ok(slice) => slice,
            Err(err) => {
                debug_assert!(
                    false,
                    "lexer sliced non-UTF-8 byte boundary {start}..{end}: {err}"
                );
                ""
            }
        }
    }

    #[inline(always)]
    fn make_token(
        &self,
        kind: TokenKind,
        start_pos: usize,
        start_line: usize,
        start_col: usize,
    ) -> Token {
        Token::new(kind, self.span_from(start_pos, start_line, start_col))
    }

    /// Returns true if the byte immediately before `pos` is an identifier char
    /// (alphanumeric or underscore). Used to enforce possessive attachment.
    fn prev_is_ident_char(&self, pos: usize) -> bool {
        pos > 0
            && self
                .source
                .get(pos - 1)
                .is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'_')
    }

    /// Returns true when a possessive `'` is detached from its ident by whitespace.
    /// This catches `snake 's` (space before possessive) but allows `//'s` (non-ident before possessive).
    fn prev_ident_detached(&self, pos: usize) -> bool {
        if pos == 0 {
            return false;
        }
        let prev = self.source[pos - 1];
        // If the char right before `'` is NOT whitespace, it's attached (ok)
        if !prev.is_ascii_whitespace() {
            // Not attached to ident → could be //'s or )'s etc → allow it
            return false;
        }
        // There's whitespace before `'`. Walk back to find the last non-whitespace.
        let mut i = pos - 1;
        while i > 0 && self.source[i - 1].is_ascii_whitespace() {
            i -= 1;
        }
        // If the last non-whitespace char is an ident char, this is a detached possessive error
        i > 0 && (self.source[i - 1].is_ascii_alphanumeric() || self.source[i - 1] == b'_')
    }

    /// Returns true if the identifier immediately before `pos` ends in a letter
    /// that requires bare `'` instead of `'s` per English possessive grammar.
    /// Words ending in s, x, z get bare `'`; words ending in sh, ch also get `'`.
    /// Example: `canvas'` not `canvas's`, `box'` not `box's`.
    /// Single-letter identifiers (e.g. `s`) accept BOTH `'s` and `'` — they're ambiguous.
    fn prev_ident_needs_bare_possessive(&self, pos: usize) -> bool {
        if pos == 0 || !self.prev_is_ident_char(pos) {
            return false;
        }
        // Walk backwards to find the start of the identifier
        let mut ident_start = pos - 1;
        while ident_start > 0
            && (self.source[ident_start - 1].is_ascii_alphanumeric()
                || self.source[ident_start - 1] == b'_')
        {
            ident_start -= 1;
        }
        let ident_len = pos - ident_start;
        // Single-letter identifiers accept both forms — don't force either
        if ident_len <= 1 {
            return false;
        }
        let last = self.source[pos - 1].to_ascii_lowercase();
        // Single-letter rules: s, x, z
        if last == b's' || last == b'x' || last == b'z' {
            return true;
        }
        // Two-letter rules: sh, ch
        if last == b'h' && pos >= 2 {
            let second_last = self.source[pos - 2].to_ascii_lowercase();
            if (second_last == b's' || second_last == b'c')
                && (pos < 3
                    || self.source[pos - 3].is_ascii_alphanumeric()
                    || self.source[pos - 3] == b'_')
            {
                return true;
            }
        }
        false
    }

    /// Returns true if the previous identifier is a single character.
    fn prev_ident_is_single_char(&self, pos: usize) -> bool {
        if pos == 0 || !self.prev_is_ident_char(pos) {
            return false;
        }
        // Check that the char before the last ident char is NOT an ident char
        pos <= 1 || !(self.source[pos - 2].is_ascii_alphanumeric() || self.source[pos - 2] == b'_')
    }

    // ── whitespace & comments ───────────────────────────────

    #[inline(always)]
    fn skip_whitespace(&mut self) {
        let bytes = self.source;
        let len = bytes.len();
        let mut p = self.pos;
        let mut col = self.col;
        let mut line = self.line;
        while p < len {
            let b = bytes[p];
            if b == b' ' || b == b'\t' {
                let start = p;
                p += 1;
                while p < len && (bytes[p] == b' ' || bytes[p] == b'\t') {
                    p += 1;
                }
                col += p - start;
            } else if b == b'\n' {
                line += 1;
                col = 1;
                p += 1;
            } else if b.is_ascii_whitespace() {
                col += 1;
                p += 1;
            } else {
                break;
            }
        }
        self.pos = p;
        self.col = col;
        self.line = line;
    }

    /// Try to skip a comment. Returns true if a comment was consumed.
    fn try_skip_comment(&mut self) -> HrResult<bool> {
        if self.starts_with(b"~//~") {
            // single-line comment: jump straight to `\n` or EOF
            let rest = &self.source[self.pos + 4..];
            let comment_len = match rest.iter().position(|&b| b == b'\n') {
                Some(pos) => pos,
                None => rest.len(),
            };
            let total_advance = 4 + comment_len;
            self.pos += total_advance;
            self.col += total_advance;
            return Ok(true);
        }
        if self.starts_with(b"~/~") {
            return self.skip_block_comment().map(|()| true);
        }
        Ok(false)
    }

    /// Skips a (possibly nested) block comment `~/~ ... ~\~`.
    fn skip_block_comment(&mut self) -> HrResult<()> {
        let start_line = self.line;
        let start_col = self.col;
        let start_pos = self.pos;
        self.advance_n(3); // consume opening `~/~`
        let mut depth: usize = 1;
        while depth > 0 {
            if self.at_end() {
                return Err(vec![HrError::lex(
                    "😱 Unterminated block comment! You opened it but never closed it, tsk tsk.",
                    self.span_from(start_pos, start_line, start_col),
                )]);
            }
            if self.starts_with(b"~/~") {
                depth += 1;
                self.advance_n(3);
            } else if self.starts_with(b"~\\~") {
                depth -= 1;
                self.advance_n(3);
            } else {
                self.advance();
            }
        }
        Ok(())
    }

    /// Skips all whitespace and comments.
    #[inline(always)]
    fn skip_trivia(&mut self) -> HrResult<()> {
        loop {
            self.skip_whitespace();
            if self.peek() != Some(b'~') || !self.try_skip_comment()? {
                break;
            }
        }
        Ok(())
    }

    // ── number literals ─────────────────────────────────────

    fn lex_number(&mut self) -> HrResult<Token> {
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;

        // Check hex / binary prefix
        if self.peek() == Some(b'0') {
            match self.peek_at(1) {
                Some(b'x') | Some(b'X') => return self.lex_hex(start_pos, start_line, start_col),
                Some(b'b') | Some(b'B') => {
                    return self.lex_binary(start_pos, start_line, start_col)
                }
                _ => {}
            }
        }

        self.consume_decimal_digits();
        let mut is_float = false;

        // Fractional part: must be `.` followed by a digit (not `..` for range)
        if self.peek() == Some(b'.') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
            is_float = true;
            self.advance(); // consume '.'
            self.consume_decimal_digits();
        }

        // Exponent
        if self.peek() == Some(b'e') || self.peek() == Some(b'E') {
            is_float = true;
            self.advance();
            if self.peek() == Some(b'+') || self.peek() == Some(b'-') {
                self.advance();
            }
            // Validate that at least one digit follows the exponent marker
            if !self.peek().is_some_and(|c| c.is_ascii_digit()) {
                return Err(vec![HrError::lex(
                    "🤯 Exponent with no digits! That's like a rocket with no fuel.",
                    self.span_from(start_pos, start_line, start_col),
                )]);
            }
            self.consume_decimal_digits();
        }

        let raw_bytes = &self.source[start_pos..self.pos];
        if !is_float && !raw_bytes.contains(&b'_') && !raw_bytes.is_empty() && raw_bytes.len() <= 18
        {
            let mut val = 0i64;
            for &b in raw_bytes {
                val = val * 10 + i64::from(b - b'0');
            }
            return Ok(self.make_token(TokenKind::IntLit(val), start_pos, start_line, start_col));
        }
        let text = self.slice_str(start_pos, self.pos);
        if is_float {
            let clean_text = if raw_bytes.contains(&b'_') {
                text.replace('_', "")
            } else {
                text.to_string()
            };
            Ok(self.make_token(
                TokenKind::FloatLit(clean_text),
                start_pos,
                start_line,
                start_col,
            ))
        } else {
            let value = if raw_bytes.contains(&b'_') {
                text.replace('_', "").parse::<u64>()
            } else {
                text.parse::<u64>()
            }
            .map(|v| v as i64)
            .map_err(|e| {
                vec![HrError::lex(
                    format!("🤯 Invalid integer literal '{text}': {e}"),
                    self.span_from(start_pos, start_line, start_col),
                )]
            })?;
            Ok(self.make_token(TokenKind::IntLit(value), start_pos, start_line, start_col))
        }
    }

    fn lex_hex(
        &mut self,
        start_pos: usize,
        start_line: usize,
        start_col: usize,
    ) -> HrResult<Token> {
        self.advance_n(2); // skip 0x
        let digit_start = self.pos;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_hexdigit() || c == b'_')
        {
            self.advance();
        }
        let raw_bytes = &self.source[digit_start..self.pos];
        let hex_digits = self.slice_str(digit_start, self.pos);
        let clean_cow = if raw_bytes.contains(&b'_') {
            alloc::borrow::Cow::Owned(hex_digits.replace('_', ""))
        } else {
            alloc::borrow::Cow::Borrowed(hex_digits)
        };
        if clean_cow.is_empty() {
            return Err(vec![HrError::lex(
                "🤦 Hex literal with no digits? That's just a '0x' with no follow-through.",
                self.span_from(start_pos, start_line, start_col),
            )]);
        }
        let value = u64::from_str_radix(&clean_cow, 16)
            .map(|v| v as i64)
            .map_err(|e| {
                vec![HrError::lex(
                    format!("🤯 Invalid hex literal: {e}"),
                    self.span_from(start_pos, start_line, start_col),
                )]
            })?;
        Ok(self.make_token(TokenKind::IntLit(value), start_pos, start_line, start_col))
    }

    fn lex_binary(
        &mut self,
        start_pos: usize,
        start_line: usize,
        start_col: usize,
    ) -> HrResult<Token> {
        self.advance_n(2); // skip 0b
        let digit_start = self.pos;
        while self
            .peek()
            .is_some_and(|c| c == b'0' || c == b'1' || c == b'_')
        {
            self.advance();
        }
        let raw_bytes = &self.source[digit_start..self.pos];
        let bin_digits = self.slice_str(digit_start, self.pos);
        let clean_cow = if raw_bytes.contains(&b'_') {
            alloc::borrow::Cow::Owned(bin_digits.replace('_', ""))
        } else {
            alloc::borrow::Cow::Borrowed(bin_digits)
        };
        if clean_cow.is_empty() {
            return Err(vec![HrError::lex(
                "🤦 Binary literal with no bits? That's just a '0b' nvm.",
                self.span_from(start_pos, start_line, start_col),
            )]);
        }
        let value = u64::from_str_radix(&clean_cow, 2)
            .map(|v| v as i64)
            .map_err(|e| {
                vec![HrError::lex(
                    format!("🤯 Invalid binary literal: {e}"),
                    self.span_from(start_pos, start_line, start_col),
                )]
            })?;
        Ok(self.make_token(TokenKind::IntLit(value), start_pos, start_line, start_col))
    }

    fn consume_decimal_digits(&mut self) {
        let bytes = self.source;
        let mut p = self.pos;
        while p < bytes.len() && (bytes[p].is_ascii_digit() || bytes[p] == b'_') {
            p += 1;
        }
        self.col += p - self.pos;
        self.pos = p;
    }

    // ── string / char literals ──────────────────────────────

    // NOTE: lex_string (double-quoted string lexer) was removed.
    // Double-quoted strings are banned in HR-Lang. Use brace strings {{...}} instead.
    // The lexer rejects `"` with a clear error in the main dispatch.

    fn lex_escape_sequence(
        &mut self,
        start_pos: usize,
        start_line: usize,
        start_col: usize,
    ) -> HrResult<char> {
        self.advance(); // consume backslash
        match self.advance() {
            Some(b'n') => Ok('\n'),
            Some(b't') => Ok('\t'),
            Some(b'r') => Ok('\r'),
            Some(b'\\') => Ok('\\'),
            Some(b'"') => Ok('"'),
            Some(b'\'') => Ok('\''),
            Some(b'0') => Ok('\0'),
            Some(b'{') => Ok('{'),
            Some(b'}') => Ok('}'),
            Some(b'u') => self.lex_unicode_escape(start_pos, start_line, start_col),
            Some(c) => Err(vec![HrError::lex(
                format!(
                    "🙄 Invalid escape sequence '\\{}'. Try \\n, \\t, \\\\, \\\", or \\u{{XXXX}}.",
                    c as char
                ),
                self.span_from(start_pos, start_line, start_col),
            )]),
            None => Err(vec![HrError::lex(
                "😩 Escape sequence at end of file? That's a lonely backslash.",
                self.span_from(start_pos, start_line, start_col),
            )]),
        }
    }

    fn lex_unicode_escape(
        &mut self,
        start_pos: usize,
        start_line: usize,
        start_col: usize,
    ) -> HrResult<char> {
        if self.peek() != Some(b'{') {
            return Err(vec![HrError::lex(
                "🤔 Unicode escape needs braces: \\u{XXXX}",
                self.span_from(start_pos, start_line, start_col),
            )]);
        }
        self.advance(); // consume '{'
        let hex_start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
            self.advance();
        }
        if self.peek() != Some(b'}') {
            return Err(vec![HrError::lex(
                "🤔 Unicode escape missing closing brace: \\u{XXXX}",
                self.span_from(start_pos, start_line, start_col),
            )]);
        }
        let hex = String::from_utf8_lossy(&self.source[hex_start..self.pos]).into_owned();
        self.advance(); // consume '}'
        let code = u32::from_str_radix(&hex, 16).map_err(|err| {
            vec![HrError::lex(
                format!("🤯 Invalid unicode code point '{hex}': {err}"),
                self.span_from(start_pos, start_line, start_col),
            )]
        })?;
        char::from_u32(code).ok_or_else(|| {
            vec![HrError::lex(
                format!("🤯 Invalid unicode code point: U+{hex}"),
                self.span_from(start_pos, start_line, start_col),
            )]
        })
    }

    fn consume_utf8_char(
        &mut self,
        start_pos: usize,
        start_line: usize,
        start_col: usize,
    ) -> HrResult<char> {
        let b = self.source[self.pos];
        let byte_len = utf8_char_len(b);
        if self.pos + byte_len > self.source.len() {
            return Err(vec![HrError::lex(
                "😵 Truncated UTF-8 sequence",
                self.span_from(start_pos, start_line, start_col),
            )]);
        }
        let s =
            core::str::from_utf8(&self.source[self.pos..self.pos + byte_len]).map_err(|err| {
                vec![HrError::lex(
                    format!("😵 Invalid UTF-8 sequence: {err}"),
                    self.span_from(start_pos, start_line, start_col),
                )]
            })?;
        let ch = s.chars().next().ok_or_else(|| {
            vec![HrError::lex(
                "😵 Empty UTF-8 char",
                self.span_from(start_pos, start_line, start_col),
            )]
        })?;
        self.advance_n(byte_len);
        Ok(ch)
    }

    fn lex_single_quote(&mut self) -> HrResult<Token> {
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;

        // Check for singular possessive `'s`
        if self.peek_at(1) == Some(b's') && self.peek_at(2) != Some(b'\'') {
            // Possessive must be attached to identifier (no space before ')
            if self.prev_ident_detached(start_pos) {
                return Err(vec![HrError::lex(
                    "🚫 ick alert!! possessive 's needs to be ATTACHED bestie!! `snake's` yes `snake 's` absolutely not. we don't do situationships with our apostrophes 💅",
                    self.span_from(start_pos, start_line, start_col),
                )]);
            }
            // English grammar: words ending in s, x, z, sh, ch use bare `'`
            if self.prev_ident_needs_bare_possessive(start_pos) {
                return Err(vec![HrError::lex(
                    "💀 bestie words ending in s/x/z already have the rizz, they just need `'` not `'s`. `canvas'` not `canvas's`. 📚",
                    self.span_from(start_pos, start_line, start_col),
                )]);
            }
            self.advance_n(2);
            return Ok(self.make_token(TokenKind::Possessive, start_pos, start_line, start_col));
        }

        // Check if it's a char literal (supporting ASCII, escape sequences, and multi-byte UTF-8):
        let is_char_lit = if self.peek_at(1) == Some(b'\\') {
            let mut offset = 2;
            while let Some(c) = self.peek_at(offset) {
                if c == b'\'' {
                    break;
                }
                if c == b'\n' || offset > 12 {
                    break;
                }
                offset += 1;
            }
            self.peek_at(offset) == Some(b'\'')
        } else if let Some(first_byte) = self.peek_at(1) {
            if first_byte == b'\'' || first_byte == b'\n' {
                false
            } else {
                let char_len = utf8_char_len(first_byte);
                self.peek_at(1 + char_len) == Some(b'\'')
            }
        } else {
            false
        };

        if is_char_lit {
            self.lex_char()
        } else {
            // Plural possessive `'` (for words ending in s, x, z, etc.)
            if self.prev_ident_detached(start_pos) {
                return Err(vec![HrError::lex(
                    "🚫 ick alert!! possessive `'` needs to be ATTACHED bestie!! `boss'` yes `boss '` absolutely not. clingy apostrophes only, no personal space!! 💅",
                    self.span_from(start_pos, start_line, start_col),
                )]);
            }
            // Bare `'` is only valid after words ending in s, x, z, sh, ch
            // Single-letter idents also get a pass — they're ambiguous
            if self.prev_is_ident_char(start_pos)
                && !self.prev_ident_needs_bare_possessive(start_pos)
                && !self.prev_ident_is_single_char(start_pos)
            {
                return Err(vec![HrError::lex(
                    "💀 bestie this word doesn't end in s/x/z so bare `'` is NOT it. you need `'s` — write `snake's` not `snake'`. we do grammar right in this house no cap 📖✨",
                    self.span_from(start_pos, start_line, start_col),
                )]);
            }
            self.advance();
            Ok(self.make_token(TokenKind::Possessive, start_pos, start_line, start_col))
        }
    }

    fn lex_char(&mut self) -> HrResult<Token> {
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;

        if self.peek_at(1) == Some(b's') && self.peek_at(2) != Some(b'\'') {
            self.advance_n(2);
            return Ok(self.make_token(TokenKind::Possessive, start_pos, start_line, start_col));
        }

        self.advance(); // consume opening '\''

        let ch = if self.peek() == Some(b'\\') {
            self.lex_escape_sequence(start_pos, start_line, start_col)?
        } else {
            self.consume_utf8_char(start_pos, start_line, start_col)?
        };

        if self.peek() != Some(b'\'') {
            return Err(vec![HrError::lex(
                "😩 Unterminated character literal. Expected closing single quote.",
                self.span_from(start_pos, start_line, start_col),
            )]);
        }
        self.advance(); // consume closing '
        Ok(self.make_token(TokenKind::CharLit(ch), start_pos, start_line, start_col))
    }

    // ── identifiers & keywords ──────────────────────────────

    #[inline]
    fn lex_identifier_or_keyword(&mut self) -> Token {
        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;

        let bytes = self.source;
        let len = bytes.len();
        let mut p = start_pos + 1;
        while p < len && (bytes[p].is_ascii_alphanumeric() || bytes[p] == b'_') {
            p += 1;
        }
        let word_len = p - start_pos;
        self.col = start_col + word_len;
        self.pos = p;

        // SAFETY: `bytes[start_pos]` and `bytes[start_pos + 1..p]` were all verified to be ASCII
        // alphanumeric or `b'_'` (< 0x80), which is always valid UTF-8.
        let slice = unsafe { core::str::from_utf8_unchecked(&bytes[start_pos..p]) };
        let span = Span::new(start_line, start_col, start_pos, word_len);

        if let Some(kw) = token::keyword_lookup(slice) {
            return Token::new(kw, span);
        }

        Token::new(TokenKind::Ident(slice.to_string()), span)
    }

    // ── multi-char symbol tokens (prefix disambiguation) ────

    /// Attempts to consume a single-line fixed token. Returns `Some(token)` if matched.
    #[inline(always)]
    fn try_fixed(&mut self, pattern: &[u8], kind: TokenKind) -> Option<Token> {
        if self.starts_with(pattern) {
            let start_pos = self.pos;
            let start_line = self.line;
            let start_col = self.col;
            let n = pattern.len();
            self.pos = start_pos + n;
            self.col = start_col + n;
            Some(Token::new(
                kind,
                Span::new(start_line, start_col, start_pos, n),
            ))
        } else {
            None
        }
    }

    // ── main dispatch ───────────────────────────────────────

    fn next_token(&mut self) -> HrResult<Token> {
        self.skip_trivia()?;

        if self.at_end() {
            return Ok(Token::new(
                TokenKind::Eof,
                Span::new(self.line, self.col, self.pos, 0),
            ));
        }

        let start_pos = self.pos;
        let start_line = self.line;
        let start_col = self.col;

        // Dispatch by first byte — longest match first within each.
        match self.source[self.pos] {
            b'<' => return self.lex_lt_prefix(),
            b'>' => return self.lex_gt_prefix(),
            b'~' => return self.lex_tilde_prefix(),
            b'&' => return self.lex_amp_prefix(),
            b'|' => return self.lex_pipe_prefix(),
            b'!' => return self.lex_bang_prefix(),
            b'$' => return self.lex_dollar_prefix(),
            b'(' => return self.lex_paren_prefix(),
            b'[' => return self.lex_bracket_prefix(),
            b'{' => return self.lex_brace_prefix(),
            b'/' => return self.lex_slash_prefix(),
            b'.' => return self.lex_dot_prefix(),
            b':' => return self.lex_colon_prefix(),
            b'-' => return self.lex_dash_prefix(),
            b'+' => return self.lex_plus_prefix(),
            b'*' => return self.lex_star_prefix(),
            b'%' => return self.lex_percent_prefix(),
            b'=' => return self.lex_eq_prefix(),
            b'\\' => return self.lex_backslash_prefix(),
            b'^' => return self.lex_caret_prefix(),
            b'@' => return self.lex_at_prefix(),
            b'o' => {
                if self.starts_with(token::LIT_CONCAT.as_bytes())
                    && !self
                        .source
                        .get(self.pos + token::LIT_CONCAT.len())
                        .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
                {
                    self.advance_n(token::LIT_CONCAT.len());
                    return Ok(self.make_token(
                        TokenKind::Concat,
                        start_pos,
                        start_line,
                        start_col,
                    ));
                }
                return Ok(self.lex_identifier_or_keyword());
            }
            b'd' => {
                if let Some(tok) =
                    self.try_fixed(token::LIT_TYPE_INT.as_bytes(), TokenKind::TypeInt)
                {
                    return Ok(tok);
                }
                if let Some(tok) =
                    self.try_fixed(token::LIT_TYPE_FLOAT.as_bytes(), TokenKind::TypeFloat)
                {
                    return Ok(tok);
                }
                return Ok(self.lex_identifier_or_keyword());
            }
            b'0'..=b'9' => return self.lex_number(),
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => return Ok(self.lex_identifier_or_keyword()),
            b'\'' => return self.lex_single_quote(),
            b')' => {
                self.advance();
                return Ok(self.make_token(TokenKind::RParen, start_pos, start_line, start_col));
            }
            b']' => {
                self.advance();
                return Ok(self.make_token(TokenKind::RBracket, start_pos, start_line, start_col));
            }
            b'}' => {
                self.advance();
                return Ok(self.make_token(TokenKind::RBrace, start_pos, start_line, start_col));
            }
            b',' => {
                self.advance();
                return Ok(self.make_token(TokenKind::Comma, start_pos, start_line, start_col));
            }
            b'#' => {
                self.advance();
                return Ok(self.make_token(TokenKind::Hash, start_pos, start_line, start_col));
            }
            b'"' => {
                return Err(vec![HrError::lex(
                    "🚫 Double-quoted strings are NOT it bestie!! Use brace strings instead: {{hello}} or {{{multi-line}}} — we don't do basic quotes in this house 💅",
                    self.span_from(start_pos, start_line, start_col),
                )]);
            }
            _ => {}
        }

        // Unknown character
        let ch = self.consume_utf8_char(start_pos, start_line, start_col)?;
        Err(vec![HrError::lex(
            format!("😵 Unexpected character '{ch}'. HR-Lang doesn't know what to do with that."),
            self.span_from(start_pos, start_line, start_col),
        )])
    }
}

/// Determine byte length of a UTF-8 character from its leading byte.
fn utf8_char_len(b: u8) -> usize {
    if b & 0x80 == 0 {
        1
    } else if b & 0xE0 == 0xC0 {
        2
    } else if b & 0xF0 == 0xE0 {
        3
    } else {
        4
    }
}

/// Tokenize HR-Lang source code into a sequence of tokens.
pub fn tokenize(source: &str) -> HrResult<Vec<Token>> {
    let mut lexer = Lexer::new(source);
    let mut tokens = Vec::with_capacity(source.len() / 5 + 8);
    loop {
        let tok = lexer.next_token()?;
        let is_eof = tok.kind == TokenKind::Eof;
        tokens.push(tok);
        if is_eof {
            break;
        }
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lex_amp_jk_ref_mut() {
        let tokens_jk = tokenize("&jk y").unwrap();
        assert_eq!(tokens_jk[0].kind, TokenKind::RefMut);
        assert_eq!(tokens_jk[1].kind, TokenKind::Ident("y".to_string()));
    }

    #[test]
    fn test_p2_3_uppercase_bare_possessive_case_insensitive() {
        for ok_src in [
            "BUS' len",
            "BOX' width",
            "BUZZ' tone",
            "FLASH' addr",
            "BATCH' size",
        ] {
            let toks = tokenize(ok_src).expect("uppercase s/x/z/sh/ch bare possessive must lex");
            assert_eq!(toks[1].kind, TokenKind::Possessive, "failed on: {ok_src}");
        }
        for bad_src in ["BUS's len", "BOX's width", "FLASH's addr"] {
            assert!(
                tokenize(bad_src).is_err(),
                "uppercase s/x/z/sh/ch with 's must be rejected: {bad_src}"
            );
        }
    }
}
