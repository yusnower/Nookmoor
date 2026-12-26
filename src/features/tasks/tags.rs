//! Task tag presentation: pills, interactive rating/boolean controls, the
//! tag editor dialog, the "all tags" list dialog and the filter chips.

use std::cell::Cell;
use std::rc::Rc;

use nookmoor_core::models::{TaskTag, TaskTagType};
use nsh_base::theme;
use nsh_core::prelude::*;
use serde_json::{json, Value};

use crate::domain::task_tags::{normalize_task_tags, task_tag_tone};
use crate::state::AppStore;
use crate::ui::controls::{self, ButtonVariant};
use crate::ui::inputs::TextInputExt;
use crate::ui::theme as tokens;

use super::ui::{
    danger_icon_button, form_modal_head, icon, merge, mode_tinted, scrim, soft_button, tinted,
    TaskIcon,
};

/* -------------------------------- tag tones -------------------------------- */

#[derive(Clone, Copy, Debug)]
pub(crate) struct TagFace {
    pub(crate) bg: AdaptiveColor,
    pub(crate) line: AdaptiveColor,
    pub(crate) label_bg: AdaptiveColor,
    pub(crate) label_fg: AdaptiveColor,
    pub(crate) value_fg: AdaptiveColor,
}

/// Tag colors depend only on the label, so filter rows reuse the same face
/// as the chips shown on cards.
pub(crate) fn label_face(label: &str) -> TagFace {
    tag_face(&TaskTag {
        label: label.to_string(),
        kind: TaskTagType::Text,
        value: Value::String(String::new()),
    })
}

/// The eight legacy tag tones, rebuilt from the shared status/accent tokens
/// so both appearances stay readable without adding raw colors.
pub(crate) fn tag_face(tag: &TaskTag) -> TagFace {
    let lime_soft = tokens::lime_soft()();
    let lime_hover = tokens::lime_hover()();
    let lime_line = tokens::lime_line()();
    let lime_text = tokens::lime_text()();
    let info_bg = tokens::info_bg()();
    let info_line = tokens::info_line()();
    let info_strong = tokens::info_strong()();
    let info = tokens::info()();
    let warning_bg = tokens::warning_bg()();
    let warning_line = tokens::warning_line()();
    let warning_strong = tokens::warning_strong()();
    let warning = tokens::warning()();
    let danger_bg = tokens::danger_bg()();
    let danger_line = tokens::danger_line()();
    let danger_strong = tokens::danger_strong()();
    let danger = tokens::danger()();
    let success_bg = tokens::success_bg()();
    let success_line = tokens::success_line()();
    let success_strong = tokens::success_strong()();
    let success = tokens::success()();
    let moss_100 = tokens::moss_100()();
    let moss_500 = tokens::moss_500()();
    let moss_700 = tokens::moss_700()();
    let violet_solid = tokens::accent_solid("violet")();
    let violet_bg = tokens::accent_bg("violet")();
    let violet_fg = tokens::accent_fg("violet")();
    let coral_bg = tokens::accent_bg("coral")();
    let coral_fg = tokens::accent_fg("coral")();
    let coral_solid = tokens::accent_solid("coral")();

    match task_tag_tone(tag) {
        // Lime: the brand tone.
        0 => TagFace {
            bg: lime_soft,
            line: lime_line,
            label_bg: lime_hover,
            label_fg: lime_text,
            value_fg: lime_text,
        },
        // Blue / info.
        1 => TagFace {
            bg: info_bg,
            line: info_line,
            label_bg: tinted(info, 0.10, 0.14),
            label_fg: info_strong,
            value_fg: info_strong,
        },
        // Amber / warning.
        2 => TagFace {
            bg: warning_bg,
            line: warning_line,
            label_bg: tinted(warning, 0.14, 0.16),
            label_fg: warning_strong,
            value_fg: warning_strong,
        },
        // Red / danger.
        3 => TagFace {
            bg: danger_bg,
            line: danger_line,
            label_bg: tinted(danger, 0.10, 0.15),
            label_fg: danger_strong,
            value_fg: danger_strong,
        },
        // Violet accent (fixed light lavender, composited as a tint).
        4 => {
            let ink = merge(violet_fg, violet_bg);
            TagFace {
                bg: tinted(violet_solid, 0.14, 0.28),
                line: tinted(violet_solid, 0.30, 0.55),
                label_bg: tinted(violet_solid, 0.18, 0.26),
                label_fg: ink,
                value_fg: ink,
            }
        }
        // Teal / success.
        5 => TagFace {
            bg: success_bg,
            line: success_line,
            label_bg: tinted(success, 0.12, 0.14),
            label_fg: success_strong,
            value_fg: success_strong,
        },
        // Coral accent.
        6 => {
            let ink = merge(coral_fg, coral_bg);
            TagFace {
                bg: mode_tinted(coral_bg, 0.55, coral_solid, 0.22),
                line: mode_tinted(coral_solid, 0.28, coral_solid, 0.42),
                label_bg: tinted(coral_solid, 0.22, 0.18),
                label_fg: ink,
                value_fg: ink,
            }
        }
        // Moss / muted green.
        _ => TagFace {
            bg: moss_100,
            line: success_line,
            label_bg: tinted(moss_500, 0.12, 0.16),
            label_fg: moss_700,
            value_fg: moss_700,
        },
    }
}

