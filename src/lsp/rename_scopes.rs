//! AST + token-span lexical scope resolution for scope-aware LSP symbol rename.

use std::collections::{HashMap, HashSet};

use crate::{
    ast::{Expr, FunctionDecl, Item, MatchArm, Param, Pattern, Program, Stmt},
    lexer::token::{Token, TokenKind},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct BindingId(usize);

#[derive(Debug, Clone)]
struct ScopeBinding {
    id: BindingId,
    name: String,
    decl_ident_byte: Option<usize>,
    visible_from_byte: usize,
}

#[derive(Debug, Clone)]
struct LexicalScope {
    parent: Option<usize>,
    byte_start: usize,
    byte_end: usize,
    bindings: Vec<ScopeBinding>,
}

pub(super) struct ScopeIndex {
    scopes: Vec<LexicalScope>,
}

impl ScopeIndex {
    pub(super) fn build(program: &Program, tokens: &[Token], source_len: usize) -> Self {
        let block_pairs = match_block_pairs(tokens);
        let mut enum_variants = HashSet::new();
        collect_enum_variants(&program.items, &mut enum_variants);

        let mut builder = ScopeBuilder {
            tokens,
            block_pairs,
            enum_variants,
            scopes: vec![LexicalScope {
                parent: None,
                byte_start: 0,
                byte_end: source_len.saturating_add(1),
                bindings: Vec::new(),
            }],
            next_binding_id: 1,
        };
        builder.visit_items(&program.items, 0);
        Self {
            scopes: builder.scopes,
        }
    }

    pub(super) fn resolve_at(&self, tok_byte: usize, name: &str) -> Option<BindingId> {
        let mut best_scope = 0usize;
        let mut best_len = usize::MAX;
        for (idx, sc) in self.scopes.iter().enumerate() {
            if sc.byte_start <= tok_byte && tok_byte < sc.byte_end {
                let len = sc.byte_end - sc.byte_start;
                if len <= best_len {
                    best_len = len;
                    best_scope = idx;
                }
            }
        }

        let mut cur = Some(best_scope);
        while let Some(scope_idx) = cur {
            let sc = &self.scopes[scope_idx];
            // Exact match on a declaration token takes priority over shadowing checks.
            for b in sc.bindings.iter().rev() {
                if b.name == name && b.decl_ident_byte == Some(tok_byte) {
                    return Some(b.id);
                }
            }
            for b in sc.bindings.iter().rev() {
                if b.name == name && tok_byte >= b.visible_from_byte {
                    return Some(b.id);
                }
            }
            cur = sc.parent;
        }
        None
    }
}

struct ScopeBuilder<'a> {
    tokens: &'a [Token],
    block_pairs: HashMap<usize, usize>,
    enum_variants: HashSet<String>,
    scopes: Vec<LexicalScope>,
    next_binding_id: usize,
}

impl<'a> ScopeBuilder<'a> {
    fn alloc_binding(&mut self) -> BindingId {
        let id = BindingId(self.next_binding_id);
        self.next_binding_id += 1;
        id
    }

    fn push_scope(&mut self, parent: usize, byte_start: usize, byte_end: usize) -> usize {
        let idx = self.scopes.len();
        self.scopes.push(LexicalScope {
            parent: Some(parent),
            byte_start,
            byte_end,
            bindings: Vec::new(),
        });
        idx
    }

    fn add_binding(
        &mut self,
        scope_idx: usize,
        name: String,
        decl_ident_byte: Option<usize>,
        visible_from_byte: usize,
    ) {
        let id = self.alloc_binding();
        self.scopes[scope_idx].bindings.push(ScopeBinding {
            id,
            name,
            decl_ident_byte,
            visible_from_byte,
        });
    }

