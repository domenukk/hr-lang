//! Generic struct, enum, `lock_in` (`ImplBlock`), method, and function template instantiation.

use rustc_hash::FxHashMap as HashMap;

use super::{
    infer::infer_body_return_type,
    substitute::{
        mangle_generic_name, substitute_ast_types, substitute_function_decl, substitute_type,
        unify_types_with_origins,
    },
    MonomorphismEngine,
};
use crate::ast::{types::HrType, FunctionDecl, ImplBlock, Item};

impl MonomorphismEngine {
    /// Recursively rewrites concrete `HrType::Generic(base, args)` annotations into
    /// instantiated `HrType::Named(mangled)` types, instantiating nested generic types first.
    pub(crate) fn rewrite_concrete_type(&mut self, ty: &HrType) -> HrType {
        match ty {
            HrType::Generic(base, args) => {
                let rewritten_args: Vec<HrType> =
                    args.iter().map(|a| self.rewrite_concrete_type(a)).collect();
                if self.table.generic_structs.contains_key(base) {
                    let mangled = self.instantiate_struct(base, &rewritten_args);
                    HrType::Named(mangled)
                } else if self.table.generic_enums.contains_key(base) {
                    let mangled = self.instantiate_enum(base, &rewritten_args);
                    HrType::Named(mangled)
                } else {
                    HrType::Generic(base.clone(), rewritten_args)
                }
            }
            HrType::Array(inner) => HrType::Array(Box::new(self.rewrite_concrete_type(inner))),
            HrType::Tuple(elems) => HrType::Tuple(
                elems
                    .iter()
                    .map(|e| self.rewrite_concrete_type(e))
                    .collect(),
            ),
            HrType::HashMap(k, v) => HrType::HashMap(
                Box::new(self.rewrite_concrete_type(k)),
                Box::new(self.rewrite_concrete_type(v)),
            ),
            HrType::Option(inner) => HrType::Option(Box::new(self.rewrite_concrete_type(inner))),
            HrType::Result(ok, err) => HrType::Result(
                Box::new(self.rewrite_concrete_type(ok)),
                Box::new(self.rewrite_concrete_type(err)),
            ),
            HrType::Ref(inner, lt) => {
                HrType::Ref(Box::new(self.rewrite_concrete_type(inner)), lt.clone())
            }
            HrType::RefMut(inner, lt) => {
                HrType::RefMut(Box::new(self.rewrite_concrete_type(inner)), lt.clone())
            }
            HrType::Function(params, ret) => HrType::Function(
                params
                    .iter()
                    .map(|p| self.rewrite_concrete_type(p))
                    .collect(),
                Box::new(self.rewrite_concrete_type(ret)),
            ),
            other => other.clone(),
        }
    }

    pub(crate) fn instantiate_struct(&mut self, base: &str, concrete_args: &[HrType]) -> String {
        let rewritten_args: Vec<HrType> = concrete_args
            .iter()
            .map(|a| self.rewrite_concrete_type(a))
            .collect();
        let mangled = mangle_generic_name(base, &rewritten_args);
        let key = format!("struct:{mangled}");
        if self.table.processed.contains(&key) {
            return mangled;
        }
        let Some(tmpl) = self.table.generic_structs.get(base).cloned() else {
            return mangled;
        };
        self.table.processed.insert(key);
        self.table
            .concrete_origins
            .insert(mangled.clone(), (base.to_string(), rewritten_args.clone()));

        let mut subst = HashMap::default();
        for (tp, ca) in tmpl.type_params.iter().zip(rewritten_args.iter()) {
            subst.insert(tp.clone(), ca.clone());
        }
        for tp in &tmpl.type_params {
            subst.entry(tp.clone()).or_insert(HrType::Int);
        }

        if let Item::Struct(mut spec_s) = substitute_ast_types(&Item::Struct(tmpl.clone()), &subst)
        {
            spec_s.name = mangled.clone();
            for field in &mut spec_s.fields {
                field.ty = self.rewrite_concrete_type(&field.ty);
            }
            self.table
                .instantiated_structs
                .insert(mangled.clone(), spec_s);
        }

        self.instantiate_matching_impls(base, &rewritten_args, &tmpl.type_params, &mangled);
        mangled
    }

