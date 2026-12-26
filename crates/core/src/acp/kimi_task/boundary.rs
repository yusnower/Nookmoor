//! Kimi's ACP end_turn omits the native continuation flag. Consult only new root
//! turn boundaries and process exits in this local session. Text still comes from ACP.
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const MAX_TAIL: u64 = 256 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identity {
    id: String,
    cwd: String,
    client_kind: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct End {
    #[serde(rename = "type")]
    kind: String,
    agent_id: String,
    turn_id: u64,
    reason: String,
    continuation: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Termination {
    agent_id: String,
    info: ProcessExit,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProcessExit {
    kind: String,
    detached: bool,
    parent_tool_call_id: String,
    status: String,
    exit_code: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Boundary {
    Next,
    Background,
    Final,
    Failed,
}

pub(super) struct Cursor {
    file: File,
    offset: u64,
    next: Option<u64>,
    pub(super) exits: HashMap<String, i32>,
}

impl Cursor {
    pub(super) fn open(home: &Path, cwd: &Path, id: &str) -> Option<Self> {
        uuid::Uuid::parse_str(id.strip_prefix("session_")?).ok()?;
        let root = home.join(".kimi-code/sessions").canonicalize().ok()?;
        let cwd = cwd.canonicalize().ok()?;
        for entry in fs::read_dir(&root).ok()?.flatten() {
            if !entry.file_name().to_string_lossy().starts_with("wd_")
                || !entry.file_type().ok()?.is_dir()
            {
                continue;
            }
            let dir = entry.path().join(id);
            if !dir.exists() {
                continue;
            }
            let state = dir.join("state.json");
            let wire = dir.join("agents/main/wire.jsonl");
            if !state.is_file()
                || !wire.is_file()
                || state.metadata().ok()?.len() > MAX_TAIL
                || state.canonicalize().ok()? != state
                || wire.canonicalize().ok()? != wire
            {
                return None;
            }
            let identity: Identity = serde_json::from_slice(&fs::read(state).ok()?).ok()?;
            if identity.id != id
                || identity.client_kind != "acp"
                || Path::new(&identity.cwd).canonicalize().ok()? != cwd
            {
                return None;
            }
            let file = File::open(wire).ok()?;
            let offset = file.metadata().ok()?.len();
            return Some(Self {
                file,
                offset,
                next: None,
                exits: HashMap::new(),
            });
        }
        None
    }

    // ACP tool IDs are "<turnId>:<callId>". Without this anchor we only follow
    // a contiguous successor of an already confirmed turn, never arbitrary history.
    fn read(&mut self, observed: Option<u64>) -> Option<Boundary> {
        let expected = observed.or(self.next)?;
        if self.next.is_some_and(|next| next != expected) {
            return None;
        }
        let size = self.file.metadata().ok()?.len();
        let start = self.offset.max(size.saturating_sub(MAX_TAIL));
        if size <= start {
            return None;
        }
        self.file.seek(SeekFrom::Start(start)).ok()?;
        let mut tail = Vec::new();
        (&mut self.file)
            .take(size - start)
            .read_to_end(&mut tail)
            .ok()?;
        let mut offset = start;
        let mut exits = HashMap::new();
        for line in tail.split_inclusive(|byte| *byte == b'\n') {
            let partial = offset == start && start > self.offset;
            offset += line.len() as u64;
            if partial || !line.ends_with(b"\n") {
                continue;
            }
            if line.starts_with(br#"{"type":"task.terminated""#) {
                if let Ok(Termination { agent_id, info }) = serde_json::from_slice(line) {
                    if agent_id == "main"
                        && info.kind == "process"
                        && info.detached
                        && !info.parent_tool_call_id.is_empty()
                        && matches!(
                            (info.status.as_str(), info.exit_code),
                            ("completed", 0) | ("failed", 1..)
                        )
                    {
                        exits.insert(info.parent_tool_call_id, info.exit_code);
                    }
                }
                continue;
            }
            if !line.starts_with(br#"{"type":"turn.ended""#) {
                continue;
            }
            let end: End = serde_json::from_slice(line).ok()?;
            if end.kind != "turn.ended" || end.agent_id != "main" || end.turn_id != expected {
                continue;
            }
            self.offset = offset;
            self.next = expected.checked_add(1);
            self.exits.extend(exits);
            return match (end.reason.as_str(), end.continuation.as_str()) {
                ("completed", "turn") => Some(Boundary::Next),
                ("completed", "background") => Some(Boundary::Background),
                ("completed", "none") => Some(Boundary::Final),
                ("failed" | "cancelled" | "aborted", _) => Some(Boundary::Failed),
                _ => None,
            };
        }
        None
    }

    pub(super) async fn poll(mut self, observed: Option<u64>) -> Option<(Self, Option<Boundary>)> {
        // The stdout response can race the append. Limit retries to a short window.
        for delay in [0, 25, 75] {
            if delay != 0 {
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
            }
            let result = tokio::task::spawn_blocking(move || {
                let result = self.read(observed);
                (self, result)
            })
            .await
            .ok()?;
            self = result.0;
            if result.1.is_some() || (observed.is_none() && self.next.is_none()) {
                return Some((self, result.1));
            }
        }
        Some((self, None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn only_new_boundaries_of_the_matching_main_session_and_turn_count() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let id = format!("session_{}", uuid::Uuid::new_v4());
        let dir = root.join(".kimi-code/sessions/wd_test").join(&id);
        fs::create_dir_all(dir.join("agents/main")).unwrap();
        let path = dir.join("agents/main/wire.jsonl");
        let mut wire = File::create(&path).unwrap();
        let write_identity = |session: &str, client: &str| {
            fs::write(
                dir.join("state.json"),
                serde_json::json!({
                    "id": session, "cwd": root, "clientKind": client
                })
                .to_string(),
            )
            .unwrap();
        };
        write_identity("wrong", "acp");
        assert!(Cursor::open(root, root, &id).is_none());
        write_identity(&id, "cli");
        assert!(Cursor::open(root, root, &id).is_none());
        write_identity(&id, "acp");
        assert!(Cursor::open(root, &dir, &id).is_none());
        assert!(Cursor::open(root, root, "../wd_test").is_none());
        let end = r#"{"type":"turn.ended","agentId":"main","turnId":2,"reason":"completed","continuation":"turn"}"#;
        writeln!(wire, "{end}").unwrap();
        let mut cursor = Cursor::open(root, root, &id).unwrap();
        writeln!(wire, "{}", end.replace("main", "child")).unwrap();
        writeln!(wire, "{}", end.replace('2', "1")).unwrap();
        assert_eq!(cursor.read(Some(2)), None);
        write!(wire, "{end}").unwrap();
        assert_eq!(cursor.read(Some(2)), None);
        writeln!(wire).unwrap();
        assert_eq!(cursor.read(None), None);
        assert_eq!(cursor.read(Some(2)), Some(Boundary::Next));
        writeln!(wire, "{}", end.replace('2', "4")).unwrap();
        assert_eq!(cursor.read(Some(4)), None);
        writeln!(
            wire,
            "{}",
            end.replace('2', "3").replace("completed", "failed")
        )
        .unwrap();
        assert_eq!(cursor.read(None), Some(Boundary::Failed));
    }
}
