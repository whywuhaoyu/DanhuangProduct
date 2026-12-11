//! 只自动保存非敏感字段。密钥、当前服务切换和网络操作仍由用户明确触发。
use crate::commands::AppState;
use crate::features;
use crate::models::{CommandError, ProviderSummary, ProviderUpdateInput};
use crate::runtime::RuntimeStore;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter, State};

type CommandResult<T> = Result<T, CommandError>;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct ProviderFields {
    pub api_format: Option<String>,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub enabled: Option<bool>,
}

#[tauri::command]
pub fn get_ai_provider_defaults(provider_id: String) -> CommandResult<ProviderFields> {
    let presets: serde_json::Value = serde_json::from_str(include_str!("ai_provider_presets.json")).map_err(|_| "服务预设暂时不可用")?;
    let item = presets.get(&provider_id).and_then(serde_json::Value::as_object).ok_or("没有找到这个服务的默认配置")?;
    let text = |key: &str| item.get(key).and_then(serde_json::Value::as_str).map(str::to_string);
    Ok(ProviderFields { api_format: text("api_format"), base_url: text("base_url"), model: text("model"), enabled: item.get("enabled").and_then(serde_json::Value::as_bool) })
}

fn check_provider_fields(current: &ProviderSummary, patch: &ProviderFields, expected: &ProviderFields) -> Result<(), String> {
    if patch.api_format.as_ref().is_some_and(|_| expected.api_format.as_ref() != Some(&current.api_format))
        || patch.base_url.as_ref().is_some_and(|_| expected.base_url.as_ref() != Some(&current.base_url))
        || patch.model.as_ref().is_some_and(|_| expected.model.as_ref() != Some(&current.model))
        || patch.enabled.is_some_and(|_| expected.enabled != Some(current.enabled)) {
        return Err("服务配置已在其他窗口更改，当前修改仍保留，请确认后重试".into());
    }
    Ok(())
}
fn provider_patch(store: &RuntimeStore, provider_id: String, patch: ProviderFields, expected: ProviderFields) -> Result<Vec<ProviderSummary>, String> {
    let providers = features::list_providers(store)?;
    let current = providers.iter().find(|item| item.id == provider_id).ok_or("没有找到这个 AI 服务")?;
    check_provider_fields(current, &patch, &expected)?;
    if patch.api_format.is_none() && patch.base_url.is_none() && patch.model.is_none() && patch.enabled.is_none() { return Ok(providers); }
    features::update_provider(store, ProviderUpdateInput { provider_id, api_format: patch.api_format, base_url: patch.base_url,
        model: patch.model, enabled: patch.enabled, api_key: None, clear_saved_key: None, make_active: None })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_cas_checks_only_changed_fields_and_rejects_stale_baseline() {
        let current = ProviderSummary { id: "qa".into(), display_name: "qa".into(), api_format: "chat_completions".into(),
            base_url: "https://example.invalid".into(), model: "new-model".into(), default_model: "".into(), models: vec![],
            enabled: true, active: false, key_configured: false, recommendation: "".into(), diagnostic_hint: "".into() };
        let patch = ProviderFields { base_url: Some("https://new.invalid".into()), ..Default::default() };
        let expected = ProviderFields { base_url: Some("https://example.invalid".into()), model: Some("old-model".into()), ..Default::default() };
        assert!(check_provider_fields(&current, &patch, &expected).is_ok());
        let conflict = ProviderFields { model: Some("another".into()), ..Default::default() };
        assert!(check_provider_fields(&current, &conflict, &expected).is_err());
        assert!(check_provider_fields(&current, &conflict, &ProviderFields::default()).is_err());
    }
    #[test]
    fn companion_cas_checks_only_changed_toggle() {
        let patch = CompanionFields { auto_talk_use_ai: Some(true), ..Default::default() };
        let expected = CompanionFields { auto_talk_use_ai: Some(false), fallback_enabled: Some(false) };
        assert!(check_companion_fields(false, true, &patch, &expected).is_ok());
        assert!(check_companion_fields(true, true, &patch, &expected).is_err());
    }
}

