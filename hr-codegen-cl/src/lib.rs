//! HR-Lang compiler backend using Cranelift — `#![no_std]` compatible.
//!
//! Translates HR-Lang AST (from `hr_frontend`) into native machine code
//! via Cranelift IR. Designed to run inside an OS kernel or userspace JIT.

#![no_std]

extern crate alloc;

use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec,
    vec::Vec,
};

use cranelift_codegen::{
    ir::{
        condcodes::IntCC,
        types::{I64, I8},
        AbiParam, Block, BlockArg, ExternalName, Function, InstBuilder, MemFlags, Signature,
        StackSlot, StackSlotData, StackSlotKind, UserExternalName, UserFuncName,
    },
    isa::{CallConv, OwnedTargetIsa},
    settings::{self, Configurable},
    Context,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use hr_frontend::{
    ast::{
        types::HrType, BinOp, Expr, ExternBlockDecl, FunctionDecl, Item, Program, Stmt, StringPart,
        UnaryOp,
    },
    error::{HrError, HrResult},
    lexer::tokenize,
    parser::parse,
};
use target_lexicon::{Architecture, Triple};

use crate::desugar::desugar_program_interpolations;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Compiled output: a collection of compiled function blobs.
#[derive(Debug)]
pub struct CompiledModule {
    /// Each entry: (function_name, machine_code_bytes).
    pub functions: Vec<(String, Vec<u8>)>,
}

/// A symbol table mapping function names to their absolute addresses.
/// Used for JIT-style compilation where extern functions are resolved
/// at compile time via indirect calls.
#[derive(Clone)]
pub struct SymbolTable {
    symbols: BTreeMap<String, u64>,
}

impl SymbolTable {
    /// Create an empty symbol table.
    pub fn new() -> Self {
        Self {
            symbols: BTreeMap::new(),
        }
    }

    /// Register a symbol (function name -> absolute address).
    pub fn add(&mut self, name: &str, addr: u64) {
        self.symbols.insert(String::from(name), addr);
    }

    /// Look up a symbol address by name.
    pub fn get(&self, name: &str) -> Option<u64> {
        self.symbols.get(name).copied()
    }

    /// Iterate over all symbols.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &u64)> {
        self.symbols.iter()
    }
}

impl Default for SymbolTable {
    fn default() -> Self {
        Self::new()
    }
}

/// Compile HR-Lang source to native machine code for the given target triple.
/// External function calls use Cranelift's standard relocation mechanism.
pub fn compile(source: &str, triple: Triple) -> HrResult<CompiledModule> {
    let tokens = tokenize(source)?;
    let mut program = parse(tokens)?;
    #[cfg(not(target_os = "none"))]
    {
        hr_frontend::types::check(&program)?;
        hr_frontend::consent::check_consent(&program)?;
        hr_frontend::borrow_checker::check_program(&program)?;
    }
    #[cfg(target_os = "none")]
    bare_metal_check::check_bare_metal_static(&program)?;
    desugar_program_interpolations(&mut program);
    hr_frontend::optimizer::optimize(&mut program);
    let isa = make_isa(triple)?;
    let mut compiler = Compiler::new(isa, None, false);
    compiler.compile_program(&program)?;
    Ok(CompiledModule {
        functions: compiler.compiled_functions,
    })
}

/// Compile HR-Lang source for JIT execution inside the kernel or host.
///
/// Unlike `compile()`, this version:
/// 1. Takes a `SymbolTable` mapping extern function names -> absolute addresses
/// 2. Uses `iconst addr` + `call_indirect` for extern calls (no relocations)
/// 3. Returns a flat buffer containing all compiled functions concatenated,
///    with the `main` function (or last top-level code) at the start
pub fn compile_jit(source: &str, triple: Triple, symbols: &SymbolTable) -> HrResult<Vec<u8>> {
    compile_jit_at(source, triple, symbols, 0)
}

