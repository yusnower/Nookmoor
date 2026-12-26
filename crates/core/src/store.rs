use crate::models::*;
use crate::AppHandle;
use chrono::{Duration, SecondsFormat, Utc};
use serde::ser::{Serialize, SerializeSeq, SerializeStruct};
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub const APP_VERSION: &str = "0.0.1";
pub const DATA_FILE: &str = "nookmoor-data.json";
pub const LEGACY_DATA_FILE: &str = "hive-data.json";
pub const LEGACY_CURRENT_IDENTIFIER: &str = "dev.nookmoor.desktop";
pub const LEGACY_IDENTIFIER: &str = "dev.hive.desktop";
pub const DATA_DIR_ENV: &str = "NOOKMOOR_DATA_DIR";
pub const ADOPT_LEGACY_ENV: &str = "NOOKMOOR_ADOPT_LEGACY";

#[cfg(test)]
pub(crate) static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn new_id(prefix: &str) -> String {
    format!("{}_{}", prefix, Uuid::new_v4().simple())
}

pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn ago(ms: i64) -> String {
    (Utc::now() - Duration::milliseconds(ms)).to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn home_dir(_app: &AppHandle) -> PathBuf {
    app_home_dir()
}

pub fn system_home_dir() -> PathBuf {
    app_home_dir()
}

fn app_home_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home);
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.is_empty() {
            return PathBuf::from(profile);
        }
    }
    PathBuf::from("/")
}

pub fn expand_tilde(_app: &AppHandle, input: &str) -> PathBuf {
    let trimmed = input.trim();
    if trimmed == "~" {
        return app_home_dir();
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return app_home_dir().join(rest);
    }
    PathBuf::from(trimmed)
}

/// Explicit data directory override from `NOOKMOOR_DATA_DIR`, when set and non-empty.
pub fn data_dir_override() -> Option<PathBuf> {
    std::env::var_os(DATA_DIR_ENV)
        .filter(|value| !value.to_string_lossy().trim().is_empty())
        .map(PathBuf::from)
}

/// Platform application data directory shared with the existing BOT installation.
/// `NOOKMOOR_DATA_DIR` overrides the platform location without legacy adoption.
pub fn default_data_dir() -> Result<PathBuf, String> {
    if let Some(dir) = data_dir_override() {
        return Ok(dir);
    }
    #[cfg(target_os = "macos")]
    {
        let home = app_home_dir();
        Ok(home
            .join("Library")
            .join("Application Support")
            .join(crate::APP_IDENTIFIER))
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|value| !value.is_empty()) {
            return Ok(PathBuf::from(appdata).join(crate::APP_IDENTIFIER));
        }
        Ok(app_home_dir()
            .join("AppData")
            .join("Roaming")
            .join(crate::APP_IDENTIFIER))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
            return Ok(PathBuf::from(xdg).join(crate::APP_IDENTIFIER));
        }
        Ok(app_home_dir()
            .join(".local")
            .join("share")
            .join(crate::APP_IDENTIFIER))
    }
}

pub fn make_title(prompt: &str, fallback: &str) -> String {
    let first_line = prompt
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let cleaned: String = first_line
        .trim_start_matches('#')
        .trim()
        .chars()
        .filter(|c| !matches!(c, '`' | '*' | '_' | '>'))
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return fallback.to_string();
    }
    let mut chars = collapsed.chars();
    let prefix: String = chars.by_ref().take(26).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

pub fn truncate_chars(text: &str, max: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let prefix: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

/* --------------------------------- storage --------------------------------- */

/// Writes the vendored Codex ACP adapter bundle into app data so runtime never depends on npx.
pub fn ensure_codex_adapter(data_dir: &Path) -> Result<PathBuf, String> {
    const BUNDLE: &[u8] = include_bytes!("../vendor/codex-acp/index.js");
    let dir = data_dir.join("agents");
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建内置适配器目录：{e}"))?;
    const NAME: &str = "codex-acp-2.16.1.mjs";
    let path = dir.join(NAME);
    // A local security patch can change bytes without changing the npm version or length.
    let current = fs::symlink_metadata(&path)
        .is_ok_and(|meta| meta.is_file() && meta.len() == BUNDLE.len() as u64)
        && fs::read(&path).is_ok_and(|contents| contents == BUNDLE);
    if !current {
        replace_private_file(&dir, NAME, BUNDLE)
            .map_err(|e| format!("无法写入 Codex ACP 适配器：{e}"))?;
    }
    Ok(path)
}

/// Test fixture only: the ACP demo agent is not shipped or exposed in the desktop app.
#[cfg(test)]
pub fn materialize_demo_agent(data_dir: &Path) -> Result<PathBuf, String> {
    let dir = data_dir.join("demo-agent");
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建测试代理目录：{e}"))?;
    let path = dir.join("acp-demo-agent.mjs");
    fs::write(&path, include_str!("../fixtures/acp-demo-agent.mjs"))
        .map_err(|e| format!("无法写入测试代理脚本：{e}"))?;
    Ok(path)
}

pub fn save_data(data_dir: &Path, data: &AppData) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|e| format!("无法创建数据目录：{e}"))?;
    let target = data_dir.join(DATA_FILE);
    let tmp = data_dir.join(format!("{DATA_FILE}.{}.tmp", Uuid::new_v4()));
    let result = (|| -> Result<(), String> {
        let file = private_data_file(&tmp).map_err(|e| format!("无法保存数据文件：{e}"))?;
        let mut writer = BufWriter::new(file);
        // Stream the snapshot straight to the private temp file; typed tag
        // values are normalized during serialization, never through a second
        // full-size `Value`/JSON copy in memory.
        serde_json::to_writer_pretty(&mut writer, &DiskAppData(data))
            .map_err(|e| format!("无法序列化数据：{e}"))?;
        writer
            .flush()
            .map_err(|e| format!("无法保存数据文件：{e}"))?;
        drop(writer);
        fs::rename(&tmp, &target).map_err(|e| format!("无法保存数据文件：{e}"))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Disk-only projection of `AppData`: all fields serialize exactly as the
/// derived representation except task tag values, which older versions expect
/// as strings. Streaming this avoids materializing a full JSON Value tree for
/// large histories.
struct DiskAppData<'a>(&'a AppData);

impl Serialize for DiskAppData<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let data = self.0;
        let mut state = serializer.serialize_struct("AppData", 9)?;
        state.serialize_field("schemaVersion", &data.schema_version)?;
        state.serialize_field("bots", &data.bots)?;
        state.serialize_field("tasks", &DiskTasks(&data.tasks))?;
        state.serialize_field("conversations", &data.conversations)?;
        state.serialize_field("botChats", &data.bot_chats)?;
        state.serialize_field("profiles", &data.profiles)?;
        state.serialize_field("settings", &data.settings)?;
        state.serialize_field("profileQuotas", &data.profile_quotas)?;
        state.serialize_field("meta", &data.meta)?;
        state.end()
    }
}

struct DiskTasks<'a>(&'a [Task]);

impl Serialize for DiskTasks<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(self.0.len()))?;
        for task in self.0 {
            seq.serialize_element(&DiskTask(task))?;
        }
        seq.end()
    }
}

struct DiskTask<'a>(&'a Task);

impl Serialize for DiskTask<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let task = self.0;
        let optional = usize::from(task.started_at.is_some())
            + usize::from(task.finished_at.is_some())
            + usize::from(task.error.is_some())
            + usize::from(task.stop_reason.is_some())
            + usize::from(task.duration_ms.is_some())
            + usize::from(task.usage.is_some())
            + usize::from(!task.subagents.is_empty())
            + usize::from(task.pending_permission.is_some())
            + usize::from(task.meta.is_some())
            + usize::from(task.session_id.is_some())
            + usize::from(task.agent_name.is_some())
            + usize::from(task.undelivered_user_message_id.is_some());
        let mut state = serializer.serialize_struct("Task", 15 + optional)?;
        state.serialize_field("id", &task.id)?;
        state.serialize_field("botId", &task.bot_id)?;
        state.serialize_field("title", &task.title)?;
        state.serialize_field("prompt", &task.prompt)?;
        state.serialize_field("tags", &DiskTags(&task.tags))?;
        state.serialize_field("messages", &task.messages)?;
        state.serialize_field("modelId", &task.model_id)?;
        state.serialize_field("status", &task.status)?;
        state.serialize_field("createdAt", &task.created_at)?;
        state.serialize_field("updatedAt", &task.updated_at)?;
        if let Some(value) = &task.started_at {
            state.serialize_field("startedAt", value)?;
        }
        if let Some(value) = &task.finished_at {
            state.serialize_field("finishedAt", value)?;
        }
        state.serialize_field("result", &task.result)?;
        if let Some(value) = &task.error {
            state.serialize_field("error", value)?;
        }
        if let Some(value) = &task.stop_reason {
            state.serialize_field("stopReason", value)?;
        }
        if let Some(value) = &task.duration_ms {
            state.serialize_field("durationMs", value)?;
        }
        if let Some(value) = &task.usage {
            state.serialize_field("usage", value)?;
        }
        state.serialize_field("steps", &task.steps)?;
        state.serialize_field("plan", &task.plan)?;
        if !task.subagents.is_empty() {
            state.serialize_field("subagents", &task.subagents)?;
        }
        if let Some(value) = &task.pending_permission {
            state.serialize_field("pendingPermission", value)?;
        }
        state.serialize_field("permissionHistory", &task.permission_history)?;
        state.serialize_field("attachments", &task.attachments)?;
        if let Some(value) = &task.meta {
            state.serialize_field("meta", value)?;
        }
        if let Some(value) = &task.session_id {
            state.serialize_field("sessionId", value)?;
        }
        if let Some(value) = &task.agent_name {
            state.serialize_field("agentName", value)?;
        }
        if let Some(value) = &task.undelivered_user_message_id {
            state.serialize_field("undeliveredUserMessageId", value)?;
        }
        state.end()
    }
}

struct DiskTags<'a>(&'a [TaskTag]);

impl Serialize for DiskTags<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(self.0.len()))?;
        for tag in self.0 {
            seq.serialize_element(&DiskTag(tag))?;
        }
        seq.end()
    }
}

struct DiskTag<'a>(&'a TaskTag);

impl Serialize for DiskTag<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let tag = self.0;
        let typed = tag.kind != TaskTagType::Text;
        let mut state = serializer.serialize_struct("TaskTag", 2 + usize::from(typed))?;
        state.serialize_field("label", &tag.label)?;
        if typed {
            state.serialize_field("type", &tag.kind)?;
            state.serialize_field("value", &tag.value.to_string())?;
        } else {
            state.serialize_field("value", &tag.value)?;
        }
        state.end()
    }
}

