//! LLVM code generation backend for HR-Lang using inkwell.

pub mod aarch64;
pub(crate) mod debug_info;
pub(crate) mod expr;
pub mod m68k;
pub use crate::middle::monomorphize;
mod ownership;
pub(crate) mod runtime;
pub(crate) mod slob;
pub(crate) mod stmt;

use std::{cell::RefCell, path::Path};

use inkwell::{
    builder::Builder,
    context::Context,
    module::Module,
    passes::PassBuilderOptions,
    targets::{CodeModel, FileType, InitializationConfig, RelocMode, Target, TargetMachine},
    types::BasicTypeEnum,
    values::{BasicValueEnum, FunctionValue, PointerValue},
    AddressSpace, OptimizationLevel,
};
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

use crate::{
    ast::{types::HrType, Expr, Item, Program, Stmt},
    error::{ErrorKind, HrError, HrResult},
};

/// Optimization level for codegen (mirrors inkwell levels).
#[derive(Debug, Clone, Copy)]
pub enum OptLevel {
    /// No optimizations.
    O0,
    /// Basic optimizations.
    O1,
    /// Standard optimizations.
    O2,
    /// Aggressive optimizations.
    O3,
}

impl From<OptLevel> for OptimizationLevel {
    fn from(level: OptLevel) -> OptimizationLevel {
        match level {
            OptLevel::O0 => OptimizationLevel::None,
            OptLevel::O1 => OptimizationLevel::Less,
            OptLevel::O2 => OptimizationLevel::Default,
            OptLevel::O3 => OptimizationLevel::Aggressive,
        }
    }
}

/// Loop context for break/continue targets.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LoopContext<'ctx> {
    /// Block to branch to on `continue`.
    pub(crate) continue_bb: inkwell::basic_block::BasicBlock<'ctx>,
    /// Block to branch to on `break`.
    pub(crate) break_bb: inkwell::basic_block::BasicBlock<'ctx>,
    /// Scope stack depth at loop entry.
    pub(crate) scope_depth: usize,
}

/// Undo-log record capturing the previous binding shadowed by a block-local declaration.
#[derive(Debug, Clone)]
pub(crate) struct SavedLlvmBinding<'ctx> {
    pub(crate) name: String,
    pub(crate) prev_var: Option<PointerValue<'ctx>>,
    pub(crate) prev_var_ty: Option<BasicTypeEnum<'ctx>>,
    pub(crate) prev_baggage: Option<PointerValue<'ctx>>,
    pub(crate) prev_ownership: Option<crate::consent::env::OwnershipState>,
    pub(crate) prev_hr_ty: Option<HrType>,
}

