//! Direct streaming BLAKE3 hasher for [`MirProgram`] cache keys in the CIT JIT backend.
//!
//! Avoids allocating a giant formatted textual MIR `String` on every compilation/cache lookup
//! while covering every semantically relevant MIR construct with unambiguous length-prefixed
//! framing and exhaustive pattern matches.

use blake3::Hasher;

use crate::{
    ast::{
        types::{HrType, IntKind},
        BinOp, UnaryOp,
    },
    mir::{
        BasicBlock, MirAggregateKind, MirConst, MirEnum, MirExtern, MirFunction, MirGlobal,
        MirLocal, MirOperand, MirOverflowMode, MirPlace, MirProgram, MirProjection, MirRvalue,
        MirStmt, MirStruct, MirTerminator,
    },
};

/// Domain separator tagging the binary MIR hash schema version.
const MIR_HASH_DOMAIN: &[u8] = b"hr-mir-cit-hash-v1";

#[inline]
fn hash_u8(h: &mut Hasher, v: u8) {
    h.update(&[v]);
}

#[inline]
fn hash_u32(h: &mut Hasher, v: u32) {
    h.update(&v.to_le_bytes());
}

#[inline]
fn hash_u64(h: &mut Hasher, v: u64) {
    h.update(&v.to_le_bytes());
}

#[inline]
fn hash_i64(h: &mut Hasher, v: i64) {
    h.update(&v.to_le_bytes());
}

#[inline]
fn hash_usize(h: &mut Hasher, v: usize) {
    hash_u64(h, v as u64);
}

#[inline]
fn hash_str(h: &mut Hasher, s: &str) {
    hash_usize(h, s.len());
    h.update(s.as_bytes());
}

fn hash_int_kind(h: &mut Hasher, k: IntKind) {
    let tag: u8 = match k {
        IntKind::I8 => 0,
        IntKind::I16 => 1,
        IntKind::I32 => 2,
        IntKind::U8 => 3,
        IntKind::U16 => 4,
        IntKind::U32 => 5,
        IntKind::U64 => 6,
        IntKind::Usize => 7,
    };
    hash_u8(h, tag);
}

fn hash_hr_type(h: &mut Hasher, ty: &HrType) {
    match ty {
        HrType::Int => hash_u8(h, 0),
        HrType::SizedInt(k) => {
            hash_u8(h, 1);
            hash_int_kind(h, *k);
        }
        HrType::Float => hash_u8(h, 2),
        HrType::Bool => hash_u8(h, 3),
        HrType::Str => hash_u8(h, 4),
        HrType::Char => hash_u8(h, 5),
        HrType::Void => hash_u8(h, 6),
        HrType::Array(inner) => {
            hash_u8(h, 7);
            hash_hr_type(h, inner);
        }
        HrType::Tuple(elems) => {
            hash_u8(h, 8);
            hash_usize(h, elems.len());
            for elem in elems {
                hash_hr_type(h, elem);
            }
        }
        HrType::HashMap(k, v) => {
            hash_u8(h, 9);
            hash_hr_type(h, k);
            hash_hr_type(h, v);
        }
        HrType::Option(inner) => {
            hash_u8(h, 10);
            hash_hr_type(h, inner);
        }
        HrType::Result(ok, err) => {
            hash_u8(h, 11);
            hash_hr_type(h, ok);
            hash_hr_type(h, err);
        }
        HrType::Ref(inner, lt) => {
            hash_u8(h, 12);
            hash_hr_type(h, inner);
            match lt {
                Some(l) => {
                    hash_u8(h, 1);
                    hash_str(h, &l.name);
                }
                None => hash_u8(h, 0),
            }
        }
        HrType::RefMut(inner, lt) => {
            hash_u8(h, 13);
            hash_hr_type(h, inner);
            match lt {
                Some(l) => {
                    hash_u8(h, 1);
                    hash_str(h, &l.name);
                }
                None => hash_u8(h, 0),
            }
        }
        HrType::Named(name) => {
            hash_u8(h, 14);
            hash_str(h, name);
        }
        HrType::Generic(name, args) => {
            hash_u8(h, 15);
            hash_str(h, name);
            hash_usize(h, args.len());
            for arg in args {
                hash_hr_type(h, arg);
            }
        }
        HrType::Function(params, ret) => {
            hash_u8(h, 16);
            hash_usize(h, params.len());
            for p in params {
                hash_hr_type(h, p);
            }
            hash_hr_type(h, ret);
        }
        HrType::SelfType => hash_u8(h, 17),
    }
}

