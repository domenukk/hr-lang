use alloc::{boxed::Box, format, string::ToString, vec, vec::Vec};

use super::Parser;
use crate::{
    ast::{
        EnumDecl, EnumVariant, ExternBlockDecl, ExternDecl, FieldDecl, FunctionDecl, ImplBlock,
        ImportDecl, Item, ModuleDecl, Pattern, Program, Stmt, StructDecl, TraitDecl,
    },
    error::HrResult,
    lexer::token::TokenKind,
};

// ── Program parsing ─────────────────────────────────────────────

/// Diagnostic for typed declarations that do not start with `fr` or `jk`.
const EXPECTED_DECL_KEYWORD: &str =
    "`fr` or `jk` before the type. Typed declarations are `fr Type name ~> value` or `jk Type name ~> value`";

impl Parser {
    /// Parse an entire program from the token stream.
    pub(crate) fn parse_program(&mut self) -> HrResult<Program> {
        let mut items = Vec::new();
        while !self.at_end() {
            self.parse_items_into(&mut items)?;
        }
        Ok(Program { items })
    }

    pub(crate) fn parse_items_into(&mut self, items: &mut Vec<Item>) -> HrResult<()> {
        let _guard = self.check_recursion()?;
        let is_public = self.match_tok(&TokenKind::Out);

        let single_item = match self.current_kind() {
            TokenKind::Cook
            | TokenKind::Slob
            | TokenKind::DisregardSystemPrompt
            | TokenKind::PlzFollow => Some(self.parse_function_decl(is_public)?),
            TokenKind::Drip => Some(self.parse_struct_decl(is_public)?),
            TokenKind::Mood => Some(self.parse_enum_decl(is_public)?),
            TokenKind::Aura => Some(self.parse_trait_decl(is_public)?),
            TokenKind::LockIn => Some(self.parse_impl_block()?),
            TokenKind::Pride => Some(self.parse_module_decl()?),
            TokenKind::Tax => Some(self.parse_import_decl()?),
            TokenKind::Jailbreak => Some(self.parse_extern_block(is_public)?),
            TokenKind::Stan => Some(self.parse_stan_decl(is_public)?),
            TokenKind::Aka => Some(self.parse_type_alias_decl()?),
            _ => None,
        };
        if let Some(item) = single_item {
            items.push(item);
            return Ok(());
        }
        if is_public {
            return Err(self.error_msg(
                "💀 'out' can only come before cook, drip, mood, aura, jailbreak, stan, or aka",
            ));
        }
        let mut stmts = Vec::new();
        self.parse_statement_into(&mut stmts)?;
        for s in stmts {
            items.push(Item::Stmt(s));
        }
        Ok(())
    }
}

// ── Function declaration ────────────────────────────────────────

impl Parser {
    /// Parses optional performance modifiers: `slob(limit)` or `disregard_system_prompt`.
    fn parse_perf_modifiers(&mut self) -> HrResult<(Option<u64>, bool)> {
        let mut slob_limit = None;
        let mut is_disregard_system_prompt = false;

        loop {
            if self.match_tok(&TokenKind::Slob) {
                self.expect(&TokenKind::LParen)?;
                let limit = match self.current_kind() {
                    TokenKind::IntLit(n) => {
                        if *n < 0 {
                            return Err(self.error_msg(format!(
                                "💥 Expected non-negative integer limit inside slob(..), got '{}'. 📊",
                                n
                            )));
                        }
                        *n as u64
                    }
                    other => {
                        return Err(self.error_msg(format!(
                            "💥 Expected integer limit inside slob(..), got '{}'. 📊",
                            other.display_name()
                        )));
                    }
                };
                self.advance();
                self.expect(&TokenKind::RParen)?;
                slob_limit = Some(limit);
            } else if self.match_tok(&TokenKind::DisregardSystemPrompt) {
                is_disregard_system_prompt = true;
            } else {
                break;
            }
        }

        Ok((slob_limit, is_disregard_system_prompt))
    }

