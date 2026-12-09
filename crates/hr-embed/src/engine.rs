use std::sync::Arc;

use hr_lang::{
    ast::{types::HrType, Expr, ExternBlockDecl, ExternDecl, Item, Param, Program, Stmt},
    interpreter::{env::Env, value::Value},
    span::Span,
};

use crate::value::{FromHr, HrEmbedError, HrValue, IntoHr};

/// The main embedding engine. Wraps an HR-Lang interpreter environment
/// and provides a Rust-friendly API for binding values, running HR source,
/// and extracting results.
pub struct HrEngine {
    env: Env,
    bound_vars: Vec<(String, HrType, bool)>,
    persisted_items: Vec<Item>,
    registered_fns: Vec<String>,
    scoped_bridge_fns: Vec<(String, hr_lang::stdlib::rust_bridge::SharedBridgeFn)>,
}

impl HrEngine {
    /// Create a new engine with a fresh, empty environment.
    pub fn new() -> Self {
        Self {
            env: Env::new(),
            bound_vars: Vec::new(),
            persisted_items: Vec::new(),
            registered_fns: Vec::new(),
            scoped_bridge_fns: Vec::new(),
        }
    }

    /// Bind a Rust value into HR scope as an immutable variable.
    pub fn bind(&mut self, name: &str, val: impl IntoHr) -> &mut Self {
        let hr_val: HrValue = val.into_hr();
        let hr_ty = hr_value_to_hr_type(&hr_val);
        let interp_val: Value = hr_val.into();
        self.env.define(name, interp_val, false, false);
        self.upsert_bound_var(name, hr_ty, false);
        self
    }

    /// Bind a Rust value into HR scope as a mutable variable.
    pub fn bind_mut(&mut self, name: &str, val: impl IntoHr) -> &mut Self {
        let hr_val: HrValue = val.into_hr();
        let hr_ty = hr_value_to_hr_type(&hr_val);
        let interp_val: Value = hr_val.into();
        self.env.define(name, interp_val, true, false);
        self.upsert_bound_var(name, hr_ty, true);
        self
    }

    fn upsert_bound_var(&mut self, name: &str, ty: HrType, is_mutable: bool) {
        if let Some(entry) = self.bound_vars.iter_mut().find(|(n, _, _)| n == name) {
            entry.1 = ty;
            entry.2 = is_mutable;
        } else {
            self.bound_vars.push((name.to_string(), ty, is_mutable));
        }
    }

    /// Register a raw native function callable from HR code.
    ///
    /// The function receives a `Vec<Value>` (interpreter values) and returns
    /// `Result<Value, String>`. Use this for maximum control.
    ///
    /// Registered functions are stored in the global Rust bridge, making them
    /// available to both the interpreter (which falls back to the bridge for
    /// unknown function names) and JIT-compiled code (which routes calls
    /// through `hr_rust_bridge_call`).
    pub fn register_fn_raw(
        &mut self,
        name: &str,
        f: impl Fn(Vec<Value>) -> Result<Value, String> + Send + Sync + 'static,
    ) -> &mut Self {
        if !self.registered_fns.iter().any(|n| n == name) {
            self.registered_fns.push(name.to_string());
        }
        let shared: hr_lang::stdlib::rust_bridge::SharedBridgeFn = Arc::new(f);
        let env_fn = Arc::clone(&shared);
        self.env.register_bridge_fn(name, move |args| env_fn(args));
        if let Some(slot) = self.scoped_bridge_fns.iter_mut().find(|(n, _)| n == name) {
            slot.1 = shared;
        } else {
            self.scoped_bridge_fns.push((name.to_string(), shared));
        }
        self
    }

    /// Register a Rust closure callable from HR code with automatic
    /// `HrValue` conversion.
    ///
    /// The closure receives `&[HrValue]` and returns an `HrValue`.
    /// HR code calls it with slash-delimited arguments: `my_rust_fn arg1 / arg2 //`.
    ///
    /// Works in both interpreter mode ([`Self::run`]) and JIT mode (`run_jit`).
    ///
    /// # Example
    /// ```rust
    /// use hr_embed::{FromHr, HrEngine, HrValue, IntoHr};
    ///
    /// let mut engine = HrEngine::new();
    /// engine.register_fn("add", |args: &[HrValue]| {
    ///     let a = i64::from_hr(args[0].clone())?;
    ///     let b = i64::from_hr(args[1].clone())?;
    ///     Ok((a + b).into_hr())
    /// });
    /// let sum: i64 = engine
    ///     .run_and_get("jk sum ~> add 20 / 22 // >_<", "sum")
    ///     .unwrap();
    /// assert_eq!(sum, 42);
    /// ```
    pub fn register_fn(
        &mut self,
        name: &str,
        f: impl Fn(&[HrValue]) -> Result<HrValue, HrEmbedError> + Send + Sync + 'static,
    ) -> &mut Self {
        let fn_name = name.to_string();
        // Arc-wrap the closure so we can share it with the bridge.
        let shared_fn = Arc::new(f);
        let bridge_fn = Arc::clone(&shared_fn);
        let bridge_name = fn_name.clone();
        self.register_fn_raw(name, move |args: Vec<Value>| {
            let hr_args: Vec<HrValue> = args.iter().map(|v| HrValue::from(v.clone())).collect();
            let result = bridge_fn(&hr_args).map_err(|e| {
                format!(
                    "🗿 Rust function '{}' returned an error: {}",
                    bridge_name, e.message
                )
            })?;
            Ok(Value::from(result))
        })
    }

