use std::sync::{Arc, Mutex};
pub mod env;
pub mod value;

use env::{runtime_err, Env, SlobState};
use value::{value_may_contain_crashout, ClosureBody, FxHashMap, Projection, RefTarget, Value};

use crate::{
    ast::{types::HrType, *},
    error::{ErrorKind, HrError, HrResult},
    span::Span,
};

/// Signal for control flow (break, continue, return).
#[derive(Debug)]
pub(crate) enum Signal {
    Return(Value),
    Break(Option<Value>),
    Continue,
}

pub(crate) type EvalResult = Result<Value, EvalError>;

/// Internal error that can be either a boxed HrError slice or an unboxed control flow signal.
#[derive(Debug)]
pub(crate) enum EvalError {
    Errors(Box<[HrError]>),
    Signal(Signal),
}

impl EvalError {
    #[cold]
    #[inline(never)]
    pub(crate) fn from_errors(errors: Vec<HrError>) -> Self {
        EvalError::Errors(errors.into_boxed_slice())
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn single_error(error: HrError) -> Self {
        EvalError::Errors(Box::new([error]))
    }
}

impl From<Vec<HrError>> for EvalError {
    #[cold]
    #[inline(never)]
    fn from(e: Vec<HrError>) -> Self {
        EvalError::Errors(e.into_boxed_slice())
    }
}

pub(crate) fn dummy_span() -> Span {
    Span::new(0, 0, 0, 0)
}

/// Runs Crashout exit interviews for values going out of scope.
#[inline(always)]
pub(crate) fn run_crashout_handlers(env: &mut Env, scope_bindings: Option<env::Scope>) {
    run_crashout_handlers_skip(env, scope_bindings, 0);
}

/// Invokes `on_crashout` on a single `Value` if its struct type implements `Crashout`.
#[inline(always)]
pub(crate) fn run_crashout_value(env: &mut Env, val: &Value) {
    if env.in_crashout || !env.has_crashout_impls() {
        return;
    }
    if let Value::Struct {
        name: type_name, ..
    } = val
    {
        if env.has_trait_impl(type_name, crate::lexer::token::TRAIT_CRASHOUT) {
            if let Some(method_val) = env
                .get_method(type_name, crate::lexer::token::METHOD_ON_CRASHOUT)
                .cloned()
            {
                env.in_crashout = true;
                let result = call_value(env, &method_val, std::slice::from_ref(val), dummy_span());
                env.in_crashout = false;
                if let Err(EvalError::Errors(errs)) = result {
                    for err in errs.iter() {
                        eprintln!(
                            "⚠️ {} {} error: {}",
                            crate::lexer::token::TRAIT_CRASHOUT,
                            crate::lexer::token::METHOD_ON_CRASHOUT,
                            err.message
                        );
                    }
                }
            }
        }
    }
}

#[inline(always)]
pub(crate) fn run_crashout_handlers_skip(
    env: &mut Env,
    scope_bindings: Option<env::Scope>,
    skip_params: usize,
) {
    let Some(bindings) = scope_bindings else {
        return;
    };
    if env.in_crashout || !env.has_crashout_impls() {
        env.recycle_scope(bindings);
        return;
    }
    for binding in bindings.values_rev_skip(skip_params) {
        run_crashout_value(env, &binding.value);
    }
    env.recycle_scope(bindings);
}

/// Interprets an HR-Lang program and returns the last value.
pub fn interpret(program: &Program) -> HrResult<Value> {
    let mut env = Env::new();
    interpret_with_env(program, &mut env)
}

/// Interprets an HR-Lang program with the checked-overflow-safe optimizer pass applied first.
pub fn interpret_optimized(program: &mut Program) -> HrResult<Value> {
    crate::optimizer::optimize_for_checked_interp(program);
    interpret(program)
}

/// Interprets with a given environment (allows output capture for tests).
pub fn interpret_with_env(program: &Program, env: &mut Env) -> HrResult<Value> {
    env.register_declarations(&program.items);
    let mut last = Value::Void;
    let last_idx = program.items.len().saturating_sub(1);
    for (idx, item) in program.items.iter().enumerate() {
        let res = match item {
            Item::Stmt(stmt)
                if matches!(
                    stmt,
                    Stmt::Block { .. }
                        | Stmt::If {
                            else_body: None,
                            ..
                        }
                ) || (idx < last_idx
                    && matches!(stmt, Stmt::If { .. } | Stmt::Match { .. })) =>
            {
                eval_discarded_stmt(env, stmt).map(|()| Value::Void)
            }
            _ => eval_item(env, item),
        };
        match res {
            Ok(v) => {
                if let Item::Stmt(Stmt::ExprStmt { expr, .. }) = item {
                    if crate::middle::expr_produces_discardable_rvalue(expr)
                        || matches!(expr, Expr::TryPropagate { .. })
                    {
                        run_crashout_value(env, &v);
                    }
                }
                last = v;
            }
            Err(EvalError::Errors(e)) => return Err(e.into_vec()),
            Err(EvalError::Signal(sig)) => match sig {
                Signal::Return(v) => return Ok(v),
                _ => {
                    return Err(vec![HrError::new(
                        ErrorKind::Runtime,
                        "💥 Unexpected control flow signal at top level. Rude.",
                        None,
                    )]);
                }
            },
        }
    }
    if !crate::middle::program_has_exec_top_level_stmts(&program.items) {
        if let Some(main_val) = env.get_function("main").cloned() {
            let main_req_params = match &main_val {
                Value::Function(f) => f
                    .params
                    .iter()
                    .filter(|p| p.default_value.is_none())
                    .count(),
                _ => 0,
            };
            if main_req_params > 0 {
                return Err(vec![runtime_err(
                    format!(
                        "'main' declares {main_req_params} parameter(s) and cannot be invoked implicitly as a program entrypoint"
                    ),
                    dummy_span(),
                )]);
            }
            match call_value(env, &main_val, &[], dummy_span()) {
                Ok(v) => last = v,
                Err(EvalError::Errors(e)) => return Err(e.into_vec()),
                Err(EvalError::Signal(Signal::Return(v))) => return Ok(v),
                Err(EvalError::Signal(_)) => {
                    return Err(vec![HrError::new(
                        ErrorKind::Runtime,
                        "💥 Unexpected control flow signal from main. Rude.",
                        None,
                    )]);
                }
            }
        }
    }
    Ok(last)
}

// ── Adaptive JIT support ────────────────────────────────────────

#[cfg(any(feature = "codegen", feature = "cit-jit"))]
use std::cell::{Cell, RefCell};

#[cfg(any(feature = "codegen", feature = "cit-jit"))]
struct ActiveJitSession {
    cache: crate::jit::JitCache,
    /// Raw pointer to the active `Program` on the stack, valid for the lifetime of `JitSessionGuard`.
    program_ptr: *const Program,
}

#[cfg(any(feature = "codegen", feature = "cit-jit"))]
thread_local! {
    /// Fast boolean flag avoiding `RefCell` borrows on the hot non-JIT interpreter path.
    static JIT_ACTIVE: Cell<bool> = const { Cell::new(false) };

    /// Safe re-entrant thread-local session scoped strictly by `JitSessionGuard`.
    static ACTIVE_JIT: RefCell<Option<ActiveJitSession>> = const { RefCell::new(None) };
}

#[cfg(any(feature = "codegen", feature = "cit-jit"))]
#[inline(always)]
pub(crate) fn is_jit_active() -> bool {
    JIT_ACTIVE.with(Cell::get)
}

#[cfg(not(any(feature = "codegen", feature = "cit-jit")))]
#[inline(always)]
pub(crate) fn is_jit_active() -> bool {
    false
}

#[cfg(any(feature = "codegen", feature = "cit-jit"))]
struct JitSessionGuard<'a> {
    caller_cache: &'a mut crate::jit::JitCache,
    prev_session: Option<ActiveJitSession>,
    prev_active: bool,
}

