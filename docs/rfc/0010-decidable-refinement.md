# RFC 0010 · Tier 2 窄 decidable refinement —— 流敏感精炼层（核心编译器集成）

| | |
|---|---|
| **状态** | 草案（Draft v9）—— 待 review（pass-1 26 / pass-2 13 / pass-3 5 / pass-4 6 / pass-5 9 / pass-6 6 / pass-7 8 confirmed [1H/2M/5L] 均已全修 / pass-8 5 confirmed [0H/2M/3L] 均已全修，待 pass-9 复验；收敛轨迹见 §15）|
| **目标版本** | **v0.3+**（**不触动 v0.2.1 冻结规范**：§1–§94、56 关键字、110 决议不变；本 RFC 解决 §82 line 3204 / §B line 3494「Constraint / 契约证明的实现深度……实现层待定 v0.3+ 是否集成 SMT」这一**工程实现层遗留**——决议为：v0.3 集成**窄 decidable 片段**（本 RFC），SMT 仍留 opt-in side-car [RFC 0004](./0004-smt-sidecar.md)）|
| **日期** | 2026-07-28 |
| **承接** | [`docs/research/ai-friendliness-2026-07.md`](../research/ai-friendliness-2026-07.md) §3 Tier 2（line 41「窄而 decidable 的 refinement 层（nullness/bounds/capacity），Med 风险 / 杠杆高，**仅 decidable 片段，不做任意算术**；Flux 式 ~0% 标注推断」）+ §1 line 16（DAFNYCOMP 3.69%）+ §2 line 20-28（停止规则黄金）+ §4 #1 line 50（排除全 dependent）+ §4 #4 line 53（跨函数契约机械传播 = 核心设计指令）+ §6 line 78（核心论点「窄而 decidable 的 refinement 层」）；[RFC 0002](./0002-contracts.md) §6 line 125/128（备料不传播：`ensures`/`old()` 结构化进 `.ailmeta` 为传播备料）+ §9 line 158（规范化 AST 备选 A 推迟 Tier 3）+ §7#4 line 143（`invariant` 不引入，v0.4 推迟）+ §10#7 line 173（trait 契约传播 v0.4）；[RFC 0004](./0004-smt-sidecar.md) line 14（Tier 2「未启动」——本 RFC 启动之）+ line 16-22（冻结缝隙 §15.4 line 546「完整 refinement 证明不在 v0.2（§83 #3）」+ §82 #3 SMT 工程层）+ line 36（跨函数传播 = DAFNYCOMP gap-closer）；[RFC 0008](./0008-diagnostics-taskhandle.md) line 151（`AIL5001 contract-requires-static-reject` **预留码**，激活条件正是「Tier 2 decidable refinement」——本 RFC 即其激活者）+ line 153（`AIL7003 index-out-of-bounds` 运行期 panic，Tier 2 bounds 精炼可静态证其不可达）|

---

## 1. 动机

研究存档 §1 line 16 锚定 AILang 立身命题 = **DAFNYCOMP 3.69%**：LLM 能验证**单函数**（60–90%）却验证不了**多函数系统**（<7%），根因是**组合性**。验证 Tier 阶梯（研究 §3 line 36-42）把压缩这条 gap 的能力分到五层：

| Tier | 表达力 | 形式 | AILang 载体 | 判定手段 | 状态 |
|---|---|---|---|---|---|
| **1a doctest**（RFC 0001） | exists（具体实例） | `///` 可运行块 | DocComment | 执行 | Draft v6 |
| **1c 契约**（RFC 0002） | for-all（运行期前后置断言） | `requires`/`ensures` 块 | 契约块 | 运行期断言 | Draft v8 |
| **1b PBT**（RFC 0003） | for-all（经验量化属性） | `test` + generator | `test` + `std.testing` | 经验检查（N 输入） | Draft v5 |
| **2 窄 decidable refinement（本 RFC）** | **flow-sensitive 事实（编译期 narrowing）** | **复用 `constraint` + 流敏感环境** | **ail-checker 内分析** | **抽象解释 + 谓词抽象 + 有界不动点（syntactic，非 SMT）** | **Draft v9（本 RFC 启动）** |
| **3 SMT side-car**（RFC 0004） | for-all（逻辑证明） | 外部验证器消费 `.ailmeta` | `ail verify` | SMT 求解器（opt-in） | Draft v5 |

前三层把「意图」结构化进 `.ailmeta`（`examples[]`/`contracts`/`properties[]`），Tier 3 在 opt-in 外部求解器上做逻辑证明——**但 v0.2.1 → v0.3 的核心编译器自身，对 refinement/narrowing 事实是「盲」的**：`if x.is_some() { /* 此处 x 已知非空 */ }` 块内、`if i < arr.length() { /* 此处 i 已知在界 */ }` 块内，编译器**不维护任何流敏感事实**，所有安全保证退化为运行期 panic（`IndexOutOfBounds` AIL7003、`ConstraintViolation` AIL7004）。

**Tier 2 填补的精确位置**：在核心编译器（ail-checker，§73 typecheck 阶段）内引入一个**总是开启（always-on）的、decidable 的、syntactic 的**流敏感 refinement 分析层——它把 `constraint`（§15.4）/`requires`/`ensures`（§20）/控制流窄化（`if`/`while` 条件、`match` 臂、比较分支、早返——§5.2 逐项）综合成**每个程序点的 refinement 事实**，用于：

1. **静态消除特定 panic 路径**——如 bounds 精炼证 `0 <= i < arr.length()` 时（signed `int` 须连同下界 `i >= 0`，§6.2），`arr[i]` 的 `IndexOutOfBounds`（AIL7003）运行期检查路径被证**不可达**（编译器可 elide 或保留作 defense-in-depth，§6.2 政策）。
2. **激活 RFC 0008 预留码**——`AIL5001 contract-requires-static-reject`（line 151，激活条件即「Tier 2 decidable refinement」）使**静态可证伪的 `requires` 在编译期拒收**（区别于运行期违约 AIL7008）；`AIL5002 constraint-bound-check`（编译期约束 bound 检查）获流敏感增强。
3. **跨函数机械传播**（研究 §4 #4 line 53 核心设计指令）——被调函数的 `ensures` 在返回类型上确立一个 refinement fact，调用点机械消费（**v0.3 覆盖 `pure fn` 的 `value`/`old(arg)` 子集**，mutating 契约推迟 v0.4 §8.3；堵 DAFNYCOMP 3.69% 组合性 gap；与 [RFC 0004](./0004-smt-sidecar.md) line 36 的 Tier 3 传播引擎**同源不同层**——Tier 2 是核心编译器内 decidable 子集、Tier 3 是 opt-in SMT 全集）。

**严守停止规则**（研究 §2 line 20-28「黄金」）：Tier 2 **正因为**是核心编译器的 always-on 分析（每个 `ail build` 都跑），才**必须**严守三条停止线——验证超多项式 / 依赖启发式 solver / 标注:代码 > 1:1 任一即停。故本 RFC 把可判定片段**钉死在 linear arithmetic + 谓词抽象 + 有界不动点**，**绝不**引入 SMT、绝不引入非线性算术、绝不引入无界量词（§4、§11）。这是 Tier 2 与 Tier 3 的**本质分界**：Tier 3 **正因为**跨过 SMT 停止线（[RFC 0004](./0004-smt-sidecar.md) §2 #1 分离公理）才**必须**留在 opt-in 默认路径之外；Tier 2 停在停止线**内**，故可（且应）烤进核心编译器。

> **本 RFC 不发明新语言特性**。refinement 载体全部复用冻结 v0.2.1 既有表面——`constraint`（§15.4 context keyword，§9 line 393）/`requires`/`ensures`（§20 硬关键字）/控制流窄化（§16 `match`、`if`）。Tier 2 是**编译器分析层**的增强，类似 borrow checker（§74）是分析层而非语法层——零源码语法新增（§2 #1/#2）。

---

## 2. 设计目标

1. **零新关键字**（保 F6 的 56 不变）—— `refine`/`refinement`/`narrow`/`forall`/`exists`/`proof`/`lemma`/`ghost` 在 v0.2.1 **全部缺失且不可加**。refinement 表面**复用 `constraint` context keyword**（§9 line 393「`constraint` 为 §15.4 声明引导词，词法层产出 `Ident`，不入 56」）+ `requires`/`ensures` 硬关键字（§9 line 384「AI 语义」类别，**已计入 56**）。**零新词法，56 不变**。
2. **零新文法产生式**—— 不引入 refinement 表达式语法、不新增 `where refine …` 子句、不动 `type`/`fn` 产生式。全部 refinement 事实由 §27 **既有**产生式的**语义分析**派生（§73 typecheck 阶段读 AST + 控制流 + 既有 `constraint`/`requires`/`ensures`）。**不触动 §27 任何产生式**。
3. **decidable-only（停止线内）**—— 可判定片段**钉死**：linear arithmetic（`+`/`-`/比较、**禁** `*` 除非乘常数）over `value` + 字段路径 + `length()`/`is_some()`/`is_none()`/`is_ok()`/`is_err()` 引理 + `pure fn` 折叠；经**抽象解释 + 谓词抽象 + 有界不动点**判定（§4）。**非 SMT、非启发式**——任意超片段一律降级为运行期断言（§4.4，发 AIL5006 `refinement-inconclusive` Hint），**永不**调用外部 solver。
4. **always-on 但无强制标注**—— Flux 式 ~0% 标注推断（研究 §3 line 41）：`if x.is_some() { … }` 的窄化**自动**派生，用户**无须**写任何 refinement 注解。用户既有的 `constraint`/`requires`/`ensures`（v0.2.1 已有）被**免费**提升为 refinement 源；无契约的代码仍享控制流窄化（如 `if o.is_some()` / `match o { Some: { x -> … } }` 风格窄化，§5.3——v0.2.1 无裸 `null` 字面量、nullness 全经 `Optional` 方法/解构）。标注:代码比 **≤ 1:1**（停止规则 #3）。
5. **核心编译器集成，非 side-car**—— Tier 2 跑在 `ail build` 管线内（ail-checker，§73），**不**是 `ail verify` 子命令、**不**产出 `.ailmeta.verify` 伴随工件（那是 [RFC 0004](./0004-smt-sidecar.md) Tier 3）。其失败 = 编译诊断（RFC 0008 AIL5xxx 编译期），**不**独立退出码。分离公理**反向成立**：Tier 2 的诊断**参与**编译成败（静态可证伪的 `requires` 编译期拒收 = AIL5001 Error），而 Tier 3 的验证结果**独立于**编译成败（[RFC 0004](./0004-smt-sidecar.md) §2 #1）。
6. **与 borrow checker 同层共生**—— Tier 2 与 §74 borrow checker 同属 ail-checker 的分析 pass，共享控制流图（CFG）、SSA/支配树、作用域；但**不依赖**完整生命周期分析（Phase 3 才有，[AILANG.md](../AILANG.md) §82 #1）。Phase 1 所有权子集阶段 Tier 2 不启用（§14 实现阶段）。

---

## 3. 冻结缝隙与定位

### 3.1 本 RFC 解决的两个冻结「待定」

| 冻结位置 | 原文 | 本 RFC 决议 |
|---|---|---|
| **§82 line 3204 / §B line 3494**（工程实现层遗留 #3） | 「Constraint / 契约证明的实现深度：语言层已分级锁定（§83 #3，v0.2 仅断言）；**实现层待定 v0.3+ 是否集成 SMT**。」 | **决议**：v0.3 实现 = 集成**窄 decidable 片段**（本 RFC Tier 2，ail-checker 内，always-on，非 SMT）；SMT **不**进核心编译器，留 opt-in side-car（[RFC 0004](./0004-smt-sidecar.md) Tier 3）。即 §82 遗留 #3 的「是否集成 SMT」答 **否**（核心层），「是否集成 decidable refinement」答 **是**（本 RFC）。 |
| **§15.4 line 546** | 「完整 refinement 证明不在 v0.2（§83 #3）。」 | **澄清**：「完整 refinement 证明」（任意算术 + SMT）仍不在 v0.3 核心层（属 [RFC 0004](./0004-smt-sidecar.md) Tier 3）；但**窄 decidable refinement 片段**（本 RFC）在 v0.3 进核心层。即 §15.4 line 546 的「完整」与 Tier 2 的「窄」是**包含关系**：Tier 2 ⊂ 完整 refinement（Tier 2 是 decidable 子集，Tier 3 补全集）。 |

### 3.2 §83 #3 不被触动

§83 #3 line 3216 决议：「Constraint / 契约证明分级：v0.2 字面量编译期检查 + 构造运行期断言 + `ensures` `old()` 快照；**自动 SMT 证明留 v0.3+**。」本 RFC **严格遵守**：

- 「**自动 SMT 证明**」= Tier 3（[RFC 0004](./0004-smt-sidecar.md)），**仍是** v0.3+ opt-in——本 RFC **不**提前、**不**替代。
- §83 #3 推迟的是「**SMT** 证明」，**未**推迟「decidable narrowing」——后者在 v0.2 本就隐式存在（字面量编译期检查 §15.4 line 546 即一种最窄 decidable narrowing）。本 RFC 把这隐式 narrowing **显式化、扩展**为系统化的流敏感层，**不违反** §83 #3 对 SMT 的推迟。

> **关键边界**：§83 #3 的措辞「自动 SMT 证明留 v0.3+」**不等于**「所有静态证明留 v0.3+」。字面量编译期检查（§15.4）已是一种静态证明且在 v0.2 就有。Tier 2 是这条线的**自然延伸**（从字面量到变量/表达式/跨函数），落在停止规则**内**（decidable），故与 §83 #3 相洽。

### 3.3 与 RFC 0004 Tier 3 的正交边界

[RFC 0004](./0004-smt-sidecar.md) line 14 明确标注 Tier 2「**未启动**」——本 RFC 启动之。两者关系（**同源不同层**，研究 §4 #4 line 53 同一设计指令的两个消费者）：

| 维度 | **Tier 2（本 RFC）** | **Tier 3（RFC 0004）** |
|---|---|---|
| 判定手段 | 抽象解释 + 谓词抽象 + 有界不动点（syntactic） | SMT 求解器（z3/cvc5/alt-ergo） |
| 集成形态 | 核心编译器内（ail-checker），always-on | 外部 side-car（`ail verify`），opt-in |
| 片段 | **窄 decidable 子集**（linear arith + 引理） | **全集**（任意算术、量词、非线性） |
| 停止规则 | **停在**线内（故可 always-on） | **跨过**线（故必须 opt-in，分离公理 §2 #1） |
| 失败影响 | 编译诊断（AIL5xxx Error/Warning） | 独立退出码 + `.ailmeta.verify`，**不**阻塞 `ail build` |
| 跨函数传播 | decidable 子集的 `ensures`→caller refinement（§8） | 全集 `∀x·requires(x)⇒ensures(x)` 证明 |
| `.ailmeta` 足迹 | 无新字段（分析层产物，§9） | `verification` marker + `.ailmeta.verify` 伴随工件 |

