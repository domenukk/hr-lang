use core::fmt::Write;

use super::*;

#[inline]
pub(crate) fn write_i64(out: &mut String, val: i64) {
    if val >= 0 {
        write_u64(out, val as u64);
    } else if val == i64::MIN {
        out.push_str("0x8000000000000000");
    } else {
        out.push_str(token::LIT_SUB);
        out.push(' ');
        write_u64(out, val.unsigned_abs());
    }
}

#[inline]
pub(crate) fn write_u64(out: &mut String, mut val: u64) {
    if val == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 20];
    let mut pos = buf.len();
    while val > 0 {
        pos -= 1;
        buf[pos] = b'0' + (val % 10) as u8;
        val /= 10;
    }
    match core::str::from_utf8(&buf[pos..]) {
        Ok(s) => out.push_str(s),
        Err(err) => unreachable!("ASCII decimal buffer must be valid UTF-8: {err}"),
    }
}

pub(crate) fn write_params(out: &mut String, params: &[Param]) {
    for (idx, p) in params.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        if p.name == "self" {
            match &p.ty {
                HrType::SelfType => {
                    out.push_str(token::KW_ME);
                    continue;
                }
                HrType::Ref(inner, lt) if matches!(**inner, HrType::SelfType) => {
                    out.push_str(token::LIT_REF);
                    if let Some(l) = lt {
                        if let Err(err) = write!(out, "{l} ") {
                            unreachable!("formatting into String cannot fail: {err}");
                        }
                    }
                    out.push_str(token::KW_ME);
                    continue;
                }
                HrType::RefMut(inner, lt) if matches!(**inner, HrType::SelfType) => {
                    out.push_str(token::LIT_REF_MUT);
                    if let Some(l) = lt {
                        if let Err(err) = write!(out, " {l}") {
                            unreachable!("formatting into String cannot fail: {err}");
                        }
                    }
                    out.push(' ');
                    out.push_str(token::KW_ME);
                    continue;
                }
                HrType::Ref(..) | HrType::RefMut(..) => {
                    write_type(out, &p.ty);
                    out.push(' ');
                    out.push_str(token::KW_ME);
                    continue;
                }
                _ => {}
            }
        }
        if p.is_mutable {
            out.push_str(token::KW_JK);
            out.push(' ');
        }
        write_type(out, &p.ty);
        out.push(' ');
        out.push_str(&p.name);
        if let Some(ref default_expr) = p.default_value {
            out.push(' ');
            out.push_str(token::KW_LOWKEY);
            out.push(' ');
            write_expr(out, default_expr);
        }
    }
}

pub(crate) fn format_params(params: &[Param]) -> String {
    let mut out = String::new();
    write_params(&mut out, params);
    out
}

/// Writes a `::`-separated qualified identifier using HR-Lang possessive syntax (`models' Ticket`).
pub(crate) fn write_qualified_name(out: &mut String, name: &str) {
    if !name.contains("::") {
        out.push_str(name);
        return;
    }
    let mut prev: Option<&str> = None;
    for seg in name.split("::") {
        if let Some(p) = prev {
            out.push_str(possessive_form(p));
            out.push(' ');
        }
        out.push_str(seg);
        prev = Some(seg);
    }
}

/// Write a type directly into `out` without allocating intermediate `String`s.
#[inline]
pub(crate) fn write_type(out: &mut String, ty: &HrType) {
    match ty {
        HrType::Named(name) if name.contains("::") => write_qualified_name(out, name),
        HrType::Generic(name, args) if name.contains("::") => {
            write_qualified_name(out, name);
            out.push('[');
            for (i, arg) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_type(out, arg);
            }
            out.push(']');
        }
        _ => {
            if let Err(err) = write!(out, "{ty}") {
                unreachable!("formatting into String cannot fail: {err}");
            }
        }
    }
}

/// Format a type to its HR-Lang source representation.
pub(crate) fn format_type(ty: &HrType) -> String {
    let mut out = String::with_capacity(16);
    write_type(&mut out, ty);
    out
}

