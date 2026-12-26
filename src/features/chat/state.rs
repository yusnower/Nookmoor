//! Per-mount chat controller: owns the composer, mention, picker and
//! thread signals and turns UI events into `AppStore` / `UiStore` calls.
//!
//! The controller is a `Copy` handle like the stores; every field is a
//! signal or a `Stored` cell so closures capture it freely. It never talks
//! to `nookmoor_core` directly — all core calls go through `AppStore`'s
//! async helpers, and all navigation/preview routing through `UiStore`.

use std::rc::Rc;
use std::time::Duration;

use nookmoor_core::models::{AcpTarget, Attachment, SessionMeta};
use nsh_core::prelude::*;

use crate::domain::links::{self, LinkTarget, PreviewKind};
use crate::domain::mentions::{
    apply_bot_mention_selection, apply_mention_selection, insert_mention_trigger,
};
use crate::features::chat::logic;
use crate::features::chat::picker::{ModelPicker, PickerSource};
use crate::features::chat::{ChatMode, ChatViewOptions};
use crate::features::mention::{mention_segments, MentionItem, MentionSegment, MentionState};
use crate::state::i18n;
use crate::state::{AppStore, ComposerState, NoticeTone, UiStore};
use crate::ui::inputs::TextMirror;

/// How the composer tells a submit from a mention-consumed Enter: the
/// platform reports `on_key_press("Enter")` before `on_submit`.
const KEY_ENTER: &str = "Enter";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BotInfoCard {
    pub bot_id: String,
    pub anchor: Bounds<Points>,
}

#[derive(Clone, Copy)]
pub(crate) struct ChatController {
    pub app: AppStore,
    pub ui: UiStore,
    options: Stored<ChatViewOptions>,

    /* ------------------------------- composer ------------------------------ */
    pub text: Signal<String>,
    /// The latest live selection (user moves, IME composition, programmatic
    /// edits) used by mentions and send logic.
    pub selection: Signal<(u32, u32)>,
    /// Only selections the app set itself, bound to the input's
    /// `selected_range` prop so ordinary caret moves are never echoed back as
    /// native selection commands (which would disturb IME and add work).
    pub program_selection: Signal<(u32, u32)>,
    selection_lock: Stored<Option<((u32, u32), std::time::Instant)>>,
    pub attachments: Signal<Vec<Attachment>>,
    pub preparing: Signal<u32>,
    pub sending_new: Signal<bool>,
    text_mirror: TextMirror,

    /* -------------------------------- mention ------------------------------ */
    pub mention: MentionState,
    mention_retarget: Signal<Option<(usize, usize)>>,
    pub mention_info: Signal<Option<BotInfoCard>>,

    /* -------------------------------- picker ------------------------------- */
    pub picker: ModelPicker,

    /* ------------------------------ permissions ---------------------------- */
    pub permission_busy: Signal<Option<String>>,
    pub permission_error: Signal<Option<String>>,

    /* -------------------------------- thread ------------------------------- */
    pub at_bottom: Signal<bool>,
    pub open_activities: Signal<Vec<String>>,
    pub copied_id: Signal<Option<String>>,
    pub list_ref: ElementRef,
}

impl ChatController {
    pub fn new(app: AppStore, ui: UiStore, options: ChatViewOptions) -> Self {
        let composer = app.composer(&options.target);
        let text = signal(composer.text.clone());
        let text_mirror = TextMirror::bind(Rc::new(move || text.get()));
        let picker = ModelPicker::new(
            app,
            PickerSource::Target {
                mode: options.mode,
                target_id: options.target.id.clone(),
            },
        );
        let this = Self {
            app,
            ui,
            options: stored(options),
            text,
            text_mirror,
            selection: signal(composer.selection),
            program_selection: signal(composer.selection),
            selection_lock: stored(None),
            attachments: signal(composer.attachments),
            preparing: signal(0),
            sending_new: signal(false),
            mention: MentionState::new(),
            mention_retarget: signal(None),
            mention_info: signal(None),
            picker,
            permission_busy: signal(None),
            permission_error: signal(None),
            at_bottom: signal(true),
            open_activities: signal(Vec::new()),
            copied_id: signal(None),
            list_ref: element_ref(),
        };
        this.picker.watch();
        let target = this.target();
        let target_selection = target.clone();
        effect(move || {
            let selection = this.selection.get_untracked();
            this.app.save_composer(
                &target,
                ComposerState {
                    text: this.text.get(),
                    selection,
                    attachments: this.attachments.get(),
                },
            );
        });
        effect(move || {
            // Caret moves should not clone the draft text and attachments into
            // the composer map; only the saved selection changes.
            this.app
                .save_composer_selection(&target_selection, this.selection.get());
        });
        this
    }

