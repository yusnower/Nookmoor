//! The chat feature: one composable [`chat_view`] serving the three chat
//! surfaces — a plain ACP conversation ([`ChatMode::Conversation`]), a
//! Bot's chat sheet ([`ChatMode::BotChat`]) and a task's conversation
//! ([`ChatMode::Task`]).
//!
//! The view layer only talks to [`AppStore`] and [`UiStore`]; all core
//! calls go through the stores' async helpers and all navigation through
//! `UiStore`. Historical messages render from the persisted snapshot, the
//! in-flight turn renders from the store's `StreamDraft`, and the composer
//! is the native multiline `input` with the legacy Enter/Shift+Enter/IME
//! semantics.

mod composer;
pub(crate) mod logic;
mod message;
pub(crate) mod picker;
mod state;
mod thread;
pub(crate) mod ui;

use nookmoor_core::models::AcpTarget;
use nsh_base::theme;
use nsh_core::keymap::Keystroke;
use nsh_core::prelude::*;

use crate::domain::format::{format_relative_time, project_name_from_path, shorten_path};
use crate::features::chat::composer::{composer_bar, ComposerArgs};
use crate::features::chat::state::ChatController;
use crate::features::chat::thread::thread_list;
use crate::features::chat::ui::ChatIcon;
use crate::state::ui::Route;
use crate::state::{AppStore, UiStore};
use crate::ui::controls::{self, ButtonVariant};
use crate::ui::theme as tokens;

pub use logic::{
    can_send, config_overrides_for, fast_is_on, get_fast_mode_choices, get_model_choices,
    get_model_name, get_weight_choices, get_weight_name, infer_edit_caret,
    is_profile_catalog_stale, is_quota_stale, lowest_remaining_meter, meter_remaining_percent,
    pick_profile, shorten_model_label, validate_incoming_images, FastModeChoices, ModelChoice,
    ModelChoices, QuotaSummary, QuotaTone, WeightChoices, MAX_ATTACHMENTS, MAX_IMAGE_BYTES,
};

/// Which chat surface a view backs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatMode {
    /// A plain ACP conversation (the landing page uses the id `"new"`).
    Conversation,
    /// The chat sheet of one Bot (target id is the bot id).
    BotChat,
    /// The conversation of one task (target id is the task id).
    Task,
}

/// Options for [`chat_view`].
#[derive(Clone, Debug)]
pub struct ChatViewOptions {
    pub target: AcpTarget,
    pub base_path: Option<String>,
    pub mode: ChatMode,
    /// Focus the composer as soon as the view mounts.
    pub focus_composer: bool,
}

impl ChatViewOptions {
    pub fn new(target: AcpTarget, mode: ChatMode) -> Self {
        Self {
            target,
            base_path: None,
            mode,
            focus_composer: false,
        }
    }

    pub fn base_path(mut self, base_path: impl Into<String>) -> Self {
        self.base_path = Some(base_path.into());
        self
    }

    pub fn focus_composer(mut self, focus: bool) -> Self {
        self.focus_composer = focus;
        self
    }
}

/// The chat view for one target. Reused by the conversation page, the Bot
/// page's chat tab and the task drawer.
pub fn chat_view(options: ChatViewOptions) -> impl IntoElement {
    let app = use_context::<AppStore>().expect("App provides AppStore");
    let ui = use_context::<UiStore>().expect("App provides UiStore");
    let task_surface = options.mode == ChatMode::Task;
    let controller = ChatController::new(app, ui, options.clone());
    controller.start_periodic_refresh();
    view()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .flex_col()
        .bg(move || {
            if task_surface {
                theme().popover
            } else {
                theme().background
            }
        })
        .text_color(move || theme().foreground)
        .capture_keys(move || {
            if controller.mention_info.get().is_some() {
                KeyCapture::keys([Keystroke::parse_with("escape", cfg!(target_os = "macos"))
                    .expect("escape is a valid keystroke")])
            } else {
                KeyCapture::None
            }
        })
        .on_key_down(move |event: &KeyEvent| {
            if event.key.eq_ignore_ascii_case("escape") {
                controller.dismiss_bot_info();
            }
        })
        .child(dynamic(move || {
            untracked(|| match options.mode {
                ChatMode::Conversation => {
                    conversation_page(app, ui, controller, &options).into_element()
                }
                ChatMode::BotChat => bot_chat_page(app, ui, controller, &options).into_element(),
                ChatMode::Task => task_chat_page(app, controller, &options).into_element(),
            })
        }))
}

