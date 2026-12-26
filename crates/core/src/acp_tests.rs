use crate::acp::{AcpManager, FrameInfo, TurnRequest};
use crate::context::Manager;
use crate::models::*;
use crate::store;
use crate::AppState;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const TEST_AGENT_PROFILE_ID: &str = "profile_test_agent";

fn test_workspace() -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("nookmoor-acp-test-{}", uuid::Uuid::new_v4()));
    let data_dir = base.join("data");
    let project_dir = base.join("project");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::create_dir_all(project_dir.join("src")).unwrap();
    std::fs::write(project_dir.join("AGENTS.md"), "# Test project\n").unwrap();
    let agent_path = store::materialize_demo_agent(&data_dir).unwrap();
    (base, data_dir, project_dir, agent_path)
}

/// A deterministic ACP agent used only by the Rust integration tests.
fn test_agent_profile(agent_path: &Path) -> AgentProfile {
    AgentProfile {
        id: TEST_AGENT_PROFILE_ID.into(),
        name: "Test ACP Agent".into(),
        description: "test fixture".into(),
        command: "node".into(),
        args: vec![agent_path.to_string_lossy().to_string()],
        env: vec![EnvVar {
            key: "NOOKMOOR_TEST_WATCHDOG".into(),
            value: "1".into(),
        }],
        proxy: String::new(),
        accent: "lime".into(),
        enabled: true,
        max_concurrent: 5,
        is_demo: false,
        cached_meta: None,
        cached_meta_updated_at: None,
        created_at: store::now_iso(),
        updated_at: store::now_iso(),
    }
}

fn test_data(project_dir: &Path, profile: AgentProfile) -> AppData {
    let now = store::now_iso();
    let bot = Bot {
        id: "bot_forge".into(),
        name: "Forge".into(),
        role: "前端工程与体验实现".into(),
        avatar: "🛠️".into(),
        accent: "sky".into(),
        project_path: project_dir.to_string_lossy().to_string(),
        protocol: "遵循 AGENTS.md；涉及写入前先请求授权。".into(),
        model_id: profile.id.clone(),
        tags: Vec::new(),
        created_at: now.clone(),
        updated_at: now.clone(),
    };
    let mut bot_chats = HashMap::new();
    bot_chats.insert(
        "bot_forge".to_string(),
        BotChatThread {
            messages: vec![],
            meta: None,
            updated_at: now.clone(),
        },
    );
    AppData {
        schema_version: 1,
        bots: vec![bot],
        tasks: vec![],
        conversations: vec![],
        bot_chats,
        profiles: vec![profile],
        settings: Settings {
            default_model_id: Some(TEST_AGENT_PROFILE_ID.into()),
            notifications: true,
            auto_open_task_detail: false,
            profiles_revision: store::PROFILES_REVISION,
        },
        profile_quotas: HashMap::new(),
        meta: AppMeta::default(),
    }
}

struct TestHarness {
    base: PathBuf,
    owns_base: bool,
    app: crate::AppHandle,
    data_dir: PathBuf,
    project_dir: PathBuf,
    agent_path: PathBuf,
    events: Arc<Mutex<Vec<Value>>>,
}

impl TestHarness {
    fn new() -> Self {
        Self::with_demo_adapter(false)
    }

    fn with_demo_adapter(structured: bool) -> Self {
        let (base, data_dir, project_dir, agent_path) = test_workspace();
        let mut profile = test_agent_profile(&agent_path);
        // Run the real opt-in path, substituting only the temporary fixture for the adapter.
        let codex_adapter_path = if structured {
            profile.command = "codex-acp".into();
            profile.args.clear();
            set_env(&mut profile.env, "CODEX_PATH", "test-fixture-only");
            agent_path.clone()
        } else {
            store::ensure_codex_adapter(&data_dir).unwrap()
        };
        let workspace_dir = store::create_workspace_dir(&data_dir);
        let data = test_data(&project_dir, profile);
        store::save_data(&data_dir, &data).unwrap();

        let (event_tx, _event_rx) = tokio::sync::broadcast::channel(2048);
        let app = crate::context::new_state(
            data,
            data_dir.clone(),
            workspace_dir,
            codex_adapter_path,
            tokio::runtime::Handle::current(),
            None,
            event_tx,
        );
        let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        *app.event_hook
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(Arc::new(move |value: &Value| {
            sink.lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(value.clone());
        }));

        Self {
            base,
            owns_base: true,
            app,
            data_dir,
            project_dir,
            agent_path,
            events,
        }
    }

    /// Builds a fresh app runtime (new empty AcpManager, no live child processes) from the current
    /// persisted AppData, simulating an application restart on the same data directory.
    fn restart(&self) -> Self {
        let data = self
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let workspace_dir = self.app.state().workspace_dir.clone();
        let codex_adapter_path = self.app.state().codex_adapter_path.clone();
        store::save_data(&self.data_dir, &data).unwrap();
        let (event_tx, _event_rx) = tokio::sync::broadcast::channel(2048);
        let app = crate::context::new_state(
            data,
            self.data_dir.clone(),
            workspace_dir,
            codex_adapter_path,
            tokio::runtime::Handle::current(),
            None,
            event_tx,
        );
        let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        *app.event_hook
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(Arc::new(move |value: &Value| {
            sink.lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(value.clone());
        }));
        Self {
            base: self.base.clone(),
            owns_base: false,
            app,
            data_dir: self.data_dir.clone(),
            project_dir: self.project_dir.clone(),
            agent_path: self.agent_path.clone(),
            events,
        }
    }

    fn manager(&self) -> AcpManager {
        self.app.state().acp.clone()
    }

    async fn run_turn(&self, request: TurnRequest) {
        let target = request.target.key();
        let manager = self.manager();
        let turn = manager.run_turn(self.app.clone(), request);
        tokio::time::timeout(Duration::from_secs(20), turn)
            .await
            .unwrap_or_else(|_| panic!("fixture turn timed out for {target}"));
    }

    // Reusable sessions keep Node alive between turns. Windows reads child pipes
    // on Tokio's blocking pool, which runtime shutdown must join. Reap all
    // children before the per-test runtime starts shutting down.
    async fn shutdown(&self) {
        let manager = self.manager();
        let targets: Vec<_> = manager
            .sessions
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .values()
            .map(|session| session.target.clone())
            .collect();
        for target in targets {
            tokio::time::timeout(Duration::from_secs(5), manager.drop_session(&target))
                .await
                .unwrap_or_else(|_| panic!("fixture shutdown timed out for {}", target.key()));
        }
    }

    fn task_request(&self, task_id: &str, prompt: &str) -> TurnRequest {
        let state = self.app.state();
        let data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let bot = data.bots.first().unwrap().clone();
        let user_message_id = data
            .tasks
            .iter()
            .find(|t| t.id == task_id)
            .and_then(|t| t.messages.iter().rev().find(|m| m.role == "user"))
            .map(|m| m.id.clone());
        drop(data);
        let profile = test_agent_profile(&self.agent_path);
        let frame = FrameInfo {
            bot_name: bot.name.clone(),
            bot_role: bot.role.clone(),
            project_path: self.project_dir.to_string_lossy().to_string(),
            protocol: bot.protocol.clone(),
            mode: "task",
        };
        TurnRequest {
            target: AcpTarget {
                kind: "task".into(),
                id: task_id.to_string(),
            },
            profile,
            cwd: self.project_dir.clone(),
            user_text: prompt.to_string(),
            attachments: vec![],
            frame: Some(frame),
            meta_prefs: None,
            config_overrides: HashMap::new(),
            message_id: format!("assistant_{task_id}"),
            started_at: store::now_iso(),
            user_message_id,
            initial_task: None,
            delegation_depth: 0,
            force_fresh: false,
        }
    }

    fn bot_chat_request(&self, bot_id: &str, prompt: &str) -> TurnRequest {
        let state = self.app.state();
        let data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let bot = data.bots.iter().find(|b| b.id == bot_id).unwrap().clone();
        let user_message_id = data
            .bot_chats
            .get(bot_id)
            .and_then(|thread| thread.messages.iter().rev().find(|m| m.role == "user"))
            .map(|m| m.id.clone());
        drop(data);
        let profile = test_agent_profile(&self.agent_path);
        let frame = FrameInfo {
            bot_name: bot.name.clone(),
            bot_role: bot.role.clone(),
            project_path: self.project_dir.to_string_lossy().to_string(),
            protocol: bot.protocol.clone(),
            mode: "chat",
        };
        TurnRequest {
            target: AcpTarget {
                kind: "bot_chat".into(),
                id: bot_id.to_string(),
            },
            profile,
            cwd: self.project_dir.clone(),
            user_text: prompt.to_string(),
            attachments: vec![],
            frame: Some(frame),
            meta_prefs: None,
            config_overrides: HashMap::new(),
            message_id: store::new_id("assistant"),
            started_at: store::now_iso(),
            user_message_id,
            initial_task: None,
            delegation_depth: 0,
            force_fresh: true,
        }
    }

    fn push_task(&self, task_id: &str, prompt: &str) {
        let state = self.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let now = store::now_iso();
        data.tasks.push(Task {
            id: task_id.into(),
            bot_id: "bot_forge".into(),
            title: store::make_title(prompt, "任务"),
            prompt: prompt.into(),
            tags: vec![],
            messages: vec![ChatMessage {
                id: format!("{task_id}_user"),
                role: "user".into(),
                content: prompt.into(),
                created_at: now.clone(),
                ..Default::default()
            }],
            model_id: TEST_AGENT_PROFILE_ID.into(),
            status: "queued".into(),
            created_at: now.clone(),
            updated_at: now,
            started_at: None,
            finished_at: None,
            result: String::new(),
            error: None,
            stop_reason: None,
            duration_ms: None,
            usage: None,
            steps: vec![],
            plan: vec![],
            subagents: vec![],
            pending_permission: None,
            permission_history: vec![],
            attachments: vec![],
            meta: None,
            session_id: None,
            agent_name: None,
            undelivered_user_message_id: None,
        });
    }

