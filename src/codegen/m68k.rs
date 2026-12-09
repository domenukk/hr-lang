//! M68K / Sega Mega Drive cross-compilation backend for HR-Lang.
//!
//! This module provides functions for compiling HR-Lang programs to
//! Motorola 68000 object files (.o) that can be linked with the
//! Mega Drive ROM builder infrastructure.

use std::path::Path;

use inkwell::{
    context::Context,
    targets::{CodeModel, FileType, InitializationConfig, RelocMode, Target},
};

use crate::{
    ast::Program,
    codegen::{codegen_errors, verify_module, Codegen, OptLevel},
    error::HrResult,
};

/// Target architecture for cross-compilation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetArch {
    /// Compile for the host machine (default).
    Native,
    /// Cross-compile for Motorola 68000 (Sega Mega Drive).
    M68k,
    /// Cross-compile for AArch64 (ARM64).
    AArch64,
}

/// Compiles an HR-Lang program to an M68K object file (.o) with an optional custom search path.
pub fn compile_for_megadrive_with_search_path(
    program: &Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
) -> HrResult<()> {
    let context = Context::create();
    let mut cg = Codegen::new(&context, "hr_megadrive", false);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    setup_m68k_module(&cg, opt_level)?;
    cg.compile_program(program)?;
    apply_m68k_fn_attrs(&cg, opt_level);
    verify_module(&cg)?;
    write_m68k_object(&cg, output_path, opt_level)
}

/// Applies M68K-specific function attributes to all defined functions,
/// respecting the caller's requested `opt_level`.
///
/// Always applies `nounwind` and `"frame-pointer"="all"` so 64-bit stack
/// operations use stable frame-pointer addressing on M68000, and only adds
/// `optnone` + `noinline` when `opt_level == OptLevel::O0`.
fn apply_m68k_fn_attrs(cg: &Codegen<'_>, opt_level: OptLevel) {
    use inkwell::attributes::{Attribute, AttributeLoc};

    let optnone_id = Attribute::get_named_enum_kind_id("optnone");
    let nounwind_id = Attribute::get_named_enum_kind_id("nounwind");
    let noinline_id = Attribute::get_named_enum_kind_id("noinline");
    let uwtable_id = Attribute::get_named_enum_kind_id("uwtable");

    let optnone_attr = cg.context.create_enum_attribute(optnone_id, 0);
    let nounwind_attr = cg.context.create_enum_attribute(nounwind_id, 0);
    let noinline_attr = cg.context.create_enum_attribute(noinline_id, 0);
    let fp_attr = cg.context.create_string_attribute("frame-pointer", "all");

    let mut func = cg.module.get_first_function();
    while let Some(f) = func {
        if uwtable_id != 0 {
            f.remove_enum_attribute(AttributeLoc::Function, uwtable_id);
        }
        if f.count_basic_blocks() > 0 {
            if matches!(opt_level, OptLevel::O0) {
                f.add_attribute(AttributeLoc::Function, optnone_attr);
                f.add_attribute(AttributeLoc::Function, noinline_attr);
            }
            f.add_attribute(AttributeLoc::Function, nounwind_attr);
            f.add_attribute(AttributeLoc::Function, fp_attr);
        }
        func = f.get_next_function();
    }
}

/// Configure a module for M68K output before code generation.
fn setup_m68k_module(cg: &Codegen<'_>, opt_level: OptLevel) -> HrResult<()> {
    Target::initialize_all(&InitializationConfig::default());
    let triple = inkwell::targets::TargetTriple::create("m68k-unknown-none-elf");
    let target = Target::from_triple(&triple)
        .map_err(|e| codegen_errors(format!("Failed to get M68K target: {e}")))?;
    let machine = target
        .create_target_machine(
            &triple,
            "M68000",
            "",
            opt_level.into(),
            RelocMode::Static,
            CodeModel::Large,
        )
        .ok_or_else(|| codegen_errors("Failed to create M68K target machine".to_string()))?;
    cg.module.set_triple(&triple);
    cg.module
        .set_data_layout(&machine.get_target_data().get_data_layout());
    Ok(())
}

/// Writes an M68K object file and patches bare-metal ELF relocations.
fn write_m68k_object(cg: &Codegen<'_>, output_path: &str, opt_level: OptLevel) -> HrResult<()> {
    Target::initialize_all(&InitializationConfig::default());
    let triple = inkwell::targets::TargetTriple::create("m68k-unknown-none-elf");
    let target = Target::from_triple(&triple)
        .map_err(|e| codegen_errors(format!("Failed to get M68K target: {e}")))?;
    let machine = target
        .create_target_machine(
            &triple,
            "M68000",
            "",
            opt_level.into(),
            RelocMode::Static,
            CodeModel::Large,
        )
        .ok_or_else(|| codegen_errors("Failed to create M68K target machine".to_string()))?;
    cg.module.set_triple(&triple);
    cg.module
        .set_data_layout(&machine.get_target_data().get_data_layout());
    machine
        .write_to_file(&cg.module, FileType::Object, Path::new(output_path))
        .map_err(|e| codegen_errors(format!("Failed to write M68K object file: {e}")))?;
    patch_m68k_elf_relocs(Path::new(output_path))?;
    Ok(())
}

