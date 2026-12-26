//! The task card: a fixed-height, responsive-grid cell with a passive status
//! header, tag row, live/result/error surface and a compact segmented action
//! group.
//!
//! Ported from the legacy `TaskCard.tsx` contract (see
//! `code/bot/docs/ARCHITECTURE.md` §5.2).

use std::rc::Rc;

use nookmoor_core::models::{PermissionRequestInfo, Task, TaskTag, TaskTagType};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::domain::format::{
    format_duration, format_full_datetime, format_relative_time, strip_markdown, truncate,
};
use crate::domain::task_acp::{task_active_step_title, task_progress, TaskProgress};
use crate::domain::task_logic::{card_actions, CardMenuAction, PrimaryAction};
use crate::domain::task_tags::normalize_task_tags;
use crate::state::stream::StreamDraft;
use crate::state::AppStore;
use crate::ui::theme as tokens;

use super::logic::{est_tag_width, fit_tag_count, overflow_width, CARD_TAG_AREA_WIDTH};
use super::tags::{add_tag_button, interactive_tag, tag_chip};
use super::ui::{activity_bars, icon, status_glyph, status_icon, TaskIcon};

#[derive(Clone)]
pub(crate) struct CardHandlers {
    pub open: Rc<dyn Fn()>,
    pub stop: Rc<dyn Fn()>,
    pub complete: Rc<dyn Fn()>,
    pub retry: Rc<dyn Fn()>,
    pub append: Rc<dyn Fn()>,
    pub delete: Rc<dyn Fn()>,
    pub edit_tags: Rc<dyn Fn()>,
    pub add_tag: Rc<dyn Fn()>,
    pub view_all_tags: Rc<dyn Fn()>,
    /// Reports the (tag index, picked star); the board turns a re-pick
    /// into `0`.
    pub pick_rating: Rc<dyn Fn(usize, u8)>,
    pub toggle_boolean: Rc<dyn Fn(usize)>,
    pub answer_permission: Rc<dyn Fn(String, Option<String>)>,
}

/// The small live projection a board card actually renders. Text deltas change
/// the stream draft continuously, but this projection stays equal unless a
/// shown status, count, focus title or cancellation flag changes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CardLiveState {
    pub status: String,
    pub cancelling: bool,
    pub draft_started_at: Option<u64>,
    pub steps_count: usize,
    pub active_step_title: Option<String>,
    pub progress: TaskProgress,
}

