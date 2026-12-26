//! Pure chat logic: composer submit rules, Shift+Enter Markdown
//! continuation glue, model/weight picker math, quota meter math,
//! attachment rules and permission-card field extraction.
//!
//! Everything in this module is platform-free and unit-tested; the view
//! layer (`state.rs`, `ui.rs`, `message.rs`) only reads the values these
//! functions produce.

use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine as _;
use chrono::{DateTime, Utc};
use nookmoor_core::models::{
    AgentProfile, AppData, Attachment, ChatMessage, PermissionRequestInfo, PlanEntry, QuotaMeter,
    QuotaPool, SessionMeta,
};
use nookmoor_core::ConfigOverrides;
use serde_json::{Map, Value};

use crate::domain::format::truncate;
use crate::domain::markdown_input::{continue_markdown, MarkdownContinuation};

/* --------------------------------- composer -------------------------------- */

/// Submit rule shared by the Enter handler and the send button: a profile
/// is chosen, no attachment preparation is in flight, and there is text or
/// at least one attachment.
pub fn can_send(
    disabled: bool,
    profile_id: &str,
    preparing: u32,
    text: &str,
    attachments: &[Attachment],
) -> bool {
    !disabled
        && !profile_id.is_empty()
        && preparing == 0
        && (!text.trim().is_empty() || !attachments.is_empty())
}

/// Converts a UTF-16 offset (what NSH's input selection reports) into a
/// UTF-8 byte offset (what the domain helpers use). Out-of-range or
/// non-boundary positions fall back to the nearest valid boundary.
pub fn utf16_offset_to_byte(value: &str, utf16: usize) -> usize {
    if utf16 == 0 {
        return 0;
    }
    let mut units = 0;
    for (index, ch) in value.char_indices() {
        if units >= utf16 {
            return index;
        }
        units += ch.len_utf16();
    }
    value.len()
}

/// Converts a UTF-8 byte offset into a UTF-16 offset.
pub fn byte_offset_to_utf16(value: &str, byte: usize) -> usize {
    let mut units = 0;
    let mut bytes = 0;
    for ch in value.chars() {
        let next = bytes + ch.len_utf8();
        if next > byte {
            break;
        }
        bytes = next;
        units += ch.len_utf16();
    }
    units
}

/// Best-effort caret byte offset after a single edit from `previous` to
/// `value`, used when onChange arrives before the platform reports the new
/// selection. Falls back to the end of the common prefix.
pub fn infer_edit_caret(previous: &str, value: &str) -> usize {
    let prev = previous.as_bytes();
    let next = value.as_bytes();
    let mut prefix = 0;
    while prefix < prev.len() && prefix < next.len() && prev[prefix] == next[prefix] {
        prefix += 1;
    }
    while prefix > 0 && (!previous.is_char_boundary(prefix) || !value.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let mut suffix = 0;
    while suffix < prev.len().saturating_sub(prefix)
        && suffix < next.len().saturating_sub(prefix)
        && prev[prev.len() - 1 - suffix] == next[next.len() - 1 - suffix]
    {
        suffix += 1;
    }
    while suffix > 0
        && (!previous.is_char_boundary(previous.len() - suffix)
            || !value.is_char_boundary(value.len() - suffix))
    {
        suffix -= 1;
    }
    if next.len() >= prev.len() {
        prefix + next.len().saturating_sub(prefix + suffix)
    } else {
        prefix
    }
}

/// Applies Markdown list/quote continuation after Shift+Enter inserted a
/// newline at `caret` (a UTF-8 byte offset into `value`, just past the new
/// `\n`). Returns the replacement value and caret when the line before the
/// newline continues a list or quote. The returned value replaces the whole
/// editor content (the platform-inserted newline is folded into the
/// continuation), matching the legacy composer.
pub fn shift_enter_continuation(value: &str, caret: usize) -> Option<MarkdownContinuation> {
    if caret == 0 || caret > value.len() {
        return None;
    }
    if value.as_bytes().get(caret - 1) != Some(&b'\n') {
        return None;
    }
    if !value.is_char_boundary(caret) {
        return None;
    }
    // Rebuild the value as it was before the newline: the platform already
    // inserted `\n` at `caret - 1`.
    let mut previous = String::with_capacity(value.len().saturating_sub(1));
    previous.push_str(&value[..caret - 1]);
    previous.push_str(&value[caret..]);
    continue_markdown(&previous, caret - 1, caret - 1)
}

/* ------------------------------ model picker ------------------------------- */

pub const PROFILE_CATALOG_TTL_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelChoice {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelChoices {
    pub current: Option<String>,
    pub options: Vec<ModelChoice>,
}

/// A select config option that exposes a fast mode (for example Codex's
/// `fast-mode`/"Speed" option or a mode option with a `fast` value).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FastModeChoices {
    pub id: String,
    pub name: String,
    pub current: Option<String>,
    pub on_value: String,
    pub off_value: Option<String>,
}

fn is_fast_choice(value: &str, name: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    let name = name.trim().to_ascii_lowercase();
    matches!(value.as_str(), "fast" | "fast-mode" | "fast_mode")
        || matches!(
            name.as_str(),
            "fast" | "fast mode" | "快速" | "快速模式" | "高速" | "高速模式"
        )
}

/// Finds the first non-model/non-effort select config option that offers a
/// fast choice. Returns `None` when the agent has no fast mode.
pub fn get_fast_mode_choices(meta: Option<&SessionMeta>) -> Option<FastModeChoices> {
    let options = config_options(meta);
    for option in &options {
        if option.get("type").and_then(Value::as_str) != Some("select")
            || is_model_option(option)
            || is_weight_option(option)
        {
            continue;
        }
        let id = option
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())?
            .to_string();
        let flat = flatten_select_options(option.get("options"));
        let Some((on_value, _, _)) = flat
            .iter()
            .find(|(value, name, _)| is_fast_choice(value, name))
            .cloned()
        else {
            continue;
        };
        let current = option.get("currentValue").and_then(string_value);
        let off_value = current
            .as_deref()
            .filter(|value| *value != on_value.as_str())
            .map(str::to_string)
            .or_else(|| {
                flat.iter()
                    .find(|(value, name, _)| {
                        value != &on_value
                            && matches!(
                                value.trim().to_ascii_lowercase().as_str(),
                                "off" | "standard" | "normal" | "default" | "balanced" | "auto"
                            )
                            && !is_fast_choice(value, name)
                    })
                    .map(|(value, _, _)| value.clone())
            })
            .or_else(|| {
                flat.iter()
                    .find(|(value, name, _)| value != &on_value && !is_fast_choice(value, name))
                    .map(|(value, _, _)| value.clone())
            });
        let name = option
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .unwrap_or(&id)
            .to_string();
        return Some(FastModeChoices {
            id,
            name,
            current,
            on_value,
            off_value,
        });
    }
    None
}

