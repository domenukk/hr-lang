//! Type mangling, unification, and exhaustive AST type substitution for monomorphization.

use rustc_hash::FxHashMap as HashMap;

use crate::ast::{
    types::HrType, EnumVariant, Expr, FieldDecl, FunctionDecl, ImplBlock, Item, MatchArm,
    ModuleDecl, Param, Pattern, Stmt, StringPart,
};

/// Helper to format type names deterministically for symbol mangling.
pub fn mangle_type_name(ty: &HrType) -> String {
    match ty {
        HrType::Int => "i64".to_string(),
        HrType::SizedInt(kind) => kind.as_str().to_string(),
        HrType::Float => "f64".to_string(),
        HrType::Bool => "bool".to_string(),
        HrType::Char => "char".to_string(),
        HrType::Str => "String".to_string(),
        HrType::Void => "void".to_string(),
        HrType::Named(s) => s.clone(),
        HrType::Generic(s, args) => {
            let mangled_args: Vec<String> = args.iter().map(mangle_type_name).collect();
            format!("{}_{}", s, mangled_args.join("_"))
        }
        HrType::Array(inner) => format!("Array_{}", mangle_type_name(inner)),
        HrType::Tuple(elems) => {
            let mangled_elems: Vec<String> = elems.iter().map(mangle_type_name).collect();
            format!("Tuple_{}", mangled_elems.join("_"))
        }
        HrType::Ref(inner, _) => format!("Ref_{}", mangle_type_name(inner)),
        HrType::RefMut(inner, _) => format!("RefMut_{}", mangle_type_name(inner)),
        HrType::Option(inner) => format!("Option_{}", mangle_type_name(inner)),
        HrType::Result(ok, err) => {
            format!("Result_{}_{}", mangle_type_name(ok), mangle_type_name(err))
        }
        HrType::SelfType => "Self".to_string(),
        HrType::Function(params, ret) => {
            let mangled_params: Vec<String> = params.iter().map(mangle_type_name).collect();
            format!("Fn_{}_{}", mangled_params.join("_"), mangle_type_name(ret))
        }
        HrType::HashMap(k, v) => {
            format!("HashMap_{}_{}", mangle_type_name(k), mangle_type_name(v))
        }
    }
}

/// Deterministic monomorphized symbol mangling (`base_T1_T2`).
pub fn mangle_generic_name(base: &str, types: &[HrType]) -> String {
    if types.is_empty() {
        base.to_string()
    } else {
        let mangled_types: Vec<String> = types.iter().map(mangle_type_name).collect();
        format!("{}_{}", base, mangled_types.join("_"))
    }
}

/// Recursively unifies formal generic types against actual concrete types.
pub fn unify_types(
    formal_ty: &HrType,
    actual_ty: &HrType,
    type_params: &[String],
    subst: &mut HashMap<String, HrType>,
) {
    let empty_origins = HashMap::default();
    unify_types_with_origins(formal_ty, actual_ty, type_params, &empty_origins, subst);
}

