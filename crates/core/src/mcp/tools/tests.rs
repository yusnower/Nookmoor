use super::*;
use crate::context::Manager;
use crate::{acp::AcpManager, store, AppState};
use chrono::{Duration, Utc};
use std::sync::{Arc, Barrier, Mutex};

fn target(kind: &str, id: &str) -> AcpTarget {
    AcpTarget {
        kind: kind.into(),
        id: id.into(),
    }
}

fn source() -> AcpTarget {
    target("task", "t1")
}

fn fixture(path: &std::path::Path) -> AppHandle {
    let runtime_owner = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("test runtime"),
    );
    let runtime = runtime_owner.handle().clone();
    let data: AppData = serde_json::from_value(json!({
        "bots":[{"id":"a","projectPath":"/private/secret","modelId":"primary"},{"id":"b"}],
        "tasks":[
            {"id":"t1","botId":"a","title":"First card","status":"running","prompt":"secret",
             "sessionId":"secret","result":"secret","updatedAt":"2025-01-01T00:00:00.000Z",
             "tags":[{"label":"project","value":"Example"},{"label":"group","value":"A"},
                     {"label":"keep","value":"intact"},{"label":"group","value":"B"}]},
            {"id":"private","botId":"b","title":"secret"},
            {"id":"t2","botId":"a","title":"Second card","status":"done"}
        ],
        "profiles":[
            {"id":"primary","name":"Test Agent","command":"secret","args":["secret"],"proxy":"secret",
             "env":[{"key":"secret","value":"secret"}],"cachedMetaUpdatedAt":store::now_iso(),
             "cachedMeta":{"agentCapabilities":{"private":"secret"},"configValues":{"other":"secret"},
               "configOptions":[{"id":"effort","options":[{"value":"secret"}]},
                 {"category":"model","type":"select","options":[{"group":"code","options":[
                     {"value":"m1","name":"First","description":"secret"},{"value":"m2"},{"value":"m1"}]}]}]}},
            {"id":"legacy","name":"Legacy","cachedMeta":{"models":{"availableModels":[{"modelId":"old","name":"Legacy model"}]}}},
            {"id":"empty","name":"Empty"},
            {"id":"hidden","enabled":false,"name":"secret"}
        ]
    })).unwrap();
    let (events, _) = tokio::sync::broadcast::channel(64);
    Arc::new(AppState {
        data: Mutex::new(data.into()),
        data_dir: path.into(),
        workspace_dir: path.into(),
        codex_adapter_path: path.join("missing"),
        acp: AcpManager::new(),
        events,
        event_hook: Mutex::new(None),
        runtime,
        runtime_owner: Some(runtime_owner),
        ui_prefs: Mutex::new(crate::api::UiPrefs::default()),
    })
}

#[test]
fn only_the_expected_tools_are_available_and_require_a_current_source() {
    let root = tempfile::tempdir().unwrap();
    let app = fixture(root.path());
    let tools = definitions();
    assert_eq!(tools.as_array().unwrap().len(), 8);
    for tool in tools.as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        assert_eq!(
            tool["annotations"]["readOnlyHint"],
            !matches!(name, "update_task_tags" | "create_task" | "ask_bot")
        );
        assert_eq!(
            tool["annotations"]["idempotentHint"],
            !matches!(name, "create_task" | "ask_bot")
        );
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        assert!(call(&app, &source(), name, json!({"botId":"b"})).is_err());
        for target in [
            target("task", "gone"),
            target("bot_chat", "gone"),
            target("conversation", "t1"),
        ] {
            assert!(call(&app, &target, name, json!({})).is_err());
        }
    }
    let models = call(&app, &source(), "list_models", json!({})).unwrap();
    assert!(!models.to_string().contains("secret"));
    let ps = models["profiles"].as_array().unwrap();
    assert_eq!(ps.len(), 3);
    assert_eq!(ps[0]["cacheStatus"], "cached");
    assert_eq!(
        ps[0]["models"],
        json!([{"id":"m1","name":"First"},{"id":"m2","name":"m2"}])
    );
    assert_eq!(ps[1]["models"][0]["id"], "old");
    assert_eq!(ps[1]["cacheStatus"], "stale");
    assert_eq!(ps[2]["cacheStatus"], "missing");
    app.state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .tasks
        .remove(0);
    assert!(call(&app, &source(), "list_models", json!({})).is_err());
}

