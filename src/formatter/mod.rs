//! AST-based source formatter for HR-Lang.
//!
//! Walks a parsed `Program` and produces consistently styled source text.
//! Comments (`~//~`) are extracted from the original source by line number
//! and re-injected into the formatted output at matching positions.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

use crate::{
    ast::{types::HrType, *},
    lexer::token,
};

/// Number of spaces per indentation level.
const INDENT_WIDTH: usize = 4;

/// Maximum consecutive blank lines allowed in output.
const MAX_CONSECUTIVE_BLANKS: usize = 1;

/// Lexical span mode maintained across lines when scanning comments and blank lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LexSpanMode {
    Code,
    BraceString,
    Template(usize),
    BlockComment(usize),
}

#[inline]
fn count_run(bytes: &[u8], start: usize, ch: u8) -> usize {
    let mut n = 0usize;
    while start + n < bytes.len() && bytes[start + n] == ch {
        n += 1;
    }
    n
}

#[inline(always)]
fn step_char_len(line: &str, bytes: &[u8], i: usize) -> usize {
    if bytes[i] < 0x80 {
        1
    } else {
        line[i..].chars().next().map_or(1, char::len_utf8)
    }
}

/// Advances `mode` across a single line (without trailing `\n`), optionally returning the byte
/// index where an unquoted `~//~` line comment starts, plus all complete `~/~ ... ~\~` comments.
pub(crate) fn advance_lex_span_line(
    line: &str,
    mode: &mut LexSpanMode,
    mut block_buf: Option<&mut Vec<String>>,
    mut completed_comments: Option<&mut Vec<String>>,
    mut saw_code: Option<&mut bool>,
) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut block_start_in_line: Option<usize> = None;

    while i < len {
        match *mode {
            LexSpanMode::BraceString => {
                let b = bytes[i];
                if b == b'\\' && i + 1 < len {
                    i += 1 + step_char_len(line, bytes, i + 1);
                    continue;
                }
                if b == b'{' && i + 1 < len && bytes[i + 1] == b'}' {
                    i += 2;
                    continue;
                }
                if b == b'}' && i + 1 < len && bytes[i + 1] == b'}' {
                    i += 2;
                    *mode = LexSpanMode::Code;
                    continue;
                }
                i += step_char_len(line, bytes, i);
            }
            LexSpanMode::Template(brace_count) => {
                if bytes[i] == b'}' {
                    let close_run = count_run(bytes, i, b'}');
                    if close_run >= brace_count {
                        i += brace_count;
                        *mode = LexSpanMode::Code;
                    } else {
                        i += close_run;
                    }
                    continue;
                }
                i += step_char_len(line, bytes, i);
            }
            LexSpanMode::BlockComment(depth) => {
                if bytes[i] == b'~' {
                    if bytes[i..].starts_with(b"~/~") {
                        *mode = LexSpanMode::BlockComment(depth + 1);
                        i += 3;
                        continue;
                    }
                    if bytes[i..].starts_with(b"~\\~") {
                        let end = i + 3;
                        if depth > 1 {
                            *mode = LexSpanMode::BlockComment(depth - 1);
                            i = end;
                            continue;
                        }
                        if let (Some(ref mut out), Some(ref mut bb)) =
                            (completed_comments.as_deref_mut(), block_buf.as_deref_mut())
                        {
                            if let Some(start) = block_start_in_line.take() {
                                out.push(line[start..end].trim().to_string());
                            } else {
                                bb.push(line[..end].trim().to_string());
                                out.push(bb.join("\n"));
                                bb.clear();
                            }
                        }
                        i = end;
                        *mode = LexSpanMode::Code;
                        continue;
                    }
                }
                i += step_char_len(line, bytes, i);
            }
            LexSpanMode::Code => {
                let b = bytes[i];
                if b == b'{' {
                    let open_run = count_run(bytes, i, b'{');
                    if open_run >= 3 {
                        if let Some(ref mut sc) = saw_code {
                            **sc = true;
                        }
                        *mode = LexSpanMode::Template(open_run);
                        i += open_run;
                        continue;
                    }
                    if open_run == 2 {
                        if let Some(ref mut sc) = saw_code {
                            **sc = true;
                        }
                        *mode = LexSpanMode::BraceString;
                        i += 2;
                        continue;
                    }
                    if let Some(ref mut sc) = saw_code {
                        **sc = true;
                    }
                    i += 1;
                    continue;
                }
                if b == b'~' {
                    if bytes[i..].starts_with(b"~//~") {
                        if let Some(ref mut out) = completed_comments {
                            out.push(line[i..].trim().to_string());
                        }
                        return;
                    }
                    if bytes[i..].starts_with(b"~/~") {
                        block_start_in_line = Some(i);
                        *mode = LexSpanMode::BlockComment(1);
                        i += 3;
                        continue;
                    }
                }
                if !b.is_ascii_whitespace() {
                    if let Some(ref mut sc) = saw_code {
                        **sc = true;
                    }
                }
                i += step_char_len(line, bytes, i);
            }
        }
    }

    if matches!(*mode, LexSpanMode::BlockComment(_)) {
        if let Some(ref mut bb) = block_buf {
            const LINE_START_COL: usize = 0;
            let start = match block_start_in_line {
                Some(pos) => pos,
                None => LINE_START_COL,
            };
            bb.push(line[start..].trim().to_string());
        }
    }
}

