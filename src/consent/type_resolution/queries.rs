//! Reference, borrow-capability, `&jk` out-slot, and reference-depth queries over `HrType`.

use alloc::string::{String, ToString};

use super::{
    lookup_alias_scoped, resolve_type_scoped, substitute_type_params, TypeQueryCtx, MAX_ALIAS_DEPTH,
};
use crate::{ast::types::HrType, rustc_hash::FxHashSet};

#[derive(Clone, Copy)]
struct TypeScanFlags<'a> {
    include_void_unk_fn: bool,
    include_generic_params: bool,
    include_self: bool,
    extra_params: &'a [String],
    bound_shadow: &'a [String],
}

fn scan_type_with_flags(ty: &HrType, ctx: TypeQueryCtx<'_>, flags: TypeScanFlags<'_>) -> bool {
    fn visit(
        ty: &HrType,
        ctx: TypeQueryCtx<'_>,
        flags: TypeScanFlags<'_>,
        seen: &mut FxHashSet<String>,
        depth: usize,
    ) -> bool {
        if depth > MAX_ALIAS_DEPTH {
            return false;
        }
        match ty {
            HrType::Ref(_, _) | HrType::RefMut(_, _) => true,
            HrType::Void => flags.include_void_unk_fn,
            HrType::SelfType => flags.include_self,
            HrType::Function(params, ret) => {
                flags.include_void_unk_fn
                    || params.iter().any(|p| visit(p, ctx, flags, seen, depth + 1))
                    || visit(ret, ctx, flags, seen, depth + 1)
            }
            HrType::Array(inner) | HrType::Option(inner) => {
                visit(inner, ctx, flags, seen, depth + 1)
            }
            HrType::Tuple(types) => types.iter().any(|t| visit(t, ctx, flags, seen, depth + 1)),
            HrType::HashMap(k, v) | HrType::Result(k, v) => {
                visit(k, ctx, flags, seen, depth + 1) || visit(v, ctx, flags, seen, depth + 1)
            }
            HrType::Generic(name, args) => {
                if args.iter().any(|a| visit(a, ctx, flags, seen, depth + 1)) {
                    return true;
                }
                if matches!(name.as_str(), "Option" | "Result" | "HashMap" | "Array") {
                    return false;
                }
                visit_named(name.as_str(), Some(args), ctx, flags, seen, depth + 1)
            }
            HrType::Named(name) => {
                if flags.include_void_unk_fn && name == "Unknown" {
                    return true;
                }
                if flags.bound_shadow.iter().any(|b| b == name) {
                    return false;
                }
                let is_active_param =
                    ctx.is_generic_type_param(name) || flags.extra_params.iter().any(|p| p == name);
                if is_active_param {
                    return flags.include_generic_params;
                }
                visit_named(name.as_str(), None, ctx, flags, seen, depth + 1)
            }
            _ => false,
        }
    }

    fn visit_named(
        name: &str,
        args_opt: Option<&[HrType]>,
        ctx: TypeQueryCtx<'_>,
        flags: TypeScanFlags<'_>,
        seen: &mut FxHashSet<String>,
        depth: usize,
    ) -> bool {
        if !seen.insert(name.to_string()) {
            return false;
        }
        let mut found = false;
        if let Some((_, target)) = lookup_alias_scoped(ctx.aliases, ctx.module_scope, name) {
            if visit(target, ctx, flags, seen, depth + 1) {
                found = true;
            }
        }
        if !found {
            if let Some(fields) = ctx.lookup_struct(name) {
                let tparams = ctx
                    .lookup_struct_type_params(name)
                    .map_or(&[][..], alloc::vec::Vec::as_slice);
                if let Some(args) = args_opt.filter(|_| !tparams.is_empty()) {
                    let mut sub = flags;
                    sub.bound_shadow = if args.len() < tparams.len() {
                        &tparams[args.len()..]
                    } else {
                        &[]
                    };
                    for (_, fty) in fields {
                        let inst = substitute_type_params(fty, tparams, args);
                        if visit(&inst, ctx, sub, seen, depth + 1) {
                            found = true;
                            break;
                        }
                    }
                } else {
                    let mut sub = flags;
                    sub.bound_shadow = tparams;
                    if fields
                        .iter()
                        .any(|(_, fty)| visit(fty, ctx, sub, seen, depth + 1))
                    {
                        found = true;
                    }
                }
            }
        }
        if !found {
            if let Some(variants) = ctx.lookup_enum(name) {
                let tparams = ctx
                    .lookup_enum_type_params(name)
                    .map_or(&[][..], alloc::vec::Vec::as_slice);
                if let Some(args) = args_opt.filter(|_| !tparams.is_empty()) {
                    let mut sub = flags;
                    sub.bound_shadow = if args.len() < tparams.len() {
                        &tparams[args.len()..]
                    } else {
                        &[]
                    };
                    'outer: for (_, vfields) in variants {
                        for fty in vfields {
                            let inst = substitute_type_params(fty, tparams, args);
                            if visit(&inst, ctx, sub, seen, depth + 1) {
                                found = true;
                                break 'outer;
                            }
                        }
                    }
                } else {
                    let mut sub = flags;
                    sub.bound_shadow = tparams;
                    if variants.iter().any(|(_, vfields)| {
                        vfields
                            .iter()
                            .any(|fty| visit(fty, ctx, sub, seen, depth + 1))
                    }) {
                        found = true;
                    }
                }
            }
        }
        seen.remove(name);
        found
    }

    match ty {
        HrType::Ref(_, _) | HrType::RefMut(_, _) => return true,
        HrType::Void => return flags.include_void_unk_fn,
        HrType::SelfType => return flags.include_self,
        HrType::Int | HrType::Float | HrType::Bool | HrType::Str | HrType::Char => return false,
        HrType::Function(..) if flags.include_void_unk_fn => return true,
        _ => {}
    }
    let mut seen = FxHashSet::default();
    visit(ty, ctx, flags, &mut seen, 0)
}

