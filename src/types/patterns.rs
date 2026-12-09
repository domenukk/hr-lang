//! Struct pattern binding, irrefutability, module type qualification, and `sep` return-type helpers.

use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec::Vec,
};

use super::{
    env::{FunctionSig, TypeEnv, VarInfo},
    fmt_type, fn_decl_to_sig_with_env, has_plot_armor, resolve_type_via_aliases,
    substitute_type_vars, type_err, type_to_name,
};

/// Introduces bindings from a match pattern into the type environment.
pub(crate) fn check_pattern_bindings(
    env: &mut TypeEnv,
    pattern: &Pattern,
    scrut_ty: &Option<HrType>,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let resolved_scrut = scrut_ty.as_ref().map(|t| resolve_type_via_aliases(env, t));
    match pattern {
        Pattern::Ident(name) => {
            let ty = HrType::or_void(resolved_scrut);
            env.define_var(
                name,
                VarInfo {
                    ty,
                    is_mutable: false,
                    line: span.line,
                },
            );
        }
        Pattern::Some(inner) => {
            let inner_ty = match &resolved_scrut {
                Some(HrType::Option(inner)) => Some(*inner.clone()),
                _ => None,
            };
            check_pattern_bindings(env, inner, &inner_ty, span, errors);
        }
        Pattern::Ok(inner) => {
            let inner_ty = match &resolved_scrut {
                Some(HrType::Result(ok, _)) => Some(*ok.clone()),
                _ => None,
            };
            check_pattern_bindings(env, inner, &inner_ty, span, errors);
        }
        Pattern::Err(inner) => {
            let inner_ty = match &resolved_scrut {
                Some(HrType::Result(_, err)) => Some(*err.clone()),
                _ => None,
            };
            check_pattern_bindings(env, inner, &inner_ty, span, errors);
        }
        Pattern::Tuple(pats) => {
            let tys = match &resolved_scrut {
                Some(HrType::Tuple(ts)) => ts.clone(),
                _ => Vec::new(),
            };
            for (i, pat) in pats.iter().enumerate() {
                let t = tys.get(i).cloned();
                check_pattern_bindings(env, pat, &t, span, errors);
            }
        }
        Pattern::Struct { path, fields, .. } => {
            check_struct_pattern_bindings(
                env,
                path,
                fields,
                scrut_ty,
                span,
                errors,
                check_pattern_bindings,
            );
        }
        Pattern::Variant { path, bindings } => {
            let mut scrut_base = resolved_scrut.clone();
            while let Some(HrType::Ref(inner, _) | HrType::RefMut(inner, _)) = scrut_base {
                scrut_base = Some(resolve_type_via_aliases(env, &inner));
            }
            let type_subst: Vec<(String, HrType)> = match &scrut_base {
                Some(HrType::Generic(gname, gargs)) => env
                    .lookup_enum_type_params(gname)
                    .map_or_else(Vec::new, |tps| {
                        tps.iter().cloned().zip(gargs.iter().cloned()).collect()
                    }),
                _ => Vec::new(),
            };
            let variant_fields = path.last().and_then(|vname| {
                let ename = if path.len() >= 2 {
                    let joined = path[..path.len() - 1].join("::");
                    if env.lookup_enum(&joined).is_some() {
                        Some(joined)
                    } else {
                        Some(path[path.len() - 2].clone())
                    }
                } else {
                    env.find_enum_by_variant(vname)
                };
                ename.and_then(|en| {
                    env.lookup_enum(&en).and_then(|vars| {
                        vars.iter()
                            .find(|(vn, _)| vn == vname)
                            .map(|(_, fields)| fields.clone())
                    })
                })
            });
            for (i, binding) in bindings.iter().enumerate() {
                let field_ty = variant_fields
                    .as_ref()
                    .and_then(|fs| fs.get(i))
                    .map(|ft| substitute_type_vars(ft, &type_subst));
                check_pattern_bindings(env, binding, &field_ty, span, errors);
            }
        }
        Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
    }
}
use crate::{
    ast::{types::HrType, ImplBlock, Item, Pattern},
    error::HrError,
    span::Span,
};

