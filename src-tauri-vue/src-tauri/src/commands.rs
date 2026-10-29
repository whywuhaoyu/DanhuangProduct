use crate::content;
use crate::features;
use crate::memory::{self, MemoryExportResult, MemoryReviewInput, MemoryUpdateInput, PetMemorySnapshot};
use crate::models::{
    ArchiveDetail, ArchivePetSummary, AssetImportRequest, BackupInspection, BackupRequest,
    BackupSummary, ChatAppearance, ChatAppearancePatch, ChatHistoryPage, ChatHistoryQuery, ChatRoleSkill, ChatSendRequest,
    ChatSendResult, ChatSnapshot, CommandError, CompanionSummary, CreatePetDraftInput,
    ImportedAsset, PetManifest, PetProfileInput, PetSetupStatus, PetSummary,
    ProviderDraftTestInput, ProviderSummary, ProviderTestResult, ProviderUpdateInput,
    QuickMenuItem, QuickMenuModel, QuickMenuSection, ReminderHistoryEvent, ResearchResult,
    RestoreSummary, RuntimeAsset, RuntimeSummary, SettingsPatch, SettingsSummary, StoryInput,
    StorySummary, TodoInput, TodoSummary, TodoUpdateInput, WindowState,
};
use crate::runtime::{clean_text, RuntimeStore};
use crate::windows;
use serde_json::json;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{Manager, AppHandle, Emitter, State};

type CommandResult<T> = Result<T, CommandError>;

#[tauri::command]
pub fn set_pet_window_regions(
    app: AppHandle,
    regions: Vec<crate::models::PetWindowRegion>,
) -> CommandResult<()> {
    Ok(windows::set_pet_window_regions(&app, regions)?)
}

#[derive(Default)]
pub struct AppState {
    io_lock: Arc<Mutex<()>>,
    in_flight_reminders: Mutex<VecDeque<String>>,
    restore_grants: Mutex<HashMap<String, RestoreGrant>>,
    ai_config_revision: AtomicU64,
}

struct RestoreGrant {
    path: PathBuf,
    expires_at: Instant,
}

impl AppState {
    pub(crate) fn lock_io(&self, message: &str) -> Result<MutexGuard<'_, ()>, String> {
        self.io_lock.lock().map_err(|_| message.to_string())
    }

    fn io_lock_handle(&self) -> Arc<Mutex<()>> {
        Arc::clone(&self.io_lock)
    }

    fn register_restore_grant(&self, path: PathBuf) -> Result<String, String> {
        let token = uuid::Uuid::new_v4().simple().to_string();
        let mut grants = self
            .restore_grants
            .lock()
            .map_err(|_| "恢复授权暂时不可用".to_string())?;
        let now = Instant::now();
        grants.retain(|_, grant| grant.expires_at > now);
        grants.insert(
            token.clone(),
            RestoreGrant {
                path,
                expires_at: now + Duration::from_secs(600),
            },
        );
        Ok(token)
    }

    fn take_restore_grant(&self, token: &str) -> Result<PathBuf, String> {
        let mut grants = self
            .restore_grants
            .lock()
            .map_err(|_| "恢复授权暂时不可用".to_string())?;
        let grant = grants
            .remove(token)
            .ok_or_else(|| "恢复授权已失效，请重新检查备份".to_string())?;
        if grant.expires_at <= Instant::now() {
            return Err("恢复授权已过期，请重新检查备份".to_string());
        }
        Ok(grant.path)
    }

    pub(crate) fn sync_due(&self, items: Vec<TodoSummary>) -> Result<Vec<TodoSummary>, String> {
        let mut in_flight = self
            .in_flight_reminders
            .lock()
            .map_err(|_| "提醒队列锁不可用".to_string())?;
        let current_ids = items
            .iter()
            .map(|item| item.id.as_str())
            .collect::<std::collections::HashSet<_>>();
        in_flight.retain(|id| current_ids.contains(id.as_str()));
        for item in &items {
            if !in_flight.iter().any(|id| id == &item.id) {
                in_flight.push_back(item.id.clone());
            }
        }
        Ok(items)
    }

    pub(crate) fn release_due(&self, todo_id: &str) {
        if let Ok(mut in_flight) = self.in_flight_reminders.lock() {
            in_flight.retain(|id| id != todo_id);
        }
    }
}

