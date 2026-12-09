//! Context-free `LibAFL` Nautilus grammar generator, subtree/splice mutators,
//! formatter idempotence check, and interpreter vs `wasm_codegen` differential
//! parity harness for HR-Lang (`fuzz_hr_pipeline`).

use std::{
    collections::BTreeSet,
    num::NonZeroUsize,
    sync::atomic::{AtomicU64, Ordering},
};

use hr_lang::{
    ast::{types::HrType, BinOp, Expr, FunctionDecl, Item, Pattern, Program, Stmt, UnaryOp},
    borrow_checker, consent,
    formatter::Formatter,
    interpreter::{self, value::Value},
    lexer, optimizer, parser, types, wasm_codegen,
};
use libafl::{
    corpus::{Corpus, InMemoryCorpus},
    events::SimpleEventManager,
    executors::{ExitKind, InProcessExecutor},
    feedback_or,
    feedbacks::{CrashFeedback, MaxMapFeedback, NautilusChunksMetadata, NautilusFeedback},
    fuzzer::{Evaluator, Fuzzer, StdFuzzer},
    generators::{Generator, NautilusContext, NautilusGenerator},
    inputs::NautilusInput,
    monitors::NopMonitor,
    mutators::{NautilusRandomMutator, NautilusRecursionMutator, NautilusSpliceMutator},
    schedulers::QueueScheduler,
    stages::StdMutationalStage,
    state::{HasCorpus, HasExecutions, HasSolutions, StdState},
    HasMetadata,
};
use libafl_bolts::{rands::StdRand, tuples::tuple_list};
use wasmparser::Validator;

pub use crate::hr_grammar_rules::build_hr_grammar_rules;
use crate::{
    count_covered_edges, eval_wasm_i32_export, global_target_lock, inprocess_fuzzer_lock,
    CoverageBuffer, FuzzRunStats, SoftwareEdgeRecorder,
};

pub const HR_GRAMMAR_TREE_DEPTH: usize = 64;
const INITIAL_NAUTILUS_SEEDS: usize = 16;
const WASM_DIFF_STEP_LIMIT: usize = 8_000;

static CHUNK_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempNautilusWorkDir {
    path: std::path::PathBuf,
}

impl TempNautilusWorkDir {
    fn create() -> Result<Self, libafl::Error> {
        let pid = std::process::id();
        let seq = CHUNK_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("hr_fuzz_nautilus_{pid}_{seq}"));
        std::fs::create_dir_all(&path).map_err(|err| {
            libafl::Error::illegal_state(format!(
                "failed to create Nautilus chunk directory {path:?}: {err}"
            ))
        })?;
        Ok(Self { path })
    }

    fn as_string(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }
}

impl Drop for TempNautilusWorkDir {
    fn drop(&mut self) {
        if self.path.exists() {
            if let Err(err) = std::fs::remove_dir_all(&self.path) {
                eprintln!(
                    "warning: failed to remove temporary Nautilus dir {:?}: {err}",
                    self.path
                );
            }
        }
    }
}

/// Builds the `LibAFL` [`NautilusContext`] for HR-Lang.
#[must_use]
pub fn build_hr_nautilus_context() -> NautilusContext {
    let owned = build_hr_grammar_rules();
    let borrowed: Vec<(&str, &[u8])> = owned
        .iter()
        .map(|(nt, rhs)| (nt.as_str(), rhs.as_slice()))
        .collect();
    NautilusContext::with_rules(HR_GRAMMAR_TREE_DEPTH, &borrowed)
        .expect("HR-Lang Nautilus grammar rules must be valid")
}

fn record_ast_type(ty: &HrType, cov: &mut SoftwareEdgeRecorder) {
    match ty {
        HrType::Int => cov.record_loc(0x3180),
        HrType::SizedInt(kind) => cov.record_bucket(
            0x3181,
            kind.bit_width() as usize + usize::from(kind.is_signed()),
        ),
        HrType::Float | HrType::Bool | HrType::Str | HrType::Char | HrType::Void => {
            cov.record_loc(0x318A)
        }
        HrType::Function(_, _) => cov.record_loc(0x318B),
        HrType::Generic(_, _) => cov.record_loc(0x318C),
        HrType::Ref(_, _) | HrType::RefMut(_, _) => cov.record_loc(0x318D),
        HrType::Option(_) | HrType::Result(_, _) => cov.record_loc(0x318E),
        _ => cov.record_loc(0x318F),
    }
}

