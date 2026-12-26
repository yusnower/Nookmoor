//! Local MCP tools. The transport fixes the source ACP target. Cross-bot work is
//! possible only through the explicit, validated delegation tools.
use crate::context::Manager;
use crate::AppHandle;
use crate::{
    acp::emit_acp,
    commands::{normalize_task_tags, save_task_tags},
    models::{AcpTarget, AppData, Task, TaskTag},
};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};

pub(crate) mod collaboration;
mod usage;

const DEFAULT_PAGE: usize = 20;
const MAX_PAGE: usize = 100;

pub(crate) fn definitions() -> Value {
    fn tool(
        name: &str,
        description: &str,
        properties: Value,
        read_only: bool,
        idempotent: bool,
    ) -> Value {
        json!({
            "name": name, "description": description,
            "inputSchema": {"type":"object", "properties":properties, "additionalProperties":false},
            "annotations": {
                "readOnlyHint":read_only, "destructiveHint":!read_only,
                "idempotentHint":idempotent, "openWorldHint":false
            }
        })
    }
    let task_id = json!({
        "type":"string", "minLength":1,
        "description":"Exact task ID in this bot. Defaults to the current task. Required in bot chat."
    });
    json!([
        tool("list_models", "List enabled ACP profiles and their cached model IDs and names. A missing or stale cache is not refreshed.", json!({}), true, true),
        tool("get_usage", "Read cached account quotas per enabled ACP profile and local assistant-message token totals by profile and recorded model name over 5 hours and 7 days. No network or CLI refresh. Missing quota is null.", json!({
            "profileId":{"type":"string","minLength":1,"description":"Optional profile ID from list_models. Omit for all enabled profiles."}
        }),true, true),
        tool("list_bots", "List bots that can receive delegated work. Use their exact IDs with ask_bot. Project paths and instructions are not exposed.", json!({}), true, true),
        tool("list_tasks", "Find task IDs, titles, statuses, tags and update timestamps in the current bot. The current task ID is null in bot chat. Use it periodically to monitor running tasks and continue or recover after limits or network errors.", json!({
            "query":{"type":"string","description":"Case-insensitive substring of the task ID or title."},
            "offset":{"type":"integer","minimum":0,"default":0},
            "limit":{"type":"integer","minimum":1,"maximum":MAX_PAGE,"default":DEFAULT_PAGE}
        }), true, true),
        tool("get_task", "Read a task's ID, title, status, tags and updatedAt in this bot. No messages or execution details. Use it to monitor a created or delegated task until it finishes.", json!({"taskId":task_id}), true, true),
        tool("create_task", "Create and start a task in the current bot's task board. Returns a nookmoor://task/... link that can be included as a Markdown messageLink in the final response. Monitor it with list_tasks/get_task until it finishes, and resume or retry after quota limits or transient network errors.", json!({
            "prompt":{"type":"string","minLength":1,"description":"Complete task goal and acceptance criteria."},
            "modelId":{"type":"string","minLength":1,"description":"Optional enabled profile ID from list_models. Defaults to the current bot's profile."},
            "tags":{"type":"array","items":{
                "type":"object","required":["label","value"],"additionalProperties":false,
                "properties":{
                    "label":{"type":"string","minLength":1},
                    "type":{"type":"string","enum":["text","number","rating","boolean"],"default":"text"},
                    "value":{"anyOf":[{"type":"string","minLength":1},{"type":"number"},{"type":"boolean"}]}
                }
            }}
        }), false, false),
        tool("ask_bot", "Delegate a self-contained request to another bot by creating a task on that bot's task board (tagged Bot: your bot name), then wait for the task result and return its link. Call list_bots first. Do not use for casual responses or for the current bot. If a concurrency limit, quota limit or network error occurs, wait and retry or keep monitoring the existing task instead of abandoning or duplicating it.", json!({
            "botId":{"type":"string","minLength":1,"description":"Exact target bot ID from list_bots."},
            "prompt":{"type":"string","minLength":1,"description":"Self-contained professional request with all required context."}
        }), false, false),
        tool("update_task_tags", "Patch only the named tags in this bot. Supply upsert or remove. An upsert replaces all values of its exact label, so send all desired values for that label together. Other labels are preserved. Use expectedUpdatedAt from get_task to reject stale edits.", json!({
            "taskId":task_id,
            "expectedUpdatedAt":{"type":"string","minLength":1,"description":"Exact updatedAt from the task snapshot."},
            "remove":{"type":"array","items":{"type":"string","minLength":1},"description":"Labels whose values should all be removed. Must not overlap upsert."},
            "upsert":{"type":"array","items":{
                "type":"object","required":["label","value"],"additionalProperties":false,
                "properties":{
                    "label":{"type":"string","minLength":1},
                    "type":{"type":"string","enum":["text","number","rating","boolean"],"default":"text"},
                    "value":{"anyOf":[{"type":"string","minLength":1},{"type":"number"},{"type":"boolean"}],
                        "description":"Nonblank text by default, finite number, integer rating from 0 (unrated) to 5, or a JSON boolean. Never quote numbers or booleans."}
                }
            }}
        }), false, true)
    ])
}