fn store(app: &AppHandle) -> Result<RuntimeStore, String> {
    RuntimeStore::locate(app)
}

fn emit_runtime_changed(app: &AppHandle) {
    let _ = app.emit("runtime-changed", ());
}

fn emit_pet_manifest_changed(app: &AppHandle, manifest: &PetManifest) -> Result<(), String> {
    windows::update_pet_titles(app, &manifest.pet.display_name);
    app.emit_to("pet", "pet-manifest-changed", manifest)
        .map_err(|err| err.to_string())?;
    let _ = app.emit_to("quick-menu", "pet-manifest-changed", manifest);
    Ok(())
}

fn refresh_current_pet_manifest(app: &AppHandle, pet_id: &str) -> Result<(), String> {
    let store = store(app)?;
    if store.current_pet_id()? != pet_id {
        return Ok(());
    }
    let manifest = store.manifest(None)?;
    emit_pet_manifest_changed(app, &manifest)
}

#[tauri::command]
pub fn get_runtime_summary(app: AppHandle) -> CommandResult<RuntimeSummary> {
    let store = store(&app)?;
    Ok(store.summary(
        features::ai_status(&store)?,
        features::reminder_stats(&store)?,
    )?)
}

#[tauri::command]
pub fn get_pet_manifest(app: AppHandle, pet_id: Option<String>) -> CommandResult<PetManifest> {
    Ok(store(&app)?.manifest(pet_id.as_deref())?)
}

#[tauri::command]
pub fn get_runtime_asset(app: AppHandle, asset_path: String) -> CommandResult<RuntimeAsset> {
    Ok(store(&app)?.runtime_asset(&asset_path)?)
}

#[tauri::command]
pub fn update_runtime_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: SettingsPatch,
) -> CommandResult<SettingsSummary> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "设置写入锁不可用".to_string())?;
    let changes_ai = patch.ai_enabled.is_some();
    if changes_ai { state.ai_config_revision.fetch_add(1, Ordering::SeqCst); }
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
) -> CommandResult<()> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "位置写入锁不可用".to_string())?;
    Ok(store(&app)?.save_pet_position(x, y)?)
}

#[tauri::command]
pub fn switch_pet(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
) -> CommandResult<PetManifest> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "形象写入锁不可用".to_string())?;
    let store = store(&app)?;
    let is_first_pet = store.current_pet_id()?.is_empty();
    let manifest = store.switch_pet(&pet_id)?;
    emit_pet_manifest_changed(&app, &manifest)?;
    emit_runtime_changed(&app);
    let _ = app.emit("chat-changed", ());
    if is_first_pet {
        windows::show_window(&app, "pet", false)?;
    }
    Ok(manifest)
}

#[tauri::command]
pub fn update_pet_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    input: PetProfileInput,
) -> CommandResult<PetSummary> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "档案写入锁不可用".to_string())?;
    let store = store(&app)?;
    let summary = store.update_pet_profile(input)?;
    if store.current_pet_id()? == summary.id {
        windows::update_pet_titles(&app, &summary.display_name);
    }
    emit_runtime_changed(&app);
    Ok(summary)
}

