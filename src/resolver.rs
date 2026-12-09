use std::path::PathBuf;

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

use crate::{
    ast::{Item, Program},
    error::{ErrorKind, HrError},
    lexer, parser,
};

/// Separator used when printing a `tax` path the way it is written in source.
const MODULE_PATH_DISPLAY_SEPARATOR: &str = "'s ";
/// Separator used when mapping a `tax` path onto the file system.
const MODULE_PATH_FILE_SEPARATOR: &str = "/";

/// Resolves external imports (`tax`) recursively by loading, parsing,
/// and inlining them as modules into the AST.
pub struct Resolver {
    search_path: Option<PathBuf>,
    loaded_files: HashSet<String>,
    pub module_imports: HashMap<String, Vec<crate::ast::ImportDecl>>,
}

impl Resolver {
    pub fn new(search_path: Option<PathBuf>) -> Self {
        Self {
            search_path,
            loaded_files: HashSet::default(),
            module_imports: HashMap::default(),
        }
    }

    /// Resolves all imports in the program AST, modifying it in-place.
    pub fn resolve(&mut self, program: &mut Program) -> Result<(), Vec<HrError>> {
        let root_dir = self.search_path.clone();
        self.resolve_imports_recursive(&mut program.items, &[], root_dir.as_deref())
    }

    fn resolve_imports_recursive(
        &mut self,
        items: &mut Vec<Item>,
        current_module_path: &[String],
        current_dir: Option<&std::path::Path>,
    ) -> Result<(), Vec<HrError>> {
        let mut extra_modules = Vec::new();
        let mut errors = Vec::new();
        let mut inline_modules: HashSet<String> = items
            .iter()
            .filter_map(|i| {
                if let Item::Module(m) = i {
                    Some(m.name.clone())
                } else {
                    None
                }
            })
            .collect();

        for item in items.iter_mut() {
            match item {
                Item::Module(m) => {
                    let mut nested_path = current_module_path.to_vec();
                    nested_path.push(m.name.clone());
                    if let Err(mut errs) =
                        self.resolve_imports_recursive(&mut m.items, &nested_path, current_dir)
                    {
                        errors.append(&mut errs);
                    }
                }
                Item::Import(imp) => {
                    let key = current_module_path.join("::");
                    self.module_imports
                        .entry(key)
                        .or_default()
                        .push(imp.clone());

                    if imp.path.first().is_some_and(|m| inline_modules.contains(m))
                        || imp.path.last().is_some_and(|m| inline_modules.contains(m))
                    {
                        continue;
                    }

                    match self.resolve_file_path(&imp.path, current_dir) {
                        Ok(file_path) => {
                            let dedup_key = match std::fs::canonicalize(&file_path) {
                                Ok(p) => p.to_string_lossy().into_owned(),
                                Err(err) => {
                                    eprintln!(
                                        "warning: could not canonicalize '{file_path}': {err}"
                                    );
                                    file_path.clone()
                                }
                            };
                            if !self.loaded_files.contains(&dedup_key) {
                                self.loaded_files.insert(dedup_key);

                                match std::fs::read_to_string(&file_path) {
                                    Ok(source) => match lexer::tokenize(&source) {
                                        Ok(tokens) => match parser::parse(tokens) {
                                            Ok(mut parsed) => {
                                                let imported_parent =
                                                    std::path::Path::new(&file_path)
                                                        .parent()
                                                        .filter(|p| !p.as_os_str().is_empty())
                                                        .or(current_dir);
                                                if let Err(mut errs) = self
                                                    .resolve_imports_recursive(
                                                        &mut parsed.items,
                                                        &imp.path,
                                                        imported_parent,
                                                    )
                                                {
                                                    errors.append(&mut errs);
                                                }

                                                let Some(mod_name) = imp.path.last().cloned()
                                                else {
                                                    continue;
                                                };
                                                inline_modules.insert(mod_name.clone());
                                                let wrapped_module =
                                                    Item::Module(crate::ast::ModuleDecl {
                                                        name: mod_name,
                                                        items: parsed.items,
                                                        span: imp.span,
                                                    });
                                                extra_modules.push(wrapped_module);
                                            }
                                            Err(mut errs) => errors.append(&mut errs),
                                        },
                                        Err(mut errs) => errors.append(&mut errs),
                                    },
                                    Err(e) => {
                                        errors.push(HrError::new(
                                            ErrorKind::Io,
                                            format!(
                                                "💥 Could not read imported file {file_path}: {e}"
                                            ),
                                            Some(imp.span),
                                        ));
                                    }
                                }
                            }
                        }
                        Err(()) => {
                            if imp
                                .path
                                .first()
                                .is_some_and(|m| parser::is_stdlib_module(m))
                            {
                                continue;
                            }
                            errors.push(HrError::new(
                                ErrorKind::Io,
                                format!(
                                    "Could not locate imported module '{}' \
                                     (no `{}.hr` or `{}/mod.hr` found)",
                                    imp.path.join(MODULE_PATH_DISPLAY_SEPARATOR),
                                    imp.path.join(MODULE_PATH_FILE_SEPARATOR),
                                    imp.path.join(MODULE_PATH_FILE_SEPARATOR),
                                ),
                                Some(imp.span),
                            ));
                        }
                    }
                }
                _ => {}
            }
        }

        if !errors.is_empty() {
            return Err(errors);
        }

        items.extend(extra_modules);
        Ok(())
    }

