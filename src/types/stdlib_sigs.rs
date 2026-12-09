use alloc::{boxed::Box, format, string::ToString, vec, vec::Vec};

use super::{
    env::TypeEnv, fmt_type, infer_expr_type, resolve_type_via_aliases, stdlib_sig, type_err,
    HrType, Span, DYNAMIC_VALUE_TYPE_NAME,
};
use crate::{ast::Expr, error::HrError};

/// Type-checks overloaded `math` functions (`abs`, `min`, `max`, `sqrt`, `pow`) that accept
/// both `d-_-b` and `d-__-b`, preserving integer return types for integer operands and returning
/// `d-__-b` for floating-point operands (and always `d-__-b` for `sqrt`).
pub(super) fn try_infer_stdlib_math_call(
    env: &mut TypeEnv,
    func_name: &str,
    args: &[Expr],
    labels: &[Option<alloc::string::String>],
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    if env.has_user_function(func_name) {
        return None;
    }
    let op = match func_name {
        "abs" | "math::abs" => "abs",
        "sqrt" | "math::sqrt" => "sqrt",
        "min" | "math::min" => "min",
        "max" | "math::max" => "max",
        "pow" | "math::pow" => "pow",
        _ => return None,
    };
    let expected_arity: usize = if matches!(op, "abs" | "sqrt") { 1 } else { 2 };
    if args.len() != expected_arity {
        errors.push(type_err(
            format!(
                "'{func_name}' wants {expected_arity} args, got {}. Read the room! 🧐",
                args.len()
            ),
            Some(*span),
        ));
        for arg in args {
            infer_expr_type(env, arg, errors);
        }
        return Some(if op == "sqrt" {
            HrType::Float
        } else {
            HrType::Int
        });
    }
    let param_names: [&str; 2] = match op {
        "abs" | "sqrt" => ["x", ""],
        "pow" => ["base", "exp"],
        _ => ["a", "b"],
    };
    for lbl in labels.iter().flatten() {
        if !param_names[..expected_arity].contains(&lbl.as_str()) {
            errors.push(type_err(
                format!("No parameter named '{lbl}' on '{func_name}'."),
                Some(*span),
            ));
        }
    }
    let mut arg_tys: Vec<Option<HrType>> = Vec::with_capacity(args.len());
    for arg in args {
        let inferred = infer_expr_type(env, arg, errors).map(|t| resolve_type_via_aliases(env, &t));
        arg_tys.push(inferred);
    }
    let is_num_or_tparam = |ty: &HrType| match ty {
        HrType::Int | HrType::Float => true,
        HrType::Named(n) => env.is_active_type_param(n),
        _ => false,
    };
    for (idx, maybe_ty) in arg_tys.iter().enumerate() {
        if let Some(ref ty) = maybe_ty {
            if !is_num_or_tparam(ty) {
                errors.push(type_err(
                    format!(
                        "Argument '{}' to '{func_name}' expects d-_-b or d-__-b, got {}.",
                        param_names[idx],
                        fmt_type(ty)
                    ),
                    Some(*span),
                ));
            }
        }
    }
    if op == "sqrt" {
        return Some(HrType::Float);
    }
    if expected_arity == 2 {
        if let (Some(ref a), Some(ref b)) = (&arg_tys[0], &arg_tys[1]) {
            if matches!(
                (a, b),
                (HrType::Int, HrType::Float) | (HrType::Float, HrType::Int)
            ) {
                errors.push(type_err(
                    format!(
                        "'{func_name}' needs matching numeric types (both d-_-b or both d-__-b), got {} and {}.",
                        fmt_type(a),
                        fmt_type(b)
                    ),
                    Some(*span),
                ));
            }
        }
    }
    match arg_tys.first().and_then(Option::as_ref) {
        Some(HrType::Float) => Some(HrType::Float),
        Some(HrType::Named(n)) if env.is_active_type_param(n) => Some(HrType::Named(n.clone())),
        _ => Some(HrType::Int),
    }
}

fn dynamic_val_ty() -> HrType {
    HrType::Generic(DYNAMIC_VALUE_TYPE_NAME.to_string(), vec![])
}

fn define_aliases(env: &mut TypeEnv, names: &[&str], params: Vec<(&str, HrType)>, ret: HrType) {
    for name in names {
        env.define_function(stdlib_sig(name, params.clone(), ret.clone()));
    }
}

pub(super) fn populate_stdlib_signatures(env: &mut TypeEnv) {
    let result_str = |ok: HrType| HrType::Result(Box::new(ok), Box::new(HrType::Str));
    let any_param = || HrType::Named("V".to_string());

    populate_core_modules(env, &result_str, &any_param);
    populate_sync_pipeline_filing(env, &any_param);
    populate_rizz_and_hr_modules(env, &result_str, &any_param);
    populate_mmio_intrinsics(env);
}

