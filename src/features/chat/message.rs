//! Message rows: the dark user bubble, the assistant message (header,
//! collapsible activity panel, permission card, Markdown text, task
//! references, error and footer actions) and the live streaming draft.

use std::rc::Rc;

use nookmoor_core::models::{
    Attachment, Bot, ChatMessage, PermissionRecord, PermissionRequestInfo, ToolStep,
};
use nsh_base::theme;
use nsh_base::{MarkdownOptions, TextViewImageContext};
use nsh_core::overlay::OverlayAnchor;
use nsh_core::prelude::*;
use serde_json::Value;

use crate::domain::format::{format_clock, format_duration};
use crate::domain::links::{self, PreviewKind};
use crate::features::chat::logic;
use crate::features::chat::state::ChatController;
use crate::features::chat::ui::{self, ChatIcon};
use crate::features::mention::{mention_segments, MentionSegment};
use crate::state::stream::StreamDraft;
use crate::state::AppStore;
use crate::ui::theme as tokens;

/* --------------------------------- helpers --------------------------------- */

/// What an assistant row needs, taken either from a persisted message or
/// from the live draft — one renderer serves both.
#[derive(Clone, Debug, Default)]
pub(crate) struct AssistantContent {
    pub agent_name: Option<String>,
    pub agent_id: Option<String>,
    pub model_name: Option<String>,
    pub reply_to: Option<String>,
    pub content: String,
    pub reasoning: Option<String>,
    pub steps: Vec<ToolStep>,
    pub permission: Option<PermissionRequestInfo>,
    pub status: Option<String>,
    pub error: Option<String>,
    pub duration_ms: Option<u64>,
    pub usage: Option<Value>,
    pub created_at: Option<String>,
    pub streaming: bool,
    pub phase: Option<String>,
    /// Decisions already taken, shown as compact history lines.
    pub permission_history: Vec<PermissionRecord>,
}

/// Tool steps in a chat row only display a short preview. Projecting the raw
/// payloads to those previews keeps large tool outputs out of row closures
/// (and out of every streaming delta clone).
fn display_step(step: &ToolStep) -> ToolStep {
    let preview = |value: Option<&Value>| {
        value.map(|value| Value::String(logic::summarize_value(Some(value), 160)))
    };
    ToolStep {
        tool_call_id: step.tool_call_id.clone(),
        title: step.title.clone(),
        kind: step.kind.clone(),
        status: step.status.clone(),
        locations: step.locations.clone(),
        raw_input: preview(step.raw_input.as_ref()),
        raw_output: preview(step.raw_output.as_ref()),
        content: preview(step.content.as_ref()),
    }
}

impl AssistantContent {
    pub fn from_message(message: ChatMessage) -> Self {
        let ChatMessage {
            agent_name,
            agent_id,
            model_name,
            reply_to,
            content,
            reasoning,
            steps,
            status,
            error,
            duration_ms,
            usage,
            created_at,
            permission_history,
            ..
        } = message;
        Self {
            agent_name,
            agent_id,
            model_name,
            reply_to,
            content,
            reasoning,
            steps: steps.unwrap_or_default().iter().map(display_step).collect(),
            permission: None,
            status,
            error,
            duration_ms,
            usage,
            created_at: Some(created_at),
            streaming: false,
            phase: None,
            permission_history: permission_history.unwrap_or_default(),
        }
    }

    pub fn from_draft(draft: &StreamDraft) -> Self {
        Self {
            agent_name: draft.agent_name.clone(),
            agent_id: None,
            model_name: None,
            reply_to: None,
            content: draft.assistant_text.clone(),
            reasoning: if draft.reasoning.is_empty() {
                None
            } else {
                Some(draft.reasoning.clone())
            },
            steps: draft.steps.iter().map(display_step).collect(),
            permission: draft.permission.clone(),
            status: None,
            error: draft.error.clone(),
            duration_ms: None,
            usage: None,
            created_at: None,
            streaming: true,
            phase: draft.phase.clone(),
            permission_history: Vec::new(),
        }
    }
}

fn resolve_image_src(src: &str, base_path: Option<&str>) -> String {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with("data:")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("file:")
        || trimmed.starts_with('/')
        || trimmed.starts_with('~')
    {
        return trimmed.to_string();
    }
    links::resolve_local_path(trimmed, base_path)
}

fn attachment_row(
    app: AppStore,
    controller: ChatController,
    attachments: &[Attachment],
    on_dark: bool,
) -> AnyElement {
    let attachments = attachments.to_vec();
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .when(on_dark, |v| v.justify_end())
        .child(each(
            move || attachments.clone(),
            |attachment: &Attachment| attachment.id.clone(),
            move |attachment, _| {
                ui::attachment_chip(app, controller, attachment.get_untracked(), false, on_dark)
            },
        ))
        .into_element()
}

/* --------------------------------- markdown -------------------------------- */

fn markdown_view(
    app: AppStore,
    controller: ChatController,
    content: String,
    streaming: bool,
    base_path: Option<String>,
    selectable: bool,
) -> AnyElement {
    nsh_base::text_view()
        .markdown(move || Some(SharedString::from(content.clone())))
        .options(MarkdownOptions {
            streaming,
            ..MarkdownOptions::default()
        })
        .code_block_actions(vec![
            nsh_base::TextViewCodeAction::new("copy").with_label(app.t("common.copy"))
        ])
        .selectable(selectable)
        .on_link_press(move |event: &nsh_base::TextViewLinkPressEvent| {
            controller.open_link(&event.url);
        })
        .render_image(
            move |context: &InContext<nsh_base::text_view::Image, TextViewImageContext>| {
                let InContext(md_image, _) = context;
                let src = resolve_image_src(&md_image.src, base_path.as_deref());
                if src.is_empty() {
                    return text(md_image.alt.clone()).into_element();
                }
                let preview_path = match links::preview_kind_for_path(&src) {
                    Some(PreviewKind::Image) => Some(src.clone()),
                    _ => None,
                };
                match preview_path {
                    Some(path) => image(src)
                        .max_w(relative(1.0))
                        .rounded(px(12.0))
                        .cursor_pointer()
                        .on_press(move || {
                            controller.open_link(&format!("file://{path}"));
                        })
                        .into_element(),
                    None => image(src)
                        .max_w(relative(1.0))
                        .rounded(px(12.0))
                        .into_element(),
                }
            },
        )
        .into_element()
}

