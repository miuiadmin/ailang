//! ail-parser golden 测试（Phase 1 parser A）。
//!
//! 对 §27 子集源码断言：合法源 → 0 诊断（且 AST 结构正确）；错误源 → ≥1 诊断但**绝不 panic**
//! （§69.3 line 2782：一切语法错走 Diagnostic + 错误恢复）。
//! 覆盖：checkpoint（§81）/ fn 完整 / stmt 核心 / expr Pratt 全集 / type 泛型+where / 错误恢复。
//! 复杂控制流（match/select/try_catch/spawn/cancel/for/parallel）留待轮 C。

use ail_ast::{ArmBody, ItemKind, PatternKind, SelectEntry, SpawnKind, StmtKind};
use ail_lexer::tokenize;
use ail_parser::parse;

fn diags(src: &str) -> Vec<ail_ast::Diagnostic> {
    let tokens = tokenize(src);
    let (_module, diags) = parse(&tokens);
    diags
}

/// 合法源须 0 诊断。
fn assert_clean(name: &str, src: &str) {
    let d = diags(src);
    assert!(d.is_empty(), "[{name}] expected 0 diagnostics, got {}: {d:?}", d.len());
}

/// 错误源须 ≥1 诊断但**不 panic**（错误恢复）。
fn assert_recover(name: &str, src: &str) {
    let d = diags(src);
    assert!(!d.is_empty(), "[{name}] expected ≥1 diagnostic for malformed source");
}

#[test]
fn checkpoint_phase1() {
    // §81 checkpoint：合法 Module、0 诊断。
    let src = "package main\nfn main() { print(\"hello\") }\n";
    let tokens = tokenize(src);
    let (module, d) = parse(&tokens);
    assert!(d.is_empty(), "checkpoint must be clean: {d:?}");
    assert_eq!(module.package.0.len(), 1);
    assert_eq!(module.package.0[0].name, "main");
    assert_eq!(module.items.len(), 1, "one item (fn main)");
    assert!(matches!(module.items[0].kind, ItemKind::Fn(_)));
}

#[test]
fn fn_full() {
    // pure/async + 泛型 + 参数 mode + ret + where + requires/ensures/effects + body。
    let src = "package app\n\
pure async fn fetch<T>(x: borrow T, y: move List<int>) -> Option<T>\n\
    requires { x > 0 }\n\
    ensures { result == x }\n\
    effects { network.read }\n\
{\n    return x\n}\n";
    assert_clean("fn_full", src);
}

#[test]
fn fn_receiver() {
    // 接收者形 `[mode] self`（§27 line 1484）：borrow_mut self + 普通形参 `n: int`。
    let src = "package app\nfn step(borrow_mut self, n: int) -> int {\n    return n\n}\n";
    assert_clean("fn_receiver_self_mut", src);
}

#[test]
fn stmt_core() {
    // let/var/return/throw/if-else/while/loop/unsafe/assign(=,+=,-=)。
    let src = "package main\nfn f() {\n\
    let a = 1\n\
    var b = 2\n\
    b += 3\n\
    b -= 1\n\
    if a > 0 { return a } else { return b }\n\
    while a < 10 { a = a + 1 }\n\
    loop { break_marker }\n\
    unsafe { return a }\n\
    throw a\n}\n";
    // loop 内 break_marker 是 ident-expr（轮 C 才支持 break；此处作 expr 占位，应仍 0 诊断）
    assert_clean("stmt_core", src);
}

#[test]
fn expr_pratt() {
    // 全优先级 + turbofish + struct_init + list/map + send + await/try/cast + compound-assign。
    let src = "package main\nfn f() {\n\
    let a = b || c && d == e + f * g\n\
    let p = -!x as int32\n\
    let q = h ! Msg\n\
    let r = await foo::<int>(1, 2)\n\
    let s = try g()\n\
    let t = Point { x: 1, y: 2 }\n\
    let m = [1, 2, 3]\n\
    let mp = [\"a\": 1, \"b\": 2]\n\
    let idx = m[0]\n\
    let fld = t.x\n}\n";
    assert_clean("expr_pratt", src);
}

