use super::*;

impl<'ctx> Codegen<'ctx> {
    pub(crate) fn eval_const_int(expr: &Expr) -> Option<i64> {
        crate::middle::eval_const_int(expr)
    }

    fn add_const_global(
        &mut self,
        name: &str,
        ty: BasicTypeEnum<'ctx>,
        init: impl inkwell::values::BasicValue<'ctx>,
    ) {
        let gv = self
            .module
            .add_global(ty, Some(AddressSpace::default()), name);
        gv.set_initializer(&init);
        gv.set_constant(true);
        self.globals.insert(name.to_string(), gv.as_pointer_value());
        self.global_types.insert(name.to_string(), ty);
    }

    pub(crate) fn compile_one_global_constant(
        &mut self,
        name: &str,
        value: &Expr,
    ) -> Result<(), Vec<HrError>> {
        match value {
            Expr::StringLit { value: s, .. } => {
                let bytes = s.as_bytes();
                let i8_ty = self.context.i8_type();
                let str_arr_ty = i8_ty.array_type((bytes.len() + 1) as u32);
                let mut char_vals: Vec<inkwell::values::IntValue<'ctx>> = bytes
                    .iter()
                    .map(|b| i8_ty.const_int(*b as u64, false))
                    .collect();
                char_vals.push(i8_ty.const_int(0, false));
                let str_const = i8_ty.const_array(&char_vals);
                let str_name = format!(".str.{name}");
                let gv =
                    self.module
                        .add_global(str_arr_ty, Some(AddressSpace::default()), &str_name);
                gv.set_initializer(&str_const);
                gv.set_constant(true);
                gv.set_unnamed_addr(true);
                self.globals.insert(name.to_string(), gv.as_pointer_value());
                self.global_types.insert(
                    name.to_string(),
                    self.context.ptr_type(AddressSpace::default()).into(),
                );
            }
            Expr::BoolLit { value: b, .. } => {
                let bool_ty = self.bool_type();
                self.add_const_global(
                    name,
                    bool_ty.into(),
                    bool_ty.const_int(u64::from(*b), false),
                );
            }
            _ => {
                if let Some(n) = Self::eval_const_int(value) {
                    let i64_ty = self.context.i64_type();
                    self.add_const_global(name, i64_ty.into(), i64_ty.const_int(n as u64, false));
                } else if let Some(f) = crate::middle::eval_const_float(value) {
                    let f64_ty = self.f64_type();
                    self.add_const_global(name, f64_ty.into(), f64_ty.const_float(f));
                }
            }
        }
        Ok(())
    }

    /// Second pass: compile function bodies recursively.
    pub(crate) fn compile_all_function_bodies(
        &mut self,
        items: &[Item],
    ) -> Result<(), Vec<HrError>> {
        self.compile_function_bodies_recursive(items, &[])
    }