/// Code generation state carrying the LLVM context, module, and builder.
pub struct Codegen<'ctx> {
    pub(crate) context: &'ctx Context,
    pub(crate) module: Module<'ctx>,
    pub(crate) builder: Builder<'ctx>,
    pub(crate) alloca_builder: Builder<'ctx>,
    /// Named variables (alloca pointers) in the current scope.
    pub(crate) variables: HashMap<String, PointerValue<'ctx>>,
    /// LLVM types of named variables (for correct load types).
    pub(crate) var_types: HashMap<String, BasicTypeEnum<'ctx>>,
    /// Global constants (accessible from all functions).
    pub(crate) globals: HashMap<String, PointerValue<'ctx>>,
    /// LLVM types of global constants.
    pub(crate) global_types: HashMap<String, BasicTypeEnum<'ctx>>,
    /// AST types of global constants and top-level scalar globals for O(1) `infer_hr_type`.
    pub(crate) global_hr_types: HashMap<String, HrType>,
    /// Known function declarations.
    pub(crate) functions: HashMap<String, FunctionValue<'ctx>>,
    /// Stack of loop contexts for break/continue resolution.
    pub(crate) loop_stack: Vec<LoopContext<'ctx>>,
    /// Enum declarations by name.
    pub(crate) enums: HashMap<String, crate::ast::EnumDecl>,
    /// O(1) short variant name -> `(enum_name, tag_index, fields)` index.
    pub(crate) variant_by_short: HashMap<String, crate::middle::VariantLookupEntry>,
    /// O(1) short enum name -> qualified enum name index.
    pub(crate) enum_by_short: HashMap<String, String>,
    /// Per-namespace O(1) cache for function and global-variable resolution across `tax` imports.
    pub(crate) lookup_cache: crate::middle::NamespaceLookupCache,
    /// JIT mode vs AOT compilation.
    pub(crate) is_jit: bool,
    /// Whether DWARFv4 debug metadata is emitted for this module.
    pub(crate) emit_debug_info: bool,
    /// Controls which middle-end preparation passes run in `compile_program`.
    pub(crate) prepare_options: crate::middle::PrepareOptions,
    /// When `true`, emit checked 64-bit signed arithmetic traps (adaptive `run --jit` parity).
    pub(crate) checked_overflow: bool,
    /// Standalone native executable link mode (wraps user `cook main` inside `i32 @main`).
    pub(crate) standalone_exe: bool,
    /// True when the program declares freestanding bare-metal MMIO/port `jailbreak` externs.
    pub(crate) has_freestanding_mmio: bool,
    /// Search path for file-based module imports.
    pub(crate) search_path: Option<std::path::PathBuf>,
    /// Current module namespace context (stack of module names).
    pub(crate) current_namespace: Vec<String>,
    /// Map of module imports: module key -> list of imports.
    pub(crate) module_imports: HashMap<String, Vec<crate::ast::ImportDecl>>,
    /// AST types of named variables.
    pub(crate) var_hr_types: HashMap<String, crate::ast::types::HrType>,
    /// AST return types of known functions.
    pub(crate) function_return_types: HashMap<String, crate::ast::types::HrType>,
    /// Baggage flags for variables (pointers to i1 stack or heap-boxed slots).
    pub(crate) baggage_flags: HashMap<String, PointerValue<'ctx>>,
    /// Set of conditionally ghosted variables in the current function.
    pub(crate) cond_ghosted_vars: HashSet<String>,
    /// Variables captured by any closure/lambda in the current function (heap-box their flags).
    pub(crate) closure_captured_vars: HashSet<String>,
    /// Stack of lexical scopes, each containing variable names declared in that scope.
    pub(crate) scope_stack: Vec<Vec<String>>,
    /// Per-scope shadow undo log restoring outer bindings on scope exit without full-map clones.
    pub(crate) shadow_stack: Vec<Vec<SavedLlvmBinding<'ctx>>>,
    /// Current static ownership state of each variable.
    pub(crate) static_ownership: HashMap<String, crate::consent::env::OwnershipState>,
    /// Temporary heap-allocated string pointers that need freeing after the current statement.
    /// Uses RefCell for interior mutability since expression helpers only have `&Codegen`.
    pub(crate) temp_ptrs: RefCell<Vec<PointerValue<'ctx>>>,
    /// Tracks impl methods by type name: type_name → list of method_names.
    pub(crate) impl_methods: HashMap<String, Vec<String>>,
    /// Types that implement the Crashout trait (custom drop).
    /// When these types go out of scope, on_crashout is called before freeing.
    pub(crate) crashout_types: HashSet<String>,
    /// Parameter default values for each function name.
    pub(crate) function_defaults: HashMap<String, Vec<Option<crate::ast::Expr>>>,
    /// Parameter names for each function (for kwargs reordering in codegen).
    pub(crate) function_param_names: HashMap<String, Vec<String>>,
    pub(crate) struct_types: HashMap<String, inkwell::types::StructType<'ctx>>,
    pub(crate) struct_field_offsets: HashMap<String, HashMap<String, u32>>,
    pub(crate) struct_field_types: HashMap<String, HashMap<String, crate::ast::types::HrType>>,
    pub(crate) type_aliases: HashMap<String, crate::ast::types::HrType>,
    pub(crate) unique_id_counter: u32,
    pub(crate) debug_ctx: debug_info::DebugContext<'ctx>,
    pub(crate) has_slob_functions: bool,
    pub(crate) function_display_names: HashMap<String, String>,
    pub(crate) current_fn_slob: Option<(String, u64, PointerValue<'ctx>)>,
    pub(crate) cached_int_slices: HashMap<String, expr::CachedLlvmIntSlice<'ctx>>,
    pub(crate) loop_mut_caches: expr::LlvmLoopMutCaches<'ctx>,
}

impl<'ctx> Codegen<'ctx> {
    /// Creates a new codegen instance (DWARF debug info enabled by default for non-JIT modules).
    pub fn new(context: &'ctx Context, module_name: &str, is_jit: bool) -> Self {
        Self::new_with_options(context, module_name, is_jit, !is_jit)
    }