    fn visit_items(&mut self, items: &[Item], scope_idx: usize) {
        let scope_start = self.scopes[scope_idx].byte_start;
        // Pre-declare hoisted items (functions, structs, enums, traits, aliases, modules, externs)
        // so forward references within the same scope resolve to the same BindingId.
        for item in items {
            match item {
                Item::Function(f) => {
                    let decl_byte =
                        find_ident_at_or_after(self.tokens, &f.name, f.span.start, None);
                    self.add_binding(scope_idx, f.name.clone(), decl_byte, scope_start);
                }
                Item::Struct(s) => {
                    let decl_byte =
                        find_ident_at_or_after(self.tokens, &s.name, s.span.start, None);
                    self.add_binding(scope_idx, s.name.clone(), decl_byte, scope_start);
                }
                Item::Enum(e) => {
                    let decl_byte =
                        find_ident_at_or_after(self.tokens, &e.name, e.span.start, None);
                    self.add_binding(scope_idx, e.name.clone(), decl_byte, scope_start);
                    for v in &e.variants {
                        let vb = find_ident_at_or_after(self.tokens, &v.name, v.span.start, None);
                        self.add_binding(scope_idx, v.name.clone(), vb, scope_start);
                    }
                }
                Item::Trait(t) => {
                    let decl_byte =
                        find_ident_at_or_after(self.tokens, &t.name, t.span.start, None);
                    self.add_binding(scope_idx, t.name.clone(), decl_byte, scope_start);
                }
                Item::TypeAlias { name, span, .. } => {
                    let decl_byte = find_ident_at_or_after(self.tokens, name, span.start, None);
                    self.add_binding(scope_idx, name.clone(), decl_byte, scope_start);
                }
                Item::Stan(st) => {
                    let decl_byte =
                        find_ident_at_or_after(self.tokens, &st.name, st.span.start, None);
                    self.add_binding(scope_idx, st.name.clone(), decl_byte, scope_start);
                }
                Item::ExternBlock(eb) => {
                    for decl in &eb.declarations {
                        let db =
                            find_ident_at_or_after(self.tokens, &decl.name, decl.span.start, None);
                        self.add_binding(scope_idx, decl.name.clone(), db, scope_start);
                    }
                }
                Item::Module(m) => {
                    let decl_byte =
                        find_ident_at_or_after(self.tokens, &m.name, m.span.start, None);
                    self.add_binding(scope_idx, m.name.clone(), decl_byte, scope_start);
                }
                Item::Impl(_) | Item::Import(_) | Item::Stmt(_) => {}
            }
        }

        for item in items {
            match item {
                Item::Function(f) => self.visit_function(f, scope_idx),
                Item::Impl(imp) => {
                    for method in &imp.methods {
                        self.visit_function(method, scope_idx);
                    }
                }
                Item::Trait(t) => {
                    for method in &t.methods {
                        self.visit_function(method, scope_idx);
                    }
                }
                Item::Module(m) => {
                    if let Some((open_b, close_end)) =
                        find_next_block_after(self.tokens, &self.block_pairs, m.span.start)
                    {
                        let mod_scope = self.push_scope(scope_idx, open_b, close_end);
                        self.visit_items(&m.items, mod_scope);
                    }
                }
                Item::Stan(st) => {
                    if let Some(first_b) = st.before_body.first() {
                        if let Some((ob, ce)) = find_enclosing_block(
                            self.tokens,
                            &self.block_pairs,
                            first_b.span().start,
                        ) {
                            let sc = self.push_scope(scope_idx, ob, ce);
                            self.visit_stmts(&st.before_body, sc);
                        }
                    }
                    if let Some(first_a) = st.after_body.first() {
                        if let Some((ob, ce)) = find_enclosing_block(
                            self.tokens,
                            &self.block_pairs,
                            first_a.span().start,
                        ) {
                            let sc = self.push_scope(scope_idx, ob, ce);
                            self.visit_stmts(&st.after_body, sc);
                        }
                    }
                }
                Item::Stmt(stmt) => self.visit_stmt(stmt, scope_idx),
                Item::Struct(_)
                | Item::Enum(_)
                | Item::Import(_)
                | Item::ExternBlock(_)
                | Item::TypeAlias { .. } => {}
            }
        }
    }

    fn visit_function(&mut self, f: &FunctionDecl, parent_scope: usize) {
        // Start the function scope AFTER the function name token so the function's own name
        // stays bound in `parent_scope` while its parameters and body live inside `fn_scope`.
        let name_end = find_ident_tok_at_or_after(self.tokens, &f.name, f.span.start)
            .map_or(f.span.start.saturating_add(f.span.len), |t| {
                t.span.start.saturating_add(t.span.len)
            });
        let Some((_body_open, body_close_end)) =
            find_next_block_after(self.tokens, &self.block_pairs, name_end)
        else {
            return;
        };
        let fn_scope = self.push_scope(parent_scope, name_end, body_close_end);
        for p in &f.params {
            self.bind_param(p, fn_scope, name_end);
        }
        self.visit_stmts(&f.body, fn_scope);
    }

