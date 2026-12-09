//! 🗿 HR-Lang Hookups — External Crate Binding System
//!
//! Hookups let HR-Lang programs call into external Rust crates with
//! automatically renamed, HR-themed function names.
//!
//! ## Architecture
//!
//! ```text
//! hookups.toml  ──→  Manifest Parser  ──→  Rename Engine
//!                                              │
//!    HR-Lang program                           ▼
//!    rx::vibes_with(...)  ──→  HookupRegistry  ──→  Bridge Fn  ──→  regex::Regex
//! ```
//!
//! ## Adding a New Crate Binding
//!
//! 1. Add the crate to `Cargo.toml`
//! 2. Create `src/hookups/crates/your_crate.rs` with a `register()` function
//! 3. Register it in `crates/mod.rs`
//! 4. Add `[flings.your_crate]` to `hookups.toml`

pub mod bridge;
pub mod crates;
pub mod manifest;
pub mod rename;

use std::{collections::HashMap, sync::OnceLock};

use crate::{
    error::{ErrorKind, HrError, HrResult},
    interpreter::value::Value,
    span::Span,
};

/// Function pointer type for bridge functions.
pub type BridgeFn = fn(&[Value], Span) -> HrResult<Value>;

/// Registry of all hookup modules and their functions.
pub struct HookupRegistry {
    /// module_alias → { function_name → bridge_fn }
    modules: HashMap<String, HashMap<String, BridgeFn>>,
}

impl HookupRegistry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self {
            modules: HashMap::new(),
        }
    }

    /// Registers a bridge function under `module::func_name`.
    /// Multiple names can be registered for the same function (aliases).
    pub fn register_fn(&mut self, module: &str, func_name: &str, f: BridgeFn) {
        self.modules
            .entry(module.to_string())
            .or_default()
            .insert(func_name.to_string(), f);
    }

    /// Calls a hookup function by module and function name.
    pub fn call(&self, module: &str, func: &str, args: &[Value], span: Span) -> HrResult<Value> {
        let mod_fns = self.modules.get(module).ok_or_else(|| {
            vec![HrError::new(
                ErrorKind::Runtime,
                format!(
                    "💥 Unknown hookup module '{module}'. \
                     Check your hookups.toml or add a fling! 🔌"
                ),
                Some(span),
            )]
        })?;

        let bridge_fn = mod_fns.get(func).ok_or_else(|| {
            let available: Vec<&str> = mod_fns.keys().map(|s| s.as_str()).collect();
            vec![HrError::new(
                ErrorKind::Runtime,
                format!(
                    "💥 Unknown function '{func}' in hookup module '{module}'. \
                     Available: [{}] 🔍",
                    available.join(", ")
                ),
                Some(span),
            )]
        })?;

        bridge_fn(args, span)
    }

    /// Checks whether a module is registered.
    pub fn has_module(&self, module: &str) -> bool {
        self.modules.contains_key(module)
    }

    /// Lists all registered module names.
    pub fn list_modules(&self) -> Vec<&str> {
        self.modules.keys().map(|s| s.as_str()).collect()
    }

    /// Lists all function names in a module.
    pub fn list_functions(&self, module: &str) -> Vec<&str> {
        self.modules
            .get(module)
            .map_or_else(Vec::new, |m| m.keys().map(|s| s.as_str()).collect())
    }

    /// Applies user `[rename]` overrides from `hookups.toml` across all registered modules.
    /// If a Rust symbol (or its default HR rename) is already registered in a module,
    /// registers the custom HR alias pointing to the same [`BridgeFn`].
    pub fn apply_rename_overrides(&mut self, overrides: &HashMap<String, String>) {
        if overrides.is_empty() {
            return;
        }
        let default_engine = rename::RenameEngine::new();
        for mod_map in self.modules.values_mut() {
            let mut additions: Vec<(String, BridgeFn)> = Vec::new();
            for (rust_name, custom_hr_name) in overrides {
                let default_hr = default_engine.to_hr(rust_name);
                if let Some(&bridge_fn) =
                    mod_map.get(rust_name).or_else(|| mod_map.get(&default_hr))
                {
                    additions.push((custom_hr_name.clone(), bridge_fn));
                }
            }
            for (alias, f) in additions {
                mod_map.entry(alias).or_insert(f);
            }
        }
    }
}