/// Compile HR-Lang source for JIT execution, with inter-function calls
/// resolved to absolute addresses starting at `code_buf_base`.
pub fn compile_jit_at(
    source: &str,
    triple: Triple,
    symbols: &SymbolTable,
    code_buf_base: u64,
) -> HrResult<Vec<u8>> {
    // Disable interrupts during compilation in Ring 0 to prevent timer ISR interference
    #[cfg(all(target_os = "none", target_arch = "x86_64"))]
    let in_kernel = {
        let cs: u16;
        unsafe {
            core::arch::asm!(
                "mov {0:x}, cs",
                out(reg) cs,
                options(nomem, nostack, preserves_flags)
            );
        }
        (cs & 3) == 0
    };

    #[cfg(all(target_os = "none", target_arch = "x86_64"))]
    if in_kernel {
        unsafe {
            core::arch::asm!("cli", options(nomem, nostack, preserves_flags));
        }
    }

    let result = compile_jit_at_inner(source, triple, symbols, code_buf_base);

    #[cfg(all(target_os = "none", target_arch = "x86_64"))]
    if in_kernel {
        unsafe {
            core::arch::asm!("sti", options(nomem, nostack, preserves_flags));
        }
    }

    match result {
        Ok(code) => {
            if code_buf_base != 0 && !code.is_empty() {
                jit_abi::record_jit_code_span(code_buf_base as usize, code.len());
            }
            Ok(code)
        }
        Err(err) => Err(err),
    }
}

#[cfg(target_arch = "x86_64")]
fn is_native_jit_arch(arch: Architecture) -> bool {
    matches!(arch, Architecture::X86_64)
}

