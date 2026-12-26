//! Non-persistent context for the first, normal prompt of a newly created task.
//! Older cards, retries and follow-ups never opt into metadata generation.
use crate::store;
use serde_json::Value;

pub(crate) const METADATA_KEY: &str = "nookmoor/task-metadata";

pub(crate) struct InitialTaskMetadata {
    pub title: String,
    pub structured: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Directory,
    Project,
    Task,
}

fn field(label: &str) -> Option<Field> {
    match label.trim().to_ascii_lowercase().as_str() {
        "项目目录" | "项目路径" | "工作树" | "工作树目录" | "工作树路径" | "worktree"
        | "project path" | "project dir" | "project directory" | "worktree path"
        | "worktree dir" | "worktree directory" => Some(Field::Directory),
        "项目" | "项目名" | "项目名称" | "project" => Some(Field::Project),
        "任务" | "任务名" | "任务名称" | "task" => Some(Field::Task),
        _ => None,
    }
}

fn without_prefix(text: &str) -> &str {
    let text = text
        .trim_start_matches([' ', '#', '-', '*', '>'])
        .trim_start();
    ["请帮我", "麻烦帮我", "请你", "帮我", "麻烦", "请"]
        .iter()
        .find_map(|prefix| text.strip_prefix(prefix))
        .unwrap_or(text)
        .trim_start()
}

fn valid_name(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    !lower.is_empty()
        && lower.chars().any(char::is_alphanumeric)
        && !lower.starts_with("[nookmoor bot")
        && !lower.contains("bot 执行上下文")
        && !lower.starts_with("记忆目录：")
        && !lower.starts_with("bot：")
        && !lower.starts_with("new session - ")
        && !matches!(
            lower.as_str(),
            "untitled"
                | "untitled session"
                | "new session"
                | "new conversation"
                | "new chat"
                | "新建会话"
                | "新会话"
                | "新对话"
                | "未命名"
                | "未命名任务"
                | "null"
                | "undefined"
                | "unknown"
                | "none"
                | "n/a"
                | "new task"
                | "未命名会话"
                | "未知"
        )
}

fn clean_request_value(raw: &str) -> &str {
    const PUNCTUATION: [char; 10] = ['。', '.', '!', '！', '?', '？', '；', ';', '，', ','];
    let value = raw.trim().trim_end_matches(PUNCTUATION).trim_end();
    for (open, close) in [
        ('"', '"'),
        ('\'', '\''),
        ('`', '`'),
        ('“', '”'),
        ('‘', '’'),
        ('「', '」'),
        ('『', '』'),
    ] {
        if let Some(inner) = value.strip_prefix(open).and_then(|s| s.strip_suffix(close)) {
            return inner.trim().trim_end_matches(PUNCTUATION).trim_end();
        }
    }
    value
}

fn project_name(value: &str) -> Option<String> {
    if !valid_name(value) {
        return None;
    }
    let value = if value.contains("://") {
        value.split(['?', '#']).next()?
    } else {
        value
    };
    let name = value
        .trim()
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()?
        .trim();
    (valid_name(name) && !name.contains(['@', '?', '=', ':']))
        .then(|| store::truncate_chars(name, 48))
}

fn infer_project(text: &str) -> Option<(String, &str)> {
    let text = without_prefix(text);
    if text.starts_with("为了") {
        return None;
    }
    let (name, remainder) = text.strip_prefix('为')?.split_once('的')?;
    let name = clean_request_value(name);
    let generic = [
        "我", "你", "他", "她", "它", "我们", "你们", "他们", "她们", "它们", "大家", "自己",
        "这个", "那个", "该", "此", "本", "当前", "现有", "已有", "本次",
    ];
    if name.is_empty()
        || generic.contains(&name)
        || name.chars().count() > 48
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '#' | '+'))
    {
        return None;
    }
    Some((project_name(name)?, remainder.trim()))
}