fn hash_binop(h: &mut Hasher, op: BinOp) {
    let tag: u8 = match op {
        BinOp::Add => 0,
        BinOp::Sub => 1,
        BinOp::Mul => 2,
        BinOp::Div => 3,
        BinOp::Mod => 4,
        BinOp::Pow => 5,
        BinOp::Concat => 6,
        BinOp::Lt => 7,
        BinOp::Gt => 8,
        BinOp::Eq => 9,
        BinOp::Ne => 10,
        BinOp::Le => 11,
        BinOp::Ge => 12,
        BinOp::And => 13,
        BinOp::Or => 14,
        BinOp::BitAnd => 15,
        BinOp::BitOr => 16,
        BinOp::BitXor => 17,
        BinOp::Shl => 18,
        BinOp::Shr => 19,
    };
    hash_u8(h, tag);
}

fn hash_unaryop(h: &mut Hasher, op: UnaryOp) {
    let tag: u8 = match op {
        UnaryOp::Not => 0,
        UnaryOp::BitNot => 1,
        UnaryOp::Neg => 2,
    };
    hash_u8(h, tag);
}

fn hash_place(h: &mut Hasher, place: &MirPlace) {
    hash_usize(h, place.local.0);
    hash_usize(h, place.projections.len());
    for proj in &place.projections {
        match proj {
            MirProjection::Field(idx, name) => {
                hash_u8(h, 0);
                hash_usize(h, *idx);
                hash_str(h, name);
            }
            MirProjection::Index(idx_local) => {
                hash_u8(h, 1);
                hash_usize(h, idx_local.0);
            }
            MirProjection::Deref => hash_u8(h, 2),
        }
    }
}

fn hash_const(h: &mut Hasher, c: &MirConst) {
    match c {
        MirConst::Int(v) => {
            hash_u8(h, 0);
            hash_i64(h, *v);
        }
        MirConst::SizedInt { bits, kind } => {
            hash_u8(h, 1);
            hash_u64(h, *bits);
            hash_int_kind(h, *kind);
        }
        MirConst::Float(v) => {
            hash_u8(h, 2);
            hash_u64(h, v.to_bits());
        }
        MirConst::Bool(b) => {
            hash_u8(h, 3);
            hash_u8(h, u8::from(*b));
        }
        MirConst::Char(ch) => {
            hash_u8(h, 4);
            hash_u32(h, *ch as u32);
        }
        MirConst::Str(s) => {
            hash_u8(h, 5);
            hash_str(h, s);
        }
        MirConst::Unit => hash_u8(h, 6),
        MirConst::FnRef(name) => {
            hash_u8(h, 7);
            hash_str(h, name);
        }
    }
}

fn hash_operand(h: &mut Hasher, op: &MirOperand) {
    match op {
        MirOperand::Copy(p) => {
            hash_u8(h, 0);
            hash_place(h, p);
        }
        MirOperand::Move(p) => {
            hash_u8(h, 1);
            hash_place(h, p);
        }
        MirOperand::Const(c) => {
            hash_u8(h, 2);
            hash_const(h, c);
        }
    }
}

