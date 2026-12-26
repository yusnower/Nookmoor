use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

fn default_true() -> bool {
    true
}

fn default_accent() -> String {
    "lime".to_string()
}

fn default_max_concurrent() -> u32 {
    5
}

pub fn clamp_max_concurrent(value: u32) -> u32 {
    if value == 0 {
        default_max_concurrent()
    } else {
        value.clamp(1, 64)
    }
}

fn default_schema_version() -> u32 {
    1
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EnvVar {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub value: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentProfile {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: Vec<EnvVar>,
    #[serde(default)]
    pub proxy: String,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Maximum number of turns this ACP agent may run at the same time across all targets.
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_demo: bool,
    /// Last session options/models observed for this agent, used to populate the model picker before a new chat starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_meta: Option<SessionMeta>,
    /// ISO timestamp of the last successful model/weight catalog refresh (models/weights refresh daily).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_meta_updated_at: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

impl Default for AgentProfile {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            description: String::new(),
            command: String::new(),
            args: Vec::new(),
            env: Vec::new(),
            proxy: String::new(),
            accent: default_accent(),
            enabled: true,
            max_concurrent: default_max_concurrent(),
            is_demo: false,
            cached_meta: None,
            cached_meta_updated_at: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Bot {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default = "default_accent")]
    pub avatar: String,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default)]
    pub project_path: String,
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolStep {
    pub tool_call_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default = "default_tool_status")]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locations: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_input: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_output: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Value>,
}

