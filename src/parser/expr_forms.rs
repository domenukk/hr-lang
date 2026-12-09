//! Compound, prefix, postfix-infix, and control-flow expression parsers for [`Parser`].

use alloc::{
    boxed::Box,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use super::{
    expr::{Prec, FN_MEM_READ_U16, MEM_PEEK_OPCODE, MEM_POKE_OPCODE},
    Parser,
};
use crate::{
    ast::{Expr, UnaryOp},
    error::HrResult,
    lexer::token::TokenKind,
    span::Span,
};

impl Parser {
    /// Parses a `{uwu} ... {owo}` block body with fresh call-end and condition state so
    /// block/if/match/side_quest expressions nested inside call arguments or conditions
    /// parse inner calls cleanly.
    fn parse_nested_block_body(&mut self) -> HrResult<Vec<crate::ast::Stmt>> {
        let saved_calls = self.expected_call_ends;
        let saved_cond = self.in_condition;
        self.expected_call_ends = 0;
        self.in_condition = false;
        let res = self.parse_block_body();
        self.expected_call_ends = saved_calls;
        self.in_condition = saved_cond;
        res
    }

    pub(super) fn parse_struct_lit(&mut self, name: String, span: Span) -> HrResult<Expr> {
        self.advance(); // consume `{|`
        let saved_calls = self.expected_call_ends;
        let saved_cond = self.in_condition;
        self.expected_call_ends = 0;
        self.in_condition = false;
        let res: HrResult<_> = (|| {
            let mut fields = Vec::new();
            while !self.check(&TokenKind::StructLitClose) && !self.at_end() {
                let (field_name, _) = self.expect_ident()?;
                self.expect(&TokenKind::Colon)?;
                let value = self.parse_expr()?;
                fields.push((field_name, value));
                if !self.match_tok(&TokenKind::Comma) {
                    break;
                }
            }
            Ok(fields)
        })();
        self.expected_call_ends = saved_calls;
        self.in_condition = saved_cond;
        let fields = res?;
        self.expect(&TokenKind::StructLitClose)?;
        Ok(Expr::StructLit { name, fields, span })
    }

    pub(super) fn parse_hashmap_lit(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `{|`
        let saved_calls = self.expected_call_ends;
        let saved_cond = self.in_condition;
        self.expected_call_ends = 0;
        self.in_condition = false;
        let res: HrResult<_> = (|| {
            let mut entries = Vec::new();
            while !self.check(&TokenKind::StructLitClose) && !self.at_end() {
                let key = self.parse_expr()?;
                self.expect(&TokenKind::Colon)?;
                let value = self.parse_expr()?;
                entries.push((key, value));
                if !self.match_tok(&TokenKind::Comma) {
                    break;
                }
            }
            Ok(entries)
        })();
        self.expected_call_ends = saved_calls;
        self.in_condition = saved_cond;
        let entries = res?;
        self.expect(&TokenKind::StructLitClose)?;
        Ok(Expr::HashMapLit { entries, span })
    }

    pub(super) fn parse_paren_or_tuple(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `(`
        if self.check(&TokenKind::RParen) {
            self.advance();
            return Ok(Expr::TupleLit {
                elements: vec![],
                span,
            });
        }
        let saved_calls = self.expected_call_ends;
        let saved_cond = self.in_condition;
        self.expected_call_ends = 0;
        self.in_condition = false;
        let res: HrResult<_> = (|| {
            let first = self.parse_expr()?;
            if self.match_tok(&TokenKind::Comma) {
                let mut elements = vec![first];
                while !self.check(&TokenKind::RParen) && !self.at_end() {
                    elements.push(self.parse_expr()?);
                    if !self.match_tok(&TokenKind::Comma) {
                        break;
                    }
                }
                Ok(Expr::TupleLit { elements, span })
            } else {
                Ok(first)
            }
        })();
        self.expected_call_ends = saved_calls;
        self.in_condition = saved_cond;
        let expr = res?;
        self.expect(&TokenKind::RParen)?;
        Ok(expr)
    }

    pub(super) fn parse_array_lit(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `[`
        let saved_calls = self.expected_call_ends;
        let saved_cond = self.in_condition;
        self.expected_call_ends = 0;
        self.in_condition = false;
        let res: HrResult<_> = (|| {
            let mut elements = Vec::new();
            while !self.check(&TokenKind::RBracket) && !self.at_end() {
                elements.push(self.parse_expr()?);
                if !self.match_tok(&TokenKind::Comma) {
                    break;
                }
            }
            Ok(elements)
        })();
        self.expected_call_ends = saved_calls;
        self.in_condition = saved_cond;
        let elements = res?;
        self.expect(&TokenKind::RBracket)?;
        Ok(Expr::ArrayLit { elements, span })
    }

    pub(super) fn parse_closure(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `\~/`
        let params = self.parse_pipe_params()?;
        self.expect(&TokenKind::FatArrow)?; // `=>`
        let saved_calls = self.expected_call_ends;
        let saved_cond = self.in_condition;
        self.expected_call_ends = 0;
        self.in_condition = false;
        let body_res = self.parse_expr();
        self.expected_call_ends = saved_calls;
        self.in_condition = saved_cond;
        let body = body_res?;
        self.expect(&TokenKind::ClosureClose)?; // `/~\`
        Ok(Expr::Closure {
            params,
            body: Box::new(body),
            span,
        })
    }

    pub(super) fn parse_unary(&mut self, op: UnaryOp) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        let operand = self.parse_expr_prec(Prec::Unary)?;
        Ok(Expr::UnaryOp {
            op,
            operand: Box::new(operand),
            span,
        })
    }

    /// Dispatch an `IntLit` seen in prefix position. `67 <operand>` is the
    /// memory-peek intrinsic; any other value, or `67` followed by `1337` (poke),
    /// a call-argument trailing label, a condition block `{uwu}`, or a non-expression
    /// token, is an ordinary integer literal.
    pub(super) fn parse_int_lit_or_mem_peek(&mut self, value: i64) -> HrResult<Expr> {
        let next_kind = &self.peek_ahead(1).kind;
        let followed_by_poke = matches!(next_kind, TokenKind::IntLit(v) if *v == MEM_POKE_OPCODE);
        let followed_by_call_arg_label = self.expected_call_ends > 0
            && Self::is_arg_label_kind(next_kind)
            && matches!(
                self.peek_ahead(2).kind,
                TokenKind::ArgSep | TokenKind::CallEnd
            );
        let followed_by_cond_block = self.in_condition && matches!(next_kind, TokenKind::BlockOpen);
        if value == MEM_PEEK_OPCODE
            && !followed_by_poke
            && !followed_by_call_arg_label
            && !followed_by_cond_block
            && Self::is_start_of_expr_kind(next_kind)
        {
            self.parse_mem_peek()
        } else {
            self.parse_int_lit()
        }
    }

    /// Parse the `67` memory-peek prefix intrinsic: `67 <addr>` desugars to
    /// `hr_memory_read_u16(addr)`.
    fn parse_mem_peek(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        let addr = self.parse_expr_prec(Prec::Unary)?;
        Ok(self.make_intrinsic_call(FN_MEM_READ_U16, vec![addr], span))
    }

    /// Build a desugared implicit call to a runtime intrinsic function.
    pub(super) fn make_intrinsic_call(&self, fn_name: &str, args: Vec<Expr>, span: Span) -> Expr {
        let labels = vec![None; args.len()];
        Expr::Call {
            callee: Box::new(Expr::Ident {
                name: fn_name.to_string(),
                span,
            }),
            args,
            labels,
            span,
        }
    }

    pub(super) fn parse_ref_expr(&mut self, is_mut: bool) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        let value = self.parse_expr_prec(Prec::Unary)?;
        if is_mut {
            Ok(Expr::RefMut {
                value: Box::new(value),
                span,
            })
        } else {
            Ok(Expr::Ref {
                value: Box::new(value),
                span,
            })
        }
    }

    pub(super) fn parse_deref_expr(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        let value = self.parse_expr_prec(Prec::Unary)?;
        Ok(Expr::Deref {
            value: Box::new(value),
            span,
        })
    }

    pub(super) fn parse_length_expr(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        let value = self.parse_expr_prec(Prec::Unary)?;
        Ok(Expr::Length {
            value: Box::new(value),
            span,
        })
    }

    pub(super) fn parse_rebound_expr(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        let value = self.parse_expr_prec(Prec::Unary)?;
        Ok(Expr::Rebound {
            value: Box::new(value),
            span,
        })
    }

    pub(super) fn parse_access(&mut self, left: Expr) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `'s`
        if let TokenKind::IntLit(idx) = *self.current_kind() {
            if !matches!(self.peek_ahead(1).kind, TokenKind::LParen) {
                self.advance();
                return Ok(Expr::FieldAccess {
                    object: Box::new(left),
                    field: idx.to_string(),
                    span,
                });
            }
        }
        let (member, _) = self.expect_ident()?;

        if self.check(&TokenKind::CallEnd) && self.count_call_ends_ahead() > self.expected_call_ends
        {
            self.advance();
            Ok(Expr::MethodCall {
                receiver: Box::new(left),
                method: member,
                args: vec![],
                labels: vec![],
                span,
            })
        } else if self.is_start_of_expr() && self.count_call_ends_ahead() > self.expected_call_ends
        {
            let (args, labels) = self.parse_call_args()?;
            Ok(Expr::MethodCall {
                receiver: Box::new(left),
                method: member,
                args,
                labels,
                span,
            })
        } else {
            Ok(Expr::FieldAccess {
                object: Box::new(left),
                field: member,
                span,
            })
        }
    }

    pub(super) fn parse_index(&mut self, left: Expr) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `@`
        let index = self.parse_expr_prec(Prec::Postfix)?;
        Ok(Expr::Index {
            object: Box::new(left),
            index: Box::new(index),
            span,
        })
    }

    pub(super) fn parse_cast(&mut self, left: Expr) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `~~~>`
        let target_type = self.parse_type()?;
        Ok(Expr::Cast {
            value: Box::new(left),
            target_type,
            span,
        })
    }

    pub(super) fn parse_range(&mut self, start: Expr, inclusive: bool) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `..` or `..=`
        let end = self.parse_expr_prec(Prec::Additive)?;
        if inclusive {
            Ok(Expr::RangeInclusive {
                start: Box::new(start),
                end: Box::new(end),
                span,
            })
        } else {
            Ok(Expr::Range {
                start: Box::new(start),
                end: Box::new(end),
                span,
            })
        }
    }

    /// Parse `vibe` as an expression (if-expression), supporting `hold` (`else if`) chains.
    pub(super) fn parse_if_expr(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `vibe`
        let condition = self.parse_condition()?;
        self.expect_block_open()?;
        let then_body = self.parse_nested_block_body()?;
        self.expect_block_close()?;

        let mut else_if_clauses = Vec::new();
        while self.check(&TokenKind::Hold) {
            let eif_span = self.current_span();
            self.advance(); // consume `hold`
            let eif_cond = self.parse_condition()?;
            self.expect_block_open()?;
            let eif_body = self.parse_nested_block_body()?;
            self.expect_block_close()?;
            else_if_clauses.push((eif_cond, eif_body, eif_span));
        }

        let mut else_body = if self.match_tok(&TokenKind::Mid) {
            self.expect_block_open()?;
            let body = self.parse_nested_block_body()?;
            self.expect_block_close()?;
            body
        } else {
            vec![]
        };

        for (eif_cond, eif_body, eif_span) in else_if_clauses.into_iter().rev() {
            let nested = Expr::IfExpr {
                condition: Box::new(eif_cond),
                then_body: eif_body,
                else_body,
                span: eif_span,
            };
            else_body = vec![crate::ast::Stmt::ExprStmt {
                expr: nested,
                span: eif_span,
            }];
        }

        Ok(Expr::IfExpr {
            condition: Box::new(condition),
            then_body,
            else_body,
            span,
        })
    }

    /// Parse `vibe_check` as an expression.
    pub(super) fn parse_match_expr(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `vibe_check`
        let scrutinee = self.parse_condition()?;
        self.expect_block_open()?;
        let saved_calls = self.expected_call_ends;
        let saved_cond = self.in_condition;
        self.expected_call_ends = 0;
        self.in_condition = false;
        let res: HrResult<_> = (|| {
            let mut arms = Vec::new();
            while self.check(&TokenKind::BitwiseOr) && !self.at_end() {
                arms.push(self.parse_match_arm()?);
            }
            Ok(arms)
        })();
        self.expected_call_ends = saved_calls;
        self.in_condition = saved_cond;
        let arms = res?;
        self.expect_block_close()?;
        Ok(Expr::MatchExpr {
            scrutinee: Box::new(scrutinee),
            arms,
            span,
        })
    }

    /// Parse a `{uwu} ... {owo}` block as an expression.
    pub(super) fn parse_block_expr(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `{uwu}`
        let stmts = self.parse_nested_block_body()?;
        self.expect_block_close()?;

        Ok(Expr::IfExpr {
            condition: Box::new(Expr::BoolLit { value: true, span }),
            then_body: stmts,
            else_body: vec![],
            span,
        })
    }

    pub(super) fn parse_yeet_expr(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        let saved = self.expected_call_ends;
        self.expected_call_ends += 1;
        let res: HrResult<(Expr, Expr)> = (|| {
            let collection = self.parse_expr()?;
            self.expect(&TokenKind::ArgSep)?;
            let value = self.parse_expr()?;
            Ok((collection, value))
        })();
        self.expected_call_ends = saved;
        let (collection, value) = res?;
        self.expect(&TokenKind::CallEnd)?;
        Ok(Expr::Yeet {
            collection: Box::new(collection),
            value: Box::new(value),
            span,
        })
    }

    pub(super) fn parse_withdraw_expr(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance();
        let saved = self.expected_call_ends;
        self.expected_call_ends += 1;
        let res = self.parse_expr();
        self.expected_call_ends = saved;
        let collection = res?;
        self.expect(&TokenKind::CallEnd)?;
        Ok(Expr::Withdraw {
            collection: Box::new(collection),
            span,
        })
    }

    pub(super) fn parse_delegate_expr(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `side_quest`
        self.expect_block_open()?;
        let body = self.parse_nested_block_body()?;
        self.expect_block_close()?;
        Ok(Expr::SideQuest { body, span })
    }

    pub(super) fn parse_debrief_expr(&mut self) -> HrResult<Expr> {
        let span = self.current_span();
        self.advance(); // consume `loot`
        let saved = self.expected_call_ends;
        self.expected_call_ends += 1;
        let res = self.parse_expr();
        self.expected_call_ends = saved;
        let handle = res?;
        self.expect(&TokenKind::CallEnd)?;
        Ok(Expr::Loot {
            handle: Box::new(handle),
            span,
        })
    }
}
