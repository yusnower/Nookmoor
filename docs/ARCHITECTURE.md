# Nookmoor Native Shell 架构契约

## 目标与交付边界

本仓库是 BOT 的纯 Rust Native Shell（NSH）全量重构，不依赖 GPUI、Tauri、React 或 QuickJS。首要目标是 macOS AppKit 桌面端；共享领域逻辑保持平台无关，其他 NSH 目标在桌面版验收后扩展。

主项目位于 `code/bot`。迁移前在独立项目中完成全部功能与验证；只有功能一致性、自动化测试、真实 macOS 交互和打包验收全部通过后，才覆盖 `code/bot` 并进行同路径复验。

- NSH 固定为 v0.11.0，所有 `nsh-*` crate 使用同一版本与来源。
- Rust 固定为 1.100.1。
- 核心 ACP、数据模型、任务状态机、权限、会话恢复、配额与 MCP 行为沿用 BOT 当前实现。
- 页面、交互、九语、主题与窗口行为以达到现有 BOT 契约为验收标准。

## 仓库结构

```text
Cargo.toml                 应用 crate + workspace，锁定 nsh-* 版本
crates/core/               nookmoor-core：无 NSH/UI 依赖的完整业务核心
src/
  lib.rs                   #[native_module] 与 App 根组件，仅负责组合
  main.rs                  原生宿主；MCP 参数必须早于平台初始化
  shell.rs                 主窗口、侧栏、页面组合、全局浮层与快捷键
  state/
    app.rs                 AppStore：core 句柄、快照、加载、跨页面草稿与统一异步调用
    stream.rs              普通 Rust 草稿归并，独立于 NSH，完整单元测试
    ui.rs                  路由、抽屉、预览栈、确认与通知
    i18n.rs                九语、语言偏好与文案查询
  ui/
    theme.rs               主题 token 的类型安全访问
    controls.rs            应用自有的按钮、输入、选择、标签、开关等
    overlays.rs            Dialog / Sheet / Menu / Popover / Toast 封装
    markdown.rs            TextView、代码块、图片与链接路由
    icons.rs               统一 SVG 图标资产
  features/
    chat/                  消息流、Composer、模型选择、权限、附件、提及
    tasks/                 看板、卡片、标签、筛选、任务输入、详情
    bots/                  Bot 列表、表单、Bot 页
    settings/              模型与代理、外观、MCP 指南、用量、文件预览
  assets/                  字体、品牌与应用资源
  locales/                 九份词表
 tests/                    Headless 用户路径与模块级交互回归
scripts/                   可重复的 macOS 构建、打包和验证脚本
.tools/                    本地 NSH 工具链，不提交
```

依赖方向：

```text
nookmoor-core ← state / domain helpers ← features ← shell / App
                         ↑
                        ui（只允许依赖展示模型，不访问 core IO）
```

- feature 之间不得互相调用页面私有实现；共享行为下沉到 `state` 或 `ui`。
- `core` 禁止依赖 `nsh-*`、NSView、窗口或页面状态。
- 视图不直接操作 ACP 子进程、数据文件或凭据。

## Core 契约

`crates/core/src/api.rs` 的 `Core` 是 UI 的唯一业务入口。迁移时保留现有方法签名和返回模型，避免业务逻辑与 UI 重写同时发生。

- `Core` 是廉价 `Clone` 句柄，内部持有私有 Tokio runtime；它的 async 方法可在 NSH 引擎执行器中 await。
- `Core::subscribe()` 继续发出与旧桌面端一致的 ACP JSON 事件。
- 事件类型保持 `turn_started`、`session_ready`、`config_update`、`message_delta`、`thought_delta`、`tool_call`、`plan`、`task_phase`、`permission_request`、`permission_resolved`、`turn_finished`、任务更新与 `subagents`。
- Bot 聊天只向 UI 发出轮次生命周期、配置、必要权限交互和最终完成事件；推理、流式文本、工具、计划与子 Agent 过程只在 core 内归并，不进入 Bot 的本地消息记录。
- 默认数据标识为 `dev.nookmoor.desktop`，覆盖 BOT 后直接读取现有数据；`NOOKMOOR_DATA_DIR` 优先覆盖，自动化测试在此目录下为每个应用实例创建独立子目录。
- 自动测试只使用临时目录和合成项目。真实代理、个人项目及已登录账号只用于明确的手工验收。
- 历史数据采纳必须显式启用，不能覆盖目标目录已有数据。