#[inline]
fn write_escaped_string(out: &mut String, s: &str) {
    let bytes = s.as_bytes();
    let needs_escape = bytes.iter().enumerate().any(|(i, &b)| {
        matches!(b, b'\n' | b'\t' | b'\r' | b'\\' | b'"' | b'\0')
            || (i == 0 && b == b'{')
            || (b == b'}'
                && (bytes.get(i + 1) == Some(&b'}')
                    || (i > 0 && bytes[i - 1] == b'}')
                    || (i + 1 == bytes.len() && !(i > 1 && bytes[i - 1] == b'{'))))
    });
    if !needs_escape {
        out.push_str(s);
        return;
    }
    for (byte_idx, ch) in s.char_indices() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\0' => out.push_str("\\0"),
            '{' if byte_idx == 0 => out.push_str("\\u{7b}"),
            '}' if bytes.get(byte_idx + 1) == Some(&b'}')
                || (byte_idx > 0 && bytes[byte_idx - 1] == b'}')
                || (byte_idx + 1 == bytes.len()
                    && !(byte_idx > 1 && bytes[byte_idx - 1] == b'{')) =>
            {
                out.push_str("\\u{7d}");
            }
            c => out.push(c),
        }
    }
}

#[inline]
fn write_escaped_char(out: &mut String, ch: char) {
    match ch {
        '\n' => out.push_str("\\n"),
        '\t' => out.push_str("\\t"),
        '\r' => out.push_str("\\r"),
        '\\' => out.push_str("\\\\"),
        '\'' => out.push_str("\\'"),
        '\0' => out.push_str("\\0"),
        c => out.push(c),
    }
}

