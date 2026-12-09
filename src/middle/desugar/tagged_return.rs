//! Fixed-point tagged return type (`Option`/`Result`) inference across `sep` chains
//! and `Stmt::Destructure` lowering into canonical `Stmt::VarDecl` sequences.

use alloc::{boxed::Box, collections::BTreeMap, format, string::String, vec, vec::Vec};

use super::{collect_return_exprs, normalize_builtin_generic_type};
use crate::{
    ast::{types::HrType, BinOp, Expr, FunctionDecl, Item, Pattern, Stmt, StringPart},
    span::Span,
};

const MAX_TAGGED_RETURN_PASSES: usize = 16;

/// Runs fixed-point tagged return type inference (`Option`/`Result`) across all functions,
/// impl methods, and trait default methods in `items`, propagating `dang(E)` / `bet(T)`
/// types across arbitrarily long `sep` chains regardless of declaration order.
pub fn infer_program_tagged_return_types(items: &mut [Item]) {
    let mut declared_returns: Vec<Option<HrType>> = Vec::new();
    snapshot_declared_returns(items, &mut declared_returns);

    let mut aliases: BTreeMap<String, String> = BTreeMap::new();
    collect_import_aliases(items, "", &mut aliases);

    for _ in 0..MAX_TAGGED_RETURN_PASSES {
        let mut fn_rets: BTreeMap<String, HrType> = BTreeMap::new();
        collect_current_fn_returns(items, "", &mut fn_rets);
        let mut cursor = 0usize;
        let mut changed = false;
        refine_tagged_returns_pass(
            items,
            "",
            &declared_returns,
            &mut cursor,
            &fn_rets,
            &aliases,
            &mut changed,
        );
        if !changed {
            break;
        }
    }
    finalize_unresolved_result_err_types(items);
}

fn snapshot_declared_returns(items: &[Item], out: &mut Vec<Option<HrType>>) {
    for item in items {
        match item {
            Item::Function(f) => out.push(f.return_type.clone()),
            Item::Impl(imp) => {
                for m in &imp.methods {
                    out.push(m.return_type.clone());
                }
            }
            Item::Trait(t) => {
                for m in &t.methods {
                    if !m.body.is_empty() {
                        out.push(m.return_type.clone());
                    }
                }
            }
            Item::Module(m) => snapshot_declared_returns(&m.items, out),
            _ => {}
        }
    }
}

fn collect_import_aliases(items: &[Item], prefix: &str, out: &mut BTreeMap<String, String>) {
    for item in items {
        match item {
            Item::Import(imp) => {
                let target = imp.path.join("::");
                if let Some(ref alias) = imp.alias {
                    let key = if prefix.is_empty() {
                        alias.clone()
                    } else {
                        format!("{prefix}::{alias}")
                    };
                    out.insert(key, target);
                }
            }
            Item::Module(m) => {
                let sub = if prefix.is_empty() {
                    m.name.clone()
                } else {
                    format!("{prefix}::{}", m.name)
                };
                collect_import_aliases(&m.items, &sub, out);
            }
            _ => {}
        }
    }
}

fn collect_current_fn_returns(items: &[Item], prefix: &str, out: &mut BTreeMap<String, HrType>) {
    for item in items {
        match item {
            Item::Function(f) => {
                if let Some(ref rt) = f.return_type {
                    let key = if prefix.is_empty() {
                        f.name.clone()
                    } else {
                        format!("{prefix}::{}", f.name)
                    };
                    out.insert(key, rt.clone());
                    if !prefix.is_empty() {
                        out.entry(f.name.clone()).or_insert_with(|| rt.clone());
                    }
                }
            }
            Item::Impl(imp) => {
                let tname = match &imp.target_type {
                    HrType::Named(n) | HrType::Generic(n, _) => n.clone(),
                    other => format!("{other}"),
                };
                for m in &imp.methods {
                    if let Some(ref rt) = m.return_type {
                        out.insert(format!("{tname}::{}", m.name), rt.clone());
                        if !prefix.is_empty() {
                            out.insert(format!("{prefix}::{tname}::{}", m.name), rt.clone());
                        }
                    }
                }
            }
            Item::Module(m) => {
                let sub = if prefix.is_empty() {
                    m.name.clone()
                } else {
                    format!("{prefix}::{}", m.name)
                };
                collect_current_fn_returns(&m.items, &sub, out);
            }
            _ => {}
        }
    }
}

