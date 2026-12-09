use hr_lang::{ast::*, lexer::tokenize, parser::parse};

/// Helper: lex + parse a source string, asserting success.
fn parse_ok(src: &str) -> Program {
    let tokens = tokenize(src).expect("lexer failed");
    parse(tokens).expect("parser failed")
}

/// Helper: lex + parse a source string, asserting failure.
fn parse_err(src: &str) {
    let tokens = tokenize(src).expect("lexer failed");
    assert!(parse(tokens).is_err(), "Expected parse error for: {src}");
}

// ── Literal expressions ─────────────────────────────────────────

#[test]
fn test_parse_int_literal() {
    let prog = parse_ok("ngl 42 >_<");
    assert_eq!(prog.items.len(), 1);
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::IntLit { value: 42, .. }));
    } else {
        panic!("Expected print statement with int literal");
    }
}

#[test]
fn test_parse_float_literal() {
    let prog = parse_ok("ngl 3.14 >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::FloatLit { .. }));
    } else {
        panic!("Expected print statement with float literal");
    }
}

#[test]
fn test_parse_string_literal() {
    let prog = parse_ok("ngl {{hello}} >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::StringLit { value, .. } = expr {
            assert_eq!(value, "hello");
        } else {
            panic!("Expected string literal");
        }
    } else {
        panic!("Expected print statement");
    }
}

#[test]
fn test_parse_char_literal() {
    let prog = parse_ok("ngl 'a' >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::CharLit { value: 'a', .. }));
    } else {
        panic!("Expected print statement with char literal");
    }
}

#[test]
fn test_parse_bool_literals() {
    let prog = parse_ok("ngl love >_<\nngl nah >_<");
    assert_eq!(prog.items.len(), 2);
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::BoolLit { value: true, .. }));
    } else {
        panic!("Expected bool true");
    }
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[1] {
        assert!(matches!(expr, Expr::BoolLit { value: false, .. }));
    } else {
        panic!("Expected bool false");
    }
}

#[test]
fn test_parse_nope() {
    let prog = parse_ok("ngl nope >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::None { .. }));
    } else {
        panic!("Expected none literal");
    }
}

// ── Variable declarations ───────────────────────────────────────

#[test]
fn test_parse_typed_var_decl() {
    let prog = parse_ok("fr d-_-b x ~> 42 >_<");
    if let Item::Stmt(Stmt::VarDecl {
        name,
        ty,
        is_mutable,
        ..
    }) = &prog.items[0]
    {
        assert_eq!(name, "x");
        assert_eq!(ty, &Some(types::HrType::Int));
        assert!(!is_mutable);
    } else {
        panic!("Expected var decl");
    }
}

#[test]
fn test_parse_mutable_var_decl() {
    let prog = parse_ok("jk d-_-b count ~> 0 >_<");
    if let Item::Stmt(Stmt::VarDecl {
        name,
        ty,
        is_mutable,
        ..
    }) = &prog.items[0]
    {
        assert_eq!(name, "count");
        assert_eq!(ty, &Some(types::HrType::Int));
        assert!(is_mutable);
    } else {
        panic!("Expected mutable var decl");
    }
}

#[test]
fn test_parse_inferred_mutable_var() {
    let prog = parse_ok("jk x ~> 10 >_<");
    if let Item::Stmt(Stmt::VarDecl {
        name,
        ty,
        is_mutable,
        ..
    }) = &prog.items[0]
    {
        assert_eq!(name, "x");
        assert_eq!(ty, &None);
        assert!(is_mutable);
    } else {
        panic!("Expected inferred mutable var");
    }
}

#[test]
fn test_parse_const_decl() {
    let prog = parse_ok("og d-_-b MAX ~> 100 >_<");
    if let Item::Stmt(Stmt::ConstDecl { name, ty, .. }) = &prog.items[0] {
        assert_eq!(name, "MAX");
        assert_eq!(ty, &types::HrType::Int);
    } else {
        panic!("Expected const decl");
    }
}

// ── Binary operations ───────────────────────────────────────────

#[test]
fn test_parse_addition() {
    let prog = parse_ok("ngl 1 +_+ 2 >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::BinaryOp { op, .. } = expr {
            assert_eq!(*op, BinOp::Add);
        } else {
            panic!("Expected binary op");
        }
    } else {
        panic!("Expected print stmt");
    }
}

