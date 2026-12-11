use crate::content;
use crate::features;
use crate::memory::{self, MemoryCreateInput, MemoryDeleteInput, MemoryExportResult, MemoryReviewInput, MemoryUpdateInput, PetMemorySnapshot};
use crate::models::{
    ArchiveDetail, ArchivePetSummary, AssetImportRequest, BackupInspection, BackupRequest,
    BackupSummary, ChatAppearance, ChatAppearancePatch, ChatHistoryPage, ChatHistoryQuery, ChatRoleSkill, ChatSendRequest,
    ChatSendResult, ChatSnapshot, CommandError, CompanionSummary, CreatePetDraftInput,
    ImportedAsset, PetManifest, PetProfileInput, PetSetupStatus, PetSummary,
    ProviderDraftTestInput, ProviderSummary, ProviderTestResult, ProviderUpdateInput,
    QuickMenuItem, QuickMenuModel, QuickMenuSection, DueReminderNotice, ReminderFocusTarget, ReminderHistoryEvent, ResearchResult,
    RestoreSummary, RuntimeAsset, RuntimeSummary, SettingsPatch, SettingsSummary, StoryInput,
    StorySummary, TodoInput, TodoSummary, TodoUpdateInput, WindowState,
};
use crate::runtime::{clean_text, RuntimeStore};
use crate::windows;
use serde_json::json;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{Manager, AppHandle, Emitter, State};

type CommandResult<T> = Result<T, CommandError>;

#[tauri::command]
pub fn get_default_settings() -> SettingsSummary {
    crate::runtime::default_settings_summary()
}

#[tauri::command]
pub fn preview_reminder(text: String) -> CommandResult<TodoInput> {
    Ok(features::preview_reminder(&text)?)
}

#[tauri::command]
pub fn set_pet_window_regions(
    app: AppHandle,
    regions: Vec<crate::models::PetWindowRegion>,
) -> CommandResult<()> {
    Ok(windows::set_pet_window_regions(&app, regions)?)
}

#[tauri::command]
pub async fn place_dragged_pet(
    window: tauri::WebviewWindow,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Result<bool, String> {
    if window.label() != "pet" {
        return Err("仅桌宠窗口可更新拖动位置".to_string());
    }
    #[cfg(windows)]
    {
        windows::place_dragged_pet(window, x, y, width, height).await?;
        Ok(true)
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y, width, height);
        Ok(false)
    }
}

#[derive(Default)]
pub struct AppState {
    io_lock: Arc<Mutex<()>>,
    in_flight_reminders: Mutex<VecDeque<ReminderQueueItem>>,
    restore_grants: Mutex<HashMap<String, RestoreGrant>>,
    ai_config_revision: AtomicU64,
    material_config_revision: AtomicU64,
    pet_data_revisions: Mutex<HashMap<String, u64>>,
    // request_id、冻结宠物、是否受自动说话开关约束；手动摸摸也必须展示后确认。
    pending_auto_talk: Mutex<Option<(String, String, bool)>>,
    chat_cancel_flags: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

struct RestoreGrant {
    runtime_root: PathBuf,
    path: PathBuf,
    fingerprint: String,
    approvals: u8,
    expires_at: Instant,
}

struct ReminderQueueItem {
    notice: DueReminderNotice,
    binding: String,
    delivery_sent: bool,
    details_requested: bool,
}

impl AppState {
    pub(crate) fn ai_configuration_revision(&self) -> u64 {
        self.ai_config_revision.load(Ordering::SeqCst)
    }

    pub(crate) fn invalidate_ai_configuration(&self) {
        self.ai_config_revision.fetch_add(1, Ordering::SeqCst);
    }

    // 制作仅随模型、凭据配置失效；陪伴切换仍使用原聊天版本，不撤销其他宠物的制作。
    pub(crate) fn material_configuration_revision(&self) -> u64 {
        self.material_config_revision.load(Ordering::SeqCst)
    }

    pub(crate) fn invalidate_material_configuration(&self) {
        self.material_config_revision.fetch_add(1, Ordering::SeqCst);
    }

    pub(crate) fn pet_data_revision(&self, pet_id: &str) -> Result<u64, String> {
        Ok(*self.pet_data_revisions.lock().map_err(|_| "宠物数据版本暂时不可用".to_string())?.get(pet_id).unwrap_or(&0))
    }

    pub(crate) fn invalidate_pet_data(&self, pet_id: &str) -> Result<(), String> {
        let mut revisions = self.pet_data_revisions.lock().map_err(|_| "宠物数据版本暂时不可用".to_string())?;
        let revision = revisions.entry(pet_id.to_string()).or_default();
        *revision = revision.wrapping_add(1);
        drop(revisions);
        let mut pending = self.pending_auto_talk.lock().map_err(|_| "主动陪伴状态暂不可用".to_string())?;
        if pending.as_ref().is_some_and(|item| item.1 == pet_id) { *pending = None; }
        Ok(())
    }
    pub(crate) fn lock_io(&self, message: &str) -> Result<MutexGuard<'_, ()>, String> {
        self.io_lock.lock().map_err(|_| message.to_string())
    }

    pub(crate) fn io_lock_handle(&self) -> Arc<Mutex<()>> {
        Arc::clone(&self.io_lock)
    }

