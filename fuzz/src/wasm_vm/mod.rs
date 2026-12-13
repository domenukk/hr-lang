//! Step-bounded pure-Rust reference WebAssembly VM (`i32`, `i64`, `f64`, `br_table`,
//! `call_indirect`) used as the differential execution oracle against
//! `hr_lang::interpreter` and the unified MIR `hr_lang::wasm_codegen` backend.

mod exec;

use wasmparser::{
    BlockType, ElementItems, ElementKind, FuncType, Operator, Parser, Payload, ValType,
};

const WASM_VM_MAX_PAGES: usize = 32;
const WASM_VM_MAX_CALL_DEPTH: usize = 48;

/// Outcome of step-bounded pure-Rust WebAssembly execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WasmEvalOutcome {
    pub return_value: i32,
    pub steps: usize,
    pub i32_overflowed: bool,
}

/// Structured stop reason for [`eval_wasm_i32_export`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WasmEvalError {
    Decode(String),
    MissingExport(String),
    StepBudgetExceeded,
    CallDepthExceeded,
    Trap(&'static str),
    UnsupportedOp(String),
}

#[derive(Debug, Clone, Copy)]
enum VmOp {
    Unreachable,
    Nop,
    Block(usize),
    Loop,
    If(usize),
    Else,
    End,
    Br(u32),
    BrIf(u32),
    BrTable(u32),
    Return,
    Call(u32),
    CallIndirect,
    Drop,
    Select,
    LocalGet(u32),
    LocalSet(u32),
    LocalTee(u32),
    GlobalGet(u32),
    GlobalSet(u32),
    I32Load(u32),
    I32Load8U(u32),
    I32Load16U(u32),
    I32Store(u32),
    I32Store8(u32),
    I32Store16(u32),
    I64Load(u32),
    I64Load8S(u32),
    I64Load8U(u32),
    I64Load16S(u32),
    I64Load16U(u32),
    I64Load32S(u32),
    I64Load32U(u32),
    I64Store(u32),
    I64Store8(u32),
    I64Store16(u32),
    I64Store32(u32),
    MemorySize,
    MemoryGrow,
    MemoryCopy,
    MemoryFill,
    I32Const(i32),
    I64Const(i64),
    F64Const(u64),
    I32Eqz,
    I32Eq,
    I32Ne,
    I32LtS,
    I32LtU,
    I32GtS,
    I32GtU,
    I32LeS,
    I32LeU,
    I32GeS,
    I32GeU,
    I32Add,
    I32Sub,
    I32Mul,
    I32DivS,
    I32DivU,
    I32RemS,
    I32RemU,
    I32And,
    I32Or,
    I32Xor,
    I32Shl,
    I32ShrS,
    I32ShrU,
    I64Eqz,
    I64Eq,
    I64Ne,
    I64LtS,
    I64LtU,
    I64GtS,
    I64GtU,
    I64LeS,
    I64LeU,
    I64GeS,
    I64GeU,
    I64Add,
    I64Sub,
    I64Mul,
    I64DivS,
    I64DivU,
    I64RemS,
    I64RemU,
    I64And,
    I64Or,
    I64Xor,
    I64Shl,
    I64ShrS,
    I64ShrU,
    F64Neg,
    F64Abs,
    F64Sqrt,
    F64Add,
    F64Sub,
    F64Mul,
    F64Div,
    F64Eq,
    F64Ne,
    F64Lt,
    F64Gt,
    F64Le,
    F64Ge,
    I32WrapI64,
    I64ExtendI32S,
    I64ExtendI32U,
    F64ConvertI64S,
    F64ConvertI64U,
    I64TruncF64S,
    I64TruncF64U,
    F64ReinterpretI64,
    I64ReinterpretF64,
}

#[derive(Debug, Clone)]
struct VmFunction {
    param_count: usize,
    return_arity: usize,
    local_count: usize,
    ops: Vec<VmOp>,
    ctrl_spans: Vec<(Option<usize>, usize)>,
    br_tables: Vec<(Vec<u32>, u32)>,
}

#[derive(Debug, Clone, Copy)]
struct VmCtrlFrame {
    br_arity: usize,
    end_arity: usize,
    stack_height: usize,
    br_target_pc: usize,
    end_pc: usize,
}