    /* --------------------------------- basics ------------------------------ */

    pub fn target(&self) -> AcpTarget {
        self.options.get().target
    }

    pub fn mode(&self) -> ChatMode {
        self.options.get().mode
    }

    /// The visible composer text bound to the native input (composition-safe).
    pub fn input_value(&self) -> String {
        self.text_mirror.display()
    }

    /// The directory relative links and @ mentions resolve against:
    /// the explicit option, else the mode's natural project directory.
    pub fn base_path(&self) -> Option<String> {
        let options = self.options.get();
        options
            .base_path
            .clone()
            .filter(|path| !path.trim().is_empty())
            .or_else(|| {
                self.app.with_data(|data| match options.mode {
                    ChatMode::Conversation => data
                        .conversations
                        .iter()
                        .find(|conversation| conversation.id == options.target.id)
                        .and_then(|conversation| conversation.cwd.clone())
                        .filter(|path| !path.trim().is_empty()),
                    ChatMode::BotChat => data
                        .bots
                        .iter()
                        .find(|bot| bot.id == options.target.id)
                        .map(|bot| bot.project_path.clone())
                        .filter(|path| !path.trim().is_empty()),
                    ChatMode::Task => data
                        .tasks
                        .iter()
                        .find(|task| task.id == options.target.id)
                        .and_then(|task| {
                            data.bots
                                .iter()
                                .find(|bot| bot.id == task.bot_id)
                                .map(|bot| bot.project_path.clone())
                        })
                        .filter(|path| !path.trim().is_empty()),
                })
            })
    }

    pub fn draft_permission(&self) -> Option<nookmoor_core::models::PermissionRequestInfo> {
        self.app.draft_permission(&self.target())
    }

    pub fn has_draft(&self) -> bool {
        self.app.has_draft(&self.target())
    }

    pub fn draft_running(&self) -> bool {
        self.app.draft_running(&self.target())
    }

    pub fn draft_cancelling(&self) -> bool {
        self.app.draft_cancelling(&self.target())
    }

    /// Whether the owning view is still mounted. `AppStore::run_then`
    /// callbacks fire after awaits, when the user may already have
    /// navigated away and disposed this view's signals; every callback
    /// that writes page state checks this first (root-store work like
    /// `refresh` and error notices still runs regardless).
    fn alive(&self) -> bool {
        self.mention.alive()
    }

    /* ------------------------------ composer ------------------------------- */

    pub fn can_send(&self) -> bool {
        logic::can_send(
            self.sending_new.get(),
            &self.picker.profile_id.get(),
            self.preparing.get(),
            &self.text.get(),
            &self.attachments.get(),
        )
    }

    /// The text changed (user edit, paste or programmatic set).
    pub fn on_composer_change(&self, value: &str, sel_start: usize, sel_end: usize) {
        if self.mention.retarget.get_untracked() {
            self.mention.retarget.set(false);
            self.mention_retarget.set(None);
        }
        if !self.text_mirror.input_changed(value) {
            return;
        }
        let previous = self.text.get_untracked();
        if self.text_mirror.is_composing() {
            self.text.set(value.to_string());
            self.mention.clear();
            return;
        }
        let inferred = logic::infer_edit_caret(&previous, value);
        // Shift+Enter landed a newline: continue Markdown lists/quotes.
        if value.len() == previous.len() + 1
            && value.as_bytes().get(inferred.wrapping_sub(1)) == Some(&b'\n')
        {
            if let Some(next) = logic::shift_enter_continuation(value, inferred) {
                let caret_utf16 = logic::byte_offset_to_utf16(&next.value, next.selection_start);
                self.text.set(next.value);
                self.set_selection_programmatic(caret_utf16 as u32, caret_utf16 as u32);
                self.mention.clear();
                return;
            }
        }
        let _ = (sel_start, sel_end);
        self.text.set(value.to_string());
        if sel_start != sel_end {
            self.mention.clear();
            return;
        }
        self.update_mention_from_input(value, inferred);
    }

    /// Return pressed (plain Enter; the platform never reports this while
    /// an IME composition is confirming).
    pub fn on_composer_submit(&self) {
        if self.mention.ate_enter.get_untracked() {
            self.mention.ate_enter.set(false);
            return;
        }
        self.send();
    }

