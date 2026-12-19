# terminal-code

一个从零实现的终端 IDE：文件树、语法高亮编辑器、可搜索命令面板、运行/调试控制台、**内嵌真实终端（PTY）**、以及**内嵌智能体（Agent）**，全部运行在终端里。

![terminal-code](docs/terminal-code.png)

## 功能总览

| 能力 | 说明 |
| --- | --- |
| 布局 | 菜单栏 / 工具栏 / 标签栏 / 左侧文件树 / 中间编辑区 / 右侧 Agent 侧栏 / 底部终端·调试 Dock / 状态栏 / 快捷键提示 |
| 鼠标操作 | 菜单、工具栏、文件树、编辑器定位与拖拽跨行选中、断点槽、滚动条、Dock 标签、终端、Agent 按钮/输入区全部可点击 |
| 语法高亮 | Rust/Python/JS/TS/JSON/TOML/Markdown/Shell/C/C++ 词法高亮，跨行块注释、Python 三引号；One Dark / Paper 双主题 |
| 代码补全 | 缓冲区词 + **整个项目源码词** + 语言关键字/类型 + 内置标准库/常用方法；前缀/子串/子序列模糊匹配，最多 400 条；`Ctrl+Space` 或自动弹出 |
| 视图模式 | 文本 / **Markdown 预览** / **图片预览**（`Ctrl+Shift+V` 循环，`Ctrl+Alt+V` 复位） |
| 系统默认打开 | 打不开的文件（二进制、docx、pdf…）自动交给宿主默认程序 |
| 状态栏 | 右侧消息从开头截断保留文件名，绝不溢出屏幕边缘 |
| 宽字符 | 全链路 `unicode-width`：光标列、点击定位、行号、渲染均按 East Asian Width 计算 |
| 内嵌终端 | 真实 PTY（ConPTY），`vt100` 渲染，PowerShell 带 `-NoProfile` 避免历史文件锁冲突 |
| 事件分发 | 点击底部 Dock / Agent 面板**先于**编辑器处理，不再误触断点 |
| 行号 | `format!("{:>width$}")` 按总位数右对齐 |
| 内嵌智能体 | 侧栏聊天，默认 Ollama `qwen3:4b`，自动附带文件上下文，可插入回复 |
| 调试 | `F5` 运行；`F6` 对 Python 启动真实 `pdb`（断点/Continue/Step Over/Step In/Step Out） |
| 系统终端 | `Ctrl+Alt+T` / 菜单 / 文件树右键打开宿主 Windows Terminal（或回退 cmd） |
| 编辑增强 | 撤销/重做、自动缩进、跨行拖拽选择、复制到系统剪贴板、可拖动滚动条、跳转行、命令面板 |

## 项目结构

```
terminal-code/
├── Cargo.toml
├── Cargo.lock
├── README.md
├── docs/terminal-code.png
└── src/
    ├── main.rs        # 入口、终端初始化、键鼠/粘贴事件循环、后台轮询
    ├── app.rs         # 应用状态、焦点、鼠标路由、Dock/Agent/视图模式、断点、对话框
    ├── editor.rs      # Rope 缓冲区、选择、撤销、点击定位、滚动、宽字符列宽
    ├── file_tree.rs   # 目录树、展开/折叠、点击激活
    ├── ui.rs          # 渲染：菜单/工具栏/文件树/编辑器/终端/Agent/Dock/Markdown/图片/浮层
    ├── commands.rs    # Command 枚举、菜单/右键菜单/命令面板、按键分发
    ├── syntax.rs      # 行级词法高亮
    ├── completion.rs  # 补全候选池、模糊匹配
    ├── debug.rs       # 运行会话与 Python pdb 调试器驱动
    ├── terminal.rs     # portable-pty + vt100 内嵌终端
    ├── image_view.rs   # Unicode 半块图片渲染
    ├── markdown.rs     # Markdown 预览渲染
    ├── agent.rs       # 通过 curl.exe 调用 Ollama / OpenAI-compatible 聊天接口
    ├── theme.rs       # 双主题与 token 配色
    └── config.rs      # TOML 配置
```

