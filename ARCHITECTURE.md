# TerminalCode — AI 软件工厂 · 核心架构蓝图

> 纯终端、强契约、多智能体协作、模板生态、三道闸门。
> 本文档对应仓库内已编译、已测试的骨架代码（82+ 测试全绿）。

```
┌────────────────────────────────────────────────────────────────────┐
│                          ui.rs (TUI 网格)                          │
│  文件树 │ 编辑器(幽灵文本/行内diff) │ 任务看板/Agent面板 │ 底部终端  │
│            ▲ 审批卡片 [Y/N/a/d]（render_approval_card）             │
└────────────┼───────────────────────────────────────────────────────┘
             │ 键盘事件 / 审批决策
┌────────────▼──────────────┐   ┌─────────────────────────────────────┐
│  app.rs (事件循环, 同步)   │──▶│ sandbox.rs  SecurityGate + VFS      │
│  dispatch → gate → panels │   │  拦截 write_file/shell_exec          │
└────────────┬──────────────┘   │  虚拟文件系统: overlay/合并/冲突检测  │
             │ 触发              └──────────────┬──────────────────────┘
┌────────────▼──────────────┐                  │ [Y] 后 flush 落盘
│ orchestrator.rs (tokio)   │                  ▼
│  TaskGraph(DAG) → JoinSet │   ┌─────────────────────────────────────┐
│  无状态 Worker 并行        │──▶│ contracts.rs  强契约                 │
│  文件冲突 → VFS 合并/审批  │   │  签名提取 → 哈希 → enforce() 拦截    │
└────────────┬──────────────┘   └─────────────────────────────────────┘
             │ 角色来源
┌────────────▼──────────────┐
│ template_engine.rs        │
│  .collab.toml → AgentRole │
└───────────────────────────┘
```

## 1. 项目目录结构

```
TerminalCode/
├── src/
│   ├── main.rs             事件循环（同步），CLI 分发（--pty-relay 等）
│   ├── app.rs              App 状态机：焦点/缓冲区/面板/审批决策入口
│   ├── ui.rs               ratatui 渲染 + 命中测试 + 审批卡片渲染
│   ├── commands.rs         键位分发（审批键最先拦截）
│   ├── editor.rs           ropey 缓冲区 + 光标/选区/撤销
│   ├── completion.rs       词法补全（与 LSP 合并见 lsp.rs）
│   ├── lsp.rs              LSP 客户端（rust-analyzer / pylsp）
│   ├── terminal.rs         ConPTY 嵌入终端（key_to_bytes/selection）
│   ├── debug.rs            调试器集成
│   ├── elevate.rs          内嵌 shell 提权（gsudo 模式）
│   │
│   ├── orchestrator.rs     ★ 主帅：TaskGraph + JoinSet 并行 Worker
│   ├── sandbox.rs          ★ SecurityGate + VFS（三道闸门核心）
│   ├── contracts.rs        ★ 强契约：签名提取/哈希/enforce
│   └── template_engine.rs  ★ .collab.toml 模板解析
├── ARCHITECTURE.md         本文件
└── *.collab.toml           团队模板（放进工作区即生效）
```

★ = 本蓝图新增骨架，全部带单元测试。

## 2. 核心数据结构（已实现）

### TaskGraph（orchestrator.rs）
```rust
pub struct TaskNode {
    pub id: String,
    pub kind: TaskKind,              // WriteFile | Verify | Review
    pub target: Option<PathBuf>,     // 文件独占权（写互斥）
    pub contract: Option<Contract>,  // 不可修改契约
    pub depends_on: Vec<String>,     // DAG 依赖
    pub role: String,                // 模板中的角色名
    pub prompt: String,              // 自包含任务书（阅后即焚）
}
pub struct TaskGraph { nodes: BTreeMap<String, TaskNode> }
// topo_levels() → Kahn 分层；Cycle 时返回卡住节点列表
// ready_nodes(finished) → 下一波可并行节点
```

