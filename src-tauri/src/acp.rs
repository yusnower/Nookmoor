use crate::models::*;
use crate::store;
use crate::AppState;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::{Local, NaiveDateTime, SecondsFormat, TimeZone, Utc};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::oneshot;
use uuid::Uuid;

const MAX_STDERR_LINES: usize = 48;

/* ---------------------------------- types ---------------------------------- */

#[derive(Clone, Default)]
pub struct AcpManager {
    pub sessions: Arc<Mutex<HashMap<String, Arc<Session>>>>,
    pub pending_permissions: Arc<Mutex<HashMap<String, PendingPermission>>>,
    /// Runtime concurrency limiter per ACP profile (max parallel turns across all targets).
    pub profile_slots: Arc<Mutex<HashMap<String, ProfileSlotState>>>,
    pub profile_limits: Arc<Mutex<HashMap<String, usize>>>,
}

#[derive(Default)]
pub struct ProfileSlotState {
    pub active: usize,
    pub waiters: VecDeque<oneshot::Sender<()>>,
}

pub struct ProfileSlotPermit {
    manager: AcpManager,
    profile_id: String,
}

impl Drop for ProfileSlotPermit {
    fn drop(&mut self) {
        self.manager.release_profile_slot(&self.profile_id);
    }
}

pub struct PendingPermission {
    pub session_key: String,
    pub connection_id: String,
    pub rpc_id: Value,
    pub request: PermissionRequestInfo,
    pub stdin: Arc<tokio::sync::Mutex<ChildStdin>>,
}

#[derive(Clone)]
pub struct FollowupInput {
    pub user_text: String,
    pub attachments: Vec<Attachment>,
}

pub struct Session {
    pub key: String,
    pub target: AcpTarget,
    pub profile_id: String,
    pub cwd: PathBuf,
    pub live: Mutex<Option<Arc<LiveSession>>>,
    pub turn_lock: tokio::sync::Mutex<()>,
    pub cancel_requested: AtomicBool,
    pub turn_seq: AtomicU64,
    pub current_turn: Mutex<Option<u64>>,
    /// Channel for follow-ups sent while a turn is actively streaming.
    pub followup_tx: Mutex<Option<tokio::sync::mpsc::UnboundedSender<FollowupInput>>>,
    /// Follow-ups that could not be steered (or arrived between turns) run automatically after the active turn.
    pub pending_turns: Mutex<VecDeque<TurnRequest>>,
    pub runner_active: AtomicBool,
}

impl Session {
    fn new(key: String, target: AcpTarget, profile_id: String, cwd: PathBuf) -> Self {
        Self {
            key,
            target,
            profile_id,
            cwd,
            live: Mutex::new(None),
            turn_lock: tokio::sync::Mutex::new(()),
            cancel_requested: AtomicBool::new(false),
            turn_seq: AtomicU64::new(0),
            current_turn: Mutex::new(None),
            followup_tx: Mutex::new(None),
            pending_turns: Mutex::new(VecDeque::new()),
            runner_active: AtomicBool::new(false),
        }
    }

    pub async fn shutdown(&self) {
        self.cancel_requested.store(true, Ordering::SeqCst);
        let live = { self.live.lock().unwrap().take() };
        if let Some(live) = live {
            live.kill().await;
        }
    }
}

pub struct LiveSession {
    pub connection_id: String,
    pub child: tokio::sync::Mutex<Child>,
    pub stdin: Arc<tokio::sync::Mutex<ChildStdin>>,
    pub pending_rpc: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>,
    pub next_rpc_id: AtomicU64,
    pub session_id: OnceLock<String>,
    pub agent_info: Mutex<Option<Value>>,
    pub agent_capabilities: Mutex<Value>,
    pub initialize_meta: Mutex<Option<Value>>,
    pub alive: Arc<AtomicBool>,
    pub stderr_tail: Arc<Mutex<VecDeque<String>>>,
    pub active_turn: Arc<Mutex<Option<TurnAccumulator>>>,
    pub config_options: Arc<Mutex<Option<Value>>>,
    pub models: Arc<Mutex<Option<Value>>>,
    pub modes: Arc<Mutex<Option<Value>>>,
}

impl LiveSession {
    pub async fn kill(&self) {
        self.alive.store(false, Ordering::SeqCst);
        let mut child = self.child.lock().await;
        let _ = child.start_kill();
        let _ = child.wait().await;
    }
}

#[derive(Default, Clone)]
pub struct TurnAccumulator {
    pub assistant_text: String,
    pub reasoning: String,
    pub steps: Vec<ToolStep>,
    pub plan: Vec<PlanEntry>,
    pub subagents: Vec<ChildAgent>,
    pub permissions: Vec<PermissionRecord>,
}

pub struct TurnRequest {
    pub target: AcpTarget,
    pub profile: AgentProfile,
    pub cwd: PathBuf,
    /// Raw user input for this turn; prompt blocks are built once we know whether a fresh ACP session is needed.
    pub user_text: String,
    pub attachments: Vec<Attachment>,
    /// `[Nookmoor Bot 执行上下文]` payload for bot chats/tasks, `None` for global conversations. It is
    /// only attached to prompts that start a brand-new ACP session.
    pub frame: Option<FrameInfo>,
    pub meta_prefs: Option<SessionMeta>,
    /// Explicit session config choices made in the UI for this turn (e.g. model picked before/after a session existed).
    pub config_overrides: HashMap<String, Value>,
    pub message_id: String,
    pub started_at: String,
}

#[derive(Clone)]
pub struct FrameInfo {
    pub bot_name: String,
    pub bot_role: String,
    pub project_path: String,
    pub protocol: String,
    /// "task" or "chat"
    pub mode: &'static str,
}

struct FinishOutcome {
    stop_reason: String,
    cancelled: bool,
    error: Option<String>,
    usage: Option<Value>,
    acc: TurnAccumulator,
    duration_ms: u64,
}

/* ------------------------------- ACP emitting ------------------------------- */

pub fn emit_acp<R: Runtime>(app: &AppHandle<R>, target: &AcpTarget, payload: Value) {
    let mut map = match payload {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    map.insert("target".to_string(), serde_json::to_value(target).unwrap_or(Value::Null));
    let _ = app.emit("acp-event", Value::Object(map));
}

fn emit_permission_resolved<R: Runtime>(
    app: &AppHandle<R>,
    target: &AcpTarget,
    request_id: &str,
    option_id: Option<String>,
    option_name: Option<String>,
    cancelled: bool,
) {
    emit_acp(
        app,
        target,
        json!({
            "type": "permission_resolved",
            "requestId": request_id,
            "optionId": option_id,
            "optionName": option_name,
            "cancelled": cancelled,
        }),
    );
}

/* ------------------------------ JSON-RPC helpers ---------------------------- */

async fn send_json_line(stdin: &Arc<tokio::sync::Mutex<ChildStdin>>, value: &Value) -> Result<(), String> {
    let mut payload = serde_json::to_string(value).map_err(|e| format!("序列化 JSON-RPC 消息失败：{e}"))?;
    payload.push('\n');
    let mut guard = stdin.lock().await;
    guard
        .write_all(payload.as_bytes())
        .await
        .map_err(|e| format!("写入 ACP 代理失败：{e}"))?;
    guard.flush().await.map_err(|e| format!("刷新 ACP 代理输入失败：{e}"))?;
    Ok(())
}

async fn send_rpc_response(stdin: &Arc<tokio::sync::Mutex<ChildStdin>>, id: Value, result: Value) -> Result<(), String> {
    send_json_line(stdin, &json!({"jsonrpc": "2.0", "id": id, "result": result})).await
}

async fn send_rpc_error(
    stdin: &Arc<tokio::sync::Mutex<ChildStdin>>,
    id: Value,
    code: i64,
    message: &str,
) -> Result<(), String> {
    send_json_line(
        stdin,
        &json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    )
    .await
}

async fn rpc_call(live: &LiveSession, method: &str, params: Value, timeout: Option<Duration>) -> Result<Value, String> {
    if !live.alive.load(Ordering::SeqCst) {
        return Err("ACP 代理进程已退出".to_string());
    }
    let id = live.next_rpc_id.fetch_add(1, Ordering::SeqCst);
    let (tx, rx) = oneshot::channel();
    live.pending_rpc.lock().unwrap().insert(id, tx);
    let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    if let Err(error) = send_json_line(&live.stdin, &request).await {
        live.pending_rpc.lock().unwrap().remove(&id);
        return Err(error);
    }

    let receive = async {
        match rx.await {
            Ok(result) => result,
            Err(_) => Err("ACP 连接已关闭".to_string()),
        }
    };

    match timeout {
        Some(duration) => match tokio::time::timeout(duration, receive).await {
            Ok(result) => result,
            Err(_) => {
                live.pending_rpc.lock().unwrap().remove(&id);
                Err(format!("等待 ACP 代理响应超时（{method}）"))
            }
        },
        None => receive.await,
    }
}

fn id_key(id: &Value) -> String {
    match id {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn push_stderr(tail: &Arc<Mutex<VecDeque<String>>>, line: String) {
    if let Ok(mut guard) = tail.lock() {
        if guard.len() >= MAX_STDERR_LINES {
            guard.pop_front();
        }
        guard.push_back(line.chars().take(400).collect());
    }
}

fn stderr_tail_string(tail: &Arc<Mutex<VecDeque<String>>>) -> Option<String> {
    let guard = tail.lock().ok()?;
    if guard.is_empty() {
        return None;
    }
    let text = guard.iter().cloned().collect::<Vec<_>>().join("\n");
    if text.trim().is_empty() {
        None
    } else {
        Some(text.chars().rev().take(1600).collect::<Vec<_>>().into_iter().rev().collect())
    }
}

/* ----------------------------- process launching ---------------------------- */

fn build_path_env() -> String {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for dir in [
        "/opt/homebrew/bin",
        "/opt/homebrew/sbin",
        "/usr/local/bin",
        "/usr/bin",
        "/bin",
        "/usr/sbin",
        "/sbin",
    ] {
        dirs.push(PathBuf::from(dir));
    }
    if !home.is_empty() {
        let home_path = PathBuf::from(&home);
        for rel in [
            ".local/bin",
            ".opencode/bin",
            ".kimi-code/bin",
            ".minimax-code/bin",
            ".minimax/bin",
            ".bun/bin",
            ".cargo/bin",
            ".volta/bin",
            "Library/pnpm",
            ".local/share/fnm/aliases/default/bin",
            ".fnm/aliases/default/bin",
            ".asdf/shims",
        ] {
            dirs.push(home_path.join(rel));
        }
        // Pick the newest installed nvm node version, if any.
        if let Ok(entries) = std::fs::read_dir(home_path.join(".nvm/versions/node")) {
            let mut versions: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
            versions.sort();
            if let Some(latest) = versions.last() {
                dirs.push(latest.join("bin"));
            }
        }
    }
    if let Ok(existing) = std::env::var("PATH") {
        for part in std::env::split_paths(&existing) {
            if !dirs.contains(&part) {
                dirs.push(part);
            }
        }
    }
    std::env::join_paths(dirs)
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|_| std::env::var("PATH").unwrap_or_default())
}

fn find_executable(name: &str) -> Option<PathBuf> {
    let path_env = build_path_env();
    for dir in std::env::split_paths(&path_env) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let exe = dir.join(format!("{name}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

fn profile_env_value<'a>(profile: &'a AgentProfile, key: &str) -> Option<&'a str> {
    profile
        .env
        .iter()
        .find(|e| e.key.trim() == key)
        .map(|e| e.value.trim())
        .filter(|v| !v.is_empty())
}

fn resolve_codex_program(profile: &AgentProfile) -> Option<PathBuf> {
    if let Some(value) = profile_env_value(profile, "CODEX_PATH") {
        return Some(PathBuf::from(value));
    }
    if let Ok(value) = std::env::var("CODEX_PATH") {
        if !value.trim().is_empty() {
            return Some(PathBuf::from(value.trim()));
        }
    }
    find_executable("codex")
}

pub(crate) fn build_agent_command(profile: &AgentProfile, cwd: &Path, codex_adapter_path: &Path) -> Result<Command, String> {
    let raw_command = profile.command.trim();
    let mut cmd = if raw_command == "codex-acp" {
        let node = find_executable("node").ok_or_else(|| {
            "内置 Codex ACP 适配器需要 Node.js，但找不到 `node` 命令。请先安装 Node.js。".to_string()
        })?;
        let codex_path = resolve_codex_program(profile).ok_or_else(|| {
            "找不到本机 `codex` CLI。请先安装并登录 Codex（例如 `brew install codex` 或 `npm i -g @openai/codex`）。"
                .to_string()
        })?;
        let mut command = Command::new(node);
        command.arg(codex_adapter_path);
        command.args(&profile.args);
        if profile_env_value(profile, "CODEX_PATH").is_none() && std::env::var("CODEX_PATH").is_err() {
            command.env("CODEX_PATH", codex_path);
        }
        command
    } else {
        let mut command = Command::new(raw_command);
        command.args(&profile.args);
        command
    };
    cmd.current_dir(cwd);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.kill_on_drop(true);
    cmd.env("PATH", build_path_env());
    // Agent CLIs must never pop open a browser (e.g. Gemini's Google OAuth login) while Nookmoor
    // probes models or runs a session. Users can still override NO_BROWSER explicitly in profile env.
    cmd.env("NO_BROWSER", "1");
    for env in &profile.env {
        let key = env.key.trim();
        if !key.is_empty() {
            cmd.env(key, &env.value);
        }
    }
    let proxy = profile.proxy.trim();
    if !proxy.is_empty() {
        for key in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"] {
            cmd.env(key, proxy);
        }
    }
    Ok(cmd)
}

fn spawn_error_message(program: &str, error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        format!(
            "找不到启动命令 `{program}`。请确认它已安装，或在「设置 → 模型与代理」中检查该模型的启动命令。"
        )
    } else {
        format!("无法启动 ACP 代理 `{program}`：{error}")
    }
}

/* ------------------------------ meta utilities ------------------------------ */

fn config_option_priority(id: &str) -> u8 {
    if id == "model" {
        0
    } else if matches!(id, "thought_level" | "effort" | "reasoning_effort" | "reasoning") {
        1
    } else if id == "mode" {
        2
    } else {
        3
    }
}

/// Model must be applied before model weight/effort (weight options may depend on the selected model).
fn ordered_config_entries(values: &HashMap<String, Value>) -> Vec<(String, Value)> {
    let mut entries: Vec<(String, Value)> = values.iter().map(|(key, value)| (key.clone(), value.clone())).collect();
    entries.sort_by(|(a, _), (b, _)| {
        config_option_priority(a)
            .cmp(&config_option_priority(b))
            .then_with(|| a.cmp(b))
    });
    entries
}

fn cache_profile_meta(profile: &mut AgentProfile, meta: SessionMeta) {
    profile.cached_meta = Some(meta);
    profile.cached_meta_updated_at = Some(store::now_iso());
}


fn derive_config_values(config_options: &Option<Value>) -> Option<HashMap<String, Value>> {
    let Some(Value::Array(options)) = config_options else {
        return None;
    };
    let mut values = HashMap::new();
    for option in options {
        if let (Some(id), Some(current)) = (option.get("id").and_then(|v| v.as_str()), option.get("currentValue")) {
            if current.is_string() || current.is_boolean() {
                values.insert(id.to_string(), current.clone());
            }
        }
    }
    if values.is_empty() {
        None
    } else {
        Some(values)
    }
}

fn meta_from_live(profile_name: &str, profile_id: Option<&str>, live: &LiveSession) -> SessionMeta {
    let config_options = live.config_options.lock().unwrap().clone();
    let config_values = derive_config_values(&config_options);
    let agent_info = live.agent_info.lock().unwrap().clone();
    let agent_capabilities = live.agent_capabilities.lock().unwrap().clone();
    let agent_name = agent_info
        .as_ref()
        .and_then(|info| info.get("name").and_then(|v| v.as_str()))
        .map(|s| s.to_string())
        .unwrap_or_else(|| profile_name.to_string());
    let agent_version = agent_info
        .as_ref()
        .and_then(|info| info.get("version").and_then(|v| v.as_str()))
        .map(|s| s.to_string());
    SessionMeta {
        config_options,
        models: live.models.lock().unwrap().clone(),
        modes: live.modes.lock().unwrap().clone(),
        config_values,
        agent_name: Some(agent_name),
        agent_version,
        agent_capabilities: Some(agent_capabilities),
        profile_id: profile_id.map(|id| id.to_string()),
    }
}

fn model_display_name(meta: &SessionMeta) -> Option<String> {
    let options = meta.config_options.as_ref()?.as_array()?;
    let model_option = options
        .iter()
        .find(|o| o.get("category").and_then(|v| v.as_str()) == Some("model") || o.get("id").and_then(|v| v.as_str()) == Some("model"))?;
    let current = model_option.get("currentValue").and_then(|v| v.as_str())?;
    let entries = model_option.get("options")?.as_array()?;
    for entry in entries {
        if let Some(group) = entry.get("options").and_then(|v| v.as_array()) {
            if let Some(found) = group.iter().find(|o| o.get("value").and_then(|v| v.as_str()) == Some(current)) {
                return found.get("name").and_then(|v| v.as_str()).map(|s| s.to_string());
            }
        } else if entry.get("value").and_then(|v| v.as_str()) == Some(current) {
            return entry.get("name").and_then(|v| v.as_str()).map(|s| s.to_string());
        }
    }
    None
}

fn set_config_option_value(meta: &mut SessionMeta, config_id: &str, value: &Value) {
    let mut values = meta.config_values.clone().unwrap_or_default();
    values.insert(config_id.to_string(), value.clone());
    meta.config_values = Some(values);
    if let Some(Value::Array(options)) = meta.config_options.as_mut() {
        for option in options {
            if option.get("id").and_then(|v| v.as_str()) == Some(config_id) {
                option["currentValue"] = value.clone();
            }
        }
    }
}

/* ------------------------------- tool updates ------------------------------- */

fn tool_step_from_update(prev: Option<&ToolStep>, update: &Value) -> ToolStep {
    let mut step = prev.cloned().unwrap_or_default();
    if let Some(id) = update.get("toolCallId").and_then(|v| v.as_str()) {
        step.tool_call_id = id.to_string();
    }
    if let Some(title) = update.get("title").and_then(|v| v.as_str()) {
        if !title.is_empty() {
            step.title = title.to_string();
        }
    }
    if step.title.is_empty() {
        step.title = "工具调用".to_string();
    }
    if let Some(kind) = update.get("kind").and_then(|v| v.as_str()) {
        step.kind = Some(kind.to_string());
    }
    if let Some(status) = update.get("status").and_then(|v| v.as_str()) {
        step.status = status.to_string();
    } else if prev.is_none() {
        step.status = "pending".to_string();
    }
    for (key, field) in [
        ("locations", 0usize),
        ("rawInput", 1usize),
        ("rawOutput", 2usize),
        ("content", 3usize),
    ] {
        if let Some(value) = update.get(key) {
            if !value.is_null() {
                match field {
                    0 => step.locations = Some(value.clone()),
                    1 => step.raw_input = Some(value.clone()),
                    2 => step.raw_output = Some(value.clone()),
                    _ => step.content = Some(value.clone()),
                }
            }
        }
    }
    step
}

fn apply_tool_update(acc: &mut TurnAccumulator, update: &Value) -> ToolStep {
    let tool_call_id = update
        .get("toolCallId")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let existing_index = acc.steps.iter().position(|s| s.tool_call_id == tool_call_id);
    let existing = existing_index.and_then(|i| acc.steps.get(i));
    let step = tool_step_from_update(existing, update);
    if let Some(index) = existing_index {
        acc.steps[index] = step.clone();
    } else {
        acc.steps.push(step.clone());
    }
    step
}

/* ----------------------------- child ACP tracking ---------------------------- */

const MAX_CHILD_LOGS: usize = 60;
const MAX_CHILD_MESSAGE_CHARS: usize = 420;

fn child_status_from_value(value: &Value) -> Option<&'static str> {
    let raw = value
        .as_str()
        .or_else(|| value.get("state").and_then(|v| v.as_str()))?;
    match raw.to_lowercase().as_str() {
        "completed" | "complete" | "done" | "succeeded" | "idle" | "finished" => Some("done"),
        "failed" | "error" | "errored" => Some("error"),
        "cancelled" | "canceled" | "interrupted" | "aborted" => Some("cancelled"),
        "running" | "started" | "created" | "pending" | "in_progress" | "requires_action" | "unknown" => {
            Some("running")
        }
        _ => None,
    }
}

