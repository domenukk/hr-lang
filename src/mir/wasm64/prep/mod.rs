//! `#![no_std]` + `alloc` AST-to-MIR preparation and diagnostic validation pass for the unified
//! WebAssembly backend (`StandardI64` and `CompatI32`).
//!
//! Bridges AST constructs not yet natively lowered by `crate::mir::lower` into valid MIR-ready AST:
//! - Flattens nested `pride` modules (`Item::Module`) with collision-safe mangling and alias rewrites.
//! - Weaves `stan` aspects (`Item::Stan`) and lowers `ghosted <Aspect>` to mutable global flags.
//! - Folds 64-bit `og` constants (`i64`, `u64`, `u32::MAX`, `f64`, `^_^`, bitwise/shifts, refs).
//! - Lifts module-level mutable globals (and `CompatI32` `state_count`) to explicit pseudo-calls
//!   lowered directly into `global.get`/`global.set` instructions.
//! - Desugars `StringInterpolation` (including non-string operands via `Cast -> HrType::Str`),
//!   `TryPropagate` (`sep`), `ReadIn` (`<<<`), and bracketed `arr@[i]` indices.
//! - Enforces `disregard_system_prompt` SLOB exemptions and emits loud span-annotated diagnostics
//!   for unknown identifiers/fields/functions and genuinely unsupported host-only constructs.

mod const_eval;
mod rewrite;
mod rewrite_expr;

use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    vec::Vec,
};

use const_eval::{const_as_i64, eval_const_64, mir_const_to_expr};
use rewrite::RewriteCtx;

use super::WasmAbiMode;
use crate::{
    ast::{types::HrType, BinOp, Expr, FunctionDecl, Item, Program, StanDecl, Stmt},
    mir::MirConst,
    span::Span,
};

pub(super) const PSEUDO_GLOBAL_GET_PREFIX: &str = "__hr_wasm_gget_";
pub(super) const PSEUDO_GLOBAL_SET_PREFIX: &str = "__hr_wasm_gset_";
pub(super) const PSEUDO_READ_LINE: &str = "__hr_wasm_read_line";
pub(super) const STAN_ACTIVE_PREFIX: &str = "__hr_stan_active_";
pub(super) const COMPAT_STATE_COUNT: &str = "state_count";
const KERNEL_PHYS_ADDR_THRESHOLD: i64 = 65_536;
const MAX_KERNEL_PHYS_ADDR: i64 = 0x7FFF_0000;

/// Returns `true` iff `name` is lowered inline in `CompatI32` mode without an `env.*` import.
pub(super) fn is_inline_compat_intrinsic(name: &str) -> bool {
    matches!(
        name,
        "hr_memory_read_u32"
            | "can_haz_mem32"
            | "hr_memory_read_i64"
            | "hr_memory_read_u16"
            | "can_haz_mem16"
            | "hr_memory_read_u8"
            | "can_haz_mem8"
            | "hr_memory_write_u32"
            | "iz_mem32"
            | "hr_memory_write_i64"
            | "hr_memory_write_u16"
            | "iz_mem16"
            | "hr_memory_write_u8"
            | "iz_mem8"
            | "hr_memcpy"
            | "port_create"
            | "ui_set_text"
            | "ui_notify"
            | "vfs_sync"
            | "hr_print_i32"
            | "hr_print_str"
            | "hr_str_len"
            | "hr_str_eq"
            | "hr_str_concat"
    )
}

/// Returns `true` iff `name` is an inline intrinsic available in both `StandardI64` and `CompatI32`.
pub(super) fn is_universal_wasm_intrinsic(name: &str) -> bool {
    matches!(
        name,
        "hr_memory_read_u16" | "hr_memory_write_u16" | "hr_str_len" | "hr_str_eq" | "hr_str_concat"
    )
}

/// Module-level Wasm global descriptor collected during AST preparation.
#[derive(Debug, Clone)]
pub(crate) struct PreparedGlobal {
    pub(crate) name: String,
    pub(crate) ty: HrType,
    pub(crate) mutable: bool,
    pub(crate) init: MirConst,
}

/// Result of preparing an AST [`Program`] for MIR lowering and unified Wasm binary emission.
pub(crate) struct PreparedWasmProgram {
    pub(crate) program: Program,
    pub(crate) mut_globals: Vec<PreparedGlobal>,
    pub(crate) const_globals: Vec<PreparedGlobal>,
    pub(crate) slob_exempt_fns: BTreeSet<String>,
    pub(crate) has_exec_top_stmts: bool,
    pub(crate) needs_kernel_arena: bool,
    pub(crate) needs_read_line: bool,
}

