use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};

use nookmoor_core::models::{AcpTarget, AppData, Attachment};
use nookmoor_core::{Core, CoreOptions, UiPrefs};
use nsh_core::{platform::Appearance, prelude::*};
use serde_json::Value;

use crate::domain::format::truncate;
use crate::domain::task_acp::task_progress;
use crate::state::i18n::{self, I18n, Locale};
use crate::state::stream::{StreamDraft, StreamState};

static NEXT_NOTICE_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq)]
pub enum LoadStatus {
    Loading,
    Ready,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeTone {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub id: u64,
    pub title: String,
    pub message: String,
    pub tone: NoticeTone,
}

#[derive(Clone, Debug, Default)]
pub struct ComposerState {
    pub text: String,
    pub selection: (u32, u32),
    pub attachments: Vec<Attachment>,
}

#[derive(Clone, Copy)]
pub struct AppStore {
    owner: Owner,
    core: Stored<Option<Core>>,
    data: Signal<AppData>,
    streams: Signal<StreamState>,
    status: Signal<LoadStatus>,
    i18n: Signal<I18n>,
    appearance: Signal<Appearance>,
    notices: Signal<Vec<Notice>>,
    refresh_generation: Stored<u64>,
    composers: Stored<HashMap<String, ComposerState>>,
}

impl AppStore {
    fn spawn_root<T: 'static>(&self, future: impl Future<Output = T> + 'static) {
        self.owner.run(|| {
            spawn(future);
        });
    }

    pub fn boot(options: CoreOptions) -> Self {
        let store = Self::empty();
        store.start(options);
        store
    }

    pub fn restart(&self) {
        self.start(CoreOptions::default());
    }

    fn start(&self, options: CoreOptions) {
        self.core.with(|slot| *slot = None);
        self.status.set(LoadStatus::Loading);
        let store = *self;
        self.spawn_root(async move {
            let started = blocking(move || Core::start(options)).await;
            let core = match started {
                Ok(Ok(core)) => core,
                Ok(Err(error)) => {
                    store.status.set(LoadStatus::Failed(error));
                    return;
                }
                Err(error) => {
                    store.status.set(LoadStatus::Failed(error.to_string()));
                    return;
                }
            };
            store.core.with(|slot| *slot = Some(core.clone()));
            store.load_preferences(core.clone()).await;
            store.listen(core.clone());
            match core.load_app().await {
                Ok(data) => {
                    store.data.set(data);
                    store.status.set(LoadStatus::Ready);
                }
                Err(error) => store.status.set(LoadStatus::Failed(error)),
            }
        });
    }

    pub fn with_core(core: Core) -> Self {
        let store = Self::empty();
        store.data.set(core.snapshot());
        store.core.with(|slot| *slot = Some(core.clone()));
        store.status.set(LoadStatus::Ready);
        store.listen(core);
        store
    }

    fn empty() -> Self {
        Self {
            owner: Owner::current(),
            core: stored(None),
            data: signal(AppData::default()),
            streams: signal_with(StreamState::new(), SignalEquals::Never),
            status: signal(LoadStatus::Loading),
            i18n: signal(I18n::new(None)),
            appearance: signal(Appearance::System),
            notices: signal(Vec::new()),
            refresh_generation: stored(0),
            composers: stored(HashMap::new()),
        }
    }

    pub fn composer(&self, target: &AcpTarget) -> ComposerState {
        self.composers
            .with(|composers| composers.get(&target.key()).cloned().unwrap_or_default())
    }

    pub fn save_composer(&self, target: &AcpTarget, state: ComposerState) {
        self.composers.with(|composers| {
            if state.text.is_empty() && state.attachments.is_empty() {
                composers.remove(&target.key());
            } else {
                composers.insert(target.key(), state);
            }
        });
    }

    pub fn core(&self) -> Option<Core> {
        self.core.with(|core| core.clone())
    }

    pub fn data(&self) -> AppData {
        self.data.get()
    }

    pub fn with_data<R>(&self, read: impl FnOnce(&AppData) -> R) -> R {
        self.data.with(read)
    }

    pub fn status(&self) -> LoadStatus {
        self.status.get()
    }

    pub fn streams(&self) -> StreamState {
        self.streams.get()
    }

    pub fn draft(&self, target: &AcpTarget) -> Option<StreamDraft> {
        self.streams.with(|streams| streams.draft(target).cloned())
    }

    pub fn locale(&self) -> Locale {
        self.i18n.with(|i18n| i18n.locale)
    }

    pub fn locale_preference(&self) -> Option<Locale> {
        self.i18n.with(|i18n| i18n.preference)
    }

    pub fn t(&self, key: &str) -> String {
        i18n::t(self.locale(), key)
    }

    pub fn t_with(&self, key: &str, values: &[(&str, &str)]) -> String {
        i18n::t_with(self.locale(), key, values)
    }

    pub fn notices(&self) -> Vec<Notice> {
        self.notices.get()
    }