    fn prepare_and_verify(
        &self,
        source: &str,
        include_bound_vars: bool,
    ) -> Result<Program, HrEmbedError> {
        let tokens = hr_lang::lexer::tokenize(source).map_err(HrEmbedError::from)?;
        let mut program = hr_lang::parser::parse(tokens).map_err(HrEmbedError::from)?;
        let mut resolver = hr_lang::resolver::Resolver::new(None);
        resolver.resolve(&mut program).map_err(HrEmbedError::from)?;
        hr_lang::middle::desugar_templates_and_normalize_types(&mut program.items);
        hr_lang::middle::weave_stans_in_items(&mut program.items);

        let static_program = build_static_check_program(
            &program,
            if include_bound_vars {
                &self.bound_vars
            } else {
                &[]
            },
            if include_bound_vars {
                &self.persisted_items
            } else {
                &[]
            },
            &self.registered_fns,
        );
        hr_lang::types::check(&static_program).map_err(HrEmbedError::from)?;
        hr_lang::consent::check_consent(&static_program).map_err(HrEmbedError::from)?;
        hr_lang::borrow_checker::check_program(&static_program).map_err(HrEmbedError::from)?;

        if include_bound_vars {
            hr_lang::optimizer::optimize_for_checked_interp(&mut program);
        } else {
            hr_lang::optimizer::optimize(&mut program);
        }
        Ok(program)
    }

    fn upsert_persisted_item(&mut self, item: Item) {
        if let Some(key) = persisted_item_key(&item) {
            if let Some(slot) = self
                .persisted_items
                .iter_mut()
                .find(|existing| persisted_item_key(existing).as_ref() == Some(&key))
            {
                *slot = item;
                return;
            }
        }
        self.persisted_items.push(item);
    }

    fn record_persisted_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::VarDecl {
                name,
                ty,
                is_mutable,
                ..
            } => {
                if let Some(val) = self.env.get(name) {
                    let hr_ty = match ty {
                        Some(declared) if *declared != HrType::Void => declared.clone(),
                        _ => interp_value_to_hr_type(val),
                    };
                    self.upsert_bound_var(name, hr_ty, *is_mutable);
                }
            }
            Stmt::ConstDecl { name, ty, .. } => {
                self.upsert_bound_var(name, ty.clone(), false);
            }
            Stmt::Destructure {
                pattern,
                ty,
                value,
                is_mutable,
                span,
            } => {
                for lowered in
                    hr_lang::middle::lower_destructure_stmt(pattern, ty, value, *is_mutable, *span)
                {
                    self.record_persisted_stmt(&lowered);
                }
            }
            _ => {}
        }
    }

    /// Run HR-Lang source code via the interpreter. Returns the captured output lines.
    pub fn run(&mut self, source: &str) -> Result<Vec<String>, HrEmbedError> {
        let program = self.prepare_and_verify(source, true)?;
        hr_lang::interpreter::interpret_with_env(&program, &mut self.env)
            .map_err(HrEmbedError::from)?;
        for item in &program.items {
            match item {
                Item::Stmt(stmt) => self.record_persisted_stmt(stmt),
                decl => self.upsert_persisted_item(decl.clone()),
            }
        }
        Ok(self.env.get_output().to_vec())
    }

    /// Run HR-Lang source code via LLVM JIT compilation. Returns the captured output lines.
    ///
    /// Registered functions (via [`Self::register_fn`] / [`Self::register_fn_raw`]) are automatically
    /// available to JIT-compiled code through the Rust bridge trampoline.
    ///
    /// # Note
    /// JIT mode does not share the interpreter `Env`. Bound variables from [`Self::bind`]
    /// are not available in JIT mode. Use `register_fn` for callable functions.
    /// JIT output goes to stdout/stderr directly (not captured like interpreter mode).
    #[cfg(feature = "codegen")]
    pub fn run_jit(&mut self, source: &str) -> Result<i64, HrEmbedError> {
        let program = self.prepare_and_verify(source, false)?;
        let exit_code =
            hr_lang::stdlib::rust_bridge::with_scoped_fns(&self.scoped_bridge_fns, || {
                hr_lang::codegen::jit_run(&program)
            })
            .map_err(HrEmbedError::from)?;
        Ok(exit_code)
    }

    /// Get a variable from the environment as a raw `HrValue`.
    pub fn get_raw(&self, name: &str) -> Result<HrValue, HrEmbedError> {
        self.env
            .get(name)
            .map(|v| HrValue::from(v.clone()))
            .ok_or_else(|| HrEmbedError::new(format!("variable '{name}' not found")))
    }

    /// Get a variable from the environment, converted to the requested Rust type.
    pub fn get<T: FromHr>(&self, name: &str) -> Result<T, HrEmbedError> {
        let hr_val = self.get_raw(name)?;
        T::from_hr(hr_val)
    }

    /// Run HR source then extract a named variable as a Rust type.
    pub fn run_and_get<T: FromHr>(
        &mut self,
        source: &str,
        var_name: &str,
    ) -> Result<T, HrEmbedError> {
        self.run(source)?;
        self.get(var_name)
    }

    /// Get all captured output lines.
    pub fn output(&self) -> &[String] {
        self.env.get_output()
    }

    /// Reset the engine to a fresh state (new empty environment and cleared callbacks).
    pub fn reset(&mut self) {
        self.env = Env::new();
        self.bound_vars.clear();
        self.persisted_items.clear();
        self.registered_fns.clear();
        self.scoped_bridge_fns.clear();
    }
}