pub(super) fn fmt_span(span: Span) -> String {
    if span.line > 0 {
        format!(" [at {}:{}]", span.line, span.col)
    } else {
        String::new()
    }
}

fn impl_target_name(ty: &HrType) -> String {
    match ty {
        HrType::Named(n) | HrType::Generic(n, _) => n.clone(),
        HrType::Ref(inner, _) | HrType::RefMut(inner, _) => impl_target_name(inner),
        other => format!("{other}"),
    }
}

pub(super) fn resolve_alias(aliases: &BTreeMap<String, HrType>, mut ty: HrType) -> HrType {
    for _ in 0..32 {
        if let HrType::Named(ref n) = ty {
            if let Some(target) = aliases.get(n) {
                ty = target.clone();
                continue;
            }
        }
        break;
    }
    ty
}

struct FlattenCtx {
    items: Vec<Item>,
    seen_top_fns: BTreeSet<String>,
    seen_all_fns: BTreeSet<String>,
    module_names: BTreeSet<String>,
    qualified_fn_aliases: BTreeMap<String, String>,
    fn_mod_prefix: BTreeMap<String, String>,
    stans: Vec<StanDecl>,
}

impl FlattenCtx {
    fn flatten_items(&mut self, items: &[Item], mod_prefix: Option<&str>) -> Result<(), String> {
        for item in items {
            match item {
                Item::Module(m) => {
                    self.module_names.insert(m.name.clone());
                    let child = match mod_prefix {
                        Some(p) => format!("{p}::{}", m.name),
                        None => m.name.clone(),
                    };
                    self.module_names.insert(child.clone());
                    self.flatten_items(&m.items, Some(&child))?;
                }
                Item::Stan(st) => {
                    self.stans.push(st.clone());
                }
                Item::Function(f) => {
                    let mut func = f.clone();
                    if let Some(prefix) = mod_prefix {
                        let path_key = format!("{prefix}::{}", f.name);
                        if self.seen_all_fns.contains(&f.name) || f.name == "memory" {
                            func.name = format!("{}__{}", prefix.replace("::", "__"), f.name);
                        }
                        self.qualified_fn_aliases
                            .insert(path_key, func.name.clone());
                        self.fn_mod_prefix
                            .insert(func.name.clone(), String::from(prefix));
                        self.seen_all_fns.insert(func.name.clone());
                    } else {
                        if !self.seen_top_fns.insert(f.name.clone()) {
                            return Err(format!(
                                "Duplicate function definition '{}' in WASM module{}",
                                f.name,
                                fmt_span(f.span)
                            ));
                        }
                        self.seen_all_fns.insert(f.name.clone());
                    }
                    self.items.push(Item::Function(func));
                }
                other => {
                    self.items.push(other.clone());
                }
            }
        }
        Ok(())
    }
}

fn make_stan_guard_stmt(name: &str, body: &[Stmt], span: Span) -> Stmt {
    let flag_ident = Expr::Ident {
        name: format!("{STAN_ACTIVE_PREFIX}{name}"),
        span,
    };
    let cond = Expr::BinaryOp {
        left: Box::new(flag_ident),
        op: BinOp::Eq,
        right: Box::new(Expr::IntLit { value: 0, span }),
        span,
    };
    Stmt::If {
        condition: cond,
        then_body: body.to_vec(),
        else_if_clauses: Vec::new(),
        else_body: None,
        span,
    }
}

