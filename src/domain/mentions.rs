//! Port of the legacy `src/lib/projectMentions.ts`.
//!
//! All offsets are UTF-8 byte offsets into the composer value, matching NSH's
//! text input selection ranges.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionQuery {
    /// Byte index of the triggering `@`.
    pub start: usize,
    /// Byte index of the caret right after the query.
    pub end: usize,
    /// Text between `@` and the caret (never contains whitespace).
    pub query: String,
}

const MAX_QUERY_LENGTH: usize = 80;

fn is_email_local_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '%' | '+' | '-')
}

pub fn find_mention_query(value: &str, caret: usize) -> Option<MentionQuery> {
    if value.is_empty() {
        return None;
    }
    let position = caret.min(value.len());
    if !value.is_char_boundary(position) || position == 0 {
        return None;
    }
    let at = value[..position].rfind('@')?;
    if at > 0 {
        let previous = value[..at].chars().next_back()?;
        if is_email_local_char(previous) {
            return None;
        }
    }
    let query = &value[at + 1..position];
    if query.chars().count() > MAX_QUERY_LENGTH {
        return None;
    }
    if query.chars().any(char::is_whitespace) {
        return None;
    }
    Some(MentionQuery {
        start: at,
        end: position,
        query: query.to_string(),
    })
}

/// Removes only the `@query` segment; surrounding text stays intact and the
/// caret lands where `@` used to be. The chosen file becomes a separate chip.
pub fn apply_mention_selection(
    value: &str,
    mention: &MentionQuery,
    _path: &str,
) -> (String, usize) {
    let start = mention.start.min(value.len());
    let end = mention.end.min(value.len());
    let mut next = String::with_capacity(value.len());
    next.push_str(&value[..start]);
    next.push_str(&value[end..]);
    (next, start)
}

/// Replaces the `@query` segment with a selected Bot mention and moves the
/// caret past the trailing space so the menu stays closed.
pub fn apply_bot_mention_selection(
    value: &str,
    mention: &MentionQuery,
    bot_name: &str,
) -> (String, usize) {
    let (mut next, caret) = apply_mention_selection(value, mention, bot_name);
    let inserted = format!("@{bot_name} ");
    next.insert_str(caret, &inserted);
    (next, caret + inserted.len())
}

/// Inserts `@` at the selection (or caret), adding a space when it would look
/// like an email address.
pub fn insert_mention_trigger(
    value: &str,
    selection_start: usize,
    selection_end: usize,
) -> (String, usize, usize) {
    let start = selection_start.min(value.len());
    let end = selection_end.max(start).min(value.len());
    let before = &value[..start];
    let after = &value[end..];
    let prefix = before
        .chars()
        .next_back()
        .filter(|ch| is_email_local_char(*ch))
        .map(|_| " ")
        .unwrap_or("");
    let inserted = format!("{prefix}@");
    let mut next = String::with_capacity(value.len() + inserted.len());
    next.push_str(before);
    next.push_str(&inserted);
    next.push_str(after);
    let caret = start + inserted.len();
    (next, caret, caret - 1)
}

pub fn mention_signature(mention: &MentionQuery) -> String {
    format!("{}:{}:{}", mention.start, mention.end, mention.query)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_at_mention_queries_in_various_positions() {
        assert_eq!(
            find_mention_query("@", 1),
            Some(MentionQuery {
                start: 0,
                end: 1,
                query: String::new()
            })
        );
        let text = "请看 @home";
        assert_eq!(
            find_mention_query(text, text.len()),
            Some(MentionQuery {
                start: 7,
                end: text.len(),
                query: "home".into()
            })
        );
        let text = "请看看@src/pages/home.tsx";
        assert_eq!(
            find_mention_query(text, text.len()),
            Some(MentionQuery {
                start: 9,
                end: text.len(),
                query: "src/pages/home.tsx".into()
            })
        );
        let text = "打开@设计规范.md";
        assert_eq!(
            find_mention_query(text, text.len()),
            Some(MentionQuery {
                start: 6,
                end: text.len(),
                query: "设计规范.md".into()
            })
        );
    }

    #[test]
    fn ignores_emails_and_whitespace_or_newline_ended_queries() {
        assert!(find_mention_query("foo@bar.com", 11).is_none());
        assert!(find_mention_query("user.name+tag@example", 22).is_none());
        assert!(find_mention_query("@home next", 10).is_none());
        assert!(find_mention_query("@home\nnext", 10).is_none());
        assert!(find_mention_query("plain text", 10).is_none());
        let too_long = format!("@{}", "a".repeat(81));
        assert!(find_mention_query(&too_long, too_long.len()).is_none());
    }

    #[test]
    fn removes_only_the_query_segment() {
        let text = "请看@home这个文件";
        let caret = "请看@home".len();
        let mention = find_mention_query(text, caret).expect("query detected");
        assert_eq!(
            mention,
            MentionQuery {
                start: 6,
                end: caret,
                query: "home".into()
            }
        );
        assert_eq!(
            apply_mention_selection(text, &mention, "src/pages/home.tsx"),
            ("请看这个文件".to_string(), 6)
        );
        let text = "看看 @设计";
        let mention = find_mention_query(text, text.len()).expect("query detected");
        assert_eq!(
            apply_mention_selection(text, &mention, "docs/设计规范.md"),
            ("看看 ".to_string(), "看看 ".len())
        );
    }

    #[test]
    fn inserts_bot_mention_with_trailing_space() {
        let text = "问问 @for";
        let mention = find_mention_query(text, text.len()).expect("query detected");
        assert_eq!(
            apply_bot_mention_selection(text, &mention, "Forge"),
            ("问问 @Forge ".to_string(), "问问 @Forge ".len())
        );
        assert_eq!(
            apply_bot_mention_selection(
                "@",
                &MentionQuery {
                    start: 0,
                    end: 1,
                    query: String::new()
                },
                "Atlas"
            ),
            ("@Atlas ".to_string(), 7)
        );
    }

    #[test]
    fn inserts_trigger_without_breaking_emails() {
        assert_eq!(insert_mention_trigger("", 0, 0), ("@".to_string(), 1, 0));
        assert_eq!(
            insert_mention_trigger("看看", 6, 6),
            ("看看@".to_string(), 7, 6)
        );
        let (value, caret, start) = insert_mention_trigger("hello", 5, 5);
        assert_eq!((value.as_str(), caret, start), ("hello @", 7, 6));
        assert_eq!(
            find_mention_query(&value, caret),
            Some(MentionQuery {
                start: 6,
                end: 7,
                query: String::new()
            })
        );
    }
}