    /// Keys the platform reports on the input: characters, `Backspace`,
    /// `Enter`, `Escape`, `ArrowUp` / `ArrowDown`. Returns true when the
    /// mention menu consumed the key.
    pub fn on_composer_key(&self, key: &str) -> bool {
        if !self.mention_open() {
            return false;
        }
        match key {
            "ArrowDown" | "ArrowUp" => {
                self.mention
                    .move_active(if key == "ArrowDown" { 1 } else { -1 });
                true
            }
            "Escape" => {
                self.mention.dismiss();
                self.mention_retarget.set(None);
                true
            }
            "ArrowLeft" | "ArrowRight" | "Home" | "End" => {
                self.mention.dismiss();
                false
            }
            KEY_ENTER => {
                // With no suggestions, Enter falls through to `on_submit`
                // and sends, as in the legacy composer.
                if self.mention.items.get_untracked().is_empty() {
                    return false;
                }
                self.mention.ate_enter.set(true);
                self.select_mention_item(self.mention.active.get_untracked());
                true
            }
            _ => false,
        }
    }

    pub fn on_composition_change(&self, composing: bool) {
        if composing {
            self.text_mirror.begin_composition();
            self.mention.clear();
            crate::ui::inputs::composition_started(self.mention.anchor_ref);
        } else {
            self.text_mirror.end_composition(self.text.get_untracked());
            crate::ui::inputs::composition_ended();
        }
    }

    pub fn on_selection_change(&self, start: u32, end: u32) {
        let next = (start, end);
        let ignore = self.selection_lock.with(|slot| {
            let Some((expected, at)) = *slot else {
                return false;
            };
            if next == expected {
                *slot = None;
                return true;
            }
            if at.elapsed() < Duration::from_millis(250) {
                return true;
            }
            *slot = None;
            false
        });
        if !ignore {
            self.selection.set(next);
        }
    }

    fn set_selection_programmatic(&self, start: u32, end: u32) {
        let next = (start, end);
        let changed = self.program_selection.get_untracked() != next;
        if changed {
            self.selection_lock.with(|slot| {
                *slot = Some((next, std::time::Instant::now()));
            });
            self.program_selection.set(next);
        } else {
            // The bound prop did not change (the same programmatic range is
            // being applied again after the user moved the caret); carry the
            // range on the input's ref so its command still runs after the
            // batch's value.
            self.mention.anchor_ref.set_selection(start, end);
        }
        self.selection.set(next);
    }

    pub fn set_composer_text(&self, value: String) {
        let caret_utf16 = logic::byte_offset_to_utf16(&value, value.len()) as u32;
        self.text.set(value);
        self.set_selection_programmatic(caret_utf16, caret_utf16);
        self.mention_retarget.set(None);
        self.mention.clear();
    }

    fn clear_composer(&self) {
        self.text.set(String::new());
        self.set_selection_programmatic(0, 0);
        self.attachments.set(Vec::new());
        self.mention_retarget.set(None);
        self.mention.clear();
    }

    fn restore_composer(&self, text: String, attachments: Vec<Attachment>) {
        let caret = logic::byte_offset_to_utf16(&text, text.len()) as u32;
        self.text.set(text);
        self.set_selection_programmatic(caret, caret);
        self.attachments.set(attachments);
        self.mention_retarget.set(None);
        self.mention.clear();
    }

    /* -------------------------------- mention ------------------------------ */

    pub fn mention_open(&self) -> bool {
        self.mention.is_open(self.sending_new.get())
    }

    /// What the mention search scopes to: nothing for a not-yet-created
    /// conversation (the core then searches the shared workspace), else the
    /// chat target so the core searches the Bot's project directory.
    fn mention_search_target(&self) -> Option<AcpTarget> {
        let options = self.options.get();
        if options.mode == ChatMode::Conversation && options.target.id == "new" {
            None
        } else {
            Some(options.target.clone())
        }
    }

    fn mention_exclude_bot(&self) -> Option<String> {
        let options = self.options.get();
        match options.mode {
            ChatMode::BotChat => Some(options.target.id.clone()),
            ChatMode::Task => self.app.with_data(|data| {
                data.tasks
                    .iter()
                    .find(|task| task.id == options.target.id)
                    .map(|task| task.bot_id.clone())
            }),
            ChatMode::Conversation => None,
        }
    }