    /// Tries to find `<module_name>.hr` or `<module_name>/mod.hr` relative to `current_dir`
    /// first (for nested sibling imports), then falls back to `self.search_path`.
    fn resolve_file_path(
        &self,
        path: &[String],
        current_dir: Option<&std::path::Path>,
    ) -> Result<String, ()> {
        let relative = format!("{}.hr", path.join("/"));
        let dir_relative = format!("{}/mod.hr", path.join("/"));

        if let Some(cur) = current_dir {
            let file_cand = cur.join(&relative);
            if file_cand.exists() {
                return Ok(file_cand.to_string_lossy().into_owned());
            }
            let dir_cand = cur.join(&dir_relative);
            if dir_cand.exists() {
                return Ok(dir_cand.to_string_lossy().into_owned());
            }
        }

        let file_path = match &self.search_path {
            Some(base) => base.join(&relative).to_string_lossy().into_owned(),
            None => relative,
        };
        if std::path::Path::new(&file_path).exists() {
            return Ok(file_path);
        }

        let dir_path = match &self.search_path {
            Some(base) => base.join(&dir_relative).to_string_lossy().into_owned(),
            None => dir_relative,
        };
        if std::path::Path::new(&dir_path).exists() {
            return Ok(dir_path);
        }

        Err(())
    }
}

/// Translates bare-metal HR-Lang memory intrinsics (`1337`, `67`, `can_haz_mem8`, `iz_mem8`)
/// and strips nested `tax` imports when flattening `@include` kernel modules.
pub fn translate_builtin_line(line: &str) -> String {
    let stripped = line.trim_end_matches(&['\r', '\n'][..]);
    let trimmed = stripped.trim();
    if trimmed.starts_with("~//~") {
        return format!("{stripped}\n");
    }

    if (trimmed.starts_with("tax ") || trimmed.starts_with("tax\t")) && trimmed.ends_with(">_<") {
        return String::new();
    }

    let indent_len = stripped.len() - stripped.trim_start().len();
    let indent = &stripped[..indent_len];
    if let Some(no_term) = trimmed.strip_suffix(">_<") {
        let body = no_term.trim();
        if body.starts_with('(') {
            if let Some((lhs, rhs)) = split_paren_1337(body) {
                return format!(
                    "{indent}hr_memory_write_u16 {lhs} / {} // >_<\n",
                    rhs.trim()
                );
            }
        } else if let Some(ws_idx) = body.find(char::is_whitespace) {
            let lhs = &body[..ws_idx];
            let rest = body[ws_idx..].trim_start();
            if let Some(after_1337) = rest.strip_prefix("1337") {
                if after_1337.starts_with(char::is_whitespace) {
                    let rhs = after_1337.trim();
                    if !rhs.is_empty() {
                        return format!("{indent}hr_memory_write_u16 {lhs} / {rhs} // >_<\n");
                    }
                }
            }
        }
    }

    let line_with_nl = format!("{stripped}\n");
    let out3 = replace_67_reads(&line_with_nl);
    if out3 != line_with_nl {
        return out3;
    }

    if line_with_nl.contains("can_haz_mem8") || line_with_nl.contains("iz_mem8") {
        let s1 =
            replace_ident_outside_brace_strings(&line_with_nl, "can_haz_mem8", "hr_memory_read_u8");
        return replace_ident_outside_brace_strings(&s1, "iz_mem8", "hr_memory_write_u8");
    }

    line_with_nl
}

