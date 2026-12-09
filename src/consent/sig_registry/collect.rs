//! Program-wide declaration table collection and import mirroring passes for `sig_registry`.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

use super::{extract_impl_type_name, FnSig, ProgramDeclTables};
use crate::{
    ast::{types::HrType, Item, Param},
    consent::{
        expr_types::substitute_self_type,
        type_resolution::{
            collect_and_normalize_type_aliases, propagate_alias_plot_armor, resolve_type_scoped,
        },
    },
    rustc_hash::FxHashMap,
};

/// Collects all type aliases, structs, enums, PlotArmor/Crashout markers, qualified function
/// signatures, `lock_in` method signatures, and mirrored `tax` imports in 3 passes.
pub(crate) fn collect_program_decl_tables(items: &[Item]) -> ProgramDeclTables {
    let mut tables = ProgramDeclTables {
        type_aliases: collect_and_normalize_type_aliases(items),
        ..ProgramDeclTables::default()
    };
    collect_types_and_modules(items, "", &mut tables);
    collect_signatures(items, "", &mut tables);
    let prefix_index = ImportPrefixIndex::from_declared(&tables);
    mirror_imported_decls(items, "", &prefix_index, &mut tables);
    propagate_alias_plot_armor(&tables.type_aliases, &mut tables.plot_armor_types);
    tables
}

fn join_scope(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}::{name}")
    }
}

fn param_is_self(param: Option<&Param>) -> bool {
    param.is_some_and(|p| {
        p.name == crate::middle::PARAM_SELF
            || p.name == crate::lexer::token::KW_ME
            || p.ty == HrType::SelfType
            || matches!(&p.ty, HrType::Ref(i, _) | HrType::RefMut(i, _) if **i == HrType::SelfType)
    })
}

fn push_unique_sig(dst: &mut Vec<FnSig>, sig: FnSig) {
    if !dst.contains(&sig) {
        dst.push(sig);
    }
}

fn insert_scoped_entry<V: Clone>(map: &mut FxHashMap<String, V>, prefix: &str, name: &str, val: V) {
    if prefix.is_empty() {
        map.insert(name.to_string(), val);
    } else {
        map.insert(format!("{prefix}::{name}"), val.clone());
        map.entry(name.to_string()).or_insert(val);
    }
}

fn merge_type_params(outer: &[String], inner: &[String]) -> Vec<String> {
    let mut out = outer.to_vec();
    for tp in inner {
        if !out.contains(tp) {
            out.push(tp.clone());
        }
    }
    out
}

fn collect_types_and_modules(items: &[Item], prefix: &str, tables: &mut ProgramDeclTables) {
    let scope = (!prefix.is_empty()).then_some(prefix);
    for item in items {
        match item {
            Item::Struct(s) => {
                let fields: Vec<(String, HrType)> = s
                    .fields
                    .iter()
                    .map(|f| {
                        (
                            f.name.clone(),
                            resolve_type_scoped(&f.ty, &tables.type_aliases, scope),
                        )
                    })
                    .collect();
                insert_scoped_entry(&mut tables.struct_defs, prefix, &s.name, fields);
                if !s.type_params.is_empty() {
                    insert_scoped_entry(
                        &mut tables.struct_type_params,
                        prefix,
                        &s.name,
                        s.type_params.clone(),
                    );
                }
            }
            Item::Enum(e) => {
                let variants: Vec<(String, Vec<HrType>)> = e
                    .variants
                    .iter()
                    .map(|v| {
                        (
                            v.name.clone(),
                            v.fields
                                .iter()
                                .map(|ft| resolve_type_scoped(ft, &tables.type_aliases, scope))
                                .collect(),
                        )
                    })
                    .collect();
                insert_scoped_entry(&mut tables.enum_defs, prefix, &e.name, variants);
                if !e.type_params.is_empty() {
                    insert_scoped_entry(
                        &mut tables.enum_type_params,
                        prefix,
                        &e.name,
                        e.type_params.clone(),
                    );
                }
            }
            Item::Impl(imp) => {
                let resolved_target =
                    resolve_type_scoped(&imp.target_type, &tables.type_aliases, scope);
                if let HrType::Named(ref target_name) | HrType::Generic(ref target_name, _) =
                    resolved_target
                {
                    if imp.trait_name.as_deref() == Some(crate::lexer::token::TRAIT_PLOT_ARMOR) {
                        tables.plot_armor_types.insert(target_name.clone());
                        if !prefix.is_empty() && !target_name.contains("::") {
                            tables
                                .plot_armor_types
                                .insert(format!("{prefix}::{target_name}"));
                        }
                    } else if imp.trait_name.as_deref() == Some(crate::lexer::token::TRAIT_CRASHOUT)
                    {
                        tables.crashout_types.insert(target_name.clone());
                        if !prefix.is_empty() && !target_name.contains("::") {
                            tables
                                .crashout_types
                                .insert(format!("{prefix}::{target_name}"));
                        }
                    }
                }
            }
            Item::Module(m) => {
                let sub = join_scope(prefix, &m.name);
                tables.sigs.known_modules.insert(sub.clone());
                collect_types_and_modules(&m.items, &sub, tables);
            }
            _ => {}
        }
    }
}