pub(crate) fn tag_value_text(app: AppStore, tag: &TaskTag) -> String {
    match tag.kind {
        TaskTagType::Number => match &tag.value {
            Value::Number(number) => number.to_string(),
            other => other.to_string(),
        },
        TaskTagType::Rating => format!("{}/5", tag.value.as_f64().unwrap_or(0.0) as i64),
        TaskTagType::Boolean => {
            if tag.value.as_bool().unwrap_or(false) {
                app.t("task.tagBooleanTrue")
            } else {
                app.t("task.tagBooleanFalse")
            }
        }
        TaskTagType::Text => tag.value.as_str().unwrap_or_default().to_string(),
    }
}

/* --------------------------------- tag pills ------------------------------- */

fn compact_label(label: &str, face: TagFace) -> impl IntoElement {
    view()
        .h_full()
        .flex_none()
        .max_w(px(100.0))
        .px(px(5.0))
        .flex_row()
        .items_center()
        .bg(face.label_bg)
        .border_r_1()
        .border_color(face.line)
        .child(
            text(label.to_string())
                .text_size(px(11.5))
                .line_height(px(20.0))
                .font_weight(FontWeight(750))
                .letter_spacing(px(0.06))
                .number_of_lines(1)
                .text_color(face.label_fg),
        )
}

fn compact_value(app: AppStore, tag: &TaskTag, face: TagFace) -> impl IntoElement {
    let value = tag_value_text(app, tag);
    let show_prefix = tag.kind == TaskTagType::Number;
    view()
        .h_full()
        .flex_shrink(1.0)
        .min_w(px(0.0))
        .max_w(px(161.0))
        .px(px(6.0))
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .overflow_hidden()
        .child(when(show_prefix, move || {
            text("#")
                .text_size(px(11.5))
                .line_height(px(20.0))
                .font_weight(FontWeight(750))
                .text_color(face.value_fg)
                .opacity(0.55)
        }))
        .child(
            text(value)
                .min_w(px(0.0))
                .text_size(px(11.5))
                .line_height(px(20.0))
                .font_weight(FontWeight(600))
                .number_of_lines(1)
                .text_color(face.value_fg),
        )
}

/// A passive label+value pill (text, number, rating and boolean tags).
pub(crate) fn tag_chip(app: AppStore, tag: &TaskTag) -> impl IntoElement {
    let face = tag_face(tag);
    view()
        .flex_none()
        .h(px(22.0))
        .max_w(px(240.0))
        .flex_row()
        .items_center()
        .rounded(px(7.0))
        .border_1()
        .border_color(face.line)
        .bg(face.bg)
        .overflow_hidden()
        .child(compact_label(&tag.label, face))
        .child(compact_value(app, tag, face))
}

/// A removable chip for the composer's pending tags and the selected filter
/// row: label + value segments followed by a quiet remove button.
pub(crate) fn removable_tag_chip(
    app: AppStore,
    tag: &TaskTag,
    tall: bool,
    aria_prefix: &'static str,
    on_remove: impl Fn() + 'static,
) -> impl IntoElement {
    let face = tag_face(tag);
    let value = tag_value_text(app, tag);
    let aria = format!("{}: {}: {}", app.t(aria_prefix), tag.label, value);
    let height = if tall { 28.0 } else { 22.0 };
    let line_height = if tall { 26.0 } else { 20.0 };
    let text_size = 11.5;
    nsh_base::button()
        .cursor_pointer()
        .accessibility_label(move || Some(SharedString::from(aria.clone())))
        .test_id(if tall {
            "task-tag-selected"
        } else {
            "task-composer-tag"
        })
        .on_press(on_remove)
        .flex_none()
        .h(px(height))
        .max_w(px(if tall { 190.0 } else { 240.0 }))
        .pr(px(if tall { 4.0 } else { 2.0 }))
        .flex_row()
        .items_center()
        .rounded(px(if tall { 9.0 } else { 7.0 }))
        .border_1()
        .border_color(face.line)
        .bg(face.bg)
        .overflow_hidden()
        .hover(move |s| s.border_color(face.label_fg))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(2.0))
                .outline_color(move || tokens::moss_500()())
        })
        .child(
            view()
                .h_full()
                .flex_none()
                .max_w(px(if tall { 84.0 } else { 100.0 }))
                .px(px(if tall { 6.0 } else { 5.0 }))
                .flex_row()
                .items_center()
                .bg(face.label_bg)
                .border_r_1()
                .border_color(face.line)
                .child(
                    text(tag.label.clone())
                        .text_size(px(text_size))
                        .line_height(px(line_height))
                        .font_weight(FontWeight(750))
                        .number_of_lines(1)
                        .text_color(face.label_fg),
                ),
        )
        .child(
            view()
                .h_full()
                .flex_shrink(1.0)
                .min_w(px(0.0))
                .max_w(px(if tall { 150.0 } else { 161.0 }))
                .px(px(if tall { 5.0 } else { 6.0 }))
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .overflow_hidden()
                .child(
                    text(value)
                        .min_w(px(0.0))
                        .text_size(px(text_size))
                        .line_height(px(line_height))
                        .font_weight(FontWeight(600))
                        .number_of_lines(1)
                        .text_color(face.value_fg),
                ),
        )
        .child(
            view()
                .flex_none()
                .ml(px(1.0))
                .size(px(16.0))
                .items_center()
                .justify_center()
                .rounded(px(5.0))
                .text_color(face.value_fg)
                .opacity(0.72)
                .child(icon(TaskIcon::X, 11.0)),
        )
}