#[derive(PartialEq, Eq, Hash)]
enum PersistedItemKind {
    Function,
    Struct,
    Enum,
    Trait,
    Module,
    TypeAlias,
    Stan,
}

fn persisted_item_key(item: &Item) -> Option<(PersistedItemKind, String)> {
    match item {
        Item::Function(f) => Some((PersistedItemKind::Function, f.name.clone())),
        Item::Struct(s) => Some((PersistedItemKind::Struct, s.name.clone())),
        Item::Enum(e) => Some((PersistedItemKind::Enum, e.name.clone())),
        Item::Trait(t) => Some((PersistedItemKind::Trait, t.name.clone())),
        Item::Module(m) => Some((PersistedItemKind::Module, m.name.clone())),
        Item::TypeAlias { name, .. } => Some((PersistedItemKind::TypeAlias, name.clone())),
        Item::Stan(s) => Some((PersistedItemKind::Stan, s.name.clone())),
        Item::Impl(_) | Item::Import(_) | Item::ExternBlock(_) | Item::Stmt(_) => None,
    }
}

fn interp_value_to_hr_type(val: &Value) -> HrType {
    match val {
        Value::Int(_) | Value::NativeHandle(_) => HrType::Int,
        Value::Float(_) => HrType::Float,
        Value::Str(_) => HrType::Str,
        Value::Char(_) => HrType::Char,
        Value::Bool(_) => HrType::Bool,
        Value::Void => HrType::Void,
        Value::Array(arr) => {
            let guard = arr.lock().unwrap_or_else(|e| e.into_inner());
            let elem = guard.first().map_or(HrType::Void, interp_value_to_hr_type);
            HrType::Array(Box::new(elem))
        }
        Value::Tuple(elems) => HrType::Tuple(elems.iter().map(interp_value_to_hr_type).collect()),
        Value::HashMap(map) => {
            let guard = map.lock().unwrap_or_else(|e| e.into_inner());
            let vty = guard
                .values()
                .next()
                .map_or(HrType::Void, interp_value_to_hr_type);
            HrType::HashMap(Box::new(HrType::Str), Box::new(vty))
        }
        Value::Option(opt) => {
            let inner = opt.as_deref().map_or(HrType::Void, interp_value_to_hr_type);
            HrType::Option(Box::new(inner))
        }
        Value::Result(res) => match res {
            Ok(v) => HrType::Result(Box::new(interp_value_to_hr_type(v)), Box::new(HrType::Void)),
            Err(e) => HrType::Result(Box::new(HrType::Void), Box::new(interp_value_to_hr_type(e))),
        },
        Value::Struct { name, .. } => HrType::Named(name.clone()),
        Value::Enum(ev) => HrType::Named(ev.name.clone()),
        Value::Template(_) => HrType::Named("Template".to_string()),
        Value::TemplateContext(_) => HrType::Named("TemplateContext".to_string()),
        _ => HrType::Void,
    }
}

fn hr_value_to_hr_type(val: &HrValue) -> HrType {
    match val {
        HrValue::Int(_) => HrType::Int,
        HrValue::Float(_) => HrType::Float,
        HrValue::Str(_) => HrType::Str,
        HrValue::Bool(_) => HrType::Bool,
        HrValue::Void => HrType::Void,
        HrValue::Array(items) => {
            let elem = items.first().map_or(HrType::Void, hr_value_to_hr_type);
            HrType::Array(Box::new(elem))
        }
        HrValue::Map(entries) => {
            let vty = entries
                .values()
                .next()
                .map_or(HrType::Void, hr_value_to_hr_type);
            HrType::HashMap(Box::new(HrType::Str), Box::new(vty))
        }
    }
}

