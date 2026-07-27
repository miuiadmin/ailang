//! ailc —— AILang 编译器二进制（§68 line 2734）。
//!
//! 当前仅 `tokens` 子命令：读源码 → tokenize → 打印 token 流（smoke 闭环）。
//! 后续阶段（parser/checker/ownership/codegen）依 §68 依赖图逐 crate 落地。
//!
//! 诊断纪律（§69.3 line 2782）：绝不在阶段内部 panic / eprintln! 业务错误——
//! 词法错误以 [`ail_lexer::TokenKind::Error`] token 承载，此处仅汇总计数。

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("tokens") => cmd_tokens(&args[2..]),
        Some(cmd) => {
            eprintln!("ailc: unknown command '{cmd}'");
            eprintln!("usage: ailc tokens <file.ail>");
            ExitCode::from(2)
        }
        None => {
            eprintln!("ailc: AILang compiler (Phase 1 foundation)");
            eprintln!("usage: ailc tokens <file.ail>");
            ExitCode::from(2)
        }
    }
}

fn cmd_tokens(args: &[String]) -> ExitCode {
    let path = match args.first() {
        Some(p) => PathBuf::from(p),
        None => {
            eprintln!("usage: ailc tokens <file.ail>");
            return ExitCode::from(2);
        }
    };
    let src = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ailc: cannot read {}: {e}", path.display());
            return ExitCode::from(1);
        }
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
