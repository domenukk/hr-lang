//! Shared `#![no_std]`-clean (`core` + `alloc`) type-alias expansion, generic parameter
//! substitution, aggregate reference inspection, and `&jk` out-slot analysis used by both
//! `consent` and `borrow_checker`.

mod queries;

use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec::Vec,
};

pub(crate) use queries::*;

use crate::{
    ast::{
        types::{HrType, Lifetime},
        Item, Pattern,
    },
    rustc_hash::{FxHashMap, FxHashSet},
};

pub(crate) type AliasMap = FxHashMap<String, HrType>;
pub(crate) type StructMap = FxHashMap<String, Vec<(String, HrType)>>;
pub(crate) type EnumMap = FxHashMap<String, Vec<(String, Vec<HrType>)>>;
pub(crate) type TypeParamMap = FxHashMap<String, Vec<String>>;

/// Borrowed scope-aware type lookup tables shared by `type_resolution`, `sig_registry`, `consent`,
/// and `borrow_checker`.
#[derive(Clone, Copy)]
pub(crate) struct TypeQueryCtx<'a> {
    pub(crate) aliases: &'a AliasMap,
    pub(crate) structs: &'a StructMap,
    pub(crate) enums: &'a EnumMap,
    pub(crate) struct_type_params: &'a TypeParamMap,
    pub(crate) enum_type_params: &'a TypeParamMap,
    pub(crate) generic_type_params: &'a FxHashSet<String>,
    pub(crate) module_scope: Option<&'a str>,
}

impl<'a> TypeQueryCtx<'a> {
    fn lookup_scoped_map<V>(&self, map: &'a FxHashMap<String, V>, name: &str) -> Option<&'a V> {
        if !name.contains("::") {
            if let Some(scope) = self.module_scope.filter(|s| !s.is_empty()) {
                let scoped = format!("{scope}::{name}");
                if let Some(v) = map.get(&scoped) {
                    return Some(v);
                }
            }
        }
        map.get(name)
    }

    pub(crate) fn lookup_struct(&self, name: &str) -> Option<&'a Vec<(String, HrType)>> {
        self.lookup_scoped_map(self.structs, name)
    }

    pub(crate) fn lookup_enum(&self, name: &str) -> Option<&'a Vec<(String, Vec<HrType>)>> {
        self.lookup_scoped_map(self.enums, name)
    }

    pub(crate) fn lookup_struct_type_params(&self, name: &str) -> Option<&'a Vec<String>> {
        self.lookup_scoped_map(self.struct_type_params, name)
    }

    pub(crate) fn lookup_enum_type_params(&self, name: &str) -> Option<&'a Vec<String>> {
        self.lookup_scoped_map(self.enum_type_params, name)
    }

    #[inline]
    pub(crate) fn is_generic_type_param(&self, name: &str) -> bool {
        self.generic_type_params.contains(name)
    }

    /// Resolves `struct_name`'s `field` type, substituting generic `type_args` when present.
    pub(crate) fn lookup_struct_field_resolved(
        &self,
        struct_name: &str,
        type_args: &[HrType],
        field: &str,
    ) -> Option<HrType> {
        let fields = self.lookup_struct(struct_name)?;
        let (_, fty) = fields.iter().find(|(fname, _)| fname == field)?;
        let instantiated = if !type_args.is_empty() {
            if let Some(tparams) = self.lookup_struct_type_params(struct_name) {
                substitute_type_params(fty, tparams, type_args)
            } else {
                fty.clone()
            }
        } else {
            fty.clone()
        };
        Some(resolve_type_scoped(
            &instantiated,
            self.aliases,
            self.module_scope,
        ))
    }

    /// Infers `HrType::Generic(name, args)` for a generic `StructLit` from its field expression types.
    pub(crate) fn infer_struct_lit_type(
        &self,
        name: &str,
        field_types: &[(&str, HrType)],
    ) -> HrType {
        let Some(tparams) = self
            .lookup_struct_type_params(name)
            .filter(|ps| !ps.is_empty())
        else {
            return HrType::Named(name.to_string());
        };
        let Some(decl_fields) = self.lookup_struct(name) else {
            return HrType::Named(name.to_string());
        };
        let mut bindings: FxHashMap<&str, HrType> = FxHashMap::default();
        for (fname, actual_ty) in field_types {
            if let Some((_, decl_ty)) = decl_fields.iter().find(|(df, _)| df == fname) {
                bind_generic_param_types(decl_ty, actual_ty, tparams, &mut bindings);
            }
        }
        let args: Vec<HrType> = tparams
            .iter()
            .map(|tp| HrType::or_void(bindings.get(tp.as_str()).cloned()))
            .collect();
        HrType::Generic(name.to_string(), args)
    }
}

