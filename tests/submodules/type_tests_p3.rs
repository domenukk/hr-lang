use super::*;

#[test]
fn test_match_with_literal_patterns() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::Match {
            scrutinee: int_lit(42, 1),
            arms: vec![
                MatchArm {
                    pattern: Pattern::Literal(int_lit(1, 2)),
                    body: vec![Stmt::Print {
                        expr: string_lit("one", 2),
                        span: sp(2),
                    }],
                    span: sp(2),
                },
                MatchArm {
                    pattern: Pattern::Wildcard,
                    body: vec![Stmt::Print {
                        expr: string_lit("other", 3),
                        span: sp(3),
                    }],
                    span: sp(3),
                },
            ],
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_match_with_ident_pattern() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::Match {
            scrutinee: int_lit(42, 1),
            arms: vec![MatchArm {
                pattern: Pattern::Ident("val".to_string()),
                body: vec![Stmt::Print {
                    expr: ident("val", 2),
                    span: sp(2),
                }],
                span: sp(2),
            }],
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Boolean Operator Tests ──────────────────────────────────────

#[test]
fn test_and_operator_on_bools_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "r",
            Some(HrType::Bool),
            binop(bool_lit(true, 1), BinOp::And, bool_lit(false, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_or_operator_on_bools_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "r",
            Some(HrType::Bool),
            binop(bool_lit(false, 1), BinOp::Or, bool_lit(true, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Loop Statement Tests ────────────────────────────────────────

#[test]
fn test_loop_with_break_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::Loop {
            body: vec![Stmt::Break {
                value: None,
                span: sp(2),
            }],
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_loop_with_continue_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::Loop {
            body: vec![Stmt::Continue { span: sp(2) }],
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Concat Operator Tests ───────────────────────────────────────

#[test]
fn test_string_concat_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "s",
            Some(HrType::Str),
            binop(
                string_lit("hello", 1),
                BinOp::Concat,
                string_lit(" world", 1),
                1,
            ),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Char Literal Tests ──────────────────────────────────────────
// ── Print Statement Tests ───────────────────────────────────────

#[test]
fn test_print_int_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::Print {
            expr: int_lit(42, 1),
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_print_string_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::Print {
            expr: string_lit("hello", 1),
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_print_bool_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::Print {
            expr: bool_lit(true, 1),
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Exponentiation Type Test ────────────────────────────────────

#[test]
fn test_pow_int_int_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            Some(HrType::Int),
            binop(int_lit(2, 1), BinOp::Pow, int_lit(10, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Modulo Type Test ────────────────────────────────────────────

#[test]
fn test_modulo_int_int_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            Some(HrType::Int),
            binop(int_lit(10, 1), BinOp::Mod, int_lit(3, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Array Literal Type Test ─────────────────────────────────────
// ── Structural Type Unification & Generic Exhaustiveness Tests ───

#[test]
fn test_unify_type_vars_option() {
    let unwrap_opt = generic_func(
        "unwrap_opt",
        vec!["T"],
        vec![param(
            "x",
            HrType::Option(Box::new(HrType::Named("T".to_string()))),
            1,
        )],
        Some(HrType::Option(Box::new(HrType::Named("T".to_string())))),
        vec![Stmt::Return {
            value: Some(ident("x", 1)),
            span: sp(1),
        }],
        1,
    );
    let main_fn = func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "val",
            Some(HrType::Option(Box::new(HrType::Int))),
            Expr::Call {
                callee: Box::new(ident("unwrap_opt", 1)),
                args: vec![Expr::Some {
                    value: Box::new(int_lit(42, 1)),
                    span: sp(1),
                }],
                labels: vec![],
                span: sp(1),
            },
            false,
            1,
        )],
        1,
    );
    let prog = program(vec![unwrap_opt, main_fn]);
    let res = hr_lang::types::check(&prog);
    if let Err(e) = &res {
        println!("ERR: {:?}", e);
    }
    assert!(res.is_ok());
}

#[test]
fn test_unify_type_vars_result() {
    let unwrap_ok = generic_func(
        "unwrap_ok",
        vec!["T", "E"],
        vec![param(
            "x",
            HrType::Result(
                Box::new(HrType::Named("T".to_string())),
                Box::new(HrType::Named("E".to_string())),
            ),
            1,
        )],
        Some(HrType::Result(
            Box::new(HrType::Named("T".to_string())),
            Box::new(HrType::Named("E".to_string())),
        )),
        vec![Stmt::Return {
            value: Some(ident("x", 1)),
            span: sp(1),
        }],
        1,
    );
    let main_fn = func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "val",
            Some(HrType::Result(Box::new(HrType::Int), Box::new(HrType::Str))),
            Expr::Call {
                callee: Box::new(ident("unwrap_ok", 1)),
                args: vec![Expr::Ok {
                    value: Box::new(int_lit(42, 1)),
                    span: sp(1),
                }],
                labels: vec![],
                span: sp(1),
            },
            false,
            1,
        )],
        1,
    );
    let prog = program(vec![unwrap_ok, main_fn]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_unify_type_vars_array() {
    let first_elem = generic_func(
        "first_elem",
        vec!["T"],
        vec![param(
            "arr",
            HrType::Array(Box::new(HrType::Named("T".to_string()))),
            1,
        )],
        Some(HrType::Array(Box::new(HrType::Named("T".to_string())))),
        vec![Stmt::Return {
            value: Some(ident("arr", 1)),
            span: sp(1),
        }],
        1,
    );
    let main_fn = func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "val",
            Some(HrType::Array(Box::new(HrType::Int))),
            Expr::Call {
                callee: Box::new(ident("first_elem", 1)),
                args: vec![Expr::ArrayLit {
                    elements: vec![int_lit(42, 1), int_lit(43, 1)],
                    span: sp(1),
                }],
                labels: vec![],
                span: sp(1),
            },
            false,
            1,
        )],
        1,
    );
    let prog = program(vec![first_elem, main_fn]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_unify_type_vars_generic_struct() {
    let pair_struct = Item::Struct(StructDecl {
        name: "Pair".to_string(),
        type_params: vec!["T".to_string()],
        fields: vec![FieldDecl {
            name: "val".to_string(),
            ty: HrType::Named("T".to_string()),
            is_public: true,
            span: sp(1),
        }],
        is_public: true,
        span: sp(1),
    });
    let get_val = generic_func(
        "get_val",
        vec!["T"],
        vec![param(
            "p",
            HrType::Generic("Pair".to_string(), vec![HrType::Named("T".to_string())]),
            1,
        )],
        Some(HrType::Generic(
            "Pair".to_string(),
            vec![HrType::Named("T".to_string())],
        )),
        vec![Stmt::Return {
            value: Some(ident("p", 1)),
            span: sp(1),
        }],
        1,
    );
    let main_fn = func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "p_instance",
                Some(HrType::Generic("Pair".to_string(), vec![HrType::Int])),
                Expr::StructLit {
                    name: "Pair".to_string(),
                    fields: vec![("val".to_string(), int_lit(42, 1))],
                    span: sp(1),
                },
                false,
                1,
            ),
            var_decl(
                "val",
                Some(HrType::Generic("Pair".to_string(), vec![HrType::Int])),
                Expr::Call {
                    callee: Box::new(ident("get_val", 1)),
                    args: vec![ident("p_instance", 1)],
                    labels: vec![],
                    span: sp(1),
                },
                false,
                1,
            ),
        ],
        1,
    );
    let prog = program(vec![pair_struct, get_val, main_fn]);
    let res = hr_lang::types::check(&prog);
    if let Err(e) = &res {
        println!("ERR: {:?}", e);
    }
    assert!(res.is_ok());
}

#[test]
fn test_check_exhaustiveness_generic_enum() {
    let choice_enum = Item::Enum(EnumDecl {
        name: "MyChoice".to_string(),
        type_params: vec!["T".to_string()],
        variants: vec![
            EnumVariant {
                name: "First".to_string(),
                fields: vec![HrType::Named("T".to_string())],
                span: sp(1),
            },
            EnumVariant {
                name: "Second".to_string(),
                fields: vec![],
                span: sp(1),
            },
        ],
        is_public: true,
        span: sp(1),
    });
    let check_choice = generic_func(
        "check_choice",
        vec!["T"],
        vec![param(
            "c",
            HrType::Generic("MyChoice".to_string(), vec![HrType::Named("T".to_string())]),
            1,
        )],
        Some(HrType::Int),
        vec![Stmt::Match {
            scrutinee: ident("c", 1),
            arms: vec![MatchArm {
                pattern: Pattern::Variant {
                    path: vec!["MyChoice".to_string(), "First".to_string()],
                    bindings: vec![Pattern::Wildcard],
                },
                body: vec![Stmt::Return {
                    value: Some(int_lit(1, 1)),
                    span: sp(1),
                }],
                span: sp(1),
            }],
            span: sp(1),
        }],
        1,
    );
    let prog = program(vec![choice_enum, check_choice]);
    let errs = hr_lang::types::check(&prog).expect_err("should fail exhaustiveness");
    assert!(errs
        .iter()
        .any(|e| e.message.contains("missing variant 'Second'")));
}

#[test]
fn test_non_void_function_missing_return_fails() {
    let f = func(
        "compute",
        vec![],
        Some(HrType::Int),
        vec![Stmt::If {
            condition: bool_lit(true, 1),
            then_body: vec![Stmt::Return {
                value: Some(int_lit(42, 1)),
                span: sp(1),
            }],
            else_if_clauses: vec![],
            else_body: None, // Missing else branch means not all paths return!
            span: sp(1),
        }],
        1,
    );
    let prog = program(vec![f]);
    let errs = hr_lang::types::check(&prog)
        .expect_err("non-void function missing return on all paths must fail");
    assert!(errs
        .iter()
        .any(|e| e.message.contains("not all control paths return a value")));
}

#[test]
fn test_non_void_function_all_paths_return_succeeds() {
    let f = func(
        "compute",
        vec![],
        Some(HrType::Int),
        vec![Stmt::If {
            condition: bool_lit(true, 1),
            then_body: vec![Stmt::Return {
                value: Some(int_lit(42, 1)),
                span: sp(1),
            }],
            else_if_clauses: vec![],
            else_body: Some(vec![Stmt::Return {
                value: Some(int_lit(0, 1)),
                span: sp(1),
            }]),
            span: sp(1),
        }],
        1,
    );
    let prog = program(vec![f]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_generic_parameter_count_compatibility() {
    let generic_with_args = HrType::Generic("List".to_string(), vec![HrType::Int]);
    let named_same_name = HrType::Named("List".to_string());
    assert!(!hr_lang::types::types_compatible(
        &generic_with_args,
        &named_same_name
    ));
    assert!(!hr_lang::types::types_compatible(
        &named_same_name,
        &generic_with_args
    ));

    let generic_empty = HrType::Generic("List".to_string(), vec![]);
    assert!(hr_lang::types::types_compatible(
        &generic_empty,
        &named_same_name
    ));
    assert!(hr_lang::types::types_compatible(
        &named_same_name,
        &generic_empty
    ));
}

#[test]
fn test_tagged_return_inference_and_builtin_memory_ops_in_typechecker() {
    let src = "\
        cook find_pos |d-_-b x| ~> d-_-b {uwu}\n\
            vibe x </3 0 {uwu}\n\
                cooked bet(x *_* 2) >_<\n\
            {owo}\n\
            cooked nope >_<\n\
        {owo}\n\
        cook check_even |d-_-b x| ~> d-_-b {uwu}\n\
            vibe (x %_% 2) =_= 0 {uwu}\n\
                cooked nice(x +_+ 10) >_<\n\
            {owo}\n\
            cooked dang(99) >_<\n\
        {owo}\n\
        cook eval_both |d-_-b x| ~> d-_-b {uwu}\n\
            fr a ~> find_pos x // sep >_<\n\
            fr b ~> check_even a // >_<\n\
            vibe_check b {uwu}\n\
                |> nice(v) => {uwu} cooked bet(v) >_< {owo} xD\n\
                |> dang(e) => {uwu} cooked bet(e) >_< {owo} xD\n\
            {owo}\n\
            cooked nope >_<\n\
        {owo}\n\
        cook run_eval |d-_-b x| ~> d-_-b {uwu}\n\
            fr r ~> eval_both x // >_<\n\
            vibe_check r {uwu}\n\
                |> bet(v) => {uwu} cooked v >_< {owo} xD\n\
                |> nope => {uwu} cooked (-_- 1) >_< {owo} xD\n\
            {owo}\n\
            cooked (-_- 1) >_<\n\
        {owo}\n\
    "
    .replace("=_=", hr_lang::lexer::token::LIT_EQUAL);

    let tokens = hr_lang::lexer::tokenize(&src).expect("lex");
    let prog = hr_lang::parser::parse(tokens).expect("parse");
    hr_lang::types::check(&prog).expect("typecheck tagged return inference");

    let mem_src = "\
        aka MmioAddr ~> d-_-b >_<\n\
        cook bump_word |MmioAddr addr| ~> d-_-b {uwu}\n\
            fr d-_-b cur ~> 67 addr >_<\n\
            addr 1337 (cur +_+ 1) >_<\n\
            cooked 67 addr >_<\n\
        {owo}\n\
    ";
    let mem_tokens = hr_lang::lexer::tokenize(mem_src).expect("lex mem_src");
    let mem_prog = hr_lang::parser::parse(mem_tokens).expect("parse mem_src");
    hr_lang::types::check(&mem_prog).expect("typecheck 67 and 1337 without jailbreak");
}
