//! Model, agent and reasoning-effort picker state shared by the chat composer
//! and the task board composer. The picker is stateless UI over the current
//! `AppData` snapshot; only the pending choices live in signals.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use nookmoor_core::models::{AcpTarget, AppData, SessionMeta};
use nsh_core::prelude::*;

use crate::features::chat::logic;
use crate::features::chat::ChatMode;
use crate::state::AppStore;

/// What the picker follows when it has no pending choice.
#[derive(Clone, Debug)]
pub(crate) enum PickerSource {
    /// A conversation, Bot chat or task thread: follows the persisted target.
    Target { mode: ChatMode, target_id: String },
    /// The task board composer: follows the Bot's default profile.
    Bot { bot_id: String },
}

/// Shared picker handle. Every field is a signal or a `Stored` cell, so the
/// handle is `Copy` and closures can capture it freely.
#[derive(Clone, Copy)]
pub(crate) struct ModelPicker {
    app: AppStore,
    source: Stored<PickerSource>,
    /// Memoized draft metadata: the stream signal changes on every text delta,
    /// but downstream bindings only run when the session meta itself changes.
    draft_meta: Memo<Option<SessionMeta>>,
    pub profile_id: Signal<String>,
    default_source: Stored<Option<String>>,
    pub pending_model: Signal<Option<String>>,
    pub pending_weight: Signal<Option<String>>,
    pub pending_fast: Signal<Option<bool>>,
    pub open: Signal<bool>,
    profile_preparing: Stored<HashSet<String>>,
    quota_inflight: Stored<HashSet<String>>,
    quota_failed_at: Stored<HashMap<String, i64>>,
    catalog_checked_at: Stored<HashMap<String, i64>>,
}

impl ModelPicker {
    pub fn new(app: AppStore, source: PickerSource) -> Self {
        let draft_source = source.clone();
        let draft_meta = computed(move || match &draft_source {
            PickerSource::Target { mode, target_id } => app.draft_meta(&AcpTarget {
                kind: match mode {
                    ChatMode::Conversation => "conversation",
                    ChatMode::BotChat => "bot_chat",
                    ChatMode::Task => "task",
                }
                .into(),
                id: target_id.clone(),
            }),
            PickerSource::Bot { .. } => None,
        });
        let this = Self {
            app,
            source: stored(source),
            draft_meta,
            profile_id: signal(String::new()),
            default_source: stored(None),
            pending_model: signal(None),
            pending_weight: signal(None),
            pending_fast: signal(None),
            open: signal(false),
            profile_preparing: stored(HashSet::new()),
            quota_inflight: stored(HashSet::new()),
            quota_failed_at: stored(HashMap::new()),
            catalog_checked_at: stored(HashMap::new()),
        };
        untracked(|| this.app.with_data(|data| this.sync(data)));
        this
    }

    fn persisted_profile_id(&self, data: &AppData) -> Option<String> {
        match self.source.with(|source| source.clone()) {
            PickerSource::Target { mode, target_id } => {
                logic::persisted_target_profile_id(data, mode, &target_id)
            }
            PickerSource::Bot { bot_id } => data
                .bots
                .iter()
                .find(|bot| bot.id == bot_id)
                .map(|bot| bot.model_id.clone())
                .filter(|id| !id.trim().is_empty()),
        }
    }

    /// Keeps the picker profile valid against the profile list, matching the
    /// legacy fallback chain (persisted model -> default -> first).
    pub fn sync(&self, data: &AppData) {
        let persisted = self.persisted_profile_id(data);
        let source = self.source.with(|source| source.clone());
        let watch_default = match &source {
            PickerSource::Target {
                mode: ChatMode::BotChat,
                target_id,
            } => {
                let target = AcpTarget {
                    kind: "bot_chat".into(),
                    id: target_id.clone(),
                };
                let running = self.app.draft_running(&target);
                Some(running)
            }
            PickerSource::Bot { .. } => Some(false),
            _ => None,
        };
        if let Some(running) = watch_default {
            let previous = self.default_source.with(|source| source.clone());
            if previous.as_deref() != persisted.as_deref() {
                self.default_source
                    .with(|source| *source = persisted.clone());
                if previous.is_some() && !running {
                    self.reset_to(data, persisted.as_deref());
                }
            }
        }
        let profiles = logic::enabled_profiles(data);
        if profiles.is_empty() {
            if !self.profile_id.get_untracked().is_empty() {
                self.profile_id.set(String::new());
                self.pending_model.set(None);
                self.pending_weight.set(None);
                self.pending_fast.set(None);
            }
            return;
        }
        let current = self.profile_id.get_untracked();
        let still_valid =
            !current.is_empty() && profiles.iter().any(|profile| profile.id == current);
        if !still_valid {
            self.reset_to(data, persisted.as_deref());
        }
    }

    fn reset_to(&self, data: &AppData, persisted: Option<&str>) {
        let next = logic::pick_profile(data, persisted)
            .map(|profile| profile.id)
            .unwrap_or_default();
        self.profile_id.set(next);
        self.pending_model.set(None);
        self.pending_weight.set(None);
        self.pending_fast.set(None);
    }

    /// Sync picker state whenever the app snapshot changes.
    pub fn watch(&self) {
        let this = *self;
        effect(move || {
            this.app.with_data(|_| ());
            set_timeout(Duration::ZERO, move || {
                this.app.with_data(|data| this.sync(data));
            });
        });
    }

