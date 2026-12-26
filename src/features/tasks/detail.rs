//! Task detail drawer: the shared chat view, the ACP logs view and the
//! review action.
//!
//! Ported from the legacy `TaskDetailDrawer.tsx` contract (see
//! `code/bot/docs/ARCHITECTURE.md` §5.5).

use std::cell::RefCell;
use std::rc::Rc;

use nookmoor_core::models::{AppData, Task};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::domain::format::truncate;
use crate::domain::task_acp::{
    reported_progress, task_acp_snapshot, task_child_status, task_progress, TaskAcpSnapshot,
    TaskProgress,
};
use crate::domain::task_logic::{effective_task_status_live, task_status_label_key};
use crate::state::i18n::{self, Locale};
use crate::state::{AppStore, UiStore};
use crate::ui::controls;
use crate::ui::theme as tokens;

use super::board::run_result;
use super::ui::{boxed, eyebrow, icon, icon_button, status_pill, TaskIcon};

thread_local! {
    static APPEND_FOCUS: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The card menu's "追加消息" asks the drawer to focus its composer.
pub(crate) fn request_append_focus(task_id: &str) {
    APPEND_FOCUS.with(|flag| *flag.borrow_mut() = Some(task_id.to_string()));
}

fn take_append_focus(task_id: &str) -> bool {
    APPEND_FOCUS.with(|flag| {
        let mut flag = flag.borrow_mut();
        if flag.as_deref() == Some(task_id) {
            *flag = None;
            true
        } else {
            false
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DrawerView {
    Messages,
    Agents,
}

/// Render the detail overlay for `task_id`. The host places this in a
/// `when(ui.task_drawer_id().is_some(), ..)` region at the window root.
pub fn task_drawer(app: AppStore, ui: UiStore, task_id: String) -> AnyElement {
    let tab = signal(DrawerView::Messages);
    let focus_append = take_append_focus(&task_id);

    nsh_base::sheet()
        .key(format!("task-drawer-{task_id}"))
        .open(move || Some(ui.task_drawer_open()))
        .side(Placement::Right)
        .accessibility_label(move || Some(SharedString::from(app.t("common.viewDetails"))))
        .backdrop_style(move |s| s.bg(tokens::overlay()))
        .popup_style(move |s| {
            s.w(px(682.0))
                .max_w(relative(1.0))
                .bg(AdaptiveColor::TRANSPARENT)
        })
        .on_open_change(move |event: &nsh_base::SheetEvent| {
            if let nsh_base::SheetEvent::OpenChange(next, _) = event {
                ui.set_task_drawer_open(*next);
            }
        })
        .on_close(move || ui.finish_close_task_drawer())
        .child(drawer_panel(app, ui, task_id, tab, focus_append))
        .into_element()
}

fn task_drawer_summary(task: &Task) -> Task {
    let mut summary = task.clone();
    summary.messages = Vec::new();
    summary.attachments = Vec::new();
    summary.permission_history = Vec::new();
    summary.meta = None;
    summary.usage = None;
    for step in &mut summary.steps {
        step.raw_input = None;
        step.raw_output = None;
        step.content = None;
        step.locations = None;
    }
    summary
}

#[derive(Clone, Debug, Default, PartialEq)]
struct DrawerProgress {
    completed: usize,
    total: usize,
    focus: Option<String>,
    phase: Option<String>,
    uncertain: bool,
    unreported: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct DrawerHeaderState {
    status: String,
    running: bool,
    running_children: usize,
    progress: DrawerProgress,
}

fn drawer_panel(
    app: AppStore,
    ui: UiStore,
    task_id: String,
    tab: Signal<DrawerView>,
    focus_append: bool,
) -> impl IntoElement {
    let lookup_id = task_id.clone();
    let task = computed(move || {
        app.with_data(|data| {
            data.tasks
                .iter()
                .find(|task| task.id == lookup_id)
                .map(task_drawer_summary)
        })
    });
    let exists = task.with(|task| task.is_some());
    let body = if exists {
        drawer_body(app, ui, task_id, task, tab, focus_append).into_element()
    } else {
        controls::empty_state(move || app.t("error.noTask"), move || app.t("task.missing"))
            .into_element()
    };

    view()
        .test_id("task-drawer")
        .h_full()
        .w_full()
        .min_h(px(0.0))
        .rounded_tl(px(24.0))
        .rounded_bl(px(24.0))
        .overflow_hidden()
        .border_l_1()
        .border_color(move || theme().border)
        .bg(tokens::background())
        .shadow_lg()
        .flex_col()
        .child(body)
}

fn drawer_body(
    app: AppStore,
    ui: UiStore,
    task_id: String,
    task: Memo<Option<Task>>,
    tab: Signal<DrawerView>,
    focus_append: bool,
) -> impl IntoElement {
    // Project the header's live stream data through a small memo first: text
    // deltas recompute this but only notify the header when status, counts or
    // focus actually change, and the message view is never remounted.
    let live_header = computed(move || {
        task.with(|maybe| {
            let task = maybe.as_ref()?;
            let target = nookmoor_core::models::AcpTarget {
                kind: "task".into(),
                id: task.id.clone(),
            };
            let live = app.draft_live(&target);
            let status = effective_task_status_live(&task.status, live);
            let running = live.is_some_and(|live| live.running);
            let summarize = |draft: Option<&crate::state::stream::StreamDraft>| {
                let live_draft = draft.filter(|draft| draft.running);
                let plan = if status == "queued" {
                    &[][..]
                } else {
                    match live_draft {
                        Some(draft) => draft.plan.as_slice(),
                        None => task.plan.as_slice(),
                    }
                };
                let steps = if status == "queued" {
                    &[][..]
                } else {
                    match live_draft {
                        Some(draft) => draft.steps.as_slice(),
                        None => task.steps.as_slice(),
                    }
                };
                let reported = reported_progress(plan);
                let unreported_any = steps.iter().any(|step| {
                    matches!(
                        step.status.as_str(),
                        "unreported" | "pending" | "in_progress"
                    )
                });
                let phase = if status == "running" {
                    live_draft.and_then(|draft| draft.phase.clone())
                } else {
                    None
                };
                let subagents = if status == "queued" {
                    &[][..]
                } else {
                    match live_draft {
                        Some(draft) => draft.subagents.as_slice(),
                        None => task.subagents.as_slice(),
                    }
                };
                let running_children = subagents
                    .iter()
                    .filter(|child| task_child_status(task, child, &status) == "running")
                    .count();
                let uncertain =
                    status == "review" && (reported.completed < reported.total || unreported_any);
                let progress = DrawerProgress {
                    completed: reported.completed,
                    total: reported.total,
                    focus: reported.focus,
                    phase,
                    uncertain,
                    unreported: status == "review" && unreported_any,
                };
                (progress, running_children)
            };
            let (progress, running_children) = app
                .with_draft(&target, |draft| summarize(Some(draft)))
                .unwrap_or_else(|| summarize(None));
            Some(DrawerHeaderState {
                status,
                running,
                running_children,
                progress,
            })
        })
    });

    let header_task = task;
    let header_state = live_header;
    let messages_id = task_id.clone();
    let agents_task = task;
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .child(dynamic(move || {
            let Some(task) = header_task.get() else {
                return view().into_element();
            };
            let Some(header) = header_state.get() else {
                return view().into_element();
            };
            let status = header.status.clone();
            let uncertain = header.progress.uncertain;
            let running = header.running;
            let bot_name = bot_name_of(app, &task);
            let title = if task.title.trim().is_empty() {
                app.t("task.untitled")
            } else {
                task.title.clone()
            };
            let review_button = when(status == "review", {
                let review_id = task.id.clone();
                move || {
                    let label = if uncertain {
                        app.t("task.markDone")
                    } else {
                        app.t("task.complete")
                    };
                    review_complete_button(app, review_id.clone(), label)
                }
            });
            let header_view = view()
                .flex_none()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .pl(px(22.0))
                .pr(px(18.0))
                .pt(px(16.0))
                .pb(px(14.0))
                .border_b_1()
                .border_color(tokens::line_soft())
                .bg(tokens::background())
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(4.0))
                        .child(eyebrow(format!(
                            "{} {}",
                            bot_name,
                            app.t("log.conversation")
                        )))
                        .child(
                            text(title)
                                .text_size(px(18.0))
                                .line_height(px(24.5))
                                .font_weight(FontWeight(780))
                                .letter_spacing(px(-0.45))
                                .number_of_lines(2)
                                .select_text()
                                .text_color(tokens::heading()),
                        ),
                )
                .child(
                    view()
                        .flex_none()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(review_button)
                        .child(status_pill(app, status.clone(), uncertain))
                        .child(icon_button(TaskIcon::X, move || app.t("log.close"), {
                            move || ui.request_close_task_drawer()
                        })),
                );

            let running_count = app.t_with(
                "task.runningCount",
                &[("count", &header.running_children.to_string())],
            );
            let tabs = view()
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(px(20.0))
                .pb(px(10.0))
                .border_b_1()
                .border_color(tokens::line_soft())
                .child(drawer_tab(
                    "task-drawer-tab-messages",
                    move || app.t("log.messages"),
                    None,
                    move || tab.get() == DrawerView::Messages,
                    move || tab.set(DrawerView::Messages),
                ))
                .child(drawer_tab(
                    "task-drawer-tab-agents",
                    move || app.t("log.title"),
                    Some(running_count),
                    move || tab.get() == DrawerView::Agents,
                    move || tab.set(DrawerView::Agents),
                ));

            let strip_status = header.status.clone();
            let strip_progress = header.progress.clone();
            let progress_strip = when(
                header.status != "done"
                    && (strip_progress.total > 0 || strip_progress.phase.is_some() || uncertain),
                move || progress_strip(app, &strip_status, running, &strip_progress, uncertain),
            );

            view()
                .flex_col()
                .flex_none()
                .child(header_view)
                .child(tabs)
                .child(progress_strip)
                .into_element()
        }))
        .child(dynamic(move || match tab.get() {
            DrawerView::Messages => {
                untracked(|| messages_view(app, &messages_id, focus_append)).into_element()
            }
            DrawerView::Agents => dynamic(move || {
                agents_task
                    .with(|maybe| {
                        let Some(task) = maybe.as_ref() else {
                            return view().into_element();
                        };
                        let target = nookmoor_core::models::AcpTarget {
                            kind: "task".into(),
                            id: task.id.clone(),
                        };
                        let live = app.draft_live(&target);
                        let status = effective_task_status_live(&task.status, live);
                        let (progress, acp) = app
                            .with_draft(&target, |draft| {
                                (
                                    task_progress(task, &status, Some(draft)),
                                    task_acp_snapshot(task, Some(draft), &status),
                                )
                            })
                            .unwrap_or_else(|| {
                                (
                                    task_progress(task, &status, None),
                                    task_acp_snapshot(task, None, &status),
                                )
                            });
                        let uncertain = progress.uncertain;
                        acp_view(app, task, &status, uncertain, &progress, &acp).into_element()
                    })
                    .into_element()
            })
            .into_element(),
        }))
}

fn review_complete_button(app: AppStore, task_id: String, label: String) -> impl IntoElement {
    nsh_base::button()
        .cursor_pointer()
        .test_id("task-drawer-complete")
        .on_press(move || complete_task(app, &task_id))
        .h(px(32.0))
        .px(px(11.0))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(tokens::button_ink_bg())
        .bg(tokens::button_ink_bg())
        .text_color(tokens::button_ink_fg())
        .hover(|s| {
            s.bg(tokens::button_ink_hover())
                .border_color(tokens::button_ink_hover())
        })
        .active(|s| s.opacity(0.86))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .child(icon(TaskIcon::Flag, 13.0))
        .child(
            text(label)
                .text_size(px(12.5))
                .line_height(px(17.0))
                .font_weight(FontWeight(650))
                .text_color(tokens::button_ink_fg()),
        )
}

/// The progress strip under the drawer tabs: label + count, a 4pt progress
/// track and the latest focus item.
fn progress_strip(
    app: AppStore,
    status: &str,
    running: bool,
    progress: &DrawerProgress,
    uncertain: bool,
) -> impl IntoElement {
    let label = if let Some(phase) = &progress.phase {
        app.t(&format!("task.phase.{phase}"))
    } else if status == "review" {
        if uncertain {
            app.t("task.incompleteTurn")
        } else {
            app.t("task.reviewTurn")
        }
    } else {
        app.t(task_status_label_key(status))
    };
    let detail = if progress.total > 0 {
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
    let fraction = if progress.total > 0 {
        (progress.completed as f32 / progress.total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let focus_key = if running || status == "running" {
        "task.currentFocus"
    } else {
        "task.lastFocus"
    };
    let focus_line = progress
        .focus
        .as_ref()
        .map(|focus| format!("{} · {}", app.t(focus_key), focus));
    let unreported = progress.unreported;
    let strong_color = if uncertain {
        super::ui::warning_strong()()
    } else {
        tokens::heading()()
    };
    view()
        .test_id("task-progress")
        .flex_none()
        .flex_col()
        .gap(px(6.0))
        .px(px(20.0))
        .py(px(11.0))
        .bg(tokens::surface_2())
        .border_b_1()
        .border_color(tokens::line_soft())
        .text_size(px(12.0))
        .text_color(tokens::text_2())
        .child(
            view()
                .w_full()
                .flex_row()
                .items_baseline()
                .flex_wrap()
                .justify_between()
                .gap(px(12.0))
                .child(
                    text(label)
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(700))
                        .text_color(strong_color),
                )
                .child(when(progress.total > 0, move || {
                    text(detail.clone())
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(500))
                        .text_color(tokens::heading())
                })),
        )
        .child(when(progress.total > 0, move || {
            view()
                .w_full()
                .h(px(4.0))
                .rounded(px(4.0))
                .bg(move || theme().border)
                .overflow_hidden()
                .child(
                    view()
                        .h_full()
                        .w(relative(fraction))
                        .bg(tokens::success_strong()),
                )
        }))
        .child(when(focus_line.is_some(), {
            let line = focus_line.clone().unwrap_or_default();
            move || {
                view().w_full().overflow_hidden().child(
                    text(line.clone())
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .number_of_lines(2)
                        .text_color(tokens::text_2()),
                )
            }
        }))
        .child(when(unreported, move || {
            text(move || app.t("task.unreported"))
                .text_size(px(12.0))
                .line_height(px(18.0))
                .text_color(tokens::text_muted())
        }))
}

fn bot_name_of(app: AppStore, task: &Task) -> String {
    app.with_data(|data: &AppData| {
        data.bots
            .iter()
            .find(|bot| bot.id == task.bot_id)
            .map(|bot| bot.name.clone())
            .unwrap_or_default()
    })
}

fn drawer_tab(
    test_id: &'static str,
    label: impl Fn() -> String + 'static,
    count: Option<String>,
    selected: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let label = Rc::new(label);
    let selected = Rc::new(selected);
    let aria_label = label.clone();
    let label_text = label.clone();
    let selected_prop = selected.clone();
    let selected_border = selected.clone();
    let selected_bg = selected.clone();
    let selected_hover = selected.clone();
    let selected_text = selected.clone();
    let count_bg = super::ui::tinted(tokens::lime_text()(), 0.10, 0.14);
    nsh_base::button()
        .cursor_pointer()
        .test_id(test_id)
        .accessibility_label(move || Some(SharedString::from(aria_label())))
        .selected(move || selected_prop())
        .on_press(on_press)
        .h(px(29.0))
        .px(px(12.0))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .rounded_full()
        .border_1()
        .border_color(move || {
            if selected_border() {
                tokens::lime_line()()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .bg(move || {
            if selected_bg() {
                tokens::lime_soft()()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if selected_hover() {
                    tokens::lime_soft()()
                } else {
                    tokens::surface_2()()
                }
            })
        })
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .child(
            text(move || SharedString::from(label_text()))
                .text_size(px(12.0))
                .line_height(px(17.0))
                .font_weight(FontWeight(650))
                .text_color(move || {
                    if selected_text() {
                        tokens::lime_text()()
                    } else {
                        tokens::text_muted()()
                    }
                }),
        )
        .child(count.map(|count| {
            view()
                .test_id("task-drawer-running-count")
                .px(px(6.0))
                .py(px(1.0))
                .rounded_full()
                .bg(count_bg)
                .child(
                    text(count)
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .font_weight(FontWeight(700))
                        .text_color(tokens::lime_text()),
                )
        }))
}

/* --------------------------------- messages -------------------------------- */

fn messages_view(app: AppStore, task_id: &str, focus_append: bool) -> impl IntoElement {
    let mut options = crate::features::chat::ChatViewOptions::new(
        nookmoor_core::models::AcpTarget {
            kind: "task".into(),
            id: task_id.to_string(),
        },
        crate::features::chat::ChatMode::Task,
    )
    .focus_composer(focus_append);
    if let Some(path) = app.with_data(|data| {
        data.tasks
            .iter()
            .find(|task| task.id == task_id)
            .and_then(|task| data.bots.iter().find(|bot| bot.id == task.bot_id))
            .map(|bot| bot.project_path.clone())
    }) {
        options = options.base_path(path);
    }
    crate::features::chat::chat_view(options)
}

/* ------------------------------ shared chat view ---------------------------- *//* ---------------------------------- ACP view ------------------------------- */

pub(crate) fn main_acp_logs(
    locale: Locale,
    task: &Task,
    progress: &TaskProgress,
    status: &str,
) -> Vec<String> {
    let t = |key: &str| i18n::t(locale, key);
    let t_with = |key: &str, values: &[(&str, &str)]| i18n::t_with(locale, key, values);
    let mut logs = Vec::new();
    let first = match status {
        "queued" => t("log.queued"),
        "waiting_approval" => t("log.waiting"),
        "running" => t("log.running"),
        "review" => {
            if progress.uncertain {
                t("task.incompleteTurn")
            } else {
                t("log.review")
            }
        }
        "done" => t("log.done"),
        "cancelled" => t("log.cancelled"),
        _ => t("log.error"),
    };
    logs.push(first);
    if let Some(phase) = &progress.phase {
        logs.push(t(&format!("task.phase.{phase}")));
    }
    for step in &progress.steps {
        logs.push(format!(
            "[{}] {}",
            i18n::tool_status_label(locale, &step.status),
            step.title
        ));
    }
    if let Some(error) = task
        .error
        .as_deref()
        .filter(|error| !error.trim().is_empty())
    {
        logs.push(t_with("log.errorDetail", &[("error", error)]));
    }
    logs
}

pub(crate) fn child_status_label(locale: Locale, status: &str) -> String {
    match status {
        "done" => i18n::t(locale, "status.done"),
        "error" => i18n::t(locale, "status.failed"),
        "cancelled" => i18n::t(locale, "status.cancelled"),
        _ => i18n::t(locale, "status.running"),
    }
}

fn child_status_tones(status: &str) -> (super::ui::ColorFn, super::ui::ColorFn) {
    match status {
        "done" => (
            super::ui::boxed(tokens::success_bg()),
            super::ui::boxed(super::ui::success_strong()),
        ),
        "error" => (
            super::ui::boxed(tokens::danger_bg()),
            super::ui::boxed(super::ui::danger_strong()),
        ),
        "cancelled" => (
            super::ui::boxed(tokens::paper_2()),
            super::ui::boxed(tokens::text_muted()),
        ),
        _ => (
            super::ui::boxed(tokens::lime_soft()),
            super::ui::boxed(tokens::lime_text()),
        ),
    }
}

fn acp_status_tones(status: &str, uncertain: bool) -> (super::ui::ColorFn, super::ui::ColorFn) {
    if uncertain {
        return (boxed(tokens::warning_bg()), boxed(tokens::warning_strong()));
    }
    match status {
        "done" => (boxed(tokens::success_bg()), boxed(tokens::success_strong())),
        "error" => (boxed(tokens::danger_bg()), boxed(tokens::danger_strong())),
        "cancelled" => (boxed(tokens::paper_2()), boxed(tokens::text_muted())),
        _ => (boxed(tokens::lime_soft()), boxed(tokens::lime_text())),
    }
}

fn acp_status_pill(
    label: String,
    bg: super::ui::ColorFn,
    fg: super::ui::ColorFn,
) -> impl IntoElement {
    view()
        .flex_none()
        .px(px(8.0))
        .py(px(2.0))
        .rounded_full()
        .bg(bg)
        .text_color(fg)
        .child(
            text(label)
                .text_size(px(10.5))
                .line_height(px(14.0))
                .font_weight(FontWeight(650)),
        )
}

fn acp_view(
    app: AppStore,
    task: &Task,
    status: &str,
    uncertain: bool,
    progress: &TaskProgress,
    acp: &TaskAcpSnapshot,
) -> impl IntoElement {
    let locale = app.locale();
    let main_acp_name = app
        .with_data(|data: &AppData| {
            data.profiles
                .iter()
                .find(|profile| profile.id == task.model_id)
                .map(|profile| profile.name.clone())
        })
        .or_else(|| task.agent_name.clone())
        .unwrap_or_else(|| app.t("log.main"));
    let main_logs = main_acp_logs(locale, task, progress, status);
    let main_status_label = if uncertain {
        app.t("task.uncertain")
    } else {
        app.t(task_status_label_key(status))
    };
    let (main_bg, main_fg) = acp_status_tones(status, uncertain);
    let total = acp.total;
    let running = acp.running;
    let active_sessions = acp.active_sessions;

    let summary = view()
        .test_id("task-acp-summary")
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap(px(12.0))
        .px(px(14.0))
        .py(px(12.0))
        .rounded(px(14.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(tokens::surface_2())
        .child(
            view()
                .min_w(px(0.0))
                .child(eyebrow(move || app.t("log.current")))
                .child(
                    view()
                        .test_id("task-acp-child-summary")
                        .pt(px(3.0))
                        .flex_row()
                        .items_baseline()
                        .flex_wrap()
                        .child(
                            text(move || {
                                app.t_with("log.childCount", &[("count", &total.to_string())])
                            })
                            .test_id("task-acp-child-total")
                            .text_size(px(15.0))
                            .line_height(px(20.0))
                            .font_weight(FontWeight(700))
                            .text_color(tokens::heading()),
                        )
                        .child(
                            text("/")
                                .text_size(px(15.0))
                                .line_height(px(20.0))
                                .font_weight(FontWeight(600))
                                .mx(px(4.0))
                                .text_color(tokens::text_faint()),
                        )
                        .child(
                            text(move || {
                                app.t_with("task.runningCount", &[("count", &running.to_string())])
                            })
                            .test_id("task-acp-child-running")
                            .text_size(px(15.0))
                            .line_height(px(20.0))
                            .font_weight(FontWeight(700))
                            .text_color(tokens::heading()),
                        ),
                ),
        )
        .child(
            text(move || {
                app.t_with(
                    "log.runningCount",
                    &[("count", &active_sessions.to_string())],
                )
            })
            .test_id("task-acp-running-summary")
            .text_size(px(11.5))
            .line_height(px(17.0))
            .font_weight(FontWeight(600))
            .text_color(tokens::text_muted())
            .text_right(),
        );

    let main_card = view()
        .test_id("task-acp-main")
        .w_full()
        .px(px(14.0))
        .py(px(12.0))
        .rounded(px(14.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(move || theme().popover)
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    view()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_baseline()
                        .gap(px(8.0))
                        .child(
                            text(main_acp_name)
                                .text_size(px(13.0))
                                .line_height(px(18.0))
                                .font_weight(FontWeight(700))
                                .number_of_lines(1)
                                .text_color(tokens::heading()),
                        )
                        .child(
                            text(move || app.t("log.main"))
                                .flex_none()
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .font_weight(FontWeight(600))
                                .text_color(tokens::text_faint()),
                        ),
                )
                .child(acp_status_pill(main_status_label, main_bg, main_fg)),
        )
        .child(log_box(main_logs, false));

    let mut children_col = view().w_full().flex_col().gap(px(10.0)).child(main_card);
    for child in &acp.subagents {
        let display_status = task_child_status(task, child, status);
        let (bg, fg) = child_status_tones(&display_status);
        let empty_logs = child.logs.is_empty();
        let logs = if empty_logs {
            vec![app.t("log.empty")]
        } else {
            child.logs.clone()
        };
        let name = if child.name.trim().is_empty() {
            app.t("task.child")
        } else {
            child.name.clone()
        };
        let status_label = child_status_label(locale, &display_status);
        let mut card = view()
            .test_id("task-acp-child")
            .w_full()
            .px(px(14.0))
            .py(px(12.0))
            .rounded(px(14.0))
            .border_1()
            .border_color(tokens::line_soft())
            .bg(move || theme().popover)
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        view()
                            .min_w(px(0.0))
                            .flex_row()
                            .items_baseline()
                            .gap(px(8.0))
                            .child(
                                text(name)
                                    .text_size(px(13.0))
                                    .line_height(px(18.0))
                                    .font_weight(FontWeight(700))
                                    .number_of_lines(1)
                                    .text_color(tokens::heading()),
                            )
                            .child(
                                text(move || app.t("task.child"))
                                    .flex_none()
                                    .text_size(px(10.5))
                                    .line_height(px(14.0))
                                    .font_weight(FontWeight(600))
                                    .text_color(tokens::text_faint()),
                            ),
                    )
                    .child(acp_status_pill(status_label, bg, fg)),
            );
        if let Some(task_text) = child.task.as_deref().filter(|text| !text.trim().is_empty()) {
            card = card.child(
                view().w_full().pt(px(7.0)).child(
                    text(truncate(task_text, 120))
                        .text_size(px(12.0))
                        .line_height(px(18.6))
                        .text_color(tokens::text_muted()),
                ),
            );
        }
        if let Some(message) = child
            .message
            .as_deref()
            .filter(|text| !text.trim().is_empty())
        {
            card = card.child(
                view().w_full().pt(px(7.0)).child(
                    text(message.to_string())
                        .text_size(px(12.0))
                        .line_height(px(18.6))
                        .text_color(move || theme().foreground),
                ),
            );
        }
        card = card.child(log_box(logs, empty_logs));
        children_col = children_col.child(card);
    }
    if acp.subagents.is_empty() {
        children_col = children_col.child(
            view()
                .w_full()
                .px(px(18.0))
                .py(px(18.0))
                .rounded(px(14.0))
                .border_1()
                .border_dashed()
                .border_color(move || theme().border)
                .items_center()
                .justify_center()
                .child(
                    text(move || app.t("log.noChildren"))
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_center()
                        .text_color(tokens::text_muted()),
                ),
        );
    }

    scroll()
        .wheel_line_height(px(36.0))
        .test_id("task-acp-view")
        .flex_1()
        .min_h(px(0.0))
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(14.0))
                .px(px(20.0))
                .pt(px(16.0))
                .pb(px(20.0))
                .child(summary)
                .child(children_col),
        )
}

fn log_box(logs: Vec<String>, muted: bool) -> impl IntoElement {
    let line_color = if muted {
        tokens::text_faint()()
    } else {
        tokens::text_2()()
    };
    let _ = line_color;
    scroll()
        .wheel_line_height(px(36.0))
        .w_full()
        .mt(px(9.0))
        .max_h(px(220.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(tokens::line_soft())
        .bg(tokens::surface_2())
        .child(
            view()
                .w_full()
                .px(px(10.0))
                .py(px(9.0))
                .flex_col()
                .selectable(true)
                .gap(px(4.0))
                .child(each(
                    logs,
                    |line: &String| line.clone(),
                    move |line, _| {
                        let line = line.get_untracked();
                        text(line)
                            .text_size(px(11.0))
                            .line_height(px(16.5))
                            .font_family(tokens::font_mono())
                            .text_color(line_color)
                    },
                )),
        )
}

/* ------------------------------ append composer ---------------------------- */

fn complete_task(app: AppStore, task_id: &str) {
    let task_id_owned = task_id.to_string();
    run_result(
        &app,
        move |core| async move { core.complete_task_shared(task_id_owned).await },
        move |store, result| match result {
            Ok(_) => store.refresh(),
            Err(error) => store.report_error(error),
        },
    );
}

/* ---------------------------------- tests ---------------------------------- */

#[cfg(test)]
mod tests {
    use super::*;
    use nookmoor_core::models::PlanEntry;

    fn app_task(status: &str) -> Task {
        Task {
            id: "task_1".into(),
            bot_id: "bot_1".into(),
            status: status.into(),
            ..Default::default()
        }
    }

    fn progress(total: usize, completed: usize) -> TaskProgress {
        TaskProgress {
            completed,
            total,
            ..Default::default()
        }
    }

    fn progress_with_steps() -> TaskProgress {
        TaskProgress {
            steps: vec![nookmoor_core::models::ToolStep {
                title: "读取文件".into(),
                status: "completed".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn main_acp_logs_follow_status_steps_and_errors() {
        let locale = Locale::default();
        let mut task = app_task("running");
        let logs = main_acp_logs(locale, &task, &progress_with_steps(), "running");
        assert_eq!(logs.len(), 2);
        assert!(logs[1].contains("读取文件"));

        task.plan = vec![PlanEntry {
            content: "Check".into(),
            status: "completed".into(),
            ..Default::default()
        }];
        let review = main_acp_logs(locale, &task, &progress(1, 1), "review");
        assert!(!review[0].is_empty());

        task.error = Some("boom".into());
        let logs = main_acp_logs(locale, &task, &progress(1, 1), "error");
        assert!(logs.iter().any(|line| line.contains("boom")));
    }

    #[test]
    fn append_focus_round_trips_once() {
        request_append_focus("task_9");
        assert!(take_append_focus("task_9"));
        assert!(!take_append_focus("task_9"));
        assert!(!take_append_focus("task_8"));
    }

    #[test]
    fn child_status_label_maps_terminal_states() {
        let locale = Locale::default();
        assert_eq!(
            child_status_label(locale, "done"),
            i18n::t(locale, "status.done")
        );
        assert_eq!(
            child_status_label(locale, "error"),
            i18n::t(locale, "status.failed")
        );
        assert_eq!(
            child_status_label(locale, "queued"),
            i18n::t(locale, "status.running")
        );
    }
}
