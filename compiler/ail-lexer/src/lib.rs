//! ail-lexer —— AILang 源码字节流 → Token 流（AILANG.md §70）。
//!
//! `logos` 声明式 tokenizer。不做语义判断。要点（§70）：
//! - 大括号语法、**非缩进敏感**（v0.2 锁定，§70 line 2793）。
//! - **可选分号（Go 风格）**：换行保留为 [`TokenKind::Newline`] token，供 parser 判断语句边界
//!   （§70 陷阱 line 2829）；水平空白被跳过。
//! - **doc 注释是一等公民**：`///` 不丢弃，作为 [`TokenKind::DocComment`] 保留（§70 line 2794）。
//! - **嵌套块注释**：`/* /* */ */` 深度计数器（§70 陷阱 line 2830），整体跳过。
//! - **错误恢复**：非法字符 → [`TokenKind::Error`] token，继续推进（§70 line 2797）。
//!
//! 非 §70 范围（显式声明）：
//! - `::`（turbofish `::<T>`，RFC 0006）与 `=>`（match 臂）**不在 §70 TokenKind**；
//!   lexer 按 §70 产出 `Colon Colon` / `Eq Gt`，由 parser 组合（不擅改冻结枚举）。
//! - 字符串/数字字面量的 unescape 与进制扩展是 parser/字面量阶段职责，本 lexer 仅切词。
//!
//! **§70 实现期补全（gap 填补）**：§70 TokenKind 枚举（line 2818-2820）漏列 `||`/`&&`/`+=`/`-=`，
//! 但 §11 优先级表（line 410-412）与 §27 文法（line 1521-1524）权威地使用它们（Pratt level 0/1/2）。
//! 本 lexer 依文法权威补全 [`TokenKind::OrOr`]/[`TokenKind::AndAnd`]/[`TokenKind::PlusEq`]/
//! [`TokenKind::MinusEq`]——同 ail-ast「RFC 0008 severity 升级在 Implemented 阶段合并」先例；
//! 若需冻结 spec 对齐另起 RFC（不擅改冻结 §70 文本）。

use ail_ast::Span;
use logos::{Filter, Lexer, Logos};

/// Token 种类（§70 line 2801）。
///
/// **关键字 = 权威 56 个**（§9；v0.2.1 收敛）。
/// `where` / `constraint` / `on` / `reply` / `detached` / `default` / `timeout` / `reduce`
/// 为 **context keyword**（§9 line 393），**不是**关键字 → 词法层一律作 [`TokenKind::Ident`]，
/// parser 按位置识别（这点对 RFC 0006 / RFC 0010 的「零新关键字」边界至关重要）。
#[derive(Logos, Clone, Debug, PartialEq)]
pub enum TokenKind {
    // ─── 字面量 ───（§70 line 2802）
    #[regex(r"[0-9][0-9_]*", |lex| parse_int(lex.slice()))]
    IntLit(i64),
    #[regex(r"[0-9][0-9_]*\.[0-9][0-9_]*([eE][+-]?[0-9][0-9_]*)?", |lex| parse_float(lex.slice()))]
    FloatLit(f64),
    #[regex(r#""(\\.|[^"\\\n])*""#, |lex| strip_quotes(lex.slice()))]
    StrLit(String),
    #[token("true", |_| true)]
    #[token("false", |_| false)]
    BoolLit(bool),

    // ─── doc 注释（///，§70 line 2794；parser 附着到下一个声明）───
    // logos 0.16 禁止裸 .* /[^\n]* —— allow_greedy 显式确认（doc 注释确需吃到行尾）。
    #[regex(r"///[^\n]*", |lex| lex.slice()[3..].to_string(), allow_greedy = true)]
    DocComment(String),

    // ─── 跳过：水平空白（保留 \n）、行注释 ───
    #[regex(r"[ \t\r\f]+", logos::skip)]
    HorizontalWhitespace,
    #[regex(r"//[^\n]*", logos::skip, allow_greedy = true)]
    LineComment,
    // 嵌套块注释（深度计数，§70 陷阱 line 2830）—— callback 消费到平衡并跳过。
    #[regex(r"/\*", block_comment)]
    BlockComment,

    // ─── 56 关键字（§70 line 2805–2816）───
    // 须声明在 Ident 之前：logos 最长匹配 + 平局按声明序，故 "fn"(2)==ident(2) 取先声明的 KwFn。
    #[token("package")]
    KwPackage,
    #[token("import")]
    KwImport,
    #[token("from")]
    KwFrom,
    #[token("as")]
    KwAs,

