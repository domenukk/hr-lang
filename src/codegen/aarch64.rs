//! AArch64 (ARM64) cross-compilation backend for HR-Lang.
//!
//! Compiles HR-Lang programs to AArch64 object files (`.o`) or target-optimized LLVM IR (`.ll`)
//! for linking with bare-metal AArch64 infrastructure (QEMU virt machine).

use std::path::Path;

use inkwell::{
    context::Context,
    targets::{CodeModel, FileType, InitializationConfig, RelocMode, Target, TargetMachine},
};

use crate::{
    ast::Program,
    codegen::{
        apply_target_machine_layout, codegen_errors, run_llvm_passes, verify_module, Codegen,
        OptLevel,
    },
    error::HrResult,
};

fn create_aarch64_target_machine(opt_level: OptLevel) -> HrResult<TargetMachine> {
    Target::initialize_all(&InitializationConfig::default());
    let triple = inkwell::targets::TargetTriple::create("aarch64-unknown-none-elf");
    let target = Target::from_triple(&triple)
        .map_err(|e| codegen_errors(format!("Failed to get AArch64 target: {e}")))?;
    target
        .create_target_machine(
            &triple,
            "cortex-a53",
            "+neon",
            opt_level.into(),
            RelocMode::Static,
            CodeModel::Large,
        )
        .ok_or_else(|| codegen_errors("Failed to create AArch64 target machine".to_string()))
}

/// Compiles an HR-Lang program to an AArch64 object file (`.o`) with an optional search path.
pub fn compile_for_aarch64_with_search_path(
    program: &Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
) -> HrResult<()> {
    let machine = create_aarch64_target_machine(opt_level)?;
    let context = Context::create();
    let mut cg = Codegen::new(&context, "hr_aarch64", false);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program(program)?;
    verify_module(&cg)?;
    write_aarch64_object(&cg, &machine, output_path, opt_level)
}

/// Compiles an owned HR-Lang program to an AArch64 object file (`.o`) with explicit options.
pub fn compile_for_aarch64_owned_with_options(
    program: Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
    emit_debug_info: bool,
    prepare_options: crate::middle::PrepareOptions,
) -> HrResult<()> {
    let machine = create_aarch64_target_machine(opt_level)?;
    let context = Context::create();
    let mut cg = Codegen::new_with_options(&context, "hr_aarch64", false, emit_debug_info);
    cg.set_prepare_options(prepare_options);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program_owned(program)?;
    verify_module(&cg)?;
    write_aarch64_object(&cg, &machine, output_path, opt_level)
}

/// Compiles an HR-Lang program to AArch64-optimized LLVM IR text (`.ll`), preserving all exported
/// symbols for bare-metal kernel linkage.
pub fn compile_to_aarch64_llvm_ir(
    program: &Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
) -> HrResult<()> {
    let machine = create_aarch64_target_machine(opt_level)?;
    let context = Context::create();
    let mut cg = Codegen::new(&context, "hr_aarch64", false);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program(program)?;
    verify_module(&cg)?;
    run_llvm_passes(&cg, &machine, opt_level)?;
    cg.module
        .print_to_file(Path::new(output_path))
        .map_err(|e| {
            codegen_errors(format!(
                "Failed to write AArch64 LLVM IR to {output_path}: {}",
                e.to_string()
            ))
        })?;
    Ok(())
}

/// Compiles an owned HR-Lang program to AArch64 LLVM IR text (`.ll`) with explicit options.
pub fn compile_to_aarch64_llvm_ir_owned_with_options(
    program: Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
    emit_debug_info: bool,
    prepare_options: crate::middle::PrepareOptions,
) -> HrResult<()> {
    let machine = create_aarch64_target_machine(opt_level)?;
    let context = Context::create();
    let mut cg = Codegen::new_with_options(&context, "hr_aarch64", false, emit_debug_info);
    cg.set_prepare_options(prepare_options);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program_owned(program)?;
    verify_module(&cg)?;
    run_llvm_passes(&cg, &machine, opt_level)?;
    cg.module
        .print_to_file(Path::new(output_path))
        .map_err(|e| {
            codegen_errors(format!(
                "Failed to write AArch64 LLVM IR to {output_path}: {}",
                e.to_string()
            ))
        })?;
    Ok(())
}

/// Compiles an HR-Lang program to AArch64 assembly text (`.s`).
pub fn compile_to_aarch64_asm(
    program: &Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
) -> HrResult<()> {
    let machine = create_aarch64_target_machine(opt_level)?;
    let context = Context::create();
    let mut cg = Codegen::new(&context, "hr_aarch64", false);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program(program)?;
    verify_module(&cg)?;
    run_llvm_passes(&cg, &machine, opt_level)?;
    machine
        .write_to_file(&cg.module, FileType::Assembly, Path::new(output_path))
        .map_err(|e| codegen_errors(format!("Failed to write AArch64 assembly file: {e}")))?;
    Ok(())
}

/// Compiles an owned HR-Lang program to AArch64 assembly text (`.s`) with explicit options.
pub fn compile_to_aarch64_asm_owned_with_options(
    program: Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
    emit_debug_info: bool,
    prepare_options: crate::middle::PrepareOptions,
) -> HrResult<()> {
    let machine = create_aarch64_target_machine(opt_level)?;
    let context = Context::create();
    let mut cg = Codegen::new_with_options(&context, "hr_aarch64", false, emit_debug_info);
    cg.set_prepare_options(prepare_options);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program_owned(program)?;
    verify_module(&cg)?;
    run_llvm_passes(&cg, &machine, opt_level)?;
    machine
        .write_to_file(&cg.module, FileType::Assembly, Path::new(output_path))
        .map_err(|e| codegen_errors(format!("Failed to write AArch64 assembly file: {e}")))?;
    Ok(())
}

/// Configures a module with AArch64 triple and data layout before code generation.
pub(crate) fn setup_aarch64_module(cg: &Codegen<'_>) -> HrResult<()> {
    let machine = create_aarch64_target_machine(OptLevel::O2)?;
    apply_target_machine_layout(cg, &machine);
    Ok(())
}

/// Runs AArch64 middle-end optimization passes and writes an AArch64 object file.
fn write_aarch64_object(
    cg: &Codegen<'_>,
    machine: &TargetMachine,
    output_path: &str,
    opt_level: OptLevel,
) -> HrResult<()> {
    run_llvm_passes(cg, machine, opt_level)?;
    machine
        .write_to_file(&cg.module, FileType::Object, Path::new(output_path))
        .map_err(|e| codegen_errors(format!("Failed to write AArch64 object file: {e}")))?;
    Ok(())
}
