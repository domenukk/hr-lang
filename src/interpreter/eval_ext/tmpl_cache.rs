//! Cached expression AST parsing and strict runtime error propagation for
//! `{{{ ... {{ expr }} ... }}}` template string interpolations.

use std::sync::{Arc, Mutex, OnceLock};

use crate::{
    ast::Expr,
    interpreter::{
        env::Env, eval_expr, format_val, runtime_err_eval, value::FxHashMap, EvalResult, Value,
    },
    lexer::tokenize,
    parser::Parser,
    span::Span,
};

const MAX_TMPL_EXPR_CACHE_ENTRIES: usize = 512;

static TMPL_EXPR_CACHE: OnceLock<Mutex<FxHashMap<String, Option<Arc<Expr>>>>> = OnceLock::new();

fn tmpl_expr_cache() -> &'static Mutex<FxHashMap<String, Option<Arc<Expr>>>> {
    TMPL_EXPR_CACHE
        .get_or_init(|| Mutex::new(FxHashMap::with_capacity_and_hasher(64, Default::default())))
}

/// Parses `expr_source` into a cached `Arc<Expr>` if it forms a complete single
/// HR-Lang expression (with no trailing unparsed tokens), or caches `None` if
/// `expr_source` is raw non-expression heredoc text.
pub(super) fn parse_cached_template_expr(expr_source: &str) -> Option<Arc<Expr>> {
    {
        let guard = tmpl_expr_cache().lock().unwrap_or_else(|err| {
            eprintln!("warning: template expr cache mutex poisoned during lookup: {err}");
            err.into_inner()
        });
        if let Some(cached) = guard.get(expr_source) {
            return cached.clone();
        }
    }

    let parsed = match tokenize(expr_source) {
        Ok(tokens) => {
            let mut parser = Parser::new(tokens);
            match parser.parse_expr() {
                Ok(expr_ast) if parser.at_end() => Some(Arc::new(expr_ast)),
                Ok(_) => None,
                Err(_parse_errs) => None,
            }
        }
        Err(_lex_errs) => None,
    };

    let mut guard = tmpl_expr_cache().lock().unwrap_or_else(|err| {
        eprintln!("warning: template expr cache mutex poisoned during insert: {err}");
        err.into_inner()
    });
    if guard.len() >= MAX_TMPL_EXPR_CACHE_ENTRIES {
        guard.clear();
    }
    guard.insert(expr_source.to_string(), parsed.clone());
    parsed
}

/// Evaluates a template literal with `{{ expr }}` interpolation, caching parsed
/// sub-expression ASTs and propagating runtime evaluation errors instead of
/// silently swallowing them.
pub(crate) fn eval_template_interpolation(env: &mut Env, source: &str, span: Span) -> EvalResult {
    let mut result = String::with_capacity(source.len());
    let mut rest = source;

    while let Some(open_idx) = rest.find("{{") {
        result.push_str(&rest[..open_idx]);
        let after_open = &rest[open_idx + 2..];

        let Some(close_idx) = after_open.find("}}") else {
            return Err(runtime_err_eval(
                "💥 Unterminated {{ in template literal — where's the }}? \
                 Even HR closes their brackets! 📋",
                span,
            ));
        };

        let raw_inner = &after_open[..close_idx];
        let expr_source = raw_inner.trim();
        if expr_source.is_empty() {
            rest = &after_open[close_idx + 2..];
            continue;
        }

        if let Some(expr_ast) = parse_cached_template_expr(expr_source) {
            // Raw heredoc compatibility: if `source` contains HR statement terminators (`>_<`)
            // and `{{word}}` is a single bare identifier not bound in `env`, preserve raw `{{word}}`.
            let is_unbound_heredoc_ident = source.contains(">_<")
                && matches!(
                    expr_ast.as_ref(),
                    Expr::Ident { name, .. }
                        if env.get(name).is_none()
                            && env.get_function(name).is_none()
                            && env.find_enum_variant(std::slice::from_ref(name)).is_none()
                );

            if is_unbound_heredoc_ident {
                result.push_str("{{");
                result.push_str(raw_inner);
                result.push_str("}}");
            } else {
                let val = eval_expr(env, &expr_ast)?;
                result.push_str(&format_val(env, &val));
            }
        } else {
            result.push_str("{{");
            result.push_str(raw_inner);
            result.push_str("}}");
        }

        rest = &after_open[close_idx + 2..];
    }

    result.push_str(rest);
    Ok(Value::Str(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_template_expr_cache_reuses_arc_and_propagates_runtime_errors() {
        let e1 = parse_cached_template_expr("x +_+ 10").expect("should parse expr");
        let e2 = parse_cached_template_expr("x +_+ 10").expect("should hit cache");
        assert!(Arc::ptr_eq(&e1, &e2));

        // Multi-word raw text does not parse as a single complete HR expression
        assert!(parse_cached_template_expr("hello world").is_none());

        let mut env = Env::new();
        env.define("x", Value::Int(32), false, false);
        let ok_val =
            eval_template_interpolation(&mut env, "Answer: {{ x +_+ 10 }}", Span::new(1, 1, 0, 0))
                .expect("interpolation should succeed");
        assert!(ok_val.is_equal(&Value::Str("Answer: 42".to_string())));

        // Runtime division-by-zero inside {{ ... }} MUST propagate Err, never silently swallow!
        let div_zero =
            eval_template_interpolation(&mut env, "Boom: {{ 10 /_/ 0 }}", Span::new(1, 1, 0, 0));
        assert!(
            div_zero.is_err(),
            "Runtime error inside template interpolation must propagate Err"
        );

        // Undefined variable in normal template interpolation MUST propagate Err!
        let missing = eval_template_interpolation(
            &mut env,
            "Missing: {{ no_such_var }}",
            Span::new(1, 1, 0, 0),
        );
        assert!(
            missing.is_err(),
            "Undefined variable inside template interpolation must propagate Err"
        );
    }
}