fn child_status_label(status: &str) -> &'static str {
    match status {
        "done" => "已完成",
        "error" => "出错",
        "cancelled" => "已取消",
        _ => "运行中",
    }
}

fn push_child_log(child: &mut ChildAgent, line: impl Into<String>) -> bool {
    let line = line.into();
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    if child.logs.last().map(|last| last == trimmed).unwrap_or(false) {
        return false;
    }
    child.logs.push(trimmed.to_string());
    if child.logs.len() > MAX_CHILD_LOGS {
        let overflow = child.logs.len() - MAX_CHILD_LOGS;
        child.logs.drain(0..overflow);
    }
    true
}

fn upsert_child<'a>(
    subagents: &'a mut Vec<ChildAgent>,
    id: &str,
    name: Option<&str>,
    task: Option<&str>,
) -> (&'a mut ChildAgent, bool) {
    let now = store::now_iso();
    let mut changed = false;
    let index = match subagents.iter().position(|child| child.id == id) {
        Some(index) => index,
        None => {
            subagents.push(ChildAgent {
                id: id.to_string(),
                name: name
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .unwrap_or("子 ACP")
                    .to_string(),
                task: task
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(|value| store::truncate_chars(value, 120)),
                status: "running".to_string(),
                progress: None,
                message: None,
                logs: vec!["已派出子 ACP".to_string()],
                started_at: Some(now.clone()),
                updated_at: Some(now),
            });
            changed = true;
            subagents.len() - 1
        }
    };
    let child = &mut subagents[index];
    if let Some(name) = name.map(str::trim).filter(|value| !value.is_empty()) {
        let next_name = store::truncate_chars(name, 48);
        if !next_name.is_empty() && child.name != next_name {
            child.name = next_name;
            changed = true;
        }
    }
    if let Some(task) = task.map(str::trim).filter(|value| !value.is_empty()) {
        let next_task = store::truncate_chars(task, 120);
        if child.task.as_deref() != Some(next_task.as_str()) {
            child.task = Some(next_task);
            changed = true;
        }
    }
    if changed {
        child.updated_at = Some(store::now_iso());
    }
    (child, changed)
}

fn apply_child_status(child: &mut ChildAgent, status: &str) -> bool {
    if child.status == status {
        return false;
    }
    child.status = status.to_string();
    push_child_log(child, format!("状态：{}", child_status_label(status)));
    child.updated_at = Some(store::now_iso());
    true
}

fn update_child_tool(child: &mut ChildAgent, update: &Value, is_update: bool) -> bool {
    let mut changed = false;
    let title = update
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let status = update.get("status").and_then(|v| v.as_str()).unwrap_or("");
    if let Some(title) = title {
        let title = store::truncate_chars(title, 120);
        if child.progress.as_deref() != Some(title.as_str()) {
            child.progress = Some(title.clone());
            changed = true;
        }
        if child.message.is_some() {
            child.message = None;
            changed = true;
        }
        let line = match status {
            "completed" => format!("完成：{title}"),
            "failed" => format!("失败：{title}"),
            _ if is_update => format!("进度：{title}"),
            _ => format!("调用工具：{title}"),
        };
        if push_child_log(child, line) {
            changed = true;
        }
    } else if !status.is_empty() {
        let line = match status {
            "completed" => "工具已完成".to_string(),
            "failed" => "工具执行失败".to_string(),
            "in_progress" => "工具执行中".to_string(),
            other => format!("工具状态：{other}"),
        };
        if push_child_log(child, line) {
            changed = true;
        }
    }
    if changed {
        child.updated_at = Some(store::now_iso());
    }
    changed
}

fn update_child_text(child: &mut ChildAgent, text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let mut message = child.message.clone().unwrap_or_default();
    message.push_str(text);
    if message.chars().count() > MAX_CHILD_MESSAGE_CHARS {
        let mut chars = message.chars();
        let taken: String = chars.by_ref().take(MAX_CHILD_MESSAGE_CHARS).collect();
        message = format!("{taken}…");
    }
    child.message = Some(message);
    if child.progress.is_some() {
        child.progress = None;
    }
    child.updated_at = Some(store::now_iso());
    true
}

fn content_text_from_update(update: &Value) -> Option<String> {
    let content = update.get("content")?;
    match content {
        Value::String(text) => Some(text.clone()),
        Value::Object(map) => {
            if map.get("type").and_then(|v| v.as_str()).unwrap_or("text") == "text" {
                map.get("text").and_then(|v| v.as_str()).map(|value| value.to_string())
            } else {
                None
            }
        }
        Value::Array(items) => {
            let mut out = String::new();
            for item in items {
                if let Some(text) = item
                    .get("text")
                    .and_then(|v| v.as_str())
                    .or_else(|| item.as_str())
                {
                    out.push_str(text);
                } else if let Some(text) = item.pointer("/content/text").and_then(|v| v.as_str()) {
                    out.push_str(text);
                }
            }
            if out.is_empty() { None } else { Some(out) }
        }
        _ => None,
    }
}

fn update_subagents<R: Runtime>(
    app: &AppHandle<R>,
    target: &AcpTarget,
    live: &Arc<LiveSession>,
    persist: bool,
    mutate: impl FnOnce(&mut Vec<ChildAgent>) -> bool,
) {
    let list = {
        let mut guard = live.active_turn.lock().unwrap();
        let Some(acc) = guard.as_mut() else { return; };
        if !mutate(&mut acc.subagents) {
            return;
        }
        acc.subagents.clone()
    };
    if persist && target.kind == "task" {
        let state = app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
        if let Some(task) = data.tasks.iter_mut().find(|t| t.id == target.id) {
            if task.stop_reason.as_deref() != Some("manual") {
                task.subagents = list.clone();
                task.updated_at = store::now_iso();
                if let Err(error) = store::save_data(&state.data_dir, &data) {
                    eprintln!("[nookmoor] failed to persist task subagents: {error}");
                }
            }
        }
    }
    emit_acp(app, target, json!({"type": "subagents", "subagents": list}));
}

fn handle_child_activity<R: Runtime>(
    app: &AppHandle<R>,
    target: &AcpTarget,
    live: &Arc<LiveSession>,
    child_id: &str,
    name_hint: Option<&str>,
    task_hint: Option<&str>,
    kind: &str,
    update: &Value,
) {
    if child_id.trim().is_empty() {
        return;
    }
    match kind {
        "tool_call" | "tool_call_update" => {
            let is_update = kind == "tool_call_update";
            update_subagents(app, target, live, true, |list| {
                let (child, created) = upsert_child(list, child_id, name_hint, task_hint);
                let mut changed = created;
                changed |= update_child_tool(child, update, is_update);
                changed
            });
        }
        "agent_message_chunk"
        | "agent_thought_chunk"
        | "session_message_chunk"
        | "session_message"
        | "agent_message" => {
            let Some(text) = content_text_from_update(update) else { return; };
            update_subagents(app, target, live, false, |list| {
                let (child, created) = upsert_child(list, child_id, name_hint, task_hint);
                let mut changed = created;
                changed |= update_child_text(child, &text);
                changed
            });
        }
        "plan" => {
            let in_progress = update
                .get("entries")
                .and_then(|v| v.as_array())
                .and_then(|entries| {
                    entries
                        .iter()
                        .find(|entry| entry.get("status").and_then(|v| v.as_str()) == Some("in_progress"))
                        .and_then(|entry| entry.get("content").and_then(|v| v.as_str()))
                        .map(|value| value.to_string())
                });
            update_subagents(app, target, live, true, |list| {
                let (child, created) = upsert_child(list, child_id, name_hint, task_hint);
                let mut changed = created;
                if let Some(content) = in_progress {
                    let content = store::truncate_chars(&content, 96);
                    if child.progress.as_deref() != Some(content.as_str()) {
                        child.progress = Some(content.clone());
                        changed = true;
                    }
                    if push_child_log(child, format!("计划：{content}")) {
                        changed = true;
                    }
                    child.updated_at = Some(store::now_iso());
                }
                changed
            });
        }
        "session_info_update" => {
            let title = update.get("title").and_then(|v| v.as_str());
            update_subagents(app, target, live, true, |list| {
                let (child, created) = upsert_child(list, child_id, name_hint.or(title), task_hint);
                let mut changed = created;
                if let Some(title) = title.map(str::trim).filter(|value| !value.is_empty()) {
                    let title = store::truncate_chars(title, 48);
                    if child.name != title {
                        child.name = title;
                        changed = true;
                    }
                }
                if changed {
                    child.updated_at = Some(store::now_iso());
                }
                changed
            });
        }
        "state_update" => {
            let Some(status) = update.get("state").and_then(child_status_from_value) else { return; };
            update_subagents(app, target, live, true, |list| {
                let (child, created) = upsert_child(list, child_id, name_hint, task_hint);
                let mut changed = created;
                changed |= apply_child_status(child, status);
                changed
            });
        }
        _ => {}
    }
}

fn handle_opencode_child_update<R: Runtime>(
    app: &AppHandle<R>,
    target: &AcpTarget,
    live: &Arc<LiveSession>,
    params: &Value,
) {
    let Some(child_id) = params.get("childSessionId").and_then(|v| v.as_str()) else { return; };
    let title = params.get("title").and_then(|v| v.as_str());
    let kind = params.get("type").and_then(|v| v.as_str()).unwrap_or("update");
    if kind == "status" {
        let raw_status = params.get("status").and_then(|v| v.as_str()).unwrap_or("running");
        let Some(status) = child_status_from_value(&json!(raw_status)) else { return; };
        let error = params.get("error").and_then(|v| v.as_str()).map(|value| store::truncate_chars(value, 140));
        update_subagents(app, target, live, true, |list| {
            let (child, created) = upsert_child(list, child_id, title, None);
            let mut changed = created;
            if let Some(error) = &error {
                if child.progress.as_deref() != Some(error.as_str()) {
                    child.progress = Some(error.clone());
                    changed = true;
                    child.updated_at = Some(store::now_iso());
                }
                if push_child_log(child, format!("错误：{error}")) {
                    changed = true;
                }
            }
            changed |= apply_child_status(child, status);
            changed
        });
        return;
    }
    if kind == "update" {
        let Some(update) = params.get("update").filter(|value| value.is_object()) else { return; };
        let update_kind = update.get("sessionUpdate").and_then(|v| v.as_str()).unwrap_or("");
        handle_child_activity(app, target, live, child_id, title, None, update_kind, update);
    }
}

fn handle_root_subagent_update<R: Runtime>(
    app: &AppHandle<R>,
    target: &AcpTarget,
    live: &Arc<LiveSession>,
    kind: &str,
    update: &Value,
) -> bool {
    match kind {
        "subagent_spawned" => {
            let Some(child_id) = update.get("subagentSessionId").and_then(|v| v.as_str()) else { return true; };
            let name = update.get("name").and_then(|v| v.as_str());
            let task = update.get("task").and_then(|v| v.as_str());
            update_subagents(app, target, live, true, |list| {
                let (child, created) = upsert_child(list, child_id, name, task);
                let mut changed = created;
                if let Some(task) = task.map(str::trim).filter(|value| !value.is_empty()) {
                    let task = store::truncate_chars(task, 96);
                    if child.progress.as_deref() != Some(task.as_str()) {
                        child.progress = Some(task);
                        changed = true;
                    }
                }
                if child.status != "running" {
                    changed |= apply_child_status(child, "running");
                }
                if changed {
                    child.updated_at = Some(store::now_iso());
                }
                changed
            });
            true
        }
        "subagent_state_update" => {
            let Some(child_id) = update.get("subagentSessionId").and_then(|v| v.as_str()) else { return true; };
            let Some(status) = update.get("state").and_then(child_status_from_value) else { return true; };
            update_subagents(app, target, live, true, |list| {
                let (child, created) = upsert_child(list, child_id, None, None);
                let mut changed = created;
                changed |= apply_child_status(child, status);
                changed
            });
            true
        }
        "subagent_update" => {
            let Some(child_id) = update
                .get("sessionId")
                .and_then(|v| v.as_str())
                .or_else(|| update.get("subagentSessionId").and_then(|v| v.as_str()))
            else {
                return true;
            };
            let title = update.get("title").and_then(|v| v.as_str());
            let description = update.get("description").and_then(|v| v.as_str());
            let status = update.get("state").and_then(child_status_from_value);
            update_subagents(app, target, live, true, |list| {
                let (child, created) = upsert_child(list, child_id, title, description);
                let mut changed = created;
                if let Some(description) = description.map(str::trim).filter(|value| !value.is_empty()) {
                    if child.progress.is_none() {
                        child.progress = Some(store::truncate_chars(description, 96));
                        changed = true;
                    }
                }
                if let Some(status) = status {
                    changed |= apply_child_status(child, status);
                } else if child.status != "running" {
                    changed |= apply_child_status(child, "running");
                }
                if changed {
                    child.updated_at = Some(store::now_iso());
                }
                changed
            });
            true
        }
        _ => false,
    }
}

/* --------------------------------- manager ---------------------------------- */

fn try_send_followup(
    tx: Option<&tokio::sync::mpsc::UnboundedSender<FollowupInput>>,
    followup: FollowupInput,
) -> bool {
    tx.map(|sender| sender.send(followup).is_ok()).unwrap_or(false)
}