/// A selected tag-filter chip shown next to the "Filter by tags" button.
pub(crate) fn filter_selected_chip(
    app: AppStore,
    tag: &TaskTag,
    on_remove: impl Fn() + 'static,
) -> impl IntoElement {
    removable_tag_chip(app, tag, true, "task.removeTagFilter", on_remove)
}

/// Five keyboard-accessible stars; `on_pick` reports the chosen star (the
/// caller turns the same star into `0` to clear).
pub(crate) fn rating_control(
    label: &str,
    value: u8,
    size: f32,
    on_pick: Rc<dyn Fn(u8)>,
) -> impl IntoElement {
    let group_label = label.to_string();
    let (btn_w, btn_h) = if size >= 14.0 {
        (20.0, 26.0)
    } else {
        (16.0, 20.0)
    };
    let filled_color = merge(tokens::warning_strong()(), tokens::warning()());
    let hover_color = merge(tokens::warning_strong()(), tokens::warning_strong()());
    view().flex_row().items_center().gap(px(0.0)).child(each(
        move || (1u8..=5).collect::<Vec<_>>(),
        |star: &u8| *star,
        move |star, _| {
            let star = star.get_untracked();
            let filled = star <= value;
            let aria = format!("{group_label} · {star}/5");
            let on_pick = on_pick.clone();
            nsh_base::button()
                .cursor_pointer()
                .accessibility_label(aria)
                .on_press(move || on_pick(star))
                .flex_none()
                .w(px(btn_w))
                .h(px(btn_h))
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .text_color(if filled {
                    filled_color
                } else {
                    tokens::text_faint()()
                })
                .hover(move |s| s.text_color(hover_color))
                .focus_visible(|s| {
                    s.outline(px(2.0))
                        .outline_offset(px(-2.0))
                        .outline_color(move || tokens::moss_500()())
                })
                .child(icon(
                    if filled {
                        TaskIcon::StarFill
                    } else {
                        TaskIcon::Star
                    },
                    size,
                ))
        },
    ))
}

/// The boolean switch used inside pills and the tag editor. The compact size
/// matches the inline pill track (24x14) and `large` the editor track (32x18).
pub(crate) fn boolean_switch(
    app: AppStore,
    label: &str,
    value: bool,
    on_toggle: Rc<dyn Fn()>,
    value_color: AdaptiveColor,
    large: bool,
) -> impl IntoElement {
    let text_value = if value {
        app.t("task.tagBooleanTrue")
    } else {
        app.t("task.tagBooleanFalse")
    };
    let (track_w, track_h, thumb, pad) = if large {
        (32.0, 18.0, 14.0, 1.5)
    } else {
        (24.0, 14.0, 10.0, 1.0)
    };
    let track_bg = if value {
        tokens::moss_600()()
    } else {
        tokens::paper_3()()
    };
    let track_line = if value {
        tokens::moss_600()()
    } else {
        tokens::line_strong()()
    };
    let thumb_bg = if value {
        theme().popover
    } else {
        tokens::text_muted()()
    };
    let mut track = view()
        .flex_none()
        .w(px(track_w))
        .h(px(track_h))
        .px(px(pad))
        .flex_row()
        .items_center()
        .rounded_full()
        .border_1()
        .border_color(track_line)
        .bg(track_bg);
    track = if value {
        track.justify_end()
    } else {
        track.justify_start()
    };
    track = track.child(
        view()
            .flex_none()
            .size(px(thumb))
            .rounded_full()
            .bg(thumb_bg),
    );
    nsh_base::button()
        .cursor_pointer()
        .accessibility_label(format!("{label}: {text_value}"))
        .on_press(move || on_toggle())
        .flex_row()
        .items_center()
        .gap(px(if large { 8.0 } else { 1.0 }))
        .pl(px(if large { 4.0 } else { 6.0 }))
        .pr(px(4.0))
        .h(px(if large { 30.0 } else { 20.0 }))
        .rounded(px(5.0))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_offset(px(-2.0))
                .outline_color(move || tokens::moss_500()())
        })
        .child(
            text(text_value)
                .text_size(px(if large { 12.0 } else { 11.5 }))
                .line_height(px(if large { 17.0 } else { 20.0 }))
                .font_weight(FontWeight(600))
                .text_color(value_color),
        )
        .child(track)
}

