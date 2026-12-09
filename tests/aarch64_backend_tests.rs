//! AArch64 cross-compilation backend tests.
//!
//! Verifies that HR-Lang programs can be compiled to AArch64 object files
//! and LLVM IR using the aarch64 backend. Tests parallel the M68K backend
//! test coverage and verify output is valid AArch64 ELF.

#[cfg(feature = "codegen")]
mod aarch64_codegen {
    use std::path::Path;

    use hr_lang::{
        ast::{types::HrType, Expr, FunctionDecl, Item, Param, Program, Stmt},
        codegen,
        span::Span,
    };

    fn dummy_span() -> Span {
        Span::new(1, 1, 0, 0)
    }

    /// Creates a minimal HR program with a main function that returns an integer.
    fn simple_program() -> Program {
        Program {
            items: vec![Item::Function(FunctionDecl {
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Int),
                body: vec![Stmt::Return {
                    value: Some(Expr::IntLit {
                        value: 42,
                        span: dummy_span(),
                    }),
                    span: dummy_span(),
                }],
                span: dummy_span(),
                is_public: false,
                type_params: vec![],
                where_clauses: vec![],
                lifetime_params: vec![],
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
            })],
        }
    }

    /// Creates an HR program with a function that takes a parameter and returns it.
    fn program_with_params() -> Program {
        Program {
            items: vec![Item::Function(FunctionDecl {
                name: "identity".to_string(),
                params: vec![Param {
                    name: "x".to_string(),
                    ty: HrType::Int,
                    is_mutable: false,
                    default_value: None,
                    span: dummy_span(),
                }],
                return_type: Some(HrType::Int),
                body: vec![Stmt::Return {
                    value: Some(Expr::Ident {
                        name: "x".to_string(),
                        span: dummy_span(),
                    }),
                    span: dummy_span(),
                }],
                span: dummy_span(),
                is_public: false,
                type_params: vec![],
                where_clauses: vec![],
                lifetime_params: vec![],
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
            })],
        }
    }

    // ══════════════════════════════════════════════════════════════════
    // 1. Basic object file generation
    // ══════════════════════════════════════════════════════════════════

    #[test]
    fn test_aarch64_compile_simple_program() {
        let program = simple_program();
        let tmp = tempfile::NamedTempFile::with_suffix(".o").unwrap();
        let output_path = tmp.path().to_str().unwrap();

        let result = codegen::aarch64::compile_for_aarch64_with_search_path(
            &program,
            output_path,
            codegen::OptLevel::O2,
            None,
        );

        assert!(result.is_ok(), "AArch64 compilation failed: {result:?}");
        assert!(
            Path::new(output_path).exists(),
            "Output object file should exist"
        );

        // Verify the file is non-empty
        let metadata = std::fs::metadata(output_path).unwrap();
        assert!(metadata.len() > 0, "Output object file should be non-empty");
    }

    #[test]
    fn test_aarch64_compile_program_with_params() {
        let program = program_with_params();
        let tmp = tempfile::NamedTempFile::with_suffix(".o").unwrap();
        let output_path = tmp.path().to_str().unwrap();

        let result = codegen::aarch64::compile_for_aarch64_with_search_path(
            &program,
            output_path,
            codegen::OptLevel::O0,
            None,
        );

        assert!(
            result.is_ok(),
            "AArch64 compilation with params failed: {result:?}"
        );
    }

    // ══════════════════════════════════════════════════════════════════
    // 2. ELF format verification
    // ══════════════════════════════════════════════════════════════════

    #[test]
    fn test_aarch64_object_is_valid_elf() {
        let program = simple_program();
        let tmp = tempfile::NamedTempFile::with_suffix(".o").unwrap();
        let output_path = tmp.path().to_str().unwrap();

        codegen::aarch64::compile_for_aarch64_with_search_path(
            &program,
            output_path,
            codegen::OptLevel::O2,
            None,
        )
        .expect("compilation should succeed");

        // Read the ELF header magic and machine type
        let bytes = std::fs::read(output_path).unwrap();
        assert!(bytes.len() >= 20, "ELF file should be at least 20 bytes");

        // ELF magic: 0x7F 'E' 'L' 'F'
        assert_eq!(
            &bytes[0..4],
            &[0x7F, b'E', b'L', b'F'],
            "Output should be a valid ELF file"
        );

        // ELF class: 2 = 64-bit (ELFCLASS64)
        assert_eq!(bytes[4], 2, "ELF should be 64-bit (ELFCLASS64)");

        // ELF data: 1 = little-endian (ELFDATA2LSB) for AArch64
        assert_eq!(bytes[5], 1, "ELF should be little-endian for AArch64");

        // ELF machine type at offset 18 (little-endian u16):
        // 0xB7 = 183 = EM_AARCH64
        let machine = u16::from_le_bytes([bytes[18], bytes[19]]);
        assert_eq!(
            machine, 183,
            "ELF machine type should be EM_AARCH64 (183), got {machine}"
        );
    }

    // ══════════════════════════════════════════════════════════════════
    // 3. LLVM IR emission
    // ══════════════════════════════════════════════════════════════════

    #[test]
    fn test_aarch64_emit_ir() {
        let program = simple_program();
        let tmp = tempfile::NamedTempFile::with_suffix(".ll").unwrap();
        let output_path = tmp.path().to_str().unwrap();

        let result =
            codegen::m68k::emit_ir(&program, output_path, codegen::m68k::TargetArch::AArch64);

        assert!(result.is_ok(), "AArch64 IR emission failed: {result:?}");

        let ir = std::fs::read_to_string(output_path).unwrap();
        assert!(
            ir.contains("aarch64"),
            "IR should contain aarch64 target triple, got:\n{ir}"
        );
    }

    // ══════════════════════════════════════════════════════════════════
    // 4. Optimization levels
    // ══════════════════════════════════════════════════════════════════

    #[test]
    fn test_aarch64_all_opt_levels() {
        let program = simple_program();

        for opt_level in [
            codegen::OptLevel::O0,
            codegen::OptLevel::O1,
            codegen::OptLevel::O2,
            codegen::OptLevel::O3,
        ] {
            let tmp = tempfile::NamedTempFile::with_suffix(".o").unwrap();
            let output_path = tmp.path().to_str().unwrap();

            let result = codegen::aarch64::compile_for_aarch64_with_search_path(
                &program,
                output_path,
                opt_level,
                None,
            );

            assert!(
                result.is_ok(),
                "AArch64 compilation at {opt_level:?} failed: {result:?}"
            );
        }
    }

    // ══════════════════════════════════════════════════════════════════
    // 5. Search path variant
    // ══════════════════════════════════════════════════════════════════

    #[test]
    fn test_aarch64_compile_with_search_path() {
        let program = simple_program();
        let tmp = tempfile::NamedTempFile::with_suffix(".o").unwrap();
        let output_path = tmp.path().to_str().unwrap();
        let search_path = std::env::current_dir().unwrap();

        let result = codegen::aarch64::compile_for_aarch64_with_search_path(
            &program,
            output_path,
            codegen::OptLevel::O2,
            Some(search_path),
        );

        assert!(
            result.is_ok(),
            "AArch64 compilation with search path failed: {result:?}"
        );
    }

    // ══════════════════════════════════════════════════════════════════
    // 6. IR emission with search path
    // ══════════════════════════════════════════════════════════════════

    #[test]
    fn test_aarch64_emit_ir_with_search_path() {
        let program = simple_program();
        let tmp = tempfile::NamedTempFile::with_suffix(".ll").unwrap();
        let output_path = tmp.path().to_str().unwrap();
        let search_path = std::env::current_dir().unwrap();

        let result = codegen::m68k::emit_ir_with_search_path(
            &program,
            output_path,
            codegen::m68k::TargetArch::AArch64,
            Some(search_path),
        );

        assert!(
            result.is_ok(),
            "AArch64 IR emission with search path failed: {result:?}"
        );

        let ir = std::fs::read_to_string(output_path).unwrap();
        assert!(
            ir.contains("aarch64"),
            "IR should reference aarch64 target triple"
        );
    }
}