    /// Creates a new codegen instance with explicit DWARF debug-info control.
    pub fn new_with_options(
        context: &'ctx Context,
        module_name: &str,
        is_jit: bool,
        emit_debug_info: bool,
    ) -> Self {
        let module = context.create_module(module_name);
        let builder = context.create_builder();
        let alloca_builder = context.create_builder();
        let debug_ctx =
            debug_info::DebugContext::new(context, &module, module_name, ".", emit_debug_info);
        Self {
            context,
            module,
            builder,
            alloca_builder,
            variables: HashMap::default(),
            var_types: HashMap::default(),
            globals: HashMap::default(),
            global_types: HashMap::default(),
            global_hr_types: HashMap::default(),
            functions: HashMap::default(),
            loop_stack: Vec::new(),
            enums: HashMap::default(),
            variant_by_short: HashMap::default(),
            enum_by_short: HashMap::default(),
            lookup_cache: crate::middle::NamespaceLookupCache::default(),
            is_jit,
            emit_debug_info,
            prepare_options: crate::middle::PrepareOptions::FULL,
            checked_overflow: false,
            standalone_exe: false,
            search_path: None,
            current_namespace: Vec::new(),
            module_imports: HashMap::default(),
            var_hr_types: HashMap::default(),
            function_return_types: HashMap::default(),
            baggage_flags: HashMap::default(),
            cond_ghosted_vars: HashSet::default(),
            closure_captured_vars: HashSet::default(),
            scope_stack: Vec::new(),
            shadow_stack: Vec::new(),
            static_ownership: HashMap::default(),
            temp_ptrs: RefCell::new(Vec::new()),
            impl_methods: HashMap::default(),
            crashout_types: HashSet::default(),
            function_defaults: HashMap::default(),
            function_param_names: HashMap::default(),
            struct_types: HashMap::default(),
            struct_field_offsets: HashMap::default(),
            struct_field_types: HashMap::default(),
            type_aliases: HashMap::default(),
            unique_id_counter: 0,
            debug_ctx,
            has_slob_functions: false,
            function_display_names: HashMap::default(),
            current_fn_slob: None,
            cached_int_slices: HashMap::default(),
            loop_mut_caches: expr::LlvmLoopMutCaches::default(),
            has_freestanding_mmio: false,
        }
    }

    /// Configures middle-end pass-skipping flags for pre-desugared/pre-optimized programs.
    pub fn set_prepare_options(&mut self, options: crate::middle::PrepareOptions) {
        self.prepare_options = options;
    }

    /// Sets the search directory for file imports.
    pub fn set_module_search_path(&mut self, path: std::path::PathBuf) {
        self.search_path = Some(path);
    }

    /// Generates a unique ID for dynamic symbols.
    pub(crate) fn get_unique_id(&mut self) -> u32 {
        let id = self.unique_id_counter;
        self.unique_id_counter += 1;
        id
    }

    /// Resolves variable lookup names taking namespaces into account.
    pub(crate) fn resolve_var_name(&self, name: &str) -> String {
        // 1. Local variable in current scope? (not mangled)
        if self.variables.contains_key(name) {
            return name.to_string();
        }

        // 2. Mangled variable in current namespace?
        if !self.variables.is_empty() {
            if let Some(mangled) = self
                .lookup_cache
                .mangled_in_namespace(&self.current_namespace, name)
            {
                if self.variables.contains_key(&mangled) {
                    return mangled;
                }
            }
        }

        // 3 & 4. Global constant or imported global constant (O(1) cached per namespace).
        match self.lookup_cache.resolve_global_var(
            name,
            &self.current_namespace,
            &self.module_imports,
            true,
            |cand| self.globals.contains_key(cand),
        ) {
            Some(resolved) => resolved,
            None => name.to_string(),
        }
    }

    /// Resolves a short function name to its mangled/fully qualified representation.
    pub(crate) fn resolve_function_name(
        &self,
        name: &str,
        current_module: &[String],
    ) -> Option<String> {
        self.lookup_cache
            .resolve_function(name, current_module, &self.module_imports, |cand| {
                self.functions.contains_key(cand)
            })
    }

    /// Resolves a qualified path call to the mangled name, respecting aliases.
    pub(crate) fn resolve_path_call(
        &self,
        segments: &[String],
        _current_module: &[String],
    ) -> Option<String> {
        crate::middle::resolve_path_call_with(
            segments,
            &self.current_namespace,
            &self.module_imports,
            |ty| self.impl_methods.contains_key(ty),
            |fn_name| self.functions.contains_key(fn_name),
        )
    }

    /// Resolves a path prefix alias (e.g. u::greet -> utils::greet).
    pub(crate) fn resolve_path_alias(&self, segments: &[String]) -> Option<String> {
        crate::middle::resolve_path_alias_with(
            segments,
            &self.current_namespace,
            &self.module_imports,
        )
    }