/// Returns true if `ty` is or transitively contains syntactic `&T` or `&jk T` across aliases,
/// structs, and enums. Bare generic type parameters `T` return `false` so generic signatures like
/// `cook max_val[T] |T a, T b| ~> T` never trigger `CASE #T-004` tenure ambiguity.
pub(crate) fn type_has_reference_full(ty: &HrType, ctx: TypeQueryCtx<'_>) -> bool {
    scan_type_with_flags(
        ty,
        ctx,
        TypeScanFlags {
            include_void_unk_fn: false,
            include_generic_params: false,
            include_self: false,
            extra_params: &[],
            bound_shadow: &[],
        },
    )
}

/// Returns true if `ty` contains any syntactic reference OR any active generic type parameter
/// (non-`'static` for cross-thread `side_quest` / `thread::spawn` capture or generic return checks).
pub(crate) fn type_has_ref_or_generic_param_full(ty: &HrType, ctx: TypeQueryCtx<'_>) -> bool {
    scan_type_with_flags(
        ty,
        ctx,
        TypeScanFlags {
            include_void_unk_fn: false,
            include_generic_params: true,
            include_self: false,
            extra_params: &[],
            bound_shadow: &[],
        },
    )
}

/// Returns true if `ty` contains any reference, active generic param, callee `extra_params`, or
/// (for trait method signatures) `HrType::SelfType`.
pub(crate) fn type_may_yield_borrow_with_params(
    ty: &HrType,
    extra_params: &[String],
    include_self: bool,
    ctx: TypeQueryCtx<'_>,
) -> bool {
    scan_type_with_flags(
        ty,
        ctx,
        TypeScanFlags {
            include_void_unk_fn: false,
            include_generic_params: true,
            include_self,
            extra_params,
            bound_shadow: &[],
        },
    )
}

/// Returns true if a variable of type `ty` can hold references, closure captures, or active
/// generic type parameters (`Ref`, `RefMut`, `Function`, `Void`, `"Unknown"`, or generic `T`).
pub(crate) fn type_can_hold_borrows_full(ty: &HrType, ctx: TypeQueryCtx<'_>) -> bool {
    scan_type_with_flags(
        ty,
        ctx,
        TypeScanFlags {
            include_void_unk_fn: true,
            include_generic_params: true,
            include_self: false,
            extra_params: &[],
            bound_shadow: &[],
        },
    )
}

