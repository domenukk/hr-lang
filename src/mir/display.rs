//! Deterministic textual printer for [`MirProgram`] (`hr-lang build --emit-mir`).

use alloc::string::String;
use core::fmt::{self, Write};

use super::{
    MirAggregateKind, MirConst, MirFunction, MirOperand, MirPlace, MirProgram, MirProjection,
    MirRvalue, MirStmt, MirTerminator,
};

fn fmt_place(out: &mut String, place: &MirPlace) -> fmt::Result {
    write!(out, "_{}", place.local.0)?;
    for proj in &place.projections {
        match proj {
            MirProjection::Field(idx, name) => write!(out, ".{idx}({name})")?,
            MirProjection::Index(idx_local) => write!(out, "[_{}]", idx_local.0)?,
            MirProjection::Deref => out.push_str(".*"),
        }
    }
    Ok(())
}

fn fmt_const(out: &mut String, c: &MirConst) -> fmt::Result {
    match c {
        MirConst::Int(v) => write!(out, "const {v}_i64"),
        MirConst::SizedInt { bits, kind } => {
            if kind.is_signed() {
                write!(out, "const {}_{}", *bits as i64, kind.as_str())
            } else {
                write!(out, "const {bits}_{}", kind.as_str())
            }
        }
        MirConst::Float(v) => write!(out, "const {v}_f64"),
        MirConst::Bool(b) => write!(out, "const {b}"),
        MirConst::Char(ch) => write!(out, "const {ch:?}"),
        MirConst::Str(s) => write!(out, "const {s:?}"),
        MirConst::Unit => {
            out.push_str("const ()");
            Ok(())
        }
        MirConst::FnRef(name) => write!(out, "fn @{name}"),
    }
}

fn fmt_operand(out: &mut String, op: &MirOperand) -> fmt::Result {
    match op {
        MirOperand::Copy(p) => {
            out.push_str("copy ");
            fmt_place(out, p)
        }
        MirOperand::Move(p) => {
            out.push_str("move ");
            fmt_place(out, p)
        }
        MirOperand::Const(c) => fmt_const(out, c),
    }
}

fn fmt_rvalue(out: &mut String, rv: &MirRvalue) -> fmt::Result {
    match rv {
        MirRvalue::Use(op) => fmt_operand(out, op),
        MirRvalue::BinaryOp { op, lhs, rhs, ty } => {
            write!(out, "{op:?}<{ty}>(")?;
            fmt_operand(out, lhs)?;
            out.push_str(", ");
            fmt_operand(out, rhs)?;
            out.push(')');
            Ok(())
        }
        MirRvalue::UnaryOp { op, operand, ty } => {
            write!(out, "{op:?}<{ty}>(")?;
            fmt_operand(out, operand)?;
            out.push(')');
            Ok(())
        }
        MirRvalue::Cast {
            operand,
            from_ty,
            to_ty,
        } => {
            fmt_operand(out, operand)?;
            write!(out, " as {to_ty} (from {from_ty})")
        }
        MirRvalue::Ref { mutable, place } => {
            out.push_str(if *mutable { "&mut " } else { "&" });
            fmt_place(out, place)
        }
        MirRvalue::Len(op) => {
            out.push_str("len(");
            fmt_operand(out, op)?;
            out.push(')');
            Ok(())
        }
        MirRvalue::Discriminant(op) => {
            out.push_str("discriminant(");
            fmt_operand(out, op)?;
            out.push(')');
            Ok(())
        }
        MirRvalue::MemReadU16(op) => {
            out.push_str("mem_read_u16(");
            fmt_operand(out, op)?;
            out.push(')');
            Ok(())
        }
        MirRvalue::Aggregate { kind, operands } => {
            match kind {
                MirAggregateKind::Tuple => out.push_str("tuple("),
                MirAggregateKind::Array(ty) => write!(out, "array<{ty}>[")?,
                MirAggregateKind::Struct(name) => write!(out, "struct {name} {{ ")?,
                MirAggregateKind::Enum {
                    enum_name,
                    variant,
                    tag,
                } => write!(out, "enum {enum_name}::{variant}#{tag}(")?,
                MirAggregateKind::OptionSome => out.push_str("some("),
                MirAggregateKind::OptionNone => out.push_str("none("),
                MirAggregateKind::ResultOk => out.push_str("ok("),
                MirAggregateKind::ResultErr => out.push_str("err("),
                MirAggregateKind::Closure { fn_name } => write!(out, "closure @{fn_name}(")?,
            }
            for (i, op) in operands.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                fmt_operand(out, op)?;
            }
            match kind {
                MirAggregateKind::Array(_) => out.push(']'),
                MirAggregateKind::Struct(_) => out.push_str(" }"),
                _ => out.push(')'),
            }
            Ok(())
        }
    }
}

