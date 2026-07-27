//! 黄金测试：源码 → token 流（§68 line 2739 tests/golden/*.ail）。
//!
//! fixtures 位于 repo 根 `tests/golden/lexer/*.ail`（§68 line 2738）；
//! 本集成测试从 `CARGO_MANIFEST_DIR`（= compiler/ail-lexer）回溯定位。

use ail_lexer::{tokenize, TokenKind};

fn fixture(name: &str) -> String {
    let mut p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("../../tests/golden/lexer");
    p.push(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

#[test]
fn hello_world_checkpoint() {
    // §81 Phase 1 checkpoint 源码（黄金）
    let toks = tokenize(&fixture("hello.ail"));
    use TokenKind::*;
    assert!(toks.iter().any(|t| matches!(&t.kind, KwPackage)));
    assert!(toks.iter().any(|t| matches!(&t.kind, KwFn)));
    assert!(toks
        .iter()
        .any(|t| matches!(&t.kind, StrLit(s) if s == "hello")));
    assert!(toks.iter().all(|t| !matches!(&t.kind, Error)));
}

#[test]
fn keywords_sample_lexed() {
    let toks = tokenize(&fixture("keywords.ail"));
    use TokenKind::*;
    for kw in [
        KwStruct,
        KwEnum,
        KwInterface,
        KwTrait,
        KwImplements,
        KwAsync,
        KwAwait,
        KwSpawn,
        KwChannel,
        KwEffects,
        KwPure,
        KwRequires,
        KwEnsures,
        KwMove,
        KwBorrow,
        KwBorrowMut,
        KwCopy,
    ] {
        assert!(toks.iter().any(|t| t.kind == kw), "missing keyword {kw:?}");
    }
    assert!(toks.iter().all(|t| !matches!(t.kind, Error)));
}

#[test]
fn literals_lexed() {
    let toks = tokenize(&fixture("literals.ail"));
    use TokenKind::*;
    assert!(toks.iter().any(|t| matches!(t.kind, IntLit(_))));
    assert!(toks.iter().any(|t| matches!(t.kind, FloatLit(_))));
    assert!(toks.iter().any(|t| matches!(t.kind, StrLit(_))));
    assert!(toks.iter().any(|t| matches!(t.kind, BoolLit(true))));
    assert!(toks.iter().any(|t| matches!(t.kind, BoolLit(false))));
    assert!(toks.iter().all(|t| !matches!(t.kind, Error)));
}

#[test]
fn nested_block_comment_swallowed() {
    let toks = tokenize(&fixture("comments.ail"));
    use TokenKind::*;
    assert!(toks.iter().any(|t| matches!(&t.kind, DocComment(_))));
    assert!(toks
        .iter()
        .any(|t| matches!(&t.kind, Ident(s) if s == "after_comment")));
    assert!(!toks
        .iter()
        .any(|t| matches!(&t.kind, Ident(s) if s == "inner_word")));
    assert!(!toks
        .iter()
        .any(|t| matches!(&t.kind, Ident(s) if s == "still_outer")));
    assert!(toks.iter().all(|t| !matches!(&t.kind, Error)));
}

#[test]
fn bad_char_recovers() {
    let toks = tokenize(&fixture("bad_char.ail"));
    let n_err = toks
        .iter()
        .filter(|t| matches!(&t.kind, TokenKind::Error))
        .count();
    assert!(n_err >= 1, "expected >=1 Error token for bad char");
    // 恢复：错误后的合法 token 仍被产出
    assert!(toks
        .iter()
        .any(|t| matches!(&t.kind, TokenKind::Ident(s) if s == "after")));
}