/* --------------------------------- helpers --------------------------------- */

fn dot_sep() -> impl IntoElement {
    view()
        .size(px(3.0))
        .flex_none()
        .rounded_full()
        .bg(move || tokens::text_faint()())
        .opacity(0.55)
}

fn soft_small_button(
    icon: impl IntoElement + 'static,
    label: String,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    nsh_base::button()
        .cursor_pointer()
        .on_press(on_press)
        .h(px(32.0))
        .px(px(11.0))
        .flex_none()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .text_color(move || theme().foreground)
        .shadow_sm()
        .hover(|s| {
            s.bg(tokens::panel_hover())
                .border_color(tokens::line_strong())
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(icon)
        .child(
            text(label)
                .text_size(px(12.5))
                .line_height(px(17.0))
                .font_weight(FontWeight(650))
                .text_color(move || theme().foreground),
        )
}

fn suggestion_card(
    icon: ChatIcon,
    title: String,
    desc: String,
    prompt: String,
    controller: ChatController,
) -> impl IntoElement {
    nsh_base::button()
        .cursor_pointer()
        .on_press(move || controller.set_composer_text(prompt.clone()))
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_start()
        .gap(px(9.0))
        .p(px(12.0))
        .pb(px(13.0))
        .rounded(px(16.0))
        .border_1()
        .border_color(move || tokens::line()())
        .bg(move || theme().card.opacity(0.68))
        .text_left()
        .hover(|s| {
            s.bg(move || theme().card)
                .border_color(tokens::line_strong())
                .shadow_sm()
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .accessibility_label(title.clone())
        .child(
            view()
                .size(px(30.0))
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(10.0))
                .bg(tokens::paper_2())
                .text_color(tokens::moss_700())
                .child(ui::icon(icon, 16.0)),
        )
        .child(
            view()
                .flex_1()
                .flex_col()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(
                    text(title)
                        .text_size(px(12.5))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(700))
                        .letter_spacing(px(-0.125))
                        .text_color(tokens::heading()),
                )
                .child(
                    text(desc)
                        .text_size(px(11.0))
                        .line_height(px(16.0))
                        .text_color(tokens::text_muted()),
                ),
        )
}

/* ------------------------------ conversation ------------------------------- */

fn conversation_page(
    app: AppStore,
    ui: UiStore,
    controller: ChatController,
    options: &ChatViewOptions,
) -> impl IntoElement {
    if options.target.id == "new" {
        return landing_page(app, ui, controller).into_element();
    }
    // Read only the header fields the page needs; never retain a clone of the
    // full message history for an open conversation.
    let header = app.with_data(|data| {
        let conversation = data
            .conversations
            .iter()
            .find(|conversation| conversation.id == options.target.id)?;
        let profile = data
            .profiles
            .iter()
            .find(|profile| profile.id == conversation.model_id);
        Some((
            conversation.title.clone(),
            conversation.messages.len(),
            conversation.updated_at.clone(),
            profile.map(|profile| {
                (
                    tokens::normalize_accent(&profile.accent),
                    profile.name.clone(),
                )
            }),
        ))
    });
    let Some((title, message_count, updated_at, profile)) = header else {
        return view()
            .flex_1()
            .items_center()
            .justify_center()
            .p_7()
            .gap_3()
            .child(
                text(move || app.t("chat.notFound"))
                    .text_size(px(21.0))
                    .font_weight(FontWeight(750))
                    .text_color(tokens::heading()),
            )
            .child(
                text(move || app.t("chat.missing"))
                    .text_size(px(13.5))
                    .text_color(tokens::text_muted()),
            )
            .child(controls::button(
                move || app.t("chat.start"),
                ButtonVariant::Primary,
                move || ui.navigate(Route::Chat),
            ))
            .into_element();
    };

    let title = if title.trim().is_empty() {
        app.t("nav.newChat")
    } else {
        title
    };
    let updated = app.t_with(
        "settings.updated",
        &[("time", &format_relative_time(app.locale(), &updated_at))],
    );
    let accent = profile.as_ref().map(|(accent, _)| *accent).unwrap_or("ink");
    let agent_name = profile
        .map(|(_, name)| name)
        .unwrap_or_else(|| "ACP Agent".to_string());
    let count_text = app.t_with(
        "chat.messageCount",
        &[("count", &message_count.to_string())],
    );
    let placeholder = move || app.t("chat.continue");
    let empty = view()
        .flex_1()
        .w_full()
        .flex_col()
        .items_center()
        .justify_center()
        .p_5()
        .gap(px(7.0))
        .child(
            view()
                .size(px(52.0))
                .flex_none()
                .items_center()
                .justify_center()
                .mb(px(4.0))
                .rounded(px(16.0))
                .bg(tokens::accent_bg(accent))
                .text_color(tokens::accent_fg(accent))
                .child(ui::icon(ChatIcon::Bot, 22.0)),
        )
        .child(
            text(move || app.t("chat.noMessages"))
                .text_size(px(18.0))
                .line_height(px(24.0))
                .font_weight(FontWeight(750))
                .letter_spacing(px(-0.36))
                .text_color(tokens::heading()),
        )
        .child(
            text(move || app.t("chat.askFirst"))
                .text_size(px(13.5))
                .line_height(px(23.0))
                .text_center()
                .text_color(tokens::text_muted()),
        );

    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_col()
        .overflow_hidden()
        .child(
            view()
                .flex_none()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(16.0))
                .px(px(30.0))
                .pt(px(14.0))
                .pb(px(14.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(
                            text(title)
                                .text_size(px(19.0))
                                .line_height(px(26.0))
                                .font_weight(FontWeight(780))
                                .letter_spacing(px(-0.42))
                                .text_color(tokens::heading()),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .flex_wrap()
                                .gap(px(7.0))
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            view()
                                                .size(px(7.0))
                                                .flex_none()
                                                .rounded_full()
                                                .bg(move || tokens::accent_solid(accent)()),
                                        )
                                        .child(
                                            text(agent_name)
                                                .text_size(px(12.0))
                                                .line_height(px(17.0))
                                                .font_weight(FontWeight(600))
                                                .text_color(tokens::text_2()),
                                        ),
                                )
                                .child(dot_sep())
                                .child(
                                    text(count_text)
                                        .text_size(px(12.0))
                                        .text_color(tokens::text_muted()),
                                )
                                .child(dot_sep())
                                .child(
                                    text(updated)
                                        .text_size(px(12.0))
                                        .text_color(tokens::text_muted()),
                                ),
                        ),
                )
                .child(
                    view()
                        .flex_none()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(soft_small_button(
                            ui::icon(ChatIcon::Plus, 15.0).text_color(tokens::text_muted()),
                            app.t("nav.newChat"),
                            move || ui.navigate(Route::Chat),
                        )),
                ),
        )
        .child(thread_list(app, controller, empty))
        .child(
            view()
                .flex_none()
                .px(px(28.0))
                .pt(px(6.0))
                .pb(px(20.0))
                .child(
                    view()
                        .w_full()
                        .max_w(px(820.0))
                        .self_center()
                        .child(composer_bar(
                            app,
                            controller,
                            ComposerArgs {
                                placeholder: placeholder(),
                                hero: false,
                                auto_focus: false,
                                disabled: false,
                                weight_only_when_running: false,
                            },
                        )),
                ),
        )
        .into_element()
}