    fn register_restore_grant(&self, runtime_root: PathBuf, path: PathBuf, fingerprint: String) -> Result<String, String> {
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
                runtime_root,
                path,
                fingerprint,
                approvals: 0,
                expires_at: now + Duration::from_secs(600),
            },
        );
        Ok(token)
    }

    fn confirm_restore_grant(&self, token: &str, runtime_root: &Path, step: u8) -> Result<(), String> {
        let mut grants = self.restore_grants.lock().map_err(|_| "恢复授权暂时不可用".to_string())?;
        let grant = grants.get_mut(token).ok_or_else(|| "恢复授权已失效，请重新检查备份".to_string())?;
        if grant.expires_at <= Instant::now() || grant.runtime_root != runtime_root {
            return Err("运行目录或恢复授权已变化，请重新检查备份".to_string());
        }
        if step != grant.approvals + 1 || step > 2 {
            return Err("请按顺序完成两次恢复确认".to_string());
        }
        grant.approvals = step;
        Ok(())
    }

    fn cancel_restore_grant(&self, token: &str) -> Result<(), String> {
        self.restore_grants.lock().map_err(|_| "恢复授权暂时不可用".to_string())?.remove(token);
        Ok(())
    }

    fn take_restore_grant(&self, token: &str, runtime_root: &Path) -> Result<RestoreGrant, String> {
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
        if grant.runtime_root != runtime_root || grant.approvals != 2 {
            return Err("运行目录已变化或尚未完成两次确认，请重新检查备份".to_string());
        }
        Ok(grant)
    }

    // 调用者持有 IO 锁；任何文件快照与队列调整均在同一锁顺序 IO -> 队列中完成。
    pub(crate) fn sync_due(&self, store: &RuntimeStore) -> Result<Vec<DueReminderNotice>, String> {
        self.sync_reminder_candidates(features::reminder_candidates(store, chrono::Local::now().naive_local())?)
    }

    fn sync_reminder_candidates(&self, items: Vec<features::ReminderCandidate>) -> Result<Vec<DueReminderNotice>, String> {
        let mut in_flight = self
            .in_flight_reminders
            .lock()
            .map_err(|_| "提醒队列锁不可用".to_string())?;
        let mut repeated = Vec::new();
        in_flight.retain_mut(|entry| {
            let Some(current) = items.iter().find(|item| item.todo.id == entry.notice.todo.id) else { return false; };
            let binding = features::reminder_binding(&current.todo);
            let recorded = current.presented_notice_id == entry.notice.notice_id;
            // ACK 只会清除过期 snooze，不允许其他业务内容变化借同一标记保留旧通知。
            let mut acknowledged_todo = entry.notice.todo.clone();
            acknowledged_todo.snooze_until.clear();
            if binding != entry.binding && !(recorded && binding == features::reminder_binding(&acknowledged_todo)) { return false; }
            entry.notice.todo = current.todo.clone();
            entry.binding = binding;
            entry.notice.acknowledged |= recorded;
            if entry.notice.acknowledged && current.eligible {
                repeated.push(current.todo.id.clone());
                return false; // 到达再次提醒时间，旧 notice 作废；新通知排到尚未展示的队列后。
            }
            true
        });
        let mut append = |item: &features::ReminderCandidate| {
            if !in_flight.iter().any(|entry| entry.notice.todo.id == item.todo.id) {
                in_flight.push_back(ReminderQueueItem {
                    notice: DueReminderNotice { notice_id: uuid::Uuid::new_v4().simple().to_string(), todo: item.todo.clone(), acknowledged: false },
                    binding: features::reminder_binding(&item.todo), delivery_sent: false, details_requested: false,
                });
            }
        };
        for item in items.iter().filter(|item| item.eligible && !repeated.contains(&item.todo.id)) { append(item); }
        for id in &repeated {
            if let Some(item) = items.iter().find(|item| &item.todo.id == id) { append(item); }
        }
        Ok(in_flight.iter().map(|entry| entry.notice.clone()).collect())
    }

    pub(crate) fn invalidate_reminder_queue(&self) -> Result<(), String> {
        self.in_flight_reminders.lock().map_err(|_| "提醒队列锁不可用".to_string())?.clear();
        Ok(())
    }

    pub(crate) fn release_due(&self, todo_id: &str) -> Result<(), String> {
        self.in_flight_reminders.lock().map_err(|_| "提醒队列锁不可用".to_string())?
            .retain(|entry| entry.notice.todo.id != todo_id);
        Ok(())
    }

    fn reminder_head(&self, notice_id: &str) -> Result<DueReminderNotice, String> {
        let queue = self.in_flight_reminders.lock().map_err(|_| "提醒队列锁不可用".to_string())?;
        queue.front().filter(|entry| entry.notice.notice_id == notice_id).map(|entry| entry.notice.clone())
            .ok_or_else(|| "这次提醒已变化，请重新读取当前通知".to_string())
    }

    fn release_notice(&self, notice_id: &str) -> Result<(), String> {
        self.in_flight_reminders.lock().map_err(|_| "提醒队列锁不可用".to_string())?
            .retain(|entry| entry.notice.notice_id != notice_id);
        Ok(())
    }

    pub(crate) fn reminder_should_show(&self, notice_id: &str, visible: bool, minimized: bool) -> Result<bool, String> {
        let queue = self.in_flight_reminders.lock().map_err(|_| "提醒队列锁不可用".to_string())?;
        Ok(!minimized && queue.front().is_some_and(|entry| entry.notice.notice_id == notice_id
            && (!entry.delivery_sent || (!entry.notice.acknowledged && !visible))))
    }

    pub(crate) fn mark_reminder_delivered(&self, notice_id: &str) -> Result<(), String> {
        let mut queue = self.in_flight_reminders.lock().map_err(|_| "提醒队列锁不可用".to_string())?;
        if let Some(entry) = queue.front_mut().filter(|entry| entry.notice.notice_id == notice_id) { entry.delivery_sent = true; }
        Ok(())
    }

    fn request_reminder_details(&self, notice_id: &str) -> Result<(), String> {
        let mut queue = self.in_flight_reminders.lock().map_err(|_| "提醒队列锁不可用".to_string())?;
        let entry = queue.front_mut().filter(|entry| entry.notice.notice_id == notice_id && entry.notice.acknowledged)
            .ok_or_else(|| "这次提醒已变化，请重新读取当前通知".to_string())?;
        entry.details_requested = true;
        Ok(())
    }

    fn finish_reminder_details(&self, notice_id: &str) -> Result<(), String> {
        let mut queue = self.in_flight_reminders.lock().map_err(|_| "提醒队列锁不可用".to_string())?;
        if !queue.front().is_some_and(|entry| entry.notice.notice_id == notice_id && entry.details_requested) {
            return Err("提醒定位请求已变化，请重新打开".to_string());
        }
        queue.pop_front();
        Ok(())
    }
}

fn store(app: &AppHandle) -> Result<RuntimeStore, String> {
    RuntimeStore::locate(app)
}

pub(crate) fn emit_runtime_changed(app: &AppHandle) {
    let _ = app.emit("runtime-changed", ());
}

pub(crate) fn emit_level_up(app: &AppHandle, pet_id: &str, before: u64, after: &CompanionSummary) {
    if after.level > before {
        let _ = app.emit_to("pet", "pet-level-up", json!({
            "pet_id": pet_id, "level": after.level, "title": after.title,
            "text": format!("我升级了：Lv{} {}。", after.level, after.title)
        }));
    }
}

fn emit_pet_manifest_changed(app: &AppHandle, manifest: &PetManifest) -> Result<(), String> {
    windows::update_pet_titles(app, &manifest.pet.display_name);
    app.emit_to("pet", "pet-manifest-changed", manifest)
        .map_err(|err| err.to_string())?;
    let _ = app.emit_to("quick-menu", "pet-manifest-changed", manifest);
    Ok(())
}

