//! Shared `#![no_std]`-clean (`core` + `alloc`) qualified function, module, and `lock_in` method
//! signature registry used by both `consent` and `borrow_checker`.

mod collect;

use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

pub(crate) use collect::collect_program_decl_tables;

pub(crate) use super::type_resolution::TypeQueryCtx as SigLookupCtx;
use super::type_resolution::{
    extract_ref_mut_sink_pointee_with_extra, max_type_ref_depth_full, resolve_type_scoped,
    type_has_ref_or_generic_param_full, type_has_reference_full, type_may_yield_borrow_with_params,
    AliasMap, EnumMap, StructMap, TypeParamMap, TypeQueryCtx,
};
use crate::{
    ast::{types::HrType, Expr},
    rustc_hash::{FxHashMap, FxHashSet},
};

/// Signature metadata for a declared function, module function, extern decl, or `lock_in` method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FnSig {
    pub(crate) params: Vec<HrType>,
    pub(crate) ret: HrType,
    pub(crate) type_params: Vec<String>,
    pub(crate) is_trait_sig: bool,
    pub(crate) has_self: bool,
    pub(crate) is_public: bool,
}

impl FnSig {
    /// Returns the parameter slice aligned with `args` in a `MethodCall` (skipping `self` when present).
    #[inline]
    pub(crate) fn method_arg_params(&self) -> &[HrType] {
        if self.has_self {
            match self.params.get(1..) {
                Some(rest) => rest,
                None => &[],
            }
        } else {
            &self.params
        }
    }

    #[inline]
    pub(crate) fn ret_may_hold_ref(&self, ctx: SigLookupCtx<'_>) -> bool {
        type_may_yield_borrow_with_params(&self.ret, &self.type_params, self.is_trait_sig, ctx)
    }

    #[inline]
    pub(crate) fn ret_has_syntactic_ref(&self, ctx: SigLookupCtx<'_>) -> bool {
        type_has_reference_full(&self.ret, ctx)
    }

    /// Returns true if argument at `param_idx` (in `self.params`) can flow into `self.ret`
    /// according to explicit `@tenure` annotations. When `self.ret` declares explicit `@tenure`
    /// marker(s), only parameters carrying a matching `@tenure` can contribute to the return loan.
    pub(crate) fn param_flows_to_return(&self, param_idx: usize, ctx: SigLookupCtx<'_>) -> bool {
        let mut ret_tenures = Vec::new();
        super::type_resolution::collect_type_tenures_with_aliases(
            &self.ret,
            ctx.aliases,
            ctx.module_scope,
            &mut ret_tenures,
        );
        if ret_tenures.is_empty() {
            return true;
        }
        let Some(param_ty) = self.params.get(param_idx) else {
            return true;
        };
        let mut param_tenures = Vec::new();
        super::type_resolution::collect_type_tenures_with_aliases(
            param_ty,
            ctx.aliases,
            ctx.module_scope,
            &mut param_tenures,
        );
        param_tenures
            .iter()
            .any(|pt| ret_tenures.iter().any(|rt| rt.name == pt.name))
    }
}