/// A pill with an inline rating / boolean control, as shown on the card.
pub(crate) fn interactive_tag(
    app: AppStore,
    tag: &TaskTag,
    on_pick_rating: Rc<dyn Fn(u8)>,
    on_toggle_boolean: Rc<dyn Fn()>,
) -> impl IntoElement {
    let face = tag_face(tag);
    let label = tag.label.clone();
    let mut value_cell = view()
        .h_full()
        .flex_row()
        .items_center()
        .gap(px(1.0))
        .pl(px(1.0))
        .pr(px(4.0));
    match tag.kind {
        TaskTagType::Rating => {
            let current = tag.value.as_f64().unwrap_or(0.0).round().clamp(0.0, 5.0) as u8;
            value_cell = value_cell
                .child(rating_control(&label, current, 13.0, on_pick_rating))
                .child(
                    text(format!("{current}/5"))
                        .text_size(px(10.0))
                        .line_height(px(12.0))
                        .font_weight(FontWeight(700))
                        .text_color(face.value_fg)
                        .opacity(0.85),
                );
        }
        TaskTagType::Boolean => {
            let enabled = tag.value.as_bool().unwrap_or(false);
            value_cell = value_cell.child(boolean_switch(
                app,
                &label,
                enabled,
                on_toggle_boolean,
                face.value_fg,
                false,
            ));
        }
        _ => {}
    }
    view()
        .flex_none()
        .h(px(22.0))
        .max_w(px(240.0))
        .flex_row()
        .items_center()
        .rounded(px(7.0))
        .border_1()
        .border_color(face.line)
        .bg(face.bg)
        .overflow_hidden()
        .child(compact_label(&tag.label, face))
        .child(value_cell)
}

/// The full-width tag pill used inside the "all tags" dialog; values wrap
/// instead of truncating.
pub(crate) fn full_tag_chip(app: AppStore, tag: &TaskTag) -> impl IntoElement {
    let face = tag_face(tag);
    let value = tag_value_text(app, tag);
    let show_prefix = tag.kind == TaskTagType::Number;
    view()
        .flex_none()
        .min_h(px(22.0))
        .max_w_full()
        .flex_row()
        .rounded(px(7.0))
        .border_1()
        .border_color(face.line)
        .bg(face.bg)
        .overflow_hidden()
        .child(
            view()
                .flex_none()
                .max_w(px(115.0))
                .px(px(7.0))
                .py(px(3.0))
                .items_center()
                .bg(face.label_bg)
                .border_r_1()
                .border_color(face.line)
                .child(
                    text(tag.label.clone())
                        .text_size(px(11.5))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(750))
                        .whitespace_normal()
                        .text_color(face.label_fg),
                ),
        )
        .child(
            view()
                .flex_shrink(1.0)
                .min_w(px(0.0))
                .px(px(8.0))
                .py(px(3.0))
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .child(when(show_prefix, move || {
                    text("#")
                        .text_size(px(11.5))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(750))
                        .text_color(face.value_fg)
                        .opacity(0.55)
                }))
                .child(
                    text(value)
                        .min_w(px(0.0))
                        .text_size(px(11.5))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(600))
                        .whitespace_normal()
                        .text_color(face.value_fg),
                ),
        )
}

/// A full-size interactive pill (rating / boolean) inside the "all tags" dialog.
pub(crate) fn interactive_tag_full(
    app: AppStore,
    tag: &TaskTag,
    on_pick_rating: Rc<dyn Fn(u8)>,
    on_toggle_boolean: Rc<dyn Fn()>,
) -> impl IntoElement {
    let face = tag_face(tag);
    let label = tag.label.clone();
    let mut value_cell = view()
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .pl(px(4.0))
        .pr(px(4.0));
    match tag.kind {
        TaskTagType::Rating => {
            let current = tag.value.as_f64().unwrap_or(0.0).round().clamp(0.0, 5.0) as u8;
            value_cell = value_cell
                .child(rating_control(&label, current, 13.0, on_pick_rating))
                .child(
                    text(format!("{current}/5"))
                        .text_size(px(10.0))
                        .line_height(px(12.0))
                        .font_weight(FontWeight(700))
                        .text_color(face.value_fg)
                        .opacity(0.85),
                );
        }
        TaskTagType::Boolean => {
            let enabled = tag.value.as_bool().unwrap_or(false);
            value_cell = value_cell.child(boolean_switch(
                app,
                &label,
                enabled,
                on_toggle_boolean,
                face.value_fg,
                false,
            ));
        }
        _ => {}
    }
    view()
        .flex_none()
        .min_h(px(22.0))
        .max_w_full()
        .flex_row()
        .items_center()
        .rounded(px(7.0))
        .border_1()
        .border_color(face.line)
        .bg(face.bg)
        .overflow_hidden()
        .child(
            view()
                .flex_none()
                .max_w(px(115.0))
                .px(px(7.0))
                .py(px(4.0))
                .items_center()
                .bg(face.label_bg)
                .border_r_1()
                .border_color(face.line)
                .child(
                    text(tag.label.clone())
                        .text_size(px(11.5))
                        .line_height(px(17.0))
                        .font_weight(FontWeight(750))
                        .whitespace_normal()
                        .text_color(face.label_fg),
                ),
        )
        .child(value_cell)
}

