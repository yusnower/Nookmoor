//! Streaming draft merge rules ported 1:1 from the legacy `src/lib/streamStore.ts`.
//!
//! The important invariants:
//! - A local `prime` and the first matching `turn_started` share one turn token.
//! - `turn_finished` returns the exact token of the draft it finished; async
//!   cleanup carries that token so a newer turn is never cleared.
//! - A missing/empty draft never gets recreated by `turn_finished` or late deltas.
//! - `task_updated` / `task_title_updated` / `task_tags_updated` never mutate drafts.
//! - Closed target and finished turn records are bounded (64 entries each).

use std::collections::{HashMap, VecDeque};

use chrono::{SecondsFormat, TimeZone, Utc};
use nookmoor_core::models::{
    AcpTarget, ChildAgent, PermissionRequestInfo, PlanEntry, SessionMeta, ToolStep,
};
use serde_json::Value;

pub const MAX_CLOSED_TARGETS: usize = 64;
pub const MAX_FINISHED_IDS: usize = 64;

/// The small live-state projection of a draft: enough for badges, status and
/// actions without cloning the streamed text, steps or subagents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DraftLive {
    pub running: bool,
    pub cancelling: bool,
    pub has_message: bool,
    pub has_permission: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PermissionDecision {
    pub request_id: String,
    pub option_id: Option<String>,
    pub option_name: Option<String>,
    pub cancelled: bool,
    pub decided_at: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StreamDraft {
    pub key: String,
    pub target: AcpTarget,
    pub running: bool,
    pub cancelling: bool,
    /// Local identity preserved from prime through the first turn_started of the same turn.
    pub turn_token: String,
    pub message_id: Option<String>,
    /// Set when turn_finished matched this draft, before the snapshot refresh clears it.
    pub finished: bool,
    pub started_at: u64,
    pub assistant_text: String,
    pub reasoning: String,
    pub steps: Vec<ToolStep>,
    pub plan: Vec<PlanEntry>,
    pub phase: Option<String>,
    pub subagents: Vec<ChildAgent>,
    pub permission: Option<PermissionRequestInfo>,
    pub decisions: Vec<PermissionDecision>,
    pub meta: Option<SessionMeta>,
    pub agent_name: Option<String>,
    pub local_continue: bool,
    pub error: Option<String>,
    pub last_activity_at: u64,
    pub touched: bool,
}

impl StreamDraft {
    pub fn live(&self) -> DraftLive {
        DraftLive {
            running: self.running,
            cancelling: self.cancelling,
            has_message: self.message_id.is_some(),
            has_permission: self.permission.is_some(),
        }
    }

    pub fn turn_token(&self) -> String {
        self.turn_token.clone()
    }

    pub fn meta(&self) -> Option<SessionMeta> {
        self.meta.clone()
    }
}

/// Bounded lifecycle records shared by all drafts.
#[derive(Clone, Debug, Default)]
pub struct StreamState {
    drafts: HashMap<String, StreamDraft>,
    closed_targets: VecDeque<String>,
    finished_turn_ids: VecDeque<String>,
    turn_token_seq: u64,
}

pub fn stream_key(target: &AcpTarget) -> String {
    format!("{}:{}", target.kind, target.id)
}

fn now_ms() -> u64 {
    Utc::now().timestamp_millis().max(0) as u64
}

fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn parse_iso_ms(value: &str) -> Option<u64> {
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .and_then(|date| date.timestamp_millis().try_into().ok())
}

fn finished_turn_key(key: &str, message_id: &str) -> String {
    format!("{key}\u{0}{message_id}")
}

impl StreamState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn drafts(&self) -> &HashMap<String, StreamDraft> {
        &self.drafts
    }

    pub fn draft(&self, target: &AcpTarget) -> Option<&StreamDraft> {
        self.drafts.get(&stream_key(target))
    }

    pub fn draft_for_key(&self, key: &str) -> Option<&StreamDraft> {
        self.drafts.get(key)
    }

    pub fn closed_target_count(&self) -> usize {
        self.closed_targets.len()
    }

    pub fn finished_turn_count(&self) -> usize {
        self.finished_turn_ids.len()
    }

    fn new_turn_token(&mut self) -> String {
        self.turn_token_seq += 1;
        format!("turn-{:x}-{}", now_ms(), self.turn_token_seq)
    }

    fn is_closed(&self, key: &str) -> bool {
        self.closed_targets.iter().any(|item| item == key)
    }

    fn is_finished_turn(&self, key: &str, message_id: &str) -> bool {
        let entry = finished_turn_key(key, message_id);
        self.finished_turn_ids.iter().any(|item| item == &entry)
    }

    fn record_finished_turn(&mut self, key: &str, message_id: Option<&str>) {
        let Some(message_id) = message_id.filter(|value| !value.is_empty()) else {
            return;
        };
        let entry = finished_turn_key(key, message_id);
        if self.finished_turn_ids.iter().any(|item| item == &entry) {
            return;
        }
        self.finished_turn_ids.push_back(entry);
        while self.finished_turn_ids.len() > MAX_FINISHED_IDS {
            self.finished_turn_ids.pop_front();
        }
    }

    fn open_turn(&mut self, key: &str) {
        self.closed_targets.retain(|item| item != key);
    }

    fn close_turn(&mut self, key: &str, message_id: Option<&str>) {
        self.closed_targets.retain(|item| item != key);
        self.closed_targets.push_back(key.to_string());
        while self.closed_targets.len() > MAX_CLOSED_TARGETS {
            self.closed_targets.pop_front();
        }
        self.record_finished_turn(key, message_id);
    }

    fn empty_draft(&mut self, key: &str, target: AcpTarget) -> StreamDraft {
        let now = now_ms();
        let token = self.new_turn_token();
        StreamDraft {
            key: key.to_string(),
            target,
            running: true,
            cancelling: false,
            turn_token: token,
            message_id: None,
            finished: false,
            started_at: now,
            assistant_text: String::new(),
            reasoning: String::new(),
            steps: Vec::new(),
            plan: Vec::new(),
            phase: None,
            subagents: Vec::new(),
            permission: None,
            decisions: Vec::new(),
            meta: None,
            agent_name: None,
            local_continue: false,
            error: None,
            last_activity_at: now,
            touched: false,
        }
    }

    /// Apply one ACP event and return the exact turn token finished by `turn_finished`.
    pub fn apply_event(&mut self, event: &Value) -> Option<String> {
        let target_value = event.get("target")?;
        let target: AcpTarget = serde_json::from_value(target_value.clone()).ok()?;
        let event_type = event
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let key = stream_key(&target);

        // Once a turn has finished, untagged late notifications must not resurrect
        // a running draft or mutate the finished one.
        if self.is_closed(&key) && event_type != "turn_started" && event_type != "turn_finished" {
            return None;
        }

        let now = now_ms();
        match event_type {
            "turn_started" => {
                let message_id = event
                    .get("messageId")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if let Some(message_id) = message_id.as_deref() {
                    if self.is_finished_turn(&key, message_id) {
                        return None;
                    }
                }
                self.open_turn(&key);
                let existing = self.drafts.get(&key).cloned();
                // A locally primed/queued draft and the first turn_started belong to
                // the same turn. A finished draft is never reused.
                let primed = existing
                    .as_ref()
                    .map(|draft| draft.running && draft.message_id.is_none() && !draft.finished)
                    .unwrap_or(false);
                let cancelling = if primed {
                    existing
                        .as_ref()
                        .map(|draft| draft.cancelling)
                        .unwrap_or(false)
                } else {
                    false
                };
                let turn_token = if primed {
                    existing
                        .as_ref()
                        .map(|draft| draft.turn_token.clone())
                        .unwrap_or_else(|| self.new_turn_token())
                } else {
                    self.new_turn_token()
                };
                let started_at = event
                    .get("startedAt")
                    .and_then(Value::as_str)
                    .and_then(parse_iso_ms)
                    .unwrap_or(now);
                let agent_name = event
                    .get("agentName")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| existing.as_ref().and_then(|draft| draft.agent_name.clone()));
                let meta = existing.as_ref().and_then(|draft| draft.meta.clone());
                let local_continue = event
                    .get("localContinue")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let draft = StreamDraft {
                    key: key.clone(),
                    target,
                    running: true,
                    cancelling,
                    turn_token,
                    message_id,
                    finished: false,
                    started_at,
                    assistant_text: String::new(),
                    reasoning: String::new(),
                    steps: Vec::new(),
                    plan: Vec::new(),
                    phase: None,
                    subagents: Vec::new(),
                    permission: None,
                    decisions: Vec::new(),
                    meta,
                    agent_name,
                    local_continue,
                    error: None,
                    last_activity_at: now,
                    touched: false,
                };
                self.drafts.insert(key, draft);
                None
            }
            "session_ready" | "config_update" => {
                let existing = self.drafts.get(&key).cloned()?;
                let patch = event.get("meta").cloned().unwrap_or(Value::Null);
                let meta = merge_meta(existing.meta.as_ref(), &patch);
                let agent_name = patch
                    .get("agentName")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| existing.agent_name.clone());
                let mut draft = existing;
                draft.meta = Some(meta);
                draft.agent_name = agent_name;
                draft.last_activity_at = now;
                draft.touched = true;
                self.drafts.insert(key, draft);
                None
            }
            "message_delta" => {
                let mut draft = self
                    .drafts
                    .remove(&key)
                    .unwrap_or_else(|| self.empty_draft(&key, target));
                let text = event
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                draft.assistant_text.push_str(text);
                draft.phase = None;
                draft.last_activity_at = now;
                draft.touched = true;
                self.drafts.insert(key, draft);
                None
            }
            "thought_delta" => {
                let mut draft = self
                    .drafts
                    .remove(&key)
                    .unwrap_or_else(|| self.empty_draft(&key, target));
                let text = event
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                draft.reasoning.push_str(text);
                draft.phase = None;
                draft.last_activity_at = now;
                draft.touched = true;
                self.drafts.insert(key, draft);
                None
            }
            "tool_call" => {
                let mut draft = self
                    .drafts
                    .remove(&key)
                    .unwrap_or_else(|| self.empty_draft(&key, target));
                if let Some(tool_call) = event.get("toolCall") {
                    draft.steps = merge_step_value(&draft.steps, tool_call);
                }
                draft.phase = None;
                draft.last_activity_at = now;
                draft.touched = true;
                self.drafts.insert(key, draft);
                None
            }
            "plan" => {
                let mut draft = self
                    .drafts
                    .remove(&key)
                    .unwrap_or_else(|| self.empty_draft(&key, target));
                let entries = event.get("entries").cloned().unwrap_or(Value::Null);
                draft.plan = serde_json::from_value(entries).unwrap_or_default();
                draft.phase = None;
                draft.last_activity_at = now;
                draft.touched = true;
                self.drafts.insert(key, draft);
                None
            }
            "task_phase" => {
                if target.kind != "task" {
                    return None;
                }
                let mut draft = self.drafts.get(&key).cloned()?;
                if !draft.running || draft.finished {
                    return None;
                }
                draft.phase = event
                    .get("phase")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                draft.last_activity_at = now;
                draft.touched = true;
                self.drafts.insert(key, draft);
                None
            }
            "subagents" => {
                let mut draft = self
                    .drafts
                    .remove(&key)
                    .unwrap_or_else(|| self.empty_draft(&key, target));
                let subagents = event.get("subagents").cloned().unwrap_or(Value::Null);
                draft.subagents = serde_json::from_value(subagents).unwrap_or_default();
                draft.last_activity_at = now;
                self.drafts.insert(key, draft);
                None
            }
            "permission_request" => {
                let mut draft = self
                    .drafts
                    .remove(&key)
                    .unwrap_or_else(|| self.empty_draft(&key, target));
                let request = event.get("request").cloned().unwrap_or(Value::Null);
                draft.permission = serde_json::from_value(request).ok();
                draft.last_activity_at = now;
                draft.touched = true;
                self.drafts.insert(key, draft);
                None
            }
            "permission_resolved" => {
                let mut draft = self
                    .drafts
                    .remove(&key)
                    .unwrap_or_else(|| self.empty_draft(&key, target));
                let request_id = event
                    .get("requestId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let decision = PermissionDecision {
                    request_id: request_id.clone(),
                    option_id: event
                        .get("optionId")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    option_name: event
                        .get("optionName")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    cancelled: event
                        .get("cancelled")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    decided_at: now_iso(),
                };
                draft.decisions.retain(|item| item.request_id != request_id);
                draft.decisions.push(decision);
                if draft
                    .permission
                    .as_ref()
                    .map(|permission| permission.request_id == request_id)
                    .unwrap_or(false)
                {
                    draft.permission = None;
                }
                draft.last_activity_at = now;
                draft.touched = true;
                self.drafts.insert(key, draft);
                None
            }
            "turn_finished" => {
                let message_id = event
                    .get("messageId")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string);
                if let Some(message_id) = message_id.as_deref() {
                    if self.is_finished_turn(&key, message_id) {
                        return None;
                    }
                }
                let Some(existing) = self.drafts.get(&key).cloned() else {
                    self.close_turn(&key, message_id.as_deref());
                    return None;
                };
                if message_id.is_none() && existing.message_id.is_some() {
                    // A late queued-cancel completion (messageId=null) must never
                    // finish a real turn that already owns a message id.
                    return None;
                }
                if let (Some(incoming), Some(current)) =
                    (message_id.as_deref(), existing.message_id.as_deref())
                {
                    if incoming != current {
                        // A late completion for an older turn must not close or mark
                        // the newer draft finished.
                        self.record_finished_turn(&key, Some(incoming));
                        return None;
                    }
                }
                if existing.finished {
                    return None;
                }
                self.close_turn(&key, message_id.as_deref());
                let finished_token = existing.turn_token.clone();
                let mut draft = existing;
                draft.finished = true;
                // Keep `running` true until the persisted snapshot has been refetched.
                draft.error = event
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                draft.cancelling = false;
                draft.last_activity_at = now;
                self.drafts.insert(key, draft);
                Some(finished_token)
            }
            "task_title_updated" | "task_tags_updated" | "task_updated" => None,
            _ => None,
        }
    }

    /// Mark a draft as running locally before the backend's first event lands.
    pub fn prime_draft(
        &mut self,
        target: AcpTarget,
        message_id: Option<String>,
        agent_name: Option<String>,
        local_continue: bool,
    ) {
        let key = stream_key(&target);
        self.open_turn(&key);
        let mut draft = self.empty_draft(&key, target);
        draft.message_id = message_id;
        draft.agent_name = agent_name;
        draft.local_continue = local_continue;
        self.drafts.insert(key, draft);
    }

    /// Prime only when no live draft already exists for the target.
    pub fn prime_draft_if_idle(
        &mut self,
        target: AcpTarget,
        message_id: Option<String>,
        agent_name: Option<String>,
        local_continue: bool,
    ) {
        let key = stream_key(&target);
        if self.drafts.contains_key(&key) {
            return;
        }
        self.prime_draft(target, message_id, agent_name, local_continue);
    }

    pub fn mark_draft_cancelling(&mut self, target: &AcpTarget) {
        let key = stream_key(target);
        if let Some(draft) = self.drafts.get_mut(&key) {
            draft.cancelling = true;
        }
    }

    pub fn clear_draft_cancelling(&mut self, target: &AcpTarget, turn_token: Option<&str>) {
        let key = stream_key(target);
        let Some(draft) = self.drafts.get_mut(&key) else {
            return;
        };
        if !draft.cancelling {
            return;
        }
        if let Some(token) = turn_token {
            if draft.turn_token != token {
                return;
            }
        }
        draft.cancelling = false;
    }

    pub fn set_draft_permission(
        &mut self,
        target: &AcpTarget,
        permission: Option<PermissionRequestInfo>,
    ) {
        let key = stream_key(target);
        if let Some(draft) = self.drafts.get_mut(&key) {
            draft.permission = permission;
        }
    }

    /// Async post-turn cleanup clears only the exact draft that finished.
    pub fn clear_draft(
        &mut self,
        target: &AcpTarget,
        message_id: Option<&str>,
        turn_token: Option<&str>,
    ) {
        let key = stream_key(target);
        let Some(draft) = self.drafts.get(&key) else {
            return;
        };
        if let Some(token) = turn_token {
            if draft.turn_token != token {
                return;
            }
        } else if let Some(message_id) = message_id {
            if let Some(current) = draft.message_id.as_deref() {
                if current != message_id {
                    return;
                }
            } else if !draft.finished {
                return;
            }
        }
        self.drafts.remove(&key);
    }

    pub fn clear_all(&mut self) {
        self.closed_targets.clear();
        self.finished_turn_ids.clear();
        self.drafts.clear();
    }
}