/// Write an expression directly into `out` with zero intermediate heap allocations.
pub(crate) fn write_expr(out: &mut String, expr: &Expr) {
    match expr {
        Expr::IntLit { value, .. } => write_i64(out, *value),
        Expr::FloatLit { value, .. } => {
            if let Some(rest) = value.strip_prefix('-') {
                out.push_str(token::LIT_SUB);
                out.push(' ');
                out.push_str(rest);
            } else {
                out.push_str(value);
            }
        }
        Expr::StringLit { value, .. } => {
            out.push_str("{{");
            write_escaped_string(out, value);
            out.push_str("}}");
        }
        Expr::CharLit { value, .. } => {
            out.push('\'');
            write_escaped_char(out, *value);
            out.push('\'');
        }
        Expr::BoolLit { value: true, .. } => out.push_str(token::KW_LOVE),
        Expr::BoolLit { value: false, .. } => out.push_str(token::KW_NAH),
        Expr::Ident { name, .. } => out.push_str(name),
        Expr::BinaryOp {
            left, op, right, ..
        } => {
            write_expr_with_parens(out, left, Some(*op), true);
            out.push(' ');
            out.push_str(format_binop(op));
            out.push(' ');
            write_expr_with_parens(out, right, Some(*op), false);
        }
        Expr::UnaryOp { op, operand, .. } => {
            out.push_str(format_unaryop(op));
            out.push(' ');
            write_subexpr_min_prec(out, operand, PREC_UNARY);
        }
        Expr::Call {
            callee,
            args,
            labels,
            ..
        } => {
            write_postfix_target(out, callee);
            if args.is_empty() {
                out.push_str(" //");
            } else {
                out.push(' ');
                for (idx, (arg, label)) in args
                    .iter()
                    .zip(labels.iter().chain(core::iter::repeat(&None)))
                    .enumerate()
                {
                    if idx > 0 {
                        out.push_str(" / ");
                    }
                    write_slash_arg(out, arg);
                    if let Some(name) = label {
                        out.push(' ');
                        out.push_str(name);
                    }
                }
                out.push_str(" //");
            }
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
            labels,
            ..
        } => {
            let start = out.len();
            write_postfix_target(out, receiver);
            if &out[start..] == token::KW_ME {
                out.truncate(start);
                out.push_str(token::KW_MY);
                out.push(' ');
            } else {
                let poss = possessive_form(&out[start..]);
                out.push_str(poss);
                out.push(' ');
            }
            out.push_str(method);
            if args.is_empty() {
                out.push_str(" //");
            } else {
                out.push(' ');
                for (idx, (arg, label)) in args
                    .iter()
                    .zip(labels.iter().chain(core::iter::repeat(&None)))
                    .enumerate()
                {
                    if idx > 0 {
                        out.push_str(" / ");
                    }
                    write_slash_arg(out, arg);
                    if let Some(name) = label {
                        out.push(' ');
                        out.push_str(name);
                    }
                }
                out.push_str(" //");
            }
        }
        Expr::FieldAccess { object, field, .. } => {
            let start = out.len();
            write_postfix_target(out, object);
            if &out[start..] == token::KW_ME {
                out.truncate(start);
                out.push_str(token::KW_MY);
                out.push(' ');
            } else {
                let poss = possessive_form(&out[start..]);
                out.push_str(poss);
                out.push(' ');
            }
            out.push_str(field);
        }
        Expr::Index { object, index, .. } => {
            write_postfix_target(out, object);
            out.push('@');
            write_subexpr_min_prec(out, index, PREC_ATOM);
        }
        Expr::ArrayLit { elements, .. } => {
            out.push('[');
            for (idx, elem) in elements.iter().enumerate() {
                if idx > 0 {
                    out.push_str(", ");
                }
                write_expr(out, elem);
            }
            out.push(']');
        }
        Expr::TupleLit { elements, .. } => {
            out.push('(');
            if elements.len() == 1 {
                write_expr(out, &elements[0]);
                out.push(',');
            } else {
                for (idx, elem) in elements.iter().enumerate() {
                    if idx > 0 {
                        out.push_str(", ");
                    }
                    write_expr(out, elem);
                }
            }
            out.push(')');
        }
        Expr::HashMapLit { entries, .. } => {
            out.push_str("{| ");
            for (idx, (k, v)) in entries.iter().enumerate() {
                if idx > 0 {
                    out.push_str(", ");
                }
                write_expr(out, k);
                out.push_str(": ");
                write_expr(out, v);
            }
            out.push_str(" |}");
        }
        Expr::StructLit { name, fields, .. } => {
            write_qualified_name(out, name);
            out.push_str(" {| ");
            for (idx, (k, v)) in fields.iter().enumerate() {
                if idx > 0 {
                    out.push_str(", ");
                }
                out.push_str(k);
                out.push_str(": ");
                write_expr(out, v);
            }
            out.push_str(" |}");
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            out.push_str("vibe ");
            write_expr(out, condition);
            out.push_str(" {uwu} ");
            write_stmt_list_inline(out, then_body);
            out.push_str(" {owo} mid {uwu} ");
            write_stmt_list_inline(out, else_body);
            out.push_str(" {owo}");
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            out.push_str("vibe_check ");
            write_expr(out, scrutinee);
            out.push_str(" {uwu}");
            for arm in arms {
                out.push_str(" |> ");
                write_pattern(out, &arm.pattern);
                out.push_str(" => ");
                write_stmt_list_inline(out, &arm.body);
                out.push(' ');
                out.push_str(token::LIT_MATCH_ARM_END);
            }
            out.push_str(" {owo}");
        }
        Expr::Closure { params, body, .. } => {
            out.push_str("\\~/ |");
            write_params(out, params);
            out.push_str("| => ");
            write_expr(out, body);
            out.push_str(" /~\\");
        }
        Expr::Lambda { params, body, .. } => {
            out.push_str("\\~/ |");
            write_params(out, params);
            out.push_str("| => ");
            write_stmt_list_inline(out, body);
            out.push_str(" /~\\");
        }
        Expr::Some { value, .. } => {
            out.push_str(token::KW_BET);
            out.push('(');
            write_expr(out, value);
            out.push(')');
        }
        Expr::None { .. } => out.push_str(token::KW_NOPE),
        Expr::Ok { value, .. } => {
            out.push_str(token::KW_NICE);
            out.push('(');
            write_expr(out, value);
            out.push(')');
        }
        Expr::Err { value, .. } => {
            out.push_str(token::KW_DANG);
            out.push('(');
            write_expr(out, value);
            out.push(')');
        }
        Expr::Ref { value, .. } => {
            out.push_str(token::LIT_REF);
            write_subexpr_min_prec(out, value, PREC_UNARY);
        }
        Expr::RefMut { value, .. } => {
            out.push_str(token::LIT_REF_MUT);
            out.push(' ');
            write_subexpr_min_prec(out, value, PREC_UNARY);
        }
        Expr::Deref { value, .. } => {
            out.push_str(token::LIT_DEREF);
            write_subexpr_min_prec(out, value, PREC_UNARY);
        }
        Expr::Rebound { value, .. } => {
            out.push_str(token::KW_REBOUND);
            out.push('(');
            write_expr(out, value);
            out.push(')');
        }
        Expr::Cast {
            value, target_type, ..
        } => {
            let need_parens =
                matches!(**value, Expr::Cast { .. }) || expr_precedence(value) < PREC_POSTFIX;
            if need_parens {
                out.push('(');
                write_expr(out, value);
                out.push(')');
            } else {
                write_expr(out, value);
            }
            out.push(' ');
            out.push_str(token::LIT_CAST);
            out.push(' ');
            write_type(out, target_type);
        }
        Expr::Range { start, end, .. } => {
            write_subexpr_min_prec(out, start, PREC_MULTIPLICATIVE);
            out.push_str(token::LIT_RANGE_EXCL);
            write_subexpr_min_prec(out, end, PREC_MULTIPLICATIVE);
        }
        Expr::RangeInclusive { start, end, .. } => {
            write_subexpr_min_prec(out, start, PREC_MULTIPLICATIVE);
            out.push_str(token::LIT_RANGE_INCL);
            write_subexpr_min_prec(out, end, PREC_MULTIPLICATIVE);
        }
        Expr::StringInterpolation { parts, .. } => {
            out.push_str("{{{");
            for part in parts {
                match part {
                    StringPart::Literal(text) => out.push_str(text),
                    StringPart::Expr(e) => {
                        out.push_str("{{");
                        write_expr(out, e);
                        out.push_str("}}");
                    }
                }
            }
            if out.ends_with('}') {
                out.push(' ');
            }
            out.push_str("}}}");
        }
        Expr::Length { value, .. } => {
            out.push('#');
            write_subexpr_min_prec(out, value, PREC_UNARY);
        }
        Expr::TryPropagate { value, .. } => {
            write_subexpr_min_prec(out, value, PREC_POSTFIX);
            out.push(' ');
            out.push_str(token::KW_SEP);
        }
        Expr::PathExpr { segments, .. } => write_path(out, segments),
        Expr::SelfRef { .. } => out.push_str(token::KW_ME),
        Expr::Yeet {
            collection, value, ..
        } => {
            out.push_str(token::KW_YEET);
            out.push(' ');
            write_slash_arg(out, collection);
            out.push(' ');
            out.push_str(token::LIT_ARG_SEP);
            out.push(' ');
            write_slash_arg(out, value);
            out.push(' ');
            out.push_str(token::LIT_CALL_END);
        }
        Expr::Withdraw { collection, .. } => {
            out.push_str(token::KW_WITHDRAW);
            out.push(' ');
            write_slash_arg(out, collection);
            out.push(' ');
            out.push_str(token::LIT_CALL_END);
        }
        Expr::TemplateLit { source, .. } => {
            let mut max_close_run = 0usize;
            let mut cur_run = 0usize;
            for &b in source.as_bytes() {
                if b == b'}' {
                    cur_run += 1;
                    max_close_run = max_close_run.max(cur_run);
                } else {
                    cur_run = 0;
                }
            }
            let brace_count = (max_close_run + 1).max(3);
            for _ in 0..brace_count {
                out.push('{');
            }
            if source.starts_with('\n') || source.starts_with("\r\n") || source.starts_with('{') {
                out.push('\n');
            }
            out.push_str(source);
            if source.ends_with('}') || source.ends_with('\n') || source.ends_with('\r') {
                out.push('\n');
            }
            for _ in 0..brace_count {
                out.push('}');
            }
        }
        Expr::SideQuest { body, .. } => {
            out.push_str(token::KW_SIDE_QUEST);
            out.push(' ');
            out.push_str(token::LIT_BLOCK_OPEN);
            out.push(' ');
            write_stmt_list_inline(out, body);
            out.push(' ');
            out.push_str(token::LIT_BLOCK_CLOSE);
        }
        Expr::Loot { handle, .. } => {
            out.push_str(token::KW_LOOT);
            out.push(' ');
            write_slash_arg(out, handle);
            out.push(' ');
            out.push_str(token::LIT_CALL_END);
        }
    }
}