    /// Returns the LLVM i64 type.
    pub(crate) fn i64_type(&self) -> inkwell::types::IntType<'ctx> {
        self.context.i64_type()
    }

    /// Returns the LLVM f64 type.
    pub(crate) fn f64_type(&self) -> inkwell::types::FloatType<'ctx> {
        self.context.f64_type()
    }

    /// Returns the LLVM i1 (bool) type.
    pub(crate) fn bool_type(&self) -> inkwell::types::IntType<'ctx> {
        self.context.bool_type()
    }

    /// Creates a stack allocation in the entry block of the current function.
    pub(crate) fn create_entry_alloca(
        &self,
        function: FunctionValue<'ctx>,
        name: &str,
        ty: BasicTypeEnum<'ctx>,
    ) -> PointerValue<'ctx> {
        let entry = function
            .get_first_basic_block()
            .expect("function must have entry block");
        match entry.get_first_instruction() {
            Some(inst) => self.alloca_builder.position_before(&inst),
            None => self.alloca_builder.position_at_end(entry),
        }
        // LLVM 18's `SetInsertPoint(Instruction*)` copies `inst`'s `!dbg` DILocation onto
        // `alloca_builder`, while a subsequent `SetInsertPoint(BasicBlock*)` leaves that stale
        // location intact across functions. Clearing it prevents cross-subprogram `!dbg` errors.
        self.alloca_builder.unset_current_debug_location();
        self.alloca_builder
            .build_alloca(ty, name)
            .expect("failed to build alloca")
    }

    /// Declares the HR-Lang runtime functions (hr_print_int, etc.).
    pub(crate) fn declare_runtime_functions(&mut self) {
        runtime::declare_runtime_functions(self);
    }

    /// Compiles a full program to the LLVM module.
    pub fn compile_program(&mut self, program: &Program) -> Result<(), Vec<HrError>> {
        self.declare_runtime_functions();
        let (program_items, imports) = crate::middle::prepare_program_with_options(
            program,
            self.search_path.as_deref(),
            self.prepare_options,
        )?;
        self.compile_prepared_items(program_items, imports)
    }

    /// Compiles an owned program to the LLVM module with zero top-level AST cloning.
    pub fn compile_program_owned(&mut self, program: Program) -> Result<(), Vec<HrError>> {
        self.declare_runtime_functions();
        let (program_items, imports) = crate::middle::prepare_owned_program_with_options(
            program,
            self.search_path.as_deref(),
            self.prepare_options,
        )?;
        self.compile_prepared_items(program_items, imports)
    }

    fn compile_prepared_items(
        &mut self,
        program_items: Vec<Item>,
        imports: crate::middle::ModuleImportMap,
    ) -> Result<(), Vec<HrError>> {
        self.module_imports = imports;
        self.lookup_cache.invalidate();
        self.has_slob_functions = crate::middle::items_have_slob(&program_items);

        self.register_all_type_aliases(&program_items);
        self.register_all_enums(&program_items)?;
        self.register_all_structs(&program_items)?;
        self.register_all_functions(&program_items)?;
        self.compile_global_constants(&program_items)?;
        self.lookup_cache.invalidate();
        self.compile_all_function_bodies(&program_items)?;
        self.compile_main_wrapper(&program_items)?;
        self.debug_ctx.finalize();
        Ok(())
    }

    fn register_all_type_aliases(&mut self, items: &[Item]) {
        for item in items {
            match item {
                Item::TypeAlias { name, target, .. } => {
                    self.type_aliases.insert(name.clone(), target.clone());
                }
                Item::Module(m) => {
                    self.register_all_type_aliases(&m.items);
                }
                _ => {}
            }
        }
    }

    fn collect_all_structs<'a>(
        items: &'a [Item],
        namespace: &[String],
        out: &mut Vec<(String, &'a crate::ast::StructDecl)>,
    ) {
        for item in items {
            match item {
                Item::Struct(s) => {
                    let qualified_name = if namespace.is_empty() {
                        s.name.clone()
                    } else {
                        format!("hr_{}_{}", namespace.join("_"), s.name)
                    };
                    out.push((qualified_name, s));
                }
                Item::Module(m) => {
                    let mut nested = namespace.to_vec();
                    nested.push(m.name.clone());
                    Self::collect_all_structs(&m.items, &nested, out);
                }
                _ => {}
            }
        }
    }

    /// First pass: register all struct declarations with dependency ordering.
    fn register_all_structs(&mut self, items: &[Item]) -> Result<(), Vec<HrError>> {
        let mut structs = Vec::new();
        Self::collect_all_structs(items, &[], &mut structs);

        let all_names: HashSet<String> = structs
            .iter()
            .map(|(_, s)| s.name.clone())
            .chain(structs.iter().map(|(qname, _)| qname.clone()))
            .collect();

        let mut pending = structs;
        while !pending.is_empty() {
            let mut progress = false;
            let mut next_pending = Vec::new();

            for (qualified_name, s) in pending {
                let ready = s.fields.iter().all(|f| match &f.ty {
                    HrType::Named(name) => {
                        self.is_enum(name)
                            || self.lookup_struct_type(name).is_some()
                            || !all_names.contains(name)
                    }
                    _ => true,
                });

                if ready {
                    let field_types: Vec<BasicTypeEnum> = s
                        .fields
                        .iter()
                        .map(|f| hr_type_to_llvm(self, &f.ty))
                        .collect();
                    let struct_ty = self.context.opaque_struct_type(&qualified_name);
                    struct_ty.set_body(&field_types, false);
                    self.struct_types.insert(qualified_name.clone(), struct_ty);

                    let mut field_offsets = HashMap::default();
                    let mut field_types_map = HashMap::default();
                    for (i, f) in s.fields.iter().enumerate() {
                        field_offsets.insert(f.name.clone(), i as u32);
                        field_types_map.insert(f.name.clone(), f.ty.clone());
                    }
                    self.struct_field_offsets
                        .insert(qualified_name.clone(), field_offsets);
                    self.struct_field_types
                        .insert(qualified_name, field_types_map);
                    progress = true;
                } else {
                    next_pending.push((qualified_name, s));
                }
            }

            if !progress {
                for (qualified_name, s) in next_pending {
                    let field_types: Vec<BasicTypeEnum> = s
                        .fields
                        .iter()
                        .map(|f| hr_type_to_llvm(self, &f.ty))
                        .collect();
                    let struct_ty = self.context.opaque_struct_type(&qualified_name);
                    struct_ty.set_body(&field_types, false);
                    self.struct_types.insert(qualified_name.clone(), struct_ty);

                    let mut field_offsets = HashMap::default();
                    let mut field_types_map = HashMap::default();
                    for (i, f) in s.fields.iter().enumerate() {
                        field_offsets.insert(f.name.clone(), i as u32);
                        field_types_map.insert(f.name.clone(), f.ty.clone());
                    }
                    self.struct_field_offsets
                        .insert(qualified_name.clone(), field_offsets);
                    self.struct_field_types
                        .insert(qualified_name, field_types_map);
                }
                break;
            }
            pending = next_pending;
        }
        Ok(())
    }

    /// First pass: register all enum declarations.
    fn register_all_enums(&mut self, items: &[Item]) -> Result<(), Vec<HrError>> {
        self.register_enums_recursive(items, &[])
    }

    fn register_enums_recursive(
        &mut self,
        items: &[Item],
        namespace: &[String],
    ) -> Result<(), Vec<HrError>> {
        for item in items {
            match item {
                Item::Enum(e) => {
                    let qualified_name = if namespace.is_empty() {
                        e.name.clone()
                    } else {
                        format!("hr_{}_{}", namespace.join("_"), e.name)
                    };
                    let mut namespaced_enum = e.clone();
                    namespaced_enum.name = qualified_name.clone();
                    self.enum_by_short
                        .entry(e.name.clone())
                        .or_insert_with(|| qualified_name.clone());
                    for (idx, var) in namespaced_enum.variants.iter().enumerate() {
                        self.variant_by_short
                            .entry(var.name.clone())
                            .or_insert_with(|| crate::middle::VariantLookupEntry {
                                enum_name: qualified_name.clone(),
                                tag_index: idx,
                                fields: var.fields.clone(),
                            });
                    }
                    self.enums.insert(qualified_name, namespaced_enum);
                }
                Item::Module(m) => {
                    let mut nested = namespace.to_vec();
                    nested.push(m.name.clone());
                    self.register_enums_recursive(&m.items, &nested)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// First pass: register all function declarations.
    fn register_all_functions(&mut self, items: &[Item]) -> Result<(), Vec<HrError>> {
        self.register_functions_recursive(items, &[])
    }

    fn register_functions_recursive(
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
                    let display_name = if namespace.is_empty() {
                        f.name.clone()
                    } else {
                        format!("{}::{}", namespace.join("::"), f.name)
                    };
                    self.function_display_names
                        .insert(mangled_name.clone(), display_name);
                    let prev_ns =
                        std::mem::replace(&mut self.current_namespace, namespace.to_vec());
                    stmt::register_function_with_name(self, f, &mangled_name)?;
                    self.current_namespace = prev_ns;
                    let raw_ret_ty = crate::ast::types::HrType::or_void(f.return_type.clone());
                    let ret_ty = self.qualify_module_hr_type(&raw_ret_ty, namespace);
                    self.function_return_types
                        .insert(mangled_name.clone(), ret_ty);
                    let param_names: Vec<String> =
                        f.params.iter().map(|p| p.name.clone()).collect();
                    let defaults: Vec<Option<crate::ast::Expr>> = f
                        .params
                        .iter()
                        .map(|p| p.default_value.clone().map(|b| *b))
                        .collect();
                    self.function_param_names
                        .insert(mangled_name.clone(), param_names);
                    self.function_defaults.insert(mangled_name, defaults);
                }
                Item::Module(m) => {
                    let mut nested = namespace.to_vec();
                    nested.push(m.name.clone());
                    self.register_functions_recursive(&m.items, &nested)?;
                }
                Item::ExternBlock(eb) => {
                    self.register_extern_block(eb, namespace)?;
                }
                Item::Impl(impl_block) => {
                    let (resolved_target, type_name) =
                        self.resolve_impl_target_type(&impl_block.target_type, namespace);
                    let mut registered_names = Vec::new();
                    for method in &impl_block.methods {
                        let mangled_name = format!("{}_{}", type_name, method.name);
                        self.function_display_names
                            .insert(mangled_name.clone(), method.name.clone());
                        let resolved_method =
                            crate::middle::resolve_self_type_in_method(method, &resolved_target);
                        let prev_ns =
                            std::mem::replace(&mut self.current_namespace, namespace.to_vec());
                        stmt::register_function_with_name(self, &resolved_method, &mangled_name)?;
                        self.current_namespace = prev_ns;
                        let raw_ret_ty =
                            crate::ast::types::HrType::or_void(resolved_method.return_type.clone());
                        let ret_ty = self.qualify_module_hr_type(&raw_ret_ty, namespace);
                        self.function_return_types
                            .insert(mangled_name.clone(), ret_ty);
                        let param_names: Vec<String> = resolved_method
                            .params
                            .iter()
                            .map(|p| p.name.clone())
                            .collect();
                        let defaults: Vec<Option<crate::ast::Expr>> = resolved_method
                            .params
                            .iter()
                            .map(|p| p.default_value.clone().map(|b| *b))
                            .collect();
                        self.function_param_names
                            .insert(mangled_name.clone(), param_names);
                        self.function_defaults.insert(mangled_name, defaults);
                        registered_names.push(method.name.clone());
                    }
                    self.impl_methods
                        .entry(type_name.clone())
                        .or_default()
                        .extend(registered_names);
                    // Track Crashout trait implementations for custom drop.
                    if impl_block.trait_name.as_deref() == Some(crate::lexer::token::TRAIT_CRASHOUT)
                    {
                        self.crashout_types.insert(type_name);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Registers declarations inside a jailbreak FFI block.
    pub(crate) fn register_extern_block(
        &mut self,
        eb: &crate::ast::ExternBlockDecl,
        namespace: &[String],
    ) -> Result<(), Vec<HrError>> {
        for decl in &eb.declarations {
            if matches!(
                decl.name.as_str(),
                "hr_io_write_u8"
                    | "hr_io_read_u8"
                    | "hr_memory_write_u8"
                    | "hr_memory_read_u8"
                    | "hr_memory_write_u16"
                    | "hr_memory_read_u16"
            ) {
                self.has_freestanding_mmio = true;
            }
            let mut param_types = Vec::new();
            for p in &decl.params {
                let llvm_ty = hr_type_to_llvm(self, &p.ty);
                match llvm_ty {
                    BasicTypeEnum::IntType(it) => param_types.push(it.into()),
                    BasicTypeEnum::FloatType(ft) => param_types.push(ft.into()),
                    BasicTypeEnum::PointerType(pt) => param_types.push(pt.into()),
                    BasicTypeEnum::StructType(st) => param_types.push(st.into()),
                    _ => param_types.push(self.i64_type().into()),
                }
            }
            let ret_type = match &decl.return_type {
                Some(ty) => hr_type_to_llvm(self, ty),
                None => self.i64_type().into(),
            };
            let fn_type = match ret_type {
                BasicTypeEnum::IntType(it) => it.fn_type(&param_types, false),
                BasicTypeEnum::FloatType(ft) => ft.fn_type(&param_types, false),
                BasicTypeEnum::PointerType(pt) => pt.fn_type(&param_types, false),
                BasicTypeEnum::StructType(st) => st.fn_type(&param_types, false),
                _ => self.i64_type().fn_type(&param_types, false),
            };

            let mangled_name = if namespace.is_empty() {
                decl.name.clone()
            } else {
                format!("hr_{}_{}", namespace.join("_"), decl.name)
            };

            let ret_ty = crate::ast::types::HrType::or_void(decl.return_type.clone());
            self.function_return_types
                .insert(mangled_name.clone(), ret_ty);

            if self.is_jit {
                let function = self.module.add_function(&mangled_name, fn_type, None);
                self.functions.insert(mangled_name.clone(), function);
                self.compile_jit_extern_wrapper(function, decl)?;
            } else {
                let function = match self.module.get_function(&decl.name) {
                    Some(f) => f,
                    None => self.module.add_function(&decl.name, fn_type, None),
                };
                self.functions.insert(mangled_name, function);
            }
        }
        Ok(())
    }

    /// Compiles a dynamic JIT wrapper that marshals arguments and calls `hr_rust_bridge_call`.
    fn compile_jit_extern_wrapper(
        &mut self,
        function: inkwell::values::FunctionValue<'ctx>,
        decl: &crate::ast::ExternDecl,
    ) -> Result<(), Vec<HrError>> {
        debug_info::attach_uwtable(self.context, function);
        let prev_bb = self.builder.get_insert_block();
        let prev_dbg = self.debug_ctx.save_and_clear_debug_location(&self.builder);
        let entry = self.context.append_basic_block(function, "entry");
        self.builder.position_at_end(entry);

        let param_count = decl.params.len();

        let name_ptr = self
            .builder
            .build_global_string_ptr(&decl.name, &format!("extern_name_{}", decl.name))
            .map_err(|e| codegen_errors(format!("Failed to build extern name: {e}")))?
            .as_pointer_value();

        let ptr_ty = self.context.ptr_type(AddressSpace::default());

        let (args_ptr, types_ptr): (BasicValueEnum<'ctx>, BasicValueEnum<'ctx>) = if param_count > 0
        {
            let args_alloca = self
                .builder
                .build_array_alloca(
                    self.i64_type(),
                    self.i64_type().const_int(param_count as u64, false),
                    "args",
                )
                .map_err(|e| codegen_errors(format!("args alloca failed: {e}")))?;
            let types_alloca = self
                .builder
                .build_array_alloca(
                    self.i64_type(),
                    self.i64_type().const_int(param_count as u64, false),
                    "types",
                )
                .map_err(|e| codegen_errors(format!("types alloca failed: {e}")))?;

            for (i, param_decl) in decl.params.iter().enumerate().take(param_count) {
                let val = function
                    .get_nth_param(i as u32)
                    .ok_or_else(|| codegen_errors(format!("bridge missing param {i}")))?;

                let val_i64 = if val.is_int_value() {
                    let iv = val.into_int_value();
                    if iv.get_type().get_bit_width() == 64 {
                        iv
                    } else {
                        self.builder
                            .build_int_z_extend(iv, self.i64_type(), "zext")
                            .map_err(|e| codegen_errors(format!("zext failed: {e}")))?
                    }
                } else if val.is_float_value() {
                    self.builder
                        .build_bit_cast(val.into_float_value(), self.i64_type(), "bitcast")
                        .map(|v| v.into_int_value())
                        .map_err(|e| codegen_errors(format!("bitcast failed: {e}")))?
                } else if val.is_pointer_value() {
                    self.builder
                        .build_ptr_to_int(val.into_pointer_value(), self.i64_type(), "ptr2int")
                        .map_err(|e| codegen_errors(format!("ptr2int failed: {e}")))?
                } else {
                    self.i64_type().const_int(0, false)
                };

                let args_gep = unsafe {
                    self.builder
                        .build_gep(
                            self.i64_type(),
                            args_alloca,
                            &[self.i64_type().const_int(i as u64, false)],
                            "args_gep",
                        )
                        .map_err(|e| codegen_errors(format!("gep failed: {e}")))?
                };
                self.builder
                    .build_store(args_gep, val_i64)
                    .map_err(|e| codegen_errors(format!("store failed: {e}")))?;

                let tag = match &param_decl.ty {
                    crate::ast::types::HrType::Int => 0,
                    crate::ast::types::HrType::Float => 1,
                    crate::ast::types::HrType::Str => 2,
                    crate::ast::types::HrType::Bool => 3,
                    _ => 0,
                };
                let tag_val = self.i64_type().const_int(tag, false);

                let types_gep = unsafe {
                    self.builder
                        .build_gep(
                            self.i64_type(),
                            types_alloca,
                            &[self.i64_type().const_int(i as u64, false)],
                            "types_gep",
                        )
                        .map_err(|e| codegen_errors(format!("gep failed: {e}")))?
                };
                self.builder
                    .build_store(types_gep, tag_val)
                    .map_err(|e| codegen_errors(format!("store failed: {e}")))?;
            }
            (args_alloca.into(), types_alloca.into())
        } else {
            (ptr_ty.const_null().into(), ptr_ty.const_null().into())
        };

        let bridge_call_fn = match self.module.get_function("hr_rust_bridge_call") {
            Some(f) => f,
            None => {
                let name_ptr_ty = self.context.ptr_type(AddressSpace::default());
                let args_ptr_ty = self.context.ptr_type(AddressSpace::default());
                let types_ptr_ty = self.context.ptr_type(AddressSpace::default());
                let count_ty = self.i64_type();
                let bridge_call_fn_ty = self.i64_type().fn_type(
                    &[
                        name_ptr_ty.into(),
                        args_ptr_ty.into(),
                        types_ptr_ty.into(),
                        count_ty.into(),
                    ],
                    false,
                );
                self.module
                    .add_function("hr_rust_bridge_call", bridge_call_fn_ty, None)
            }
        };

        let call = self
            .builder
            .build_call(
                bridge_call_fn,
                &[
                    name_ptr.into(),
                    args_ptr.into(),
                    types_ptr.into(),
                    self.i64_type().const_int(param_count as u64, false).into(),
                ],
                "bridge_ret",
            )
            .map_err(|e| codegen_errors(format!("bridge call failed: {e}")))?;

        let ret_i64 = call
            .try_as_basic_value()
            .left()
            .ok_or_else(|| codegen_errors("hr_rust_bridge_call returned void".to_string()))?
            .into_int_value();

        let ret_ty = crate::ast::types::HrType::or_void(decl.return_type.clone());
        let return_val: BasicValueEnum<'ctx> = match ret_ty {
            crate::ast::types::HrType::Void => self.i64_type().const_int(0, false).into(),
            crate::ast::types::HrType::Int => ret_i64.into(),
            crate::ast::types::HrType::Bool => self
                .builder
                .build_int_truncate(ret_i64, self.bool_type(), "i64_to_i1")
                .map_err(|e| codegen_errors(format!("truncate failed: {e}")))?
                .into(),
            crate::ast::types::HrType::Float => self
                .builder
                .build_bit_cast(ret_i64, self.f64_type(), "i64_to_f64")
                .map_err(|e| codegen_errors(format!("bitcast failed: {e}")))?,
            crate::ast::types::HrType::Str => self
                .builder
                .build_int_to_ptr(ret_i64, ptr_ty, "i64_to_ptr")
                .map_err(|e| codegen_errors(format!("inttoptr failed: {e}")))?
                .into(),
            _ => ret_i64.into(),
        };

        self.builder
            .build_return(Some(&return_val))
            .map_err(|e| codegen_errors(format!("return build failed: {e}")))?;

        if let Some(bb) = prev_bb {
            self.builder.position_at_end(bb);
        }
        self.debug_ctx
            .restore_debug_location(&self.builder, prev_dbg);
        Ok(())
    }

    /// Compiles top-level constants as LLVM globals recursively.
    fn compile_global_constants(&mut self, items: &[Item]) -> Result<(), Vec<HrError>> {
        self.compile_global_constants_recursive(items, &[])
    }

    fn compile_global_constants_recursive(
        &mut self,
        items: &[Item],
        namespace: &[String],
    ) -> Result<(), Vec<HrError>> {
        for item in items {
            match item {
                Item::Stmt(Stmt::ConstDecl {
                    name, ty, value, ..
                }) => {
                    let mangled_name = if namespace.is_empty() {
                        name.clone()
                    } else {
                        format!("hr_{}_{}", namespace.join("_"), name)
                    };
                    self.compile_one_global_constant(&mangled_name, value)?;
                    let resolved_ty = expr::resolve_codegen_alias(self, ty).clone();
                    let effective_ty = if resolved_ty != HrType::Void {
                        Some(resolved_ty)
                    } else {
                        match value {
                            Expr::StringLit { .. } => Some(HrType::Str),
                            Expr::BoolLit { .. } => Some(HrType::Bool),
                            _ if Self::eval_const_int(value).is_some() => Some(HrType::Int),
                            _ if crate::middle::eval_const_float(value).is_some() => {
                                Some(HrType::Float)
                            }
                            _ => None,
                        }
                    };
                    if let Some(ghr) = effective_ty {
                        self.global_hr_types.insert(mangled_name, ghr);
                    }
                }
                Item::Stmt(Stmt::VarDecl {
                    name, ty, value, ..
                }) => {
                    let mangled_name = if namespace.is_empty() {
                        name.clone()
                    } else {
                        format!("hr_{}_{}", namespace.join("_"), name)
                    };
                    let inferred_ty = match ty {
                        Some(explicit) => Some(explicit.clone()),
                        None => match value {
                            Expr::IntLit { .. } => Some(HrType::Int),
                            Expr::FloatLit { .. } => Some(HrType::Float),
                            Expr::BoolLit { .. } => Some(HrType::Bool),
                            Expr::CharLit { .. } => Some(HrType::Char),
                            _ => None,
                        },
                    };
                    if let Some(hr_ty) = inferred_ty {
                        let resolved_ty = expr::resolve_codegen_alias(self, &hr_ty).clone();
                        if matches!(
                            resolved_ty,
                            HrType::Int
                                | HrType::SizedInt(_)
                                | HrType::Float
                                | HrType::Bool
                                | HrType::Char
                        ) && !self.globals.contains_key(&mangled_name)
                        {
                            let llvm_ty = hr_type_to_llvm(self, &resolved_ty);
                            let gv = self.module.add_global(
                                llvm_ty,
                                Some(AddressSpace::default()),
                                &mangled_name,
                            );
                            gv.set_initializer(&llvm_ty.const_zero());
                            gv.set_constant(false);
                            self.globals
                                .insert(mangled_name.clone(), gv.as_pointer_value());
                            self.global_types.insert(mangled_name.clone(), llvm_ty);
                            self.global_hr_types.insert(mangled_name, resolved_ty);
                        }
                    }
                }
                Item::Stan(s) => {
                    let flag_name = format!("__hr_stan_active_{}", s.name);
                    let i64_ty = self.context.i64_type();
                    let gv =
                        self.module
                            .add_global(i64_ty, Some(AddressSpace::default()), &flag_name);
                    // 0 = active (.bss default on bare-metal M68K and hosted ELF), 1 = ghosted
                    gv.set_initializer(&i64_ty.const_int(0, false));
                    gv.set_constant(false);
                    let ptr = gv.as_pointer_value();
                    let ty: BasicTypeEnum<'ctx> = i64_ty.into();
                    self.globals.insert(flag_name.clone(), ptr);
                    self.global_types.insert(flag_name.clone(), ty);
                    self.global_hr_types.insert(flag_name, HrType::Int);
                }
                Item::Module(m) => {
                    let mut nested = namespace.to_vec();
                    nested.push(m.name.clone());
                    self.compile_global_constants_recursive(&m.items, &nested)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}

pub mod pipeline;
pub use pipeline::*;
mod types_abi;
pub(crate) use types_abi::*;
