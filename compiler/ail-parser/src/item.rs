//! 顶层 item 解析（§27 line 1469-1505）：fn 完整 + 全声明类（struct/enum/interface/trait/
//! error/type_alias/meaning/constraint/agent/tool/actor/task/server/test/extern）。
//!
//! context keyword（§9，非关键字、按位置识别）：`constraint`（声明）/`where`（子句，见 ty.rs）/
//! `layout`（struct 布局）/`state`·`on`（actor 段）。零新关键字边界。

use crate::Parser;
use ail_ast::{
    AgentDecl, AgentField, ActorDecl, ArmBody, ConstraintDecl, Contract, EffectPath, EnumDecl,
    ErrorDecl, ExternDecl, ExternFn, Field, FnDecl, Ident, InterfaceDecl, Item, ItemKind, MeaningDecl,
    Param, ParamMode, Route, ServerDecl, StringLitOrBlock, StructDecl, StructMember, TaskDecl,
    TestDecl, ToolDecl, TraitDecl, TypeAliasDecl, Variant, Visibility,
};
use ail_lexer::TokenKind;

impl<'a> Parser<'a> {
    /// 顶层分发：按当前 token（含 `pure`/`async` 前缀）决定 item 类型；不识别则返回 None。
    pub(crate) fn try_parse_item(
        &mut self,
        vis: Option<Visibility>,
        doc: Option<ail_ast::DocComment>,
    ) -> Option<Item> {
        let start = self.span_here();
        let (is_pure, is_async) = self.parse_fn_modifiers();
        let kind = if is_pure || is_async || self.at(&TokenKind::KwFn) {
            ItemKind::Fn(self.parse_fn(is_pure, is_async))
        } else if self.at(&TokenKind::KwStruct)
            || (self.at_ident("layout") && self.peek_n(1).kind == TokenKind::LParen)
        {
            // §27 line 1486：`struct := layout? "struct" ...`——layout(C) 是 struct 前缀属性。
            ItemKind::Struct(self.parse_struct())
        } else if self.at(&TokenKind::KwEnum) {
            ItemKind::Enum(self.parse_enum())
        } else if self.at(&TokenKind::KwInterface) {
            ItemKind::Interface(self.parse_interface())
        } else if self.at(&TokenKind::KwTrait) {
            ItemKind::Trait(self.parse_trait())
        } else if self.at(&TokenKind::KwError) {
            ItemKind::Error(self.parse_error_decl())
        } else if self.at(&TokenKind::KwType) {
            ItemKind::TypeAlias(self.parse_type_alias())
        } else if self.at(&TokenKind::KwMeaning) {
            ItemKind::Meaning(self.parse_meaning())
        } else if self.at_ident("constraint") {
            ItemKind::Constraint(self.parse_constraint())
        } else if self.at(&TokenKind::KwAgent) {
            ItemKind::Agent(self.parse_agent())
        } else if self.at(&TokenKind::KwTool) {
            ItemKind::Tool(self.parse_tool())
        } else if self.at(&TokenKind::KwActor) {
            ItemKind::Actor(self.parse_actor())
        } else if self.at(&TokenKind::KwTask) {
            ItemKind::Task(self.parse_task())
        } else if self.at(&TokenKind::KwServer) {
            ItemKind::Server(self.parse_server())
        } else if self.at(&TokenKind::KwTest) {
            ItemKind::Test(self.parse_test())
        } else if self.at(&TokenKind::KwExtern) {
            ItemKind::Extern(self.parse_extern())
        } else {
            return None;
        };
        Some(Item {
            span: self.span_from(start),
            doc,
            visibility: vis,
            kind,
        })
    }

    // ─── fn（完整）──────────────────────────────────────────────────────
    pub(crate) fn parse_fn_modifiers(&mut self) -> (bool, bool) {
        let mut is_pure = false;
        let mut is_async = false;
        loop {
            if !is_pure && self.at(&TokenKind::KwPure) {
                is_pure = true;
                self.bump();
                self.skip_blank_newlines();
            } else if !is_async && self.at(&TokenKind::KwAsync) {
                is_async = true;
                self.bump();
                self.skip_blank_newlines();
            } else {
                break;
            }
        }
        (is_pure, is_async)
    }

