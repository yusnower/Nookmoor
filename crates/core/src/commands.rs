use crate::acp::{self, AcpManager, FrameInfo, TurnRequest};
use crate::context::{Manager, State};
use crate::models::*;
use crate::store;
use crate::AppHandle;
use crate::AppState;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::{Duration as ChronoDuration, SecondsFormat, Utc};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/* --------------------------------- helpers --------------------------------- */

fn snapshot(state: &AppState) -> SharedData {
    state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

fn save_state(state: &AppState, data: &AppData) -> Result<(), String> {
    store::save_data(&state.data_dir, data)
}

fn project_dir(app: &AppHandle, raw: &str) -> Result<PathBuf, String> {
    let expanded = store::expand_tilde(app, raw);
    if !expanded.exists() {
        return Err(format!("项目记忆目录不存在：{}", expanded.display()));
    }
    if !expanded.is_dir() {
        return Err(format!("项目记忆路径不是文件夹：{}", expanded.display()));
    }
    Ok(std::fs::canonicalize(&expanded).unwrap_or(expanded))
}

fn workspace_dir(state: &AppState) -> PathBuf {
    let _ = std::fs::create_dir_all(&state.workspace_dir);
    state.workspace_dir.clone()
}

pub fn merge_config_overrides(meta: &mut SessionMeta, overrides: &HashMap<String, Value>) {
    if overrides.is_empty() {
        return;
    }
    let mut values = meta.config_values.clone().unwrap_or_default();
    for (key, value) in overrides {
        values.insert(key.clone(), value.clone());
    }
    meta.config_values = Some(values);
    if let Some(Value::Array(options)) = meta.config_options.as_mut() {
        for option in options {
            if let Some(id) = option.get("id").and_then(|v| v.as_str()) {
                if let Some(value) = overrides.get(id) {
                    option["currentValue"] = value.clone();
                }
            }
        }
    }
}

fn meta_matches_profile(meta: &SessionMeta, profile: &AgentProfile) -> bool {
    if let Some(pid) = &meta.profile_id {
        return pid == &profile.id;
    }
    // Legacy meta predating profileId: compare the recorded agent name, falling back to cached agent identity.
    if let Some(name) = &meta.agent_name {
        if name == &profile.name {
            return true;
        }
        if let Some(cached_name) = profile
            .cached_meta
            .as_ref()
            .and_then(|m| m.agent_name.as_ref())
        {
            return cached_name == name;
        }
        return false;
    }
    true
}

fn meta_for_profile(
    base: Option<SessionMeta>,
    profile: &AgentProfile,
    overrides: &Option<HashMap<String, Value>>,
) -> SessionMeta {
    let same_profile = base
        .as_ref()
        .is_some_and(|existing| meta_matches_profile(existing, profile));
    let model_changed = same_profile
        && overrides
            .as_ref()
            .and_then(|values| values.get("model"))
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .zip(base.as_ref().and_then(acp::effective_model_id))
            .is_some_and(|(requested, current)| requested != current);
    let (mut meta, carried_binding) = match base {
        Some(existing) if same_profile && !model_changed => (existing, None),
        Some(existing) => (SessionMeta::default(), existing.binding),
        None => (SessionMeta::default(), None),
    };
    // Session identity is not agent-specific config: keep the previous binding until a fresh
    // session successfully delivers this turn, so a failed switch remains retryable.
    if meta.binding.is_none() {
        meta.binding = carried_binding;
    }
    if let Some(overrides) = overrides {
        merge_config_overrides(&mut meta, overrides);
    }
    meta.profile_id = Some(profile.id.clone());
    meta
}

fn spawn_turn(app: &AppHandle, req: TurnRequest) {
    let manager = app.state().acp.clone();
    manager.submit_turn(app.clone(), req);
}

async fn drop_session_by_target(app: &AppHandle, target: &AcpTarget) {
    let manager = app.state().acp.clone();
    manager.drop_session(target).await;
}

/* --------------------------------- bootstrap -------------------------------- */

pub fn load_app(state: State<'_, AppState>) -> Result<SharedData, String> {
    Ok(snapshot(&state))
}

pub async fn reset_demo(app: AppHandle, state: State<'_, AppState>) -> Result<SharedData, String> {
    // Stop every live ACP process first.
    let keys: Vec<String> = state
        .acp
        .sessions
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .keys()
        .cloned()
        .collect();
    for key in keys {
        let session = {
            state
                .acp
                .sessions
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .remove(&key)
        };
        if let Some(session) = session {
            session.shutdown().await;
        }
    }
    state
        .acp
        .pending_permissions
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();

    let fresh = store::seed_data(&app, &state.data_dir);
    let mut data = fresh;
    data.meta = AppMeta {
        data_dir: state.data_dir.to_string_lossy().to_string(),
        runtime: "core".to_string(),
        version: store::APP_VERSION.to_string(),
        desktop: true,
    };
    save_state(&state, &data)?;
    let shared = SharedData::new(data);
    *state.data.lock().unwrap_or_else(|error| error.into_inner()) = shared.clone();
    Ok(shared)
}

/* ----------------------------------- bots ---------------------------------- */

pub fn save_bot(
    app: AppHandle,
    state: State<'_, AppState>,
    mut bot: Bot,
) -> Result<SharedData, String> {
    let name = bot.name.trim().to_string();
    if name.is_empty() {
        return Err("请填写 Bot 名称".to_string());
    }
    if bot.project_path.trim().is_empty() {
        return Err("必须关联一个本地项目作为 Bot 的记忆".to_string());
    }
    let project = project_dir(&app, &bot.project_path)?;
    let now = store::now_iso();

    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    let profile_id = store::resolve_profile(&data, Some(bot.model_id.as_str()))
        .map(|p| p.id)
        .ok_or_else(|| "请先配置一个可用的模型代理".to_string())?;
    let existing = data.bots.iter().find(|b| b.id == bot.id).cloned();
    if bot.id.trim().is_empty() {
        bot.id = store::new_id("bot");
    }
    bot.name = name;
    bot.role = if bot.role.trim().is_empty() {
        "项目协作 Bot".to_string()
    } else {
        bot.role.trim().to_string()
    };
    bot.project_path = project.to_string_lossy().to_string();
    bot.protocol = bot.protocol.trim().to_string();
    bot.model_id = profile_id;
    let mut seen_tags = HashSet::new();
    bot.tags = bot
        .tags
        .into_iter()
        .map(|tag| tag.trim().to_string())
        .filter(|tag| !tag.is_empty() && seen_tags.insert(tag.clone()))
        .collect();
    bot.created_at = existing
        .as_ref()
        .map(|b| b.created_at.clone())
        .unwrap_or_else(store::now_iso);
    bot.updated_at = now.clone();

    if existing.is_some() {
        for item in data.bots.iter_mut() {
            if item.id == bot.id {
                *item = bot.clone();
            }
        }
    } else {
        data.bots.push(bot.clone());
    }
    data.bot_chats
        .entry(bot.id.clone())
        .or_insert_with(|| BotChatThread {
            messages: Vec::new(),
            meta: None,
            updated_at: now,
        });
    save_state(&state, &data)?;
    Ok(data.clone())
}

pub async fn delete_bot(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<SharedData, String> {
    let (task_ids, _bot_exists) = {
        let data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let tasks: Vec<String> = data
            .tasks
            .iter()
            .filter(|t| t.bot_id == id)
            .map(|t| t.id.clone())
            .collect();
        (tasks, data.bots.iter().any(|b| b.id == id))
    };
    for task_id in &task_ids {
        drop_session_by_target(
            &app,
            &AcpTarget {
                kind: "task".into(),
                id: task_id.clone(),
            },
        )
        .await;
    }
    drop_session_by_target(
        &app,
        &AcpTarget {
            kind: "bot_chat".into(),
            id: id.clone(),
        },
    )
    .await;

    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    data.bots.retain(|b| b.id != id);
    data.tasks.retain(|t| t.bot_id != id);
    data.bot_chats.remove(&id);
    save_state(&state, &data)?;
    Ok(data.clone())
}

pub async fn clear_bot_chat(
    app: AppHandle,
    state: State<'_, AppState>,
    bot_id: String,
) -> Result<SharedData, String> {
    drop_session_by_target(
        &app,
        &AcpTarget {
            kind: "bot_chat".into(),
            id: bot_id.clone(),
        },
    )
    .await;
    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    data.bot_chats.insert(
        bot_id,
        BotChatThread {
            messages: Vec::new(),
            meta: None,
            updated_at: store::now_iso(),
        },
    );
    save_state(&state, &data)?;
    Ok(data.clone())
}

/* --------------------------------- profiles -------------------------------- */

pub fn save_profile(
    state: State<'_, AppState>,
    mut profile: AgentProfile,
) -> Result<SharedData, String> {
    let name = profile.name.trim().to_string();
    if name.is_empty() {
        return Err("请填写模型名称".to_string());
    }
    let command = profile.command.trim().to_string();
    if command.is_empty() {
        return Err("请填写 ACP 启动命令".to_string());
    }
    let now = store::now_iso();
    if profile.id.trim().is_empty() {
        profile.id = store::new_id("profile");
    }
    let args: Vec<String> = profile
        .args
        .into_iter()
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .collect();

    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    let existing = data.profiles.iter().find(|p| p.id == profile.id).cloned();
    let action_changed = existing
        .as_ref()
        .map(|p| p.command != command || p.args != args)
        .unwrap_or(false);
    if action_changed {
        profile.cached_meta = None;
        profile.cached_meta_updated_at = None;
    } else if profile.cached_meta.is_none() {
        profile.cached_meta = existing.as_ref().and_then(|p| p.cached_meta.clone());
        profile.cached_meta_updated_at = existing
            .as_ref()
            .and_then(|p| p.cached_meta_updated_at.clone());
    } else if profile.cached_meta_updated_at.is_none() {
        profile.cached_meta_updated_at = existing
            .as_ref()
            .and_then(|p| p.cached_meta_updated_at.clone());
    }
    profile.name = name;
    profile.command = command;
    profile.description = profile.description.trim().to_string();
    profile.args = args;
    profile.env = profile
        .env
        .into_iter()
        .filter(|e| !e.key.trim().is_empty())
        .map(|e| EnvVar {
            key: e.key.trim().to_string(),
            value: e.value,
        })
        .collect();
    profile.proxy = profile.proxy.trim().to_string();
    if profile.accent.trim().is_empty() {
        profile.accent = "lime".to_string();
    }
    profile.max_concurrent = clamp_max_concurrent(profile.max_concurrent);
    profile.created_at = existing
        .as_ref()
        .map(|p| p.created_at.clone())
        .unwrap_or_else(store::now_iso);
    profile.updated_at = now;
    state
        .acp
        .set_profile_limit(&profile.id, profile.max_concurrent);

    if existing.is_some() {
        for item in data.profiles.iter_mut() {
            if item.id == profile.id {
                *item = profile.clone();
            }
        }
        if action_changed {
            data.profile_quotas.remove(&profile.id);
        }
    } else {
        data.profiles.push(profile.clone());
    }
    if data.settings.default_model_id.is_none() {
        data.settings.default_model_id = Some(profile.id.clone());
    }
    save_state(&state, &data)?;
    Ok(data.clone())
}

pub async fn delete_profile(
    _app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<SharedData, String> {
    {
        let data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        if data.profiles.len() <= 1 {
            return Err("至少需要保留一个模型代理".to_string());
        }
    }
    let acp = state.acp.clone();
    acp.drop_profile_sessions(&id);

    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    data.profiles.retain(|p| p.id != id);
    data.profile_quotas.remove(&id);
    let fallback = store::resolve_profile(&data, None)
        .map(|p| p.id)
        .ok_or_else(|| "没有可用的模型代理".to_string())?;
    for bot in data.bots.iter_mut() {
        if bot.model_id == id {
            bot.model_id = fallback.clone();
        }
    }
    for conv in data.conversations.iter_mut() {
        if conv.model_id == id {
            conv.model_id = fallback.clone();
        }
    }
    for task in data.tasks.iter_mut() {
        if task.model_id == id {
            task.model_id = fallback.clone();
        }
    }
    if data.settings.default_model_id.as_deref() == Some(id.as_str()) {
        data.settings.default_model_id = Some(fallback);
    }
    save_state(&state, &data)?;
    Ok(data.clone())
}

pub async fn test_profile(
    app: AppHandle,
    profile: AgentProfile,
) -> Result<AgentTestResult, String> {
    Ok(acp::test_profile(&app, &profile).await)
}

pub async fn prepare_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<SharedData, String> {
    let profile = {
        let data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        data.profiles
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
            .ok_or_else(|| "模型代理不存在".to_string())?
    };
    let meta = acp::fetch_profile_meta(&app, &profile).await?;
    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(target) = data.profiles.iter_mut().find(|p| p.id == profile_id) {
        target.cached_meta = Some(meta);
        target.cached_meta_updated_at = Some(store::now_iso());
    }
    save_state(&state, &data)?;
    Ok(data.clone())
}

pub async fn refresh_profile_quota(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<SharedData, String> {
    let profile = {
        let data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        data.profiles
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
            .ok_or_else(|| "模型代理不存在".to_string())?
    };
    let pools = acp::query_profile_quota(&app, &profile).await?;
    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    cache_profile_quota(&mut data, &profile_id, pools);
    save_state(&state, &data)?;
    Ok(data.clone())
}

pub(crate) fn cache_profile_quota(data: &mut AppData, profile_id: &str, pools: Vec<QuotaPool>) {
    data.profile_quotas.insert(
        profile_id.to_string(),
        ProfileQuota {
            pools,
            updated_at: store::now_iso(),
        },
    );
}

/* --------------------------------- settings -------------------------------- */

pub fn save_settings(state: State<'_, AppState>, settings: Settings) -> Result<SharedData, String> {
    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    data.settings = settings;
    save_state(&state, &data)?;
    Ok(data.clone())
}

/* ---------------------------------- chats ---------------------------------- */

pub fn create_conversation_id(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<String, String> {
    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    let profile = store::resolve_profile(&data, Some(profile_id.as_str()))
        .ok_or_else(|| "请先配置一个可用的模型代理".to_string())?;
    let id = store::new_id("conv");
    let now = store::now_iso();
    let conversation = Conversation {
        id: id.clone(),
        title: "新对话".to_string(),
        model_id: profile.id,
        cwd: None,
        messages: Vec::new(),
        meta: None,
        created_at: now.clone(),
        updated_at: now,
    };
    data.conversations.insert(0, conversation);
    save_state(&state, &data)?;
    Ok(id)
}

pub fn create_conversation(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<CreatedConversation, String> {
    let id = create_conversation_id(state, profile_id)?;
    let data = state
        .data
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .to_app_data();
    Ok(CreatedConversation { data, id })
}

pub(crate) fn update_conversation_impl(
    _app: &AppHandle,
    state: &AppState,
    id: String,
    patch: ConversationPatch,
) -> Result<SharedData, String> {
    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    let profile_id = match patch.model_id.as_ref() {
        Some(model_id) => Some(
            store::resolve_profile(&data, Some(model_id.as_str()))
                .map(|p| p.id)
                .ok_or_else(|| "模型代理不存在".to_string())?,
        ),
        None => None,
    };
    let now = store::now_iso();
    let conv = data
        .conversations
        .iter_mut()
        .find(|c| c.id == id)
        .ok_or_else(|| "对话不存在".to_string())?;
    if let Some(title) = patch.title {
        let trimmed = title.trim();
        conv.title = if trimmed.is_empty() {
            "新对话".to_string()
        } else {
            trimmed.to_string()
        };
    }
    if let Some(profile_id) = profile_id {
        conv.model_id = profile_id;
    }
    if let Some(cwd) = patch.cwd {
        conv.cwd = Some(cwd);
    }
    conv.updated_at = now;
    save_state(state, &data)?;
    Ok(data.clone())
}

pub fn update_conversation(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    patch: ConversationPatch,
) -> Result<SharedData, String> {
    update_conversation_impl(&app, &state, id, patch)
}

pub async fn delete_conversation(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<SharedData, String> {
    drop_session_by_target(
        &app,
        &AcpTarget {
            kind: "conversation".into(),
            id: id.clone(),
        },
    )
    .await;
    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    data.conversations.retain(|c| c.id != id);
    save_state(&state, &data)?;
    Ok(data.clone())
}

pub(crate) fn send_message_impl(
    app: &AppHandle,
    state: &AppState,
    conversation_id: String,
    profile_id: String,
    text: String,
    attachments: Vec<Attachment>,
    config_overrides: Option<HashMap<String, Value>>,
) -> Result<SharedData, String> {
    if text.trim().is_empty() && attachments.is_empty() {
        return Err("消息不能为空".to_string());
    }
    acp::validate_attachments(&attachments)?;
    let now = store::now_iso();
    let overrides = config_overrides.unwrap_or_default();
    let (snapshot_data, profile, cwd, meta_prefs, user_message_id, force_fresh) = {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let profile = store::resolve_profile(&data, Some(profile_id.as_str()))
            .ok_or_else(|| "请先配置一个可用的模型代理".to_string())?;
        let (base_meta, conv_cwd, conv_model_id) = {
            let conv = data
                .conversations
                .iter()
                .find(|c| c.id == conversation_id)
                .ok_or_else(|| "对话不存在".to_string())?;
            (conv.meta.clone(), conv.cwd.clone(), conv.model_id.clone())
        };
        let cwd = match conv_cwd {
            Some(path) if !path.trim().is_empty() => {
                let expanded = store::expand_tilde(app, &path);
                if expanded.is_dir() {
                    expanded
                } else {
                    workspace_dir(state)
                }
            }
            _ => workspace_dir(state),
        };
        let profile_changed = match base_meta.as_ref() {
            Some(meta) => {
                !meta_matches_profile(meta, &profile)
                    || meta
                        .binding
                        .as_ref()
                        .is_some_and(|b| b.profile_id != profile.id)
            }
            None => conv_model_id != profile.id,
        };
        let old_model = base_meta
            .as_ref()
            .filter(|meta| meta_matches_profile(meta, &profile))
            .and_then(acp::effective_model_id);
        let desired_model = overrides
            .get("model")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let model_changed = !profile_changed
            && old_model
                .zip(desired_model)
                .is_some_and(|(old, desired)| old != desired);
        let force_fresh = profile_changed || model_changed;
        let meta_prefs = meta_for_profile(base_meta.clone(), &profile, &Some(overrides.clone()));
        let user_message_id = store::new_id("msg");
        {
            let conv = data
                .conversations
                .iter_mut()
                .find(|c| c.id == conversation_id)
                .ok_or_else(|| "对话不存在".to_string())?;
            conv.messages.push(ChatMessage {
                id: user_message_id.clone(),
                role: "user".to_string(),
                content: text.clone(),
                created_at: now.clone(),
                attachments: if attachments.is_empty() {
                    None
                } else {
                    Some(attachments.clone())
                },
                ..Default::default()
            });
            conv.model_id = profile.id.clone();
            conv.meta = Some(meta_prefs.clone());
            conv.updated_at = now.clone();
            if conv.title.trim().is_empty() || conv.title == "新对话" {
                conv.title = store::make_title(&text, "附件对话");
            }
        }
        save_state(state, &data)?;
        (
            data.clone(),
            profile,
            cwd,
            Some(meta_prefs),
            user_message_id,
            force_fresh,
        )
    };

    let req = TurnRequest {
        target: AcpTarget {
            kind: "conversation".into(),
            id: conversation_id,
        },
        profile,
        cwd,
        user_text: text,
        attachments,
        frame: None,
        meta_prefs,
        config_overrides: overrides,
        message_id: store::new_id("assistant"),
        started_at: now,
        user_message_id: Some(user_message_id),
        force_fresh,
        initial_task: None,
        delegation_depth: 0,
    };
    spawn_turn(app, req);
    Ok(snapshot_data)
}

pub fn send_message(
    app: AppHandle,
    state: State<'_, AppState>,
    conversation_id: String,
    profile_id: String,
    text: String,
    attachments: Vec<Attachment>,
    config_overrides: Option<HashMap<String, Value>>,
) -> Result<SharedData, String> {
    send_message_impl(
        &app,
        &state,
        conversation_id,
        profile_id,
        text,
        attachments,
        config_overrides,
    )
}

pub(crate) struct BotMessageReceipt {
    pub data: SharedData,
}

pub(crate) struct BotMessageOptions {
    pub profile_id: Option<String>,
    pub config_overrides: Option<HashMap<String, Value>>,
    pub delegation_depth: usize,
}

pub(crate) fn send_bot_message_with_receipt(
    app: &AppHandle,
    state: &AppState,
    bot_id: String,
    text: String,
    attachments: Vec<Attachment>,
    options: BotMessageOptions,
) -> Result<BotMessageReceipt, String> {
    let BotMessageOptions {
        profile_id,
        config_overrides,
        delegation_depth,
    } = options;
    if text.trim().is_empty() && attachments.is_empty() {
        return Err("消息不能为空".to_string());
    }
    acp::validate_attachments(&attachments)?;
    let now = store::now_iso();
    let overrides = config_overrides.unwrap_or_default();
    let (snapshot_data, profile, cwd, meta_prefs, frame, user_message_id) = {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let bot = data
            .bots
            .iter()
            .find(|b| b.id == bot_id)
            .cloned()
            .ok_or_else(|| "Bot 不存在".to_string())?;
        let desired_profile = profile_id.unwrap_or_else(|| bot.model_id.clone());
        let profile = store::resolve_profile(&data, Some(desired_profile.as_str()))
            .ok_or_else(|| "请先配置一个可用的模型代理".to_string())?;
        let cwd = project_dir(app, &bot.project_path)?;
        let base_meta = data.bot_chats.get(&bot_id).and_then(|t| t.meta.clone());
        let mut meta_prefs =
            meta_for_profile(base_meta.clone(), &profile, &Some(overrides.clone()));
        meta_prefs.binding = None;
        let user_message_id = store::new_id("msg");
        let thread = data
            .bot_chats
            .entry(bot_id.clone())
            .or_insert_with(|| BotChatThread {
                messages: Vec::new(),
                meta: None,
                updated_at: now.clone(),
            });
        thread.messages.push(ChatMessage {
            id: user_message_id.clone(),
            role: "user".to_string(),
            content: text.clone(),
            created_at: now.clone(),
            attachments: if attachments.is_empty() {
                None
            } else {
                Some(attachments.clone())
            },
            ..Default::default()
        });
        thread.meta = Some(meta_prefs.clone());
        thread.updated_at = now.clone();
        if let Some(b) = data.bots.iter_mut().find(|b| b.id == bot_id) {
            b.model_id = profile.id.clone();
            b.updated_at = now.clone();
        }
        save_state(state, &data)?;
        let frame = FrameInfo {
            bot_name: bot.name.clone(),
            bot_role: bot.role.clone(),
            project_path: cwd.to_string_lossy().to_string(),
            protocol: bot.protocol.clone(),
            mode: "chat",
        };
        (
            data.clone(),
            profile,
            cwd,
            Some(meta_prefs),
            frame,
            user_message_id,
        )
    };

    let req = TurnRequest {
        target: AcpTarget {
            kind: "bot_chat".into(),
            id: bot_id,
        },
        profile,
        cwd,
        user_text: text,
        attachments,
        frame: Some(frame),
        meta_prefs,
        config_overrides: overrides,
        message_id: store::new_id("assistant"),
        started_at: now,
        user_message_id: Some(user_message_id.clone()),
        force_fresh: true,
        initial_task: None,
        delegation_depth,
    };
    spawn_turn(app, req);
    Ok(BotMessageReceipt {
        data: snapshot_data,
    })
}

pub(crate) fn send_bot_message_impl(
    app: &AppHandle,
    state: &AppState,
    bot_id: String,
    text: String,
    attachments: Vec<Attachment>,
    profile_id: Option<String>,
    config_overrides: Option<HashMap<String, Value>>,
) -> Result<SharedData, String> {
    send_bot_message_with_receipt(
        app,
        state,
        bot_id,
        text,
        attachments,
        BotMessageOptions {
            profile_id,
            config_overrides,
            delegation_depth: 0,
        },
    )
    .map(|receipt| receipt.data)
}

pub fn send_bot_message(
    app: AppHandle,
    state: State<'_, AppState>,
    bot_id: String,
    text: String,
    attachments: Vec<Attachment>,
    profile_id: Option<String>,
    config_overrides: Option<HashMap<String, Value>>,
) -> Result<SharedData, String> {
    send_bot_message_impl(
        &app,
        &state,
        bot_id,
        text,
        attachments,
        profile_id,
        config_overrides,
    )
}

/* ---------------------------------- tasks ---------------------------------- */

pub(crate) fn normalize_task_tags(tags: Vec<TaskTag>) -> Result<Vec<TaskTag>, String> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for mut tag in tags {
        tag.normalize_value()?;
        tag.label = tag.label.trim().to_owned();
        if let Value::String(value) = &mut tag.value {
            *value = value.trim().to_owned();
            if value.is_empty() {
                continue;
            }
        }
        if !tag.label.is_empty() && seen.insert(tag.clone()) {
            result.push(tag);
        }
    }
    Ok(result)
}

#[allow(clippy::too_many_arguments)]
fn create_task_inner(
    app: AppHandle,
    state: State<'_, AppState>,
    bot_id: String,
    prompt: String,
    tags: Option<Vec<TaskTag>>,
    model_id: Option<String>,
    attachments: Vec<Attachment>,
    config_overrides: Option<HashMap<String, Value>>,
    delegation_depth: usize,
) -> Result<(SharedData, String), String> {
    if prompt.trim().is_empty() {
        return Err("请描述要执行的任务".to_string());
    }
    acp::validate_attachments(&attachments)?;
    let now = store::now_iso();
    let overrides = config_overrides.unwrap_or_default();
    let (
        snapshot_data,
        profile,
        cwd,
        task_id,
        meta_prefs,
        frame,
        prompt_trimmed,
        initial,
        user_message_id,
    ) = {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let bot = data
            .bots
            .iter()
            .find(|b| b.id == bot_id)
            .cloned()
            .ok_or_else(|| "Bot 不存在".to_string())?;
        let desired_profile = model_id.unwrap_or_else(|| bot.model_id.clone());
        let profile = store::resolve_profile(&data, Some(desired_profile.as_str()))
            .ok_or_else(|| "请先配置一个可用的模型代理".to_string())?;
        let cwd = project_dir(&app, &bot.project_path)?;
        let task_id = store::new_id("task");
        let prompt_trimmed = prompt.trim().to_string();
        let meta_prefs = meta_for_profile(None, &profile, &Some(overrides.clone()));
        let initial_tags = normalize_task_tags(tags.unwrap_or_default())?;
        let initial = crate::task_metadata::InitialTaskMetadata::new(
            &prompt_trimmed,
            profile.command.trim() == "codex-acp",
        );
        let user_message_id = store::new_id("msg");
        let task = Task {
            id: task_id.clone(),
            bot_id: bot.id.clone(),
            title: initial.title.clone(),
            prompt: prompt_trimmed.clone(),
            tags: initial_tags,
            messages: vec![ChatMessage {
                id: user_message_id.clone(),
                role: "user".to_string(),
                content: prompt_trimmed.clone(),
                created_at: now.clone(),
                attachments: if attachments.is_empty() {
                    None
                } else {
                    Some(attachments.clone())
                },
                ..Default::default()
            }],
            model_id: profile.id.clone(),
            status: "queued".to_string(),
            created_at: now.clone(),
            updated_at: now.clone(),
            started_at: None,
            finished_at: None,
            result: String::new(),
            error: None,
            stop_reason: None,
            duration_ms: None,
            usage: None,
            steps: Vec::new(),
            plan: Vec::new(),
            subagents: Vec::new(),
            pending_permission: None,
            permission_history: Vec::new(),
            attachments: attachments.clone(),
            meta: Some(meta_prefs.clone()),
            session_id: None,
            agent_name: None,
            undelivered_user_message_id: None,
        };
        data.tasks.insert(0, task);
        if let Some(b) = data.bots.iter_mut().find(|b| b.id == bot.id) {
            b.updated_at = now.clone();
        }
        save_state(&state, &data)?;
        let frame = FrameInfo {
            bot_name: bot.name.clone(),
            bot_role: bot.role.clone(),
            project_path: cwd.to_string_lossy().to_string(),
            protocol: bot.protocol.clone(),
            mode: "task",
        };
        (
            data.clone(),
            profile,
            cwd,
            task_id,
            meta_prefs,
            frame,
            prompt_trimmed,
            initial,
            user_message_id,
        )
    };

    let req = TurnRequest {
        target: AcpTarget {
            kind: "task".into(),
            id: task_id.clone(),
        },
        profile,
        cwd,
        user_text: prompt_trimmed,
        attachments,
        frame: Some(frame),
        meta_prefs: Some(meta_prefs),
        config_overrides: overrides,
        message_id: store::new_id("assistant"),
        started_at: now,
        user_message_id: Some(user_message_id),
        force_fresh: false,
        initial_task: Some(initial),
        delegation_depth,
    };
    spawn_turn(&app, req);

    Ok((snapshot_data, task_id))
}

#[allow(clippy::too_many_arguments)]
pub fn create_task(
    app: AppHandle,
    state: State<'_, AppState>,
    bot_id: String,
    prompt: String,
    tags: Option<Vec<TaskTag>>,
    model_id: Option<String>,
    attachments: Vec<Attachment>,
    config_overrides: Option<HashMap<String, Value>>,
) -> Result<SharedData, String> {
    create_task_inner(
        app,
        state,
        bot_id,
        prompt,
        tags,
        model_id,
        attachments,
        config_overrides,
        0,
    )
    .map(|(data, _)| data)
}

/// Creates a task on another Bot's board for an inter-Bot delegation. The
/// caller supplies the already-prepared task prompt and tags; the task turn
/// carries the delegation depth that bounds recursive Bot-to-Bot calls.
pub(crate) fn create_delegated_task(
    app: &AppHandle,
    state: &AppState,
    bot_id: String,
    prompt: String,
    tags: Vec<TaskTag>,
    delegation_depth: usize,
) -> Result<(SharedData, String), String> {
    create_task_inner(
        app.clone(),
        State::new(state),
        bot_id,
        prompt,
        Some(tags),
        None,
        Vec::new(),
        None,
        delegation_depth,
    )
}

pub fn update_task_tags(
    state: State<'_, AppState>,
    task_id: String,
    tags: Vec<TaskTag>,
) -> Result<SharedData, String> {
    let tags = normalize_task_tags(tags)?;
    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    let index = data
        .tasks
        .iter()
        .position(|task| task.id == task_id)
        .ok_or_else(|| "任务不存在".to_string())?;
    save_task_tags(&state, &mut data, index, tags)?;
    Ok(data.clone())
}

/// Both editor replacements and MCP patches commit normalized tags under the caller's data lock.
pub(crate) fn save_task_tags(
    state: &AppState,
    data: &mut AppData,
    index: usize,
    tags: Vec<TaskTag>,
) -> Result<bool, String> {
    let task = &mut data.tasks[index];
    if task.tags == tags {
        return Ok(false);
    }
    // Even two edits in the same millisecond must invalidate the previous expectedUpdatedAt.
    let now = Utc::now();
    let next = chrono::DateTime::parse_from_rfc3339(&task.updated_at)
        .ok()
        .and_then(|last| last.checked_add_signed(ChronoDuration::milliseconds(1)))
        .map(|value| value.with_timezone(&Utc).max(now))
        .unwrap_or(now);
    let previous_tags = std::mem::replace(&mut task.tags, tags);
    let previous_time = std::mem::replace(
        &mut task.updated_at,
        next.to_rfc3339_opts(SecondsFormat::Millis, true),
    );
    if let Err(error) = save_state(state, data) {
        // A later ACP event must not inadvertently persist an edit the user saw fail.
        let task = &mut data.tasks[index];
        task.tags = previous_tags;
        task.updated_at = previous_time;
        return Err(error);
    }
    Ok(true)
}

// A follow-up may steer the current turn. Only clear the per-turn snapshot
// when queuing a new turn, leaving prior assistant messages untouched.
fn queue_task_if_idle(task: &mut Task, active: bool, model_id: &str) {
    task.undelivered_user_message_id = None;
    if active {
        return;
    }
    task.status = "queued".to_string();
    task.result.clear();
    task.error = None;
    task.stop_reason = None;
    task.duration_ms = None;
    task.usage = None;
    task.steps.clear();
    task.plan.clear();
    task.subagents.clear();
    task.pending_permission = None;
    task.permission_history.clear();
    task.started_at = None;
    task.finished_at = None;
    task.agent_name = None;
    task.model_id = model_id.to_owned();
}

pub(crate) fn send_task_message_impl(
    app: &AppHandle,
    state: &AppState,
    task_id: String,
    text: String,
    attachments: Vec<Attachment>,
    profile_id: Option<String>,
    config_overrides: Option<HashMap<String, Value>>,
) -> Result<SharedData, String> {
    if text.trim().is_empty() && attachments.is_empty() {
        return Err("消息不能为空".to_string());
    }
    acp::validate_attachments(&attachments)?;
    let now = store::now_iso();
    let overrides = config_overrides.unwrap_or_default();
    let target = AcpTarget {
        kind: "task".into(),
        id: task_id.clone(),
    };
    let active = app.state().acp.has_active_turn(&target);
    let live_meta = if active {
        None
    } else {
        let state_ref = app.state();
        let profile_for_live = {
            let data = state_ref
                .data
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            data.tasks
                .iter()
                .find(|task| task.id == task_id)
                .and_then(|task| {
                    let desired = profile_id.clone().unwrap_or_else(|| task.model_id.clone());
                    store::resolve_profile(&data, Some(desired.as_str()))
                })
        };
        profile_for_live.and_then(|profile| {
            state_ref
                .acp
                .live_meta_for_target(&profile.name, &profile.id, &target)
        })
    };
    let (
        snapshot_data,
        profile,
        cwd,
        meta_prefs,
        effective_overrides,
        frame,
        user_message_id,
        force_fresh,
    ) = {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let existing = data
            .tasks
            .iter()
            .find(|t| t.id == task_id)
            .cloned()
            .ok_or_else(|| "任务不存在".to_string())?;
        let bot = data
            .bots
            .iter()
            .find(|b| b.id == existing.bot_id)
            .cloned()
            .ok_or_else(|| "任务所属的 Bot 已被删除".to_string())?;
        let desired_profile = profile_id.unwrap_or_else(|| existing.model_id.clone());
        let profile = store::resolve_profile(&data, Some(desired_profile.as_str()))
            .ok_or_else(|| "请先配置一个可用的模型代理".to_string())?;
        let cwd = project_dir(app, &bot.project_path)?;
        let mut base_meta = existing.meta.clone();
        if base_meta
            .as_ref()
            .and_then(|meta| meta.binding.as_ref())
            .is_none()
        {
            if let Some(session_id) = existing
                .session_id
                .clone()
                .filter(|id| !id.trim().is_empty())
            {
                let mut legacy_meta = base_meta.take().unwrap_or_default();
                let owner = legacy_meta
                    .profile_id
                    .clone()
                    .unwrap_or_else(|| existing.model_id.clone());
                legacy_meta.binding = Some(SessionBinding {
                    session_id,
                    profile_id: owner,
                    cwd: std::fs::canonicalize(&cwd)
                        .unwrap_or_else(|_| cwd.clone())
                        .to_string_lossy()
                        .to_string(),
                    model_id: None,
                    synced_user_ids: Vec::new(),
                    legacy: true,
                    legacy_verify_ids: None,
                    frame_delivered: false,
                    history_injected: false,
                });
                base_meta = Some(legacy_meta);
            }
        }
        let profile_changed = match existing.meta.as_ref() {
            Some(meta) => {
                !meta_matches_profile(meta, &profile)
                    || meta
                        .binding
                        .as_ref()
                        .is_some_and(|b| b.profile_id != profile.id)
            }
            None => existing.model_id != profile.id,
        };
        let old_model_meta = live_meta
            .as_ref()
            .filter(|meta| meta_matches_profile(meta, &profile))
            .or_else(|| {
                existing
                    .meta
                    .as_ref()
                    .filter(|meta| meta_matches_profile(meta, &profile))
            });
        let old_model = old_model_meta.and_then(acp::effective_model_id);
        let desired_model = overrides
            .get("model")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let model_changed = !profile_changed
            && old_model
                .zip(desired_model.clone())
                .is_some_and(|(old, desired)| old != desired);
        let force_fresh = profile_changed || model_changed;
        let effective_overrides = if active || force_fresh {
            overrides.clone()
        } else if let Some(meta) = live_meta.as_ref().or(existing.meta.as_ref()) {
            // The picker always carries the current model; an idle follow-up that only changes
            // reasoning effort must not re-apply (and potentially reset) the same model. Compare
            // against the live session's actually applied config first so a rejected earlier
            // request cannot poison the filtering basis.
            acp::changed_config_overrides(meta, &overrides)
        } else {
            overrides.clone()
        };
        let meta_prefs = meta_for_profile(base_meta, &profile, &Some(effective_overrides.clone()));
        let user_message_id = store::new_id("msg");
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == task_id)
            .ok_or_else(|| "任务不存在".to_string())?;
        queue_task_if_idle(task, active, &profile.id);
        // A running task keeps its active session config until the queued turn actually applies
        // its own overrides before prompting; do not publish the next turn's choices early.
        if !active || overrides.is_empty() {
            task.meta = Some(meta_prefs.clone());
        }
        task.updated_at = now.clone();
        task.messages.push(ChatMessage {
            id: user_message_id.clone(),
            role: "user".to_string(),
            content: text.clone(),
            created_at: now.clone(),
            attachments: if attachments.is_empty() {
                None
            } else {
                Some(attachments.clone())
            },
            ..Default::default()
        });
        let frame = FrameInfo {
            bot_name: bot.name.clone(),
            bot_role: bot.role.clone(),
            project_path: cwd.to_string_lossy().to_string(),
            protocol: bot.protocol.clone(),
            mode: "task",
        };
        save_state(state, &data)?;
        (
            data.clone(),
            profile,
            cwd,
            meta_prefs,
            effective_overrides,
            frame,
            user_message_id,
            force_fresh,
        )
    };

    let req = TurnRequest {
        target: AcpTarget {
            kind: "task".into(),
            id: task_id,
        },
        profile,
        cwd,
        user_text: text,
        attachments,
        frame: Some(frame),
        meta_prefs: Some(meta_prefs),
        config_overrides: effective_overrides,
        message_id: store::new_id("assistant"),
        started_at: now,
        user_message_id: Some(user_message_id),
        force_fresh,
        initial_task: None,
        delegation_depth: 0,
    };
    spawn_turn(app, req);
    Ok(snapshot_data)
}

pub fn send_task_message(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    text: String,
    attachments: Vec<Attachment>,
    profile_id: Option<String>,
    config_overrides: Option<HashMap<String, Value>>,
) -> Result<SharedData, String> {
    send_task_message_impl(
        &app,
        &state,
        task_id,
        text,
        attachments,
        profile_id,
        config_overrides,
    )
}

pub(crate) async fn retry_task_impl(
    app: &AppHandle,
    state: &AppState,
    task_id: String,
) -> Result<SharedData, String> {
    let task_for_retry = {
        let data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        data.tasks.iter().find(|t| t.id == task_id).cloned()
    };
    let Some(task_for_retry) = task_for_retry else {
        return Err("任务不存在".to_string());
    };
    // An appended message that failed during explicit session restore was never delivered; retry
    // that exact message and its attachments instead of resending the original task prompt.
    let (retry_text, retry_attachments) = match task_for_retry
        .undelivered_user_message_id
        .as_deref()
        .and_then(|user_id| {
            task_for_retry
                .messages
                .iter()
                .find(|message| message.role == "user" && message.id == user_id)
        }) {
        Some(message) => (
            message.content.clone(),
            message.attachments.clone().unwrap_or_default(),
        ),
        None => (
            task_for_retry.prompt.clone(),
            task_for_retry.attachments.clone(),
        ),
    };
    // Retrying is just another user turn in the same task conversation.
    send_task_message_impl(
        app,
        state,
        task_id,
        retry_text,
        retry_attachments,
        Some(task_for_retry.model_id),
        None,
    )
}

pub async fn retry_task(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
) -> Result<SharedData, String> {
    retry_task_impl(&app, &state, task_id).await
}

pub(crate) async fn complete_task_impl(
    app: &AppHandle,
    state: &AppState,
    task_id: String,
) -> Result<SharedData, String> {
    let snapshot = {
        let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
        let now = store::now_iso();
        let task = data
            .tasks
            .iter_mut()
            .find(|t| t.id == task_id)
            .ok_or_else(|| "任务不存在".to_string())?;
        if task.status == "done" {
            return Ok(data.clone());
        }
        let was_review = task.status == "review";
        if task.result.trim().is_empty() {
            task.result = "已直接完成。".to_string();
        }
        task.status = "done".to_string();
        task.error = None;
        task.stop_reason = Some("manual".to_string());
        task.pending_permission = None;
        task.finished_at = Some(now.clone());
        task.updated_at = now.clone();
        let content = task.result.clone();
        let agent_name = task.agent_name.clone();
        for child in task.subagents.iter_mut() {
            if child.status == "running" {
                child.status = "cancelled".to_string();
                child.updated_at = Some(now.clone());
                let line = "状态：已取消".to_string();
                if child.logs.last() != Some(&line) {
                    child.logs.push(line);
                }
            }
        }
        let subagents = if task.subagents.is_empty() {
            None
        } else {
            Some(task.subagents.clone())
        };
        // Confirming a reviewed result must not duplicate the deliverables in the conversation.
        if !was_review {
            task.messages.push(ChatMessage {
                id: store::new_id("msg"),
                role: "assistant".to_string(),
                content,
                created_at: now.clone(),
                status: Some("done".to_string()),
                stop_reason: Some("manual".to_string()),
                subagents,
                agent_name,
                ..Default::default()
            });
        }
        save_state(state, &data)?;
        data.clone()
    };
    let target = AcpTarget {
        kind: "task".into(),
        id: task_id,
    };
    state.acp.cancel_target(app, &target).await;
    Ok(snapshot)
}

pub async fn complete_task(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
) -> Result<SharedData, String> {
    complete_task_impl(&app, &state, task_id).await
}

pub async fn delete_task(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
) -> Result<SharedData, String> {
    drop_session_by_target(
        &app,
        &AcpTarget {
            kind: "task".into(),
            id: task_id.clone(),
        },
    )
    .await;
    let mut data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    data.tasks.retain(|t| t.id != task_id);
    save_state(&state, &data)?;
    Ok(data.clone())
}

/* ------------------------------ session control ----------------------------- */

pub async fn cancel_target(
    app: AppHandle,
    state: State<'_, AppState>,
    target: AcpTarget,
) -> Result<(), String> {
    let manager: AcpManager = state.acp.clone();
    manager.cancel_target(&app, &target).await;
    Ok(())
}

pub async fn answer_permission(
    app: AppHandle,
    state: State<'_, AppState>,
    target: AcpTarget,
    request_id: String,
    option_id: Option<String>,
) -> Result<(), String> {
    let manager = state.acp.clone();
    manager
        .answer_permission(&app, &target, &request_id, option_id)
        .await
}

pub async fn set_config_option(
    app: AppHandle,
    state: State<'_, AppState>,
    target: AcpTarget,
    config_id: String,
    value: Value,
) -> Result<(), String> {
    let manager = state.acp.clone();
    manager
        .set_config_option(&app, &target, &config_id, value)
        .await
}

pub async fn set_session_model(
    app: AppHandle,
    state: State<'_, AppState>,
    target: AcpTarget,
    model_id: String,
) -> Result<(), String> {
    let manager = state.acp.clone();
    manager.set_session_model(&app, &target, &model_id).await
}

pub async fn set_session_mode(
    app: AppHandle,
    state: State<'_, AppState>,
    target: AcpTarget,
    mode_id: String,
) -> Result<(), String> {
    let manager = state.acp.clone();
    manager.set_session_mode(&app, &target, &mode_id).await
}

/* ------------------------------- filesystem -------------------------------- */

fn read_git_branch(project: &Path) -> Option<String> {
    let dot_git = project.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else if dot_git.is_file() {
        let content = std::fs::read_to_string(&dot_git).ok()?;
        let line = content
            .lines()
            .find(|l| l.trim_start().starts_with("gitdir:"))?;
        let rel = line.trim_start().trim_start_matches("gitdir:").trim();
        let candidate = PathBuf::from(rel);
        if candidate.is_absolute() {
            candidate
        } else {
            project.join(candidate)
        }
    } else {
        return None;
    };
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let trimmed = head.trim();
    if let Some(reference) = trimmed.strip_prefix("ref:") {
        let reference = reference.trim();
        return Some(
            reference
                .rsplit('/')
                .next()
                .unwrap_or(reference)
                .to_string(),
        );
    }
    if trimmed.len() >= 7 {
        return Some(trimmed.chars().take(7).collect());
    }
    None
}

fn read_excerpt(path: &Path, max_chars: usize) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return None;
    }
    let excerpt: String = trimmed.chars().take(max_chars).collect();
    if trimmed.chars().count() > max_chars {
        Some(format!("{excerpt}…"))
    } else {
        Some(excerpt)
    }
}

pub fn inspect_project(app: AppHandle, path: String) -> ProjectInfo {
    let input_path = path;
    let expanded = store::expand_tilde(&app, &input_path);
    let fallback_name = expanded
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "project".to_string());

    if !expanded.exists() || !expanded.is_dir() {
        return ProjectInfo {
            path: input_path,
            name: fallback_name,
            exists: false,
            is_dir: false,
            is_git: false,
            git_branch: None,
            has_agents_md: false,
            agents_md_excerpt: None,
            readme_excerpt: None,
            file_count: 0,
            top_entries: Vec::new(),
        };
    }

    let path = std::fs::canonicalize(&expanded).unwrap_or(expanded);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or(fallback_name);
    let git_branch = read_git_branch(&path);
    let is_git = path.join(".git").exists();

    let agents_path = ["AGENTS.md", "agents.md"]
        .iter()
        .map(|f| path.join(f))
        .find(|p| p.is_file());
    let has_agents_md = agents_path.is_some();
    let agents_md_excerpt = agents_path.as_ref().and_then(|p| read_excerpt(p, 700));

    let readme_path = ["README.md", "readme.md", "README.txt"]
        .iter()
        .map(|f| path.join(f))
        .find(|p| p.is_file());
    let readme_excerpt = readme_path.as_ref().and_then(|p| read_excerpt(p, 220));

    let mut entries: Vec<(bool, String)> = Vec::new();
    let mut file_count = 0usize;
    if let Ok(read_dir) = std::fs::read_dir(&path) {
        for entry in read_dir.flatten() {
            let entry_name = entry.file_name().to_string_lossy().to_string();
            if entry_name.starts_with('.')
                || matches!(entry_name.as_str(), "node_modules" | "dist" | "target")
            {
                continue;
            }
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let label = if is_dir {
                format!("{entry_name}/")
            } else {
                entry_name
            };
            entries.push((is_dir, label));
            file_count += 1;
        }
    }
    entries.sort_by(|a, b| match (a.0, b.0) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.1.to_lowercase().cmp(&b.1.to_lowercase()),
    });
    let top_entries: Vec<String> = entries.into_iter().take(8).map(|(_, name)| name).collect();

    ProjectInfo {
        path: path.to_string_lossy().to_string(),
        name,
        exists: true,
        is_dir: true,
        is_git,
        git_branch,
        has_agents_md,
        agents_md_excerpt,
        readme_excerpt,
        file_count,
        top_entries,
    }
}

// Resolve the same directory used by the send commands, even before the
// first message creates a conversation or a Bot chat thread. No caller-supplied root.
fn attachment_root(app: &AppHandle, target: Option<&AcpTarget>) -> Result<PathBuf, String> {
    let state = app.state();
    let Some(target) = target else {
        return Ok(workspace_dir(&state));
    };
    let data = state.data.lock().unwrap_or_else(|error| error.into_inner());
    let bot_id = match target.kind.as_str() {
        "conversation" => {
            let cwd = data
                .conversations
                .iter()
                .find(|c| c.id == target.id)
                .ok_or("对话不存在")?
                .cwd
                .clone();
            drop(data);
            return Ok(cwd
                .filter(|path| !path.trim().is_empty())
                .map(|path| store::expand_tilde(app, &path))
                .filter(|path| path.is_dir())
                .unwrap_or_else(|| workspace_dir(&state)));
        }
        "task" => {
            &data
                .tasks
                .iter()
                .find(|t| t.id == target.id)
                .ok_or("任务不存在")?
                .bot_id
        }
        "bot_chat" => &target.id,
        _ => return Err("不支持的目标类型".into()),
    };
    let path = data
        .bots
        .iter()
        .find(|bot| &bot.id == bot_id)
        .ok_or("Bot 不存在")?
        .project_path
        .clone();
    drop(data);
    project_dir(app, &path)
}

pub async fn search_project_files(
    app: AppHandle,
    target: Option<AcpTarget>,
    query: String,
) -> Result<Vec<String>, String> {
    let runtime = app.runtime.clone();
    let app = app.clone();
    runtime
        .spawn_blocking(move || {
            let root = attachment_root(&app, target.as_ref())?;
            crate::project_files::search(&root, &query)
        })
        .await
        .map_err(|e| e.to_string())?
}

pub async fn prepare_project_attachment(
    app: AppHandle,
    target: Option<AcpTarget>,
    path: String,
) -> Result<Attachment, String> {
    let runtime = app.runtime.clone();
    let app = app.clone();
    runtime
        .spawn_blocking(move || {
            let root = attachment_root(&app, target.as_ref())?;
            crate::project_files::prepare(&root, &path)
        })
        .await
        .map_err(|e| e.to_string())?
}

pub async fn prepare_attachments(
    app: AppHandle,
    paths: Vec<String>,
) -> Result<Vec<Attachment>, String> {
    if paths.len() > acp::MAX_ATTACHMENTS {
        return Err(format!("最多添加 {} 个附件", acp::MAX_ATTACHMENTS));
    }
    let runtime = app.runtime.clone();
    let app = app.clone();
    runtime
        .spawn_blocking(move || {
            paths
                .iter()
                .map(|raw| acp::attachment_from_path(&store::expand_tilde(&app, raw)))
                .collect()
        })
        .await
        .map_err(|e| e.to_string())?
}

pub(crate) fn validate_external_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    let lower = trimmed.to_lowercase();
    if trimmed.is_empty()
        || trimmed.chars().any(char::is_control)
        || !(lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("mailto:"))
    {
        return Err("仅支持打开 http / https / mailto 链接".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn open_path(app: AppHandle, path: String) -> Result<(), String> {
    let expanded = store::expand_tilde(&app, &path);
    if !expanded.exists() {
        return Err(format!("路径不存在：{}", expanded.display()));
    }
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("explorer");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    command
        .arg(&expanded)
        .spawn()
        .map_err(|e| format!("无法打开路径：{e}"))?;
    Ok(())
}

pub fn open_url(url: String) -> Result<(), String> {
    let url = validate_external_url(&url)?;
    open_external_url(&url)
}

#[cfg(target_os = "windows")]
fn open_external_url(url: &str) -> Result<(), String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    // Keep links from agent output out of cmd.exe, including query strings containing '&'.
    let wide_url: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: The validated URL has no embedded NUL, and the buffer stays alive for the call.
    // Null arguments use the system default action, without passing extra command arguments.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            null(),
            wide_url.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result <= 32 {
        return Err(format!("无法打开链接：Windows Shell 错误 {result}"));
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn open_external_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    command
        .arg(url)
        .spawn()
        .map_err(|e| format!("无法打开链接：{e}"))?;
    Ok(())
}

pub fn read_local_image(app: AppHandle, path: String) -> Result<String, String> {
    const MAX_IMAGE_BYTES: u64 = 12 * 1024 * 1024;
    let expanded = store::expand_tilde(&app, &path);
    let metadata =
        std::fs::metadata(&expanded).map_err(|_| format!("图片不存在：{}", expanded.display()))?;
    if !metadata.is_file() {
        return Err(format!("不是可读取的图片文件：{}", expanded.display()));
    }
    if metadata.len() > MAX_IMAGE_BYTES {
        return Err("图片超过 12 MB，无法在聊天中预览，请点击直接打开".to_string());
    }
    let mime = acp::image_mime_from_ext(&expanded)
        .ok_or_else(|| "不支持预览该文件格式，请点击直接打开".to_string())?;
    let bytes = std::fs::read(&expanded).map_err(|e| format!("读取图片失败：{e}"))?;
    Ok(format!("data:{mime};base64,{}", BASE64.encode(bytes)))
}

pub(crate) const MAX_MARKDOWN_PREVIEW_BYTES: u64 = 1024 * 1024;
const MARKDOWN_PREVIEW_ONLY_ERROR: &str = "仅支持预览普通 Markdown（.md / .markdown）文件";
const MARKDOWN_PREVIEW_TOO_LARGE_ERROR: &str = "Markdown 文件超过 1 MB 预览上限，请用系统应用打开";
const MARKDOWN_PREVIEW_NOT_TEXT_ERROR: &str = "文件不是有效的 UTF-8 文本文件";

fn is_markdown_preview_path(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    // Normalize case before comparing so `.MD` and `.Markdown` match while
    // doubled/compound extensions such as `README.md.exe` are rejected.
    let normalized = extension.to_ascii_lowercase();
    matches!(normalized.as_str(), "md" | "markdown")
}

/// Reads a local Markdown preview without invoking a shell or accepting
/// non-regular files (FIFOs, devices, symlinks, directories).
pub(crate) fn read_markdown_preview_file(expanded: &Path) -> Result<String, String> {
    use std::io::Read;

    let metadata = std::fs::symlink_metadata(expanded)
        .map_err(|_| format!("路径不存在：{}", expanded.display()))?;
    if !metadata.file_type().is_file() || !is_markdown_preview_path(expanded) {
        return Err(MARKDOWN_PREVIEW_ONLY_ERROR.to_string());
    }
    if metadata.len() > MAX_MARKDOWN_PREVIEW_BYTES {
        return Err(MARKDOWN_PREVIEW_TOO_LARGE_ERROR.to_string());
    }

    let file = std::fs::File::open(expanded).map_err(|e| format!("读取 Markdown 文件失败：{e}"))?;
    let opened = file
        .metadata()
        .map_err(|e| format!("读取 Markdown 文件失败：{e}"))?;
    if !opened.is_file() {
        return Err(MARKDOWN_PREVIEW_ONLY_ERROR.to_string());
    }
    if opened.len() > MAX_MARKDOWN_PREVIEW_BYTES {
        return Err(MARKDOWN_PREVIEW_TOO_LARGE_ERROR.to_string());
    }

    // Bound the read as well, in case the file grows or is replaced after the
    // metadata checks above.
    let mut bytes = Vec::new();
    file.take(MAX_MARKDOWN_PREVIEW_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("读取 Markdown 文件失败：{e}"))?;
    if bytes.len() as u64 > MAX_MARKDOWN_PREVIEW_BYTES {
        return Err(MARKDOWN_PREVIEW_TOO_LARGE_ERROR.to_string());
    }
    if bytes.contains(&0) {
        return Err(MARKDOWN_PREVIEW_NOT_TEXT_ERROR.to_string());
    }
    String::from_utf8(bytes).map_err(|_| MARKDOWN_PREVIEW_NOT_TEXT_ERROR.to_string())
}

pub fn read_local_markdown(app: AppHandle, path: String) -> Result<String, String> {
    let expanded = store::expand_tilde(&app, &path);
    read_markdown_preview_file(&expanded)
}

#[allow(dead_code)]
fn _json_helper() -> Value {
    json!({})
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn profile(id: &str, name: &str) -> AgentProfile {
        AgentProfile {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            command: "echo".into(),
            args: vec![],
            env: vec![],
            proxy: String::new(),
            accent: "sky".into(),
            enabled: true,
            max_concurrent: 5,
            is_demo: false,
            cached_meta: None,
            cached_meta_updated_at: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn child_counts_reset_on_queue_but_not_during_steering_or_in_history() {
        let child = ChildAgent {
            id: "worker".into(),
            status: "running".into(),
            ..Default::default()
        };
        let mut task = Task {
            status: "running".into(),
            subagents: vec![child],
            ..Default::default()
        };
        queue_task_if_idle(&mut task, true, "agent");
        assert_eq!(task.status, "running");
        assert_eq!(task.subagents[0].id, "worker");

        task.status = "review".into();
        task.subagents[0].status = "done".into();
        task.messages.push(ChatMessage {
            role: "assistant".into(),
            subagents: Some(task.subagents.clone()),
            ..Default::default()
        });
        queue_task_if_idle(&mut task, false, "agent");
        assert_eq!(task.status, "queued");
        assert!(task.subagents.is_empty());
        let previous = task.messages[0].subagents.as_ref().unwrap();
        assert_eq!(previous[0].id, "worker");
        assert_eq!(previous[0].status, "done");
    }

    #[test]
    fn prompt_blocks_include_frame_only_for_a_new_acp_session() {
        let req = TurnRequest {
            target: AcpTarget {
                kind: "task".into(),
                id: "task_1".into(),
            },
            profile: profile("profile_forge", "Forge"),
            cwd: PathBuf::from("/tmp/aurora-web"),
            user_text: "后台管理的默认邮箱和密码是什么？".into(),
            attachments: vec![Attachment {
                id: "att_notes".into(),
                name: "notes.txt".into(),
                mime: "text/plain".into(),
                kind: "text".into(),
                text: Some("默认邮箱：admin@example.com".into()),
                ..Default::default()
            }],
            frame: Some(FrameInfo {
                bot_name: "Forge".into(),
                bot_role: "前端工程".into(),
                project_path: "/tmp/aurora-web".into(),
                protocol: "遵循 AGENTS.md".into(),
                mode: "task",
            }),
            meta_prefs: None,
            config_overrides: HashMap::new(),
            message_id: "assistant_1".into(),
            started_at: "2026-01-01T00:00:00Z".into(),
            user_message_id: None,
            force_fresh: false,
            initial_task: None,
            delegation_depth: 0,
        };

        let fresh = req.prompt_blocks(false);
        assert_eq!(fresh.len(), 3);
        assert!(fresh[0]["text"]
            .as_str()
            .unwrap()
            .starts_with("[Nookmoor Bot 执行上下文]"));
        assert!(fresh[1]["text"]
            .as_str()
            .unwrap()
            .starts_with("附件：notes.txt"));
        assert_eq!(fresh[2]["text"], req.user_text);

        let follow_up = req.prompt_blocks(true);
        assert_eq!(follow_up.len(), 2);
        assert_eq!(follow_up[0]["text"], req.user_text);
        assert!(follow_up[1]["text"]
            .as_str()
            .unwrap()
            .starts_with("附件：notes.txt"));
        assert!(follow_up.iter().all(|block| {
            !block["text"]
                .as_str()
                .unwrap_or("")
                .contains("[Nookmoor Bot 执行上下文]")
        }));
    }

    #[test]
    fn meta_for_profile_merges_overrides_on_a_fresh_session() {
        let codex = profile("profile_codex", "Codex");
        let mut overrides = HashMap::new();
        overrides.insert("model".into(), json!("gpt-5-codex"));
        let meta = meta_for_profile(None, &codex, &Some(overrides));
        assert_eq!(meta.profile_id.as_deref(), Some("profile_codex"));
        assert_eq!(meta.config_values.unwrap()["model"], json!("gpt-5-codex"));
    }

    #[test]
    fn meta_for_profile_keeps_same_agent_preferences() {
        let codex = profile("profile_codex", "Codex");
        let existing = SessionMeta {
            profile_id: Some("profile_codex".into()),
            config_values: Some(HashMap::from([("mode".into(), json!("auto"))])),
            ..Default::default()
        };
        let mut overrides = HashMap::new();
        overrides.insert("model".into(), json!("gpt-5-codex"));
        let meta = meta_for_profile(Some(existing), &codex, &Some(overrides));
        let values = meta.config_values.unwrap();
        assert_eq!(values.get("mode"), Some(&json!("auto")));
        assert_eq!(values.get("model"), Some(&json!("gpt-5-codex")));
    }

    #[test]
    fn meta_for_profile_drops_stale_options_when_switching_agents() {
        let opencode = profile("profile_opencode", "OpenCode");
        let existing = SessionMeta {
            profile_id: Some("profile_codex".into()),
            agent_name: Some("Codex".into()),
            config_values: Some(HashMap::from([
                ("mode".into(), json!("auto")),
                ("model".into(), json!("gpt-5-codex")),
            ])),
            ..Default::default()
        };
        let mut overrides = HashMap::new();
        overrides.insert("model".into(), json!("demo-2.5-pro"));
        let meta = meta_for_profile(Some(existing), &opencode, &Some(overrides));
        assert_eq!(meta.profile_id.as_deref(), Some("profile_opencode"));
        let values = meta.config_values.unwrap();
        assert!(!values.contains_key("mode"));
        assert_eq!(values.get("model"), Some(&json!("demo-2.5-pro")));
    }

    #[test]
    fn markdown_preview_reads_regular_markdown_files_case_insensitively() {
        let dir = tempfile::tempdir().unwrap();
        for (name, content) in [
            ("README.md", "# 标题\n\n正文\n"),
            ("GUIDE.MD", "Uppercase extension"),
            ("Notes.Markdown", "Mixed case extension"),
        ] {
            let path = dir.path().join(name);
            std::fs::write(&path, content).unwrap();
            assert_eq!(read_markdown_preview_file(&path).unwrap(), content);
        }
    }

    #[test]
    fn markdown_preview_rejects_non_markdown_directories_symlinks_and_special_names() {
        let dir = tempfile::tempdir().unwrap();

        let text = dir.path().join("notes.txt");
        std::fs::write(&text, "# not markdown").unwrap();
        assert_eq!(
            read_markdown_preview_file(&text).unwrap_err(),
            MARKDOWN_PREVIEW_ONLY_ERROR
        );

        let compound = dir.path().join("README.md.exe");
        std::fs::write(&compound, "markdown-looking binary").unwrap();
        assert_eq!(
            read_markdown_preview_file(&compound).unwrap_err(),
            MARKDOWN_PREVIEW_ONLY_ERROR
        );

        let no_ext = dir.path().join("README");
        std::fs::write(&no_ext, "# no extension").unwrap();
        assert_eq!(
            read_markdown_preview_file(&no_ext).unwrap_err(),
            MARKDOWN_PREVIEW_ONLY_ERROR
        );

        let hidden = dir.path().join(".md");
        std::fs::write(&hidden, "# hidden markdown name").unwrap();
        assert_eq!(
            read_markdown_preview_file(&hidden).unwrap_err(),
            MARKDOWN_PREVIEW_ONLY_ERROR
        );

        let folder = dir.path().join("folder.md");
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(
            read_markdown_preview_file(&folder).unwrap_err(),
            MARKDOWN_PREVIEW_ONLY_ERROR
        );

        #[cfg(unix)]
        {
            let target = dir.path().join("target.md");
            std::fs::write(&target, "# target").unwrap();
            let link = dir.path().join("link.md");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            assert_eq!(
                read_markdown_preview_file(&link).unwrap_err(),
                MARKDOWN_PREVIEW_ONLY_ERROR
            );
        }
    }

    #[test]
    fn markdown_preview_enforces_size_and_text_validation() {
        let dir = tempfile::tempdir().unwrap();

        let oversized = dir.path().join("large.md");
        std::fs::write(
            &oversized,
            vec![b'a'; MAX_MARKDOWN_PREVIEW_BYTES as usize + 1],
        )
        .unwrap();
        assert_eq!(
            read_markdown_preview_file(&oversized).unwrap_err(),
            MARKDOWN_PREVIEW_TOO_LARGE_ERROR
        );

        let invalid_utf8 = dir.path().join("invalid.md");
        std::fs::write(&invalid_utf8, [0xff, 0xfe, 0xfd]).unwrap();
        assert_eq!(
            read_markdown_preview_file(&invalid_utf8).unwrap_err(),
            MARKDOWN_PREVIEW_NOT_TEXT_ERROR
        );

        let binary = dir.path().join("binary.md");
        std::fs::write(&binary, [b'#', b' ', 0, b'x']).unwrap();
        assert_eq!(
            read_markdown_preview_file(&binary).unwrap_err(),
            MARKDOWN_PREVIEW_NOT_TEXT_ERROR
        );

        let missing = dir.path().join("missing.md");
        assert!(read_markdown_preview_file(&missing)
            .unwrap_err()
            .starts_with("路径不存在："));
    }
}