/// The small add-tag button at the end of the card tag row.
pub(crate) fn add_tag_button(app: AppStore, on_add: impl Fn() + 'static) -> impl IntoElement {
    nsh_base::button()
        .cursor_pointer()
        .accessibility_label(move || Some(SharedString::from(app.t("task.addTag"))))
        .test_id("task-card-tag-add")
        .on_press(on_add)
        .flex_none()
        .size(px(22.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(7.0))
        .border_1()
        .border_dashed()
        .border_color(tokens::moss_500())
        .bg(move || theme().popover)
        .text_color(tokens::moss_700())
        .hover(|s| {
            s.border_color(tokens::lime_text())
                .bg(tokens::lime_soft())
                .text_color(tokens::lime_text())
        })
        .focus_visible(|s| s.inset_ring(px(2.0)).inset_ring_color(tokens::moss_500()))
        .child(icon(TaskIcon::Plus, 12.0))
}

/* ------------------------------- tag editor -------------------------------- */

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EditorRow {
    pub id: u64,
    pub label: String,
    pub kind: TaskTagType,
    /// Raw text for Text/Number rows.
    pub text: String,
    pub rating: u8,
    pub boolean: bool,
}

fn parse_number(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let number = trimmed.parse::<f64>().ok()?;
    number.is_finite().then_some(number)
}

/// True when the row carries a non-empty label and a non-empty, non-numeric
/// value while being a Number row (the save-blocking error state).
pub(crate) fn row_has_invalid_number(row: &EditorRow) -> bool {
    if row.kind != TaskTagType::Number || row.label.trim().is_empty() {
        return false;
    }
    let trimmed = row.text.trim();
    !trimmed.is_empty() && parse_number(trimmed).is_none()
}

/// One row -> one tag; rows with an empty label or value are skipped, as the
/// legacy editor promises (`task.tagsIgnoreEmpty`).
pub(crate) fn row_to_tag(row: &EditorRow) -> Option<TaskTag> {
    let label = row.label.trim().to_string();
    if label.is_empty() {
        return None;
    }
    let value = match row.kind {
        TaskTagType::Text => {
            let trimmed = row.text.trim();
            if trimmed.is_empty() {
                return None;
            }
            Value::String(trimmed.to_string())
        }
        TaskTagType::Number => {
            let number = parse_number(&row.text)?;
            if number.fract() == 0.0 && number.abs() <= 9_007_199_254_740_991.0 {
                json!(if number == 0.0 { 0 } else { number as i64 })
            } else {
                json!(number)
            }
        }
        TaskTagType::Rating => json!(row.rating.min(5)),
        TaskTagType::Boolean => Value::Bool(row.boolean),
    };
    Some(TaskTag {
        label,
        kind: row.kind,
        value,
    })
}

/// Converts a row's stored value when its type switches.
pub(crate) fn convert_row_kind(row: &mut EditorRow, next: TaskTagType) {
    if row.kind == next {
        return;
    }
    let current_text = row.text.clone();
    match next {
        TaskTagType::Text => {
            row.text = match row.kind {
                TaskTagType::Rating => row.rating.to_string(),
                TaskTagType::Boolean => (if row.boolean { "true" } else { "false" }).to_string(),
                _ => current_text,
            };
        }
        TaskTagType::Number => {
            row.text = match row.kind {
                TaskTagType::Rating => row.rating.to_string(),
                TaskTagType::Boolean => (if row.boolean { "1" } else { "0" }).to_string(),
                _ => current_text,
            };
        }
        TaskTagType::Rating => {
            let numeric = parse_number(&current_text)
                .map(|value| value as i64)
                .unwrap_or(0);
            row.rating = if (0..=5).contains(&numeric) {
                u8::try_from(numeric).unwrap_or(0)
            } else {
                0
            };
            row.text.clear();
        }
        TaskTagType::Boolean => {
            row.boolean = match row.kind {
                TaskTagType::Rating => row.rating > 0,
                TaskTagType::Boolean => row.boolean,
                _ => parse_number(&current_text)
                    .map(|number| number != 0.0)
                    .unwrap_or(false),
            };
            row.text.clear();
        }
    }
    row.kind = next;
}

pub(crate) fn editor_row_from_tag(id: u64, tag: &TaskTag) -> EditorRow {
    let (text, rating, boolean) = match tag.kind {
        TaskTagType::Text | TaskTagType::Number => (tag_value_raw(tag), 0, false),
        TaskTagType::Rating => (
            String::new(),
            tag.value.as_f64().unwrap_or(0.0).round().clamp(0.0, 5.0) as u8,
            false,
        ),
        TaskTagType::Boolean => (String::new(), 0, tag.value.as_bool().unwrap_or(false)),
    };
    EditorRow {
        id,
        label: tag.label.clone(),
        kind: tag.kind,
        text,
        rating,
        boolean,
    }
}

fn tag_value_raw(tag: &TaskTag) -> String {
    match &tag.value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(value) => value.to_string(),
        other => other.to_string(),
    }
}

/* ------------------------------- tag editor UI ----------------------------- */

/// What the editor saves into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EditorTarget {
    Task(String),
    Composer,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TagEditorRequest {
    pub target: EditorTarget,
}

fn kind_label_key(kind: TaskTagType) -> &'static str {
    match kind {
        TaskTagType::Text => "task.tagTypeText",
        TaskTagType::Number => "task.tagTypeNumber",
        TaskTagType::Rating => "task.tagTypeRating",
        TaskTagType::Boolean => "task.tagTypeBoolean",
    }
}

fn kind_id(kind: TaskTagType) -> &'static str {
    match kind {
        TaskTagType::Text => "text",
        TaskTagType::Number => "number",
        TaskTagType::Rating => "rating",
        TaskTagType::Boolean => "boolean",
    }
}