/// Returns true if `ty` is or contains (across aliases, structs, tuples, arrays, options, results,
/// maps, enums, or `&`/`&jk` wrappers) a `&jk T` slot where `T` can hold borrows.
pub(crate) fn type_contains_ref_mut_out_slot_full(
    ty: &HrType,
    ctx: TypeQueryCtx<'_>,
    allow_unknown_pointee: bool,
) -> bool {
    extract_ref_mut_sink_pointee_full(ty, ctx, allow_unknown_pointee).is_some()
}

/// Finds the borrow-carrying pointee type `T` of any `&jk T` slot inside `ty` (selecting the
/// minimum-depth pointee when multiple `&jk` slots exist so call-site peeling remains conservative).
pub(crate) fn extract_ref_mut_sink_pointee_full(
    ty: &HrType,
    ctx: TypeQueryCtx<'_>,
    allow_unknown_pointee: bool,
) -> Option<HrType> {
    extract_ref_mut_sink_pointee_with_extra(ty, &[], ctx, allow_unknown_pointee)
}

/// Like [`extract_ref_mut_sink_pointee_full`], also treating callee `extra_params` as generic `T`.
pub(crate) fn extract_ref_mut_sink_pointee_with_extra(
    ty: &HrType,
    extra_params: &[String],
    ctx: TypeQueryCtx<'_>,
    allow_unknown_pointee: bool,
) -> Option<HrType> {
    fn pick_best(cur: &mut Option<HrType>, cand: Option<HrType>, ctx: TypeQueryCtx<'_>) {
        let Some(c) = cand else {
            return;
        };
        let replace = match cur {
            None => true,
            Some(existing) => {
                const NO_REF_DEPTH: usize = 0;
                let d_ex = match max_type_ref_depth_full(existing, ctx) {
                    Some(d) => d,
                    None => NO_REF_DEPTH,
                };
                let d_ca = match max_type_ref_depth_full(&c, ctx) {
                    Some(d) => d,
                    None => NO_REF_DEPTH,
                };
                d_ca < d_ex
            }
        };
        if replace {
            *cur = Some(c);
        }
    }

    fn visit(
        ty: &HrType,
        extra: &[String],
        bound_shadow: &[String],
        ctx: TypeQueryCtx<'_>,
        allow_unk: bool,
        seen: &mut FxHashSet<String>,
        depth: usize,
    ) -> Option<HrType> {
        if depth > MAX_ALIAS_DEPTH {
            return None;
        }
        match ty {
            HrType::RefMut(inner, _) => {
                let resolved_inner = resolve_type_scoped(inner, ctx.aliases, ctx.module_scope);
                let is_unk = matches!(resolved_inner, HrType::Void)
                    || matches!(&resolved_inner, HrType::Named(s) if s == "Unknown");
                let accepts = if is_unk {
                    allow_unk
                } else {
                    scan_type_with_flags(
                        &resolved_inner,
                        ctx,
                        TypeScanFlags {
                            include_void_unk_fn: true,
                            include_generic_params: true,
                            include_self: false,
                            extra_params: extra,
                            bound_shadow,
                        },
                    )
                };
                accepts.then_some(resolved_inner)
            }
            HrType::Ref(inner, _) | HrType::Array(inner) | HrType::Option(inner) => {
                visit(inner, extra, bound_shadow, ctx, allow_unk, seen, depth + 1)
            }
            HrType::Tuple(elems) => {
                let mut best = None;
                for e in elems {
                    pick_best(
                        &mut best,
                        visit(e, extra, bound_shadow, ctx, allow_unk, seen, depth + 1),
                        ctx,
                    );
                }
                best
            }
            HrType::Result(a, b) | HrType::HashMap(a, b) => {
                let mut best = visit(a, extra, bound_shadow, ctx, allow_unk, seen, depth + 1);
                pick_best(
                    &mut best,
                    visit(b, extra, bound_shadow, ctx, allow_unk, seen, depth + 1),
                    ctx,
                );
                best
            }
            HrType::Generic(name, args) => {
                let mut best = None;
                for a in args {
                    pick_best(
                        &mut best,
                        visit(a, extra, bound_shadow, ctx, allow_unk, seen, depth + 1),
                        ctx,
                    );
                }
                if !matches!(name.as_str(), "Option" | "Result" | "HashMap" | "Array") {
                    pick_best(
                        &mut best,
                        visit_named(
                            name.as_str(),
                            Some(args),
                            extra,
                            ctx,
                            allow_unk,
                            seen,
                            depth + 1,
                        ),
                        ctx,
                    );
                }
                best
            }
            HrType::Named(name) => {
                if bound_shadow.iter().any(|b| b == name)
                    || ctx.is_generic_type_param(name)
                    || extra.iter().any(|p| p == name)
                {
                    return None;
                }
                visit_named(name.as_str(), None, extra, ctx, allow_unk, seen, depth + 1)
            }
            _ => None,
        }
    }

    fn visit_named(
        name: &str,
        args_opt: Option<&[HrType]>,
        extra: &[String],
        ctx: TypeQueryCtx<'_>,
        allow_unk: bool,
        seen: &mut FxHashSet<String>,
        depth: usize,
    ) -> Option<HrType> {
        if !seen.insert(name.to_string()) {
            return None;
        }
        let mut best = None;
        if let Some((_, target)) = lookup_alias_scoped(ctx.aliases, ctx.module_scope, name) {
            pick_best(
                &mut best,
                visit(target, extra, &[], ctx, allow_unk, seen, depth + 1),
                ctx,
            );
        }
        if let Some(fields) = ctx.lookup_struct(name) {
            let tparams = ctx
                .lookup_struct_type_params(name)
                .map_or(&[][..], alloc::vec::Vec::as_slice);
            if let Some(args) = args_opt.filter(|_| !tparams.is_empty()) {
                let rem = if args.len() < tparams.len() {
                    &tparams[args.len()..]
                } else {
                    &[]
                };
                for (_, fty) in fields {
                    let inst = substitute_type_params(fty, tparams, args);
                    pick_best(
                        &mut best,
                        visit(&inst, extra, rem, ctx, allow_unk, seen, depth + 1),
                        ctx,
                    );
                }
            } else {
                for (_, fty) in fields {
                    pick_best(
                        &mut best,
                        visit(fty, extra, tparams, ctx, allow_unk, seen, depth + 1),
                        ctx,
                    );
                }
            }
        }
        if let Some(variants) = ctx.lookup_enum(name) {
            let tparams = ctx
                .lookup_enum_type_params(name)
                .map_or(&[][..], alloc::vec::Vec::as_slice);
            if let Some(args) = args_opt.filter(|_| !tparams.is_empty()) {
                let rem = if args.len() < tparams.len() {
                    &tparams[args.len()..]
                } else {
                    &[]
                };
                for (_, vfields) in variants {
                    for fty in vfields {
                        let inst = substitute_type_params(fty, tparams, args);
                        pick_best(
                            &mut best,
                            visit(&inst, extra, rem, ctx, allow_unk, seen, depth + 1),
                            ctx,
                        );
                    }
                }
            } else {
                for (_, vfields) in variants {
                    for fty in vfields {
                        pick_best(
                            &mut best,
                            visit(fty, extra, tparams, ctx, allow_unk, seen, depth + 1),
                            ctx,
                        );
                    }
                }
            }
        }
        seen.remove(name);
        best
    }

    let mut seen = FxHashSet::default();
    visit(
        ty,
        extra_params,
        &[],
        ctx,
        allow_unknown_pointee,
        &mut seen,
        0,
    )
}