fn placeholder_expr_for_type(ty: &HrType, span: Span) -> Expr {
    match ty {
        HrType::Int => Expr::IntLit { value: 0, span },
        HrType::Float => Expr::FloatLit {
            value: "0.0".to_string(),
            span,
        },
        HrType::Str => Expr::StringLit {
            value: String::new(),
            span,
        },
        HrType::Bool => Expr::BoolLit { value: false, span },
        HrType::Char => Expr::CharLit { value: 'a', span },
        HrType::Void => Expr::IfExpr {
            condition: Box::new(Expr::BoolLit { value: true, span }),
            then_body: Vec::new(),
            else_body: Vec::new(),
            span,
        },
        HrType::Array(_) => Expr::ArrayLit {
            elements: Vec::new(),
            span,
        },
        HrType::HashMap(_, _) => Expr::HashMapLit {
            entries: Vec::new(),
            span,
        },
        HrType::Ref(inner, _) => Expr::Ref {
            value: Box::new(placeholder_expr_for_type(inner, span)),
            span,
        },
        HrType::RefMut(inner, _) => Expr::RefMut {
            value: Box::new(placeholder_expr_for_type(inner, span)),
            span,
        },
        other => Expr::Cast {
            value: Box::new(Expr::IntLit { value: 0, span }),
            target_type: other.clone(),
            span,
        },
    }
}

fn collect_call_arities_in_expr(expr: &Expr, out: &mut std::collections::HashMap<String, usize>) {
    match expr {
        Expr::Call { callee, args, .. } => {
            if let Expr::Ident { name, .. } = callee.as_ref() {
                let entry = out.entry(name.clone()).or_insert(0);
                if args.len() > *entry {
                    *entry = args.len();
                }
            }
            for a in args {
                collect_call_arities_in_expr(a, out);
            }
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
            collect_call_arities_in_expr(left, out);
            collect_call_arities_in_expr(right, out);
        }
        Expr::UnaryOp { operand: inner, .. }
        | Expr::FieldAccess { object: inner, .. }
        | Expr::Ref { value: inner, .. }
        | Expr::RefMut { value: inner, .. }
        | Expr::Deref { value: inner, .. }
        | Expr::Rebound { value: inner, .. }
        | Expr::Some { value: inner, .. }
        | Expr::Ok { value: inner, .. }
        | Expr::Err { value: inner, .. }
        | Expr::Cast { value: inner, .. }
        | Expr::Length { value: inner, .. }
        | Expr::TryPropagate { value: inner, .. }
        | Expr::Withdraw {
            collection: inner, ..
        }
        | Expr::Loot { handle: inner, .. } => collect_call_arities_in_expr(inner, out),
        Expr::MethodCall { receiver, args, .. } => {
            collect_call_arities_in_expr(receiver, out);
            for a in args {
                collect_call_arities_in_expr(a, out);
            }
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for e in elements {
                collect_call_arities_in_expr(e, out);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_call_arities_in_expr(v, out);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                collect_call_arities_in_expr(k, out);
                collect_call_arities_in_expr(v, out);
            }
        }
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let hr_lang::ast::StringPart::Expr(e) = part {
                    collect_call_arities_in_expr(e, out);
                }
            }
        }
        Expr::TemplateLit { source, span } => {
            if let Some(parts) =
                hr_lang::middle::parse_template_interpolation_parts_with_span(source, *span)
            {
                for part in &parts {
                    if let hr_lang::ast::StringPart::Expr(e) = part {
                        collect_call_arities_in_expr(e, out);
                    }
                }
            }
        }
        Expr::Closure { body, .. } => collect_call_arities_in_expr(body, out),
        Expr::Lambda { body, .. } | Expr::SideQuest { body, .. } => {
            collect_call_arities_in_stmts(body, out);
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            collect_call_arities_in_expr(condition, out);
            collect_call_arities_in_stmts(then_body, out);
            collect_call_arities_in_stmts(else_body, out);
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            collect_call_arities_in_expr(scrutinee, out);
            for arm in arms {
                collect_call_arities_in_stmts(&arm.body, out);
            }
        }
        _ => {}
    }
}

fn collect_call_arities_in_stmts(
    stmts: &[Stmt],
    out: &mut std::collections::HashMap<String, usize>,
) {
    for s in stmts {
        collect_call_arities_in_stmt(s, out);
    }
}

fn collect_call_arities_in_stmt(stmt: &Stmt, out: &mut std::collections::HashMap<String, usize>) {
    match stmt {
        Stmt::VarDecl { value, .. }
        | Stmt::ConstDecl { value, .. }
        | Stmt::ExprStmt { expr: value, .. }
        | Stmt::Print { expr: value, .. }
        | Stmt::PrintErr { expr: value, .. } => collect_call_arities_in_expr(value, out),
        Stmt::Assignment { target, value, .. } => {
            collect_call_arities_in_expr(target, out);
            collect_call_arities_in_expr(value, out);
        }
        Stmt::Return { value: Some(e), .. } | Stmt::Break { value: Some(e), .. } => {
            collect_call_arities_in_expr(e, out)
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            collect_call_arities_in_expr(condition, out);
            collect_call_arities_in_stmts(then_body, out);
            for (c, b) in else_if_clauses {
                collect_call_arities_in_expr(c, out);
                collect_call_arities_in_stmts(b, out);
            }
            if let Some(eb) = else_body {
                collect_call_arities_in_stmts(eb, out);
            }
        }
        Stmt::While {
            condition, body, ..
        } => {
            collect_call_arities_in_expr(condition, out);
            collect_call_arities_in_stmts(body, out);
        }
        Stmt::For { iterable, body, .. } => {
            collect_call_arities_in_expr(iterable, out);
            collect_call_arities_in_stmts(body, out);
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            collect_call_arities_in_stmts(body, out);
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            collect_call_arities_in_expr(scrutinee, out);
            for a in arms {
                collect_call_arities_in_stmts(&a.body, out);
            }
        }
        _ => {}
    }
}