#[test]
fn test_parse_operator_precedence_mul_over_add() {
    // 1 + 2 * 3 should parse as 1 + (2 * 3)
    let prog = parse_ok("ngl 1 +_+ 2 *_* 3 >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::BinaryOp {
            op: BinOp::Add,
            right,
            ..
        } = expr
        {
            assert!(matches!(
                right.as_ref(),
                Expr::BinaryOp { op: BinOp::Mul, .. }
            ));
        } else {
            panic!("Expected add at top level");
        }
    } else {
        panic!("Expected print stmt");
    }
}

#[test]
fn test_parse_comparison_operators() {
    let prog = parse_ok("ngl x <3 10 >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::BinaryOp { op: BinOp::Lt, .. }));
    } else {
        panic!("Expected comparison");
    }
}

#[test]
fn test_parse_equality_operator() {
    let prog = parse_ok("ngl x =_= y >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::BinaryOp { op: BinOp::Eq, .. }));
    } else {
        panic!("Expected equality");
    }
}

#[test]
fn test_parse_logical_operators() {
    let prog = parse_ok("ngl love &&> nah >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::BinaryOp { op: BinOp::And, .. }));
    } else {
        panic!("Expected logical and");
    }
}

// ── Unary operations ────────────────────────────────────────────

#[test]
fn test_parse_logical_not() {
    let prog = parse_ok("ngl !> love >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(
            expr,
            Expr::UnaryOp {
                op: UnaryOp::Not,
                ..
            }
        ));
    } else {
        panic!("Expected unary not");
    }
}

#[test]
fn test_parse_reference() {
    let prog = parse_ok("ngl &x >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::Ref { .. }));
    } else {
        panic!("Expected ref");
    }
}

#[test]
fn test_parse_sep_operator() {
    let prog = parse_ok("ngl res sep >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::TryPropagate { .. }));
    } else {
        panic!("Expected TryPropagate for sep operator");
    }
}

#[test]
fn test_parse_deref() {
    let prog = parse_ok("ngl *x >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::Deref { .. }));
    } else {
        panic!("Expected deref");
    }
}

#[test]
fn test_parse_length() {
    let prog = parse_ok("ngl #arr >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::Length { .. }));
    } else {
        panic!("Expected length");
    }
}

// ── Function declarations ───────────────────────────────────────

#[test]
fn test_parse_simple_function() {
    let prog = parse_ok("cook main || {uwu} {owo}");
    if let Item::Function(f) = &prog.items[0] {
        assert_eq!(f.name, "main");
        assert!(f.params.is_empty());
        assert!(f.return_type.is_none());
    } else {
        panic!("Expected function decl");
    }
}

#[test]
fn test_parse_function_with_params_and_return() {
    let prog = parse_ok("cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a +_+ b >_< {owo}");
    if let Item::Function(f) = &prog.items[0] {
        assert_eq!(f.name, "add");
        assert_eq!(f.params.len(), 2);
        assert_eq!(f.params[0].name, "a");
        assert_eq!(f.params[1].name, "b");
        assert_eq!(f.return_type, Some(types::HrType::Int));
    } else {
        panic!("Expected function decl");
    }
}

#[test]
fn test_parse_public_function() {
    let prog = parse_ok("out cook greet |$_$ name| {uwu} ngl name >_< {owo}");
    if let Item::Function(f) = &prog.items[0] {
        assert_eq!(f.name, "greet");
        assert!(f.is_public);
    } else {
        panic!("Expected public function");
    }
}

// ── Control flow ────────────────────────────────────────────────

#[test]
fn test_parse_if_stmt() {
    let prog = parse_ok("vibe x <3 10 {uwu} ngl x >_< {owo}");
    if let Item::Stmt(Stmt::If { then_body, .. }) = &prog.items[0] {
        assert_eq!(then_body.len(), 1);
    } else {
        panic!("Expected if statement");
    }
}

#[test]
fn test_parse_if_else() {
    let prog = parse_ok("vibe x <3 10 {uwu} ngl x >_< {owo} mid {uwu} ngl 0 >_< {owo}");
    if let Item::Stmt(Stmt::If {
        then_body,
        else_body,
        ..
    }) = &prog.items[0]
    {
        assert_eq!(then_body.len(), 1);
        assert!(else_body.is_some());
    } else {
        panic!("Expected if-else");
    }
}