fn bind_generic_param_types<'a>(
    pattern: &'a HrType,
    actual: &HrType,
    tparams: &[String],
    out: &mut FxHashMap<&'a str, HrType>,
) {
    match (pattern, actual) {
        (HrType::Named(n), _) if tparams.iter().any(|tp| tp == n) => {
            out.entry(n.as_str()).or_insert_with(|| actual.clone());
        }
        (HrType::Ref(p, _), HrType::Ref(a, _))
        | (HrType::RefMut(p, _), HrType::RefMut(a, _))
        | (HrType::Array(p), HrType::Array(a))
        | (HrType::Option(p), HrType::Option(a)) => bind_generic_param_types(p, a, tparams, out),
        (HrType::Result(pa, pb), HrType::Result(aa, ab))
        | (HrType::HashMap(pa, pb), HrType::HashMap(aa, ab)) => {
            bind_generic_param_types(pa, aa, tparams, out);
            bind_generic_param_types(pb, ab, tparams, out);
        }
        (HrType::Tuple(ps), HrType::Tuple(as_)) => {
            for (p, a) in ps.iter().zip(as_.iter()) {
                bind_generic_param_types(p, a, tparams, out);
            }
        }
        (HrType::Generic(pn, ps), HrType::Generic(an, as_)) if pn == an => {
            for (p, a) in ps.iter().zip(as_.iter()) {
                bind_generic_param_types(p, a, tparams, out);
            }
        }
        _ => {}
    }
}

/// Substitutes named generic type parameters `params[i]` with `args[i]` recursively.
pub(crate) fn substitute_type_params(ty: &HrType, params: &[String], args: &[HrType]) -> HrType {
    if params.is_empty() || args.is_empty() {
        return ty.clone();
    }
    match ty {
        HrType::Named(n) => params
            .iter()
            .position(|p| p == n)
            .and_then(|idx| args.get(idx))
            .cloned()
            .unwrap_or_else(|| ty.clone()),
        HrType::Ref(inner, lt) => HrType::Ref(
            Box::new(substitute_type_params(inner, params, args)),
            lt.clone(),
        ),
        HrType::RefMut(inner, lt) => HrType::RefMut(
            Box::new(substitute_type_params(inner, params, args)),
            lt.clone(),
        ),
        HrType::Array(inner) => {
            HrType::Array(Box::new(substitute_type_params(inner, params, args)))
        }
        HrType::Option(inner) => {
            HrType::Option(Box::new(substitute_type_params(inner, params, args)))
        }
        HrType::Result(ok, err) => HrType::Result(
            Box::new(substitute_type_params(ok, params, args)),
            Box::new(substitute_type_params(err, params, args)),
        ),
        HrType::HashMap(k, v) => HrType::HashMap(
            Box::new(substitute_type_params(k, params, args)),
            Box::new(substitute_type_params(v, params, args)),
        ),
        HrType::Tuple(elems) => HrType::Tuple(
            elems
                .iter()
                .map(|e| substitute_type_params(e, params, args))
                .collect(),
        ),
        HrType::Function(ps, ret) => HrType::Function(
            ps.iter()
                .map(|p| substitute_type_params(p, params, args))
                .collect(),
            Box::new(substitute_type_params(ret, params, args)),
        ),
        HrType::Generic(name, gargs) => HrType::Generic(
            name.clone(),
            gargs
                .iter()
                .map(|a| substitute_type_params(a, params, args))
                .collect(),
        ),
        other => other.clone(),
    }
}

pub(super) const MAX_ALIAS_DEPTH: usize = 32;

/// Collects all `Item::TypeAlias` declarations (both module-qualified and unqualified) and mirrors
/// `Item::Import` aliases across `items`, then normalizes every alias target cycle-safely.
pub(crate) fn collect_and_normalize_type_aliases(items: &[Item]) -> AliasMap {
    let mut aliases = AliasMap::default();
    collect_aliases_with_prefix(items, "", &mut aliases);
    mirror_imported_aliases(items, "", &mut aliases);
    normalize_alias_map(&mut aliases);
    aliases
}