    fn update_mention_from_input(&self, value: &str, caret: usize) {
        self.mention.update_from_input(
            self.app,
            self.mention_search_target(),
            self.mention_exclude_bot(),
            value,
            caret,
            self.sending_new.get_untracked(),
        );
    }

    /// Inserts `@` at the caret (with a space after an email-like prefix)
    /// and opens the mention menu.
    pub fn trigger_mention(&self) {
        if self.sending_new.get_untracked() {
            return;
        }
        let value = self.text.get_untracked();
        let (start, end) = self.selection.get_untracked();
        let start = logic::utf16_offset_to_byte(&value, start as usize);
        let end = logic::utf16_offset_to_byte(&value, end as usize);
        let (next, caret, _at) = insert_mention_trigger(&value, start, end);
        let caret_utf16 = logic::byte_offset_to_utf16(&next, caret) as u32;
        self.text.set(next.clone());
        self.set_selection_programmatic(caret_utf16, caret_utf16);
        self.mention.clear();
        self.update_mention_from_input(&next, caret);
    }

    pub fn select_mention_item(&self, index: usize) {
        let Some(item) = self.mention.items.get_untracked().get(index).cloned() else {
            return;
        };
        self.select_mention(item);
    }

    /// Bot mention tokens present in the current composer text.
    pub fn composer_bot_mentions(&self) -> Vec<(usize, usize, MentionItem)> {
        let text = self.text.get();
        if !text.contains('@') {
            return Vec::new();
        }
        self.app.with_data(|data| {
            mention_segments(&text, &data.bots)
                .into_iter()
                .filter_map(|segment| match segment {
                    MentionSegment::Bot { start, end, item } => Some((start, end, item)),
                    _ => None,
                })
                .collect()
        })
    }

    /// Opens the Bot picker to replace the mention at `start..end`.
    pub fn begin_retarget_mention(&self, start: usize, end: usize) {
        if self.sending_new.get_untracked() {
            return;
        }
        let exclude = self.mention_exclude_bot();
        self.mention_retarget.set(Some((start, end)));
        self.mention.begin_retarget(self.app, exclude);
    }

    pub fn select_mention(&self, item: MentionItem) {
        let ate_enter = self.mention.ate_enter.get_untracked();
        if let Some((start, end)) = self.mention_retarget.get_untracked() {
            let value = self.text.get_untracked();
            if start <= end
                && end <= value.len()
                && value.is_char_boundary(start)
                && value.is_char_boundary(end)
            {
                if let MentionItem::Bot { name, .. } = item {
                    let mut replacement = format!("@{name}");
                    let existing_space = value[end..].starts_with(' ');
                    if !existing_space {
                        replacement.push(' ');
                    }
                    let mut next = String::with_capacity(value.len());
                    next.push_str(&value[..start]);
                    next.push_str(&replacement);
                    next.push_str(&value[end..]);
                    let caret = start + replacement.len() + usize::from(existing_space);
                    let caret_utf16 = logic::byte_offset_to_utf16(&next, caret) as u32;
                    self.text.set(next);
                    self.set_selection_programmatic(caret_utf16, caret_utf16);
                }
            }
            self.mention_retarget.set(None);
            self.mention.clear();
            self.mention.ate_enter.set(ate_enter);
            return;
        }
        let Some(mention) = self.mention.query.get_untracked() else {
            return;
        };
        let value = self.text.get_untracked();
        match item {
            MentionItem::File(path) => {
                let (next, caret) = apply_mention_selection(&value, &mention, &path);
                let caret_utf16 = logic::byte_offset_to_utf16(&next, caret) as u32;
                self.text.set(next);
                self.set_selection_programmatic(caret_utf16, caret_utf16);
                self.mention.clear();
                self.add_project_file(path);
            }
            MentionItem::Bot { name, .. } => {
                let (next, caret) = apply_bot_mention_selection(&value, &mention, &name);
                let caret_utf16 = logic::byte_offset_to_utf16(&next, caret) as u32;
                self.text.set(next);
                self.set_selection_programmatic(caret_utf16, caret_utf16);
                self.mention.clear();
            }
        }
        // Keep the Enter-consumed marker across `clear()` so the submit event
        // that follows this key press does not send the message as well.
        self.mention.ate_enter.set(ate_enter);
    }

    pub fn show_bot_info(&self, bot_id: String, anchor: Point<Points>) {
        self.mention_info.set(Some(BotInfoCard {
            bot_id,
            anchor: Bounds {
                origin: Point {
                    x: anchor.x,
                    y: anchor.y,
                },
                size: Size {
                    width: Points(1.0),
                    height: Points(1.0),
                },
            },
        }));
    }