**消费关系**：Tier 2 的 decidable narrowing 事实**可被** Tier 3 作为**已知前提**消费（Tier 3 不必重证 Tier 2 已 decidable 地证的事实——但这非本 RFC 强制，Tier 3 可选择重证以自包含）。本 RFC **不规定** Tier 3 如何消费 Tier 2（留 [RFC 0004](./0004-smt-sidecar.md) §10.4「与 Tier 2 的边界（正交）」实现自由——Tier 3 与 Tier 2 无数据依赖），只保证 Tier 2 的语义**不与** Tier 3 冲突（§10.2）。

---

## 4. decidable fragment（可判定片段定义）

### 4.1 谓词语言 = 冻结 §92 #4（复用，不扩）

Tier 2 的 refinement 谓词**完全复用** §15.4 line 548 / §92 #4 line 3387 冻结的约束谓词语言：

- **`value` 魔法只读绑定** + **纯布尔表达式**；
- 允许 `value.field` / `value.method()`（跨字段须约束 struct 引用字段名）、可调 `pure fn`；
- **禁** `old()` / 副作用 / IO（`old()` 属 `ensures`，§15.4 line 548——同节 line 99 亦引此出处）；
- 谓词须 `pure`（§19）。

**本 RFC 不新增谓词语法（token / 算子）**。Tier 2 **消费三类既有谓词源**，三者形状**不同**（不可混同）：

- **`constraint` 类型谓词**（§15.4 line 548 / §92 #4 line 3387 冻结）：`value` 魔法只读绑定（绑定「被约束类型的值」）+ pure bool + 可调 `pure fn`；**禁** `old()`/副作用/IO。这是 §92 #4 定义的**单一**约束谓词语言——**不**区分「两态」。
- **`requires`/`ensures` 契约表达式**（§20 line 977-990）：**形参/字段名引用** + pure bool（如 `requires amount > 0`、`requires account.balance >= amount`——直引形参 `amount`/字段 `account.balance`，**非** `value` 魔法绑定：`requires` 无被约束类型、无 `value` 绑定）；`ensures` **可**含 `old(e)` 前态快照（`old()` 是 §20 `ensures` 的构造，**非** §92 #4 约束谓词语言的一部分——§15.4 line 548「`old()` 属 `ensures`」）。
- **Γ 内 refinement 谓词**（Tier 2 分析器内部数据结构）：变量/字段路径引用（`x`、`arr.length()`）+ pure bool + §6 引理方法 + 可调 `pure fn`；**禁** `old()`/副作用（与 §92 #4 同一 purity 纪律，但用变量引用而非 `value` 魔法绑定——**非**「复用同一语言」）。

> **「两态」是 Tier 2 的消费侧分析框架，非 §92 #4 冻结内容**：Tier 2 把消费组织为**当前态**（Γ 流敏感事实、`requires` 入口 fact）与**前后态**（`ensures` 含 `old()` 快照）——这是 Tier 2 为组织分析而引入的框架，**不是** §92 #4 line 3387 定义的谓词语言属性。`ensures` 中的 `old(arg)` 经 §8.3 规则 1 代入实参传播（decidable 子集，非 Tier 3 专属）；`value` 在 `ensures` 中的**返回值绑定**语义是 v0.3 对 §92 #4 `value` 的语义扩展（不增 token / 不增产生式，见 §8.2 注）。Tier 2 **不**引入新谓词构造——这保证「零新语法」边界（§2 #1/#2）并维持与 §92 #4 冻结一致。

### 4.2 可判定算术片段（the decidable arithmetic fragment）

refinement 谓词经如下**限制**后落入可判定片段（**片段外**一律降级，§4.4）：

| 构造 | 允许？ | 判定路径 |
|---|---|---|
| **常量**（`0`/`1`/`150`/…） | ✅ | 直接 |
| **变量 / `value` / 字段路径**（`value`、`x`、`arr.length()`、`self.size`） | ✅ | 抽象值 |
| **linear arithmetic**：`+`/`-`、变量 ± 常量、变量 − 变量 | ✅ | Presburger / 区间抽象 |
| **乘常数**：`value * 2`、`2 * value`（常数因子） | ✅ | 归约为 linear（系数折叠） |
| **比较**：`==`/`!=`/`<`/`<=`/`>`/`>=`（bool 结果） | ✅ | 谓词抽象 |
| **逻辑连接**：`&&`/`||`/`!`（bool） | ✅ | 布尔抽象 |
| **引理方法**：`is_some()`/`is_none()`/`is_ok()`/`is_err()`/`length()`/`is_empty()`（白名单 §6） | ✅ | 精炼引理（§6.1） |
| **`pure fn` 调用**（可折叠/可摘要） | ✅ 有条件 | 仅当可 decidable 摘要（§4.3）；否则降级 |
| **非线性算术**：`value * value`、`x * y`（双变量） | ❌ | 降级为运行期断言 |
| **量词** `forall`/`exists` | ❌（v0.2.1 无此语法） | n/a |
| **`old()`** | ❌（**不在 Γ 内 refinement 谓词语言**——与 §92 #4 同一 purity 纪律：pure bool、禁 `old()`/副作用，§4.1） | Γ 内 refinement 谓词禁 `old()`；但 `ensures` 契约中的 `old(arg)` **经 §8.3 规则 1 在 inter-procedural 传播时代入实参处理**（Tier 2 decidable 子集，非 Tier 3 专属）。即「谓词语言禁 `old()`」≠「Tier 2 不碰 `ensures` 的 `old()`」 |
| **数组元素内容** `arr[i]` 的值（i 非编译期常量） | ❌ | 降级（内容推理留 Tier 3） |
| **浮点算术** | ❌ | 降级（IEEE 754 非线性、NaN 不可 decidable narrowing，§90 #2） |

**判定算法**（syntactic，**非 SMT**）：

1. **抽象解释**（**区间域 + widening**）：每个程序点对每个变量维护一个抽象值（如 `requires x >= 0` 入口确立 `x ∈ [0, +∞)`，§5.1）。区间格**无穷高**——循环计数 `var i = 0; while … { i = i + 1 }` 的回边 join 产生 `[0,0]→[0,1]→[0,2]→…` 无穷上升链；故**必须**用 **widening** 加速收敛（Cousot 标准抽象解释技术：经 ≤2 轮单调增长后把不稳界 widen 至 ±∞，是 sound over-approximation、**非** heuristic solver，不违停止规则 §11）。**区间域不稳定界一律 widen 至 ±∞**（标准 Cousot `∇`）——符号/关系界（如 `i < arr.length()`、`i < N`）**不经 widening**，由下一步「谓词抽象」独占跟踪（widening 仅作用于数值区间分量；**不存在「符号界」这一 widening 目标**，与 §6.2 while 行示例 `widen 至 [0,+∞)` 一致，闭合 §10.3「无 unspecified」）。widening 后区间在常数轮稳定，§4.5 定理的 `k = O(|fn|)` 收敛保证方能成立（否则无穷链永不收敛、`k` 上限沦为「超限即降级」式硬截断）。

   > **整数算术转移函数须 wrapping-sound（§15.1，soundness 关键，MUST）**：区间域的整数 `+`/`-`/`*常量` 转移函数须 **over-approximate §15.1 line 506 / §90 #1 line 3351 的实际整数语义**（整数溢出 = 定义行为、永不 UB；release = 二补数回绕、`int` 默认 i64），**非**数学无界整数。具体（**判据按操作数静态整型位宽 `T` 参数化，§15.1 line 504**——`int` 默认 i64、`uint` 默认 u64；显式宽度 `int8..int64`/`uint8..uint64` 各有独立且**更窄**的回绕阈值，如 `int32::MAX = 2_147_483_647`、`uint8` 模 `2^8` 下界恒 0）：若操作数区间使运算**可能溢出**（如 `[lo,hi] + c` 中 `hi + c > T::MAX` 或 `lo + c < T::MIN`，**含上界已 widen 至 `+∞` 的情形**），结果区间 **widen 至 ⊤（满域 `[-∞,+∞]`，保守丢弃精度以保 sound）**；若可证**不溢出**（区间经约束确认在 `T` 的有界范围内），则用精确区间 `[lo⊙c, hi⊙c]`。**判据自身的算术（`hi+c`、`lo⊙c` 等）须用扩展精度（如 i128 / checked）计算**，避免分析器自身在判定时先回绕而误判不溢出（否则 `int64::MAX + 1` 在分析器内部回绕为 `int64::MIN` → 错判 `lo⊙c < T::MIN` 不成立 → 漏检溢出）。下文示例沿用默认 `int = i64` 故写 `i64::MAX`，**非**「i64 是唯一整数类型」——窄位宽（`int8/16/32`、`uint*`）须按其 `T::MAX/T::MIN` 判定。debug profile（`overflow-checks=true`，RFC 0007 §9）下溢出为 panic（`ArithmeticOverflow`）、抽象沿 non-panic 路径前进，精确区间亦 sound。**此条款是 `--unchecked` elide（§6.2）与 AIL5005 `refinement-proven` Note（§9.4）健全性的前提**——否则 `requires i >= 0; let j = i + 1` 在 `i = i64::MAX` 时 release 回绕 `j = i64::MIN`（负），而数学域抽象误称 `j ∈ [1,+∞)`（under-approximation = unsound），据 false proof elide `IndexOutOfBounds` 检查 → 越界访问 → 内存不安全，违 RFC 0005 §6「safe code 永不 UB」。
2. **谓词抽象**（predicate abstraction）：把 refinement 谓词集 `P = {p_1, …, p_n}` 作为基，每个程序点的抽象状态 = `P` 中谓词的真值组合（`2^n` 格，但 `n` 受 §4.5 有界）。
3. **有界不动点**（bounded fixpoint）：沿 CFG 迭代直到不动点，**有界**迭代次数（§4.5 给出常数上限），**保证终止**。

> **为何不是 SMT**：上述三步每步都**多项式时间**（区间抽象 O(V·E)、谓词抽象 O(2^n·E) 但 n 有界、不动点 O(k·E)），**无**启发式、**无** solver 调用、**无**「unknown」态——要么证成（refinement 成立）、要么证不成（保守放弃、降级运行期断言）。停止规则 #1（超多项式）#2（启发式 solver）**均不触发**（§11）。

### 4.3 `pure fn` 摘要（contract-guided summary）

`pure fn` 的调用出现在 refinement 谓词中时（§92 #4 允许调 `pure fn`），Tier 2 用其**契约摘要**（contract summary）：

- 若 `pure fn f` 有 `ensures`，则调用点用 `ensures` 的 refinement fact 作摘要（**这就是 §8 ensures↔constraint 桥的 inter-procedural 面（§8.3：caller 在调用点消费 callee 的 `ensures`）**）；
- 若无 `ensures` 但 body 满足**全部四条硬前置**——① **非递归**（从该函数出发的调用图无环）、② loop-free（无 `while`/`for`/CFG back-edge；`if` 是条件分支非循环，通过）、③ 纯算术（无 I/O / `alloc` / 外部调用，§4.2）、④ body 规模 ≤ `INLINE_BODY_BUDGET` 个 AST 节点（v0.3 首版 = 32，**固定常量**、与 §4.5 `n`/`k`/`depth` 同属固定预算、**非** impl-defined）——则 Tier 2 可**受界内联**分析（受 §4.5 跨函数深度 ≤3 约束，超出即截断降级）。**四条任一不满足 → 归入下条降级、不内联**。递归 `pure fn`（如 `pure fn count(n: int) -> int { if n == 0 { 0 } else { count(n - 1) + 1 } }`）因 ① 不满足**永不内联**——否则内联重引入自身调用、无限展开，直接证伪 §4.5 终止定理与 O(`|fn|`³) 工作量上界；
- 否则（body 复杂 / 不可 decidable 摘要）→ **降级**：该 `pure fn` 调用的结果**不进** refinement 环境，相关谓词退化为运行期断言。

**摘要可缓存**（按 `(fn_symbol, arg_refinements)` 键），避免重复分析——但 v0.3 首版可不做缓存（正确性优先）。

### 4.4 片段外降级策略（graceful degradation）

任何谓词或表达式落入 §4.2 ❌ 行，或分析超 §4.5 预算 → **降级**（degrade）：

- 该 refinement 事实**不维护**（保守放弃）；
- 相关运行期检查**保留**（如 `IndexOutOfBounds` 检查不 elide）；
- 编译器**可**发一条 RFC 0008 `Note`/`Hint`（非 Error）告知「refinement 不可静态证、保留运行期检查」（AI 可见、可优化，§9.2）——**默认静默**（避免诊断噪音），`--explain-refinement` opt-in 显示。

**绝不**：调用 SMT、挂起、panic、报假阳性 Error。降级是**安全的默认**（运行期断言仍是安全网，§15.4 line 547 `T(expr)` 构造违约 → `ConstraintViolation` AIL7004）。

### 4.5 有界性保证（boundedness — 终止的硬保证）

| 资源 | 上限（v0.3 首版**固定值**；调整须经 **RFC 版本推进**，**非实现定义、非 per-build/per-impl 配置项**——见 §10.3 确定性保证） | 超限行为 |
|---|---|---|
| **每函数谓词数** `n` | ≤ 16（谓词抽象 `2^n` 格规模） | 超 → 降级：保留 n 个谓词，**确定性选取**——类间按 nullness > bounds > capacity > 非目标算术、类内按源码静态出现序、tie-break 变量声明序（§6.5 全序覆盖 §4.2 全部谓词形态含 §8 传播产生的算术谓词） |
| **不动点迭代轮数** `k` | ≤ 4·|CFG_nodes|（CFG 节点数的常数倍） | 超 → **分量级降级**：仅丢弃仍未稳定的分量（区间分量经 §4.2 step 1 widening 常数轮稳定；谓词分量有限格 `2^n` 收敛），**保留**已收敛的谓词分量——如循环计数 `i` 的区间虽经 widening 稳定（wrapping-sound 下 `i = i+1` 在无界上界 `+∞` 时溢出、区间稳定为 ⊤，§4.2），但谓词 `i < arr.length()`（循环条件窄化派生、有限格 ∩ join 已收敛）**保留**，避免整函数降级误伤已证 bounds（§6.2）。`k` 上限主要兜底异常组合与 widening 仍未收敛的病态情形 |
| **每函数分析总工作量（上界）** | O(k·V·E·2^n) = O(`|fn|`³)（V=变量数、E=CFG 边数、k=迭代轮、n=谓词数；同下方定理；SSA 表示下每边转移 O(1) 摊还可达 O(`|fn|`²)） | **非独立 guard**——由本表 `n`/`k`/depth 三行的超限降级联合保证（任一触发即降级，故总工作量永不超 `|fn|`³） |
| **跨函数传播深度**（§8 ensures 传播 + §4.3 受界内联展开） | ≤ 3（caller→callee→callee2→callee3） | 超 → 截断（深处 callee 的 ensures 不传播 / 内联展开止于 3 层，保守降级） |

