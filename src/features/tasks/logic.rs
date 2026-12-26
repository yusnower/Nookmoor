//! Pure task board decisions that stay testable without a view.
//!
//! The status/action rules themselves live in `crate::domain`; this module
//! only derives what the board and drawer show from a snapshot.

use std::collections::HashMap;

#[cfg(test)]
use nookmoor_core::models::AppData;
use nookmoor_core::models::{Task, TaskTag};

use crate::domain::task_filters::{task_matches_filter, TaskFilterKey, TASK_FILTERS};
use crate::domain::task_tags::{collect_task_tags, prune_task_tags, task_matches_tags};

/// The tag-area width the two-line cap plans against. The board renders two
/// fixed-width columns; at the 1040 px window minimum a column's content box
/// is ~292 px wide, so planning a bit lower never wraps a third row.
pub(crate) const CARD_TAG_AREA_WIDTH: f32 = 288.0;

/// Groups available tags by label in first-seen order, keeping the value
/// order intact so the filter panel can show labels before values.
pub(crate) fn group_tags_by_label(tags: &[TaskTag]) -> Vec<(String, Vec<TaskTag>)> {
    let mut groups: Vec<(String, Vec<TaskTag>)> = Vec::new();
    for tag in tags {
        if let Some((_, values)) = groups.iter_mut().find(|(label, _)| label == &tag.label) {
            values.push(tag.clone());
        } else {
            groups.push((tag.label.clone(), vec![tag.clone()]));
        }
    }
    groups
}

/// Tasks of one bot, newest first (the board's stable display order).
#[cfg(test)]
pub(crate) fn bot_tasks(data: &AppData, bot_id: &str) -> Vec<Task> {
    let mut tasks: Vec<Task> = data
        .tasks
        .iter()
        .filter(|task| task.bot_id == bot_id)
        .cloned()
        .collect();
    tasks.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    tasks
}

/// Everything the filter bar derives from one snapshot pass.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BoardSnapshot {
    pub tasks: Vec<Task>,
    pub available_tags: Vec<TaskTag>,
    /// Per status-filter counts over the tag-filtered tasks (draft statuses
    /// applied by the caller before building this snapshot).
    pub counts: HashMap<TaskFilterKey, usize>,
}

pub(crate) fn board_snapshot(
    tasks: Vec<Task>,
    selected_tags: &[TaskTag],
) -> (BoardSnapshot, Vec<TaskTag>) {
    let available_tags = collect_task_tags(tasks.iter().map(|task| task.tags.as_slice()));
    let pruned = prune_task_tags(selected_tags, &available_tags);
    let tag_filtered: Vec<Task> = tasks
        .into_iter()
        .filter(|task| task_matches_tags(&task.tags, &pruned))
        .collect();
    let mut counts = HashMap::new();
    for task in &tag_filtered {
        for filter in TASK_FILTERS {
            if task_matches_filter(&task.status, filter) {
                *counts.entry(filter).or_insert(0) += 1;
            }
        }
    }
    (
        BoardSnapshot {
            tasks: tag_filtered,
            available_tags,
            counts,
        },
        pruned,
    )
}

/// True when the composer may dispatch/send: non-empty text and not already
/// sending (attachments are not part of the task composer).
pub(crate) fn composer_can_send(text: &str, sending: bool) -> bool {
    !sending && !text.trim().is_empty()
}

/// A deterministic text-width estimate (pt) for the tag two-line cap. CJK
/// glyphs take the full size, ASCII ~0.55, other ranges in between; the cap
/// errs on the side of showing fewer tags, never a wrapped third row.
pub(crate) fn est_text_width(text: &str, size: f32) -> f32 {
    let mut units = 0.0f32;
    for ch in text.chars() {
        units += if ch.is_ascii() {
            if ch.is_ascii_alphanumeric() {
                0.56
            } else {
                0.34
            }
        } else if ('\u{4e00}'..='\u{9fff}').contains(&ch)
            || ('\u{3040}'..='\u{30ff}').contains(&ch)
            || ('\u{ac00}'..='\u{d7af}').contains(&ch)
        {
            1.0
        } else {
            0.8
        };
    }
    units * size
}

/// Port of the legacy two-line tag fitting rule: the largest tag count that
/// still fits two rows, reserving room for the `+N` overflow pill (when some
/// tags hide) and the trailing add-tag button (always).
pub(crate) fn fit_tag_count(
    tag_widths: &[f32],
    available_width: f32,
    overflow_width: impl Fn(usize) -> f32,
) -> usize {
    let count_total = tag_widths.len();
    let gap = 4.0f32;
    let add_width = 22.0f32;
    for count in (0..=count_total).rev() {
        let mut seq: Vec<f32> = tag_widths[..count].to_vec();
        if count < count_total {
            seq.push(overflow_width(count_total - count));
        }
        seq.push(add_width);
        let mut rows = 1usize;
        let mut line = 0.0f32;
        for width in seq {
            if line > 0.0 && line + gap + width > available_width {
                rows += 1;
                line = width;
            } else {
                line = if line > 0.0 {
                    line + gap + width
                } else {
                    width
                };
            }
        }
        if rows <= 2 {
            return count;
        }
    }
    0
}

