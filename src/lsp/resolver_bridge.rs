//! Cross-module `tax` and `@include` resolution helpers for the HR-Lang LSP server.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use tower_lsp::lsp_types::{Location, Position, Range, Url};

use super::ast_spans::mark_items_spans_imported;
pub(super) use super::ast_spans::{is_imported_span, is_resolved_import_used};
use crate::{
    ast::{ImportDecl, Item, ModuleDecl, Program},
    error::{ErrorKind, HrError},
    resolver::{expand_includes_and_builtins, Resolver},
    span::Span,
};

/// Extracts the local parent directory of an LSP document `Url`, if it exists on disk.
pub(super) fn uri_parent_dir(uri: Option<&Url>) -> Option<PathBuf> {
    let file_path = match uri?.to_file_path() {
        Ok(path) => path,
        Err(_non_file_uri) => return None,
    };
    let base_dir = file_path.parent()?.to_path_buf();
    base_dir.is_dir().then_some(base_dir)
}

/// Resolves `@include` directives and `tax` module imports relative to `uri`'s parent directory.
///
/// Returns the augmented `Program` (with external AST spans tagged via `IMPORTED_SPAN_FLAG`)
/// alongside any resolution/parse errors anchored on the open file's import lines.
pub(super) fn resolve_program_with_uri(
    uri: Option<&Url>,
    source: &str,
    open_program: &Program,
) -> (Program, Vec<HrError>) {
    let mut resolved = open_program.clone();
    let Some(base_dir) = uri_parent_dir(uri) else {
        return (resolved, Vec::new());
    };

    let mut errors = Vec::new();
    let mut included_items = resolve_include_directives(source, &base_dir, &mut errors);
    resolve_imports_in_items(&mut resolved.items, &base_dir, &mut errors);
    if !included_items.is_empty() {
        included_items.append(&mut resolved.items);
        resolved.items = included_items;
    }
    (resolved, errors)
}

fn resolve_include_directives(
    source: &str,
    base_dir: &Path,
    errors: &mut Vec<HrError>,
) -> Vec<Item> {
    let mut included_items = Vec::new();
    let mut byte_offset = 0usize;

    for (line_idx, raw_line) in source.split_inclusive('\n').enumerate() {
        let line_no_nl = raw_line.trim_end_matches(['\r', '\n']);
        let trimmed = line_no_nl.trim();
        if let Some(inc_rel) = trimmed.strip_prefix("~//~ @include ") {
            let inc_span = Span::new(line_idx + 1, 1, byte_offset, line_no_nl.len().max(1));
            let directive = format!("~//~ @include {}", inc_rel.trim());
            match expand_includes_and_builtins(&directive, Some(base_dir)) {
                Ok(expanded) => match parse_external_source(&expanded) {
                    Ok(mut prog) => {
                        mark_items_spans_imported(&mut prog.items);
                        included_items.extend(prog.items);
                    }
                    Err(parse_errs) => {
                        for err in parse_errs {
                            errors.push(HrError::new(
                                err.kind,
                                format!("In @include '{}': {}", inc_rel.trim(), err.message),
                                Some(inc_span),
                            ));
                        }
                    }
                },
                Err(msg) => {
                    errors.push(HrError::new(ErrorKind::Io, msg, Some(inc_span)));
                }
            }
        }
        byte_offset += raw_line.len();
    }

    included_items
}

fn resolve_imports_in_items(items: &mut Vec<Item>, base_dir: &Path, errors: &mut Vec<HrError>) {
    let mut inline_modules: HashSet<String> = items
        .iter()
        .filter_map(|item| match item {
            Item::Module(m) => Some(m.name.clone()),
            _ => None,
        })
        .collect();

    for item in items.iter_mut() {
        if let Item::Module(m) = item {
            resolve_imports_in_items(&mut m.items, base_dir, errors);
        }
    }

    let imports: Vec<ImportDecl> = items
        .iter()
        .filter_map(|item| match item {
            Item::Import(imp) => Some(imp.clone()),
            _ => None,
        })
        .collect();

    let mut extra_modules = Vec::new();
    for imp in imports {
        if imp.path.first().is_some_and(|m| inline_modules.contains(m))
            || imp.path.last().is_some_and(|m| inline_modules.contains(m))
        {
            continue;
        }

        if let Some(search_dir) = find_import_search_dir(base_dir, &imp.path) {
            let mut single = Program {
                items: vec![Item::Import(imp.clone())],
            };
            let mut resolver = Resolver::new(Some(search_dir));
            match resolver.resolve(&mut single) {
                Ok(()) => {
                    for resolved_item in single.items {
                        if let Item::Module(mut m) = resolved_item {
                            mark_items_spans_imported(&mut m.items);
                            m.span = imp.span;
                            inline_modules.insert(m.name.clone());
                            extra_modules.push(Item::Module(m));
                        }
                    }
                }
                Err(resolve_errs) => {
                    let mod_label = imp.path.join("'s ");
                    for mut err in resolve_errs {
                        if err.span != Some(imp.span) {
                            err.message =
                                format!("In imported module '{mod_label}': {}", err.message);
                            err.span = Some(imp.span);
                        }
                        errors.push(err);
                    }
                }
            }
        } else if let Some(pkg_dir) = find_directory_package(base_dir, &imp.path) {
            match load_directory_package_module(&pkg_dir, &imp) {
                Ok(mut m) => {
                    mark_items_spans_imported(&mut m.items);
                    inline_modules.insert(m.name.clone());
                    extra_modules.push(Item::Module(m));
                }
                Err(pkg_errs) => errors.extend(pkg_errs),
            }
        } else if imp
            .path
            .first()
            .is_some_and(|m| crate::parser::is_stdlib_module(m))
        {
            continue;
        } else {
            errors.push(HrError::new(
                ErrorKind::Io,
                format!(
                    "Could not locate imported module '{}'",
                    imp.path.join("'s ")
                ),
                Some(imp.span),
            ));
        }
    }

    items.extend(extra_modules);
}

