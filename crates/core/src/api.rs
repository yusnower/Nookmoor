//! The single facade the UI talks to.
//!
//! Every signature in this file is **frozen**: the UI crates are written against
//! it. The implementation delegates to the ported desktop commands and ACP
//! engine, running all blocking work on the core's private Tokio runtime.
//!
//! # Runtime contract
//!
//! * Core owns a private multi-thread Tokio runtime. Every method returns a
//!   plain future that can be awaited from any executor (including NSH's), and
//!   all internal work is spawned onto the private runtime.
//! * Events are broadcast as the exact JSON the desktop app used to emit on the
//!   `acp-event` channel: an object carrying `target` and `type`.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{broadcast, oneshot};

use crate::context::State;
use crate::models::{
    AcpTarget, AgentProfile, AgentTestResult, AppData, Attachment, Bot, ConversationPatch,
    CreatedConversation, ProjectInfo, Settings, SharedData, TaskTag,
};

/// Model and reasoning-effort overrides applied before a prompt.
pub type ConfigOverrides = HashMap<String, Value>;

/// One streamed ACP event: `{ "target": { "kind", "id" }, "type": "...", ... }`.
pub type AcpEvent = Value;

const EVENT_BUFFER: usize = 512;
const UI_PREFS_FILE: &str = "ui-prefs.json";

#[derive(Clone, Debug, Default)]
pub struct CoreOptions {
    /// Overrides the application data directory (tests, portable installs).
    pub data_dir: Option<PathBuf>,
}

/// UI-owned preferences that are not part of the persisted `AppData` model.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiPrefs {
    /// Language tag such as `zh-CN`; `None` follows the system language.
    pub locale: Option<String>,
    /// `system`, `light` or `dark`.
    pub appearance: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct CreateTaskInput {
    pub bot_id: String,
    pub prompt: String,
    pub tags: Vec<TaskTag>,
    pub model_id: Option<String>,
    pub attachments: Vec<Attachment>,
    pub config_overrides: Option<ConfigOverrides>,
}

/// Cheap handle to the core. Clone it freely and move clones into async tasks.
#[derive(Clone)]
pub struct Core {
    inner: Arc<CoreInner>,
}

struct CoreInner {
    state: crate::AppHandle,
}

impl Core {
    /// Boots the core: loads (or seeds) persisted data and starts the event bus.
    pub fn start(options: CoreOptions) -> Result<Core, String> {
        let data_dir = match options.data_dir {
            Some(dir) => dir,
            None => match crate::store::data_dir_override() {
                Some(dir)
                    if std::env::var("NOOKMOOR_TEST_ISOLATE").ok().as_deref() == Some("1") =>
                {
                    dir.join("instances")
                        .join(uuid::Uuid::new_v4().simple().to_string())
                }
                Some(dir) => dir,
                None => {
                    let dir = crate::store::default_data_dir()?;
                    crate::store::adopt_legacy_data_if_enabled(&dir)?;
                    dir
                }
            },
        };
        std::fs::create_dir_all(&data_dir)
            .map_err(|error| format!("无法创建应用数据目录：{error}"))?;
        let workspace_dir = crate::store::create_workspace_dir(&data_dir);
        let codex_adapter_path = crate::store::ensure_codex_adapter(&data_dir)?;
        let (events, _) = broadcast::channel(EVENT_BUFFER);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .map_err(|error| format!("无法启动核心运行时：{error}"))?;
        let runtime_handle = runtime.handle().clone();
        let runtime_owner = Some(Arc::new(runtime));
        let state = crate::context::new_state(
            AppData::default(),
            data_dir.clone(),
            workspace_dir,
            codex_adapter_path,
            runtime_handle,
            runtime_owner,
            events,
        );
        let data = crate::store::load_or_seed(&state, &data_dir)?;
        *state.data.lock().unwrap_or_else(|error| error.into_inner()) =
            crate::models::SharedData::new(data);
        *state
            .ui_prefs
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = read_ui_prefs_file(&data_dir);
        Ok(Core {
            inner: Arc::new(CoreInner { state }),
        })
    }

    /// Subscribes to the ACP event stream. Events emitted before subscribing are lost.
    pub fn subscribe(&self) -> broadcast::Receiver<AcpEvent> {
        self.inner.state.events.subscribe()
    }