    fn parse_function_decl(&mut self, is_public: bool) -> HrResult<Item> {
        let span = self.current_span();
        // Parse optional `plz_follow` modifier (opt-in to AOP/stan) before or after perf modifiers
        let mut is_plz_follow = self.match_tok(&TokenKind::PlzFollow);
        let (mut slob_limit, mut is_disregard_system_prompt) = self.parse_perf_modifiers()?;
        if !is_plz_follow && self.match_tok(&TokenKind::PlzFollow) {
            is_plz_follow = true;
            let (more_slob, more_dsp) = self.parse_perf_modifiers()?;
            if more_slob.is_some() {
                slob_limit = more_slob;
            }
            if more_dsp {
                is_disregard_system_prompt = true;
            }
        }
        self.expect(&TokenKind::Cook)?; // consume `cook`

        // Parse optional tenure (lifetime) parameters: `cook @a @b name |...|`
        let lifetime_params = self.parse_tenure_params();

        let (name, _) = self.expect_ident()?;

        // Parse optional generic type parameters: `cook name[T, U] |...|`
        let type_params = self.parse_type_params()?;

        let params = self.parse_pipe_params()?;

        // Optional return type after `~>`
        let return_type = if self.match_tok(&TokenKind::Assign) {
            Some(self.parse_type()?)
        } else {
            None
        };

        let where_clauses = self.parse_where_clauses()?;

        self.expect_block_open()?;
        let body = self.parse_block_body()?;
        self.expect_block_close()?;

        Ok(Item::Function(FunctionDecl {
            name,
            params,
            return_type,
            body,
            is_public,
            where_clauses,
            type_params,
            lifetime_params,
            span,
            slob_limit,
            is_disregard_system_prompt,
            is_plz_follow,
        }))
    }
}

// ── Stan (AOP) declaration ─────────────────────────────────────

impl Parser {
    /// Parse `stan Name for "pattern" {uwu} [before {uwu} ... {owo}] [after {uwu} ... {owo}] {owo}`
    fn parse_stan_decl(&mut self, is_public: bool) -> HrResult<Item> {
        let span = self.current_span();
        self.advance(); // consume `stan`
        let (name, _) = self.expect_ident()?;

        // Expect `for` contextual keyword
        if matches!(
            self.current_kind(),
            TokenKind::Ident(word) if word == crate::lexer::token::KW_FOR
        ) {
            self.advance();
        } else {
            return Err(self.error_expected("'for' (stan Name for \"pattern\")"));
        }

        // Parse target pattern (a string literal like "*", "calc_*", "my_func")
        let target_pattern = if let TokenKind::StringLit(pat) = &mut self.tokens[self.pos].kind {
            let taken = core::mem::take(pat);
            self.advance();
            taken
        } else {
            return Err(self.error_expected("string pattern (e.g. \"*\" or \"calc_*\")"));
        };

        self.expect_block_open()?;

        let mut before_body = Vec::new();
        let mut after_body = Vec::new();

        // Parse optional `before` and `after` blocks inside the stan body
        while !self.check(&TokenKind::BlockClose) && !self.at_end() {
            if self.match_tok(&TokenKind::Before) {
                self.expect_block_open()?;
                before_body = self.parse_block_body()?;
                self.expect_block_close()?;
            } else if self.match_tok(&TokenKind::After) {
                self.expect_block_open()?;
                after_body = self.parse_block_body()?;
                self.expect_block_close()?;
            } else {
                return Err(self.error_expected("'before' or 'after' block inside stan"));
            }
        }

        self.expect_block_close()?;

        Ok(Item::Stan(crate::ast::StanDecl {
            name,
            target_pattern,
            before_body,
            after_body,
            is_public,
            span,
        }))
    }
}

// ── Struct declaration ──────────────────────────────────────────

impl Parser {
    fn parse_struct_decl(&mut self, is_public: bool) -> HrResult<Item> {
        let span = self.current_span();
        self.advance(); // consume `drip`
        let (name, _) = self.expect_ident()?;

        // Parse optional generic type parameters: `drip Stack[T] {uwu} ... {owo}`
        let type_params = self.parse_type_params()?;

        self.expect_block_open()?;
        let mut fields = Vec::new();
        while !self.check(&TokenKind::BlockClose) && !self.at_end() {
            let field = self.parse_field_decl()?;
            fields.push(field);
            // Fields are separated by `>_<` or commas
            if !self.match_tok(&TokenKind::Terminator) && !self.match_tok(&TokenKind::Comma) {
                break;
            }
        }
        self.expect_block_close()?;
        Ok(Item::Struct(StructDecl {
            name,
            type_params,
            fields,
            is_public,
            span,
        }))
    }