fn candidate_search_dirs(base_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![base_dir.to_path_buf(), base_dir.join("src")];
    if let Some(parent) = base_dir.parent() {
        dirs.push(parent.to_path_buf());
    }
    dirs
}

fn find_import_search_dir(base_dir: &Path, path: &[String]) -> Option<PathBuf> {
    let rel = path.join("/");
    let file_rel = format!("{rel}.hr");
    let mod_rel = format!("{rel}/mod.hr");
    candidate_search_dirs(base_dir)
        .into_iter()
        .find(|dir| dir.join(&file_rel).is_file() || dir.join(&mod_rel).is_file())
}

fn resolve_import_file(base_dir: &Path, path: &[String]) -> Option<PathBuf> {
    let rel = path.join("/");
    let file_rel = format!("{rel}.hr");
    let mod_rel = format!("{rel}/mod.hr");
    for dir in candidate_search_dirs(base_dir) {
        let file_cand = dir.join(&file_rel);
        if file_cand.is_file() {
            return Some(file_cand);
        }
        let mod_cand = dir.join(&mod_rel);
        if mod_cand.is_file() {
            return Some(mod_cand);
        }
    }
    None
}

fn find_directory_package(base_dir: &Path, path: &[String]) -> Option<PathBuf> {
    let rel = path.join("/");
    for dir in candidate_search_dirs(base_dir) {
        let cand = dir.join(&rel);
        if cand.is_dir() {
            return Some(cand);
        }
    }
    None
}

fn load_directory_package_module(
    pkg_dir: &Path,
    imp: &ImportDecl,
) -> Result<ModuleDecl, Vec<HrError>> {
    let mut entries: Vec<PathBuf> = Vec::new();
    for entry_res in std::fs::read_dir(pkg_dir).map_err(|e| {
        vec![HrError::new(
            ErrorKind::Io,
            format!(
                "Could not read module directory '{}': {e}",
                pkg_dir.display()
            ),
            Some(imp.span),
        )]
    })? {
        let entry = entry_res.map_err(|e| {
            vec![HrError::new(
                ErrorKind::Io,
                format!(
                    "Could not read entry in module directory '{}': {e}",
                    pkg_dir.display()
                ),
                Some(imp.span),
            )]
        })?;
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("hr") {
            entries.push(path);
        }
    }
    entries.sort();

    let mut all_items = Vec::new();
    for entry in entries {
        let src = std::fs::read_to_string(&entry).map_err(|e| {
            vec![HrError::new(
                ErrorKind::Io,
                format!("Could not read '{}': {e}", entry.display()),
                Some(imp.span),
            )]
        })?;
        let prog = parse_external_source(&src).map_err(|errs| {
            errs.into_iter()
                .map(|err| {
                    HrError::new(
                        err.kind,
                        format!("In '{}': {}", entry.display(), err.message),
                        Some(imp.span),
                    )
                })
                .collect::<Vec<_>>()
        })?;
        all_items.extend(prog.items);
    }

    let mod_name = imp.path.last().cloned().unwrap_or_else(String::new);
    Ok(ModuleDecl {
        name: mod_name,
        items: all_items,
        span: imp.span,
    })
}

fn parse_external_source(source: &str) -> Result<Program, Vec<HrError>> {
    let tokens = crate::lexer::tokenize(source)?;
    crate::parser::parse(tokens)
}