fn collect_signatures(items: &[Item], prefix: &str, tables: &mut ProgramDeclTables) {
    let scope = (!prefix.is_empty()).then_some(prefix);
    for item in items {
        match item {
            Item::Function(f) => {
                let params: Vec<HrType> = f
                    .params
                    .iter()
                    .map(|p| resolve_type_scoped(&p.ty, &tables.type_aliases, scope))
                    .collect();
                let ret = f
                    .return_type
                    .as_ref()
                    .map(|rt| resolve_type_scoped(rt, &tables.type_aliases, scope))
                    .unwrap_or_else(|| HrType::Void);
                let key = join_scope(prefix, &f.name);
                tables.sigs.functions.insert(
                    key,
                    FnSig {
                        params,
                        ret,
                        type_params: f.type_params.clone(),
                        is_trait_sig: false,
                        has_self: false,
                        is_public: f.is_public,
                    },
                );
            }
            Item::Enum(e) => {
                let enum_key = join_scope(prefix, &e.name);
                if let Some(variants) = tables.enum_defs.get(&enum_key).cloned() {
                    let ret_ty = if e.type_params.is_empty() {
                        HrType::Named(enum_key.clone())
                    } else {
                        HrType::Generic(
                            enum_key.clone(),
                            e.type_params
                                .iter()
                                .map(|tp| HrType::Named(tp.clone()))
                                .collect(),
                        )
                    };
                    for (vname, vfields) in variants {
                        if vfields.is_empty() {
                            continue;
                        }
                        let sig = FnSig {
                            params: vfields,
                            ret: ret_ty.clone(),
                            type_params: e.type_params.clone(),
                            is_trait_sig: false,
                            has_self: false,
                            is_public: e.is_public,
                        };
                        tables
                            .sigs
                            .functions
                            .insert(format!("{enum_key}::{vname}"), sig.clone());
                        let bare_key = join_scope(prefix, &vname);
                        tables.sigs.functions.entry(bare_key).or_insert(sig);
                    }
                }
            }
            Item::Impl(imp) => {
                let resolved_target =
                    resolve_type_scoped(&imp.target_type, &tables.type_aliases, scope);
                let base_name = extract_impl_type_name(&resolved_target)
                    .or_else(|| extract_impl_type_name(&imp.target_type));
                let local_type_exists = base_name.as_ref().is_some_and(|t| {
                    !prefix.is_empty()
                        && !t.contains("::")
                        && (tables.struct_defs.contains_key(&format!("{prefix}::{t}"))
                            || tables.enum_defs.contains_key(&format!("{prefix}::{t}")))
                });
                for method in &imp.methods {
                    let params: Vec<HrType> = method
                        .params
                        .iter()
                        .map(|p| {
                            resolve_type_scoped(
                                &substitute_self_type(&p.ty, &resolved_target),
                                &tables.type_aliases,
                                scope,
                            )
                        })
                        .collect();
                    let ret = method
                        .return_type
                        .as_ref()
                        .map(|rt| {
                            resolve_type_scoped(
                                &substitute_self_type(rt, &resolved_target),
                                &tables.type_aliases,
                                scope,
                            )
                        })
                        .unwrap_or_else(|| HrType::Void);
                    let sig = FnSig {
                        params,
                        ret,
                        type_params: merge_type_params(&imp.type_params, &method.type_params),
                        is_trait_sig: false,
                        has_self: param_is_self(method.params.first()),
                        is_public: method.is_public,
                    };
                    if let Some(ref tname) = base_name {
                        if !prefix.is_empty() && !tname.contains("::") {
                            let scoped_key = format!("{prefix}::{tname}::{}", method.name);
                            push_unique_sig(
                                tables.sigs.impl_methods.entry(scoped_key).or_default(),
                                sig.clone(),
                            );
                            if !local_type_exists {
                                let top_key = format!("{tname}::{}", method.name);
                                push_unique_sig(
                                    tables.sigs.impl_methods.entry(top_key).or_default(),
                                    sig.clone(),
                                );
                            }
                        } else {
                            let key = format!("{tname}::{}", method.name);
                            push_unique_sig(
                                tables.sigs.impl_methods.entry(key).or_default(),
                                sig.clone(),
                            );
                        }
                    }
                    push_unique_sig(
                        tables
                            .sigs
                            .method_overloads
                            .entry(method.name.clone())
                            .or_default(),
                        sig,
                    );
                }
            }
            Item::Trait(t) => {
                let trait_key = join_scope(prefix, &t.name);
                for method in &t.methods {
                    let params: Vec<HrType> = method
                        .params
                        .iter()
                        .map(|p| resolve_type_scoped(&p.ty, &tables.type_aliases, scope))
                        .collect();
                    let ret = method
                        .return_type
                        .as_ref()
                        .map(|rt| resolve_type_scoped(rt, &tables.type_aliases, scope))
                        .unwrap_or_else(|| HrType::Void);
                    let sig = FnSig {
                        params,
                        ret,
                        type_params: merge_type_params(&t.type_params, &method.type_params),
                        is_trait_sig: true,
                        has_self: param_is_self(method.params.first()),
                        is_public: t.is_public,
                    };
                    push_unique_sig(
                        tables
                            .sigs
                            .impl_methods
                            .entry(format!("{trait_key}::{}", method.name))
                            .or_default(),
                        sig.clone(),
                    );
                    push_unique_sig(
                        tables
                            .sigs
                            .method_overloads
                            .entry(method.name.clone())
                            .or_default(),
                        sig,
                    );
                }
            }
            Item::ExternBlock(eb) => {
                for decl in &eb.declarations {
                    let params: Vec<HrType> = decl
                        .params
                        .iter()
                        .map(|p| resolve_type_scoped(&p.ty, &tables.type_aliases, scope))
                        .collect();
                    let ret = decl
                        .return_type
                        .as_ref()
                        .map(|rt| resolve_type_scoped(rt, &tables.type_aliases, scope))
                        .unwrap_or_else(|| HrType::Void);
                    let sig = FnSig {
                        params,
                        ret,
                        type_params: Vec::new(),
                        is_trait_sig: false,
                        has_self: false,
                        is_public: eb.is_public,
                    };
                    if prefix.is_empty() {
                        tables.sigs.functions.insert(decl.name.clone(), sig);
                    } else {
                        tables
                            .sigs
                            .functions
                            .insert(format!("{prefix}::{}", decl.name), sig.clone());
                        tables
                            .sigs
                            .functions
                            .entry(decl.name.clone())
                            .or_insert(sig);
                    }
                }
            }
            Item::Module(m) => {
                let sub = join_scope(prefix, &m.name);
                collect_signatures(&m.items, &sub, tables);
            }
            _ => {}
        }
    }
}