// Publish only complete files. A stale symlink at the final path is replaced, never written through.
fn replace_private_file(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = dir.join(format!("{name}.{}.tmp", Uuid::new_v4()));
    let mut file = private_data_file(&tmp)?;
    let result = file.write_all(bytes);
    drop(file);
    if let Err(error) = result.and_then(|_| fs::rename(&tmp, dir.join(name))) {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    Ok(())
}

// Profiles may include credentials. Restrict access before writing the first byte.
fn private_data_file(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn current_meta(data_dir: &Path) -> AppMeta {
    AppMeta {
        data_dir: data_dir.to_string_lossy().to_string(),
        runtime: "core".to_string(),
        version: APP_VERSION.to_string(),
        desktop: true,
    }
}

/// Copies a legacy data file from `legacy_dir` into `data_dir/nookmoor-data.json`.
/// Existing data files are never overwritten and unrelated files are never touched.
pub fn adopt_legacy_data_dir(legacy_dir: &Path, data_dir: &Path) -> Result<bool, String> {
    if legacy_dir == data_dir {
        return Ok(false);
    }
    let target = data_dir.join(DATA_FILE);
    if target.is_file() || data_dir.join(LEGACY_DATA_FILE).is_file() {
        return Ok(false);
    }
    let source = [DATA_FILE, LEGACY_DATA_FILE]
        .into_iter()
        .map(|name| legacy_dir.join(name))
        .find(|path| path.is_file());
    let Some(source) = source else {
        return Ok(false);
    };
    fs::create_dir_all(data_dir).map_err(|e| format!("无法创建数据目录：{e}"))?;
    let mut old = fs::File::open(&source).map_err(|e| format!("无法读取旧版数据文件：{e}"))?;
    let mut new = private_data_file(&target).map_err(|e| format!("无法创建数据文件：{e}"))?;
    if let Err(error) = std::io::copy(&mut old, &mut new) {
        drop(new);
        let _ = fs::remove_file(&target);
        return Err(format!("无法迁移旧版数据文件：{error}"));
    }
    Ok(true)
}

/// Opt-in first-launch adoption: requires `NOOKMOOR_ADOPT_LEGACY=1`, an empty target data
/// directory and a sibling `dev.nookmoor.desktop` (preferred) or `dev.hive.desktop` data file.
pub fn adopt_legacy_data_if_enabled(data_dir: &Path) -> Result<bool, String> {
    if std::env::var(ADOPT_LEGACY_ENV).ok().as_deref() != Some("1") {
        return Ok(false);
    }
    if data_dir.join(DATA_FILE).is_file() || data_dir.join(LEGACY_DATA_FILE).is_file() {
        return Ok(false);
    }
    let Some(parent) = data_dir.parent() else {
        return Ok(false);
    };
    for identifier in [LEGACY_CURRENT_IDENTIFIER, LEGACY_IDENTIFIER] {
        let legacy_dir = parent.join(identifier);
        if adopt_legacy_data_dir(&legacy_dir, data_dir)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn load_or_seed(app: &AppHandle, data_dir: &Path) -> Result<AppData, String> {
    fs::create_dir_all(data_dir).map_err(|e| format!("无法创建数据目录：{e}"))?;
    let current_file = data_dir.join(DATA_FILE);
    let legacy_file = data_dir.join(LEGACY_DATA_FILE);
    let had_current_file = current_file.is_file();
    let file = if had_current_file {
        current_file
    } else {
        legacy_file
    };
    let mut dirty = !had_current_file;
    let mut data = if file.is_file() {
        let parsed = fs::File::open(&file)
            .ok()
            .and_then(|file| serde_json::from_reader::<_, AppData>(BufReader::new(file)).ok());
        match parsed {
            Some(parsed) if parsed.schema_version == 1 => parsed,
            _ => {
                dirty = true;
                seed_data(app, data_dir)
            }
        }
    } else {
        dirty = true;
        seed_data(app, data_dir)
    };

    data.schema_version = 1;
    let meta = current_meta(data_dir);
    if data.meta != meta {
        data.meta = meta;
        dirty = true;
    }

    // Make sure every bot has a chat thread entry.
    for bot in &data.bots {
        if !data.bot_chats.contains_key(&bot.id) {
            data.bot_chats.insert(
                bot.id.clone(),
                BotChatThread {
                    messages: Vec::new(),
                    meta: None,
                    updated_at: now_iso(),
                },
            );
            dirty = true;
        }
    }

    // Any task still marked active belongs to a previous process — it was interrupted.
    let now = now_iso();
    let mut interrupted_ids: Vec<String> = Vec::new();
    for task in &mut data.tasks {
        if matches!(
            task.status.as_str(),
            "queued" | "running" | "waiting_approval"
        ) {
            task.status = "error".to_string();
            task.error = Some(
                "执行被中断：应用在任务完成前被关闭。项目文件可能未发生改动，可以直接重新执行。"
                    .to_string(),
            );
            task.stop_reason = Some("error".to_string());
            task.pending_permission = None;
            task.finished_at = Some(now.clone());
            task.updated_at = now.clone();
            interrupted_ids.push(task.id.clone());
            dirty = true;
        }
    }

    if migrate_legacy_data(&mut data) {
        dirty = true;
    }
    if ensure_task_messages(&mut data) {
        dirty = true;
    }

    // Tasks interrupted mid-conversation get an assistant error record appended to their history.
    for task in &mut data.tasks {
        if !interrupted_ids.contains(&task.id) {
            continue;
        }
        if task.messages.last().map(|m| m.role.as_str()) == Some("user") {
            let error = task.error.clone().unwrap_or_default();
            task.messages.push(ChatMessage {
                id: new_id("msg"),
                role: "assistant".to_string(),
                content: String::new(),
                created_at: now.clone(),
                status: Some("error".to_string()),
                error: Some(error),
                stop_reason: Some("error".to_string()),
                agent_name: task.agent_name.clone(),
                ..Default::default()
            });
            dirty = true;
        }
    }

    if dirty {
        save_data(data_dir, &data)?;
    }
    Ok(data)
}

/// Old task records only kept a flat result/error; rebuild their conversation history once.
pub fn ensure_task_messages(data: &mut AppData) -> bool {
    let mut changed = false;
    for task in &mut data.tasks {
        if task.messages.is_empty() {
            let messages = synthesize_task_messages(task);
            if !messages.is_empty() {
                task.messages = messages;
                changed = true;
            }
        }
    }
    changed
}

pub fn synthesize_task_messages(task: &Task) -> Vec<ChatMessage> {
    let mut messages = Vec::new();
    if !task.prompt.trim().is_empty() {
        messages.push(ChatMessage {
            id: format!("{}_user", task.id),
            role: "user".to_string(),
            content: task.prompt.clone(),
            created_at: task.created_at.clone(),
            attachments: if task.attachments.is_empty() {
                None
            } else {
                Some(task.attachments.clone())
            },
            ..Default::default()
        });
    }
    let has_assistant = !task.result.trim().is_empty()
        || task.error.is_some()
        || !task.steps.is_empty()
        || matches!(
            task.status.as_str(),
            "review" | "done" | "error" | "cancelled" | "waiting_approval"
        );
    if has_assistant {
        let status = match task.status.as_str() {
            "error" => "error",
            "cancelled" => "cancelled",
            _ => "done",
        };
        messages.push(ChatMessage {
            id: format!("{}_assistant", task.id),
            role: "assistant".to_string(),
            content: task.result.clone(),
            created_at: task
                .finished_at
                .clone()
                .unwrap_or_else(|| task.updated_at.clone()),
            attachments: None,
            reasoning: None,
            steps: if task.steps.is_empty() {
                None
            } else {
                Some(task.steps.clone())
            },
            plan: if task.plan.is_empty() {
                None
            } else {
                Some(task.plan.clone())
            },
            permission_history: if task.permission_history.is_empty() {
                None
            } else {
                Some(task.permission_history.clone())
            },
            subagents: if task.subagents.is_empty() {
                None
            } else {
                Some(task.subagents.clone())
            },
            status: Some(status.to_string()),
            error: task.error.clone(),
            stop_reason: task.stop_reason.clone(),
            duration_ms: task.duration_ms,
            usage: task.usage.clone(),
            agent_name: task.agent_name.clone(),
            agent_id: None,
            model_name: None,
            reply_to: None,
            local_continue: false,
        });
    }
    messages
}

const LEGACY_PROTOCOL_AUTH_LINE: &str = "3. 执行任务时直接推进，遇到写入或高风险操作先请求授权；";
const NEW_PROTOCOL_AUTH_LINE: &str = "3. 执行任务时直接推进，必要时说明关键假设与取舍；";
const LEGACY_SEED_FORGE_AUTH_LINE: &str = "2. 涉及写入文件或运行命令前，先说明目的并等待授权；";
const NEW_SEED_FORGE_AUTH_LINE: &str = "2. 涉及写入文件或运行命令时，直接推进并记录关键改动；";

/// Removes the old default "ask before write/high-risk operation" instructions from saved bots.
pub fn migrate_bot_protocol(protocol: &mut String) -> bool {
    let mut next = protocol.replace(LEGACY_PROTOCOL_AUTH_LINE, NEW_PROTOCOL_AUTH_LINE);
    next = next.replace(LEGACY_SEED_FORGE_AUTH_LINE, NEW_SEED_FORGE_AUTH_LINE);
    if next != *protocol {
        *protocol = next;
        true
    } else {
        false
    }
}

fn is_legacy_test_profile(profile: &AgentProfile) -> bool {
    profile.is_demo
        || profile.id == "profile_demo"
        || profile.name.contains("Hive Demo")
        || profile
            .args
            .iter()
            .any(|arg| arg.contains("acp-demo-agent.mjs"))
}

/// Removes the old built-in test model, upgrades outdated adapter package names and repairs references.
pub fn migrate_legacy_data(data: &mut AppData) -> bool {
    let mut changed = false;

    let before = data.profiles.len();
    data.profiles
        .retain(|profile| !is_legacy_test_profile(profile));
    if data.profiles.len() != before {
        changed = true;
    }

    for profile in &mut data.profiles {
        for arg in &mut profile.args {
            if arg.contains("@zed-industries/claude-code-acp") {
                *arg = arg.replace(
                    "@zed-industries/claude-code-acp",
                    "@agentclientprotocol/claude-agent-acp",
                );
                changed = true;
            }
        }
        // Codex now runs through Nookmoor's vendored adapter + the local codex CLI, never npx at runtime.
        let uses_npx_codex = profile.command.trim() == "npx"
            && profile.args.iter().any(|arg| {
                arg.contains("@zed-industries/codex-acp")
                    || arg.contains("@agentclientprotocol/codex-acp")
            });
        if uses_npx_codex {
            profile.command = "codex-acp".to_string();
            profile.args.clear();
            if profile.description.contains("npx") || profile.description.trim().is_empty() {
                profile.description =
                    "使用内置 Codex ACP 适配器驱动本机 Codex CLI（需已安装并登录 codex）。"
                        .to_string();
            }
            changed = true;
        }
    }

    if data.profiles.is_empty() {
        data.profiles = default_profiles();
        changed = true;
    }

    if data.settings.profiles_revision < PROFILES_REVISION {
        let defaults = default_profiles();
        for id in ["profile_kimi", "profile_minimax", "profile_antigravity"] {
            let Some(preset) = defaults.iter().find(|p| p.id == id) else {
                continue;
            };
            let exists = data.profiles.iter().any(|p| {
                p.id == preset.id || (p.command == preset.command && p.args == preset.args)
            });
            if !exists {
                data.profiles.push(preset.clone());
            }
        }
        data.settings.profiles_revision = PROFILES_REVISION;
        changed = true;
    }

    let valid_ids: std::collections::HashSet<String> =
        data.profiles.iter().map(|p| p.id.clone()).collect();
    let configured_default = data
        .settings
        .default_model_id
        .as_ref()
        .filter(|id| valid_ids.contains(*id))
        .cloned();
    let fallback_id = configured_default.unwrap_or_else(|| {
        data.profiles
            .iter()
            .find(|p| p.enabled)
            .or_else(|| data.profiles.first())
            .map(|p| p.id.clone())
            .unwrap_or_default()
    });
    if data.settings.default_model_id.as_deref() != Some(fallback_id.as_str()) {
        data.settings.default_model_id = Some(fallback_id.clone());
        changed = true;
    }

    for bot in &mut data.bots {
        if !valid_ids.contains(&bot.model_id) {
            bot.model_id = fallback_id.clone();
            changed = true;
        }
        if migrate_bot_protocol(&mut bot.protocol) {
            changed = true;
        }
    }
    for conversation in &mut data.conversations {
        if !valid_ids.contains(&conversation.model_id) {
            conversation.model_id = fallback_id.clone();
            changed = true;
        }
    }
    for task in &mut data.tasks {
        if !valid_ids.contains(&task.model_id) {
            task.model_id = fallback_id.clone();
            changed = true;
        }
        if sanitize_legacy_meta(&mut task.meta) {
            changed = true;
        }
        if task.agent_name.as_deref() == Some("Hive Demo Agent") {
            task.agent_name = None;
            changed = true;
        }
    }

    for conversation in &mut data.conversations {
        if sanitize_legacy_meta(&mut conversation.meta) {
            changed = true;
        }
        for message in &mut conversation.messages {
            if sanitize_legacy_message(message) {
                changed = true;
            }
        }
    }

    for thread in data.bot_chats.values_mut() {
        if sanitize_legacy_meta(&mut thread.meta) {
            changed = true;
        }
        for message in &mut thread.messages {
            if sanitize_legacy_message(message) {
                changed = true;
            }
        }
    }

    changed
}

fn sanitize_legacy_meta(meta: &mut Option<SessionMeta>) -> bool {
    let legacy = match meta.as_ref() {
        Some(meta) => {
            meta.agent_name.as_deref() == Some("Hive Demo Agent")
                || meta
                    .config_values
                    .as_ref()
                    .map(|values| {
                        values.values().any(|value| {
                            matches!(
                                value.as_str(),
                                Some("demo-2.5" | "demo-2.5-pro" | "demo-mini")
                            )
                        })
                    })
                    .unwrap_or(false)
        }
        None => false,
    };
    if legacy {
        *meta = None;
    }
    legacy
}

fn sanitize_legacy_message(message: &mut ChatMessage) -> bool {
    let mut changed = false;
    if message.agent_name.as_deref() == Some("Hive Demo Agent") {
        message.agent_name = None;
        changed = true;
    }
    if message
        .model_name
        .as_deref()
        .map(|name| name.contains("Hive Demo"))
        .unwrap_or(false)
    {
        message.model_name = None;
        changed = true;
    }
    if message.agent_id.as_deref() == Some("profile_demo") {
        message.agent_id = None;
        changed = true;
    }
    changed
}

/* ----------------------------- target meta helpers -------------------------- */

pub fn target_meta(data: &AppData, target: &AcpTarget) -> Option<SessionMeta> {
    match target.kind.as_str() {
        "conversation" => data
            .conversations
            .iter()
            .find(|c| c.id == target.id)
            .and_then(|c| c.meta.clone()),
        "bot_chat" => data.bot_chats.get(&target.id).and_then(|t| t.meta.clone()),
        "task" => data
            .tasks
            .iter()
            .find(|t| t.id == target.id)
            .and_then(|t| t.meta.clone()),
        _ => None,
    }
}

pub fn set_target_meta(data: &mut AppData, target: &AcpTarget, meta: SessionMeta) {
    match target.kind.as_str() {
        "conversation" => {
            if let Some(conv) = data.conversations.iter_mut().find(|c| c.id == target.id) {
                conv.meta = Some(meta);
            }
        }
        "bot_chat" => {
            let entry = data
                .bot_chats
                .entry(target.id.clone())
                .or_insert_with(|| BotChatThread {
                    messages: Vec::new(),
                    meta: None,
                    updated_at: now_iso(),
                });
            entry.meta = Some(meta);
        }
        "task" => {
            if let Some(task) = data.tasks.iter_mut().find(|t| t.id == target.id) {
                task.meta = Some(meta);
            }
        }
        _ => {}
    }
}

pub fn resolve_profile(data: &AppData, id: Option<&str>) -> Option<AgentProfile> {
    let any_enabled = data.profiles.iter().any(|p| p.enabled);
    let usable = |p: &AgentProfile| !any_enabled || p.enabled;

    if let Some(id) = id {
        if let Some(p) = data
            .profiles
            .iter()
            .find(|p| p.id.as_str() == id && usable(p))
        {
            return Some(p.clone());
        }
    }
    if let Some(def) = data.settings.default_model_id.as_deref() {
        if let Some(p) = data
            .profiles
            .iter()
            .find(|p| p.id.as_str() == def && usable(p))
        {
            return Some(p.clone());
        }
    }
    if let Some(p) = data.profiles.iter().find(|p| usable(p)) {
        return Some(p.clone());
    }
    data.profiles.first().cloned()
}

/* ---------------------------------- seed ----------------------------------- */

fn write_if_missing(path: &Path, content: &str) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("无法创建示例项目目录：{e}"))?;
    }
    fs::write(path, content).map_err(|e| format!("无法写入示例项目文件：{e}"))
}

fn create_demo_projects(home: &Path) -> Result<(), String> {
    let base = home.join("Nookmoor");

    let atlas = base.join("atlas-research");
    write_if_missing(
        &atlas.join("README.md"),
        "# Atlas Research\n\n研究型笔记产品的用户研究与竞品分析工作区。\n\n- `research/`：访谈记录与竞品笔记\n- `drafts/`：正在推进的判断与方案\n",
    )?;
    write_if_missing(
        &atlas.join("AGENTS.md"),
        "# Atlas 协作规范\n\n- 所有结论都要回到 `research/` 里的访谈或竞品资料，并标注来源文件。\n- 区分事实、推断与假设；不确定的信息明确说明。\n- 任务最终交付结构化摘要与下一步建议，不粘贴大段执行日志。\n",
    )?;
    write_if_missing(
        &atlas.join("research/interviews-2026-q4.md"),
        "# 用户访谈记录（2026 Q4）\n\n共 6 场访谈。\n\n- 5/6 提到：资料收藏后很难在写作时重新找到上下文。\n- 4/6 提到：AI 总结无法追溯来源，导致不完全信任。\n- 4/6 提到：从笔记到周报/方案仍需要手动复制粘贴。\n- 7/9 的受访者担心项目资料被锁定在云端。\n",
    )?;
    write_if_missing(
        &atlas.join("research/competitors.md"),
        "# 竞品笔记\n\n- Notion AI：全能型，但强依赖云端工作区。\n- Mem：自动整理很强，但用户难以掌控信息结构。\n- Reflect：本地优先体验好，缺少从笔记到交付物的链路。\n- Obsidian 插件生态：灵活但配置成本高。\n",
    )?;
    write_if_missing(
        &atlas.join("drafts/positioning.md"),
        "# 定位草稿\n\n候选方向：研究型用户的第二大脑——本地项目记忆 + 可追溯结论卡片。\n",
    )?;

    let aurora = base.join("aurora-web");
    write_if_missing(
        &aurora.join("README.md"),
        "# Aurora Web\n\nAurora 产品官网与发布页。使用 React + Vite 构建。\n\n```bash\npnpm install\npnpm dev\npnpm build\n```\n",
    )?;
    write_if_missing(
        &aurora.join("AGENTS.md"),
        "# Aurora Web 协作规范\n\n- 遵循现有 React + Vite + CSS 变量风格，不引入无必要依赖。\n- 改动尽量小而完整，直接推进并记录关键改动。\n- 完成后说明改动文件、验证方式与遗留风险。\n",
    )?;
    write_if_missing(
        &aurora.join("package.json"),
        "{\n  \"name\": \"aurora-web\",\n  \"private\": true,\n  \"version\": \"0.4.0\",\n  \"scripts\": {\n    \"dev\": \"vite\",\n    \"build\": \"vite build\"\n  }\n}\n",
    )?;
    write_if_missing(
        &aurora.join("src/pages/home.tsx"),
        "export function HomePage() {\n  return (\n    <main className=\"hero\">\n      <section className=\"hero-copy\">\n        <h1>让复杂的项目重新变得清晰</h1>\n        <p>Aurora 把散落的进展、决策与文件，收进一张清晰的地图。</p>\n        <a className=\"cta\" href=\"/signup\">开始使用</a>\n      </section>\n      <div className=\"hero-art\" aria-hidden=\"true\" />\n    </main>\n  );\n}\n",
    )?;
    write_if_missing(
        &aurora.join("src/styles/home.css"),
        ":root { --aurora-ink: #16211c; --aurora-lime: #c9f26b; }\n.hero { display: grid; grid-template-columns: 1.1fr 0.9fr; gap: 48px; align-items: center; }\n.hero h1 { font-size: clamp(2.25rem, 5.2vw, 4.75rem); line-height: 1.05; }\n",
    )?;
    write_if_missing(
        &aurora.join("src/components/site-nav.tsx"),
        "export function SiteNav() {\n  return (\n    <header className=\"site-nav\">\n      <a className=\"brand\" href=\"/\">Aurora</a>\n      <nav aria-label=\"主导航\">\n        <a href=\"/product\">产品</a>\n        <a href=\"/pricing\">定价</a>\n      </nav>\n    </header>\n  );\n}\n",
    )?;
    write_if_missing(
        &aurora.join("src/features/update.tsx"),
        "// Feature workspace for task-driven edits.\nexport function FeatureUpdate() {\n  return null;\n}\n",
    )?;

    let muse = base.join("muse-studio");
    write_if_missing(
        &muse.join("README.md"),
        "# Muse Studio\n\n品牌表达与发布文案工作区。\n\n- `brand/`：品牌手册与语气规范\n- `launch/`：新品发布相关文案\n",
    )?;
    write_if_missing(
        &muse.join("AGENTS.md"),
        "# Muse 协作规范\n\n- 语气克制、具体、有画面感，避免夸张的营销词和空洞形容词。\n- 先阅读 `brand/voice.md` 与历史文案，再开始写作。\n- 交付可以直接使用的成稿，并简短说明每一版背后的思路。\n",
    )?;
    write_if_missing(
        &muse.join("brand/voice.md"),
        "# 品牌语气手册\n\n- 克制：陈述事实与画面，不堆叠最高级形容词。\n- 清晰：一句话只讲一件事。\n- 有余味：允许留白，让读者自己完成最后一层理解。\n- 避免：颠覆、极致、史上最强、重新定义。\n",
    )?;
    write_if_missing(
        &muse.join("launch/previous.md"),
        "# 历史发布文案\n\n> 把重要的事，放在看得见的地方。\n\n> 好的工具不喧哗，它只是让事情顺起来。\n",
    )?;

    Ok(())
}

pub fn default_profiles() -> Vec<AgentProfile> {
    vec![
        AgentProfile {
            id: "profile_opencode".into(),
            name: "OpenCode".into(),
            description: "本地 OpenCode ACP 代理，适合代码理解、修改与项目级任务。".into(),
            command: "opencode".into(),
            args: vec!["acp".into()],
            env: vec![],
            proxy: String::new(),
            accent: "sky".into(),
            enabled: true,
            max_concurrent: 5,
            is_demo: false,
            cached_meta: None,
            cached_meta_updated_at: None,
            created_at: ago(12 * 86_400_000),
            updated_at: ago(12 * 86_400_000),
        },
        AgentProfile {
            id: "profile_codex".into(),
            name: "Codex".into(),
            description: "使用内置 Codex ACP 适配器驱动本机 Codex CLI（需已安装并登录 codex）。"
                .into(),
            command: "codex-acp".into(),
            args: vec![],
            env: vec![],
            proxy: String::new(),
            accent: "lime".into(),
            enabled: true,
            max_concurrent: 5,
            is_demo: false,
            cached_meta: None,
            cached_meta_updated_at: None,
            created_at: ago(11 * 86_400_000),
            updated_at: ago(11 * 86_400_000),
        },
        AgentProfile {
            id: "profile_claude".into(),
            name: "Claude Code".into(),
            description: "通过官方 ACP 适配器调用 Claude Code（首次启动会由 npx 自动下载适配器）。"
                .into(),
            command: "npx".into(),
            args: vec!["-y".into(), "@agentclientprotocol/claude-agent-acp".into()],
            env: vec![],
            proxy: String::new(),
            accent: "coral".into(),
            enabled: true,
            max_concurrent: 5,
            is_demo: false,
            cached_meta: None,
            cached_meta_updated_at: None,
            created_at: ago(10 * 86_400_000),
            updated_at: ago(10 * 86_400_000),
        },
        AgentProfile {
            id: "profile_gemini".into(),
            name: "Gemini CLI".into(),
            description: "使用 Gemini CLI 的原生 ACP 模式（gemini --acp）。".into(),
            command: "gemini".into(),
            args: vec!["--acp".into()],
            env: vec![],
            proxy: String::new(),
            accent: "violet".into(),
            enabled: true,
            max_concurrent: 5,
            is_demo: false,
            cached_meta: None,
            cached_meta_updated_at: None,
            created_at: ago(9 * 86_400_000),
            updated_at: ago(9 * 86_400_000),
        },
        AgentProfile {
            id: "profile_kimi".into(),
            name: "Kimi Code".into(),
            description: "使用 Kimi Code 原生 ACP 模式（kimi acp，需已安装并登录 Kimi Code CLI）。"
                .into(),
            command: "kimi".into(),
            args: vec!["acp".into()],
            env: vec![],
            proxy: String::new(),
            accent: "teal".into(),
            enabled: true,
            max_concurrent: 5,
            is_demo: false,
            cached_meta: None,
            cached_meta_updated_at: None,
            created_at: ago(8 * 86_400_000),
            updated_at: ago(8 * 86_400_000),
        },
        AgentProfile {
            id: "profile_minimax".into(),
            name: "MiniMax Code".into(),
            description:
                "使用 MiniMax Code 原生 ACP 模式（mcode acp，需已安装并登录 MiniMax Code）。".into(),
            command: "mcode".into(),
            args: vec!["acp".into()],
            env: vec![],
            proxy: String::new(),
            accent: "rose".into(),
            enabled: true,
            max_concurrent: 5,
            is_demo: false,
            cached_meta: None,
            cached_meta_updated_at: None,
            created_at: ago(7 * 86_400_000),
            updated_at: ago(7 * 86_400_000),
        },
        AgentProfile {
            id: "profile_antigravity".into(),
            name: "反重力".into(),
            description:
                "使用 Antigravity CLI 原生 ACP 模式（agy acp，需已安装并登录 Antigravity）。".into(),
            command: "agy".into(),
            args: vec!["acp".into()],
            env: vec![],
            proxy: String::new(),
            accent: "ink".into(),
            enabled: true,
            max_concurrent: 5,
            is_demo: false,
            cached_meta: None,
            cached_meta_updated_at: None,
            created_at: ago(6 * 86_400_000),
            updated_at: ago(6 * 86_400_000),
        },
    ]
}

pub const PROFILES_REVISION: u32 = 2;

/// Seed chats start without ACP session metadata; real config options appear after the first live session.
fn seed_meta_owned() -> SessionMeta {
    SessionMeta::default()
}

fn seed_steps_atlas(prefix: &str) -> Vec<ToolStep> {
    vec![
        ToolStep {
            tool_call_id: format!("{prefix}_1"),
            title: "读取 AGENTS.md 与项目结构".into(),
            kind: Some("read".into()),
            status: "completed".into(),
            locations: Some(json!([{"path": "~/Nookmoor/atlas-research/AGENTS.md"}])),
            raw_input: None,
            raw_output: Some(json!("发现 6 份研究资料与 2 份访谈记录")),
            content: None,
        },
        ToolStep {
            tool_call_id: format!("{prefix}_2"),
            title: "检索用户访谈中的高频痛点".into(),
            kind: Some("search".into()),
            status: "completed".into(),
            locations: None,
            raw_input: Some(json!({"query": "痛点 信任 本地 交付"})),
            raw_output: Some(json!(
                "9 份访谈中，7 份提到资料锁定顾虑，6 份提到 AI 总结缺少出处"
            )),
            content: None,
        },
        ToolStep {
            tool_call_id: format!("{prefix}_3"),
            title: "阅读竞品笔记 research/competitors.md".into(),
            kind: Some("read".into()),
            status: "completed".into(),
            locations: Some(json!([{"path": "~/Nookmoor/atlas-research/research/competitors.md"}])),
            raw_input: None,
            raw_output: Some(json!("梳理了 Notion AI、Mem、Reflect 与 Obsidian 插件生态")),
            content: None,
        },
        ToolStep {
            tool_call_id: format!("{prefix}_4"),
            title: "归纳差异化机会并排序".into(),
            kind: Some("think".into()),
            status: "completed".into(),
            locations: None,
            raw_input: None,
            raw_output: Some(json!("输出 3 个机会点，并按用户价值 × 实现成本排序")),
            content: None,
        },
    ]
}

fn seed_plan_atlas() -> Vec<PlanEntry> {
    vec![
        PlanEntry {
            content: "确认项目背景与研究资料范围".into(),
            priority: Some("high".into()),
            status: "completed".into(),
        },
        PlanEntry {
            content: "归纳用户访谈中的高频信号".into(),
            priority: Some("high".into()),
            status: "completed".into(),
        },
        PlanEntry {
            content: "对照竞品找到空白地带".into(),
            priority: Some("medium".into()),
            status: "completed".into(),
        },
        PlanEntry {
            content: "输出带优先级的切入建议".into(),
            priority: Some("high".into()),
            status: "completed".into(),
        },
    ]
}

fn seed_data_inner(bots: Vec<Bot>) -> AppData {
    let atlas_id = bots
        .first()
        .map(|b| b.id.clone())
        .unwrap_or_else(|| "bot_atlas".into());
    let forge_id = bots
        .get(1)
        .map(|b| b.id.clone())
        .unwrap_or_else(|| "bot_forge".into());
    let muse_id = bots
        .get(2)
        .map(|b| b.id.clone())
        .unwrap_or_else(|| "bot_muse".into());

    let atlas_done_1 = Task {
        id: "task_atlas_opportunities".into(),
        tags: vec![],
        bot_id: atlas_id.clone(),
        title: "梳理 AI 笔记产品的差异化切入点".into(),
        prompt: "阅读项目里的竞品笔记与用户访谈，梳理我们在 AI 笔记方向可以切入的 3 个差异化机会，并给出优先级建议。".into(),
        messages: vec![],
        model_id: "profile_opencode".into(),
        status: "done".into(),
        created_at: ago(2 * 3_600_000 + 25 * 60_000),
        updated_at: ago(2 * 3_600_000 + 6 * 60_000),
        started_at: Some(ago(2 * 3_600_000 + 25 * 60_000)),
        finished_at: Some(ago(2 * 3_600_000 + 6 * 60_000)),
        result: [
            "## 结论",
            "",
            "与其在「全能 AI 笔记」上和 Notion、Mem 正面竞争，我们更适合从 **「研究型用户的第二大脑」** 切入：先把「收集 → 提炼 → 产出」这条链路做顺，而不是继续堆叠生成功能。",
            "",
            "### 三个差异化机会",
            "",
            "| 机会 | 用户信号 | 优先级 |",
            "| --- | --- | --- |",
            "| **本地优先的项目记忆** | 访谈中 7/9 的用户担心资料被锁定在云端 | P0 |",
            "| **来源可追溯的结论卡片** | 用户不信任没有出处的 AI 总结 | P0 |",
            "| **从笔记直接生成交付物** | 访谈里最花时间的环节是「把笔记变成汇报」 | P1 |",
            "",
            "### 建议的下一步",
            "",
            "1. 用两周做一个 **只读项目记忆 + 带引用的结论卡片** 原型，验证用户是否愿意把真实项目资料放进来。",
            "2. 在访谈中补充测试「一键导出周报」的付费意愿，再决定是否投入 P1。",
            "3. 暂缓通用写作助手：它与现有产品同质化严重，也无法复用我们的本地项目优势。",
            "",
            "> 关键依据：`research/interviews-2026-q4.md`、`research/competitors.md`、`README.md`",
        ].join("\n"),
        error: None,
        stop_reason: Some("end_turn".into()),
        duration_ms: Some(18_400),
        usage: Some(json!({"inputTokens": 18420, "outputTokens": 1630, "totalTokens": 20050})),
        steps: seed_steps_atlas("seed_atlas"),
        plan: seed_plan_atlas(),
        subagents: vec![],
        pending_permission: None,
        permission_history: vec![],
        attachments: vec![],
        meta: Some(seed_meta_owned()),
        session_id: Some("seed-session-task_atlas_opportunities".into()),
        agent_name: Some("OpenCode".into()),
        undelivered_user_message_id: None,
    };

    let atlas_done_2 = Task {
        id: "task_atlas_interview".into(),
        tags: vec![],
        bot_id: atlas_id.clone(),
        title: "整理用户访谈里的核心痛点".into(),
        prompt: "把 research 目录下最近的用户访谈整理成一页痛点摘要，标注出现频次最高的三个问题。"
            .into(),
        messages: vec![],
        model_id: "profile_opencode".into(),
        status: "done".into(),
        created_at: ago(86_400_000 + 3 * 3_600_000),
        updated_at: ago(86_400_000 + 2 * 3_600_000 + 52 * 60_000),
        started_at: Some(ago(86_400_000 + 3 * 3_600_000)),
        finished_at: Some(ago(86_400_000 + 2 * 3_600_000 + 52 * 60_000)),
        result: [
            "## 一页摘要",
            "",
            "最近 6 场访谈（4 位产品经理、2 位独立研究者）反复提到三个问题：",
            "",
            "1. **资料收进来之后就「沉底」了**（5/6）—— 收藏很快，但真正写作时找不到当时的上下文。",
            "2. **AI 总结无法追溯来源**（4/6）—— 用户需要知道结论来自哪一段原始记录。",
            "3. **从笔记到交付物断层**（4/6）—— 周报、方案仍需要手动复制粘贴到另一个工具。",
            "",
            "**建议**：下一轮访谈重点验证「带引用的结论卡片」是否能提升用户对 AI 总结的信任度。",
        ]
        .join("\n"),
        error: None,
        stop_reason: Some("end_turn".into()),
        duration_ms: Some(21_800),
        usage: Some(json!({"inputTokens": 15210, "outputTokens": 1180, "totalTokens": 16390})),
        steps: seed_steps_atlas("seed_atlas_int")
            .into_iter()
            .take(3)
            .collect(),
        plan: seed_plan_atlas(),
        subagents: vec![],
        pending_permission: None,
        permission_history: vec![],
        attachments: vec![],
        meta: Some(seed_meta_owned()),
        session_id: Some("seed-session-task_atlas_interview".into()),
        agent_name: Some("OpenCode".into()),
        undelivered_user_message_id: None,
    };

    let forge_hero = Task {
        id: "task_forge_hero".into(),
        bot_id: forge_id.clone(),
        title: "重构首页 Hero 区域的响应式布局".into(),
        tags: vec![
            TaskTag::text("项目", "aurora-web"),
            TaskTag::text("模块", "首页 Hero"),
        ],
        prompt: "首页 Hero 在 1024px 以下会和插画重叠，移动端 CTA 也挤在一起。请重构 Hero 区域的响应式布局，保持现有视觉风格。".into(),
        messages: vec![],
        model_id: "profile_opencode".into(),
        status: "done".into(),
        created_at: ago(4 * 3_600_000),
        updated_at: ago(3 * 3_600_000 + 45 * 60_000),
        started_at: Some(ago(4 * 3_600_000)),
        finished_at: Some(ago(3 * 3_600_000 + 45 * 60_000)),
        result: [
            "已完成首页 Hero 区域的响应式重构，视觉风格保持不变。",
            "",
            "### 完成内容",
            "- 将 Hero 容器改为 **12 列 CSS Grid**，在 `≤ 1080px` 时切换为上下堆叠布局，标题与插画不再重叠。",
            "- 标题字号改为 `clamp(2.25rem, 5.2vw, 4.75rem)`，中屏过渡更平滑。",
            "- 移动端 CTA 改为全宽纵向排列，主按钮保持视觉优先。",
            "",
            "### 关键改动",
            "- `src/pages/home.tsx`：拆分 Hero 内容区与插画区，补充语义化结构。",
            "- `src/styles/home.css`：新增 `1080px`、`720px` 两档断点与流体字号。",
            "",
            "### 验证",
            "- `pnpm build` 通过，无新增告警。",
            "- 人工检查 1440 / 1024 / 390 三档视口，布局与文案顺序正常。",
        ].join("\n"),
        error: None,
        stop_reason: Some("end_turn".into()),
        duration_ms: Some(152_000),
        usage: Some(json!({"inputTokens": 26380, "outputTokens": 2940, "totalTokens": 29320})),
        steps: vec![
            ToolStep {
                tool_call_id: "seed_forge_1".into(),
                title: "读取 AGENTS.md 与页面入口".into(),
                kind: Some("read".into()),
                status: "completed".into(),
                locations: Some(json!([
                    {"path": "~/Nookmoor/aurora-web/src/pages/home.tsx"},
                    {"path": "~/Nookmoor/aurora-web/src/styles/home.css"}
                ])),
                raw_input: None,
                raw_output: None,
                content: None,
            },
            ToolStep {
                tool_call_id: "seed_forge_2".into(),
                title: "记录 1440 / 1024 / 390 三档当前布局".into(),
                kind: Some("search".into()),
                status: "completed".into(),
                locations: None,
                raw_input: None,
                raw_output: Some(json!("Hero 在 1024px 以下标题与插画重叠，390px 下 CTA 换行拥挤")),
                content: None,
            },
            ToolStep {
                tool_call_id: "seed_forge_3".into(),
                title: "重构 Hero 栅格与流体字号".into(),
                kind: Some("edit".into()),
                status: "completed".into(),
                locations: Some(json!([
                    {"path": "~/Nookmoor/aurora-web/src/pages/home.tsx"},
                    {"path": "~/Nookmoor/aurora-web/src/styles/home.css"}
                ])),
                raw_input: None,
                raw_output: Some(json!("改用 12 列栅格 + clamp() 字号，移动端改为单列堆叠")),
                content: None,
            },
            ToolStep {
                tool_call_id: "seed_forge_4".into(),
                title: "运行 pnpm build 验证".into(),
                kind: Some("execute".into()),
                status: "completed".into(),
                locations: None,
                raw_input: None,
                raw_output: Some(json!("vite build 通过，产物 184 kB gzip")),
                content: None,
            },
        ],
        plan: vec![
            PlanEntry { content: "复现三档视口下的布局问题".into(), priority: Some("high".into()), status: "completed".into() },
            PlanEntry { content: "调整 Hero 栅格与流体字号".into(), priority: Some("high".into()), status: "completed".into() },
            PlanEntry { content: "运行构建并核对断点".into(), priority: Some("medium".into()), status: "completed".into() },
        ],
        subagents: vec![],
        pending_permission: None,
        permission_history: vec![PermissionRecord {
            request_id: "seed_perm_forge".into(),
            tool_call: json!({
                "toolCallId": "seed_forge_3",
                "title": "重构 Hero 栅格与流体字号",
                "kind": "edit",
                "locations": [
                    {"path": "~/Nookmoor/aurora-web/src/pages/home.tsx"},
                    {"path": "~/Nookmoor/aurora-web/src/styles/home.css"}
                ]
            }),
            options: json!([
                {"optionId": "allow_once", "name": "允许一次", "kind": "allow_once"},
                {"optionId": "reject_once", "name": "拒绝", "kind": "reject_once"}
            ]),
            created_at: ago(3 * 3_600_000 + 48 * 60_000),
            decision: Some(json!({
                "requestId": "seed_perm_forge",
                "optionId": "allow_once",
                "optionName": "允许一次",
                "decidedAt": ago(3 * 3_600_000 + 48 * 60_000 + 8_000)
            })),
        }],
        attachments: vec![],
        meta: Some(seed_meta_owned()),
        session_id: Some("seed-session-task_forge_hero".into()),
        agent_name: Some("OpenCode".into()),
        undelivered_user_message_id: None,
    };

    let forge_error = Task {
        id: "task_forge_safari".into(),
        bot_id: forge_id.clone(),
        title: "修复移动端导航在 Safari 下的闪烁问题".into(),
        tags: vec![
            TaskTag::text("项目", "aurora-web"),
            TaskTag::text("模块", "移动端导航"),
        ],
        prompt: "有用户反馈移动端顶部导航在 iOS Safari 滚动时会间歇性闪烁，请定位原因并修复。"
            .into(),
        messages: vec![],
        model_id: "profile_opencode".into(),
        status: "error".into(),
        created_at: ago(50 * 60_000),
        updated_at: ago(48 * 60_000),
        started_at: Some(ago(50 * 60_000)),
        finished_at: Some(ago(48 * 60_000)),
        result: String::new(),
        error: Some(
            "Agent 进程在读取文件时意外退出（exit code 1）。项目文件未发生改动，可以直接重新执行。"
                .into(),
        ),
        stop_reason: Some("error".into()),
        duration_ms: Some(94_000),
        usage: None,
        steps: vec![
            ToolStep {
                tool_call_id: "seed_forge_err_1".into(),
                title: "定位 Safari 导航闪烁相关样式".into(),
                kind: Some("search".into()),
                status: "completed".into(),
                locations: Some(
                    json!([{"path": "~/Nookmoor/aurora-web/src/components/site-nav.tsx"}]),
                ),
                raw_input: None,
                raw_output: None,
                content: None,
            },
            ToolStep {
                tool_call_id: "seed_forge_err_2".into(),
                title: "读取 site-nav.tsx".into(),
                kind: Some("read".into()),
                status: "failed".into(),
                locations: None,
                raw_input: None,
                raw_output: Some(json!("Agent 进程在读取文件时意外退出")),
                content: None,
            },
        ],
        plan: vec![
            PlanEntry {
                content: "定位闪烁相关的样式与脚本".into(),
                priority: Some("high".into()),
                status: "in_progress".into(),
            },
            PlanEntry {
                content: "修复并验证".into(),
                priority: Some("high".into()),
                status: "pending".into(),
            },
        ],
        subagents: vec![],
        pending_permission: None,
        permission_history: vec![],
        attachments: vec![],
        meta: Some(seed_meta_owned()),
        session_id: Some("seed-session-task_forge_safari".into()),
        agent_name: Some("OpenCode".into()),
        undelivered_user_message_id: None,
    };

    let muse_task = Task {
        id: "task_muse_headline".into(),
        tags: vec![],
        bot_id: muse_id.clone(),
        title: "为 Aurora 新品发布写 3 版主标题".into(),
        prompt: "围绕「让复杂的项目重新变得清晰」这一主题，写 3 版新品发布主标题，语气克制、有画面感，不要使用夸张的营销词。".into(),
        messages: vec![],
        model_id: "profile_opencode".into(),
        status: "done".into(),
        created_at: ago(5 * 3_600_000 + 20 * 60_000),
        updated_at: ago(5 * 3_600_000 + 5 * 60_000),
        started_at: Some(ago(5 * 3_600_000 + 20 * 60_000)),
        finished_at: Some(ago(5 * 3_600_000 + 5 * 60_000)),
        result: [
            "### 三版主标题",
            "",
            "**01 · 强调秩序**",
            "> 让纷乱的项目，重新各归其位。",
            "",
            "副标题：Aurora 把散落的进展、决策与文件，收进一张清晰的地图。",
            "",
            "**02 · 强调掌控感**",
            "> 复杂没有消失，只是终于看得清了。",
            "",
            "副标题：从第一行需求到最后一次交付，Aurora 让你始终知道事情进行到了哪里。",
            "",
            "**03 · 强调节奏**",
            "> 少一点追问，多一点进展。",
            "",
            "副标题：让项目自己讲清楚现状，把时间留给真正重要的决定。",
            "",
            "### 选择建议",
            "- 发布会主视觉推荐 **01**：意象与 Aurora 的「晨光 / 秩序」品牌资产最一致。",
            "- 社媒传播推荐 **03**：更口语，适合作为信息流的第一句话。",
        ].join("\n"),
        error: None,
        stop_reason: Some("end_turn".into()),
        duration_ms: Some(11_200),
        usage: Some(json!({"inputTokens": 8420, "outputTokens": 720, "totalTokens": 9140})),
        steps: vec![
            ToolStep {
                tool_call_id: "seed_muse_1".into(),
                title: "读取品牌手册与历史发布文案".into(),
                kind: Some("read".into()),
                status: "completed".into(),
                locations: Some(json!([
                    {"path": "~/Nookmoor/muse-studio/brand/voice.md"},
                    {"path": "~/Nookmoor/muse-studio/launch/previous.md"}
                ])),
                raw_input: None,
                raw_output: None,
                content: None,
            },
            ToolStep {
                tool_call_id: "seed_muse_2".into(),
                title: "生成并筛选候选标题".into(),
                kind: Some("think".into()),
                status: "completed".into(),
                locations: None,
                raw_input: None,
                raw_output: Some(json!("从 12 条候选标题中保留 3 条，分别强调秩序、速度与掌控感")),
                content: None,
            },
        ],
        plan: vec![
            PlanEntry { content: "对齐品牌语气与禁用词".into(), priority: Some("medium".into()), status: "completed".into() },
            PlanEntry { content: "产出并筛选三版标题".into(), priority: Some("high".into()), status: "completed".into() },
        ],
        subagents: vec![],
        pending_permission: None,
        permission_history: vec![],
        attachments: vec![],
        meta: Some(seed_meta_owned()),
        session_id: Some("seed-session-task_muse_headline".into()),
        agent_name: Some("OpenCode".into()),
        undelivered_user_message_id: None,
    };

    let conv_tauri = Conversation {
        id: "conv_tauri".into(),
        title: "对比 Tauri 2 与 Electron 的取舍".into(),
        model_id: "profile_opencode".into(),
        cwd: None,
        messages: vec![
            ChatMessage {
                id: "msg_conv_1_user".into(),
                role: "user".into(),
                content: "我们在做一个桌面端 Agent 工作台，Tauri 2 和 Electron 该怎么选？主要诉求是安装包小、内存占用低，并且需要能启动本地的 CLI Agent 进程。".into(),
                created_at: ago(3 * 3_600_000 + 12 * 60_000),
                ..Default::default()
            },
            ChatMessage {
                id: "msg_conv_1_assistant".into(),
                role: "assistant".into(),
                content: [
                    "按你的诉求，**优先选 Tauri 2**。可以把决策拆成三层看：",
                    "",
                    "### 1. 体积与内存",
                    "- Tauri 使用系统 WebView，macOS 安装包通常可以控制在 **10–25 MB**，而 Electron 往往从 90 MB 起步。",
                    "- 但 WebView 的差异意味着你需要多测一轮 Safari / WebView2 的 CSS 兼容性。",
                    "",
                    "### 2. 本地进程管理",
                    "- Tauri 的 Rust 后端用 `tokio::process` 管理 ACP Agent 子进程很顺手，stdin/stdout 的 JSON-RPC 流可以直接在 Rust 侧做路由。",
                    "- Electron 的 Node 生态更熟，写进程胶水更快，但打包体积和内存成本更高。",
                    "",
                    "### 3. 什么时候反而选 Electron",
                    "- 强依赖 Chromium 独有行为、或需要复杂 Node 原生模块时，Electron 的确定性更值钱。",
                    "",
                    "> 建议：用 Tauri 2 起项目，把 ACP 连接层放在 Rust，前端专注界面。把 WebView 兼容性纳入常规回归即可。",
                ].join("\n"),
                created_at: ago(3 * 3_600_000 + 11 * 60_000),
                steps: Some(vec![ToolStep {
                    tool_call_id: "seed_conv_1_tool".into(),
                    title: "检索桌面框架对比笔记".into(),
                    kind: Some("search".into()),
                    status: "completed".into(),
                    locations: None,
                    raw_input: None,
                    raw_output: Some(json!("对比了体积、内存、进程管理与 WebView 兼容性")),
                    content: None,
                }]),
                status: Some("done".into()),
                stop_reason: Some("end_turn".into()),
                duration_ms: Some(8_400),
                usage: Some(json!({"inputTokens": 3240, "outputTokens": 510, "totalTokens": 3750})),
                agent_name: Some("OpenCode".into()),
                agent_id: Some("profile_opencode".into()),
                model_name: None,
                ..Default::default()
            },
        ],
        meta: Some(seed_meta_owned()),
        created_at: ago(3 * 3_600_000 + 12 * 60_000),
        updated_at: ago(3 * 3_600_000 + 11 * 60_000),
    };

    let conv_weekly = Conversation {
        id: "conv_weekly".into(),
        title: "把这段周报改写得更简洁".into(),
        model_id: "profile_opencode".into(),
        cwd: None,
        messages: vec![
            ChatMessage {
                id: "msg_conv_2_user".into(),
                role: "user".into(),
                content: "帮我把这段周报改写得更简洁、更有重点：本周我主要负责了首页改版，和设计同学对齐了三轮方案，最后完成了开发并上线，另外还顺手修了两个线上小问题。".into(),
                created_at: ago(86_400_000 + 2 * 3_600_000),
                ..Default::default()
            },
            ChatMessage {
                id: "msg_conv_2_assistant".into(),
                role: "assistant".into(),
                content: [
                    "**改写版**",
                    "",
                    "> 本周完成首页改版：与设计对齐 3 轮方案后完成开发并上线；同时修复 2 个线上问题。",
                    "",
                    "如果周报需要体现影响而非动作，可以用这一版：",
                    "",
                    "> 主导首页改版上线（3 轮方案对齐），并清理 2 个线上问题，页面体验与稳定性同步提升。",
                ].join("\n"),
                created_at: ago(86_400_000 + 2 * 3_600_000 - 60_000),
                status: Some("done".into()),
                stop_reason: Some("end_turn".into()),
                duration_ms: Some(4_200),
                usage: Some(json!({"inputTokens": 1180, "outputTokens": 210, "totalTokens": 1390})),
                agent_name: Some("OpenCode".into()),
                agent_id: Some("profile_opencode".into()),
                model_name: None,
                ..Default::default()
            },
        ],
        meta: Some(seed_meta_owned()),
        created_at: ago(86_400_000 + 2 * 3_600_000),
        updated_at: ago(86_400_000 + 2 * 3_600_000 - 60_000),
    };

    let mut bot_chats = HashMap::new();
    bot_chats.insert(
        atlas_id.clone(),
        BotChatThread {
            updated_at: ago(3_600_000 + 20 * 60_000),
            meta: Some(seed_meta_owned()),
            messages: vec![
                ChatMessage {
                    id: "msg_bot_atlas_1".into(),
                    role: "user".into(),
                    content: "结合项目里的访谈记录，现在最值得验证的假设是什么？".into(),
                    created_at: ago(3_600_000 + 22 * 60_000),
                    ..Default::default()
                },
                ChatMessage {
                    id: "msg_bot_atlas_2".into(),
                    role: "assistant".into(),
                    content: [
                        "最值得先验证的是这个假设：",
                        "",
                        "> **如果 AI 给出的每条结论都能一键回到原始访谈或笔记，用户会愿意把真实项目资料放进本地工作区。**",
                        "",
                        "它同时击中了访谈里最强的两个信号：**对资料锁定的顾虑（7/9）** 与 **对无出处总结的不信任（6/9）**，而且可以直接用两周内的原型验证。",
                        "",
                        "建议下一步把它拆成一个可证伪的实验：给 5 位受访者一个带引用的结论卡片原型，观察他们是否会在下一次真实写作任务中主动打开它。",
                        "",
                        "已整理为 [访谈验证任务](nookmoor://task/task_atlas_interview)。",
                    ].join("\n"),
                    created_at: ago(3_600_000 + 20 * 60_000),
                    steps: Some(vec![ToolStep {
                        tool_call_id: "seed_bot_atlas_tool".into(),
                        title: "读取访谈摘要与机会清单".into(),
                        kind: Some("read".into()),
                        status: "completed".into(),
                        locations: Some(json!([{"path": "~/Nookmoor/atlas-research/research/interviews-2026-q4.md"}])),
                        raw_input: None,
                        raw_output: None,
                        content: None,
                    }]),
                    status: Some("done".into()),
                    stop_reason: Some("end_turn".into()),
                    duration_ms: Some(6_300),
                    usage: Some(json!({"inputTokens": 2480, "outputTokens": 360, "totalTokens": 2840})),
                    agent_name: Some("OpenCode".into()),
                    agent_id: Some("profile_opencode".into()),
                    model_name: None,
                    ..Default::default()
                },
            ],
        },
    );
    bot_chats.insert(
        forge_id.clone(),
        BotChatThread {
            messages: vec![],
            meta: None,
            updated_at: ago(24 * 86_400_000),
        },
    );
    bot_chats.insert(
        muse_id.clone(),
        BotChatThread {
            messages: vec![],
            meta: None,
            updated_at: ago(24 * 86_400_000),
        },
    );

    let mut tasks = vec![
        atlas_done_1,
        atlas_done_2,
        forge_hero,
        forge_error,
        muse_task,
    ];
    for task in &mut tasks {
        task.messages = synthesize_task_messages(task);
    }

    AppData {
        schema_version: 1,
        bots,
        tasks,
        conversations: vec![conv_tauri, conv_weekly],
        bot_chats,
        profiles: default_profiles(),
        settings: Settings {
            default_model_id: Some("profile_opencode".into()),
            notifications: true,
            auto_open_task_detail: false,
            profiles_revision: PROFILES_REVISION,
        },
        profile_quotas: HashMap::new(),
        meta: AppMeta::default(),
    }
}

pub fn seed_data(app: &AppHandle, data_dir: &Path) -> AppData {
    create_workspace_dir(data_dir);
    let home = data_dir_override()
        .map(|dir| dir.join("home"))
        .unwrap_or_else(|| home_dir(app));
    if let Err(error) = create_demo_projects(&home) {
        eprintln!("[nookmoor] failed to create demo projects: {error}");
    }

    let atlas_path = home
        .join("Nookmoor/atlas-research")
        .to_string_lossy()
        .to_string();
    let forge_path = home
        .join("Nookmoor/aurora-web")
        .to_string_lossy()
        .to_string();
    let muse_path = home
        .join("Nookmoor/muse-studio")
        .to_string_lossy()
        .to_string();

    let bots = vec![
        Bot {
            id: "bot_atlas".into(),
            name: "Atlas".into(),
            role: "产品与用户研究搭档".into(),
            avatar: "🧭".into(),
            accent: "lime".into(),
            project_path: atlas_path,
            protocol: [
                "你是 Atlas，团队里的产品研究搭档。你以当前项目目录作为长期记忆，所有判断都要回到项目里的资料与约束。",
                "",
                "面对任务时：",
                "1. 先快速浏览项目结构与 README / AGENTS.md，确认事实依据；",
                "2. 给出结构清晰、可落地的结论，优先使用小标题与要点；",
                "3. 遇到不确定的信息明确标注假设，不编造数据；",
                "4. 最终只交付结果摘要、关键依据和下一步建议，不粘贴大段执行日志。",
            ].join("\n"),
            model_id: "profile_opencode".into(),
            tags: Vec::new(),
            created_at: ago(28 * 86_400_000),
            updated_at: ago(2 * 3_600_000),
        },
        Bot {
            id: "bot_forge".into(),
            name: "Forge".into(),
            role: "前端工程与体验实现".into(),
            avatar: "🛠️".into(),
            accent: "sky".into(),
            project_path: forge_path,
            protocol: [
                "你是 Forge，负责 Aurora Web 的前端实现与体验打磨。项目目录就是你的记忆与工作区。",
                "",
                "执行任务时：",
                "1. 遵循项目里的 AGENTS.md 与现有代码风格，改动尽量小而完整；",
                "2. 涉及写入文件或运行命令时，直接推进并记录关键改动；",
                "3. 完成后用 3-5 条要点总结改动、验证方式与遗留风险，必要时列出关键文件路径。",
            ].join("\n"),
            model_id: "profile_opencode".into(),
            tags: Vec::new(),
            created_at: ago(24 * 86_400_000),
            updated_at: ago(3_600_000),
        },
        Bot {
            id: "bot_muse".into(),
            name: "Muse".into(),
            role: "内容策略与品牌表达".into(),
            avatar: "✍️".into(),
            accent: "coral".into(),
            project_path: muse_path,
            protocol: [
                "你是 Muse，负责内容策略与品牌表达。请先阅读项目里的品牌手册与历史文案，保持语气一致。",
                "",
                "交付时优先给出可以直接使用的成稿，并简短说明每一版背后的思路。避免空洞的形容词和套话。",
            ].join("\n"),
            model_id: "profile_opencode".into(),
            tags: Vec::new(),
            created_at: ago(19 * 86_400_000),
            updated_at: ago(5 * 3_600_000),
        },
    ];

    seed_data_inner(bots)
}

pub fn create_workspace_dir(data_dir: &Path) -> PathBuf {
    let workspace = data_dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    workspace
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str, name: &str, command: &str, args: &[&str]) -> AgentProfile {
        AgentProfile {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            command: command.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
            env: vec![],
            proxy: String::new(),
            accent: "sky".into(),
            enabled: true,
            max_concurrent: 5,
            is_demo: false,
            cached_meta: None,
            cached_meta_updated_at: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn data_with(profiles: Vec<AgentProfile>, default_model: Option<&str>) -> AppData {
        let now = now_iso();
        AppData {
            schema_version: 1,
            bots: vec![Bot {
                id: "bot_1".into(),
                name: "Bot".into(),
                role: "role".into(),
                avatar: "🧭".into(),
                accent: "lime".into(),
                project_path: "/tmp".into(),
                protocol: String::new(),
                model_id: "profile_demo".into(),
                tags: Vec::new(),
                created_at: now.clone(),
                updated_at: now.clone(),
            }],
            tasks: vec![Task {
                id: "task_1".into(),
                bot_id: "bot_1".into(),
                model_id: "profile_demo".into(),
                ..Default::default()
            }],
            conversations: vec![Conversation {
                id: "conv_1".into(),
                model_id: "profile_demo".into(),
                ..Default::default()
            }],
            bot_chats: HashMap::new(),
            profiles,
            settings: Settings {
                default_model_id: default_model.map(|s| s.to_string()),
                notifications: true,
                auto_open_task_detail: false,
                profiles_revision: PROFILES_REVISION,
            },
            profile_quotas: HashMap::new(),
            meta: AppMeta::default(),
        }
    }

    #[test]
    fn migration_removes_legacy_test_model_and_upgrades_adapters() {
        let mut legacy_demo = profile(
            "profile_demo",
            "Hive Demo Agent",
            "node",
            &["scripts/acp-demo-agent.mjs"],
        );
        legacy_demo.is_demo = true;
        let mut data = data_with(
            vec![
                legacy_demo,
                profile("profile_opencode", "OpenCode", "opencode", &["acp"]),
                profile(
                    "custom_codex",
                    "Codex",
                    "npx",
                    &["-y", "@zed-industries/codex-acp"],
                ),
            ],
            Some("profile_demo"),
        );

        assert!(migrate_legacy_data(&mut data));

        let ids: Vec<&str> = data.profiles.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["profile_opencode", "custom_codex"]);
        assert!(data.profiles.iter().all(|p| !p.is_demo));
        let codex = data
            .profiles
            .iter()
            .find(|p| p.id == "custom_codex")
            .unwrap();
        assert_eq!(codex.command, "codex-acp");
        assert!(codex.args.is_empty());
        // Default and dangling references move to the first usable real profile.
        assert_eq!(
            data.settings.default_model_id.as_deref(),
            Some("profile_opencode")
        );
        assert_eq!(data.bots[0].model_id, "profile_opencode");
        assert_eq!(data.tasks[0].model_id, "profile_opencode");
        assert_eq!(data.conversations[0].model_id, "profile_opencode");
    }

    #[test]
    fn migration_cleans_legacy_preview_meta_and_message_labels() {
        let mut data = data_with(
            vec![profile(
                "profile_opencode",
                "OpenCode",
                "opencode",
                &["acp"],
            )],
            Some("profile_opencode"),
        );
        let mut values = HashMap::new();
        values.insert("model".to_string(), json!("demo-2.5-pro"));
        data.tasks[0].meta = Some(SessionMeta {
            config_values: Some(values),
            agent_name: Some("Hive Demo Agent".into()),
            ..Default::default()
        });
        data.tasks[0].agent_name = Some("Hive Demo Agent".into());
        data.conversations[0].messages.push(ChatMessage {
            id: "m1".into(),
            role: "assistant".into(),
            content: "hi".into(),
            agent_name: Some("Hive Demo Agent".into()),
            agent_id: Some("profile_demo".into()),
            model_name: Some("Hive Demo 2.5".into()),
            ..Default::default()
        });
        data.bot_chats.insert(
            "bot_1".into(),
            BotChatThread {
                meta: Some(SessionMeta {
                    agent_name: Some("Hive Demo Agent".into()),
                    ..Default::default()
                }),
                messages: vec![ChatMessage {
                    id: "m2".into(),
                    role: "assistant".into(),
                    content: "hello".into(),
                    model_name: Some("Hive Demo 2.5 Pro".into()),
                    ..Default::default()
                }],
                updated_at: String::new(),
            },
        );

        assert!(migrate_legacy_data(&mut data));

        assert!(data.tasks[0].meta.is_none());
        assert!(data.tasks[0].agent_name.is_none());
        assert!(data.conversations[0].meta.is_none());
        let msg = &data.conversations[0].messages[0];
        assert!(msg.agent_name.is_none() && msg.agent_id.is_none() && msg.model_name.is_none());
        let thread = data.bot_chats.get("bot_1").unwrap();
        assert!(thread.meta.is_none());
        assert!(thread.messages[0].model_name.is_none());
    }

    #[test]
    fn migration_keeps_existing_user_default_when_still_valid() {
        let mut legacy_demo = profile(
            "profile_demo",
            "Hive Demo Agent",
            "node",
            &["acp-demo-agent.mjs"],
        );
        legacy_demo.is_demo = true;
        let mut data = data_with(
            vec![
                legacy_demo,
                profile("profile_opencode", "OpenCode", "opencode", &["acp"]),
                profile(
                    "custom_codex",
                    "Codex",
                    "npx",
                    &["-y", "@zed-industries/codex-acp"],
                ),
            ],
            Some("custom_codex"),
        );
        migrate_legacy_data(&mut data);
        assert_eq!(
            data.settings.default_model_id.as_deref(),
            Some("custom_codex")
        );
        // References to the removed test profile fall back to the user's real default.
        assert_eq!(data.bots[0].model_id, "custom_codex");
    }

    #[test]
    fn migration_converts_official_codex_npx_profile_and_keeps_proxy() {
        let mut codex = profile(
            "profile_codex_custom",
            "Codex",
            "npx",
            &["-y", "@agentclientprotocol/codex-acp"],
        );
        codex.proxy = "http://127.0.0.1:7890".into();
        codex.description =
            "通过官方 Codex ACP 适配器连接 OpenAI Codex（首次使用会由 npx 自动下载适配器）。"
                .into();
        let mut data = data_with(
            vec![
                profile("profile_opencode", "OpenCode", "opencode", &["acp"]),
                codex,
            ],
            Some("profile_codex_custom"),
        );
        assert!(migrate_legacy_data(&mut data));
        let migrated = data
            .profiles
            .iter()
            .find(|p| p.id == "profile_codex_custom")
            .unwrap();
        assert_eq!(migrated.command, "codex-acp");
        assert!(migrated.args.is_empty());
        assert_eq!(migrated.proxy, "http://127.0.0.1:7890");
        assert!(migrated.description.contains("内置 Codex ACP 适配器"));
        assert_eq!(
            data.settings.default_model_id.as_deref(),
            Some("profile_codex_custom")
        );
    }

    #[test]
    fn ensure_task_messages_rebuilds_legacy_task_history() {
        let mut data = data_with(
            vec![profile(
                "profile_opencode",
                "OpenCode",
                "opencode",
                &["acp"],
            )],
            Some("profile_opencode"),
        );
        data.tasks[0].prompt = "整理项目结构".into();
        data.tasks[0].status = "done".into();
        data.tasks[0].result = "已完成整理".into();
        assert!(data.tasks[0].messages.is_empty());
        assert!(ensure_task_messages(&mut data));
        let task = &data.tasks[0];
        assert_eq!(task.messages.len(), 2);
        assert_eq!(task.messages[0].role, "user");
        assert_eq!(task.messages[0].content, "整理项目结构");
        assert_eq!(task.messages[1].role, "assistant");
        assert_eq!(task.messages[1].status.as_deref(), Some("done"));
        assert_eq!(task.messages[1].content, "已完成整理");
        assert!(!ensure_task_messages(&mut data));
    }

    #[test]
    fn migration_adds_new_agent_profiles_once() {
        let mut data = data_with(
            vec![profile(
                "profile_opencode",
                "OpenCode",
                "opencode",
                &["acp"],
            )],
            Some("profile_opencode"),
        );
        data.settings.profiles_revision = 0;

        assert!(migrate_legacy_data(&mut data));
        assert!(data
            .profiles
            .iter()
            .any(|p| p.id == "profile_kimi" && p.command == "kimi"));
        assert!(data
            .profiles
            .iter()
            .any(|p| p.id == "profile_minimax" && p.command == "mcode"));
        assert!(data
            .profiles
            .iter()
            .any(|p| p.id == "profile_antigravity" && p.command == "agy"));
        assert_eq!(data.settings.profiles_revision, PROFILES_REVISION);
        let count = data.profiles.len();
        assert!(!migrate_legacy_data(&mut data));
        assert_eq!(data.profiles.len(), count);
    }

    #[test]
    fn migration_restores_real_profiles_when_only_test_model_exists() {
        let mut legacy_demo = profile(
            "profile_demo",
            "Hive Demo Agent",
            "node",
            &["scripts/acp-demo-agent.mjs"],
        );
        legacy_demo.is_demo = true;
        let mut data = data_with(vec![legacy_demo], Some("profile_demo"));
        migrate_legacy_data(&mut data);

        let ids: Vec<&str> = data.profiles.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "profile_opencode",
                "profile_codex",
                "profile_claude",
                "profile_gemini",
                "profile_kimi",
                "profile_minimax",
                "profile_antigravity"
            ]
        );
        assert!(data.profiles.iter().all(|p| !p.is_demo));
        assert_eq!(
            data.settings.default_model_id.as_deref(),
            Some("profile_opencode")
        );
        assert_eq!(data.bots[0].model_id, "profile_opencode");
        assert!(data
            .profiles
            .iter()
            .any(|p| p.command == "codex-acp" && p.args.is_empty()));
    }

    fn private_test_dir() -> tempfile::TempDir {
        let mut builder = tempfile::Builder::new();
        builder.prefix("nookmoor-store-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        builder
            .tempdir()
            .expect("create private store test directory")
    }

    #[test]
    fn codex_adapter_replaces_same_length_stale_cache() {
        let dir = private_test_dir();
        let path = ensure_codex_adapter(dir.path()).unwrap();
        let bundle = include_bytes!("../vendor/codex-acp/index.js");
        let mut stale = bundle.to_vec();
        stale[0] ^= 1;
        fs::write(&path, &stale).unwrap();
        assert_eq!(ensure_codex_adapter(dir.path()).unwrap(), path);
        assert!(fs::read(&path).unwrap() == bundle.as_slice());
    }

    #[cfg(unix)]
    #[test]
    fn codex_adapter_replaces_symlink_without_writing_to_its_target() {
        let dir = private_test_dir();
        let path = ensure_codex_adapter(dir.path()).unwrap();
        let target = dir.path().join("sentinel");
        fs::write(&target, b"unchanged").unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        ensure_codex_adapter(dir.path()).unwrap();
        assert!(!path.is_symlink());
        assert_eq!(fs::read(&target).unwrap(), b"unchanged");
    }

    #[test]
    fn saves_typed_tags_as_strings_and_skips_unchanged_reload_writes() {
        let dir = private_test_dir();
        let mut data = data_with(vec![], None);
        data.tasks.push(Task {
            id: "task_typed".into(),
            bot_id: "bot_1".into(),
            status: "done".into(),
            tags: vec![TaskTag {
                label: "score".into(),
                kind: TaskTagType::Number,
                value: json!(3.5),
            }],
            ..Default::default()
        });
        save_data(dir.path(), &data).unwrap();
        let raw = fs::read_to_string(dir.path().join(DATA_FILE)).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let saved = parsed["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|task| task["id"] == "task_typed")
            .expect("typed task saved");
        assert_eq!(saved["tags"][0]["value"], "3.5");
        // Reloading an up-to-date file must not rewrite it unnecessarily; the
        // modified timestamp stays untouched.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let app = crate::context::new_state(
            data.clone(),
            dir.path().to_path_buf(),
            dir.path().to_path_buf(),
            dir.path().join("adapter"),
            runtime.handle().clone(),
            None,
            tokio::sync::broadcast::channel(4).0,
        );
        let loaded = load_or_seed(&app, dir.path()).unwrap();
        let loaded_task = loaded
            .tasks
            .iter()
            .find(|task| task.id == "task_typed")
            .expect("typed task reloaded");
        assert_eq!(loaded_task.tags[0].value, json!(3.5));
        let before = fs::metadata(dir.path().join(DATA_FILE))
            .unwrap()
            .modified()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let again = load_or_seed(&app, dir.path()).unwrap();
        assert_eq!(
            again
                .tasks
                .iter()
                .find(|task| task.id == "task_typed")
                .expect("typed task reloaded")
                .tags[0]
                .value,
            json!(3.5)
        );
        let after = fs::metadata(dir.path().join(DATA_FILE))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(before, after);
    }

    #[cfg(unix)]
    #[test]
    fn saved_profiles_are_private_on_initial_write_and_replacement() {
        use std::os::unix::fs::PermissionsExt;
        let dir = private_test_dir();
        let data = data_with(vec![], None);
        for _ in 0..2 {
            save_data(dir.path(), &data).unwrap();
            let perms = fs::metadata(dir.path().join(DATA_FILE))
                .unwrap()
                .permissions();
            assert_eq!(perms.mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn adopts_legacy_hive_data_dir_without_overwriting() {
        let base = private_test_dir();
        let legacy = base.path().join(LEGACY_IDENTIFIER);
        let new_dir = base.path().join("dev.nookmoor.desktop");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join(LEGACY_DATA_FILE), "{\"legacy\":true}").unwrap();

        assert!(adopt_legacy_data_dir(&legacy, &new_dir).unwrap());
        assert_eq!(
            fs::read_to_string(new_dir.join(DATA_FILE)).unwrap(),
            "{\"legacy\":true}"
        );

        // Existing Nookmoor data is never overwritten on later launches.
        fs::write(new_dir.join(DATA_FILE), "{\"current\":true}").unwrap();
        assert!(!adopt_legacy_data_dir(&legacy, &new_dir).unwrap());
        assert_eq!(
            fs::read_to_string(new_dir.join(DATA_FILE)).unwrap(),
            "{\"current\":true}"
        );
    }
    #[test]
    fn default_data_dir_uses_desktop_identifier_and_env_override() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let old_override = std::env::var_os(DATA_DIR_ENV);
        std::env::remove_var(DATA_DIR_ENV);
        let default = default_data_dir().unwrap();
        assert_eq!(
            default.file_name(),
            Some(std::ffi::OsStr::new(crate::APP_IDENTIFIER))
        );
        assert_eq!(crate::APP_IDENTIFIER, "dev.nookmoor.desktop");
        assert!(default.ends_with(crate::APP_IDENTIFIER));

        let temp = tempfile::tempdir().unwrap();
        let custom = temp.path().join("custom-data");
        std::env::set_var(DATA_DIR_ENV, &custom);
        assert_eq!(default_data_dir().unwrap(), custom);
        match old_override {
            Some(value) => std::env::set_var(DATA_DIR_ENV, value),
            None => std::env::remove_var(DATA_DIR_ENV),
        }
    }

    #[test]
    fn legacy_adoption_preserves_same_installation_and_supports_hive() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let old_adopt = std::env::var_os(ADOPT_LEGACY_ENV);

        let base_dir = tempfile::tempdir().unwrap();
        let base = base_dir.path();
        let new_dir = base.join(crate::APP_IDENTIFIER);
        let current_legacy = base.join(LEGACY_CURRENT_IDENTIFIER);
        fs::create_dir_all(&current_legacy).unwrap();
        fs::write(current_legacy.join(DATA_FILE), "current-data").unwrap();
        fs::write(current_legacy.join("other-file.txt"), "leave-me").unwrap();
        let hive_legacy = base.join(LEGACY_IDENTIFIER);
        fs::create_dir_all(&hive_legacy).unwrap();
        fs::write(hive_legacy.join(LEGACY_DATA_FILE), "hive-data").unwrap();

        // Default: the existing installation stays in place, even with no explicit switch.
        std::env::remove_var(ADOPT_LEGACY_ENV);
        assert!(!adopt_legacy_data_if_enabled(&new_dir).unwrap());
        assert!(new_dir.join(DATA_FILE).is_file());
        assert!(!new_dir.join(LEGACY_DATA_FILE).exists());

        // The same identifier is already the current installation: opting in cannot copy
        // over it, delete its sibling files, or replace it with the older Hive snapshot.
        std::env::set_var(ADOPT_LEGACY_ENV, "1");
        assert!(!adopt_legacy_data_if_enabled(&new_dir).unwrap());
        assert_eq!(
            fs::read_to_string(new_dir.join(DATA_FILE)).unwrap(),
            "current-data"
        );
        assert!(!new_dir.join(LEGACY_DATA_FILE).exists());
        assert!(new_dir.join("other-file.txt").is_file());
        assert!(!adopt_legacy_data_if_enabled(&new_dir).unwrap());
        assert_eq!(
            fs::read_to_string(new_dir.join(DATA_FILE)).unwrap(),
            "current-data"
        );

        // Fall back to dev.hive.desktop/hive-data.json when current Nookmoor has no data.
        let hive_only_dir = tempfile::tempdir().unwrap();
        let hive_base = hive_only_dir.path();
        let hive_only_legacy = hive_base.join(LEGACY_IDENTIFIER);
        fs::create_dir_all(&hive_only_legacy).unwrap();
        fs::write(hive_only_legacy.join(LEGACY_DATA_FILE), "hive-only").unwrap();
        let hive_new = hive_base.join(crate::APP_IDENTIFIER);
        assert!(adopt_legacy_data_if_enabled(&hive_new).unwrap());
        assert_eq!(
            fs::read_to_string(hive_new.join(DATA_FILE)).unwrap(),
            "hive-only"
        );
        assert!(!hive_new.join(LEGACY_DATA_FILE).exists());

        // Existing target data files, nookmoor-data.json or hive-data.json, are never overwritten.
        let existing_dir = tempfile::tempdir().unwrap();
        let existing_base = existing_dir.path();
        let existing_legacy = existing_base.join(LEGACY_CURRENT_IDENTIFIER);
        fs::create_dir_all(&existing_legacy).unwrap();
        fs::write(existing_legacy.join(DATA_FILE), "legacy").unwrap();
        for existing_name in [DATA_FILE, LEGACY_DATA_FILE] {
            let target_dir = existing_base.join(format!("target-{existing_name}"));
            fs::create_dir_all(&target_dir).unwrap();
            fs::write(target_dir.join(existing_name), "keep-me").unwrap();
            assert!(!adopt_legacy_data_if_enabled(&target_dir).unwrap());
            assert_eq!(
                fs::read_to_string(target_dir.join(existing_name)).unwrap(),
                "keep-me"
            );
            if existing_name == LEGACY_DATA_FILE {
                assert!(!target_dir.join(DATA_FILE).exists());
            }
        }

        match old_adopt {
            Some(value) => std::env::set_var(ADOPT_LEGACY_ENV, value),
            None => std::env::remove_var(ADOPT_LEGACY_ENV),
        }
    }
}