    pub(crate) fn compile_function_bodies_recursive(
        &mut self,
        items: &[Item],
        namespace: &[String],
    ) -> Result<(), Vec<HrError>> {
        for item in items {
            match item {
                Item::Function(f) => {
                    let mangled_name = if namespace.is_empty() {
                        f.name.clone()
                    } else {
                        format!("hr_{}_{}", namespace.join("_"), f.name)
                    };
                    self.current_namespace = namespace.to_vec();
                    stmt::compile_function_body_with_name(self, f, &mangled_name)?;
                    self.current_namespace.clear();
                }
                Item::Module(m) => {
                    let mut nested = namespace.to_vec();
                    nested.push(m.name.clone());
                    self.compile_function_bodies_recursive(&m.items, &nested)?;
                }
                Item::Impl(impl_block) => {
                    let (resolved_target, type_name) =
                        self.resolve_impl_target_type(&impl_block.target_type, namespace);
                    for method in &impl_block.methods {
                        let mangled_name = format!("{}_{}", type_name, method.name);
                        let resolved_method =
                            crate::middle::resolve_self_type_in_method(method, &resolved_target);
                        self.current_namespace = namespace.to_vec();
                        stmt::compile_function_body_with_name(
                            self,
                            &resolved_method,
                            &mangled_name,
                        )?;
                        self.current_namespace.clear();
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Compile a main wrapper that calls the user's `main` function.
    pub(crate) fn compile_main_wrapper(&mut self, items: &[Item]) -> Result<(), Vec<HrError>> {
        let has_main = self.functions.contains_key("main");

        let has_top_level_stmts = crate::middle::program_has_exec_top_level_stmts(items);
        if !has_main && !has_top_level_stmts {
            return Ok(());
        }

        let fn_type = self.i64_type().fn_type(&[], false);
        let main_fn = self.module.add_function("__hr_main", fn_type, None);
        debug_info::attach_uwtable(self.context, main_fn);
        // Attach a DISubprogram so that top-level statements get a valid
        // (non-compile-unit) debug scope; otherwise LLVM rejects the module
        // with "location requires a valid scope".
        self.debug_ctx.create_function_debug_info(
            main_fn,
            "__hr_main",
            /* line_no */ 1,
            /* return_type */ None,
            /* param_types */ &[],
        );
        let entry = self.context.append_basic_block(main_fn, "entry");
        self.builder.position_at_end(entry);
        self.debug_ctx
            .set_debug_location(self.context, &self.builder, 1, 1, main_fn);
        self.baggage_flags.clear();
        self.static_ownership.clear();
        self.cached_int_slices.clear();
        self.loop_mut_caches.clear();
        self.cond_ghosted_vars =
            crate::middle::analyze_top_level_items_ghosting(items, &self.enums);
        self.closure_captured_vars =
            crate::middle::ghosting::collect_items_closure_captured_names(items, &self.enums);
        self.scope_stack = vec![Vec::new()];
        self.shadow_stack = vec![Vec::new()];

        let last_top_level_val = self.compile_top_level_statements(items, main_fn)?;

        // Synthesized instructions below (the call to user `main` and the
        // implicit returns) inherit whatever debug location the builder last
        // held — which, when there are no top-level statements, is scoped to a
        // previously-compiled function. Re-anchor the location to `__hr_main`'s
        // own subprogram so the verifier accepts the `!dbg` attachments.
        self.debug_ctx
            .set_debug_location(self.context, &self.builder, 1, 1, main_fn);

        let block_terminated = self
            .builder
            .get_insert_block()
            .and_then(|bb| bb.get_terminator())
            .is_some();
        // Only synthesize an implicit call to the user's `main` when the
        // program has NO top-level statements. When top-level statements are
        // present, they ARE the program's entry sequence (matching the
        // interpreter, which never implicitly calls `main`), so a program that
        // both defines `main` and explicitly invokes it at top level runs
        // `main` exactly once. Without the `!has_top_level_stmts` guard such
        // programs execute `main`'s side effects twice under the JIT (whose
        // entry point is `__hr_main`), diverging from the interpreter.
        if has_main && !has_top_level_stmts && !block_terminated {
            if let Some(user_main) = self.functions.get("main").copied() {
                let param_count = user_main.count_params();
                if param_count > 0 {
                    return Err(codegen_errors(format!(
                        "'main' declares {param_count} parameter(s) and cannot be invoked implicitly as a program entrypoint"
                    )));
                }
                let call = self
                    .builder
                    .build_call(user_main, &[], "main_call")
                    .map_err(|e| codegen_errors(format!("Failed to call main: {e}")))?;
                let ret_val = match call.try_as_basic_value().basic() {
                    Some(v) if v.is_int_value() => coerce_to_i64(self, v)?,
                    _ => self.i64_type().const_int(0, false),
                };
                self.builder
                    .build_return(Some(&ret_val))
                    .map_err(|e| codegen_errors(format!("Failed to build return: {e}")))?;
                if self.standalone_exe || (!self.is_jit && !has_main) {
                    self.compile_c_main(main_fn)?;
                }
                return Ok(());
            }
        }

        // Fall-through: either top-level statements exist (they are the entry
        // sequence) or there is no `main`. Emit a terminating return unless the
        // top-level statements already terminated the block (e.g. a top-level
        // `cooked`). The program evaluates to the value of its LAST top-level
        // expression (interpreter parity), so return that value coerced to i64
        // when present; otherwise return 0.
        if !block_terminated {
            let ret_val = match last_top_level_val {
                Some(val) if val.is_int_value() => coerce_to_i64(self, val)?,
                _ => self.i64_type().const_int(0, false),
            };
            self.builder
                .build_return(Some(&ret_val))
                .map_err(|e| codegen_errors(format!("Failed to build return: {e}")))?;
        }

        if self.standalone_exe || (!self.is_jit && !has_main) {
            self.compile_c_main(main_fn)?;
        }

        Ok(())
    }

    /// Compiles the program's top-level statements in order and returns the
    /// value of the LAST statement that produced one. This mirrors the
    /// interpreter, whose `interpret_with_env` returns the value of the final
    /// top-level item, so a program that ends in an expression statement
    /// (e.g. `main //`) evaluates to that expression's value under every
    /// backend.
    pub(crate) fn compile_top_level_statements(
        &mut self,
        items: &[Item],
        main_fn: FunctionValue<'ctx>,
    ) -> Result<Option<BasicValueEnum<'ctx>>, Vec<HrError>> {
        let mut last_val: Option<BasicValueEnum<'ctx>> = None;
        for item in items {
            match item {
                Item::Stmt(s) => {
                    let v = stmt::compile_stmt(self, s, main_fn)?;
                    if matches!(
                        s,
                        crate::ast::Stmt::ExprStmt { .. } | crate::ast::Stmt::Return { .. }
                    ) {
                        last_val = Some(v);
                    } else if !matches!(s, crate::ast::Stmt::ConstDecl { .. }) {
                        last_val = None;
                    }
                }
                Item::Module(m) => {
                    self.current_namespace.push(m.name.clone());
                    self.compile_top_level_statements(&m.items, main_fn)?;
                    self.current_namespace.pop();
                }
                _ => {} // Intentional: top-level statement compilation only handles Stmt/Module items
            }
        }
        Ok(last_val)
    }

    /// Creates a C-linkage `main()` function that calls `__hr_main`.
    pub(crate) fn compile_c_main(
        &mut self,
        hr_main_fn: inkwell::values::FunctionValue<'ctx>,
    ) -> Result<(), Vec<HrError>> {
        let c_main_type = self.context.i32_type().fn_type(&[], false);
        let c_main = self.module.add_function("main", c_main_type, None);
        debug_info::attach_uwtable(self.context, c_main);
        let entry = self.context.append_basic_block(c_main, "entry");
        self.builder.position_at_end(entry);
        self.debug_ctx.clear_debug_location(&self.builder);

        if let Some(init_fn) = self.module.get_function("hr_runtime_init") {
            self.builder
                .build_call(init_fn, &[], "init_call")
                .map_err(|e| codegen_errors(format!("runtime init call failed: {e}")))?;
        }

        let call = self
            .builder
            .build_call(hr_main_fn, &[], "hr_main_ret")
            .map_err(|e| codegen_errors(format!("__hr_main call failed: {e}")))?;
        let ret_val = call
            .try_as_basic_value()
            .basic()
            .unwrap_or_else(|| self.i64_type().const_int(0, false).into());

        let ret_i32 = self
            .builder
            .build_int_truncate(
                ret_val.into_int_value(),
                self.context.i32_type(),
                "ret_trunc",
            )
            .map_err(|e| codegen_errors(format!("int truncate failed: {e}")))?;

        if let Some(cleanup_fn) = self.module.get_function("hr_runtime_cleanup") {
            self.builder
                .build_call(cleanup_fn, &[], "cleanup_call")
                .map_err(|e| codegen_errors(format!("runtime cleanup call failed: {e}")))?;
        }

        self.builder
            .build_return(Some(&ret_i32))
            .map_err(|e| codegen_errors(format!("main return failed: {e}")))?;

        Ok(())
    }
}

/// Applies `machine`'s target triple and data layout to `cg.module` so LLVM middle-end passes
/// have exact pointer size, alignment, and target TTI cost models.
pub(crate) fn apply_target_machine_layout(cg: &Codegen<'_>, machine: &TargetMachine) {
    cg.module.set_triple(&machine.get_triple());
    cg.module
        .set_data_layout(&machine.get_target_data().get_data_layout());
}

/// Marks all defined functions in `cg.module` as `Linkage::Internal` except those named in
/// `keep_exported`, enabling aggressive interprocedural inlining, IPSCCP, and dead-fn DCE.
pub(crate) fn internalize_module_except(cg: &Codegen<'_>, keep_exported: &[&str]) {
    let mut cur = cg.module.get_first_function();
    while let Some(func) = cur {
        cur = func.get_next_function();
        if func.count_basic_blocks() == 0 {
            continue;
        }
        let fname = func.get_name().to_string_lossy();
        if !keep_exported.iter().any(|&keep| fname == keep) {
            func.set_linkage(inkwell::module::Linkage::Internal);
        }
    }
}

/// Optimizes an in-memory JIT module (used by `src/jit/mod.rs` hot-function JIT as well as
/// `jit_run` / `jit_call`): sets native DataLayout, internalizes helpers, and runs `opt_level`.
pub(crate) fn optimize_module_for_jit(
    cg: &Codegen<'_>,
    keep_exported: &[&str],
    opt_level: OptLevel,
) -> HrResult<()> {
    let machine = create_target_machine(opt_level)?;
    apply_target_machine_layout(cg, &machine);
    if !keep_exported.is_empty() {
        internalize_module_except(cg, keep_exported);
    }
    run_llvm_passes(cg, &machine, opt_level)
}

/// Compiles an HR-Lang program to a native binary.
pub fn compile(program: &Program, output_path: &str, opt_level: OptLevel) -> HrResult<()> {
    compile_with_search_path(program, output_path, opt_level, None)
}

/// Compiles an HR-Lang program to a native binary with an optional module import search path.
pub fn compile_with_search_path(
    program: &Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
) -> HrResult<()> {
    compile_with_target_cpu(program, output_path, opt_level, search_path, None)
}

/// Compiles an HR-Lang program to a native binary with optional module search path and target CPU.
pub fn compile_with_target_cpu(
    program: &Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
    target_cpu: Option<&str>,
) -> HrResult<()> {
    let machine = create_target_machine_with_cpu(opt_level, target_cpu)?;
    let context = Context::create();
    // Native linked executables strip debug info at link time unless explicitly requested via `-g`.
    let mut cg = Codegen::new_with_options(&context, "hr_module", false, false);
    cg.standalone_exe = true;
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program(program)?;

    verify_module(&cg)?;
    if cg.module.get_function("main").is_some() {
        internalize_module_except(&cg, &["main"]);
    }
    write_object_and_link(&cg, &machine, output_path, opt_level)
}

/// Compiles an owned HR-Lang program to a native binary with explicit debug-info and prep options.
pub fn compile_owned_with_options(
    program: Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
    target_cpu: Option<&str>,
    emit_debug_info: bool,
    prepare_options: crate::middle::PrepareOptions,
) -> HrResult<()> {
    let machine = create_target_machine_with_cpu(opt_level, target_cpu)?;
    let context = Context::create();
    let mut cg = Codegen::new_with_options(&context, "hr_module", false, emit_debug_info);
    cg.standalone_exe = true;
    cg.set_prepare_options(prepare_options);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program_owned(program)?;

    verify_module(&cg)?;
    if cg.module.get_function("main").is_some() {
        internalize_module_except(&cg, &["main"]);
    }
    write_object_and_link(&cg, &machine, output_path, opt_level)
}

/// Compiles an HR-Lang program to a native object file (.o) without linking.
///
/// Preserves external linkage on all defined functions for FFI and bare-metal callers.
pub fn compile_to_object(
    program: &Program,
    output_path: &str,
    opt_level: OptLevel,
) -> HrResult<()> {
    compile_to_object_with_search_path(program, output_path, opt_level, None)
}

/// Compiles an HR-Lang program to a native object file (.o) with an optional module search path.
pub fn compile_to_object_with_search_path(
    program: &Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
) -> HrResult<()> {
    let machine = create_target_machine(opt_level)?;
    let context = Context::create();
    let mut cg = Codegen::new(&context, "hr_module", false);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program(program)?;

    verify_module(&cg)?;
    write_object_file(&cg, &machine, output_path, opt_level)
}

/// Compiles an owned HR-Lang program to a native object file (`.o`) with explicit options.
pub fn compile_to_object_owned_with_options(
    program: Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
    emit_debug_info: bool,
    prepare_options: crate::middle::PrepareOptions,
) -> HrResult<()> {
    let machine = create_target_machine(opt_level)?;
    let context = Context::create();
    let mut cg = Codegen::new_with_options(&context, "hr_module", false, emit_debug_info);
    cg.set_prepare_options(prepare_options);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program_owned(program)?;

    verify_module(&cg)?;
    write_object_file(&cg, &machine, output_path, opt_level)
}

/// Compiles an HR-Lang program to native target assembly (`.s`) using LLVM `FileType::Assembly`.
pub fn compile_to_asm_with_search_path(
    program: &Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
) -> HrResult<()> {
    let machine = create_target_machine(opt_level)?;
    let context = Context::create();
    let mut cg = Codegen::new(&context, "hr_module", false);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program(program)?;
    verify_module(&cg)?;
    run_llvm_passes(&cg, &machine, opt_level)?;
    machine
        .write_to_file(&cg.module, FileType::Assembly, Path::new(output_path))
        .map_err(|e| codegen_errors(format!("Failed to write assembly file: {e}")))?;
    Ok(())
}

/// Compiles an owned HR-Lang program to native target assembly (`.s`) with explicit options.
pub fn compile_to_asm_owned_with_options(
    program: Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
    emit_debug_info: bool,
    prepare_options: crate::middle::PrepareOptions,
) -> HrResult<()> {
    let machine = create_target_machine(opt_level)?;
    let context = Context::create();
    let mut cg = Codegen::new_with_options(&context, "hr_module", false, emit_debug_info);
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
        .map_err(|e| codegen_errors(format!("Failed to write assembly file: {e}")))?;
    Ok(())
}

/// Compiles an HR-Lang program to LLVM IR text (.ll) without linking.
///
/// Used by the kernel build pipeline to produce `.ll` files that are then
/// processed by `llc` for freestanding targets.
pub fn compile_to_llvm_ir(
    program: &Program,
    output_path: &str,
    opt_level: OptLevel,
) -> HrResult<()> {
    compile_to_llvm_ir_with_search_path(program, output_path, opt_level, None)
}

/// Compiles an HR-Lang program to LLVM IR text (.ll) with an optional module search path.
pub fn compile_to_llvm_ir_with_search_path(
    program: &Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
) -> HrResult<()> {
    let machine = create_target_machine(opt_level)?;
    let context = Context::create();
    let mut cg = Codegen::new(&context, "hr_module", false);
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
                "Failed to write LLVM IR to {output_path}: {}",
                e.to_string()
            ))
        })?;
    Ok(())
}