fn default_tool_status() -> String {
    "pending".to_string()
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlanEntry {
    #[serde(default)]
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
    #[serde(default = "default_plan_status")]
    pub status: String,
}

fn default_plan_status() -> String {
    "pending".to_string()
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequestInfo {
    pub request_id: String,
    #[serde(default)]
    pub tool_call: Value,
    #[serde(default)]
    pub options: Value,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRecord {
    pub request_id: String,
    #[serde(default)]
    pub tool_call: Value,
    #[serde(default)]
    pub options: Value,
    #[serde(default)]
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<Value>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Persisted identity of the native ACP session backing a target (task, bot chat or conversation).
/// The profile and working directory are part of the identity: a session id must never be sent to
/// another agent or project directory.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionBinding {
    pub session_id: String,
    pub profile_id: String,
    pub cwd: String,
    /// Effective model id applied to this native session; a different selected model starts a
    /// fresh session with bounded local history instead of mutating/restoring the old one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    /// Local user message ids that were actually sent to this ACP session. Used to verify replayed
    /// history on load without treating the current/pending/unsent message as part of the check.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub synced_user_ids: Vec<String>,
    /// True for bindings inferred from legacy data (task.sessionId without full identity metadata):
    /// these are untrusted and must be verified against replayed history before restoring.
    #[serde(default, skip_serializing_if = "is_false")]
    pub legacy: bool,
    /// Fixed legacy history user ids chosen before the first restore attempt. Persisting them keeps
    /// a later failed/unsent local user message out of subsequent verification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_verify_ids: Option<Vec<String>>,
    /// True once a prompt containing the Bot context frame was successfully delivered to this session.
    #[serde(default)]
    pub frame_delivered: bool,
    /// True when the first prompt of this new session injected bounded local history as background.
    #[serde(default, skip_serializing_if = "is_false")]
    pub history_injected: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_options: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modes: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_values: Option<HashMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_capabilities: Option<Value>,
    /// Which AgentProfile produced this session meta. Used to reset stale config when switching agents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    /// Native ACP session identity for restoring the same conversation after a process loss/restart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding: Option<SessionBinding>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChildAgent {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(default = "default_child_status")]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default)]
    pub logs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

fn default_child_status() -> String {
    "running".to_string()
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub role: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<Attachment>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<ToolStep>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Vec<PlanEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_history: Option<Vec<PermissionRecord>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagents: Option<Vec<ChildAgent>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_name: Option<String>,
    /// The user message this assistant turn answers (Bot chat reply threading).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub local_continue: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<SessionMeta>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BotChatThread {
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<SessionMeta>,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum TaskTagType {
    #[default]
    Text,
    Number,
    Rating,
    Boolean,
}

impl TaskTagType {
    fn is_text(&self) -> bool {
        *self == Self::Text
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct TaskTag {
    pub label: String,
    #[serde(default, rename = "type", skip_serializing_if = "TaskTagType::is_text")]
    pub kind: TaskTagType,
    pub value: Value,
}

impl TaskTag {
    pub fn text(label: &str, value: &str) -> Self {
        Self {
            label: label.into(),
            kind: TaskTagType::Text,
            value: value.into(),
        }
    }

    /// The command boundary accepts only native JSON values of the declared type.
    pub fn normalize_value(&mut self) -> Result<(), String> {
        let valid = match self.kind {
            TaskTagType::Text => self.value.is_string(),
            TaskTagType::Boolean => self.value.is_boolean(),
            TaskTagType::Number | TaskTagType::Rating => {
                if let Some(n) = self.value.as_f64().filter(|n| n.is_finite()) {
                    // Make 1 and 1.0 (also -0 and 0) the same filter key, as in JavaScript.
                    if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0 {
                        self.value = Value::from(n as i64);
                    }
                    self.kind == TaskTagType::Number
                        || (n.fract() == 0.0 && (0.0..=5.0).contains(&n))
                } else {
                    false
                }
            }
        };
        if valid {
            Ok(())
        } else {
            Err("标签值与类型不符".into())
        }
    }
}

/// Reading a snapshot is tolerant of individual malformed tags. A bad tag must
/// never make load_or_seed replace the entire user's workspace with seed data.
fn load_task_tags<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<TaskTag>, D::Error> {
    let Value::Array(rows) = Value::deserialize(deserializer)? else {
        return Ok(Vec::new());
    };
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let mut tag: TaskTag = serde_json::from_value(row).ok()?;
            // On disk all values stay strings so older Nookmoor versions can still open the file.
            if tag.kind != TaskTagType::Text {
                if let Some(raw) = tag.value.as_str() {
                    tag.value = serde_json::from_str(raw).ok()?;
                }
            }
            tag.normalize_value().ok()?;
            Some(tag)
        })
        .collect())
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub bot_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default, deserialize_with = "load_task_tags")]
    pub tags: Vec<TaskTag>,
    /// Full conversation history for this task. A task card is just a conversation shown as a card.
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub model_id: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    #[serde(default)]
    pub result: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Value>,
    #[serde(default)]
    pub steps: Vec<ToolStep>,
    #[serde(default)]
    pub plan: Vec<PlanEntry>,
    /// Child ACP sessions spawned during the latest run; cleared when a new turn starts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subagents: Vec<ChildAgent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_permission: Option<PermissionRequestInfo>,
    #[serde(default)]
    pub permission_history: Vec<PermissionRecord>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<SessionMeta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    /// Local user message that failed during an explicit restore/identity pre-send error and was
    /// never delivered to the ACP session; retry_task must resend this message instead of the original prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undelivered_user_message_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model_id: Option<String>,
    #[serde(default = "default_true")]
    pub notifications: bool,
    #[serde(default)]
    pub auto_open_task_detail: bool,
    /// Revision of one-time additions to the default agent profile list.
    #[serde(default)]
    pub profiles_revision: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            default_model_id: None,
            notifications: true,
            auto_open_task_detail: false,
            profiles_revision: 0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppMeta {
    pub data_dir: String,
    pub runtime: String,
    pub version: String,
    pub desktop: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuotaMeter {
    #[serde(default)]
    pub meter_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuotaPool {
    #[serde(default)]
    pub pool_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default)]
    pub meters: Vec<QuotaMeter>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileQuota {
    #[serde(default)]
    pub pools: Vec<QuotaPool>,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct QuotaStatusResponse {
    #[serde(default)]
    pub pools: Vec<QuotaPool>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppData {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub bots: Vec<Bot>,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub conversations: Vec<Conversation>,
    #[serde(default)]
    pub bot_chats: HashMap<String, BotChatThread>,
    #[serde(default)]
    pub profiles: Vec<AgentProfile>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub profile_quotas: HashMap<String, ProfileQuota>,
    #[serde(default)]
    pub meta: AppMeta,
}

/// Copy-on-write shared application data. Snapshots handed to the UI share
/// the same allocation as the core state until the next mutation, avoiding a
/// full duplicate of message history in memory.
#[derive(Clone, Debug, Default)]
pub struct SharedData(Arc<AppData>);

impl SharedData {
    pub fn new(data: AppData) -> Self {
        Self(Arc::new(data))
    }

    pub fn from_arc(data: Arc<AppData>) -> Self {
        Self(data)
    }

    pub fn arc(&self) -> Arc<AppData> {
        Arc::clone(&self.0)
    }

    pub fn into_arc(self) -> Arc<AppData> {
        self.0
    }

    pub fn to_app_data(&self) -> AppData {
        (*self.0).clone()
    }
}

impl Deref for SharedData {
    type Target = AppData;

    fn deref(&self) -> &AppData {
        &self.0
    }
}

impl DerefMut for SharedData {
    fn deref_mut(&mut self) -> &mut AppData {
        Arc::make_mut(&mut self.0)
    }
}

impl From<AppData> for SharedData {
    fn from(data: AppData) -> Self {
        Self::new(data)
    }
}

impl AsRef<AppData> for SharedData {
    fn as_ref(&self) -> &AppData {
        &self.0
    }
}

impl Serialize for SharedData {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.as_ref().serialize(serializer)
    }
}

impl PartialEq for SharedData {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl PartialEq<AppData> for SharedData {
    fn eq(&self, other: &AppData) -> bool {
        self.0.as_ref() == other
    }
}

impl PartialEq<SharedData> for AppData {
    fn eq(&self, other: &SharedData) -> bool {
        self == other.0.as_ref()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AcpTarget {
    pub kind: String,
    pub id: String,
}

impl AcpTarget {
    pub fn key(&self) -> String {
        format!("{}:{}", self.kind, self.id)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub path: String,
    pub name: String,
    pub exists: bool,
    pub is_dir: bool,
    pub is_git: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_branch: Option<String>,
    pub has_agents_md: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents_md_excerpt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readme_excerpt: Option<String>,
    pub file_count: usize,
    pub top_entries: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentTestResult {
    pub ok: bool,
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_info: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_methods: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_tail: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationPatch {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CreatedConversation {
    pub data: AppData,
    pub id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_data_clones_share_until_a_mutation_copies() {
        let mut data = SharedData::new(AppData::default());
        let snapshot = data.clone();
        assert!(Arc::ptr_eq(&data.arc(), &snapshot.arc()));

        data.schema_version = 2;
        assert_eq!(snapshot.schema_version, 0);
        assert_eq!(data.schema_version, 2);
        assert!(!Arc::ptr_eq(&data.arc(), &snapshot.arc()));
    }
}
