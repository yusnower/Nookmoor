mod acp;
mod commands;
mod models;
mod store;

#[cfg(test)]
mod acp_tests;

use crate::acp::AcpManager;
use crate::models::AppData;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::Manager;

pub struct AppState {
    pub data: Mutex<AppData>,
    pub data_dir: PathBuf,
    pub workspace_dir: PathBuf,
    pub codex_adapter_path: PathBuf,
    pub acp: AcpManager,
}

fn setup_error(message: String) -> Box<dyn std::error::Error> {
    Box::new(std::io::Error::new(std::io::ErrorKind::Other, message))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let app_data_dir = handle
                .path()
                .app_data_dir()
                .map_err(|e| setup_error(format!("无法定位应用数据目录：{e}")))?;
            if let Some(parent) = app_data_dir.parent() {
                let legacy_dir = parent.join(store::LEGACY_IDENTIFIER);
                if legacy_dir != app_data_dir {
                    store::adopt_legacy_data_dir(&legacy_dir, &app_data_dir).map_err(setup_error)?;
                }
            }
            std::fs::create_dir_all(&app_data_dir).map_err(|e| setup_error(format!("无法创建应用数据目录：{e}")))?;

            let workspace_dir = store::create_workspace_dir(&app_data_dir);
            let codex_adapter_path = store::ensure_codex_adapter(&app_data_dir).map_err(setup_error)?;
            let data = store::load_or_seed(&handle, &app_data_dir).map_err(setup_error)?;

            app.manage(AppState {
                data: Mutex::new(data),
                data_dir: app_data_dir,
                workspace_dir,
                codex_adapter_path,
                acp: AcpManager::new(),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::load_app,
            commands::reset_demo,
            commands::save_bot,
            commands::delete_bot,
            commands::clear_bot_chat,
            commands::save_profile,
            commands::delete_profile,
            commands::test_profile,
            commands::prepare_profile,
            commands::refresh_profile_quota,
            commands::save_settings,
            commands::create_conversation,
            commands::update_conversation,
            commands::delete_conversation,
            commands::send_message,
            commands::send_bot_message,
            commands::create_task,
            commands::send_task_message,
            commands::retry_task,
            commands::complete_task,
            commands::delete_task,
            commands::cancel_target,
            commands::answer_permission,
            commands::set_config_option,
            commands::set_session_model,
            commands::set_session_mode,
            commands::inspect_project,
            commands::prepare_attachments,
            commands::open_path,
            commands::open_url,
            commands::read_local_image,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Nookmoor");
}