/// Compiles an owned HR-Lang program to LLVM IR text (`.ll`) with explicit debug-info and prep options.
pub fn compile_to_llvm_ir_owned_with_options(
    program: Program,
    output_path: &str,
    opt_level: OptLevel,
    search_path: Option<std::path::PathBuf>,
    emit_debug_info: bool,
    prepare_options: crate::middle::PrepareOptions,
) -> HrResult<()> {
    let machine = create_target_machine(opt_level)?;
    let context = Context::create();
    let mut cg = Codegen::new_with_options(&context, "hr_module", false, emit_debug_info);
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
                "Failed to write LLVM IR to {output_path}: {}",
                e.to_string()
            ))
        })?;
    Ok(())
}

/// Runs LLVM middle-end optimization passes corresponding to `opt_level`.
pub(crate) fn run_llvm_passes(
    cg: &Codegen<'_>,
    machine: &TargetMachine,
    opt_level: OptLevel,
) -> HrResult<()> {
    let passes = match opt_level {
        OptLevel::O0 => None,
        OptLevel::O1 => Some("default<O1>"),
        OptLevel::O2 => Some("default<O2>"),
        OptLevel::O3 => Some("default<O3>"),
    };
    if let Some(pass_pipeline) = passes {
        let options = PassBuilderOptions::create();
        cg.module
            .run_passes(pass_pipeline, machine, options)
            .map_err(|e| codegen_errors(format!("LLVM pass manager failed: {}", e.to_string())))?;
    }
    Ok(())
}

