//! The task board: status filters, tag filter, the virtualized card grid and
//! the new-task composer, plus every card action (stop/complete/retry/
//! delete/append/tags) routed through `AppStore` and `UiStore`.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use nookmoor_core::models::{AcpTarget, AppData, Attachment, Task, TaskTag, TaskTagType};
use nookmoor_core::{Core, CreateTaskInput};
use nsh_base::theme;
use nsh_core::prelude::*;
use serde_json::{json, Value};

use crate::domain::format::truncate;
use crate::domain::mentions::{apply_bot_mention_selection, apply_mention_selection};
use crate::domain::task_acp::{active_task_turn_token, task_progress};
use crate::domain::task_filters::{task_matches_filter, TaskFilterKey, TASK_FILTERS};
use crate::domain::task_logic::{effective_task_status, is_active_task_status, stop_is_current};
use crate::domain::task_tags::{normalize_task_tags, task_matches_tags, toggle_task_tag};
use crate::domain::usage::{
    flatten_quota_meters, format_quota_reset, format_remaining_percent, meter_percent,
    meter_remaining_percent, quota_meter_label, quota_meter_tone, QuotaTone,
};
use crate::features::chat::picker::{ModelPicker, PickerSource};
use crate::features::chat::ui::{model_selector, TASK_BOARD_MODEL_IDS};
use crate::features::chat::{infer_edit_caret, logic as chat_logic};
use crate::features::mention::{mention_panel, MentionItem, MentionState};
use crate::state::ui::{ConfirmRequest, ConfirmTone, LocalizedText};
use crate::state::{AppStore, UiStore};
use crate::ui::controls::{self, ButtonVariant};
use crate::ui::theme as tokens;

use super::card::{task_card, CardData, CardHandlers};
use super::logic::{self, BoardSnapshot};
use super::tags::{
    editor_row_from_tag, filter_selected_chip, full_tag_chip, interactive_tag_full, label_face,
    removable_tag_chip, tag_editor_dialog, tag_face, tag_value_text, EditorRow, EditorTarget,
    TagEditorRequest,
};
use super::ui::{form_modal_head, icon, merge, scrim, tinted, TaskIcon};

static NEXT_BOARD_ID: AtomicU64 = AtomicU64::new(1);

/// Page-local board state. Everything here is temporary UI state owned by
/// the page; list-cell state is keyed by task id, never by cell.
#[derive(Clone)]
pub(crate) struct BoardState {
    app: AppStore,
    ui: UiStore,
    bot_id: String,
    filter: Signal<TaskFilterKey>,
    selected_tags: Signal<Vec<TaskTag>>,
    tag_filter_open: Signal<bool>,
    tag_filter_label: Signal<Option<String>>,
    tag_overrides: Signal<HashMap<String, Vec<TaskTag>>>,
    saving_tags: Signal<HashSet<String>>,
    composer_text: Signal<String>,
    composer_caret: Signal<(u32, u32)>,
    composer_caret_place: Signal<Option<(u32, u32)>>,
    composer_prev: Signal<String>,
    composer_composing: Signal<bool>,
    composer_tags: Signal<Vec<TaskTag>>,
    composer_attachments: Signal<Vec<Attachment>>,
    composer_preparing: Signal<u32>,
    composer_sending: Signal<bool>,
    mention: MentionState,
    model_picker: ModelPicker,
    editor: Signal<Option<TagEditorRequest>>,
    editor_rows: Signal<Vec<EditorRow>>,
    editor_errors: Signal<bool>,
    next_row_id: Rc<Cell<u64>>,
    tag_list_for: Signal<Option<String>>,
    now: Signal<u64>,
    window_width: Signal<f32>,
    overlay_owner: u64,
}

fn now_ms() -> u64 {
    chrono::Utc::now().timestamp_millis().max(0) as u64
}

/// Run core work and see the result (both arms) in the callback. Unlike
/// `run_snapshot`/`run_void`, the error arm reaches `then`, which the tag
/// persistence and cancel flows need to roll back optimistic state.
pub(crate) fn run_result<T, F, Fut>(
    app: &AppStore,
    work: F,
    then: impl FnOnce(AppStore, Result<T, String>) + 'static,
) where
    T: 'static,
    F: FnOnce(Core) -> Fut + 'static,
    Fut: Future<Output = Result<T, String>> + 'static,
{
    app.run_then(
        move |core| async move { Ok::<Result<T, String>, String>(work(core).await) },
        then,
    );
}

fn task_target(task_id: &str) -> AcpTarget {
    AcpTarget {
        kind: "task".into(),
        id: task_id.to_string(),
    }
}

pub fn task_board(app: AppStore, ui: UiStore, bot_id: String) -> AnyElement {
    let model_picker = ModelPicker::new(
        app,
        PickerSource::Bot {
            bot_id: bot_id.clone(),
        },
    );
    model_picker.watch();
    model_picker.start_periodic_refresh();
    let state = BoardState {
        app,
        ui,
        bot_id: bot_id.clone(),
        filter: signal(TaskFilterKey::Unfinished),
        selected_tags: signal(Vec::new()),
        tag_filter_open: signal(false),
        tag_filter_label: signal(None),
        tag_overrides: signal(HashMap::new()),
        saving_tags: signal(HashSet::new()),
        composer_text: signal(String::new()),
        composer_caret: signal((0, 0)),
        composer_caret_place: signal(None),
        composer_prev: signal(String::new()),
        composer_composing: signal(false),
        composer_tags: signal(Vec::new()),
        composer_attachments: signal(Vec::new()),
        composer_preparing: signal(0u32),
        composer_sending: signal(false),
        mention: MentionState::new(),
        model_picker,
        editor: signal(None),
        editor_rows: signal(Vec::new()),
        editor_errors: signal(false),
        next_row_id: Rc::new(Cell::new(0)),
        tag_list_for: signal(None),
        now: signal(now_ms()),
        window_width: signal(
            nsh_core::element::desktop::current_window()
                .state()
                .map(|state| state.bounds.size.width.0)
                .unwrap_or(1320.0),
        ),
        overlay_owner: NEXT_BOARD_ID.fetch_add(1, Ordering::Relaxed),
    };

    cleanup({
        let ui = state.ui;
        let owner = state.overlay_owner;
        move || ui.clear_page_overlay(owner)
    });

    // Relative times and live durations tick; the Spawned handle dies with
    // the page's owner when the route changes.
    let _tick = set_interval(Duration::from_secs(30), move || {
        state.now.set(now_ms());
    });
    let window = nsh_core::element::desktop::current_window();
    window.on_bounds_change({
        let width = state.window_width;
        move |bounds: Bounds<Points>| width.set(bounds.size.width.0)
    });

    let snapshot = computed({
        let state = state.clone();
        move || -> BoardSnapshot {
            let tasks = effective_tasks(&state);
            let selected = selected_tags(&state);
            logic::board_snapshot(tasks, &selected).0
        }
    });

    let columns = computed({
        let state = state.clone();
        move || {
            let width = state.window_width.get();
            let sidebar = tokens::sidebar_width()().0;
            let available = (width - sidebar - 56.0).max(240.0);
            ((available + 14.0) / 364.0).floor().max(1.0) as u32
        }
    });

    let cards = computed({
        let state = state.clone();
        move || {
            let snapshot = snapshot.get();
            let filter = state.filter.get();
            let overrides = state.tag_overrides.get();
            let width = card_width(&state);
            snapshot
                .tasks
                .iter()
                .filter(|task| task_matches_filter(&task.status, filter))
                .map(|task| {
                    let target = task_target(&task.id);
                    let draft = state.app.draft(&target);
                    let status = task.status.clone();
                    let progress = task_progress(task, &status, draft.as_ref());
                    let tags = overrides
                        .get(&task.id)
                        .cloned()
                        .unwrap_or_else(|| task.tags.clone());
                    CardData {
                        task: task.clone(),
                        tags,
                        model_name: model_name(&state, task),
                        status,
                        draft,
                        progress,
                        card_width: width,
                    }
                })
                .collect()
        }
    });

    view()
        .key(format!("task-board-{bot_id}"))
        .test_id("task-board")
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .flex_col()
        .child(filter_bar(app, &state, snapshot))
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .flex_col()
                .px(px(28.0))
                .pt(px(4.0))
                .pb(px(16.0))
                .child(card_list(app, state.clone(), cards, columns)),
        )
        .child(composer(app, state.clone()))
        .child(editor_host(app, state.clone()))
        .child(tag_list_host(app, state.clone()))
        .into_element()
}

fn card_width(state: &BoardState) -> f32 {
    let width = state.window_width.get();
    let sidebar = tokens::sidebar_width()().0;
    let available = (width - sidebar - 56.0).max(240.0);
    let cols = ((available + 14.0) / 364.0).floor().max(1.0);
    (available - (cols - 1.0) * 14.0) / cols
}

fn with_data<R>(app: AppStore, read: impl FnOnce(&AppData) -> R) -> R {
    app.with_data(read)
}

/// Board cards and progress only need task metadata and step titles/statuses,
/// never persisted chat messages or raw tool payloads. Projecting avoids
/// retaining full history copies in the board's memoized snapshots.
fn board_task_summary(task: &Task) -> Task {
    let mut summary = task.clone();
    summary.messages = Vec::new();
    summary.attachments = Vec::new();
    summary.permission_history = Vec::new();
    summary.subagents = Vec::new();
    summary.meta = None;
    summary.usage = None;
    summary.session_id = None;
    summary.undelivered_user_message_id = None;
    for step in &mut summary.steps {
        step.raw_input = None;
        step.raw_output = None;
        step.content = None;
        step.locations = None;
    }
    summary
}

