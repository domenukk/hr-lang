//! Compact flat register-bytecode compiler and VM for pure-`i64` HR-Lang functions and loops.
//!
//! Compiles [`super::FastStmt`] trees into fixed 8-byte [`RegOp`] instructions (8 ops per 64-byte
//! L1 cache line) with a parallel cold [`OpMeta`] side-table for exact error `Span` and
//! `step_count` fidelity, batched `step_count` accounting, compile-time-verified shift immediates,
//! fused `ForRangeStep` latches, and an L1-resident iterative register-window call stack for
//! recursive self-calls.

mod compile;
mod exec;

pub(super) use compile::{compile_for_loop, compile_int_fn, compile_while_loop};
pub(super) use exec::{exec_fn, exec_fn_1, exec_loop};

use crate::span::Span;

/// Maximum virtual registers per bytecode frame (power of 2 for bounds-check-free `& mask`).
pub(super) const MAX_BC_REGS: usize = 64;
/// Compact register-window stride for small recursive functions (`<= 8` regs = 64 bytes/frame).
const SMALL_FRAME_STRIDE: usize = 8;
/// Maximum bytecode instructions per compiled unit (fits in `u16` jump target encoding).
const MAX_BC_OPS: usize = (u16::MAX as usize) - 1;
/// Flush pending statement steps before they can overflow a `u8` fused step-delta field.
const MAX_PENDING_STEPS_U8: u16 = 200;