    #[token("let")]
    KwLet,
    #[token("var")]
    KwVar,
    #[token("const")]
    KwConst,

    #[token("fn")]
    KwFn,
    #[token("return")]
    KwReturn,
    #[token("async")]
    KwAsync,
    #[token("await")]
    KwAwait,
    #[token("self")]
    KwSelf,

    #[token("type")]
    KwType,
    #[token("struct")]
    KwStruct,
    #[token("enum")]
    KwEnum,
    #[token("interface")]
    KwInterface,
    #[token("trait")]
    KwTrait,
    #[token("implements")]
    KwImplements,

    #[token("if")]
    KwIf,
    #[token("else")]
    KwElse,
    #[token("match")]
    KwMatch,
    #[token("for")]
    KwFor,
    #[token("while")]
    KwWhile,
    #[token("loop")]
    KwLoop,
    #[token("break")]
    KwBreak,
    #[token("continue")]
    KwContinue,

    #[token("error")]
    KwError,
    #[token("try")]
    KwTry,
    #[token("catch")]
    KwCatch,
    #[token("throw")]
    KwThrow,

    #[token("task")]
    KwTask,
    #[token("spawn")]
    KwSpawn,
    #[token("channel")]
    KwChannel,
    #[token("select")]
    KwSelect,

    #[token("actor")]
    KwActor,
    #[token("message")]
    KwMessage,
    #[token("parallel")]
    KwParallel,
    #[token("server")]
    KwServer,
    #[token("route")]
    KwRoute,
    #[token("cancel")]
    KwCancel,

    #[token("meaning")]
    KwMeaning,
    #[token("effects")]
    KwEffects,
    #[token("pure")]
    KwPure,
    #[token("requires")]
    KwRequires,
    #[token("ensures")]
    KwEnsures,
    #[token("agent")]
    KwAgent,
    #[token("tool")]
    KwTool,

    #[token("move")]
    KwMove,
    #[token("borrow")]
    KwBorrow,
    #[token("borrow_mut")]
    KwBorrowMut,
    #[token("copy")]
    KwCopy,
    #[token("unsafe")]
    KwUnsafe,
    #[token("extern")]
    KwExtern,

    #[token("public")]
    KwPublic,
    #[token("private")]
    KwPrivate,

    #[token("test")]
    KwTest,

    // ─── 标识符（context keyword 亦归此）───（§70 line 2803）
    #[regex(r"[A-Za-z_][A-Za-z0-9_]*", |lex| lex.slice().to_string())]
    Ident(String),

    // ─── 标点与运算符（§70 line 2818–2822；多字符先于单字符，最长匹配）───
    #[token("->")]
    Arrow,
    #[token(":")]
    Colon,
    #[token(";")]
    Semicolon,
    #[token(",")]
    Comma,
    #[token(".")]
    Dot,

    #[token("==")]
    EqEq,
    #[token("!=")]
    BangEq,
    #[token("<=")]
    Le,
    #[token(">=")]
    Ge,
    #[token("=")]
    Eq,
    #[token("<")]
    Lt,
    #[token(">")]
    Gt,

    // ─── 逻辑运算符（§11 level 1/2；内置短路，不可重载 §11 line 422）───
    // §70 TokenKind 漏列；依 §11 line 411-412 + §27 line 1522-1523 文法权威补全（见模块注释）。
    #[token("||")]
    OrOr,
    #[token("&&")]
    AndAnd,

    // ─── 复合赋值（§11 level 0；语句级，右结合）───
    // §70 TokenKind 漏列；依 §11 line 410 + §27 line 1521 文法权威补全（见模块注释）。
    // 多字符先于单字符声明（logos 最长匹配本已正确，此为惯例清晰）。
    #[token("+=")]
    PlusEq,
    #[token("-=")]
    MinusEq,

    #[token("+")]
    Plus,
    #[token("-")]
    Minus,
    #[token("*")]
    Star,
    #[token("/")]
    Slash,
    #[token("%")]
    Percent,
    #[token("!")]
    Bang,

    #[token("(")]
    LParen,
    #[token(")")]
    RParen,
    #[token("{")]
    LBrace,
    #[token("}")]
    RBrace,
    #[token("[")]
    LBracket,
    #[token("]")]
    RBracket,

    // ─── 换行（可选分号规则，§70 line 2822）───
    #[token("\n")]
    Newline,

    // ─── 文件结束 ───
    Eof,

