//! Parser 游标与共享基础设施（§71）。
//!
//! 手写递归下降的游标层 + v0.2 最易错点「可选分号换行规则」+ doc 附着 + 错误恢复。
//! 各语法域的解析方法分布在 [`crate::ty`] / [`crate::expr`] / [`crate::item`] / [`crate::stmt`]。

use ail_ast::{Diagnostic, DocComment, Ident, Import, ImportKind, Module, ModulePath, Span, Visibility};
use ail_lexer::{Token, TokenKind};

pub struct Parser<'a> {
    pub(crate) tokens: &'a [Token],
    pub(crate) pos: usize,
    pub(crate) diags: Vec<Diagnostic>,
    /// `()`/`[]` 嵌套深度——**不含** `{}` 块（§70 line 2796：括号内换行忽略；块内换行分句，Go 语义）。
    pub(crate) delim_depth: u32,
    /// 条件语境禁用 struct 字面量探测（§16 `if cond {`/`while cond {`：`{` 是 then-块而非
    /// struct-init，同 Rust `no_struct_expr` 规则；括号内暂停该禁用——`if (P { x: 1 }) == p` 仍合法）。
    pub(crate) no_struct_init: bool,
}

impl<'a> Parser<'a> {
    pub fn new(tokens: &'a [Token]) -> Self {
        Self { tokens, pos: 0, diags: Vec::new(), delim_depth: 0, no_struct_init: false }
    }

    pub fn into_diags(self) -> Vec<Diagnostic> {
        self.diags
    }

    // ─── 游标（tokenize 保证末尾 Eof、tokens 非空；pos 不越过末尾）────────
    pub(crate) fn peek(&self) -> &Token {
        let last = self.tokens.len() - 1;
        &self.tokens[self.pos.min(last)]
    }
    pub(crate) fn peek_n(&self, n: usize) -> &Token {
        let last = self.tokens.len() - 1;
        &self.tokens[(self.pos + n).min(last)]
    }
    pub(crate) fn at(&self, k: &TokenKind) -> bool {
        &self.peek().kind == k
    }
    /// context keyword（§9：where/constraint/on/detached/default/timeout/reply/reduce 非关键字）按名识别。
    pub(crate) fn at_ident(&self, name: &str) -> bool {
        matches!(&self.peek().kind, TokenKind::Ident(s) if s == name)
    }
    pub(crate) fn span_here(&self) -> Span {
        self.peek().span
    }
    pub(crate) fn prev_span(&self) -> Span {
        if self.pos == 0 {
            self.peek().span
        } else {
            self.tokens[self.pos - 1].span
        }
    }
    pub(crate) fn span_from(&self, start: Span) -> Span {
        Span {
            start: start.start,
            end: self.prev_span().end.max(start.end),
            line: start.line,
            col: start.col,
        }
    }
    /// 推进一步，自动维护 `()`/`[]` 深度（不含 `{}`——块内换行须分句）。
    pub(crate) fn bump(&mut self) -> Span {
        let (span, is_open, is_close, is_eof) = {
            let t = self.peek();
            let is_open = matches!(t.kind, TokenKind::LParen | TokenKind::LBracket);
            let is_close = matches!(t.kind, TokenKind::RParen | TokenKind::RBracket);
            let is_eof = matches!(t.kind, TokenKind::Eof);
            (t.span, is_open, is_close, is_eof)
        };
        if is_open {
            self.delim_depth += 1;
        }
        if is_close {
            self.delim_depth = self.delim_depth.saturating_sub(1);
        }
        if !is_eof {
            self.pos += 1;
        }
        span
    }
    pub(crate) fn eat(&mut self, k: &TokenKind) -> bool {
        if self.at(k) {
            self.bump();
            true
        } else {
            false
        }
    }
    /// 期望 k；成功返回其 span，失败发诊断 + dummy span。
    pub(crate) fn expect(&mut self, k: &TokenKind, what: &str) -> Span {
        if self.eat(k) {
            self.prev_span()
        } else {
            self.error_here(&format!("expected {what}"));
            Span::dummy()
        }
    }
    pub(crate) fn expect_ident(&mut self) -> Ident {
        let span = self.span_here();
        let name = match &self.peek().kind {
            TokenKind::Ident(s) => s.clone(),
            _ => {
                self.error_here("expected identifier");
                return Ident { span, name: String::new() };
            }
        };
        self.bump();
        Ident { span, name }
    }

