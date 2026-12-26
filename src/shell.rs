use nookmoor_core::models::{AcpTarget, Bot};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::domain::format::{format_relative_time, project_name_from_path, shorten_path};
use crate::domain::usage::quota_display_groups;
use crate::features::bots::bot_form_modal;
use crate::features::chat::{chat_view, ChatMode, ChatViewOptions};
use crate::features::settings::{
    file_preview_host, profile_form_modal, settings_page as settings_feature_page,
};
use crate::features::tasks::{task_board, task_drawer};
use crate::state::i18n;
use crate::state::ui::{BotTab, Route};
use crate::state::{AppStore, LoadStatus, UiStore};
use crate::ui::controls::{self, ButtonVariant};
use crate::ui::icons::{brand_mark, icon, IconName};
use crate::ui::quota::quota_groups_view;
use crate::ui::theme as tokens;

pub fn shell() -> impl IntoElement {
    let app = use_context::<AppStore>().expect("App provides AppStore");
    let ui = use_context::<UiStore>().expect("App provides UiStore");
    view()
        .relative()
        .flex_1()
        .flex_row()
        .overflow_hidden()
        .font_family(tokens::font_sans())
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(sidebar(app, ui))
        .child(main_area(app, ui))
        .child(task_drawer_host(app, ui))
        .child(notice_host(app))
}

fn main_area(app: AppStore, ui: UiStore) -> impl IntoElement {
    view()
        .relative()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .overflow_hidden()
        .bg(move || theme().background)
        .child(
            view()
                .absolute()
                .inset_0()
                .pointer_events(PointerEvents::None)
                .child(
                    view()
                        .absolute()
                        .top(px(-160.0))
                        .right(px(-170.0))
                        .w(px(800.0))
                        .h(px(460.0))
                        .bg_radial()
                        .gradient_from(tokens::app_glow())
                        .gradient_to(AdaptiveColor::TRANSPARENT)
                        .gradient_to_position(percentage(0.45)),
                )
                .child(
                    view()
                        .absolute()
                        .bottom(px(-240.0))
                        .left(px(-180.0))
                        .w(px(680.0))
                        .h(px(460.0))
                        .bg_radial()
                        .gradient_from(tokens::app_glow_warm())
                        .gradient_to(AdaptiveColor::TRANSPARENT)
                        .gradient_to_position(percentage(0.45)),
                ),
        )
        .child(
            view()
                .relative()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .overflow_hidden()
                .child(dynamic(move || match app.status() {
                    LoadStatus::Loading => view()
                        .flex_1()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(14.0))
                        .child(brand_mark(54.0))
                        .child(
                            text("Nookmoor")
                                .text_size(px(20.0))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .letter_spacing(px(-0.4))
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(move || app.t("shell.loading"))
                                .text_size(px(13.0))
                                .text_color(tokens::text_muted()),
                        )
                        .into_element(),
                    LoadStatus::Failed(error) => error_page(app, error).into_element(),
                    LoadStatus::Ready => route_page(app, ui).into_element(),
                }))
                .child(bot_modal_host(app, ui))
                .child(profile_modal_host(app, ui))
                .child(confirm_host(app, ui))
                .child(file_preview_host(app, ui)),
        )
}

fn bot_modal_host(app: AppStore, ui: UiStore) -> impl IntoElement {
    dynamic(move || match ui.bot_modal() {
        Some(bot) => untracked(|| bot_form_modal(app, ui, bot).into_element()),
        None => view().into_element(),
    })
}

fn profile_modal_host(app: AppStore, ui: UiStore) -> impl IntoElement {
    dynamic(move || match ui.profile_modal() {
        Some(profile) => untracked(|| profile_form_modal(app, ui, profile).into_element()),
        None => view().into_element(),
    })
}

fn task_drawer_host(app: AppStore, ui: UiStore) -> impl IntoElement {
    dynamic(move || match ui.task_drawer_id() {
        Some(task_id) => untracked(|| task_drawer(app, ui, task_id).into_element()),
        None => view().into_element(),
    })
}

fn confirm_host(app: AppStore, ui: UiStore) -> impl IntoElement {
    let closing = signal(false);
    dynamic(move || {
        let Some(request) = ui.confirm_request() else {
            return view().into_element();
        };
        let modal_motion = controls::enter_motion(210.0, 8.0);
        let request_close = move || {
            if closing.get_untracked() {
                return;
            }
            closing.set(true);
            controls::play_exit(&modal_motion, 210.0, 8.0, move || {
                closing.set(false);
                ui.close_confirm();
            });
        };
        let request_accept = move || {
            if closing.get_untracked() {
                return;
            }
            closing.set(true);
            controls::play_exit(&modal_motion, 210.0, 8.0, move || {
                closing.set(false);
                ui.accept_confirm();
            });
        };
        let locale = app.locale();
        let variant = if request.tone == crate::state::ui::ConfirmTone::Danger {
            ButtonVariant::Danger
        } else {
            ButtonVariant::Primary
        };
        let danger = request.tone == crate::state::ui::ConfirmTone::Danger;
        nsh_base::dialog()
            .animation(ModalAnimation::Fade)
            .label(request.title.resolve(locale))
            .on_cancel(request_close)
            .flex_1()
            .items_center()
            .justify_center()
            .bg(tokens::overlay())
            .child(
                view()
                    .w(px(430.0))
                    .max_w(relative(0.92))
                    .p_6()
                    .flex_col()
                    .items_center()
                    .gap_1p5()
                    .rounded(px(20.0))
                    .border_1()
                    .border_color(move || theme().border)
                    .bg(move || theme().popover)
                    .shadow_lg()
                    .bind_motion(&modal_motion)
                    .child(
                        view()
                            .size(px(46.0))
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .mb_1()
                            .rounded(px(15.0))
                            .bg(move || {
                                theme()
                                    .color(if danger { "danger-bg" } else { "warning-bg" })
                                    .unwrap_or(theme().background)
                            })
                            .text_color(move || {
                                theme()
                                    .color(if danger { "danger" } else { "warning-strong" })
                                    .unwrap_or(theme().foreground)
                            })
                            .child(icon(IconName::Warning, 20.0)),
                    )
                    .child(
                        text(request.title.resolve(locale))
                            .text_size(px(18.0))
                            .line_height(px(24.0))
                            .font_weight(FontWeight(750))
                            .letter_spacing(px(-0.3))
                            .text_center()
                            .text_color(tokens::heading()),
                    )
                    .child(
                        view().max_w(px(360.0)).child(
                            text(request.message.resolve(locale))
                                .text_size(px(13.5))
                                .line_height(px(23.0))
                                .text_center()
                                .text_color(tokens::text_muted()),
                        ),
                    )
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .justify_center()
                            .gap_2()
                            .mt_3()
                            .child(controls::button(
                                move || {
                                    request
                                        .cancel_label
                                        .as_ref()
                                        .map(|label| label.resolve(locale))
                                        .unwrap_or_else(|| app.t("common.cancel"))
                                },
                                ButtonVariant::Secondary,
                                request_close,
                            ))
                            .child(controls::button(
                                move || {
                                    request
                                        .confirm_label
                                        .as_ref()
                                        .map(|label| label.resolve(locale))
                                        .unwrap_or_else(|| app.t("common.confirm"))
                                },
                                variant,
                                request_accept,
                            )),
                    ),
            )
            .into_element()
    })
}