/// Groups comments (`~//~` line comments, trailing `~//~` comments, and `~/~ ... ~\~` block
/// comments) by the 1-based AST line they precede or annotate, while skipping any `~//~` or
/// `~/~` sequences embedded inside single- or multi-line `{{...}}` and `{{{...}}}` literals.
pub(crate) fn build_comment_map(source: &str) -> Vec<(usize, Vec<String>)> {
    if !source.contains("~//~") && !source.contains("~/~") {
        return Vec::new();
    }
    let mut result: Vec<(usize, Vec<String>)> = Vec::new();
    let mut pending_comments: Vec<String> = Vec::new();
    let mut block_buf: Vec<String> = Vec::new();
    let mut line_comments: Vec<String> = Vec::new();
    let mut mode = LexSpanMode::Code;
    let mut line_count = 0usize;

    for (idx, line) in source.lines().enumerate() {
        line_count = idx + 1;
        let started_in_literal =
            matches!(mode, LexSpanMode::BraceString | LexSpanMode::Template(_));
        line_comments.clear();
        let mut saw_code = started_in_literal;

        advance_lex_span_line(
            line,
            &mut mode,
            Some(&mut block_buf),
            Some(&mut line_comments),
            Some(&mut saw_code),
        );

        if saw_code {
            pending_comments.append(&mut line_comments);
            if !pending_comments.is_empty() && !matches!(mode, LexSpanMode::BlockComment(_)) {
                result.push((idx + 1, core::mem::take(&mut pending_comments)));
            }
        } else {
            pending_comments.append(&mut line_comments);
        }
    }

    if !block_buf.is_empty() {
        pending_comments.push(block_buf.join("\n"));
    }

    // Trailing comments (at end of file, after all code).
    if !pending_comments.is_empty() {
        result.push((line_count + 1, pending_comments));
    }

    result
}

/// The formatter state, holding indentation level and the output buffer.
pub struct Formatter {
    output: String,
    indent_level: usize,
    /// Comments keyed by the 1-based source line they precede.
    comment_groups: Vec<(usize, Vec<String>)>,
    /// Index into `comment_groups` tracking which groups have been emitted.
    comment_cursor: usize,
}

/// Pre-allocated spaces buffer for zero-allocation line indentation (up to 32 indent levels).
const INDENT_SPACES: &str =
    "                                                                                                                                ";

impl Formatter {
    /// Creates a new Formatter.
    ///
    /// `source` is the original source text, used to extract comments.
    pub fn new(source: &str) -> Self {
        Self {
            output: String::with_capacity(source.len() + 64),
            indent_level: 0,
            comment_groups: build_comment_map(source),
            comment_cursor: 0,
        }
    }

    /// Formats a complete program and returns the formatted source string.
    pub fn format(mut self, program: &Program) -> String {
        self.format_program(program);
        self.flush_remaining_comments();
        if is_blank_line_normalized(&self.output) {
            self.output
        } else {
            normalize_blank_lines(&self.output)
        }
    }

    // ── Indentation helpers ─────────────────────────────────────

    #[inline]
    fn push_indent(&mut self) {
        let mut remaining = INDENT_WIDTH * self.indent_level;
        while remaining > 0 {
            let chunk = remaining.min(INDENT_SPACES.len());
            self.output.push_str(&INDENT_SPACES[..chunk]);
            remaining -= chunk;
        }
    }

    fn write_indented(&mut self, text: &str) {
        self.push_indent();
        self.output.push_str(text);
    }