fn skip_brace_string_or_comment(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes[start..].starts_with(b"~//~") {
        return Some(bytes.len());
    }
    if bytes[start..].starts_with(b"~/~") {
        let mut k = start + 3;
        while k < bytes.len() && !bytes[k..].starts_with(b"~\\~") {
            k += 1;
        }
        return Some((k + 3).min(bytes.len()));
    }
    let mut open_run = 0usize;
    while start + open_run < bytes.len() && bytes[start + open_run] == b'{' {
        open_run += 1;
    }
    if open_run >= 3 {
        let mut k = start + open_run;
        while k < bytes.len() {
            let mut close_run = 0usize;
            while k + close_run < bytes.len() && bytes[k + close_run] == b'}' {
                close_run += 1;
            }
            if close_run >= open_run {
                return Some(k + open_run);
            }
            k += close_run.max(1);
        }
        return Some(bytes.len());
    }
    if open_run == 2 {
        let mut k = start + 2;
        while k < bytes.len() {
            if (bytes[k] == b'\\' && k + 1 < bytes.len()) || bytes[k..].starts_with(b"{}") {
                k += 2;
            } else if bytes[k..].starts_with(b"}}") {
                return Some(k + 2);
            } else {
                k += 1;
            }
        }
        return Some(bytes.len());
    }
    None
}