/* ---------------------------------- rows ----------------------------------- */

fn ctx_bot(app: AppStore, controller: ChatController) -> Option<Bot> {
    let target = controller.target();
    app.with_data(|data| match controller.mode() {
        crate::features::chat::ChatMode::BotChat => {
            data.bots.iter().find(|bot| bot.id == target.id).cloned()
        }
        crate::features::chat::ChatMode::Task => data
            .tasks
            .iter()
            .find(|task| task.id == target.id)
            .and_then(|task| data.bots.iter().find(|bot| bot.id == task.bot_id).cloned()),
        crate::features::chat::ChatMode::Conversation => None,
    })
}

fn assistant_accent(app: AppStore, controller: ChatController, item: &AssistantContent) -> String {
    if let Some(agent_id) = item.agent_id.as_deref() {
        let accent = app.with_data(|data| {
            data.profiles
                .iter()
                .find(|profile| profile.id == agent_id)
                .map(|profile| profile.accent.clone())
        });
        if let Some(accent) = accent {
            return tokens::normalize_accent(&accent).to_string();
        }
    }
    if let Some(agent_name) = item.agent_name.as_deref() {
        let accent = app.with_data(|data| {
            data.profiles
                .iter()
                .find(|profile| profile.name == agent_name)
                .map(|profile| profile.accent.clone())
        });
        if let Some(accent) = accent {
            return tokens::normalize_accent(&accent).to_string();
        }
    }
    let selected = controller.picker.profile_id.get();
    let accent = app.with_data(|data| {
        data.profiles
            .iter()
            .find(|profile| profile.id == selected)
            .map(|profile| profile.accent.clone())
    });
    accent
        .map(|accent| tokens::normalize_accent(&accent).to_string())
        .unwrap_or_else(|| "lime".to_string())
}

fn phase_label(app: AppStore, phase: &str) -> String {
    let key = match phase {
        "checking" => "task.phase.checking",
        "continuing" => "task.phase.continuing",
        _ => "task.phase.background",
    };
    let text_value = app.t(key);
    if text_value == key {
        app.t("activity.running")
    } else {
        text_value
    }
}

