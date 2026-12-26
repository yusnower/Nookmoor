//! File mentions are scoped to the target's working directory. Discovery only
//! lists names; opening a selection checks the path again before reading it.
use crate::{acp, models::Attachment};
use std::collections::{BinaryHeap, VecDeque};
use std::fs;
use std::path::Path;

const MAX_RESULTS: usize = 30;
const MAX_ENTRIES: usize = 25_000;
const MAX_DIRS: usize = 2_000;

fn visible_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['\\', ':'])
        && !name.chars().any(char::is_control)
}

fn ignored_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "node_modules"
            | "target"
            | "dist"
            | "out"
            | "build"
            | "coverage"
            | "vendor"
            | "venv"
            | "__pycache__"
            | "playwright-report"
            | "test-results"
    )
}

// Windows junctions are reparse points and need not report as symlinks.
fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.is_symlink()
}

pub fn search(root: &Path, query: &str) -> Result<Vec<String>, String> {
    let root = root
        .canonicalize()
        .map_err(|e| format!("无法读取工作目录：{e}"))?;
    let query = query.trim().replace('\\', "/").to_lowercase();
    let mut folders = VecDeque::from([(String::new(), 0usize)]);
    let mut remaining = MAX_ENTRIES;
    let mut best = BinaryHeap::<(u8, usize, String, String)>::new();
    // Breadth first keeps shallow project files discoverable even when a
    // large subtree would exhaust the scan budget. Retain only the top hits.
    for _ in 0..MAX_DIRS {
        let Some((dir, depth)) = folders.pop_front() else {
            break;
        };
        if remaining == 0
            || (query.is_empty()
                && best.len() == MAX_RESULTS
                && best.peek().is_some_and(|hit| hit.1 < depth))
        {
            break;
        }
        let folder = root.join(dir.trim_end_matches('/'));
        // A directory might have been replaced since it was queued.
        if !dir.is_empty()
            && (fs::symlink_metadata(&folder).map_or(true, |meta| is_link(&meta))
                || !folder
                    .canonicalize()
                    .is_ok_and(|path| path.starts_with(&root)))
        {
            continue;
        }
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(e) if dir.is_empty() => return Err(format!("无法读取工作目录：{e}")),
            Err(_) => continue,
        };
        for entry in entries.take(remaining) {
            remaining -= 1;
            let Ok(entry) = entry else { continue };
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if !visible_name(&name) {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            #[cfg(windows)]
            if entry.metadata().map_or(true, |meta| is_link(&meta)) {
                continue;
            }
            let path = format!("{dir}{name}");
            if kind.is_dir() && !ignored_dir(&name) && folders.len() < MAX_DIRS {
                folders.push_back((format!("{path}/"), depth + 1));
            } else if kind.is_file() {
                let lower = path.to_lowercase();
                let basename = name.to_lowercase();
                let rank = if query.is_empty() || basename == query || lower == query {
                    0
                } else if basename.starts_with(&query) {
                    1
                } else if basename.contains(&query) {
                    2
                } else if lower.contains(&query) {
                    3
                } else {
                    continue;
                };
                best.push((rank, depth, lower, path));
                if best.len() > MAX_RESULTS {
                    best.pop();
                }
            }
        }
    }
    Ok(best
        .into_sorted_vec()
        .into_iter()
        .map(|(_, _, _, path)| path)
        .collect())
}

pub fn prepare(root: &Path, relative: &str) -> Result<Attachment, String> {
    let root = root
        .canonicalize()
        .map_err(|e| format!("无法读取工作目录：{e}"))?;
    let mut path = root.clone();
    let mut parts = relative.split('/').peekable();
    while let Some(name) = parts.next() {
        let directory = parts.peek().is_some();
        if !visible_name(name) || (directory && ignored_dir(name)) {
            return Err("无效的项目文件路径".into());
        }
        path.push(name);
        let meta = fs::symlink_metadata(&path).map_err(|e| format!("无法读取项目文件：{e}"))?;
        if is_link(&meta) || (directory && !meta.is_dir()) || (!directory && !meta.is_file()) {
            return Err("只能引用工作目录内的普通文件".into());
        }
    }
    let path = path
        .canonicalize()
        .map_err(|e| format!("无法定位项目文件：{e}"))?;
    if !path.starts_with(&root) {
        return Err("项目文件超出工作目录".into());
    }
    let mut attachment = acp::attachment_from_path(&path)?;
    attachment.name = relative.to_owned();
    Ok(attachment)
}
