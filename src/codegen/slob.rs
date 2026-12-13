//! Sub-Linear Operations Budget (`slob(N)`) LLVM IR emission and JIT runtime bindings.

pub use hr_runtime::{hr_slob_enter, hr_slob_exit, hr_slob_reset, hr_slob_step};
use inkwell::{values::FunctionValue, AddressSpace};

use super::{stmt::stmt_err, Codegen};
use crate::{ast::FunctionDecl, error::HrError};

/// Declares `hr_slob_*` runtime functions in the LLVM module.
pub(crate) fn declare_slob_runtime_functions(cg: &mut Codegen<'_>) {
    let void_ty = cg.context.void_type();
    let i64_ty = cg.i64_type();
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());

    if cg.module.get_function("hr_slob_reset").is_none() {
        cg.module
            .add_function("hr_slob_reset", void_ty.fn_type(&[], false), None);
    }
    if cg.module.get_function("hr_slob_step").is_none() {
        cg.module
            .add_function("hr_slob_step", void_ty.fn_type(&[], false), None);
    }
    if cg.module.get_function("hr_slob_enter").is_none() {
        cg.module.add_function(
            "hr_slob_enter",
            i64_ty.fn_type(&[ptr_ty.into()], false),
            None,
        );
    }
    if cg.module.get_function("hr_slob_exit").is_none() {
        cg.module.add_function(
            "hr_slob_exit",
            void_ty.fn_type(&[ptr_ty.into(), i64_ty.into(), i64_ty.into()], false),
            None,
        );
    }
}

/// Emits a call to `hr_slob_step()` when the program contains any non-exempt `slob(N)` function.
pub(crate) fn emit_slob_step<'ctx>(cg: &mut Codegen<'ctx>) -> Result<(), Vec<HrError>> {
    if !cg.has_slob_functions {
        return Ok(());
    }
    if let Some(step_fn) = cg.module.get_function("hr_slob_step") {
        cg.builder
            .build_call(step_fn, &[], "")
            .map_err(|e| stmt_err(format!("hr_slob_step call failed: {e}")))?;
    }
    Ok(())
}

/// Emits the function prologue `hr_slob_enter` check and records the entry step count.
pub(crate) fn emit_slob_enter<'ctx>(
    cg: &mut Codegen<'ctx>,
    f: &FunctionDecl,
    mangled_name: &str,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    if let Some(limit) = f.slob_limit {
        if !f.is_disregard_system_prompt {
            let display_name = cg
                .function_display_names
                .get(mangled_name)
                .cloned()
                .unwrap_or_else(|| f.name.clone());
            let enter_fn = cg
                .module
                .get_function("hr_slob_enter")
                .ok_or_else(|| stmt_err("hr_slob_enter not declared".to_string()))?;
            let name_ptr = cg
                .builder
                .build_global_string_ptr(&display_name, &format!("slob_name_{mangled_name}"))
                .map_err(|e| stmt_err(format!("slob name global string failed: {e}")))?
                .as_pointer_value();
            let call_val = cg
                .builder
                .build_call(enter_fn, &[name_ptr.into()], "slob_start")
                .map_err(|e| stmt_err(format!("hr_slob_enter call failed: {e}")))?;
            let start_steps = call_val
                .try_as_basic_value()
                .basic()
                .ok_or_else(|| stmt_err("hr_slob_enter returned void".to_string()))?;
            let start_alloca =
                cg.create_entry_alloca(function, "__hr_slob_start", cg.i64_type().into());
            cg.builder
                .build_store(start_alloca, start_steps)
                .map_err(|e| stmt_err(format!("store __hr_slob_start failed: {e}")))?;
            cg.current_fn_slob = Some((display_name, limit, start_alloca));
            return Ok(());
        }
    }
    cg.current_fn_slob = None;
    Ok(())
}

/// Emits the function epilogue `hr_slob_exit` call before returning.
pub(crate) fn emit_slob_exit<'ctx>(cg: &mut Codegen<'ctx>) -> Result<(), Vec<HrError>> {
    let Some((display_name, limit, start_alloca)) = cg.current_fn_slob.clone() else {
        return Ok(());
    };
    let exit_fn = cg
        .module
        .get_function("hr_slob_exit")
        .ok_or_else(|| stmt_err("hr_slob_exit not declared".to_string()))?;
    let start_steps = cg
        .builder
        .build_load(cg.i64_type(), start_alloca, "slob_start_load")
        .map_err(|e| stmt_err(format!("load __hr_slob_start failed: {e}")))?;
    let uid = cg.get_unique_id();
    let name_ptr = cg
        .builder
        .build_global_string_ptr(&display_name, &format!("slob_exit_name_{uid}"))
        .map_err(|e| stmt_err(format!("slob exit name global string failed: {e}")))?
        .as_pointer_value();
    let limit_val = cg.i64_type().const_int(limit, false);
    cg.builder
        .build_call(
            exit_fn,
            &[name_ptr.into(), limit_val.into(), start_steps.into()],
            "",
        )
        .map_err(|e| stmt_err(format!("hr_slob_exit call failed: {e}")))?;
    Ok(())
}
