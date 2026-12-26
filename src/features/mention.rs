//! Shared `@` mention state and suggestion panel for chat and task composers.
//! Files are searched in the target's project directory and Bots are matched
//! locally, both filtered by the query after `@`.

use std::time::Duration;

use nookmoor_core::models::{AcpTarget, Bot};
use nsh_base::theme;
use nsh_core::overlay::OverlayAnchor;
use nsh_core::prelude::*;

use crate::domain::mentions::{find_mention_query, mention_signature, MentionQuery};
use crate::features::chat::ui::{self, ChatIcon};
use crate::state::AppStore;
use crate::ui::theme as tokens;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MentionItem {
    File(String),
    Bot {
        id: String,
        name: String,
        role: String,
        avatar: String,
        accent: String,
    },
}

impl MentionItem {
    fn key(&self) -> String {
        match self {
            MentionItem::File(path) => format!("file:{path}"),
            MentionItem::Bot { id, .. } => format!("bot:{id}"),
        }
    }

    fn is_bot(&self) -> bool {
        matches!(self, MentionItem::Bot { .. })
    }
}

/// Per-composer mention state. `Copy` like the other NSH handles.
#[derive(Clone, Copy)]
pub(crate) struct MentionState {
    pub query: Signal<Option<MentionQuery>>,
    pub dismissed: Signal<Option<String>>,
    pub items: Signal<Vec<MentionItem>>,
    pub loading: Signal<bool>,
    pub failed: Signal<bool>,
    pub active: Signal<usize>,
    pub anchor: Signal<Option<Bounds<Points>>>,
    pub anchor_ref: ElementRef,
    pub ate_enter: Signal<bool>,
    /// When true the panel is changing an existing Bot mention in place:
    /// it lists Bots only and selecting one replaces the recorded range.
    pub retarget: Signal<bool>,
    seq: Stored<u64>,
}

impl MentionState {
    pub fn new() -> Self {
        Self {
            query: signal(None),
            dismissed: signal(None),
            items: signal(Vec::new()),
            loading: signal(false),
            failed: signal(false),
            active: signal(0),
            anchor: signal(None),
            anchor_ref: element_ref(),
            ate_enter: signal(false),
            retarget: signal(false),
            seq: stored(0),
        }
    }

    pub fn alive(&self) -> bool {
        self.seq.try_with(|_| ()).is_some()
    }

    pub fn is_open(&self, sending: bool) -> bool {
        if sending {
            return false;
        }
        if self.retarget.get() {
            return true;
        }
        let Some(mention) = self.query.get() else {
            return false;
        };
        let signature = mention_signature(&mention);
        self.dismissed.get().as_deref() != Some(signature.as_str())
    }

    /// Opens the picker to replace an existing Bot mention.
    pub fn begin_retarget(&self, app: AppStore, exclude_bot: Option<String>) {
        self.seq.with(|seq| *seq = seq.wrapping_add(1));
        self.query.set(None);
        self.dismissed.set(None);
        self.anchor.set(None);
        self.retarget.set(true);
        self.loading.set(false);
        self.failed.set(false);
        self.active.set(0);
        self.ate_enter.set(false);
        let items = app.with_data(|data| bot_items(&data.bots, "", exclude_bot.as_deref()));
        self.items.set(items);
    }

    pub fn clear(&self) {
        self.seq.with(|seq| *seq = seq.wrapping_add(1));
        self.retarget.set(false);
        self.query.set(None);
        self.dismissed.set(None);
        self.items.set(Vec::new());
        self.loading.set(false);
        self.failed.set(false);
        self.active.set(0);
        self.ate_enter.set(false);
    }

    pub fn dismiss(&self) {
        if let Some(mention) = self.query.get_untracked() {
            self.dismissed.set(Some(mention_signature(&mention)));
        }
        self.retarget.set(false);
        self.seq.with(|seq| *seq = seq.wrapping_add(1));
        self.items.set(Vec::new());
        self.loading.set(false);
        self.failed.set(false);
        self.active.set(0);
    }

    pub fn set_anchor(&self, bounds: Bounds<Points>) {
        if bounds.size.width.0 > 0.0 && bounds.size.height.0 > 0.0 {
            self.anchor.set(Some(bounds));
        }
    }

    pub fn move_active(&self, delta: i32) {
        let len = self.items.get_untracked().len();
        if len == 0 {
            return;
        }
        let current = self.active.get_untracked();
        let next = if delta > 0 {
            (current + 1) % len
        } else {
            (current + len - 1) % len
        };
        self.active.set(next);
    }