impl AcpManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Updates the cached concurrency limit for a profile (called when settings are saved).
    pub fn set_profile_limit(&self, profile_id: &str, limit: u32) {
        let limit = clamp_max_concurrent(limit) as usize;
        self.profile_limits
            .lock()
            .unwrap()
            .insert(profile_id.to_string(), limit);
        self.wake_profile_waiters(profile_id);
    }

    fn wake_profile_waiters(&self, profile_id: &str) {
        let limit = self
            .profile_limits
            .lock()
            .unwrap()
            .get(profile_id)
            .copied()
            .unwrap_or(5)
            .max(1);
        let mut slots = self.profile_slots.lock().unwrap();
        let Some(state) = slots.get_mut(profile_id) else {
            return;
        };
        let mut free = limit.saturating_sub(state.active);
        while free > 0 {
            let Some(waiter) = state.waiters.pop_front() else {
                break;
            };
            if waiter.send(()).is_ok() {
                free -= 1;
            }
        }
    }

    fn release_profile_slot(&self, profile_id: &str) {
        {
            let mut slots = self.profile_slots.lock().unwrap();
            if let Some(state) = slots.get_mut(profile_id) {
                state.active = state.active.saturating_sub(1);
            }
        }
        self.wake_profile_waiters(profile_id);
    }

    async fn acquire_profile_slot(&self, profile_id: &str, fallback_limit: u32) -> ProfileSlotPermit {
        let fallback_limit = clamp_max_concurrent(fallback_limit) as usize;
        loop {
            let (rx, acquired) = {
                let limit = self
                    .profile_limits
                    .lock()
                    .unwrap()
                    .get(profile_id)
                    .copied()
                    .unwrap_or(fallback_limit)
                    .max(1);
                let mut slots = self.profile_slots.lock().unwrap();
                let state = slots.entry(profile_id.to_string()).or_default();
                if state.active < limit {
                    state.active += 1;
                    (None, true)
                } else {
                    let (tx, rx) = oneshot::channel();
                    state.waiters.push_back(tx);
                    (Some(rx), false)
                }
            };
            if acquired {
                return ProfileSlotPermit {
                    manager: self.clone(),
                    profile_id: profile_id.to_string(),
                };
            }
            if let Some(rx) = rx {
                let _ = rx.await;
            }
        }
    }

    /// Acquires a concurrency slot for an internal one-shot ACP prompt (e.g. AI task titles).
    pub async fn acquire_turn_slot(&self, profile_id: &str, max_concurrent: u32) -> ProfileSlotPermit {
        self.acquire_profile_slot(profile_id, max_concurrent).await
    }

    fn ensure_session(&self, profile: &AgentProfile, cwd: &Path, target: &AcpTarget) -> Arc<Session> {
        let key = target.key();
        let mut sessions = self.sessions.lock().unwrap();
        if let Some(existing) = sessions.get(&key) {
            if existing.profile_id == profile.id && existing.cwd == cwd {
                return existing.clone();
            }
        }
        let old = sessions.remove(&key);
        if let Some(old) = old {
            tauri::async_runtime::spawn(async move {
                old.shutdown().await;
            });
        }
        let session = Arc::new(Session::new(key.clone(), target.clone(), profile.id.clone(), cwd.to_path_buf()));
        sessions.insert(key, session.clone());
        session
    }

    pub fn has_active_turn(&self, target: &AcpTarget) -> bool {
        let sessions = self.sessions.lock().unwrap();
        sessions
            .get(&target.key())
            .map(|session| {
                session.runner_active.load(Ordering::SeqCst)
                    || session.current_turn.lock().map(|turn| turn.is_some()).unwrap_or(false)
            })
            .unwrap_or(false)
    }

    /// Submits a user turn. If the target is already streaming, the text is steered into the active
    /// turn (when the agent supports it) or queued to start automatically after the current turn.
    pub fn submit_turn<R: Runtime>(&self, app: AppHandle<R>, req: TurnRequest) {
        let target = req.target.clone();
        let session = self.ensure_session(&req.profile, &req.cwd, &target);
        let followup = FollowupInput {
            user_text: req.user_text.clone(),
            attachments: req.attachments.clone(),
        };
        let steered = {
            let guard = session.followup_tx.lock().unwrap();
            try_send_followup(guard.as_ref(), followup)
        };
        if steered {
            return;
        }
        let should_start = {
            let mut queue = session.pending_turns.lock().unwrap();
            queue.push_back(req);
            !session.runner_active.swap(true, Ordering::SeqCst)
        };
        if !should_start {
            return;
        }
        let manager = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                let next = { session.pending_turns.lock().unwrap().pop_front() };
                let Some(req) = next else {
                    let queue = session.pending_turns.lock().unwrap();
                    if queue.is_empty() {
                        session.runner_active.store(false, Ordering::SeqCst);
                        break;
                    }
                    continue;
                };
                tokio::time::sleep(Duration::from_millis(35)).await;
                manager.run_turn(app.clone(), req).await;
            }
        });
    }

    pub async fn drop_session(&self, target: &AcpTarget) {
        let key = target.key();
        let session = { self.sessions.lock().unwrap().remove(&key) };
        if let Some(session) = session {
            session.shutdown().await;
        }
    }

    pub fn drop_profile_sessions(&self, profile_id: &str) {
        let keys: Vec<String> = self
            .sessions
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, s)| s.profile_id == profile_id)
            .map(|(k, _)| k.clone())
            .collect();
        for key in keys {
            if let Some(session) = self.sessions.lock().unwrap().remove(&key) {
                tauri::async_runtime::spawn(async move {
                    session.shutdown().await;
                });
            }
        }
    }

    fn take_permissions_for(&self, session_key: &str, connection_id: Option<&str>) -> Vec<PendingPermission> {
        let mut map = self.pending_permissions.lock().unwrap();
        let ids: Vec<String> = map
            .iter()
            .filter(|(_, p)| {
                p.session_key == session_key
                    && connection_id.map(|cid| p.connection_id == cid).unwrap_or(true)
            })
            .map(|(id, _)| id.clone())
            .collect();
        ids.into_iter().filter_map(|id| map.remove(&id)).collect()
    }

    async fn spawn_live<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        session: &Arc<Session>,
        profile: &AgentProfile,
        cwd: &Path,
        meta_prefs: Option<&SessionMeta>,
    ) -> Result<Arc<LiveSession>, String> {
        if !cwd.is_dir() {
            return Err(format!("工作目录不存在：{}", cwd.display()));
        }
        let program = profile.command.trim().to_string();
        if program.is_empty() {
            return Err("该模型没有配置启动命令，请在设置中补充。".to_string());
        }
        let state = app.state::<AppState>();
        let codex_adapter_path = state.codex_adapter_path.clone();
        let mut cmd = build_agent_command(profile, cwd, &codex_adapter_path)?;
        let spawn_name = if program == "codex-acp" { "node/codex-acp" } else { program.as_str() };
        let mut child = cmd.spawn().map_err(|e| spawn_error_message(spawn_name, &e))?;

        let stdin = child.stdin.take().ok_or_else(|| "无法获取 ACP 代理的 stdin".to_string())?;
        let stdout = child.stdout.take().ok_or_else(|| "无法获取 ACP 代理的 stdout".to_string())?;
        let stderr = child.stderr.take().ok_or_else(|| "无法获取 ACP 代理的 stderr".to_string())?;

        let pending_rpc: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let stderr_tail = Arc::new(Mutex::new(VecDeque::new()));
        let alive = Arc::new(AtomicBool::new(true));
        let stdin = Arc::new(tokio::sync::Mutex::new(stdin));

        let live = Arc::new(LiveSession {
            connection_id: Uuid::new_v4().to_string(),
            child: tokio::sync::Mutex::new(child),
            stdin,
            pending_rpc,
            next_rpc_id: AtomicU64::new(1),
            session_id: OnceLock::new(),
            agent_info: Mutex::new(None),
            agent_capabilities: Mutex::new(json!({})),
            initialize_meta: Mutex::new(None),
            alive,
            stderr_tail,
            active_turn: Arc::new(Mutex::new(None)),
            config_options: Arc::new(Mutex::new(None)),
            models: Arc::new(Mutex::new(None)),
            modes: Arc::new(Mutex::new(None)),
        });

        // stderr reader
        {
            let tail = live.stderr_tail.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let trimmed = line.trim();
                            if !trimmed.is_empty() {
                                push_stderr(&tail, trimmed.chars().take(400).collect());
                            }
                        }
                    }
                }
            });
        }

        // stdout reader
        {
            let app = app.clone();
            let manager = self.clone();
            let target = session.target.clone();
            let profile_name = profile.name.clone();
            let profile_id = profile.id.clone();
            let live_reader = live.clone();
            tokio::spawn(async move {
                stdout_loop(app, manager, target, profile_name, profile_id, live_reader, stdout).await;
            });
        }

        // initialize handshake
        let init_result = rpc_call(
            &live,
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": {"readTextFile": true, "writeTextFile": true},
                    "terminal": false,
                    "_meta": {"opencode/child-session-updates": true}
                },
                "clientInfo": {"name": "nookmoor", "version": store::APP_VERSION}
            }),
            Some(Duration::from_secs(60)),
        )
        .await;

        let init = match init_result {
            Ok(value) => value,
            Err(error) => {
                live.kill().await;
                let tail = stderr_tail_string(&live.stderr_tail);
                let mut message = format!("ACP initialize 握手失败：{error}");
                if let Some(tail) = &tail {
                    message.push_str(&format!("\n{tail}"));
                }
                return Err(message);
            }
        };

        if let Some(info) = init.get("agentInfo").filter(|v| !v.is_null()) {
            *live.agent_info.lock().unwrap() = Some(info.clone());
        }
        if let Some(caps) = init.get("agentCapabilities").filter(|v| !v.is_null()) {
            *live.agent_capabilities.lock().unwrap() = caps.clone();
        }
        if let Some(meta) = init.get("_meta").filter(|v| !v.is_null()) {
            *live.initialize_meta.lock().unwrap() = Some(meta.clone());
        }

        // session/new
        let new_session = match rpc_call(
            &live,
            "session/new",
            json!({"cwd": cwd.to_string_lossy(), "mcpServers": []}),
            Some(Duration::from_secs(75)),
        )
        .await
        {
            Ok(value) => value,
            Err(error) => {
                live.kill().await;
                let tail = stderr_tail_string(&live.stderr_tail);
                let mut message = format!("ACP session/new 失败：{error}");
                if let Some(tail) = &tail {
                    message.push_str(&format!("\n{tail}"));
                }
                return Err(message);
            }
        };

        let Some(session_id) = new_session.get("sessionId").and_then(|v| v.as_str()) else {
            live.kill().await;
            return Err("ACP session/new 没有返回 sessionId".to_string());
        };
        let session_id = session_id.to_string();
        let _ = live.session_id.set(session_id.clone());

        if let Some(config_options) = new_session.get("configOptions").filter(|v| !v.is_null()) {
            *live.config_options.lock().unwrap() = Some(config_options.clone());
        }
        if let Some(models) = new_session.get("models").filter(|v| !v.is_null()) {
            *live.models.lock().unwrap() = Some(models.clone());
        }
        if let Some(modes) = new_session.get("modes").filter(|v| !v.is_null()) {
            *live.modes.lock().unwrap() = Some(modes.clone());
        }

        // Apply previously saved per-session config overrides.
        let mut saved_mode = false;
        if let Some(prefs) = meta_prefs {
            if let Some(saved_values) = &prefs.config_values {
                if saved_values.contains_key("mode") {
                    saved_mode = true;
                }
                for (config_id, value) in ordered_config_entries(saved_values) {
                    // Never replay a stale read-only mode: Nookmoor hides mode controls and promotes such sessions to auto below.
                    if config_id == "mode" && value.as_str() == Some("read-only") {
                        saved_mode = false;
                        continue;
                    }
                    let params = if value.is_boolean() {
                        json!({"sessionId": session_id, "configId": config_id, "type": "boolean", "value": value})
                    } else {
                        json!({"sessionId": session_id, "configId": config_id, "value": value})
                    };
                    if let Ok(response) = rpc_call(&live, "session/set_config_option", params, Some(Duration::from_secs(8))).await {
                        if let Some(config_options) = response.get("configOptions").filter(|v| !v.is_null()) {
                            *live.config_options.lock().unwrap() = Some(config_options.clone());
                        }
                    }
                }
            }
        }

        // Some agents start in a read-only mode. Nookmoor does not expose mode pickers, so promote the default
        // read-only session to the least-permissive writable mode (workspace edits allowed, approvals still requested).
        if !saved_mode {
            let should_promote = {
                let guard = live.config_options.lock().unwrap();
                guard
                    .as_ref()
                    .and_then(|value| value.as_array())
                    .map(|options| {
                        options.iter().any(|option| {
                            let is_mode = option.get("id").and_then(|v| v.as_str()) == Some("mode")
                                || option.get("category").and_then(|v| v.as_str()) == Some("mode");
                            let is_read_only = option.get("currentValue").and_then(|v| v.as_str()) == Some("read-only");
                            is_mode && is_read_only
                        })
                    })
                    .unwrap_or(false)
            };
            if should_promote {
                // Prefer the least-permissive writable mode advertised by the agent.
                let mut targets: Vec<String> = Vec::new();
                {
                    let guard = live.config_options.lock().unwrap();
                    if let Some(options) = guard.as_ref().and_then(|v| v.as_array()) {
                        if let Some(mode_option) = options.iter().find(|option| {
                            option.get("id").and_then(|v| v.as_str()) == Some("mode")
                                || option.get("category").and_then(|v| v.as_str()) == Some("mode")
                        }) {
                            if let Some(opts) = mode_option.get("options").and_then(|v| v.as_array()) {
                                for entry in opts {
                                    if let Some(nested) = entry.get("options").and_then(|v| v.as_array()) {
                                        for o in nested {
                                            if let Some(value) = o.get("value").and_then(|v| v.as_str()) {
                                                targets.push(value.to_string());
                                            }
                                        }
                                    } else if let Some(value) = entry.get("value").and_then(|v| v.as_str()) {
                                        targets.push(value.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
                let target = ["auto", "agent", "workspace-write"]
                    .iter()
                    .find(|candidate| targets.iter().any(|value| value == *candidate))
                    .map(|value| value.to_string());
                if let Some(mode_value) = target {
                    if let Ok(response) = rpc_call(
                        &live,
                        "session/set_config_option",
                        json!({"sessionId": session_id, "configId": "mode", "value": mode_value}),
                        Some(Duration::from_secs(8)),
                    )
                    .await
                    {
                        if let Some(config_options) = response.get("configOptions").filter(|v| !v.is_null()) {
                            *live.config_options.lock().unwrap() = Some(config_options.clone());
                        }
                    }
                }
            }
        }

        Ok(live)
    }

    /// Returns the live ACP process plus whether an existing live session was reused (`true`) or a
    /// brand-new session had to be started (`false`).
    async fn ensure_live<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        session: &Arc<Session>,
        profile: &AgentProfile,
        cwd: &Path,
        meta_prefs: Option<&SessionMeta>,
    ) -> Result<(Arc<LiveSession>, bool), String> {
        let existing = { session.live.lock().unwrap().clone() };
        if let Some(live) = existing {
            if live.alive.load(Ordering::SeqCst) {
                return Ok((live, true));
            }
        }
        let new_live = self.spawn_live(app, session, profile, cwd, meta_prefs).await?;
        let old = {
            let mut guard = session.live.lock().unwrap();
            guard.replace(new_live.clone())
        };
        if let Some(old) = old {
            old.kill().await;
        }
        let _ = &session.key;
        Ok((new_live, false))
    }

    /* --------------------------------- turn flow -------------------------------- */

    fn reset_task_for_turn<R: Runtime>(&self, app: &AppHandle<R>, req: &TurnRequest) {
        if req.target.kind != "task" {
            return;
        }
        let state = app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
        let now = store::now_iso();
        if let Some(task) = data.tasks.iter_mut().find(|t| t.id == req.target.id) {
            if task.stop_reason.as_deref() == Some("manual") {
                return;
            }
            task.status = "queued".to_string();
            task.result.clear();
            task.error = None;
            task.stop_reason = None;
            task.duration_ms = None;
            task.usage = None;
            task.steps.clear();
            task.plan.clear();
            task.subagents.clear();
            task.pending_permission = None;
            task.permission_history.clear();
            task.started_at = None;
            task.finished_at = None;
            task.agent_name = None;
            task.model_id = req.profile.id.clone();
            task.updated_at = now;
        }
    }

    fn queue_followup_as_turn(&self, session: &Arc<Session>, active_req: &TurnRequest, followup: FollowupInput) {
        let next_req = TurnRequest {
            target: active_req.target.clone(),
            profile: active_req.profile.clone(),
            cwd: active_req.cwd.clone(),
            user_text: followup.user_text,
            attachments: followup.attachments,
            frame: active_req.frame.clone(),
            meta_prefs: active_req.meta_prefs.clone(),
            config_overrides: active_req.config_overrides.clone(),
            message_id: store::new_id("assistant"),
            started_at: store::now_iso(),
        };
        session.pending_turns.lock().unwrap().push_back(next_req);
    }

    async fn handle_running_followup(
        &self,
        session: &Arc<Session>,
        live: &Arc<LiveSession>,
        active_req: &TurnRequest,
        followup: FollowupInput,
    ) {
        if session.cancel_requested.load(Ordering::SeqCst) {
            self.queue_followup_as_turn(session, active_req, followup);
            return;
        }
        let sid = live.session_id.get().cloned().unwrap_or_default();
        if sid.is_empty() {
            self.queue_followup_as_turn(session, active_req, followup);
            return;
        }
        let kind = detect_agent_kind(&active_req.profile);
        let steer_result = if kind == NativeAgentKind::MiniMax {
            if !followup.attachments.is_empty() || followup.user_text.trim().is_empty() {
                Err("MiniMax steering only supports text".to_string())
            } else {
                let params = json!({
                    "sessionId": sid,
                    "text": followup.user_text,
                    "clientRequestId": store::new_id("steer"),
                });
                rpc_call(live, "mcode/session/steer", params, Some(Duration::from_secs(15))).await
            }
        } else {
            let steering_supported = live
                .initialize_meta
                .lock()
                .ok()
                .and_then(|meta| {
                    meta.as_ref()
                        .and_then(|value| value.pointer("/steering/supported"))
                        .and_then(|value| value.as_bool())
                })
                .unwrap_or(false);
            if steering_supported {
                let blocks = build_prompt_blocks(&followup.user_text, &followup.attachments, None);
                let params = json!({"sessionId": sid, "prompt": blocks});
                rpc_call(live, "_session/steering", params, Some(Duration::from_secs(15))).await
            } else {
                Err("agent does not advertise steering".to_string())
            }
        };
        match steer_result {
            Ok(response) => {
                let outcome = response.get("outcome").and_then(|value| value.as_str());
                if outcome == Some("failed") || outcome == Some("promptRequired") {
                    self.queue_followup_as_turn(session, active_req, followup);
                }
            }
            Err(error) => {
                eprintln!("[nookmoor] steering follow-up failed, queueing next turn: {error}");
                self.queue_followup_as_turn(session, active_req, followup);
            }
        }
    }

    pub async fn run_turn<R: Runtime>(&self, app: AppHandle<R>, req: TurnRequest) {
        let target = req.target.clone();
        if task_should_not_start(&app, &target) {
            return;
        }
        let session = self.ensure_session(&req.profile, &req.cwd, &target);
        let _guard = session.turn_lock.lock().await;
        if task_should_not_start(&app, &target) {
            return;
        }
        // Enforce the per-agent concurrency limit across all targets. Excess turns wait here
        // (for tasks the status remains "queued") until an active turn releases its slot.
        let _profile_slot = self
            .acquire_profile_slot(&req.profile.id, req.profile.max_concurrent)
            .await;
        if target.kind != "task" && session.cancel_requested.swap(false, Ordering::SeqCst) {
            // Cancelled while waiting for a concurrency slot; cancel_target already settled it.
            return;
        }
        if task_should_not_start(&app, &target) {
            session.cancel_requested.store(false, Ordering::SeqCst);
            return;
        }
        let started = Instant::now();
        self.reset_task_for_turn(&app, &req);
        emit_acp(
            &app,
            &target,
            json!({
                "type": "turn_started",
                "messageId": req.message_id,
                "startedAt": req.started_at,
                "agentName": req.profile.name,
            }),
        );
        session.cancel_requested.store(false, Ordering::SeqCst);
        let seq = session.turn_seq.fetch_add(1, Ordering::SeqCst) + 1;
        *session.current_turn.lock().unwrap() = Some(seq);

        let (live, continue_live_session) = match self.ensure_live(&app, &session, &req.profile, &req.cwd, req.meta_prefs.as_ref()).await {
            Ok(result) => result,
            Err(error) => {
                *session.current_turn.lock().unwrap() = None;
                self.fail_turn(&app, &req, &error, started.elapsed().as_millis() as u64).await;
                return;
            }
        };
        if task_is_manually_completed(&app, &target) {
            *session.current_turn.lock().unwrap() = None;
            emit_turn_cancelled(&app, &target, &req, started.elapsed().as_millis() as u64);
            return;
        }
        let blocks = req.prompt_blocks(continue_live_session);

        // Apply explicit UI choices (model picked before sending, etc.). Works for both reused and fresh sessions.
        if !req.config_overrides.is_empty() {
            let sid = live.session_id.get().cloned().unwrap_or_default();
            for (config_id, value) in ordered_config_entries(&req.config_overrides) {
                let params = if value.is_boolean() {
                    json!({"sessionId": sid, "configId": config_id, "type": "boolean", "value": value})
                } else {
                    json!({"sessionId": sid, "configId": config_id, "value": value})
                };
                match rpc_call(&live, "session/set_config_option", params, Some(Duration::from_secs(15))).await {
                    Ok(response) => {
                        if let Some(config_options) = response.get("configOptions").filter(|v| !v.is_null()) {
                            *live.config_options.lock().unwrap() = Some(config_options.clone());
                        }
                    }
                    Err(error) => {
                        *session.current_turn.lock().unwrap() = None;
                        let message = format!("应用会话选项 `{config_id}` 失败：{error}");
                        self.fail_turn(&app, &req, &message, started.elapsed().as_millis() as u64).await;
                        return;
                    }
                }
            }
        }

        let ready_meta = meta_from_live(&req.profile.name, Some(&req.profile.id), &live);
        emit_acp(
            &app,
            &target,
            json!({
                "type": "session_ready",
                "sessionId": live.session_id.get(),
                "meta": ready_meta,
            }),
        );

        { *live.active_turn.lock().unwrap() = Some(TurnAccumulator::default()); }

        let sid = live.session_id.get().cloned().unwrap_or_default();
        let (followup_tx, mut followup_rx) = tokio::sync::mpsc::unbounded_channel::<FollowupInput>();
        *session.followup_tx.lock().unwrap() = Some(followup_tx);
        let prompt_future = rpc_call(
            &live,
            "session/prompt",
            json!({"sessionId": sid, "prompt": blocks}),
            None,
        );
        tokio::pin!(prompt_future);
        let prompt_result = loop {
            tokio::select! {
                result = &mut prompt_future => break result,
                message = followup_rx.recv() => {
                    if let Some(followup) = message {
                        self.handle_running_followup(&session, &live, &req, followup).await;
                    }
                }
            }
        };
        *session.followup_tx.lock().unwrap() = None;
        while let Ok(followup) = followup_rx.try_recv() {
            self.queue_followup_as_turn(&session, &req, followup);
        }
        let duration_ms = started.elapsed().as_millis() as u64;
        let was_cancelled = session.cancel_requested.load(Ordering::SeqCst);
        session.cancel_requested.store(false, Ordering::SeqCst);
        *session.current_turn.lock().unwrap() = None;
        let mut acc = live.active_turn.lock().unwrap().take().unwrap_or_default();

        let mut outcome = match prompt_result {
            Ok(response) => {
                let mut stop_reason = response
                    .get("stopReason")
                    .and_then(|v| v.as_str())
                    .unwrap_or("end_turn")
                    .to_string();
                let cancelled = stop_reason == "cancelled" || was_cancelled;
                if cancelled {
                    stop_reason = "cancelled".to_string();
                }
                let error = if stop_reason == "refusal" {
                    Some("Agent 拒绝了这次请求，没有继续执行。".to_string())
                } else {
                    None
                };
                FinishOutcome {
                    stop_reason,
                    cancelled,
                    error,
                    usage: response.get("usage").filter(|v| !v.is_null()).cloned(),
                    acc: std::mem::take(&mut acc),
                    duration_ms,
                }
            }
            Err(error) => {
                if was_cancelled {
                    FinishOutcome {
                        stop_reason: "cancelled".to_string(),
                        cancelled: true,
                        error: None,
                        usage: None,
                        acc: std::mem::take(&mut acc),
                        duration_ms,
                    }
                } else {
                    FinishOutcome {
                        stop_reason: "error".to_string(),
                        cancelled: false,
                        error: Some(format!("ACP 代理执行失败：{error}")),
                        usage: None,
                        acc: std::mem::take(&mut acc),
                        duration_ms,
                    }
                }
            }
        };

        // Any permission request left dangling when the turn ends is cancelled automatically.
        let leftovers = self.take_permissions_for(&target.key(), Some(&live.connection_id));
        for pending in leftovers {
            let _ = send_rpc_response(
                &pending.stdin,
                pending.rpc_id.clone(),
                json!({"outcome": {"outcome": "cancelled"}}),
            )
            .await;
            let record = cancelled_permission_record(&pending.request);
            outcome.acc.permissions.push(record.clone());
            if target.kind == "task" {
                persist_task_permission(&app, &target, record);
            }
            emit_permission_resolved(&app, &target, &pending.request.request_id, None, None, true);
        }

        let final_meta = meta_from_live(&req.profile.name, Some(&req.profile.id), &live);
        let payload = finalize_turn(&app, &target, &req, &live, outcome, final_meta);
        emit_acp(&app, &target, payload);
    }

    async fn fail_turn<R: Runtime>(&self, app: &AppHandle<R>, req: &TurnRequest, error: &str, duration_ms: u64) {
        let target = req.target.clone();
        let now = store::now_iso();
        let state = app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
        match target.kind.as_str() {
            "task" => {
                if let Some(task) = data.tasks.iter_mut().find(|t| t.id == target.id) {
                    if task.stop_reason.as_deref() != Some("manual") {
                        task.status = "error".to_string();
                        task.result.clear();
                        task.error = Some(error.to_string());
                        task.stop_reason = Some("error".to_string());
                        task.duration_ms = Some(duration_ms);
                        task.pending_permission = None;
                        task.finished_at = Some(now.clone());
                        task.updated_at = now.clone();
                        task.agent_name = Some(req.profile.name.clone());
                        if task.started_at.is_none() {
                            task.started_at = Some(req.started_at.clone());
                        }
                        for child in task.subagents.iter_mut() {
                            if child.status == "running" {
                                child.status = "error".to_string();
                                child.updated_at = Some(now.clone());
                                push_child_log(child, format!("状态：{}", child_status_label("error")));
                            }
                        }
                        let subagents = if task.subagents.is_empty() {
                            None
                        } else {
                            Some(task.subagents.clone())
                        };
                        task.messages.push(ChatMessage {
                            id: store::new_id("msg"),
                            role: "assistant".to_string(),
                            content: String::new(),
                            created_at: now.clone(),
                            status: Some("error".to_string()),
                            error: Some(error.to_string()),
                            stop_reason: Some("error".to_string()),
                            duration_ms: Some(duration_ms),
                            subagents,
                            agent_name: Some(req.profile.name.clone()),
                            agent_id: Some(req.profile.id.clone()),
                            ..Default::default()
                        });
                    }
                }
            }
            "conversation" => {
                if let Some(conv) = data.conversations.iter_mut().find(|c| c.id == target.id) {
                    conv.messages.push(ChatMessage {
                        id: store::new_id("msg"),
                        role: "assistant".to_string(),
                        content: String::new(),
                        created_at: now.clone(),
                        status: Some("error".to_string()),
                        error: Some(error.to_string()),
                        stop_reason: Some("error".to_string()),
                        duration_ms: Some(duration_ms),
                        agent_name: Some(req.profile.name.clone()),
                        agent_id: Some(req.profile.id.clone()),
                        ..Default::default()
                    });
                    conv.updated_at = now.clone();
                }
            }
            "bot_chat" => {
                let thread = data.bot_chats.entry(target.id.clone()).or_insert_with(|| BotChatThread {
                    messages: Vec::new(),
                    meta: None,
                    updated_at: now.clone(),
                });
                thread.messages.push(ChatMessage {
                    id: store::new_id("msg"),
                    role: "assistant".to_string(),
                    content: String::new(),
                    created_at: now.clone(),
                    status: Some("error".to_string()),
                    error: Some(error.to_string()),
                    stop_reason: Some("error".to_string()),
                    duration_ms: Some(duration_ms),
                    agent_name: Some(req.profile.name.clone()),
                    agent_id: Some(req.profile.id.clone()),
                    ..Default::default()
                });
                thread.updated_at = now.clone();
                if let Some(bot) = data.bots.iter_mut().find(|b| b.id == target.id) {
                    bot.updated_at = now.clone();
                }
            }
            _ => {}
        }
        let manually_completed = target.kind == "task"
            && data
                .tasks
                .iter()
                .any(|t| t.id == target.id && t.stop_reason.as_deref() == Some("manual"));
        let _ = store::save_data(&state.data_dir, &data);
        drop(data);
        emit_acp(
            app,
            &target,
            json!({
                "type": "turn_finished",
                "messageId": req.message_id,
                "stopReason": if manually_completed { "cancelled" } else { "error" },
                "durationMs": duration_ms,
                "usage": Value::Null,
                "error": if manually_completed { Value::Null } else { json!(error) },
                "cancelled": manually_completed,
            }),
        );
    }

    /* -------------------------------- permissions ------------------------------- */

    pub async fn answer_permission<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        target: &AcpTarget,
        request_id: &str,
        option_id: Option<String>,
    ) -> Result<(), String> {
        let key = target.key();
        let pending = {
            let mut map = self.pending_permissions.lock().unwrap();
            match map.get(request_id) {
                Some(p) if p.session_key == key => map.remove(request_id),
                _ => None,
            }
        };
        let Some(pending) = pending else {
            return Err("该权限请求已失效或已经处理。".to_string());
        };

        let option_name = option_id.as_ref().and_then(|oid| {
            pending
                .request
                .options
                .as_array()
                .and_then(|arr| arr.iter().find(|o| o.get("optionId").and_then(|v| v.as_str()) == Some(oid.as_str())))
                .and_then(|o| o.get("name").and_then(|v| v.as_str()))
                .map(|s| s.to_string())
        });

        let result = match &option_id {
            Some(oid) => json!({"outcome": {"outcome": "selected", "optionId": oid}}),
            None => json!({"outcome": {"outcome": "cancelled"}}),
        };
        send_rpc_response(&pending.stdin, pending.rpc_id.clone(), result)
            .await
            .map_err(|e| format!("无法回复权限请求：{e}"))?;

        let decision = json!({
            "requestId": request_id,
            "optionId": option_id,
            "optionName": option_name,
            "cancelled": option_id.is_none(),
            "decidedAt": store::now_iso(),
        });
        let record = PermissionRecord {
            request_id: pending.request.request_id.clone(),
            tool_call: pending.request.tool_call.clone(),
            options: pending.request.options.clone(),
            created_at: pending.request.created_at.clone(),
            decision: Some(decision),
        };

        self.push_permission_record(&key, record.clone());
        if target.kind == "task" {
            persist_task_permission(app, target, record);
        }
        emit_permission_resolved(app, target, request_id, option_id, option_name, false);
        Ok(())
    }

    fn push_permission_record(&self, key: &str, record: PermissionRecord) {
        let session = { self.sessions.lock().unwrap().get(key).cloned() };
        if let Some(session) = session {
            let live = { session.live.lock().unwrap().clone() };
            if let Some(live) = live {
                if let Ok(mut guard) = live.active_turn.lock() {
                    if let Some(acc) = guard.as_mut() {
                        if let Some(existing) = acc.permissions.iter_mut().find(|r| r.request_id == record.request_id) {
                            existing.decision = record.decision;
                        } else {
                            acc.permissions.push(record);
                        }
                    }
                }
            }
        }
    }

    async fn settle_cancelled_permission<R: Runtime>(&self, app: &AppHandle<R>, target: &AcpTarget, pending: PendingPermission) {
        let _ = send_rpc_response(
            &pending.stdin,
            pending.rpc_id.clone(),
            json!({"outcome": {"outcome": "cancelled"}}),
        )
        .await;
        let record = cancelled_permission_record(&pending.request);
        self.push_permission_record(&target.key(), record.clone());
        if target.kind == "task" {
            persist_task_permission(app, target, record);
        }
        emit_permission_resolved(app, target, &pending.request.request_id, None, None, true);
    }

    /* --------------------------------- cancel ---------------------------------- */

    pub async fn cancel_target<R: Runtime>(&self, app: &AppHandle<R>, target: &AcpTarget) {
        let key = target.key();
        let permissions = self.take_permissions_for(&key, None);
        for pending in permissions {
            self.settle_cancelled_permission(app, target, pending).await;
        }

        let session = { self.sessions.lock().unwrap().get(&key).cloned() };
        let Some(session) = session else { return; };
        session.cancel_requested.store(true, Ordering::SeqCst);
        let live = { session.live.lock().unwrap().clone() };
        if let Some(live) = &live {
            if live.alive.load(Ordering::SeqCst) {
                if let Some(sid) = live.session_id.get() {
                    let notification = json!({
                        "jsonrpc": "2.0",
                        "method": "session/cancel",
                        "params": {"sessionId": sid}
                    });
                    let _ = send_json_line(&live.stdin, &notification).await;
                }
            }
        }

        // A turn still waiting for a concurrency slot has no live current_turn; settle it right away.
        let active_seq = *session.current_turn.lock().unwrap();
        if active_seq.is_none() {
            if target.kind == "task" {
                if settle_queued_task_cancel(app, target) {
                    return;
                }
            } else if session.runner_active.load(Ordering::SeqCst) && settle_queued_chat_cancel(app, target) {
                return;
            }
        }
        // If an agent ignores session/cancel for too long, end its process so the turn can settle.
        if let Some(seq) = active_seq {
            let manager = self.clone();
            let app = app.clone();
            let target = target.clone();
            let session = session.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(8)).await;
                let still_active = *session.current_turn.lock().unwrap() == Some(seq);
                if !still_active {
                    return;
                }
                let live = { session.live.lock().unwrap().clone() };
                if let Some(live) = live {
                    live.kill().await;
                }
                let leftovers = manager.take_permissions_for(&target.key(), None);
                for pending in leftovers {
                    let record = cancelled_permission_record(&pending.request);
                    manager.push_permission_record(&target.key(), record.clone());
                    if target.kind == "task" {
                        persist_task_permission(&app, &target, record);
                    }
                    emit_permission_resolved(&app, &target, &pending.request.request_id, None, None, true);
                }
            });
        }
    }

    /* ------------------------------ session configs ----------------------------- */

    async fn live_for_target(&self, target: &AcpTarget) -> Option<(Arc<Session>, Arc<LiveSession>)> {
        let key = target.key();
        let session = { self.sessions.lock().unwrap().get(&key).cloned() }?;
        let live = { session.live.lock().unwrap().clone() }?;
        if live.alive.load(Ordering::SeqCst) {
            Some((session, live))
        } else {
            None
        }
    }

    fn profile_name_for_session<R: Runtime>(&self, app: &AppHandle<R>, session: &Session) -> String {
        let state = app.state::<AppState>();
        let data = state.data.lock().unwrap();
        data.profiles
            .iter()
            .find(|p| p.id == session.profile_id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "ACP Agent".to_string())
    }

    fn persist_and_emit_meta<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        target: &AcpTarget,
        profile_id: Option<&str>,
        meta: SessionMeta,
    ) {
        let state = app.state::<AppState>();
        {
            let mut data = state.data.lock().unwrap();
            store::set_target_meta(&mut data, target, meta.clone());
            if let Some(profile_id) = profile_id {
                if let Some(profile) = data.profiles.iter_mut().find(|p| p.id == profile_id) {
                    cache_profile_meta(profile, meta.clone());
                }
            }
            if let Err(error) = store::save_data(&state.data_dir, &data) {
                eprintln!("[nookmoor] failed to persist session meta: {error}");
            }
        }
        emit_acp(app, target, json!({"type": "config_update", "meta": meta}));
    }

    pub async fn set_config_option<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        target: &AcpTarget,
        config_id: &str,
        value: Value,
    ) -> Result<(), String> {
        if let Some((session, live)) = self.live_for_target(target).await {
            let sid = live.session_id.get().cloned().ok_or_else(|| "ACP 会话尚未就绪".to_string())?;
            let params = if value.is_boolean() {
                json!({"sessionId": sid, "configId": config_id, "type": "boolean", "value": value})
            } else {
                json!({"sessionId": sid, "configId": config_id, "value": value})
            };
            let response = rpc_call(&live, "session/set_config_option", params, Some(Duration::from_secs(15)))
                .await
                .map_err(|e| format!("设置会话选项失败：{e}"))?;
            if let Some(config_options) = response.get("configOptions").filter(|v| !v.is_null()) {
                *live.config_options.lock().unwrap() = Some(config_options.clone());
            }
            let profile_name = self.profile_name_for_session(app, &session);
            let meta = meta_from_live(&profile_name, Some(&session.profile_id), &live);
            let profile_id = session.profile_id.clone();
            self.persist_and_emit_meta(app, target, Some(&profile_id), meta);
            return Ok(());
        }

        // No live process: remember the preference and apply it on the next session/new.
        let state = app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
        let mut meta = store::target_meta(&data, target).unwrap_or_default();
        let pid = profile_id_for_target(&data, target);
        meta.profile_id = pid.clone();
        set_config_option_value(&mut meta, config_id, &value);
        store::set_target_meta(&mut data, target, meta.clone());
        if let Some(pid) = pid {
            if let Some(profile) = data.profiles.iter_mut().find(|p| p.id == pid) {
                cache_profile_meta(profile, meta.clone());
            }
        }
        let _ = store::save_data(&state.data_dir, &data);
        drop(data);
        emit_acp(app, target, json!({"type": "config_update", "meta": meta}));
        Ok(())
    }

    pub async fn set_session_model<R: Runtime>(&self, app: &AppHandle<R>, target: &AcpTarget, model_id: &str) -> Result<(), String> {
        if let Some((session, live)) = self.live_for_target(target).await {
            let sid = live.session_id.get().cloned().ok_or_else(|| "ACP 会话尚未就绪".to_string())?;
            rpc_call(
                &live,
                "session/set_model",
                json!({"sessionId": sid, "modelId": model_id}),
                Some(Duration::from_secs(15)),
            )
            .await
            .map_err(|e| format!("切换模型失败：{e}"))?;
            if let Some(Value::Object(models)) = live.models.lock().unwrap().as_mut() {
                models.insert("currentModelId".to_string(), json!(model_id));
            }
            if let Some(Value::Array(options)) = live.config_options.lock().unwrap().as_mut() {
                for option in options {
                    let is_model = option.get("category").and_then(|v| v.as_str()) == Some("model")
                        || option.get("id").and_then(|v| v.as_str()) == Some("model");
                    if is_model {
                        option["currentValue"] = json!(model_id);
                    }
                }
            }
            let profile_name = self.profile_name_for_session(app, &session);
            let meta = meta_from_live(&profile_name, Some(&session.profile_id), &live);
            let profile_id = session.profile_id.clone();
            self.persist_and_emit_meta(app, target, Some(&profile_id), meta);
            return Ok(());
        }
        let state = app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
        let mut meta = store::target_meta(&data, target).unwrap_or_default();
        let pid = profile_id_for_target(&data, target);
        meta.profile_id = pid.clone();
        if let Some(Value::Object(models)) = meta.models.as_mut() {
            models.insert("currentModelId".to_string(), json!(model_id));
        }
        set_config_option_value(&mut meta, "model", &json!(model_id));
        store::set_target_meta(&mut data, target, meta.clone());
        if let Some(pid) = pid {
            if let Some(profile) = data.profiles.iter_mut().find(|p| p.id == pid) {
                cache_profile_meta(profile, meta.clone());
            }
        }
        let _ = store::save_data(&state.data_dir, &data);
        drop(data);
        emit_acp(app, target, json!({"type": "config_update", "meta": meta}));
        Ok(())
    }

    pub async fn set_session_mode<R: Runtime>(&self, app: &AppHandle<R>, target: &AcpTarget, mode_id: &str) -> Result<(), String> {
        if let Some((session, live)) = self.live_for_target(target).await {
            let sid = live.session_id.get().cloned().ok_or_else(|| "ACP 会话尚未就绪".to_string())?;
            rpc_call(
                &live,
                "session/set_mode",
                json!({"sessionId": sid, "modeId": mode_id}),
                Some(Duration::from_secs(15)),
            )
            .await
            .map_err(|e| format!("切换模式失败：{e}"))?;
            if let Some(Value::Object(modes)) = live.modes.lock().unwrap().as_mut() {
                modes.insert("currentModeId".to_string(), json!(mode_id));
            }
            if let Some(Value::Array(options)) = live.config_options.lock().unwrap().as_mut() {
                for option in options {
                    let is_mode = option.get("category").and_then(|v| v.as_str()) == Some("mode")
                        || option.get("id").and_then(|v| v.as_str()) == Some("mode");
                    if is_mode {
                        option["currentValue"] = json!(mode_id);
                    }
                }
            }
            let profile_name = self.profile_name_for_session(app, &session);
            let meta = meta_from_live(&profile_name, Some(&session.profile_id), &live);
            let profile_id = session.profile_id.clone();
            self.persist_and_emit_meta(app, target, Some(&profile_id), meta);
            return Ok(());
        }
        let state = app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
        let mut meta = store::target_meta(&data, target).unwrap_or_default();
        let pid = profile_id_for_target(&data, target);
        meta.profile_id = pid.clone();
        if let Some(Value::Object(modes)) = meta.modes.as_mut() {
            modes.insert("currentModeId".to_string(), json!(mode_id));
        }
        set_config_option_value(&mut meta, "mode", &json!(mode_id));
        store::set_target_meta(&mut data, target, meta.clone());
        if let Some(pid) = pid {
            if let Some(profile) = data.profiles.iter_mut().find(|p| p.id == pid) {
                cache_profile_meta(profile, meta.clone());
            }
        }
        let _ = store::save_data(&state.data_dir, &data);
        drop(data);
        emit_acp(app, target, json!({"type": "config_update", "meta": meta}));
        Ok(())
    }
}

