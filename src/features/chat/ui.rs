//! Private chat widgets: icons, attachment chips, the @ mention menu, the
//! permission card, the model/weight picker popover and the quota
//! indicator. Everything here builds on `src/ui` controls and theme
//! tokens; feature pages never assemble `nsh_base` styling themselves.

use nookmoor_core::models::{Attachment, PermissionRequestInfo, ProfileQuota, ToolStep};
use nsh_base::theme;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;
use nsh_core::Checked;
use serde_json::Value;

use crate::domain::format::{format_file_size, shorten_path};
use crate::domain::links;
use crate::domain::usage::{
    flatten_quota_meters, format_remaining_percent, meter_remaining_percent, quota_display_groups,
    quota_meter_tone, quota_window_label, QuotaTone,
};
use crate::features::chat::logic;
use crate::features::chat::state::ChatController;
use crate::state::i18n;
use crate::ui::quota::{quota_compact_groups_view, quota_groups_view, quota_tone_color};
use crate::ui::theme as tokens;

/* ---------------------------------- icons ---------------------------------- */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChatIcon {
    Paperclip,
    AtSign,
    ArrowUp,
    Square,
    ChevronDown,
    ChevronUp,
    ChevronRight,
    File,
    FileText,
    Check,
    X,
    Lock,
    Terminal,
    Pencil,
    Search,
    Sparkles,
    Globe,
    Trash,
    Copy,
    Alert,
    ArrowDown,
    Bot,
    Shield,
    Wrench,
    Route,
    ArrowUpRight,
    Plus,
    Sliders,
    Bolt,
}

fn markup_body(kind: ChatIcon) -> &'static str {
    match kind {
        ChatIcon::Paperclip => {
            r#"<path d="M20 11.5 12.6 18.9a4.6 4.6 0 0 1-6.5-6.5l8.2-8.2a3 3 0 0 1 4.3 4.3l-8.2 8.2a1.4 1.4 0 0 1-2-2l7.4-7.4"/>"#
        }
        ChatIcon::AtSign => {
            r#"<circle cx="12" cy="12" r="4"/><path d="M16 8v5a3 3 0 0 0 6 0v-1a10 10 0 1 0-3.5 7.7"/>"#
        }
        ChatIcon::ArrowUp => r#"<path d="M12 19V5"/><path d="m5 12 7-7 7 7"/>"#,
        ChatIcon::Square => {
            r#"<rect x="6.5" y="6.5" width="11" height="11" rx="2" fill="currentColor" stroke="none"/>"#
        }
        ChatIcon::ChevronDown => r#"<path d="m6 9 6 6 6-6"/>"#,
        ChatIcon::ChevronUp => r#"<path d="m18 15-6-6-6 6"/>"#,
        ChatIcon::ChevronRight => r#"<path d="m9 18 6-6-6-6"/>"#,
        ChatIcon::File => {
            r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7z"/><path d="M15 2v5h5"/>"#
        }
        ChatIcon::FileText => {
            r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7z"/><path d="M15 2v5h5"/><path d="M9 13h6"/><path d="M9 17h6"/>"#
        }
        ChatIcon::Check => r#"<path d="M20 6 9 17l-5-5"/>"#,
        ChatIcon::X => r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#,
        ChatIcon::Lock => {
            r#"<rect x="4" y="11" width="16" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/>"#
        }
        ChatIcon::Terminal => r#"<path d="m4 17 6-6-6-6"/><path d="M12 19h8"/>"#,
        ChatIcon::Pencil => r#"<path d="M17 3a2.8 2.8 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5z"/>"#,
        ChatIcon::Search => r#"<circle cx="11" cy="11" r="7"/><path d="m21 21-4.3-4.3"/>"#,
        ChatIcon::Sparkles => {
            r#"<path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9Z"/><path d="M19 15l.75 2.25L22 18l-2.25.75L19 21l-.75-2.25L16 18l2.25-.75Z"/>"#
        }
        ChatIcon::Globe => {
            r#"<circle cx="12" cy="12" r="9"/><path d="M3 12h18"/><path d="M12 3c2.5 2.6 4 5.6 4 9s-1.5 6.4-4 9c-2.5-2.6-4-5.6-4-9s1.5-6.4 4-9z"/>"#
        }
        ChatIcon::Trash => {
            r#"<path d="M3 6h18"/><path d="M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2"/><path d="m19 6-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/>"#
        }
        ChatIcon::Copy => {
            r#"<rect x="9" y="9" width="12" height="12" rx="2"/><path d="M5 15V5a2 2 0 0 1 2-2h10"/>"#
        }
        ChatIcon::Alert => {
            r#"<path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#
        }
        ChatIcon::ArrowDown => r#"<path d="M12 5v14"/><path d="m5 12 7 7 7-7"/>"#,
        ChatIcon::Bot => {
            r#"<rect x="4" y="8" width="16" height="12" rx="3"/><path d="M12 8V5"/><path d="M8 5h8"/><circle cx="9" cy="13" r="0.6" fill="currentColor" stroke="none"/><circle cx="15" cy="13" r="0.6" fill="currentColor" stroke="none"/>"#
        }
        ChatIcon::Shield => r#"<path d="M12 3 5 6v5c0 4.5 3 8 7 10 4-2 7-5.5 7-10V6l-7-3z"/>"#,
        ChatIcon::Wrench => {
            r#"<path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/>"#
        }
        ChatIcon::Route => {
            r#"<circle cx="6" cy="19" r="3"/><path d="M9 19h8.5a3.5 3.5 0 0 0 0-7h-11a3.5 3.5 0 0 1 0-7H15"/><circle cx="18" cy="5" r="3"/>"#
        }
        ChatIcon::ArrowUpRight => r#"<path d="M7 7h10v10"/><path d="M7 17 17 7"/>"#,
        ChatIcon::Plus => r#"<path d="M12 5v14"/><path d="M5 12h14"/>"#,
        ChatIcon::Bolt => r#"<path d="M13 2 4.5 13.5H11L10 22l8.5-11.5H12L13 2z"/>"#,
        ChatIcon::Sliders => {
            r#"<path d="M4 6h10"/><path d="M18 6h2"/><path d="M4 12h2"/><path d="M10 12h10"/><path d="M4 18h8"/><path d="M16 18h4"/><circle cx="16" cy="6" r="2"/><circle cx="8" cy="12" r="2"/><circle cx="14" cy="18" r="2"/>"#
        }
    }
}

pub(crate) fn icon(kind: ChatIcon, size: f32) -> Svg {
    let markup = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
        markup_body(kind)
    );
    svg(ImageSrc::svg_markup(&markup))
        .size(px(size))
        .flex_none()
}

/* --------------------------------- primitives ------------------------------ */

pub(crate) fn subtle_text(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    text(label)
        .text_size(px(12.5))
        .text_color(tokens::text_muted())
}

fn spinner() -> AnyElement {
    text("…")
        .text_size(px(14.0))
        .text_color(tokens::lime_text())
        .into_element()
}

/* -------------------------------- attachments ------------------------------ */

fn attachment_source(attachment: &Attachment) -> Option<String> {
    logic::image_source_for_attachment(attachment)
}