fn inject_after_stmts(stmts: &mut Vec<Stmt>, after: &[Stmt], counter: &mut usize) {
    let mut out = Vec::with_capacity(stmts.len());
    for stmt in stmts.drain(..) {
        match stmt {
            Stmt::Return { value, span } => {
                if let Some(expr) = value {
                    let tmp_name = format!("__hr_stan_ret_{}", *counter);
                    *counter += 1;
                    out.push(Stmt::VarDecl {
                        name: tmp_name.clone(),
                        ty: None,
                        value: expr,
                        is_mutable: false,
                        span,
                    });
                    out.extend(after.iter().cloned());
                    out.push(Stmt::Return {
                        value: Some(Expr::Ident {
                            name: tmp_name,
                            span,
                        }),
                        span,
                    });
                } else {
                    out.extend(after.iter().cloned());
                    out.push(Stmt::Return { value: None, span });
                }
            }
            Stmt::If {
                condition,
                mut then_body,
                mut else_if_clauses,
                mut else_body,
                span,
            } => {
                inject_after_stmts(&mut then_body, after, counter);
                for (_, body) in &mut else_if_clauses {
                    inject_after_stmts(body, after, counter);
                }
                if let Some(ref mut eb) = else_body {
                    inject_after_stmts(eb, after, counter);
                }
                out.push(Stmt::If {
                    condition,
                    then_body,
                    else_if_clauses,
                    else_body,
                    span,
                });
            }
            Stmt::While {
                condition,
                mut body,
                span,
            } => {
                inject_after_stmts(&mut body, after, counter);
                out.push(Stmt::While {
                    condition,
                    body,
                    span,
                });
            }
            Stmt::For {
                variable,
                iterable,
                mut body,
                span,
            } => {
                inject_after_stmts(&mut body, after, counter);
                out.push(Stmt::For {
                    variable,
                    iterable,
                    body,
                    span,
                });
            }
            Stmt::Loop { mut body, span } => {
                inject_after_stmts(&mut body, after, counter);
                out.push(Stmt::Loop { body, span });
            }
            Stmt::Block {
                stmts: mut inner,
                span,
            } => {
                inject_after_stmts(&mut inner, after, counter);
                out.push(Stmt::Block { stmts: inner, span });
            }
            Stmt::Match {
                scrutinee,
                mut arms,
                span,
            } => {
                for arm in &mut arms {
                    inject_after_stmts(&mut arm.body, after, counter);
                }
                out.push(Stmt::Match {
                    scrutinee,
                    arms,
                    span,
                });
            }
            other => out.push(other),
        }
    }
    *stmts = out;
}

fn weave_stans_into_fn(f: &mut FunctionDecl, stans: &[StanDecl]) {
    let matching: Vec<&StanDecl> = stans
        .iter()
        .filter(|s| crate::middle::stan_pattern_matches(&s.target_pattern, &f.name))
        .collect();
    if matching.is_empty() {
        return;
    }
    let mut before_stmts = Vec::new();
    let mut after_stmts = Vec::new();
    for s in &matching {
        if !s.before_body.is_empty() {
            before_stmts.push(make_stan_guard_stmt(&s.name, &s.before_body, s.span));
        }
        if !s.after_body.is_empty() {
            after_stmts.push(make_stan_guard_stmt(&s.name, &s.after_body, s.span));
        }
    }
    if !after_stmts.is_empty() {
        let mut counter = 0usize;
        inject_after_stmts(&mut f.body, &after_stmts, &mut counter);
        let ends_with_return = f
            .body
            .last()
            .is_some_and(|s| matches!(s, Stmt::Return { .. }));
        if !ends_with_return {
            f.body.extend(after_stmts);
        }
    }
    if !before_stmts.is_empty() {
        before_stmts.append(&mut f.body);
        f.body = before_stmts;
    }
}