fn record_ast_program(program: &Program, cov: &mut SoftwareEdgeRecorder) {
    cov.record_bucket(0x3100, program.items.len());
    for item in &program.items {
        match item {
            Item::Function(f) => {
                cov.record_loc(0x3110);
                if f.slob_limit.is_some() {
                    cov.record_loc(0x3111);
                }
                if !f.type_params.is_empty() {
                    cov.record_loc(0x3118);
                }
                for p in &f.params {
                    record_ast_type(&p.ty, cov);
                }
                if let Some(rt) = &f.return_type {
                    record_ast_type(rt, cov);
                }
                for stmt in &f.body {
                    record_ast_stmt(stmt, cov);
                }
            }
            Item::Struct(_) => cov.record_loc(0x3112),
            Item::Enum(_) => cov.record_loc(0x3113),
            Item::Trait(_) => cov.record_loc(0x3114),
            Item::Impl(imp) => {
                cov.record_loc(0x3115);
                for m in &imp.methods {
                    for s in &m.body {
                        record_ast_stmt(s, cov);
                    }
                }
            }
            Item::Stan(_) => cov.record_loc(0x3116),
            Item::Stmt(s) => {
                cov.record_loc(0x3117);
                record_ast_stmt(s, cov);
            }
            _ => cov.record_loc(0x311F),
        }
    }
}

fn record_ast_stmt(stmt: &Stmt, cov: &mut SoftwareEdgeRecorder) {
    match stmt {
        Stmt::VarDecl {
            is_mutable,
            ty,
            value,
            ..
        } => {
            cov.record_loc(if *is_mutable { 0x3201 } else { 0x3202 });
            if let Some(t) = ty {
                record_ast_type(t, cov);
            }
            record_ast_expr(value, cov);
        }
        Stmt::ConstDecl { value, .. } => {
            cov.record_loc(0x3203);
            record_ast_expr(value, cov);
        }
        Stmt::Assignment { target, value, .. } => {
            cov.record_loc(0x3204);
            record_ast_expr(target, cov);
            record_ast_expr(value, cov);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            cov.record_loc(0x3205);
            record_ast_expr(condition, cov);
            for s in then_body {
                record_ast_stmt(s, cov);
            }
            for (c, b) in else_if_clauses {
                cov.record_loc(0x3206);
                record_ast_expr(c, cov);
                for s in b {
                    record_ast_stmt(s, cov);
                }
            }
            if let Some(eb) = else_body {
                cov.record_loc(0x3207);
                for s in eb {
                    record_ast_stmt(s, cov);
                }
            }
        }
        Stmt::While {
            condition, body, ..
        } => {
            cov.record_loc(0x3208);
            record_ast_expr(condition, cov);
            for s in body {
                record_ast_stmt(s, cov);
            }
        }
        Stmt::For { iterable, body, .. } => {
            cov.record_loc(0x3209);
            record_ast_expr(iterable, cov);
            for s in body {
                record_ast_stmt(s, cov);
            }
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            cov.record_loc(0x320A);
            record_ast_expr(scrutinee, cov);
            for arm in arms {
                record_ast_pattern(&arm.pattern, cov);
                for s in &arm.body {
                    record_ast_stmt(s, cov);
                }
            }
        }
        Stmt::Return { value, .. } => {
            cov.record_loc(0x320B);
            if let Some(v) = value {
                record_ast_expr(v, cov);
            }
        }
        _ => cov.record_loc(0x320F),
    }
}

fn record_ast_pattern(pat: &Pattern, cov: &mut SoftwareEdgeRecorder) {
    match pat {
        Pattern::Literal(_) => cov.record_loc(0x3280),
        Pattern::Ident(_) => cov.record_loc(0x3281),
        Pattern::Variant { .. } => cov.record_loc(0x3282),
        Pattern::Tuple(_) => cov.record_loc(0x3283),
        Pattern::Wildcard => cov.record_loc(0x3284),
        Pattern::Some(inner) => {
            cov.record_loc(0x3285);
            record_ast_pattern(inner, cov);
        }
        Pattern::None => cov.record_loc(0x3286),
        Pattern::Ok(inner) => {
            cov.record_loc(0x3287);
            record_ast_pattern(inner, cov);
        }
        Pattern::Err(inner) => {
            cov.record_loc(0x3288);
            record_ast_pattern(inner, cov);
        }
        Pattern::Struct { .. } => cov.record_loc(0x3289),
    }
}