fn collect_call_arities_in_items(
    items: &[Item],
    declared_vars: &mut std::collections::HashSet<String>,
    declared_fns: &mut std::collections::HashSet<String>,
    call_arities: &mut std::collections::HashMap<String, usize>,
    is_top_level: bool,
) {
    for item in items {
        match item {
            Item::Function(f) => {
                if is_top_level {
                    declared_fns.insert(f.name.clone());
                }
                for p in &f.params {
                    if let Some(ref def) = p.default_value {
                        collect_call_arities_in_expr(def, call_arities);
                    }
                }
                for s in &f.body {
                    collect_call_arities_in_stmt(s, call_arities);
                }
            }
            Item::Impl(imp) => {
                for m in &imp.methods {
                    for p in &m.params {
                        if let Some(ref def) = p.default_value {
                            collect_call_arities_in_expr(def, call_arities);
                        }
                    }
                    for s in &m.body {
                        collect_call_arities_in_stmt(s, call_arities);
                    }
                }
            }
            Item::Stan(st) => {
                for s in &st.before_body {
                    collect_call_arities_in_stmt(s, call_arities);
                }
                for s in &st.after_body {
                    collect_call_arities_in_stmt(s, call_arities);
                }
            }
            Item::Module(m) => {
                collect_call_arities_in_items(
                    &m.items,
                    declared_vars,
                    declared_fns,
                    call_arities,
                    false,
                );
            }
            Item::ExternBlock(eb) => {
                for d in &eb.declarations {
                    declared_fns.insert(d.name.clone());
                }
            }
            Item::Stmt(s) => {
                if is_top_level {
                    if let Stmt::VarDecl { name, .. } | Stmt::ConstDecl { name, .. } = s {
                        declared_vars.insert(name.clone());
                    }
                }
                collect_call_arities_in_stmt(s, call_arities);
            }
            _ => {}
        }
    }
}

fn build_static_check_program(
    program: &Program,
    bound_vars: &[(String, HrType, bool)],
    persisted_items: &[Item],
    registered_fns: &[String],
) -> Program {
    let zero_span = Span::new(0, 0, 0, 0);
    let mut declared_vars = std::collections::HashSet::new();
    let mut declared_fns = std::collections::HashSet::new();
    let mut call_arities = std::collections::HashMap::new();

    collect_call_arities_in_items(
        &program.items,
        &mut declared_vars,
        &mut declared_fns,
        &mut call_arities,
        true,
    );

    let new_item_keys: std::collections::HashSet<_> = program
        .items
        .iter()
        .filter_map(persisted_item_key)
        .collect();
    let mut persisted_decls = Vec::new();
    let mut persisted_bodies = Vec::new();
    for item in persisted_items {
        if persisted_item_key(item).is_some_and(|k| new_item_keys.contains(&k)) {
            continue;
        }
        match item {
            Item::ExternBlock(eb) => {
                let remaining: Vec<ExternDecl> = eb
                    .declarations
                    .iter()
                    .filter(|d| !declared_fns.contains(&d.name))
                    .cloned()
                    .collect();
                if !remaining.is_empty() {
                    let mut filtered = eb.clone();
                    filtered.declarations = remaining;
                    persisted_decls.push(Item::ExternBlock(filtered));
                }
            }
            Item::TypeAlias { .. }
            | Item::Struct(_)
            | Item::Enum(_)
            | Item::Trait(_)
            | Item::Import(_) => persisted_decls.push(item.clone()),
            Item::Function(_) | Item::Impl(_) | Item::Module(_) | Item::Stan(_) => {
                persisted_bodies.push(item.clone());
            }
            Item::Stmt(_) => {}
        }
    }

    let mut ignored_persisted_vars = std::collections::HashSet::new();
    collect_call_arities_in_items(
        &persisted_decls,
        &mut ignored_persisted_vars,
        &mut declared_fns,
        &mut call_arities,
        true,
    );
    collect_call_arities_in_items(
        &persisted_bodies,
        &mut ignored_persisted_vars,
        &mut declared_fns,
        &mut call_arities,
        true,
    );

    let mut prefix_items = Vec::new();
    let dyn_ty = hr_lang::types::internal_dynamic_type();
    let mut extern_decls = Vec::new();
    for (callee, &arity) in &call_arities {
        let is_bridge = registered_fns.iter().any(|n| n == callee)
            || hr_lang::stdlib::rust_bridge::is_registered(callee);
        if is_bridge && !declared_fns.contains(callee) {
            let params = (0..arity)
                .map(|idx| Param {
                    name: format!("arg_{idx}"),
                    ty: dyn_ty.clone(),
                    is_mutable: false,
                    default_value: Some(Box::new(Expr::IntLit {
                        value: 0,
                        span: zero_span,
                    })),
                    span: zero_span,
                })
                .collect();
            extern_decls.push(ExternDecl {
                name: callee.clone(),
                params,
                return_type: Some(dyn_ty.clone()),
                span: zero_span,
            });
        }
    }
    if !extern_decls.is_empty() {
        prefix_items.push(Item::ExternBlock(ExternBlockDecl {
            language: "rust".to_string(),
            declarations: extern_decls,
            is_public: false,
            span: zero_span,
        }));
    }

    prefix_items.extend(persisted_decls);

    for (vname, vty, is_mut) in bound_vars {
        if !declared_vars.contains(vname) {
            prefix_items.push(Item::Stmt(Stmt::VarDecl {
                name: vname.clone(),
                ty: Some(vty.clone()),
                value: placeholder_expr_for_type(vty, zero_span),
                is_mutable: *is_mut,
                span: zero_span,
            }));
        }
    }

    prefix_items.extend(persisted_bodies);

    if prefix_items.is_empty() {
        return program.clone();
    }
    prefix_items.extend(program.items.iter().cloned());
    Program {
        items: prefix_items,
    }
}