### AgentRole（orchestrator.rs，由 template_engine 填充）
```rust
pub struct AgentRole {
    pub name: String,
    pub kind: String,        // orchestrator | worker | reviewer
    pub model: String,       // 任意后端可解析的模型 id
    pub system_prompt: String,
    pub max_turns: u32,      // 防失控硬顶
}
```

### SecurityGate + Placement（sandbox.rs）
```rust
pub enum GateOp {
    WriteFile { path, old: Option<String>, new: String },
    ShellExec { program, args, cwd },
}
pub struct Placement { id, op, diff: Option<String>, origin: String }
pub enum Decision { Allow, Deny, AllowAll }   // [Y] [N] [a]
```
策略层 `GatePolicy { auto_allow_roots, auto_allow_shell }`：命中白名单的
操作跳过人工审批直接放行（None 返回值 = 已放行）。

### VFS（sandbox.rs）
```rust
pub struct Vfs { overlay: BTreeMap<PathBuf, FileEntry>, policy: MergePolicy }
pub enum MergePolicy { RejectConflicts /*默认*/, LastWriteWins }
// stage(): 冲突 → Err("VFS conflict: … already staged by worker-A")
// read():  overlay 优先，回落磁盘
// flush(): 仅审批通过的 entry 落盘
```

## 3. Orchestrator 并发调度（orchestrator.rs）

```rust
pub trait CodegenBackend: Send + Sync + 'static {
    async fn complete(&self, system_prompt: &str, assignment: &str) -> Result<String, String>;
}

pub async fn run_level(
    &self,
    task_ids: &[String],                       // 同一拓扑层
    backend: Arc<dyn CodegenBackend>,          // Arc 克隆进每个 worker
    vfs: &tokio::sync::Mutex<Vfs>,             // 全局串行化 staging
    gate: &mut SecurityGate,
) -> BatchReport
```

**流程**：
1. `JoinSet::spawn` 每个就绪节点一个无状态 worker；
2. worker 收到**自包含任务书**（目标 + 契约 + 上下文快照），阅后即焚；
3. 回复先过 `contract.enforce()`——签名被改/删 → 直接 Failed，不烧审批；
4. WriteFile 提案进 `vfs.stage()`：**冲突在这里被集中检测**（mutex 串行，
   无竞态），冲突项进 `BatchReport::conflicts` 并转审批卡片；
5. 非冲突提案 → `gate.request(op, origin, diff)` 排队等人按 [Y/N]。

**文件冲突（VFS 合并）处理顺序**：
```
worker-A stage(m.rs, v1)  → ok
worker-B stage(m.rs, v2)  → RejectConflicts 命中
  → conflicts.push((m.rs, "already staged by worker-A"))
  → UI 弹审批卡：展示 B 的 diff，人工裁决 Accept-Force / Drop
  → Accept-Force: vfs.policy=LastWriteWins 一次性放行后 stage
```
（同内容重复写 = 幂等 no-op，不触发冲突。）

**Verify 节点闭环**：Verify 类任务产出 shell 命令 → 审批 [Y] → 执行 →
`cargo test` 的 stderr/stdout 作为 tool result 回灌给修复型 worker
（内置 agent 路径已实现：`decide_pending()` → `continue_with_tool_results`）。

## 4. 强约束代码生成（contracts.rs）

```rust
let contract = extract("rust", old_source, path);   // 签名+span+hash
let ok = contract.enforce(&new_source)?;            // 新代码必须保留全部签名
```

- **提取**：Rust（fn/struct/trait/impl/enum，处理 pub/async/unsafe/extern、
  泛型尖括号深度、字符串/注释状态机）与 Python（def/class，缩进定界）。
  字节级 span 保证 `&src[span.0..span.1] == signature`。
- **哈希**：`Contract::hash()` = FNV-1a over "kind|name|signature" 序列，
  写入 `.settings`，跨会话检测漂移。