impl Default for HookupRegistry {
    fn default() -> Self {
        Self::new()
    }
}

// ── Global singleton ────────────────────────────────────────────

/// Lazily initialized global registry.
static REGISTRY: OnceLock<HookupRegistry> = OnceLock::new();

/// Returns the global hookup registry, initializing it on first access.
fn global_registry() -> &'static HookupRegistry {
    REGISTRY.get_or_init(|| {
        let mut registry = HookupRegistry::new();

        // Register all compiled-in crate bindings first
        crates::register_all(&mut registry);

        // Apply user rename overrides from hookups.toml when present
        if std::path::Path::new("hookups.toml").is_file() {
            match manifest::HookupsManifest::load("hookups.toml") {
                Ok(manifest) => registry.apply_rename_overrides(&manifest.rename),
                Err(err) => {
                    eprintln!("warning: failed to load hookups.toml rename overrides: {err}");
                }
            }
        }

        registry
    })
}

/// Tries to call a hookup function. Returns `None` if the module is not
/// a registered hookup (allowing the caller to fall through to stdlib).
pub fn try_call_hookup(
    module: &str,
    func: &str,
    args: &[Value],
    span: Span,
) -> Option<HrResult<Value>> {
    let registry = global_registry();
    if registry.has_module(module) {
        Some(registry.call(module, func, args, span))
    } else {
        None
    }
}

/// Returns true if the module name is registered in the global hookup registry.
pub fn is_hookup_module(module: &str) -> bool {
    global_registry().has_module(module)
}

// ── Export support ──────────────────────────────────────────────
//
// Phase 1: Generate a Rust crate that wraps HR-Lang functions.
// The exported crate embeds HR-Lang source and uses the interpreter
// as a library to execute functions.
//
// Usage: `hr export` (future CLI command)
//
// Generated crate structure:
//
//   target/export/<name>/
//   ├── Cargo.toml
//   └── src/
//       └── lib.rs      # Contains wrapper functions
//
// Each exported function becomes:
//
//   pub fn factorial(n: i64) -> i64 {
//       // ... interpreter call ...
//   }

const DEFAULT_EXPORT_CRATE_NAME: &str = "hr-export";
const DEFAULT_EXPORT_VERSION: &str = "0.1.0";
const DEFAULT_EXPORT_DESC: &str = "HR-Lang functions exported as a Rust crate";
const HR_LANG_CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

const RUST_RAW_KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "do", "dyn",
    "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let",
    "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return",
    "static", "struct", "trait", "true", "try", "type", "typeof", "unsafe", "unsized", "use",
    "virtual", "where", "while", "yield",
];

fn validate_export_crate_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.starts_with('-')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(format!(
            "💥 Invalid [exports].name {name:?}: crate name must be non-empty, \
             must not start with '-', and may only contain ASCII [A-Za-z0-9_-]."
        ));
    }
    Ok(())
}

