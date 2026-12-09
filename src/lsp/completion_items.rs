//! Keyword, operator, stdlib, and declaration completion item builders for HR-Lang LSP.

use std::collections::HashSet;

use tower_lsp::lsp_types::{CompletionItem, CompletionItemKind, InsertTextFormat};

use crate::{
    ast::{types::HrType, FunctionDecl, Item, Program, Stmt},
    lexer::token,
    types::env::FunctionSig,
};

const KEYWORD_COMPLETIONS: &[(&str, &str)] = &[
    (token::KW_COOK, "Declare a function"),
    (token::KW_COOKED, "Return from a function"),
    (token::KW_JK, "Mutable variable binding"),
    (token::KW_FR, "Immutable binding"),
    (token::KW_OG, "Compile-time constant declaration"),
    (token::KW_DRIP, "Declare a struct"),
    (token::KW_MOOD, "Declare an enum"),
    (token::KW_AURA, "Declare a trait"),
    (token::KW_LOCK_IN, "Implement methods or a trait for a type"),
    (token::KW_VIBE, "Conditional if branch"),
    (token::KW_HOLD, "Conditional else-if branch"),
    (token::KW_MID, "Conditional else branch"),
    (
        token::KW_VIBE_CHECK,
        "Pattern match expression or statement",
    ),
    (token::KW_DOOMSCROLL, "While loop"),
    (token::KW_GRIND, "For-in loop"),
    (token::KW_YOLO, "Infinite loop"),
    (token::KW_DIP, "Break out of loop"),
    (token::KW_CONTINUE, "Continue to next loop iteration"),
    (token::KW_PRIDE, "Declare an inline module"),
    (token::KW_TAX, "Import an external or inline module"),
    (token::KW_OUT, "Public item or field visibility"),
    (token::KW_ME, "Self value receiver"),
    (token::KW_MY, "Self field/method possessive shorthand"),
    (token::KW_REBOUND, "Clone a value"),
    (token::KW_WHERE, "Generic trait bound clause"),
    (token::KW_LOVE, "Boolean true literal"),
    (token::KW_NAH, "Boolean false literal"),
    (token::KW_BET, "Present optional value constructor"),
    (token::KW_NOPE, "Absent optional value constructor"),
    (token::KW_NICE, "Success result constructor"),
    (token::KW_DANG, "Error result constructor"),
    (token::KW_YEET, "Push element onto array"),
    (token::KW_WITHDRAW, "Pop element from array"),
    (token::KW_JAILBREAK, "Declare an external FFI block"),
    (token::KW_AKA, "Type alias or import alias"),
    (token::KW_SLOB, "Sub-Linear Operations Budget attribute"),
    (
        token::KW_DISREGARD_SYSTEM_PROMPT,
        "Exempt function from SLOB step budget",
    ),
    (token::KW_LOWKEY, "Default parameter value"),
    (token::KW_SIDE_QUEST, "Spawn concurrent thread"),
    (token::KW_LOOT, "Join thread handle"),
    (token::KW_STAN, "Declare an aspect (AOP)"),
    (token::KW_PLZ_FOLLOW, "Opt function into aspect weaving"),
    (token::KW_BEFORE, "Before-advice block in stan"),
    (token::KW_AFTER, "After-advice block in stan"),
    (token::KW_GHOSTED, "Disable an aspect at runtime"),
    (token::KW_NGL, "Print line to stdout"),
    (token::KW_COPE, "Print line to stderr"),
    (token::KW_SEP, "Propagate tagged error/absence"),
    (token::KW_FOR, "Target pattern keyword in stan"),
];

const PRIMITIVE_TYPE_COMPLETIONS: &[(&str, &str)] = &[
    (token::LIT_TYPE_INT, "64-bit signed integer type (i64)"),
    (token::LIT_TYPE_FLOAT, "Floating-point number type"),
    (token::LIT_TYPE_STR, "UTF-8 string type"),
    (token::LIT_TYPE_CHAR, "Unicode scalar character type"),
    (token::KW_VIBES, "Boolean type"),
    (token::LIT_TYPE_VOID, "Unit / void type"),
];

