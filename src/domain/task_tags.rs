//! Task tag normalization, filtering and stable tone hashing.
//!
//! Ported from the legacy `src/lib/taskTags.ts` (the label/name inference that
//! core now performs is intentionally not duplicated here).

use std::collections::{HashMap, HashSet};

use nookmoor_core::models::{TaskTag, TaskTagType};
use serde_json::Value;

/// Number of built-in soft tag color tones.
pub const TASK_TAG_TONES: usize = 8;

pub fn tag_type(tag: &TaskTag) -> TaskTagType {
    tag.kind
}

pub fn tag_type_key(kind: TaskTagType) -> &'static str {
    match kind {
        TaskTagType::Text => "text",
        TaskTagType::Number => "number",
        TaskTagType::Rating => "rating",
        TaskTagType::Boolean => "boolean",
    }
}

fn canonical_number(value: &Value) -> Option<Value> {
    let number = value.as_f64()?;
    if !number.is_finite() {
        return None;
    }
    if number.fract() == 0.0 && number.abs() <= 9_007_199_254_740_991.0 {
        let integer = if number == 0.0 { 0 } else { number as i64 };
        return Some(Value::from(integer));
    }
    Some(Value::from(number))
}

fn normalize_value(tag: &TaskTag) -> Option<Value> {
    match tag.kind {
        TaskTagType::Text => {
            let text = tag.value.as_str()?;
            Some(Value::String(text.to_string()))
        }
        TaskTagType::Number => canonical_number(&tag.value),
        TaskTagType::Rating => {
            let number = tag.value.as_f64()?;
            if number.is_finite() && number.fract() == 0.0 && (0.0..=5.0).contains(&number) {
                Some(Value::from(number as i64))
            } else {
                None
            }
        }
        TaskTagType::Boolean => tag.value.as_bool().map(Value::Bool),
    }
}

/// True when `tag` matches its declared type (read tolerance mirrors the
/// legacy `isValidTaskTag`).
pub fn is_valid_task_tag(tag: &TaskTag) -> bool {
    match tag.kind {
        TaskTagType::Text => tag.value.is_string(),
        TaskTagType::Number => tag
            .value
            .as_f64()
            .map(|number| number.is_finite())
            .unwrap_or(false),
        TaskTagType::Rating => tag
            .value
            .as_f64()
            .map(|number| {
                number.is_finite() && number.fract() == 0.0 && (0.0..=5.0).contains(&number)
            })
            .unwrap_or(false),
        TaskTagType::Boolean => tag.value.is_boolean(),
    }
}

fn value_key(value: &Value) -> String {
    match value {
        Value::String(text) => {
            serde_json::to_string(text).unwrap_or_else(|_| format!("\"{text}\""))
        }
        other => other.to_string(),
    }
}

/// Collision-free key for one exact label / type / value triple. Numbers are
/// already canonicalized by [`normalize_task_tags`].
pub fn task_tag_key(tag: &TaskTag) -> String {
    format!(
        "{}\u{0}{}\u{0}{}",
        tag.label,
        tag_type_key(tag.kind),
        value_key(&tag.value)
    )
}

/// Trim, validate and deduplicate tags in insertion order.
pub fn normalize_task_tags(tags: &[TaskTag]) -> Vec<TaskTag> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut result = Vec::new();
    for tag in tags {
        if !is_valid_task_tag(tag) {
            continue;
        }
        let label = tag.label.trim();
        if label.is_empty() {
            continue;
        }
        let Some(mut value) = normalize_value(tag) else {
            continue;
        };
        if tag.kind == TaskTagType::Text {
            let Some(text) = value.as_str().map(str::trim).map(str::to_string) else {
                continue;
            };
            if text.is_empty() {
                continue;
            }
            value = Value::String(text);
        }
        let item = TaskTag {
            label: label.to_string(),
            kind: tag.kind,
            value,
        };
        let key = task_tag_key(&item);
        if seen.insert(key) {
            result.push(item);
        }
    }
    result
}

/// A tag's color belongs to its label, never to its current value or type:
/// across edits and different tags sharing the same label, the tone stays
/// stable. Uses UTF-16 code units like the JS original.
pub fn task_tag_tone(tag: &TaskTag) -> usize {
    let mut hash: u32 = 0x811c_9dc5;
    for code_unit in tag.label.encode_utf16() {
        hash ^= u32::from(code_unit);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    (hash % TASK_TAG_TONES as u32) as usize
}

/// True when the task contains every selected label/type/value triple.
pub fn task_matches_tags(task_tags: &[TaskTag], selected: &[TaskTag]) -> bool {
    let wanted = normalize_task_tags(selected);
    if wanted.is_empty() {
        return true;
    }
    let own: HashSet<String> = normalize_task_tags(task_tags)
        .iter()
        .map(task_tag_key)
        .collect();
    wanted.iter().all(|tag| own.contains(&task_tag_key(tag)))
}

/// Unique label/value options across the given task tag lists, first-seen order.
pub fn collect_task_tags<'a>(tasks: impl IntoIterator<Item = &'a [TaskTag]>) -> Vec<TaskTag> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut result = Vec::new();
    for tags in tasks {
        for tag in normalize_task_tags(tags) {
            if seen.insert(task_tag_key(&tag)) {
                result.push(tag);
            }
        }
    }
    result
}