fn permission_history_row(app: AppStore, record: PermissionRecord, first: bool) -> AnyElement {
    let title = record
        .tool_call
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let options = record.options.as_array().cloned().unwrap_or_default();
    let decision = record.decision.clone();
    let option_id = decision
        .as_ref()
        .and_then(|value| value.get("optionId"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let cancelled = decision
        .as_ref()
        .and_then(|value| value.get("cancelled"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let option_name = option_id
        .as_ref()
        .and_then(|id| {
            options
                .iter()
                .find(|option| option.get("optionId").and_then(Value::as_str) == Some(id.as_str()))
                .and_then(|option| option.get("name").and_then(Value::as_str))
        })
        .map(|name| crate::state::i18n::permission_label(app.locale(), name))
        .or_else(|| option_id.clone());
    let (allowed, label) = if decision.is_none() {
        (None, app.t("permission.pending"))
    } else if cancelled {
        (Some(false), app.t("status.cancelled"))
    } else if let Some(name) = option_name {
        if option_id
            .as_deref()
            .is_some_and(|id| id.starts_with("reject"))
        {
            (
                Some(false),
                app.t_with("permission.denied", &[("option", &name)]),
            )
        } else {
            (
                Some(true),
                app.t_with("permission.allowed", &[("option", &name)]),
            )
        }
    } else {
        (Some(true), app.t("permission.pending"))
    };
    let tone = match allowed {
        Some(true) => tokens::success_strong()(),
        Some(false) => tokens::danger_strong()(),
        None => tokens::text_muted()(),
    };
    let icon_color = match allowed {
        Some(true) => tokens::success()(),
        Some(false) => tokens::danger()(),
        None => tokens::text_faint()(),
    };
    let pill_bg = match allowed {
        Some(true) => tokens::success_bg()(),
        Some(false) => tokens::danger_bg()(),
        None => tokens::warning_bg()(),
    };
    let location = record
        .tool_call
        .get("locations")
        .and_then(Value::as_array)
        .and_then(|list| list.first())
        .and_then(|loc| loc.get("path"))
        .and_then(Value::as_str)
        .map(shorten_owned)
        .unwrap_or_default();
    view()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .py(px(6.0))
        .when(!first, |v| v.border_t_1().border_color(tokens::line_soft()))
        .child(
            view()
                .flex_none()
                .text_color(move || icon_color)
                .child(if allowed == Some(false) {
                    ui::icon(ChatIcon::X, 15.0).into_element()
                } else {
                    ui::icon(ChatIcon::Shield, 15.0).into_element()
                }),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(1.0))
                .child(
                    text(if title.trim().is_empty() {
                        app.t("permission.request")
                    } else {
                        title
                    })
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .font_weight(FontWeight(600))
                    .text_color(tokens::text_2())
                    .number_of_lines(1),
                )
                .when(!location.is_empty(), move |v| {
                    v.child(
                        text(location.clone())
                            .text_size(px(10.5))
                            .line_height(px(14.0))
                            .font_family(tokens::font_mono())
                            .text_color(tokens::text_faint())
                            .number_of_lines(1),
                    )
                }),
        )
        .child(
            view()
                .flex_none()
                .px(px(7.0))
                .py(px(2.0))
                .rounded_full()
                .bg(move || pill_bg)
                .child(
                    text(label)
                        .text_size(px(10.5))
                        .line_height(px(13.0))
                        .font_weight(FontWeight(650))
                        .text_color(move || tone),
                ),
        )
        .into_element()
}

fn shorten_owned(path: &str) -> String {
    crate::domain::format::shorten_path(path)
}

fn activity_bars() -> AnyElement {
    view()
        .flex_row()
        .items_end()
        .gap(px(2.0))
        .h(px(14.0))
        .flex_none()
        .child(
            view()
                .w(px(2.5))
                .h(px(7.0))
                .rounded(px(2.0))
                .bg(tokens::lime_text()),
        )
        .child(
            view()
                .w(px(2.5))
                .h(px(12.0))
                .rounded(px(2.0))
                .bg(tokens::lime_text()),
        )
        .child(
            view()
                .w(px(2.5))
                .h(px(9.0))
                .rounded(px(2.0))
                .bg(tokens::lime_text()),
        )
        .child(
            view()
                .w(px(2.5))
                .h(px(6.0))
                .rounded(px(2.0))
                .bg(tokens::lime_text()),
        )
        .into_element()
}

struct ActivityView {
    streaming: bool,
    phase: Option<String>,
    reasoning: Option<String>,
    steps: Vec<ToolStep>,
    permission_history: Vec<PermissionRecord>,
}

fn activity_panel(
    app: AppStore,
    controller: ChatController,
    row_key: &str,
    activity: ActivityView,
    base_path: Option<String>,
) -> AnyElement {
    let ActivityView {
        streaming,
        phase,
        reasoning,
        steps,
        permission_history,
    } = activity;
    let reasoning = Rc::new(reasoning);
    let steps = Rc::new(steps);
    let history = Rc::new(permission_history);
    let has_details = !steps.is_empty() || reasoning.is_some() || !history.is_empty();
    let has_activity = streaming || has_details;
    if !has_activity || (!streaming && !has_details) {
        return view().into_element();
    }
    let open_id = format!("activity:{row_key}");
    let open_for_icon = open_id.clone();
    let open_for_panel = open_id.clone();
    let open_for_toggle = open_id.clone();
    let is_open_icon = move || controller.activity_open(&open_for_icon);
    let is_open_panel = move || controller.activity_open(&open_for_panel);
    let running = streaming;

    let active_step = steps
        .iter()
        .rev()
        .find(|step| step.status == "in_progress" || step.status == "pending")
        .map(|step| step.title.clone());
    let (title_text, count_text): (String, String) = if running {
        let current = if let Some(phase) = phase.as_deref() {
            phase_label(app, phase)
        } else if let Some(step_title) = active_step.as_deref() {
            if step_title.trim().is_empty() {
                app.t("activity.running")
            } else {
                format!(
                    "{} · {}",
                    app.t("activity.running"),
                    crate::domain::format::truncate(step_title, 42)
                )
            }
        } else if steps.is_empty() {
            app.t("activity.thinking")
        } else {
            app.t("activity.running")
        };
        let count = if steps.is_empty() {
            String::new()
        } else {
            app.t_with(
                "activity.stepsCount",
                &[("count", &steps.len().to_string())],
            )
        };
        (current, count)
    } else {
        let mut parts: Vec<String> = Vec::new();
        if !steps.is_empty() {
            parts.push(app.t_with(
                "activity.stepsCount",
                &[("count", &steps.len().to_string())],
            ));
        }
        if reasoning.is_some() {
            parts.push(app.t("activity.thought"));
        }
        if !history.is_empty() {
            parts.push(app.t_with(
                "activity.permissionsCount",
                &[("count", &history.len().to_string())],
            ));
        }
        (app.t("activity.title"), parts.join(" · "))
    };

    let has_count = !count_text.is_empty();
    let header_label = if has_count {
        format!("{title_text} {count_text}")
    } else {
        title_text.clone()
    };
    let count_for_header = count_text.clone();
    let header = nsh_base::button()
        .cursor_pointer()
        .accessibility_label(move || Some(SharedString::from(header_label.clone())))
        .on_press(move || controller.toggle_activity(&open_for_toggle))
        .h(px(30.0))
        .px(px(10.0))
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(move || {
            if running {
                tokens::lime_line()()
            } else {
                tokens::line_soft()()
            }
        })
        .bg(move || {
            if running {
                tokens::lime_100()()
            } else {
                tokens::surface_2()()
            }
        })
        .text_color(move || {
            if running {
                tokens::lime_text()()
            } else {
                tokens::text_muted()()
            }
        })
        .hover(|s| {
            s.bg(tokens::card())
                .border_color(tokens::line())
                .text_color(move || theme().foreground)
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(if running {
            activity_bars()
        } else {
            ui::icon(ChatIcon::Route, 15.0)
                .text_color(tokens::text_faint())
                .into_element()
        })
        .child(
            text(title_text)
                .text_size(px(12.0))
                .line_height(px(16.0))
                .font_weight(FontWeight(600)),
        )
        .child(when(
            move || has_count,
            move || {
                text(count_for_header.clone())
                    .text_size(px(11.0))
                    .line_height(px(14.0))
                    .font_weight(FontWeight(550))
                    .text_color(tokens::text_faint())
                    .into_element()
            },
        ))
        .child(dynamic(move || {
            ui::icon(
                if is_open_icon() {
                    ChatIcon::ChevronUp
                } else {
                    ChatIcon::ChevronDown
                },
                15.0,
            )
            .text_color(tokens::text_faint())
            .opacity(0.55)
            .into_element()
        }));

    let mut header_shell = view()
        .w_full()
        .flex_row()
        .justify_start()
        .bg(move || theme().background);
    header_shell = header_shell.style_when(is_open_panel.clone(), |v| {
        v.sticky().top(px(0.0)).z_index(2).pt(px(4.0)).pb(px(4.0))
    });
    let mut panel = view()
        .flex_col()
        .gap(px(0.0))
        .child(header_shell.child(header));

    panel = panel.child(when(is_open_panel, {
        let reasoning = Rc::clone(&reasoning);
        let steps = Rc::clone(&steps);
        let history = Rc::clone(&history);
        let base = base_path.clone();
        move || {
            let has_reasoning = reasoning.is_some();
            let has_steps = !steps.is_empty();
            let has_history = !history.is_empty();
            let reasoning = (*reasoning).clone();
            let steps = (*steps).clone();
            let history = (*history).clone();
            let mut body = view()
                .w_full()
                .p(px(12.0))
                .px(px(14.0))
                .flex_col()
                .gap(px(12.0))
                .rounded(px(14.0))
                .border_1()
                .border_color(tokens::line_soft())
                .bg(tokens::surface_2());
            if let Some(reasoning) = reasoning {
                body = body.child(
                    view()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            text(move || app.t("activity.thought"))
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .font_weight(FontWeight(750))
                                .letter_spacing(px(0.95))
                                .uppercase()
                                .text_color(tokens::text_faint()),
                        )
                        .child(
                            text(reasoning)
                                .text_size(px(12.5))
                                .line_height(px(21.0))
                                .text_color(tokens::text_muted())
                                .border_l(px(2.0))
                                .border_color(tokens::line_strong())
                                .pl(px(10.0)),
                        ),
                );
            }
            if !steps.is_empty() {
                let mut step_column = view().flex_col().gap(px(0.0));
                for (index, step) in steps.into_iter().enumerate() {
                    let row = ui::tool_step_row(app, controller, step, base.clone());
                    step_column = step_column.child(
                        view()
                            .when(index > 0, |v| {
                                v.border_t_1().border_color(tokens::line_soft())
                            })
                            .child(row),
                    );
                }
                body = body.child(
                    view()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            text(move || app.t("activity.steps"))
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .font_weight(FontWeight(750))
                                .letter_spacing(px(0.95))
                                .uppercase()
                                .text_color(tokens::text_faint()),
                        )
                        .child(step_column),
                );
            }
            if !history.is_empty() {
                let history_for_each = history;
                body = body.child(
                    view()
                        .flex_col()
                        .gap(px(0.0))
                        .child(
                            text(move || app.t("activity.permissions"))
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .font_weight(FontWeight(750))
                                .letter_spacing(px(0.95))
                                .uppercase()
                                .text_color(tokens::text_faint()),
                        )
                        .child(each(
                            move || history_for_each.clone(),
                            |record: &PermissionRecord| record.request_id.clone(),
                            move |record, index| {
                                permission_history_row(
                                    app,
                                    record.get_untracked(),
                                    index.get_untracked() == 0,
                                )
                            },
                        )),
                );
            }
            if !has_reasoning && !has_steps && !has_history {
                body = body.child(
                    text(move || app.t("activity.empty"))
                        .text_size(px(12.0))
                        .text_color(tokens::text_faint()),
                );
            }
            body.into_element()
        }
    }));

    panel.mb(px(9.0)).into_element()
}

/// The few task fields a reference card shows; projecting keeps full task
/// histories out of long-lived element closures.
#[derive(Clone, Debug, PartialEq)]
struct TaskReferenceCard {
    id: String,
    title: String,
    status: String,
    bot_name: String,
}

fn task_reference_cards(
    app: AppStore,
    controller: ChatController,
    task_ids: &[String],
) -> AnyElement {
    let tasks = app.with_data(|data| {
        task_ids
            .iter()
            .filter_map(|id| {
                let task = data.tasks.iter().find(|task| &task.id == id)?;
                let bot_name = data
                    .bots
                    .iter()
                    .find(|bot| bot.id == task.bot_id)
                    .map(|bot| bot.name.clone())
                    .unwrap_or_else(|| "Bot".to_string());
                Some(TaskReferenceCard {
                    id: task.id.clone(),
                    title: task.title.clone(),
                    status: task.status.clone(),
                    bot_name,
                })
            })
            .collect::<Vec<_>>()
    });
    view()
        .flex_col()
        .gap(px(6.0))
        .child(each(
            move || tasks.clone(),
            |row: &TaskReferenceCard| row.id.clone(),
            move |row, _| {
                let row = row.get_untracked();
                let status = match row.status.as_str() {
                    "done" => app.t("status.done"),
                    "review" => app.t("status.review"),
                    "error" => app.t("status.error"),
                    "cancelled" => app.t("status.cancelled"),
                    "queued" => app.t("status.queued"),
                    _ => app.t("status.running"),
                };
                let href = format!("nookmoor://task/{}", row.id);
                let title = row.title.clone();
                let bot_name = row.bot_name.clone();
                nsh_base::button()
                    .cursor_pointer()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .p(px(12.0))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(tokens::lime_line())
                    .bg(tokens::lime_soft())
                    .hover(|s| {
                        s.border_color(tokens::lime_strong_line())
                            .bg(tokens::lime_hover())
                    })
                    .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                    .accessibility_label(app.t_with("common.viewDetails", &[("title", &title)]))
                    .on_press(move || controller.open_link(&href))
                    .child(
                        view()
                            .size(px(30.0))
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded(px(9.0))
                            .bg(move || theme().card)
                            .child(
                                ui::icon(ChatIcon::Wrench, 15.0).text_color(tokens::lime_text()),
                            ),
                    )
                    .child(
                        view()
                            .flex_col()
                            .gap(px(1.0))
                            .min_w(px(0.0))
                            .child(
                                text(title)
                                    .text_size(px(12.5))
                                    .line_height(px(17.0))
                                    .font_weight(FontWeight(650))
                                    .number_of_lines(1)
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                text(format!("{bot_name} · {status}"))
                                    .text_size(px(11.0))
                                    .line_height(px(15.0))
                                    .number_of_lines(1)
                                    .text_color(tokens::text_muted()),
                            ),
                    )
                    .child(view().flex_1())
                    .child(ui::icon(ChatIcon::ChevronRight, 15.0).text_color(tokens::text_muted()))
                    .into_element()
            },
        ))
        .into_element()
}

/// Inline Bot/file mentions in the bubble are pressable text spans so the
/// native text view shows the pointing-hand cursor over the selectable text.
fn user_content(app: AppStore, controller: ChatController, content: String) -> AnyElement {
    let bots = app.with_data(|data| data.bots.clone());
    let segments = mention_segments(&content, &bots);
    let mut node = text("")
        .text_size(px(14.0))
        .line_height(px(24.0))
        .text_color(tokens::user_bubble_fg())
        .select_text();
    for segment in segments {
        match segment {
            MentionSegment::Text(text_value) => {
                node = node.child(text(text_value));
            }
            MentionSegment::Bot { item, .. } => {
                if let crate::features::mention::MentionItem::Bot { id, name, .. } = item {
                    let label = format!("@{name}");
                    let controller_for_press = controller;
                    node = node.child(
                        text(label)
                            .test_id("user-mention-token")
                            .cursor_pointer()
                            .on_press(move |event: &PressEvent| {
                                controller_for_press.show_bot_info(id.clone(), event.page_position);
                            })
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .bg(move || tokens::lime_300()().opacity(0.22))
                            .text_size(px(12.5))
                            .line_height(px(18.0))
                            .font_weight(FontWeight(700))
                            .text_color(tokens::lime_300()),
                    );
                }
            }
            MentionSegment::File { path, .. } => {
                let label = format!("@{path}");
                let controller_for_press = controller;
                let open_path = path.clone();
                node = node.child(
                    text(label)
                        .test_id("user-mention-token")
                        .cursor_pointer()
                        .on_press(move |_event: &PressEvent| {
                            controller_for_press.open_link(&open_path);
                        })
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .bg(move || tokens::lime_300()().opacity(0.22))
                        .text_size(px(12.5))
                        .line_height(px(18.0))
                        .font_weight(FontWeight(650))
                        .text_color(tokens::lime_300()),
                );
            }
        }
    }
    node.into_element()
}

fn thinking_badge(app: AppStore) -> AnyElement {
    view()
        .test_id("message-thinking-badge")
        .flex_none()
        .h(px(22.0))
        .px(px(8.0))
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .rounded_full()
        .border_1()
        .border_color(tokens::lime_line())
        .bg(tokens::lime_soft())
        .child(thinking_dots_colored())
        .child(
            text(move || app.t("chat.thinkingBadge"))
                .text_size(px(10.5))
                .line_height(px(14.0))
                .font_weight(FontWeight(650))
                .text_color(tokens::lime_text()),
        )
        .into_element()
}

fn thinking_dots_colored() -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(2.5))
        .child(view().size(px(4.0)).rounded_full().bg(tokens::lime_text()))
        .child(
            view()
                .size(px(4.0))
                .rounded_full()
                .bg(tokens::lime_text())
                .opacity(0.7),
        )
        .child(
            view()
                .size(px(4.0))
                .rounded_full()
                .bg(tokens::lime_text())
                .opacity(0.4),
        )
        .into_element()
}

/// A user message: right-aligned dark ink bubble with clickable mentions,
/// its attachments and a timestamp. Pending Bot messages carry a small
/// thinking tag at their bottom-left edge.
pub(crate) fn user_message_row(
    app: AppStore,
    controller: ChatController,
    message: ChatMessage,
    pending: bool,
) -> AnyElement {
    let attachments = message.attachments.clone().unwrap_or_default();
    let clock = format_clock(app.locale(), &message.created_at);
    let has_content = !message.content.is_empty();
    let mut bubble = view()
        .test_id("user-message-bubble")
        .max_w(relative(0.8))
        .min_w(px(0.0))
        .flex_col()
        .gap(px(8.0))
        .px(px(15.0))
        .py(px(11.0))
        .rounded(px(18.0))
        .rounded_br(px(6.0))
        .bg_linear(deg(160.0))
        .gradient_from(tokens::user_bubble_from())
        .gradient_to(tokens::user_bubble_to())
        .shadow_sm();
    if !attachments.is_empty() {
        bubble = bubble.child(attachment_row(app, controller, &attachments, true));
    }
    if has_content {
        bubble = bubble.child(user_content(app, controller, message.content.clone()));
    }
    let bubble_line = if pending {
        view()
            .w_full()
            .flex_row()
            .items_end()
            .justify_end()
            .gap(px(8.0))
            .child(thinking_badge(app))
            .child(bubble)
    } else {
        view()
            .w_full()
            .flex_row()
            .items_end()
            .justify_end()
            .child(bubble)
    };
    view()
        .w_full()
        .flex_col()
        .items_end()
        .gap(px(4.0))
        .child(bubble_line)
        .child(
            text(clock)
                .text_size(px(10.5))
                .line_height(px(14.0))
                .text_color(tokens::text_faint())
                .pr(px(4.0)),
        )
        .into_element()
}

fn quoted_reply_preview(
    app: AppStore,
    controller: ChatController,
    reply_to: &str,
) -> Option<String> {
    let target = controller.target();
    let mode = controller.mode();
    app.with_data(|data| {
        let messages: &[ChatMessage] = match mode {
            crate::features::chat::ChatMode::BotChat => data
                .bot_chats
                .get(&target.id)
                .map(|thread| thread.messages.as_slice())
                .unwrap_or(&[]),
            crate::features::chat::ChatMode::Conversation => data
                .conversations
                .iter()
                .find(|conversation| conversation.id == target.id)
                .map(|conversation| conversation.messages.as_slice())
                .unwrap_or(&[]),
            crate::features::chat::ChatMode::Task => data
                .tasks
                .iter()
                .find(|task| task.id == target.id)
                .map(|task| task.messages.as_slice())
                .unwrap_or(&[]),
        };
        let message = messages
            .iter()
            .find(|message| message.id == reply_to && message.role == "user")?;
        let text_value = message.content.trim().replace('\n', " ");
        if !text_value.is_empty() {
            return Some(crate::domain::format::truncate(&text_value, 120));
        }
        let names = message
            .attachments
            .as_ref()?
            .iter()
            .map(|attachment| attachment.name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        (!names.is_empty()).then_some(names)
    })
}

fn reply_quote(text_value: String) -> AnyElement {
    view()
        .test_id("assistant-reply-quote")
        .w_full()
        .mb(px(7.0))
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .pl(px(8.0))
        .pr(px(9.0))
        .py(px(5.0))
        // Only the right corners round; the left edge is a straight quote rule.
        .rounded_r(px(8.0))
        .border_l(px(2.0))
        .border_color(tokens::lime_line())
        .bg(tokens::sidebar_selected_overlay())
        .child(
            text(text_value)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(11.5))
                .line_height(px(16.0))
                .number_of_lines(1)
                .text_color(tokens::text_muted()),
        )
        .into_element()
}

/// One assistant row (persisted message or the live draft).
/// Task cards shown under a reply. Inside a task's detail view the
/// separate task card is omitted: the reply already lives inside a task
/// (and a self/delegated task link there is redundant); its inline link
/// still opens the target task.
pub(crate) fn visible_task_references(
    content: &str,
    mode: crate::features::chat::ChatMode,
    _current_id: &str,
) -> Vec<String> {
    if mode == crate::features::chat::ChatMode::Task {
        return Vec::new();
    }
    links::task_ids_in_markdown(content)
}

pub(crate) fn assistant_row(
    app: AppStore,
    controller: ChatController,
    key: String,
    mut item: AssistantContent,
    base_path: Option<String>,
) -> AnyElement {
    let bot_mode = controller.mode() == crate::features::chat::ChatMode::BotChat;
    if bot_mode {
        item.reasoning = None;
        item.steps.clear();
        item.permission_history.clear();
    }
    let task_references =
        visible_task_references(&item.content, controller.mode(), &controller.target().id);
    let bot = ctx_bot(app, controller);
    let bot_tags = bot.as_ref().map(|bot| bot.tags.clone()).unwrap_or_default();
    let accent = assistant_accent(app, controller, &item);
    let accent_key = tokens::normalize_accent(&accent);
    let header_name = bot
        .as_ref()
        .map(|bot| bot.name.clone())
        .or_else(|| item.agent_name.clone())
        .or_else(|| item.model_name.clone())
        .unwrap_or_else(|| "Assistant".to_string());
    let mut name_row = view()
        .w_full()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(6.0))
        .child(
            text(header_name.clone())
                .text_size(px(13.5))
                .line_height(px(18.0))
                .font_weight(FontWeight(750))
                .letter_spacing(px(-0.135))
                .text_color(tokens::heading()),
        );
    for tag in bot_tags {
        name_row = name_row.child(
            view()
                .h(px(18.0))
                .px(px(6.0))
                .flex_none()
                .flex_row()
                .items_center()
                .rounded(px(6.0))
                .border_1()
                .border_color(move || tokens::accent_solid(accent_key)().opacity(0.24))
                .bg(tokens::accent_bg(accent_key))
                .child(
                    text(format!("#{tag}"))
                        .text_size(px(9.5))
                        .line_height(px(13.0))
                        .font_weight(FontWeight(700))
                        .number_of_lines(1)
                        .text_color(tokens::accent_fg(accent_key)),
                ),
        );
    }
    let secondary_label = if bot_mode {
        item.model_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| {
                item.agent_name
                    .clone()
                    .filter(|name| !name.trim().is_empty())
            })
    } else {
        item.model_name
            .clone()
            .filter(|name| !name.trim().is_empty() && name != &header_name)
            .or_else(|| {
                item.agent_name
                    .clone()
                    .filter(|name| !name.trim().is_empty())
            })
    };
    let clock = item
        .created_at
        .as_deref()
        .filter(|at| !at.trim().is_empty())
        .map(|at| format_clock(app.locale(), at));
    let mut meta_row = view()
        .w_full()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(5.0));
    if let Some(label) = secondary_label {
        meta_row = meta_row.child(
            text(label)
                .text_size(px(10.5))
                .line_height(px(14.0))
                .font_weight(FontWeight(550))
                .text_color(tokens::text_muted()),
        );
        if clock.is_some() {
            meta_row = meta_row.child(
                view()
                    .size(px(3.0))
                    .rounded_full()
                    .bg(tokens::text_faint())
                    .opacity(0.55),
            );
        }
    }
    if let Some(clock) = clock {
        meta_row = meta_row.child(
            text(clock)
                .text_size(px(10.5))
                .line_height(px(14.0))
                .text_color(tokens::text_faint()),
        );
    }
    let header = view()
        .w_full()
        .flex_col()
        .gap(px(1.0))
        .mb(px(4.0))
        .child(name_row)
        .child(meta_row);

    let has_text = !item.content.trim().is_empty();
    let reply_preview = if bot_mode {
        item.reply_to
            .as_deref()
            .and_then(|reply_to| quoted_reply_preview(app, controller, reply_to))
    } else {
        None
    };
    let mut body = view().flex_1().min_w(px(0.0)).flex_col().child(header);
    if let Some(preview) = reply_preview {
        body = body.child(reply_quote(preview));
    }
    let activity = ActivityView {
        streaming: item.streaming,
        phase: item.phase.clone(),
        reasoning: item.reasoning.take(),
        steps: std::mem::take(&mut item.steps),
        permission_history: std::mem::take(&mut item.permission_history),
    };
    body = body.child(activity_panel(
        app,
        controller,
        &key,
        activity,
        base_path.clone(),
    ));
    if let Some(permission) = item.permission.clone() {
        body = body.child(ui::permission_card(app, controller, permission));
    }
    if let Some(error) = item.error.clone() {
        let detail = crate::state::i18n::error_message(app.locale(), &error);
        body = body.child(
            view()
                .flex_row()
                .items_start()
                .gap(px(9.0))
                .mt(px(10.0))
                .p(px(11.0))
                .px(px(13.0))
                .rounded(px(13.0))
                .border_1()
                .border_color(tokens::danger_line())
                .bg(tokens::danger_bg())
                .text_color(tokens::danger_strong())
                .child(
                    ui::icon(ChatIcon::Alert, 16.0)
                        .text_color(tokens::danger())
                        .mt(px(2.0)),
                )
                .child(
                    view()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text(move || app.t("chat.error"))
                                .text_size(px(12.5))
                                .line_height(px(17.0))
                                .font_weight(FontWeight(750))
                                .text_color(tokens::danger_strong()),
                        )
                        .child(
                            text(detail)
                                .text_size(px(12.5))
                                .line_height(px(19.0))
                                .text_color(tokens::danger_strong()),
                        ),
                ),
        );
    }
    if has_text {
        body = body.child(view().w_full().child(markdown_view(
            app,
            controller,
            item.content.clone(),
            item.streaming,
            base_path.clone(),
            !item.streaming,
        )));
    }
    if !task_references.is_empty() {
        body = body.child(view().mt(px(10.0)).child(task_reference_cards(
            app,
            controller,
            &task_references,
        )));
    }
    let status = item.status.clone().unwrap_or_default();
    if status == "cancelled" {
        body = body.child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .mt(px(8.0))
                .child(view().size(px(6.0)).rounded_full().bg(tokens::text_faint()))
                .child(
                    text(move || app.t("chat.stopped"))
                        .text_size(px(11.5))
                        .font_weight(FontWeight(550))
                        .text_color(tokens::text_faint()),
                ),
        );
    }
    if !item.streaming && has_text && status != "error" {
        let key_for_copy = key.clone();
        let key_for_label = key.clone();
        let key_for_icon = key.clone();
        let content = item.content.clone();
        let duration = format_duration(item.duration_ms);
        let tokens_text = logic::format_tokens(item.usage.as_ref());
        let show_duration = !duration.is_empty();
        let show_tokens = tokens_text.is_some();
        let mut actions = view()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .mt(px(2.0))
            .min_h(px(22.0))
            .opacity(0.78)
            .child(
                nsh_base::button()
                    .cursor_pointer()
                    .size(px(22.0))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.0))
                    .text_color(move || {
                        if controller
                            .copied_id
                            .with(|id| id.as_deref() == Some(key_for_icon.as_str()))
                        {
                            tokens::lime_text()()
                        } else {
                            tokens::text_faint()()
                        }
                    })
                    .hover(|s| {
                        s.bg(move || theme().foreground.opacity(0.06))
                            .text_color(move || theme().foreground)
                    })
                    .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                    .accessibility_label(move || {
                        Some(SharedString::from(
                            app.t(
                                if controller
                                    .copied_id
                                    .with(|id| id.as_deref() == Some(key_for_label.as_str()))
                                {
                                    "common.copied"
                                } else {
                                    "chat.copyReply"
                                },
                            ),
                        ))
                    })
                    .on_press(move || {
                        controller.copy_reply(&key_for_copy, &content);
                    })
                    .child({
                        let is_copied = controller
                            .copied_id
                            .with(|id| id.as_deref() == Some(key.as_str()));
                        ui::icon(
                            if is_copied {
                                ChatIcon::Check
                            } else {
                                ChatIcon::Copy
                            },
                            14.0,
                        )
                    }),
            );
        if show_duration {
            actions = actions.child(
                text(duration)
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(tokens::text_faint()),
            );
        }
        if show_duration && show_tokens {
            actions = actions.child(
                view()
                    .size(px(3.0))
                    .rounded_full()
                    .bg(tokens::text_faint())
                    .opacity(0.45),
            );
        }
        if let Some(tokens_text) = tokens_text {
            actions = actions.child(
                text(tokens_text)
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(tokens::text_faint()),
            );
        }
        body = body.child(actions);
    }

    view()
        .w_full()
        .flex_row()
        .items_start()
        .gap(px(12.0))
        .child(match bot.as_ref() {
            Some(bot) => {
                let bot_accent = tokens::normalize_accent(&bot.accent);
                let avatar = if bot.avatar.trim().is_empty() {
                    "🤖".to_string()
                } else {
                    bot.avatar.clone()
                };
                view()
                    .size(px(32.0))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(11.0))
                    .bg(tokens::accent_bg(bot_accent))
                    .child(
                        text(avatar)
                            .text_size(px(16.0))
                            .line_height(px(20.0))
                            .text_color(tokens::accent_fg(bot_accent)),
                    )
                    .into_element()
            }
            None => view()
                .size(px(32.0))
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(11.0))
                .bg(tokens::accent_bg(accent_key))
                .text_color(tokens::accent_fg(accent_key))
                .child(ui::icon(ChatIcon::Sparkles, 15.0))
                .into_element(),
        })
        .child(body)
        .into_element()
}

