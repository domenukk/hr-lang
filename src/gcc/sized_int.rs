//! Fixed-width signed & unsigned integer (`HrType::SizedInt`) lowering for `libgccjit`.

use crate::{
    ast::{types::IntKind, BinOp},
    error::HrError,
    gcc::{
        ffi::{GccJitBinaryOp, GccJitComparison, GccJitFunction, GccJitRValue},
        GccCodegen, GccVal, GccValKind,
    },
};

#[inline]
fn resolve_alias_local(
    cg: &GccCodegen,
    mut ty: crate::ast::types::HrType,
) -> crate::ast::types::HrType {
    for _ in 0..32 {
        if let crate::ast::types::HrType::Named(ref name) = ty {
            if let Some(target) = cg.type_aliases.get(name) {
                ty = target.clone();
                continue;
            }
        }
        break;
    }
    ty
}

#[inline]
fn cast_i64_to_u64(cg: &GccCodegen, rv: *mut GccJitRValue) -> *mut GccJitRValue {
    unsafe { (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), rv, cg.u64_ty) }
}

#[inline]
fn cast_u64_to_i64(cg: &GccCodegen, rv: *mut GccJitRValue) -> *mut GccJitRValue {
    unsafe { (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), rv, cg.i64_ty) }
}

/// Selects the `IntKind` for binary operations (`Shl`/`Shr` use solely the LHS type).
pub(crate) fn pick_gcc_sized_int_kind(
    cg: &GccCodegen,
    op: BinOp,
    lhs_ty: Option<crate::ast::types::HrType>,
    rhs_ty: Option<crate::ast::types::HrType>,
) -> Option<IntKind> {
    let lhs_kind = lhs_ty.and_then(|t| resolve_alias_local(cg, t).sized_int_kind());
    if matches!(op, BinOp::Shl | BinOp::Shr) {
        lhs_kind
    } else {
        lhs_kind.or_else(|| rhs_ty.and_then(|t| resolve_alias_local(cg, t).sized_int_kind()))
    }
}

/// Normalizes a 64-bit `i64` rvalue to `kind`'s exact bit width and signedness.
pub(crate) fn normalize_gcc_sized_int(
    cg: &GccCodegen,
    val: *mut GccJitRValue,
    kind: IntKind,
) -> *mut GccJitRValue {
    let u = cast_i64_to_u64(cg, val);
    match kind {
        IntKind::U8 | IntKind::U16 | IntKind::U32 => {
            let mask = cast_i64_to_u64(cg, cg.const_i64(kind.mask_u64() as i64));
            cast_u64_to_i64(
                cg,
                cg.new_binary_op(GccJitBinaryOp::BitwiseAnd, cg.u64_ty, u, mask),
            )
        }
        IntKind::I8 | IntKind::I16 | IntKind::I32 => {
            let shift_bits = i64::from(64 - kind.bit_width());
            let sh_u = cast_i64_to_u64(cg, cg.const_i64(shift_bits));
            let shl = cast_u64_to_i64(
                cg,
                cg.new_binary_op(GccJitBinaryOp::LShift, cg.u64_ty, u, sh_u),
            );
            cg.new_binary_op(
                GccJitBinaryOp::RShift,
                cg.i64_ty,
                shl,
                cg.const_i64(shift_bits),
            )
        }
        IntKind::U64 | IntKind::Usize => val,
    }
}