    fn bind_param(&mut self, p: &Param, scope_idx: usize, visible_from: usize) {
        let decl_byte = find_param_ident_byte(self.tokens, &p.name, p.span.start);
        self.add_binding(scope_idx, p.name.clone(), decl_byte, visible_from);
        if let Some(def) = p.default_value.as_deref() {
            self.visit_expr(def, scope_idx);
        }
    }

    fn visit_stmts(&mut self, stmts: &[Stmt], scope_idx: usize) {
        for stmt in stmts {
            self.visit_stmt(stmt, scope_idx);
        }
    }

    fn visit_block_stmts(&mut self, stmts: &[Stmt], search_from: usize, parent_scope: usize) {
        if let Some((open_b, close_end)) =
            find_next_block_after(self.tokens, &self.block_pairs, search_from)
        {
            let child = self.push_scope(parent_scope, open_b, close_end);
            self.visit_stmts(stmts, child);
        } else {
            self.visit_stmts(stmts, parent_scope);
        }
    }

    fn visit_stmt(&mut self, stmt: &Stmt, scope_idx: usize) {
        let scope_end = self.scopes[scope_idx].byte_end;
        match stmt {
            Stmt::VarDecl {
                name, value, span, ..
            }
            | Stmt::ConstDecl {
                name, value, span, ..
            } => {
                self.visit_expr(value, scope_idx);
                let decl_byte = find_ident_before_assign(self.tokens, name, span.start, scope_end);
                let visible_from = find_stmt_terminator_end(self.tokens, span.start, scope_end);
                self.add_binding(scope_idx, name.clone(), decl_byte, visible_from);
            }
            Stmt::Destructure {
                pattern,
                value,
                span,
                ..
            } => {
                self.visit_expr(value, scope_idx);
                let assign_byte = find_assign_byte(self.tokens, span.start, scope_end);
                let visible_from = find_stmt_terminator_end(self.tokens, span.start, scope_end);
                let mut names = Vec::new();
                collect_pattern_names(pattern, &self.enum_variants, &mut names);
                for bname in names {
                    let decl_byte =
                        find_ident_at_or_after(self.tokens, &bname, span.start, Some(assign_byte));
                    self.add_binding(scope_idx, bname, decl_byte, visible_from);
                }
            }
            Stmt::For {
                variable,
                iterable,
                body,
                span,
            } => {
                self.visit_expr(iterable, scope_idx);
                if let Some((body_open, body_close_end)) =
                    find_next_block_after(self.tokens, &self.block_pairs, span.start)
                {
                    let var_byte =
                        find_ident_at_or_after(self.tokens, variable, span.start, Some(body_open));
                    let loop_scope = self.push_scope(scope_idx, span.start, body_close_end);
                    // Visible at its declaration token and inside the loop body, but NOT inside
                    // `iterable` (`span.start .. body_open`) so `grind x <-- x {uwu}` works.
                    self.add_binding(loop_scope, variable.clone(), var_byte, body_open);
                    self.visit_stmts(body, loop_scope);
                } else {
                    self.visit_stmts(body, scope_idx);
                }
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                span,
            } => {
                self.visit_expr(condition, scope_idx);
                let mut cursor = span.start;
                if let Some((open_b, close_end)) =
                    find_next_block_after(self.tokens, &self.block_pairs, cursor)
                {
                    let then_sc = self.push_scope(scope_idx, open_b, close_end);
                    self.visit_stmts(then_body, then_sc);
                    cursor = close_end;
                } else {
                    self.visit_stmts(then_body, scope_idx);
                }
                for (cond, b) in else_if_clauses {
                    self.visit_expr(cond, scope_idx);
                    if let Some((open_b, close_end)) =
                        find_next_block_after(self.tokens, &self.block_pairs, cursor)
                    {
                        let elif_sc = self.push_scope(scope_idx, open_b, close_end);
                        self.visit_stmts(b, elif_sc);
                        cursor = close_end;
                    } else {
                        self.visit_stmts(b, scope_idx);
                    }
                }
                if let Some(eb) = else_body {
                    self.visit_block_stmts(eb, cursor, scope_idx);
                }
            }
            Stmt::While {
                condition,
                body,
                span,
            } => {
                self.visit_expr(condition, scope_idx);
                self.visit_block_stmts(body, span.start, scope_idx);
            }
            Stmt::Loop { body, span } | Stmt::Block { stmts: body, span } => {
                self.visit_block_stmts(body, span.start, scope_idx);
            }
            Stmt::Match {
                scrutinee,
                arms,
                span,
            } => {
                self.visit_expr(scrutinee, scope_idx);
                self.visit_match_arms(arms, span.start, scope_idx);
            }
            Stmt::ExprStmt { expr, .. }
            | Stmt::Print { expr, .. }
            | Stmt::PrintErr { expr, .. } => {
                self.visit_expr(expr, scope_idx);
            }
            Stmt::Assignment { target, value, .. } => {
                self.visit_expr(target, scope_idx);
                self.visit_expr(value, scope_idx);
            }
            Stmt::Break { value, .. } | Stmt::Return { value, .. } => {
                if let Some(e) = value {
                    self.visit_expr(e, scope_idx);
                }
            }
            Stmt::ReadIn { .. } | Stmt::Continue { .. } | Stmt::Ghosted { .. } => {}
        }
    }