/// Result of resolving an `Expr::Call` callee.
#[derive(Debug, Clone)]
pub(crate) enum ResolvedCall<'a> {
    Exact(&'a FnSig),
    Ambiguous(Vec<&'a FnSig>),
    Closure { params: Vec<HrType>, ret: HrType },
    Unknown,
}

impl<'a> ResolvedCall<'a> {
    pub(crate) fn inferred_return_type(&self, ctx: SigLookupCtx<'_>) -> Option<HrType> {
        match self {
            Self::Exact(s) => Some(s.ret.clone()),
            Self::Ambiguous(sigs) => sigs
                .iter()
                .find(|s| s.ret_may_hold_ref(ctx))
                .or_else(|| sigs.first())
                .map(|s| s.ret.clone()),
            Self::Closure { ret, .. } => Some(ret.clone()),
            Self::Unknown => None,
        }
    }

    pub(crate) fn is_known_non_ref(&self, ctx: SigLookupCtx<'_>) -> bool {
        match self {
            Self::Exact(s) => !s.ret_may_hold_ref(ctx),
            Self::Ambiguous(sigs) => {
                !sigs.is_empty() && sigs.iter().all(|s| !s.ret_may_hold_ref(ctx))
            }
            Self::Closure { ret, .. } => {
                !matches!(ret, HrType::Void)
                    && !matches!(ret, HrType::Named(n) if n == "Unknown")
                    && !type_has_ref_or_generic_param_full(ret, ctx)
            }
            Self::Unknown => false,
        }
    }

    pub(crate) fn may_return_ref(&self, ctx: SigLookupCtx<'_>, fallback_if_unknown: bool) -> bool {
        match self {
            Self::Exact(s) => s.ret_may_hold_ref(ctx),
            Self::Ambiguous(sigs) => sigs.iter().any(|s| s.ret_may_hold_ref(ctx)),
            Self::Closure { ret, .. } => {
                if matches!(ret, HrType::Void) || matches!(ret, HrType::Named(n) if n == "Unknown")
                {
                    fallback_if_unknown
                } else {
                    type_has_ref_or_generic_param_full(ret, ctx)
                }
            }
            Self::Unknown => fallback_if_unknown,
        }
    }

    pub(crate) fn exact_params(&self) -> Option<&[HrType]> {
        match self {
            Self::Exact(s) => Some(&s.params),
            Self::Closure { params, .. } => Some(params),
            Self::Ambiguous(sigs) if sigs.len() == 1 => Some(&sigs[0].params),
            _ => None,
        }
    }

    pub(crate) fn arg_flows_to_return(&self, arg_idx: usize, ctx: SigLookupCtx<'_>) -> bool {
        match self {
            Self::Exact(s) => s.param_flows_to_return(arg_idx, ctx),
            Self::Ambiguous(sigs) => sigs.iter().any(|s| s.param_flows_to_return(arg_idx, ctx)),
            Self::Closure { .. } | Self::Unknown => true,
        }
    }

    pub(crate) fn param_sink_pointee(
        &self,
        arg_idx: usize,
        ctx: SigLookupCtx<'_>,
    ) -> Option<HrType> {
        match self {
            Self::Exact(s) => s.params.get(arg_idx).and_then(|pt| {
                extract_ref_mut_sink_pointee_with_extra(pt, &s.type_params, ctx, true)
            }),
            Self::Closure { params, .. } => params
                .get(arg_idx)
                .and_then(|pt| extract_ref_mut_sink_pointee_with_extra(pt, &[], ctx, true)),
            Self::Ambiguous(sigs) => collect_min_depth_sink_pointee(
                sigs.iter().filter_map(|s| {
                    s.params
                        .get(arg_idx)
                        .map(|pt| (pt, s.type_params.as_slice()))
                }),
                ctx,
            ),
            Self::Unknown => None,
        }
    }
}

/// Result of resolving an `Expr::MethodCall`.
#[derive(Debug, Clone)]
pub(crate) enum ResolvedMethod<'a> {
    /// Module-qualified function call parsed as `MethodCall` (e.g. `sub's pick &loc //`).
    /// `receiver` is a module path (not `self`), and `args` align with `sig.params[0..]`.
    ModuleFn(&'a FnSig),
    /// Concrete `Type::method` impl signature.
    ExactMethod(&'a FnSig),
    /// Multiple candidate impl overloads (unknown receiver or colliding type impls).
    AmbiguousMethods(Vec<&'a FnSig>),
    /// Built-in container/primitive method with known inferred return type.
    Builtin(HrType),
    /// Unknown method.
    Unknown,
}

impl<'a> ResolvedMethod<'a> {
    #[inline]
    pub(crate) fn is_module_fn(&self) -> bool {
        matches!(self, Self::ModuleFn(_))
    }

    pub(crate) fn inferred_return_type(&self, ctx: SigLookupCtx<'_>) -> Option<HrType> {
        match self {
            Self::ModuleFn(s) | Self::ExactMethod(s) => Some(s.ret.clone()),
            Self::AmbiguousMethods(sigs) => sigs
                .iter()
                .find(|s| s.ret_may_hold_ref(ctx))
                .or_else(|| sigs.first())
                .map(|s| s.ret.clone()),
            Self::Builtin(ty) => Some(ty.clone()),
            Self::Unknown => None,
        }
    }

    pub(crate) fn may_return_ref(&self, ctx: SigLookupCtx<'_>, fallback_if_unknown: bool) -> bool {
        match self {
            Self::ModuleFn(s) | Self::ExactMethod(s) => s.ret_may_hold_ref(ctx),
            Self::AmbiguousMethods(sigs) => sigs.iter().any(|s| s.ret_may_hold_ref(ctx)),
            Self::Builtin(ty) => type_has_ref_or_generic_param_full(ty, ctx),
            Self::Unknown => fallback_if_unknown,
        }
    }

    /// True if the method may return a syntactic `&`/`&jk` reference (so calling `&me` borrows
    /// `receiver`'s own storage, as opposed to returning an owned generic `T`/`Self` value).
    pub(crate) fn may_return_syntactic_ref(
        &self,
        ctx: SigLookupCtx<'_>,
        fallback_if_unknown: bool,
    ) -> bool {
        match self {
            Self::ModuleFn(s) | Self::ExactMethod(s) => s.ret_has_syntactic_ref(ctx),
            Self::AmbiguousMethods(sigs) => sigs.iter().any(|s| s.ret_has_syntactic_ref(ctx)),
            Self::Builtin(ty) => type_has_reference_full(ty, ctx),
            Self::Unknown => fallback_if_unknown,
        }
    }

    /// True ONLY when every matching method signature takes an immutable `&me` receiver.
    pub(crate) fn self_is_shared_ref(&self) -> bool {
        match self {
            Self::ModuleFn(_) => true,
            Self::ExactMethod(s) => {
                s.has_self
                    && s.params
                        .first()
                        .is_some_and(|p| matches!(p, HrType::Ref(..)))
            }
            Self::AmbiguousMethods(sigs) => {
                !sigs.is_empty()
                    && sigs.iter().all(|s| {
                        s.has_self
                            && s.params
                                .first()
                                .is_some_and(|p| matches!(p, HrType::Ref(..)))
                    })
            }
            Self::Builtin(_) | Self::Unknown => false,
        }
    }

    /// True if any matching method signature takes an exclusive `&jk me` receiver.
    pub(crate) fn self_is_mut_ref(&self) -> bool {
        match self {
            Self::ModuleFn(_) => false,
            Self::ExactMethod(s) => {
                s.has_self
                    && s.params
                        .first()
                        .is_some_and(|p| matches!(p, HrType::RefMut(..)))
            }
            Self::AmbiguousMethods(sigs) => sigs.iter().any(|s| {
                s.has_self
                    && s.params
                        .first()
                        .is_some_and(|p| matches!(p, HrType::RefMut(..)))
            }),
            Self::Builtin(_) | Self::Unknown => false,
        }
    }

    /// True if the `self` receiver can flow into the method's return value under explicit `@tenure` annotations.
    pub(crate) fn self_flows_to_return(&self, ctx: SigLookupCtx<'_>) -> bool {
        match self {
            Self::ModuleFn(_) => false,
            Self::ExactMethod(s) => !s.has_self || s.param_flows_to_return(0, ctx),
            Self::AmbiguousMethods(sigs) => sigs
                .iter()
                .any(|s| !s.has_self || s.param_flows_to_return(0, ctx)),
            Self::Builtin(_) | Self::Unknown => true,
        }
    }

    /// True if method argument `arg_idx` can flow into the return value under explicit `@tenure` annotations.
    pub(crate) fn arg_flows_to_return(&self, arg_idx: usize, ctx: SigLookupCtx<'_>) -> bool {
        match self {
            Self::ModuleFn(s) => s.param_flows_to_return(arg_idx, ctx),
            Self::ExactMethod(s) => {
                let idx = if s.has_self { arg_idx + 1 } else { arg_idx };
                s.param_flows_to_return(idx, ctx)
            }
            Self::AmbiguousMethods(sigs) => sigs.iter().any(|s| {
                let idx = if s.has_self { arg_idx + 1 } else { arg_idx };
                s.param_flows_to_return(idx, ctx)
            }),
            Self::Builtin(_) | Self::Unknown => true,
        }
    }

    /// True if the method may borrow `self` (conservative on ambiguous or unknown methods).
    pub(crate) fn borrows_self(&self, ctx: SigLookupCtx<'_>) -> bool {
        match self {
            Self::ModuleFn(_) => false,
            Self::ExactMethod(s) => {
                s.has_self
                    && s.params
                        .first()
                        .is_some_and(|p| type_has_reference_full(p, ctx))
            }
            Self::AmbiguousMethods(sigs) => {
                sigs.is_empty()
                    || sigs.iter().any(|s| {
                        s.has_self
                            && s.params
                                .first()
                                .is_some_and(|p| type_has_reference_full(p, ctx))
                    })
            }
            Self::Builtin(_) | Self::Unknown => true,
        }
    }

    pub(crate) fn exact_arg_params(&self) -> Option<&[HrType]> {
        match self {
            Self::ModuleFn(s) => Some(&s.params),
            Self::ExactMethod(s) => Some(s.method_arg_params()),
            Self::AmbiguousMethods(sigs) if sigs.len() == 1 => Some(sigs[0].method_arg_params()),
            _ => None,
        }
    }

    pub(crate) fn arg_param_sink_pointee(
        &self,
        arg_idx: usize,
        ctx: SigLookupCtx<'_>,
    ) -> Option<HrType> {
        match self {
            Self::ModuleFn(s) => s.params.get(arg_idx).and_then(|pt| {
                extract_ref_mut_sink_pointee_with_extra(pt, &s.type_params, ctx, true)
            }),
            Self::ExactMethod(s) => s.method_arg_params().get(arg_idx).and_then(|pt| {
                extract_ref_mut_sink_pointee_with_extra(pt, &s.type_params, ctx, true)
            }),
            Self::AmbiguousMethods(sigs) => collect_min_depth_sink_pointee(
                sigs.iter().filter_map(|s| {
                    s.method_arg_params()
                        .get(arg_idx)
                        .map(|pt| (pt, s.type_params.as_slice()))
                }),
                ctx,
            ),
            Self::Builtin(_) | Self::Unknown => None,
        }
    }
}

/// Qualified function, module, and `lock_in` method registry.
#[derive(Debug, Clone, Default)]
pub(crate) struct SignatureRegistry {
    /// Top-level functions (`"f"`), module functions (`"sub::f"`), extern decls, and enum variants.
    /// `Item::Impl` methods and module functions NEVER overwrite unrelated bare top-level keys.
    pub(crate) functions: FxHashMap<String, FnSig>,
    /// Qualified `lock_in` / `aura` methods keyed by `"{Type}::{method}"` or `"{mod}::{Type}::{method}"`.
    pub(crate) impl_methods: FxHashMap<String, Vec<FnSig>>,
    /// All `lock_in` / `aura` methods indexed by bare method name for sound conservative fallback.
    pub(crate) method_overloads: FxHashMap<String, Vec<FnSig>>,
    /// Known module paths (`"sub"`, `"a::b"`, plus import aliases).
    pub(crate) known_modules: FxHashSet<String>,
}

/// Full program-wide static declaration tables shared by `consent` and `borrow_checker`.
#[derive(Debug, Clone, Default)]
pub struct ProgramDeclTables {
    pub type_aliases: AliasMap,
    pub struct_defs: StructMap,
    pub enum_defs: EnumMap,
    pub struct_type_params: TypeParamMap,
    pub enum_type_params: TypeParamMap,
    pub plot_armor_types: FxHashSet<String>,
    pub crashout_types: FxHashSet<String>,
    pub(crate) sigs: SignatureRegistry,
}

impl SignatureRegistry {
    pub(crate) fn any_signature_returns_ref(&self, ctx: TypeQueryCtx<'_>) -> bool {
        self.functions.values().any(|s| s.ret_may_hold_ref(ctx))
            || self
                .method_overloads
                .values()
                .any(|sigs| sigs.iter().any(|s| s.ret_may_hold_ref(ctx)))
    }

    pub(crate) fn resolve_call<'a>(
        &'a self,
        callee: &Expr,
        ctx: SigLookupCtx<'_>,
        lookup_local_var: impl Fn(&str) -> Option<HrType>,
    ) -> ResolvedCall<'a> {
        match callee {
            Expr::Ident { name, .. } => {
                if let Some(local_ty) = lookup_local_var(name) {
                    if let HrType::Function(params, ret) =
                        resolve_type_scoped(&local_ty, ctx.aliases, ctx.module_scope)
                    {
                        return ResolvedCall::Closure { params, ret: *ret };
                    }
                }
                self.lookup_scoped_fn(name, ctx.module_scope)
                    .map_or(ResolvedCall::Unknown, ResolvedCall::Exact)
            }
            Expr::PathExpr { segments, .. } => {
                self.resolve_path_call(segments, ctx, &lookup_local_var)
            }
            Expr::FieldAccess { .. } => {
                if let Some(segs) = extract_module_path_from_expr(callee) {
                    if lookup_local_var(&segs[0]).is_none() {
                        return self.resolve_path_call(&segs, ctx, &lookup_local_var);
                    }
                }
                ResolvedCall::Unknown
            }
            _ => ResolvedCall::Unknown,
        }
    }

    fn resolve_path_call<'a>(
        &'a self,
        segments: &[String],
        ctx: SigLookupCtx<'_>,
        lookup_local_var: &impl Fn(&str) -> Option<HrType>,
    ) -> ResolvedCall<'a> {
        if segments.is_empty() {
            return ResolvedCall::Unknown;
        }
        if segments.len() == 1 {
            let name = &segments[0];
            if let Some(local_ty) = lookup_local_var(name) {
                if let HrType::Function(params, ret) =
                    resolve_type_scoped(&local_ty, ctx.aliases, ctx.module_scope)
                {
                    return ResolvedCall::Closure { params, ret: *ret };
                }
            }
            return self
                .lookup_scoped_fn(name, ctx.module_scope)
                .map_or(ResolvedCall::Unknown, ResolvedCall::Exact);
        }

        let full = segments.join("::");
        if let Some(sig) = self.lookup_scoped_fn(&full, ctx.module_scope) {
            return ResolvedCall::Exact(sig);
        }
        if let Some(res) = self.lookup_scoped_impl_call(&full, ctx.module_scope) {
            return res;
        }

        // Resolve `aka` alias on the type prefix of associated calls (`AliasType::method`).
        let type_part = segments[..segments.len() - 1].join("::");
        let method_part = &segments[segments.len() - 1];
        let resolved_ty =
            resolve_type_scoped(&HrType::Named(type_part), ctx.aliases, ctx.module_scope);
        if let Some(canon_t) = extract_impl_type_name(&resolved_ty) {
            let aliased_full = format!("{canon_t}::{method_part}");
            if let Some(sig) = self.lookup_scoped_fn(&aliased_full, ctx.module_scope) {
                return ResolvedCall::Exact(sig);
            }
            if let Some(res) = self.lookup_scoped_impl_call(&aliased_full, ctx.module_scope) {
                return res;
            }
        }
        ResolvedCall::Unknown
    }

    pub(crate) fn resolve_method_call<'a>(
        &'a self,
        receiver: &Expr,
        method: &str,
        recv_ty: &HrType,
        ctx: SigLookupCtx<'_>,
        has_local_var: impl Fn(&str) -> bool,
    ) -> ResolvedMethod<'a> {
        // 1. Module-qualified function call parsed as `MethodCall` (e.g. `sub's pick &loc //`
        //    or nested `a's b's pick &loc //` when `sub`/`a` is not a local variable).
        if let Some(path_segs) = extract_module_path_from_expr(receiver) {
            if !has_local_var(&path_segs[0]) {
                let mod_path = path_segs.join("::");
                let full = format!("{mod_path}::{method}");
                if let Some(sig) = self.lookup_scoped_fn(&full, ctx.module_scope) {
                    return ResolvedMethod::ModuleFn(sig);
                }
                if let Some(sigs) = self.lookup_scoped_impl_slice(&full, ctx.module_scope) {
                    return Self::method_from_impl_slice(sigs);
                }
                if self.is_known_module(&mod_path, ctx.module_scope) {
                    return ResolvedMethod::Unknown;
                }
            }
        }

        // 2. Peel `&` / `&jk` references and expand `aka` aliases on the receiver type.
        let mut base_ty = resolve_type_scoped(recv_ty, ctx.aliases, ctx.module_scope);
        while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = base_ty {
            base_ty = resolve_type_scoped(&inner, ctx.aliases, ctx.module_scope);
        }

        // 3. Built-in container / string methods.
        if let Some(builtin_ret) = infer_builtin_method_return(&base_ty, method) {
            return ResolvedMethod::Builtin(builtin_ret);
        }

        // 4. Concrete receiver type lookup (`Type::method` or `cur_mod::Type::method`).
        //    Active generic type params `T` skip concrete lookup so `method_overloads` is consulted.
        let is_generic_recv = matches!(&base_ty, HrType::Named(n) if ctx.is_generic_type_param(n));
        if !is_generic_recv {
            if let Some(tname) = extract_impl_type_name(&base_ty) {
                if let Some(scope) = ctx.module_scope.filter(|s| !s.is_empty()) {
                    if !tname.contains("::") {
                        let scoped_key = format!("{scope}::{tname}::{method}");
                        if let Some(sigs) = self.impl_methods.get(&scoped_key) {
                            return Self::method_from_impl_slice(sigs);
                        }
                    }
                }
                let qual_key = format!("{tname}::{method}");
                if let Some(sigs) = self.impl_methods.get(&qual_key) {
                    return Self::method_from_impl_slice(sigs);
                }
                if is_known_concrete_type(&base_ty, &tname, ctx) {
                    return ResolvedMethod::Unknown;
                }
            }
        }

        // 5. Unknown or generic receiver type -> soundly conservative overload aggregation.
        if let Some(sigs) = self.method_overloads.get(method) {
            return Self::method_from_impl_slice(sigs);
        }
        ResolvedMethod::Unknown
    }

    fn lookup_scoped_fn(&self, name: &str, module_scope: Option<&str>) -> Option<&FnSig> {
        if let Some(scope) = module_scope.filter(|s| !s.is_empty()) {
            let scoped = format!("{scope}::{name}");
            if let Some(sig) = self.functions.get(&scoped) {
                return Some(sig);
            }
        }
        self.functions.get(name)
    }

    fn lookup_scoped_impl_slice(&self, key: &str, module_scope: Option<&str>) -> Option<&[FnSig]> {
        if let Some(scope) = module_scope.filter(|s| !s.is_empty()) {
            let scoped = format!("{scope}::{key}");
            if let Some(sigs) = self.impl_methods.get(&scoped) {
                return Some(sigs.as_slice());
            }
        }
        self.impl_methods.get(key).map(Vec::as_slice)
    }

    fn lookup_scoped_impl_call<'a>(
        &'a self,
        key: &str,
        module_scope: Option<&str>,
    ) -> Option<ResolvedCall<'a>> {
        let sigs = self.lookup_scoped_impl_slice(key, module_scope)?;
        match sigs {
            [] => None,
            [single] => Some(ResolvedCall::Exact(single)),
            many => Some(ResolvedCall::Ambiguous(many.iter().collect())),
        }
    }

    fn is_known_module(&self, mod_path: &str, module_scope: Option<&str>) -> bool {
        if let Some(scope) = module_scope.filter(|s| !s.is_empty()) {
            if self.known_modules.contains(&format!("{scope}::{mod_path}")) {
                return true;
            }
        }
        self.known_modules.contains(mod_path)
    }

    fn method_from_impl_slice(sigs: &[FnSig]) -> ResolvedMethod<'_> {
        match sigs {
            [] => ResolvedMethod::Unknown,
            [single] => ResolvedMethod::ExactMethod(single),
            many => ResolvedMethod::AmbiguousMethods(many.iter().collect()),
        }
    }
}

