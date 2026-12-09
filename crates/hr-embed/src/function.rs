use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use hr_lang::{
    ast::Program,
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    optimizer::optimize_for_checked_interp,
    parser::parse,
};

use crate::value::{FromHr, HrEmbedError, HrValue};

/// A pre-parsed HR-Lang function that can be called from Rust with
/// typed arguments and return values without re-lexing or re-parsing
/// the source code on each invocation.
pub struct HrFunction {
    fn_name: String,
    parsed_base: Result<Program, HrEmbedError>,
    call_programs: Mutex<HashMap<usize, Arc<Program>>>,
}

fn is_valid_hr_ident(name: &str) -> bool {
    if name.is_empty() || hr_lang::lexer::token::keyword_lookup(name).is_some() {
        return false;
    }
    name.bytes().enumerate().all(|(idx, b)| {
        if idx == 0 {
            b.is_ascii_alphabetic() || b == b'_'
        } else {
            b.is_ascii_alphanumeric() || b == b'_'
        }
    })
}

impl HrFunction {
    /// Create a new `HrFunction` by validating `fn_name`, pre-parsing `source` once,
    /// running the full static verification & desugaring pipeline, and caching per-arity call ASTs.
    pub fn new(source: String, fn_name: String) -> Self {
        let parsed_base = if !is_valid_hr_ident(&fn_name) {
            Err(HrEmbedError::new(format!(
                "invalid HR-Lang function identifier: '{fn_name}'"
            )))
        } else {
            tokenize(&source)
                .map_err(HrEmbedError::from)
                .and_then(|tokens| parse(tokens).map_err(HrEmbedError::from))
                .and_then(|mut program| {
                    let mut resolver = hr_lang::resolver::Resolver::new(None);
                    resolver.resolve(&mut program).map_err(HrEmbedError::from)?;
                    hr_lang::middle::desugar_templates_and_normalize_types(&mut program.items);
                    hr_lang::middle::weave_stans_in_items(&mut program.items);
                    hr_lang::types::check(&program).map_err(HrEmbedError::from)?;
                    hr_lang::consent::check_consent(&program).map_err(HrEmbedError::from)?;
                    hr_lang::borrow_checker::check_program(&program).map_err(HrEmbedError::from)?;
                    Ok(program)
                })
        };
        Self {
            fn_name,
            parsed_base,
            call_programs: Mutex::new(HashMap::new()),
        }
    }

    fn program_for_arity(&self, arity: usize) -> Result<Arc<Program>, HrEmbedError> {
        {
            let guard = self.call_programs.lock().map_err(|err| {
                HrEmbedError::new(format!("call program cache lock poisoned: {err}"))
            })?;
            if let Some(cached) = guard.get(&arity) {
                return Ok(Arc::clone(cached));
            }
        }

        let base_prog = self.parsed_base.as_ref().map_err(Clone::clone)?;
        let arg_list: Vec<String> = (0..arity).map(|i| format!("__hr_arg_{i}")).collect();
        let call_expr = if arg_list.is_empty() {
            format!("{} //", self.fn_name)
        } else {
            format!("{} {} //", self.fn_name, arg_list.join(" / "))
        };
        let call_stub = format!("jk __hr_result ~> {call_expr} >_<");
        let stub_tokens = tokenize(&call_stub).map_err(HrEmbedError::from)?;
        let mut stub_prog = parse(stub_tokens).map_err(HrEmbedError::from)?;

        let mut combined = Program {
            items: Vec::with_capacity(base_prog.items.len() + stub_prog.items.len()),
        };
        combined.items.extend(base_prog.items.iter().cloned());
        combined.items.append(&mut stub_prog.items);
        optimize_for_checked_interp(&mut combined);

        let arc_prog = Arc::new(combined);
        {
            let mut guard = self.call_programs.lock().map_err(|err| {
                HrEmbedError::new(format!("call program cache lock poisoned: {err}"))
            })?;
            guard.insert(arity, Arc::clone(&arc_prog));
        }
        Ok(arc_prog)
    }

