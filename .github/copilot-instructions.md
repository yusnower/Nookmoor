# Reviewing Nookmoor

Prioritize security issues in the Tauri desktop app, its ACP subprocess runtime, and its release workflow.

## ACP permissions and subprocesses

- Treat ACP agent output, `session/update` notifications, tool-call arguments, and permission option lists as untrusted input. Review `session/request_permission` handling so the stdout reader is never blocked, responses are sent exactly once, and cancelling a session responds `cancelled` to every pending permission.
- Task targets (`target.kind == "task"`) auto-approve only the intended allow option (`allow_always` / `allow_session` / `acceptForSession`, then `allow_once` / `accept`) and record it in `permission_history`. Bot chat and global chat must keep explicit user confirmation; flag any path that silently auto-approves them or skips the recorded history. Keep Rust (`pick_auto_approve_option`) and the browser mock behavior in sync.
- Check that agent command construction stays centralized in `build_agent_command`: arguments are not duplicated, `NO_BROWSER=1` cannot be unintentionally dropped, proxy/env injection does not leak into logs or events, and the built-in Codex adapter is never replaced with a runtime `npx` download.
- Review cancellation and concurrency paths for races: queued tasks must cancel immediately, manual completion must not be overwritten by late turn results, and manual completion / cancellation / deletion must prevent a turn from starting.
- Review follow-up handling while a turn is active: steering payloads and queued `pending_turns` must not cross targets, duplicate a turn, or bypass permission checks.

## Paths, files, and links

- Treat repository contents, file paths, Git metadata, attachments, and terminal output as untrusted input. Check canonical path containment and symlinks before reads, writes, and destructive operations.
- Bot `projectPath` must be validated as an existing directory on both frontend and backend; tasks and bot chats must pass it as `session/new` `cwd`, while global chat uses the app-data `workspace/` directory. Flag fallbacks to arbitrary paths or unvalidated `cwd` values.
- Review Tauri IPC commands and capabilities so only the intended operations are exposed, especially `open_path`, `open_url`, `read_local_image`, `prepare_attachments`, and project inspection. External URLs must stay restricted to `http`/`https`/`mailto`; reject `file:`/`javascript:` and check local-path resolution against the target base path.
- Review Markdown and image rendering for script execution, remote loads, and unsafe links. Avoid opening arbitrary local files or exposing data URLs beyond the intended preview.

## Credentials and data handling

- Check for accidental exposure of API keys, OAuth tokens, proxy credentials, cookie values, or absolute user paths in logs, stderr summaries, persisted snapshots, Tauri events, crash output, and CI artifacts.
- Native quota readers access local credential files (for example Kimi Code and MiniMax Code credentials) and may refresh tokens. Review that tokens are only used for the intended quota request, never logged or emitted to the frontend, and that refresh failures are handled without leaking secrets.
- Treat agent-provided environment variables and proxy settings as sensitive configuration; do not newly persist or transmit them outside the configured agent process.

## GitHub Actions and release

- Review changes to workflows for least-privilege token permissions, pinned third-party actions, shell injection via expressions, and execution of untrusted pull-request input. Keep release builds free of private signing secrets and never publish automatically from untrusted refs.
- Cite the affected code and describe the conditions and impact of each finding. Distinguish reachable problems from test-only or development-only code, and note when behavior must be mirrored between the Rust runtime and the browser preview mock.