fn effective_tasks(state: &BoardState) -> Vec<Task> {
    with_data(state.app, |data| {
        let mut tasks: Vec<Task> = data
            .tasks
            .iter()
            .filter(|task| task.bot_id == state.bot_id)
            .map(board_task_summary)
            .collect();
        tasks.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        for task in &mut tasks {
            let target = task_target(&task.id);
            let draft = state.app.draft(&target);
            task.status = effective_task_status(task, draft.as_ref());
        }
        tasks
    })
}

fn available_tags(state: &BoardState) -> Vec<TaskTag> {
    with_data(state.app, |data| {
        crate::domain::task_tags::collect_task_tags(
            data.tasks
                .iter()
                .filter(|task| task.bot_id == state.bot_id)
                .map(|task| task.tags.as_slice()),
        )
    })
}

fn selected_tags(state: &BoardState) -> Vec<TaskTag> {
    let selected = state.selected_tags.get();
    crate::domain::task_tags::prune_task_tags(&selected, &available_tags(state))
}

fn model_name(state: &BoardState, task: &Task) -> String {
    with_data(state.app, |data| {
        data.profiles
            .iter()
            .find(|profile| profile.id == task.model_id)
            .map(|profile| profile.name.clone())
            .or_else(|| task.agent_name.clone())
            .unwrap_or_else(|| "ACP Agent".to_string())
    })
}

/* ------------------------------- filter bar -------------------------------- */

fn filter_bar(
    app: AppStore,
    state: &BoardState,
    snapshot: Memo<BoardSnapshot>,
) -> impl IntoElement {
    let current = state.filter;
    let active_bg = merge(tokens::ink_900()(), tokens::lime_hover()());
    let active_fg = merge(tokens::on_fill()(), tokens::lime_300()());
    let active_line = merge(AdaptiveColor::TRANSPARENT, tokens::lime_line()());
    let hover_bg = merge(tokens::panel_hover()(), tokens::hover_bg()());
    let active_count_bg = tinted(tokens::sidebar_foreground()(), 0.17, 0.17);
    view()
        .flex_none()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .px(px(28.0))
        .pt(px(12.0))
        .pb(px(12.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap(px(3.0))
                .child(each(
                    move || TASK_FILTERS.to_vec(),
                    |filter: &TaskFilterKey| *filter,
                    move |filter, _| {
                        let filter = filter.get_untracked();
                        let selected = move || current.get() == filter;
                        let count = move || {
                            snapshot
                                .with(|s| s.counts.get(&filter).copied().unwrap_or(0))
                                .to_string()
                        };
                        nsh_base::button()
                            .cursor_pointer()
                            .accessibility_label(move || {
                                Some(SharedString::from(app.t(filter.label_key())))
                            })
                            .test_id(match filter {
                                TaskFilterKey::Unfinished => "task-filter-unfinished",
                                TaskFilterKey::Active => "task-filter-active",
                                TaskFilterKey::Approval => "task-filter-approval",
                                TaskFilterKey::Done => "task-filter-done",
                                TaskFilterKey::Error => "task-filter-error",
                            })
                            .selected(selected)
                            .on_press(move || current.set(filter))
                            .flex_row()
                            .h(px(32.0))
                            .px(px(11.0))
                            .items_center()
                            .gap(px(6.0))
                            .rounded(px(10.0))
                            .border_1()
                            .border_color(move || {
                                if selected() {
                                    active_line
                                } else {
                                    AdaptiveColor::TRANSPARENT
                                }
                            })
                            .bg(move || {
                                if selected() {
                                    active_bg
                                } else {
                                    AdaptiveColor::TRANSPARENT
                                }
                            })
                            .hover(move |s| {
                                s.bg(move || if selected() { active_bg } else { hover_bg })
                            })
                            .focus_visible(|s| {
                                s.outline(px(2.0)).outline_color(move || theme().ring)
                            })
                            .child(
                                text(move || app.t(filter.label_key()))
                                    .text_size(px(12.5))
                                    .line_height(px(17.0))
                                    .font_weight(FontWeight(650))
                                    .text_color(move || {
                                        if selected() {
                                            active_fg
                                        } else {
                                            tokens::text_muted()()
                                        }
                                    }),
                            )
                            .child(
                                view()
                                    .h(px(17.0))
                                    .min_w(px(17.0))
                                    .px(px(5.0))
                                    .flex_row()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .bg(move || {
                                        if selected() {
                                            active_count_bg
                                        } else {
                                            tokens::paper_2()()
                                        }
                                    })
                                    .opacity(move || if selected() { 1.0 } else { 0.72_f32 })
                                    .child(
                                        text(count)
                                            .text_size(px(10.5))
                                            .line_height(px(12.0))
                                            .font_weight(FontWeight(700))
                                            .text_color(move || {
                                                if selected() {
                                                    active_fg
                                                } else {
                                                    tokens::text_muted()()
                                                }
                                            }),
                                    ),
                            )
                    },
                )),
        )
        .child(tag_filter_group(app, state.clone(), snapshot))
}

fn tag_filter_group(
    app: AppStore,
    state: BoardState,
    snapshot: Memo<BoardSnapshot>,
) -> impl IntoElement {
    let chip_state = state.clone();
    let selected_chips = each(
        {
            let state = state.clone();
            move || {
                let mut selected = selected_tags(&state);
                selected.reverse();
                selected
            }
        },
        |tag: &TaskTag| crate::domain::task_tags::task_tag_key(tag),
        move |tag, _| {
            let tag = tag.get_untracked();
            let key = crate::domain::task_tags::task_tag_key(&tag);
            let state = chip_state.clone();
            filter_selected_chip(app, &tag, move || {
                state.selected_tags.update(|selected| {
                    selected.retain(|item| crate::domain::task_tags::task_tag_key(item) != key);
                });
            })
        },
    );
    let has_selected = computed({
        let state = state.clone();
        move || !selected_tags(&state).is_empty()
    });
    let trigger_state = state.clone();
    let trigger = nsh_base::button()
        .cursor_pointer()
        .test_id("task-tag-filter")
        .accessibility_label(app.t("task.filterTags"))
        .flex_none()
        .h(px(32.0))
        .px(px(9.0))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(move || {
            if has_selected.get() {
                tokens::lime_line()()
            } else {
                theme().border
            }
        })
        .bg(move || {
            if has_selected.get() {
                tokens::lime_soft()()
            } else {
                theme().popover
            }
        })
        .text_color(move || {
            if has_selected.get() {
                tokens::lime_text()()
            } else {
                theme().foreground
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if has_selected.get() {
                    tokens::lime_hover()()
                } else {
                    tokens::panel_hover()()
                }
            })
            .border_color(move || {
                if has_selected.get() {
                    tokens::lime_line()()
                } else {
                    tokens::line_strong()()
                }
            })
        })
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .child(icon(TaskIcon::Filter, 14.0))
        .child(
            text(move || app.t("task.filterTags"))
                .text_size(px(12.5))
                .line_height(px(17.0))
                .font_weight(FontWeight(650)),
        );

    let panel_state = state.clone();
    let filter_popover = nsh_base::popover()
        .open(move || panel_state.tag_filter_open.get())
        .on_open_change(move |event: &nsh_base::PopoverEvent| {
            if let nsh_base::PopoverEvent::OpenChange(open, _) = event {
                trigger_state.tag_filter_open.set(*open);
                if *open {
                    trigger_state.tag_filter_label.set(None);
                }
            }
        })
        .placement(Placement::Bottom)
        .align(Align::End)
        .offset(px(8.0))
        .margin(px(12.0))
        .trigger(trigger)
        .child(tag_filter_panel(app, state, snapshot))
        .into_element();

    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(4.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(4.0))
                .overflow_hidden()
                .child(selected_chips),
        )
        .child(filter_popover)
}