fn populate_core_modules(
    env: &mut TypeEnv,
    result_str: &impl Fn(HrType) -> HrType,
    any_param: &impl Fn() -> HrType,
) {
    define_aliases(
        env,
        &[
            "fax::println",
            "io::println",
            "fax::eprintln",
            "io::eprintln",
        ],
        vec![("val", any_param())],
        HrType::Void,
    );
    for (names, params, ret) in [
        (
            &["file_exists", "fax::file_exists", "io::file_exists"][..],
            vec![("path", HrType::Str)],
            HrType::Bool,
        ),
        (
            &["read_file", "fax::read_file", "io::read_file"],
            vec![("path", HrType::Str)],
            HrType::Str,
        ),
        (
            &["write_file", "fax::write_file", "io::write_file"],
            vec![("path", HrType::Str), ("content", HrType::Str)],
            HrType::Void,
        ),
        (
            &["mime_type", "fax::mime_type", "io::mime_type"],
            vec![("path", HrType::Str)],
            HrType::Str,
        ),
        (
            &["file_size", "fax::file_size", "io::file_size"],
            vec![("path", HrType::Str)],
            HrType::Int,
        ),
        (
            &["list_dir", "fax::list_dir", "io::list_dir"],
            vec![("path", HrType::Str)],
            HrType::Array(Box::new(HrType::Str)),
        ),
        (
            &["create_dir", "fax::create_dir", "io::create_dir"],
            vec![("path", HrType::Str)],
            HrType::Void,
        ),
        (
            &["remove_file", "fax::remove_file", "io::remove_file"],
            vec![("path", HrType::Str)],
            HrType::Void,
        ),
        (
            &["read_line", "fax::read_line", "io::read_line"],
            vec![],
            HrType::Str,
        ),
        (
            &["env_var", "fax::env_var", "io::env_var"],
            vec![("name", HrType::Str)],
            HrType::Option(Box::new(HrType::Str)),
        ),
        (
            &["args", "fax::args", "io::args"],
            vec![],
            HrType::Array(Box::new(HrType::Str)),
        ),
        (
            &["open_up", "net::open_up"],
            vec![("addr", HrType::Str)],
            result_str(HrType::Int),
        ),
        (
            &["slide_into", "net::slide_into"],
            vec![("addr", HrType::Str)],
            result_str(HrType::Int),
        ),
        (
            &["let_in", "net::let_in"],
            vec![("listener", HrType::Int)],
            result_str(HrType::Tuple(vec![HrType::Int, HrType::Str])),
        ),
        (
            &["binge", "net::binge"],
            vec![("stream", HrType::Int)],
            result_str(HrType::Str),
        ),
        (
            &["rant", "net::rant"],
            vec![("stream", HrType::Int), ("data", HrType::Str)],
            result_str(HrType::Void),
        ),
        (
            &["read_bytes", "net::read_bytes"],
            vec![("stream", HrType::Int), ("n", HrType::Int)],
            result_str(HrType::Str),
        ),
        (
            &["ghost", "net::ghost"],
            vec![("stream", HrType::Int)],
            HrType::Void,
        ),
        (
            &["parse_request", "http::parse_request"],
            vec![("raw", HrType::Str)],
            HrType::HashMap(Box::new(HrType::Str), Box::new(HrType::Str)),
        ),
        (
            &["format_response", "http::format_response"],
            vec![
                ("status", HrType::Int),
                ("content_type", HrType::Str),
                ("body", HrType::Str),
            ],
            HrType::Str,
        ),
        (
            &["status_text", "http::status_text"],
            vec![("code", HrType::Int)],
            HrType::Str,
        ),
        (
            &[
                "info",
                "warn",
                "error",
                "debug",
                "log::info",
                "log::warn",
                "log::error",
                "log::debug",
            ],
            vec![("msg", HrType::Str)],
            HrType::Void,
        ),
        (
            &["set_level", "log::set_level"],
            vec![("level", HrType::Str)],
            HrType::Void,
        ),
        (
            &["format", "fmt::format"],
            vec![("template", HrType::Str)],
            HrType::Str,
        ),
        (
            &["sleep", "thread::sleep"],
            vec![("ms", HrType::Int)],
            HrType::Void,
        ),
        (&["spawn", "thread::spawn"], vec![], HrType::Void),
        (
            &["exit", "process::exit"],
            vec![("code", HrType::Int)],
            HrType::Void,
        ),
        (
            &["command", "process::command"],
            vec![("cmd", HrType::Str)],
            HrType::Str,
        ),
        (&["abs", "math::abs"], vec![("x", HrType::Int)], HrType::Int),
        (
            &["min", "math::min"],
            vec![("a", HrType::Int), ("b", HrType::Int)],
            HrType::Int,
        ),
        (
            &["max", "math::max"],
            vec![("a", HrType::Int), ("b", HrType::Int)],
            HrType::Int,
        ),
        (
            &["sqrt", "math::sqrt"],
            vec![("x", HrType::Int)],
            HrType::Float,
        ),
        (
            &["pow", "math::pow"],
            vec![("base", HrType::Int), ("exp", HrType::Int)],
            HrType::Int,
        ),
        (
            &["floor", "math::floor"],
            vec![("x", HrType::Float)],
            HrType::Int,
        ),
        (
            &["ceil", "math::ceil"],
            vec![("x", HrType::Float)],
            HrType::Int,
        ),
        (&["len", "str::len"], vec![("s", HrType::Str)], HrType::Int),
        (
            &["trim", "str::trim"],
            vec![("s", HrType::Str)],
            HrType::Str,
        ),
        (
            &["split", "str::split"],
            vec![("s", HrType::Str), ("delim", HrType::Str)],
            HrType::Array(Box::new(HrType::Str)),
        ),
        (
            &["contains", "str::contains"],
            vec![("s", HrType::Str), ("sub", HrType::Str)],
            HrType::Bool,
        ),
        (
            &["replace", "str::replace"],
            vec![
                ("s", HrType::Str),
                ("from", HrType::Str),
                ("to", HrType::Str),
            ],
            HrType::Str,
        ),
        (
            &["to_upper", "str::to_upper"],
            vec![("s", HrType::Str)],
            HrType::Str,
        ),
        (
            &["to_lower", "str::to_lower"],
            vec![("s", HrType::Str)],
            HrType::Str,
        ),
        (
            &["slice", "str::slice"],
            vec![
                ("s", HrType::Str),
                ("start", HrType::Int),
                ("end", HrType::Int),
            ],
            HrType::Str,
        ),
        (&["now", "time::now"], vec![], HrType::Int),
        (
            &["elapsed", "time::elapsed"],
            vec![("start", HrType::Int)],
            HrType::Int,
        ),
        (
            &["vibes_with", "rx::vibes_with"],
            vec![("pattern", HrType::Str), ("text", HrType::Str)],
            HrType::Bool,
        ),
        (
            &["sus", "rx::sus"],
            vec![("pattern", HrType::Str), ("text", HrType::Str)],
            HrType::Option(Box::new(HrType::Str)),
        ),
        (
            &["mega_sus", "rx::mega_sus"],
            vec![("pattern", HrType::Str), ("text", HrType::Str)],
            HrType::Array(Box::new(HrType::Str)),
        ),
        (
            &["makeover", "rx::makeover"],
            vec![
                ("pattern", HrType::Str),
                ("text", HrType::Str),
                ("replacement", HrType::Str),
            ],
            HrType::Str,
        ),
        (
            &["full_makeover", "rx::full_makeover"],
            vec![
                ("pattern", HrType::Str),
                ("text", HrType::Str),
                ("replacement", HrType::Str),
            ],
            HrType::Str,
        ),
        (
            &["break_up", "rx::break_up"],
            vec![("pattern", HrType::Str), ("text", HrType::Str)],
            HrType::Array(Box::new(HrType::Str)),
        ),
        (
            &["busted", "rx::busted"],
            vec![("pattern", HrType::Str), ("text", HrType::Str)],
            HrType::Option(Box::new(HrType::Array(Box::new(HrType::Str)))),
        ),
        (
            &["ayo", "rx::ayo"],
            vec![("pattern", HrType::Str)],
            result_str(HrType::Int),
        ),
    ] {
        define_aliases(env, names, params, ret);
    }
}

