use super::*;

/// Finds a FunctionDecl by name in the program AST (including nested modules).
/// Returns the original declaration with correct type annotations.
#[cfg(any(feature = "codegen", feature = "cit-jit"))]
pub(crate) fn find_function_in_program<'a>(
    program: &'a Program,
    name: &str,
) -> Option<&'a FunctionDecl> {
    find_function_in_items(&program.items, name)
}

/// Recursively searches items for a FunctionDecl with the given name.
#[cfg(any(feature = "codegen", feature = "cit-jit"))]
pub(crate) fn find_function_in_items<'a>(
    items: &'a [Item],
    name: &str,
) -> Option<&'a FunctionDecl> {
    for item in items {
        match item {
            Item::Function(f) if f.name == name => return Some(f),
            Item::Module(m) => {
                if let Some(found) = find_function_in_items(&m.items, name) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// Builds an AST FunctionDecl from interpreter function components.
#[cfg(any(feature = "codegen", feature = "cit-jit"))]
pub(crate) fn build_function_decl(name: &str, params: &[Param], body: &[Stmt]) -> FunctionDecl {
    let return_type = infer_return_type(body);
    FunctionDecl {
        name: name.to_string(),
        params: params.to_vec(),
        return_type,
        body: body.to_vec(),
        is_public: false,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        slob_limit: None,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: Span::new(0, 0, 0, 0),
    }
}

/// Attempts to infer a return type from the function body.
/// Returns Some(type) if all return paths use typed values, None if ambiguous.
#[cfg(any(feature = "codegen", feature = "cit-jit"))]
pub(crate) fn infer_return_type(body: &[Stmt]) -> Option<HrType> {
    for stmt in body.iter().rev() {
        match stmt {
            Stmt::Return {
                value: Some(expr), ..
            } => return infer_expr_type(expr),
            Stmt::ExprStmt { expr, .. } => return infer_expr_type(expr),
            _ => {}
        }
    }
    None
}

/// Attempts to infer the type of an expression from its AST structure.
#[cfg(any(feature = "codegen", feature = "cit-jit"))]
pub(crate) fn infer_expr_type(expr: &Expr) -> Option<HrType> {
    match expr {
        Expr::IntLit { .. } => Some(HrType::Int),
        Expr::FloatLit { .. } => Some(HrType::Float),
        Expr::BoolLit { .. } => Some(HrType::Bool),
        Expr::StringLit { .. } => Some(HrType::Str),
        Expr::BinaryOp { left, op, .. } => match op {
            BinOp::Lt
            | BinOp::Gt
            | BinOp::Le
            | BinOp::Ge
            | BinOp::Eq
            | BinOp::Ne
            | BinOp::And
            | BinOp::Or => Some(HrType::Bool),
            _ => infer_expr_type(left),
        },
        Expr::UnaryOp { op, operand, .. } => match op {
            UnaryOp::Not => Some(HrType::Bool),
            _ => infer_expr_type(operand),
        },
        Expr::Call { .. } | Expr::Ident { .. } => None,
        _ => None,
    }
}

pub(crate) fn eval_field_assign(
    env: &mut Env,
    object: &Expr,
    field: &str,
    val: Value,
    span: Span,
) -> EvalResult {
    // 1. Direct struct or reference variable (zero-allocation in-place fast path for Structs)
    if let Expr::Ident { name, .. } = object {
        if env.try_set_struct_field_in_place(name, field, val.clone(), span)? {
            return Ok(Value::Void);
        }
        if let Some(binding) = env.get_binding(name) {
            match &binding.value {
                Value::RefMut(target) => {
                    let field_target = target.clone().project_field(field);
                    resolve_target_write(env, &field_target, val, span)?;
                    return Ok(Value::Void);
                }
                Value::Ref(_) => {
                    return Err(runtime_err_eval(
                        "💥 Cannot mutate field through an immutable reference (&). Commit to jk fling (&jk)! 🧊",
                        span,
                    ));
                }
                _ => {}
            }
        }
    }

    if let Expr::SelfRef { .. } = object {
        if env.try_set_struct_field_in_place("self", field, val.clone(), span)? {
            return Ok(Value::Void);
        }
        if env.get("self").is_none()
            && env.try_set_struct_field_in_place("me", field, val.clone(), span)?
        {
            return Ok(Value::Void);
        }
    }

    // 2. Explicit dereference: (*r).field ~> val
    if let Expr::Deref {
        value: inner,
        span: deref_span,
    } = object
    {
        let ref_val = eval_expr(env, inner)?;
        match ref_val {
            Value::RefMut(ref target) => {
                let field_target = target.clone().project_field(field);
                resolve_target_write(env, &field_target, val, *deref_span)?;
                return Ok(Value::Void);
            }
            Value::Ref(_) => {
                return Err(runtime_err_eval(
                    "💥 Cannot mutate field through an immutable reference (&). Commit to jk fling (&jk)! 🧊",
                    *deref_span,
                ));
            }
            _ => {
                return Err(runtime_err_eval(
                    "💥 Cannot dereference a non-reference value. 🎯",
                    *deref_span,
                ));
            }
        }
    }

    // 3. Nested projections: e.g. a.b.c ~> val or r.b.c ~> val
    match eval_to_ref_target(env, object) {
        Ok(base_target) => {
            let field_target = base_target.project_field(field);
            resolve_target_write(env, &field_target, val, span)?;
            Ok(Value::Void)
        }
        Err(_not_place_err) => Err(runtime_err_eval(
            "💥 Can't set field on this. Not a struct! 🏗️",
            span,
        )),
    }
}

pub(crate) fn eval_index_assign(
    env: &mut Env,
    object: &Expr,
    index: &Expr,
    val: Value,
    span: Span,
) -> EvalResult {
    let obj = eval_expr(env, object)?;
    let idx = eval_expr(env, index)?;
    let mut current = obj;
    while let Value::Ref(ref target) | Value::RefMut(ref target) = current {
        if let Value::Ref(_) = current {
            return Err(runtime_err_eval(
                "💥 Cannot mutate through immutable reference (&). Mutability requires &jk! 🚫",
                span,
            ));
        }
        current = resolve_target_read(env, target, span)?;
    }
    match current {
        Value::Array(arr) => {
            let idx_val = expect_int(&idx, span)?;
            if idx_val < 0 {
                return Err(runtime_err_eval(
                    "💥 Negative array index is NOT it bestie! Keep it positive! 🚧",
                    span,
                ));
            }
            let i = idx_val as usize;
            let mut arr_ref = arr.lock().unwrap();
            if i >= arr_ref.len() {
                return Err(runtime_err_eval("💥 Array index out of bounds. You've reached beyond your pay grade. Please file a promotion request first. 🚧", span));
            }
            arr_ref[i] = val;
            Ok(Value::Void)
        }
        Value::HashMap(map) => {
            let single = match &idx {
                Value::Array(arr) => {
                    let g = arr.lock().unwrap();
                    (g.len() == 1).then(|| g[0].clone())
                }
                _ => None,
            };
            let idx_val = match single {
                Some(v) => v,
                None => idx,
            };
            let key = encode_hashmap_key(&map, Some(&idx_val), true, span)?;
            map.lock().unwrap().insert(key, val);
            Ok(Value::Void)
        }
        Value::Tuple(_) => {
            let idx_val = expect_int(&idx, span)?;
            if idx_val < 0 {
                return Err(runtime_err_eval(
                    "💥 Negative tuple index is NOT it bestie! Keep it positive! 🚧",
                    span,
                ));
            }
            let base_target = eval_to_ref_target(env, object)?;
            let elem_target = base_target.project_index(idx_val as usize);
            resolve_target_write(env, &elem_target, val, span)?;
            Ok(Value::Void)
        }
        _ => Err(runtime_err_eval(
            "💥 Can't index-assign into this. Not indexable! 📇",
            span,
        )),
    }
}

// ── Extern block evaluation ─────────────────────────────────────

/// Evaluates a `jailbreak` extern block by verifying declared functions
/// are registered in the Rust bridge.
pub(crate) fn eval_extern_block(env: &Env, ext: &crate::ast::ExternBlockDecl) -> EvalResult {
    if ext.language != "rust" {
        return Err(runtime_err_eval(
            &format!(
                "💥 jailbreak only supports \"rust\" contractors right now, \
                 not \"{}\". HR hasn't approved that vendor yet! 🏢",
                ext.language
            ),
            ext.span,
        ));
    }
    for decl in &ext.declarations {
        if !env.has_local_bridge_fn(&decl.name)
            && !crate::stdlib::rust_bridge::is_registered(&decl.name)
        {
            return Err(runtime_err_eval(
                &format!(
                    "💥 Extern contractor '{}' hasn't been registered with HR! \
                     Register it via rust_bridge::register() first. 📋",
                    decl.name
                ),
                decl.span,
            ));
        }
    }
    Ok(Value::Void)
}

// ── Module system ───────────────────────────────────────────────

/// Evaluates a module declaration — processes inline items or handles file-based module.
pub(crate) fn eval_module(env: &mut Env, m: &crate::ast::ModuleDecl) -> EvalResult {
    eval_module_with_prefix(env, m, None)
}

/// Evaluates a module with a known prefix for nested module tracking.
pub(crate) fn eval_module_with_prefix(
    env: &mut Env,
    m: &crate::ast::ModuleDecl,
    parent_prefix: Option<&str>,
) -> EvalResult {
    if m.items.is_empty() {
        Ok(Value::Void)
    } else {
        let module_path = match parent_prefix {
            Some(p) => format!("{}::{}", p, m.name),
            None => m.name.clone(),
        };
        let prev_module = env.current_module().map(|s| s.to_string());
        env.set_current_module(Some(module_path.clone()));
        for item in &m.items {
            match item {
                Item::Stmt(stmt) => _ = eval_stmt(env, stmt)?,
                Item::Module(sub_m) => _ = eval_module_with_prefix(env, sub_m, Some(&module_path))?,
                Item::Import(imp) => _ = eval_import(env, imp)?,
                _ => {}
            }
        }
        env.set_current_module(prev_module);
        Ok(Value::Void)
    }
}

/// Evaluates an import declaration — loads file or resolves inline module.
pub(crate) fn eval_import(env: &mut Env, imp: &crate::ast::ImportDecl) -> EvalResult {
    let path = &imp.path;
    let full_path = path.join("::");
    let is_inline = env.get_function(&full_path).is_some()
        || env.has_items_with_prefix(&format!("{}::", full_path));

    if is_inline {
        env.register_import(path, imp.alias.as_deref());
        return Ok(Value::Void);
    }

    let file_path = resolve_module_file_path(path, env.module_search_path())?;
    if env.is_module_loaded(&file_path) {
        return Err(runtime_err_eval(
            &format!(
                "💥 Circular import detected: '{}' is already being loaded. \
                      That's a toxic cycle, bestie! 🔄",
                file_path
            ),
            imp.span,
        ));
    }

    env.mark_module_loaded(file_path.clone());
    let source = std::fs::read_to_string(&file_path).map_err(|e| {
        runtime_err_eval(
            &format!("💥 Could not load module file '{file_path}': {e}. Did it ghost you? 👻"),
            imp.span,
        )
    })?;

    let tokens = crate::lexer::tokenize(&source).map_err(EvalError::from_errors)?;
    let program = crate::parser::parse(tokens).map_err(EvalError::from_errors)?;
    env.register_declarations_with_prefix(&program.items, &full_path);

    for item in &program.items {
        match item {
            Item::Stmt(stmt) => _ = eval_stmt(env, stmt)?,
            Item::Import(sub_imp) => _ = eval_import(env, sub_imp)?,
            Item::Module(sub_m) => _ = eval_module(env, sub_m)?,
            _ => {}
        }
    }
    env.register_import(path, imp.alias.as_deref());
    Ok(Value::Void)
}

/// Resolves a module path to a file system path.
pub(crate) fn resolve_module_file_path(
    path: &[String],
    search_path: Option<&std::path::PathBuf>,
) -> Result<String, EvalError> {
    let joined = path.join("/");
    let resolve = |rel: String| match search_path {
        Some(base) => base.join(&rel).to_string_lossy().into_owned(),
        None => rel,
    };
    let file_path = resolve(format!("{joined}.hr"));
    if std::path::Path::new(&file_path).exists() {
        return Ok(file_path);
    }
    let dir_path = resolve(format!("{joined}/mod.hr"));
    if std::path::Path::new(&dir_path).exists() {
        return Ok(dir_path);
    }
    Err(EvalError::single_error(crate::error::HrError::new(
        crate::error::ErrorKind::Runtime,
        format!("💥 Module file not found: '{file_path}' or '{dir_path}'. Where did it go? 🔍"),
        None,
    )))
}

/// Registers module declarations (functions, structs, enums, traits, impls, stans, imports,
/// and top-level/submodule `og`/`jk`/`fr` variable/constant bindings) into `env` without
/// executing script expression or print statements in either the root module or submodules.
pub fn load_module_into_env(program: &Program, env: &mut Env) -> HrResult<()> {
    env.register_declarations(&program.items);
    load_module_bindings_with_prefix(env, &program.items, None).map_err(|err| match err {
        EvalError::Errors(errs) => errs.into_vec(),
        EvalError::Signal(_) => vec![HrError::new(
            ErrorKind::Runtime,
            "💥 Unexpected control flow signal during module initialization.",
            None,
        )],
    })
}

fn load_module_bindings_with_prefix(
    env: &mut Env,
    items: &[Item],
    parent_prefix: Option<&str>,
) -> Result<(), EvalError> {
    for item in items {
        match item {
            Item::Import(imp) => {
                load_import_bindings_only(env, imp)?;
            }
            Item::ExternBlock(ext) => {
                eval_extern_block(env, ext)?;
            }
            Item::Module(m) => {
                if !m.items.is_empty() {
                    let module_path = match parent_prefix {
                        Some(p) => format!("{p}::{}", m.name),
                        None => m.name.clone(),
                    };
                    let prev_module = env.current_module().map(|s| s.to_string());
                    env.set_current_module(Some(module_path.clone()));
                    let res = load_module_bindings_with_prefix(env, &m.items, Some(&module_path));
                    env.set_current_module(prev_module);
                    res?;
                }
            }
            Item::Stmt(
                stmt @ (Stmt::ConstDecl { .. } | Stmt::VarDecl { .. } | Stmt::Destructure { .. }),
            ) => {
                eval_stmt(env, stmt)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn load_import_bindings_only(env: &mut Env, imp: &crate::ast::ImportDecl) -> Result<(), EvalError> {
    let path = &imp.path;
    let full_path = path.join("::");
    let is_inline = env.get_function(&full_path).is_some()
        || env.has_items_with_prefix(&format!("{full_path}::"));

    if is_inline {
        env.register_import(path, imp.alias.as_deref());
        return Ok(());
    }

    let file_path = resolve_module_file_path(path, env.module_search_path())?;
    if env.is_module_loaded(&file_path) {
        return Err(runtime_err_eval(
            &format!(
                "💥 Circular import detected: '{file_path}' is already being loaded. \
                      That's a toxic cycle, bestie! 🔄"
            ),
            imp.span,
        ));
    }

    env.mark_module_loaded(file_path.clone());
    let source = std::fs::read_to_string(&file_path).map_err(|e| {
        runtime_err_eval(
            &format!("💥 Could not load module file '{file_path}': {e}. Did it ghost you? 👻"),
            imp.span,
        )
    })?;

    let tokens = crate::lexer::tokenize(&source).map_err(EvalError::from_errors)?;
    let program = crate::parser::parse(tokens).map_err(EvalError::from_errors)?;
    env.register_declarations_with_prefix(&program.items, &full_path);
    load_module_bindings_with_prefix(env, &program.items, Some(&full_path))?;
    env.register_import(path, imp.alias.as_deref());
    Ok(())
}

/// Directly invokes a registered HR-Lang function `func_name` inside an existing `Env`
/// with `args`, returning its `Value` without mutating the AST or re-running top-level code.
pub fn call_function_in_env(env: &mut Env, func_name: &str, args: &[Value]) -> HrResult<Value> {
    let fn_val = env.get_function(func_name).cloned().ok_or_else(|| {
        vec![HrError::new(
            ErrorKind::Runtime,
            format!("💥 Function '{func_name}' is not defined in module environment"),
            None,
        )]
    })?;
    match call_value(env, &fn_val, args, dummy_span()) {
        Ok(val) => Ok(val),
        Err(EvalError::Signal(Signal::Return(val))) => Ok(val),
        Err(EvalError::Errors(errs)) => Err(errs.into_vec()),
        Err(EvalError::Signal(_)) => Err(vec![HrError::new(
            ErrorKind::Runtime,
            format!("💥 Unexpected loop control signal escaping '{func_name}'"),
            None,
        )]),
    }
}
