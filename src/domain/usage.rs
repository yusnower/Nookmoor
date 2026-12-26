//! Usage and quota helpers ported from the legacy `src/lib/usage.ts`.
//!
//! `meter_percent` keeps the upstream "used percent" semantics; the settings
//! UI converts it to a clamped remaining percentage for display.

use crate::domain::format::parse_iso;
use crate::state::i18n::{translate, Locale};
use nookmoor_core::models::{AppData, QuotaMeter, QuotaPool};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UsageTotals {
    pub requests: u64,
    pub input_tokens: f64,
    pub output_tokens: f64,
    pub cached_read_tokens: f64,
    pub thought_tokens: f64,
    pub total_tokens: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProfileUsage {
    pub last_5h: UsageTotals,
    pub last_7d: UsageTotals,
}

#[derive(Clone, Copy, Debug)]
struct UsageInfo {
    input_tokens: Option<f64>,
    output_tokens: Option<f64>,
    cached_read_tokens: Option<f64>,
    thought_tokens: Option<f64>,
    total_tokens: Option<f64>,
}

impl UsageInfo {
    fn from_value(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        let number = |key: &str| object.get(key).and_then(Value::as_f64);
        Some(Self {
            input_tokens: number("inputTokens"),
            output_tokens: number("outputTokens"),
            cached_read_tokens: number("cachedReadTokens"),
            thought_tokens: number("thoughtTokens"),
            total_tokens: number("totalTokens"),
        })
    }
}

fn add_to_totals(totals: &mut UsageTotals, usage: &UsageInfo) {
    totals.requests += 1;
    totals.input_tokens += usage.input_tokens.unwrap_or(0.0);
    totals.output_tokens += usage.output_tokens.unwrap_or(0.0);
    totals.cached_read_tokens += usage.cached_read_tokens.unwrap_or(0.0);
    totals.thought_tokens += usage.thought_tokens.unwrap_or(0.0);
    totals.total_tokens += usage
        .total_tokens
        .unwrap_or_else(|| usage.input_tokens.unwrap_or(0.0) + usage.output_tokens.unwrap_or(0.0));
}

fn iso_ms(value: &str) -> Option<i64> {
    parse_iso(value).map(|date| date.timestamp_millis())
}

/// Aggregates locally stored assistant message usage per profile into the
/// 5-hour and 7-day windows, matching the legacy implementation.
pub fn collect_profile_usage(data: &AppData, profile_id: &str, now_ms: i64) -> ProfileUsage {
    let mut entries: Vec<(String, String, UsageInfo)> = Vec::new();

    for conversation in &data.conversations {
        for message in &conversation.messages {
            if message.role != "assistant" {
                continue;
            }
            let Some(usage) = message.usage.as_ref().and_then(UsageInfo::from_value) else {
                continue;
            };
            let agent = message
                .agent_id
                .clone()
                .unwrap_or_else(|| conversation.model_id.clone());
            entries.push((message.created_at.clone(), agent, usage));
        }
    }

    for (bot_id, thread) in &data.bot_chats {
        let bot = data.bots.iter().find(|bot| &bot.id == bot_id);
        for message in &thread.messages {
            if message.role != "assistant" {
                continue;
            }
            let Some(usage) = message.usage.as_ref().and_then(UsageInfo::from_value) else {
                continue;
            };
            let agent = message
                .agent_id
                .clone()
                .unwrap_or_else(|| bot.map(|bot| bot.model_id.clone()).unwrap_or_default());
            entries.push((message.created_at.clone(), agent, usage));
        }
    }

    for task in &data.tasks {
        for message in &task.messages {
            if message.role != "assistant" {
                continue;
            }
            let Some(usage) = message.usage.as_ref().and_then(UsageInfo::from_value) else {
                continue;
            };
            let agent = message
                .agent_id
                .clone()
                .unwrap_or_else(|| task.model_id.clone());
            entries.push((message.created_at.clone(), agent, usage));
        }
    }

    let five_hours = 5 * 60 * 60 * 1000_i64;
    let seven_days = 7 * 24 * 60 * 60 * 1000_i64;
    let mut last_5h = UsageTotals::default();
    let mut last_7d = UsageTotals::default();
    for (created_at, agent, usage) in entries {
        if agent != profile_id {
            continue;
        }
        let Some(timestamp) = iso_ms(&created_at) else {
            continue;
        };
        if timestamp > now_ms + 5 * 60 * 1000 {
            continue;
        }
        let age = now_ms - timestamp;
        if age <= seven_days {
            add_to_totals(&mut last_7d, &usage);
        }
        if age <= five_hours {
            add_to_totals(&mut last_5h, &usage);
        }
    }
    ProfileUsage { last_5h, last_7d }
}

fn format_max_fraction(value: f64, max_digits: usize) -> String {
    if !value.is_finite() {
        return "—".to_string();
    }
    if max_digits == 0 {
        return format!("{value:.0}");
    }
    let mut text = format!("{value:.*}", max_digits);
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    text
}

fn format_number(locale: Locale, value: f64, max_digits: usize) -> String {
    let text = format_max_fraction(value, max_digits);
    if locale == Locale::De || locale == Locale::Es || locale == Locale::PtBr {
        // Legacy Intl grouping uses a dot for de/es/pt-BR, comma for the rest.
        let (integer, fraction) = match text.split_once('.') {
            Some((integer, fraction)) => (integer, Some(fraction)),
            None => (text.as_str(), None),
        };
        let grouped = group_integer(integer, '.');
        match fraction {
            Some(fraction) => format!("{grouped},{fraction}"),
            None => grouped,
        }
    } else if locale == Locale::Fr {
        let (integer, fraction) = match text.split_once('.') {
            Some((integer, fraction)) => (integer, Some(fraction)),
            None => (text.as_str(), None),
        };
        let grouped = group_integer(integer, ' ');
        match fraction {
            Some(fraction) => format!("{grouped},{fraction}"),
            None => grouped,
        }
    } else {
        let negative = text.starts_with('-');
        let digits = text.trim_start_matches('-');
        let (integer, fraction) = match digits.split_once('.') {
            Some((integer, fraction)) => (integer, Some(fraction)),
            None => (digits, None),
        };
        let grouped = group_integer(integer, ',');
        let prefix = if negative { "-" } else { "" };
        match fraction {
            Some(fraction) => format!("{prefix}{grouped}.{fraction}"),
            None => format!("{prefix}{grouped}"),
        }
    }
}

fn group_integer(integer: &str, separator: char) -> String {
    let (sign, digits) = match integer.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", integer),
    };
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(separator);
        }
        out.push(ch);
    }
    format!("{sign}{out}")
}