fn refine_tagged_returns_pass(
    items: &mut [Item],
    prefix: &str,
    declared: &[Option<HrType>],
    cursor: &mut usize,
    fn_rets: &BTreeMap<String, HrType>,
    aliases: &BTreeMap<String, String>,
    changed: &mut bool,
) {
    for item in items {
        match item {
            Item::Function(f) => {
                let decl_ret = declared.get(*cursor).cloned().flatten();
                *cursor += 1;
                let next = infer_fn_tagged_return(&decl_ret, f, prefix, fn_rets, aliases);
                if next != f.return_type {
                    f.return_type = next;
                    *changed = true;
                }
            }
            Item::Impl(imp) => {
                for m in &mut imp.methods {
                    let decl_ret = declared.get(*cursor).cloned().flatten();
                    *cursor += 1;
                    let next = infer_fn_tagged_return(&decl_ret, m, prefix, fn_rets, aliases);
                    if next != m.return_type {
                        m.return_type = next;
                        *changed = true;
                    }
                }
            }
            Item::Trait(t) => {
                for m in &mut t.methods {
                    if !m.body.is_empty() {
                        let decl_ret = declared.get(*cursor).cloned().flatten();
                        *cursor += 1;
                        let next = infer_fn_tagged_return(&decl_ret, m, prefix, fn_rets, aliases);
                        if next != m.return_type {
                            m.return_type = next;
                            *changed = true;
                        }
                    }
                }
            }
            Item::Module(m) => {
                let sub = if prefix.is_empty() {
                    m.name.clone()
                } else {
                    format!("{prefix}::{}", m.name)
                };
                refine_tagged_returns_pass(
                    &mut m.items,
                    &sub,
                    declared,
                    cursor,
                    fn_rets,
                    aliases,
                    changed,
                );
            }
            _ => {}
        }
    }
}

fn finalize_unresolved_result_err_types(items: &mut [Item]) {
    for item in items {
        match item {
            Item::Function(f) => finalize_fn_ret(&mut f.return_type),
            Item::Impl(imp) => {
                for m in &mut imp.methods {
                    finalize_fn_ret(&mut m.return_type);
                }
            }
            Item::Trait(t) => {
                for m in &mut t.methods {
                    finalize_fn_ret(&mut m.return_type);
                }
            }
            Item::Module(m) => finalize_unresolved_result_err_types(&mut m.items),
            _ => {}
        }
    }
}

fn finalize_fn_ret(ret: &mut Option<HrType>) {
    if let Some(HrType::Result(_, ref mut err)) = ret {
        if **err == HrType::Void {
            **err = HrType::Int;
        }
    }
}