const PREC_OPEN: u8 = 1;
const PREC_ADDITIVE: u8 = 10;
const PREC_MULTIPLICATIVE: u8 = 11;
const PREC_UNARY: u8 = 13;
const PREC_POSTFIX: u8 = 14;
const PREC_ATOM: u8 = 15;

fn expr_precedence(expr: &Expr) -> u8 {
    match expr {
        Expr::IfExpr { .. }
        | Expr::MatchExpr { .. }
        | Expr::Closure { .. }
        | Expr::Lambda { .. }
        | Expr::SideQuest { .. } => PREC_OPEN,
        Expr::BinaryOp { op, .. } => binop_precedence(*op),
        Expr::Range { .. } | Expr::RangeInclusive { .. } => PREC_ADDITIVE,
        Expr::UnaryOp { .. }
        | Expr::Ref { .. }
        | Expr::RefMut { .. }
        | Expr::Deref { .. }
        | Expr::Rebound { .. }
        | Expr::Length { .. } => PREC_UNARY,
        Expr::Call { .. }
        | Expr::MethodCall { .. }
        | Expr::FieldAccess { .. }
        | Expr::Index { .. }
        | Expr::Cast { .. }
        | Expr::TryPropagate { .. }
        | Expr::Yeet { .. }
        | Expr::Withdraw { .. }
        | Expr::Loot { .. } => PREC_POSTFIX,
        Expr::IntLit { value, .. } if *value < 0 && *value != i64::MIN => PREC_UNARY,
        Expr::FloatLit { value, .. } if value.starts_with('-') => PREC_UNARY,
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::StringLit { .. }
        | Expr::CharLit { .. }
        | Expr::BoolLit { .. }
        | Expr::Ident { .. }
        | Expr::PathExpr { .. }
        | Expr::SelfRef { .. }
        | Expr::ArrayLit { .. }
        | Expr::TupleLit { .. }
        | Expr::HashMapLit { .. }
        | Expr::StructLit { .. }
        | Expr::Some { .. }
        | Expr::None { .. }
        | Expr::Ok { .. }
        | Expr::Err { .. }
        | Expr::StringInterpolation { .. }
        | Expr::TemplateLit { .. } => PREC_ATOM,
    }
}