/// Looks up struct fields prioritizing the active module scope when `name` is unqualified.
pub(crate) fn lookup_struct_in_scope<'a>(
    structs: &'a StructMap,
    module_scope: Option<&str>,
    name: &str,
) -> Option<&'a Vec<(String, HrType)>> {
    if !name.contains("::") {
        if let Some(scope) = module_scope.filter(|s| !s.is_empty()) {
            let scoped = format!("{scope}::{name}");
            if let Some(fields) = structs.get(&scoped) {
                return Some(fields);
            }
        }
    }
    structs.get(name)
}

/// Extracts `["a", "b"]` from `Ident("a")`, `PathExpr(["a", "b"])`, or `FieldAccess(Ident("a"), "b")`.
pub(crate) fn extract_module_path_from_expr(expr: &Expr) -> Option<Vec<String>> {
    match expr {
        Expr::Ident { name, .. } => Some(vec![name.clone()]),
        Expr::PathExpr { segments, .. } => (!segments.is_empty()).then(|| segments.clone()),
        Expr::FieldAccess { object, field, .. } => {
            let mut segs = extract_module_path_from_expr(object)?;
            segs.push(field.clone());
            Some(segs)
        }
        _ => None,
    }
}

/// Extracts the canonical base type name used as the qualifier in `impl_methods` (`"{T}::{m}"`).
pub(crate) fn extract_impl_type_name(ty: &HrType) -> Option<String> {
    match ty {
        HrType::Ref(inner, _) | HrType::RefMut(inner, _) => extract_impl_type_name(inner),
        HrType::Named(n) if n != "Unknown" => Some(n.clone()),
        HrType::Generic(n, _) if n != "Unknown" => Some(n.clone()),
        HrType::Int => Some("d-_-b".to_string()),
        HrType::Float => Some("d-__-b".to_string()),
        HrType::Bool => Some("vibes".to_string()),
        HrType::Str => Some("$_$".to_string()),
        HrType::Char => Some(crate::lexer::token::LIT_TYPE_CHAR.to_string()),
        HrType::Array(_) => Some("Array".to_string()),
        HrType::HashMap(_, _) => Some("HashMap".to_string()),
        HrType::Option(_) => Some("Option".to_string()),
        HrType::Result(_, _) => Some("Result".to_string()),
        _ => None,
    }
}