/* --------------------------- bot pending placeholder ---------------------- */

/// The Bot placeholder shown while one or more sent questions are queued
/// or being answered: a status pill plus a one-line quote of each pending
/// question, so multiple sends stay distinguishable.
pub(crate) fn bot_pending_row(
    app: AppStore,
    controller: ChatController,
    pending: Vec<logic::PendingBotMessage>,
    draft_permission: Option<PermissionRequestInfo>,
) -> AnyElement {
    if pending.is_empty() && draft_permission.is_none() {
        return view().into_element();
    }
    let bot = ctx_bot(app, controller);
    let accent = bot
        .as_ref()
        .map(|bot| tokens::normalize_accent(&bot.accent).to_string())
        .unwrap_or_else(|| "lime".to_string());
    let accent_key = tokens::normalize_accent(&accent);
    let avatar = bot
        .as_ref()
        .map(|bot| {
            if bot.avatar.trim().is_empty() {
                "🤖".to_string()
            } else {
                bot.avatar.clone()
            }
        })
        .unwrap_or_else(|| "🤖".to_string());
    let bot_name = bot
        .as_ref()
        .map(|bot| bot.name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "Bot".to_string());
    let count = pending.len().max(1);
    let status_label = app.t_with("chat.thinkingCount", &[("count", &count.to_string())]);
    let mut name_row = view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(6.0))
        .child(
            text(bot_name)
                .text_size(px(13.5))
                .line_height(px(18.0))
                .font_weight(FontWeight(750))
                .text_color(tokens::heading()),
        );
    for tag in bot.as_ref().map(|bot| bot.tags.clone()).unwrap_or_default() {
        name_row = name_row.child(
            view()
                .h(px(18.0))
                .px(px(6.0))
                .flex_none()
                .flex_row()
                .items_center()
                .rounded(px(6.0))
                .border_1()
                .border_color(move || tokens::accent_solid(accent_key)().opacity(0.24))
                .bg(tokens::accent_bg(accent_key))
                .child(
                    text(format!("#{tag}"))
                        .text_size(px(9.5))
                        .line_height(px(13.0))
                        .font_weight(FontWeight(700))
                        .text_color(tokens::accent_fg(accent_key)),
                ),
        );
    }
    let mut body = view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .gap(px(6.0))
        .child(name_row)
        .child(
            view()
                .test_id("bot-pending-placeholder")
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .self_start()
                .h(px(30.0))
                .px(px(10.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(tokens::lime_line())
                .bg(tokens::lime_100())
                .text_color(tokens::lime_text())
                .child(activity_bars())
                .child(
                    text(status_label)
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .font_weight(FontWeight(600)),
                ),
        );
    if !pending.is_empty() {
        let mut list = view().w_full().flex_col().gap(px(4.0));
        for message in pending {
            let preview = message.preview;
            if preview.is_empty() {
                continue;
            }
            list = list.child(
                view()
                    .test_id("bot-pending-item")
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(7.0))
                    .pl(px(8.0))
                    .pr(px(9.0))
                    .py(px(4.0))
                    .rounded(px(8.0))
                    .border_l(px(2.0))
                    .border_color(tokens::lime_line())
                    .bg(tokens::sidebar_selected_overlay())
                    .child(
                        text(preview)
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(11.5))
                            .line_height(px(16.0))
                            .number_of_lines(1)
                            .text_color(tokens::text_muted()),
                    ),
            );
        }
        body = body.child(list);
    }
    if let Some(permission) = draft_permission {
        body = body.child(ui::permission_card(app, controller, permission));
    }
    view()
        .w_full()
        .flex_row()
        .items_start()
        .gap(px(12.0))
        .child(
            view()
                .size(px(32.0))
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(11.0))
                .bg(tokens::accent_bg(accent_key))
                .child(
                    text(avatar)
                        .text_size(px(16.0))
                        .line_height(px(20.0))
                        .text_color(tokens::accent_fg(accent_key)),
                ),
        )
        .child(body)
        .into_element()
}

