use std::collections::HashMap;
use std::sync::LazyLock;

pub const LOCALE_STORAGE_KEY: &str = "nookmoor.locale";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Locale {
    #[default]
    En,
    ZhCn,
    ZhTw,
    Ja,
    Ko,
    De,
    Fr,
    Es,
    PtBr,
}

pub const LOCALES: [Locale; 9] = [
    Locale::En,
    Locale::ZhCn,
    Locale::ZhTw,
    Locale::Ja,
    Locale::Ko,
    Locale::De,
    Locale::Fr,
    Locale::Es,
    Locale::PtBr,
];

impl Locale {
    pub fn tag(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::Ja => "ja",
            Self::Ko => "ko",
            Self::De => "de",
            Self::Fr => "fr",
            Self::Es => "es",
            Self::PtBr => "pt-BR",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::ZhCn => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
            Self::De => "Deutsch",
            Self::Fr => "Français",
            Self::Es => "Español",
            Self::PtBr => "Português (BR)",
        }
    }

    pub fn parse(tag: &str) -> Option<Self> {
        let normalized = tag.trim().replace('_', "-").to_ascii_lowercase();
        match normalized.as_str() {
            "en" | "en-us" | "en-gb" => Some(Self::En),
            "zh-cn" | "zh-hans" | "zh-sg" => Some(Self::ZhCn),
            "zh-tw" | "zh-hant" | "zh-hk" | "zh-mo" => Some(Self::ZhTw),
            "ja" | "ja-jp" => Some(Self::Ja),
            "ko" | "ko-kr" => Some(Self::Ko),
            "de" | "de-de" => Some(Self::De),
            "fr" | "fr-fr" => Some(Self::Fr),
            "es" | "es-es" => Some(Self::Es),
            "pt" | "pt-br" | "pt-pt" => Some(Self::PtBr),
            _ if normalized.starts_with("zh") => {
                if normalized.contains("tw")
                    || normalized.contains("hk")
                    || normalized.contains("mo")
                    || normalized.contains("hant")
                {
                    Some(Self::ZhTw)
                } else {
                    Some(Self::ZhCn)
                }
            }
            _ if normalized.starts_with("pt") => Some(Self::PtBr),
            _ => LOCALES
                .iter()
                .copied()
                .find(|locale| locale.tag().to_ascii_lowercase() == normalized),
        }
    }

    pub fn resolve_system() -> Self {
        let mut candidates = Vec::new();
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(value) = std::env::var(key) {
                if !value.trim().is_empty() {
                    candidates.push(value);
                }
            }
        }
        if let Ok(languages) = std::env::var("APPLE_LANGUAGES") {
            candidates.insert(0, languages);
        }
        if let Ok(language) = std::env::var("NOOKMOOR_LOCALE") {
            candidates.insert(0, language);
        }
        candidates
            .iter()
            .find_map(|value| Self::parse(value))
            .unwrap_or(Self::En)
    }
}

fn load_catalog(source: &str) -> HashMap<String, String> {
    serde_json::from_str::<HashMap<String, serde_json::Value>>(source)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(key, value)| value.as_str().map(|text| (key, text.to_string())))
        .collect()
}

struct Catalogs {
    en: HashMap<String, String>,
    zh_cn: HashMap<String, String>,
    by_locale: HashMap<Locale, HashMap<String, String>>,
}