/// Immutable module-prefix index built once from declared symbols before import mirroring.
/// Prevents O(I * F) full-table scans and prevents transitive re-mirroring of imported aliases.
#[derive(Default)]
struct ImportPrefixIndex {
    public_functions: FxHashMap<String, Vec<String>>,
    impl_methods: FxHashMap<String, Vec<String>>,
    struct_defs: FxHashMap<String, Vec<String>>,
    enum_defs: FxHashMap<String, Vec<String>>,
    struct_type_params: FxHashMap<String, Vec<String>>,
    enum_type_params: FxHashMap<String, Vec<String>>,
    known_modules: FxHashMap<String, Vec<String>>,
}

struct MirrorKeyRef<'a> {
    full_key: &'a str,
    short_name: &'a str,
}

struct MirroredEntry<V> {
    dest: String,
    value: V,
}

fn index_key_prefixes(index: &mut FxHashMap<String, Vec<String>>, key: &str) {
    let mut search_from = 0usize;
    while let Some(rel) = key[search_from..].find("::") {
        let boundary = search_from + rel;
        if boundary > 0 {
            let pfx = &key[..boundary];
            match index.get_mut(pfx) {
                Some(list) => list.push(key.to_string()),
                None => {
                    index.insert(pfx.to_string(), alloc::vec![key.to_string()]);
                }
            }
        }
        search_from = boundary + 2;
    }
}

