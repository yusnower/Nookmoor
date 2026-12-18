use crate::acp::{AcpManager, FrameInfo, TurnRequest};
use crate::models::*;
use crate::store;
use crate::AppState;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri::{Listener, Manager};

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
        env: vec![EnvVar { key: "NOOKMOOR_TEST_WATCHDOG".into(), value: "1".into() }],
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

fn test_data(project_dir: &PathBuf, profile: AgentProfile) -> AppData {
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
        created_at: now.clone(),
        updated_at: now.clone(),
    };
    let mut bot_chats = HashMap::new();
    bot_chats.insert(
        "bot_forge".to_string(),
        BotChatThread { messages: vec![], meta: None, updated_at: now.clone() },
    );
    AppData {
        schema_version: 1,
        bots: vec![bot],
        tasks: vec![],
        conversations: vec![],
        bot_chats,
        profiles: vec![profile],
        settings: Settings { default_model_id: Some(TEST_AGENT_PROFILE_ID.into()), notifications: true, auto_open_task_detail: false, profiles_revision: store::PROFILES_REVISION },
        profile_quotas: HashMap::new(),
        meta: AppMeta::default(),
    }
}

struct TestHarness {
    base: PathBuf,
    app: tauri::App<tauri::test::MockRuntime>,
    data_dir: PathBuf,
    project_dir: PathBuf,
    agent_path: PathBuf,
    events: Arc<Mutex<Vec<Value>>>,
}

impl TestHarness {
    fn new() -> Self {
        let (base, data_dir, project_dir, agent_path) = test_workspace();
        let profile = test_agent_profile(&agent_path);
        let workspace_dir = store::create_workspace_dir(&data_dir);
        let data = test_data(&project_dir, profile);
        store::save_data(&data_dir, &data).unwrap();

        let app = mock_builder().build(mock_context(noop_assets())).expect("mock tauri app");
        let codex_adapter_path = store::ensure_codex_adapter(&data_dir).unwrap();
        app.manage(AppState {
            data: Mutex::new(data),
            data_dir: data_dir.clone(),
            workspace_dir,
            codex_adapter_path,
            acp: AcpManager::new(),
        });

        let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        app.listen("acp-event", move |event| {
            if let Ok(value) = serde_json::from_str::<Value>(event.payload()) {
                sink.lock().unwrap().push(value);
            }
        });

        Self { base, app, data_dir, project_dir, agent_path, events }
    }

    fn manager(&self) -> AcpManager {
        self.app.state::<AppState>().acp.clone()
    }

    async fn run_turn(&self, request: TurnRequest) {
        let target = request.target.key();
        let manager = self.manager();
        let turn = manager.run_turn(self.app.handle().clone(), request);
        tokio::time::timeout(Duration::from_secs(20), turn)
            .await
            .unwrap_or_else(|_| panic!("fixture turn timed out for {target}"));
    }

    // Reusable sessions keep Node alive between turns. Windows reads child pipes
    // on Tokio's blocking pool, which runtime shutdown must join. Reap all
    // children before the per-test runtime starts shutting down.
    async fn shutdown(&self) {
        let manager = self.manager();
        let targets: Vec<_> = manager.sessions.lock().unwrap().values()
            .map(|session| session.target.clone()).collect();
        for target in targets {
            tokio::time::timeout(Duration::from_secs(5), manager.drop_session(&target))
                .await
                .unwrap_or_else(|_| panic!("fixture shutdown timed out for {}", target.key()));
        }
    }