### 必须保持的核心不变量

1. 所有 ACP 会话默认全放开权限：任务、Bot 聊天与普通对话都自动选择允许选项（优先 `allow_always`/会话级允许）并记录历史，不向用户弹出权限询问；仅在没有可用 allow 选项时回退到交互式权限卡。
2. `session/cancel` 有 8 秒兜底；排队任务取消立即结算。
3. Agent 正常结束进入 `review`，只有用户验收后进入 `done`。
4. 普通对话与任务必须续接原 ACP 会话，恢复失败不得回退 `session/new` 或重发 prompt。Bot 聊天采用相反的本地优先契约：每轮独立 `session/new`，只注入本地已完成的用户/助手结果，结束后关闭连接，不持久化原生会话绑定。
5. 每个 Agent 遵守 `maxConcurrent` 排队上限。
6. 迟到事件不得产生幽灵草稿，不得覆盖用户验收、编辑或新轮次。
7. 内置 MCP 仅注入任务与 Bot 聊天会话；凭证不进入日志、错误或持久化。工具覆盖模型/用量查询、任务与标签、Bot 列表、跨 Bot 委派和任务创建；`ask_bot` 在目标 Bot 的任务面板创建带 `Bot: <来源 Bot 名称>` 标签的任务，执行结束后将结果与任务链接返回来源 Bot，双方可相互调用且共享共同深度上限（最多三层）。Bot 执行上下文要求通过 `create_task` 创建任务或 `ask_bot` 委派任务后，持续用 `list_tasks`/`get_task` 定时监听并处理本 Bot 的其他未完成任务；遇到并发/额度限额或网络错误时等待后重试、查询恢复或继续跟进，不直接放弃，也不重复创建同一任务。
8. Codex adapter 随应用分发，运行时不通过 npx 下载；Agent 子进程默认 `NO_BROWSER=1`。
9. Kimi Code 在任务和 Bot 聊天中都使用独立的后台边界跟踪，不能仅凭第一次 `end_turn` 提前结算；其他 Agent 使用标准 ACP 终态，自定义 steering、子会话或额度通知必须来自实际声明的扩展能力。

### Agent ACP 差异与核对

所有 Agent 统一使用 stdio JSON-RPC、`initialize`、`session/new`、`session/prompt` 和 `session/cancel`。恢复与扩展能力按握手声明处理，不用 Agent 名称猜测协议字段。

| Agent | 启动与标准能力 | Nookmoor 专项处理 |
| --- | --- | --- |
| OpenCode | `opencode acp`；load/resume、配置、图片 | `_meta` steering 声明、OpenCode 子会话更新与额度通知 |
| Codex | 随应用分发的 adapter + 本机 `codex`；load/resume、图片 | 不通过 npx 下载；任务标题元数据、配置与额度扩展 |
| Claude Code | 官方 ACP adapter；load/resume、图片 | 标准 ACP 终态；不依赖其私有 prompt queueing |
| Gemini CLI | `gemini --acp`；load、图片 | 标准 ACP；本机配置/扩展阻塞需独立排查，不能用统一超时误判为协议不兼容 |
| Kimi Code | `kimi acp`；load/resume、图片 | `KimiTask` 跟踪 prompt 后的后台续跑、busy、usage 边界与工具退出状态，任务和 Bot 聊天共用 |
| MiniMax Code | `mcode acp`；load/resume、图片 | 仅普通对话/任务使用 `mcode/session/steer`；Bot 聊天始终排队到下一轮 |
| Antigravity | `agy acp`；load/resume、图片 | 标准 ACP 与 `/usage`；兼容 camelCase / snake_case 能力字段 |