    pub fn dismiss_bot_info(&self) {
        if self.mention_info.get_untracked().is_some() {
            self.mention_info.set(None);
        }
    }

    /* ------------------------------ attachments ---------------------------- */

    fn remaining_slots(&self) -> usize {
        logic::MAX_ATTACHMENTS.saturating_sub(self.attachments.get_untracked().len())
    }

    fn begin_preparing(&self) {
        self.preparing
            .set(self.preparing.get_untracked().saturating_add(1));
    }

    fn end_preparing(&self) {
        self.preparing
            .set(self.preparing.get_untracked().saturating_sub(1));
    }

    fn notify_attachment_failure(&self, message: String) {
        self.app
            .notify(self.app.t("attachment.failed"), message, NoticeTone::Error);
    }

    fn notify_attachment_limit(&self) {
        self.app.notify(
            self.app.t("attachment.limit"),
            self.app.t_with(
                "attachment.max",
                &[("count", &logic::MAX_ATTACHMENTS.to_string())],
            ),
            NoticeTone::Warning,
        );
    }

    fn append_incoming(&self, incoming: Vec<Attachment>) {
        if incoming.is_empty() {
            return;
        }
        let checked = logic::validate_incoming_images(incoming);
        for attachment in &checked.oversized {
            self.notify_attachment_failure(
                self.app
                    .t_with("attachment.imageTooLarge", &[("name", &attachment.name)]),
            );
        }
        for attachment in &checked.empty {
            self.notify_attachment_failure(
                self.app
                    .t_with("attachment.emptyImage", &[("name", &attachment.name)]),
            );
        }
        if checked.accepted.is_empty() {
            return;
        }
        let mut next = self.attachments.get_untracked();
        let rejected = logic::append_attachments(&mut next, checked.accepted);
        self.attachments.set(next);
        if !rejected.is_empty() {
            self.notify_attachment_limit();
        }
    }

    pub fn remove_attachment(&self, id: &str) {
        self.attachments
            .update(|attachments| attachments.retain(|attachment| attachment.id != id));
    }

    /// The composer attachment button: a native file picker, then prepare.
    pub fn add_attachments_from_picker(&self) {
        if self.remaining_slots() == 0 {
            self.notify_attachment_limit();
            return;
        }
        let remaining = self.remaining_slots();
        self.begin_preparing();
        let app = self.app;
        let this = *self;
        app.run_then(
            move |core| async move {
                let outcome: Result<Vec<Attachment>, String> = async {
                    let paths = core.pick_files(remaining).await?;
                    if paths.is_empty() {
                        return Ok(Vec::new());
                    }
                    core.prepare_attachments(paths).await
                }
                .await;
                Ok(outcome)
            },
            move |app, result| {
                if let Err(error) = &result {
                    this.notify_attachment_failure(i18n::error_message(app.locale(), error));
                }
                if !this.alive() {
                    return;
                }
                this.end_preparing();
                if let Ok(attachments) = result {
                    this.append_incoming(attachments);
                }
            },
        );
    }

    /// Files dropped on the composer (or paths pasted from a file manager).
    pub fn add_attachments_from_paths(&self, paths: Vec<String>) {
        let cleaned: Vec<String> = paths
            .into_iter()
            .filter(|path| !path.trim().is_empty())
            .collect();
        if cleaned.is_empty() {
            return;
        }
        let remaining = self.remaining_slots();
        if remaining == 0 {
            self.notify_attachment_limit();
            return;
        }
        if cleaned.len() > remaining {
            self.notify_attachment_limit();
        }
        let selected: Vec<std::path::PathBuf> = cleaned
            .into_iter()
            .take(remaining)
            .map(std::path::PathBuf::from)
            .collect();
        let selected_len = selected.len();
        self.begin_preparing();
        let app = self.app;
        let this = *self;
        app.run_then(
            move |core| async move { Ok(core.prepare_attachments(selected).await) },
            move |app, result| {
                if let Err(error) = &result {
                    this.notify_attachment_failure(i18n::error_message(app.locale(), error));
                }
                if !this.alive() {
                    return;
                }
                this.end_preparing();
                if let Ok(prepared) = result {
                    if prepared.len() < selected_len {
                        this.notify_attachment_failure(this.app.t("attachment.dropFailed"));
                    }
                    this.append_incoming(prepared);
                }
            },
        );
    }