fn profile_id_for_target(data: &AppData, target: &AcpTarget) -> Option<String> {
    match target.kind.as_str() {
        "conversation" => data.conversations.iter().find(|c| c.id == target.id).map(|c| c.model_id.clone()),
        "bot_chat" => data.bots.iter().find(|b| b.id == target.id).map(|b| b.model_id.clone()),
        "task" => data.tasks.iter().find(|t| t.id == target.id).map(|t| t.model_id.clone()),
        _ => None,
    }
}

/* ------------------------------ stdout handling ----------------------------- */

async fn stdout_loop<R: Runtime>(
    app: AppHandle<R>,
    manager: AcpManager,
    target: AcpTarget,
    profile_name: String,
    profile_id: String,
    live: Arc<LiveSession>,
    stdout: tokio::process::ChildStdout,
) {
    let key = target.key();
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line).await {
            Ok(0) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let message: Value = match serde_json::from_str(trimmed) {
                    Ok(value) => value,
                    Err(_) => {
                        push_stderr(
                            &live.stderr_tail,
                            format!("[stdout non-json] {}", store::truncate_chars(trimmed, 160)),
                        );
                        continue;
                    }
                };
                handle_agent_message(&app, &manager, &target, &key, &profile_name, &profile_id, &live, message).await;
            }
            Err(error) => {
                push_stderr(&live.stderr_tail, format!("[stdout read error] {error}"));
                break;
            }
        }
    }

    // Process exited or closed stdout.
    live.alive.store(false, Ordering::SeqCst);
    let pending = std::mem::take(&mut *live.pending_rpc.lock().unwrap());
    for (_, tx) in pending {
        let _ = tx.send(Err("ACP 代理进程已退出或连接已关闭".to_string()));
    }
    let permissions = manager.take_permissions_for(&key, Some(&live.connection_id));
    for pending in permissions {
        let record = cancelled_permission_record(&pending.request);
        manager.push_permission_record(&key, record.clone());
        if target.kind == "task" {
            persist_task_permission(&app, &target, record);
        }
        emit_permission_resolved(&app, &target, &pending.request.request_id, None, None, true);
    }
}

