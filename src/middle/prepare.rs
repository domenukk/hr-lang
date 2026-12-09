//! Middle-end program preparation with flag-controlled pass skipping and shared codegen lookup entries.

use std::path::Path;

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

use super::{
    apply_stans_recursive, collect_stans_recursive, desugar_templates_and_normalize_types,
    monomorphize, resolve_imports_recursive, ModuleImportMap,
};
use crate::{
    ast::{types::HrType, Item, Program},
    error::HrError,
};

/// Pre-indexed enum variant metadata for O(1) unqualified variant lookups in codegen backends.
#[derive(Debug, Clone)]
pub struct VariantLookupEntry {
    pub enum_name: String,
    pub tag_index: usize,
    pub fields: Vec<HrType>,
}

/// Controls which preparation passes can be skipped when the caller already ran them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrepareOptions {
    /// True when `desugar_templates_and_normalize_types` already ran on the AST.
    pub already_desugared: bool,
    /// True when wrapping AST optimization already ran on the AST.
    pub already_optimized: bool,
}

impl PrepareOptions {
    /// Full standalone preparation for direct callers and tests.
    pub const FULL: Self = Self {
        already_desugared: false,
        already_optimized: false,
    };

    /// Fast preparation for ASTs already desugared and optimized by CLI `compile_pipeline`.
    pub const PRE_OPTIMIZED: Self = Self {
        already_desugared: true,
        already_optimized: true,
    };
}

/// Weaves all `stan` aspect declarations into matching `plz_follow` functions and methods,
/// returning `true` when at least one `stan` declaration was present and applied.
pub fn weave_stans_in_items_changed(items: &mut [Item]) -> bool {
    let mut stans = Vec::new();
    collect_stans_recursive(items, &mut stans);
    if stans.is_empty() {
        return false;
    }
    apply_stans_recursive(items, &stans);
    true
}

/// Prepares a borrowed HR-Lang `Program` for backend codegen using full standalone passes.
pub fn prepare_program(
    program: &Program,
    search_path: Option<&Path>,
) -> Result<(Vec<Item>, ModuleImportMap), Vec<HrError>> {
    prepare_program_with_options(program, search_path, PrepareOptions::FULL)
}

/// Prepares a borrowed HR-Lang `Program` with explicit pass-skipping flags.
pub fn prepare_program_with_flags(
    program: &Program,
    search_path: Option<&Path>,
    already_desugared: bool,
    already_optimized: bool,
) -> Result<(Vec<Item>, ModuleImportMap), Vec<HrError>> {
    prepare_program_with_options(
        program,
        search_path,
        PrepareOptions {
            already_desugared,
            already_optimized,
        },
    )
}

/// Prepares a borrowed HR-Lang `Program` using strongly-typed [`PrepareOptions`].
pub fn prepare_program_with_options(
    program: &Program,
    search_path: Option<&Path>,
    options: PrepareOptions,
) -> Result<(Vec<Item>, ModuleImportMap), Vec<HrError>> {
    prepare_owned_program_with_options(program.clone(), search_path, options)
}

/// Prepares an owned HR-Lang `Program` in place with zero top-level AST cloning.
///
/// Only re-runs post-pass AST optimization when file imports were newly loaded,
/// `stan` advice was woven, or generic monomorphization mutated the AST.
pub fn prepare_owned_program_with_options(
    mut program: Program,
    search_path: Option<&Path>,
    options: PrepareOptions,
) -> Result<(Vec<Item>, ModuleImportMap), Vec<HrError>> {
    if !options.already_desugared {
        desugar_templates_and_normalize_types(&mut program.items);
    }
    if !options.already_optimized {
        crate::optimizer::optimize(&mut program);
    }

    let mut program_items = program.items;
    let mut module_imports = HashMap::default();
    let mut loaded_files = HashSet::default();
    resolve_imports_recursive(
        &mut program_items,
        &[],
        search_path,
        &mut module_imports,
        &mut loaded_files,
    )?;

    let imports_loaded = !loaded_files.is_empty();
    let stans_woven = weave_stans_in_items_changed(&mut program_items);

    let mut mono_engine = monomorphize::MonomorphismEngine::new();
    let mono_changed = mono_engine.monomorphize_program_changed(&mut program_items);

    let mut final_program = Program {
        items: program_items,
    };
    if imports_loaded || stans_woven || mono_changed {
        crate::optimizer::optimize(&mut final_program);
    }

    Ok((final_program.items, module_imports))
}