fn record_ast_expr(expr: &Expr, cov: &mut SoftwareEdgeRecorder) {
    match expr {
        Expr::IntLit { .. } => cov.record_loc(0x3301),
        Expr::BoolLit { .. } => cov.record_loc(0x3302),
        Expr::Ident { .. } => cov.record_loc(0x3303),
        Expr::TemplateLit { .. } | Expr::StringLit { .. } => cov.record_loc(0x3304),
        Expr::BinaryOp {
            left, op, right, ..
        } => {
            let op_code = match op {
                BinOp::Add => 0x3310,
                BinOp::Sub => 0x3311,
                BinOp::Mul => 0x3312,
                BinOp::Div => 0x3313,
                BinOp::Mod => 0x3314,
                BinOp::Pow => 0x3315,
                BinOp::Concat => 0x3316,
                BinOp::Eq => 0x3317,
                BinOp::Ne => 0x3318,
                BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => 0x3319,
                BinOp::And | BinOp::Or => 0x331A,
                BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => 0x331B,
            };
            cov.record_loc(op_code);
            record_ast_expr(left, cov);
            record_ast_expr(right, cov);
        }
        Expr::UnaryOp { op, operand, .. } => {
            let u_code = match op {
                UnaryOp::Neg => 0x3320,
                UnaryOp::Not => 0x3321,
                UnaryOp::BitNot => 0x3322,
            };
            cov.record_loc(u_code);
            record_ast_expr(operand, cov);
        }
        Expr::Call { callee, args, .. } => {
            cov.record_loc(0x3323);
            record_ast_expr(callee, cov);
            for a in args {
                record_ast_expr(a, cov);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            cov.record_loc(0x3324);
            record_ast_expr(receiver, cov);
            for a in args {
                record_ast_expr(a, cov);
            }
        }
        Expr::StructLit { fields, .. } => {
            cov.record_loc(0x3325);
            for (_, f) in fields {
                record_ast_expr(f, cov);
            }
        }
        Expr::FieldAccess { object, .. } => {
            cov.record_loc(0x3326);
            record_ast_expr(object, cov);
        }
        Expr::Ref { value, .. } => {
            cov.record_loc(0x3327);
            record_ast_expr(value, cov);
        }
        Expr::RefMut { value, .. } => {
            cov.record_loc(0x3328);
            record_ast_expr(value, cov);
        }
        Expr::Deref { value, .. } | Expr::Length { value, .. } => {
            cov.record_loc(0x3329);
            record_ast_expr(value, cov);
        }
        Expr::Some { value, .. } | Expr::Ok { value, .. } | Expr::Err { value, .. } => {
            cov.record_loc(0x332A);
            record_ast_expr(value, cov);
        }
        Expr::None { .. } => cov.record_loc(0x332B),
        Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
            cov.record_loc(0x332C);
            record_ast_expr(start, cov);
            record_ast_expr(end, cov);
        }
        Expr::Closure { body, .. } => {
            cov.record_loc(0x332D);
            record_ast_expr(body, cov);
        }
        Expr::Cast {
            value, target_type, ..
        } => {
            cov.record_loc(0x332E);
            record_ast_type(target_type, cov);
            record_ast_expr(value, cov);
        }
        _ => cov.record_loc(0x332F),
    }
}

/// Checks whether a validated `Program` lies in the pure `wasm32` `i32` subset where
/// `interpreter` (`i64`) and `wasm_codegen` (`i32`) have identical semantics.
pub fn is_pure_wasm_diff_program(program: &Program) -> bool {
    let mut has_top_return = false;
    for item in &program.items {
        match item {
            Item::Struct(s) => {
                if !s.type_params.is_empty() || !s.fields.iter().all(|f| f.ty == HrType::Int) {
                    return false;
                }
            }
            Item::Function(f) => {
                if !is_pure_wasm_function(f) {
                    return false;
                }
            }
            Item::Stmt(Stmt::ConstDecl { ty, value, .. }) => {
                if *ty != HrType::Int || !is_pure_wasm_expr(value) {
                    return false;
                }
            }
            Item::Stmt(Stmt::Return {
                value: Some(expr), ..
            }) => {
                if !is_pure_wasm_expr(expr) {
                    return false;
                }
                has_top_return = true;
            }
            _ => return false,
        }
    }
    has_top_return
}