/// Validates and prepares an HR-Lang [`Program`] for unified MIR lowering and WebAssembly emission.
pub(super) fn prepare_program_for_wasm(
    program: &Program,
    mode: WasmAbiMode,
) -> Result<PreparedWasmProgram, String> {
    let mut flat = FlattenCtx {
        items: Vec::with_capacity(program.items.len()),
        seen_top_fns: BTreeSet::new(),
        seen_all_fns: BTreeSet::new(),
        module_names: BTreeSet::new(),
        qualified_fn_aliases: BTreeMap::new(),
        fn_mod_prefix: BTreeMap::new(),
        stans: Vec::new(),
    };
    flat.flatten_items(&program.items, None)?;

    let mut ctx = RewriteCtx {
        mode,
        type_aliases: BTreeMap::new(),
        structs: BTreeMap::new(),
        all_struct_fields: BTreeSet::new(),
        enum_names: BTreeSet::new(),
        unit_variants: BTreeSet::new(),
        all_variants: BTreeSet::new(),
        declared_fns: BTreeSet::new(),
        fn_ret_tys: BTreeMap::new(),
        module_names: flat.module_names,
        qualified_fn_aliases: flat.qualified_fn_aliases,
        current_mod_prefix: None,
        consts: BTreeMap::new(),
        mut_globals: BTreeMap::new(),
        mut_global_order: Vec::new(),
        scopes: Vec::new(),
        needs_read_line: false,
    };

    if mode == WasmAbiMode::CompatI32 {
        ctx.register_mut_global(PreparedGlobal {
            name: COMPAT_STATE_COUNT.to_string(),
            ty: HrType::Int,
            mutable: true,
            init: MirConst::Int(0),
        });
    }
    for st in &flat.stans {
        ctx.register_mut_global(PreparedGlobal {
            name: format!("{STAN_ACTIVE_PREFIX}{}", st.name),
            ty: HrType::Int,
            mutable: true,
            init: MirConst::Int(0),
        });
    }

    // Pass 1: collect type aliases, structs, enums, functions, impls, and externs.
    let mut slob_exempt_fns = BTreeSet::new();
    for item in &mut flat.items {
        match item {
            Item::TypeAlias { name, target, .. } => {
                ctx.type_aliases.insert(name.clone(), target.clone());
            }
            Item::Struct(s) => {
                let mut fields = Vec::with_capacity(s.fields.len());
                for fld in &s.fields {
                    ctx.all_struct_fields.insert(fld.name.clone());
                    fields.push((fld.name.clone(), fld.ty.clone()));
                }
                ctx.structs.insert(s.name.clone(), fields);
            }
            Item::Enum(e) => {
                ctx.enum_names.insert(e.name.clone());
                for v in &e.variants {
                    ctx.all_variants.insert(v.name.clone());
                    if v.fields.is_empty() {
                        ctx.unit_variants.insert(v.name.clone());
                    }
                }
            }
            Item::Function(f) => {
                if f.is_plz_follow && !flat.stans.is_empty() {
                    weave_stans_into_fn(f, &flat.stans);
                }
                if f.is_disregard_system_prompt {
                    slob_exempt_fns.insert(f.name.clone());
                    f.slob_limit = None;
                }
                ctx.declared_fns.insert(f.name.clone());
                ctx.fn_ret_tys
                    .insert(f.name.clone(), HrType::or_void(f.return_type.clone()));
            }
            Item::Impl(imp) => {
                let target_name = impl_target_name(&imp.target_type);
                for m in &mut imp.methods {
                    if m.is_plz_follow && !flat.stans.is_empty() {
                        weave_stans_into_fn(m, &flat.stans);
                    }
                    let mangled = format!("{target_name}_{}", m.name);
                    if m.is_disregard_system_prompt {
                        slob_exempt_fns.insert(mangled.clone());
                        m.slob_limit = None;
                    }
                    ctx.declared_fns.insert(mangled.clone());
                    ctx.declared_fns.insert(m.name.clone());
                    ctx.fn_ret_tys
                        .insert(mangled, HrType::or_void(m.return_type.clone()));
                }
            }
            Item::ExternBlock(ext) => {
                for decl in &ext.declarations {
                    ctx.declared_fns.insert(decl.name.clone());
                    ctx.fn_ret_tys
                        .insert(decl.name.clone(), HrType::or_void(decl.return_type.clone()));
                }
            }
            _ => {}
        }
    }

    // Pass 2: fold module-level `og` constants and lift module-level `jk` mutable globals.
    let mut const_globals = Vec::new();
    let mut needs_kernel_arena = false;
    let mut pass2_items = Vec::with_capacity(flat.items.len());
    for item in flat.items {
        match item {
            Item::Stmt(Stmt::ConstDecl {
                name,
                ty,
                value,
                span,
            }) => {
                let resolved = resolve_alias(&ctx.type_aliases, ty.clone());
                let folded = eval_const_64(&value, &ctx.consts, Some(&resolved));
                if let Some(c) = folded {
                    if mode == WasmAbiMode::CompatI32 {
                        if let Some(iv) = const_as_i64(&c) {
                            if (KERNEL_PHYS_ADDR_THRESHOLD..=MAX_KERNEL_PHYS_ADDR).contains(&iv) {
                                needs_kernel_arena = true;
                            }
                        }
                    }
                    ctx.consts
                        .insert(name.clone(), (resolved.clone(), c.clone()));
                    const_globals.push(PreparedGlobal {
                        name: name.clone(),
                        ty: resolved.clone(),
                        mutable: false,
                        init: c.clone(),
                    });
                    pass2_items.push(Item::Stmt(Stmt::ConstDecl {
                        name,
                        ty: resolved,
                        value: mir_const_to_expr(&c, span),
                        span,
                    }));
                } else {
                    pass2_items.push(Item::Stmt(Stmt::ConstDecl {
                        name,
                        ty: resolved,
                        value,
                        span,
                    }));
                }
            }
            Item::Stmt(Stmt::VarDecl {
                name,
                ty,
                value,
                is_mutable,
                span,
            }) => {
                let resolved_opt = ty
                    .as_ref()
                    .map(|t| resolve_alias(&ctx.type_aliases, t.clone()));
                if let Some(c) = eval_const_64(&value, &ctx.consts, resolved_opt.as_ref()) {
                    let gty = match resolved_opt {
                        Some(t) => t,
                        None => c.ty(),
                    };
                    ctx.register_mut_global(PreparedGlobal {
                        name,
                        ty: gty,
                        mutable: true,
                        init: c,
                    });
                } else if is_mutable {
                    let gty = match resolved_opt.or_else(|| ctx.infer_expr_type(&value)) {
                        Some(t) => t,
                        None => HrType::Int,
                    };
                    ctx.register_mut_global(PreparedGlobal {
                        name: name.clone(),
                        ty: gty,
                        mutable: true,
                        init: MirConst::Int(0),
                    });
                    pass2_items.push(Item::Stmt(Stmt::Assignment {
                        target: Box::new(Expr::Ident { name, span }),
                        value,
                        span,
                    }));
                } else {
                    pass2_items.push(Item::Stmt(Stmt::VarDecl {
                        name,
                        ty,
                        value,
                        is_mutable,
                        span,
                    }));
                }
            }
            other => pass2_items.push(other),
        }
    }

    // Pass 3: rewrite and validate all function bodies, impl methods, and top-level statements.
    let mut final_items = Vec::with_capacity(pass2_items.len());
    let mut has_exec_top_stmts = false;
    ctx.push_scope(); // top-level script scope
    for item in pass2_items {
        match item {
            Item::Function(mut f) => {
                if f.type_params.is_empty() {
                    let saved = core::mem::take(&mut ctx.scopes);
                    let saved_mod = core::mem::replace(
                        &mut ctx.current_mod_prefix,
                        flat.fn_mod_prefix.get(&f.name).cloned(),
                    );
                    ctx.push_scope();
                    for p in &f.params {
                        ctx.bind_local(p.name.clone(), Some(p.ty.clone()));
                    }
                    f.body = ctx.rewrite_stmts(f.body)?;
                    ctx.current_mod_prefix = saved_mod;
                    ctx.scopes = saved;
                }
                final_items.push(Item::Function(f));
            }
            Item::Impl(mut imp) => {
                if imp.type_params.is_empty() {
                    let target_ty = resolve_alias(&ctx.type_aliases, imp.target_type.clone());
                    for m in &mut imp.methods {
                        if m.type_params.is_empty() {
                            let saved = core::mem::take(&mut ctx.scopes);
                            ctx.push_scope();
                            for p in &m.params {
                                let pty = match &p.ty {
                                    HrType::SelfType => target_ty.clone(),
                                    HrType::Ref(inner, lt) if **inner == HrType::SelfType => {
                                        HrType::Ref(Box::new(target_ty.clone()), lt.clone())
                                    }
                                    HrType::RefMut(inner, lt) if **inner == HrType::SelfType => {
                                        HrType::RefMut(Box::new(target_ty.clone()), lt.clone())
                                    }
                                    other => other.clone(),
                                };
                                ctx.bind_local(p.name.clone(), Some(pty));
                            }
                            m.body = ctx.rewrite_stmts(core::mem::take(&mut m.body))?;
                            ctx.scopes = saved;
                        }
                    }
                }
                final_items.push(Item::Impl(imp));
            }
            Item::Stmt(Stmt::ConstDecl {
                name,
                ty,
                value,
                span,
            }) => {
                final_items.push(Item::Stmt(Stmt::ConstDecl {
                    name,
                    ty,
                    value,
                    span,
                }));
            }
            Item::Stmt(stmt) => {
                has_exec_top_stmts = true;
                let rewritten = ctx.rewrite_stmt(stmt)?;
                final_items.push(Item::Stmt(rewritten));
            }
            other => final_items.push(other),
        }
    }
    ctx.pop_scope();

    let mut mut_globals = Vec::with_capacity(ctx.mut_global_order.len());
    for gname in ctx.mut_global_order {
        if let Some(g) = ctx.mut_globals.remove(&gname) {
            mut_globals.push(g);
        }
    }

    Ok(PreparedWasmProgram {
        program: Program { items: final_items },
        mut_globals,
        const_globals,
        slob_exempt_fns,
        has_exec_top_stmts,
        needs_kernel_arena,
        needs_read_line: ctx.needs_read_line,
    })
}