fn hash_rvalue(h: &mut Hasher, rv: &MirRvalue) {
    match rv {
        MirRvalue::Use(op) => {
            hash_u8(h, 0);
            hash_operand(h, op);
        }
        MirRvalue::BinaryOp { op, lhs, rhs, ty } => {
            hash_u8(h, 1);
            hash_binop(h, *op);
            hash_operand(h, lhs);
            hash_operand(h, rhs);
            hash_hr_type(h, ty);
        }
        MirRvalue::UnaryOp { op, operand, ty } => {
            hash_u8(h, 2);
            hash_unaryop(h, *op);
            hash_operand(h, operand);
            hash_hr_type(h, ty);
        }
        MirRvalue::Cast {
            operand,
            from_ty,
            to_ty,
        } => {
            hash_u8(h, 3);
            hash_operand(h, operand);
            hash_hr_type(h, from_ty);
            hash_hr_type(h, to_ty);
        }
        MirRvalue::Ref { mutable, place } => {
            hash_u8(h, 4);
            hash_u8(h, u8::from(*mutable));
            hash_place(h, place);
        }
        MirRvalue::Len(op) => {
            hash_u8(h, 5);
            hash_operand(h, op);
        }
        MirRvalue::Discriminant(op) => {
            hash_u8(h, 6);
            hash_operand(h, op);
        }
        MirRvalue::Aggregate { kind, operands } => {
            hash_u8(h, 7);
            match kind {
                MirAggregateKind::Tuple => hash_u8(h, 0),
                MirAggregateKind::Array(ty) => {
                    hash_u8(h, 1);
                    hash_hr_type(h, ty);
                }
                MirAggregateKind::Struct(name) => {
                    hash_u8(h, 2);
                    hash_str(h, name);
                }
                MirAggregateKind::Enum {
                    enum_name,
                    variant,
                    tag,
                } => {
                    hash_u8(h, 3);
                    hash_str(h, enum_name);
                    hash_str(h, variant);
                    hash_u32(h, *tag);
                }
                MirAggregateKind::OptionSome => hash_u8(h, 4),
                MirAggregateKind::OptionNone => hash_u8(h, 5),
                MirAggregateKind::ResultOk => hash_u8(h, 6),
                MirAggregateKind::ResultErr => hash_u8(h, 7),
                MirAggregateKind::Closure { fn_name } => {
                    hash_u8(h, 8);
                    hash_str(h, fn_name);
                }
            }
            hash_usize(h, operands.len());
            for op in operands {
                hash_operand(h, op);
            }
        }
        MirRvalue::MemReadU16(op) => {
            hash_u8(h, 8);
            hash_operand(h, op);
        }
    }
}

fn hash_stmt(h: &mut Hasher, stmt: &MirStmt) {
    match stmt {
        MirStmt::StorageLive(l) => {
            hash_u8(h, 0);
            hash_usize(h, l.0);
        }
        MirStmt::StorageDead(l) => {
            hash_u8(h, 1);
            hash_usize(h, l.0);
        }
        MirStmt::Assign { place, rvalue } => {
            hash_u8(h, 2);
            hash_place(h, place);
            hash_rvalue(h, rvalue);
        }
        MirStmt::Drop { local, drop_fn } => {
            hash_u8(h, 3);
            hash_usize(h, local.0);
            hash_str(h, drop_fn);
        }
        MirStmt::Print {
            operand,
            ty,
            stderr,
        } => {
            hash_u8(h, 4);
            hash_operand(h, operand);
            hash_hr_type(h, ty);
            hash_u8(h, u8::from(*stderr));
        }
        MirStmt::MemWriteU16 { addr, value } => {
            hash_u8(h, 5);
            hash_operand(h, addr);
            hash_operand(h, value);
        }
        MirStmt::SlobStep { limit } => {
            hash_u8(h, 6);
            hash_u64(h, *limit);
        }
        MirStmt::Nop => hash_u8(h, 7),
    }
}

fn hash_terminator(h: &mut Hasher, term: &MirTerminator) {
    match term {
        MirTerminator::Goto(bb) => {
            hash_u8(h, 0);
            hash_usize(h, bb.0);
        }
        MirTerminator::SwitchInt {
            discr,
            targets,
            otherwise,
        } => {
            hash_u8(h, 1);
            hash_operand(h, discr);
            hash_usize(h, targets.len());
            for (val, tgt) in targets {
                hash_i64(h, *val);
                hash_usize(h, tgt.0);
            }
            hash_usize(h, otherwise.0);
        }
        MirTerminator::Call {
            callee,
            args,
            dest,
            target,
            is_indirect,
        } => {
            hash_u8(h, 2);
            hash_operand(h, callee);
            hash_usize(h, args.len());
            for arg in args {
                hash_operand(h, arg);
            }
            hash_place(h, dest);
            hash_usize(h, target.0);
            hash_u8(h, u8::from(*is_indirect));
        }
        MirTerminator::Return => hash_u8(h, 3),
        MirTerminator::Unreachable => hash_u8(h, 4),
    }
}