fn collect_aliases_with_prefix(items: &[Item], prefix: &str, aliases: &mut AliasMap) {
    for item in items {
        match item {
            Item::TypeAlias { name, target, .. } => {
                if prefix.is_empty() {
                    aliases.insert(name.clone(), target.clone());
                } else {
                    let qualified = format!("{prefix}::{name}");
                    aliases.insert(qualified, target.clone());
                    aliases
                        .entry(name.clone())
                        .or_insert_with(|| target.clone());
                }
            }
            Item::Module(m) => {
                let sub = if prefix.is_empty() {
                    m.name.clone()
                } else {
                    format!("{prefix}::{}", m.name)
                };
                collect_aliases_with_prefix(&m.items, &sub, aliases);
            }
            _ => {}
        }
    }
}

fn mirror_imported_aliases(items: &[Item], prefix: &str, aliases: &mut AliasMap) {
    for item in items {
        match item {
            Item::Import(imp) => {
                let full_path = imp.path.join("::");
                let prefix_search = format!("{full_path}::");
                let mut additions: Vec<(String, HrType)> = Vec::new();
                if let Some(direct) = aliases.get(&full_path).cloned() {
                    let short = imp
                        .alias
                        .clone()
                        .or_else(|| imp.path.last().cloned())
                        .unwrap_or_else(|| full_path.clone());
                    let dst = if prefix.is_empty() {
                        short
                    } else {
                        format!("{prefix}::{short}")
                    };
                    additions.push((dst, direct));
                }
                for (k, v) in aliases.iter() {
                    if let Some(short) = k.strip_prefix(&prefix_search) {
                        let imported = match imp.alias.as_deref() {
                            Some(a) => format!("{a}::{short}"),
                            None => short.to_string(),
                        };
                        let dst = if prefix.is_empty() {
                            imported
                        } else {
                            format!("{prefix}::{imported}")
                        };
                        additions.push((dst, v.clone()));
                    }
                }
                for (k, v) in additions {
                    aliases.entry(k).or_insert(v);
                }
            }
            Item::Module(m) => {
                let sub = if prefix.is_empty() {
                    m.name.clone()
                } else {
                    format!("{prefix}::{}", m.name)
                };
                mirror_imported_aliases(&m.items, &sub, aliases);
            }
            _ => {}
        }
    }
}

pub(crate) fn lookup_alias_scoped<'a>(
    aliases: &'a AliasMap,
    module_scope: Option<&str>,
    name: &str,
) -> Option<(&'a str, &'a HrType)> {
    if aliases.is_empty() {
        return None;
    }
    if let Some(mut scope) = module_scope.filter(|s| !s.is_empty()) {
        loop {
            let scoped_key = format!("{scope}::{name}");
            if let Some((k, v)) = aliases.get_key_value(scoped_key.as_str()) {
                return Some((k.as_str(), v));
            }
            match scope.rsplit_once("::") {
                Some((parent, _)) => scope = parent,
                None => break,
            }
        }
    }
    aliases.get_key_value(name).map(|(k, v)| (k.as_str(), v))
}

#[inline]
fn type_needs_resolution(ty: &HrType, aliases: &AliasMap, module_scope: Option<&str>) -> bool {
    match ty {
        HrType::Named(name) => lookup_alias_scoped(aliases, module_scope, name).is_some(),
        HrType::Generic(name, args) => {
            matches!(name.as_str(), "Option" | "Result" | "HashMap" | "Array")
                || lookup_alias_scoped(aliases, module_scope, name).is_some()
                || args
                    .iter()
                    .any(|a| type_needs_resolution(a, aliases, module_scope))
        }
        HrType::Ref(inner, _)
        | HrType::RefMut(inner, _)
        | HrType::Array(inner)
        | HrType::Option(inner) => type_needs_resolution(inner, aliases, module_scope),
        HrType::Result(a, b) | HrType::HashMap(a, b) => {
            type_needs_resolution(a, aliases, module_scope)
                || type_needs_resolution(b, aliases, module_scope)
        }
        HrType::Tuple(elems) => elems
            .iter()
            .any(|e| type_needs_resolution(e, aliases, module_scope)),
        HrType::Function(params, ret) => {
            params
                .iter()
                .any(|p| type_needs_resolution(p, aliases, module_scope))
                || type_needs_resolution(ret, aliases, module_scope)
        }
        _ => false,
    }
}