#[cfg(any(feature = "codegen", feature = "cit-jit"))]
impl<'a> JitSessionGuard<'a> {
    fn enter(program: &'a Program, caller_cache: &'a mut crate::jit::JitCache) -> Self {
        let taken_cache = std::mem::take(caller_cache);
        let new_session = ActiveJitSession {
            cache: taken_cache,
            program_ptr: program as *const Program,
        };
        let prev_session = ACTIVE_JIT.with(|slot| slot.borrow_mut().replace(new_session));
        let prev_active = JIT_ACTIVE.with(|flag| flag.replace(true));
        Self {
            caller_cache,
            prev_session,
            prev_active,
        }
    }
}

#[cfg(any(feature = "codegen", feature = "cit-jit"))]
impl Drop for JitSessionGuard<'_> {
    fn drop(&mut self) {
        JIT_ACTIVE.with(|flag| flag.set(self.prev_active));
        let finished = ACTIVE_JIT.with(|slot| {
            let mut guard = slot.borrow_mut();
            match self.prev_session.take() {
                Some(prev) => guard.replace(prev),
                None => guard.take(),
            }
        });
        if let Some(session) = finished {
            *self.caller_cache = session.cache;
        }
    }
}

/// Interprets an HR-Lang program with adaptive JIT compilation.
/// Hot functions that have JIT-eligible signatures will be compiled
/// to native code and called directly for better performance.
#[cfg(any(feature = "codegen", feature = "cit-jit"))]
pub fn interpret_with_jit(
    program: &Program,
    jit_cache: &mut crate::jit::JitCache,
) -> HrResult<Value> {
    let mut env = Env::new();
    let _jit_guard = JitSessionGuard::enter(program, jit_cache);
    env.jit_active = true;
    interpret_with_env(program, &mut env)
}