合成 fixture 覆盖正常终态、恢复、配置、权限、子会话与 Kimi 后台边界。`real_agent_initialize_handshakes` ignored test 只对真实 CLI 执行 `initialize`，不创建会话或发送 prompt；真实模型请求仍需单独明确验收。

## NSH 状态与异步

`AppStore` 是根组件创建并通过 context 提供的 `Copy` 句柄，封装私有 Signals 与 `Stored<Core>`。视图通过 store 方法读取和请求修改，不直接写共享 Signal。

- `AppData` 快照、草稿表、加载状态、语言与外观由 store 统一持有。
- `StreamState` 是普通 Rust 数据类型，沿用 turn token 精确匹配、完成后快照再清理、空草稿不重建、关闭目标与完成记录有界等规则。
- `Core::subscribe()` 在根组件所有的 `spawn` 任务中消费；事件只在引擎线程更新 Signals。
- Core 的 future 用 NSH `spawn` 驱动。`AppStore` 捕获根 `Owner`，业务调用、事件监听和快照刷新都在该 owner 下运行，不随输入框、页面或弹窗销毁。阻塞启动或文件工作使用 `blocking`，Send 的后台计算使用 `background`；Signal 不跨这些线程捕获。
- 聊天文本、选区和附件按 `AcpTarget` 存在根 store 的 `Stored<HashMap<…>>`，路由、语言或外观切换后恢复；流式 `Signal` 和异步 Core 不跨线程捕获。
- 所有异步返回都核对目标与请求代次。旧请求不得覆盖新页面、新会话或新输入。
- 临时页面状态（筛选、编辑草稿、输入焦点、当前 tab）归页面所有；关闭后仍需保留的状态提升到对应共享 store。
- `List` 行状态按稳定领域 ID 存放，禁止在可回收 cell 内保存行业务状态。

## UI 与交互契约

- `src/ui` 是应用自有样式组件层。feature 使用这些组件，不散落装配 `nsh_base` 的样式细节。
- 所有颜色、字体、圆角与间距来自 `theme.json` 和 `ui/theme.rs`；展示代码不写裸颜色值。
- 普通文本使用 `text`，Markdown 使用 `text_view`，长消息和任务集合使用虚拟化 `list`，输入使用原生 `input`。所有受控文本输入通过 `src/ui/inputs.rs` 的组合态镜像绑定：输入法组词期间的外部改写延后并提交组合后生效，发送/保存/创建/测试等按钮动作先提交组合文本再读取最终值，发送或派发成功后立即清空输入并在失败时恢复。
- 侧栏直接展示 Bots 与对话，右下设置旁提供独立额度按钮和弹层；Bot 首页使用有间距的卡片网格，不把这些入口折叠到额外页面。
- 设置卡片的内容与操作按钮分区，操作区允许换行；并发输入、步进箭头、额度标签保持横排，文本不得溢出卡片。
- Enter 发送、Shift+Enter 换行、Cmd/Ctrl+Enter 发送；IME 组词期间 Enter 只确认候选，不重写正在组合的文本。
- `@` 提及、图片选择/粘贴/拖放、附件上限、文件预览与链接路由保持旧行为；输入框中的 Bot 提及显示为可点击底纹 token，点击可重新打开提及面板更换对象；已发送消息中的 `@Bot`/`@path` 为可点击底纹 span，鼠标悬停显示手型指针，Bot 显示只读基本信息弹层。短用户消息气泡按内容自然宽度单行排版，不允许逐字换行。引用条左侧为直角竖直引用线，不绘制左侧圆角。Bot 聊天/任务中 @ 其他 Bot 时，代理通过 `list_bots`/`ask_bot` 将整理好的上下文委派为目标 Bot 任务面板中的任务，完成后结果返回来源 Bot 继续交流。
- Bot 聊天只展示用户消息和最终助手结果；等待期间保留必要权限卡，不展示推理、工具、计划或子 Agent 过程。每条等待中的用户消息在左下显示独立思考标签，结果消息通过 `replyTo` 引用对应提问；仍有待答消息时末尾显示占位符（待答数量与单行提问列表），多条消息可同时排队而互不覆盖。Bot 支持持久化 `tags`，显示在 Bot 名称后。
- 任务详情内不再额外渲染任务引用卡（行内链接保留并可切换抽屉任务）；抽屉关闭使用受控 `Sheet` 滑出动画，模态弹窗关闭先播放反向退出动画；执行过程展开后的收起按钮在滚动时吸附顶部；鼠标滚轮滚动统一使用更快行高。
- `create_task` 返回 `nookmoor://task/<id>` 链接。消息中的链接和任务引用卡都打开独立任务详情抽屉，并展示实时任务标题、Bot 与状态。
- 任务卡、详情抽屉、模型选择器、权限卡（仅无 allow 选项的回退路径）、标签编辑器、设置表单、确认与通知均覆盖键盘、焦点、禁用、加载、错误与空状态。
- 设置页下拉菜单与触发器同宽且左右边缘对齐；通知固定在应用顶部居中，多条通知以后入在前的方式轻微错位堆叠，不展开占满页面。
- 主内容与设置页面保持干净的纯纸面背景，不使用大面积模糊径向光晕；任务详情抽屉为纯白面板、无外发光阴影，避免背景雾化和正文发灰。
- 每页在 `DESIGN.md` 维护 motion inventory，并验证亮暗主题、最小窗口、长文本及减少动态效果。