/// In-app tag filter panel: first pick a label, then pick one or more values.
fn tag_filter_panel(
    app: AppStore,
    state: BoardState,
    snapshot: Memo<BoardSnapshot>,
) -> impl IntoElement {
    let footer_state = state.clone();
    let footer_visible_state = state.clone();
    let step_state = state.clone();
    view()
        .test_id("tag-filter-panel")
        .w(px(304.0))
        .flex_col()
        .rounded(px(16.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().popover)
        .shadow_lg()
        .overflow_hidden()
        .child(dynamic(move || {
            let snapshot = snapshot.get();
            let selected = selected_tags(&step_state);
            match step_state.tag_filter_label.get() {
                Some(label) => {
                    tag_filter_values(app, step_state.clone(), snapshot, selected, label)
                        .into_element()
                }
                None => {
                    tag_filter_labels(app, step_state.clone(), snapshot, selected).into_element()
                }
            }
        }))
        .child(when(
            move || !selected_tags(&footer_visible_state).is_empty(),
            move || {
                let clear_state = footer_state.clone();
                view()
                    .flex_none()
                    .border_t_1()
                    .border_color(tokens::line_soft())
                    .p(px(6.0))
                    .child(
                        nsh_base::button()
                            .cursor_pointer()
                            .test_id("tag-filter-clear")
                            .accessibility_label(app.t("task.clearTagFilters"))
                            .on_press(move || clear_state.selected_tags.set(Vec::new()))
                            .w_full()
                            .h(px(32.0))
                            .px(px(9.0))
                            .flex_row()
                            .items_center()
                            .gap(px(7.0))
                            .rounded(px(9.0))
                            .text_color(tokens::text_muted())
                            .hover(|s| s.bg(tokens::surface_2()).text_color(tokens::heading()))
                            .focus_visible(|s| {
                                s.outline(px(2.0)).outline_color(move || theme().ring)
                            })
                            .child(icon(TaskIcon::X, 13.0))
                            .child(
                                text(move || app.t("task.clearTagFilters"))
                                    .text_size(px(12.0))
                                    .line_height(px(16.0))
                                    .font_weight(FontWeight(650)),
                            ),
                    )
                    .into_element()
            },
        ))
}

fn tag_filter_labels(
    app: AppStore,
    state: BoardState,
    snapshot: BoardSnapshot,
    selected: Vec<TaskTag>,
) -> impl IntoElement {
    let groups = logic::group_tags_by_label(&snapshot.available_tags);
    let mut rows = view().flex_col().gap(px(1.0)).p(px(6.0));
    if groups.is_empty() {
        rows = rows.child(
            view().px(px(10.0)).py(px(16.0)).child(
                text(move || app.t("task.tagsFilterEmpty"))
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .text_color(tokens::text_muted()),
            ),
        );
    }
    for (label, tags) in groups {
        let selected_count = selected.iter().filter(|tag| tag.label == label).count();
        let preview = tags
            .iter()
            .take(2)
            .map(|tag| tag_value_text(app, tag))
            .collect::<Vec<_>>()
            .join(" · ");
        let preview = if tags.len() > 2 {
            format!("{preview} …")
        } else {
            preview
        };
        let row_state = state.clone();
        let click_label = label.clone();
        let aria_label = label.clone();
        let face = label_face(&label);
        rows = rows.child(
            nsh_base::button()
                .cursor_pointer()
                .test_id("tag-filter-label")
                .accessibility_label(aria_label)
                .on_press(move || row_state.tag_filter_label.set(Some(click_label.clone())))
                .w_full()
                .min_h(px(46.0))
                .px(px(8.0))
                .py(px(6.0))
                .flex_row()
                .items_center()
                .gap(px(9.0))
                .rounded(px(10.0))
                .text_left()
                .hover(|s| s.bg(tokens::surface_2()))
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .child(
                    view()
                        .size(px(28.0))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(face.line)
                        .bg(face.label_bg)
                        .text_color(face.label_fg)
                        .child(icon(TaskIcon::Tag, 14.0)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(1.0))
                        .child(
                            text(label)
                                .text_size(px(13.0))
                                .line_height(px(18.0))
                                .font_weight(FontWeight(700))
                                .number_of_lines(1)
                                .text_color(face.label_fg),
                        )
                        .child(
                            text(preview)
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .font_weight(FontWeight(500))
                                .number_of_lines(1)
                                .text_color(tokens::text_faint()),
                        ),
                )
                .child(when(selected_count > 0, move || {
                    view()
                        .flex_none()
                        .min_w(px(18.0))
                        .h(px(18.0))
                        .px(px(5.0))
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(face.label_bg)
                        .child(
                            text(selected_count.to_string())
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .font_weight(FontWeight(750))
                                .text_color(face.label_fg),
                        )
                        .into_element()
                }))
                .child(
                    icon(TaskIcon::ChevronRight, 14.0)
                        .flex_none()
                        .text_color(tokens::text_faint()),
                ),
        );
    }
    view()
        .flex_col()
        .child(
            view()
                .flex_col()
                .gap(px(2.0))
                .px(px(14.0))
                .pt(px(13.0))
                .pb(px(10.0))
                .child(
                    text(move || app.t("task.filterTags"))
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .font_weight(FontWeight(750))
                        .letter_spacing(px(0.63))
                        .uppercase()
                        .text_color(tokens::text_faint()),
                )
                .child(
                    text(move || app.t("task.filterChooseLabel"))
                        .text_size(px(14.0))
                        .line_height(px(19.0))
                        .font_weight(FontWeight(750))
                        .letter_spacing(px(-0.2))
                        .text_color(tokens::heading()),
                ),
        )
        .child(
            scroll()
                .wheel_line_height(px(36.0))
                .max_h(px(312.0))
                .child(rows),
        )
}

fn tag_filter_values(
    app: AppStore,
    state: BoardState,
    snapshot: BoardSnapshot,
    selected: Vec<TaskTag>,
    label: String,
) -> impl IntoElement {
    let counts = crate::domain::task_tags::count_task_tags(
        snapshot.tasks.iter().map(|task| task.tags.as_slice()),
    );
    let tags = snapshot
        .available_tags
        .iter()
        .filter(|tag| tag.label == label)
        .cloned()
        .collect::<Vec<_>>();
    let mut rows = view().flex_col().gap(px(1.0)).p(px(6.0));
    for tag in tags {
        let key = crate::domain::task_tags::task_tag_key(&tag);
        let is_selected = selected
            .iter()
            .any(|item| crate::domain::task_tags::task_tag_key(item) == key);
        let count = counts.get(&key).copied().unwrap_or(0);
        let value_text = tag_value_text(app, &tag);
        let aria = format!("{}: {}", tag.label, value_text);
        let row_state = state.clone();
        let click_tag = tag.clone();
        let face = tag_face(&tag);
        rows = rows.child(
            nsh_base::button()
                .cursor_pointer()
                .test_id("tag-filter-value")
                .accessibility_label(aria)
                .selected(is_selected)
                .on_press(move || {
                    row_state.selected_tags.update(|selected| {
                        *selected = toggle_task_tag(selected, &click_tag);
                    });
                })
                .w_full()
                .min_h(px(36.0))
                .px(px(8.0))
                .py(px(5.0))
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .rounded(px(9.0))
                .text_left()
                .bg(move || {
                    if is_selected {
                        tokens::lime_soft()()
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .hover(move |s| {
                    if is_selected {
                        s.bg(tokens::lime_hover())
                    } else {
                        s.bg(tokens::surface_2())
                    }
                })
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .child(
                    view()
                        .size(px(18.0))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(move || {
                            if is_selected {
                                tokens::lime_line()()
                            } else {
                                face.line
                            }
                        })
                        .bg(move || {
                            if is_selected {
                                tokens::lime_500()()
                            } else {
                                theme().card
                            }
                        })
                        .child(when(is_selected, move || {
                            icon(TaskIcon::Check, 12.0)
                                .text_color(tokens::ink_950())
                                .into_element()
                        })),
                )
                .child(
                    view()
                        .flex_none()
                        .px(px(6.0))
                        .h(px(20.0))
                        .flex_row()
                        .items_center()
                        .rounded(px(6.0))
                        .bg(face.label_bg)
                        .child(
                            text(tag.label.clone())
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .font_weight(FontWeight(750))
                                .text_color(face.label_fg),
                        ),
                )
                .child(
                    text(value_text)
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(12.5))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(600))
                        .number_of_lines(1)
                        .text_color(face.value_fg),
                )
                .child(
                    text(count.to_string())
                        .flex_none()
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .font_weight(FontWeight(550))
                        .text_color(tokens::text_faint()),
                ),
        );
    }
    let back_state = state.clone();
    let title_label = label.clone();
    view()
        .flex_col()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .px(px(10.0))
                .pt(px(11.0))
                .pb(px(9.0))
                .child(
                    nsh_base::button()
                        .cursor_pointer()
                        .test_id("tag-filter-back")
                        .accessibility_label(move || {
                            Some(SharedString::from(app.t("task.filterBack")))
                        })
                        .on_press(move || back_state.tag_filter_label.set(None))
                        .size(px(28.0))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.0))
                        .text_color(tokens::text_muted())
                        .hover(|s| s.bg(tokens::surface_2()).text_color(tokens::heading()))
                        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                        .child(icon(TaskIcon::ArrowLeft, 14.0)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(1.0))
                        .child(
                            text(title_label)
                                .text_size(px(13.5))
                                .line_height(px(18.0))
                                .font_weight(FontWeight(750))
                                .number_of_lines(1)
                                .text_color(tokens::heading()),
                        )
                        .child(
                            text(move || app.t("task.filterChooseValue"))
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .font_weight(FontWeight(500))
                                .text_color(tokens::text_faint()),
                        ),
                ),
        )
        .child(
            scroll()
                .wheel_line_height(px(36.0))
                .max_h(px(292.0))
                .child(rows),
        )
}

/* -------------------------------- card list -------------------------------- */