fn is_slash_terminated(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Call { .. }
            | Expr::MethodCall { .. }
            | Expr::Yeet { .. }
            | Expr::Withdraw { .. }
            | Expr::Loot { .. }
    )
}

fn contains_unparenthesized_slash_call(expr: &Expr) -> bool {
    if is_slash_terminated(expr) {
        return true;
    }
    match expr {
        Expr::BinaryOp { left, right, .. }
        | Expr::Range {
            start: left,
            end: right,
            ..
        }
        | Expr::RangeInclusive {
            start: left,
            end: right,
            ..
        } => {
            contains_unparenthesized_slash_call(left) || contains_unparenthesized_slash_call(right)
        }
        Expr::UnaryOp { operand: sub, .. }
        | Expr::Ref { value: sub, .. }
        | Expr::RefMut { value: sub, .. }
        | Expr::Deref { value: sub, .. }
        | Expr::Length { value: sub, .. }
        | Expr::Cast { value: sub, .. }
        | Expr::TryPropagate { value: sub, .. }
        | Expr::FieldAccess { object: sub, .. } => contains_unparenthesized_slash_call(sub),
        Expr::Index { object, index, .. } => {
            contains_unparenthesized_slash_call(object)
                || contains_unparenthesized_slash_call(index)
        }
        _ => false,
    }
}

#[inline]
fn write_subexpr_min_prec(out: &mut String, expr: &Expr, min_prec: u8) {
    if expr_precedence(expr) < min_prec {
        out.push('(');
        write_expr(out, expr);
        out.push(')');
    } else {
        write_expr(out, expr);
    }
}

#[inline]
fn write_postfix_target(out: &mut String, expr: &Expr) {
    if expr_precedence(expr) < PREC_POSTFIX || is_slash_terminated(expr) {
        out.push('(');
        write_expr(out, expr);
        out.push(')');
    } else {
        write_expr(out, expr);
    }
}

#[inline]
fn write_slash_arg(out: &mut String, expr: &Expr) {
    if contains_unparenthesized_slash_call(expr) {
        out.push('(');
        write_expr(out, expr);
        out.push(')');
    } else {
        write_expr(out, expr);
    }
}

#[inline]
pub(crate) fn write_expr_with_parens(
    out: &mut String,
    expr: &Expr,
    parent_op: Option<BinOp>,
    is_left: bool,
) {
    if let Some(pop) = parent_op {
        let child_prec = expr_precedence(expr);
        let parent_prec = binop_precedence(pop);
        let is_right_assoc = matches!(pop, BinOp::Pow);
        let same_prec_needs_parens = if child_prec == parent_prec {
            if is_right_assoc {
                is_left
            } else {
                !is_left
            }
        } else {
            false
        };
        if child_prec < parent_prec || same_prec_needs_parens || is_slash_terminated(expr) {
            out.push('(');
            write_expr(out, expr);
            out.push(')');
            return;
        }
    }
    write_expr(out, expr);
}