    /// Reacts to a text/caret change: opens, updates or clears the menu.
    pub fn update_from_input(
        &self,
        app: AppStore,
        target: Option<AcpTarget>,
        exclude_bot: Option<String>,
        value: &str,
        caret: usize,
        sending: bool,
    ) {
        if sending {
            self.clear();
            return;
        }
        let Some(found) = find_mention_query(value, caret) else {
            if self.query.get_untracked().is_some()
                || self.dismissed.get_untracked().is_some()
                || self.loading.get_untracked()
            {
                self.clear();
            }
            return;
        };
        if self.retarget.get_untracked() {
            self.retarget.set(false);
            self.items.set(Vec::new());
            self.loading.set(false);
            self.failed.set(false);
            self.active.set(0);
        }
        let signature = mention_signature(&found);
        if self.dismissed.get_untracked().as_deref() == Some(signature.as_str()) {
            let changed = self.query.get_untracked().as_ref() != Some(&found);
            self.query.set(Some(found));
            if changed {
                self.items.set(Vec::new());
                self.loading.set(false);
                self.failed.set(false);
                self.active.set(0);
            }
            return;
        }
        self.dismissed.set(None);
        let changed = self.query.get_untracked().as_ref() != Some(&found);
        self.query.set(Some(found));
        if changed {
            self.schedule_search(app, target, exclude_bot);
        }
    }

    fn schedule_search(
        &self,
        app: AppStore,
        target: Option<AcpTarget>,
        exclude_bot: Option<String>,
    ) {
        self.seq.with(|seq| *seq = seq.wrapping_add(1));
        let seq = self.seq.with(|seq| *seq);
        if !self.is_open(false) {
            self.items.set(Vec::new());
            self.loading.set(false);
            self.failed.set(false);
            self.active.set(0);
            return;
        }
        let Some(mention) = self.query.get_untracked() else {
            return;
        };
        let query_text = mention.query.clone();
        let bots = app.with_data(|data| bot_items(&data.bots, &query_text, exclude_bot.as_deref()));
        self.items.set(bots);
        self.loading.set(true);
        self.failed.set(false);
        self.active.set(0);
        let this = *self;
        let app_for_work = app;
        let target_for_work = target;
        let exclude_for_work = exclude_bot;
        let query_for_work = query_text.clone();
        app_for_work.set_timeout_root(Duration::from_millis(80), move || {
            if !this.alive() || this.seq.with(|current| *current) != seq || !this.is_open(false) {
                return;
            }
            let query_for_callback = query_for_work.clone();
            let target_for_callback = target_for_work.clone();
            app_for_work.run_then(
                move |core| async move {
                    Ok(core
                        .search_project_files(target_for_callback, query_for_work)
                        .await)
                },
                move |app, result| {
                    if !this.alive()
                        || this.seq.with(|current| *current) != seq
                        || !this.is_open(false)
                    {
                        return;
                    }
                    this.loading.set(false);
                    match result {
                        Ok(paths) => {
                            let bots = app.with_data(|data| {
                                bot_items(
                                    &data.bots,
                                    &query_for_callback,
                                    exclude_for_work.as_deref(),
                                )
                            });
                            let mut items = bots;
                            for path in paths.into_iter().take(30) {
                                items.push(MentionItem::File(path));
                            }
                            this.active.set(0);
                            this.items.set(items);
                            this.failed.set(false);
                        }
                        Err(_) => {
                            this.failed.set(true);
                        }
                    }
                },
            );
        });
    }
}

fn bot_items(bots: &[Bot], query: &str, exclude_bot: Option<&str>) -> Vec<MentionItem> {
    let query = query.trim().trim_start_matches('@').to_lowercase();
    let mut scored: Vec<(u8, String, &Bot)> = bots
        .iter()
        .filter(|bot| Some(bot.id.as_str()) != exclude_bot)
        .filter_map(|bot| {
            let name = if bot.name.trim().is_empty() {
                bot.id.clone()
            } else {
                bot.name.clone()
            };
            let lower_name = name.to_lowercase();
            let rank = if query.is_empty() || lower_name == query {
                0
            } else if lower_name.starts_with(&query) {
                1
            } else if lower_name.contains(&query) {
                2
            } else if bot.role.to_lowercase().contains(&query) {
                3
            } else if bot.id.to_lowercase().contains(&query) {
                4
            } else {
                return None;
            };
            Some((rank, lower_name, bot))
        })
        .collect();
    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    scored.truncate(8);
    scored
        .into_iter()
        .map(|(_, _, bot)| MentionItem::Bot {
            id: bot.id.clone(),
            name: if bot.name.trim().is_empty() {
                bot.id.clone()
            } else {
                bot.name.clone()
            },
            role: bot.role.clone(),
            avatar: if bot.avatar.trim().is_empty() {
                "🤖".to_string()
            } else {
                bot.avatar.clone()
            },
            accent: tokens::normalize_accent(&bot.accent).to_string(),
        })
        .collect()
}

