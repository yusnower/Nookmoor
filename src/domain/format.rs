//! Formatting helpers ported from the legacy `src/lib/format.ts`.

use chrono::{DateTime, Datelike, Local, NaiveDateTime, TimeZone, Timelike, Utc};

use crate::state::i18n::Locale;

pub fn project_name_from_path(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let trimmed = normalized.trim_end_matches('/');
    trimmed
        .rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or("project")
        .to_string()
}

pub fn shorten_path(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let mut result = path.to_string();
    if let Some(rest) = result.strip_prefix("/Users/") {
        if let Some(index) = rest.find('/') {
            result = format!("~{}", &rest[index..]);
        }
    } else if let Some(rest) = result.strip_prefix("/home/") {
        if let Some(index) = rest.find('/') {
            result = format!("~{}", &rest[index..]);
        }
    }
    result
}

pub fn parse_iso(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn relative_unit(locale: Locale, value: i64, unit: &str) -> String {
    let future = value > 0;
    let amount = value.abs();
    match (locale, unit, amount == 1, future) {
        (Locale::ZhCn, "minute", _, false) => format!("{amount} 分钟前"),
        (Locale::ZhCn, "minute", _, true) => format!("{amount} 分钟后"),
        (Locale::ZhCn, "hour", _, false) => format!("{amount} 小时前"),
        (Locale::ZhCn, "hour", _, true) => format!("{amount} 小时后"),
        (Locale::ZhCn, "day", _, false) => format!("{amount} 天前"),
        (Locale::ZhCn, "day", _, true) => format!("{amount} 天后"),
        (Locale::ZhTw, "minute", _, false) => format!("{amount} 分鐘前"),
        (Locale::ZhTw, "minute", _, true) => format!("{amount} 分鐘後"),
        (Locale::ZhTw, "hour", _, false) => format!("{amount} 小時前"),
        (Locale::ZhTw, "hour", _, true) => format!("{amount} 小時後"),
        (Locale::ZhTw, "day", _, false) => format!("{amount} 天前"),
        (Locale::ZhTw, "day", _, true) => format!("{amount} 天後"),
        (Locale::Ja, "minute", _, false) => format!("{amount} 分前"),
        (Locale::Ja, "minute", _, true) => format!("{amount} 分後"),
        (Locale::Ja, "hour", _, false) => format!("{amount} 時間前"),
        (Locale::Ja, "hour", _, true) => format!("{amount} 時間後"),
        (Locale::Ja, "day", _, false) => format!("{amount} 日前"),
        (Locale::Ja, "day", _, true) => format!("{amount} 日後"),
        (Locale::Ko, "minute", _, false) => format!("{amount}분 전"),
        (Locale::Ko, "minute", _, true) => format!("{amount}분 후"),
        (Locale::Ko, "hour", _, false) => format!("{amount}시간 전"),
        (Locale::Ko, "hour", _, true) => format!("{amount}시간 후"),
        (Locale::Ko, "day", _, false) => format!("{amount}일 전"),
        (Locale::Ko, "day", _, true) => format!("{amount}일 후"),
        (Locale::De, "minute", false, false) => "vor 1 Minute".to_string(),
        (Locale::De, "minute", true, false) => format!("vor {amount} Minuten"),
        (Locale::De, "minute", false, true) => "in 1 Minute".to_string(),
        (Locale::De, "minute", true, true) => format!("in {amount} Minuten"),
        (Locale::De, "hour", false, false) => "vor 1 Stunde".to_string(),
        (Locale::De, "hour", true, false) => format!("vor {amount} Stunden"),
        (Locale::De, "hour", false, true) => "in 1 Stunde".to_string(),
        (Locale::De, "hour", true, true) => format!("in {amount} Stunden"),
        (Locale::De, "day", false, false) => "vor 1 Tag".to_string(),
        (Locale::De, "day", true, false) => format!("vor {amount} Tagen"),
        (Locale::De, "day", false, true) => "in 1 Tag".to_string(),
        (Locale::De, "day", true, true) => format!("in {amount} Tagen"),
        (Locale::Fr, "minute", _, false) => format!(
            "il y a {amount} minute{}",
            if amount > 1 { "s" } else { "" }
        ),
        (Locale::Fr, "minute", _, true) => {
            format!("dans {amount} minute{}", if amount > 1 { "s" } else { "" })
        }
        (Locale::Fr, "hour", _, false) => {
            format!("il y a {amount} heure{}", if amount > 1 { "s" } else { "" })
        }
        (Locale::Fr, "hour", _, true) => {
            format!("dans {amount} heure{}", if amount > 1 { "s" } else { "" })
        }
        (Locale::Fr, "day", _, false) => {
            format!("il y a {amount} jour{}", if amount > 1 { "s" } else { "" })
        }
        (Locale::Fr, "day", _, true) => {
            format!("dans {amount} jour{}", if amount > 1 { "s" } else { "" })
        }
        (Locale::Es, "minute", false, false) => "hace 1 minuto".to_string(),
        (Locale::Es, "minute", true, false) => format!("hace {amount} minutos"),
        (Locale::Es, "minute", false, true) => "en 1 minuto".to_string(),
        (Locale::Es, "minute", true, true) => format!("en {amount} minutos"),
        (Locale::Es, "hour", false, false) => "hace 1 hora".to_string(),
        (Locale::Es, "hour", true, false) => format!("hace {amount} horas"),
        (Locale::Es, "hour", false, true) => "en 1 hora".to_string(),
        (Locale::Es, "hour", true, true) => format!("en {amount} horas"),
        (Locale::Es, "day", false, false) => "hace 1 día".to_string(),
        (Locale::Es, "day", true, false) => format!("hace {amount} días"),
        (Locale::Es, "day", false, true) => "en 1 día".to_string(),
        (Locale::Es, "day", true, true) => format!("en {amount} días"),
        (Locale::PtBr, "minute", false, false) => "há 1 minuto".to_string(),
        (Locale::PtBr, "minute", true, false) => format!("há {amount} minutos"),
        (Locale::PtBr, "minute", false, true) => "em 1 minuto".to_string(),
        (Locale::PtBr, "minute", true, true) => format!("em {amount} minutos"),
        (Locale::PtBr, "hour", false, false) => "há 1 hora".to_string(),
        (Locale::PtBr, "hour", true, false) => format!("há {amount} horas"),
        (Locale::PtBr, "hour", false, true) => "em 1 hora".to_string(),
        (Locale::PtBr, "hour", true, true) => format!("em {amount} horas"),
        (Locale::PtBr, "day", false, false) => "há 1 dia".to_string(),
        (Locale::PtBr, "day", true, false) => format!("há {amount} dias"),
        (Locale::PtBr, "day", false, true) => "em 1 dia".to_string(),
        (Locale::PtBr, "day", true, true) => format!("em {amount} dias"),
        (_, "minute", true, false) => "1 minute ago".to_string(),
        (_, "minute", false, false) => format!("{amount} minutes ago"),
        (_, "minute", true, true) => "in 1 minute".to_string(),
        (_, "minute", false, true) => format!("in {amount} minutes"),
        (_, "hour", true, false) => "1 hour ago".to_string(),
        (_, "hour", false, false) => format!("{amount} hours ago"),
        (_, "hour", true, true) => "in 1 hour".to_string(),
        (_, "hour", false, true) => format!("in {amount} hours"),
        (_, "day", true, false) => "1 day ago".to_string(),
        (_, "day", false, false) => format!("{amount} days ago"),
        (_, "day", true, true) => "in 1 day".to_string(),
        (_, "day", false, true) => format!("in {amount} days"),
        _ => format!("{amount} {unit}s ago"),
    }
}

pub fn format_relative_time_at(locale: Locale, iso: &str, now: DateTime<Utc>) -> String {
    let Some(date) = parse_iso(iso) else {
        return String::new();
    };
    let diff_ms = (date - now).num_milliseconds();
    let abs = diff_ms.abs();
    if abs < 45_000 {
        return if diff_ms > 0 {
            crate::state::i18n::translate(locale, "time.soon", &[])
        } else {
            crate::state::i18n::translate(locale, "time.now", &[])
        };
    }
    let direction = if diff_ms < 0 { -1 } else { 1 };
    let minutes = ((abs as f64) / 60_000.0).round() as i64;
    if minutes < 60 {
        return relative_unit(locale, direction * minutes, "minute");
    }
    let hours = ((abs as f64) / 3_600_000.0).round() as i64;
    if hours < 24 {
        return relative_unit(locale, direction * hours, "hour");
    }
    let days = ((abs as f64) / 86_400_000.0).round() as i64;
    if days < 7 {
        return relative_unit(locale, direction * days, "day");
    }
    let local = date.with_timezone(&Local);
    if local.year() == now.with_timezone(&Local).year() {
        format!("{} {}", month_short(locale, local.month()), local.day())
    } else {
        format!(
            "{} {}, {}",
            month_short(locale, local.month()),
            local.day(),
            local.year()
        )
    }
}

pub fn format_relative_time(locale: Locale, iso: &str) -> String {
    format_relative_time_at(locale, iso, Utc::now())
}

fn month_short(locale: Locale, month: u32) -> &'static str {
    let months: &[&str; 12] = match locale {
        Locale::ZhCn | Locale::ZhTw | Locale::Ja => &[
            "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
        ],
        Locale::Ko => &[
            "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
        ],
        Locale::De => &[
            "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.",
            "Dez.",
        ],
        Locale::Fr => &[
            "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.",
            "nov.", "déc.",
        ],
        Locale::Es => &[
            "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
        ],
        Locale::PtBr => &[
            "jan.", "fev.", "mar.", "abr.", "mai.", "jun.", "jul.", "ago.", "set.", "out.", "nov.",
            "dez.",
        ],
        Locale::En => &[
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ],
    };
    months[(month.saturating_sub(1).min(11)) as usize]
}