fn infer_fn_tagged_return(
    declared_ret: &Option<HrType>,
    f: &FunctionDecl,
    prefix: &str,
    fn_rets: &BTreeMap<String, HrType>,
    aliases: &BTreeMap<String, String>,
) -> Option<HrType> {
    let mut normalized = declared_ret.clone();
    if let Some(ref mut t) = normalized {
        normalize_builtin_generic_type(t);
    }
    if matches!(
        normalized,
        Some(HrType::Option(_)) | Some(HrType::Result(_, _))
    ) {
        return normalized;
    }

    let mut locals: BTreeMap<String, HrType> = BTreeMap::new();
    for p in &f.params {
        locals.insert(p.name.clone(), p.ty.clone());
    }
    collect_local_var_hints(&f.body, &mut locals, prefix, fn_rets, aliases);

    let mut returns = Vec::new();
    collect_return_exprs(&f.body, &mut returns);
    if let Some(Stmt::ExprStmt { expr, .. }) = f.body.last() {
        returns.push(expr);
    }
    let mut try_exprs = Vec::new();
    collect_try_propagate_exprs(&f.body, &mut try_exprs);

    let try_types: Vec<HrType> = try_exprs
        .iter()
        .filter_map(|e| infer_expr_hint(e, &locals, prefix, fn_rets, aliases))
        .collect();

    let has_opt_return = returns
        .iter()
        .any(|e| matches!(e, Expr::Some { .. } | Expr::None { .. }))
        || try_types.iter().any(|t| matches!(t, HrType::Option(_)));
    let has_res_return = returns
        .iter()
        .any(|e| matches!(e, Expr::Ok { .. } | Expr::Err { .. }))
        || try_types.iter().any(|t| matches!(t, HrType::Result(_, _)));

    if has_res_return {
        let ok_ty = match normalized {
            Some(t) if t != HrType::Void => t,
            _ => HrType::or_int(returns.iter().find_map(|e| match e {
                Expr::Ok { value, .. } => infer_expr_hint(value, &locals, prefix, fn_rets, aliases),
                _ => infer_expr_hint(e, &locals, prefix, fn_rets, aliases).and_then(|t| match t {
                    HrType::Result(ok, _) if *ok != HrType::Void => Some(*ok),
                    _ => None,
                }),
            })),
        };
        let err_ty = HrType::or_void(
            returns
                .iter()
                .find_map(|e| match e {
                    Expr::Err { value, .. } => {
                        infer_expr_hint(value, &locals, prefix, fn_rets, aliases)
                            .filter(|t| *t != HrType::Void)
                    }
                    _ => infer_expr_hint(e, &locals, prefix, fn_rets, aliases).and_then(
                        |t| match t {
                            HrType::Result(_, err) if *err != HrType::Void => Some(*err),
                            _ => None,
                        },
                    ),
                })
                .or_else(|| {
                    try_types.iter().find_map(|t| match t {
                        HrType::Result(_, err) if **err != HrType::Void => Some((**err).clone()),
                        _ => None,
                    })
                }),
        );
        return Some(HrType::Result(Box::new(ok_ty), Box::new(err_ty)));
    }

    if has_opt_return {
        let inner = match normalized {
            Some(t) if t != HrType::Void => t,
            _ => HrType::or_int(returns.iter().find_map(|e| match e {
                Expr::Some { value, .. } => {
                    infer_expr_hint(value, &locals, prefix, fn_rets, aliases)
                }
                _ => None,
            })),
        };
        return Some(HrType::Option(Box::new(inner)));
    }

    normalized
}

fn collect_local_var_hints(
    stmts: &[Stmt],
    locals: &mut BTreeMap<String, HrType>,
    prefix: &str,
    fn_rets: &BTreeMap<String, HrType>,
    aliases: &BTreeMap<String, String>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::VarDecl {
                name, ty, value, ..
            } => {
                if let Some(t) = ty
                    .clone()
                    .or_else(|| infer_expr_hint(value, locals, prefix, fn_rets, aliases))
                {
                    locals.insert(name.clone(), t);
                }
            }
            Stmt::ConstDecl { name, ty, .. } => {
                locals.insert(name.clone(), ty.clone());
            }
            Stmt::Block { stmts: inner, .. }
            | Stmt::While { body: inner, .. }
            | Stmt::For { body: inner, .. }
            | Stmt::Loop { body: inner, .. } => {
                collect_local_var_hints(inner, locals, prefix, fn_rets, aliases);
            }
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                collect_local_var_hints(then_body, locals, prefix, fn_rets, aliases);
                for (_, b) in else_if_clauses {
                    collect_local_var_hints(b, locals, prefix, fn_rets, aliases);
                }
                if let Some(eb) = else_body {
                    collect_local_var_hints(eb, locals, prefix, fn_rets, aliases);
                }
            }
            Stmt::Match { arms, .. } => {
                for arm in arms {
                    collect_local_var_hints(&arm.body, locals, prefix, fn_rets, aliases);
                }
            }
            _ => {}
        }
    }
}