struct VmModule {
    import_sigs: Vec<(usize, usize)>,
    functions: Vec<VmFunction>,
    globals: Vec<u64>,
    memory: Vec<u8>,
    table: Vec<Option<u32>>,
    exports: Vec<(String, u32)>,
}

struct VmExecState {
    globals: Vec<u64>,
    memory: Vec<u8>,
    steps: usize,
    max_steps: usize,
    i32_overflowed: bool,
}

fn eval_const_u64_init(expr: &wasmparser::ConstExpr<'_>) -> Result<u64, WasmEvalError> {
    let mut rdr = expr.get_operators_reader();
    match rdr
        .read()
        .map_err(|e| WasmEvalError::Decode(e.to_string()))?
    {
        Operator::I32Const { value } => Ok(u64::from(value as u32)),
        Operator::I64Const { value } => Ok(value as u64),
        Operator::F64Const { value } => Ok(value.bits()),
        other => Err(WasmEvalError::UnsupportedOp(format!("{other:?}"))),
    }
}

fn block_arity(bt: BlockType) -> Result<usize, WasmEvalError> {
    match bt {
        BlockType::Empty => Ok(0),
        BlockType::Type(ValType::I32 | ValType::I64 | ValType::F64) => Ok(1),
        other => Err(WasmEvalError::UnsupportedOp(format!("blocktype {other:?}"))),
    }
}