**定理（非形式）**：上述上限 **+ §4.2 step 1 区间分量 widening**（无穷高格的上升链由 widening 截断为常数轮有限链⇒区间分量必然收敛；谓词分量有限格 `2^n` 天然收敛）**+ §4.2 step 1 整数转移函数 wrapping-sound**（over-approximate §15.1 回绕语义、潜在溢出 widen 至 ⊤，保证抽象是真实执行行为的 over-approximation ⇒ soundness）**+ §4.3 受界内联四前置**（非递归⇒调用图为 DAG⇒内联必然终止，叠加 depth≤3 截断）保证 Tier 2 分析对任意输入函数**必然终止且 sound**。总时间 O(k·V·E·2^n)，其中 `k` ≤ 4·`|CFG|` = O(`|fn|`)（widening 使区间分量常数轮收敛、谓词分量 ≤ `2^n` 轮收敛，故 `k` 有界）、`V` = O(`|fn|`)、`E` = O(`|fn|`)、`n` ≤ 16（故 `2^n` = O(1)）⇒ **O(`|fn|`³)，多项式（立方）于函数大小**（非「线性」；SSA 每边 O(1) 摊还可达 O(`|fn|`²)）。停止规则 #1（超多项式）**数学上不触发**（§11）——多项式仍在停止线内。

---

## 5. carrier：流敏感 refinement 环境

### 5.1 refinement 环境（refinement environment）

Tier 2 在 ail-checker 内维护一个**流敏感、路径敏感**的 refinement 环境 `Γ`，映射**每个程序点**每个变量到其当前 refinement fact：

```
Γ : Var → { abstract value (interval) × set of holding predicates P_holding }
```

`Γ` 沿 CFG 前向传播（forward propagation）：

- **函数入口**：`Γ₀` = 形参的 `requires`（§20）+ 形参类型的 `constraint`（§15.4）——若 `requires x >= 0`，则入口 `x ∈ [0, +∞)`。
- **赋值 `let y = e`**：`Γ[y]` = `e` 的抽象求值结果（从 `Γ` 当前状态算）；若 `y: Age`（constraint 类型），叠加 `constraint` fact。
- **副作用语句失效（invalidation——soundness 关键，MUST）**：`Γ` 的事实**仅对未被修改的接收者/字段/`borrow_mut` 实参路径有效**。以下语句后**必须**失效 `Γ` 中由该接收者/字段/实参路径派生的全部 refinement fact（`length()`/`is_empty()` 及由其派生的 bounds、nullness fact 等），将其重置为 `⊤`（未知）：
  - **(a) 调用声明 `borrow_mut self` 的方法后**——失效该接收者的全部派生 fact：`List.append`/`remove`（§35 line 1812-1813）、`Map.insert`/`remove`（line 1816/1818）、`Set.insert`/`remove`（line 1821-1822）、`string.append`（line 1848）（v0.2.1 可变方法均 `borrow_mut self`，§35 line 1804）。如 `arr.remove(0)` 后，`Γ` 中 `arr.length()` fact 及一切由其派生的 bounds（如 `i < arr.length()`）**全部失效**——否则 `let i = arr.length() - 1; arr.remove(0); arr[i]` 会据陈旧 `i < old_len` 误证在界。
  - **(b) 字段写 `obj.f = e` 后**——失效 `Γ` 中所有涉及 `obj.f` 路径（含经其 `.length()`/`.is_some()` 等引理派生）的条目。
  - **(c) `borrow_mut` 原地变异的任何路径**——同理失效。
  - **(d) 调用签名含 `borrow_mut` 形参的自由函数后**——失效每个 `borrow_mut` 形参对应**实参路径**的全部派生 fact（语义同 (a)：`borrow_mut` 形参即声明被调方可能原地变异该路径，保守按修改处理）。v0.2.1 典范 §20 line 977 `fn withdraw(db: borrow Database, account: borrow_mut Account, amount: int)`（自由函数、无 `self`）——caller 调 `withdraw(..., acc, ...)` 后 `acc` 路径（含 `acc.balance` 派生）的全部 fact 须失效。**注**：(a) 是 (d) 在方法接收者（`borrow_mut self`）上的特例；自由函数无 `self`，故单列 (d)——若实现者仅按 (a)/(b) 字面落地（receiver-centric），`mutate(arr)` 类自由函数调用会保留陈旧 fact → `--unchecked` 据 false proof elide bounds 检查 → 内存不安全。
  - **(e) `var` 变量整体重赋值**（`var x = e₀; …; x = e₁`，§27 `assign` 产生式合法、`var` 可变 §13）——重赋值后失效 `Γ` 中所有涉及 `x` 路径（含经其 `.length()`/`.is_some()`/`.is_empty()` 等引理派生）的条目，**同 (b) 字段写**。如 `var arr: List<int> = [1,2,3]; let i = arr.length() - 1; arr = [1]; arr[i]`——重赋值后 `Γ[i]` 持陈旧 `i < old_len(3)` 而新 `arr.length() == 1`，若不失效、`arr[i]` 据陈旧 false proof elide `IndexOutOfBounds` 检查 → 内存不安全。**(b) 字段写与变量重赋值同为「直接、透明修改」却单列规则，反证框架不自动跨变量失效**——变量重赋值同理须显式列规则（否则 `--unchecked` 不健全，违 RFC 0005 §6 / §90 #4）。
  - **move/rebind**（`let y = x` 后 `x` 被 move）：把 fact 转移到新绑定 `y`、旧绑定 `x` 的 fact 失效。
  - **保守原则**：分析器**无法判定**某调用是否修改**接收者或 `borrow_mut` 实参**时，按**修改**处理（失效）——宁可丢失 refinement（降级为运行期断言，§4.4），**绝不**保留陈旧 fact（否则 `--unchecked` 据 false proof elide 检查 → 内存不安全，违 [RFC 0005](./0005-spec-governance.md) §6「safe code 永不 UB」、§90 #4）。此规则是 `--unchecked`（§6.2）健全性的**前提**。
- **分支汇合**（join）：`Γ` 为乘积域，按分量分治——`Γ_join` 的 **interval 分量取 ⊔（凸包/join，over-approximation 保 soundness）**、**predicate holding-set 分量取 ∩（交集，仅保留两分支均成立的谓词）**。（区间分量**不可**用 ⊓/交：两分支区间不交时交为 ⊥ 会误判合流点不可达、丢失 soundness；谓词分量用交是保守取共同事实。）**回边**（loop back-edge）join 时，interval 分量额外施 **widening ∇**（§4.2 step 1）：经 ≤2 轮单调增长后把不稳界 widen 至 ±∞（标准 Cousot；符号/关系界由 §4.2 step 2 谓词抽象独占跟踪、不经 widening，不存在「符号界」widening 目标），截断无穷上升链、保证回边 fixpoint 收敛（谓词分量有限格 `2^n`、无须 widening）——这是 §4.5 终止定理对区间分量成立的必要条件。
- **函数出口**：`Γ_exit` 须蕴含 `ensures`（否则若可静态证伪 → AIL5004 `contract-ensures-static-reject` Error，§9.1）。

### 5.2 路径敏感窄化（path-sensitive narrowing）

控制流**自动**窄化 `Γ`（Flux 式 ~0% 标注，研究 §3 line 41）：

```ail
fn lookup(map: Map<int, int>, key: int) -> int {
    // Γ_entry: key ∈ ℤ（int；无下界约束）
    let maybe = map.get(key)        // maybe: Optional<int>（Map.get §35 line 1817，返回 Optional<V>）
    if maybe.is_some() {
        // Γ narrowed: maybe 已知非 None
        // → maybe 可作 Some<int> 访问（§6.1 nullness 目标）
        return maybe.unwrap()       // 安全：is_some() 窄化后 unwrap 不触发 unwrap-on-none（AIL7005，§34 line 1725）
    }
    return -1                       // 此分支：maybe.is_none() 成立（is_some/is_none 互斥，§6.1）
}
```

**窄化来源**（全部从既有语法派生，零新语法）：

1. **`if`/`while` 条件**：`if p.is_some() { … }` 块内 `p` 获 `is_some()` fact；`else` 块获 `!is_some()` fact（即 `is_none()`）。
2. **`match` 臂**（§16）：`match opt { Some: { x -> … } }` 臂内 `opt` 获 `Some` fact 且 `x` 绑定内部值；`None: { … }` 臂内 `opt` 获 `None` fact。
3. **比较分支**：`if i < arr.length() { … }` 块内 `i ∈ [_, arr.length())`；`if x == null`（若有 null 字面量语义，§5.3）。
4. **早返/throw**：`if p.is_none() { return None }` 之后，`p` 获 `is_some()` fact（否定条件 + 控制流不可达合并）。

### 5.3 nullness 窄化的语法前提（v0.2.1 既有）

AILang 的「nullness」载体是 `Optional<T>`（§15 lang item，§86 #5），**无裸 `null` 字面量**（v0.2.1 grep 零命中 `null` 关键字；`None` 是 `Optional` 的 variant 构造子，非 null）。故 nullness 窄化**全部经 `is_some()`/`is_none()`/`match Some/None`**——这些是 `Optional` 的方法/解构（v0.2.1 既有，§15），Tier 2 直接消费，**无新语法**。

> 若未来引入显式 null（v0.2.1 无、本 RFC **不**引入），nullness 窄化扩展是 v0.4+ 事——本 RFC 的 `Optional` 窄化已覆盖 v0.2.1 的全部「可能空」场景。

### 5.4 与 borrow checker 的共生（非依赖）

Tier 2 与 §74 borrow checker 同属 ail-checker 的分析 pass，但：

- **共享**：CFG、SSA/支配树（ borrow checker 已建）。
- **不依赖**：Tier 2 **不**需要完整生命周期分析（Phase 3 才有，§82 #1）。**Phase 1 所有权子集（move/UAM）阶段 Tier 2 不启用**（无 ail-checker，§14）；**Phase 2 ail-checker 落地后** Tier 2 部分启用（仅 intra-procedural 窄化）；完整 inter-procedural 传播（§8）待 Phase 3。
- **顺序**：refinement 分析在 borrow check **之后**。**对于 `borrow_mut` 变异（`borrow_mut self` 方法调用 §5.1 (a) / 签名含 `borrow_mut` 形参的自由函数调用 §5.1 (d)），§5.1 的副作用失效规则是硬性 MUST（非「辅助」）**——borrow 信息（接收者模式 / 形参借用模式）在此**必须**用于触发接收者或 `borrow_mut` 实参派生 fact 的失效（否则 `--unchecked` 不健全）。仅对 `borrow self`（只读）方向，borrow 信息**可辅助**确立「`self.size` 不变」之类的正向 fact（非强依赖）；borrow check 失败时 refinement 分析仍可独立跑（产出额外诊断）。

---

## 6. 三目标映射（nullness / bounds / capacity）

研究 §3 line 41 把 Tier 2 的三个目标钉死为 **nullness / bounds / capacity**。本节给出每个目标的 refinement 引理与 panic 路径消除。

### 6.1 nullness（`Optional<T>` 窄化）

| 语法 | refinement fact | 消除的 panic |
|---|---|---|
| `if o.is_some() { … }` 块内 | `o: Optional<T>` 窄化为「非 None」 | `.unwrap()` 的 `unwrap-on-none`（AIL7005）路径证不可达 |
| `match o { Some: { x -> … } }` 臂内 | `o` 为 `Some`、`x: T` 可用 | 同上 |
| `requires o.is_some()` | 入口 `o` 非 None | 函数体内 `.unwrap()` 安全 |
| `if r.is_ok() { … }` 块内 / `match r { Ok: { v -> … } }` 臂内 | `r: Result<T,E>` 窄化为「成功侧 `Ok`」（错误侧互斥排除） | `Result::unwrap` 的 `unwrap-on-err`（AIL7006，RFC 0008 §5 line 153）路径证不可达 |

**引理**：`Optional::is_some()` ↔ `Optional::is_none()` 互斥（`!is_some() == is_none()`，`Optional` 语义 §15）；`Result::is_ok()` ↔ `Result::is_err()` 互斥（成功/错误侧互斥对，§34 line 1735 `Result` 方法表）——二者同属 **sum-type 变体窄化**（variant narrowing），refinement 逻辑对称。**两类方法**（勿混——「白名单」指 fact producer，§6.4）：
- **fact producer（引理方法，权威表见 §6.4）**：`is_some`/`is_none`/`is_ok`/`is_err`/`length`/`is_empty`/`match` 解构——在 Γ 内**产生 / 窄化** refinement fact（此即「白名单」本义）；
- **fact consumer（消费 nullness/bounds fact、其 panic 路径经 producer fact 证不可达）**：`unwrap`（`(self) -> T`，§34 line 1725，**消费 self = move**）——**非**引理方法、**不进 §6.4 白名单表**、不在 Γ 内产生 fact；其 panic 路径（`unwrap`-on-none，§34 AIL7005）经 producer `is_some()` 窄化证不可达方安全（`unwrap` 消费 self 后该绑定已 move，§5.1 move/rebind 失效）。
- **非引理、非 consumer（不产生 fact、无 panic 路径）**：`Map.get`（`(borrow self, K) -> Optional<V>`，§35 line 1817——key 缺失返回 `None`、**不 panic**）——返回 narrowable `Optional<V>`，由**下游** producer `is_some()` 窄化、consumer `unwrap()` 消费；自身既不产生 fact 也不消费 fact（不进 §6.4 白名单表，亦**不属** fact consumer——§17 panic 表 line 1756-1764 不含 `Map.get`）。

### 6.2 bounds（索引在界——消除 `IndexOutOfBounds`）

| 语法 | refinement fact | 消除的 panic |
|---|---|---|
| `if i < arr.length() { arr[i] }` 块内 | `i ∈ [_, arr.length())`（**仅上界**；signed `int` 下界未知，§5.2） | `IndexOutOfBounds`（AIL7003）路径**未**单独证不可达——须 `i >= 0` 前提（`uint` 类型 / 形参 `requires i >= 0`）联合方证 |
| `requires 0 <= idx && idx < arr.length()` | 入口 `idx` 在界 | 函数体内 `arr[idx]` 安全 |
| `var i = 0; while i < arr.length() { arr[i]; i = i + 1 }`（§16 `while`；§27 `var` 可变绑定 line 1512 / `for` **无 range 语法**） | 上界不变式 `i < arr.length()`——**上界** `i < arr.length()` 经循环条件窄化谓词维持（有限格 ∩ join 收敛）；**下界** `i >= 0`：`var i = 0` 初始区间 `[0,0]`，但 §4.2 wrapping-sound 条款下、回边 `i = i+1` 当 `i` 区间上界 widen 至 `+∞`（可能溢出 i64::MAX）时结果区间 widen 至 ⊤、**下界 0 不自动保有**——故 canonical 计数遍历的下界 `i >= 0` **仅当计数器声明为 `uint` 时**经类型确立（signed `int` 计数器的下界在 v0.3 无建立手段，见下「诚实边界」） | `arr[i]` 在界须下界 `i >= 0`（计数器 `uint`）联合上界方证；signed `int` 计数器则下界无手段、`IndexOutOfBounds` 检查保留（诚实边界，见下） |

