//! Port of the legacy `src/lib/markdownInput.ts`.
//!
//! Only the small list/quote continuation rules are needed when Shift+Enter
//! inserts a newline in the composer. The function is kept pure so the core
//! behavior can be unit-tested without a window.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownContinuation {
    pub value: String,
    pub selection_start: usize,
    pub selection_end: usize,
}

struct LinePrefixMatch {
    content: String,
    next_prefix: String,
}

fn leading_whitespace_len(value: &str) -> usize {
    value
        .char_indices()
        .find(|(_, ch)| !ch.is_whitespace())
        .map(|(index, _)| index)
        .unwrap_or(value.len())
}

fn consume_spacing(rest: &str) -> usize {
    rest.char_indices()
        .find(|(_, ch)| *ch != ' ' && *ch != '\t')
        .map(|(index, _)| index)
        .unwrap_or(rest.len())
}

fn match_line_prefix(before: &str) -> Option<LinePrefixMatch> {
    let indent_len = leading_whitespace_len(before);
    let indent = &before[..indent_len];
    let rest = &before[indent_len..];

    // Task list item: ([-*+])[ \t]+\[([ xX])\][ \t]+(.*)
    if let Some(marker) = rest
        .chars()
        .next()
        .filter(|ch| matches!(ch, '-' | '*' | '+'))
    {
        let after_marker = &rest[marker.len_utf8()..];
        let spacing_len = consume_spacing(after_marker);
        if spacing_len > 0 {
            let spacing = &after_marker[..spacing_len];
            let after_spacing = &after_marker[spacing_len..];
            if let Some(after_bracket) = after_spacing
                .strip_prefix("[ ]")
                .or_else(|| after_spacing.strip_prefix("[x]"))
                .or_else(|| after_spacing.strip_prefix("[X]"))
            {
                let task_spacing_len = consume_spacing(after_bracket);
                if task_spacing_len > 0 {
                    let content = after_bracket[task_spacing_len..].to_string();
                    let next_prefix = format!("{indent}{marker}{spacing}[ ] ");
                    return Some(LinePrefixMatch {
                        content,
                        next_prefix,
                    });
                }
            }
        }
    }

    // Ordered list item: (\d+)([.)])[ \t]+(.*)
    let digits_len = rest
        .char_indices()
        .find(|(_, ch)| !ch.is_ascii_digit())
        .map(|(index, _)| index)
        .unwrap_or(rest.len());
    if digits_len > 0 {
        let after_digits = &rest[digits_len..];
        if let Some(delimiter) = after_digits
            .chars()
            .next()
            .filter(|ch| matches!(ch, '.' | ')'))
        {
            let after_delimiter = &after_digits[delimiter.len_utf8()..];
            let spacing_len = consume_spacing(after_delimiter);
            if spacing_len > 0 {
                let number = rest[..digits_len].parse::<u64>().unwrap_or(0);
                let next = number.saturating_add(1);
                let spacing = &after_delimiter[..spacing_len];
                let content = after_delimiter[spacing_len..].to_string();
                let next_prefix =
                    format!("{indent}{next}{delimiter}{}", spacing.replace('\t', "  "));
                return Some(LinePrefixMatch {
                    content,
                    next_prefix,
                });
            }
        }
    }

    // Unordered list item: ([-*+])[ \t]+(.*)
    if let Some(marker) = rest
        .chars()
        .next()
        .filter(|ch| matches!(ch, '-' | '*' | '+'))
    {
        let after_marker = &rest[marker.len_utf8()..];
        let spacing_len = consume_spacing(after_marker);
        if spacing_len > 0 {
            let spacing = &after_marker[..spacing_len];
            let content = after_marker[spacing_len..].to_string();
            let next_prefix = format!("{indent}{marker}{spacing}");
            return Some(LinePrefixMatch {
                content,
                next_prefix,
            });
        }
    }

    // Blockquote: >[ \t]?(.*)
    if let Some(after_quote) = rest.strip_prefix('>') {
        let content = if let Some(first) = after_quote.chars().next() {
            if first == ' ' || first == '\t' {
                &after_quote[first.len_utf8()..]
            } else {
                after_quote
            }
        } else {
            after_quote
        };
        return Some(LinePrefixMatch {
            content: content.to_string(),
            next_prefix: format!("{indent}> "),
        });
    }

    None
}