## 编译与运行

环境：Rust stable（验证 `rustc 1.99.1`，edition 2021）。

```powershell
cd E:\DevingApps\TerminalCode
cargo build
cargo run                        # 打开空白缓冲区（默认展开内嵌终端与 Agent）
cargo run -- src\main.rs         # 打开文件
cargo run -- .                   # 以目录作为文件树根
cargo run -- --open-terminal .   # 仅打开系统终端后退出（同一套系统终端逻辑）
```

## 布局与鼠标

```
┌ 菜单栏 ──────────────────────────────────────────────┐
│ 工具栏 New Open Save … Run Debug Stop | Term Agent … │
│ 标签栏 ● main.rs                            Rust UTF-8│
├ Explorer ┬ 编辑器（行号/断点槽/滚动条） ┬ Agent 侧栏 ┤
│          │                              │            │
├──────────┴──────────────────────────────┴────────────┤
│ Terminal | Debug 标签                                 │
│ ┌ Terminal · powershell.exe ───────────────────────┐  │
│ │ PS E:\...>                                       │  │
│ └──────────────────────────────────────────────────┘  │
├ 状态栏：INSERT | path | Ln,Col | Saved | Rust | 主题 ┤
└ 快捷键提示 ──────────────────────────────────────────┘
```

## 视图模式：文本 / Markdown / 图片

`Ctrl+Shift+V` 在三种视图间循环，`Ctrl+Alt+V` 复位为按扩展名自动选择。

| 视图 | 触发规则 | 说明 |
| --- | --- | --- |
| 文本 | 默认（非 `.md`/图片扩展名） | 语法高亮编辑器 |
| Markdown | `.md` / `.markdown` | 标题、强调、行内代码、围栏代码块、列表、引用、分隔线、链接；代码块按语言高亮；滚轮滚动 |
| 图片 | `.png/.jpg/.jpeg/.gif/.bmp/.webp` | Unicode 半块 `▀` 逐格双像素渲染，`+`/`-`/`0` 缩放（10%–400%），自动居中 |

打不开的文件（二进制、docx、pdf 等）会自动交给宿主默认程序打开：
Windows `start "" "<file>"`、macOS `open`、Linux `xdg-open`。

| 位置 | 鼠标操作 |
| --- | --- |
| 菜单栏 | 点击打开下拉菜单，再点条目执行 |
| 工具栏 | 点击执行：`Term` 切换内嵌终端、`Agent` 切换 Agent、`SysTerm` 打开系统终端 |
| 文件树 | 单击选择；目录单击展开/折叠；文件单击打开；滚轮移动；右键“Open Terminal Here” |
| 编辑器 | 单击定位；**按住拖动可跨多行选中，拖到上下边缘自动滚动**；滚轮滚动 |
| 行号左侧 | 单击切换断点 |
| 编辑器右侧滚动条 | 单击跳转 |
| Dock 标签 | 点击 `Terminal` / `Debug` 切换；点击终端区域后键盘输入发送给 shell |
| Agent 侧栏 | 点击输入区聚焦；`Send/Clear/Insert` 按钮可点击；滚轮滚动对话 |
| 状态栏 | 点模式徽标切 INSERT/NORMAL；点 `Ln, Col` 跳转行；点主题名换主题 |

## 键盘快捷键