    pub(crate) fn instantiate_enum(&mut self, base: &str, concrete_args: &[HrType]) -> String {
        let rewritten_args: Vec<HrType> = concrete_args
            .iter()
            .map(|a| self.rewrite_concrete_type(a))
            .collect();
        let mangled = mangle_generic_name(base, &rewritten_args);
        let key = format!("enum:{mangled}");
        if self.table.processed.contains(&key) {
            return mangled;
        }
        let Some(tmpl) = self.table.generic_enums.get(base).cloned() else {
            return mangled;
        };
        self.table.processed.insert(key);
        self.table
            .concrete_origins
            .insert(mangled.clone(), (base.to_string(), rewritten_args.clone()));

        let mut subst = HashMap::default();
        for (tp, ca) in tmpl.type_params.iter().zip(rewritten_args.iter()) {
            subst.insert(tp.clone(), ca.clone());
        }
        for tp in &tmpl.type_params {
            subst.entry(tp.clone()).or_insert(HrType::Int);
        }

        if let Item::Enum(mut spec_e) = substitute_ast_types(&Item::Enum(tmpl.clone()), &subst) {
            spec_e.name = mangled.clone();
            for variant in &mut spec_e.variants {
                variant.fields = variant
                    .fields
                    .iter()
                    .map(|ft| self.rewrite_concrete_type(ft))
                    .collect();
            }
            self.table
                .instantiated_enums
                .insert(mangled.clone(), spec_e);
        }

        self.instantiate_matching_impls(base, &rewritten_args, &tmpl.type_params, &mangled);
        mangled
    }

    fn instantiate_matching_impls(
        &mut self,
        base: &str,
        concrete_args: &[HrType],
        owner_type_params: &[String],
        mangled_target: &str,
    ) {
        let generic_impls = self.table.generic_impls.clone();
        for imp in &generic_impls {
            let Some(mut subst) =
                self.match_impl_to_instantiation(imp, base, concrete_args, owner_type_params)
            else {
                continue;
            };
            subst.insert(
                "Self".to_string(),
                HrType::Named(mangled_target.to_string()),
            );

            let mut ready_methods = Vec::new();
            for m in &imp.methods {
                let mut sub_m = substitute_function_decl(m, &subst, true);
                if !sub_m.type_params.is_empty() {
                    self.table
                        .generic_impl_methods
                        .insert((mangled_target.to_string(), sub_m.name.clone()), sub_m);
                } else {
                    self.specialize_method_decl_body(mangled_target, &mut sub_m);
                    ready_methods.push(sub_m);
                }
            }

            if !ready_methods.is_empty() || imp.trait_name.is_some() {
                let entry = self
                    .table
                    .instantiated_impls
                    .entry(mangled_target.to_string())
                    .or_insert_with(|| ImplBlock {
                        type_params: Vec::new(),
                        trait_name: imp.trait_name.clone(),
                        trait_type_args: imp
                            .trait_type_args
                            .iter()
                            .map(|t| substitute_type(t, &subst))
                            .collect(),
                        where_clauses: Vec::new(),
                        target_type: HrType::Named(mangled_target.to_string()),
                        methods: Vec::new(),
                        span: imp.span,
                    });
                if entry.trait_name.is_none() && imp.trait_name.is_some() {
                    entry.trait_name = imp.trait_name.clone();
                }
                for rm in ready_methods {
                    if !entry.methods.iter().any(|em| em.name == rm.name) {
                        entry.methods.push(rm);
                    }
                }
            }
        }
    }

    fn match_impl_to_instantiation(
        &mut self,
        imp: &ImplBlock,
        base: &str,
        concrete_args: &[HrType],
        owner_type_params: &[String],
    ) -> Option<HashMap<String, HrType>> {
        match &imp.target_type {
            HrType::Generic(tname, targs)
                if tname == base && targs.len() == concrete_args.len() =>
            {
                let mut subst = HashMap::default();
                for (fa, ca) in targs.iter().zip(concrete_args.iter()) {
                    unify_types_with_origins(
                        fa,
                        ca,
                        &imp.type_params,
                        &self.table.concrete_origins,
                        &mut subst,
                    );
                }
                for tp in &imp.type_params {
                    subst.entry(tp.clone()).or_insert(HrType::Int);
                }
                for (fa, ca) in targs.iter().zip(concrete_args.iter()) {
                    let sub_fa = substitute_type(fa, &subst);
                    let rew_fa = self.rewrite_concrete_type(&sub_fa);
                    if &rew_fa != ca {
                        return None;
                    }
                }
                Some(subst)
            }
            HrType::Named(tname) if tname == base => {
                let mut subst = HashMap::default();
                for (tp, ca) in owner_type_params.iter().zip(concrete_args.iter()) {
                    subst.insert(tp.clone(), ca.clone());
                }
                Some(subst)
            }
            _ => None,
        }
    }