#[cfg(target_arch = "aarch64")]
fn is_native_jit_arch(arch: Architecture) -> bool {
    matches!(arch, Architecture::Aarch64(_))
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
fn is_native_jit_arch(_arch: Architecture) -> bool {
    false
}

/// Inner compilation function (called with interrupts disabled on bare-metal).
fn compile_jit_at_inner(
    source: &str,
    triple: Triple,
    symbols: &SymbolTable,
    code_buf_base: u64,
) -> HrResult<Vec<u8>> {
    let tokens = tokenize(source)?;
    let mut program = parse(tokens)?;
    #[cfg(not(target_os = "none"))]
    {
        hr_frontend::types::check(&program)?;
        hr_frontend::consent::check_consent(&program)?;
        hr_frontend::borrow_checker::check_program(&program)?;
    }
    #[cfg(target_os = "none")]
    bare_metal_check::check_bare_metal_static(&program)?;
    desugar_program_interpolations(&mut program);
    hr_frontend::optimizer::optimize(&mut program);
    let allow_builtin_jit_syms = is_native_jit_arch(triple.architecture);
    let isa = make_isa(triple.clone())?;

    // --- Pass 1: compile to determine function sizes ---
    let mut compiler = Compiler::new(isa, Some(symbols), allow_builtin_jit_syms);
    compiler.compile_program(&program)?;

    // Compute layout: _entry first, then main if no _entry, then others in order
    let mut layout: Vec<(String, usize)> = Vec::new();
    let mut entry_idx = None;
    let mut main_idx = None;
    for (i, (name, code)) in compiler.compiled_functions.iter().enumerate() {
        if name == "_entry" {
            entry_idx = Some(i);
        } else if name == "main" {
            main_idx = Some(i);
        }
        layout.push((name.clone(), code.len()));
    }
    let first_idx = entry_idx.or(main_idx);

    let mut ordered_indices: Vec<usize> = Vec::new();
    if let Some(idx) = first_idx {
        ordered_indices.push(idx);
    }
    for i in 0..layout.len() {
        if Some(i) != first_idx {
            ordered_indices.push(i);
        }
    }

    let has_hr_calls = compiler.hr_func_indices.len() > 1
        || (compiler.hr_func_indices.len() == 1 && !compiler.hr_func_indices.contains_key("main"));

    if !has_hr_calls {
        let mut result = Vec::new();
        for &idx in &ordered_indices {
            result.extend_from_slice(&compiler.compiled_functions[idx].1);
        }
        return Ok(result);
    }

    // --- Single-pass convergence using fixed jump table layout ---
    let num_funcs = ordered_indices.len();
    let mut merged_symbols = SymbolTable::new();
    for (name, &addr) in symbols.iter() {
        merged_symbols.add(name, addr);
    }

    for (trampoline_idx, &fn_idx) in ordered_indices.iter().enumerate() {
        let fn_name = &compiler.compiled_functions[fn_idx].0;
        let trampoline_addr = code_buf_base + (trampoline_idx * TRAMPOLINE_SIZE) as u64;
        merged_symbols.add(fn_name, trampoline_addr);
    }

    let isa_final = make_isa(triple.clone())?;
    let mut compiler_final =
        Compiler::new(isa_final, Some(&merged_symbols), allow_builtin_jit_syms);
    compiler_final.compile_program(&program)?;

    let table_size = (num_funcs * TRAMPOLINE_SIZE) as u64;
    let mut body_addresses: Vec<u64> = Vec::with_capacity(num_funcs);
    let mut cur_offset = table_size;

    for &fn_idx in &ordered_indices {
        let fn_name = &compiler.compiled_functions[fn_idx].0;
        let (_, ref code) = compiler_final
            .compiled_functions
            .iter()
            .find(|(n, _)| n == fn_name)
            .ok_or_else(|| {
                vec![HrError::new(
                    hr_frontend::error::ErrorKind::Runtime,
                    format!("Missing compiled function: {fn_name}"),
                    None,
                )]
            })?;
        body_addresses.push(code_buf_base + cur_offset);
        cur_offset += code.len() as u64;
    }

    let mut final_result: Vec<u8> = Vec::with_capacity(cur_offset as usize);
    for &body_addr in &body_addresses {
        emit_trampoline(triple.architecture, body_addr, &mut final_result);
    }

    for &fn_idx in &ordered_indices {
        let fn_name = &compiler.compiled_functions[fn_idx].0;
        if let Some((_, code)) = compiler_final
            .compiled_functions
            .iter()
            .find(|(n, _)| n == fn_name)
        {
            final_result.extend_from_slice(code);
        }
    }

    Ok(final_result)
}

const TRAMPOLINE_SIZE: usize = 16;

fn emit_trampoline(arch: Architecture, target_addr: u64, out: &mut Vec<u8>) {
    match arch {
        Architecture::Aarch64(_) => {
            out.extend_from_slice(&[0x50, 0x00, 0x00, 0x58]); // ldr x16, #8
            out.extend_from_slice(&[0x00, 0x02, 0x1f, 0xd6]); // br x16
            out.extend_from_slice(&target_addr.to_le_bytes());
        }
        _ => {
            out.push(0x48);
            out.push(0xb8);
            out.extend_from_slice(&target_addr.to_le_bytes()); // movabs rax, imm64
            out.push(0xff);
            out.push(0xe0); // jmp rax
            out.extend_from_slice(&[0x90, 0x90, 0x90, 0x90]);
        }
    }
}

// ---------------------------------------------------------------------------
// ISA construction & Compiler state
// ---------------------------------------------------------------------------

fn make_isa(triple: Triple) -> HrResult<OwnedTargetIsa> {
    let mut flag_builder = settings::builder();
    flag_builder.set("opt_level", "speed").map_err(|e| {
        vec![HrError::new(
            hr_frontend::error::ErrorKind::Runtime,
            format!("Cranelift settings error: {e}"),
            None,
        )]
    })?;
    flag_builder.set("is_pic", "false").map_err(|e| {
        vec![HrError::new(
            hr_frontend::error::ErrorKind::Runtime,
            format!("Cranelift settings error: {e}"),
            None,
        )]
    })?;
    let flags = settings::Flags::new(flag_builder);
    cranelift_codegen::isa::lookup(triple)
        .map_err(|e| {
            vec![HrError::new(
                hr_frontend::error::ErrorKind::Runtime,
                format!("Cranelift ISA lookup error: {e}"),
                None,
            )]
        })?
        .finish(flags)
        .map_err(|e| {
            vec![HrError::new(
                hr_frontend::error::ErrorKind::Runtime,
                format!("Cranelift ISA build error: {e}"),
                None,
            )]
        })
}

#[derive(Debug, Clone)]
pub struct StructDef {
    pub name: String,
    pub fields: Vec<(String, HrType)>,
    pub field_offsets: BTreeMap<String, i32>,
    pub size: u32,
}

pub(crate) struct Compiler<'syms> {
    pub(crate) isa: OwnedTargetIsa,
    pub(crate) compiled_functions: Vec<(String, Vec<u8>)>,
    pub(crate) constants: BTreeMap<String, ConstValue>,
    pub(crate) struct_defs: BTreeMap<String, StructDef>,
    pub(crate) type_aliases: BTreeMap<String, HrType>,
    pub(crate) extern_funcs: BTreeMap<String, ExternFuncInfo>,
    pub(crate) hr_func_indices: BTreeMap<String, usize>,
    pub(crate) hr_funcs: Vec<FunctionDecl>,
    pub(crate) ext_name_counter: u32,
    pub(crate) symbol_table: Option<&'syms SymbolTable>,
    pub(crate) allow_builtin_jit_syms: bool,
}