#[tauri::command]
pub fn record_pet_interaction(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
) -> CommandResult<CompanionSummary> {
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
) -> CommandResult<()> {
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
pub fn speak_pet_phrase(app: AppHandle, text: String) -> CommandResult<()> {
    let phrase = clean_text(&text, 180, "说话内容不能为空")?;
    app.emit_to("pet", "pet-speech", json!({ "text": phrase }))
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn get_quick_menu_model(app: AppHandle) -> CommandResult<QuickMenuModel> {
    let store = store(&app)?;
    let manifest = store.manifest(None)?;
    let companion = store.companion_summary(&manifest.pet.id)?;
    let base_actions: Vec<_> = manifest
        .actions
        .iter()
        .filter(|action| action.in_quick_menu && action.base_action && action.playable)
        .collect();
    let base_items = base_actions
        .iter()
        .take(4)
        .map(|action| menu_action(&action.id, &action.label))
        .collect();
    let favorite_actions: Vec<_> = manifest
        .actions
        .iter()
        .filter(|action| action.in_quick_menu && !action.base_action && action.playable)
        .collect();
    let favorite_items = favorite_actions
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
                items: favorite_items,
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
        hidden_extension_count: base_actions.len().saturating_sub(4)
            + favorite_actions.len().saturating_sub(5),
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
pub fn get_chat_snapshot(app: AppHandle) -> CommandResult<ChatSnapshot> {
    Ok(features::chat_snapshot(&store(&app)?)?)
}

#[tauri::command]
pub fn list_chat_role_skills() -> Vec<ChatRoleSkill> {
    features::list_chat_role_skills()
}

#[tauri::command]
pub fn set_chat_role_skill(
    app: AppHandle,
    state: State<'_, AppState>,
    role_id: String,
) -> CommandResult<ChatRoleSkill> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "聊天设置写入锁不可用".to_string())?;
    let result = features::set_chat_role_skill(&store(&app)?, &role_id)?;
    let _ = app.emit("chat-changed", ());
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn get_chat_appearance(app: AppHandle) -> CommandResult<ChatAppearance> {
    let store = store(&app)?;
    let pet_id = store.current_pet_id()?;
    Ok(features::chat_appearance(&store, &pet_id)?)
}

#[tauri::command]
pub fn update_chat_appearance(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: ChatAppearancePatch,
) -> CommandResult<ChatAppearance> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "聊天外观写入锁不可用".to_string())?;
    let store = store(&app)?;
    let pet_id = store.current_pet_id()?;
    let result = features::update_chat_appearance(&store, &pet_id, patch)?;
    let _ = app.emit("chat-changed", ());
    Ok(result)
}

#[tauri::command]
pub async fn search_knowledge(query: String) -> CommandResult<ResearchResult> {
    Ok(features::search_knowledge(&query).await?)
}

#[tauri::command]
pub async fn send_chat_message(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ChatSendRequest,
) -> CommandResult<ChatSendResult> {
    let runtime_store = store(&app)?;
    let prepared = {
        let _guard = state.lock_io("聊天上下文读取锁不可用")?;
        match features::prepare_chat_message(&runtime_store, request)? {
            features::PreparedChatRequest::Existing(result) => return Ok(*result),
            features::PreparedChatRequest::Pending(context) => *context,
        }
    };
    let prepared = features::execute_chat_message(prepared).await?;
    let pet_id = prepared.pet_id.clone();
    let user_message_id = prepared.user_message.id.clone();
    let (result, extraction) = {
        let _guard = state.lock_io("聊天记录写入锁不可用")?;
        let result = features::persist_chat_message(&runtime_store, prepared)?;
        // 整理失败不影响已经保存的聊天；仅在一轮新对话保存后检查自动触发条件。
        let extraction = if result.user_message.id == user_message_id {
            memory::prepare(&runtime_store, &pet_id, false,
                state.ai_config_revision.load(Ordering::SeqCst)).ok().flatten()
        } else { None };
        (result, extraction)
    };
    let _ = app.emit_to(
        "pet",
        "pet-speech",
        json!({ "text": result.pet_message.content }),
    );
    let _ = app.emit("chat-changed", ());
    let _ = app.emit("pet-memory-changed", json!({"pet_id": pet_id}));
    if let Some(extraction) = extraction {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let completed = memory::execute(extraction).await;
            let state = app.state::<AppState>();
            if let Ok(_guard) = state.lock_io("记忆整理写入锁不可用") {
                let _ = memory::finish(&runtime_store, completed, state.ai_config_revision.load(Ordering::SeqCst));
            }
            let _ = app.emit("pet-memory-changed", json!({"pet_id": pet_id}));
        });
    }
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
) -> CommandResult<Vec<TodoSummary>> {
    Ok(features::list_todos(
        &store(&app)?,
        include_deleted.unwrap_or(false),
    )?)
}

#[tauri::command]
pub fn create_todo(
    app: AppHandle,
    state: State<'_, AppState>,
    input: TodoInput,
) -> CommandResult<TodoSummary> {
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
) -> CommandResult<TodoSummary> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "待办写入锁不可用".to_string())?;
    let result = features::update_todo(&store(&app)?, input)?;
    state.release_due(&result.id);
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
) -> CommandResult<TodoSummary> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "待办写入锁不可用".to_string())?;
    let result = features::set_todo_status(&store(&app)?, &todo_id, &status)?;
    state.release_due(&todo_id);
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
) -> CommandResult<TodoSummary> {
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
) -> CommandResult<TodoSummary> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "待办写入锁不可用".to_string())?;
    let result = features::snooze_todo(&store(&app)?, &todo_id, minutes)?;
    state.release_due(&todo_id);
    let _ = app.emit("reminders-changed", ());
    Ok(result)
}