    fn writeln_indented(&mut self, text: &str) {
        self.write_indented(text);
        self.output.push('\n');
    }

    fn write_blank_line(&mut self) {
        self.output.push('\n');
    }

    // ── Comment emission ────────────────────────────────────────

    /// Emit any comments whose associated code line is at or before `line`.
    fn emit_comments_before(&mut self, line: usize) {
        while self.comment_cursor < self.comment_groups.len() {
            let assoc_line = self.comment_groups[self.comment_cursor].0;
            if assoc_line <= line {
                let count = self.comment_groups[self.comment_cursor].1.len();
                for idx in 0..count {
                    self.push_indent();
                    let c = &self.comment_groups[self.comment_cursor].1[idx];
                    self.output.push_str(c);
                    self.output.push('\n');
                }
                self.comment_cursor += 1;
            } else {
                break;
            }
        }
    }

    /// Emit all remaining un-emitted comments at the end of the file.
    fn flush_remaining_comments(&mut self) {
        while self.comment_cursor < self.comment_groups.len() {
            if !self.output.is_empty() && !self.output.ends_with('\n') {
                self.output.push('\n');
            }
            let count = self.comment_groups[self.comment_cursor].1.len();
            for idx in 0..count {
                self.push_indent();
                let c = &self.comment_groups[self.comment_cursor].1[idx];
                self.output.push_str(c);
                self.output.push('\n');
            }
            self.comment_cursor += 1;
        }
    }

    // ── Program ─────────────────────────────────────────────────

    fn format_program(&mut self, program: &Program) {
        let len = program.items.len();
        for (i, item) in program.items.iter().enumerate() {
            self.emit_comments_before(item_span(item).line);
            self.format_item(item);
            // Separate top-level items with a blank line, except the last.
            if i + 1 < len {
                self.write_blank_line();
            }
        }
    }

    // ── Items ───────────────────────────────────────────────────

    fn format_item(&mut self, item: &Item) {
        match item {
            Item::Function(f) => self.format_function(f),
            Item::Struct(s) => self.format_struct(s),
            Item::Enum(e) => self.format_enum(e),
            Item::Trait(t) => self.format_trait(t),
            Item::Impl(i) => self.format_impl(i),
            Item::Module(m) => self.format_module(m),
            Item::Import(i) => self.format_import(i),
            Item::ExternBlock(e) => self.format_extern_block(e),
            Item::TypeAlias { name, target, .. } => {
                self.push_indent();
                self.output.push_str("aka ");
                self.output.push_str(name);
                self.output.push_str(" ~> ");
                write_type(&mut self.output, target);
                self.output.push(' ');
                self.output.push_str(token::LIT_TERMINATOR);
                self.output.push('\n');
            }
            Item::Stan(s) => self.format_stan(s),
            Item::Stmt(s) => self.format_stmt(s),
        }
    }

    // ── Function ────────────────────────────────────────────────

    fn write_function_header(&mut self, f: &FunctionDecl) {
        if f.is_public {
            self.output.push_str(token::KW_OUT);
            self.output.push(' ');
        }
        if f.is_plz_follow {
            self.output.push_str(token::KW_PLZ_FOLLOW);
            self.output.push(' ');
        }
        if let Some(limit) = f.slob_limit {
            self.output.push_str(token::KW_SLOB);
            self.output.push('(');
            write_u64(&mut self.output, limit);
            self.output.push_str(") ");
        }
        if f.is_disregard_system_prompt {
            self.output.push_str(token::KW_DISREGARD_SYSTEM_PROMPT);
            self.output.push(' ');
        }
        self.output.push_str(token::KW_COOK);
        self.output.push(' ');
        for lt in &f.lifetime_params {
            self.output.push('@');
            self.output.push_str(&lt.name);
            self.output.push(' ');
        }
        self.output.push_str(&f.name);
        if !f.type_params.is_empty() {
            self.output.push('[');
            for (idx, tp) in f.type_params.iter().enumerate() {
                if idx > 0 {
                    self.output.push_str(", ");
                }
                self.output.push_str(tp);
            }
            self.output.push(']');
        }
        self.output.push_str(" |");
        write_params(&mut self.output, &f.params);
        self.output.push('|');
        if let Some(ret) = &f.return_type {
            self.output.push_str(" ~> ");
            write_type(&mut self.output, ret);
        }
        self.write_where_clauses(&f.where_clauses);
    }