/// Formats a value with at most `max_digits` fraction digits, trimming zeros.
pub fn format_decimal(locale: Locale, value: f64, digits: usize) -> String {
    format_number(locale, value, digits)
}

pub fn format_percent(locale: Locale, value: f64, max_digits: usize) -> String {
    format!("{}%", format_number(locale, value, max_digits))
}

/// Parses an ISO 8601 duration from ACP quota meters (`PT5H` / `P7D` / `P1M`)
/// into a compact localized label.
pub fn quota_window_label(locale: Locale, meter: &QuotaMeter) -> String {
    let window = meter
        .window
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .to_ascii_uppercase();
    if let Some(rest) = window.strip_prefix("PT") {
        if let Some(hours) = rest.strip_suffix('H').and_then(|n| n.parse::<i64>().ok()) {
            return translate(
                locale,
                "quota.hours",
                &[("count", &format_number(locale, hours as f64, 0))],
            );
        }
        if let Some(minutes) = rest.strip_suffix('M').and_then(|n| n.parse::<i64>().ok()) {
            return translate(
                locale,
                "quota.minutes",
                &[("count", &format_number(locale, minutes as f64, 0))],
            );
        }
    }
    if let Some(days) = window
        .strip_prefix('P')
        .and_then(|rest| rest.strip_suffix('D'))
        .and_then(|n| n.parse::<i64>().ok())
    {
        if days == 7 {
            return translate(locale, "quota.week", &[]);
        }
        return translate(
            locale,
            "quota.days",
            &[("count", &format_number(locale, days as f64, 0))],
        );
    }
    if window == "P1M" {
        return translate(locale, "quota.month", &[]);
    }
    meter
        .label
        .clone()
        .filter(|label| !label.trim().is_empty())
        .unwrap_or_else(|| meter.meter_id.clone())
}

/// Maps known Chinese/English meter labels onto the active locale.
pub fn meter_label(locale: Locale, value: &str) -> String {
    for key in ["quota.weekLimit", "quota.hourLimit", "quota.monthLimit"] {
        for source in [Locale::ZhCn, Locale::En] {
            if translate(source, key, &[]) == value {
                return translate(locale, key, &[]);
            }
        }
    }
    value.to_string()
}

/// Maps known preset descriptions onto the active locale.
pub fn profile_description(locale: Locale, value: &str) -> String {
    const KEYS: [&str; 9] = [
        "preset.opencode",
        "preset.codex",
        "preset.claude",
        "preset.gemini",
        "preset.kimi",
        "preset.minimax",
        "preset.antigravity",
        "preset.qwen",
        "preset.goose",
    ];
    for key in KEYS {
        for source in [Locale::ZhCn, Locale::En] {
            if translate(source, key, &[]) == value {
                return translate(locale, key, &[]);
            }
        }
    }
    value.to_string()
}

pub fn quota_meter_label(locale: Locale, meter: &QuotaMeter) -> String {
    match meter.label.as_deref().map(str::trim) {
        Some(label) if !label.is_empty() => meter_label(locale, label),
        _ => {
            let window = quota_window_label(locale, meter);
            if window.is_empty() {
                meter.meter_id.clone()
            } else {
                window
            }
        }
    }
}