/// Merge a partial `tool_call_update` payload without erasing known fields.
pub fn merge_step(steps: &[ToolStep], incoming: &ToolStep) -> Vec<ToolStep> {
    let mut next = steps.to_vec();
    let index = next
        .iter()
        .position(|step| step.tool_call_id == incoming.tool_call_id);
    match index {
        None => next.push(incoming.clone()),
        Some(index) => {
            let existing = &next[index];
            let merged = ToolStep {
                tool_call_id: existing.tool_call_id.clone(),
                title: if incoming.title.is_empty() {
                    existing.title.clone()
                } else {
                    incoming.title.clone()
                },
                kind: incoming.kind.clone().or_else(|| existing.kind.clone()),
                status: if incoming.status.is_empty() {
                    existing.status.clone()
                } else {
                    incoming.status.clone()
                },
                locations: incoming
                    .locations
                    .clone()
                    .or_else(|| existing.locations.clone()),
                raw_input: incoming
                    .raw_input
                    .clone()
                    .or_else(|| existing.raw_input.clone()),
                raw_output: incoming
                    .raw_output
                    .clone()
                    .or_else(|| existing.raw_output.clone()),
                content: incoming
                    .content
                    .clone()
                    .or_else(|| existing.content.clone()),
            };
            next[index] = merged;
        }
    }
    next
}