fn split_mention_path(path: &str) -> (String, String) {
    match path.rfind('/') {
        Some(index) => (path[..=index].to_string(), path[index + 1..].to_string()),
        None => (String::new(), path.to_string()),
    }
}

fn is_text_like_path(path: &str) -> bool {
    let extension = crate::features::chat::logic::extension_of(path);
    matches!(
        extension.as_str(),
        "md" | "markdown"
            | "txt"
            | "json"
            | "yaml"
            | "yml"
            | "toml"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "css"
            | "scss"
            | "html"
            | "xml"
            | "csv"
            | "log"
            | "sh"
            | "py"
            | "rs"
            | "go"
            | "java"
            | "c"
            | "cpp"
            | "h"
    )
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MentionSegment {
    Text(String),
    Bot {
        start: usize,
        end: usize,
        item: MentionItem,
    },
    File {
        start: usize,
        end: usize,
        path: String,
    },
}

fn mention_boundary(ch: Option<char>) -> bool {
    match ch {
        None => true,
        Some(ch) => {
            ch.is_whitespace()
                || matches!(
                    ch,
                    ',' | '.'
                        | ';'
                        | ':'
                        | '!'
                        | '?'
                        | ')'
                        | ']'
                        | '}'
                        | '，'
                        | '。'
                        | '；'
                        | '：'
                        | '！'
                        | '？'
                        | '）'
                        | '】'
                        | '、'
                )
        }
    }
}

/// Splits text into plain spans plus `@BotName` tokens (matching known
/// Bots) and `@path` file mentions. Offsets are UTF-8 byte ranges.
pub(crate) fn mention_segments(text: &str, bots: &[Bot]) -> Vec<MentionSegment> {
    let mut bot_candidates: Vec<(String, &Bot)> = bots
        .iter()
        .filter_map(|bot| {
            let name = if bot.name.trim().is_empty() {
                bot.id.clone()
            } else {
                bot.name.trim().to_string()
            };
            (!name.is_empty()).then_some((name, bot))
        })
        .collect();
    bot_candidates.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
    let mut segments = Vec::new();
    let mut last = 0usize;
    let mut chars = text.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        if ch != '@' {
            continue;
        }
        if let Some(previous) = text[..index].chars().next_back() {
            if previous.is_ascii_alphanumeric() || matches!(previous, '.' | '_' | '%' | '+' | '-') {
                continue;
            }
        }
        let after_at = index + ch.len_utf8();
        if let Some((name, bot)) = bot_candidates.iter().find(|(name, _)| {
            text[after_at..].starts_with(name.as_str())
                && mention_boundary(text[after_at + name.len()..].chars().next())
        }) {
            let end = after_at + name.len();
            if index > last {
                segments.push(MentionSegment::Text(text[last..index].to_string()));
            }
            segments.push(MentionSegment::Bot {
                start: index,
                end,
                item: MentionItem::Bot {
                    id: bot.id.clone(),
                    name: name.clone(),
                    role: bot.role.clone(),
                    avatar: if bot.avatar.trim().is_empty() {
                        "🤖".to_string()
                    } else {
                        bot.avatar.clone()
                    },
                    accent: tokens::normalize_accent(&bot.accent).to_string(),
                },
            });
            last = end;
            while let Some(&(next, _)) = chars.peek() {
                if next < end {
                    chars.next();
                } else {
                    break;
                }
            }
            continue;
        }
        let rest = &text[after_at..];
        let token_len = rest
            .char_indices()
            .find(|(_, c)| c.is_whitespace())
            .map(|(i, _)| i)
            .unwrap_or(rest.len());
        let token = &rest[..token_len];
        let trimmed_len = token
            .char_indices()
            .rev()
            .find(|(_, c)| {
                !matches!(
                    c,
                    ',' | '.'
                        | ';'
                        | ':'
                        | '!'
                        | '?'
                        | ')'
                        | ']'
                        | '}'
                        | '。'
                        | '，'
                        | '；'
                        | '：'
                        | '！'
                        | '？'
                        | '）'
                )
            })
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(0);
        let token = &token[..trimmed_len];
        let looks_like_file = !token.is_empty()
            && (token.contains('/')
                || token
                    .rsplit('.')
                    .next()
                    .is_some_and(|ext| !ext.is_empty() && ext != token))
            && !token.contains('@');
        if looks_like_file {
            let end = after_at + token.len();
            if index > last {
                segments.push(MentionSegment::Text(text[last..index].to_string()));
            }
            segments.push(MentionSegment::File {
                start: index,
                end,
                path: token.to_string(),
            });
            last = end;
            while let Some(&(next, _)) = chars.peek() {
                if next < end {
                    chars.next();
                } else {
                    break;
                }
            }
        }
    }
    if last < text.len() {
        segments.push(MentionSegment::Text(text[last..].to_string()));
    }
    if segments.is_empty() {
        segments.push(MentionSegment::Text(text.to_string()));
    }
    segments
}