/// Upstream "used percent" semantics.
pub fn meter_percent(meter: &QuotaMeter) -> Option<f64> {
    if let Some(value) = meter.used_percent {
        if value.is_finite() {
            return Some(value);
        }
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

/// Converts used percent semantics into a clamped remaining percentage.
pub fn meter_remaining_percent(meter: &QuotaMeter) -> Option<f64> {
    meter_remaining_percent_from(meter, meter_percent(meter))
}

pub fn meter_remaining_percent_from(meter: &QuotaMeter, used: Option<f64>) -> Option<f64> {
    let _ = meter;
    let used = used?;
    if !used.is_finite() {
        return None;
    }
    Some((100.0 - used).clamp(0.0, 100.0))
}

/// Formats a remaining percentage without showing non-zero values as 0%.
pub fn format_remaining_percent(locale: Locale, percent: f64) -> String {
    if !percent.is_finite() {
        return "—".to_string();
    }
    let clamped = percent.clamp(0.0, 100.0);
    if clamped > 0.0 && clamped < 0.5 {
        return format!("<{}", format_percent(locale, 1.0, 0));
    }
    format_percent(locale, clamped, 0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotaTone {
    Ok,
    Warning,
    Exceeded,
}

const LOW_REMAINING_PERCENT: f64 = 25.0;
const LONG_RESET_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;

fn reset_remaining_ms(iso: Option<&str>, now_ms: i64) -> Option<i64> {
    let iso = iso?;
    let at = iso_ms(iso)?;
    let diff = at - now_ms;
    (diff > 0).then_some(diff)
}

/// Keep upstream status authoritative; only add a warning for scarce quota
/// over a long reset window.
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
    let reset_ms = reset_remaining_ms(meter.resets_at.as_deref(), now_ms);
    if let Some(remaining) = remaining_percent {
        if remaining <= LOW_REMAINING_PERCENT
            && reset_ms.is_some_and(|ms| ms > LONG_RESET_WINDOW_MS)
        {
            return QuotaTone::Warning;
        }
    }
    QuotaTone::Ok
}

/// Simpler status tone used by the Settings usage rows.
pub fn quota_status_tone(meter: &QuotaMeter, pool: &QuotaPool) -> QuotaTone {
    if meter.status.as_deref() == Some("exceeded") || pool.state.as_deref() == Some("exhausted") {
        QuotaTone::Exceeded
    } else if meter.status.as_deref() == Some("warning") {
        QuotaTone::Warning
    } else {
        QuotaTone::Ok
    }
}

pub fn pool_state_label(locale: Locale, state: Option<&str>) -> String {
    match state {
        Some("available") => translate(locale, "quota.available", &[]),
        Some("exhausted") => translate(locale, "quota.exhausted", &[]),
        Some("unavailable") => translate(locale, "quota.unavailable", &[]),
        Some(other) if !other.is_empty() => other.to_string(),
        _ => translate(locale, "common.unknown", &[]),
    }
}

pub fn format_quota_number(locale: Locale, value: f64) -> String {
    let digits = if value.abs() >= 100.0 { 0 } else { 2 };
    format_number(locale, value, digits)
}

fn unit_suffix(meter: &QuotaMeter) -> String {
    match meter.unit.as_deref() {
        Some(unit) if !unit.is_empty() => format!(" {unit}"),
        _ => String::new(),
    }
}

pub fn format_quota_amount(locale: Locale, meter: &QuotaMeter) -> Option<String> {
    let unit = unit_suffix(meter);
    if let (Some(used), Some(limit)) = (meter.used, meter.limit) {
        return Some(format!(
            "{} / {}{}",
            format_quota_number(locale, used),
            format_quota_number(locale, limit),
            unit
        ));
    }
    if let Some(remaining) = meter.remaining {
        return Some(translate(
            locale,
            "quota.remaining",
            &[
                ("amount", &format_quota_number(locale, remaining)),
                ("unit", &unit),
            ],
        ));
    }
    if let Some(limit) = meter.limit {
        return Some(translate(
            locale,
            "quota.limit",
            &[
                ("amount", &format_quota_number(locale, limit)),
                ("unit", &unit),
            ],
        ));
    }
    None
}

/// Remaining amount text for meters that do not expose a percentage.
pub fn format_quota_remaining_amount(locale: Locale, meter: &QuotaMeter) -> Option<String> {
    let unit = unit_suffix(meter);
    if let Some(remaining) = meter.remaining {
        return Some(translate(
            locale,
            "quota.remaining",
            &[
                ("amount", &format_quota_number(locale, remaining)),
                ("unit", &unit),
            ],
        ));
    }
    if let (Some(used), Some(limit)) = (meter.used, meter.limit) {
        return Some(translate(
            locale,
            "quota.remaining",
            &[
                (
                    "amount",
                    &format_quota_number(locale, (limit - used).max(0.0)),
                ),
                ("unit", &unit),
            ],
        ));
    }
    format_quota_amount(locale, meter)
}

pub fn flatten_quota_meters(pools: &[QuotaPool]) -> Vec<(&QuotaPool, &QuotaMeter)> {
    let mut rows = Vec::new();
    for pool in pools {
        for meter in &pool.meters {
            rows.push((pool, meter));
        }
    }
    rows
}

/// One meter row ready for display: window label, muted reset text, the
/// right-aligned remaining value, a thin bar fraction and a status tone.
#[derive(Clone, Debug, PartialEq)]
pub struct QuotaDisplayMeter {
    pub window: String,
    pub reset: String,
    pub remaining: String,
    pub fraction: f32,
    pub tone: QuotaTone,
}

/// A pool's meters. `label` is set only when the profile has several
/// non-empty pools (for example Antigravity's Gemini and Claude+GPT limits),
/// so users can tell which limit each row belongs to without repeating the
/// single pool's name everywhere.
#[derive(Clone, Debug, PartialEq)]
pub struct QuotaDisplayGroup {
    pub label: Option<String>,
    pub meters: Vec<QuotaDisplayMeter>,
}

pub fn quota_display_groups(
    locale: Locale,
    pools: &[QuotaPool],
    now_ms: i64,
) -> Vec<QuotaDisplayGroup> {
    let non_empty: Vec<&QuotaPool> = pools
        .iter()
        .filter(|pool| !pool.meters.is_empty())
        .collect();
    let show_labels = non_empty.len() > 1;
    let mut slots = 8usize;
    let mut groups = Vec::new();
    for pool in non_empty {
        if slots == 0 {
            break;
        }
        let mut meters = Vec::new();
        for meter in pool.meters.iter().take(slots) {
            let percent = meter_remaining_percent(meter);
            let window = quota_window_label(locale, meter);
            let reset =
                format_reset_at(locale, meter.resets_at.as_deref(), now_ms).unwrap_or_default();
            let remaining = match percent {
                Some(percent) => translate(
                    locale,
                    "quota.remaining",
                    &[
                        ("amount", &format_remaining_percent(locale, percent)),
                        ("unit", ""),
                    ],
                ),
                None => {
                    format_quota_remaining_amount(locale, meter).unwrap_or_else(|| "—".to_string())
                }
            };
            let tone = quota_meter_tone(meter, pool.state.as_deref(), percent, now_ms);
            let fraction = percent
                .map(|value| (value / 100.0).clamp(0.0, 1.0) as f32)
                .unwrap_or(0.0);
            meters.push(QuotaDisplayMeter {
                window,
                reset,
                remaining,
                fraction,
                tone,
            });
            slots -= 1;
        }
        if !meters.is_empty() {
            let label = if show_labels {
                Some(
                    pool.label
                        .clone()
                        .filter(|label| !label.trim().is_empty())
                        .unwrap_or_else(|| pool.pool_id.clone()),
                )
            } else {
                None
            };
            groups.push(QuotaDisplayGroup { label, meters });
        }
    }
    groups
}

/// Legacy reset text used by the Settings usage page.
pub fn format_reset_at(locale: Locale, iso: Option<&str>, now_ms: i64) -> Option<String> {
    let iso = iso?;
    let at = iso_ms(iso)?;
    let diff = at - now_ms;
    if diff <= 0 {
        return Some(translate(locale, "quota.soon", &[]));
    }
    let total_minutes = (diff as f64 / 60_000.0).ceil() as i64;
    let count = |value: i64| format_number(locale, value as f64, 0);
    if total_minutes < 60 {
        return Some(translate(
            locale,
            "quota.resetMinutes",
            &[("count", &count(total_minutes))],
        ));
    }
    let total_hours = diff / 3_600_000;
    if total_hours < 24 {
        let minutes = ((diff - total_hours * 3_600_000) as f64 / 60_000.0).round() as i64;
        if minutes > 0 && total_hours < 6 {
            return Some(translate(
                locale,
                "quota.resetMixed",
                &[("hours", &count(total_hours)), ("minutes", &count(minutes))],
            ));
        }
        return Some(translate(
            locale,
            "quota.resetHours",
            &[("count", &count(total_hours))],
        ));
    }
    let days = (diff as f64 / 86_400_000.0).ceil() as i64;
    Some(translate(
        locale,
        "quota.resetDays",
        &[("count", &count(days))],
    ))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuotaResetTexts {
    pub full: Option<String>,
    pub compact: Option<String>,
    pub short: Option<String>,
}

#[derive(Clone, Copy, Debug)]
enum ResetCountdown {
    Minutes(i64),
    Hours(i64),
    Mixed { hours: i64, minutes: i64 },
    Days(i64),
}

fn reset_countdown(diff: i64) -> ResetCountdown {
    let total_minutes = ((diff as f64 / 60_000.0).round() as i64).max(1);
    if total_minutes < 60 {
        return ResetCountdown::Minutes(total_minutes);
    }
    if total_minutes < 24 * 60 {
        let raw_hours = total_minutes / 60;
        let minutes = total_minutes % 60;
        if raw_hours < 6 && minutes > 0 {
            return ResetCountdown::Mixed {
                hours: raw_hours,
                minutes,
            };
        }
        let hours = if minutes >= 30 {
            raw_hours + 1
        } else {
            raw_hours
        };
        if hours >= 24 {
            return ResetCountdown::Days(1);
        }
        return ResetCountdown::Hours(hours.max(1));
    }
    ResetCountdown::Days(((diff as f64 / 86_400_000.0).ceil() as i64).max(1))
}

/// Builds full/compact/short countdown labels from one timestamp parse;
/// invalid or expired timestamps yield empty options.
pub fn format_quota_reset(locale: Locale, iso: Option<&str>, now_ms: i64) -> QuotaResetTexts {
    let Some(diff) = reset_remaining_ms(iso, now_ms) else {
        return QuotaResetTexts::default();
    };
    let count = |value: i64| format_number(locale, value as f64, 0);
    match reset_countdown(diff) {
        ResetCountdown::Minutes(minutes) => {
            let text = translate(locale, "quota.resetMinutes", &[("count", &count(minutes))]);
            let short = translate(locale, "quota.minutes", &[("count", &count(minutes))]);
            QuotaResetTexts {
                full: Some(text.clone()),
                compact: Some(text),
                short: Some(short),
            }
        }
        ResetCountdown::Hours(hours) => {
            let text = translate(locale, "quota.resetHours", &[("count", &count(hours))]);
            let short = translate(locale, "quota.hours", &[("count", &count(hours))]);
            QuotaResetTexts {
                full: Some(text.clone()),
                compact: Some(text),
                short: Some(short),
            }
        }
        ResetCountdown::Mixed { hours, minutes } => {
            let rounded = ((hours as f64) + (minutes as f64) / 60.0).round().max(1.0) as i64;
            let full = translate(
                locale,
                "quota.resetMixed",
                &[("hours", &count(hours)), ("minutes", &count(minutes))],
            );
            let compact = translate(locale, "quota.resetHours", &[("count", &count(rounded))]);
            let short = translate(locale, "quota.hours", &[("count", &count(rounded))]);
            QuotaResetTexts {
                full: Some(full),
                compact: Some(compact),
                short: Some(short),
            }
        }
        ResetCountdown::Days(days) => {
            let text = translate(locale, "quota.resetDays", &[("count", &count(days))]);
            let short = translate(locale, "quota.days", &[("count", &count(days))]);
            QuotaResetTexts {
                full: Some(text.clone()),
                compact: Some(text),
                short: Some(short),
            }
        }
    }
}

pub fn format_usage_totals(locale: Locale, totals: &UsageTotals) -> String {
    if totals.requests == 0 {
        return translate(locale, "usage.none", &[]);
    }
    let compact = |value: f64| -> String {
        if value >= 1_000_000.0 {
            format!("{}M", format_decimal(locale, value / 1_000_000.0, 1))
        } else if value >= 1000.0 {
            let digits = if value >= 10_000.0 { 0 } else { 1 };
            format!("{}k", format_decimal(locale, value / 1000.0, digits))
        } else {
            format_number(locale, value, 0)
        }
    };
    translate(
        locale,
        "usage.totals",
        &[
            ("tokens", &compact(totals.total_tokens)),
            ("count", &format_number(locale, totals.requests as f64, 0)),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use nookmoor_core::models::{Bot, ChatMessage, Conversation, Task};
    use serde_json::json;
    use std::collections::HashMap;

    fn usage(total: f64, input: f64, output: f64) -> Value {
        json!({
            "totalTokens": total,
            "inputTokens": input,
            "outputTokens": output,
        })
    }

    fn assistant(id: &str, created_at: &str, usage: Value, agent_id: Option<&str>) -> ChatMessage {
        ChatMessage {
            id: id.to_string(),
            role: "assistant".to_string(),
            content: "ok".to_string(),
            created_at: created_at.to_string(),
            usage: Some(usage),
            agent_id: agent_id.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn aggregates_local_assistant_usage_in_windows() {
        let now = iso_ms("2026-12-17T12:00:00.000Z").expect("now");
        let at = |hours_ago: f64| {
            let ms = now - (hours_ago * 3_600_000.0) as i64;
            chrono::DateTime::from_timestamp_millis(ms)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default()
        };
        let data = AppData {
            conversations: vec![Conversation {
                id: "conv_usage".to_string(),
                model_id: "profile_codex".to_string(),
                messages: vec![
                    ChatMessage {
                        id: "u1".to_string(),
                        role: "user".to_string(),
                        content: "hi".to_string(),
                        created_at: at(1.0),
                        ..Default::default()
                    },
                    assistant(
                        "a1",
                        &at(1.0),
                        usage(1000.0, 900.0, 100.0),
                        Some("profile_codex"),
                    ),
                    assistant(
                        "a2",
                        &at(6.0),
                        usage(3000.0, 2500.0, 500.0),
                        Some("profile_codex"),
                    ),
                    assistant(
                        "a3",
                        &at(24.0 * 8.0),
                        usage(9000.0, 8900.0, 100.0),
                        Some("profile_codex"),
                    ),
                    assistant(
                        "a4",
                        &at(0.5),
                        usage(700.0, 600.0, 100.0),
                        Some("profile_opencode"),
                    ),
                ],
                ..Default::default()
            }],
            tasks: Vec::new(),
            bot_chats: HashMap::new(),
            ..Default::default()
        };

        let codex = collect_profile_usage(&data, "profile_codex", now);
        assert_eq!(codex.last_5h.requests, 1);
        assert_eq!(codex.last_5h.total_tokens, 1000.0);
        assert_eq!(codex.last_5h.output_tokens, 100.0);
        assert_eq!(codex.last_7d.requests, 2);
        assert_eq!(codex.last_7d.total_tokens, 4000.0);
        assert_eq!(codex.last_7d.input_tokens, 3400.0);
        assert_eq!(codex.last_7d.output_tokens, 600.0);

        let opencode = collect_profile_usage(&data, "profile_opencode", now);
        assert_eq!(opencode.last_5h.total_tokens, 700.0);
        assert_eq!(opencode.last_7d.total_tokens, 700.0);
    }

    #[test]
    fn aggregates_task_and_bot_chat_usage() {
        let now = iso_ms("2026-12-17T12:00:00.000Z").expect("now");
        let at = chrono::DateTime::from_timestamp_millis(now - 3_600_000)
            .map(|dt| dt.to_rfc3339())
            .unwrap_or_default();
        let mut bot_chats = HashMap::new();
        bot_chats.insert(
            "bot_a".to_string(),
            nookmoor_core::models::BotChatThread {
                messages: vec![assistant("b1", &at, usage(500.0, 400.0, 100.0), None)],
                ..Default::default()
            },
        );
        let data = AppData {
            bots: vec![Bot {
                id: "bot_a".to_string(),
                name: "A".to_string(),
                role: String::new(),
                avatar: "lime".to_string(),
                accent: "lime".to_string(),
                project_path: String::new(),
                protocol: String::new(),
                model_id: "profile_a".to_string(),
                tags: Vec::new(),
                created_at: String::new(),
                updated_at: String::new(),
            }],
            bot_chats,
            tasks: vec![Task {
                id: "task_a".to_string(),
                model_id: "profile_a".to_string(),
                messages: vec![assistant("t1", &at, usage(250.0, 200.0, 50.0), None)],
                ..Default::default()
            }],
            ..Default::default()
        };
        let totals = collect_profile_usage(&data, "profile_a", now);
        assert_eq!(totals.last_5h.requests, 2);
        assert_eq!(totals.last_5h.total_tokens, 750.0);
    }

    #[test]
    fn formats_local_usage_totals() {
        let empty = UsageTotals::default();
        assert_eq!(format_usage_totals(Locale::En, &empty), "No requests yet");
        let totals = UsageTotals {
            requests: 3,
            input_tokens: 12_000.0,
            output_tokens: 2_000.0,
            total_tokens: 14_000.0,
            ..Default::default()
        };
        assert_eq!(
            format_usage_totals(Locale::En, &totals),
            "14k tokens · Requests: 3"
        );
    }

    #[test]
    fn quota_window_labels_follow_windows_and_labels() {
        let meter = QuotaMeter {
            meter_id: "primary".to_string(),
            label: Some("5-hour limit".to_string()),
            used_percent: Some(42.5),
            window: Some("PT5H".to_string()),
            resets_at: Some("2026-12-17T14:00:00.000Z".to_string()),
            status: Some("ok".to_string()),
            ..Default::default()
        };
        assert_eq!(quota_window_label(Locale::En, &meter), "5h");
        assert_eq!(
            quota_window_label(
                Locale::En,
                &QuotaMeter {
                    meter_id: "w".to_string(),
                    window: Some("P7D".to_string()),
                    label: Some("Weekly limit".to_string()),
                    ..Default::default()
                }
            ),
            "Week"
        );
        assert_eq!(
            quota_window_label(
                Locale::En,
                &QuotaMeter {
                    meter_id: "m".to_string(),
                    window: Some("P1M".to_string()),
                    ..Default::default()
                }
            ),
            "Month"
        );
        assert_eq!(
            quota_window_label(
                Locale::En,
                &QuotaMeter {
                    meter_id: "custom".to_string(),
                    label: Some("Custom pool".to_string()),
                    ..Default::default()
                }
            ),
            "Custom pool"
        );
        assert_eq!(quota_meter_label(Locale::En, &meter), "5-hour limit");
    }

    #[test]
    fn computes_percentages_from_every_meter_shape() {
        let meter = QuotaMeter {
            meter_id: "x".to_string(),
            used_percent: Some(42.5),
            ..Default::default()
        };
        assert_eq!(meter_percent(&meter), Some(42.5));
        assert_eq!(
            meter_percent(&QuotaMeter {
                meter_id: "x".to_string(),
                used: Some(20.0),
                limit: Some(50.0),
                ..Default::default()
            }),
            Some(40.0)
        );
        assert_eq!(
            meter_percent(&QuotaMeter {
                meter_id: "x".to_string(),
                limit: Some(100.0),
                remaining: Some(25.0),
                ..Default::default()
            }),
            Some(75.0)
        );
        assert_eq!(
            meter_percent(&QuotaMeter {
                meter_id: "x".to_string(),
                remaining: Some(12.0),
                ..Default::default()
            }),
            None
        );
        assert_eq!(
            meter_percent(&QuotaMeter {
                meter_id: "x".to_string(),
                used_percent: Some(f64::NAN),
                ..Default::default()
            }),
            None
        );
        assert_eq!(
            meter_percent(&QuotaMeter {
                meter_id: "x".to_string(),
                used: Some(f64::INFINITY),
                limit: Some(10.0),
                ..Default::default()
            }),
            None
        );
    }

    #[test]
    fn formats_amounts_and_resets_like_legacy() {
        let locale = Locale::En;
        assert_eq!(
            format_quota_amount(
                locale,
                &QuotaMeter {
                    meter_id: "x".to_string(),
                    used: Some(5.0),
                    limit: Some(20.0),
                    unit: Some("USD".to_string()),
                    ..Default::default()
                }
            ),
            Some("5 / 20 USD".to_string())
        );
        assert_eq!(
            format_quota_amount(
                locale,
                &QuotaMeter {
                    meter_id: "x".to_string(),
                    remaining: Some(12.5),
                    unit: Some("credits".to_string()),
                    ..Default::default()
                }
            ),
            Some("12.5 credits left".to_string())
        );
        let now = iso_ms("2026-12-17T12:00:00.000Z").expect("now");
        assert_eq!(
            format_reset_at(locale, Some("2026-12-17T14:00:00.000Z"), now),
            Some("Resets in 2h".to_string())
        );
        assert_eq!(
            format_reset_at(locale, Some("2026-12-17T11:00:00.000Z"), now),
            Some("Resets soon".to_string())
        );
        assert_eq!(format_reset_at(locale, None, now), None);
    }

    #[test]
    fn derives_clamped_remaining_percentages() {
        let meter = QuotaMeter {
            meter_id: "x".to_string(),
            used_percent: Some(42.5),
            ..Default::default()
        };
        assert_eq!(meter_remaining_percent(&meter), Some(57.5));
        assert_eq!(meter_remaining_percent_from(&meter, Some(90.0)), Some(10.0));
        assert_eq!(
            meter_remaining_percent(&QuotaMeter {
                meter_id: "x".to_string(),
                used_percent: Some(125.0),
                ..Default::default()
            }),
            Some(0.0)
        );
        assert_eq!(
            meter_remaining_percent(&QuotaMeter {
                meter_id: "x".to_string(),
                used_percent: Some(-5.0),
                ..Default::default()
            }),
            Some(100.0)
        );
        assert_eq!(
            meter_remaining_percent(&QuotaMeter {
                meter_id: "x".to_string(),
                used_percent: Some(f64::NAN),
                ..Default::default()
            }),
            None
        );
    }

    #[test]
    fn formats_tiny_remaining_percentages() {
        let locale = Locale::En;
        assert_eq!(format_remaining_percent(locale, 10.0), "10%");
        assert_eq!(format_remaining_percent(locale, 0.0), "0%");
        assert_eq!(format_remaining_percent(locale, 0.4), "<1%");
        assert_eq!(format_remaining_percent(locale, 99.6), "100%");
        assert_eq!(format_remaining_percent(locale, f64::NAN), "—");
        assert_eq!(format_remaining_percent(locale, f64::INFINITY), "—");
    }

    #[test]
    fn formats_amount_only_meters_with_remaining_semantics() {
        let locale = Locale::En;
        assert_eq!(
            format_quota_remaining_amount(
                locale,
                &QuotaMeter {
                    meter_id: "x".to_string(),
                    remaining: Some(12.5),
                    unit: Some("credits".to_string()),
                    ..Default::default()
                }
            ),
            Some("12.5 credits left".to_string())
        );
        assert_eq!(
            format_quota_remaining_amount(
                locale,
                &QuotaMeter {
                    meter_id: "x".to_string(),
                    used: Some(25.0),
                    limit: Some(20.0),
                    unit: Some("USD".to_string()),
                    ..Default::default()
                }
            ),
            Some("0 USD left".to_string())
        );
        assert_eq!(
            format_quota_remaining_amount(
                locale,
                &QuotaMeter {
                    meter_id: "x".to_string(),
                    limit: Some(20.0),
                    unit: Some("USD".to_string()),
                    ..Default::default()
                }
            ),
            Some("Limit: 20 USD".to_string())
        );
        assert_eq!(
            format_quota_remaining_amount(
                locale,
                &QuotaMeter {
                    meter_id: "x".to_string(),
                    ..Default::default()
                }
            ),
            None
        );
    }

    #[test]
    fn rounds_reset_countdowns_at_boundaries() {
        let locale = Locale::En;
        let now = iso_ms("2026-12-17T12:00:00.000Z").expect("now");
        let iso = |ms: i64| {
            chrono::DateTime::from_timestamp_millis(now + ms)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default()
        };
        let hour = 60 * 60_000_i64;
        let day = 24 * hour;
        let texts = |ms: i64| format_quota_reset(locale, Some(&iso(ms)), now);
        assert_eq!(texts(30_000).full.as_deref(), Some("Resets in 1m"));
        assert_eq!(
            texts(59 * 60_000 + 31_000).full.as_deref(),
            Some("Resets in 1h")
        );
        assert_eq!(texts(60 * 60_000).full.as_deref(), Some("Resets in 1h"));
        assert_eq!(
            texts(90 * 60_000),
            QuotaResetTexts {
                full: Some("Resets in 1h 30m".to_string()),
                compact: Some("Resets in 2h".to_string()),
                short: Some("2h".to_string()),
            }
        );
        assert_eq!(
            texts(6 * hour + 31 * 60_000).full.as_deref(),
            Some("Resets in 7h")
        );
        assert_eq!(
            texts(23 * hour + 31 * 60_000).full.as_deref(),
            Some("Resets in 1d")
        );
        assert_eq!(texts(24 * hour).full.as_deref(), Some("Resets in 1d"));
        assert_eq!(texts(25 * hour).full.as_deref(), Some("Resets in 2d"));
        assert_eq!(texts(35 * hour).full.as_deref(), Some("Resets in 2d"));
        assert_eq!(texts(48 * hour).full.as_deref(), Some("Resets in 2d"));
        assert_eq!(texts(49 * hour).full.as_deref(), Some("Resets in 3d"));
        assert_eq!(texts(5 * day).compact.as_deref(), Some("Resets in 5d"));
        assert_eq!(texts(5 * day).short.as_deref(), Some("5d"));
        assert_eq!(texts(24 * hour).short.as_deref(), Some("1d"));
        assert_eq!(texts(3 * hour).short.as_deref(), Some("3h"));
        assert_eq!(texts(45 * 60_000).short.as_deref(), Some("45min"));
        assert_eq!(texts(6 * hour + 31 * 60_000).short.as_deref(), Some("7h"));
        assert_eq!(
            format_quota_reset(locale, None, now),
            QuotaResetTexts::default()
        );
        assert_eq!(
            format_quota_reset(locale, Some("not-a-date"), now),
            QuotaResetTexts::default()
        );
        assert_eq!(
            format_quota_reset(locale, Some(&iso(0)), now),
            QuotaResetTexts::default()
        );
        assert_eq!(
            format_quota_reset(locale, Some(&iso(-1)), now),
            QuotaResetTexts::default()
        );
    }

    #[test]
    fn keeps_legacy_reset_display_for_settings() {
        let locale = Locale::En;
        let now = iso_ms("2026-12-17T12:00:00.000Z").expect("now");
        let iso = |ms: i64| {
            chrono::DateTime::from_timestamp_millis(now + ms)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default()
        };
        let hour = 60 * 60_000_i64;
        assert_eq!(
            format_reset_at(locale, Some(&iso(2 * hour)), now).as_deref(),
            Some("Resets in 2h")
        );
        assert_eq!(
            format_reset_at(locale, Some(&iso(23 * hour + 31 * 60_000)), now).as_deref(),
            Some("Resets in 23h")
        );
        assert_eq!(
            format_reset_at(locale, Some(&iso(-hour)), now).as_deref(),
            Some("Resets soon")
        );
    }

    #[test]
    fn tone_respects_upstream_status_and_long_reset_windows() {
        let now = iso_ms("2026-12-17T12:00:00.000Z").expect("now");
        let iso = |ms: i64| {
            chrono::DateTime::from_timestamp_millis(now + ms)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default()
        };
        let day = 24 * 60 * 60_000_i64;
        let meter = |status: Option<&str>, resets_at: Option<String>| QuotaMeter {
            meter_id: "x".to_string(),
            used_percent: Some(90.0),
            status: status.map(str::to_string),
            resets_at,
            ..Default::default()
        };
        assert_eq!(
            quota_meter_tone(
                &meter(None, Some(iso(5 * day))),
                Some("available"),
                Some(10.0),
                now
            ),
            QuotaTone::Warning
        );
        assert_eq!(
            quota_meter_tone(
                &meter(None, Some(iso(25 * 60 * 60_000))),
                Some("available"),
                Some(10.0),
                now
            ),
            QuotaTone::Warning
        );
        assert_eq!(
            quota_meter_tone(
                &meter(None, Some(iso(day))),
                Some("available"),
                Some(10.0),
                now
            ),
            QuotaTone::Ok
        );
        assert_eq!(
            quota_meter_tone(
                &meter(None, Some(iso(5 * day))),
                Some("available"),
                Some(0.4),
                now
            ),
            QuotaTone::Warning
        );
        assert_eq!(
            quota_meter_tone(
                &meter(None, Some(iso(5 * day))),
                Some("available"),
                Some(30.0),
                now
            ),
            QuotaTone::Ok
        );
        assert_eq!(
            quota_meter_tone(
                &meter(None, Some(iso(60 * 60_000))),
                Some("available"),
                Some(5.0),
                now
            ),
            QuotaTone::Ok
        );
        assert_eq!(
            quota_meter_tone(&meter(None, None), Some("available"), Some(10.0), now),
            QuotaTone::Ok
        );
        assert_eq!(
            quota_meter_tone(
                &meter(None, Some("bad".to_string())),
                Some("available"),
                Some(10.0),
                now
            ),
            QuotaTone::Ok
        );
        assert_eq!(
            quota_meter_tone(
                &meter(Some("warning"), None),
                Some("available"),
                Some(90.0),
                now
            ),
            QuotaTone::Warning
        );
        assert_eq!(
            quota_meter_tone(
                &meter(Some("exceeded"), None),
                Some("available"),
                Some(90.0),
                now
            ),
            QuotaTone::Exceeded
        );
        assert_eq!(
            quota_meter_tone(&meter(None, None), Some("exhausted"), Some(90.0), now),
            QuotaTone::Exceeded
        );
        assert_eq!(
            quota_meter_tone(&meter(None, None), Some("available"), Some(0.0), now),
            QuotaTone::Exceeded
        );
    }
    #[test]
    fn quota_display_groups_label_multiple_pools_and_collapse_single_pool() {
        let now = 1_000_000_000_000i64;
        let meter = |id: &str, used: f64, reset: Option<&str>| QuotaMeter {
            meter_id: id.into(),
            used_percent: Some(used),
            window: Some("P7D".into()),
            resets_at: reset.map(str::to_string),
            ..Default::default()
        };
        let antigravity = vec![
            QuotaPool {
                pool_id: "gemini".into(),
                label: Some("Gemini Models".into()),
                state: Some("available".into()),
                meters: vec![meter("weekly", 47.0, Some("2026-12-27T00:00:00Z"))],
                ..Default::default()
            },
            QuotaPool {
                pool_id: "claude".into(),
                label: Some("Claude and GPT models".into()),
                state: Some("available".into()),
                meters: vec![meter("weekly", 50.0, None)],
                ..Default::default()
            },
        ];
        let groups = quota_display_groups(Locale::En, &antigravity, now);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].label.as_deref(), Some("Gemini Models"));
        assert_eq!(groups[1].label.as_deref(), Some("Claude and GPT models"));
        assert_eq!(groups[0].meters[0].remaining, "53% left");
        assert!((groups[0].meters[0].fraction - 0.53).abs() < 0.001);

        let single = vec![QuotaPool {
            pool_id: "single".into(),
            label: Some("Only pool".into()),
            state: Some("available".into()),
            meters: vec![meter("weekly", 25.0, None)],
            ..Default::default()
        }];
        let groups = quota_display_groups(Locale::En, &single, now);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].label, None);
        assert_eq!(groups[0].meters.len(), 1);
    }
}