/// JIT-executes a program and returns its exit code.
pub fn jit_run(program: &Program) -> HrResult<i64> {
    jit_run_inner(program, None)
}

/// JIT-executes a program with a custom module search path.
pub fn jit_run_with_search_path(
    program: &Program,
    search_path: std::path::PathBuf,
) -> HrResult<i64> {
    jit_run_inner(program, Some(search_path))
}

/// JIT-executes an owned program with explicit middle-end preparation options.
pub fn jit_run_owned_with_options(
    program: Program,
    search_path: Option<std::path::PathBuf>,
    prepare_options: crate::middle::PrepareOptions,
) -> HrResult<i64> {
    let machine = create_target_machine(OptLevel::O2)?;
    let context = Context::create();
    let mut cg = Codegen::new(&context, "hr_jit", true);
    cg.set_prepare_options(prepare_options);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program_owned(program)?;
    finish_jit_run(&cg, &machine)
}

struct JitCleanupGuard;

impl JitCleanupGuard {
    fn enter() -> Self {
        runtime::jit_enter();
        Self
    }
}

impl Drop for JitCleanupGuard {
    fn drop(&mut self) {
        runtime::jit_cleanup();
    }
}

fn jit_run_inner(program: &Program, search_path: Option<std::path::PathBuf>) -> HrResult<i64> {
    let machine = create_target_machine(OptLevel::O2)?;
    let context = Context::create();
    let mut cg = Codegen::new(&context, "hr_jit", true);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program(program)?;
    finish_jit_run(&cg, &machine)
}