fn card_list(
    app: AppStore,
    state: BoardState,
    cards: Memo<Vec<CardData>>,
    columns: Memo<u32>,
) -> impl IntoElement {
    let bot_name = with_data(app, |data| {
        data.bots
            .iter()
            .find(|bot| bot.id == state.bot_id)
            .map(|bot| bot.name.clone())
            .unwrap_or_else(|| "Bot".to_string())
    });
    let empty_bot_name = bot_name.clone();
    let empty_state = {
        let state = state.clone();
        let bot_name = bot_name.clone();
        move || {
            let has_tags = !selected_tags(&state).is_empty();
            let filter = state.filter.get();
            let any_tasks = with_data(state.app, |data| {
                data.tasks.iter().any(|task| task.bot_id == state.bot_id)
            });
            if !any_tasks && !has_tags {
                let name = bot_name.clone();
                let hint_name = empty_bot_name.clone();
                return view()
                    .test_id("task-empty")
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .flex_col()
                    .gap(px(4.0))
                    .p(px(32.0))
                    .child(
                        view()
                            .size(px(48.0))
                            .items_center()
                            .justify_center()
                            .rounded(px(14.0))
                            .border_1()
                            .border_color(tokens::lime_line())
                            .bg(tokens::lime_soft())
                            .child(icon(TaskIcon::Sparkle, 22.0).text_color(tokens::lime_text())),
                    )
                    .child(
                        view().pt(px(10.0)).child(
                            text(move || app.t_with("task.first", &[("name", &name)]))
                                .text_size(px(18.0))
                                .line_height(px(24.0))
                                .font_weight(FontWeight(750))
                                .text_center()
                                .text_color(tokens::heading()),
                        ),
                    )
                    .child(
                        view().max_w(px(480.0)).pt(px(2.0)).child(
                            text(move || app.t_with("task.firstHint", &[("name", &hint_name)]))
                                .text_size(px(13.5))
                                .line_height(px(22.0))
                                .text_center()
                                .text_color(tokens::text_muted()),
                        ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_center()
                            .gap(px(14.0))
                            .pt(px(10.0))
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        icon(TaskIcon::Sparkle, 14.0)
                                            .text_color(tokens::moss_600()),
                                    )
                                    .child(
                                        text(move || app.t("task.pointResult"))
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight(600))
                                            .text_color(tokens::text_2()),
                                    ),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        icon(TaskIcon::ShieldCheck, 14.0)
                                            .text_color(tokens::moss_600()),
                                    )
                                    .child(
                                        text(move || app.t("task.pointApprove"))
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight(600))
                                            .text_color(tokens::text_2()),
                                    ),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        icon(TaskIcon::Terminal, 14.0)
                                            .text_color(tokens::moss_600()),
                                    )
                                    .child(
                                        text(move || app.t("task.pointLogs"))
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight(600))
                                            .text_color(tokens::text_2()),
                                    ),
                            ),
                    )
                    .into_element();
            }
            let (title, body) = if has_tags {
                ("task.noTagMatch", "task.noTagMatchHint")
            } else if filter == TaskFilterKey::Unfinished {
                ("task.noUnfinished", "task.keepCompleted")
            } else {
                ("task.noMatch", "task.switchFilter")
            };
            let clear_state = state.clone();
            let toggle_state = state.clone();
            let clear = controls::button(
                move || app.t("task.clearTagFilters"),
                ButtonVariant::Secondary,
                move || clear_state.selected_tags.set(Vec::new()),
            );
            let toggle_key = if filter == TaskFilterKey::Unfinished {
                "task.viewCompleted"
            } else {
                "task.viewOpen"
            };
            let next_filter = if filter == TaskFilterKey::Unfinished {
                TaskFilterKey::Done
            } else {
                TaskFilterKey::Unfinished
            };
            let toggle = controls::button(
                move || app.t(toggle_key),
                ButtonVariant::Secondary,
                move || toggle_state.filter.set(next_filter),
            );
            let mut actions = view()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .pt(px(8.0));
            if has_tags {
                actions = actions.child(clear);
            }
            actions = actions.child(toggle);
            view()
                .test_id("task-empty")
                .flex_1()
                .items_center()
                .justify_center()
                .flex_col()
                .gap(px(6.0))
                .p(px(32.0))
                .child(
                    text(move || app.t(title))
                        .text_size(px(17.0))
                        .line_height(px(23.0))
                        .font_weight(FontWeight(750))
                        .text_center()
                        .text_color(tokens::heading()),
                )
                .child(
                    text(move || app.t(body))
                        .text_size(px(13.0))
                        .line_height(px(20.0))
                        .text_center()
                        .text_color(tokens::text_muted()),
                )
                .child(actions)
                .into_element()
        }
    };

    list(
        move || cards.with(|cards| cards.len()),
        move |at| {
            let state = state.clone();
            dynamic(move || {
                let Some(card) = cards.with(|cards| cards.get(at.index()).cloned()) else {
                    return view().into_element();
                };
                let task_id = card.task.id.clone();
                let handlers = card_handlers(&state, &task_id);
                task_card(app, handlers, card, state.now).into_element()
            })
        },
    )
    .columns(move || columns.get())
    .keys(move || {
        cards.with(|cards| {
            cards
                .iter()
                .map(|card| card.task.id.clone())
                .collect::<Vec<_>>()
        })
    })
    .estimated_item_size(px(228.0))
    .row_gap(px(14.0))
    .column_gap(px(14.0))
    .empty(dynamic(empty_state))
    .test_id("task-grid")
    .flex_1()
    .min_h(px(0.0))
    .w_full()
}

fn card_handlers(state: &BoardState, task_id: &str) -> CardHandlers {
    let state = state.clone();
    let id = task_id.to_string();
    CardHandlers {
        open: Rc::new({
            let state = state.clone();
            let id = id.clone();
            move || state.ui.open_task_drawer(id.clone())
        }),
        stop: Rc::new({
            let state = state.clone();
            let id = id.clone();
            move || confirm_stop(&state, &id)
        }),
        complete: Rc::new({
            let state = state.clone();
            let id = id.clone();
            move || complete_task(&state, &id)
        }),
        retry: Rc::new({
            let state = state.clone();
            let id = id.clone();
            move || retry_task(&state, &id)
        }),
        append: Rc::new({
            let state = state.clone();
            let id = id.clone();
            move || {
                super::detail::request_append_focus(&id);
                state.ui.open_task_drawer(id.clone());
            }
        }),
        delete: Rc::new({
            let state = state.clone();
            let id = id.clone();
            move || confirm_delete(&state, &id)
        }),
        edit_tags: Rc::new({
            let state = state.clone();
            let id = id.clone();
            move || open_tag_editor_for(&state, EditorTarget::Task(id.clone()), false)
        }),
        add_tag: Rc::new({
            let state = state.clone();
            let id = id.clone();
            move || open_tag_editor_for(&state, EditorTarget::Task(id.clone()), true)
        }),
        view_all_tags: Rc::new({
            let state = state.clone();
            let id = id.clone();
            move || {
                state.tag_list_for.set(Some(id.clone()));
                register_tag_overlay(&state);
            }
        }),
        pick_rating: Rc::new({
            let state = state.clone();
            let id = id.clone();
            move |index: usize, star: u8| pick_rating(&state, &id, index, star)
        }),
        toggle_boolean: Rc::new({
            let state = state.clone();
            let id = id.clone();
            move |index: usize| toggle_boolean(&state, &id, index)
        }),
        answer_permission: Rc::new({
            let state = state.clone();
            let id = id.clone();
            move |request_id: String, option_id: Option<String>| {
                let target = task_target(&id);
                state.app.run_void(move |core| async move {
                    core.answer_permission(target, request_id, option_id).await
                });
            }
        }),
    }
}

/* --------------------------------- actions --------------------------------- */

fn current_tags(state: &BoardState, task_id: &str) -> Vec<TaskTag> {
    if let Some(tags) = state.tag_overrides.get().get(task_id) {
        return normalize_task_tags(tags);
    }
    with_data(state.app, |data| {
        data.tasks
            .iter()
            .find(|task| task.id == task_id)
            .map(|task| normalize_task_tags(&task.tags))
            .unwrap_or_default()
    })
}

fn persist_task_tags(state: &BoardState, task_id: &str, tags: Vec<TaskTag>) {
    let state = state.clone();
    let tags = normalize_task_tags(&tags);
    let task_id_owned = task_id.to_string();
    state.tag_overrides.update(|overrides| {
        overrides.insert(task_id_owned.clone(), tags.clone());
    });
    state.saving_tags.update(|saving| {
        saving.insert(task_id_owned.clone());
    });
    let task_id_work = task_id_owned.clone();
    run_result(
        &state.app,
        move |core| async move { core.update_task_tags(task_id_work, tags.clone()).await },
        move |store, result| {
            state.saving_tags.update(|saving| {
                saving.remove(&task_id_owned);
            });
            match result {
                Ok(_) => {
                    // The task_tags_updated event refreshes the snapshot;
                    // keep the optimistic value until it lands.
                    store.refresh();
                }
                Err(error) => {
                    state.tag_overrides.update(|overrides| {
                        overrides.remove(&task_id_owned);
                    });
                    store.report_error(error);
                }
            }
        },
    );
}

fn pick_rating(state: &BoardState, task_id: &str, index: usize, star: u8) {
    let mut tags = current_tags(state, task_id);
    if let Some(tag) = tags.get_mut(index) {
        if tag.kind == TaskTagType::Rating {
            let current = tag.value.as_f64().unwrap_or(0.0) as u8;
            tag.value = json!(if current == star { 0 } else { star });
        }
    }
    persist_task_tags(state, task_id, tags);
}

fn toggle_boolean(state: &BoardState, task_id: &str, index: usize) {
    let mut tags = current_tags(state, task_id);
    if let Some(tag) = tags.get_mut(index) {
        if tag.kind == TaskTagType::Boolean {
            let next = !tag.value.as_bool().unwrap_or(false);
            tag.value = Value::Bool(next);
        }
    }
    persist_task_tags(state, task_id, tags);
}

fn complete_task(state: &BoardState, task_id: &str) {
    let app = state.app;
    let task_id = task_id.to_string();
    run_result(
        &app,
        move |core| async move { core.complete_task(task_id).await },
        move |store, result| match result {
            Ok(_) => store.refresh(),
            Err(error) => store.report_error(error),
        },
    );
}

fn retry_task(state: &BoardState, task_id: &str) {
    let state = state.clone();
    let app = state.app;
    let target = task_target(task_id);
    let task_id_owned = task_id.to_string();
    let task_id_work = task_id_owned.clone();
    run_result(
        &app,
        move |core| async move { core.retry_task(task_id_work).await },
        move |store, result: Result<AppData, String>| match result {
            Ok(data) => {
                let profile_name = data
                    .tasks
                    .iter()
                    .find(|task| task.id == task_id_owned)
                    .and_then(|task| {
                        data.profiles
                            .iter()
                            .find(|profile| profile.id == task.model_id)
                            .map(|profile| profile.name.clone())
                    });
                store.apply_snapshot(data);
                store.prime_draft_if_idle(target, None, profile_name, false);
                state.filter.set(TaskFilterKey::Unfinished);
            }
            Err(error) => store.report_error(error),
        },
    );
}

fn confirm_delete(state: &BoardState, task_id: &str) {
    let app = state.app;
    let ui = state.ui;
    let task_id_owned = task_id.to_string();
    let Some(task) = with_data(app, |data| {
        data.tasks
            .iter()
            .find(|task| task.id == task_id_owned)
            .cloned()
    }) else {
        return;
    };
    let title = truncate(&task.title, 32);
    ui.confirm(ConfirmRequest {
        title: LocalizedText::key("task.deleteQuestion"),
        message: LocalizedText::with("task.deleteWarning", &[("title", &title)]),
        confirm_label: Some(LocalizedText::key("task.delete")),
        cancel_label: None,
        tone: ConfirmTone::Danger,
        on_confirm: Rc::new(move || {
            let task_id = task_id_owned.clone();
            run_result(
                &app,
                move |core| async move { core.delete_task(task_id).await },
                move |store, result| match result {
                    Ok(_) => {
                        store.refresh();
                        ui.close_task_drawer();
                    }
                    Err(error) => store.report_error(error),
                },
            );
        }),
    });
}