/// One attachment chip in the composer (removable) or under a message.
pub(crate) fn attachment_chip(
    app: crate::state::AppStore,
    controller: ChatController,
    attachment: Attachment,
    removable: bool,
    on_dark: bool,
) -> AnyElement {
    let id = attachment.id.clone();
    let preview = attachment.clone();
    let source = attachment_source(&attachment);
    let name_for_size = attachment.name.clone();
    let thumbnail = source.map(|src| {
        image(src)
            .size(px(28.0))
            .rounded(px(8.0))
            .object_fit(ResizeMode::Cover)
            .into_element()
    });
    let open_label = app.t_with("file.open", &[("path", &attachment.name)]);
    let surface = move || {
        if on_dark {
            theme().sidebar_foreground.opacity(0.10)
        } else {
            theme().card
        }
    };
    let border = move || {
        if on_dark {
            theme().sidebar_foreground.opacity(0.14)
        } else {
            theme().border
        }
    };
    let name_color = move || {
        if on_dark {
            tokens::user_bubble_fg()()
        } else {
            theme().foreground
        }
    };
    let size_color = move || {
        if on_dark {
            tokens::user_bubble_fg()().opacity(0.55)
        } else {
            tokens::text_faint()()
        }
    };
    let thumb = view()
        .size(px(28.0))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .border_1()
        .border_color(border)
        .bg(surface)
        .overflow_hidden()
        .child(match thumbnail {
            Some(thumbnail) => thumbnail,
            None => icon(
                if attachment.kind == "text" {
                    ChatIcon::FileText
                } else {
                    ChatIcon::File
                },
                15.0,
            )
            .text_color(move || {
                if on_dark {
                    tokens::user_bubble_fg()().opacity(0.8)
                } else {
                    tokens::text_muted()()
                }
            })
            .into_element(),
        });

    let mut chip = view()
        .flex_none()
        .max_w(px(240.0))
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .pl(px(4.0))
        .pr(px(if removable { 2.0 } else { 6.0 }))
        .py(px(4.0))
        .rounded(px(11.0))
        .border_1()
        .border_color(move || {
            if on_dark {
                theme().sidebar_foreground.opacity(0.14)
            } else {
                tokens::line_soft()()
            }
        })
        .bg(move || {
            if on_dark {
                tokens::user_bubble_fg()().opacity(0.10)
            } else {
                tokens::surface_2()()
            }
        })
        .label(open_label.clone())
        .cursor_pointer()
        .hover(move |s| {
            if on_dark {
                s.bg(tokens::user_bubble_fg()().opacity(0.16))
            } else {
                s.bg(tokens::card())
            }
        })
        .on_press(move || controller.open_attachment(&preview))
        .child(thumb)
        .child(
            view()
                .flex_col()
                .min_w(px(0.0))
                .gap(px(0.0))
                .child(
                    text(attachment.name.clone())
                        .text_size(px(11.5))
                        .line_height(px(15.0))
                        .font_weight(FontWeight(650))
                        .text_color(name_color)
                        .number_of_lines(1),
                )
                .child(
                    text(format_file_size(Some(attachment.size)))
                        .text_size(px(10.0))
                        .line_height(px(13.0))
                        .text_color(size_color),
                ),
        );
    if removable {
        let remove_id = id.clone();
        chip = chip.child(
            nsh_base::button()
                .cursor_pointer()
                .size(px(20.0))
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .text_color(move || {
                    if on_dark {
                        tokens::user_bubble_fg()().opacity(0.65)
                    } else {
                        tokens::text_faint()()
                    }
                })
                .accessibility_label(app.t_with("attachment.remove", &[("name", &name_for_size)]))
                .hover(move |s| {
                    if on_dark {
                        s.bg(theme().sidebar_foreground.opacity(0.16))
                            .text_color(tokens::user_bubble_fg())
                    } else {
                        s.bg(tokens::danger_bg()).text_color(tokens::danger())
                    }
                })
                .on_press(move || controller.remove_attachment(&remove_id))
                .child(icon(ChatIcon::X, 12.0)),
        );
    } else {
        chip = chip.child(icon(ChatIcon::ChevronRight, 12.0).text_color(move || {
            if on_dark {
                tokens::user_bubble_fg()().opacity(0.55)
            } else {
                tokens::text_faint()()
            }
        }));
    }
    chip.into_element()
}

/* ------------------------------- permission -------------------------------- */

fn permission_option_button(
    label: String,
    primary: bool,
    reject: bool,
    busy: bool,
    disabled: bool,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    let bg = move || {
        if primary {
            tokens::button_ink_bg()()
        } else if reject {
            AdaptiveColor::TRANSPARENT
        } else {
            theme().card
        }
    };
    let fg = move || {
        if primary {
            tokens::button_ink_fg()()
        } else if reject {
            tokens::danger()()
        } else {
            theme().foreground
        }
    };
    let border = move || {
        if primary {
            tokens::button_ink_bg()()
        } else if reject {
            AdaptiveColor::TRANSPARENT
        } else {
            theme().border
        }
    };
    nsh_base::button()
        .cursor_pointer()
        .disabled(disabled)
        .on_press(on_press)
        .h(px(32.0))
        .px(px(11.0))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .hover(move |s| {
            if primary {
                s.bg(tokens::button_ink_hover())
            } else if reject {
                s.bg(tokens::danger_bg())
            } else {
                s.bg(tokens::panel_hover())
                    .border_color(tokens::line_strong())
            }
        })
        .active(|s| s.opacity(0.82))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.55))
        .child(if busy {
            spinner()
        } else if primary {
            icon(ChatIcon::Shield, 14.0).into_element()
        } else {
            view().into_element()
        })
        .child(
            text(label)
                .text_size(px(12.5))
                .line_height(px(17.0))
                .font_weight(FontWeight(650))
                .text_color(fg),
        )
        .into_element()
}

