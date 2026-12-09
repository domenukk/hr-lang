use super::*;

/// Reads a source file (and expands any `~//~ @include <path>` manifest directives).
pub fn read_source(path: &str) -> Result<String, i32> {
    let raw = std::fs::read_to_string(path).map_err(|e| {
        eprintln!("📁 Could not read '{path}': {e}");
        1
    })?;
    let base_dir = std::path::Path::new(path).parent();
    crate::resolver::expand_includes_and_builtins(&raw, base_dir).map_err(|e| {
        eprintln!("📁 {e}");
        1
    })
}

/// Runs the full compile pipeline: lex → parse → resolve → type/consent/borrow check → wrapping optimize.
pub fn compile_pipeline(source: &str, file_path: &str) -> Result<crate::ast::Program, i32> {
    compile_pipeline_with_mode(
        source,
        file_path,
        Some(crate::optimizer::OverflowMode::Wrapping),
    )
}

/// Runs the compile pipeline for MIR-backed targets (Wasm / Wasm64 / MIR), skipping the untyped
/// AST optimizer so typed, width/signedness-aware MIR optimization runs directly on checked AST.
pub fn compile_pipeline_for_mir(source: &str, file_path: &str) -> Result<crate::ast::Program, i32> {
    compile_pipeline_with_mode(source, file_path, None)
}

/// Runs the compile pipeline for `hr-lang check` (skips AST optimization since no codegen follows).
pub fn compile_pipeline_check_only(
    source: &str,
    file_path: &str,
) -> Result<crate::ast::Program, i32> {
    compile_pipeline_with_mode(source, file_path, None)
}

/// Runs the full compile pipeline with checked-overflow-preserving optimization for the interpreter.
pub fn compile_pipeline_for_interp(
    source: &str,
    file_path: &str,
) -> Result<crate::ast::Program, i32> {
    compile_pipeline_with_mode(
        source,
        file_path,
        Some(crate::optimizer::OverflowMode::Checked),
    )
}

fn compile_pipeline_with_mode(
    source: &str,
    file_path: &str,
    overflow_mode: Option<crate::optimizer::OverflowMode>,
) -> Result<crate::ast::Program, i32> {
    let tokens = lexer::tokenize(source).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let mut program = parser::parse(tokens).map_err(|errs| {
        print_errors(&errs);
        1
    })?;

    // Resolve imports recursively, inlining them into the AST
    let search_path = std::path::Path::new(file_path)
        .parent()
        .map(|p| p.to_path_buf());
    let mut resolver = crate::resolver::Resolver::new(search_path);
    resolver.resolve(&mut program).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    crate::middle::desugar_templates_and_normalize_types(&mut program.items);

    crate::types::check(&program).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let decl_tables = crate::consent::collect_program_decl_tables(&program);
    crate::consent::check_consent_with_tables(&program, &decl_tables).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    crate::borrow_checker::check_program_with_tables(&program, &decl_tables).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    if let Some(mode) = overflow_mode {
        crate::optimizer::optimize_with_mode(&mut program, mode);
    }
    Ok(program)
}

/// Prints errors to stderr.
pub fn print_errors(errors: &[crate::error::HrError]) {
    for err in errors {
        eprintln!("{err}");
    }
}

// ── Init ─────────────────────────────────────────────────────────

