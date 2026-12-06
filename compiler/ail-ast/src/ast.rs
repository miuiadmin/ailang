//! ail-ast raw AST 节点（§72）。覆盖 §27 全文法产生式。
//!
//! 设计要点：
//! - 所有节点带 [`Span`]（§71 line 2846「保留所有 span」）。
//! - 当前用 owned `String`；AST→HIR 降低时统一迁 [`crate::Symbol`]（同 lib.rs 现状注释）。
//! - `Item`/`Stmt`/`Expr`/`Pattern` 采用 `{ span, kind }` 结构——span 统一在外层，枚举只放语义。
//! - **错误恢复**（§71 line 2845）：合成 `Error` 节点（`StmtKind::Error`/`ExprKind::Error`），
//!   parser 跳到同步点继续，一次编译报多个语法错（绝不在 parser 内 panic，§69.3 line 2782）。
//!
//! 本轮（parser A）只构造核心子集节点（module/import/fn/type/block/let/var/return/throw/
//! if/while/expr/assign + Pratt 全集）；声明类与复杂控制流的节点已定义，parser 方法分轮填（B/C）。

use crate::Span;

// ─── 标识符 / 文档 / 可见性 ──────────────────────────────────
#[derive(Clone, Debug, PartialEq)]
pub struct Ident {
    pub span: Span,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DocComment {
    pub span: Span,
    pub content: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Private,
}

// ─── 顶层 Module（§27 line 1464）──────────────────────────────
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub span: Span,
    pub package: ModulePath,
    pub imports: Vec<Import>,
    pub items: Vec<Item>,
}

/// 点分模块路径：`std.http` / `app.utils`（§27 line 1467）。
#[derive(Clone, Debug, PartialEq)]
pub struct ModulePath(pub Vec<Ident>);