impl ImportPrefixIndex {
    fn from_declared(tables: &ProgramDeclTables) -> Self {
        let mut idx = Self::default();
        for (k, sig) in &tables.sigs.functions {
            if sig.is_public {
                index_key_prefixes(&mut idx.public_functions, k);
            }
        }
        for k in tables.sigs.impl_methods.keys() {
            index_key_prefixes(&mut idx.impl_methods, k);
        }
        for k in tables.struct_defs.keys() {
            index_key_prefixes(&mut idx.struct_defs, k);
        }
        for k in tables.enum_defs.keys() {
            index_key_prefixes(&mut idx.enum_defs, k);
        }
        for k in tables.struct_type_params.keys() {
            index_key_prefixes(&mut idx.struct_type_params, k);
        }
        for k in tables.enum_type_params.keys() {
            index_key_prefixes(&mut idx.enum_type_params, k);
        }
        for k in &tables.sigs.known_modules {
            index_key_prefixes(&mut idx.known_modules, k);
        }
        idx
    }
}

fn collect_mirror_keys<'a>(
    index: &'a FxHashMap<String, Vec<String>>,
    full_path: &str,
    scoped_path: Option<&str>,
) -> Vec<MirrorKeyRef<'a>> {
    let mut out = Vec::new();
    let scoped_with_sep = scoped_path.map(|sp| format!("{sp}::"));
    if let (Some(sp), Some(ref sp_sep)) = (scoped_path, &scoped_with_sep) {
        if let Some(keys) = index.get(sp) {
            for k in keys {
                if let Some(short_name) = k.strip_prefix(sp_sep.as_str()) {
                    out.push(MirrorKeyRef {
                        full_key: k.as_str(),
                        short_name,
                    });
                }
            }
        }
    }
    let full_with_sep = format!("{full_path}::");
    if let Some(keys) = index.get(full_path) {
        for k in keys {
            if let Some(ref sp_sep) = scoped_with_sep {
                if k.starts_with(sp_sep.as_str()) {
                    continue;
                }
            }
            if let Some(short_name) = k.strip_prefix(full_with_sep.as_str()) {
                out.push(MirrorKeyRef {
                    full_key: k.as_str(),
                    short_name,
                });
            }
        }
    }
    out
}

fn build_mirrored_dest(prefix: &str, alias: Option<&str>, short: &str) -> String {
    match alias {
        Some(a) => {
            let aliased = format!("{a}::{short}");
            join_scope(prefix, &aliased)
        }
        None => join_scope(prefix, short),
    }
}