| 快捷键 | 功能 |
| --- | --- |
| `Ctrl+S` / `Ctrl+Shift+S` | 保存 / 另存为 |
| `Ctrl+N` / `Ctrl+O` | 新建 / 打开 |
| `Ctrl+Q` | 退出（未保存时弹出 Save/Discard/Cancel 对话框） |
| `Ctrl+P` | 命令面板（输入过滤、↑/↓、Enter） |
| `Ctrl+Z` / `Ctrl+Y` | 撤销 / 重做 |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | 复制 / 剪切 / 粘贴（复制同时写入系统剪贴板） |
| `Ctrl+A` | 全选 |
| `Ctrl+G` | 跳转行 |
| `Ctrl+Space` | 触发代码补全；空前缀会列出全部符号，并显示候选数量 |
| `Ctrl+Shift+V` | 循环视图模式：文本 → Markdown → 图片 |
| `Ctrl+Alt+V` | 复位视图模式（按扩展名自动选择） |
| `+` / `-` / `0` | 图片视图：放大 / 缩小 / 复位缩放 |
| `Ctrl+`` | 显示/隐藏**内嵌终端**（Dock 的 Terminal 标签），并聚焦终端 |
| `Ctrl+J` | 显示/隐藏 **Debug Console** 标签 |
| `Ctrl+Shift+A` | 显示/隐藏 **Agent 侧栏** |
| `Ctrl+Alt+T` | 打开**系统终端**（Windows Terminal / cmd） |
| `Ctrl+B` / `Ctrl+T` / `Ctrl+M` | 文件树 / 主题 / INSERT-NORMAL 切换 |
| `Ctrl+Tab` | 在编辑器与文件树之间切换；终端聚焦时返回编辑器 |
| `Tab` | 编辑器中缩进 4 空格；文件树切回编辑器；终端中发送 Tab |
| `F5` / `Shift+F5` | 运行当前文件 / 停止调试 |
| `F6` | 调试当前 Python 文件（pdb） |
| `F8` / `F9` / `F10` / `F11` / `Shift+F11` | Continue / 断点 / Step Over / Step In / Step Out |
| `方向键`、`hjkl`、`Home/End`、`PgUp/PgDn` | 光标移动；`Shift+方向键` 扩展选择 |
| `Esc` | 关闭浮层 / INSERT→NORMAL / Agent 返回编辑器 |

### 编辑器模式

- `INSERT`（默认）：直接输入；`Esc` 进入 NORMAL。
- `NORMAL`：`hjkl` 移动、`0/$` 行首尾、`x` 删除、`i/a/o` 进入插入。

## 内嵌终端

- 实现：`portable-pty` 创建真实 PTY（Windows 上是 ConPTY），`vt100::Parser` 解析 ANSI 并逐 cell 渲染，支持前景/背景色、粗体/斜体/下划线/反色、光标定位。
- 默认 shell：`powershell.exe -NoLogo -NoProfile`（可在配置中改 `shell_command` / `shell_args`）。
- 交互：点击终端区域后键盘输入直接进入 shell，支持 `Ctrl+C`、Tab 补全、方向键、F1-F12；`Ctrl+Tab` 返回编辑器，`Ctrl+Q` 退出 IDE。
- 大小：随 Dock 区域自动 `resize`。
- 滚轮：发送 PageUp/PageDown 序列（shell/less 等程序可自行响应）。

## 内嵌智能体（Agent）

- 默认接口：本地 Ollama `http://127.0.0.1:11434/api/chat`，模型 `qwen3:4b`。
- 每次发送自动附带当前文件路径、语言、光标位置和最多 6000 字符的文件内容（头尾各 3000，超出截断）。
- 请求通过系统 `curl.exe` 在后台线程执行，不阻塞 UI；响应写入聊天记录，按钮：
  - `Send`：发送输入框内容；
  - `Clear`：清空对话；
  - `Insert`：把最后一次回复插入编辑器光标处。
- 也兼容 OpenAI-compatible 接口：把 `agent_endpoint` 改为 `.../v1/chat/completions`，`agent_api_key` 填 Bearer Token，`agent_model` 填模型名。
- 已验证本地 `qwen3:4b` 返回 `pong`（见测试说明）。

## 代码补全

候选池合并去重：
1. 当前缓冲区所有标识符；
2. 整个项目源码扫描到的标识符（跳过 `target/node_modules/build/dist`，最多 200 文件 / 80 万字符，首次触发缓存，`Ctrl+R` 重建）；
3. 当前语言关键字/类型/常量；
4. 内置标准库与常用方法表（Rust/Python/JS/TS/Shell/C++ 等）。