/// Escapes an arbitrary string for inclusion inside a TOML basic string (`"..."`).
pub(crate) fn toml_escape_basic_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if c.is_control() => {
                let code = c as u32;
                if code <= 0xFFFF {
                    out.push_str(&format!("\\u{code:04X}"));
                } else {
                    out.push_str(&format!("\\U{code:08X}"));
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn sanitize_rust_identifier(raw: &str, fallback: &str, non_raw_suffix: &str) -> String {
    let stripped = match raw.strip_prefix("r#") {
        Some(s) => s,
        None => raw,
    };
    let mut ident = String::with_capacity(stripped.len());
    let mut prev_underscore = false;
    for ch in stripped.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            ident.push(ch);
            prev_underscore = ch == '_';
        } else if !prev_underscore && !ident.is_empty() {
            ident.push('_');
            prev_underscore = true;
        }
    }
    while ident.ends_with('_') && ident.len() > 1 {
        ident.pop();
    }
    if ident.is_empty() || ident == "_" {
        ident = fallback.to_string();
    }
    if ident.as_bytes()[0].is_ascii_digit() {
        ident.insert(0, '_');
    }
    if matches!(ident.as_str(), "self" | "super" | "crate" | "Self") {
        return format!("{ident}_{non_raw_suffix}");
    }
    if RUST_RAW_KEYWORDS.contains(&ident.as_str()) {
        return format!("r#{ident}");
    }
    ident
}

fn validate_relative_source_path(source_file: &str) -> Result<String, String> {
    if source_file.is_empty() {
        return Err("💥 Export module source path must not be empty.".to_string());
    }
    let path = std::path::Path::new(source_file);
    if path.is_absolute() {
        return Err(format!(
            "💥 Export source file {source_file:?} must be relative to hookups.toml."
        ));
    }
    let mut normalized = Vec::new();
    for comp in path.components() {
        match comp {
            std::path::Component::Normal(seg) => {
                let s = seg.to_str().ok_or_else(|| {
                    format!("💥 Export source file {source_file:?} is not valid UTF-8.")
                })?;
                if s.contains('\\') {
                    return Err(format!(
                        "💥 Export source file {source_file:?} must not contain backslashes."
                    ));
                }
                normalized.push(s);
            }
            std::path::Component::CurDir => {}
            _ => {
                return Err(format!(
                    "💥 Export source file {source_file:?} must not traverse outside the project directory."
                ));
            }
        }
    }
    if normalized.is_empty() {
        return Err(format!("💥 Export source file {source_file:?} is invalid."));
    }
    Ok(normalized.join("/"))
}

fn is_hr_lang_crate_root(dir: &std::path::Path) -> bool {
    let cargo_toml = dir.join("Cargo.toml");
    let Ok(contents) = std::fs::read_to_string(cargo_toml) else {
        return false;
    };
    contents.contains("name = \"hr-lang\"") && dir.join("src").join("lib.rs").is_file()
}

fn locate_hr_lang_crate_root(manifest_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    match std::fs::canonicalize(manifest_dir) {
        Ok(canon) => {
            for ancestor in canon.ancestors() {
                if is_hr_lang_crate_root(ancestor) {
                    return Some(ancestor.to_path_buf());
                }
            }
        }
        Err(err) => {
            eprintln!(
                "warning: failed to canonicalize manifest dir '{}': {err}",
                manifest_dir.display()
            );
        }
    }
    let compile_time_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    if compile_time_root.join("Cargo.toml").is_file() && is_hr_lang_crate_root(compile_time_root) {
        return Some(match std::fs::canonicalize(compile_time_root) {
            Ok(canon) => canon,
            Err(err) => {
                eprintln!(
                    "warning: failed to canonicalize crate root '{}': {err}",
                    compile_time_root.display()
                );
                compile_time_root.to_path_buf()
            }
        });
    }
    None
}

fn relative_path_between(
    from_dir: &std::path::Path,
    to_dir: &std::path::Path,
) -> Option<std::path::PathBuf> {
    let from_canon = match std::fs::canonicalize(from_dir) {
        Ok(path) => path,
        Err(err) => {
            eprintln!(
                "warning: failed to canonicalize '{}': {err}",
                from_dir.display()
            );
            return None;
        }
    };
    let to_canon = match std::fs::canonicalize(to_dir) {
        Ok(path) => path,
        Err(err) => {
            eprintln!(
                "warning: failed to canonicalize '{}': {err}",
                to_dir.display()
            );
            return None;
        }
    };
    let from_comps: Vec<_> = from_canon.components().collect();
    let to_comps: Vec<_> = to_canon.components().collect();
    let common = from_comps
        .iter()
        .zip(to_comps.iter())
        .take_while(|(a, b)| a == b)
        .count();
    if common == 0 {
        return Some(to_canon);
    }
    let mut rel = std::path::PathBuf::new();
    for _ in common..from_comps.len() {
        rel.push("..");
    }
    for comp in &to_comps[common..] {
        rel.push(comp.as_os_str());
    }
    Some(rel)
}