    /// Images pasted from the clipboard.
    pub fn add_pasted_images(&self, images: Vec<(String, Vec<u8>)>) {
        if images.is_empty() {
            return;
        }
        if self.remaining_slots() == 0 {
            self.notify_attachment_limit();
            return;
        }
        let mut prepared = Vec::new();
        for (mime, bytes) in images {
            match logic::prepare_clipboard_image(&mime, &bytes) {
                Ok(attachment) => prepared.push(attachment),
                Err(logic::ClipboardImageError::Empty { name }) => {
                    self.notify_attachment_failure(
                        self.app.t_with("attachment.emptyImage", &[("name", &name)]),
                    );
                }
                Err(logic::ClipboardImageError::TooLarge { name }) => {
                    self.notify_attachment_failure(
                        self.app
                            .t_with("attachment.imageTooLarge", &[("name", &name)]),
                    );
                }
            }
        }
        self.append_incoming(prepared);
    }

    /// A @ mention choice: prepare the project file against the target.
    pub fn add_project_file(&self, path: String) {
        if self.remaining_slots() == 0 {
            self.notify_attachment_limit();
            return;
        }
        let target = self.mention_search_target();
        self.begin_preparing();
        let app = self.app;
        let this = *self;
        app.run_then(
            move |core| async move { Ok(core.prepare_project_attachment(target, path).await) },
            move |app, result| {
                if let Err(error) = &result {
                    this.notify_attachment_failure(i18n::error_message(app.locale(), error));
                }
                if !this.alive() {
                    return;
                }
                this.end_preparing();
                if let Ok(attachment) = result {
                    this.append_incoming(vec![attachment]);
                }
            },
        );
    }

    /// Handles a paste event: image files become data-url attachments,
    /// `file:` URLs become path attachments, text keeps its default paste.
    pub fn on_composer_paste(
        &self,
        text: &str,
        files: Vec<(String, String, Vec<u8>)>,
        uris: Vec<String>,
    ) {
        let _ = text;
        let mut images = Vec::new();
        for (name, mime, bytes) in files {
            if logic::is_image_candidate(&name, Some(&mime)) {
                images.push((mime, bytes));
            }
        }
        if !images.is_empty() {
            self.add_pasted_images(images);
            return;
        }
        if !uris.is_empty() {
            let paths: Vec<String> = uris
                .iter()
                .map(|uri| links::resolve_local_path(uri, None))
                .collect();
            self.add_attachments_from_paths(paths);
        }
    }

    /* --------------------------------- sending ----------------------------- */

    pub fn send(&self) {
        let this = *self;
        if crate::ui::inputs::defer_until_composition_ends(move || this.send()) {
            return;
        }
        self.send_now();
    }

    fn send_now(&self) {
        let (profile_id, meta, agent_name) = self.app.with_data(|data| {
            self.picker.sync(data);
            let id = self.picker.profile_id.get_untracked();
            let meta = if id.is_empty() {
                None
            } else {
                self.picker.current_meta(data)
            };
            let name = data
                .profiles
                .iter()
                .find(|profile| profile.id == id)
                .map(|profile| profile.name.clone());
            (id, meta, name)
        });
        if profile_id.is_empty() {
            return;
        }
        let text = self.text.get();
        let attachments = self.attachments.get();
        if !logic::can_send(
            self.sending_new.get(),
            &profile_id,
            self.preparing.get(),
            &text,
            &attachments,
        ) {
            return;
        }
        if self.mode() == ChatMode::Conversation && self.target().id == "new" {
            self.send_new_conversation(
                profile_id,
                meta,
                agent_name.unwrap_or_default(),
                text,
                attachments,
            );
            return;
        }
        let context = logic::send_context(
            &profile_id,
            meta.as_ref(),
            self.picker.pending_model.get().as_deref(),
            self.picker.pending_weight.get().as_deref(),
            self.picker.pending_fast.get(),
        );
        let target = self.target();
        let mode = self.mode();
        let should_prime = !self.draft_running();
        let primed_target = target.clone();
        if should_prime {
            self.app
                .prime_draft(primed_target.clone(), None, agent_name, false);
        }
        self.clear_composer();
        let app = self.app;
        let this = *self;
        app.run_then(
            move |core| async move {
                let result = match mode {
                    ChatMode::Conversation => {
                        core.send_message_shared(
                            target.id.clone(),
                            context.profile_id.clone(),
                            text.clone(),
                            attachments.clone(),
                            context.overrides.clone(),
                        )
                        .await
                    }
                    ChatMode::BotChat => {
                        core.send_bot_message_shared(
                            target.id.clone(),
                            text.clone(),
                            attachments.clone(),
                            Some(context.profile_id.clone()),
                            context.overrides.clone(),
                        )
                        .await
                    }
                    ChatMode::Task => {
                        core.send_task_message_shared(
                            target.id.clone(),
                            text.clone(),
                            attachments.clone(),
                            Some(context.profile_id.clone()),
                            context.overrides.clone(),
                        )
                        .await
                    }
                };
                Ok((result, text, attachments))
            },
            move |app, (result, text, attachments)| {
                let succeeded = result.is_ok();
                if !succeeded && should_prime {
                    app.clear_draft(&primed_target, None, None);
                }
                match result {
                    Ok(data) => app.apply_shared_snapshot(data),
                    Err(error) => app.report_error(error),
                }
                if !this.alive() {
                    return;
                }
                if succeeded {
                    this.picker.pending_model.set(None);
                } else {
                    this.restore_composer(text, attachments);
                }
            },
        );
    }