/// Computes the maximum reference-nesting depth inside `ty` across aliases, structs, and enums.
pub(crate) fn max_type_ref_depth_full(ty: &HrType, ctx: TypeQueryCtx<'_>) -> Option<usize> {
    fn visit(
        ty: &HrType,
        bound_shadow: &[String],
        ctx: TypeQueryCtx<'_>,
        seen: &mut FxHashSet<String>,
        depth: usize,
    ) -> Option<usize> {
        if depth > MAX_ALIAS_DEPTH {
            return Some(0);
        }
        match ty {
            HrType::Void => None,
            HrType::Ref(inner, _) | HrType::RefMut(inner, _) => {
                visit(inner, bound_shadow, ctx, seen, depth + 1).map(|d| d + 1)
            }
            HrType::Array(inner) | HrType::Option(inner) => {
                visit(inner, bound_shadow, ctx, seen, depth + 1)
            }
            HrType::Tuple(elems) => {
                let mut best = 0usize;
                for e in elems {
                    best = best.max(visit(e, bound_shadow, ctx, seen, depth + 1)?);
                }
                Some(best)
            }
            HrType::HashMap(k, v) | HrType::Result(k, v) => {
                Some(visit(k, bound_shadow, ctx, seen, depth + 1)?.max(visit(
                    v,
                    bound_shadow,
                    ctx,
                    seen,
                    depth + 1,
                )?))
            }
            HrType::Generic(name, args) => {
                let mut best = 0usize;
                for a in args {
                    best = best.max(visit(a, bound_shadow, ctx, seen, depth + 1)?);
                }
                if !matches!(name.as_str(), "Option" | "Result" | "HashMap" | "Array") {
                    best = best.max(visit_named(
                        name.as_str(),
                        Some(args),
                        ctx,
                        seen,
                        depth + 1,
                    )?);
                }
                Some(best)
            }
            HrType::Named(name) => {
                if name == "Unknown" {
                    return None;
                }
                if bound_shadow.iter().any(|b| b == name) {
                    return Some(0);
                }
                if ctx.is_generic_type_param(name) {
                    return None;
                }
                visit_named(name.as_str(), None, ctx, seen, depth + 1)
            }
            HrType::Function(ps, r) => {
                let mut best = visit(r, bound_shadow, ctx, seen, depth + 1)?;
                for p in ps {
                    best = best.max(visit(p, bound_shadow, ctx, seen, depth + 1)?);
                }
                Some(best)
            }
            HrType::Int
            | HrType::SizedInt(_)
            | HrType::Float
            | HrType::Bool
            | HrType::Str
            | HrType::Char
            | HrType::SelfType => Some(0),
        }
    }

    fn visit_named(
        name: &str,
        args_opt: Option<&[HrType]>,
        ctx: TypeQueryCtx<'_>,
        seen: &mut FxHashSet<String>,
        depth: usize,
    ) -> Option<usize> {
        if !seen.insert(name.to_string()) {
            return Some(0);
        }
        let res = (|| -> Option<usize> {
            if let Some((_, target)) = lookup_alias_scoped(ctx.aliases, ctx.module_scope, name) {
                return visit(target, &[], ctx, seen, depth + 1);
            }
            let mut best = 0usize;
            if let Some(fields) = ctx.lookup_struct(name) {
                let tparams = ctx
                    .lookup_struct_type_params(name)
                    .map_or(&[][..], alloc::vec::Vec::as_slice);
                if let Some(args) = args_opt.filter(|_| !tparams.is_empty()) {
                    let rem = if args.len() < tparams.len() {
                        &tparams[args.len()..]
                    } else {
                        &[]
                    };
                    for (_, fty) in fields {
                        let inst = substitute_type_params(fty, tparams, args);
                        best = best.max(visit(&inst, rem, ctx, seen, depth + 1)?);
                    }
                } else {
                    for (_, fty) in fields {
                        best = best.max(visit(fty, tparams, ctx, seen, depth + 1)?);
                    }
                }
            }
            if let Some(variants) = ctx.lookup_enum(name) {
                let tparams = ctx
                    .lookup_enum_type_params(name)
                    .map_or(&[][..], alloc::vec::Vec::as_slice);
                if let Some(args) = args_opt.filter(|_| !tparams.is_empty()) {
                    let rem = if args.len() < tparams.len() {
                        &tparams[args.len()..]
                    } else {
                        &[]
                    };
                    for (_, vfields) in variants {
                        for fty in vfields {
                            let inst = substitute_type_params(fty, tparams, args);
                            best = best.max(visit(&inst, rem, ctx, seen, depth + 1)?);
                        }
                    }
                } else {
                    for (_, vfields) in variants {
                        for fty in vfields {
                            best = best.max(visit(fty, tparams, ctx, seen, depth + 1)?);
                        }
                    }
                }
            }
            Some(best)
        })();
        seen.remove(name);
        res
    }

    let mut seen = FxHashSet::default();
    visit(ty, &[], ctx, &mut seen, 0)
}