#[test]
fn task_selection_is_scoped_paginated_and_projections_exclude_content() {
    let root = tempfile::tempdir().unwrap();
    let app = fixture(root.path());
    let chat = target("bot_chat", "a");
    let page = call(
        &app,
        &source(),
        "list_tasks",
        json!({"query":"CARD","limit":1,"offset":1}),
    )
    .unwrap();
    assert_eq!(page["currentTaskId"], "t1");
    assert_eq!(page["tasks"][0]["id"], "t2");
    assert_eq!(page["total"], 2);
    let found = call(&app, &chat, "list_tasks", json!({"query":"T1"})).unwrap();
    assert!(found["currentTaskId"].is_null());
    assert_eq!(found["total"], 1);
    let card = call(&app, &source(), "get_task", json!({})).unwrap();
    assert_eq!(found["tasks"][0], card);
    assert!(!card.to_string().contains("secret"));
    assert_eq!(card.as_object().unwrap().len(), 5);
    assert!(call(&app, &chat, "get_task", json!({})).is_err());
    assert!(call(
        &app,
        &chat,
        "update_task_tags",
        json!({"remove":["project"]})
    )
    .is_err());
    assert_eq!(
        call(&app, &chat, "get_task", json!({"taskId":"t1"})).unwrap(),
        card
    );
    for who in [&chat, &source()] {
        assert!(call(&app, who, "get_task", json!({"taskId":"private"})).is_err());
        assert!(call(
            &app,
            who,
            "update_task_tags",
            json!({"taskId":"private","remove":["x"]})
        )
        .is_err());
    }
    for args in [
        json!({"limit":0}),
        json!({"limit":101}),
        json!({"offset":-1}),
        json!({"query":null}),
        json!(["bad"]),
    ] {
        assert!(call(&app, &chat, "list_tasks", args).is_err());
    }
}

#[test]
fn tag_updates_preserve_order_types_other_labels_and_emit_once_after_commit() {
    let root = tempfile::tempdir().unwrap();
    let app = fixture(root.path());
    let mut events = app.events.subscribe();
    let chat = target("bot_chat", "a");
    let patch = json!({"taskId":"t1","upsert":[
        {"label":" group ","value":" C "},{"label":"group","value":"D"},{"label":"group","value":"C"},
        {"label":"done","type":"boolean","value":false},{"label":"score","type":"rating","value":0},
        {"label":"cost","type":"number","value":-0.5}
    ]});
    let update = |args| call(&app, &chat, "update_task_tags", args);
    let applied = update(patch.clone()).unwrap();
    assert_eq!(applied["changed"], true);
    assert_eq!(
        applied["tags"],
        json!([
            {"label":"project","value":"Example"},{"label":"group","value":"C"},{"label":"keep","value":"intact"},
            {"label":"group","value":"D"},{"label":"done","type":"boolean","value":false},
            {"label":"score","type":"rating","value":0},{"label":"cost","type":"number","value":-0.5}
        ])
    );
    let bytes = std::fs::read(root.path().join(store::DATA_FILE)).unwrap();
    let saved: AppData = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(summary(&saved.tasks[0])["tags"], applied["tags"]);
    let repeated = update(patch).unwrap();
    assert_eq!(repeated["updatedAt"], applied["updatedAt"]);
    assert_eq!(repeated["changed"], false);
    let mut emitted = Vec::new();
    while let Ok(event) = events.try_recv() {
        emitted.push(event);
    }
    assert_eq!(
        emitted,
        vec![json!({"target":{"kind":"task","id":"t1"},"type":"task_tags_updated"})]
    );
    let removed = update(
        json!({"taskId":"t1","expectedUpdatedAt":applied["updatedAt"],"remove":[" group "]}),
    )
    .unwrap();
    assert_ne!(removed["updatedAt"], applied["updatedAt"]);
    assert_eq!(removed["tags"].as_array().unwrap().len(), 5);
    assert!(removed["tags"]
        .as_array()
        .unwrap()
        .iter()
        .all(|tag| tag["label"] != "group"));
}

#[test]
fn malformed_stale_expired_and_failed_writes_leave_the_task_unchanged() {
    let temp = tempfile::tempdir().unwrap();
    let blocked = temp.path().join("secret-path");
    std::fs::write(&blocked, "not a directory").unwrap();
    let app = fixture(&blocked);
    let read = || call(&app, &source(), "get_task", json!({})).unwrap();
    let snapshot = read();
    let update = |args| call(&app, &source(), "update_task_tags", args);
    for args in [
        json!({}),
        json!({"remove":[],"upsert":[]}),
        json!({"taskId":null,"remove":["keep"]}),
        json!({"remove":[" "]}),
        json!({"upsert":[["b","text","value"]]}),
        json!({"upsert":[{"label":"x","type":{"text":null},"value":"value"}]}),
        json!({"remove":["keep"],"expectedUpdatedAt":"stale"}),
        json!({"upsert":[{"label":"keep","value":"x"}],"remove":[" keep "]}),
        json!({"upsert":[{"label":"b","type":"boolean","value":"false"}]}),
        json!({"upsert":[{"label":"b","type":"rating","value":5.5}]}),
        json!({"upsert":[{"label":"x","value":" "},{"label":"ok","value":"yes"}]}),
        json!({"upsert":[{"label":"x","value":"ok","botId":"secret"}]}),
    ] {
        let error = update(args).unwrap_err();
        assert!(!error.contains("secret") && !error.contains("Could not save"));
    }
    let patch = json!({"remove":["project"]});
    assert!(call_checked(&app, &source(), "update_task_tags", patch.clone(), || false).is_err());
    let err = update(patch).unwrap_err();
    assert!(err.contains("Could not save") && !err.contains("secret"));
    assert_eq!(snapshot, read());
}