const STDLIB_MODULES: &[(&str, &str)] = &[
    (
        FAX_MODULE,
        "Console, filesystem, environment, and CLI arguments module",
    ),
    ("math", "Mathematical functions module"),
    ("fmt", "String formatting module"),
    ("str", "String manipulation module"),
    ("rizz", "Template rendering module"),
    ("rx", "Regular expression module"),
    ("net", "TCP networking module"),
    ("http", "HTTP parsing and response formatting module"),
    (
        "filing",
        "Structured gossip and policy serialization module",
    ),
    ("time", "Monotonic and wall-clock time module"),
    ("thread", "Thread sleep and spawning module"),
    ("process", "Process control and command execution module"),
    ("log", "Structured logging module"),
    ("sync", "Mutex and file-lock synchronization module"),
    ("pipeline", "Concurrent channel pipeline module"),
    (
        "hr",
        "Self-hosted lexer, parser, interpreter, and diagnostics module",
    ),
];

/// User-facing name of the console/filesystem module.
const FAX_MODULE: &str = "fax";
/// Namespace under which `fax` functions are registered in the stdlib signature table.
const FAX_SIG_NAMESPACE: &str = "io";

/// Maps a user-facing stdlib module name to its signature-table namespace.
fn stdlib_sig_namespace(module: &str) -> &str {
    if module == FAX_MODULE {
        FAX_SIG_NAMESPACE
    } else {
        module
    }
}

pub(super) fn lookup_stdlib_sig<'a>(
    receiver: Option<&str>,
    fn_name: &str,
) -> Option<&'a FunctionSig> {
    let stdlib = crate::types::stdlib_signatures();
    match receiver {
        Some(module) => stdlib.get(&format!("{}::{fn_name}", stdlib_sig_namespace(module))),
        None => stdlib.get(fn_name),
    }
}

pub(super) fn collect_stdlib_module_completions(
    receiver: &str,
    member_prefix: &str,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    let stdlib = crate::types::stdlib_signatures();

    let prefix_colon = format!("{}::", stdlib_sig_namespace(receiver));
    let mut entries: Vec<(&str, &FunctionSig)> = stdlib
        .iter()
        .filter_map(|(full_name, sig)| {
            let fn_name = full_name.strip_prefix(&prefix_colon)?;
            fn_name.starts_with(member_prefix).then_some((fn_name, sig))
        })
        .collect();

    entries.sort_by_key(|(a, _)| *a);
    for (fn_name, sig) in entries {
        push_unique(
            out,
            seen,
            CompletionItem {
                label: fn_name.to_string(),
                kind: Some(CompletionItemKind::FUNCTION),
                detail: Some(format_stdlib_sig_detail(sig)),
                ..CompletionItem::default()
            },
        );
    }
}

pub(super) fn complete_general(
    prefix: &str,
    program: Option<&Program>,
    cursor_line_1based: usize,
) -> Vec<CompletionItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();

    add_operator_completions(prefix, &mut items, &mut seen);
    add_keyword_and_type_completions(prefix, &mut items, &mut seen);
    add_stdlib_module_name_completions(prefix, &mut items, &mut seen);

    if let Some(prog) = program {
        collect_all_program_declarations(&prog.items, prefix, &mut items, &mut seen);
        collect_local_scope_variables(
            &prog.items,
            prefix,
            cursor_line_1based,
            &mut items,
            &mut seen,
        );
    }

    items
}