/// Returns `true` if `ty` (after alias expansion) is or recursively wraps a single-consumption
/// resource (`Task[_]`, a linear capability token, or a `Crashout` destructor struct) across
/// `Option`, `Result`, `Tuple`, `Array`, `HashMap`, struct fields, and `mood` enum variants.
pub(crate) fn type_is_single_use_or_crashout_full(
    ty: &HrType,
    ctx: TypeQueryCtx<'_>,
    plot_armor_types: &FxHashSet<String>,
    crashout_types: &FxHashSet<String>,
) -> bool {
    fn has_scoped_set_entry(set: &FxHashSet<String>, scope: Option<&str>, name: &str) -> bool {
        if set.contains(name) {
            return true;
        }
        if !name.contains("::") {
            if let Some(sc) = scope.filter(|s| !s.is_empty()) {
                return set.contains(&alloc::format!("{sc}::{name}"));
            }
        }
        false
    }

    fn visit(
        ty: &HrType,
        bound_shadow: &[String],
        ctx: TypeQueryCtx<'_>,
        plot_armor: &FxHashSet<String>,
        crashout: &FxHashSet<String>,
        seen: &mut FxHashSet<String>,
        depth: usize,
    ) -> bool {
        if depth > MAX_ALIAS_DEPTH {
            return false;
        }
        match ty {
            HrType::Ref(_, _)
            | HrType::RefMut(_, _)
            | HrType::Int
            | HrType::SizedInt(_)
            | HrType::Float
            | HrType::Bool
            | HrType::Str
            | HrType::Char
            | HrType::Void
            | HrType::Function(_, _)
            | HrType::SelfType => false,
            HrType::Array(inner) | HrType::Option(inner) => visit(
                inner,
                bound_shadow,
                ctx,
                plot_armor,
                crashout,
                seen,
                depth + 1,
            ),
            HrType::Result(a, b) | HrType::HashMap(a, b) => {
                visit(a, bound_shadow, ctx, plot_armor, crashout, seen, depth + 1)
                    || visit(b, bound_shadow, ctx, plot_armor, crashout, seen, depth + 1)
            }
            HrType::Tuple(elems) => elems
                .iter()
                .any(|e| visit(e, bound_shadow, ctx, plot_armor, crashout, seen, depth + 1)),
            HrType::Generic(name, args) => {
                if name == "Task" {
                    return true;
                }
                if args
                    .iter()
                    .any(|a| visit(a, bound_shadow, ctx, plot_armor, crashout, seen, depth + 1))
                {
                    return true;
                }
                if matches!(name.as_str(), "Option" | "Result" | "HashMap" | "Array") {
                    return false;
                }
                visit_named(
                    name.as_str(),
                    Some(args),
                    ctx,
                    plot_armor,
                    crashout,
                    seen,
                    depth + 1,
                )
            }
            HrType::Named(name) => {
                if name == "Task"
                    || matches!(
                        name.as_str(),
                        "LinearCap" | "LinearToken" | "MustUseCap" | "CapToken"
                    )
                {
                    return true;
                }
                if bound_shadow.iter().any(|b| b == name) || ctx.is_generic_type_param(name) {
                    return false;
                }
                visit_named(
                    name.as_str(),
                    None,
                    ctx,
                    plot_armor,
                    crashout,
                    seen,
                    depth + 1,
                )
            }
        }
    }

    fn visit_named(
        name: &str,
        args_opt: Option<&[HrType]>,
        ctx: TypeQueryCtx<'_>,
        plot_armor: &FxHashSet<String>,
        crashout: &FxHashSet<String>,
        seen: &mut FxHashSet<String>,
        depth: usize,
    ) -> bool {
        if !seen.insert(name.to_string()) {
            return false;
        }
        let res = (|| -> bool {
            if let Some((_, target)) = lookup_alias_scoped(ctx.aliases, ctx.module_scope, name) {
                return visit(target, &[], ctx, plot_armor, crashout, seen, depth + 1);
            }
            if has_scoped_set_entry(plot_armor, ctx.module_scope, name) {
                return false;
            }
            if has_scoped_set_entry(crashout, ctx.module_scope, name) {
                return true;
            }
            if let Some(fields) = ctx.lookup_struct(name) {
                let tparams = ctx
                    .lookup_struct_type_params(name)
                    .map_or(&[][..], alloc::vec::Vec::as_slice);
                if let Some(args) = args_opt.filter(|_| !tparams.is_empty()) {
                    let rem = if args.len() < tparams.len() {
                        &tparams[args.len()..]
                    } else {
                        &[]
                    };
                    for (_, fty) in fields {
                        let inst = substitute_type_params(fty, tparams, args);
                        if visit(&inst, rem, ctx, plot_armor, crashout, seen, depth + 1) {
                            return true;
                        }
                    }
                } else if fields
                    .iter()
                    .any(|(_, fty)| visit(fty, tparams, ctx, plot_armor, crashout, seen, depth + 1))
                {
                    return true;
                }
            }
            if let Some(variants) = ctx.lookup_enum(name) {
                let tparams = ctx
                    .lookup_enum_type_params(name)
                    .map_or(&[][..], alloc::vec::Vec::as_slice);
                if let Some(args) = args_opt.filter(|_| !tparams.is_empty()) {
                    let rem = if args.len() < tparams.len() {
                        &tparams[args.len()..]
                    } else {
                        &[]
                    };
                    for (_, vfields) in variants {
                        for fty in vfields {
                            let inst = substitute_type_params(fty, tparams, args);
                            if visit(&inst, rem, ctx, plot_armor, crashout, seen, depth + 1) {
                                return true;
                            }
                        }
                    }
                } else {
                    for (_, vfields) in variants {
                        for fty in vfields {
                            if visit(fty, tparams, ctx, plot_armor, crashout, seen, depth + 1) {
                                return true;
                            }
                        }
                    }
                }
            }
            false
        })();
        seen.remove(name);
        res
    }

    let resolved = resolve_type_scoped(ty, ctx.aliases, ctx.module_scope);
    let mut seen = FxHashSet::default();
    visit(
        &resolved,
        &[],
        ctx,
        plot_armor_types,
        crashout_types,
        &mut seen,
        0,
    )
}