fn merge_step_value(steps: &[ToolStep], incoming: &Value) -> Vec<ToolStep> {
    let Some(object) = incoming.as_object() else {
        return steps.to_vec();
    };
    let Some(tool_call_id) = object.get("toolCallId").and_then(Value::as_str) else {
        return steps.to_vec();
    };
    let mut next = steps.to_vec();
    let index = next
        .iter()
        .position(|step| step.tool_call_id == tool_call_id);
    let existing = index.map(|index| next[index].clone());
    let non_null =
        |key: &str| -> Option<Value> { object.get(key).filter(|value| !value.is_null()).cloned() };
    let string_field = |key: &str| -> Option<String> {
        object.get(key).and_then(Value::as_str).map(str::to_string)
    };
    let base = existing.clone().unwrap_or(ToolStep {
        tool_call_id: tool_call_id.to_string(),
        title: String::new(),
        kind: None,
        status: "pending".to_string(),
        locations: None,
        raw_input: None,
        raw_output: None,
        content: None,
    });
    let title = string_field("title")
        .filter(|title| !title.is_empty())
        .or_else(|| (!base.title.is_empty()).then(|| base.title.clone()))
        .unwrap_or_default();
    let kind = string_field("kind").or_else(|| base.kind.clone());
    let status = string_field("status")
        .or_else(|| (!base.status.is_empty()).then(|| base.status.clone()))
        .unwrap_or_else(|| "pending".to_string());
    let merged = ToolStep {
        tool_call_id: tool_call_id.to_string(),
        title,
        kind,
        status,
        locations: non_null("locations").or_else(|| base.locations.clone()),
        raw_input: non_null("rawInput").or_else(|| base.raw_input.clone()),
        raw_output: non_null("rawOutput").or_else(|| base.raw_output.clone()),
        content: non_null("content").or_else(|| base.content.clone()),
    };
    match index {
        Some(index) => next[index] = merged,
        None => next.push(merged),
    }
    next
}