fn decode_vm_op(
    op: &Operator<'_>,
    br_tables: &mut Vec<(Vec<u32>, u32)>,
) -> Result<VmOp, WasmEvalError> {
    Ok(match *op {
        Operator::Nop => VmOp::Nop,
        Operator::Block { blockty } => VmOp::Block(block_arity(blockty)?),
        Operator::Loop { .. } => VmOp::Loop,
        Operator::If { blockty } => VmOp::If(block_arity(blockty)?),
        Operator::Else => VmOp::Else,
        Operator::End => VmOp::End,
        Operator::Br { relative_depth } => VmOp::Br(relative_depth),
        Operator::BrIf { relative_depth } => VmOp::BrIf(relative_depth),
        Operator::BrTable { ref targets } => {
            let mut tbl = Vec::new();
            for target_res in targets.targets() {
                tbl.push(target_res.map_err(|e| WasmEvalError::Decode(e.to_string()))?);
            }
            let idx = br_tables.len() as u32;
            br_tables.push((tbl, targets.default()));
            VmOp::BrTable(idx)
        }
        Operator::Return => VmOp::Return,
        Operator::Call { function_index } => VmOp::Call(function_index),
        Operator::CallIndirect { .. } => VmOp::CallIndirect,
        Operator::Unreachable => VmOp::Unreachable,
        Operator::Drop => VmOp::Drop,
        Operator::Select => VmOp::Select,
        Operator::LocalGet { local_index } => VmOp::LocalGet(local_index),
        Operator::LocalSet { local_index } => VmOp::LocalSet(local_index),
        Operator::LocalTee { local_index } => VmOp::LocalTee(local_index),
        Operator::GlobalGet { global_index } => VmOp::GlobalGet(global_index),
        Operator::GlobalSet { global_index } => VmOp::GlobalSet(global_index),
        Operator::I32Load { memarg } => VmOp::I32Load(memarg.offset as u32),
        Operator::I32Load8U { memarg } => VmOp::I32Load8U(memarg.offset as u32),
        Operator::I32Load16U { memarg } => VmOp::I32Load16U(memarg.offset as u32),
        Operator::I32Store { memarg } => VmOp::I32Store(memarg.offset as u32),
        Operator::I32Store8 { memarg } => VmOp::I32Store8(memarg.offset as u32),
        Operator::I32Store16 { memarg } => VmOp::I32Store16(memarg.offset as u32),
        Operator::I64Load { memarg } => VmOp::I64Load(memarg.offset as u32),
        Operator::I64Load8S { memarg } => VmOp::I64Load8S(memarg.offset as u32),
        Operator::I64Load8U { memarg } => VmOp::I64Load8U(memarg.offset as u32),
        Operator::I64Load16S { memarg } => VmOp::I64Load16S(memarg.offset as u32),
        Operator::I64Load16U { memarg } => VmOp::I64Load16U(memarg.offset as u32),
        Operator::I64Load32S { memarg } => VmOp::I64Load32S(memarg.offset as u32),
        Operator::I64Load32U { memarg } => VmOp::I64Load32U(memarg.offset as u32),
        Operator::I64Store { memarg } => VmOp::I64Store(memarg.offset as u32),
        Operator::I64Store8 { memarg } => VmOp::I64Store8(memarg.offset as u32),
        Operator::I64Store16 { memarg } => VmOp::I64Store16(memarg.offset as u32),
        Operator::I64Store32 { memarg } => VmOp::I64Store32(memarg.offset as u32),
        Operator::MemorySize { .. } => VmOp::MemorySize,
        Operator::MemoryGrow { .. } => VmOp::MemoryGrow,
        Operator::MemoryCopy { .. } => VmOp::MemoryCopy,
        Operator::MemoryFill { .. } => VmOp::MemoryFill,
        Operator::I32Const { value } => VmOp::I32Const(value),
        Operator::I64Const { value } => VmOp::I64Const(value),
        Operator::F64Const { value } => VmOp::F64Const(value.bits()),
        Operator::I32Eqz => VmOp::I32Eqz,
        Operator::I32Eq => VmOp::I32Eq,
        Operator::I32Ne => VmOp::I32Ne,
        Operator::I32LtS => VmOp::I32LtS,
        Operator::I32LtU => VmOp::I32LtU,
        Operator::I32GtS => VmOp::I32GtS,
        Operator::I32GtU => VmOp::I32GtU,
        Operator::I32LeS => VmOp::I32LeS,
        Operator::I32LeU => VmOp::I32LeU,
        Operator::I32GeS => VmOp::I32GeS,
        Operator::I32GeU => VmOp::I32GeU,
        Operator::I32Add => VmOp::I32Add,
        Operator::I32Sub => VmOp::I32Sub,
        Operator::I32Mul => VmOp::I32Mul,
        Operator::I32DivS => VmOp::I32DivS,
        Operator::I32DivU => VmOp::I32DivU,
        Operator::I32RemS => VmOp::I32RemS,
        Operator::I32RemU => VmOp::I32RemU,
        Operator::I32And => VmOp::I32And,
        Operator::I32Or => VmOp::I32Or,
        Operator::I32Xor => VmOp::I32Xor,
        Operator::I32Shl => VmOp::I32Shl,
        Operator::I32ShrS => VmOp::I32ShrS,
        Operator::I32ShrU => VmOp::I32ShrU,
        Operator::I64Eqz => VmOp::I64Eqz,
        Operator::I64Eq => VmOp::I64Eq,
        Operator::I64Ne => VmOp::I64Ne,
        Operator::I64LtS => VmOp::I64LtS,
        Operator::I64LtU => VmOp::I64LtU,
        Operator::I64GtS => VmOp::I64GtS,
        Operator::I64GtU => VmOp::I64GtU,
        Operator::I64LeS => VmOp::I64LeS,
        Operator::I64LeU => VmOp::I64LeU,
        Operator::I64GeS => VmOp::I64GeS,
        Operator::I64GeU => VmOp::I64GeU,
        Operator::I64Add => VmOp::I64Add,
        Operator::I64Sub => VmOp::I64Sub,
        Operator::I64Mul => VmOp::I64Mul,
        Operator::I64DivS => VmOp::I64DivS,
        Operator::I64DivU => VmOp::I64DivU,
        Operator::I64RemS => VmOp::I64RemS,
        Operator::I64RemU => VmOp::I64RemU,
        Operator::I64And => VmOp::I64And,
        Operator::I64Or => VmOp::I64Or,
        Operator::I64Xor => VmOp::I64Xor,
        Operator::I64Shl => VmOp::I64Shl,
        Operator::I64ShrS => VmOp::I64ShrS,
        Operator::I64ShrU => VmOp::I64ShrU,
        Operator::F64Neg => VmOp::F64Neg,
        Operator::F64Abs => VmOp::F64Abs,
        Operator::F64Sqrt => VmOp::F64Sqrt,
        Operator::F64Add => VmOp::F64Add,
        Operator::F64Sub => VmOp::F64Sub,
        Operator::F64Mul => VmOp::F64Mul,
        Operator::F64Div => VmOp::F64Div,
        Operator::F64Eq => VmOp::F64Eq,
        Operator::F64Ne => VmOp::F64Ne,
        Operator::F64Lt => VmOp::F64Lt,
        Operator::F64Gt => VmOp::F64Gt,
        Operator::F64Le => VmOp::F64Le,
        Operator::F64Ge => VmOp::F64Ge,
        Operator::I32WrapI64 => VmOp::I32WrapI64,
        Operator::I64ExtendI32S => VmOp::I64ExtendI32S,
        Operator::I64ExtendI32U => VmOp::I64ExtendI32U,
        Operator::F64ConvertI64S => VmOp::F64ConvertI64S,
        Operator::F64ConvertI64U => VmOp::F64ConvertI64U,
        Operator::I64TruncF64S => VmOp::I64TruncF64S,
        Operator::I64TruncF64U => VmOp::I64TruncF64U,
        Operator::F64ReinterpretI64 => VmOp::F64ReinterpretI64,
        Operator::I64ReinterpretF64 => VmOp::I64ReinterpretF64,
        ref other => return Err(WasmEvalError::UnsupportedOp(format!("{other:?}"))),
    })
}