fn is_pure_wasm_function(func: &FunctionDecl) -> bool {
    if func.slob_limit.is_some()
        || !func.type_params.is_empty()
        || !func.lifetime_params.is_empty()
        || func.return_type != Some(HrType::Int)
    {
        return false;
    }
    let mut declared = BTreeSet::new();
    for p in &func.params {
        if p.ty != HrType::Int || !declared.insert(p.name.clone()) {
            return false;
        }
    }
    are_pure_wasm_stmts(&func.body, &mut declared)
}

fn are_pure_wasm_stmts(stmts: &[Stmt], declared: &mut BTreeSet<String>) -> bool {
    for stmt in stmts {
        match stmt {
            Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
                if !declared.insert(name.clone()) || !is_pure_wasm_expr(value) {
                    return false;
                }
            }
            Stmt::Assignment { target, value, .. } => {
                if !matches!(target.as_ref(), Expr::Ident { .. }) || !is_pure_wasm_expr(value) {
                    return false;
                }
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                if !is_pure_wasm_expr(condition) || !are_pure_wasm_stmts(then_body, declared) {
                    return false;
                }
                for (c, b) in else_if_clauses {
                    if !is_pure_wasm_expr(c) || !are_pure_wasm_stmts(b, declared) {
                        return false;
                    }
                }
                if let Some(eb) = else_body {
                    if !are_pure_wasm_stmts(eb, declared) {
                        return false;
                    }
                }
            }
            Stmt::While {
                condition, body, ..
            } => {
                if !is_pure_wasm_expr(condition) || !are_pure_wasm_stmts(body, declared) {
                    return false;
                }
            }
            Stmt::For {
                variable,
                iterable,
                body,
                ..
            } => {
                if !declared.insert(variable.clone()) {
                    return false;
                }
                let ok_range = match iterable {
                    Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
                        is_pure_wasm_expr(start) && is_pure_wasm_expr(end)
                    }
                    _ => false,
                };
                if !ok_range || !are_pure_wasm_stmts(body, declared) {
                    return false;
                }
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                if !is_pure_wasm_expr(scrutinee) {
                    return false;
                }
                for arm in arms {
                    if !register_pattern_locals(&arm.pattern, declared)
                        || !are_pure_wasm_stmts(&arm.body, declared)
                    {
                        return false;
                    }
                }
            }
            Stmt::Return {
                value: Some(expr), ..
            }
            | Stmt::ExprStmt { expr, .. } => {
                if !is_pure_wasm_expr(expr) {
                    return false;
                }
            }
            Stmt::Break { value: None, .. } | Stmt::Continue { .. } => {}
            _ => return false,
        }
    }
    true
}

fn register_pattern_locals(pat: &Pattern, declared: &mut BTreeSet<String>) -> bool {
    match pat {
        Pattern::Wildcard | Pattern::None => true,
        Pattern::Literal(e) => matches!(e, Expr::IntLit { .. } | Expr::BoolLit { .. }),
        Pattern::Ident(name) => {
            declared.insert(name.clone());
            true
        }
        Pattern::Some(inner) | Pattern::Ok(inner) | Pattern::Err(inner) => {
            register_pattern_locals(inner, declared)
        }
        Pattern::Struct { fields, .. } => fields
            .iter()
            .all(|(_, sub)| register_pattern_locals(sub, declared)),
        Pattern::Variant { .. } | Pattern::Tuple(_) => false,
    }
}

fn is_pure_wasm_expr(expr: &Expr) -> bool {
    match expr {
        Expr::IntLit { value, .. } => (-4096..=4096).contains(value),
        Expr::BoolLit { .. } | Expr::Ident { .. } | Expr::None { .. } => true,
        Expr::UnaryOp { operand, .. }
        | Expr::Some { value: operand, .. }
        | Expr::Ok { value: operand, .. }
        | Expr::Err { value: operand, .. }
        | Expr::FieldAccess {
            object: operand, ..
        } => is_pure_wasm_expr(operand),
        Expr::StructLit { fields, .. } => fields.iter().all(|(_, e)| is_pure_wasm_expr(e)),
        Expr::Call { callee, args, .. } => {
            matches!(callee.as_ref(), Expr::Ident { name, .. } if name != "67" && name != "1337")
                && args.iter().all(is_pure_wasm_expr)
        }
        Expr::BinaryOp {
            left, op, right, ..
        } => match op {
            BinOp::Concat => false,
            BinOp::Pow => {
                is_pure_wasm_expr(left)
                    && matches!(right.as_ref(), Expr::IntLit { value, .. } if (0..=6).contains(value))
            }
            _ => is_pure_wasm_expr(left) && is_pure_wasm_expr(right),
        },
        _ => false,
    }
}

