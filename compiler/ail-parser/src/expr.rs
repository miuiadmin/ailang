//! 表达式 Pratt 解析（§11 优先级 0-8 / §27 line 1520-1543）。
//!
//! 优先级链（高→低绑定）：
//! `assign`(=,+=,-= 右结合) > `send`(!) > `or`(||) > `and`(&&) > `eq`(== != < > <= >=)
//! > `add`(+ -) > `mul`(* / %) > `unary`(前缀) > `postfix`(call/index/member/turbofish/as) > `primary`

use crate::Parser;
use ail_ast::{AssignOp, BinOp, Expr, ExprKind, Ident, TypeArg, UnaryOp};
use ail_lexer::TokenKind;

impl<'a> Parser<'a> {
    pub(crate) fn parse_expr(&mut self) -> Expr {
        self.parse_assign()
    }

    /// level 0：赋值（=, +=, -=），右结合（§11 line 410）。
    fn parse_assign(&mut self) -> Expr {
        let start = self.span_here();
        let lhs = self.parse_send();
        let op = if self.at(&TokenKind::Eq) {
            Some(AssignOp::Eq)
        } else if self.at(&TokenKind::PlusEq) {
            Some(AssignOp::PlusEq)
        } else if self.at(&TokenKind::MinusEq) {
            Some(AssignOp::MinusEq)
        } else {
            None
        };
        if let Some(op) = op {
            self.bump();
            self.skip_newlines();
            let value = self.parse_assign(); // 右结合
            return Expr {
                span: self.span_from(start),
                kind: ExprKind::Assign {
                    op,
                    target: Box::new(lhs),
                    value: Box::new(value),
                },
            };
        }
        lhs
    }

    /// `h ! Msg` actor 投递糖（§27 line 1533；非短路，左结合）。
    fn parse_send(&mut self) -> Expr {
        let start = self.span_here();
        let mut lhs = self.parse_or();
        while self.at(&TokenKind::Bang) {
            self.bump();
            self.skip_newlines();
            let msg = self.parse_or();
            lhs = Expr {
                span: self.span_from(start),
                kind: ExprKind::Send {
                    target: Box::new(lhs),
                    msg: Box::new(msg),
                },
            };
        }
        lhs
    }