fn collect_try_propagate_exprs<'a>(stmts: &'a [Stmt], out: &mut Vec<&'a Expr>) {
    for stmt in stmts {
        match stmt {
            Stmt::VarDecl { value, .. }
            | Stmt::Destructure { value, .. }
            | Stmt::ConstDecl { value, .. }
            | Stmt::ExprStmt { expr: value, .. }
            | Stmt::Print { expr: value, .. }
            | Stmt::PrintErr { expr: value, .. } => collect_try_in_expr(value, out),
            Stmt::Assignment { target, value, .. } => {
                collect_try_in_expr(target, out);
                collect_try_in_expr(value, out);
            }
            Stmt::Return { value: Some(v), .. } | Stmt::Break { value: Some(v), .. } => {
                collect_try_in_expr(v, out);
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                collect_try_in_expr(condition, out);
                collect_try_propagate_exprs(then_body, out);
                for (c, b) in else_if_clauses {
                    collect_try_in_expr(c, out);
                    collect_try_propagate_exprs(b, out);
                }
                if let Some(eb) = else_body {
                    collect_try_propagate_exprs(eb, out);
                }
            }
            Stmt::While {
                condition, body, ..
            } => {
                collect_try_in_expr(condition, out);
                collect_try_propagate_exprs(body, out);
            }
            Stmt::For { iterable, body, .. } => {
                collect_try_in_expr(iterable, out);
                collect_try_propagate_exprs(body, out);
            }
            Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
                collect_try_propagate_exprs(body, out);
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                collect_try_in_expr(scrutinee, out);
                for arm in arms {
                    collect_try_propagate_exprs(&arm.body, out);
                }
            }
            _ => {}
        }
    }
}

fn collect_try_in_expr<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
    match expr {
        Expr::TryPropagate { value, .. } => {
            out.push(value);
            collect_try_in_expr(value, out);
        }
        Expr::BinaryOp { left, right, .. }
        | Expr::Index {
            object: left,
            index: right,
            ..
        }
        | Expr::Range {
            start: left,
            end: right,
            ..
        }
        | Expr::RangeInclusive {
            start: left,
            end: right,
            ..
        }
        | Expr::Yeet {
            collection: left,
            value: right,
            ..
        } => {
            collect_try_in_expr(left, out);
            collect_try_in_expr(right, out);
        }
        Expr::UnaryOp { operand: e, .. }
        | Expr::FieldAccess { object: e, .. }
        | Expr::Ref { value: e, .. }
        | Expr::RefMut { value: e, .. }
        | Expr::Deref { value: e, .. }
        | Expr::Rebound { value: e, .. }
        | Expr::Some { value: e, .. }
        | Expr::Ok { value: e, .. }
        | Expr::Err { value: e, .. }
        | Expr::Cast { value: e, .. }
        | Expr::Length { value: e, .. }
        | Expr::Withdraw { collection: e, .. }
        | Expr::Loot { handle: e, .. } => collect_try_in_expr(e, out),
        Expr::Call { callee, args, .. }
        | Expr::MethodCall {
            receiver: callee,
            args,
            ..
        } => {
            collect_try_in_expr(callee, out);
            for a in args {
                collect_try_in_expr(a, out);
            }
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for e in elements {
                collect_try_in_expr(e, out);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, e) in fields {
                collect_try_in_expr(e, out);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                collect_try_in_expr(k, out);
                collect_try_in_expr(v, out);
            }
        }
        Expr::StringInterpolation { parts, .. } => {
            for p in parts {
                if let StringPart::Expr(e) = p {
                    collect_try_in_expr(e, out);
                }
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            collect_try_in_expr(condition, out);
            collect_try_propagate_exprs(then_body, out);
            collect_try_propagate_exprs(else_body, out);
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            collect_try_in_expr(scrutinee, out);
            for arm in arms {
                collect_try_propagate_exprs(&arm.body, out);
            }
        }
        // Closures, lambdas, and side_quest blocks have their own return boundaries.
        Expr::Closure { .. } | Expr::Lambda { .. } | Expr::SideQuest { .. } => {}
        _ => {}
    }
}