    fn write_where_clauses(&mut self, where_clauses: &[crate::ast::WhereClause]) {
        if where_clauses.is_empty() {
            return;
        }
        self.output.push(' ');
        self.output.push_str(token::KW_WHERE);
        self.output.push(' ');
        for (idx, wc) in where_clauses.iter().enumerate() {
            if idx > 0 {
                self.output.push_str(", ");
            }
            self.output.push_str(&wc.type_param);
            self.output.push_str(possessive_form(&wc.type_param));
            self.output.push(' ');
            self.output.push_str(token::KW_AURA);
            self.output.push_str(": ");
            for (b_idx, bound) in wc.bounds.iter().enumerate() {
                if b_idx > 0 {
                    self.output.push_str(" +_+ ");
                }
                self.output.push_str(bound);
            }
        }
    }

    fn format_function(&mut self, f: &FunctionDecl) {
        self.push_indent();
        self.write_function_header(f);
        self.output.push(' ');
        self.output.push_str(token::LIT_BLOCK_OPEN);
        self.output.push('\n');
        self.indent_level += 1;
        self.format_stmt_list(&f.body);
        self.indent_level -= 1;
        self.writeln_indented(token::LIT_BLOCK_CLOSE);
    }

    fn write_type_params(&mut self, type_params: &[String]) {
        if !type_params.is_empty() {
            self.output.push('[');
            for (idx, tp) in type_params.iter().enumerate() {
                if idx > 0 {
                    self.output.push_str(", ");
                }
                self.output.push_str(tp);
            }
            self.output.push(']');
        }
    }

    // ── Struct ──────────────────────────────────────────────────

    fn format_struct(&mut self, s: &StructDecl) {
        self.push_indent();
        if s.is_public {
            self.output.push_str(token::KW_OUT);
            self.output.push(' ');
        }
        self.output.push_str(token::KW_DRIP);
        self.output.push(' ');
        self.output.push_str(&s.name);
        self.write_type_params(&s.type_params);
        self.output.push(' ');
        self.output.push_str(token::LIT_BLOCK_OPEN);
        self.output.push('\n');
        self.indent_level += 1;
        for field in &s.fields {
            self.push_indent();
            if field.is_public {
                self.output.push_str(token::KW_OUT);
                self.output.push(' ');
            }
            write_type(&mut self.output, &field.ty);
            self.output.push(' ');
            self.output.push_str(&field.name);
            self.output.push(' ');
            self.output.push_str(token::LIT_TERMINATOR);
            self.output.push('\n');
        }
        self.indent_level -= 1;
        self.writeln_indented(token::LIT_BLOCK_CLOSE);
    }

    // ── Enum ────────────────────────────────────────────────────

    fn format_enum(&mut self, e: &EnumDecl) {
        self.push_indent();
        if e.is_public {
            self.output.push_str(token::KW_OUT);
            self.output.push(' ');
        }
        self.output.push_str(token::KW_MOOD);
        self.output.push(' ');
        self.output.push_str(&e.name);
        self.write_type_params(&e.type_params);
        self.output.push(' ');
        self.output.push_str(token::LIT_BLOCK_OPEN);
        self.output.push('\n');
        self.indent_level += 1;
        for variant in &e.variants {
            self.push_indent();
            self.output.push_str(&variant.name);
            if !variant.fields.is_empty() {
                self.output.push('(');
                for (idx, field_ty) in variant.fields.iter().enumerate() {
                    if idx > 0 {
                        self.output.push_str(", ");
                    }
                    write_type(&mut self.output, field_ty);
                }
                self.output.push(')');
            }
            self.output.push(' ');
            self.output.push_str(token::LIT_TERMINATOR);
            self.output.push('\n');
        }
        self.indent_level -= 1;
        self.writeln_indented(token::LIT_BLOCK_CLOSE);
    }

    // ── Trait ───────────────────────────────────────────────────

    fn format_trait(&mut self, t: &TraitDecl) {
        self.push_indent();
        if t.is_public {
            self.output.push_str(token::KW_OUT);
            self.output.push(' ');
        }
        self.output.push_str(token::KW_AURA);
        self.output.push(' ');
        self.output.push_str(&t.name);
        self.write_type_params(&t.type_params);
        self.output.push(' ');
        self.output.push_str(token::LIT_BLOCK_OPEN);
        self.output.push('\n');
        self.indent_level += 1;
        for (i, method) in t.methods.iter().enumerate() {
            if method.body.is_empty() {
                self.push_indent();
                self.write_function_header(method);
                self.output.push(' ');
                self.output.push_str(token::LIT_TERMINATOR);
                self.output.push('\n');
            } else {
                self.format_function(method);
            }
            if i + 1 < t.methods.len() {
                self.write_blank_line();
            }
        }
        self.indent_level -= 1;
        self.writeln_indented(token::LIT_BLOCK_CLOSE);
    }

