//! Task status filters, ported from `src/lib/taskFilters.ts`.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TaskFilterKey {
    Unfinished,
    Active,
    Approval,
    Done,
    Error,
}

pub const TASK_FILTERS: [TaskFilterKey; 5] = [
    TaskFilterKey::Unfinished,
    TaskFilterKey::Active,
    TaskFilterKey::Approval,
    TaskFilterKey::Done,
    TaskFilterKey::Error,
];

impl TaskFilterKey {
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Unfinished => "status.unfinished",
            Self::Active => "status.active",
            Self::Approval => "status.approval",
            Self::Done => "status.done",
            Self::Error => "status.error",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unfinished => "unfinished",
            Self::Active => "active",
            Self::Approval => "approval",
            Self::Done => "done",
            Self::Error => "error",
        }
    }
}

pub fn task_matches_filter(status: &str, filter: TaskFilterKey) -> bool {
    match filter {
        TaskFilterKey::Active => status == "running" || status == "queued",
        TaskFilterKey::Approval => status == "waiting_approval",
        TaskFilterKey::Done => status == "done",
        TaskFilterKey::Error => status == "error" || status == "cancelled",
        TaskFilterKey::Unfinished => status != "done",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_unfinished_includes_everything_except_done() {
        for status in [
            "queued",
            "running",
            "waiting_approval",
            "review",
            "error",
            "cancelled",
        ] {
            assert!(
                task_matches_filter(status, TaskFilterKey::Unfinished),
                "{status}"
            );
        }
        assert!(!task_matches_filter("done", TaskFilterKey::Unfinished));
    }

    #[test]
    fn filters_group_statuses_like_the_legacy_helpers() {
        assert!(task_matches_filter("running", TaskFilterKey::Active));
        assert!(task_matches_filter("queued", TaskFilterKey::Active));
        assert!(!task_matches_filter("review", TaskFilterKey::Active));
        assert!(task_matches_filter(
            "waiting_approval",
            TaskFilterKey::Approval
        ));
        assert!(task_matches_filter("done", TaskFilterKey::Done));
        assert!(!task_matches_filter("review", TaskFilterKey::Done));
        assert!(task_matches_filter("error", TaskFilterKey::Error));
        assert!(task_matches_filter("cancelled", TaskFilterKey::Error));
        assert!(!task_matches_filter("cancelled", TaskFilterKey::Done));
    }
}