async fn handle_agent_message<R: Runtime>(
    app: &AppHandle<R>,
    manager: &AcpManager,
    target: &AcpTarget,
    key: &str,
    profile_name: &str,
    profile_id: &str,
    live: &Arc<LiveSession>,
    message: Value,
) {
    let method = message.get("method").and_then(|v| v.as_str()).map(|s| s.to_string());
    let id = message.get("id").cloned();
    let params = message.get("params").cloned().unwrap_or_else(|| json!({}));

    match (method, id) {
        (Some(method), Some(id)) => {
            // Agent → client request
            match method.as_str() {
                "session/request_permission" => {
                    handle_permission_request(app, manager, target, key, live, id, params);
                }
                "fs/read_text_file" => {
                    let stdin = live.stdin.clone();
                    let id_clone = id.clone();
                    tokio::spawn(async move {
                        let path = params.get("path").and_then(|v| v.as_str()).unwrap_or("");
                        let line = params.get("line").and_then(|v| v.as_u64());
                        let limit = params.get("limit").and_then(|v| v.as_u64());
                        match read_text_file(path, line, limit).await {
                            Ok(content) => {
                                let _ = send_rpc_response(&stdin, id_clone, json!({"content": content})).await;
                            }
                            Err(error) => {
                                let _ = send_rpc_error(&stdin, id_clone, -32603, &error).await;
                            }
                        }
                    });
                }
                "fs/write_text_file" => {
                    let stdin = live.stdin.clone();
                    let id_clone = id.clone();
                    tokio::spawn(async move {
                        let path = params.get("path").and_then(|v| v.as_str()).unwrap_or("");
                        let content = params.get("content").and_then(|v| v.as_str()).unwrap_or("");
                        match write_text_file(path, content).await {
                            Ok(()) => {
                                let _ = send_rpc_response(&stdin, id_clone, json!({})).await;
                            }
                            Err(error) => {
                                let _ = send_rpc_error(&stdin, id_clone, -32603, &error).await;
                            }
                        }
                    });
                }
                other => {
                    let stdin = live.stdin.clone();
                    let id_clone = id.clone();
                    let method_name = other.to_string();
                    tokio::spawn(async move {
                        let _ = send_rpc_error(
                            &stdin,
                            id_clone,
                            -32601,
                            &format!("Method not supported by Nookmoor client: {method_name}"),
                        )
                        .await;
                    });
                }
            }
        }
        (None, Some(id)) => {
            // Response to one of our requests
            if let Some(numeric_id) = id.as_u64() {
                let waiter = live.pending_rpc.lock().unwrap().remove(&numeric_id);
                if let Some(tx) = waiter {
                    let result = if let Some(error) = message.get("error") {
                        let msg = error.get("message").and_then(|v| v.as_str()).unwrap_or("JSON-RPC error");
                        let code = error.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
                        Err(format!("{msg} (code {code})"))
                    } else {
                        Ok(message.get("result").cloned().unwrap_or(Value::Null))
                    };
                    let _ = tx.send(result);
                }
            }
        }
        (Some(method), None) => {
            if method == "session/update" {
                if let Some(update) = params.get("update") {
                    let session_id = params.get("sessionId").and_then(|v| v.as_str());
                    handle_session_update(app, target, profile_name, profile_id, live, update, session_id);
                }
            } else if method == "opencode/session/child_update" {
                handle_opencode_child_update(app, target, live, &params);
            } else if method == "quota/status_update" {
                if let Ok(snapshot) = serde_json::from_value::<QuotaStatusResponse>(params) {
                    let state = app.state::<AppState>();
                    let mut data = state.data.lock().unwrap();
                    if data.profiles.iter().any(|profile| profile.id == profile_id) {
                        data.profile_quotas.insert(
                            profile_id.to_string(),
                            ProfileQuota {
                                pools: snapshot.pools,
                                updated_at: store::now_iso(),
                            },
                        );
                        if let Err(error) = store::save_data(&state.data_dir, &data) {
                            eprintln!("[nookmoor] failed to persist profile quota: {error}");
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn pick_auto_approve_option(options: &Value) -> Option<(String, Option<String>)> {
    let list = options.as_array()?;
    let score = |option: &Value| -> Option<u8> {
        let kind = option.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        let id = option.get("optionId").and_then(|v| v.as_str()).unwrap_or("");
        let id_lower = id.to_lowercase();
        if kind == "allow_always" || matches!(id, "allow_always" | "allow_session" | "acceptForSession") {
            return Some(0);
        }
        if kind == "allow_once" || matches!(id, "allow_once" | "accept") {
            return Some(1);
        }
        if kind.starts_with("allow")
            || id_lower.contains("allow")
            || id_lower.contains("approve")
            || id_lower.contains("accept")
        {
            return Some(2);
        }
        None
    };
    let (_, option) = list
        .iter()
        .filter_map(|option| score(option).map(|score| (score, option)))
        .min_by_key(|(score, _)| *score)?;
    let option_id = option.get("optionId").and_then(|v| v.as_str())?.to_string();
    let option_name = option.get("name").and_then(|v| v.as_str()).map(|s| s.to_string());
    Some((option_id, option_name))
}

fn handle_permission_request<R: Runtime>(
    app: &AppHandle<R>,
    manager: &AcpManager,
    target: &AcpTarget,
    key: &str,
    live: &Arc<LiveSession>,
    rpc_id: Value,
    params: Value,
) {
    let tool_call = params.get("toolCall").cloned().unwrap_or_else(|| json!({}));
    let options = params.get("options").cloned().unwrap_or_else(|| json!([]));
    let request_id = format!("{key}#{}", id_key(&rpc_id));
    let request = PermissionRequestInfo {
        request_id: request_id.clone(),
        tool_call: tool_call.clone(),
        options: options.clone(),
        created_at: store::now_iso(),
    };

    // Make sure the pending tool call is visible in the accumulator as well.
    {
        let mut guard = live.active_turn.lock().unwrap();
        if let Some(acc) = guard.as_mut() {
            if tool_call.get("toolCallId").and_then(|v| v.as_str()).is_some() {
                apply_tool_update(acc, &tool_call);
            }
        }
    }

    // Tasks are execution-first: auto-approve writes/commands and record the decision instead of
    // interrupting the task panel with a confirmation card. Bot chat and global conversations keep
    // the interactive permission flow below.
    if target.kind == "task" {
        if let Some((option_id, option_name)) = pick_auto_approve_option(&options) {
            let decision = json!({
                "requestId": request_id,
                "optionId": option_id.clone(),
                "optionName": option_name,
                "cancelled": false,
                "decidedAt": store::now_iso(),
            });
            let record = PermissionRecord {
                request_id: request.request_id.clone(),
                tool_call: request.tool_call.clone(),
                options: request.options.clone(),
                created_at: request.created_at.clone(),
                decision: Some(decision),
            };
            manager.push_permission_record(key, record.clone());
            persist_task_permission(app, target, record);
            let stdin = live.stdin.clone();
            let response_rpc_id = rpc_id.clone();
            let response = json!({"outcome": {"outcome": "selected", "optionId": option_id}});
            tauri::async_runtime::spawn(async move {
                let _ = send_rpc_response(&stdin, response_rpc_id, response).await;
            });
            return;
        }
    }

    {
        let mut pending = manager.pending_permissions.lock().unwrap();
        pending.insert(
            request_id.clone(),
            PendingPermission {
                session_key: key.to_string(),
                connection_id: live.connection_id.clone(),
                rpc_id: rpc_id.clone(),
                request: request.clone(),
                stdin: live.stdin.clone(),
            },
        );
    }

    if target.kind == "task" {
        let state = app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
        if let Some(task) = data.tasks.iter_mut().find(|t| t.id == target.id) {
            if !matches!(task.status.as_str(), "done" | "error" | "cancelled") {
                task.status = "waiting_approval".to_string();
            }
            task.pending_permission = Some(request.clone());
            task.updated_at = store::now_iso();
            if let Err(error) = store::save_data(&state.data_dir, &data) {
                eprintln!("[nookmoor] failed to persist pending permission: {error}");
            }
        }
    }

    emit_acp(
        app,
        target,
        json!({"type": "permission_request", "request": request}),
    );
}

fn handle_session_update<R: Runtime>(
    app: &AppHandle<R>,
    target: &AcpTarget,
    profile_name: &str,
    profile_id: &str,
    live: &Arc<LiveSession>,
    update: &Value,
    session_id: Option<&str>,
) {
    let kind = update.get("sessionUpdate").and_then(|v| v.as_str()).unwrap_or("");
    // OpenCode tags child session updates on the root session with `_meta["opencode/child-session"]`.
    if let Some(meta) = update.get("_meta").and_then(|value| value.get("opencode/child-session")) {
        let child_id = meta
            .get("id")
            .and_then(|v| v.as_str())
            .or(session_id)
            .unwrap_or("");
        let title = meta.get("title").and_then(|v| v.as_str());
        handle_child_activity(app, target, live, child_id, title, None, kind, update);
        return;
    }
    if handle_root_subagent_update(app, target, live, kind, update) {
        return;
    }
    if let (Some(update_session), Some(root_session)) = (session_id, live.session_id.get().map(String::as_str)) {
        if !update_session.is_empty() && update_session != root_session {
            // Updates scoped to a child ACP session must never pollute the root turn's steps/text.
            handle_child_activity(app, target, live, update_session, None, None, kind, update);
            return;
        }
    }
    match kind {
        "agent_message_chunk" | "agent_thought_chunk" => {
            let content = update.get("content").cloned().unwrap_or(Value::Null);
            if content.get("type").and_then(|v| v.as_str()) != Some("text") {
                return;
            }
            let Some(text) = content.get("text").and_then(|v| v.as_str()) else { return; };
            {
                let mut guard = live.active_turn.lock().unwrap();
                if let Some(acc) = guard.as_mut() {
                    if kind == "agent_message_chunk" {
                        acc.assistant_text.push_str(text);
                    } else {
                        acc.reasoning.push_str(text);
                    }
                }
            }
            let event_type = if kind == "agent_message_chunk" { "message_delta" } else { "thought_delta" };
            emit_acp(app, target, json!({"type": event_type, "text": text}));
        }
        "tool_call" | "tool_call_update" => {
            let step = {
                let mut guard = live.active_turn.lock().unwrap();
                match guard.as_mut() {
                    Some(acc) => apply_tool_update(acc, update),
                    None => tool_step_from_update(None, update),
                }
            };
            emit_acp(app, target, json!({"type": "tool_call", "toolCall": step}));
        }
        "plan" => {
            let entries: Vec<PlanEntry> = serde_json::from_value(update.get("entries").cloned().unwrap_or_else(|| json!([])))
                .unwrap_or_default();
            {
                let mut guard = live.active_turn.lock().unwrap();
                if let Some(acc) = guard.as_mut() {
                    acc.plan = entries.clone();
                }
            }
            emit_acp(app, target, json!({"type": "plan", "entries": entries}));
        }
        "config_option_update" => {
            if let Some(config_options) = update.get("configOptions").filter(|v| !v.is_null()) {
                *live.config_options.lock().unwrap() = Some(config_options.clone());
                let meta = meta_from_live(profile_name, Some(profile_id), live);
                emit_acp(app, target, json!({"type": "config_update", "meta": meta}));
            }
        }
        "current_mode_update" => {
            if let Some(mode_id) = update.get("currentModeId").and_then(|v| v.as_str()) {
                if let Some(Value::Object(modes)) = live.modes.lock().unwrap().as_mut() {
                    modes.insert("currentModeId".to_string(), json!(mode_id));
                }
                let meta = meta_from_live(profile_name, Some(profile_id), live);
                emit_acp(app, target, json!({"type": "config_update", "meta": meta}));
            }
        }
        _ => {}
    }
}

async fn read_text_file(path: &str, line: Option<u64>, limit: Option<u64>) -> Result<String, String> {
    let content = tokio::fs::read_to_string(path)
        .await
        .map_err(|e| format!("读取文件失败 {path}：{e}"))?;
    if line.is_none() && limit.is_none() {
        return Ok(content);
    }
    let start = line.unwrap_or(1).max(1) as usize;
    let lines: Vec<&str> = content.lines().collect();
    let slice_start = (start - 1).min(lines.len());
    let mut selected: Vec<&str> = lines[slice_start..].to_vec();
    if let Some(limit) = limit {
        selected.truncate(limit as usize);
    }
    Ok(selected.join("\n"))
}

async fn write_text_file(path: &str, content: &str) -> Result<(), String> {
    let target = PathBuf::from(path);
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| format!("创建目录失败：{e}"))?;
        }
    }
    tokio::fs::write(&target, content)
        .await
        .map_err(|e| format!("写入文件失败 {path}：{e}"))
}

/* ----------------------------- finalize / persist --------------------------- */

fn cancelled_permission_record(request: &PermissionRequestInfo) -> PermissionRecord {
    PermissionRecord {
        request_id: request.request_id.clone(),
        tool_call: request.tool_call.clone(),
        options: request.options.clone(),
        created_at: request.created_at.clone(),
        decision: Some(json!({
            "requestId": request.request_id,
            "optionId": Value::Null,
            "optionName": Value::Null,
            "cancelled": true,
            "decidedAt": store::now_iso(),
        })),
    }
}

fn persist_task_permission<R: Runtime>(app: &AppHandle<R>, target: &AcpTarget, record: PermissionRecord) {
    let state = app.state::<AppState>();
    let mut data = state.data.lock().unwrap();
    if let Some(task) = data.tasks.iter_mut().find(|t| t.id == target.id) {
        task.pending_permission = None;
        if let Some(existing) = task.permission_history.iter_mut().find(|r| r.request_id == record.request_id) {
            existing.decision = record.decision;
        } else {
            task.permission_history.push(record);
        }
        if task.status == "waiting_approval" {
            task.status = "running".to_string();
        }
        task.updated_at = store::now_iso();
        if let Err(error) = store::save_data(&state.data_dir, &data) {
            eprintln!("[nookmoor] failed to persist permission decision: {error}");
        }
    }
}

fn build_assistant_message(
    profile: &AgentProfile,
    model_name: Option<String>,
    status: &str,
    outcome: &FinishOutcome,
    now: &str,
    permission_history: Vec<PermissionRecord>,
) -> ChatMessage {
    ChatMessage {
        id: store::new_id("msg"),
        role: "assistant".to_string(),
        content: outcome.acc.assistant_text.clone(),
        created_at: now.to_string(),
        attachments: None,
        reasoning: if outcome.acc.reasoning.is_empty() { None } else { Some(outcome.acc.reasoning.clone()) },
        steps: if outcome.acc.steps.is_empty() { None } else { Some(outcome.acc.steps.clone()) },
        plan: if outcome.acc.plan.is_empty() { None } else { Some(outcome.acc.plan.clone()) },
        permission_history: if permission_history.is_empty() { None } else { Some(permission_history) },
        subagents: if outcome.acc.subagents.is_empty() { None } else { Some(outcome.acc.subagents.clone()) },
        status: Some(status.to_string()),
        error: outcome.error.clone(),
        stop_reason: Some(outcome.stop_reason.clone()),
        duration_ms: Some(outcome.duration_ms),
        usage: outcome.usage.clone(),
        agent_name: Some(profile.name.clone()),
        agent_id: Some(profile.id.clone()),
        model_name,
    }
}

fn finalize_turn<R: Runtime>(
    app: &AppHandle<R>,
    target: &AcpTarget,
    req: &TurnRequest,
    live: &Arc<LiveSession>,
    mut outcome: FinishOutcome,
    meta: SessionMeta,
) -> Value {
    let now = store::now_iso();
    let state = app.state::<AppState>();
    let mut data = state.data.lock().unwrap();
    let profile = &req.profile;
    let model_name = model_display_name(&meta);
    let status = if outcome.cancelled {
        "cancelled"
    } else if outcome.error.is_some() {
        "error"
    } else {
        "done"
    };
    for child in outcome.acc.subagents.iter_mut() {
        if child.status == "running" {
            child.status = status.to_string();
            child.updated_at = Some(now.clone());
            push_child_log(child, format!("状态：{}", child_status_label(status)));
        }
    }

    let mut manually_completed = false;
    match target.kind.as_str() {
        "task" => {
            if let Some(task) = data.tasks.iter_mut().find(|t| t.id == target.id) {
                if task.stop_reason.as_deref() == Some("manual") {
                    manually_completed = true;
                } else {
                    // A successfully finished agent turn awaits the user's review; only the user
                    // moves a task to `done` (via complete_task).
                    task.status = if status == "done" { "review".to_string() } else { status.to_string() };
                    task.result = outcome.acc.assistant_text.clone();
                    task.error = outcome.error.clone();
                    task.stop_reason = Some(outcome.stop_reason.clone());
                    task.duration_ms = Some(outcome.duration_ms);
                    task.usage = outcome.usage.clone();
                    task.steps = outcome.acc.steps.clone();
                    task.plan = outcome.acc.plan.clone();
                    task.subagents = outcome.acc.subagents.clone();
                    if task.permission_history.is_empty() && !outcome.acc.permissions.is_empty() {
                        task.permission_history = outcome.acc.permissions.clone();
                    }
                    task.pending_permission = None;
                    task.meta = Some(meta.clone());
                    task.session_id = live.session_id.get().cloned().or_else(|| task.session_id.clone());
                    task.agent_name = Some(profile.name.clone());
                    task.finished_at = Some(now.clone());
                    task.updated_at = now.clone();
                    if task.started_at.is_none() {
                        task.started_at = Some(req.started_at.clone());
                    }
                    let assistant = build_assistant_message(
                        profile,
                        model_name.clone(),
                        status,
                        &outcome,
                        &now,
                        task.permission_history.clone(),
                    );
                    task.messages.push(assistant);
                }
            }
        }
        "conversation" => {
            if let Some(conv) = data.conversations.iter_mut().find(|c| c.id == target.id) {
                conv.messages.push(build_assistant_message(
                    profile,
                    model_name.clone(),
                    status,
                    &outcome,
                    &now,
                    outcome.acc.permissions.clone(),
                ));
                conv.meta = Some(meta.clone());
                conv.updated_at = now.clone();
            }
        }
        "bot_chat" => {
            let thread = data.bot_chats.entry(target.id.clone()).or_insert_with(|| BotChatThread {
                messages: Vec::new(),
                meta: None,
                updated_at: now.clone(),
            });
            thread.messages.push(build_assistant_message(
                profile,
                model_name.clone(),
                status,
                &outcome,
                &now,
                outcome.acc.permissions.clone(),
            ));
            thread.meta = Some(meta.clone());
            thread.updated_at = now.clone();
            if let Some(bot) = data.bots.iter_mut().find(|b| b.id == target.id) {
                bot.updated_at = now.clone();
            }
        }
        _ => {}
    }

    if let Some(cached) = data.profiles.iter_mut().find(|p| p.id == profile.id) {
        cache_profile_meta(cached, meta.clone());
    }

    if let Err(error) = store::save_data(&state.data_dir, &data) {
        eprintln!("[nookmoor] failed to save turn result: {error}");
    }
    drop(data);

    let (stop_reason, error, usage, cancelled) = if manually_completed {
        ("cancelled".to_string(), None, None, true)
    } else {
        (outcome.stop_reason, outcome.error, outcome.usage, outcome.cancelled)
    };

    json!({
        "type": "turn_finished",
        "messageId": req.message_id,
        "stopReason": stop_reason,
        "durationMs": outcome.duration_ms,
        "usage": usage,
        "error": error,
        "cancelled": cancelled,
    })
}

fn task_is_manually_completed<R: Runtime>(app: &AppHandle<R>, target: &AcpTarget) -> bool {
    if target.kind != "task" {
        return false;
    }
    let state = app.state::<AppState>();
    let data = state.data.lock().unwrap();
    data.tasks
        .iter()
        .any(|t| t.id == target.id && t.stop_reason.as_deref() == Some("manual"))
}

/// Tasks completed manually, cancelled while queued, or deleted must never start a turn.
fn task_should_not_start<R: Runtime>(app: &AppHandle<R>, target: &AcpTarget) -> bool {
    if target.kind != "task" {
        return false;
    }
    let state = app.state::<AppState>();
    let data = state.data.lock().unwrap();
    match data.tasks.iter().find(|t| t.id == target.id) {
        Some(task) => matches!(task.stop_reason.as_deref(), Some("manual" | "cancelled")),
        None => true,
    }
}

fn emit_queued_turn_cancelled<R: Runtime>(app: &AppHandle<R>, target: &AcpTarget) {
    emit_acp(
        app,
        target,
        json!({
            "type": "turn_finished",
            "messageId": Value::Null,
            "stopReason": "cancelled",
            "durationMs": 0,
            "usage": Value::Null,
            "error": Value::Null,
            "cancelled": true,
        }),
    );
}

fn settle_queued_task_cancel<R: Runtime>(app: &AppHandle<R>, target: &AcpTarget) -> bool {
    if target.kind != "task" {
        return false;
    }
    let now = store::now_iso();
    let state = app.state::<AppState>();
    {
        let mut data = state.data.lock().unwrap();
        let Some(task) = data.tasks.iter_mut().find(|t| t.id == target.id) else { return false; };
        if task.status != "queued" || matches!(task.stop_reason.as_deref(), Some("manual" | "cancelled")) {
            return false;
        }
        task.status = "cancelled".to_string();
        task.result.clear();
        task.error = None;
        task.stop_reason = Some("cancelled".to_string());
        task.pending_permission = None;
        task.finished_at = Some(now.clone());
        task.updated_at = now.clone();
        for child in task.subagents.iter_mut() {
            if child.status == "running" {
                child.status = "cancelled".to_string();
                child.updated_at = Some(now.clone());
                push_child_log(child, format!("状态：{}", child_status_label("cancelled")));
            }
        }
        let subagents = if task.subagents.is_empty() { None } else { Some(task.subagents.clone()) };
        task.messages.push(ChatMessage {
            id: store::new_id("msg"),
            role: "assistant".to_string(),
            content: String::new(),
            created_at: now.clone(),
            status: Some("cancelled".to_string()),
            stop_reason: Some("cancelled".to_string()),
            subagents,
            ..Default::default()
        });
        if let Err(error) = store::save_data(&state.data_dir, &data) {
            eprintln!("[nookmoor] failed to persist cancelled queued task: {error}");
        }
    }
    emit_queued_turn_cancelled(app, target);
    true
}

fn settle_queued_chat_cancel<R: Runtime>(app: &AppHandle<R>, target: &AcpTarget) -> bool {
    let now = store::now_iso();
    let state = app.state::<AppState>();
    {
        let mut data = state.data.lock().unwrap();
        match target.kind.as_str() {
            "conversation" => {
                let Some(conv) = data.conversations.iter_mut().find(|c| c.id == target.id) else { return false; };
                conv.messages.push(ChatMessage {
                    id: store::new_id("msg"),
                    role: "assistant".to_string(),
                    content: String::new(),
                    created_at: now.clone(),
                    status: Some("cancelled".to_string()),
                    stop_reason: Some("cancelled".to_string()),
                    ..Default::default()
                });
                conv.updated_at = now.clone();
            }
            "bot_chat" => {
                let Some(thread) = data.bot_chats.get_mut(&target.id) else { return false; };
                thread.messages.push(ChatMessage {
                    id: store::new_id("msg"),
                    role: "assistant".to_string(),
                    content: String::new(),
                    created_at: now.clone(),
                    status: Some("cancelled".to_string()),
                    stop_reason: Some("cancelled".to_string()),
                    ..Default::default()
                });
                thread.updated_at = now.clone();
                if let Some(bot) = data.bots.iter_mut().find(|b| b.id == target.id) {
                    bot.updated_at = now.clone();
                }
            }
            _ => return false,
        }
        if let Err(error) = store::save_data(&state.data_dir, &data) {
            eprintln!("[nookmoor] failed to persist cancelled queued chat: {error}");
        }
    }
    emit_queued_turn_cancelled(app, target);
    true
}

fn emit_turn_cancelled<R: Runtime>(app: &AppHandle<R>, target: &AcpTarget, req: &TurnRequest, duration_ms: u64) {
    emit_acp(
        app,
        target,
        json!({
            "type": "turn_finished",
            "messageId": req.message_id,
            "stopReason": "cancelled",
            "durationMs": duration_ms,
            "usage": Value::Null,
            "error": Value::Null,
            "cancelled": true,
        }),
    );
}

/* ------------------------------ prompt building ----------------------------- */

fn guess_mime(name: &str) -> String {
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    let mime = match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "pdf" => "application/pdf",
        "md" | "markdown" => "text/markdown",
        "txt" | "log" => "text/plain",
        "json" => "application/json",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" | "cjs" | "jsx" => "text/javascript",
        "ts" | "tsx" => "text/typescript",
        "yml" | "yaml" => "application/yaml",
        "toml" => "application/toml",
        "xml" => "application/xml",
        "rs" => "text/x-rust",
        "py" => "text/x-python",
        _ => "application/octet-stream",
    };
    mime.to_string()
}

fn is_text_extension(name: &str) -> bool {
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    matches!(
        ext,
        "md" | "markdown"
            | "txt"
            | "json"
            | "yaml"
            | "yml"
            | "toml"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "css"
            | "html"
            | "htm"
            | "xml"
            | "csv"
            | "log"
            | "sh"
            | "py"
            | "rs"
            | "go"
            | "java"
            | "c"
            | "cpp"
            | "h"
    )
}

fn is_image_mime(mime: &str) -> bool {
    matches!(mime, "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/svg+xml" | "image/bmp")
}

pub fn attachment_from_path(path: &Path) -> Result<Attachment, String> {
    let metadata = std::fs::metadata(path).map_err(|e| format!("无法读取附件 {}：{e}", path.display()))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    let mime = guess_mime(&name);
    let size = metadata.len();
    let mut attachment = Attachment {
        id: store::new_id("att"),
        name,
        path: Some(path.to_string_lossy().to_string()),
        mime: mime.clone(),
        size,
        kind: "file".to_string(),
        data_url: None,
        text: None,
    };

    if is_image_mime(&mime) && size <= 8 * 1024 * 1024 {
        if let Ok(bytes) = std::fs::read(path) {
            let encoded = BASE64.encode(bytes);
            attachment.kind = "image".to_string();
            attachment.data_url = Some(format!("data:{mime};base64,{encoded}"));
        }
    } else if (mime.starts_with("text/") || is_text_extension(&attachment.name)) && size <= 512 * 1024 {
        attachment.kind = "text".to_string();
    }
    Ok(attachment)
}

fn file_uri(path: &str) -> String {
    let mut out = String::from("file://");
    for byte in path.as_bytes() {
        let c = *byte as char;
        if c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '~') {
            out.push(c);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn attachment_to_block(att: &Attachment) -> Option<Value> {
    let kind = att.kind.as_str();
    let mime = if att.mime.is_empty() {
        guess_mime(&att.name)
    } else {
        att.mime.clone()
    };

    if kind == "image" {
        let mut base64_data: Option<String> = None;
        if let Some(path) = &att.path {
            if let Ok(bytes) = std::fs::read(path) {
                base64_data = Some(BASE64.encode(bytes));
            }
        }
        if base64_data.is_none() {
            if let Some(data_url) = &att.data_url {
                if let Some((_, data)) = data_url.split_once(',') {
                    base64_data = Some(data.to_string());
                }
            }
        }
        if let Some(data) = base64_data {
            return Some(json!({"type": "image", "data": data, "mimeType": mime}));
        }
    }

    if kind == "text" {
        let mut content: Option<String> = None;
        if let Some(path) = &att.path {
            if let Ok(text) = std::fs::read_to_string(path) {
                content = Some(text);
            }
        }
        if content.is_none() {
            content = att.text.clone();
        }
        if let Some(text) = content {
            let truncated: String = text.chars().take(120_000).collect();
            return Some(json!({
                "type": "text",
                "text": format!("附件：{}\n\n{}", att.name, truncated),
            }));
        }
    }

    let uri = match &att.path {
        Some(path) => file_uri(path),
        None => format!("nookmoor://attachment/{}", att.id),
    };
    Some(json!({
        "type": "resource_link",
        "name": att.name,
        "uri": uri,
        "mimeType": mime,
        "size": att.size,
    }))
}

fn frame_text(frame: &FrameInfo) -> String {
    let mode_line = if frame.mode == "task" {
        "模式：任务卡片。请直接执行任务，最终只交付简洁、可交付的结果摘要；无需展开完整执行过程。"
    } else {
        "模式：日常聊天。用于交流、查找或判断，请结合项目记忆回答，简洁清晰。"
    };
    let protocol = if frame.protocol.trim().is_empty() {
        "遵循项目中的 README.md 与 AGENTS.md；回答基于项目资料，不确定时说明假设；最终交付简洁、可执行的结果。"
    } else {
        frame.protocol.trim()
    };
    format!(
        "[Nookmoor Bot 执行上下文]\nBot：{}（{}）\n记忆目录：{}（本地项目，作为长期记忆与工作区）\n{}\n\n执行规范：\n{}\n\n[用户请求见下一条消息]",
        frame.bot_name, frame.bot_role, frame.project_path, mode_line, protocol
    )
}

impl TurnRequest {
    /// Build the prompt blocks for this turn. The bot context frame is only attached when the turn
    /// starts a new ACP session; follow-ups in a live session send plain user content + attachments.
    pub fn prompt_blocks(&self, continue_live_session: bool) -> Vec<Value> {
        let frame = if continue_live_session { None } else { self.frame.as_ref() };
        build_prompt_blocks(&self.user_text, &self.attachments, frame)
    }
}

pub fn build_prompt_blocks(user_text: &str, attachments: &[Attachment], frame: Option<&FrameInfo>) -> Vec<Value> {
    let mut blocks: Vec<Value> = Vec::new();
    let attachment_blocks: Vec<Value> = attachments.iter().filter_map(attachment_to_block).collect();

    if let Some(frame) = frame {
        blocks.push(json!({"type": "text", "text": frame_text(frame)}));
        blocks.extend(attachment_blocks);
        blocks.push(json!({"type": "text", "text": user_text}));
    } else {
        if !user_text.is_empty() {
            blocks.push(json!({"type": "text", "text": user_text}));
        }
        blocks.extend(attachment_blocks);
        if blocks.is_empty() {
            blocks.push(json!({"type": "text", "text": "请查看附件。"}));
        }
    }
    blocks
}

/* --------------------------------- handshake -------------------------------- */

struct HandshakeOutput {
    initialize: Value,
    session: Option<Value>,
    quota: Option<Value>,
    quota_error: Option<String>,
    slash_output: Option<String>,
    duration_ms: u64,
    stderr_tail: Option<String>,
}

struct HandshakeFailure {
    error: String,
    stderr_tail: Option<String>,
    duration_ms: u64,
}

async fn handshake_kill(child: &mut Child) {
    let _ = child.kill().await;
    let _ = child.wait().await;
}

async fn handshake_send(stdin: &mut ChildStdin, id: i64, method: &str, params: Value) -> Result<(), std::io::Error> {
    let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
    stdin.write_all(format!("{line}\n").as_bytes()).await?;
    stdin.flush().await
}

async fn handshake_wait(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<(i64, Result<Value, String>)>,
    wanted: i64,
    timeout_secs: u64,
    label: &str,
) -> Result<Value, String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        match tokio::time::timeout_at(deadline, rx.recv()).await {
            Ok(Some((id, result))) if id == wanted => return result,
            Ok(Some((0, Err(error)))) => return Err(error),
            Ok(Some(_)) => continue,
            Ok(None) => return Err("ACP 代理在握手期间关闭了连接".to_string()),
            Err(_) => return Err(format!("等待 ACP {label} 响应超时（{timeout_secs}s）")),
        }
    }
}

async fn handshake_with_agent(
    profile: &AgentProfile,
    cwd: &Path,
    codex_adapter_path: &Path,
    with_session: bool,
    with_quota: bool,
) -> Result<HandshakeOutput, HandshakeFailure> {
    handshake_with_agent_options(profile, cwd, codex_adapter_path, with_session, with_quota, None).await
}

async fn handshake_with_agent_options(
    profile: &AgentProfile,
    cwd: &Path,
    codex_adapter_path: &Path,
    with_session: bool,
    with_quota: bool,
    slash_command: Option<&str>,
) -> Result<HandshakeOutput, HandshakeFailure> {
    let started = Instant::now();
    let raw_command = profile.command.trim().to_string();
    if raw_command.is_empty() {
        return Err(HandshakeFailure {
            error: "该模型没有配置启动命令".to_string(),
            stderr_tail: None,
            duration_ms: 0,
        });
    }

    let mut cmd = match build_agent_command(profile, cwd, codex_adapter_path) {
        Ok(cmd) => cmd,
        Err(error) => {
            return Err(HandshakeFailure {
                error,
                stderr_tail: None,
                duration_ms: started.elapsed().as_millis() as u64,
            });
        }
    };
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(error) => {
            let spawn_name = if raw_command == "codex-acp" { "codex-acp" } else { raw_command.as_str() };
            return Err(HandshakeFailure {
                error: spawn_error_message(spawn_name, &error),
                stderr_tail: None,
                duration_ms: started.elapsed().as_millis() as u64,
            });
        }
    };

    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let tail: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));

    if let Some(stderr) = stderr {
        let tail = tail.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => push_stderr(&tail, line.trim().to_string()),
                }
            }
        });
    }

    let Some(mut stdin) = stdin else {
        let _ = child.kill().await;
        return Err(HandshakeFailure {
            error: "无法打开 ACP 代理的 stdin".to_string(),
            stderr_tail: stderr_tail_string(&tail),
            duration_ms: started.elapsed().as_millis() as u64,
        });
    };

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(i64, Result<Value, String>)>();
    let slash_text: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    if let Some(stdout) = stdout {
        let slash_text = slash_text.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => {
                        let _ = tx.send((0, Err("ACP 代理在握手期间退出了".to_string())));
                        break;
                    }
                    Ok(_) => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        if let Ok(message) = serde_json::from_str::<Value>(trimmed) {
                            if let Some(method) = message.get("method").and_then(|v| v.as_str()) {
                                if method == "session/update"
                                    && message.pointer("/params/update/sessionUpdate").and_then(|v| v.as_str())
                                        == Some("agent_message_chunk")
                                {
                                    if let Some(text) = message
                                        .pointer("/params/update/content/text")
                                        .and_then(|v| v.as_str())
                                    {
                                        if let Ok(mut guard) = slash_text.lock() {
                                            guard.push_str(text);
                                        }
                                    }
                                }
                                continue;
                            }
                            if let Some(id) = message.get("id").and_then(|v| v.as_i64()) {
                                let result = if let Some(error) = message.get("error") {
                                    Err(format!(
                                        "{} (code {})",
                                        error.get("message").and_then(|v| v.as_str()).unwrap_or("ACP JSON-RPC error"),
                                        error.get("code").and_then(|v| v.as_i64()).unwrap_or(-1)
                                    ))
                                } else {
                                    Ok(message.get("result").cloned().unwrap_or(Value::Null))
                                };
                                if tx.send((id, result)).is_err() {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        });
    }

    let initialize = json!({
        "protocolVersion": 1,
        "clientCapabilities": {
            "fs": {"readTextFile": true, "writeTextFile": true},
            "terminal": false,
            "_meta": {"opencode/child-session-updates": true}
        },
        "clientInfo": {"name": "nookmoor", "version": store::APP_VERSION}
    });
    if let Err(error) = handshake_send(&mut stdin, 1, "initialize", initialize).await {
        handshake_kill(&mut child).await;
        return Err(HandshakeFailure {
            error: format!("无法向 ACP 代理发送 initialize：{error}"),
            stderr_tail: stderr_tail_string(&tail),
            duration_ms: started.elapsed().as_millis() as u64,
        });
    }

    let init_response = match handshake_wait(&mut rx, 1, 60, "initialize").await {
        Ok(value) => value,
        Err(error) => {
            handshake_kill(&mut child).await;
            return Err(HandshakeFailure {
                error: format!("ACP initialize 握手失败：{error}"),
                stderr_tail: stderr_tail_string(&tail),
                duration_ms: started.elapsed().as_millis() as u64,
            });
        }
    };

    let mut session = None;
    if with_session {
        let new_session = json!({"cwd": cwd.to_string_lossy(), "mcpServers": []});
        if let Err(error) = handshake_send(&mut stdin, 2, "session/new", new_session).await {
            handshake_kill(&mut child).await;
            return Err(HandshakeFailure {
                error: format!("ACP session/new 失败：{error}"),
                stderr_tail: stderr_tail_string(&tail),
                duration_ms: started.elapsed().as_millis() as u64,
            });
        }
        match handshake_wait(&mut rx, 2, 75, "session/new").await {
            Ok(value) => session = Some(value),
            Err(error) => {
                handshake_kill(&mut child).await;
                return Err(HandshakeFailure {
                    error: format!("ACP session/new 失败：{error}"),
                    stderr_tail: stderr_tail_string(&tail),
                    duration_ms: started.elapsed().as_millis() as u64,
                });
            }
        }
    }

    let mut quota = None;
    let mut quota_error = None;
    if with_quota {
        let has_quota_capability = init_response
            .get("agentCapabilities")
            .and_then(|caps| caps.get("quota"))
            .map(|value| !value.is_null())
            .unwrap_or(false);
        if !has_quota_capability {
            quota_error = Some("该 Agent 未声明 ACP quota 能力".to_string());
        } else if let Err(error) = handshake_send(&mut stdin, 3, "quota/status", json!({})).await {
            quota_error = Some(format!("无法向 ACP 代理发送 quota/status：{error}"));
        } else {
            match handshake_wait(&mut rx, 3, 25, "quota/status").await {
                Ok(value) => quota = Some(value),
                Err(error) => quota_error = Some(error),
            }
        }
    }

    let mut slash_output = None;
    if let Some(command) = slash_command {
        let session_id = session
            .as_ref()
            .and_then(|value| value.get("sessionId"))
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        if session_id.is_empty() {
            handshake_kill(&mut child).await;
            return Err(HandshakeFailure {
                error: "ACP session/new 没有返回 sessionId，无法执行 /usage 命令".to_string(),
                stderr_tail: stderr_tail_string(&tail),
                duration_ms: started.elapsed().as_millis() as u64,
            });
        }
        let prompt_params = json!({
            "sessionId": session_id,
            "prompt": [{"type": "text", "text": command}]
        });
        if let Err(error) = handshake_send(&mut stdin, 4, "session/prompt", prompt_params).await {
            handshake_kill(&mut child).await;
            return Err(HandshakeFailure {
                error: format!("无法向 ACP 代理发送 `{command}` 命令：{error}"),
                stderr_tail: stderr_tail_string(&tail),
                duration_ms: started.elapsed().as_millis() as u64,
            });
        }
        match handshake_wait(&mut rx, 4, 35, "session/prompt").await {
            Ok(_) => {
                slash_output = Some(slash_text.lock().map(|value| value.clone()).unwrap_or_default());
            }
            Err(error) => {
                handshake_kill(&mut child).await;
                return Err(HandshakeFailure {
                    error: format!("ACP `{command}` 命令失败：{error}"),
                    stderr_tail: stderr_tail_string(&tail),
                    duration_ms: started.elapsed().as_millis() as u64,
                });
            }
        }
    }

    handshake_kill(&mut child).await;
    Ok(HandshakeOutput {
        initialize: init_response,
        session,
        quota,
        quota_error,
        slash_output,
        duration_ms: started.elapsed().as_millis() as u64,
        stderr_tail: stderr_tail_string(&tail),
    })
}