/// The card a pending permission request renders inside the streaming row.
pub(crate) fn permission_card(
    app: crate::state::AppStore,
    controller: ChatController,
    request: PermissionRequestInfo,
) -> AnyElement {
    let (title, kind, raw_input, locations) = logic::permission_tool_fields(&request);
    let command = if kind == "execute" {
        logic::command_summary(raw_input.as_ref())
    } else {
        None
    };
    let extra = logic::extra_input_summary(raw_input.as_ref(), command.is_some());
    let base_path = controller.base_path();
    let options: Vec<Value> = request.options.as_array().cloned().unwrap_or_default();
    let primary = logic::primary_permission_option(&request.options);
    let busy = move || controller.permission_busy.get();
    let busy_any = busy().is_some();
    let request_id = request.request_id.clone();

    let mut card = view()
        .w_full()
        .mt(px(10.0))
        .mb(px(4.0))
        .p(px(14.0))
        .flex_col()
        .gap(px(2.0))
        .rounded(px(16.0))
        .border_1()
        .border_color(tokens::warning_line())
        .bg_linear_to_b()
        .gradient_from(tokens::permission_bg())
        .gradient_to(tokens::warning_bg())
        .child(
            view()
                .flex_row()
                .items_start()
                .gap(px(10.0))
                .child(
                    view()
                        .size(px(34.0))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(11.0))
                        .bg(tokens::warning_line())
                        .text_color(tokens::warning_strong())
                        .child(icon(ChatIcon::Lock, 17.0)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    text(move || app.t("permission.required"))
                                        .text_size(px(11.0))
                                        .line_height(px(15.0))
                                        .font_weight(FontWeight(750))
                                        .letter_spacing(px(0.55))
                                        .text_color(tokens::warning_strong()),
                                )
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(5.0))
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded_full()
                                        .bg(move || tokens::warning()().opacity(0.10))
                                        .child(
                                            view()
                                                .size(px(5.0))
                                                .rounded_full()
                                                .bg(tokens::warning()),
                                        )
                                        .child(
                                            text(move || app.t("permission.waiting"))
                                                .text_size(px(10.0))
                                                .line_height(px(13.0))
                                                .font_weight(FontWeight(650))
                                                .letter_spacing(px(0.2))
                                                .text_color(tokens::warning_strong()),
                                        ),
                                ),
                        )
                        .child(
                            text(if title.trim().is_empty() {
                                app.t("permission.request")
                            } else {
                                title.clone()
                            })
                            .text_size(px(13.8))
                            .line_height(px(20.0))
                            .font_weight(FontWeight(700))
                            .text_color(tokens::heading()),
                        ),
                ),
        );

    if !locations.is_empty() || command.is_some() || extra.is_some() {
        let mut details = view().flex_col().gap(px(5.0)).mt(px(10.0));
        for path in &locations {
            let resolved = links::resolve_local_path(path, base_path.as_deref());
            let previewable = links::preview_kind_for_path(&resolved).is_some();
            let shown = shorten_path(path);
            let open_target = resolved.clone();
            let row = view()
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .px(px(9.0))
                .py(px(6.0))
                .rounded(px(9.0))
                .bg(move || theme().card.opacity(0.72))
                .border_1()
                .border_color(tokens::warning_line())
                .child(icon(ChatIcon::FileText, 14.0).text_color(tokens::warning_strong()))
                .child(
                    text(shown)
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .number_of_lines(1)
                        .text_color(tokens::text_2()),
                );
            details = details.child(if previewable {
                row.cursor_pointer()
                    .hover(|s| {
                        s.border_color(tokens::moss_500())
                            .bg(tokens::moss_100())
                            .text_color(tokens::moss_700())
                    })
                    .on_press(move || controller.open_link(&format!("file://{open_target}")))
            } else {
                row
            });
        }
        if let Some(command) = command {
            details = details.child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(7.0))
                    .px(px(9.0))
                    .py(px(6.0))
                    .rounded(px(9.0))
                    .bg(move || theme().card.opacity(0.72))
                    .border_1()
                    .border_color(tokens::warning_line())
                    .child(icon(ChatIcon::Terminal, 14.0).text_color(tokens::warning_strong()))
                    .child(
                        text(format!(
                            "$ {}",
                            crate::domain::format::truncate(&command, 120)
                        ))
                        .text_size(px(11.5))
                        .line_height(px(16.0))
                        .font_family(tokens::font_mono())
                        .text_color(tokens::text_2()),
                    ),
            );
        }
        if let Some(extra) = extra {
            details = details.child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(7.0))
                    .px(px(9.0))
                    .py(px(6.0))
                    .rounded(px(9.0))
                    .bg(move || theme().card.opacity(0.72))
                    .border_1()
                    .border_color(tokens::warning_line())
                    .child(icon(ChatIcon::FileText, 14.0).text_color(tokens::warning_strong()))
                    .child(
                        text(extra)
                            .text_size(px(11.5))
                            .line_height(px(16.0))
                            .text_color(tokens::text_2()),
                    ),
            );
        }
        card = card.child(details);
    }

    if let Some(error) = controller.permission_error.get() {
        card = card.child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .mt(px(8.0))
                .text_color(tokens::danger())
                .child(icon(ChatIcon::Alert, 14.0))
                .child(text(error).text_size(px(12.0))),
        );
    }

    let mut buttons = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap(px(8.0));
    for option in options {
        let Some(option_id) = option.get("optionId").and_then(Value::as_str) else {
            continue;
        };
        let option_id = option_id.to_string();
        let option_kind = option
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let raw_name = option
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let label = if raw_name.is_empty() {
            option_id.clone()
        } else {
            i18n::permission_label(app.locale(), raw_name)
        };
        let is_primary = primary.as_deref() == Some(option_id.as_str());
        let reject = option_kind.starts_with("reject");
        let this_busy = busy().as_deref() == Some(option_id.as_str());
        let disabled = busy_any;
        let request_id = request_id.clone();
        buttons = buttons.child(permission_option_button(
            label,
            is_primary,
            reject,
            this_busy,
            disabled,
            move || {
                if !disabled {
                    controller.answer_permission(&request_id, Some(option_id.clone()));
                }
            },
        ));
    }

    card.child(view().flex_row().justify_end().mt(px(12.0)).child(buttons))
        .into_element()
}

/* ------------------------------- model picker ------------------------------ */

#[derive(Clone, Debug, PartialEq)]
struct QuotaChipSummary {
    tone: QuotaTone,
    fraction: f32,
    aria: String,
}

/// The composer's quota overlay: a thin remaining-quota bar drawn inside the
/// model trigger button under its text. Pressing the bar opens the detailed
/// quota popover for the currently selected agent.
fn quota_overlay(
    app: crate::state::AppStore,
    profile_id: Memo<String>,
    ids: ModelSelectorIds,
) -> AnyElement {
    let open = signal(false);
    let summary = computed(move || {
        let id = profile_id.get();
        let locale = app.locale();
        app.with_data(|data| {
            let quota = data.profile_quotas.get(&id)?;
            let profile_name = data
                .profiles
                .iter()
                .find(|profile| profile.id == id)
                .map(|profile| profile.name.clone())
                .unwrap_or_default();
            let now = logic::now_ms();
            let meters: Vec<_> = flatten_quota_meters(&quota.pools)
                .into_iter()
                .filter_map(|(pool, meter)| {
                    let used = logic::meter_percent(meter)?;
                    let remaining = meter_remaining_percent(meter)?;
                    let tone = quota_meter_tone(meter, pool.state.as_deref(), Some(remaining), now);
                    Some((pool.clone(), meter.clone(), used, remaining, tone))
                })
                .collect();
            let primary = meters
                .iter()
                .max_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal))?
                .clone();
            let remaining_percent = format_remaining_percent(locale, primary.3);
            let aria = i18n::t_with(
                locale,
                "quota.remainingAria",
                &[("label", &profile_name), ("percent", &remaining_percent)],
            );
            Some(QuotaChipSummary {
                tone: primary.4,
                fraction: (primary.3 / 100.0).clamp(0.0, 1.0) as f32,
                aria,
            })
        })
    });
    let has_quota = computed(move || summary.get().is_some());
    when(
        move || has_quota.get(),
        move || {
            let content = dynamic(move || {
                let id = profile_id.get();
                let locale = app.locale();
                let now = chrono::Utc::now().timestamp_millis();
                let (name, accent, groups) = app.with_data(|data| {
                    let profile = data.profiles.iter().find(|profile| profile.id == id);
                    let name = profile
                        .map(|profile| profile.name.clone())
                        .unwrap_or_default();
                    let accent = profile
                        .map(|profile| tokens::normalize_accent(&profile.accent))
                        .unwrap_or("lime");
                    let groups = data
                        .profile_quotas
                        .get(&id)
                        .map(|quota| quota_display_groups(locale, &quota.pools, now))
                        .unwrap_or_default();
                    (name, accent, groups)
                });
                let mut body = view().w_full().flex_col().gap(px(8.0)).child(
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
                            text(name)
                                .text_size(px(12.5))
                                .line_height(px(16.0))
                                .font_weight(FontWeight(750))
                                .letter_spacing(px(-0.1))
                                .text_color(tokens::heading()),
                        ),
                );
                if groups.is_empty() {
                    body = body.child(
                        text(move || app.t("nav.noQuota"))
                            .text_size(px(11.0))
                            .line_height(px(16.0))
                            .text_color(tokens::text_faint()),
                    );
                } else {
                    body = body.child(
                        scroll()
                            .wheel_line_height(px(36.0))
                            .max_h(px(320.0))
                            .child(quota_groups_view(&groups)),
                    );
                }
                view()
                    .test_id(ids.quota_panel)
                    .w(px(304.0))
                    .p(px(13.0))
                    .rounded(px(16.0))
                    .border_1()
                    .border_color(move || theme().border)
                    .bg(move || theme().popover.opacity(0.92))
                    .backdrop_blur(px(18.0))
                    .glass_effect(nsh_core::GlassEffect::Regular)
                    .shadow_lg()
                    .child(body)
                    .into_element()
            });
            let bar = nsh_base::button()
                .cursor_pointer()
                .test_id(ids.quota)
                .accessibility_label(move || summary.get().map(|s| SharedString::from(s.aria)))
                .focus_visible(|s| {
                    s.outline(px(2.0))
                        .outline_offset(px(-2.0))
                        .outline_color(move || theme().ring)
                })
                .w_full()
                .h_full()
                .px(px(0.0))
                .pb(px(2.5))
                .flex_col()
                .justify_end()
                .hover(|s| s.opacity(0.86))
                .child(dynamic(move || {
                    let Some(s) = summary.get() else {
                        return view().into_element();
                    };
                    let fraction = s.fraction;
                    let tone = s.tone;
                    view()
                        .test_id(ids.quota_bar)
                        .w_full()
                        .h(px(2.5))
                        .rounded_full()
                        .bg(move || theme().foreground.opacity(0.10))
                        .overflow_hidden()
                        .child(
                            view()
                                .h_full()
                                .w(relative(fraction))
                                .rounded_full()
                                .bg(move || quota_tone_color(tone)),
                        )
                        .into_element()
                }));
            let popover = nsh_base::popover()
                .open(move || open.get())
                .on_open_change(move |event: &nsh_base::PopoverEvent| {
                    if let nsh_base::PopoverEvent::OpenChange(next, _) = event {
                        open.set(*next);
                    }
                })
                .placement(Placement::Top)
                .align(Align::End)
                .offset(px(8.0))
                .margin(px(12.0))
                .trigger(bar)
                .child(content)
                .w_full()
                .h_full()
                .into_element();
            view()
                .absolute()
                .left(px(9.0))
                .right(px(9.0))
                .bottom(px(0.0))
                .h(px(12.0))
                .child(popover)
                .into_element()
        },
    )
    .into_element()
}

