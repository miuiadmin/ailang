//! Block 与 Stmt 解析（§27 line 1510/1511）。
//!
//! 已实现：let/var/return/throw/if/for/while/loop/match/try_catch/spawn/cancel/select/unsafe/expr(+assign)。
//! 余 parallel（§87 #9）留待轮 C：遇之发「待轮 C」诊断 + 平衡花括号恢复，绝不 panic（§69.3 line 2782）。

use crate::Parser;
use ail_ast::{
    Arm, ArmBody, AssignStmt, Block, ElseBranch, Expr, ExprKind, ForStmt, IfStmt, LetStmt,
    MatchStmt, Pattern, PatternKind, SelCase, SelectEntry, SelectStmt, SpawnKind, SpawnStmt, Stmt,
    StmtKind, TryCatchStmt,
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
        } else if self.at(&TokenKind::KwMatch) {
            StmtKind::Match(self.parse_match())
        } else if self.at(&TokenKind::KwTry) && self.peek_n(1).kind == TokenKind::LBrace {
            // §27 line 1517/1546：`try {` → 局部捕获形；`try` 后非 `{` → unary 传播算符（走 expr 语句）。
            StmtKind::TryCatch(self.parse_try_catch())
        } else if self.at(&TokenKind::KwSpawn) {
            StmtKind::Spawn(self.parse_spawn())
        } else if self.at(&TokenKind::KwCancel) {
            self.bump(); // cancel
            StmtKind::Cancel(self.parse_expr())
        } else if self.at(&TokenKind::KwSelect) {
            StmtKind::Select(self.parse_select())
        } else if self.at(&TokenKind::KwParallel) {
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

    /// `match expr { arm* }`（§27 line 1545；arm 形见 §16）。scrutinee 用条件语境：
    /// scrute 后的 `{` 是 arm 表而非 struct 字面量。arm 间以换行分隔，容忍多余逗号。
    fn parse_match(&mut self) -> MatchStmt {
        self.expect(&TokenKind::KwMatch, "'match'");
        let scrutinee = self.parse_expr_no_struct_init();
        self.expect(&TokenKind::LBrace, "'{' to open match arms");
        let arms = self.parse_arm_list("match arms");
        MatchStmt { scrutinee, arms }
    }

    /// `try block "catch" "{" arm* "}"`（§27 line 1546；§89 #1 局部捕获）。
    /// 判别在 [`Self::parse_stmt`]：`try` 后跟 `{` 才进此形，否则 `try expr` 走 unary 传播算符。
    fn parse_try_catch(&mut self) -> TryCatchStmt {
        self.expect(&TokenKind::KwTry, "'try'");
        let body = self.parse_block();
        self.skip_blank_newlines();
        self.expect(&TokenKind::KwCatch, "'catch' after try block");
        self.expect(&TokenKind::LBrace, "'{' to open catch arms");
        let catch_arms = self.parse_arm_list("catch arms");
        TryCatchStmt { body, catch_arms }
    }

    /// `arm*` + 收尾 `}`——match 与 catch 共用（§27 line 1545/1546 同 arm 产生式）。
    fn parse_arm_list(&mut self, context: &str) -> Vec<Arm> {
        let mut arms = Vec::new();
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                break;
            }
            let round_start = self.pos;
            arms.push(self.parse_arm());
            self.skip_blank_newlines();
            self.eat(&TokenKind::Comma);
            self.ensure_progress(round_start, context);
        }
        self.expect(&TokenKind::RBrace, "'}' to close arm list");
        arms
    }

    /// `pattern ":" arm_body`（§27 line 1547）。
    fn parse_arm(&mut self) -> Arm {
        let start = self.span_here();
        let pat = self.parse_pattern();
        self.expect(&TokenKind::Colon, "':' after match pattern");
        self.skip_blank_newlines();
        let body = self.parse_arm_body();
        Arm {
            span: self.span_from(start),
            pat,
            body,
        }
    }

    /// `(ident ".")? ident | "_"`（§27 line 1549）。`_` 经词法即 Ident("_")，按名识别通配。
    fn parse_pattern(&mut self) -> Pattern {
        let start = self.span_here();
        if self.at_ident("_") {
            self.bump();
            return Pattern {
                span: self.span_from(start),
                kind: PatternKind::Wild,
            };
        }
        let mut path = vec![self.expect_ident()];
        while self.eat(&TokenKind::Dot) {
            path.push(self.expect_ident());
        }
        Pattern {
            span: self.span_from(start),
            kind: PatternKind::Path(path),
        }
    }

    /// `"{" bind ("," bind)* "->" stmt+ "}" | block`（§27 line 1548）——两形同以 `{` 起头，
    /// 用「箭头前是否仅 ident/逗号序列」lookahead 区分（`->` 非合法表达式算子，无歧义）。
    fn parse_arm_body(&mut self) -> ArmBody {
        if !self.at(&TokenKind::LBrace) {
            self.error_here("expected '{' to start match arm body");
            return ArmBody::Block(Block {
                span: self.span_here(),
                stmts: Vec::new(),
            });
        }
        if !self.inline_binds_ahead() {
            return ArmBody::Block(self.parse_block());
        }
        self.bump(); // {
        self.skip_blank_newlines();
        let mut binds = vec![self.expect_ident()];
        self.skip_blank_newlines();
        while self.eat(&TokenKind::Comma) {
            self.skip_blank_newlines();
            binds.push(self.expect_ident());
            self.skip_blank_newlines();
        }
        self.expect(&TokenKind::Arrow, "'->' after arm binds");
        let mut stmts = Vec::new();
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                break;
            }
            let round_start = self.pos;
            match self.parse_stmt() {
                Some(s) => {
                    stmts.push(s);
                    self.eat_stmt_terminator();
                }
                None => {
                    self.error_here("expected statement");
                    self.sync_to_stmt();
                }
            }
            self.ensure_progress(round_start, "inline match arm body");
        }
        self.expect(&TokenKind::RBrace, "'}' to close arm body");
        ArmBody::Inline { binds, stmts }
    }

    /// lookahead：当前 `{` 之后是否为 `bind ("," bind)* "->"`（忽略换行）。越界按 Eof 处理。
    fn inline_binds_ahead(&self) -> bool {
        let kind_at = |i: usize| {
            let last = self.tokens.len() - 1;
            &self.tokens[i.min(last)].kind
        };
        let mut i = self.pos + 1;
        while matches!(kind_at(i), TokenKind::Newline) {
            i += 1;
        }
        if !matches!(kind_at(i), TokenKind::Ident(_)) {
            return false;
        }
        i += 1;
        loop {
            while matches!(kind_at(i), TokenKind::Newline) {
                i += 1;
            }
            match kind_at(i) {
                TokenKind::Arrow => return true,
                TokenKind::Comma => {
                    i += 1;
                    while matches!(kind_at(i), TokenKind::Newline) {
                        i += 1;
                    }
                    if !matches!(kind_at(i), TokenKind::Ident(_)) {
                        return false;
                    }
                    i += 1;
                }
                _ => return false,
            }
        }
    }

    /// `spawn ("detached")? "actor"? ( postfix | block )`（§27 line 1516；§87 #4/#5）。
    /// `detached` 为 context word（§9）；三形 Task/Actor/Block 各返对应 Handle 类型（语义层查）。
    pub(crate) fn parse_spawn(&mut self) -> SpawnStmt {
        self.expect(&TokenKind::KwSpawn, "'spawn'");
        let detached = if self.at_ident("detached") {
            self.bump();
            true
        } else {
            false
        };
        let kind = if self.at(&TokenKind::KwActor) {
            self.bump(); // actor
            SpawnKind::Actor(self.parse_postfix())
        } else if self.at(&TokenKind::LBrace) {
            SpawnKind::Block(self.parse_block())
        } else {
            SpawnKind::Task(self.parse_postfix())
        };
        SpawnStmt { detached, kind }
    }

    /// `select { (sel_arm | sel_special)* }`（§27 line 1551-1553；§87 #10）。
    /// sel_arm：`await`? postfix 调用头 + arm_body（头按 Call 拆 callee/args，复用 match arm 体约定）；
    /// sel_special：`default` arm_body / `timeout ( expr )` arm_body——default/timeout 为
    /// select 内 context word（§9，词法产出 Ident）。
    fn parse_select(&mut self) -> SelectStmt {
        self.expect(&TokenKind::KwSelect, "'select'");
        self.expect(&TokenKind::LBrace, "'{' to open select branches");
        let mut entries = Vec::new();
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                break;
            }
            let round_start = self.pos;
            if self.at_ident("default") {
                self.bump(); // default
                self.skip_blank_newlines();
                entries.push(SelectEntry::Default(self.parse_arm_body()));
            } else if self.at_ident("timeout") && self.peek_n(1).kind == TokenKind::LParen {
                self.bump(); // timeout
                self.expect(&TokenKind::LParen, "'(' after timeout");
                self.skip_newlines();
                let expr = self.parse_expr();
                self.skip_newlines();
                self.expect(&TokenKind::RParen, "')' after timeout duration");
                self.skip_blank_newlines();
                entries.push(SelectEntry::Timeout {
                    expr,
                    body: self.parse_arm_body(),
                });
            } else {
                let is_await = self.eat(&TokenKind::KwAwait);
                self.skip_blank_newlines();
                let head = self.parse_postfix();
                // §27 line 1552：分支头是 postfix 调用——拆出 callee/args 存 AST（非 Call 头容忍为 callee）。
                let (callee, args) = match head {
                    Expr {
                        kind: ExprKind::Call { callee, args, .. },
                        ..
                    } => (*callee, args),
                    other => (other, Vec::new()),
                };
                self.skip_blank_newlines();
                let body = self.parse_arm_body();
                entries.push(SelectEntry::Case(SelCase {
                    is_await,
                    callee,
                    args,
                    body,
                }));
            }
            self.skip_blank_newlines();
            self.eat(&TokenKind::Comma);
            self.ensure_progress(round_start, "select branches");
        }
        self.expect(&TokenKind::RBrace, "'}' to close select");
        SelectStmt { entries }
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