    fn visit_match_arms(&mut self, arms: &[MatchArm], match_start: usize, parent_scope: usize) {
        let match_end = find_next_block_after(self.tokens, &self.block_pairs, match_start)
            .map_or(self.scopes[parent_scope].byte_end, |(_, ce)| ce);
        for (idx, arm) in arms.iter().enumerate() {
            let arm_start = arm.span.start;
            let arm_end = arms
                .get(idx + 1)
                .map_or(match_end, |next_arm| next_arm.span.start);
            let arm_scope = self.push_scope(parent_scope, arm_start, arm_end);
            let arrow_byte = find_fat_arrow_byte(self.tokens, arm_start, arm_end);
            let mut names = Vec::new();
            collect_pattern_names(&arm.pattern, &self.enum_variants, &mut names);
            for bname in names {
                let decl_byte =
                    find_ident_at_or_after(self.tokens, &bname, arm_start, Some(arrow_byte));
                self.add_binding(arm_scope, bname, decl_byte, arm_start);
            }
            self.visit_stmts(&arm.body, arm_scope);
        }
    }

    fn visit_expr(&mut self, expr: &Expr, scope_idx: usize) {
        match expr {
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                span,
            } => {
                self.visit_expr(condition, scope_idx);
                let mut cursor = span.start;
                if let Some((open_b, close_end)) =
                    find_next_block_after(self.tokens, &self.block_pairs, cursor)
                {
                    let then_sc = self.push_scope(scope_idx, open_b, close_end);
                    self.visit_stmts(then_body, then_sc);
                    cursor = close_end;
                } else {
                    self.visit_stmts(then_body, scope_idx);
                }
                self.visit_block_stmts(else_body, cursor, scope_idx);
            }
            Expr::MatchExpr {
                scrutinee,
                arms,
                span,
            } => {
                self.visit_expr(scrutinee, scope_idx);
                self.visit_match_arms(arms, span.start, scope_idx);
            }
            Expr::Closure { params, body, span } => {
                let end =
                    find_closure_end(self.tokens, span.start, self.scopes[scope_idx].byte_end);
                let cl_scope = self.push_scope(scope_idx, span.start, end);
                for p in params {
                    self.bind_param(p, cl_scope, span.start);
                }
                self.visit_expr(body, cl_scope);
            }
            Expr::Lambda { params, body, span } => {
                let end = find_next_block_after(self.tokens, &self.block_pairs, span.start)
                    .map_or(self.scopes[scope_idx].byte_end, |(_, ce)| ce);
                let lm_scope = self.push_scope(scope_idx, span.start, end);
                for p in params {
                    self.bind_param(p, lm_scope, span.start);
                }
                self.visit_stmts(body, lm_scope);
            }
            Expr::SideQuest { body, span } => {
                self.visit_block_stmts(body, span.start, scope_idx);
            }
            Expr::BinaryOp { left, right, .. }
            | Expr::Index {
                object: left,
                index: right,
                ..
            }
            | Expr::Range {
                start: left,
                end: right,
                ..
            }
            | Expr::RangeInclusive {
                start: left,
                end: right,
                ..
            }
            | Expr::Yeet {
                collection: left,
                value: right,
                ..
            } => {
                self.visit_expr(left, scope_idx);
                self.visit_expr(right, scope_idx);
            }
            Expr::UnaryOp { operand: e, .. }
            | Expr::FieldAccess { object: e, .. }
            | Expr::Cast { value: e, .. }
            | Expr::Some { value: e, .. }
            | Expr::Ok { value: e, .. }
            | Expr::Err { value: e, .. }
            | Expr::Ref { value: e, .. }
            | Expr::RefMut { value: e, .. }
            | Expr::Deref { value: e, .. }
            | Expr::Rebound { value: e, .. }
            | Expr::Length { value: e, .. }
            | Expr::TryPropagate { value: e, .. }
            | Expr::Withdraw { collection: e, .. }
            | Expr::Loot { handle: e, .. } => self.visit_expr(e, scope_idx),
            Expr::Call { callee, args, .. } => {
                self.visit_expr(callee, scope_idx);
                for a in args {
                    self.visit_expr(a, scope_idx);
                }
            }
            Expr::MethodCall { receiver, args, .. } => {
                self.visit_expr(receiver, scope_idx);
                for a in args {
                    self.visit_expr(a, scope_idx);
                }
            }
            Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
                for e in elements {
                    self.visit_expr(e, scope_idx);
                }
            }
            Expr::HashMapLit { entries, .. } => {
                for (k, v) in entries {
                    self.visit_expr(k, scope_idx);
                    self.visit_expr(v, scope_idx);
                }
            }
            Expr::StructLit { fields, .. } => {
                for (_, v) in fields {
                    self.visit_expr(v, scope_idx);
                }
            }
            Expr::StringInterpolation { parts, .. } => {
                for part in parts {
                    if let crate::ast::StringPart::Expr(e) = part {
                        self.visit_expr(e, scope_idx);
                    }
                }
            }
            Expr::IntLit { .. }
            | Expr::FloatLit { .. }
            | Expr::StringLit { .. }
            | Expr::CharLit { .. }
            | Expr::BoolLit { .. }
            | Expr::Ident { .. }
            | Expr::None { .. }
            | Expr::SelfRef { .. }
            | Expr::PathExpr { .. }
            | Expr::TemplateLit { .. } => {}
        }
    }
}

