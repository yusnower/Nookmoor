//! Read-only projections of cached model catalogs, account quotas and local usage.
use crate::models::{AgentProfile, AppData, ProfileQuota, QuotaMeter, SessionMeta};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

fn timestamp_ms(value: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|dt| dt.timestamp_millis())
}

fn choices(meta: &SessionMeta) -> Vec<Value> {
    fn append<'a>(
        entries: &'a [Value],
        legacy: bool,
        seen: &mut HashSet<&'a str>,
        result: &mut Vec<Value>,
    ) {
        for entry in entries {
            if !legacy {
                if let Some(group) = entry["options"].as_array() {
                    append(group, false, seen, result);
                    continue;
                }
            }
            let id = if legacy {
                entry["modelId"].as_str().or_else(|| entry["id"].as_str())
            } else {
                entry["value"].as_str()
            };
            let Some(id) = id.filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            if seen.insert(id) {
                let name = entry["name"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(id);
                result.push(json!({"id":id,"name":name}));
            }
        }
    }

    let mut seen = HashSet::new();
    let mut models = Vec::new();
    if let Some(Value::Array(options)) = &meta.config_options {
        for option in options {
            if (option["category"] == "model" || option["id"] == "model")
                && (option["type"].is_null() || option["type"] == "select")
            {
                if let Some(entries) = option["options"].as_array() {
                    append(entries, false, &mut seen, &mut models);
                }
            }
        }
    }
    if models.is_empty() {
        if let Some(entries) = meta
            .models
            .as_ref()
            .and_then(|v| v["availableModels"].as_array())
        {
            append(entries, true, &mut seen, &mut models);
        }
    }
    models
}

pub(super) fn list_models(data: &AppData) -> Value {
    let now = Utc::now().timestamp_millis();
    let profiles: Vec<_> = data
        .profiles
        .iter()
        .filter(|p| p.enabled)
        .map(|profile| {
            let models = profile
                .cached_meta
                .as_ref()
                .map(choices)
                .unwrap_or_default();
            let updated = profile.cached_meta_updated_at.as_deref();
            let status = if models.is_empty() {
                "missing"
            } else if updated
                .and_then(timestamp_ms)
                .is_some_and(|at| now - at < DAY)
            {
                "cached"
            } else {
                "stale"
            };
            json!({"id":profile.id, "name":profile.name, "models":models,
               "cacheStatus":status,"cachedMetaUpdatedAt":updated})
        })
        .collect();
    json!({"profiles":profiles})
}

// Same precedence and clamping as meterRemainingPercent in src/lib/usage.ts.
fn remaining_percent(meter: &QuotaMeter) -> Option<f64> {
    let used_percent = meter.used_percent.filter(|p| p.is_finite()).or_else(|| {
        let limit = meter.limit.filter(|n| *n > 0.0 && n.is_finite())?;
        let used = meter
            .used
            .or_else(|| meter.remaining.map(|left| limit - left))?;
        Some(used / limit * 100.0)
    })?;
    used_percent
        .is_finite()
        .then(|| (100.0 - used_percent).clamp(0.0, 100.0))
}

fn quota_view(quota: &ProfileQuota) -> Value {
    let pools: Vec<_> = quota
        .pools
        .iter()
        .map(|pool| {
            let meters: Vec<_> = pool.meters.iter().map(|meter| json!({
            "meterId":meter.meter_id, "label":meter.label, "window":meter.window,
            "status":meter.status, "unit":meter.unit, "used":meter.used,
            "limit":meter.limit, "remaining":meter.remaining, "resetsAt":meter.resets_at,
            "remainingPercent":remaining_percent(meter)
        })).collect();
            json!({"poolId":pool.pool_id,"label":pool.label,"state":pool.state,"meters":meters})
        })
        .collect();
    json!({"updatedAt":quota.updated_at,"pools":pools})
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Totals {
    requests: u64,
    input_tokens: u64,
    output_tokens: u64,
    cached_read_tokens: u64,
    thought_tokens: u64,
    total_tokens: u64,
}

impl Totals {
    fn add(&mut self, usage: &Value) {
        let tokens = |key: &str| usage[key].as_u64().unwrap_or_default();
        let input = tokens("inputTokens");
        let output = tokens("outputTokens");
        let total = usage["totalTokens"]
            .as_u64()
            .unwrap_or_else(|| input.saturating_add(output));
        self.requests += 1;
        self.input_tokens = self.input_tokens.saturating_add(input);
        self.output_tokens = self.output_tokens.saturating_add(output);
        self.cached_read_tokens = self
            .cached_read_tokens
            .saturating_add(tokens("cachedReadTokens"));
        self.thought_tokens = self.thought_tokens.saturating_add(tokens("thoughtTokens"));
        self.total_tokens = self.total_tokens.saturating_add(total);
    }
}

#[derive(Default)]
struct Windows {
    last5h: Totals,
    last7d: Totals,
}

impl Windows {
    fn add(&mut self, usage: &Value, age: i64) {
        if age <= 5 * HOUR {
            self.last5h.add(usage);
        }
        self.last7d.add(usage);
    }
}

#[derive(Default)]
struct LocalUsage<'a> {
    totals: Windows,
    models: BTreeMap<&'a str, Windows>,
}