fn confirm_stop(state: &BoardState, task_id: &str) {
    let app = state.app;
    let ui = state.ui;
    let task_id_owned = task_id.to_string();
    let target = task_target(task_id);
    let Some(task) = with_data(app, |data| {
        data.tasks
            .iter()
            .find(|task| task.id == task_id_owned)
            .cloned()
    }) else {
        return;
    };
    let draft = app.draft(&target);
    let status = effective_task_status(&task, draft.as_ref());
    if !is_active_task_status(&status) || draft.as_ref().is_some_and(|draft| draft.cancelling) {
        return;
    }
    let token = active_task_turn_token(&task, draft.as_ref());
    let title = truncate(&task.title, 32);
    ui.confirm(ConfirmRequest {
        title: LocalizedText::key("task.stopQuestion"),
        message: LocalizedText::with("task.stopWarning", &[("title", &title)]),
        confirm_label: Some(LocalizedText::key("task.stop")),
        cancel_label: None,
        tone: ConfirmTone::Danger,
        on_confirm: Rc::new(move || {
            let Some(latest) = with_data(app, |data| {
                data.tasks
                    .iter()
                    .find(|task| task.id == task_id_owned)
                    .cloned()
            }) else {
                return;
            };
            let latest_draft = app.draft(&target);
            if !stop_is_current(&token, &latest, latest_draft.as_ref()) {
                return;
            }
            let turn_token = latest_draft.map(|draft| draft.turn_token);
            perform_cancel(app, target.clone(), turn_token);
        }),
    });
}

fn perform_cancel(app: AppStore, target: AcpTarget, turn_token: Option<String>) {
    app.mark_draft_cancelling(&target);
    let target_work = target.clone();
    run_result(
        &app,
        move |core| async move { core.cancel_target(target_work.clone()).await },
        move |store, result| {
            if let Err(error) = result {
                store.clear_draft_cancelling(&target, turn_token.as_deref());
                store.report_error(error);
            }
        },
    );
}

/* ------------------------------- tag dialogs ------------------------------- */

fn close_tag_overlays(state: &BoardState) {
    state.editor.try_set(None);
    state.tag_list_for.try_set(None);
    state.ui.clear_page_overlay(state.overlay_owner);
}

fn register_tag_overlay(state: &BoardState) {
    let dismiss_state = state.clone();
    state.ui.set_page_overlay(
        state.overlay_owner,
        Rc::new(move || close_tag_overlays(&dismiss_state)),
    );
}

fn open_tag_editor_for(state: &BoardState, target: EditorTarget, append_empty_row: bool) {
    let tags = match &target {
        EditorTarget::Task(task_id) => current_tags(state, task_id),
        EditorTarget::Composer => normalize_task_tags(&state.composer_tags.get()),
    };
    let mut rows: Vec<EditorRow> = tags
        .iter()
        .map(|tag| {
            let id = state.next_row_id.get() + 1;
            state.next_row_id.set(id);
            editor_row_from_tag(id, tag)
        })
        .collect();
    if append_empty_row || rows.is_empty() {
        let id = state.next_row_id.get() + 1;
        state.next_row_id.set(id);
        rows.push(EditorRow {
            id,
            label: String::new(),
            kind: TaskTagType::Text,
            text: String::new(),
            rating: 0,
            boolean: false,
        });
    }
    state.editor_errors.set(false);
    state.editor_rows.set(rows);
    state.editor.set(Some(TagEditorRequest { target }));
    register_tag_overlay(state);
}

fn editor_host(app: AppStore, state: BoardState) -> impl IntoElement {
    dynamic(move || match state.editor.get() {
        Some(request) => tag_editor_dialog(
            app,
            state.editor_rows,
            state.editor_errors,
            state.next_row_id.clone(),
            Rc::new({
                let state = state.clone();
                move |tags| match &request.target {
                    EditorTarget::Task(task_id) => persist_task_tags(&state, task_id, tags),
                    EditorTarget::Composer => state.composer_tags.set(tags),
                }
            }),
            Rc::new({
                let state = state.clone();
                move || close_tag_overlays(&state)
            }),
        )
        .into_element(),
        None => view().into_element(),
    })
}