    fn wait_for_event<F: Fn(&Value) -> bool>(
        &self,
        predicate: F,
        timeout_ms: u64,
    ) -> Option<Value> {
        let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms);
        while std::time::Instant::now() < deadline {
            {
                let events = self
                    .events
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                if let Some(found) = events.iter().find(|e| predicate(e)) {
                    return Some(found.clone());
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        None
    }
}

impl Drop for TestHarness {
    fn drop(&mut self) {
        // Assertions can unwind before shutdown(). The stdout reader holds the live
        // session, so kill_on_drop alone cannot close its pipes. Never await here.
        let manager = self.manager();
        if let Ok(sessions) = manager.sessions.try_lock() {
            for session in sessions.values() {
                let Ok(slot) = session.live.try_lock() else {
                    continue;
                };
                let Some(live) = slot.as_ref() else { continue };
                let Ok(mut child) = live.child.try_lock() else {
                    continue;
                };
                let _ = child.start_kill();
            }
        }
        if self.owns_base {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fixture_drop_terminates_a_session_even_with_live_readers() {
    let harness = TestHarness::new();
    harness.push_task("task_drop", "你好");
    let request = harness.task_request("task_drop", "你好");
    let key = request.target.key();
    harness.run_turn(request).await;
    let manager = harness.manager();
    let session = manager
        .sessions
        .lock()
        .unwrap_or_else(|error| error.into_inner())[&key]
        .clone();
    let live = session
        .live
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
        .expect("open fixture session");
    assert!(live.child.lock().await.id().is_some());

    // Model an early return, keeping the same references as a running pipe reader.
    drop(harness);
    let mut child = live.child.lock().await;
    tokio::time::timeout(Duration::from_secs(5), child.wait())
        .await
        .expect("fixture survived harness drop")
        .expect("wait for fixture process");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn agent_subprocess_never_launches_browser_by_default() {
    let base = std::env::temp_dir().join(format!("nookmoor-env-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let out = base.join("no_browser.txt");
    let script = base.join("probe.mjs");
    std::fs::write(
        &script,
        "import {writeFileSync} from 'node:fs'; writeFileSync('no_browser.txt', process.env.NO_BROWSER);",
    ).unwrap();
    let mut profile = test_agent_profile(&script);
    let adapter = store::ensure_codex_adapter(&base).unwrap();
    let mut cmd = crate::acp::build_agent_command(&profile, &base, &adapter, None).unwrap();
    let mut child = cmd.spawn().unwrap();
    tokio::time::timeout(Duration::from_secs(5), child.wait())
        .await
        .expect("env probe timeout")
        .unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "1");

    // Explicit profile env overrides the default.
    profile.env = vec![EnvVar {
        key: "NO_BROWSER".into(),
        value: "0".into(),
    }];
    let adapter = store::ensure_codex_adapter(&base).unwrap();
    let mut cmd = crate::acp::build_agent_command(&profile, &base, &adapter, None).unwrap();
    let mut child = cmd.spawn().unwrap();
    tokio::time::timeout(Duration::from_secs(5), child.wait())
        .await
        .expect("env probe timeout")
        .unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "0");
    let _ = std::fs::remove_dir_all(&base);
}

struct TestEnvGuard {
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
}

impl TestEnvGuard {
    fn set(vars: &[(&'static str, &str)]) -> Self {
        let saved = vars
            .iter()
            .map(|(key, value)| {
                let previous = std::env::var_os(key);
                std::env::set_var(key, value);
                (*key, previous)
            })
            .collect();
        Self { saved }
    }
}

impl Drop for TestEnvGuard {
    fn drop(&mut self) {
        for (key, previous) in &self.saved {
            match previous {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn agent_subprocess_strips_inherited_and_profile_skill_env_but_accepts_its_own() {
    let base =
        std::env::temp_dir().join(format!("nookmoor-skill-env-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let out = base.join("skill_env.json");
    let script = base.join("probe.mjs");
    std::fs::write(
        &script,
        "import {writeFileSync} from 'node:fs'; writeFileSync('skill_env.json', JSON.stringify({port:process.env.NOOKMOOR_SKILL_PORT??null,key:process.env.NOOKMOOR_SKILL_KEY??null,lower:process.env.nookmoor_skill_key??null}));",
    ).unwrap();
    let _env = TestEnvGuard::set(&[
        ("NOOKMOOR_SKILL_PORT", "9999"),
        ("NOOKMOOR_SKILL_KEY", "ffffffffffffffffffffffffffffffff"),
    ]);
    let mut profile = test_agent_profile(&script);
    profile.env = vec![
        EnvVar {
            key: "NOOKMOOR_SKILL_PORT".into(),
            value: "1111".into(),
        },
        EnvVar {
            key: "NOOKMOOR_SKILL_KEY".into(),
            value: "spoof".into(),
        },
        EnvVar {
            key: "nookmoor_skill_key".into(),
            value: "mixed".into(),
        },
    ];
    let adapter = store::ensure_codex_adapter(&base).unwrap();

    let mut cmd = crate::acp::build_agent_command(&profile, &base, &adapter, None).unwrap();
    tokio::time::timeout(Duration::from_secs(5), cmd.spawn().unwrap().wait())
        .await
        .unwrap()
        .unwrap();
    let value: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(value, json!({"port": null, "key": null, "lower": null}));

    let key = "0123456789abcdef0123456789abcdef";
    let mut cmd =
        crate::acp::build_agent_command(&profile, &base, &adapter, Some((45678, key))).unwrap();
    tokio::time::timeout(Duration::from_secs(5), cmd.spawn().unwrap().wait())
        .await
        .unwrap()
        .unwrap();
    let value: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(value, json!({"port": "45678", "key": key, "lower": null}));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn auto_approve_prefers_session_allow_then_once() {
    let standard = json!([
        {"optionId": "allow_once", "name": "允许一次", "kind": "allow_once"},
        {"optionId": "allow_always", "name": "本次会话内允许", "kind": "allow_always"},
        {"optionId": "reject_once", "name": "拒绝", "kind": "reject_once"}
    ]);
    let (id, name) = crate::acp::pick_auto_approve_option(&standard).expect("allow option");
    assert_eq!(id, "allow_always");
    assert_eq!(name.as_deref(), Some("本次会话内允许"));

    let codex = json!([
        {"optionId": "accept", "name": "Yes, proceed", "kind": "allow_once"},
        {"optionId": "acceptForSession", "name": "Yes, and don't ask again", "kind": "allow_always"}
    ]);
    assert_eq!(
        crate::acp::pick_auto_approve_option(&codex).unwrap().0,
        "acceptForSession"
    );

    let once = json!([
        {"optionId": "reject_once", "name": "拒绝", "kind": "reject_once"},
        {"optionId": "allow_once", "name": "允许一次", "kind": "allow_once"}
    ]);
    assert_eq!(
        crate::acp::pick_auto_approve_option(&once).unwrap().0,
        "allow_once"
    );
    assert!(crate::acp::pick_auto_approve_option(
        &json!([{"optionId": "reject_once", "kind": "reject_once"}])
    )
    .is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn demo_agent_task_flow_auto_approves_permission_and_config() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let prompt = "修复登录页按钮遮挡问题，并补上加载状态";
    harness.push_task("task_1", prompt);

    let app_handle = harness.app.clone();
    let runner = {
        let manager = manager.clone();
        let req = harness.task_request("task_1", prompt);
        tokio::spawn(async move {
            manager.run_turn(app_handle, req).await;
        })
    };

    // Task panel auto-approves write/command permissions without asking the user.
    tokio::time::timeout(Duration::from_secs(12), runner)
        .await
        .expect("turn timeout")
        .unwrap();

    let finished = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .find(|e| e.get("type").and_then(|v| v.as_str()) == Some("turn_finished"))
        .cloned()
        .expect("turn_finished event");
    assert_eq!(finished["stopReason"], "end_turn");
    assert!(finished["error"].is_null() || finished["error"] == Value::Null);

    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let types: Vec<&str> = events.iter().filter_map(|e| e["type"].as_str()).collect();
    for expected in [
        "turn_started",
        "session_ready",
        "plan",
        "tool_call",
        "message_delta",
    ] {
        assert!(
            types.contains(&expected),
            "missing event {expected}: {types:?}"
        );
    }
    assert!(
        !types.contains(&"permission_request"),
        "tasks must not surface permission prompts: {types:?}"
    );
    assert!(
        !types.contains(&"permission_resolved"),
        "auto-approved task permissions should stay internal: {types:?}"
    );

    let ready = events
        .iter()
        .find(|e| e["type"] == "session_ready")
        .unwrap();
    assert!(
        ready["meta"]["configOptions"].is_array(),
        "session_ready should include configOptions: {ready}"
    );
    assert_eq!(
        ready["meta"]["configOptions"][0]["currentValue"],
        "demo-2.5"
    );

    // Persisted task snapshot
    let state = harness.app.state();
    let data = state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data.tasks.iter().find(|t| t.id == "task_1").unwrap();
    assert_eq!(task.status, "review");
    assert!(
        task.result.contains("已完成任务"),
        "unexpected result: {}",
        task.result
    );
    assert!(
        task.steps.len() >= 4,
        "expected >= 4 tool steps, got {}",
        task.steps.len()
    );
    assert_eq!(task.permission_history.len(), 1);
    let auto_decision = task.permission_history[0].decision.as_ref().unwrap();
    assert_eq!(auto_decision["optionId"], "allow_always");
    assert_eq!(auto_decision["optionName"], "本次会话内允许");
    assert_eq!(auto_decision["cancelled"], false);
    assert!(task.pending_permission.is_none());
    assert!(task.session_id.is_some());
    assert!(task.meta.as_ref().unwrap().config_options.is_some());
    assert!(task.duration_ms.unwrap() > 500);
    assert_eq!(
        task.messages.len(),
        2,
        "task messages should keep user + assistant turns"
    );
    assert_eq!(task.messages[0].role, "user");
    assert_eq!(task.messages[1].role, "assistant");
    assert_eq!(task.messages[1].status.as_deref(), Some("done"));
    assert!(task.messages[1].content.contains("已完成任务"));
    let quota = data
        .profile_quotas
        .get(TEST_AGENT_PROFILE_ID)
        .expect("quota update persisted");
    assert_eq!(quota.pools[0].meters.len(), 2);
    assert_eq!(
        quota.pools[0].meters[0].label.as_deref(),
        Some("5-hour limit")
    );
    assert_eq!(quota.pools[0].meters[0].used_percent, Some(42.0));

    // Live config change on the kept-alive session
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    manager
        .set_config_option(
            &harness.app.clone(),
            &AcpTarget {
                kind: "task".into(),
                id: "task_1".into(),
            },
            "model",
            json!("demo-2.5-pro"),
        )
        .await
        .expect("set config option");
    let config_event = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .find(|e| e["type"] == "config_update")
        .cloned()
        .expect("config_update event");
    assert_eq!(
        config_event["meta"]["configOptions"][0]["currentValue"],
        "demo-2.5-pro"
    );

    // A follow-up turn on the same target reuses the live session and keeps the chosen model.
    // It must not repeat the context frame: the fixture only falls back to its plain chat reply
    // when the prompt has no `[Nookmoor Bot 执行上下文]` frame.
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    let prompt2 = "结合访谈记录，梳理这个项目最核心的用户痛点";
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let now = store::now_iso();
        let task = data.tasks.iter_mut().find(|t| t.id == "task_1").unwrap();
        task.status = "queued".into();
        task.messages.push(ChatMessage {
            id: "task_1_user_2".into(),
            role: "user".into(),
            content: prompt2.into(),
            created_at: now,
            ..Default::default()
        });
    }
    let req2 = harness.task_request("task_1", prompt2);
    harness.run_turn(req2).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_1").unwrap();
        assert_eq!(task.status, "review");
        assert!(
            task.result.contains("访谈"),
            "unexpected result: {}",
            task.result
        );
        assert!(
            task.result.contains("关于「"),
            "follow-up in a live session should be sent without the context frame: {}",
            task.result
        );
        assert!(
            !task.result.contains("## 访谈痛点摘要"),
            "follow-up repeated the context frame: {}",
            task.result
        );
        assert_eq!(
            task.meta.as_ref().unwrap().config_options.as_ref().unwrap()[0]["currentValue"],
            "demo-2.5-pro"
        );
        assert_eq!(
            task.messages.len(),
            4,
            "follow-up should append another user + assistant pair"
        );
        assert_eq!(task.messages[2].role, "user");
        assert_eq!(task.messages[3].role, "assistant");
        assert!(task.messages[3].content.contains("访谈"));
        assert_eq!(
            task.meta.as_ref().unwrap().profile_id.as_deref(),
            Some(TEST_AGENT_PROFILE_ID)
        );
    }
    // The follow-up did not go through the write flow, so no new permission should have been requested.
    assert!(!harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .any(|e| e["type"] == "permission_request"));

    // The fixture does not advertise session/load or session/resume. After the live process is
    // gone, the follow-up seamlessly starts a fresh ACP session with bounded local history as
    // background; the old binding is replaced only after that prompt finishes successfully.
    let original_session_id = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .tasks
        .iter()
        .find(|t| t.id == "task_1")
        .unwrap()
        .session_id
        .clone()
        .expect("persisted session id");
    let live_target = AcpTarget {
        kind: "task".into(),
        id: "task_1".into(),
    };
    manager.drop_session(&live_target).await;
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    let log_before_restart_followup = read_request_log(&harness).len();
    let prompt3 = "再结合访谈记录分析核心痛点";
    let user3_id = {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let now = store::now_iso();
        let task = data.tasks.iter_mut().find(|t| t.id == "task_1").unwrap();
        task.status = "queued".into();
        let id = "task_1_user_3".to_string();
        task.messages.push(ChatMessage {
            id: id.clone(),
            role: "user".into(),
            content: prompt3.into(),
            created_at: now,
            ..Default::default()
        });
        id
    };
    let mut req3 = harness.task_request("task_1", prompt3);
    req3.user_message_id = Some(user3_id.clone());
    apply_fixture_env(&mut req3, &harness, &[]);
    harness.run_turn(req3).await;
    let new_session_id = {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_1").unwrap();
        assert_eq!(
            task.status, "review",
            "fallback fresh session should succeed: {:?}",
            task.error
        );
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("new binding persisted");
        assert_ne!(binding.session_id, original_session_id);
        assert!(binding.history_injected);
        assert_eq!(binding.synced_user_ids, vec![user3_id.clone()]);
        assert!(binding.frame_delivered);
        assert_eq!(
            task.session_id.as_deref(),
            Some(binding.session_id.as_str())
        );
        assert_eq!(
            task.messages.len(),
            6,
            "history plus the new answer stay intact"
        );
        assert_eq!(
            task.messages.last().unwrap().status.as_deref(),
            Some("done")
        );
        assert!(task.messages.last().unwrap().local_continue);
        binding.session_id.clone()
    };
    let log = read_request_log(&harness);
    let after = &log[log_before_restart_followup..];
    assert_eq!(
        after
            .iter()
            .filter(|e| e["method"] == "session/new")
            .count(),
        1
    );
    assert_eq!(
        after
            .iter()
            .filter(|e| e["method"] == "session/prompt")
            .count(),
        1
    );
    let prompt = after
        .iter()
        .find(|e| e["method"] == "session/prompt")
        .unwrap();
    assert_eq!(prompt["sessionId"], new_session_id);
    assert_eq!(prompt["framed"], true);
    let blocks: Vec<&str> = prompt["textBlocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(blocks[0].starts_with("[Nookmoor Bot 执行上下文]"));
    let history_block = blocks
        .iter()
        .find(|b| b.starts_with("[本地历史记录"))
        .expect("history background block");
    assert!(!history_block.contains(prompt3));
    assert!(history_block.contains("修复登录页按钮遮挡问题"));
    assert_eq!(blocks.last().copied(), Some(prompt3));
    assert_eq!(blocks.iter().filter(|b| **b == prompt3).count(), 1);
    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    assert!(!events.iter().any(|e| e["type"] == "permission_request"));

    drop(data);
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_before_session_exists_settles_queued_task() {
    let harness = TestHarness::new();
    harness.push_task("task_before_session", "还没启动就取消");
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    let target = AcpTarget {
        kind: "task".into(),
        id: "task_before_session".into(),
    };
    harness.manager().cancel_target(&harness.app, &target).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|task| task.id == "task_before_session")
            .expect("task");
        assert_eq!(task.status, "cancelled");
        assert_eq!(task.stop_reason.as_deref(), Some("cancelled"));
        assert!(task.started_at.is_none());
        assert_eq!(
            task.messages.last().and_then(|m| m.status.as_deref()),
            Some("cancelled")
        );
    }
    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    assert!(events.iter().any(|event| {
        event["type"] == "turn_finished"
            && event["target"]["id"] == "task_before_session"
            && event["cancelled"] == true
    }));
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bot_chat_persists_selected_profile_and_syncs_bot_model() {
    let harness = TestHarness::new();
    let app = &harness.app;
    let state = app.state();
    {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let mut alternate = data.profiles[0].clone();
        alternate.id = "profile_alt".into();
        alternate.name = "Alt Agent".into();
        data.profiles.push(alternate);
        data.bots[0].model_id = TEST_AGENT_PROFILE_ID.into();
    }
    let snapshot = crate::commands::send_bot_message_impl(
        app,
        &state,
        "bot_forge".into(),
        "hello".into(),
        vec![],
        Some("profile_alt".into()),
        None,
    )
    .expect("bot chat message starts");
    let bot = snapshot
        .bots
        .iter()
        .find(|bot| bot.id == "bot_forge")
        .expect("bot");
    assert_eq!(bot.model_id, "profile_alt");
    let thread = snapshot.bot_chats.get("bot_forge").expect("chat thread");
    assert_eq!(
        thread
            .meta
            .as_ref()
            .and_then(|meta| meta.profile_id.as_deref()),
        Some("profile_alt")
    );
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn demo_agent_bot_chat_follow_up_starts_fresh_with_local_history() {
    let harness = TestHarness::new();

    let mut first = harness.bot_chat_request("bot_forge", "这个项目的结构是什么？");
    apply_fixture_env(&mut first, &harness, &[]);
    harness.run_turn(first).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let thread = data.bot_chats.get("bot_forge").expect("bot chat thread");
        let assistant = thread
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "assistant")
            .expect("assistant reply");
        assert_eq!(assistant.status.as_deref(), Some("done"));
        assert!(
            assistant.content.contains("双区结构"),
            "first bot chat turn should carry the context frame: {}",
            assistant.content
        );
    }

    let mut follow_up = harness.bot_chat_request("bot_forge", "再看看这个项目的目录结构");
    apply_fixture_env(&mut follow_up, &harness, &[]);
    harness.run_turn(follow_up).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let thread = data.bot_chats.get("bot_forge").expect("bot chat thread");
        let assistant = thread
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "assistant")
            .expect("assistant reply");
        assert_eq!(assistant.status.as_deref(), Some("done"));
        assert!(assistant.local_continue);
        assert!(assistant.reasoning.is_none());
        assert!(assistant.steps.is_none());
        assert!(thread
            .meta
            .as_ref()
            .is_none_or(|meta| meta.binding.is_none()));
    }
    let log = read_request_log(&harness);
    let prompts: Vec<_> = log
        .iter()
        .filter(|entry| entry["method"] == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 2);
    assert_ne!(prompts[0]["sessionId"], prompts[1]["sessionId"]);
    assert!(prompts.iter().all(|prompt| prompt["framed"] == true));
    assert!(prompts[1]["textBlocks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|block| block
            .as_str()
            .is_some_and(|text| text.starts_with("[本地历史记录"))));
    assert!(prompts[1]["textBlocks"]
        .as_array()
        .unwrap()
        .last()
        .is_some_and(|block| block == "再看看这个项目的目录结构"));
    assert!(harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .filter(|event| event["target"]["kind"] == "bot_chat")
        .all(|event| !matches!(
            event["type"].as_str(),
            Some("message_delta" | "thought_delta" | "tool_call" | "plan")
        )));

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn complete_task_stops_active_run_and_keeps_manual_completion() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let prompt = "修复首页按钮样式问题";
    harness.push_task("task_manual", prompt);

    let app_handle = harness.app.clone();
    let req = harness.task_request("task_manual", prompt);
    let runner = {
        let manager = manager.clone();
        tokio::spawn(async move {
            manager.run_turn(app_handle, req).await;
        })
    };

    harness
        .wait_for_event(
            |e| {
                e["type"] == "tool_call"
                    && e["toolCall"]["title"]
                        .as_str()
                        .map(|title| title.contains("修改"))
                        .unwrap_or(false)
            },
            8000,
        )
        .expect("edit tool_call event");

    let handle = harness.app.clone();
    let snapshot = {
        let state = harness.app.state();
        crate::commands::complete_task_impl(&handle, &state, "task_manual".into())
            .await
            .expect("complete_task")
    };
    let task = snapshot
        .tasks
        .iter()
        .find(|t| t.id == "task_manual")
        .unwrap();
    assert_eq!(task.status, "done");
    assert_eq!(task.stop_reason.as_deref(), Some("manual"));
    assert_eq!(task.result, "已直接完成。");
    assert!(task.pending_permission.is_none());
    assert_eq!(task.messages.len(), 2);
    assert_eq!(task.messages[1].role, "assistant");
    assert_eq!(task.messages[1].content, "已直接完成。");
    assert_eq!(task.messages[1].stop_reason.as_deref(), Some("manual"));

    tokio::time::timeout(Duration::from_secs(8), runner)
        .await
        .expect("turn timeout")
        .unwrap();
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_manual").unwrap();
        assert_eq!(task.status, "done");
        assert_eq!(task.stop_reason.as_deref(), Some("manual"));
        assert_eq!(task.result, "已直接完成。");
        assert_eq!(
            task.messages.len(),
            2,
            "late turn result must not overwrite manual completion"
        );
    }
    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let finished = events
        .iter()
        .rev()
        .find(|e| e["type"] == "turn_finished")
        .expect("turn_finished");
    assert_eq!(finished["cancelled"], true);
    assert_eq!(finished["stopReason"], "cancelled");
    assert!(!events.iter().any(|e| e["type"] == "permission_request"));

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn complete_task_suppresses_a_queued_turn_before_it_starts() {
    let harness = TestHarness::new();
    let prompt = "梳理项目资料";
    harness.push_task("task_queued_manual", prompt);

    let handle = harness.app.clone();
    let snapshot = {
        let state = harness.app.state();
        crate::commands::complete_task_impl(&handle, &state, "task_queued_manual".into())
            .await
            .expect("complete_task")
    };
    let task = snapshot
        .tasks
        .iter()
        .find(|t| t.id == "task_queued_manual")
        .unwrap();
    assert_eq!(task.status, "done");
    assert_eq!(task.stop_reason.as_deref(), Some("manual"));
    assert_eq!(task.messages.len(), 2);

    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    harness
        .run_turn(harness.task_request("task_queued_manual", prompt))
        .await;
    assert!(
        harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .is_empty(),
        "a turn that has not started must be skipped after manual completion"
    );
    let data = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data
        .tasks
        .iter()
        .find(|t| t.id == "task_queued_manual")
        .unwrap();
    assert_eq!(task.messages.len(), 2);

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn config_overrides_apply_before_first_prompt() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let prompt = "梳理这个项目的目录结构";
    harness.push_task("task_override", prompt);

    let mut req = harness.task_request("task_override", prompt);
    req.config_overrides
        .insert("model".into(), json!("demo-2.5-pro"));
    req.config_overrides
        .insert("thought_level".into(), json!("high"));
    let app_handle = harness.app.clone();
    let manager_for_turn = manager.clone();
    let runner = tokio::spawn(async move {
        manager_for_turn.run_turn(app_handle, req).await;
    });
    tokio::time::timeout(Duration::from_secs(12), runner)
        .await
        .expect("turn timeout")
        .unwrap();

    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let ready = events
        .iter()
        .find(|e| e["type"] == "session_ready")
        .expect("session_ready");
    let model = ready["meta"]["configOptions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["id"] == "model")
        .expect("model option");
    assert_eq!(model["currentValue"], "demo-2.5-pro");
    let weight = ready["meta"]["configOptions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["id"] == "thought_level")
        .expect("thought_level option");
    assert_eq!(weight["currentValue"], "high");
    assert_eq!(ready["meta"]["profileId"], TEST_AGENT_PROFILE_ID);

    let data = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data.tasks.iter().find(|t| t.id == "task_override").unwrap();
    assert_eq!(task.status, "review");
    assert_eq!(task.messages.len(), 2);
    assert_eq!(
        task.messages[1].model_name.as_deref(),
        Some("Nookmoor Demo 2.5 Pro")
    );
    assert_eq!(
        task.meta.as_ref().unwrap().profile_id.as_deref(),
        Some(TEST_AGENT_PROFILE_ID)
    );
    assert_eq!(
        task.meta.as_ref().unwrap().config_values.as_ref().unwrap()["thought_level"],
        json!("high")
    );
    let profile = data
        .profiles
        .iter()
        .find(|p| p.id == TEST_AGENT_PROFILE_ID)
        .unwrap();
    assert!(profile
        .cached_meta
        .as_ref()
        .unwrap()
        .config_options
        .is_some());

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn global_chat_streams_and_keeps_permission_history() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let now = store::now_iso();
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        data.conversations.push(Conversation {
            id: "conv_1".into(),
            title: "新对话".into(),
            model_id: TEST_AGENT_PROFILE_ID.into(),
            cwd: None,
            messages: vec![ChatMessage {
                id: "user_msg".into(),
                role: "user".into(),
                content: "帮我修复一个小问题".into(),
                created_at: now.clone(),
                ..Default::default()
            }],
            meta: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        });
    }
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();

    let target = AcpTarget {
        kind: "conversation".into(),
        id: "conv_1".into(),
    };
    let prompt = "帮我修复一个小问题：登录页的按钮被遮挡了";
    let req = TurnRequest {
        target: target.clone(),
        profile: test_agent_profile(&harness.agent_path),
        cwd: harness.data_dir.clone(),
        user_text: prompt.into(),
        attachments: vec![],
        frame: None,
        meta_prefs: None,
        config_overrides: HashMap::new(),
        message_id: "assistant_conv_1".into(),
        started_at: store::now_iso(),
        user_message_id: None,
        initial_task: None,
        delegation_depth: 0,
        force_fresh: false,
    };
    let app_handle = harness.app.clone();
    let runner = {
        let manager = manager.clone();
        tokio::spawn(async move {
            manager.run_turn(app_handle, req).await;
        })
    };

    let permission = harness
        .wait_for_event(
            |e| e["type"] == "permission_request" && e["target"]["kind"] == "conversation",
            8000,
        )
        .expect("permission_request for conversation");
    let request_id = permission["request"]["requestId"]
        .as_str()
        .unwrap()
        .to_string();
    manager
        .answer_permission(
            &harness.app.clone(),
            &target,
            &request_id,
            Some("allow_once".into()),
        )
        .await
        .expect("answer permission");
    tokio::time::timeout(Duration::from_secs(12), runner)
        .await
        .expect("turn timeout")
        .unwrap();

    let data = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let conv = data
        .conversations
        .iter()
        .find(|c| c.id == "conv_1")
        .unwrap();
    assert_eq!(conv.messages.len(), 2);
    let assistant = &conv.messages[1];
    assert_eq!(assistant.role, "assistant");
    assert_eq!(assistant.status.as_deref(), Some("done"));
    assert!(assistant.content.contains("已完成任务"));
    assert_eq!(assistant.permission_history.as_ref().unwrap().len(), 1);
    assert_eq!(
        assistant.permission_history.as_ref().unwrap()[0]
            .decision
            .as_ref()
            .unwrap()["optionId"],
        "allow_once"
    );
    assert_eq!(assistant.steps.as_ref().unwrap().len(), 4);
    assert!(assistant.model_name.is_some());
    assert!(conv.meta.as_ref().unwrap().config_options.is_some());

    harness.shutdown().await;
}

#[allow(clippy::await_holding_lock)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn quota_status_fetches_pools_and_refreshes_profile_cache() {
    let harness = TestHarness::new();
    let handle = harness.app.clone();
    let profile = test_agent_profile(&harness.agent_path);
    let pools = crate::acp::query_profile_quota(&handle, &profile)
        .await
        .expect("quota/status");
    assert_eq!(pools.len(), 1);
    assert_eq!(pools[0].label.as_deref(), Some("Demo plan"));
    assert_eq!(pools[0].meters.len(), 2);
    assert_eq!(pools[0].meters[1].label.as_deref(), Some("Weekly limit"));
    assert_eq!(pools[0].meters[1].window.as_deref(), Some("P7D"));
    assert_eq!(pools[0].meters[1].used_percent, Some(68.0));

    let state = harness.app.state();
    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    crate::commands::cache_profile_quota(&mut data, TEST_AGENT_PROFILE_ID, pools);
    let cached = data
        .profile_quotas
        .get(TEST_AGENT_PROFILE_ID)
        .expect("cached quota");
    assert_eq!(cached.pools[0].meters[0].used_percent, Some(42.0));
    assert!(!cached.updated_at.is_empty());
    drop(data);
    let _ = &handle;

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_conversation_while_waiting_for_permission() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let now = store::now_iso();
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        data.conversations.push(Conversation {
            id: "conv_cancel".into(),
            title: "取消测试".into(),
            model_id: TEST_AGENT_PROFILE_ID.into(),
            cwd: None,
            messages: vec![ChatMessage {
                id: "user_cancel".into(),
                role: "user".into(),
                content: "帮我修复一个小问题".into(),
                created_at: now.clone(),
                ..Default::default()
            }],
            meta: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        });
    }
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();

    let target = AcpTarget {
        kind: "conversation".into(),
        id: "conv_cancel".into(),
    };
    let req = TurnRequest {
        target: target.clone(),
        profile: test_agent_profile(&harness.agent_path),
        cwd: harness.data_dir.clone(),
        user_text: "帮我修复一个小问题：登录页的按钮被遮挡了".into(),
        attachments: vec![],
        frame: None,
        meta_prefs: None,
        config_overrides: HashMap::new(),
        message_id: "assistant_cancel".into(),
        started_at: store::now_iso(),
        user_message_id: None,
        initial_task: None,
        delegation_depth: 0,
        force_fresh: false,
    };
    let app_handle = harness.app.clone();
    let runner = {
        let manager = manager.clone();
        tokio::spawn(async move {
            manager.run_turn(app_handle, req).await;
        })
    };

    harness
        .wait_for_event(
            |e| e["type"] == "permission_request" && e["target"]["kind"] == "conversation",
            8000,
        )
        .expect("permission_request event");
    manager.cancel_target(&harness.app.clone(), &target).await;

    tokio::time::timeout(Duration::from_secs(8), runner)
        .await
        .expect("cancel timeout")
        .unwrap();

    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let resolved = events
        .iter()
        .find(|e| e["type"] == "permission_resolved")
        .expect("permission_resolved");
    assert_eq!(resolved["cancelled"], true);
    let finished = events
        .iter()
        .find(|e| e["type"] == "turn_finished")
        .expect("turn_finished");
    assert_eq!(finished["stopReason"], "cancelled");
    assert_eq!(finished["cancelled"], true);

    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let conv = data
            .conversations
            .iter()
            .find(|c| c.id == "conv_cancel")
            .unwrap();
        let assistant = conv.messages.last().unwrap();
        assert_eq!(assistant.role, "assistant");
        assert_eq!(assistant.status.as_deref(), Some("cancelled"));
        let perms = assistant
            .permission_history
            .as_ref()
            .expect("permission history");
        assert_eq!(perms[0].decision.as_ref().unwrap()["cancelled"], true);
    }

    harness.shutdown().await;
}

/* --------------------------- local real-agent smoke -------------------------- */
/*
 * These tests drive real ACP processes on this machine and are therefore `#[ignore]` by default.
 * Run them explicitly when touching the process launcher:
 *
 *   NOOKMOOR_CODEX_PROXY=http://127.0.0.1:7890 cargo test --lib -- --ignored --nocapture real_
 */

struct RealAgentHarness {
    app: crate::AppHandle,
    base: PathBuf,
    workspace: PathBuf,
    events: Arc<Mutex<Vec<Value>>>,
}

impl RealAgentHarness {
    fn new(profile: AgentProfile, conversation_id: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("nookmoor-real-acp-test-{}", uuid::Uuid::new_v4()));
        let workspace = base.join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let now = store::now_iso();
        let mut data = AppData {
            schema_version: 1,
            bots: vec![],
            tasks: vec![],
            conversations: vec![Conversation {
                id: conversation_id.into(),
                title: "Real agent smoke".into(),
                model_id: profile.id.clone(),
                cwd: None,
                messages: vec![ChatMessage {
                    id: "user_1".into(),
                    role: "user".into(),
                    content: "只回复两个字：好的".into(),
                    created_at: now.clone(),
                    ..Default::default()
                }],
                meta: None,
                created_at: now.clone(),
                updated_at: now.clone(),
            }],
            bot_chats: HashMap::new(),
            profiles: vec![profile.clone()],
            settings: Settings {
                default_model_id: Some(profile.id.clone()),
                notifications: true,
                auto_open_task_detail: false,
                profiles_revision: store::PROFILES_REVISION,
            },
            profile_quotas: HashMap::new(),
            meta: AppMeta::default(),
        };
        data.schema_version = 1;

        let data_dir = base.join("data");
        let codex_adapter_path = store::ensure_codex_adapter(&data_dir).unwrap();
        let (event_tx, _event_rx) = tokio::sync::broadcast::channel(2048);
        let app = crate::context::new_state(
            data,
            data_dir,
            workspace.clone(),
            codex_adapter_path,
            tokio::runtime::Handle::current(),
            None,
            event_tx,
        );
        let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        *app.event_hook
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(Arc::new(move |value: &Value| {
            sink.lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(value.clone());
        }));
        Self {
            app,
            base,
            workspace,
            events,
        }
    }

    async fn run_smoke(&self, profile: AgentProfile, conversation_id: &str) {
        let handle = self.app.clone();
        let test_result = crate::acp::test_profile(&handle, &profile).await;
        assert!(
            test_result.ok,
            "handshake failed: {}",
            serde_json::to_string(&test_result).unwrap()
        );
        println!(
            "[{}] handshake: {}",
            profile.name,
            serde_json::to_string(&test_result).unwrap()
        );

        let profile_meta = crate::acp::fetch_profile_meta(&handle, &profile)
            .await
            .expect("profile meta for model picker");
        println!(
            "[{}] profile_meta: {}",
            profile.name,
            serde_json::to_string(&profile_meta).unwrap()
        );
        assert!(
            profile_meta.config_options.is_some(),
            "profile meta should include configOptions"
        );
        assert!(profile_meta.profile_id.as_deref() == Some(profile.id.as_str()));

        let current_model = profile_meta
            .config_options
            .as_ref()
            .and_then(|v| v.as_array())
            .and_then(|options| {
                options.iter().find(|o| {
                    o.get("category").and_then(|v| v.as_str()) == Some("model")
                        || o.get("id").and_then(|v| v.as_str()) == Some("model")
                })
            })
            .and_then(|model| model.get("currentValue").and_then(|v| v.as_str()))
            .map(|s| s.to_string())
            .expect("model option currentValue");
        let mut config_overrides = HashMap::new();
        config_overrides.insert("model".into(), json!(current_model));
        // Also exercise model weight (thought_level / effort / reasoning_effort) overrides with the real agent.
        if let Some((weight_id, weight_value)) = profile_meta
            .config_options
            .as_ref()
            .and_then(|v| v.as_array())
            .and_then(|options| {
                options.iter().find(|o| {
                    o.get("category").and_then(|v| v.as_str()) == Some("thought_level")
                        || matches!(
                            o.get("id").and_then(|v| v.as_str()),
                            Some("effort" | "reasoning_effort" | "thought_level")
                        )
                })
            })
            .and_then(|weight| {
                let id = weight.get("id").and_then(|v| v.as_str())?.to_string();
                let options = weight.get("options").and_then(|v| v.as_array())?;
                let values: Vec<&str> = options
                    .iter()
                    .flat_map(|entry| {
                        if let Some(nested) = entry.get("options").and_then(|v| v.as_array()) {
                            nested
                                .iter()
                                .filter_map(|o| o.get("value").and_then(|v| v.as_str()))
                                .collect::<Vec<_>>()
                        } else {
                            entry
                                .get("value")
                                .and_then(|v| v.as_str())
                                .into_iter()
                                .collect::<Vec<_>>()
                        }
                    })
                    .collect();
                let current = weight.get("currentValue").and_then(|v| v.as_str());
                // Pick a non-default valid level when available so the RPC really changes the weight.
                let picked = values
                    .iter()
                    .find(|v| **v == "low")
                    .or_else(|| values.iter().find(|v| **v != current.unwrap_or("")))
                    .or_else(|| values.first())?;
                Some((id, picked.to_string()))
            })
        {
            println!(
                "[{}] weight override: {}={}",
                profile.name, weight_id, weight_value
            );
            config_overrides.insert(weight_id, json!(weight_value));
        }

        let manager = self.app.state().acp.clone();
        let req = TurnRequest {
            target: AcpTarget {
                kind: "conversation".into(),
                id: conversation_id.into(),
            },
            profile: profile.clone(),
            cwd: self.workspace.clone(),
            user_text: "只回复两个字：好的".into(),
            attachments: vec![],
            frame: None,
            meta_prefs: None,
            config_overrides,
            message_id: "assistant_real".into(),
            started_at: store::now_iso(),
            user_message_id: None,
            initial_task: None,
            delegation_depth: 0,
            force_fresh: false,
        };
        manager.run_turn(handle, req).await;

        let events = self
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let finished = events
            .iter()
            .rev()
            .find(|e| e["type"] == "turn_finished")
            .cloned()
            .expect("turn_finished event");
        println!(
            "[{}] turn_finished: {}",
            profile.name,
            serde_json::to_string(&finished).unwrap()
        );
        assert_eq!(
            finished["stopReason"], "end_turn",
            "turn failed for {}: {}",
            profile.name, finished
        );

        let data = self
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let conv = data
            .conversations
            .iter()
            .find(|c| c.id == conversation_id)
            .unwrap();
        let assistant = conv
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "assistant")
            .expect("assistant message");
        println!("[{}] reply: {:?}", profile.name, assistant.content);
        assert_eq!(assistant.status.as_deref(), Some("done"));
        assert!(assistant.error.is_none());
        assert!(!assistant.content.trim().is_empty());
    }
}

fn real_opencode_profile() -> AgentProfile {
    AgentProfile {
        id: "profile_opencode".into(),
        name: "OpenCode".into(),
        description: String::new(),
        command: "opencode".into(),
        args: vec!["acp".into()],
        env: vec![],
        proxy: String::new(),
        accent: "sky".into(),
        enabled: true,
        max_concurrent: 5,
        is_demo: false,
        cached_meta: None,
        cached_meta_updated_at: None,
        created_at: store::now_iso(),
        updated_at: store::now_iso(),
    }
}

fn real_codex_profile() -> AgentProfile {
    AgentProfile {
        id: "profile_codex".into(),
        name: "Codex".into(),
        description: String::new(),
        command: "codex-acp".into(),
        args: vec![],
        env: vec![],
        proxy: std::env::var("NOOKMOOR_CODEX_PROXY").unwrap_or_default(),
        accent: "lime".into(),
        enabled: true,
        max_concurrent: 5,
        is_demo: false,
        cached_meta: None,
        cached_meta_updated_at: None,
        created_at: store::now_iso(),
        updated_at: store::now_iso(),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires local ACP CLIs; initialize only, no session or prompt"]
async fn real_agent_initialize_handshakes() {
    let harness = RealAgentHarness::new(real_opencode_profile(), "conv_real_initialize");
    let mut failures = Vec::new();
    for mut profile in store::default_profiles() {
        if matches!(profile.command.as_str(), "codex-acp" | "agy") {
            profile.proxy = std::env::var("NOOKMOOR_CODEX_PROXY")
                .unwrap_or_else(|_| "http://127.0.0.1:7890".into());
        }
        let result = crate::acp::test_profile(&harness.app, &profile).await;
        println!(
            "[{}] ok={} protocol={:?} capabilities={}",
            profile.name,
            result.ok,
            result.protocol_version,
            result.capabilities.clone().unwrap_or_default()
        );
        if !result.ok {
            failures.push(format!(
                "{}: {}",
                profile.name,
                result
                    .error
                    .unwrap_or_else(|| "unknown handshake error".into())
            ));
        }
    }
    assert!(failures.is_empty(), "ACP initialize failures: {failures:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires local opencode CLI and network"]
async fn real_opencode_handshake_and_prompt() {
    let harness = RealAgentHarness::new(real_opencode_profile(), "conv_real_opencode");
    harness
        .run_smoke(real_opencode_profile(), "conv_real_opencode")
        .await;
    let _ = std::fs::remove_dir_all(&harness.base);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires local codex CLI/login + built-in adapter and network (set NOOKMOOR_CODEX_PROXY=http://127.0.0.1:7890)"]
async fn real_codex_handshake_and_prompt() {
    let harness = RealAgentHarness::new(real_codex_profile(), "conv_real_codex");
    harness
        .run_smoke(real_codex_profile(), "conv_real_codex")
        .await;
    let _ = std::fs::remove_dir_all(&harness.base);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires local codex CLI/login + built-in adapter and network (set NOOKMOOR_CODEX_PROXY=http://127.0.0.1:7890)"]
async fn real_codex_restore_smoke_after_reconnect() {
    let profile = real_codex_profile();
    assert!(
        !profile.proxy.trim().is_empty(),
        "real Codex restore smoke requires NOOKMOOR_CODEX_PROXY=http://127.0.0.1:7890"
    );
    let task_id = "task_real_codex_restore";
    let harness = RealAgentHarness::new(profile.clone(), "conv_unused_for_task_smoke");
    let code = format!("{:06}", (uuid::Uuid::new_v4().as_u128() % 1_000_000) as u32);
    let first_prompt = format!("记住随机代号：{code}。只回答“好”，不要使用任何工具。");
    let second_prompt = "之前的代号是什么？只输出代号，不要使用工具。".to_string();
    let frame = FrameInfo {
        bot_name: "Forge".into(),
        bot_role: "隔离合成测试助手".into(),
        project_path: harness.workspace.to_string_lossy().to_string(),
        protocol: "这是隔离的合成测试：不使用任何工具，只按用户指令回答。".into(),
        mode: "task",
    };
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        data.tasks.push(Task {
            id: task_id.into(),
            bot_id: "bot_smoke".into(),
            title: "合成代号测试".into(),
            prompt: first_prompt.clone(),
            messages: vec![ChatMessage {
                id: "user_real_task_restore_1".into(),
                role: "user".into(),
                content: first_prompt.clone(),
                created_at: store::now_iso(),
                ..Default::default()
            }],
            model_id: profile.id.clone(),
            status: "queued".into(),
            created_at: store::now_iso(),
            updated_at: store::now_iso(),
            ..Default::default()
        });
    }
    let manager = harness.app.state().acp.clone();
    let target = AcpTarget {
        kind: "task".into(),
        id: task_id.into(),
    };
    let first_req = TurnRequest {
        target: target.clone(),
        profile: profile.clone(),
        cwd: harness.workspace.clone(),
        user_text: first_prompt.clone(),
        attachments: vec![],
        frame: Some(frame.clone()),
        meta_prefs: None,
        config_overrides: HashMap::new(),
        message_id: "assistant_real_task_restore_1".into(),
        started_at: store::now_iso(),
        user_message_id: Some("user_real_task_restore_1".into()),
        initial_task: None,
        delegation_depth: 0,
        force_fresh: false,
    };
    let new_blocks = first_req.prompt_blocks(false);
    assert!(new_blocks[0]["text"]
        .as_str()
        .unwrap()
        .starts_with("[Nookmoor Bot 执行上下文]"));
    assert_eq!(new_blocks.last().unwrap()["text"], first_prompt);
    tokio::time::timeout(
        Duration::from_secs(180),
        manager.run_turn(harness.app.clone(), first_req),
    )
    .await
    .expect("first real Codex task restore smoke turn timed out");
    let (original_session_id, first_reply) = {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == task_id)
            .expect("smoke task");
        assert_eq!(
            task.status, "review",
            "first task turn failed: {:?}",
            task.error
        );
        let assistant = task
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "assistant")
            .expect("first assistant");
        assert_eq!(
            assistant.status.as_deref(),
            Some("done"),
            "first task turn failed: {:?}",
            assistant.error
        );
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("binding after first task turn");
        assert_eq!(
            binding.synced_user_ids,
            vec!["user_real_task_restore_1".to_string()]
        );
        assert!(
            binding.frame_delivered,
            "first task turn delivered the Bot frame"
        );
        (binding.session_id.clone(), assistant.content.clone())
    };

    // Fully close the old live connection before the task follow-up turn.
    manager.drop_session(&target).await;
    assert!(
        !manager
            .sessions
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .contains_key(&target.key()),
        "old live session should be gone after drop_session"
    );
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data.tasks.iter_mut().find(|t| t.id == task_id).unwrap();
        task.status = "queued".into();
        task.stop_reason = None;
        task.messages
            .push(user_message("user_real_task_restore_2", &second_prompt));
    }
    let second_req = TurnRequest {
        target: target.clone(),
        profile: profile.clone(),
        cwd: harness.workspace.clone(),
        user_text: second_prompt.clone(),
        attachments: vec![],
        frame: Some(frame.clone()),
        meta_prefs: None,
        config_overrides: HashMap::new(),
        message_id: "assistant_real_task_restore_2".into(),
        started_at: store::now_iso(),
        user_message_id: Some("user_real_task_restore_2".into()),
        initial_task: None,
        delegation_depth: 0,
        force_fresh: false,
    };
    tokio::time::timeout(
        Duration::from_secs(180),
        manager.run_turn(harness.app.clone(), second_req),
    )
    .await
    .expect("second real Codex task restore smoke turn timed out");

    let data = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data
        .tasks
        .iter()
        .find(|t| t.id == task_id)
        .expect("smoke task after restore");
    assert_eq!(
        task.status, "review",
        "restored task turn failed: {:?}",
        task.error
    );
    let assistant = task
        .messages
        .iter()
        .rev()
        .find(|m| m.role == "assistant")
        .expect("second assistant");
    assert_eq!(
        assistant.status.as_deref(),
        Some("done"),
        "restored task turn failed: {:?}",
        assistant.error
    );
    assert_eq!(assistant.stop_reason.as_deref(), Some("end_turn"));
    let reply = assistant.content.trim();
    assert!(
        reply.contains(&code),
        "restored task reply did not contain the random code: {reply:?}"
    );
    assert!(
        !reply.contains("记住随机代号"),
        "reply leaked replayed prompt history: {reply:?}"
    );
    assert_eq!(
        assistant.steps.as_ref().map(Vec::len).unwrap_or(0),
        0,
        "synthetic prompt must not use tools"
    );
    assert!(
        assistant
            .permission_history
            .as_ref()
            .map(Vec::len)
            .unwrap_or(0)
            == 0
    );
    assert_ne!(first_reply.trim(), reply);
    let binding = task
        .meta
        .as_ref()
        .and_then(|m| m.binding.as_ref())
        .expect("binding after task restore");
    assert_eq!(
        binding.session_id, original_session_id,
        "task restore must reuse the exact original session id"
    );
    assert!(binding.frame_delivered);
    assert_eq!(
        binding.synced_user_ids,
        vec![
            "user_real_task_restore_1".to_string(),
            "user_real_task_restore_2".to_string()
        ]
    );

    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let ready = events
        .iter()
        .find(|e| e["type"] == "session_ready")
        .cloned()
        .expect("session_ready event");
    assert_eq!(ready["sessionId"], original_session_id);
    assert!(
        !events.iter().any(|e| e["type"] == "permission_request"),
        "replay restore must not surface permissions: {events:?}"
    );
    let raw_events = serde_json::to_string(&events).unwrap();
    assert!(
        !raw_events.contains("记住随机代号") && !raw_events.contains(&first_prompt),
        "restored task stream must not contain leaked replay history: {raw_events}"
    );
    println!(
        "[Codex task restore smoke] code={code} reply={reply:?} session={original_session_id}"
    );

    manager.drop_session(&target).await;
    let _ = std::fs::remove_dir_all(&harness.base);
}

#[test]
fn native_quota_parsers_handle_usage_responses() {
    use crate::acp::{
        detect_agent_kind, parse_antigravity_usage, parse_kimi_usage, parse_minimax_quota,
        parse_opencode_usage, NativeAgentKind,
    };

    let kimi = json!({
        "usages": {
            "limit_5h": {"used_ratio": 0.0, "reset_time": "2026-12-17T10:38:04Z"},
            "limit_7d": {"used_ratio": 0.9767, "reset_time": "2026-12-19T04:38:04Z"}
        }
    });
    let kimi_pools = parse_kimi_usage(&kimi).expect("kimi quota");
    assert_eq!(kimi_pools[0].meters.len(), 2);
    assert_eq!(kimi_pools[0].meters[0].label.as_deref(), Some("5 小时限额"));
    assert_eq!(kimi_pools[0].meters[0].used_percent, Some(0.0));
    assert_eq!(kimi_pools[0].meters[1].window.as_deref(), Some("P7D"));
    assert!((kimi_pools[0].meters[1].used_percent.unwrap() - 97.67).abs() < 0.01);

    let minimax = json!({
        "model_remains": [{
            "model_name": "general",
            "current_interval_status": 1,
            "current_interval_remaining_percent": 89,
            "end_time": 1797514500265_i64,
            "current_weekly_status": 1,
            "current_weekly_remaining_percent": 98,
            "weekly_end_time": 1798101300265_i64
        }],
        "base_resp": {"status_code": 0, "status_msg": "success"}
    });
    let minimax_pools = parse_minimax_quota(&minimax).expect("minimax quota");
    assert_eq!(minimax_pools[0].meters.len(), 2);
    assert_eq!(minimax_pools[0].meters[0].used_percent, Some(11.0));
    assert_eq!(minimax_pools[0].meters[1].used_percent, Some(2.0));
    assert_eq!(minimax_pools[0].meters[0].window.as_deref(), Some("PT5H"));
    assert_eq!(minimax_pools[0].meters[1].window.as_deref(), Some("P7D"));

    let opencode = json!({
        "location": {"directory": "/Users/demo"},
        "data": {
            "workspace": {"id": "wrk_x", "name": "Default"},
            "go": {
                "rolling": {"percent": 24, "limited": false, "resetsAt": 1797509982000_i64},
                "weekly": {"percent": 60, "limited": false, "resetsAt": 1797811200000_i64},
                "monthly": {"percent": 30, "limited": false, "resetsAt": 1800063944000_i64}
            },
            "budgets": [
                {"ruleID": "team-budget", "spentDollars": 20, "limitDollars": 100, "resetsAt": 1797811200000_i64}
            ]
        }
    });
    let opencode_pools = parse_opencode_usage(&opencode).expect("opencode quota");
    assert_eq!(opencode_pools.len(), 2);
    assert_eq!(opencode_pools[0].label.as_deref(), Some("OpenCode Go"));
    assert_eq!(opencode_pools[0].meters.len(), 3);
    assert_eq!(opencode_pools[0].meters[0].used_percent, Some(24.0));
    assert_eq!(opencode_pools[0].meters[1].window.as_deref(), Some("P7D"));
    assert_eq!(opencode_pools[1].meters[0].used_percent, Some(20.0));
    assert_eq!(opencode_pools[1].meters[0].unit.as_deref(), Some("USD"));

    let agy_text = "\
### Session
- Context: 0 / 1048576 tokens (0%)
- Total tokens: 0

### Quota
- **Gemini Models**
  - Weekly Limit Remaining: 76% (resets 2026-12-20 10:39 CST)
  - Five Hour Limit Remaining: 100% (resets 2026-12-17 23:04 CST)
- **Claude and GPT models**
  - Weekly Limit Remaining: 26% (resets 2026-12-20 09:54 CST)
  - Five Hour Limit Remaining: 100%
";
    let agy_pools = parse_antigravity_usage(agy_text).expect("agy quota");
    assert_eq!(agy_pools.len(), 2);
    assert_eq!(agy_pools[0].label.as_deref(), Some("Gemini Models"));
    assert_eq!(agy_pools[0].meters[0].label.as_deref(), Some("周限额"));
    assert_eq!(agy_pools[0].meters[0].used_percent, Some(24.0));
    assert!(agy_pools[0].meters[0].resets_at.is_some());
    assert_eq!(agy_pools[0].meters[1].label.as_deref(), Some("5 小时限额"));
    assert_eq!(agy_pools[0].meters[1].used_percent, Some(0.0));
    assert_eq!(agy_pools[1].meters[0].used_percent, Some(74.0));
    assert!(agy_pools[1].meters[1].resets_at.is_none());

    let kind = |command: &str| {
        let mut profile = test_agent_profile(Path::new("/tmp/none"));
        profile.command = command.into();
        detect_agent_kind(&profile)
    };
    assert_eq!(kind("opencode"), NativeAgentKind::OpenCode);
    assert_eq!(
        kind("/Users/demo/.kimi-code/bin/kimi"),
        NativeAgentKind::Kimi
    );
    assert_eq!(kind("mcode"), NativeAgentKind::MiniMax);
    assert_eq!(kind("agy"), NativeAgentKind::Antigravity);
    assert_eq!(kind("node"), NativeAgentKind::Unknown);
}

#[test]
fn external_url_validation_only_allows_safe_schemes() {
    assert_eq!(
        crate::commands::validate_external_url(" https://example.com/a ").unwrap(),
        "https://example.com/a"
    );
    assert!(crate::commands::validate_external_url("http://127.0.0.1:5200/view").is_ok());
    assert!(crate::commands::validate_external_url("mailto:hi@example.com").is_ok());
    assert!(crate::commands::validate_external_url("https://example.com/?a=1&b=2").is_ok());
    assert!(crate::commands::validate_external_url("https://example.com/\0suffix").is_err());
    assert!(crate::commands::validate_external_url("https://example.com/\nnext").is_err());
    assert!(crate::commands::validate_external_url("file:///etc/passwd").is_err());
    assert!(crate::commands::validate_external_url("javascript:alert(1)").is_err());
    assert!(crate::commands::validate_external_url("").is_err());
}

#[test]
fn legacy_protocol_authorization_prompt_is_migrated() {
    let mut protocol =
        "执行规范：\n3. 执行任务时直接推进，遇到写入或高风险操作先请求授权；\n4. 结束".to_string();
    assert!(store::migrate_bot_protocol(&mut protocol));
    assert!(!protocol.contains("先请求授权"));
    assert!(protocol.contains("必要时说明关键假设与取舍"));
    assert!(!store::migrate_bot_protocol(&mut protocol));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires local opencode/kimi/mcode/agy CLI login + network"]
async fn real_native_quota_fetch() {
    let profiles = vec![
        ("opencode", "opencode", vec!["acp"]),
        ("kimi", "kimi", vec!["acp"]),
        ("mcode", "mcode", vec!["acp"]),
        ("agy", "agy", vec!["acp"]),
    ];
    for (id, command, args) in profiles {
        let profile = AgentProfile {
            id: format!("profile_{id}"),
            name: id.to_string(),
            description: String::new(),
            command: command.into(),
            args: args.into_iter().map(str::to_string).collect(),
            env: vec![],
            proxy: String::new(),
            accent: "lime".into(),
            enabled: true,
            max_concurrent: 5,
            is_demo: false,
            cached_meta: None,
            cached_meta_updated_at: None,
            created_at: store::now_iso(),
            updated_at: store::now_iso(),
        };
        let harness = RealAgentHarness::new(profile.clone(), &format!("conv_real_quota_{id}"));
        let handle = harness.app.clone();
        let pools = crate::acp::query_profile_quota(&handle, &profile)
            .await
            .unwrap_or_else(|error| panic!("{id} quota failed: {error}"));
        println!("[{id}] pools: {}", serde_json::to_string(&pools).unwrap());
        assert!(!pools.is_empty());
        assert!(pools.iter().any(|pool| !pool.meters.is_empty()));
        let _ = std::fs::remove_dir_all(&harness.base);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn follow_up_while_running_steers_active_turn() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.clone();
    let prompt = "帮我修复一个小问题：登录页按钮被遮挡了";
    harness.push_task("task_steer", prompt);

    let mut first = harness.task_request("task_steer", prompt);
    first.profile.env.push(EnvVar {
        key: "NOOKMOOR_DEMO_STEERING".into(),
        value: "1".into(),
    });
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    manager.submit_turn(handle.clone(), first);

    // Wait until the first turn is streaming and its prompt is active.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let ready = events.iter().any(|e| e["type"] == "session_ready");
        let delta = events.iter().any(|e| e["type"] == "message_delta");
        if ready && delta {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "first turn did not start streaming"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // Append the user's follow-up while the first turn is still running.
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_steer")
            .unwrap();
        task.messages.push(ChatMessage {
            id: "user_followup".into(),
            role: "user".into(),
            content: "再补充一下：注意暗色模式".into(),
            created_at: store::now_iso(),
            ..Default::default()
        });
    }
    let mut followup = harness.task_request("task_steer", "再补充一下：注意暗色模式");
    followup.profile.env.push(EnvVar {
        key: "NOOKMOOR_DEMO_STEERING".into(),
        value: "1".into(),
    });
    followup.message_id = "assistant_followup".into();
    manager.submit_turn(handle.clone(), followup);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(12);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if events.iter().any(|e| e["type"] == "turn_finished") {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "steered turn did not finish"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(120)).await;

    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let started_count = events
        .iter()
        .filter(|e| e["type"] == "turn_started")
        .count();
    let finished_count = events
        .iter()
        .filter(|e| e["type"] == "turn_finished")
        .count();
    assert_eq!(
        started_count, 1,
        "steering should not start a second turn: {events:?}"
    );
    assert_eq!(
        finished_count, 1,
        "steering should finish within the same turn: {events:?}"
    );

    let data = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data.tasks.iter().find(|t| t.id == "task_steer").unwrap();
    assert_eq!(task.status, "review");
    assert_eq!(task.messages.iter().filter(|m| m.role == "user").count(), 2);
    let assistants: Vec<&ChatMessage> = task
        .messages
        .iter()
        .filter(|m| m.role == "assistant")
        .collect();
    assert_eq!(
        assistants.len(),
        1,
        "steering keeps a single assistant reply for the active turn"
    );
    assert!(assistants[0]
        .content
        .contains("收到追加：再补充一下：注意暗色模式"));
    assert!(assistants[0].content.contains("已完成任务"));

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn follow_up_while_running_queues_when_agent_does_not_support_steering() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.clone();
    let prompt = "帮我修复一个小问题：登录页按钮被遮挡了";
    harness.push_task("task_queue_followup", prompt);

    let first = harness.task_request("task_queue_followup", prompt);
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    manager.submit_turn(handle.clone(), first);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if events.iter().any(|e| e["type"] == "message_delta") {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "first turn did not start streaming"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_queue_followup")
            .unwrap();
        task.messages.push(ChatMessage {
            id: "user_followup".into(),
            role: "user".into(),
            content: "修复这个 bug：补充加载状态".into(),
            created_at: store::now_iso(),
            ..Default::default()
        });
    }
    let mut followup = harness.task_request("task_queue_followup", "修复这个 bug：补充加载状态");
    followup.message_id = "assistant_followup".into();
    manager.submit_turn(handle.clone(), followup);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(18);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let finished = events
            .iter()
            .filter(|e| e["type"] == "turn_finished")
            .count();
        if finished >= 2 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "queued follow-up turn did not finish"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "turn_started")
            .count(),
        2
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "turn_finished")
            .count(),
        2
    );

    let data = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data
        .tasks
        .iter()
        .find(|t| t.id == "task_queue_followup")
        .unwrap();
    assert_eq!(task.status, "review");
    assert_eq!(task.messages.iter().filter(|m| m.role == "user").count(), 2);
    let assistants: Vec<&ChatMessage> = task
        .messages
        .iter()
        .filter(|m| m.role == "assistant")
        .collect();
    assert_eq!(
        assistants.len(),
        2,
        "queued follow-up runs as its own automatic turn"
    );
    assert!(assistants[1].content.contains("补充加载状态"));

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn task_weight_change_followups_queue_in_order_in_same_session() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.clone();
    let prompt = "帮我修复一个小问题：登录页按钮被遮挡了";
    let first_followup = "追加一：切到高强度继续排查";
    let second_followup = "追加二：再切回低强度整理结论";
    harness.push_task("task_weight_order", prompt);

    let mut first = harness.task_request("task_weight_order", prompt);
    first
        .config_overrides
        .insert("model".into(), json!("demo-2.5-pro"));
    apply_fixture_env(&mut first, &harness, &[("NOOKMOOR_DEMO_STEERING", "1")]);
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    manager.submit_turn(handle.clone(), first);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if events.iter().any(|e| e["type"] == "message_delta") {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "first turn did not start streaming"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_weight_order")
            .unwrap();
        task.messages
            .push(user_message("weight_user_1", first_followup));
        task.messages
            .push(user_message("weight_user_2", second_followup));
    }
    let mut followup_high = harness.task_request("task_weight_order", first_followup);
    followup_high.user_message_id = Some("weight_user_1".into());
    followup_high.message_id = "assistant_weight_1".into();
    followup_high
        .config_overrides
        .insert("model".into(), json!("demo-2.5-pro"));
    followup_high
        .config_overrides
        .insert("thought_level".into(), json!("high"));
    apply_fixture_env(
        &mut followup_high,
        &harness,
        &[("NOOKMOOR_DEMO_STEERING", "1")],
    );
    manager.submit_turn(handle.clone(), followup_high);

    let mut followup_low = harness.task_request("task_weight_order", second_followup);
    followup_low.user_message_id = Some("weight_user_2".into());
    followup_low.message_id = "assistant_weight_2".into();
    followup_low
        .config_overrides
        .insert("model".into(), json!("demo-2.5-pro"));
    followup_low
        .config_overrides
        .insert("thought_level".into(), json!("low"));
    apply_fixture_env(
        &mut followup_low,
        &harness,
        &[("NOOKMOOR_DEMO_STEERING", "1")],
    );
    manager.submit_turn(handle.clone(), followup_low);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let finished = events
            .iter()
            .filter(|e| e["type"] == "turn_finished")
            .count();
        if finished >= 3 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "ordered task follow-ups did not finish: {events:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tokio::time::sleep(Duration::from_millis(120)).await;

    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "turn_started")
            .count(),
        3
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "turn_finished")
            .count(),
        3
    );

    let log = read_request_log(&harness);
    assert_eq!(
        log.iter().filter(|e| e["method"] == "session/new").count(),
        1
    );
    assert!(
        !log.iter().any(|e| e["method"] == "_session/steering"),
        "a weight change must queue as the next turn instead of steering the active one"
    );
    let prompts: Vec<&Value> = log
        .iter()
        .filter(|e| e["method"] == "session/prompt")
        .collect();
    assert_eq!(
        prompts.len(),
        3,
        "first prompt plus both ordered follow-ups: {log:?}"
    );
    let first_session = prompts[0]["sessionId"].clone();
    assert!(prompts
        .iter()
        .all(|entry| entry["sessionId"] == first_session));
    assert_eq!(prompts[0]["text"], prompt);
    assert_eq!(prompts[1]["text"], first_followup);
    assert_eq!(prompts[2]["text"], second_followup);
    assert_eq!(prompts[0]["config"]["model"], "demo-2.5-pro");
    assert_eq!(
        prompts[0]["config"]["thought_level"], "medium",
        "original turn keeps its weight"
    );
    assert_eq!(prompts[1]["config"]["model"], "demo-2.5-pro");
    assert_eq!(prompts[1]["config"]["thought_level"], "high");
    assert_eq!(prompts[2]["config"]["model"], "demo-2.5-pro");
    assert_eq!(prompts[2]["config"]["thought_level"], "low");

    let prompt_index = |text: &str| {
        log.iter()
            .position(|e| e["method"] == "session/prompt" && e["text"] == text)
            .unwrap_or_else(|| panic!("missing prompt {text}: {log:?}"))
    };
    let high_index = log
        .iter()
        .position(|e| {
            e["method"] == "session/set_config_option"
                && e["sessionId"] == first_session
                && e["configId"] == "thought_level"
                && e["value"] == "high"
        })
        .expect("high weight applied");
    let low_index = log
        .iter()
        .position(|e| {
            e["method"] == "session/set_config_option"
                && e["sessionId"] == first_session
                && e["configId"] == "thought_level"
                && e["value"] == "low"
        })
        .expect("low weight applied");
    assert!(prompt_index(prompt) < high_index && high_index < prompt_index(first_followup));
    assert!(prompt_index(first_followup) < low_index && low_index < prompt_index(second_followup));
    let model_reapply = log[prompt_index(prompt) + 1..]
        .iter()
        .any(|e| e["method"] == "session/set_config_option" && e["configId"] == "model");
    assert!(
        !model_reapply,
        "changing only weight must not reset the existing model"
    );

    let data = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data
        .tasks
        .iter()
        .find(|t| t.id == "task_weight_order")
        .unwrap();
    assert_eq!(task.status, "review", "task failed: {:?}", task.error);
    assert_eq!(task.messages.iter().filter(|m| m.role == "user").count(), 3);
    let assistants: Vec<&ChatMessage> = task
        .messages
        .iter()
        .filter(|m| m.role == "assistant")
        .collect();
    assert_eq!(assistants.len(), 3);
    assert!(!assistants[0].content.contains(first_followup));
    assert!(assistants[1].content.contains(first_followup));
    assert!(assistants[2].content.contains(second_followup));
    let meta = task.meta.as_ref().expect("task meta persisted");
    assert_eq!(
        meta.config_values.as_ref().and_then(|v| v.get("model")),
        Some(&json!("demo-2.5-pro"))
    );
    assert_eq!(
        meta.config_values
            .as_ref()
            .and_then(|v| v.get("thought_level")),
        Some(&json!("low"))
    );

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn task_same_config_followup_keeps_steering_semantics() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.clone();
    let prompt = "帮我修复一个小问题：登录页按钮被遮挡了";
    let followup_text = "再补充一下：保持当前思考强度";
    harness.push_task("task_same_weight", prompt);
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();

    let mut first = harness.task_request("task_same_weight", prompt);
    apply_fixture_env(&mut first, &harness, &[("NOOKMOOR_DEMO_STEERING", "1")]);
    manager.submit_turn(handle.clone(), first);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if events.iter().any(|e| e["type"] == "message_delta") {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "first turn did not start streaming"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_same_weight")
            .unwrap();
        task.messages
            .push(user_message("same_weight_user", followup_text));
    }
    let mut followup = harness.task_request("task_same_weight", followup_text);
    followup.user_message_id = Some("same_weight_user".into());
    followup.message_id = "assistant_same_weight".into();
    // The picker always carries the current model; a weight equal to the active session is not a change.
    followup
        .config_overrides
        .insert("model".into(), json!("demo-2.5"));
    followup
        .config_overrides
        .insert("thought_level".into(), json!("medium"));
    apply_fixture_env(&mut followup, &harness, &[("NOOKMOOR_DEMO_STEERING", "1")]);
    manager.submit_turn(handle.clone(), followup);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(12);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if events.iter().any(|e| e["type"] == "turn_finished") {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "steered turn did not finish"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(120)).await;

    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "turn_started")
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "turn_finished")
            .count(),
        1
    );
    let log = read_request_log(&harness);
    let prompt_entry = log
        .iter()
        .find(|e| e["method"] == "session/prompt")
        .expect("initial prompt");
    let steering = log
        .iter()
        .find(|e| e["method"] == "_session/steering")
        .expect("unchanged config follow-up still steers");
    assert_eq!(steering["sessionId"], prompt_entry["sessionId"]);
    assert_eq!(steering["text"], followup_text);
    assert_eq!(
        log.iter()
            .filter(|e| e["method"] == "session/prompt")
            .count(),
        1
    );
    assert!(
        !log.iter()
            .any(|e| e["method"] == "session/set_config_option"),
        "unchanged overrides must not trigger config RPCs: {log:?}"
    );
    let data = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data
        .tasks
        .iter()
        .find(|t| t.id == "task_same_weight")
        .unwrap();
    assert_eq!(task.status, "review", "task failed: {:?}", task.error);
    let assistants: Vec<&ChatMessage> = task
        .messages
        .iter()
        .filter(|m| m.role == "assistant")
        .collect();
    assert_eq!(assistants.len(), 1);
    assert!(assistants[0]
        .content
        .contains(&format!("收到追加：{followup_text}")));
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn task_rejected_weight_change_fails_before_prompt() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.clone();
    let prompt = "帮我修复一个小问题：登录页按钮被遮挡了";
    let followup_text = "追加：使用被拒绝的档位";
    harness.push_task("task_reject_weight", prompt);
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();

    let mut first = harness.task_request("task_reject_weight", prompt);
    apply_fixture_env(
        &mut first,
        &harness,
        &[
            ("NOOKMOOR_DEMO_STEERING", "1"),
            ("NOOKMOOR_DEMO_REJECT_CONFIG", "thought_level"),
        ],
    );
    manager.submit_turn(handle.clone(), first);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if events.iter().any(|e| e["type"] == "message_delta") {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "first turn did not start streaming"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_reject_weight")
            .unwrap();
        task.messages
            .push(user_message("reject_user", followup_text));
    }
    let mut followup = harness.task_request("task_reject_weight", followup_text);
    followup.user_message_id = Some("reject_user".into());
    followup.message_id = "assistant_reject_weight".into();
    followup
        .config_overrides
        .insert("thought_level".into(), json!("high"));
    apply_fixture_env(
        &mut followup,
        &harness,
        &[
            ("NOOKMOOR_DEMO_STEERING", "1"),
            ("NOOKMOOR_DEMO_REJECT_CONFIG", "thought_level"),
        ],
    );
    manager.submit_turn(handle.clone(), followup);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let finished = events
            .iter()
            .filter(|e| e["type"] == "turn_finished")
            .count();
        if finished >= 2 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "rejected follow-up did not settle"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tokio::time::sleep(Duration::from_millis(120)).await;

    let log = read_request_log(&harness);
    assert_eq!(
        log.iter()
            .filter(|e| e["method"] == "session/prompt")
            .count(),
        1
    );
    assert!(
        !log.iter()
            .any(|e| e["method"] == "session/prompt" && e["text"] == followup_text),
        "a rejected weight change must not prompt with the old weight"
    );
    assert!(!log.iter().any(|e| e["method"] == "_session/steering"));
    let rejected = log
        .iter()
        .find(|e| e["method"] == "session/set_config_option" && e["configId"] == "thought_level")
        .expect("rejected weight config attempt logged");
    assert_eq!(rejected["value"], "high");

    let data = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data
        .tasks
        .iter()
        .find(|t| t.id == "task_reject_weight")
        .unwrap();
    assert_eq!(task.status, "error");
    assert!(
        task.error
            .as_deref()
            .unwrap_or("")
            .contains("应用会话选项 `thought_level` 失败"),
        "unexpected task error: {:?}",
        task.error
    );
    let meta = task.meta.as_ref().expect("task meta");
    assert_eq!(
        meta.config_values
            .as_ref()
            .and_then(|v| v.get("thought_level")),
        Some(&json!("medium"))
    );
    let last = task.messages.last().expect("error assistant message");
    assert_eq!(last.role, "assistant");
    assert_eq!(last.status.as_deref(), Some("error"));
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn task_mixed_plain_and_changed_followups_keep_submission_order() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.clone();
    let prompt = "帮我修复一个小问题：登录页按钮被遮挡了";
    let plain_text = "先补充普通说明并带附件";
    let changed_text = "随后再切换思考强度";
    harness.push_task("task_mixed_order", prompt);
    let attachment = Attachment {
        id: "att_order".into(),
        name: "evidence.txt".into(),
        path: None,
        mime: "text/plain".into(),
        size: 4,
        kind: "file".into(),
        data_url: None,
        text: None,
    };
    let steering_env = [
        ("NOOKMOOR_DEMO_STEERING", "1"),
        ("NOOKMOOR_DEMO_STEERING_OUTCOME", "promptRequired"),
        ("NOOKMOOR_DEMO_STEERING_DELAY_MS", "350"),
    ];
    let mut first = harness.task_request("task_mixed_order", prompt);
    apply_fixture_env(&mut first, &harness, &steering_env);
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    manager.submit_turn(handle.clone(), first);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if events.iter().any(|e| e["type"] == "message_delta") {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "first turn did not start streaming"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_mixed_order")
            .unwrap();
        let mut plain_msg = user_message("order_user_a", plain_text);
        plain_msg.attachments = Some(vec![attachment.clone()]);
        task.messages.push(plain_msg);
    }
    let mut plain = harness.task_request("task_mixed_order", plain_text);
    plain.user_message_id = Some("order_user_a".into());
    plain.message_id = "assistant_order_a".into();
    plain.attachments = vec![attachment.clone()];
    // Picker-style overrides equal to the active session are not a config change.
    plain
        .config_overrides
        .insert("model".into(), json!("demo-2.5"));
    plain
        .config_overrides
        .insert("thought_level".into(), json!("medium"));
    apply_fixture_env(&mut plain, &harness, &steering_env);
    manager.submit_turn(handle.clone(), plain);

    // Wait until A is inside the delayed steering RPC. B then queues directly as a changed turn.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let log = read_request_log(&harness);
        if log
            .iter()
            .any(|e| e["method"] == "_session/steering" && e["text"] == plain_text)
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "plain follow-up was not sent to steering"
        );
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_mixed_order")
            .unwrap();
        task.messages
            .push(user_message("order_user_b", changed_text));
    }
    let mut changed = harness.task_request("task_mixed_order", changed_text);
    changed.user_message_id = Some("order_user_b".into());
    changed.message_id = "assistant_order_b".into();
    changed
        .config_overrides
        .insert("model".into(), json!("demo-2.5"));
    changed
        .config_overrides
        .insert("thought_level".into(), json!("high"));
    apply_fixture_env(&mut changed, &harness, &steering_env);
    manager.submit_turn(handle.clone(), changed);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(35);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let finished = events
            .iter()
            .filter(|e| e["type"] == "turn_finished")
            .count();
        if finished >= 3 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "ordered mixed follow-ups did not finish"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tokio::time::sleep(Duration::from_millis(120)).await;

    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "turn_started")
            .count(),
        3
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "turn_finished")
            .count(),
        3
    );

    let log = read_request_log(&harness);
    assert_eq!(
        log.iter().filter(|e| e["method"] == "session/new").count(),
        1
    );
    let prompts: Vec<&Value> = log
        .iter()
        .filter(|e| e["method"] == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 3, "initial prompt plus A then B: {log:?}");
    let session = prompts[0]["sessionId"].clone();
    assert!(prompts.iter().all(|entry| entry["sessionId"] == session));
    assert_eq!(prompts[0]["text"], prompt);
    assert_eq!(
        prompts[1]["text"], plain_text,
        "plain follow-up A must stay before B"
    );
    assert_eq!(prompts[2]["text"], changed_text);
    assert_eq!(prompts[0]["config"]["thought_level"], "medium");
    assert_eq!(prompts[1]["config"]["thought_level"], "medium");
    assert_eq!(prompts[2]["config"]["thought_level"], "high");
    assert_eq!(prompts[1]["blockTypes"], json!(["text", "resource_link"]));
    let steering: Vec<&Value> = log
        .iter()
        .filter(|e| e["method"] == "_session/steering")
        .collect();
    assert_eq!(steering.len(), 1, "changed-config B must not use steering");
    assert_eq!(steering[0]["text"], plain_text);

    let prompt_index = |text: &str| {
        log.iter()
            .position(|e| e["method"] == "session/prompt" && e["text"] == text)
            .unwrap_or_else(|| panic!("missing prompt {text}: {log:?}"))
    };
    let high_index = log
        .iter()
        .position(|e| {
            e["method"] == "session/set_config_option"
                && e["configId"] == "thought_level"
                && e["value"] == "high"
        })
        .expect("changed follow-up applies its weight");
    assert!(prompt_index(plain_text) < high_index && high_index < prompt_index(changed_text));
    assert!(
        !log.iter()
            .any(|e| e["method"] == "session/set_config_option" && e["configId"] == "model"),
        "same-model overrides must not re-apply or reset the model: {log:?}"
    );

    let data = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data
        .tasks
        .iter()
        .find(|t| t.id == "task_mixed_order")
        .unwrap();
    assert_eq!(task.status, "review", "task failed: {:?}", task.error);
    let assistants: Vec<&ChatMessage> = task
        .messages
        .iter()
        .filter(|m| m.role == "assistant")
        .collect();
    assert_eq!(assistants.len(), 3);
    assert!(!assistants[0].content.contains(plain_text));
    assert!(assistants[1].content.contains(plain_text));
    assert!(assistants[2].content.contains(changed_text));
    let plain_user = task
        .messages
        .iter()
        .find(|m| m.id == "order_user_a")
        .unwrap();
    assert_eq!(plain_user.attachments.as_ref().map(Vec::len), Some(1));
    assert_eq!(
        plain_user.attachments.as_ref().unwrap()[0].name,
        "evidence.txt"
    );
    let meta = task.meta.as_ref().unwrap();
    assert_eq!(
        meta.config_values.as_ref().and_then(|v| v.get("model")),
        Some(&json!("demo-2.5"))
    );
    assert_eq!(
        meta.config_values
            .as_ref()
            .and_then(|v| v.get("thought_level")),
        Some(&json!("high"))
    );
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn idle_weight_change_with_same_model_does_not_reapply_model() {
    let harness = TestHarness::new();
    let state = harness.app.state();
    let prompt = "帮我修复一个小问题：登录页按钮被遮挡了";
    {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let env = &mut data.profiles[0].env;
        set_env(
            env,
            "NOOKMOOR_DEMO_REQUEST_LOG",
            &fixture_request_log(&harness).to_string_lossy(),
        );
    }
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    let created = crate::commands::create_task(
        harness.app.clone(),
        state,
        "bot_forge".into(),
        prompt.into(),
        None,
        None,
        vec![],
        None,
    )
    .expect("create task");
    let task_id = created.tasks[0].id.clone();
    assert!(created.tasks[0].tags.is_empty());
    assert!(harness
        .wait_for_event(|e| e["type"] == "turn_finished", 15_000)
        .is_some());
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();

    let mut overrides = HashMap::new();
    overrides.insert("model".into(), json!("demo-2.5"));
    overrides.insert("thought_level".into(), json!("high"));
    crate::commands::send_task_message_impl(
        &harness.app,
        &state,
        task_id.clone(),
        "空闲时只调整强度".into(),
        vec![],
        Some(TEST_AGENT_PROFILE_ID.into()),
        Some(overrides),
    )
    .expect("idle follow-up");
    assert!(harness
        .wait_for_event(|e| e["type"] == "turn_finished", 15_000)
        .is_some());
    tokio::time::sleep(Duration::from_millis(80)).await;

    let log = read_request_log(&harness);
    let prompts: Vec<&Value> = log
        .iter()
        .filter(|e| e["method"] == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 2, "log: {log:?}");
    assert_eq!(prompts[1]["text"], "空闲时只调整强度");
    assert_eq!(prompts[1]["config"]["model"], "demo-2.5");
    assert_eq!(prompts[1]["config"]["thought_level"], "high");
    let configs: Vec<&Value> = log
        .iter()
        .filter(|e| e["method"] == "session/set_config_option")
        .collect();
    assert_eq!(
        configs.len(),
        1,
        "only the changed weight should be sent: {configs:?}"
    );
    assert_eq!(configs[0]["configId"], "thought_level");
    assert_eq!(configs[0]["value"], "high");
    assert!(
        !configs.iter().any(|e| e["configId"] == "model"),
        "idle same-model weight change must not re-apply the model"
    );
    let data = state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data.tasks.iter().find(|t| t.id == task_id).unwrap();
    assert_eq!(task.status, "review", "task failed: {:?}", task.error);
    assert!(task.tags.is_empty());
    let meta = task.meta.as_ref().unwrap();
    assert_eq!(
        meta.config_values.as_ref().and_then(|v| v.get("model")),
        Some(&json!("demo-2.5"))
    );
    assert_eq!(
        meta.config_values
            .as_ref()
            .and_then(|v| v.get("thought_level")),
        Some(&json!("high"))
    );
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn idle_rejected_weight_preserves_effective_meta_and_retries_same_value() {
    let harness = TestHarness::new();
    let state = harness.app.state();
    let prompt = "帮我修复登录页在移动端的按钮遮挡问题，并补上加载状态";
    {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let env = &mut data.profiles[0].env;
        set_env(
            env,
            "NOOKMOOR_DEMO_REQUEST_LOG",
            &fixture_request_log(&harness).to_string_lossy(),
        );
        set_env(env, "NOOKMOOR_DEMO_REJECT_CONFIG", "thought_level");
    }
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    let created = crate::commands::create_task(
        harness.app.clone(),
        state,
        "bot_forge".into(),
        prompt.into(),
        None,
        None,
        vec![],
        None,
    )
    .expect("create task");
    let task_id = created.tasks[0].id.clone();
    assert!(harness
        .wait_for_event(|e| e["type"] == "turn_finished", 15_000)
        .is_some());
    let before = state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .tasks
        .iter()
        .find(|t| t.id == task_id)
        .unwrap()
        .clone();
    assert_eq!(before.status, "review");
    assert!(before.tags.is_empty());
    let binding_before = before.meta.as_ref().and_then(|meta| meta.binding.clone());
    assert!(
        binding_before.is_some(),
        "initial task turn should persist its binding"
    );
    assert_eq!(
        before
            .meta
            .as_ref()
            .and_then(|meta| meta.config_values.as_ref())
            .and_then(|v| v.get("thought_level")),
        Some(&json!("medium"))
    );
    let mut overrides = HashMap::new();
    overrides.insert("model".into(), json!("demo-2.5"));
    overrides.insert("thought_level".into(), json!("high"));

    for attempt in 1..=2 {
        harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
        crate::commands::send_task_message_impl(
            &harness.app,
            &state,
            task_id.clone(),
            format!("第 {attempt} 次尝试高强度"),
            vec![],
            Some(TEST_AGENT_PROFILE_ID.into()),
            Some(overrides.clone()),
        )
        .expect("idle follow-up");
        assert!(
            harness
                .wait_for_event(|e| e["type"] == "turn_finished", 15_000)
                .is_some(),
            "rejected follow-up {attempt} did not settle"
        );
        tokio::time::sleep(Duration::from_millis(60)).await;

        let task = state
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .tasks
            .iter()
            .find(|t| t.id == task_id)
            .unwrap()
            .clone();
        assert_eq!(task.status, "error");
        assert!(
            task.error
                .as_deref()
                .unwrap_or("")
                .contains("应用会话选项 `thought_level` 失败"),
            "unexpected error: {:?}",
            task.error
        );
        let meta = task.meta.as_ref().expect("task meta remains present");
        assert_eq!(
            meta.binding, binding_before,
            "rejected config must preserve the existing binding"
        );
        assert_eq!(
            meta.config_values
                .as_ref()
                .and_then(|v| v.get("thought_level")),
            Some(&json!("medium")),
            "rejected config must keep the last effective weight"
        );
        assert_eq!(
            meta.config_values.as_ref().and_then(|v| v.get("model")),
            Some(&json!("demo-2.5"))
        );
        assert_eq!(
            meta.config_options
                .as_ref()
                .and_then(Value::as_array)
                .and_then(|options| options.iter().find(|o| o["id"] == "thought_level"))
                .and_then(|o| o.get("currentValue")),
            Some(&json!("medium"))
        );
        assert!(task.tags.is_empty());
        let log = read_request_log(&harness);
        assert_eq!(
            log.iter()
                .filter(|e| e["method"] == "session/prompt")
                .count(),
            1,
            "attempt {attempt} must not silently prompt with the old weight"
        );
        assert_eq!(
            log.iter()
                .filter(|e| e["method"] == "session/set_config_option"
                    && e["configId"] == "thought_level"
                    && e["value"] == "high")
                .count(),
            attempt,
            "attempt {attempt} must actually retry the requested weight"
        );
    }
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mismatched_config_current_value_blocks_prompt_and_keeps_effective_meta() {
    let harness = TestHarness::new();
    let state = harness.app.state();
    let prompt = "帮我修复登录页在移动端的按钮遮挡问题，并补上加载状态";
    {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let env = &mut data.profiles[0].env;
        set_env(
            env,
            "NOOKMOOR_DEMO_REQUEST_LOG",
            &fixture_request_log(&harness).to_string_lossy(),
        );
        set_env(env, "NOOKMOOR_DEMO_MISMATCH_CONFIG", "thought_level");
    }
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    let created = crate::commands::create_task(
        harness.app.clone(),
        state,
        "bot_forge".into(),
        prompt.into(),
        None,
        None,
        vec![],
        None,
    )
    .expect("create task");
    let task_id = created.tasks[0].id.clone();
    assert!(harness
        .wait_for_event(|e| e["type"] == "turn_finished", 15_000)
        .is_some());
    let before = state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .tasks
        .iter()
        .find(|t| t.id == task_id)
        .unwrap()
        .clone();
    let binding_before = before.meta.as_ref().and_then(|meta| meta.binding.clone());
    assert!(binding_before.is_some());

    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    let mut overrides = HashMap::new();
    overrides.insert("model".into(), json!("demo-2.5"));
    overrides.insert("thought_level".into(), json!("high"));
    crate::commands::send_task_message_impl(
        &harness.app,
        &state,
        task_id.clone(),
        "切到高强度但代理返回旧值".into(),
        vec![],
        Some(TEST_AGENT_PROFILE_ID.into()),
        Some(overrides),
    )
    .expect("idle follow-up");
    assert!(harness
        .wait_for_event(|e| e["type"] == "turn_finished", 15_000)
        .is_some());
    tokio::time::sleep(Duration::from_millis(60)).await;

    let task = state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .tasks
        .iter()
        .find(|t| t.id == task_id)
        .unwrap()
        .clone();
    assert_eq!(task.status, "error");
    let error = task.error.as_deref().unwrap_or("");
    assert!(
        error.contains("应用会话选项 `thought_level` 未生效") && error.contains("当前值为"),
        "unexpected error: {error:?}"
    );
    let meta = task.meta.as_ref().expect("task meta remains present");
    assert_eq!(meta.binding, binding_before);
    assert_eq!(
        meta.config_values
            .as_ref()
            .and_then(|v| v.get("thought_level")),
        Some(&json!("medium"))
    );
    assert_eq!(
        meta.config_values.as_ref().and_then(|v| v.get("model")),
        Some(&json!("demo-2.5"))
    );
    let log = read_request_log(&harness);
    assert_eq!(
        log.iter()
            .filter(|e| e["method"] == "session/prompt")
            .count(),
        1
    );
    assert_eq!(
        log.iter()
            .filter(
                |e| e["method"] == "session/set_config_option" && e["configId"] == "thought_level"
            )
            .count(),
        1
    );
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn late_task_tail_after_turn_finished_merges_once_into_last_assistant() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.clone();
    let prompt = "帮我修复一个小问题：登录页按钮被遮挡了";
    let late_text = "【迟到尾部】最终补充说明";
    let late_tool_output = "late-tail-tool-completed";
    harness.push_task("task_late_tail", prompt);
    let mut req = harness.task_request("task_late_tail", prompt);
    apply_fixture_env(
        &mut req,
        &harness,
        &[
            ("NOOKMOOR_DEMO_LATE_TAIL_TEXT", late_text),
            ("NOOKMOOR_DEMO_LATE_TAIL_TOOL_OUTPUT", late_tool_output),
            ("NOOKMOOR_DEMO_LATE_TAIL_DELAY_MS", "160"),
        ],
    );
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    manager.submit_turn(handle, req);

    assert!(
        harness
            .wait_for_event(|e| e["type"] == "turn_finished", 15_000)
            .is_some(),
        "turn did not finish"
    );
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if events.iter().any(|e| e["type"] == "task_updated") {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "late tail refresh did not arrive"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(160)).await;

    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let finished_index = events
        .iter()
        .position(|e| e["type"] == "turn_finished")
        .expect("turn_finished event");
    let after_finish: Vec<&Value> = events.iter().skip(finished_index + 1).collect();
    assert_eq!(
        after_finish
            .iter()
            .filter(|e| e["type"] == "task_updated")
            .count(),
        1,
        "late tail should coalesce into one data refresh: {after_finish:?}"
    );
    for ghost in [
        "turn_started",
        "turn_finished",
        "message_delta",
        "thought_delta",
        "tool_call",
        "plan",
        "subagents",
        "permission_request",
    ] {
        assert!(
            !after_finish.iter().any(|e| e["type"] == ghost),
            "late tail must not emit ghost {ghost} events: {after_finish:?}"
        );
    }
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "turn_started")
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "turn_finished")
            .count(),
        1
    );

    let state = harness.app.state();
    let data = state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data
        .tasks
        .iter()
        .find(|t| t.id == "task_late_tail")
        .unwrap();
    assert_eq!(task.status, "review");
    assert!(task.error.is_none());
    assert_eq!(
        task.messages.len(),
        2,
        "no extra assistant or user message should be created"
    );
    let assistant = task.messages.last().unwrap();
    assert_eq!(assistant.role, "assistant");
    assert_eq!(assistant.status.as_deref(), Some("done"));
    assert_eq!(
        assistant.content.matches(late_text).count(),
        1,
        "content={}",
        assistant.content
    );
    assert_eq!(task.result, assistant.content);
    assert_eq!(task.result.matches(late_text).count(), 1);
    assert!(task.result.ends_with(late_text));
    assert!(task.session_id.is_some());
    let task_step = task
        .steps
        .iter()
        .find(|step| step.raw_output.as_ref().and_then(Value::as_str) == Some(late_tool_output))
        .expect("known tool completion update merged into task steps");
    assert_eq!(
        task_step.title, "读取 AGENTS.md 与项目结构",
        "known tool title preserved"
    );
    assert_eq!(
        task_step.kind.as_deref(),
        Some("read"),
        "known tool kind preserved"
    );
    assert!(task_step
        .locations
        .as_ref()
        .and_then(Value::as_array)
        .is_some_and(|locations| !locations.is_empty()));
    let assistant_steps = assistant.steps.as_ref().expect("assistant steps retained");
    let assistant_step = assistant_steps
        .iter()
        .find(|step| step.tool_call_id == task_step.tool_call_id)
        .expect("matching assistant tool step");
    assert_eq!(
        assistant_step.raw_output.as_ref().and_then(Value::as_str),
        Some(late_tool_output)
    );

    let saved: AppData =
        serde_json::from_slice(&std::fs::read(harness.data_dir.join(store::DATA_FILE)).unwrap())
            .unwrap();
    let saved_task = saved
        .tasks
        .iter()
        .find(|t| t.id == "task_late_tail")
        .unwrap();
    assert_eq!(saved_task.status, "review");
    assert_eq!(saved_task.messages.len(), 2);
    assert_eq!(saved_task.result.matches(late_text).count(), 1);
    assert_eq!(
        saved_task
            .messages
            .last()
            .unwrap()
            .content
            .matches(late_text)
            .count(),
        1
    );
    assert!(!saved_task.result.contains("迟到的幽灵"));
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn late_task_tail_is_ignored_after_manual_completion() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.clone();
    let state = harness.app.state();
    let prompt = "帮我修复一个小问题：登录页按钮被遮挡了";
    let late_text = "【已完成后的迟到尾部】不应写入";
    harness.push_task("task_late_manual", prompt);
    let mut req = harness.task_request("task_late_manual", prompt);
    apply_fixture_env(
        &mut req,
        &harness,
        &[
            ("NOOKMOOR_DEMO_LATE_TAIL_TEXT", late_text),
            ("NOOKMOOR_DEMO_LATE_TAIL_DELAY_MS", "320"),
        ],
    );
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    manager.submit_turn(handle.clone(), req);
    assert!(harness
        .wait_for_event(|e| e["type"] == "turn_finished", 15_000)
        .is_some());
    let before = state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .tasks
        .iter()
        .find(|t| t.id == "task_late_manual")
        .unwrap()
        .clone();
    assert_eq!(before.status, "review");
    let completed = crate::commands::complete_task_impl(&handle, &state, "task_late_manual".into())
        .await
        .expect("complete_task");
    let done = completed
        .tasks
        .iter()
        .find(|t| t.id == "task_late_manual")
        .unwrap()
        .clone();
    assert_eq!(done.status, "done");
    assert_eq!(done.stop_reason.as_deref(), Some("manual"));
    let result_before_tail = done.result.clone();
    let content_before_tail = done.messages.last().unwrap().content.clone();

    tokio::time::sleep(Duration::from_millis(520)).await;
    let after = state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .tasks
        .iter()
        .find(|t| t.id == "task_late_manual")
        .unwrap()
        .clone();
    assert_eq!(after.status, "done");
    assert_eq!(after.result, result_before_tail);
    assert_eq!(after.messages.len(), done.messages.len());
    assert_eq!(after.messages.last().unwrap().content, content_before_tail);
    assert!(!after.result.contains(late_text));
    assert!(!after.messages.last().unwrap().content.contains(late_text));
    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    assert!(!events.iter().any(|e| e["type"] == "task_updated"));
    harness.shutdown().await;
}

