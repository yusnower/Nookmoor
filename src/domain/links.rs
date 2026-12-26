//! Link and inline file-path resolution, ported from the legacy `src/lib/links.ts`.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    Url(String),
    Path(String),
    Task(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewKind {
    Markdown,
    Image,
}

fn is_file_extension(ext: &str) -> bool {
    matches!(
        ext,
        "ts" | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "json"
            | "jsonl"
            | "md"
            | "markdown"
            | "mdx"
            | "txt"
            | "rst"
            | "css"
            | "scss"
            | "sass"
            | "less"
            | "html"
            | "htm"
            | "xml"
            | "svg"
            | "vue"
            | "svelte"
            | "astro"
            | "py"
            | "rs"
            | "go"
            | "java"
            | "kt"
            | "kts"
            | "swift"
            | "m"
            | "mm"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "cs"
            | "rb"
            | "php"
            | "sh"
            | "zsh"
            | "bash"
            | "fish"
            | "ps1"
            | "bat"
            | "cmd"
            | "yml"
            | "yaml"
            | "toml"
            | "ini"
            | "cfg"
            | "conf"
            | "env"
            | "lock"
            | "sql"
            | "graphql"
            | "gql"
            | "csv"
            | "tsv"
            | "log"
            | "pdf"
            | "doc"
            | "docx"
            | "xls"
            | "xlsx"
            | "ppt"
            | "pptx"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "ico"
            | "avif"
            | "tiff"
            | "tif"
            | "heic"
            | "mp3"
            | "wav"
            | "m4a"
            | "mp4"
            | "mov"
            | "webm"
            | "avi"
            | "mkv"
            | "zip"
            | "tar"
            | "gz"
            | "tgz"
            | "rar"
            | "7z"
            | "dmg"
            | "pkg"
            | "app"
            | "exe"
            | "bin"
            | "wasm"
            | "map"
            | "ttf"
            | "otf"
            | "woff"
            | "woff2"
    )
}

pub fn is_external_url(value: &str) -> bool {
    let trimmed = value.trim().to_ascii_lowercase();
    trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("mailto:")
}

pub fn strip_line_suffix(value: &str) -> &str {
    let trimmed = value.trim_end();
    // Match `:\d+` or `:\d+:\d+` at the end.
    let bytes = trimmed.as_bytes();
    let mut cursor = bytes.len();
    let mut groups = 0;
    while groups < 2 && cursor > 0 {
        let mut probe = cursor;
        while probe > 0 && bytes[probe - 1].is_ascii_digit() {
            probe -= 1;
        }
        if probe == cursor || probe == 0 || bytes[probe - 1] != b':' {
            break;
        }
        let base_end = probe - 1;
        if base_end == 0 {
            break;
        }
        // Avoid mangling drive roots such as C:.
        if groups == 0 && base_end == 1 && bytes[0].is_ascii_alphabetic() {
            break;
        }
        cursor = base_end;
        groups += 1;
    }
    if groups > 0 && !trimmed[..cursor].trim_end().is_empty() {
        trimmed[..cursor].trim_end()
    } else {
        value
    }
}

fn has_file_extension_before_anchor(value: &str) -> bool {
    let stripped = strip_line_suffix(value.trim());
    let base = stripped
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string();
    let Some(dot) = base.rfind('.') else {
        return false;
    };
    if dot == 0 || dot + 1 >= base.len() {
        return false;
    }
    is_file_extension(&base[dot + 1..].to_ascii_lowercase())
}

pub fn strip_anchor_suffix(value: &str) -> &str {
    // Only treat `#` as a fragment after a recognizable file extension. This
    // preserves literal filenames like `/tmp/需求#1.md` while stripping anchors
    // like `README.md#section`.
    let mut search_from = 0;
    while let Some(relative) = value[search_from..].find('#') {
        let index = search_from + relative;
        if has_file_extension_before_anchor(&value[..index]) {
            return &value[..index];
        }
        search_from = index + 1;
    }
    value
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = &input[index + 1..index + 3];
            if let Ok(value) = u8::from_str_radix(hex, 16) {
                // Keep `%23` as a literal `#` filename character, matching decodeURI + replace.
                out.push(value);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn decode_file_href(value: &str) -> String {
    let mut path = value.trim();
    if path.starts_with('<') && path.ends_with('>') {
        path = path[1..path.len() - 1].trim();
    }
    path = strip_anchor_suffix(path);
    let lower = path.to_ascii_lowercase();
    let mut owned: String;
    if lower.starts_with("file://") {
        owned = path[7..].to_string();
        if owned.to_ascii_lowercase().starts_with("localhost/") {
            owned = owned["localhost".len()..].to_string();
        }
        if owned.starts_with('/')
            && owned.len() > 3
            && owned.as_bytes()[1].is_ascii_alphabetic()
            && owned.as_bytes()[2] == b':'
        {
            owned = owned[1..].to_string();
        }
        path = &owned;
    } else if lower.starts_with("file:") {
        owned = path[5..].to_string();
        path = &owned;
    }
    percent_decode(path).replace("%23", "#")
}

fn normalize_joined(base_path: &str, relative: &str) -> String {
    let base = base_path.trim().replace('\\', "/");
    let base = base.trim_end_matches('/');
    let rel = relative.trim().replace('\\', "/");
    let absolute = base.starts_with('/') || rel.starts_with('/');
    let joined = format!("{base}/{rel}");
    let mut stack: Vec<String> = Vec::new();
    for part in joined.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            let can_pop = stack
                .last()
                .map(|last| {
                    last != "~"
                        && !(last.len() == 2
                            && last.as_bytes()[0].is_ascii_alphabetic()
                            && last.as_bytes()[1] == b':')
                })
                .unwrap_or(false);
            if can_pop {
                stack.pop();
            }
            continue;
        }
        stack.push(part.to_string());
    }
    let prefix = if absolute { "/" } else { "" };
    format!("{prefix}{}", stack.join("/"))
}

pub fn resolve_local_path(raw: &str, base_path: Option<&str>) -> String {
    let mut value = decode_file_href(raw);
    value = strip_line_suffix(value.trim()).to_string();
    if value.is_empty() {
        return value;
    }
    if value.starts_with('~') || value.starts_with('/') || is_windows_path(&value) {
        return value;
    }
    if let Some(base) = base_path.filter(|base| !base.trim().is_empty()) {
        return normalize_joined(base, &value);
    }
    value.trim_start_matches("./").to_string()
}

fn is_windows_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

fn has_scheme(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    for &byte in &bytes[1..] {
        match byte {
            b':' => return true,
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'+' | b'-' | b'.' => {}
            _ => return false,
        }
    }
    false
}

fn task_id_from_href(raw: &str) -> Option<String> {
    let id = raw.strip_prefix("nookmoor://task/")?;
    if id.is_empty()
        || id.len() > 160
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return None;
    }
    Some(id.to_string())
}