    pub fn dismiss_notice(&self, id: u64) {
        self.notices
            .update(|notices| notices.retain(|notice| notice.id != id));
    }

    pub fn notify(&self, title: String, message: String, tone: NoticeTone) {
        let mut expiry = None;
        self.notices.update(|notices| {
            if let Some(existing) = notices
                .iter_mut()
                .find(|notice| notice.title == title && notice.message == message)
            {
                existing.tone = tone;
                return;
            }
            let id = NEXT_NOTICE_ID.fetch_add(1, Ordering::Relaxed);
            notices.push(Notice {
                id,
                title,
                message,
                tone,
            });
            expiry = Some(id);
            if notices.len() > 4 {
                let excess = notices.len() - 4;
                notices.drain(..excess);
            }
        });
        if let Some(id) = expiry {
            let store = *self;
            set_timeout(std::time::Duration::from_millis(4200), move || {
                store.dismiss_notice(id);
            });
        }
    }

    pub fn report_error(&self, raw: String) {
        let message = i18n::error_message(self.locale(), &raw);
        self.notify(
            self.t("notification.failed"),
            truncate(&message, 110),
            NoticeTone::Error,
        );
    }

    pub fn appearance(&self) -> Appearance {
        self.appearance.get()
    }

    pub fn set_appearance(&self, appearance: Appearance) {
        nsh_core::element::set_color_scheme(appearance);
        self.appearance.set(appearance);
        self.save_preferences();
    }

    pub fn set_locale_preference(&self, preference: Option<Locale>) {
        self.i18n.set(I18n::new(preference));
        self.save_preferences();
    }

    fn save_preferences(&self) {
        let prefs = UiPrefs {
            locale: self
                .locale_preference()
                .map(|locale| locale.tag().to_string()),
            appearance: match self.appearance() {
                Appearance::System => None,
                Appearance::Light => Some("light".to_string()),
                Appearance::Dark => Some("dark".to_string()),
            },
        };
        self.run_void(move |core| async move { core.save_ui_prefs(prefs).await });
    }

    async fn load_preferences(&self, core: Core) {
        if let Ok(prefs) = core.load_ui_prefs().await {
            let preference = prefs.locale.as_deref().and_then(Locale::parse);
            self.i18n.set(I18n::new(preference));
            let appearance = match prefs.appearance.as_deref() {
                Some("light") => Appearance::Light,
                Some("dark") => Appearance::Dark,
                _ => Appearance::System,
            };
            nsh_core::element::set_color_scheme(appearance);
            self.appearance.set(appearance);
        }
    }

    pub fn apply_snapshot(&self, data: AppData) {
        self.data.set(data);
        self.status.set(LoadStatus::Ready);
    }

    /// Runs `f` after `delay` under the root owner, so timers scheduled from
    /// short-lived event listener owners still fire. Uses the app clock
    /// (`set_timeout`), matching other NSH timers in tests and on devices.
    pub fn set_timeout_root(&self, delay: std::time::Duration, f: impl FnOnce() + 'static) {
        self.owner.run(|| {
            set_timeout(delay, f);
        });
    }

    pub fn refresh(&self) {
        let Some(core) = self.core() else {
            return;
        };
        let generation = self.refresh_generation.with(|generation| {
            *generation += 1;
            *generation
        });
        let store = *self;
        self.spawn_root(async move {
            if let Ok(data) = core.load_app().await {
                let current = store_generation(&store);
                if current == generation {
                    store.data.set(data);
                    store.status.set(LoadStatus::Ready);
                }
            }
        });
    }

    pub fn run_snapshot<F, Fut>(&self, work: F)
    where
        F: FnOnce(Core) -> Fut + 'static,
        Fut: Future<Output = Result<AppData, String>> + 'static,
    {
        self.run_then(work, |store, data| {
            store.data.set(data);
            store.status.set(LoadStatus::Ready);
        });
    }

    pub fn run_void<F, Fut>(&self, work: F)
    where
        F: FnOnce(Core) -> Fut + 'static,
        Fut: Future<Output = Result<(), String>> + 'static,
    {
        self.run_then(work, |_, _| {});
    }