fn verify_formatter_idempotence(
    source: &str,
    program: &Program,
    cov: &mut SoftwareEdgeRecorder,
) -> bool {
    let fmt1 = Formatter::new(source).format(program);
    let Ok(tokens2) = lexer::tokenize(&fmt1) else {
        return false;
    };
    let Ok(reparsed) = parser::parse(tokens2) else {
        return false;
    };
    let fmt2 = Formatter::new(&fmt1).format(&reparsed);
    cov.record_loc(0x3401);
    fmt1 == fmt2
}

/// Executes one HR-Lang input across the full compiler pipeline, formatter idempotence
/// oracle, and interpreter vs `wasm_codegen` differential parity oracle.
pub fn drive_hr_pipeline_bytes(
    raw: &[u8],
    cov: &mut SoftwareEdgeRecorder,
    diff_checks: &mut usize,
) -> ExitKind {
    let Ok(src) = core::str::from_utf8(raw) else {
        cov.record_loc(0x3001);
        return ExitKind::Ok;
    };
    let tokens = match lexer::tokenize(src) {
        Ok(toks) => {
            cov.record_loc(0x3010);
            cov.record_bucket(0x3020, toks.len().min(64));
            toks
        }
        Err(errs) => {
            cov.record_bucket(0x3030, errs.len());
            return ExitKind::Ok;
        }
    };
    let program = match parser::parse(tokens) {
        Ok(prog) => {
            cov.record_loc(0x3040);
            prog
        }
        Err(errs) => {
            cov.record_bucket(0x3050, errs.len());
            return ExitKind::Ok;
        }
    };
    record_ast_program(&program, cov);

    if !verify_formatter_idempotence(src, &program, cov) {
        if std::env::var_os("HR_FUZZ_TRACE").is_some() {
            eprintln!("FMT_IDEMPOTENCE_FAIL:\n{src}\n---");
        }
        return ExitKind::Crash;
    }

    let types_ok = match types::check(&program) {
        Ok(()) => {
            cov.record_loc(0x3501);
            true
        }
        Err(errs) => {
            cov.record_loc(0x3502);
            cov.record_bucket(0x3510, errs.len());
            false
        }
    };

    let consent_ok = match consent::check_consent(&program) {
        Ok(()) => {
            cov.record_loc(0x3503);
            true
        }
        Err(errs) => {
            cov.record_loc(0x3504);
            cov.record_bucket(0x3520, errs.len());
            false
        }
    };

    let borrow_ok = match borrow_checker::check_program(&program) {
        Ok(()) => {
            cov.record_loc(0x3505);
            true
        }
        Err(errs) => {
            cov.record_loc(0x3506);
            cov.record_bucket(0x3530, errs.len());
            false
        }
    };

    let mut opt_program = program.clone();
    optimizer::optimize(&mut opt_program);
    record_ast_program(&opt_program, cov);

    if types_ok && consent_ok && borrow_ok {
        if is_pure_wasm_diff_program(&opt_program) {
            return check_interp_vs_wasm_parity(&opt_program, cov, diff_checks);
        }
        // Exercise `wasm_codegen` on non-pure well-typed programs too (sized ints, closures,
        // generics, traits, `vibe_check`); whenever codegen emits bytes, they MUST pass `wasmparser`.
        match wasm_codegen::compile_program_to_wasm(&opt_program) {
            Ok(wasm_bytes) => {
                let mut validator = Validator::new_with_features(wasmparser::WasmFeatures::all());
                if let Err(err) = validator.validate_all(&wasm_bytes) {
                    eprintln!("wasmparser validation failed on non-pure compiled module: {err}");
                    return ExitKind::Crash;
                }
                cov.record_loc(0x3610);
                cov.record_bucket(0x3618, wasm_bytes.len().min(512));
            }
            Err(err) => {
                cov.record_bucket(0x3620, err.len() & 0x1F);
            }
        }
    }
    ExitKind::Ok
}