    /// Last known data snapshot without touching the ACP engine.
    pub fn snapshot(&self) -> AppData {
        self.snapshot_shared().as_ref().clone()
    }

    /// Shared snapshot for the UI: cheap until core state mutates.
    pub fn snapshot_shared(&self) -> Arc<AppData> {
        self.state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .arc()
    }

    /* --------------------------------- bootstrap -------------------------------- */

    pub async fn load_app(&self) -> Result<AppData, String> {
        self.load_app_shared()
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn load_app_shared(&self) -> Result<Arc<AppData>, String> {
        self.on_runtime(|core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::load_app(state).map(SharedData::into_arc)
        })
        .await
    }

    pub async fn reset_demo(&self) -> Result<AppData, String> {
        self.reset_demo_shared()
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn reset_demo_shared(&self) -> Result<Arc<AppData>, String> {
        self.on_runtime(|core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::reset_demo(app.clone(), state)
                .await
                .map(SharedData::into_arc)
        })
        .await
    }

    /* ----------------------------------- bots ----------------------------------- */

    pub async fn save_bot(&self, bot: Bot) -> Result<AppData, String> {
        self.save_bot_shared(bot)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn save_bot_shared(&self, bot: Bot) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::save_bot(app.clone(), state, bot).map(SharedData::into_arc)
        })
        .await
    }

    pub async fn delete_bot(&self, id: String) -> Result<AppData, String> {
        self.delete_bot_shared(id)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn delete_bot_shared(&self, id: String) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::delete_bot(app.clone(), state, id)
                .await
                .map(SharedData::into_arc)
        })
        .await
    }

    pub async fn clear_bot_chat(&self, bot_id: String) -> Result<AppData, String> {
        self.clear_bot_chat_shared(bot_id)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn clear_bot_chat_shared(&self, bot_id: String) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::clear_bot_chat(app.clone(), state, bot_id)
                .await
                .map(SharedData::into_arc)
        })
        .await
    }

    /* --------------------------------- profiles --------------------------------- */

    pub async fn save_profile(&self, profile: AgentProfile) -> Result<AppData, String> {
        self.save_profile_shared(profile)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn save_profile_shared(&self, profile: AgentProfile) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::save_profile(state, profile).map(SharedData::into_arc)
        })
        .await
    }

    pub async fn delete_profile(&self, id: String) -> Result<AppData, String> {
        self.delete_profile_shared(id)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn delete_profile_shared(&self, id: String) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::delete_profile(app.clone(), state, id)
                .await
                .map(SharedData::into_arc)
        })
        .await
    }

    pub async fn test_profile(&self, profile: AgentProfile) -> Result<AgentTestResult, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            crate::commands::test_profile(app, profile).await
        })
        .await
    }

    pub async fn prepare_profile(&self, profile_id: String) -> Result<AppData, String> {
        self.prepare_profile_shared(profile_id)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn prepare_profile_shared(&self, profile_id: String) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::prepare_profile(app.clone(), state, profile_id)
                .await
                .map(SharedData::into_arc)
        })
        .await
    }

    pub async fn refresh_profile_quota(&self, profile_id: String) -> Result<AppData, String> {
        self.refresh_profile_quota_shared(profile_id)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn refresh_profile_quota_shared(
        &self,
        profile_id: String,
    ) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::refresh_profile_quota(app.clone(), state, profile_id)
                .await
                .map(SharedData::into_arc)
        })
        .await
    }

    /* ------------------------------- UI preferences ----------------------------- */

    pub async fn load_ui_prefs(&self) -> Result<UiPrefs, String> {
        Ok(self
            .state()
            .ui_prefs
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone())
    }

    pub async fn save_ui_prefs(&self, prefs: UiPrefs) -> Result<(), String> {
        let app = self.app();
        write_ui_prefs_file(&app.data_dir, &prefs)?;
        *app.ui_prefs
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = prefs;
        Ok(())
    }

    /* --------------------------------- settings --------------------------------- */

    pub async fn save_settings(&self, settings: Settings) -> Result<AppData, String> {
        self.save_settings_shared(settings)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn save_settings_shared(&self, settings: Settings) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::save_settings(state, settings).map(SharedData::into_arc)
        })
        .await
    }

    /* ---------------------------------- chats ---------------------------------- */

    pub async fn create_conversation(
        &self,
        profile_id: String,
    ) -> Result<CreatedConversation, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::create_conversation(state, profile_id)
        })
        .await
    }

    pub async fn create_conversation_id(&self, profile_id: String) -> Result<String, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::create_conversation_id(state, profile_id)
        })
        .await
    }

    pub async fn update_conversation(
        &self,
        id: String,
        patch: ConversationPatch,
    ) -> Result<AppData, String> {
        self.update_conversation_shared(id, patch)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn update_conversation_shared(
        &self,
        id: String,
        patch: ConversationPatch,
    ) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::update_conversation(app.clone(), state, id, patch)
                .map(SharedData::into_arc)
        })
        .await
    }

    pub async fn delete_conversation(&self, id: String) -> Result<AppData, String> {
        self.delete_conversation_shared(id)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn delete_conversation_shared(&self, id: String) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::delete_conversation(app.clone(), state, id)
                .await
                .map(SharedData::into_arc)
        })
        .await
    }

    pub async fn send_message(
        &self,
        conversation_id: String,
        profile_id: String,
        text: String,
        attachments: Vec<Attachment>,
        config_overrides: Option<ConfigOverrides>,
    ) -> Result<AppData, String> {
        self.send_message_shared(
            conversation_id,
            profile_id,
            text,
            attachments,
            config_overrides,
        )
        .await
        .map(|data| data.as_ref().clone())
    }

    pub async fn send_message_shared(
        &self,
        conversation_id: String,
        profile_id: String,
        text: String,
        attachments: Vec<Attachment>,
        config_overrides: Option<ConfigOverrides>,
    ) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::send_message(
                app.clone(),
                state,
                conversation_id,
                profile_id,
                text,
                attachments,
                config_overrides,
            )
            .map(SharedData::into_arc)
        })
        .await
    }

    pub async fn send_bot_message(
        &self,
        bot_id: String,
        text: String,
        attachments: Vec<Attachment>,
        profile_id: Option<String>,
        config_overrides: Option<ConfigOverrides>,
    ) -> Result<AppData, String> {
        self.send_bot_message_shared(bot_id, text, attachments, profile_id, config_overrides)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn send_bot_message_shared(
        &self,
        bot_id: String,
        text: String,
        attachments: Vec<Attachment>,
        profile_id: Option<String>,
        config_overrides: Option<ConfigOverrides>,
    ) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::send_bot_message(
                app.clone(),
                state,
                bot_id,
                text,
                attachments,
                profile_id,
                config_overrides,
            )
            .map(SharedData::into_arc)
        })
        .await
    }

    /* ---------------------------------- tasks ---------------------------------- */

    pub async fn create_task(&self, input: CreateTaskInput) -> Result<AppData, String> {
        self.create_task_shared(input)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn create_task_shared(&self, input: CreateTaskInput) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::create_task(
                app.clone(),
                state,
                input.bot_id,
                input.prompt,
                Some(input.tags),
                input.model_id,
                input.attachments,
                input.config_overrides,
            )
            .map(SharedData::into_arc)
        })
        .await
    }

    pub async fn update_task_tags(
        &self,
        task_id: String,
        tags: Vec<TaskTag>,
    ) -> Result<AppData, String> {
        self.update_task_tags_shared(task_id, tags)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn update_task_tags_shared(
        &self,
        task_id: String,
        tags: Vec<TaskTag>,
    ) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::update_task_tags(state, task_id, tags).map(SharedData::into_arc)
        })
        .await
    }

    pub async fn send_task_message(
        &self,
        task_id: String,
        text: String,
        attachments: Vec<Attachment>,
        profile_id: Option<String>,
        config_overrides: Option<ConfigOverrides>,
    ) -> Result<AppData, String> {
        self.send_task_message_shared(task_id, text, attachments, profile_id, config_overrides)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn send_task_message_shared(
        &self,
        task_id: String,
        text: String,
        attachments: Vec<Attachment>,
        profile_id: Option<String>,
        config_overrides: Option<ConfigOverrides>,
    ) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::send_task_message(
                app.clone(),
                state,
                task_id,
                text,
                attachments,
                profile_id,
                config_overrides,
            )
            .map(SharedData::into_arc)
        })
        .await
    }

    pub async fn retry_task(&self, task_id: String) -> Result<AppData, String> {
        self.retry_task_shared(task_id)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn retry_task_shared(&self, task_id: String) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::retry_task(app.clone(), state, task_id)
                .await
                .map(SharedData::into_arc)
        })
        .await
    }

    pub async fn complete_task(&self, task_id: String) -> Result<AppData, String> {
        self.complete_task_shared(task_id)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn complete_task_shared(&self, task_id: String) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::complete_task(app.clone(), state, task_id)
                .await
                .map(SharedData::into_arc)
        })
        .await
    }

    pub async fn delete_task(&self, task_id: String) -> Result<AppData, String> {
        self.delete_task_shared(task_id)
            .await
            .map(|data| data.as_ref().clone())
    }

    pub async fn delete_task_shared(&self, task_id: String) -> Result<Arc<AppData>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::delete_task(app.clone(), state, task_id)
                .await
                .map(SharedData::into_arc)
        })
        .await
    }

    /* ------------------------------ session control ----------------------------- */

    pub async fn cancel_target(&self, target: AcpTarget) -> Result<(), String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::cancel_target(app.clone(), state, target).await
        })
        .await
    }

    pub async fn answer_permission(
        &self,
        target: AcpTarget,
        request_id: String,
        option_id: Option<String>,
    ) -> Result<(), String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::answer_permission(app.clone(), state, target, request_id, option_id)
                .await
        })
        .await
    }

    pub async fn set_config_option(
        &self,
        target: AcpTarget,
        config_id: String,
        value: Value,
    ) -> Result<(), String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::set_config_option(app.clone(), state, target, config_id, value).await
        })
        .await
    }

    pub async fn set_session_model(
        &self,
        target: AcpTarget,
        model_id: String,
    ) -> Result<(), String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::set_session_model(app.clone(), state, target, model_id).await
        })
        .await
    }

    pub async fn set_session_mode(&self, target: AcpTarget, mode_id: String) -> Result<(), String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let state = State::new(app.as_ref());
            crate::commands::set_session_mode(app.clone(), state, target, mode_id).await
        })
        .await
    }

    /* -------------------------------- filesystem ------------------------------- */

    pub async fn inspect_project(&self, path: String) -> Result<ProjectInfo, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            Ok(crate::commands::inspect_project(app, path))
        })
        .await
    }

    pub async fn search_project_files(
        &self,
        target: Option<AcpTarget>,
        query: String,
    ) -> Result<Vec<String>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            crate::commands::search_project_files(app, target, query).await
        })
        .await
    }

    pub async fn prepare_project_attachment(
        &self,
        target: Option<AcpTarget>,
        path: String,
    ) -> Result<Attachment, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            crate::commands::prepare_project_attachment(app, target, path).await
        })
        .await
    }

    pub async fn prepare_attachments(
        &self,
        paths: Vec<PathBuf>,
    ) -> Result<Vec<Attachment>, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            let paths: Vec<String> = paths
                .into_iter()
                .map(|path| path.to_string_lossy().to_string())
                .collect();
            crate::commands::prepare_attachments(app, paths).await
        })
        .await
    }

    pub async fn pick_folder(&self) -> Result<Option<PathBuf>, String> {
        self.on_runtime(|_| async move {
            Ok(rfd::AsyncFileDialog::new()
                .set_title("选择项目目录")
                .pick_folder()
                .await
                .map(|handle| handle.path().to_path_buf()))
        })
        .await
    }

    pub async fn pick_files(&self, limit: usize) -> Result<Vec<PathBuf>, String> {
        self.on_runtime(move |_| async move {
            let mut paths: Vec<PathBuf> = rfd::AsyncFileDialog::new()
                .set_title("选择附件")
                .pick_files()
                .await
                .unwrap_or_default()
                .iter()
                .map(|handle| handle.path().to_path_buf())
                .collect();
            paths.truncate(limit);
            Ok(paths)
        })
        .await
    }

    pub async fn open_path(&self, path: String) -> Result<(), String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            crate::commands::open_path(app, path)
        })
        .await
    }

    pub async fn open_url(&self, url: String) -> Result<(), String> {
        self.on_runtime(move |_| async move { crate::commands::open_url(url) })
            .await
    }

    pub async fn read_local_image(&self, path: String) -> Result<String, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            crate::commands::read_local_image(app, path)
        })
        .await
    }

    pub async fn read_local_markdown(&self, path: String) -> Result<String, String> {
        self.on_runtime(move |core| async move {
            let app = core.app();
            crate::commands::read_local_markdown(app, path)
        })
        .await
    }

    /* --------------------------------- internals -------------------------------- */

    fn app(&self) -> crate::AppHandle {
        self.inner.state.clone()
    }

    fn state(&self) -> &crate::AppState {
        self.inner.state.as_ref()
    }

    /// Runs `work` on the private runtime and hands the result back as a
    /// runtime-agnostic future.
    fn on_runtime<T, F, Fut>(&self, work: F) -> impl Future<Output = Result<T, String>>
    where
        T: Send + 'static,
        F: FnOnce(Core) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, String>> + Send + 'static,
    {
        let core = self.clone();
        let (sender, receiver) = oneshot::channel();
        self.inner.state.runtime.spawn(async move {
            let _ = sender.send(work(core).await);
        });
        async move { receiver.await.map_err(|_| "核心任务被取消".to_string())? }
    }
}