fn is_known_concrete_type(base_ty: &HrType, tname: &str, ctx: SigLookupCtx<'_>) -> bool {
    if matches!(
        base_ty,
        HrType::Int
            | HrType::Float
            | HrType::Bool
            | HrType::Str
            | HrType::Char
            | HrType::Array(_)
            | HrType::HashMap(_, _)
            | HrType::Option(_)
            | HrType::Result(_, _)
    ) {
        return true;
    }
    if ctx.structs.contains_key(tname) || ctx.enums.contains_key(tname) {
        return true;
    }
    if let Some(scope) = ctx.module_scope.filter(|s| !s.is_empty()) {
        if !tname.contains("::") {
            let scoped = format!("{scope}::{tname}");
            if ctx.structs.contains_key(&scoped) || ctx.enums.contains_key(&scoped) {
                return true;
            }
        }
    }
    false
}

fn infer_builtin_method_return(base_ty: &HrType, method: &str) -> Option<HrType> {
    match base_ty {
        HrType::HashMap(k, v) => match method {
            "get" | "remove" => Some(HrType::Option(v.clone())),
            "values" => Some(HrType::Array(v.clone())),
            "keys" => Some(HrType::Array(k.clone())),
            "contains" | "is_empty" => Some(HrType::Bool),
            "len" => Some(HrType::Int),
            "insert" | "clear" => Some(HrType::Void),
            _ => None,
        },
        HrType::Array(elem) => match method {
            "get" | "first" | "last" | "remove" => Some(HrType::Option(elem.clone())),
            "slice" | "reverse" => Some(HrType::Array(elem.clone())),
            "contains" | "is_empty" => Some(HrType::Bool),
            "len" => Some(HrType::Int),
            "clear" => Some(HrType::Void),
            _ => None,
        },
        HrType::Str => match method {
            "len" | "index_of" | "char_code_at" | "parse" => Some(HrType::Int),
            "contains" | "starts_with" | "ends_with" | "is_empty" => Some(HrType::Bool),
            "to_upper" | "to_lower" | "trim" | "trim_start" | "trim_end" | "slice" | "repeat"
            | "pad_start" | "pad_end" | "replace" | "to_string" => Some(HrType::Str),
            "split" | "chars" | "bytes" => Some(HrType::Array(Box::new(HrType::Str))),
            _ => None,
        },
        _ => None,
    }
}

