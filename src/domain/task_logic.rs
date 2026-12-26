//! Pure task card/board decisions: effective status and action availability.
//!
//! Keeping these rules out of the view makes the card contract directly
//! testable (which statuses expose stop/complete/retry actions and menus).

use crate::state::stream::{DraftLive, StreamDraft};
use nookmoor_core::models::Task;

pub const ACTIVE_STATUSES: [&str; 3] = ["running", "queued", "waiting_approval"];

pub fn is_active_task_status(status: &str) -> bool {
    ACTIVE_STATUSES.contains(&status)
}

/// The status actually shown on cards and in the drawer: a live draft wins
/// over the persisted snapshot, except for a primed queued turn which keeps
/// showing `queued` until the backend starts it.
pub fn effective_task_status(task: &Task, draft: Option<&StreamDraft>) -> String {
    effective_task_status_live(&task.status, draft.map(StreamDraft::live))
}

/// Lightweight twin of [`effective_task_status`] for callers that only have a
/// draft's live projection and must not clone its streamed payloads.
pub fn effective_task_status_live(task_status: &str, live: Option<DraftLive>) -> String {
    if let Some(draft) = live.filter(|draft| draft.running) {
        if !draft.has_message && task_status == "queued" {
            return "queued".to_string();
        }
        return if draft.has_permission {
            "waiting_approval".to_string()
        } else {
            "running".to_string()
        };
    }
    task_status.to_string()
}

