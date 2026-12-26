//! Kimi can acknowledge a prompt before its background Bash result starts an autonomous turn.
//! A long foreground Bash can also detach without run_in_background.
mod boundary;
use boundary::{Boundary, Cursor};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::{timeout_at, Instant};

const BACKGROUND_QUIET_LIMIT: Duration = Duration::from_secs(30 * 60);
const BUSY_WITHOUT_ACTIVITY_LIMIT: Duration = Duration::from_secs(60);
const OUTPUT_BUFFER_WINDOW: Duration = Duration::from_millis(250);
const PLAN_PROBE_WINDOW: Duration = Duration::from_secs(20);

pub(super) const BUSY_UNDELIVERED: &str =
    "Kimi 正在处理上一轮，本条消息未送达。请在上一轮结束后重试。";
const BACKGROUND_UNKNOWN: &str =
    "Kimi 未报告可确认的后台收尾，后台命令退出状态未知。请在原会话核对后续结果。";
const BACKGROUND_FAILED: &str = "Kimi 报告后台工具失败。请在原会话查看工具记录。";

pub(super) fn is_busy(error: &Value) -> bool {
    match error.pointer("/data/code") {
        Some(code) => code.as_str() == Some("turn.agent_busy"),
        None => {
            error.get("code").and_then(Value::as_i64) == Some(-32600)
                && error.get("message").and_then(Value::as_str)
                    == Some("Invalid request: another turn is already in progress")
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Output {
    Ignore,
    Buffer,
    Stream,
}

#[derive(Default)]
struct Activity {
    seen: bool,
    ended: bool,
}

#[derive(Default)]
struct BackgroundActivity {
    follow: Follow,
    // A launch during a continuation cannot be credited by that continuation.
    eligible: Option<HashSet<String>>,
    credited_candidates: HashSet<String>,
    boundaries: usize,
}

#[derive(Default, PartialEq, Eq)]
enum Follow {
    #[default]
    Tools,
    Checking,
    Background,
    Next,
    Streaming,
}

impl BackgroundActivity {
    fn explicit_terminal(&mut self, id: &str) {
        // A correlated tool result may be the same result covered by an earlier anonymous
        // boundary. Account for the possible overlap before giving the explicit result credit.
        if self.credited_candidates.remove(id) {
            self.boundaries = self.boundaries.saturating_sub(1);
            if self.boundaries == 0 {
                self.credited_candidates.clear();
            }
        }
        if let Some(eligible) = &mut self.eligible {
            if eligible.contains(id) {
                eligible.clear();
            }
        }
    }

    fn end_cycle(&mut self) {
        if let Some(eligible) = self.eligible.take().filter(|ids| !ids.is_empty()) {
            // The native continuation can span more cycles than there were launches.
            // An extra cycle must not create credit for a future launch.
            if self.boundaries >= eligible.len() {
                return;
            }
            self.boundaries += 1;
            self.credited_candidates.extend(eligible);
        }
    }
}

enum Phase {
    Idle(Activity),
    Prompt {
        id: u64,
        muted: bool,
        released: bool,
        buffer_until: Option<Instant>,
        activity: Activity,
    },
    Background(BackgroundActivity),
    Busy {
        activity: Activity,
        released: bool,
    },
}

struct State {
    phase: Phase,
    cursor: Option<Cursor>,
    observed_turn: Option<u64>,
    boundary: Option<Boundary>,
    open_plan: bool,
    executing: HashSet<String>,
    reused: bool,
    skip_prompt_usage: bool,
    bash_calls: HashSet<String>,
    requested_background: HashSet<String>,
    seen_background: HashSet<String>,
    pending: HashSet<String>,
    unreported: HashSet<String>,
    failed: bool,
    last_activity: Instant,
}

impl State {
    fn follow(&mut self) -> Follow {
        let boundary = self.boundary.take();
        self.observed_turn = None;
        match boundary {
            Some(Boundary::Next) => Follow::Next,
            Some(Boundary::Background) => Follow::Background,
            Some(Boundary::Failed) => {
                self.failed = true;
                self.unreported.extend(self.pending.drain());
                Follow::Tools
            }
            Some(Boundary::Final) => Follow::Tools,
            // Without native metadata, a foreground Bash still executing at a turn
            // boundary needs the same conservative accounting as an explicit launch.
            None if !self.executing.is_empty() => {
                self.seen_background.extend(self.executing.iter().cloned());
                self.pending.extend(self.executing.drain());
                Follow::Tools
            }
            None if self.open_plan && self.pending.is_empty() => Follow::Checking,
            None => Follow::Tools,
        }
    }

    fn output(&self) -> Output {
        match self.phase {
            Phase::Prompt { muted: true, .. } => Output::Buffer,
            Phase::Prompt { .. } | Phase::Background(_) => Output::Stream,
            _ => Output::Ignore,
        }
    }

    fn note_tool(&mut self, update: &Value) {
        let Some(id) = update
            .get("toolCallId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        else {
            return;
        };
        if let Some((turn, _)) = id.split_once(':') {
            if let Ok(turn) = turn.parse::<u64>() {
                self.observed_turn = Some(
                    self.observed_turn
                        .map_or(turn, |previous| previous.max(turn)),
                );
            }
        }
        if update.get("kind").and_then(Value::as_str) == Some("execute")
            || update
                .get("title")
                .and_then(Value::as_str)
                .is_some_and(|title| title == "Bash" || title.starts_with("Starting background: "))
        {
            self.bash_calls.insert(id.to_owned());
        }
        if let Some(background) = update
            .pointer("/rawInput/run_in_background")
            .and_then(Value::as_bool)
        {
            if background
                && update
                    .pointer("/rawInput/command")
                    .and_then(Value::as_str)
                    .is_some()
            {
                self.requested_background.insert(id.to_owned());
            } else {
                self.requested_background.remove(id);
            }
        }
        match update.get("status").and_then(Value::as_str) {
            Some(status @ ("completed" | "failed" | "cancelled")) => {
                self.executing.remove(id);
                self.bash_calls.remove(id);
                self.requested_background.remove(id);
                let was_pending = self.pending.remove(id);
                if was_pending {
                    if let Phase::Background(activity) = &mut self.phase {
                        activity.explicit_terminal(id);
                        self.failed |= status != "completed";
                    }
                }
            }
            Some("in_progress") if self.bash_calls.contains(id) => {
                if !self.requested_background.contains(id)
                    && update
                        .pointer("/rawInput/command")
                        .and_then(Value::as_str)
                        .is_some()
                {
                    self.executing.insert(id.to_owned());
                }
                if self.requested_background.contains(id)
                    && self.seen_background.insert(id.to_owned())
                {
                    self.pending.insert(id.to_owned());
                }
            }
            _ => {}
        }
    }
}

/// Owned by one live root session. Only the stdout reader advances protocol boundaries.
pub(super) struct KimiTask {
    state: Mutex<State>,
    changed: Notify,
}

impl KimiTask {
    pub(super) fn new(restored: bool) -> Self {
        Self {
            state: Mutex::new(State {
                phase: Phase::Idle(Activity::default()),
                cursor: None,
                observed_turn: None,
                boundary: None,
                open_plan: false,
                executing: HashSet::new(),
                reused: restored,
                skip_prompt_usage: false,
                bash_calls: HashSet::new(),
                requested_background: HashSet::new(),
                seen_background: HashSet::new(),
                pending: HashSet::new(),
                unreported: HashSet::new(),
                failed: false,
                last_activity: Instant::now(),
            }),
            changed: Notify::new(),
        }
    }

    pub(super) async fn prepare(&self, cwd: &Path, id: &str) {
        let cwd = cwd.to_owned();
        let id = id.to_owned();
        let cursor = tokio::task::spawn_blocking(move || {
            #[cfg(not(test))]
            let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
            #[cfg(test)]
            let home = cwd.as_os_str();
            Cursor::open(Path::new(&home), &cwd, &id)
        })
        .await
        .ok()
        .flatten();
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .cursor = cursor;
    }

    // Invoked serially by the stdout reader, before advancing a prompt or usage boundary.
    pub(super) async fn check_boundary(&self, prompt: Option<u64>) {
        let (cursor, observed) = {
            let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            match state.phase {
                Phase::Prompt { id, .. } if Some(id) == prompt => {}
                Phase::Background(_) if prompt.is_none() && !state.skip_prompt_usage => {}
                _ => return,
            }
            (state.cursor.take(), state.observed_turn)
        };
        if let Some(cursor) = cursor {
            if let Some((cursor, boundary)) = cursor.poll(observed).await {
                let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
                state.cursor = Some(cursor);
                state.boundary = boundary;
            }
        }
    }

    pub(super) fn waiting_for(&self) -> Option<&'static str> {
        match &self
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .phase
        {
            Phase::Background(activity) => match activity.follow {
                Follow::Checking => Some("checking"),
                Follow::Next => Some("continuing"),
                Follow::Background | Follow::Tools => Some("background"),
                Follow::Streaming => None,
            },
            _ => None,
        }
    }

    pub(super) fn begin(&self, id: u64) {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let phase = std::mem::replace(&mut state.phase, Phase::Idle(Activity::default()));
        let activity = match phase {
            Phase::Idle(activity) if activity.seen => Activity {
                seen: true,
                ended: false,
            },
            _ => Activity::default(),
        };
        state.phase = Phase::Prompt {
            id,
            muted: state.reused || activity.seen,
            released: false,
            buffer_until: None,
            activity,
        };
        state.reused = true;
        state.open_plan = false;
        state.observed_turn = None;
        state.boundary = None;
        state.executing.clear();
        state.bash_calls.clear();
        state.requested_background.clear();
        state.seen_background.clear();
        state.pending.clear();
        state.unreported.clear();
        state.failed = false;
        state.last_activity = Instant::now();
    }

    pub(super) fn response(&self, id: u64, result: Option<&Value>, busy: bool) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let Phase::Prompt {
            id: prompt_id,
            muted,
            released,
            ..
        } = state.phase
        else {
            return false;
        };
        if id != prompt_id {
            return false;
        }
        let Phase::Prompt { activity, .. } =
            std::mem::replace(&mut state.phase, Phase::Idle(Activity::default()))
        else {
            unreachable!();
        };
        state.last_activity = Instant::now();
        state.phase = if busy {
            Phase::Busy { activity, released }
        } else {
            let ended = result
                .and_then(|value| value.get("stopReason"))
                .and_then(Value::as_str)
                == Some("end_turn");
            if ended {
                state.skip_prompt_usage = true;
            }
            let follow = state.follow();
            if ended && (follow != Follow::Tools || !state.pending.is_empty()) {
                Phase::Background(BackgroundActivity {
                    follow,
                    ..Default::default()
                })
            } else {
                Phase::Idle(Activity::default())
            }
        };
        self.changed.notify_one();
        muted && result.is_some()
    }

    pub(super) fn output(&self, kind: &str, update: &Value) -> Output {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if matches!(kind, "tool_call" | "tool_call_update")
            && matches!(
                update.get("status").and_then(Value::as_str),
                Some("pending" | "in_progress")
            )
            && update
                .get("toolCallId")
                .and_then(Value::as_str)
                .is_some_and(|id| state.seen_background.contains(id) && !state.pending.contains(id))
        {
            return Output::Ignore;
        }
        if kind != "usage_update" {
            if let Phase::Prompt {
                muted: true,
                buffer_until,
                ..
            } = &mut state.phase
            {
                buffer_until.get_or_insert_with(|| Instant::now() + OUTPUT_BUFFER_WINDOW);
            }
        }
        state.output()
    }

    pub(super) fn stream_deadline(&self) -> Option<Instant> {
        match self
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .phase
        {
            Phase::Prompt {
                muted: true,
                buffer_until,
                ..
            } => buffer_until,
            _ => None,
        }
    }

    /// The stdout reader opens the provisional stream, so buffered content is published
    /// in order before any later notification is applied.
    pub(super) fn open_stream(&self) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if let Phase::Prompt {
            muted,
            released,
            buffer_until,
            ..
        } = &mut state.phase
        {
            if *muted && buffer_until.is_some_and(|deadline| deadline <= Instant::now()) {
                *muted = false;
                *released = true;
                return true;
            }
        }
        false
    }

    pub(super) fn released_before_busy(&self) -> bool {
        matches!(
            self.state
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .phase,
            Phase::Busy { released: true, .. }
        )
    }

    pub(super) fn has_pending(&self) -> bool {
        !self
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .pending
            .is_empty()
    }

    /// Called after applying the notification to the accumulator, so a terminal tool update
    /// is already present if this notification releases the task.
    pub(super) fn update(&self, kind: &str, update: &Value) -> bool {
        let is_text = matches!(kind, "agent_message_chunk" | "agent_thought_chunk")
            && update.pointer("/content/type").and_then(Value::as_str) == Some("text")
            && update
                .pointer("/content/text")
                .and_then(Value::as_str)
                .is_some_and(|text| !text.is_empty());
        let is_tool = matches!(kind, "tool_call" | "tool_call_update");
        let usage = kind == "usage_update";
        let is_plan = kind == "plan";
        if !is_text && !is_tool && !usage && !is_plan {
            return false;
        }

        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if is_plan && state.output() != Output::Ignore {
            state.open_plan = update["entries"].as_array().is_some_and(|entries| {
                entries.iter().any(|entry| {
                    matches!(entry["status"].as_str(), Some("in_progress" | "pending"))
                })
            });
        }
        if usage && state.skip_prompt_usage {
            state.skip_prompt_usage = false;
            return false;
        }
        let mut reset_buffer = false;
        let state = &mut *state;
        if matches!(state.phase, Phase::Background(_)) {
            let active = matches!(&state.phase, Phase::Background(a)
                if a.follow == Follow::Streaming || a.eligible.is_some());
            let follow = (usage && (active || state.boundary.is_some())).then(|| state.follow());
            let Phase::Background(activity) = &mut state.phase else {
                unreachable!()
            };
            if usage {
                activity.end_cycle();
                if let Some(follow) = follow {
                    activity.follow = follow;
                    state.last_activity = Instant::now();
                }
            } else if activity.follow != Follow::Tools {
                activity.follow = Follow::Streaming;
            }
            if is_text && activity.eligible.is_none() {
                activity.eligible = Some(state.pending.clone());
            }
        } else {
            match &mut state.phase {
                Phase::Prompt {
                    activity, muted, ..
                } => {
                    if usage {
                        if activity.seen && *muted {
                            // Kimi reports prompt usage after its response. Activity ending while
                            // a reused request is still unacknowledged belongs to an earlier turn.
                            reset_buffer = true;
                        }
                        activity.ended |= activity.seen;
                        activity.seen = false;
                    } else if is_text {
                        activity.seen = true;
                        activity.ended = false;
                    }
                }
                Phase::Idle(activity) | Phase::Busy { activity, .. } => {
                    if usage {
                        activity.ended |= activity.seen;
                        activity.seen = false;
                    } else if is_text {
                        activity.seen = true;
                        activity.ended = false;
                    }
                }
                _ => {}
            }
        }

        if is_tool && state.output() != Output::Ignore {
            state.note_tool(update);
        }
        if reset_buffer {
            state.executing.clear();
            state.open_plan = false;
            state.observed_turn = None;
            state.bash_calls.clear();
            state.requested_background.clear();
            state.seen_background.clear();
            state.pending.clear();
        }
        if let Phase::Background(activity) = &state.phase {
            if activity.follow == Follow::Tools
                && ((state.failed && state.pending.is_empty())
                    || (activity.eligible.is_none() && activity.boundaries == state.pending.len()))
            {
                state.unreported.extend(state.pending.drain());
                state.phase = Phase::Idle(Activity::default());
            }
        }
        if is_text || is_tool || is_plan || reset_buffer {
            state.last_activity = Instant::now();
        }
        self.changed.notify_one();
        reset_buffer
    }

    pub(super) fn disconnect(&self) {
        self.changed.notify_one();
    }

    pub(super) async fn wait(
        &self,
        busy: bool,
        alive: impl Fn() -> bool,
    ) -> Result<(), &'static str> {
        loop {
            let changed = self.changed.notified();
            let deadline = {
                let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
                if busy && !alive() {
                    return Err(BUSY_UNDELIVERED);
                }
                match &state.phase {
                    Phase::Busy { activity, .. } if busy && activity.ended => return Ok(()),
                    Phase::Busy { activity, .. } if busy => {
                        state.last_activity
                            + if activity.seen {
                                BACKGROUND_QUIET_LIMIT
                            } else {
                                BUSY_WITHOUT_ACTIVITY_LIMIT
                            }
                    }
                    Phase::Background(_) if !alive() => return Err(BACKGROUND_UNKNOWN),
                    Phase::Background(activity) if activity.follow == Follow::Checking => {
                        let until = state.last_activity + PLAN_PROBE_WINDOW;
                        if Instant::now() >= until {
                            state.phase = Phase::Idle(Activity::default());
                            return Ok(());
                        }
                        until
                    }
                    Phase::Background(_) => state.last_activity + BACKGROUND_QUIET_LIMIT,
                    _ if state.failed => return Err(BACKGROUND_FAILED),
                    _ => return Ok(()),
                }
            };
            if timeout_at(deadline, changed).await.is_err() {
                if matches!(&self.state.lock().unwrap_or_else(|error| error.into_inner()).phase, Phase::Background(activity) if activity.follow == Follow::Checking)
                {
                    continue;
                }
                return Err(if busy {
                    BUSY_UNDELIVERED
                } else {
                    BACKGROUND_UNKNOWN
                });
            }
        }
    }

    pub(super) fn apply_exits(&self, steps: &mut [crate::models::ToolStep]) {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let Some(cursor) = state.cursor.as_ref() else {
            return;
        };
        for step in steps {
            if !matches!(step.status.as_str(), "pending" | "in_progress")
                || !state.bash_calls.contains(&step.tool_call_id)
            {
                continue;
            }
            if let Some((_, call)) = step.tool_call_id.split_once(':') {
                if let Some(code) = cursor.exits.get(call) {
                    step.status = if *code == 0 { "completed" } else { "failed" }.to_string();
                    step.raw_output
                        .get_or_insert_with(|| serde_json::json!({"exitCode": code}));
                }
            }
        }
    }

    pub(super) fn finish(&self) -> HashSet<String> {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let pending = std::mem::take(&mut state.pending);
        let mut unreported = std::mem::take(&mut state.unreported);
        unreported.extend(pending);
        unreported.extend(state.executing.drain());
        state.cursor = None;
        if !matches!(state.phase, Phase::Idle(_)) {
            state.phase = Phase::Idle(Activity::default());
        }
        unreported
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn launch(kimi: &KimiTask, id: &str) {
        kimi.update(
            "tool_call_update",
            &json!({
                "toolCallId": id,
                "title": "Starting background: fixture",
                "status": "in_progress",
                "rawInput": {"command": "fixture", "run_in_background": true},
            }),
        );
    }

    fn think(kimi: &KimiTask) {
        kimi.update(
            "agent_thought_chunk",
            &json!({"content": {"type": "text", "text": "fixture"}}),
        );
    }

    fn usage(kimi: &KimiTask) {
        kimi.update("usage_update", &Value::Null);
    }

    #[tokio::test]
    async fn overlapping_explicit_tool_result_and_boundary_are_not_double_counted() {
        let kimi = KimiTask::new(false);
        kimi.begin(1);
        launch(&kimi, "a");
        launch(&kimi, "b");
        kimi.response(1, Some(&json!({"stopReason": "end_turn"})), false);
        usage(&kimi);
        think(&kimi);
        usage(&kimi);
        assert!(kimi.has_pending());
        assert_eq!(
            kimi.state
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .pending
                .len(),
            2
        );

        kimi.update(
            "tool_call_update",
            &json!({"toolCallId": "a", "status": "completed"}),
        );
        launch(&kimi, "a"); // A repeat cannot reopen the completed call.
        think(&kimi);
        launch(&kimi, "c"); // New work cannot consume the same continuation boundary.
        usage(&kimi);
        assert_eq!(
            kimi.state
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .pending,
            HashSet::from(["b".into(), "c".into()])
        );
        think(&kimi);
        usage(&kimi);
        assert!(kimi.wait(false, || true).await.is_ok());
        assert_eq!(kimi.finish(), HashSet::from(["b".into(), "c".into()]));
    }

    #[tokio::test]
    async fn each_independent_boundary_covers_one_launch_and_tool_ids_can_recur() {
        let kimi = KimiTask::new(false);
        for id in [1, 2] {
            kimi.begin(id);
            launch(&kimi, "a");
            launch(&kimi, "b");
            kimi.response(id, Some(&json!({"stopReason": "end_turn"})), false);
            usage(&kimi);
            think(&kimi);
            think(&kimi); // Multiple chunks are still one autonomous round.
            usage(&kimi);
            usage(&kimi); // A standalone duplicate usage is not another round.
            assert!(kimi.has_pending());
            think(&kimi);
            usage(&kimi);
            assert!(kimi.wait(false, || true).await.is_ok());
            assert_eq!(kimi.finish(), HashSet::from(["a".into(), "b".into()]));
        }
    }

    #[tokio::test]
    async fn split_tool_updates_only_track_started_background_bash() {
        let kimi = KimiTask::new(false);
        kimi.begin(1);
        kimi.update(
            "tool_call",
            &json!({
                "toolCallId": "a", "status": "pending", "title": "Bash",
                "rawInput": {"command": "fixture", "run_in_background": true},
            }),
        );
        assert!(!kimi.has_pending());
        kimi.update(
            "tool_call_update",
            &json!({"toolCallId": "a", "status": "in_progress"}),
        );
        assert!(kimi.has_pending());
        kimi.update(
            "tool_call_update",
            &json!({"toolCallId": "a", "status": "completed"}),
        );
        kimi.response(1, Some(&json!({"stopReason": "end_turn"})), false);
        assert!(kimi.wait(false, || true).await.is_ok());
        assert!(kimi.finish().is_empty());
    }

    #[tokio::test]
    async fn more_native_cycles_than_launches_do_not_strand_an_explicit_background_call() {
        let kimi = KimiTask::new(false);
        kimi.begin(1);
        launch(&kimi, "a");
        kimi.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .boundary = Some(Boundary::Next);
        kimi.response(1, Some(&json!({"stopReason": "end_turn"})), false);
        usage(&kimi);
        for boundary in [Boundary::Background, Boundary::Final] {
            think(&kimi);
            kimi.state
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .boundary = Some(boundary);
            usage(&kimi);
        }
        assert!(!kimi.has_pending());
        assert!(kimi.wait(false, || true).await.is_ok());
        assert_eq!(kimi.finish(), HashSet::from(["a".into()]));
    }

    #[tokio::test]
    async fn without_native_metadata_an_open_plan_probes_but_does_not_hang() {
        let kimi = KimiTask::new(false);
        let open = json!({"entries": [{"content":"Verify", "status":"in_progress"}]});
        for id in [1, 2] {
            kimi.begin(id);
            kimi.update("plan", &open);
            kimi.response(id, Some(&json!({"stopReason":"end_turn"})), false);
            usage(&kimi);
            usage(&kimi);
            assert_eq!(kimi.waiting_for(), Some("checking"));
            if id == 1 {
                kimi.state
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .last_activity -= PLAN_PROBE_WINDOW;
            } else {
                think(&kimi);
                assert_eq!(kimi.waiting_for(), None);
                kimi.update(
                    "plan",
                    &json!({"entries":[{"content":"Verify", "status":"completed"}]}),
                );
                usage(&kimi);
            }
            assert!(kimi.wait(false, || true).await.is_ok());
            assert!(kimi.finish().is_empty());
        }
    }

    #[tokio::test]
    async fn foreground_bash_without_a_terminal_at_end_turn_needs_a_followup() {
        let kimi = KimiTask::new(false);
        kimi.begin(1);
        kimi.update(
            "tool_call",
            &json!({
                "toolCallId": "0:slow", "kind": "execute", "status": "in_progress",
                "rawInput": {"command": "slow"}
            }),
        );
        kimi.response(1, Some(&json!({"stopReason":"end_turn"})), false);
        usage(&kimi);
        assert_eq!(kimi.waiting_for(), Some("background"));
        think(&kimi);
        usage(&kimi);
        assert!(kimi.wait(false, || true).await.is_ok());
        assert_eq!(kimi.finish(), HashSet::from(["0:slow".into()]));
    }

    #[tokio::test]
    async fn deadline_reports_unknown_even_with_no_further_updates() {
        let kimi = KimiTask::new(false);
        kimi.begin(1);
        launch(&kimi, "a");
        kimi.response(1, Some(&json!({"stopReason": "end_turn"})), false);
        kimi.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .last_activity -= BACKGROUND_QUIET_LIMIT;
        assert_eq!(kimi.wait(false, || true).await, Err(BACKGROUND_UNKNOWN));
    }

    #[test]
    fn busy_match_is_structured_or_the_exact_legacy_rejection() {
        let legacy = json!({"code": -32600, "message": "Invalid request: another turn is already in progress"});
        assert!(is_busy(&legacy));
        let mut other = legacy.clone();
        other["data"]["code"] = json!("different");
        assert!(!is_busy(&other));
        assert!(!is_busy(
            &json!({"code": -32000, "message": legacy["message"]})
        ));
        assert!(is_busy(
            &json!({"code": -32600, "data": {"code": "turn.agent_busy"}})
        ));
    }
}