pub fn task_ids_in_markdown(content: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut rest = content;
    while let Some(index) = rest.find("nookmoor://task/") {
        let candidate = &rest[index..];
        let end = candidate
            .find(|ch: char| ch.is_whitespace() || matches!(ch, ')' | ']' | '>' | '"' | '\''))
            .unwrap_or(candidate.len());
        if let Some(id) = task_id_from_href(&candidate[..end]) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        rest = &candidate[end.max(1)..];
    }
    ids
}

pub fn resolve_href_target(href: &str, base_path: Option<&str>) -> Option<LinkTarget> {
    let raw = href.trim();
    if raw.is_empty() || raw.starts_with('#') {
        return None;
    }
    if let Some(task_id) = task_id_from_href(raw) {
        return Some(LinkTarget::Task(task_id));
    }
    if is_external_url(raw) {
        return Some(LinkTarget::Url(raw.to_string()));
    }
    if raw.to_ascii_lowercase().starts_with("file:") {
        return Some(LinkTarget::Path(resolve_local_path(raw, base_path)));
    }
    if has_scheme(raw) {
        return None;
    }
    Some(LinkTarget::Path(resolve_local_path(raw, base_path)))
}

fn contains_any(value: &str, chars: &str) -> bool {
    value.chars().any(|ch| chars.contains(ch))
}