/// Returns an integer precedence for a binary operator (matching `src/parser/expr.rs` `Prec`).
pub(crate) fn binop_precedence(op: BinOp) -> u8 {
    match op {
        BinOp::Or => 2,
        BinOp::And => 3,
        BinOp::Eq | BinOp::Ne => 4,
        BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => 5,
        BinOp::BitOr => 6,
        BinOp::BitXor => 7,
        BinOp::BitAnd => 8,
        BinOp::Shl | BinOp::Shr => 9,
        BinOp::Add | BinOp::Sub | BinOp::Concat => 10,
        BinOp::Mul | BinOp::Div | BinOp::Mod => 11,
        BinOp::Pow => 12,
    }
}

/// Format a binary operator to its HR-Lang source representation.
pub(crate) fn format_binop(op: &BinOp) -> &'static str {
    op.as_str()
}

/// Format a unary operator to its HR-Lang source representation.
pub(crate) fn format_unaryop(op: &UnaryOp) -> &'static str {
    op.as_str()
}

pub(crate) fn write_pattern(out: &mut String, pat: &Pattern) {
    match pat {
        Pattern::Literal(expr) => write_expr(out, expr),
        Pattern::Ident(name) => out.push_str(name),
        Pattern::Variant { path, bindings } => {
            write_path(out, path);
            if !bindings.is_empty() {
                out.push('(');
                for (idx, b) in bindings.iter().enumerate() {
                    if idx > 0 {
                        out.push_str(", ");
                    }
                    write_pattern(out, b);
                }
                out.push(')');
            }
        }
        Pattern::Struct {
            path,
            fields,
            has_rest,
        } => {
            write_path(out, path);
            out.push_str(" {| ");
            for (idx, (fname, pat)) in fields.iter().enumerate() {
                if idx > 0 {
                    out.push_str(", ");
                }
                if fname.is_empty() {
                    write_pattern(out, pat);
                } else {
                    out.push_str(fname);
                    if !matches!(pat, Pattern::Ident(id) if id == fname) {
                        out.push_str(": ");
                        write_pattern(out, pat);
                    }
                }
            }
            if *has_rest {
                if !fields.is_empty() {
                    out.push_str(", ");
                }
                out.push_str(token::LIT_RANGE_EXCL);
            }
            out.push_str(" |}");
        }
        Pattern::Tuple(elems) => {
            out.push('(');
            for (idx, elem) in elems.iter().enumerate() {
                if idx > 0 {
                    out.push_str(", ");
                }
                write_pattern(out, elem);
            }
            out.push(')');
        }
        Pattern::Wildcard => out.push('_'),
        Pattern::Some(inner) => {
            out.push_str(token::KW_BET);
            out.push('(');
            write_pattern(out, inner);
            out.push(')');
        }
        Pattern::None => out.push_str(token::KW_NOPE),
        Pattern::Ok(inner) => {
            out.push_str(token::KW_NICE);
            out.push('(');
            write_pattern(out, inner);
            out.push(')');
        }
        Pattern::Err(inner) => {
            out.push_str(token::KW_DANG);
            out.push('(');
            write_pattern(out, inner);
            out.push(')');
        }
    }
}

/// Unwrap a single `Stmt::Block` wrapper from a match arm body.
pub(crate) fn unwrap_match_arm_body(body: &[Stmt]) -> &[Stmt] {
    if body.len() == 1 {
        if let Stmt::Block { stmts, .. } = &body[0] {
            return stmts;
        }
    }
    body
}

/// Check if a statement is simple enough to format on one line in a match arm.
pub(crate) fn is_simple_stmt(stmt: &Stmt) -> bool {
    matches!(
        stmt,
        Stmt::ExprStmt { .. }
            | Stmt::Print { .. }
            | Stmt::PrintErr { .. }
            | Stmt::ReadIn { .. }
            | Stmt::Break { .. }
            | Stmt::Continue { .. }
            | Stmt::Return { .. }
            | Stmt::Assignment { .. }
            | Stmt::VarDecl { .. }
            | Stmt::Destructure { .. }
            | Stmt::ConstDecl { .. }
            | Stmt::Ghosted { .. }
    )
}