#[test]
fn concurrent_patches_merge_and_only_one_conditional_writer_wins() {
    let root = tempfile::tempdir().unwrap();
    let app = fixture(root.path());
    let handle = &app;
    let race = |version: Option<&str>| {
        let barrier = Barrier::new(2);
        let run = |label: &str| {
            let mut args = json!({"upsert":[{"label":label,"value": if version.is_some() {"new"} else {"old"}}]});
            if let Some(v) = version {
                args["expectedUpdatedAt"] = json!(v);
            }
            barrier.wait();
            call(handle, &source(), "update_task_tags", args)
        };
        std::thread::scope(|scope| {
            let one = scope.spawn(|| run("one"));
            let two = scope.spawn(|| run("two"));
            [one.join().unwrap(), two.join().unwrap()]
        })
    };
    assert!(race(None).iter().all(Result::is_ok));
    let latest = call(handle, &source(), "get_task", json!({})).unwrap();
    assert_eq!(latest["tags"].as_array().unwrap().len(), 6);
    let conditional = race(latest["updatedAt"].as_str());
    assert_eq!(conditional.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(conditional.iter().filter(|r| r.is_err()).count(), 1);
}

#[test]
fn usage_tracks_assistant_messages_by_agent_and_model_and_keeps_quota_account_scoped() {
    let root = tempfile::tempdir().unwrap();
    let app = fixture(root.path());
    let at = |hours| (Utc::now() - Duration::hours(hours)).to_rfc3339();
    let data: AppData = serde_json::from_value(json!({
        "profiles":[{"id":"test","name":"Agent","env":[{"key":"secret","value":"secret"}]},{"id":"other","name":"Other"}],
        "bots":[{"id":"a","modelId":"test"}],
        "botChats":{"a":{"messages":[
            {"id":"b","role":"assistant","modelName":"v2","createdAt":at(7),"usage":{"totalTokens":99,"cachedReadTokens":10}}
        ]}},
        "conversations":[{"id":"c","modelId":"other","messages":[
            {"id":"a","role":"assistant","agentId":"test","modelName":"v1","createdAt":at(2),"usage":{"inputTokens":4,"outputTokens":6,"thoughtTokens":7}},
            {"id":"b","role":"user","agentId":"test","createdAt":at(1),"usage":{"totalTokens":999}},
            {"id":"c","role":"assistant","agentId":"test","createdAt":at(-1),"usage":{"totalTokens":999}},
            {"id":"d","role":"assistant","agentId":"test","createdAt":at(190),"usage":{"totalTokens":999}},
            {"id":"e","role":"assistant","agentId":"secret-deleted","createdAt":at(1),"usage":{"totalTokens":13}}
        ]}],
        "tasks":[{"id":"t1","status":"running","botId":"a","modelId":"test","usage":{"totalTokens":900},"messages":[
            {"id":"z","role":"assistant","content":"secret","createdAt":at(1),"usage":{"totalTokens":2}}
        ]}],
        "profileQuotas":{"test":{"updatedAt":at(1),"pools":[{"label":"Account","url":"secret","description":"secret","meters":[
            {"meterId":"a","usedPercent":70,"window":"PT5H","resetsAt":at(-2)},
            {"meterId":"b","used":12,"limit":10},{"meterId":"c","remaining":4,"limit":8},{"meterId":"d"}
        ]}]}}
    })).unwrap();
    *app.state()
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = crate::models::SharedData::new(data);
    let result = call(&app, &source(), "get_usage", json!({})).unwrap();
    assert!(!result.to_string().contains("secret"));
    let primary = &result["profiles"][0];
    let totals = &primary["localUsage"];
    assert_eq!(
        totals["last5h"],
        json!({"inputTokens":4,"outputTokens":6,"totalTokens":12,"requests":2,"thoughtTokens":7,"cachedReadTokens":0})
    );
    assert_eq!(totals["last7d"]["totalTokens"], 111);
    assert_eq!(totals["last7d"]["cachedReadTokens"], 10);
    assert_eq!(totals["last7d"]["requests"], 3);
    assert_eq!(totals["models"][0]["modelName"], "unknown");
    assert_eq!(totals["models"][1]["modelName"], "v1");
    assert_eq!(totals["models"][2]["last7d"]["totalTokens"], 99);
    let meters = primary["accountQuota"]["pools"][0]["meters"]
        .as_array()
        .unwrap();
    assert_eq!(
        meters
            .iter()
            .map(|m| m["remainingPercent"].clone())
            .collect::<Vec<_>>(),
        json!([30.0, 0.0, 50.0, null]).as_array().unwrap().clone()
    );
    assert!(result["profiles"][1]["accountQuota"].is_null());
    assert_eq!(result["profiles"][2]["name"], "unknown");
    assert_eq!(
        result["profiles"][2]["localUsage"]["last7d"]["totalTokens"],
        13
    );
    assert!(call(&app, &source(), "get_usage", json!({"profileId":"missing"})).is_err());
    let filtered = call(&app, &source(), "get_usage", json!({"profileId":"test"})).unwrap();
    assert_eq!(filtered["profiles"].as_array().unwrap().len(), 1);
    assert_eq!(&filtered["profiles"][0], primary);
}