**容器**：`Array<T, N>`（§15.9 const 泛型，长度编译期已知 `N`）/`List<T>`（§15，`length()` 方法）/`string`（§15，`length()` 字节数）。索引类型须整型（§15.1）；浮点索引不在片段（§4.2 ❌）。**signed `int` 下界提醒**：`i < arr.length()` 仅确立上界；下界 `i >= 0` **不**经 widening 自动获证——§4.2 wrapping-sound 条款下、循环计数 `i` 区间上界 widen 至 `+∞` 时 `i = i+1` 结果 widen 至 ⊤、下界 0 丢失。故下界 `i >= 0` **始终须**由 `uint` 类型确立（局部计数器）或 `requires i >= 0` 确立（形参索引）——signed `int` 局部计数器的下界在 v0.3 无建立手段（loop invariant 标注语法推迟 v0.4，§13 #10 / [RFC 0004](./0004-smt-sidecar.md) §5.2 line 163）、`IndexOutOfBounds` 检查保留（见下「诚实边界」，§4.2、§5.2、§6.2 表）。

> **诚实边界（counted loop bounds elision，照 [RFC 0004](./0004-smt-sidecar.md) §5.2 line 163/170 先例）**：canonical 计数遍历 `var i = 0; while i < arr.length() { arr[i]; i = i + 1 }` 的下界 `i >= 0` 在 v0.3 的建立手段分两类——计数器声明为 `uint`（`var i: uint = 0`）则类型保证下界 ≥ 0、bounds elision 可达；计数器声明为 signed `int` 则下界 `i >= 0` **无建立手段**（loop invariant 标注语法推迟 v0.4、`requires` 仅形参级不约束局部计数器、wrapping-sound 下 `i+1` 溢出回绕丢下界），故 `IndexOutOfBounds` 检查在 v0.3 首版对 signed-int counted loop **一律保留**——**不在 v0.3 引入新文法来谎称覆盖**（同 [RFC 0004](./0004-smt-sidecar.md) line 170 诚实先例）。**bounds elision 仅对参数索引（`requires 0 <= idx < arr.length()`）或 `uint` 计数器场景生效**。

**panic elision 政策**（defense-in-depth，保守默认）：

- **默认（release/debug 一致）**：即使 Tier 2 证 `i` 在界，`arr[i]` 的运行期检查**保留**（除非 `--unchecked` 显式 opt-in elide）——安全优先，elision 是优化非语义。
- **诊断**：Tier 2 证在界时，编译器发 RFC 0008 `Note`「index proven in-bounds, check retained for safety」（`--explain-refinement` 显示）——AI 可见「此处已静态安全」。
- **`--unchecked` opt-in**：用户显式授权 elide 已证安全的检查（性能模式）；elide 决策**仅**基于 Tier 2 decidable 证明，**不**基于 Tier 3（Tier 3 opt-in 与 `--unchecked` 正交）。其健全性**三重依赖**：① §4.2 整数算术转移函数 wrapping-sound（潜在溢出 widen 至 ⊤、永不报假的窄区间——否则 `requires i >= 0; let j = i + 1` 在 release `i = i64::MAX` 回绕后 `j = i64::MIN`、据 false proof elide `IndexOutOfBounds` → 越界 → 违 RFC 0005 §6）；② §5.1 副作用失效规则完备——`borrow_mut self` 方法调用（§5.1 (a)）/ 签名含 `borrow_mut` 形参的自由函数调用（§5.1 (d)）/ 字段写（(b)）/ 原地变异（(c)）/ `var` 重赋值（(e)）后，接收者或 `borrow_mut` 实参派生 fact 须被失效，否则据陈旧 false proof elide 检查 → 内存不安全；③ **经 §8.3 传播派生的 assumed fact（源自不可判定 callee ensures）不得证 `--unchecked` elide**——elide 仅可基于 Tier-2 proved fact（含 callee ensures 经 §8.2 验证成功者），assumed fact 须待 callee 运行期 AIL7009 兜底（§9.1）。

> **为何默认保留检查**：停止规则要求「标注:代码 ≤ 1:1」、且 defense-in-depth 是系统语言惯例（Rust debug 保留 overflow 检查）。Tier 2 的价值是**诊断可见性**（AI 知道安全）+ **opt-in elision**（用户授权时），**非**默认去掉安全网。

### 6.3 capacity（`Channel<T>` 非空/有界）

| 语法 | refinement fact | 消除的 panic / 阻塞 |
|---|---|---|
| `if ch.try_receive().is_some() { … }` 块内（`try_receive()->Optional<T>`，§21.4） | `try_receive` **结果值**非 None（nullness fact，同 §6.1） | **不**消除通道阻塞——`receive()` 仍可能阻塞（capacity 目标弱，见诚实声明） |
| 有界通道容量内省（若 std 引入 `is_empty`/`length`/`capacity`） | 容量已知 | 「通道满/空」语义可静态推理 |

**v0.2.1 `Channel<T>` 现状**（§21.4）：`channel` 是保留关键字（§9 line 391「v0.2 通道经 `Channel<T>` 类型构造，关键字预留以备未来声明式语法，当前无独立产生式 §27」）；`Channel<T>` v0.2.1 方法集 = **`send`/`receive`/`try_receive`/`close`**（§21.4）——**无** `is_empty`/`length` 容量内省方法。故 v0.3 首版 capacity 窄化**仅能**基于 `try_receive()->Optional<T>` 的结果 nullness（同 §6.1 引理），**不能**对通道本身做「非空/非满」容量推理（缺内省方法）。完整 capacity 内省须 v0.3.1+ std 扩展——属 std 库范畴，**非本 RFC 可决定**，Tier 2 仅消费 std 提供的内省方法。

> **诚实声明**：capacity 目标在 v0.3 的杠杆**弱于** nullness/bounds（通道语义涉及并发、`Channel` 完整方法集 v0.2.1 尚在成熟中，§21.4）。本 RFC 把 capacity 列为**第三目标、最低优先级**，v0.3 首版可仅实现 nullness + bounds（§14 phasing），capacity 推迟 v0.3.1+。这是「诚实边界」先例（[RFC 0004](./0004-smt-sidecar.md) line 170「全覆盖 = 架构全覆盖，非所有函数可验证」）。

### 6.4 引理方法白名单（v0.3 首版）

Tier 2 认识的「引理方法」（refinement 语义已知、可窄化的方法）白名单：

| 方法 | 所属类型 | refinement 语义 |
|---|---|---|
| `is_some()` / `is_none()` | `Optional<T>` | nullness 互斥对 |
| `is_ok()` / `is_err()` | `Result<T,E>` | 结果互斥对 |
| `length()` / `is_empty()` | `List<T>`/`string`（§15，v0.2.1 既有） | bounds |
| `Array<T,N>` 长度 | `Array<T,N>`（§15.9） | const `N` 编译期常量（**非方法**，§7.4——直接作 bounds 字面量 `i < N`） |
| `Channel<T>` | — | v0.2.1 无容量内省方法（§6.3）；capacity 窄化待 v0.3.1+ std 扩展 |
| `match` 解构（`Some`/`None`（`Optional`）；`Ok`（`Result` 成功侧，错误侧 = `E` 各 variant、**无 `Err` 包装**，§16 line 695）） | `Optional`/`Result` | variant 窄化 |

**白名单外方法**（用户自定义方法、非上述 std 方法）→ 默认**不**进 refinement（除非是 `pure fn` 且可摘要，§4.3）。白名单可随 std 成熟扩展（v0.3.1+），但**不**允许用户自定义 refinement 方法（那需新语法，违 §2 #1）。

### 6.5 谓词级确定性排序（§4.5 降级 tie-break）

当某函数的 refinement 谓词数 `n` 超 §4.5 上限（16）须降级时，保留哪 n 个谓词**必须确定性**。对齐 RFC 0007 §2 line 34「不能免费确定的须显式登记为 unspecified」MUST——但谓词选取**可免费确定**，故定义为如下全序、**非**留 unspecified。

**谓词分类**（先归类、再排序）。本分类**覆盖 §4.2 片段内全部谓词形态**——含 §8 ensures 传播在 caller Γ 产生的算术谓词（如 `z == 2*y`）与 `requires`/`ensures` 中的通用算术比较（如 `requires x > 0`、`requires y > x`），使下方「全序」可证地完整（无任何谓词落在全序之外）：

- **类 A · sum-type 变体窄化（nullness / success-failure）目标**：确立 `Optional<T>` 为 `Some`/`None`、或 `Result<T,E>` 为成功侧 `Ok`/错误侧的谓词（消除 `Optional::unwrap` 的 unwrap-on-none AIL7005 / `Result::unwrap` 的 unwrap-on-err AIL7006 路径，§6.1）——经 `is_some()`/`is_none()`/`is_ok()`/`is_err()`/`match` 解构派生（`Optional` 与 `Result` 同属 sum-type variant 互斥对、refinement 逻辑对称，§6.4）；
- **类 B · bounds 目标**：确立索引在界（涉 `length()`/`Array<T,N>` 的 `N` / `is_empty()` 与索引变量）的谓词（消除 `IndexOutOfBounds` AIL7003 路径，§6.2）；
- **类 C · capacity 目标**：通道容量内省谓词（§6.3）；
- **类 D · 非目标算术 refinement**：**不**直接消除任何 panic 路径的纯算术 / 等式 / 比较谓词（如 `requires x > 0`、`requires y > x`、经 §8 ensures 传播得到的 `z == 2*y`）——它们是 refinement fact（缩小变量取值域）但无 §6.1/§6.2/§6.3 panic 消除目标。

**全序**（类间 + 类内，二者皆确定性）：

1. **类间优先级**：A（nullness）> B（bounds）> C（capacity）> D（非目标算术）——与 §6.1/§6.2/§6.3 目标优先级一致；非目标算术类（D）最低，因其无 panic 消除价值；
2. **类内**：按谓词在源码中的**静态出现序**（先出现先保留）；
3. **tie-break**：同一类、同一出现位点的多谓词（如 `requires x > 0 && y > 0`），按所涉变量的源码声明序。

**归类确定性**：每个谓词按其**句法形态 / 来源引理**唯一归入一类——涉 sum-type 变体引理（`Optional` 的 `is_some`/`is_none`/`match Some|None`、`Result` 的 `is_ok`/`is_err`/`match Ok|错误侧`）者归 A；涉容器 `length()`/`N`/`is_empty()` + 索引者归 B；涉通道容量内省者归 C；其余算术 / 等式 / 比较谓词归 D。归类是谓词句法形态的确定函数（不依赖运行期、不依赖 §21 调度），故任一谓词在全序中**有且仅有**一个可比较位置。

该全序**跨编译、跨机器一致**（纯静态、不依赖 §21 work-stealing 调度序），保证降级决策确定（§10.3）。被丢弃谓词所涉 refinement 事实退化为运行期断言（§4.4）。

---

## 7. subtyping 立场：refinement 是流敏感事实，非 nominal subtype

### 7.1 决断（keystone）

**refinement 是 refinement 环境 `Γ` 中的流敏感事实，不是 nominal subtype。**

即 `o: Optional<int>` 经 `if o.is_some()` 窄化后，`o` 的**静态类型仍是 `Optional<int>`**（不是某个 `Some<int>` 子类型）；只是 `Γ[o]` 多了一条「`is_some()` 成立」的 fact。这是**流敏感事实**，随控制流而生灭（出 `if` 块即合并/丢失），**非**类型系统的新子类型关系。

### 7.2 与 §86 #9 nominal 不变性的相容

§86 #9 line 3283 决议：「泛型不变性（invariance）：`List<UserId>` 与 `List<int>` **无子类型关系**（nominal）。」Tier 2 的 refinement **严格遵守**：

- **不引入子类型**：`List<Some<int>>`（假想的「精炼类型」）**不存在**；`is_some()` 后的 `o` 仍是 `Optional<int>`，只是带 fact。
- **不违反不变性**：`List<Optional<int>>` 不会因元素 `is_some()` 而变成 `List<Some<int>>`（容器类型不变，§86 #9）。
- **精炼是「向下」的事实，不是「向上」的子类型**：fact 缩小变量的合法取值域，但**不改变**其名义类型——这正是「refinement」一词的本义（refine = 精炼取值域，非重塑类型）。

### 7.3 与 [RFC 0004](./0004-smt-sidecar.md) Tier 3 立场对齐

[RFC 0004](./0004-smt-sidecar.md) 把 SMT 证成的事实也定位为「证明事实」而非子类型（line 36「callee 的 `ensures` 后置条件成为调用点的一等、可机械传播的**假设**」——假设 = fact，非 subtype）。Tier 2 与 Tier 3 **同此立场**：refinement/proof 都是**事实层**，nominal 类型层不变。这保证 Tier 2→Tier 3 升级路径**无类型系统断层**（v0.3 的 refinement fact 可被 v0.3+ 的 Tier 3 直接消费，无需「子类型转换」）。

### 7.4 与 dependent types 的明确距离（研究 §4 #1）

研究 §4 #1 line 50：「排除全 dependent types——Idris/Agda/ATS/F*/Spec# 全 niche 或被砍。原 Tier 2.4『refinement 模拟 dependent』明确收窄为**仅 decidable 片段**。」本 RFC **严守**：

- **不**做「类型依赖值」（dependent type `Vec(n)` 把 n 编进类型）——那是全 dependent，停止线外。
- **只**做「分析依赖值」（refinement 环境 `Γ` 记录值的事实，类型不变）——decidable，停止线内。

`Array<T, N>`（§15.9）的 `N` 是 **const 值参数**（编译期常量 `const N: int`，§86 #3 line 3277 / §27 line 1509 文法二分 `generic_param := ident | "const" ident ":" type`——`T` 是 type 形参、`N` 是 const 值形参），**非** dependent type（`N` 在编译期完全确定、非运行期值进类型，故类型 `Array<T,N>` 编译期完全确定）。Tier 2 用 `N` 作 bounds（`i < N`）是 const 折叠，非 dependent narrowing。

---

## 8. ensures↔constraint 桥：跨函数机械传播（DAFNYCOMP gap-closer）

### 8.1 设计指令（研究 §4 #4 核心）

研究 §4 #4 line 53：「跨函数契约机械传播——让 callee 的 postcondition 成一等公民、可机器传递（refinement / capability types），而非每处调用点重新断言。这是堵 **DAFNYCOMP 3.69%** 组合性 gap 的**核心设计指令**。」

Tier 2 兑现此指令的 **decidable pure-fn 子集**（v0.3 仅覆盖 `pure fn` 的 `value`/`old(arg)` ensures 传播，§8.3；mutating 契约推迟 v0.4。全集由 [RFC 0004](./0004-smt-sidecar.md) Tier 3 兑现）：

### 8.2 intra-procedural 面：`ensures` → 出口 refinement fact

函数 `f` 的 `ensures`（§20）在函数出口确立一个 refinement fact。Tier 2 在 `f` 体内做 intra-procedural 分析时，**验证** `Γ_exit` 蕴含 `ensures`（§5.1）；若可静态证伪 → AIL5004 `contract-ensures-static-reject`（§9.1，与 `requires` 静态拒收的 AIL5001 对称）。