    // ─── 可选分号换行规则（§71 line 2842，v0.2 最易错点）─────────────────
    /// 前一已消费 token 是否为续行触发词（行尾二元算子 / 逗号 / `->` / `=` / `+=` / `-=` / `.` / `:` / `!`）。
    fn prev_continues(&self) -> bool {
        if self.pos == 0 {
            return false;
        }
        matches!(
            &self.tokens[self.pos - 1].kind,
            TokenKind::Plus
                | TokenKind::Minus
                | TokenKind::Star
                | TokenKind::Slash
                | TokenKind::Percent
                | TokenKind::OrOr
                | TokenKind::AndAnd
                | TokenKind::EqEq
                | TokenKind::BangEq
                | TokenKind::Lt
                | TokenKind::Gt
                | TokenKind::Le
                | TokenKind::Ge
                | TokenKind::Eq
                | TokenKind::PlusEq
                | TokenKind::MinusEq
                | TokenKind::Comma
                | TokenKind::Dot
                | TokenKind::Arrow
                | TokenKind::Colon
                | TokenKind::Bang
        )
    }
    /// 吞 Newline（续行语义）：`()`/`[]` 内（delim_depth>0）或前一 token 是续行触发词时吞；否则留作语句边界。
    pub(crate) fn skip_newlines(&mut self) {
        loop {
            if !matches!(self.peek().kind, TokenKind::Newline) {
                break;
            }
            if self.delim_depth > 0 || self.prev_continues() {
                self.bump();
            } else {
                break;
            }
        }
    }
    /// 无条件吞所有连续 Newline（模块级 / 签名组件间 / 块内空行——这些位置 Newline 无语句边界语义）。
    pub(crate) fn skip_blank_newlines(&mut self) {
        while matches!(self.peek().kind, TokenKind::Newline) {
            self.bump();
        }
    }
    /// 语句结束：吞一个 Newline 或 `;`，再吞尾随空行（§71 line 2842）。
    pub(crate) fn eat_stmt_terminator(&mut self) {
        if self.eat(&TokenKind::Newline) || self.eat(&TokenKind::Semicolon) {
            self.skip_blank_newlines();
        }
    }
    /// 成员/字段分隔：吞一个 `,`（并尾随空行）或退化为语句终止符（`,`/`;`/换行均可分隔，§27）。
    pub(crate) fn eat_member_sep(&mut self) {
        if self.eat(&TokenKind::Comma) {
            self.skip_blank_newlines();
        } else {
            self.eat_stmt_terminator();
        }
    }

    // ─── doc 附着（§71 line 2843：连续 `///`，不被空行打断）──────────────
    pub(crate) fn take_doc(&mut self) -> Option<DocComment> {
        if !matches!(self.peek().kind, TokenKind::DocComment(_)) {
            return None;
        }
        let mut content = String::new();
        let mut span = self.span_here();
        loop {
            let s = match &self.peek().kind {
                TokenKind::DocComment(s) => s.clone(),
                _ => break,
            };
            let sp = self.bump();
            if content.is_empty() {
                span = sp;
            } else {
                span.end = sp.end;
            }
            if !content.is_empty() {
                content.push('\n');
            }
            content.push_str(&s);
            // 续 doc：单个 Newline 后仍跟 DocComment → 吞分隔 Newline；空行 / 其他 token → 停
            if matches!(self.peek().kind, TokenKind::Newline)
                && matches!(self.peek_n(1).kind, TokenKind::DocComment(_))
            {
                self.bump();
            } else {
                break;
            }
        }
        Some(DocComment { span, content })
    }