### 窗口与原生宿主

- 主窗口默认 1320×860，最小 1040×700。
- 主窗口关闭按钮或 Cmd+W 只最小化，不销毁 Core、任务或 ACP 会话；Dock 恢复同一窗口。
- NSH 窗口采用 `closeOnPress=false`，在 `on_close_press` 中调用 `WindowRef::minimize()`。应用退出使用明确的 quit 路径。
- macOS Cmd+Q、应用菜单和 Dock 行为必须在真实 AppKit 宿主中验收。
- `src/main.rs` 在创建任何平台对象或读取数据前识别 `--nookmoor-mcp` 并进入 stdio relay。
- 打包必须验证 generated runner 与自定义 `cargo run` 宿主都保留 MCP 入口。应用附带独立的 `nookmoor-mcp` 辅助程序，core 优先使用当前可执行文件旁的辅助程序，开发时回退到当前可执行文件；不能改变 MCP 协议来迁就模板。

## 测试与验收

每次变更按影响范围运行：

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
./scripts/nsh.sh check
./scripts/nsh.sh build
./scripts/nsh.sh test
```

UI 用户路径使用 `nsh_testing::Headless`，需要真实输入与截图的路径用 `nsh test --target macos`。headless 通过不证明视觉、IME、原生菜单或窗口行为正确。

覆盖 BOT 前的最低验收：

1. core 原测试与草稿归并测试全部通过。
2. Bot 创建/编辑、普通聊天、Bot 聊天、任务派发/追加/取消/验收、权限、模型切换、附件与预览均有用户路径验证；跨 Bot 委派、任务创建与消息任务引用卡使用合成 ACP fixture 和 Headless 路径验证。
3. 九语与外观切换保留输入草稿和历史；长对话、任务列表回收、窗口最小尺寸不破版。
4. macOS 实机验证中文 IME、文本选择复制、菜单、嵌套浮层 Esc、关闭最小化与 Dock 恢复。
5. 使用合成 ACP fixture 完成真实子进程端到端流程，不依赖个人账号。
6. Release macOS `.app`/DMG 构建、Developer ID 签名、公证贴票、独立数据目录启动和内置 MCP relay 冒烟通过。
7. 核对功能矩阵无未实现的占位页面后，才允许替换 BOT；替换后再次执行同一套验证。