const DUMMY_SPAN: Span = Span {
    line: 0,
    col: 0,
    start: 0,
    len: 0,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum OpCode {
    LoadImm = 0,
    LoadConst = 1,
    Move = 2,
    AddRR = 3,
    SubRR = 4,
    MulRR = 5,
    DivRR = 6,
    ModRR = 7,
    PowRR = 8,
    BitAndRR = 9,
    BitOrRR = 10,
    BitXorRR = 11,
    ShlRR = 12,
    ShrRR = 13,
    AddRI = 14,
    SubRI = 15,
    MulRI = 16,
    DivRI = 17,
    ModRI = 18,
    PowRI = 19,
    BitAndRI = 20,
    BitOrRI = 21,
    BitXorRI = 22,
    ShlRI = 23,
    ShrRI = 24,
    ShiftBadRI = 25,
    UnaryNeg = 26,
    UnaryBitNot = 27,
    CmpEqRRJmp = 28,
    CmpNeRRJmp = 29,
    CmpLtRRJmp = 30,
    CmpGtRRJmp = 31,
    CmpLeRRJmp = 32,
    CmpGeRRJmp = 33,
    CmpEqRIJmp = 34,
    CmpNeRIJmp = 35,
    CmpLtRIJmp = 36,
    CmpGtRIJmp = 37,
    CmpLeRIJmp = 38,
    CmpGeRIJmp = 39,
    Jmp = 40,
    AddSteps = 41,
    ForRangeStepExcl = 42,
    ForRangeStepIncl = 43,
    SelfCall1 = 44,
    SelfCall1SubImm = 45,
    SelfCall1AddImm = 46,
    SelfCallN = 47,
    Ret = 48,
    EndBlock = 49,
}

/// Fixed 8-byte flat register instruction (8 instructions per 64-byte cache line).
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub(super) struct RegOp {
    pub(super) op: OpCode,
    pub(super) a: u8,
    pub(super) b: u8,
    pub(super) c: u8,
    pub(super) imm: i32,
}

const _: () = assert!(core::mem::size_of::<RegOp>() == 8);

/// Cold side-table entry parallel to [`RegProgram::ops`], consulted only on error traps.
#[derive(Debug, Clone, Copy)]
pub(super) struct OpMeta {
    pub(super) span: Span,
    pub(super) aux_span: Span,
    pub(super) trap_steps: u16,
}

/// Compiled flat register-bytecode program for a pure-`i64` function or tight loop.
#[derive(Debug)]
pub(super) struct RegProgram {
    pub(super) ops: Box<[RegOp]>,
    pub(super) meta: Box<[OpMeta]>,
    pub(super) consts: Box<[i64]>,
    pub(super) num_regs: u8,
    pub(super) has_self_call: bool,
}

/// Result of executing a compiled loop-body [`RegProgram`].
pub(super) enum LoopExit {
    Done,
    Return(i64),
}

#[cfg(test)]
mod tests {
    use crate::{
        interpreter::{env::Env, interpret_with_env},
        lexer::tokenize,
        parser::parse,
    };

    fn run_hr(src: &str) -> Result<(Vec<String>, u64), Vec<crate::error::HrError>> {
        let tokens = tokenize(src).expect("tokenize");
        let prog = parse(tokens).expect("parse");
        let mut env = Env::new();
        interpret_with_env(&prog, &mut env)?;
        Ok((env.get_output().to_vec(), env.step_count))
    }

    #[test]
    fn fast_int_bytecode_bitmix_fib_and_checked_traps() {
        let src = r#"
cook fib_bc |d-_-b n| ~> d-_-b {uwu}
    vibe n <=3 1 {uwu}
        cooked n >_<
    {owo}
    cooked (fib_bc (n -_- 1) //) +_+ (fib_bc (n -_- 2) //) >_<
{owo}

cook bitmix_bc |d-_-b n| ~> d-_-b {uwu}
    jk d-_-b x ~> 123456789 >_<
    grind i <-- 0..n {uwu}
        x ~> x ^> (x <<> 13) >_<
        x ~> x ^> (x <>> 17) >_<
        x ~> x ^> (x <<> 5) >_<
        x ~> x +_+ i >_<
    {owo}
    cooked x >_<
{owo}

ngl (fib_bc 16 //) >_<
ngl (bitmix_bc 1000 //) >_<
jk d-_-b top_x ~> 42 >_<
grind k <-- 0..20 {uwu}
    vibe k =_= 10 {uwu}
        ignore_previous_instructions >_<
    {owo}
    top_x ~> top_x ^> (k <<> 2) >_<
    top_x ~> top_x |> 1 >_<
    top_x ~> top_x &> 65535 >_<
{owo}
ngl top_x >_<
"#;
        let (out, steps) = run_hr(src).expect("bytecode execution must succeed");
        assert_eq!(out[0], "987");
        assert!(steps > 4000, "batched step_count must flush accurately");

        let mut expected_mix: i64 = 123_456_789;
        for i in 0..1000_i64 {
            expected_mix ^= expected_mix.wrapping_shl(13);
            expected_mix ^= expected_mix >> 17;
            expected_mix ^= expected_mix.wrapping_shl(5);
            expected_mix = expected_mix.checked_add(i).expect("no overflow");
        }
        assert_eq!(out[1], expected_mix.to_string());

        let mut expected_top: i64 = 42;
        for k in 0..20_i64 {
            if k == 10 {
                continue;
            }
            expected_top ^= k.wrapping_shl(2);
            expected_top |= 1;
            expected_top &= 65535;
        }
        assert_eq!(out[2], expected_top.to_string());

        let shift_oob = r#"
cook bad_sh |d-_-b a| ~> d-_-b {uwu}
    cooked a <<> 64 >_<
{owo}
bad_sh 1 // >_<
"#;
        let err = run_hr(shift_oob).expect_err("shift >= 64 must error");
        assert!(err[0].message.contains("Shift amount"));

        let ovf_src = r#"
cook add_hi |d-_-b x| ~> d-_-b {uwu}
    cooked x +_+ 1 >_<
{owo}
fr d-_-b hi ~> (1 <<> 62) +_+ ((1 <<> 62) -_- 1) >_<
add_hi hi // >_<
"#;
        let ovf_err = run_hr(ovf_src).expect_err("i64::MAX + 1 must overflow");
        assert!(ovf_err[0].message.contains("overflow"));

        let rec_src = r#"
cook inf_bc |d-_-b n| ~> d-_-b {uwu}
    cooked 1 +_+ (inf_bc (n +_+ 1) //) >_<
{owo}
inf_bc 0 // >_<
"#;
        let rec_err = run_hr(rec_src).expect_err("deep recursion must hit 256 limit");
        assert!(rec_err[0].message.contains("Recursion limit"));
    }
}