/// Legacy `TASK_STATUS_LABEL` i18n keys.
pub fn task_status_label_key(status: &str) -> &'static str {
    match status {
        "queued" => "status.queued",
        "running" => "status.executing",
        "waiting_approval" => "status.approval",
        "review" => "status.review",
        "done" => "status.done",
        "error" => "status.error",
        "cancelled" => "status.cancelled",
        _ => "status.waiting",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimaryAction {
    Stop { cancelling: bool },
    Complete { uncertain: bool },
    Retry,
    Passive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardMenuAction {
    AppendMessage,
    StopEarly,
    Retry,
    Complete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardActions {
    pub primary: PrimaryAction,
    pub menu: Vec<CardMenuAction>,
}

/// Action group rules (ARCHITECTURE §5.2):
/// - active/queued/approval: primary stop, menu "stop early"
/// - review: primary complete with flag, menu append/retry
/// - error/cancelled: primary retry, menu append/complete
/// - done: passive completed status, menu append/retry
pub fn card_actions(status: &str, uncertain: bool, cancelling: bool) -> CardActions {
    let menu = if is_active_task_status(status) {
        vec![CardMenuAction::AppendMessage, CardMenuAction::StopEarly]
    } else if status == "review" {
        vec![CardMenuAction::AppendMessage, CardMenuAction::Retry]
    } else if matches!(status, "error" | "cancelled") {
        vec![CardMenuAction::AppendMessage, CardMenuAction::Complete]
    } else {
        vec![CardMenuAction::AppendMessage, CardMenuAction::Retry]
    };
    let primary = if is_active_task_status(status) {
        PrimaryAction::Stop { cancelling }
    } else if status == "review" {
        PrimaryAction::Complete { uncertain }
    } else if matches!(status, "error" | "cancelled") {
        PrimaryAction::Retry
    } else {
        PrimaryAction::Passive
    };
    CardActions { primary, menu }
}

/// Header "more" menu: always allows opening details and deleting; editing
/// tags stays available as in the legacy card.
#[cfg(test)]
pub const HEADER_MENU_ACTIONS: [&str; 3] = ["view", "edit_tags", "delete"];

/// The stop confirmation's expected token must match both before confirming
/// and right before issuing cancel, so a turn that ended and restarted while
/// the dialog was open is never stopped by accident.
pub fn stop_is_current(
    expected_token: &str,
    latest_task: &Task,
    latest_draft: Option<&StreamDraft>,
) -> bool {
    let status = effective_task_status(latest_task, latest_draft);
    if !is_active_task_status(&status) {
        return false;
    }
    if latest_draft.is_some_and(|draft| draft.cancelling) {
        return false;
    }
    crate::domain::task_acp::active_task_turn_token(latest_task, latest_draft) == expected_token
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::stream::StreamDraft;
    use nookmoor_core::models::{AcpTarget, PermissionRequestInfo};

    fn task(status: &str) -> Task {
        Task {
            id: "task_1".into(),
            bot_id: "bot_1".into(),
            title: "Task".into(),
            prompt: "Prompt".into(),
            status: status.into(),
            ..Default::default()
        }
    }

    fn draft(running: bool) -> StreamDraft {
        StreamDraft {
            key: "task:task_1".into(),
            target: AcpTarget {
                kind: "task".into(),
                id: "task_1".into(),
            },
            running,
            cancelling: false,
            turn_token: "turn-1".into(),
            message_id: Some("message-1".into()),
            finished: false,
            started_at: 100,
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
            last_activity_at: 100,
            touched: false,
        }
    }

    #[test]
    fn live_status_projection_matches_the_full_draft() {
        let task = task("queued");
        let mut draft = draft(true);
        draft.message_id = None;
        assert_eq!(
            effective_task_status(&task, Some(&draft)),
            effective_task_status_live(&task.status, Some(draft.live()))
        );
        draft.message_id = Some("m1".into());
        assert_eq!(
            effective_task_status(&task, Some(&draft)),
            effective_task_status_live(&task.status, Some(draft.live()))
        );
        draft.permission = Some(PermissionRequestInfo::default());
        assert_eq!(
            effective_task_status(&task, Some(&draft)),
            effective_task_status_live(&task.status, Some(draft.live()))
        );
        draft.running = false;
        assert_eq!(
            effective_task_status(&task, Some(&draft)),
            effective_task_status_live(&task.status, Some(draft.live()))
        );
        assert_eq!(
            effective_task_status(&task, None),
            effective_task_status_live(&task.status, None)
        );
    }

    #[test]
    fn active_cards_expose_stop_primary_and_stop_early_menu() {
        for status in ["running", "queued", "waiting_approval"] {
            let actions = card_actions(status, false, false);
            assert_eq!(actions.primary, PrimaryAction::Stop { cancelling: false });
            assert_eq!(
                actions.menu,
                vec![CardMenuAction::AppendMessage, CardMenuAction::StopEarly]
            );
        }
        assert_eq!(
            card_actions("running", false, true).primary,
            PrimaryAction::Stop { cancelling: true }
        );
    }

    #[test]
    fn review_card_exposes_flagged_complete_primary() {
        let actions = card_actions("review", true, false);
        assert_eq!(actions.primary, PrimaryAction::Complete { uncertain: true });
        assert_eq!(
            actions.menu,
            vec![CardMenuAction::AppendMessage, CardMenuAction::Retry]
        );
    }

    #[test]
    fn error_and_cancelled_cards_retry_and_offer_append_and_complete() {
        for status in ["error", "cancelled"] {
            let actions = card_actions(status, false, false);
            assert_eq!(actions.primary, PrimaryAction::Retry);
            assert_eq!(
                actions.menu,
                vec![CardMenuAction::AppendMessage, CardMenuAction::Complete]
            );
        }
    }

    #[test]
    fn done_card_is_passive_and_offers_append_and_retry_only() {
        let actions = card_actions("done", false, false);
        assert_eq!(actions.primary, PrimaryAction::Passive);
        assert_eq!(
            actions.menu,
            vec![CardMenuAction::AppendMessage, CardMenuAction::Retry]
        );
        assert!(!actions.menu.contains(&CardMenuAction::Complete));
        assert!(!actions.menu.contains(&CardMenuAction::StopEarly));
    }

    #[test]
    fn effective_status_prefers_live_draft_but_keeps_primed_queued() {
        let running = task("running");
        assert_eq!(effective_task_status(&running, None), "running");
        let mut live = draft(true);
        assert_eq!(effective_task_status(&running, Some(&live)), "running");
        live.permission = Some(PermissionRequestInfo::default());
        assert_eq!(
            effective_task_status(&running, Some(&live)),
            "waiting_approval"
        );
        let queued = task("queued");
        let mut primed = draft(true);
        primed.message_id = None;
        assert_eq!(effective_task_status(&queued, Some(&primed)), "queued");
        assert_eq!(
            effective_task_status(&task("done"), Some(&draft(false))),
            "done"
        );
    }

    #[test]
    fn stop_confirmation_requires_same_active_turn_and_not_already_cancelling() {
        let running = task("running");
        let live = draft(true);
        let token = crate::domain::task_acp::active_task_turn_token(&running, Some(&live));
        assert!(stop_is_current(&token, &running, Some(&live)));
        let done = task("done");
        assert!(!stop_is_current(&token, &done, None));
        let mut newer = live.clone();
        newer.turn_token = "turn-2".into();
        assert!(!stop_is_current(&token, &running, Some(&newer)));
        let mut cancelling = live.clone();
        cancelling.cancelling = true;
        assert!(!stop_is_current(&token, &running, Some(&cancelling)));
    }

    #[test]
    fn header_menu_always_exposes_view_details_and_delete() {
        assert!(HEADER_MENU_ACTIONS.contains(&"view"));
        assert!(HEADER_MENU_ACTIONS.contains(&"delete"));
    }
}