/// Compiles binary ops where either operand has `HrType::SizedInt(kind)`.
pub(crate) fn compile_gcc_sized_binop(
    cg: &mut GccCodegen,
    li_raw: *mut GccJitRValue,
    op: BinOp,
    ri_raw: *mut GccJitRValue,
    kind: IntKind,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let li = normalize_gcc_sized_int(cg, li_raw, kind);
    let ri = if matches!(op, BinOp::Shl | BinOp::Shr) {
        ri_raw
    } else {
        normalize_gcc_sized_int(cg, ri_raw, kind)
    };
    let lu = cast_i64_to_u64(cg, li);
    let ru = cast_i64_to_u64(cg, ri);
    let unsigned = !kind.is_signed();

    let mk_int = |rv: *mut GccJitRValue| GccVal {
        rval: normalize_gcc_sized_int(cg, rv, kind),
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    };
    let mk_bool = |rv: *mut GccJitRValue| GccVal {
        rval: rv,
        ty: cg.bool_ty,
        kind: GccValKind::Bool,
    };

    match op {
        BinOp::Add => Ok(mk_int(cast_u64_to_i64(
            cg,
            cg.new_binary_op(GccJitBinaryOp::Plus, cg.u64_ty, lu, ru),
        ))),
        BinOp::Sub => Ok(mk_int(cast_u64_to_i64(
            cg,
            cg.new_binary_op(GccJitBinaryOp::Minus, cg.u64_ty, lu, ru),
        ))),
        BinOp::Mul => Ok(mk_int(cast_u64_to_i64(
            cg,
            cg.new_binary_op(GccJitBinaryOp::Mult, cg.u64_ty, lu, ru),
        ))),
        BinOp::BitAnd => Ok(mk_int(cast_u64_to_i64(
            cg,
            cg.new_binary_op(GccJitBinaryOp::BitwiseAnd, cg.u64_ty, lu, ru),
        ))),
        BinOp::BitOr => Ok(mk_int(cast_u64_to_i64(
            cg,
            cg.new_binary_op(GccJitBinaryOp::BitwiseOr, cg.u64_ty, lu, ru),
        ))),
        BinOp::BitXor => Ok(mk_int(cast_u64_to_i64(
            cg,
            cg.new_binary_op(GccJitBinaryOp::BitwiseXor, cg.u64_ty, lu, ru),
        ))),
        BinOp::Shl => {
            let mask = cast_i64_to_u64(cg, cg.const_i64(i64::from(kind.bit_width() - 1)));
            let amt = cg.new_binary_op(GccJitBinaryOp::BitwiseAnd, cg.u64_ty, ru, mask);
            Ok(mk_int(cast_u64_to_i64(
                cg,
                cg.new_binary_op(GccJitBinaryOp::LShift, cg.u64_ty, lu, amt),
            )))
        }
        BinOp::Shr => {
            let mask_i = cg.const_i64(i64::from(kind.bit_width() - 1));
            if unsigned {
                let amt_u = cg.new_binary_op(
                    GccJitBinaryOp::BitwiseAnd,
                    cg.u64_ty,
                    ru,
                    cast_i64_to_u64(cg, mask_i),
                );
                Ok(mk_int(cast_u64_to_i64(
                    cg,
                    cg.new_binary_op(GccJitBinaryOp::RShift, cg.u64_ty, lu, amt_u),
                )))
            } else {
                let amt_i = cg.new_binary_op(GccJitBinaryOp::BitwiseAnd, cg.i64_ty, ri, mask_i);
                Ok(mk_int(cg.new_binary_op(
                    GccJitBinaryOp::RShift,
                    cg.i64_ty,
                    li,
                    amt_i,
                )))
            }
        }
        BinOp::Div | BinOp::Mod => {
            let is_mod = op == BinOp::Mod;
            if unsigned {
                let lhs_loc = cg.new_local(func, cg.u64_ty, &cg.unique_name("udiv_lhs"));
                let rhs_loc = cg.new_local(func, cg.u64_ty, &cg.unique_name("udiv_rhs"));
                cg.emit_assign(lhs_loc, lu);
                cg.emit_assign(rhs_loc, ru);

                if cg.target != crate::gcc::GccTargetArch::M68k
                    && cg.functions.contains_key("hr_zero_div_panic")
                {
                    let is_zero = cg.new_comparison(
                        GccJitComparison::Eq,
                        cg.lvalue_as_rvalue(rhs_loc),
                        cast_i64_to_u64(cg, cg.const_i64(0)),
                    );
                    let panic_bb = cg.new_block(func, &cg.unique_name("udiv_zero"));
                    let ok_bb = cg.new_block(func, &cg.unique_name("udiv_ok"));
                    cg.emit_cond_br(is_zero, panic_bb, ok_bb);
                    cg.position_at(panic_bb);
                    cg.emit_void_call("hr_zero_div_panic", &[])?;
                    cg.emit_jump(ok_bb);
                    cg.position_at(ok_bb);
                }

                let gop = if is_mod {
                    GccJitBinaryOp::Modulo
                } else {
                    GccJitBinaryOp::Divide
                };
                let raw = cast_u64_to_i64(
                    cg,
                    cg.new_binary_op(
                        gop,
                        cg.u64_ty,
                        cg.lvalue_as_rvalue(lhs_loc),
                        cg.lvalue_as_rvalue(rhs_loc),
                    ),
                );
                Ok(GccVal {
                    rval: normalize_gcc_sized_int(cg, raw, kind),
                    ty: cg.i64_ty,
                    kind: GccValKind::Int,
                })
            } else {
                let res = crate::gcc::expr::compile_checked_int_div_mod(cg, li, ri, is_mod, func)?;
                Ok(GccVal {
                    rval: normalize_gcc_sized_int(cg, res.rval, kind),
                    ty: cg.i64_ty,
                    kind: GccValKind::Int,
                })
            }
        }
        BinOp::Eq => Ok(mk_bool(cg.new_comparison(GccJitComparison::Eq, lu, ru))),
        BinOp::Ne => Ok(mk_bool(cg.new_comparison(GccJitComparison::Ne, lu, ru))),
        BinOp::Lt => Ok(mk_bool(if unsigned {
            cg.new_comparison(GccJitComparison::Lt, lu, ru)
        } else {
            cg.new_comparison(GccJitComparison::Lt, li, ri)
        })),
        BinOp::Le => Ok(mk_bool(if unsigned {
            cg.new_comparison(GccJitComparison::Le, lu, ru)
        } else {
            cg.new_comparison(GccJitComparison::Le, li, ri)
        })),
        BinOp::Gt => Ok(mk_bool(if unsigned {
            cg.new_comparison(GccJitComparison::Gt, lu, ru)
        } else {
            cg.new_comparison(GccJitComparison::Gt, li, ri)
        })),
        BinOp::Ge => Ok(mk_bool(if unsigned {
            cg.new_comparison(GccJitComparison::Ge, lu, ru)
        } else {
            cg.new_comparison(GccJitComparison::Ge, li, ri)
        })),
        BinOp::Pow => {
            let pow_rv = cg.emit_call("hr_math_pow_int", &[li, ri])?;
            Ok(GccVal {
                rval: normalize_gcc_sized_int(cg, pow_rv, kind),
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
        _ => Err(vec![HrError::new(
            crate::error::ErrorKind::Io,
            format!("Unsupported GCC sized integer op: {op:?}"),
            None,
        )]),
    }
}

/// Compiles `val ~~~> SizedInt(kind)` in `libgccjit`.
pub(crate) fn compile_gcc_cast_sized_int(
    cg: &mut GccCodegen,
    val: GccVal,
    kind: IntKind,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let raw = if val.kind == GccValKind::Str && cg.target != crate::gcc::GccTargetArch::M68k {
        let fn_name = if kind.is_signed() {
            "hr_str_to_int"
        } else {
            "hr_str_to_uint"
        };
        if cg.functions.contains_key(fn_name) {
            cg.emit_call(fn_name, &[val.rval])?
        } else {
            cg.coerce_to_i64(val)
        }
    } else if val.kind == GccValKind::Float {
        if kind.is_signed() {
            crate::gcc::fast_array::emit_gcc_fptosi_sat_i64(cg, val.rval, func)
        } else {
            cast_u64_to_i64(cg, unsafe {
                (cg.lib.gcc_jit_context_new_cast)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    val.rval,
                    cg.u64_ty,
                )
            })
        }
    } else {
        cg.coerce_to_i64(val)
    };
    Ok(GccVal {
        rval: normalize_gcc_sized_int(cg, raw, kind),
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        gcc::{compile_to_asm, jit_call, GccOptLevel, GccTargetArch},
        lexer::tokenize,
        parser::parse,
    };

    #[test]
    fn test_gcc_shift_i64_by_sized_int_and_unsigned_zero_div_guard() {
        match crate::gcc::ffi::LibGccJit::get() {
            Ok(_jit) => {}
            Err(_missing) => return,
        }
        let src = r#"
cook shift_gcc || ~> d-_-b {uwu}
    fr d-_-b s1 ~> 1000 <<> (2 ~~~> u8) >_<
    fr d-_-b s2 ~> 4000 <>> (2 ~~~> u8) >_<
    fr u8 s3 ~> (1 ~~~> u8) <<> 7 >_<
    fr u64 max_u ~> 18446744073709551615 >_<
    vibe (s1 =_= 4000) &&> (s2 =_= 1000) &&> (s3 =_= 128) &&> (1 <3 max_u) {uwu}
        cooked s1 >_<
    {owo}
    cooked 0 >_<
{owo}
"#;
        let prog = parse(tokenize(src).expect("lex")).expect("parse");
        let ret = jit_call(&prog, "shift_gcc", &[]).expect("gcc jit_call failed");
        assert_eq!(ret, 4000);

        let div_src = r#"
cook udiv_guard |u8 a, u8 b| ~> u8 {uwu}
    cooked a /_/ b >_<
{owo}
"#;
        let div_prog = parse(tokenize(div_src).expect("lex")).expect("parse");
        let asm_path =
            std::env::temp_dir().join(format!("hr_gcc_sized_udiv_guard_{}.s", std::process::id()));
        let asm_path_str = asm_path.to_string_lossy().into_owned();
        compile_to_asm(
            &div_prog,
            &asm_path_str,
            GccOptLevel::O1,
            GccTargetArch::Native,
            None,
        )
        .expect("gcc compile_to_asm failed");
        let asm = std::fs::read_to_string(&asm_path).expect("read gcc asm");
        if let Err(err) = std::fs::remove_file(&asm_path) {
            eprintln!("warning: failed to remove temp asm: {err}");
        }
        assert!(
            asm.contains("hr_zero_div_panic"),
            "unsigned sized int div must emit hr_zero_div_panic guard in GCC asm"
        );
    }
}