/// Merge a partial `SessionMeta` patch, preserving unknown fields from `base`.
pub fn merge_meta(base: Option<&SessionMeta>, patch: &Value) -> SessionMeta {
    let mut result = base.cloned().unwrap_or_default();
    let Some(object) = patch.as_object() else {
        return result;
    };
    if let Some(value) = object.get("configOptions") {
        result.config_options = (!value.is_null()).then(|| value.clone());
    }
    if let Some(value) = object.get("models") {
        result.models = (!value.is_null()).then(|| value.clone());
    }
    if let Some(value) = object.get("modes") {
        result.modes = (!value.is_null()).then(|| value.clone());
    }
    if let Some(value) = object.get("configValues") {
        result.config_values = serde_json::from_value(value.clone()).ok();
    }
    if let Some(value) = object.get("agentName") {
        result.agent_name = value.as_str().map(str::to_string);
    }
    if let Some(value) = object.get("agentVersion") {
        result.agent_version = value.as_str().map(str::to_string);
    }
    if let Some(value) = object.get("agentCapabilities") {
        result.agent_capabilities = (!value.is_null()).then(|| value.clone());
    }
    if let Some(value) = object.get("profileId") {
        result.profile_id = value.as_str().map(str::to_string);
    }
    if let Some(value) = object.get("binding") {
        result.binding = serde_json::from_value(value.clone()).ok();
    }
    result
}

