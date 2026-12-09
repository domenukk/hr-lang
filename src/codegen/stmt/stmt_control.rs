//! Control-flow (`while`, `if`, `loop`) statement code generation for LLVM.

use super::*;

/// Compiles a while loop.
pub(crate) fn compile_while<'ctx>(
    cg: &mut Codegen<'ctx>,
    condition: &Expr,
    body: &[Stmt],
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let cond_bb = cg.context.append_basic_block(function, "while_cond");
    let body_bb = cg.context.append_basic_block(function, "while_body");
    let exit_bb = cg.context.append_basic_block(function, "while_exit");

    cg.loop_stack.push(LoopContext {
        continue_bb: cond_bb,
        break_bb: exit_bb,
        scope_depth: cg.scope_stack.len(),
    });

    let loop_cached =
        super::super::expr::enter_loop_cached_slices(cg, Some(condition), body, function)?;
    let loop_mut =
        super::super::expr::enter_llvm_loop_mut_caches(cg, Some(condition), None, body, function)?;
    cg.builder
        .build_unconditional_branch(cond_bb)
        .map_err(|e| stmt_err(format!("while br failed: {e}")))?;

    let pre_loop_ownership = cg.static_ownership.clone();

    cg.builder.position_at_end(cond_bb);
    let cond_val = compile_expr(cg, condition, function)?;
    let cond_bool = coerce_to_bool(cg, cond_val)?;
    cg.builder
        .build_conditional_branch(cond_bool, body_bb, exit_bb)
        .map_err(|e| stmt_err(format!("while cond_br failed: {e}")))?;

    cg.builder.position_at_end(body_bb);
    compile_block(cg, body, function)?;
    if cg
        .builder
        .get_insert_block()
        .and_then(|b| b.get_terminator())
        .is_none()
    {
        cg.builder
            .build_unconditional_branch(cond_bb)
            .map_err(|e| stmt_err(format!("while body br failed: {e}")))?;
    }

    super::super::expr::exit_loop_cached_slices(cg, loop_cached);
    cg.loop_stack.pop();
    cg.restore_zero_iter_ownership(&pre_loop_ownership);

    cg.builder.position_at_end(exit_bb);
    super::super::expr::exit_and_flush_llvm_loop_mut_caches(cg, loop_mut, function)?;
    Ok(cg.i64_type().const_int(0, false).into())
}