/// Registers an impl block — records aura implementations and methods (qualified when inside a module).
pub(crate) fn register_impl_with_prefix(
    env: &mut TypeEnv,
    imp: &ImplBlock,
    errors: &mut Vec<HrError>,
    prefix: &str,
) {
    let raw_name = type_to_name(&imp.target_type);
    let resolved_target = resolve_type_via_aliases(env, &imp.target_type);
    let canonical_name = type_to_name(&resolved_target);
    let type_name = if !prefix.is_empty() && !raw_name.contains("::") {
        format!("{prefix}::{raw_name}")
    } else {
        raw_name.clone()
    };
    if let Some(aura_name) = &imp.trait_name {
        env.add_aura_impl(&type_name, aura_name);
        if type_name != raw_name {
            env.add_aura_impl(&raw_name, aura_name);
        }
        if canonical_name != type_name && canonical_name != raw_name {
            env.add_aura_impl(&canonical_name, aura_name);
        }
        let is_crashout_with_plot_armor = aura_name == crate::lexer::token::TRAIT_CRASHOUT
            && (has_plot_armor(&resolved_target)
                || env.has_aura_impl(&type_name, crate::lexer::token::TRAIT_PLOT_ARMOR)
                || env.has_aura_impl(&canonical_name, crate::lexer::token::TRAIT_PLOT_ARMOR));
        let is_plot_armor_with_crashout = aura_name == crate::lexer::token::TRAIT_PLOT_ARMOR
            && (env.has_aura_impl(&type_name, crate::lexer::token::TRAIT_CRASHOUT)
                || env.has_aura_impl(&canonical_name, crate::lexer::token::TRAIT_CRASHOUT));
        if is_crashout_with_plot_armor || is_plot_armor_with_crashout {
            errors.push(type_err(
                format!(
                    "🪦 This type has {}. It cannot also have {} (Copy). Type '{}' must choose: crash out on exit, or keep plot armor. 💀",
                    crate::lexer::token::TRAIT_CRASHOUT,
                    crate::lexer::token::TRAIT_PLOT_ARMOR,
                    type_name
                ),
                Some(imp.span),
            ));
        }
    }
    for method in &imp.methods {
        let mut sig = fn_decl_to_sig_with_env(env, method);
        for tp in &imp.type_params {
            if !sig.type_params.contains(tp) {
                sig.type_params.push(tp.clone());
            }
        }
        sig.name = format!("{type_name}::{}", method.name);
        env.define_function(sig.clone());
        if type_name != raw_name {
            sig.name = format!("{raw_name}::{}", method.name);
            env.define_function(sig.clone());
        }
        if canonical_name != type_name && canonical_name != raw_name {
            sig.name = format!("{canonical_name}::{}", method.name);
            env.define_function(sig);
        }
    }
}

struct ResolvedStructPattern {
    name: String,
    fields: Vec<(String, HrType)>,
    type_subst: Vec<(String, HrType)>,
}