/// Test ids for one model selector instance. Each mounted selector needs its
/// own ids because the task board and the task drawer composer can be on
/// screen at the same time.
#[derive(Clone, Copy)]
pub(crate) struct ModelSelectorIds {
    pub trigger: &'static str,
    pub label: &'static str,
    pub weight: &'static str,
    pub quota: &'static str,
    pub quota_bar: &'static str,
    pub quota_panel: &'static str,
}

pub(crate) const CHAT_MODEL_IDS: ModelSelectorIds = ModelSelectorIds {
    trigger: "chat-model-trigger",
    label: "chat-model-label",
    weight: "chat-model-weight",
    quota: "chat-model-quota",
    quota_bar: "chat-model-quota-bar",
    quota_panel: "chat-quota-panel",
};

pub(crate) const TASK_CHAT_MODEL_IDS: ModelSelectorIds = ModelSelectorIds {
    trigger: "task-chat-model-trigger",
    label: "task-chat-model-label",
    weight: "task-chat-model-weight",
    quota: "task-chat-model-quota",
    quota_bar: "task-chat-model-quota-bar",
    quota_panel: "task-chat-quota-panel",
};

pub(crate) const TASK_BOARD_MODEL_IDS: ModelSelectorIds = ModelSelectorIds {
    trigger: "task-model-trigger",
    label: "task-model-label",
    weight: "task-model-weight",
    quota: "task-model-quota",
    quota_bar: "task-model-quota-bar",
    quota_panel: "task-quota-panel",
};

#[derive(Clone, Debug, PartialEq)]
struct ModelTriggerSummary {
    accent: &'static str,
    profile_name: String,
    model_label: Option<String>,
    weight_label: Option<String>,
    fast: bool,
}

#[derive(Clone)]
struct ProfileQuotaView {
    label: String,
    fraction: f32,
    tone: QuotaTone,
}

