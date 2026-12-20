# Nookmoor

[English](../README.md) | **简体中文**

Nookmoor 是一个简洁的桌面端 Agent 工作台。它本身不直接调用大模型，而是通过 **Agent Client Protocol（ACP）** 调用你配置在本地的一个个 Agent 代理。每个 Bot 都必须绑定一个本地项目目录——项目就是它的长期记忆。

> [!WARNING]
> **桌面端的任务卡片会自动批准 Agent 请求的操作，包括修改文件和执行命令。** 如果 Agent 提供持续授权选项，Nookmoor 会优先选择它。任务的「待验收」发生在执行之后。项目目录只是工作目录，Agent 可能访问目录外的文件。仅在可信项目中使用可信 Agent。需要逐次查看权限请求时，请使用 Bot 聊天或全局对话，并额外配置 Agent 的沙箱。

![Nookmoor 任务面板](screenshots/task-board.png)

## 核心体验

在「设置 → 外观」中可以选择简体中文、繁體中文、英语、日语、韩语、德语、法语、西班牙语或巴西葡萄牙语。首次启动匹配系统语言列表中的首个受支持语言，找不到时使用英语。手动选择后可重新启用「跟随系统语言」。

主题可选择「跟随系统」「浅色」或「深色」。语言与主题偏好保存在当前设备。界面切换保留输入草稿、对话历史和 Agent 原始回复。

### 1. Bots · 项目即记忆

- 左侧导航栏分为 **Bots** 与 **对话**；Bots 标题右侧的加号用于新建 Bot，不再有底部重复的「新建 Bot」行。
- 创建一个 Bot 时必须选择一个本地项目文件夹，并可以填写角色、头像、主题色与「执行规范」。
- 每次**新建 ACP 会话**（首次聊天/任务、进程重启、切换 Agent 或项目目录）时，Nookmoor 会把 Bot 规范作为上下文的第一个内容块交给 ACP Agent；同一活跃会话中的后续追问只发送用户内容与附件。Agent 的工作目录（`session/new` 的 `cwd`）就是项目目录。
- 创建 Bot 时会读取项目里的 `AGENTS.md` / `README.md` 摘要，方便确认绑定的是正确的项目。
- Bot 页面顶部压缩为单行紧凑 header：头像、名称与角色、项目记忆路径；「聊天 / 任务面板」切换框放在 header 中，右侧只保留项目目录、编辑与更多操作图标。

![绑定项目的 Bot 聊天](screenshots/bot-chat.png)

### 2. 聊天 / 任务面板 · 任务即会话

Bot 页面顶部用分段开关在两种工作方式间切换：

| 聊天 | 任务面板 |
| --- | --- |
| 用来交流、查资料、做判断。 | 发出去的每句话都是一个明确的任务。 |
| 流式回复、附件、可展开的执行过程与权限请求。 | 任务卡片平铺在上方，新任务输入框停靠在页面下方（更高、更易输入），默认只展示未完成任务；卡片只展示最新结果/异常。 |
| 以项目目录作为记忆。 | 每个任务是一张**卡片**，同时也是一段独立的 ACP 对话；点击整张卡片打开普通对话形式的详情抽屉继续追加消息。 |

- **默认筛选未完成**：任务面板默认选中「未完成」（`status !== "done"`，包含排队、执行、待验收、异常、已取消等所有未完成任务），不再默认显示全部；已完成任务保留在「已完成」筛选里。
- **任务自动授权**：任务面板（`target.kind == "task"`）中 Agent 的写入/命令权限请求由后端自动选择允许项（优先 `allow_always` / `acceptForSession`，其次 `allow_once`），记录到任务 `permissionHistory` 后直接继续执行，不再弹出确认卡片或停在「待确认」；Bot 聊天与全局对话仍保留人工确认。
- **AI 任务标题**：派发任务后后台用同一 Agent 的一次性 ACP 会话生成更贴切的中文标题（`task_title_updated`），不是简单截取提示词前缀；浏览器预览同步模拟。
- **子 ACP 日志**：Agent 派生子 ACP（Codex 子会话 / OpenCode child session）时，紧凑卡片不再展示 ACP 数量或子 ACP 列表；打开详情抽屉的「ACP 日志」可查看主 ACP、子 ACP 数量与简单日志。