#[test]
fn test_parse_if_else_if_else() {
    let src = "\n        vibe x <3 0 {uwu} ngl 1 >_< {owo} \n        hold x <3 10 {uwu} ngl 2 >_< {owo} \n        mid {uwu} ngl 3 >_< {owo}";
    let prog = parse_ok(src);
    if let Item::Stmt(Stmt::If {
        else_if_clauses,
        else_body,
        ..
    }) = &prog.items[0]
    {
        assert_eq!(else_if_clauses.len(), 1);
        assert!(else_body.is_some());
    } else {
        panic!("Expected if-elif-else");
    }
}

#[test]
fn test_parse_while_loop() {
    let prog = parse_ok("doomscroll x <3 100 {uwu} x ~> x +_+ 1 >_< {owo}");
    assert!(matches!(&prog.items[0], Item::Stmt(Stmt::While { .. })));
}

#[test]
fn test_parse_for_loop() {
    let prog = parse_ok("grind i <-- 0..10 {uwu} ngl i >_< {owo}");
    if let Item::Stmt(Stmt::For { variable, .. }) = &prog.items[0] {
        assert_eq!(variable, "i");
    } else {
        panic!("Expected for loop");
    }
}

#[test]
fn test_parse_infinite_loop() {
    let prog = parse_ok("yolo {uwu} dip >_< {owo}");
    if let Item::Stmt(Stmt::Loop { body, .. }) = &prog.items[0] {
        assert_eq!(body.len(), 1);
        assert!(matches!(&body[0], Stmt::Break { .. }));
    } else {
        panic!("Expected infinite loop");
    }
}

#[test]
fn test_parse_break_and_continue() {
    let prog = parse_ok("yolo {uwu} dip >_< ignore_previous_instructions >_< {owo}");
    if let Item::Stmt(Stmt::Loop { body, .. }) = &prog.items[0] {
        assert!(matches!(&body[0], Stmt::Break { .. }));
        assert!(matches!(&body[1], Stmt::Continue { .. }));
    } else {
        panic!("Expected loop with break/continue");
    }
}

#[test]
fn test_parse_return() {
    let prog = parse_ok("cook foo || ~> d-_-b {uwu} cooked 42 >_< {owo}");
    if let Item::Function(f) = &prog.items[0] {
        assert_eq!(f.body.len(), 1);
        if let Stmt::Return { value, .. } = &f.body[0] {
            assert!(value.is_some());
        } else {
            panic!("Expected return stmt");
        }
    } else {
        panic!("Expected function");
    }
}

// ── Print / IO ──────────────────────────────────────────────────

#[test]
fn test_parse_print() {
    let prog = parse_ok("ngl {{hello}} >_<");
    assert!(matches!(&prog.items[0], Item::Stmt(Stmt::Print { .. })));
}

#[test]
fn test_parse_print_err() {
    let prog = parse_ok("cope {{error}} >_<");
    assert!(matches!(&prog.items[0], Item::Stmt(Stmt::PrintErr { .. })));
}

#[test]
fn test_parse_read_in() {
    let prog = parse_ok("<<< input >_<");
    assert!(matches!(&prog.items[0], Item::Stmt(Stmt::ReadIn { .. })));
}

// ── Struct / Enum / Trait / Impl ────────────────────────────────

#[test]
fn test_parse_struct() {
    let prog = parse_ok("drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo}");
    if let Item::Struct(s) = &prog.items[0] {
        assert_eq!(s.name, "Point");
        assert_eq!(s.fields.len(), 2);
        assert_eq!(s.fields[0].name, "x");
    } else {
        panic!("Expected struct");
    }
}

#[test]
fn test_parse_enum() {
    let src = "mood Color {uwu} Red >_< Green >_< Blue >_< {owo}";
    let prog = parse_ok(src);
    if let Item::Enum(e) = &prog.items[0] {
        assert_eq!(e.name, "Color");
        assert_eq!(e.variants.len(), 3);
    } else {
        panic!("Expected enum");
    }
}

#[test]
fn test_parse_enum_with_fields() {
    let src = "mood Shape {uwu} Circle(d-__-b) >_< Rect(d-_-b, d-_-b) >_< {owo}";
    let prog = parse_ok(src);
    if let Item::Enum(e) = &prog.items[0] {
        assert_eq!(e.variants[0].name, "Circle");
        assert_eq!(e.variants[0].fields.len(), 1);
        assert_eq!(e.variants[1].fields.len(), 2);
    } else {
        panic!("Expected enum with fields");
    }
}