    /// Call the function with `HrValue` arguments, returning the raw result.
    pub fn call(&self, args: &[HrValue]) -> Result<HrValue, HrEmbedError> {
        let program = self.program_for_arity(args.len())?;
        let mut env = Env::new();
        for (i, arg) in args.iter().enumerate() {
            let interp_val: Value = arg.clone().into();
            env.define(&format!("__hr_arg_{i}"), interp_val, false, false);
        }

        interpret_with_env(&program, &mut env).map_err(HrEmbedError::from)?;
        env.get("__hr_result")
            .map(|v| HrValue::from(v.clone()))
            .ok_or_else(|| HrEmbedError::new("variable '__hr_result' not found"))
    }

    /// Call the function and convert the result to a Rust type.
    pub fn call_typed<T: FromHr>(&self, args: &[HrValue]) -> Result<T, HrEmbedError> {
        let result = self.call(args)?;
        T::from_hr(result)
    }
}

// ── Tests ───────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_simple_function() {
        let func = HrFunction::new(
            "cook get_answer || ~> d-_-b {uwu} cooked 42 >_< {owo}".to_string(),
            "get_answer".to_string(),
        );
        let result = func.call(&[]).unwrap();
        assert_eq!(result, HrValue::Int(42));
    }

    #[test]
    fn call_function_with_args() {
        let func = HrFunction::new(
            "cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a +_+ b >_< {owo}".to_string(),
            "add".to_string(),
        );
        let result = func.call(&[HrValue::Int(3), HrValue::Int(4)]).unwrap();
        assert_eq!(result, HrValue::Int(7));
    }

    #[test]
    fn call_typed_conversion() {
        let func = HrFunction::new(
            "cook double |d-_-b x| ~> d-_-b {uwu} cooked x +_+ x >_< {owo}".to_string(),
            "double".to_string(),
        );
        let result: i64 = func.call_typed(&[HrValue::Int(21)]).unwrap();
        assert_eq!(result, 42);
    }

    #[test]
    fn call_function_returning_string() {
        let func = HrFunction::new(
            "cook greet |$_$ name| ~> $_$ {uwu} cooked {{Hello, }} o_o name >_< {owo}".to_string(),
            "greet".to_string(),
        );
        let result: String = func
            .call_typed(&[HrValue::Str("World".to_string())])
            .unwrap();
        assert_eq!(result, "Hello, World");
    }

    #[test]
    fn call_function_returning_bool() {
        let func = HrFunction::new(
            "cook is_big |d-_-b n| ~> vibes {uwu} cooked n </3 100 >_< {owo}".to_string(),
            "is_big".to_string(),
        );
        let result: bool = func.call_typed(&[HrValue::Int(200)]).unwrap();
        assert!(result);
        let result2: bool = func.call_typed(&[HrValue::Int(50)]).unwrap();
        assert!(!result2);
    }

    #[test]
    fn repeated_loop_calls_reuse_cached_program_arc() {
        let func = HrFunction::new(
            "cook affine |d-_-b x, d-_-b b| ~> d-_-b {uwu} cooked (x *_* 3) +_+ b >_< {owo}"
                .to_string(),
            "affine".to_string(),
        );
        let mut total = 0i64;
        for i in 0..100 {
            let v: i64 = func
                .call_typed(&[HrValue::Int(i), HrValue::Int(1)])
                .unwrap();
            total += v;
        }
        assert_eq!(total, (0..100).map(|i| i * 3 + 1).sum::<i64>());
        let p1 = func.program_for_arity(2).unwrap();
        let p2 = func.program_for_arity(2).unwrap();
        assert!(Arc::ptr_eq(&p1, &p2));
    }

    #[test]
    fn invalid_source_reports_error_cleanly_on_call() {
        let func = HrFunction::new("cook broken @#$%".to_string(), "broken".to_string());
        assert!(func.call(&[]).is_err());
    }

    #[test]
    fn rejects_injected_fn_name_and_type_invalid_body() {
        let injected = HrFunction::new(
            "cook ok || ~> d-_-b {uwu} cooked 1 >_< {owo}".to_string(),
            "ok // >_< ngl {{pwn}}".to_string(),
        );
        assert!(injected.call(&[]).is_err());

        let bad_ty = HrFunction::new(
            "cook bad || ~> d-_-b {uwu} cooked {{not_an_int}} >_< {owo}".to_string(),
            "bad".to_string(),
        );
        assert!(bad_ty.call(&[]).is_err());
    }
}