任务卡片的状态：

- **执行中 / 排队中**：卡片正文显示当前阶段与耗时；达到该 Agent 并发上限时新任务保持「排队中」等待。header 左侧是被动状态图标（不触发打开或停止），只在悬停或键盘聚焦时显示状态说明；footer 右侧分段操作组的主按钮显示状态并提示「点击停止任务」，点击、Enter 或 Space 打开停止确认，取消或 Esc 继续执行，确认后才停止，且 `停止过程中` 防重、失败可重试；下拉菜单中的「提前终止」同样打开确认。不展开冗长的执行日志；不再展示计划（plan）或模式（mode）UI。
- **待确认（兼容旧数据）**：新任务已自动授权直接实施，不再产生新的待确认任务；历史待确认卡片与旧数据仍可正常展示和处理。
- **待验收**：Agent 成功结束一轮后**不会自动标记完成**，而是进入「待验收」并继续留在未完成区展示结果；header 状态图标保持被动展示，footer 分段操作组主按钮是带旗帜图标的「完成」，用户检查结果后点击才进入已完成（代码交付后由用户 review 决定是否完成）。
- **已完成**：header 状态图标与 footer 主按钮展示被动的「已完成」状态，不再出现完成操作；下拉菜单提供「追加消息」与「重新执行」。卡片预览结果，打开任务详情可查看完整 Markdown 结果和历史消息。
- **完成与重试操作**：footer 右侧只有一个分段操作组（主操作 + 下拉箭头）。待验收主按钮带 `IconFlag` 的「完成」（不使用勾选图标），直接完成并保留已有结果与消息记录；直接完成非活动异常/已取消任务会写入「已直接完成。」assistant 记录，底层 `complete_task` 仍保留取消活跃运行并在迟到结果中维持手动完成的能力。异常/已取消主按钮是「重新执行」，下拉提供「追加消息」（打开详情抽屉并聚焦输入框）与「完成」；详情抽屉的待验收完成按钮使用同一「完成」文案与旗帜图标。
- **异常 / 已取消**：展示原因或取消提示与「重新执行」主操作；错误、取消与重试都会作为消息追加进同一个任务会话历史，可随时点开卡片继续对话。
- **任务详情抽屉**：默认「消息」视图，使用普通 `ChatThread + Composer`，支持查看完整历史、追加消息、附件、停止生成以及切换 Agent / 模型 / 模型权重；新增「ACP 日志」切换，展示当前有多少个 ACP 正在运行（主 ACP + 子 ACP）以及主/子 ACP 的简单日志。
- **输入框快捷键**：使用输入法选词时，Enter 仅确认候选词。正常输入时，Enter 发送消息或派发任务，Shift+Enter 换行，⌘/Ctrl + Enter 也可发送；按住重复的 Enter 不会重复提交。对话标题重命名需点击保存按钮或失焦确认。Shift+Enter 支持基础 Markdown 续写：有序列表自动递增序号（`1.` → `2.`）、无序列表/任务列表/引用续行，空列表项退出；任务输入框左上角的旧图标已移除。
- **运行中追加对话**：Agent 正在执行/流式回复时输入框仍可发送（停止按钮与发送按钮同时存在），不必先停止再发。支持 steering 的 Agent（OpenCode、Codex、MiniMax Code）会把追加内容注入当前轮次；其余 Agent 会自动排到当前轮结束后继续执行。浏览器预览与桌面端行为一致。
- **Markdown 链接与文件可打开**：聊天/任务总结里的 Markdown 链接、内联代码路径（如 `src/pages/home.tsx`、`/Users/.../preview.png`、`http://127.0.0.1:5200/...`）与图片都可点击——链接用系统浏览器打开，文件用系统默认应用打开，本地图片直接在聊天中预览（失败降级为可点击文件 chip）；执行步骤里的文件路径同样可点击。