#[test]
fn known_tool_tail_update_rejects_non_terminal_status_and_preserves_legal_output() {
    use crate::acp::apply_known_tool_update;
    let mut steps = vec![ToolStep {
        tool_call_id: "known".into(),
        title: "读取项目规范".into(),
        kind: Some("read".into()),
        status: "completed".into(),
        locations: Some(json!([{"path": "AGENTS.md"}])),
        raw_input: Some(json!({"path": "AGENTS.md"})),
        raw_output: Some(json!("原始输出")),
        content: None,
    }];
    for status in ["pending", "in_progress"] {
        assert!(
            !apply_known_tool_update(
                &mut steps,
                &json!({"toolCallId": "known", "status": status, "rawOutput": "复活输出"}),
            ),
            "explicit {status} must be rejected"
        );
        assert_eq!(steps[0].status, "completed");
        assert_eq!(steps[0].raw_output, Some(json!("原始输出")));
    }
    assert!(!apply_known_tool_update(
        &mut steps,
        &json!({"toolCallId": "unknown", "status": "completed", "rawOutput": "不应写入"}),
    ));
    assert_eq!(steps.len(), 1);

    assert!(apply_known_tool_update(
        &mut steps,
        &json!({"toolCallId": "known", "status": "completed", "rawOutput": "合法补充输出"}),
    ));
    assert_eq!(steps[0].status, "completed");
    assert_eq!(steps[0].title, "读取项目规范");
    assert_eq!(steps[0].kind.as_deref(), Some("read"));
    assert_eq!(steps[0].locations, Some(json!([{"path": "AGENTS.md"}])));
    assert_eq!(steps[0].raw_output, Some(json!("合法补充输出")));

    assert!(apply_known_tool_update(
        &mut steps,
        &json!({"toolCallId": "known", "content": {"type": "text", "text": "无状态补充"}}),
    ));
    assert_eq!(steps[0].status, "completed");
    assert_eq!(steps[0].raw_output, Some(json!("合法补充输出")));
    assert_eq!(
        steps[0].content,
        Some(json!({"type": "text", "text": "无状态补充"}))
    );

    assert!(apply_known_tool_update(
        &mut steps,
        &json!({"toolCallId": "known", "status": "failed", "rawOutput": "失败详情"}),
    ));
    assert_eq!(steps[0].status, "failed");
    assert_eq!(steps[0].raw_output, Some(json!("失败详情")));
}