/// Applies basic Markdown list/quote continuation when Shift+Enter is pressed.
/// Returns `None` when the line is not a list/quote or the selection is not
/// collapsed so the default newline insertion can take over.
pub fn continue_markdown(
    text: &str,
    selection_start: usize,
    selection_end: usize,
) -> Option<MarkdownContinuation> {
    if selection_start != selection_end {
        return None;
    }
    let cursor = selection_start.min(text.len());
    if !text.is_char_boundary(cursor) {
        return None;
    }
    let line_start = text[..cursor]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    let line_end = text[cursor..]
        .find('\n')
        .map(|index| cursor + index)
        .unwrap_or(text.len());
    let before = &text[line_start..cursor];
    let after = &text[cursor..line_end];
    let matched = match_line_prefix(before)?;

    let empty_item = matched.content.trim().is_empty() && after.trim().is_empty();
    if empty_item {
        let mut value = String::with_capacity(text.len());
        value.push_str(&text[..line_start]);
        value.push_str(&text[line_end..]);
        return Some(MarkdownContinuation {
            value,
            selection_start: line_start,
            selection_end: line_start,
        });
    }

    let insertion = format!("\n{}", matched.next_prefix);
    let mut value = String::with_capacity(text.len() + insertion.len());
    value.push_str(&text[..cursor]);
    value.push_str(&insertion);
    value.push_str(after);
    value.push_str(&text[line_end..]);
    let next_cursor = cursor + insertion.len();
    Some(MarkdownContinuation {
        value,
        selection_start: next_cursor,
        selection_end: next_cursor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press_enter(value: &str) -> Option<MarkdownContinuation> {
        continue_markdown(value, value.len(), value.len())
    }

    #[test]
    fn increments_ordered_numbers_and_keeps_indentation() {
        let result = press_enter("1. 第一项").expect("ordered list continues");
        assert_eq!(result.value, "1. 第一项\n2. ");
        assert_eq!(result.selection_start, "1. 第一项\n2. ".len());
        assert_eq!(
            press_enter("  9) 第九项").map(|item| item.value),
            Some("  9) 第九项\n  10) ".to_string())
        );
        assert!(press_enter("1、第一项").is_none());
    }

    #[test]
    fn continues_unordered_task_and_quote_lines() {
        assert_eq!(
            press_enter("- 要点").map(|v| v.value),
            Some("- 要点\n- ".to_string())
        );
        assert_eq!(
            press_enter("* 要点").map(|v| v.value),
            Some("* 要点\n* ".to_string())
        );
        assert_eq!(
            press_enter("- [x] 已完成事项").map(|v| v.value),
            Some("- [x] 已完成事项\n- [ ] ".to_string())
        );
        assert_eq!(
            press_enter("> 引用内容").map(|v| v.value),
            Some("> 引用内容\n> ".to_string())
        );
    }

    #[test]
    fn exits_lists_on_empty_items() {
        let text = "1. 第一项\n2. ";
        let result = continue_markdown(text, text.len(), text.len()).expect("empty item exits");
        assert_eq!(result.value, "1. 第一项\n");
        assert_eq!(
            (result.selection_start, result.selection_end),
            ("1. 第一项\n".len(), "1. 第一项\n".len())
        );
        assert_eq!(
            continue_markdown("- ", 2, 2),
            Some(MarkdownContinuation {
                value: String::new(),
                selection_start: 0,
                selection_end: 0
            })
        );
        assert_eq!(
            continue_markdown("> ", 2, 2),
            Some(MarkdownContinuation {
                value: String::new(),
                selection_start: 0,
                selection_end: 0
            })
        );
    }

    #[test]
    fn splits_the_line_in_the_middle_of_an_item() {
        let text = "1. 第一项第二行";
        let cursor = "1. 第一项".len();
        let result = continue_markdown(text, cursor, cursor).expect("continues mid-line");
        assert_eq!(result.value, "1. 第一项\n2. 第二行");
        assert_eq!(result.selection_start, "1. 第一项\n2. ".len());
    }

    #[test]
    fn ignores_ordinary_lines_and_non_collapsed_selections() {
        assert!(press_enter("普通文本").is_none());
        assert!(continue_markdown("1. 第一项", 2, 4).is_none());
    }
}
