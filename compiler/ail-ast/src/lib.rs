//! ail-ast —— AILang 编译器公共地基（AILANG.md §69）。
//!
//! 提供 [`Span`]（§69.1）、[`Symbol`] 字符串驻留（§69.2）、[`Diagnostic`]（§69.3）。
//! 所有编译阶段输出 `Vec<Diagnostic>`；**绝不在阶段内部 panic / eprintln!**（§69.3 line 2782）——
//! 一切走 Diagnostic，由 `ailc` 去重、排序、彩色打印。
//!
//! 注：本 crate 当前依**冻结 §69.3** 的 3 级 severity。RFC 0008（Accepted 2026-07-28）把
//! Diagnostic 扩为 5 级 + DiagnosticCode + related + suggestion（机器可应用补丁）；
//! ail-checker 落地时升级到 RFC 0008 协议（不破坏冻结 v0.2.1，Implemented 阶段合并生效）。

use std::collections::HashMap;

mod ast;
pub use ast::*;

// ─── §69.1 Span ──────────────────────────────────────────────
/// 源码区间。`start`/`end` 为字节偏移；`line`/`col` 为 1-based。
/// 每个 AST/HIR 节点带 span；`ailc` 持源码 + 行表把 span 渲染为 `main.ail:12:5`（§69.1 line 2764）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub line: u32,
    pub col: u32,
}

impl Span {
    pub const fn new(start: u32, end: u32, line: u32, col: u32) -> Self {
        Span {
            start,
            end,
            line,
            col,
        }
    }
    /// 占位 span（0,0,0,0）——仅用于 AST 构造期无定位信息处。
    pub const fn dummy() -> Self {
        Span {
            start: 0,
            end: 0,
            line: 0,
            col: 0,
        }
    }
}

// ─── §69.2 Symbol（字符串驻留）──────────────────────────────
/// 进 interner 后的句柄；同名串只存一份，比较退化为 u32 比较（§69.2 line 2768）。
///
/// AST/HIR 要序列化进 `.ailmeta`，用 Symbol 比到处 `String` 省内存、省比较。
/// （lexer 当前暂用 owned `String`；AST/HIR 阶段统一迁移到 Symbol。）
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Symbol(pub u32);

impl Symbol {
    pub const fn raw(u: u32) -> Self {
        Symbol(u)
    }
}

/// 基础字符串驻留器（HashMap + Vec）。
/// 后续可换更快的 interner（如 `lasso`/`ustr`），不改变 Symbol 句柄语义。
pub struct Interner {
    map: HashMap<Box<str>, u32>,
    vec: Vec<Box<str>>,
}

impl Interner {
    pub fn new() -> Self {
        Interner {
            map: HashMap::new(),
            vec: Vec::new(),
        }
    }
    pub fn intern(&mut self, s: &str) -> Symbol {
        if let Some(&id) = self.map.get(s) {
            return Symbol(id);
        }
        let id = self.vec.len() as u32;
        let boxed: Box<str> = s.into();
        self.map.insert(boxed.clone(), id);
        self.vec.push(boxed);
        Symbol(id)
    }
    pub fn resolve(&self, sym: Symbol) -> &str {
        self.vec
            .get(sym.0 as usize)
            .map(|s| s.as_ref())
            .unwrap_or("")
    }
}

impl Default for Interner {
    fn default() -> Self {
        Self::new()
    }
}

// ─── §69.3 Diagnostic ────────────────────────────────────────
/// 诊断严重度（冻结 §69.3 line 2775：Error | Warning | Note）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Severity {
    Error,
    Warning,
    Note,
}

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: Option<&'static str>,
    pub message: String,
    pub span: Span,
    pub notes: Vec<(String, Option<Span>)>,
}

impl Diagnostic {
    pub fn new(severity: Severity, message: impl Into<String>, span: Span) -> Self {
        Diagnostic {
            severity,
            code: None,
            message: message.into(),
            span,
            notes: Vec::new(),
        }
    }
    pub fn error(message: impl Into<String>, span: Span) -> Self {
        Self::new(Severity::Error, message, span)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn span_dummy_is_zero() {
        let s = Span::dummy();
        assert_eq!((s.start, s.end, s.line, s.col), (0, 0, 0, 0));
    }

    #[test]
    fn interner_dedupes() {
        let mut i = Interner::new();
        let a = i.intern("hello");
        let b = i.intern("world");
        let c = i.intern("hello");
        assert_eq!(a, c);
        assert_ne!(a, b);
        assert_eq!(i.resolve(a), "hello");
        assert_eq!(i.resolve(b), "world");
    }
}