#[tauri::command]
pub fn soft_delete_todo(
    app: AppHandle,
    state: State<'_, AppState>,
    todo_id: String,
) -> CommandResult<TodoSummary> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "待办写入锁不可用".to_string())?;
    let result = features::soft_delete_todo(&store(&app)?, &todo_id)?;
    state.release_due(&todo_id);
    let _ = app.emit("reminders-changed", ());
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn restore_todo(
    app: AppHandle,
    state: State<'_, AppState>,
    todo_id: String,
) -> CommandResult<TodoSummary> {
    let _guard = state.lock_io("待办写入锁不可用")?;
    let result = features::restore_todo(&store(&app)?, &todo_id)?;
    let _ = app.emit("reminders-changed", ());
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn get_due_reminders(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Vec<TodoSummary>> {
    let _guard = state.lock_io("提醒读取锁不可用")?;
    Ok(features::due_reminders(&store(&app)?)?)
}

#[tauri::command]
pub fn resolve_due_reminder(
    app: AppHandle,
    state: State<'_, AppState>,
    todo_id: String,
    action: String,
) -> CommandResult<TodoSummary> {
    let _guard = state.lock_io("提醒写入锁不可用")?;
    let result = features::resolve_due_reminder(&store(&app)?, &todo_id, &action)?;
    state.release_due(&todo_id);
    let _ = app.emit("reminders-changed", ());
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn get_reminder_history(
    app: AppHandle,
    limit: Option<usize>,
) -> CommandResult<Vec<ReminderHistoryEvent>> {
    Ok(features::reminder_history(
        &store(&app)?,
        limit.unwrap_or(80),
    )?)
}

#[tauri::command]
pub fn list_providers(app: AppHandle) -> CommandResult<Vec<ProviderSummary>> {
    Ok(features::list_providers(&store(&app)?)?)
}

#[tauri::command]
pub fn update_provider(
    app: AppHandle,
    state: State<'_, AppState>,
    input: ProviderUpdateInput,
) -> CommandResult<Vec<ProviderSummary>> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "AI 配置写入锁不可用".to_string())?;
    // 凭据库可能先于配置文件完成更新，即使后续写文件失败也要使旧请求失效。
    state.ai_config_revision.fetch_add(1, Ordering::SeqCst);
    let result = features::update_provider(&store(&app)?, input)?;
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub async fn test_provider(
    app: AppHandle,
    provider_id: String,
) -> CommandResult<ProviderTestResult> {
    Ok(features::test_provider(&store(&app)?, &provider_id).await?)
}

#[tauri::command]
pub async fn test_provider_draft(
    app: AppHandle,
    input: ProviderDraftTestInput,
) -> CommandResult<ProviderTestResult> {
    Ok(features::test_provider_draft(&store(&app)?, input).await?)
}

#[tauri::command]
pub fn list_archives(app: AppHandle) -> CommandResult<Vec<ArchivePetSummary>> {
    Ok(features::archive_summaries(&store(&app)?)?)
}

#[tauri::command]
pub fn get_archive_detail(app: AppHandle, pet_id: String) -> CommandResult<ArchiveDetail> {
    Ok(features::archive_detail(&store(&app)?, &pet_id)?)
}

#[tauri::command]
pub fn get_pet_memory(app: AppHandle, state: State<'_, AppState>, pet_id: String) -> CommandResult<PetMemorySnapshot> {
    let _guard = state.lock_io("记忆读取锁不可用")?;
    Ok(memory::snapshot(&store(&app)?, &pet_id)?)
}

#[tauri::command]
pub fn set_pet_memory_enabled(app: AppHandle, state: State<'_, AppState>, pet_id: String,
    enabled: bool, expected_revision: u64) -> CommandResult<PetMemorySnapshot> {
    let _guard = state.lock_io("记忆设置写入锁不可用")?;
    let result = memory::set_enabled(&store(&app)?, &pet_id, enabled, expected_revision)?;
    let _ = app.emit("pet-memory-changed", json!({"pet_id": pet_id}));
    Ok(result)
}

#[tauri::command]
pub async fn extract_pet_memory(app: AppHandle, state: State<'_, AppState>, pet_id: String) -> CommandResult<PetMemorySnapshot> {
    let runtime = store(&app)?;
    let extraction = {
        let _guard = state.lock_io("记忆整理读取锁不可用")?;
        memory::prepare(&runtime, &pet_id, true, state.ai_config_revision.load(Ordering::SeqCst))?
    };
    let Some(extraction) = extraction else {
        let _guard = state.lock_io("记忆读取锁不可用")?;
        return Ok(memory::snapshot(&runtime, &pet_id)?);
    };
    let _ = app.emit("pet-memory-changed", json!({"pet_id": pet_id}));
    let completed = memory::execute(extraction).await;
    let result = {
        let _guard = state.lock_io("记忆整理写入锁不可用")?;
        memory::finish(&runtime, completed, state.ai_config_revision.load(Ordering::SeqCst))?
    };
    let _ = app.emit("pet-memory-changed", json!({"pet_id": pet_id}));
    Ok(result)
}

#[tauri::command]
pub fn review_pet_memory(app: AppHandle, state: State<'_, AppState>, input: MemoryReviewInput) -> CommandResult<PetMemorySnapshot> {
    let _guard = state.lock_io("记忆审核写入锁不可用")?;
    let pet_id = input.pet_id.clone();
    let result = memory::review(&store(&app)?, input)?;
    let _ = app.emit("pet-memory-changed", json!({"pet_id": pet_id}));
    Ok(result)
}

#[tauri::command]
pub fn update_pet_memory(app: AppHandle, state: State<'_, AppState>, input: MemoryUpdateInput) -> CommandResult<PetMemorySnapshot> {
    let _guard = state.lock_io("记忆写入锁不可用")?;
    let pet_id = input.pet_id.clone();
    let result = memory::update(&store(&app)?, input)?;
    let _ = app.emit("pet-memory-changed", json!({"pet_id": pet_id}));
    Ok(result)
}

#[tauri::command]
pub async fn export_pet_memory(app: AppHandle, state: State<'_, AppState>, pet_id: String) -> CommandResult<MemoryExportResult> {
    let bytes = {
        let _guard = state.lock_io("记忆导出读取锁不可用")?;
        memory::export_bytes(&store(&app)?, &pet_id)?
    };
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let path = rfd::FileDialog::new().set_title("导出陪伴记忆")
            .set_file_name(format!("{pet_id}-陪伴记忆.json")).add_filter("JSON 记忆文件", &["json"]).save_file();
        let Some(path) = path else { return Ok::<_, String>(MemoryExportResult { saved: false }); };
        std::fs::write(path, bytes).map_err(|_| "记忆文件未能写入，请选择可写入的位置".to_string())?;
        Ok(MemoryExportResult { saved: true })
    }).await.map_err(|_| "记忆导出任务没有完成".to_string())??)
}