pub fn looks_like_inline_target(value: &str, base_path: Option<&str>) -> Option<LinkTarget> {
    let raw = value.trim();
    if raw.is_empty() || raw.contains('\n') || raw.contains('\r') || raw.len() > 400 {
        return None;
    }
    if is_external_url(raw) {
        return Some(LinkTarget::Url(raw.to_string()));
    }
    let without_anchor = strip_anchor_suffix(raw);
    if without_anchor.is_empty() {
        return None;
    }
    if without_anchor.to_ascii_lowercase().starts_with("file:") {
        return Some(LinkTarget::Path(resolve_local_path(raw, base_path)));
    }
    let has_whitespace = raw.chars().any(char::is_whitespace);
    let posix_absolute = without_anchor.starts_with('/')
        && without_anchor
            .rfind('/')
            .map(|index| index > 0)
            .unwrap_or(false);
    let absolute =
        without_anchor.starts_with("~/") || posix_absolute || is_windows_path(without_anchor);
    if absolute {
        if has_whitespace
            && !without_anchor.starts_with("/Users/")
            && !without_anchor.starts_with("/Volumes/")
        {
            return None;
        }
        return Some(LinkTarget::Path(resolve_local_path(raw, base_path)));
    }
    if has_whitespace || without_anchor.contains("://") {
        return None;
    }
    if contains_any(without_anchor, ";'\"`(){}[]<>|=") {
        return None;
    }
    if without_anchor.starts_with("./") || without_anchor.starts_with("../") {
        return Some(LinkTarget::Path(resolve_local_path(raw, base_path)));
    }
    let stripped = strip_line_suffix(without_anchor);
    let slash_index = stripped.rfind('/');
    let filename = match slash_index {
        Some(index) => &stripped[index + 1..],
        None => stripped,
    };
    let dot_index = filename.rfind('.')?;
    if dot_index == 0 || dot_index + 1 >= filename.len() {
        return None;
    }
    let ext = filename[dot_index + 1..].to_ascii_lowercase();
    if !is_file_extension(&ext) {
        return None;
    }
    if slash_index.is_none() && !filename.chars().all(is_bare_filename_char) {
        return None;
    }
    if slash_index.is_none() && filename == "console.log" {
        return None;
    }
    Some(LinkTarget::Path(resolve_local_path(raw, base_path)))
}

fn is_bare_filename_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '.' | '@' | '+' | '-' | '%' | '#')
}

pub fn file_name_of(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let trimmed = normalized.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed).to_string()
}

pub fn directory_of_path(path: &str) -> Option<String> {
    let normalized = path.replace('\\', "/");
    let trimmed = normalized.trim_end_matches('/');
    let index = trimmed.rfind('/')?;
    if index == 0 {
        Some("/".to_string())
    } else {
        Some(trimmed[..index].to_string())
    }
}

pub fn preview_name_for_path(path: &str) -> String {
    file_name_of(path)
}

const IMAGE_EXTENSIONS: [&str; 9] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "avif", "svg",
];

