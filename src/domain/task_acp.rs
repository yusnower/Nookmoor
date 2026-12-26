//! Task ACP progress and child session summaries.
//!
//! Ported from the legacy `src/lib/taskAcp.ts`; the card no longer shows ACP
//! counts or child lists, they live in the detail drawer's ACP logs view.

use crate::state::stream::StreamDraft;
use nookmoor_core::models::{ChildAgent, PlanEntry, Task, ToolStep};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReportedProgress {
    pub completed: usize,
    pub total: usize,
    pub focus: Option<String>,
}

/// Tool calls and reported work items are independent. Never infer progress
/// from the reply text.
pub fn reported_progress(plan: &[PlanEntry]) -> ReportedProgress {
    let completed = plan
        .iter()
        .filter(|item| item.status == "completed")
        .count();
    let current = plan
        .iter()
        .find(|item| item.status == "in_progress")
        .or_else(|| plan.iter().find(|item| item.status == "pending"));
    let focus = current
        .map(|item| item.content.trim().to_string())
        .filter(|text| !text.is_empty());
    ReportedProgress {
        completed,
        total: plan.len(),
        focus,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskProgress {
    pub steps: Vec<ToolStep>,
    pub completed: usize,
    pub total: usize,
    pub focus: Option<String>,
    pub phase: Option<String>,
    pub uncertain: bool,
    pub unreported: bool,
}

/// Whether a finished task turn's persisted progress is incomplete without
/// cloning its step payloads just to compute a notification flag.
pub fn task_review_uncertain(task: &Task) -> bool {
    let reported = reported_progress(&task.plan);
    let unreported = task.steps.iter().any(|step| {
        matches!(
            step.status.as_str(),
            "unreported" | "pending" | "in_progress"
        )
    });
    reported.completed < reported.total || unreported
}

fn progress_step(step: &ToolStep) -> ToolStep {
    // Progress rows only render title + status; never retain a second copy of
    // raw tool payloads in card/drawer summaries.
    ToolStep {
        title: step.title.clone(),
        status: step.status.clone(),
        ..Default::default()
    }
}

/// Latest active plan/tool title shown on the board card.
pub fn task_active_step_title(task: &Task, draft: Option<&StreamDraft>) -> Option<String> {
    let steps = match draft {
        Some(draft) => draft.steps.as_slice(),
        None => task.steps.as_slice(),
    };
    steps
        .iter()
        .rev()
        .find(|step| step.status == "in_progress" || step.status == "pending")
        .map(|step| step.title.clone())
        .filter(|title| !title.trim().is_empty())
}

pub fn task_progress(task: &Task, status: &str, draft: Option<&StreamDraft>) -> TaskProgress {
    let live = draft.filter(|draft| draft.running);
    let plan: &[PlanEntry] = if status == "queued" {
        &[]
    } else {
        match live {
            Some(draft) => &draft.plan,
            None => &task.plan,
        }
    };
    let source_steps: &[ToolStep] = if status == "queued" {
        &[]
    } else {
        match live {
            Some(draft) => draft.steps.as_slice(),
            None => task.steps.as_slice(),
        }
    };
    let unreported = source_steps.iter().any(|step| {
        matches!(
            step.status.as_str(),
            "unreported" | "pending" | "in_progress"
        )
    });
    let steps = source_steps.iter().map(progress_step).collect();
    let progress = reported_progress(plan);
    let phase = if status == "running" {
        live.and_then(|draft| draft.phase.clone())
    } else {
        None
    };
    TaskProgress {
        steps,
        completed: progress.completed,
        total: progress.total,
        focus: progress.focus,
        phase,
        uncertain: status == "review" && (progress.completed < progress.total || unreported),
        unreported: status == "review" && unreported,
    }
}

#[derive(Clone, Debug, Default)]
pub struct TaskAcpSnapshot {
    /// Current (or most recent) turn's subagents, shared by card and drawer.
    pub subagents: Vec<ChildAgent>,
    /// Total subagents dispatched by the current/most recent turn.
    pub total: usize,
    /// Running subagents in the current/most recent turn.
    pub running: usize,
    pub running_children: Vec<ChildAgent>,
    /// Whether the main ACP turn itself is active.
    pub main_running: bool,
    /// Active ACP sessions including the main ACP (main + running subagents).
    pub active_sessions: usize,
}

/// Derive the displayed child status when a finished task still holds a stale
/// running child.
pub fn task_child_status(task: &Task, child: &ChildAgent, status: &str) -> String {
    if child.status != "running" {
        return child.status.clone();
    }
    match status {
        "running" | "waiting_approval" | "queued" => "running".to_string(),
        "review" | "done" => {
            if status == "done" && task.stop_reason.as_deref() == Some("manual") {
                "cancelled".to_string()
            } else {
                "done".to_string()
            }
        }
        "error" => "error".to_string(),
        "cancelled" => "cancelled".to_string(),
        _ => child.status.clone(),
    }
}

/// Identifies the active turn so a delayed stop confirmation cannot cancel a
/// newer turn.
pub fn active_task_turn_token(task: &Task, draft: Option<&StreamDraft>) -> String {
    if let Some(draft) = draft.filter(|draft| draft.running) {
        return format!("draft:{}", draft.turn_token);
    }
    format!(
        "task:{}:{}",
        task.id,
        task.started_at
            .as_deref()
            .or(task.session_id.as_deref())
            .unwrap_or("")
    )
}

pub fn task_acp_snapshot(
    task: &Task,
    draft: Option<&StreamDraft>,
    status: &str,
) -> TaskAcpSnapshot {
    let main_running = status == "running" || status == "waiting_approval";
    // A queued turn has not started and a live draft is the single source of
    // truth for the current turn, even while its child list is still empty.
    let subagents: Vec<ChildAgent> = if status == "queued" {
        Vec::new()
    } else if let Some(draft) = draft.filter(|draft| draft.running) {
        draft.subagents.clone()
    } else {
        task.subagents.clone()
    };
    let running_children: Vec<ChildAgent> = subagents
        .iter()
        .filter(|child| task_child_status(task, child, status) == "running")
        .cloned()
        .collect();
    let running = running_children.len();
    TaskAcpSnapshot {
        total: subagents.len(),
        running,
        running_children,
        main_running,
        active_sessions: usize::from(main_running) + running,
        subagents,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nookmoor_core::models::{AcpTarget, PermissionRequestInfo};
    use serde_json::json;

    fn child(id: &str, status: &str) -> ChildAgent {
        ChildAgent {
            id: id.into(),
            name: format!("Agent {id}"),
            task: Some(format!("Task {id}")),
            status: status.into(),
            progress: None,
            message: None,
            logs: vec![format!("log {id}")],
            started_at: None,
            updated_at: None,
        }
    }

    fn make_task(status: &str) -> Task {
        Task {
            id: "task_1".into(),
            bot_id: "bot_1".into(),
            title: "Task".into(),
            prompt: "Prompt".into(),
            model_id: "profile_opencode".into(),
            status: status.into(),
            created_at: "2026-01-01T00:00:00.000Z".into(),
            updated_at: "2026-01-01T00:00:00.000Z".into(),
            ..Default::default()
        }
    }

    fn make_draft() -> StreamDraft {
        StreamDraft {
            key: "task:task_1".into(),
            target: AcpTarget {
                kind: "task".into(),
                id: "task_1".into(),
            },
            running: true,
            cancelling: false,
            turn_token: "turn-token-1".into(),
            message_id: Some("turn_2".into()),
            finished: false,
            started_at: 100,
            assistant_text: String::new(),
            reasoning: String::new(),
            steps: Vec::new(),
            plan: Vec::new(),
            phase: None,
            subagents: Vec::new(),
            permission: None::<PermissionRequestInfo>,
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
    fn progress_distinguishes_finished_tools_and_honors_manual_completion() {
        let mut task = make_task("review");
        task.steps = vec![ToolStep {
            tool_call_id: "2:todo".into(),
            title: "Updating todo list".into(),
            status: "completed".into(),
            ..Default::default()
        }];
        task.plan = vec![
            PlanEntry {
                content: "Check".into(),
                status: "completed".into(),
                ..Default::default()
            },
            PlanEntry {
                content: "Validate".into(),
                status: "pending".into(),
                ..Default::default()
            },
            PlanEntry {
                content: "Edit".into(),
                status: "in_progress".into(),
                ..Default::default()
            },
        ];
        let progress = task_progress(&task, "review", None);
        assert_eq!(progress.completed, 1);
        assert_eq!(progress.total, 3);
        assert_eq!(progress.focus.as_deref(), Some("Edit"));
        assert!(progress.uncertain);
        assert!(!task_progress(&task, "done", None).uncertain);
        let empty = task_progress(&make_task("review"), "review", None);
        assert_eq!(empty.total, 0);
        assert!(!empty.uncertain);
    }

    #[test]
    fn progress_never_carries_over_previous_turn_while_queued_or_before_activity() {
        let mut task = make_task("queued");
        task.plan = vec![PlanEntry {
            content: "Old".into(),
            status: "completed".into(),
            ..Default::default()
        }];
        task.steps = vec![ToolStep {
            title: "Old tool".into(),
            status: "completed".into(),
            ..Default::default()
        }];
        let queued = task_progress(&task, "queued", None);
        assert_eq!(queued.total, 0);
        assert!(queued.steps.is_empty());
        let mut draft = make_draft();
        draft.phase = Some("background".into());
        let running = task_progress(&task, "running", Some(&draft));
        assert_eq!(running.total, 0);
        assert!(running.steps.is_empty());
        assert_eq!(running.phase.as_deref(), Some("background"));
        assert!(!running.uncertain);
    }

    #[test]
    fn progress_steps_drop_raw_payloads_and_track_the_active_title() {
        let mut task = make_task("running");
        task.steps = vec![ToolStep {
            tool_call_id: "1".into(),
            title: "Edit file".into(),
            status: "in_progress".into(),
            raw_input: Some(json!({"content": "x".repeat(4096)})),
            raw_output: Some(json!({"content": "y".repeat(4096)})),
            content: Some(json!({"text": "z".repeat(4096)})),
            ..Default::default()
        }];
        let progress = task_progress(&task, "running", None);
        assert_eq!(progress.steps.len(), 1);
        assert_eq!(progress.steps[0].title, "Edit file");
        assert_eq!(progress.steps[0].status, "in_progress");
        assert!(progress.steps[0].raw_input.is_none());
        assert!(progress.steps[0].raw_output.is_none());
        assert!(progress.steps[0].content.is_none());
        assert_eq!(
            task_active_step_title(&task, None).as_deref(),
            Some("Edit file")
        );
        let mut draft = make_draft();
        draft.steps.clear();
        draft.steps.push(ToolStep {
            title: "Search".into(),
            status: "pending".into(),
            ..Default::default()
        });
        assert_eq!(
            task_active_step_title(&task, Some(&draft)).as_deref(),
            Some("Search")
        );
    }

    #[test]
    fn active_turn_token_changes_for_delayed_stop_confirmation() {
        let mut task = make_task("running");
        task.started_at = Some("2026-01-01T00:00:00.000Z".into());
        let first = make_draft();
        let mut same_turn = make_draft();
        same_turn.running = true;
        same_turn.message_id = Some("turn_1".into());
        same_turn.turn_token = "token_1".into();
        let mut first_token = first.clone();
        first_token.turn_token = "token_1".into();
        let mut next_turn = make_draft();
        next_turn.turn_token = "token_2".into();
        next_turn.message_id = Some("turn_2".into());
        next_turn.started_at = 200;
        assert_eq!(
            active_task_turn_token(&task, Some(&first_token)),
            active_task_turn_token(&task, Some(&same_turn))
        );
        assert_ne!(
            active_task_turn_token(&task, Some(&first_token)),
            active_task_turn_token(&task, Some(&next_turn))
        );
    }

    #[test]
    fn active_turn_token_stays_stable_for_primed_queued_turn_and_falls_back_to_started_at() {
        let queued = make_task("queued");
        let mut primed = make_draft();
        primed.message_id = None;
        let mut started = make_draft();
        started.message_id = Some("turn_1".into());
        started.started_at = 200;
        assert_eq!(
            active_task_turn_token(&queued, Some(&primed)),
            active_task_turn_token(&queued, Some(&started))
        );
        let mut task = make_task("running");
        task.started_at = Some("2026-01-01T00:00:00.000Z".into());
        let mut renamed = make_task("queued");
        renamed.started_at = Some("2026-01-01T00:00:00.000Z".into());
        renamed.updated_at = "2026-12-31T23:59:59.000Z".into();
        assert_eq!(
            active_task_turn_token(&task, None),
            active_task_turn_token(&renamed, None)
        );
        assert!(active_task_turn_token(&task, None).contains("2026-01-01T00:00:00.000Z"));
        let mut shifted = task.clone();
        shifted.started_at = Some("2026-01-02T00:00:00.000Z".into());
        assert_ne!(
            active_task_turn_token(&task, None),
            active_task_turn_token(&shifted, None)
        );
    }

    #[test]
    fn child_status_tracks_active_and_settled_turns() {
        let stale = child("stale", "running");
        for status in ["running", "waiting_approval", "queued"] {
            let task = make_task(status);
            assert_eq!(task_child_status(&task, &stale, status), "running");
        }
        assert_eq!(
            task_child_status(&make_task("review"), &stale, "review"),
            "done"
        );
        assert_eq!(
            task_child_status(&make_task("done"), &stale, "done"),
            "done"
        );
        let mut manual = make_task("done");
        manual.stop_reason = Some("manual".into());
        assert_eq!(task_child_status(&manual, &stale, "done"), "cancelled");
        assert_eq!(
            task_child_status(&make_task("error"), &stale, "error"),
            "error"
        );
        assert_eq!(
            task_child_status(&make_task("cancelled"), &stale, "cancelled"),
            "cancelled"
        );
        let done = child("done", "done");
        assert_eq!(
            task_child_status(&make_task("error"), &done, "error"),
            "done"
        );
    }

    #[test]
    fn acp_snapshot_uses_live_draft_and_counts_only_active_sessions() {
        let mut task = make_task("running");
        task.subagents = vec![child("old", "done")];
        let mut draft = make_draft();
        draft.subagents = vec![
            child("a", "done"),
            child("b", "running"),
            child("c", "running"),
        ];
        let snapshot = task_acp_snapshot(&task, Some(&draft), "running");
        assert_eq!(
            snapshot
                .subagents
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
        assert_eq!(snapshot.total, 3);
        assert_eq!(snapshot.running, 2);
        assert_eq!(
            snapshot
                .running_children
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "c"]
        );
        assert!(snapshot.main_running);
        assert_eq!(snapshot.active_sessions, 3);
    }

    #[test]
    fn acp_snapshot_handles_empty_draft_queued_and_terminal_targets() {
        let empty_running =
            task_acp_snapshot(&make_task("running"), Some(&make_draft()), "running");
        assert_eq!(empty_running.total, 0);
        assert_eq!(empty_running.running, 0);
        assert!(empty_running.main_running);
        assert_eq!(empty_running.active_sessions, 1);

        let mut task = make_task("running");
        task.subagents = vec![child("old_1", "done"), child("old_2", "done")];
        let mut new_draft = make_draft();
        new_draft.subagents = Vec::new();
        let snapshot = task_acp_snapshot(&task, Some(&new_draft), "running");
        assert_eq!(snapshot.total, 0);
        assert_eq!(snapshot.active_sessions, 1);

        let mut single = make_draft();
        single.subagents = vec![child("new_1", "running")];
        let snapshot = task_acp_snapshot(&task, Some(&single), "running");
        assert_eq!(snapshot.total, 1);
        assert_eq!(snapshot.running, 1);
        assert_eq!(snapshot.active_sessions, 2);

        let mut queued = make_task("queued");
        queued.subagents = vec![child("stale_1", "done"), child("stale_2", "done")];
        let mut primed = make_draft();
        primed.message_id = None;
        let snapshot = task_acp_snapshot(&queued, Some(&primed), "queued");
        assert!(snapshot.subagents.is_empty());
        assert_eq!(snapshot.total, 0);
        assert!(!snapshot.main_running);
        assert_eq!(snapshot.active_sessions, 0);
    }

    #[test]
    fn acp_snapshot_zeroes_residual_running_children_for_inactive_tasks() {
        let children = vec![
            child("a", "done"),
            child("b", "cancelled"),
            child("stale", "running"),
        ];
        let mut task = make_task("review");
        task.subagents = children.clone();
        let snapshot = task_acp_snapshot(&task, None, "review");
        assert_eq!(snapshot.total, 3);
        assert_eq!(snapshot.running, 0);
        assert!(snapshot.running_children.is_empty());
        assert!(!snapshot.main_running);
        assert_eq!(snapshot.active_sessions, 0);
        assert_eq!(
            children
                .iter()
                .map(|child| task_child_status(&task, child, "review"))
                .collect::<Vec<_>>(),
            vec!["done", "cancelled", "done"]
        );

        let mut waiting = make_task("waiting_approval");
        waiting.subagents = vec![child("a", "running")];
        let snapshot = task_acp_snapshot(&waiting, None, "waiting_approval");
        assert_eq!(snapshot.running, 1);
        assert_eq!(snapshot.active_sessions, 2);

        for status in ["done", "error", "cancelled"] {
            let mut terminal = make_task(status);
            terminal.subagents = vec![child("a", "running")];
            let snapshot = task_acp_snapshot(&terminal, None, status);
            assert_eq!(snapshot.total, 1);
            assert_eq!(snapshot.running, 0);
            assert_eq!(snapshot.active_sessions, 0);
        }
    }

    #[test]
    fn progress_ignores_unreported_tools_outside_review() {
        let mut task = make_task("review");
        task.steps = vec![ToolStep {
            title: "Bash".into(),
            status: "unreported".into(),
            raw_input: Some(json!({"command": "ls"})),
            ..Default::default()
        }];
        let progress = task_progress(&task, "review", None);
        assert!(progress.uncertain);
        assert!(progress.unreported);
        assert!(!task_progress(&task, "running", None).uncertain);
    }
}