fn infer_stdlib_tagged_return(segments: &[String]) -> Option<HrType> {
    if segments.len() < 2 {
        return None;
    }
    let m = segments[segments.len() - 2].as_str();
    let f = segments[segments.len() - 1].as_str();
    let res_str = |ok: HrType| Some(HrType::Result(Box::new(ok), Box::new(HrType::Str)));
    match (m, f) {
        ("io", "read_file") | ("filing", "to_gossip" | "to_gossip_pretty" | "to_policy") => {
            res_str(HrType::Str)
        }
        ("io", "write_file" | "create_dir" | "remove_file") => res_str(HrType::Void),
        ("io", "list_dir") => res_str(HrType::Array(Box::new(HrType::Str))),
        ("io", "file_size") => res_str(HrType::Int),
        ("rx", "ayo") | ("rizz", "ayo" | "yoink") => res_str(HrType::Int),
        ("rx", "sus") => Some(HrType::Option(Box::new(HrType::Str))),
        ("rx", "busted") => Some(HrType::Option(Box::new(HrType::Array(Box::new(
            HrType::Str,
        ))))),
        (
            "net",
            "tcp_listen" | "tcp_accept" | "tcp_connect" | "udp_bind" | "open_up" | "slide_into",
        ) => res_str(HrType::Int),
        ("net", "let_in") => res_str(HrType::Tuple(vec![HrType::Int, HrType::Str])),
        ("net", "tcp_read" | "tcp_read_all" | "udp_recv" | "binge" | "read_bytes")
        | ("hr", "lex" | "parse" | "interpret") => res_str(HrType::Str),
        ("net", "tcp_write" | "udp_send") => res_str(HrType::Int),
        ("net", "rant") => res_str(HrType::Void),
        ("io" | "fax", "env_var") => Some(HrType::Option(Box::new(HrType::Str))),
        ("sync", "flock_try") => Some(HrType::Option(Box::new(HrType::Int))),
        ("math", "sqrt") => Some(HrType::Float),
        ("math", "floor" | "ceil") => Some(HrType::Int),
        _ => None,
    }
}

fn lookup_fn_ret(
    callee: &Expr,
    prefix: &str,
    fn_rets: &BTreeMap<String, HrType>,
    aliases: &BTreeMap<String, String>,
) -> Option<HrType> {
    match callee {
        Expr::Ident { name, .. } => {
            if !prefix.is_empty() {
                if let Some(t) = fn_rets.get(&format!("{prefix}::{name}")) {
                    return Some(t.clone());
                }
            }
            fn_rets.get(name).cloned()
        }
        Expr::PathExpr { segments, .. } => {
            let full = segments.join("::");
            if let Some(t) = fn_rets.get(&full) {
                return Some(t.clone());
            }
            if let Some(first) = segments.first() {
                let alias_key = if prefix.is_empty() {
                    first.clone()
                } else {
                    format!("{prefix}::{first}")
                };
                if let Some(target) = aliases.get(&alias_key).or_else(|| aliases.get(first)) {
                    let rest = segments[1..].join("::");
                    let resolved = if rest.is_empty() {
                        target.clone()
                    } else {
                        format!("{target}::{rest}")
                    };
                    if let Some(t) = fn_rets.get(&resolved) {
                        return Some(t.clone());
                    }
                }
            }
            infer_stdlib_tagged_return(segments)
        }
        _ => None,
    }
}

