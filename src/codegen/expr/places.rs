//! LLVM memory-place (`PlaceInfo`) resolution for variables, `me`/`self`,
//! pointer dereferences, struct fields, and tuple elements.

use inkwell::{
    types::BasicTypeEnum,
    values::{FunctionValue, PointerValue},
    AddressSpace,
};

use super::{
    compile_expr, expr_err, hr_type_to_llvm, infer_hr_type, resolve_codegen_alias, unwrap_ref_type,
    Codegen,
};
use crate::{
    ast::{types::HrType, Expr},
    error::HrError,
};

#[derive(Debug, Clone)]
pub(crate) struct PlaceInfo<'ctx> {
    /// Memory pointer in LLVM IR (alloca pointer, GEP pointer, or loaded ref pointer).
    pub ptr: PointerValue<'ctx>,
    /// The LLVM BasicTypeEnum of the value residing at this location.
    pub llvm_ty: BasicTypeEnum<'ctx>,
    /// The AST HrType of the value.
    pub hr_ty: HrType,
}

pub(crate) fn is_place(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Ident { .. } | Expr::SelfRef { .. } | Expr::Deref { .. } | Expr::FieldAccess { .. }
    )
}

pub(crate) fn resolve_place<'ctx>(
    cg: &mut Codegen<'ctx>,
    expr: &Expr,
    function: FunctionValue<'ctx>,
) -> Result<PlaceInfo<'ctx>, Vec<HrError>> {
    match expr {
        Expr::Ident { name, .. } => {
            let resolved = cg.resolve_var_name(name);
            if let Some(&ptr) = cg.variables.get(&resolved) {
                let llvm_ty = cg
                    .var_types
                    .get(&resolved)
                    .copied()
                    .unwrap_or_else(|| cg.i64_type().into());
                let hr_ty = match cg.var_hr_types.get(&resolved) {
                    Some(ty) => ty.clone(),
                    None => match llvm_ty {
                        BasicTypeEnum::PointerType(_) => HrType::Str,
                        _ => HrType::Int,
                    },
                };
                Ok(PlaceInfo {
                    ptr,
                    llvm_ty,
                    hr_ty,
                })
            } else if let Some(&ptr) = cg.globals.get(&resolved) {
                let llvm_ty = cg
                    .global_types
                    .get(&resolved)
                    .copied()
                    .unwrap_or_else(|| cg.i64_type().into());
                let hr_ty = HrType::Int;
                Ok(PlaceInfo {
                    ptr,
                    llvm_ty,
                    hr_ty,
                })
            } else {
                Err(expr_err(format!(
                    "Variable '{name}' not found in codegen scope"
                )))
            }
        }

        Expr::SelfRef { .. } => {
            let key = if cg.variables.contains_key("self") {
                "self"
            } else {
                "me"
            };
            let ptr = *cg
                .variables
                .get(key)
                .ok_or_else(|| expr_err("self/me not found in codegen scope".to_string()))?;
            let llvm_ty = cg
                .var_types
                .get(key)
                .copied()
                .unwrap_or_else(|| cg.i64_type().into());
            let hr_ty = HrType::or_self(cg.var_hr_types.get(key).cloned());
            Ok(PlaceInfo {
                ptr,
                llvm_ty,
                hr_ty,
            })
        }

        Expr::Deref { value: inner, .. } => {
            let inner_val = compile_expr(cg, inner, function)?;
            if !inner_val.is_pointer_value() {
                return Err(expr_err(format!(
                    "Cannot dereference non-pointer value: {inner:?}"
                )));
            }
            let ptr = inner_val.into_pointer_value();

            let raw_inner_ty = HrType::or_int(infer_hr_type(cg, inner));
            let inner_hr_ty = resolve_codegen_alias(cg, &raw_inner_ty).clone();
            let pointee_hr_ty = match inner_hr_ty {
                HrType::Ref(target, _) | HrType::RefMut(target, _) => {
                    resolve_codegen_alias(cg, &target).clone()
                }
                other => other,
            };
            let pointee_llvm_ty = hr_type_to_llvm(cg, &pointee_hr_ty);

            Ok(PlaceInfo {
                ptr,
                llvm_ty: pointee_llvm_ty,
                hr_ty: pointee_hr_ty,
            })
        }

        Expr::FieldAccess { object, field, .. } => {
            let (struct_ptr, struct_name) = match resolve_place(cg, object, function) {
                Ok(base_place) => {
                    let resolved_base_ty = resolve_codegen_alias(cg, &base_place.hr_ty).clone();
                    match &resolved_base_ty {
                        HrType::Tuple(elem_tys) if base_place.llvm_ty.is_struct_type() => {
                            let idx = field.parse::<u32>().map_err(|_parse_err| {
                                expr_err(format!("Invalid numeric tuple field '{field}'"))
                            })?;
                            let elem_hr_ty =
                                elem_tys.get(idx as usize).cloned().ok_or_else(|| {
                                    expr_err(format!("Tuple field index {idx} out of bounds"))
                                })?;
                            let tuple_llvm_ty = base_place.llvm_ty.into_struct_type();
                            let field_ptr = cg
                                .builder
                                .build_struct_gep(
                                    tuple_llvm_ty,
                                    base_place.ptr,
                                    idx,
                                    &format!("tuple_{idx}_gep"),
                                )
                                .map_err(|e| expr_err(format!("tuple gep failed: {e}")))?;
                            let field_llvm_ty = tuple_llvm_ty
                                .get_field_type_at_index(idx)
                                .ok_or_else(|| expr_err(format!("invalid tuple field {idx}")))?;
                            return Ok(PlaceInfo {
                                ptr: field_ptr,
                                llvm_ty: field_llvm_ty,
                                hr_ty: elem_hr_ty,
                            });
                        }
                        HrType::Named(sname) if base_place.llvm_ty.is_struct_type() => {
                            (base_place.ptr, sname.clone())
                        }
                        HrType::Ref(inner, _) | HrType::RefMut(inner, _)
                            if base_place.llvm_ty.is_pointer_type() =>
                        {
                            let resolved_inner = resolve_codegen_alias(cg, inner).clone();
                            if let HrType::Tuple(elem_tys) = &resolved_inner {
                                let idx = field.parse::<u32>().map_err(|_parse_err| {
                                    expr_err(format!("Invalid numeric tuple field '{field}'"))
                                })?;
                                let elem_hr_ty =
                                    elem_tys.get(idx as usize).cloned().ok_or_else(|| {
                                        expr_err(format!("Tuple field index {idx} out of bounds"))
                                    })?;
                                let ptr_ty = cg.context.ptr_type(AddressSpace::default());
                                let loaded_tuple_ptr = cg
                                    .builder
                                    .build_load(ptr_ty, base_place.ptr, "tuple_ref_deref")
                                    .map_err(|e| expr_err(format!("load tuple ref failed: {e}")))?
                                    .into_pointer_value();
                                let tuple_llvm_ty =
                                    hr_type_to_llvm(cg, &resolved_inner).into_struct_type();
                                let field_ptr = cg
                                    .builder
                                    .build_struct_gep(
                                        tuple_llvm_ty,
                                        loaded_tuple_ptr,
                                        idx,
                                        &format!("tuple_ref_{idx}_gep"),
                                    )
                                    .map_err(|e| expr_err(format!("tuple ref gep failed: {e}")))?;
                                let field_llvm_ty =
                                    tuple_llvm_ty.get_field_type_at_index(idx).ok_or_else(
                                        || expr_err(format!("invalid tuple field {idx}")),
                                    )?;
                                return Ok(PlaceInfo {
                                    ptr: field_ptr,
                                    llvm_ty: field_llvm_ty,
                                    hr_ty: elem_hr_ty,
                                });
                            }
                            if let HrType::Named(sname) = resolved_inner {
                                let sname_owned = sname;
                                let ptr_ty = cg.context.ptr_type(AddressSpace::default());
                                let loaded_struct_ptr = cg
                                    .builder
                                    .build_load(
                                        ptr_ty,
                                        base_place.ptr,
                                        &format!("{sname_owned}_deref"),
                                    )
                                    .map_err(|e| expr_err(format!("load struct ref failed: {e}")))?
                                    .into_pointer_value();
                                (loaded_struct_ptr, sname_owned)
                            } else {
                                return Err(expr_err(format!(
                                    "Cannot access field '{field}' on non-struct ref"
                                )));
                            }
                        }
                        other => {
                            return Err(expr_err(format!(
                                "Cannot access field '{field}' on type {other:?}"
                            )));
                        }
                    }
                }
                Err(_not_place) => {
                    let obj_val = compile_expr(cg, object, function)?;
                    if obj_val.is_pointer_value() {
                        let obj_ptr = obj_val.into_pointer_value();
                        let hr_ty = infer_hr_type(cg, object)
                            .map_or(HrType::Void, |t| unwrap_ref_type(cg, t));
                        let sname = match hr_ty {
                            HrType::Named(s) => s,
                            other => {
                                return Err(expr_err(format!(
                                    "Cannot access field '{field}' on {other:?}"
                                )))
                            }
                        };
                        (obj_ptr, sname)
                    } else {
                        return Err(expr_err(format!(
                            "Base object for field '{field}' is not a memory place: {object:?}"
                        )));
                    }
                }
            };

            let struct_ty = cg.lookup_struct_type(&struct_name).ok_or_else(|| {
                expr_err(format!("Struct '{struct_name}' not registered in codegen"))
            })?;

            let field_offsets = cg
                .lookup_struct_field_offsets(&struct_name)
                .ok_or_else(|| {
                    expr_err(format!("No field offsets found for struct '{struct_name}'"))
                })?;

            let field_idx = *field_offsets.get(field).ok_or_else(|| {
                expr_err(format!(
                    "Field '{field}' not found on struct '{struct_name}'"
                ))
            })?;

            let field_ptr = cg
                .builder
                .build_struct_gep(
                    struct_ty,
                    struct_ptr,
                    field_idx,
                    &format!("{struct_name}_{field}_gep"),
                )
                .map_err(|e| expr_err(format!("build_struct_gep failed: {e}")))?;

            let field_llvm_ty = struct_ty
                .get_field_type_at_index(field_idx)
                .ok_or_else(|| {
                    expr_err(format!(
                        "invalid field index {field_idx} on struct '{struct_name}'"
                    ))
                })?;

            let field_hr_ty = HrType::or_int(
                cg.lookup_struct_field_types(&struct_name)
                    .and_then(|m| m.get(field).cloned()),
            );

            Ok(PlaceInfo {
                ptr: field_ptr,
                llvm_ty: field_llvm_ty,
                hr_ty: field_hr_ty,
            })
        }

        other => Err(expr_err(format!("Expression is not a place: {other:?}"))),
    }
}