fn finish_jit_run(cg: &Codegen<'_>, machine: &TargetMachine) -> HrResult<i64> {
    verify_module(cg)?;
    if cg.module.get_function("__hr_main").is_some() {
        internalize_module_except(cg, &["__hr_main"]);
    }
    run_llvm_passes(cg, machine, OptLevel::O2)?;

    let engine = cg
        .module
        .create_jit_execution_engine(OptimizationLevel::Default)
        .map_err(|e| codegen_errors(format!("JIT engine creation failed: {e}")))?;

    runtime::register_jit_symbols(&engine, &cg.module);
    slob::hr_slob_reset();
    let jit_cleanup = JitCleanupGuard::enter();

    let addr = engine
        .get_function_address("__hr_main")
        .map_err(|e| codegen_errors(format!("Could not find __hr_main: {e}")))?;
    if addr == 0 {
        return Err(codegen_errors("__hr_main resolved to null".to_string()));
    }
    let hr_main: unsafe extern "C-unwind" fn() -> i64 = unsafe { std::mem::transmute(addr) };
    let result = unsafe { hr_main() };
    drop(jit_cleanup);
    Ok(result)
}

/// JIT-compiles a program and calls a specific function by name with the given i64 args.
pub fn jit_call(program: &Program, func_name: &str, args: &[i64]) -> HrResult<i64> {
    let machine = create_target_machine(OptLevel::O2)?;
    let context = Context::create();
    let mut cg = Codegen::new(&context, "hr_jit_test", true);
    apply_target_machine_layout(&cg, &machine);
    cg.compile_program(program)?;
    verify_module(&cg)?;
    if cg.module.get_function(func_name).is_some() {
        internalize_module_except(&cg, &[func_name]);
    }
    run_llvm_passes(&cg, &machine, OptLevel::O2)?;

    let engine = cg
        .module
        .create_jit_execution_engine(OptimizationLevel::Default)
        .map_err(|e| codegen_errors(format!("JIT engine creation failed: {e}")))?;

    runtime::register_jit_symbols(&engine, &cg.module);
    slob::hr_slob_reset();
    let jit_cleanup = JitCleanupGuard::enter();

    let addr = engine
        .get_function_address(func_name)
        .map_err(|e| codegen_errors(format!("Function '{func_name}' not found: {e}")))?;
    if addr == 0 {
        return Err(codegen_errors(format!("Function '{func_name}' is null")));
    }
    let result = unsafe {
        match args.len() {
            0 => Ok((std::mem::transmute::<
                usize,
                unsafe extern "C-unwind" fn() -> i64,
            >(addr))()),
            1 => Ok((std::mem::transmute::<
                usize,
                unsafe extern "C-unwind" fn(i64) -> i64,
            >(addr))(args[0])),
            2 => Ok((std::mem::transmute::<
                usize,
                unsafe extern "C-unwind" fn(i64, i64) -> i64,
            >(addr))(args[0], args[1])),
            3 => Ok((std::mem::transmute::<
                usize,
                unsafe extern "C-unwind" fn(i64, i64, i64) -> i64,
            >(addr))(args[0], args[1], args[2])),
            _ => Err(codegen_errors("jit_call supports up to 3 arguments".into())),
        }
    };
    drop(jit_cleanup);
    result
}