/// Returns `true` when a `fast_int_ir()` function should stay on the register bytecode engine
/// under `run --jit` (either rejected by JIT or below the warm-up threshold).
#[cfg(any(feature = "codegen", feature = "cit-jit"))]
#[inline]
pub(crate) fn should_run_fast_int_under_jit(env: &mut Env, name: &str) -> bool {
    const JIT_PROMOTE_THRESHOLD: u64 = 50;
    let state = ACTIVE_JIT.with(|slot| {
        let Ok(guard) = slot.try_borrow() else {
            return Some(true);
        };
        let Some(session) = guard.as_ref() else {
            return Some(true);
        };
        if session.cache.is_rejected(name) {
            return Some(true);
        }
        if session.cache.get_callable(name).is_some() {
            return Some(false);
        }
        #[cfg(feature = "cit-jit")]
        {
            // SAFETY: `program_ptr` is valid for the duration of `JitSessionGuard`.
            let prog = unsafe { &*session.program_ptr };
            if let Some(fdecl) = find_function_in_program(prog, name) {
                if crate::jit::callgraph::fn_has_loop_or_self_rec(fdecl) {
                    return Some(false);
                }
            }
        }
        None
    });
    match state {
        Some(decision) => decision,
        None => env.bump_call_count(name) < JIT_PROMOTE_THRESHOLD - 1,
    }
}

#[cfg(not(any(feature = "codegen", feature = "cit-jit")))]
#[inline(always)]
pub(crate) fn should_run_fast_int_under_jit(_env: &mut Env, _name: &str) -> bool {
    true
}