impl CardLiveState {
    pub fn from_task(task: &Task, status: &str, draft: Option<&StreamDraft>) -> Self {
        Self {
            status: status.to_string(),
            cancelling: draft.is_some_and(|draft| draft.cancelling),
            draft_started_at: draft.map(|draft| draft.started_at),
            steps_count: draft
                .map(|draft| draft.steps.len())
                .unwrap_or(task.steps.len()),
            active_step_title: task_active_step_title(task, draft),
            progress: task_progress(task, status, draft),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CardData {
    pub task: Task,
    /// Override-aware, normalized tags (what the row shows while a save is
    /// in flight).
    pub tags: Vec<TaskTag>,
    pub model_name: String,
    pub status: String,
    pub cancelling: bool,
    pub draft_started_at: Option<u64>,
    pub steps_count: usize,
    pub active_step_title: Option<String>,
    pub progress: TaskProgress,
    /// The width the card is laid out at (window dependent).
    pub card_width: f32,
}

pub(crate) fn task_card(
    app: AppStore,
    handlers: CardHandlers,
    data: CardData,
    now_ms: Signal<u64>,
) -> impl IntoElement {
    let task = data.task;
    let task_id = task.id.clone();
    let status = data.status;
    let progress = data.progress;
    let tags = normalize_task_tags(&data.tags);
    let uncertain = progress.uncertain;
    let cancelling = data.cancelling;
    let actions = card_actions(&status, uncertain, cancelling);
    let active = crate::domain::task_logic::is_active_task_status(&status);
    let title = if task.title.trim().is_empty() {
        app.t("task.untitled")
    } else {
        task.title.clone()
    };

    let border_color: AdaptiveColor = match status.as_str() {
        "waiting_approval" => tokens::warning_line()(),
        "error" => tokens::danger_line()(),
        "running" => tokens::lime_line()(),
        _ => theme().border,
    };
    let special_border = matches!(status.as_str(), "waiting_approval" | "error" | "running");

    /* --------------------------------- header -------------------------------- */
    let header_menu = task_header_menu(app, &handlers);

    let header = view()
        .flex_none()
        .h(px(38.0))
        .pl(px(12.0))
        .pr(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(status_icon(&status, uncertain))
        .child(
            view().flex_1().min_w(px(0.0)).child(
                text(title.clone())
                    .text_size(px(15.0))
                    .line_height(px(21.0))
                    .font_weight(FontWeight(750))
                    .letter_spacing(px(-0.27))
                    .number_of_lines(1)
                    .text_color(tokens::heading()),
            ),
        )
        .child(header_menu);

    /* --------------------------------- tags row ------------------------------ */
    let value_texts: Vec<String> = tags
        .iter()
        .map(|tag| super::tags::tag_value_text(app, tag))
        .collect();
    let tag_widths: Vec<f32> = tags
        .iter()
        .zip(value_texts.iter())
        .map(|(tag, value)| est_tag_width(tag, value))
        .collect();
    let available = (data.card_width - 30.0).max(120.0);
    let visible_count = fit_tag_count(
        &tag_widths,
        available.min(CARD_TAG_AREA_WIDTH),
        overflow_width,
    );
    let hidden_count = tags.len().saturating_sub(visible_count);

    let mut tags_row = view()
        .test_id("task-card-tags")
        .w_full()
        .max_h(px(48.0))
        .flex_shrink_0()
        .flex_row()
        .items_start()
        .gap(px(4.0))
        .flex_wrap()
        .overflow_hidden();
    for (index, tag) in tags.iter().enumerate().take(visible_count) {
        let tag = tag.clone();
        let value = value_texts[index].clone();
        let handlers = handlers_clone(&handlers);
        let interactive = matches!(tag.kind, TaskTagType::Rating | TaskTagType::Boolean);
        tags_row = tags_row.child(
            nsh_base::button()
                .cursor_pointer()
                .accessibility_label(format!("{}: {}", tag.label, value))
                .on_press({
                    let handlers = handlers.clone();
                    move || (handlers.view_all_tags)()
                })
                .flex_none()
                .h(px(22.0))
                .rounded(px(7.0))
                .focus_visible(|s| {
                    s.outline(px(2.0))
                        .outline_color(move || tokens::moss_500()())
                })
                .child(if interactive {
                    let pick = handlers.pick_rating.clone();
                    let toggle = handlers.toggle_boolean.clone();
                    let tag_index = index;
                    interactive_tag(
                        app,
                        &tag,
                        Rc::new(move |star| pick(tag_index, star)),
                        Rc::new(move || toggle(tag_index)),
                    )
                    .into_element()
                } else {
                    tag_chip(app, &tag).into_element()
                }),
        );
    }
    if hidden_count > 0 {
        let handlers = handlers_clone(&handlers);
        tags_row = tags_row.child(
            nsh_base::button()
                .cursor_pointer()
                .test_id("task-card-tags-more")
                .accessibility_label(move || {
                    Some(SharedString::from(app.t_with(
                        "task.showAllTags",
                        &[("count", &hidden_count.to_string())],
                    )))
                })
                .on_press(move || (handlers.view_all_tags)())
                .flex_none()
                .h(px(22.0))
                .px(px(7.0))
                .flex_row()
                .items_center()
                .rounded(px(7.0))
                .border_1()
                .border_dashed()
                .border_color(tokens::line_strong())
                .bg(move || theme().card)
                .text_size(px(10.5))
                .font_weight(FontWeight(750))
                .text_color(tokens::text_muted())
                .hover(|s| {
                    s.border_color(tokens::moss_500())
                        .bg(tokens::panel_hover())
                        .text_color(tokens::heading())
                })
                .focus_visible(|s| {
                    s.outline(px(2.0))
                        .outline_color(move || tokens::moss_500()())
                })
                .child(format!("+{hidden_count}")),
        );
    }
    {
        let handlers = handlers_clone(&handlers);
        tags_row = tags_row.child(add_tag_button(app, move || (handlers.add_tag)()));
    }

    /* ---------------------------------- body --------------------------------- */
    let mut body = view()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .flex_col()
        .px(px(15.0))
        .pt(px(5.0))
        .pb(px(10.0))
        .gap(px(6.0))
        .overflow_hidden()
        .child(tags_row);

    let show_result = status == "done" || status == "review";
    let prompt_joined = task.prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    let show_prompt = prompt_joined != task.title.trim();
    if uncertain {
        let progress_text = if progress.total > 0 {
            app.t_with(
                "task.progress",
                &[
                    ("done", &progress.completed.to_string()),
                    ("total", &progress.total.to_string()),
                ],
            )
        } else {
            String::new()
        };
        let mut parts = vec![app.t("task.uncertain")];
        if !progress_text.is_empty() {
            parts.push(progress_text);
        }
        if let Some(focus) = &progress.focus {
            parts.push(focus.clone());
        } else if progress.unreported {
            parts.push(app.t("task.unreported"));
        }
        body = body.child(
            text(parts.join(" · "))
                .test_id("task-card-progress")
                .flex_none()
                .text_size(px(12.0))
                .line_height(px(18.0))
                .font_weight(FontWeight(650))
                .number_of_lines(1)
                .text_color(super::ui::warning_strong()),
        );
    } else if show_prompt {
        body = body.child(
            text(prompt_joined)
                .flex_none()
                .text_size(px(12.8))
                .line_height(px(18.0))
                .number_of_lines(1)
                .text_color(tokens::text_2()),
        );
    }

    if status == "waiting_approval" {
        if let Some(permission) = task.pending_permission.clone() {
            body = body.child(permission_box(app, &permission, &handlers));
        }
    }

    if status == "running" || status == "queued" {
        let phase_text = progress
            .phase
            .as_ref()
            .map(|phase| app.t(&format!("task.phase.{phase}")));
        let current_step = phase_text
            .or_else(|| progress.focus.clone())
            .or_else(|| data.active_step_title.clone());
        let steps_count = data.steps_count;
        let live_text = if status == "queued" {
            app.t("task.preparing")
        } else if let Some(step) = current_step {
            truncate(&step, 44)
        } else if steps_count > 0 {
            app.t("task.collecting")
        } else {
            app.t("task.analyzing")
        };
        let mut live_head = view()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .min_w(px(0.0))
            .child(activity_bars());
        if progress.total > 0 {
            live_head = live_head.child(
                text(format!("{}/{}", progress.completed, progress.total))
                    .flex_none()
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .font_weight(FontWeight(700))
                    .text_color(tokens::lime_text()),
            );
        }
        live_head = live_head.child(
            view().flex_1().min_w(px(0.0)).overflow_hidden().child(
                text(live_text)
                    .text_size(px(12.5))
                    .line_height(px(18.0))
                    .font_weight(FontWeight(650))
                    .number_of_lines(1)
                    .text_color(tokens::lime_text()),
            ),
        );
        let live = view()
            .test_id("task-live")
            .flex_none()
            .px(px(11.0))
            .py(px(8.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(tokens::lime_line())
            .bg(tokens::lime_soft())
            .bg_linear_to_b()
            .gradient_from(tokens::lime_100())
            .gradient_to(tokens::lime_soft())
            .text_color(tokens::lime_text())
            .child(live_head);
        body = body.child(live);
    }

    if show_result {
        if task.result.trim().is_empty() {
            body = body.child(
                view()
                    .flex_none()
                    .px(px(12.0))
                    .py(px(12.0))
                    .rounded(px(12.0))
                    .bg(tokens::surface_2())
                    .child(
                        text(move || app.t("task.noText"))
                            .text_size(px(12.5))
                            .line_height(px(18.0))
                            .text_color(tokens::text_faint()),
                    ),
            );
        } else {
            let preview = strip_markdown(&task.result, "…");
            let lines = if !tags.is_empty() {
                2
            } else if status == "review" {
                3
            } else {
                5
            };
            body = body.child(
                view().flex_1().min_h(px(0.0)).overflow_hidden().child(
                    text(preview)
                        .text_size(px(13.0))
                        .line_height(px(20.0))
                        .number_of_lines(lines)
                        .text_color(move || theme().foreground),
                ),
            );
        }
    }

    if status == "error" {
        let message = task
            .error
            .as_deref()
            .map(|error| crate::state::i18n::error_message(app.locale(), error))
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| app.t("task.unfinished"));
        body = body.child(
            view()
                .test_id("task-error")
                .flex_none()
                .px(px(11.0))
                .py(px(10.0))
                .flex_row()
                .items_start()
                .gap(px(8.0))
                .rounded(px(12.0))
                .border_1()
                .border_color(tokens::danger_line())
                .bg(tokens::danger_bg())
                .text_color(super::ui::danger_strong())
                .child(
                    view()
                        .flex_none()
                        .pt(px(2.0))
                        .child(icon(TaskIcon::Alert, 16.0)),
                )
                .child(
                    view().min_w(px(0.0)).flex_1().overflow_hidden().child(
                        text(message)
                            .text_size(px(12.5))
                            .line_height(px(19.0))
                            .number_of_lines(2),
                    ),
                ),
        );
    }

    if status == "cancelled" {
        body = body.child(
            view()
                .flex_none()
                .px(px(11.0))
                .py(px(10.0))
                .flex_row()
                .items_start()
                .gap(px(8.0))
                .rounded(px(12.0))
                .border_1()
                .border_color(tokens::line_soft())
                .bg(tokens::surface_2())
                .text_color(tokens::text_muted())
                .child(
                    view()
                        .flex_none()
                        .pt(px(2.0))
                        .child(icon(TaskIcon::CircleStop, 15.0)),
                )
                .child(
                    text(move || app.t("task.stopped"))
                        .text_size(px(12.5))
                        .line_height(px(19.0)),
                ),
        );
    }

    /* --------------------------------- footer -------------------------------- */
    let started_at = data
        .draft_started_at
        .or_else(|| task.started_at.as_deref().and_then(parse_iso_ms));
    let duration_ms = task.duration_ms;
    let created_at = task.created_at.clone();

    let meta = view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            view()
                .max_w(px(118.0))
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .child(icon(TaskIcon::Sparkle, 13.0).text_color(tokens::moss_600()))
                .child(
                    view().min_w(px(0.0)).child(
                        text(data.model_name.clone())
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .font_weight(FontWeight(550))
                            .number_of_lines(1)
                            .text_color(tokens::text_muted()),
                    ),
                ),
        )
        .child(when(true, move || {
            let duration_text = if active {
                format_duration(started_at.map(|started| now_ms.get().saturating_sub(started)))
            } else {
                format_duration(duration_ms)
            };
            when(!duration_text.is_empty(), move || {
                view()
                    .test_id("task-duration")
                    .flex_shrink_0()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .text_color(tokens::text_muted())
                    .child(icon(TaskIcon::Clock, 12.0))
                    .child(
                        text(duration_text.clone())
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .font_weight(FontWeight(550)),
                    )
            })
        }))
        .child(
            view()
                .flex_shrink_0()
                .tooltip(text(format_full_datetime(app.locale(), &created_at)))
                .child(
                    text(format_relative_time(app.locale(), &created_at))
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .font_weight(FontWeight(550))
                        .text_color(tokens::text_muted()),
                ),
        );

    let action_group = action_group(app, &status, &actions, &handlers);

    let footer = view()
        .flex_none()
        .h(px(38.0))
        .pl(px(15.0))
        .pr(px(9.0))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .border_t_1()
        .border_color(tokens::line_soft())
        .bg(move || theme().card)
        .child(meta)
        .child(action_group);

    /* ---------------------------------- root --------------------------------- */
    let open = handlers.open.clone();
    view()
        .key(format!("task-card-{task_id}"))
        .test_id("task-card")
        .flex_col()
        .h(px(214.0))
        .min_w(px(0.0))
        .w_full()
        .rounded(px(18.0))
        .border_1()
        .border_color(border_color)
        .bg(move || theme().popover)
        .shadow_sm()
        .overflow_hidden()
        .cursor_pointer()
        .on_press(move || open())
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || tokens::moss_500()())
        })
        .hover(move |s| {
            if special_border {
                s.shadow_md()
            } else {
                s.border_color(tokens::line_strong()).shadow_md()
            }
        })
        .child(header)
        .child(body)
        .child(footer)
}

fn task_header_menu(app: AppStore, handlers: &CardHandlers) -> impl IntoElement {
    let open = signal(false);
    let handlers = handlers_clone(handlers);
    let trigger = nsh_base::button()
        .cursor_pointer()
        .test_id("task-menu")
        .accessibility_label(app.t("task.actions"))
        .flex_none()
        .size(px(28.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .text_color(tokens::text_muted())
        .hover(|s| s.bg(tokens::hover_bg()).text_color(tokens::heading()))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || tokens::moss_500()())
        })
        .child(icon(TaskIcon::Ellipsis, 16.0));
    let open_for_item = open;
    let content = crate::ui::controls::dropdown_panel()
        .test_id("task-menu-panel")
        .w(px(208.0))
        .child(crate::ui::controls::dropdown_item_with_icon(
            Some(
                icon(TaskIcon::ChevronRight, 14.0)
                    .text_color(tokens::text_muted())
                    .into_element(),
            ),
            move || app.t("common.viewDetails"),
            false,
            || false,
            {
                let act = handlers.open.clone();
                move || {
                    open_for_item.set(false);
                    (act)();
                }
            },
        ))
        .child(crate::ui::controls::dropdown_item_with_icon(
            Some(
                icon(TaskIcon::Tag, 14.0)
                    .text_color(tokens::text_muted())
                    .into_element(),
            ),
            move || app.t("task.editTags"),
            false,
            || false,
            {
                let act = handlers.edit_tags.clone();
                move || {
                    open_for_item.set(false);
                    (act)();
                }
            },
        ))
        .child(crate::ui::controls::dropdown_separator())
        .child(crate::ui::controls::dropdown_item_with_icon(
            Some(
                icon(TaskIcon::Trash, 14.0)
                    .text_color(tokens::danger_strong())
                    .into_element(),
            ),
            move || app.t("task.delete"),
            true,
            || false,
            {
                let act = handlers.delete.clone();
                move || {
                    open_for_item.set(false);
                    (act)();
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

fn task_actions_menu(
    app: AppStore,
    actions: &crate::domain::task_logic::CardActions,
    handlers: &CardHandlers,
) -> impl IntoElement {
    let open = signal(false);
    let handlers = handlers_clone(handlers);
    let trigger = nsh_base::button()
        .cursor_pointer()
        .test_id("task-action-menu")
        .accessibility_label(app.t("task.moreActions"))
        .flex_none()
        .w(px(25.0))
        .h_full()
        .flex_row()
        .items_center()
        .justify_center()
        .border_l_1()
        .border_color(tokens::line_soft())
        .text_color(tokens::text_muted())
        .hover(|s| s.bg(tokens::surface_2()).text_color(tokens::heading()))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(-2.0))
                .outline_color(move || tokens::moss_500()())
        })
        .child(icon(TaskIcon::ChevronDown, 13.0));
    let open_for_item = open;
    let mut panel = crate::ui::controls::dropdown_panel()
        .test_id("task-actions-menu-panel")
        .w(px(208.0));
    for action in &actions.menu {
        let (id, glyph) = match action {
            CardMenuAction::AppendMessage => ("append", TaskIcon::Plus),
            CardMenuAction::StopEarly => ("stop", TaskIcon::CircleStop),
            CardMenuAction::Retry => ("retry", TaskIcon::Refresh),
            CardMenuAction::Complete => ("complete", TaskIcon::SquareCheck),
        };
        let danger = matches!(action, CardMenuAction::StopEarly);
        let label_key = match action {
            CardMenuAction::AppendMessage => "task.appendMessage",
            CardMenuAction::StopEarly => "task.stopEarly",
            CardMenuAction::Retry => "task.retry",
            CardMenuAction::Complete => "task.complete",
        };
        let act = match action {
            CardMenuAction::AppendMessage => handlers.append.clone(),
            CardMenuAction::StopEarly => handlers.stop.clone(),
            CardMenuAction::Retry => handlers.retry.clone(),
            CardMenuAction::Complete => handlers.complete.clone(),
        };
        let _ = id;
        panel = panel.child(crate::ui::controls::dropdown_item_with_icon(
            Some(
                icon(glyph, 14.0)
                    .text_color(move || {
                        if danger {
                            tokens::danger_strong()()
                        } else {
                            tokens::text_muted()()
                        }
                    })
                    .into_element(),
            ),
            move || app.t(label_key),
            danger,
            || false,
            move || {
                open_for_item.set(false);
                (act)();
            },
        ));
    }
    nsh_base::popover()
        .open(move || open.get())
        .on_open_change(move |event: &nsh_base::PopoverEvent| {
            if let nsh_base::PopoverEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .placement(Placement::Top)
        .align(Align::End)
        .offset(px(6.0))
        .margin(px(12.0))
        .trigger(trigger)
        .child(panel)
        .into_element()
}

fn handlers_clone(handlers: &CardHandlers) -> CardHandlers {
    CardHandlers {
        open: handlers.open.clone(),
        stop: handlers.stop.clone(),
        complete: handlers.complete.clone(),
        retry: handlers.retry.clone(),
        append: handlers.append.clone(),
        delete: handlers.delete.clone(),
        edit_tags: handlers.edit_tags.clone(),
        add_tag: handlers.add_tag.clone(),
        view_all_tags: handlers.view_all_tags.clone(),
        pick_rating: handlers.pick_rating.clone(),
        toggle_boolean: handlers.toggle_boolean.clone(),
        answer_permission: handlers.answer_permission.clone(),
    }
}

fn parse_iso_ms(value: &str) -> Option<u64> {
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .and_then(|date| u64::try_from(date.timestamp_millis()).ok())
}

fn permission_box(
    app: AppStore,
    permission: &PermissionRequestInfo,
    handlers: &CardHandlers,
) -> impl IntoElement {
    let title = permission
        .tool_call
        .pointer("/title")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| app.t("notification.permission"));
    let request_id = permission.request_id.clone();
    let mut options_row = view().flex_row().flex_wrap().items_center().gap(px(6.0));
    let options = permission.options.as_array().cloned().unwrap_or_default();
    for option in options {
        let option_id = option
            .get("optionId")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let name = option
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .unwrap_or_default();
        let kind = option
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .unwrap_or_default();
        let answer = handlers.answer_permission.clone();
        let request_id = request_id.clone();
        let reject = kind.starts_with("reject");
        let (bg, fg, line): (super::ui::ColorFn, super::ui::ColorFn, super::ui::ColorFn) = if reject
        {
            (
                super::ui::boxed(tokens::danger_bg()),
                super::ui::boxed(tokens::danger_strong()),
                super::ui::boxed(tokens::danger_line()),
            )
        } else {
            (
                super::ui::boxed(tokens::lime_soft()),
                super::ui::boxed(tokens::lime_text()),
                super::ui::boxed(tokens::lime_line()),
            )
        };
        options_row = options_row.child(
            nsh_base::button()
                .cursor_pointer()
                .accessibility_label(name.clone())
                .on_press(move || answer(request_id.clone(), option_id.clone()))
                .min_h(px(26.0))
                .py(px(4.0))
                .px(px(9.0))
                .flex_row()
                .items_center()
                .rounded(px(8.0))
                .border_1()
                .border_color(line)
                .bg(bg)
                .text_color(fg)
                .hover(move |s| match reject {
                    true => s.bg(tokens::danger_line()),
                    false => s.bg(tokens::lime_hover()),
                })
                .focus_visible(|s| {
                    s.outline(px(2.0))
                        .outline_color(move || tokens::moss_500()())
                })
                .child(
                    text(name)
                        .text_size(px(11.5))
                        .line_height(px(16.0))
                        .font_weight(FontWeight(600))
                        .number_of_lines(2),
                ),
        );
    }
    view()
        .flex_none()
        .flex_col()
        .gap(px(6.0))
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(tokens::warning_line())
        .bg(tokens::permission_bg())
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .min_w(px(0.0))
                .child(icon(TaskIcon::ShieldCheck, 14.0).text_color(super::ui::warning_strong()))
                .child(
                    text(title)
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(650))
                        .number_of_lines(1)
                        .text_color(move || theme().foreground),
                ),
        )
        .child(options_row)
}

fn action_group(
    app: AppStore,
    status: &str,
    actions: &crate::domain::task_logic::CardActions,
    handlers: &CardHandlers,
) -> impl IntoElement {
    let primary: AnyElement = match actions.primary {
        PrimaryAction::Stop { cancelling } => {
            let stop = handlers.stop.clone();
            active_action(app, status, cancelling, move || stop()).into_element()
        }
        PrimaryAction::Complete { uncertain } => {
            let label = if uncertain {
                app.t("task.markDone")
            } else {
                app.t("task.complete")
            };
            let complete = handlers.complete.clone();
            action_button(TaskIcon::Flag, label, ActionTone::Complete, move || {
                complete()
            })
            .into_element()
        }
        PrimaryAction::Retry => {
            let retry = handlers.retry.clone();
            action_button(
                TaskIcon::Refresh,
                app.t("task.retry"),
                ActionTone::Complete,
                move || retry(),
            )
            .into_element()
        }
        PrimaryAction::Passive => {
            let (bg, fg): (AdaptiveColor, AdaptiveColor) = if status == "done" {
                (tokens::success_bg()(), tokens::success_strong()())
            } else {
                (tokens::paper_2()(), tokens::text_muted()())
            };
            view()
                .h_full()
                .px(px(8.0))
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .bg(bg)
                .text_color(fg)
                .child(icon(status_glyph(status, false), 13.0))
                .child(
                    text(app.t(crate::domain::task_logic::task_status_label_key(status)))
                        .text_size(px(11.5))
                        .line_height(px(16.0))
                        .font_weight(FontWeight(650))
                        .whitespace_nowrap(),
                )
                .into_element()
        }
    };

    let actions_menu = task_actions_menu(app, actions, handlers);

    view()
        .test_id("task-actions")
        .h(px(28.0))
        .flex_none()
        .flex_row()
        .items_center()
        .rounded(px(9.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .overflow_hidden()
        .child(primary)
        .child(actions_menu)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActionTone {
    Complete,
}

/// The always-present primary action for active tasks: shows the status glyph
/// and label, swapping to the stop glyph on hover (legacy `.is-active`).
fn active_action(
    app: AppStore,
    status: &str,
    cancelling: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let label = if cancelling {
        app.t("chat.stopping")
    } else {
        app.t(crate::domain::task_logic::task_status_label_key(status))
    };
    let normal_glyph: AnyElement = if cancelling {
        icon(TaskIcon::Spinner, 12.0).into_element()
    } else {
        icon(status_glyph(status, false), 12.0).into_element()
    };
    let stop_glyph: AnyElement = if cancelling {
        icon(TaskIcon::Spinner, 12.0).into_element()
    } else {
        icon(TaskIcon::StopFilled, 11.0).into_element()
    };
    let glyph_stack = view()
        .relative()
        .flex_none()
        .size(px(12.0))
        .child(
            view()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .opacity(if cancelling { 0.0 } else { 1.0 })
                .group_hover(|s| s.opacity(0.0))
                .child(normal_glyph),
        )
        .child(
            view()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .opacity(if cancelling { 1.0 } else { 0.0 })
                .group_hover(|s| s.opacity(1.0))
                .child(stop_glyph),
        );
    nsh_base::button()
        .cursor_pointer()
        .test_id("task-action-primary")
        .accessibility_label(label.clone())
        .on_press(on_press)
        .disabled(cancelling)
        .group()
        .h_full()
        .px(px(8.0))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(4.0))
        .bg(AdaptiveColor::TRANSPARENT)
        .text_color(tokens::text_2())
        .hover(|s| {
            s.bg(tokens::danger_bg())
                .text_color(tokens::danger_strong())
        })
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(-2.0))
                .outline_color(move || tokens::moss_500()())
        })
        .disabled_style(|s| s.opacity(0.72))
        .child(glyph_stack)
        .child(
            text(label)
                .text_size(px(11.5))
                .line_height(px(16.0))
                .font_weight(FontWeight(650))
                .whitespace_nowrap(),
        )
}