    pub(crate) fn parse_fn(&mut self, is_pure: bool, is_async: bool) -> FnDecl {
        self.expect(&TokenKind::KwFn, "'fn'");
        let name = self.expect_ident();
        let generics = self.parse_generics();
        let params = self.parse_params();
        let ret_ty = if self.eat(&TokenKind::Arrow) {
            self.skip_blank_newlines();
            Some(self.parse_type())
        } else {
            None
        };
        // 签名可跨行：`-> T\n where {...}\n requires {...}\n { body }`
        self.skip_blank_newlines();
        let where_clause = self.parse_where_clause();
        let contracts = self.parse_contracts();
        self.skip_blank_newlines();
        let body = if self.at(&TokenKind::LBrace) {
            Some(self.parse_block())
        } else {
            None // fn_sig（interface/trait 用）
        };
        FnDecl {
            is_pure,
            is_async,
            name,
            generics,
            params,
            ret_ty,
            where_clause,
            contracts,
            body,
        }
    }

    pub(crate) fn parse_params(&mut self) -> Vec<Param> {
        let mut params = Vec::new();
        self.expect(&TokenKind::LParen, "'(' for parameters");
        self.skip_newlines();
        if !self.at(&TokenKind::RParen) {
            params.push(self.parse_param());
            self.skip_newlines();
            while self.eat(&TokenKind::Comma) {
                self.skip_newlines();
                params.push(self.parse_param());
                self.skip_newlines();
            }
        }
        self.expect(&TokenKind::RParen, "')'");
        params
    }

    /// param = `ident ":" (mode)? type` | `(mode)? "self"`（§27 line 1484）。
    /// 普通形参 mode 在冒号后（`user: borrow User`）；接收者 mode 在 self 前（`borrow self`），
    /// 裸 `self` 默认 borrow。doc 经 trivia 附着（§70/§71）。
    pub(crate) fn parse_param(&mut self) -> Param {
        let start = self.span_here();
        let doc = self.take_doc();
        self.skip_blank_newlines();
        // 接收者形：(mode)? self —— mode 紧贴 self
        if self.peek_param_mode().is_some() && self.peek_n(1).kind == TokenKind::KwSelf {
            let mode = self.peek_param_mode().unwrap();
            self.bump(); // mode
            let span = self.span_here();
            self.bump(); // self
            return Param {
                span: self.span_from(start),
                doc,
                name: Ident {
                    span,
                    name: "self".to_string(),
                },
                ty: None,
                mode,
                is_self: true,
            };
        }
        // 裸 self（默认 borrow，§27 line 1484）
        if self.at(&TokenKind::KwSelf) {
            let span = self.span_here();
            self.bump();
            return Param {
                span: self.span_from(start),
                doc,
                name: Ident {
                    span,
                    name: "self".to_string(),
                },
                ty: None,
                mode: ParamMode::Borrow,
                is_self: true,
            };
        }
        // 普通形参：ident ":" (mode)? type
        let name = self.expect_ident();
        self.expect(&TokenKind::Colon, "':' after parameter name");
        self.skip_newlines();
        let mode = match self.peek_param_mode() {
            Some(m) => {
                self.bump();
                m
            }
            // 未显式标注 mode → 默认 move（语义分析阶段可按类型精化）
            None => ParamMode::Move,
        };
        let ty = self.parse_type();
        Param {
            span: self.span_from(start),
            doc,
            name,
            ty: Some(ty),
            mode,
            is_self: false,
        }
    }

    /// 当前 token 若为参数 mode 关键字则返回对应 ParamMode。
    fn peek_param_mode(&self) -> Option<ParamMode> {
        match self.peek().kind {
            TokenKind::KwBorrow => Some(ParamMode::Borrow),
            TokenKind::KwBorrowMut => Some(ParamMode::BorrowMut),
            TokenKind::KwMove => Some(ParamMode::Move),
            TokenKind::KwCopy => Some(ParamMode::Copy),
            _ => None,
        }
    }