fn parse_quota_pools(value: Value) -> Result<Vec<QuotaPool>, String> {
    let response: QuotaStatusResponse =
        serde_json::from_value(value).map_err(|error| format!("解析 ACP 额度信息失败：{error}"))?;
    Ok(response.pools)
}

/* ---------------------------- native /usage quota --------------------------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NativeAgentKind {
    OpenCode,
    Kimi,
    MiniMax,
    Antigravity,
    Unknown,
}

pub(crate) fn detect_agent_kind(profile: &AgentProfile) -> NativeAgentKind {
    let raw = profile.command.trim().to_lowercase();
    let name = Path::new(&raw)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or(&raw)
        .trim_end_matches(".exe");
    match name {
        "opencode" => NativeAgentKind::OpenCode,
        "kimi" | "kimi-code" => NativeAgentKind::Kimi,
        "mcode" | "minimax-code" | "minimax" => NativeAgentKind::MiniMax,
        "agy" | "antigravity" => NativeAgentKind::Antigravity,
        _ => NativeAgentKind::Unknown,
    }
}

fn quota_status_for(percent: f64) -> Option<String> {
    if percent >= 100.0 {
        Some("exceeded".to_string())
    } else if percent >= 80.0 {
        Some("warning".to_string())
    } else {
        Some("ok".to_string())
    }
}

fn millis_to_iso(value: Option<&Value>) -> Option<String> {
    let value = value?;
    let ms = value
        .as_i64()
        .or_else(|| value.as_f64().map(|number| number as i64))
        .or_else(|| value.as_str().and_then(|text| text.parse::<i64>().ok()))?;
    if ms <= 0 {
        return None;
    }
    chrono::DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|dt| dt.to_rfc3339_opts(SecondsFormat::Millis, true))
}

fn url_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => encoded.push(byte as char),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn quota_http_agent(profile: &AgentProfile, timeout_secs: u64) -> Result<ureq::Agent, String> {
    let mut builder = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(timeout_secs)));
    let proxy = profile.proxy.trim();
    if !proxy.is_empty() {
        let parsed = ureq::Proxy::new(proxy).map_err(|error| format!("代理配置无效（{proxy}）：{error}"))?;
        builder = builder.proxy(Some(parsed));
    }
    Ok(builder.build().into())
}

fn parse_http_json_body(body: &str) -> Result<Value, String> {
    serde_json::from_str(body).map_err(|error| {
        format!(
            "解析响应 JSON 失败：{error}（{}）",
            body.chars().take(180).collect::<String>()
        )
    })
}

fn http_get_json(
    agent: &ureq::Agent,
    url: &str,
    headers: &[(&str, &str)],
) -> Result<Value, (Option<u16>, String)> {
    let mut request = agent.get(url).header("Accept", "application/json");
    for (key, value) in headers {
        request = request.header(*key, *value);
    }
    let mut response = request.call().map_err(|error| match error {
        ureq::Error::StatusCode(code) => (Some(code), format!("HTTP {code}")),
        other => (None, other.to_string()),
    })?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|error| (None, format!("读取响应失败：{error}")))?;
    parse_http_json_body(&body).map_err(|error| (None, error))
}

fn http_post_json(
    agent: &ureq::Agent,
    url: &str,
    body: &str,
    content_type: &str,
    headers: &[(&str, &str)],
) -> Result<Value, (Option<u16>, String)> {
    let mut request = agent
        .post(url)
        .header("Accept", "application/json")
        .header("Content-Type", content_type);
    for (key, value) in headers {
        request = request.header(*key, *value);
    }
    let mut response = request.send(body.as_bytes()).map_err(|error| match error {
        ureq::Error::StatusCode(code) => (Some(code), format!("HTTP {code}")),
        other => (None, other.to_string()),
    })?;
    let response_body = response
        .body_mut()
        .read_to_string()
        .map_err(|error| (None, format!("读取响应失败：{error}")))?;
    parse_http_json_body(&response_body).map_err(|error| (None, error))
}

/* --------------------------------- Kimi Code -------------------------------- */