fn profile_quota_view(
    app: crate::state::AppStore,
    quota: &ProfileQuota,
) -> Option<ProfileQuotaView> {
    let now = logic::now_ms();
    let (meter, remaining, tone) = flatten_quota_meters(&quota.pools)
        .into_iter()
        .filter_map(|(pool, meter)| {
            let remaining = meter_remaining_percent(meter)?;
            let tone = quota_meter_tone(meter, pool.state.as_deref(), Some(remaining), now);
            Some((meter.clone(), remaining, tone))
        })
        .min_by(|left, right| {
            left.1
                .partial_cmp(&right.1)
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
    let window = quota_window_label(app.locale(), &meter);
    let remaining_text = app.t_with(
        "quota.remaining",
        &[
            ("amount", &format_remaining_percent(app.locale(), remaining)),
            ("unit", ""),
        ],
    );
    let label = if window.trim().is_empty() {
        remaining_text
    } else {
        format!("{window} · {remaining_text}")
    };
    Some(ProfileQuotaView {
        label,
        fraction: (remaining / 100.0).clamp(0.0, 1.0) as f32,
        tone,
    })
}

fn compact_weight_label(label: &str) -> String {
    label
        .split(" · ")
        .next()
        .unwrap_or(label)
        .trim()
        .to_string()
}

fn fast_switch(
    app: crate::state::AppStore,
    picker: crate::features::chat::picker::ModelPicker,
    profile_id: String,
    checked: bool,
) -> AnyElement {
    let label = app.t("picker.fastMode");
    let aria = label.clone();
    nsh_base::button()
        .cursor_pointer()
        .test_id("model-picker-fast-toggle")
        .accessibility_label(move || Some(SharedString::from(aria.clone())))
        .accessibility_state(move || AccessibilityState {
            checked: Some(if checked {
                Checked::True
            } else {
                Checked::False
            }),
            ..AccessibilityState::default()
        })
        .on_press(move || picker.set_fast(&profile_id, !checked))
        .flex_none()
        .w(px(36.0))
        .h(px(20.0))
        .p(px(2.0))
        .flex_row()
        .items_center()
        .rounded_full()
        .bg(move || {
            if checked {
                tokens::moss_600()()
            } else {
                tokens::paper_3()()
            }
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(
            view()
                .size(px(16.0))
                .flex_none()
                .rounded_full()
                .bg(move || {
                    if checked {
                        theme().card
                    } else {
                        tokens::sidebar_foreground()()
                    }
                })
                .shadow_sm()
                .when(checked, |thumb| thumb.translate_x(px(16.0))),
        )
        .into_element()
}

fn fast_control(
    app: crate::state::AppStore,
    picker: crate::features::chat::picker::ModelPicker,
    profile_id: String,
    checked: bool,
) -> AnyElement {
    view()
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(
            text(move || app.t("picker.fastMode"))
                .text_size(px(11.0))
                .line_height(px(15.0))
                .font_weight(FontWeight(600))
                .text_color(tokens::text_muted()),
        )
        .child(fast_switch(app, picker, profile_id, checked))
        .into_element()
}

fn effort_slider(
    app: crate::state::AppStore,
    picker: crate::features::chat::picker::ModelPicker,
    profile_id: String,
    choices: &logic::WeightChoices,
    current: Option<&str>,
    label_size: f32,
    slider_width: f32,
) -> AnyElement {
    let options = choices.options.clone();
    let count = options.len();
    let active_index = options
        .iter()
        .position(|option| Some(option.id.as_str()) == current)
        .unwrap_or(0);
    let fraction = if count > 1 {
        active_index as f32 / (count - 1) as f32
    } else {
        0.0
    };
    // Nodes are evenly distributed; the track runs from the center of the
    // first node to the center of the last node so the endpoints themselves
    // are the line's round caps.
    let node_slot = if count > 0 {
        slider_width / count as f32
    } else {
        slider_width
    };
    let track_inset = node_slot / 2.0;
    let track_width =
        (slider_width * (count.saturating_sub(1)) as f32 / count.max(1) as f32).max(0.0);
    let mut nodes = view().w_full().flex_row().items_start();
    for (index, option) in options.into_iter().enumerate() {
        let active = index == active_index;
        let label = logic::translate_known_weight(app.locale(), &option.name);
        let aria = label.clone();
        let id = profile_id.clone();
        let option_id = option.id.clone();
        let label_color = move || {
            if active {
                tokens::moss_700()()
            } else {
                tokens::text_muted()()
            }
        };
        let dot_base = if active { 12.0 } else { 8.0 };
        let dot_hover = if active { 14.0 } else { 12.0 };
        let dot = view()
            .size(px(dot_base))
            .rounded_full()
            .border_1()
            .border_color(move || {
                if active {
                    tokens::moss_600()()
                } else {
                    tokens::line_strong()()
                }
            })
            .bg(move || {
                if active {
                    tokens::moss_600()()
                } else {
                    theme().card
                }
            })
            .group_hover(move |s| s.size(px(dot_hover)));
        nodes = nodes.child(
            nsh_base::button()
                .cursor_pointer()
                .test_id("model-picker-effort-node")
                .accessibility_label(aria)
                .selected(active)
                .on_press(move || picker.select_weight(&id, option_id.clone()))
                .group()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .items_center()
                .gap(px(5.0))
                .pt(px(3.0))
                .pb(px(2.0))
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .child(
                    view()
                        .size(px(18.0))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .child(dot),
                )
                .child(
                    view().w_full().items_center().overflow_hidden().child(
                        text(label)
                            .text_size(px(label_size))
                            .line_height(px(13.0))
                            .font_weight(if active {
                                FontWeight(650)
                            } else {
                                FontWeight(500)
                            })
                            .number_of_lines(1)
                            .text_color(label_color),
                    ),
                ),
        );
    }
    let mut track = view().relative().w_full();
    if count > 1 {
        track = track.child(
            view()
                .absolute()
                .left(px(track_inset))
                .top(px(11.0))
                .h(px(2.0))
                .w(px(track_width))
                .rounded_full()
                .bg(move || theme().border)
                .overflow_hidden()
                .child(
                    view()
                        .h_full()
                        .w(relative(fraction))
                        .rounded_full()
                        .bg(tokens::moss_500()),
                ),
        );
    }
    track = track.child(nodes);
    view().w_full().flex_col().child(track).into_element()
}

/// The model / weight selector: a trigger chip plus a two-column popover
/// with the profile list (left, with quota bars), and the active profile's
/// effort slider + fast toggle and searchable model list (right).
pub(crate) fn model_selector(
    app: crate::state::AppStore,
    picker: crate::features::chat::picker::ModelPicker,
    running: Memo<bool>,
    weight_only_when_running: bool,
    hero: bool,
    quota_profile: Option<Memo<String>>,
    ids: ModelSelectorIds,
) -> AnyElement {
    let pane_profile = signal(String::new());
    let model_query = signal(String::new());
    let weight_only = move || running.get() && weight_only_when_running;
    let disabled = move || running.get() && !weight_only_when_running;

    let trigger_summary = computed(move || {
        app.with_data(|data| {
            let selected = data
                .profiles
                .iter()
                .find(|profile| profile.id == picker.profile_id.get())
                .cloned();
            let Some(profile) = selected else {
                return ModelTriggerSummary {
                    accent: "lime",
                    profile_name: app.t("picker.empty"),
                    model_label: None,
                    weight_label: None,
                    fast: false,
                };
            };
            let meta = picker.current_meta(data);
            let pending_model = picker.pending_model.get();
            let model = match pending_model {
                Some(pending)
                    if logic::get_model_choices(meta.as_ref())
                        .options
                        .iter()
                        .any(|option| option.id == pending) =>
                {
                    Some(pending)
                }
                _ => logic::get_model_choices(meta.as_ref()).current,
            };
            let model_label = model.as_ref().map(|model| {
                let full = logic::get_model_name(meta.as_ref(), Some(model))
                    .unwrap_or_else(|| model.clone());
                logic::shorten_model_label(&profile.name, &full)
            });
            let weight_label = logic::get_weight_choices(meta.as_ref()).and_then(|choices| {
                let pending = picker.pending_weight.get();
                let wanted = match pending {
                    Some(pending) if choices.options.iter().any(|option| option.id == pending) => {
                        Some(pending)
                    }
                    _ => choices.current,
                };
                wanted.map(|wanted| {
                    let name = choices
                        .options
                        .iter()
                        .find(|option| option.id == wanted)
                        .map(|option| option.name.clone())
                        .unwrap_or_else(|| wanted.clone());
                    compact_weight_label(&logic::translate_known_weight(app.locale(), &name))
                })
            });
            let fast = logic::get_fast_mode_choices(meta.as_ref())
                .is_some_and(|choices| logic::fast_is_on(&choices, picker.pending_fast.get()));
            ModelTriggerSummary {
                accent: tokens::normalize_accent(&profile.accent),
                profile_name: profile.name,
                model_label,
                weight_label,
                fast,
            }
        })
    });

    let quota_layer = quota_profile.map(|profile_id| quota_overlay(app, profile_id, ids));
    let trigger = nsh_base::button()
        .cursor_pointer()
        .accessibility_label(move || Some(SharedString::from(app.t("picker.agents"))))
        .test_id(ids.trigger)
        .flex_row()
        .flex_none()
        .max_w(px(if hero { 340.0 } else { 330.0 }))
        .min_w(px(0.0))
        .h(px(36.0))
        .items_center()
        .gap(px(2.0))
        .px(px(9.0))
        .pb(px(3.0))
        .overflow_hidden()
        .rounded(px(10.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(tokens::surface_2())
        .text_color(move || theme().foreground)
        .disabled(disabled)
        .hover(|s| s.bg(tokens::card()).border_color(tokens::line()))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.55))
        .child(
            view()
                .size(px(12.0))
                .flex_none()
                .items_center()
                .justify_center()
                .child(dynamic(move || {
                    let summary = trigger_summary.get();
                    let accent = summary.accent;
                    if summary.fast {
                        icon(ChatIcon::Bolt, 12.0)
                            .test_id("model-fast-indicator")
                            .text_color(move || tokens::accent_solid(accent)())
                            .into_element()
                    } else {
                        view()
                            .size(px(7.0))
                            .rounded_full()
                            .bg(move || tokens::accent_solid(accent)())
                            .into_element()
                    }
                })),
        )
        .child(
            view()
                .flex_shrink(1.0)
                .min_w(px(0.0))
                .overflow_hidden()
                .test_id(ids.label)
                .child(dynamic(move || {
                    let summary = trigger_summary.get();
                    let label = if weight_only() {
                        summary.profile_name
                    } else {
                        let mut parts = vec![summary.profile_name];
                        if let Some(model) = summary.model_label.filter(|name| !name.is_empty()) {
                            parts.push(model);
                        }
                        parts.join(" · ")
                    };
                    text(label)
                        .text_size(px(if hero { 12.5 } else { 12.0 }))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(600))
                        .number_of_lines(1)
                        .text_overflow(nsh_core::EllipsizeMode::Middle)
                        .text_color(move || theme().foreground)
                        .into_element()
                })),
        )
        .child(dynamic(move || {
            let Some(weight) = trigger_summary
                .get()
                .weight_label
                .filter(|label| !label.is_empty())
            else {
                return view().into_element();
            };
            view()
                .test_id(ids.weight)
                .flex_none()
                .h(px(18.0))
                .px(px(2.0))
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .bg(tokens::lime_soft())
                .child(
                    text(weight)
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .font_weight(FontWeight(650))
                        .number_of_lines(1)
                        .text_color(tokens::lime_text()),
                )
                .into_element()
        }))
        .child(icon(ChatIcon::ChevronUp, 13.0).text_color(move || theme().foreground.opacity(0.5)));

    let content = dynamic(move || {
        let locale = app.locale();
        let (
            profiles,
            profile_quotas,
            profile_groups,
            selected_profile,
            active_profile,
            active_is_selected,
            active_meta,
        ) = app.with_data(|data| {
            let enabled: Vec<_> = data
                .profiles
                .iter()
                .filter(|profile| profile.enabled)
                .cloned()
                .collect();
            let profiles = if enabled.is_empty() {
                data.profiles.clone()
            } else {
                enabled
            };
            let profile_quotas = profiles
                .iter()
                .map(|profile| {
                    data.profile_quotas
                        .get(&profile.id)
                        .and_then(|quota| profile_quota_view(app, quota))
                })
                .collect::<Vec<_>>();
            let now = logic::now_ms();
            let profile_groups = profiles
                .iter()
                .map(|profile| {
                    data.profile_quotas
                        .get(&profile.id)
                        .map(|quota| quota_display_groups(locale, &quota.pools, now))
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>();
            let selected_id = picker.profile_id.get();
            let selected_profile = profiles
                .iter()
                .find(|profile| profile.id == selected_id)
                .cloned();
            let pane_id = {
                let value = pane_profile.get();
                if value.is_empty() {
                    selected_id.clone()
                } else {
                    value
                }
            };
            let active_profile = profiles
                .iter()
                .find(|profile| profile.id == pane_id)
                .cloned()
                .or_else(|| selected_profile.clone());
            let active_is_selected = active_profile
                .as_ref()
                .is_some_and(|profile| profile.id == selected_id);
            let active_meta = active_profile.as_ref().and_then(|profile| {
                if active_is_selected {
                    picker.current_meta(data)
                } else {
                    profile.cached_meta.clone()
                }
            });
            (
                profiles,
                profile_quotas,
                profile_groups,
                selected_profile,
                active_profile,
                active_is_selected,
                active_meta,
            )
        });
        let Some(selected_profile) = selected_profile else {
            return view()
                .p_4()
                .child(subtle_text(move || app.t("picker.addFirst")))
                .into_element();
        };
        let Some(active_profile) = active_profile else {
            return view()
                .p_4()
                .child(subtle_text(move || app.t("picker.addFirst")))
                .into_element();
        };

        if weight_only() {
            let weights = logic::get_weight_choices(active_meta.as_ref());
            let current_id = picker
                .pending_weight
                .get()
                .filter(|pending| {
                    weights.as_ref().is_some_and(|choices| {
                        choices.options.iter().any(|option| &option.id == pending)
                    })
                })
                .or_else(|| weights.as_ref().and_then(|choices| choices.current.clone()));
            let fast_choices = logic::get_fast_mode_choices(active_meta.as_ref());
            let fast_on = fast_choices.as_ref().is_some_and(|choices| {
                if active_is_selected {
                    logic::fast_is_on(choices, picker.pending_fast.get())
                } else {
                    choices.current.as_deref() == Some(choices.on_value.as_str())
                }
            });
            let mut heading = view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    text(app.t_with("picker.effortFor", &[("name", &selected_profile.name)]))
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(10.5))
                        .font_weight(FontWeight(750))
                        .letter_spacing(px(0.53))
                        .text_color(tokens::text_faint()),
                );
            if fast_choices.is_some() {
                heading = heading.child(fast_control(
                    app,
                    picker,
                    active_profile.id.clone(),
                    fast_on,
                ));
            }
            let mut panel = view()
                .w(px(296.0))
                .p(px(12.0))
                .flex_col()
                .gap(px(10.0))
                .child(heading);
            match &weights {
                Some(weights) if !weights.options.is_empty() => {
                    panel = panel.child(effort_slider(
                        app,
                        picker,
                        active_profile.id.clone(),
                        weights,
                        current_id.as_deref(),
                        9.5,
                        272.0,
                    ));
                }
                _ => {
                    panel = panel.child(
                        view()
                            .p(px(9.0))
                            .px(px(10.0))
                            .rounded(px(10.0))
                            .bg(tokens::surface_2())
                            .child(
                                text(move || app.t("picker.noEffort"))
                                    .text_size(px(12.0))
                                    .text_color(tokens::text_muted()),
                            ),
                    );
                }
            }
            return view()
                .test_id("model-picker-panel")
                .rounded(px(16.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().popover.opacity(0.90))
                .backdrop_blur(px(18.0))
                .glass_effect(nsh_core::GlassEffect::Regular)
                .shadow_lg()
                .overflow_hidden()
                .child(panel)
                .into_element();
        }

        let model_choices = logic::get_model_choices(active_meta.as_ref());
        let weight_choices = logic::get_weight_choices(active_meta.as_ref());
        let effective_model = if active_is_selected {
            picker
                .pending_model
                .get()
                .filter(|pending| {
                    model_choices
                        .options
                        .iter()
                        .any(|option| &option.id == pending)
                })
                .or(model_choices.current.clone())
        } else {
            model_choices.current.clone()
        };
        let effective_weight = if active_is_selected {
            match &weight_choices {
                Some(choices) => picker
                    .pending_weight
                    .get()
                    .filter(|pending| choices.options.iter().any(|option| &option.id == pending))
                    .or(choices.current.clone()),
                None => None,
            }
        } else {
            weight_choices
                .as_ref()
                .and_then(|choices| choices.current.clone())
        };
        let fast_choices = logic::get_fast_mode_choices(active_meta.as_ref());
        let fast_on = fast_choices.as_ref().is_some_and(|choices| {
            if active_is_selected {
                logic::fast_is_on(choices, picker.pending_fast.get())
            } else {
                choices.current.as_deref() == Some(choices.on_value.as_str())
            }
        });

        let mut left = view()
            .w_full()
            .flex_col()
            .items_start()
            .gap(px(2.0))
            .p(px(11.0))
            .px(px(8.0))
            .child(
                text(move || app.t("picker.agents"))
                    .px(px(7.0))
                    .pb(px(6.0))
                    .pt(px(2.0))
                    .text_size(px(10.5))
                    .font_weight(FontWeight(750))
                    .letter_spacing(px(0.63))
                    .text_color(tokens::text_faint()),
            );
        for ((profile, quota_view), groups) in profiles
            .iter()
            .zip(profile_quotas.iter())
            .zip(profile_groups.iter())
        {
            let id = profile.id.clone();
            let is_applied = profile.id == selected_profile.id;
            let is_pane = profile.id == active_profile.id;
            let accent = tokens::normalize_accent(&profile.accent);
            let mut name_row = view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    text(profile.name.clone())
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(12.5))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(700))
                        .number_of_lines(1)
                        .text_color(move || theme().foreground),
                );
            if is_applied {
                name_row = name_row.child(
                    icon(ChatIcon::Check, 14.0)
                        .flex_none()
                        .text_color(tokens::moss_600()),
                );
            }
            let mut info = view()
                .flex_1()
                .min_w(px(0.0))
                .items_start()
                .text_left()
                .gap(px(2.0))
                .child(name_row);
            if is_pane && !groups.is_empty() {
                info = info.child(
                    view().test_id("model-picker-profile-quota").w_full().child(
                        view()
                            .test_id("model-picker-profile-quota-all")
                            .w_full()
                            .mt(px(2.0))
                            .child(quota_compact_groups_view(groups)),
                    ),
                );
            } else if let Some(view_quota) = quota_view {
                let tone = view_quota.tone;
                let text_color = move || match tone {
                    QuotaTone::Ok => tokens::text_muted()(),
                    QuotaTone::Warning => tokens::warning_strong()(),
                    QuotaTone::Exceeded => tokens::danger_strong()(),
                };
                let bar_color = move || match tone {
                    QuotaTone::Ok => tokens::moss_500()(),
                    QuotaTone::Warning => tokens::warning()(),
                    QuotaTone::Exceeded => tokens::danger()(),
                };
                let fraction = view_quota.fraction;
                info = info.child(
                    view()
                        .test_id("model-picker-profile-quota")
                        .w_full()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            text(view_quota.label.clone())
                                .text_size(px(9.5))
                                .line_height(px(12.0))
                                .font_weight(FontWeight(500))
                                .number_of_lines(1)
                                .text_color(text_color),
                        )
                        .child(
                            view()
                                .w_full()
                                .h(px(3.0))
                                .rounded_full()
                                .bg(move || theme().border)
                                .overflow_hidden()
                                .child(
                                    view()
                                        .h_full()
                                        .w(relative(fraction))
                                        .rounded_full()
                                        .bg(bar_color),
                                ),
                        ),
                );
            }
            left = left.child(
                nsh_base::button()
                    .cursor_pointer()
                    .test_id("model-picker-profile")
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .p(px(7.0))
                    .text_left()
                    .rounded(px(11.0))
                    .bg(move || {
                        if is_applied {
                            theme().card
                        } else if is_pane {
                            tokens::surface_2()()
                        } else {
                            AdaptiveColor::TRANSPARENT
                        }
                    })
                    .hover(|s| s.bg(tokens::card()))
                    .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                    .on_press({
                        let id = id.clone();
                        move || {
                            pane_profile.set(id.clone());
                            model_query.set(String::new());
                            picker.prepare_profile_catalog(&id);
                        }
                    })
                    .child(
                        view()
                            .size(px(28.0))
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.0))
                            .bg(tokens::accent_bg(accent))
                            .text_color(tokens::accent_fg(accent))
                            .child(icon(ChatIcon::Sparkles, 14.0)),
                    )
                    .child(info),
            );
        }

        // Reasoning effort stays pinned at the top while only the model
        // list scrolls.
        let effort_title = weight_choices
            .as_ref()
            .map(|choices| {
                let name = logic::translate_known_weight(app.locale(), &choices.name);
                if name.trim().is_empty() {
                    app.t("picker.effort")
                } else {
                    name
                }
            })
            .unwrap_or_else(|| app.t("picker.effort"));
        let mut effort_row = view()
            .w_full()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                text(effort_title)
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .font_weight(FontWeight(750))
                    .letter_spacing(px(0.53))
                    .text_color(tokens::text_faint()),
            );
        if fast_choices.is_some() {
            effort_row = effort_row.child(fast_control(
                app,
                picker,
                active_profile.id.clone(),
                fast_on,
            ));
        }
        let mut effort_section = view()
            .w_full()
            .flex_col()
            .items_start()
            .gap(px(8.0))
            .child(effort_row);
        match &weight_choices {
            Some(choices) if !choices.options.is_empty() => {
                effort_section = effort_section.child(effort_slider(
                    app,
                    picker,
                    active_profile.id.clone(),
                    choices,
                    effective_weight.as_deref(),
                    9.5,
                    330.0,
                ));
            }
            _ => {
                effort_section = effort_section.child(
                    view()
                        .p(px(9.0))
                        .px(px(10.0))
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(tokens::line_soft())
                        .bg(tokens::surface_2())
                        .child(
                            text(move || app.t("picker.noEffort"))
                                .text_size(px(12.0))
                                .line_height(px(17.0))
                                .text_color(tokens::text_muted()),
                        ),
                );
            }
        }

        let right_top = view()
            .flex_none()
            .w_full()
            .flex_col()
            .items_start()
            .gap(px(10.0))
            .p(px(12.0))
            .px(px(13.0))
            .border_b_1()
            .border_color(tokens::line_soft())
            .child(effort_section);

        // Models section: search header is stable, only the compact list
        // below re-renders while typing.
        let mut models_section = view().w_full().flex_col().items_start().gap(px(6.0));
        let has_models = !model_choices.options.is_empty();
        if has_models {
            let search = nsh_base::input()
                .test_id("model-picker-search")
                .value(move || model_query.get())
                .on_change(move |text: &str| model_query.set(text.to_string()))
                .placeholder(move || app.t("picker.searchModels"))
                .placeholder_color(move || color(tokens::text_faint()()))
                .caret_color(move || color(tokens::moss_500()()))
                .w(px(132.0))
                .h(px(26.0))
                .px(px(8.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(tokens::line_soft())
                .bg(tokens::surface_2())
                .text_size(px(11.0))
                .text_color(move || theme().foreground)
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring));
            models_section = models_section.child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        text(move || app.t("picker.model"))
                            .text_size(px(10.5))
                            .line_height(px(14.0))
                            .font_weight(FontWeight(750))
                            .letter_spacing(px(0.53))
                            .text_color(tokens::text_faint()),
                    )
                    .child(search),
            );
            let choices = model_choices.options.clone();
            let selected_model = effective_model.clone();
            let profile_id = active_profile.id.clone();
            let profile_name = active_profile.name.clone();
            models_section = models_section.child(dynamic(move || {
                let query = model_query.get().trim().to_lowercase();
                let filtered = choices
                    .iter()
                    .filter(|choice| {
                        query.is_empty()
                            || choice.name.to_lowercase().contains(&query)
                            || choice.id.to_lowercase().contains(&query)
                            || choice
                                .description
                                .as_deref()
                                .is_some_and(|desc| desc.to_lowercase().contains(&query))
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                if filtered.is_empty() {
                    return view()
                        .w_full()
                        .px(px(6.0))
                        .py(px(16.0))
                        .child(
                            text(move || app.t("picker.noModelMatch"))
                                .text_size(px(12.0))
                                .line_height(px(17.0))
                                .text_color(tokens::text_muted()),
                        )
                        .into_element();
                }
                let mut list = view().w_full().flex_col().gap(px(1.0));
                for choice in filtered {
                    let active = selected_model.as_deref() == Some(choice.id.as_str());
                    let name = logic::shorten_model_label(&profile_name, &choice.name);
                    let desc = choice.description.clone().unwrap_or_default();
                    let has_desc = !desc.trim().is_empty();
                    let id = profile_id.clone();
                    let choice_id = choice.id.clone();
                    let mut copy = view()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .items_start()
                        .gap(px(1.0))
                        .child(
                            text(name)
                                .text_size(px(12.5))
                                .line_height(px(17.0))
                                .font_weight(if active {
                                    FontWeight(600)
                                } else {
                                    FontWeight(500)
                                })
                                .number_of_lines(1)
                                .text_color(move || {
                                    if active {
                                        tokens::moss_700()()
                                    } else {
                                        theme().foreground
                                    }
                                }),
                        );
                    if has_desc {
                        copy = copy.child(
                            text(desc)
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .number_of_lines(1)
                                .text_color(tokens::text_muted()),
                        );
                    }
                    list = list.child(
                        nsh_base::button()
                            .cursor_pointer()
                            .test_id("model-picker-option")
                            .on_press(move || picker.select_model(&id, Some(choice_id.clone())))
                            .w_full()
                            .min_w(px(0.0))
                            .min_h(px(32.0))
                            .px(px(8.0))
                            .py(px(5.0))
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .rounded(px(8.0))
                            .bg(move || {
                                if active {
                                    tokens::lime_soft()()
                                } else {
                                    AdaptiveColor::TRANSPARENT
                                }
                            })
                            .hover(move |s| if active { s } else { s.bg(tokens::surface_2()) })
                            .focus_visible(|s| {
                                s.outline(px(2.0)).outline_color(move || theme().ring)
                            })
                            .child(copy)
                            .child(when(active, move || {
                                icon(ChatIcon::Check, 13.0)
                                    .text_color(tokens::moss_600())
                                    .into_element()
                            })),
                    );
                }
                list.into_element()
            }));
        } else {
            let use_name = app.t_with("picker.use", &[("name", &active_profile.name)]);
            let id = active_profile.id.clone();
            models_section = models_section.child(
                view()
                    .w_full()
                    .flex_col()
                    .items_start()
                    .gap(px(6.0))
                    .child(
                        text(move || app.t("picker.model"))
                            .text_size(px(10.5))
                            .line_height(px(14.0))
                            .font_weight(FontWeight(750))
                            .letter_spacing(px(0.53))
                            .text_color(tokens::text_faint()),
                    )
                    .child(
                        nsh_base::button()
                            .cursor_pointer()
                            .test_id("model-picker-option")
                            .on_press(move || picker.select_model(&id, None))
                            .w_full()
                            .min_h(px(34.0))
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .bg(tokens::surface_2())
                            .hover(|s| s.bg(tokens::card()))
                            .child(
                                view()
                                    .flex_col()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .items_start()
                                    .text_left()
                                    .gap(px(1.0))
                                    .child(
                                        text(use_name)
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight(550))
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        text(move || app.t("picker.fallback"))
                                            .text_size(px(10.5))
                                            .line_height(px(14.0))
                                            .text_color(tokens::text_muted()),
                                    ),
                            ),
                    ),
            );
        }

        let models_scroll = scroll()
            .wheel_line_height(px(36.0))
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .child(
                view()
                    .w_full()
                    .px(px(11.0))
                    .py(px(9.0))
                    .child(models_section),
            );

        view()
            .test_id("model-picker-panel")
            .flex_row()
            .w(px(560.0))
            .h(px(430.0))
            .rounded(px(16.0))
            .border_1()
            .border_color(move || theme().border)
            .bg(move || theme().popover)
            .shadow_lg()
            .overflow_hidden()
            .child(
                scroll()
                    .wheel_line_height(px(36.0))
                    .w(px(204.0))
                    .flex_none()
                    .h_full()
                    .bg(tokens::surface_2())
                    .border_r_1()
                    .border_color(tokens::line_soft())
                    .child(left),
            )
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex_col()
                    .child(right_top)
                    .child(models_scroll),
            )
            .into_element()
    });

    let picker2 = picker;
    let pane_for_open = pane_profile;
    let query_for_open = model_query;
    let selector = nsh_base::popover()
        .open(move || picker.open.get())
        .on_open_change(move |event: &nsh_base::PopoverEvent| {
            if let nsh_base::PopoverEvent::OpenChange(open, _) = event {
                if *open {
                    pane_for_open.set(picker2.profile_id.get());
                    query_for_open.set(String::new());
                }
                picker2.set_open(*open);
            }
        })
        .placement(Placement::Top)
        .align(Align::End)
        .offset(px(8.0))
        .trigger(trigger)
        .child(content)
        .flex_none()
        .into_element();
    if let Some(layer) = quota_layer {
        view()
            .relative()
            .flex_none()
            .child(selector)
            .child(layer)
            .into_element()
    } else {
        selector
    }
}