    fn task_request(&self, task_id: &str, prompt: &str) -> TurnRequest {
        let state = self.app.state::<AppState>();
        let data = state.data.lock().unwrap();
        let bot = data.bots.first().unwrap().clone();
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
            target: AcpTarget { kind: "task".into(), id: task_id.to_string() },
            profile,
            cwd: self.project_dir.clone(),
            user_text: prompt.to_string(),
            attachments: vec![],
            frame: Some(frame),
            meta_prefs: None,
            config_overrides: HashMap::new(),
            message_id: format!("assistant_{task_id}"),
            started_at: store::now_iso(),
        }
    }

    fn bot_chat_request(&self, bot_id: &str, prompt: &str) -> TurnRequest {
        let state = self.app.state::<AppState>();
        let data = state.data.lock().unwrap();
        let bot = data.bots.iter().find(|b| b.id == bot_id).unwrap().clone();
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
            target: AcpTarget { kind: "bot_chat".into(), id: bot_id.to_string() },
            profile,
            cwd: self.project_dir.clone(),
            user_text: prompt.to_string(),
            attachments: vec![],
            frame: Some(frame),
            meta_prefs: None,
            config_overrides: HashMap::new(),
            message_id: format!("assistant_{bot_id}"),
            started_at: store::now_iso(),
        }
    }

    fn push_task(&self, task_id: &str, prompt: &str) {
        let state = self.app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
        let now = store::now_iso();
        data.tasks.push(Task {
            id: task_id.into(),
            bot_id: "bot_forge".into(),
            title: store::make_title(prompt, "任务"),
            prompt: prompt.into(),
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
        });
    }

    fn wait_for_event<F: Fn(&Value) -> bool>(&self, predicate: F, timeout_ms: u64) -> Option<Value> {
        let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms);
        while std::time::Instant::now() < deadline {
            {
                let events = self.events.lock().unwrap();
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
                let Ok(slot) = session.live.try_lock() else { continue };
                let Some(live) = slot.as_ref() else { continue };
                let Ok(mut child) = live.child.try_lock() else { continue };
                let _ = child.start_kill();
            }
        }
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fixture_drop_terminates_a_session_even_with_live_readers() {
    let harness = TestHarness::new();
    let request = harness.bot_chat_request("bot_forge", "你好");
    let key = request.target.key();
    harness.run_turn(request).await;
    let manager = harness.manager();
    let session = manager.sessions.lock().unwrap()[&key].clone();
    let live = session.live.lock().unwrap().clone().expect("open fixture session");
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
    let mut cmd = crate::acp::build_agent_command(&profile, &base, &adapter).unwrap();
    let mut child = cmd.spawn().unwrap();
    tokio::time::timeout(Duration::from_secs(5), child.wait())
        .await
        .expect("env probe timeout")
        .unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "1");

    // Explicit profile env overrides the default.
    profile.env = vec![EnvVar { key: "NO_BROWSER".into(), value: "0".into() }];
    let adapter = store::ensure_codex_adapter(&base).unwrap();
    let mut cmd = crate::acp::build_agent_command(&profile, &base, &adapter).unwrap();
    let mut child = cmd.spawn().unwrap();
    tokio::time::timeout(Duration::from_secs(5), child.wait())
        .await
        .expect("env probe timeout")
        .unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "0");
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
    assert_eq!(crate::acp::pick_auto_approve_option(&codex).unwrap().0, "acceptForSession");

    let once = json!([
        {"optionId": "reject_once", "name": "拒绝", "kind": "reject_once"},
        {"optionId": "allow_once", "name": "允许一次", "kind": "allow_once"}
    ]);
    assert_eq!(crate::acp::pick_auto_approve_option(&once).unwrap().0, "allow_once");
    assert!(crate::acp::pick_auto_approve_option(&json!([{"optionId": "reject_once", "kind": "reject_once"}]))
        .is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn demo_agent_task_flow_auto_approves_permission_and_config() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let prompt = "修复登录页按钮遮挡问题，并补上加载状态";
    harness.push_task("task_1", prompt);

    let app_handle = harness.app.handle().clone();
    let runner = {
        let manager = manager.clone();
        let req = harness.task_request("task_1", prompt);
        tokio::spawn(async move {
            manager.run_turn(app_handle, req).await;
        })
    };

    // Task panel auto-approves write/command permissions without asking the user.
    tokio::time::timeout(Duration::from_secs(12), runner).await.expect("turn timeout").unwrap();

    let finished = harness
        .events
        .lock()
        .unwrap()
        .iter()
        .find(|e| e.get("type").and_then(|v| v.as_str()) == Some("turn_finished"))
        .cloned()
        .expect("turn_finished event");
    assert_eq!(finished["stopReason"], "end_turn");
    assert!(finished["error"].is_null() || finished["error"] == Value::Null);

    let events = harness.events.lock().unwrap().clone();
    let types: Vec<&str> = events.iter().filter_map(|e| e["type"].as_str()).collect();
    for expected in ["turn_started", "session_ready", "plan", "tool_call", "message_delta"] {
        assert!(types.contains(&expected), "missing event {expected}: {types:?}");
    }
    assert!(!types.contains(&"permission_request"), "tasks must not surface permission prompts: {types:?}");
    assert!(
        !types.contains(&"permission_resolved"),
        "auto-approved task permissions should stay internal: {types:?}"
    );

    let ready = events.iter().find(|e| e["type"] == "session_ready").unwrap();
    assert!(ready["meta"]["configOptions"].is_array(), "session_ready should include configOptions: {ready}");
    assert_eq!(ready["meta"]["configOptions"][0]["currentValue"], "demo-2.5");

    // Persisted task snapshot
    let state = harness.app.state::<AppState>();
    let data = state.data.lock().unwrap().clone();
    let task = data.tasks.iter().find(|t| t.id == "task_1").unwrap();
    assert_eq!(task.status, "review");
    assert!(task.result.contains("已完成任务"), "unexpected result: {}", task.result);
    assert!(task.steps.len() >= 4, "expected >= 4 tool steps, got {}", task.steps.len());
    assert_eq!(task.permission_history.len(), 1);
    let auto_decision = task.permission_history[0].decision.as_ref().unwrap();
    assert_eq!(auto_decision["optionId"], "allow_always");
    assert_eq!(auto_decision["optionName"], "本次会话内允许");
    assert_eq!(auto_decision["cancelled"], false);
    assert!(task.pending_permission.is_none());
    assert!(task.session_id.is_some());
    assert!(task.meta.as_ref().unwrap().config_options.is_some());
    assert!(task.duration_ms.unwrap() > 500);
    assert_eq!(task.messages.len(), 2, "task messages should keep user + assistant turns");
    assert_eq!(task.messages[0].role, "user");
    assert_eq!(task.messages[1].role, "assistant");
    assert_eq!(task.messages[1].status.as_deref(), Some("done"));
    assert!(task.messages[1].content.contains("已完成任务"));
    let quota = data.profile_quotas.get(TEST_AGENT_PROFILE_ID).expect("quota update persisted");
    assert_eq!(quota.pools[0].meters.len(), 2);
    assert_eq!(quota.pools[0].meters[0].label.as_deref(), Some("5-hour limit"));
    assert_eq!(quota.pools[0].meters[0].used_percent, Some(42.0));

    // Live config change on the kept-alive session
    harness.events.lock().unwrap().clear();
    manager
        .set_config_option(
            &harness.app.handle().clone(),
            &AcpTarget { kind: "task".into(), id: "task_1".into() },
            "model",
            json!("demo-2.5-pro"),
        )
        .await
        .expect("set config option");
    let config_event = harness
        .events
        .lock()
        .unwrap()
        .iter()
        .find(|e| e["type"] == "config_update")
        .cloned()
        .expect("config_update event");
    assert_eq!(config_event["meta"]["configOptions"][0]["currentValue"], "demo-2.5-pro");

    // A follow-up turn on the same target reuses the live session and keeps the chosen model.
    // It must not repeat the context frame: the fixture only falls back to its plain chat reply
    // when the prompt has no `[Nookmoor Bot 执行上下文]` frame.
    harness.events.lock().unwrap().clear();
    let prompt2 = "结合访谈记录，梳理这个项目最核心的用户痛点";
    {
        let state = harness.app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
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
        let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
        let task = data.tasks.iter().find(|t| t.id == "task_1").unwrap();
        assert_eq!(task.status, "review");
        assert!(task.result.contains("访谈"), "unexpected result: {}", task.result);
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
        assert_eq!(task.meta.as_ref().unwrap().config_options.as_ref().unwrap()[0]["currentValue"], "demo-2.5-pro");
        assert_eq!(task.messages.len(), 4, "follow-up should append another user + assistant pair");
        assert_eq!(task.messages[2].role, "user");
        assert_eq!(task.messages[3].role, "assistant");
        assert!(task.messages[3].content.contains("访谈"));
        assert_eq!(task.meta.as_ref().unwrap().profile_id.as_deref(), Some(TEST_AGENT_PROFILE_ID));
    }
    // The follow-up did not go through the write flow, so no new permission should have been requested.
    assert!(!harness
        .events
        .lock()
        .unwrap()
        .iter()
        .any(|e| e["type"] == "permission_request"));

    // After the live session is gone, the next turn starts a brand-new ACP session and must carry
    // the bot context frame again.
    let live_target = AcpTarget { kind: "task".into(), id: "task_1".into() };
    manager.drop_session(&live_target).await;
    harness.events.lock().unwrap().clear();
    let prompt3 = "再结合访谈记录分析核心痛点";
    {
        let state = harness.app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
        let now = store::now_iso();
        let task = data.tasks.iter_mut().find(|t| t.id == "task_1").unwrap();
        task.status = "queued".into();
        task.messages.push(ChatMessage {
            id: "task_1_user_3".into(),
            role: "user".into(),
            content: prompt3.into(),
            created_at: now,
            ..Default::default()
        });
    }
    let req3 = harness.task_request("task_1", prompt3);
    harness.run_turn(req3).await;
    {
        let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
        let task = data.tasks.iter().find(|t| t.id == "task_1").unwrap();
        assert_eq!(task.status, "review");
        assert!(
            task.result.contains("## 访谈痛点摘要"),
            "new ACP session should receive the context frame again: {}",
            task.result
        );
        assert_eq!(task.messages.len(), 6);
    }

    drop(data);
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn demo_agent_bot_chat_follow_up_omits_frame() {
    let harness = TestHarness::new();

    let first = harness.bot_chat_request("bot_forge", "这个项目的结构是什么？");
    harness.run_turn(first).await;
    {
        let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
        let thread = data.bot_chats.get("bot_forge").expect("bot chat thread");
        let assistant = thread.messages.iter().rev().find(|m| m.role == "assistant").expect("assistant reply");
        assert_eq!(assistant.status.as_deref(), Some("done"));
        assert!(
            assistant.content.contains("双区结构"),
            "first bot chat turn should carry the context frame: {}",
            assistant.content
        );
    }

    let follow_up = harness.bot_chat_request("bot_forge", "再看看这个项目的目录结构");
    harness.run_turn(follow_up).await;
    {
        let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
        let thread = data.bot_chats.get("bot_forge").expect("bot chat thread");
        let assistant = thread.messages.iter().rev().find(|m| m.role == "assistant").expect("assistant reply");
        assert_eq!(assistant.status.as_deref(), Some("done"));
        assert!(
            assistant.content.contains("关于「"),
            "follow-up in a live bot chat should omit the context frame: {}",
            assistant.content
        );
        assert!(
            !assistant.content.contains("双区结构"),
            "follow-up repeated the context frame: {}",
            assistant.content
        );
    }

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn complete_task_stops_active_run_and_keeps_manual_completion() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let prompt = "修复首页按钮样式问题";
    harness.push_task("task_manual", prompt);

    let app_handle = harness.app.handle().clone();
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

    let handle = harness.app.handle().clone();
    let snapshot = {
        let state = harness.app.state::<AppState>();
        crate::commands::complete_task_impl(&handle, &state, "task_manual".into())
            .await
            .expect("complete_task")
    };
    let task = snapshot.tasks.iter().find(|t| t.id == "task_manual").unwrap();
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
        let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
        let task = data.tasks.iter().find(|t| t.id == "task_manual").unwrap();
        assert_eq!(task.status, "done");
        assert_eq!(task.stop_reason.as_deref(), Some("manual"));
        assert_eq!(task.result, "已直接完成。");
        assert_eq!(task.messages.len(), 2, "late turn result must not overwrite manual completion");
    }
    let events = harness.events.lock().unwrap().clone();
    let finished = events.iter().rev().find(|e| e["type"] == "turn_finished").expect("turn_finished");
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

    let handle = harness.app.handle().clone();
    let snapshot = {
        let state = harness.app.state::<AppState>();
        crate::commands::complete_task_impl(&handle, &state, "task_queued_manual".into())
            .await
            .expect("complete_task")
    };
    let task = snapshot.tasks.iter().find(|t| t.id == "task_queued_manual").unwrap();
    assert_eq!(task.status, "done");
    assert_eq!(task.stop_reason.as_deref(), Some("manual"));
    assert_eq!(task.messages.len(), 2);

    harness.events.lock().unwrap().clear();
    harness.run_turn(harness.task_request("task_queued_manual", prompt)).await;
    assert!(
        harness.events.lock().unwrap().is_empty(),
        "a turn that has not started must be skipped after manual completion"
    );
    let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
    let task = data.tasks.iter().find(|t| t.id == "task_queued_manual").unwrap();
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
    req.config_overrides.insert("model".into(), json!("demo-2.5-pro"));
    req.config_overrides.insert("thought_level".into(), json!("high"));
    let app_handle = harness.app.handle().clone();
    let manager_for_turn = manager.clone();
    let runner = tokio::spawn(async move {
        manager_for_turn.run_turn(app_handle, req).await;
    });
    tokio::time::timeout(Duration::from_secs(12), runner).await.expect("turn timeout").unwrap();

    let events = harness.events.lock().unwrap().clone();
    let ready = events.iter().find(|e| e["type"] == "session_ready").expect("session_ready");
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

    let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
    let task = data.tasks.iter().find(|t| t.id == "task_override").unwrap();
    assert_eq!(task.status, "review");
    assert_eq!(task.messages.len(), 2);
    assert_eq!(task.messages[1].model_name.as_deref(), Some("Nookmoor Demo 2.5 Pro"));
    assert_eq!(task.meta.as_ref().unwrap().profile_id.as_deref(), Some(TEST_AGENT_PROFILE_ID));
    assert_eq!(task.meta.as_ref().unwrap().config_values.as_ref().unwrap()["thought_level"], json!("high"));
    let profile = data.profiles.iter().find(|p| p.id == TEST_AGENT_PROFILE_ID).unwrap();
    assert!(profile.cached_meta.as_ref().unwrap().config_options.is_some());

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn global_chat_streams_and_keeps_permission_history() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let now = store::now_iso();
    {
        let state = harness.app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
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
    harness.events.lock().unwrap().clear();

    let target = AcpTarget { kind: "conversation".into(), id: "conv_1".into() };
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
    };
    let app_handle = harness.app.handle().clone();
    let runner = {
        let manager = manager.clone();
        tokio::spawn(async move {
            manager.run_turn(app_handle, req).await;
        })
    };

    let permission = harness
        .wait_for_event(|e| e["type"] == "permission_request" && e["target"]["kind"] == "conversation", 8000)
        .expect("permission_request for conversation");
    let request_id = permission["request"]["requestId"].as_str().unwrap().to_string();
    manager
        .answer_permission(&harness.app.handle().clone(), &target, &request_id, Some("allow_once".into()))
        .await
        .expect("answer permission");
    tokio::time::timeout(Duration::from_secs(12), runner).await.expect("turn timeout").unwrap();

    let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
    let conv = data.conversations.iter().find(|c| c.id == "conv_1").unwrap();
    assert_eq!(conv.messages.len(), 2);
    let assistant = &conv.messages[1];
    assert_eq!(assistant.role, "assistant");
    assert_eq!(assistant.status.as_deref(), Some("done"));
    assert!(assistant.content.contains("已完成任务"));
    assert_eq!(assistant.permission_history.as_ref().unwrap().len(), 1);
    assert_eq!(
        assistant.permission_history.as_ref().unwrap()[0].decision.as_ref().unwrap()["optionId"],
        "allow_once"
    );
    assert_eq!(assistant.steps.as_ref().unwrap().len(), 4);
    assert!(assistant.model_name.is_some());
    assert!(conv.meta.as_ref().unwrap().config_options.is_some());

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn quota_status_fetches_pools_and_refreshes_profile_cache() {
    let harness = TestHarness::new();
    let handle = harness.app.handle().clone();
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

    let state = harness.app.state::<AppState>();
    let mut data = state.data.lock().unwrap();
    crate::commands::cache_profile_quota(&mut data, TEST_AGENT_PROFILE_ID, pools);
    let cached = data.profile_quotas.get(TEST_AGENT_PROFILE_ID).expect("cached quota");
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
        let state = harness.app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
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
    harness.events.lock().unwrap().clear();

    let target = AcpTarget { kind: "conversation".into(), id: "conv_cancel".into() };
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
    };
    let app_handle = harness.app.handle().clone();
    let runner = {
        let manager = manager.clone();
        tokio::spawn(async move {
            manager.run_turn(app_handle, req).await;
        })
    };

    harness
        .wait_for_event(|e| e["type"] == "permission_request" && e["target"]["kind"] == "conversation", 8000)
        .expect("permission_request event");
    manager.cancel_target(&harness.app.handle().clone(), &target).await;

    tokio::time::timeout(Duration::from_secs(8), runner).await.expect("cancel timeout").unwrap();

    let events = harness.events.lock().unwrap().clone();
    let resolved = events.iter().find(|e| e["type"] == "permission_resolved").expect("permission_resolved");
    assert_eq!(resolved["cancelled"], true);
    let finished = events.iter().find(|e| e["type"] == "turn_finished").expect("turn_finished");
    assert_eq!(finished["stopReason"], "cancelled");
    assert_eq!(finished["cancelled"], true);

    {
        let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
        let conv = data.conversations.iter().find(|c| c.id == "conv_cancel").unwrap();
        let assistant = conv.messages.last().unwrap();
        assert_eq!(assistant.role, "assistant");
        assert_eq!(assistant.status.as_deref(), Some("cancelled"));
        let perms = assistant.permission_history.as_ref().expect("permission history");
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
    app: tauri::App<tauri::test::MockRuntime>,
    base: PathBuf,
    workspace: PathBuf,
    events: Arc<Mutex<Vec<Value>>>,
}

impl RealAgentHarness {
    fn new(profile: AgentProfile, conversation_id: &str) -> Self {
        let base = std::env::temp_dir().join(format!("nookmoor-real-acp-test-{}", uuid::Uuid::new_v4()));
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
            settings: Settings { default_model_id: Some(profile.id.clone()), notifications: true, auto_open_task_detail: false, profiles_revision: store::PROFILES_REVISION },
            profile_quotas: HashMap::new(),
            meta: AppMeta::default(),
        };
        data.schema_version = 1;

        let app = mock_builder().build(mock_context(noop_assets())).expect("mock tauri app");
        let data_dir = base.join("data");
        let codex_adapter_path = store::ensure_codex_adapter(&data_dir).unwrap();
        app.manage(AppState {
            data: Mutex::new(data),
            data_dir,
            workspace_dir: workspace.clone(),
            codex_adapter_path,
            acp: AcpManager::new(),
        });
        let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        app.listen("acp-event", move |event| {
            if let Ok(value) = serde_json::from_str::<Value>(event.payload()) {
                sink.lock().unwrap().push(value);
            }
        });
        Self { app, base, workspace, events }
    }

    async fn run_smoke(&self, profile: AgentProfile, conversation_id: &str) {
        let handle = self.app.handle().clone();
        let test_result = crate::acp::test_profile(&handle, &profile).await;
        assert!(test_result.ok, "handshake failed: {}", serde_json::to_string(&test_result).unwrap());
        println!("[{}] handshake: {}", profile.name, serde_json::to_string(&test_result).unwrap());

        let profile_meta = crate::acp::fetch_profile_meta(&handle, &profile)
            .await
            .expect("profile meta for model picker");
        println!("[{}] profile_meta: {}", profile.name, serde_json::to_string(&profile_meta).unwrap());
        assert!(profile_meta.config_options.is_some(), "profile meta should include configOptions");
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
                            nested.iter().filter_map(|o| o.get("value").and_then(|v| v.as_str())).collect::<Vec<_>>()
                        } else {
                            entry.get("value").and_then(|v| v.as_str()).into_iter().collect::<Vec<_>>()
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
            println!("[{}] weight override: {}={}", profile.name, weight_id, weight_value);
            config_overrides.insert(weight_id, json!(weight_value));
        }

        let manager = self.app.state::<AppState>().acp.clone();
        let req = TurnRequest {
            target: AcpTarget { kind: "conversation".into(), id: conversation_id.into() },
            profile: profile.clone(),
            cwd: self.workspace.clone(),
            user_text: "只回复两个字：好的".into(),
            attachments: vec![],
            frame: None,
            meta_prefs: None,
            config_overrides,
            message_id: "assistant_real".into(),
            started_at: store::now_iso(),
        };
        manager.run_turn(handle, req).await;

        let events = self.events.lock().unwrap().clone();
        let finished = events
            .iter()
            .rev()
            .find(|e| e["type"] == "turn_finished")
            .cloned()
            .expect("turn_finished event");
        println!("[{}] turn_finished: {}", profile.name, serde_json::to_string(&finished).unwrap());
        assert_eq!(finished["stopReason"], "end_turn", "turn failed for {}: {}", profile.name, finished);

        let data = self.app.state::<AppState>().data.lock().unwrap().clone();
        let conv = data.conversations.iter().find(|c| c.id == conversation_id).unwrap();
        let assistant = conv.messages.iter().rev().find(|m| m.role == "assistant").expect("assistant message");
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
#[ignore = "requires local opencode CLI and network"]
async fn real_opencode_handshake_and_prompt() {
    let harness = RealAgentHarness::new(real_opencode_profile(), "conv_real_opencode");
    harness.run_smoke(real_opencode_profile(), "conv_real_opencode").await;
    let _ = std::fs::remove_dir_all(&harness.base);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires local codex CLI/login + built-in adapter and network (set NOOKMOOR_CODEX_PROXY if needed)"]
async fn real_codex_handshake_and_prompt() {
    let harness = RealAgentHarness::new(real_codex_profile(), "conv_real_codex");
    harness.run_smoke(real_codex_profile(), "conv_real_codex").await;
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
    assert_eq!(kind("/Users/demo/.kimi-code/bin/kimi"), NativeAgentKind::Kimi);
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
    let mut protocol = "执行规范：\n3. 执行任务时直接推进，遇到写入或高风险操作先请求授权；\n4. 结束".to_string();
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
        let handle = harness.app.handle().clone();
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
    let handle = harness.app.handle().clone();
    let prompt = "帮我修复一个小问题：登录页按钮被遮挡了";
    harness.push_task("task_steer", prompt);

    let mut first = harness.task_request("task_steer", prompt);
    first.profile.env.push(EnvVar { key: "NOOKMOOR_DEMO_STEERING".into(), value: "1".into() });
    harness.events.lock().unwrap().clear();
    manager.submit_turn(handle.clone(), first);

    // Wait until the first turn is streaming and its prompt is active.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let events = harness.events.lock().unwrap().clone();
        let ready = events.iter().any(|e| e["type"] == "session_ready");
        let delta = events.iter().any(|e| e["type"] == "message_delta");
        if ready && delta {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "first turn did not start streaming");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // Append the user's follow-up while the first turn is still running.
    {
        let state = harness.app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
        let task = data.tasks.iter_mut().find(|t| t.id == "task_steer").unwrap();
        task.messages.push(ChatMessage {
            id: "user_followup".into(),
            role: "user".into(),
            content: "再补充一下：注意暗色模式".into(),
            created_at: store::now_iso(),
            ..Default::default()
        });
    }
    let mut followup = harness.task_request("task_steer", "再补充一下：注意暗色模式");
    followup.profile.env.push(EnvVar { key: "NOOKMOOR_DEMO_STEERING".into(), value: "1".into() });
    followup.message_id = "assistant_followup".into();
    manager.submit_turn(handle.clone(), followup);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(12);
    loop {
        let events = harness.events.lock().unwrap().clone();
        if events.iter().any(|e| e["type"] == "turn_finished") {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "steered turn did not finish");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(120)).await;

    let events = harness.events.lock().unwrap().clone();
    let started_count = events.iter().filter(|e| e["type"] == "turn_started").count();
    let finished_count = events.iter().filter(|e| e["type"] == "turn_finished").count();
    assert_eq!(started_count, 1, "steering should not start a second turn: {events:?}");
    assert_eq!(finished_count, 1, "steering should finish within the same turn: {events:?}");

    let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
    let task = data.tasks.iter().find(|t| t.id == "task_steer").unwrap();
    assert_eq!(task.status, "review");
    assert_eq!(task.messages.iter().filter(|m| m.role == "user").count(), 2);
    let assistants: Vec<&ChatMessage> = task.messages.iter().filter(|m| m.role == "assistant").collect();
    assert_eq!(assistants.len(), 1, "steering keeps a single assistant reply for the active turn");
    assert!(assistants[0].content.contains("收到追加：再补充一下：注意暗色模式"));
    assert!(assistants[0].content.contains("已完成任务"));

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn follow_up_while_running_queues_when_agent_does_not_support_steering() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.handle().clone();
    let prompt = "帮我修复一个小问题：登录页按钮被遮挡了";
    harness.push_task("task_queue_followup", prompt);

    let first = harness.task_request("task_queue_followup", prompt);
    harness.events.lock().unwrap().clear();
    manager.submit_turn(handle.clone(), first);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let events = harness.events.lock().unwrap().clone();
        if events.iter().any(|e| e["type"] == "message_delta") {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "first turn did not start streaming");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    {
        let state = harness.app.state::<AppState>();
        let mut data = state.data.lock().unwrap();
        let task = data.tasks.iter_mut().find(|t| t.id == "task_queue_followup").unwrap();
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
        let events = harness.events.lock().unwrap().clone();
        let finished = events.iter().filter(|e| e["type"] == "turn_finished").count();
        if finished >= 2 {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "queued follow-up turn did not finish");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let events = harness.events.lock().unwrap().clone();
    assert_eq!(events.iter().filter(|e| e["type"] == "turn_started").count(), 2);
    assert_eq!(events.iter().filter(|e| e["type"] == "turn_finished").count(), 2);

    let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
    let task = data.tasks.iter().find(|t| t.id == "task_queue_followup").unwrap();
    assert_eq!(task.status, "review");
    assert_eq!(task.messages.iter().filter(|m| m.role == "user").count(), 2);
    let assistants: Vec<&ChatMessage> = task.messages.iter().filter(|m| m.role == "assistant").collect();
    assert_eq!(assistants.len(), 2, "queued follow-up runs as its own automatic turn");
    assert!(assistants[1].content.contains("补充加载状态"));

    harness.shutdown().await;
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
    let handle = harness.app.handle().clone();
    let prompt = "梳理项目资料";
    harness.push_task("task_limit_1", prompt);
    harness.push_task("task_limit_2", prompt);

    let mut first = harness.task_request("task_limit_1", prompt);
    first.profile.max_concurrent = 1;
    let mut second = harness.task_request("task_limit_2", prompt);
    second.profile.max_concurrent = 1;
    harness.events.lock().unwrap().clear();

    manager.submit_turn(handle.clone(), first);
    manager.submit_turn(handle.clone(), second);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let events = harness.events.lock().unwrap().clone();
        if events.iter().filter(|e| e["type"] == "turn_finished").count() >= 2 {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "queued turns did not finish");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let events = harness.events.lock().unwrap().clone();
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

    let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
    for id in ["task_limit_1", "task_limit_2"] {
        let task = data.tasks.iter().find(|t| t.id == id).unwrap();
        assert_eq!(task.status, "review");
    }

    harness.shutdown().await;
}

#[test]
fn clean_generated_title_normalizes_agent_output() {
    use crate::acp::clean_generated_title;
    assert_eq!(clean_generated_title("「修复移动端导航闪烁」").as_deref(), Some("修复移动端导航闪烁"));
    assert_eq!(clean_generated_title("标题：整理用户访谈痛点。").as_deref(), Some("整理用户访谈痛点"));
    assert_eq!(clean_generated_title("```\n首页重构\n```").as_deref(), Some("首页重构"));
    assert_eq!(clean_generated_title("{\"title\": \"优化登录流程\"}").as_deref(), Some("优化登录流程"));
    assert_eq!(clean_generated_title("   \n  "), None);
    let long = clean_generated_title("这是一段非常非常非常非常非常非常非常长的标题内容超过了二十四个字应该被截断");
    assert!(long.unwrap().ends_with('…'));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn task_title_is_generated_with_agent() {
    let harness = TestHarness::new();
    let profile = test_agent_profile(&harness.agent_path);
    let title = crate::acp::generate_task_title(
        &profile,
        &harness.project_dir,
        &harness.data_dir,
        "修复登录页在移动端的按钮遮挡问题，并补上加载状态",
    )
    .await
    .expect("generated title");
    assert_eq!(title, "修复移动端登录页问题");
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn child_agents_are_tracked_emitted_and_persisted() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.handle().clone();
    let prompt = "梳理用户访谈里的核心痛点";
    harness.push_task("task_children", prompt);
    let mut req = harness.task_request("task_children", prompt);
    req.profile.env.push(EnvVar { key: "NOOKMOOR_DEMO_SUBAGENTS".into(), value: "1".into() });
    harness.events.lock().unwrap().clear();

    manager.submit_turn(handle, req);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let events = harness.events.lock().unwrap().clone();
        if events.iter().any(|e| e["type"] == "turn_finished") {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "turn with child agents did not finish");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let events = harness.events.lock().unwrap().clone();
    let child_events: Vec<&Value> = events
        .iter()
        .filter(|e| e["type"] == "subagents")
        .collect();
    assert!(!child_events.is_empty(), "expected subagents events");
    let last_snapshot = child_events.last().unwrap()["subagents"].as_array().unwrap();
    assert_eq!(last_snapshot.len(), 4, "expected four child ACPs: {last_snapshot:?}");
    for child in last_snapshot {
        assert_eq!(child["status"], "done", "child should be finished: {child}");
    }

    let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
    let task = data.tasks.iter().find(|t| t.id == "task_children").unwrap();
    assert_eq!(task.status, "review");
    assert_eq!(task.subagents.len(), 4);
    let by_id = |id: &str| task.subagents.iter().find(|c| c.id == id).unwrap();
    assert_eq!(by_id("child_1").name, "代码检索");
    assert!(by_id("child_1").logs.iter().any(|l| l.contains("读取 Login.tsx")));
    assert_eq!(by_id("child_2").message.as_deref(), Some("正在检查 390px 视口"));
    assert_eq!(by_id("child_v2").name, "实现改动");
    assert_eq!(by_id("child_v2").progress.as_deref(), Some("编辑 Hero.tsx"));
    assert_eq!(by_id("child_3").name, "样式梳理");
    assert_eq!(by_id("child_3").progress.as_deref(), Some("扫描样式文件"));
    // Child session tool calls never leak into the root turn steps.
    assert_eq!(task.steps.len(), 3);
    assert!(task.steps.iter().all(|s| !s.title.contains("Login.tsx") && !s.title.contains("Hero.tsx")));
    let assistant = task.messages.last().unwrap();
    assert_eq!(assistant.subagents.as_ref().map(Vec::len), Some(4));

    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn finished_task_awaits_user_review_and_confirmation() {
    let harness = TestHarness::new();
    let handle = harness.app.handle().clone();
    let prompt = "梳理用户访谈里的核心痛点";
    harness.push_task("task_review", prompt);
    let req = harness.task_request("task_review", prompt);
    harness.run_turn(req).await;

    let state = harness.app.state::<AppState>();
    let data = state.data.lock().unwrap().clone();
    let task = data.tasks.iter().find(|t| t.id == "task_review").unwrap();
    assert_eq!(task.status, "review", "finished agent turn must wait for user review");
    assert!(task.result.contains("访谈"));
    let message_count = task.messages.len();

    let snapshot = crate::commands::complete_task_impl(&handle, &state, "task_review".into())
        .await
        .expect("complete_task");
    let task = snapshot.tasks.iter().find(|t| t.id == "task_review").unwrap();
    assert_eq!(task.status, "done");
    assert_eq!(task.stop_reason.as_deref(), Some("manual"));
    assert!(task.result.contains("访谈"), "result should be preserved on review confirmation");
    assert_eq!(task.messages.len(), message_count, "review confirmation must not duplicate assistant output");
    harness.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_queued_task_settles_immediately_without_starting_turn() {
    let harness = TestHarness::new();
    let manager = harness.manager();
    let handle = harness.app.handle().clone();
    let prompt = "梳理项目资料";
    harness.push_task("task_slot_1", prompt);
    harness.push_task("task_slot_2", prompt);
    let mut first = harness.task_request("task_slot_1", prompt);
    first.profile.max_concurrent = 1;
    let mut second = harness.task_request("task_slot_2", prompt);
    second.profile.max_concurrent = 1;
    harness.events.lock().unwrap().clear();

    manager.submit_turn(handle.clone(), first);

    // Wait until the first task has acquired the only concurrency slot and started.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let events = harness.events.lock().unwrap().clone();
        if events
            .iter()
            .any(|e| e["type"] == "turn_started" && e["target"]["id"] == "task_slot_1")
        {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "first turn did not start");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // Submitting the second task now deterministically queues it behind the occupied slot.
    manager.submit_turn(handle.clone(), second);
    tokio::time::sleep(Duration::from_millis(60)).await;
    let target2 = AcpTarget { kind: "task".into(), id: "task_slot_2".into() };
    manager.cancel_target(&handle, &target2).await;
    {
        let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
        let task = data.tasks.iter().find(|t| t.id == "task_slot_2").unwrap();
        assert_eq!(task.status, "cancelled");
        assert_eq!(task.stop_reason.as_deref(), Some("cancelled"));
        assert_eq!(task.messages.last().unwrap().status.as_deref(), Some("cancelled"));
    }

    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let events = harness.events.lock().unwrap().clone();
        if events
            .iter()
            .any(|e| e["type"] == "turn_finished" && e["target"]["id"] == "task_slot_1")
        {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "first turn did not finish");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let events = harness.events.lock().unwrap().clone();
    let started_ids: Vec<&str> = events
        .iter()
        .filter(|e| e["type"] == "turn_started")
        .filter_map(|e| e["target"]["id"].as_str())
        .collect();
    assert_eq!(started_ids, vec!["task_slot_1"], "cancelled queued task must never start: {events:?}");
    let data = harness.app.state::<AppState>().data.lock().unwrap().clone();
    let task1 = data.tasks.iter().find(|t| t.id == "task_slot_1").unwrap();
    assert_eq!(task1.status, "review");
    let task2 = data.tasks.iter().find(|t| t.id == "task_slot_2").unwrap();
    assert_eq!(task2.status, "cancelled");

    harness.shutdown().await;
}