fn collect_min_depth_sink_pointee<'a>(
    param_tys: impl Iterator<Item = (&'a HrType, &'a [String])>,
    ctx: SigLookupCtx<'_>,
) -> Option<HrType> {
    let mut best: Option<HrType> = None;
    for (pt, extra) in param_tys {
        let Some(cand) = extract_ref_mut_sink_pointee_with_extra(pt, extra, ctx, true) else {
            continue;
        };
        let replace = match &best {
            None => true,
            Some(existing) => {
                const NO_REF_DEPTH: usize = 0;
                let d_ex = match max_type_ref_depth_full(existing, ctx) {
                    Some(d) => d,
                    None => NO_REF_DEPTH,
                };
                let d_ca = match max_type_ref_depth_full(&cand, ctx) {
                    Some(d) => d,
                    None => NO_REF_DEPTH,
                };
                d_ca < d_ex
            }
        };
        if replace {
            best = Some(cand);
        }
    }
    best
}

impl super::env::ConsentEnv {
    /// Recursively checks whether `ty` is or contains any reference (`&T` or `&jk T`) inside containers.
    pub fn type_has_reference(ty: &HrType) -> bool {
        let (a, s, e, tp, gp) = (
            AliasMap::default(),
            StructMap::default(),
            EnumMap::default(),
            TypeParamMap::default(),
            FxHashSet::default(),
        );
        type_has_reference_full(
            ty,
            TypeQueryCtx {
                aliases: &a,
                structs: &s,
                enums: &e,
                struct_type_params: &tp,
                enum_type_params: &tp,
                generic_type_params: &gp,
                module_scope: None,
            },
        )
    }