#[tauri::command]
pub fn query_chat_history(app: AppHandle, state: State<'_, AppState>, query: ChatHistoryQuery) -> CommandResult<ChatHistoryPage> {
    let _guard = state.io_lock.lock().map_err(|_| "聊天记录读取锁不可用".to_string())?;
    Ok(features::query_chat_history(&store(&app)?, query)?)
}

#[tauri::command]
pub fn list_stories(app: AppHandle, pet_id: String) -> CommandResult<Vec<StorySummary>> {
    Ok(features::list_stories(&store(&app)?, &pet_id)?)
}

#[tauri::command]
pub fn upsert_story(
    app: AppHandle,
    state: State<'_, AppState>,
    input: StoryInput,
) -> CommandResult<StorySummary> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "故事写入锁不可用".to_string())?;
    let result = features::upsert_story(&store(&app)?, input)?;
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn create_pet_draft(
    app: AppHandle,
    state: State<'_, AppState>,
    input: CreatePetDraftInput,
) -> CommandResult<PetSetupStatus> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "宠物资料写入锁不可用".to_string())?;
    let result = content::create_pet_draft(&store(&app)?, input)?;
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn discard_pet_draft(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
) -> CommandResult<()> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "宠物资料写入锁不可用".to_string())?;
    content::discard_pet_draft(&store(&app)?, &pet_id)?;
    emit_runtime_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn get_pet_setup_status(app: AppHandle, pet_id: String) -> CommandResult<PetSetupStatus> {
    Ok(content::pet_setup_status(&store(&app)?, &pet_id)?)
}