pub fn format_clock(locale: Locale, iso: &str) -> String {
    let Some(date) = parse_iso(iso) else {
        return String::new();
    };
    let local = date.with_timezone(&Local);
    if matches!(locale, Locale::En) {
        local.format("%I:%M %p").to_string()
    } else {
        local.format("%H:%M").to_string()
    }
}

pub fn format_datetime(locale: Locale, iso: &str) -> String {
    let Some(date) = parse_iso(iso) else {
        return "—".to_string();
    };
    let local = date.with_timezone(&Local);
    format!(
        "{} {}, {} {}",
        month_short(locale, local.month()),
        local.day(),
        local.year(),
        local.format("%H:%M")
    )
}

pub fn format_full_datetime(_locale: Locale, iso: &str) -> String {
    match parse_iso(iso) {
        Some(date) => {
            let local = date.with_timezone(&Local);
            format!(
                "{}-{:02}-{:02} {:02}:{:02}:{:02}",
                local.year(),
                local.month(),
                local.day(),
                local.hour(),
                local.minute(),
                local.second()
            )
        }
        None => "—".to_string(),
    }
}

pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn format_duration(ms: Option<u64>) -> String {
    let Some(ms) = ms else { return String::new() };
    if ms < 1000 {
        return format!("{}ms", ms.max(1));
    }
    let seconds = ms as f64 / 1000.0;
    if seconds < 60.0 {
        return if seconds < 10.0 {
            format!("{seconds:.1}s")
        } else {
            format!("{}s", seconds.round() as u64)
        };
    }
    let mins = (seconds / 60.0).floor() as u64;
    let rest = (seconds % 60.0).round() as u64;
    format!("{mins}m {rest}s")
}