- **强制**：worker 提案在进入审批队列**之前** enforce；把契约头直接写进
  任务书（`assignment_for()`）：`# 不可修改契约 (只能填充函数体)`。
- **Tree-sitter 升级点**：`extract()` 是唯一语言入口。激活真 AST：
  1) 安装 C 工具链（`winget install BrechtSanders.WinLibs.POSIX.UCRT` 或 MSYS2 gcc）；
  2) Cargo.toml 加回 `tree-sitter = "0.25"` + `tree-sitter-rust` + `tree-sitter-python`；
  3) 用 tree-sitter Query 重写两个 extract 内核，`Signature`/`enforce` 不变。
  已激活：便携 MinGW 在 E:\tools\mingw64（构建经 .\build.ps1 自动挂 PATH）；xtract() 主路径走真 AST，解析失败自动回退扫描器。

## 5. 终端审批 UI（ui.rs + commands.rs + app.rs）

**渲染**：`render_approval_card(frame, app, screen)` 在所有面板之后绘制：
底部居中卡片，warning 色边框，含 `op.label()`、`[d]` 展开的 diff
（+/− 行分别 success/error 色）、键位提示行。

**按键**（`dispatch()` 最前端拦截，优先级高于一切 overlay）：
```
[Y]/[y] → Decision::Allow       → run_gated_tool() 真执行 → 结果回灌 agent 循环
[N]/[n]/Esc → Decision::Deny    → "USER DENIED" 作为 tool result 回灌
[a]/[A] → Decision::AllowAll    → 会话级放行，后续 request() 直接返回 None
[d]/[D] → 切换 diff 展开
```

**阻塞模型**：不阻塞事件循环（TUI 必须持续渲染）。"阻塞"语义由状态机
实现：`execute_tool(write_file/shell)` 遇 gate 开启 → 入队 + 暂存
`gated_call` → 返回 `⏸ 已提交审批`；agent 循环停在 `continue_with_tool_results`
之前；[Y] 后 `decide_pending()` 恢复推进。流程上等价于阻塞，体验上不卡 UI。

**接线范围（本骨架）**：内置 agent 的 write_file / shell 已过闸
（`config.security_gate = true` 默认开）；orchestrator worker 提案全部过闸。
NexOS AI / OpenCode 后端的工具在各自服务端执行，闸门仅覆盖其产物落盘路径。

## 6. 模板生态（template_engine.rs）

```toml
# my-team.collab.toml
[team]
name = "feature-crew"
orchestrator = "lead"

[[agents]]
name = "lead"
role_kind = "orchestrator"
model = "qwen2.5:7b"
max_turns = 12

[[agents]]
name = "coder"
role_kind = "worker"
system_prompt = "Fill bodies only. Never touch signatures."
max_turns = 6

[gates]
auto_allow_shell = false
```
`parse_str()` → `Team { agents: Vec<AgentRole>, gates, orchestrator }`。
无模板工作区回落 `default_team()`（lead/coder/reviewer 三角色）。
社区分享 = 分享一个 toml 文件。

## 7. 落地路线（骨架 → 工厂）

| 阶段 | 内容 | 状态 |
|---|---|---|
| P0 | 四大模块骨架 + 单测 | ✅ 本次 |
| P1 | Orchestrator 接入真实 backend（NexOS AI / ollama） | ✅ NexOsBackend + 规划器 + /factory 入口 |
| P1 | 任务看板面板（F7，FactoryBoard + 事件流） | ✅ 本次 |
| P2 | tree-sitter 激活（装 C 工具链后一键切换） | 文档就绪 |
| P2 | Verify 失败 → 自动修复循环（repair worker 再入队，≤2 次） | ✅ 本次 |
| P3 | 幽灵文本（LLM 行内补全，700ms 空闲触发，Tab 采纳） | ✅ 本次 |