    /// Recursively checks whether `ty` contains any reference, including inside user-defined struct fields.
    #[inline]
    pub fn type_has_reference_with_structs(ty: &HrType, structs: &StructMap) -> bool {
        let (a, e, tp, gp) = (
            AliasMap::default(),
            EnumMap::default(),
            TypeParamMap::default(),
            FxHashSet::default(),
        );
        type_has_reference_full(
            ty,
            TypeQueryCtx {
                aliases: &a,
                structs,
                enums: &e,
                struct_type_params: &tp,
                enum_type_params: &tp,
                generic_type_params: &gp,
                module_scope: None,
            },
        )
    }

    /// Registers a function's parameter types for reborrow validation.
    pub fn register_function(&mut self, name: &str, param_types: Vec<HrType>) {
        alloc::rc::Rc::make_mut(&mut self.program_tables)
            .sigs
            .functions
            .entry(name.to_string())
            .and_modify(|s| s.params = param_types.clone())
            .or_insert_with(|| FnSig {
                params: param_types,
                ret: HrType::Void,
                type_params: Vec::new(),
                is_trait_sig: false,
                has_self: false,
                is_public: true,
            });
    }

    /// Registers a function's return type for dangling-reference call propagation.
    pub fn register_function_return(&mut self, name: &str, return_type: HrType) {
        alloc::rc::Rc::make_mut(&mut self.program_tables)
            .sigs
            .functions
            .entry(name.to_string())
            .and_modify(|s| s.ret = return_type.clone())
            .or_insert_with(|| FnSig {
                params: Vec::new(),
                ret: return_type,
                type_params: Vec::new(),
                is_trait_sig: false,
                has_self: false,
                is_public: true,
            });
    }