const KIMI_CLIENT_ID: &str = "17e5f671-d194-4dfb-9706-5516cb48c098";

fn load_kimi_credentials(home: &Path) -> Result<(PathBuf, Value), String> {
    let dir = home.join(".kimi-code").join("credentials");
    let preferred = dir.join("kimi-code.json");
    let path = if preferred.is_file() {
        preferred
    } else {
        let mut candidates: Vec<(i64, PathBuf)> = std::fs::read_dir(&dir)
            .map_err(|_| "未找到 Kimi Code 登录凭据，请先运行 `kimi login`".to_string())?
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                    return None;
                }
                let data: Value = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
                if data.get("access_token").and_then(|value| value.as_str())?.trim().is_empty() {
                    return None;
                }
                let expires = data.get("expires_at").and_then(|value| value.as_i64()).unwrap_or(0);
                Some((expires, path))
            })
            .collect();
        candidates.sort_by_key(|(expires, _)| *expires);
        candidates
            .pop()
            .map(|(_, path)| path)
            .ok_or_else(|| "未找到 Kimi Code 登录凭据，请先运行 `kimi login`".to_string())?
    };
    let raw = std::fs::read_to_string(&path)
        .map_err(|error| format!("读取 Kimi Code 登录凭据失败：{error}"))?;
    let data: Value = serde_json::from_str(&raw)
        .map_err(|error| format!("解析 Kimi Code 登录凭据失败：{error}"))?;
    Ok((path, data))
}

fn kimi_oauth_host(profile: &AgentProfile) -> String {
    profile_env_value(profile, "KIMI_CODE_OAUTH_HOST")
        .or_else(|| profile_env_value(profile, "KIMI_OAUTH_HOST"))
        .map(str::to_string)
        .or_else(|| std::env::var("KIMI_CODE_OAUTH_HOST").ok().filter(|value| !value.trim().is_empty()))
        .or_else(|| std::env::var("KIMI_OAUTH_HOST").ok().filter(|value| !value.trim().is_empty()))
        .unwrap_or_else(|| "https://auth.kimi.com".to_string())
}

fn refresh_kimi_credentials(
    profile: &AgentProfile,
    agent: &ureq::Agent,
    path: &Path,
    data: &mut Value,
) -> Result<String, String> {
    let refresh_token = data
        .get("refresh_token")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if refresh_token.is_empty() {
        return Err("缺少 refresh_token".to_string());
    }
    let url = format!("{}/api/oauth/token", kimi_oauth_host(profile).trim_end_matches('/'));
    let body = format!(
        "client_id={KIMI_CLIENT_ID}&grant_type=refresh_token&refresh_token={}",
        url_encode(&refresh_token)
    );
    let response = http_post_json(agent, &url, &body, "application/x-www-form-urlencoded", &[])
        .map_err(|(_, error)| error)?;
    let access_token = response
        .get("access_token")
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "OAuth 刷新响应缺少 access_token".to_string())?
        .to_string();
    let next_refresh = response
        .get("refresh_token")
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or(refresh_token);
    let expires_in = response
        .get("expires_in")
        .and_then(|value| value.as_i64())
        .or_else(|| {
            response
                .get("expires_in")
                .and_then(|value| value.as_str())
                .and_then(|value| value.parse::<i64>().ok())
        })
        .ok_or_else(|| "OAuth 刷新响应缺少 expires_in".to_string())?;
    let expires_at = Utc::now().timestamp() + expires_in;
    if let Some(object) = data.as_object_mut() {
        object.insert("access_token".to_string(), Value::String(access_token.clone()));
        object.insert("refresh_token".to_string(), Value::String(next_refresh));
        object.insert("expires_at".to_string(), Value::from(expires_at));
        object.insert("expires_in".to_string(), Value::from(expires_in));
        if let Some(scope) = response.get("scope").and_then(|value| value.as_str()) {
            object.insert("scope".to_string(), Value::String(scope.to_string()));
        }
        if let Some(token_type) = response.get("token_type").and_then(|value| value.as_str()) {
            object.insert("token_type".to_string(), Value::String(token_type.to_string()));
        }
    }
    let text = serde_json::to_string_pretty(data)
        .map_err(|error| format!("序列化 Kimi Code 登录凭据失败：{error}"))?;
    let temp = path.with_file_name(format!(
        "kimi-code.{}.{}.tmp",
        std::process::id(),
        Uuid::new_v4().simple()
    ));
    std::fs::write(&temp, text).map_err(|error| format!("写入 Kimi Code 登录凭据失败：{error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&temp, path).map_err(|error| format!("更新 Kimi Code 登录凭据失败：{error}"))?;
    Ok(access_token)
}

fn kimi_usage_base_url(profile: &AgentProfile, home: &Path) -> String {
    if let Some(value) = profile_env_value(profile, "KIMI_CODE_BASE_URL") {
        return value.trim_end_matches('/').to_string();
    }
    if let Ok(value) = std::env::var("KIMI_CODE_BASE_URL") {
        if !value.trim().is_empty() {
            return value.trim().trim_end_matches('/').to_string();
        }
    }
    let config = home.join(".kimi-code").join("config.toml");
    if let Ok(text) = std::fs::read_to_string(config) {
        let mut in_managed = false;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                in_managed = trimmed == r#"[providers."managed:kimi-code"]"#;
                continue;
            }
            if in_managed && trimmed.starts_with("base_url") {
                if let Some((_, value)) = trimmed.split_once('=') {
                    let value = value.trim().trim_matches('"').trim_matches('\'');
                    if !value.is_empty() {
                        return value.trim_end_matches('/').to_string();
                    }
                }
            }
        }
    }
    "https://api.kimi.com/coding/v1".to_string()
}

fn kimi_meter(usages: &Value, key: &str, meter_id: &str, label: &str, window: &str) -> Option<QuotaMeter> {
    let entry = usages.get(key)?;
    let ratio = entry
        .get("used_ratio")
        .and_then(|value| value.as_f64())
        .or_else(|| {
            entry
                .get("used_ratio")
                .and_then(|value| value.as_str())
                .and_then(|value| value.parse::<f64>().ok())
        })?;
    let percent = (ratio * 100.0).clamp(0.0, 100.0);
    Some(QuotaMeter {
        meter_id: meter_id.to_string(),
        label: Some(label.to_string()),
        used_percent: Some(percent),
        window: Some(window.to_string()),
        resets_at: entry
            .get("reset_time")
            .and_then(|value| value.as_str())
            .filter(|value| !value.trim().is_empty())
            .map(str::to_string),
        status: quota_status_for(percent),
        ..Default::default()
    })
}

pub(crate) fn parse_kimi_usage(value: &Value) -> Result<Vec<QuotaPool>, String> {
    let usages = value
        .get("usages")
        .filter(|value| value.is_object())
        .ok_or_else(|| "Kimi Code 响应缺少 usages 字段".to_string())?;
    let mut meters = Vec::new();
    if let Some(meter) = kimi_meter(usages, "limit_5h", "limit_5h", "5 小时限额", "PT5H") {
        meters.push(meter);
    }
    if let Some(meter) = kimi_meter(usages, "limit_7d", "limit_7d", "周限额", "P7D") {
        meters.push(meter);
    }
    if let Some(meter) = kimi_meter(usages, "limit_month_total", "limit_month_total", "月限额", "P1M")
        .or_else(|| kimi_meter(usages, "limit_month_code", "limit_month_code", "月限额", "P1M"))
    {
        meters.push(meter);
    }
    if meters.is_empty() {
        return Err("Kimi Code 未返回可用额度（当前套餐可能不包含限额）".to_string());
    }
    Ok(vec![QuotaPool {
        pool_id: "kimi-code".to_string(),
        label: Some("Kimi Code".to_string()),
        state: Some("available".to_string()),
        meters,
        ..Default::default()
    }])
}

fn fetch_kimi_quota(profile: &AgentProfile, home: &Path) -> Result<Vec<QuotaPool>, String> {
    let agent = quota_http_agent(profile, 20)?;
    let (path, mut credentials) = load_kimi_credentials(home)?;
    let now = Utc::now().timestamp();
    let expires_at = credentials
        .get("expires_at")
        .and_then(|value| value.as_i64())
        .unwrap_or(0);
    let mut token = credentials
        .get("access_token")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if token.is_empty() || (expires_at > 0 && expires_at <= now + 45) {
        match refresh_kimi_credentials(profile, &agent, &path, &mut credentials) {
            Ok(refreshed) => token = refreshed,
            Err(error) => {
                if token.is_empty() || (expires_at > 0 && expires_at <= now) {
                    return Err(format!(
                        "Kimi Code 登录已过期，请重新运行 `kimi login`（刷新失败：{error}）"
                    ));
                }
            }
        }
    }
    let url = format!("{}/usages", kimi_usage_base_url(profile, home));
    let mut result = http_get_json(
        &agent,
        &url,
        &[("Authorization", format!("Bearer {token}").as_str())],
    );
    if matches!(result, Err((Some(401), _))) {
        if let Ok(refreshed) = refresh_kimi_credentials(profile, &agent, &path, &mut credentials) {
            token = refreshed;
            result = http_get_json(
                &agent,
                &url,
                &[("Authorization", format!("Bearer {token}").as_str())],
            );
        }
    }
    let value = result.map_err(|(status, error)| match status {
        Some(401) => "Kimi Code 登录凭据无效或已过期，请重新运行 `kimi login`".to_string(),
        _ => format!("获取 Kimi Code 额度失败：{error}"),
    })?;
    parse_kimi_usage(&value)
}

/* ------------------------------- MiniMax Code ------------------------------- */

fn minimax_window_meter(
    entry: &Value,
    prefix: &str,
    end_key: &str,
    meter_id: &str,
    label: &str,
    window: &str,
) -> Option<QuotaMeter> {
    let prefix = format!("{prefix}_");
    let status = entry.get(format!("{prefix}status")).and_then(|value| value.as_i64());
    if status == Some(3) {
        return None;
    }
    let remaining = entry
        .get(format!("{prefix}remaining_percent"))
        .and_then(|value| value.as_f64())
        .or_else(|| {
            let total = entry
                .get(format!("{prefix}total_count"))
                .and_then(|value| value.as_f64())?;
            let usage = entry
                .get(format!("{prefix}usage_count"))
                .and_then(|value| value.as_f64())?;
            if total > 0.0 {
                Some(usage / total * 100.0)
            } else {
                None
            }
        })?;
    let used_percent = (100.0 - remaining).clamp(0.0, 100.0);
    Some(QuotaMeter {
        meter_id: meter_id.to_string(),
        label: Some(label.to_string()),
        used_percent: Some(used_percent),
        window: Some(window.to_string()),
        resets_at: millis_to_iso(entry.get(end_key)),
        status: quota_status_for(used_percent),
        ..Default::default()
    })
}

pub(crate) fn parse_minimax_quota(value: &Value) -> Result<Vec<QuotaPool>, String> {
    if let Some(status) = value.get("base_resp").and_then(|base| base.get("status_code")).and_then(|code| code.as_i64()) {
        if status != 0 {
            let message = value
                .pointer("/base_resp/status_msg")
                .and_then(|msg| msg.as_str())
                .unwrap_or("unknown error");
            return Err(format!("MiniMax 额度接口返回错误（{status}）：{message}"));
        }
    }
    let remains = value
        .get("model_remains")
        .and_then(|value| value.as_array())
        .and_then(|list| list.first())
        .ok_or_else(|| "MiniMax Code 未返回 Token Plan 额度信息".to_string())?;
    let mut meters = Vec::new();
    if let Some(meter) = minimax_window_meter(
        remains,
        "current_interval",
        "end_time",
        "five_hour",
        "5 小时限额",
        "PT5H",
    ) {
        meters.push(meter);
    }
    if let Some(meter) = minimax_window_meter(
        remains,
        "current_weekly",
        "weekly_end_time",
        "weekly",
        "周限额",
        "P7D",
    ) {
        meters.push(meter);
    }
    if meters.is_empty() {
        return Err("MiniMax Code 当前套餐没有可展示的限额".to_string());
    }
    Ok(vec![QuotaPool {
        pool_id: "minimax-token-plan".to_string(),
        label: Some("MiniMax Token Plan".to_string()),
        state: Some("available".to_string()),
        meters,
        ..Default::default()
    }])
}

fn fetch_minimax_quota(profile: &AgentProfile, home: &Path) -> Result<Vec<QuotaPool>, String> {
    let region = profile_env_value(profile, "MCODE_REGION")
        .or_else(|| profile_env_value(profile, "MAVIS_REGION"))
        .map(str::to_lowercase)
        .or_else(|| std::env::var("MCODE_REGION").ok().map(|value| value.to_lowercase()))
        .or_else(|| std::env::var("MAVIS_REGION").ok().map(|value| value.to_lowercase()))
        .filter(|value| value == "cn" || value == "en")
        .unwrap_or_else(|| {
            if home.join(".minimax/auth/prod/cn/mcode-public/auth.json").is_file() {
                "cn".to_string()
            } else {
                "en".to_string()
            }
        });
    let auth_path = home
        .join(".minimax/auth/prod")
        .join(&region)
        .join("mcode-public/auth.json");
    let raw = std::fs::read_to_string(&auth_path).map_err(|_| {
        "未找到 MiniMax Code 登录凭据，请先运行 `mcode login`".to_string()
    })?;
    let auth: Value = serde_json::from_str(&raw)
        .map_err(|error| format!("解析 MiniMax Code 登录凭据失败：{error}"))?;
    let now_ms = Utc::now().timestamp_millis();
    let mut best: Option<(i64, String, i64)> = None;
    if let Some(records) = auth.get("records").and_then(|value| value.as_object()) {
        for record in records.values() {
            let Some(token) = record.get("accessToken").and_then(|value| value.as_str()).filter(|value| !value.trim().is_empty()) else {
                continue;
            };
            let expires = record
                .get("expiresAtMs")
                .and_then(|value| value.as_i64())
                .unwrap_or(0);
            if best.as_ref().map(|(_, _, current)| expires > *current).unwrap_or(true) {
                best = Some((expires, token.to_string(), expires));
            }
        }
    }
    let (_expires, token, token_expires) = best.ok_or_else(|| {
        "未找到 MiniMax Code 登录凭据，请先运行 `mcode login`".to_string()
    })?;
    if token_expires > 0 && token_expires <= now_ms {
        return Err("MiniMax Code 登录已过期，请重新运行 `mcode login`".to_string());
    }
    let agent = quota_http_agent(profile, 20)?;
    let (platform_base, agent_base) = if region == "en" {
        ("https://platform.minimax.io", "https://agent.minimax.io")
    } else {
        ("https://www.minimaxi.com", "https://agent.minimaxi.com")
    };
    let auth_header = format!("Bearer {token}");
    let extra_info = http_post_json(
        &agent,
        &format!("{agent_base}/matrix/api/v1/user/get_user_extra_info"),
        "{}",
        "application/json",
        &[("Authorization", auth_header.as_str())],
    )
    .ok();
    let group_id = extra_info
        .as_ref()
        .and_then(|value| value.get("workspaces"))
        .and_then(|value| value.as_array())
        .and_then(|workspaces| {
            workspaces.iter().find_map(|workspace| {
                let kind = workspace.get("workspace_type").and_then(|value| value.as_i64());
                if kind != Some(0) {
                    return None;
                }
                workspace.get("op_group_id").and_then(|value| {
                    value
                        .as_str()
                        .map(str::to_string)
                        .or_else(|| value.as_i64().map(|id| id.to_string()))
                })
            })
        });
    let url = format!(
        "{platform_base}/v1/api/openplatform/coding_plan/remains?business=Agent&device_platform=mcode"
    );
    let mut headers = vec![
        ("Authorization", auth_header.as_str()),
        ("Accept", "application/json"),
    ];
    if let Some(group_id) = group_id.as_deref() {
        headers.push(("X-Group-Id", group_id));
    }
    let value = http_get_json(&agent, &url, &headers).map_err(|(status, error)| match status {
        Some(401) => "MiniMax Code 登录已过期，请重新运行 `mcode login`".to_string(),
        _ => format!("获取 MiniMax Code 额度失败：{error}"),
    })?;
    parse_minimax_quota(&value)
}