/// Returns `true` if `scrut_ty` is a non-reference single-use/Crashout carrier AND at least one
/// match arm binds a pattern variable whose payload is itself single-use/Crashout (or unknown).
pub(crate) fn match_arms_extract_single_use_payload(
    scrut_ty: &HrType,
    arms: &[crate::ast::MatchArm],
    ctx: TypeQueryCtx<'_>,
    plot_armor_types: &FxHashSet<String>,
    crashout_types: &FxHashSet<String>,
) -> bool {
    let resolved_scrut = resolve_type_scoped(scrut_ty, ctx.aliases, ctx.module_scope);
    if matches!(resolved_scrut, HrType::Ref(_, _) | HrType::RefMut(_, _)) {
        return false;
    }
    if !type_is_single_use_or_crashout_full(&resolved_scrut, ctx, plot_armor_types, crashout_types)
    {
        return false;
    }
    let mut extracts = false;
    for arm in arms {
        super::walk_typed_pattern(
            &arm.pattern,
            Some(&resolved_scrut),
            ctx.aliases,
            ctx.enums,
            ctx.enum_type_params,
            &mut |_name, bty| {
                let is_single = match bty {
                    Some(ref t) => type_is_single_use_or_crashout_full(
                        t,
                        ctx,
                        plot_armor_types,
                        crashout_types,
                    ),
                    None => true,
                };
                if is_single {
                    extracts = true;
                }
            },
        );
        if extracts {
            return true;
        }
    }
    false
}
