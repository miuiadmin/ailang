//! ailc —— AILang 编译器二进制（§68 line 2734）。
//!
//! 当前子命令：
//! - `tokens`：读源码 → tokenize → 打印 token 流（smoke 闭环）。
//! - `parse`：读源码 → tokenize → parse → 打印诊断（若有）否则打印 raw AST（§71）。
//!
//! 后续阶段（checker/ownership/codegen）依 §68 依赖图逐 crate 落地。
//!
//! 诊断纪律（§69.3 line 2782）：绝不在阶段内部 panic / eprintln! 业务错误——
//! 词法错误以 [`ail_lexer::TokenKind::Error`] token 承载；语法错误以 [`ail_ast::Diagnostic`] 承载。

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("tokens") => cmd_tokens(&args[2..]),
        Some("parse") => cmd_parse(&args[2..]),
        Some(cmd) => {
            eprintln!("ailc: unknown command '{cmd}'");
            eprintln!("usage: ailc {{tokens|parse}} <file.ail>");
            ExitCode::from(2)
        }
        None => {
            eprintln!("ailc: AILang compiler (Phase 1: lexer + parser)");
            eprintln!("usage: ailc {{tokens|parse}} <file.ail>");
            ExitCode::from(2)
        }
    }
}

fn read_source(args: &[String]) -> Result<(PathBuf, String), ExitCode> {
    let path = match args.first() {
        Some(p) => PathBuf::from(p),
        None => {
            eprintln!("usage: ailc {{tokens|parse}} <file.ail>");
            return Err(ExitCode::from(2));
        }
    };
    match std::fs::read_to_string(&path) {
        Ok(s) => Ok((path, s)),
        Err(e) => {
            eprintln!("ailc: cannot read {}: {e}", path.display());
            Err(ExitCode::from(1))
        }
    }
}

fn cmd_tokens(args: &[String]) -> ExitCode {
    let (path, src) = match read_source(args) {
        Ok(v) => v,
        Err(code) => return code,
    };
    let tokens = ail_lexer::tokenize(&src);
    let n_err = tokens
        .iter()
        .filter(|t| matches!(t.kind, ail_lexer::TokenKind::Error))
        .count();
    for t in &tokens {
        println!(
            "{}:{}:{}  {:?}",
            path.display(),
            t.span.line,
            t.span.col,
            t.kind,
        );
    }
    if n_err > 0 {
        eprintln!("ailc: {n_err} lexical error(s)");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

/// `ailc parse <file.ail>`：tokenize → parse；诊断非空则逐条打印并 exit 1，否则 Debug 打印 AST。
fn cmd_parse(args: &[String]) -> ExitCode {
    let (path, src) = match read_source(args) {
        Ok(v) => v,
        Err(code) => return code,
    };
    let tokens = ail_lexer::tokenize(&src);
    let (module, diags) = ail_parser::parse(&tokens);
    if !diags.is_empty() {
        for d in &diags {
            println!(
                "{}:{}:{}  {:?}: {}",
                path.display(), d.span.line, d.span.col, d.severity, d.message,
            );
        }
        eprintln!("ailc: {} syntax diagnostic(s)", diags.len());
        return ExitCode::from(1);
    }
    println!("{module:#?}");
    ExitCode::SUCCESS
}