/// Resolves a struct pattern's target struct name against `scrut_ty` and `env`.
fn resolve_struct_pattern_target(
    env: &TypeEnv,
    path: &[String],
    scrut_ty: Option<&HrType>,
) -> Option<ResolvedStructPattern> {
    let mut scrut_base = scrut_ty.map(|t| resolve_type_via_aliases(env, t));
    while let Some(HrType::Ref(inner, _) | HrType::RefMut(inner, _)) = scrut_base {
        scrut_base = Some(resolve_type_via_aliases(env, &inner));
    }

    let path_joined = path.join("::");
    let pat_resolved = resolve_type_via_aliases(env, &HrType::Named(path_joined.clone()));
    let pat_name = match &pat_resolved {
        HrType::Named(n) | HrType::Generic(n, _) => n.as_str(),
        _ => path_joined.as_str(),
    };

    let (sname, type_subst) = match &scrut_base {
        Some(HrType::Generic(gname, gargs)) => {
            let subst = env
                .lookup_struct_type_params(gname)
                .map_or_else(Vec::new, |tps| {
                    tps.iter().cloned().zip(gargs.iter().cloned()).collect()
                });
            (gname.clone(), subst)
        }
        Some(HrType::Named(n)) => (n.clone(), Vec::new()),
        _ => (pat_name.to_string(), Vec::new()),
    };

    let fields = env
        .lookup_struct(pat_name)
        .or_else(|| env.lookup_struct(&sname))
        .or_else(|| path.last().and_then(|last| env.lookup_struct(last)))
        .cloned()?;

    Some(ResolvedStructPattern {
        name: sname,
        fields,
        type_subst,
    })
}

/// Looks up enum variant field types when `path` refers to an enum variant rather than a struct.
fn lookup_enum_variant_fields(env: &TypeEnv, path: &[String]) -> Option<Vec<HrType>> {
    let vname = path.last()?;
    let ename = if path.len() >= 2 {
        let joined = path[..path.len() - 1].join("::");
        if env.lookup_enum(&joined).is_some() {
            Some(joined)
        } else {
            let short = path[path.len() - 2].clone();
            env.lookup_enum(&short).map(|_| short)
        }
    } else if env.lookup_struct(vname).is_none() {
        env.find_enum_by_variant(vname)
    } else {
        None
    }?;
    env.lookup_enum(&ename)?
        .iter()
        .find(|(vn, _)| vn == vname)
        .map(|(_, fields)| fields.clone())
}

/// Checks if a struct pattern's path matches the resolved scrutinee struct name.
pub(crate) fn struct_pattern_matches_type(
    env: &TypeEnv,
    path: &[String],
    scrut_name: &str,
) -> bool {
    let joined = path.join("::");
    if joined == scrut_name {
        return true;
    }
    if let HrType::Named(resolved) | HrType::Generic(resolved, _) =
        resolve_type_via_aliases(env, &HrType::Named(joined.clone()))
    {
        if resolved == scrut_name {
            return true;
        }
    }
    if let Some(cur_mod) = env.current_module() {
        if format!("{cur_mod}::{joined}") == scrut_name {
            return true;
        }
    }
    path.len() == 1
        && scrut_name
            .rsplit("::")
            .next()
            .is_some_and(|short| short == path[0])
}

/// Returns `true` when a `Pattern::Struct` irrefutably matches all values of `ty`.
pub(crate) fn struct_pattern_is_irrefutable(
    env: &TypeEnv,
    path: &[String],
    pat_fields: &[(String, Pattern)],
    ty: Option<&HrType>,
    sub_irrefutable: fn(&TypeEnv, &Pattern, Option<&HrType>) -> bool,
) -> bool {
    let Some(raw_ty) = ty else {
        return false;
    };
    let mut resolved = resolve_type_via_aliases(env, raw_ty);
    while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = resolved {
        resolved = resolve_type_via_aliases(env, &inner);
    }
    let (sname, type_subst) = match &resolved {
        HrType::Named(n) => (n.as_str(), Vec::new()),
        HrType::Generic(gname, gargs) => {
            let subst = env
                .lookup_struct_type_params(gname)
                .map_or_else(Vec::new, |tps| {
                    tps.iter().cloned().zip(gargs.iter().cloned()).collect()
                });
            (gname.as_str(), subst)
        }
        _ => return false,
    };
    if !struct_pattern_matches_type(env, path, sname) {
        return false;
    }
    let Some(struct_fields) = env.lookup_struct(sname) else {
        return false;
    };
    pat_fields.iter().all(|(fname, fpat)| {
        let Some((_, fty)) = struct_fields.iter().find(|(n, _)| n == fname) else {
            return false;
        };
        let sub_ty = substitute_type_vars(fty, &type_subst);
        sub_irrefutable(env, fpat, Some(&sub_ty))
    })
}