    pub fn run_then<T, F, Fut>(&self, work: F, then: impl FnOnce(Self, T) + 'static)
    where
        T: 'static,
        F: FnOnce(Core) -> Fut + 'static,
        Fut: Future<Output = Result<T, String>> + 'static,
    {
        let Some(core) = self.core() else {
            self.report_error("Core is not ready".to_string());
            return;
        };
        let store = *self;
        self.spawn_root(async move {
            match work(core).await {
                Ok(value) => then(store, value),
                Err(error) => store.report_error(error),
            }
        });
    }

    pub fn run_with<T, F, Fut>(&self, work: F, then: impl FnOnce(Self, Result<T, String>) + 'static)
    where
        T: 'static,
        F: FnOnce(Core) -> Fut + 'static,
        Fut: Future<Output = Result<T, String>> + 'static,
    {
        let Some(core) = self.core() else {
            self.report_error("Core is not ready".to_string());
            return;
        };
        let store = *self;
        self.spawn_root(async move {
            let result = work(core).await;
            if let Err(error) = &result {
                store.report_error(error.clone());
            }
            then(store, result);
        });
    }

    pub fn prime_draft(
        &self,
        target: AcpTarget,
        message_id: Option<String>,
        agent_name: Option<String>,
        local_continue: bool,
    ) {
        self.streams
            .update(|streams| streams.prime_draft(target, message_id, agent_name, local_continue));
    }

    pub fn prime_draft_if_idle(
        &self,
        target: AcpTarget,
        message_id: Option<String>,
        agent_name: Option<String>,
        local_continue: bool,
    ) {
        self.streams.update(|streams| {
            streams.prime_draft_if_idle(target, message_id, agent_name, local_continue)
        });
    }

    pub fn mark_draft_cancelling(&self, target: &AcpTarget) {
        self.streams
            .update(|streams| streams.mark_draft_cancelling(target));
    }

    pub fn clear_draft_cancelling(&self, target: &AcpTarget, turn_token: Option<&str>) {
        self.streams
            .update(|streams| streams.clear_draft_cancelling(target, turn_token));
    }

    pub fn clear_draft(
        &self,
        target: &AcpTarget,
        message_id: Option<&str>,
        turn_token: Option<&str>,
    ) {
        self.streams
            .update(|streams| streams.clear_draft(target, message_id, turn_token));
    }

    fn listen(&self, core: Core) {
        let store = *self;
        store.spawn_root(async move {
            let mut events = core.subscribe();
            loop {
                match events.recv().await {
                    Ok(event) => store.handle_acp_event(event),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => store.refresh(),
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    fn handle_acp_event(&self, event: Value) {
        let mut finished_token = None;
        self.streams
            .update(|streams| finished_token = streams.apply_event(&event));
        let event_type = event
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();

        if matches!(
            event_type.as_str(),
            "task_title_updated" | "task_tags_updated" | "task_updated"
        ) {
            self.refresh();
            return;
        }

        if event_type == "permission_request" {
            if self.data.with(|data| data.settings.notifications) {
                let tool_title = event
                    .get("request")
                    .and_then(|request| request.pointer("/toolCall/title"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| self.t("notification.permission"));
                self.notify(
                    self.t("notification.approve"),
                    truncate(&tool_title, 90),
                    NoticeTone::Warning,
                );
            }
            return;
        }

        if event_type != "turn_finished" {
            return;
        }
        let Some(target) = event
            .get("target")
            .cloned()
            .and_then(|value| serde_json::from_value::<AcpTarget>(value).ok())
        else {
            return;
        };
        let message_id = event
            .get("messageId")
            .and_then(Value::as_str)
            .map(str::to_string);
        let error = event
            .get("error")
            .and_then(Value::as_str)
            .map(str::to_string);
        let cancelled = event
            .get("cancelled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let Some(core) = self.core() else {
            return;
        };
        let store = *self;
        self.spawn_root(async move {
            if let Ok(data) = core.load_app().await {
                store.data.set(data);
            }
            store.streams.update(|streams| {
                streams.clear_draft(&target, message_id.as_deref(), finished_token.as_deref())
            });
            store.after_turn_finished(&target, error, cancelled);
        });
    }

    fn after_turn_finished(&self, target: &AcpTarget, error: Option<String>, cancelled: bool) {
        if let Some(error) = error {
            if !cancelled {
                self.report_error(error);
                return;
            }
        }
        if cancelled || !self.data.with(|data| data.settings.notifications) || target.kind != "task"
        {
            return;
        }
        let Some(task) = self
            .data
            .with(|data| data.tasks.iter().find(|task| task.id == target.id).cloned())
        else {
            return;
        };
        if task.status != "review" {
            return;
        }
        let still_running = self.streams.with(|streams| {
            streams
                .draft(target)
                .map(|draft| draft.running)
                .unwrap_or(false)
        });
        if still_running {
            return;
        }
        let bot_name = self.data.with(|data| {
            data.bots
                .iter()
                .find(|bot| bot.id == task.bot_id)
                .map(|bot| bot.name.clone())
                .unwrap_or_else(|| "Bot".to_string())
        });
        if task_progress(&task, "review", None).uncertain {
            self.notify(
                self.t("task.incompleteTurn"),
                task.title,
                NoticeTone::Warning,
            );
        } else {
            let review_message = if task.title.trim().is_empty() {
                self.t("notification.confirm")
            } else {
                self.t_with("notification.reviewTitle", &[("title", &task.title)])
            };
            self.notify(
                self.t_with("notification.review", &[("name", &bot_name)]),
                review_message,
                NoticeTone::Success,
            );
        }
    }
}

fn store_generation(store: &AppStore) -> u64 {
    store.refresh_generation.with(|generation| *generation)
}