fn populate_sync_pipeline_filing(env: &mut TypeEnv, any_param: &impl Fn() -> HrType) {
    // ── sync module ──
    define_aliases(env, &["mutex_new", "sync::mutex_new"], vec![], HrType::Int);
    define_aliases(
        env,
        &[
            "mutex_lock",
            "sync::mutex_lock",
            "mutex_unlock",
            "sync::mutex_unlock",
        ],
        vec![("mtx", HrType::Int)],
        HrType::Void,
    );
    define_aliases(
        env,
        &[
            "mutex_is_locked",
            "sync::mutex_is_locked",
            "mutex_try_lock",
            "sync::mutex_try_lock",
        ],
        vec![("mtx", HrType::Int)],
        HrType::Bool,
    );
    define_aliases(
        env,
        &["flock", "sync::flock"],
        vec![("path", HrType::Str)],
        HrType::Int,
    );
    define_aliases(
        env,
        &["flock_try", "sync::flock_try"],
        vec![("path", HrType::Str)],
        HrType::Option(Box::new(HrType::Int)),
    );
    define_aliases(
        env,
        &["funlock", "sync::funlock"],
        vec![("handle", HrType::Int)],
        HrType::Void,
    );
    define_aliases(
        env,
        &["atomic_write", "sync::atomic_write"],
        vec![("path", HrType::Str), ("content", HrType::Str)],
        HrType::Void,
    );
    define_aliases(
        env,
        &["atomic_read", "sync::atomic_read"],
        vec![("path", HrType::Str)],
        HrType::Str,
    );

    // ── pipeline module ──
    define_aliases(env, &["pipeline::new"], vec![], HrType::Int);
    define_aliases(
        env,
        &["pipeline::send"],
        vec![("pipe", HrType::Int), ("val", any_param())],
        HrType::Void,
    );
    define_aliases(
        env,
        &["pipeline::recv"],
        vec![("pipe", HrType::Int)],
        dynamic_val_ty(),
    );
    define_aliases(
        env,
        &["pipeline::try_recv"],
        vec![("pipe", HrType::Int)],
        HrType::Option(Box::new(dynamic_val_ty())),
    );

    // ── filing module ──
    define_aliases(
        env,
        &[
            "to_gossip",
            "filing::to_gossip",
            "to_gossip_pretty",
            "filing::to_gossip_pretty",
            "to_policy",
            "filing::to_policy",
        ],
        vec![("val", any_param())],
        HrType::Str,
    );
    define_aliases(
        env,
        &[
            "from_gossip",
            "filing::from_gossip",
            "parse_gossip",
            "filing::parse_gossip",
            "from_policy",
            "filing::from_policy",
        ],
        vec![("raw", HrType::Str)],
        dynamic_val_ty(),
    );
}

