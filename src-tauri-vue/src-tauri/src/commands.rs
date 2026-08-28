use crate::features;
use crate::models::{
    ArchivePetSummary, ChatSendResult, ChatSnapshot, CompanionSummary, PetManifest,
    PetProfileInput, PetSummary, ProviderSummary, ProviderTestResult, ProviderUpdateInput,
    QuickMenuItem, QuickMenuModel, QuickMenuSection, ReminderHistoryEvent, RuntimeAsset,
    RuntimeSummary, SettingsPatch, SettingsSummary, StoryInput, StorySummary, TodoInput,
    TodoSummary, TodoUpdateInput,
};
use crate::runtime::{clean_text, RuntimeStore};
use crate::windows;
use serde_json::json;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, State};

#[derive(Default)]
pub struct AppState {
    io_lock: Mutex<()>,
}

fn store(app: &AppHandle) -> Result<RuntimeStore, String> {
    RuntimeStore::locate(app)
}

fn emit_runtime_changed(app: &AppHandle) {
    let _ = app.emit("runtime-changed", ());
}

#[tauri::command]
pub fn get_runtime_summary(app: AppHandle) -> Result<RuntimeSummary, String> {
    let store = store(&app)?;
    store.summary(
        features::ai_status(&store)?,
        features::reminder_stats(&store)?,
    )
}

#[tauri::command]
pub fn get_pet_manifest(app: AppHandle, pet_id: Option<String>) -> Result<PetManifest, String> {
    store(&app)?.manifest(pet_id.as_deref())
}

#[tauri::command]
pub fn get_runtime_asset(app: AppHandle, asset_path: String) -> Result<RuntimeAsset, String> {
    store(&app)?.runtime_asset(&asset_path)
}

#[tauri::command]
pub fn update_runtime_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: SettingsPatch,
) -> Result<SettingsSummary, String> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "设置写入锁不可用".to_string())?;
    let updated = store(&app)?.update_settings(patch)?;
    windows::set_pet_always_on_top(&app, updated.always_on_top)?;
    emit_runtime_changed(&app);
    Ok(updated)
}

#[tauri::command]
pub fn save_pet_position(
    app: AppHandle,
    state: State<'_, AppState>,
    x: i32,
    y: i32,
) -> Result<(), String> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "位置写入锁不可用".to_string())?;
    store(&app)?.save_pet_position(x, y)
}

#[tauri::command]
pub fn switch_pet(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
) -> Result<PetManifest, String> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "形象写入锁不可用".to_string())?;
    let manifest = store(&app)?.switch_pet(&pet_id)?;
    windows::update_pet_titles(&app, &manifest.pet.display_name);
    app.emit_to("pet", "pet-manifest-changed", &manifest)
        .map_err(|err| err.to_string())?;
    let _ = app.emit_to("quick-menu", "pet-manifest-changed", &manifest);
    emit_runtime_changed(&app);
    Ok(manifest)
}

#[tauri::command]
pub fn update_pet_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    input: PetProfileInput,
) -> Result<PetSummary, String> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "档案写入锁不可用".to_string())?;
    let summary = store(&app)?.update_pet_profile(input)?;
    windows::update_pet_titles(&app, &summary.display_name);
    emit_runtime_changed(&app);
    Ok(summary)
}