/// Number of tasks carrying each exact label/value pair.
pub fn count_task_tags<'a>(
    tasks: impl IntoIterator<Item = &'a [TaskTag]>,
) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for tags in tasks {
        for tag in normalize_task_tags(tags) {
            *counts.entry(task_tag_key(&tag)).or_insert(0) += 1;
        }
    }
    counts
}

/// Add the pair if missing, otherwise remove it, preserving insertion order.
pub fn toggle_task_tag(selected: &[TaskTag], tag: &TaskTag) -> Vec<TaskTag> {
    let Some(normalized) = normalize_task_tags(std::slice::from_ref(tag))
        .into_iter()
        .next()
    else {
        return selected.to_vec();
    };
    let key = task_tag_key(&normalized);
    if let Some(index) = selected.iter().position(|item| task_tag_key(item) == key) {
        let mut next = selected.to_vec();
        next.remove(index);
        next
    } else {
        let mut next = selected.to_vec();
        next.push(normalized);
        next
    }
}

/// Drop selected tags that no longer exist on any visible option.
pub fn prune_task_tags(selected: &[TaskTag], available: &[TaskTag]) -> Vec<TaskTag> {
    let allowed: HashSet<String> = available.iter().map(task_tag_key).collect();
    selected
        .iter()
        .filter(|tag| allowed.contains(&task_tag_key(tag)))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(label: &str, value: &str) -> TaskTag {
        TaskTag::text(label, value)
    }

    fn typed(label: &str, kind: TaskTagType, value: Value) -> TaskTag {
        TaskTag {
            label: label.into(),
            kind,
            value,
        }
    }

    #[test]
    fn normalizes_trims_filters_and_deduplicates_in_order() {
        let input = vec![
            text(" 项目 ", " Nookmoor "),
            text("项目", ""),
            text("   ", "ignored"),
            text("任务", "worktree/feature-1"),
            text("项目", "Nookmoor"),
            text("项目", "Nookmoor"),
        ];
        assert_eq!(
            normalize_task_tags(&input),
            vec![text("项目", "Nookmoor"), text("任务", "worktree/feature-1")]
        );
    }

    #[test]
    fn allows_same_label_with_different_values_and_vice_versa() {
        let tags = normalize_task_tags(&[
            text("项目", "Nimbus"),
            text("项目", "Cirrus"),
            text("模块", "Nimbus"),
        ]);
        assert_eq!(tags.len(), 3);
        assert!(normalize_task_tags(&[]).is_empty());
    }

    #[test]
    fn builds_collision_free_keys() {
        assert_ne!(
            task_tag_key(&text("a:b", "c")),
            task_tag_key(&text("a", "b:c"))
        );
    }

    #[test]
    fn preserves_typed_zero_and_false_and_deduplicates_by_type() {
        let zero = typed("Score", TaskTagType::Number, json!(0));
        let unscored = typed("Score", TaskTagType::Rating, json!(0));
        let disabled = typed("Flag", TaskTagType::Boolean, json!(false));
        let text_tag = text("Score", "0");
        let legacy = text("Flag", "false");
        let tags = vec![
            zero.clone(),
            unscored.clone(),
            disabled.clone(),
            text_tag.clone(),
            legacy.clone(),
        ];
        let mut input = tags.clone();
        input.push(TaskTag {
            label: "Score".into(),
            kind: TaskTagType::Text,
            value: json!("0"),
        });
        input.extend(tags.clone());
        assert_eq!(normalize_task_tags(&input), tags);
        assert_eq!(
            normalize_task_tags(&[typed(" delta ", TaskTagType::Number, json!(-0.75))]),
            vec![typed("delta", TaskTagType::Number, json!(-0.75))]
        );
        let keys: HashSet<String> = tags.iter().map(task_tag_key).collect();
        assert_eq!(keys.len(), tags.len());
    }

    #[test]
    fn rejects_malformed_values_without_dropping_usable_tags() {
        let invalid = vec![
            typed("invalid", TaskTagType::Rating, json!(-1)),
            typed("invalid", TaskTagType::Rating, json!(6)),
            typed("invalid", TaskTagType::Rating, json!(3.5)),
            typed("invalid", TaskTagType::Boolean, json!("false")),
            typed("invalid", TaskTagType::Number, json!("1")),
            typed("invalid", TaskTagType::Text, json!(0)),
        ];
        let valid = vec![text("项目", "Nookmoor")];
        assert_eq!(normalize_task_tags(&invalid), Vec::new());
        assert_eq!(
            normalize_task_tags(&[invalid.clone(), valid.clone()].concat()),
            valid
        );
    }

    #[test]
    fn filters_counts_and_prunes_each_type_independently() {
        let zero = typed("Score", TaskTagType::Number, json!(0));
        let unscored = typed("Score", TaskTagType::Rating, json!(0));
        let disabled = typed("Flag", TaskTagType::Boolean, json!(false));
        let text_tag = text("Score", "0");
        let legacy = text("Flag", "false");
        let first = [
            zero.clone(),
            unscored.clone(),
            disabled.clone(),
            text_tag.clone(),
            legacy.clone(),
        ];
        let second = [zero.clone(), disabled.clone()];
        let third = [text_tag.clone()];
        let tasks: [&[TaskTag]; 3] = [&first, &second, &third];
        let slices: Vec<&[TaskTag]> = tasks.to_vec();
        assert_eq!(
            collect_task_tags(slices.iter().copied()),
            vec![
                zero.clone(),
                unscored.clone(),
                disabled.clone(),
                text_tag.clone(),
                legacy.clone()
            ]
        );
        let counts = count_task_tags(slices.iter().copied());
        let all = vec![
            zero.clone(),
            unscored.clone(),
            disabled.clone(),
            text_tag.clone(),
            legacy.clone(),
        ];
        assert_eq!(
            all.iter()
                .map(|tag| counts.get(&task_tag_key(tag)).copied().unwrap_or(0))
                .collect::<Vec<_>>(),
            vec![2, 1, 2, 2, 1]
        );
        assert!(task_matches_tags(
            tasks[1],
            &[zero.clone(), disabled.clone()]
        ));
        assert!(!task_matches_tags(
            tasks[1],
            std::slice::from_ref(&unscored)
        ));
        assert!(!task_matches_tags(tasks[1], &[legacy]));
        assert!(!task_matches_tags(
            tasks[1],
            std::slice::from_ref(&text_tag)
        ));
        assert_eq!(
            toggle_task_tag(std::slice::from_ref(&text_tag), &zero),
            vec![text_tag.clone(), zero]
        );
        assert_eq!(
            prune_task_tags(&all, &[text_tag.clone(), unscored.clone()]),
            vec![unscored, text_tag]
        );
    }

    #[test]
    fn keeps_tone_stable_by_label_across_values_and_types() {
        let disabled = typed("Flag", TaskTagType::Boolean, json!(false));
        let unscored = typed("Score", TaskTagType::Rating, json!(0));
        assert_eq!(
            task_tag_tone(&disabled),
            task_tag_tone(&typed("Flag", TaskTagType::Boolean, json!(true)))
        );
        assert_eq!(
            task_tag_tone(&unscored),
            task_tag_tone(&typed("Score", TaskTagType::Rating, json!(5)))
        );
        let tone = task_tag_tone(&text("任务", "worktree/feature-xxx"));
        assert!(tone < TASK_TAG_TONES);
        assert_eq!(tone, task_tag_tone(&text("任务", "worktree/feature-yyy")));
        assert_eq!(
            tone,
            task_tag_tone(&typed("任务", TaskTagType::Number, json!(7)))
        );
        assert_eq!(
            task_tag_tone(&text("项目", "Nookmoor")),
            task_tag_tone(&text("项目", "Another project"))
        );
    }

    #[test]
    fn matches_all_exact_pairs_only() {
        let own = vec![text("项目", "Nimbus"), text("任务", "wt/42")];
        assert!(task_matches_tags(&own, &[]));
        assert!(task_matches_tags(&own, &[text("项目", "Nimbus")]));
        assert!(task_matches_tags(
            &own,
            &[text("项目", "Nimbus"), text("任务", "wt/42")]
        ));
        assert!(!task_matches_tags(&own, &[text("项目", "wt/42")]));
        assert!(!task_matches_tags(
            &own,
            &[text("项目", "Nimbus"), text("任务", "wt/43")]
        ));
        assert!(!task_matches_tags(
            &[text("项目", "Nimbus Pro")],
            &[text("项目", "Nimbus")]
        ));
        assert!(task_matches_tags(
            &[text(" 项目 ", " Nimbus ")],
            &[text("项目", "Nimbus")]
        ));
        assert!(!task_matches_tags(&[], &[text("项目", "Nimbus")]));
    }

    #[test]
    fn toggle_and_prune_preserve_behavior() {
        let project = text("项目", "Nimbus");
        let worktree = text("任务", "wt/42");
        let first = toggle_task_tag(&[], &project);
        let second = toggle_task_tag(&first, &worktree);
        assert_eq!(second, vec![project.clone(), worktree.clone()]);
        assert_eq!(toggle_task_tag(&second, &project), vec![worktree.clone()]);
        assert_eq!(toggle_task_tag(&[], &text(" ", "x")), Vec::new());
        let module = text("模块", "Nimbus");
        assert_eq!(
            prune_task_tags(&second, &[worktree.clone(), module]),
            vec![worktree.clone()]
        );
        assert_eq!(prune_task_tags(&second, &second), second);
        assert!(prune_task_tags(&second, &[]).is_empty());
    }
}