/* --------------------------------- landing --------------------------------- */

fn landing_page(app: AppStore, ui: UiStore, controller: ChatController) -> impl IntoElement {
    let suggestions = [
        (
            ChatIcon::Pencil,
            "idea.polishTitle",
            "idea.polishDesc",
            "idea.polish",
        ),
        (
            ChatIcon::Search,
            "idea.compareTitle",
            "idea.compareDesc",
            "idea.compare",
        ),
        (
            ChatIcon::Alert,
            "idea.errorTitle",
            "idea.errorDesc",
            "idea.error",
        ),
        (
            ChatIcon::Check,
            "idea.notesTitle",
            "idea.notesDesc",
            "idea.notes",
        ),
    ];
    let mut suggestion_row = view()
        .w_full()
        .max_w(px(780.0))
        .mt(px(18.0))
        .flex_row()
        .gap(px(10.0));
    for (icon, title_key, desc_key, prompt_key) in suggestions {
        suggestion_row = suggestion_row.child(suggestion_card(
            icon,
            app.t(title_key),
            app.t(desc_key),
            app.t(prompt_key),
            controller,
        ));
    }

    let top_bar = view()
        .flex_none()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .px(px(30.0))
        .pt(px(14.0))
        .pb(px(6.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    text(move || app.t("nav.chats"))
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .font_weight(FontWeight(750))
                        .letter_spacing(px(1.37))
                        .uppercase()
                        .text_color(tokens::text_faint()),
                )
                .child(dot_sep())
                .child(
                    text(move || app.t("chat.general"))
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(600))
                        .text_color(tokens::text_muted()),
                ),
        )
        .child(soft_small_button(
            ui::icon(ChatIcon::Sliders, 15.0).text_color(tokens::text_muted()),
            app.t("settings.models"),
            move || ui.navigate(Route::Settings),
        ));

    let heading = view()
        .mt(px(18.0))
        .flex_col()
        .items_center()
        .child(
            text(move || app.t("chat.welcome"))
                .text_size(px(52.0))
                .line_height(px(56.0))
                .font_weight(FontWeight::EXTRA_BOLD)
                .letter_spacing(px(-2.34))
                .text_color(tokens::heading()),
        )
        .child(
            view().mt(px(2.0)).child(
                text(move || app.t("chat.tagline"))
                    .font_family(tokens::font_serif())
                    .italic()
                    .text_size(px(56.0))
                    .line_height(px(62.0))
                    .font_weight(FontWeight::NORMAL)
                    .letter_spacing(px(-0.84))
                    .text_color(tokens::moss_600()),
            ),
        );

    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_col()
        .overflow_hidden()
        .child(top_bar)
        .child(
            scroll()
                .wheel_line_height(px(36.0))
                .flex_1()
                .min_h(px(0.0))
                .child(
                    view()
                        .flex_col()
                        .w_full()
                        .max_w(px(880.0))
                        .self_center()
                        .items_center()
                        .text_center()
                        .px(px(28.0))
                        .pt(px(56.0))
                        .pb(px(34.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .px(px(11.0))
                                .py(px(6.0))
                                .rounded_full()
                                .border_1()
                                .border_color(move || tokens::moss_500()().opacity(0.18))
                                .bg(move || theme().card.opacity(0.62))
                                .text_color(tokens::moss_700())
                                .child(ui::icon(ChatIcon::Sparkles, 14.0))
                                .child(
                                    text(move || app.t("chat.badge"))
                                        .text_size(px(10.5))
                                        .line_height(px(14.0))
                                        .font_weight(FontWeight(750))
                                        .letter_spacing(px(1.26)),
                                ),
                        )
                        .child(heading)
                        .child(
                            text(move || app.t("chat.lead"))
                                .mt(px(16.0))
                                .max_w(px(600.0))
                                .text_size(px(14.5))
                                .line_height(px(26.0))
                                .text_color(tokens::text_muted()),
                        )
                        .child(
                            view()
                                .w_full()
                                .max_w(px(780.0))
                                .mt(px(28.0))
                                .child(composer_bar(
                                    app,
                                    controller,
                                    ComposerArgs {
                                        placeholder: app.t("chat.ask"),
                                        hero: true,
                                        auto_focus: true,
                                        disabled: controller.sending_new.get(),
                                        weight_only_when_running: false,
                                    },
                                )),
                        )
                        .child(suggestion_row)
                        .child(
                            view()
                                .mt(px(24.0))
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .flex_wrap()
                                .gap(px(8.0))
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(ui::icon(ChatIcon::Paperclip, 13.0))
                                        .child(
                                            text(move || app.t("chat.support"))
                                                .text_size(px(11.5))
                                                .text_color(tokens::text_faint()),
                                        ),
                                )
                                .child(dot_sep())
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(ui::icon(ChatIcon::Shield, 13.0))
                                        .child(
                                            text(move || app.t("chat.local"))
                                                .text_size(px(11.5))
                                                .text_color(tokens::text_faint()),
                                        ),
                                )
                                .child(dot_sep())
                                .child(
                                    text(move || app.t("chat.private"))
                                        .text_size(px(11.5))
                                        .text_color(tokens::text_faint()),
                                ),
                        ),
                ),
        )
        .into_element()
}