> **`value` 在 `ensures` 中的语义（v0.3 扩展 §92 #4）**：本 RFC 的 `ensures` 示例（如 `ensures { value == 2 * old(x) }`）假定 `value` 为**函数返回值的魔法只读绑定**——这是 v0.3 契约语义对 §92 #4 line 3387 `value` 绑定（冻结定义为「constraint 谓词语言中被约束的值」）的**语义扩展**（扩到 `ensures` 块：`value` = 返回值）。**不增关键字、不增文法产生式**（`value` 非 56 关键字 §9、仅扩魔法绑定语义到 `ensures`）。若 v0.3 契约 Tier 1c（[RFC 0002](./0002-contracts.md)）Implemented 阶段采用不同返回值绑定约定（如显式 `return`/`result` 绑定），本 RFC 示例与 §8.3 规则 2 须同步调整——属实现期同步、非设计冲突。
>
> **名字解析优先级（钉死，消歧同名形参）**：`ensures` 块中的 `value` **恒为返回值魔法只读绑定**，**shadow** 同名形参 / 局部——即 `fn f(value: int) -> int ensures { value > 0 } { … }` 中 `ensures` 的 `value` 解析为**返回值绑定**（§8.3 规则 2 传播），**不**解析为形参 `value`。`value` 非 56 关键字（§9），可作合法形参名（§27 `param := ident …`），而 §20 line 982-984 / [RFC 0002](./0002-contracts.md) line 66 已确立 `ensures` 按名直引形参——若无此优先级条款，同名形参 `value` 会使 `ensures` 的 `value` 在「形参（§8.3 裸形参→降级不传播）」与「返回值绑定（§8.3 规则 2→传播）」间歧义、实现者无从决断。本 RFC 显式钉死：ensures 中 `value` 恒为返回值绑定（与 constraint 块 `value` 一致、无歧义），同名形参须以别名或限定方式在 `ensures` 中引用（v0.3 不提供该机制则该形参在 ensures 内不可按名直引、降级）。

> **`old(arg)` 的 intra-procedural 解析（钉死，防 shadow 形参误证）**：intra-procedural 验证 `Γ_exit` 蕴含 `ensures` 时，`ensures` 中的 `old(arg)`（v0.3 适用范围允许 `old(裸形参)`，§8.3）解析为 `arg` 的 **SSA 入口值**（`x_0`——函数入口 `Γ₀` 处该形参的版本），**非**当前 `Γ[arg]`。若函数体内形参被 shadow（`let x = 0` shadow 形参 `x`），`old(x)` 仍 = 入口值 `x_0`（≠ shadow 后的当前值 `0`）；若 Tier 2 无法追踪入口值（复杂控制流 / 非 SSA 表示），该 `ensures` 的 intra 验证**降级为 inconclusive**（保留运行期 AIL7009 断言），**绝不**把 `old(arg)` 替换为当前 `Γ[arg]`——否则验证的是错误条件（如 `ensures { value == old(x) }` 在 `let x = 0; return x` 下误判 `0 == 0` 成立、漏 AIL5004，下游 caller 据 false fact 传播 → `--unchecked` elide 检查 → 内存不安全）。与 §8.3(c)「Γ 不持历史快照」一致：inter-procedural 传播时 `old(arg)` 经规则 1 代入实参（caller 侧），intra-procedural 验证时 `old(arg)` 代入 SSA 入口版本（callee 侧 `Γ₀`）。

```ail
pure fn double(x: int) -> int
    ensures { value == 2 * old(x) }
{
    return x + x        // Γ_exit: return == x + x; 验证 (x+x) == 2*x ✓（linear，常量乘）
}
```

### 8.3 inter-procedural 面：caller 消费 callee 的 `ensures`

调用 `f` 的 caller，在调用点**机械地**获得 `f` 的 `ensures` 作为 refinement fact（**无需 caller 重写断言**）：

```ail
fn use_double(y: int) -> int {
    let z = double(y)           // 调用点：Γ 获得 z 的 ensures fact「z == 2*y」
    if z > 0 {                  // Γ narrowed: z ∈ (0, +∞)；fact「z == 2*y」持留 Γ（仅示意 ensures 传播，**非主张**分析器自动从 z>0 ∧ z==2*y 关系导出 y>0——区间域非关系型、y>0 不在 §4.2 谓词基 P，§4.2/§6.5）
        return y                // 安全（若 return int，y 在界）
    }
    return 0
}
```

**传播规则**（decidable，无 SMT）：

1. callee `f` 的 `ensures` 表达式中的 `old(arg)` → caller 侧对应**实参**；
2. `ensures` 中的 `value`（**返回值绑定**，§8.2 注）→ caller 侧**接收变量**（`z`）；**若函数含名为 `value` 的形参，`ensures` 中 `value` 仍按返回值绑定解析、不按形参**（§8.2 名字解析优先级——shadow 同名形参）；
3. 代入后得到 caller `Γ` 的新 fact（须落入 §4.2 可判定片段，否则该 `ensures` 不传播——降级）。

**传播 fact 的 provenance（soundness gate，MUST）**：经规则 1-3 传播至 caller `Γ` 的 ensures fact 分两类，须在 `Γ` 中区分标记（**不得混同**）：
- **proved fact**：callee 的 `ensures` 经 §8.2 intra-procedural 验证成功（`Γ_exit ⊨ ensures` 成立，即 Tier 2 已静态证成）。**仅** proved fact 可作为 `--unchecked` elide 的依据（§6.2）。
- **assumed fact**：callee 的 `ensures` 经 §8.2 验证 inconclusive（既未证成也未证伪，保留运行期 AIL7009 断言，§9.1）。assumed fact 仍传播进 caller `Γ`（供 narrowing 提升精度），但**不得单独**作为 `--unchecked` elide 依据——其健全性依赖 callee 运行期 AIL7009 检查保留。
- 证伪（refuted，AIL5004 Error）的 `ensures` **不传播**（callee 已编译期拒收）。

此 proved/assumed 区分与 [RFC 0004](./0004-smt-sidecar.md) §5 line 155 的 gate 对齐（「若 callee VC 未达 proved…则其 ensures 不可作 caller 的可靠假设」）——Tier 2（decidable 子集）与 Tier 3（全集）持**一致的 proved/assumed 信任模型**，消除两 Draft RFC 的信任模型不一致。

**v0.3 适用范围（soundness 边界）**：规则 1-2 **仅覆盖 `pure fn` 且其 `ensures` 仅引用 `value`（返回值）+ `old(arg)`（形参快照）的契约**。**不**在 v0.3 传播范围的 `ensures` 形状（一律降级、**不**传播，保守）：(a) **后态字段访问** `account.balance`（既非 `old()` 也非 `value`，无代入规则）；(b) **裸形参引用** `amount`（不在 `old()` 内，无规则）；(c) **`old(字段)`** `old(account.balance)`（`old()` 作用于字段访问而非裸形参，且需调用前历史快照，而 §5.1 `Γ` 只跟踪当前值、**不**持历史快照）。典范 **mutating 契约**——§20 line 977-983 `withdraw(account: borrow_mut Account, amount: int) ensures { account.balance == old(account.balance) - amount }`（含后态字段 + 裸形参 + `old(字段)` 三项）——**不**在 v0.3 inter-procedural 传播范围，推迟 v0.4（与 §12 #2 struct `invariant` 同期——后态字段追踪需 invariant 语法支撑）。**实现者按规则 1-2 字面落地时，遇上述未覆盖名字须静默降级（不传播），绝不**按 caller 侧同名变量解析（否则 unsound）。

### 8.4 传播边界（与 RFC 0002 §6 / §10 协调）

- **数据来源**：callee 的 `ensures` 已由 [RFC 0002](./0002-contracts.md) §6 line 125/128「备料不传播」结构化进 `.ailmeta`（`contracts.ensures[].expr` + `olds[]`）。Tier 2 **消费**这批数据做 decidable 传播——兑现 RFC 0002 §6 的「备料」承诺（RFC 0002 备料、Tier 2 传播 decidable 子集、Tier 3 传播全集）。
- **传播深度有界**（§4.5）：≤ 3 层。超深 → 截断（深处 callee 的 `ensures` 不传播，保守降级）。
- **trait 方法 / interface 方法 `ensures`**：[RFC 0002](./0002-contracts.md) §10#7 line 173 + §7 #1 line 137 把 trait 方法（含 trait 体内默认 `fn`）契约的 `.ailmeta` 输出推迟 v0.4（`sigs[]` 表示模型未定，**非** `functions[]`）。**故 Tier 2 的 inter-procedural 传播在 v0.3 仅消费 `.ailmeta` `functions[]` 条目**——即自由函数 + struct 体内联 `fn` 方法（RFC 0002 §7 #1 IN）；**trait 方法（含默认体，无论经 trait bound 编译期单态化静态分派、§86 #10）与 interface（运行期 dyn 派发）均不在 v0.3 传播范围**（契约数据不在 `functions[]`、查无果即降级），待 v0.4 `sigs[]` 契约表示明确后扩展。**以数据可得性（`functions[]` 在/不在）划界，而非分派方式**——§86 #10 下 `trait` 是编译期单态化（非 dyn），故旧措辞「trait dyn 派发」属用词不精确（trait 在 v0.2.1 无 dyn 派发），纠正为「trait 方法契约未序列化进 `functions[]`」。这是诚实边界（同 §6.3 capacity 推迟先例）。
- **`old()` 处理**：`ensures` 的 `old()` 在传播时按 §8.3 规则 1 代入实参——这是**只读快照**（§20 line 990「`old(e)` 为**调用前快照**」、§85 #5 line 3260——快照语义的权威出处；§92 #4 line 3387 仅在约束谓词语言中**禁用** `old()`、未定义其快照语义），不涉及副作用。Tier 2 **不**处理 `ensures` 内超出 §4.2 片段的构造（如非线性）——降级。

### 8.5 与 Tier 3 传播的关系

[RFC 0004](./0004-smt-sidecar.md) §5 line 157「这正是 RFC 0002 §6『备料不传播』推迟的传播逻辑……Tier 3 消费它做机械传播。」Tier 2 与 Tier 3 **都**消费 RFC 0002 的 `ensures` 数据做传播，区别：

- **Tier 2 传播**：decidable 子集（linear arith + 引理），always-on，在 ail-checker 内，产出编译诊断 + refinement fact。
- **Tier 3 传播**：全集（任意算术 + 量词），opt-in side-car，产出 `.ailmeta.verify` 证明。

两者**不冲突**：Tier 2 **已证（proved）** 的 fact 是 Tier 3 的**已知前提**（Tier 3 可直接采信，或重证以自包含——实现自由，§3.3）；Tier 2 **inconclusive（assumed）** 的 ensures 不进 Tier 3 前提（由 Tier 3 自行判定，或保留运行期 AIL7009）。此与 [RFC 0004](./0004-smt-sidecar.md) §5 line 155 的「callee VC 须证毕方可作可靠假设」gate 一致——两 Draft RFC 持统一的 proved/assumed 信任模型。

---

## 9. 用户可见表面（RFC 0008 协调 + panic-path elision + 无新 `.ailmeta` 字段）

### 9.1 激活 RFC 0008 预留码（核心交付）

[RFC 0008](./0008-diagnostics-taskhandle.md) line 151 明确登记：

> `AIL5001 contract-requires-static-reject`（**预留码**——`requires` 静态可证伪编译期拒收，**激活须待 Tier 2 decidable refinement**；v0.2 `requires` 为纯运行期断言 §20 / §83 #3，运行期违约落 AIL7008，故 Tier 2 落地前不触发——占位登记、为 Tier 2 预留稳定 slug）
>
> *（引用经简化：[RFC 0008](./0008-diagnostics-taskhandle.md) line 151 原文此处作「激活须待 [RFC 0002](./0002-contracts.md) Tier 2 decidable refinement」——该「[RFC 0002]」为陈旧误挂〔「Tier 2 decidable refinement」实属本 RFC 0010，非 Tier 1c 契约 RFC 0002〕，原文（line 151 / line 159 两处）及订正见 §10.4。）*

**本 RFC 即其激活者**。Tier 2 落地后：

| RFC 0008 码 | line | v0.2.1 状态 | Tier 2 落地后 |
|---|---|---|---|
| `AIL5001 contract-requires-static-reject` | 151 | 预留（不触发） | **激活**：Tier 2 静态证伪 `requires` 时编译期 Error（如调用点实参已知违反 `requires x >= 0`） |
| `AIL5002 constraint-bound-check` | 151 | 已有（编译期字面量检查 §15.4 line 546） | **增强**：从字面量扩展到流敏感变量/表达式（Tier 2 narrowing 提供） |
| **`AIL5004 contract-ensures-static-reject`（本 RFC 提议新增）** | — | 未登记 | **提议新增**：与 AIL5001 对称——Tier 2 静态证伪 `ensures`（函数体必违反 postcondition）时编译期 Error（如 `fn f() ensures { value > 0 } { return -1 }`）。与运行期 `ensures` 违约 AIL7009（§20）互补（AIL5004=编译期静态证伪拒收 / AIL7009=运行期实际违约，对称于 AIL5001/AIL7008）。须在 [RFC 0008](./0008-diagnostics-taskhandle.md) Implemented 阶段登记此码（§10.4 协调）。 |
| `AIL7003 index-out-of-bounds` | 153 | 运行期 panic | 运行期 panic（保留），但 Tier 2 证在界时发 `Note`（§6.2） |
| `AIL7004 constraint-violation-runtime` | 153 | 运行期 panic（`T(expr)` 构造违约 §15.4） | 不变（Tier 2 不改运行期行为，仅静态证明不触发） |
| `AIL7008 contract-requires-violation-runtime` | 153 | 运行期 panic（§20 `requires` 运行期违约） | 不变（与 AIL5001 互补：AIL5001=编译期静态证伪拒收、AIL7008=运行期实际违约） |
| `AIL7009 contract-ensures-violation-runtime` | 153 | 运行期 panic（§20 `ensures` 运行期违约） | 不变（与 AIL5004 互补：AIL5004=编译期静态证伪拒收、AIL7009=运行期实际违约） |

> **AIL5001 与 AIL7008 的精确区分**（RFC 0008 line 151 已埋的伏笔）：`requires` 违约有两种检出——(a) **编译期静态可证伪**（Tier 2 证明调用必违反 `requires`）→ AIL5001 Error，编译失败；(b) **运行期实际违约**（Tier 2 证不出，保留运行期断言，运行时真的违反）→ AIL7008 panic。Tier 2 使 (a) 成为可能，**不**取代 (b)。这正是 RFC 0008 预留 AIL5001 的设计意图。
>
> **AIL5004 与 AIL7009 的精确区分**（对称设计）：`ensures` 违约亦有两种检出——(a) **编译期静态可证伪**（Tier 2 证明函数体必违反 `ensures`）→ AIL5004 Error，编译失败；(b) **运行期实际违约**（Tier 2 证不出，运行时真的违反）→ AIL7009 panic。与 AIL5001/AIL7008 对称。

### 9.2 panic-path elision 与诊断

- **bounds**（§6.2）：Tier 2 证在界 → `Note`「index proven in-bounds」（`--explain-refinement` 显示）；`--unchecked` opt-in elide 运行期检查。
- **nullness**（§6.1）：Tier 2 证 `is_some()` → `.unwrap()` 安全（`Note`）；`--unchecked` 可 elide unwrap 检查。
- **降级**（§4.4）：Tier 2 证不出 → 静默保留运行期检查（`--explain-refinement` 显示「refinement inconclusive, runtime check retained」）。

