//! DWARF debug information and unwind-table attribute helpers for LLVM codegen.
//!
//! Emits standard DWARFv4 debug info for AOT object and `.ll` outputs while staying a
//! zero-overhead no-op in in-memory JIT mode (`is_jit == true`).

use inkwell::{
    attributes::{Attribute, AttributeLoc},
    builder::Builder,
    context::Context,
    debug_info::{
        AsDIScope, DICompileUnit, DIFlags, DIFlagsConstants, DILocation, DISubprogram, DIType,
        DWARFEmissionKind, DWARFSourceLanguage, DebugInfoBuilder,
    },
    module::Module,
    values::FunctionValue,
};

use crate::ast::types::HrType;

/// LLVM 18 `UWTableKind::Async` enum value (required for unwinding across compiled frames).
const LLVM_UWTABLE_ASYNC: u64 = 2;

/// Attaches `uwtable(async)` to `function` so Rust panics (`hr_oob_panic`, `hr_zero_div_panic`)
/// unwind cleanly across `-O3`-optimized HR-Lang frames without `nounwind` UB.
/// Skipped for bare-metal `m68k` modules which disable unwinding and omit `.eh_frame`.
pub(crate) fn attach_uwtable<'ctx>(context: &'ctx Context, function: FunctionValue<'ctx>) {
    let kind_id = Attribute::get_named_enum_kind_id("uwtable");
    if kind_id != 0 {
        let attr = context.create_enum_attribute(kind_id, LLVM_UWTABLE_ASYNC);
        function.add_attribute(AttributeLoc::Function, attr);
    }
}

struct DebugInfoInner<'ctx> {
    dibuilder: DebugInfoBuilder<'ctx>,
    compile_unit: DICompileUnit<'ctx>,
}

/// Holds the optional DWARF debug info builder and compile unit for a single module.
pub(crate) struct DebugContext<'ctx> {
    inner: Option<DebugInfoInner<'ctx>>,
}

impl<'ctx> DebugContext<'ctx> {
    /// Creates a new debug context (enabled for AOT/IR, disabled for JIT).
    pub(crate) fn new(
        context: &'ctx Context,
        module: &Module<'ctx>,
        filename: &str,
        directory: &str,
        enabled: bool,
    ) -> Self {
        if !enabled {
            return Self { inner: None };
        }
        let debug_metadata_version = context.i32_type().const_int(3, false);
        module.add_basic_value_flag(
            "Debug Info Version",
            inkwell::module::FlagBehavior::Warning,
            debug_metadata_version,
        );
        let dwarf_version = context.i32_type().const_int(4, false);
        module.add_basic_value_flag(
            "Dwarf Version",
            inkwell::module::FlagBehavior::Warning,
            dwarf_version,
        );

        let (dibuilder, compile_unit) = module.create_debug_info_builder(
            /* allow_unresolved */ true,
            /* language */ DWARFSourceLanguage::C,
            /* filename */ filename,
            /* directory */ directory,
            /* producer */ "hr-lang 0.1.0",
            /* is_optimized */ true,
            /* flags */ "",
            /* runtime_ver */ 0,
            /* split_name */ "",
            /* kind */ DWARFEmissionKind::Full,
            /* dwo_id */ 0,
            /* split_debug_inlining */ false,
            /* debug_info_for_profiling */ false,
            /* sysroot */ "",
            /* sdk */ "",
        );

        Self {
            inner: Some(DebugInfoInner {
                dibuilder,
                compile_unit,
            }),
        }
    }

    /// Creates debug metadata for a function and attaches it as a `DISubprogram`.
    pub(crate) fn create_function_debug_info(
        &self,
        function: FunctionValue<'ctx>,
        func_name: &str,
        line_no: u32,
        return_type: Option<&HrType>,
        param_types: &[HrType],
    ) {
        let Some(ref inner) = self.inner else {
            return;
        };
        if function.get_subprogram().is_some() {
            return;
        }
        let file = inner.compile_unit.get_file();

        let ret_di = return_type.and_then(|rt| Self::hr_type_to_di_type(&inner.dibuilder, rt));
        let param_di: Vec<DIType<'ctx>> = param_types
            .iter()
            .filter_map(|pt| Self::hr_type_to_di_type(&inner.dibuilder, pt))
            .collect();

        let subroutine_type =
            inner
                .dibuilder
                .create_subroutine_type(file, ret_di, &param_di, DIFlags::PUBLIC);

        let subprogram: DISubprogram<'_> = inner.dibuilder.create_function(
            /* scope */ inner.compile_unit.as_debug_info_scope(),
            /* func name */ func_name,
            /* linkage_name */ None,
            /* file */ file,
            /* line_no */ line_no,
            /* DIType */ subroutine_type,
            /* is_local_to_unit */ false,
            /* is_definition */ true,
            /* scope_line */ line_no,
            /* flags */ DIFlags::PUBLIC,
            /* is_optimized */ true,
        );