#[derive(Debug, Clone)]
pub(crate) enum ConstValue {
    Int(i64),
    Str(String),
}

#[derive(Debug, Clone)]
pub(crate) struct ExternFuncInfo {
    pub(crate) return_type: Option<HrType>,
}

impl<'syms> Compiler<'syms> {
    fn new(
        isa: OwnedTargetIsa,
        symbol_table: Option<&'syms SymbolTable>,
        allow_builtin_jit_syms: bool,
    ) -> Self {
        Self {
            isa,
            compiled_functions: Vec::new(),
            constants: BTreeMap::new(),
            struct_defs: BTreeMap::new(),
            type_aliases: BTreeMap::new(),
            extern_funcs: BTreeMap::new(),
            hr_func_indices: BTreeMap::new(),
            hr_funcs: Vec::new(),
            ext_name_counter: 0,
            symbol_table,
            allow_builtin_jit_syms,
        }
    }

    pub(crate) fn normalize_builtin_generic(ty: HrType) -> HrType {
        match ty {
            HrType::Generic(ref name, ref args) => match (name.as_str(), args.len()) {
                ("HashMap", 2) => HrType::HashMap(
                    Box::new(Self::normalize_builtin_generic(args[0].clone())),
                    Box::new(Self::normalize_builtin_generic(args[1].clone())),
                ),
                ("Array", 1) => {
                    HrType::Array(Box::new(Self::normalize_builtin_generic(args[0].clone())))
                }
                ("Option", 1) => {
                    HrType::Option(Box::new(Self::normalize_builtin_generic(args[0].clone())))
                }
                ("Result", 2) => HrType::Result(
                    Box::new(Self::normalize_builtin_generic(args[0].clone())),
                    Box::new(Self::normalize_builtin_generic(args[1].clone())),
                ),
                _ => ty,
            },
            HrType::Array(inner) => {
                HrType::Array(Box::new(Self::normalize_builtin_generic(*inner)))
            }
            HrType::HashMap(k, v) => HrType::HashMap(
                Box::new(Self::normalize_builtin_generic(*k)),
                Box::new(Self::normalize_builtin_generic(*v)),
            ),
            HrType::Option(inner) => {
                HrType::Option(Box::new(Self::normalize_builtin_generic(*inner)))
            }
            HrType::Result(ok, err) => HrType::Result(
                Box::new(Self::normalize_builtin_generic(*ok)),
                Box::new(Self::normalize_builtin_generic(*err)),
            ),
            HrType::Ref(inner, lt) => {
                HrType::Ref(Box::new(Self::normalize_builtin_generic(*inner)), lt)
            }
            HrType::RefMut(inner, lt) => {
                HrType::RefMut(Box::new(Self::normalize_builtin_generic(*inner)), lt)
            }
            other => other,
        }
    }