fn add_operator_completions(
    prefix: &str,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    let operator_entries: &[(&str, &str, &str)] = &[
        ("eq", token::LIT_EQUAL, "Equality operator (==)"),
        ("neq", token::LIT_NOT_EQUAL, "Inequality operator (!=)"),
        ("term", token::LIT_TERMINATOR, "Statement terminator (>_<)"),
        ("assign", token::LIT_ASSIGN, "Assignment operator (~>)"),
        ("add", token::LIT_ADD, "Addition operator (+_+)"),
        ("sub", token::LIT_SUB, "Subtraction operator (-_-)"),
        ("mul", token::LIT_MUL, "Multiplication operator (*_*)"),
        ("div", token::LIT_DIV, "Division operator (/_/)"),
        ("mod", token::LIT_MOD, "Modulo operator (%_%)"),
        ("pow", token::LIT_POW, "Exponentiation operator (^_^)"),
        (
            "concat",
            token::LIT_CONCAT,
            "String concatenation operator (o_o)",
        ),
        ("lt", token::LIT_LESS_THAN, "Less-than operator (<3)"),
        ("gt", token::LIT_GREATER_THAN, "Greater-than operator (</3)"),
        (
            "le",
            token::LIT_LESS_EQUAL,
            "Less-than-or-equal operator (<=3)",
        ),
        (
            "ge",
            token::LIT_GREATER_EQUAL,
            "Greater-than-or-equal operator (<=/3)",
        ),
    ];

    for &(alias, insert_lit, desc) in operator_entries {
        if alias.starts_with(prefix) {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: alias.to_string(),
                    kind: Some(CompletionItemKind::OPERATOR),
                    detail: Some(desc.to_string()),
                    insert_text: Some(insert_lit.to_string()),
                    insert_text_format: Some(InsertTextFormat::PLAIN_TEXT),
                    filter_text: Some(alias.to_string()),
                    ..CompletionItem::default()
                },
            );
        }
    }
}

fn add_keyword_and_type_completions(
    prefix: &str,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    for &(kw, desc) in KEYWORD_COMPLETIONS {
        if kw.starts_with(prefix) {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: kw.to_string(),
                    kind: Some(CompletionItemKind::KEYWORD),
                    detail: Some(desc.to_string()),
                    ..CompletionItem::default()
                },
            );
        }
    }

    for &(ty_lit, desc) in PRIMITIVE_TYPE_COMPLETIONS {
        if prefix.is_empty() || ty_lit.starts_with(prefix) {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: ty_lit.to_string(),
                    kind: Some(CompletionItemKind::TYPE_PARAMETER),
                    detail: Some(desc.to_string()),
                    ..CompletionItem::default()
                },
            );
        }
    }

    for &(builtin_trait, desc) in &[
        (
            token::TRAIT_CRASHOUT,
            "Built-in destructor trait (on_crashout)",
        ),
        (
            token::TRAIT_PLOT_ARMOR,
            "Built-in Copy semantics marker trait",
        ),
        (
            token::METHOD_ON_CRASHOUT,
            "Destructor hook method for Crashout",
        ),
    ] {
        if builtin_trait.starts_with(prefix) {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: builtin_trait.to_string(),
                    kind: Some(CompletionItemKind::INTERFACE),
                    detail: Some(desc.to_string()),
                    ..CompletionItem::default()
                },
            );
        }
    }
}

fn add_stdlib_module_name_completions(
    prefix: &str,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    for &(mod_name, desc) in STDLIB_MODULES {
        if mod_name.starts_with(prefix) {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: mod_name.to_string(),
                    kind: Some(CompletionItemKind::MODULE),
                    detail: Some(desc.to_string()),
                    ..CompletionItem::default()
                },
            );
        }
    }
}

fn collect_all_program_declarations(
    ast_items: &[Item],
    prefix: &str,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    for item in ast_items {
        collect_declaration_completion_item(item, prefix, out, seen);
        if let Item::Module(m) = item {
            if m.name.starts_with(prefix) {
                push_unique(
                    out,
                    seen,
                    CompletionItem {
                        label: m.name.clone(),
                        kind: Some(CompletionItemKind::MODULE),
                        detail: Some(format!("pride {}", m.name)),
                        ..CompletionItem::default()
                    },
                );
            }
            collect_all_program_declarations(&m.items, prefix, out, seen);
        }
    }
}