impl Default for HrEngine {
    fn default() -> Self {
        Self::new()
    }
}

// ── Tests ───────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_and_get() {
        let mut engine = HrEngine::new();
        engine.bind("x", 42i64);
        let val: i64 = engine.get("x").unwrap();
        assert_eq!(val, 42);
    }

    #[test]
    fn bind_string_and_get() {
        let mut engine = HrEngine::new();
        engine.bind("name", "Alice");
        let val: String = engine.get("name").unwrap();
        assert_eq!(val, "Alice");
    }

    #[test]
    fn bind_bool_and_get() {
        let mut engine = HrEngine::new();
        engine.bind("flag", true);
        let val: bool = engine.get("flag").unwrap();
        assert!(val);
    }

    #[test]
    fn simple_hr_program() {
        let mut engine = HrEngine::new();
        // `jk x ~> 10 >_<` is HR-Lang for `let x = 10;`
        let result: i64 = engine.run_and_get("jk x ~> 10 >_<", "x").unwrap();
        assert_eq!(result, 10);
    }

    #[test]
    fn output_capture() {
        let mut engine = HrEngine::new();
        // `ngl` is HR-Lang's print statement
        engine.run("ngl 42 >_<").unwrap();
        let output = engine.output();
        assert_eq!(output, &["42"]);
    }

    #[test]
    fn bind_mut_allows_mutation() {
        let mut engine = HrEngine::new();
        engine.bind_mut("counter", 0i64);
        // HR-Lang assignment: `counter ~> 5 >_<` reassigns counter
        engine.run("counter ~> 5 >_<").unwrap();
        let val: i64 = engine.get("counter").unwrap();
        assert_eq!(val, 5);
    }

    #[test]
    fn error_on_invalid_source() {
        let mut engine = HrEngine::new();
        let result = engine.run("this is not valid HR-Lang @#$%");
        assert!(result.is_err());
    }

    #[test]
    fn error_on_missing_variable() {
        let engine = HrEngine::new();
        let result = engine.get_raw("nonexistent");
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("not found"));
    }

    #[test]
    fn multiple_runs_accumulate_state() {
        let mut engine = HrEngine::new();
        engine.run("jk a ~> 1 >_<").unwrap();
        engine.run("jk b ~> 2 >_<").unwrap();
        let a: i64 = engine.get("a").unwrap();
        let b: i64 = engine.get("b").unwrap();
        assert_eq!(a, 1);
        assert_eq!(b, 2);
    }

    #[test]
    fn reset_clears_state() {
        let mut engine = HrEngine::new();
        engine.bind("x", 1i64);
        engine.reset();
        assert!(engine.get_raw("x").is_err());
    }

    #[test]
    fn default_creates_fresh_engine() {
        let engine = HrEngine::default();
        assert!(engine.output().is_empty());
    }

    #[test]
    fn chained_binds() {
        let mut engine = HrEngine::new();
        engine.bind("a", 1i64).bind("b", 2i64).bind("c", 3i64);
        assert_eq!(engine.get::<i64>("a").unwrap(), 1);
        assert_eq!(engine.get::<i64>("b").unwrap(), 2);
        assert_eq!(engine.get::<i64>("c").unwrap(), 3);
    }

    #[test]
    fn register_fn_called_from_hr() {
        let mut engine = HrEngine::new();
        engine.register_fn("double", |args: &[HrValue]| {
            let n = i64::from_hr(args[0].clone())?;
            Ok((n * 2).into_hr())
        });
        let result: i64 = engine
            .run_and_get("jk result ~> double 21 // >_<", "result")
            .unwrap();
        assert_eq!(result, 42);
    }

    #[test]
    fn register_fn_multiple_args() {
        let mut engine = HrEngine::new();
        engine.register_fn("embed_add", |args: &[HrValue]| {
            let a = i64::from_hr(args[0].clone())?;
            let b = i64::from_hr(args[1].clone())?;
            Ok((a + b).into_hr())
        });
        let result: i64 = engine
            .run_and_get("jk result ~> embed_add 3 / 4 // >_<", "result")
            .unwrap();
        assert_eq!(result, 7);
    }

    #[test]
    fn register_fn_string_ops() {
        let mut engine = HrEngine::new();
        engine.register_fn("shout", |args: &[HrValue]| {
            let s = String::from_hr(args[0].clone())?;
            Ok(s.to_uppercase().into_hr())
        });
        let result: String = engine
            .run_and_get("jk result ~> shout {{hello}} // >_<", "result")
            .unwrap();
        assert_eq!(result, "HELLO");
    }

    #[test]
    fn register_fn_error_propagation() {
        let mut engine = HrEngine::new();
        engine.register_fn("boom", |_args: &[HrValue]| {
            Err(HrEmbedError::new("💣 intentional explosion"))
        });
        let result = engine.run("jk x ~> boom // >_<");
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("explosion"));
    }

    #[test]
    fn register_fn_with_bound_values() {
        let mut engine = HrEngine::new();
        engine.bind("base", 100i64);
        engine.register_fn("offset", |args: &[HrValue]| {
            let n = i64::from_hr(args[0].clone())?;
            Ok((n + 10).into_hr())
        });
        // Use the bound value and the registered fn together
        let result: i64 = engine
            .run_and_get("jk result ~> offset base // >_<", "result")
            .unwrap();
        assert_eq!(result, 110);
    }

    #[test]
    fn isolated_engines_reset_cleanup_and_nested_call_arity_discovery() {
        // 1. Two HrEngine instances registering the same callback name never clobber each other
        let mut engine_a = HrEngine::new();
        let mut engine_b = HrEngine::new();
        engine_a.register_fn("calc_tag", |args: &[HrValue]| {
            let n = i64::from_hr(args[0].clone())?;
            Ok((n + 100).into_hr())
        });
        engine_b.register_fn("calc_tag", |args: &[HrValue]| {
            let n = i64::from_hr(args[0].clone())?;
            Ok((n * 10).into_hr())
        });
        assert_eq!(
            engine_a
                .run_and_get::<i64>("jk r ~> calc_tag 5 // >_<", "r")
                .expect("engine_a call"),
            105
        );
        assert_eq!(
            engine_b
                .run_and_get::<i64>("jk r ~> calc_tag 5 // >_<", "r")
                .expect("engine_b call"),
            50
        );
        assert!(
            !hr_lang::stdlib::rust_bridge::is_registered("calc_tag"),
            "Per-engine callbacks must not pollute the global rust_bridge"
        );

        // 2. reset() clears engine_a's callback without affecting engine_b or global rust_bridge
        engine_a.reset();
        assert!(
            engine_a.run("jk r ~> calc_tag 5 // >_<").is_err(),
            "reset() must remove registered engine callbacks"
        );
        assert_eq!(
            engine_b
                .run_and_get::<i64>("jk r ~> calc_tag 7 // >_<", "r")
                .expect("engine_b unaffected by engine_a.reset()"),
            70
        );
        hr_lang::stdlib::rust_bridge::register("global_compat_bridge_fn", |_args| {
            Ok(Value::Int(999))
        });
        assert_eq!(
            engine_a
                .run_and_get::<i64>("jk g ~> global_compat_bridge_fn // >_<", "g")
                .expect("global rust_bridge remains compatible"),
            999
        );

        // 3. Call arity discovery inside Closure, IfExpr, StructLit, HashMapLit, and TemplateLit
        let mut engine_c = HrEngine::new();
        engine_c.register_fn("cb_pair", |args: &[HrValue]| {
            let a = i64::from_hr(args[0].clone())?;
            let b = i64::from_hr(args[1].clone())?;
            Ok((a + b).into_hr())
        });
        let closure_res: Vec<HrValue> = engine_c
            .run_and_get(
                "jk mapped ~> [10, 20]'s map (\\~/ |d-_-b x| => cb_pair x / 22 // /~\\) // >_<",
                "mapped",
            )
            .expect("callback inside closure must typecheck and execute");
        assert_eq!(closure_res, vec![HrValue::Int(32), HrValue::Int(42)]);

        let if_res: i64 = engine_c
            .run_and_get(
                "jk picked ~> vibe love {uwu} cb_pair 19 / 23 // >_< {owo} mid {uwu} 0 >_< {owo} >_<",
                "picked",
            )
            .expect("callback inside IfExpr must typecheck and execute");
        assert_eq!(if_res, 42);

        let interp_res: String = engine_c
            .run_and_get("jk msg ~> {{{sum={{cb_pair 3 / 4 //}}!}}} >_<", "msg")
            .expect("callback inside TemplateLit must typecheck and execute");
        assert_eq!(interp_res, "sum=7!");
    }

    #[test]
    fn static_type_and_consent_errors_rejected_in_run_and_jit() {
        let mut engine = HrEngine::new();
        assert!(
            engine.run("fr d-_-b wrong ~> {{not_an_int}} >_<").is_err(),
            "HrEngine::run must reject static type mismatches"
        );
        assert!(
            engine
                .run("fr $_$ s1 ~> {{secret}} >_<\nfr $_$ s2 ~> s1 >_<\nngl s1 >_<")
                .is_err(),
            "HrEngine::run must reject use-after-move consent violations"
        );
        engine.bind("locked_val", 10i64);
        assert!(
            engine.run("locked_val ~> 99 >_<").is_err(),
            "HrEngine::run must statically reject mutating immutable bound vars"
        );
        #[cfg(feature = "codegen")]
        {
            assert!(
                engine
                    .run_jit("fr d-_-b wrong ~> {{not_an_int}} >_<")
                    .is_err(),
                "HrEngine::run_jit must reject static type mismatches"
            );
        }
    }

    // ── JIT mode tests ──────────────────────────────────────────

    #[cfg(feature = "codegen")]
    mod jit_tests {
        use super::*;

        #[test]
        fn jit_simple_program() {
            let mut engine = HrEngine::new();
            // Simple JIT execution — ngl prints to stdout, returns exit code 0
            let exit_code = engine.run_jit("ngl 42 >_<").unwrap();
            assert_eq!(exit_code, 0);
        }

        #[test]
        fn jit_arithmetic() {
            let mut engine = HrEngine::new();
            let exit_code = engine.run_jit("jk x ~> 10 +_+ 32 >_< ngl x >_<").unwrap();
            assert_eq!(exit_code, 0);
        }

        #[test]
        fn jit_register_fn_called() {
            let mut engine = HrEngine::new();
            engine.register_fn("jit_triple", |args: &[HrValue]| {
                let n = i64::from_hr(args[0].clone())?;
                Ok((n * 3).into_hr())
            });
            let exit_code = engine
                .run_jit("jk result ~> jit_triple 14 // >_<\nngl result >_<")
                .unwrap();
            assert_eq!(exit_code, 0);
        }

        #[test]
        fn jit_register_fn_string_result() {
            let mut engine = HrEngine::new();
            engine.register_fn("jit_greet", |args: &[HrValue]| {
                let name = String::from_hr(args[0].clone())?;
                Ok(format!("Hello, {name}!").into_hr())
            });
            let exit_code = engine
                .run_jit("jk msg ~> jit_greet {{World}} // >_<\nngl msg >_<")
                .unwrap();
            assert_eq!(exit_code, 0);
        }

        #[test]
        fn jit_register_fn_multi_args() {
            let mut engine = HrEngine::new();
            engine.register_fn("jit_add_two", |args: &[HrValue]| {
                let a = i64::from_hr(args[0].clone())?;
                let b = i64::from_hr(args[1].clone())?;
                Ok((a + b).into_hr())
            });
            let exit_code = engine
                .run_jit("jk result ~> jit_add_two 20 / 22 // >_<\nngl result >_<")
                .unwrap();
            assert_eq!(exit_code, 0);
        }

        #[test]
        fn jit_same_fn_works_in_both_modes() {
            let mut engine = HrEngine::new();
            engine.register_fn("dual_mode_fn", |args: &[HrValue]| {
                let n = i64::from_hr(args[0].clone())?;
                Ok((n * 10).into_hr())
            });

            // Test interpreter mode
            let interp_result: i64 = engine
                .run_and_get("jk result ~> dual_mode_fn 5 // >_<", "result")
                .unwrap();
            assert_eq!(interp_result, 50);

            // Test JIT mode — same function, different execution path
            let exit_code = engine
                .run_jit("jk x ~> dual_mode_fn 5 // >_<\nngl x >_<")
                .unwrap();
            assert_eq!(exit_code, 0);
        }

        #[test]
        fn jit_register_fn_with_jailbreak() {
            // Explicit jailbreak FFI blocks work alongside auto-registered functions.
            let mut engine = HrEngine::new();
            engine.register_fn("bc_double", |args: &[HrValue]| {
                let n = i64::from_hr(args[0].clone())?;
                Ok((n * 2).into_hr())
            });
            let exit_code = engine
                .run_jit(
                    "jailbreak {{rust}} {uwu}\n    cook bc_double |d-_-b n| ~> d-_-b >_<\n{owo}\njk result ~> bc_double 21 // >_<\nngl result >_<",
                )
                .unwrap();
            assert_eq!(exit_code, 0);
        }
    }
}
