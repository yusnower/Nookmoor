# Nookmoor

**English** | [简体中文](docs/README.md)

Nookmoor is a desktop workspace for AI agents that speak the [Agent Client Protocol](https://agentclientprotocol.com/). Link a bot to a local project, discuss a change in chat, then dispatch work as task cards. Each card keeps its own conversation, activity log and result.

> [!WARNING]
> **Desktop tasks automatically approve agent permission requests, including file changes and commands.** Nookmoor prefers persistent or session approval when offered. You review results after execution. A project folder sets the working directory but does not confine the agent. Only use trusted agents and projects. For interactive approval, use bot chat or general chat and configure the agent’s own sandbox.

![Nookmoor showing a running task, a task ready for review and a failed task](docs/screenshots/task-board.png)

## Try the browser preview

Use Node.js 22.12+ on the 22.x line, Node.js 24, or Node.js 26+ with pnpm 10.13.1. The preview uses sample data and a simulated agent. It runs without Rust, agent CLIs or credentials.

```sh
git clone https://github.com/yusnower/Nookmoor.git
cd Nookmoor
pnpm install --frozen-lockfile
pnpm dev
```

Open [the local preview](http://127.0.0.1:1420). Select **Forge**, open **Task board** and type a request. Press **Enter** (or **⌘/Ctrl + Enter**) to dispatch it. Open the card to send a follow-up or inspect the activity log. When the result looks right, choose **Complete**.

The preview stores changes in browser local storage. Use sample credentials only. All screenshots here come from this preview.

## Language and appearance

In **Settings → Appearance**, choose English, Simplified Chinese, Traditional Chinese, Japanese, Korean, German, French, Spanish or Brazilian Portuguese. Nookmoor initially follows the first supported system language and falls back to English. You can return to the system language at any time.

Choose **System**, **Light** or **Dark** for the theme. These preferences are saved on this device. Changing the language updates controls in place and leaves drafts, agent messages and conversation history intact.

## Run the desktop app

Install stable Rust and the [Tauri 2 prerequisites for your platform](https://v2.tauri.app/start/prerequisites/). Install and sign in to a compatible agent CLI before starting real work.

```sh
pnpm desktop:dev
```

On first launch, Nookmoor creates three example projects under `~/Nookmoor/`. Open **Settings → Models & agents** to configure an agent. OpenCode uses `opencode acp` by default. The bundled Codex adapter needs Node.js and the local `codex` CLI. Other presets include Claude Code, Gemini CLI, Kimi Code, MiniMax Code and Antigravity.

- **Project bots** keep a working directory and instructions for each project.
- **Task cards** show a result preview, current stage, agent, elapsed time and creation time (hover or focus the relative time for the full local datetime). The footer segmented action opens confirmed stop, retry, append-message and complete actions; menus and tooltips are keyboard accessible. Click the card or focus it and press Enter or Space for the full result, activity log and follow-ups.
- **Chat** supports attachments, Markdown, model selection and interactive permission requests. When composing text with an input method, Enter confirms the candidate. Otherwise Enter sends, Shift+Enter inserts a new line and ⌘/Ctrl + Enter also sends.
- **Usage** shows available provider quotas and local token counts. Set a concurrency limit for each agent.

![Agent, model and reasoning options in the browser preview](docs/screenshots/model-picker.png)

Run `pnpm tauri build` to package the app for your platform. On macOS, `pnpm desktop:build` builds just the app bundle. See the [Chinese release guide](docs/RELEASING.md) for manual test builds and tag-triggered releases.

## Data and permissions

Nookmoor stores conversations, task history and profiles in `nookmoor-data.json` in the application data directory. Environment variables and proxy details are stored in plain text. Prefer your CLI’s login flow and keep the data file private. On upgrade, Nookmoor can copy existing Hive data on first launch.

The desktop app launches local programs and can switch read-only sessions to a writable mode. Agents can request file reads and writes outside the project folder. Agents may forward prompts, files or attachments to their providers. Model discovery and quota refresh can start CLIs, access saved credentials and contact providers in the background. Markdown images can load from remote hosts.

## Development

Read the [development notes](AGENTS.md) for the ACP protocol and the two runtimes. Include tests for changes to approval, persistence or session behavior.

```sh
pnpm typecheck
pnpm test
pnpm build
pnpm test:e2e  # requires Chrome and local port 1420
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked
```

The default tests use local fixtures. Tests that require real agent accounts are ignored by default. See the [security policy](SECURITY.md) to report a vulnerability privately.

## License

Nookmoor is distributed under the [MIT License](LICENSE). The bundled [Codex ACP adapter](src-tauri/vendor/codex-acp/README.md) retains its [Apache-2.0 license](src-tauri/vendor/codex-acp/LICENSE).