#[tauri::command]
pub fn patch_ai_provider(app: AppHandle, state: State<'_, AppState>, provider_id: String, patch: ProviderFields, expected: ProviderFields) -> CommandResult<Vec<ProviderSummary>> {
    let _guard = state.lock_io("AI 服务配置保存暂时不可用")?;
    let changed = patch.api_format.is_some() || patch.base_url.is_some() || patch.model.is_some() || patch.enabled.is_some();
    let result = provider_patch(&RuntimeStore::locate(&app)?, provider_id, patch, expected)?;
    if changed { state.invalidate_ai_configuration(); state.invalidate_material_configuration(); let _ = app.emit("runtime-changed", ()); }
    Ok(result)
}

#[tauri::command]
pub fn commit_ai_provider_explicit(app: AppHandle, state: State<'_, AppState>, provider_id: String,
    expected: ProviderFields, api_key: Option<String>, clear_saved_key: Option<bool>, make_active: Option<bool>) -> CommandResult<Vec<ProviderSummary>> {
    let _guard = state.lock_io("AI 服务配置保存暂时不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let providers = features::list_providers(&store)?;
    let current = providers.iter().find(|item| item.id == provider_id).ok_or("没有找到这个 AI 服务")?;
    // 保存密钥和切换服务必须和用户核对过的地址、模型绑定，比较与写入处于同一锁。
    let all = ProviderFields { api_format: Some(String::new()), base_url: Some(String::new()), model: Some(String::new()), enabled: Some(false) };
    check_provider_fields(current, &all, &expected)?;
    state.invalidate_ai_configuration(); state.invalidate_material_configuration();
    let result = features::update_provider(&store, ProviderUpdateInput { provider_id, api_format: None, base_url: None, model: None,
        enabled: None, api_key, clear_saved_key, make_active })?;
    let _ = app.emit("runtime-changed", ());
    Ok(result)
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct CompanionFields { pub auto_talk_use_ai: Option<bool>, pub fallback_enabled: Option<bool> }

#[derive(Serialize)]
pub struct CompanionSaved { pub auto_talk_use_ai: bool, pub fallback_enabled: bool }

fn check_companion_fields(current_auto: bool, current_fallback: bool, patch: &CompanionFields, expected: &CompanionFields) -> Result<(), String> {
    if patch.auto_talk_use_ai.is_some_and(|_| expected.auto_talk_use_ai != Some(current_auto))
        || patch.fallback_enabled.is_some_and(|_| expected.fallback_enabled != Some(current_fallback)) {
        return Err("陪伴设置已在其他窗口更改，当前修改仍保留，请确认后重试".into());
    }
    Ok(())
}
fn companion_patch(store: &RuntimeStore, provider_id: &str, patch: CompanionFields, expected: CompanionFields) -> Result<CompanionSaved, String> {
    let ai = features::ai_status(store)?;
    if ai.active_provider_id != provider_id { return Err("当前服务已变化，请重新读取后保存".into()); }
    let mut settings = store.settings_value()?;
    let current_auto = settings.get("auto_talk_use_ai").and_then(|value| value.as_bool()).unwrap_or(false);
    let current_fallback = ai.fallback_enabled;
    check_companion_fields(current_auto, current_fallback, &patch, &expected)?;
    if patch.auto_talk_use_ai.is_none() && patch.fallback_enabled.is_none() {
        return Ok(CompanionSaved { auto_talk_use_ai: current_auto, fallback_enabled: current_fallback });
    }
    let object = settings.as_object_mut().ok_or("设置格式不正确")?;
    if let Some(value) = patch.auto_talk_use_ai { object.insert("auto_talk_use_ai".into(), json!(value)); }
    if let Some(value) = patch.fallback_enabled { object.insert("ai_fallback_enabled".into(), json!(value)); }
    store.write_value("desktop-pet-settings.json", &settings)?;
    Ok(CompanionSaved { auto_talk_use_ai: patch.auto_talk_use_ai.unwrap_or(current_auto), fallback_enabled: patch.fallback_enabled.unwrap_or(current_fallback) })
}

#[tauri::command]
pub fn patch_ai_companion_preferences(app: AppHandle, state: State<'_, AppState>, provider_id: String, patch: CompanionFields, expected: CompanionFields) -> CommandResult<CompanionSaved> {
    let _guard = state.lock_io("AI 陪伴设置保存暂时不可用")?;
    let changed = patch.auto_talk_use_ai.is_some() || patch.fallback_enabled.is_some();
    let result = companion_patch(&RuntimeStore::locate(&app)?, &provider_id, patch, expected)?;
    if changed { state.invalidate_ai_configuration(); let _ = app.emit("runtime-changed", ()); }
    Ok(result)
}