/// Attempts to JIT-compile and call a hot function when `is_jit_active()` is already known true.
#[cfg(any(feature = "codegen", feature = "cit-jit"))]
#[inline]
pub(crate) fn try_jit_dispatch_active(
    env: &mut Env,
    name: &str,
    params: &[Param],
    body: &[Stmt],
    args: &[Value],
    _span: Span,
) -> Option<EvalResult> {
    let lookup_state = ACTIVE_JIT.with(|slot| {
        let Ok(guard) = slot.try_borrow() else {
            return None;
        };
        let session = guard.as_ref()?;
        if let Some(callable) = session.cache.get_callable(name) {
            return Some(Ok(callable));
        }
        if session.cache.is_rejected(name) {
            return None;
        }
        Some(Err(session.program_ptr))
    })?;

    let callable = match lookup_state {
        Ok(existing) => existing,
        Err(program_ptr) => {
            // SAFETY: `program_ptr` comes from `JitSessionGuard::enter(&Program, ...)` on an
            // enclosing stack frame and remains valid until `JitSessionGuard::drop`.
            let program = unsafe { &*program_ptr };
            let owned_fallback;
            let func_decl = if let Some(found) = find_function_in_program(program, name) {
                found
            } else {
                owned_fallback = build_function_decl(name, params, body);
                &owned_fallback
            };
            let count = env.bump_call_count(name);
            let promote_now = if cfg!(feature = "cit-jit")
                && crate::jit::callgraph::fn_has_loop_or_self_rec(func_decl)
            {
                true
            } else {
                count >= 50
            };
            if !promote_now {
                return None;
            }
            ACTIVE_JIT.with(|slot| {
                let mut guard = match slot.try_borrow_mut() {
                    Ok(g) => g,
                    Err(_borrowed) => return None,
                };
                let session = guard.as_mut()?;
                if session.cache.try_compile(func_decl, program) {
                    session.cache.get_callable(name)
                } else {
                    None
                }
            })?
        }
    };

    Some(callable.call(args).map_err(EvalError::from_errors))
}

pub(crate) fn eval_item(env: &mut Env, item: &Item) -> EvalResult {
    match item {
        Item::Function(_)
        | Item::Struct(_)
        | Item::Enum(_)
        | Item::Trait(_)
        | Item::Impl(_)
        | Item::TypeAlias { .. }
        | Item::Stan(_) => Ok(Value::Void),
        Item::Module(m) => eval_module(env, m),
        Item::Import(imp) => eval_import(env, imp),
        Item::ExternBlock(ext) => eval_extern_block(env, ext),
        Item::Stmt(stmt) => eval_stmt(env, stmt),
    }
}