#[test]
fn type_generic_where() {
    // 泛型（含 const 形参）+ 类型实参（类型 + 字面量）+ where 多 bound。
    let src = "package main\n\
fn g<T, const N: int>(x: Array<int, 3>) -> Result<T, E>\n\
    where { Ord<T>, Eq<T> }\n\
{\n    return x\n}\n";
    assert_clean("type_generic_where", src);
}

#[test]
fn decl_items() {
    // 全声明类 item：struct(+layout+implements)/enum/interface/trait/error/type/meaning/constraint。
    // §27 line 1486：`struct := layout? "struct" ident ...`——layout(C) 是 struct **前缀**属性。
    let src = "package app\n\
layout(C) struct Point implements Drawable, Eq<Point> { x: int, y: int }\n\
enum Color { Red, Green, Blue }\n\
error E { NotFound, Io(int) }\n\
interface Shape<T> { fn area(self) -> float }\n\
trait Show<T> { fn show(self) -> string }\n\
type Id = int\n\
meaning Point: \"a 2D point\"\n\
constraint Positive: { self > 0 }\n";
    assert_clean("decl_items", src);
}

#[test]
fn ast_structure_if_else() {
    // 验证 if-else-if 链结构与 Pratt 嵌套（不仅 0 诊断，且 AST 形状正确）。
    let src = "package main\nfn f() {\n    if a { return 1 } else if b { return 2 } else { return 3 }\n}\n";
    let tokens = tokenize(src);
    let (module, d) = parse(&tokens);
    assert!(d.is_empty());
    let fn_item = match &module.items[0].kind {
        ItemKind::Fn(f) => f,
        _ => panic!("expected fn"),
    };
    let body = fn_item.body.as_ref().expect("body");
    assert_eq!(body.stmts.len(), 1);
    assert!(matches!(body.stmts[0].kind, StmtKind::If(_)));
}

#[test]
fn cond_block_vs_struct_init() {
    // §16：`if cond {` / `while cond {` 的 `{` 是 then/循环体块，不得被误判为 struct 字面量
    // （回归：if 链曾因 struct-init 探测吞块而产 10 条诊断）。
    assert_clean(
        "if_cond_block",
        "package main\nfn f() {\n    if a { return 1 }\n    while a < b { a += 1 }\n}\n",
    );
    // 括号内 struct 字面量仍合法（同 Rust `no_struct_expr` 在 paren 内解除）。
    assert_clean(
        "if_cond_paren_struct_lit",
        "package main\nfn f() {\n    if (P { x: 1 }) == p { return 1 }\n}\n",
    );
}

#[test]
fn layout_prefix_ast() {
    // §27 line 1486：`struct := layout? "struct" ident ...`——layout(C) 在 struct 之前；
    // AST 的 layout 字段承载 repr 名（回归：曾按 struct 之后解析，错位后成员循环死循环）。
    let src = "package p\nlayout(C) struct Packet { seq: int }\n";
    let tokens = tokenize(src);
    let (module, d) = parse(&tokens);
    assert!(d.is_empty(), "layout prefix must be clean: {d:?}");
    let ItemKind::Struct(s) = &module.items[0].kind else {
        panic!("expected struct item");
    };
    assert_eq!(s.layout.as_ref().map(|i| i.name.as_str()), Some("C"));
    assert_eq!(s.name.name, "Packet");
    assert_eq!(s.members.len(), 1);
}

#[test]
fn for_in_statement() {
    // §16 line 681：`for user in users { print(user) }`——`in` 按位置识别（非 56 关键字）。
    let src = "package main\nfn f() {\n    for user in users { print(user) }\n}\n";
    let tokens = tokenize(src);
    let (module, d) = parse(&tokens);
    assert!(d.is_empty(), "for loop must be clean: {d:?}");
    let ItemKind::Fn(f) = &module.items[0].kind else {
        panic!("expected fn");
    };
    let body = f.body.as_ref().expect("body");
    assert_eq!(body.stmts.len(), 1);
    let StmtKind::For(for_stmt) = &body.stmts[0].kind else {
        panic!("expected for stmt");
    };
    assert_eq!(for_stmt.binding.name, "user");
    assert!(matches!(for_stmt.iter.kind, ail_ast::ExprKind::Ident(_)));
    assert_eq!(for_stmt.body.stmts.len(), 1);
}