![任务会话详情抽屉](screenshots/task-detail.png)

### 3. 对话 · 通用 ACP Chat

- 不绑定项目目录的普通对话框，支持图片、文本与其他文件作为附件（拖拽或选择文件）。
- 输入框右下角是**唯一的层级模型选择器**（`Agent → 模型 / 模型权重`），在一个子菜单里同时选择模型与模型权重（reasoning effort / thought level），不展示 mode 或 plan 控件。
- **新建对话也可以先选模型和权重再发第一条消息**：`prepare_profile` 会为 Agent 预取并持久化 `configOptions`（`AgentProfile.cachedMeta` + `cachedMetaUpdatedAt`），发送时通过 `configOverrides` 应用到新会话或已有会话；切换模型时后端会先应用模型再应用权重。
- **模型目录缓存与每日刷新**：模型与权重来自 Agent 在 ACP `session/new` 上报的 `configOptions`（Codex 为 `model` + `reasoning_effort`，OpenCode / Claude 为 `model` + `effort`，均带 category），等价于 Agent 的内部目录。CLI 内部命令也能看到部分数据（`codex debug models` 输出含 `supported_reasoning_levels` 的 JSON、`opencode models` 列出模型、`claude --effort/--model` 声明可选值、`gemini --list-models`），但输出格式不统一且部分命令依赖网络，因此 Nookmoor 以 ACP `configOptions` 作为统一来源，并缓存 24 小时：缺失或超过一天时，在选中或查看该 Agent 时后台刷新（应用持续打开时每小时复查）。
- 在同一会话中切换 Agent 会丢弃上一个 Agent 遗留的配置项（`SessionMeta.profileId` 校验），避免把 Codex 的 mode 或模型值应用到 OpenCode 会话。
- 流式回复中的工具调用与思考过程默认折叠为「执行过程 · N 步」，需要时再展开。
- 对话标题可点击重命名，侧边栏按更新时间排序。

![通用对话](screenshots/chat-landing.png)

层级模型选择器（`Agent → 模型 / 模型权重`）：

![层级模型选择器](screenshots/model-picker.png)

### 4. 用量与额度

- Nookmoor 支持两类账户额度来源，并统一规范化为 `AppData.profileQuotas`（`pools` → `meters`，保留 `usedPercent` / `used` / `limit` / `remaining` / `unit` / `window` / `resetsAt` / `status`）：
  - **ACP `quota/status`**：**Codex ACP**（5 小时/周限额与 credits）与 **Claude Code ACP**（5 小时、周限额、按模型周限额与 extra usage）；Agent 主动推送的 `quota/status_update` 也会写入缓存。
  - **原生 `/usage` 限额接口**：**OpenCode**（`opencode api GET /api/experimental/usage/limits`，解析 OpenCode Go 的 5 小时/周/月限额与 Console budgets）、**Kimi Code**（读取已登录凭据并在过期前自动刷新 token，请求 `/usages` 解析 5 小时/周/月限额）、**MiniMax Code**（读取 Token Plan 凭据请求 `coding_plan/remains`，解析 5 小时/周限额）、**反重力**（在 ACP 会话中发送 `/usage` 斜杠命令，解析 Markdown 额度文本中的各组限额与重置时间）。