匹配规则：前缀优先 > 子串 > 子序列模糊，按匹配质量与长度排序，最多返回 400 条；弹窗标题显示候选总数。`Ctrl+Space` 无候选时状态栏给出提示。

## 调试与运行

- `F5` 运行：`.py` → `python -u <file>`、`.js` → `node <file>`、`.rs` → `cargo run --quiet`、`.sh` → `bash <file>`、`.ps1` → PowerShell；
- 运行命令使用**程序 + 参数数组**直接启动（不经过 `cmd /C` 字符串拼接），路径含空格/引号不会二次解析；
- `F6` Python 调试：启动 `python -u -m pdb <file>`，同步断点并解析 `> file(line)func()`，编辑器高亮当前暂停行；
- Debug Console 输出 stdout/stderr，支持滚轮滚动，状态 `IDLE/RUNNING/PAUSED/EXITED`。

## 配置

从 `./terminal-code.toml`、`~/.config/terminal-code/config.toml` 或 `~/.terminal-code.toml` 读取；**缺失字段使用各自默认值**，解析失败安全回退。

```toml
tab_width = 4
file_tree_width = 28
show_hints = true
theme = "dark"
python_command = "python"
debug_panel_height = 12
shell_command = "powershell.exe"
shell_args = "-NoLogo -NoProfile"
agent_width = 34
agent_endpoint = "http://127.0.0.1:11434/api/chat"
agent_model = "qwen3:4b"
agent_api_key = ""
```

## 测试

```powershell
cargo test
```

**57 个测试通过，1 个忽略**（Ollama 联调测试需要本地服务，单独执行）：

```powershell
cargo test ollama_roundtrip -- --ignored --nocapture
# ollama result: Ok("pong")
```

覆盖：编辑/选择/撤销、点击列换算、**宽字符列宽（CJK）**、语法高亮、补全候选与**补全弹窗实际渲染**、鼠标点击/拖拽跨行/滚轮/工具栏、命令面板、真实写盘、带空格路径的 Python 运行、真实 pdb 断点命中、**PTY 终端执行命令并解析输出**、按键编码、系统终端参数、**状态栏从开头截断**、**Markdown 预览读取**、视图模式判定。

## 已知限制

- 真实断点/单步目前只对 **Python** 生效；其他语言是运行控制台。
- Agent 为**非流式**：等待模型完整回答后一次性显示；本地模型首次响应可能较慢。Agent 不会自动修改文件，只提供 `Insert` 插入回复。
- 内嵌终端依赖 Windows ConPTY（Win10 1809+）；终端滚轮通过 PageUp/PageDown 转发，不是独立 scrollback UI。
- 图片预览用 Unicode 半块近似双像素，非逐像素精确；超大图片按缩放后渲染。
- 显示宽度按 `unicode-width` 计算，未处理组合字符（零宽）的逐 cell 偏移。
- 单缓冲区，无多标签页；补全为词级/符号级，不是语义补全。
- `NO_COLOR` 会被主动忽略（主题色是界面核心）。
- 依赖说明：`portable-pty = 0.8.1` 避免 `windows-sys 0.61` 的 raw-dylib/dlltool 依赖；`vt100 = 0.15.2` 与 ratatui 0.29 的 `unicode-width 0.2.0` 兼容；`parking_lot_core` 仍锁定 0.9.8。

## 构建验证

```text
> cargo build
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.47s
   （warning 数量：0）

> cargo test
running 57 tests
test result: ok. 57 passed; 0 failed; 1 ignored
```

依赖版本：`ratatui 0.29.0`、`crossterm 0.28.1`、`ropey 1.6.1`、`tokio 1.54.1`、`serde 1.0.230`、`serde_json 1.0.157`、`toml 0.8.23`、`unicode-width 0.2.0`、`image 0.25.10`、`portable-pty 0.8.1`、`vt100 0.15.2`。