/// Introduces bindings from a `Pattern::Struct` by matching field names (or enum variant
/// positional payloads when `{| ... |}` syntax is used on a `mood` variant).
pub(crate) fn check_struct_pattern_bindings(
    env: &mut TypeEnv,
    path: &[String],
    pat_fields: &[(String, Pattern)],
    scrut_ty: &Option<HrType>,
    span: &Span,
    errors: &mut Vec<HrError>,
    bind_sub: fn(&mut TypeEnv, &Pattern, &Option<HrType>, &Span, &mut Vec<HrError>),
) {
    let mut scrut_base = scrut_ty.as_ref().map(|t| resolve_type_via_aliases(env, t));
    while let Some(HrType::Ref(inner, _) | HrType::RefMut(inner, _)) = scrut_base {
        scrut_base = Some(resolve_type_via_aliases(env, &inner));
    }

    // Reject brace-delimited patterns (`{| ... |}`) on `mood` enum variants —
    // canonical enum variant destructuring uses parentheses (`Enum's Variant(x)`).
    if lookup_enum_variant_fields(env, path).is_some() {
        errors.push(type_err(
            format!(
                "Enum variant pattern '{}' must use parentheses `Variant(...)`, not struct braces `{{| ... |}}`. 🎭",
                path.join("'s ")
            ),
            Some(*span),
        ));
        return;
    }

    if let Some(ref sb) = scrut_base {
        match sb {
            HrType::Named(sname) | HrType::Generic(sname, _) => {
                if !struct_pattern_matches_type(env, path, sname) {
                    errors.push(type_err(
                        format!(
                            "Struct pattern '{}' does not match scrutinee type '{}'. Wrong drip! 🎭",
                            path.join("::"),
                            fmt_type(sb)
                        ),
                        Some(*span),
                    ));
                }
            }
            HrType::Void => {}
            other => {
                errors.push(type_err(
                    format!(
                        "Struct pattern '{}' cannot match non-struct type '{}'. 🏗️",
                        path.join("::"),
                        fmt_type(other)
                    ),
                    Some(*span),
                ));
            }
        }
    }

    let target = resolve_struct_pattern_target(env, path, scrut_ty.as_ref());
    let Some(ResolvedStructPattern {
        name: struct_name,
        fields: struct_fields,
        type_subst,
    }) = target
    else {
        errors.push(type_err(
            format!(
                "Unknown struct '{}' in vibe_check pattern. 🔍",
                path.join("::")
            ),
            Some(*span),
        ));
        for (_, fpat) in pat_fields {
            bind_sub(env, fpat, &None, span, errors);
        }
        return;
    };

    for (fname, fpat) in pat_fields {
        let field_ty = struct_fields
            .iter()
            .find(|(n, _)| n == fname)
            .map(|(_, ft)| resolve_type_via_aliases(env, &substitute_type_vars(ft, &type_subst)));
        if field_ty.is_none() {
            errors.push(type_err(
                format!("Struct '{struct_name}' has no field '{fname}' in vibe_check pattern. 🔍"),
                Some(*span),
            ));
        }
        bind_sub(env, fpat, &field_ty, span, errors);
    }
}