#[test]
fn for_missing_in_recovers() {
    // 缺 `in` → ≥1 诊断但绝不 panic；迭代式照常解析并继续。
    assert_recover("for_missing_in", "package main\nfn f() {\n    for user users { }\n}\n");
    // 缺绑定名 → expect_ident 发诊断后仍可恢复。
    assert_recover("for_missing_binding", "package main\nfn f() {\n    for in users { }\n}\n");
}

#[test]
fn match_arms_block_and_inline() {
    // §16：无 payload arm（块体）+ 带 payload arm（`{ 绑定 -> stmt+ }`）双形。
    // 回归点：scrutinee 后的 `{` 是 arm 表，不得被吞成 struct 字面量。
    let src = "package main\nfn f() {\n    match status {\n        Active: { run() }\n        Disabled: { u -> print(u) }\n    }\n}\n";
    let tokens = tokenize(src);
    let (module, d) = parse(&tokens);
    assert!(d.is_empty(), "match must be clean: {d:?}");
    let ItemKind::Fn(f) = &module.items[0].kind else {
        panic!("expected fn");
    };
    let body = f.body.as_ref().expect("body");
    let StmtKind::Match(m) = &body.stmts[0].kind else {
        panic!("expected match stmt");
    };
    assert_eq!(m.arms.len(), 2);
    // arm 0：块体、路径 Active
    let PatternKind::Path(p0) = &m.arms[0].pat.kind else {
        panic!("expected path pattern");
    };
    assert_eq!(p0.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["Active"]);
    let ArmBody::Block(b0) = &m.arms[0].body else {
        panic!("expected block arm body");
    };
    assert_eq!(b0.stmts.len(), 1);
    // arm 1：内联绑定 u + 1 条语句
    let (binds, stmts) = match &m.arms[1].body {
        ArmBody::Inline { binds, stmts } => (binds, stmts),
        _ => panic!("expected inline arm body"),
    };
    assert_eq!(binds.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["u"]);
    assert_eq!(stmts.len(), 1);
}

#[test]
fn match_multi_bind_path_and_wild() {
    // §16：多 payload 绑定 `l, r ->`、多段路径模式 `Expr.Add`、通配 `_`。
    let src = "package main\nfn f() {\n    match e {\n        Expr.Add: { l, r -> print(l); print(r) }\n        _: { print(\"else\") }\n    }\n}\n";
    let tokens = tokenize(src);
    let (module, d) = parse(&tokens);
    assert!(d.is_empty(), "multi-bind match must be clean: {d:?}");
    let ItemKind::Fn(f) = &module.items[0].kind else {
        panic!("expected fn");
    };
    let StmtKind::Match(m) = &f.body.as_ref().expect("body").stmts[0].kind else {
        panic!("expected match stmt");
    };
    assert_eq!(m.arms.len(), 2);
    let PatternKind::Path(p) = &m.arms[0].pat.kind else {
        panic!("expected path pattern");
    };
    assert_eq!(p.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["Expr", "Add"]);
    match &m.arms[0].body {
        ArmBody::Inline { binds, stmts } => {
            assert_eq!(binds.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["l", "r"]);
            assert_eq!(stmts.len(), 2);
        }
        _ => panic!("expected inline arm body"),
    }
    assert!(matches!(m.arms[1].pat.kind, PatternKind::Wild));
}

#[test]
fn match_error_recovery() {
    // 坏 pattern / 缺 arm body → ≥1 诊断、绝不 panic、不吞后续顶层 item。
    assert_recover("match_bad_pattern", "package main\nfn f() {\n    match x {\n        1: { }\n    }\n}\n");
    assert_recover("match_missing_brace", "package main\nfn f() {\n    match x\n}\n");
}