/// Verifies the LLVM module is well-formed.
pub(crate) fn verify_module(cg: &Codegen<'_>) -> HrResult<()> {
    cg.module.verify().map_err(|e| {
        if let Some(dump_path) = std::env::var_os("HR_DUMP_DEBUG_LL") {
            let ir = cg.module.print_to_string().to_string();
            let path = std::path::Path::new(&dump_path);
            if let Err(write_err) = std::fs::write(path, &ir) {
                eprintln!(
                    "[codegen] failed to write debug LLVM IR to '{}': {write_err}",
                    path.display()
                );
            }
        }
        codegen_errors(format!(
            "LLVM module verification failed: {}",
            e.to_string()
        ))
    })
}

/// Creates a TargetMachine for the native target with the given optimization level.
fn create_target_machine(opt_level: OptLevel) -> HrResult<TargetMachine> {
    create_target_machine_with_cpu(opt_level, None)
}

/// Creates a native LLVM `TargetMachine` honoring an optional explicit `--target-cpu` selector
/// (defaulting to host CPU/features when `None` or `Some("native")`).
pub(crate) fn create_target_machine_with_cpu(
    opt_level: OptLevel,
    target_cpu: Option<&str>,
) -> HrResult<TargetMachine> {
    Target::initialize_native(&InitializationConfig::default())
        .map_err(|e| codegen_errors(format!("Failed to initialize LLVM target: {e}")))?;

    let triple = TargetMachine::get_default_triple();
    let target = Target::from_triple(&triple)
        .map_err(|e| codegen_errors(format!("Failed to get target: {e}")))?;

    let host_cpu = TargetMachine::get_host_cpu_name();
    let host_features = TargetMachine::get_host_cpu_features();
    fn decode_host<'a>(
        s: &'a inkwell::support::LLVMString,
        fallback: &'a str,
        lbl: &str,
    ) -> &'a str {
        match s.to_str() {
            Ok(v) => v,
            Err(err) => {
                eprintln!("[codegen] warning: host {lbl} invalid UTF-8: {err}");
                fallback
            }
        }
    }
    let (cpu_str, feat_str) = match target_cpu {
        Some(explicit) if !explicit.eq_ignore_ascii_case("native") => (explicit, ""),
        _ => (
            decode_host(&host_cpu, "generic", "CPU name"),
            decode_host(&host_features, "", "CPU features"),
        ),
    };
    target
        .create_target_machine(
            &triple,
            cpu_str,
            feat_str,
            opt_level.into(),
            RelocMode::PIC,
            CodeModel::Default,
        )
        .ok_or_else(|| {
            codegen_errors(format!(
                "Failed to create target machine for CPU '{cpu_str}'"
            ))
        })
}