/// Compiles an `if` / `else if` / `else` chain with isolated per-branch lexical scopes.
pub(crate) fn compile_if<'ctx>(
    cg: &mut Codegen<'ctx>,
    condition: &Expr,
    then_body: &[Stmt],
    else_if_clauses: &[(Expr, Vec<Stmt>)],
    else_body: &Option<Vec<Stmt>>,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let cond_val = compile_expr(cg, condition, function)?;
    let cond_bool = coerce_to_bool(cg, cond_val)?;

    let then_bb = cg.context.append_basic_block(function, "then");
    let merge_bb = cg.context.append_basic_block(function, "ifcont");
    let mut created_else_bb = None;

    let first_else_bb = if !else_if_clauses.is_empty() {
        cg.context.append_basic_block(function, "elseif_0")
    } else if else_body.is_some() {
        let bb = cg.context.append_basic_block(function, "else");
        created_else_bb = Some(bb);
        bb
    } else {
        merge_bb
    };

    cg.builder
        .build_conditional_branch(cond_bool, then_bb, first_else_bb)
        .map_err(|e| stmt_err(format!("cond_br failed: {e}")))?;

    let pre_if_ownership = cg.static_ownership.clone();
    cg.builder.position_at_end(then_bb);
    compile_block(cg, then_body, function)?;
    if cg
        .builder
        .get_insert_block()
        .and_then(|b| b.get_terminator())
        .is_none()
    {
        cg.builder
            .build_unconditional_branch(merge_bb)
            .map_err(|e| stmt_err(format!("then br failed: {e}")))?;
    }

    let mut next_elif_bb = None;
    for (i, (elif_cond, elif_body)) in else_if_clauses.iter().enumerate() {
        cg.restore_zero_iter_ownership(&pre_if_ownership);
        let elif_bb = if i == 0 {
            first_else_bb
        } else {
            next_elif_bb.ok_or_else(|| stmt_err("missing next_elif_bb in elseif chain".into()))?
        };

        cg.builder.position_at_end(elif_bb);
        let elif_cond_val = compile_expr(cg, elif_cond, function)?;
        let elif_cond_bool = coerce_to_bool(cg, elif_cond_val)?;

        let elif_then_bb = cg
            .context
            .append_basic_block(function, &format!("elseif_{i}_body"));
        let elif_false_bb = if i + 1 < else_if_clauses.len() {
            let bb = cg
                .context
                .append_basic_block(function, &format!("elseif_{}", i + 1));
            next_elif_bb = Some(bb);
            bb
        } else if else_body.is_some() {
            let bb = cg.context.append_basic_block(function, "else");
            created_else_bb = Some(bb);
            bb
        } else {
            merge_bb
        };

        cg.builder
            .build_conditional_branch(elif_cond_bool, elif_then_bb, elif_false_bb)
            .map_err(|e| stmt_err(format!("elseif cond_br failed: {e}")))?;

        cg.builder.position_at_end(elif_then_bb);
        compile_block(cg, elif_body, function)?;
        if cg
            .builder
            .get_insert_block()
            .and_then(|b| b.get_terminator())
            .is_none()
        {
            cg.builder
                .build_unconditional_branch(merge_bb)
                .map_err(|e| stmt_err(format!("elseif br failed: {e}")))?;
        }
    }

    if let (Some(else_stmts), Some(else_bb)) = (else_body, created_else_bb) {
        cg.restore_zero_iter_ownership(&pre_if_ownership);
        cg.builder.position_at_end(else_bb);
        compile_block(cg, else_stmts, function)?;
        if cg
            .builder
            .get_insert_block()
            .and_then(|b| b.get_terminator())
            .is_none()
        {
            cg.builder
                .build_unconditional_branch(merge_bb)
                .map_err(|e| stmt_err(format!("else br failed: {e}")))?;
        }
    }
    cg.restore_zero_iter_ownership(&pre_if_ownership);

    cg.builder.position_at_end(merge_bb);
    Ok(cg.i64_type().const_int(0, false).into())
}

/// Compiles an infinite loop (`yolo { }`).
pub(crate) fn compile_loop<'ctx>(
    cg: &mut Codegen<'ctx>,
    body: &[Stmt],
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let loop_bb = cg.context.append_basic_block(function, "loop_body");
    let exit_bb = cg.context.append_basic_block(function, "loop_exit");

    cg.loop_stack.push(LoopContext {
        continue_bb: loop_bb,
        break_bb: exit_bb,
        scope_depth: cg.scope_stack.len(),
    });

    let loop_mut = super::super::expr::enter_llvm_loop_mut_caches(cg, None, None, body, function)?;
    cg.builder
        .build_unconditional_branch(loop_bb)
        .map_err(|e| stmt_err(format!("loop entry br failed: {e}")))?;

    cg.builder.position_at_end(loop_bb);
    compile_block(cg, body, function)?;
    if cg
        .builder
        .get_insert_block()
        .and_then(|b| b.get_terminator())
        .is_none()
    {
        cg.builder
            .build_unconditional_branch(loop_bb)
            .map_err(|e| stmt_err(format!("loop back br failed: {e}")))?;
    }

    cg.loop_stack.pop();

    cg.builder.position_at_end(exit_bb);
    super::super::expr::exit_and_flush_llvm_loop_mut_caches(cg, loop_mut, function)?;
    Ok(cg.i64_type().const_int(0, false).into())
}