pub(crate) fn refresh_current_pet_manifest(app: &AppHandle, pet_id: &str) -> Result<(), String> {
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

// 调用方可携带本次修改字段的原值；必须在 io_lock 内调用，避免读取与写入之间竞态。
fn checked_settings_patch(store: &RuntimeStore, patch: serde_json::Value, expected: Option<serde_json::Value>) -> CommandResult<SettingsPatch> {
    let changes = patch.as_object().ok_or_else(|| CommandError::new("validation_error", "设置内容不正确。", false))?;
    if let Some(expected) = expected {
        let baseline = expected.as_object().ok_or_else(|| CommandError::new("validation_error", "设置基线不正确。", false))?;
        let current = serde_json::to_value(store.settings_summary()?).map_err(|_| CommandError::new("operation_failed", "无法核对当前设置。", true))?;
        let current = current.as_object().ok_or_else(|| CommandError::new("operation_failed", "无法核对当前设置。", true))?;
        for (key, value) in changes {
            if value.is_null() { continue; }
            let before = baseline.get(key).ok_or_else(|| CommandError::new("validation_error", "设置基线缺少修改字段。", false))?;
            let now = current.get(key).ok_or_else(|| CommandError::new("validation_error", "设置字段不正确。", false))?;
            let same = before == now || matches!((before.as_f64(), now.as_f64()), (Some(left), Some(right)) if left == right);
            if !same { return Err(CommandError::new("settings_conflict", "设置已在其他窗口更改，当前修改仍保留；确认后可保存你的修改。", true)); }
        }
    }
    serde_json::from_value(patch).map_err(|_| CommandError::new("validation_error", "设置内容不正确。", false))
}

#[cfg(test)]
mod settings_compare_tests {
    use super::*;
    use std::fs;

    fn fixture() -> (RuntimeStore, PathBuf) {
        let store = RuntimeStore::temp_test("settings-compare");
        let file = store.root().join("desktop-pet-settings.json");
        fs::write(&file, br#"{"scale":0.7,"opacity":1.0,"ai_enabled":false}"#).unwrap();
        (store, file)
    }

    #[test]
    fn old_call_is_compatible_without_expected() {
        let (store, _) = fixture();
        let patch = checked_settings_patch(&store, json!({"scale":0.8}), None).unwrap();
        assert_eq!(store.update_settings(patch).unwrap().scale, 0.8);
    }

    #[test]
    fn compares_only_fields_in_patch() {
        let (store, _) = fixture();
        // 基线中的其他字段已过期，不应阻止不相干字段的更新；整数和小数相等。
        let patch = checked_settings_patch(&store, json!({"opacity":0.8}), Some(json!({"opacity":1,"scale":0.5}))).unwrap();
        let result = store.update_settings(patch).unwrap();
        assert_eq!(result.opacity, 0.8);
        assert_eq!(result.scale, 0.7);
    }

    #[test]
    fn conflicting_field_rejected_before_write() {
        let (store, file) = fixture();
        let before = fs::read(&file).unwrap();
        let error = checked_settings_patch(&store, json!({"scale":0.9,"ai_enabled":true}), Some(json!({"scale":0.5,"ai_enabled":false}))).unwrap_err();
        assert_eq!(error.code, "settings_conflict");
        assert_eq!(fs::read(&file).unwrap(), before);
    }

    #[test]
    fn missing_baseline_is_rejected_before_write() {
        let (store, file) = fixture();
        let before = fs::read(&file).unwrap();
        let error = checked_settings_patch(&store, json!({"scale":0.9}), Some(json!({}))).unwrap_err();
        assert_eq!(error.code, "validation_error");
        assert_eq!(fs::read(file).unwrap(), before);
    }
}

#[tauri::command]
pub fn update_runtime_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: serde_json::Value,
    expected: Option<serde_json::Value>,
) -> CommandResult<SettingsSummary> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "设置写入锁不可用".to_string())?;
    let store = store(&app)?;
    let patch = checked_settings_patch(&store, patch, expected)?;
    let changes_ai = patch.ai_enabled.is_some();
    if changes_ai { state.ai_config_revision.fetch_add(1, Ordering::SeqCst); }
    let updated = store.update_settings(patch)?;
    windows::set_pet_always_on_top(&app, updated.always_on_top)?;
    crate::appearance::apply_panel_pinned(&app, &updated)?;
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
    app.state::<crate::lifecycle::CompanionClock>().flush_locked(&store)?;
    let manifest = store.switch_pet(&pet_id)?;
    state.invalidate_ai_configuration();
    app.state::<crate::lifecycle::CompanionClock>().switched_locked(pet_id.clone())?;
    // 切换后即使又切回原宠物，也不能确认前一次尚未展示完成的主动话术。
    *state.pending_auto_talk.lock().map_err(|_| "主动陪伴状态暂不可用")? = None;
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
    pet_id: Option<String>,
) -> CommandResult<CompanionSummary> {
    let _guard = state
        .io_lock
        .lock()
        .map_err(|_| "陪伴状态写入锁不可用".to_string())?;
    let store = store(&app)?;
    let current_id = store.current_pet_id()?;
    if pet_id.as_ref().is_some_and(|id| id != &current_id) {
        return Err("宠物已切换，本次互动不计入新宠物".into());
    }
    let before = store.companion_summary(&current_id)?.level;
    let result = store.record_interaction(&current_id, &kind)?;
    emit_level_up(&app, &current_id, before, &result);
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn play_pet_action(
    app: AppHandle,
    state: State<'_, AppState>,
    action_id: String,
    pet_id: Option<String>,
) -> CommandResult<()> {
    let _guard = state.lock_io("动作状态写入锁不可用")?;
    let store = store(&app)?;
    let manifest = store.manifest(None)?;
    if pet_id.as_ref().is_some_and(|id| id != &manifest.pet.id) {
        return Err("宠物已切换，请重新选择动作".into());
    }
    let action = manifest
        .actions
        .iter()
        .find(|action| action.id == action_id && action.playable)
        .ok_or_else(|| "当前形象不支持这个动作".to_string())?;
    if matches!(action.id.as_str(), "running" | "running-left" | "running-right" | "chase-butterfly") {
        if store.settings_summary()?.roam_distance_unit == "unknown" { return Err("巡游单位尚未确认，请先在巡游设置中重新选择并保存".into()); }
        if !app.get_webview_window("pet").ok_or("桌宠窗口暂不可用")?.is_visible().map_err(|e| e.to_string())? {
            return Err("请先显示桌宠，再开始桌面活动".into());
        }
    }
    app.emit_to("pet", "pet-action", json!({ "actionId": action.id, "pet_id": manifest.pet.id }))
        .map_err(|err| err.to_string())?;
    let before = store.companion_summary(&manifest.pet.id)?.level;
    let companion = store.record_interaction(&manifest.pet.id, "manual_action")?;
    emit_level_up(&app, &manifest.pet.id, before, &companion);
    emit_runtime_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn control_pet_motion(app: AppHandle, state: State<'_, AppState>, pet_id: String, kind: String) -> CommandResult<()> {
    let _guard = state.lock_io("桌面活动状态锁不可用")?;
    if !matches!(kind.as_str(), "roam" | "chase" | "stop") {
        return Err("桌面活动类型不正确".into());
    }
    let store = store(&app)?;
    if store.current_pet_id()? != pet_id { return Err("宠物已切换，请重新操作".into()); }
    if kind != "stop" {
        let visible = app.get_webview_window("pet").ok_or("桌宠窗口暂不可用")?.is_visible().map_err(|e| e.to_string())?;
        if !visible { return Err("请先显示桌宠，再开始桌面活动".into()); }
        if store.settings_summary()?.roam_distance_unit == "unknown" { return Err("巡游单位尚未确认，请先在巡游设置中重新选择并保存".into()); }
        let manifest = store.manifest(Some(&pet_id))?;
        if !manifest.actions.iter().any(|action| action.playable && (action.id == "running-left" || action.id == "running-right")) {
            return Err("当前宠物还没有可用的跑动动作".into());
        }
    }
    app.emit_to("pet", "pet-motion-control", json!({"pet_id":pet_id,"kind":kind})).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn hide_pet_speech(app: AppHandle, state: State<'_, AppState>) -> CommandResult<()> {
    *state.pending_auto_talk.lock().map_err(|_| "主动陪伴状态暂不可用")? = None;
    app.emit_to("speech", "speech-dismissed", ()).map_err(|e| e.to_string())?;
    windows::hide_window(&app, "speech")?;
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
    let fixed_ids = ["waving", "running", "jumping", "waiting"];
    let base_items = fixed_ids.iter().map(|id| {
        let action = manifest.actions.iter().find(|action| &action.id == id);
        let label = action.map(|action| action.label.as_str()).unwrap_or(match *id { "waving" => "挥爪", "running" => "跑动", "jumping" => "跳跃", _ => "等待" });
        let mut item = menu_action(id, label);
        item.enabled = action.is_some_and(|action| action.playable);
        item
    }).collect();
    let favorite_actions: Vec<_> = manifest
        .actions
        .iter()
        .filter(|action| action.in_quick_menu && !fixed_ids.contains(&action.id.as_str()) && action.playable)
        .collect();
    let favorite_items = favorite_actions
        .iter()
        .take(4)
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
                    menu_window("panel", "控制面板", "panel"),
                    menu_page("reminders", "提醒与待办", "reminders"),
                    menu_page("ai", "AI 设置", "ai"),
                    menu_window("pets", "切换宠物", "pets"),
                    menu_window("touch", "摸摸", "touch"),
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
                    menu_window("hide", "暂时隐藏", "hide"),
                    menu_window("speech", "隐藏气泡", "speech"),
                    menu_window("quit", "退出桌宠", "quit"),
                ],
            },
        ],
        hidden_extension_count: favorite_actions.len().saturating_sub(4),
        hidden_extension_items: favorite_actions.iter().skip(4).map(|action| menu_action(&action.id, &action.label)).collect(),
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
    let (prepared, snapshot) = {
        let _guard = state.lock_io("聊天上下文读取锁不可用")?;
        let prepared = match features::prepare_chat_message(&runtime_store, request)? {
            features::PreparedChatRequest::Existing(result) => return Ok(*result),
            features::PreparedChatRequest::Pending(context) => *context,
        };
        let snapshot = crate::ai_tools::RequestSnapshot::capture(&runtime_store, &state, &prepared.pet_id)?;
        (prepared, snapshot)
    };
    {
        let _guard = state.lock_io("聊天配置检查暂时不可用")?;
        if !snapshot.is_current(&runtime_store, &state)? { return Err("宠物或服务配置已变化，本次发送已取消".into()); }
    }
    let prepared = features::execute_chat_message(prepared, &runtime_store, &state, &snapshot).await?;
    let pet_id = prepared.pet_id.clone();
    let user_message_id = prepared.user_message.id.clone();
    let action_id = prepared.action_id.clone();
    let mood = prepared.mood.clone();
    let (result, extraction) = {
        let _guard = state.lock_io("聊天记录写入锁不可用")?;
        if !snapshot.is_current(&runtime_store, &state)? { return Err("宠物、聊天数据或服务配置已变化，本次结果已失效，请重新发送".into()); }
        let level_before = runtime_store.companion_summary(&pet_id)?.level;
        let result = features::persist_chat_message(&runtime_store, prepared)?;
        if let Ok(after) = runtime_store.companion_summary(&pet_id) {
            emit_level_up(&app, &pet_id, level_before, &after);
        }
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
        json!({ "text": result.pet_message.content, "pet_id": pet_id, "action_id": action_id, "mood": mood }),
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
pub async fn send_chat_message_stream(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ChatSendRequest,
) -> CommandResult<ChatSendResult> {
    let runtime_store = store(&app)?;
    let (prepared, snapshot) = {
        let _guard = state.lock_io("聊天上下文读取锁不可用")?;
        let prepared = match features::prepare_chat_message(&runtime_store, request)? {
            features::PreparedChatRequest::Existing(result) => return Ok(*result),
            features::PreparedChatRequest::Pending(context) => *context,
        };
        let snapshot = crate::ai_tools::RequestSnapshot::capture(&runtime_store, &state, &prepared.pet_id)?;
        (prepared, snapshot)
    };
    {
        let _guard = state.lock_io("聊天配置检查暂时不可用")?;
        if !snapshot.is_current(&runtime_store, &state)? { return Err("宠物或服务配置已变化，本次发送已取消".into()); }
    }
    let req_id = prepared.client_request_id.clone();
    let stream_pet_id = prepared.pet_id.clone();
    let cancel_flag = Arc::new(AtomicBool::new(false));
    if !req_id.is_empty() {
        if let Ok(mut flags) = state.chat_cancel_flags.lock() {
            flags.insert(req_id.clone(), cancel_flag.clone());
        }
    }
    let emit_app = app.clone();
    let emit_req = req_id.clone();
    let emit_pet = stream_pet_id.clone();
    let exec_result = features::execute_chat_message_stream(
        prepared,
        &runtime_store,
        &state,
        &snapshot,
        Some(cancel_flag),
        move |delta| {
            let _ = emit_app.emit("chat-stream-delta", json!({
                "request_id": emit_req,
                "pet_id": emit_pet,
                "delta": delta,
                "done": false
            }));
        },
    ).await;
    if !req_id.is_empty() {
        if let Ok(mut flags) = state.chat_cancel_flags.lock() {
            flags.remove(&req_id);
        }
    }
    let _ = app.emit("chat-stream-delta", json!({
        "request_id": req_id,
        "pet_id": stream_pet_id,
        "delta": "",
        "done": true
    }));
    let prepared = exec_result?;
    let pet_id = prepared.pet_id.clone();
    let user_message_id = prepared.user_message.id.clone();
    let action_id = prepared.action_id.clone();
    let mood = prepared.mood.clone();
    let (result, extraction) = {
        let _guard = state.lock_io("聊天记录写入锁不可用")?;
        if !snapshot.is_current(&runtime_store, &state)? { return Err("宠物、聊天数据或服务配置已变化，本次结果已失效，请重新发送".into()); }
        let level_before = runtime_store.companion_summary(&pet_id)?.level;
        let result = features::persist_chat_message(&runtime_store, prepared)?;
        if let Ok(after) = runtime_store.companion_summary(&pet_id) {
            emit_level_up(&app, &pet_id, level_before, &after);
        }
        let extraction = if result.user_message.id == user_message_id {
            memory::prepare(&runtime_store, &pet_id, false,
                state.ai_config_revision.load(Ordering::SeqCst)).ok().flatten()
        } else { None };
        (result, extraction)
    };
    let _ = app.emit_to(
        "pet",
        "pet-speech",
        json!({ "text": result.pet_message.content, "pet_id": pet_id, "action_id": action_id, "mood": mood }),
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
pub fn cancel_chat_stream(state: State<'_, AppState>, request_id: String) -> CommandResult<bool> {
    if let Ok(flags) = state.chat_cancel_flags.lock() {
        if let Some(flag) = flags.get(&request_id) {
            flag.store(true, Ordering::SeqCst);
            return Ok(true);
        }
    }
    Ok(false)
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
    drop(_guard);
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
    state.release_due(&result.id)?;
    drop(_guard);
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
    state.release_due(&todo_id)?;
    drop(_guard);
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
    drop(_guard);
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
    state.release_due(&todo_id)?;
    drop(_guard);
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
    state.release_due(&todo_id)?;
    drop(_guard);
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
    drop(_guard);
    let _ = app.emit("reminders-changed", ());
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn get_due_reminders(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Vec<DueReminderNotice>> {
    let _guard = state.lock_io("提醒读取锁不可用")?;
    Ok(state.sync_due(&store(&app)?)?)
}

#[tauri::command]
pub fn ack_reminder_presented(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    notice_id: String,
) -> CommandResult<DueReminderNotice> {
    if window.label() != "reminder" || !window.is_visible().map_err(|e| e.to_string())?
        || window.is_minimized().map_err(|e| e.to_string())? {
        return Err("提醒窗口尚未显示，请显示窗口后重试".to_string().into());
    }
    let _guard = state.lock_io("提醒写入锁不可用")?;
    let runtime = store(&app)?;
    state.sync_due(&runtime)?;
    let before = state.reminder_head(&notice_id)?;
    if before.acknowledged {
        state.mark_reminder_delivered(&notice_id)?;
        return Ok(before);
    }
    features::acknowledge_reminder_at(&runtime, &before.todo.id, &notice_id, chrono::Local::now().naive_local())?;
    state.sync_due(&runtime)?;
    let result = state.reminder_head(&notice_id)?;
    state.mark_reminder_delivered(&notice_id)?;
    // 提醒展示已持久化；宠物资料异常不能倒转结果，也不能借提醒调用有奖励副作用的动作命令。
    let cue = runtime.current_pet_id().ok().filter(|id| !id.is_empty()).map(|pet_id| {
        let action_id = runtime.manifest(Some(&pet_id)).ok()
            .and_then(|manifest| reminder_cue_action(&result.todo.priority, &manifest.actions));
        json!({"pet_id":pet_id,"action_id":action_id,"text":features::reminder_pet_phrase(&result.todo)})
    });
    drop(_guard);
    let _ = app.emit("reminders-changed", ());
    emit_runtime_changed(&app);
    if let Some(cue) = cue { let _ = app.emit_to("pet", "pet-speech", cue); }
    Ok(result)
}

fn reminder_cue_action(priority: &str, actions: &[crate::models::ActionSpec]) -> Option<String> {
    let desired = if priority == "普通" { "waving" } else { "standing" };
    [desired, "idle"].into_iter().find(|id| actions.iter().any(|action| action.id == *id && action.playable)).map(str::to_string)
}

#[tauri::command]
pub fn resolve_due_reminder(
    app: AppHandle,
    state: State<'_, AppState>,
    todo_id: String,
    notice_id: String,
    action: String,
) -> CommandResult<TodoSummary> {
    let _guard = state.lock_io("提醒写入锁不可用")?;
    let runtime = store(&app)?;
    let result = if let Some(receipt) = features::reminder_resolution_receipt(&runtime, &todo_id, &notice_id, &action)? {
        receipt
    } else {
        state.sync_due(&runtime)?;
        let notice = state.reminder_head(&notice_id)?;
        if notice.todo.id != todo_id || !notice.acknowledged {
            return Err("本次提醒尚未确认展示或已经变化，请重新读取".to_string().into());
        }
        features::resolve_due_reminder(&runtime, &todo_id, &notice_id, &action)?
    };
    // 旧收据可重试，但绝不能释放同一待办后来产生的新 notice。
    state.release_notice(&notice_id)?;
    drop(_guard);
    let _ = app.emit("reminders-changed", ());
    emit_runtime_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn open_reminder_details(
    app: AppHandle,
    state: State<'_, AppState>,
    notice_id: String,
) -> CommandResult<ReminderFocusTarget> {
    let target = {
        let _guard = state.lock_io("提醒读取锁不可用")?;
        state.sync_due(&store(&app)?)?;
        let notice = state.reminder_head(&notice_id)?;
        if !notice.acknowledged { return Err("请先重试保存本次展示记录".to_string().into()); }
        ReminderFocusTarget { notice_id: notice.notice_id, todo_id: notice.todo.id }
    };
    // focus-reminder 自身经过面板的脏草稿导航守卫，不再发送第二次 navigate-page。
    windows::show_window(&app, "main", true)?;
    {
        let _guard = state.lock_io("提醒定位锁不可用")?;
        state.sync_due(&store(&app)?)?;
        state.request_reminder_details(&target.notice_id)?;
    }
    app.emit_to("main", "focus-reminder", target.clone()).map_err(|e| e.to_string())?;
    Ok(target)
}

#[tauri::command]
pub fn confirm_reminder_details_opened(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    notice_id: String,
) -> CommandResult<()> {
    if window.label() != "main" || !window.is_visible().map_err(|e| e.to_string())?
        || window.is_minimized().map_err(|e| e.to_string())? {
        return Err("管理窗口尚未显示，提醒仍保留".to_string().into());
    }
    {
        let _guard = state.lock_io("提醒定位锁不可用")?;
        state.sync_due(&store(&app)?)?;
        state.finish_reminder_details(&notice_id)?;
    }
    let _ = app.emit("reminders-changed", ());
    Ok(())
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
    state.invalidate_material_configuration();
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
pub fn create_pet_memory(app: AppHandle, state: State<'_, AppState>, input: MemoryCreateInput) -> CommandResult<PetMemorySnapshot> {
    let _guard = state.lock_io("记忆写入锁不可用")?;
    let pet_id = input.pet_id.clone();
    let result = memory::create(&store(&app)?, input)?;
    let _ = app.emit("pet-memory-changed", json!({"pet_id": pet_id}));
    Ok(result)
}

#[tauri::command]
pub fn delete_pet_memory(app: AppHandle, state: State<'_, AppState>, input: MemoryDeleteInput) -> CommandResult<PetMemorySnapshot> {
    let _guard = state.lock_io("记忆删除锁不可用")?;
    let pet_id = input.pet_id.clone();
    let result = memory::delete(&store(&app)?, input)?;
    let _ = app.emit("pet-memory-changed", json!({"pet_id": pet_id}));
    Ok(result)
}

#[tauri::command]
pub fn reveal_export_folder(app: AppHandle) -> CommandResult<()> {
    let runtime = store(&app)?;
    let directory = content::dialog_directory(&runtime, "default_export_dir")?;
    content::reveal_directory(&directory).map_err(|_| "导出目录暂时无法打开".to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn export_pet_memory(app: AppHandle, state: State<'_, AppState>, pet_id: String) -> CommandResult<MemoryExportResult> {
    let runtime = store(&app)?;
    let bytes = {
        let _guard = state.lock_io("记忆导出读取锁不可用")?;
        memory::export_bytes(&runtime, &pet_id)?
    };
    let directory = content::dialog_directory(&runtime, "default_export_dir")?;
    let io_lock = state.io_lock_handle();
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let path = rfd::FileDialog::new().set_title("导出陪伴记忆").set_directory(directory)
            .set_file_name(format!("{pet_id}-陪伴记忆.json")).add_filter("JSON 记忆文件", &["json"]).save_file();
        let Some(path) = path else { return Ok::<_, String>(MemoryExportResult { saved: false }); };
        std::fs::write(&path, bytes).map_err(|_| "记忆文件未能写入，请选择可写入的位置".to_string())?;
        let _guard = io_lock.lock().map_err(|_| "记忆已导出，但目录偏好未保存".to_string())?;
        content::remember_file_directory(&runtime, "default_export_dir", &path)
            .map_err(|_| "记忆已导出，但目录偏好未保存".to_string())?;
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
pub fn unlink_extension_action(app: AppHandle, state: State<'_, AppState>, pet_id: String, action_id: String) -> CommandResult<PetSetupStatus> {
    let _guard = state.lock_io("素材写入锁不可用")?;
    let result = content::unlink_extension_action(&store(&app)?, &pet_id, &action_id)?;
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
        content::remember_file_directory(&runtime, content::asset_dialog_directory_key(&request.kind), &selected[0])?;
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
    let runtime_root = runtime.root().canonicalize().map_err(|_| "运行目录不可用".to_string())?;
    let remembered_runtime = runtime.clone();
    let (mut inspection, path, fingerprint) =
        tauri::async_runtime::spawn_blocking(move || content::inspect_personal_backup(&runtime))
            .await
            .map_err(|_| "备份检查任务没有完成".to_string())??;
    {
        let _guard = state.lock_io("目录偏好保存锁不可用")?;
        content::remember_file_directory(&remembered_runtime, "default_upload_dir", &path)?;
    }
    inspection.token = state.register_restore_grant(runtime_root, path, fingerprint)?;
    Ok(inspection)
}

#[tauri::command]
pub fn confirm_personal_backup_restore(
    app: AppHandle,
    state: State<'_, AppState>,
    token: String,
    step: u8,
) -> CommandResult<()> {
    let runtime_root = store(&app)?.root().canonicalize().map_err(|_| "运行目录不可用".to_string())?;
    Ok(state.confirm_restore_grant(&token, &runtime_root, step)?)
}

#[tauri::command]
pub fn cancel_personal_backup_restore(state: State<'_, AppState>, token: String) -> CommandResult<()> {
    Ok(state.cancel_restore_grant(&token)?)
}

#[tauri::command]
pub async fn restore_personal_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    token: String,
) -> CommandResult<RestoreSummary> {
    let runtime = store(&app)?;
    let runtime_root = runtime.root().canonicalize().map_err(|_| "运行目录不可用".to_string())?;
    let grant = state.take_restore_grant(&token, &runtime_root)?;
    let restore_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = restore_app.state::<AppState>();
        let _guard = state.lock_io("恢复写入锁不可用")?;
        if runtime.root().canonicalize().ok().as_ref() != Some(&grant.runtime_root) {
            return Err("运行目录已变化，未执行恢复，请重新检查备份".to_string());
        }
        let clock = restore_app.state::<crate::lifecycle::CompanionClock>();
        clock.flush_locked(&runtime)?;
        // 和替换文件处于同一把锁内，旧网络结果不能在恢复完成后抢先提交。
        state.invalidate_ai_configuration();
        // 即使恢复后仍是同一宠物，旧气泡的迟到 ACK 也不得增加恢复后的经验。
        *state.pending_auto_talk.lock().map_err(|_| "主动陪伴状态暂不可用".to_string())? = None;
        if let Ok(family) = runtime.family() {
            for pet in family.pets { state.invalidate_pet_data(&pet.id)?; }
        }
        let restored = content::restore_personal_backup(&runtime, &grant.path, Some(&grant.fingerprint));
        // 提醒文件可能已被部分替换，旧窗口的通知与定位请求必须同时失效。
        let reminder_invalidated = state.invalidate_reminder_queue();
        // 即使部分恢复失败，计时目标也必须与最终落盘的当前宠物一致。
        let clock_reset = runtime.current_pet_id().and_then(|pet_id| clock.switched_locked(pet_id));
        // 部分文件替换后失败时也作废运行中的记忆请求，同时优先保留原恢复错误。
        let invalidated = memory::invalidate_restored_extractions(&runtime);
        let data_invalidated = (|| -> Result<(), String> {
            if let Ok(family) = runtime.family() {
                for pet in family.pets { state.invalidate_pet_data(&pet.id)?; }
            }
            Ok(())
        })();
        let result = restored?;
        clock_reset?;
        invalidated?;
        data_invalidated?;
        reminder_invalidated?;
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
    if !windows::window_state(&app).pet_visible { return Err("桌宠已隐藏，本次追逐取消".into()); }
    Ok(windows::show_butterfly(&app, &direction)?)
}

#[tauri::command]
pub fn show_pet_speech(app: AppHandle, state: State<'_, AppState>, text: String, auto_pet_id: Option<String>, manual_pet_id: Option<String>, target_pet_id: Option<String>) -> CommandResult<()> {
    let _guard = state.lock_io("陪伴状态读取锁不可用")?;
    let runtime = store(&app)?;
    let settings = runtime.settings_summary()?;
    let current_pet_id = runtime.current_pet_id()?;
    if target_pet_id.as_ref().is_some_and(|id| id != &current_pet_id) { return Ok(()); }
    if text.trim().is_empty() { return Ok(()); }
    if text.chars().count() > 1200 { return Err("气泡文字过长".into()); }
    if !windows::window_state(&app).pet_visible { return Ok(()); }
    if auto_pet_id.is_some() && manual_pet_id.is_some() { return Err("气泡请求类型不正确".into()); }
    let automatic = auto_pet_id.is_some();
    let request_id = if let Some(pet_id) = auto_pet_id.or(manual_pet_id) {
        if (automatic && !settings.talk_enabled) || runtime.current_pet_id()? != pet_id { return Ok(()); }
        let id = uuid::Uuid::new_v4().to_string();
        *state.pending_auto_talk.lock().map_err(|_| "主动陪伴状态暂不可用")? = Some((id.clone(), pet_id, automatic));
        Some(id)
    } else {
        *state.pending_auto_talk.lock().map_err(|_| "主动陪伴状态暂不可用")? = None;
        None
    };
    app.emit_to("speech", "speech-content", serde_json::json!({
        "text": text, "duration": settings.bubble_duration,
        "style": settings.bubble_style, "fill": settings.bubble_fill,
        "outline": settings.bubble_outline, "color": settings.bubble_text, "request_id": request_id,
        "pet_id": current_pet_id
    })).map_err(|_| "气泡暂时无法显示")?;
    Ok(())
}

#[tauri::command]
pub fn confirm_auto_talk(app: AppHandle, state: State<'_, AppState>, request_id: String) -> CommandResult<()> {
    let _guard = state.lock_io("陪伴状态写入锁不可用")?;
    let mut pending = state.pending_auto_talk.lock().map_err(|_| "主动陪伴状态暂不可用")?;
    if pending.as_ref().map(|item| item.0.as_str()) != Some(request_id.as_str()) { return Ok(()); }
    let (_, pet_id, automatic) = pending.as_ref().ok_or("主动陪伴状态已失效")?;
    let runtime = store(&app)?;
    if runtime.current_pet_id()? == *pet_id && (!automatic || runtime.settings_summary()?.talk_enabled)
        && windows::window_state(&app).pet_visible
        && app.get_webview_window("speech").is_some_and(|window| window.is_visible().unwrap_or(false)) {
        let before = runtime.companion_summary(pet_id)?.level;
        let after = runtime.record_interaction(pet_id, "talk")?;
        emit_level_up(&app, pet_id, before, &after);
        let _ = app.emit("runtime-changed", ());
    }
    // 写入成功或展示已失效才消费确认；写入失败保留状态且返回明确错误。
    *pending = None;
    Ok(())
}

#[tauri::command]
pub fn place_speech_bubble(app: AppHandle, state: State<'_, AppState>, width: f64, height: f64, pet_id: Option<String>, request_id: Option<String>) -> CommandResult<()> {
    if !width.is_finite() || !height.is_finite() || !(24.0..=360.0).contains(&width) || !(24.0..=480.0).contains(&height) {
        return Err("气泡尺寸不正确".into());
    }
    let _guard = state.lock_io("气泡展示状态暂不可用")?;
    let current_pet_id = store(&app)?.current_pet_id()?;
    if pet_id.as_ref().is_some_and(|id| id != &current_pet_id) {
        return Err("当前宠物已变化，本次气泡已取消".into());
    }
    if let Some(request_id) = request_id {
        let pending = state.pending_auto_talk.lock().map_err(|_| "主动陪伴状态暂不可用")?;
        if !pending.as_ref().is_some_and(|(id, pet, _)| id == &request_id && pet == &current_pet_id) {
            return Err("这条气泡请求已失效".into());
        }
    }
    if !windows::window_state(&app).pet_visible { return Err("桌宠已隐藏，本次气泡已取消".into()); }
    let bubble = app.get_webview_window("speech").ok_or("气泡窗口不可用")?;
    bubble.set_size(tauri::LogicalSize::new(width, height)).map_err(|_| "无法调整气泡大小")?;
    bubble.set_ignore_cursor_events(true).map_err(|_| "无法设置气泡鼠标穿透")?;
    windows::position_speech_bubble(&app)?;
    if windows::window_state(&app).pet_visible { bubble.show().map_err(|_| "无法显示气泡")?; }
    Ok(())
}

#[tauri::command]
pub fn show_quick_menu(app: AppHandle, screen_x: i32, screen_y: i32) -> CommandResult<()> {
    windows::show_quick_menu(&app, screen_x, screen_y)?;
    app.emit_to("quick-menu", "quick-menu-opened", ()).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn set_pet_always_on_top(app: AppHandle, enabled: bool) -> CommandResult<()> {
    Ok(windows::set_pet_always_on_top(&app, enabled)?)
}

#[tauri::command]
pub fn quit_app(app: AppHandle) -> CommandResult<()> {
    Ok(crate::lifecycle::quit(&app)?)
}

#[tauri::command]
pub fn request_safe_exit(app: AppHandle) -> CommandResult<()> {
    Ok(crate::lifecycle::request_safe_exit(&app)?)
}

#[tauri::command]
pub fn respond_safe_exit(app: AppHandle, window: tauri::WebviewWindow, request_id: String, ready: bool) -> CommandResult<()> {
    Ok(crate::lifecycle::respond_safe_exit(&app, &request_id, window.label(), ready)?)
}

#[cfg(test)]
mod reminder_queue_tests {
    use super::*;

    fn candidate(id: &str, eligible: bool, notice: &str) -> features::ReminderCandidate {
        features::ReminderCandidate {
            todo: TodoSummary {
                id: id.into(), title: format!("隔离队列 {id}"), note: String::new(), category: "生活".into(), priority: "普通".into(),
                due_at: "2026-10-31T09:00".into(), repeat: "none".into(), status: "open".into(), pinned: false,
                important_interval_minutes: 0, remind_once: false, snooze_until: String::new(), created_at: String::new(), updated_at: String::new(),
                completed_at: String::new(), deleted_at: String::new(), last_reminded_at: String::new(), remind_count: u64::from(!notice.is_empty()),
            }, eligible, presented_notice_id: notice.into(),
        }
    }

    #[test]
    fn reminder_cue_only_uses_current_manifest_playable_actions() {
        let action = |id: &str, playable| crate::models::ActionSpec {
            id: id.into(), label: id.into(), source: "qa".into(), asset_path: String::new(), row: Some(0), frame_count: 1,
            durations: vec![100], in_quick_menu: false, base_action: true, playable, can_revert_override: false,
        };
        let actions = [action("idle", true), action("waving", true), action("standing", true)];
        assert_eq!(reminder_cue_action("普通", &actions).as_deref(), Some("waving"));
        assert_eq!(reminder_cue_action("紧急", &actions).as_deref(), Some("standing"));
        let incomplete = [action("idle", true), action("standing", false)];
        assert_eq!(reminder_cue_action("重要", &incomplete).as_deref(), Some("idle"));
        assert!(reminder_cue_action("重要", &[action("running-right", true)]).is_none());
    }

    #[test]
    fn reminder_queue_keeps_all_items_stable_and_rotates_repeated_head_after_unseen() {
        let state = AppState::default();
        let queue = state.sync_reminder_candidates((0..12).map(|index| candidate(&format!("todo-{index}"), true, "")).collect()).unwrap();
        assert_eq!(queue.len(), 12);
        let old_id = queue[0].notice_id.clone();
        state.mark_reminder_delivered(&old_id).unwrap();
        assert!(!state.reminder_should_show(&old_id, true, false).unwrap());
        let cooldown = state.sync_reminder_candidates((0..12).rev().map(|index| candidate(&format!("todo-{index}"), index != 0, if index == 0 { &old_id } else { "" })).collect()).unwrap();
        assert_eq!(cooldown.iter().map(|x| &x.notice_id).collect::<Vec<_>>(), queue.iter().map(|x| &x.notice_id).collect::<Vec<_>>());
        assert!(cooldown[0].acknowledged);
        let repeated = state.sync_reminder_candidates((0..12).map(|index| candidate(&format!("todo-{index}"), true, if index == 0 { &old_id } else { "" })).collect()).unwrap();
        assert_eq!(repeated[0].todo.id, "todo-1");
        assert_eq!(repeated[11].todo.id, "todo-0");
        assert_ne!(repeated[11].notice_id, old_id);
        assert!(!repeated[11].acknowledged);
        assert!(state.reminder_head(&old_id).is_err());
        state.release_notice(&old_id).unwrap();
        assert_eq!(state.in_flight_reminders.lock().unwrap().len(), 12);
        assert!(state.reminder_should_show(&repeated[0].notice_id, true, false).unwrap());
    }

    #[test]
    fn reminder_queue_accepts_only_own_ack_snooze_clear_and_invalidates_edits() {
        let state = AppState::default();
        let mut first = candidate("a", true, "");
        first.todo.snooze_until = "2026-10-31T10:00".into();
        let id = state.sync_reminder_candidates(vec![first]).unwrap()[0].notice_id.clone();
        let ack = candidate("a", false, &id);
        assert_eq!(state.sync_reminder_candidates(vec![ack]).unwrap()[0].notice_id, id);
        let mut edited = candidate("a", false, &id);
        edited.todo.title = "已编辑，应撤销旧通知".into();
        assert!(state.sync_reminder_candidates(vec![edited]).unwrap().is_empty());
        assert!(state.reminder_head(&id).is_err());
    }

    #[test]
    fn reminder_details_requires_opened_current_notice_and_restore_revokes_it() {
        let state = AppState::default();
        let id = state.sync_reminder_candidates(vec![candidate("a", true, "")]).unwrap()[0].notice_id.clone();
        assert!(state.request_reminder_details(&id).is_err());
        state.sync_reminder_candidates(vec![candidate("a", false, &id)]).unwrap();
        assert!(state.finish_reminder_details(&id).is_err());
        state.request_reminder_details(&id).unwrap();
        state.invalidate_reminder_queue().unwrap();
        let replacement = state.sync_reminder_candidates(vec![candidate("b", true, "")]).unwrap()[0].notice_id.clone();
        assert!(state.finish_reminder_details(&id).is_err());
        assert_eq!(state.reminder_head(&replacement).unwrap().todo.id, "b");
        state.sync_reminder_candidates(vec![candidate("b", false, &replacement)]).unwrap();
        state.request_reminder_details(&replacement).unwrap();
        state.finish_reminder_details(&replacement).unwrap();
        assert!(state.in_flight_reminders.lock().unwrap().is_empty());
    }

    #[test]
    fn reminder_hidden_before_ack_can_reappear_but_minimized_visible_and_old_notices_cannot() {
        let state = AppState::default();
        let id = state.sync_reminder_candidates(vec![candidate("a", true, "")]).unwrap()[0].notice_id.clone();
        state.mark_reminder_delivered(&id).unwrap();
        assert!(state.reminder_should_show(&id, false, false).unwrap());
        assert!(!state.reminder_should_show(&id, true, false).unwrap());
        assert!(!state.reminder_should_show(&id, false, true).unwrap());
        state.sync_reminder_candidates(vec![candidate("a", false, &id)]).unwrap();
        assert!(!state.reminder_should_show(&id, false, false).unwrap());
        state.release_notice(&id).unwrap();
        state.sync_reminder_candidates(vec![candidate("b", true, "")]).unwrap();
        assert!(!state.reminder_should_show(&id, false, false).unwrap());
    }
}

#[cfg(test)]
mod backup_restore_grant_tests {
    use super::*;

    fn register(state: &AppState) -> (String, PathBuf) {
        let root = PathBuf::from("isolated-runtime");
        let token = state.register_restore_grant(root.clone(), root.join("backup.zip"), "fixture-sha256".into()).unwrap();
        (token, root)
    }

    #[test]
    fn confirmation_is_ordered_and_grant_is_single_use() {
        let state = AppState::default();
        let (token, root) = register(&state);
        assert!(state.confirm_restore_grant(&token, &root, 2).is_err());
        state.confirm_restore_grant(&token, &root, 1).unwrap();
        assert!(state.confirm_restore_grant(&token, &root, 1).is_err());
        state.confirm_restore_grant(&token, &root, 2).unwrap();
        assert!(state.confirm_restore_grant(&token, &root, 3).is_err());
        let grant = state.take_restore_grant(&token, &root).unwrap();
        assert_eq!(grant.fingerprint, "fixture-sha256");
        assert!(state.take_restore_grant(&token, &root).is_err());
    }

    #[test]
    fn direct_commit_without_two_confirmations_consumes_no_write_grant() {
        let state = AppState::default();
        let (token, root) = register(&state);
        state.confirm_restore_grant(&token, &root, 1).unwrap();
        assert!(state.take_restore_grant(&token, &root).is_err());
        assert!(state.confirm_restore_grant(&token, &root, 2).is_err());
    }

    #[test]
    fn cancellation_is_idempotent_and_revokes_confirmation() {
        let state = AppState::default();
        let (token, root) = register(&state);
        state.confirm_restore_grant(&token, &root, 1).unwrap();
        state.cancel_restore_grant(&token).unwrap();
        state.cancel_restore_grant(&token).unwrap();
        assert!(state.confirm_restore_grant(&token, &root, 2).is_err());
        assert!(state.take_restore_grant(&token, &root).is_err());
    }

    #[test]
    fn changed_runtime_is_rejected_before_confirmation_and_commit() {
        let state = AppState::default();
        let (token, root) = register(&state);
        let other = PathBuf::from("other-isolated-runtime");
        assert!(state.confirm_restore_grant(&token, &other, 1).is_err());
        state.confirm_restore_grant(&token, &root, 1).unwrap();
        state.confirm_restore_grant(&token, &root, 2).unwrap();
        assert!(state.take_restore_grant(&token, &other).is_err());
        assert!(state.take_restore_grant(&token, &root).is_err());
    }

    #[test]
    fn expired_grant_cannot_confirm_or_commit() {
        let state = AppState::default();
        let (token, root) = register(&state);
        state.restore_grants.lock().unwrap().get_mut(&token).unwrap().expires_at = Instant::now() - Duration::from_secs(1);
        assert!(state.confirm_restore_grant(&token, &root, 1).is_err());
        assert!(state.take_restore_grant(&token, &root).is_err());
    }
}