fn summary(text: &str) -> String {
    let sentence = without_prefix(text)
        .split(['。', '！', '？', '，', '；', '!', '?', ',', ';'])
        .find(|part| !part.trim().is_empty())
        .unwrap_or(text);
    clean_generated_title(
        sentence
            .split_once(". ")
            .map_or(sentence, |(first, _)| first),
    )
    .unwrap_or_else(|| "未命名任务".into())
}

impl InitialTaskMetadata {
    pub fn new(prompt: &str, structured: bool) -> Self {
        let mut directory = None;
        let mut project = None;
        let mut task_name = None;
        let mut description = None;
        for line in prompt.lines().map(str::trim).filter(|s| !s.is_empty()) {
            let entry = line
                .trim_start_matches(['#', '-', '*', '•', ' '])
                .split_once([':', '：', '=']);
            match entry.and_then(|(key, value)| Some((field(key)?, clean_request_value(value)))) {
                Some((Field::Directory, value)) => {
                    directory = directory.or_else(|| project_name(value));
                }
                Some((Field::Project, value)) => {
                    project = project.or_else(|| project_name(value));
                }
                Some((Field::Task, value)) => {
                    if valid_name(value) {
                        task_name.get_or_insert_with(|| store::truncate_chars(value, 48));
                    }
                }
                _ => {
                    description.get_or_insert(line);
                }
            }
        }
        let mut description = description.unwrap_or("");
        if project.is_none() {
            if let Some((name, remainder)) = infer_project(description) {
                project = Some(name);
                if valid_name(remainder) {
                    description = remainder;
                }
            }
        }
        let project = directory.or(project);
        let title = task_name
            .as_deref()
            .map(|name| store::truncate_chars(name, 24))
            .or_else(|| {
                project
                    .as_ref()
                    .filter(|_| description.is_empty())
                    .map(|name| format!("{} 相关任务", store::truncate_chars(name, 18)))
            })
            .unwrap_or_else(|| summary(description));

        Self { title, structured }
    }

