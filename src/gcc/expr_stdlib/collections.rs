//! Typed `HashMap`, array/collection handle method lowering, and 64-bit word packing
//! for the GCC (`libgccjit`) frontend.

use super::expr_err;
use crate::{
    ast::types::HrType,
    error::HrError,
    gcc::{ffi::GccJitComparison, GccCodegen, GccVal, GccValKind},
};

/// Declares typed word-value and integer-key `HashMap` FFI symbols in the GCC frontend.
pub(crate) fn declare_typed_hashmap_runtime(cg: &mut GccCodegen) {
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;
    let str_ty = cg.const_char_ptr_ty;
    let res_ty = cg.result_struct_ty;
    cg.declare_imported_fn("hr_handle_retain", i64_ty, &[("h", i64_ty)], HrType::Int);
    cg.declare_imported_fn(
        "hr_hashmap_insert_word",
        void_ty,
        &[("hm", i64_ty), ("key", str_ty), ("val", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_hashmap_get_word",
        i64_ty,
        &[("hm", i64_ty), ("key", str_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_hashmap_get_option_word",
        res_ty,
        &[("hm", i64_ty), ("key", str_ty)],
        HrType::Option(Box::new(HrType::Int)),
    );
    cg.declare_imported_fn(
        "hr_hashmap_values_word",
        i64_ty,
        &[("hm", i64_ty)],
        HrType::Array(Box::new(HrType::Int)),
    );
    cg.declare_imported_fn(
        "hr_hashmap_insert_int_str",
        void_ty,
        &[("hm", i64_ty), ("key", i64_ty), ("val", str_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_hashmap_insert_int_word",
        void_ty,
        &[("hm", i64_ty), ("key", i64_ty), ("val", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_hashmap_get_int_str",
        str_ty,
        &[("hm", i64_ty), ("key", i64_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_hashmap_get_int_word",
        i64_ty,
        &[("hm", i64_ty), ("key", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_hashmap_get_option_int_str",
        res_ty,
        &[("hm", i64_ty), ("key", i64_ty)],
        HrType::Option(Box::new(HrType::Str)),
    );
    cg.declare_imported_fn(
        "hr_hashmap_get_option_int_word",
        res_ty,
        &[("hm", i64_ty), ("key", i64_ty)],
        HrType::Option(Box::new(HrType::Int)),
    );
    cg.declare_imported_fn(
        "hr_hashmap_contains_int",
        i64_ty,
        &[("hm", i64_ty), ("key", i64_ty)],
        HrType::Bool,
    );
    cg.declare_imported_fn(
        "hr_hashmap_remove_int",
        void_ty,
        &[("hm", i64_ty), ("key", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn("hr_hashmap_clear", void_ty, &[("hm", i64_ty)], HrType::Void);
    cg.declare_imported_fn("hr_array_clear", void_ty, &[("arr", i64_ty)], HrType::Void);
    cg.declare_imported_fn(
        "hr_hashmap_keys_word",
        i64_ty,
        &[("hm", i64_ty)],
        HrType::Array(Box::new(HrType::Int)),
    );
    cg.declare_imported_fn(
        "hr_hashmap_entries",
        i64_ty,
        &[("hm", i64_ty)],
        HrType::Array(Box::new(HrType::Int)),
    );
}

/// Resolves `aka` type aliases transitively without stripping `&` / `&jk` references.
pub(crate) fn resolve_gcc_alias(cg: &GccCodegen, mut ty: HrType) -> HrType {
    for _ in 0..16 {
        let HrType::Named(ref n) = ty else {
            return ty;
        };
        if let Some(target) = cg.type_aliases.get(n).cloned() {
            ty = target;
        } else {
            return ty;
        }
    }
    ty
}

/// Resolves aliases and peels `&` / `&jk` layers to inspect an underlying `HrType` in GCC codegen.
pub(crate) fn unwrap_gcc_hr_type(cg: &GccCodegen, mut ty: HrType) -> HrType {
    for _ in 0..16 {
        match ty {
            HrType::Named(ref n) => {
                if let Some(target) = cg.type_aliases.get(n).cloned() {
                    ty = target;
                } else {
                    return ty;
                }
            }
            HrType::Ref(inner, _) | HrType::RefMut(inner, _) => ty = *inner,
            other => return other,
        }
    }
    ty
}

/// Packs any `GccVal` losslessly into a 64-bit word (`double` via IEEE-754 bitcast,
/// `ResultPair` enums/nested `Option`/`Result` via 16-byte heap box preserving tag+payload).
pub(crate) fn pack_gcc_word_i64(cg: &GccCodegen, val: GccVal) -> *mut crate::gcc::GccJitRValue {
    if val.kind == GccValKind::Float {
        return unsafe {
            (cg.lib.gcc_jit_context_new_bitcast)(cg.ctxt, std::ptr::null_mut(), val.rval, cg.i64_ty)
        };
    }
    if let GccValKind::InlineEnum(arity @ (2 | 3)) = val.kind {
        let sz_rv = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.const_i64(((arity as i64) + 1) * 8),
                cg.size_t_ty,
            )
        };
        return cg.box_aggregate_rvalue_to_i64(val.rval, val.ty, sz_rv);
    }
    if val.kind == GccValKind::ResultPair {
        let alloc_sz = cg.result_pair_alloc_size_rval();
        return cg.box_aggregate_rvalue_to_i64(val.rval, cg.result_struct_ty, alloc_sz);
    }
    cg.coerce_to_i64(val)
}

/// Unpacks a lossless 64-bit word into `target_hr_ty` (`Float` via IEEE-754 bitcast,
/// `ResultPair`/`Struct` via NULL-guarded heap unbox).
pub(crate) fn unpack_gcc_word_i64(
    cg: &mut GccCodegen,
    raw_i64: *mut crate::gcc::GccJitRValue,
    target_hr_ty: &HrType,
) -> GccVal {
    let (ty, kind) = cg.hr_type_to_gcc(target_hr_ty);
    if kind == GccValKind::Float {
        let f_rval = unsafe {
            (cg.lib.gcc_jit_context_new_bitcast)(cg.ctxt, std::ptr::null_mut(), raw_i64, cg.f64_ty)
        };
        return GccVal {
            rval: f_rval,
            ty: cg.f64_ty,
            kind: GccValKind::Float,
        };
    }
    if matches!(
        kind,
        GccValKind::ResultPair | GccValKind::InlineEnum(_) | GccValKind::Struct(_)
    ) {
        return cg.unbox_aggregate_word_i64(raw_i64, ty, kind);
    }
    let raw_val = GccVal {
        rval: raw_i64,
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    };
    GccVal {
        rval: cg.coerce_to_type(raw_val, ty, &kind),
        ty,
        kind,
    }
}

pub(crate) fn gcc_is_hashmap_int_key(
    cg: &GccCodegen,
    key_ty: Option<&HrType>,
    kv: &GccVal,
) -> bool {
    match key_ty.map(|t| unwrap_gcc_hr_type(cg, t.clone())) {
        Some(HrType::Int | HrType::Bool | HrType::Char) => true,
        Some(HrType::Str) => false,
        _ => matches!(kv.kind, GccValKind::Int | GccValKind::Bool),
    }
}

pub(crate) fn gcc_is_hashmap_word_val(
    cg: &GccCodegen,
    val_ty: Option<&HrType>,
    vv: Option<&GccVal>,
) -> bool {
    match val_ty.map(|t| unwrap_gcc_hr_type(cg, t.clone())) {
        Some(HrType::Str) => false,
        Some(HrType::Void) | None => vv.is_some_and(|v| v.kind != GccValKind::Str),
        Some(_) => true,
    }
}

pub(crate) fn emit_gcc_hashmap_insert(
    cg: &GccCodegen,
    handle: *mut crate::gcc::GccJitRValue,
    key_val: GccVal,
    key_ty: Option<&HrType>,
    val: GccVal,
    val_ty: Option<&HrType>,
    retain_collection: bool,
) -> Result<(), Vec<HrError>> {
    let int_key = gcc_is_hashmap_int_key(cg, key_ty, &key_val);
    let word_val = gcc_is_hashmap_word_val(cg, val_ty, Some(&val));
    let resolved_v = val_ty.map(|t| unwrap_gcc_hr_type(cg, t.clone()));
    let needs_retain = retain_collection
        && matches!(
            resolved_v,
            Some(HrType::Array(_) | HrType::HashMap(..) | HrType::Tuple(_))
        )
        && cg.functions.contains_key("hr_handle_retain");
    match (int_key, word_val) {
        (false, false) => {
            let ks = cg.coerce_to_str_ptr(key_val)?;
            let vs = cg.coerce_to_str_ptr(val)?;
            cg.emit_void_call("hr_hashmap_insert", &[handle, ks, vs])
        }
        (false, true) => {
            let ks = cg.coerce_to_str_ptr(key_val)?;
            let mut vw = pack_gcc_word_i64(cg, val);
            if needs_retain {
                vw = cg.emit_call("hr_handle_retain", &[vw])?;
            }
            cg.emit_void_call("hr_hashmap_insert_word", &[handle, ks, vw])
        }
        (true, false) => {
            let kw = pack_gcc_word_i64(cg, key_val);
            let vs = cg.coerce_to_str_ptr(val)?;
            cg.emit_void_call("hr_hashmap_insert_int_str", &[handle, kw, vs])
        }
        (true, true) => {
            let kw = pack_gcc_word_i64(cg, key_val);
            let mut vw = pack_gcc_word_i64(cg, val);
            if needs_retain {
                vw = cg.emit_call("hr_handle_retain", &[vw])?;
            }
            cg.emit_void_call("hr_hashmap_insert_int_word", &[handle, kw, vw])
        }
    }
}

pub(crate) fn emit_gcc_hashmap_index_get(
    cg: &mut GccCodegen,
    handle: *mut crate::gcc::GccJitRValue,
    idx_val: GccVal,
    key_ty: Option<&HrType>,
    val_ty: Option<&HrType>,
) -> Result<GccVal, Vec<HrError>> {
    let int_key = gcc_is_hashmap_int_key(cg, key_ty, &idx_val);
    let word_val = gcc_is_hashmap_word_val(cg, val_ty, None);
    match (int_key, word_val) {
        (false, false) => {
            let ks = cg.coerce_to_str_ptr(idx_val)?;
            let res = cg.emit_call("hr_hashmap_get", &[handle, ks])?;
            Ok(GccVal {
                rval: res,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        (false, true) => {
            let ks = cg.coerce_to_str_ptr(idx_val)?;
            let word = cg.emit_call("hr_hashmap_get_word", &[handle, ks])?;
            Ok(match val_ty {
                Some(vt) => unpack_gcc_word_i64(cg, word, vt),
                None => GccVal {
                    rval: word,
                    ty: cg.i64_ty,
                    kind: GccValKind::Int,
                },
            })
        }
        (true, false) => {
            let kw = pack_gcc_word_i64(cg, idx_val);
            let res = cg.emit_call("hr_hashmap_get_int_str", &[handle, kw])?;
            Ok(GccVal {
                rval: res,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        (true, true) => {
            let kw = pack_gcc_word_i64(cg, idx_val);
            let word = cg.emit_call("hr_hashmap_get_int_word", &[handle, kw])?;
            Ok(match val_ty {
                Some(vt) => unpack_gcc_word_i64(cg, word, vt),
                None => GccVal {
                    rval: word,
                    ty: cg.i64_ty,
                    kind: GccValKind::Int,
                },
            })
        }
    }
}

pub(crate) fn compile_handle_method(
    cg: &mut GccCodegen,
    recv: GccVal,
    recv_hr_ty: &Option<HrType>,
    method: &str,
    args: &[GccVal],
    arg_tys: &[Option<HrType>],
) -> Result<GccVal, Vec<HrError>> {
    let h = cg.coerce_to_i64(recv);
    let resolved_recv = recv_hr_ty
        .as_ref()
        .map(|t| unwrap_gcc_hr_type(cg, t.clone()));
    let map_kv: Option<(&HrType, &HrType)> = match &resolved_recv {
        Some(HrType::HashMap(k, v)) => Some((k.as_ref(), v.as_ref())),
        _ => None,
    };
    let eff_k = map_kv
        .map(|(k, _)| k)
        .filter(|k| resolve_gcc_alias(cg, (**k).clone()) != HrType::Void)
        .or_else(|| arg_tys.first().and_then(Option::as_ref));
    let eff_v = map_kv
        .map(|(_, v)| v)
        .filter(|v| resolve_gcc_alias(cg, (**v).clone()) != HrType::Void)
        .or_else(|| arg_tys.get(1).and_then(Option::as_ref));

    match method {
        "put_on" if map_kv.is_none() => {
            if args.len() < 2 {
                return Err(expr_err(format!(
                    "template_context.{method} requires 2 arguments (key, value)"
                )));
            }
            let key = cg.coerce_to_str_ptr(args[0].clone())?;
            let val = cg.coerce_to_str_ptr(args[1].clone())?;
            cg.emit_void_call("hr_template_context_put_on", &[h, key, val])?;
            Ok(cg.zero_val())
        }
        "get" => {
            let key_arg = args
                .first()
                .cloned()
                .ok_or_else(|| expr_err("hashmap.get requires 1 key argument".to_string()))?;
            let int_key = gcc_is_hashmap_int_key(cg, eff_k, &key_arg);
            let word_val = map_kv.is_some_and(|(_, v)| gcc_is_hashmap_word_val(cg, Some(v), None));
            let r = match (int_key, word_val) {
                (false, false) => {
                    let ks = cg.coerce_to_str_ptr(key_arg)?;
                    cg.emit_call("hr_hashmap_get_option", &[h, ks])?
                }
                (false, true) => {
                    let ks = cg.coerce_to_str_ptr(key_arg)?;
                    cg.emit_call("hr_hashmap_get_option_word", &[h, ks])?
                }
                (true, false) => {
                    let kw = pack_gcc_word_i64(cg, key_arg);
                    cg.emit_call("hr_hashmap_get_option_int_str", &[h, kw])?
                }
                (true, true) => {
                    let kw = pack_gcc_word_i64(cg, key_arg);
                    cg.emit_call("hr_hashmap_get_option_int_word", &[h, kw])?
                }
            };
            Ok(GccVal {
                rval: r,
                ty: cg.result_struct_ty,
                kind: GccValKind::ResultPair,
            })
        }
        "insert" => {
            if args.len() < 2 {
                return Err(expr_err(
                    "hashmap.insert requires 2 arguments (key, value)".to_string(),
                ));
            }
            emit_gcc_hashmap_insert(cg, h, args[0].clone(), eff_k, args[1].clone(), eff_v, true)?;
            Ok(cg.zero_val())
        }
        "remove" => {
            let key_arg = args
                .first()
                .cloned()
                .ok_or_else(|| expr_err("hashmap.remove requires 1 key argument".to_string()))?;
            if gcc_is_hashmap_int_key(cg, eff_k, &key_arg) {
                let kw = pack_gcc_word_i64(cg, key_arg);
                cg.emit_void_call("hr_hashmap_remove_int", &[h, kw])?;
            } else {
                let key = cg.coerce_to_str_ptr(key_arg)?;
                cg.emit_void_call("hr_hashmap_remove", &[h, key])?;
            }
            Ok(cg.zero_val())
        }
        "clear" => {
            let sym = if matches!(resolved_recv, Some(HrType::Array(_))) {
                "hr_array_clear"
            } else {
                "hr_hashmap_clear"
            };
            cg.emit_void_call(sym, &[h])?;
            Ok(cg.zero_val())
        }
        "contains" => {
            let arg0 = args
                .first()
                .cloned()
                .ok_or_else(|| expr_err(format!("{method} requires 1 argument")))?;
            if let Some(HrType::Array(ref inner)) = resolved_recv {
                let r = if resolve_gcc_alias(cg, (**inner).clone()) == HrType::Str
                    || arg0.kind == GccValKind::Str
                {
                    let s = cg.coerce_to_str_ptr(arg0)?;
                    cg.emit_call("hr_array_contains_str", &[h, s])?
                } else {
                    let v = pack_gcc_word_i64(cg, arg0);
                    cg.emit_call("hr_array_contains_int", &[h, v])?
                };
                let b = cg.new_comparison(GccJitComparison::Ne, r, cg.const_i64(0));
                return Ok(GccVal {
                    rval: b,
                    ty: cg.bool_ty,
                    kind: GccValKind::Bool,
                });
            }
            let r = if gcc_is_hashmap_int_key(cg, eff_k, &arg0) {
                let kw = pack_gcc_word_i64(cg, arg0);
                cg.emit_call("hr_hashmap_contains_int", &[h, kw])?
            } else {
                let key = cg.coerce_to_str_ptr(arg0)?;
                cg.emit_call("hr_hashmap_contains", &[h, key])?
            };
            let b = cg.new_comparison(GccJitComparison::Ne, r, cg.const_i64(0));
            Ok(GccVal {
                rval: b,
                ty: cg.bool_ty,
                kind: GccValKind::Bool,
            })
        }
        "len" => {
            let fn_name = if map_kv.is_some() {
                "hr_hashmap_len"
            } else {
                "hr_array_len"
            };
            let r = cg.emit_call(fn_name, &[h])?;
            Ok(GccVal {
                rval: r,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
        "is_empty" => {
            let fn_name = if map_kv.is_some() {
                "hr_hashmap_len"
            } else {
                "hr_array_len"
            };
            let r = cg.emit_call(fn_name, &[h])?;
            let b = cg.new_comparison(GccJitComparison::Eq, r, cg.const_i64(0));
            Ok(GccVal {
                rval: b,
                ty: cg.bool_ty,
                kind: GccValKind::Bool,
            })
        }
        "keys" => {
            let fn_name = if map_kv.is_some_and(|(k, _)| {
                matches!(
                    unwrap_gcc_hr_type(cg, k.clone()),
                    HrType::Int | HrType::Bool | HrType::Char
                )
            }) {
                "hr_hashmap_keys_word"
            } else {
                "hr_hashmap_keys"
            };
            let r = cg.emit_call(fn_name, &[h])?;
            Ok(GccVal {
                rval: r,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
        "values" => {
            let fn_name = if map_kv.is_some_and(|(_, v)| gcc_is_hashmap_word_val(cg, Some(v), None))
            {
                "hr_hashmap_values_word"
            } else {
                "hr_hashmap_values"
            };
            let r = cg.emit_call(fn_name, &[h])?;
            Ok(GccVal {
                rval: r,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
        "reverse" => {
            let r = cg.emit_call("hr_array_reverse", &[h])?;
            Ok(GccVal {
                rval: r,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
        "join" => {
            let sep_arg = args
                .first()
                .cloned()
                .ok_or_else(|| expr_err("array.join requires 1 separator argument".to_string()))?;
            let sep = cg.coerce_to_str_ptr(sep_arg)?;
            let r = cg.emit_call("hr_array_join", &[h, sep])?;
            Ok(GccVal {
                rval: r,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        "map" | "filter" => {
            let fn_arg = args
                .first()
                .cloned()
                .ok_or_else(|| expr_err(format!("array.{method} requires 1 closure argument")))?;
            let fn_ptr = cg.coerce_to_i64(fn_arg);
            let fn_name = format!("hr_array_{method}");
            let r = cg.emit_call(&fn_name, &[h, fn_ptr])?;
            Ok(GccVal {
                rval: r,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
        other => Err(expr_err(format!(
            "Unknown method '{other}' on receiver type {recv_hr_ty:?} in GCC frontend"
        ))),
    }
}
