use crate::acp::emit_acp;
use crate::commands::{create_delegated_task, create_task};
use crate::context::{Manager, State};
use crate::models::{AcpTarget, AppData, Task, TaskTag};
use crate::AppHandle;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

const MAX_DELEGATION_DEPTH: usize = 3;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct CreateTaskArgs {
    prompt: String,
    #[serde(default)]
    tags: Vec<TaskTag>,
    model_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AskBotArgs {
    bot_id: String,
    prompt: String,
}

pub(super) fn list_bots(data: &AppData, current_bot_id: &str) -> Value {
    json!({
        "currentBotId": current_bot_id,
        "bots": data.bots.iter().map(|bot| json!({
            "id": bot.id,
            "name": bot.name,
            "role": bot.role,
            "modelId": bot.model_id,
            "tags": bot.tags,
        })).collect::<Vec<_>>()
    })
}

pub(super) fn create_task_in_bot(
    app: &AppHandle,
    bot_id: String,
    args: CreateTaskArgs,
) -> Result<Value, String> {
    let data = create_task(
        app.clone(),
        State::new(app.as_ref()),
        bot_id,
        args.prompt,
        Some(args.tags),
        args.model_id,
        Vec::new(),
        None,
    )?;
    let task = data
        .tasks
        .first()
        .ok_or("Task creation did not return a task.")?;
    let target = AcpTarget {
        kind: "task".into(),
        id: task.id.clone(),
    };
    let result = json!({
        "id": task.id,
        "botId": task.bot_id,
        "title": task.title,
        "status": task.status,
        "tags": task.tags,
        "updatedAt": task.updated_at,
        "url": format!("nookmoor://task/{}", task.id),
        "messageLink": format!("[{}](nookmoor://task/{})", task.title, task.id),
    });
    emit_acp(app, &target, json!({"type":"task_updated"}));
    Ok(result)
}

fn delegated_task_result(
    data: &AppData,
    task_id: &str,
    target_bot_id: &str,
) -> Option<Result<Value, String>> {
    let task = data
        .tasks
        .iter()
        .find(|task| task.id == task_id && task.bot_id == target_bot_id)?;
    task_execution_result(task)
}

fn task_execution_result(task: &Task) -> Option<Result<Value, String>> {
    match task.status.as_str() {
        "review" | "done" => Some(Ok(json!({
            "botId": task.bot_id,
            "taskId": task.id,
            "title": task.title,
            "status": task.status,
            "result": task.result,
            "tags": task.tags,
            "durationMs": task.duration_ms,
            "usage": task.usage,
            "url": format!("nookmoor://task/{}", task.id),
            "messageLink": format!("[{}](nookmoor://task/{})", task.title, task.id),
        }))),
        "error" => Some(Err(task
            .error
            .clone()
            .unwrap_or_else(|| "Target bot task failed.".into()))),
        "cancelled" => Some(Err("Target bot task was cancelled.".into())),
        _ => None,
    }
}

/// Delegates focused work to another Bot by creating a task on that Bot's
/// board (tagged `Bot: <source bot name>`) and waiting for the task's final
/// result. The result is returned to the source agent as the tool result,
/// which lets the two Bots exchange work without either being subordinate.
pub(crate) async fn ask_bot(
    app: &AppHandle,
    source: &AcpTarget,
    arguments: Value,
    delegation_depth: usize,
    active: impl Fn() -> bool,
) -> Result<Value, String> {
    if delegation_depth >= MAX_DELEGATION_DEPTH {
        return Err(
            "Bot delegation depth limit reached. Return the current result instead.".into(),
        );
    }
    let args: AskBotArgs = super::parse(arguments)?;
    if args.bot_id.trim().is_empty() || args.prompt.trim().is_empty() {
        return Err("botId and prompt cannot be blank.".into());
    }
    let (profile_id, configured_limit, source_bot_name) = {
        let state = app.try_state().ok_or("Workspace unavailable.")?;
        let data = state.data.lock().map_err(|_| "Workspace unavailable.")?;
        let scope = super::Scope::resolve(&data, source)?;
        if scope.bot == args.bot_id {
            return Err("Choose a different bot for delegation.".into());
        }
        let target = data
            .bots
            .iter()
            .find(|bot| bot.id == args.bot_id)
            .ok_or("Target bot not found.")?;
        let profile = data
            .profiles
            .iter()
            .find(|profile| {
                profile.id == target.model_id
                    && profile.enabled
                    && !profile.command.trim().is_empty()
            })
            .ok_or("Target bot has no enabled ACP profile.")?;
        let source_bot_name = data
            .bots
            .iter()
            .find(|bot| bot.id == scope.bot)
            .map(|bot| {
                if bot.name.trim().is_empty() {
                    bot.id.clone()
                } else {
                    bot.name.clone()
                }
            })
            .unwrap_or_else(|| scope.bot.to_owned());
        (profile.id.clone(), profile.max_concurrent, source_bot_name)
    };
    let state = app.state();
    let active_turns = state
        .acp
        .profile_slots
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(&profile_id)
        .map(|slots| slots.active)
        .unwrap_or(0);
    let limit = state
        .acp
        .profile_limits
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(&profile_id)
        .copied()
        .unwrap_or_else(|| crate::models::clamp_max_concurrent(configured_limit) as usize);
    if active_turns >= limit {
        return Err(format!(
            "Target agent concurrency limit ({limit}) is already in use. Retry after a turn finishes or increase the limit."
        ));
    }
    if !active() {
        return Err("The originating ACP turn is no longer active.".into());
    }

    let mut events = app.events.subscribe();
    let tags = vec![TaskTag::text("Bot", &source_bot_name)];
    let (_, task_id) = create_delegated_task(
        app,
        &app.state(),
        args.bot_id.clone(),
        args.prompt.trim().to_owned(),
        tags,
        delegation_depth + 1,
    )?;
    let target = AcpTarget {
        kind: "task".into(),
        id: task_id.clone(),
    };
    let mut activity_check = tokio::time::interval(Duration::from_millis(500));
    loop {
        {
            let state = app.state();
            let data = state.data.lock().unwrap_or_else(|error| error.into_inner());
            if let Some(result) = delegated_task_result(&data, &task_id, &args.bot_id) {
                return result;
            }
        }
        tokio::select! {
            event = events.recv() => {
                match event {
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        return Err("Workspace event stream closed while waiting for the target bot.".into());
                    }
                }
            }
            _ = activity_check.tick() => {
                if !active() {
                    app.state().acp.cancel_target(app, &target).await;
                    return Err("The originating ACP turn ended before the target bot replied.".into());
                }
            }
        }
    }
}