    // ─── 错误恢复（§71 line 2845）──────────────────────────────────────
    pub(crate) fn error_here(&mut self, msg: &str) {
        self.diags
            .push(Diagnostic::error(msg.to_string(), self.span_here()));
    }
    /// 循环进展保证（§71 line 2845 错误恢复）：若本轮未推进游标，发诊断并强制推进一个 token。
    /// `expect_ident` 在坏 token 上不消费——成员/变体一类「先识名后收尾」的循环若首 token 非法
    /// 会原地打转；调用点保存本轮起始 `pos` 并在轮末传回，非 Eof 时保证至少前进一格。
    pub(crate) fn ensure_progress(&mut self, round_start_pos: usize, context: &str) {
        if self.pos == round_start_pos && !self.at(&TokenKind::Eof) {
            self.error_here(&format!("unexpected token in {context}"));
            self.bump();
        }
    }
    /// 跳到顶层声明的同步点：`}` / `;` / 下一声明关键字 / Eof。
    pub(crate) fn sync_to_item(&mut self) {
        loop {
            if matches!(self.peek().kind, TokenKind::Eof) {
                return;
            }
            if matches!(self.peek().kind, TokenKind::RBrace | TokenKind::Semicolon) {
                self.bump();
                return;
            }
            if matches!(
                self.peek().kind,
                TokenKind::KwFn
                    | TokenKind::KwStruct
                    | TokenKind::KwEnum
                    | TokenKind::KwInterface
                    | TokenKind::KwTrait
                    | TokenKind::KwError
                    | TokenKind::KwType
                    | TokenKind::KwMeaning
                    | TokenKind::KwPure
                    | TokenKind::KwAsync
                    | TokenKind::KwAgent
                    | TokenKind::KwTool
                    | TokenKind::KwActor
                    | TokenKind::KwTask
                    | TokenKind::KwServer
                    | TokenKind::KwTest
                    | TokenKind::KwExtern
                    | TokenKind::KwPublic
                    | TokenKind::KwPrivate
            ) {
                return;
            }
            if matches!(&self.peek().kind, TokenKind::Ident(s) if s == "constraint") {
                return;
            }
            self.bump();
        }
    }
    /// 块内语句的同步点：`;` / `}` / 语句起始关键字。
    pub(crate) fn sync_to_stmt(&mut self) {
        loop {
            if matches!(
                self.peek().kind,
                TokenKind::Eof | TokenKind::RBrace | TokenKind::Semicolon
            ) {
                return;
            }
            if matches!(
                self.peek().kind,
                TokenKind::KwLet
                    | TokenKind::KwVar
                    | TokenKind::KwReturn
                    | TokenKind::KwThrow
                    | TokenKind::KwIf
                    | TokenKind::KwWhile
                    | TokenKind::KwLoop
                    | TokenKind::KwMatch
                    | TokenKind::KwSelect
                    | TokenKind::KwSpawn
                    | TokenKind::KwCancel
                    | TokenKind::KwTry
                    | TokenKind::KwUnsafe
                    | TokenKind::KwFor
                    | TokenKind::KwParallel
                    | TokenKind::KwBreak
                    | TokenKind::KwContinue
            ) {
                return;
            }
            self.bump();
        }
    }

    // ─── Module / Import / Visibility ─────────────────────────────────
    pub fn parse_module(&mut self) -> Module {
        let start = self.span_here();
        let package = if self.eat(&TokenKind::KwPackage) {
            self.parse_module_path()
        } else {
            self.error_here("expected 'package' at module start");
            ModulePath(vec![])
        };
        self.skip_blank_newlines();
        let mut imports = Vec::new();
        while self.at(&TokenKind::KwImport) || self.at(&TokenKind::KwFrom) {
            imports.push(self.parse_import());
            self.skip_blank_newlines();
        }
        let mut items = Vec::new();
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::Eof) {
                break;
            }
            let doc = self.take_doc();
            self.skip_blank_newlines();
            let vis = self.parse_visibility();
            self.skip_blank_newlines();
            if let Some(item) = self.try_parse_item(vis, doc) {
                items.push(item);
                self.skip_blank_newlines();
            } else if self.at(&TokenKind::Eof) {
                break;
            } else {
                self.error_here("expected item declaration");
                self.sync_to_item();
            }
        }
        Module {
            span: self.span_from(start),
            package,
            imports,
            items,
        }
    }

    pub(crate) fn parse_module_path(&mut self) -> ModulePath {
        let mut segs = vec![self.expect_ident()];
        while self.eat(&TokenKind::Dot) {
            segs.push(self.expect_ident());
        }
        ModulePath(segs)
    }

    fn parse_import(&mut self) -> Import {
        let start = self.span_here();
        let kind = if self.eat(&TokenKind::KwImport) {
            let path = self.parse_module_path();
            let alias = self
                .eat(&TokenKind::KwAs)
                .then(|| self.expect_ident());
            ImportKind::Plain { path, alias }
        } else {
            self.expect(&TokenKind::KwFrom, "'from'");
            let path = self.parse_module_path();
            self.expect(&TokenKind::KwImport, "'import'");
            let name = self.expect_ident();
            let alias = self
                .eat(&TokenKind::KwAs)
                .then(|| self.expect_ident());
            ImportKind::From { path, name, alias }
        };
        Import {
            span: self.span_from(start),
            kind,
        }
    }

    pub(crate) fn parse_visibility(&mut self) -> Option<Visibility> {
        if self.eat(&TokenKind::KwPublic) {
            Some(Visibility::Public)
        } else if self.eat(&TokenKind::KwPrivate) {
            Some(Visibility::Private)
        } else {
            None
        }
    }

    // try_parse_item / parse_fn / 各声明类 → item.rs；block/stmt → stmt.rs；expr → expr.rs；type → ty.rs
}