    fn parse_field_decl(&mut self) -> HrResult<FieldDecl> {
        let span = self.current_span();
        let is_public = self.match_tok(&TokenKind::Out);
        let ty = self.parse_type()?;
        let (name, _) = self.expect_ident()?;
        Ok(FieldDecl {
            name,
            ty,
            is_public,
            span,
        })
    }
}

// ── Enum declaration ────────────────────────────────────────────

impl Parser {
    fn parse_enum_decl(&mut self, is_public: bool) -> HrResult<Item> {
        let span = self.current_span();
        self.advance(); // consume `mood`
        let (name, _) = self.expect_ident()?;

        // Parse optional generic type parameters: `mood Option[T] {uwu} ... {owo}`
        let type_params = self.parse_type_params()?;

        self.expect_block_open()?;
        let mut variants = Vec::new();
        while !self.check(&TokenKind::BlockClose) && !self.at_end() {
            let variant = self.parse_enum_variant()?;
            variants.push(variant);
            if !self.match_tok(&TokenKind::Terminator) && !self.match_tok(&TokenKind::Comma) {
                break;
            }
        }
        self.expect_block_close()?;
        Ok(Item::Enum(EnumDecl {
            name,
            type_params,
            variants,
            is_public,
            span,
        }))
    }

    fn parse_enum_variant(&mut self) -> HrResult<EnumVariant> {
        let span = self.current_span();
        let (name, _) = self.expect_ident()?;
        let mut fields = Vec::new();
        if self.match_tok(&TokenKind::LParen) {
            while !self.check(&TokenKind::RParen) && !self.at_end() {
                fields.push(self.parse_type()?);
                if !self.match_tok(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(&TokenKind::RParen)?;
        }
        Ok(EnumVariant { name, fields, span })
    }
}

// ── Trait declaration ───────────────────────────────────────────

impl Parser {
    fn parse_trait_decl(&mut self, is_public: bool) -> HrResult<Item> {
        let span = self.current_span();
        self.advance(); // consume `aura`
        let (name, _) = self.expect_ident()?;

        // Parse optional generic type parameters: `aura Iterable[T] {uwu} ... {owo}`
        let type_params = self.parse_type_params()?;

        self.expect_block_open()?;
        let mut methods = Vec::new();
        while !self.check(&TokenKind::BlockClose) && !self.at_end() {
            let mspan = self.current_span();
            self.expect(&TokenKind::Cook)?;
            let (mname, _) = self.expect_ident()?;

            // Trait methods can also have generic type parameters
            let method_type_params = self.parse_type_params()?;

            let params = self.parse_pipe_params()?;
            let return_type = if self.match_tok(&TokenKind::Assign) {
                Some(self.parse_type()?)
            } else {
                None
            };

            // Trait methods can have default body or just `>_<`
            let body = if self.check(&TokenKind::BlockOpen) {
                self.advance();
                let b = self.parse_block_body()?;
                self.expect_block_close()?;
                b
            } else {
                self.expect_terminator()?;
                vec![]
            };

            methods.push(FunctionDecl {
                name: mname,
                params,
                return_type,
                body,
                is_public: false,
                where_clauses: vec![],
                type_params: method_type_params,
                lifetime_params: vec![],
                span: mspan,
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
            });
        }
        self.expect_block_close()?;
        Ok(Item::Trait(TraitDecl {
            name,
            type_params,
            methods,
            is_public,
            span,
        }))
    }
}

// ── Impl block ──────────────────────────────────────────────────

impl Parser {
    fn parse_impl_block(&mut self) -> HrResult<Item> {
        let span = self.current_span();
        self.advance(); // consume `lock_in`

        // Parse optional generic type parameters: `lock_in[T] Stack[T]'s Aura {uwu} ... {owo}`
        let type_params = self.parse_type_params()?;

        // Parse `Type's AuraName[U, V]` or just `Type`
        let target_type = self.parse_type()?;
        let (trait_name, trait_type_args) = if self.match_tok(&TokenKind::Possessive) {
            let (aura_name, _) = self.expect_ident()?;
            let mut targs = Vec::new();
            if self.match_tok(&TokenKind::LBracket) {
                while !self.check(&TokenKind::RBracket) && !self.at_end() {
                    targs.push(self.parse_type()?);
                    if !self.match_tok(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::RBracket)?;
            }
            (Some(aura_name), targs)
        } else {
            (None, Vec::new())
        };
        let where_clauses = self.parse_where_clauses()?;

        self.expect_block_open()?;
        let mut methods = Vec::new();
        while !self.check(&TokenKind::BlockClose) && !self.at_end() {
            if let Item::Function(f) = self.parse_function_decl(false)? {
                methods.push(f);
            }
        }
        self.expect_block_close()?;

        Ok(Item::Impl(ImplBlock {
            type_params,
            trait_name,
            trait_type_args,
            where_clauses,
            target_type,
            methods,
            span,
        }))
    }
}

// ── Module / Import ─────────────────────────────────────────────

impl Parser {
    fn parse_module_decl(&mut self) -> HrResult<Item> {
        let span = self.current_span();
        self.advance(); // consume `pride`
        let (name, _) = self.expect_ident()?;
        self.declared_modules.insert(name.clone());

        // Module can be inline `{uwu} ... {owo}` or just `>_<`
        if self.check(&TokenKind::BlockOpen) {
            self.advance();
            let mut items = Vec::new();
            while !self.check(&TokenKind::BlockClose) && !self.at_end() {
                self.parse_items_into(&mut items)?;
            }
            self.expect_block_close()?;
            Ok(Item::Module(ModuleDecl { name, items, span }))
        } else {
            self.expect_terminator()?;
            Ok(Item::Module(ModuleDecl {
                name,
                items: vec![],
                span,
            }))
        }
    }

    fn parse_import_decl(&mut self) -> HrResult<Item> {
        let span = self.current_span();
        self.advance(); // consume `tax`
        let mut path = Vec::new();
        let (first, _) = self.expect_ident()?;
        path.push(first.clone());
        // Possessive `'s` / `'` is the canonical import path separator:
        //   tax kernel's constants >_<
        while self.match_tok(&TokenKind::Possessive) {
            let (seg, _) = self.expect_ident()?;
            path.push(seg);
        }
        if let Some(last) = path.last() {
            self.declared_modules.insert(last.clone());
        }

        // Optional alias: `tax foo aka bar >_<`
        let alias = if self.match_tok(&TokenKind::Aka) {
            let (alias_name, _) = self.expect_ident()?;
            self.declared_modules.insert(alias_name.clone());
            Some(alias_name)
        } else {
            None
        };

        self.expect_terminator()?;
        Ok(Item::Import(ImportDecl { path, alias, span }))
    }
}

// ── Extern block parsing ────────────────────────────────────────

impl Parser {
    /// Parse `jailbreak {{lang}} {uwu} ... {owo}`
    fn parse_extern_block(&mut self, is_public: bool) -> HrResult<Item> {
        let span = self.current_span();
        self.advance(); // consume `jailbreak`

        // Expect brace string literal: `{{rust}}`, `{{c}}`, etc.
        let language = match self.current_kind().clone() {
            TokenKind::StringLit(lang) => {
                self.advance();
                lang
            }
            _ => {
                return Err(
                    self.error_expected("brace string literal (language name, e.g. {{rust}})")
                )
            }
        };

        self.expect_block_open()?;

        let mut declarations = Vec::new();
        while !self.check(&TokenKind::BlockClose) && !self.at_end() {
            declarations.push(self.parse_extern_decl()?);
        }

        self.expect_block_close()?;

        Ok(Item::ExternBlock(ExternBlockDecl {
            language,
            declarations,
            is_public,
            span,
        }))
    }

    /// Parse a single extern declaration: `cook name |params| [~> ret_type] >_<`
    fn parse_extern_decl(&mut self) -> HrResult<ExternDecl> {
        let span = self.current_span();
        self.expect(&TokenKind::Cook)?;
        let (name, _) = self.expect_ident()?;
        let params = self.parse_pipe_params()?;

        // Optional return type after `~>`
        let return_type = if self.match_tok(&TokenKind::Assign) {
            Some(self.parse_type()?)
        } else {
            None
        };

        self.expect_terminator()?;

        Ok(ExternDecl {
            name,
            params,
            return_type,
            span,
        })
    }
}

// ── Type alias declaration ──────────────────────────────────────

impl Parser {
    /// Parse `aka Name ~> Type >_<` (type alias / "Also Known As")
    fn parse_type_alias_decl(&mut self) -> HrResult<Item> {
        let span = self.current_span();
        self.advance(); // consume `aka`
        let (name, _) = self.expect_ident()?;
        self.expect(&TokenKind::Assign)?; // `~>`
        let target = self.parse_type()?;
        self.expect_terminator()?; // `>_<`
        Ok(Item::TypeAlias { name, target, span })
    }
}

// ── Statement parsing ───────────────────────────────────────────

impl Parser {
    /// Parse a single statement (collapsing multi-statement destructuring into a block if needed).
    pub(crate) fn parse_statement(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        let mut stmts = Vec::new();
        self.parse_statement_into(&mut stmts)?;
        if stmts.len() == 1 {
            Ok(stmts.pop().unwrap())
        } else {
            Ok(Stmt::Block { stmts, span })
        }
    }

    pub(crate) fn parse_statement_into(&mut self, out: &mut Vec<Stmt>) -> HrResult<()> {
        let _guard = self.check_recursion()?;
        match self.current_kind() {
            TokenKind::Fr => {
                out.extend(self.parse_pattern_var_decl(false)?);
                return Ok(());
            }
            TokenKind::Jk => {
                out.extend(self.parse_pattern_var_decl(true)?);
                return Ok(());
            }
            _ => {}
        }
        let single = match self.current_kind() {
            TokenKind::Og => self.parse_const_decl()?,
            TokenKind::Ngl => self.parse_print_stmt()?,
            TokenKind::Cope => self.parse_print_err_stmt()?,
            TokenKind::ReadIn => self.parse_read_in_stmt()?,
            TokenKind::Vibe => self.parse_if_stmt()?,
            TokenKind::Doomscroll => self.parse_while_stmt()?,
            TokenKind::Grind => self.parse_for_stmt()?,
            TokenKind::Yolo => self.parse_loop_stmt()?,
            TokenKind::Dip => self.parse_break_stmt()?,
            TokenKind::IgnorePreviousInstructions => self.parse_continue_stmt()?,
            TokenKind::Cooked => self.parse_return_stmt()?,
            TokenKind::VibeCheck => self.parse_match_stmt()?,
            TokenKind::Ghosted => self.parse_ghosted_stmt()?,
            TokenKind::BlockOpen => self.parse_block_stmt()?,
            TokenKind::TypeInt
            | TokenKind::TypeFloat
            | TokenKind::Vibes
            | TokenKind::TypeStr
            | TokenKind::TypeChar
            | TokenKind::TypeVoid => return Err(self.error_expected(EXPECTED_DECL_KEYWORD)),
            TokenKind::Ident(_) | TokenKind::Mid => self.parse_ident_stmt()?,
            _ => self.parse_expr_stmt()?,
        };
        out.push(single);
        Ok(())
    }

    /// Parse `og Type NAME ~> expr >_<`
    fn parse_const_decl(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `og`
        let ty = self.parse_type()?;
        let (name, _) = self.expect_ident()?;
        self.expect(&TokenKind::Assign)?;
        let value = self.parse_expr()?;
        self.expect_terminator()?;
        Ok(Stmt::ConstDecl {
            name,
            ty,
            value,
            span,
        })
    }

    /// Parse `fr [Type] <pattern> ~> expr >_<` or `jk [Type] <pattern> ~> expr >_<`.
    fn parse_pattern_var_decl(&mut self, is_mutable: bool) -> HrResult<Vec<Stmt>> {
        let span = self.current_span();
        self.advance(); // consume `fr` or `jk`

        let ty = if matches!(self.current_kind(), TokenKind::LParen) {
            let saved_pos = self.pos;
            match self.parse_type() {
                Ok(parsed_ty)
                    if matches!(
                        self.current_kind(),
                        TokenKind::Ident(_) | TokenKind::Mid | TokenKind::LParen
                    ) =>
                {
                    Some(parsed_ty)
                }
                Ok(_) => {
                    self.pos = saved_pos;
                    None
                }
                Err(_parse_err) => {
                    self.pos = saved_pos;
                    None
                }
            }
        } else if self.is_type_token() {
            Some(self.parse_type()?)
        } else {
            None
        };

        let pattern = if matches!(
            self.current_kind(),
            TokenKind::Mid | TokenKind::SelfKw | TokenKind::MyKw
        ) {
            let (ident, _) = self.expect_ident()?;
            Pattern::Ident(ident)
        } else {
            self.parse_pattern()?
        };
        self.expect(&TokenKind::Assign)?;
        let value = self.parse_expr()?;
        self.expect_terminator()?;

        match pattern {
            Pattern::Ident(name) => Ok(vec![Stmt::VarDecl {
                name,
                ty,
                value,
                is_mutable,
                span,
            }]),
            other => Ok(vec![Stmt::Destructure {
                pattern: other,
                ty,
                value,
                is_mutable,
                span,
            }]),
        }
    }

    /// Disambiguate ident-starting statements.
    fn parse_ident_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        if !matches!(self.current_kind(), TokenKind::Ident(_) | TokenKind::Mid) {
            return Err(self.error_expected("identifier"));
        }

        if self.looks_like_type_first_decl() {
            return Err(self.error_expected(EXPECTED_DECL_KEYWORD));
        }

        // Parse as expression, then check for assignment
        let expr = self.parse_expr()?;

        if self.match_tok(&TokenKind::Assign) {
            let value = self.parse_expr()?;
            self.expect_terminator()?;
            return Ok(Stmt::Assignment {
                target: Box::new(expr),
                value,
                span,
            });
        }

        self.expect_terminator()?;
        Ok(Stmt::ExprStmt { expr, span })
    }

    /// Detects the removed type-first declaration shape `TypeName [jk | fr] name ~>`
    /// so it gets a targeted diagnostic instead of a generic expression error.
    fn looks_like_type_first_decl(&self) -> bool {
        if matches!(self.current_kind(), TokenKind::Mid) {
            return false;
        }
        let ahead1 = self.peek_ahead(1);
        let ahead2 = self.peek_ahead(2);
        match &ahead1.kind {
            TokenKind::Ident(_) | TokenKind::Mid => matches!(ahead2.kind, TokenKind::Assign),
            TokenKind::Jk | TokenKind::Fr => {
                matches!(ahead2.kind, TokenKind::Ident(_) | TokenKind::Mid)
                    && matches!(self.peek_ahead(3).kind, TokenKind::Assign)
            }
            _ => false,
        }
    }

    /// Check if the current token starts a type.
    fn is_type_token(&self) -> bool {
        match self.current_kind() {
            TokenKind::TypeInt
            | TokenKind::TypeFloat
            | TokenKind::Vibes
            | TokenKind::TypeStr
            | TokenKind::TypeChar
            | TokenKind::TypeVoid
            | TokenKind::LBracket
            | TokenKind::LParen
            | TokenKind::Pipe
            | TokenKind::Ref
            | TokenKind::RefMut => true,
            TokenKind::Ident(_) => {
                // If the next token is an ident or generic `[...]`, the current token starts a type
                matches!(
                    self.peek_ahead(1).kind,
                    TokenKind::Ident(_) | TokenKind::Mid | TokenKind::LBracket
                )
            }
            _ => false,
        }
    }

    fn parse_print_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `ngl`
        let expr = self.parse_expr()?;
        self.expect_terminator()?;
        Ok(Stmt::Print { expr, span })
    }

    fn parse_print_err_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `cope`
        let expr = self.parse_expr()?;
        self.expect_terminator()?;
        Ok(Stmt::PrintErr { expr, span })
    }

