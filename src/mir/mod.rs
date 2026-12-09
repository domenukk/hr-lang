//! Shared `#![no_std]` + `alloc` typed SSA/CFG Mid-Level Intermediate Representation (`hr-mir`).
//!
//! Provides a single verified control-flow graph IR between the HR-Lang frontend
//! (`lexer -> parser -> types -> consent -> borrow_checker -> middle`) and downstream
//! backends (64-bit WebAssembly `wasm64`, Cranelift, LLVM, GCC, and textual `--emit-mir`).

pub mod display;
pub mod lower;
pub mod opt;
mod opt_fold;
mod opt_inline;
pub mod verify;
pub mod wasm64;

use alloc::{string::String, vec::Vec};

use crate::{
    ast::{
        types::{HrType, IntKind},
        BinOp, Program, UnaryOp,
    },
    span::Span,
};

/// Internal MIR intrinsic name for deep-cloning a heap array (`rebound(arr)`).
pub(crate) const MIR_FN_ARRAY_CLONE: &str = "__hr_mir_array_clone";
/// Internal MIR intrinsic name for appending an element to a heap array (`yeet arr / val //`).
pub(crate) const MIR_FN_ARRAY_PUSH: &str = "__hr_mir_array_push";
/// Internal MIR intrinsic name for popping the trailing element from a heap array (`withdraw arr //`).
pub(crate) const MIR_FN_ARRAY_POP: &str = "__hr_mir_array_pop";

/// Zero-based index of a [`BasicBlock`] inside a [`MirFunction`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockId(pub usize);

/// Zero-based index of a typed [`MirLocal`] slot inside a [`MirFunction`].
/// Local `0` is always the dedicated return-value place (`_0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalId(pub usize);

/// Arithmetic overflow semantics attached to a MIR program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirOverflowMode {
    Checked,
    Wrapping,
}

/// Typed local variable / parameter / temporary slot in a [`MirFunction`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirLocal {
    pub id: LocalId,
    pub ty: HrType,
    pub mutable: bool,
    pub name: Option<String>,
    pub drop_fn: Option<String>,
}

/// Memory/value place rooted at a local slot with optional field/index/deref projections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirPlace {
    pub local: LocalId,
    pub projections: Vec<MirProjection>,
}

impl MirPlace {
    /// Creates a bare local place with no projections.
    #[inline]
    pub const fn local(local: LocalId) -> Self {
        Self {
            local,
            projections: Vec::new(),
        }
    }
}

/// Single projection step on a [`MirPlace`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MirProjection {
    Field(usize, String),
    Index(LocalId),
    Deref,
}

/// Compile-time typed scalar/string constant in MIR.
#[derive(Debug, Clone, PartialEq)]
pub enum MirConst {
    Int(i64),
    SizedInt { bits: u64, kind: IntKind },
    Float(f64),
    Bool(bool),
    Char(char),
    Str(String),
    Unit,
    FnRef(String),
}

impl MirConst {
    /// Returns the static [`HrType`] of this constant.
    pub fn ty(&self) -> HrType {
        match self {
            Self::Int(_) => HrType::Int,
            Self::SizedInt { kind, .. } => HrType::SizedInt(*kind),
            Self::Float(_) => HrType::Float,
            Self::Bool(_) => HrType::Bool,
            Self::Char(_) => HrType::Char,
            Self::Str(_) => HrType::Str,
            Self::Unit => HrType::Void,
            Self::FnRef(_) => HrType::Function(Vec::new(), alloc::boxed::Box::new(HrType::Int)),
        }
    }
}

/// Input operand to a MIR instruction or terminator.
#[derive(Debug, Clone, PartialEq)]
pub enum MirOperand {
    Copy(MirPlace),
    Move(MirPlace),
    Const(MirConst),
}

/// Aggregate construction kind for [`MirRvalue::Aggregate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MirAggregateKind {
    Tuple,
    Array(HrType),
    Struct(String),
    Enum {
        enum_name: String,
        variant: String,
        tag: u32,
    },
    OptionSome,
    OptionNone,
    ResultOk,
    ResultErr,
    Closure {
        fn_name: String,
    },
}

/// Side-effect-free or value-producing right-hand side assigned to a [`MirPlace`].
#[derive(Debug, Clone, PartialEq)]
pub enum MirRvalue {
    Use(MirOperand),
    BinaryOp {
        op: BinOp,
        lhs: MirOperand,
        rhs: MirOperand,
        ty: HrType,
    },
    UnaryOp {
        op: UnaryOp,
        operand: MirOperand,
        ty: HrType,
    },
    Cast {
        operand: MirOperand,
        from_ty: HrType,
        to_ty: HrType,
    },
    Ref {
        mutable: bool,
        place: MirPlace,
    },
    Len(MirOperand),
    Discriminant(MirOperand),
    Aggregate {
        kind: MirAggregateKind,
        operands: Vec<MirOperand>,
    },
    MemReadU16(MirOperand),
}