pub fn format_file_size(bytes: Option<u64>) -> String {
    let Some(bytes) = bytes else {
        return String::new();
    };
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    if bytes < 1024 * 1024 {
        let kb = bytes as f64 / 1024.0;
        return if bytes < 10 * 1024 {
            format!("{kb:.1} KB")
        } else {
            format!("{kb:.0} KB")
        };
    }
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

pub fn truncate(text: &str, max: usize) -> String {
    let clean: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = clean.chars().count();
    if count <= max {
        return clean;
    }
    let cut: String = clean.chars().take(max).collect();
    format!("{}…", cut.trim_end())
}

pub fn make_title(prompt: &str, fallback: &str) -> String {
    let first_line = prompt
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    if first_line.is_empty() {
        return fallback.to_string();
    }
    let stripped = first_line
        .trim_start_matches('#')
        .trim()
        .replace(['`', '*', '_', '>'], "");
    let title = truncate(&stripped, 26);
    if title.is_empty() {
        fallback.to_string()
    } else {
        title
    }
}

pub fn strip_markdown(md: &str, code_placeholder: &str) -> String {
    let mut out = String::new();
    let mut in_fence = false;
    for line in md.lines() {
        if line.trim_start().starts_with("```") {
            if !in_fence {
                out.push_str(code_placeholder);
                out.push(' ');
            }
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let mut cleaned = line.trim_start_matches('#').trim().to_string();
        if let Some(rest) = cleaned.strip_prefix("> ") {
            cleaned = rest.to_string();
        }
        cleaned = cleaned.replace(['*', '_', '~'], "");
        out.push_str(&cleaned);
        out.push(' ');
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn clamp_number(value: f64, min: f64, max: f64) -> f64 {
    value.max(min).min(max)
}

/// Kept for callers that need to parse naive timestamps in tests.
pub fn parse_naive(value: &str) -> Option<DateTime<Utc>> {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S")
        .ok()
        .and_then(|naive| Utc.from_utc_datetime(&naive).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_names_and_shortened_paths_match_legacy() {
        assert_eq!(
            project_name_from_path("~/Nookmoor/atlas-research/"),
            "atlas-research"
        );
        assert_eq!(
            shorten_path("/Users/justin/Nookmoor/atlas"),
            "~/Nookmoor/atlas"
        );
        assert_eq!(shorten_path("/home/yu/work/repo"), "~/work/repo");
    }

    #[test]
    fn relative_time_handles_now_and_past_minutes() {
        let now = parse_iso("2026-12-23T10:00:00.000Z").unwrap();
        assert_eq!(
            format_relative_time_at(Locale::En, "2026-12-23T09:59:50.000Z", now),
            "Just now"
        );
        assert_eq!(
            format_relative_time_at(Locale::En, "2026-12-23T09:55:00.000Z", now),
            "5 minutes ago"
        );
        assert_eq!(
            format_relative_time_at(Locale::ZhCn, "2026-12-23T09:55:00.000Z", now),
            "5 分钟前"
        );
    }

    #[test]
    fn formats_duration_and_file_size() {
        assert_eq!(format_duration(Some(800)), "800ms");
        assert_eq!(format_duration(Some(1_200)), "1.2s");
        assert_eq!(format_duration(Some(65_000)), "1m 5s");
        assert_eq!(format_file_size(Some(512)), "512 B");
        assert_eq!(format_file_size(Some(1536)), "1.5 KB");
        assert_eq!(format_file_size(Some(2 * 1024 * 1024)), "2.0 MB");
    }

    #[test]
    fn truncates_and_makes_titles_like_legacy() {
        assert_eq!(truncate("hello   world", 20), "hello world");
        assert_eq!(truncate("abcdef", 3), "abc…");
        assert_eq!(
            make_title("# **Fix** the header", "New chat"),
            "Fix the header"
        );
        assert_eq!(make_title("   ", "New chat"), "New chat");
    }
}