/* ------------------------------- bot info popup --------------------------- */

pub(crate) fn mention_info_overlay(app: AppStore, controller: ChatController) -> AnyElement {
    let Some(info) = controller.mention_info.get() else {
        return view().into_element();
    };
    let Some(bot) =
        app.with_data(|data| data.bots.iter().find(|bot| bot.id == info.bot_id).cloned())
    else {
        return view().into_element();
    };
    let accent_key = tokens::normalize_accent(&bot.accent);
    let avatar = if bot.avatar.trim().is_empty() {
        "🤖".to_string()
    } else {
        bot.avatar.clone()
    };
    let model_name = app.with_data(|data| {
        data.profiles
            .iter()
            .find(|profile| profile.id == bot.model_id)
            .map(|profile| profile.name.clone())
            .unwrap_or_else(|| bot.model_id.clone())
    });
    let detail_row = |label: String, value: String| -> AnyElement {
        view()
            .w_full()
            .flex_row()
            .items_start()
            .gap(px(8.0))
            .child(
                text(label)
                    .w(px(82.0))
                    .flex_none()
                    .text_size(px(10.5))
                    .line_height(px(16.0))
                    .font_weight(FontWeight(650))
                    .text_color(tokens::text_faint()),
            )
            .child(
                text(value)
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .text_color(tokens::text_2()),
            )
            .into_element()
    };
    let mut card = view()
        .test_id("mention-info-panel")
        .w(px(300.0))
        .p(px(12.0))
        .flex_col()
        .gap(px(8.0))
        .rounded(px(14.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().popover)
        .shadow_lg()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(9.0))
                .child(
                    view()
                        .size(px(32.0))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.0))
                        .bg(tokens::accent_bg(accent_key))
                        .child(
                            text(avatar)
                                .text_size(px(16.0))
                                .line_height(px(20.0))
                                .text_color(tokens::accent_fg(accent_key)),
                        ),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(1.0))
                        .child(
                            text(bot.name.clone())
                                .text_size(px(13.5))
                                .line_height(px(18.0))
                                .font_weight(FontWeight(750))
                                .text_color(tokens::heading()),
                        )
                        .child(
                            text(if bot.role.trim().is_empty() {
                                app.t("mention.botInfo")
                            } else {
                                bot.role.clone()
                            })
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .text_color(tokens::text_muted()),
                        ),
                ),
        );
    if !bot.tags.is_empty() {
        let mut tag_row = view().flex_row().flex_wrap().gap(px(4.0));
        for tag in &bot.tags {
            tag_row = tag_row.child(
                view()
                    .h(px(20.0))
                    .px(px(6.0))
                    .flex_row()
                    .items_center()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(move || tokens::accent_solid(accent_key)().opacity(0.24))
                    .bg(tokens::accent_bg(accent_key))
                    .child(
                        text(format!("#{tag}"))
                            .text_size(px(10.0))
                            .line_height(px(13.0))
                            .font_weight(FontWeight(650))
                            .text_color(tokens::accent_fg(accent_key)),
                    ),
            );
        }
        card = card.child(tag_row);
    }
    card = card
        .child(detail_row(app.t("mention.botId"), bot.id.clone()))
        .child(detail_row(
            app.t("mention.botRole"),
            if bot.role.trim().is_empty() {
                "—".to_string()
            } else {
                bot.role.clone()
            },
        ))
        .child(detail_row(
            app.t("mention.botModel"),
            if model_name.trim().is_empty() {
                "—".to_string()
            } else {
                model_name
            },
        ))
        .child(detail_row(
            app.t("mention.botPath"),
            crate::domain::format::shorten_path(&bot.project_path),
        ));
    let anchor = info.anchor;
    overlay()
        .anchor_to(move || OverlayAnchor::Bounds(anchor))
        .placement(Placement::Bottom)
        .align(Align::End)
        .offset(px(6.0))
        .margin(px(12.0))
        .on_press_outside(move |_: &Point<Points>| controller.dismiss_bot_info())
        .child(card)
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::chat::ChatMode;

    #[test]
    fn hides_task_cards_inside_a_task_view_but_keeps_chat_links() {
        let content =
            "完成：[任务](nookmoor://task/task_self) 与 [另一个](nookmoor://task/task_other)";
        assert!(visible_task_references(content, ChatMode::Task, "task_self").is_empty());
        assert!(visible_task_references(content, ChatMode::Task, "task_other").is_empty());
        assert_eq!(
            visible_task_references(content, ChatMode::BotChat, "task_self"),
            vec!["task_self".to_string(), "task_other".to_string()]
        );
        assert_eq!(
            visible_task_references(content, ChatMode::Conversation, "task_self").len(),
            2
        );
    }
}