impl LocalUsage<'_> {
    fn view(&self) -> Value {
        let models: Vec<_> = self.models.iter().map(|(name, windows)| {
            json!({"modelName":name,"last5h":windows.last5h,"last7d":windows.last7d})
        }).collect();
        json!({"last5h":self.totals.last5h,"last7d":self.totals.last7d,"models":models})
    }
}

pub(super) fn get_usage(data: &AppData, filter: Option<&str>) -> Result<Value, String> {
    if filter.is_some_and(|id| id.trim().is_empty()) {
        return Err("profileId cannot be blank.".into());
    }
    let profiles: Vec<&AgentProfile> = data
        .profiles
        .iter()
        .filter(|p| p.enabled && filter.is_none_or(|id| id == p.id))
        .collect();
    if filter.is_some() && profiles.is_empty() {
        return Err("Enabled profile not found.".into());
    }
    let mut usage: HashMap<&str, LocalUsage> = profiles
        .iter()
        .map(|p| (p.id.as_str(), LocalUsage::default()))
        .collect();
    let mut unknown = LocalUsage::default();
    let now = Utc::now().timestamp_millis();
    // The task-level usage is a copy of the latest message. Count assistant messages only.
    let sources = data
        .conversations
        .iter()
        .map(|c| (c.model_id.as_str(), &c.messages))
        .chain(data.bot_chats.iter().map(|(bot_id, chat)| {
            let profile = data
                .bots
                .iter()
                .find(|b| &b.id == bot_id)
                .map(|b| b.model_id.as_str())
                .unwrap_or("");
            (profile, &chat.messages)
        }))
        .chain(
            data.tasks
                .iter()
                .map(|task| (task.model_id.as_str(), &task.messages)),
        );
    for (default_id, messages) in sources {
        for message in messages {
            if message.role != "assistant" {
                continue;
            }
            let Some(tokens) = message.usage.as_ref().filter(|value| value.is_object()) else {
                continue;
            };
            let Some(at) = timestamp_ms(&message.created_at) else {
                continue;
            };
            let age = now - at;
            if !(-5 * MINUTE..=7 * DAY).contains(&age) {
                continue;
            }
            let id = message.agent_id.as_deref().unwrap_or(default_id);
            let entry = match usage.get_mut(id) {
                Some(entry) => entry,
                None if filter.is_none() && !data.profiles.iter().any(|p| p.id == id) => {
                    &mut unknown
                }
                None => continue,
            };
            let model = message
                .model_name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .unwrap_or("unknown");
            entry.totals.add(tokens, age);
            entry.models.entry(model).or_default().add(tokens, age);
        }
    }
    let mut items: Vec<_> = profiles.iter().map(|profile| {
        let quota = data.profile_quotas.get(&profile.id).map(quota_view);
        json!({"id":profile.id, "name":profile.name, "accountQuota":quota, "localUsage":usage[profile.id.as_str()].view()})
    }).collect();
    if unknown.totals.last7d.requests > 0 {
        items.push(
            json!({"id":null,"name":"unknown","accountQuota":null,"localUsage":unknown.view()}),
        );
    }
    Ok(json!({"profiles":items}))
}