fn fmt_function(out: &mut String, f: &MirFunction) -> fmt::Result {
    let vis = if f.is_public { "pub " } else { "" };
    write!(out, "{vis}fn @{}(", f.name)?;
    for i in 1..=f.param_count {
        if i > 1 {
            out.push_str(", ");
        }
        if let Some(loc) = f.locals.get(i) {
            write!(out, "_{}: {}", loc.id.0, loc.ty)?;
        }
    }
    writeln!(out, ") -> {} {{", f.ret_ty)?;
    for loc in &f.locals {
        let mut_kw = if loc.mutable { "mut " } else { "" };
        let name_note = match &loc.name {
            Some(n) => n.as_str(),
            None => "tmp",
        };
        writeln!(
            out,
            "    let {mut_kw}_{}: {}; // {name_note}",
            loc.id.0, loc.ty
        )?;
    }
    for bb in &f.blocks {
        writeln!(out, "  bb{}: {{", bb.id.0)?;
        for stmt in &bb.stmts {
            out.push_str("    ");
            match stmt {
                MirStmt::StorageLive(l) => writeln!(out, "StorageLive(_{});", l.0)?,
                MirStmt::StorageDead(l) => writeln!(out, "StorageDead(_{});", l.0)?,
                MirStmt::Assign { place, rvalue } => {
                    fmt_place(out, place)?;
                    out.push_str(" = ");
                    fmt_rvalue(out, rvalue)?;
                    out.push_str(";\n");
                }
                MirStmt::Drop { local, drop_fn } => {
                    writeln!(out, "drop(_{}) -> @{drop_fn};", local.0)?
                }
                MirStmt::Print {
                    operand,
                    ty,
                    stderr,
                } => {
                    let kind = if *stderr { "eprint" } else { "print" };
                    write!(out, "{kind}<{ty}>(")?;
                    fmt_operand(out, operand)?;
                    out.push_str(");\n");
                }
                MirStmt::MemWriteU16 { addr, value } => {
                    out.push_str("mem_write_u16(");
                    fmt_operand(out, addr)?;
                    out.push_str(", ");
                    fmt_operand(out, value)?;
                    out.push_str(");\n");
                }
                MirStmt::SlobStep { limit } => writeln!(out, "slob_step({limit});")?,
                MirStmt::Nop => out.push_str("nop;\n"),
            }
        }
        out.push_str("    ");
        match &bb.terminator {
            MirTerminator::Goto(t) => writeln!(out, "goto -> bb{};", t.0)?,
            MirTerminator::SwitchInt {
                discr,
                targets,
                otherwise,
            } => {
                out.push_str("switchInt(");
                fmt_operand(out, discr)?;
                out.push_str(") -> [");
                for (v, t) in targets {
                    write!(out, "{v}: bb{}, ", t.0)?;
                }
                writeln!(out, "otherwise: bb{}];", otherwise.0)?;
            }
            MirTerminator::Call {
                callee,
                args,
                dest,
                target,
                is_indirect,
            } => {
                fmt_place(out, dest)?;
                out.push_str(if *is_indirect {
                    " = call_indirect "
                } else {
                    " = call "
                });
                fmt_operand(out, callee)?;
                out.push('(');
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    fmt_operand(out, arg)?;
                }
                writeln!(out, ") -> bb{};", target.0)?;
            }
            MirTerminator::Return => out.push_str("return;\n"),
            MirTerminator::Unreachable => out.push_str("unreachable;\n"),
        }
        out.push_str("  }\n");
    }
    out.push_str("}\n");
    Ok(())
}

fn fmt_program_inner(out: &mut String, program: &MirProgram) -> fmt::Result {
    writeln!(out, "// HR-MIR (overflow: {:?})", program.overflow_mode)?;
    for s in &program.structs {
        write!(out, "struct {} {{ ", s.name)?;
        for (i, (fname, fty)) in s.fields.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            write!(out, "{fname}: {fty}")?;
        }
        out.push_str(" }\n");
    }
    for e in &program.enums {
        write!(out, "enum {} {{ ", e.name)?;
        for (i, (vname, fields)) in e.variants.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            write!(out, "{vname}({})", fields.len())?;
        }
        out.push_str(" }\n");
    }
    for f in &program.functions {
        out.push('\n');
        fmt_function(out, f)?;
    }
    Ok(())
}

/// Formats an entire [`MirProgram`] into deterministic textual MIR.
pub fn format_mir_program(program: &MirProgram) -> String {
    let mut out = String::new();
    match fmt_program_inner(&mut out, program) {
        Ok(()) => out,
        Err(_fmt_err) => out,
    }
}