fn mirror_imported_decls(
    items: &[Item],
    prefix: &str,
    index: &ImportPrefixIndex,
    tables: &mut ProgramDeclTables,
) {
    for item in items {
        match item {
            Item::Import(imp) => {
                let full_path = imp.path.join("::");
                let scoped_path = (!prefix.is_empty()).then(|| format!("{prefix}::{full_path}"));
                let scoped_ref = scoped_path.as_deref();
                let alias = imp.alias.as_deref();

                // Direct function import (`tax sub::pick` / `tax sub::pick as p`).
                let direct_fn = (!prefix.is_empty())
                    .then(|| tables.sigs.functions.get(&format!("{prefix}::{full_path}")))
                    .flatten()
                    .or_else(|| tables.sigs.functions.get(&full_path))
                    .cloned();
                if let Some(sig) = direct_fn {
                    let short = imp
                        .alias
                        .clone()
                        .or_else(|| imp.path.last().cloned())
                        .unwrap_or_else(|| full_path.clone());
                    tables
                        .sigs
                        .functions
                        .insert(join_scope(prefix, &short), sig);
                }

                // Module function imports (`tax sub` / `tax sub as s`) via O(|mod|) prefix index.
                let mut fn_adds: Vec<MirroredEntry<FnSig>> = Vec::new();
                for key_ref in collect_mirror_keys(&index.public_functions, &full_path, scoped_ref)
                {
                    if let Some(sig) = tables.sigs.functions.get(key_ref.full_key) {
                        fn_adds.push(MirroredEntry {
                            dest: build_mirrored_dest(prefix, alias, key_ref.short_name),
                            value: sig.clone(),
                        });
                    }
                }
                for entry in fn_adds {
                    tables.sigs.functions.insert(entry.dest, entry.value);
                }

                // Impl method imports (`sub::BoxStr::fetch` -> `BoxStr::fetch` / `s::BoxStr::fetch`).
                let mut impl_adds: Vec<MirroredEntry<Vec<FnSig>>> = Vec::new();
                for key_ref in collect_mirror_keys(&index.impl_methods, &full_path, scoped_ref) {
                    if let Some(sigs) = tables.sigs.impl_methods.get(key_ref.full_key) {
                        impl_adds.push(MirroredEntry {
                            dest: build_mirrored_dest(prefix, alias, key_ref.short_name),
                            value: sigs.clone(),
                        });
                    }
                }
                for entry in impl_adds {
                    let slot = tables.sigs.impl_methods.entry(entry.dest).or_default();
                    for sig in entry.value {
                        push_unique_sig(slot, sig);
                    }
                }

                // Struct, enum, generic param, and known module mirroring via O(|mod|) prefix index.
                mirror_map_entries_indexed(
                    &mut tables.struct_defs,
                    &index.struct_defs,
                    &full_path,
                    scoped_ref,
                    alias,
                    prefix,
                );
                mirror_map_entries_indexed(
                    &mut tables.enum_defs,
                    &index.enum_defs,
                    &full_path,
                    scoped_ref,
                    alias,
                    prefix,
                );
                mirror_map_entries_indexed(
                    &mut tables.struct_type_params,
                    &index.struct_type_params,
                    &full_path,
                    scoped_ref,
                    alias,
                    prefix,
                );
                mirror_map_entries_indexed(
                    &mut tables.enum_type_params,
                    &index.enum_type_params,
                    &full_path,
                    scoped_ref,
                    alias,
                    prefix,
                );
                let mut mod_adds: Vec<String> =
                    collect_mirror_keys(&index.known_modules, &full_path, scoped_ref)
                        .into_iter()
                        .map(|key_ref| build_mirrored_dest(prefix, alias, key_ref.short_name))
                        .collect();
                if let Some(a) = alias {
                    mod_adds.push(join_scope(prefix, a));
                }
                for m in mod_adds {
                    tables.sigs.known_modules.insert(m);
                }
            }
            Item::Module(m) => {
                let sub = join_scope(prefix, &m.name);
                mirror_imported_decls(&m.items, &sub, index, tables);
            }
            _ => {}
        }
    }
}

fn mirror_map_entries_indexed<V: Clone>(
    map: &mut FxHashMap<String, V>,
    index: &FxHashMap<String, Vec<String>>,
    full_path: &str,
    scoped_path: Option<&str>,
    alias: Option<&str>,
    prefix: &str,
) {
    let mut adds: Vec<MirroredEntry<V>> = Vec::new();
    for key_ref in collect_mirror_keys(index, full_path, scoped_path) {
        if let Some(val) = map.get(key_ref.full_key) {
            adds.push(MirroredEntry {
                dest: build_mirrored_dest(prefix, alias, key_ref.short_name),
                value: val.clone(),
            });
        }
    }
    for entry in adds {
        map.entry(entry.dest).or_insert(entry.value);
    }
}