    /// Landing-page send: create the conversation, send into it, delete it
    /// again when the first message fails, and navigate on success.
    fn send_new_conversation(
        &self,
        profile_id: String,
        meta: Option<SessionMeta>,
        agent_name: String,
        text: String,
        attachments: Vec<Attachment>,
    ) {
        if self.sending_new.get_untracked() {
            return;
        }
        if profile_id.is_empty() {
            return;
        }
        let context = logic::send_context(
            &profile_id,
            meta.as_ref(),
            self.picker.pending_model.get().as_deref(),
            self.picker.pending_weight.get().as_deref(),
            self.picker.pending_fast.get(),
        );
        self.sending_new.set(true);
        self.clear_composer();
        let app = self.app;
        let ui = self.ui;
        let this = *self;
        let profile_id_for_create = profile_id;
        app.run_then(
            move |core| async move { Ok(core.create_conversation_id(profile_id_for_create).await) },
            move |app, created| {
                if !this.alive() {
                    if let Err(error) = created {
                        app.report_error(error);
                    }
                    return;
                }
                match created {
                    Err(error) => {
                        this.sending_new.set(false);
                        app.report_error(error);
                        this.restore_composer(text, attachments);
                    }
                    Ok(conversation_id) => {
                        let send_context = context.clone();
                        let send_text = text.clone();
                        let send_attachments = attachments.clone();
                        app.prime_draft(
                            AcpTarget {
                                kind: "conversation".into(),
                                id: conversation_id.clone(),
                            },
                            None,
                            Some(agent_name),
                            false,
                        );
                        app.refresh();
                        app.run_then(
                            move |core| async move {
                                let result = core
                                    .send_message_shared(
                                        conversation_id.clone(),
                                        send_context.profile_id.clone(),
                                        send_text.clone(),
                                        send_attachments.clone(),
                                        send_context.overrides.clone(),
                                    )
                                    .await;
                                // A failed first message leaves no conversation
                                // behind: delete it before reporting the error.
                                let cleaned = if result.is_err() {
                                    core.delete_conversation_shared(conversation_id.clone())
                                        .await
                                        .ok()
                                } else {
                                    None
                                };
                                Ok((
                                    result,
                                    conversation_id,
                                    cleaned,
                                    send_text,
                                    send_attachments,
                                ))
                            },
                            move |app, (result, conversation_id, _cleaned, text, attachments)| {
                                let succeeded = result.is_ok();
                                if !succeeded {
                                    app.clear_draft(
                                        &AcpTarget {
                                            kind: "conversation".into(),
                                            id: conversation_id.clone(),
                                        },
                                        None,
                                        None,
                                    );
                                }
                                match result {
                                    Ok(_) => app.refresh(),
                                    Err(error) => app.report_error(error),
                                }
                                if !this.alive() {
                                    if succeeded {
                                        ui.open_conversation(conversation_id);
                                    }
                                    return;
                                }
                                this.sending_new.set(false);
                                if succeeded {
                                    this.picker.pending_model.set(None);
                                    ui.open_conversation(conversation_id);
                                } else {
                                    this.restore_composer(text, attachments);
                                }
                            },
                        );
                    }
                }
            },
        );
    }

    pub fn stop(&self) {
        let target = self.target();
        self.app.mark_draft_cancelling(&target);
        let turn_token = self.app.draft_turn_token(&target);
        let work_target = target.clone();
        let app = self.app;
        app.run_then(
            move |core| async move { Ok(core.cancel_target(work_target).await) },
            move |app, result| {
                if let Err(error) = result {
                    app.clear_draft_cancelling(&target, turn_token.as_deref());
                    app.report_error(error);
                }
            },
        );
    }

