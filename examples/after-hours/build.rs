//! Build script for after-hours: compiles HR-Lang source to native object code.
//!
//! Discovers all `.hr` files in `src/hr_files/`, runs the full HR-Lang pipeline
//! (lex → parse → type check → consent check → LLVM codegen), and emits
//! native `.o` files that cargo links into the final binary.

use std::{env, path::PathBuf, process::Command};

fn main() {
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let hr_dir = PathBuf::from("src/hr_files");

    // Recompile if HR source files change
    println!("cargo:rerun-if-changed=src/hr_files");

    // Discover and compile all .hr files
    let entries = std::fs::read_dir(&hr_dir).expect("Failed to read src/hr_files/");
    for entry in entries {
        let entry = entry.expect("Failed to read directory entry");
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "hr") {
            compile_hr_file(&path, &out_dir);
        }
    }

    // Link math library (needed by some LLVM-generated code)
    println!("cargo:rustc-link-lib=dylib=m");
}

/// Compiles a single `.hr` file through the full HR-Lang pipeline to a `.o` object,
/// then wraps it in a static archive (.a) for cargo linking.
fn compile_hr_file(path: &std::path::Path, out_dir: &std::path::Path) {
    let file_stem = path
        .file_stem()
        .expect("HR file has no stem")
        .to_string_lossy();

    eprintln!("🔥 Compiling {file_stem}.hr → {file_stem}.o");

    let source = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("Failed to read {}: {e}", path.display()));

    let tokens = hr_lang::lexer::tokenize(&source)
        .unwrap_or_else(|e| panic!("Lex error in {}: {e:?}", path.display()));
    let program = hr_lang::parser::parse(tokens)
        .unwrap_or_else(|e| panic!("Parse error in {}: {e:?}", path.display()));
    hr_lang::types::check(&program)
        .unwrap_or_else(|e| panic!("Type error in {}: {e:?}", path.display()));
    hr_lang::consent::check_consent(&program)
        .unwrap_or_else(|e| panic!("Consent error in {}: {e:?}", path.display()));

    let obj_path = out_dir.join(format!("{file_stem}.o"));
    hr_lang::codegen::compile_to_object(
        &program,
        obj_path.to_str().expect("invalid path"),
        hr_lang::codegen::OptLevel::O2,
    )
    .unwrap_or_else(|e| panic!("Codegen error in {}: {e:?}", path.display()));

    // Create a static archive from the object file so cargo can link it
    let lib_path = out_dir.join(format!("lib{file_stem}.a"));
    let status = Command::new("ar")
        .args([
            "rcs",
            lib_path.to_str().unwrap(),
            obj_path.to_str().unwrap(),
        ])
        .status()
        .expect("Failed to run ar");
    assert!(status.success(), "ar failed to create archive");

    // Emit cargo link directives
    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static={file_stem}");
}