fn check_interp_vs_wasm_parity(
    opt_program: &Program,
    cov: &mut SoftwareEdgeRecorder,
    diff_checks: &mut usize,
) -> ExitKind {
    let wasm = match wasm_codegen::compile_program_to_wasm(opt_program) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("wasm_codegen failed on pure diff program: {err:?}");
            return ExitKind::Crash;
        }
    };
    let mut validator = Validator::new_with_features(wasmparser::WasmFeatures::all());
    if let Err(err) = validator.validate_all(&wasm) {
        eprintln!("wasmparser validation failed on compiled module: {err}");
        return ExitKind::Crash;
    }
    cov.record_loc(0x3601);

    let interp_res = {
        let _guard = global_target_lock()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        hr_lang::stdlib::rust_bridge::clear_simulated_memory();
        interpreter::interpret(opt_program)
    };
    let wasm_res = eval_wasm_i32_export(&wasm, "_start", WASM_DIFF_STEP_LIMIT);

    if let (Ok(Value::Int(interp_val)), Ok(wasm_out)) = (interp_res, wasm_res) {
        if !wasm_out.i32_overflowed {
            match i32::try_from(interp_val) {
                Ok(interp_i32) => {
                    *diff_checks += 1;
                    cov.record_loc(0x3602);
                    if interp_i32 != wasm_out.return_value {
                        if std::env::var_os("HR_FUZZ_TRACE").is_some() {
                            eprintln!(
                                "DIFF_FAIL: interp={interp_i32} wasm={}\n{:?}\n---",
                                wasm_out.return_value, opt_program
                            );
                        }
                        return ExitKind::Crash;
                    }
                }
                Err(overflow_err) => {
                    cov.record_bucket(0x3603, overflow_err.to_string().len());
                }
            }
        }
    }
    ExitKind::Ok
}

/// Runs Harness 1 (`fuzz_hr_pipeline`) in-process using `LibAFL` Nautilus grammar
/// generation and tree/splice mutations.
pub fn run_hr_pipeline_fuzzer(
    iterations: usize,
    rng_seed: u64,
) -> Result<FuzzRunStats, libafl::Error> {
    let _fuzzer_guard = inprocess_fuzzer_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let temp_dir = TempNautilusWorkDir::create()?;
    let context = build_hr_nautilus_context();
    let cov_buf = CoverageBuffer::new();
    let observer = unsafe { cov_buf.make_observer("edges") };
    let mut feedback = feedback_or!(
        MaxMapFeedback::new(&observer),
        NautilusFeedback::new(&context)
    );
    let mut objective = CrashFeedback::new();

    let mut state = StdState::new(
        StdRand::with_seed(rng_seed),
        InMemoryCorpus::<NautilusInput>::new(),
        InMemoryCorpus::<NautilusInput>::new(),
        &mut feedback,
        &mut objective,
    )?;
    state.add_metadata(NautilusChunksMetadata::new(temp_dir.as_string()));

    let mut mgr = SimpleEventManager::new(NopMonitor::new());
    let mut fuzzer = StdFuzzer::new(QueueScheduler::new(), feedback, objective);
    let mut unparsed_buf: Vec<u8> = Vec::with_capacity(1024);
    let mut diff_checks: usize = 0;

    let mut harness = |input: &NautilusInput| {
        unparsed_buf.clear();
        input.unparse(&context, &mut unparsed_buf);
        let mut recorder = cov_buf.recorder();
        drive_hr_pipeline_bytes(&unparsed_buf, &mut recorder, &mut diff_checks)
    };
    let mut executor = InProcessExecutor::builder()
        .crashdump(false)
        .harness(&mut harness)
        .observers(tuple_list!(observer))
        .fuzzer(&mut fuzzer)
        .state(&mut state)
        .event_mgr(&mut mgr)
        .build()?;

    let mut generator = NautilusGenerator::new(&context);
    for _ in 0..INITIAL_NAUTILUS_SEEDS {
        let seed_input = generator.generate(&mut state)?;
        fuzzer.add_input(&mut state, &mut executor, &mut mgr, seed_input)?;
    }
    let seed_count = state.corpus().count();

    let max_stage_iters = NonZeroUsize::new(4).expect("non-zero stage iters");
    let mut stages = tuple_list!(
        StdMutationalStage::with_max_iterations(
            NautilusRandomMutator::new(&context),
            max_stage_iters,
        ),
        StdMutationalStage::with_max_iterations(
            NautilusRecursionMutator::new(&context),
            max_stage_iters,
        ),
        StdMutationalStage::with_max_iterations(
            NautilusSpliceMutator::new(&context),
            max_stage_iters,
        ),
    );
    for _ in 0..iterations {
        fuzzer.fuzz_one(&mut stages, &mut executor, &mut state, &mut mgr)?;
    }

    Ok(FuzzRunStats {
        seed_count,
        rounds: iterations,
        executions: *state.executions(),
        corpus_size: state.corpus().count(),
        covered_edges: count_covered_edges(&state),
        objectives: state.solutions().count(),
        differential_checks: diff_checks,
    })
}