fn decode_vm_function(
    body: &wasmparser::FunctionBody<'_>,
    param_count: usize,
    return_arity: usize,
) -> Result<VmFunction, WasmEvalError> {
    let mut extra_locals = 0usize;
    let locals_rdr = body
        .get_locals_reader()
        .map_err(|e| WasmEvalError::Decode(e.to_string()))?;
    for decl in locals_rdr {
        let (cnt, _) = decl.map_err(|e| WasmEvalError::Decode(e.to_string()))?;
        extra_locals = extra_locals.saturating_add(cnt as usize);
    }
    let ops_rdr = body
        .get_operators_reader()
        .map_err(|e| WasmEvalError::Decode(e.to_string()))?;
    let mut ops = Vec::new();
    let mut br_tables = Vec::new();
    for op_res in ops_rdr {
        let op = op_res.map_err(|e| WasmEvalError::Decode(e.to_string()))?;
        ops.push(decode_vm_op(&op, &mut br_tables)?);
    }
    let mut ctrl_spans = vec![(None, 0usize); ops.len()];
    let mut open_stack: Vec<(usize, Option<usize>)> = Vec::new();
    for (pc, op) in ops.iter().enumerate() {
        match op {
            VmOp::Block(_) | VmOp::Loop | VmOp::If(_) => open_stack.push((pc, None)),
            VmOp::Else => {
                if let Some(top) = open_stack.last_mut() {
                    top.1 = Some(pc);
                }
            }
            VmOp::End => {
                if let Some((open_pc, else_pc)) = open_stack.pop() {
                    ctrl_spans[open_pc] = (else_pc, pc);
                }
            }
            _ => {}
        }
    }
    Ok(VmFunction {
        param_count,
        return_arity,
        local_count: param_count + extra_locals,
        ops,
        ctrl_spans,
        br_tables,
    })
}