fn infer_expr_hint(
    expr: &Expr,
    locals: &BTreeMap<String, HrType>,
    prefix: &str,
    fn_rets: &BTreeMap<String, HrType>,
    aliases: &BTreeMap<String, String>,
) -> Option<HrType> {
    match expr {
        Expr::StringLit { .. } | Expr::TemplateLit { .. } | Expr::StringInterpolation { .. } => {
            Some(HrType::Str)
        }
        Expr::BoolLit { .. } => Some(HrType::Bool),
        Expr::FloatLit { .. } => Some(HrType::Float),
        Expr::CharLit { .. } => Some(HrType::Char),
        Expr::IntLit { .. } => Some(HrType::Int),
        Expr::Ident { name, .. } => locals.get(name).cloned(),
        Expr::BinaryOp { left, op, .. } => match op {
            BinOp::Concat => Some(HrType::Str),
            BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Gt
            | BinOp::Le
            | BinOp::Ge
            | BinOp::And
            | BinOp::Or => Some(HrType::Bool),
            _ => infer_expr_hint(left, locals, prefix, fn_rets, aliases),
        },
        Expr::Cast { target_type, .. } => Some(target_type.clone()),
        Expr::StructLit { name, .. } => Some(HrType::Named(name.clone())),
        Expr::Ok { value, .. } => Some(HrType::Result(
            Box::new(HrType::or_void(infer_expr_hint(
                value, locals, prefix, fn_rets, aliases,
            ))),
            Box::new(HrType::Void),
        )),
        Expr::Err { value, .. } => Some(HrType::Result(
            Box::new(HrType::Void),
            Box::new(HrType::or_void(infer_expr_hint(
                value, locals, prefix, fn_rets, aliases,
            ))),
        )),
        Expr::Some { value, .. } => Some(HrType::Option(Box::new(HrType::or_void(
            infer_expr_hint(value, locals, prefix, fn_rets, aliases),
        )))),
        Expr::None { .. } => Some(HrType::Option(Box::new(HrType::Void))),
        Expr::Call { callee, args, .. } => {
            if let Expr::PathExpr { segments, .. } = callee.as_ref() {
                if segments.len() == 2
                    && segments[0] == "math"
                    && matches!(segments[1].as_str(), "abs" | "min" | "max" | "pow")
                {
                    if let Some(first) = args.first() {
                        if let Some(t) = infer_expr_hint(first, locals, prefix, fn_rets, aliases) {
                            return Some(t);
                        }
                    }
                }
            }
            lookup_fn_ret(callee, prefix, fn_rets, aliases)
        }
        Expr::Withdraw { collection, .. } => {
            let coll = infer_expr_hint(collection, locals, prefix, fn_rets, aliases)?;
            let base = match coll {
                HrType::Ref(inner, _) | HrType::RefMut(inner, _) => *inner,
                other => other,
            };
            match base {
                HrType::Array(elem) => Some(HrType::Option(elem)),
                _ => None,
            }
        }
        Expr::MethodCall {
            receiver, method, ..
        } => {
            if method == "to_string" {
                return Some(HrType::Str);
            }
            let recv_ty = infer_expr_hint(receiver, locals, prefix, fn_rets, aliases)?;
            let base = match recv_ty {
                HrType::Ref(inner, _) | HrType::RefMut(inner, _) => *inner,
                other => other,
            };
            match base {
                HrType::Named(tname) | HrType::Generic(tname, _) => fn_rets
                    .get(&format!("{tname}::{method}"))
                    .cloned()
                    .or_else(|| {
                        (!prefix.is_empty())
                            .then(|| {
                                fn_rets
                                    .get(&format!("{prefix}::{tname}::{method}"))
                                    .cloned()
                            })
                            .flatten()
                    }),
                HrType::HashMap(_, val) if method == "get" => Some(HrType::Option(val)),
                _ => None,
            }
        }
        Expr::TryPropagate { value, .. } => {
            match infer_expr_hint(value, locals, prefix, fn_rets, aliases)? {
                HrType::Result(ok, _) => Some(*ok),
                HrType::Option(inner) => Some(*inner),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Lowers a `Stmt::Destructure` pattern binding into canonical `Stmt::VarDecl` statements
/// for semantic analysis and code generation while preserving the original AST for formatting.
pub fn lower_destructure_stmt(
    pattern: &Pattern,
    ty: &Option<HrType>,
    value: &Expr,
    is_mutable: bool,
    span: Span,
) -> Vec<Stmt> {
    match pattern {
        Pattern::Ident(name) => vec![Stmt::VarDecl {
            name: name.clone(),
            ty: ty.clone(),
            value: value.clone(),
            is_mutable,
            span,
        }],
        Pattern::Wildcard => vec![Stmt::VarDecl {
            name: format!("_hr_discard_{}", span.start),
            ty: ty.clone(),
            value: value.clone(),
            is_mutable: false,
            span,
        }],
        Pattern::Struct { path, fields, .. } => {
            let tmp_name = format!("_hr_destruct_{}", span.start);
            let struct_name = path.join("::");
            let mut stmts = vec![Stmt::VarDecl {
                name: tmp_name.clone(),
                ty: ty.clone().or(Some(HrType::Named(struct_name))),
                value: value.clone(),
                is_mutable: false,
                span,
            }];
            let mut sub_id = 0usize;
            for (fname, fpat) in fields {
                let fexpr = Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: tmp_name.clone(),
                        span,
                    }),
                    field: fname.clone(),
                    span,
                };
                lower_destructure_binding(
                    fpat,
                    fexpr,
                    None,
                    is_mutable,
                    span,
                    &mut sub_id,
                    &mut stmts,
                );
            }
            stmts
        }
        other => {
            let tmp_name = format!("_hr_destruct_{}", span.start);
            let mut stmts = vec![Stmt::VarDecl {
                name: tmp_name.clone(),
                ty: ty.clone(),
                value: value.clone(),
                is_mutable: false,
                span,
            }];
            let mut sub_id = 0usize;
            lower_destructure_binding(
                other,
                Expr::Ident {
                    name: tmp_name,
                    span,
                },
                ty.as_ref(),
                is_mutable,
                span,
                &mut sub_id,
                &mut stmts,
            );
            stmts
        }
    }
}

fn lower_destructure_binding(
    pattern: &Pattern,
    source_expr: Expr,
    expected_ty: Option<&HrType>,
    is_mutable: bool,
    span: Span,
    sub_id: &mut usize,
    out: &mut Vec<Stmt>,
) {
    match pattern {
        Pattern::Ident(name) => out.push(Stmt::VarDecl {
            name: name.clone(),
            ty: expected_ty.cloned(),
            value: source_expr,
            is_mutable,
            span,
        }),
        Pattern::Wildcard => {}
        Pattern::Struct { path, fields, .. } => {
            let base_ident = match source_expr {
                Expr::Ident { name, .. } => name,
                other_expr => {
                    *sub_id += 1;
                    let sub_tmp = format!("_hr_destruct_{}_{}", span.start, *sub_id);
                    out.push(Stmt::VarDecl {
                        name: sub_tmp.clone(),
                        ty: expected_ty
                            .cloned()
                            .or(Some(HrType::Named(path.join("::")))),
                        value: other_expr,
                        is_mutable: false,
                        span,
                    });
                    sub_tmp
                }
            };
            for (fname, fpat) in fields {
                let fexpr = Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: base_ident.clone(),
                        span,
                    }),
                    field: fname.clone(),
                    span,
                };
                lower_destructure_binding(fpat, fexpr, None, is_mutable, span, sub_id, out);
            }
        }
        Pattern::Tuple(elems) => {
            let base_ident = match source_expr {
                Expr::Ident { name, .. } => name,
                other_expr => {
                    *sub_id += 1;
                    let sub_tmp = format!("_hr_destruct_{}_{}", span.start, *sub_id);
                    out.push(Stmt::VarDecl {
                        name: sub_tmp.clone(),
                        ty: expected_ty.cloned(),
                        value: other_expr,
                        is_mutable: false,
                        span,
                    });
                    sub_tmp
                }
            };
            let tuple_tys = match expected_ty {
                Some(HrType::Tuple(ts)) => Some(ts.as_slice()),
                _ => None,
            };
            for (idx, elem_pat) in elems.iter().enumerate() {
                let elem_ty = tuple_tys.and_then(|ts| ts.get(idx));
                let idx_expr = Expr::Index {
                    object: Box::new(Expr::Ident {
                        name: base_ident.clone(),
                        span,
                    }),
                    index: Box::new(Expr::IntLit {
                        value: idx as i64,
                        span,
                    }),
                    span,
                };
                lower_destructure_binding(
                    elem_pat, idx_expr, elem_ty, is_mutable, span, sub_id, out,
                );
            }
        }
        _ => {}
    }
}
