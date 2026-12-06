//! Block 与 Stmt 解析（§27 line 1510/1511）。
//!
//! 已实现核心控制流：let/var/return/throw/if/for/while/loop/unsafe/expr(+assign)。
//! 复杂控制流（match/select/try_catch/spawn/cancel/parallel）的 AST 节点已定义（§72），
//! 解析方法留待轮 C；本轮遇之发「待轮 C」诊断 + 平衡花括号恢复，绝不 panic（§69.3 line 2782）。

use crate::Parser;
use ail_ast::{
    AssignStmt, Block, ElseBranch, Expr, ExprKind, ForStmt, IfStmt, LetStmt, Stmt, StmtKind,
};
use ail_lexer::TokenKind;

impl<'a> Parser<'a> {
    /// `{ stmt* }`——块内换行分句（Go 语义），空行跳过。
    pub(crate) fn parse_block(&mut self) -> Block {
        let start = self.expect(&TokenKind::LBrace, "'{'");
        let mut stmts = Vec::new();
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                break;
            }
            if self.eat(&TokenKind::Semicolon) {
                continue; // 空语句
            }
            match self.parse_stmt() {
                Some(stmt) => {
                    stmts.push(stmt);
                    self.eat_stmt_terminator();
                }
                None => {
                    self.error_here("expected statement");
                    self.sync_to_stmt();
                }
            }
        }
        self.expect(&TokenKind::RBrace, "'}'");
        Block {
            span: self.span_from(start),
            stmts,
        }
    }

    pub(crate) fn parse_stmt(&mut self) -> Option<Stmt> {
        let start = self.span_here();
        let kind = if self.eat(&TokenKind::KwLet) {
            StmtKind::Let(self.parse_let())
        } else if self.eat(&TokenKind::KwVar) {
            StmtKind::Var(self.parse_let())
        } else if self.eat(&TokenKind::KwReturn) {
            StmtKind::Return(if self.is_stmt_end() {
                None
            } else {
                Some(self.parse_expr())
            })
        } else if self.eat(&TokenKind::KwThrow) {
            StmtKind::Throw(self.parse_expr())
        } else if self.eat(&TokenKind::KwBreak) {
            StmtKind::Expr(Expr {
                span: self.prev_span(),
                kind: ExprKind::Error("break（轮 C 补 BreakStmt）".into()),
            })
        } else if self.eat(&TokenKind::KwContinue) {
            StmtKind::Expr(Expr {
                span: self.prev_span(),
                kind: ExprKind::Error("continue（轮 C 补 ContinueStmt）".into()),
            })
        } else if self.at(&TokenKind::KwIf) {
            StmtKind::If(self.parse_if())
        } else if self.at(&TokenKind::KwFor) {
            StmtKind::For(self.parse_for())
        } else if self.at(&TokenKind::KwWhile) {
            self.bump(); // while
            let cond = self.parse_expr_no_struct_init();
            let body = self.parse_block();
            StmtKind::While { cond, body }
        } else if self.at(&TokenKind::KwLoop) {
            self.bump(); // loop
            StmtKind::Loop(self.parse_block())
        } else if self.at(&TokenKind::KwUnsafe) {
            self.bump(); // unsafe
            StmtKind::Unsafe(self.parse_block())
        } else if matches!(
            self.peek().kind,
            TokenKind::KwMatch
                | TokenKind::KwSelect
                | TokenKind::KwSpawn
                | TokenKind::KwCancel
                | TokenKind::KwParallel
                | TokenKind::KwTry
        ) {
            // 复杂控制流——AST 节点已定义，解析留待轮 C
            return Some(self.skip_round_c_stmt());
        } else {
            // expr / assign 语句
            let e = self.parse_expr();
            match e.kind {
                ExprKind::Assign {
                    op,
                    target,
                    value,
                } => StmtKind::Assign(AssignStmt {
                    target: *target,
                    op,
                    value: *value,
                }),
                _ => StmtKind::Expr(e),
            }
        };
        Some(Stmt {
            span: self.span_from(start),
            kind,
        })
    }

    fn parse_let(&mut self) -> LetStmt {
        let name = self.expect_ident();
        let ty = if self.eat(&TokenKind::Colon) {
            Some(self.parse_type())
        } else {
            None
        };
        self.expect(&TokenKind::Eq, "'=' in let/var binding");
        self.skip_newlines();
        let init = self.parse_expr();
        LetStmt { name, ty, init }
    }

    fn parse_if(&mut self) -> IfStmt {
        self.expect(&TokenKind::KwIf, "'if'");
        let cond = self.parse_expr_no_struct_init();
        let then = self.parse_block();
        let else_branch = if self.eat(&TokenKind::KwElse) {
            self.skip_blank_newlines();
            if self.at(&TokenKind::KwIf) {
                Some(Box::new(ElseBranch::ElseIf(Box::new(self.parse_if()))))
            } else {
                Some(Box::new(ElseBranch::Block(self.parse_block())))
            }
        } else {
            None
        };
        IfStmt {
            cond,
            then,
            else_branch,
        }
    }

    /// `for ident in expr block`（§16 line 681）。`in` 非 56 关键字（§9），按位置识别；
    /// 迭代式同 if/while 条件：`{` 是循环体块，禁 struct-init 探测。
    fn parse_for(&mut self) -> ForStmt {
        self.expect(&TokenKind::KwFor, "'for'");
        let binding = self.expect_ident();
        if self.at_ident("in") {
            self.bump();
        } else {
            self.error_here("expected 'in' after for binding");
        }
        let iter = self.parse_expr_no_struct_init();
        let body = self.parse_block();
        ForStmt {
            binding,
            iter,
            body,
        }
    }

    /// 当前 token 是否构成语句边界（Newline / `;` / `}` / Eof）——用于区分 `return;` 与 `return expr;`。
    fn is_stmt_end(&self) -> bool {
        matches!(
            self.peek().kind,
            TokenKind::Newline | TokenKind::Semicolon | TokenKind::RBrace | TokenKind::Eof
        )
    }

    /// while/if 条件表达式：禁用 struct-init 探测（避免吞掉 `{` then-块，同 Rust `no_struct_expr`）。
    /// flag 仅在本条件解析期间生效；`parse_primary` 在括号内临时解除（`if (P { x: 1 }) == p` 合法）。
    fn parse_expr_no_struct_init(&mut self) -> Expr {
        let saved = self.no_struct_init;
        self.no_struct_init = true;
        let e = self.parse_expr();
        self.no_struct_init = saved;
        e
    }

    /// 轮 C 复杂控制流的诊断降级：发诊断 + 跳过关键字 + 平衡花括号恢复，合成 Error 节点。
    fn skip_round_c_stmt(&mut self) -> Stmt {
        let start = self.span_here();
        let kw = format!("{:?}", self.peek().kind);
        self.error_here(&format!(
            "{kw} 语句解析待轮 C 实现（本轮 parser A 未覆盖 match/select/try_catch/spawn/cancel/for/parallel）"
        ));
        if !matches!(self.peek().kind, TokenKind::Eof) {
            self.bump(); // 关键字
        }
        self.skip_to_stmt_boundary();
        Stmt {
            span: self.span_from(start),
            kind: StmtKind::Error(format!("round C deferred: {kw}")),
        }
    }

    /// 从当前位置跳到语句边界：跨过平衡的 `{...}`，在深度 0 遇 Newline/`;` 或外层 `}` 时停。
    fn skip_to_stmt_boundary(&mut self) {
        let mut depth = 0u32;
        loop {
            match self.peek().kind {
                TokenKind::Eof => return,
                TokenKind::LBrace => {
                    depth += 1;
                    self.bump();
                }
                TokenKind::RBrace => {
                    if depth == 0 {
                        return; // 外层块的 `}`——留给外层 parse_block 收尾
                    }
                    depth -= 1;
                    self.bump();
                }
                TokenKind::Semicolon if depth == 0 => {
                    self.bump();
                    return;
                }
                TokenKind::Newline if depth == 0 => return,
                _ => {
                    self.bump();
                }
            }
        }
    }
}