    pub(crate) fn resolve_type_alias<'t>(&'t self, mut ty: &'t HrType) -> &'t HrType {
        for _ in 0..16 {
            let HrType::Named(ref name) = ty else {
                break;
            };
            let Some(target) = self.type_aliases.get(name) else {
                break;
            };
            ty = target;
        }
        ty
    }

    pub(crate) fn next_ext_name(&mut self) -> u32 {
        let n = self.ext_name_counter;
        self.ext_name_counter += 1;
        n
    }

    fn register_struct_decl(&mut self, sd: &hr_frontend::ast::StructDecl) {
        let mut field_offsets = BTreeMap::new();
        let mut offset: u32 = 0;
        let mut max_align: u32 = 1;
        let mut fields = Vec::new();
        for f in &sd.fields {
            let (field_size, field_align) = type_size_and_align(&f.ty, &self.struct_defs);
            max_align = max_align.max(field_align);
            let padding = (field_align - (offset % field_align)) % field_align;
            offset += padding;
            field_offsets.insert(f.name.clone(), offset as i32);
            fields.push((f.name.clone(), f.ty.clone()));
            offset += field_size;
        }
        let padding = (max_align - (offset % max_align)) % max_align;
        offset += padding;
        let size = if offset == 0 { 8 } else { offset };
        self.struct_defs.insert(
            sd.name.clone(),
            StructDef {
                name: sd.name.clone(),
                fields,
                field_offsets,
                size,
            },
        );
    }

    fn compile_program(&mut self, program: &Program) -> HrResult<()> {
        let mut entry_stmts: Vec<Stmt> = Vec::new();

        for item in &program.items {
            match item {
                Item::TypeAlias { name, target, .. } => {
                    self.type_aliases.insert(
                        name.clone(),
                        Self::normalize_builtin_generic(target.clone()),
                    );
                }
                Item::Module(m) => {
                    for sub in &m.items {
                        if let Item::TypeAlias { name, target, .. } = sub {
                            self.type_aliases.insert(
                                name.clone(),
                                Self::normalize_builtin_generic(target.clone()),
                            );
                        }
                    }
                }
                _ => {}
            }
        }

        for item in &program.items {
            match item {
                Item::Struct(sd) => self.register_struct_decl(sd),
                Item::Module(m) => {
                    for sub in &m.items {
                        if let Item::Struct(sd) = sub {
                            self.register_struct_decl(sd);
                        }
                    }
                }
                Item::Stmt(Stmt::ConstDecl {
                    name, value, ty, ..
                }) => {
                    let cv = self.eval_const(value, ty)?;
                    self.constants.insert(name.clone(), cv);
                }
                Item::ExternBlock(eb) => self.collect_extern_block(eb),
                Item::Function(fd) => {
                    let idx = self.hr_funcs.len();
                    self.hr_func_indices.insert(fd.name.clone(), idx);
                    self.hr_funcs.push(fd.clone());
                }
                Item::Stmt(stmt) => entry_stmts.push(stmt.clone()),
                _ => {}
            }
        }

        let funcs: Vec<FunctionDecl> = self.hr_funcs.clone();
        for fd in &funcs {
            self.compile_function(fd)?;
        }

        if !entry_stmts.is_empty() {
            let entry_fn = FunctionDecl {
                name: String::from("_entry"),
                params: Vec::new(),
                return_type: Some(HrType::Int),
                body: entry_stmts,
                is_public: true,
                where_clauses: Vec::new(),
                type_params: Vec::new(),
                lifetime_params: Vec::new(),
                span: hr_frontend::span::Span::new(0, 0, 0, 0),
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
            };
            self.compile_function(&entry_fn)?;
        }

        Ok(())
    }