/* --------------------------------- bot chat -------------------------------- */

fn bot_suggestions(role: &str) -> [(ChatIcon, &'static str, &'static str, &'static str); 3] {
    let lower = role.to_ascii_lowercase();
    if role.contains("前端")
        || role.contains("工程")
        || role.contains("代码")
        || role.contains("开发")
        || lower.contains("front")
        || lower.contains("engineer")
        || lower.contains("developer")
        || lower.contains("code")
    {
        [
            (
                ChatIcon::Route,
                "prompt.codeTitle",
                "prompt.codeDesc",
                "prompt.code",
            ),
            (
                ChatIcon::Shield,
                "prompt.planTitle",
                "prompt.planDesc",
                "prompt.plan",
            ),
            (
                ChatIcon::Alert,
                "prompt.errorTitle",
                "prompt.errorDesc",
                "prompt.error",
            ),
        ]
    } else if role.contains("内容")
        || role.contains("品牌")
        || role.contains("文案")
        || role.contains("写作")
        || lower.contains("content")
        || lower.contains("brand")
        || lower.contains("writ")
    {
        [
            (
                ChatIcon::Pencil,
                "prompt.toneTitle",
                "prompt.toneDesc",
                "prompt.tone",
            ),
            (
                ChatIcon::Sparkles,
                "prompt.copyTitle",
                "prompt.copyDesc",
                "prompt.copy",
            ),
            (
                ChatIcon::Globe,
                "prompt.brandTitle",
                "prompt.brandDesc",
                "prompt.brand",
            ),
        ]
    } else {
        [
            (
                ChatIcon::Route,
                "prompt.projectTitle",
                "prompt.projectDesc",
                "prompt.project",
            ),
            (
                ChatIcon::Sparkles,
                "prompt.hypothesisTitle",
                "prompt.hypothesisDesc",
                "prompt.hypothesis",
            ),
            (
                ChatIcon::Pencil,
                "prompt.ideaTitle",
                "prompt.ideaDesc",
                "prompt.idea",
            ),
        ]
    }
}

fn bot_chat_page(
    app: AppStore,
    _ui: UiStore,
    controller: ChatController,
    options: &ChatViewOptions,
) -> impl IntoElement {
    let bot = app.with_data(|data| {
        data.bots
            .iter()
            .find(|bot| bot.id == options.target.id)
            .cloned()
    });
    let Some(bot) = bot else {
        return view()
            .flex_1()
            .items_center()
            .justify_center()
            .p_7()
            .child(
                text(move || app.t("error.noBot"))
                    .text_size(px(18.0))
                    .font_weight(FontWeight(750))
                    .text_color(tokens::text_muted()),
            )
            .into_element();
    };
    let bot_name = bot.name.clone();
    let project = project_name_from_path(&bot.project_path);
    let role_text = crate::state::i18n::bot_role(app.locale(), &bot.id, &bot.role);
    let intro = app.t_with(
        "botChat.intro",
        &[
            ("role", &role_text),
            ("name", &bot.name),
            ("path", &shorten_path(&bot.project_path)),
        ],
    );
    let eyebrow = app.t_with("botChat.eyebrow", &[("project", &project)]);
    let heading = app.t_with("botChat.heading", &[("name", &bot_name)]);
    let accent = tokens::normalize_accent(&bot.accent);
    let emoji = if bot.avatar.trim().is_empty() {
        "🤖".to_string()
    } else {
        bot.avatar.clone()
    };
    let suggestions = bot_suggestions(&bot.role);
    let mut grid = view()
        .w_full()
        .max_w(px(680.0))
        .mt(px(24.0))
        .flex_row()
        .gap(px(10.0));
    for (icon, title_key, desc_key, prompt_key) in suggestions {
        let title = app.t(title_key);
        let desc = app.t(desc_key);
        let prompt = app.t(prompt_key);
        let label = title.clone();
        grid = grid.child(
            nsh_base::button()
                .cursor_pointer()
                .accessibility_label(label)
                .on_press(move || controller.set_composer_text(prompt.clone()))
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_start()
                .gap(px(9.0))
                .p(px(12.0))
                .px(px(11.0))
                .rounded(px(15.0))
                .border_1()
                .border_color(move || tokens::line()())
                .bg(tokens::surface_2())
                .text_left()
                .hover(|s| {
                    s.bg(move || theme().card)
                        .border_color(tokens::line_strong())
                        .shadow_sm()
                })
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .child(
                    view()
                        .size(px(30.0))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(tokens::line_soft())
                        .bg(move || theme().card)
                        .text_color(tokens::moss_700())
                        .child(ui::icon(icon, 16.0)),
                )
                .child(
                    view()
                        .flex_1()
                        .flex_col()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(
                            text(title)
                                .text_size(px(12.5))
                                .line_height(px(17.0))
                                .font_weight(FontWeight(700))
                                .letter_spacing(px(-0.125))
                                .text_color(tokens::heading()),
                        )
                        .child(
                            text(desc)
                                .text_size(px(11.2))
                                .line_height(px(16.0))
                                .text_color(tokens::text_muted()),
                        ),
                )
                .child(
                    ui::icon(ChatIcon::ArrowUpRight, 15.0)
                        .mt(px(2.0))
                        .text_color(tokens::text_faint()),
                ),
        );
    }

    let empty = view()
        .w_full()
        .flex_1()
        .flex_col()
        .items_center()
        .justify_center()
        .text_center()
        .px(px(18.0))
        .pt(px(24.0))
        .pb(px(34.0))
        .child(
            view()
                .relative()
                .mb(px(16.0))
                .child(
                    view()
                        .size(px(64.0))
                        .items_center()
                        .justify_center()
                        .rounded(px(20.0))
                        .bg(tokens::accent_bg(accent))
                        .child(
                            text(emoji)
                                .text_size(px(32.0))
                                .line_height(px(38.0))
                                .text_color(tokens::accent_fg(accent)),
                        ),
                )
                .child(
                    view()
                        .absolute()
                        .right(px(-7.0))
                        .bottom(px(-5.0))
                        .size(px(25.0))
                        .items_center()
                        .justify_center()
                        .rounded(px(9.0))
                        .border_2()
                        .border_color(move || theme().card)
                        .bg(tokens::ink_900())
                        .text_color(tokens::lime_300())
                        .child(ui::icon(ChatIcon::Sparkles, 14.0)),
                ),
        )
        .child(
            text(eyebrow)
                .mb(px(7.0))
                .text_size(px(10.5))
                .line_height(px(14.0))
                .font_weight(FontWeight(750))
                .letter_spacing(px(1.37))
                .uppercase()
                .text_color(tokens::text_faint()),
        )
        .child(
            text(heading)
                .text_size(px(26.0))
                .line_height(px(33.0))
                .font_weight(FontWeight::EXTRA_BOLD)
                .letter_spacing(px(-0.78))
                .text_color(tokens::heading()),
        )
        .child(
            text(intro)
                .mt(px(10.0))
                .max_w(px(560.0))
                .text_size(px(14.0))
                .line_height(px(25.0))
                .text_color(tokens::text_muted()),
        )
        .child(grid);

    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_col()
        .overflow_hidden()
        .child(thread_list(app, controller, empty))
        .child(
            view()
                .flex_none()
                .px(px(28.0))
                .pt(px(6.0))
                .pb(px(20.0))
                .child(
                    view()
                        .w_full()
                        .max_w(px(820.0))
                        .self_center()
                        .child(composer_bar(
                            app,
                            controller,
                            ComposerArgs {
                                placeholder: app
                                    .t_with("botChat.placeholder", &[("name", &bot_name)]),
                                hero: false,
                                auto_focus: true,
                                disabled: false,
                                weight_only_when_running: false,
                            },
                        )),
                ),
        )
        .into_element()
}

/* ---------------------------------- task ----------------------------------- */

fn task_chat_page(
    app: AppStore,
    controller: ChatController,
    options: &ChatViewOptions,
) -> impl IntoElement {
    let bot_name = app.with_data(|data| {
        let task = data
            .tasks
            .iter()
            .find(|task| task.id == options.target.id)?;
        Some(
            data.bots
                .iter()
                .find(|bot| bot.id == task.bot_id)
                .map(|bot| bot.name.clone())
                .unwrap_or_else(|| "Bot".to_string()),
        )
    });
    let Some(bot_name) = bot_name else {
        return view()
            .flex_1()
            .items_center()
            .justify_center()
            .p_7()
            .child(
                text(move || app.t("error.noTask"))
                    .text_size(px(18.0))
                    .font_weight(FontWeight(750))
                    .text_color(tokens::text_muted()),
            )
            .into_element();
    };
    let empty_bot_name = bot_name.clone();
    let empty = view()
        .flex_1()
        .w_full()
        .flex_col()
        .items_center()
        .justify_center()
        .p_8()
        .gap(px(6.0))
        .child(
            text(move || app.t("log.noMessages"))
                .text_size(px(16.0))
                .line_height(px(22.0))
                .font_weight(FontWeight(600))
                .text_color(move || theme().foreground),
        )
        .child(
            text(move || app.t_with("log.addMessage", &[("name", &empty_bot_name)]))
                .text_size(px(13.0))
                .line_height(px(21.0))
                .text_center()
                .text_color(tokens::text_muted()),
        );
    let running = move || controller.draft_running();
    let placeholder = {
        let bot_name = bot_name.clone();
        move || {
            if running() {
                app.t("task.working")
            } else {
                app.t_with("task.followUp", &[("name", &bot_name)])
            }
        }
    };

    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_col()
        .child(thread_list(app, controller, empty))
        .child(
            view()
                .flex_none()
                .px(px(24.0))
                .pt(px(8.0))
                .pb(px(18.0))
                .child(composer_bar(
                    app,
                    controller,
                    ComposerArgs {
                        placeholder: placeholder(),
                        hero: false,
                        auto_focus: false,
                        disabled: false,
                        weight_only_when_running: true,
                    },
                )),
        )
        .into_element()
}