/// Writes an object file (.o) without linking — used by `compile_to_object`.
fn write_object_file(
    cg: &Codegen<'_>,
    machine: &TargetMachine,
    output_path: &str,
    opt_level: OptLevel,
) -> HrResult<()> {
    run_llvm_passes(cg, machine, opt_level)?;
    machine
        .write_to_file(&cg.module, FileType::Object, Path::new(output_path))
        .map_err(|e| codegen_errors(format!("Failed to write object file: {e}")))?;

    Ok(())
}

/// Writes an object file and links it into a binary.
fn write_object_and_link(
    cg: &Codegen<'_>,
    machine: &TargetMachine,
    output_path: &str,
    opt_level: OptLevel,
) -> HrResult<()> {
    apply_target_machine_layout(cg, machine);
    run_llvm_passes(cg, machine, opt_level)?;
    let obj_path = format!("{output_path}.o");
    machine
        .write_to_file(&cg.module, FileType::Object, Path::new(&obj_path))
        .map_err(|e| codegen_errors(format!("Failed to write object file: {e}")))?;

    let link_res = link_object_with_debug(&obj_path, output_path, !cg.emit_debug_info);
    if let Err(rm_err) = std::fs::remove_file(&obj_path) {
        if rm_err.kind() != std::io::ErrorKind::NotFound {
            eprintln!(
                "[codegen] warning: failed to remove temporary object '{obj_path}': {rm_err}"
            );
        }
    }
    link_res
}