    /// Built-in Codex sends a dedicated update. Never consume its earlier provisional title.
    /// Older notifications may still include `project`; it is intentionally ignored and this
    /// method returns only the cleaned title, never tags.
    pub fn suggestion(&self, update: &Value) -> Option<String> {
        let data = if self.structured {
            update.get("_meta")?.get(METADATA_KEY)?
        } else {
            update
        };
        data.get("title")
            .and_then(Value::as_str)
            .and_then(clean_generated_title)
    }
}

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
        let without_start = candidate
            .trim_start()
            .split_once('\n')
            .map(|(_, rest)| rest)
            .unwrap_or("");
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
        .trim_matches(|ch| {
            matches!(
                ch,
                '"' | '\'' | '`' | '“' | '”' | '‘' | '’' | '「' | '」' | '《' | '》'
            )
        })
        .trim()
        .trim_end_matches(['。', '.', '！', '!', '？', '?', '：', ':'])
        .trim()
        .to_string();
    valid_name(&candidate).then(|| store::truncate_chars(&candidate, 24))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn new_task(prompt: &str) -> InitialTaskMetadata {
        InitialTaskMetadata::new(prompt, true)
    }

    fn suggestion() -> Value {
        json!({"_meta": { (METADATA_KEY): { "title": "新标题", "project": "Suggested", "task": "suggestion" } }})
    }

    #[test]
    fn new_tasks_have_no_default_tags_but_keep_title_inference() {
        let initial = new_task("请帮我 修复登录遮挡，完成后给出说明。\n附注");
        assert_eq!(initial.title, "修复登录遮挡");

        let labelled = new_task(
            "项目：Nookmoor\n项目目录：/projects/moor-ui/\n任务：task-tags\n请验证多标签筛选。",
        );
        assert_eq!(labelled.title, "task-tags");

        let phrase = new_task("为 Nookmoor 的任务面板增加项目和任务标签，让用户能组合筛选。");
        assert_eq!(phrase.title, "任务面板增加项目和任务标签");

        let only_project = new_task("项目：Nookmoor");
        assert_eq!(only_project.title, "Nookmoor 相关任务");

        assert_eq!(
            project_name("C:\\project\\Directory\\").unwrap(),
            "Directory"
        );
        assert_eq!(
            project_name("https://user:secret@example.com/project").unwrap(),
            "project"
        );
        assert!(project_name("https://user:secret@example.com").is_none());
        assert!(project_name("N/A").is_none());
    }

    #[test]
    fn explicit_name_labels_only_drive_the_title() {
        for prompt in [
            "项目：Nookmoor\n任务：task-tags\n说明",
            "Project: Nookmoor\nTask: task-tags",
        ] {
            let initial = new_task(prompt);
            assert_eq!(initial.title, "task-tags");
            let title = initial.suggestion(&suggestion()).unwrap();
            assert_eq!(title, "新标题");
        }
    }

    #[test]
    fn title_updates_ignore_legacy_project_payload_and_never_return_tags() {
        for prompt in [
            "项目：Nookmoor\n任务：task-tags\n说明",
            "Project: Nookmoor\nTask: task-tags",
            "你好",
        ] {
            let initial = new_task(prompt);
            assert_eq!(initial.suggestion(&suggestion()).as_deref(), Some("新标题"));
        }

        let plain = InitialTaskMetadata::new("Worktree: /\n检查", false);
        assert_eq!(
            plain
                .suggestion(&json!({"title": "Agent title"}))
                .as_deref(),
            Some("Agent title")
        );
        assert_eq!(
            plain
                .suggestion(&json!({"title": "新标题", "project": "Suggested", "task": "旧任务"}))
                .as_deref(),
            Some("新标题")
        );
    }

    #[test]
    fn generic_phrases_and_field_values_keep_title_behavior() {
        for text in [
            "为我们的项目增加筛选",
            "为当前的任务设置标签",
            "为了更好的体验",
            "请帮我为大家的工作安排时间",
        ] {
            let title = new_task(text).title;
            assert!(!title.is_empty(), "{text}");
            assert!(!title.contains("相关任务"), "{text} -> {title}");
        }
        assert_eq!(
            new_task("为我们的项目增加筛选").title,
            "为我们的项目增加筛选"
        );
        assert_eq!(
            new_task("为当前的任务设置标签").title,
            "为当前的任务设置标签"
        );
        assert_eq!(
            new_task("请帮我为大家的工作安排时间").title,
            "为大家的工作安排时间"
        );
        for prompt in [
            "项目：「C#」。",
            "Project: `C#`,",
            "PROJECT = “C#”",
            "• 项目名称='C#'；",
        ] {
            assert_eq!(new_task(prompt).title, "C# 相关任务");
        }
        let named = new_task("项目=『X』\n任务：`task-1`！");
        assert_eq!(named.title, "task-1");
        assert_eq!(
            new_task("为 C# 的任务面板增加功能").title,
            "任务面板增加功能"
        );
        assert_eq!(
            project_name("https://repo.example/app#private").unwrap(),
            "app"
        );
    }

    #[test]
    fn ignore_unrelated_titles_and_malformed_metadata() {
        let mut initial = new_task("你好");
        assert!(initial
            .suggestion(&json!({"title": "Provisional"}))
            .is_none());
        assert!(initial
            .suggestion(&json!({"_meta": { (METADATA_KEY): {
                "title": "New Session", "project": " ", "task": null
            }}}))
            .is_none());
        initial.structured = false;
        assert!(initial.suggestion(&suggestion()).is_none());
        for title in [
            " ",
            "...",
            "New session - 2026-01-01",
            "[Nookmoor Bot 执行上下文]\nBot：Forge",
            "Untitled",
            "新对话",
        ] {
            assert!(initial.suggestion(&json!({"title": title})).is_none());
        }
    }
}