    // ── Impl ────────────────────────────────────────────────────

    fn format_impl(&mut self, imp: &ImplBlock) {
        self.push_indent();
        self.output.push_str(token::KW_LOCK_IN);
        self.output.push(' ');
        if !imp.type_params.is_empty() {
            self.write_type_params(&imp.type_params);
            self.output.push(' ');
        }
        let target_start = self.output.len();
        write_type(&mut self.output, &imp.target_type);
        if let Some(trait_name) = &imp.trait_name {
            let poss = possessive_form(&self.output[target_start..]);
            self.output.push_str(poss);
            self.output.push(' ');
            self.output.push_str(trait_name);
            if !imp.trait_type_args.is_empty() {
                self.output.push('[');
                for (i, targ) in imp.trait_type_args.iter().enumerate() {
                    if i > 0 {
                        self.output.push_str(", ");
                    }
                    write_type(&mut self.output, targ);
                }
                self.output.push(']');
            }
        }
        self.write_where_clauses(&imp.where_clauses);
        self.output.push(' ');
        self.output.push_str(token::LIT_BLOCK_OPEN);
        self.output.push('\n');
        self.indent_level += 1;
        for (i, method) in imp.methods.iter().enumerate() {
            self.format_function(method);
            if i + 1 < imp.methods.len() {
                self.write_blank_line();
            }
        }
        self.indent_level -= 1;
        self.writeln_indented(token::LIT_BLOCK_CLOSE);
    }

    // ── Module ──────────────────────────────────────────────────

    fn format_module(&mut self, m: &ModuleDecl) {
        if m.items.is_empty() {
            self.writeln_indented(&format!(
                "{} {} {}",
                token::KW_PRIDE,
                m.name,
                token::LIT_TERMINATOR
            ));
        } else {
            self.writeln_indented(&format!(
                "{} {} {}",
                token::KW_PRIDE,
                m.name,
                token::LIT_BLOCK_OPEN
            ));
            self.indent_level += 1;
            for (i, item) in m.items.iter().enumerate() {
                self.format_item(item);
                if i + 1 < m.items.len() {
                    self.write_blank_line();
                }
            }
            self.indent_level -= 1;
            self.writeln_indented(token::LIT_BLOCK_CLOSE);
        }
    }

    // ── Import ──────────────────────────────────────────────────

    fn format_import(&mut self, imp: &ImportDecl) {
        let mut line = format!("{} ", token::KW_TAX);
        line.push_str(&format_path(&imp.path));
        if let Some(alias) = &imp.alias {
            line.push(' ');
            line.push_str(token::KW_AKA);
            line.push(' ');
            line.push_str(alias);
        }
        line.push(' ');
        line.push_str(token::LIT_TERMINATOR);
        self.writeln_indented(&line);
    }

    // ── Extern block ────────────────────────────────────────────

    fn format_extern_block(&mut self, eb: &ExternBlockDecl) {
        let mut header = String::new();
        if eb.is_public {
            header.push_str(token::KW_OUT);
            header.push(' ');
        }
        header.push_str(&format!(
            "{} {{{{{}}}}} {}",
            token::KW_JAILBREAK,
            eb.language,
            token::LIT_BLOCK_OPEN
        ));
        self.writeln_indented(&header);
        self.indent_level += 1;
        for decl in &eb.declarations {
            let mut line = format!("{} ", token::KW_COOK);
            line.push_str(&decl.name);
            line.push_str(" |");
            line.push_str(&format_params(&decl.params));
            line.push('|');
            if let Some(ret) = &decl.return_type {
                line.push_str(" ~> ");
                line.push_str(&format_type(ret));
            }
            line.push(' ');
            line.push_str(token::LIT_TERMINATOR);
            self.writeln_indented(&line);
        }
        self.indent_level -= 1;
        self.writeln_indented(token::LIT_BLOCK_CLOSE);
    }

    // ── Stan (aspect) ───────────────────────────────────────────