fn tag_list_host(app: AppStore, state: BoardState) -> impl IntoElement {
    dynamic(move || match state.tag_list_for.get() {
        Some(task_id) => {
            let list_task_id = task_id.clone();
            let row_state = state.clone();
            let tags = current_tags(&state, &task_id);
            let motion = crate::ui::controls::enter_motion(210.0, 8.0);
            let closing = signal(false);
            let on_close = Rc::new({
                let state = state.clone();
                move || {
                    if closing.get_untracked() {
                        return;
                    }
                    closing.set(true);
                    let dismiss_state = state.clone();
                    crate::ui::controls::play_exit(&motion, 200.0, 8.0, move || {
                        close_tag_overlays(&dismiss_state);
                    });
                }
            });
            let mut chips = view()
                .flex_row()
                .flex_wrap()
                .items_start()
                .gap(px(8.0))
                .w_full();
            if tags.is_empty() {
                chips = chips.child(
                    text(move || app.t("task.noTags"))
                        .text_size(px(13.0))
                        .line_height(px(19.0))
                        .text_color(tokens::text_muted()),
                );
            } else {
                chips = chips.child(each(
                    move || tags.clone(),
                    |tag: &TaskTag| crate::domain::task_tags::task_tag_key(tag),
                    move |tag, _| {
                        let tag = tag.get_untracked();
                        let pick_state = row_state.clone();
                        let pick_task_id = list_task_id.clone();
                        let pick_key = crate::domain::task_tags::task_tag_key(&tag);
                        let toggle_state = row_state.clone();
                        let toggle_task_id = list_task_id.clone();
                        let toggle_key = pick_key.clone();
                        if matches!(tag.kind, TaskTagType::Rating | TaskTagType::Boolean) {
                            interactive_tag_full(
                                app,
                                &tag,
                                Rc::new(move |star| {
                                    let index = index_of_key(&pick_state, &pick_task_id, &pick_key);
                                    pick_rating(&pick_state, &pick_task_id, index, star)
                                }),
                                Rc::new(move || {
                                    let index =
                                        index_of_key(&toggle_state, &toggle_task_id, &toggle_key);
                                    toggle_boolean(&toggle_state, &toggle_task_id, index)
                                }),
                            )
                            .into_element()
                        } else {
                            full_tag_chip(app, &tag).into_element()
                        }
                    },
                ));
            }
            let head_close = {
                let on_close = on_close.clone();
                move || on_close()
            };
            let foot_close = {
                let on_close = on_close.clone();
                move || on_close()
            };
            let edit_tags = {
                let edit_state = state.clone();
                let edit_task = task_id.clone();
                move || {
                    close_tag_overlays(&edit_state);
                    open_tag_editor_for(&edit_state, EditorTarget::Task(edit_task.clone()), false);
                }
            };
            let content = view()
                .test_id("task-tag-list")
                .w(px(520.0))
                .max_w_full()
                .flex_col()
                .rounded(px(22.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .shadow_lg()
                .overflow_hidden()
                .bind_motion(&motion)
                .child(form_modal_head(
                    app,
                    move || app.t("task.tagsHint"),
                    head_close,
                ))
                .child(
                    view()
                        .w_full()
                        .min_h(px(70.0))
                        .px(px(24.0))
                        .pt(px(18.0))
                        .pb(px(20.0))
                        .child(chips),
                )
                .child(
                    view()
                        .flex_none()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .pl(px(24.0))
                        .pr(px(20.0))
                        .pt(px(13.0))
                        .pb(px(14.0))
                        .border_t_1()
                        .border_color(tokens::line_soft())
                        .bg(move || theme().card)
                        .child(view().flex_1())
                        .child(controls::button(
                            move || app.t("task.editTags"),
                            ButtonVariant::Primary,
                            edit_tags,
                        ))
                        .child(controls::button(
                            move || app.t("common.close"),
                            ButtonVariant::Secondary,
                            foot_close,
                        )),
                );
            nsh_base::dialog()
                .animation(ModalAnimation::Fade)
                .on_cancel({
                    let on_close = on_close.clone();
                    move || on_close()
                })
                .absolute()
                .inset_0()
                .child(scrim({
                    let on_close = on_close.clone();
                    move || on_close()
                }))
                .child(
                    view()
                        .absolute()
                        .inset_0()
                        .pointer_events(PointerEvents::BoxNone)
                        .items_center()
                        .justify_center()
                        .p(px(24.0))
                        .child(content),
                )
                .into_element()
        }
        None => view().into_element(),
    })
}

fn index_of_key(state: &BoardState, task_id: &str, key: &str) -> usize {
    current_tags(state, task_id)
        .iter()
        .position(|item| crate::domain::task_tags::task_tag_key(item) == key)
        .unwrap_or(0)
}

/* --------------------------------- composer -------------------------------- */

fn dispatch_task(state: &BoardState) {
    if state.composer_sending.get() || state.composer_preparing.get() > 0 {
        return;
    }
    let prompt = state.composer_text.get().trim().to_string();
    if prompt.is_empty() {
        return;
    }
    let attachments = state.composer_attachments.get();
    if !with_data(state.app, |data| {
        data.bots.iter().any(|bot| bot.id == state.bot_id)
    }) {
        return;
    }
    let tags = normalize_task_tags(&state.composer_tags.get());
    let picker = state.model_picker;
    let context = with_data(state.app, |data| {
        picker.sync(data);
        let profile_id = picker.profile_id.get_untracked();
        if profile_id.is_empty() {
            return None;
        }
        let meta = picker.current_meta(data);
        Some(chat_logic::send_context(
            &profile_id,
            meta.as_ref(),
            picker.pending_model.get_untracked().as_deref(),
            picker.pending_weight.get_untracked().as_deref(),
            picker.pending_fast.get_untracked(),
        ))
    });
    let Some(context) = context else {
        return;
    };
    let before: HashSet<String> = with_data(state.app, |data| {
        data.tasks.iter().map(|task| task.id.clone()).collect()
    });
    state.composer_sending.set(true);
    let bot_id = state.bot_id.clone();
    run_result(
        &state.app,
        move |core| async move {
            core.create_task(CreateTaskInput {
                bot_id,
                prompt: prompt.clone(),
                tags: tags.clone(),
                model_id: (!context.profile_id.is_empty()).then_some(context.profile_id.clone()),
                attachments: attachments.clone(),
                config_overrides: context.overrides.clone(),
            })
            .await
        },
        {
            let state = state.clone();
            move |store, result: Result<AppData, String>| {
                state.composer_sending.set(false);
                match result {
                    Ok(data) => {
                        let created = data
                            .tasks
                            .iter()
                            .find(|task| !before.contains(&task.id))
                            .map(|task| {
                                let target = task_target(&task.id);
                                let profile_name = data
                                    .profiles
                                    .iter()
                                    .find(|profile| profile.id == task.model_id)
                                    .map(|profile| profile.name.clone());
                                let tags = task.tags.clone();
                                let id = task.id.clone();
                                (target, profile_name, tags, id)
                            });
                        let auto_open = data.settings.auto_open_task_detail;
                        store.apply_snapshot(data);
                        if let Some((target, profile_name, tags, id)) = created {
                            // Prime the local draft before the queued card renders so the
                            // stop confirmation sees the same turn token as the card action.
                            store.prime_draft_if_idle(target, None, profile_name, false);
                            if auto_open {
                                state.ui.open_task_drawer(id);
                            }
                            // Keep the tag selection consistent with the new card.
                            let selected = selected_tags(&state);
                            if !selected.is_empty() && !task_matches_tags(&tags, &selected) {
                                state.selected_tags.update(|selected| {
                                    selected.retain(|tag| {
                                        task_matches_tags(&tags, std::slice::from_ref(tag))
                                    });
                                });
                            }
                        }
                        state.filter.set(TaskFilterKey::Unfinished);
                        state.composer_tags.set(Vec::new());
                        state.composer_attachments.set(Vec::new());
                        state.composer_text.set(String::new());
                        state.composer_prev.set(String::new());
                        state.mention.clear();
                    }
                    Err(error) => store.report_error(error),
                }
            }
        },
    );
}

fn pick_composer_attachments(state: &BoardState) {
    if state.composer_sending.get() || state.composer_preparing.get() > 0 {
        return;
    }
    let app = state.app;
    let state = state.clone();
    state.composer_preparing.update(|count| *count += 1);
    run_result(
        &app,
        move |core| async move {
            let paths = core.pick_files(6).await?;
            if paths.is_empty() {
                return Ok(Vec::new());
            }
            core.prepare_attachments(paths).await
        },
        move |store, result| {
            state
                .composer_preparing
                .update(|count| *count = count.saturating_sub(1));
            match result {
                Ok(attachments) if !attachments.is_empty() => {
                    state.composer_attachments.update(|list| {
                        let mut next = list.clone();
                        next.extend(attachments);
                        *list = next;
                    });
                }
                Ok(_) => {}
                Err(error) => store.report_error(error),
            }
        },
    );
}

fn board_mention_target(state: &BoardState) -> Option<AcpTarget> {
    Some(AcpTarget {
        kind: "bot_chat".into(),
        id: state.bot_id.clone(),
    })
}

fn board_mention_update(state: &BoardState, value: &str, caret: usize) {
    state.mention.update_from_input(
        state.app,
        board_mention_target(state),
        Some(state.bot_id.clone()),
        value,
        caret,
        state.composer_sending.get_untracked(),
    );
}

fn append_board_attachments(state: &BoardState, incoming: Vec<Attachment>) {
    if incoming.is_empty() {
        return;
    }
    state.composer_attachments.update(|list| {
        let mut next = list.clone();
        for attachment in incoming {
            if !next.iter().any(|existing| existing.id == attachment.id) {
                next.push(attachment);
            }
        }
        *list = next;
    });
}

fn select_board_mention(state: &BoardState, item: MentionItem) {
    let Some(mention) = state.mention.query.get_untracked() else {
        return;
    };
    let value = state.composer_text.get_untracked();
    let ate_enter = state.mention.ate_enter.get_untracked();
    match item {
        MentionItem::Bot { name, .. } => {
            let (next, caret) = apply_bot_mention_selection(&value, &mention, &name);
            let caret_utf16 = byte_to_utf16(&next, caret);
            state.composer_prev.set(next.clone());
            state.composer_text.set(next);
            state.composer_caret.set((caret_utf16, caret_utf16));
            state
                .composer_caret_place
                .set(Some((caret_utf16, caret_utf16)));
            state.mention.clear();
        }
        MentionItem::File(path) => {
            let (next, caret) = apply_mention_selection(&value, &mention, &path);
            let caret_utf16 = byte_to_utf16(&next, caret);
            state.composer_prev.set(next.clone());
            state.composer_text.set(next);
            state.composer_caret.set((caret_utf16, caret_utf16));
            state
                .composer_caret_place
                .set(Some((caret_utf16, caret_utf16)));
            state.mention.clear();
            let app = state.app;
            let callback_state = state.clone();
            state.composer_preparing.update(|count| *count += 1);
            let target = board_mention_target(state);
            run_result(
                &app,
                move |core| async move { core.prepare_project_attachment(target, path).await },
                move |store, result| {
                    callback_state
                        .composer_preparing
                        .update(|count| *count = count.saturating_sub(1));
                    match result {
                        Ok(attachment) => {
                            append_board_attachments(&callback_state, vec![attachment])
                        }
                        Err(error) => store.report_error(error),
                    }
                },
            );
        }
    }
    // Preserve the Enter-consumed marker across `clear()` so the submit event
    // paired with this key press only selects the mention instead of sending.
    state.mention.ate_enter.set(ate_enter);
}

fn insert_mention_trigger(state: &BoardState) {
    let text = state.composer_text.get_untracked();
    let (start, end) = state.composer_caret.get_untracked();
    let start_byte = utf16_to_byte(&text, start).unwrap_or(text.len());
    let end_byte = utf16_to_byte(&text, end).unwrap_or(text.len());
    let (lo, hi) = if start_byte <= end_byte {
        (start_byte, end_byte)
    } else {
        (end_byte, start_byte)
    };
    let mut next = String::with_capacity(text.len() + 1);
    next.push_str(&text[..lo]);
    next.push('@');
    next.push_str(&text[hi..]);
    let caret = byte_to_utf16(&next, lo + 1);
    state.composer_prev.set(next.clone());
    state.composer_text.set(next.clone());
    state.composer_caret.set((caret, caret));
    state.composer_caret_place.set(Some((caret, caret)));
    state.mention.clear();
    board_mention_update(state, &next, lo + 1);
}

fn composer(app: AppStore, state: BoardState) -> impl IntoElement {
    let bot_name = with_data(app, |data| {
        data.bots
            .iter()
            .find(|bot| bot.id == state.bot_id)
            .map(|bot| bot.name.clone())
            .unwrap_or_else(|| "Bot".to_string())
    });
    let bot_id = state.bot_id.clone();
    let draft_text = state.composer_text;
    let caret = state.composer_caret;
    let caret_place = state.composer_caret_place;
    let prev = state.composer_prev;
    let composing = state.composer_composing;
    let sending = state.composer_sending;
    let preparing = state.composer_preparing;
    let can_send =
        move || logic::composer_can_send(&draft_text.get(), sending.get() || preparing.get() > 0);

    let input = nsh_base::input()
        .element_ref(&state.mention.anchor_ref)
        .test_id("task-input")
        .multiline(true)
        .value(move || draft_text.get())
        .selected_range(move || caret_place.get().unwrap_or_else(|| caret.get()))
        .on_change({
            let change_state = state.clone();
            move |value: &str| {
                let previous = change_state.composer_text.get_untracked();
                let applied = apply_newline_edit(value, prev, composing, caret_place);
                prev.set(applied.clone());
                draft_text.set(applied.clone());
                let caret_byte = infer_edit_caret(&previous, &applied);
                board_mention_update(&change_state, &applied, caret_byte);
            }
        })
        .on_selection_change(move |selection: &Selection| {
            caret.set((selection.start, selection.end));
            caret_place.set(None);
        })
        .on_caret_move({
            let caret_state = state.clone();
            move |event: &CaretEvent| {
                caret_state.mention.set_anchor(event.page_bounds);
            }
        })
        .on_key_press({
            let key_state = state.clone();
            move |key: &str| {
                if !key_state
                    .mention
                    .is_open(key_state.composer_sending.get_untracked())
                {
                    return;
                }
                match key {
                    "ArrowDown" => key_state.mention.move_active(1),
                    "ArrowUp" => key_state.mention.move_active(-1),
                    "Escape" => key_state.mention.dismiss(),
                    "ArrowLeft" | "ArrowRight" | "Home" | "End" => {
                        key_state.mention.dismiss();
                    }
                    "Enter" => {
                        if key_state.mention.items.get_untracked().is_empty() {
                            return;
                        }
                        key_state.mention.ate_enter.set(true);
                        let index = key_state.mention.active.get_untracked();
                        if let Some(item) =
                            key_state.mention.items.get_untracked().get(index).cloned()
                        {
                            select_board_mention(&key_state, item);
                        }
                    }
                    _ => {}
                }
            }
        })
        .on_composition_change(move |composition: &Composition| {
            composing.set(composition.composing);
            if composition.composing {
                state.mention.clear();
            }
        })
        .on_submit({
            let state = state.clone();
            move |_: &str| {
                if state.mention.ate_enter.get_untracked() {
                    state.mention.ate_enter.set(false);
                    return;
                }
                if can_send() {
                    dispatch_task(&state);
                }
            }
        })
        .submit_behavior(SubmitBehavior::Submit)
        .placeholder({
            let bot_name = bot_name.clone();
            move || app.t_with("task.placeholder", &[("name", &bot_name)])
        })
        .placeholder_color(move || color(tokens::text_faint()()))
        .caret_color(move || color(tokens::moss_500()()))
        .w_full()
        .min_h(px(76.0))
        .max_h(px(210.0))
        .px(px(3.0))
        .pt(px(3.0))
        .pb(px(10.0))
        .text_size(px(15.0))
        .line_height(px(24.75))
        .text_color(move || theme().foreground)
        .border_none()
        .bg(AdaptiveColor::TRANSPARENT)
        .focus(|s| s);

    let attach = composer_tool_button(
        app,
        TaskIcon::Paperclip,
        "attachment.add",
        "attach-button",
        {
            let state = state.clone();
            move || pick_composer_attachments(&state)
        },
        move || sending.get() || preparing.get() > 0,
    );

    let mention = composer_tool_button(
        app,
        TaskIcon::AtSign,
        "attachment.mention",
        "mention-button",
        {
            let state = state.clone();
            move || insert_mention_trigger(&state)
        },
        move || sending.get(),
    );

    let tags_count = state.composer_tags;
    let tags_button = nsh_base::button()
        .cursor_pointer()
        .test_id("task-composer-tags")
        .accessibility_label(move || {
            let n = tags_count.get().len();
            Some(SharedString::from(if n > 0 {
                format!("{} ({})", app.t("task.tags"), n)
            } else {
                app.t("task.tags")
            }))
        })
        .on_press({
            let state = state.clone();
            move || open_tag_editor_for(&state, EditorTarget::Composer, false)
        })
        .disabled(move || sending.get())
        .relative()
        .flex_none()
        .size(px(32.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(10.0))
        .text_color(move || {
            if tags_count.get().is_empty() {
                tokens::text_muted()()
            } else {
                tokens::moss_700()()
            }
        })
        .bg(move || {
            if tags_count.get().is_empty() {
                AdaptiveColor::TRANSPARENT
            } else {
                tokens::lime_soft()()
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if tags_count.get().is_empty() {
                    tokens::hover_bg()()
                } else {
                    tokens::lime_hover()()
                }
            })
            .text_color(move || {
                if tags_count.get().is_empty() {
                    tokens::heading()()
                } else {
                    tokens::moss_700()()
                }
            })
        })
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .disabled_style(|s| s.opacity(0.4))
        .child(icon(TaskIcon::Tag, 17.0))
        .child(when(
            move || !tags_count.get().is_empty(),
            move || {
                view()
                    .absolute()
                    .top(px(0.0))
                    .right(px(-1.0))
                    .min_w(px(14.0))
                    .h(px(14.0))
                    .px(px(3.0))
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(tokens::moss_600())
                    .text_color(tokens::on_fill())
                    .child(
                        text(tags_count.get().len().to_string())
                            .text_size(px(9.0))
                            .line_height(px(10.0))
                            .font_weight(FontWeight(800)),
                    )
            },
        ));

    let text_state = state.clone();
    let attach_note = view()
        .min_w(px(0.0))
        .flex_shrink(1.0)
        .overflow_hidden()
        .child(dynamic(move || {
            if preparing.get() > 0 {
                return text(move || app.t("attachment.preparing"))
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .font_weight(FontWeight(550))
                    .number_of_lines(1)
                    .text_color(tokens::text_faint())
                    .into_element();
            }
            if !text_state.composer_attachments.get().is_empty()
                && text_state.composer_text.get().trim().is_empty()
            {
                return text(move || app.t("attachment.taskNeedsText"))
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .font_weight(FontWeight(550))
                    .number_of_lines(1)
                    .text_color(super::ui::warning_strong())
                    .into_element();
            }
            view().into_element()
        }));

    let send = {
        let state = state.clone();
        nsh_base::button()
            .cursor_pointer()
            .test_id("task-dispatch")
            .accessibility_label(move || Some(SharedString::from(app.t("task.dispatch"))))
            .on_press(move || dispatch_task(&state))
            .disabled(move || !can_send())
            .flex_none()
            .h(px(36.0))
            .px(px(14.0))
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(7.0))
            .rounded(px(12.0))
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
            .disabled_style(|s| s.opacity(0.5))
            .child(dynamic(move || {
                if sending.get() {
                    icon(TaskIcon::Spinner, 15.0).into_element()
                } else {
                    icon(TaskIcon::ArrowUp, 16.0).into_element()
                }
            }))
            .child(
                text(move || app.t("task.dispatch"))
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .font_weight(FontWeight(650))
                    .text_color(tokens::button_ink_fg()),
            )
    };

    let quota = task_quota_chip(app, bot_id.clone(), state.now);
    let model_chip = task_model_chip(app, state.model_picker);

    let bar = view()
        .w_full()
        .pt(px(4.0))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .min_w(px(0.0))
                .flex_shrink(1.0)
                .child(attach)
                .child(mention)
                .child(tags_button)
                .child(attach_note),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(quota)
                .child(model_chip)
                .child(send),
        );

    view()
        .test_id("task-board-composer")
        .flex_none()
        .px(px(28.0))
        .pt(px(4.0))
        .pb(px(18.0))
        .bg_linear_to_b()
        .gradient_from(AdaptiveColor::TRANSPARENT)
        .gradient_to(move || theme().background)
        .child(
            view()
                .test_id("task-composer")
                .flex_col()
                .pt(px(14.0))
                .pr(px(16.0))
                .pb(px(12.0))
                .pl(px(16.0))
                .rounded(px(22.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().popover)
                .shadow_sm()
                .focus_within(|s| s.border_color(tokens::focus_line()).shadow_md())
                .child(composer_attachments_row(app, state.clone()))
                .child(composer_tags_row(app, state.clone()))
                .child(input)
                .child(bar),
        )
        .child({
            let panel_state = state.clone();
            when(
                move || {
                    panel_state
                        .mention
                        .is_open(panel_state.composer_sending.get())
                },
                move || {
                    let select_state = panel_state.clone();
                    mention_panel(app, panel_state.mention, move |item| {
                        select_board_mention(&select_state, item);
                    })
                },
            )
        })
}

fn composer_tool_button(
    app: AppStore,
    glyph: TaskIcon,
    label_key: &'static str,
    test_id: &'static str,
    on_press: impl Fn() + 'static,
    disabled: impl Fn() -> bool + 'static,
) -> impl IntoElement {
    nsh_base::button()
        .cursor_pointer()
        .test_id(test_id)
        .accessibility_label(move || Some(SharedString::from(app.t(label_key))))
        .on_press(on_press)
        .disabled(disabled)
        .flex_none()
        .size(px(32.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(10.0))
        .text_color(tokens::text_muted())
        .hover(|s| s.bg(tokens::hover_bg()).text_color(tokens::heading()))
        .active(|s| s.bg(tokens::active_bg()))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .disabled_style(|s| s.opacity(0.4))
        .child(icon(glyph, 17.0))
}

fn composer_attachments_row(app: AppStore, state: BoardState) -> impl IntoElement {
    let attachments = state.composer_attachments;
    dynamic(move || {
        if attachments.get().is_empty() {
            return view().into_element();
        }
        let row_state = state.clone();
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .px(px(2.0))
            .pb(px(8.0))
            .child(each(
                move || attachments.get(),
                |attachment: &Attachment| attachment.id.clone(),
                move |attachment, _| {
                    let attachment = attachment.get_untracked();
                    let id = attachment.id.clone();
                    let name = if attachment.name.trim().is_empty() {
                        attachment.id.clone()
                    } else {
                        attachment.name.clone()
                    };
                    let aria = app.t_with("attachment.remove", &[("name", &name)]);
                    let rm_state = row_state.clone();
                    view()
                        .flex_shrink_0()
                        .max_w(px(220.0))
                        .h(px(30.0))
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .pl(px(9.0))
                        .pr(px(4.0))
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(tokens::line_soft())
                        .bg(tokens::surface_2())
                        .child(icon(TaskIcon::Paperclip, 13.0).text_color(tokens::text_muted()))
                        .child(
                            view().min_w(px(0.0)).child(
                                text(name)
                                    .text_size(px(11.5))
                                    .line_height(px(16.0))
                                    .font_weight(FontWeight(600))
                                    .number_of_lines(1)
                                    .text_color(tokens::text_2()),
                            ),
                        )
                        .child(
                            nsh_base::button()
                                .cursor_pointer()
                                .accessibility_label(aria)
                                .on_press(move || {
                                    let id = id.clone();
                                    rm_state.composer_attachments.update(|list| {
                                        list.retain(|item| item.id != id);
                                    });
                                })
                                .flex_none()
                                .size(px(20.0))
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.0))
                                .text_color(tokens::text_muted())
                                .hover(|s| {
                                    s.bg(tokens::danger_bg())
                                        .text_color(tokens::danger_strong())
                                })
                                .focus_visible(|s| {
                                    s.outline(px(2.0)).outline_color(move || theme().ring)
                                })
                                .child(icon(TaskIcon::X, 12.0)),
                        )
                },
            ))
            .into_element()
    })
    .into_element()
}