fn hash_local(h: &mut Hasher, loc: &MirLocal) {
    hash_usize(h, loc.id.0);
    hash_hr_type(h, &loc.ty);
    hash_u8(h, u8::from(loc.mutable));
    match &loc.drop_fn {
        Some(dfn) => {
            hash_u8(h, 1);
            hash_str(h, dfn);
        }
        None => hash_u8(h, 0),
    }
}

fn hash_block(h: &mut Hasher, bb: &BasicBlock) {
    hash_usize(h, bb.id.0);
    hash_usize(h, bb.stmts.len());
    for stmt in &bb.stmts {
        hash_stmt(h, stmt);
    }
    hash_terminator(h, &bb.terminator);
}

fn hash_function(h: &mut Hasher, f: &MirFunction) {
    hash_str(h, &f.name);
    hash_u8(h, u8::from(f.is_public));
    hash_usize(h, f.param_count);
    hash_hr_type(h, &f.ret_ty);
    match f.slob_limit {
        Some(lim) => {
            hash_u8(h, 1);
            hash_u64(h, lim);
        }
        None => hash_u8(h, 0),
    }
    hash_usize(h, f.locals.len());
    for loc in &f.locals {
        hash_local(h, loc);
    }
    hash_usize(h, f.blocks.len());
    for bb in &f.blocks {
        hash_block(h, bb);
    }
}

fn hash_struct(h: &mut Hasher, s: &MirStruct) {
    hash_str(h, &s.name);
    hash_usize(h, s.fields.len());
    for (fname, fty) in &s.fields {
        hash_str(h, fname);
        hash_hr_type(h, fty);
    }
    match &s.drop_fn {
        Some(dfn) => {
            hash_u8(h, 1);
            hash_str(h, dfn);
        }
        None => hash_u8(h, 0),
    }
}

fn hash_enum(h: &mut Hasher, e: &MirEnum) {
    hash_str(h, &e.name);
    hash_usize(h, e.variants.len());
    for (vname, tys) in &e.variants {
        hash_str(h, vname);
        hash_usize(h, tys.len());
        for ty in tys {
            hash_hr_type(h, ty);
        }
    }
}

fn hash_global(h: &mut Hasher, g: &MirGlobal) {
    hash_str(h, &g.name);
    hash_hr_type(h, &g.ty);
    hash_const(h, &g.init);
}

fn hash_extern(h: &mut Hasher, ext: &MirExtern) {
    hash_str(h, &ext.name);
    hash_usize(h, ext.params.len());
    for p in &ext.params {
        hash_hr_type(h, p);
    }
    hash_hr_type(h, &ext.ret_ty);
}

/// Streams every semantically relevant field of `program` directly into `hasher`.
pub fn hash_mir_program(hasher: &mut Hasher, program: &MirProgram) {
    hasher.update(MIR_HASH_DOMAIN);
    hash_u8(
        hasher,
        match program.overflow_mode {
            MirOverflowMode::Checked => 1,
            MirOverflowMode::Wrapping => 0,
        },
    );
    hash_usize(hasher, program.structs.len());
    for s in &program.structs {
        hash_struct(hasher, s);
    }
    hash_usize(hasher, program.enums.len());
    for e in &program.enums {
        hash_enum(hasher, e);
    }
    hash_usize(hasher, program.globals.len());
    for g in &program.globals {
        hash_global(hasher, g);
    }
    hash_usize(hasher, program.externs.len());
    for ext in &program.externs {
        hash_extern(hasher, ext);
    }
    hash_usize(hasher, program.functions.len());
    for f in &program.functions {
        hash_function(hasher, f);
    }
}