    pub(crate) fn specialize_method_decl_body(
        &mut self,
        concrete_target: &str,
        method: &mut FunctionDecl,
    ) {
        for p in &mut method.params {
            if p.name != "self" {
                p.ty = self.rewrite_concrete_type(&p.ty);
            }
            if let Some(def) = &mut p.default_value {
                let hint = p.ty.clone();
                self.specialize_expr_in_place(def, Some(&hint));
            }
        }
        if let Some(ret) = &mut method.return_type {
            *ret = self.rewrite_concrete_type(ret);
        }

        let prev_env = self.var_env.clone();
        self.var_env.insert(
            "self".to_string(),
            HrType::Named(concrete_target.to_string()),
        );
        self.var_env
            .insert("me".to_string(), HrType::Named(concrete_target.to_string()));
        for p in &method.params {
            if p.name != "self" {
                self.var_env.insert(p.name.clone(), p.ty.clone());
            }
        }

        let ret_hint = method.return_type.clone();
        for stmt in &mut method.body {
            self.specialize_stmt_in_place(stmt, ret_hint.as_ref());
        }

        if method.return_type.is_none() {
            if let Some(inferred_ret) = infer_body_return_type(self, &method.body) {
                let rewritten = self.rewrite_concrete_type(&inferred_ret);
                method.return_type = Some(rewritten);
            }
        }

        self.var_env = prev_env;
    }

    pub(crate) fn instantiate_impl_method(
        &mut self,
        concrete_target: &str,
        method_name: &str,
        method_type_args: &[HrType],
    ) -> Option<String> {
        let rewritten_args: Vec<HrType> = method_type_args
            .iter()
            .map(|a| self.rewrite_concrete_type(a))
            .collect();
        let mangled_method = mangle_generic_name(method_name, &rewritten_args);
        let key = format!("method:{concrete_target}::{mangled_method}");
        if self.table.processed.contains(&key) {
            return Some(mangled_method);
        }
        let tmpl = self
            .table
            .generic_impl_methods
            .get(&(concrete_target.to_string(), method_name.to_string()))
            .cloned()?;
        self.table.processed.insert(key);

        let mut subst = HashMap::default();
        subst.insert(
            "Self".to_string(),
            HrType::Named(concrete_target.to_string()),
        );
        for (tp, ca) in tmpl.type_params.iter().zip(rewritten_args.iter()) {
            subst.insert(tp.clone(), ca.clone());
        }
        for tp in &tmpl.type_params {
            subst.entry(tp.clone()).or_insert(HrType::Int);
        }

        let mut spec_m = substitute_function_decl(&tmpl, &subst, true);
        spec_m.type_params.clear();
        spec_m.name = mangled_method.clone();
        self.specialize_method_decl_body(concrete_target, &mut spec_m);

        if let Some(imp) = self.table.instantiated_impls.get_mut(concrete_target) {
            if !imp.methods.iter().any(|m| m.name == mangled_method) {
                imp.methods.push(spec_m);
            }
        } else {
            self.table
                .extra_concrete_methods
                .entry(concrete_target.to_string())
                .or_default()
                .push(spec_m);
        }
        Some(mangled_method)
    }

    pub(crate) fn instantiate_function(&mut self, base: &str, concrete_args: &[HrType]) -> String {
        let rewritten_args: Vec<HrType> = concrete_args
            .iter()
            .map(|a| self.rewrite_concrete_type(a))
            .collect();
        let mangled = mangle_generic_name(base, &rewritten_args);
        let key = format!("fn:{mangled}");
        if self.table.processed.contains(&key) {
            return mangled;
        }
        let Some(tmpl) = self.table.generic_functions.get(base).cloned() else {
            return mangled;
        };
        self.table.processed.insert(key);
        self.table.processed.insert(mangled.clone());

        let mut subst = HashMap::default();
        for (tp, ca) in tmpl.type_params.iter().zip(rewritten_args.iter()) {
            subst.insert(tp.clone(), ca.clone());
        }
        for tp in &tmpl.type_params {
            subst.entry(tp.clone()).or_insert(HrType::Int);
        }

        if let Item::Function(mut spec_f) = substitute_ast_types(&Item::Function(tmpl), &subst) {
            spec_f.name = mangled.clone();
            for p in &mut spec_f.params {
                p.ty = self.rewrite_concrete_type(&p.ty);
                if let Some(def) = &mut p.default_value {
                    let hint = p.ty.clone();
                    self.specialize_expr_in_place(def, Some(&hint));
                }
            }
            if let Some(ret) = &mut spec_f.return_type {
                *ret = self.rewrite_concrete_type(ret);
            }

            let prev_env = self.var_env.clone();
            for p in &spec_f.params {
                self.var_env.insert(p.name.clone(), p.ty.clone());
            }
            let ret_hint = spec_f.return_type.clone();
            for stmt in &mut spec_f.body {
                self.specialize_stmt_in_place(stmt, ret_hint.as_ref());
            }
            if spec_f.return_type.is_none() {
                if let Some(inferred_ret) = infer_body_return_type(self, &spec_f.body) {
                    spec_f.return_type = Some(self.rewrite_concrete_type(&inferred_ret));
                }
            }
            self.var_env = prev_env;

            self.table
                .instantiated_functions
                .insert(mangled.clone(), spec_f);
        }
        mangled
    }
}
