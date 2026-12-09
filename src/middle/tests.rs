use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

static NEXT_TEST_DIR_ID: AtomicU64 = AtomicU64::new(1);

struct TempTestDir(std::path::PathBuf);

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        let id = NEXT_TEST_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "hr_middle_{}_{}_{}",
            prefix,
            std::process::id(),
            id
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).expect("clean existing temp test dir");
        }
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.0) {
            if err.kind() != std::io::ErrorKind::NotFound {
                eprintln!(
                    "warning: failed to remove temp dir '{}': {err}",
                    self.0.display()
                );
            }
        }
    }
}

#[test]
fn test_s11_5_resolver_and_middle_import_deduplication() {
    let tmp = TempTestDir::new("import_dedup");
    std::fs::write(
        tmp.path().join("helper_mod.hr"),
        "out cook magic || ~> d-_-b {uwu} cooked 42 >_< {owo}\n",
    )
    .expect("write helper_mod.hr");
    let src =
        "tax helper_mod >_<\ncook main || ~> d-_-b {uwu} cooked helper_mod's magic // >_< {owo}\n";
    let mut program =
        crate::parser::parse(crate::lexer::tokenize(src).expect("lex")).expect("parse");
    let mut resolver = crate::resolver::Resolver::new(Some(tmp.path().to_path_buf()));
    resolver.resolve(&mut program).expect("Resolver::resolve");
    let (prepared_items, _) = prepare_program(&program, Some(tmp.path())).expect("prepare_program");
    let count = prepared_items
        .iter()
        .filter(|it| matches!(it, Item::Module(m) if m.name == "helper_mod"))
        .count();
    assert_eq!(count, 1, "Expected 1 Item::Module for helper_mod");
}

#[test]
fn test_s11_5_gcc_variant_pattern_binding() {
    if let Err(err) = crate::gcc::ffi::LibGccJit::get() {
        assert!(
            std::env::var_os("HR_REQUIRE_GCCJIT").is_none(),
            "HR_REQUIRE_GCCJIT is set but libgccjit could not be loaded: {err:?}"
        );
        eprintln!("note: skipping test_s11_5_gcc_variant_pattern_binding (libgccjit unavailable)");
        return;
    }
    let tmp = TempTestDir::new("variant_bind");
    let bin_path = tmp.path().join("variant_bind_gcc");
    let src = "mood Boxed {uwu} Val(d-_-b), Empty {owo}\n\
        cook extract |Boxed b| ~> d-_-b {uwu}\n\
            vibe_check b {uwu} |> Boxed's Val(v) => cooked v +_+ 2 >_< xD |> _ => cooked 0 >_< xD {owo}\n\
            cooked 0 >_<\n\
        {owo}\n\
        cook main || ~> d-_-b {uwu} fr Boxed b ~> Boxed's Val 40 // >_< cooked extract b // >_< {owo}\n";
    let program = crate::parser::parse(crate::lexer::tokenize(src).expect("lex")).expect("parse");
    crate::gcc::compile(
        &program,
        bin_path.to_str().unwrap(),
        crate::gcc::GccOptLevel::O0,
    )
    .expect("GCC compile with Pattern::Variant binding");
    let status = std::process::Command::new(&bin_path)
        .status()
        .expect("run compiled binary");
    assert_eq!(status.code(), Some(42));
}

#[cfg(feature = "codegen")]
#[test]
fn test_s11_5_llvm_float_binops() {
    let src = "cook main || ~> d-_-b {uwu}\n\
        fr d-__-b a ~> 7.5 >_< fr d-__-b b ~> 2.5 >_< fr d-__-b rem ~> a %_% b >_<\n\
        vibe a <=/3 b {uwu} vibe rem <=3 0.1 {uwu} vibe a !_= b {uwu} cooked 42 >_< {owo} {owo} {owo}\n\
        cooked 0 >_<\n\
    {owo}\n";
    let program = crate::parser::parse(crate::lexer::tokenize(src).expect("lex")).expect("parse");
    assert_eq!(crate::codegen::jit_run(&program).expect("LLVM jit_run"), 42);
}