pub fn extension_of(path: &str) -> String {
    let name = file_name_of(path);
    match name.rfind('.') {
        Some(index) if index + 1 < name.len() => name[index + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

pub fn preview_kind_for_path(path: &str) -> Option<PreviewKind> {
    let ext = extension_of(path);
    match ext.as_str() {
        "md" | "markdown" => Some(PreviewKind::Markdown),
        ext if IMAGE_EXTENSIONS.contains(&ext) => Some(PreviewKind::Image),
        _ => None,
    }
}

pub fn image_mime_from_path(path: &str) -> Option<&'static str> {
    Some(match extension_of(path).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_paths_and_file_urls() {
        assert_eq!(
            resolve_local_path("docs/README.md#L10", Some("/Users/yu/project")),
            "/Users/yu/project/docs/README.md"
        );
        assert_eq!(
            resolve_local_path("../src/main.rs:12:4", Some("/Users/yu/project/docs")),
            "/Users/yu/project/src/main.rs"
        );
        assert_eq!(
            resolve_local_path("file://localhost/tmp/demo%20file.md", None),
            "/tmp/demo file.md"
        );
        assert_eq!(
            resolve_local_path("~/notes/需求#1.md", Some("/tmp")),
            "~/notes/需求#1.md"
        );
    }

    #[test]
    fn resolves_href_targets_by_scheme() {
        assert_eq!(
            resolve_href_target("https://example.com", None),
            Some(LinkTarget::Url("https://example.com".into()))
        );
        assert_eq!(resolve_href_target("#section", None), None);
        assert_eq!(
            resolve_href_target("nookmoor://task/task_123-abc", None),
            Some(LinkTarget::Task("task_123-abc".into()))
        );
        assert_eq!(resolve_href_target("nookmoor://task/../secret", None), None);
        assert_eq!(resolve_href_target("javascript:alert(1)", None), None);
        assert_eq!(
            resolve_href_target("README.md", Some("/tmp/project")),
            Some(LinkTarget::Path("/tmp/project/README.md".into()))
        );
    }

    #[test]
    fn preserves_literal_hash_filenames_and_decodes_percent_encoding() {
        assert_eq!(resolve_local_path("/tmp/需求#1.md", None), "/tmp/需求#1.md");
        assert_eq!(
            resolve_local_path("docs/需求#1.md#section", Some("/Users/demo/project")),
            "/Users/demo/project/docs/需求#1.md"
        );
        assert_eq!(
            resolve_local_path("编码%23.md", Some("/Users/demo/project")),
            "/Users/demo/project/编码#.md"
        );
        assert_eq!(
            resolve_local_path("file:///tmp/%E9%9C%80%E6%B1%82%231.md#L2", None),
            "/tmp/需求#1.md"
        );
        assert_eq!(
            looks_like_inline_target("README.md#section", Some("/Users/demo/project")),
            Some(LinkTarget::Path("/Users/demo/project/README.md".into()))
        );
        assert_eq!(looks_like_inline_target("#section", None), None);
        assert_eq!(looks_like_inline_target("javascript:alert.md", None), None);
        assert_eq!(looks_like_inline_target("quota/status", None), None);
    }

    #[test]
    fn extracts_unique_task_references_from_markdown_links() {
        let content = "已创建 [修复任务](nookmoor://task/task_123)。再次打开：nookmoor://task/task_123 和 [另一个](nookmoor://task/task_456)。";
        assert_eq!(
            task_ids_in_markdown(content),
            vec!["task_123".to_string(), "task_456".to_string()]
        );
        assert!(task_ids_in_markdown("nookmoor://task/../bad").is_empty());
    }

    #[test]
    fn detects_inline_file_paths() {
        assert_eq!(
            looks_like_inline_target("src/App.tsx", Some("/repo")),
            Some(LinkTarget::Path("/repo/src/App.tsx".into()))
        );
        assert_eq!(
            looks_like_inline_target("/Users/yu/My Notes/plan.md", None),
            Some(LinkTarget::Path("/Users/yu/My Notes/plan.md".into()))
        );
        assert_eq!(looks_like_inline_target("console.log", None), None);
        assert_eq!(looks_like_inline_target("hello world", None), None);
        assert_eq!(looks_like_inline_target("foo;bar.ts", None), None);
        assert_eq!(
            looks_like_inline_target("cargo build --release", None),
            None
        );
    }

    #[test]
    fn classifies_previewable_paths() {
        assert_eq!(
            preview_kind_for_path("notes/README.md"),
            Some(PreviewKind::Markdown)
        );
        assert_eq!(preview_kind_for_path("IMG.PNG"), Some(PreviewKind::Image));
        assert_eq!(preview_kind_for_path("main.rs"), None);
        assert_eq!(file_name_of("/a/b/readme.md"), "readme.md");
        assert_eq!(directory_of_path("/a/b/readme.md").as_deref(), Some("/a/b"));
    }
}