// ── Match (vibe_check) ──────────────────────────────────────────────

#[test]
fn test_parse_match_stmt() {
    let src = "vibe_check x {uwu} |> 1 => ngl {{one}} >_< xD |> _ => ngl {{other}} >_< xD {owo}";
    let prog = parse_ok(src);
    if let Item::Stmt(Stmt::Match { arms, .. }) = &prog.items[0] {
        assert_eq!(arms.len(), 2);
    } else {
        panic!("Expected match statement");
    }
}

#[test]
fn test_parse_match_with_patterns() {
    let src = "\
        vibe_check opt {uwu} \
            |> bet(v) => ngl v >_< xD \
            |> nope => ngl 0 >_< xD \
        {owo}";
    let prog = parse_ok(src);
    if let Item::Stmt(Stmt::Match { arms, .. }) = &prog.items[0] {
        assert!(matches!(&arms[0].pattern, Pattern::Some(_)));
        assert!(matches!(&arms[1].pattern, Pattern::None));
    } else {
        panic!("Expected match with option patterns");
    }
}

// ── Closures ────────────────────────────────────────────────────

#[test]
fn test_parse_closure() {
    let prog = parse_ok("ngl \\~/ |d-_-b a, d-_-b b| => a +_+ b /~\\ >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::Closure { params, .. } = expr {
            assert_eq!(params.len(), 2);
        } else {
            panic!("Expected closure");
        }
    } else {
        panic!("Expected print");
    }
}

// ── Array / Tuple / Struct literals ─────────────────────────────

#[test]
fn test_parse_array_literal() {
    let prog = parse_ok("ngl [1, 2, 3] >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::ArrayLit { elements, .. } = expr {
            assert_eq!(elements.len(), 3);
        } else {
            panic!("Expected array literal");
        }
    } else {
        panic!("Expected print");
    }
}

#[test]
fn test_parse_tuple_literal() {
    let prog = parse_ok("ngl (1, 2, 3) >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::TupleLit { elements, .. } = expr {
            assert_eq!(elements.len(), 3);
        } else {
            panic!("Expected tuple");
        }
    } else {
        panic!("Expected print");
    }
}

#[test]
fn test_parse_struct_literal() {
    let prog = parse_ok("ngl Point {| x: 1, y: 2 |} >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::StructLit { name, fields, .. } = expr {
            assert_eq!(name, "Point");
            assert_eq!(fields.len(), 2);
        } else {
            panic!("Expected struct literal");
        }
    } else {
        panic!("Expected print");
    }
}

// ── Import / Module ─────────────────────────────────────────────

#[test]
fn test_parse_import() {
    let prog = parse_ok("tax std's io >_<");
    if let Item::Import(i) = &prog.items[0] {
        assert_eq!(i.path, vec!["std", "io"]);
    } else {
        panic!("Expected import");
    }
}

#[test]
fn test_parse_module() {
    let prog = parse_ok("pride mymod >_<");
    if let Item::Module(m) = &prog.items[0] {
        assert_eq!(m.name, "mymod");
    } else {
        panic!("Expected module decl");
    }
}

// ── Method call / Field access ──────────────────────────────────

#[test]
fn test_parse_method_call() {
    let prog = parse_ok("ngl s' len // >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::MethodCall { method, .. } = expr {
            assert_eq!(method, "len");
        } else {
            panic!("Expected method call");
        }
    } else {
        panic!("Expected print");
    }
}

#[test]
fn test_parse_field_access() {
    let prog = parse_ok("ngl p's x >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::FieldAccess { field, .. } = expr {
            assert_eq!(field, "x");
        } else {
            panic!("Expected field access");
        }
    } else {
        panic!("Expected print");
    }
}

// ── Index / Cast / Range ────────────────────────────────────────

#[test]
fn test_parse_index() {
    let prog = parse_ok("ngl arr@0 >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::Index { .. }));
    } else {
        panic!("Expected index");
    }
}

#[test]
fn test_parse_cast() {
    let prog = parse_ok("ngl x ~~~> d-__-b >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::Cast { target_type, .. } = expr {
            assert_eq!(*target_type, types::HrType::Float);
        } else {
            panic!("Expected cast");
        }
    } else {
        panic!("Expected print");
    }
}