/// Non-branching statement inside a [`BasicBlock`].
#[derive(Debug, Clone, PartialEq)]
pub enum MirStmt {
    StorageLive(LocalId),
    StorageDead(LocalId),
    Assign {
        place: MirPlace,
        rvalue: MirRvalue,
    },
    Drop {
        local: LocalId,
        drop_fn: String,
    },
    Print {
        operand: MirOperand,
        ty: HrType,
        stderr: bool,
    },
    MemWriteU16 {
        addr: MirOperand,
        value: MirOperand,
    },
    SlobStep {
        limit: u64,
    },
    Nop,
}

/// Single-exit control-flow terminator of a [`BasicBlock`].
#[derive(Debug, Clone, PartialEq)]
pub enum MirTerminator {
    Goto(BlockId),
    SwitchInt {
        discr: MirOperand,
        targets: Vec<(i64, BlockId)>,
        otherwise: BlockId,
    },
    Call {
        callee: MirOperand,
        args: Vec<MirOperand>,
        dest: MirPlace,
        target: BlockId,
        is_indirect: bool,
    },
    Return,
    Unreachable,
}

/// Straight-line basic block ending in a mandatory [`MirTerminator`].
#[derive(Debug, Clone, PartialEq)]
pub struct BasicBlock {
    pub id: BlockId,
    pub stmts: Vec<MirStmt>,
    pub terminator: MirTerminator,
}

/// Lowered typed CFG function.
#[derive(Debug, Clone, PartialEq)]
pub struct MirFunction {
    pub name: String,
    pub is_public: bool,
    pub param_count: usize,
    pub ret_ty: HrType,
    pub slob_limit: Option<u64>,
    pub locals: Vec<MirLocal>,
    pub blocks: Vec<BasicBlock>,
    pub span: Span,
}

/// Struct field layout descriptor in MIR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirStruct {
    pub name: String,
    pub fields: Vec<(String, HrType)>,
    pub drop_fn: Option<String>,
}

/// Enum descriptor in MIR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirEnum {
    pub name: String,
    pub variants: Vec<(String, Vec<HrType>)>,
}

/// Global constant descriptor in MIR.
#[derive(Debug, Clone, PartialEq)]
pub struct MirGlobal {
    pub name: String,
    pub ty: HrType,
    pub init: MirConst,
}

/// External (`jailbreak`) function prototype in MIR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirExtern {
    pub name: String,
    pub params: Vec<HrType>,
    pub ret_ty: HrType,
}

/// Complete typed CFG MIR module.
#[derive(Debug, Clone, PartialEq)]
pub struct MirProgram {
    pub overflow_mode: MirOverflowMode,
    pub structs: Vec<MirStruct>,
    pub enums: Vec<MirEnum>,
    pub globals: Vec<MirGlobal>,
    pub externs: Vec<MirExtern>,
    pub functions: Vec<MirFunction>,
}

/// Structural or type error detected by [`verify::verify_mir_program`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirError {
    pub function: String,
    pub block: Option<BlockId>,
    pub message: String,
}

impl core::fmt::Display for MirError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.block {
            Some(bb) => write!(
                f,
                "MIR error in {} (bb{}): {}",
                self.function, bb.0, self.message
            ),
            None => write!(f, "MIR error in {}: {}", self.function, self.message),
        }
    }
}

/// Lowers `program` into typed CFG MIR, verifies structural/type invariants, runs CFG
/// optimizations, and re-verifies the optimized MIR before returning it.
pub fn lower_optimize_and_verify(
    program: &Program,
    overflow_mode: MirOverflowMode,
) -> Result<MirProgram, Vec<MirError>> {
    lower_optimize_and_verify_with_fn_rets(program, overflow_mode, &[])
}

/// Lowers, optimizes, and verifies a [`Program`] with pre-declared synthetic function return types
/// (used by the Wasm backend to preserve exact types on `__hr_wasm_gget_*` global accessors).
pub(crate) fn lower_optimize_and_verify_with_fn_rets(
    program: &Program,
    overflow_mode: MirOverflowMode,
    extra_fn_rets: &[(String, HrType)],
) -> Result<MirProgram, Vec<MirError>> {
    let (mut mir, lower_errs) = lower::lower_program_checked(program, overflow_mode, extra_fn_rets);
    if !lower_errs.is_empty() {
        return Err(lower_errs);
    }
    verify::verify_mir_program(&mir)?;
    opt::optimize_mir_program(&mut mir);
    verify::verify_mir_program(&mir)?;
    Ok(mir)
}
