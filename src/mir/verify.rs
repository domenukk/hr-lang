//! Structural and type invariant verifier for [`MirProgram`].

use alloc::{collections::BTreeSet, format, string::ToString, vec::Vec};

use super::{
    BlockId, LocalId, MirError, MirFunction, MirOperand, MirPlace, MirProgram, MirProjection,
    MirRvalue, MirStmt, MirTerminator,
};

fn err(func: &str, block: Option<BlockId>, msg: impl Into<alloc::string::String>) -> MirError {
    MirError {
        function: func.to_string(),
        block,
        message: msg.into(),
    }
}

fn check_local(func: &MirFunction, bb: BlockId, local: LocalId, errors: &mut Vec<MirError>) {
    if local.0 >= func.locals.len() {
        errors.push(err(
            &func.name,
            Some(bb),
            format!(
                "local _{} out of bounds (function declares {} locals)",
                local.0,
                func.locals.len()
            ),
        ));
    }
}

fn check_place(func: &MirFunction, bb: BlockId, place: &MirPlace, errors: &mut Vec<MirError>) {
    check_local(func, bb, place.local, errors);
    for proj in &place.projections {
        if let MirProjection::Index(idx_local) = proj {
            check_local(func, bb, *idx_local, errors);
        }
    }
}

fn check_operand(func: &MirFunction, bb: BlockId, op: &MirOperand, errors: &mut Vec<MirError>) {
    match op {
        MirOperand::Copy(place) | MirOperand::Move(place) => check_place(func, bb, place, errors),
        MirOperand::Const(_) => {}
    }
}

fn check_block_target(
    func: &MirFunction,
    src: BlockId,
    target: BlockId,
    errors: &mut Vec<MirError>,
) {
    if target.0 >= func.blocks.len() {
        errors.push(err(
            &func.name,
            Some(src),
            format!(
                "jump target bb{} out of bounds (function has {} blocks)",
                target.0,
                func.blocks.len()
            ),
        ));
    }
}

/// Verifies all structural CFG, local-slot, drop-handler, and duplicate-symbol invariants.
pub fn verify_mir_program(program: &MirProgram) -> Result<(), Vec<MirError>> {
    let mut errors = Vec::new();
    let mut defined_fns: BTreeSet<&str> = BTreeSet::new();
    for f in &program.functions {
        if !defined_fns.insert(f.name.as_str()) {
            errors.push(err(
                &f.name,
                None,
                format!("duplicate MIR function definition '{}'", f.name),
            ));
        }
    }

    for func in &program.functions {
        if func.locals.is_empty() {
            errors.push(err(&func.name, None, "missing return local _0"));
        } else if func.param_count + 1 > func.locals.len() {
            errors.push(err(
                &func.name,
                None,
                format!(
                    "param_count {} exceeds local count {}",
                    func.param_count,
                    func.locals.len()
                ),
            ));
        }
        for (idx, local) in func.locals.iter().enumerate() {
            if local.id.0 != idx {
                errors.push(err(
                    &func.name,
                    None,
                    format!("local slot {idx} has mismatched id _{}", local.id.0),
                ));
            }
        }
        if func.blocks.is_empty() {
            errors.push(err(&func.name, None, "function has zero basic blocks"));
            continue;
        }
        for (idx, block) in func.blocks.iter().enumerate() {
            if block.id.0 != idx {
                errors.push(err(
                    &func.name,
                    Some(block.id),
                    format!(
                        "basic block at index {idx} has mismatched id bb{}",
                        block.id.0
                    ),
                ));
            }
            for stmt in &block.stmts {
                match stmt {
                    MirStmt::StorageLive(l) | MirStmt::StorageDead(l) => {
                        check_local(func, block.id, *l, &mut errors);
                    }
                    MirStmt::Assign { place, rvalue } => {
                        check_place(func, block.id, place, &mut errors);
                        match rvalue {
                            MirRvalue::Use(op)
                            | MirRvalue::UnaryOp { operand: op, .. }
                            | MirRvalue::Cast { operand: op, .. }
                            | MirRvalue::Len(op)
                            | MirRvalue::Discriminant(op)
                            | MirRvalue::MemReadU16(op) => {
                                check_operand(func, block.id, op, &mut errors);
                            }
                            MirRvalue::BinaryOp { lhs, rhs, .. } => {
                                check_operand(func, block.id, lhs, &mut errors);
                                check_operand(func, block.id, rhs, &mut errors);
                            }
                            MirRvalue::Ref { place: rplace, .. } => {
                                check_place(func, block.id, rplace, &mut errors);
                            }
                            MirRvalue::Aggregate { operands, .. } => {
                                for op in operands {
                                    check_operand(func, block.id, op, &mut errors);
                                }
                            }
                        }
                    }
                    MirStmt::Drop { local, drop_fn } => {
                        check_local(func, block.id, *local, &mut errors);
                        if !defined_fns.contains(drop_fn.as_str()) {
                            errors.push(err(
                                &func.name,
                                Some(block.id),
                                format!("drop handler '{drop_fn}' is not defined in MIR module"),
                            ));
                        }
                    }
                    MirStmt::Print { operand, .. } => {
                        check_operand(func, block.id, operand, &mut errors);
                    }
                    MirStmt::MemWriteU16 { addr, value } => {
                        check_operand(func, block.id, addr, &mut errors);
                        check_operand(func, block.id, value, &mut errors);
                    }
                    MirStmt::SlobStep { .. } | MirStmt::Nop => {}
                }
            }
            match &block.terminator {
                MirTerminator::Goto(target) => {
                    check_block_target(func, block.id, *target, &mut errors);
                }
                MirTerminator::SwitchInt {
                    discr,
                    targets,
                    otherwise,
                } => {
                    check_operand(func, block.id, discr, &mut errors);
                    for (_, target) in targets {
                        check_block_target(func, block.id, *target, &mut errors);
                    }
                    check_block_target(func, block.id, *otherwise, &mut errors);
                }
                MirTerminator::Call {
                    callee,
                    args,
                    dest,
                    target,
                    ..
                } => {
                    check_operand(func, block.id, callee, &mut errors);
                    for arg in args {
                        check_operand(func, block.id, arg, &mut errors);
                    }
                    check_place(func, block.id, dest, &mut errors);
                    check_block_target(func, block.id, *target, &mut errors);
                }
                MirTerminator::Return | MirTerminator::Unreachable => {}
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}