fn read_ui_prefs_file(data_dir: &Path) -> UiPrefs {
    std::fs::read_to_string(data_dir.join(UI_PREFS_FILE))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn write_ui_prefs_file(data_dir: &Path, prefs: &UiPrefs) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|error| format!("无法创建数据目录：{error}"))?;
    let json = serde_json::to_string_pretty(prefs)
        .map_err(|error| format!("无法序列化界面偏好：{error}"))?;
    std::fs::write(data_dir.join(UI_PREFS_FILE), json)
        .map_err(|error| format!("无法保存界面偏好：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Bot, EnvVar, TaskTag};
    use std::time::Duration;

    fn temp_core() -> (tempfile::TempDir, Core) {
        let dir = tempfile::tempdir().expect("temp dir");
        let core = Core::start(CoreOptions {
            data_dir: Some(dir.path().join("data")),
        })
        .expect("core start");
        (dir, core)
    }

    #[tokio::test]
    async fn start_seeds_workspace_profiles_and_metadata() {
        let (dir, core) = temp_core();
        let data = core.load_app().await.expect("load app");
        assert!(data.bots.len() >= 3);
        assert!(!data.tasks.is_empty());
        let names: Vec<&str> = data.profiles.iter().map(|p| p.name.as_str()).collect();
        for expected in [
            "OpenCode",
            "Codex",
            "Claude Code",
            "Gemini CLI",
            "Kimi Code",
            "MiniMax Code",
            "反重力",
        ] {
            assert!(
                names.contains(&expected),
                "missing preset {expected}: {names:?}"
            );
        }
        assert!(data.profiles.iter().all(|p| !p.name.contains("Demo")));
        let data_dir = dir.path().join("data");
        assert_eq!(data.meta.data_dir, data_dir.to_string_lossy());
        assert_eq!(data.meta.version, crate::store::APP_VERSION);
        assert!(data.meta.desktop);
        assert!(!data.meta.runtime.is_empty());
        assert!(data_dir.join("workspace").is_dir());
        assert!(data_dir.join(crate::store::DATA_FILE).is_file());
        let adapter = crate::store::ensure_codex_adapter(&data_dir).expect("adapter");
        assert!(adapter.is_file());
        assert_eq!(
            crate::store::ensure_codex_adapter(&data_dir).expect("cached adapter"),
            adapter
        );
    }

    #[tokio::test]
    async fn shared_snapshots_reuse_storage_and_copy_on_mutation() {
        let (_dir, core) = temp_core();
        let first = core.snapshot_shared();
        let loaded = core.load_app_shared().await.expect("load app");
        assert!(Arc::ptr_eq(&first, &loaded));

        let mut bot = first.bots[0].clone();
        let previous_name = bot.name.clone();
        bot.name = "Renamed".into();
        let updated = core.save_bot_shared(bot).await.expect("save bot");
        assert!(!Arc::ptr_eq(&first, &updated));
        assert_eq!(first.bots[0].name, previous_name);
        assert!(Arc::ptr_eq(&updated, &core.snapshot_shared()));
        assert_eq!(core.snapshot_shared().bots[0].name, "Renamed");
    }

    fn sample_legacy_data(base: &std::path::Path, bot_id: &str) -> AppData {
        let now = crate::store::now_iso();
        AppData {
            schema_version: 1,
            bots: vec![Bot {
                id: bot_id.into(),
                name: "Legacy".into(),
                role: "role".into(),
                avatar: "lime".into(),
                accent: "lime".into(),
                project_path: base.to_string_lossy().to_string(),
                protocol: String::new(),
                model_id: "profile_opencode".into(),
                tags: Vec::new(),
                created_at: now.clone(),
                updated_at: now.clone(),
            }],
            profiles: crate::store::default_profiles(),
            settings: Settings {
                default_model_id: Some("profile_opencode".into()),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn explicit_data_dir_never_adopts_legacy_data() {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path();
        for (identifier, file_name) in [
            (
                crate::store::LEGACY_CURRENT_IDENTIFIER,
                crate::store::DATA_FILE,
            ),
            (
                crate::store::LEGACY_IDENTIFIER,
                crate::store::LEGACY_DATA_FILE,
            ),
        ] {
            let legacy_dir = base.join(identifier);
            std::fs::create_dir_all(&legacy_dir).unwrap();
            std::fs::write(
                legacy_dir.join(file_name),
                serde_json::to_string(&sample_legacy_data(base, "bot_legacy")).unwrap(),
            )
            .unwrap();
        }
        let new_dir = base.join("explicit-data-dir");
        {
            let _lock = crate::store::ENV_LOCK
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let old = std::env::var_os(crate::store::ADOPT_LEGACY_ENV);
            std::env::set_var(crate::store::ADOPT_LEGACY_ENV, "1");
            let core = Core::start(CoreOptions {
                data_dir: Some(new_dir.clone()),
            })
            .expect("core start");
            let data = core.load_app().await.unwrap();
            assert!(!data.bots.iter().any(|bot| bot.id == "bot_legacy"));
            assert!(data.bots.iter().any(|bot| bot.id == "bot_atlas"));
            assert!(new_dir.join(crate::store::DATA_FILE).is_file());
            match old {
                Some(value) => std::env::set_var(crate::store::ADOPT_LEGACY_ENV, value),
                None => std::env::remove_var(crate::store::ADOPT_LEGACY_ENV),
            }
        }
    }

    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn data_dir_env_override_isolated_from_legacy_adoption() {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path();
        let legacy_dir = base.join(crate::store::LEGACY_CURRENT_IDENTIFIER);
        std::fs::create_dir_all(&legacy_dir).unwrap();
        let legacy_raw = serde_json::to_string(&sample_legacy_data(base, "bot_legacy")).unwrap();
        std::fs::write(legacy_dir.join(crate::store::DATA_FILE), &legacy_raw).unwrap();

        let custom_dir = base.join("custom-data");
        {
            let _lock = crate::store::ENV_LOCK
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let old_dir = std::env::var_os(crate::store::DATA_DIR_ENV);
            let old_adopt = std::env::var_os(crate::store::ADOPT_LEGACY_ENV);
            std::env::set_var(crate::store::DATA_DIR_ENV, &custom_dir);
            std::env::set_var(crate::store::ADOPT_LEGACY_ENV, "1");
            let core = Core::start(CoreOptions::default()).expect("core start");
            let data = core.load_app().await.unwrap();
            assert_eq!(data.meta.data_dir, custom_dir.to_string_lossy());
            assert!(!data.bots.iter().any(|bot| bot.id == "bot_legacy"));
            assert!(data.bots.iter().any(|bot| bot.id == "bot_atlas"));
            assert!(custom_dir.join(crate::store::DATA_FILE).is_file());
            assert!(base
                .join(crate::APP_IDENTIFIER)
                .join(crate::store::DATA_FILE)
                .is_file());
            assert_eq!(
                std::fs::read_to_string(legacy_dir.join(crate::store::DATA_FILE)).unwrap(),
                legacy_raw
            );
            match old_dir {
                Some(value) => std::env::set_var(crate::store::DATA_DIR_ENV, value),
                None => std::env::remove_var(crate::store::DATA_DIR_ENV),
            }
            match old_adopt {
                Some(value) => std::env::set_var(crate::store::ADOPT_LEGACY_ENV, value),
                None => std::env::remove_var(crate::store::ADOPT_LEGACY_ENV),
            }
        }
    }

    #[tokio::test]
    async fn ui_preferences_persist_across_restarts() {
        let (dir, core) = temp_core();
        assert_eq!(core.load_ui_prefs().await.unwrap().locale, None);
        let prefs = UiPrefs {
            locale: Some("zh-CN".into()),
            appearance: Some("dark".into()),
        };
        core.save_ui_prefs(prefs.clone()).await.unwrap();
        assert_eq!(core.load_ui_prefs().await.unwrap().locale, prefs.locale);
        drop(core);
        let restarted = Core::start(CoreOptions {
            data_dir: Some(dir.path().join("data")),
        })
        .expect("restart");
        let loaded = restarted.load_ui_prefs().await.unwrap();
        assert_eq!(loaded.locale.as_deref(), Some("zh-CN"));
        assert_eq!(loaded.appearance.as_deref(), Some("dark"));
    }

    #[test]
    fn test_instances_have_independent_data_directories() {
        let dir = tempfile::tempdir().expect("temp dir");
        let _lock = crate::store::ENV_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let previous_dir = std::env::var_os(crate::store::DATA_DIR_ENV);
        let previous_isolate = std::env::var_os("NOOKMOOR_TEST_ISOLATE");
        std::env::set_var(crate::store::DATA_DIR_ENV, dir.path());
        std::env::set_var("NOOKMOOR_TEST_ISOLATE", "1");
        let first = Core::start(CoreOptions::default()).expect("first core");
        let second = Core::start(CoreOptions::default()).expect("second core");
        assert_ne!(
            first.snapshot().meta.data_dir,
            second.snapshot().meta.data_dir
        );
        assert!(first
            .snapshot()
            .meta
            .data_dir
            .starts_with(&dir.path().to_string_lossy().to_string()));
        match previous_dir {
            Some(value) => std::env::set_var(crate::store::DATA_DIR_ENV, value),
            None => std::env::remove_var(crate::store::DATA_DIR_ENV),
        }
        match previous_isolate {
            Some(value) => std::env::set_var("NOOKMOOR_TEST_ISOLATE", value),
            None => std::env::remove_var("NOOKMOOR_TEST_ISOLATE"),
        }
    }

    #[tokio::test]
    async fn local_preview_and_url_rules_are_enforced() {
        let (dir, core) = temp_core();
        let data_dir = dir.path().join("data");
        let md = data_dir.join("note.md");
        std::fs::write(&md, "# 标题\n正文").unwrap();
        assert_eq!(
            core.read_local_markdown(md.to_string_lossy().to_string())
                .await
                .unwrap(),
            "# 标题\n正文"
        );
        let txt = data_dir.join("note.txt");
        std::fs::write(&txt, "plain").unwrap();
        assert!(core
            .read_local_markdown(txt.to_string_lossy().to_string())
            .await
            .is_err());
        let nul = data_dir.join("nul.md");
        std::fs::write(&nul, [b'#', b' ', 0]).unwrap();
        assert!(core
            .read_local_markdown(nul.to_string_lossy().to_string())
            .await
            .is_err());
        let large = data_dir.join("large.md");
        std::fs::write(&large, vec![b'a'; 1024 * 1024 + 1]).unwrap();
        assert!(core
            .read_local_markdown(large.to_string_lossy().to_string())
            .await
            .unwrap_err()
            .contains("1 MB"));
        #[cfg(unix)]
        {
            let link = data_dir.join("link.md");
            std::os::unix::fs::symlink(&md, &link).unwrap();
            assert!(core
                .read_local_markdown(link.to_string_lossy().to_string())
                .await
                .is_err());
        }

        let image = data_dir.join("pixel.png");
        std::fs::write(&image, [137u8, 80, 78, 71]).unwrap();
        let url = core
            .read_local_image(image.to_string_lossy().to_string())
            .await
            .unwrap();
        assert!(url.starts_with("data:image/png;base64,"));

        for bad in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "data:text/html,hi",
        ] {
            assert!(core.open_url(bad.to_string()).await.is_err());
        }
        assert!(core
            .open_path(data_dir.join("missing").to_string_lossy().to_string())
            .await
            .is_err());
    }

    #[tokio::test]
    async fn workspace_file_search_and_attachment_limits() {
        let (dir, core) = temp_core();
        let workspace = dir.path().join("data").join("workspace");
        for index in 0..35 {
            std::fs::write(workspace.join(format!("file-{index:02}.md")), "x").unwrap();
        }
        let found = core
            .search_project_files(None, String::new())
            .await
            .unwrap();
        assert_eq!(found.len(), 30);
        assert!(found.iter().all(|path| !path.starts_with('/')));

        let file = dir.path().join("note.txt");
        std::fs::write(&file, "attachment body").unwrap();
        let attachments = core.prepare_attachments(vec![file]).await.unwrap();
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].name, "note.txt");
        assert_eq!(attachments[0].kind, "text");
        assert_eq!(attachments[0].text.as_deref(), Some("attachment body"));

        let too_many: Vec<PathBuf> = (0..9)
            .map(|index| dir.path().join(format!("missing-{index}")))
            .collect();
        assert!(core
            .prepare_attachments(too_many)
            .await
            .unwrap_err()
            .contains("最多添加 8 个附件"));
    }

    #[tokio::test]
    async fn facade_runs_task_turn_then_waits_for_user_completion() {
        let (dir, core) = temp_core();
        let data_dir = dir.path().join("data");
        let project_dir = dir.path().join("project");
        std::fs::create_dir_all(&project_dir).unwrap();
        std::fs::write(project_dir.join("AGENTS.md"), "# Test\n").unwrap();
        let agent_path = crate::store::materialize_demo_agent(&data_dir).expect("demo agent");
        let profile = AgentProfile {
            id: "profile_core_test".into(),
            name: "Core Test Agent".into(),
            description: String::new(),
            command: "node".into(),
            args: vec![agent_path.to_string_lossy().to_string()],
            env: vec![EnvVar {
                key: "NOOKMOOR_TEST_WATCHDOG".into(),
                value: "1".into(),
            }],
            proxy: String::new(),
            accent: "lime".into(),
            enabled: true,
            max_concurrent: 5,
            is_demo: false,
            cached_meta: None,
            cached_meta_updated_at: None,
            created_at: crate::store::now_iso(),
            updated_at: crate::store::now_iso(),
        };
        core.save_profile(profile).await.unwrap();
        let bot = Bot {
            id: "bot_core_test".into(),
            name: "Forge".into(),
            role: "实现".into(),
            avatar: "🛠️".into(),
            accent: "sky".into(),
            project_path: project_dir.to_string_lossy().to_string(),
            protocol: String::new(),
            model_id: "profile_core_test".into(),
            tags: Vec::new(),
            created_at: crate::store::now_iso(),
            updated_at: crate::store::now_iso(),
        };
        core.save_bot(bot).await.unwrap();

        let mut events = core.subscribe();
        let snapshot = core
            .create_task(CreateTaskInput {
                bot_id: "bot_core_test".into(),
                prompt: "修复登录页按钮遮挡问题，并补上加载状态".into(),
                tags: vec![TaskTag::text("stage", "QA")],
                model_id: None,
                attachments: vec![],
                config_overrides: None,
            })
            .await
            .unwrap();
        let task_id = snapshot.tasks[0].id.clone();
        let finished = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let event = events.recv().await.expect("event");
                if event["type"] == "turn_finished" && event["target"]["id"] == task_id.as_str() {
                    return event;
                }
            }
        })
        .await
        .expect("turn finished");
        assert!(finished["error"].is_null() || finished["error"] == Value::Null);

        let after = core.snapshot();
        let task = after.tasks.iter().find(|t| t.id == task_id).unwrap();
        assert_eq!(task.status, "review");
        assert_eq!(task.tags, vec![TaskTag::text("stage", "QA")]);
        assert_eq!(task.permission_history.len(), 1);
        assert_eq!(
            task.permission_history[0].decision.as_ref().unwrap()["optionId"],
            "allow_always"
        );

        let done = core.complete_task(task_id.clone()).await.unwrap();
        let task = done.tasks.iter().find(|t| t.id == task_id).unwrap();
        assert_eq!(task.status, "done");
        assert_eq!(task.stop_reason.as_deref(), Some("manual"));

        core.delete_task(task_id).await.unwrap();
    }
}
