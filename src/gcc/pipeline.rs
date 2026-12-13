//! Full compilation pipeline, M68000 / native target drivers, and JIT execution
//! for the HR-Lang GCC (`libgccjit`) frontend.

use std::path::PathBuf;

use rustc_hash::FxHashMap as HashMap;

pub use super::m68k_driver::{
    compile_file_for_megadrive_gcc, compile_for_megadrive_with_search_path,
    emit_asm_for_megadrive_with_search_path,
};
use crate::{
    ast::{types::HrType, Expr, ExternBlockDecl, Item, Program, Stmt, StructDecl},
    error::{HrError, HrResult},
    gcc::{
        ffi::{GccJitFunctionKind, GccJitGlobalKind, GccJitOutputKind},
        gcc_errors, runtime, stmt, GccCodegen, GccOptLevel, GccTargetArch, GccValKind,
    },
};

impl GccCodegen {
    /// Compiles a complete HR-Lang [`Program`] into the active `libgccjit` context.
    pub fn compile_program(&mut self, program: &Program) -> Result<(), Vec<HrError>> {
        runtime::declare_runtime_functions(self);
        let (program_items, imports) = crate::middle::prepare_program_with_options(
            program,
            self.search_path.as_deref(),
            self.prepare_options,
        )?;
        self.compile_prepared_items(program_items, imports)
    }

    /// Compiles an owned HR-Lang [`Program`] into the active `libgccjit` context without cloning.
    pub fn compile_program_owned(&mut self, program: Program) -> Result<(), Vec<HrError>> {
        runtime::declare_runtime_functions(self);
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
        self.register_all_enums(&program_items);
        self.register_all_structs(&program_items);
        self.register_all_functions(&program_items)?;
        self.compile_global_constants(&program_items);
        self.lookup_cache.invalidate();
        self.compile_all_function_bodies(&program_items)?;
        self.compile_main_wrapper(&program_items)?;
        self.check_context_error()?;
        Ok(())
    }

    fn register_all_type_aliases(&mut self, items: &[Item]) {
        for item in items {
            match item {
                Item::TypeAlias { name, target, .. } => {
                    self.type_aliases.insert(name.clone(), target.clone());
                }
                Item::Module(m) => self.register_all_type_aliases(&m.items),
                _ => {}
            }
        }
    }

    fn register_all_enums(&mut self, items: &[Item]) {
        self.register_enums_recursive(items, &[]);
    }

    fn register_enums_recursive(&mut self, items: &[Item], namespace: &[String]) {
        for item in items {
            match item {
                Item::Enum(e) => {
                    let qname = if namespace.is_empty() {
                        e.name.clone()
                    } else {
                        format!("hr_{}_{}", namespace.join("_"), e.name)
                    };
                    let mut edecl = e.clone();
                    edecl.name = qname.clone();
                    self.enum_by_short
                        .entry(e.name.clone())
                        .or_insert_with(|| qname.clone());
                    for (idx, var) in edecl.variants.iter().enumerate() {
                        self.variant_by_short
                            .entry(var.name.clone())
                            .or_insert_with(|| crate::middle::VariantLookupEntry {
                                enum_name: qname.clone(),
                                tag_index: idx,
                                fields: var.fields.clone(),
                            });
                    }
                    self.enums.insert(qname, edecl);
                }
                Item::Module(m) => {
                    let mut nested = namespace.to_vec();
                    nested.push(m.name.clone());
                    self.register_enums_recursive(&m.items, &nested);
                }
                _ => {}
            }
        }
    }