**绝不**：Tier 2 静态证伪时发假阳性 Error（除非真可证伪，AIL5001）；**绝不**在证不出时去掉运行期安全网。

### 9.3 无新 `.ailmeta` 字段（refinement = 分析层产物）

**决断**：Tier 2 的 refinement 事实**不**进 `.ailmeta` 作为新字段。理由：

1. **refinement 是派生分析**（类似 borrow checking 的「此处借用安全」——borrow 事实不进 `.ailmeta`），非源码意图。`.ailmeta` 承载源码意图（`contracts`/`constraint`/`examples`/`properties`），refinement 从这些**派生**。
2. **可重派生**：Tier 3（[RFC 0004](./0004-smt-sidecar.md)）或下游工具可从 `contracts` + `constraint` + 源码**重新**跑 Tier 2 分析得到相同 fact——无需 `.ailmeta` 持久化。
3. **避免 schema 碎片化**：[RFC 0002](./0002-contracts.md) §2 #3 line 39 已把 `properties[]` 列入共享 schema bump 的未来项（本文称 schema bump rider）；再加 `refinements[]` 会碎片化。Tier 2 复用既有 `contracts`/`constraint` 字段，**零 schema bump**。
4. **AI 可见性经诊断**：Tier 2 的 fact 对 AI 的可见性经 **RFC 0008 结构化诊断**（`Note`/`Hint` + `--explain-refinement`），而非 `.ailmeta` 字段——这更符合「诊断一等公民」（研究 §6④）。

> **备选（v0.4+，非本 RFC）**：若未来需要 `.ailmeta` 持久化 refinement fact（如供 IDE 实时显示「此处已证安全」而无需重跑分析），可在 v0.4 引入可选 `refinements` 字段（与 [RFC 0002](./0002-contracts.md) §9 alt A 规范化 AST 同期评估）。**本 RFC 不引入**，留 §12 #1。

### 9.4 与 RFC 0008 诊断协议的接口

Tier 2 产出的诊断经 RFC 0008 `Diagnostic` 协议（5 级 severity + `DiagnosticCode` + `related` + `suggestion`）。**每条诊断必携带 `DiagnosticCode`**——RFC 0008 §4.1 `code: DiagnosticCode` 为**非 Optional** 字段、§5「每个诊断携带稳定 DiagnosticCode」为契约（Error/Warning/Note/Hint/Help 任一 severity 均然，AI 按 slug 匹配）：

- `AIL5001 contract-requires-static-reject`：severity `Error`，`suggestion` = 机器可应用补丁（如「调用点实参违反 `requires`，建议加 guard 或修正实参」）。
- `AIL5002 constraint-bound-check`：severity `Error`（编译期约束 bound 违反）。
- `AIL5004 contract-ensures-static-reject`（**本 RFC 提议新增**）：severity `Error`（`ensures` 静态证伪编译期拒收），`suggestion` = 机器可应用补丁（如「函数体违反 `ensures`，建议修正返回逻辑或放松 `ensures`」）。
- `AIL5005 refinement-proven`（**本 RFC 提议新增**）：severity `Note`（bounds/nullness 静态证成——「此处运行期检查已静态证不必要 / 安全」），`--explain-refinement` 显示；message 模板携带具体目标（nullness / bounds）。
- `AIL5006 refinement-inconclusive`（**本 RFC 提议新增**）：severity `Hint`（降级——Tier 2 证不出、运行期检查保留，「refinement inconclusive, runtime check retained」），`--explain-refinement` 显示。

`DiagnosticCode` slug 跨版本稳定（RFC 0008 §5.2：一经发布不得改名 / 改义）。Tier 2 复用 RFC 0008 已登记的 `contract-requires-static-reject`（AIL5001）/ `constraint-bound-check`（AIL5002）；**提议新增三个 slug**（须在 [RFC 0008](./0008-diagnostics-taskhandle.md) Implemented 阶段登记，§10.4 协调）：

| 码 | slug | category | default_severity | 触发 |
|---|---|---|---|---|
| AIL5004 | `contract-ensures-static-reject` | `Contract` | `Error` | `ensures` 静态证伪编译期拒收（§9.1） |
| AIL5005 | `refinement-proven` | `Contract` | `Note` | bounds/nullness 静态证成（§9.2，`--explain-refinement`） |
| AIL5006 | `refinement-inconclusive` | `Contract` | `Hint` | 降级——证不出、保留运行期检查（§4.4/§9.2，`--explain-refinement`） |

> **为何 Note / Hint 亦须分配 code**：RFC 0008 §4.1 `Diagnostic.code` 非 Optional、§5「每诊断一稳定 code」为契约——Error/Warning/Note/Hint/Help 任一 severity 的 `Diagnostic` 必携带稳定 `code` + `category`。若降级 `Hint` / proven `Note` 不分配 slug，实现者构造该 `Diagnostic` 时 `code` 字段无值可填：留空违 §4.1 非 Optional；挪用 AIL5001/5002/5004 则 severity 与语义均不符（三者皆 `Error` 级——静态拒收 / bound 违反），且违 §5.2「slug 不得改义」、令 AI 按 slug 匹配时把「证不出 / 已证安全」误读为「编译失败」。故 AIL5005/5006 是这两类非 Error 诊断的**必填 code**，闭合 RFC 0008 诊断协议的完备性。除此之外不新增 slug。

---

## 10. 跨 RFC 边界协调

### 10.1 RFC 0002（契约 Tier 1c）

| RFC 0002 位置 | 协调点 | 本 RFC 立场 |
|---|---|---|
| §6 line 125/128（备料不传播） | `ensures`/`old()` 结构化进 `.ailmeta` | Tier 2 **消费**这批数据做 decidable 传播（§8.4）——兑现「备料」承诺的 decidable 子集 |
| §9 line 158（alt A 规范化 AST 推迟 Tier 3） | 契约表达式 = 原始字符串 | Tier 2 **解析**这些字符串为内部 refinement AST（编译器内部，不进 `.ailmeta`）；规范化 AST 表示留 Tier 3（与本 RFC §9.3「无新字段」一致） |
| §7#4 line 143（`invariant` 不引入，v0.4 推迟） | struct 不变式 | **本 RFC 不引入 `invariant`**。struct 字段间的 refinement（如 `struct { lo, hi }` 的 `lo <= hi`）在 v0.3 **不**支持（需 `invariant` 语法，v0.4）。Tier 2 v0.3 仅支持**单变量** refinement（nullness/bounds/capacity 单变量 fact）。**显式覆盖**：若实现者认为 struct 不变式可不经 `invariant` 语法实现，须先回此 RFC 升级（不可擅自扩 v0.3 范围）。 |
| §10#7 line 173（trait 契约传播 v0.4） | trait/interface 方法 `ensures` | Tier 2 inter-procedural 传播 v0.3 **仅消费 `functions[]`**（自由函数 + struct 方法）；trait 方法（含默认，§86 #10 单态化静态分派）与 interface（dyn 派发）契约未序列化进 `functions[]`、不在 v0.3 范围（§8.4）——与 RFC 0002 §10#7/§7 #1 同期 v0.4 |
| §10#3 line 169（契约→PBT 推导） | `ensures`→PBT 属性 | 正交：RFC 0003（PBT）经验检查 `ensures`、Tier 2 静态证 decidable 子集——同源 `ensures`、不同消费者（经验 vs decidable 静态） |

### 10.2 RFC 0004（Tier 3 SMT side-car）

- **正交**（§3.3）：Tier 2 decidable 子集 always-on、Tier 3 全集 opt-in。
- **消费关系**（§3.3、§8.5）：Tier 2 的 fact 可作 Tier 3 已知前提（实现自由，本 RFC 不强制）。
- **不冲突保证**：Tier 2 严守 §86 #9（refinement 非 subtype，§7），与 Tier 3 同立场（[RFC 0004](./0004-smt-sidecar.md) line 36「假设 = fact」）——无类型系统断层。
- **分离公理反向**（§2 #5）：Tier 2 诊断参与编译成败（AIL5001 Error），Tier 3 验证独立于编译——两者**不共享**退出语义。

### 10.3 RFC 0007（确定性批）

RFC 0007 把 Map 迭代序等标为「显式 unspecified」、求值序「defined」。Tier 2 的 refinement 分析**确定性**：

- 抽象解释/谓词抽象/不动点迭代**结果确定**（同输入 → 同 refinement fact，跨编译、跨机器）——符合 RFC 0007 确定性主题。
- 降级决策（§4.4）**确定**（同片段外谓词集 → 同降级，无随机/启发式）。
- `--explain-refinement` 诊断输出**确定**（同分析 → 同 Note 集）。

> **无 unspecified 引入**：Tier 2 不引入新的 unspecified 行为（不像 Map 迭代序）——分析预算（§4.5 `n`/`k`/`depth` + §4.3 `INLINE_BODY_BUDGET`）均为**固定常量**（v0.3 首版值，**非** impl-defined），故同输入 → 同 refinement fact 跨编译、跨机器一致。refinement fact 是确定的数学事实（证成或证不成）。

### 10.4 RFC 0008（诊断 + 错误码 + TaskHandle）

- **激活预留码**（§9.1）：AIL5001（requires 静态拒收）/AIL5002；**提议新增** AIL5004（ensures 静态拒收，须 RFC 0008 Implemented 阶段登记）。
- **诊断协议**（§9.4）：经 RFC 0008 `Diagnostic` 5 级 severity + suggestion。
- **panic 码不变**（§9.1）：AIL7003/7004/7008 运行期行为不变，Tier 2 仅静态证明不触发。
- **RFC 0008 line 151 / 159 交叉引用修正**：RFC 0008 原文「激活须待 [RFC 0002](./0002-contracts.md) Tier 2 decidable refinement」**出现两次**——line 151（§5.1 编号空间表 AIL5xxx 行）与 line 159（§5.1 段边界不变量首条，原文多「落地」二字：「激活须待 [RFC 0002] Tier 2 decidable refinement 落地」）。此处「RFC 0002」为 **Tier 1c 契约 RFC**，而「Tier 2 decidable refinement」是**本 RFC 0010**。本 RFC 明确：**RFC 0008 AIL5001 的激活者 = RFC 0010**（非 RFC 0002）。建议 RFC 0008 Implemented 阶段把**两处**交叉引用从「RFC 0002 Tier 2」更正为「RFC 0010 Tier 2」**并登记 AIL5004 `contract-ensures-static-reject` + AIL5005 `refinement-proven` + AIL5006 `refinement-inconclusive`**（§9.1/§9.4 提议新增三码，category=`Contract`、default_severity=`Error`/`Note`/`Hint`，与 AIL5001 对称 / 补 Note·Hint 非空 `code`）（属 RFC 0008 文本订正 + 码表扩充，非 Tier 2 语义变更）。

### 10.5 RFC 0005（规范治理 / RFC2119）

- Tier 2 的 normative 断言（「shall 维护 refinement 环境」「shall 在片段外降级」）用 RFC 0005 §4 RFC2119 关键词（MUST/SHALL/MAY，中文映射：必须/不得/应/可以）。
- Tier 2 的行为四分法（RFC 0005 §6）：refinement 证成 = defined 行为；降级 = defined 行为（保守放弃）；**无 undefined/unspecified**（确定性，§10.3）。
- **`--unchecked` / `--explain-refinement` 为独立 CLI flag，与 build profile（[RFC 0005](./0005-spec-governance.md) §7 / [RFC 0007](./0007-determinism-batch.md) §9）正交——不进 `ail.toml [profile.*]`**（RFC 0007 §9 把 profile schema 锁定为 `opt-level`/`overflow-checks` 等键、边界检查无条件；`--unchecked` 是 per-invocation CLI 开关，**不**修改 profile schema、**不**与「边界检查无条件」冲突——它仅在 Tier 2 已 decidable 证安全时 elide 对应运行期检查，是优化非语义变更）。**正交性成立的前提**：§4.2 整数转移函数 wrapping-sound——Tier 2 证明 over-approximate §15.1 release 回绕语义（潜在溢出 widen 至 ⊤），故同一证明在 release（回绕）与 debug（溢出 panic、non-panic 路径）profile 下**均 sound**，`--unchecked` 的 elide 决策不随 profile 翻转（若转移函数误用数学无界整数语义则正交性破灭：release 下 false proof → unsound）。

### 10.6 RFC 0006（形式化层 + 名字解析）

- Tier 2 消费的名字解析结果（RFC 0006）：变量/字段/方法名解析为 refinement 环境的 key。
- `<` 消歧（RFC 0006 方案 B turbofish）：`arr.length() < n` 中的 `<` 是比较运算符（refinement 谓词），非泛型——Tier 2 依赖 RFC 0006 的 `<` 消歧正确识别比较。
- context keyword `constraint`（§9 line 393）：RFC 0006 确认其词法层产 `Ident`、parser 按位置识别——Tier 2 复用此（§2 #1）。

---

## 11. 停止规则合规性论证（研究 §2 黄金）

研究 §2 line 20-28 停止规则三条任一满足即停。Tier 2 合规论证：

| 停止规则 | Tier 2 是否触发 | 论证 |
|---|---|---|
| **#1 验证时间超多项式** | **否** | §4.5 有界性：每函数 O(k·V·E·2^n)，k=O(`|fn|`)、V=O(`|fn|`)、E=O(`|fn|`)、n≤16 ⇒ O(`|fn|`³)，**多项式（立方）于函数大小**——多项式仍在停止线内。**多项式成立前提**（区分两类）：① `n`/`depth`/`INLINE_BODY_BUDGET` 须为**编译器版本固定常数帽**（**非 `|fn|` 的函数**——`n` 因 `2^n` 指数敏感尤须固定：若把 `n` 设为 `|fn|` 的函数则 `2^n` 变指数、多项式论证崩塌；`depth`/`INLINE_BODY_BUDGET` 同理须固定常数）；② `k` 须为 `|fn|` 的**线性函数**（`k = O(|fn|)`、帽值系数 4 为编译器版本固定——与 §4.5 row 2「`k ≤ 4·|CFG_nodes|`」一致；`k` **不**须为常数，乘进 `k·V·E·2^n` 仅多一个 `|fn|` 因子、仍得 `O(|fn|`³`)`）。两者（系数与帽值）均为**非 impl-defined、非 per-build/per-impl 配置项**（§4.5 钉死为固定值、见 §10.3）；§4.5 降级机制确保每函数 `n ≤ 帽值`、`k ≤ 4·|CFG|`，**帽值/系数本身的变更须经 RFC 重新评估本节停止规则合规**。 |
| **#2 依赖启发式 solver（SMT 漂移）** | **否** | §4.2 判定 = 抽象解释 + 谓词抽象 + 有界不动点，**纯 syntactic**，无 solver 调用、无「unknown」、无启发式。降级（§4.4）是确定的保守放弃，非启发式猜测。 |
| **#3 标注:代码 > 1:1** | **否** | §2 #4 Flux 式 ~0% 标注：控制流窄化**自动**派生（用户无须写 refinement 注解）；用户既有的 `constraint`/`requires`/`ensures`（v0.2.1 已有）被免费提升。**零新增标注负担**。 |