fn error_page(app: AppStore, error: String) -> impl IntoElement {
    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_col()
        .items_center()
        .justify_center()
        .p_8()
        .child(
            view()
                .w_full()
                .max_w(px(440.0))
                .p_7()
                .flex_col()
                .items_center()
                .gap_3()
                .rounded(px(22.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .shadow_lg()
                .child(brand_mark(44.0))
                .child(
                    text(move || app.t("shell.failed"))
                        .text_size(px(20.0))
                        .line_height(px(26.0))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .letter_spacing(px(-0.4))
                        .text_color(tokens::heading()),
                )
                .child(
                    text(i18n::error_message(app.locale(), &error))
                        .text_size(px(13.0))
                        .line_height(px(22.0))
                        .text_center()
                        .text_color(tokens::text_muted()),
                )
                .child(controls::button(
                    move || app.t("common.reload"),
                    ButtonVariant::Primary,
                    move || {
                        if app.core().is_some() {
                            app.refresh();
                        } else {
                            app.restart();
                        }
                    },
                )),
        )
}

fn route_page(app: AppStore, ui: UiStore) -> AnyElement {
    let route = ui.route();
    let content = untracked(|| route_page_for_route(app, ui, route));
    let motion = controls::enter_motion(190.0, 3.0);
    view()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .flex_col()
        .bind_motion(&motion)
        .child(content)
        .into_element()
}

fn route_page_for_route(app: AppStore, ui: UiStore, route: Route) -> AnyElement {
    match route {
        Route::Bots => bots_index(app, ui).into_element(),
        Route::Bot { bot_id, tab } => bot_page(app, ui, bot_id, tab).into_element(),
        Route::Chat => chat_view(
            ChatViewOptions::new(
                AcpTarget {
                    kind: "conversation".into(),
                    id: "new".into(),
                },
                ChatMode::Conversation,
            )
            .focus_composer(true),
        )
        .into_element(),
        Route::Conversation { id } => {
            let mut options = ChatViewOptions::new(
                AcpTarget {
                    kind: "conversation".into(),
                    id: id.clone(),
                },
                ChatMode::Conversation,
            );
            if let Some(cwd) = app.with_data(|data| {
                data.conversations
                    .iter()
                    .find(|conversation| conversation.id == id)
                    .and_then(|conversation| conversation.cwd.clone())
            }) {
                options = options.base_path(cwd);
            }
            chat_view(options).into_element()
        }
        Route::Settings => settings_feature_page(app, ui).into_element(),
    }
}

fn latest_bot_id(app: AppStore) -> Option<String> {
    app.with_data(|data| {
        data.bots
            .iter()
            .max_by(|left, right| left.updated_at.cmp(&right.updated_at))
            .map(|bot| bot.id.clone())
    })
}

/// What the sidebar needs of a conversation. Keeping only the header avoids
/// retaining every full message history copy in the always-mounted sidebar.
#[derive(Clone, Debug, PartialEq)]
struct SidebarConversation {
    id: String,
    title: String,
    updated_at: String,
}

fn sidebar(app: AppStore, ui: UiStore) -> impl IntoElement {
    let bots = computed(move || app.with_data(|data| data.bots.clone()));
    let conversations = computed(move || {
        let mut list = app.with_data(|data| {
            data.conversations
                .iter()
                .map(|conversation| SidebarConversation {
                    id: conversation.id.clone(),
                    title: conversation.title.clone(),
                    updated_at: conversation.updated_at.clone(),
                })
                .collect::<Vec<_>>()
        });
        list.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
        list
    });

    let bots_header = sidebar_section_header(
        app,
        ui,
        "nav.bots",
        move || bots.with(|items| items.len().to_string()),
        Route::Bots,
        "bot.new",
        true,
    );
    let chats_header = sidebar_section_header(
        app,
        ui,
        "nav.chats",
        move || conversations.with(|items| items.len().to_string()),
        Route::Chat,
        "nav.newChat",
        true,
    );

    view()
        .relative()
        .w(tokens::sidebar_width())
        .h_full()
        .flex_col()
        .overflow_hidden()
        .bg(tokens::sidebar_mid())
        .text_color(move || theme().sidebar_foreground)
        .border_r_1()
        .border_color(move || theme().sidebar_border)
        // layered gradient + soft corner glows
        .child(
            view()
                .absolute()
                .inset_0()
                .pointer_events(PointerEvents::None)
                .bg_linear_to_b()
                .gradient_from(tokens::sidebar_top())
                .gradient_via(tokens::sidebar_mid())
                .gradient_to(tokens::sidebar_bottom()),
        )
        .child(
            view()
                .absolute()
                .top(px(-90.0))
                .left(px(-110.0))
                .w(px(320.0))
                .h(px(280.0))
                .pointer_events(PointerEvents::None)
                .bg_radial()
                .gradient_from(tokens::sidebar_glow())
                .gradient_to(AdaptiveColor::TRANSPARENT)
                .gradient_to_position(percentage(0.45)),
        )
        .child(
            view()
                .absolute()
                .bottom(px(-140.0))
                .right(px(-100.0))
                .w(px(320.0))
                .h(px(320.0))
                .pointer_events(PointerEvents::None)
                .bg_radial()
                .gradient_from(tokens::sidebar_warm())
                .gradient_to(AdaptiveColor::TRANSPARENT)
                .gradient_to_position(percentage(0.45)),
        )
        .child(
            view()
                .relative()
                .flex_1()
                .min_h(px(0.0))
                .flex_col()
                .child(
                    view()
                        .flex_none()
                        .flex_row()
                        .items_center()
                        .gap(px(9.0))
                        .px(px(20.0))
                        .pt(px(16.0))
                        .pb(px(15.0))
                        .child(
                            nsh_base::button()
                                .cursor_pointer()
                                .on_press(move || ui.navigate(Route::Bots))
                                .flex_row()
                                .items_center()
                                .gap(px(10.0))
                                .rounded(px(12.0))
                                .child(brand_mark(34.0))
                                .child(
                                    text("Nookmoor")
                                        .text_size(px(22.0))
                                        .line_height(px(22.0))
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .letter_spacing(px(-0.77))
                                        .text_color(move || theme().sidebar_foreground),
                                ),
                        )
                        .child(
                            view()
                                .ml_0p5()
                                .px(px(7.0))
                                .py(px(3.0))
                                .rounded_full()
                                .border_1()
                                .border_color(tokens::sidebar_active_line())
                                .bg(tokens::sidebar_active_bg())
                                .child(
                                    text("ACP")
                                        .text_size(px(9.0))
                                        .line_height(px(9.0))
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .letter_spacing(px(1.26))
                                        .text_color(tokens::sidebar_lime_text()),
                                ),
                        ),
                )
                .child(
                    scroll()
                        .wheel_line_height(px(36.0))
                        .flex_1()
                        .min_h(px(0.0))
                        .child(
                            view()
                                .flex_col()
                                .px(px(12.0))
                                .pt(px(6.0))
                                .pb(px(16.0))
                                .child(bots_header)
                                .child(
                                    list(
                                        move || bots.with(|items| items.len()),
                                        move |at| {
                                            let bot = computed(move || {
                                                bots.with(|items| items.get(at.index()).cloned())
                                            });
                                            sidebar_bot_row(app, ui, bot)
                                        },
                                    )
                                    .keys(move || {
                                        bots.with(|items| {
                                            items
                                                .iter()
                                                .map(|bot| bot.id.clone())
                                                .collect::<Vec<_>>()
                                        })
                                    })
                                    .estimated_item_size(px(50.0))
                                    .row_gap(px(2.0))
                                    .viewport(ListViewport::Parent)
                                    .empty(
                                        text(move || app.t("nav.create"))
                                            .text_size(px(12.0))
                                            .text_color(tokens::sidebar_muted()),
                                    ),
                                )
                                .child(view().h(px(14.0)))
                                .child(chats_header)
                                .child(
                                    list(
                                        move || conversations.with(|items| items.len()),
                                        move |at| {
                                            let conversation = computed(move || {
                                                conversations
                                                    .with(|items| items.get(at.index()).cloned())
                                            });
                                            let selected = computed(move || {
                                                matches!(
                                                    (ui.route(), conversation.get()),
                                                    (Route::Conversation { id }, Some(conversation))
                                                        if id == conversation.id
                                                )
                                            });
                                            conversation_row(app, ui, conversation, selected)
                                        },
                                    )
                                    .keys(move || {
                                        conversations.with(|items| {
                                            items
                                                .iter()
                                                .map(|conversation| conversation.id.clone())
                                                .collect::<Vec<_>>()
                                        })
                                    })
                                    .estimated_item_size(px(34.0))
                                    .row_gap(px(1.0))
                                    .viewport(ListViewport::Parent)
                                    .empty(
                                        text(move || app.t("nav.startChat"))
                                            .text_size(px(12.0))
                                            .text_color(tokens::sidebar_muted()),
                                    ),
                                ),
                        ),
                ),
        )
        .child(
            view()
                .flex_none()
                .flex_row()
                .items_center()
                .gap_2()
                .px(px(12.0))
                .pt(px(10.0))
                .pb(px(13.0))
                .border_t_1()
                .border_color(move || theme().sidebar_foreground.opacity(0.07))
                .bg(tokens::sidebar_footer_bg())
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(sidebar_settings_button(app, ui)),
                )
                .child(quota_popover(app, ui)),
        )
}

fn sidebar_section_header(
    app: AppStore,
    ui: UiStore,
    key: &'static str,
    count: impl IntoReactive<SharedString>,
    route: Route,
    add_key: &'static str,
    show_add: bool,
) -> impl IntoElement {
    let is_bots = matches!(route, Route::Bots);
    let add_route = route.clone();
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .min_h(px(34.0))
        .px(px(8.0))
        .py(px(8.0))
        .child(
            nsh_base::button()
                .cursor_pointer()
                .on_press(move || ui.navigate(route.clone()))
                .h(px(22.0))
                .px(px(2.0))
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .rounded(px(6.0))
                .hover(|s| s.bg(tokens::sidebar_hover_bg()))
                .child(
                    text(move || app.t(key))
                        .text_size(px(11.0))
                        .line_height(px(14.0))
                        .font_weight(FontWeight(750))
                        .letter_spacing(px(1.1))
                        .text_color(tokens::sidebar_muted()),
                )
                .child(
                    view()
                        .min_w(px(20.0))
                        .h(px(18.0))
                        .px(px(6.0))
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(tokens::sidebar_hover_bg())
                        .child(
                            text(count)
                                .text_size(px(10.5))
                                .line_height(px(12.0))
                                .font_weight(FontWeight(650))
                                .text_color(tokens::sidebar_muted()),
                        ),
                ),
        )
        .child(when(show_add, {
            move || {
                let press_route = add_route.clone();
                nsh_base::button()
                    .cursor_pointer()
                    .accessibility_label(move || Some(SharedString::from(app.t(add_key))))
                    .on_press(move || {
                        if is_bots {
                            ui.open_bot_modal(None);
                        } else {
                            ui.navigate(press_route.clone());
                        }
                    })
                    .size(px(24.0))
                    .items_center()
                    .justify_center()
                    .rounded(px(8.0))
                    .text_color(tokens::sidebar_muted())
                    .hover(|s| {
                        s.bg(tokens::sidebar_hover_bg())
                            .text_color(move || theme().sidebar_foreground)
                    })
                    .focus_visible(|s| {
                        s.outline(px(2.0))
                            .outline_color(move || theme().sidebar_ring)
                    })
                    .child(icon(IconName::Add, 15.0))
                    .into_element()
            }
        }))
}

fn sidebar_bot_row(app: AppStore, ui: UiStore, bot: Memo<Option<Bot>>) -> impl IntoElement {
    let selected = computed(move || {
        matches!(
            (ui.route(), bot.get()),
            (Route::Bot { bot_id, .. }, Some(bot)) if bot_id == bot.id
        ) || (matches!(ui.route(), Route::Bots)
            && bot
                .get()
                .is_some_and(|bot| latest_bot_id(app).as_deref() == Some(bot.id.as_str())))
    });
    let running = computed(move || {
        let Some(bot) = bot.get() else {
            return false;
        };
        app.with_data(|data| {
            data.tasks.iter().any(|task| {
                task.bot_id == bot.id
                    && matches!(
                        task.status.as_str(),
                        "queued" | "running" | "waiting_approval"
                    )
            })
        }) || app.draft_running(&AcpTarget {
            kind: "bot_chat".into(),
            id: bot.id.clone(),
        })
    });
    let accent = move || {
        bot.get()
            .map(|bot| tokens::normalize_accent(&bot.accent))
            .unwrap_or("lime")
    };
    nsh_base::button()
        .cursor_pointer()
        .selected(selected)
        .on_press(move || {
            if let Some(bot) = bot.get_untracked() {
                ui.open_bot(bot.id, BotTab::Chat);
            }
        })
        .relative()
        .w_full()
        .h(px(50.0))
        .px(px(9.0))
        .py(px(8.0))
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .rounded(px(14.0))
        .border_1()
        .border_color(move || {
            if selected.get() {
                tokens::sidebar_active_line()()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .bg(move || {
            if selected.get() {
                tokens::sidebar_active_bg()()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| {
            s.bg(tokens::sidebar_hover_bg())
                .border_color(tokens::sidebar_active_line())
        })
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_color(move || theme().sidebar_ring)
        })
        .child(when(
            move || selected.get(),
            move || {
                view()
                    .absolute()
                    .left(px(-12.0))
                    .top(px(16.0))
                    .bottom(px(16.0))
                    .w(px(3.0))
                    .rounded_r(px(3.0))
                    .bg(tokens::lime_400())
                    .into_element()
            },
        ))
        .child(
            view()
                .size(px(34.0))
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(11.0))
                .bg(move || tokens::accent_bg(accent())())
                .child(
                    text(move || {
                        bot.get()
                            .map(|bot| {
                                if bot.avatar.trim().is_empty() {
                                    "🤖".to_string()
                                } else {
                                    bot.avatar
                                }
                            })
                            .unwrap_or_else(|| "🤖".to_string())
                    })
                    .text_size(px(17.0))
                    .line_height(px(21.0))
                    .text_color(move || tokens::accent_fg(accent())()),
                ),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(1.0))
                .child(
                    text(move || bot.get().map(|bot| bot.name).unwrap_or_default())
                        .text_size(px(13.5))
                        .line_height(px(18.0))
                        .font_weight(FontWeight(650))
                        .letter_spacing(px(-0.135))
                        .number_of_lines(1)
                        .text_color(move || {
                            if selected.get() {
                                tokens::sidebar_foreground_strong()()
                            } else {
                                theme().sidebar_foreground.opacity(0.9)
                            }
                        }),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(icon(IconName::Folder, 11.0).text_color(move || {
                            if selected.get() {
                                tokens::sidebar_lime_text()()
                            } else {
                                tokens::sidebar_muted()()
                            }
                        }))
                        .child(
                            text(move || {
                                bot.get()
                                    .map(|bot| project_name_from_path(&bot.project_path))
                                    .unwrap_or_default()
                            })
                            .text_size(px(11.0))
                            .line_height(px(14.0))
                            .font_weight(FontWeight(500))
                            .number_of_lines(1)
                            .text_color(move || {
                                if selected.get() {
                                    tokens::sidebar_lime_text()().opacity(0.78)
                                } else {
                                    tokens::sidebar_muted()().opacity(0.8)
                                }
                            }),
                        ),
                ),
        )
        .child(when(running, move || {
            view()
                .size(px(7.0))
                .flex_none()
                .rounded_full()
                .bg(tokens::lime_400())
                .into_element()
        }))
}

fn quota_popover(app: AppStore, ui: UiStore) -> impl IntoElement {
    let trigger = nsh_base::button()
        .cursor_pointer()
        .accessibility_label(move || Some(SharedString::from(app.t("quota.title"))))
        .test_id("sidebar-quota-button")
        .selected(computed(move || ui.quota_open()))
        .h(px(34.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(tokens::sidebar_active_line())
        .bg(tokens::sidebar_active_bg())
        .text_color(tokens::sidebar_lime_text())
        .hover(|s| {
            s.bg(tokens::sidebar_hover_bg())
                .border_color(tokens::sidebar_active_line())
        })
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_color(move || theme().sidebar_ring)
        })
        .child(icon(IconName::ChartBar, 14.0))
        .child(
            text(move || app.t("quota.title"))
                .text_size(px(11.5))
                .line_height(px(15.0))
                .font_weight(FontWeight(650))
                .text_color(tokens::sidebar_lime_text()),
        );

    let content = dynamic(move || {
        let (profiles, quotas) =
            app.with_data(|data| (data.profiles.clone(), data.profile_quotas.clone()));
        let locale = app.locale();
        let now = chrono::Utc::now().timestamp_millis();
        let mut rows = view().flex_col();
        for (index, profile) in profiles.iter().enumerate() {
            let groups = quotas
                .get(&profile.id)
                .map(|quota| quota_display_groups(locale, &quota.pools, now))
                .unwrap_or_default();
            let accent = tokens::normalize_accent(&profile.accent);
            if index > 0 {
                rows = rows.child(view().w_full().h(px(1.0)).bg(move || tokens::line_soft()()));
            }
            let mut block = view().w_full().flex_col().gap(px(6.0)).py(px(8.0)).child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        view()
                            .size(px(6.0))
                            .flex_none()
                            .rounded_full()
                            .bg(move || tokens::accent_solid(accent)()),
                    )
                    .child(
                        text(profile.name.clone())
                            .text_size(px(12.5))
                            .line_height(px(16.0))
                            .font_weight(FontWeight(750))
                            .letter_spacing(px(-0.1))
                            .text_color(tokens::heading()),
                    ),
            );
            if groups.is_empty() {
                block = block.child(
                    text(move || app.t("nav.noQuota"))
                        .text_size(px(11.0))
                        .line_height(px(16.0))
                        .text_color(tokens::text_faint()),
                );
            } else {
                block = block.child(quota_groups_view(&groups));
            }
            rows = rows.child(block);
        }
        view()
            .test_id("sidebar-quota-panel")
            .w(px(332.0))
            .p(px(13.0))
            .pt(px(5.0))
            .pb(px(5.0))
            .rounded(px(16.0))
            .border_1()
            .border_color(move || theme().border)
            .bg(move || theme().popover.opacity(0.90))
            .backdrop_blur(px(18.0))
            .glass_effect(nsh_core::GlassEffect::Regular)
            .shadow_lg()
            .child(
                scroll()
                    .wheel_line_height(px(36.0))
                    .max_h(px(440.0))
                    .child(rows),
            )
            .into_element()
    });

    nsh_base::popover()
        .open(move || ui.quota_open())
        .on_open_change(move |event: &nsh_base::PopoverEvent| {
            if let nsh_base::PopoverEvent::OpenChange(open, _) = event {
                if *open != ui.quota_open() {
                    ui.toggle_quota();
                }
            }
        })
        .placement(Placement::Right)
        .align(Align::End)
        .offset(px(10.0))
        .trigger(trigger)
        .child(content)
        .into_element()
}