/// Evaluates an expression into a RefTarget pointing to a memory location.
pub(crate) fn eval_to_ref_target(env: &mut Env, expr: &Expr) -> Result<RefTarget, EvalError> {
    match expr {
        Expr::Ident { name, span } => {
            let depth = env.find_var_scope_depth(name).ok_or_else(|| {
                runtime_err_eval(
                    &format!("💥 '{name}' doesn't exist. Imaginary friends aren't variables! 👻"),
                    *span,
                )
            })?;
            Ok(RefTarget::place(depth, name.clone()))
        }

        Expr::SelfRef { .. } => {
            let name = if env.get("self").is_some() {
                "self"
            } else {
                "me"
            };
            const GLOBAL_SCOPE_DEPTH: usize = 0;
            let depth = match env.find_var_scope_depth(name) {
                Some(d) => d,
                None => GLOBAL_SCOPE_DEPTH,
            };
            Ok(RefTarget::place(depth, name))
        }

        Expr::FieldAccess {
            object,
            field,
            span,
        } => {
            if let Expr::Ident { name, .. } = object.as_ref() {
                if let Some(binding) = env.get_binding(name) {
                    match &binding.value {
                        Value::RefMut(target) | Value::Ref(target) => {
                            return Ok(target.clone().project_field(field.clone()));
                        }
                        _ => {}
                    }
                }
            }
            if let Expr::Deref { value, .. } = object.as_ref() {
                let ref_val = eval_expr(env, value)?;
                match ref_val {
                    Value::RefMut(target) | Value::Ref(target) => {
                        return Ok(target.project_field(field.clone()));
                    }
                    _ => {
                        return Err(runtime_err_eval(
                            "💥 Cannot dereference a non-reference value. 🎯",
                            *span,
                        ));
                    }
                }
            }
            let base_res = eval_to_ref_target(env, object);
            match base_res {
                Ok(target) => Ok(target.project_field(field.clone())),
                Err(_not_place_err) => {
                    let obj_val = eval_expr(env, object)?;
                    match obj_val {
                        Value::Ref(target) | Value::RefMut(target) => {
                            Ok(target.project_field(field.clone()))
                        }
                        other => {
                            let cell = Arc::new(Mutex::new(other));
                            Ok(RefTarget::CellProjection {
                                cell,
                                projections: vec![Projection::Field(field.clone())],
                            })
                        }
                    }
                }
            }
        }

        Expr::Deref { value, span } => {
            let ref_val = eval_expr(env, value)?;
            match ref_val {
                Value::Ref(target) | Value::RefMut(target) => Ok(target),
                _ => Err(runtime_err_eval(
                    "💥 Cannot dereference a non-reference value. 🎯",
                    *span,
                )),
            }
        }

        Expr::Index {
            object,
            index,
            span,
        } => {
            let idx_val = eval_expr(env, index)?;
            let idx_int = expect_int(&idx_val, *span)?;
            if idx_int < 0 {
                return Err(runtime_err_eval(
                    "💥 Negative array index is NOT it bestie! 🚧",
                    *span,
                ));
            }
            let base_target = eval_to_ref_target(env, object)?;
            Ok(base_target.project_index(idx_int as usize))
        }

        _ => {
            let val = eval_expr(env, expr)?;
            Ok(RefTarget::Cell(Arc::new(Mutex::new(val))))
        }
    }
}

/// Reads the current value of a reference target.
pub(crate) fn resolve_target_read(env: &Env, target: &RefTarget, span: Span) -> EvalResult {
    match target {
        RefTarget::Cell(cell) => Ok(cell.lock().unwrap().clone()),
        RefTarget::CellProjection { cell, projections } => {
            let guard = cell.lock().unwrap();
            navigate_projections_read(env, &guard, projections, span)
        }
        RefTarget::Place {
            scope_depth,
            root,
            projections,
        } => {
            let binding = env
                .get_binding_at_scope(*scope_depth, root)
                .ok_or_else(|| {
                    runtime_err_eval(&format!("💥 Variable '{root}' does not exist. 👻"), span)
                })?;
            navigate_projections_read(env, &binding.value, projections, span)
        }
    }
}