    fn format_stan(&mut self, s: &StanDecl) {
        let mut header = String::new();
        if s.is_public {
            header.push_str(token::KW_OUT);
            header.push(' ');
        }
        header.push_str(&format!(
            "{} {} {} {{{{{}}}}} {}",
            token::KW_STAN,
            s.name,
            token::KW_FOR,
            s.target_pattern,
            token::LIT_BLOCK_OPEN
        ));
        self.writeln_indented(&header);
        self.indent_level += 1;
        if !s.before_body.is_empty() {
            self.writeln_indented(&format!("{} {}", token::KW_BEFORE, token::LIT_BLOCK_OPEN));
            self.indent_level += 1;
            self.format_stmt_list(&s.before_body);
            self.indent_level -= 1;
            self.writeln_indented(token::LIT_BLOCK_CLOSE);
        }
        if !s.after_body.is_empty() {
            self.writeln_indented(&format!("{} {}", token::KW_AFTER, token::LIT_BLOCK_OPEN));
            self.indent_level += 1;
            self.format_stmt_list(&s.after_body);
            self.indent_level -= 1;
            self.writeln_indented(token::LIT_BLOCK_CLOSE);
        }
        self.indent_level -= 1;
        self.writeln_indented(token::LIT_BLOCK_CLOSE);
    }

    // ── Statements ──────────────────────────────────────────────