fn action_button(
    glyph: TaskIcon,
    label: String,
    tone: ActionTone,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let (bg, fg) = match tone {
        ActionTone::Complete => (tokens::lime_soft()(), tokens::lime_text()()),
    };
    nsh_base::button()
        .cursor_pointer()
        .test_id("task-action-primary")
        .accessibility_label(label.clone())
        .on_press(on_press)
        .h_full()
        .px(px(8.0))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(4.0))
        .bg(bg)
        .text_color(fg)
        .hover(move |s| match tone {
            ActionTone::Complete => s.bg(tokens::lime_hover()).text_color(tokens::lime_text()()),
        })
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(-2.0))
                .outline_color(move || tokens::moss_500()())
        })
        .disabled_style(|s| s.opacity(0.72))
        .child(icon(glyph, 13.0))
        .child(
            text(label)
                .text_size(px(11.5))
                .line_height(px(16.0))
                .font_weight(FontWeight(650))
                .whitespace_nowrap(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::stream::StreamDraft;
    use nookmoor_core::models::AcpTarget;

    fn draft() -> StreamDraft {
        StreamDraft {
            key: "task:t1".into(),
            target: AcpTarget {
                kind: "task".into(),
                id: "t1".into(),
            },
            running: true,
            cancelling: false,
            turn_token: "turn".into(),
            message_id: None,
            finished: false,
            started_at: 10,
            assistant_text: String::new(),
            reasoning: String::new(),
            steps: Vec::new(),
            plan: Vec::new(),
            phase: None,
            subagents: Vec::new(),
            permission: None,
            decisions: Vec::new(),
            meta: None,
            agent_name: None,
            local_continue: false,
            error: None,
            last_activity_at: 10,
            touched: false,
        }
    }

    #[test]
    fn live_card_state_ignores_streamed_text_churn() {
        let task = Task {
            id: "t1".into(),
            status: "running".into(),
            ..Default::default()
        };
        let mut first = draft();
        first.assistant_text = "hello".into();
        first.reasoning = "thinking".into();
        let before = CardLiveState::from_task(&task, "running", Some(&first));
        first.assistant_text.push_str(" world");
        first.reasoning.push_str(" more");
        let after = CardLiveState::from_task(&task, "running", Some(&first));
        assert_eq!(before, after);

        first.cancelling = true;
        let cancelled = CardLiveState::from_task(&task, "running", Some(&first));
        assert_ne!(before, cancelled);
    }
}