pub(crate) fn navigate_projections_read(
    env: &Env,
    base: &Value,
    projections: &[Projection],
    span: Span,
) -> EvalResult {
    let mut current = base.clone();
    for proj in projections {
        match proj {
            Projection::Field(field) => match current {
                Value::Struct { ref fields, .. } => {
                    current = fields.get(field).cloned().ok_or_else(|| {
                        runtime_err_eval(&format!("💥 No field '{field}' on this struct. 🔍"), span)
                    })?;
                }
                Value::Tuple(ref elems) => {
                    let idx = field.parse::<usize>().map_err(|_parse_err| {
                        runtime_err_eval(&format!("💥 Invalid tuple field '{field}'. 🔍"), span)
                    })?;
                    current = elems.get(idx).cloned().ok_or_else(|| {
                        runtime_err_eval("💥 Tuple field index out of bounds. 🚧", span)
                    })?;
                }
                Value::Ref(ref inner) | Value::RefMut(ref inner) => {
                    let derefed = resolve_target_read(env, inner, span)?;
                    match derefed {
                        Value::Struct { ref fields, .. } => {
                            current = fields.get(field).cloned().ok_or_else(|| {
                                runtime_err_eval(
                                    &format!("💥 No field '{field}' on this struct. 🔍"),
                                    span,
                                )
                            })?;
                        }
                        Value::Tuple(ref elems) => {
                            let idx = field.parse::<usize>().map_err(|_parse_err| {
                                runtime_err_eval(
                                    &format!("💥 Invalid tuple field '{field}'. 🔍"),
                                    span,
                                )
                            })?;
                            current = elems.get(idx).cloned().ok_or_else(|| {
                                runtime_err_eval("💥 Tuple field index out of bounds. 🚧", span)
                            })?;
                        }
                        _ => {
                            return Err(runtime_err_eval(
                                "💥 Can't access field on non-struct. 🔍",
                                span,
                            ));
                        }
                    }
                }
                _ => {
                    return Err(runtime_err_eval(
                        &format!("💥 Can't access field on {}. 🔍", current.type_name()),
                        span,
                    ));
                }
            },
            Projection::Index(idx) => match current {
                Value::Array(ref arr) => {
                    let next = {
                        let arr_ref = arr.lock().unwrap();
                        arr_ref.get(*idx).cloned().ok_or_else(|| {
                            runtime_err_eval("💥 Array index out of bounds. 🚧", span)
                        })?
                    };
                    current = next;
                }
                Value::Tuple(ref elems) => {
                    current = elems.get(*idx).cloned().ok_or_else(|| {
                        runtime_err_eval("💥 Tuple index out of bounds. 🚧", span)
                    })?;
                }
                _ => return Err(runtime_err_eval("💥 Cannot index non-array. 🚧", span)),
            },
            Projection::Deref => match current {
                Value::Ref(ref inner) | Value::RefMut(ref inner) => {
                    current = resolve_target_read(env, inner, span)?;
                }
                _ => {}
            },
        }
    }
    Ok(current)
}

/// Writes a new value into a reference target.
pub(crate) fn resolve_target_write(
    env: &mut Env,
    target: &RefTarget,
    new_val: Value,
    span: Span,
) -> Result<(), EvalError> {
    match target {
        RefTarget::Cell(cell) => {
            *cell.lock().unwrap() = new_val;
            Ok(())
        }
        RefTarget::CellProjection { cell, projections } => {
            let mut guard = cell.lock().unwrap();
            navigate_projections_write(env, &mut guard, projections, new_val, span)
        }
        RefTarget::Place {
            scope_depth,
            root,
            projections,
        } => {
            if projections.is_empty() {
                env.set_at_scope(*scope_depth, root, new_val, span)
                    .map_err(EvalError::from_errors)
            } else {
                let (is_const, is_mutable) = {
                    let binding =
                        env.get_binding_at_scope(*scope_depth, root)
                            .ok_or_else(|| {
                                runtime_err_eval(
                                    &format!("💥 Variable '{root}' doesn't exist. 👻"),
                                    span,
                                )
                            })?;
                    (binding.is_const, binding.is_mutable)
                };
                if is_const {
                    return Err(runtime_err_eval(
                        &format!(
                            "💥 '{root}' is og (constant). Can't change what's set in stone! 💎"
                        ),
                        span,
                    ));
                }
                if !is_mutable {
                    return Err(runtime_err_eval(
                        &format!("💥 '{root}' is fr (immutable) — can't reassign its fields. Commit to your choices! 🧊"),
                        span,
                    ));
                }
                let mut root_val = {
                    let binding = env.get_binding_at_scope_mut(*scope_depth, root).unwrap();
                    std::mem::replace(&mut binding.value, Value::Void)
                };
                let res =
                    navigate_projections_write(env, &mut root_val, projections, new_val, span);
                if let Some(binding) = env.get_binding_at_scope_mut(*scope_depth, root) {
                    binding.value = root_val;
                }
                res
            }
        }
    }
}