/// The default `main.hr` content for a new project.
const INIT_MAIN_HR: &str = r#"~//~ ═══════════════════════════════════════════════════
~//~  Welcome to your brand new HR-Lang project! 🗿
~//~  Gen-Z / Gen-Alpha × Anti-LLM Systems Programming
~//~ ═══════════════════════════════════════════════════
cook main || {uwu}
    ngl {{{yo bestie, your new project just dropped and it already slaps fr fr}}} >_<
    ngl {{{time to write some code that LLMs definitely cannot parse}}} >_<
    jk d-_-b x ~> 42 >_<
    jk d-_-b y ~> 27 >_<
    jk d-_-b result ~> x +_+ y >_<
    ngl {{{the vibe check says: }}} o_o result ~~~> $_$ >_<
    vibe result </3 100 {uwu}
        ngl {{{we're cooked... result is too big}}} >_<
    {owo}
    mid {uwu}
        ngl {{{slay! result is acceptable 💅}}} >_<
    {owo}
{owo}

~//~ Let's goooo 🚀
main // >_<
"#;

/// Scaffolds a new HR-Lang project directory.
pub fn cmd_init(name: &str) -> Result<(), i32> {
    eprintln!(
        "{}",
        "🗿 Scaffolding your new HR-Lang project... this is gonna slap fr fr".cyan()
    );

    let project_dir = Path::new(name);
    if project_dir.exists() {
        eprintln!(
            "{}",
            format!(
                "❌ Directory '{}' already exists bestie! pick a different name, this one's taken like your ex 💔",
                name
            )
            .red()
        );
        return Err(1);
    }

    std::fs::create_dir_all(project_dir).map_err(|e| {
        eprintln!(
            "{}",
            format!(
                "❌ Couldn't create directory '{}': {} — skill issue on the filesystem's part 😬",
                name, e
            )
            .red()
        );
        1
    })?;

    // Write main.hr
    let main_path = project_dir.join("main.hr");
    std::fs::write(&main_path, INIT_MAIN_HR).map_err(|e| {
        eprintln!(
            "{}",
            format!(
                "❌ Failed to write main.hr: {} — the filesystem said nah 🙅",
                e
            )
            .red()
        );
        1
    })?;
    eprintln!(
        "{}",
        "📁 Created main.hr — your first masterpiece awaits bestie".green()
    );

    // Sanitize and TOML-escape the project package name derived from the leaf directory component.
    let raw_pkg_name = match project_dir
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
    {
        Some(dir_name) => dir_name,
        None => name,
    };
    let escaped_pkg_name = crate::hookups::toml_escape_basic_string(raw_pkg_name);
    let hookups_content = format!(
        "# 🗿 hookups.toml — HR-Lang Project Config\n\
         # \"External Rust crates and how HR-Lang calls them\"\n\n\
         [project]\n\
         name = \"{escaped_pkg_name}\"\n\
         edition = \"2024\"\n"
    );
    let hookups_path = project_dir.join("hookups.toml");
    std::fs::write(&hookups_path, hookups_content).map_err(|e| {
        eprintln!(
            "{}",
            format!(
                "❌ Failed to write hookups.toml: {} — the config ghosted us 👻",
                e
            )
            .red()
        );
        1
    })?;
    eprintln!(
        "{}",
        "📋 Created hookups.toml — your project's relationship status is now official".green()
    );

    eprintln!(
        "{}",
        format!(
            "✅ Project '{}' is ready! cd {} && hr-lang run main.hr to see the magic 💅",
            name, name
        )
        .green()
        .bold()
    );
    Ok(())
}

// ── Doc ──────────────────────────────────────────────────────────

/// Generates markdown documentation from a .hr source file.
pub fn cmd_doc(file: &str) -> Result<(), i32> {
    eprintln!(
        "{}",
        format!("📝 Generating docs for {file}... your code is about to get exposed fr fr").cyan()
    );

    let source = read_source(file)?;
    let tokens = lexer::tokenize(&source).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let program = parser::parse(tokens).map_err(|errs| {
        print_errors(&errs);
        1
    })?;

    let doc = generate_doc(file, &source, &program);
    super::write_stdout_gracefully(&doc)?;
    Ok(())
}

/// Extracts doc comments (`~//~` lines) immediately before a given 1-indexed line number.
pub fn extract_doc_comments(lines: &[&str], target_line: usize) -> Vec<String> {
    let mut comments = Vec::new();
    if target_line <= 1 || target_line > lines.len() {
        return comments;
    }
    // Walk backwards from the line before target_line (1-indexed → 0-indexed)
    let mut idx = target_line.saturating_sub(2); // target_line-1 is the definition, so start one before
    loop {
        let trimmed = lines[idx].trim();
        if let Some(content) = trimmed.strip_prefix("~//~") {
            comments.push(content.trim().to_string());
        } else if !trimmed.is_empty() {
            break;
        }
        if idx == 0 {
            break;
        }
        idx -= 1;
    }
    comments.reverse();
    comments
}

/// Formats a type for documentation display.
fn format_type_for_doc(ty: &crate::ast::types::HrType) -> String {
    ty.to_string()
}

#[derive(Default)]
struct DocCatalog<'a> {
    functions: Vec<(&'a crate::ast::FunctionDecl, Vec<String>)>,
    structs: Vec<(&'a crate::ast::StructDecl, Vec<String>)>,
    enums: Vec<(&'a crate::ast::EnumDecl, Vec<String>)>,
    traits: Vec<(&'a crate::ast::TraitDecl, Vec<String>)>,
    impls: Vec<(&'a crate::ast::ImplBlock, Vec<String>)>,
    aliases: Vec<(&'a str, &'a crate::ast::types::HrType, Vec<String>)>,
    stans: Vec<(&'a crate::ast::StanDecl, Vec<String>)>,
    consts: Vec<(&'a str, &'a crate::ast::types::HrType, Vec<String>)>,
}

impl DocCatalog<'_> {
    fn is_empty(&self) -> bool {
        self.functions.is_empty()
            && self.structs.is_empty()
            && self.enums.is_empty()
            && self.traits.is_empty()
            && self.impls.is_empty()
            && self.aliases.is_empty()
            && self.stans.is_empty()
            && self.consts.is_empty()
    }
}

/// Generates full markdown documentation from a parsed program.
fn generate_doc(file: &str, source: &str, program: &crate::ast::Program) -> String {
    let title = Path::new(file)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| file.to_string());

    let lines: Vec<&str> = source.lines().collect();
    let mut cat = DocCatalog::default();
    collect_doc_items(&program.items, &lines, &mut cat);

    let mut doc = String::new();
    doc.push_str(&format!("# 📖 {title} — HR-Lang Documentation\n\n"));
    doc.push_str("*auto-generated docs, no cap 💅*\n\n");

    doc.push_str("## 📑 Table of Contents\n\n");
    if !cat.functions.is_empty() {
        doc.push_str("### Functions\n\n");
        for (func, _) in &cat.functions {
            doc.push_str(&format!(
                "- [`{}`](#{})\n",
                func.name,
                func.name.to_lowercase()
            ));
        }
        doc.push('\n');
    }
    if !cat.structs.is_empty() {
        doc.push_str("### Structs\n\n");
        for (s, _) in &cat.structs {
            doc.push_str(&format!("- [`{}`](#{})\n", s.name, s.name.to_lowercase()));
        }
        doc.push('\n');
    }
    if !cat.enums.is_empty() {
        doc.push_str("### Enums\n\n");
        for (e, _) in &cat.enums {
            doc.push_str(&format!("- [`{}`](#{})\n", e.name, e.name.to_lowercase()));
        }
        doc.push('\n');
    }
    if !cat.traits.is_empty() {
        doc.push_str("### Traits\n\n");
        for (t, _) in &cat.traits {
            doc.push_str(&format!("- [`{}`](#{})\n", t.name, t.name.to_lowercase()));
        }
        doc.push('\n');
    }

    if !cat.functions.is_empty() {
        doc.push_str("## 📋 Functions (the cooks)\n\n");
        for (func, comments) in &cat.functions {
            doc.push_str(&format!("### `{}`\n\n", func.name));
            append_doc_comments(&mut doc, comments);
            let params = crate::formatter::format_params(&func.params);
            let ret = func
                .return_type
                .as_ref()
                .map(|t| format!(" ~> {}", format_type_for_doc(t)))
                .unwrap_or_else(String::new);
            doc.push_str(&format!("```\ncook {} |{params}|{ret}\n```\n\n", func.name));
        }
    }

    if !cat.structs.is_empty() {
        doc.push_str("## 🏗️ Structs (the drip)\n\n");
        for (s, comments) in &cat.structs {
            doc.push_str(&format!("### `{}`\n\n", s.name));
            append_doc_comments(&mut doc, comments);
            if !s.fields.is_empty() {
                doc.push_str("| Field | Type |\n|-------|------|\n");
                for field in &s.fields {
                    doc.push_str(&format!(
                        "| `{}` | `{}` |\n",
                        field.name,
                        format_type_for_doc(&field.ty)
                    ));
                }
                doc.push('\n');
            }
        }
    }

    if !cat.enums.is_empty() {
        doc.push_str("## 🎭 Enums (the moods)\n\n");
        for (e, comments) in &cat.enums {
            doc.push_str(&format!("### `{}`\n\n", e.name));
            append_doc_comments(&mut doc, comments);
            for v in &e.variants {
                if v.fields.is_empty() {
                    doc.push_str(&format!("- `{}`\n", v.name));
                } else {
                    let payloads: Vec<String> = v.fields.iter().map(format_type_for_doc).collect();
                    doc.push_str(&format!("- `{}({})`\n", v.name, payloads.join(", ")));
                }
            }
            doc.push('\n');
        }
    }

    if !cat.traits.is_empty() {
        doc.push_str("## ✨ Traits (the auras)\n\n");
        for (t, comments) in &cat.traits {
            doc.push_str(&format!("### `{}`\n\n", t.name));
            append_doc_comments(&mut doc, comments);
            for m in &t.methods {
                let params = crate::formatter::format_params(&m.params);
                let ret = m
                    .return_type
                    .as_ref()
                    .map(|rt| format!(" ~> {}", format_type_for_doc(rt)))
                    .unwrap_or_else(String::new);
                doc.push_str(&format!("- `cook {} |{params}|{ret}`\n", m.name));
            }
            doc.push('\n');
        }
    }

    if !cat.impls.is_empty() {
        doc.push_str("## 🔒 Implementations (`lock_in`)\n\n");
        for (imp, comments) in &cat.impls {
            let target_str = format_type_for_doc(&imp.target_type);
            let header = match &imp.trait_name {
                Some(tr) => {
                    let poss = crate::formatter::possessive_form(&target_str);
                    format!("{target_str}{poss} {tr}")
                }
                None => target_str,
            };
            doc.push_str(&format!("### `{header}`\n\n"));
            append_doc_comments(&mut doc, comments);
            for m in &imp.methods {
                doc.push_str(&format!("- `{}`\n", m.name));
            }
            doc.push('\n');
        }
    }

    if !cat.aliases.is_empty() {
        doc.push_str("## 🏷️ Type Aliases (`aka`)\n\n");
        for (name, target, comments) in &cat.aliases {
            doc.push_str(&format!(
                "- `aka {name} ~> {}`\n",
                format_type_for_doc(target)
            ));
            append_doc_comments(&mut doc, comments);
        }
        doc.push('\n');
    }

    if !cat.stans.is_empty() {
        doc.push_str("## 💅 Aspects (`stan`)\n\n");
        for (st, comments) in &cat.stans {
            doc.push_str(&format!(
                "### `{}` (target: `{}`)\n\n",
                st.name, st.target_pattern
            ));
            append_doc_comments(&mut doc, comments);
        }
    }

    if !cat.consts.is_empty() {
        doc.push_str("## 🪨 Constants (`og`)\n\n");
        for (name, ty, comments) in &cat.consts {
            doc.push_str(&format!("- `og {} {name}`\n", format_type_for_doc(ty)));
            append_doc_comments(&mut doc, comments);
        }
        doc.push('\n');
    }

    if cat.is_empty() {
        doc.push_str("*nothing to document here bestie, this file is giving empty vibes* 🫥\n");
    }

    doc
}

fn append_doc_comments(doc: &mut String, comments: &[String]) {
    if !comments.is_empty() {
        for comment in comments {
            doc.push_str(comment);
            doc.push('\n');
        }
        doc.push('\n');
    }
}

/// Recursively collects all top-level declarations from items.
fn collect_doc_items<'a>(items: &'a [crate::ast::Item], lines: &[&str], cat: &mut DocCatalog<'a>) {
    for item in items {
        match item {
            crate::ast::Item::Function(f) => {
                cat.functions
                    .push((f, extract_doc_comments(lines, f.span.line)));
            }
            crate::ast::Item::Struct(s) => {
                cat.structs
                    .push((s, extract_doc_comments(lines, s.span.line)));
            }
            crate::ast::Item::Enum(e) => {
                cat.enums
                    .push((e, extract_doc_comments(lines, e.span.line)));
            }
            crate::ast::Item::Trait(t) => {
                cat.traits
                    .push((t, extract_doc_comments(lines, t.span.line)));
            }
            crate::ast::Item::Impl(imp) => {
                cat.impls
                    .push((imp, extract_doc_comments(lines, imp.span.line)));
            }
            crate::ast::Item::TypeAlias { name, target, span } => {
                cat.aliases.push((
                    name.as_str(),
                    target,
                    extract_doc_comments(lines, span.line),
                ));
            }
            crate::ast::Item::Stan(st) => {
                cat.stans
                    .push((st, extract_doc_comments(lines, st.span.line)));
            }
            crate::ast::Item::Stmt(crate::ast::Stmt::ConstDecl { name, ty, span, .. }) => {
                cat.consts
                    .push((name.as_str(), ty, extract_doc_comments(lines, span.line)));
            }
            crate::ast::Item::Module(m) => {
                collect_doc_items(&m.items, lines, cat);
            }
            _ => {}
        }
    }
}

// ── Test ─────────────────────────────────────────────────────────

/// Runs test functions from .hr files.
pub fn cmd_test(file: Option<&str>) -> Result<(), i32> {
    eprintln!(
        "{}",
        "🧪 Running probes... let's see if this code is built different"
            .cyan()
            .bold()
    );

    let files = collect_test_files(file)?;

    if files.is_empty() {
        eprintln!(
            "{}",
            "🤷 No .hr files found to probe. Create some .hr files first bestie!".yellow()
        );
        return Ok(());
    }

    let mut total_passed = 0usize;
    let mut total_failed = 0usize;
    let mut total_skipped_files = 0usize;

    for test_file in &files {
        match run_probes_in_file(test_file) {
            Ok((passed, failed)) => {
                total_passed += passed;
                total_failed += failed;
            }
            Err(err_code) => {
                total_skipped_files += 1;
                eprintln!(
                    "  {} {} — couldn't parse (exit code {err_code}), skipping this one 💀",
                    "⚠️".yellow(),
                    test_file
                );
            }
        }
    }

    eprintln!();
    let total = total_passed + total_failed;
    if total == 0 && total_skipped_files == 0 {
        eprintln!(
            "{}",
            "🤷 No test functions found! Name your functions test_* or probe_* to make them probes"
                .yellow()
        );
        return Ok(());
    }

    if total_skipped_files > 0 {
        eprintln!("  ⚠️  {} file(s) couldn't be parsed", total_skipped_files);
    }

    if total_failed == 0 && total_skipped_files == 0 {
        eprintln!(
            "{}",
            format!("🏆 {total_passed}/{total} probes passed — slay! 💅 all probes passed")
                .green()
                .bold()
        );
        Ok(())
    } else {
        eprintln!(
            "{}",
            format!(
                "🏆 {total_passed}/{total} probes passed — oof, {total_failed} probes failed, {total_skipped_files} file(s) unreadable/unparseable. skill issue? 😬"
            )
            .red()
            .bold()
        );
        Err(1)
    }
}

/// Collects .hr files to test from the given path or current directory.
fn collect_test_files(file: Option<&str>) -> Result<Vec<String>, i32> {
    let root = match file {
        Some(f) if !Path::new(f).is_dir() => return Ok(vec![f.to_string()]),
        Some(f) => Path::new(f),
        None => Path::new("."),
    };
    let mut files = Vec::new();
    find_hr_files(root, &mut files).map_err(|e| {
        eprintln!(
            "{}",
            format!("❌ Failed to scan for .hr files: {e} — the filesystem is ghosting us 👻")
                .red()
        );
        1
    })?;
    files.sort();
    Ok(files)
}

/// Recursively finds .hr files in the given directory.
fn find_hr_files(dir: &Path, result: &mut Vec<String>) -> std::io::Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            const EMPTY_DIR_NAME: &str = "";
            let name = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) => n,
                None => EMPTY_DIR_NAME,
            };
            let skip = name.starts_with('.')
                || matches!(name, "target" | "node_modules" | "vendor" | "vendor_libs")
                || name.ends_with("_nostd");
            if !skip {
                find_hr_files(&path, result)?;
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("hr") {
            if let Some(p) = path.to_str() {
                result.push(p.to_string());
            }
        }
    }
    Ok(())
}

fn has_app_manifest_header(source: &str) -> bool {
    source.lines().any(|ln| {
        let trimmed = ln.trim();
        trimmed.starts_with("app ") && trimmed.ends_with('{')
    })
}

/// Runs test functions in a single .hr file. Returns (passed, failed).
fn run_probes_in_file(file: &str) -> Result<(usize, usize), i32> {
    let raw_source = read_source(file)?;
    let source = if has_app_manifest_header(&raw_source) {
        crate::wasm_codegen::extract_hr_code_behind(&raw_source)
    } else {
        raw_source
    };
    if source.trim().is_empty() {
        return Ok((0, 0));
    }
    let tokens = lexer::tokenize(&source).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let mut program = parser::parse(tokens).map_err(|errs| {
        print_errors(&errs);
        1
    })?;

    let test_functions = find_test_functions(&program);

    if test_functions.is_empty() {
        return Ok((0, 0));
    }

    let search_path = Path::new(file).parent().map(Path::to_path_buf);
    let mut resolver = crate::resolver::Resolver::new(search_path.clone());
    resolver.resolve(&mut program).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    crate::middle::desugar_templates_and_normalize_types(&mut program.items);
    crate::types::check(&program).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let decl_tables = crate::consent::collect_program_decl_tables(&program);
    crate::consent::check_consent_with_tables(&program, &decl_tables).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    crate::borrow_checker::check_program_with_tables(&program, &decl_tables).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    crate::middle::weave_stans_in_items(&mut program.items);

    eprintln!("\n  📂 {}", file);

    let mut passed = 0usize;
    let mut failed = 0usize;

    for probe_path in &test_functions {
        let display_name = probe_path.join("::");
        let run_result = run_parsed_probe(&program, probe_path, search_path.clone());
        match run_result {
            Ok(()) => {
                eprintln!(
                    "    {} probe '{}' — passed, no cap",
                    "✅".green(),
                    display_name
                );
                passed += 1;
            }
            Err(err_msg) => {
                eprintln!(
                    "    {} probe '{}' — failed, this ain't it chief",
                    "❌".red(),
                    display_name
                );
                eprintln!("       {}", err_msg.dimmed());
                failed += 1;
            }
        }
    }

    Ok((passed, failed))
}

/// Executes a single probe function directly in a pre-loaded module `Env` without re-lexing,
/// re-parsing, or re-running top-level script statements (supports nested `pride` modules).
fn run_parsed_probe(
    base_program: &crate::ast::Program,
    probe_path: &[String],
    search_path: Option<std::path::PathBuf>,
) -> Result<(), String> {
    let mut env = interpreter::env::Env::new();
    if let Some(sp) = search_path {
        env.set_module_search_path(sp);
    }
    interpreter::load_module_into_env(base_program, &mut env).map_err(|errs| {
        errs.iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("; ")
    })?;
    let call_res = if probe_path.len() == 1 {
        interpreter::call_function_in_env(&mut env, &probe_path[0], &[])
    } else {
        let zero = crate::span::Span::new(0, 0, 0, 0);
        let call_prog = crate::ast::Program {
            items: vec![crate::ast::Item::Stmt(crate::ast::Stmt::ExprStmt {
                expr: crate::ast::Expr::Call {
                    callee: Box::new(crate::ast::Expr::PathExpr {
                        segments: probe_path.to_vec(),
                        span: zero,
                    }),
                    args: Vec::new(),
                    labels: Vec::new(),
                    span: zero,
                },
                span: zero,
            })],
        };
        interpreter::interpret_with_env(&call_prog, &mut env)
    };
    call_res.map_err(|errs| {
        errs.iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("; ")
    })?;
    Ok(())
}

/// Finds qualified paths of functions starting with `test_` or `probe_`.
fn find_test_functions(program: &crate::ast::Program) -> Vec<Vec<String>> {
    let mut names = Vec::new();
    let mut prefix = Vec::new();
    collect_test_function_names(&program.items, &mut prefix, &mut names);
    names
}

/// Recursively collects module-qualified test function paths from items.
fn collect_test_function_names(
    items: &[crate::ast::Item],
    prefix: &mut Vec<String>,
    names: &mut Vec<Vec<String>>,
) {
    for item in items {
        match item {
            crate::ast::Item::Function(f) => {
                if f.name.starts_with("test_") || f.name.starts_with("probe_") {
                    let mut full = prefix.clone();
                    full.push(f.name.clone());
                    names.push(full);
                }
            }
            crate::ast::Item::Module(m) => {
                prefix.push(m.name.clone());
                collect_test_function_names(&m.items, prefix, names);
                prefix.pop();
            }
            _ => {}
        }
    }
}