fn replace_ident_outside_brace_strings(input: &str, from: &str, to: &str) -> String {
    let bytes = input.as_bytes();
    let needle = from.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(end) = skip_brace_string_or_comment(bytes, i) {
            out.push_str(&input[i..end]);
            i = end;
            continue;
        }
        if bytes[i..].starts_with(needle) {
            let prev_ok = i == 0 || !is_word_char(bytes[i - 1]);
            let next_ok = i + needle.len() >= bytes.len() || !is_word_char(bytes[i + needle.len()]);
            if prev_ok && next_ok {
                out.push_str(to);
                i += needle.len();
                continue;
            }
        }
        let Some(ch) = input[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn split_paren_1337(body: &str) -> Option<(&str, &str)> {
    for (idx, _) in body.match_indices(')') {
        let lhs = &body[..=idx];
        let rest = body[idx + 1..].trim_start();
        if let Some(after_1337) = rest.strip_prefix("1337") {
            if after_1337.starts_with(char::is_whitespace) {
                let rhs = after_1337.trim();
                if !rhs.is_empty() {
                    return Some((lhs, rhs));
                }
            }
        }
    }
    None
}

fn is_word_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn replace_67_reads(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if let Some(end) = skip_brace_string_or_comment(bytes, i) {
            out.push_str(&input[i..end]);
            i = end;
            continue;
        }
        if i + 2 < bytes.len()
            && bytes[i] == b'6'
            && bytes[i + 1] == b'7'
            && (i == 0 || !is_word_char(bytes[i - 1]))
            && bytes[i + 2].is_ascii_whitespace()
        {
            let mut j = i + 2;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'(' {
                let mut depth = 0usize;
                let mut k = j;
                let mut end_paren = None;
                while k < bytes.len() {
                    if bytes[k] == b'(' {
                        depth += 1;
                    } else if bytes[k] == b')' {
                        depth -= 1;
                        if depth == 0 {
                            end_paren = Some(k);
                            break;
                        }
                    }
                    k += 1;
                }
                if let Some(ep) = end_paren {
                    out.push_str("hr_memory_read_u16 ");
                    out.push_str(&input[j..=ep]);
                    out.push_str(" //");
                    i = ep + 1;
                    continue;
                }
            } else if input[j..].starts_with("my")
                && j + 2 < bytes.len()
                && (bytes[j + 2] == b' ' || bytes[j + 2] == b'\t')
            {
                let mut k = j + 2;
                while k < bytes.len() && (bytes[k] == b' ' || bytes[k] == b'\t') {
                    k += 1;
                }
                let tok_start = k;
                while k < bytes.len() && !bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k > tok_start {
                    out.push_str("hr_memory_read_u16 ");
                    out.push_str(&input[j..k]);
                    out.push_str(" //");
                    i = k;
                    continue;
                }
            } else if j < bytes.len() && (bytes[j].is_ascii_alphabetic() || bytes[j] == b'_') {
                let mut k = j + 1;
                while k < bytes.len() && is_word_char(bytes[k]) {
                    k += 1;
                }
                out.push_str("hr_memory_read_u16 ");
                out.push_str(&input[j..k]);
                out.push_str(" //");
                i = k;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Prefix for freestanding flat source include directives.
const INCLUDE_DIRECTIVE_PREFIX: &str = "~//~ @include ";
/// Required file extension for `@include` targets.
const HR_FILE_EXTENSION: &str = "hr";

/// Lexical scanning state tracked across lines so `~//~ @include` and `tax` lines
/// inside `{{ ... }}`, `{{{ ... }}}`, or `~/~ ... ~\~` are ignored verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IncludeScanState {
    Code,
    DoubleBraceString,
    TemplateString(usize),
    BlockComment(usize),
}

fn advance_scan_state(mut state: IncludeScanState, line: &str) -> IncludeScanState {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        match state {
            IncludeScanState::Code => {
                if bytes[i..].starts_with(b"~//~") {
                    break;
                }
                if bytes[i..].starts_with(b"~/~") {
                    state = IncludeScanState::BlockComment(1);
                    i += 3;
                } else if bytes[i] == b'{' {
                    let mut n = 1;
                    while i + n < len && bytes[i + n] == b'{' {
                        n += 1;
                    }
                    if n >= 3 {
                        state = IncludeScanState::TemplateString(n);
                    } else if n == 2 {
                        state = IncludeScanState::DoubleBraceString;
                    }
                    i += n;
                } else {
                    i += 1;
                }
            }
            IncludeScanState::DoubleBraceString => {
                if (bytes[i] == b'\\' || (bytes[i] == b'{' && i + 1 < len && bytes[i + 1] == b'}'))
                    && i + 1 < len
                {
                    i += 2;
                } else if bytes[i] == b'}' && i + 1 < len && bytes[i + 1] == b'}' {
                    state = IncludeScanState::Code;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            IncludeScanState::TemplateString(brace_count) => {
                if bytes[i] == b'}' {
                    let mut n = 1;
                    while i + n < len && bytes[i + n] == b'}' {
                        n += 1;
                    }
                    if n >= brace_count {
                        state = IncludeScanState::Code;
                    }
                    i += n;
                } else {
                    i += 1;
                }
            }
            IncludeScanState::BlockComment(depth) => {
                if bytes[i..].starts_with(b"~/~") {
                    state = IncludeScanState::BlockComment(depth + 1);
                    i += 3;
                } else if bytes[i..].starts_with(b"~\\~") {
                    state = if depth <= 1 {
                        IncludeScanState::Code
                    } else {
                        IncludeScanState::BlockComment(depth - 1)
                    };
                    i += 3;
                } else {
                    i += 1;
                }
            }
        }
    }
    state
}

fn validate_relative_path(raw: &str, require_hr_ext: bool) -> Result<&std::path::Path, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.contains('\\') {
        return Err(format!("Invalid @include target '{trimmed}'"));
    }
    let path = std::path::Path::new(trimmed);
    if path.is_absolute() {
        return Err(format!(
            "Refusing absolute @include path '{trimmed}': only relative '.hr' paths are allowed"
        ));
    }
    let mut normal_count = 0usize;
    for comp in path.components() {
        match comp {
            std::path::Component::ParentDir => {
                return Err(format!(
                    "Refusing traversal @include path '{trimmed}': '..' components are forbidden"
                ));
            }
            std::path::Component::RootDir | std::path::Component::Prefix(_) => {
                return Err(format!(
                    "Refusing absolute @include path '{trimmed}': only relative '.hr' paths are allowed"
                ));
            }
            std::path::Component::Normal(_) => normal_count += 1,
            std::path::Component::CurDir => {}
        }
    }
    if normal_count == 0 {
        return Err(format!("Invalid @include target '{trimmed}'"));
    }
    if require_hr_ext && path.extension().and_then(|s| s.to_str()) != Some(HR_FILE_EXTENSION) {
        return Err(format!(
            "Refusing @include target '{trimmed}': only '.hr' files may be included"
        ));
    }
    Ok(path)
}

fn canonicalize_base_root(
    root_dir: Option<&std::path::Path>,
    current_dir: Option<&std::path::Path>,
) -> Result<PathBuf, String> {
    let base = root_dir
        .or(current_dir)
        .unwrap_or_else(|| std::path::Path::new("."));
    std::fs::canonicalize(base).map_err(|e| {
        format!(
            "Failed to canonicalize base directory '{}': {e}",
            base.display()
        )
    })
}

fn verify_within_base(
    candidate: &std::path::Path,
    canon_base: &std::path::Path,
    require_hr_file: bool,
    display_label: &str,
) -> Result<PathBuf, String> {
    let canon_target = std::fs::canonicalize(candidate).map_err(|e| {
        format!(
            "Failed to canonicalize include target '{}': {e}",
            display_label
        )
    })?;
    if !canon_target.starts_with(canon_base) {
        return Err(format!(
            "Refusing @include target '{display_label}': resolved path escapes base directory"
        ));
    }
    if require_hr_file
        && (!canon_target.is_file()
            || canon_target.extension().and_then(|s| s.to_str()) != Some(HR_FILE_EXTENSION))
    {
        return Err(format!(
            "Refusing @include target '{display_label}': resolved target must be a '.hr' file"
        ));
    }
    Ok(canon_target)
}

/// Expands `tax src's ... >_<` module/package imports and `~//~ @include <path>` directives
/// recursively (including directory packages `<dir>/mod.hr` and `<dir>/*.hr`) so multi-file
/// kernel and OS manifests resolve dependencies automatically through HR-Lang's module system.
pub fn expand_includes_and_builtins(
    source: &str,
    base_dir: Option<&std::path::Path>,
) -> Result<String, String> {
    if !source.contains("@include ") && !source.contains("tax src's ") {
        return Ok(source.to_string());
    }
    let mut visited = HashSet::default();
    expand_includes_inner(source, base_dir, base_dir, &mut visited, false)
}

fn parse_tax_module_rel_path(trimmed: &str) -> Option<String> {
    let rest = trimmed
        .strip_prefix("tax ")
        .or_else(|| trimmed.strip_prefix("tax\t"))?;
    let body = rest.strip_suffix(">_<")?.trim();
    if body.is_empty() {
        return None;
    }
    let segments: Vec<&str> = body
        .split("'s")
        .flat_map(|part| part.split('\''))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if segments.is_empty() {
        return None;
    }
    Some(segments.join("/"))
}

fn search_roots(
    current_dir: Option<&std::path::Path>,
    root_dir: Option<&std::path::Path>,
) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(r) = root_dir {
        roots.push(r.to_path_buf());
        roots.push(r.join("src"));
    }
    if let Some(c) = current_dir {
        roots.push(c.to_path_buf());
    }
    if roots.is_empty() {
        roots.push(PathBuf::from("."));
    }
    roots
}

fn path_exists_or_symlink(path: &std::path::Path) -> bool {
    if path.exists() {
        return true;
    }
    match path.symlink_metadata() {
        Ok(_meta) => true,
        Err(_missing) => false,
    }
}

fn resolve_include_target(
    rel_path: &str,
    current_dir: Option<&std::path::Path>,
    root_dir: Option<&std::path::Path>,
) -> Result<(PathBuf, PathBuf), String> {
    let rel = validate_relative_path(rel_path, true)?;
    let canon_base = canonicalize_base_root(root_dir, current_dir)?;
    for base in search_roots(current_dir, root_dir) {
        let cand = base.join(rel);
        if path_exists_or_symlink(&cand) {
            let canon_target = verify_within_base(&cand, &canon_base, true, rel_path.trim())?;
            return Ok((canon_target, canon_base));
        }
    }
    Err(format!(
        "Failed to locate @include target '{}'",
        rel_path.trim()
    ))
}

fn resolve_tax_module_target(
    rel_path: &str,
    current_dir: Option<&std::path::Path>,
    root_dir: Option<&std::path::Path>,
) -> Result<Option<(PathBuf, PathBuf)>, String> {
    let rel = validate_relative_path(rel_path, false)?;
    let clean = rel_path.trim().trim_end_matches(".hr");
    let canon_base = canonicalize_base_root(root_dir, current_dir)?;
    for base in search_roots(current_dir, root_dir) {
        let file_cand = base.join(format!("{clean}.hr"));
        if path_exists_or_symlink(&file_cand) {
            let canon_target = verify_within_base(&file_cand, &canon_base, true, rel_path.trim())?;
            return Ok(Some((canon_target, canon_base)));
        }
        let exact_cand = base.join(rel);
        if path_exists_or_symlink(&exact_cand) {
            let require_hr_file = !exact_cand.is_dir();
            let canon_target =
                verify_within_base(&exact_cand, &canon_base, require_hr_file, rel_path.trim())?;
            return Ok(Some((canon_target, canon_base)));
        }
    }
    Ok(None)
}

fn expand_target_path(
    target: &std::path::Path,
    root_dir: Option<&std::path::Path>,
    canon_base: &std::path::Path,
    visited: &mut HashSet<PathBuf>,
) -> Result<String, String> {
    if target.is_dir() {
        let mut dir_out = String::new();
        let mod_hr = target.join("mod.hr");
        if mod_hr.is_file() {
            let canon_mod = verify_within_base(&mod_hr, canon_base, true, "mod.hr")?;
            dir_out.push_str(&expand_target_path(
                &canon_mod, root_dir, canon_base, visited,
            )?);
        }
        let mut entries: Vec<PathBuf> = Vec::new();
        for entry_res in std::fs::read_dir(target).map_err(|e| {
            format!(
                "Failed to read module directory '{}': {e}",
                target.display()
            )
        })? {
            let entry = entry_res.map_err(|e| {
                format!(
                    "Failed to read entry in module directory '{}': {e}",
                    target.display()
                )
            })?;
            let path = entry.path();
            if path.is_file()
                && path.extension().and_then(|s| s.to_str()) == Some(HR_FILE_EXTENSION)
            {
                let canon_entry =
                    verify_within_base(&path, canon_base, true, &path.display().to_string())?;
                entries.push(canon_entry);
            }
        }
        entries.sort();
        for entry in entries {
            dir_out.push_str(&expand_target_path(&entry, root_dir, canon_base, visited)?);
        }
        return Ok(dir_out);
    }

    let canonical = verify_within_base(target, canon_base, true, &target.display().to_string())?;
    if !visited.insert(canonical.clone()) {
        return Ok(String::new());
    }
    let inc_src = std::fs::read_to_string(&canonical)
        .map_err(|e| format!("Failed to read HR module '{}': {e}", canonical.display()))?;
    let child_base = canonical.parent();
    expand_includes_inner(&inc_src, child_base, root_dir, visited, true)
}

fn expand_includes_inner(
    source: &str,
    base_dir: Option<&std::path::Path>,
    root_dir: Option<&std::path::Path>,
    visited: &mut HashSet<PathBuf>,
    translate: bool,
) -> Result<String, String> {
    let mut out = String::with_capacity(source.len());
    let mut scan_state = IncludeScanState::Code;
    for line in source.lines() {
        if scan_state == IncludeScanState::Code {
            let trimmed = line.trim();
            if let Some(inc_rel) = trimmed.strip_prefix(INCLUDE_DIRECTIVE_PREFIX) {
                let (target, canon_base) = resolve_include_target(inc_rel, base_dir, root_dir)?;
                out.push_str(&expand_target_path(
                    &target,
                    root_dir,
                    &canon_base,
                    visited,
                )?);
                continue;
            }
            if let Some(tax_rel) = parse_tax_module_rel_path(trimmed) {
                if !translate || tax_rel.starts_with("src/") {
                    if let Some((target, canon_base)) =
                        resolve_tax_module_target(&tax_rel, base_dir, root_dir)?
                    {
                        out.push_str(&expand_target_path(
                            &target,
                            root_dir,
                            &canon_base,
                            visited,
                        )?);
                    }
                }
                continue;
            }
            if translate {
                out.push_str(&translate_builtin_line(line));
            } else {
                out.push_str(line);
                out.push('\n');
            }
            scan_state = advance_scan_state(scan_state, line);
        } else {
            out.push_str(line);
            out.push('\n');
            scan_state = advance_scan_state(scan_state, line);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve_source(label: &str, source: &str) -> Result<(), Vec<HrError>> {
        let tokens = crate::lexer::tokenize(source).expect("lex");
        let mut program = crate::parser::parse(tokens).expect("parse");
        let empty_dir = std::env::temp_dir().join(format!(
            "hr_resolver_import_test_{label}_{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&empty_dir).expect("create empty search dir");
        let result = Resolver::new(Some(empty_dir.clone())).resolve(&mut program);
        std::fs::remove_dir_all(&empty_dir).expect("remove empty search dir");
        result
    }

    #[test]
    fn test_missing_import_file_is_an_error() {
        let errors = resolve_source("missing", "tax nope_missing >_<\nngl 1 >_<\n")
            .expect_err("a missing module file must fail resolution");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].kind, ErrorKind::Io);
        assert!(errors[0].message.contains("nope_missing"));
        assert_eq!(errors[0].span.map(|span| span.line), Some(1));
    }

    #[test]
    fn test_stdlib_and_inline_module_imports_need_no_file() {
        resolve_source(
            "stdlib",
            "tax math aka m >_<\ntax std's io >_<\nngl 1 >_<\n",
        )
        .expect("stdlib imports resolve without a file");
        resolve_source(
            "inline",
            "pride utils {uwu}\n out cook one || ~> d-_-b {uwu} cooked 1 >_< {owo}\n{owo}\ntax utils >_<\n",
        )
        .expect("inline module imports resolve without a file");
    }

    #[test]
    fn test_expand_tax_module_and_directory_packages_in_kernel_manifest() {
        let tmp_dir =
            std::env::temp_dir().join(format!("hr_resolver_pkg_test_{}", std::process::id()));
        if tmp_dir.exists() {
            std::fs::remove_dir_all(&tmp_dir).expect("clean existing temp resolver test dir");
        }
        let drv_dir = tmp_dir.join("src").join("drivers");
        std::fs::create_dir_all(&drv_dir).expect("create drv_dir");
        std::fs::write(
            drv_dir.join("usb.hr"),
            "cook usb_msd_init || ~> d-_-b {uwu} cooked 1 >_< {owo}\n",
        )
        .expect("write usb.hr");
        std::fs::write(
            tmp_dir.join("sub.hr"),
            "cook fs_server_init || ~> d-_-b {uwu} cooked 2 >_< {owo}\n",
        )
        .expect("write sub.hr");
        let synthetic_manifest =
            "tax src's drivers >_<\n~//~ @include sub.hr\ncook main || ~> d-_-b {uwu} cooked usb_msd_init // +_+ fs_server_init // >_< {owo}\n";
        let syn_expanded = expand_includes_and_builtins(synthetic_manifest, Some(&tmp_dir))
            .expect("expand synthetic manifest");
        std::fs::remove_dir_all(&tmp_dir).expect("cleanup temp resolver test dir");
        assert!(syn_expanded.contains("cook usb_msd_init"));
        assert!(syn_expanded.contains("cook fs_server_init"));
        let syn_tokens = crate::lexer::tokenize(&syn_expanded).expect("lex synthetic");
        let syn_parsed = crate::parser::parse(syn_tokens).expect("parse synthetic");
        assert!(!syn_parsed.items.is_empty());
    }

    #[test]
    fn test_p0_9_include_blocks_traversal_absolute_non_hr_and_ignores_brace_strings() {
        let tmp_dir =
            std::env::temp_dir().join(format!("hr_resolver_p0_9_test_{}", std::process::id()));
        if tmp_dir.exists() {
            std::fs::remove_dir_all(&tmp_dir).expect("clean existing p0_9 temp dir");
        }
        let base_dir = tmp_dir.join("project");
        let kernel_dir = base_dir.join("src").join("kernel");
        std::fs::create_dir_all(&kernel_dir).expect("create project/src/kernel");
        std::fs::write(
            kernel_dir.join("foo.hr"),
            "cook k_ok || ~> d-_-b {uwu} cooked 7 >_< {owo}\n",
        )
        .expect("write foo.hr");
        std::fs::write(base_dir.join("notes.txt"), "secret text\n").expect("write notes.txt");
        std::fs::write(
            tmp_dir.join("outside.hr"),
            "cook leaked || ~> d-_-b {uwu} cooked 9 >_< {owo}\n",
        )
        .expect("write outside.hr");

        // Relative `.hr` inside base_dir must succeed.
        let ok_src = "~//~ @include src/kernel/foo.hr\ncook main || ~> d-_-b {uwu} cooked k_ok // >_< {owo}\n";
        let expanded = expand_includes_and_builtins(ok_src, Some(&base_dir))
            .expect("valid relative .hr include must succeed");
        assert!(expanded.contains("cook k_ok"));

        // Absolute path must fail.
        let abs_src = "~//~ @include /etc/passwd\nngl 1 >_<\n";
        assert!(
            expand_includes_and_builtins(abs_src, Some(&base_dir)).is_err(),
            "absolute @include path must be rejected"
        );

        // ParentDir traversal must fail.
        let trav_src = "~//~ @include ../outside.hr\nngl 1 >_<\n";
        assert!(
            expand_includes_and_builtins(trav_src, Some(&base_dir)).is_err(),
            "parent-dir traversal @include must be rejected"
        );

        // Non-`.hr` extension must fail.
        let non_hr_src = "~//~ @include notes.txt\nngl 1 >_<\n";
        assert!(
            expand_includes_and_builtins(non_hr_src, Some(&base_dir)).is_err(),
            "non-.hr @include must be rejected"
        );

        // Symlink escaping base_dir must fail (Unix).
        #[cfg(unix)]
        {
            let link_path = base_dir.join("escape.hr");
            std::os::unix::fs::symlink(tmp_dir.join("outside.hr"), &link_path)
                .expect("create escape symlink");
            let sym_src = "~//~ @include escape.hr\nngl 1 >_<\n";
            assert!(
                expand_includes_and_builtins(sym_src, Some(&base_dir)).is_err(),
                "symlink escaping base_dir must be rejected"
            );
        }

        // `@include` lines inside `{{ ... }}` and `{{{ ... }}}` brace strings must be ignored.
        let brace_src = r#"
fr $_$ a ~> {{
~//~ @include /etc/passwd
}} >_<
fr $_$ b ~> {{{
~//~ @include ../outside.hr
}}} >_<
ngl a >_<
ngl b >_<
"#;
        let brace_out = expand_includes_and_builtins(brace_src, Some(&base_dir))
            .expect("@include inside brace strings must not be expanded or fail");
        assert!(brace_out.contains("~//~ @include /etc/passwd"));
        assert!(brace_out.contains("~//~ @include ../outside.hr"));

        std::fs::remove_dir_all(&tmp_dir).expect("cleanup p0_9 temp dir");
    }
}