/// Unifies formal generic types against actual types, resolving already-monomorphized
/// `HrType::Named("Box_i64")` values back to `("Box", [HrType::Int])` via `origins`.
pub(crate) fn unify_types_with_origins(
    formal_ty: &HrType,
    actual_ty: &HrType,
    type_params: &[String],
    origins: &HashMap<String, (String, Vec<HrType>)>,
    subst: &mut HashMap<String, HrType>,
) {
    match (formal_ty, actual_ty) {
        (HrType::Named(tp), actual) if type_params.contains(tp) => match subst.get(tp) {
            None => {
                subst.insert(tp.clone(), actual.clone());
            }
            Some(HrType::Void) if !matches!(actual, HrType::Void) => {
                subst.insert(tp.clone(), actual.clone());
            }
            Some(_) => {}
        },
        (HrType::Array(f_inner), HrType::Array(a_inner)) => {
            unify_types_with_origins(f_inner, a_inner, type_params, origins, subst);
        }
        (HrType::Option(f_inner), HrType::Option(a_inner)) => {
            unify_types_with_origins(f_inner, a_inner, type_params, origins, subst);
        }
        (HrType::Generic(g, f_args), HrType::Option(a_inner))
        | (HrType::Generic(g, f_args), HrType::Array(a_inner))
            if (g == "Option" || g == "Array") && f_args.len() == 1 =>
        {
            unify_types_with_origins(&f_args[0], a_inner, type_params, origins, subst);
        }
        (HrType::Result(f_ok, f_err), HrType::Result(a_ok, a_err)) => {
            unify_types_with_origins(f_ok, a_ok, type_params, origins, subst);
            unify_types_with_origins(f_err, a_err, type_params, origins, subst);
        }
        (HrType::Generic(g, f_args), HrType::Result(a_ok, a_err))
        | (HrType::Generic(g, f_args), HrType::HashMap(a_ok, a_err))
            if (g == "Result" || g == "HashMap") && f_args.len() == 2 =>
        {
            unify_types_with_origins(&f_args[0], a_ok, type_params, origins, subst);
            unify_types_with_origins(&f_args[1], a_err, type_params, origins, subst);
        }
        (HrType::HashMap(f_k, f_v), HrType::HashMap(a_k, a_v)) => {
            unify_types_with_origins(f_k, a_k, type_params, origins, subst);
            unify_types_with_origins(f_v, a_v, type_params, origins, subst);
        }
        (HrType::Tuple(f_elems), HrType::Tuple(a_elems)) => {
            for (fe, ae) in f_elems.iter().zip(a_elems.iter()) {
                unify_types_with_origins(fe, ae, type_params, origins, subst);
            }
        }
        (HrType::Ref(f_inner, _), HrType::Ref(a_inner, _))
        | (HrType::RefMut(f_inner, _), HrType::RefMut(a_inner, _))
        | (HrType::Ref(f_inner, _), HrType::RefMut(a_inner, _)) => {
            unify_types_with_origins(f_inner, a_inner, type_params, origins, subst);
        }
        (HrType::Function(f_params, f_ret), HrType::Function(a_params, a_ret)) => {
            for (fp, ap) in f_params.iter().zip(a_params.iter()) {
                unify_types_with_origins(fp, ap, type_params, origins, subst);
            }
            unify_types_with_origins(f_ret, a_ret, type_params, origins, subst);
        }
        (HrType::Generic(f_name, f_args), HrType::Generic(a_name, a_args)) if f_name == a_name => {
            for (fa, aa) in f_args.iter().zip(a_args.iter()) {
                unify_types_with_origins(fa, aa, type_params, origins, subst);
            }
        }
        (HrType::Generic(f_name, f_args), HrType::Named(mangled)) => {
            if let Some((orig_base, orig_args)) = origins.get(mangled) {
                if orig_base == f_name {
                    for (fa, aa) in f_args.iter().zip(orig_args.iter()) {
                        unify_types_with_origins(fa, aa, type_params, origins, subst);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Recursively substitutes generic type parameters in `HrType` using substitution map `subst`.
pub fn substitute_type(ty: &HrType, subst: &HashMap<String, HrType>) -> HrType {
    match ty {
        HrType::SelfType => HrType::or_self(subst.get("Self").cloned()),
        HrType::Named(name) => {
            if let Some(concrete) = subst.get(name) {
                concrete.clone()
            } else {
                HrType::Named(name.clone())
            }
        }
        HrType::Generic(name, args) => {
            let substituted_args: Vec<HrType> =
                args.iter().map(|arg| substitute_type(arg, subst)).collect();
            if let Some(concrete) = subst.get(name) {
                if let HrType::Named(n) = concrete {
                    HrType::Generic(n.clone(), substituted_args)
                } else {
                    concrete.clone()
                }
            } else {
                HrType::Generic(name.clone(), substituted_args)
            }
        }
        HrType::Array(inner) => HrType::Array(Box::new(substitute_type(inner, subst))),
        HrType::Tuple(elems) => {
            HrType::Tuple(elems.iter().map(|e| substitute_type(e, subst)).collect())
        }
        HrType::HashMap(k, v) => HrType::HashMap(
            Box::new(substitute_type(k, subst)),
            Box::new(substitute_type(v, subst)),
        ),
        HrType::Option(inner) => HrType::Option(Box::new(substitute_type(inner, subst))),
        HrType::Result(ok, err) => HrType::Result(
            Box::new(substitute_type(ok, subst)),
            Box::new(substitute_type(err, subst)),
        ),
        HrType::Ref(inner, lt) => HrType::Ref(Box::new(substitute_type(inner, subst)), lt.clone()),
        HrType::RefMut(inner, lt) => {
            HrType::RefMut(Box::new(substitute_type(inner, subst)), lt.clone())
        }
        HrType::Function(params, ret) => HrType::Function(
            params.iter().map(|p| substitute_type(p, subst)).collect(),
            Box::new(substitute_type(ret, subst)),
        ),
        other => other.clone(),
    }
}

pub(crate) fn substitute_function_decl(
    f: &FunctionDecl,
    subst: &HashMap<String, HrType>,
    preserve_self_receiver: bool,
) -> FunctionDecl {
    let mut method_param_subst = subst.clone();
    // Preserve any uninstantiated method-own type parameters (`perform map_val[U]`)
    for tp in &f.type_params {
        if !subst.contains_key(tp) {
            method_param_subst.remove(tp);
        }
    }

    let mut new_f = f.clone();
    new_f.type_params.retain(|tp| !subst.contains_key(tp));
    new_f.where_clauses.clear();
    new_f.params = f
        .params
        .iter()
        .map(|p| {
            let keep_self = preserve_self_receiver
                && p.name == "self"
                && matches!(
                    &p.ty,
                    HrType::SelfType | HrType::Ref(_, _) | HrType::RefMut(_, _)
                );
            let new_ty = if keep_self {
                match &p.ty {
                    HrType::SelfType => HrType::SelfType,
                    HrType::Ref(inner, lt) if **inner == HrType::SelfType => {
                        HrType::Ref(Box::new(HrType::SelfType), lt.clone())
                    }
                    HrType::RefMut(inner, lt) if **inner == HrType::SelfType => {
                        HrType::RefMut(Box::new(HrType::SelfType), lt.clone())
                    }
                    other => substitute_type(other, &method_param_subst),
                }
            } else {
                substitute_type(&p.ty, &method_param_subst)
            };
            Param {
                name: p.name.clone(),
                ty: new_ty,
                is_mutable: p.is_mutable,
                default_value: p
                    .default_value
                    .as_ref()
                    .map(|d| Box::new(substitute_expr(d, &method_param_subst))),
                span: p.span,
            }
        })
        .collect();
    new_f.return_type = f
        .return_type
        .as_ref()
        .map(|t| substitute_type(t, &method_param_subst));
    new_f.body = substitute_stmts(&f.body, &method_param_subst);
    new_f
}

/// Type Substitution Transformer for AST Items.
pub fn substitute_ast_types(item: &Item, subst: &HashMap<String, HrType>) -> Item {
    match item {
        Item::Function(f) => Item::Function(substitute_function_decl(f, subst, false)),
        Item::Struct(s) => {
            let mut new_s = s.clone();
            new_s.type_params.clear();
            new_s.fields = s
                .fields
                .iter()
                .map(|f| FieldDecl {
                    name: f.name.clone(),
                    ty: substitute_type(&f.ty, subst),
                    is_public: f.is_public,
                    span: f.span,
                })
                .collect();
            Item::Struct(new_s)
        }
        Item::Enum(e) => {
            let mut new_e = e.clone();
            new_e.type_params.clear();
            new_e.variants = e
                .variants
                .iter()
                .map(|v| EnumVariant {
                    name: v.name.clone(),
                    fields: v.fields.iter().map(|t| substitute_type(t, subst)).collect(),
                    span: v.span,
                })
                .collect();
            Item::Enum(new_e)
        }
        Item::Impl(imp) => {
            let mut new_imp = ImplBlock {
                type_params: Vec::new(),
                trait_name: imp.trait_name.clone(),
                trait_type_args: imp
                    .trait_type_args
                    .iter()
                    .map(|t| substitute_type(t, subst))
                    .collect(),
                where_clauses: Vec::new(),
                target_type: substitute_type(&imp.target_type, subst),
                methods: Vec::with_capacity(imp.methods.len()),
                span: imp.span,
            };
            for m in &imp.methods {
                new_imp
                    .methods
                    .push(substitute_function_decl(m, subst, true));
            }
            Item::Impl(new_imp)
        }
        Item::Module(m) => Item::Module(ModuleDecl {
            name: m.name.clone(),
            items: m
                .items
                .iter()
                .map(|it| substitute_ast_types(it, subst))
                .collect(),
            span: m.span,
        }),
        Item::Stmt(s) => Item::Stmt(substitute_stmt(s, subst)),
        other => other.clone(),
    }
}

pub(crate) fn substitute_stmts(stmts: &[Stmt], subst: &HashMap<String, HrType>) -> Vec<Stmt> {
    stmts.iter().map(|s| substitute_stmt(s, subst)).collect()
}

fn substitute_stmt(stmt: &Stmt, subst: &HashMap<String, HrType>) -> Stmt {
    match stmt {
        Stmt::VarDecl {
            name,
            ty,
            value,
            is_mutable,
            span,
        } => Stmt::VarDecl {
            name: name.clone(),
            ty: ty.as_ref().map(|t| substitute_type(t, subst)),
            value: substitute_expr(value, subst),
            is_mutable: *is_mutable,
            span: *span,
        },
        Stmt::ConstDecl {
            name,
            ty,
            value,
            span,
        } => Stmt::ConstDecl {
            name: name.clone(),
            ty: substitute_type(ty, subst),
            value: substitute_expr(value, subst),
            span: *span,
        },
        Stmt::Assignment {
            target,
            value,
            span,
        } => Stmt::Assignment {
            target: Box::new(substitute_expr(target, subst)),
            value: substitute_expr(value, subst),
            span: *span,
        },
        Stmt::ExprStmt { expr, span } => Stmt::ExprStmt {
            expr: substitute_expr(expr, subst),
            span: *span,
        },
        Stmt::Return { value, span } => Stmt::Return {
            value: value.as_ref().map(|v| substitute_expr(v, subst)),
            span: *span,
        },
        Stmt::Break { value, span } => Stmt::Break {
            value: value.as_ref().map(|v| substitute_expr(v, subst)),
            span: *span,
        },
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            span,
        } => Stmt::If {
            condition: substitute_expr(condition, subst),
            then_body: substitute_stmts(then_body, subst),
            else_if_clauses: else_if_clauses
                .iter()
                .map(|(c, b)| (substitute_expr(c, subst), substitute_stmts(b, subst)))
                .collect(),
            else_body: else_body.as_ref().map(|b| substitute_stmts(b, subst)),
            span: *span,
        },
        Stmt::While {
            condition,
            body,
            span,
        } => Stmt::While {
            condition: substitute_expr(condition, subst),
            body: substitute_stmts(body, subst),
            span: *span,
        },
        Stmt::For {
            variable,
            iterable,
            body,
            span,
        } => Stmt::For {
            variable: variable.clone(),
            iterable: substitute_expr(iterable, subst),
            body: substitute_stmts(body, subst),
            span: *span,
        },
        Stmt::Loop { body, span } => Stmt::Loop {
            body: substitute_stmts(body, subst),
            span: *span,
        },
        Stmt::Block { stmts, span } => Stmt::Block {
            stmts: substitute_stmts(stmts, subst),
            span: *span,
        },
        Stmt::Match {
            scrutinee,
            arms,
            span,
        } => Stmt::Match {
            scrutinee: substitute_expr(scrutinee, subst),
            arms: arms
                .iter()
                .map(|arm| MatchArm {
                    pattern: substitute_pattern(&arm.pattern, subst),
                    body: substitute_stmts(&arm.body, subst),
                    span: arm.span,
                })
                .collect(),
            span: *span,
        },
        Stmt::Print { expr, span } => Stmt::Print {
            expr: substitute_expr(expr, subst),
            span: *span,
        },
        Stmt::PrintErr { expr, span } => Stmt::PrintErr {
            expr: substitute_expr(expr, subst),
            span: *span,
        },
        other => other.clone(),
    }
}

fn substitute_pattern(pattern: &Pattern, subst: &HashMap<String, HrType>) -> Pattern {
    match pattern {
        Pattern::Literal(e) => Pattern::Literal(substitute_expr(e, subst)),
        Pattern::Variant { path, bindings } => Pattern::Variant {
            path: path.clone(),
            bindings: bindings
                .iter()
                .map(|b| substitute_pattern(b, subst))
                .collect(),
        },
        Pattern::Struct {
            path,
            fields,
            has_rest,
        } => Pattern::Struct {
            path: path.clone(),
            fields: fields
                .iter()
                .map(|(f, p)| (f.clone(), substitute_pattern(p, subst)))
                .collect(),
            has_rest: *has_rest,
        },
        Pattern::Tuple(elems) => {
            Pattern::Tuple(elems.iter().map(|e| substitute_pattern(e, subst)).collect())
        }
        Pattern::Some(inner) => Pattern::Some(Box::new(substitute_pattern(inner, subst))),
        Pattern::Ok(inner) => Pattern::Ok(Box::new(substitute_pattern(inner, subst))),
        Pattern::Err(inner) => Pattern::Err(Box::new(substitute_pattern(inner, subst))),
        other => other.clone(),
    }
}

pub(crate) fn substitute_expr(expr: &Expr, subst: &HashMap<String, HrType>) -> Expr {
    match expr {
        Expr::Cast {
            value,
            target_type,
            span,
        } => Expr::Cast {
            value: Box::new(substitute_expr(value, subst)),
            target_type: substitute_type(target_type, subst),
            span: *span,
        },
        Expr::BinaryOp {
            left,
            op,
            right,
            span,
        } => Expr::BinaryOp {
            left: Box::new(substitute_expr(left, subst)),
            op: *op,
            right: Box::new(substitute_expr(right, subst)),
            span: *span,
        },
        Expr::UnaryOp { op, operand, span } => Expr::UnaryOp {
            op: *op,
            operand: Box::new(substitute_expr(operand, subst)),
            span: *span,
        },
        Expr::Call {
            callee,
            args,
            labels,
            span,
        } => Expr::Call {
            callee: Box::new(substitute_expr(callee, subst)),
            args: args.iter().map(|a| substitute_expr(a, subst)).collect(),
            labels: labels.clone(),
            span: *span,
        },
        Expr::MethodCall {
            receiver,
            method,
            args,
            labels,
            span,
        } => Expr::MethodCall {
            receiver: Box::new(substitute_expr(receiver, subst)),
            method: method.clone(),
            args: args.iter().map(|a| substitute_expr(a, subst)).collect(),
            labels: labels.clone(),
            span: *span,
        },
        Expr::StructLit { name, fields, span } => {
            let new_name = if name == "Self" {
                if let Some(HrType::Named(s)) = subst.get("Self") {
                    s.clone()
                } else {
                    name.clone()
                }
            } else {
                name.clone()
            };
            Expr::StructLit {
                name: new_name,
                fields: fields
                    .iter()
                    .map(|(k, v)| (k.clone(), substitute_expr(v, subst)))
                    .collect(),
                span: *span,
            }
        }
        Expr::ArrayLit { elements, span } => Expr::ArrayLit {
            elements: elements.iter().map(|e| substitute_expr(e, subst)).collect(),
            span: *span,
        },
        Expr::TupleLit { elements, span } => Expr::TupleLit {
            elements: elements.iter().map(|e| substitute_expr(e, subst)).collect(),
            span: *span,
        },
        Expr::HashMapLit { entries, span } => Expr::HashMapLit {
            entries: entries
                .iter()
                .map(|(k, v)| (substitute_expr(k, subst), substitute_expr(v, subst)))
                .collect(),
            span: *span,
        },
        Expr::FieldAccess {
            object,
            field,
            span,
        } => Expr::FieldAccess {
            object: Box::new(substitute_expr(object, subst)),
            field: field.clone(),
            span: *span,
        },
        Expr::Index {
            object,
            index,
            span,
        } => Expr::Index {
            object: Box::new(substitute_expr(object, subst)),
            index: Box::new(substitute_expr(index, subst)),
            span: *span,
        },
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            span,
        } => Expr::IfExpr {
            condition: Box::new(substitute_expr(condition, subst)),
            then_body: substitute_stmts(then_body, subst),
            else_body: substitute_stmts(else_body, subst),
            span: *span,
        },
        Expr::MatchExpr {
            scrutinee,
            arms,
            span,
        } => Expr::MatchExpr {
            scrutinee: Box::new(substitute_expr(scrutinee, subst)),
            arms: arms
                .iter()
                .map(|arm| MatchArm {
                    pattern: substitute_pattern(&arm.pattern, subst),
                    body: substitute_stmts(&arm.body, subst),
                    span: arm.span,
                })
                .collect(),
            span: *span,
        },
        Expr::Closure { params, body, span } => Expr::Closure {
            params: params
                .iter()
                .map(|p| Param {
                    name: p.name.clone(),
                    ty: substitute_type(&p.ty, subst),
                    is_mutable: p.is_mutable,
                    default_value: p
                        .default_value
                        .as_ref()
                        .map(|d| Box::new(substitute_expr(d, subst))),
                    span: p.span,
                })
                .collect(),
            body: Box::new(substitute_expr(body, subst)),
            span: *span,
        },
        Expr::Lambda { params, body, span } => Expr::Lambda {
            params: params
                .iter()
                .map(|p| Param {
                    name: p.name.clone(),
                    ty: substitute_type(&p.ty, subst),
                    is_mutable: p.is_mutable,
                    default_value: p
                        .default_value
                        .as_ref()
                        .map(|d| Box::new(substitute_expr(d, subst))),
                    span: p.span,
                })
                .collect(),
            body: substitute_stmts(body, subst),
            span: *span,
        },
        Expr::StringInterpolation { parts, span } => Expr::StringInterpolation {
            parts: parts
                .iter()
                .map(|p| match p {
                    StringPart::Literal(s) => StringPart::Literal(s.clone()),
                    StringPart::Expr(e) => StringPart::Expr(substitute_expr(e, subst)),
                })
                .collect(),
            span: *span,
        },
        Expr::Range { start, end, span } => Expr::Range {
            start: Box::new(substitute_expr(start, subst)),
            end: Box::new(substitute_expr(end, subst)),
            span: *span,
        },
        Expr::RangeInclusive { start, end, span } => Expr::RangeInclusive {
            start: Box::new(substitute_expr(start, subst)),
            end: Box::new(substitute_expr(end, subst)),
            span: *span,
        },
        Expr::Yeet {
            collection,
            value,
            span,
        } => Expr::Yeet {
            collection: Box::new(substitute_expr(collection, subst)),
            value: Box::new(substitute_expr(value, subst)),
            span: *span,
        },
        Expr::Withdraw { collection, span } => Expr::Withdraw {
            collection: Box::new(substitute_expr(collection, subst)),
            span: *span,
        },
        Expr::SideQuest { body, span } => Expr::SideQuest {
            body: substitute_stmts(body, subst),
            span: *span,
        },
        Expr::Loot { handle, span } => Expr::Loot {
            handle: Box::new(substitute_expr(handle, subst)),
            span: *span,
        },
        Expr::TryPropagate { value, span } => Expr::TryPropagate {
            value: Box::new(substitute_expr(value, subst)),
            span: *span,
        },
        Expr::Some { value, span } => Expr::Some {
            value: Box::new(substitute_expr(value, subst)),
            span: *span,
        },
        Expr::Ok { value, span } => Expr::Ok {
            value: Box::new(substitute_expr(value, subst)),
            span: *span,
        },
        Expr::Err { value, span } => Expr::Err {
            value: Box::new(substitute_expr(value, subst)),
            span: *span,
        },
        Expr::Ref { value, span } => Expr::Ref {
            value: Box::new(substitute_expr(value, subst)),
            span: *span,
        },
        Expr::RefMut { value, span } => Expr::RefMut {
            value: Box::new(substitute_expr(value, subst)),
            span: *span,
        },
        Expr::Deref { value, span } => Expr::Deref {
            value: Box::new(substitute_expr(value, subst)),
            span: *span,
        },
        Expr::Rebound { value, span } => Expr::Rebound {
            value: Box::new(substitute_expr(value, subst)),
            span: *span,
        },
        Expr::Length { value, span } => Expr::Length {
            value: Box::new(substitute_expr(value, subst)),
            span: *span,
        },
        other => other.clone(),
    }
}