    fn eval_const(&self, expr: &Expr, ty: &HrType) -> HrResult<ConstValue> {
        match (expr, ty) {
            (Expr::IntLit { value, .. }, HrType::Int) => Ok(ConstValue::Int(*value)),
            (Expr::StringLit { value, .. }, HrType::Str) => Ok(ConstValue::Str(value.clone())),
            _ => Err(vec![HrError::new(
                hr_frontend::error::ErrorKind::Runtime,
                "Unsupported constant expression in codegen",
                None,
            )]),
        }
    }

    fn collect_extern_block(&mut self, eb: &ExternBlockDecl) {
        for decl in &eb.declarations {
            self.extern_funcs.insert(
                decl.name.clone(),
                ExternFuncInfo {
                    return_type: decl.return_type.clone(),
                },
            );
        }
    }

    fn compile_function(&mut self, fd: &FunctionDecl) -> HrResult<()> {
        let mut sig = Signature::new(CallConv::SystemV);
        for _param in &fd.params {
            sig.params.push(AbiParam::new(I64));
        }
        if fd.return_type.is_some() {
            sig.returns.push(AbiParam::new(I64));
        }

        let name = UserFuncName::User(UserExternalName::new(0, self.next_ext_name()));
        let mut func = Function::with_name_signature(name, sig);
        let mut func_ctx = FunctionBuilderContext::new();
        let mut builder = FunctionBuilder::new(&mut func, &mut func_ctx);

        let entry_block = builder.create_block();
        builder.append_block_params_for_function_params(entry_block);
        builder.switch_to_block(entry_block);
        builder.seal_block(entry_block);

        // Separate body block so loop back-edges never target the function entry block.
        let body_block = builder.create_block();
        builder.ins().jump(body_block, &[]);
        builder.switch_to_block(body_block);
        builder.seal_block(body_block);

        let addr_taken_vars = ssa_escape::collect_addr_taken_vars(fd);
        let mut fctx = FuncTransCtx::new(
            self,
            &mut builder,
            body_block,
            fd.return_type.clone(),
            addr_taken_vars,
        );

        for (i, param) in fd.params.iter().enumerate() {
            let val = fctx.builder.block_params(entry_block)[i];
            if fctx.addr_taken_vars.contains(&param.name) {
                let slot = fctx.builder.create_sized_stack_slot(StackSlotData::new(
                    StackSlotKind::ExplicitSlot,
                    8,
                    3,
                ));
                let addr = fctx.builder.ins().stack_addr(I64, slot, 0);
                fctx.builder.ins().store(MemFlags::new(), val, addr, 0);
                fctx.local_slots.insert(param.name.clone(), slot);
            }
            fctx.local_types
                .insert(param.name.clone(), param.ty.clone());

            let var = fctx.builder.declare_var(I64);
            fctx.builder.def_var(var, val);
            fctx.locals.insert(param.name.clone(), var);
        }

        let has_return = fd.return_type.is_some();
        let mut returned = false;
        let mut last_expr_val = None;
        for (i, stmt) in fd.body.iter().enumerate() {
            if returned || fctx.is_current_block_filled() {
                break;
            }
            if i + 1 == fd.body.len() && has_return {
                if let Stmt::ExprStmt { expr, .. } = stmt {
                    let expected_ret = fctx.current_return_type.clone();
                    let val = fctx.translate_expr_with_expected(expr, expected_ret.as_ref())?;
                    last_expr_val = Some(val);
                    continue;
                }
            }
            returned = fctx.translate_stmt(stmt, has_return)?;
        }

        if !returned && !fctx.is_current_block_filled() {
            if has_return {
                let ret_val = last_expr_val.unwrap_or_else(|| fctx.builder.ins().iconst(I64, 0));
                fctx.builder.ins().return_(&[ret_val]);
            } else {
                fctx.builder.ins().return_(&[]);
            }
        }

        builder.finalize();

        let mut ctx = Context::for_function(func);
        ctx.verify_if(&*self.isa).map_err(|e| {
            vec![HrError::new(
                hr_frontend::error::ErrorKind::Runtime,
                format!("verify error in '{}': {:?}", fd.name, e),
                None,
            )]
        })?;
        ctx.optimize(&*self.isa, &mut Default::default())
            .map_err(|e| {
                vec![HrError::new(
                    hr_frontend::error::ErrorKind::Runtime,
                    format!("optimize error in '{}': {:?}", fd.name, e),
                    None,
                )]
            })?;

        let result = self
            .isa
            .compile_function(&ctx.func, &ctx.domtree, false, &mut Default::default())
            .map_err(|e| {
                vec![HrError::new(
                    hr_frontend::error::ErrorKind::Runtime,
                    format!("Cranelift compile error in '{}': {:?}", fd.name, e),
                    None,
                )]
            })?;

        let code = result.apply_params(&ctx.func.params);
        let bytes = code.code_buffer().to_vec();
        self.compiled_functions.push((fd.name.clone(), bytes));

        Ok(())
    }
}