#[tauri::command]
pub fn unlink_pet_reference(app: AppHandle, state: State<'_, AppState>, pet_id: String, asset_path: String) -> CommandResult<PetSetupStatus> {
    let _guard = state.lock_io("素材写入锁不可用")?;
    let result = content::unlink_pet_reference(&store(&app)?, &pet_id, &asset_path)?;
    refresh_current_pet_manifest(&app, &pet_id)?;
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn revert_basic_action_override(app: AppHandle, state: State<'_, AppState>, pet_id: String, action_id: String) -> CommandResult<PetSetupStatus> {
    let _guard = state.lock_io("素材写入锁不可用")?;
    let result = content::revert_basic_action_override(&store(&app)?, &pet_id, &action_id)?;
    refresh_current_pet_manifest(&app, &pet_id)?;
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub async fn pick_and_import_assets(
    app: AppHandle,
    state: State<'_, AppState>,
    request: AssetImportRequest,
) -> CommandResult<Vec<ImportedAsset>> {
    let pet_id = request.pet_id.clone();
    let kind = request.kind.clone();
    let runtime = store(&app)?;
    let io_lock = state.io_lock_handle();
    // 原生选择窗口有自己的消息循环，不能阻塞 WebView 主线程或持有数据写入锁。
    let result = tauri::async_runtime::spawn_blocking(move || {
        let selected = content::select_asset_files(&runtime, &request)?;
        if selected.is_empty() { return Ok::<_, String>(Vec::new()); }
        let _guard = io_lock.lock().map_err(|_| "素材写入锁不可用".to_string())?;
        content::import_asset_files(&runtime, &request, selected)
    }).await.map_err(|_| "素材导入任务没有完成")??;
    if matches!(kind.as_str(), "identity" | "action") {
        refresh_current_pet_manifest(&app, &pet_id)?;
    }
    if kind == "chat_background" {
        let _ = app.emit_to("chat", "chat-changed", ());
    }
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn delete_story(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
    story_id: String,
) -> CommandResult<()> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "故事写入锁不可用".to_string())?;
    content::delete_story(&store(&app)?, &pet_id, &story_id)?;
    emit_runtime_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn create_personal_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    request: BackupRequest,
) -> CommandResult<BackupSummary> {
    let runtime = store(&app)?;
    let io_lock = state.io_lock_handle();
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let _guard = io_lock.lock().map_err(|_| "备份写入锁不可用".to_string())?;
        content::create_personal_backup(&runtime, request)
    })
    .await
    .map_err(|_| "个人备份任务没有完成".to_string())??)
}

#[tauri::command]
pub async fn prepare_clean_runtime_template(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<BackupSummary> {
    let runtime = store(&app)?;
    let io_lock = state.io_lock_handle();
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let _guard = io_lock.lock().map_err(|_| "模板写入锁不可用".to_string())?;
        content::prepare_clean_runtime_template(&runtime)
    })
    .await
    .map_err(|_| "干净模板任务没有完成".to_string())??)
}

#[tauri::command]
pub async fn inspect_personal_backup(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<BackupInspection> {
    let runtime = store(&app)?;
    let (mut inspection, path) =
        tauri::async_runtime::spawn_blocking(move || content::inspect_personal_backup(&runtime))
            .await
            .map_err(|_| "备份检查任务没有完成".to_string())??;
    inspection.token = state.register_restore_grant(path)?;
    Ok(inspection)
}

#[tauri::command]
pub async fn restore_personal_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    token: String,
) -> CommandResult<RestoreSummary> {
    let path = state.take_restore_grant(&token)?;
    let runtime = store(&app)?;
    let restore_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = restore_app.state::<AppState>();
        let _guard = state.lock_io("恢复写入锁不可用")?;
        // 和替换文件处于同一把锁内，旧网络结果不能在恢复完成后抢先提交。
        state.ai_config_revision.fetch_add(1, Ordering::SeqCst);
        let restored = content::restore_personal_backup(&runtime, &path);
        // 部分文件替换后失败时也作废运行中的记忆请求，同时优先保留原恢复错误。
        let invalidated = memory::invalidate_restored_extractions(&runtime);
        let result = restored?;
        invalidated?;
        Ok::<_, String>(result)
    })
    .await
    .map_err(|_| "备份恢复任务没有完成".to_string())??;
    if let Ok(family) = store(&app).and_then(|runtime| runtime.family()) {
        for pet in family.pets {
            let _ = app.emit("pet-memory-changed", json!({"pet_id": pet.id}));
        }
    }
    if let Ok(manifest) = store(&app)?.manifest(None) {
        let _ = emit_pet_manifest_changed(&app, &manifest);
    }
    let _ = app.emit_to("chat", "chat-changed", ());
    let _ = app.emit("reminders-changed", ());
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn reveal_backup_folder(app: AppHandle) -> CommandResult<()> {
    Ok(content::reveal_backup_folder(&store(&app)?)?)
}

