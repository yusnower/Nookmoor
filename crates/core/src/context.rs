//! Core-owned state, events and context shared by the application, with no UI dependency.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;

use crate::{AppHandle, AppState};

/// Borrowed access to the shared core state, mirroring the old command argument.
pub struct State<'a, T> {
    value: &'a T,
}

impl<'a, T> State<'a, T> {
    pub fn new(value: &'a T) -> Self {
        Self { value }
    }
}

impl<T> Clone for State<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for State<'_, T> {}

impl<T> Deref for State<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value
    }
}

/// The small subset of the old `Manager` trait the ported logic uses.
pub trait Manager {
    fn state(&self) -> State<'_, AppState>;
    fn try_state(&self) -> Option<State<'_, AppState>>;
    fn path(&self) -> PathResolver;
}

impl Manager for AppHandle {
    fn state(&self) -> State<'_, AppState> {
        State::new(self.as_ref())
    }

    fn try_state(&self) -> Option<State<'_, AppState>> {
        Some(State::new(self.as_ref()))
    }

    fn path(&self) -> PathResolver {
        PathResolver
    }
}

pub struct PathResolver;

impl PathResolver {
    pub fn home_dir(&self) -> Result<PathBuf, String> {
        Ok(crate::store::system_home_dir())
    }
}

/// The old backend emitted one `acp-event` channel; core fans the same JSON out
/// on its broadcast bus.
pub trait Emitter {
    fn emit(&self, event: &str, payload: Value) -> Result<(), String>;
}

impl Emitter for AppHandle {
    fn emit(&self, event: &str, payload: Value) -> Result<(), String> {
        if event == "acp-event" {
            if let Some(hook) = self
                .event_hook
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .as_ref()
            {
                hook(&payload);
            }
            let _ = self.events.send(payload);
        }
        Ok(())
    }
}

/// Builds a `file://` URL for an absolute path without pulling in a URL crate.
pub fn file_url_from_path(path: &Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !raw.starts_with('/') {
        out.push('/');
    }
    for byte in raw.bytes() {
        let safe =
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/' | b':');
        if safe {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    Some(out)
}

/// Creates the shared state handle used by tests and by [`Core::start`](crate::Core::start).
pub fn new_state(
    data: crate::models::AppData,
    data_dir: PathBuf,
    workspace_dir: PathBuf,
    codex_adapter_path: PathBuf,
    runtime: tokio::runtime::Handle,
    runtime_owner: Option<Arc<tokio::runtime::Runtime>>,
    events: tokio::sync::broadcast::Sender<Value>,
) -> AppHandle {
    let acp = crate::acp::AcpManager::new();
    acp.set_runtime(runtime.clone());
    Arc::new(AppState {
        data: std::sync::Mutex::new(crate::models::SharedData::new(data)),
        data_dir,
        workspace_dir,
        codex_adapter_path,
        acp,
        events,
        event_hook: std::sync::Mutex::new(None),
        runtime,
        runtime_owner,
        ui_prefs: std::sync::Mutex::new(crate::api::UiPrefs::default()),
    })
}