/// Qualifies module-local `HrType::Named(n)` references inside module function signatures
/// (e.g. `models::kind_weight(|TicketKind|)` -> `models::kind_weight(|models::TicketKind|)`),
/// preventing collisions when an importing module defines a type with the same short name.
pub(crate) fn qualify_module_type(env: &TypeEnv, ty: &HrType, prefix: &str) -> HrType {
    if prefix.is_empty() {
        return ty.clone();
    }
    match ty {
        HrType::Named(name) if !name.contains("::") => {
            let scoped = format!("{prefix}::{name}");
            if env.lookup_struct(&scoped).is_some() || env.lookup_enum(&scoped).is_some() {
                HrType::Named(scoped)
            } else {
                ty.clone()
            }
        }
        HrType::Generic(name, args) => {
            let qargs: Vec<HrType> = args
                .iter()
                .map(|a| qualify_module_type(env, a, prefix))
                .collect();
            let qname = if !name.contains("::") {
                let scoped = format!("{prefix}::{name}");
                if env.lookup_struct(&scoped).is_some() || env.lookup_enum(&scoped).is_some() {
                    scoped
                } else {
                    name.clone()
                }
            } else {
                name.clone()
            };
            HrType::Generic(qname, qargs)
        }
        HrType::Array(inner) => HrType::Array(Box::new(qualify_module_type(env, inner, prefix))),
        HrType::Option(inner) => HrType::Option(Box::new(qualify_module_type(env, inner, prefix))),
        HrType::Result(ok, err) => HrType::Result(
            Box::new(qualify_module_type(env, ok, prefix)),
            Box::new(qualify_module_type(env, err, prefix)),
        ),
        HrType::HashMap(k, v) => HrType::HashMap(
            Box::new(qualify_module_type(env, k, prefix)),
            Box::new(qualify_module_type(env, v, prefix)),
        ),
        HrType::Tuple(elems) => HrType::Tuple(
            elems
                .iter()
                .map(|e| qualify_module_type(env, e, prefix))
                .collect(),
        ),
        HrType::Ref(inner, lt) => HrType::Ref(
            Box::new(qualify_module_type(env, inner, prefix)),
            lt.clone(),
        ),
        HrType::RefMut(inner, lt) => HrType::RefMut(
            Box::new(qualify_module_type(env, inner, prefix)),
            lt.clone(),
        ),
        HrType::Function(params, ret) => HrType::Function(
            params
                .iter()
                .map(|p| qualify_module_type(env, p, prefix))
                .collect(),
            Box::new(qualify_module_type(env, ret, prefix)),
        ),
        other => other.clone(),
    }
}

/// Qualifies all module-scoped function and method signatures after Pass 1 registers all types.
pub(crate) fn qualify_module_function_signatures(env: &mut TypeEnv, items: &[Item], prefix: &str) {
    for item in items {
        match item {
            Item::Module(m) => {
                let sub = if prefix.is_empty() {
                    m.name.clone()
                } else {
                    format!("{prefix}::{}", m.name)
                };
                qualify_module_function_signatures(env, &m.items, &sub);
            }
            Item::Function(f) if !prefix.is_empty() => {
                let qname = format!("{prefix}::{}", f.name);
                if let Some(sig) = env.lookup_function(&qname).cloned() {
                    let updated = qualify_sig_types(env, &sig, prefix);
                    env.define_function(updated);
                }
            }
            Item::Impl(imp) if !prefix.is_empty() => {
                let raw_tname = super::type_to_name(&imp.target_type);
                let q_tname = if raw_tname.contains("::") {
                    raw_tname.clone()
                } else {
                    format!("{prefix}::{raw_tname}")
                };
                for m in &imp.methods {
                    for target in [&q_tname, &raw_tname] {
                        let mname = format!("{target}::{}", m.name);
                        if let Some(sig) = env.lookup_function(&mname).cloned() {
                            let updated = qualify_sig_types(env, &sig, prefix);
                            env.define_function(updated);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn qualify_sig_types(env: &TypeEnv, sig: &FunctionSig, prefix: &str) -> FunctionSig {
    FunctionSig {
        name: sig.name.clone(),
        params: sig
            .params
            .iter()
            .map(|(n, ty, m, d)| (n.clone(), qualify_module_type(env, ty, prefix), *m, *d))
            .collect(),
        return_type: qualify_module_type(env, &sig.return_type, prefix),
        type_params: sig.type_params.clone(),
        where_clauses: sig.where_clauses.clone(),
    }
}