- 模型选择器左侧（聊天 Composer 与任务输入框）会直接显示当前所选 Agent 的最高占用（最低剩余）额度项的剩余百分比、底部细线剩余进度条与简短重置倒计时（如 `剩余 10% ↻ 5 天`），悬停或键盘聚焦可查看全部额度的完整周期、池名、剩余量与重置时间；没有额度信息时不显示。额度 5 分钟内有效，过期后台刷新（失败有冷却）。
- 侧边栏底部「设置」右侧是「额度」按钮（替换旧的「ACP 就绪」状态），点击打开 320px 紧凑额度 popover：按 Agent / 周期展示剩余百分比、剩余进度条与简短重置倒计时（如 `周 · 剩余 10% · 5 天后重置`，多额度池带池名，缺失/无效/过期重置时间不显示倒计时），缺失或过期时后台刷新，不展示冗长说明。
- 「设置 → 模型与代理」每个模型卡片的「用量」面板与「刷新额度」按钮调用 `refresh_profile_quota`，优先复用活跃会话；未获取到账户额度时只展示由本地会话记录汇总的 **近 5 小时 / 近 7 天 token 用量与请求次数** 作为回退。模型选择器的 Agent 子菜单显示带「剩余」标识的紧凑额度 chips（如 `5 小时 剩余 58%`），模型卡片元信息行沿用上游已用语义的紧凑额度 chips（如 `5 小时 42%`、`周 68%`）。

![模型用量与额度面板](screenshots/settings-usage.png)

### 5. 设置 · 模型与代理

- 每个「模型」都是一个 ACP Agent 代理，可独立配置：
  - 启动命令与参数（每行一个参数）
  - 环境变量（API Key、Base URL 等）
  - **网络代理**：自动以 `HTTP_PROXY` / `HTTPS_PROXY` / `ALL_PROXY`（含小写变量）注入该代理进程
  - 标识色、启用状态、默认模型与 **并发上限**（默认 5，同一 Agent 同时运行的最大轮次数，超出自动排队；仅内部调度使用，不自动切换 Agent，也不在任务/聊天界面展示容量面板；模型卡片在「用量」左侧提供可直接上下点击/输入的并发数字步进器，编辑入口位于卡片右侧更多操作菜单中）
- 支持 **测试连接**：真实启动进程并完成 ACP `initialize` 握手，展示 Agent 名称、版本、协议版本、能力与握手耗时；失败时同时展示 stderr 摘要，便于排查命令、参数或代理问题。
- 内置预设：OpenCode、Codex、Claude Code、Gemini CLI、Kimi Code、MiniMax Code、反重力（Antigravity）、Qwen Code、Goose，也支持任意自定义 ACP 代理。首次启动默认配置 OpenCode / Codex / Claude Code / Gemini CLI / Kimi Code / MiniMax Code / 反重力；旧数据升级时一次性补齐新增的三个默认模型（通过 `profilesRevision` 迁移，不重复添加）。
- **不再内置任何测试模型**：初始模型与历史数据中遗留的测试模型会在启动时自动移除，并迁移到真实 ACP 代理；旧版 Codex/Claude 适配器包名也会自动升级。
- **Codex 使用内置 ACP 适配器**：Nookmoor 内置基于 `@agentclientprotocol/codex-acp@2.16.1` 的[安全修订版](../src-tauri/vendor/codex-acp/README.md)，启动时核对缓存内容并替换旧文件，再用 `node` 运行，同时设置 `CODEX_PATH` 指向本机 `codex` CLI；运行时不再依赖 `npx` / npm registry。模型配置中的网络代理仍会注入适配器进程。

![模型与代理设置](screenshots/settings-models.png)

模型预设（含 Kimi / MiniMax / 反重力）：

![模型预设](screenshots/settings-presets.png)

## 技术栈

- **桌面壳**：Tauri 2（Rust）
- **前端**：React 19 + Vite 8 + TypeScript
- **UI**：Mantine 8 + Tabler Icons + 自定义设计系统
- **数据与路由**：TanStack Query（持久化快照）、TanStack Router（Hash 路由）、TanStack Store（流式会话草稿）
- **ACP 运行时**：Rust + Tokio 子进程、换行分隔 JSON-RPC over stdio
- **包管理**：pnpm

## 快速开始

建议使用 Node.js 22.12+ 和 pnpm 10.13.1。示例截图均来自浏览器预览，使用模拟数据。