fn sidebar_settings_button(app: AppStore, ui: UiStore) -> impl IntoElement {
    let selected = computed(move || matches!(ui.route(), Route::Settings));
    nsh_base::button()
        .cursor_pointer()
        .selected(selected)
        .on_press(move || ui.navigate(Route::Settings))
        .w_full()
        .h(px(38.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .rounded(px(12.0))
        .bg(move || {
            if selected.get() {
                tokens::sidebar_selected_overlay()()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(tokens::sidebar_hover_bg()))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_color(move || theme().sidebar_ring)
        })
        .child(icon(IconName::Settings, 17.0).text_color(move || {
            if selected.get() {
                theme().sidebar_foreground
            } else {
                tokens::sidebar_muted()()
            }
        }))
        .child(
            text(move || app.t("nav.settings"))
                .text_size(px(13.0))
                .line_height(px(18.0))
                .font_weight(FontWeight(600))
                .text_color(move || {
                    if selected.get() {
                        theme().sidebar_foreground
                    } else {
                        tokens::sidebar_muted()()
                    }
                }),
        )
}

fn conversation_row(
    app: AppStore,
    ui: UiStore,
    conversation: Memo<Option<SidebarConversation>>,
    selected: Memo<bool>,
) -> impl IntoElement {
    nsh_base::button()
        .cursor_pointer()
        .selected(selected)
        .on_press(move || {
            if let Some(conversation) = conversation.get_untracked() {
                ui.open_conversation(conversation.id);
            }
        })
        .w_full()
        .h(px(34.0))
        .px(px(9.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .rounded(px(11.0))
        .bg(move || {
            if selected.get() {
                tokens::sidebar_chat_active()()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(tokens::sidebar_hover_bg()))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_color(move || theme().sidebar_ring)
        })
        .child(icon(IconName::Chat, 14.0).text_color(move || {
            if selected.get() {
                tokens::lime_300()()
            } else {
                tokens::sidebar_muted()().opacity(0.8)
            }
        }))
        .child(
            view().flex_1().min_w(px(0.0)).child(
                text(move || {
                    conversation
                        .get()
                        .map(|conversation| conversation.title)
                        .unwrap_or_default()
                })
                .text_size(px(12.5))
                .line_height(px(17.0))
                .font_weight(FontWeight(550))
                .number_of_lines(1)
                .text_color(move || {
                    if selected.get() {
                        tokens::sidebar_active_foreground()()
                    } else {
                        theme().sidebar_foreground.opacity(0.68)
                    }
                }),
            ),
        )
        .child(
            text(move || {
                conversation
                    .get()
                    .map(|conversation| {
                        format_relative_time(app.locale(), &conversation.updated_at)
                    })
                    .unwrap_or_default()
            })
            .text_size(px(10.5))
            .line_height(px(14.0))
            .font_weight(FontWeight(500))
            .number_of_lines(1)
            .text_color(tokens::sidebar_faint()),
        )
}

fn bots_index(app: AppStore, ui: UiStore) -> impl IntoElement {
    if let Some(bot_id) = latest_bot_id(app) {
        return bot_page(app, ui, bot_id, BotTab::Chat).into_element();
    }
    view()
        .flex_1()
        .min_h(px(0.0))
        .items_center()
        .justify_center()
        .p_8()
        .child(
            view()
                .w_full()
                .max_w(px(560.0))
                .flex_col()
                .items_center()
                .text_center()
                .gap_4()
                .child(brand_mark(54.0))
                .child(
                    text(move || app.t("welcome.eyebrow"))
                        .text_size(px(10.5))
                        .font_weight(FontWeight(750))
                        .letter_spacing(px(1.4))
                        .uppercase()
                        .text_color(tokens::lime_text()),
                )
                .child(
                    text(move || app.t_with("welcome.heading", &[("bot", "Bot")]))
                        .text_size(px(36.0))
                        .line_height(px(42.0))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .letter_spacing(px(-1.4))
                        .text_color(tokens::heading()),
                )
                .child(
                    text(move || app.t("welcome.intro"))
                        .text_size(px(14.5))
                        .line_height(px(26.0))
                        .text_color(tokens::text_muted()),
                )
                .child(controls::button(
                    move || app.t("bot.new"),
                    ButtonVariant::Primary,
                    move || ui.open_bot_modal(None),
                )),
        )
        .into_element()
}

fn bot_activity(app: AppStore, bot_id: &str) -> Option<&'static str> {
    let chat_target = AcpTarget {
        kind: "bot_chat".into(),
        id: bot_id.to_string(),
    };
    let draft_running = if app.draft_running(&chat_target) {
        Some(if app.draft_has_permission(&chat_target) {
            "approval"
        } else {
            "running"
        })
    } else {
        None
    };
    if draft_running == Some("approval") {
        return Some("approval");
    }
    app.with_data(|data| {
        let mut running = draft_running;
        for task in data.tasks.iter().filter(|task| task.bot_id == bot_id) {
            let target = AcpTarget {
                kind: "task".into(),
                id: task.id.clone(),
            };
            let status = app.effective_task_status(&target, &task.status);
            if status == "waiting_approval" {
                return Some("approval");
            }
            if matches!(status.as_str(), "running" | "queued") {
                running = Some("running");
            }
        }
        running
    })
}

fn bot_page(app: AppStore, ui: UiStore, bot_id: String, tab: BotTab) -> impl IntoElement {
    // Keep the header mounted across Chat/Task switches: only the local tab
    // signal changes and the content below the header swaps.
    let active_tab = signal(tab);
    let bot = app.with_data(|data| data.bots.iter().find(|bot| bot.id == bot_id).cloned());
    let Some(bot) = bot else {
        return controls::empty_state(move || app.t("bot.notFound"), move || app.t("bot.missing"))
            .into_element();
    };
    let action_bot = bot.clone();
    let content_bot_id = bot.id.clone();
    let content_base_path = bot.project_path.clone();
    let avatar_accent = tokens::normalize_accent(&bot.accent);
    let avatar_emoji = if bot.avatar.trim().is_empty() {
        "🤖".to_string()
    } else {
        bot.avatar.clone()
    };
    let activity_bot_id = bot.id.clone();
    let activity = computed(move || bot_activity(app, &activity_bot_id));
    let header_bot_id = bot.id.clone();

    let header = view()
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(14.0))
        .px(px(26.0))
        .pt(px(14.0))
        .pb(px(10.0))
        .min_h(px(62.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(11.0))
                .child(
                    view()
                        .relative()
                        .size(px(40.0))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(13.0))
                        .bg(tokens::accent_bg(avatar_accent))
                        .child(
                            text(avatar_emoji)
                                .text_size(px(20.0))
                                .line_height(px(24.0))
                                .text_color(tokens::accent_fg(avatar_accent)),
                        )
                        .child(when(
                            move || activity.get().is_some(),
                            move || {
                                let tone = activity.get().unwrap_or("running");
                                view()
                                    .absolute()
                                    .right(px(-3.0))
                                    .bottom(px(-3.0))
                                    .size(px(11.0))
                                    .rounded_full()
                                    .border_2()
                                    .border_color(move || theme().card)
                                    .bg(move || {
                                        theme()
                                            .color(if tone == "approval" {
                                                "warning"
                                            } else {
                                                "lime-400"
                                            })
                                            .unwrap_or(theme().primary)
                                    })
                                    .into_element()
                            },
                        )),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(1.0))
                        .child({
                            let mut name_row = view()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .min_w(px(0.0))
                                .child(
                                    text({
                                        let id = header_bot_id.clone();
                                        move || {
                                            app.with_data(|data| {
                                                data.bots
                                                    .iter()
                                                    .find(|bot| bot.id == id)
                                                    .map(|bot| bot.name.clone())
                                                    .unwrap_or_default()
                                            })
                                        }
                                    })
                                    .text_size(px(20.0))
                                    .line_height(px(24.0))
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .letter_spacing(px(-0.6))
                                    .number_of_lines(1)
                                    .text_color(tokens::heading()),
                                );
                            {
                                let id = header_bot_id.clone();
                                name_row = name_row.child(dynamic(move || {
                                    let tags = app.with_data(|data| {
                                        data.bots
                                            .iter()
                                            .find(|bot| bot.id == id)
                                            .map(|bot| bot.tags.clone())
                                            .unwrap_or_default()
                                    });
                                    let mut row = view().flex_row().items_center().gap(px(4.0));
                                    for tag in tags {
                                        row = row.child(
                                            view()
                                                .h(px(19.0))
                                                .px(px(6.0))
                                                .flex_none()
                                                .flex_row()
                                                .items_center()
                                                .rounded(px(6.0))
                                                .border_1()
                                                .border_color(move || {
                                                    tokens::accent_solid(avatar_accent)()
                                                        .opacity(0.24)
                                                })
                                                .bg(tokens::accent_bg(avatar_accent))
                                                .child(
                                                    text(format!("#{tag}"))
                                                        .text_size(px(10.0))
                                                        .line_height(px(13.0))
                                                        .font_weight(FontWeight(700))
                                                        .text_color(tokens::accent_fg(
                                                            avatar_accent,
                                                        )),
                                                ),
                                        );
                                    }
                                    row.into_element()
                                }));
                            }
                            name_row.child(
                                view()
                                    .flex_none()
                                    .max_w(px(210.0))
                                    .overflow_hidden()
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(move || theme().border)
                                    .bg(move || theme().card.opacity(0.58))
                                    .child(
                                        text({
                                            let id = header_bot_id.clone();
                                            move || {
                                                let locale = app.locale();
                                                app.with_data(|data| {
                                                    let role = data
                                                        .bots
                                                        .iter()
                                                        .find(|bot| bot.id == id)
                                                        .map(|bot| bot.role.clone())
                                                        .unwrap_or_default();
                                                    i18n::bot_role(locale, &id, &role)
                                                })
                                            }
                                        })
                                        .text_size(px(11.0))
                                        .line_height(px(15.0))
                                        .font_weight(FontWeight(600))
                                        .number_of_lines(1)
                                        .text_color(tokens::text_muted()),
                                    ),
                            )
                        })
                        .child(
                            view()
                                .h(px(20.0))
                                .px(px(4.0))
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .child(
                                    icon(IconName::Folder, 12.0).text_color(tokens::text_faint()),
                                )
                                .child(
                                    view()
                                        .max_w(px(280.0))
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .child(
                                            text({
                                                let id = header_bot_id.clone();
                                                move || {
                                                    let path = app.with_data(|data| {
                                                        data.bots
                                                            .iter()
                                                            .find(|bot| bot.id == id)
                                                            .map(|bot| bot.project_path.clone())
                                                            .unwrap_or_default()
                                                    });
                                                    shorten_path(&path)
                                                }
                                            })
                                            .text_size(px(11.5))
                                            .line_height(px(15.0))
                                            .font_weight(FontWeight(550))
                                            .number_of_lines(1)
                                            .select_text()
                                            .text_color(tokens::text_muted()),
                                        ),
                                ),
                        ),
                ),
        )
        .child(
            view()
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    view()
                        .h(px(36.0))
                        .flex_row()
                        .items_center()
                        .gap(px(2.0))
                        .p(px(3.0))
                        .rounded(px(14.0))
                        .bg(AdaptiveColor::rgb(0xe8e5de, 0x1b241f))
                        .shadow_sm()
                        .child(tab_button(
                            app,
                            bot.id.clone(),
                            "bot.chat",
                            BotTab::Chat,
                            active_tab,
                        ))
                        .child(tab_button(
                            app,
                            bot.id.clone(),
                            "bot.tasks",
                            BotTab::Tasks,
                            active_tab,
                        )),
                )
                .child(bot_actions_menu(app, ui, action_bot)),
        );

    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_col()
        .child(header)
        .child(view().flex_1().min_h(px(0.0)).child(dynamic(move || {
            let current = active_tab.get();
            untracked(|| match current {
                BotTab::Chat => chat_view(
                    ChatViewOptions::new(
                        AcpTarget {
                            kind: "bot_chat".into(),
                            id: content_bot_id.clone(),
                        },
                        ChatMode::BotChat,
                    )
                    .base_path(content_base_path.clone()),
                )
                .into_element(),
                BotTab::Tasks => task_board(app, ui, content_bot_id.clone()).into_element(),
            })
        })))
        .into_element()
}