    /* ------------------------------ permissions ---------------------------- */

    pub fn answer_permission(&self, request_id: &str, option: Option<String>) {
        if self.permission_busy.get_untracked().is_some() {
            return;
        }
        let busy_key = option.clone().unwrap_or_else(|| "__cancel__".to_string());
        self.permission_busy.set(Some(busy_key));
        self.permission_error.set(None);
        let target = self.target();
        let request_id = request_id.to_string();
        let app = self.app;
        let this = *self;
        app.run_then(
            move |core| async move { Ok(core.answer_permission(target, request_id, option).await) },
            move |app, result| {
                if !this.alive() {
                    return;
                }
                this.permission_busy.set(None);
                if let Err(error) = result {
                    let message = i18n::error_message(app.locale(), &error);
                    this.permission_error.set(Some(message));
                }
            },
        );
    }

    /* ------------------------------ link routing --------------------------- */

    pub fn open_link(&self, href: &str) {
        let base = self.base_path();
        let Some(target) = links::resolve_href_target(href, base.as_deref()) else {
            return;
        };
        match target {
            LinkTarget::Url(url) => {
                let app = self.app;
                app.run_void(move |core| async move { core.open_url(url).await });
            }
            LinkTarget::Task(task_id) => {
                self.ui.open_task_drawer(task_id);
            }
            LinkTarget::Path(path) => {
                if links::preview_kind_for_path(&path).is_some() {
                    self.ui.open_path_preview(&path, Default::default());
                } else {
                    let app = self.app;
                    app.run_void(move |core| async move { core.open_path(path).await });
                }
            }
        }
    }

    pub fn open_attachment(&self, attachment: &Attachment) {
        if attachment.kind == "image" {
            let path = attachment
                .path
                .clone()
                .filter(|path| !path.trim().is_empty());
            let src = attachment.data_url.clone();
            if path.is_none() && src.is_none() {
                return;
            }
            self.ui.open_preview(
                crate::state::ui::OpenPreviewOptions {
                    name: Some(attachment.name.clone()),
                    src,
                    content: None,
                    base_path: None,
                },
                PreviewKind::Image,
                attachment.name.clone(),
                path,
            );
            return;
        }
        let path = attachment
            .path
            .clone()
            .filter(|path| !path.trim().is_empty());
        match (path, &attachment.text) {
            (Some(path), _) if links::preview_kind_for_path(&path).is_some() => {
                self.ui.open_path_preview(&path, Default::default());
            }
            (None, Some(content)) => {
                self.ui.open_preview(
                    crate::state::ui::OpenPreviewOptions {
                        name: Some(attachment.name.clone()),
                        src: None,
                        content: Some(content.clone()),
                        base_path: None,
                    },
                    PreviewKind::Markdown,
                    attachment.name.clone(),
                    None,
                );
            }
            _ => {}
        }
    }

    /* ------------------------------ thread state --------------------------- */

    pub fn toggle_activity(&self, id: &str) {
        self.open_activities.update(|open| {
            if open.iter().any(|item| item == id) {
                open.retain(|item| item != id);
            } else {
                open.push(id.to_string());
            }
        });
    }

    pub fn activity_open(&self, id: &str) -> bool {
        self.open_activities
            .with(|open| open.iter().any(|item| item == id))
    }

    pub fn on_thread_scroll(&self, offset_y: f32, content_height: f32, view_height: f32) {
        let near = content_height - view_height - offset_y < 96.0;
        if self.at_bottom.get_untracked() != near {
            self.at_bottom.set(near);
        }
    }

    pub fn scroll_to_bottom(&self) {
        self.list_ref.scroll_to_end(false);
        self.at_bottom.set(true);
    }

    pub fn copy_reply(&self, message_id: &str, content: &str) {
        let _pending = set_clipboard_text(content.to_string());
        self.copied_id.set(Some(message_id.to_string()));
        let this = *self;
        let id = message_id.to_string();
        set_timeout(Duration::from_millis(1600), move || {
            if this.copied_id.get_untracked().as_deref() == Some(id.as_str()) {
                this.copied_id.set(None);
            }
        });
    }

    /// Start the shared picker's quota/catalog housekeeping.
    pub fn start_periodic_refresh(&self) {
        self.picker.start_periodic_refresh();
    }
}