fn parse_vm_module(wasm_bytes: &[u8]) -> Result<VmModule, WasmEvalError> {
    let mut types: Vec<FuncType> = Vec::new();
    let mut import_sigs: Vec<(usize, usize)> = Vec::new();
    let mut func_type_idxs: Vec<u32> = Vec::new();
    let mut globals: Vec<u64> = Vec::new();
    let mut mem_pages: usize = 1;
    let mut exports: Vec<(String, u32)> = Vec::new();
    let mut bodies: Vec<wasmparser::FunctionBody<'_>> = Vec::new();
    let mut data_inits: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut table: Vec<Option<u32>> = Vec::new();

    for payload_res in Parser::new(0).parse_all(wasm_bytes) {
        let payload = payload_res.map_err(|e| WasmEvalError::Decode(e.to_string()))?;
        match payload {
            Payload::TypeSection(rdr) => {
                for rec in rdr {
                    let rec = rec.map_err(|e| WasmEvalError::Decode(e.to_string()))?;
                    for sub in rec.into_types() {
                        if let wasmparser::CompositeInnerType::Func(ft) = sub.composite_type.inner {
                            types.push(ft);
                        }
                    }
                }
            }
            Payload::ImportSection(rdr) => {
                for imp in rdr.into_imports() {
                    let imp = imp.map_err(|e| WasmEvalError::Decode(e.to_string()))?;
                    if let wasmparser::TypeRef::Func(tidx) = imp.ty {
                        let ft = types
                            .get(tidx as usize)
                            .ok_or_else(|| WasmEvalError::Decode(String::from("bad import sig")))?;
                        import_sigs.push((ft.params().len(), ft.results().len()));
                    }
                }
            }
            Payload::FunctionSection(rdr) => {
                for tidx in rdr {
                    func_type_idxs.push(tidx.map_err(|e| WasmEvalError::Decode(e.to_string()))?);
                }
            }
            Payload::MemorySection(rdr) => {
                for mem in rdr {
                    let m = mem.map_err(|e| WasmEvalError::Decode(e.to_string()))?;
                    mem_pages = (m.initial as usize).clamp(1, WASM_VM_MAX_PAGES);
                }
            }
            Payload::GlobalSection(rdr) => {
                for glob in rdr {
                    let g = glob.map_err(|e| WasmEvalError::Decode(e.to_string()))?;
                    globals.push(eval_const_u64_init(&g.init_expr)?);
                }
            }
            Payload::ExportSection(rdr) => {
                for exp in rdr {
                    let e = exp.map_err(|err| WasmEvalError::Decode(err.to_string()))?;
                    if matches!(e.kind, wasmparser::ExternalKind::Func) {
                        exports.push((String::from(e.name), e.index));
                    }
                }
            }
            Payload::ElementSection(rdr) => {
                for elem in rdr {
                    let e = elem.map_err(|err| WasmEvalError::Decode(err.to_string()))?;
                    if let ElementKind::Active { offset_expr, .. } = e.kind {
                        let base = (eval_const_u64_init(&offset_expr)? as u32) as usize;
                        if let ElementItems::Functions(fn_rdr) = e.items {
                            for (i, f_res) in fn_rdr.into_iter().enumerate() {
                                let fidx =
                                    f_res.map_err(|err| WasmEvalError::Decode(err.to_string()))?;
                                let slot = base + i;
                                if slot < 4096 {
                                    if table.len() <= slot {
                                        table.resize(slot + 1, None);
                                    }
                                    table[slot] = Some(fidx);
                                }
                            }
                        }
                    }
                }
            }
            Payload::CodeSectionEntry(body) => bodies.push(body),
            Payload::DataSection(rdr) => {
                for seg in rdr {
                    let s = seg.map_err(|e| WasmEvalError::Decode(e.to_string()))?;
                    if let wasmparser::DataKind::Active { offset_expr, .. } = s.kind {
                        let off = (eval_const_u64_init(&offset_expr)? as u32) as usize;
                        data_inits.push((off, s.data.to_vec()));
                    }
                }
            }
            _ => {}
        }
    }

    let mut memory = vec![0u8; mem_pages * 65_536];
    for (off, bytes) in data_inits {
        if let Some(end) = off.checked_add(bytes.len()) {
            if end <= memory.len() {
                memory[off..end].copy_from_slice(&bytes);
            }
        }
    }
    let mut functions = Vec::with_capacity(bodies.len());
    for (idx, body) in bodies.iter().enumerate() {
        let tidx = match func_type_idxs.get(idx) {
            Some(&t) => t as usize,
            None => {
                return Err(WasmEvalError::Decode(format!(
                    "missing type index for function {idx}"
                )));
            }
        };
        let (params, return_arity) = types
            .get(tidx)
            .map_or((0, 0), |ft| (ft.params().len(), ft.results().len()));
        functions.push(decode_vm_function(body, params, return_arity)?);
    }
    Ok(VmModule {
        import_sigs,
        functions,
        globals,
        memory,
        table,
        exports,
    })
}

/// Evaluates an exported zero-argument `() -> i32` function inside `wasm_bytes`.
pub fn eval_wasm_i32_export(
    wasm_bytes: &[u8],
    export_name: &str,
    max_steps: usize,
) -> Result<WasmEvalOutcome, WasmEvalError> {
    let module = parse_vm_module(wasm_bytes)?;
    let &(_, func_idx) = module
        .exports
        .iter()
        .find(|(name, _)| name == export_name)
        .ok_or_else(|| WasmEvalError::MissingExport(String::from(export_name)))?;
    let mut state = VmExecState {
        globals: module.globals.clone(),
        memory: module.memory.clone(),
        steps: 0,
        max_steps,
        i32_overflowed: false,
    };
    let return_value = exec::exec_vm_call(&module, func_idx, &[], 0, &mut state)? as i32;
    Ok(WasmEvalOutcome {
        return_value,
        steps: state.steps,
        i32_overflowed: state.i32_overflowed,
    })
}