/// Generates a Rust crate from the export configuration in `hookups.toml`.
///
/// Returns the path to the generated crate directory, or an error.
pub fn generate_export(manifest_path: &str) -> Result<String, String> {
    let manifest = manifest::HookupsManifest::load(manifest_path)?;
    let exports = manifest.exports.as_ref().ok_or_else(|| {
        "💥 No [exports] section in hookups.toml. Nothing to export! 📦".to_string()
    })?;

    let crate_name = match exports.name.as_deref() {
        Some(name) => name,
        None => DEFAULT_EXPORT_CRATE_NAME,
    };
    validate_export_crate_name(crate_name)?;
    let crate_version = match exports.version.as_deref() {
        Some(ver) => ver,
        None => DEFAULT_EXPORT_VERSION,
    };
    let crate_desc = match exports.description.as_deref() {
        Some(desc) => desc,
        None => DEFAULT_EXPORT_DESC,
    };

    let manifest_parent = std::path::Path::new(manifest_path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));

    // Pre-validate all exported source files before creating directories on disk.
    // Prefer paths relative to `manifest_path`'s parent directory, falling back to
    // validated relative paths under the current working directory.
    let mut validated_sources: Vec<(
        String,
        std::path::PathBuf,
        bool,
        &manifest::ExportModuleConfig,
    )> = Vec::with_capacity(exports.modules.len());
    for (source_file, module_config) in &exports.modules {
        let rel_src = validate_relative_source_path(source_file)?;
        let manifest_src = manifest_parent.join(&rel_src);
        let (resolved_src, is_manifest_rel) = if manifest_src.is_file() {
            (manifest_src, true)
        } else {
            let cwd_src = std::path::PathBuf::from(&rel_src);
            if cwd_src.is_file() {
                (cwd_src, false)
            } else {
                return Err(format!(
                    "📁 Export source file '{}' not found relative to '{manifest_path}'.",
                    manifest_src.display()
                ));
            }
        };
        validated_sources.push((rel_src, resolved_src, is_manifest_rel, module_config));
    }
    validated_sources.sort_by(|(a, ..), (b, ..)| a.cmp(b));

    let output_dir_path = manifest_parent
        .join("target")
        .join("export")
        .join(crate_name);
    let src_dir_path = output_dir_path.join("src");

    std::fs::create_dir_all(&src_dir_path)
        .map_err(|e| format!("📁 Failed to create export dir: {e}"))?;

    let mut engine = rename::RenameEngine::new();
    engine.apply_overrides(&manifest.rename);

    let hr_lang_dep = if let Some(hr_root) = locate_hr_lang_crate_root(manifest_parent) {
        let dep_path = match relative_path_between(&output_dir_path, &hr_root) {
            Some(rel) => rel,
            None => hr_root,
        };
        let path_str = dep_path.to_string_lossy().replace('\\', "/");
        format!(
            "hr-lang = {{ version = \"{}\", path = \"{}\" }}",
            toml_escape_basic_string(HR_LANG_CRATE_VERSION),
            toml_escape_basic_string(&path_str),
        )
    } else {
        format!(
            "hr-lang = {{ version = \"{}\", default-features = false, features = [\"std\", \"templates-std\"] }}",
            toml_escape_basic_string(HR_LANG_CRATE_VERSION),
        )
    };

    let cargo_toml = format!(
        "[workspace]\n\n\
         [package]\n\
         name = \"{}\"\n\
         version = \"{}\"\n\
         edition = \"2021\"\n\
         description = \"{}\"\n\n\
         [dependencies]\n\
         {hr_lang_dep}\n",
        toml_escape_basic_string(crate_name),
        toml_escape_basic_string(crate_version),
        toml_escape_basic_string(crate_desc),
    );
    std::fs::write(output_dir_path.join("Cargo.toml"), cargo_toml)
        .map_err(|e| format!("📁 Failed to write Cargo.toml: {e}"))?;

    let mut lib_rs = String::from(
        "//! Auto-generated by `hr-lang export`. Do not edit.\n\
         //!\n\
         //! This crate wraps HR-Lang functions for use from Rust.\n\n\
         use std::sync::{Mutex, OnceLock};\n\
         use hr_lang::interpreter;\n\
         use hr_lang::interpreter::env::Env;\n\
         use hr_lang::interpreter::value::Value;\n\
         use hr_lang::lexer;\n\
         use hr_lang::middle;\n\
         use hr_lang::parser;\n\n",
    );

    let mut used_mod_names = std::collections::HashSet::new();
    for (rel_src, resolved_src, is_manifest_rel, module_config) in &validated_sources {
        let raw_mod_name = match module_config.alias.as_deref() {
            Some(alias) => alias,
            None => match rel_src.strip_suffix(".hr") {
                Some(stem) => stem,
                None => rel_src,
            },
        };
        let mut rust_module_name = sanitize_rust_identifier(raw_mod_name, "hr_module", "mod");
        if !used_mod_names.insert(rust_module_name.clone()) {
            let mut suffix = 2usize;
            loop {
                let base = match rust_module_name.strip_prefix("r#") {
                    Some(s) => s,
                    None => &rust_module_name,
                };
                let candidate = format!("{base}_{suffix}");
                if used_mod_names.insert(candidate.clone()) {
                    rust_module_name = candidate;
                    break;
                }
                suffix += 1;
            }
        }

        // `src_dir_path` is `<manifest_parent>/target/export/<crate_name>/src`,
        // so `../../../../<rel_src>` resolves cleanly back to `<manifest_parent>/<rel_src>`.
        let include_rel = if *is_manifest_rel {
            format!("../../../../{rel_src}")
        } else {
            relative_path_between(&src_dir_path, resolved_src)
                .unwrap_or_else(|| resolved_src.clone())
                .to_string_lossy()
                .replace('\\', "/")
        };

        lib_rs.push_str(&format!("pub mod {rust_module_name} {{\n"));
        lib_rs.push_str("    use super::*;\n\n");
        lib_rs.push_str(&format!(
            "    const HR_SOURCE: &str = include_str!({include_rel:?});\n\
             \x20   static MODULE_ENV: OnceLock<Result<Mutex<Env>, String>> = OnceLock::new();\n\n\
             \x20   fn module_env() -> Result<&'static Mutex<Env>, String> {{\n\
             \x20       MODULE_ENV\n\
             \x20           .get_or_init(|| {{\n\
             \x20               let tokens = lexer::tokenize(HR_SOURCE)\n\
             \x20                   .map_err(|e| format!(\"Lex error: {{e:?}}\"))?;\n\
             \x20               let mut program = parser::parse(tokens)\n\
             \x20                   .map_err(|e| format!(\"Parse error: {{e:?}}\"))?;\n\
             \x20               middle::desugar_templates_and_normalize_types(&mut program.items);\n\
             \x20               middle::weave_stans_in_items(&mut program.items);\n\
             \x20               let mut env = Env::new();\n\
             \x20               interpreter::load_module_into_env(&program, &mut env)\n\
             \x20                   .map_err(|e| format!(\"Init error: {{e:?}}\"))?;\n\
             \x20               Ok(Mutex::new(env))\n\
             \x20           }})\n\
             \x20           .as_ref()\n\
             \x20           .map_err(Clone::clone)\n\
             \x20   }}\n\n"
        ));

        let mut used_fn_names = std::collections::HashSet::new();
        for func_name in &module_config.functions {
            let mapped = engine.to_rust(func_name);
            let mut rust_name = sanitize_rust_identifier(&mapped, "hr_fn", "fn");
            if !used_fn_names.insert(rust_name.clone()) {
                let mut suffix = 2usize;
                loop {
                    let base = match rust_name.strip_prefix("r#") {
                        Some(s) => s,
                        None => &rust_name,
                    };
                    let candidate = format!("{base}_{suffix}");
                    if used_fn_names.insert(candidate.clone()) {
                        rust_name = candidate;
                        break;
                    }
                    suffix += 1;
                }
            }

            let safe_doc_hr = func_name.replace(['\r', '\n', '`'], " ");
            lib_rs.push_str(&format!(
                "    /// Calls the HR-Lang function `{safe_doc_hr}` (exported as `{rust_name}`).\n"
            ));
            lib_rs.push_str(&format!(
                "    pub fn {rust_name}(args: Vec<Value>) -> Result<Value, String> {{\n"
            ));
            lib_rs.push_str("        let env_lock = module_env()?;\n");
            lib_rs.push_str("        let mut env = env_lock\n");
            lib_rs.push_str("            .lock()\n");
            lib_rs.push_str(
                "            .map_err(|e| format!(\"Environment lock poisoned: {e}\"))?;\n",
            );
            lib_rs.push_str(&format!(
                "        interpreter::call_function_in_env(&mut env, {func_name:?}, &args)\n"
            ));
            lib_rs.push_str("            .map_err(|e| format!(\"Runtime error: {e:?}\"))\n");
            lib_rs.push_str("    }\n\n");
        }

        lib_rs.push_str("}\n\n");
    }

    std::fs::write(src_dir_path.join("lib.rs"), lib_rs)
        .map_err(|e| format!("📁 Failed to write lib.rs: {e}"))?;

    Ok(output_dir_path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_registry_basic() {
        let mut registry = HookupRegistry::new();
        registry.register_fn("test_mod", "hello", |_args, _span| {
            Ok(Value::Str("world".to_string()))
        });

        assert!(registry.has_module("test_mod"));
        assert!(!registry.has_module("nonexistent"));

        let span = Span::new(0, 0, 0, 0);
        let result = registry.call("test_mod", "hello", &[], span).unwrap();
        assert!(matches!(result, Value::Str(s) if s == "world"));
    }

    #[test]
    fn test_registry_unknown_module() {
        let registry = HookupRegistry::new();
        let span = Span::new(0, 0, 0, 0);
        let err = registry.call("nope", "func", &[], span);
        assert!(err.is_err());
    }

    #[test]
    fn test_registry_unknown_function() {
        let mut registry = HookupRegistry::new();
        registry.register_fn("mod", "exists", |_, _| Ok(Value::Void));

        let span = Span::new(0, 0, 0, 0);
        let err = registry.call("mod", "nope", &[], span);
        assert!(err.is_err());
    }

    #[test]
    fn test_try_call_hookup_none_for_unknown() {
        // The global registry may or may not be initialized,
        // but "zzz_nonexistent" should never be registered.
        let result = try_call_hookup("zzz_nonexistent", "func", &[], Span::new(0, 0, 0, 0));
        assert!(result.is_none());
    }

    #[test]
    fn test_list_modules_and_functions() {
        let mut registry = HookupRegistry::new();
        registry.register_fn("alpha", "one", |_, _| Ok(Value::Void));
        registry.register_fn("alpha", "two", |_, _| Ok(Value::Void));
        registry.register_fn("beta", "three", |_, _| Ok(Value::Void));

        let mut modules = registry.list_modules();
        modules.sort();
        assert_eq!(modules, vec!["alpha", "beta"]);

        let mut fns = registry.list_functions("alpha");
        fns.sort();
        assert_eq!(fns, vec!["one", "two"]);
    }
}