#[tauri::command]
pub fn record_pet_interaction(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
) -> Result<CompanionSummary, String> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "陪伴状态写入锁不可用".to_string())?;
    let store = store(&app)?;
    let pet_id = store.current_pet_id()?;
    let result = store.record_interaction(&pet_id, &kind)?;
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn play_pet_action(
    app: AppHandle,
    state: State<'_, AppState>,
    action_id: String,
) -> Result<(), String> {
    let store = store(&app)?;
    let manifest = store.manifest(None)?;
    let action = manifest
        .actions
        .iter()
        .find(|action| action.id == action_id && action.playable)
        .ok_or_else(|| "当前形象不支持这个动作".to_string())?;
    app.emit_to("pet", "pet-action", json!({ "actionId": action.id }))
        .map_err(|err| err.to_string())?;
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "陪伴状态写入锁不可用".to_string())?;
    let _ = store.record_interaction(&manifest.pet.id, "manual_action");
    emit_runtime_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn speak_pet_phrase(app: AppHandle, text: String) -> Result<(), String> {
    let phrase = clean_text(&text, 180, "说话内容不能为空")?;
    app.emit_to("pet", "pet-speech", json!({ "text": phrase }))
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn get_quick_menu_model(app: AppHandle) -> Result<QuickMenuModel, String> {
    let store = store(&app)?;
    let manifest = store.manifest(None)?;
    let companion = store.companion_summary(&manifest.pet.id)?;
    let base_ids = ["waving", "jumping", "running", "waiting"];
    let base_items = base_ids
        .iter()
        .filter_map(|id| {
            manifest
                .actions
                .iter()
                .find(|action| action.id == *id && action.playable)
        })
        .map(|action| menu_action(&action.id, &action.label))
        .collect();
    let extension_actions: Vec<_> = manifest
        .actions
        .iter()
        .filter(|action| action.in_quick_menu && !action.base_action && action.playable)
        .collect();
    let extension_items = extension_actions
        .iter()
        .take(5)
        .map(|action| menu_action(&action.id, &action.label))
        .collect();

    Ok(QuickMenuModel {
        pet: manifest.pet,
        companion,
        sections: vec![
            QuickMenuSection {
                id: "common".to_string(),
                label: "常用".to_string(),
                items: vec![
                    menu_window("chat", "说说话", "chat"),
                    menu_page("reminders", "提醒与待办", "reminders"),
                    menu_page("actions", "全部动作", "actions"),
                    menu_page("identity", "切换形象", "identity"),
                ],
            },
            QuickMenuSection {
                id: "actions".to_string(),
                label: "互动".to_string(),
                items: base_items,
            },
            QuickMenuSection {
                id: "favorites".to_string(),
                label: "我的动作".to_string(),
                items: extension_items,
            },
            QuickMenuSection {
                id: "window".to_string(),
                label: "桌宠".to_string(),
                items: vec![
                    menu_window("panel", "打开控制面板", "panel"),
                    menu_window("hide", "暂时隐藏", "hide"),
                    menu_window("quit", "退出桌宠", "quit"),
                ],
            },
        ],
        hidden_extension_count: extension_actions.len().saturating_sub(5),
    })
}

fn menu_action(id: &str, label: &str) -> QuickMenuItem {
    QuickMenuItem {
        id: format!("action-{id}"),
        label: label.to_string(),
        command: "action".to_string(),
        action_id: id.to_string(),
        page: String::new(),
        enabled: true,
        variant: "default".to_string(),
    }
}

fn menu_page(id: &str, label: &str, page: &str) -> QuickMenuItem {
    QuickMenuItem {
        id: id.to_string(),
        label: label.to_string(),
        command: "page".to_string(),
        action_id: String::new(),
        page: page.to_string(),
        enabled: true,
        variant: "default".to_string(),
    }
}

fn menu_window(id: &str, label: &str, command: &str) -> QuickMenuItem {
    QuickMenuItem {
        id: id.to_string(),
        label: label.to_string(),
        command: command.to_string(),
        action_id: String::new(),
        page: String::new(),
        enabled: true,
        variant: if command == "quit" {
            "danger"
        } else {
            "default"
        }
        .to_string(),
    }
}

#[tauri::command]
pub fn get_chat_snapshot(app: AppHandle) -> Result<ChatSnapshot, String> {
    features::chat_snapshot(&store(&app)?)
}

#[tauri::command]
pub async fn send_chat_message(app: AppHandle, text: String) -> Result<ChatSendResult, String> {
    let result = features::send_chat_message(&store(&app)?, &text).await?;
    let _ = app.emit_to(
        "pet",
        "pet-speech",
        json!({ "text": result.pet_message.content }),
    );
    let _ = app.emit("chat-changed", ());
    if result.reminder_created.is_some() {
        let _ = app.emit("reminders-changed", ());
    }
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn list_todos(
    app: AppHandle,
    include_deleted: Option<bool>,
) -> Result<Vec<TodoSummary>, String> {
    features::list_todos(&store(&app)?, include_deleted.unwrap_or(false))
}

#[tauri::command]
pub fn create_todo(
    app: AppHandle,
    state: State<'_, AppState>,
    input: TodoInput,
) -> Result<TodoSummary, String> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "待办写入锁不可用".to_string())?;
    let result = features::create_todo(&store(&app)?, input)?;
    let _ = app.emit("reminders-changed", ());
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn update_todo(
    app: AppHandle,
    state: State<'_, AppState>,
    input: TodoUpdateInput,
) -> Result<TodoSummary, String> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "待办写入锁不可用".to_string())?;
    let result = features::update_todo(&store(&app)?, input)?;
    let _ = app.emit("reminders-changed", ());
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn set_todo_status(
    app: AppHandle,
    state: State<'_, AppState>,
    todo_id: String,
    status: String,
) -> Result<TodoSummary, String> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "待办写入锁不可用".to_string())?;
    let result = features::set_todo_status(&store(&app)?, &todo_id, &status)?;
    let _ = app.emit("reminders-changed", ());
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn set_todo_pinned(
    app: AppHandle,
    state: State<'_, AppState>,
    todo_id: String,
    pinned: bool,
) -> Result<TodoSummary, String> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "待办写入锁不可用".to_string())?;
    let result = features::set_todo_pinned(&store(&app)?, &todo_id, pinned)?;
    let _ = app.emit("reminders-changed", ());
    Ok(result)
}