> **结论**：Tier 2 停在停止线**内**（三条均不触发），故可（且应）always-on 烤进核心编译器。这与 Tier 3（[RFC 0004](./0004-smt-sidecar.md)）「正因为跨线才必须 opt-in」形成镜像——两者由停止规则**严格分界**。

**反例防护**（防止实现者无意越线）：

- 若实现者想加「非线性算术 narrowing」→ 触发 #1（超多项式）→ **禁止**，留 Tier 3。
- 若实现者想「调 z3 辅助」→ 触发 #2（启发式 solver）→ **禁止**，留 Tier 3。
- 若实现者想「要求用户写 `refine` 注解」→ 触发 #3（标注膨胀）→ **禁止**，refinement 须自动派生。

这三条防护是 Tier 2 实现的**硬约束**，违之即破坏停止规则、须回 RFC 重新评估。

---

## 12. 备选 / 未决（v0.4+）

1. **`.ailmeta` 持久化 refinement fact**（§9.3 备选）：v0.4 评估是否引入可选 `refinements` 字段（供 IDE 实时显示）。**本 RFC 不引入**。
2. **struct `invariant`**（§10.1 协调 RFC 0002 §7#4 line 143——`invariant` 不引入、留 v0.4）：struct 字段间 refinement（`lo <= hi`）需 `invariant` 语法，v0.4。Tier 2 v0.3 仅单变量。
3. **trait/interface 方法契约传播**（§8.4 协调 RFC 0002 §10#7/§7 #1）：trait 方法（含默认，§86 #10 单态化）与 interface（dyn）契约未序列化进 `functions[]`、不在 v0.3 范围；待 v0.4 `sigs[]` 契约表示明确。
4. **capacity 目标完整实现**（§6.3）：v0.3.1+（v0.3 首版可仅 nullness + bounds）。
5. **refinement fact 缓存**（§4.3）：`(fn, arg_refinements)` 键缓存，v0.3.1+ 优化。
6. **用户自定义引理方法白名单扩展**（§6.4）：随 std 成熟，v0.3.1+ 扩白名单（但不允许用户自定义 refinement 方法语法）。
7. **跨 crate 传播**：v0.3 inter-procedural 传播限于 crate 内（或 public fn 跨 crate 经 `.ailmeta` `ensures`）；完整跨 crate 传播（含 private）待评估。

---

## 13. 非目标

1. **不**做完整 refinement 证明（任意算术 + SMT）——那是 [RFC 0004](./0004-smt-sidecar.md) Tier 3。
2. **不**引入 dependent types（研究 §4 #1 排除）——`Vec(n)` 式值依赖类型**不做**。
3. **不**引入 nominal subtyping（§86 #9）——refinement 是 fact 非 subtype。
4. **不**引入新关键字 / 新文法产生式（§2 #1/#2）。
5. **不**改变运行期 panic 语义（AIL7003/7004/7008 行为不变，§9.1）——Tier 2 仅静态证明不触发。
6. **不**默认 elide 运行期检查（§6.2 defense-in-depth）——elide 是 `--unchecked` opt-in。
7. **不**处理浮点 refinement（§4.2 ❌，IEEE 754 非线性 + NaN）。
8. **不**处理数组元素内容推理（`arr[i]` 的值，i 非常量）——留 Tier 3。
9. **不**在 Phase 1 所有权子集阶段启用（§14）——Phase 2 ail-checker 落地后部分启用、Phase 3 完整启用。
10. **不**引入 `invariant` 关键字（§10.1 协调 RFC 0002 §7#4 line 143——`invariant` 不引入、留 v0.4）。
11. **不**覆盖 trait/interface 方法（契约未序列化进 `functions[]`）的 inter-procedural 传播——含 trait 默认方法经单态化静态分派调用（§86 #10）、interface dyn 派发调用（§8.4，v0.4）。

---

## 14. 实现阶段（ail-checker Phase 3+）

§80 Phase 路线（[AILANG.md](../AILANG.md) §80/§81）：

- **Phase 1**（当前启动，[RFC 0010 同期]）：lexer/parser/AST/基础类型/函数/struct/最小 LLVM/所有权子集（move/UAM）。**Tier 2 不启用**（无 ail-checker）。
- **Phase 2**：完整类型检查（ail-checker）、泛型、trait 解析。**Tier 2 部分启用**：intra-procedural 窄化（nullness/bounds 单变量，§5、§6.1/§6.2），无 inter-procedural 传播。
- **Phase 3**：完整 borrow checker（含生命周期分析，§82 #1）。**Tier 2 完整启用**：inter-procedural `ensures` 传播（§8）、AIL5001 激活（§9.1）。
- **Phase 4+**：capacity 完整（§6.3）、struct invariant（v0.4，§12 #2）、trait 传播（v0.4，§12 #3）。

**v0.3 首版交付**（Phase 2 末/Phase 3 初）：nullness + bounds intra-procedural + decidable fragment（§4）+ 降级策略（§4.4）+ RFC 0008 AIL5001（requires 静态拒收）/AIL5002 激活 + 提议 AIL5004（ensures 静态拒收，§9.1）。inter-procedural 传播与 capacity 可推迟 v0.3.1+。

---

## 15. 收敛轨迹