fn section_label(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    text(label)
        .px(px(8.0))
        .pb(px(3.0))
        .pt(px(5.0))
        .text_size(px(10.0))
        .line_height(px(13.0))
        .font_weight(FontWeight(750))
        .letter_spacing(px(0.5))
        .text_color(tokens::text_faint())
}

fn mention_row(
    app: AppStore,
    state: MentionState,
    item: MentionItem,
    index: usize,
    on_select: std::rc::Rc<dyn Fn(MentionItem)>,
) -> AnyElement {
    let active = move || state.active.get() == index;
    let key = item.key();
    let select_item = item.clone();
    let on_press = move || {
        state.anchor_ref.focus();
        on_select(select_item.clone());
    };
    let row = match &item {
        MentionItem::Bot {
            name,
            role,
            avatar,
            accent,
            ..
        } => {
            let accent_key = tokens::normalize_accent(accent);
            nsh_base::button()
                .cursor_pointer()
                .test_id("mention-item")
                .accessibility_label(name.clone())
                .on_press(on_press)
                .w_full()
                .min_h(px(38.0))
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(9.0))
                .bg(move || {
                    if active() {
                        tokens::lime_soft()()
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .text_color(move || {
                    if active() {
                        tokens::lime_text()()
                    } else {
                        theme().foreground
                    }
                })
                .hover(|s| s.bg(tokens::lime_soft()).text_color(tokens::lime_text()))
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .child(
                    view()
                        .size(px(26.0))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.0))
                        .bg(tokens::accent_bg(accent_key))
                        .child(
                            text(avatar.clone())
                                .text_size(px(14.0))
                                .line_height(px(18.0))
                                .text_color(tokens::accent_fg(accent_key)),
                        ),
                )
                .child(
                    text(name.clone())
                        .flex_none()
                        .max_w(px(150.0))
                        .text_size(px(12.5))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(650))
                        .number_of_lines(1)
                        .text_color(move || {
                            if active() {
                                tokens::lime_text()()
                            } else {
                                theme().foreground
                            }
                        }),
                )
                .child(
                    view().flex_1().min_w(px(0.0)).overflow_hidden().child(
                        text(role.clone())
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .number_of_lines(1)
                            .text_color(tokens::text_muted()),
                    ),
                )
                .into_element()
        }
        MentionItem::File(full) => {
            let (dir, base) = split_mention_path(full);
            let text_like = is_text_like_path(full);
            let label = app.t_with("file.open", &[("path", full)]);
            nsh_base::button()
                .cursor_pointer()
                .test_id("mention-item")
                .accessibility_label(label)
                .on_press(on_press)
                .w_full()
                .min_h(px(34.0))
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(9.0))
                .bg(move || {
                    if active() {
                        tokens::lime_soft()()
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .text_color(move || {
                    if active() {
                        tokens::lime_text()()
                    } else {
                        theme().foreground
                    }
                })
                .hover(|s| s.bg(tokens::lime_soft()).text_color(tokens::lime_text()))
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .child(
                    ui::icon(
                        if text_like {
                            ChatIcon::FileText
                        } else {
                            ChatIcon::File
                        },
                        15.0,
                    )
                    .text_color(move || {
                        if active() {
                            tokens::lime_text()()
                        } else {
                            tokens::text_muted()()
                        }
                    }),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_1()
                        .min_w(px(0.0))
                        .items_baseline()
                        .overflow_hidden()
                        .child(
                            text(dir)
                                .text_size(px(11.5))
                                .line_height(px(16.0))
                                .number_of_lines(1)
                                .text_color(move || {
                                    if active() {
                                        tokens::lime_text()()
                                    } else {
                                        tokens::text_faint()()
                                    }
                                }),
                        )
                        .child(
                            text(base)
                                .text_size(px(12.0))
                                .line_height(px(17.0))
                                .font_weight(FontWeight(600))
                                .number_of_lines(1)
                                .text_color(move || {
                                    if active() {
                                        tokens::lime_text()()
                                    } else {
                                        theme().foreground
                                    }
                                }),
                        ),
                )
                .into_element()
        }
    };
    view().key(key).w_full().child(row).into_element()
}

/// The floating suggestion panel, anchored to the composer caret. Shows Bots
/// first and project files below, both filtered by the keyword after `@`.
pub(crate) fn mention_panel(
    app: AppStore,
    state: MentionState,
    on_select: impl Fn(MentionItem) + 'static,
) -> AnyElement {
    let on_select: std::rc::Rc<dyn Fn(MentionItem)> = std::rc::Rc::new(on_select);
    let body = dynamic(move || {
        let loading = state.loading.get();
        let failed = state.failed.get();
        let items = state.items.get();
        if loading && items.is_empty() {
            return view()
                .flex_row()
                .items_center()
                .gap_2()
                .p(px(10.0))
                .child(spinner())
                .child(ui::subtle_text(move || app.t("attachment.searching")))
                .into_element();
        }
        if failed && items.is_empty() {
            return view()
                .p(px(10.0))
                .child(
                    text(move || app.t("attachment.searchFailed"))
                        .text_size(px(12.5))
                        .text_color(tokens::danger()),
                )
                .into_element();
        }
        if items.is_empty() {
            return view()
                .p(px(10.0))
                .child(ui::subtle_text(move || app.t("attachment.noMatches")))
                .into_element();
        }
        let mut list_view = view().w_full().flex_col().gap(px(2.0));
        let mut last_group: Option<bool> = None;
        for (index, item) in items.into_iter().enumerate() {
            let is_bot = item.is_bot();
            if last_group != Some(is_bot) {
                list_view = list_view.child(section_label(if is_bot {
                    app.t("mention.bots")
                } else {
                    app.t("mention.files")
                }));
                last_group = Some(is_bot);
            }
            list_view = list_view.child(mention_row(app, state, item, index, on_select.clone()));
        }
        let mut column = view().w_full().flex_col();
        column = column.child(
            scroll()
                .wheel_line_height(px(36.0))
                .max_h(px(292.0))
                .child(list_view),
        );
        if loading {
            column = column.child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .border_t_1()
                    .border_color(tokens::line_soft())
                    .child(spinner())
                    .child(ui::subtle_text(move || app.t("attachment.searching"))),
            );
        }
        column.into_element()
    });

    let panel = view()
        .test_id("mention-panel")
        .w(px(360.0))
        .overflow_hidden()
        .p(px(6.0))
        .rounded(px(16.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().popover.opacity(0.96))
        .backdrop_blur(px(18.0))
        .glass_effect(nsh_core::GlassEffect::Regular)
        .shadow_lg()
        .child(body);

    overlay()
        .anchor_to(move || {
            if let Some(bounds) = state.anchor.get() {
                OverlayAnchor::Bounds(bounds)
            } else if let Some(node) = state.anchor_ref.node() {
                OverlayAnchor::Node(node)
            } else {
                OverlayAnchor::None
            }
        })
        .placement(Placement::Top)
        .align(Align::Start)
        .offset(px(8.0))
        .margin(px(12.0))
        .on_press_outside(move |_: &Point<Points>| state.dismiss())
        .child(panel)
        .into_element()
}

fn spinner() -> impl IntoElement {
    text("…").text_size(px(14.0)).text_color(tokens::moss_600())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(id: &str, name: &str, role: &str) -> Bot {
        Bot {
            id: id.into(),
            name: name.into(),
            role: role.into(),
            avatar: String::new(),
            accent: "lime".into(),
            project_path: String::new(),
            protocol: String::new(),
            model_id: String::new(),
            tags: Vec::new(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn bot_items_rank_name_before_role_and_respect_exclusion() {
        let bots = vec![
            bot("b1", "Forge", "前端工程"),
            bot("b2", "Atlas", "产品研究"),
            bot("b3", "Forge Helper", "测试助手"),
        ];
        let names = |items: Vec<MentionItem>| {
            items
                .into_iter()
                .filter_map(|item| match item {
                    MentionItem::Bot { name, .. } => Some(name),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(bot_items(&bots, "for", None)),
            vec!["Forge", "Forge Helper"]
        );
        assert_eq!(names(bot_items(&bots, "研究", None)), vec!["Atlas"]);
        assert_eq!(
            names(bot_items(&bots, "", Some("b1"))),
            vec!["Atlas", "Forge Helper"]
        );
        assert!(names(bot_items(&bots, "nothing", None)).is_empty());
    }
}