static CATALOGS: LazyLock<Catalogs> = LazyLock::new(|| {
    let en = load_catalog(include_str!("../../locales/en.json"));
    let zh_cn = load_catalog(include_str!("../../locales/zh-CN.json"));
    let mut by_locale = HashMap::new();
    by_locale.insert(Locale::En, en.clone());
    by_locale.insert(Locale::ZhCn, zh_cn.clone());
    by_locale.insert(
        Locale::ZhTw,
        load_catalog(include_str!("../../locales/zh-TW.json")),
    );
    by_locale.insert(
        Locale::Ja,
        load_catalog(include_str!("../../locales/ja.json")),
    );
    by_locale.insert(
        Locale::Ko,
        load_catalog(include_str!("../../locales/ko.json")),
    );
    by_locale.insert(
        Locale::De,
        load_catalog(include_str!("../../locales/de.json")),
    );
    by_locale.insert(
        Locale::Fr,
        load_catalog(include_str!("../../locales/fr.json")),
    );
    by_locale.insert(
        Locale::Es,
        load_catalog(include_str!("../../locales/es.json")),
    );
    by_locale.insert(
        Locale::PtBr,
        load_catalog(include_str!("../../locales/pt-BR.json")),
    );
    Catalogs {
        en,
        zh_cn,
        by_locale,
    }
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct I18n {
    pub preference: Option<Locale>,
    pub locale: Locale,
}

impl I18n {
    pub fn new(preference: Option<Locale>) -> Self {
        let locale = preference.unwrap_or_else(Locale::resolve_system);
        Self { preference, locale }
    }
}

fn raw_template(locale: Locale, key: &str) -> &str {
    let catalogs = &*CATALOGS;
    let value = catalogs
        .by_locale
        .get(&locale)
        .and_then(|catalog| catalog.get(key))
        .or_else(|| catalogs.en.get(key));
    match value {
        Some(text) => text.as_str(),
        None => key,
    }
}

pub fn translate(locale: Locale, key: &str, values: &[(&str, &str)]) -> String {
    let raw = raw_template(locale, key);
    if values.is_empty() {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            out.push('{');
            rest = after;
            continue;
        };
        let name = &after[..end];
        if let Some((_, value)) = values.iter().find(|(key, _)| *key == name) {
            out.push_str(value);
        } else {
            out.push('{');
            out.push_str(name);
            out.push('}');
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

pub fn t(locale: Locale, key: &str) -> String {
    translate(locale, key, &[])
}

pub fn t_with(locale: Locale, key: &str, values: &[(&str, &str)]) -> String {
    translate(locale, key, values)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplatePart {
    Text(String),
    Placeholder(String),
}

pub fn template_parts(locale: Locale, key: &str) -> Vec<TemplatePart> {
    let raw = raw_template(locale, key);
    let mut parts = Vec::new();
    let mut rest = raw;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            break;
        };
        if start > 0 {
            parts.push(TemplatePart::Text(rest[..start].to_string()));
        }
        parts.push(TemplatePart::Placeholder(after[..end].to_string()));
        rest = &after[end + 1..];
    }
    if !rest.is_empty() {
        parts.push(TemplatePart::Text(rest.to_string()));
    }
    parts
}

pub fn is_locale(value: &str) -> bool {
    Locale::parse(value).is_some()
}

pub fn tool_status_label(locale: Locale, status: &str) -> String {
    let key = match status {
        "completed" => "status.done",
        "failed" => "status.failure",
        "in_progress" => "status.active",
        "unreported" => "tool.exitStatusUnreported",
        _ => "status.waiting",
    };
    t(locale, key)
}

pub fn permission_label(locale: Locale, value: &str) -> String {
    known_label(
        locale,
        value,
        &[
            "permission.allowOnce",
            "permission.allowSession",
            "permission.reject",
            "permission.rejectOnce",
        ],
    )
}

pub fn bot_role(locale: Locale, bot_id: &str, role: &str) -> String {
    let key = match bot_id {
        "bot_atlas" => Some("bot.researchRole"),
        "bot_forge" => Some("bot.devRole"),
        "bot_muse" => Some("bot.designRole"),
        _ => None,
    };
    match key {
        Some(key) if CATALOGS.zh_cn.get(key).map(String::as_str) == Some(role) => t(locale, key),
        _ => role.to_string(),
    }
}

fn known_label(locale: Locale, value: &str, keys: &[&str]) -> String {
    let matched = keys
        .iter()
        .find(|key| CATALOGS.zh_cn.get(**key).map(String::as_str) == Some(value));
    match matched {
        Some(key) => t(locale, key),
        None => value.to_string(),
    }
}

const NAMED_ERRORS: &[&str] = &[
    "error.interrupted",
    "error.botName",
    "error.botProject",
    "error.modelName",
    "error.agentCommand",
    "error.lastModel",
    "error.emptyCommand",
    "error.noModel",
    "error.noQuota",
    "error.noChat",
    "error.noMessage",
    "error.noBot",
    "error.noTaskPrompt",
    "error.noTask",
    "preview.noImage",
    "error.image",
    "error.previewMarkdownOnly",
    "error.previewTooLarge",
    "error.previewNotText",
    "error.acpClosed",
    "error.unsupportedLink",
    "error.unknownAgent",
    "error.noNode",
    "error.noCodex",
];

pub fn error_message(locale: Locale, error: &str) -> String {
    for key in [
        "error.launchFailed",
        "error.openFailed",
        "error.urlFailed",
        "error.previewRead",
        "error.sessionFailed",
        "error.handshake",
        "error.session",
    ] {
        if let Some(prefix) = template_prefix(key) {
            if let Some(detail) = error.strip_prefix(&prefix) {
                return t_with(locale, key, &[("detail", detail)]);
            }
        }
    }
    for key in [
        "error.pathMissing",
        "error.projectMissing",
        "error.projectFolder",
    ] {
        if let Some(prefix) = template_prefix(key) {
            if let Some(path) = error.strip_prefix(&prefix) {
                return t_with(locale, key, &[("path", path)]);
            }
        }
    }
    if let Some(template) = CATALOGS.zh_cn.get("error.commandMissing") {
        if let Some((start, end)) = template.split_once("{command}") {
            if let Some(rest) = error.strip_prefix(start) {
                if let Some(command) = rest.strip_suffix(end) {
                    return t_with(locale, "error.commandMissing", &[("command", command)]);
                }
            }
        }
    }
    known_label(locale, error, NAMED_ERRORS)
}

fn template_prefix(key: &str) -> Option<String> {
    CATALOGS
        .zh_cn
        .get(key)
        .map(|value| value.split('{').next().unwrap_or_default().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalog_has_the_english_key_set_and_placeholders() {
        let catalogs = &*CATALOGS;
        for locale in LOCALES {
            let catalog = catalogs.by_locale.get(&locale).expect("catalog present");
            assert_eq!(
                catalog.len(),
                catalogs.en.len(),
                "{} key count",
                locale.tag()
            );
            for (key, english) in &catalogs.en {
                let translated = catalog.get(key).unwrap_or_else(|| panic!("{key} missing"));
                for placeholder in placeholders(english) {
                    assert!(
                        translated.contains(&format!("{{{placeholder}}}")),
                        "{} / {key} missing {{{placeholder}}}",
                        locale.tag()
                    );
                }
            }
        }
    }

    fn placeholders(text: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let after = &rest[start + 1..];
            let Some(end) = after.find('}') else { break };
            found.push(after[..end].to_string());
            rest = &after[end + 1..];
        }
        found
    }

    #[test]
    fn translates_known_keys_and_falls_back_to_english() {
        assert_eq!(translate(Locale::En, "common.cancel", &[]), "Cancel");
        assert_eq!(translate(Locale::ZhCn, "common.cancel", &[]), "取消");
        assert_eq!(
            translate(Locale::En, "link.open", &[("url", "https://example.com")]),
            "Open link: https://example.com"
        );
        assert_eq!(translate(Locale::En, "missing.key", &[]), "missing.key");
    }

    #[test]
    fn resolves_locale_tags_like_the_legacy_helper() {
        assert_eq!(Locale::parse("zh_CN"), Some(Locale::ZhCn));
        assert_eq!(Locale::parse("zh-HK"), Some(Locale::ZhTw));
        assert_eq!(Locale::parse("pt-PT"), Some(Locale::PtBr));
        assert_eq!(Locale::parse("ja-JP"), Some(Locale::Ja));
        assert_eq!(Locale::parse("xx"), None);
    }
}