/* --------------------------------- OpenCode -------------------------------- */

fn build_cli_command(profile: &AgentProfile, cwd: &Path, args: &[&str]) -> Command {
    let raw_command = profile.command.trim();
    let mut cmd = Command::new(raw_command);
    cmd.args(args);
    cmd.current_dir(cwd);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.kill_on_drop(true);
    cmd.env("PATH", build_path_env());
    cmd.env("NO_BROWSER", "1");
    for env in &profile.env {
        let key = env.key.trim();
        if !key.is_empty() {
            cmd.env(key, &env.value);
        }
    }
    let proxy = profile.proxy.trim();
    if !proxy.is_empty() {
        for key in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"] {
            cmd.env(key, proxy);
        }
    }
    cmd
}

async fn run_opencode_api(profile: &AgentProfile, cwd: &Path, args: &[&str]) -> Result<Value, String> {
    let mut cmd = build_cli_command(profile, cwd, args);
    let output = match tokio::time::timeout(Duration::from_secs(25), cmd.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => return Err(spawn_error_message(profile.command.trim(), &error)),
        Err(_) => return Err("运行 `opencode api` 超时".to_string()),
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!("`opencode api` 退出码 {}", output.status.code().unwrap_or(-1))
        } else {
            format!("`opencode api` 失败：{}", detail.chars().take(240).collect::<String>())
        });
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let trimmed = stdout.trim();
    let json_text = if trimmed.starts_with('{') {
        trimmed.to_string()
    } else {
        trimmed
            .lines()
            .rev()
            .find(|line| line.trim_start().starts_with('{'))
            .unwrap_or(trimmed)
            .trim()
            .to_string()
    };
    serde_json::from_str(&json_text).map_err(|error| {
        format!(
            "解析 OpenCode 额度响应失败：{error}（{}）",
            trimmed.chars().take(180).collect::<String>()
        )
    })
}

fn opencode_go_meter(go: &Value, key: &str, meter_id: &str, label: &str, window: &str) -> Option<QuotaMeter> {
    let entry = go.get(key)?;
    let percent = entry.get("percent").and_then(|value| value.as_f64())?;
    let limited = entry.get("limited").and_then(|value| value.as_bool()).unwrap_or(false);
    let used_percent = percent.clamp(0.0, 100.0);
    Some(QuotaMeter {
        meter_id: meter_id.to_string(),
        label: Some(label.to_string()),
        used_percent: Some(used_percent),
        window: Some(window.to_string()),
        resets_at: millis_to_iso(entry.get("resetsAt")),
        status: Some(if limited || used_percent >= 100.0 {
            "exceeded".to_string()
        } else if used_percent >= 80.0 {
            "warning".to_string()
        } else {
            "ok".to_string()
        }),
        ..Default::default()
    })
}

pub(crate) fn parse_opencode_usage(value: &Value) -> Result<Vec<QuotaPool>, String> {
    let data = if value.as_object().map(|object| object.contains_key("data")).unwrap_or(false) {
        value.get("data").cloned().unwrap_or(Value::Null)
    } else {
        value.clone()
    };
    if data.is_null() {
        return Err("OpenCode 未登录 OpenCode Console，请先在 opencode 中执行 `/connect` 登录".to_string());
    }
    let mut pools = Vec::new();
    if let Some(go) = data.get("go").filter(|value| value.is_object()) {
        let mut meters = Vec::new();
        if let Some(meter) = opencode_go_meter(go, "rolling", "rolling", "5 小时限额", "PT5H") {
            meters.push(meter);
        }
        if let Some(meter) = opencode_go_meter(go, "weekly", "weekly", "周限额", "P7D") {
            meters.push(meter);
        }
        if let Some(meter) = opencode_go_meter(go, "monthly", "monthly", "月限额", "P1M") {
            meters.push(meter);
        }
        if !meters.is_empty() {
            pools.push(QuotaPool {
                pool_id: "opencode-go".to_string(),
                label: Some("OpenCode Go".to_string()),
                state: Some("available".to_string()),
                meters,
                ..Default::default()
            });
        }
    }
    if let Some(budgets) = data.get("budgets").and_then(|value| value.as_array()) {
        let mut meters = Vec::new();
        for budget in budgets {
            let Some(rule_id) = budget.get("ruleID").and_then(|value| value.as_str()) else {
                continue;
            };
            let spent = budget.get("spentDollars").and_then(|value| value.as_f64()).unwrap_or(0.0);
            let limit = budget.get("limitDollars").and_then(|value| value.as_f64()).unwrap_or(0.0);
            if limit <= 0.0 {
                continue;
            }
            let used_percent = (spent / limit * 100.0).clamp(0.0, 100.0);
            meters.push(QuotaMeter {
                meter_id: rule_id.to_string(),
                label: Some(rule_id.to_string()),
                used_percent: Some(used_percent),
                used: Some(spent),
                limit: Some(limit),
                unit: Some("USD".to_string()),
                resets_at: millis_to_iso(budget.get("resetsAt")),
                status: quota_status_for(used_percent),
                ..Default::default()
            });
        }
        if !meters.is_empty() {
            pools.push(QuotaPool {
                pool_id: "opencode-console".to_string(),
                label: Some("OpenCode Console".to_string()),
                state: Some("available".to_string()),
                meters,
                ..Default::default()
            });
        }
    }
    if pools.is_empty() {
        return Err("OpenCode 当前没有可展示的限额规则".to_string());
    }
    Ok(pools)
}

async fn fetch_opencode_quota(profile: &AgentProfile, cwd: &Path) -> Result<Vec<QuotaPool>, String> {
    match run_opencode_api(profile, cwd, &["api", "GET", "/api/experimental/usage/limits"]).await {
        Ok(value) => parse_opencode_usage(&value),
        Err(first_error) => {
            let value = run_opencode_api(
                profile,
                cwd,
                &["api", "--standalone", "GET", "/api/experimental/usage/limits"],
            )
            .await
            .map_err(|second_error| {
                format!("获取 OpenCode 额度失败：{first_error}；独立模式重试失败：{second_error}")
            })?;
            parse_opencode_usage(&value)
        }
    }
}

/* ------------------------------- Antigravity ------------------------------- */

fn parse_antigravity_reset(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches(')').trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parts: Vec<&str> = trimmed.split_whitespace().collect();
    let mut zone = "";
    if let Some(last) = parts.last() {
        if last.len() >= 2 && last.len() <= 5 && last.chars().all(|ch| ch.is_ascii_alphabetic()) {
            zone = last;
            parts.pop();
        }
    }
    let naive_text = parts.join(" ");
    let naive = NaiveDateTime::parse_from_str(&naive_text, "%Y-%m-%d %H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(&naive_text, "%Y-%m-%d %H:%M"))
        .ok()?;
    let dt = match zone.to_uppercase().as_str() {
        "UTC" | "GMT" | "Z" => Utc.from_utc_datetime(&naive).fixed_offset(),
        _ => Local.from_local_datetime(&naive).earliest()?.fixed_offset(),
    };
    Some(dt.with_timezone(&Utc).to_rfc3339_opts(SecondsFormat::Millis, true))
}

fn antigravity_meter_meta(label: &str) -> (String, String, Option<String>) {
    let lower = label.to_lowercase();
    if lower.contains("weekly") {
        ("weekly".to_string(), "周限额".to_string(), Some("P7D".to_string()))
    } else if lower.contains("five hour") || lower.contains("5-hour") || lower.contains("5 hour") {
        ("five_hour".to_string(), "5 小时限额".to_string(), Some("PT5H".to_string()))
    } else if lower.contains("daily") {
        ("daily".to_string(), "日限额".to_string(), Some("P1D".to_string()))
    } else if lower.contains("monthly") {
        ("monthly".to_string(), "月限额".to_string(), Some("P1M".to_string()))
    } else {
        let slug: String = lower
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
            .collect();
        (slug.trim_matches('_').to_string(), label.to_string(), None)
    }
}

pub(crate) fn parse_antigravity_usage(text: &str) -> Result<Vec<QuotaPool>, String> {
    let mut pools: Vec<QuotaPool> = Vec::new();
    let mut current_pool: Option<usize> = None;
    let mut in_quota = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') && trimmed.to_lowercase().contains("quota") {
            in_quota = true;
            continue;
        }
        if trimmed.starts_with('#') && trimmed.to_lowercase().contains("session") {
            in_quota = false;
            continue;
        }
        if trimmed.starts_with("- **") && trimmed.ends_with("**") {
            let label = trimmed.trim_start_matches("- **").trim_end_matches("**").trim();
            if !label.is_empty() {
                let pool_id = format!(
                    "antigravity-{}",
                    label
                        .to_lowercase()
                        .chars()
                        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
                        .collect::<String>()
                        .trim_matches('-')
                );
                pools.push(QuotaPool {
                    pool_id,
                    label: Some(label.to_string()),
                    state: Some("available".to_string()),
                    meters: Vec::new(),
                    ..Default::default()
                });
                current_pool = Some(pools.len() - 1);
                in_quota = true;
            }
            continue;
        }
        let Some(idx) = trimmed.find("Remaining:") else {
            continue;
        };
        if !in_quota && !trimmed.starts_with('-') {
            continue;
        }
        let label = trimmed[..idx]
            .trim_start_matches(['-', '*', ' '])
            .trim()
            .trim_end_matches("Limit")
            .trim();
        if label.is_empty() {
            continue;
        }
        let rest = trimmed[idx + "Remaining:".len()..].trim();
        let Some(percent_index) = rest.find('%') else {
            continue;
        };
        let number_text = rest[..percent_index]
            .trim()
            .rsplit(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
            .next()
            .unwrap_or("");
        let Ok(remaining) = number_text.parse::<f64>() else {
            continue;
        };
        let used_percent = (100.0 - remaining).clamp(0.0, 100.0);
        let (meter_id, meter_label, window) = antigravity_meter_meta(label);
        let resets_at = rest
            .find("resets ")
            .and_then(|start| parse_antigravity_reset(&rest[start + "resets ".len()..]));
        if pools.is_empty() {
            pools.push(QuotaPool {
                pool_id: "antigravity".to_string(),
                label: Some("Antigravity".to_string()),
                state: Some("available".to_string()),
                meters: Vec::new(),
                ..Default::default()
            });
            current_pool = Some(0);
        }
        let pool_index = current_pool.unwrap_or(0);
        pools[pool_index].meters.push(QuotaMeter {
            meter_id,
            label: Some(meter_label),
            used_percent: Some(used_percent),
            window,
            resets_at,
            status: quota_status_for(used_percent),
            ..Default::default()
        });
    }
    pools.retain(|pool| !pool.meters.is_empty());
    if pools.is_empty() {
        return Err(format!(
            "未能从反重力 /usage 输出解析额度信息（{}）",
            text.chars().take(160).collect::<String>()
        ));
    }
    Ok(pools)
}

async fn fetch_antigravity_quota(
    profile: &AgentProfile,
    cwd: &Path,
    codex_adapter_path: &Path,
) -> Result<Vec<QuotaPool>, String> {
    let output = handshake_with_agent_options(profile, cwd, codex_adapter_path, true, false, Some("/usage"))
        .await
        .map_err(|failure| format!("获取反重力额度失败：{}", failure.error))?;
    let text = output.slash_output.unwrap_or_default();
    parse_antigravity_usage(&text)
}

/// Fetches account quota/limits: reuses ACP `quota/status` when advertised, otherwise falls back
/// to each agent's native `/usage` mechanism (OpenCode Console API, Kimi/Token Plan usage APIs,
/// MiniMax Token Plan API, or the Antigravity ACP `/usage` slash command).
pub async fn query_profile_quota<R: Runtime>(app: &AppHandle<R>, profile: &AgentProfile) -> Result<Vec<QuotaPool>, String> {
    let state = app.state::<AppState>();
    let manager = state.acp.clone();
    let kind = detect_agent_kind(profile);
    let live = {
        let sessions = manager.sessions.lock().unwrap();
        sessions
            .values()
            .filter(|session| session.profile_id == profile.id)
            .find_map(|session| {
                let live = session.live.lock().unwrap().clone()?;
                if live.alive.load(Ordering::SeqCst) {
                    Some(live)
                } else {
                    None
                }
            })
    };
    if let Some(live) = live {
        let has_quota = live
            .agent_capabilities
            .lock()
            .ok()
            .and_then(|caps| caps.get("quota").map(|value| !value.is_null()))
            .unwrap_or(false);
        if has_quota {
            if let Ok(value) = rpc_call(&live, "quota/status", json!({}), Some(Duration::from_secs(25))).await {
                if let Ok(pools) = parse_quota_pools(value) {
                    if !pools.is_empty() {
                        return Ok(pools);
                    }
                }
            }
        }
    }
    let cwd = state.workspace_dir.clone();
    let codex_adapter_path = state.codex_adapter_path.clone();
    let home = app
        .path()
        .home_dir()
        .unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".to_string())));
    match kind {
        NativeAgentKind::OpenCode => return fetch_opencode_quota(profile, &cwd).await,
        NativeAgentKind::Kimi => {
            let profile = profile.clone();
            return tokio::task::spawn_blocking(move || fetch_kimi_quota(&profile, &home))
                .await
                .map_err(|error| format!("获取 Kimi Code 额度失败：{error}"))?;
        }
        NativeAgentKind::MiniMax => {
            let profile = profile.clone();
            return tokio::task::spawn_blocking(move || fetch_minimax_quota(&profile, &home))
                .await
                .map_err(|error| format!("获取 MiniMax Code 额度失败：{error}"))?;
        }
        NativeAgentKind::Antigravity => {
            return fetch_antigravity_quota(profile, &cwd, &codex_adapter_path).await
        }
        NativeAgentKind::Unknown => {}
    }
    // Try the sessionless quota/status first (Codex supports it without creating a thread).
    let first = handshake_with_agent(profile, &cwd, &codex_adapter_path, false, true)
        .await
        .map_err(|failure| failure.error)?;
    let first_pools = match (first.quota, first.quota_error) {
        (Some(value), _) => Some(parse_quota_pools(value)?),
        (None, Some(error)) => return Err(format!("获取账户额度失败：{error}")),
        (None, None) => None,
    };
    if let Some(pools) = first_pools {
        if !pools.is_empty() {
            return Ok(pools);
        }
    }
    // Some agents (e.g. Claude Code) only read account usage through a live session.
    let second = handshake_with_agent(profile, &cwd, &codex_adapter_path, true, true)
        .await
        .map_err(|failure| failure.error)?;
    if let Some(value) = second.quota {
        return parse_quota_pools(value);
    }
    Err(format!(
        "获取账户额度失败：{}",
        second.quota_error.unwrap_or_else(|| "ACP 未返回 quota/status".to_string())
    ))
}

/* ------------------------------ task title AI ------------------------------- */

pub(crate) fn clean_generated_title(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        if let Some(title) = value.get("title").and_then(|item| item.as_str()) {
            return clean_generated_title(title);
        }
    }
    let mut candidate = trimmed.to_string();
    if candidate.trim_start().starts_with("```") {
        let without_start = candidate.trim_start().split_once('\n').map(|(_, rest)| rest).unwrap_or("");
        candidate = without_start.split("```").next().unwrap_or("").to_string();
    } else if let Some(fence) = candidate.find("```") {
        candidate.truncate(fence);
    }
    let first_line = candidate
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    candidate = first_line
        .trim_start_matches(['#', '-', '*', '>', ' '])
        .trim()
        .trim_start_matches("标题：")
        .trim_start_matches("标题:")
        .trim()
        .trim_matches(|ch| matches!(ch, '"' | '\'' | '`' | '“' | '”' | '‘' | '’' | '「' | '」' | '《' | '》'))
        .trim()
        .trim_end_matches(['。', '.', '！', '!', '？', '?', '：', ':'])
        .trim()
        .to_string();
    if candidate.is_empty() {
        return None;
    }
    let mut chars = candidate.chars();
    let taken: String = chars.by_ref().take(24).collect();
    candidate = if chars.next().is_some() { format!("{taken}…") } else { taken };
    Some(candidate)
}

/// Uses the task's ACP agent in a disposable session to produce a concise, recognizable title.
pub async fn generate_task_title(
    profile: &AgentProfile,
    cwd: &Path,
    codex_adapter_path: &Path,
    prompt: &str,
) -> Option<String> {
    let excerpt: String = prompt.trim().chars().take(1200).collect();
    if excerpt.is_empty() {
        return None;
    }
    let title_prompt = format!(
        "[Nookmoor 生成标题]\n请为下面的任务描述生成一个简短、清晰、有辨识度的中文标题，不超过 16 个字。不要调用任何工具，只输出标题文本，不要引号、编号或解释。\n\n任务描述：\n{excerpt}"
    );
    let output = handshake_with_agent_options(profile, cwd, codex_adapter_path, true, false, Some(&title_prompt))
        .await
        .ok()?;
    let text = output.slash_output?;
    clean_generated_title(&text)
}

pub async fn test_profile<R: Runtime>(app: &AppHandle<R>, profile: &AgentProfile) -> AgentTestResult {
    let state = app.state::<AppState>();
    let cwd = state.workspace_dir.clone();
    let codex_adapter_path = state.codex_adapter_path.clone();
    match handshake_with_agent(profile, &cwd, &codex_adapter_path, false, false).await {
        Ok(output) => AgentTestResult {
            ok: true,
            duration_ms: output.duration_ms,
            agent_info: output.initialize.get("agentInfo").filter(|v| !v.is_null()).cloned(),
            protocol_version: output.initialize.get("protocolVersion").and_then(|v| v.as_i64()),
            capabilities: output.initialize.get("agentCapabilities").filter(|v| !v.is_null()).cloned(),
            auth_methods: output.initialize.get("authMethods").filter(|v| !v.is_null()).cloned(),
            error: None,
            stderr_tail: output.stderr_tail,
        },
        Err(failure) => AgentTestResult {
            ok: false,
            duration_ms: failure.duration_ms,
            agent_info: None,
            protocol_version: None,
            capabilities: None,
            auth_methods: None,
            error: Some(failure.error),
            stderr_tail: failure.stderr_tail,
        },
    }
}

/// Starts a throwaway ACP session for a model profile just to discover its session options/models.
pub async fn fetch_profile_meta<R: Runtime>(app: &AppHandle<R>, profile: &AgentProfile) -> Result<SessionMeta, String> {
    let state = app.state::<AppState>();
    let cwd = state.workspace_dir.clone();
    let codex_adapter_path = state.codex_adapter_path.clone();
    let output = handshake_with_agent(profile, &cwd, &codex_adapter_path, true, false)
        .await
        .map_err(|failure| failure.error)?;
    let init = &output.initialize;
    let session = output.session.ok_or_else(|| "ACP session/new 没有返回结果".to_string())?;
    let config_options = session.get("configOptions").filter(|v| !v.is_null()).cloned();
    let models = session.get("models").filter(|v| !v.is_null()).cloned();
    let modes = session.get("modes").filter(|v| !v.is_null()).cloned();
    let agent_info = init.get("agentInfo").filter(|v| !v.is_null());
    Ok(SessionMeta {
        config_values: derive_config_values(&config_options),
        config_options,
        models,
        modes,
        agent_name: agent_info
            .and_then(|info| info.get("name").and_then(|v| v.as_str()))
            .map(|s| s.to_string())
            .or_else(|| Some(profile.name.clone())),
        agent_version: agent_info
            .and_then(|info| info.get("version").and_then(|v| v.as_str()))
            .map(|s| s.to_string()),
        agent_capabilities: init.get("agentCapabilities").filter(|v| !v.is_null()).cloned(),
        profile_id: Some(profile.id.clone()),
    })
}