fn kind_from_id(id: &str) -> Option<TaskTagType> {
    match id {
        "text" => Some(TaskTagType::Text),
        "number" => Some(TaskTagType::Number),
        "rating" => Some(TaskTagType::Rating),
        "boolean" => Some(TaskTagType::Boolean),
        _ => None,
    }
}

fn update_row(rows: Signal<Vec<EditorRow>>, id: u64, edit: impl FnOnce(&mut EditorRow)) {
    rows.update(move |rows| {
        if let Some(row) = rows.iter_mut().find(|row| row.id == id) {
            edit(row);
        }
    });
}

fn editor_text_input(
    app: AppStore,
    row: ReadSignal<EditorRow>,
    rows: Signal<Vec<EditorRow>>,
    placeholder: &'static str,
    invalid: impl Fn() -> bool + Copy + 'static,
    take: fn(&EditorRow) -> String,
    put: fn(&mut EditorRow, String),
) -> impl IntoElement {
    let id = row.get_untracked().id;
    let label_key = if placeholder == "task.tagLabelPlaceholder" {
        "task.tagLabel"
    } else {
        "task.tagValue"
    };
    nsh_base::input()
        .label(format!("{} {}", app.t(label_key), id))
        .bind_text(
            move || row.with(take),
            move |text: &str| {
                let text = text.to_string();
                update_row(rows, id, move |row| put(row, text));
            },
        )
        .placeholder(move || app.t(placeholder))
        .placeholder_color(move || color(tokens::text_faint()()))
        .caret_color(move || color(tokens::moss_500()()))
        .h(px(38.0))
        .px(px(10.0))
        .text_size(px(13.0))
        .line_height(px(18.0))
        .text_color(move || theme().foreground)
        .rounded(px(10.0))
        .border_1()
        .border_color(move || {
            if invalid() {
                tokens::danger_line()()
            } else {
                theme().border
            }
        })
        .bg(move || {
            if invalid() {
                tokens::danger_bg()()
            } else {
                theme().popover
            }
        })
        .hover(|s| s.border_color(tokens::line_strong()))
        .focus(|s| s.border_color(tokens::moss_500()))
}

fn kind_select(
    app: AppStore,
    row: ReadSignal<EditorRow>,
    rows: Signal<Vec<EditorRow>>,
) -> impl IntoElement {
    let id = row.get_untracked().id;
    let kinds = [
        TaskTagType::Text,
        TaskTagType::Number,
        TaskTagType::Rating,
        TaskTagType::Boolean,
    ];
    let items: Vec<(String, String)> = kinds
        .iter()
        .map(|kind| (kind_id(*kind).to_string(), app.t(kind_label_key(*kind))))
        .collect();
    let trigger = view()
        .label(move || format!("{} {}", app.t("task.tagType"), id))
        .w_full()
        .h(px(38.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().popover)
        .child(
            text(move || app.t(kind_label_key(row.with(|row| row.kind))))
                .text_size(px(13.0))
                .line_height(px(18.0))
                .text_color(move || theme().foreground),
        )
        .child(icon(TaskIcon::ChevronDown, 14.0).text_color(tokens::text_muted()));
    crate::ui::controls::select_menu(
        items,
        move || Some(kind_id(row.with(|row| row.kind)).to_string()),
        move |next| {
            if let Some(kind) = kind_from_id(&next) {
                update_row(rows, id, move |row| convert_row_kind(row, kind));
            }
        },
        trigger,
        164.0,
    )
}

fn value_control(
    app: AppStore,
    row: ReadSignal<EditorRow>,
    rows: Signal<Vec<EditorRow>>,
    show_errors: Signal<bool>,
) -> AnyElement {
    let kind = computed(move || row.with(|row| row.kind));
    view()
        .child(when(
            move || kind.get() == TaskTagType::Text,
            move || {
                editor_text_input(
                    app,
                    row,
                    rows,
                    "task.tagValuePlaceholder",
                    || false,
                    |row| row.text.clone(),
                    |row, text| row.text = text,
                )
                .into_element()
            },
        ))
        .child(when(
            move || kind.get() == TaskTagType::Number,
            move || {
                editor_text_input(
                    app,
                    row,
                    rows,
                    "task.tagNumberPlaceholder",
                    move || show_errors.get() && row.with(row_has_invalid_number),
                    |row| row.text.clone(),
                    |row, text| row.text = text,
                )
                .into_element()
            },
        ))
        .child(when(
            move || kind.get() == TaskTagType::Rating,
            move || {
                let id = row.get_untracked().id;
                dynamic(move || {
                    let current = row.with(|row| row.rating);
                    let label = row.with(|row| row.label.clone());
                    view()
                        .h(px(38.0))
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(4.0))
                        .overflow_hidden()
                        .child(rating_control(
                            &label,
                            current,
                            15.0,
                            Rc::new({
                                move |star| {
                                    update_row(rows, id, move |row| {
                                        row.rating = if row.rating == star { 0 } else { star };
                                    });
                                }
                            }),
                        ))
                        .child(
                            text(format!("{current}/5"))
                                .text_size(px(11.0))
                                .line_height(px(14.0))
                                .font_weight(FontWeight(700))
                                .text_color(tokens::text_muted())
                                .opacity(0.85),
                        )
                        .into_element()
                })
                .into_element()
            },
        ))
        .child(when(
            move || kind.get() == TaskTagType::Boolean,
            move || {
                let id = row.get_untracked().id;
                dynamic(move || {
                    let current = row.with(|row| row.boolean);
                    let label = row.with(|row| row.label.clone());
                    view()
                        .h(px(38.0))
                        .flex_row()
                        .items_center()
                        .px(px(4.0))
                        .child(boolean_switch(
                            app,
                            &label,
                            current,
                            Rc::new(move || update_row(rows, id, |row| row.boolean = !row.boolean)),
                            tokens::text_2()(),
                            true,
                        ))
                        .into_element()
                })
                .into_element()
            },
        ))
        .into_element()
}

