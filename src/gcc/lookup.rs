//! O(1) per-namespace function, global-variable, enum-variant, and struct lookup helpers
//! for the GCC (`libgccjit`) codegen backend.

use crate::{
    ast::types::HrType,
    error::HrError,
    gcc::{
        ffi::{GccJitField, GccJitFunction, GccJitRValue, GccJitType},
        GccCodegen, GccValKind,
    },
};

impl GccCodegen {
    pub(crate) fn is_enum(&self, name: &str) -> bool {
        if self.enums.contains_key(name) || self.enum_by_short.contains_key(name) {
            return true;
        }
        if name.contains("::") {
            let mangled = format!("hr_{}", name.replace("::", "_"));
            if self.enums.contains_key(&mangled) {
                return true;
            }
            if let Some(tail) = name.rsplit("::").next() {
                return self.enum_by_short.contains_key(tail);
            }
        }
        false
    }

    pub(crate) fn resolve_var_name(&self, name: &str) -> String {
        if self.locals.contains_key(name) {
            return name.to_string();
        }
        if !self.locals.is_empty() {
            if let Some(mangled) = self
                .lookup_cache
                .mangled_in_namespace(&self.current_namespace, name)
            {
                if self.locals.contains_key(&mangled) {
                    return mangled;
                }
            }
        }
        match self.lookup_cache.resolve_global_var(
            name,
            &self.current_namespace,
            &self.module_imports,
            false,
            |cand| {
                self.globals.contains_key(cand)
                    || self.global_const_ints.contains_key(cand)
                    || self.global_const_strs.contains_key(cand)
            },
        ) {
            Some(resolved) => resolved,
            None => name.to_string(),
        }
    }

    pub(crate) fn resolve_function_name(
        &self,
        name: &str,
        current_mod: &[String],
    ) -> Option<String> {
        self.lookup_cache
            .resolve_function(name, current_mod, &self.module_imports, |cand| {
                self.functions.contains_key(cand)
            })
    }

    pub(crate) fn resolve_path_call(&self, segments: &[String]) -> Option<String> {
        crate::middle::resolve_path_call_with(
            segments,
            &self.current_namespace,
            &self.module_imports,
            |ty| self.impl_methods.contains_key(ty),
            |fn_name| self.functions.contains_key(fn_name),
        )
    }

    pub(crate) fn resolve_path_alias(&self, segments: &[String]) -> Option<String> {
        crate::middle::resolve_path_alias_with(
            segments,
            &self.current_namespace,
            &self.module_imports,
        )
    }

    pub(crate) fn lookup_struct_name(&self, name: &str) -> Option<String> {
        if self.struct_types.contains_key(name) {
            return Some(name.to_string());
        }
        if !self.current_namespace.is_empty() && !name.contains("::") {
            if let Some(q) = self
                .lookup_cache
                .mangled_in_namespace(&self.current_namespace, name)
            {
                if self.struct_types.contains_key(&q) {
                    return Some(q);
                }
            }
        }
        if name.contains("::") {
            let segs: Vec<String> = name.split("::").map(ToString::to_string).collect();
            if let Some(aliased) = self.resolve_path_alias(&segs) {
                let mangled = format!("hr_{}", aliased.replace("::", "_"));
                if self.struct_types.contains_key(&mangled) {
                    return Some(mangled);
                }
            }
            let mangled = format!("hr_{}", name.replace("::", "_"));
            if self.struct_types.contains_key(&mangled) {
                return Some(mangled);
            }
        }
        let short = match name.rsplit("::").next() {
            Some(s) => s,
            None => name,
        };
        let suffix = format!("_{short}");
        self.struct_types
            .keys()
            .find(|k| k.ends_with(&suffix))
            .cloned()
    }

    pub(crate) fn lookup_struct_field(
        &self,
        struct_name: &str,
        field_name: &str,
    ) -> Option<(*mut GccJitField, *mut GccJitType, GccValKind)> {
        let q = self.lookup_struct_name(struct_name)?;
        self.struct_fields.get(&q)?.get(field_name).cloned()
    }

    pub(crate) fn find_variant(&self, segments: &[String]) -> Option<(String, usize, Vec<HrType>)> {
        if segments.len() == 1 {
            return self.variant_by_short.get(&segments[0]).map(|entry| {
                (
                    entry.enum_name.clone(),
                    entry.tag_index,
                    entry.fields.clone(),
                )
            });
        }
        if segments.len() >= 2 {
            let ename = &segments[segments.len() - 2];
            let vname = &segments[segments.len() - 1];
            let mangled_key = format!("hr_{}", segments[..segments.len() - 1].join("_"));
            let found = self
                .enums
                .get(&mangled_key)
                .or_else(|| self.enums.get(ename))
                .or_else(|| {
                    self.enum_by_short
                        .get(ename)
                        .and_then(|q| self.enums.get(q))
                });
            if let Some(edecl) = found {
                for (idx, var) in edecl.variants.iter().enumerate() {
                    if &var.name == vname {
                        return Some((edecl.name.clone(), idx, var.fields.clone()));
                    }
                }
            }
        }
        None
    }

    pub(crate) fn infer_ident_hr_type(&self, name: &str) -> Option<HrType> {
        if !self.locals.contains_key(name) {
            if let Some(entry) = self.variant_by_short.get(name) {
                return Some(HrType::Named(entry.enum_name.clone()));
            }
        }
        let resolved = self.resolve_var_name(name);
        if let Some(ty) = self
            .local_hr_types
            .get(&resolved)
            .or_else(|| self.global_hr_types.get(&resolved))
        {
            return Some(ty.clone());
        }
        let resolved_fn = self
            .resolve_function_name(name, &self.current_namespace)
            .unwrap_or_else(|| name.to_string());
        if self.functions.contains_key(&resolved_fn) {
            let ps: Vec<HrType> =
                self.function_param_types
                    .get(&resolved_fn)
                    .map_or_else(Vec::new, |pts| {
                        pts.iter()
                            .map(|(_, kind)| match kind {
                                GccValKind::Float => HrType::Float,
                                GccValKind::Bool => HrType::Bool,
                                GccValKind::Str => HrType::Str,
                                GccValKind::Struct(s) => HrType::Named(s.clone()),
                                _ => HrType::Int,
                            })
                            .collect()
                    });
            let ret = HrType::or_void(self.function_return_types.get(&resolved_fn).cloned());
            return Some(HrType::Function(ps, Box::new(ret)));
        }
        None
    }

    pub(crate) fn function_get_address(
        &self,
        func: *mut GccJitFunction,
    ) -> Result<*mut GccJitRValue, Vec<HrError>> {
        if let Some(get_addr) = self.lib.gcc_jit_function_get_address {
            Ok(unsafe { get_addr(func, std::ptr::null_mut()) })
        } else {
            Err(vec![HrError::new(
                crate::error::ErrorKind::Io,
                "gcc_jit_function_get_address not supported by this libgccjit version",
                None,
            )])
        }
    }
}