pub(crate) fn write_destructure_inline(
    out: &mut String,
    pattern: &Pattern,
    ty: &Option<HrType>,
    value: &Expr,
    is_mutable: bool,
) {
    out.push_str(if is_mutable {
        token::KW_JK
    } else {
        token::KW_FR
    });
    out.push(' ');
    if let Some(t) = ty {
        write_type(out, t);
        out.push(' ');
    }
    write_pattern(out, pattern);
    out.push_str(" ~> ");
    write_expr(out, value);
    out.push(' ');
    out.push_str(token::LIT_TERMINATOR);
}

pub(crate) fn write_var_decl_inline(
    out: &mut String,
    name: &str,
    ty: &Option<HrType>,
    value: &Expr,
    is_mutable: bool,
) {
    out.push_str(if is_mutable {
        token::KW_JK
    } else {
        token::KW_FR
    });
    out.push(' ');
    if let Some(t) = ty {
        write_type(out, t);
        out.push(' ');
    }
    out.push_str(name);
    out.push_str(" ~> ");
    if ty.as_ref().is_some_and(HrType::is_unsigned_int) {
        if let Expr::IntLit { value: v, .. } = value {
            if *v < 0 {
                out.push_str(&alloc::format!("0x{:x}", *v as u64));
            } else {
                write_expr(out, value);
            }
        } else {
            write_expr(out, value);
        }
    } else {
        write_expr(out, value);
    }
    out.push(' ');
    out.push_str(token::LIT_TERMINATOR);
}

pub(crate) fn write_single_stmt(out: &mut String, stmt: &Stmt) {
    match stmt {
        Stmt::Print { expr, .. } => {
            out.push_str(token::KW_NGL);
            out.push(' ');
            write_expr(out, expr);
            out.push(' ');
            out.push_str(token::LIT_TERMINATOR);
        }
        Stmt::PrintErr { expr, .. } => {
            out.push_str(token::KW_COPE);
            out.push(' ');
            write_expr(out, expr);
            out.push(' ');
            out.push_str(token::LIT_TERMINATOR);
        }
        Stmt::ExprStmt { expr, .. } => {
            write_expr(out, expr);
            out.push(' ');
            out.push_str(token::LIT_TERMINATOR);
        }
        Stmt::Return { value: Some(v), .. } => {
            out.push_str(token::KW_COOKED);
            out.push(' ');
            write_expr(out, v);
            out.push(' ');
            out.push_str(token::LIT_TERMINATOR);
        }
        Stmt::Return { value: None, .. } => {
            out.push_str(token::KW_COOKED);
            out.push(' ');
            out.push_str(token::LIT_TERMINATOR);
        }
        Stmt::Break { value: Some(v), .. } => {
            out.push_str(token::KW_DIP);
            out.push(' ');
            write_expr(out, v);
            out.push(' ');
            out.push_str(token::LIT_TERMINATOR);
        }
        Stmt::Break { value: None, .. } => {
            out.push_str(token::KW_DIP);
            out.push(' ');
            out.push_str(token::LIT_TERMINATOR);
        }
        Stmt::Continue { .. } => {
            out.push_str(token::KW_CONTINUE);
            out.push(' ');
            out.push_str(token::LIT_TERMINATOR);
        }
        Stmt::Assignment { target, value, .. } => {
            write_expr(out, target);
            out.push_str(" ~> ");
            write_expr(out, value);
            out.push(' ');
            out.push_str(token::LIT_TERMINATOR);
        }
        Stmt::VarDecl {
            name,
            ty,
            value,
            is_mutable,
            ..
        } => write_var_decl_inline(out, name, ty, value, *is_mutable),
        Stmt::Destructure {
            pattern,
            ty,
            value,
            is_mutable,
            ..
        } => write_destructure_inline(out, pattern, ty, value, *is_mutable),
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => {
            out.push_str("grind ");
            out.push_str(variable);
            out.push_str(" <-- ");
            write_expr(out, iterable);
            out.push_str(" {uwu} ");
            write_stmt_list_inline(out, body);
            out.push_str(" {owo}");
        }
        Stmt::While {
            condition, body, ..
        } => {
            out.push_str("doomscroll ");
            write_expr(out, condition);
            out.push_str(" {uwu} ");
            write_stmt_list_inline(out, body);
            out.push_str(" {owo}");
        }
        Stmt::Loop { body, .. } => {
            out.push_str("yolo {uwu} ");
            write_stmt_list_inline(out, body);
            out.push_str(" {owo}");
        }
        Stmt::Block { stmts, .. } => {
            out.push_str("{uwu} ");
            write_stmt_list_inline(out, stmts);
            out.push_str(" {owo}");
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            out.push_str("vibe ");
            write_expr(out, condition);
            out.push_str(" {uwu} ");
            write_stmt_list_inline(out, then_body);
            for (elif_cond, elif_body) in else_if_clauses {
                out.push_str(" {owo} hold ");
                write_expr(out, elif_cond);
                out.push_str(" {uwu} ");
                write_stmt_list_inline(out, elif_body);
            }
            if let Some(el_body) = else_body {
                out.push_str(" {owo} mid {uwu} ");
                write_stmt_list_inline(out, el_body);
            }
            out.push_str(" {owo}");
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            out.push_str("vibe_check ");
            write_expr(out, scrutinee);
            out.push_str(" {uwu}");
            for arm in arms {
                out.push_str(" |> ");
                write_pattern(out, &arm.pattern);
                out.push_str(" => ");
                write_stmt_list_inline(out, &arm.body);
                out.push(' ');
                out.push_str(token::LIT_MATCH_ARM_END);
            }
            out.push_str(" {owo}");
        }
        Stmt::ConstDecl {
            name, ty, value, ..
        } => {
            out.push_str(token::KW_OG);
            out.push(' ');
            write_type(out, ty);
            out.push(' ');
            out.push_str(name);
            out.push_str(" ~> ");
            write_expr(out, value);
            out.push(' ');
            out.push_str(token::LIT_TERMINATOR);
        }
        Stmt::ReadIn { target, .. } => {
            out.push_str(token::LIT_READ_IN);
            out.push(' ');
            out.push_str(target);
            out.push(' ');
            out.push_str(token::LIT_TERMINATOR);
        }
        Stmt::Ghosted { name, .. } => {
            out.push_str(token::KW_GHOSTED);
            out.push(' ');
            out.push_str(name);
            out.push(' ');
            out.push_str(token::LIT_TERMINATOR);
        }
    }
}