/// Rewrites R_68K_PLT32 (13) relocations to R_68K_32 (1) in an ELF32 big-endian M68K object file.
///
/// The LLVM M68K backend emits R_68K_PLT32 for function calls even under `RelocMode::Static`.
/// For bare-metal M68000 linking (`m68k-elf-ld` without PLT/GOT), rewriting to R_68K_32
/// matches the absolute 32-bit `JSR abs.l` encoding emitted by LLVM.
fn patch_m68k_elf_relocs(path: &Path) -> HrResult<()> {
    const R_68K_32: u32 = 1;
    const R_68K_PLT32: u32 = 13;
    const ELFCLASS32: u8 = 1;
    const ELFDATA2MSB: u8 = 2;
    const SHT_RELA: u32 = 4;

    let mut data = std::fs::read(path).map_err(|e| {
        codegen_errors(format!(
            "Failed to read M68K object for relocation patching: {e}"
        ))
    })?;
    if data.len() < 52 || &data[0..4] != b"\x7fELF" {
        return Ok(());
    }
    if data[4] != ELFCLASS32 || data[5] != ELFDATA2MSB {
        return Ok(());
    }

    let read_u16_be =
        |buf: &[u8], off: usize| -> u16 { u16::from_be_bytes([buf[off], buf[off + 1]]) };
    let read_u32_be = |buf: &[u8], off: usize| -> u32 {
        u32::from_be_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
    };

    let e_shoff = read_u32_be(&data, 0x20) as usize;
    let e_shentsize = read_u16_be(&data, 0x2E) as usize;
    let e_shnum = read_u16_be(&data, 0x30) as usize;

    let mut patched = 0usize;
    for i in 0..e_shnum {
        let sh_off = e_shoff + i * e_shentsize;
        if sh_off + 40 > data.len() {
            break;
        }
        let sh_type = read_u32_be(&data, sh_off + 4);
        if sh_type != SHT_RELA {
            continue;
        }
        let rela_off = read_u32_be(&data, sh_off + 16) as usize;
        let rela_size = read_u32_be(&data, sh_off + 20) as usize;
        let mut rela_entsize = read_u32_be(&data, sh_off + 36) as usize;
        if rela_entsize == 0 {
            rela_entsize = 12;
        }
        let num_entries = rela_size / rela_entsize;
        for j in 0..num_entries {
            let entry_off = rela_off + j * rela_entsize;
            if entry_off + 8 > data.len() {
                break;
            }
            let r_info = read_u32_be(&data, entry_off + 4);
            let r_sym = r_info >> 8;
            let r_type = r_info & 0xFF;
            if r_type == R_68K_PLT32 {
                let new_info = (r_sym << 8) | R_68K_32;
                data[entry_off + 4..entry_off + 8].copy_from_slice(&new_info.to_be_bytes());
                patched += 1;
            }
        }
    }

    if patched > 0 {
        std::fs::write(path, &data).map_err(|e| {
            codegen_errors(format!("Failed to write patched M68K object file: {e}"))
        })?;
    }
    Ok(())
}

/// Emits LLVM IR text (.ll) for debugging.
pub fn emit_ir(program: &Program, output_path: &str, target: TargetArch) -> HrResult<()> {
    emit_ir_with_search_path(program, output_path, target, None)
}