    /// 契约块（§71 line 2844：fn 签名后、body 前）：effects/requires/ensures，可多个、任意序。
    pub(crate) fn parse_contracts(&mut self) -> Vec<Contract> {
        let mut out = Vec::new();
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::KwEffects) {
                self.bump();
                self.expect(&TokenKind::LBrace, "'{' for effects");
                let mut paths = Vec::new();
                self.skip_blank_newlines();
                while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
                    paths.push(self.parse_effect_path());
                    self.skip_blank_newlines();
                }
                self.expect(&TokenKind::RBrace, "'}' to close effects");
                out.push(Contract::Effects(paths));
            } else if self.at(&TokenKind::KwRequires) || self.at(&TokenKind::KwEnsures) {
                let is_req = self.at(&TokenKind::KwRequires);
                self.bump();
                self.expect(&TokenKind::LBrace, "'{'");
                let mut exprs = Vec::new();
                self.skip_blank_newlines();
                while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
                    exprs.push(self.parse_expr());
                    self.eat_stmt_terminator();
                    self.skip_blank_newlines();
                }
                self.expect(&TokenKind::RBrace, "'}'");
                out.push(if is_req {
                    Contract::Requires(exprs)
                } else {
                    Contract::Ensures(exprs)
                });
            } else {
                break;
            }
        }
        out
    }

    fn parse_effect_path(&mut self) -> EffectPath {
        let mut segs = vec![self.expect_ident()];
        while self.eat(&TokenKind::Dot) {
            segs.push(self.expect_ident());
        }
        EffectPath(segs)
    }

    // ─── struct / trait 共用成员 ───────────────────────────────────────
    pub(crate) fn parse_field(
        &mut self,
        doc: Option<ail_ast::DocComment>,
        vis: Option<Visibility>,
    ) -> Field {
        let start = self.span_here();
        let name = self.expect_ident();
        self.expect(&TokenKind::Colon, "':' after field name");
        let ty = self.parse_type();
        Field {
            span: self.span_from(start),
            doc,
            visibility: vis,
            name,
            ty,
        }
    }

    /// `{ (Field | inline fn)* }`——struct 与 trait 共用（trait 成员为 fn_sig 或带默认实现的 fn）。
    pub(crate) fn parse_struct_members(&mut self) -> Vec<StructMember> {
        let mut out = Vec::new();
        self.expect(&TokenKind::LBrace, "'{' for body");
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                break;
            }
            let round_start = self.pos;
            let doc = self.take_doc();
            self.skip_blank_newlines();
            let vis = self.parse_visibility();
            self.skip_blank_newlines();
            if self.at(&TokenKind::KwFn) || self.at(&TokenKind::KwPure) || self.at(&TokenKind::KwAsync)
            {
                let (is_pure, is_async) = self.parse_fn_modifiers();
                let f = self.parse_fn(is_pure, is_async);
                // NOTE：内联方法的 doc/vis 在本 AST 设计中无字段承载（FnDecl 无 doc/vis 字段），
                // round A 接受此信息丢失；如需保留，后续在 StructMember 加 wrapper 或迁 FnDecl 字段。
                let _ = (doc, vis);
                out.push(StructMember::Fn(f));
            } else {
                let field = self.parse_field(doc, vis);
                out.push(StructMember::Field(field));
            }
            self.eat_member_sep();
            // 坏 token（如非法前缀）上 parse_field 不消费——保证每轮至少前进一格，防死循环。
            self.ensure_progress(round_start, "struct/trait body");
        }
        self.expect(&TokenKind::RBrace, "'}' to close body");
        out
    }

    // ─── 各声明类 ──────────────────────────────────────────────────────
    pub(crate) fn parse_struct(&mut self) -> StructDecl {
        // §27 line 1486：`struct := layout? "struct" ident ...`——layout(C) 前缀属性（如 FFI 布局）。
        let layout = if self.at_ident("layout") && self.peek_n(1).kind == TokenKind::LParen {
            self.bump(); // layout
            self.expect(&TokenKind::LParen, "'(' after layout");
            let repr = self.expect_ident();
            self.expect(&TokenKind::RParen, "')' after layout");
            self.skip_blank_newlines();
            Some(repr)
        } else {
            None
        };
        self.expect(&TokenKind::KwStruct, "'struct'");
        let name = self.expect_ident();
        let generics = self.parse_generics();
        let mut implements = Vec::new();
        if self.eat(&TokenKind::KwImplements) {
            implements.push(self.parse_type());
            self.skip_newlines();
            while self.eat(&TokenKind::Comma) {
                self.skip_newlines();
                implements.push(self.parse_type());
                self.skip_newlines();
            }
        }
        self.skip_blank_newlines();
        let members = self.parse_struct_members();
        StructDecl {
            layout,
            name,
            generics,
            implements,
            members,
        }
    }

    pub(crate) fn parse_enum(&mut self) -> EnumDecl {
        self.expect(&TokenKind::KwEnum, "'enum'");
        let name = self.expect_ident();
        let variants = self.parse_variants();
        EnumDecl { name, variants }
    }

    pub(crate) fn parse_error_decl(&mut self) -> ErrorDecl {
        self.expect(&TokenKind::KwError, "'error'");
        let name = self.expect_ident();
        let variants = self.parse_variants();
        ErrorDecl { name, variants }
    }

    /// `{ Variant | Variant(T, U)* }`——变体以 `,` 或换行分隔（§27 line 1538）。
    fn parse_variants(&mut self) -> Vec<Variant> {
        let mut out = Vec::new();
        self.expect(&TokenKind::LBrace, "'{'");
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                break;
            }
            let round_start = self.pos;
            let start = self.span_here();
            let name = self.expect_ident();
            let payload = if self.eat(&TokenKind::LParen) {
                self.skip_newlines();
                let mut tys = vec![self.parse_type()];
                self.skip_newlines();
                while self.eat(&TokenKind::Comma) {
                    self.skip_newlines();
                    tys.push(self.parse_type());
                    self.skip_newlines();
                }
                self.expect(&TokenKind::RParen, "')'");
                Some(tys)
            } else {
                None
            };
            out.push(Variant {
                span: self.span_from(start),
                name,
                payload,
            });
            self.skip_blank_newlines();
            self.eat(&TokenKind::Comma);
            self.skip_blank_newlines();
            self.ensure_progress(round_start, "enum/error variants");
        }
        self.expect(&TokenKind::RBrace, "'}'");
        out
    }

    pub(crate) fn parse_interface(&mut self) -> InterfaceDecl {
        self.expect(&TokenKind::KwInterface, "'interface'");
        let name = self.expect_ident();
        let generics = self.parse_generics();
        self.expect(&TokenKind::LBrace, "'{'");
        let mut sigs = Vec::new();
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                break;
            }
            let round_start = self.pos;
            let (p, a) = self.parse_fn_modifiers();
            sigs.push(self.parse_fn(p, a));
            self.skip_blank_newlines();
            self.ensure_progress(round_start, "interface body");
        }
        self.expect(&TokenKind::RBrace, "'}'");
        InterfaceDecl { name, generics, sigs }
    }

    pub(crate) fn parse_trait(&mut self) -> TraitDecl {
        self.expect(&TokenKind::KwTrait, "'trait'");
        let name = self.expect_ident();
        let generics = self.parse_generics();
        let members = self.parse_struct_members();
        TraitDecl { name, generics, members }
    }

    pub(crate) fn parse_type_alias(&mut self) -> TypeAliasDecl {
        self.expect(&TokenKind::KwType, "'type'");
        let name = self.expect_ident();
        self.expect(&TokenKind::Eq, "'=' in type alias");
        let aliased = self.parse_type();
        TypeAliasDecl { name, aliased }
    }

    pub(crate) fn parse_meaning(&mut self) -> MeaningDecl {
        self.expect(&TokenKind::KwMeaning, "'meaning'");
        let target = self.expect_ident();
        self.expect(&TokenKind::Colon, "':' after meaning target");
        let text = if self.eat(&TokenKind::LBrace) {
            let mut lines = Vec::new();
            loop {
                self.skip_blank_newlines();
                if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                    break;
                }
                match &self.peek().kind {
                    TokenKind::StrLit(s) => {
                        lines.push(s.clone());
                        self.bump();
                    }
                    _ => {
                        self.error_here("expected string literal in meaning block");
                        break;
                    }
                }
                self.skip_blank_newlines();
            }
            self.expect(&TokenKind::RBrace, "'}'");
            StringLitOrBlock::Block(lines)
        } else {
            match &self.peek().kind {
                TokenKind::StrLit(s) => {
                    let s = s.clone();
                    self.bump();
                    StringLitOrBlock::Single(s)
                }
                _ => {
                    self.error_here("expected string literal after meaning target");
                    StringLitOrBlock::Single(String::new())
                }
            }
        };
        MeaningDecl { target, text }
    }

    /// `constraint target: { expr* }`——context keyword（§9）。
    pub(crate) fn parse_constraint(&mut self) -> ConstraintDecl {
        self.bump(); // constraint（dispatch 已确认）
        let target = self.expect_ident();
        self.expect(&TokenKind::Colon, "':' after constraint target");
        self.expect(&TokenKind::LBrace, "'{' for constraint body");
        let mut exprs = Vec::new();
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                break;
            }
            exprs.push(self.parse_expr());
            self.eat_stmt_terminator();
        }
        self.expect(&TokenKind::RBrace, "'}'");
        ConstraintDecl { target, exprs }
    }

    pub(crate) fn parse_agent(&mut self) -> AgentDecl {
        self.expect(&TokenKind::KwAgent, "'agent'");
        let name = self.expect_ident();
        self.expect(&TokenKind::LBrace, "'{'");
        let mut fields = Vec::new();
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                break;
            }
            let label = self.expect_ident();
            self.expect(&TokenKind::Colon, "':'");
            self.skip_blank_newlines();
            let val = if self.eat(&TokenKind::LBracket) {
                let mut items = Vec::new();
                self.skip_newlines();
                if !self.at(&TokenKind::RBracket) {
                    items.push(self.parse_expr());
                    self.skip_newlines();
                    while self.eat(&TokenKind::Comma) {
                        self.skip_newlines();
                        items.push(self.parse_expr());
                        self.skip_newlines();
                    }
                }
                self.expect(&TokenKind::RBracket, "']'");
                AgentField::List(items)
            } else {
                match &self.peek().kind {
                    TokenKind::StrLit(s) => {
                        let s = s.clone();
                        self.bump();
                        AgentField::Str(s)
                    }
                    _ => {
                        self.error_here("expected string or list in agent field");
                        AgentField::Str(String::new())
                    }
                }
            };
            fields.push((label, val));
            self.eat_stmt_terminator();
        }
        self.expect(&TokenKind::RBrace, "'}'");
        AgentDecl { name, fields }
    }

    pub(crate) fn parse_tool(&mut self) -> ToolDecl {
        self.expect(&TokenKind::KwTool, "'tool'");
        let name = self.expect_ident();
        self.expect(&TokenKind::LBrace, "'{'");
        let mut fns = Vec::new();
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                break;
            }
            let (p, a) = self.parse_fn_modifiers();
            fns.push(self.parse_fn(p, a));
            self.skip_blank_newlines();
        }
        self.expect(&TokenKind::RBrace, "'}'");
        ToolDecl { name, fns }
    }

    pub(crate) fn parse_actor(&mut self) -> ActorDecl {
        self.expect(&TokenKind::KwActor, "'actor'");
        let name = self.expect_ident();
        self.expect(&TokenKind::LBrace, "'{'");
        let mut state = Vec::new();
        let mut message = None;
        let mut on_clauses = Vec::new();
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                break;
            }
            if self.at_ident("state") {
                self.bump(); // state
                self.expect(&TokenKind::LBrace, "'{' for state");
                loop {
                    self.skip_blank_newlines();
                    if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                        break;
                    }
                    let doc = self.take_doc();
                    self.skip_blank_newlines();
                    let vis = self.parse_visibility();
                    self.skip_blank_newlines();
                    state.push(self.parse_field(doc, vis));
                    self.eat_member_sep();
                }
                self.expect(&TokenKind::RBrace, "'}'");
            } else if self.at(&TokenKind::KwMessage) {
                self.bump();
                let mname = self.expect_ident();
                self.expect(&TokenKind::LBrace, "'{' for message");
                let mut mfields = Vec::new();
                loop {
                    self.skip_blank_newlines();
                    if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                        break;
                    }
                    let doc = self.take_doc();
                    self.skip_blank_newlines();
                    let vis = self.parse_visibility();
                    self.skip_blank_newlines();
                    mfields.push(self.parse_field(doc, vis));
                    self.eat_member_sep();
                }
                self.expect(&TokenKind::RBrace, "'}'");
                message = Some((mname, mfields));
            } else if self.at_ident("on") {
                self.bump(); // on
                let msg = self.expect_ident();
                let body = self.parse_arm_body_block();
                on_clauses.push(ail_ast::OnClause { msg, body });
            } else {
                self.error_here("expected 'state'/'message'/'on' in actor body");
                self.sync_to_stmt();
            }
        }
        self.expect(&TokenKind::RBrace, "'}'");
        ActorDecl {
            name,
            state,
            message,
            on_clauses,
        }
    }

    /// `on Msg { stmts }` → 块形 arm body（§27 line 1498；内联 binds 形式留待轮 C）。
    fn parse_arm_body_block(&mut self) -> ArmBody {
        ArmBody::Block(self.parse_block())
    }

    pub(crate) fn parse_task(&mut self) -> TaskDecl {
        self.expect(&TokenKind::KwTask, "'task'");
        let name = self.expect_ident();
        let params = self.parse_params();
        let body = self.parse_block();
        TaskDecl { name, params, body }
    }

    pub(crate) fn parse_server(&mut self) -> ServerDecl {
        self.expect(&TokenKind::KwServer, "'server'");
        let name = self.expect_ident();
        self.expect(&TokenKind::LBrace, "'{'");
        let mut routes = Vec::new();
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                break;
            }
            if self.eat(&TokenKind::KwRoute) {
                let path = match &self.peek().kind {
                    TokenKind::StrLit(s) => {
                        let s = s.clone();
                        self.bump();
                        s
                    }
                    _ => {
                        self.error_here("expected route path string");
                        String::new()
                    }
                };
                self.expect(&TokenKind::LBrace, "'{' for route");
                let mut fns = Vec::new();
                loop {
                    self.skip_blank_newlines();
                    if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                        break;
                    }
                    let (p, a) = self.parse_fn_modifiers();
                    fns.push(self.parse_fn(p, a));
                    self.skip_blank_newlines();
                }
                self.expect(&TokenKind::RBrace, "'}'");
                routes.push(Route { path, fns });
            } else {
                self.error_here("expected 'route' in server body");
                self.sync_to_stmt();
            }
        }
        self.expect(&TokenKind::RBrace, "'}'");
        ServerDecl { name, routes }
    }

    pub(crate) fn parse_test(&mut self) -> TestDecl {
        self.expect(&TokenKind::KwTest, "'test'");
        let name = match &self.peek().kind {
            TokenKind::StrLit(s) => {
                let s = s.clone();
                self.bump();
                s
            }
            TokenKind::Ident(_) => self.expect_ident().name,
            _ => {
                self.error_here("expected test name");
                String::new()
            }
        };
        let body = self.parse_block();
        TestDecl { name, body }
    }

    pub(crate) fn parse_extern(&mut self) -> ExternDecl {
        self.expect(&TokenKind::KwExtern, "'extern'");
        let abi = self.expect_ident();
        self.expect(&TokenKind::LBrace, "'{'");
        let mut fns = Vec::new();
        loop {
            self.skip_blank_newlines();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                break;
            }
            fns.push(self.parse_extern_fn());
            self.skip_blank_newlines();
        }
        self.expect(&TokenKind::RBrace, "'}'");
        ExternDecl { abi, fns }
    }

    fn parse_extern_fn(&mut self) -> ExternFn {
        self.expect(&TokenKind::KwFn, "'fn'");
        let name = self.expect_ident();
        let params = self.parse_params();
        let ret_ty = if self.eat(&TokenKind::Arrow) {
            self.skip_blank_newlines();
            Some(self.parse_type())
        } else {
            None
        };
        self.eat_stmt_terminator();
        ExternFn { name, params, ret_ty }
    }
}