    /// Looks up the parameter types for a registered function.
    pub fn lookup_function(&self, name: &str) -> Option<&Vec<HrType>> {
        self.program_tables
            .sigs
            .functions
            .get(name)
            .map(|s| &s.params)
    }

    /// Looks up the return type for a registered function.
    pub fn lookup_function_return(&self, name: &str) -> Option<&HrType> {
        self.program_tables.sigs.functions.get(name).map(|s| &s.ret)
    }

    #[inline]
    pub(crate) fn sig_ctx(&self) -> SigLookupCtx<'_> {
        let t = &self.program_tables;
        SigLookupCtx {
            aliases: &t.type_aliases,
            structs: &t.struct_defs,
            enums: &t.enum_defs,
            struct_type_params: &t.struct_type_params,
            enum_type_params: &t.enum_type_params,
            generic_type_params: &self.generic_type_params,
            module_scope: self.current_module(),
        }
    }

    pub(crate) fn resolve_call(&self, callee: &Expr) -> ResolvedCall<'_> {
        self.program_tables
            .sigs
            .resolve_call(callee, self.sig_ctx(), |n| {
                self.lookup(n).map(|i| i.ty.clone())
            })
    }

    pub(crate) fn resolve_method_call(&self, receiver: &Expr, method: &str) -> ResolvedMethod<'_> {
        let recv_ty = super::infer_consent_expr_type(self, receiver);
        self.program_tables.sigs.resolve_method_call(
            receiver,
            method,
            &recv_ty,
            self.sig_ctx(),
            |n| self.lookup(n).is_some(),
        )
    }
}