fn bot_actions_menu(app: AppStore, ui: UiStore, bot: Bot) -> impl IntoElement {
    let open = signal(false);
    let bot_id = bot.id.clone();
    let menu_open_path = bot.project_path.clone();
    let trigger = nsh_base::button()
        .cursor_pointer()
        .accessibility_label(app.t("bot.more"))
        .test_id("bot-actions-trigger")
        .size(px(36.0))
        .items_center()
        .justify_center()
        .rounded(px(12.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card.opacity(0.62))
        .text_color(tokens::text_2())
        .hover(|s| {
            s.bg(move || theme().card)
                .border_color(tokens::line_strong())
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(icon(IconName::More, 18.0));

    let target = AcpTarget {
        kind: "bot_chat".into(),
        id: bot_id.clone(),
    };
    let clear_id = bot_id.clone();
    let clear_disabled = move || {
        let empty = app.with_data(|data| {
            data.bot_chats
                .get(&clear_id)
                .map(|chat| chat.messages.is_empty())
                .unwrap_or(true)
        });
        let running = app.draft_running(&target);
        empty || running
    };
    let close_on_select = open;
    let content = controls::dropdown_panel()
        .test_id("bot-actions-menu")
        .w(px(220.0))
        .child(controls::dropdown_item_with_icon(
            Some(
                icon(IconName::FolderOpen, 15.0)
                    .text_color(tokens::text_muted())
                    .into_element(),
            ),
            move || app.t("bot.openFolder"),
            false,
            || false,
            {
                let path = menu_open_path.clone();
                move || {
                    close_on_select.set(false);
                    let path = path.clone();
                    app.run_void(move |core| async move { core.open_path(path).await });
                }
            },
        ))
        .child(controls::dropdown_item_with_icon(
            Some(
                icon(IconName::Edit, 15.0)
                    .text_color(tokens::text_muted())
                    .into_element(),
            ),
            move || app.t("bot.edit"),
            false,
            || false,
            {
                let bot_id = bot_id.clone();
                move || {
                    close_on_select.set(false);
                    let latest = app
                        .with_data(|data| data.bots.iter().find(|bot| bot.id == bot_id).cloned());
                    if let Some(latest) = latest {
                        ui.open_bot_modal(Some(latest));
                    }
                }
            },
        ))
        .child(controls::dropdown_item_with_icon(
            Some(
                icon(IconName::CircleX, 15.0)
                    .text_color(tokens::text_muted())
                    .into_element(),
            ),
            move || app.t("bot.clearHistory"),
            false,
            clear_disabled,
            {
                let bot_id = bot_id.clone();
                move || {
                    close_on_select.set(false);
                    let latest = app
                        .with_data(|data| data.bots.iter().find(|bot| bot.id == bot_id).cloned());
                    if let Some(latest) = latest {
                        confirm_clear_bot_chat(app, ui, &latest);
                    }
                }
            },
        ))
        .child(controls::dropdown_separator())
        .child(controls::dropdown_item_with_icon(
            Some(
                icon(IconName::Delete, 15.0)
                    .text_color(tokens::danger_strong())
                    .into_element(),
            ),
            move || app.t("bot.delete"),
            true,
            || false,
            {
                let bot_id = bot_id.clone();
                move || {
                    close_on_select.set(false);
                    let latest = app
                        .with_data(|data| data.bots.iter().find(|bot| bot.id == bot_id).cloned());
                    if let Some(latest) = latest {
                        confirm_delete_bot(app, ui, &latest);
                    }
                }
            },
        ));

    nsh_base::popover()
        .open(move || open.get())
        .on_open_change(move |event: &nsh_base::PopoverEvent| {
            if let nsh_base::PopoverEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .placement(Placement::Bottom)
        .align(Align::End)
        .offset(px(6.0))
        .margin(px(12.0))
        .trigger(trigger)
        .child(content)
        .into_element()
}

fn confirm_clear_bot_chat(app: AppStore, ui: UiStore, bot: &Bot) {
    let bot_id = bot.id.clone();
    let name = bot.name.clone();
    let target = AcpTarget {
        kind: "bot_chat".into(),
        id: bot_id.clone(),
    };
    if app.draft_running(&target) {
        return;
    }
    let confirm_name = name.clone();
    let work_id = bot_id.clone();
    ui.confirm(crate::state::ui::ConfirmRequest {
        title: crate::state::ui::LocalizedText::with(
            "bot.clearQuestion",
            &[("name", &confirm_name)],
        ),
        message: crate::state::ui::LocalizedText::key("bot.clearWarning"),
        confirm_label: Some(crate::state::ui::LocalizedText::key("bot.clear")),
        cancel_label: None,
        tone: crate::state::ui::ConfirmTone::Danger,
        on_confirm: std::rc::Rc::new(move || {
            let work_id = work_id.clone();
            let name = name.clone();
            let target = target.clone();
            app.run_with(
                move |core| async move { core.clear_bot_chat_shared(work_id).await },
                move |store, result| match result {
                    Ok(data) => {
                        store.apply_shared_snapshot(data);
                        store.clear_draft(&target, None, None);
                        store.clear_composer(&target);
                        store.notify(
                            store.t("bot.cleared"),
                            store.t_with("bot.startAgain", &[("name", &name)]),
                            crate::state::NoticeTone::Success,
                        );
                    }
                    Err(raw) => store.notify(
                        store.t("bot.clearFailed"),
                        i18n::error_message(store.locale(), &raw),
                        crate::state::NoticeTone::Error,
                    ),
                },
            );
        }),
    });
}

fn confirm_delete_bot(app: AppStore, ui: UiStore, bot: &Bot) {
    let bot_id = bot.id.clone();
    let name = bot.name.clone();
    let task_ids = app.with_data(|data| {
        data.tasks
            .iter()
            .filter(|task| task.bot_id == bot_id)
            .map(|task| task.id.clone())
            .collect::<Vec<_>>()
    });
    let count = task_ids.len().to_string();
    let path = shorten_path(&bot.project_path);
    let title_name = name.clone();
    let message_name = name.clone();
    let work_id = bot_id.clone();
    ui.confirm(crate::state::ui::ConfirmRequest {
        title: crate::state::ui::LocalizedText::with(
            "common.deleteNamed",
            &[("name", &title_name)],
        ),
        message: crate::state::ui::LocalizedText::with(
            "bot.deleteWarning",
            &[("name", &message_name), ("count", &count), ("path", &path)],
        ),
        confirm_label: Some(crate::state::ui::LocalizedText::key("bot.delete")),
        cancel_label: None,
        tone: crate::state::ui::ConfirmTone::Danger,
        on_confirm: std::rc::Rc::new(move || {
            let work_id = work_id.clone();
            let name = name.clone();
            let task_ids = task_ids.clone();
            let chat_id = bot_id.clone();
            app.run_with(
                move |core| async move { core.delete_bot_shared(work_id).await },
                move |store, result| match result {
                    Ok(data) => {
                        store.apply_shared_snapshot(data);
                        for task_id in &task_ids {
                            store.clear_draft(
                                &AcpTarget {
                                    kind: "task".into(),
                                    id: task_id.clone(),
                                },
                                None,
                                None,
                            );
                        }
                        store.clear_draft(
                            &AcpTarget {
                                kind: "bot_chat".into(),
                                id: chat_id.clone(),
                            },
                            None,
                            None,
                        );
                        if ui
                            .task_drawer_id()
                            .is_some_and(|task_id| task_ids.contains(&task_id))
                        {
                            ui.close_task_drawer();
                        }
                        ui.navigate(Route::Bots);
                        store.notify(
                            store.t_with("common.deletedNamed", &[("name", &name)]),
                            store.t("bot.filesKept"),
                            crate::state::NoticeTone::Success,
                        );
                    }
                    Err(raw) => store.notify(
                        store.t("bot.deleteFailed"),
                        i18n::error_message(store.locale(), &raw),
                        crate::state::NoticeTone::Error,
                    ),
                },
            );
        }),
    });
}

fn tab_button(
    app: AppStore,
    bot_id: String,
    key: &'static str,
    tab: BotTab,
    active_tab: Signal<BotTab>,
) -> impl IntoElement {
    let selected = move || active_tab.get() == tab;
    let icon_name = match tab {
        BotTab::Chat => IconName::Chat,
        BotTab::Tasks => IconName::Kanban,
    };
    let count_bot_id = bot_id.clone();
    let counts = computed(move || -> (u32, u32) {
        if tab != BotTab::Tasks {
            return (0, 0);
        }
        app.with_data(|data| {
            let mut active = 0u32;
            let mut approval = 0u32;
            for task in data.tasks.iter().filter(|task| task.bot_id == count_bot_id) {
                let target = AcpTarget {
                    kind: "task".into(),
                    id: task.id.clone(),
                };
                let status = app.effective_task_status(&target, &task.status);
                if status == "waiting_approval" {
                    approval += 1;
                    active += 1;
                } else if matches!(status.as_str(), "running" | "queued") {
                    active += 1;
                }
            }
            (active, approval)
        })
    });
    let running_chat = {
        let bot_id = bot_id.clone();
        std::rc::Rc::new(move || {
            if tab != BotTab::Chat {
                return None;
            }
            let target = AcpTarget {
                kind: "bot_chat".into(),
                id: bot_id.clone(),
            };
            app.draft_running(&target)
                .then(|| app.draft_has_permission(&target))
        })
    };
    let running_chat_when = running_chat.clone();
    let running_chat_dot = running_chat.clone();
    let selected_fill = move || AdaptiveColor::rgb(0xffffff, 0x2e3933);
    nsh_base::button()
        .cursor_pointer()
        .selected(selected)
        .on_press(move || active_tab.set(tab))
        .relative()
        .h(px(30.0))
        .px(px(12.0))
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .rounded(px(11.0))
        .bg(AdaptiveColor::TRANSPARENT)
        .hover(move |s| {
            if selected() {
                s
            } else {
                s.bg(tokens::hover_bg())
            }
        })
        .active(move |s| {
            if selected() {
                s.opacity(0.94)
            } else {
                s.bg(tokens::active_bg())
            }
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(when(selected, move || {
            view()
                .absolute()
                .inset(px(0.0))
                .rounded(px(11.0))
                .bg(selected_fill)
                .shadow_sm()
                .into_element()
        }))
        .child(icon(icon_name, 15.0).text_color(move || {
            if selected() {
                tokens::moss_600()()
            } else {
                tokens::text_faint()()
            }
        }))
        .child(
            text(move || app.t(key))
                .text_size(px(12.5))
                .line_height(px(17.0))
                .font_weight(FontWeight(650))
                .letter_spacing(px(-0.06))
                .text_color(move || {
                    if selected() {
                        tokens::heading()()
                    } else {
                        tokens::text_muted()()
                    }
                }),
        )
        .child(when(
            move || running_chat_when().is_some(),
            move || {
                let approval = running_chat_dot().unwrap_or(false);
                view()
                    .size(px(6.0))
                    .rounded_full()
                    .bg(move || {
                        theme()
                            .color(if approval { "warning" } else { "lime-500" })
                            .unwrap_or(theme().primary)
                    })
                    .into_element()
            },
        ))
        .child(when(
            move || tab == BotTab::Tasks && counts.get().0 > 0,
            move || {
                let (active_count, _) = counts.get();
                view()
                    .min_w(px(18.0))
                    .h(px(18.0))
                    .px(px(5.0))
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(move || {
                        let (_, approval_count) = counts.get();
                        let name = if approval_count > 0 {
                            "warning"
                        } else if selected() {
                            "lime-400"
                        } else {
                            "lime-hover"
                        };
                        theme().color(name).unwrap_or(theme().primary)
                    })
                    .child(
                        text(active_count.to_string())
                            .text_size(px(10.5))
                            .line_height(px(12.0))
                            .font_weight(FontWeight(750))
                            .text_color(move || {
                                let (_, approval_count) = counts.get();
                                if approval_count > 0 || selected() {
                                    tokens::ink_950()()
                                } else {
                                    tokens::lime_text()()
                                }
                            }),
                    )
                    .into_element()
            },
        ))
}

fn notice_host(app: AppStore) -> impl IntoElement {
    // Top-center deck: the newest notice sits in front, older notices peek out
    // behind with a small offset instead of stacking into a full-height column.
    view()
        .absolute()
        .top(px(18.0))
        .left(px(0.0))
        .right(px(0.0))
        .items_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(
            view()
                .relative()
                .w(px(384.0))
                .h(px(114.0))
                .pointer_events(PointerEvents::BoxNone)
                .child(each(
                    move || {
                        let mut notices = app.notices();
                        notices.reverse();
                        notices
                    },
                    |notice: &crate::state::Notice| notice.id,
                    move |notice, index| {
                        let notice = notice.get_untracked();
                        let dot_token = match notice.tone {
                            crate::state::NoticeTone::Success => "success",
                            crate::state::NoticeTone::Warning => "warning",
                            crate::state::NoticeTone::Error => "danger",
                            crate::state::NoticeTone::Info => "info",
                        };
                        view()
                            .test_id("notice")
                            .absolute()
                            .top(move || px(index.get() as f32 * 9.0))
                            .left(move || px(index.get() as f32 * 8.0))
                            .right(move || px(index.get() as f32 * 8.0))
                            .z_index(move || 30 - index.get() as i32)
                            .opacity(move || (1.0 - index.get() as f32 * 0.16).max(0.52))
                            .h(px(84.0))
                            .px(px(14.0))
                            .py(px(12.0))
                            .flex_col()
                            .justify_center()
                            .gap(px(4.0))
                            .rounded(px(16.0))
                            .border_1()
                            .border_color(move || theme().border)
                            .bg(move || theme().popover.opacity(0.94))
                            .backdrop_blur(px(16.0))
                            .glass_effect(nsh_core::GlassEffect::Regular)
                            .shadow_lg()
                            .pointer_events(PointerEvents::None)
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap_2()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .child(
                                                view().size(px(6.0)).flex_none().rounded_full().bg(
                                                    move || {
                                                        theme()
                                                            .color(dot_token)
                                                            .unwrap_or(theme().primary)
                                                    },
                                                ),
                                            )
                                            .child(
                                                text(notice.title.clone())
                                                    .flex_1()
                                                    .number_of_lines(1)
                                                    .text_size(px(13.5))
                                                    .line_height(px(18.0))
                                                    .font_weight(FontWeight(700))
                                                    .text_color(tokens::heading()),
                                            ),
                                    )
                                    .child(view().pointer_events(PointerEvents::Auto).child(
                                        controls::icon_button_label(
                                            icon(IconName::Close, 14.0),
                                            move || app.t("common.close"),
                                            {
                                                let id = notice.id;
                                                move || app.dismiss_notice(id)
                                            },
                                        ),
                                    )),
                            )
                            .child(
                                text(notice.message.clone())
                                    .number_of_lines(1)
                                    .pl(px(14.0))
                                    .text_size(px(12.5))
                                    .line_height(px(19.0))
                                    .text_color(tokens::text_muted()),
                            )
                    },
                )),
        )
}