const EDITOR_COLUMNS: &str = "minmax(0, 1fr) 118px minmax(0, 1.3fr) 32px";

fn editor_row(
    app: AppStore,
    row: ReadSignal<EditorRow>,
    rows: Signal<Vec<EditorRow>>,
    show_errors: Signal<bool>,
) -> impl IntoElement {
    let id = row.get_untracked().id;
    view()
        .grid()
        .grid_template_columns(EDITOR_COLUMNS)
        .gap(px(8.0))
        .items_center()
        .child(editor_text_input(
            app,
            row,
            rows,
            "task.tagLabelPlaceholder",
            || false,
            |row| row.label.clone(),
            |row, text| row.label = text,
        ))
        .child(kind_select(app, row, rows))
        .child(value_control(app, row, rows, show_errors))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_center()
                .child(danger_icon_button(
                    TaskIcon::Trash,
                    move || app.t("task.removeTag"),
                    move || {
                        rows.update(move |rows| {
                            if rows.len() <= 1 {
                                if let Some(row) = rows.iter_mut().find(|row| row.id == id) {
                                    row.label.clear();
                                    row.kind = TaskTagType::Text;
                                    row.text.clear();
                                    row.rating = 0;
                                    row.boolean = false;
                                }
                            } else {
                                rows.retain(|row| row.id != id);
                            }
                        });
                    },
                )),
        )
}

fn column_label(app: AppStore, key: &'static str) -> impl IntoElement {
    text(move || app.t(key))
        .text_size(px(10.5))
        .line_height(px(14.0))
        .font_weight(FontWeight(750))
        .letter_spacing(px(0.84))
        .uppercase()
        .text_color(tokens::text_faint())
}

/// The modal tag editor: one row per tag with label, type and a
/// type-specific value control. The caller owns `editor` (what to save
/// into); `on_save` receives the normalized tags.
pub(crate) fn tag_editor_dialog(
    app: AppStore,
    rows: Signal<Vec<EditorRow>>,
    show_errors: Signal<bool>,
    next_id: Rc<Cell<u64>>,
    on_save: Rc<dyn Fn(Vec<TaskTag>)>,
    on_close: Rc<dyn Fn()>,
) -> AnyElement {
    let motion = crate::ui::controls::enter_motion(210.0, 8.0);
    let closing = signal(false);
    let raw_close = on_close.clone();
    let on_close: Rc<dyn Fn()> = Rc::new(move || {
        if closing.get_untracked() {
            return;
        }
        closing.set(true);
        let raw = raw_close.clone();
        crate::ui::controls::play_exit(&motion, 200.0, 8.0, move || raw());
    });
    let submit = {
        let on_save = on_save.clone();
        let on_close = on_close.clone();
        move || {
            if rows.with(|rows| rows.iter().any(row_has_invalid_number)) {
                show_errors.set(true);
                return;
            }
            let tags = rows.with(|rows| rows.iter().filter_map(row_to_tag).collect::<Vec<_>>());
            on_save(normalize_task_tags(&tags));
            on_close();
        }
    };

    let body = view()
        .flex_col()
        .gap(px(10.0))
        .px(px(24.0))
        .pt(px(18.0))
        .pb(px(20.0))
        .child(
            view()
                .grid()
                .grid_template_columns(EDITOR_COLUMNS)
                .gap(px(8.0))
                .items_center()
                .px(px(2.0))
                .child(column_label(app, "task.tagLabel"))
                .child(column_label(app, "task.tagType"))
                .child(column_label(app, "task.tagValue"))
                .child(view()),
        )
        .child(
            scroll()
                .wheel_line_height(px(36.0))
                .w_full()
                .max_h(px(300.0))
                .child(view().w_full().flex_col().gap(px(8.0)).child(each(
                    rows,
                    |row: &EditorRow| row.id,
                    move |row, _| editor_row(app, row, rows, show_errors),
                ))),
        )
        .child(view().flex_row().pt(px(2.0)).child(soft_button(
            app,
            "task.addTag",
            Some(TaskIcon::Plus),
            move || {
                let add = {
                    let rows = rows;
                    let next_id = next_id.clone();
                    move || {
                        let id = next_id.get() + 1;
                        next_id.set(id);
                        rows.update(move |rows| {
                            rows.push(EditorRow {
                                id,
                                label: String::new(),
                                kind: TaskTagType::Text,
                                text: String::new(),
                                rating: 0,
                                boolean: false,
                            })
                        });
                    }
                };
                if !crate::ui::inputs::defer_until_composition_ends(add.clone()) {
                    add();
                }
            },
        )));

    let has_error =
        move || show_errors.get() && rows.with(|rows| rows.iter().any(row_has_invalid_number));
    let footer = view()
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
        .child(view().flex_1().min_w(px(160.0)).child(dynamic(move || {
            if has_error() {
                text(move || app.t("task.tagInvalidNumber"))
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .font_weight(FontWeight(550))
                    .text_color(tokens::danger())
                    .into_element()
            } else {
                text(move || app.t("task.tagsIgnoreEmpty"))
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .text_color(tokens::text_faint())
                    .into_element()
            }
        })))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(controls::button(
                    move || app.t("common.cancel"),
                    ButtonVariant::Secondary,
                    {
                        let on_close = on_close.clone();
                        move || on_close()
                    },
                ))
                .child(controls::button(
                    move || app.t("task.saveTags"),
                    ButtonVariant::Primary,
                    submit,
                )),
        );

    let content = view()
        .test_id("task-tag-editor")
        .w(px(760.0))
        .max_w_full()
        .flex_col()
        .rounded(px(24.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .shadow_lg()
        .overflow_hidden()
        .child(form_modal_head(app, move || app.t("task.tagsHint"), {
            let on_close = on_close.clone();
            move || on_close()
        }))
        .child(body)
        .child(footer)
        .bind_motion(&motion);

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
                .flex_row()
                .items_center()
                .justify_center()
                .p(px(24.0))
                .child(content),
        )
        .into_element()
}