#[tauri::command]
pub fn snooze_todo(
    app: AppHandle,
    state: State<'_, AppState>,
    todo_id: String,
    minutes: u64,
) -> Result<TodoSummary, String> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "待办写入锁不可用".to_string())?;
    let result = features::snooze_todo(&store(&app)?, &todo_id, minutes)?;
    let _ = app.emit("reminders-changed", ());
    Ok(result)
}

#[tauri::command]
pub fn soft_delete_todo(
    app: AppHandle,
    state: State<'_, AppState>,
    todo_id: String,
) -> Result<TodoSummary, String> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "待办写入锁不可用".to_string())?;
    let result = features::soft_delete_todo(&store(&app)?, &todo_id)?;
    let _ = app.emit("reminders-changed", ());
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn get_reminder_history(
    app: AppHandle,
    limit: Option<usize>,
) -> Result<Vec<ReminderHistoryEvent>, String> {
    features::reminder_history(&store(&app)?, limit.unwrap_or(80))
}

#[tauri::command]
pub fn list_providers(app: AppHandle) -> Result<Vec<ProviderSummary>, String> {
    features::list_providers(&store(&app)?)
}

#[tauri::command]
pub fn update_provider(
    app: AppHandle,
    state: State<'_, AppState>,
    input: ProviderUpdateInput,
) -> Result<Vec<ProviderSummary>, String> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "AI 配置写入锁不可用".to_string())?;
    let result = features::update_provider(&store(&app)?, input)?;
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub async fn test_provider(
    app: AppHandle,
    provider_id: String,
) -> Result<ProviderTestResult, String> {
    features::test_provider(&store(&app)?, &provider_id).await
}

#[tauri::command]
pub fn list_archives(app: AppHandle) -> Result<Vec<ArchivePetSummary>, String> {
    features::archive_summaries(&store(&app)?)
}

#[tauri::command]
pub fn list_stories(app: AppHandle, pet_id: String) -> Result<Vec<StorySummary>, String> {
    features::list_stories(&store(&app)?, &pet_id)
}

#[tauri::command]
pub fn upsert_story(
    app: AppHandle,
    state: State<'_, AppState>,
    input: StoryInput,
) -> Result<StorySummary, String> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "故事写入锁不可用".to_string())?;
    let result = features::upsert_story(&store(&app)?, input)?;
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn show_window(app: AppHandle, label: String, focus: Option<bool>) -> Result<(), String> {
    if !matches!(label.as_str(), "main" | "pet" | "chat" | "reminder") {
        return Err("不允许打开这个窗口".to_string());
    }
    windows::show_window(&app, &label, focus.unwrap_or(true))
}

#[tauri::command]
pub fn hide_window(app: AppHandle, label: String) -> Result<(), String> {
    if !matches!(
        label.as_str(),
        "main" | "pet" | "chat" | "reminder" | "quick-menu"
    ) {
        return Err("不允许隐藏这个窗口".to_string());
    }
    windows::hide_window(&app, &label)
}

#[tauri::command]
pub fn show_panel_page(app: AppHandle, page: String) -> Result<(), String> {
    const PAGES: &[&str] = &[
        "home",
        "chat",
        "reminders",
        "operations",
        "identity",
        "archives",
        "stories",
        "actions",
        "ai",
        "behavior",
        "patrol",
        "appearance",
        "security",
        "settings",
    ];
    if !PAGES.contains(&page.as_str()) {
        return Err("控制面板页面不存在".to_string());
    }
    windows::show_panel_page(&app, &page)
}

#[tauri::command]
pub fn show_chat_window(app: AppHandle) -> Result<(), String> {
    windows::show_chat(&app)
}

#[tauri::command]
pub fn show_reminder_window(app: AppHandle) -> Result<(), String> {
    windows::show_reminder(&app)
}

#[tauri::command]
pub fn show_quick_menu(app: AppHandle, screen_x: i32, screen_y: i32) -> Result<(), String> {
    windows::show_quick_menu(&app, screen_x, screen_y)
}

#[tauri::command]
pub fn set_pet_always_on_top(app: AppHandle, enabled: bool) -> Result<(), String> {
    windows::set_pet_always_on_top(&app, enabled)
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}