#[test]
fn try_catch_local_capture() {
    // §27 line 1546 / §89 #1：`try { } catch { arms }` 局部捕获；catch arm 复用 match arm 产生式。
    let src = "package main\nfn f() {\n    try { risky() } catch {\n        Io: { e -> log(e) }\n        _: { print(\"other\") }\n    }\n}\n";
    let tokens = tokenize(src);
    let (module, d) = parse(&tokens);
    assert!(d.is_empty(), "try/catch must be clean: {d:?}");
    let ItemKind::Fn(f) = &module.items[0].kind else {
        panic!("expected fn");
    };
    let StmtKind::TryCatch(tc) = &f.body.as_ref().expect("body").stmts[0].kind else {
        panic!("expected try_catch stmt");
    };
    assert_eq!(tc.body.stmts.len(), 1);
    assert_eq!(tc.catch_arms.len(), 2);
    match &tc.catch_arms[0].body {
        ArmBody::Inline { binds, stmts } => {
            assert_eq!(binds.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["e"]);
            assert_eq!(stmts.len(), 1);
        }
        _ => panic!("expected inline catch arm body"),
    }
    assert!(matches!(tc.catch_arms[1].pat.kind, PatternKind::Wild));
}

#[test]
fn try_unary_not_capture() {
    // §27 line 1517：`try` 后非 `{` → unary 传播算符（expr 语句），不得误进捕获形。
    let src = "package main\nfn f() {\n    let x = try f()\n}\n";
    let tokens = tokenize(src);
    let (module, d) = parse(&tokens);
    assert!(d.is_empty(), "unary try must be clean: {d:?}");
    let ItemKind::Fn(f) = &module.items[0].kind else {
        panic!("expected fn");
    };
    let StmtKind::Let(l) = &f.body.as_ref().expect("body").stmts[0].kind else {
        panic!("expected let stmt");
    };
    assert!(matches!(
        l.init.kind,
        ail_ast::ExprKind::Unary { op: ail_ast::UnaryOp::Try, .. }
    ));
}

#[test]
fn try_catch_error_recovery() {
    // 缺 catch 子句 / catch 后缺 `{` → ≥1 诊断、绝不 panic。
    assert_recover("try_missing_catch", "package main\nfn f() {\n    try { risky() }\n}\n");
    assert_recover("catch_missing_brace", "package main\nfn f() {\n    try { } catch x { }\n}\n");
}

#[test]
fn spawn_and_cancel_statements() {
    // §27 line 1516 / §87 #4/#5：spawn 三形（块/具名 task/actor）+ detached 修饰 + cancel。
    let src = "package main\nfn f() {\n    spawn { work() }\n    spawn detached { work() }\n    spawn download()\n    spawn actor Counter(0)\n    cancel h\n}\n";
    let tokens = tokenize(src);
    let (module, d) = parse(&tokens);
    assert!(d.is_empty(), "spawn/cancel must be clean: {d:?}");
    let ItemKind::Fn(f) = &module.items[0].kind else {
        panic!("expected fn");
    };
    let stmts = &f.body.as_ref().expect("body").stmts;
    assert_eq!(stmts.len(), 5);
    let StmtKind::Spawn(s0) = &stmts[0].kind else { panic!("expected spawn") };
    assert!(!s0.detached);
    assert!(matches!(s0.kind, SpawnKind::Block(_)));
    let StmtKind::Spawn(s1) = &stmts[1].kind else { panic!("expected spawn") };
    assert!(s1.detached);
    assert!(matches!(s1.kind, SpawnKind::Block(_)));
    let StmtKind::Spawn(s2) = &stmts[2].kind else { panic!("expected spawn") };
    assert!(matches!(s2.kind, SpawnKind::Task(_)));
    let StmtKind::Spawn(s3) = &stmts[3].kind else { panic!("expected spawn") };
    assert!(matches!(s3.kind, SpawnKind::Actor(_)));
    assert!(matches!(stmts[4].kind, StmtKind::Cancel(_)));
}

#[test]
fn spawn_in_let_init() {
    // §21.2 line 1076：`let h = spawn download()`——spawn 亦作表达式（ExprKind::Spawn）。
    let src = "package main\nfn f() {\n    let h = spawn download()\n    let h2 = spawn actor Counter(0)\n}\n";
    let tokens = tokenize(src);
    let (module, d) = parse(&tokens);
    assert!(d.is_empty(), "spawn in let init must be clean: {d:?}");
    let ItemKind::Fn(f) = &module.items[0].kind else {
        panic!("expected fn");
    };
    let stmts = &f.body.as_ref().expect("body").stmts;
    let StmtKind::Let(l0) = &stmts[0].kind else { panic!("expected let") };
    let ail_ast::ExprKind::Spawn(s0) = &l0.init.kind else { panic!("expected spawn expr") };
    assert!(matches!(s0.kind, SpawnKind::Task(_)));
    let StmtKind::Let(l1) = &stmts[1].kind else { panic!("expected let") };
    let ail_ast::ExprKind::Spawn(s1) = &l1.init.kind else { panic!("expected spawn expr") };
    assert!(matches!(s1.kind, SpawnKind::Actor(_)));
}