    fn collect_all_structs<'a>(
        items: &'a [Item],
        namespace: &[String],
        out: &mut Vec<(String, &'a StructDecl)>,
    ) {
        for item in items {
            match item {
                Item::Struct(s) => {
                    let qname = if namespace.is_empty() {
                        s.name.clone()
                    } else {
                        format!("hr_{}_{}", namespace.join("_"), s.name)
                    };
                    out.push((qname, s));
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

    fn register_all_structs(&mut self, items: &[Item]) {
        let mut structs = Vec::new();
        Self::collect_all_structs(items, &[], &mut structs);

        // First pass: create opaque structs for all declared structs
        for (qname, _) in &structs {
            let c_name = self.c_str(qname);
            let s_ptr = unsafe {
                (self.lib.gcc_jit_context_new_opaque_struct)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    c_name.as_ptr(),
                )
            };
            let s_ty = unsafe { (self.lib.gcc_jit_struct_as_type)(s_ptr) };
            self.struct_defs.insert(qname.clone(), s_ptr);
            self.struct_types.insert(qname.clone(), s_ty);
        }

        // Second pass: populate struct fields
        for (qname, s) in structs {
            let s_ptr = *self.struct_defs.get(&qname).unwrap();
            let mut field_ptrs = Vec::with_capacity(s.fields.len());
            let mut field_map = HashMap::default();
            let mut field_order = Vec::with_capacity(s.fields.len());
            let mut ftype_map = HashMap::default();

            for f in &s.fields {
                let (fty, fkind) = self.hr_type_to_gcc(&f.ty);
                let c_fname = self.c_str(&f.name);
                let fptr = unsafe {
                    (self.lib.gcc_jit_context_new_field)(
                        self.ctxt,
                        std::ptr::null_mut(),
                        fty,
                        c_fname.as_ptr(),
                    )
                };
                field_ptrs.push(fptr);
                field_order.push((fptr, fty, fkind.clone()));
                field_map.insert(f.name.clone(), (fptr, fty, fkind));
                ftype_map.insert(f.name.clone(), f.ty.clone());
            }

            if field_ptrs.is_empty() {
                let dummy_c = self.c_str("__dummy");
                let dummy_f = unsafe {
                    (self.lib.gcc_jit_context_new_field)(
                        self.ctxt,
                        std::ptr::null_mut(),
                        self.i64_ty,
                        dummy_c.as_ptr(),
                    )
                };
                field_ptrs.push(dummy_f);
                field_order.push((dummy_f, self.i64_ty, GccValKind::Int));
            }

            unsafe {
                (self.lib.gcc_jit_struct_set_fields)(
                    s_ptr,
                    std::ptr::null_mut(),
                    field_ptrs.len() as i32,
                    field_ptrs.as_mut_ptr(),
                );
            }
            self.struct_fields.insert(qname.clone(), field_map);
            self.struct_field_order.insert(qname.clone(), field_order);
            self.struct_field_types.insert(qname, ftype_map);
        }
    }

    pub(crate) fn qualify_gcc_module_hr_type(&self, ty: &HrType, namespace: &[String]) -> HrType {
        if namespace.is_empty() {
            return ty.clone();
        }
        let ns_prefix = format!("hr_{}_", namespace.join("_"));
        match ty {
            HrType::Named(n) if !n.contains("::") && !n.starts_with("hr_") => {
                let q = format!("{ns_prefix}{n}");
                if self.struct_types.contains_key(&q) || self.enums.contains_key(&q) {
                    HrType::Named(q)
                } else {
                    ty.clone()
                }
            }
            HrType::Option(inner) => {
                HrType::Option(Box::new(self.qualify_gcc_module_hr_type(inner, namespace)))
            }
            HrType::Result(ok, err) => HrType::Result(
                Box::new(self.qualify_gcc_module_hr_type(ok, namespace)),
                Box::new(self.qualify_gcc_module_hr_type(err, namespace)),
            ),
            HrType::Array(inner) => {
                HrType::Array(Box::new(self.qualify_gcc_module_hr_type(inner, namespace)))
            }
            HrType::HashMap(k, v) => HrType::HashMap(
                Box::new(self.qualify_gcc_module_hr_type(k, namespace)),
                Box::new(self.qualify_gcc_module_hr_type(v, namespace)),
            ),
            HrType::Tuple(elems) => HrType::Tuple(
                elems
                    .iter()
                    .map(|e| self.qualify_gcc_module_hr_type(e, namespace))
                    .collect(),
            ),
            HrType::Ref(inner, lt) => HrType::Ref(
                Box::new(self.qualify_gcc_module_hr_type(inner, namespace)),
                lt.clone(),
            ),
            HrType::RefMut(inner, lt) => HrType::RefMut(
                Box::new(self.qualify_gcc_module_hr_type(inner, namespace)),
                lt.clone(),
            ),
            _ => ty.clone(),
        }
    }

    pub(crate) fn resolve_gcc_impl_target_type(
        &self,
        target_ty: &HrType,
        namespace: &[String],
    ) -> (HrType, String) {
        let resolved = crate::gcc::expr_stdlib::unwrap_gcc_hr_type(self, target_ty.clone());
        let qualified = self.qualify_gcc_module_hr_type(&resolved, namespace);
        let type_name = match &qualified {
            HrType::Named(n) => n.clone(),
            other => format!("{other:?}"),
        };
        (qualified, type_name)
    }

    pub(crate) fn lookup_impl_target_name(&self, name: &str) -> Option<String> {
        if let Some(canon) = self.lookup_struct_name(name) {
            if self.impl_methods.contains_key(&canon) {
                return Some(canon);
            }
        }
        if self.impl_methods.contains_key(name) {
            return Some(name.to_string());
        }
        if !self.current_namespace.is_empty() && !name.contains("::") {
            let q = format!("hr_{}_{}", self.current_namespace.join("_"), name);
            if self.impl_methods.contains_key(&q) {
                return Some(q);
            }
        }
        if name.contains("::") {
            let segs: Vec<String> = name.split("::").map(ToString::to_string).collect();
            if let Some(aliased) = self.resolve_path_alias(&segs) {
                let mangled = format!("hr_{}", aliased.replace("::", "_"));
                if self.impl_methods.contains_key(&mangled) {
                    return Some(mangled);
                }
            }
            let mangled = format!("hr_{}", name.replace("::", "_"));
            if self.impl_methods.contains_key(&mangled) {
                return Some(mangled);
            }
        }
        let short = match name.rsplit("::").next() {
            Some(s) => s,
            None => name,
        };
        self.impl_methods
            .keys()
            .find(|k| k.as_str() == short || k.ends_with(&format!("_{short}")))
            .cloned()
    }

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
                    let mangled = if namespace.is_empty() {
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
                        .insert(mangled.clone(), display_name);
                    let prev_ns =
                        std::mem::replace(&mut self.current_namespace, namespace.to_vec());
                    stmt::register_function_with_name(self, f, &mangled)?;
                    self.current_namespace = prev_ns;
                    let raw_ret = HrType::or_void(f.return_type.clone());
                    let q_ret = self.qualify_gcc_module_hr_type(&raw_ret, namespace);
                    self.function_return_types.insert(mangled.clone(), q_ret);
                    let pnames: Vec<String> = f.params.iter().map(|p| p.name.clone()).collect();
                    let defaults: Vec<Option<Expr>> = f
                        .params
                        .iter()
                        .map(|p| p.default_value.clone().map(|b| *b))
                        .collect();
                    self.function_param_names.insert(mangled.clone(), pnames);
                    self.function_defaults.insert(mangled, defaults);
                }
                Item::Module(m) => {
                    let mut nested = namespace.to_vec();
                    nested.push(m.name.clone());
                    self.register_functions_recursive(&m.items, &nested)?;
                }
                Item::ExternBlock(eb) => {
                    self.register_extern_block(eb, namespace);
                }
                Item::Impl(impl_block) => {
                    let (resolved_target, type_name) =
                        self.resolve_gcc_impl_target_type(&impl_block.target_type, namespace);
                    let mut registered = Vec::new();
                    for method in &impl_block.methods {
                        let mangled = format!("{type_name}_{}", method.name);
                        self.function_display_names
                            .insert(mangled.clone(), method.name.clone());
                        let resolved =
                            crate::middle::resolve_self_type_in_method(method, &resolved_target);
                        let prev_ns =
                            std::mem::replace(&mut self.current_namespace, namespace.to_vec());
                        stmt::register_function_with_name(self, &resolved, &mangled)?;
                        self.current_namespace = prev_ns;
                        let raw_ret = HrType::or_void(resolved.return_type.clone());
                        let q_ret = self.qualify_gcc_module_hr_type(&raw_ret, namespace);
                        self.function_return_types.insert(mangled.clone(), q_ret);
                        let pnames: Vec<String> =
                            resolved.params.iter().map(|p| p.name.clone()).collect();
                        let defaults: Vec<Option<Expr>> = resolved
                            .params
                            .iter()
                            .map(|p| p.default_value.clone().map(|b| *b))
                            .collect();
                        self.function_param_names.insert(mangled.clone(), pnames);
                        self.function_defaults.insert(mangled, defaults);
                        registered.push(method.name.clone());
                    }
                    self.impl_methods
                        .entry(type_name.clone())
                        .or_default()
                        .extend(registered);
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

    fn register_extern_block(&mut self, eb: &ExternBlockDecl, namespace: &[String]) {
        for decl in &eb.declarations {
            let mut param_ptrs = Vec::with_capacity(decl.params.len());
            let mut param_meta = Vec::with_capacity(decl.params.len());
            for p in &decl.params {
                let (pty, pkind) = self.hr_type_to_gcc(&p.ty);
                param_ptrs.push(self.new_param(pty, &p.name));
                param_meta.push((pty, pkind));
            }
            let ret_hr = HrType::or_void(decl.return_type.clone());
            let is_void = matches!(decl.return_type, Some(HrType::Void) | None);
            let (ret_ty, _) = if is_void {
                (self.void_ty, GccValKind::Void)
            } else {
                self.hr_type_to_gcc(&ret_hr)
            };

            let mangled = if namespace.is_empty() {
                decl.name.clone()
            } else {
                format!("hr_{}_{}", namespace.join("_"), decl.name)
            };

            let func = if let Some(&existing) = self.functions.get(&decl.name) {
                existing
            } else {
                let c_name = self.c_str(&decl.name);
                unsafe {
                    (self.lib.gcc_jit_context_new_function)(
                        self.ctxt,
                        std::ptr::null_mut(),
                        GccJitFunctionKind::Imported,
                        ret_ty,
                        c_name.as_ptr(),
                        param_ptrs.len() as i32,
                        param_ptrs.as_mut_ptr(),
                        0,
                    )
                }
            };

            if is_void {
                self.void_return_functions.insert(mangled.clone());
            } else {
                self.void_return_functions.remove(&mangled);
            }
            self.functions.insert(mangled.clone(), func);
            self.function_return_types.insert(mangled.clone(), ret_hr);
            self.function_param_types.insert(mangled, param_meta);
        }
    }

    fn compile_global_constants(&mut self, items: &[Item]) {
        self.compile_global_constants_recursive(items, &[]);
    }

    fn compile_global_constants_recursive(&mut self, items: &[Item], namespace: &[String]) {
        for item in items {
            match item {
                Item::Stmt(Stmt::ConstDecl {
                    name, ty, value, ..
                }) => {
                    let mangled = if namespace.is_empty() {
                        name.clone()
                    } else {
                        format!("hr_{}_{}", namespace.join("_"), name)
                    };
                    let resolved_ty = crate::gcc::expr_stdlib::resolve_gcc_alias(self, ty.clone());
                    let effective_ty = if resolved_ty != HrType::Void {
                        Some(resolved_ty)
                    } else {
                        match value {
                            Expr::StringLit { .. } => Some(HrType::Str),
                            Expr::BoolLit { .. } => Some(HrType::Bool),
                            _ if crate::middle::eval_const_int(value).is_some() => {
                                Some(HrType::Int)
                            }
                            _ if crate::middle::eval_const_float(value).is_some() => {
                                Some(HrType::Float)
                            }
                            _ => None,
                        }
                    };
                    if let Some(ghr) = effective_ty {
                        self.global_hr_types.insert(mangled.clone(), ghr);
                    }
                    runtime::register_global_const_expr(self, mangled, value);
                }
                Item::Stmt(Stmt::VarDecl {
                    name, ty, value, ..
                }) => {
                    let mangled = if namespace.is_empty() {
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
                        let resolved = crate::gcc::expr_stdlib::resolve_gcc_alias(self, hr_ty);
                        if matches!(
                            resolved,
                            HrType::Int
                                | HrType::SizedInt(_)
                                | HrType::Float
                                | HrType::Bool
                                | HrType::Char
                        ) && !self.globals.contains_key(&mangled)
                        {
                            let (g_ty, g_kind) = self.hr_type_to_gcc(&resolved);
                            let c_name = self.c_str(&mangled);
                            let g = unsafe {
                                (self.lib.gcc_jit_context_new_global)(
                                    self.ctxt,
                                    std::ptr::null_mut(),
                                    GccJitGlobalKind::Internal,
                                    g_ty,
                                    c_name.as_ptr(),
                                )
                            };
                            let init_rval = self.default_rvalue_for_type(g_ty, &g_kind);
                            unsafe {
                                (self.lib.gcc_jit_global_set_initializer_rvalue)(g, init_rval);
                            }
                            self.globals.insert(mangled.clone(), g);
                            self.global_types.insert(mangled.clone(), (g_ty, g_kind));
                            self.global_hr_types.insert(mangled, resolved);
                        }
                    }
                }
                Item::Stan(s) => {
                    let flag_name = format!("{}{}", crate::middle::STAN_ACTIVE_PREFIX, s.name);
                    let c_name = self.c_str(&flag_name);
                    let g = unsafe {
                        (self.lib.gcc_jit_context_new_global)(
                            self.ctxt,
                            std::ptr::null_mut(),
                            GccJitGlobalKind::Exported,
                            self.i64_ty,
                            c_name.as_ptr(),
                        )
                    };
                    // 0 = active (.bss default on bare-metal M68000 and hosted ELF), 1 = ghosted
                    let zero = self.const_i64(0);
                    unsafe {
                        (self.lib.gcc_jit_global_set_initializer_rvalue)(g, zero);
                    }
                    self.globals.insert(flag_name.clone(), g);
                    self.global_types
                        .insert(flag_name.clone(), (self.i64_ty, GccValKind::Int));
                    self.global_hr_types.insert(flag_name, HrType::Int);
                }
                Item::Module(m) => {
                    let mut nested = namespace.to_vec();
                    nested.push(m.name.clone());
                    self.compile_global_constants_recursive(&m.items, &nested);
                }
                _ => {}
            }
        }
    }

    fn compile_all_function_bodies(&mut self, items: &[Item]) -> Result<(), Vec<HrError>> {
        self.compile_function_bodies_recursive(items, &[])
    }

    fn compile_function_bodies_recursive(
        &mut self,
        items: &[Item],
        namespace: &[String],
    ) -> Result<(), Vec<HrError>> {
        for item in items {
            match item {
                Item::Function(f) => {
                    let mangled = if namespace.is_empty() {
                        f.name.clone()
                    } else {
                        format!("hr_{}_{}", namespace.join("_"), f.name)
                    };
                    self.current_namespace = namespace.to_vec();
                    stmt::compile_function_body_with_name(self, f, &mangled)?;
                    self.current_namespace.clear();
                }
                Item::Module(m) => {
                    let mut nested = namespace.to_vec();
                    nested.push(m.name.clone());
                    self.compile_function_bodies_recursive(&m.items, &nested)?;
                }
                Item::Impl(impl_block) => {
                    let (resolved_target, type_name) =
                        self.resolve_gcc_impl_target_type(&impl_block.target_type, namespace);
                    for method in &impl_block.methods {
                        let mangled = format!("{type_name}_{}", method.name);
                        self.function_display_names
                            .insert(mangled.clone(), method.name.clone());
                        let resolved =
                            crate::middle::resolve_self_type_in_method(method, &resolved_target);
                        self.current_namespace = namespace.to_vec();
                        stmt::compile_function_body_with_name(self, &resolved, &mangled)?;
                        self.current_namespace.clear();
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn compile_main_wrapper(&mut self, items: &[Item]) -> Result<(), Vec<HrError>> {
        let has_main = self.functions.contains_key("main");
        let has_top = crate::middle::program_has_exec_top_level_stmts(items);
        if !has_main && !has_top && !self.standalone_exe {
            return Ok(());
        }

        let hr_main_c = self.c_str("__hr_main");
        let hr_main_kind = if self.standalone_exe {
            GccJitFunctionKind::Internal
        } else {
            GccJitFunctionKind::Exported
        };
        let hr_main = unsafe {
            (self.lib.gcc_jit_context_new_function)(
                self.ctxt,
                std::ptr::null_mut(),
                hr_main_kind,
                self.i64_ty,
                hr_main_c.as_ptr(),
                0,
                std::ptr::null_mut(),
                0,
            )
        };
        self.functions.insert("__hr_main".to_string(), hr_main);
        self.function_return_types
            .insert("__hr_main".to_string(), HrType::Int);

        let entry_bb = self.new_block(hr_main, "entry");
        self.current_fn = Some(hr_main);
        self.current_fn_ret_ty = Some((self.i64_ty, GccValKind::Int, HrType::Int));
        self.position_at(entry_bb);
        self.locals.clear();
        self.local_types.clear();
        self.local_hr_types.clear();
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

        let last_val = self.compile_top_level_stmts(items, hr_main)?;
        if !self.block_terminated {
            if has_main && !has_top {
                let main_param_count = self.function_param_types.get("main").map_or(0, Vec::len);
                if main_param_count > 0 {
                    return Err(vec![HrError::new(
                        crate::error::ErrorKind::Io,
                        format!(
                            "'main' declares {main_param_count} parameter(s) and cannot be invoked implicitly as a program entrypoint"
                        ),
                        None,
                    )]);
                }
                let main_ret_hr = HrType::or_void(self.function_return_types.get("main").cloned());
                let ret_i64 = if self.void_return_functions.contains("main") {
                    self.emit_void_call("main", &[])?;
                    self.const_i64(0)
                } else {
                    let call_rval = self.emit_call("main", &[])?;
                    let (rty, rkind) = self.hr_type_to_gcc(&main_ret_hr);
                    match rkind {
                        GccValKind::Int | GccValKind::Bool => {
                            self.coerce_to_i64(crate::gcc::GccVal {
                                rval: call_rval,
                                ty: rty,
                                kind: rkind,
                            })
                        }
                        _ => self.const_i64(0),
                    }
                };
                self.emit_return(ret_i64);
            } else {
                let ret_rval = match last_val {
                    Some(v) if matches!(v.kind, GccValKind::Int | GccValKind::Bool) => {
                        self.coerce_to_i64(v)
                    }
                    _ => self.const_i64(0),
                };
                self.emit_return(ret_rval);
            }
        }

        if self.standalone_exe || (!has_main && !self.is_jit) {
            let main_c = self.c_str("main");
            let c_main = unsafe {
                (self.lib.gcc_jit_context_new_function)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    GccJitFunctionKind::Exported,
                    self.i32_ty,
                    main_c.as_ptr(),
                    0,
                    std::ptr::null_mut(),
                    0,
                )
            };
            let bb = self.new_block(c_main, "entry");
            self.current_fn = Some(c_main);
            self.position_at(bb);
            if self.functions.contains_key("hr_runtime_init") {
                self.emit_void_call("hr_runtime_init", &[])?;
            }
            let ret64 = self.emit_call("__hr_main", &[])?;
            if self.functions.contains_key("hr_runtime_cleanup") {
                self.emit_void_call("hr_runtime_cleanup", &[])?;
            }
            let ret32 = unsafe {
                (self.lib.gcc_jit_context_new_cast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    ret64,
                    self.i32_ty,
                )
            };
            self.emit_return(ret32);
        }

        Ok(())
    }

    fn compile_top_level_stmts(
        &mut self,
        items: &[Item],
        func: *mut crate::gcc::ffi::GccJitFunction,
    ) -> Result<Option<crate::gcc::GccVal>, Vec<HrError>> {
        let mut last = None;
        for item in items {
            if self.block_terminated {
                break;
            }
            match item {
                Item::Stmt(s) if !matches!(s, Stmt::ConstDecl { .. }) => {
                    last = Some(stmt::compile_stmt(self, s, func)?);
                }
                Item::Module(m) => {
                    self.current_namespace.push(m.name.clone());
                    if let Some(v) = self.compile_top_level_stmts(&m.items, func)? {
                        last = Some(v);
                    }
                    self.current_namespace.pop();
                }
                _ => {}
            }
        }
        Ok(last)
    }

    pub(crate) fn write_output(&self, kind: GccJitOutputKind, output_path: &str) -> HrResult<()> {
        let c_path = self.c_str(output_path);
        unsafe {
            (self.lib.gcc_jit_context_compile_to_file)(self.ctxt, kind, c_path.as_ptr());
        }
        self.check_context_error()
    }
}

// ── Public Compilation Entrypoints ───────────────────────────────

/// Compiles an HR-Lang [`Program`] to an object file (`.o`) via GCC (`libgccjit`).
pub fn compile_to_object(
    program: &Program,
    output_path: &str,
    opt_level: GccOptLevel,
    target: GccTargetArch,
    search_path: Option<PathBuf>,
) -> HrResult<()> {
    let mut cg = GccCodegen::new(opt_level, target, false)?;
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    cg.compile_program(program)?;
    cg.write_output(GccJitOutputKind::ObjectFile, output_path)
}

/// Compiles an HR-Lang [`Program`] to GNU assembly (`.s`) via GCC (`libgccjit`).
pub fn compile_to_asm(
    program: &Program,
    output_path: &str,
    opt_level: GccOptLevel,
    target: GccTargetArch,
    search_path: Option<PathBuf>,
) -> HrResult<()> {
    let mut cg = GccCodegen::new(opt_level, target, false)?;
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    cg.compile_program(program)?;
    cg.write_output(GccJitOutputKind::Assembler, output_path)
}

/// Dumps a GIMPLE/C-like representation of the compiled HR-Lang program via `libgccjit`.
pub fn dump_gimple_to_file(
    program: &Program,
    output_path: &str,
    opt_level: GccOptLevel,
    target: GccTargetArch,
    search_path: Option<PathBuf>,
) -> HrResult<()> {
    let mut cg = GccCodegen::new(opt_level, target, false)?;
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    cg.compile_program(program)?;
    let c_path = cg.c_str(output_path);
    unsafe {
        (cg.lib.gcc_jit_context_dump_to_file)(cg.ctxt, c_path.as_ptr(), 0);
    }
    cg.check_context_error()
}

/// Builds a 2-field C struct type in `ctxt`, returning `(struct_ty, field_0, field_1)`.
pub(super) fn make_two_field_struct(
    lib: &'static super::ffi::LibGccJit,
    ctxt: *mut super::ffi::GccJitContext,
    struct_name: &str,
    f0_name: &str,
    f0_ty: *mut super::ffi::GccJitType,
    f1_name: &str,
    f1_ty: *mut super::ffi::GccJitType,
) -> (
    *mut super::ffi::GccJitType,
    *mut super::ffi::GccJitField,
    *mut super::ffi::GccJitField,
) {
    let sname_c = std::ffi::CString::new(struct_name).expect("valid struct C name");
    let f0_c = std::ffi::CString::new(f0_name).expect("valid field C name");
    let f1_c = std::ffi::CString::new(f1_name).expect("valid field C name");
    unsafe {
        let f0 = (lib.gcc_jit_context_new_field)(ctxt, std::ptr::null_mut(), f0_ty, f0_c.as_ptr());
        let f1 = (lib.gcc_jit_context_new_field)(ctxt, std::ptr::null_mut(), f1_ty, f1_c.as_ptr());
        let mut fields = [f0, f1];
        let st = (lib.gcc_jit_context_new_struct_type)(
            ctxt,
            std::ptr::null_mut(),
            sname_c.as_ptr(),
            2,
            fields.as_mut_ptr(),
        );
        ((lib.gcc_jit_struct_as_type)(st), f0, f1)
    }
}

#[cfg(target_os = "linux")]
fn is_executable_file(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
}

/// Fast zero-subprocess lookup for `ld.lld` on `PATH` or inside LLVM's `bin/` directory.
/// GNU GCC only accepts `-fuse-ld=lld` (never `-fuse-ld=lld-21`), so versioned `lld`
/// installations are selected via `-B<dir>` + `-fuse-ld=lld`.
#[cfg(target_os = "linux")]
pub(crate) fn linux_lld_linker_flags() -> &'static [String] {
    static LLD_FLAGS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    LLD_FLAGS.get_or_init(|| {
        if let Some(path_os) = std::env::var_os("PATH") {
            if std::env::split_paths(&path_os).any(|dir| is_executable_file(&dir.join("ld.lld"))) {
                return vec!["-fuse-ld=lld".to_string()];
            }
        }
        let mut fallback_dirs: Vec<PathBuf> = Vec::new();
        for env_key in ["LLVM_SYS_211_PREFIX", "LLVM_SYS_180_PREFIX"] {
            match std::env::var(env_key) {
                Ok(prefix) if !prefix.trim().is_empty() => {
                    fallback_dirs.push(PathBuf::from(prefix.trim()).join("bin"));
                }
                Ok(_) | Err(std::env::VarError::NotPresent) => {}
                Err(std::env::VarError::NotUnicode(raw)) => {
                    eprintln!("[hr-gcc] warning: {env_key} is not valid UTF-8: {raw:?}");
                }
            }
        }
        fallback_dirs.push(PathBuf::from("/usr/lib/llvm-21/bin"));
        fallback_dirs.push(PathBuf::from("/usr/lib/llvm-18/bin"));
        for dir in fallback_dirs {
            if is_executable_file(&dir.join("ld.lld")) {
                return vec![format!("-B{}", dir.display()), "-fuse-ld=lld".to_string()];
            }
        }
        Vec::new()
    })
}

/// Compiles an HR-Lang [`Program`] to a native host executable via GCC (`libgccjit` + `gcc`).
pub fn compile(program: &Program, output_path: &str, opt_level: GccOptLevel) -> HrResult<()> {
    compile_with_search_path(program, output_path, opt_level, None)
}

/// Compiles an HR-Lang [`Program`] to a native host executable via GCC with an optional search path.
pub fn compile_with_search_path(
    program: &Program,
    output_path: &str,
    opt_level: GccOptLevel,
    search_path: Option<PathBuf>,
) -> HrResult<()> {
    compile_with_target_cpu(program, output_path, opt_level, search_path, None)
}

/// Compiles an HR-Lang [`Program`] to a native host executable via GCC with an optional `--target-cpu`.
pub fn compile_with_target_cpu(
    program: &Program,
    output_path: &str,
    opt_level: GccOptLevel,
    search_path: Option<PathBuf>,
    target_cpu: Option<&str>,
) -> HrResult<()> {
    let obj_path = format!("{output_path}.gcc.o");
    {
        let mut cg = GccCodegen::new_with_cpu(opt_level, GccTargetArch::Native, false, target_cpu)?;
        cg.whole_program = true;
        cg.standalone_exe = true;
        if let Some(sp) = search_path {
            cg.set_module_search_path(sp);
        }
        cg.compile_program(program)?;
        cg.write_output(GccJitOutputKind::ObjectFile, &obj_path)?;
    }

    link_gcc_object(&obj_path, output_path)
}

pub(crate) fn find_runtime_lib() -> Option<String> {
    super::standalone_runtime::discover_or_build_runtime_archive()
}

/// JIT-compiles and runs an HR-Lang [`Program`] in-memory using `libgccjit` at `-O3`.
pub fn jit_run(program: &Program, search_path: Option<PathBuf>) -> HrResult<i64> {
    let mut cg = GccCodegen::new(GccOptLevel::O3, GccTargetArch::Native, true)?;
    cg.whole_program = true;
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    cg.compile_program(program)?;

    let result = unsafe { (cg.lib.gcc_jit_context_compile)(cg.ctxt) };
    cg.check_context_error()?;
    if result.is_null() {
        return Err(gcc_errors(
            "gcc_jit_context_compile returned NULL".to_string(),
        ));
    }

    let fn_name = cg.c_str("__hr_main");
    let code_ptr = unsafe { (cg.lib.gcc_jit_result_get_code)(result, fn_name.as_ptr()) };
    if code_ptr.is_null() {
        unsafe { (cg.lib.gcc_jit_result_release)(result) };
        return Err(gcc_errors(
            "Could not find '__hr_main' in compiled libgccjit result".to_string(),
        ));
    }

    let hr_main: unsafe extern "C-unwind" fn() -> i64 = unsafe { std::mem::transmute(code_ptr) };
    hr_runtime::hr_slob_reset();
    let ret = unsafe { hr_main() };
    unsafe { (cg.lib.gcc_jit_result_release)(result) };
    Ok(ret)
}

/// JIT-compiles a [`Program`] via `libgccjit` and invokes `func_name` with up to 4 `i64` arguments.
pub fn jit_call(program: &Program, func_name: &str, args: &[i64]) -> HrResult<i64> {
    let mut cg = GccCodegen::new(GccOptLevel::O2, GccTargetArch::Native, true)?;
    cg.compile_program(program)?;

    let result = unsafe { (cg.lib.gcc_jit_context_compile)(cg.ctxt) };
    cg.check_context_error()?;
    if result.is_null() {
        return Err(gcc_errors(
            "gcc_jit_context_compile returned NULL".to_string(),
        ));
    }

    let c_name = cg.c_str(func_name);
    let code_ptr = unsafe { (cg.lib.gcc_jit_result_get_code)(result, c_name.as_ptr()) };
    if code_ptr.is_null() {
        unsafe { (cg.lib.gcc_jit_result_release)(result) };
        return Err(gcc_errors(format!(
            "Function '{func_name}' not found in libgccjit result"
        )));
    }

    hr_runtime::hr_slob_reset();
    let ret = unsafe {
        match args.len() {
            0 => {
                let f: unsafe extern "C" fn() -> i64 = std::mem::transmute(code_ptr);
                f()
            }
            1 => {
                let f: unsafe extern "C" fn(i64) -> i64 = std::mem::transmute(code_ptr);
                f(args[0])
            }
            2 => {
                let f: unsafe extern "C" fn(i64, i64) -> i64 = std::mem::transmute(code_ptr);
                f(args[0], args[1])
            }
            3 => {
                let f: unsafe extern "C" fn(i64, i64, i64) -> i64 = std::mem::transmute(code_ptr);
                f(args[0], args[1], args[2])
            }
            4 => {
                let f: unsafe extern "C" fn(i64, i64, i64, i64) -> i64 =
                    std::mem::transmute(code_ptr);
                f(args[0], args[1], args[2], args[3])
            }
            _ => {
                (cg.lib.gcc_jit_result_release)(result);
                return Err(gcc_errors(
                    "jit_call supports up to 4 i64 arguments".to_string(),
                ));
            }
        }
    };

    unsafe { (cg.lib.gcc_jit_result_release)(result) };
    Ok(ret)
}

/// Compiles an owned HR-Lang [`Program`] to an object file (`.o`) with explicit prep options.
pub fn compile_to_object_owned_with_options(
    program: Program,
    output_path: &str,
    opt_level: GccOptLevel,
    target: GccTargetArch,
    search_path: Option<PathBuf>,
    prepare_options: crate::middle::PrepareOptions,
) -> HrResult<()> {
    let mut cg = GccCodegen::new(opt_level, target, false)?;
    cg.set_prepare_options(prepare_options);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    cg.compile_program_owned(program)?;
    cg.write_output(GccJitOutputKind::ObjectFile, output_path)
}

/// Compiles an owned HR-Lang [`Program`] to GNU assembly (`.s`) with explicit prep options.
pub fn compile_to_asm_owned_with_options(
    program: Program,
    output_path: &str,
    opt_level: GccOptLevel,
    target: GccTargetArch,
    search_path: Option<PathBuf>,
    prepare_options: crate::middle::PrepareOptions,
) -> HrResult<()> {
    let mut cg = GccCodegen::new(opt_level, target, false)?;
    cg.set_prepare_options(prepare_options);
    if let Some(sp) = search_path {
        cg.set_module_search_path(sp);
    }
    cg.compile_program_owned(program)?;
    cg.write_output(GccJitOutputKind::Assembler, output_path)
}

/// Compiles an owned HR-Lang [`Program`] to a native host executable via GCC with explicit prep options.
pub fn compile_owned_with_options(
    program: Program,
    output_path: &str,
    opt_level: GccOptLevel,
    search_path: Option<PathBuf>,
    target_cpu: Option<&str>,
    prepare_options: crate::middle::PrepareOptions,
) -> HrResult<()> {
    let obj_path = format!("{output_path}.gcc.o");
    {
        let mut cg = GccCodegen::new_with_cpu(opt_level, GccTargetArch::Native, false, target_cpu)?;
        cg.whole_program = true;
        cg.standalone_exe = true;
        cg.set_prepare_options(prepare_options);
        if let Some(sp) = search_path {
            cg.set_module_search_path(sp);
        }
        cg.compile_program_owned(program)?;
        cg.write_output(GccJitOutputKind::ObjectFile, &obj_path)?;
    }
    link_gcc_object(&obj_path, output_path)
}

fn link_gcc_object(obj_path: &str, output_path: &str) -> HrResult<()> {
    let mut link_args = vec![
        obj_path.to_string(),
        "-o".to_string(),
        output_path.to_string(),
    ];
    #[cfg(target_os = "linux")]
    {
        link_args.extend(linux_lld_linker_flags().iter().cloned());
        link_args.push("-Wl,--gc-sections".to_string());
        link_args.push("-Wl,--strip-debug".to_string());
    }
    #[cfg(target_os = "macos")]
    {
        link_args.push("-Wl,-dead_strip".to_string());
        link_args.push("-Wl,-S".to_string());
    }
    if let Some(rt_lib) = find_runtime_lib() {
        link_args.push(rt_lib);
        link_args.push("-ldl".to_string());
    }
    link_args.push("-lpthread".to_string());
    link_args.push("-lm".to_string());

    let status = std::process::Command::new("gcc")
        .args(&link_args)
        .status()
        .map_err(|e| gcc_errors(format!("GCC linker invocation failed: {e}")))?;
    if let Err(rm_err) = std::fs::remove_file(obj_path) {
        if rm_err.kind() != std::io::ErrorKind::NotFound {
            eprintln!("[hr-gcc] warning: failed to remove '{obj_path}': {rm_err}");
        }
    }
    if !status.success() {
        return Err(gcc_errors("GCC linking failed".to_string()));
    }
    Ok(())
}