/// The estimated pill width for one tag, mirroring `measure_tag_widths`.
pub(crate) fn est_tag_width(tag: &TaskTag, value_text: &str) -> f32 {
    use nookmoor_core::models::TaskTagType;
    let label_width = est_text_width(&tag.label, 11.5);
    match tag.kind {
        TaskTagType::Rating => label_width.min(72.0) + 5.0 + 4.0 + (5.0 * 14.0 + 4.0) + 5.0 + 2.0,
        TaskTagType::Boolean => {
            let value_width = est_text_width(value_text, 11.0);
            label_width.min(72.0) + 5.0 + 4.0 + value_width + 5.0 + 24.0 + 5.0 + 2.0
        }
        _ => {
            let label_w = (label_width + 12.0).min(100.0);
            let value_w = est_text_width(value_text, 11.5) + 12.0;
            let number_prefix = if tag.kind == TaskTagType::Number {
                est_text_width("#", 11.5) + 2.0
            } else {
                0.0
            };
            (label_w + value_w + number_prefix + 2.0).clamp(48.0, 240.0)
        }
    }
}

/// The `+N` overflow pill width.
pub(crate) fn overflow_width(hidden: usize) -> f32 {
    est_text_width(&format!("+{hidden}"), 10.5) + 16.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use nookmoor_core::models::Task;
    use serde_json::json;

    fn task(id: &str, bot_id: &str, status: &str, created_at: &str) -> Task {
        Task {
            id: id.into(),
            bot_id: bot_id.into(),
            status: status.into(),
            created_at: created_at.into(),
            ..Default::default()
        }
    }

    #[test]
    fn bot_tasks_filters_and_sorts_newest_first() {
        let data = AppData {
            tasks: vec![
                task("a", "bot_1", "running", "2026-01-01T00:00:00.000Z"),
                task("b", "bot_2", "done", "2026-01-03T00:00:00.000Z"),
                task("c", "bot_1", "done", "2026-01-02T00:00:00.000Z"),
            ],
            ..Default::default()
        };
        let tasks = bot_tasks(&data, "bot_1");
        assert_eq!(
            tasks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["c", "a"]
        );
        assert!(bot_tasks(&data, "missing").is_empty());
    }

    #[test]
    fn snapshot_prunes_stale_tag_selections_and_counts_filters() {
        let tasks = vec![
            {
                let mut t = task("a", "bot_1", "running", "2026-01-02T00:00:00.000Z");
                t.tags = vec![TaskTag::text("项目", "Nookmoor")];
                t
            },
            task("b", "bot_1", "done", "2026-01-01T00:00:00.000Z"),
        ];
        let stale = vec![TaskTag::text("项目", "Gone")];
        let (snapshot, pruned) = board_snapshot(tasks, &stale);
        assert!(pruned.is_empty());
        assert_eq!(snapshot.tasks.len(), 2);
        assert_eq!(
            snapshot.available_tags,
            vec![TaskTag::text("项目", "Nookmoor")]
        );
        let count = |filter: TaskFilterKey| snapshot.counts.get(&filter).copied().unwrap_or(0);
        assert_eq!(count(TaskFilterKey::Unfinished), 1);
        assert_eq!(count(TaskFilterKey::Done), 1);
        assert_eq!(count(TaskFilterKey::Active), 1);
        assert_eq!(count(TaskFilterKey::Error), 0);
    }

    #[test]
    fn groups_available_tags_by_label_in_first_seen_order() {
        let tags = vec![
            TaskTag::text("项目", "Nookmoor"),
            TaskTag::text("阶段", "QA"),
            TaskTag::text("项目", "Bot"),
            TaskTag::text("阶段", "Review"),
        ];
        let groups = group_tags_by_label(&tags);
        assert_eq!(
            groups
                .iter()
                .map(|(label, values)| (label.as_str(), values.len()))
                .collect::<Vec<_>>(),
            vec![("项目", 2), ("阶段", 2)]
        );
        assert_eq!(
            groups[0].1,
            vec![
                TaskTag::text("项目", "Nookmoor"),
                TaskTag::text("项目", "Bot")
            ]
        );
    }

    #[test]
    fn composer_send_requires_text_and_idle_state() {
        assert!(composer_can_send("hello", false));
        assert!(composer_can_send("  hi\n", false));
        assert!(!composer_can_send("   ", false));
        assert!(!composer_can_send("", false));
        assert!(!composer_can_send("hello", true));
    }

    #[test]
    fn fits_tags_into_two_rows_and_reserves_overflow_and_add_button() {
        // Four 100-px pills: two per row (208 px) leave room for the add
        // button on the second row, so all four show with no overflow pill.
        let widths = vec![100.0, 100.0, 100.0, 100.0];
        assert_eq!(fit_tag_count(&widths, 288.0, overflow_width), 4);
        // 140-px pills: a third one plus the add button would wrap a third
        // row, so one hides behind the +N pill.
        let widths = vec![140.0, 140.0, 140.0, 140.0];
        assert_eq!(fit_tag_count(&widths, 288.0, overflow_width), 3);
        // One pill per row with the add button on the second row is the
        // best possible fit; the loop degrades gracefully, never panics.
        let widths = vec![400.0, 400.0, 400.0];
        assert_eq!(fit_tag_count(&widths, 288.0, overflow_width), 1);
    }

    #[test]
    fn tag_width_estimates_follow_kind_rules() {
        let rating = TaskTag {
            label: "评分".into(),
            kind: nookmoor_core::models::TaskTagType::Rating,
            value: json!(3),
        };
        let rating_w = est_tag_width(&rating, "3/5");
        assert!(rating_w >= 5.0 * 14.0);
        let text = TaskTag::text("项目", "Nookmoor");
        let text_w = est_tag_width(&text, "Nookmoor");
        assert!((48.0..=240.0).contains(&text_w));
    }

    #[test]
    fn est_text_width_scales_with_script_and_size() {
        assert!(est_text_width("项目", 11.5) > est_text_width("ab", 11.5));
        assert!(est_text_width("ab", 20.0) > est_text_width("ab", 10.0));
        assert_eq!(est_text_width("", 11.5), 0.0);
    }
}