```bash
git clone https://github.com/yusnower/Nookmoor.git
cd Nookmoor
pnpm install --frozen-lockfile
```

### 浏览器预览（无需 Rust / API Key）

```bash
pnpm dev
# http://127.0.0.1:1420
```

浏览器预览使用 `src/lib/mock/` 中的模拟引擎（仅用于网页端预览，不会随桌面端发布为模型），完整模拟流式输出、工具调用、权限请求、取消、任务会话追加与模型选择，数据保存在 `localStorage`。首次打开即可看到 3 个示例 Bot、任务卡片与对话。

### 桌面端开发

请安装稳定版 Rust 和 [Tauri 2 的系统依赖](https://v2.tauri.app/start/prerequisites/)。

```bash
pnpm desktop:dev      # tauri dev
pnpm tauri build      # 按当前平台打包
pnpm desktop:build    # 仅 macOS，生成 Nookmoor.app
```

GitHub Actions 三端试包、版本标签正式发版与 macOS 签名 Secrets 配置见[发布指南](RELEASING.md)。

桌面端会真实启动本地 ACP 进程。首次启动时，Nookmoor 会在 `~/Nookmoor/` 下创建三个示例项目（`atlas-research`、`aurora-web`、`muse-studio`，已存在则不会覆盖）并写入示例 Bot、任务卡片与对话；默认模型为 **OpenCode**，同时预置 **Codex / Claude Code / Gemini CLI / Kimi Code / MiniMax Code / 反重力**。

- OpenCode 直接使用本机 `opencode acp`。
- Codex 使用 Nookmoor 内置的 Codex ACP 适配器（`command: "codex-acp"`）驱动本机 `codex` CLI：需要本机已安装并登录 `codex`（Nookmoor 会自动寻找 `CODEX_PATH`/`codex`，也可在环境变量中显式填写 `CODEX_PATH`）；若网络需要代理，请在模型编辑面板填写网络代理，例如 `http://127.0.0.1:7890`。
- 旧版 Codex 的 `npx -y ...codex-acp` 配置会在启动时自动迁移为 `codex-acp`，保留原有的代理与环境变量。
- Nookmoor 不展示 mode / plan 控件；若某个 Agent 默认会话处于只读模式（例如 Codex 的 `read-only`），建立会话后会自动提升到最低限度的可写模式（如 Codex 的 `agent`）。聊天时由你答复 Agent 发出的权限请求，任务卡片会自动授权。

## 测试

```bash
pnpm typecheck        # TypeScript 类型检查
pnpm test             # 内置适配器离线回归与 Vitest 单元测试
pnpm test:e2e         # Playwright：浏览器预览端到端测试，含多语言、外观和输入法（使用本机 Chrome）
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked  # Rust 集成测试使用本地模拟 Agent

# 可选：在本机用真实 OpenCode / Codex 走通完整 ACP 链路（需要对应 CLI、登录与网络）
cd src-tauri && NOOKMOOR_CODEX_PROXY=http://127.0.0.1:7890 cargo test --lib real_ -- --ignored --nocapture
```

> `pnpm test:e2e` 默认使用本机已安装的 Chrome（`channel: 'chrome'`），需要可用的 1420 端口；服务未启动时会自动执行 `pnpm dev`。

## ACP 协议实现

Nookmoor 的 Rust 端位于 `src-tauri/src/acp.rs`，为每个会话维护一个 ACP 子进程（按需启动，空闲时保留以便继续对话）：

| 方向 | 方法 | 说明 |
| --- | --- | --- |
| Client → Agent | `initialize` | 协商协议版本，声明 `fs.readTextFile` / `fs.writeTextFile`，不声明终端能力 |
| Client → Agent | `session/new` | 以 Bot 的项目目录或全局 workspace 作为 `cwd`，读取 `configOptions` / `models` / `modes` |
| Client → Agent | `session/prompt` | 发送内容块并等待 `stopReason` 与可选 `usage` |
| Client → Agent | `session/cancel` | 通知取消；8 秒未响应则结束进程并将会话结算为取消 |
| Client → Agent | `session/set_config_option` / `session/set_model` / `session/set_mode` | 会话内动态切换模型/模型权重与应用持久化偏好（UI 只暴露模型与模型权重） |
| Client → Agent | `quota/status` | 查询账户额度池与限额窗口（5 小时 / 周 / 月 / credits / 重置时间） |
| Agent → Client | `quota/status_update` | Agent 主动推送额度变更，写入 `profileQuotas` 缓存 |
| Agent → Client | `session/update` | 流式 `agent_message_chunk`、`agent_thought_chunk`、`tool_call`、`tool_call_update`、`plan`、`config_option_update`、`current_mode_update`；Codex `subagent_spawned` / `subagent_update` / `subagent_state_update` 与子会话更新 |
| Agent → Client | `opencode/session/child_update` | OpenCode 子会话状态与工具/消息更新（initialize `clientCapabilities._meta["opencode/child-session-updates"] = true` 后启用），用于详情抽屉 ACP 日志 |
| Agent → Client | `session/request_permission` | 任务会自动批准，聊天由用户选择。取消会话时回传 `cancelled` |
| Agent → Client | `fs/read_text_file` / `fs/write_text_file` | 在客户端侧执行并返回结果 |

其他要点：

- **Prompt 包装**：只有在为 Bot 聊天 / 任务**新建 ACP 会话**时才使用多个内容块：`[Nookmoor Bot 执行上下文]`（Bot 名称、角色、记忆目录、模式与执行规范）→ 附件块 → **最后一个块是用户原始请求**。同一活跃 ACP 会话中的追问、追加对话与重试只发送用户内容与附件，不再重复附加执行上下文（进程退出、切换 Agent 或应用重启后需要新建 ACP 会话时才重新附带）。全局对话不包装，直接发送文本与附件。
- **会话与任务消息**：每个任务保存完整 `messages` 对话历史（`Task.messages`）；完成、异常、取消都会写入 assistant 消息。旧数据里只有 `result` / `error` 的任务会在启动时自动合成历史消息。任务重试与追加对话都通过 `send_task_message` 追加一条用户消息并继续同一个 ACP 会话（进程重启后则新建会话）。
- **模型/权重选择与配置持久化**：每个目标（对话 / Bot 聊天 / 任务）的 `SessionMeta` 会持久化 `configValues` 与 `profileId`，并在新 ACP 会话建立时重放；显式 `configOverrides`（模型 + 模型权重）在 `session/prompt` 前按「模型优先、权重其次」的顺序应用。`AgentProfile.cachedMeta` 与 `cachedMetaUpdatedAt` 缓存模型/权重目录与刷新时间，24 小时过期后通过 `prepare_profile` 后台刷新；修改 Agent 启动命令或参数时自动清除旧缓存。深度/思考强度等权重选项来自 ACP `configOptions` 的 `thought_level` category（id 可能为 `effort` / `reasoning_effort` / `thought_level`），界面直接使用 Agent 上报的原生权重名称与类型（如 Codex 的 `Low / Medium / High / Xhigh / Max / Ultra / Persistent`、Claude 的 `Default / Low / ...`、Kimi 的 `Thinking Low / High / Max`、MiniMax 的 `Low / Medium / ...`），不做中文转译。
- **账户额度与本地用量**：通过 `refresh_profile_quota` 命令查询 ACP `quota/status`（优先复用活跃会话，否则启动临时会话），并监听 ACP `quota/status_update` 通知更新 `AppData.profileQuotas` 缓存；模型卡片「用量」面板与模型选择器子菜单显示额度池/meters（5 小时、周限额、重置时间、百分比、credits）以及本地会话的 5 小时/7 天 token 用量。如果 ACP 和原生接口均无法获取额度，则只显示本地用量。
- **事件流**：Rust 通过 Tauri 事件 `acp-event` 推送 `turn_started` / `session_ready` / `message_delta` / `thought_delta` / `tool_call` / `plan` / `permission_request` / `permission_resolved` / `config_update` / `subagents` / `task_title_updated` / `turn_finished`；前端 `streamStore` 归并草稿，回合结束后先重新拉取持久化快照再清除草稿，避免闪烁。`plan` 事件仍被收集用于兼容/诊断，但界面不再展示计划或模式。子 ACP 更新会持久化到 `Task.subagents` 与 assistant 消息，主轮次步骤与文本不会被污染。
- **环境变量与 PATH**：桌面端启动代理前会补充常见 PATH（Homebrew、`~/.local/bin`、OpenCode、Bun、Cargo、Volta、nvm 最新版本等），并按模型配置注入环境变量与代理变量。所有 ACP 子进程默认注入 `NO_BROWSER=1`（模型自定义环境变量可覆盖），禁止 Agent 在后台探测模型或建立会话时自动打开浏览器发起 Google 等 OAuth 登录；需要登录时请在终端中手动完成对应 CLI 登录。
- **启动参数**：`build_agent_command` 是唯一组装命令行的地方，参数只传入一次；`spawn_live` 与 `test_profile` 不再重复追加。`codex-acp` 会解析为 `node <应用数据目录>/agents/codex-acp-2.16.1.mjs` 并设置 `CODEX_PATH`。握手超时 60s、`session/new` 超时 75s。
- **Codex 适配器内置**：`src-tauri/vendor/codex-acp/` 保存 `@agentclientprotocol/codex-acp@2.16.1` bundle 与许可证，通过 `include_bytes!` 编译进应用，不依赖运行时网络下载。
- **测试 fixture**：`scripts/acp-demo-agent.mjs` 仅作为 Rust 自动化测试的零依赖 ACP Agent fixture（`#[cfg(test)]` 下释放到临时目录），**不会**被打包进桌面应用，也不会出现在模型列表中。

### 默认模型预设

| 名称 | 启动命令 |
| --- | --- |
| OpenCode（默认） | `opencode acp` |
| Codex | `codex-acp`（Nookmoor 内置 `@agentclientprotocol/codex-acp@2.16.1` + 本机 `codex` CLI） |
| Claude Code | `npx -y @agentclientprotocol/claude-agent-acp` |
| Gemini CLI | `gemini --acp` |
| Kimi Code | `kimi acp` |
| MiniMax Code | `mcode acp` |
| 反重力 | `agy acp`（Antigravity CLI） |
| Qwen Code | `qwen --acp` |
| Goose | `goose acp` |

桌面端启动代理时会补充 `~/.kimi-code/bin`、`~/.minimax-code/bin`、`~/.minimax/bin`、`~/.local/bin` 等 PATH 目录，GUI 启动也能找到 Kimi / MiniMax / Antigravity 的 CLI。实际可用性取决于对应 CLI 是否已安装并完成登录；在「设置 → 模型与代理」中点击「测试」即可验证握手。

## 目录结构

```text
.
├── scripts/
│   └── acp-demo-agent.mjs          # 仅供 Rust 自动化测试使用的 ACP fixture（不随应用发布）
├── src/                            # React 前端
│   ├── components/
│   │   ├── bots/                   # Bot 头部、聊天视图、任务面板、任务卡片、任务会话抽屉、Bot 表单
│   │   ├── chat/                   # 消息、活动折叠、权限卡片、输入框、层级模型选择器、附件
│   │   ├── layout/                 # AppShell 与侧边栏
│   │   ├── settings/               # 模型配置弹窗
│   │   ├── Markdown.tsx            # Markdown + GFM + 代码高亮 + 复制按钮
│   │   └── ...
│   ├── lib/
│   │   ├── bridge.ts / tauriBridge.ts   # 前端 → Tauri IPC
│   │   ├── sessionMeta.ts / useModelPicker.ts  # 模型选项提取与选择状态
│   │   ├── mock/                   # 浏览器预览引擎与种子数据
│   │   ├── streamStore.ts          # TanStack Store：流式草稿状态机
│   │   ├── appData.ts              # TanStack Query 快照
│   │   └── ...
│   ├── pages/                      # BotPage、BotsIndex、ChatLanding、ChatConversation、Settings
│   └── styles/                     # 设计令牌与页面样式
├── src-tauri/
│   ├── src/
│   │   ├── acp.rs                  # ACP 进程/会话/权限/配置/事件
│   │   ├── commands.rs             # Tauri commands（含 prepare_profile / send_task_message）
│   │   ├── store.rs                # 持久化、种子数据、示例项目、内置适配器释放
│   │   ├── models.rs               # 与前端一致的 camelCase 数据模型
│   │   └── acp_tests.rs            # ACP 集成测试（fixture 常规用例 + 本机真实 OpenCode/Codex 可选冒烟）
│   ├── vendor/codex-acp/           # 内置 Codex ACP 适配器 bundle 与 LICENSE
│   └── tauri.conf.json
├── tests/e2e/nookmoor.spec.ts       # Playwright 端到端测试
└── ...
```

## 数据与隐私

- 所有 Bot、对话、任务会话与模型配置都保存在本机：
  - 桌面端：`~/Library/Application Support/dev.nookmoor.desktop/nookmoor-data.json`（macOS，其他平台为对应的应用数据目录）
  - 浏览器预览：`localStorage`
- 从旧版 Hive 升级时，首次启动会自动把旧的 `dev.hive.desktop/hive-data.json`（或同一数据目录下的 `hive-data.json`）复制为 `nookmoor-data.json`，不会覆盖已经存在的 Nookmoor 数据。
- 消息、附件和项目上下文交给本地 Agent 后，Agent 可能把内容发送给外部服务。刷新模型与额度可能启动本地 CLI、读取登录凭据、刷新令牌并访问服务商接口。Markdown 远程图片也可能触发网络请求。
- 模型设置中的环境变量和代理地址随其他会话数据以明文保存。请优先使用 CLI 的登录功能，勿在预览中输入真实密钥，勿分享应用数据文件。
- 删除 Bot 只删除 Nookmoor 中的记录与任务卡片，**不会删除本地项目目录**。

## 设计说明

- 左侧深松林色导航栏与浅暖纸张画布形成对比，青柠色只用于品牌标记、运行状态与关键确认。
- 使用 Manrope 作为界面字体，Instrument Serif 斜体只出现在对话首页的展示标题与空状态中，增加一点编辑感而不影响信息密度。
- 任务卡片采用统一的紧凑高度（低于旧版 238px）：header 单行显示被动状态图标、截断标题与通用更多菜单；footer 左侧显示 Agent、耗时和相对创建时间（悬停/聚焦显示含年份与秒的完整本地时间），右侧为单一分段操作组（主操作 + 下拉菜单）。点击卡片，或将焦点移到卡片后按 Enter 或空格键，可在详情抽屉查看完整结果与 ACP 日志。
- 权限请求使用琥珀色卡片，与普通消息视觉区分，同时保持与任务卡片同一套圆角、描边与按钮语言；仅 Bot 聊天与全局对话需要人工确认，任务面板会自动授权并直接实施。
- 模型与模型权重收敛为输入框右下角的单个层级筛选按钮，避免多组下拉控件挤压输入区域。

## 贡献和安全

提交改动前，请阅读 [开发约定](../AGENTS.md)，运行相关测试，并说明操作系统和验证结果。请按 [安全报告说明](../SECURITY.md) 私下提交安全问题，公开 Issue 中不要附上凭据、会话或个人路径。

## 许可证

Nookmoor 采用 [MIT 许可证](../LICENSE)。内置的 [Codex ACP 适配器](../src-tauri/vendor/codex-acp/README.md) 保留上游的 [Apache-2.0 许可证](../src-tauri/vendor/codex-acp/LICENSE)。