fn composer_tags_row(app: AppStore, state: BoardState) -> impl IntoElement {
    let tags = state.composer_tags;
    dynamic(move || {
        if tags.get().is_empty() {
            return view().into_element();
        }
        let row_state = state.clone();
        view()
            .test_id("task-composer-tag-list")
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(5.0))
            .px(px(2.0))
            .pb(px(8.0))
            .max_h(px(58.0))
            .overflow_hidden()
            .child(each(
                move || tags.get(),
                |tag: &TaskTag| crate::domain::task_tags::task_tag_key(tag),
                move |tag, _| {
                    let tag = tag.get_untracked();
                    let key = crate::domain::task_tags::task_tag_key(&tag);
                    let state = row_state.clone();
                    removable_tag_chip(app, &tag, false, "task.removeTag", move || {
                        state.composer_tags.update(|tags| {
                            tags.retain(|item| crate::domain::task_tags::task_tag_key(item) != key);
                        });
                    })
                },
            ))
            .into_element()
    })
    .into_element()
}

/// The composer's quota chip: the primary (most used) meter's remaining
/// percentage, reset countdown and a thin progress track underneath.
fn task_quota_chip(app: AppStore, bot_id: String, now_ms: Signal<u64>) -> impl IntoElement {
    dynamic(move || {
        let now = now_ms.get().min(i64::MAX as u64) as i64;
        let summary = app.with_data(|data| {
            let bot = data.bots.iter().find(|bot| bot.id == bot_id)?;
            let quota = data.profile_quotas.get(&bot.model_id)?;
            let meters: Vec<_> = flatten_quota_meters(&quota.pools)
                .into_iter()
                .filter_map(|(pool, meter)| {
                    let used = meter_percent(meter)?;
                    let remaining = meter_remaining_percent(meter)?;
                    let tone = quota_meter_tone(meter, pool.state.as_deref(), Some(remaining), now);
                    Some((meter.clone(), used, remaining, tone))
                })
                .collect();
            let primary = meters
                .iter()
                .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))?
                .clone();
            let reset = format_quota_reset(app.locale(), primary.0.resets_at.as_deref(), now);
            Some((primary, reset))
        });
        let Some((primary, reset)) = summary else {
            return view().into_element();
        };
        let remaining = primary.2;
        let tone = primary.3;
        let bg = match tone {
            QuotaTone::Ok => tokens::surface_2()(),
            QuotaTone::Warning => tokens::warning_bg()(),
            QuotaTone::Exceeded => tokens::danger_bg()(),
        };
        let border = match tone {
            QuotaTone::Ok => tokens::line_soft()(),
            QuotaTone::Warning => tokens::warning_line()(),
            QuotaTone::Exceeded => tokens::danger_line()(),
        };
        let fg = match tone {
            QuotaTone::Ok => tokens::text_2()(),
            QuotaTone::Warning => tokens::warning_strong()(),
            QuotaTone::Exceeded => tokens::danger_strong()(),
        };
        let track = match tone {
            QuotaTone::Ok => tokens::moss_600()(),
            QuotaTone::Warning => tokens::warning()(),
            QuotaTone::Exceeded => tokens::danger()(),
        };
        let reset_color = match tone {
            QuotaTone::Ok => tokens::text_muted()(),
            QuotaTone::Warning => tokens::warning_strong()(),
            QuotaTone::Exceeded => tokens::danger_strong()(),
        };
        let remaining_text = app.t_with(
            "quota.remaining",
            &[
                ("amount", &format_remaining_percent(app.locale(), remaining)),
                ("unit", ""),
            ],
        );
        let mut aria = app.t_with(
            "quota.remainingAria",
            &[
                ("label", &quota_meter_label(app.locale(), &primary.0)),
                (
                    "percent",
                    &format_remaining_percent(app.locale(), remaining),
                ),
            ],
        );
        if let Some(full) = reset.full.as_deref() {
            if !full.is_empty() {
                aria = format!("{aria} · {full}");
            }
        }
        let fill = (remaining / 100.0).clamp(0.0, 1.0) as f32;
        view()
            .test_id("composer-quota")
            .relative()
            .flex_none()
            .h(px(30.0))
            .flex_row()
            .items_center()
            .gap(px(5.0))
            .px(px(9.0))
            .pb(px(2.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .label(move || SharedString::from(aria.clone()))
            .child(
                text(remaining_text)
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .font_weight(FontWeight(650))
                    .text_color(fg),
            )
            .child(when(reset.short.is_some(), {
                let reset_short = reset.short.clone().unwrap_or_default();
                move || {
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(2.0))
                        .child(icon(TaskIcon::Refresh, 10.0).text_color(tokens::text_muted()))
                        .child(
                            text(reset_short.clone())
                                .text_size(px(10.0))
                                .line_height(px(14.0))
                                .font_weight(FontWeight(600))
                                .text_color(reset_color),
                        )
                }
            }))
            .child(
                view()
                    .absolute()
                    .left(px(8.0))
                    .right(px(8.0))
                    .bottom(px(3.0))
                    .h(px(2.0))
                    .rounded_full()
                    .bg(move || theme().foreground.opacity(0.12))
                    .child(view().h_full().w(relative(fill)).rounded_full().bg(track)),
            )
            .into_element()
    })
    .into_element()
}