/* ------------------------------- tool steps -------------------------------- */

pub(crate) fn tool_kind_icon(kind: Option<&str>) -> ChatIcon {
    match kind.unwrap_or_default() {
        "read" => ChatIcon::FileText,
        "edit" => ChatIcon::Pencil,
        "delete" => ChatIcon::Trash,
        "move" => ChatIcon::File,
        "search" => ChatIcon::Search,
        "execute" => ChatIcon::Terminal,
        "think" => ChatIcon::Sparkles,
        "fetch" => ChatIcon::Globe,
        _ => ChatIcon::Wrench,
    }
}

pub(crate) fn tool_kind_label(app: crate::state::AppStore, kind: Option<&str>) -> String {
    let key = match kind.unwrap_or_default() {
        "read" => "tool.read",
        "edit" => "tool.edit",
        "delete" => "tool.delete",
        "move" => "tool.move",
        "search" => "tool.search",
        "execute" => "tool.run",
        "think" => "tool.think",
        "fetch" => "tool.fetch",
        _ => "tool.other",
    };
    app.t(key)
}

/// Old-style step row used inside the activity panel. Each step collapses to
/// its title, status glyph, location chips and a short output preview.
pub(crate) fn tool_step_row(
    app: crate::state::AppStore,
    controller: ChatController,
    step: ToolStep,
    base_path: Option<String>,
) -> AnyElement {
    let _ = &controller;
    let status = step.status.clone();
    let failed = status == "failed";
    let running = status == "in_progress";
    let pending = status == "pending";
    let unreported = status == "unreported";
    let title = if step.title.trim().is_empty() {
        tool_kind_label(app, step.kind.as_deref())
    } else {
        step.title.clone()
    };
    let locations = logic::location_paths(step.locations.as_ref());
    let input_preview = logic::summarize_value(step.raw_input.as_ref(), 160);
    let output_preview =
        logic::summarize_value(step.raw_output.as_ref().or(step.content.as_ref()), 160);

    let mut detail = view().flex_1().min_w(px(0.0)).gap(px(2.0)).child(
        view()
            .flex_row()
            .items_start()
            .justify_between()
            .gap(px(8.0))
            .child(
                text(title)
                    .text_size(px(12.5))
                    .line_height(px(19.0))
                    .font_weight(FontWeight(650))
                    .text_color(tokens::text_2()),
            )
            .child(
                view()
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .text_color(move || {
                        if failed {
                            tokens::danger()()
                        } else if running {
                            tokens::moss_600()()
                        } else if pending || unreported {
                            tokens::text_faint()()
                        } else {
                            tokens::success()()
                        }
                    })
                    .child(if unreported {
                        text("?").text_size(px(12.0)).into_element()
                    } else if failed {
                        text("✕").text_size(px(12.0)).into_element()
                    } else if running {
                        text("…").text_size(px(12.0)).into_element()
                    } else if pending {
                        text("○").text_size(px(12.0)).into_element()
                    } else {
                        icon(ChatIcon::Check, 13.0).into_element()
                    }),
            ),
    );
    if !locations.is_empty() {
        let mut chips = view().flex_row().flex_wrap().gap(px(4.0)).mt(px(3.0));
        for path in locations.into_iter().take(2) {
            let resolved = links::resolve_local_path(&path, base_path.as_deref());
            let shown = shorten_path(&path);
            let open = resolved.clone();
            chips = chips.child(
                view()
                    .flex_row()
                    .items_center()
                    .max_w(px(230.0))
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded(px(5.0))
                    .bg(move || theme().foreground.opacity(0.05))
                    .cursor_pointer()
                    .hover(|s| s.bg(tokens::lime_soft()))
                    .on_press(move || controller.open_link(&format!("file://{open}")))
                    .child(
                        text(shown)
                            .text_size(px(10.5))
                            .line_height(px(14.0))
                            .font_family(tokens::font_mono())
                            .number_of_lines(1)
                            .text_color(tokens::text_muted()),
                    ),
            );
        }
        detail = detail.child(chips);
    }
    if !output_preview.is_empty() {
        detail = detail.child(
            text(output_preview)
                .mt(px(4.0))
                .text_size(px(11.5))
                .line_height(px(17.0))
                .number_of_lines(2)
                .text_color(tokens::text_faint()),
        );
    } else if step.kind.as_deref() == Some("execute") && !input_preview.is_empty() {
        detail = detail.child(
            text(format!("$ {input_preview}"))
                .mt(px(4.0))
                .text_size(px(11.0))
                .line_height(px(16.0))
                .font_family(tokens::font_mono())
                .number_of_lines(2)
                .text_color(tokens::text_faint()),
        );
    }

    view()
        .flex_row()
        .items_start()
        .gap(px(9.0))
        .py(px(6.0))
        .child(
            view()
                .size(px(27.0))
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(9.0))
                .border_1()
                .border_color(move || {
                    if failed {
                        tokens::danger_line()()
                    } else if running {
                        tokens::success_line()()
                    } else {
                        tokens::line_soft()()
                    }
                })
                .bg(move || {
                    if failed {
                        tokens::danger_bg()()
                    } else if running {
                        tokens::success_bg()()
                    } else {
                        theme().card
                    }
                })
                .text_color(move || {
                    if failed {
                        tokens::danger()()
                    } else if running {
                        tokens::moss_600()()
                    } else {
                        tokens::text_muted()()
                    }
                })
                .child(icon(tool_kind_icon(step.kind.as_deref()), 14.0)),
        )
        .child(detail)
        .into_element()
}