#[derive(Clone, Debug, PartialEq)]
pub struct Import {
    pub span: Span,
    pub kind: ImportKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImportKind {
    /// `import a.b as c`（§27 line 1465）。
    Plain {
        path: ModulePath,
        alias: Option<Ident>,
    },
    /// `from a.b import c as d`（§27 line 1466）。
    From {
        path: ModulePath,
        name: Ident,
        alias: Option<Ident>,
    },
}

// ─── Item（§27 line 1469）─────────────────────────────────────
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub span: Span,
    pub doc: Option<DocComment>,
    pub visibility: Option<Visibility>,
    pub kind: ItemKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ItemKind {
    Fn(FnDecl),
    Struct(StructDecl),
    Enum(EnumDecl),
    Interface(InterfaceDecl),
    Trait(TraitDecl),
    Error(ErrorDecl),
    TypeAlias(TypeAliasDecl),
    Meaning(MeaningDecl),
    Constraint(ConstraintDecl),
    Agent(AgentDecl),
    Tool(ToolDecl),
    Actor(ActorDecl),
    Task(TaskDecl),
    Server(ServerDecl),
    Test(TestDecl),
    Extern(ExternDecl),
}

// ─── 泛型 / where / 类型 ─────────────────────────────────────
#[derive(Clone, Debug, PartialEq)]
pub enum GenericParam {
    /// 类型形参 `T`（§27 line 1509）。
    Type(Ident),
    /// const 形参 `const N: int`（§27 line 1509 / §86 #3）。
    Const { span: Span, name: Ident, ty: TypeRef },
}

#[derive(Clone, Debug, PartialEq)]
pub struct WhereClause {
    pub span: Span,
    pub bounds: Vec<Bound>,
}

/// `Ord<T>` / `Eq<T>`（§27 line 1478）。
#[derive(Clone, Debug, PartialEq)]
pub struct Bound {
    pub span: Span,
    pub trait_name: Ident,
    pub type_arg: TypeRef,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TypeRef {
    pub span: Span,
    pub name: Ident,
    pub args: Vec<TypeArg>,
}

/// 使用侧类型实参（类型 或 const 值，§27 line 1507）。
#[derive(Clone, Debug, PartialEq)]
pub enum TypeArg {
    Type(TypeRef),
    Lit(Literal),
}

// ─── 契约（§72 line 2944 / §27 line 1479）─────────────────────
#[derive(Clone, Debug, PartialEq)]
pub enum Contract {
    Effects(Vec<EffectPath>),
    Requires(Vec<Expr>),
    Ensures(Vec<Expr>),
}

/// 点分效果名 `database.write`（§27 line 1539）。
#[derive(Clone, Debug, PartialEq)]
pub struct EffectPath(pub Vec<Ident>);

// ─── Param / ParamMode（§72 line 2949/2951）──────────────────
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub span: Span,
    pub doc: Option<DocComment>,
    pub name: Ident,
    pub ty: Option<TypeRef>,
    pub mode: ParamMode,
    /// 接收者形 `[mode] self`（§27 line 1484）：true 时 name 为 "self"、ty 为 None。
    pub is_self: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamMode {
    Move,
    Borrow,
    BorrowMut,
    Copy,
}

// ─── fn / fn_sig（§27 line 1473/1475 / §72 line 2931）─────────
#[derive(Clone, Debug, PartialEq)]
pub struct FnDecl {
    pub is_pure: bool,
    pub is_async: bool,
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub ret_ty: Option<TypeRef>,
    pub where_clause: Option<WhereClause>,
    pub contracts: Vec<Contract>,
    /// `None` = 仅签名（fn_sig，interface/trait 用）；`Some` = 带 body。
    pub body: Option<Block>,
}

// ─── 字段 / 变体（struct/enum/error 共用）────────────────────
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub span: Span,
    pub doc: Option<DocComment>,
    pub visibility: Option<Visibility>,
    pub name: Ident,
    pub ty: TypeRef,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Variant {
    pub span: Span,
    pub name: Ident,
    /// `Some(T)` 带 payload 类型组；裸变体为 None（§27 line 1538）。
    pub payload: Option<Vec<TypeRef>>,
}

// ─── 声明类 item ─────────────────────────────────────────────
#[derive(Clone, Debug, PartialEq)]
pub struct StructDecl {
    pub layout: Option<Ident>, // layout(C)，§27 line 1485
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub implements: Vec<TypeRef>, // implements A, B（§27 line 1486）
    pub members: Vec<StructMember>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StructMember {
    Field(Field),
    Fn(FnDecl), // 内联方法（§27 line 1486 / §15.5）
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnumDecl {
    pub name: Ident,
    pub variants: Vec<Variant>,
}

/// interface 方法签名（fn_sig，禁泛型 §86 #1）。
#[derive(Clone, Debug, PartialEq)]
pub struct InterfaceDecl {
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub sigs: Vec<FnDecl>,
}

/// trait：fn_sig 或带默认实现的 fn（§27 line 1490 / §86 #6）。
#[derive(Clone, Debug, PartialEq)]
pub struct TraitDecl {
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub members: Vec<StructMember>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ErrorDecl {
    pub name: Ident,
    pub variants: Vec<Variant>,
}

/// `type X = Y`（§27 line 1492 / §92 #1 三态分类在语义分析阶段判定）。
#[derive(Clone, Debug, PartialEq)]
pub struct TypeAliasDecl {
    pub name: Ident,
    pub aliased: TypeRef,
}

/// `meaning X: "..."`（§27 line 1493 / §92 #5）。
#[derive(Clone, Debug, PartialEq)]
pub struct MeaningDecl {
    pub target: Ident,
    pub text: StringLitOrBlock,
}

/// `constraint X: { ... }`（§27 line 1494 / §92 #5，value 绑定 §92 #4）。
#[derive(Clone, Debug, PartialEq)]
pub struct ConstraintDecl {
    pub target: Ident,
    pub exprs: Vec<Expr>,
}

/// 单行串或多行块（§27 line 1541）。
#[derive(Clone, Debug, PartialEq)]
pub enum StringLitOrBlock {
    Single(String),
    Block(Vec<String>),
}

/// agent：字段标签（约定 goal / tools）为普通标识符非关键字（§27 line 1495 / §9）。
#[derive(Clone, Debug, PartialEq)]
pub struct AgentDecl {
    pub name: Ident,
    pub fields: Vec<(Ident, AgentField)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AgentField {
    Str(String),
    List(Vec<Expr>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolDecl {
    pub name: Ident,
    pub fns: Vec<FnDecl>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActorDecl {
    pub name: Ident,
    /// 状态段（约定标签 state，普通标识符，§27 line 1497）。
    pub state: Vec<Field>,
    pub message: Option<(Ident, Vec<Field>)>, // message Name { fields }
    pub on_clauses: Vec<OnClause>,
}

/// `on Msg { ... }`（§27 line 1498），body 复用 match 的 arm_body（§16）。
#[derive(Clone, Debug, PartialEq)]
pub struct OnClause {
    pub msg: Ident,
    pub body: ArmBody,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub body: Block,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ServerDecl {
    pub name: Ident,
    pub routes: Vec<Route>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub path: String,
    pub fns: Vec<FnDecl>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TestDecl {
    pub name: String,
    pub body: Block,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExternDecl {
    pub abi: Ident, // extern c / system / ...（§27 line 1503）
    pub fns: Vec<ExternFn>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExternFn {
    pub name: Ident,
    pub params: Vec<Param>,
    pub ret_ty: Option<TypeRef>,
}

// ─── Block / Stmt（§27 line 1510/1511）───────────────────────
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub span: Span,
    pub stmts: Vec<Stmt>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    pub span: Span,
    pub kind: StmtKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StmtKind {
    Let(LetStmt),
    Var(LetStmt),
    Assign(AssignStmt),
    Return(Option<Expr>),
    Throw(Expr),
    If(IfStmt),
    For(ForStmt),
    While { cond: Expr, body: Block },
    Loop(Block),
    // NOTE：§27 line 1516 的 `parallel` 产生式未在 §27 展开（「见对应小节」）；
    // 待核对 §87 后于轮 C 补 ParallelStmt。`for` 已按 §16 line 681 落地（见 ForStmt）。
    Match(MatchStmt),
    Select(SelectStmt),
    Spawn(SpawnStmt),
    Cancel(Expr),
    TryCatch(TryCatchStmt),
    Unsafe(Block),
    Expr(Expr),
    /// 错误恢复合成节点（§71 line 2845）。
    Error(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LetStmt {
    pub name: Ident,
    pub ty: Option<TypeRef>,
    pub init: Expr,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AssignStmt {
    pub target: Expr,
    pub op: AssignOp,
    pub value: Expr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignOp {
    Eq,
    PlusEq,
    MinusEq,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IfStmt {
    pub cond: Expr,
    pub then: Block,
    pub else_branch: Option<Box<ElseBranch>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ElseBranch {
    Block(Block),
    ElseIf(Box<IfStmt>),
}

// ─── for（§16 line 681：`for user in users { ... }`）──────────
/// `for ident in expr block`。`in` 非 56 关键字（§9），按位置作 context word 识别。
#[derive(Clone, Debug, PartialEq)]
pub struct ForStmt {
    pub binding: Ident,
    pub iter: Expr,
    pub body: Block,
}

// ─── match / arm / pattern（§27 line 1545-1550）──────────────
#[derive(Clone, Debug, PartialEq)]
pub struct MatchStmt {
    pub scrutinee: Expr,
    pub arms: Vec<Arm>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Arm {
    pub span: Span,
    pub pat: Pattern,
    pub body: ArmBody,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub span: Span,
    pub kind: PatternKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PatternKind {
    /// `(ident .)* ident`（§27 line 1549）——模块限定变体路径。
    Path(Vec<Ident>),
    Wild, // _
}

/// `{ bind , bind* -> stmt+ }`（内联）或 `block`（§27 line 1548）。
#[derive(Clone, Debug, PartialEq)]
pub enum ArmBody {
    Inline { binds: Vec<Ident>, stmts: Vec<Stmt> },
    Block(Block),
}

// ─── select（§27 line 1551-1553）──────────────────────────────
#[derive(Clone, Debug, PartialEq)]
pub struct SelectStmt {
    pub entries: Vec<SelectEntry>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SelectEntry {
    Case(SelCase),
    Default(ArmBody),
    Timeout { expr: Expr, body: ArmBody },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelCase {
    pub is_await: bool,
    pub callee: Expr, // postfix
    pub args: Vec<Expr>,
    pub body: ArmBody,
}

// ─── spawn / try_catch（§27 line 1516/1546）──────────────────
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnStmt {
    pub detached: bool,
    pub kind: SpawnKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SpawnKind {
    /// `spawn postfix`——task 形（具名调用，返 TaskHandle，§87 #4）。
    Task(Expr),
    /// `spawn actor Name(...)`——Actor 形（返 ActorHandle，§87 #5）。
    Actor(Expr),
    /// `spawn { }`——匿名块形（返 TaskHandle，§87 #4）。
    Block(Block),
}

#[derive(Clone, Debug, PartialEq)]
pub struct TryCatchStmt {
    pub body: Block,
    pub catch_arms: Vec<Arm>,
}

// ─── Expr（Pratt 全集，§27 line 1520-1543 / §11）─────────────
#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub span: Span,
    pub kind: ExprKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Literal(Literal),
    Ident(Ident),
    Paren(Box<Expr>),
    Unary { op: UnaryOp, operand: Box<Expr> },
    Binary { op: BinOp, lhs: Box<Expr>, rhs: Box<Expr> },
    /// 赋值（§27 assign，语句级 expr；右结合）。
    Assign { op: AssignOp, target: Box<Expr>, value: Box<Expr> },
    /// `spawn ...` 作表达式（§21.2 line 1076 `let h = spawn download()`；值类型 TaskHandle/ActorHandle）。
    /// Box 断环：SpawnStmt → SpawnKind → Expr 会经 ExprKind::Spawn 成无穷大小递归。
    Spawn(Box<SpawnStmt>),
    /// 调用；turbofish 非空时为 `f::<T>(args)`（§27 line 1529）。
    Call { callee: Box<Expr>, turbofish: Vec<TypeArg>, args: Vec<Expr> },
    Index { target: Box<Expr>, index: Box<Expr> },
    Member { target: Box<Expr>, field: Ident },
    /// actor 投递糖 `h ! Msg`（§27 line 1533）。
    Send { target: Box<Expr>, msg: Box<Expr> },
    /// `e as Type`（[RFC 0007](../../../docs/rfc/0007-determinism-batch.md) §7 cast；float→int saturating、int→int truncating，永不 UB）。
    Cast { operand: Box<Expr>, target: TypeRef },
    /// 结构字面量 `TypeName { f: v, ... }`（§27 line 1542）。
    StructInit { name: Ident, fields: Vec<(Ident, Expr)> },
    ListLit(Vec<Expr>),       // [a, b] / []（§27 line 1536）
    MapLit(Vec<(Expr, Expr)>), // [k:v, ...] / [:]（§27 line 1537）
    /// 错误恢复合成节点。
    Error(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,       // -
    Not,       // !
    Borrow,    // borrow
    BorrowMut, // borrow_mut
    Move,      // move
    Copy,      // copy
    Await,     // await（紧贴 postfix：await f()）
    Try,       // try（expr 级传播算子 try f()；与 try_catch stmt 按下一 token 消歧）
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Or,  // ||
    And, // &&
    Eq, Neq, Lt, Gt, Le, Ge,
    Add, Sub, Mul, Div, Mod,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Literal {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
}