    // ─── 词法错误（非法字符，错误恢复继续推进，§70 line 2797）───
    // logos 0.16 取消 #[error] 变体（改为 Logos::Error 关联类型，默认 ()）。
    // tokenize() 在 lex.next() 返回 Err 时手动构造此变体——故本变体无 logos 匹配器。
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

// ─── 切词入口 ────────────────────────────────────────────────
/// 源码 → Token 流（含 Newline；末尾追加 Eof；非法字符产 Error token 并继续推进）。
pub fn tokenize(src: &str) -> Vec<Token> {
    let mut lex = TokenKind::lexer(src);
    let line_starts = build_line_starts(src);
    let mut out = Vec::new();
    // logos 0.16：next() 返 Option<Result<TokenKind, Error>>；非法字符 → Err（默认 ()），
    // logos 已推进 1 字节（错误恢复）；映射为 TokenKind::Error。
    while let Some(result) = lex.next() {
        let bytes = lex.span(); // Range<usize>
        let (line, col) = locate(&line_starts, bytes.start);
        let kind = result.unwrap_or(TokenKind::Error);
        out.push(Token {
            kind,
            span: Span::new(bytes.start as u32, bytes.end as u32, line, col),
        });
    }
    let eof = src.len() as u32;
    let (eline, ecol) = locate(&line_starts, src.len());
    out.push(Token {
        kind: TokenKind::Eof,
        span: Span::new(eof, eof, eline, ecol),
    });
    out
}

// ─── line/col 计算（字节偏移 → 1-based 行列）────────────────
fn build_line_starts(src: &str) -> Vec<u32> {
    let mut starts = vec![0u32];
    for (off, b) in src.bytes().enumerate() {
        if b == b'\n' {
            starts.push((off + 1) as u32);
        }
    }
    starts
}

fn locate(line_starts: &[u32], byte_off: usize) -> (u32, u32) {
    let idx = match line_starts.binary_search(&(byte_off as u32)) {
        Ok(i) => i,
        Err(i) => i.saturating_sub(1),
    };
    let line = idx as u32 + 1;
    let col = byte_off as u32 - line_starts[idx] + 1;
    (line, col)
}

// ─── 字面量切析回调 ─────────────────────────────────────────
fn parse_int(s: &str) -> Option<i64> {
    s.replace('_', "").parse().ok()
}
fn parse_float(s: &str) -> Option<f64> {
    s.replace('_', "").parse().ok()
}
/// 去首尾引号；转义序列**暂不处理**（parser/字面量阶段统一 unescape）。
fn strip_quotes(s: &str) -> Option<String> {
    if s.len() >= 2 {
        Some(s[1..s.len() - 1].to_string())
    } else {
        None
    }
}

// ─── 嵌套块注释（深度计数，§70 陷阱 line 2830）─────────────
/// 进入时 logos 已匹配开头的 `/*`。从 remainder 起，深度计数到平衡后消费并跳过。
fn block_comment(lex: &mut Lexer<TokenKind>) -> Filter<TokenKind> {
    let bytes = lex.remainder().as_bytes();
    let mut depth: u32 = 1;
    let mut i: usize = 0;
    while depth > 0 {
        if i + 1 >= bytes.len() {
            // 未闭合：消费剩余（lexer 不 panic；更高层可报 unterminated）
            lex.bump(bytes.len());
            return Filter::Skip;
        }
        match (bytes[i], bytes.get(i + 1)) {
            (b'/', Some(&b'*')) => {
                depth += 1;
                i += 2;
            }
            (b'*', Some(&b'/')) => {
                depth -= 1;
                i += 2;
            }
            _ => i += 1,
        }
    }
    lex.bump(i);
    Filter::Skip
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<TokenKind> {
        tokenize(src).into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn hello_world_checkpoint() {
        // §81 Phase 1 checkpoint 源码（语法层第一步）
        let src = "package main\nfn main() { print(\"hello\") }\n";
        let ks = kinds(src);
        use TokenKind::*;
        assert!(ks.contains(&KwPackage));
        assert!(ks.contains(&KwFn));
        assert!(ks.contains(&LBrace));
        assert!(ks.contains(&RBrace));
        assert!(ks.contains(&StrLit("hello".into())));
        assert!(ks.contains(&Eof));
    }

    #[test]
    fn keywords_take_priority_over_ident() {
        // logos 最长匹配 + 声明序：关键字先声明 → 平局胜
        let ks = kinds("fn async implements borrow_mut");
        use TokenKind::*;
        assert_eq!(&ks[..4], &[KwFn, KwAsync, KwImplements, KwBorrowMut]);
    }

    #[test]
    fn ident_not_split_by_keyword_prefix() {
        // "function" 不应误判为 KwFn + "ction"
        let ks = kinds("function");
        match &ks[0] {
            TokenKind::Ident(s) => assert_eq!(s, "function"),
            other => panic!("expected Ident, got {:?}", other),
        }
    }

    #[test]
    fn literals() {
        // 注：避开 3.14（clippy correctness lint approx_constant ≈ PI）
        let ks = kinds("42 1_000 2.5 true false \"hi\"");
        use TokenKind::*;
        assert_eq!(ks[0], IntLit(42));
        assert_eq!(ks[1], IntLit(1000));
        assert_eq!(ks[2], FloatLit(2.5));
        assert_eq!(ks[3], BoolLit(true));
        assert_eq!(ks[4], BoolLit(false));
        assert_eq!(ks[5], StrLit("hi".into()));
    }

    #[test]
    fn operators_longest_match_and_absent_tokens() {
        // `::` → Colon Colon；`=>` → Eq Gt（§70 无 ColonColon/FatArrow，由 parser 组合）
        let ks = kinds("-> == <= :: =>");
        use TokenKind::*;
        assert_eq!(ks, vec![Arrow, EqEq, Le, Colon, Colon, Eq, Gt, Eof]);
    }

    #[test]
    fn compound_and_logical_tokens() {
        // §11/§27 文法权威的 4 个 §70 漏列 token（实现期补全，见模块注释）
        let ks = kinds("|| && += -=");
        use TokenKind::*;
        assert_eq!(ks, vec![OrOr, AndAnd, PlusEq, MinusEq, Eof]);
    }

    #[test]
    fn longest_match_compound_assign_vs_single() {
        // logos 最长匹配：+= (2 字符) 胜过 + (1 字符)；-= 胜过 -
        use TokenKind::*;
        assert_eq!(
            kinds("a += 1"),
            vec![Ident("a".into()), PlusEq, IntLit(1), Eof]
        );
        assert_eq!(
            kinds("a -= 1"),
            vec![Ident("a".into()), MinusEq, IntLit(1), Eof]
        );
        // 纯 + / - / = 仍各自单字符 token
        assert_eq!(
            kinds("a + b - c = d"),
            vec![
                Ident("a".into()),
                Plus,
                Ident("b".into()),
                Minus,
                Ident("c".into()),
                Eq,
                Ident("d".into()),
                Eof
            ]
        );
    }

    #[test]
    fn newline_token_retained() {
        // 可选分号：换行保留为 Newline token（§70 line 2822）
        let ks = kinds("a\nb");
        use TokenKind::*;
        assert_eq!(ks, vec![Ident("a".into()), Newline, Ident("b".into()), Eof]);
    }

    #[test]
    fn nested_block_comment_swallowed() {
        // §70 陷阱 line 2830：嵌套块注释整体跳过，内部标识符不泄漏
        let ks = kinds("/* outer /* inner_word */ still_outer */ x");
        use TokenKind::*;
        assert_eq!(ks, vec![Ident("x".into()), Eof]);
        assert!(!ks
            .iter()
            .any(|k| matches!(k, Ident(s) if s == "inner_word")));
        assert!(!ks
            .iter()
            .any(|k| matches!(k, Ident(s) if s == "still_outer")));
    }

    #[test]
    fn line_and_doc_comments() {
        let ks = kinds("// line comment\n/// doc\nfn");
        use TokenKind::*;
        // 行注释 skip；doc 保留（内容 = "///" 之后）；换行保留
        assert_eq!(
            ks,
            vec![Newline, DocComment(" doc".into()), Newline, KwFn, Eof]
        );
    }

    #[test]
    fn error_recovery_continues() {
        // 非法字符 → Error token，继续推进（§70 line 2997）
        let ks = kinds("a @ b");
        use TokenKind::*;
        assert_eq!(ks[0], Ident("a".into()));
        assert_eq!(ks[1], Error);
        assert_eq!(ks[2], Ident("b".into()));
    }

    #[test]
    fn span_linecol() {
        let toks = tokenize("ab\ncd");
        // token 0: 'ab' @ line1 col1 ; token 2: 'cd' @ line2 col1
        assert_eq!((toks[0].span.line, toks[0].span.col), (1, 1));
        assert_eq!((toks[2].span.line, toks[2].span.col), (2, 1));
        assert_eq!(toks[0].span.start, 0);
        assert_eq!(toks[0].span.end, 2);
    }
}