fn collect_enum_variants(items: &[Item], out: &mut HashSet<String>) {
    for item in items {
        match item {
            Item::Enum(e) => {
                for v in &e.variants {
                    out.insert(v.name.clone());
                }
            }
            Item::Module(m) => collect_enum_variants(&m.items, out),
            _ => {}
        }
    }
}

fn collect_pattern_names(pat: &Pattern, enum_variants: &HashSet<String>, out: &mut Vec<String>) {
    match pat {
        Pattern::Ident(name) => {
            if !enum_variants.contains(name) {
                out.push(name.clone());
            }
        }
        Pattern::Some(inner) | Pattern::Ok(inner) | Pattern::Err(inner) => {
            collect_pattern_names(inner, enum_variants, out);
        }
        Pattern::Tuple(ps) | Pattern::Variant { bindings: ps, .. } => {
            for p in ps {
                collect_pattern_names(p, enum_variants, out);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, p) in fields {
                collect_pattern_names(p, enum_variants, out);
            }
        }
        Pattern::Wildcard | Pattern::Literal(_) | Pattern::None => {}
    }
}

fn match_block_pairs(tokens: &[Token]) -> HashMap<usize, usize> {
    let mut stack = Vec::new();
    let mut pairs = HashMap::new();
    for tok in tokens {
        match tok.kind {
            TokenKind::BlockOpen => stack.push(tok.span.start),
            TokenKind::BlockClose => {
                if let Some(open_b) = stack.pop() {
                    pairs.insert(open_b, tok.span.start.saturating_add(tok.span.len));
                }
            }
            _ => {}
        }
    }
    pairs
}

fn find_next_block_after(
    tokens: &[Token],
    block_pairs: &HashMap<usize, usize>,
    from_byte: usize,
) -> Option<(usize, usize)> {
    for tok in tokens {
        if tok.span.start >= from_byte && tok.kind == TokenKind::BlockOpen {
            if let Some(&close_end) = block_pairs.get(&tok.span.start) {
                return Some((tok.span.start, close_end));
            }
        }
    }
    None
}

fn find_enclosing_block(
    tokens: &[Token],
    block_pairs: &HashMap<usize, usize>,
    inner_byte: usize,
) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for tok in tokens {
        if tok.kind == TokenKind::BlockOpen && tok.span.start <= inner_byte {
            if let Some(&close_end) = block_pairs.get(&tok.span.start) {
                if inner_byte < close_end {
                    let span_len = close_end - tok.span.start;
                    if best.is_none_or(|(bs, be)| span_len < (be - bs)) {
                        best = Some((tok.span.start, close_end));
                    }
                }
            }
        }
    }
    best
}