/// Emits LLVM IR with an optional custom search path.
pub fn emit_ir_with_search_path(
    program: &Program,
    output_path: &str,
    target: TargetArch,
    search_path: Option<std::path::PathBuf>,
) -> HrResult<()> {
    let context = Context::create();
    let module_name = match target {
        TargetArch::Native => "hr_module",
        TargetArch::M68k => "hr_megadrive",
        TargetArch::AArch64 => "hr_aarch64",
    };
    let mut cg = Codegen::new(&context, module_name, false);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    if target == TargetArch::M68k {
        setup_m68k_module(&cg, OptLevel::O2)?;
    } else if target == TargetArch::AArch64 {
        crate::codegen::aarch64::setup_aarch64_module(&cg)?;
    }
    cg.compile_program(program)?;
    verify_module(&cg)?;
    let ir = cg.module.print_to_string().to_string();
    std::fs::write(output_path, &ir)
        .map_err(|e| codegen_errors(format!("Failed to write IR to {output_path}: {e}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{lexer::tokenize, parser::parse};

    #[test]
    fn test_llvm_stan_aop_weaving_and_ghosted_in_m68k_ir() {
        let src = "\
            jailbreak {{c}} {uwu}\n\
                cook hr_memory_read_u16 |d-_-b addr| ~> d-_-b >_<\n\
                cook hr_memory_write_u16 |d-_-b addr, d-_-b val| >_<\n\
            {owo}\n\
            stan AuditAspect for {{evaluate_*}} {uwu}\n\
                before {uwu}\n\
                    16744448 1337 ((67 16744448) +_+ 1) >_<\n\
                {owo}\n\
                after {uwu}\n\
                    10563600 1337 420 >_<\n\
                {owo}\n\
            {owo}\n\
            plz_follow cook evaluate_grade |d-_-b x| ~> d-_-b {uwu}\n\
                vibe x =_= 70 {uwu}\n\
                    cooked 1 >_<\n\
                {owo}\n\
                cooked 0 >_<\n\
            {owo}\n\
            cook disable_audit || {uwu}\n\
                ghosted AuditAspect >_<\n\
            {owo}\n\
        ";

        let tokens = tokenize(src).expect("tokenize failed");
        let prog = parse(tokens).expect("parse failed");

        let ir_file = tempfile::NamedTempFile::new().expect("temp ir file");
        let ir_path = ir_file.path().to_str().unwrap();
        emit_ir(&prog, ir_path, TargetArch::M68k).expect("emit_ir failed");

        let ir_text = std::fs::read_to_string(ir_path).expect("read ir");
        // Verify global active flag for AuditAspect exists
        assert!(
            ir_text.contains("@__hr_stan_active_AuditAspect"),
            "Expected global @__hr_stan_active_AuditAspect in LLVM IR"
        );
        // Verify before/after advice intrinsics were woven into evaluate_grade
        assert!(
            ir_text.contains("hr_memory_write_u16"),
            "Expected woven hr_memory_write_u16 call inside evaluate_grade IR"
        );

        // Also verify full M68K object compilation + ELF relocation patching
        let obj_file = tempfile::NamedTempFile::new().expect("temp obj file");
        let obj_path = obj_file.path().to_str().unwrap();
        compile_for_megadrive_with_search_path(&prog, obj_path, OptLevel::O2, None)
            .expect("M68K compile failed");

        let obj_bytes = std::fs::read(obj_path).expect("read M68K object");
        assert_eq!(&obj_bytes[0..4], b"\x7fELF", "Output must be a valid ELF");
        // Verify no unpatched R_68K_PLT32 (type 13) relocations remain in any RELA section
        let e_shoff = u32::from_be_bytes([
            obj_bytes[0x20],
            obj_bytes[0x21],
            obj_bytes[0x22],
            obj_bytes[0x23],
        ]) as usize;
        let e_shentsize = u16::from_be_bytes([obj_bytes[0x2E], obj_bytes[0x2F]]) as usize;
        let e_shnum = u16::from_be_bytes([obj_bytes[0x30], obj_bytes[0x31]]) as usize;
        for i in 0..e_shnum {
            let sh_off = e_shoff + i * e_shentsize;
            let sh_type = u32::from_be_bytes([
                obj_bytes[sh_off + 4],
                obj_bytes[sh_off + 5],
                obj_bytes[sh_off + 6],
                obj_bytes[sh_off + 7],
            ]);
            if sh_type == 4 {
                // SHT_RELA
                let rela_off = u32::from_be_bytes([
                    obj_bytes[sh_off + 16],
                    obj_bytes[sh_off + 17],
                    obj_bytes[sh_off + 18],
                    obj_bytes[sh_off + 19],
                ]) as usize;
                let rela_size = u32::from_be_bytes([
                    obj_bytes[sh_off + 20],
                    obj_bytes[sh_off + 21],
                    obj_bytes[sh_off + 22],
                    obj_bytes[sh_off + 23],
                ]) as usize;
                for j in 0..(rela_size / 12) {
                    let r_info = u32::from_be_bytes([
                        obj_bytes[rela_off + j * 12 + 4],
                        obj_bytes[rela_off + j * 12 + 5],
                        obj_bytes[rela_off + j * 12 + 6],
                        obj_bytes[rela_off + j * 12 + 7],
                    ]);
                    assert_ne!(
                        r_info & 0xFF,
                        13,
                        "Found unpatched R_68K_PLT32 relocation in M68K ELF object!"
                    );
                }
            }
        }
    }
}
