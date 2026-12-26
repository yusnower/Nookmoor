use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use nookmoor_core::models::{AgentProfile, Bot};
use nsh_core::prelude::*;

use crate::domain::links::{self, PreviewKind};
use crate::state::i18n::{self, Locale};

static NEXT_PREVIEW_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BotTab {
    #[default]
    Chat,
    Tasks,
}

impl BotTab {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Tasks => "tasks",
        }
    }

    pub fn parse(value: Option<&str>) -> Self {
        match value {
            Some("tasks") => Self::Tasks,
            _ => Self::Chat,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Route {
    #[default]
    Bots,
    Bot {
        bot_id: String,
        tab: BotTab,
    },
    Chat,
    Conversation {
        id: String,
    },
    Settings,
}

impl Route {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Bots => "bots",
            Self::Bot { .. } => "bot",
            Self::Chat => "chat",
            Self::Conversation { .. } => "conversation",
            Self::Settings => "settings",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum LocalizedText {
    Key(&'static str),
    Text(String),
    With {
        key: &'static str,
        values: Vec<(String, String)>,
    },
}

impl LocalizedText {
    pub fn key(key: &'static str) -> Self {
        Self::Key(key)
    }

    pub fn text(value: impl Into<String>) -> Self {
        Self::Text(value.into())
    }

    pub fn with(key: &'static str, values: &[(&str, &str)]) -> Self {
        Self::With {
            key,
            values: values
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
        }
    }

    pub fn resolve(&self, locale: Locale) -> String {
        match self {
            Self::Key(key) => i18n::t(locale, key),
            Self::Text(text) => text.clone(),
            Self::With { key, values } => {
                let values = values
                    .iter()
                    .map(|(key, value)| (key.as_str(), value.as_str()))
                    .collect::<Vec<_>>();
                i18n::t_with(locale, key, &values)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ConfirmTone {
    #[default]
    Default,
    Danger,
}

pub type ConfirmAction = Rc<dyn Fn()>;
pub type DismissAction = Rc<dyn Fn()>;

#[derive(Clone)]
pub struct PageOverlay {
    pub owner: u64,
    pub dismiss: DismissAction,
}

#[derive(Clone)]
pub struct ConfirmRequest {
    pub title: LocalizedText,
    pub message: LocalizedText,
    pub confirm_label: Option<LocalizedText>,
    pub cancel_label: Option<LocalizedText>,
    pub tone: ConfirmTone,
    pub on_confirm: ConfirmAction,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreviewEntry {
    pub id: String,
    pub kind: PreviewKind,
    pub name: String,
    pub path: Option<String>,
    pub src: Option<String>,
    pub content: Option<String>,
    pub base_path: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenPreviewOptions {
    pub name: Option<String>,
    pub src: Option<String>,
    pub content: Option<String>,
    pub base_path: Option<String>,
}

#[derive(Clone, Copy)]
pub struct UiStore {
    route: Signal<Route>,
    task_drawer_id: Signal<Option<String>>,
    task_drawer_open: Signal<bool>,
    preview_stack: Signal<Vec<PreviewEntry>>,
    confirm: Signal<Option<ConfirmRequest>>,
    bot_modal: Signal<Option<Option<Bot>>>,
    profile_modal: Signal<Option<Option<AgentProfile>>>,
    page_overlay: Signal<Option<PageOverlay>>,
    quota_open: Signal<bool>,
}

impl UiStore {
    pub fn new() -> Self {
        Self {
            route: signal(Route::default()),
            task_drawer_id: signal(None),
            task_drawer_open: signal(false),
            preview_stack: signal(Vec::new()),
            confirm: signal_with(None, SignalEquals::Never),
            bot_modal: signal(None),
            profile_modal: signal(None),
            page_overlay: signal_with(None, SignalEquals::Never),
            quota_open: signal(false),
        }
    }

    pub fn route(&self) -> Route {
        self.route.get()
    }

    pub fn navigate(&self, route: Route) {
        self.page_overlay.set(None);
        self.quota_open.set(false);
        self.route.set(route);
    }

    pub fn quota_open(&self) -> bool {
        self.quota_open.get()
    }

    pub fn toggle_quota(&self) {
        self.quota_open.update(|open| *open = !*open);
    }

    pub fn set_page_overlay(&self, owner: u64, dismiss: DismissAction) {
        self.page_overlay.set(Some(PageOverlay { owner, dismiss }));
    }

    pub fn clear_page_overlay(&self, owner: u64) {
        if self.page_overlay.with_untracked(|overlay| {
            overlay
                .as_ref()
                .is_some_and(|overlay| overlay.owner == owner)
        }) {
            self.page_overlay.set(None);
        }
    }

    pub fn has_overlay(&self) -> bool {
        self.preview_stack.with(|stack| !stack.is_empty())
            || self.confirm.with(|confirm| confirm.is_some())
            || self.page_overlay.with(|overlay| overlay.is_some())
            || self.task_drawer_id.with(|id| id.is_some())
            || self.profile_modal.with(|modal| modal.is_some())
            || self.bot_modal.with(|modal| modal.is_some())
            || self.quota_open()
    }

    pub fn open_bot(&self, bot_id: impl Into<String>, tab: BotTab) {
        self.navigate(Route::Bot {
            bot_id: bot_id.into(),
            tab,
        });
    }

    pub fn open_conversation(&self, id: impl Into<String>) {
        self.navigate(Route::Conversation { id: id.into() });
    }

    pub fn open_settings(&self) {
        self.navigate(Route::Settings);
    }

    pub fn task_drawer_id(&self) -> Option<String> {
        self.task_drawer_id.get()
    }

    pub fn open_task_drawer(&self, task_id: impl Into<String>) {
        self.task_drawer_id.set(Some(task_id.into()));
        self.task_drawer_open.set(true);
    }

    pub fn task_drawer_open(&self) -> bool {
        self.task_drawer_open.get()
    }

    pub fn set_task_drawer_open(&self, open: bool) {
        if self.task_drawer_open.get_untracked() != open {
            self.task_drawer_open.set(open);
        }
    }

    /// Starts the animated exit; the drawer stays mounted until the sheet
    /// reports `Close`.
    pub fn request_close_task_drawer(&self) {
        if self.task_drawer_id.with(|id| id.is_some()) {
            self.task_drawer_open.set(false);
        }
    }

    pub fn finish_close_task_drawer(&self) {
        self.task_drawer_open.set(false);
        self.task_drawer_id.set(None);
    }

    /// Force-removes the drawer (for example after its task was deleted).
    pub fn close_task_drawer(&self) {
        self.task_drawer_open.set(false);
        self.task_drawer_id.set(None);
    }

    pub fn bot_modal(&self) -> Option<Option<Bot>> {
        self.bot_modal.get()
    }

    pub fn open_bot_modal(&self, bot: Option<Bot>) {
        self.bot_modal.set(Some(bot));
    }

    pub fn close_bot_modal(&self) {
        self.bot_modal.set(None);
    }

    pub fn profile_modal(&self) -> Option<Option<AgentProfile>> {
        self.profile_modal.get()
    }

    pub fn open_profile_modal(&self, profile: Option<AgentProfile>) {
        self.profile_modal.set(Some(profile));
    }

    pub fn close_profile_modal(&self) {
        self.profile_modal.set(None);
    }

    pub fn preview_stack(&self) -> Vec<PreviewEntry> {
        self.preview_stack.get()
    }

    pub fn open_path_preview(&self, path: &str, options: OpenPreviewOptions) -> bool {
        let Some(kind) = links::preview_kind_for_path(path) else {
            return false;
        };
        let name = options
            .name
            .unwrap_or_else(|| links::preview_name_for_path(path));
        let base_path = match options.base_path {
            Some(value) => Some(value),
            None if kind == PreviewKind::Markdown => links::directory_of_path(path),
            None => None,
        };
        let entry = PreviewEntry {
            id: next_preview_id(),
            kind,
            name,
            path: Some(path.to_string()),
            src: if kind == PreviewKind::Image {
                options.src
            } else {
                None
            },
            content: if kind == PreviewKind::Markdown {
                options.content
            } else {
                None
            },
            base_path,
        };
        self.preview_stack.update(|stack| stack.push(entry));
        true
    }

    pub fn open_preview(
        &self,
        options: OpenPreviewOptions,
        kind: PreviewKind,
        name: impl Into<String>,
        path: Option<String>,
    ) -> String {
        let id = next_preview_id();
        let base_path = match options.base_path {
            Some(value) => Some(value),
            None if kind == PreviewKind::Markdown => {
                path.as_deref().and_then(links::directory_of_path)
            }
            None => None,
        };
        self.preview_stack.update(|stack| {
            stack.push(PreviewEntry {
                id: id.clone(),
                kind,
                name: name.into(),
                path,
                src: options.src,
                content: options.content,
                base_path,
            })
        });
        id
    }

    pub fn close_preview(&self, id: Option<&str>) {
        self.preview_stack.update(|stack| match id {
            None => {
                stack.pop();
            }
            Some(id) => stack.retain(|entry| entry.id != id),
        });
    }

    pub fn clear_previews(&self) {
        self.preview_stack.update(Vec::clear);
    }

    pub fn confirm_request(&self) -> Option<ConfirmRequest> {
        self.confirm.get()
    }

    pub fn confirm(&self, request: ConfirmRequest) {
        self.confirm.set(Some(request));
    }

    pub fn close_confirm(&self) {
        self.confirm.set(None);
    }

    pub fn accept_confirm(&self) {
        if let Some(request) = self.confirm.get() {
            self.confirm.set(None);
            (request.on_confirm)();
        }
    }

    pub fn close_top_overlay(&self) -> bool {
        if self.quota_open() {
            self.quota_open.set(false);
            return true;
        }
        if self.preview_stack.with(|stack| !stack.is_empty()) {
            self.close_preview(None);
            return true;
        }
        if self.confirm.with(|confirm| confirm.is_some()) {
            self.close_confirm();
            return true;
        }
        if let Some(overlay) = self.page_overlay.get_untracked() {
            (overlay.dismiss)();
            self.clear_page_overlay(overlay.owner);
            return true;
        }
        if self.task_drawer_id.with(|id| id.is_some()) {
            self.request_close_task_drawer();
            return true;
        }
        if self.profile_modal.with(|modal| modal.is_some()) {
            self.close_profile_modal();
            return true;
        }
        if self.bot_modal.with(|modal| modal.is_some()) {
            self.close_bot_modal();
            return true;
        }
        false
    }
}

impl Default for UiStore {
    fn default() -> Self {
        Self::new()
    }
}

fn next_preview_id() -> String {
    format!(
        "preview_{}",
        NEXT_PREVIEW_ID.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_defaults_to_bots_and_parses_tabs() {
        assert_eq!(Route::default(), Route::Bots);
        assert_eq!(BotTab::parse(Some("tasks")), BotTab::Tasks);
        assert_eq!(BotTab::parse(Some("chat")), BotTab::Chat);
        assert_eq!(BotTab::parse(None), BotTab::Chat);
    }
}