/// Expands `aka` type aliases and built-in generic wrappers (`Option[T]`, `Result[T, E]`,
/// `HashMap[K, V]`, `Array[T]`) recursively with cycle and depth guards.
#[inline]
pub(crate) fn resolve_type_scoped(
    ty: &HrType,
    aliases: &AliasMap,
    module_scope: Option<&str>,
) -> HrType {
    if !type_needs_resolution(ty, aliases, module_scope) {
        return ty.clone();
    }
    let mut visited = FxHashSet::default();
    resolve_type_inner(ty, aliases, module_scope, &mut visited, 0)
}

fn resolve_type_inner<'a>(
    ty: &HrType,
    aliases: &'a AliasMap,
    module_scope: Option<&'a str>,
    visited: &mut FxHashSet<&'a str>,
    depth: usize,
) -> HrType {
    if depth > MAX_ALIAS_DEPTH {
        return ty.clone();
    }
    match ty {
        HrType::Named(name) => {
            let Some((canon_key, target)) = lookup_alias_scoped(aliases, module_scope, name) else {
                return ty.clone();
            };
            if !visited.insert(canon_key) {
                return ty.clone();
            }
            let target_scope = canon_key.rsplit_once("::").map(|(m, _)| m).or(module_scope);
            let resolved = resolve_type_inner(target, aliases, target_scope, visited, depth + 1);
            visited.remove(canon_key);
            resolved
        }
        HrType::Generic(name, args) => {
            let resolved_args: Vec<HrType> = args
                .iter()
                .map(|a| resolve_type_inner(a, aliases, module_scope, visited, depth + 1))
                .collect();
            match name.as_str() {
                "Option" if resolved_args.len() == 1 => {
                    HrType::Option(Box::new(resolved_args[0].clone()))
                }
                "Result" if resolved_args.len() == 2 => HrType::Result(
                    Box::new(resolved_args[0].clone()),
                    Box::new(resolved_args[1].clone()),
                ),
                "HashMap" if resolved_args.len() == 2 => HrType::HashMap(
                    Box::new(resolved_args[0].clone()),
                    Box::new(resolved_args[1].clone()),
                ),
                "Array" if resolved_args.len() == 1 => {
                    HrType::Array(Box::new(resolved_args[0].clone()))
                }
                _ => HrType::Generic(name.clone(), resolved_args),
            }
        }
        HrType::Ref(inner, lt) => HrType::Ref(
            Box::new(resolve_type_inner(
                inner,
                aliases,
                module_scope,
                visited,
                depth + 1,
            )),
            lt.clone(),
        ),
        HrType::RefMut(inner, lt) => HrType::RefMut(
            Box::new(resolve_type_inner(
                inner,
                aliases,
                module_scope,
                visited,
                depth + 1,
            )),
            lt.clone(),
        ),
        HrType::Array(inner) => HrType::Array(Box::new(resolve_type_inner(
            inner,
            aliases,
            module_scope,
            visited,
            depth + 1,
        ))),
        HrType::Option(inner) => HrType::Option(Box::new(resolve_type_inner(
            inner,
            aliases,
            module_scope,
            visited,
            depth + 1,
        ))),
        HrType::Result(ok, err) => HrType::Result(
            Box::new(resolve_type_inner(
                ok,
                aliases,
                module_scope,
                visited,
                depth + 1,
            )),
            Box::new(resolve_type_inner(
                err,
                aliases,
                module_scope,
                visited,
                depth + 1,
            )),
        ),
        HrType::HashMap(k, v) => HrType::HashMap(
            Box::new(resolve_type_inner(
                k,
                aliases,
                module_scope,
                visited,
                depth + 1,
            )),
            Box::new(resolve_type_inner(
                v,
                aliases,
                module_scope,
                visited,
                depth + 1,
            )),
        ),
        HrType::Tuple(elems) => HrType::Tuple(
            elems
                .iter()
                .map(|e| resolve_type_inner(e, aliases, module_scope, visited, depth + 1))
                .collect(),
        ),
        HrType::Function(params, ret) => HrType::Function(
            params
                .iter()
                .map(|p| resolve_type_inner(p, aliases, module_scope, visited, depth + 1))
                .collect(),
            Box::new(resolve_type_inner(
                ret,
                aliases,
                module_scope,
                visited,
                depth + 1,
            )),
        ),
        other => other.clone(),
    }
}

pub(crate) fn normalize_alias_map(aliases: &mut AliasMap) {
    if aliases.is_empty() {
        return;
    }
    let snapshot = aliases.clone();
    for (key, val) in aliases.iter_mut() {
        let scope = key.rsplit_once("::").map(|(m, _)| m);
        *val = resolve_type_scoped(val, &snapshot, scope);
    }
}