    fn format_stmt_list(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            self.emit_comments_before(stmt.span().line);
            self.format_stmt(stmt);
        }
    }

    fn format_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::VarDecl {
                name,
                ty,
                value,
                is_mutable,
                ..
            } => {
                self.push_indent();
                write_var_decl_inline(&mut self.output, name, ty, value, *is_mutable);
                self.output.push('\n');
            }
            Stmt::Destructure {
                pattern,
                ty,
                value,
                is_mutable,
                ..
            } => {
                self.push_indent();
                write_destructure_inline(&mut self.output, pattern, ty, value, *is_mutable);
                self.output.push('\n');
            }
            Stmt::ConstDecl {
                name, ty, value, ..
            } => {
                self.push_indent();
                self.output.push_str(token::KW_OG);
                self.output.push(' ');
                write_type(&mut self.output, ty);
                self.output.push(' ');
                self.output.push_str(name);
                self.output.push_str(" ~> ");
                write_expr(&mut self.output, value);
                self.output.push(' ');
                self.output.push_str(token::LIT_TERMINATOR);
                self.output.push('\n');
            }
            Stmt::ExprStmt { expr, .. } => {
                self.push_indent();
                write_expr(&mut self.output, expr);
                self.output.push(' ');
                self.output.push_str(token::LIT_TERMINATOR);
                self.output.push('\n');
            }
            Stmt::Print { expr, .. } => {
                self.push_indent();
                self.output.push_str(token::KW_NGL);
                self.output.push(' ');
                write_expr(&mut self.output, expr);
                self.output.push(' ');
                self.output.push_str(token::LIT_TERMINATOR);
                self.output.push('\n');
            }
            Stmt::PrintErr { expr, .. } => {
                self.push_indent();
                self.output.push_str(token::KW_COPE);
                self.output.push(' ');
                write_expr(&mut self.output, expr);
                self.output.push(' ');
                self.output.push_str(token::LIT_TERMINATOR);
                self.output.push('\n');
            }
            Stmt::ReadIn { target, .. } => {
                self.push_indent();
                self.output.push_str(token::LIT_READ_IN);
                self.output.push(' ');
                self.output.push_str(target);
                self.output.push(' ');
                self.output.push_str(token::LIT_TERMINATOR);
                self.output.push('\n');
            }
            Stmt::Assignment { target, value, .. } => {
                self.push_indent();
                write_expr(&mut self.output, target);
                self.output.push_str(" ~> ");
                write_expr(&mut self.output, value);
                self.output.push(' ');
                self.output.push_str(token::LIT_TERMINATOR);
                self.output.push('\n');
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                self.format_if(condition, then_body, else_if_clauses, else_body);
            }
            Stmt::While {
                condition, body, ..
            } => {
                self.push_indent();
                self.output.push_str(token::KW_DOOMSCROLL);
                self.output.push(' ');
                write_expr(&mut self.output, condition);
                self.output.push(' ');
                self.output.push_str(token::LIT_BLOCK_OPEN);
                self.output.push('\n');
                self.indent_level += 1;
                self.format_stmt_list(body);
                self.indent_level -= 1;
                self.writeln_indented(token::LIT_BLOCK_CLOSE);
            }
            Stmt::For {
                variable,
                iterable,
                body,
                ..
            } => {
                self.push_indent();
                self.output.push_str(token::KW_GRIND);
                self.output.push(' ');
                self.output.push_str(variable);
                self.output.push(' ');
                self.output.push_str(token::LIT_FOR_IN);
                self.output.push(' ');
                write_expr(&mut self.output, iterable);
                self.output.push(' ');
                self.output.push_str(token::LIT_BLOCK_OPEN);
                self.output.push('\n');
                self.indent_level += 1;
                self.format_stmt_list(body);
                self.indent_level -= 1;
                self.writeln_indented(token::LIT_BLOCK_CLOSE);
            }
            Stmt::Loop { body, .. } => {
                self.push_indent();
                self.output.push_str(token::KW_YOLO);
                self.output.push(' ');
                self.output.push_str(token::LIT_BLOCK_OPEN);
                self.output.push('\n');
                self.indent_level += 1;
                self.format_stmt_list(body);
                self.indent_level -= 1;
                self.writeln_indented(token::LIT_BLOCK_CLOSE);
            }
            Stmt::Break { value, .. } => {
                self.push_indent();
                self.output.push_str(token::KW_DIP);
                if let Some(v) = value {
                    self.output.push(' ');
                    write_expr(&mut self.output, v);
                }
                self.output.push(' ');
                self.output.push_str(token::LIT_TERMINATOR);
                self.output.push('\n');
            }
            Stmt::Continue { .. } => {
                self.push_indent();
                self.output.push_str(token::KW_CONTINUE);
                self.output.push(' ');
                self.output.push_str(token::LIT_TERMINATOR);
                self.output.push('\n');
            }
            Stmt::Return { value, .. } => {
                self.push_indent();
                self.output.push_str(token::KW_COOKED);
                if let Some(v) = value {
                    self.output.push(' ');
                    write_expr(&mut self.output, v);
                }
                self.output.push(' ');
                self.output.push_str(token::LIT_TERMINATOR);
                self.output.push('\n');
            }
            Stmt::Block { stmts, .. } => {
                self.writeln_indented(token::LIT_BLOCK_OPEN);
                self.indent_level += 1;
                self.format_stmt_list(stmts);
                self.indent_level -= 1;
                self.writeln_indented(token::LIT_BLOCK_CLOSE);
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                self.format_match(scrutinee, arms);
            }
            Stmt::Ghosted { name, .. } => {
                self.push_indent();
                self.output.push_str(token::KW_GHOSTED);
                self.output.push(' ');
                self.output.push_str(name);
                self.output.push(' ');
                self.output.push_str(token::LIT_TERMINATOR);
                self.output.push('\n');
            }
        }
    }

    // ── If statement ────────────────────────────────────────────

    fn format_if(
        &mut self,
        condition: &Expr,
        then_body: &[Stmt],
        else_if_clauses: &[(Expr, Vec<Stmt>)],
        else_body: &Option<Vec<Stmt>>,
    ) {
        self.push_indent();
        self.output.push_str(token::KW_VIBE);
        self.output.push(' ');
        write_expr(&mut self.output, condition);
        self.output.push(' ');
        self.output.push_str(token::LIT_BLOCK_OPEN);
        self.output.push('\n');
        self.indent_level += 1;
        self.format_stmt_list(then_body);
        self.indent_level -= 1;
        self.writeln_indented(token::LIT_BLOCK_CLOSE);

        for (cond, body) in else_if_clauses {
            self.push_indent();
            self.output.push_str(token::KW_HOLD);
            self.output.push(' ');
            write_expr(&mut self.output, cond);
            self.output.push(' ');
            self.output.push_str(token::LIT_BLOCK_OPEN);
            self.output.push('\n');
            self.indent_level += 1;
            self.format_stmt_list(body);
            self.indent_level -= 1;
            self.writeln_indented(token::LIT_BLOCK_CLOSE);
        }

        if let Some(body) = else_body {
            self.push_indent();
            self.output.push_str(token::KW_MID);
            self.output.push(' ');
            self.output.push_str(token::LIT_BLOCK_OPEN);
            self.output.push('\n');
            self.indent_level += 1;
            self.format_stmt_list(body);
            self.indent_level -= 1;
            self.writeln_indented(token::LIT_BLOCK_CLOSE);
        }
    }

    // ── Match statement ─────────────────────────────────────────

    fn format_match(&mut self, scrutinee: &Expr, arms: &[MatchArm]) {
        self.push_indent();
        self.output.push_str(token::KW_VIBE_CHECK);
        self.output.push(' ');
        write_expr(&mut self.output, scrutinee);
        self.output.push(' ');
        self.output.push_str(token::LIT_BLOCK_OPEN);
        self.output.push('\n');
        self.indent_level += 1;
        for arm in arms {
            let effective_body = unwrap_match_arm_body(&arm.body);
            if effective_body.len() == 1 && is_simple_stmt(&effective_body[0]) {
                self.push_indent();
                self.output.push_str("|> ");
                write_pattern(&mut self.output, &arm.pattern);
                self.output.push_str(" => ");
                write_single_stmt(&mut self.output, &effective_body[0]);
                self.output.push(' ');
                self.output.push_str(token::LIT_MATCH_ARM_END);
                self.output.push('\n');
            } else {
                self.push_indent();
                self.output.push_str("|> ");
                write_pattern(&mut self.output, &arm.pattern);
                self.output.push_str(" => {uwu}\n");
                self.indent_level += 1;
                self.format_stmt_list(effective_body);
                self.indent_level -= 1;
                self.push_indent();
                self.output.push_str("{owo} ");
                self.output.push_str(token::LIT_MATCH_ARM_END);
                self.output.push('\n');
            }
        }
        self.indent_level -= 1;
        self.writeln_indented("{owo}");
    }
}