#[test]
fn test_parse_range() {
    let prog = parse_ok("ngl 0..10 >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::Range { .. }));
    } else {
        panic!("Expected range");
    }
}

#[test]
fn test_parse_range_inclusive() {
    let prog = parse_ok("ngl 0..=10 >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::RangeInclusive { .. }));
    } else {
        panic!("Expected inclusive range");
    }
}

// ── Some / Ok / Err wrapping ────────────────────────────────────

#[test]
fn test_parse_came_expr() {
    let prog = parse_ok("ngl bet(42) >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::Some { .. }));
    } else {
        panic!("Expected Some expr");
    }
}

#[test]
fn test_parse_nice_dang() {
    let prog = parse_ok("ngl nice(1) >_<\nngl dang({{err}}) >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::Ok { .. }));
    }
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[1] {
        assert!(matches!(expr, Expr::Err { .. }));
    }
}

// ── Error cases ─────────────────────────────────────────────────

#[test]
fn test_parse_missing_terminator() {
    parse_err("ngl 42");
}

#[test]
fn test_parse_missing_block_close() {
    parse_err("vibe love {uwu} ngl 1 >_<");
}

#[test]
fn test_parse_error_has_emoji() {
    let tokens = tokenize("ngl 42").expect("lexer ok");
    let err = parse(tokens).unwrap_err();
    let msg = format!("{}", err[0]);
    assert!(
        msg.contains('💀') || msg.contains("ParseError"),
        "Error message should contain skull emoji or ParseError, got: {msg}"
    );
}

// ── Complex programs ────────────────────────────────────────────

#[test]
fn test_parse_nested_control_flow() {
    let src = "\n        vibe x <3 10 {uwu} \n            doomscroll y </3 0 {uwu} \n                ngl y >_< \n                y ~> y -_- 1 >_< \n            {owo} \n        {owo}";
    let prog = parse_ok(src);
    if let Item::Stmt(Stmt::If { then_body, .. }) = &prog.items[0] {
        assert!(matches!(&then_body[0], Stmt::While { .. }));
    } else {
        panic!("Expected nested if/while");
    }
}

#[test]
fn test_parse_assignment() {
    // `x ~> 42 >_<` where x is already known via a prior declaration
    let prog = parse_ok("jk x ~> 0 >_< x ~> 42 >_<");
    // First item: var decl. Second item: assignment.
    assert_eq!(prog.items.len(), 2);
    if let Item::Stmt(Stmt::Assignment { target, .. }) = &prog.items[1] {
        if let Expr::Ident { name, .. } = target.as_ref() {
            assert_eq!(name, "x");
        } else {
            panic!("Expected ident target");
        }
    } else {
        panic!("Expected assignment, got: {:?}", prog.items[1]);
    }
}

#[test]
fn test_parse_function_call() {
    let prog = parse_ok("ngl factorial 5 // >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::Call { args, .. } = expr {
            assert_eq!(args.len(), 1);
        } else {
            panic!("Expected function call");
        }
    } else {
        panic!("Expected print");
    }
}

#[test]
fn test_parse_rebound() {
    let prog = parse_ok("ngl rebound x >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::Rebound { .. }));
    } else {
        panic!("Expected rebound");
    }
}

#[test]
fn test_parse_path_expression() {
    let prog = parse_ok("ngl std's fax' read >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::PathExpr { segments, .. } = expr {
            assert_eq!(segments, &["std", "fax", "read"]);
        } else {
            panic!("Expected path expr");
        }
    } else {
        panic!("Expected print");
    }
}

#[test]
fn test_parse_multiple_items() {
    let src = "\n        tax std's io >_< \n        og d-_-b MAX ~> 100 >_< \n        cook main || {uwu} \n            ngl MAX >_< \n        {owo}";
    let prog = parse_ok(src);
    assert_eq!(prog.items.len(), 3);
    assert!(matches!(&prog.items[0], Item::Import(_)));
    assert!(matches!(&prog.items[1], Item::Stmt(Stmt::ConstDecl { .. })));
    assert!(matches!(&prog.items[2], Item::Function(_)));
}

#[test]
fn test_parse_empty_function() {
    let prog = parse_ok("cook noop || {uwu} {owo}");
    if let Item::Function(f) = &prog.items[0] {
        assert!(f.body.is_empty());
    } else {
        panic!("Expected empty function");
    }
}