/// The composer's model selector: the same two-column picker as chat,
/// bound to the Bot's default profile and shared by every task created here.
fn task_model_chip(app: AppStore, picker: ModelPicker) -> AnyElement {
    let running = computed(move || false);
    model_selector(
        app,
        picker,
        running,
        false,
        false,
        None,
        TASK_BOARD_MODEL_IDS,
    )
}

/* --------------------- Markdown list continuation (Shift+Enter) ------------- */

/// Detects the exact edit a Shift+Enter produces (a `\n` inserted at the
/// last reported caret) and applies the list/quote continuation from
/// `domain::markdown_input`; anything else passes through untouched.
pub(crate) fn apply_newline_edit(
    value: &str,
    prev: Signal<String>,
    composing: Signal<bool>,
    caret_place: Signal<Option<(u32, u32)>>,
) -> String {
    if composing.get() {
        return value.to_string();
    }
    let previous = prev.get();
    match plan_newline_edit(value, &previous) {
        Some((applied, selection)) => {
            caret_place.set(Some(selection));
            applied
        }
        None => value.to_string(),
    }
}

/// The pure Shift+Enter plan: detects the exact newline insertion and
/// returns the value to apply plus the caret selection (UTF-16), or `None`
/// when the edit is not a plain newline at the previous caret.
pub(crate) fn plan_newline_edit(value: &str, previous: &str) -> Option<(String, (u32, u32))> {
    // A Shift+Enter insertion grows the text by exactly the newline.
    if previous.is_empty() || value.len() <= previous.len() {
        return None;
    }
    let caret = utf16_to_byte(value, shared_prefix_utf16(previous, value))?;
    if !value.is_char_boundary(caret)
        || !value[..caret].is_char_boundary(caret)
        || value[..caret] != previous[..caret.min(previous.len())]
    {
        return None;
    }
    if value.as_bytes().get(caret) != Some(&b'\n') {
        return None;
    }
    if value[caret + 1..] != previous[caret..] {
        return None;
    }
    // Continue from the text before the newline, with the caret where the
    // user pressed Shift+Enter (`continue_markdown` rebuilds the whole
    // value including the inserted `\n` and the next list prefix).
    let continuation = crate::domain::markdown_input::continue_markdown(previous, caret, caret)?;
    let start = byte_to_utf16(&continuation.value, continuation.selection_start);
    let end = byte_to_utf16(&continuation.value, continuation.selection_end);
    Some((continuation.value, (start, end)))
}

fn shared_prefix_utf16(previous: &str, value: &str) -> u32 {
    // The caret reported before the newline insertion: it sits right before
    // the inserted `\n`, so it is the length of the shared prefix in UTF-16.
    value
        .chars()
        .zip(previous.chars())
        .take_while(|(a, b)| a == b)
        .map(|(ch, _)| ch.len_utf16() as u32)
        .sum()
}

fn utf16_to_byte(text: &str, units: u32) -> Option<usize> {
    let mut remaining = units;
    for (index, ch) in text.char_indices() {
        if remaining == 0 {
            return Some(index);
        }
        remaining = remaining.saturating_sub(ch.len_utf16() as u32);
    }
    if remaining == 0 {
        Some(text.len())
    } else {
        None
    }
}

fn byte_to_utf16(text: &str, byte: usize) -> u32 {
    text[..byte.min(text.len())]
        .chars()
        .map(|ch| ch.len_utf16() as u32)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newline_edit_continues_lists_and_places_the_caret() {
        let planned = plan_newline_edit("- 第一\n", "- 第一");
        assert_eq!(planned, Some(("- 第一\n- ".to_string(), (7, 7))));
    }

    #[test]
    fn newline_edit_leaves_plain_text_and_mid_text_edits_alone() {
        assert_eq!(plan_newline_edit("hello world", "hello"), None);
        // A newline without a list prefix is not a continuation.
        assert_eq!(plan_newline_edit("你好\n", "你好"), None);
        // A newline not at the shared prefix (mid-text edit) is ignored.
        assert_eq!(plan_newline_edit("he\nllo", "hello"), None);
        assert_eq!(plan_newline_edit("修复", "修"), None);
        assert_eq!(plan_newline_edit("项目😀", "项目"), None);
    }

    #[test]
    fn utf16_conversions_round_trip() {
        // BMP characters are one UTF-16 unit each.
        assert_eq!(utf16_to_byte("ab项目", 2), Some(2));
        assert_eq!(utf16_to_byte("ab项目", 4), Some(8));
        assert_eq!(byte_to_utf16("ab项目", 2), 2);
        assert_eq!(byte_to_utf16("ab项目", 8), 4);
        assert_eq!(utf16_to_byte("ab", 3), None);
    }
}