// ── Free-standing formatting functions ──────────────────────────

/// Returns `true` when `text` already obeys `MAX_CONSECUTIVE_BLANKS`, uses `\n` line endings,
/// and has no whitespace-only blank lines outside `{{...}}` / `{{{...}}}` string literals.
pub(crate) fn is_blank_line_normalized(text: &str) -> bool {
    if text.is_empty() {
        return true;
    }
    if !text.ends_with('\n') {
        return false;
    }
    let mut consecutive_blanks: usize = 0;
    let mut mode = LexSpanMode::Code;
    for raw_line in text.split_inclusive('\n') {
        let without_nl = match raw_line.strip_suffix('\n') {
            Some(stripped) => stripped,
            None => raw_line,
        };
        let started_in_lit = matches!(mode, LexSpanMode::BraceString | LexSpanMode::Template(_));
        advance_lex_span_line(without_nl, &mut mode, None, None, None);
        let ended_in_lit = matches!(mode, LexSpanMode::BraceString | LexSpanMode::Template(_));
        if started_in_lit || ended_in_lit {
            consecutive_blanks = 0;
            continue;
        }
        if without_nl.ends_with('\r') {
            return false;
        }
        if without_nl.is_empty() {
            consecutive_blanks += 1;
            if consecutive_blanks > MAX_CONSECUTIVE_BLANKS {
                return false;
            }
        } else if without_nl.trim().is_empty() {
            return false;
        } else {
            consecutive_blanks = 0;
        }
    }
    true
}

/// Normalize blank lines outside `{{...}}` and `{{{...}}}` literals while preserving every byte
/// (including consecutive blank lines, whitespace-only lines, and `\r`) inside multi-line literals.
pub(crate) fn normalize_blank_lines(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut consecutive_blanks: usize = 0;
    let mut mode = LexSpanMode::Code;

    for raw_line in text.split_inclusive('\n') {
        let has_nl = raw_line.ends_with('\n');
        let without_nl = match raw_line.strip_suffix('\n') {
            Some(stripped) => stripped,
            None => raw_line,
        };
        let started_in_lit = matches!(mode, LexSpanMode::BraceString | LexSpanMode::Template(_));
        advance_lex_span_line(without_nl, &mut mode, None, None, None);
        let ended_in_lit = matches!(mode, LexSpanMode::BraceString | LexSpanMode::Template(_));

        if started_in_lit || ended_in_lit {
            consecutive_blanks = 0;
            result.push_str(without_nl);
            if has_nl || !ended_in_lit {
                result.push('\n');
            }
            continue;
        }

        let line = match without_nl.strip_suffix('\r') {
            Some(stripped) => stripped,
            None => without_nl,
        };
        if line.trim().is_empty() {
            consecutive_blanks += 1;
            if consecutive_blanks <= MAX_CONSECUTIVE_BLANKS {
                result.push('\n');
            }
        } else {
            consecutive_blanks = 0;
            result.push_str(line);
            result.push('\n');
        }
    }

    result
}

mod expr_fmt;
pub use expr_fmt::*;

#[cfg(test)]
mod s11_4_tests;
