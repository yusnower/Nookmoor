//! Nookmoor core: everything that is not UI.
//!
//! The crate owns the ACP engine (JSON-RPC over stdio to local agent CLIs), the
//! persisted data model, the built-in `nookmoor` MCP server and the single
//! facade the UI talks to ([`Core`]). It has no NSH or other UI dependency, so
//! it can be tested headlessly.
//!
//! Layering: `models` (pure data) <- `store` (persistence and migrations)
//! <- `acp` (sessions, turns, permissions) <- `api` (the [`Core`] facade).

pub mod acp;
pub mod api;
pub(crate) mod commands;
pub(crate) mod context;
pub mod mcp;
pub mod models;
pub mod project_files;
pub mod store;
pub mod task_metadata;

use thiserror as _;
use tracing as _;

#[cfg(test)]
mod acp_tests;

/// Bundle identifier used for the application data directory.
pub const APP_IDENTIFIER: &str = "dev.nookmoor.desktop";

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub use api::{AcpEvent, ConfigOverrides, Core, CoreOptions, CreateTaskInput, UiPrefs};
pub use mcp::run_stdio as run_mcp_stdio;
pub use models::*;

/// Cheap shared handle to the core's mutable state, also used as the old
/// desktop `AppHandle` in the ported ACP/store/MCP logic.
pub type AppHandle = Arc<AppState>;

pub struct AppState {
    pub data: Mutex<SharedData>,
    pub data_dir: PathBuf,
    pub workspace_dir: PathBuf,
    pub codex_adapter_path: PathBuf,
    pub acp: acp::AcpManager,
    pub events: tokio::sync::broadcast::Sender<serde_json::Value>,
    /// Synchronous observer used by headless tests to capture events before they return.
    #[allow(clippy::type_complexity)]
    pub event_hook: Mutex<Option<Arc<dyn Fn(&serde_json::Value) + Send + Sync>>>,
    pub runtime: tokio::runtime::Handle,
    /// Keeps the private multi-thread runtime alive for as long as the state.
    pub runtime_owner: Option<Arc<tokio::runtime::Runtime>>,
    pub ui_prefs: Mutex<UiPrefs>,
}

impl Drop for AppState {
    fn drop(&mut self) {
        if let Some(owner) = self.runtime_owner.take() {
            // Dropping a Tokio runtime from inside an async context panics with a blocking
            // shutdown check; background shutdown is safe from any executor.
            match Arc::try_unwrap(owner) {
                Ok(runtime) => runtime.shutdown_background(),
                Err(owner) => drop(owner),
            }
        }
    }
}