#[cfg(test)]
mod tests {
    use hr_lang::lexer::token;

    use super::*;

    #[test]
    fn test_nautilus_hr_grammar_covers_canonical_ops_and_modern_constructs() {
        let context = build_hr_nautilus_context();
        let mut generator = NautilusGenerator::new(&context);
        let mut fb = libafl::feedbacks::ConstFeedback::new(false);
        let mut obj = libafl::feedbacks::ConstFeedback::new(false);
        let mut state = StdState::new(
            StdRand::with_seed(0x4852_2026),
            InMemoryCorpus::<NautilusInput>::new(),
            InMemoryCorpus::<NautilusInput>::new(),
            &mut fb,
            &mut obj,
        )
        .expect("StdState must initialize");

        let mut saw_canonical_eq = false;
        let mut saw_canonical_neq = false;
        let mut saw_sized_ints = false;
        let mut saw_closures_generics = false;
        let mut saw_vibe_check = false;
        let mut saw_aura_lock_in = false;
        let mut saw_slob_concat = false;
        let mut saw_adversarial = false;
        let mut buf = Vec::new();
        for _ in 0..320 {
            buf.clear();
            let inp = generator.generate(&mut state).expect("grammar generate");
            inp.unparse(&context, &mut buf);
            let txt = String::from_utf8(buf.clone()).expect("grammar emits valid UTF-8");
            if txt.contains(token::LIT_EQUAL) {
                saw_canonical_eq = true;
            }
            if txt.contains(token::LIT_NOT_EQUAL) {
                saw_canonical_neq = true;
            }
            if txt.contains("u8 ") && txt.contains("i32 ") && txt.contains("usize ") {
                saw_sized_ints = true;
            }
            if txt.contains("Boxed[T]") && txt.contains(token::LIT_CLOSURE_OPEN) {
                saw_closures_generics = true;
            }
            if txt.contains(token::KW_VIBE_CHECK) {
                saw_vibe_check = true;
            }
            if txt.contains("aura Measurable") && txt.contains("lock_in Counter's Measurable") {
                saw_aura_lock_in = true;
            }
            if txt.contains("slob(") && txt.contains("o_o") {
                saw_slob_concat = true;
            }
            if txt.contains("bad_") || txt.contains("SpyAspect") || txt.contains("broken") {
                saw_adversarial = true;
            }
        }
        assert!(
            saw_canonical_eq && saw_canonical_neq,
            "grammar must exercise canonical =_= and !_= operators"
        );
        assert!(
            saw_sized_ints,
            "grammar must exercise sized integers (u8/i32/usize)"
        );
        assert!(
            saw_closures_generics,
            "grammar must exercise closures and generic structs/functions"
        );
        assert!(saw_vibe_check, "grammar must exercise vibe_check");
        assert!(saw_aura_lock_in, "grammar must exercise aura and lock_in");
        assert!(saw_slob_concat, "grammar must exercise slob(N) and o_o");
        assert!(saw_adversarial, "grammar must exercise ill-typed programs");
    }

    #[test]
    fn test_libafl_hr_pipeline_grammar_and_differential_320_iters() {
        let stats = run_hr_pipeline_fuzzer(320, 0xC00C_F022)
            .expect("fuzz_hr_pipeline LibAFL Nautilus fuzzer must succeed");
        assert!(
            stats.corpus_size > stats.seed_count,
            "expected HR-Lang corpus growth above {} initial corpus entries, got {}",
            stats.seed_count,
            stats.corpus_size
        );
        assert!(stats.covered_edges > 0, "expected non-zero covered edges");
        assert!(
            stats.differential_checks > 0,
            "expected interpreter vs wasm_codegen differential checks to execute"
        );
        assert_eq!(stats.objectives, 0, "expected zero pipeline/parity crashes");
    }
}