| 版本 | 对抗验证结果 | 修复 |
|---|---|---|
| **Draft v1** | pass-1（`wf_3fc54115`）：26 confirmed [0H/16M/10L] | —（首跑基线，7 维度对抗验证） |
| **Draft v2** | pass-2（`wf_1b5927d7`）：13 confirmed [0H/6M/7L] | pass-1 全部 26 confirmed 修毕（归并为 15 类缺陷）：①§4.5/§11 复杂度「线性」→「多项式 O(`|fn|`³)」（k=O(`|fn|`) 非固定常数）；②§7.4 `§27 line 3277`→`§86 #3 line 3277`；③§4.1/§4.2 `old()` 判定（谓词语言禁 vs ensures 经 §8.3 代入，非 Tier 3 传播域）；④§5.1 join interval 分量 ⊔ 凸包 / predicate 分量 ∩（非统称 ⊓）；⑤§4.5+§6.5 谓词级确定性排序 tie-break；⑥§5.4/§13#9 Phase 1→Phase 2 启用；⑦§6.2 range→while + signed int 下界诚实；⑧§6.3/§6.4 Channel 去 `is_empty`/`length`（v0.2.1 仅 send/receive/try_receive/close）；⑨§1/§10.1/§16 `§10#4`→`§7#4 line 143`；⑩§10.5 `--unchecked` 独立 CLI flag（非 build profile）+ §6→§7/§4；⑪§1 去 `if let`；⑫§1 RFC 0001 `Accepted`→`Draft v6`；⑬§5.1/§8.2/§9.1/§9.4 新增 AIL5004 `contract-ensures-static-reject`（ensures 静态证伪，对称 AIL5001、互补 AIL7009）；⑭§8.2 `value` 在 ensures 中=返回值绑定（v0.3 扩展 §92 #4）；⑮§9.1 补 AIL7009 行（requires/ensures 对称完备） |
| **Draft v3** | pass-3（`wf_a35061fb`）：5 confirmed [0H/2M/3L] | pass-2 全部 13 confirmed 修毕（归并为 10 类缺陷）：①§5.1 新增**副作用语句失效规则**（`borrow_mut self` 方法 List.append/remove/Map.insert/remove/Set.insert/remove/string.append + 字段写 + 原地变异 → 失效接收者派生 `length()`/`is_empty()`/bounds fact，保守原则）——闭合 `--unchecked` 健全性缺口（陈旧 fact → false proof → 内存不安全，违 RFC 0005 §6 / §90 #4）；§5.4 把 borrow_mut 失效升级为 MUST、§6.2 `--unchecked` 加健全性前提交叉引用；②§4.5 预算行 O(V·E) vs 定理 O(`|fn|`³) 落差 → 改标「每函数分析总工作量（上界）O(`|fn|`³)」、非独立 guard（由 n/k/depth 联合保证）；③§8.3 显式 **v0.3 适用范围**（仅 pure fn 的 `value`/`old(arg)` 子集；后态字段/裸形参/old(字段) 即 mutating 契约 `withdraw` 推迟 v0.4）+ §8.1/§1#3 降「堵 DAFNYCOMP gap」为 pure-fn 子集；④§5.2 `List.get(0)`（v0.2.1 无）→ 改 `Map.get(key)`+`unwrap()` 真实 API（§35 line 1817 / §34 line 1725）；⑤§4.1 §92 #4「两态」误述 → 改三类谓词源区分（constraint `value` 绑定 / requires-ensures 形参字段名 / Γ 内变量引用，均非「两态」）+ §4.2 `old()` 行同步；⑥§3.3 RFC 0004 §4→§10.4「与 Tier 2 的边界（正交）」；⑦§1 bounds 动机补 signed int 下界 `0 <= i < arr.length()`；⑧§1 Tier 表 Draft v1→v3；⑨line 579 AIL5002「预留码」→「增强」；⑩§9.3 去 RFC 0002「schema bump rider」误归属 |
| **Draft v4** | pass-4（`wf_c5a0b714`）：6 confirmed [1H/3M/2L] | pass-3 全部 5 confirmed 修毕（5 类缺陷）：①[M]§4.3 case 2 内联改加**四硬前置**（非递归 / loop-free / 纯算术 / body ≤ `INLINE_BODY_BUDGET`=32 固定常量）——闭合递归 `pure fn` 内联发散证伪 §4.5 终止定理（recursion → 无限展开）；§4.5 depth 行 scope 扩到「§8 ensures 传播 + §4.3 受界内联展开」、定理前提显式含四前置；②[L]§4.3「small」阈值钉死为固定常量 `INLINE_BODY_BUDGET`=32（**非** impl-defined）+ §10.3「无 unspecified」显式枚举分析预算（`n`/`k`/`depth`/`INLINE_BODY_BUDGET`）全为固定常量——闭合跨实现 refinement fact 集漂移、保 §10.3 确定性声称；③[M]§5.1 新增失效触发点 **(d)**（自由函数 `borrow_mut` 形参 → 失效对应实参路径 fact，§20 line 977 `withdraw` 典范）+ §5.1 引言/保守原则 + §5.4 + §6.2 去 receiver-centric、扩到 `borrow_mut` 实参——闭合 `--unchecked` 下自由函数变异未失效的内存不安全缺口；④[L]§8.4/§10.1/§12#3/§13#11 去「trait dyn 派发」措辞（违 §86 #10，trait = 编译期单态化静态、非 dyn）→ 改**数据可得性划界**（`functions[]` 在/不在）+ 覆盖 trait 默认方法经单态化静态分派第三类边界；⑤[L]§6.1「白名单方法」区分 **fact producer**（引理方法，§6.4 表）vs **fact consumer**（`unwrap`/`Map.get`，消费 self、不进白名单表） |
| **Draft v5** | pass-5（`wf_3e67159c`）：9 confirmed [0H/4M/5L] | pass-4 全部 6 confirmed 修毕（6 类缺陷）：①[H]§9.4 降级 `Hint` / bounds-nullness `Note` 缺 `DiagnosticCode`（违 RFC 0008 §4.1 `code` 非 Optional + §5「每诊断一稳定 code」契约，Error/Warning/Note/Hint/Help 任一 severity 均须带 code）→ **提议新增 AIL5005 `refinement-proven`（Note）/ AIL5006 `refinement-inconclusive`（Hint）**（category=`Contract`），§9.4 改「除此之外不新增 slug」为三码（5004/5005/5006）枚举表 + §10.4 协调登记——闭合非 Error 诊断无合法 `code` 可填的协议缺口；②[M]§6.5「全序」实为偏序（不覆盖 `requires x > 0`/`requires y > x`/经 §8 传播的 `z==2*y` 等通用算术谓词、证伪 §10.3 跨编译一致性）→ 重构为**四类全序**（A nullness > B bounds > C capacity > **D 非目标算术**，类内源码出现序、tie-break 变量声明序）+ 「归类确定性」条款（句法形态的确定函数）+ §4.5 `n` 行同步四类；③[M]§8.2 `value` 扩至 ensures 块未处理与同名形参 `value` 碰撞（`value` 非 56 关键字、可作形参名）→ §8.2 注钉死**名字解析优先级**（ensures 中 `value` 恒为返回值绑定、shadow 同名形参）+ §8.3 规则 2 加 shadow 条款；④[M]§10.4 RFC 0008 订正指令遗漏 line 159 第二处「[RFC 0002] Tier 2」误挂（段边界不变量首条）→ 改「line 151 / 159」两处同订正；⑤[L]§7.4 称 `N`「类型参数」与 §86 #3/§27 line 1509 文法二分（T=type 形参、N=const 值形参）矛盾且为 non-sequitur → 改「const 值参数」、删「类型参数非值依赖」；⑥[L]§9.1 blockquote 引 RFC 0008 line 151 非逐字（隐去待订正的 `[RFC 0002]` 前缀、与 §10.4 待订正声称冲突）→ 加「引用经简化」标注指向 §10.4 |
| **Draft v6** | pass-6（`wf_5a6691cf`）：6 confirmed [0H/1M/5L] | pass-5 全部 9 confirmed 修毕（8 类缺陷）：①[M]§4.2/§4.5/§5.1/§6.2 **区间域 widening**——§4.5 终止定理 `k=O(|fn|)` 仅对有限高度域成立、plain interval + 凸包 join 在循环计数器（`var i=0; while…{i=i+1}`）回边产生无穷上升链永不收敛、`k` 上限触发整函数降级误伤已收敛谓词 `i<arr.length()`；§4.2 step 1 钉死区间域 + widening（Cousot sound over-approximation、非 heuristic solver、不违 §11）+ §5.1 回边 join 施 widening ∇ + §4.5 row 2 改**分量级降级**（仅丢弃未稳定分量、保留已收敛谓词）+ §4.5 定理前提补 widening + §6.2 while 行诚实声明（widening 保下界 0 + 谓词保上界 → canonical `var i=0` 全界 `0<=i<arr.length()`）；②[M]§6.5 四类全序未覆盖 `Result` 的 `is_ok`/`is_err`（match 无 A/B/C/D，证伪「归类确定函数」+ §10.3 跨编译一致）→ 类 A 从「Optional nullness」扩为「**sum-type 变体窄化**（Optional Some/None + Result Ok/错误侧）」+ §6.1 补 `Result.unwrap` unwrap-on-err **AIL7006** 行（RFC 0008 §5 line 153 已登记）+ §6.1 引理段补 Result 互斥对 + §6.5 归类条款纳入 `is_ok`/`is_err`/`match Ok`；③[M]§5.1 失效规则 (a)-(d) 遗漏 `var` 变量整体重赋值（`var x=e₀;x=e₁`，重赋值后陈旧 `i<old_len` false proof → `--unchecked` 内存不安全）→ 新增 **(e)** 变量重赋值失效（同 (b) 字段写；**(b) 字段写单列反证框架不自动跨变量失效**）；④[M]§12#2/§13#10 struct invariant 引用误挂 RFC 0002 **§10#4**（实为「规范化 AST 引入时机」、与 invariant 无关）→ 改 **§7#4 line 143**（与 §10.1/§1/§16 一致、pass-2 changelog ⑨ 遗漏两处）；⑤[L]§2#3 降级引用误挂 §6.4（白名单）→ §4.4 + 去 orphan slug `unsupported-refinement` → AIL5006 `refinement-inconclusive`；⑥[L]§1 Tier 表状态列滞后 v4 → v6（与文件头同步）；⑦[L]§2#4 零标注范例 `if p != null` 引 v0.2.1 不存在的 null 字面量（与 §5.3 矛盾、§5.2 已 hedge 而 §2#4 漏）→ 改 `if o.is_some()`/`match o { Some(x)=>… }`；⑧[L]§8.2 `old(arg)` intra-procedural 解析未规定（shadow 形参误证风险、与 `value` 名字解析优先级不对称）→ 钉死 `old(arg)` = SSA 入口值 `x_0`、不可追踪即降级 inconclusive、绝不替换为当前 `Γ[arg]` |
| **Draft v7** | pass-7（`wf_ea411405`）：8 confirmed [1H/2M/5L] | pass-6 全部 6 confirmed 修毕（6 类缺陷）：①[M]§4.5 表头「上限（v0.3 首版，**可调**）」与 §10.3 line 505 / §4.3 line 137「**固定常量、非 impl-defined」术语矛盾（「可调」vs「固定」语义对立、误导实现者暴露 `--refinement-predicates N` flag 破坏 §10.3 跨编译一致性）+ §11 #1 多项式论证隐含依赖 `n` 为固定常数帽却未声明 → §4.5 表头改「v0.3 首版**固定值**；调整须经 RFC 版本推进，非实现定义、非 per-build/per-impl 配置项」+ §11 #1 补「多项式成立前提：`n`/`k`/`depth`/`INLINE_BODY_BUDGET` 须为编译器版本固定常数帽（非 `|fn|` 的函数），帽值变更须经 RFC 重评本节停止规则合规」；②[L]§2#4 line 43 / §5.2 line 210 / §6.1 line 239+241 共 4 处 match 臂用 Rust 式 `Some(x) =>` / `Ok(v) =>`（位置解构 + 胖箭头，**非** v0.2.1 文法）却标注「§16」——`=>` token 不在 §27 `arm` 产生式、`Some(x)` 位置解构不在 §27 `pattern` 产生式、与 §2#2「不触动 §27 任何产生式」自相矛盾；pass-5 ⑦ 修 `if p != null` 引入此同型问题（5 轮未捕获）→ 改 v0.2.1 真形 `Some: { x -> … }` / `Ok: { v -> … }` / `None: { … }`（`arm := pattern ":" arm_body` / `arm_body := "{" bind ("," bind)* "->" stmt+ "}" | block`，§27 line 1547-1550、§16 line 668-692）；③[L]§4.1 line 93「`old()` 属 `ensures`」错挂 §92 #4 line 3387（§92#4 全文仅「禁 old()/副作用/IO」、无「属 ensures」措辞）——同节 line 99 恰正确引 §15.4 line 548（含括号注「`old()` 属 `ensures`」）→ 改 §15.4 line 548，§4.1 内部一致；④[L]§8.4 line 398「`old()` **只读快照**」错挂 §92 #4 line 3387（§92#4 仅禁 old()、未定义快照语义；与 §4.1 line 99 自相矛盾）→ 改 §20 line 990「`old(e)` 为**调用前快照**」+ §84 #5 line 3260（快照语义权威出处）；⑤[L]§8.3 line 378 示例注释「Γ narrowed: z ∈ (0,+∞)，结合 fact `z==2*y` → y>0」暗示分析器从 `z>0 ∧ z==2*y` **关系型**导出 `y>0`——超 §4.2 算法表达力（区间域 non-relational 无法表达二元关系 `z==2*y`、谓词基 P 从源码静态序构造不含 `y>0`、无 on-demand 谓词发现机制），实现者据之强凑会引入关系域/动态谓词发现突破 §11 多项式保证 → 改注释「fact 持留 Γ、仅示意 ensures 传播、**非主张**自动导出 `y>0`（区间域非关系型、`y>0` 不在 P，§4.2/§6.5）」；⑥[L]§9.3 line 451 + §16 line 618 共 2 处「RFC 0002 §2.3」错挂（RFC 0002 §2「设计目标」为 4 条平坦列表、**无** §2.3 子节，下一节 §3 起于 line 44；`properties[]` 实在 §2 #3 line 39）→ 改「RFC 0002 §2 #3 line 39」，与 RFC 0010 自身 §7#4 / §10#7 同形 `§X #Y` 惯例一致 |
| **Draft v8** | pass-8（`wf_9fc33a82`）：5 confirmed [0H/2M/3L] | pass-7 全部 8 confirmed 修毕（7 类缺陷，含 1 自查遗漏）：①[H]§4.2 区间域整数转移函数用数学无界语义、忽略 §15.1 line 506 / §90 #1 line 3351 release 二补数回绕（整数溢出=定义行为、永不 UB）→ `requires i>=0; let j=i+1` 在 `i=i64::MAX` 时 release 回绕 `j=i64::MIN`、数学域抽象误称 `j∈[1,+∞)`（under-approximation=unsound）→ `--unchecked` 据 false proof elide `IndexOutOfBounds` → 越界、违 RFC 0005 §6「safe code 永不 UB」；**§4.2 step 1 加 wrapping-sound 条款**（潜在溢出 widen 至 ⊤ 保 sound、不溢出精确区间、debug 溢出 panic 路径排除）+ §4.5 定理前提补 wrapping-sound + §6.2 `--unchecked` 改双重依赖（①wrapping-sound ②副作用失效）+ §10.5 正交性补「前提=wrapping-sound」；**附带**§6.2 line 253/255「widening 自动保下界 0」在 wrapping-sound 下不再成立（`i+1` 上界 `+∞` 溢出→⊤、下界丢失）→ 诚实改为「下界始终须 `requires`/`uint`/不变式」+ §4.5 row 2 例子区间值同步 ⊤；②[M]§11 #1 多项式前提把 `k` 误列「非 `|fn|` 的函数」（与同格公式 `k=O(|fn|)`、§4.5 row 2 `k≤4·|CFG|` 矛盾）→ 区分两类（`n`/`depth`/`INLINE_BODY_BUDGET` 固定常数帽 vs `k` 线性函数 `O(|fn|)`、系数 4 固定）；③[M]§4.2/§5.1 widening「符号界或 ±∞」未定义、违 §10.3「无 unspecified」→ 钉死区间域不稳界 widen 至 ±∞（标准 Cousot）、符号/关系界由谓词抽象独占跟踪不经 widening、不存在「符号界」widening 目标；④[L]§8.4 line 398 `§84 #5`→`§85 #5`（old() 快照语义权威出处、行号 3260 对节号错、与 §20 line 990 自身引 `§85 #5` 一致）；⑤[L]§6.4 line 287 白名单把 `Err` 列为 Result match 变体、违 §16 line 695「无 `Err` 包装」→ 改「`Ok`（成功侧，错误侧=`E` 各 variant）」与 §6.5 line 297 一致；⑥[L]§4.3 line 136 case 1 标签「intra-procedural 面」错挂（描述的机制实为 §8.3 inter-procedural：caller 调用点消费 callee `ensures`）→ 改 inter-procedural（§8.3）；⑦[L 自查遗漏]§8.4/§10.1/§12#3 共 4 处「RFC 0002 §7.1」错挂（RFC 0002 §7 为平坦编号列表、**无** §7.1 子节，同型 pass-6 ⑥ 的 §2.3 错挂）→ 改「RFC 0002 §7 #1」（IN/OUT 输出范围条款、line 137） |
| **Draft v9** | pass-9 标准 adversarial 0H/0M/0L + proactive 差异化 3 视角 0H/0M/0L + soundness 4 子面（`wf_557b8bf6-0d7`）0 confirmed unsound | pass-8 全部 5 confirmed 修毕（5 类缺陷）：①[M]§6.2「显式循环不变式」悬空引用（v0.3 无 loop invariant 语法、[RFC 0004](./0004-smt-sidecar.md) §5.2 line 163 推迟 v0.4、§13 #10 禁引入）→ 从下界 remedy 列表删除「显式循环不变式」+ 照 RFC 0004 line 170 诚实先例补「**诚实边界**」（canonical 计数遍历下界 `i>=0`：`uint` 计数器则类型保证、bounds elision 可达；signed `int` 计数器则下界**无建立手段**、`IndexOutOfBounds` 检查一律保留——**不在 v0.3 引入新文法谎称覆盖**；bounds elision 仅对参数索引 / `uint` 计数器场景生效）；②[L]循环计数器 `let i=0`+重赋值违 §13 line 467（let 不可变）/ §27 line 1512（let/var 相异 stmt 产生式、line 1521 `assign` 重赋值）→ 改 `var i=0`（§4.2 line 126 抽象解释示例 / §6.2 while 行 / §15 changelog v6 row 两处）；③[L]§8.2 ensures 示例缺花括号、违 §27 contract 产生式 `ensures "{" expr* "}"` 块形唯一合法（§20 line 982-984 / [RFC 0002](./0002-contracts.md) line 74 典范均块形）→ **6 处系统性**改块形 `ensures { ... }`（§8.2 line 359/361/363 prose 示例 + line 367 `double()` 代码块 + §8.3 line 393 `withdraw` 典范引用 + §9.1 line 429 AIL5004 示例）；④[M]§8.3 ensures 传播缺 soundness gate——未区分 proved（已证）vs assumed（不可判定运行期信任）fact、§5.1 `Γ` 无 provenance 标记、§6.2 `--unchecked`「双重依赖」不完整、与 [RFC 0004](./0004-smt-sidecar.md) §5 line 155 的「callee VC 须证毕方可作可靠假设」gate 不对齐 → §8.3 传播规则后加「**provenance soundness gate（MUST）**」（proved=§8.2 验证成功仅此可证 elide / assumed=inconclusive 不得单独证 elide、依赖运行期 AIL7009 / refuted=AIL5004 不传播）+ §6.2 `--unchecked` 双重→**三重依赖**（③ assumed fact 不得证 elide）+ §8.5 澄清「Tier 2 已证（proved）fact」与 RFC 0004 §5 line 155 gate 对齐、消除两 Draft RFC 信任模型不一致；⑤[L]§6.1 把 `Map.get` 误归 fact consumer（定义带「panic 路径证不可达」+「消费 fact」两判据，但 `Map.get` 均不满足——§35 line 1817 返回 `Optional<V>` key 缺失返 None **不 panic**、§17 panic 表不含、自身不消费 fact 由下游 `is_some`/`unwrap` 消费）→ fact consumer **收窄仅 `unwrap`**（有 panic 路径 §34 AIL7005、经 producer `is_some()` 证不可达）、`Map.get` 单列「**非引理、非 consumer**」（返回 narrowable Optional、自身无 panic 路径） |
| **Draft v9.1（本版）** | 待 soundness pass-2 FRESH 验证 | soundness-only 单维度高压审查（`wf_557b8bf6-0d7`，4 子面 max effort 找 false negative 路径）：7 raw findings / **0 confirmed unsound**（transfer-functions 3 / aliasing-mutation 1 / inter-procedural 3 全 default-refute 驳回；elide-preconditions 子面因结构化响应超 token 上限**机械失败**、其领地被 transfer/inter-proc 三子面交叉覆盖）；唯一残余 **1 L**（transfer-functions-1：§4.2 line 128 示例公式用 `i64::MAX` 而非显式 `T::MAX/T::MIN`——验证员判「规范性已类型感知 sound、非 soundness 漏洞」但确认是会给粗读实现者埋坑的文档清晰度微瑕）→ **§4.2 line 128 溢出判据显式按操作数静态整型位宽 `T` 参数化**（§15.1 line 504 `int8..int64`/`uint8..uint64` 各有独立更窄回绕阈值、`uint` 模 `2^n` 下界恒 0）+ **判据自身算术须用扩展精度 i128/checked**（避免分析器内部先回绕而误判不溢出）；工作流脚本加「输出精炼纪律」（findings 各字段 ≤400 字、≤4 条）修复 elide 子面 token 超限 |

> 常设循环（[ailang-ai-friendliness-research](../../research) 治理）：fix all → commit → rerun FRESH（禁 resumeFromRunId）→ repeat until 0H/0M/0L。收敛后按 [RFC 0005](./0005-spec-governance.md) §9 line 173 采纳标准推进 Draft→Accepted。

---

## 16. 章节交叉引用索引

| 本 RFC 章节 | 引用的冻结/RFC 位置 |
|---|---|
| §1 动机 | 研究 §1 line 16 / §2 line 20-28 / §3 line 41 / §4 #4 line 53 / §6 line 78；RFC 0004 line 14/36 |
| §2 设计目标 | §9 line 384/393；§27；§15.4；§20；§73；§74；RFC 0004 §2 #1 |
| §3 冻结缝隙 | §82 line 3204 / §B line 3494；§15.4 line 546；§83 #3 line 3216；RFC 0004 line 14/16-22/36 |
| §4 decidable fragment | §15.4 line 548；§92 #4 line 3387；§19；§90 #2 |
| §5 carrier | §15（lang item §86 #5）；§16（match）；§20；§74；§82 #1 |
| §6 三目标 | §15.9（Array const 泛型）；§21.4（Channel）；§9 line 391（channel 关键字）；RFC 0008 line 153（AIL7003） |
| §7 subtyping | §86 #9 line 3283；RFC 0004 line 36；研究 §4 #1 line 50 |
| §8 ensures↔constraint 桥 | §20；§92 #4 line 3387；RFC 0002 §6 line 125/128 / §9 line 158 / §7#4 line 143 / §10#7 line 173；RFC 0004 §5 line 157 |
| §9 用户可见表面 | RFC 0008 line 151（AIL5001）/153（AIL7003/7004/7008）；RFC 0002 §2 #3 line 39（schema rider）；研究 §6④ |
| §10 跨 RFC 边界 | RFC 0002/0004/0005/0006/0007/0008（逐节见 §10.1–10.6） |
| §11 停止规则 | 研究 §2 line 20-28；RFC 0004 §2 #1 |
| §14 实现阶段 | §80/§81/§82 #1 |

---

> **本 RFC 性质**：编译器分析层增强（非语言特性）——零新关键字、零新文法产生式、零 `.ailmeta` schema bump；复用冻结 §15.4 `constraint` + §20 `requires`/`ensures` + §16 控制流窄化。解决 §82 line 3204 / §B line 3494 工程实现层遗留（v0.3 集成 decidable 片段，SMT 留 Tier 3）；激活 RFC 0008 AIL5001 预留码、增强 AIL5002；兑现研究 §4 #4 跨函数机械传播的 decidable pure-fn 子集。严守停止规则（§11），停在停止线内故 always-on。不触动冻结 v0.2.1（§1–§94、56 关键字、110 决议不变），Implemented 阶段合并进 AILANG.md §15.4 / §73 / §82 / §83 + 编译器 ail-checker 时生效。
