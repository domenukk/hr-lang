//! Dedicated integration tests for HR-Lang Compiler Codegen Backends.

#[cfg(feature = "codegen")]
use hr_lang::codegen::{compile_to_llvm_ir, OptLevel};
use hr_lang::{lexer, parser};

fn parse_code(code: &str) -> hr_lang::ast::Program {
    let tokens = lexer::tokenize(code).expect("Lexing failed");
    parser::parse(tokens).expect("Parsing failed")
}

#[test]
#[cfg(feature = "codegen")]
fn test_llvm_ir_emission_basic_program() {
    let code = r#"
        cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
            cooked a +_+ b >_<
        {owo}

        cook main | | ~> d-_-b {uwu}
            cooked add 10 / 20 // >_<
        {owo}
    "#;

    let program = parse_code(code);
    let out_path = "/tmp/test_codegen_add.ll";
    let res = compile_to_llvm_ir(&program, out_path, OptLevel::O2);
    assert!(res.is_ok(), "LLVM IR generation failed: {:?}", res.err());

    let ir = std::fs::read_to_string(out_path).expect("Failed to read output IR");
    assert!(
        ir.contains("define"),
        "LLVM IR should contain function definitions"
    );
    assert!(
        ir.contains("add") || ir.contains("main"),
        "LLVM IR should reference function names"
    );

    std::fs::remove_file(out_path).expect("cleanup temp LLVM IR file");
}

#[test]
#[cfg(feature = "codegen")]
fn test_llvm_ir_emission_opt_levels() {
    let code = r#"
        cook compute |d-_-b x| ~> d-_-b {uwu}
            jk y ~> x *_* 2 >_<
            cooked y +_+ 1 >_<
        {owo}
    "#;

    let program = parse_code(code);

    let out_o0 = "/tmp/test_codegen_o0.ll";
    let ir_o0 = compile_to_llvm_ir(&program, out_o0, OptLevel::O0);
    assert!(ir_o0.is_ok(), "O0 LLVM IR compilation failed");
    let content_o0 = std::fs::read_to_string(out_o0).expect("Read O0 IR");
    std::fs::remove_file(out_o0).expect("cleanup O0 LLVM IR file");

    let out_o3 = "/tmp/test_codegen_o3.ll";
    let ir_o3 = compile_to_llvm_ir(&program, out_o3, OptLevel::O3);
    assert!(ir_o3.is_ok(), "O3 LLVM IR compilation failed");
    let content_o3 = std::fs::read_to_string(out_o3).expect("Read O3 IR");
    std::fs::remove_file(out_o3).expect("cleanup O3 LLVM IR file");

    assert!(
        content_o0.contains("alloca"),
        "O0 IR must contain alloca instructions"
    );
    assert!(
        !content_o3.contains("alloca"),
        "O3 IR must eliminate alloca instructions via SROA pass"
    );
}

#[test]
fn test_ast_monomorphization_backend_prep() {
    let code = r#"
        cook identity[T] |T x| ~> T {uwu}
            cooked x >_<
        {owo}

        cook main | | {uwu}
            jk a ~> identity 42 // >_<
            ngl a >_<
        {owo}
    "#;

    let program = parse_code(code);
    assert_eq!(
        program.items.len(),
        2,
        "Program should contain 2 top-level items"
    );
}