pub(crate) fn type_size_and_align(
    ty: &HrType,
    struct_defs: &BTreeMap<String, StructDef>,
) -> (u32, u32) {
    match ty {
        HrType::Bool => (1, 1),
        HrType::Char => (4, 4),
        HrType::Void => (0, 1),
        HrType::Named(name) => {
            if let Some(sd) = struct_defs.get(name) {
                (sd.size, 8)
            } else {
                (8, 8)
            }
        }
        _ => (8, 8),
    }
}

// ---------------------------------------------------------------------------
// Per-function translation context
// ---------------------------------------------------------------------------

pub(crate) struct FuncTransCtx<'a, 'b, 'syms> {
    pub(crate) compiler: &'a mut Compiler<'syms>,
    pub(crate) builder: &'a mut FunctionBuilder<'b>,
    pub(crate) locals: BTreeMap<String, Variable>,
    pub(crate) local_slots: BTreeMap<String, StackSlot>,
    pub(crate) local_types: BTreeMap<String, HrType>,
    pub(crate) addr_taken_vars: BTreeSet<String>,
    pub(crate) current_return_type: Option<HrType>,
    /// Stack of `(break_block, continue_block)` for nested `While`, `Loop`, and `For` loops.
    pub(crate) loop_stack: Vec<(Block, Block)>,
    pub(crate) _entry_block: Block,
}

impl<'a, 'b, 'syms> FuncTransCtx<'a, 'b, 'syms> {
    fn new(
        compiler: &'a mut Compiler<'syms>,
        builder: &'a mut FunctionBuilder<'b>,
        entry_block: Block,
        current_return_type: Option<HrType>,
        addr_taken_vars: BTreeSet<String>,
    ) -> Self {
        Self {
            compiler,
            builder,
            locals: BTreeMap::new(),
            local_slots: BTreeMap::new(),
            local_types: BTreeMap::new(),
            addr_taken_vars,
            current_return_type,
            loop_stack: Vec::new(),
            _entry_block: entry_block,
        }
    }

    #[inline]
    pub(crate) fn is_current_block_filled(&self) -> bool {
        self.builder
            .current_block()
            .is_some_and(|b| self.builder.is_filled(b))
    }
}

pub mod bare_metal_check;
mod desugar;
mod expr_helpers;
mod expr_jit;
mod jit_abi;
mod jit_runtime;
mod ssa_escape;
mod stmt;
#[cfg(all(test, target_arch = "x86_64", unix))]
mod tests;

pub use jit_abi::*;