    /// The effective session meta: draft first, then a persisted meta of the
    /// same profile, then the profile's cached catalog.
    pub fn current_meta(&self, data: &AppData) -> Option<SessionMeta> {
        let selected_id = self.profile_id.get();
        let selected = data
            .profiles
            .iter()
            .find(|profile| profile.id == selected_id)
            .cloned();
        let source = self.source.with(|source| source.clone());
        let (persisted_profile, persisted_meta, draft_meta) = match source {
            PickerSource::Target { mode, target_id } => {
                let persisted_profile = logic::persisted_target_profile_id(data, mode, &target_id);
                let (_, persisted_meta) = logic::persisted_target_meta(data, mode, &target_id);
                (persisted_profile, persisted_meta, self.draft_meta.get())
            }
            PickerSource::Bot { .. } => (None, None, None),
        };
        logic::resolve_meta(
            draft_meta.as_ref(),
            persisted_profile.as_deref(),
            persisted_meta.as_ref(),
            selected.as_ref(),
        )
    }

    pub fn set_open(&self, open: bool) {
        self.open.set(open);
        if open {
            self.app.with_data(|data| {
                self.sync(data);
                let id = self.profile_id.get_untracked();
                self.maybe_prepare_profile(&id);
                self.maybe_refresh_quota(&id);
            });
        }
    }

    /// Applies a model choice without dismissing the picker: the user can
    /// keep changing models, effort and fast mode until clicking outside.
    pub fn select_model(&self, profile_id: &str, model_id: Option<String>) {
        self.apply_profile_switch(profile_id);
        self.pending_model.set(model_id);
    }

    pub fn select_weight(&self, profile_id: &str, weight_id: String) {
        self.apply_profile_switch(profile_id);
        self.pending_weight.set(Some(weight_id));
    }

    /// Toggles fast mode for a profile without closing the picker.
    pub fn set_fast(&self, profile_id: &str, enabled: bool) {
        self.apply_profile_switch(profile_id);
        self.pending_fast.set(Some(enabled));
    }

    fn apply_profile_switch(&self, profile_id: &str) {
        if profile_id != self.profile_id.get_untracked() {
            self.profile_id.set(profile_id.to_string());
            self.pending_model.set(None);
            self.pending_weight.set(None);
            self.pending_fast.set(None);
        }
        self.maybe_prepare_profile(profile_id);
    }

    /// Prepares a profile catalog while browsing the picker pane.
    pub fn prepare_profile_catalog(&self, profile_id: &str) {
        self.maybe_prepare_profile(profile_id);
    }

    fn maybe_prepare_profile(&self, profile_id: &str) {
        if profile_id.is_empty()
            || !self
                .profile_preparing
                .with(|set| set.insert(profile_id.to_string()))
        {
            return;
        }
        let stale = self.app.with_data(|data| {
            data.profiles
                .iter()
                .find(|profile| profile.id == profile_id)
                .is_some_and(|profile| logic::is_profile_catalog_stale(profile, logic::now_ms()))
        });
        if !stale {
            self.profile_preparing.with(|set| set.remove(profile_id));
            return;
        }
        let app = self.app;
        let this = *self;
        let id = profile_id.to_string();
        let id_for_work = id.clone();
        app.run_then(
            move |core| async move { Ok(core.prepare_profile_shared(id_for_work).await) },
            move |app, result| {
                let _ = this
                    .profile_preparing
                    .try_with(|set| set.remove(&id))
                    .is_some();
                if let Ok(_data) = result {
                    app.refresh();
                }
            },
        );
    }

    /// The composer indicator asks for a quota refresh when the cache is
    /// stale; the result lands in the snapshot through `refresh`.
    pub fn maybe_refresh_quota(&self, profile_id: &str) {
        if profile_id.is_empty() {
            return;
        }
        let now = logic::now_ms();
        let updated_at = self.app.with_data(|data| {
            data.profile_quotas
                .get(profile_id)
                .map(|quota| quota.updated_at.clone())
        });
        let failed_recently = self
            .quota_failed_at
            .with(|failed| failed.get(profile_id).is_some_and(|at| now - *at < 120_000));
        if !logic::is_quota_stale(updated_at.as_deref(), now)
            || failed_recently
            || !self
                .quota_inflight
                .with(|set| set.insert(profile_id.to_string()))
        {
            return;
        }
        let app = self.app;
        let this = *self;
        let id = profile_id.to_string();
        let id_for_work = id.clone();
        app.run_then(
            move |core| async move { Ok(core.refresh_profile_quota_shared(id_for_work).await) },
            move |app, result| {
                let failed = result.is_err();
                let touched = this
                    .quota_inflight
                    .try_with(|set| set.remove(&id))
                    .is_some();
                if !touched {
                    return;
                }
                if failed {
                    this.quota_failed_at
                        .try_with(|failed| failed.insert(id.clone(), logic::now_ms()));
                } else {
                    app.refresh();
                }
            },
        );
    }

    /// The legacy periodic housekeeping: refresh a stale quota and a stale
    /// model catalog for the selected profile. Re-schedules itself until
    /// the view is disposed.
    pub fn start_periodic_refresh(&self) {
        let this = *self;
        set_timeout(Duration::from_secs(2), move || {
            let profile_id = this.app.with_data(|data| {
                untracked(|| this.sync(data));
                this.profile_id.get_untracked()
            });
            if !profile_id.is_empty() {
                this.maybe_refresh_quota(&profile_id);
                let now = logic::now_ms();
                let due = this.catalog_checked_at.with(|checked| {
                    now - checked.get(&profile_id).copied().unwrap_or(0) >= 60 * 60 * 1000
                });
                if due {
                    this.catalog_checked_at
                        .with(|checked| checked.insert(profile_id.clone(), now));
                    this.maybe_prepare_profile(&profile_id);
                }
            }
            this.start_periodic_refresh();
        });
    }
}