#[test]
fn agent_profile_defaults_to_five_concurrency() {
    let mut value = serde_json::to_value(test_agent_profile(Path::new("/tmp/none"))).unwrap();
    value.as_object_mut().unwrap().remove("maxConcurrent");
    let parsed: AgentProfile = serde_json::from_value(value).unwrap();
    assert_eq!(parsed.max_concurrent, 5);
    assert_eq!(clamp_max_concurrent(0), 5);
    assert_eq!(clamp_max_concurrent(99), 64);
    assert_eq!(clamp_max_concurrent(3), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn profile_concurrency_limit_queues_excess_turns() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.clone();
    let prompt = "梳理项目资料";
    harness.push_task("task_limit_1", prompt);
    harness.push_task("task_limit_2", prompt);

    let mut first = harness.task_request("task_limit_1", prompt);
    first.profile.max_concurrent = 1;
    let mut second = harness.task_request("task_limit_2", prompt);
    second.profile.max_concurrent = 1;
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();

    manager.submit_turn(handle.clone(), first);
    manager.submit_turn(handle.clone(), second);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    let mut observed_queued = false;
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let started_count = events
            .iter()
            .filter(|e| e["type"] == "turn_started")
            .count();
        let finished_count = events
            .iter()
            .filter(|e| e["type"] == "turn_finished")
            .count();
        if !observed_queued && started_count == 1 && finished_count == 0 {
            let data = harness
                .app
                .state()
                .data
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone();
            let running: Vec<_> = data
                .tasks
                .iter()
                .filter(|t| t.status == "running")
                .collect();
            let queued: Vec<_> = data.tasks.iter().filter(|t| t.status == "queued").collect();
            assert_eq!(
                running.len(),
                1,
                "slot holder should be running: {:?}",
                data.tasks
                    .iter()
                    .map(|t| (&t.id, &t.status))
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                queued.len(),
                1,
                "task beyond concurrency limit must stay queued"
            );
            assert!(
                running[0].started_at.is_some(),
                "running task records its start time"
            );
            assert_eq!(running[0].agent_name.as_deref(), Some("Test ACP Agent"));
            assert!(queued[0].started_at.is_none());
            assert!(queued[0].agent_name.is_none());
            observed_queued = true;
        }
        if finished_count >= 2 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "queued turns did not finish"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        observed_queued,
        "should observe the first running while the second remains queued"
    );

    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let started: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, e)| e["type"] == "turn_started")
        .map(|(i, _)| i)
        .collect();
    let finished: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, e)| e["type"] == "turn_finished")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(started.len(), 2);
    assert_eq!(finished.len(), 2);
    assert!(
        finished[0] < started[1],
        "second turn must wait for the first slot to be released: {events:?}"
    );

    let data = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    for id in ["task_limit_1", "task_limit_2"] {
        let task = data.tasks.iter().find(|t| t.id == id).unwrap();
        assert_eq!(task.status, "review");
        assert!(
            task.started_at.is_some(),
            "{id} should keep its actual start time"
        );
        assert_eq!(task.agent_name.as_deref(), Some("Test ACP Agent"));
    }

    harness.shutdown().await;
}