/// Whether fast mode is effectively on, honoring a pending toggle first.
pub fn fast_is_on(choices: &FastModeChoices, pending_fast: Option<bool>) -> bool {
    pending_fast.unwrap_or_else(|| choices.current.as_deref() == Some(choices.on_value.as_str()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeightChoices {
    /// ACP config option id (`effort` / `reasoning_effort` / `thought_level`).
    pub id: String,
    pub name: String,
    pub current: Option<String>,
    pub options: Vec<ModelChoice>,
}

/// Enabled profiles, falling back to every profile when all are disabled.
pub fn enabled_profiles(data: &AppData) -> Vec<AgentProfile> {
    let enabled: Vec<AgentProfile> = data
        .profiles
        .iter()
        .filter(|profile| profile.enabled)
        .cloned()
        .collect();
    if enabled.is_empty() {
        data.profiles.clone()
    } else {
        enabled
    }
}

/// Picks a profile by id, then the persisted default, then the first
/// usable one, matching the legacy fallback chain.
pub fn pick_profile(data: &AppData, id: Option<&str>) -> Option<AgentProfile> {
    let profiles = &data.profiles;
    let any_enabled = profiles.iter().any(|profile| profile.enabled);
    let usable = |profile: &&AgentProfile| -> bool { !any_enabled || profile.enabled };
    profiles
        .iter()
        .find(|profile| Some(profile.id.as_str()) == id && usable(profile))
        .or_else(|| {
            profiles.iter().find(|profile| {
                Some(profile.id.as_str()) == data.settings.default_model_id.as_deref()
                    && usable(profile)
            })
        })
        .or_else(|| profiles.iter().find(usable))
        .or_else(|| profiles.first())
        .cloned()
}

fn string_value(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

fn flatten_select_options(options: Option<&Value>) -> Vec<(String, String, Option<String>)> {
    let mut flat = Vec::new();
    let Some(Value::Array(entries)) = options else {
        return flat;
    };
    for entry in entries {
        let Some(object) = entry.as_object() else {
            continue;
        };
        if object.contains_key("group") {
            if let Some(Value::Array(group_options)) = object.get("options") {
                for option in group_options {
                    if let Some(option) = option.as_object() {
                        if let Some(id) = option.get("value").and_then(string_value) {
                            let name = option
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or(&id)
                                .to_string();
                            let description = option
                                .get("description")
                                .and_then(Value::as_str)
                                .map(str::to_string);
                            flat.push((id, name, description));
                        }
                    }
                }
            }
        } else if let Some(id) = object.get("value").and_then(string_value) {
            let name = object
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(&id)
                .to_string();
            let description = object
                .get("description")
                .and_then(Value::as_str)
                .map(str::to_string);
            flat.push((id, name, description));
        }
    }
    flat
}

fn is_model_option(option: &Map<String, Value>) -> bool {
    option.get("category").and_then(Value::as_str) == Some("model")
        || option.get("id").and_then(Value::as_str) == Some("model")
}

fn is_weight_option(option: &Map<String, Value>) -> bool {
    if option.get("type").and_then(Value::as_str) != Some("select") {
        return false;
    }
    let category = option.get("category").and_then(Value::as_str).unwrap_or("");
    if category == "thought_level" {
        return true;
    }
    if category == "mode" || category == "model" {
        return false;
    }
    let id = option
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        id.as_str(),
        "effort" | "thought_level" | "thoughtlevel" | "reasoning_effort" | "reasoning"
    )
}

fn config_options(meta: Option<&SessionMeta>) -> Vec<Map<String, Value>> {
    let Some(Value::Array(options)) = meta.and_then(|meta| meta.config_options.as_ref()) else {
        return Vec::new();
    };
    options
        .iter()
        .filter_map(|entry| entry.as_object().cloned())
        .collect()
}

/// Picks the model selector out of an ACP session meta (configOptions
/// first, legacy `models` fallback).
pub fn get_model_choices(meta: Option<&SessionMeta>) -> ModelChoices {
    let options = config_options(meta);
    if let Some(option) = options.iter().find(|option| is_model_option(option)) {
        if option.get("type").and_then(Value::as_str) == Some("select") {
            let current = option.get("currentValue").and_then(string_value);
            let options = flatten_select_options(option.get("options"))
                .into_iter()
                .map(|(id, name, description)| ModelChoice {
                    id,
                    name,
                    description,
                })
                .collect();
            return ModelChoices { current, options };
        }
    }
    let Some(models) = meta.and_then(|meta| meta.models.as_ref()) else {
        return ModelChoices::default();
    };
    let available = models
        .get("availableModels")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !available.is_empty() {
        let current = models.get("currentModelId").and_then(string_value);
        let options = available
            .iter()
            .filter_map(|model| {
                let object = model.as_object()?;
                let id = object.get("modelId").and_then(string_value)?;
                let name = object
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(&id)
                    .to_string();
                let description = object
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                Some(ModelChoice {
                    id,
                    name,
                    description,
                })
            })
            .collect();
        return ModelChoices { current, options };
    }
    ModelChoices::default()
}

pub fn get_model_name(meta: Option<&SessionMeta>, model_id: Option<&str>) -> Option<String> {
    let choices = get_model_choices(meta);
    let wanted = model_id.map(str::to_string).or(choices.current)?;
    Some(
        choices
            .options
            .iter()
            .find(|choice| choice.id == wanted)
            .map(|choice| choice.name.clone())
            .unwrap_or(wanted),
    )
}

pub fn meta_has_model_choices(meta: Option<&SessionMeta>) -> bool {
    !get_model_choices(meta).options.is_empty()
}

/// Picks the reasoning-effort / weight selector out of ACP configOptions.
pub fn get_weight_choices(meta: Option<&SessionMeta>) -> Option<WeightChoices> {
    let meta = meta?;
    let options = config_options(Some(meta));
    let option = options.iter().find(|option| is_weight_option(option))?;
    let flat = flatten_select_options(option.get("options"));
    if flat.is_empty() {
        return None;
    }
    let id = option
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("effort")
        .to_string();
    let name = option
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .unwrap_or("effort")
        .to_string();
    let current = option.get("currentValue").and_then(string_value);
    let choices = flat
        .into_iter()
        .map(|(value, name, description)| {
            let name = if name.is_empty() { value.clone() } else { name };
            ModelChoice {
                id: value,
                name,
                description,
            }
        })
        .collect();
    Some(WeightChoices {
        id,
        name,
        current,
        options: choices,
    })
}

pub fn get_weight_name(meta: Option<&SessionMeta>, weight_id: Option<&str>) -> Option<String> {
    let choices = get_weight_choices(meta)?;
    let wanted = weight_id.map(str::to_string).or(choices.current)?;
    Some(
        choices
            .options
            .iter()
            .find(|choice| choice.id == wanted)
            .map(|choice| choice.name.clone())
            .unwrap_or(wanted),
    )
}

pub fn is_profile_catalog_stale(profile: &AgentProfile, now_ms: i64) -> bool {
    if !meta_has_model_choices(profile.cached_meta.as_ref()) {
        return true;
    }
    let Some(updated) = profile
        .cached_meta_updated_at
        .as_deref()
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|date| date.with_timezone(&Utc).timestamp_millis())
    else {
        return true;
    };
    now_ms.saturating_sub(updated) >= PROFILE_CATALOG_TTL_MS
}

/// Values sent as explicit `configOverrides` alongside a prompt: the
/// current (or pending) model, plus a pending weight only when it is a
/// valid option.
pub fn config_overrides_for(
    meta: Option<&SessionMeta>,
    pending_model_id: Option<&str>,
    pending_weight_id: Option<&str>,
    pending_fast: Option<bool>,
) -> Option<ConfigOverrides> {
    let mut overrides = ConfigOverrides::new();
    let model_choices = get_model_choices(meta);
    let current_model = pending_model_id
        .map(str::to_string)
        .or(model_choices.current);
    if let Some(model) = current_model.filter(|model| !model.is_empty()) {
        overrides.insert("model".to_string(), Value::String(model));
    }
    let weight_choices = get_weight_choices(meta);
    if let (Some(choices), Some(weight)) = (weight_choices, pending_weight_id) {
        if choices.options.iter().any(|option| option.id == weight) {
            overrides.insert(choices.id, Value::String(weight.to_string()));
        }
    }
    if let (Some(choices), Some(enabled)) = (get_fast_mode_choices(meta), pending_fast) {
        let value = if enabled {
            Some(choices.on_value)
        } else {
            choices.off_value
        };
        if let Some(value) = value {
            overrides.insert(choices.id, Value::String(value));
        }
    }
    if overrides.is_empty() {
        None
    } else {
        Some(overrides)
    }
}

/// Shortens a model label by removing a leading agent name, mirroring the
/// legacy `shortenModelLabel` helper.
pub fn shorten_model_label(agent_name: &str, model_name: &str) -> String {
    let agent = agent_name.trim();
    if agent.is_empty() {
        return model_name.to_string();
    }
    let lower_model = model_name.to_ascii_lowercase();
    let first_word = agent.split_whitespace().next().unwrap_or(agent);
    for candidate in [agent, first_word] {
        if candidate.is_empty() {
            continue;
        }
        let lower_candidate = candidate.to_ascii_lowercase();
        if lower_model == lower_candidate {
            return model_name.to_string();
        }
        if lower_model.starts_with(&lower_candidate) {
            let rest = model_name[candidate.len()..]
                .trim_start_matches(|ch: char| {
                    ch.is_whitespace() || matches!(ch, '·' | ':' | '：' | '-' | '—')
                })
                .trim();
            if !rest.is_empty() {
                return rest.to_string();
            }
        }
    }
    model_name.to_string()
}

/// Resolves the effective session meta for the picker: a live draft's meta
/// wins, then a persisted target meta when it belongs to the selected
/// profile, then the profile's cached catalog.
pub fn resolve_meta(
    draft_meta: Option<&SessionMeta>,
    persisted_profile_id: Option<&str>,
    persisted_meta: Option<&SessionMeta>,
    selected_profile: Option<&AgentProfile>,
) -> Option<SessionMeta> {
    if let Some(meta) = draft_meta {
        let belongs_to_selected = meta
            .profile_id
            .as_deref()
            .is_none_or(|id| selected_profile.is_none_or(|profile| profile.id == id));
        if belongs_to_selected {
            return Some(meta.clone());
        }
    }
    let selected = selected_profile?;
    if persisted_profile_id == Some(selected.id.as_str()) {
        if let Some(meta) = persisted_meta {
            let belongs = meta
                .profile_id
                .as_deref()
                .is_none_or(|id| selected.id == id);
            if belongs {
                return Some(meta.clone());
            }
        }
    }
    selected.cached_meta.clone()
}

/* ---------------------------------- quota ---------------------------------- */

pub fn meter_percent(meter: &QuotaMeter) -> Option<f64> {
    if let Some(value) = meter.used_percent.filter(|value| value.is_finite()) {
        return Some(value);
    }
    if let (Some(used), Some(limit)) = (meter.used, meter.limit) {
        if used.is_finite() && limit.is_finite() && limit > 0.0 {
            return Some((used / limit) * 100.0);
        }
    }
    if let (Some(limit), Some(remaining)) = (meter.limit, meter.remaining) {
        if limit.is_finite() && remaining.is_finite() && limit > 0.0 {
            return Some(((limit - remaining) / limit) * 100.0);
        }
    }
    None
}

pub fn meter_remaining_percent(meter: &QuotaMeter) -> Option<f64> {
    let used = meter_percent(meter)?;
    if !used.is_finite() {
        return None;
    }
    Some((100.0 - used).clamp(0.0, 100.0))
}

pub fn format_remaining_percent(percent: f64) -> String {
    if !percent.is_finite() {
        return "—".to_string();
    }
    let clamped = percent.clamp(0.0, 100.0);
    if clamped > 0.0 && clamped < 0.5 {
        return "<1%".to_string();
    }
    format!("{:.0}%", clamped)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotaTone {
    Ok,
    Warning,
    Exceeded,
}

const LOW_REMAINING_PERCENT: f64 = 25.0;
const LONG_RESET_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;

fn parse_time_ms(iso: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(iso)
        .ok()
        .map(|date| date.with_timezone(&Utc).timestamp_millis())
}

fn reset_remaining_ms(iso: Option<&str>, now_ms: i64) -> Option<i64> {
    let at = parse_time_ms(iso?)?;
    let diff = at - now_ms;
    if diff > 0 {
        Some(diff)
    } else {
        None
    }
}

pub fn quota_meter_tone(
    meter: &QuotaMeter,
    pool_state: Option<&str>,
    remaining_percent: Option<f64>,
    now_ms: i64,
) -> QuotaTone {
    if meter.status.as_deref() == Some("exceeded")
        || pool_state == Some("exhausted")
        || remaining_percent.is_some_and(|value| value <= 0.0)
    {
        return QuotaTone::Exceeded;
    }
    if meter.status.as_deref() == Some("warning") {
        return QuotaTone::Warning;
    }
    if remaining_percent.is_some_and(|value| value <= LOW_REMAINING_PERCENT)
        && reset_remaining_ms(meter.resets_at.as_deref(), now_ms)
            .is_some_and(|remaining| remaining > LONG_RESET_WINDOW_MS)
    {
        return QuotaTone::Warning;
    }
    QuotaTone::Ok
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuotaSummary {
    pub percent: i64,
    pub tone: QuotaTone,
}

/// The lowest-remaining meter across pools: what the composer indicator
/// shows, matching the legacy "lowest remaining" rule.
pub fn lowest_remaining_meter(pools: &[QuotaPool], now_ms: i64) -> Option<QuotaSummary> {
    let mut best: Option<(f64, QuotaSummary)> = None;
    for pool in pools {
        for meter in &pool.meters {
            let Some(remaining) = meter_remaining_percent(meter) else {
                continue;
            };
            let tone = quota_meter_tone(meter, pool.state.as_deref(), Some(remaining), now_ms);
            let candidate = QuotaSummary {
                percent: format_remaining_percent(remaining)
                    .trim_end_matches('%')
                    .parse::<i64>()
                    .unwrap_or(0),
                tone,
            };
            if best.is_none_or(|(value, _)| remaining < value) {
                best = Some((remaining, candidate));
            }
        }
    }
    best.map(|(_, summary)| summary)
}

const QUOTA_TTL_MS: i64 = 5 * 60 * 1000;

pub fn is_quota_stale(updated_at: Option<&str>, now_ms: i64) -> bool {
    let Some(updated) = updated_at.and_then(parse_time_ms) else {
        return true;
    };
    now_ms - updated >= QUOTA_TTL_MS
}

pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

/* -------------------------------- attachments ------------------------------ */

pub const MAX_ATTACHMENTS: usize = 8;
pub const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

static NEXT_ATTACHMENT_ID: AtomicU64 = AtomicU64::new(1);

pub fn extension_of(name: &str) -> String {
    let base = name.replace('\\', "/");
    let base = base.rsplit('/').next().unwrap_or(name);
    match base.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < base.len() => base[dot + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

fn image_extension(path: &str) -> bool {
    matches!(
        extension_of(path).as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "avif" | "ico"
    )
}

pub fn image_extension_for_mime(mime: &str) -> Option<&'static str> {
    match mime.trim().to_ascii_lowercase().as_str() {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/bmp" => Some("bmp"),
        "image/svg+xml" => Some("svg"),
        "image/avif" => Some("avif"),
        "image/x-icon" | "image/vnd.microsoft.icon" => Some("ico"),
        _ => None,
    }
}

pub fn is_image_candidate(name: &str, mime: Option<&str>) -> bool {
    if mime.is_some_and(|value| value.to_ascii_lowercase().starts_with("image/")) {
        return true;
    }
    image_extension(name)
}

pub fn new_attachment_id() -> String {
    format!(
        "att_{}_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or_default(),
        NEXT_ATTACHMENT_ID.fetch_add(1, Ordering::Relaxed)
    )
}

fn fallback_file_name(mime: &str) -> String {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default();
    if let Some(extension) = image_extension_for_mime(mime) {
        return format!("image-{stamp}.{extension}");
    }
    match mime {
        "text/plain" => format!("text-{stamp}.txt"),
        "text/html" => format!("text-{stamp}.html"),
        "text/markdown" => format!("md-{stamp}.md"),
        _ => format!("file-{stamp}"),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ClipboardImageError {
    Empty { name: String },
    TooLarge { name: String },
}

/// Turns a pasted image (mime + bytes) into an ACP image attachment
/// snapshot with a base64 data URL.
pub fn prepare_clipboard_image(
    mime: &str,
    bytes: &[u8],
) -> Result<Attachment, ClipboardImageError> {
    let name = fallback_file_name(mime);
    let size = bytes.len() as u64;
    if size == 0 {
        return Err(ClipboardImageError::Empty { name });
    }
    if size > MAX_IMAGE_BYTES {
        return Err(ClipboardImageError::TooLarge { name });
    }
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(Attachment {
        id: new_attachment_id(),
        name,
        path: None,
        mime: mime.to_string(),
        size,
        kind: "image".to_string(),
        data_url: Some(format!("data:{mime};base64,{encoded}")),
        text: None,
    })
}

/// Decodes an image attachment's base64 data URL for thumbnail rendering
/// without touching the filesystem.
pub fn decode_data_url_image(url: &str) -> Option<(String, Vec<u8>)> {
    let (header, payload) = url.strip_prefix("data:")?.split_once(',')?;
    let mime = header.strip_suffix(";base64")?;
    image_extension_for_mime(mime)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .ok()?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_IMAGE_BYTES {
        return None;
    }
    Some((mime.to_string(), bytes))
}

/// What an image attachment shows: an existing file path wins, then the
/// decoded data URL (returned as an `ImageSrc` URI string).
pub fn image_source_for_attachment(attachment: &Attachment) -> Option<String> {
    if attachment.kind != "image" {
        return None;
    }
    if let Some(path) = attachment
        .path
        .as_deref()
        .filter(|path| !path.trim().is_empty())
    {
        if std::path::Path::new(path).exists() {
            return Some(path.to_string());
        }
    }
    let url = attachment.data_url.as_deref()?;
    decode_data_url_image(url)?;
    Some(url.to_string())
}

#[derive(Debug, Default, PartialEq)]
pub struct IncomingAttachments {
    pub accepted: Vec<Attachment>,
    pub oversized: Vec<Attachment>,
    pub empty: Vec<Attachment>,
}

/// Separates incoming attachments into accepted, oversized images and
/// empty images; non-image attachments pass through.
pub fn validate_incoming_images(incoming: Vec<Attachment>) -> IncomingAttachments {
    let mut result = IncomingAttachments::default();
    for attachment in incoming {
        if is_image_candidate(&attachment.name, Some(&attachment.mime)) {
            if attachment.size > MAX_IMAGE_BYTES {
                result.oversized.push(attachment);
            } else if attachment.size == 0 {
                result.empty.push(attachment);
            } else {
                result.accepted.push(attachment);
            }
        } else {
            result.accepted.push(attachment);
        }
    }
    result
}

/// Appends accepted attachments up to the limit; returns the attachments
/// that did not fit.
pub fn append_attachments(
    existing: &mut Vec<Attachment>,
    incoming: Vec<Attachment>,
) -> Vec<Attachment> {
    let mut rejected = Vec::new();
    for attachment in incoming {
        if existing.len() >= MAX_ATTACHMENTS {
            rejected.push(attachment);
        } else {
            existing.push(attachment);
        }
    }
    rejected
}

/* -------------------------------- permission ------------------------------- */

/// The display fields of a permission request's tool call: title, kind,
/// raw input and the locations it touches.
pub fn permission_tool_fields(
    request: &PermissionRequestInfo,
) -> (String, String, Option<Value>, Vec<String>) {
    let Some(tool) = request.tool_call.as_object() else {
        return (String::new(), String::new(), None, Vec::new());
    };
    let title = tool
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let kind = tool
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let raw_input = tool.get("rawInput").cloned();
    let locations = tool
        .get("locations")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("path").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    (title, kind, raw_input, locations)
}

pub fn command_summary(raw: Option<&Value>) -> Option<String> {
    let raw = raw?;
    if let Some(text) = raw.as_str() {
        let trimmed = text.trim();
        return if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    let object = raw.as_object()?;
    let command = object.get("command").or_else(|| object.get("cmd"));
    match command {
        Some(Value::String(command)) => {
            let args = object
                .get("args")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .map(|item| match item {
                            Value::String(text) => text.clone(),
                            other => other.to_string(),
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            if args.is_empty() {
                Some(command.clone())
            } else {
                Some(format!("{command} {args}"))
            }
        }
        Some(Value::Array(items)) => Some(
            items
                .iter()
                .map(|item| match item {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                })
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => object
            .get("path")
            .or_else(|| object.get("file"))
            .and_then(Value::as_str)
            .map(str::to_string),
    }
}

pub fn extra_input_summary(raw_input: Option<&Value>, has_command: bool) -> Option<String> {
    if has_command {
        return None;
    }
    let object = raw_input?.as_object()?;
    for key in ["summary", "description", "patch", "content"] {
        if let Some(text) = object.get(key).and_then(Value::as_str) {
            return Some(crate::domain::format::truncate(text, 140));
        }
    }
    None
}

/// The id of the option a permission card highlights as primary:
/// `allow_once`, else the first allow-kind option, else the first option.
pub fn primary_permission_option(options: &Value) -> Option<String> {
    let empty: Vec<&Value> = Vec::new();
    let options: Vec<&Value> = options
        .as_array()
        .map(|items| items.iter().collect())
        .unwrap_or(empty);
    options
        .iter()
        .find(|option| option.get("kind").and_then(Value::as_str) == Some("allow_once"))
        .or_else(|| {
            options.iter().find(|option| {
                option
                    .get("kind")
                    .and_then(Value::as_str)
                    .is_some_and(|kind| kind.starts_with("allow"))
            })
        })
        .or_else(|| options.first())
        .and_then(|option| option.get("optionId").and_then(Value::as_str))
        .map(str::to_string)
}

/* --------------------------------- messages -------------------------------- */

pub fn location_paths(value: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| item.get("path").and_then(Value::as_str).map(str::to_string))
        .collect()
}

#[allow(dead_code)]
pub fn reported_progress(plan: &[PlanEntry]) -> (usize, usize, Option<String>) {
    let completed = plan
        .iter()
        .filter(|entry| entry.status == "completed")
        .count();
    let total = plan.len();
    let focus = plan
        .iter()
        .find(|entry| entry.status == "in_progress")
        .or_else(|| plan.iter().find(|entry| entry.status == "pending"))
        .map(|entry| entry.content.trim().to_string())
        .filter(|text| !text.is_empty());
    (completed, total, focus)
}

pub fn format_tokens(usage: Option<&Value>) -> Option<String> {
    let usage = usage?;
    let total = usage
        .get("totalTokens")
        .and_then(Value::as_f64)
        .or_else(|| {
            let input = usage.get("inputTokens").and_then(Value::as_f64);
            let output = usage.get("outputTokens").and_then(Value::as_f64);
            if input.is_some() || output.is_some() {
                Some(input.unwrap_or(0.0) + output.unwrap_or(0.0))
            } else {
                None
            }
        })?;
    if !total.is_finite() {
        return None;
    }
    if total >= 1_000_000.0 {
        return Some(format!("{:.1}M tokens", total / 1_000_000.0));
    }
    if total >= 1000.0 {
        let scaled = total / 1000.0;
        if total >= 10_000.0 {
            return Some(format!("{scaled:.0}k tokens"));
        }
        return Some(format!("{scaled:.1}k tokens"));
    }
    Some(format!("{total:.0} tokens"))
}

/// Whether a tool step counts as visible activity worth expanding.
pub fn summarize_value(value: Option<&Value>, max: usize) -> String {
    let Some(value) = value else {
        return String::new();
    };
    match value {
        Value::Null => String::new(),
        Value::String(text) => crate::domain::format::truncate(text, max),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Object(object) => {
            for key in [
                "command", "cmd", "summary", "message", "text", "output", "stdout", "query", "path",
            ] {
                if let Some(text) = object.get(key).and_then(Value::as_str) {
                    return crate::domain::format::truncate(text, max);
                }
            }
            crate::domain::format::truncate(&value.to_string(), max)
        }
        Value::Array(_) => crate::domain::format::truncate(&value.to_string(), max),
    }
}

/// A stable domain key for the thread rows: messages keep their id; the
/// live draft is one row appended after the history.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ThreadRowKey {
    Message(String),
    Draft,
}

/// Merges history and the live draft into row keys, deduplicating the
/// in-flight assistant message the snapshot may already carry.
/// The placeholder only needs a pending question's id and its one-line quote;
/// projecting those avoids retaining copies of attachments/base64 payloads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingBotMessage {
    pub id: String,
    pub preview: String,
}

fn pending_bot_preview(message: &ChatMessage) -> String {
    let text = message.content.trim().replace('\n', " ");
    if !text.is_empty() {
        return truncate(&text, 88);
    }
    message
        .attachments
        .as_ref()
        .map(|items| {
            items
                .iter()
                .map(|attachment| attachment.name.clone())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

/// User messages in a Bot chat that do not have their reply yet. New
/// assistant replies link back through `replyTo`; legacy replies (or a
/// cancelled/failed boundary without a link) close all earlier unmatched
/// questions.
pub fn pending_bot_messages(messages: &[ChatMessage]) -> Vec<PendingBotMessage> {
    let mut pending: Vec<PendingBotMessage> = Vec::new();
    for message in messages {
        match message.role.as_str() {
            "user" => pending.push(PendingBotMessage {
                id: message.id.clone(),
                preview: pending_bot_preview(message),
            }),
            "assistant" => {
                if let Some(reply_to) = message.reply_to.as_deref() {
                    pending.retain(|item| item.id != reply_to);
                } else {
                    pending.clear();
                }
            }
            _ => {}
        }
    }
    pending
}

pub fn thread_row_keys(message_ids: &[String], has_draft: bool) -> Vec<ThreadRowKey> {
    let mut keys: Vec<ThreadRowKey> = message_ids
        .iter()
        .map(|id| ThreadRowKey::Message(id.clone()))
        .collect();
    if has_draft {
        keys.push(ThreadRowKey::Draft);
    }
    keys
}

/// Convenience for tests and views: group config values that travel with a
/// send into one bundle.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SendContext {
    pub profile_id: String,
    pub overrides: Option<ConfigOverrides>,
}

/// Builds the send context from picker state and the effective meta,
/// mirroring the legacy `current_overrides`.
pub fn send_context(
    profile_id: &str,
    meta: Option<&SessionMeta>,
    pending_model_id: Option<&str>,
    pending_weight_id: Option<&str>,
    pending_fast: Option<bool>,
) -> SendContext {
    SendContext {
        profile_id: profile_id.to_string(),
        overrides: config_overrides_for(meta, pending_model_id, pending_weight_id, pending_fast),
    }
}
/// Legacy "model changed mid-session" hint: a different selected profile
/// than the one the persisted target meta belongs to means the next prompt
/// starts a fresh session (the core enforces this via SessionBinding).
pub fn persisted_target_meta(
    data: &AppData,
    mode: crate::features::chat::ChatMode,
    target_id: &str,
) -> (Option<String>, Option<SessionMeta>) {
    match mode {
        crate::features::chat::ChatMode::Conversation => data
            .conversations
            .iter()
            .find(|conversation| conversation.id == target_id)
            .map(|conversation| {
                (
                    Some(conversation.model_id.clone()),
                    conversation.meta.clone(),
                )
            })
            .unwrap_or((None, None)),
        crate::features::chat::ChatMode::BotChat => {
            let model_id = data
                .bots
                .iter()
                .find(|bot| bot.id == target_id)
                .map(|bot| bot.model_id.clone());
            let meta = data
                .bot_chats
                .get(target_id)
                .and_then(|thread| thread.meta.clone());
            (model_id, meta)
        }
        crate::features::chat::ChatMode::Task => data
            .tasks
            .iter()
            .find(|task| task.id == target_id)
            .map(|task| (Some(task.model_id.clone()), task.meta.clone()))
            .unwrap_or((None, None)),
    }
}

/// The profile a target's persisted session actually used. Session meta is
/// authoritative over the target's legacy model id, so a stale `modelId`
/// cannot make the picker show a different agent than the thread ran with.
pub fn persisted_target_profile_id(
    data: &AppData,
    mode: crate::features::chat::ChatMode,
    target_id: &str,
) -> Option<String> {
    let (model_id, meta) = persisted_target_meta(data, mode, target_id);
    meta.and_then(|meta| meta.profile_id)
        .filter(|id| !id.trim().is_empty())
        .or(model_id)
        .filter(|id| !id.trim().is_empty())
}

/// Legacy display grouping of weight presets for known catalog values.
pub fn weight_preset_keys() -> &'static [&'static str] {
    &[
        "picker.balanced",
        "picker.deep",
        "picker.fast",
        "picker.defaultCode",
        "picker.quickCode",
        "picker.general",
        "picker.codeTools",
        "picker.refactor",
        "picker.simple",
        "picker.complex",
        "picker.response",
        "picker.frequent",
        "picker.long",
        "picker.highThroughput",
        "picker.light",
        "picker.highspeed",
        "picker.quick",
        "picker.latest",
        "picker.thinking",
        "picker.longTask",
    ]
}

/// Translates a catalog weight name when it matches a known preset label
/// (the catalogs report the agent's native names, often Chinese).
pub fn translate_known_weight(locale: crate::state::i18n::Locale, value: &str) -> String {
    use crate::state::i18n::{translate, Locale};
    for key in weight_preset_keys() {
        if translate(Locale::ZhCn, key, &[]) == value {
            return translate(locale, key, &[]);
        }
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nookmoor_core::models::{
        Bot, BotChatThread, Conversation, PermissionRequestInfo, PlanEntry, Task,
    };
    use serde_json::json;

    fn sample_meta() -> SessionMeta {
        SessionMeta {
            config_options: Some(json!([
                {
                    "id": "model",
                    "name": "模型",
                    "category": "model",
                    "type": "select",
                    "currentValue": "demo-2.5",
                    "options": [
                        {"value": "demo-2.5", "name": "OpenCode 标准", "description": "均衡"},
                        {"value": "demo-2.5-pro", "name": "OpenCode 增强"}
                    ]
                },
                {
                    "id": "effort",
                    "name": "Effort",
                    "category": "thought_level",
                    "type": "select",
                    "currentValue": "default",
                    "options": [
                        {"value": "low", "name": "Low"},
                        {"value": "high", "name": "High"},
                        {"value": "default", "name": "Default"}
                    ]
                },
                {
                    "id": "mode",
                    "name": "Working mode",
                    "category": "mode",
                    "type": "select",
                    "currentValue": "balanced",
                    "options": [{"value": "balanced", "name": "Balanced"}]
                }
            ])),
            ..Default::default()
        }
    }

    /* ------------------------------- composer ------------------------------ */

    #[test]
    fn submit_rules_require_text_or_attachments_and_ready_state() {
        let attachment = Attachment {
            id: "att_1".into(),
            name: "shot.png".into(),
            mime: "image/png".into(),
            size: 128,
            kind: "image".into(),
            ..Default::default()
        };
        assert!(!can_send(false, "profile_opencode", 0, "   \n", &[]));
        assert!(!can_send(false, "", 0, "hello", &[]));
        assert!(!can_send(true, "profile_opencode", 0, "hello", &[]));
        assert!(!can_send(false, "profile_opencode", 1, "hello", &[]));
        assert!(can_send(false, "profile_opencode", 0, "hello", &[]));
        assert!(can_send(false, "profile_opencode", 0, "   ", &[attachment]));
    }

    #[test]
    fn converts_between_utf16_and_byte_offsets() {
        let text = "a😀かなb";
        // Byte offsets: a=0..1, 😀=1..5, か=5..8, な=8..11, b=11..12
        assert_eq!(byte_offset_to_utf16(text, 0), 0);
        assert_eq!(byte_offset_to_utf16(text, 1), 1);
        assert_eq!(byte_offset_to_utf16(text, 5), 3);
        assert_eq!(byte_offset_to_utf16(text, 12), 6);
        assert_eq!(utf16_offset_to_byte(text, 0), 0);
        assert_eq!(utf16_offset_to_byte(text, 1), 1);
        assert_eq!(utf16_offset_to_byte(text, 3), 5);
        assert_eq!(utf16_offset_to_byte(text, 6), 12);
        // Beyond the end clamps to the end boundary.
        assert_eq!(utf16_offset_to_byte(text, 99), 12);
    }

    #[test]
    fn shift_enter_continues_lists_and_quotes() {
        // The platform already inserted "\n" at the caret.
        let value = "1. 第一项\n";
        let result = shift_enter_continuation(value, value.len()).expect("continues");
        assert_eq!(result.value, "1. 第一项\n2. ");
        assert_eq!(result.selection_start, result.value.len());

        let value = "- 要点\n";
        let result = shift_enter_continuation(value, value.len()).expect("continues");
        assert_eq!(result.value, "- 要点\n- ");

        let value = "> 引用\n";
        let result = shift_enter_continuation(value, value.len()).expect("continues");
        assert_eq!(result.value, "> 引用\n> ");

        // Shift+Enter on an empty item exits the list: the dangling marker
        // and the platform newline are both consumed.
        let value = "1. 第一项\n2. \n";
        let result = shift_enter_continuation(value, value.len()).expect("exits list");
        assert_eq!(result.value, "1. 第一项\n");
        assert_eq!(result.selection_start, result.value.len());

        // Plain lines are left alone.
        assert!(shift_enter_continuation("普通文本\n", "普通文本\n".len()).is_none());
        // No newline before the caret.
        assert!(shift_enter_continuation("普通文本", "普通文本".len()).is_none());
    }

    /* ----------------------------- model picker ---------------------------- */

    #[test]
    fn reads_model_and_weight_choices_without_mode() {
        let meta = sample_meta();
        let models = get_model_choices(Some(&meta));
        assert_eq!(models.current.as_deref(), Some("demo-2.5"));
        assert_eq!(models.options.len(), 2);
        assert_eq!(
            get_model_name(Some(&meta), None).as_deref(),
            Some("OpenCode 标准")
        );
        assert_eq!(
            get_model_name(Some(&meta), Some("demo-2.5-pro")).as_deref(),
            Some("OpenCode 增强")
        );

        let weights = get_weight_choices(Some(&meta)).expect("weight choices");
        assert_eq!(weights.id, "effort");
        assert_eq!(weights.name, "Effort");
        assert_eq!(weights.current.as_deref(), Some("default"));
        assert_eq!(
            weights
                .options
                .iter()
                .map(|option| option.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Low", "High", "Default"]
        );
        assert_eq!(
            get_weight_name(Some(&meta), None).as_deref(),
            Some("Default")
        );
    }

    #[test]
    fn reads_fast_mode_and_builds_fast_overrides() {
        let meta = SessionMeta {
            config_options: Some(json!([
                {
                    "id": "model",
                    "name": "Model",
                    "category": "model",
                    "type": "select",
                    "currentValue": "demo-2.5",
                    "options": [{"value": "demo-2.5", "name": "Demo 2.5"}]
                },
                {
                    "id": "effort",
                    "name": "Effort",
                    "category": "thought_level",
                    "type": "select",
                    "currentValue": "medium",
                    "options": [{"value": "low", "name": "Low"}, {"value": "high", "name": "High"}]
                },
                {
                    "id": "fast-mode",
                    "name": "Speed",
                    "category": "speed",
                    "type": "select",
                    "currentValue": "off",
                    "options": [{"value": "off", "name": "Standard"}, {"value": "fast", "name": "Fast"}]
                }
            ])),
            ..Default::default()
        };
        let fast = get_fast_mode_choices(Some(&meta)).expect("fast mode");
        assert_eq!(fast.id, "fast-mode");
        assert_eq!(fast.on_value, "fast");
        assert_eq!(fast.off_value.as_deref(), Some("off"));
        assert!(!fast_is_on(&fast, None));
        assert!(fast_is_on(&fast, Some(true)));
        let on = config_overrides_for(Some(&meta), None, None, Some(true)).expect("overrides");
        assert_eq!(on.get("fast-mode"), Some(&json!("fast")));
        let off = config_overrides_for(Some(&meta), None, None, Some(false)).expect("overrides");
        assert_eq!(off.get("fast-mode"), Some(&json!("off")));

        // Demo-style mode option containing a fast value is recognized too.
        let mode_meta = SessionMeta {
            config_options: Some(json!([{
                "id": "mode",
                "name": "Working mode",
                "category": "mode",
                "type": "select",
                "currentValue": "balanced",
                "options": [
                    {"value": "balanced", "name": "均衡"},
                    {"value": "deep", "name": "深度"},
                    {"value": "fast", "name": "快速"}
                ]
            }])),
            ..Default::default()
        };
        let mode_fast = get_fast_mode_choices(Some(&mode_meta)).expect("mode fast");
        assert_eq!(mode_fast.id, "mode");
        assert_eq!(mode_fast.off_value.as_deref(), Some("balanced"));
        assert!(get_fast_mode_choices(Some(&sample_meta())).is_none());
    }

    #[test]
    fn builds_config_overrides_for_model_and_valid_weight_only() {
        let meta = sample_meta();
        let overrides =
            config_overrides_for(Some(&meta), None, Some("high"), None).expect("overrides");
        assert_eq!(overrides.get("model"), Some(&json!("demo-2.5")));
        assert_eq!(overrides.get("effort"), Some(&json!("high")));
        let invalid = config_overrides_for(Some(&meta), None, Some("missing"), None)
            .expect("model still present");
        assert_eq!(invalid.get("model"), Some(&json!("demo-2.5")));
        assert!(!invalid.contains_key("effort"));
        assert!(config_overrides_for(None, None, None, None).is_none());
    }

    #[test]
    fn checks_catalog_staleness() {
        let now = DateTime::parse_from_rfc3339("2026-12-23T10:00:00Z")
            .map(|date| date.timestamp_millis())
            .unwrap_or_default();
        let mut profile = AgentProfile {
            cached_meta: Some(sample_meta()),
            cached_meta_updated_at: Some("2026-12-23T09:00:00Z".into()),
            ..Default::default()
        };
        assert!(!is_profile_catalog_stale(&profile, now));
        profile.cached_meta_updated_at = Some("2026-12-22T09:00:00Z".into());
        assert!(is_profile_catalog_stale(&profile, now));
        profile.cached_meta = None;
        assert!(is_profile_catalog_stale(&profile, now));
    }

    #[test]
    fn infers_caret_from_single_edits() {
        assert_eq!(infer_edit_caret("hello", "hello @"), 7);
        assert_eq!(infer_edit_caret("看看", "看看@"), 7);
        assert_eq!(infer_edit_caret("看看@", "看看@a"), 8);
        assert_eq!(infer_edit_caret("看看@a", "看看@"), 7);
        assert_eq!(infer_edit_caret("ab", "aXb"), 2);
    }

    #[test]
    fn shortens_agent_prefix_from_model_labels() {
        assert_eq!(shorten_model_label("OpenCode", "OpenCode 标准"), "标准");
        assert_eq!(
            shorten_model_label("Claude Code", "Claude Sonnet 4.5"),
            "Sonnet 4.5"
        );
        assert_eq!(shorten_model_label("Codex", "Codex"), "Codex");
        assert_eq!(
            shorten_model_label("Kimi Code", "Kimi Code K3.1 Pro"),
            "K3.1 Pro"
        );
    }

    #[test]
    fn resolves_effective_meta_with_fallbacks() {
        let profile = AgentProfile {
            id: "p1".into(),
            cached_meta: Some(sample_meta()),
            ..Default::default()
        };
        // Draft meta wins.
        let draft = SessionMeta {
            agent_name: Some("Live".into()),
            ..Default::default()
        };
        let resolved = resolve_meta(
            Some(&draft),
            Some("p1"),
            Some(&sample_meta()),
            Some(&profile),
        );
        assert_eq!(
            resolved.and_then(|meta| meta.agent_name),
            Some("Live".into())
        );
        // A persisted meta for another profile is ignored: the cached
        // catalog of the selected profile wins.
        let resolved = resolve_meta(None, Some("other"), Some(&sample_meta()), Some(&profile));
        assert_eq!(
            resolved
                .as_ref()
                .and_then(|meta| meta.config_options.clone())
                .and_then(|options| options[0].get("id").cloned()),
            Some(json!("model"))
        );
        // Falls back to the cached catalog for the selected profile.
        let resolved = resolve_meta(None, None, None, Some(&profile));
        assert_eq!(
            resolved
                .as_ref()
                .and_then(|meta| meta.config_options.clone())
                .and_then(|options| options[0].get("id").cloned()),
            Some(json!("model"))
        );
        // A live draft from another agent must not leak its models into the
        // selected agent's picker.
        let other_live = SessionMeta {
            profile_id: Some("p2".into()),
            agent_name: Some("Other".into()),
            ..Default::default()
        };
        let resolved = resolve_meta(Some(&other_live), None, None, Some(&profile));
        assert_eq!(
            resolved.as_ref().and_then(|meta| meta.agent_name.clone()),
            None
        );
    }

    #[test]
    fn persisted_profile_prefers_session_meta_over_stale_model_id() {
        let mut data = AppData::default();
        data.bots.push(Bot {
            id: "bot_1".into(),
            name: "Forge".into(),
            role: String::new(),
            avatar: String::new(),
            accent: "lime".into(),
            project_path: String::new(),
            protocol: String::new(),
            model_id: "profile_codex".into(),
            tags: Vec::new(),
            created_at: String::new(),
            updated_at: String::new(),
        });
        data.bot_chats.insert(
            "bot_1".into(),
            BotChatThread {
                messages: Vec::new(),
                meta: Some(SessionMeta {
                    profile_id: Some("profile_opencode_go".into()),
                    ..Default::default()
                }),
                updated_at: String::new(),
            },
        );
        assert_eq!(
            persisted_target_profile_id(&data, crate::features::chat::ChatMode::BotChat, "bot_1")
                .as_deref(),
            Some("profile_opencode_go")
        );
        data.bot_chats.get_mut("bot_1").unwrap().meta = None;
        assert_eq!(
            persisted_target_profile_id(&data, crate::features::chat::ChatMode::BotChat, "bot_1")
                .as_deref(),
            Some("profile_codex")
        );
    }

    /* --------------------------------- quota ------------------------------- */

    fn meter(
        used_percent: Option<f64>,
        used: Option<f64>,
        limit: Option<f64>,
        resets_at: Option<&str>,
    ) -> QuotaMeter {
        QuotaMeter {
            meter_id: "m".into(),
            label: None,
            used_percent,
            used,
            limit,
            remaining: None,
            unit: None,
            window: Some("PT5H".into()),
            resets_at: resets_at.map(str::to_string),
            status: None,
        }
    }

    #[test]
    fn computes_percentages_and_picks_the_lowest_remaining_meter() {
        let now = parse_time_ms("2026-12-23T10:00:00Z").unwrap_or_default();
        let pools = vec![QuotaPool {
            pool_id: "pool".into(),
            label: None,
            description: None,
            url: None,
            state: Some("available".into()),
            meters: vec![
                meter(Some(24.0), None, None, None),
                meter(None, Some(3.0), Some(4.0), None),
            ],
        }];
        let summary = lowest_remaining_meter(&pools, now).expect("summary");
        assert_eq!(summary.percent, 25);
        assert_eq!(summary.tone, QuotaTone::Ok);
    }

    #[test]
    fn picks_tones_with_long_reset_warning() {
        let now = parse_time_ms("2026-12-23T10:00:00Z").unwrap_or_default();
        let normal = meter(Some(24.0), None, None, Some("2026-12-23T12:00:00Z"));
        assert_eq!(
            quota_meter_tone(&normal, Some("available"), Some(76.0), now),
            QuotaTone::Ok
        );
        let low_short = meter(Some(80.0), None, None, Some("2026-12-23T12:00:00Z"));
        assert_eq!(
            quota_meter_tone(&low_short, Some("available"), Some(20.0), now),
            QuotaTone::Ok
        );
        let low_long = meter(Some(80.0), None, None, Some("2026-12-26T12:00:00Z"));
        assert_eq!(
            quota_meter_tone(&low_long, Some("available"), Some(20.0), now),
            QuotaTone::Warning
        );
        let exhausted = meter(Some(100.0), None, None, None);
        assert_eq!(
            quota_meter_tone(&exhausted, Some("available"), Some(0.0), now),
            QuotaTone::Exceeded
        );
    }

    #[test]
    fn detects_stale_quota_cache() {
        let now = parse_time_ms("2026-12-23T10:00:00Z").unwrap_or_default();
        assert!(is_quota_stale(None, now));
        assert!(!is_quota_stale(Some("2026-12-23T09:58:00Z"), now));
        assert!(is_quota_stale(Some("2026-12-23T09:54:00Z"), now));
    }

    /* ------------------------------- attachments --------------------------- */

    fn attachment(id: &str, name: &str, mime: &str, kind: &str, size: u64) -> Attachment {
        Attachment {
            id: id.into(),
            name: name.into(),
            path: None,
            mime: mime.into(),
            size,
            kind: kind.into(),
            data_url: None,
            text: None,
        }
    }

    #[test]
    fn uses_attachment_and_image_limits() {
        assert_eq!(MAX_ATTACHMENTS, 8);
        assert_eq!(MAX_IMAGE_BYTES, 8 * 1024 * 1024);
        let mut list: Vec<Attachment> = Vec::new();
        let overflow = append_attachments(
            &mut list,
            (0..10)
                .map(|index| attachment(&index.to_string(), "a.txt", "text/plain", "text", 1))
                .collect(),
        );
        assert_eq!(list.len(), 8);
        assert_eq!(overflow.len(), 2);
    }

    #[test]
    fn detects_images_and_separates_invalid_ones() {
        assert!(is_image_candidate("screenshot", Some("image/png")));
        assert!(is_image_candidate(
            "photo.JPG",
            Some("application/octet-stream")
        ));
        assert!(is_image_candidate("favicon.ico", None));
        assert!(!is_image_candidate("notes.md", Some("text/markdown")));

        let small = attachment("small", "small.png", "image/png", "image", MAX_IMAGE_BYTES);
        let huge = attachment("huge", "huge.png", "image/png", "file", MAX_IMAGE_BYTES + 1);
        let empty = attachment("empty", "empty.png", "image/png", "image", 0);
        let doc = attachment("doc", "notes.txt", "text/plain", "text", 10);
        let result = validate_incoming_images(vec![small, huge, empty, doc]);
        assert_eq!(
            result
                .accepted
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["small", "doc"]
        );
        assert_eq!(
            result
                .oversized
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["huge"]
        );
        assert_eq!(
            result
                .empty
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["empty"]
        );
    }

    #[test]
    fn prepares_and_decodes_clipboard_images() {
        let image = prepare_clipboard_image("image/png", &[137, 80, 78, 71]).expect("image");
        assert_eq!(image.kind, "image");
        assert!(image
            .data_url
            .as_deref()
            .unwrap_or("")
            .starts_with("data:image/png;base64,"));
        let (mime, bytes) =
            decode_data_url_image(image.data_url.as_deref().unwrap_or("")).expect("decoded");
        assert_eq!(mime, "image/png");
        assert_eq!(bytes, vec![137, 80, 78, 71]);
        match prepare_clipboard_image("image/png", &[]) {
            Err(ClipboardImageError::Empty { .. }) => {}
            other => panic!("expected an empty-image error, got {other:?}"),
        }
        let big = vec![7u8; (MAX_IMAGE_BYTES + 1) as usize];
        match prepare_clipboard_image("image/png", &big) {
            Err(ClipboardImageError::TooLarge { .. }) => {}
            other => panic!("expected a too-large error, got {other:?}"),
        }
    }

    #[test]
    fn classifies_previewable_attachment_images() {
        let dir = tempfile::tempdir().expect("temp dir");
        let pixel = dir.path().join("pixel.png");
        std::fs::write(&pixel, [137u8, 80, 78, 71]).unwrap();
        let with_path = Attachment {
            id: "a".into(),
            kind: "image".into(),
            path: Some(pixel.to_string_lossy().to_string()),
            data_url: None,
            ..Default::default()
        };
        assert_eq!(
            image_source_for_attachment(&with_path).as_deref(),
            Some(pixel.to_string_lossy().to_string().as_str())
        );
        let with_data = Attachment {
            id: "b".into(),
            kind: "image".into(),
            path: None,
            data_url: Some("data:image/gif;base64,AAAA".into()),
            ..Default::default()
        };
        assert_eq!(
            image_source_for_attachment(&with_data).as_deref(),
            Some("data:image/gif;base64,AAAA")
        );
        let text = Attachment {
            id: "c".into(),
            kind: "text".into(),
            ..Default::default()
        };
        assert!(image_source_for_attachment(&text).is_none());
    }

    /* ------------------------------- permission ---------------------------- */

    #[test]
    fn extracts_permission_tool_fields_and_primary_option() {
        let request = PermissionRequestInfo {
            request_id: "req_1".into(),
            tool_call: json!({
                "title": "修改 src/a.tsx",
                "kind": "edit",
                "rawInput": {"path": "src/a.tsx"},
                "locations": [{"path": "src/a.tsx"}, {"path": "src/b.tsx"}]
            }),
            options: json!([
                {"optionId": "allow_always", "name": "总是允许", "kind": "allow_always"},
                {"optionId": "allow_once", "name": "允许一次", "kind": "allow_once"},
                {"optionId": "reject_once", "name": "拒绝", "kind": "reject_once"}
            ]),
            created_at: String::new(),
        };
        let (title, kind, raw_input, locations) = permission_tool_fields(&request);
        assert_eq!(title, "修改 src/a.tsx");
        assert_eq!(kind, "edit");
        assert_eq!(raw_input, Some(json!({"path": "src/a.tsx"})));
        assert_eq!(locations, vec!["src/a.tsx", "src/b.tsx"]);
        assert_eq!(
            primary_permission_option(&request.options).as_deref(),
            Some("allow_once")
        );

        let allows_only = json!([
            {"optionId": "allow_always", "name": "总是允许", "kind": "allow_always"},
            {"optionId": "reject_once", "name": "拒绝", "kind": "reject_once"}
        ]);
        assert_eq!(
            primary_permission_option(&allows_only).as_deref(),
            Some("allow_always")
        );
        assert!(primary_permission_option(&json!([])).is_none());
    }

    #[test]
    fn summarizes_commands_from_raw_inputs() {
        assert_eq!(
            command_summary(Some(&json!("cargo build"))).as_deref(),
            Some("cargo build")
        );
        assert_eq!(
            command_summary(Some(&json!({"command": "npm", "args": ["run", "build"]}))).as_deref(),
            Some("npm run build")
        );
        assert_eq!(
            command_summary(Some(&json!({"command": ["git", "status"]}))).as_deref(),
            Some("git status")
        );
        assert_eq!(command_summary(Some(&json!("  "))), None);
        assert_eq!(command_summary(None), None);
        assert_eq!(
            extra_input_summary(Some(&json!({"patch": "diff --git a b"})), false).as_deref(),
            Some("diff --git a b")
        );
        assert_eq!(
            extra_input_summary(Some(&json!({"patch": "x"})), true),
            None
        );
    }

    /* -------------------------------- messages ----------------------------- */

    #[test]
    fn reports_plan_progress_and_formats_tokens() {
        let plan = vec![
            PlanEntry {
                content: "第一步".into(),
                priority: None,
                status: "completed".into(),
            },
            PlanEntry {
                content: "第二步".into(),
                priority: None,
                status: "in_progress".into(),
            },
        ];
        assert_eq!(reported_progress(&plan), (1, 2, Some("第二步".into())));
        assert_eq!(
            format_tokens(Some(&json!({"totalTokens": 2_400_000}))).as_deref(),
            Some("2.4M tokens")
        );
        assert_eq!(
            format_tokens(Some(&json!({"inputTokens": 500.0, "outputTokens": 800.0}))).as_deref(),
            Some("1.3k tokens")
        );
        assert_eq!(format_tokens(Some(&json!({}))), None);
        assert_eq!(
            location_paths(Some(&json!([{"path": "a.ts"}, {"other": 1}]))),
            vec!["a.ts"]
        );
    }

    #[test]
    fn merges_history_and_draft_into_thread_rows() {
        let keys = thread_row_keys(&["m1".into(), "m2".into()], true);
        assert_eq!(
            keys,
            vec![
                ThreadRowKey::Message("m1".into()),
                ThreadRowKey::Message("m2".into()),
                ThreadRowKey::Draft
            ]
        );
        assert_eq!(
            thread_row_keys(&["m1".into()], false),
            vec![ThreadRowKey::Message("m1".into())]
        );
    }

    #[test]
    fn reads_persisted_target_meta_for_each_mode() {
        let mut data = AppData::default();
        data.conversations.push(Conversation {
            id: "conv_1".into(),
            model_id: "p1".into(),
            meta: Some(sample_meta()),
            ..Default::default()
        });
        data.tasks.push(Task {
            id: "task_1".into(),
            model_id: "p2".into(),
            ..Default::default()
        });
        let (model, meta) = persisted_target_meta(
            &data,
            crate::features::chat::ChatMode::Conversation,
            "conv_1",
        );
        assert_eq!(model.as_deref(), Some("p1"));
        assert!(meta.is_some());
        let (model, _) =
            persisted_target_meta(&data, crate::features::chat::ChatMode::Task, "task_1");
        assert_eq!(model.as_deref(), Some("p2"));
        let (model, _) =
            persisted_target_meta(&data, crate::features::chat::ChatMode::BotChat, "missing");
        assert!(model.is_none());
    }
    #[test]
    fn pending_bot_messages_follow_reply_links() {
        let user = |id: &str, text: &str| ChatMessage {
            id: id.into(),
            role: "user".into(),
            content: text.into(),
            ..Default::default()
        };
        let reply = |id: &str, reply_to: Option<&str>| ChatMessage {
            id: id.into(),
            role: "assistant".into(),
            content: "ok".into(),
            reply_to: reply_to.map(str::to_string),
            ..Default::default()
        };
        let messages = vec![
            user("u1", "one"),
            user("u2", "two"),
            user("u3", "three"),
            reply("a1", Some("u1")),
        ];
        let pending = pending_bot_messages(&messages);
        assert_eq!(
            pending.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            vec!["u2", "u3"]
        );
        assert_eq!(
            pending
                .iter()
                .map(|m| m.preview.as_str())
                .collect::<Vec<_>>(),
            vec!["two", "three"]
        );
        let all_done = vec![
            user("u1", "one"),
            user("u2", "two"),
            reply("a1", Some("u1")),
            reply("a2", Some("u2")),
        ];
        assert!(pending_bot_messages(&all_done).is_empty());
        // Legacy replies without a reply link close earlier unmatched asks.
        let legacy = vec![user("u1", "one"), user("u2", "two"), reply("a1", None)];
        assert!(pending_bot_messages(&legacy).is_empty());
    }

    #[test]
    fn parse_bot_tags_dedupes_and_trims() {
        assert_eq!(
            crate::features::bots::form::parse_bot_tags(" Frontend, research，前端；#frontend "),
            vec![
                "Frontend".to_string(),
                "research".to_string(),
                "前端".to_string()
            ]
        );
    }
}