/// Propagates `PlotArmor` (`Copy`) across chained `aka` aliases to a fixed point.
pub(crate) fn propagate_alias_plot_armor(
    aliases: &AliasMap,
    plot_armor_types: &mut FxHashSet<String>,
) {
    if aliases.is_empty() {
        return;
    }
    let max_iters = aliases.len() + 1;
    for _ in 0..max_iters {
        let mut changed = false;
        for (alias_name, target) in aliases {
            if plot_armor_types.contains(alias_name) {
                continue;
            }
            if type_has_plot_armor_full(target, aliases, plot_armor_types) {
                plot_armor_types.insert(alias_name.clone());
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

pub(crate) fn type_has_plot_armor_full(
    ty: &HrType,
    aliases: &AliasMap,
    plot_armor_types: &FxHashSet<String>,
) -> bool {
    fn visit<'a>(
        ty: &'a HrType,
        aliases: &'a AliasMap,
        plot_armor: &FxHashSet<String>,
        seen: &mut FxHashSet<&'a str>,
    ) -> bool {
        if crate::types::has_plot_armor(ty) {
            return true;
        }
        match ty {
            HrType::Named(name) => {
                if plot_armor.contains(name) {
                    return true;
                }
                if let Some((key, target)) = lookup_alias_scoped(aliases, None, name) {
                    return seen.insert(key) && visit(target, aliases, plot_armor, seen);
                }
                false
            }
            HrType::Tuple(elems) => elems
                .iter()
                .all(|elem| visit(elem, aliases, plot_armor, seen)),
            _ => false,
        }
    }
    if crate::types::has_plot_armor(ty) {
        return true;
    }
    let mut seen = FxHashSet::default();
    visit(ty, aliases, plot_armor_types, &mut seen)
}

/// Collects explicit `@tenure` annotations inside `ty` across type aliases (cycle-safe).
pub(crate) fn collect_type_tenures_with_aliases(
    ty: &HrType,
    aliases: &AliasMap,
    module_scope: Option<&str>,
    out: &mut Vec<Lifetime>,
) {
    fn visit<'a>(
        ty: &'a HrType,
        aliases: &'a AliasMap,
        scope: Option<&'a str>,
        seen: &mut FxHashSet<&'a str>,
        out: &mut Vec<Lifetime>,
    ) {
        match ty {
            HrType::Ref(inner, lt) | HrType::RefMut(inner, lt) => {
                if let Some(l) = lt {
                    if !out.iter().any(|ex| ex.name == l.name) {
                        out.push(l.clone());
                    }
                }
                visit(inner, aliases, scope, seen, out);
            }
            HrType::Array(inner) | HrType::Option(inner) => visit(inner, aliases, scope, seen, out),
            HrType::Tuple(types) => {
                for t in types {
                    visit(t, aliases, scope, seen, out);
                }
            }
            HrType::HashMap(k, v) | HrType::Result(k, v) => {
                visit(k, aliases, scope, seen, out);
                visit(v, aliases, scope, seen, out);
            }
            HrType::Function(params, ret) => {
                for p in params {
                    visit(p, aliases, scope, seen, out);
                }
                visit(ret, aliases, scope, seen, out);
            }
            HrType::Generic(_, args) => {
                for arg in args {
                    visit(arg, aliases, scope, seen, out);
                }
            }
            HrType::Named(name) => {
                if let Some((key, target)) = lookup_alias_scoped(aliases, scope, name) {
                    if seen.insert(key) {
                        let next_scope = key.rsplit_once("::").map(|(m, _)| m).or(scope);
                        visit(target, aliases, next_scope, seen, out);
                    }
                }
            }
            _ => {}
        }
    }
    let mut seen = FxHashSet::default();
    visit(ty, aliases, module_scope, &mut seen, out);
}

/// Resolves variant payload types for `Pattern::Variant` given a scrutinee type and enum maps.
pub(crate) fn lookup_variant_payload_types(
    scrut_ty: Option<&HrType>,
    variant_path: &[String],
    aliases: &AliasMap,
    enums: &EnumMap,
    enum_type_params: &TypeParamMap,
) -> Option<Vec<HrType>> {
    let vname = variant_path.last()?;
    if let Some(mut sty) = scrut_ty.map(|t| resolve_type_scoped(t, aliases, None)) {
        while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = sty {
            sty = resolve_type_scoped(&inner, aliases, None);
        }
        match sty {
            HrType::Generic(ename, args) => {
                if let Some(vars) = enums.get(&ename) {
                    if let Some((_, fields)) = vars.iter().find(|(vn, _)| vn == vname) {
                        if let Some(tparams) = enum_type_params.get(&ename) {
                            return Some(
                                fields
                                    .iter()
                                    .map(|f| substitute_type_params(f, tparams, &args))
                                    .collect(),
                            );
                        }
                        return Some(fields.clone());
                    }
                }
            }
            HrType::Named(ename) => {
                if let Some(vars) = enums.get(&ename) {
                    if let Some((_, fields)) = vars.iter().find(|(vn, _)| vn == vname) {
                        return Some(fields.clone());
                    }
                }
            }
            _ => {}
        }
    }
    if variant_path.len() >= 2 {
        let ename = variant_path[..variant_path.len() - 1].join("::");
        if let Some(vars) = enums.get(&ename) {
            if let Some((_, fields)) = vars.iter().find(|(vn, _)| vn == vname) {
                return Some(fields.clone());
            }
        }
    }
    for vars in enums.values() {
        if let Some((_, fields)) = vars.iter().find(|(vn, _)| vn == vname) {
            return Some(fields.clone());
        }
    }
    None
}

/// Walks a `Pattern` alongside an optional resolved scrutinee `HrType`, invoking `on_ident` for
/// every `Pattern::Ident` binding with its resolved payload type (if known).
pub(crate) fn walk_typed_pattern<F>(
    pat: &Pattern,
    scrut_ty: Option<&HrType>,
    aliases: &AliasMap,
    enums: &EnumMap,
    enum_type_params: &TypeParamMap,
    on_ident: &mut F,
) where
    F: FnMut(&str, Option<HrType>),
{
    let resolved = scrut_ty.map(|t| {
        let mut cur = resolve_type_scoped(t, aliases, None);
        while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = cur {
            cur = resolve_type_scoped(&inner, aliases, None);
        }
        cur
    });
    match pat {
        Pattern::Ident(name) => {
            if name == "_" {
                return;
            }
            let is_unit_variant = match &resolved {
                Some(HrType::Named(ename) | HrType::Generic(ename, _)) => enums
                    .get(ename)
                    .is_some_and(|vars| vars.iter().any(|(vn, fs)| vn == name && fs.is_empty())),
                _ => false,
            };
            if !is_unit_variant {
                on_ident(
                    name,
                    scrut_ty.map(|t| resolve_type_scoped(t, aliases, None)),
                );
            }
        }
        Pattern::Some(inner) => {
            let elem = match &resolved {
                Some(HrType::Option(e)) => Some(e.as_ref()),
                Some(HrType::Generic(n, args)) if n == "Option" => args.first(),
                _ => None,
            };
            walk_typed_pattern(inner, elem, aliases, enums, enum_type_params, on_ident);
        }
        Pattern::Ok(inner) => {
            let ok_ty = match &resolved {
                Some(HrType::Result(ok, _)) => Some(ok.as_ref()),
                Some(HrType::Generic(n, args)) if n == "Result" => args.first(),
                _ => None,
            };
            walk_typed_pattern(inner, ok_ty, aliases, enums, enum_type_params, on_ident);
        }
        Pattern::Err(inner) => {
            let err_ty = match &resolved {
                Some(HrType::Result(_, err)) => Some(err.as_ref()),
                Some(HrType::Generic(n, args)) if n == "Result" => args.get(1),
                _ => None,
            };
            walk_typed_pattern(inner, err_ty, aliases, enums, enum_type_params, on_ident);
        }
        Pattern::Tuple(ps) => {
            let elems = match &resolved {
                Some(HrType::Tuple(ts)) => Some(ts.as_slice()),
                _ => None,
            };
            for (i, p) in ps.iter().enumerate() {
                walk_typed_pattern(
                    p,
                    elems.and_then(|ts| ts.get(i)),
                    aliases,
                    enums,
                    enum_type_params,
                    on_ident,
                );
            }
        }
        Pattern::Variant { path, bindings } => {
            let fields =
                lookup_variant_payload_types(scrut_ty, path, aliases, enums, enum_type_params);
            for (i, p) in bindings.iter().enumerate() {
                walk_typed_pattern(
                    p,
                    fields.as_ref().and_then(|fs| fs.get(i)),
                    aliases,
                    enums,
                    enum_type_params,
                    on_ident,
                );
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, p) in fields {
                walk_typed_pattern(p, None, aliases, enums, enum_type_params, on_ident);
            }
        }
        Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
    }
}