#[test]
fn clean_generated_title_normalizes_agent_output() {
    use crate::task_metadata::clean_generated_title;
    assert_eq!(
        clean_generated_title("「修复移动端导航闪烁」").as_deref(),
        Some("修复移动端导航闪烁")
    );
    assert_eq!(
        clean_generated_title("标题：整理用户访谈痛点。").as_deref(),
        Some("整理用户访谈痛点")
    );
    assert_eq!(
        clean_generated_title("```\n首页重构\n```").as_deref(),
        Some("首页重构")
    );
    assert_eq!(
        clean_generated_title("{\"title\": \"优化登录流程\"}").as_deref(),
        Some("优化登录流程")
    );
    assert_eq!(clean_generated_title("   \n  "), None);
    let long = clean_generated_title(
        "这是一段非常非常非常非常非常非常非常长的标题内容超过了二十四个字应该被截断",
    );
    assert!(long.unwrap().ends_with('…'));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn task_metadata_reuses_the_main_prompt_and_does_not_pollute_history() {
    for structured in [true, false] {
        let harness = TestHarness::with_demo_adapter(structured);
        let state = harness.app.state();
        let prompt = "你好";
        let title = if structured { prompt } else { "Agent title" };
        let initial = create_metadata_task(&harness, prompt, title);
        assert!(
            initial.tags.is_empty(),
            "new tasks start without automatic tags"
        );
        assert_eq!(initial.title, prompt);
        let has_event = |kind: &str| {
            harness
                .wait_for_event(|e| e["type"] == kind, 8_000)
                .is_some()
        };
        assert!(has_event("turn_finished"));
        if title != prompt {
            assert!(
                has_event("task_title_updated"),
                "title changes must invalidate the snapshot"
            );
        }
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if title != prompt {
            let pos = |kind: &str| events.iter().position(|e| e["type"] == kind).unwrap();
            assert_eq!(pos("task_title_updated") > pos("turn_finished"), structured);
        }

        let log = read_request_log(&harness);
        assert_eq!(
            log.iter().filter(|e| e["method"] == "session/new").count(),
            1
        );
        let prompts: Vec<_> = log
            .iter()
            .filter(|e| e["method"] == "session/prompt")
            .collect();
        assert_eq!(prompts.len(), 1);
        assert_eq!(prompts[0]["taskMetadata"], structured);
        assert_eq!(prompts[0]["textBlocks"].as_array().unwrap().len(), 2);
        assert_eq!(prompts[0]["framed"], true);
        assert_eq!(prompts[0]["text"], prompt);

        let saved: AppData = serde_json::from_slice(
            &std::fs::read(harness.data_dir.join(store::DATA_FILE)).unwrap(),
        )
        .unwrap();
        let task = &saved.tasks[0];
        assert_eq!(task.title, title);
        assert!(
            task.tags.is_empty(),
            "late AI title/project metadata must not backfill tags"
        );
        assert_eq!(task.messages.len(), 2);
        assert_eq!(task.messages[0].content, prompt);
        assert_eq!(task.messages[1].role, "assistant");

        harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
        crate::commands::retry_task_impl(&harness.app, &state, task.id.clone())
            .await
            .unwrap();
        assert!(has_event("turn_finished"));
        let log = read_request_log(&harness);
        let retry = log
            .iter()
            .rev()
            .find(|e| e["method"] == "session/prompt")
            .unwrap();
        assert_eq!(retry["taskMetadata"], false);
        assert_eq!(retry["framed"], false);
        assert_eq!(retry["sessionId"], prompts[0]["sessionId"]);
        assert_eq!(
            state
                .data
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .tasks[0]
                .title,
            title
        );
        assert!(state
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .tasks[0]
            .tags
            .is_empty());
        harness.shutdown().await;
    }
}

fn create_metadata_task(h: &TestHarness, prompt: &str, title: &str) -> Task {
    let state = h.app.state();
    {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let env = &mut data.profiles[0].env;
        set_env(
            env,
            "NOOKMOOR_DEMO_REQUEST_LOG",
            &fixture_request_log(h).to_string_lossy(),
        );
        set_env(env, "NOOKMOOR_DEMO_SESSION_TITLE", title);
    }
    crate::commands::create_task(
        h.app.clone(),
        state,
        "bot_forge".into(),
        prompt.into(),
        None,
        None,
        vec![],
        None,
    )
    .unwrap()
    .tasks
    .remove(0)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn task_metadata_respects_manual_tags_and_clear_while_waiting_for_the_title() {
    let h = TestHarness::with_demo_adapter(true);
    let state = h.app.state();
    let task = create_metadata_task(&h, "你好", "任务标题");
    let manual = vec![
        TaskTag::text("Project", "Manual"),
        TaskTag::text("模块", "筛选"),
    ];
    crate::commands::update_task_tags(state, task.id.clone(), manual.clone()).unwrap();
    assert!(h
        .wait_for_event(|e| e["type"] == "task_title_updated", 8_000)
        .is_some());
    let saved = state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .tasks
        .iter()
        .find(|t| t.id == task.id)
        .unwrap()
        .clone();
    assert_eq!(saved.title, "任务标题");
    assert_eq!(
        saved.tags, manual,
        "late title must not replace manual same-name tags"
    );

    let cleared = create_metadata_task(&h, "你好", "清空标题");
    crate::commands::update_task_tags(state, cleared.id.clone(), vec![]).unwrap();
    h.events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    assert!(h
        .wait_for_event(|e| e["type"] == "task_title_updated", 8_000)
        .is_some());
    let saved = state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .tasks
        .iter()
        .find(|t| t.id == cleared.id)
        .unwrap()
        .clone();
    assert_eq!(saved.title, "清空标题");
    assert!(
        saved.tags.is_empty(),
        "a user-cleared tag row stays empty after late title"
    );
    h.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn child_agents_are_tracked_emitted_and_persisted() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.clone();
    let prompt = "梳理用户访谈里的核心痛点";
    harness.push_task("task_children", prompt);
    let mut req = harness.task_request("task_children", prompt);
    req.profile.env.push(EnvVar {
        key: "NOOKMOOR_DEMO_SUBAGENTS".into(),
        value: "1".into(),
    });
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();

    manager.submit_turn(handle, req);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if events.iter().any(|e| e["type"] == "turn_finished") {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "turn with child agents did not finish"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let child_events: Vec<&Value> = events.iter().filter(|e| e["type"] == "subagents").collect();
    assert!(!child_events.is_empty(), "expected subagents events");
    let last_snapshot = child_events.last().unwrap()["subagents"]
        .as_array()
        .unwrap();
    assert_eq!(
        last_snapshot.len(),
        4,
        "expected four child ACPs: {last_snapshot:?}"
    );
    for child in last_snapshot {
        assert_eq!(child["status"], "done", "child should be finished: {child}");
    }

    let data = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data.tasks.iter().find(|t| t.id == "task_children").unwrap();
    assert_eq!(task.status, "review");
    assert_eq!(task.subagents.len(), 4);
    let by_id = |id: &str| task.subagents.iter().find(|c| c.id == id).unwrap();
    assert_eq!(by_id("child_1").name, "代码检索");
    assert!(by_id("child_1")
        .logs
        .iter()
        .any(|l| l.contains("读取 Login.tsx")));
    assert_eq!(
        by_id("child_2").message.as_deref(),
        Some("正在检查 390px 视口")
    );
    assert_eq!(by_id("child_v2").name, "实现改动");
    assert_eq!(by_id("child_v2").progress.as_deref(), Some("编辑 Hero.tsx"));
    assert_eq!(by_id("child_3").name, "样式梳理");
    assert_eq!(by_id("child_3").progress.as_deref(), Some("扫描样式文件"));
    // Child session tool calls never leak into the root turn steps.
    assert_eq!(task.steps.len(), 3);
    assert!(task
        .steps
        .iter()
        .all(|s| !s.title.contains("Login.tsx") && !s.title.contains("Hero.tsx")));
    let assistant = task.messages.last().unwrap();
    assert_eq!(assistant.subagents.as_ref().map(Vec::len), Some(4));

    harness.shutdown().await;
}

#[tokio::test]
async fn task_tags_update_legacy_cards_without_changing_the_conversation() {
    let harness = TestHarness::new();
    let state = harness.app.state();
    let legacy: Task = serde_json::from_value(json!({
        "id": "task_tags", "botId": "bot_forge", "status": "review", "result": "Ready",
        "messages": [{ "id": "m1", "role": "user", "content": "Build", "createdAt": store::now_iso() }]
    })).unwrap();
    assert!(legacy.tags.is_empty());
    state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .tasks
        .push(legacy);

    let tag = TaskTag::text;
    let tags = vec![
        tag(" 项目 ", " Nookmoor "),
        tag("项目", " "),
        tag(" ", "ignored"),
        tag("项目", "Nookmoor"),
        tag("项目", "Other"),
        tag("任务", "/tmp/a:b"),
    ];
    let expected = vec![
        tag("项目", "Nookmoor"),
        tag("项目", "Other"),
        tag("任务", "/tmp/a:b"),
    ];
    let persisted = || -> AppData {
        serde_json::from_slice(&std::fs::read(harness.data_dir.join(store::DATA_FILE)).unwrap())
            .unwrap()
    };
    let update = |id: &str, tags| crate::commands::update_task_tags(state, id.into(), tags);
    assert!(update("missing", vec![]).is_err());
    let edited = update("task_tags", tags).unwrap();
    let task = &edited.tasks[0];
    assert_eq!(task.status, "review");
    assert_eq!(task.messages.len(), 1);
    assert_eq!(task.messages[0].content, "Build");
    assert_eq!(task.tags, expected);
    assert_eq!(persisted().tasks[0].tags, expected);

    let done = crate::commands::complete_task_impl(&harness.app, &state, task.id.clone())
        .await
        .unwrap();
    assert_eq!(done.tasks[0].tags, expected);
    let cleared = update("task_tags", vec![]).unwrap();
    assert_eq!(cleared.tasks[0].status, "done");
    assert_eq!(cleared.tasks[0].result, "Ready");
    assert!(persisted().tasks[0].tags.is_empty());
}

#[tokio::test]
async fn typed_tags_round_trip_and_reject_invalid_edits_atomically() {
    let harness = TestHarness::new();
    let state = harness.app.state();
    harness.push_task("typed", "Build");
    let update = |tags| crate::commands::update_task_tags(state, "typed".into(), tags);
    let input = json!([
        { "label": " Units ", "value": " 0 " },
        { "label": "Units", "type": "text", "value": "0" },
        { "label": "Units", "type": "number", "value": 0 },
        { "label": "Units", "type": "number", "value": -0.0 },
        { "label": "Units", "type": "rating", "value": 0 },
        { "label": "Units", "type": "boolean", "value": false },
        { "label": "Units", "type": "number", "value": -3.25 },
        { "label": "Score", "type": "rating", "value": 5 },
        { "label": "Score", "type": "rating", "value": 5.0 },
        { "label": "Ready", "type": "boolean", "value": true }
    ]);
    let expected = json!([
        { "label": "Units", "value": "0" },
        { "label": "Units", "type": "number", "value": 0 },
        { "label": "Units", "type": "rating", "value": 0 },
        { "label": "Units", "type": "boolean", "value": false },
        { "label": "Units", "type": "number", "value": -3.25 },
        { "label": "Score", "type": "rating", "value": 5 },
        { "label": "Ready", "type": "boolean", "value": true }
    ]);
    let saved = update(serde_json::from_value(input).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(&saved).unwrap()["tasks"][0]["tags"],
        expected
    );

    let path = harness.data_dir.join(store::DATA_FILE);
    let bytes = std::fs::read(&path).unwrap();
    let raw: Value = serde_json::from_slice(&bytes).unwrap();
    let old_tags = raw["tasks"][0]["tags"].as_array().unwrap();
    assert!(old_tags.iter().all(|tag| tag["value"].is_string()));
    assert_eq!(old_tags[0], expected[0]);
    let reloaded: AppData = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        serde_json::to_value(&reloaded).unwrap()["tasks"][0]["tags"],
        expected
    );

    for (kind, value) in [
        ("boolean", json!("false")),
        ("boolean", json!(1)),
        ("rating", json!(6)),
        ("rating", json!(-1)),
        ("rating", json!(1.5)),
        ("number", json!("0")),
        ("number", Value::Null),
        ("text", json!(false)),
    ] {
        let bad = json!([{ "label": "Bad", "type": kind, "value": value }]);
        assert!(update(serde_json::from_value(bad).unwrap()).is_err());
    }
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    assert_eq!(
        state
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .tasks[0]
            .tags,
        saved.tasks[0].tags
    );
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn task_creation_keeps_only_explicit_typed_tags() {
    let harness = TestHarness::with_demo_adapter(true);
    let state = harness.app.state();
    let create = |tags: Option<serde_json::Value>| {
        crate::commands::create_task(
            harness.app.clone(),
            state,
            "bot_forge".into(),
            "工作树：/dev/worktree/issue-17\n修复按钮".into(),
            tags.map(|value| serde_json::from_value(value).unwrap()),
            None,
            vec![],
            None,
        )
    };
    let bad = json!([{ "label": "Score", "type": "rating", "value": 5.5 }]);
    assert!(create(Some(bad)).is_err());
    assert!(state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .tasks
        .is_empty());

    let input = json!([
        { "label": "Score", "type": "rating", "value": 0 },
        { "label": "Blocked", "type": "boolean", "value": false },
        { "label": "Project", "value": "Manual" },
        { "label": "Project", "value": "Second" },
        { "label": "Project", "value": "Manual" }
    ]);
    let created = create(Some(input)).unwrap();
    let expected = json!([
        { "label": "Score", "type": "rating", "value": 0 },
        { "label": "Blocked", "type": "boolean", "value": false },
        { "label": "Project", "value": "Manual" },
        { "label": "Project", "value": "Second" }
    ]);
    assert_eq!(
        serde_json::to_value(&created.tasks[0].tags).unwrap(),
        expected
    );
    assert!(harness
        .wait_for_event(|e| e["type"] == "turn_finished", 8_000)
        .is_some());
    assert_eq!(
        serde_json::to_value(
            &state
                .data
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .tasks[0]
                .tags
        )
        .unwrap(),
        expected
    );

    let untagged = create(None).unwrap();
    let fresh = untagged
        .tasks
        .iter()
        .find(|t| t.id != created.tasks[0].id)
        .unwrap();
    assert!(
        fresh.tags.is_empty(),
        "new tasks without explicit tags keep tags=[]"
    );
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn task_restore_preserves_explicit_and_empty_tags_without_backfill() {
    let harness = TestHarness::new();
    let state = harness.app.state();
    let manual: Vec<TaskTag> = serde_json::from_value(json!([
        { "label": "Project", "value": "Manual" },
        { "label": "点数", "type": "number", "value": 2 },
        { "label": "评分", "type": "rating", "value": 4 },
        { "label": "完成", "type": "boolean", "value": false }
    ]))
    .unwrap();
    {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let now = store::now_iso();
        data.tasks.push(Task {
            id: "restore_tags".into(),
            bot_id: "bot_forge".into(),
            title: "恢复保留".into(),
            prompt: "恢复保留".into(),
            tags: manual.clone(),
            messages: vec![user_message("u1", "恢复保留")],
            model_id: TEST_AGENT_PROFILE_ID.into(),
            status: "review".into(),
            created_at: now.clone(),
            updated_at: now,
            started_at: None,
            finished_at: None,
            result: "done".into(),
            error: None,
            stop_reason: None,
            duration_ms: None,
            usage: None,
            steps: vec![],
            plan: vec![],
            subagents: vec![],
            pending_permission: None,
            permission_history: vec![],
            attachments: vec![],
            meta: None,
            session_id: None,
            agent_name: None,
            undelivered_user_message_id: None,
        });
        let mut empty = data.tasks.last().unwrap().clone();
        empty.id = "restore_empty".into();
        empty.tags = vec![];
        data.tasks.push(empty);
        store::save_data(&state.data_dir, &data).unwrap();
    }
    let restarted = harness.restart();
    let data = restarted
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let manual_task = data.tasks.iter().find(|t| t.id == "restore_tags").unwrap();
    assert_eq!(manual_task.tags, manual);
    let empty_task = data.tasks.iter().find(|t| t.id == "restore_empty").unwrap();
    assert!(empty_task.tags.is_empty());
    restarted.shutdown().await;
    harness.shutdown().await;
}

#[test]
fn malformed_stored_tags_do_not_discard_tasks_or_other_tags() {
    let data: AppData = serde_json::from_value(json!({
        "tasks": [
            { "id": "legacy", "botId": "demo", "tags": [
                { "label": "任务", "value": "handwritten" },
                { "label": "invalid", "type": "rating", "value": "6" },
                { "label": "future", "type": "bad-type", "value": "data" },
                { "label": "Ready", "type": "boolean", "value": "false" }
            ] },
            { "id": "other", "botId": "demo", "tags": null }
        ]
    }))
    .unwrap();
    assert_eq!(data.tasks.len(), 2);
    assert!(data.tasks[1].tags.is_empty());
    assert_eq!(
        serde_json::to_value(&data.tasks[0].tags).unwrap(),
        json!([
            { "label": "任务", "value": "handwritten" },
            { "label": "Ready", "type": "boolean", "value": false }
        ])
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn finished_task_awaits_user_review_and_confirmation() {
    let harness = TestHarness::new();
    let handle = harness.app.clone();
    let prompt = "梳理用户访谈里的核心痛点";
    harness.push_task("task_review", prompt);
    let req = harness.task_request("task_review", prompt);
    harness.run_turn(req).await;

    let state = harness.app.state();
    let data = state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data.tasks.iter().find(|t| t.id == "task_review").unwrap();
    assert_eq!(
        task.status, "review",
        "finished agent turn must wait for user review"
    );
    assert!(task.result.contains("访谈"));
    let message_count = task.messages.len();

    let snapshot = crate::commands::complete_task_impl(&handle, &state, "task_review".into())
        .await
        .expect("complete_task");
    let task = snapshot
        .tasks
        .iter()
        .find(|t| t.id == "task_review")
        .unwrap();
    assert_eq!(task.status, "done");
    assert_eq!(task.stop_reason.as_deref(), Some("manual"));
    assert!(
        task.result.contains("访谈"),
        "result should be preserved on review confirmation"
    );
    assert_eq!(
        task.messages.len(),
        message_count,
        "review confirmation must not duplicate assistant output"
    );
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_queued_task_settles_immediately_without_starting_turn() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.clone();
    let prompt = "梳理项目资料";
    harness.push_task("task_slot_1", prompt);
    harness.push_task("task_slot_2", prompt);
    let mut first = harness.task_request("task_slot_1", prompt);
    first.profile.max_concurrent = 1;
    let mut second = harness.task_request("task_slot_2", prompt);
    second.profile.max_concurrent = 1;
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();

    manager.submit_turn(handle.clone(), first);

    // Wait until the first task has acquired the only concurrency slot and started.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if events
            .iter()
            .any(|e| e["type"] == "turn_started" && e["target"]["id"] == "task_slot_1")
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "first turn did not start"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let running = data.tasks.iter().find(|t| t.id == "task_slot_1").unwrap();
        assert_eq!(
            running.status, "running",
            "started task must not remain queued"
        );
        assert!(running.started_at.is_some());
        assert_eq!(running.agent_name.as_deref(), Some("Test ACP Agent"));
    }

    // Submitting the second task now deterministically queues it behind the occupied slot.
    manager.submit_turn(handle.clone(), second);
    tokio::time::sleep(Duration::from_millis(60)).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let waiting = data.tasks.iter().find(|t| t.id == "task_slot_2").unwrap();
        assert_eq!(
            waiting.status, "queued",
            "task waiting for a slot stays queued"
        );
        assert!(waiting.started_at.is_none());
        assert!(waiting.agent_name.is_none());
    }
    let target2 = AcpTarget {
        kind: "task".into(),
        id: "task_slot_2".into(),
    };
    manager.cancel_target(&handle, &target2).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_slot_2").unwrap();
        assert_eq!(task.status, "cancelled");
        assert_eq!(task.stop_reason.as_deref(), Some("cancelled"));
        assert!(
            task.started_at.is_none(),
            "cancelled queued task never started"
        );
        assert_eq!(
            task.messages.last().unwrap().status.as_deref(),
            Some("cancelled")
        );
    }

    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if events
            .iter()
            .any(|e| e["type"] == "turn_finished" && e["target"]["id"] == "task_slot_1")
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "first turn did not finish"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let events = harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let started_ids: Vec<&str> = events
        .iter()
        .filter(|e| e["type"] == "turn_started")
        .filter_map(|e| e["target"]["id"].as_str())
        .collect();
    assert_eq!(
        started_ids,
        vec!["task_slot_1"],
        "cancelled queued task must never start: {events:?}"
    );
    let data = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task1 = data.tasks.iter().find(|t| t.id == "task_slot_1").unwrap();
    assert_eq!(task1.status, "review");
    assert!(task1.started_at.is_some());
    assert_eq!(task1.agent_name.as_deref(), Some("Test ACP Agent"));
    let task2 = data.tasks.iter().find(|t| t.id == "task_slot_2").unwrap();
    assert_eq!(task2.status, "cancelled");

    harness.shutdown().await;
}

/* ----------------------- session restore regressions ---------------------- */

fn set_env(env: &mut Vec<EnvVar>, key: &str, value: &str) {
    env.retain(|item| item.key != key);
    env.push(EnvVar {
        key: key.to_string(),
        value: value.to_string(),
    });
}

fn fixture_state_file(h: &TestHarness) -> PathBuf {
    h.base.join("fixture-state.json")
}

fn fixture_request_log(h: &TestHarness) -> PathBuf {
    h.base.join("fixture-requests.log")
}

fn apply_fixture_env(req: &mut TurnRequest, h: &TestHarness, extra: &[(&str, &str)]) {
    set_env(
        &mut req.profile.env,
        "NOOKMOOR_DEMO_STATE_FILE",
        &fixture_state_file(h).to_string_lossy(),
    );
    set_env(
        &mut req.profile.env,
        "NOOKMOOR_DEMO_REQUEST_LOG",
        &fixture_request_log(h).to_string_lossy(),
    );
    for (key, value) in extra {
        set_env(&mut req.profile.env, key, value);
    }
}

fn read_request_log(h: &TestHarness) -> Vec<Value> {
    std::fs::read_to_string(fixture_request_log(h))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect()
}

fn conv_request(
    h: &TestHarness,
    conversation_id: &str,
    prompt: &str,
    user_message_id: Option<String>,
) -> TurnRequest {
    TurnRequest {
        target: AcpTarget {
            kind: "conversation".into(),
            id: conversation_id.into(),
        },
        profile: test_agent_profile(&h.agent_path),
        cwd: h.project_dir.clone(),
        user_text: prompt.into(),
        attachments: vec![],
        frame: None,
        meta_prefs: None,
        config_overrides: HashMap::new(),
        message_id: format!("assistant_{conversation_id}"),
        started_at: store::now_iso(),
        user_message_id,
        initial_task: None,
        delegation_depth: 0,
        force_fresh: false,
    }
}

fn push_task_history(
    h: &TestHarness,
    task_id: &str,
    messages: Vec<ChatMessage>,
    session_id: Option<String>,
    meta: Option<SessionMeta>,
) {
    h.push_task(task_id, "旧任务");
    let state = h.app.state();
    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    let task = data.tasks.iter_mut().find(|t| t.id == task_id).unwrap();
    task.messages = messages;
    task.session_id = session_id;
    task.meta = meta;
    task.status = "queued".into();
}

#[allow(dead_code)]
fn save_test_state(state: &AppState, data: &AppData) {
    store::save_data(&state.data_dir, data).unwrap();
}

fn done_assistant(id: &str, content: &str) -> ChatMessage {
    ChatMessage {
        id: id.into(),
        role: "assistant".into(),
        content: content.into(),
        created_at: store::now_iso(),
        status: Some("done".into()),
        stop_reason: Some("end_turn".into()),
        ..Default::default()
    }
}

fn user_message(id: &str, content: &str) -> ChatMessage {
    ChatMessage {
        id: id.into(),
        role: "user".into(),
        content: content.into(),
        created_at: store::now_iso(),
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bot_collaboration_returns_final_results_and_creates_linked_tasks() {
    let h = TestHarness::new();
    {
        let state = h.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let mut other = data.bots[0].clone();
        other.id = "bot_research".into();
        other.name = "Scholar".into();
        data.bots.push(other);
        let env = &mut data.profiles[0].env;
        set_env(
            env,
            "NOOKMOOR_DEMO_STATE_FILE",
            &fixture_state_file(&h).to_string_lossy(),
        );
        set_env(
            env,
            "NOOKMOOR_DEMO_REQUEST_LOG",
            &fixture_request_log(&h).to_string_lossy(),
        );
    }
    let source = AcpTarget {
        kind: "bot_chat".into(),
        id: "bot_forge".into(),
    };
    assert!(crate::mcp::tools::collaboration::ask_bot(
        &h.app,
        &source,
        json!({"botId":"bot_research","prompt":"你好"}),
        3,
        || true,
    )
    .await
    .is_err());
    assert!(crate::mcp::tools::collaboration::ask_bot(
        &h.app,
        &source,
        json!({"botId":"bot_forge","prompt":"你好"}),
        0,
        || true,
    )
    .await
    .is_err());

    let mut delegated_tasks = Vec::new();
    for prompt in ["你好", "这个项目的结构是什么？"] {
        let result = crate::mcp::tools::collaboration::ask_bot(
            &h.app,
            &source,
            json!({"botId":"bot_research","prompt":prompt}),
            0,
            || true,
        )
        .await
        .unwrap();
        assert_eq!(result["botId"], "bot_research");
        assert_eq!(result["status"], "review");
        assert!(result["result"]
            .as_str()
            .is_some_and(|text| !text.is_empty()));
        assert!(result["taskId"].as_str().is_some_and(|id| !id.is_empty()));
        assert!(result["messageLink"]
            .as_str()
            .is_some_and(|link| link.contains("nookmoor://task/")));
        assert_eq!(result["tags"], json!([{"label":"Bot","value":"Forge"}]));
        delegated_tasks.push(result["taskId"].as_str().unwrap().to_string());
    }
    let log = read_request_log(&h);
    let prompts: Vec<_> = log
        .iter()
        .filter(|entry| entry["method"] == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 2);
    assert_ne!(prompts[0]["sessionId"], prompts[1]["sessionId"]);
    assert_eq!(prompts[0]["text"], "你好");
    assert_eq!(prompts[1]["text"], "这个项目的结构是什么？");
    assert!(prompts.iter().all(|entry| entry["framed"] == true));
    {
        let state = h.app.state();
        let data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        // Delegated work lives on the target bot's task board, not its chat thread.
        let tasks: Vec<_> = data
            .tasks
            .iter()
            .filter(|task| task.bot_id == "bot_research")
            .collect();
        assert_eq!(tasks.len(), 2);
        for task_id in &delegated_tasks {
            let task = tasks.iter().find(|task| task.id == *task_id).unwrap();
            assert_eq!(task.tags, vec![TaskTag::text("Bot", "Forge")]);
            assert!(task.result.contains("今天想一起处理什么") || !task.result.is_empty());
            assert!(task.session_id.is_some());
            assert_eq!(task.agent_name.as_deref(), Some("Test ACP Agent"));
        }
        assert!(data
            .bot_chats
            .get("bot_research")
            .is_none_or(|thread| thread.messages.is_empty()));
        assert!(tasks.iter().all(|task| task.status == "review"));
    }

    {
        let state = h.app.state();
        state
            .acp
            .profile_limits
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(TEST_AGENT_PROFILE_ID.into(), 1);
        state
            .acp
            .profile_slots
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(
                TEST_AGENT_PROFILE_ID.into(),
                crate::acp::ProfileSlotState {
                    active: 1,
                    ..Default::default()
                },
            );
    }
    let limited = crate::mcp::tools::collaboration::ask_bot(
        &h.app,
        &source,
        json!({"botId":"bot_research","prompt":"不要再执行"}),
        0,
        || true,
    )
    .await
    .unwrap_err();
    assert!(limited.contains("concurrency limit"));
    {
        let state = h.app.state();
        state
            .acp
            .profile_limits
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(TEST_AGENT_PROFILE_ID);
        state
            .acp
            .profile_slots
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(TEST_AGENT_PROFILE_ID);
    }

    let created = crate::mcp::tools::call(
        &h.app,
        &source,
        "create_task",
        json!({
            "prompt":"整理两个 Bot 的协作结果",
            "tags":[{"label":"类型","value":"协作"}]
        }),
    )
    .unwrap();
    let task_id = created["id"].as_str().unwrap();
    assert_eq!(created["url"], format!("nookmoor://task/{task_id}"));
    assert!(created["messageLink"]
        .as_str()
        .is_some_and(|link| link.contains(&format!("nookmoor://task/{task_id}"))));
    {
        let state = h.app.state();
        let data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data.tasks.iter().find(|task| task.id == task_id).unwrap();
        assert_eq!(task.bot_id, "bot_forge");
        assert_eq!(task.tags, vec![TaskTag::text("类型", "协作")]);
    }
    h.shutdown().await;
}

/* -------------------- scoped MCP over an ACP session ---------------------- */

/// Default lib tests use a loopback client in the Node fixture. Set
/// NOOKMOOR_DEMO_MCP_BINARY to the built Nookmoor to include its stdio bridge.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nookmoor_mcp_task_load_and_bot_local_history_keep_their_scope() {
    for (scope, feature, method, edited) in [
        ("task", "NOOKMOOR_DEMO_LOAD", "session/load", "current"),
        ("bot_chat", "NOOKMOOR_DEMO_RESUME", "session/resume", "peer"),
    ] {
        let original = TestHarness::new();
        for id in ["current", "peer", "foreign"] {
            original.push_task(id, "first");
        }
        {
            let state = original.app.state();
            let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
            data.bot_chats
                .get_mut("bot_forge")
                .unwrap()
                .messages
                .push(user_message("bot_1", "first"));
            let mut other = data.bots[0].clone();
            other.id = "other_bot".into();
            data.bots.push(other);
            data.tasks[2].bot_id = "other_bot".into();
            for task in &mut data.tasks {
                task.tags = vec![
                    TaskTag::text("project", "fixture"),
                    TaskTag::text("obsolete", "1"),
                ];
            }
        }
        let mut h = original.restart();
        for (round, text) in [(0, "first"), (1, "second")] {
            let state = h.app.state();
            {
                let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
                if round == 1 {
                    let next = user_message("followup", text);
                    if scope == "task" {
                        data.tasks[0].status = "queued".into();
                        data.tasks[0].messages.push(next);
                    } else {
                        data.bot_chats
                            .get_mut("bot_forge")
                            .unwrap()
                            .messages
                            .push(next);
                    }
                }
                data.profiles[0].cached_meta = Some(SessionMeta {
                    config_options: Some(json!([{
                        "id":"model","category":"model","type":"select",
                        "options":[{"value":"demo-2.5","name":"Fixture model"}]
                    }])),
                    ..Default::default()
                });
                data.profiles[0].cached_meta_updated_at = Some(store::now_iso());
                crate::commands::cache_profile_quota(
                    &mut data,
                    TEST_AGENT_PROFILE_ID,
                    vec![QuotaPool {
                        pool_id: "plan".into(),
                        meters: vec![QuotaMeter {
                            meter_id: "requests".into(),
                            used_percent: Some(42.0),
                            ..Default::default()
                        }],
                        ..Default::default()
                    }],
                );
            }
            let mut req = if scope == "task" {
                h.task_request("current", text)
            } else {
                h.bot_chat_request("bot_forge", text)
            };
            let snapshot_file = h.data_dir.join(store::DATA_FILE);
            apply_fixture_env(
                &mut req,
                &h,
                &[
                    (feature, "1"),
                    ("NOOKMOOR_DEMO_MCP", scope),
                    ("NOOKMOOR_DEMO_SNAPSHOT", &snapshot_file.to_string_lossy()),
                ],
            );
            let target = req.target.clone();
            h.run_turn(req).await;
            let events = h
                .events
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone();
            let end = events
                .iter()
                .find(|e| e["type"] == "turn_finished")
                .expect("prompt finished");
            assert!(end["error"].is_null(), "{scope}: {}", end["error"]);
            let changes: Vec<_> = events
                .iter()
                .filter(|e| e["type"] == "task_tags_updated")
                .collect();
            assert_eq!(changes.len(), 1, "no updates outside live prompts");
            assert_eq!(changes[0]["target"], json!({"kind":"task","id":edited}));

            // Task sessions stay alive for native config calls. Bot chats close after the final result.
            if scope == "task" {
                h.manager()
                    .set_config_option(&h.app, &target, "test_idle", json!("idle"))
                    .await
                    .unwrap();
            }
            let saved = std::fs::read_to_string(snapshot_file).unwrap();
            let snapshot: AppData = serde_json::from_str(&saved).unwrap();
            for task in snapshot.tasks {
                if task.id == edited {
                    assert_eq!(
                        serde_json::to_value(task.tags).unwrap(),
                        json!([
                            {"label":"project","value":"fixture"},
                            {"label":"stage","value":"QA"},
                            {"label":"count","type":"number","value":0},
                            {"label":"score","type":"rating","value":4 + round},
                            {"label":"ready","type":"boolean","value":false}
                        ])
                    );
                } else {
                    assert_eq!(
                        task.tags,
                        [
                            TaskTag::text("project", "fixture"),
                            TaskTag::text("obsolete", "1")
                        ]
                    );
                }
            }
            let log = read_request_log(&h);
            if scope == "task" {
                assert!(log
                    .iter()
                    .any(|e| e["method"] == "session/set_config_option"));
            }
            assert_eq!(
                log.iter().filter(|e| e["method"] == "session/new").count(),
                if scope == "bot_chat" { round + 1 } else { 1 }
            );
            assert_eq!(
                log.iter().filter(|e| e["method"] == method).count(),
                if scope == "bot_chat" { 0 } else { round }
            );
            let prompts: Vec<_> = log
                .iter()
                .filter(|e| e["method"] == "session/prompt")
                .collect();
            assert_eq!(prompts.len(), round + 1);
            if scope == "task" {
                assert_eq!(prompts[round]["sessionId"], prompts[0]["sessionId"]);
            } else if round == 1 {
                assert_ne!(prompts[round]["sessionId"], prompts[0]["sessionId"]);
            }
            let stdio = std::env::var_os("NOOKMOOR_DEMO_MCP_BINARY").is_some_and(|v| !v.is_empty());
            assert_eq!(
                prompts[round]["mcpTransport"],
                if stdio { "stdio" } else { "loopback" }
            );
            assert_eq!(prompts[round]["framed"], scope == "bot_chat" || round == 0);
            assert_eq!(prompts[round]["text"], text);
            for record in [
                saved,
                serde_json::to_string(&events).unwrap(),
                serde_json::to_string(&log).unwrap(),
                std::fs::read_to_string(fixture_state_file(&h)).unwrap(),
            ] {
                assert!(!record.contains("NOOKMOOR_MCP_TOKEN"));
            }
            h.shutdown().await;
            if round == 0 {
                h = h.restart();
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nookmoor_mcp_is_absent_from_global_chat_and_model_probes() {
    let h = TestHarness::new();
    let state = h.app.state();
    state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .conversations
        .push(Conversation {
            id: "plain".into(),
            model_id: TEST_AGENT_PROFILE_ID.into(),
            messages: vec![user_message("u1", "hello")],
            ..Default::default()
        });
    let mut req = conv_request(&h, "plain", "hello", Some("u1".into()));
    apply_fixture_env(&mut req, &h, &[("NOOKMOOR_DEMO_MCP", "conversation")]);
    crate::acp::fetch_profile_meta(&h.app, &req.profile)
        .await
        .unwrap();
    h.run_turn(req).await;
    let data = state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    assert_eq!(
        data.conversations[0]
            .messages
            .last()
            .unwrap()
            .status
            .as_deref(),
        Some("done")
    );
    assert_eq!(
        read_request_log(&h)
            .iter()
            .filter(|e| e["method"] == "session/new")
            .count(),
        2
    );
    h.shutdown().await;
}

fn write_project_skill(project_dir: &Path) {
    let dir = project_dir.join("skills").join("nookmoor");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("SKILL.md"), "# Nookmoor fixture skill\n").unwrap();
    std::fs::write(
        dir.join("scripts").join("call.mjs"),
        "// fixture placeholder\n",
    )
    .unwrap();
}

fn skill_reports(h: &TestHarness) -> Vec<Value> {
    std::fs::read_to_string(h.base.join("skill-report.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn project_skill_env_is_opt_in_for_tasks_and_bot_chats_only() {
    // Task with both conventional project files: receives a fresh valid credential and can write tags.
    let h = TestHarness::new();
    write_project_skill(&h.project_dir);
    h.push_task("skill_task", "skill task");
    let mut req = h.task_request("skill_task", "skill task");
    let report = h.base.join("skill-report.jsonl");
    apply_fixture_env(
        &mut req,
        &h,
        &[
            ("NOOKMOOR_DEMO_SKILL_REPORT", &report.to_string_lossy()),
            ("NOOKMOOR_DEMO_SKILL_TAG", "1"),
        ],
    );
    // Profile spoofing must be discarded; the real per-connection values win.
    set_env(&mut req.profile.env, "NOOKMOOR_SKILL_PORT", "1");
    set_env(
        &mut req.profile.env,
        "NOOKMOOR_SKILL_KEY",
        "ffffffffffffffffffffffffffffffff",
    );
    h.run_turn(req).await;
    let reports = skill_reports(&h);
    assert!(
        reports.iter().any(|r| r["stage"] == "session/new"
            && r["configured"] == true
            && r["portOk"] == true
            && r["keyOk"] == true
            && r["opened"] == true),
        "{reports:?}"
    );
    assert!(
        reports.iter().any(|r| r["stage"] == "session/prompt"
            && r["called"] == true
            && r["tagChanged"] == true),
        "{reports:?}"
    );
    let data = h
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data.tasks.iter().find(|t| t.id == "skill_task").unwrap();
    assert!(serde_json::to_value(&task.tags)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .any(|tag| tag["label"] == "skill" && tag["value"] == "probe"));
    assert!(h
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .any(|e| e["type"] == "task_tags_updated" && e["target"]["id"] == "skill_task"));
    h.shutdown().await;

    // Bot chat with both files also gets a skill connection scoped to the same Bot.
    let h = TestHarness::new();
    write_project_skill(&h.project_dir);
    h.push_task("chat_peer", "peer");
    let mut req = h.bot_chat_request("bot_forge", "skill chat");
    let report = h.base.join("skill-report.jsonl");
    apply_fixture_env(
        &mut req,
        &h,
        &[
            ("NOOKMOOR_DEMO_SKILL_REPORT", &report.to_string_lossy()),
            ("NOOKMOOR_DEMO_SKILL_TAG", "1"),
        ],
    );
    h.run_turn(req).await;
    let reports = skill_reports(&h);
    assert!(
        reports
            .iter()
            .any(|r| r["stage"] == "session/new" && r["configured"] == true && r["opened"] == true),
        "{reports:?}"
    );
    assert!(
        reports.iter().any(|r| r["stage"] == "session/prompt"
            && r["called"] == true
            && r["target"] == true
            && r["tagChanged"] == true),
        "{reports:?}"
    );
    let data = h
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data.tasks.iter().find(|t| t.id == "chat_peer").unwrap();
    assert!(serde_json::to_value(&task.tags)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .any(|tag| tag["label"] == "skill" && tag["value"] == "probe"));
    h.shutdown().await;

    // Missing call.mjs: not injected, and profile spoofed credentials are stripped.
    let h = TestHarness::new();
    let dir = h.project_dir.join("skills").join("nookmoor");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("SKILL.md"), "# incomplete skill\n").unwrap();
    h.push_task("no_skill", "plain");
    let mut req = h.task_request("no_skill", "plain");
    let report = h.base.join("skill-report.jsonl");
    apply_fixture_env(
        &mut req,
        &h,
        &[("NOOKMOOR_DEMO_SKILL_REPORT", &report.to_string_lossy())],
    );
    set_env(&mut req.profile.env, "NOOKMOOR_SKILL_PORT", "45678");
    set_env(
        &mut req.profile.env,
        "NOOKMOOR_SKILL_KEY",
        "0123456789abcdef0123456789abcdef",
    );
    h.run_turn(req).await;
    let reports = skill_reports(&h);
    assert!(
        reports.iter().any(|r| r["stage"] == "session/new"
            && r["configured"] == false
            && r["opened"] == false),
        "{reports:?}"
    );
    assert!(
        reports.iter().all(|r| r["stage"] != "session/prompt"),
        "{reports:?}"
    );
    h.shutdown().await;

    // Global conversations never receive project-skill credentials, even in a supporting directory.
    let h = TestHarness::new();
    write_project_skill(&h.project_dir);
    let state = h.app.state();
    state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .conversations
        .push(Conversation {
            id: "skill_plain".into(),
            model_id: TEST_AGENT_PROFILE_ID.into(),
            messages: vec![user_message("u1", "hello")],
            ..Default::default()
        });
    let mut req = conv_request(&h, "skill_plain", "hello", Some("u1".into()));
    let report = h.base.join("skill-report.jsonl");
    apply_fixture_env(
        &mut req,
        &h,
        &[("NOOKMOOR_DEMO_SKILL_REPORT", &report.to_string_lossy())],
    );
    set_env(&mut req.profile.env, "NOOKMOOR_SKILL_PORT", "45678");
    set_env(
        &mut req.profile.env,
        "NOOKMOOR_SKILL_KEY",
        "0123456789abcdef0123456789abcdef",
    );
    h.run_turn(req).await;
    let reports = skill_reports(&h);
    assert!(
        reports.iter().any(|r| r["stage"] == "session/new"
            && r["configured"] == false
            && r["opened"] == false
            && r["mcpServers"] == 0),
        "{reports:?}"
    );
    assert!(
        reports.iter().all(|r| r["stage"] != "session/prompt"),
        "{reports:?}"
    );
    h.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_tasks_in_one_project_keep_independent_skill_connections() {
    let h = TestHarness::new();
    write_project_skill(&h.project_dir);
    for id in ["parallel_a", "parallel_b"] {
        h.push_task(id, "parallel");
    }
    let report = h.base.join("skill-report.jsonl");
    let mut a = h.task_request("parallel_a", "parallel a");
    let mut b = h.task_request("parallel_b", "parallel b");
    for req in [&mut a, &mut b] {
        apply_fixture_env(
            req,
            &h,
            &[
                ("NOOKMOOR_DEMO_SKILL_REPORT", &report.to_string_lossy()),
                ("NOOKMOOR_DEMO_SKILL_TAG", "1"),
            ],
        );
        set_env(&mut req.profile.env, "NOOKMOOR_SKILL_PORT", "1");
        set_env(
            &mut req.profile.env,
            "NOOKMOOR_SKILL_KEY",
            "ffffffffffffffffffffffffffffffff",
        );
    }
    tokio::join!(h.run_turn(a), h.run_turn(b));
    let snapshot = h
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    for id in ["parallel_a", "parallel_b"] {
        let task = snapshot.tasks.iter().find(|t| t.id == id).unwrap();
        assert!(
            serde_json::to_value(&task.tags)
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .any(|tag| tag["label"] == "skill" && tag["value"] == "probe"),
            "task {id} should be updated by its own skill connection"
        );
    }
    let reports = skill_reports(&h);
    let opened = reports
        .iter()
        .filter(|r| r["stage"] == "session/new" && r["configured"] == true && r["opened"] == true)
        .count();
    let called = reports
        .iter()
        .filter(|r| {
            r["stage"] == "session/prompt" && r["called"] == true && r["tagChanged"] == true
        })
        .count();
    assert_eq!(opened, 2, "{reports:?}");
    assert_eq!(called, 2, "{reports:?}");
    h.shutdown().await;
}

/// Local real-project-Skill smoke test. Default ignored; set NOOKMOOR_TEST_SKILL_DIR to a directory
/// containing SKILL.md and scripts/call.mjs. Files are copied into a temporary TestHarness project.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires NOOKMOOR_TEST_SKILL_DIR pointing to a project Skill directory"]
async fn real_project_skill_script_updates_synthetic_task_card() {
    let source = std::env::var_os("NOOKMOOR_TEST_SKILL_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .expect(
            "set NOOKMOOR_TEST_SKILL_DIR to a directory containing SKILL.md and scripts/call.mjs",
        );
    let source_skill = source.join("SKILL.md");
    let source_script = source.join("scripts").join("call.mjs");
    assert!(
        source_skill.is_file(),
        "NOOKMOOR_TEST_SKILL_DIR must contain SKILL.md"
    );
    assert!(
        source_script.is_file(),
        "NOOKMOOR_TEST_SKILL_DIR must contain scripts/call.mjs"
    );

    let h = TestHarness::new();
    let dest = h.project_dir.join("skills").join("nookmoor");
    std::fs::create_dir_all(dest.join("scripts")).unwrap();
    std::fs::copy(&source_skill, dest.join("SKILL.md")).unwrap();
    std::fs::copy(&source_script, dest.join("scripts").join("call.mjs")).unwrap();
    h.push_task("real_skill_card", "真实项目 Skill 联调");
    {
        let state = h.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|task| task.id == "real_skill_card")
            .unwrap();
        task.tags = vec![TaskTag::text("project", "fixture")];
    }
    let report = h.base.join("project-skill-cli-report.jsonl");
    let mut req = h.task_request("real_skill_card", "真实项目 Skill 联调");
    apply_fixture_env(
        &mut req,
        &h,
        &[
            ("NOOKMOOR_DEMO_SKILL_CLI", "1"),
            ("NOOKMOOR_DEMO_SKILL_CLI_REPORT", &report.to_string_lossy()),
        ],
    );
    h.run_turn(req).await;

    let events = h
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let end = events
        .iter()
        .find(|e| e["type"] == "turn_finished")
        .expect("turn finished");
    assert!(
        end["error"].is_null(),
        "real project Skill turn failed: {}",
        end["error"]
    );
    let data = h
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let task = data
        .tasks
        .iter()
        .find(|task| task.id == "real_skill_card")
        .unwrap();
    assert_eq!(task.status, "review");
    let tags = serde_json::to_value(&task.tags).unwrap();
    let tags = tags.as_array().unwrap();
    assert!(tags
        .iter()
        .any(|tag| tag["label"] == "project" && tag["value"] == "fixture"));
    assert!(tags
        .iter()
        .any(|tag| tag["label"] == "类型" && tag["value"] == "测试"));
    assert!(tags
        .iter()
        .any(|tag| tag["label"] == "优先级" && tag["type"] == "number" && tag["value"] == 2));
    assert!(tags
        .iter()
        .any(|tag| tag["label"] == "已验证" && tag["type"] == "boolean" && tag["value"] == true));
    assert!(events
        .iter()
        .any(|e| e["type"] == "task_tags_updated" && e["target"]["id"] == "real_skill_card"));

    let reports: Vec<Value> = std::fs::read_to_string(&report)
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect();
    assert_eq!(reports.len(), 1, "{reports:?}");
    let entry = &reports[0];
    assert_eq!(
        entry["tools"],
        json!([
            "list_models",
            "get_usage",
            "list_tasks",
            "get_task",
            "update_task_tags"
        ])
    );
    assert!(entry["modelProfiles"].as_u64().unwrap_or(0) >= 1);
    assert!(entry["usageProfiles"].as_u64().unwrap_or(0) >= 1);
    assert_eq!(entry["taskId"], "real_skill_card");
    assert_eq!(entry["changed"], true);
    assert_eq!(entry["reread"], true);
    h.shutdown().await;
}

#[tokio::test]
async fn file_mentions_resolve_the_chat_scope_and_reject_invalid_targets() {
    use crate::commands::{prepare_project_attachment, search_project_files};
    let h = TestHarness::new();
    h.push_task("card", "test");
    let app = &h.app;
    let state = app.state();
    state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .bot_chats
        .clear(); // New task before the first Bot chat.
    state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .conversations
        .extend([
            Conversation {
                id: "general".into(),
                ..Default::default()
            },
            Conversation {
                id: "custom".into(),
                cwd: Some(h.project_dir.to_string_lossy().into_owned()),
                ..Default::default()
            },
        ]);
    std::fs::write(state.workspace_dir.join("general.md"), "workspace").unwrap();
    std::fs::write(h.project_dir.join("src/file name.ts"), "project").unwrap();
    let target = |kind: &str, id: &str| {
        Some(AcpTarget {
            kind: kind.into(),
            id: id.into(),
        })
    };
    for scope in [None, target("conversation", "general")] {
        assert_eq!(
            search_project_files(app.clone(), scope.clone(), "".into())
                .await
                .unwrap(),
            ["general.md"]
        );
        assert!(
            prepare_project_attachment(app.clone(), scope, "src/file name.ts".into())
                .await
                .is_err()
        );
    }
    for scope in [
        target("bot_chat", "bot_forge"),
        target("task", "card"),
        target("conversation", "custom"),
    ] {
        let hits = search_project_files(app.clone(), scope.clone(), "SRC/FILE".into())
            .await
            .unwrap();
        assert_eq!(hits, ["src/file name.ts"]);
        let file = prepare_project_attachment(app.clone(), scope, hits[0].clone())
            .await
            .unwrap();
        assert_eq!(file.name, hits[0]);
        assert_eq!(file.text.as_deref(), Some("project"));
        assert!(Path::new(file.path.as_ref().unwrap()).is_absolute());
    }
    for scope in [
        target("bot_chat", "unknown"),
        target("conversation", "unknown"),
        target("other", "card"),
    ] {
        assert!(search_project_files(app.clone(), scope, "".into())
            .await
            .is_err());
    }
}

#[test]
fn file_mentions_filter_paths_and_bound_results() {
    use crate::project_files::{prepare, search};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    for folder in ["src", "lib", ".git", "node_modules", "src/target", "dist"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
        std::fs::write(root.join(folder).join("Main.ts"), folder).unwrap();
    }
    std::fs::write(root.join(".env"), "hidden").unwrap();
    std::fs::write(root.join("main.ts.backup"), "top").unwrap();
    std::fs::write(dir.path().join("outside.md"), "outside").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path(), root.join("escape")).unwrap();
        std::os::unix::fs::symlink(root.join("src/Main.ts"), root.join("link.ts")).unwrap();
        assert!(prepare(&root, "escape/outside.md").is_err());
        assert!(prepare(&root, "link.ts").is_err());
    }
    assert_eq!(
        search(&root, "").unwrap(),
        ["main.ts.backup", "lib/Main.ts", "src/Main.ts"]
    );
    assert_eq!(
        search(&root, "MAIN.TS").unwrap(),
        ["lib/Main.ts", "src/Main.ts", "main.ts.backup"]
    );
    for path in [
        "../outside.md",
        "/main.ts",
        "C:\\main.ts",
        "src/../src/Main.ts",
        "src",
        ".env",
        ".git/Main.ts",
        "src/target/Main.ts",
    ] {
        assert!(prepare(&root, path).is_err(), "{path}");
    }
    for i in 0..40 {
        std::fs::write(root.join(format!("item-{i}")), "").unwrap();
    }
    assert_eq!(search(&root, "item").unwrap().len(), 30);
}

#[tokio::test]
async fn images_reject_oversize_missing_or_invalid_input_before_saving() {
    use crate::commands::{prepare_attachments, prepare_project_attachment, send_bot_message_impl};
    let h = TestHarness::new();
    let app = &h.app;
    let state = app.state();
    let big = state.workspace_dir.join("big.PNG");
    std::fs::File::create(&big)
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    assert!(
        prepare_project_attachment(app.clone(), None, "big.PNG".into())
            .await
            .unwrap_err()
            .contains("8 MiB")
    );
    assert!(
        prepare_attachments(app.clone(), vec![big.to_string_lossy().into_owned()])
            .await
            .unwrap_err()
            .contains("8 MiB")
    );
    assert!(prepare_attachments(
        app.clone(),
        vec![h.base.join("missing.jpg").to_string_lossy().into_owned()]
    )
    .await
    .is_err());
    for url in [
        "data:image/png;base64,!",
        "data:text/html;base64,dGVzdA==",
        "",
    ] {
        let image = Attachment {
            kind: "image".into(),
            mime: "image/png".into(),
            data_url: Some(url.into()),
            ..Default::default()
        };
        assert!(send_bot_message_impl(
            app,
            &state,
            "bot_forge".into(),
            "".into(),
            vec![image],
            None,
            None
        )
        .is_err());
    }
    assert!(state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .bot_chats["bot_forge"]
        .messages
        .is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn chat_sends_project_files_and_pasted_images_with_local_history() {
    use crate::commands::prepare_project_attachment;
    use base64::{engine::general_purpose::STANDARD, Engine};
    let h = TestHarness::new();
    let app = &h.app;
    let target = Some(AcpTarget {
        kind: "bot_chat".into(),
        id: "bot_forge".into(),
    });
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let image_path = h.project_dir.join("src/pixel.png");
    let note_path = h.project_dir.join("src/note.md");
    std::fs::write(&image_path, STANDARD.decode(png).unwrap()).unwrap();
    std::fs::write(&note_path, "selected content").unwrap();
    let image = prepare_project_attachment(app.clone(), target.clone(), "src/pixel.png".into())
        .await
        .unwrap();
    let note = prepare_project_attachment(app.clone(), target, "src/note.md".into())
        .await
        .unwrap();
    // Replacement after selection must not change what is sent.
    std::fs::write(&image_path, "other image").unwrap();
    std::fs::write(&note_path, "other text").unwrap();
    let pasted = Attachment {
        path: None,
        name: "clipboard.png".into(),
        ..image.clone()
    };
    let image_block = json!({"type":"image", "mimeType":"image/png", "data":png});
    for (id, text, files) in [
        ("first", "", vec![image]),
        ("second", "核对这两个附件", vec![note, pasted]),
    ] {
        crate::acp::validate_attachments(&files).unwrap();
        let mut message = user_message(id, text);
        message.attachments = Some(files.clone());
        app.state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .bot_chats
            .get_mut("bot_forge")
            .unwrap()
            .messages
            .push(message);
        let mut req = h.bot_chat_request("bot_forge", text);
        req.attachments = files;
        req.message_id = format!("assistant_{id}");
        let blocks = req.prompt_blocks(id == "second");
        assert_eq!(blocks[if id == "first" { 1 } else { 2 }], image_block);
        apply_fixture_env(&mut req, &h, &[("NOOKMOOR_DEMO_LOAD", "1")]);
        h.run_turn(req).await;
    }
    let log = read_request_log(&h);
    let prompts: Vec<_> = log
        .iter()
        .filter(|entry| entry["method"] == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[0]["blockTypes"], json!(["text", "image", "text"]));
    assert_eq!(prompts[0]["framed"], true);
    assert_eq!(prompts[0]["text"], "请查看附件。");
    assert_ne!(prompts[1]["sessionId"], prompts[0]["sessionId"]);
    assert_eq!(prompts[1]["framed"], true);
    assert_eq!(
        prompts[1]["blockTypes"],
        json!(["text", "text", "text", "image", "text"])
    );
    let second_blocks = prompts[1]["textBlocks"].as_array().unwrap();
    assert!(second_blocks[1]
        .as_str()
        .is_some_and(|text| text.starts_with("[本地历史记录")));
    assert_eq!(second_blocks[2], "附件：src/note.md\n\nselected content");
    assert_eq!(second_blocks.last(), Some(&json!("核对这两个附件")));
    h.shutdown().await;

    let session_id = prompts[1]["sessionId"].as_str().unwrap().to_string();
    let restarted = h.restart();
    restarted
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .bot_chats
        .get_mut("bot_forge")
        .unwrap()
        .messages
        .push(user_message("third", "请继续"));
    let mut req = restarted.bot_chat_request("bot_forge", "请继续");
    apply_fixture_env(&mut req, &restarted, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    restarted.run_turn(req).await;
    let after = read_request_log(&restarted);
    let last = after
        .iter()
        .rev()
        .find(|entry| entry["method"] == "session/prompt")
        .unwrap();
    assert_ne!(last["sessionId"], session_id);
    assert_eq!(last["framed"], true);
    assert_eq!(last["text"], "请继续");
    assert!(last["textBlocks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|block| block
            .as_str()
            .is_some_and(|text| text.starts_with("[本地历史记录"))));
    restarted.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn restored_task_reuses_original_session_after_restart_without_replay_pollution() {
    let harness = TestHarness::new();
    let prompt1 = "第一轮：整理资料要点";
    let prompt2 = "第二轮：补充结论细节";
    harness.push_task("task_restore", prompt1);
    let mut req1 = harness.task_request("task_restore", prompt1);
    apply_fixture_env(
        &mut req1,
        &harness,
        &[
            ("NOOKMOOR_DEMO_LOAD", "1"),
            ("NOOKMOOR_DEMO_REPLAY_NOISE", "1"),
        ],
    );
    harness.run_turn(req1).await;
    let (original_id, log_after_first) = {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_restore").unwrap();
        assert_eq!(task.status, "review");
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("binding persisted");
        assert_eq!(binding.session_id, task.session_id.clone().unwrap());
        assert_eq!(binding.profile_id, TEST_AGENT_PROFILE_ID);
        assert!(!binding.legacy);
        assert_eq!(
            binding.synced_user_ids,
            vec!["task_restore_user".to_string()]
        );
        (binding.session_id.clone(), read_request_log(&harness).len())
    };
    let log_entries = read_request_log(&harness);
    let first_new = log_entries
        .iter()
        .find(|e| e["method"] == "session/new")
        .expect("session/new logged");
    assert_eq!(first_new["sessionId"], Value::Null);
    let first_prompt = log_entries
        .iter()
        .find(|e| e["method"] == "session/prompt")
        .expect("first prompt");
    assert_eq!(first_prompt["sessionId"], original_id);
    assert_eq!(first_prompt["framed"], true);
    assert_eq!(first_prompt["text"], prompt1);

    harness.shutdown().await;
    let restarted = harness.restart();
    {
        let state = restarted.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_restore")
            .unwrap();
        task.status = "queued".into();
        task.messages
            .push(user_message("task_restore_user2", prompt2));
    }
    let mut req2 = restarted.task_request("task_restore", prompt2);
    req2.user_message_id = Some("task_restore_user2".into());
    apply_fixture_env(
        &mut req2,
        &restarted,
        &[
            ("NOOKMOOR_DEMO_LOAD", "1"),
            ("NOOKMOOR_DEMO_REPLAY_NOISE", "1"),
        ],
    );
    restarted.run_turn(req2).await;

    let (task, ready, events) = {
        let data = restarted
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_restore")
            .unwrap()
            .clone();
        let events = restarted
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let ready = events
            .iter()
            .find(|e| e["type"] == "session_ready")
            .cloned()
            .expect("session_ready");
        (task, ready, events)
    };
    assert_eq!(task.status, "review");
    assert_eq!(
        task.session_id.as_deref(),
        Some(original_id.as_str()),
        "session id must not be replaced"
    );
    let binding = task
        .meta
        .as_ref()
        .and_then(|m| m.binding.as_ref())
        .expect("binding kept");
    assert_eq!(binding.session_id, original_id);
    assert!(!binding.legacy);
    assert_eq!(
        binding.synced_user_ids,
        vec![
            "task_restore_user".to_string(),
            "task_restore_user2".to_string()
        ]
    );
    assert_eq!(ready["sessionId"], original_id);
    assert!(
        task.result.contains(prompt2),
        "restored turn result should answer the new prompt: {}",
        task.result
    );
    assert!(
        !task.result.contains(prompt1),
        "restored replay must not leak prior history into the result: {}",
        task.result
    );
    assert!(!task.result.contains("重放中的历史回复不应出现"));
    assert!(task.steps.iter().all(|s| s.title != "重放中的历史工具"));
    assert!(
        task.permission_history.is_empty(),
        "replay permission noise must not be recorded"
    );
    assert_eq!(task.messages.len(), 4, "user/assistant pairs stay intact");

    assert!(!events.iter().any(|e| e["type"] == "permission_request"));
    for event in &events {
        if event["type"] == "message_delta" {
            assert!(
                !event["text"].as_str().unwrap_or("").contains("重放"),
                "replay chunk leaked: {event}"
            );
        }
        if event["type"] == "tool_call" {
            assert_ne!(event["toolCall"]["title"], "重放中的历史工具");
        }
    }

    let log_entries = read_request_log(&restarted);
    let after_restart = &log_entries[log_after_first..];
    assert!(
        !after_restart.iter().any(|e| e["method"] == "session/new"),
        "restored turn must not create a replacement session: {after_restart:?}"
    );
    let load = after_restart
        .iter()
        .find(|e| e["method"] == "session/load")
        .expect("session/load logged");
    assert_eq!(load["sessionId"], original_id);
    let prompts: Vec<&Value> = after_restart
        .iter()
        .filter(|e| e["method"] == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0]["sessionId"], original_id);
    assert_eq!(prompts[0]["text"], prompt2);
    assert_eq!(
        prompts[0]["framed"], false,
        "restored session must not repeat the Bot frame"
    );

    let stored: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture_state_file(&restarted)).unwrap())
            .unwrap();
    assert_eq!(
        stored["sessions"][&original_id]["transcript"],
        json!([prompt1, prompt2])
    );

    restarted.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bot_chat_uses_local_history_while_conversation_restores_after_restart() {
    let harness = TestHarness::new();
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        data.bot_chats
            .get_mut("bot_forge")
            .unwrap()
            .messages
            .push(user_message("bot_user1", "你好"));
        data.conversations.push(Conversation {
            id: "conv_restore".into(),
            title: "新对话".into(),
            model_id: TEST_AGENT_PROFILE_ID.into(),
            cwd: None,
            messages: vec![user_message("conv_user1", "帮我看看项目的结构")],
            meta: None,
            created_at: store::now_iso(),
            updated_at: store::now_iso(),
        });
    }
    let mut bot_req1 = harness.bot_chat_request("bot_forge", "你好");
    apply_fixture_env(&mut bot_req1, &harness, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    harness.run_turn(bot_req1).await;
    let mut conv_req1 = conv_request(
        &harness,
        "conv_restore",
        "帮我看看项目的结构",
        Some("conv_user1".into()),
    );
    apply_fixture_env(&mut conv_req1, &harness, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    harness.run_turn(conv_req1).await;
    let (bot_session, conv_session, log_len) = {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let thread = data.bot_chats.get("bot_forge").unwrap();
        assert_eq!(
            thread.messages.last().unwrap().status.as_deref(),
            Some("done")
        );
        assert!(thread
            .meta
            .as_ref()
            .is_none_or(|meta| meta.binding.is_none()));
        let bot_session = read_request_log(&harness)
            .iter()
            .find(|entry| entry["method"] == "session/prompt" && entry["text"] == "你好")
            .and_then(|entry| entry["sessionId"].as_str())
            .unwrap()
            .to_string();
        let conv = data
            .conversations
            .iter()
            .find(|c| c.id == "conv_restore")
            .unwrap();
        assert_eq!(
            conv.messages.last().unwrap().status.as_deref(),
            Some("done")
        );
        let conv_binding = conv
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("conv binding");
        assert_eq!(conv_binding.synced_user_ids, vec!["conv_user1".to_string()]);
        (
            bot_session,
            conv_binding.session_id.clone(),
            read_request_log(&harness).len(),
        )
    };

    harness.shutdown().await;
    let restarted = harness.restart();
    {
        let state = restarted.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        data.bot_chats
            .get_mut("bot_forge")
            .unwrap()
            .messages
            .push(user_message("bot_user2", "这个项目的结构是什么？"));
        data.conversations
            .iter_mut()
            .find(|c| c.id == "conv_restore")
            .unwrap()
            .messages
            .push(user_message("conv_user2", "继续补充技术选型建议"));
    }
    let mut bot_req2 = restarted.bot_chat_request("bot_forge", "这个项目的结构是什么？");
    bot_req2.user_message_id = Some("bot_user2".into());
    apply_fixture_env(&mut bot_req2, &restarted, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    restarted.run_turn(bot_req2).await;
    let mut conv_req2 = conv_request(
        &restarted,
        "conv_restore",
        "继续补充技术选型建议",
        Some("conv_user2".into()),
    );
    apply_fixture_env(&mut conv_req2, &restarted, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    restarted.run_turn(conv_req2).await;

    {
        let data = restarted
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let thread = data.bot_chats.get("bot_forge").unwrap();
        let assistant = thread.messages.last().unwrap();
        assert_eq!(assistant.status.as_deref(), Some("done"));
        assert!(assistant.local_continue);
        assert!(assistant.reasoning.is_none());
        assert!(assistant.steps.is_none());
        assert!(thread
            .meta
            .as_ref()
            .is_none_or(|meta| meta.binding.is_none()));
        let conv = data
            .conversations
            .iter()
            .find(|c| c.id == "conv_restore")
            .unwrap();
        let assistant = conv.messages.last().unwrap();
        assert_eq!(assistant.status.as_deref(), Some("done"));
        let conv_binding = conv.meta.as_ref().and_then(|m| m.binding.as_ref()).unwrap();
        assert_eq!(conv_binding.session_id, conv_session);
        assert_eq!(
            conv_binding.synced_user_ids,
            vec!["conv_user1".to_string(), "conv_user2".to_string()]
        );
    }
    let log_entries = read_request_log(&restarted);
    let after = &log_entries[log_len..];
    assert_eq!(
        after
            .iter()
            .filter(|entry| entry["method"] == "session/new")
            .count(),
        1
    );
    let loaded: Vec<&str> = after
        .iter()
        .filter(|e| e["method"] == "session/load")
        .filter_map(|e| e["sessionId"].as_str())
        .collect();
    assert_eq!(loaded, vec![conv_session.as_str()]);
    let prompts: Vec<&Value> = after
        .iter()
        .filter(|e| e["method"] == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 2);
    let bot_prompt = prompts
        .iter()
        .find(|prompt| prompt["text"] == "这个项目的结构是什么？")
        .unwrap();
    assert_ne!(bot_prompt["sessionId"], bot_session);
    assert_eq!(bot_prompt["framed"], true);
    assert!(bot_prompt["textBlocks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|block| block
            .as_str()
            .is_some_and(|text| text.starts_with("[本地历史记录"))));
    let conv_prompt = prompts
        .iter()
        .find(|prompt| prompt["text"] == "继续补充技术选型建议")
        .unwrap();
    assert_eq!(conv_prompt["sessionId"], conv_session);
    assert_eq!(conv_prompt["framed"], false);

    restarted.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn restore_load_error_and_wrong_response_id_fallback_to_local_history() {
    let harness = TestHarness::new();
    for (task_id, prompt) in [
        ("task_load_error", "第一轮：整理资料要点"),
        ("task_wrong_id", "第一轮：补充资料要点"),
        ("task_bad_result", "第一轮：整理资料结论"),
    ] {
        harness.push_task(task_id, prompt);
        let mut req = harness.task_request(task_id, prompt);
        apply_fixture_env(&mut req, &harness, &[("NOOKMOOR_DEMO_LOAD", "1")]);
        harness.run_turn(req).await;
    }
    let (sessions, log_len) = {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let mut out = HashMap::new();
        for id in ["task_load_error", "task_wrong_id", "task_bad_result"] {
            let task = data.tasks.iter().find(|t| t.id == id).unwrap();
            assert_eq!(task.status, "review");
            out.insert(
                id.to_string(),
                task.meta
                    .as_ref()
                    .unwrap()
                    .binding
                    .as_ref()
                    .unwrap()
                    .session_id
                    .clone(),
            );
        }
        (out, read_request_log(&harness).len())
    };

    harness.shutdown().await;
    let restarted = harness.restart();
    {
        let state = restarted.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        for (task_id, user_id, prompt) in [
            (
                "task_load_error",
                "task_load_error_user2",
                "第二轮：补充结论细节",
            ),
            (
                "task_wrong_id",
                "task_wrong_id_user2",
                "第二轮：继续补充细节",
            ),
            (
                "task_bad_result",
                "task_bad_result_user2",
                "第二轮：整理补充结论",
            ),
        ] {
            let task = data.tasks.iter_mut().find(|t| t.id == task_id).unwrap();
            task.status = "queued".into();
            task.messages.push(user_message(user_id, prompt));
        }
    }
    let mut req_err = restarted.task_request("task_load_error", "第二轮：补充结论细节");
    req_err.user_message_id = Some("task_load_error_user2".into());
    apply_fixture_env(
        &mut req_err,
        &restarted,
        &[
            ("NOOKMOOR_DEMO_LOAD", "1"),
            ("NOOKMOOR_DEMO_LOAD_ERROR", "1"),
            (
                "NOOKMOOR_DEMO_LOAD_STDERR_SECRET",
                "SECRET_STDERR_DO_NOT_LEAK",
            ),
        ],
    );
    restarted.run_turn(req_err).await;
    let mut req_wrong = restarted.task_request("task_wrong_id", "第二轮：继续补充细节");
    req_wrong.user_message_id = Some("task_wrong_id_user2".into());
    apply_fixture_env(
        &mut req_wrong,
        &restarted,
        &[
            ("NOOKMOOR_DEMO_LOAD", "1"),
            ("NOOKMOOR_DEMO_LOAD_WRONG_ID", "1"),
        ],
    );
    restarted.run_turn(req_wrong).await;
    let mut req_bad = restarted.task_request("task_bad_result", "第二轮：整理补充结论");
    req_bad.user_message_id = Some("task_bad_result_user2".into());
    apply_fixture_env(
        &mut req_bad,
        &restarted,
        &[
            ("NOOKMOOR_DEMO_LOAD", "1"),
            ("NOOKMOOR_DEMO_LOAD_BAD_RESULT", "1"),
        ],
    );
    restarted.run_turn(req_bad).await;

    let new_sessions = {
        let data = restarted
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let mut out = HashMap::new();
        for (task_id, expected_fragment, second_prompt) in [
            (
                "task_load_error",
                "session/load 失败",
                "第二轮：补充结论细节",
            ),
            (
                "task_wrong_id",
                "会话 ID 与绑定不一致",
                "第二轮：继续补充细节",
            ),
            (
                "task_bad_result",
                "返回结果格式无效",
                "第二轮：整理补充结论",
            ),
        ] {
            let task = data.tasks.iter().find(|t| t.id == task_id).unwrap();
            assert_eq!(
                task.status, "review",
                "{task_id} should seamlessly continue: {:?}",
                task.error
            );
            assert!(task.error.is_none());
            assert_eq!(task.messages.iter().filter(|m| m.role == "user").count(), 2);
            assert_eq!(
                task.messages.last().unwrap().status.as_deref(),
                Some("done")
            );
            assert!(task.messages.last().unwrap().local_continue);
            let binding = task
                .meta
                .as_ref()
                .and_then(|m| m.binding.as_ref())
                .expect("new binding persisted after success");
            assert_ne!(binding.session_id, sessions[task_id]);
            assert!(binding.history_injected);
            assert!(!binding.legacy);
            assert_eq!(binding.synced_user_ids, vec![format!("{task_id}_user2")]);
            assert_eq!(
                task.session_id.as_deref(),
                Some(binding.session_id.as_str())
            );
            assert!(!task.result.contains("SECRET_STDERR_DO_NOT_LEAK"));
            let _ = (expected_fragment, second_prompt);
            out.insert(task_id.to_string(), binding.session_id.clone());
        }
        out
    };
    let log_entries = read_request_log(&restarted);
    let after = &log_entries[log_len..];
    for task_id in ["task_load_error", "task_wrong_id", "task_bad_result"] {
        let old_id = &sessions[task_id];
        assert!(after
            .iter()
            .any(|e| e["method"] == "session/load" && e["sessionId"] == old_id.as_str()));
        let new_id = &new_sessions[task_id];
        let prompt = after
            .iter()
            .find(|e| e["method"] == "session/prompt" && e["sessionId"] == new_id.as_str())
            .unwrap_or_else(|| panic!("missing fresh prompt for {task_id}: {after:?}"));
        assert_eq!(prompt["framed"], true);
        assert_eq!(
            prompt["text"],
            format!(
                "第二轮：{}",
                match task_id {
                    "task_load_error" => "补充结论细节",
                    "task_wrong_id" => "继续补充细节",
                    _ => "整理补充结论",
                }
            )
        );
        let blocks: Vec<&str> = prompt["textBlocks"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(blocks[0].starts_with("[Nookmoor Bot 执行上下文]"));
        assert!(blocks.iter().any(|b| b.starts_with("[本地历史记录")));
        assert_eq!(blocks.last().copied(), prompt["text"].as_str());
        assert_eq!(
            blocks
                .iter()
                .filter(|b| **b == prompt["text"].as_str().unwrap())
                .count(),
            1
        );
    }
    assert_eq!(
        after
            .iter()
            .filter(|e| e["method"] == "session/new")
            .count(),
        3
    );
    assert_eq!(
        after
            .iter()
            .filter(|e| e["method"] == "session/prompt")
            .count(),
        3
    );

    restarted.shutdown().await;
}

#[allow(clippy::await_holding_lock)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn legacy_split_card_falls_back_while_verified_legacy_history_restores() {
    let harness = TestHarness::new();
    let shared_prompt = "第四轮追问";
    harness.push_task("task_source", shared_prompt);
    let mut source_req = harness.task_request("task_source", shared_prompt);
    apply_fixture_env(&mut source_req, &harness, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    harness.run_turn(source_req).await;
    let source_session = harness
        .app
        .state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .tasks
        .iter()
        .find(|t| t.id == "task_source")
        .unwrap()
        .session_id
        .clone()
        .expect("source session id");
    harness.shutdown().await;

    let restarted = harness.restart();
    let split_messages = vec![
        user_message("split_u1", "历史第一轮问题"),
        done_assistant("split_a1", "历史第一轮回答"),
        user_message("split_u2", "历史第二轮问题"),
        done_assistant("split_a2", "历史第二轮回答"),
        user_message("split_u3", "历史第三轮问题"),
        done_assistant("split_a3", "历史第三轮回答"),
        user_message("split_u4", shared_prompt),
    ];
    let legacy_meta = Some(SessionMeta {
        profile_id: Some(TEST_AGENT_PROFILE_ID.into()),
        ..Default::default()
    });
    push_task_history(
        &restarted,
        "task_split",
        split_messages,
        Some(source_session.clone()),
        legacy_meta.clone(),
    );
    let log_before_split = read_request_log(&restarted).len();
    let mut split_req = restarted.task_request("task_split", shared_prompt);
    split_req.user_message_id = Some("split_u4".into());
    apply_fixture_env(&mut split_req, &restarted, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    restarted.run_turn(split_req).await;
    let split_new_session = {
        let data = restarted
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_split").unwrap();
        assert_eq!(
            task.status, "review",
            "split legacy restore should fall back fresh: {:?}",
            task.error
        );
        assert_eq!(task.messages.len(), 8);
        assert_eq!(task.messages[0].content, "历史第一轮问题");
        assert_eq!(task.messages[6].content, shared_prompt);
        assert_eq!(task.messages[7].status.as_deref(), Some("done"));
        assert!(task.messages[7].local_continue);
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("fresh binding after fallback");
        assert_ne!(binding.session_id, source_session);
        assert!(binding.history_injected);
        assert!(!binding.legacy);
        assert_eq!(binding.synced_user_ids, vec!["split_u4".to_string()]);
        assert_eq!(
            task.session_id.as_deref(),
            Some(binding.session_id.as_str())
        );
        binding.session_id.clone()
    };
    {
        let log_entries = read_request_log(&restarted);
        let after = &log_entries[log_before_split..];
        assert!(after
            .iter()
            .any(|e| e["method"] == "session/load" && e["sessionId"] == source_session.as_str()));
        assert_eq!(
            after
                .iter()
                .filter(|e| e["method"] == "session/new")
                .count(),
            1
        );
        let prompt = after
            .iter()
            .find(|e| e["method"] == "session/prompt")
            .expect("fallback prompt");
        assert_eq!(prompt["sessionId"], split_new_session);
        assert_eq!(prompt["framed"], true);
        let blocks: Vec<&str> = prompt["textBlocks"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        let history = blocks
            .iter()
            .find(|b| b.starts_with("[本地历史记录"))
            .expect("history block");
        for text in [
            "历史第一轮问题",
            "历史第一轮回答",
            "历史第二轮问题",
            "历史第三轮回答",
        ] {
            assert!(history.contains(text), "missing {text} in {history}");
        }
        assert!(!history.contains(shared_prompt));
        assert_eq!(blocks.last().copied(), Some(shared_prompt));
    }

    // A legacy task whose recorded old user message is present in the loaded thread verifies
    // successfully, persists a trusted binding, and sends only the current turn (no frame).
    let restarted_legacy = harness.restart();
    let log_before_legacy = read_request_log(&restarted_legacy).len();
    {
        let state = restarted_legacy.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let current_prompt = "第五轮追问";
        data.tasks.clear();
        data.conversations.clear();
        let now = store::now_iso();
        data.tasks.push(Task {
            id: "task_legacy_ok".into(),
            tags: vec![],
            bot_id: "bot_forge".into(),
            title: "旧任务".into(),
            prompt: shared_prompt.into(),
            messages: vec![
                user_message("legacy_u1", shared_prompt),
                done_assistant("legacy_a1", "旧回答"),
                user_message("legacy_u2", current_prompt),
            ],
            model_id: TEST_AGENT_PROFILE_ID.into(),
            status: "queued".into(),
            created_at: now.clone(),
            updated_at: now.clone(),
            started_at: None,
            finished_at: None,
            result: String::new(),
            error: None,
            stop_reason: None,
            duration_ms: None,
            usage: None,
            steps: vec![],
            plan: vec![],
            subagents: vec![],
            pending_permission: None,
            permission_history: vec![],
            attachments: vec![],
            meta: Some(SessionMeta {
                profile_id: Some(TEST_AGENT_PROFILE_ID.into()),
                ..Default::default()
            }),
            session_id: Some(source_session.clone()),
            agent_name: None,
            undelivered_user_message_id: None,
        });
        drop(data);
        let mut req = restarted_legacy.task_request("task_legacy_ok", "第五轮追问");
        req.user_message_id = Some("legacy_u2".into());
        apply_fixture_env(&mut req, &restarted_legacy, &[("NOOKMOOR_DEMO_LOAD", "1")]);
        restarted_legacy.run_turn(req).await;
    }
    {
        let data = restarted_legacy
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_legacy_ok")
            .unwrap();
        assert_eq!(
            task.status, "review",
            "legacy verified restore should succeed: {:?}",
            task.error
        );
        assert_eq!(task.session_id.as_deref(), Some(source_session.as_str()));
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("upgraded binding");
        assert!(!binding.legacy);
        assert!(binding.legacy_verify_ids.is_none());
        assert!(binding.frame_delivered);
        assert_eq!(binding.session_id, source_session);
        assert_eq!(
            binding.synced_user_ids,
            vec!["legacy_u1".to_string(), "legacy_u2".to_string()]
        );
    }
    let log_entries = read_request_log(&restarted_legacy);
    let after_legacy = &log_entries[log_before_legacy..];
    assert!(!after_legacy.iter().any(|e| e["method"] == "session/new"));
    assert!(after_legacy
        .iter()
        .any(|e| e["method"] == "session/load" && e["sessionId"] == source_session.as_str()));
    let restored_prompts: Vec<&Value> = after_legacy
        .iter()
        .filter(|e| e["method"] == "session/prompt")
        .collect();
    assert_eq!(restored_prompts.len(), 1);
    assert_eq!(restored_prompts[0]["text"], "第五轮追问");
    assert_eq!(restored_prompts[0]["framed"], false);
    restarted_legacy.shutdown().await;

    // Old chat data with history but no session identity seamlessly starts a fresh session
    // with bounded local history as background.
    {
        let state = restarted.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let now = store::now_iso();
        data.conversations.push(Conversation {
            id: "conv_orphan".into(),
            title: "旧对话".into(),
            model_id: TEST_AGENT_PROFILE_ID.into(),
            cwd: None,
            messages: vec![
                user_message("orphan_u1", "旧问题"),
                done_assistant("orphan_a1", "旧回答"),
                user_message("orphan_u2", "新的追问"),
            ],
            meta: None,
            created_at: now.clone(),
            updated_at: now,
        });
    }
    let log_before_orphan = read_request_log(&restarted).len();
    let mut orphan_req = conv_request(
        &restarted,
        "conv_orphan",
        "新的追问",
        Some("orphan_u2".into()),
    );
    apply_fixture_env(&mut orphan_req, &restarted, &[]);
    restarted.run_turn(orphan_req).await;
    {
        let data = restarted
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let conv = data
            .conversations
            .iter()
            .find(|c| c.id == "conv_orphan")
            .unwrap();
        assert_eq!(conv.messages.len(), 4);
        assert_eq!(conv.messages[0].content, "旧问题");
        let reply = conv.messages.last().unwrap();
        assert_eq!(reply.role, "assistant");
        assert_eq!(reply.status.as_deref(), Some("done"));
        assert!(reply.local_continue);
        let meta = conv.meta.as_ref().expect("new binding metadata");
        let binding = meta.binding.as_ref().expect("fresh session binding");
        assert!(binding.history_injected);
        assert!(!binding.legacy);
        assert_eq!(binding.synced_user_ids, vec!["orphan_u2".to_string()]);
    }
    let orphan_log = read_request_log(&restarted);
    let after_orphan = &orphan_log[log_before_orphan..];
    assert_eq!(
        after_orphan
            .iter()
            .filter(|e| e["method"] == "session/new")
            .count(),
        1
    );
    let orphan_prompt = after_orphan
        .iter()
        .find(|e| e["method"] == "session/prompt")
        .expect("fresh prompt");
    assert_eq!(orphan_prompt["framed"], false);
    let blocks: Vec<&str> = orphan_prompt["textBlocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    let history = blocks
        .iter()
        .find(|b| b.starts_with("[本地历史记录"))
        .expect("history block");
    assert!(history.contains("旧问题") && history.contains("旧回答"));
    assert_eq!(blocks.last().copied(), Some("新的追问"));
    assert!(!history.contains("新的追问"));
    restarted.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn resume_only_agent_restores_trusted_binding_and_rejects_unverified_legacy() {
    let harness = TestHarness::new();
    let prompt1 = "第一轮：整理资料要点";
    harness.push_task("task_resume", prompt1);
    let mut req1 = harness.task_request("task_resume", prompt1);
    apply_fixture_env(&mut req1, &harness, &[("NOOKMOOR_DEMO_RESUME", "1")]);
    harness.run_turn(req1).await;
    let (original_id, log_len) = {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_resume").unwrap();
        assert_eq!(task.status, "review");
        (
            task.meta
                .as_ref()
                .unwrap()
                .binding
                .as_ref()
                .unwrap()
                .session_id
                .clone(),
            read_request_log(&harness).len(),
        )
    };
    harness.shutdown().await;
    let restarted = harness.restart();
    {
        let state = restarted.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_resume")
            .unwrap();
        task.status = "queued".into();
        task.messages
            .push(user_message("task_resume_user2", "第二轮：补充结论细节"));
    }
    let mut req2 = restarted.task_request("task_resume", "第二轮：补充结论细节");
    req2.user_message_id = Some("task_resume_user2".into());
    apply_fixture_env(
        &mut req2,
        &restarted,
        &[
            ("NOOKMOOR_DEMO_RESUME", "1"),
            ("NOOKMOOR_DEMO_REPLAY_NOISE", "1"),
        ],
    );
    restarted.run_turn(req2).await;
    {
        let data = restarted
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_resume").unwrap();
        assert_eq!(
            task.status, "review",
            "resume restore should succeed: {:?}",
            task.error
        );
        let binding = task.meta.as_ref().unwrap().binding.as_ref().unwrap();
        assert_eq!(binding.session_id, original_id);
        assert_eq!(binding.synced_user_ids.len(), 2);
        assert!(!task.result.contains("resume 重放历史"));
        assert!(task
            .steps
            .iter()
            .all(|step| step.title != "resume 重放历史工具"));
        assert!(task.permission_history.is_empty());
    }
    let events = restarted
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    assert!(
        !events.iter().any(|e| e["type"] == "permission_request"),
        "resume replay must not surface permissions"
    );
    let log_entries = read_request_log(&restarted);
    let after = &log_entries[log_len..];
    assert!(!after.iter().any(|e| e["method"] == "session/new"));
    assert!(after
        .iter()
        .any(|e| e["method"] == "session/resume" && e["sessionId"] == original_id.as_str()));
    let prompts: Vec<&Value> = after
        .iter()
        .filter(|e| e["method"] == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0]["framed"], false);

    // Untrusted legacy binding with history cannot be verified from resume alone; it falls back
    // seamlessly to a fresh session with bounded local history.
    let resume_calls_before = log_entries
        .iter()
        .filter(|e| e["method"] == "session/resume")
        .count();
    let new_calls_before = log_entries
        .iter()
        .filter(|e| e["method"] == "session/new")
        .count();
    {
        let state = restarted.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        data.tasks.push(Task {
            id: "task_legacy_resume".into(),
            tags: vec![],
            bot_id: "bot_forge".into(),
            title: "旧任务".into(),
            prompt: "历史旧问题".into(),
            messages: vec![
                user_message("legacy_resume_u1", "历史旧问题"),
                done_assistant("legacy_resume_a1", "历史旧回答"),
                user_message("legacy_resume_u2", "新追问"),
            ],
            model_id: TEST_AGENT_PROFILE_ID.into(),
            status: "queued".into(),
            created_at: store::now_iso(),
            updated_at: store::now_iso(),
            started_at: None,
            finished_at: None,
            result: String::new(),
            error: None,
            stop_reason: None,
            duration_ms: None,
            usage: None,
            steps: vec![],
            plan: vec![],
            subagents: vec![],
            pending_permission: None,
            permission_history: vec![],
            attachments: vec![],
            meta: Some(SessionMeta {
                profile_id: Some(TEST_AGENT_PROFILE_ID.into()),
                ..Default::default()
            }),
            session_id: Some(original_id.clone()),
            agent_name: None,
            undelivered_user_message_id: None,
        });
    }
    let mut legacy_req = restarted.task_request("task_legacy_resume", "新追问");
    legacy_req.user_message_id = Some("legacy_resume_u2".into());
    apply_fixture_env(
        &mut legacy_req,
        &restarted,
        &[("NOOKMOOR_DEMO_RESUME", "1")],
    );
    restarted.run_turn(legacy_req).await;
    let legacy_new_session = {
        let data = restarted
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_legacy_resume")
            .unwrap();
        assert_eq!(
            task.status, "review",
            "legacy resume-only should fall back fresh: {:?}",
            task.error
        );
        assert_eq!(task.messages.len(), 4);
        assert!(task.messages.last().unwrap().local_continue);
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("fresh binding after fallback");
        assert_ne!(binding.session_id, original_id);
        assert!(!binding.legacy);
        assert!(binding.history_injected);
        assert_eq!(
            binding.synced_user_ids,
            vec!["legacy_resume_u2".to_string()]
        );
        assert_eq!(
            task.session_id.as_deref(),
            Some(binding.session_id.as_str())
        );
        binding.session_id.clone()
    };
    let log_entries = read_request_log(&restarted);
    assert_eq!(
        log_entries
            .iter()
            .filter(|e| e["method"] == "session/resume")
            .count(),
        resume_calls_before
    );
    assert_eq!(
        log_entries
            .iter()
            .filter(|e| e["method"] == "session/new")
            .count(),
        new_calls_before + 1
    );
    let fallback_prompt = log_entries
        .iter()
        .rev()
        .find(|e| e["method"] == "session/prompt")
        .expect("legacy fallback prompt");
    assert_eq!(fallback_prompt["sessionId"], legacy_new_session);
    assert_eq!(fallback_prompt["framed"], true);
    let blocks: Vec<&str> = fallback_prompt["textBlocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(blocks.iter().any(|b| b.starts_with("[本地历史记录")
        && b.contains("历史旧问题")
        && b.contains("历史旧回答")));
    assert_eq!(blocks.last().copied(), Some("新追问"));

    // Resume rejects clearly invalid restore results; the turn still continues from local history
    // in a new session and replaces the binding only after success.
    let resume_target = AcpTarget {
        kind: "task".into(),
        id: "task_resume".into(),
    };
    restarted.manager().drop_session(&resume_target).await;
    {
        let state = restarted.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_resume")
            .unwrap();
        task.status = "queued".into();
        task.messages
            .push(user_message("task_resume_user3", "第三轮补充"));
    }
    let log_before_bad_resume = read_request_log(&restarted).len();
    let mut req3 = restarted.task_request("task_resume", "第三轮补充");
    req3.user_message_id = Some("task_resume_user3".into());
    apply_fixture_env(
        &mut req3,
        &restarted,
        &[
            ("NOOKMOOR_DEMO_RESUME", "1"),
            ("NOOKMOOR_DEMO_RESUME_BAD_RESULT", "1"),
        ],
    );
    restarted.run_turn(req3).await;
    {
        let data = restarted
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_resume").unwrap();
        assert_eq!(
            task.status, "review",
            "invalid resume result should fall back fresh: {:?}",
            task.error
        );
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("new binding");
        assert_ne!(binding.session_id, original_id);
        assert!(binding.history_injected);
        assert_eq!(
            binding.synced_user_ids,
            vec!["task_resume_user3".to_string()]
        );
        assert_eq!(task.messages.iter().filter(|m| m.role == "user").count(), 3);
        assert!(task.messages.last().unwrap().local_continue);
    }
    let log_entries = read_request_log(&restarted);
    let after_bad = &log_entries[log_before_bad_resume..];
    assert_eq!(
        after_bad
            .iter()
            .filter(|e| e["method"] == "session/new")
            .count(),
        1
    );
    assert_eq!(
        after_bad
            .iter()
            .filter(|e| e["method"] == "session/prompt")
            .count(),
        1
    );
    assert!(after_bad
        .iter()
        .any(|e| e["method"] == "session/resume" && e["sessionId"] == original_id.as_str()));
    let bad_prompt = after_bad
        .iter()
        .find(|e| e["method"] == "session/prompt")
        .unwrap();
    let bad_blocks: Vec<&str> = bad_prompt["textBlocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    let history = bad_blocks
        .iter()
        .find(|b| b.starts_with("[本地历史记录"))
        .expect("history block");
    assert!(history.contains("第一轮：整理资料要点") || history.contains("第二轮：补充结论细节"));
    assert_eq!(bad_blocks.last().copied(), Some("第三轮补充"));

    restarted.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn initial_creation_failure_and_missing_id_are_retryable() {
    let harness = TestHarness::new();
    for (task_id, flag, expected_fragment) in [
        (
            "task_start_fail",
            "NOOKMOOR_DEMO_NEW_ERROR",
            "session/new 失败",
        ),
        (
            "task_missing_id",
            "NOOKMOOR_DEMO_NEW_MISSING_ID",
            "没有返回 sessionId",
        ),
    ] {
        let prompt = "初次启动失败测试";
        harness.push_task(task_id, prompt);
        let mut req = harness.task_request(task_id, prompt);
        apply_fixture_env(&mut req, &harness, &[(flag, "1")]);
        harness.run_turn(req).await;
        {
            let data = harness
                .app
                .state()
                .data
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone();
            let task = data.tasks.iter().find(|t| t.id == task_id).unwrap();
            assert_eq!(task.status, "error");
            let error = task.error.as_deref().unwrap_or("");
            assert!(error.contains(expected_fragment), "{error}");
            assert!(task.session_id.is_none());
            assert!(
                task.meta
                    .as_ref()
                    .and_then(|m| m.binding.as_ref())
                    .is_none(),
                "failed first creation stores no binding"
            );
            assert_eq!(task.messages.len(), 2);
            assert_eq!(
                task.messages.last().unwrap().status.as_deref(),
                Some("error")
            );
        }
        // Retrying after an initial startup failure with no ACP context may start a fresh session.
        let mut retry_req = harness.task_request(task_id, prompt);
        retry_req.profile.env.retain(|item| {
            item.key != flag
                && item.key != "NOOKMOOR_DEMO_NEW_MISSING_ID"
                && item.key != "NOOKMOOR_DEMO_NEW_ERROR"
        });
        apply_fixture_env(&mut retry_req, &harness, &[]);
        harness.run_turn(retry_req).await;
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == task_id).unwrap();
        assert_eq!(
            task.status, "review",
            "retry should create a fresh session: {:?}",
            task.error
        );
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("binding persisted on retry");
        assert_eq!(binding.profile_id, TEST_AGENT_PROFILE_ID);
        let expected_cwd = std::fs::canonicalize(&harness.project_dir)
            .unwrap()
            .to_string_lossy()
            .to_string();
        assert_eq!(binding.cwd, expected_cwd);
        assert_eq!(
            task.session_id.as_deref(),
            Some(binding.session_id.as_str())
        );
        assert_eq!(
            task.messages.len(),
            3,
            "failed attempt history stays while retry succeeds"
        );
    }
    let log_entries = read_request_log(&harness);
    let prompts: Vec<&Value> = log_entries
        .iter()
        .filter(|e| e["method"] == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 2);
    assert!(
        prompts.iter().all(|p| p["framed"] == true),
        "fresh retry sessions still carry the Bot frame"
    );
    harness.shutdown().await;
}

#[allow(dead_code)]
fn live_session_alive(h: &TestHarness, target: &AcpTarget) -> bool {
    let key = target.key();
    let manager = h.manager();
    let sessions = manager
        .sessions
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let Some(session) = sessions.get(&key) else {
        return false;
    };
    let live = session
        .live
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    live.map(|value| value.alive.load(std::sync::atomic::Ordering::SeqCst))
        .unwrap_or(false)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switching_agent_model_and_directory_continues_with_local_history() {
    let harness = TestHarness::new();
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let state_file = fixture_state_file(&harness).to_string_lossy().to_string();
        let request_log = fixture_request_log(&harness).to_string_lossy().to_string();
        for profile in data.profiles.iter_mut() {
            set_env(&mut profile.env, "NOOKMOOR_DEMO_STATE_FILE", &state_file);
            set_env(&mut profile.env, "NOOKMOOR_DEMO_REQUEST_LOG", &request_log);
        }
        let mut other = test_agent_profile(&harness.agent_path);
        other.id = "profile_other_agent".into();
        other.name = "Other ACP Agent".into();
        set_env(&mut other.env, "NOOKMOOR_DEMO_STATE_FILE", &state_file);
        set_env(&mut other.env, "NOOKMOOR_DEMO_REQUEST_LOG", &request_log);
        data.profiles.push(other);
    }
    let state = harness.app.state();
    let prompt1 = "第一轮：整理资料要点";
    let prompt2 = "切换代理后继续：补充结论细节";
    harness.push_task("task_switch", prompt1);
    // Seed an old agent-specific config value that must be dropped when switching agents.
    {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_switch")
            .unwrap();
        task.meta = Some(SessionMeta {
            profile_id: Some(TEST_AGENT_PROFILE_ID.into()),
            agent_name: Some("Test ACP Agent".into()),
            config_values: Some(HashMap::from([
                ("model".into(), json!("demo-2.5")),
                ("mode".into(), json!("deep")),
                ("test_idle".into(), json!("idle")),
            ])),
            ..Default::default()
        });
    }
    let mut req1 = harness.task_request("task_switch", prompt1);
    apply_fixture_env(&mut req1, &harness, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    harness.run_turn(req1).await;
    let old_session_id = {
        let data = state
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_switch").unwrap();
        assert_eq!(
            task.status, "review",
            "initial task failed: {:?}",
            task.error
        );
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("initial binding");
        assert_eq!(binding.session_id, task.session_id.clone().unwrap());
        assert_eq!(binding.profile_id, TEST_AGENT_PROFILE_ID);
        binding.session_id.clone()
    };
    let log_before_switch = read_request_log(&harness).len();
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();

    // Direct switch to another agent on the same task card: bounded local history carries over
    // into a fresh native session under the new profile with the selected model/weight.
    let mut overrides = HashMap::new();
    overrides.insert("model".into(), json!("demo-2.5-pro"));
    overrides.insert("thought_level".into(), json!("high"));
    crate::commands::send_task_message_impl(
        &harness.app,
        &state,
        "task_switch".into(),
        prompt2.into(),
        vec![],
        Some("profile_other_agent".into()),
        Some(overrides),
    )
    .expect("agent switch should be accepted");
    assert!(harness
        .wait_for_event(|e| e["type"] == "turn_finished", 15_000)
        .is_some());
    let switched_session = {
        let data = state
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_switch").unwrap();
        assert_eq!(
            task.status, "review",
            "agent switch failed: {:?}",
            task.error
        );
        assert_eq!(task.model_id, "profile_other_agent");
        assert_eq!(task.messages.iter().filter(|m| m.role == "user").count(), 2);
        assert!(task.messages.last().unwrap().local_continue);
        let meta = task.meta.as_ref().expect("task meta");
        assert_eq!(meta.profile_id.as_deref(), Some("profile_other_agent"));
        let binding = meta.binding.as_ref().expect("new binding");
        assert_ne!(binding.session_id, old_session_id);
        assert_eq!(binding.profile_id, "profile_other_agent");
        assert!(binding.history_injected);
        let sent_user_id = task
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .unwrap()
            .id
            .clone();
        assert_eq!(binding.synced_user_ids, vec![sent_user_id]);
        assert_eq!(
            task.session_id.as_deref(),
            Some(binding.session_id.as_str())
        );
        let values = meta.config_values.as_ref().expect("config values");
        assert_eq!(values.get("model"), Some(&json!("demo-2.5-pro")));
        assert_eq!(values.get("thought_level"), Some(&json!("high")));
        assert_ne!(
            values.get("mode"),
            Some(&json!("deep")),
            "old agent config must be cleared"
        );
        assert!(
            !values.contains_key("test_idle"),
            "old profile config must not leak across agents"
        );
        binding.session_id.clone()
    };
    let log = read_request_log(&harness);
    let after_switch = &log[log_before_switch..];
    assert_eq!(
        after_switch
            .iter()
            .filter(|e| e["method"] == "session/new")
            .count(),
        1
    );
    assert!(!after_switch.iter().any(|e| e["method"] == "session/load"));
    let switch_prompt = after_switch
        .iter()
        .find(|e| e["method"] == "session/prompt")
        .expect("switch prompt");
    assert_eq!(switch_prompt["sessionId"], switched_session);
    assert_eq!(switch_prompt["framed"], true);
    assert_eq!(switch_prompt["config"]["model"], "demo-2.5-pro");
    assert_eq!(switch_prompt["config"]["thought_level"], "high");
    let switch_blocks: Vec<&str> = switch_prompt["textBlocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    let switch_history = switch_blocks
        .iter()
        .find(|b| b.starts_with("[本地历史记录"))
        .expect("history block");
    assert!(switch_history.contains(prompt1));
    assert_eq!(switch_blocks.last().copied(), Some(prompt2));
    assert_eq!(switch_blocks.iter().filter(|b| **b == prompt2).count(), 1);

    // Same agent, switch model: also starts a fresh session with bounded local history and
    // applies the selected model under a cleared config, replacing the old binding on success.
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    let log_before_model = read_request_log(&harness).len();
    let mut model_overrides = HashMap::new();
    model_overrides.insert("model".into(), json!("demo-mini"));
    crate::commands::send_task_message_impl(
        &harness.app,
        &state,
        "task_switch".into(),
        "切换模型后继续：整理最终结论".into(),
        vec![],
        Some("profile_other_agent".into()),
        Some(model_overrides),
    )
    .expect("model switch should be accepted");
    assert!(harness
        .wait_for_event(|e| e["type"] == "turn_finished", 15_000)
        .is_some());
    let model_session = {
        let data = state
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_switch").unwrap();
        assert_eq!(
            task.status, "review",
            "model switch failed: {:?}",
            task.error
        );
        let meta = task.meta.as_ref().unwrap();
        let binding = meta.binding.as_ref().unwrap();
        assert_ne!(binding.session_id, switched_session);
        assert_eq!(binding.profile_id, "profile_other_agent");
        assert!(binding.history_injected);
        let values = meta.config_values.as_ref().unwrap();
        assert_eq!(values.get("model"), Some(&json!("demo-mini")));
        assert_ne!(
            values.get("thought_level"),
            Some(&json!("high")),
            "old model/weight config should reset"
        );
        assert_eq!(values.get("mode"), Some(&json!("balanced")));
        binding.session_id.clone()
    };
    let log = read_request_log(&harness);
    let after_model = &log[log_before_model..];
    assert_eq!(
        after_model
            .iter()
            .filter(|e| e["method"] == "session/new")
            .count(),
        1
    );
    let model_prompt = after_model
        .iter()
        .find(|e| e["method"] == "session/prompt")
        .expect("model switch prompt");
    assert_eq!(model_prompt["sessionId"], model_session);
    assert_eq!(model_prompt["config"]["model"], "demo-mini");
    let model_blocks: Vec<&str> = model_prompt["textBlocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    let model_history = model_blocks
        .iter()
        .find(|b| b.starts_with("[本地历史记录"))
        .unwrap();
    assert!(model_history.contains(prompt1) && model_history.contains(prompt2));
    assert_eq!(
        model_blocks.last().copied(),
        Some("切换模型后继续：整理最终结论")
    );

    // Conversation directory change is also accepted and continues from local history in a fresh
    // session under the new directory.
    let other_dir = harness.base.join("other-project");
    std::fs::create_dir_all(&other_dir).unwrap();
    {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let now = store::now_iso();
        data.conversations.push(Conversation {
            id: "conv_dir".into(),
            title: "对话目录切换".into(),
            model_id: TEST_AGENT_PROFILE_ID.into(),
            cwd: Some(harness.project_dir.to_string_lossy().to_string()),
            messages: vec![user_message("conv_dir_u1", "旧目录问题")],
            meta: None,
            created_at: now.clone(),
            updated_at: now,
        });
    }
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    crate::commands::send_message_impl(
        &harness.app,
        &state,
        "conv_dir".into(),
        TEST_AGENT_PROFILE_ID.into(),
        "旧目录第一轮".into(),
        vec![],
        None,
    )
    .expect("initial conversation send");
    assert!(harness
        .wait_for_event(|e| e["type"] == "turn_finished", 15_000)
        .is_some());
    let conv_first_session = {
        let data = state
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let conv = data
            .conversations
            .iter()
            .find(|c| c.id == "conv_dir")
            .unwrap();
        assert_eq!(
            conv.messages.last().unwrap().status.as_deref(),
            Some("done")
        );
        conv.meta
            .as_ref()
            .unwrap()
            .binding
            .as_ref()
            .unwrap()
            .session_id
            .clone()
    };
    crate::commands::update_conversation_impl(
        &harness.app,
        &state,
        "conv_dir".into(),
        ConversationPatch {
            cwd: Some(other_dir.to_string_lossy().to_string()),
            ..Default::default()
        },
    )
    .expect("directory patch should be accepted");
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    let log_before_dir = read_request_log(&harness).len();
    crate::commands::send_message_impl(
        &harness.app,
        &state,
        "conv_dir".into(),
        TEST_AGENT_PROFILE_ID.into(),
        "新目录第二轮".into(),
        vec![],
        None,
    )
    .expect("directory-switch send");
    assert!(harness
        .wait_for_event(|e| e["type"] == "turn_finished", 15_000)
        .is_some());
    {
        let data = state
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let conv = data
            .conversations
            .iter()
            .find(|c| c.id == "conv_dir")
            .unwrap();
        let last = conv.messages.last().unwrap();
        assert_eq!(
            last.status.as_deref(),
            Some("done"),
            "directory switch failed: {:?}",
            last.error
        );
        assert!(last.local_continue);
        assert_eq!(conv.messages.iter().filter(|m| m.role == "user").count(), 3);
        let binding = conv.meta.as_ref().unwrap().binding.as_ref().unwrap();
        assert_ne!(binding.session_id, conv_first_session);
        assert!(binding.history_injected);
        let expected_cwd = std::fs::canonicalize(&other_dir)
            .unwrap()
            .to_string_lossy()
            .to_string();
        assert_eq!(binding.cwd, expected_cwd);
    }
    let log = read_request_log(&harness);
    let after_dir = &log[log_before_dir..];
    assert_eq!(
        after_dir
            .iter()
            .filter(|e| e["method"] == "session/new")
            .count(),
        1
    );
    let dir_new = after_dir
        .iter()
        .find(|e| e["method"] == "session/new")
        .expect("dir session/new");
    let logged_cwd = std::fs::canonicalize(dir_new["cwd"].as_str().unwrap()).unwrap();
    assert_eq!(logged_cwd, std::fs::canonicalize(&other_dir).unwrap());
    let dir_prompt = after_dir
        .iter()
        .find(|e| e["method"] == "session/prompt")
        .expect("dir prompt");
    let dir_blocks: Vec<&str> = dir_prompt["textBlocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    let dir_history = dir_blocks
        .iter()
        .find(|b| b.starts_with("[本地历史记录"))
        .expect("dir history block");
    assert!(dir_history.contains("旧目录第一轮"));
    assert_eq!(dir_blocks.last().copied(), Some("新目录第二轮"));

    // Bot project memory directory remains required.
    {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let bot = data.bots.iter_mut().find(|b| b.id == "bot_forge").unwrap();
        bot.project_path = harness
            .base
            .join("missing-bot-dir")
            .to_string_lossy()
            .to_string();
    }
    let bot_error = crate::commands::send_bot_message_impl(
        &harness.app,
        &state,
        "bot_forge".into(),
        "目录不存在时不应发送".into(),
        vec![],
        Some(TEST_AGENT_PROFILE_ID.into()),
        None,
    )
    .expect_err("missing project directory must still be rejected");
    assert!(bot_error.contains("项目记忆目录不存在"), "{bot_error}");
    harness.shutdown().await;
}

fn write_fixture_session_state(
    h: &TestHarness,
    session_id: &str,
    transcript: &[&str],
    framed: &[bool],
) {
    let entries: Vec<Value> = transcript.iter().map(|text| json!(text)).collect();
    let state = json!({
        "sessions": {
            session_id: {
                "id": session_id,
                "cwd": std::fs::canonicalize(&h.project_dir).unwrap().to_string_lossy(),
                "config": {"model": "demo-2.5", "thought_level": "medium", "mode": "balanced"},
                "transcript": entries,
                "transcriptFramed": framed,
            }
        }
    });
    std::fs::write(
        fixture_state_file(h),
        serde_json::to_string(&state).unwrap(),
    )
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn failed_legacy_restore_falls_back_fresh_and_reconnects_from_new_binding() {
    let harness = TestHarness::new();
    let source_id = "legacy-source-fixed";
    write_fixture_session_state(&harness, source_id, &["历史旧问题"], &[true]);
    push_task_history(
        &harness,
        "task_legacy_retry",
        vec![
            user_message("legacy_fixed_u1", "历史旧问题"),
            done_assistant("legacy_fixed_a1", "历史旧回答"),
            user_message("legacy_failed_current", "第一次追问"),
        ],
        Some(source_id.into()),
        Some(SessionMeta {
            profile_id: Some(TEST_AGENT_PROFILE_ID.into()),
            ..Default::default()
        }),
    );
    let mut req1 = harness.task_request("task_legacy_retry", "第一次追问");
    req1.user_message_id = Some("legacy_failed_current".into());
    apply_fixture_env(
        &mut req1,
        &harness,
        &[
            ("NOOKMOOR_DEMO_LOAD", "1"),
            ("NOOKMOOR_DEMO_LOAD_ERROR", "1"),
            ("NOOKMOOR_DEMO_LOAD_STDERR_SECRET", "LEGACY_SECRET_STDERR"),
        ],
    );
    harness.run_turn(req1).await;
    let new_session_id = {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_legacy_retry")
            .unwrap();
        assert_eq!(
            task.status, "review",
            "legacy restore failure should fall back fresh: {:?}",
            task.error
        );
        assert!(!task.result.contains("LEGACY_SECRET_STDERR"));
        assert!(task.messages.last().unwrap().local_continue);
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("new binding persisted");
        assert!(!binding.legacy);
        assert!(binding.history_injected);
        assert_ne!(binding.session_id, source_id);
        assert_eq!(
            binding.synced_user_ids,
            vec!["legacy_failed_current".to_string()]
        );
        assert_eq!(task.messages.len(), 4);
        binding.session_id.clone()
    };
    {
        let log = read_request_log(&harness);
        let prompt = log
            .iter()
            .rev()
            .find(|e| e["method"] == "session/prompt")
            .expect("fallback prompt");
        assert_eq!(prompt["sessionId"], new_session_id);
        assert_eq!(prompt["text"], "第一次追问");
        assert_eq!(prompt["framed"], true);
        let blocks: Vec<&str> = prompt["textBlocks"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        let history = blocks
            .iter()
            .find(|b| b.starts_with("[本地历史记录"))
            .expect("history block");
        assert!(history.contains("历史旧问题") && history.contains("历史旧回答"));
        assert!(!history.contains("第一次追问"));
        assert_eq!(blocks.last().copied(), Some("第一次追问"));
    }

    // A later restart restores the new history-injected binding natively and verifies its first
    // prompt by its final real-user block, without re-injecting history or repeating the frame.
    harness.shutdown().await;
    let restarted = harness.restart();
    {
        let state = restarted.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_legacy_retry")
            .unwrap();
        task.status = "queued".into();
        task.stop_reason = None;
        task.messages
            .push(user_message("legacy_retry_u2", "第二次追问"));
    }
    let log_before_reconnect = read_request_log(&restarted).len();
    let mut req2 = restarted.task_request("task_legacy_retry", "第二次追问");
    req2.user_message_id = Some("legacy_retry_u2".into());
    apply_fixture_env(&mut req2, &restarted, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    restarted.run_turn(req2).await;
    {
        let data = restarted
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_legacy_retry")
            .unwrap();
        assert_eq!(
            task.status, "review",
            "reconnect after fallback must restore natively: {:?}",
            task.error
        );
        assert_eq!(task.session_id.as_deref(), Some(new_session_id.as_str()));
        let binding = task.meta.as_ref().and_then(|m| m.binding.as_ref()).unwrap();
        assert!(!binding.legacy);
        assert!(binding.history_injected);
        assert!(binding.frame_delivered);
        assert_eq!(
            binding.synced_user_ids,
            vec![
                "legacy_failed_current".to_string(),
                "legacy_retry_u2".to_string()
            ]
        );
        assert!(
            !task.result.contains("历史旧问题"),
            "reconnect must not re-inject history: {}",
            task.result
        );
    }
    let log_entries = read_request_log(&restarted);
    let after = &log_entries[log_before_reconnect..];
    assert!(!after.iter().any(|e| e["method"] == "session/new"));
    assert!(after
        .iter()
        .any(|e| e["method"] == "session/load" && e["sessionId"] == new_session_id.as_str()));
    let prompts: Vec<&Value> = after
        .iter()
        .filter(|e| e["method"] == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0]["sessionId"], new_session_id);
    assert_eq!(prompts[0]["text"], "第二次追问");
    assert_eq!(prompts[0]["framed"], false);
    let blocks: Vec<&str> = prompts[0]["textBlocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert_eq!(blocks, vec!["第二次追问"]);
    restarted.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn failed_prompt_delivery_keeps_no_binding_and_retries_fresh_with_frame_once() {
    let harness = TestHarness::new();
    harness.push_task("task_reject", "记住代号：ABC123，只回答好");
    let mut reject_req = harness.task_request("task_reject", "记住代号：ABC123，只回答好");
    apply_fixture_env(
        &mut reject_req,
        &harness,
        &[
            ("NOOKMOOR_DEMO_LOAD", "1"),
            ("NOOKMOOR_DEMO_PROMPT_REJECT_FIRST", "1"),
        ],
    );
    harness.run_turn(reject_req).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_reject").unwrap();
        assert_eq!(task.status, "error");
        assert!(
            task.session_id.is_none(),
            "rejected fresh prompt must not persist session id"
        );
        assert!(
            task.meta
                .as_ref()
                .and_then(|m| m.binding.as_ref())
                .is_none(),
            "rejected fresh prompt must not replace/store a binding"
        );
        assert_eq!(task.messages.len(), 2);
        assert!(task
            .messages
            .last()
            .unwrap()
            .error
            .as_deref()
            .unwrap_or("")
            .contains("prompt rejected"));
    }
    // Retry starts a fresh session (no binding exists yet) and carries the Bot frame because the
    // first successful delivery never happened.
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_reject")
            .unwrap();
        task.status = "queued".into();
        task.stop_reason = None;
        task.messages.push(user_message(
            "task_reject_user2",
            "之前的代号是什么？只输出代号",
        ));
    }
    let log_before_retry = read_request_log(&harness).len();
    let mut retry_req = harness.task_request("task_reject", "之前的代号是什么？只输出代号");
    retry_req.user_message_id = Some("task_reject_user2".into());
    apply_fixture_env(&mut retry_req, &harness, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    harness.run_turn(retry_req).await;
    let reject_session = {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_reject").unwrap();
        assert_eq!(
            task.status, "review",
            "retry should succeed: {:?}",
            task.error
        );
        assert_eq!(task.messages.len(), 4);
        assert!(
            !task.messages.last().unwrap().local_continue,
            "no prior completed history to inject"
        );
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("binding after success");
        assert!(
            binding.frame_delivered,
            "successful retry delivered the frame"
        );
        assert!(!binding.history_injected);
        assert_eq!(
            binding.synced_user_ids,
            vec!["task_reject_user2".to_string()]
        );
        assert_eq!(
            task.session_id.as_deref(),
            Some(binding.session_id.as_str())
        );
        binding.session_id.clone()
    };
    {
        let log_entries = read_request_log(&harness);
        let after = &log_entries[log_before_retry..];
        assert_eq!(
            after
                .iter()
                .filter(|e| e["method"] == "session/new")
                .count(),
            1
        );
        let prompt = after
            .iter()
            .find(|e| e["method"] == "session/prompt")
            .expect("retry prompt");
        assert_eq!(prompt["sessionId"], reject_session);
        assert_eq!(
            prompt["framed"], true,
            "first successfully delivered prompt must carry the Bot frame"
        );
        let blocks: Vec<&str> = prompt["textBlocks"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(blocks[0].starts_with("[Nookmoor Bot 执行上下文]"));
        assert_eq!(blocks.last().copied(), Some("之前的代号是什么？只输出代号"));
    }
    // A later reconnect restores the new binding and does not repeat the frame.
    let target = AcpTarget {
        kind: "task".into(),
        id: "task_reject".into(),
    };
    harness.manager().drop_session(&target).await;
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_reject")
            .unwrap();
        task.status = "queued".into();
        task.messages
            .push(user_message("task_reject_user3", "第三轮确认"));
    }
    let log_before_third = read_request_log(&harness).len();
    let mut third_req = harness.task_request("task_reject", "第三轮确认");
    third_req.user_message_id = Some("task_reject_user3".into());
    apply_fixture_env(&mut third_req, &harness, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    harness.run_turn(third_req).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_reject").unwrap();
        assert_eq!(
            task.status, "review",
            "third turn restore failed: {:?}",
            task.error
        );
        assert_eq!(task.session_id.as_deref(), Some(reject_session.as_str()));
    }
    {
        let log_entries = read_request_log(&harness);
        let after = &log_entries[log_before_third..];
        assert!(!after.iter().any(|e| e["method"] == "session/new"));
        assert!(after
            .iter()
            .any(|e| e["method"] == "session/load" && e["sessionId"] == reject_session.as_str()));
        let prompt = after
            .iter()
            .find(|e| e["method"] == "session/prompt")
            .expect("third prompt");
        assert_eq!(prompt["sessionId"], reject_session);
        assert_eq!(prompt["framed"], false);
    }

    // Disconnect during the first prompt also leaves no binding; after restart retry starts fresh
    // and delivers the frame once.
    harness.push_task("task_disconnect", "记住代号：XYZ789，只回答好");
    let mut disconnect_req = harness.task_request("task_disconnect", "记住代号：XYZ789，只回答好");
    apply_fixture_env(
        &mut disconnect_req,
        &harness,
        &[
            ("NOOKMOOR_DEMO_LOAD", "1"),
            ("NOOKMOOR_DEMO_PROMPT_DISCONNECT", "1"),
        ],
    );
    harness.run_turn(disconnect_req).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_disconnect")
            .unwrap();
        assert_eq!(task.status, "error");
        assert!(task.session_id.is_none());
        assert!(task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .is_none());
    }
    harness.shutdown().await;
    let restarted = harness.restart();
    {
        let state = restarted.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_disconnect")
            .unwrap();
        task.status = "queued".into();
        task.stop_reason = None;
        task.messages.push(user_message(
            "task_disconnect_user2",
            "之前的代号是什么？只输出代号",
        ));
    }
    let log_before_disconnect_retry = read_request_log(&restarted).len();
    let mut retry2 = restarted.task_request("task_disconnect", "之前的代号是什么？只输出代号");
    retry2.user_message_id = Some("task_disconnect_user2".into());
    apply_fixture_env(&mut retry2, &restarted, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    restarted.run_turn(retry2).await;
    let disconnect_session = {
        let data = restarted
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_disconnect")
            .unwrap();
        assert_eq!(
            task.status, "review",
            "retry after disconnect should start fresh: {:?}",
            task.error
        );
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("new binding");
        assert!(binding.frame_delivered);
        assert_eq!(
            binding.synced_user_ids,
            vec!["task_disconnect_user2".to_string()]
        );
        assert_eq!(
            task.session_id.as_deref(),
            Some(binding.session_id.as_str())
        );
        binding.session_id.clone()
    };
    let log_entries = read_request_log(&restarted);
    let after = &log_entries[log_before_disconnect_retry..];
    assert_eq!(
        after
            .iter()
            .filter(|e| e["method"] == "session/new")
            .count(),
        1
    );
    assert!(!after.iter().any(|e| e["method"] == "session/load"));
    let prompt = after
        .iter()
        .find(|e| e["method"] == "session/prompt")
        .expect("disconnect retry prompt");
    assert_eq!(prompt["sessionId"], disconnect_session);
    assert_eq!(
        prompt["framed"], true,
        "first delivered prompt after reconnect must carry the Bot frame"
    );
    restarted.shutdown().await;
}

#[allow(clippy::type_complexity)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn replay_verification_is_ordered_exact_and_rejects_unverifiable_legacy_cards() {
    let harness = TestHarness::new();

    // Positive: duplicate expected messages consume two distinct replay messages in order, framed
    // Codex-style first message matches its last user chunk, and unframed split chunks aggregate.
    let source_ok = "verify-ok";
    write_fixture_session_state(&harness, source_ok, &["继续", "继续"], &[true, false]);
    push_task_history(
        &harness,
        "task_verify_ok",
        vec![
            user_message("verify_ok_u1", "继续"),
            done_assistant("verify_ok_a1", "旧回答1"),
            user_message("verify_ok_u2", "继续"),
            done_assistant("verify_ok_a2", "旧回答2"),
            user_message("verify_ok_cur", "收尾问题"),
        ],
        Some(source_ok.into()),
        Some(SessionMeta {
            profile_id: Some(TEST_AGENT_PROFILE_ID.into()),
            ..Default::default()
        }),
    );
    let mut ok_req = harness.task_request("task_verify_ok", "收尾问题");
    ok_req.user_message_id = Some("verify_ok_cur".into());
    apply_fixture_env(&mut ok_req, &harness, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    harness.run_turn(ok_req).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_verify_ok")
            .unwrap();
        assert_eq!(
            task.status, "review",
            "ordered duplicate/framed replay should verify: {:?}",
            task.error
        );
        let binding = task.meta.as_ref().and_then(|m| m.binding.as_ref()).unwrap();
        assert!(!binding.legacy);
        assert_eq!(
            binding.synced_user_ids,
            vec!["verify_ok_u1", "verify_ok_u2", "verify_ok_cur"]
        );
    }

    // Negative cases: duplicate without a second replay message, wrong order, substring-only match,
    // and history replayed under another/child session id.
    let cases: Vec<(
        &str,
        Vec<&str>,
        Vec<bool>,
        Vec<&str>,
        &str,
        &str,
        &[(&str, &str)],
    )> = vec![
        (
            "verify_duplicate",
            vec!["重复指令"],
            vec![false],
            vec!["重复指令", "重复指令"],
            "第四轮追问",
            "第 2 条历史用户消息",
            &[],
        ),
        (
            "verify_order",
            vec!["第一条指令", "第二条指令"],
            vec![false, false],
            vec!["第二条指令", "第一条指令"],
            "第四轮追问",
            "第 2 条历史用户消息",
            &[],
        ),
        (
            "verify_longer",
            vec!["请先完整处理所有事项"],
            vec![false],
            vec!["处理所有事项"],
            "第四轮追问",
            "第 1 条历史用户消息",
            &[],
        ),
        (
            "verify_child",
            vec!["历史旧问题"],
            vec![true],
            vec!["历史旧问题"],
            "第四轮追问",
            "第 1 条历史用户消息",
            &[("NOOKMOOR_DEMO_REPLAY_CHILD_HISTORY", "1")],
        ),
    ];
    for (task_id, transcript, framed, expected_history, current, expected_error, extra_env) in cases
    {
        let source_id = format!("source-{task_id}");
        write_fixture_session_state(&harness, &source_id, &transcript, &framed);
        let mut messages = Vec::new();
        for (index, content) in expected_history.iter().enumerate() {
            messages.push(user_message(&format!("{task_id}_u{index}"), content));
            messages.push(done_assistant(&format!("{task_id}_a{index}"), "旧回答"));
        }
        messages.push(user_message(&format!("{task_id}_cur"), current));
        push_task_history(
            &harness,
            task_id,
            messages,
            Some(source_id.clone()),
            Some(SessionMeta {
                profile_id: Some(TEST_AGENT_PROFILE_ID.into()),
                ..Default::default()
            }),
        );
        let log_before = read_request_log(&harness).len();
        let mut req = harness.task_request(task_id, current);
        req.user_message_id = Some(format!("{task_id}_cur"));
        let mut env = vec![("NOOKMOOR_DEMO_LOAD", "1")];
        env.extend_from_slice(extra_env);
        apply_fixture_env(&mut req, &harness, &env);
        harness.run_turn(req).await;
        {
            let data = harness
                .app
                .state()
                .data
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone();
            let task = data.tasks.iter().find(|t| t.id == task_id).unwrap();
            assert_eq!(
                task.status, "review",
                "case {task_id} should fall back fresh: {:?} ({expected_error})",
                task.error
            );
            assert!(task.messages.last().unwrap().local_continue);
            let binding = task
                .meta
                .as_ref()
                .and_then(|m| m.binding.as_ref())
                .expect("new binding after fallback");
            assert!(!binding.legacy);
            assert!(binding.history_injected);
            assert_ne!(binding.session_id, source_id);
            assert_eq!(binding.synced_user_ids, vec![format!("{task_id}_cur")]);
            assert_eq!(
                task.session_id.as_deref(),
                Some(binding.session_id.as_str())
            );
        }
        let log_entries = read_request_log(&harness);
        let after = &log_entries[log_before..];
        assert!(after
            .iter()
            .any(|e| e["method"] == "session/load" && e["sessionId"] == source_id.as_str()));
        assert_eq!(
            after
                .iter()
                .filter(|e| e["method"] == "session/new")
                .count(),
            1,
            "case {task_id}: {after:?}"
        );
        let prompts: Vec<&Value> = after
            .iter()
            .filter(|e| e["method"] == "session/prompt")
            .collect();
        assert_eq!(
            prompts.len(),
            1,
            "case {task_id} should send the prompt once in the fresh session"
        );
        assert_ne!(prompts[0]["sessionId"], source_id.as_str());
        assert_eq!(prompts[0]["text"], current);
        let blocks: Vec<&str> = prompts[0]["textBlocks"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        let history = blocks
            .iter()
            .find(|b| b.starts_with("[本地历史记录"))
            .expect("history block");
        for content in expected_history {
            assert!(
                history.contains(content),
                "case {task_id} missing {content}"
            );
        }
        assert_eq!(blocks.last().copied(), Some(current));
    }

    // Legacy history containing only attachment messages cannot be verified natively; it still
    // continues in a fresh session without re-reading historical attachment contents.
    {
        let mut attachment_only = user_message("att_legacy_u1", "");
        attachment_only.attachments = Some(vec![Attachment {
            id: "att_only".into(),
            name: "note.txt".into(),
            mime: "text/plain".into(),
            kind: "text".into(),
            text: Some("secret body".into()),
            ..Default::default()
        }]);
        push_task_history(
            &harness,
            "task_att_legacy",
            vec![
                attachment_only,
                done_assistant("att_legacy_a1", "旧回答"),
                user_message("att_legacy_cur", "现在的问题"),
            ],
            Some("att-legacy-source".into()),
            Some(SessionMeta {
                profile_id: Some(TEST_AGENT_PROFILE_ID.into()),
                ..Default::default()
            }),
        );
        let log_before = read_request_log(&harness).len();
        let mut req = harness.task_request("task_att_legacy", "现在的问题");
        req.user_message_id = Some("att_legacy_cur".into());
        apply_fixture_env(&mut req, &harness, &[("NOOKMOOR_DEMO_LOAD", "1")]);
        harness.run_turn(req).await;
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_att_legacy")
            .unwrap();
        assert_eq!(
            task.status, "review",
            "attachment-only legacy card should fall back fresh: {:?}",
            task.error
        );
        assert_eq!(task.messages.iter().filter(|m| m.role == "user").count(), 2);
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("new binding");
        assert!(binding.history_injected);
        assert_eq!(binding.synced_user_ids, vec!["att_legacy_cur".to_string()]);
        let log_entries = read_request_log(&harness);
        let after = &log_entries[log_before..];
        assert_eq!(
            after
                .iter()
                .filter(|e| e["method"] == "session/new")
                .count(),
            1
        );
        assert!(!after.iter().any(|e| e["method"] == "session/load"));
        let prompt = after
            .iter()
            .find(|e| e["method"] == "session/prompt")
            .unwrap();
        assert!(!prompt.to_string().contains("secret body"));
        assert_eq!(
            prompt["textBlocks"].as_array().unwrap().last().unwrap(),
            "现在的问题"
        );
    }

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn steering_follow_up_persists_local_order_and_reconnects_for_third_turn() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.clone();
    let prompt1 = "第一轮：整理资料要点";
    let followup_text = "再补充：注意暗色模式";
    let third_text = "第三轮：继续整理结论";
    harness.push_task("task_steer_restore", prompt1);
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_steer_restore")
            .unwrap();
        task.messages[0].id = "steer_main_real_1".into();
    }
    harness
        .events
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    let mut first = harness.task_request("task_steer_restore", prompt1);
    first.user_message_id = Some("steer_main_real_1".into());
    apply_fixture_env(
        &mut first,
        &harness,
        &[("NOOKMOOR_DEMO_LOAD", "1"), ("NOOKMOOR_DEMO_STEERING", "1")],
    );
    manager.submit_turn(handle.clone(), first);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let ready = events.iter().any(|e| e["type"] == "session_ready");
        let delta = events.iter().any(|e| e["type"] == "message_delta");
        if ready && delta {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "first turn did not start streaming"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_steer_restore")
            .unwrap();
        task.messages
            .push(user_message("steer_followup_real_2", followup_text));
    }
    let mut followup = harness.task_request("task_steer_restore", followup_text);
    followup.user_message_id = Some("steer_followup_real_2".into());
    followup.message_id = "assistant_steer_followup".into();
    apply_fixture_env(
        &mut followup,
        &harness,
        &[("NOOKMOOR_DEMO_LOAD", "1"), ("NOOKMOOR_DEMO_STEERING", "1")],
    );
    manager.submit_turn(handle.clone(), followup);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let events = harness
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if events.iter().any(|e| e["type"] == "turn_finished") {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "steered turn did not finish"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(120)).await;
    let original_session_id = {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_steer_restore")
            .unwrap();
        assert_eq!(
            task.status, "review",
            "steered turn failed: {:?}",
            task.error
        );
        let binding = task
            .meta
            .as_ref()
            .and_then(|m| m.binding.as_ref())
            .expect("binding");
        assert_eq!(
            binding.synced_user_ids,
            vec![
                "steer_main_real_1".to_string(),
                "steer_followup_real_2".to_string()
            ],
            "steering success must persist confirmed ids in local message order"
        );
        assert!(binding.frame_delivered);
        binding.session_id.clone()
    };
    let log_entries = read_request_log(&harness);
    let steering_log = log_entries
        .iter()
        .find(|e| e["method"] == "_session/steering")
        .expect("steering request logged");
    assert_eq!(steering_log["sessionId"], original_session_id);
    assert_eq!(steering_log["text"], followup_text);
    let stored: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture_state_file(&harness)).unwrap())
            .unwrap();
    assert_eq!(
        stored["sessions"][&original_session_id]["transcript"],
        json!([prompt1, followup_text])
    );
    assert_eq!(
        stored["sessions"][&original_session_id]["transcriptFramed"],
        json!([true, false])
    );

    // Simulate an already-persisted receipt-order synced set from the old bug; restore must still
    // verify in local message order because synced ids are only used as a membership set.
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_steer_restore")
            .unwrap();
        let binding = task.meta.as_mut().unwrap().binding.as_mut().unwrap();
        binding.synced_user_ids.reverse();
        assert_eq!(
            binding.synced_user_ids,
            vec![
                "steer_followup_real_2".to_string(),
                "steer_main_real_1".to_string()
            ]
        );
    }
    harness.shutdown().await;
    let restarted = harness.restart();
    {
        let state = restarted.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_steer_restore")
            .unwrap();
        task.status = "queued".into();
        task.stop_reason = None;
        task.messages
            .push(user_message("steer_third_real_3", third_text));
    }
    let log_before_third = read_request_log(&restarted).len();
    let mut third_req = restarted.task_request("task_steer_restore", third_text);
    third_req.user_message_id = Some("steer_third_real_3".into());
    apply_fixture_env(&mut third_req, &restarted, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    restarted.run_turn(third_req).await;
    {
        let data = restarted
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_steer_restore")
            .unwrap();
        assert_eq!(
            task.status, "review",
            "third turn after steering reconnect must succeed: {:?}",
            task.error
        );
        assert_eq!(
            task.session_id.as_deref(),
            Some(original_session_id.as_str())
        );
        let binding = task.meta.as_ref().and_then(|m| m.binding.as_ref()).unwrap();
        assert_eq!(binding.session_id, original_session_id);
        assert!(binding.frame_delivered);
        assert_eq!(
            binding.synced_user_ids,
            vec![
                "steer_main_real_1".to_string(),
                "steer_followup_real_2".to_string(),
                "steer_third_real_3".to_string()
            ],
            "confirmed ids are persisted in local history order"
        );
        assert!(task.result.contains(third_text) || task.result.contains("第三轮"));
    }
    let log_entries = read_request_log(&restarted);
    let after = &log_entries[log_before_third..];
    assert!(!after.iter().any(|e| e["method"] == "session/new"));
    assert!(after
        .iter()
        .any(|e| e["method"] == "session/load" && e["sessionId"] == original_session_id));
    let prompts: Vec<&Value> = after
        .iter()
        .filter(|e| e["method"] == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0]["sessionId"], original_session_id);
    assert_eq!(prompts[0]["text"], third_text);
    assert_eq!(prompts[0]["framed"], false);
    let stored: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture_state_file(&restarted)).unwrap())
            .unwrap();
    assert_eq!(
        stored["sessions"][&original_session_id]["transcript"],
        json!([prompt1, followup_text, third_text])
    );
    restarted.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn confirmed_history_id_missing_locally_fails_while_trusted_attachment_message_restores() {
    let harness = TestHarness::new();
    let source_id = "trusted-missing-local-source";
    write_fixture_session_state(&harness, source_id, &["本地已有"], &[false]);
    let cwd = std::fs::canonicalize(&harness.project_dir)
        .unwrap()
        .to_string_lossy()
        .to_string();
    let binding_with = |session_id: &str, synced: Vec<String>| SessionBinding {
        session_id: session_id.to_string(),
        profile_id: TEST_AGENT_PROFILE_ID.to_string(),
        cwd: cwd.clone(),
        model_id: None,
        synced_user_ids: synced,
        legacy: false,
        legacy_verify_ids: None,
        frame_delivered: true,
        history_injected: false,
    };
    push_task_history(
        &harness,
        "task_missing_confirmed",
        vec![
            user_message("present_local_u1", "本地已有"),
            done_assistant("present_local_a1", "旧回答"),
            user_message("missing_confirmed_cur", "新追问"),
        ],
        Some(source_id.into()),
        Some(SessionMeta {
            profile_id: Some(TEST_AGENT_PROFILE_ID.into()),
            binding: Some(binding_with(
                source_id,
                vec!["present_local_u1".into(), "confirmed_but_missing".into()],
            )),
            ..Default::default()
        }),
    );
    let log_before = read_request_log(&harness).len();
    let mut missing_req = harness.task_request("task_missing_confirmed", "新追问");
    missing_req.user_message_id = Some("missing_confirmed_cur".into());
    apply_fixture_env(&mut missing_req, &harness, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    harness.run_turn(missing_req).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_missing_confirmed")
            .unwrap();
        assert_eq!(
            task.status, "review",
            "missing confirmed id should fall back fresh: {:?}",
            task.error
        );
        assert!(task.messages.last().unwrap().local_continue);
        let binding = task.meta.as_ref().and_then(|m| m.binding.as_ref()).unwrap();
        assert_ne!(binding.session_id, source_id);
        assert!(binding.history_injected);
        assert_eq!(
            binding.synced_user_ids,
            vec!["missing_confirmed_cur".to_string()]
        );
        assert_eq!(
            task.session_id.as_deref(),
            Some(binding.session_id.as_str())
        );
    }
    let log_entries = read_request_log(&harness);
    let after = &log_entries[log_before..];
    assert_eq!(
        after
            .iter()
            .filter(|e| e["method"] == "session/new")
            .count(),
        1
    );
    assert!(!after.iter().any(|e| e["method"] == "session/load"));
    let prompt = after
        .iter()
        .find(|e| e["method"] == "session/prompt")
        .expect("fallback prompt");
    let blocks: Vec<&str> = prompt["textBlocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    let history = blocks
        .iter()
        .find(|b| b.starts_with("[本地历史记录"))
        .expect("history block");
    assert!(history.contains("本地已有") && history.contains("旧回答"));
    assert_eq!(blocks.last().copied(), Some("新追问"));
    drop(harness);

    // A trusted binding whose confirmed historical message is attachment-only remains restorable.
    let harness = TestHarness::new();
    let attach_source = "trusted-attachment-source";
    write_fixture_session_state(&harness, attach_source, &[], &[]);
    let cwd = std::fs::canonicalize(&harness.project_dir)
        .unwrap()
        .to_string_lossy()
        .to_string();
    let mut attachment_only = user_message("trusted_attach_u1", "");
    attachment_only.attachments = Some(vec![Attachment {
        id: "partial_attachment_1".into(),
        name: "partial.bin".into(),
        mime: "application/octet-stream".into(),
        size: 8,
        kind: "file".into(),
        ..Default::default()
    }]);
    push_task_history(
        &harness,
        "task_trusted_attach",
        vec![
            attachment_only,
            done_assistant("trusted_attach_a1", "旧回答"),
            user_message("trusted_attach_cur", "后续问题"),
        ],
        Some(attach_source.into()),
        Some(SessionMeta {
            profile_id: Some(TEST_AGENT_PROFILE_ID.into()),
            binding: Some(SessionBinding {
                session_id: attach_source.to_string(),
                profile_id: TEST_AGENT_PROFILE_ID.to_string(),
                cwd,
                model_id: None,
                synced_user_ids: vec!["trusted_attach_u1".into()],
                legacy: false,
                legacy_verify_ids: None,
                frame_delivered: true,
                history_injected: false,
            }),
            ..Default::default()
        }),
    );
    let mut attach_req = harness.task_request("task_trusted_attach", "后续问题");
    attach_req.user_message_id = Some("trusted_attach_cur".into());
    apply_fixture_env(&mut attach_req, &harness, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    harness.run_turn(attach_req).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_trusted_attach")
            .unwrap();
        assert_eq!(
            task.status, "review",
            "trusted attachment-only history should restore: {:?}",
            task.error
        );
        assert_eq!(task.session_id.as_deref(), Some(attach_source));
        assert_eq!(
            task.messages[0].attachments.as_ref().unwrap()[0].name,
            "partial.bin"
        );
        let binding = task.meta.as_ref().and_then(|m| m.binding.as_ref()).unwrap();
        assert_eq!(
            binding.synced_user_ids,
            vec![
                "trusted_attach_u1".to_string(),
                "trusted_attach_cur".to_string()
            ]
        );
    }
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn retry_task_resends_undelivered_restore_failed_followup_with_attachments() {
    let harness = TestHarness::new();
    let prompt_original = "最初任务：整理资料要点";
    let followup_text = "追加任务：修正结论细节";
    harness.push_task("task_retry", prompt_original);
    let mut first_req = harness.task_request("task_retry", prompt_original);
    apply_fixture_env(&mut first_req, &harness, &[("NOOKMOOR_DEMO_LOAD", "1")]);
    let stored_env = first_req.profile.env.clone();
    harness.run_turn(first_req).await;
    let original_session_id = {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_retry").unwrap();
        assert_eq!(task.status, "review");
        assert_eq!(
            task.meta
                .as_ref()
                .unwrap()
                .binding
                .as_ref()
                .unwrap()
                .synced_user_ids,
            vec!["task_retry_user".to_string()]
        );
        task.session_id.clone().unwrap()
    };
    let attachment = Attachment {
        id: "att_retry_followup".into(),
        name: "retry-note.txt".into(),
        mime: "text/plain".into(),
        size: 16,
        kind: "file".into(),
        ..Default::default()
    };
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == "task_retry")
            .unwrap();
        task.status = "queued".into();
        task.stop_reason = None;
        let mut message = user_message("retry_followup_undelivered_1", followup_text);
        message.attachments = Some(vec![attachment.clone()]);
        task.messages.push(message);
    }
    let target = AcpTarget {
        kind: "task".into(),
        id: "task_retry".into(),
    };
    harness.manager().drop_session(&target).await;
    let mut fail_req = harness.task_request("task_retry", followup_text);
    fail_req.user_message_id = Some("retry_followup_undelivered_1".into());
    apply_fixture_env(
        &mut fail_req,
        &harness,
        &[
            ("NOOKMOOR_DEMO_LOAD", "1"),
            ("NOOKMOOR_DEMO_LOAD_ERROR", "1"),
            ("NOOKMOOR_DEMO_PROMPT_REJECT_FIRST", "1"),
        ],
    );
    harness.run_turn(fail_req).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_retry").unwrap();
        assert_eq!(task.status, "error");
        let error = task.error.as_deref().unwrap_or("");
        assert!(
            error.contains("prompt rejected"),
            "fallback prompt should have failed: {error}"
        );
        assert_eq!(
            task.session_id.as_deref(),
            Some(original_session_id.as_str()),
            "failed fresh attempt keeps old session id"
        );
        assert_eq!(
            task.undelivered_user_message_id.as_deref(),
            Some("retry_followup_undelivered_1")
        );
        assert!(task.messages.last().unwrap().local_continue);
        let binding = task.meta.as_ref().and_then(|m| m.binding.as_ref()).unwrap();
        assert_eq!(
            binding.session_id, original_session_id,
            "failed fresh attempt must not replace old binding"
        );
        assert_eq!(
            binding.synced_user_ids,
            vec!["task_retry_user".to_string()],
            "failed fresh attempt must not confirm unsent follow-up"
        );
        assert!(!binding.history_injected);
    }
    // retry_task_impl resolves the stored profile, so point it at the LOAD-capable fixture env.
    {
        let state = harness.app.state();
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let profile = data
            .profiles
            .iter_mut()
            .find(|p| p.id == TEST_AGENT_PROFILE_ID)
            .unwrap();
        profile.env = stored_env;
    }
    let retry_snapshot =
        crate::commands::retry_task_impl(&harness.app, &harness.app.state(), "task_retry".into())
            .await
            .expect("retry_task");
    let retry_snapshot_task = retry_snapshot
        .tasks
        .iter()
        .find(|t| t.id == "task_retry")
        .unwrap();
    let retried_message = retry_snapshot_task.messages.last().unwrap();
    assert_eq!(retried_message.role, "user");
    assert_eq!(
        retried_message.content, followup_text,
        "retry must resend the unsent follow-up, not the original prompt"
    );
    assert_eq!(
        retried_message.attachments.as_ref().unwrap()[0].name,
        "retry-note.txt"
    );
    assert!(retry_snapshot_task.undelivered_user_message_id.is_none());
    let retried_user_id = retried_message.id.clone();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_retry").unwrap();
        if task.status == "review"
            && task
                .messages
                .last()
                .is_some_and(|m| m.role == "assistant" && m.status.as_deref() == Some("done"))
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "retried task did not finish: status={} error={:?}",
            task.status,
            task.error
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data.tasks.iter().find(|t| t.id == "task_retry").unwrap();
        assert_eq!(task.status, "review");
        assert_eq!(
            task.prompt, prompt_original,
            "original task prompt metadata stays unchanged"
        );
        assert!(task.attachments.is_empty());
        assert!(task.undelivered_user_message_id.is_none());
        assert_eq!(
            task.session_id.as_deref(),
            Some(original_session_id.as_str())
        );
        assert!(task.result.contains(followup_text) || task.result.contains("追加任务"));
        let binding = task.meta.as_ref().and_then(|m| m.binding.as_ref()).unwrap();
        assert_eq!(
            binding.synced_user_ids,
            vec!["task_retry_user".to_string(), retried_user_id.clone()],
            "confirmed ids exclude the failed unsent follow-up id"
        );
    }
    let log_entries = read_request_log(&harness);
    let prompts: Vec<&Value> = log_entries
        .iter()
        .filter(|e| e["method"] == "session/prompt")
        .collect();
    let last_prompt = prompts.last().expect("prompt log");
    assert_eq!(last_prompt["sessionId"], original_session_id);
    assert_eq!(
        last_prompt["text"], followup_text,
        "retry must not resend the original task prompt"
    );
    assert_eq!(last_prompt["framed"], false);
    assert_eq!(
        last_prompt["blockTypes"],
        json!(["text", "resource_link"]),
        "retry must keep the original follow-up attachment"
    );
    let stored: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture_state_file(&harness)).unwrap())
            .unwrap();
    assert_eq!(
        stored["sessions"][&original_session_id]["transcript"],
        json!([prompt_original, followup_text]),
        "original task must not be executed again"
    );

    // A non-restore prompt failure keeps the original retry semantics (resend original task prompt).
    let generic_prompt = "普通失败任务：整理结论要点";
    harness.push_task("task_retry_generic", generic_prompt);
    let mut generic_first = harness.task_request("task_retry_generic", generic_prompt);
    apply_fixture_env(
        &mut generic_first,
        &harness,
        &[
            ("NOOKMOOR_DEMO_LOAD", "1"),
            ("NOOKMOOR_DEMO_PROMPT_REJECT_FIRST", "1"),
        ],
    );
    harness.run_turn(generic_first).await;
    {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_retry_generic")
            .unwrap();
        assert_eq!(task.status, "error");
        assert!(
            task.undelivered_user_message_id.is_none(),
            "initial task prompt uses generic retry semantics"
        );
        assert!(task.session_id.is_none());
        assert!(
            task.meta
                .as_ref()
                .and_then(|m| m.binding.as_ref())
                .is_none(),
            "rejected fresh prompt stores no binding"
        );
    }
    let log_before_generic_retry = read_request_log(&harness).len();
    crate::commands::retry_task_impl(
        &harness.app,
        &harness.app.state(),
        "task_retry_generic".into(),
    )
    .await
    .expect("retry generic task");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let data = harness
            .app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let task = data
            .tasks
            .iter()
            .find(|t| t.id == "task_retry_generic")
            .unwrap();
        if task.status == "review" {
            assert!(task
                .messages
                .last()
                .is_some_and(|m| m.role == "assistant" && m.status.as_deref() == Some("done")));
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "generic retry did not finish: status={} error={:?}",
            task.status,
            task.error
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let log_entries = read_request_log(&harness);
    let after = &log_entries[log_before_generic_retry..];
    assert_eq!(
        after
            .iter()
            .filter(|e| e["method"] == "session/new")
            .count(),
        1
    );
    assert!(!after.iter().any(|e| e["method"] == "session/load"));
    let prompt = after
        .iter()
        .find(|e| e["method"] == "session/prompt")
        .expect("generic retry prompt");
    assert_eq!(
        prompt["text"], generic_prompt,
        "non-restore failures still retry the original task prompt"
    );
    assert_eq!(
        prompt["framed"], true,
        "undelivered first Bot frame is carried on the successful retry"
    );
    harness.shutdown().await;
}

#[cfg(unix)]
mod kimi_background {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const TASK: &str = "kimi_fixture";

    fn request(h: &TestHarness, mode: &str, text: &str, kimi: bool) -> TurnRequest {
        let mut req = h.task_request(TASK, text);
        if kimi {
            let program = h.base.join("kimi");
            std::fs::write(&program, "#!/bin/sh\nexec node \"$@\"\n").unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
            req.profile.command = program.to_string_lossy().into_owned();
        }
        apply_fixture_env(
            &mut req,
            h,
            &[
                ("NOOKMOOR_DEMO_KIMI_TASK", mode),
                (
                    "NOOKMOOR_DEMO_KIMI_RELEASE",
                    &h.base.join("kimi-release").to_string_lossy(),
                ),
            ],
        );
        req
    }

    fn snapshot(h: &TestHarness) -> Task {
        h.app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .tasks[0]
            .clone()
    }

    fn release(h: &TestHarness, suffix: &str) {
        std::fs::write(h.base.join(format!("kimi-release{suffix}")), "").unwrap();
    }

    fn submit_appended(h: &TestHarness, mode: &str, id: &str, text: &str) {
        h.app
            .state()
            .data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .tasks[0]
            .messages
            .push(ChatMessage {
                id: id.into(),
                role: "user".into(),
                content: text.into(),
                created_at: store::now_iso(),
                ..Default::default()
            });
        h.manager()
            .submit_turn(h.app.clone(), request(h, mode, text, true));
    }

    fn prompts(h: &TestHarness) -> Vec<Value> {
        read_request_log(h)
            .into_iter()
            .filter(|entry| entry["method"] == "session/prompt")
            .collect()
    }

    async fn until(predicate: impl Fn() -> bool) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !predicate() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("Kimi fixture did not reach the expected state");
    }

    fn finish_count(h: &TestHarness) -> usize {
        h.events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .filter(|event| event["type"] == "turn_finished")
            .count()
    }

    fn emitted(h: &TestHarness, kind: &str, text: &str) -> bool {
        h.events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .any(|event| {
                event["type"] == kind
                    && event["text"]
                        .as_str()
                        .is_some_and(|value| value.contains(text))
            })
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn todo_only_end_turn_follows_automatic_foreground_detach_until_final_usage() {
        let h = TestHarness::new();
        h.push_task(TASK, "fixture background");
        h.manager().submit_turn(
            h.app.clone(),
            request(&h, "auto-detach", "fixture background", true),
        );
        let phase = |name: &str| {
            h.events
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .iter()
                .any(|event| event["type"] == "task_phase" && event["phase"] == name)
        };
        until(|| phase("continuing")).await;
        assert_eq!(finish_count(&h), 0);
        release(&h, "");
        until(|| phase("background")).await;
        assert!(emitted(&h, "message_delta", "Tests still running"));
        assert_eq!(snapshot(&h).status, "running");
        assert_eq!(finish_count(&h), 0);
        release(&h, ".end");
        until(|| finish_count(&h) == 1).await;
        let task = snapshot(&h);
        assert_eq!(prompts(&h).len(), 1);
        assert_eq!(task.status, "review");
        assert_eq!(task.result, "Checking. Tests still running. Final result.");
        assert_eq!(task.steps.len(), 3);
        assert_eq!(task.steps[1].status, "completed");
        assert_eq!(task.steps[1].raw_output, Some(json!({"exitCode": 0})));
        assert_eq!(task.plan[1].status, "completed");
        assert_eq!(
            task.messages
                .iter()
                .filter(|m| m.role == "assistant")
                .count(),
            1
        );
        assert_eq!(
            task.messages.last().unwrap().steps.as_ref().unwrap().len(),
            3
        );
        h.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn initial_end_turn_waits_and_delivers_queued_followup_after_continuation() {
        let h = TestHarness::new();
        h.push_task(TASK, "fixture background");
        h.manager().submit_turn(
            h.app.clone(),
            request(&h, "background", "fixture background", true),
        );
        until(|| emitted(&h, "message_delta", "initial task text")).await;
        submit_appended(&h, "background", "appended_id", "fixture appended");
        release(&h, "");
        until(|| emitted(&h, "thought_delta", "resuming after background result")).await;
        assert_eq!(finish_count(&h), 0);
        assert_eq!(snapshot(&h).status, "running");
        assert_eq!(prompts(&h).len(), 1);

        release(&h, ".end");
        until(|| finish_count(&h) == 2).await;
        let task = snapshot(&h);
        assert_eq!(task.status, "review");
        let assistant: Vec<_> = task
            .messages
            .iter()
            .filter(|msg| msg.role == "assistant")
            .collect();
        assert_eq!(assistant.len(), 2);
        assert_eq!(
            assistant[0].content,
            "initial task text. background wrap-up: allow_once"
        );
        let background = assistant[0]
            .steps
            .as_ref()
            .unwrap()
            .iter()
            .find(|step| step.tool_call_id == "background_1")
            .unwrap();
        assert_eq!(background.status, "unreported");
        assert_eq!(background.title, "Starting background: fixture only");
        assert!(background.raw_output.is_none());
        assert_eq!(assistant[1].content, "reply to fixture appended");

        let log = prompts(&h);
        assert_eq!(log.len(), 2);
        assert_eq!(log[0]["sessionId"], log[1]["sessionId"]);
        assert_eq!(log[0]["framed"], true);
        assert_eq!(log[1]["framed"], false);
        assert!(log[0]["textBlocks"][0]
            .as_str()
            .unwrap()
            .contains("前台命令"));
        assert_eq!(
            log[0]["textBlocks"].as_array().unwrap().last().unwrap(),
            "fixture background"
        );
        release(&h, ".late");
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert_eq!(snapshot(&h).result, "reply to fixture appended");
        assert!(!emitted(&h, "message_delta", "unrelated late text"));
        assert_eq!(finish_count(&h), 2);
        h.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn busy_retries_only_once_after_the_same_session_boundary() {
        for mode in ["busy", "busy-twice"] {
            let h = TestHarness::new();
            h.push_task(TASK, "fixture base");
            h.run_turn(request(&h, mode, "fixture base", true)).await;
            submit_appended(&h, mode, "appended_id", "fixture appended");
            until(|| prompts(&h).len() == 2).await;
            assert_eq!(finish_count(&h), 1);
            submit_appended(&h, mode, "following_id", "fixture following");
            release(&h, "");
            let expected_turns = if mode == "busy" { 3 } else { 2 };
            until(|| finish_count(&h) == expected_turns).await;
            let log = prompts(&h);
            assert_eq!(log.len(), expected_turns + 1);
            assert!(log
                .iter()
                .all(|entry| entry["sessionId"] == log[0]["sessionId"]));
            assert_eq!(log[1]["text"], "fixture appended");
            assert_eq!(log[1]["textBlocks"], log[2]["textBlocks"]);
            assert!(!emitted(&h, "message_delta", "autonomous text"));
            let task = snapshot(&h);
            if mode == "busy" {
                assert_eq!(log[3]["text"], "fixture following");
                let assistant: Vec<_> = task
                    .messages
                    .iter()
                    .filter(|msg| msg.role == "assistant")
                    .collect();
                assert_eq!(assistant[1].content, "reply to fixture appended");
                assert_eq!(task.result, "reply to fixture following");
                assert_eq!(task.status, "review");
            } else {
                assert!(task.result.is_empty());
                assert_eq!(task.status, "error");
                assert_eq!(
                    task.undelivered_user_message_id.as_deref(),
                    Some("appended_id")
                );
                assert!(task.error.unwrap().contains("未送达"));
                assert!(task.messages.iter().any(|msg| msg.id == "following_id"));
                assert!(h
                    .manager()
                    .sessions
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .values()
                    .all(|session| {
                        session
                            .pending_turns
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .is_empty()
                    }));
            }
            h.shutdown().await;
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn reused_kimi_prompt_streams_before_the_prompt_response() {
        let h = TestHarness::new();
        h.push_task(TASK, "fixture base");
        h.run_turn(request(&h, "streaming", "fixture base", true))
            .await;
        submit_appended(&h, "streaming", "appended_id", "fixture appended");
        until(|| emitted(&h, "message_delta", "reply to fixture appended")).await;
        assert_eq!(finish_count(&h), 1);
        assert_eq!(snapshot(&h).status, "running");

        release(&h, "");
        until(|| emitted(&h, "message_delta", "more output")).await;
        assert_eq!(finish_count(&h), 1);

        release(&h, ".end");
        until(|| finish_count(&h) == 2).await;
        assert_eq!(
            snapshot(&h).result,
            "reply to fixture appended | more output"
        );
        assert_eq!(prompts(&h).len(), 2);
        h.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn late_busy_discards_provisional_stream_before_retry() {
        let h = TestHarness::new();
        h.push_task(TASK, "fixture base");
        h.run_turn(request(&h, "busy-late", "fixture base", true))
            .await;
        submit_appended(&h, "busy-late", "appended_id", "fixture appended");
        until(|| emitted(&h, "message_delta", "autonomous text before busy response")).await;
        release(&h, ".reject");
        until(|| {
            h.events
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .iter()
                .filter(|event| event["type"] == "turn_started")
                .count()
                == 3
        })
        .await;
        assert_eq!(finish_count(&h), 1);
        release(&h, "");
        until(|| finish_count(&h) == 2).await;
        assert_eq!(snapshot(&h).result, "reply to fixture appended");
        assert_eq!(prompts(&h).len(), 3);
        h.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn parallel_background_launches_need_two_independent_boundaries() {
        let h = TestHarness::new();
        h.push_task(TASK, "fixture background");
        h.manager().submit_turn(
            h.app.clone(),
            request(&h, "parallel", "fixture background", true),
        );
        release(&h, "");
        until(|| emitted(&h, "message_delta", "first worker returned")).await;
        assert_eq!(finish_count(&h), 0);
        assert_eq!(snapshot(&h).status, "running");

        release(&h, ".end");
        until(|| finish_count(&h) == 1).await;
        let task = snapshot(&h);
        assert_eq!(task.status, "review");
        assert_eq!(
            task.result,
            "initial task text. first worker returned. second worker returned."
        );
        assert_eq!(task.steps.len(), 2);
        assert!(task
            .steps
            .iter()
            .all(|step| step.status == "unreported" && step.raw_output.is_none()));
        h.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn non_normal_kimi_prompt_responses_are_not_review() {
        for (mode, status, stop_reason) in [
            ("max-tokens", "error", "error"),
            ("no-stop", "error", "error"),
            ("cancelled", "cancelled", "cancelled"),
            ("refusal", "error", "refusal"),
        ] {
            let h = TestHarness::new();
            h.push_task(TASK, "fixture base");
            h.run_turn(request(&h, mode, "fixture base", true)).await;
            let task = snapshot(&h);
            assert_eq!(task.status, status, "{mode}");
            assert_eq!(task.stop_reason.as_deref(), Some(stop_reason), "{mode}");
            assert_eq!(finish_count(&h), 1);
            h.shutdown().await;
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn background_failure_disconnect_and_cancel_are_not_review() {
        for (mode, expected) in [
            ("failed", "error"),
            ("disconnect", "error"),
            ("cancel", "cancelled"),
        ] {
            let h = TestHarness::new();
            h.push_task(TASK, "fixture background");
            let req = request(&h, mode, "fixture background", true);
            let target = req.target.clone();
            h.manager().submit_turn(h.app.clone(), req);
            until(|| emitted(&h, "message_delta", "initial task text")).await;
            if mode == "failed" {
                release(&h, "");
            } else if mode == "cancel" {
                h.manager().cancel_target(&h.app, &target).await;
            }
            until(|| finish_count(&h) == 1).await;
            let task = snapshot(&h);
            assert_eq!(task.status, expected, "{mode}: {:?}", task.error);
            assert_eq!(prompts(&h).len(), 1);
            if mode == "failed" {
                assert_eq!(task.steps[0].status, "failed");
                assert_eq!(
                    task.steps[0].raw_output,
                    Some(json!("fixture command failed"))
                );
            } else {
                assert_eq!(task.steps[0].status, "unreported");
            }
            h.shutdown().await;
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn kimi_bot_chat_waits_for_background_final_result() {
        let h = TestHarness::new();
        let mut req = request(&h, "background", "fixture background", true);
        req.target = AcpTarget {
            kind: "bot_chat".into(),
            id: "bot_forge".into(),
        };
        req.frame.as_mut().unwrap().mode = "chat";
        req.user_message_id = Some("kimi_bot_user".into());
        {
            let state = h.app.state();
            let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
            data.bot_chats
                .get_mut("bot_forge")
                .unwrap()
                .messages
                .push(user_message("kimi_bot_user", "fixture background"));
        }
        let mut acp_events = h.app.events.subscribe();
        let permission_manager = h.manager();
        let permission_app = h.app.clone();
        tokio::spawn(async move {
            while let Ok(event) = acp_events.recv().await {
                if event["type"] == "permission_request" {
                    permission_manager
                        .answer_permission(
                            &permission_app,
                            &AcpTarget {
                                kind: "bot_chat".into(),
                                id: "bot_forge".into(),
                            },
                            event["request"]["requestId"].as_str().unwrap(),
                            Some("allow_once".into()),
                        )
                        .await
                        .unwrap();
                    break;
                }
            }
        });
        h.manager().submit_turn(h.app.clone(), req);
        tokio::time::timeout(Duration::from_secs(5), async {
            while prompts(&h).is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "Kimi bot prompt missing: events={:?}, log={:?}",
                h.events.lock().unwrap_or_else(|error| error.into_inner()),
                read_request_log(&h)
            )
        });
        release(&h, "");
        tokio::time::sleep(Duration::from_millis(80)).await;
        release(&h, ".end");
        tokio::time::timeout(Duration::from_secs(5), async {
            while finish_count(&h) != 1 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "Kimi bot turn did not finish: events={:?}, log={:?}",
                h.events.lock().unwrap_or_else(|error| error.into_inner()),
                read_request_log(&h)
            )
        });
        {
            let state = h.app.state();
            let data = state.data.lock().unwrap_or_else(|error| error.into_inner());
            let thread = data.bot_chats.get("bot_forge").unwrap();
            let assistant = thread.messages.last().unwrap();
            assert_eq!(assistant.status.as_deref(), Some("done"));
            assert_eq!(
                assistant.content,
                "initial task text. background wrap-up: allow_once"
            );
            assert!(assistant.steps.is_none());
            assert!(assistant.reasoning.is_none());
            assert!(thread
                .meta
                .as_ref()
                .is_none_or(|meta| meta.binding.is_none()));
        }
        assert!(!emitted(&h, "message_delta", "initial task text"));
        let session = h
            .manager()
            .sessions
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get("bot_chat:bot_forge")
            .cloned()
            .unwrap();
        assert!(session
            .live
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .is_none());
        h.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn plain_kimi_and_non_kimi_prompts_finish_normally() {
        for (mode, kimi) in [("plain", true), ("background", false)] {
            let h = TestHarness::new();
            h.push_task(TASK, "fixture background");
            h.run_turn(request(&h, mode, "fixture background", kimi))
                .await;
            assert_eq!(snapshot(&h).status, "review");
            assert_eq!(finish_count(&h), 1);
            let log = prompts(&h);
            let frame = log[0]["textBlocks"][0].as_str().unwrap();
            assert_eq!(frame.contains("前台命令"), kimi);
            if kimi {
                release(&h, ".late");
                tokio::time::sleep(Duration::from_millis(120)).await;
                assert_eq!(snapshot(&h).result, "reply to fixture background");
            }
            h.shutdown().await;
        }
    }
}

#[test]
fn bot_frame_requires_task_monitoring_and_recovery_after_limits_or_network_errors() {
    for mode in ["task", "chat"] {
        let frame = FrameInfo {
            bot_name: "Forge".into(),
            bot_role: "前端工程".into(),
            project_path: "/tmp/project".into(),
            protocol: "遵循 AGENTS.md".into(),
            mode,
        };
        let text = crate::acp::frame_text(&frame, mode == "task");
        assert!(text.contains("create_task"));
        assert!(text.contains("定时调用 list_tasks/get_task"));
        assert!(text.contains("其他未完成任务"));
        assert!(text.contains("ask_bot"));
        assert!(text.contains("并发限额"));
        assert!(text.contains("额度限额"));
        assert!(text.contains("网络错误"));
        assert!(text.contains("重试"));
        assert!(text.contains("重复新建任务"));
    }
}