/* ---------------------------------- tests ---------------------------------- */

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u64, kind: TaskTagType, label: &str, text: &str) -> EditorRow {
        EditorRow {
            id,
            label: label.into(),
            kind,
            text: text.into(),
            rating: 0,
            boolean: false,
        }
    }

    #[test]
    fn row_to_tag_skips_empty_rows_and_parses_numbers() {
        assert!(row_to_tag(&row(1, TaskTagType::Text, "  ", "x")).is_none());
        assert!(row_to_tag(&row(1, TaskTagType::Text, "x", "  ")).is_none());
        assert_eq!(
            row_to_tag(&row(1, TaskTagType::Text, " 项目 ", " Nookmoor ")),
            Some(TaskTag::text("项目", "Nookmoor"))
        );
        assert_eq!(
            row_to_tag(&row(1, TaskTagType::Number, "Score", "-0.75")),
            Some(TaskTag {
                label: "Score".into(),
                kind: TaskTagType::Number,
                value: json!(-0.75),
            })
        );
        assert_eq!(
            row_to_tag(&row(1, TaskTagType::Number, "Score", "3.0")),
            Some(TaskTag {
                label: "Score".into(),
                kind: TaskTagType::Number,
                value: json!(3),
            })
        );
        assert!(row_to_tag(&row(1, TaskTagType::Number, "Score", "abc")).is_none());
    }

    #[test]
    fn invalid_number_only_flags_labeled_non_empty_rows() {
        assert!(row_has_invalid_number(&row(
            1,
            TaskTagType::Number,
            "Score",
            "abc"
        )));
        assert!(!row_has_invalid_number(&row(
            1,
            TaskTagType::Number,
            "Score",
            "1"
        )));
        assert!(!row_has_invalid_number(&row(
            1,
            TaskTagType::Number,
            "",
            "abc"
        )));
        assert!(!row_has_invalid_number(&row(
            1,
            TaskTagType::Number,
            "Score",
            ""
        )));
        assert!(!row_has_invalid_number(&row(
            1,
            TaskTagType::Text,
            "Score",
            "abc"
        )));
    }

    #[test]
    fn converting_kinds_preserves_the_value_semantics() {
        let mut first = row(1, TaskTagType::Number, "Score", "4");
        convert_row_kind(&mut first, TaskTagType::Rating);
        assert_eq!(first.kind, TaskTagType::Rating);
        assert_eq!(first.rating, 4);

        let mut second = row(2, TaskTagType::Text, "Flag", "1");
        convert_row_kind(&mut second, TaskTagType::Boolean);
        assert!(second.boolean);

        let mut third = row(3, TaskTagType::Boolean, "Flag", "");
        third.boolean = true;
        convert_row_kind(&mut third, TaskTagType::Text);
        assert_eq!(third.text, "true");

        let mut fourth = row(4, TaskTagType::Text, "Score", "9");
        convert_row_kind(&mut fourth, TaskTagType::Rating);
        assert_eq!(
            fourth.rating, 0,
            "out-of-range text becomes an unscored rating"
        );
    }

    #[test]
    fn editor_rows_round_trip_through_tags() {
        let tags = vec![
            TaskTag::text("项目", "Nookmoor"),
            TaskTag {
                label: "评分".into(),
                kind: TaskTagType::Rating,
                value: json!(4),
            },
        ];
        let rows: Vec<EditorRow> = tags
            .iter()
            .enumerate()
            .map(|(index, tag)| editor_row_from_tag(index as u64 + 1, tag))
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].label, "项目");
        assert_eq!(rows[0].text, "Nookmoor");
        assert_eq!(rows[1].rating, 4);
        let rebuilt: Vec<TaskTag> = rows.iter().filter_map(row_to_tag).collect();
        assert_eq!(rebuilt, tags);
    }
}