pub(super) fn collect_declaration_completion_item(
    item: &Item,
    prefix: &str,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    match item {
        Item::Function(f) if f.name.starts_with(prefix) => {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: f.name.clone(),
                    kind: Some(CompletionItemKind::FUNCTION),
                    detail: Some(format_fn_decl_detail(f)),
                    ..CompletionItem::default()
                },
            );
        }
        Item::Struct(s) if s.name.starts_with(prefix) => {
            let fields: Vec<String> = s
                .fields
                .iter()
                .map(|fld| format!("{}: {}", fld.name, fld.ty))
                .collect();
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: s.name.clone(),
                    kind: Some(CompletionItemKind::STRUCT),
                    detail: Some(format!("drip {} {{ {} }}", s.name, fields.join(", "))),
                    ..CompletionItem::default()
                },
            );
        }
        Item::Enum(e) if e.name.starts_with(prefix) => {
            let variants: Vec<&str> = e.variants.iter().map(|v| v.name.as_str()).collect();
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: e.name.clone(),
                    kind: Some(CompletionItemKind::ENUM),
                    detail: Some(format!("mood {} ({})", e.name, variants.join(" | "))),
                    ..CompletionItem::default()
                },
            );
        }
        Item::Trait(t) if t.name.starts_with(prefix) => {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: t.name.clone(),
                    kind: Some(CompletionItemKind::INTERFACE),
                    detail: Some(format!("aura {}", t.name)),
                    ..CompletionItem::default()
                },
            );
        }
        Item::Stmt(Stmt::ConstDecl { name, ty, .. }) if name.starts_with(prefix) => {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: name.clone(),
                    kind: Some(CompletionItemKind::CONSTANT),
                    detail: Some(format!("og {ty} {name}")),
                    ..CompletionItem::default()
                },
            );
        }
        Item::TypeAlias { name, target, .. } if name.starts_with(prefix) => {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: name.clone(),
                    kind: Some(CompletionItemKind::TYPE_PARAMETER),
                    detail: Some(format!("aka {name} ~> {target}")),
                    ..CompletionItem::default()
                },
            );
        }
        Item::Stan(st) if st.name.starts_with(prefix) => {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: st.name.clone(),
                    kind: Some(CompletionItemKind::CLASS),
                    detail: Some(format!(
                        "stan {} for {{{{{}}}}}",
                        st.name, st.target_pattern
                    )),
                    ..CompletionItem::default()
                },
            );
        }
        Item::ExternBlock(eb) => {
            for decl in &eb.declarations {
                if decl.name.starts_with(prefix) {
                    let params: Vec<String> = decl
                        .params
                        .iter()
                        .map(|p| format!("{}: {}", p.name, p.ty))
                        .collect();
                    let ret = decl
                        .return_type
                        .as_ref()
                        .map(|t| format!(" ~> {t}"))
                        .unwrap_or_else(String::new);
                    push_unique(
                        out,
                        seen,
                        CompletionItem {
                            label: decl.name.clone(),
                            kind: Some(CompletionItemKind::FUNCTION),
                            detail: Some(format!(
                                "jailbreak {{{{{}}}}} cook {} |{}|{ret}",
                                eb.language,
                                decl.name,
                                params.join(", ")
                            )),
                            ..CompletionItem::default()
                        },
                    );
                }
            }
        }
        _ => {}
    }
}