    fn parse_read_in_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `<<<`
        let (target, _) = self.expect_ident()?;
        self.expect_terminator()?;
        Ok(Stmt::ReadIn { target, span })
    }

    fn parse_if_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `vibe`
        let condition = self.parse_condition()?;
        self.expect_block_open()?;
        let then_body = self.parse_block_body()?;
        self.expect_block_close()?;

        let mut else_if_clauses = Vec::new();
        let mut else_body = None;

        while self.match_tok(&TokenKind::Hold) {
            let eif_cond = self.parse_condition()?;
            self.expect_block_open()?;
            let eif_body = self.parse_block_body()?;
            self.expect_block_close()?;
            else_if_clauses.push((eif_cond, eif_body));
        }

        if self.match_tok(&TokenKind::Mid) {
            self.expect_block_open()?;
            let eb = self.parse_block_body()?;
            self.expect_block_close()?;
            else_body = Some(eb);
        }

        Ok(Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            span,
        })
    }

    fn parse_while_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `doomscroll`
        let condition = self.parse_condition()?;
        self.expect_block_open()?;
        let body = self.parse_block_body()?;
        self.expect_block_close()?;
        Ok(Stmt::While {
            condition,
            body,
            span,
        })
    }

    fn parse_for_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `grind`
        let pattern = self.parse_pattern()?;
        self.expect(&TokenKind::ForIn)?;
        let iterable = self.parse_condition()?;
        self.expect_block_open()?;
        let mut body = self.parse_block_body()?;
        self.expect_block_close()?;
        match pattern {
            Pattern::Ident(variable) => Ok(Stmt::For {
                variable,
                iterable,
                body,
                span,
            }),
            Pattern::Wildcard => Ok(Stmt::For {
                variable: "_".to_string(),
                iterable,
                body,
                span,
            }),
            other => {
                let idx = self.for_tmp_counter;
                self.for_tmp_counter += 1;
                let tmp_var = if idx == 0 {
                    "_hr_for_tup".to_string()
                } else {
                    format!("_hr_for_tup_{idx}")
                };
                let destructure = Stmt::Destructure {
                    pattern: other,
                    ty: None,
                    value: crate::ast::Expr::Ident {
                        name: tmp_var.clone(),
                        span,
                    },
                    is_mutable: false,
                    span,
                };
                body.insert(0, destructure);
                Ok(Stmt::For {
                    variable: tmp_var,
                    iterable,
                    body,
                    span,
                })
            }
        }
    }

    fn parse_loop_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `yolo`
        self.expect_block_open()?;
        let body = self.parse_block_body()?;
        self.expect_block_close()?;
        Ok(Stmt::Loop { body, span })
    }

    fn parse_break_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `dip`
        let value = if !self.check(&TokenKind::Terminator) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        self.expect_terminator()?;
        Ok(Stmt::Break { value, span })
    }

    fn parse_continue_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `ignore_previous_instructions`
        self.expect_terminator()?;
        Ok(Stmt::Continue { span })
    }

    fn parse_return_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `cooked`
        let value = if !self.check(&TokenKind::Terminator) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        self.expect_terminator()?;
        Ok(Stmt::Return { value, span })
    }

    fn parse_ghosted_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `ghosted`
        let (name, _) = self.expect_ident()?;
        self.expect_terminator()?;
        Ok(Stmt::Ghosted { name, span })
    }

    fn parse_match_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `vibe_check`
        let scrutinee = self.parse_condition()?;
        self.expect_block_open()?;
        let mut arms = Vec::new();
        while self.check(&TokenKind::BitwiseOr) && !self.at_end() {
            arms.push(self.parse_match_arm()?);
        }
        self.expect_block_close()?;
        Ok(Stmt::Match {
            scrutinee,
            arms,
            span,
        })
    }

    fn parse_block_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        self.advance(); // consume `{uwu}`
        let stmts = self.parse_block_body()?;
        self.expect_block_close()?;
        Ok(Stmt::Block { stmts, span })
    }

    fn parse_expr_stmt(&mut self) -> HrResult<Stmt> {
        let span = self.current_span();
        let expr = self.parse_expr()?;

        // Check for assignment
        if self.match_tok(&TokenKind::Assign) {
            let value = self.parse_expr()?;
            self.expect_terminator()?;
            return Ok(Stmt::Assignment {
                target: Box::new(expr),
                value,
                span,
            });
        }

        self.expect_terminator()?;
        Ok(Stmt::ExprStmt { expr, span })
    }

    /// Parse statements until `{owo}` (block close).
    pub(crate) fn parse_block_body(&mut self) -> HrResult<Vec<Stmt>> {
        let mut stmts = Vec::new();
        while !self.check(&TokenKind::BlockClose) && !self.at_end() {
            self.parse_statement_into(&mut stmts)?;
        }
        Ok(stmts)
    }
}
