//! ail-parser —— Token 流 → raw AST（AILANG.md §71）。
//!
//! 手写递归下降 + Pratt 表达式解析（§71 line 2841）。只做语法，不做语义。
//! 要点（§71）：
//! - **可选分号的换行规则**（§71 line 2842，v0.2 最易错点）：换行默认结束语句；
//!   行尾是二元运算符 / 逗号 / 未闭合 `()[]{}` / `->` / `=` / `+=` / `-=` / `.` / `!` 时续行；
//!   `;` 显式结束。
//! - **doc 注释附着**（§71 line 2843）：解析声明时回看连续 `///`（不被空行打断）拼 [`DocComment`]。
//! - **契约块位置**（§71 line 2844）：fn 签名后、body 前，`effects`/`requires`/`ensures` 块；`pure` 是 fn 前缀。
//! - **错误恢复**（§71 line 2845）：`Error` 节点 + 同步点（`}`/`;`/下一顶层声明），一次编译多错。
//! - **保留所有 span**（§71 line 2846）。
//!
//! 诊断纪律（§69.3 line 2782）：绝不在 parser 内 panic——一切错误走 [`Diagnostic`]。

use ail_ast::{Diagnostic, Module};
use ail_lexer::Token;

mod expr;
mod item;
mod parser;
mod stmt;
mod ty;

pub use parser::Parser;

/// Token 流 → `(Module, Vec<Diagnostic>)`（§71）。绝不 panic；语法错走 Diagnostic。
pub fn parse(tokens: &[Token]) -> (Module, Vec<Diagnostic>) {
    let mut p = Parser::new(tokens);
    let module = p.parse_module();
    (module, p.into_diags())
}