#[tauri::command]
pub fn show_window(app: AppHandle, label: String, focus: Option<bool>) -> CommandResult<()> {
    if !matches!(label.as_str(), "main" | "pet" | "chat" | "reminder") {
        return Err("不允许打开这个窗口".into());
    }
    Ok(windows::show_window(&app, &label, focus.unwrap_or(true))?)
}

#[tauri::command]
pub fn hide_window(app: AppHandle, label: String) -> CommandResult<()> {
    if !matches!(
        label.as_str(),
        "main" | "pet" | "chat" | "reminder" | "quick-menu" | "butterfly" | "speech"
    ) {
        return Err("不允许隐藏这个窗口".into());
    }
    Ok(windows::hide_window(&app, &label)?)
}

#[tauri::command]
pub fn get_window_state(app: AppHandle) -> WindowState {
    windows::window_state(&app)
}

#[tauri::command]
pub fn show_panel_page(app: AppHandle, page: String) -> CommandResult<()> {
    const PAGES: &[&str] = &[
        "home",
        "chat",
        "reminders",
        "operations",
        "pet",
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
        return Err("控制面板页面不存在".into());
    }
    Ok(windows::show_panel_page(&app, &page)?)
}

#[tauri::command]
pub fn show_chat_window(app: AppHandle) -> CommandResult<()> {
    Ok(windows::show_chat(&app)?)
}

#[tauri::command]
pub fn show_reminder_window(app: AppHandle) -> CommandResult<()> {
    Ok(windows::show_reminder(&app)?)
}

#[tauri::command]
pub fn show_butterfly(app: AppHandle, direction: String) -> CommandResult<()> {
    if !matches!(direction.as_str(), "left" | "right") {
        return Err("蝴蝶移动方向不正确".into());
    }
    Ok(windows::show_butterfly(&app, &direction)?)
}

#[tauri::command]
pub fn show_pet_speech(app: AppHandle, text: String) -> CommandResult<()> {
    let settings = store(&app)?.settings_summary()?;
    if text.trim().is_empty() { return Ok(()); }
    if text.chars().count() > 1200 { return Err("气泡文字过长".into()); }
    if !windows::window_state(&app).pet_visible { return Ok(()); }
    app.emit_to("speech", "speech-content", serde_json::json!({
        "text": text, "duration": settings.bubble_duration,
        "style": settings.bubble_style, "fill": settings.bubble_fill,
        "outline": settings.bubble_outline, "color": settings.bubble_text
    })).map_err(|_| "气泡暂时无法显示")?;
    Ok(())
}

#[tauri::command]
pub fn place_speech_bubble(app: AppHandle, width: f64, height: f64) -> CommandResult<()> {
    if !width.is_finite() || !height.is_finite() || !(24.0..=360.0).contains(&width) || !(24.0..=480.0).contains(&height) {
        return Err("气泡尺寸不正确".into());
    }
    let bubble = app.get_webview_window("speech").ok_or("气泡窗口不可用")?;
    bubble.set_size(tauri::LogicalSize::new(width, height)).map_err(|_| "无法调整气泡大小")?;
    bubble.set_ignore_cursor_events(true).map_err(|_| "无法设置气泡鼠标穿透")?;
    windows::position_speech_bubble(&app)?;
    if windows::window_state(&app).pet_visible { bubble.show().map_err(|_| "无法显示气泡")?; }
    Ok(())
}

#[tauri::command]
pub fn show_quick_menu(app: AppHandle, screen_x: i32, screen_y: i32) -> CommandResult<()> {
    Ok(windows::show_quick_menu(&app, screen_x, screen_y)?)
}

#[tauri::command]
pub fn set_pet_always_on_top(app: AppHandle, enabled: bool) -> CommandResult<()> {
    Ok(windows::set_pet_always_on_top(&app, enabled)?)
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}