pub(crate) fn write_stmt_list_inline(out: &mut String, stmts: &[Stmt]) {
    for (idx, stmt) in stmts.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        write_single_stmt(out, stmt);
    }
}

/// Get the span of an Item.
pub(crate) fn item_span(item: &Item) -> crate::span::Span {
    match item {
        Item::Function(f) => f.span,
        Item::Struct(s) => s.span,
        Item::Enum(e) => e.span,
        Item::Trait(t) => t.span,
        Item::Impl(i) => i.span,
        Item::Module(m) => m.span,
        Item::Import(i) => i.span,
        Item::ExternBlock(e) => e.span,
        Item::TypeAlias { span, .. } => *span,
        Item::Stan(s) => s.span,
        Item::Stmt(s) => s.span(),
    }
}

/// Public entry point: format HR-Lang source code.
///
/// Parses the source into an AST and pretty-prints it back with consistent
/// style. If parsing fails, the original source is returned unchanged.
pub fn format_source(source: &str) -> String {
    let tokens = match crate::lexer::tokenize(source) {
        Ok(t) => t,
        Err(_lex_errs) => return source.to_string(),
    };
    let program = match crate::parser::parse(tokens) {
        Ok(p) => p,
        Err(_parse_errs) => return source.to_string(),
    };
    let formatter = Formatter::new(source);
    formatter.format(&program)
}

/// Returns the possessive suffix for a word, following English grammar.
pub(crate) fn possessive_form(word: &str) -> &'static str {
    if word == token::KW_ME {
        token::LIT_POSSESSIVE_S
    } else if word.ends_with('s')
        || word.ends_with('x')
        || word.ends_with('z')
        || word.ends_with("sh")
        || word.ends_with("ch")
    {
        token::LIT_POSSESSIVE_BARE
    } else {
        token::LIT_POSSESSIVE_S
    }
}

pub(crate) fn write_path(out: &mut String, segments: &[String]) {
    for (i, seg) in segments.iter().enumerate() {
        if i > 0 {
            let prev = &segments[i - 1];
            out.push_str(possessive_form(prev));
            out.push(' ');
        }
        out.push_str(seg);
    }
}

pub(crate) fn format_path(segments: &[String]) -> String {
    let mut result = String::new();
    write_path(&mut result, segments);
    result
}