#[test]
fn spawn_cancel_error_recovery() {
    // spawn/cancel 缺操作数 → ≥1 诊断、绝不 panic。
    assert_recover("spawn_bare", "package main\nfn f() {\n    spawn\n}\n");
    assert_recover("cancel_bare", "package main\nfn f() {\n    cancel\n}\n");
}

#[test]
fn select_branches() {
    // §87 #10 / §21.5：receive/send/await 分支 + timeout + default；
    // 分支头按 Call 拆 callee/args，绑定体复用 match arm 约定。
    let src = "package main\nfn f() {\n    select {\n        ch1.receive() { v -> handle1(v) }\n        ch.send(x) { ok -> send_done(ok) }\n        await f() { done() }\n        timeout(d) { give_up() }\n        default { fallback() }\n    }\n}\n";
    let tokens = tokenize(src);
    let (module, d) = parse(&tokens);
    assert!(d.is_empty(), "select must be clean: {d:?}");
    let ItemKind::Fn(f) = &module.items[0].kind else {
        panic!("expected fn");
    };
    let StmtKind::Select(s) = &f.body.as_ref().expect("body").stmts[0].kind else {
        panic!("expected select stmt");
    };
    assert_eq!(s.entries.len(), 5);
    let SelectEntry::Case(c0) = &s.entries[0] else { panic!("case 0") };
    assert!(!c0.is_await);
    assert!(c0.args.is_empty());
    assert!(matches!(
        &c0.callee.kind,
        ail_ast::ExprKind::Member { field, .. } if field.name == "receive"
    ));
    match &c0.body {
        ArmBody::Inline { binds, stmts } => {
            assert_eq!(binds.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["v"]);
            assert_eq!(stmts.len(), 1);
        }
        _ => panic!("expected inline body"),
    }
    let SelectEntry::Case(c1) = &s.entries[1] else { panic!("case 1") };
    assert!(matches!(
        &c1.callee.kind,
        ail_ast::ExprKind::Member { field, .. } if field.name == "send"
    ));
    assert_eq!(c1.args.len(), 1, "send branch keeps its argument");
    let SelectEntry::Case(c2) = &s.entries[2] else { panic!("case 2") };
    assert!(c2.is_await);
    let SelectEntry::Timeout { expr, .. } = &s.entries[3] else { panic!("timeout") };
    assert!(matches!(expr.kind, ail_ast::ExprKind::Ident(_)));
    assert!(matches!(s.entries[4], SelectEntry::Default(_)));
}

#[test]
fn select_error_recovery() {
    // 缺分支体 / 缺 `{` → ≥1 诊断、绝不 panic。
    assert_recover("select_bare", "package main\nfn f() {\n    select\n}\n");
    assert_recover("select_timeout_no_body", "package main\nfn f() {\n    select { timeout(d) }\n}\n");
}

// ─── 错误恢复：绝不 panic，产 Diagnostic ──────────────────────────────

#[test]
fn error_recovery_missing_paren() {
    assert_recover("missing_paren", "package main\nfn bad {\n}\n");
}

#[test]
fn error_recovery_missing_brace() {
    assert_recover("missing_brace", "package main\nfn bad() {\n    let x = 1\n");
}

#[test]
fn error_recovery_truncated_expr() {
    assert_recover("truncated", "package main\nfn f() {\n    let x =\n}\n");
}

#[test]
fn round_c_deferred_emits_diagnostic() {
    // parallel（§87 #9）仍留轮 C：降级为诊断（不 panic、不静默吞）。
    // 注：match/try_catch/spawn/cancel/select 已落地，不再属降级项——`select { }` 现应 0 诊断。
    assert_recover("parallel_round_c", "package main\nfn f() {\n    parallel for x in xs { }\n}\n");
}