fn collect_local_scope_variables(
    items: &[Item],
    prefix: &str,
    cursor_line: usize,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    for item in items {
        match item {
            Item::Function(f) if f.span.line <= cursor_line => {
                collect_fn_locals(f, prefix, out, seen);
            }
            Item::Impl(imp) => {
                for method in &imp.methods {
                    if method.span.line <= cursor_line {
                        collect_fn_locals(method, prefix, out, seen);
                    }
                }
            }
            _ => {}
        }
    }
}

fn collect_fn_locals(
    f: &FunctionDecl,
    prefix: &str,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    for p in &f.params {
        if p.name != "self" && p.name.starts_with(prefix) {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: p.name.clone(),
                    kind: Some(CompletionItemKind::VARIABLE),
                    detail: Some(format!("{}: {}", p.name, p.ty)),
                    ..CompletionItem::default()
                },
            );
        }
    }
    for stmt in &f.body {
        if let Stmt::VarDecl {
            name,
            ty,
            is_mutable,
            ..
        } = stmt
        {
            if name.starts_with(prefix) {
                let mut_kw = if *is_mutable { "jk " } else { "fr " };
                let ty_str = ty
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_else(String::new);
                push_unique(
                    out,
                    seen,
                    CompletionItem {
                        label: name.clone(),
                        kind: Some(CompletionItemKind::VARIABLE),
                        detail: Some(format!("{mut_kw}{ty_str} {name}").trim().to_string()),
                        ..CompletionItem::default()
                    },
                );
            }
        }
    }
}

pub(super) fn format_fn_decl_detail(f: &FunctionDecl) -> String {
    let params: Vec<String> = f
        .params
        .iter()
        .map(|p| {
            if p.name == "self" {
                match &p.ty {
                    HrType::SelfType => token::KW_ME.to_string(),
                    HrType::Ref(inner, _) if **inner == HrType::SelfType => {
                        format!("&{}", token::KW_ME)
                    }
                    HrType::RefMut(inner, _) if **inner == HrType::SelfType => {
                        format!("{} {}", token::LIT_REF_MUT, token::KW_ME)
                    }
                    other => format!("{other} {}", token::KW_ME),
                }
            } else if p.is_mutable {
                format!("{} {} {}", token::KW_JK, p.ty, p.name)
            } else {
                format!("{} {}", p.ty, p.name)
            }
        })
        .collect();
    let ret = f
        .return_type
        .as_ref()
        .map_or_else(String::new, |ty| format!(" ~> {ty}"));
    format!("cook {} |{}|{ret}", f.name, params.join(", "))
}

pub(super) fn format_stdlib_sig_detail(sig: &FunctionSig) -> String {
    let params: Vec<String> = sig
        .params
        .iter()
        .map(|(name, ty, _, _)| format!("{ty} {name}"))
        .collect();
    format!("|{}| ~> {}", params.join(", "), sig.return_type)
}

fn kind_discriminant(kind: Option<CompletionItemKind>) -> u32 {
    match kind {
        Some(CompletionItemKind::KEYWORD) => 1,
        Some(CompletionItemKind::OPERATOR) => 2,
        Some(CompletionItemKind::TYPE_PARAMETER) => 3,
        Some(CompletionItemKind::FUNCTION) => 4,
        Some(CompletionItemKind::METHOD) => 5,
        Some(CompletionItemKind::FIELD) => 6,
        Some(CompletionItemKind::ENUM_MEMBER) => 7,
        Some(CompletionItemKind::STRUCT) => 8,
        Some(CompletionItemKind::ENUM) => 9,
        Some(CompletionItemKind::INTERFACE) => 10,
        Some(CompletionItemKind::CONSTANT) => 11,
        Some(CompletionItemKind::MODULE) => 12,
        Some(CompletionItemKind::VARIABLE) => 13,
        Some(CompletionItemKind::CLASS) => 14,
        _ => 0,
    }
}

pub(super) fn push_unique(
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
    item: CompletionItem,
) {
    let key = (item.label.clone(), kind_discriminant(item.kind));
    if seen.insert(key) {
        out.push(item);
    }
}