/// Checks once per process whether an executable `ld.lld` exists on `PATH` (zero subprocess cost).
#[cfg(target_os = "linux")]
pub(crate) fn cc_supports_lld() -> bool {
    !crate::gcc::pipeline::linux_lld_linker_flags().is_empty()
}

/// Appends platform-appropriate fast linker, dead-section GC, and optional debug-stripping flags.
pub(crate) fn append_fast_linker_flags(
    _args: &mut Vec<String>,
    _use_lld: bool,
    _strip_debug: bool,
) {
    #[cfg(target_os = "linux")]
    {
        if _use_lld {
            _args.extend(
                crate::gcc::pipeline::linux_lld_linker_flags()
                    .iter()
                    .cloned(),
            );
        }
        _args.push("-Wl,--gc-sections".to_string());
        if _strip_debug {
            _args.push("-Wl,--strip-debug".to_string());
        }
    }
    #[cfg(target_os = "macos")]
    {
        _args.push("-Wl,-dead_strip".to_string());
        if _strip_debug {
            _args.push("-Wl,-S".to_string());
        }
    }
}

/// Links an object file into a binary using the system C compiler driver.
fn link_object_with_debug(obj_path: &str, output_path: &str, strip_debug: bool) -> HrResult<()> {
    let mut args = vec![
        obj_path.to_string(),
        "-o".to_string(),
        output_path.to_string(),
    ];
    #[cfg(target_os = "linux")]
    let use_lld = cc_supports_lld();
    #[cfg(not(target_os = "linux"))]
    let use_lld = false;
    append_fast_linker_flags(&mut args, use_lld, strip_debug);

    if let Some(runtime_path) = crate::gcc::standalone_runtime::discover_or_build_runtime_archive()
    {
        args.extend([runtime_path, "-lpthread".to_string(), "-ldl".to_string()]);
    }

    args.push("-lm".to_string());

    let status = std::process::Command::new("cc")
        .args(&args)
        .status()
        .map_err(|e| codegen_errors(format!("Linker invocation failed: {e}")))?;

    if !status.success() {
        return Err(codegen_errors("Linking failed".to_string()));
    }
    Ok(())
}