        function.set_subprogram(subprogram);
    }

    /// Sets the current debug location on `builder` scoped to `function`'s `DISubprogram`.
    pub(crate) fn set_debug_location(
        &self,
        context: &'ctx Context,
        builder: &Builder<'ctx>,
        line: u32,
        col: u32,
        function: FunctionValue<'ctx>,
    ) {
        let Some(ref inner) = self.inner else {
            return;
        };
        let Some(subprogram) = function.get_subprogram() else {
            builder.unset_current_debug_location();
            return;
        };
        let scope = subprogram.as_debug_info_scope();
        let loc = inner
            .dibuilder
            .create_debug_location(context, line, col, scope, None);
        builder.set_current_debug_location(loc);
    }

    /// Saves and clears `builder`'s current debug location while emitting nested synthetic
    /// functions (closures, thread wrappers, FFI shims) so outer `!dbg` never leaks across scopes.
    pub(crate) fn save_and_clear_debug_location(
        &self,
        builder: &Builder<'ctx>,
    ) -> Option<DILocation<'ctx>> {
        self.inner.as_ref()?;
        let prev = builder.get_current_debug_location();
        builder.unset_current_debug_location();
        prev
    }

    /// Restores a previously saved debug location after finishing a nested synthetic function.
    pub(crate) fn restore_debug_location(
        &self,
        builder: &Builder<'ctx>,
        saved: Option<DILocation<'ctx>>,
    ) {
        if self.inner.is_none() {
            return;
        }
        match saved {
            Some(loc) => builder.set_current_debug_location(loc),
            None => builder.unset_current_debug_location(),
        }
    }

    /// Clears the current debug location (for synthesized runtime helper calls).
    pub(crate) fn clear_debug_location(&self, builder: &Builder<'ctx>) {
        if self.inner.is_some() {
            builder.unset_current_debug_location();
        }
    }

    /// Finalizes debug info metadata before LLVM module verification.
    pub(crate) fn finalize(&self) {
        if let Some(ref inner) = self.inner {
            inner.dibuilder.finalize();
        }
    }

    fn hr_type_to_di_type(dibuilder: &DebugInfoBuilder<'ctx>, ty: &HrType) -> Option<DIType<'ctx>> {
        let (name, bits, encoding) = match ty {
            HrType::Int => ("d-_-b", 64, 0x05),
            HrType::Float => ("d-__-b", 64, 0x04),
            HrType::Bool => ("vibes", 8, 0x02),
            HrType::Char => ("('.')", 8, 0x06),
            HrType::Str => ("$_$", 64, 0x10),
            _ => return None,
        };
        match dibuilder.create_basic_type(name, bits, encoding, DIFlags::PUBLIC) {
            Ok(t) => Some(t.as_type()),
            Err(err) => {
                eprintln!("warning: LLVM DWARF basic type '{name}' creation failed: {err}");
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_multi_function_entry_alloca_never_leaks_cross_subprogram_dbg() {
        let src = "cook first_fn |d-_-b a| ~> d-_-b {uwu}\n    jk d-_-b x ~> a +_+ 1 >_<\n    jk d-_-b y ~> x +_+ 2 >_<\n    cooked y >_<\n{owo}\ncook second_fn |d-_-b b| ~> d-_-b {uwu}\n    jk d-_-b z ~> b *_* 3 >_<\n    cooked z >_<\n{owo}\ncook main || {uwu}\n    fr d-_-b r ~> second_fn (first_fn 5 //) // >_<\n    ngl r >_<\n{owo}\n";
        let tokens = crate::lexer::tokenize(src).expect("lex failed");
        let program = crate::parser::parse(tokens).expect("parse failed");
        let context = inkwell::context::Context::create();
        let mut cg = crate::codegen::Codegen::new(&context, "test_dbg", false);
        cg.compile_program(&program)
            .expect("compile_program failed");
        cg.module.verify().expect("LLVM module verification failed");
    }
}