fn parse<T: DeserializeOwned>(arguments: Value) -> Result<T, String> {
    if !arguments
        .as_object()
        .is_some_and(|args| args.values().all(|value| !value.is_null()))
    {
        return Err("Expected an object with non-null arguments.".into());
    }
    // Keep errors independent of the caller's values and of any server-side data.
    serde_json::from_value(arguments)
        .map_err(|_| "Invalid tool arguments. Check the tool's input schema.".into())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct UsageArgs {
    profile_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    query: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct TaskArgs {
    task_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Patch {
    task_id: Option<String>,
    expected_updated_at: Option<String>,
    #[serde(default)]
    upsert: Vec<Value>,
    #[serde(default)]
    remove: Vec<String>,
}

struct Scope<'a> {
    bot: &'a str,
    current: Option<&'a str>,
}

impl<'a> Scope<'a> {
    fn resolve(data: &'a AppData, target: &'a AcpTarget) -> Result<Self, String> {
        let (bot, current) = match target.kind.as_str() {
            "task" => {
                let origin = data
                    .tasks
                    .iter()
                    .find(|task| task.id == target.id)
                    .ok_or("Source task is no longer available.")?;
                (origin.bot_id.as_str(), Some(target.id.as_str()))
            }
            "bot_chat" => (target.id.as_str(), None),
            _ => return Err("This tool requires a task or bot chat.".into()),
        };
        if bot.trim().is_empty() || !data.bots.iter().any(|item| item.id == bot) {
            return Err("Source bot is no longer available.".into());
        }
        Ok(Self { bot, current })
    }

    fn task_index(&self, data: &AppData, requested: Option<&str>) -> Result<usize, String> {
        let id = requested
            .or(self.current)
            .ok_or("taskId is required in bot chat.")?;
        if id.trim().is_empty() {
            return Err("taskId cannot be blank.".into());
        }
        data.tasks
            .iter()
            .position(|task| task.id == id && task.bot_id == self.bot)
            .ok_or_else(|| "Task not found in this bot.".into())
    }
}

fn summary(task: &Task) -> Value {
    json!({
        "id": task.id, "title": task.title, "status": task.status,
        "tags": task.tags, "updatedAt": task.updated_at
    })
}

fn list_tasks(data: &AppData, scope: &Scope<'_>, args: ListArgs) -> Result<Value, String> {
    let limit = args.limit.unwrap_or(DEFAULT_PAGE);
    if !(1..=MAX_PAGE).contains(&limit) {
        return Err(format!("limit must be between 1 and {MAX_PAGE}."));
    }
    let offset = args.offset.unwrap_or(0);
    let query = args.query.as_deref().unwrap_or("").trim().to_lowercase();
    let mut total = 0usize;
    let mut tasks = Vec::new();
    for task in data.tasks.iter().filter(|task| task.bot_id == scope.bot) {
        if !query.is_empty()
            && !task.id.to_lowercase().contains(&query)
            && !task.title.to_lowercase().contains(&query)
        {
            continue;
        }
        if total >= offset && tasks.len() < limit {
            tasks.push(summary(task));
        }
        total += 1;
    }
    Ok(
        json!({"currentTaskId":scope.current,"tasks":tasks,"total":total,"offset":offset,"limit":limit}),
    )
}

fn apply_patch(task: &Task, patch: Patch) -> Result<Vec<TaskTag>, String> {
    if let Some(expected) = patch.expected_updated_at {
        if expected.trim().is_empty() || expected != task.updated_at {
            return Err("Task changed. Read get_task before retrying.".into());
        }
    }
    if patch.upsert.is_empty() && patch.remove.is_empty() {
        return Err("Supply at least one tag to upsert or label to remove.".into());
    }
    let remove: HashSet<_> = patch.remove.iter().map(|label| label.trim()).collect();
    if remove.contains("") {
        return Err("A removed label cannot be blank.".into());
    }
    let mut upsert = Vec::with_capacity(patch.upsert.len());
    for row in patch.upsert {
        // The persisted TaskTag reader accepts forward-compatible extra fields. The
        // MCP boundary requires exactly the declared object, never a positional array.
        let fields = row.as_object().ok_or("Each upsert must be a tag object.")?;
        if fields
            .keys()
            .any(|k| !matches!(k.as_str(), "label" | "type" | "value"))
            || fields.get("type").is_some_and(|kind| !kind.is_string())
        {
            return Err("Unexpected tag field or type.".into());
        }
        let tag: TaskTag = serde_json::from_value(row).map_err(|_| "Invalid tag object.")?;
        if tag.label.trim().is_empty() || tag.value.as_str().is_some_and(|v| v.trim().is_empty()) {
            return Err("Tag labels and text values cannot be blank.".into());
        }
        if remove.contains(tag.label.trim()) {
            return Err("A label cannot be both removed and upserted.".into());
        }
        upsert.push(tag);
    }
    let upsert = normalize_task_tags(upsert).map_err(|_| "Invalid tag type or value.")?;
    // Keep the positions of existing tags, including interleaved repeated labels.
    // Additional values append in input order. Vacant positions drop superseded values.
    let mut slots = Vec::new();
    let mut positions: HashMap<&str, VecDeque<usize>> = upsert
        .iter()
        .map(|tag| (tag.label.as_str(), VecDeque::new()))
        .collect();
    for tag in &task.tags {
        let label = tag.label.trim();
        if remove.contains(label) {
            continue;
        }
        if let Some(indices) = positions.get_mut(label) {
            indices.push_back(slots.len());
            slots.push(None);
        } else {
            slots.push(Some(tag));
        }
    }
    for tag in &upsert {
        if let Some(index) = positions
            .get_mut(tag.label.as_str())
            .and_then(VecDeque::pop_front)
        {
            slots[index] = Some(tag);
        } else {
            slots.push(Some(tag));
        }
    }
    Ok(slots.into_iter().flatten().cloned().collect())
}

#[cfg(test)]
pub(crate) fn call(
    app: &AppHandle,
    target: &AcpTarget,
    name: &str,
    arguments: Value,
) -> Result<Value, String> {
    call_checked(app, target, name, arguments, || true)
}

pub(crate) fn call_checked(
    app: &AppHandle,
    target: &AcpTarget,
    name: &str,
    arguments: Value,
    active: impl Fn() -> bool,
) -> Result<Value, String> {
    let state = app.try_state().ok_or("Workspace unavailable.")?;
    let mut data = state.data.lock().map_err(|_| "Workspace unavailable.")?;
    // A turn may have finished while this call waited behind another writer.
    if !active() {
        return Err("The originating ACP turn is no longer active.".into());
    }
    let scope = Scope::resolve(&data, target)?;
    match name {
        "list_models" => {
            if arguments != json!({}) {
                return Err("list_models takes no arguments.".into());
            }
            Ok(usage::list_models(&data))
        }
        "get_usage" => {
            let args: UsageArgs = parse(arguments)?;
            usage::get_usage(&data, args.profile_id.as_deref())
        }
        "list_bots" => {
            if arguments != json!({}) {
                return Err("list_bots takes no arguments.".into());
            }
            Ok(collaboration::list_bots(&data, scope.bot))
        }
        "list_tasks" => list_tasks(&data, &scope, parse(arguments)?),
        "get_task" => {
            let args: TaskArgs = parse(arguments)?;
            let index = scope.task_index(&data, args.task_id.as_deref())?;
            Ok(summary(&data.tasks[index]))
        }
        "create_task" => {
            let args: collaboration::CreateTaskArgs = parse(arguments)?;
            let bot_id = scope.bot.to_owned();
            drop(data);
            if !active() {
                return Err("The originating ACP turn is no longer active.".into());
            }
            collaboration::create_task_in_bot(app, bot_id, args)
        }
        "update_task_tags" => {
            let patch: Patch = parse(arguments)?;
            let index = scope.task_index(&data, patch.task_id.as_deref())?;
            let tags = apply_patch(&data.tasks[index], patch)?;
            let changed = save_task_tags(&state, &mut data, index, tags)
                .map_err(|_| "Could not save task tags. No changes were applied.")?;
            let task = &data.tasks[index];
            let mut result = summary(task);
            result["changed"] = json!(changed);
            if changed {
                let updated = AcpTarget {
                    kind: "task".into(),
                    id: task.id.clone(),
                };
                drop(data);
                emit_acp(app, &updated, json!({"type":"task_tags_updated"}));
            }
            Ok(result)
        }
        _ => Err("Unknown tool.".into()),
    }
}

#[cfg(test)]
mod tests;
