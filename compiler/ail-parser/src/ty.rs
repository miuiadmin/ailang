//! 类型 / 泛型 / where / bound / 字面量解析（§27 line 1506-1509 / 1478）。

use crate::Parser;
use ail_ast::{Bound, GenericParam, Literal, TypeArg, TypeRef, WhereClause};
use ail_lexer::TokenKind;

impl<'a> Parser<'a> {
    /// `ident ("<" type_arg ("," type_arg)* ">")?`（§27 line 1506）。
    pub(crate) fn parse_type(&mut self) -> TypeRef {
        let start = self.span_here();
        let name = self.expect_ident();
        let mut args = Vec::new();
        if self.at(&TokenKind::Lt) {
            self.bump(); // <
            self.skip_newlines();
            args.push(self.parse_type_arg());
            self.skip_newlines();
            while self.eat(&TokenKind::Comma) {
                self.skip_newlines();
                args.push(self.parse_type_arg());
                self.skip_newlines();
            }
            self.expect(&TokenKind::Gt, "'>' to close type arguments");
        }
        TypeRef {
            span: self.span_from(start),
            name,
            args,
        }
    }

    /// type_arg = type | literal（§27 line 1507）。
    pub(crate) fn parse_type_arg(&mut self) -> TypeArg {
        let is_lit = matches!(
            self.peek().kind,
            TokenKind::IntLit(_)
                | TokenKind::FloatLit(_)
                | TokenKind::StrLit(_)
                | TokenKind::BoolLit(_)
        );
        if is_lit {
            TypeArg::Lit(self.parse_literal().expect("literal checked"))
        } else {
            TypeArg::Type(self.parse_type())
        }
    }

    /// `"<" generic_param ("," generic_param)* ">"`（§27 line 1508）。
    pub(crate) fn parse_generics(&mut self) -> Vec<GenericParam> {
        let mut out = Vec::new();
        if self.at(&TokenKind::Lt) {
            self.bump();
            self.skip_newlines();
            out.push(self.parse_generic_param());
            self.skip_newlines();
            while self.eat(&TokenKind::Comma) {
                self.skip_newlines();
                out.push(self.parse_generic_param());
                self.skip_newlines();
            }
            self.expect(&TokenKind::Gt, "'>' to close generic parameters");
        }
        out
    }

    /// generic_param = ident | "const" ident ":" type（§27 line 1509 / §86 #3）。
    pub(crate) fn parse_generic_param(&mut self) -> GenericParam {
        if self.eat(&TokenKind::KwConst) {
            let start = self.prev_span();
            let name = self.expect_ident();
            self.expect(&TokenKind::Colon, "':' after const param name");
            let ty = self.parse_type();
            GenericParam::Const {
                span: self.span_from(start),
                name,
                ty,
            }
        } else {
            GenericParam::Type(self.expect_ident())
        }
    }

    /// `where "{" bound ("," bound)* "}"`——context keyword（§9，非关键字）。
    /// 也允许无花括号的单 bound 形式。bound = `ident "<" type ">"`（§27 line 1478）。
    pub(crate) fn parse_where_clause(&mut self) -> Option<WhereClause> {
        if !self.at_ident("where") {
            return None;
        }
        let start = self.span_here();
        self.bump(); // where
        self.skip_blank_newlines();
        let mut bounds = Vec::new();
        if self.eat(&TokenKind::LBrace) {
            self.skip_blank_newlines();
            if !self.at(&TokenKind::RBrace) {
                bounds.push(self.parse_bound());
                self.skip_blank_newlines();
                while self.eat(&TokenKind::Comma) {
                    self.skip_blank_newlines();
                    bounds.push(self.parse_bound());
                    self.skip_blank_newlines();
                }
            }
            self.expect(&TokenKind::RBrace, "'}' to close where clause");
        } else {
            bounds.push(self.parse_bound());
        }
        Some(WhereClause {
            span: self.span_from(start),
            bounds,
        })
    }

    /// `ident "<" type ">"`（trait bound，§27 line 1478）。
    pub(crate) fn parse_bound(&mut self) -> Bound {
        let start = self.span_here();
        let trait_name = self.expect_ident();
        let type_arg = if self.eat(&TokenKind::Lt) {
            self.skip_newlines();
            let t = self.parse_type();
            self.skip_newlines();
            self.expect(&TokenKind::Gt, "'>' to close bound type argument");
            t
        } else {
            // marker trait 无显式类型实参——合成占位 TypeRef（语义分析阶段不会误用）。
            TypeRef {
                span: self.span_here(),
                name: ail_ast::Ident {
                    span: self.span_here(),
                    name: String::new(),
                },
                args: vec![],
            }
        };
        Bound {
            span: self.span_from(start),
            trait_name,
            type_arg,
        }
    }

    /// 解析字面量（Int/Float/Str/Bool），不推进若非字面量。
    pub(crate) fn parse_literal(&mut self) -> Option<Literal> {
        let lit = match self.peek().kind {
            TokenKind::IntLit(n) => Some(Literal::Int(n)),
            TokenKind::FloatLit(f) => Some(Literal::Float(f)),
            TokenKind::StrLit(ref s) => Some(Literal::Str(s.clone())),
            TokenKind::BoolLit(b) => Some(Literal::Bool(b)),
            _ => None,
        };
        if lit.is_some() {
            self.bump();
        }
        lit
    }
}