/// Convenience for tests and UI: current timestamp as ISO-8601 UTC.
pub fn current_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[allow(dead_code)]
fn _keep_chrono_timezone_import() -> Option<chrono::DateTime<Utc>> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).single()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn target() -> AcpTarget {
        AcpTarget {
            kind: "task".into(),
            id: "task_1".into(),
        }
    }

    fn ev(target: &AcpTarget, value: Value) -> Value {
        let mut object = value.as_object().cloned().unwrap_or_default();
        object.insert("target".into(), serde_json::to_value(target).unwrap());
        Value::Object(object)
    }

    fn draft(state: &StreamState) -> &StreamDraft {
        state.draft(&target()).expect("draft")
    }

    #[test]
    fn keys_targets_by_kind_and_id() {
        assert_eq!(
            stream_key(&AcpTarget {
                kind: "task".into(),
                id: "x".into()
            }),
            "task:x"
        );
        assert_eq!(
            stream_key(&AcpTarget {
                kind: "bot_chat".into(),
                id: "x".into()
            }),
            "bot_chat:x"
        );
        assert_eq!(
            stream_key(&AcpTarget {
                kind: "conversation".into(),
                id: "x".into()
            }),
            "conversation:x"
        );
    }

    #[test]
    fn only_reports_waiting_phases_during_a_live_task_and_clears_them_on_fresh_activity() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(&t, json!({"type":"task_phase","phase":"background"})));
        assert!(state.draft(&t).is_none());

        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"one","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(&t, json!({"type":"task_phase","phase":"background"})));
        assert_eq!(draft(&state).phase.as_deref(), Some("background"));
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"Resumed"})));
        assert!(draft(&state).phase.is_none());

        let token = state
            .apply_event(&ev(
                &t,
                json!({"type":"turn_finished","messageId":"one","durationMs":2,"stopReason":"end_turn"}),
            ))
            .expect("token");
        state.clear_draft(&t, Some("one"), Some(&token));
        state.apply_event(&ev(&t, json!({"type":"task_phase","phase":"background"})));
        assert!(state.draft(&t).is_none());
    }

    #[test]
    fn merges_partial_tool_call_updates_without_erasing_known_fields() {
        let base = ToolStep {
            tool_call_id: "call_1".into(),
            title: "修改 src/app.tsx".into(),
            kind: Some("edit".into()),
            status: "pending".into(),
            locations: Some(json!([{"path":"src/app.tsx"}])),
            raw_input: Some(json!({"path":"src/app.tsx"})),
            ..Default::default()
        };
        let update = ToolStep {
            tool_call_id: "call_1".into(),
            title: String::new(),
            kind: None,
            status: "completed".into(),
            raw_output: Some(json!("done")),
            ..Default::default()
        };
        let merged = merge_step(&[base], &update);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].title, "修改 src/app.tsx");
        assert_eq!(merged[0].kind.as_deref(), Some("edit"));
        assert_eq!(merged[0].status, "completed");
        assert_eq!(merged[0].locations, Some(json!([{"path":"src/app.tsx"}])));
        assert_eq!(merged[0].raw_output, Some(json!("done")));

        // JSON partial updates carrying null fields also preserve known values.
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"m1","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(
            &t,
            json!({"type":"tool_call","toolCall":{
                "toolCallId":"t1","title":"读取 AGENTS.md","kind":"read","status":"in_progress"
            }}),
        ));
        state.apply_event(&ev(
            &t,
            json!({"type":"tool_call","toolCall":{
                "toolCallId":"t1","title":null,"kind":null,"status":"completed","rawOutput":"ok"
            }}),
        ));
        let step = &draft(&state).steps[0];
        assert_eq!(step.title, "读取 AGENTS.md");
        assert_eq!(step.kind.as_deref(), Some("read"));
        assert_eq!(step.status, "completed");
        assert_eq!(step.raw_output, Some(json!("ok")));
    }

    #[test]
    fn replays_a_complete_acp_turn_into_a_single_draft() {
        let mut state = StreamState::new();
        let t = target();
        let events = vec![
            json!({"type":"turn_started","messageId":"m1","startedAt":current_iso(),"agentName":"OpenCode"}),
            json!({"type":"session_ready","sessionId":"s1","meta":{
                "configOptions":[{"id":"model","name":"模型","category":"model","type":"select","currentValue":"demo-2.5","options":[]}],
                "agentName":"OpenCode"
            }}),
            json!({"type":"thought_delta","text":"先看项目。"}),
            json!({"type":"plan","entries":[{"content":"定位文件","priority":"high","status":"in_progress"}]}),
            json!({"type":"tool_call","toolCall":{"toolCallId":"t1","title":"读取 AGENTS.md","kind":"read","status":"in_progress"}}),
            json!({"type":"tool_call","toolCall":{"toolCallId":"t1","title":"读取 AGENTS.md","kind":"read","status":"completed","rawOutput":"ok"}}),
            json!({"type":"message_delta","text":"你好，"}),
            json!({"type":"message_delta","text":"世界。"}),
        ];
        for event in events {
            state.apply_event(&ev(&t, event));
        }
        let current = draft(&state);
        assert!(current.running);
        assert_eq!(current.message_id.as_deref(), Some("m1"));
        assert_eq!(current.agent_name.as_deref(), Some("OpenCode"));
        assert_eq!(current.reasoning, "先看项目。");
        assert_eq!(current.assistant_text, "你好，世界。");
        assert_eq!(current.plan.len(), 1);
        assert_eq!(current.steps.len(), 1);
        assert_eq!(current.steps[0].status, "completed");
        assert_eq!(current.steps[0].raw_output, Some(json!("ok")));
        let meta = current.meta.as_ref().expect("meta");
        let config = meta
            .config_options
            .as_ref()
            .and_then(Value::as_array)
            .unwrap();
        assert_eq!(config[0]["id"], "model");
    }

    #[test]
    fn tracks_permission_requests_and_resolutions() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"m2","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(&t, json!({"type":"permission_request","request":{
            "requestId":"task:task_1#agent-1",
            "toolCall":{"title":"修改 src/a.tsx","kind":"edit","locations":[{"path":"src/a.tsx"}]},
            "options":[{"optionId":"allow_once","name":"允许一次","kind":"allow_once"},{"optionId":"reject_once","name":"拒绝","kind":"reject_once"}],
            "createdAt":current_iso()
        }})));
        assert_eq!(
            draft(&state)
                .permission
                .as_ref()
                .map(|p| p.request_id.as_str()),
            Some("task:task_1#agent-1")
        );
        state.apply_event(&ev(
            &t,
            json!({
                "type":"permission_resolved","requestId":"task:task_1#agent-1",
                "optionId":"allow_once","optionName":"允许一次","cancelled":false
            }),
        ));
        assert!(draft(&state).permission.is_none());
        assert_eq!(draft(&state).decisions.len(), 1);
        assert_eq!(
            draft(&state).decisions[0].option_id.as_deref(),
            Some("allow_once")
        );
    }

    #[test]
    fn ignores_config_updates_for_idle_targets_and_applies_them_to_active_drafts() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"config_update","meta":{
                "configOptions":[{"id":"model","currentValue":"demo-mini"}]
            }}),
        ));
        assert!(state.draft(&t).is_none());

        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"m3","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(
            &t,
            json!({"type":"config_update","meta":{
                "configOptions":[{"id":"model","currentValue":"demo-2.5-pro"}]
            }}),
        ));
        let meta = draft(&state).meta.as_ref().unwrap();
        assert_eq!(
            meta.config_options.as_ref().unwrap()[0]["currentValue"],
            "demo-2.5-pro"
        );
    }

    #[test]
    fn keeps_a_primed_draft_running_until_cleared_and_supports_cancelling_state() {
        let mut state = StreamState::new();
        let t = target();
        state.prime_draft(
            t.clone(),
            Some("local-message".into()),
            Some("OpenCode".into()),
            false,
        );
        assert!(draft(&state).running);
        assert_eq!(draft(&state).agent_name.as_deref(), Some("OpenCode"));
        state.mark_draft_cancelling(&t);
        assert!(draft(&state).cancelling);
        state.clear_draft_cancelling(&t, None);
        assert!(!draft(&state).cancelling);
        state.mark_draft_cancelling(&t);
        state.clear_draft(&t, None, None);
        assert!(state.draft(&t).is_none());
    }

    #[test]
    fn never_clears_a_newer_queued_turn_draft_with_an_older_turn_finished_message_id() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-1","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-2","startedAt":current_iso()}),
        ));
        state.clear_draft(&t, Some("turn-1"), None);
        assert_eq!(draft(&state).message_id.as_deref(), Some("turn-2"));
        state.clear_draft(&t, Some("turn-2"), None);
        assert!(state.draft(&t).is_none());
    }

    #[test]
    fn does_not_recreate_a_running_draft_when_turn_finished_arrives_after_the_draft_was_cleared() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-1","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(
            &t,
            json!({"type":"message_delta","text":"已完成的回复"}),
        ));
        state.clear_draft(&t, Some("turn-1"), None);
        state.apply_event(&ev(&t, json!({"type":"turn_finished","messageId":"turn-1","stopReason":"end_turn","durationMs":10})));
        state.clear_draft(&t, Some("turn-1"), None);
        assert!(state.draft(&t).is_none());
    }

    #[test]
    fn clears_a_streamed_draft_when_its_turn_started_event_was_not_observed() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"message_delta","text":"已有流式回复"}),
        ));
        state.apply_event(&ev(&t, json!({"type":"turn_finished","messageId":"turn-1","stopReason":"end_turn","durationMs":10})));
        state.clear_draft(&t, Some("turn-1"), None);
        assert!(state.draft(&t).is_none());
    }

    #[test]
    fn does_not_overwrite_an_early_live_draft_when_priming_after_the_request_resolves() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"early-turn","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(
            &t,
            json!({"type":"message_delta","text":"已开始的回复"}),
        ));
        let live_token = draft(&state).turn_token.clone();
        state.prime_draft_if_idle(t.clone(), None, Some("OpenCode".into()), false);
        assert_eq!(draft(&state).message_id.as_deref(), Some("early-turn"));
        assert_eq!(draft(&state).assistant_text, "已开始的回复");
        assert_eq!(draft(&state).turn_token, live_token);
        state.clear_draft(&t, Some("early-turn"), None);
        assert!(state.draft(&t).is_none());
    }

    #[test]
    fn ignores_late_stream_updates_after_a_finished_turn_was_cleared() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-1","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"最终回复"})));
        state.apply_event(&ev(&t, json!({"type":"turn_finished","messageId":"turn-1","stopReason":"end_turn","durationMs":10})));
        state.clear_draft(&t, Some("turn-1"), None);
        assert!(state.draft(&t).is_none());

        let late = vec![
            json!({"type":"tool_call","toolCall":{"toolCallId":"late-tool","title":"迟到的工具调用","status":"completed"}}),
            json!({"type":"message_delta","text":"迟到的回复"}),
            json!({"type":"thought_delta","text":"迟到的思考"}),
            json!({"type":"plan","entries":[]}),
            json!({"type":"subagents","subagents":[]}),
            json!({"type":"permission_request","request":{"requestId":"late-perm","toolCall":{"title":"迟到权限"},"options":[]}}),
            json!({"type":"permission_resolved","requestId":"late-perm","optionId":"allow_once"}),
            json!({"type":"session_ready","meta":{"agentName":"Late Agent"}}),
            json!({"type":"config_update","meta":{"agentName":"Late Agent"}}),
        ];
        for event in late {
            state.apply_event(&ev(&t, event));
        }
        assert!(state.draft(&t).is_none());
    }

    #[test]
    fn freezes_the_finished_draft_against_late_deltas_while_its_snapshot_refresh_is_pending() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-1","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(&t, json!({"type":"tool_call","toolCall":{"toolCallId":"t1","title":"已完成工具","status":"completed"}})));
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"最终回复"})));
        state.apply_event(&ev(&t, json!({"type":"turn_finished","messageId":"turn-1","stopReason":"end_turn","durationMs":10})));
        let finished = draft(&state).clone();
        assert!(finished.finished);
        assert!(finished.running);

        state.apply_event(&ev(&t, json!({"type":"tool_call","toolCall":{"toolCallId":"late","title":"迟到工具","status":"completed"}})));
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"迟到回复"})));
        assert_eq!(draft(&state).steps.len(), 1);
        assert_eq!(draft(&state).assistant_text, "最终回复");
    }

    #[test]
    fn does_not_create_a_draft_from_turn_finished_alone_and_ignores_late_updates_afterwards() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(&t, json!({"type":"turn_finished","messageId":"turn-empty","stopReason":"end_turn","durationMs":10})));
        assert!(state.draft(&t).is_none());
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"迟到内容"})));
        state.apply_event(&ev(&t, json!({"type":"tool_call","toolCall":{"toolCallId":"t-late","title":"迟到","status":"pending"}})));
        assert!(state.draft(&t).is_none());

        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-next","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(
            &t,
            json!({"type":"message_delta","text":"新一轮正常回复"}),
        ));
        assert_eq!(draft(&state).message_id.as_deref(), Some("turn-next"));
        assert_eq!(draft(&state).assistant_text, "新一轮正常回复");
    }

    #[test]
    fn stale_turn_finished_and_clear_from_an_older_turn_never_break_or_clear_the_newer_turn() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-1","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-2","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"第二轮输出"})));
        state.apply_event(&ev(&t, json!({
            "type":"turn_finished","messageId":"turn-1","stopReason":"end_turn","durationMs":10,"error":"旧轮错误"
        })));
        state.clear_draft(&t, Some("turn-1"), None);
        assert_eq!(draft(&state).message_id.as_deref(), Some("turn-2"));
        assert!(draft(&state).running);
        assert!(!draft(&state).finished);
        assert!(draft(&state).error.is_none());
        assert_eq!(draft(&state).assistant_text, "第二轮输出");

        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"，继续输出"})));
        assert_eq!(draft(&state).assistant_text, "第二轮输出，继续输出");
        state.apply_event(&ev(&t, json!({"type":"turn_finished","messageId":"turn-2","stopReason":"end_turn","durationMs":20})));
        assert!(draft(&state).finished);
        state.clear_draft(&t, Some("turn-2"), None);
        assert!(state.draft(&t).is_none());
    }

    #[test]
    fn protects_a_newer_primed_draft_that_already_has_stream_activity_from_an_older_clear() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-1","startedAt":current_iso()}),
        ));
        state.clear_draft(&t, Some("turn-1"), None);
        state.prime_draft(t.clone(), None, Some("Kimi Code".into()), false);
        state.apply_event(&ev(
            &t,
            json!({"type":"message_delta","text":"新轮已开始输出"}),
        ));
        assert!(draft(&state).message_id.is_none());
        assert!(draft(&state).touched);
        state.clear_draft(&t, Some("turn-1"), None);
        assert_eq!(draft(&state).assistant_text, "新轮已开始输出");
        assert!(draft(&state).running);
        state.apply_event(&ev(&t, json!({"type":"turn_finished","messageId":"turn-2","stopReason":"end_turn","durationMs":10})));
        assert!(draft(&state).finished);
        state.clear_draft(&t, Some("turn-2"), None);
        assert!(state.draft(&t).is_none());
    }

    #[test]
    fn reopens_a_closed_target_on_local_prime_and_ignores_replayed_finished_starts() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-1","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"第一轮"})));
        state.apply_event(&ev(&t, json!({"type":"turn_finished","messageId":"turn-1","stopReason":"end_turn","durationMs":10})));
        state.clear_draft(&t, Some("turn-1"), None);

        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-1","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"重复旧回复"})));
        assert!(state.draft(&t).is_none());

        state.prime_draft(t.clone(), None, Some("Kimi Code".into()), false);
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"本地新轮"})));
        assert_eq!(draft(&state).assistant_text, "本地新轮");
        assert!(draft(&state).running);
    }

    #[test]
    fn returns_the_exact_finished_draft_token_for_queued_cancel_events_and_protects_a_newer_turn() {
        let mut state = StreamState::new();
        let t = target();
        state.prime_draft(t.clone(), None, Some("Kimi Code".into()), false);
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"旧排队轮"})));
        let old_token = draft(&state).turn_token.clone();
        let finished_token = state
            .apply_event(&ev(&t, json!({
                "type":"turn_finished","messageId":null,"stopReason":"cancelled","durationMs":1,"cancelled":true
            })))
            .expect("finished token");
        assert_eq!(finished_token, old_token);

        state.prime_draft(t.clone(), None, Some("Kimi Code".into()), false);
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-new","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(
            &t,
            json!({"type":"message_delta","text":"新轮真实输出"}),
        ));
        let new_token = draft(&state).turn_token.clone();
        assert_ne!(new_token, old_token);

        state.clear_draft(&t, None, Some(&finished_token));
        assert_eq!(draft(&state).turn_token, new_token);
        assert_eq!(draft(&state).message_id.as_deref(), Some("turn-new"));
        assert_eq!(draft(&state).assistant_text, "新轮真实输出");
        assert!(draft(&state).running);
    }

    #[test]
    fn rotates_the_token_when_a_finished_queued_cancel_draft_is_followed_by_turn_started_without_re_priming(
    ) {
        let mut state = StreamState::new();
        let t = target();
        state.prime_draft(t.clone(), None, Some("Kimi Code".into()), false);
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"排队轮"})));
        let old_token = draft(&state).turn_token.clone();
        let finished_token = state
            .apply_event(&ev(&t, json!({
                "type":"turn_finished","messageId":null,"stopReason":"cancelled","durationMs":1,"cancelled":true
            })))
            .unwrap();
        assert_eq!(finished_token, old_token);

        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-next","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(
            &t,
            json!({"type":"message_delta","text":"新轮真实输出"}),
        ));
        let next_token = draft(&state).turn_token.clone();
        assert_ne!(next_token, old_token);
        assert!(!draft(&state).finished);
        assert_eq!(draft(&state).message_id.as_deref(), Some("turn-next"));

        state.clear_draft(&t, None, Some(&finished_token));
        assert_eq!(draft(&state).turn_token, next_token);
        assert_eq!(draft(&state).message_id.as_deref(), Some("turn-next"));
        assert_eq!(draft(&state).assistant_text, "新轮真实输出");
        assert!(draft(&state).running);
    }

    #[test]
    fn rotates_the_token_when_a_touched_draft_without_turn_started_finishes_and_the_next_turn_starts_without_re_priming(
    ) {
        let mut state = StreamState::new();
        let t = target();
        state.prime_draft(t.clone(), None, Some("OpenCode".into()), false);
        state.apply_event(&ev(
            &t,
            json!({"type":"message_delta","text":"缺开始事件的流式输出"}),
        ));
        let old_token = draft(&state).turn_token.clone();
        let finished_token = state
            .apply_event(&ev(&t, json!({
                "type":"turn_finished","messageId":"turn-missing-start","stopReason":"end_turn","durationMs":10
            })))
            .unwrap();
        assert_eq!(finished_token, old_token);
        assert!(draft(&state).finished);

        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-next","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"下一轮输出"})));
        let next_token = draft(&state).turn_token.clone();
        assert_ne!(next_token, old_token);

        state.clear_draft(&t, Some("turn-missing-start"), Some(&finished_token));
        assert_eq!(draft(&state).turn_token, next_token);
        assert_eq!(draft(&state).assistant_text, "下一轮输出");
    }

    #[test]
    fn ignores_a_late_null_queued_cancel_finish_while_a_newer_turn_with_a_real_message_id_is_running(
    ) {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-live","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"真执行中"})));
        let token = draft(&state).turn_token.clone();
        let late_token = state.apply_event(&ev(&t, json!({
            "type":"turn_finished","messageId":null,"stopReason":"cancelled","durationMs":1,"cancelled":true
        })));
        assert!(late_token.is_none());
        assert_eq!(draft(&state).message_id.as_deref(), Some("turn-live"));
        assert!(!draft(&state).finished);
        assert!(draft(&state).running);
        assert_eq!(draft(&state).turn_token, token);

        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"继续输出"})));
        assert_eq!(draft(&state).assistant_text, "真执行中继续输出");
        let finished_token = state
            .apply_event(&ev(&t, json!({"type":"turn_finished","messageId":"turn-live","stopReason":"end_turn","durationMs":10})))
            .unwrap();
        assert_eq!(finished_token, token);
    }

    #[test]
    fn returns_none_for_turn_finished_when_no_draft_exists_so_async_cleanup_cannot_clear_a_later_prime(
    ) {
        let mut state = StreamState::new();
        let t = target();
        let finished_token = state.apply_event(&ev(&t, json!({
            "type":"turn_finished","messageId":"turn-none","stopReason":"end_turn","durationMs":10
        })));
        assert!(finished_token.is_none());
        state.prime_draft(t.clone(), None, Some("Kimi Code".into()), false);
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"较晚的新轮"})));
        assert_eq!(draft(&state).assistant_text, "较晚的新轮");
        assert!(draft(&state).running);
    }

    #[test]
    fn refreshes_task_updated_without_creating_or_mutating_a_draft() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(&t, json!({"type":"turn_finished","messageId":"turn-closed","stopReason":"end_turn","durationMs":10})));
        state.apply_event(&ev(&t, json!({"type":"task_updated"})));
        assert!(state.draft(&t).is_none());

        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-live","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(&t, json!({"type":"message_delta","text":"进行中"})));
        let before = draft(&state).clone();
        state.apply_event(&ev(&t, json!({"type":"task_updated"})));
        state.apply_event(&ev(
            &t,
            json!({"type":"task_title_updated","title":"新标题"}),
        ));
        state.apply_event(&ev(&t, json!({"type":"task_tags_updated"})));
        let after = draft(&state);
        assert_eq!(before.message_id, after.message_id);
        assert_eq!(before.assistant_text, after.assistant_text);
        assert_eq!(before.turn_token, after.turn_token);
    }

    #[test]
    fn keeps_a_local_turn_token_through_the_first_turn_started_and_rotates_it_on_the_next_turn() {
        let mut state = StreamState::new();
        let t = target();
        state.prime_draft(t.clone(), None, Some("OpenCode".into()), false);
        let primed_token = draft(&state).turn_token.clone();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-1","startedAt":current_iso()}),
        ));
        assert_eq!(draft(&state).turn_token, primed_token);
        assert_eq!(draft(&state).message_id.as_deref(), Some("turn-1"));

        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-2","startedAt":current_iso()}),
        ));
        assert_ne!(draft(&state).turn_token, primed_token);
        assert_eq!(draft(&state).message_id.as_deref(), Some("turn-2"));
    }

    #[test]
    fn never_clears_a_primed_newer_draft_with_an_older_turn_finished_message_id() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"turn-1","startedAt":current_iso()}),
        ));
        state.clear_draft(&t, Some("turn-1"), None);
        state.prime_draft(t.clone(), None, Some("OpenCode".into()), false);
        let primed_token = draft(&state).turn_token.clone();
        state.clear_draft(&t, Some("turn-1"), None);
        assert_eq!(draft(&state).turn_token, primed_token);
    }

    #[test]
    fn only_clears_cancelling_for_the_matching_turn_token() {
        let mut state = StreamState::new();
        let t = target();
        state.prime_draft(t.clone(), None, Some("OpenCode".into()), false);
        let token = draft(&state).turn_token.clone();
        state.mark_draft_cancelling(&t);
        state.clear_draft_cancelling(&t, Some("different-turn-token"));
        assert!(draft(&state).cancelling);
        state.clear_draft_cancelling(&t, Some(&token));
        assert!(!draft(&state).cancelling);
    }

    #[test]
    fn tracks_child_acp_snapshots_in_the_active_draft_and_resets_them_per_turn() {
        let mut state = StreamState::new();
        let t = target();
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"m4","startedAt":current_iso()}),
        ));
        state.apply_event(&ev(
            &t,
            json!({"type":"subagents","subagents":[{
                "id":"child_1","name":"代码检索","task":"定位登录页实现","status":"running",
                "progress":"读取 Login.tsx","logs":["已派出子 ACP"]
            }]}),
        ));
        assert_eq!(draft(&state).subagents.len(), 1);
        assert_eq!(draft(&state).subagents[0].name, "代码检索");
        assert_eq!(
            draft(&state).subagents[0].progress.as_deref(),
            Some("读取 Login.tsx")
        );
        state.apply_event(&ev(
            &t,
            json!({"type":"turn_started","messageId":"m5","startedAt":current_iso()}),
        ));
        assert!(draft(&state).subagents.is_empty());
    }

    #[test]
    fn lifecycle_records_are_bounded() {
        let mut state = StreamState::new();
        for index in 0..(MAX_CLOSED_TARGETS + 10) {
            let t = AcpTarget {
                kind: "task".into(),
                id: format!("task_{index}"),
            };
            state.apply_event(&ev(
                &t,
                json!({"type":"turn_finished","messageId":format!("m{index}"),"stopReason":"end_turn","durationMs":1}),
            ));
        }
        assert_eq!(state.closed_target_count(), MAX_CLOSED_TARGETS);
        assert_eq!(state.finished_turn_count(), MAX_CLOSED_TARGETS);
    }
}