pub(crate) fn navigate_projections_write(
    env: &mut Env,
    target: &mut Value,
    projections: &[Projection],
    new_val: Value,
    span: Span,
) -> Result<(), EvalError> {
    if projections.is_empty() {
        *target = new_val;
        return Ok(());
    }
    let (head, rest) = projections.split_first().unwrap();
    match head {
        Projection::Field(field) => match target {
            Value::Struct { fields, .. } => {
                if rest.is_empty() {
                    fields.insert(field.clone(), new_val);
                    Ok(())
                } else {
                    let sub = fields.get_mut(field).ok_or_else(|| {
                        runtime_err_eval(&format!("💥 No field '{field}' on this struct. 🔍"), span)
                    })?;
                    navigate_projections_write(env, sub, rest, new_val, span)
                }
            }
            Value::Tuple(elems) => {
                let idx = field.parse::<usize>().map_err(|_parse_err| {
                    runtime_err_eval(&format!("💥 Invalid tuple field '{field}'. 🔍"), span)
                })?;
                if idx >= elems.len() {
                    return Err(runtime_err_eval(
                        "💥 Tuple field index out of bounds. 🚧",
                        span,
                    ));
                }
                if rest.is_empty() {
                    elems[idx] = new_val;
                    Ok(())
                } else {
                    navigate_projections_write(env, &mut elems[idx], rest, new_val, span)
                }
            }
            Value::RefMut(inner) => {
                let mut field_target = inner.clone().project_field(field.clone());
                for p in rest {
                    match p {
                        Projection::Field(f) => field_target = field_target.project_field(f.clone()),
                        Projection::Index(i) => field_target = field_target.project_index(*i),
                        Projection::Deref => field_target = field_target.project_deref(),
                    }
                }
                resolve_target_write(env, &field_target, new_val, span)
            }
            Value::Ref(_) => Err(runtime_err_eval(
                "💥 Cannot mutate field through an immutable reference (&). Commit to jk fling (&jk)! 🧊",
                span,
            )),
            _ => Err(runtime_err_eval(
                &format!("💥 Can't set field on {}. Not a struct! 🏗️", target.type_name()),
                span,
            )),
        },
        Projection::Index(idx) => match target {
            Value::Array(arr) => {
                let mut arr_ref = arr.lock().unwrap();
                if *idx >= arr_ref.len() {
                    return Err(runtime_err_eval("💥 Array index out of bounds. 🚧", span));
                }
                if rest.is_empty() {
                    arr_ref[*idx] = new_val;
                    Ok(())
                } else {
                    navigate_projections_write(env, &mut arr_ref[*idx], rest, new_val, span)
                }
            }
            Value::Tuple(elems) => {
                if *idx >= elems.len() {
                    return Err(runtime_err_eval("💥 Tuple index out of bounds. 🚧", span));
                }
                if rest.is_empty() {
                    elems[*idx] = new_val;
                    Ok(())
                } else {
                    navigate_projections_write(env, &mut elems[*idx], rest, new_val, span)
                }
            }
            _ => Err(runtime_err_eval("💥 Cannot index non-array. 🚧", span)),
        },
        Projection::Deref => match target {
            Value::RefMut(inner) => resolve_target_write(env, inner, new_val, span),
            Value::Ref(_) => Err(runtime_err_eval(
                "💥 Cannot mutate through an immutable reference (&). Commit to jk fling (&jk)! 🧊",
                span,
            )),
            _ => Err(runtime_err_eval(
                "💥 Cannot dereference a non-reference value. 🎯",
                span,
            )),
        },
    }
}

mod fast_int;

mod eval_stmt;
pub(crate) use eval_stmt::*;

mod eval_calls;
pub(crate) use eval_calls::*;

mod eval_ops;
pub(crate) use eval_ops::*;

mod eval_ext;
pub(crate) use eval_ext::*;

mod eval_modules;
pub(crate) use eval_modules::*;
pub use eval_modules::{call_function_in_env, load_module_into_env};