fn populate_rizz_and_hr_modules(
    env: &mut TypeEnv,
    result_str: &impl Fn(HrType) -> HrType,
    any_param: &impl Fn() -> HrType,
) {
    // ── template module (rizz) ──
    define_aliases(
        env,
        &["ayo", "rizz::ayo"],
        vec![("source", HrType::Str)],
        result_str(HrType::Int),
    );
    define_aliases(
        env,
        &["yoink", "rizz::yoink"],
        vec![("dir", HrType::Str), ("name", HrType::Str)],
        result_str(HrType::Int),
    );
    define_aliases(env, &["blank", "rizz::blank"], vec![], HrType::Int);
    define_aliases(
        env,
        &["blank_full", "rizz::blank_full"],
        vec![("tmpl", HrType::Int)],
        HrType::Int,
    );
    define_aliases(
        env,
        &["put_on", "rizz::put_on"],
        vec![
            ("ctx", HrType::Int),
            ("key", HrType::Str),
            ("val", any_param()),
        ],
        HrType::Void,
    );
    define_aliases(
        env,
        &["flex", "flex_raw", "rizz::flex", "rizz::flex_raw"],
        vec![("tmpl", HrType::Int), ("ctx", HrType::Int)],
        HrType::Str,
    );
    define_aliases(
        env,
        &["dump", "rizz::dump"],
        vec![("handle", HrType::Int)],
        HrType::Void,
    );
    define_aliases(
        env,
        &["peek_at", "rizz::peek_at"],
        vec![("tmpl", HrType::Int)],
        HrType::Str,
    );

    // ── self-hosting script engine & diagnostics module (hr) ──
    define_aliases(
        env,
        &[
            "lex",
            "hr::lex",
            "parse",
            "hr::parse",
            "interpret",
            "hr::interpret",
        ],
        vec![("input", HrType::Str)],
        result_str(HrType::Str),
    );
    define_aliases(
        env,
        &["mandatory_fun", "hr::mandatory_fun"],
        vec![],
        HrType::Str,
    );
    define_aliases(
        env,
        &["performance_review", "hr::performance_review"],
        vec![("val", any_param())],
        HrType::Str,
    );
    define_aliases(
        env,
        &["complaint", "hr::complaint"],
        vec![("msg", HrType::Str)],
        HrType::Str,
    );
}

fn populate_mmio_intrinsics(env: &mut TypeEnv) {
    define_aliases(
        env,
        &[
            "hr_memory_read_u16",
            "peep_word",
            "hr_memory_read_u8",
            "peep_byte",
            "hr_io_read_u8",
        ],
        vec![("addr", HrType::Int)],
        HrType::Int,
    );
    define_aliases(
        env,
        &[
            "hr_memory_write_u16",
            "poke_word",
            "hr_memory_write_u8",
            "poke_byte",
            "hr_io_write_u8",
        ],
        vec![("addr", HrType::Int), ("val", HrType::Int)],
        HrType::Void,
    );
}