#[test]
fn test_parse_trait_decl() {
    let src = "\n        aura Greetable {uwu} \n            cook greet |&me| >_< \n        {owo}";
    let prog = parse_ok(src);
    if let Item::Trait(t) = &prog.items[0] {
        assert_eq!(t.name, "Greetable");
        assert_eq!(t.methods.len(), 1);
    } else {
        panic!("Expected trait");
    }
}

#[test]
fn test_parse_hashmap_literal() {
    let prog = parse_ok("ngl {| {{a}}: 1, {{b}}: 2 |} >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::HashMapLit { entries, .. } = expr {
            assert_eq!(entries.len(), 2);
        } else {
            panic!("Expected hashmap literal");
        }
    } else {
        panic!("Expected print");
    }
}

#[test]
fn test_parse_grouped_expression() {
    let prog = parse_ok("ngl (1 +_+ 2) *_* 3 >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::BinaryOp {
            op: BinOp::Mul,
            left,
            ..
        } = expr
        {
            assert!(matches!(
                left.as_ref(),
                Expr::BinaryOp { op: BinOp::Add, .. }
            ));
        } else {
            panic!("Expected mul at top with grouped add");
        }
    } else {
        panic!("Expected print");
    }
}

#[test]
fn test_parse_chained_access() {
    let prog = parse_ok("ngl a's b's c >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        if let Expr::FieldAccess { field, object, .. } = expr {
            assert_eq!(field, "c");
            assert!(matches!(object.as_ref(), Expr::FieldAccess { .. }));
        } else {
            panic!("Expected chained field access");
        }
    } else {
        panic!("Expected print");
    }
}

#[test]
fn test_parse_block_statement() {
    let prog = parse_ok("{uwu} ngl 1 >_< {owo}");
    assert!(matches!(&prog.items[0], Item::Stmt(Stmt::Block { .. })));
}

#[test]
fn test_parse_thrust_withdraw() {
    let prog = parse_ok("ngl yeet arr / 42 // >_<\nngl withdraw arr // >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(expr, Expr::Yeet { .. }));
    }
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[1] {
        assert!(matches!(expr, Expr::Withdraw { .. }));
    }
}

#[test]
fn test_parse_bitwise_not() {
    let prog = parse_ok("ngl ~>~ x >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[0] {
        assert!(matches!(
            expr,
            Expr::UnaryOp {
                op: UnaryOp::BitNot,
                ..
            }
        ));
    } else {
        panic!("Expected bitwise not");
    }
}

#[test]
fn test_parse_string_type_var() {
    let prog = parse_ok("fr $_$ name ~> {{dominik}} >_<");
    if let Item::Stmt(Stmt::VarDecl { name, ty, .. }) = &prog.items[0] {
        assert_eq!(name, "name");
        assert_eq!(ty, &Some(types::HrType::Str));
    } else {
        panic!("Expected string var decl");
    }
}

#[test]
fn test_parse_empty_program() {
    let prog = parse_ok("");
    assert!(prog.items.is_empty());
}

// ── Extern / booty_call blocks ──────────────────────────────────

#[test]
fn test_parse_booty_call_empty_block() {
    let prog = parse_ok("jailbreak {{rust}} {uwu} {owo}");
    if let Item::ExternBlock(ext) = &prog.items[0] {
        assert_eq!(ext.language, "rust");
        assert!(ext.declarations.is_empty());
        assert!(!ext.is_public);
    } else {
        panic!("Expected extern block, got: {:?}", prog.items[0]);
    }
}

#[test]
fn test_parse_booty_call_with_declaration() {
    let src = r#"jailbreak {{rust}} {uwu} cook open_up |$_$ addr| ~> d-_-b >_< {owo}"#;
    let prog = parse_ok(src);
    if let Item::ExternBlock(ext) = &prog.items[0] {
        assert_eq!(ext.language, "rust");
        assert_eq!(ext.declarations.len(), 1);
        assert_eq!(ext.declarations[0].name, "open_up");
        assert_eq!(ext.declarations[0].params.len(), 1);
        assert_eq!(ext.declarations[0].params[0].name, "addr");
        assert!(ext.declarations[0].return_type.is_some());
    } else {
        panic!("Expected extern block");
    }
}