/// Searches `tax`-imported and `@include`d `.hr` files recursively for the definition of `name`.
pub(super) fn find_cross_module_definition(
    base_dir: &Path,
    source: &str,
    open_program: &Program,
    name: &str,
) -> Option<Location> {
    let mut queue: Vec<(PathBuf, Option<String>)> = Vec::new();
    collect_import_targets_from_items(&open_program.items, base_dir, &mut queue);
    collect_include_targets_from_source(source, base_dir, &mut queue);

    let mut direct_module_match: Option<PathBuf> = None;
    for (target_path, module_alias) in &queue {
        if module_alias.as_deref() == Some(name) && direct_module_match.is_none() {
            direct_module_match = Some(target_path.clone());
        }
    }

    let mut visited = HashSet::new();
    let mut idx = 0usize;
    while idx < queue.len() {
        let (file_path, _) = queue[idx].clone();
        idx += 1;

        let canonical = match std::fs::canonicalize(&file_path) {
            Ok(path) => path,
            Err(err) => {
                eprintln!(
                    "warning: LSP could not canonicalize '{}': {err}",
                    file_path.display()
                );
                file_path.clone()
            }
        };
        if !visited.insert(canonical.clone()) {
            continue;
        }

        let Ok(ext_source) = std::fs::read_to_string(&canonical) else {
            continue;
        };
        let Ok(ext_program) = parse_external_source(&ext_source) else {
            continue;
        };

        if let Some(span) = super::find_definition(&ext_program, name) {
            let target_uri = match Url::from_file_path(&canonical) {
                Ok(uri) => uri,
                Err(_bad_path) => return None,
            };
            return Some(Location {
                uri: target_uri,
                range: super::span_to_range_in_source(span, &ext_source),
            });
        }

        if let Some(ext_parent) = canonical.parent() {
            collect_import_targets_from_items(&ext_program.items, ext_parent, &mut queue);
            collect_include_targets_from_source(&ext_source, ext_parent, &mut queue);
        }
    }

    if let Some(mod_file) = direct_module_match {
        let canonical = match std::fs::canonicalize(&mod_file) {
            Ok(path) => path,
            Err(err) => {
                eprintln!(
                    "warning: LSP could not canonicalize '{}': {err}",
                    mod_file.display()
                );
                mod_file
            }
        };
        let target_uri = match Url::from_file_path(&canonical) {
            Ok(uri) => uri,
            Err(_bad_path) => return None,
        };
        return Some(Location {
            uri: target_uri,
            range: Range {
                start: Position::new(0, 0),
                end: Position::new(0, 0),
            },
        });
    }

    None
}

fn collect_import_targets_from_items(
    items: &[Item],
    base_dir: &Path,
    out: &mut Vec<(PathBuf, Option<String>)>,
) {
    for item in items {
        match item {
            Item::Import(imp) => {
                let alias = imp.alias.clone().or_else(|| imp.path.last().cloned());
                if let Some(file_path) = resolve_import_file(base_dir, &imp.path) {
                    out.push((file_path, alias));
                } else if let Some(pkg_dir) = find_directory_package(base_dir, &imp.path) {
                    match std::fs::read_dir(&pkg_dir) {
                        Ok(entries) => {
                            let mut files: Vec<PathBuf> = Vec::new();
                            for entry_res in entries {
                                match entry_res {
                                    Ok(de) => {
                                        let p = de.path();
                                        if p.is_file()
                                            && p.extension().and_then(|s| s.to_str()) == Some("hr")
                                        {
                                            files.push(p);
                                        }
                                    }
                                    Err(err) => {
                                        eprintln!(
                                            "warning: LSP failed reading entry in '{}': {err}",
                                            pkg_dir.display()
                                        );
                                    }
                                }
                            }
                            files.sort();
                            for f in files {
                                out.push((f, alias.clone()));
                            }
                        }
                        Err(err) => {
                            eprintln!(
                                "warning: LSP could not read directory '{}': {err}",
                                pkg_dir.display()
                            );
                        }
                    }
                }
            }
            Item::Module(m) => collect_import_targets_from_items(&m.items, base_dir, out),
            _ => {}
        }
    }
}

fn collect_include_targets_from_source(
    source: &str,
    base_dir: &Path,
    out: &mut Vec<(PathBuf, Option<String>)>,
) {
    for line in source.lines() {
        if let Some(inc_rel) = line.trim().strip_prefix("~//~ @include ") {
            let clean = inc_rel.trim().trim_end_matches(".hr");
            for dir in candidate_search_dirs(base_dir) {
                let cand_hr = dir.join(format!("{clean}.hr"));
                if cand_hr.is_file() {
                    out.push((cand_hr, None));
                    break;
                }
                let cand_exact = dir.join(inc_rel.trim());
                if cand_exact.is_file() {
                    out.push((cand_exact, None));
                    break;
                }
            }
        }
    }
}
