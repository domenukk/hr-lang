//! Synthetic Stress Test Suite for Challenger M2 1 (Execution Engines & Optimizer)
//!
//! Tests:
//! 1. Lexer tokenization of `&jk`, `&joking`, `&jk_var`, `&jk123`, etc.
//! 2. AST Optimizer constant folding and dead loop elimination (e.g. doomscroll nah { ... }).
//! 3. Dereference mutation (`*ptr = val`) in interpreter and LLVM codegen.

#[cfg(test)]
mod tests {
    use hr_lang::{
        ast::*,
        interpreter::{env::Env, interpret_with_env},
        lexer::{token::TokenKind, tokenize},
        optimizer::optimize,
        parser::parse,
    };

    // ── 1. Lexer `&jk` Tokenization Tests ──────────────────────────────────

    #[test]
    fn test_lexer_amp_wet_tokenization() {
        let cases = vec![
            (
                "&jk x",
                vec![TokenKind::RefMut, TokenKind::Ident("x".into())],
            ),
            (
                "&jk y",
                vec![TokenKind::RefMut, TokenKind::Ident("y".into())],
            ),
            (
                "&joking",
                vec![TokenKind::Ref, TokenKind::Ident("joking".into())],
            ),
            (
                "&jk_var",
                vec![TokenKind::Ref, TokenKind::Ident("jk_var".into())],
            ),
            (
                "&jk123",
                vec![TokenKind::Ref, TokenKind::Ident("jk123".into())],
            ),
            (
                "&wet_var",
                vec![TokenKind::Ref, TokenKind::Ident("wet_var".into())],
            ),
            (
                "&jk *ptr",
                vec![
                    TokenKind::RefMut,
                    TokenKind::Deref,
                    TokenKind::Ident("ptr".into()),
                ],
            ),
            (
                "&jk (a)",
                vec![
                    TokenKind::RefMut,
                    TokenKind::LParen,
                    TokenKind::Ident("a".into()),
                    TokenKind::RParen,
                ],
            ),
        ];

        for (source, expected_kinds) in cases {
            let tokens = tokenize(source).expect("Lexing failed");
            let actual_kinds: Vec<TokenKind> = tokens
                .into_iter()
                .filter(|t| t.kind != TokenKind::Eof)
                .map(|t| t.kind)
                .collect();
            assert_eq!(actual_kinds, expected_kinds, "Mismatch for input: {source}");
        }
    }

    // ── 2. Optimizer Constant Folding & Dead Loop Elimination Tests ─────────

    #[test]
    fn test_optimizer_constant_folding() {
        // Test constant binary operations: 10 +_+ 20 *_* 2 = 50
        let source = "jk d-_-b x ~> 10 +_+ 20 *_* 2 >_<";
        let tokens = tokenize(source).expect("Lexing failed");
        let mut program = parse(tokens).expect("Parsing failed");
        optimize(&mut program);

        if let Item::Stmt(Stmt::VarDecl { value, .. }) = &program.items[0] {
            assert!(
                matches!(value, Expr::IntLit { value: 50, .. }),
                "Expected folded int lit 50, got {:?}",
                value
            );
        } else {
            panic!("Expected VarDecl item");
        }
    }

    #[test]
    fn test_optimizer_dead_loop_elimination() {
        // Test `brainrot nah {uwu} ... {owo}` dead loop elimination inside a perform function
        let source = "\n        cook test_fn || {uwu}\n            doomscroll nah {uwu}\n                jk d-_-b x ~> 99 >_<\n            {owo}\n        {owo}\n        ";
        let tokens = tokenize(source).expect("Lexing failed");
        let mut program = parse(tokens).expect("Parsing failed");
        optimize(&mut program);

        if let Item::Function(f) = &program.items[0] {
            assert_eq!(
                f.body.len(),
                0,
                "Dead brainrot loop was not eliminated from function body: {:?}",
                f.body
            );
        } else {
            panic!("Expected Function item");
        }
    }

    // ── 3. Dereference Mutation in Interpreter Tests ─────────────────────────

    #[test]
    fn test_interpreter_deref_mutation() {
        let source = "\n        jk mut x ~> 42 >_<\n        jk ptr ~> &jk x >_<\n        *ptr ~> 100 >_<\n        ngl x >_<\n        ";
        let tokens = tokenize(source).expect("Lexing failed");
        let program = parse(tokens).expect("Parsing failed");
        let mut env = Env::new();
        interpret_with_env(&program, &mut env).expect("Interpretation failed");

        assert_eq!(
            env.get_output(),
            &["100".to_string()],
            "Dereference mutation failed to update x to 100"
        );
    }
}