fn find_ident_tok_at_or_after<'a>(
    tokens: &'a [Token],
    name: &str,
    from_byte: usize,
) -> Option<&'a Token> {
    tokens.iter().find(|tok| {
        tok.span.start >= from_byte && matches!(&tok.kind, TokenKind::Ident(ident) if ident == name)
    })
}

fn find_ident_at_or_after(
    tokens: &[Token],
    name: &str,
    from_byte: usize,
    before_byte: Option<usize>,
) -> Option<usize> {
    for tok in tokens {
        if tok.span.start < from_byte {
            continue;
        }
        if before_byte.is_some_and(|limit| tok.span.start >= limit) {
            break;
        }
        if let TokenKind::Ident(ref ident) = tok.kind {
            if ident == name {
                return Some(tok.span.start);
            }
        }
    }
    None
}

fn find_param_ident_byte(tokens: &[Token], name: &str, from_byte: usize) -> Option<usize> {
    let mut found = None;
    let mut depth = 0usize;
    for tok in tokens {
        if tok.span.start < from_byte {
            continue;
        }
        match &tok.kind {
            TokenKind::LBracket | TokenKind::LParen => depth += 1,
            TokenKind::RBracket | TokenKind::RParen => depth = depth.saturating_sub(1),
            TokenKind::Comma | TokenKind::Pipe | TokenKind::Assign | TokenKind::BlockOpen
                if depth == 0 =>
            {
                break;
            }
            TokenKind::Ident(ident) if depth == 0 && ident == name => found = Some(tok.span.start),
            _ => {}
        }
    }
    found
}

fn find_ident_before_assign(
    tokens: &[Token],
    name: &str,
    from_byte: usize,
    limit_byte: usize,
) -> Option<usize> {
    let mut found = None;
    for tok in tokens {
        if tok.span.start < from_byte {
            continue;
        }
        if tok.span.start >= limit_byte {
            break;
        }
        match &tok.kind {
            TokenKind::Assign | TokenKind::Terminator => break,
            TokenKind::Ident(ident) if ident == name => found = Some(tok.span.start),
            _ => {}
        }
    }
    found
}

fn find_assign_byte(tokens: &[Token], from_byte: usize, limit_byte: usize) -> usize {
    for tok in tokens {
        if tok.span.start < from_byte {
            continue;
        }
        if tok.span.start >= limit_byte {
            break;
        }
        if tok.kind == TokenKind::Assign {
            return tok.span.start;
        }
    }
    limit_byte
}

fn find_fat_arrow_byte(tokens: &[Token], from_byte: usize, limit_byte: usize) -> usize {
    for tok in tokens {
        if tok.span.start < from_byte {
            continue;
        }
        if tok.span.start >= limit_byte {
            break;
        }
        if tok.kind == TokenKind::FatArrow {
            return tok.span.start;
        }
    }
    limit_byte
}

fn find_stmt_terminator_end(tokens: &[Token], from_byte: usize, limit_byte: usize) -> usize {
    let mut depth = 0usize;
    for tok in tokens {
        if tok.span.start < from_byte {
            continue;
        }
        if tok.span.start >= limit_byte {
            break;
        }
        match tok.kind {
            TokenKind::BlockOpen
            | TokenKind::LParen
            | TokenKind::LBracket
            | TokenKind::StructLitOpen => {
                depth += 1;
            }
            TokenKind::BlockClose
            | TokenKind::RParen
            | TokenKind::RBracket
            | TokenKind::StructLitClose => {
                depth = depth.saturating_sub(1);
            }
            TokenKind::Terminator if depth == 0 => {
                return tok.span.start.saturating_add(tok.span.len);
            }
            _ => {}
        }
    }
    limit_byte
}

fn find_closure_end(tokens: &[Token], from_byte: usize, limit_byte: usize) -> usize {
    let mut depth = 0usize;
    for tok in tokens {
        if tok.span.start < from_byte {
            continue;
        }
        if tok.span.start >= limit_byte {
            break;
        }
        match tok.kind {
            TokenKind::ClosureOpen => depth += 1,
            TokenKind::ClosureClose => {
                if depth <= 1 {
                    return tok.span.start.saturating_add(tok.span.len);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    limit_byte
}