    /// level 1：`||`（短路或）。
    fn parse_or(&mut self) -> Expr {
        let start = self.span_here();
        let mut lhs = self.parse_and();
        while self.eat(&TokenKind::OrOr) {
            self.skip_newlines();
            let rhs = self.parse_and();
            lhs = Expr {
                span: self.span_from(start),
                kind: ExprKind::Binary {
                    op: BinOp::Or,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
            };
        }
        lhs
    }

    /// level 2：`&&`（短路与）。
    fn parse_and(&mut self) -> Expr {
        let start = self.span_here();
        let mut lhs = self.parse_eq();
        while self.eat(&TokenKind::AndAnd) {
            self.skip_newlines();
            let rhs = self.parse_eq();
            lhs = Expr {
                span: self.span_from(start),
                kind: ExprKind::Binary {
                    op: BinOp::And,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
            };
        }
        lhs
    }

    /// level 3：`==` `!=` `<` `>` `<=` `>=`（左结合）。
    fn parse_eq(&mut self) -> Expr {
        let start = self.span_here();
        let mut lhs = self.parse_add();
        loop {
            let op = if self.at(&TokenKind::EqEq) {
                Some(BinOp::Eq)
            } else if self.at(&TokenKind::BangEq) {
                Some(BinOp::Neq)
            } else if self.at(&TokenKind::Lt) {
                Some(BinOp::Lt)
            } else if self.at(&TokenKind::Gt) {
                Some(BinOp::Gt)
            } else if self.at(&TokenKind::Le) {
                Some(BinOp::Le)
            } else if self.at(&TokenKind::Ge) {
                Some(BinOp::Ge)
            } else {
                None
            };
            let Some(op) = op else { break };
            self.bump();
            self.skip_newlines();
            let rhs = self.parse_add();
            lhs = Expr {
                span: self.span_from(start),
                kind: ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
            };
        }
        lhs
    }

    /// level 4：`+` `-`（左结合）。
    fn parse_add(&mut self) -> Expr {
        let start = self.span_here();
        let mut lhs = self.parse_mul();
        loop {
            let op = if self.at(&TokenKind::Plus) {
                Some(BinOp::Add)
            } else if self.at(&TokenKind::Minus) {
                Some(BinOp::Sub)
            } else {
                None
            };
            let Some(op) = op else { break };
            self.bump();
            self.skip_newlines();
            let rhs = self.parse_mul();
            lhs = Expr {
                span: self.span_from(start),
                kind: ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
            };
        }
        lhs
    }

    /// level 5：`*` `/` `%`（左结合）。
    fn parse_mul(&mut self) -> Expr {
        let start = self.span_here();
        let mut lhs = self.parse_unary();
        loop {
            let op = if self.at(&TokenKind::Star) {
                Some(BinOp::Mul)
            } else if self.at(&TokenKind::Slash) {
                Some(BinOp::Div)
            } else if self.at(&TokenKind::Percent) {
                Some(BinOp::Mod)
            } else {
                None
            };
            let Some(op) = op else { break };
            self.bump();
            self.skip_newlines();
            let rhs = self.parse_unary();
            lhs = Expr {
                span: self.span_from(start),
                kind: ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
            };
        }
        lhs
    }

    /// level 6：一元前缀（`-` `!` `borrow` `borrow_mut` `move` `copy` `await` `try`）+ 后随 `as` cast（RFC 0007）。
    fn parse_unary(&mut self) -> Expr {
        let start = self.span_here();
        let op = if self.at(&TokenKind::Minus) {
            Some(UnaryOp::Neg)
        } else if self.at(&TokenKind::Bang) {
            Some(UnaryOp::Not)
        } else if self.at(&TokenKind::KwBorrow) {
            Some(UnaryOp::Borrow)
        } else if self.at(&TokenKind::KwBorrowMut) {
            Some(UnaryOp::BorrowMut)
        } else if self.at(&TokenKind::KwMove) {
            Some(UnaryOp::Move)
        } else if self.at(&TokenKind::KwCopy) {
            Some(UnaryOp::Copy)
        } else if self.at(&TokenKind::KwAwait) {
            Some(UnaryOp::Await)
        } else if self.at(&TokenKind::KwTry) {
            Some(UnaryOp::Try)
        } else {
            None
        };
        let mut e = if let Some(op) = op {
            self.bump();
            self.skip_newlines();
            let operand = self.parse_unary();
            Expr {
                span: self.span_here(),
                kind: ExprKind::Unary {
                    op,
                    operand: Box::new(operand),
                },
            }
        } else {
            self.parse_postfix()
        };
        // `e as Type`（RFC 0007 §7；cast 比 unary 宽松、比二元紧）。
        while self.at(&TokenKind::KwAs) {
            self.bump();
            self.skip_newlines();
            let target = self.parse_type();
            e = Expr {
                span: self.span_from(start),
                kind: ExprKind::Cast {
                    operand: Box::new(e),
                    target,
                },
            };
        }
        e
    }

    /// level 7：后缀（call / turbofish-call / index / member），左结合链。
    /// pub(crate)：`spawn`/`spawn actor` 的操作数按 §27 line 1516 取 postfix（不含二元算子）。
    pub(crate) fn parse_postfix(&mut self) -> Expr {
        let start = self.span_here();
        let mut e = self.parse_primary();
        loop {
            if self.at(&TokenKind::LParen) {
                let args = self.parse_call_args();
                e = Expr {
                    span: self.span_from(start),
                    kind: ExprKind::Call {
                        callee: Box::new(e),
                        turbofish: vec![],
                        args,
                    },
                };
            } else if self.at(&TokenKind::LBracket) {
                self.bump(); // [
                self.skip_newlines();
                let idx = self.parse_expr();
                self.skip_newlines();
                self.expect(&TokenKind::RBracket, "']'");
                e = Expr {
                    span: self.span_from(start),
                    kind: ExprKind::Index {
                        target: Box::new(e),
                        index: Box::new(idx),
                    },
                };
            } else if self.at(&TokenKind::Dot) {
                self.bump(); // .
                let field = self.expect_ident();
                e = Expr {
                    span: self.span_from(start),
                    kind: ExprKind::Member {
                        target: Box::new(e),
                        field,
                    },
                };
            } else if self.at(&TokenKind::Colon)
                && self.peek_n(1).kind == TokenKind::Colon
            {
                // turbofish `::<T, ...>(args)`（:: 由 lexer 产 Colon Colon，§70）
                self.bump(); // :
                self.bump(); // :
                let turbofish = self.parse_type_args_angle();
                let args = if self.at(&TokenKind::LParen) {
                    self.parse_call_args()
                } else {
                    self.error_here("expected '(' after turbofish '::<'");
                    vec![]
                };
                e = Expr {
                    span: self.span_from(start),
                    kind: ExprKind::Call {
                        callee: Box::new(e),
                        turbofish,
                        args,
                    },
                };
            } else {
                break;
            }
        }
        e
    }

    /// `"<" type_arg ("," type_arg)* ">"`（turbofish / 类型实参组）。
    fn parse_type_args_angle(&mut self) -> Vec<TypeArg> {
        let mut out = Vec::new();
        self.expect(&TokenKind::Lt, "'<' to open type arguments");
        self.skip_newlines();
        if !self.at(&TokenKind::Gt) {
            out.push(self.parse_type_arg());
            self.skip_newlines();
            while self.eat(&TokenKind::Comma) {
                self.skip_newlines();
                out.push(self.parse_type_arg());
                self.skip_newlines();
            }
        }
        self.expect(&TokenKind::Gt, "'>' to close type arguments");
        out
    }

    /// `( expr ("," expr)* )`——括号内 Newline 忽略。
    pub(crate) fn parse_call_args(&mut self) -> Vec<Expr> {
        let mut args = Vec::new();
        self.expect(&TokenKind::LParen, "'('");
        self.skip_newlines();
        if !self.at(&TokenKind::RParen) {
            args.push(self.parse_expr());
            self.skip_newlines();
            while self.eat(&TokenKind::Comma) {
                self.skip_newlines();
                args.push(self.parse_expr());
                self.skip_newlines();
            }
        }
        self.expect(&TokenKind::RParen, "')'");
        args
    }

    /// level 8：primary（literal / self / ident(+struct_init) / paren / list_lit / map_lit）。
    fn parse_primary(&mut self) -> Expr {
        let start = self.span_here();
        if let Some(lit) = self.parse_literal() {
            return Expr {
                span: self.span_from(start),
                kind: ExprKind::Literal(lit),
            };
        }
        // `spawn ...` 作表达式（§21.2 line 1076：`let h = spawn download()`；stmt 位置另走 StmtKind::Spawn）。
        if self.at(&TokenKind::KwSpawn) {
            let stmt = self.parse_spawn();
            return Expr {
                span: self.span_from(start),
                kind: ExprKind::Spawn(Box::new(stmt)),
            };
        }
        // `self` 接收者表达式（统一作 Ident("self")）。
        if self.at(&TokenKind::KwSelf) {
            let span = self.span_here();
            self.bump();
            return Expr {
                span: self.span_from(span),
                kind: ExprKind::Ident(Ident {
                    span,
                    name: "self".to_string(),
                }),
            };
        }
        if matches!(self.peek().kind, TokenKind::Ident(_)) {
            let name = self.expect_ident();
            // struct 字面量 `Name { f: v, ... }`（§27 line 1542）；块上下文不在此处（块是 stmt 级）。
            // 条件语境（`if cond {`/`while cond {`）下 `{` 是 then-块，禁用此探测（stmt.rs 设 flag）。
            if self.at(&TokenKind::LBrace) && !self.no_struct_init {
                return self.parse_struct_init(start, name);
            }
            return Expr {
                span: self.span_from(start),
                kind: ExprKind::Ident(name),
            };
        }
        if self.at(&TokenKind::LParen) {
            self.bump();
            // 括号内恢复 struct 字面量合法（同 Rust：`if (P { x: 1 }) == p`）。
            let saved = self.no_struct_init;
            self.no_struct_init = false;
            self.skip_newlines();
            let inner = self.parse_expr();
            self.skip_newlines();
            self.expect(&TokenKind::RParen, "')'");
            self.no_struct_init = saved;
            return Expr {
                span: self.span_from(start),
                kind: ExprKind::Paren(Box::new(inner)),
            };
        }
        if self.at(&TokenKind::LBracket) {
            return self.parse_list_or_map_lit(start);
        }
        // 错误恢复：推进一步避免死循环，合成 Error expr（§71 line 2845）。
        let msg = format!("expected expression, got {:?}", self.peek().kind);
        self.error_here(&msg);
        if !matches!(self.peek().kind, TokenKind::Eof) {
            self.bump();
        }
        Expr {
            span: self.span_from(start),
            kind: ExprKind::Error(msg),
        }
    }

    /// `Name { f: v (, g: w)* }`（§27 line 1542）。
    fn parse_struct_init(&mut self, start: ail_ast::Span, name: Ident) -> Expr {
        self.expect(&TokenKind::LBrace, "'{' to open struct literal");
        self.skip_newlines();
        let mut fields = Vec::new();
        if !self.at(&TokenKind::RBrace) {
            let fname = self.expect_ident();
            self.expect(&TokenKind::Colon, "':' after field name");
            self.skip_newlines();
            let val = self.parse_expr();
            fields.push((fname, val));
            self.skip_newlines();
            while self.eat(&TokenKind::Comma) {
                self.skip_newlines();
                if self.at(&TokenKind::RBrace) {
                    break;
                }
                let fname = self.expect_ident();
                self.expect(&TokenKind::Colon, "':' after field name");
                self.skip_newlines();
                let val = self.parse_expr();
                fields.push((fname, val));
                self.skip_newlines();
            }
        }
        self.expect(&TokenKind::RBrace, "'}' to close struct literal");
        Expr {
            span: self.span_from(start),
            kind: ExprKind::StructInit { name, fields },
        }
    }

    /// `[a, b]` / `[]`（list）或 `[k: v, ...]` / `[:]`（map）（§27 line 1536/1537）。
    fn parse_list_or_map_lit(&mut self, start: ail_ast::Span) -> Expr {
        self.expect(&TokenKind::LBracket, "'['");
        self.skip_newlines();
        let mut items: Vec<Expr> = Vec::new();
        let mut pairs: Vec<(Expr, Expr)> = Vec::new();
        let mut is_map = false;
        if !self.at(&TokenKind::RBracket) {
            let first = self.parse_expr();
            self.skip_newlines();
            if self.eat(&TokenKind::Colon) {
                is_map = true;
                self.skip_newlines();
                let v = self.parse_expr();
                pairs.push((first, v));
                self.skip_newlines();
                while self.eat(&TokenKind::Comma) {
                    self.skip_newlines();
                    if self.at(&TokenKind::RBracket) {
                        break;
                    }
                    let k = self.parse_expr();
                    self.expect(&TokenKind::Colon, "':' in map literal");
                    self.skip_newlines();
                    let v = self.parse_expr();
                    pairs.push((k, v));
                    self.skip_newlines();
                }
            } else {
                items.push(first);
                while self.eat(&TokenKind::Comma) {
                    self.skip_newlines();
                    if self.at(&TokenKind::RBracket) {
                        break;
                    }
                    items.push(self.parse_expr());
                    self.skip_newlines();
                }
            }
        }
        self.expect(&TokenKind::RBracket, "']'");
        let span = self.span_from(start);
        if is_map {
            Expr {
                span,
                kind: ExprKind::MapLit(pairs),
            }
        } else {
            Expr {
                span,
                kind: ExprKind::ListLit(items),
            }
        }
    }
}