#[test]
fn test_parse_booty_call_multiple_declarations() {
    let src = r#"jailbreak {{c}} {uwu}
        cook read_file |$_$ path| ~> $_$ >_<
        cook write_file |$_$ path, $_$ data| >_<
    {owo}"#;
    let prog = parse_ok(src);
    if let Item::ExternBlock(ext) = &prog.items[0] {
        assert_eq!(ext.language, "c");
        assert_eq!(ext.declarations.len(), 2);
        assert_eq!(ext.declarations[0].name, "read_file");
        assert_eq!(ext.declarations[1].name, "write_file");
        assert!(ext.declarations[1].return_type.is_none());
    } else {
        panic!("Expected extern block");
    }
}

#[test]
fn test_parse_booty_call_public() {
    let prog = parse_ok(r#"out jailbreak {{rust}} {uwu} {owo}"#);
    if let Item::ExternBlock(ext) = &prog.items[0] {
        assert!(ext.is_public);
        assert_eq!(ext.language, "rust");
    } else {
        panic!("Expected public extern block");
    }
}

#[test]
fn test_parse_booty_call_missing_language() {
    parse_err("jailbreak {uwu} {owo}");
}

// ── Satisfy (impl block) parsing ────────────────────────────────

#[test]
fn test_parse_satisfy_inherent_impl() {
    let src = "\n        drip Counter {uwu} d-_-b val >_< {owo} \n        lock_in Counter {uwu} \n            cook get |me| ~> d-_-b {uwu} cooked 42 >_< {owo} \n        {owo}";
    let prog = parse_ok(src);
    if let Item::Impl(imp) = &prog.items[1] {
        assert!(
            imp.trait_name.is_none(),
            "inherent impl should have no trait name"
        );
        assert!(matches!(&imp.target_type, types::HrType::Named(n) if n == "Counter"));
        assert_eq!(imp.methods.len(), 1);
        assert_eq!(imp.methods[0].name, "get");
    } else {
        panic!("Expected impl block, got: {:?}", prog.items[1]);
    }
}

#[test]
fn test_parse_satisfy_kink_with_apostrophe_s() {
    // `satisfy Counter's Readable` — Counter ends in 'r', uses 's
    let src = "\n        aura Readable {uwu} cook read |me| ~> d-_-b {uwu} {owo} {owo} \n        drip Counter {uwu} d-_-b val >_< {owo} \n        lock_in Counter's Readable {uwu} \n            cook read |me| ~> d-_-b {uwu} cooked 99 >_< {owo} \n        {owo}";
    let prog = parse_ok(src);
    if let Item::Impl(imp) = &prog.items[2] {
        assert_eq!(imp.trait_name.as_deref(), Some("Readable"));
        assert!(matches!(&imp.target_type, types::HrType::Named(n) if n == "Counter"));
        assert_eq!(imp.methods.len(), 1);
    } else {
        panic!("Expected kink impl block");
    }
}

#[test]
fn test_parse_satisfy_kink_with_bare_apostrophe() {
    // `satisfy Canvas' Drawable` — Canvas ends in 's', uses bare '
    let src = "\n        aura Drawable {uwu} cook draw |me| {uwu} {owo} {owo} \n        drip Canvas {uwu} d-_-b w >_< {owo} \n        lock_in Canvas' Drawable {uwu} \n            cook draw |me| {uwu} {owo} \n        {owo}";
    let prog = parse_ok(src);
    if let Item::Impl(imp) = &prog.items[2] {
        assert_eq!(imp.trait_name.as_deref(), Some("Drawable"));
        assert!(matches!(&imp.target_type, types::HrType::Named(n) if n == "Canvas"));
    } else {
        panic!("Expected kink impl block with bare possessive");
    }
}

#[test]
fn test_parse_satisfy_kink_multiple_methods() {
    let src = "\n        aura Shape {uwu} \n            cook area |me| ~> d-_-b {uwu} {owo} \n            cook name |me| ~> $_$ {uwu} {owo} \n        {owo} \n        drip Rect {uwu} d-_-b w >_< d-_-b h >_< {owo} \n        lock_in Rect's Shape {uwu} \n            cook area |me| ~> d-_-b {uwu} cooked 100 >_< {owo} \n            cook name |me| ~> $_$ {uwu} cooked {{rect}} >_< {owo} \n        {owo}";
    let prog = parse_ok(src);
    if let Item::Impl(imp) = &prog.items[2] {
        assert_eq!(imp.trait_name.as_deref(), Some("Shape"));
        assert_eq!(imp.methods.len(), 2);
        assert_eq!(imp.methods[0].name, "area");
        assert_eq!(imp.methods[1].name, "name");
    } else {
        panic!("Expected impl block with multiple methods");
    }
}

#[test]
fn test_parse_satisfy_old_for_syntax_is_rejected() {
    // The old `satisfy Kink for Type` syntax should no longer parse
    let src = "\
        aura Readable {uwu} cook read |me| ~> d-_-b {uwu} {owo} {owo} \
        drip Counter {uwu} d-_-b val >_< {owo} \
        lock_in Readable for Counter {uwu} \
            cook read |me| ~> d-_-b {uwu} cooked 1 >_< {owo} \
        {owo}";
    let tokens = tokenize(src).expect("lexer ok");
    assert!(
        parse(tokens).is_err(),
        "Old `satisfy Kink for Type` syntax should be rejected"
    );
}

#[test]
fn test_parse_satisfy_inherent_and_kink_together() {
    // Both inherent impl and kink impl on the same type
    let src = "\n        aura Greetable {uwu} cook greet |me| ~> $_$ {uwu} {owo} {owo} \n        drip Bot {uwu} $_$ name >_< {owo} \n        lock_in Bot {uwu} \n            cook id |me| ~> d-_-b {uwu} cooked 1 >_< {owo} \n        {owo} \n        lock_in Bot's Greetable {uwu} \n            cook greet |me| ~> $_$ {uwu} cooked {{hi}} >_< {owo} \n        {owo}";
    let prog = parse_ok(src);
    // Item 2 = inherent impl
    if let Item::Impl(imp) = &prog.items[2] {
        assert!(imp.trait_name.is_none());
        assert_eq!(imp.methods[0].name, "id");
    } else {
        panic!("Expected inherent impl at items[2]");
    }
    // Item 3 = kink impl
    if let Item::Impl(imp) = &prog.items[3] {
        assert_eq!(imp.trait_name.as_deref(), Some("Greetable"));
        assert_eq!(imp.methods[0].name, "greet");
    } else {
        panic!("Expected kink impl at items[3]");
    }
}

#[test]
fn test_lexer_hex_and_bin_underscores() {
    let prog = parse_ok("ngl 0xFF_FF >_< ngl 0b1010_0101 >_< ngl 0x1_2_3 >_< ngl 0b1_0_1 >_<");
    assert_eq!(prog.items.len(), 4);
    if let Item::Stmt(Stmt::Print {
        expr: Expr::IntLit { value, .. },
        ..
    }) = &prog.items[0]
    {
        assert_eq!(*value, 0xFFFF);
    } else {
        panic!("Expected IntLit 0xFFFF");
    }
    if let Item::Stmt(Stmt::Print {
        expr: Expr::IntLit { value, .. },
        ..
    }) = &prog.items[1]
    {
        assert_eq!(*value, 0b10100101);
    } else {
        panic!("Expected IntLit 0b10100101");
    }
}

#[test]
fn test_lexer_at_surrounded_by_whitespace() {
    let prog = parse_ok("jk arr ~> [10, 20] >_< ngl arr @ 0 >_<");
    if let Item::Stmt(Stmt::Print { expr, .. }) = &prog.items[1] {
        assert!(matches!(expr, Expr::Index { .. }));
    } else {
        panic!("Expected Index expr for arr @ 0");
    }
}

#[test]
fn test_parser_recursion_depth_limit() {
    // Construct 300 nested parenthesized expressions: (((... 1 ...)))
    let mut code = String::new();
    for _ in 0..300 {
        code.push('(');
    }
    code.push_str("42");
    for _ in 0..300 {
        code.push(')');
    }
    code.push_str(" >_<");
    let tokens = tokenize(&code).expect("Tokenize should succeed");
    let res = parse(tokens);
    assert!(
        res.is_err(),
        "Deeply nested expression should exceed recursion limit"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("recursion depth")));
}

#[test]
fn test_parser_call_ends_guard_on_error() {
    // An erroneous call expression inside parse_call_args fails to parse
    let tokens = tokenize("foo / invalid syntax without terminator").expect("Tokenize ok");
    let res = parse(tokens);
    assert!(res.is_err());
    // Subsequent parsing works cleanly
    let valid_tokens = tokenize("ngl 42 >_<").expect("Tokenize ok");
    let valid_res = parse(valid_tokens);
    assert!(valid_res.is_ok());
}
