use crate::commands::AppState;
use crate::content;
use crate::models::{CommandError, SettingsSummary};
use crate::runtime::{validate_pet_id, RuntimeStore};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use image::{ImageFormat, ImageReader};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Component, Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

type CommandResult<T> = Result<T, CommandError>;
const MAX_BACKGROUND_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct ChatBackgroundCandidate {
    pub pet_id: String,
    pub asset: String,
    pub label: String,
    pub kind: String,
    pub preview_data_url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatBackgroundEditor {
    pub pet_id: String,
    pub background_asset: Option<String>,
    pub background_overridden: bool,
    pub background_opacity: f64,
    pub candidates: Vec<ChatBackgroundCandidate>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SpeechAppearanceDraft {
    pub style: String,
    pub fill: String,
    pub outline: String,
    pub color: String,
    pub duration: f64,
}

fn relative_asset(value: &str) -> Result<String, String> {
    let normalized = value.replace('\\', "/");
    if normalized.is_empty() || normalized.contains(':') || normalized.chars().any(char::is_control)
        || Path::new(&normalized).components().any(|part| !matches!(part, Component::Normal(_))) {
        return Err("背景资源路径不正确".into());
    }
    Ok(normalized)
}

fn asset_file(store: &RuntimeStore, value: &str) -> Result<(String, PathBuf), String> {
    let relative = relative_asset(value)?;
    let root = store.root().canonicalize().map_err(|_| "运行目录不可用")?;
    let file = root.join(&relative).canonicalize().map_err(|_| "背景图片不存在，请重新选择")?;
    if !file.starts_with(&root) || !file.is_file() { return Err("背景图片不在允许的运行目录内".into()); }
    Ok((relative, file))
}

pub(crate) fn image_bytes(file: &Path) -> Result<(Vec<u8>, &'static str, &'static str, String), String> {
    let metadata = fs::metadata(file).map_err(|_| "图片无法读取，请重新选择")?;
    if metadata.len() > MAX_BACKGROUND_BYTES { return Err("背景图片不能超过 20 MB".into()); }
    let bytes = fs::read(file).map_err(|_| "图片无法读取，请重新选择")?;
    let format = image::guess_format(&bytes).map_err(|_| "请选择 PNG、JPG 或 WebP 图片")?;
    let (mime, extension) = match format {
        ImageFormat::Png => ("image/png", "png"),
        ImageFormat::Jpeg => ("image/jpeg", "jpg"),
        ImageFormat::WebP => ("image/webp", "webp"),
        _ => return Err("请选择 PNG、JPG 或 WebP 图片".into()),
    };
    let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| "图片损坏或尺寸过大，请换一张图片")?;
    let mut preview = Cursor::new(Vec::new());
    image.thumbnail(480, 320).write_to(&mut preview, ImageFormat::Png).map_err(|_| "背景预览无法生成")?;
    Ok((bytes, mime, extension, format!("data:image/png;base64,{}", BASE64.encode(preview.into_inner()))))
}

fn chat_settings(store: &RuntimeStore, pet_id: &str) -> Result<Value, String> {
    validate_pet_id(pet_id)?;
    store.pet_entry(pet_id)?;
    let relative = format!("pet-state/{pet_id}/chat-ui-settings.json");
    if !store.root().join(&relative).exists() {
        // 缺少覆盖键表示继承工作台；保存空字符串才是用户明确不使用背景。
        return Ok(json!({"version":1,"background_opacity":0.16}));
    }
    let value = store.read_value(&relative).map_err(|_| "聊天背景配置无法读取，已保留原文件")?;
    if !value.is_object() { return Err("聊天背景配置格式不正确，已保留原文件".into()); }
    Ok(value)
}

fn candidate(store: &RuntimeStore, pet_id: &str, value: &str, label: String, kind: &str) -> Result<ChatBackgroundCandidate, String> {
    let (asset, file) = asset_file(store, value)?;
    let (_, _, _, preview_data_url) = image_bytes(&file)?;
    Ok(ChatBackgroundCandidate { pet_id: pet_id.into(), asset, label, kind: kind.into(),
        preview_data_url })
}

fn editor(store: &RuntimeStore, pet_id: &str, include_candidates: bool) -> Result<ChatBackgroundEditor, String> {
    let pet = store.pet_entry(pet_id)?;
    let settings = chat_settings(store, pet_id)?;
    let current = settings.get("background_image").and_then(Value::as_str).filter(|value| !value.is_empty());
    let opacity = settings.get("background_opacity").and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(0.16).clamp(0.0, 0.9);
    let mut sources = vec![(pet.identity_image, "主像素图".to_string(), "identity")];
    sources.extend(pet.reference_images.into_iter().enumerate().map(|(index, value)| (value, format!("参考照片 {}", index + 1), "reference")));
    if let Some(current) = current { sources.push((current.into(), "当前背景".into(), "current")); }
    let mut candidates = Vec::new();
    for (value, label, kind) in sources.into_iter().filter(|_| include_candidates) {
        if value.is_empty() || candidates.iter().any(|item: &ChatBackgroundCandidate| item.asset == value.replace('\\', "/")) { continue; }
        // 缺失的旧参考图不阻断其余候选；当前背景仍保留登记，可由用户明确清空或替换。
        if let Ok(item) = candidate(store, pet_id, &value, label, kind) { candidates.push(item); }
    }
    Ok(ChatBackgroundEditor { pet_id: pet_id.into(), background_asset: current.and_then(|value| relative_asset(value).ok()),
        background_overridden: settings.get("background_image").is_some(), background_opacity: opacity, candidates })
}

#[tauri::command]
pub fn get_chat_background_editor(app: AppHandle, state: State<'_, AppState>, pet_id: String, include_candidates: Option<bool>) -> CommandResult<ChatBackgroundEditor> {
    let _guard = state.lock_io("聊天背景读取锁不可用")?;
    Ok(editor(&RuntimeStore::locate(&app)?, &pet_id, include_candidates.unwrap_or(true))?)
}

#[tauri::command]
pub async fn choose_chat_background(app: AppHandle, state: State<'_, AppState>, pet_id: String) -> CommandResult<Option<ChatBackgroundCandidate>> {
    let store = RuntimeStore::locate(&app)?;
    let directory = {
        let _guard = state.lock_io("聊天背景读取锁不可用")?;
        validate_pet_id(&pet_id)?;
        store.pet_entry(&pet_id)?;
        content::dialog_directory(&store, "default_image_dir")?
    };
    let io_lock = state.io_lock_handle();
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<Option<ChatBackgroundCandidate>, String> {
        let Some(source) = rfd::FileDialog::new().set_title("选择聊天背景").set_directory(directory)
            .add_filter("背景图片", &["png", "jpg", "jpeg", "webp"]).pick_file() else { return Ok(None); };
        let (bytes, _, extension, preview_data_url) = image_bytes(&source)?;
        let _guard = io_lock.lock().map_err(|_| "聊天背景导入锁不可用")?;
        store.pet_entry(&pet_id)?;
        let relative = format!("pet-state/{pet_id}/chat-background/{}.{}", Uuid::new_v4().simple(), extension);
        let folder = store.root().join(format!("pet-state/{pet_id}/chat-background"));
        fs::create_dir_all(&folder).map_err(|_| "无法准备背景目录")?;
        let root = store.root().canonicalize().map_err(|_| "运行目录不可用")?;
        if !folder.canonicalize().map_err(|_| "背景目录不可用")?.starts_with(&root) { return Err("背景目录越过运行目录边界".into()); }
        fs::write(store.root().join(&relative), &bytes).map_err(|_| "背景副本未能保存，请重试")?;
        Ok(Some(ChatBackgroundCandidate { pet_id, asset: relative, label: "本机图片".into(), kind: "local".into(),
            preview_data_url }))
    }).await.map_err(|_| "选择聊天背景操作没有完成")?;
    Ok(result?)
}

#[tauri::command]
pub fn save_chat_background_editor(app: AppHandle, state: State<'_, AppState>, pet_id: String,
    background_asset: Option<String>, background_opacity: f64) -> CommandResult<ChatBackgroundEditor> {
    if !background_opacity.is_finite() || !(0.0..=0.9).contains(&background_opacity) { return Err("背景不透明度必须在 0% 到 90% 之间".into()); }
    let _guard = state.lock_io("聊天背景保存锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let pet = store.pet_entry(&pet_id)?;
    let mut settings = chat_settings(&store, &pet_id)?;
    let previous = settings.get("background_image").and_then(Value::as_str).unwrap_or_default();
    let selected = match background_asset.filter(|value| !value.is_empty()) {
        None => String::new(),
        Some(value) => {
            let (normalized, file) = asset_file(&store, &value)?;
            let registered = std::iter::once(pet.identity_image.as_str()).chain(pet.reference_images.iter().map(String::as_str))
                .chain(std::iter::once(previous)).any(|value| relative_asset(value).ok().as_deref() == Some(normalized.as_str()));
            let own_background = normalized.starts_with(&format!("pet-state/{pet_id}/chat-background/"))
                || normalized.starts_with(&format!("pet-state/{pet_id}/chat-backgrounds/"));
            if !registered && !own_background { return Err("这张图片不属于当前编辑的宠物背景候选".into()); }
            image_bytes(&file)?;
            normalized
        }
    };
    settings["background_image"] = json!(selected);
    settings["background_opacity"] = json!(background_opacity);
    store.write_value(&format!("pet-state/{pet_id}/chat-ui-settings.json"), &settings)?;
    app.emit("chat-changed", ()).map_err(|_| "背景已保存，但界面刷新未完成，请重新打开聊天")?;
    Ok(editor(&store, &pet_id, true)?)
}

#[cfg(test)]
mod chat_background_tests {
    use super::*;

    #[test]
    fn chat_background_distinguishes_inherited_and_explicit_empty_after_reload_without_writes() {
        let store = RuntimeStore::temp_test("chat-background");
        let root = store.root().to_path_buf();
        store.write_value("pet-family.json", &json!({"current_pet_id":"pet-a","pets":[
            {"id":"pet-a","display_name":"合成甲","status":"draft"},
            {"id":"pet-b","display_name":"合成乙","status":"draft"}
        ]})).unwrap();
        let relative = "pet-state/pet-a/chat-ui-settings.json";
        assert!(!editor(&store, "pet-a", false).unwrap().background_overridden);
        assert!(!root.join(relative).exists(), "读取默认背景不得新建设置文件");
        store.write_value(relative, &json!({"version":1,"background_opacity":0.17,"unrelated":"保留"})).unwrap();
        assert!(!editor(&store, "pet-a", false).unwrap().background_overridden);
        store.write_value(relative, &json!({"version":1,"background_image":"","background_opacity":0.17,"unrelated":"保留"})).unwrap();
        let before = fs::read(root.join(relative)).unwrap();
        let reloaded = RuntimeStore::for_test(root.clone());
        let result = editor(&reloaded, "pet-a", false).unwrap();
        assert!(result.background_overridden);
        assert!(result.background_asset.is_none());
        assert_eq!(result.background_opacity, 0.17);
        assert!(!editor(&reloaded, "pet-b", false).unwrap().background_overridden);
        assert_eq!(fs::read(root.join(relative)).unwrap(), before, "背景读取不能修改已有设置");
    }
}

#[tauri::command]
pub async fn choose_appearance_directory(app: AppHandle, state: State<'_, AppState>, kind: String) -> CommandResult<Option<String>> {
    let key = match kind.as_str() { "image" => "default_image_dir", "upload" => "default_upload_dir", "export" => "default_export_dir", _ => return Err("目录类型不正确".into()) };
    let store = RuntimeStore::locate(&app)?;
    let directory = { let _guard = state.lock_io("目录设置读取锁不可用")?; content::dialog_directory(&store, key)? };
    let result = tauri::async_runtime::spawn_blocking(move || rfd::FileDialog::new().set_title("选择默认文件目录").set_directory(directory).pick_folder())
        .await.map_err(|_| "目录选择操作没有完成")?;
    Ok(result.map(|path| path.to_string_lossy().into_owned()))
}

#[derive(Debug, Serialize)]
pub struct PanelBackgroundCandidate {
    pub asset: String,
    pub preview_data_url: String,
}

#[tauri::command]
pub async fn choose_panel_background(app: AppHandle, state: State<'_, AppState>) -> CommandResult<Option<PanelBackgroundCandidate>> {
    let store = RuntimeStore::locate(&app)?;
    let directory = { let _guard = state.lock_io("背景目录读取锁不可用")?; content::dialog_directory(&store, "default_image_dir")? };
    let selected = tauri::async_runtime::spawn_blocking(move || rfd::FileDialog::new()
        .set_title("选择工作台背景图片").set_directory(directory)
        .add_filter("图片", &["png", "jpg", "jpeg", "webp"]).pick_file())
        .await.map_err(|_| "图片选择操作没有完成")?;
    let Some(selected) = selected else { return Ok(None); };
    let (bytes, _, extension, preview_data_url) = image_bytes(&selected)?;
    if bytes.len() > 15 * 1024 * 1024 { return Err("工作台背景图片不能超过 15 MB".into()); }
    let _guard = state.lock_io("背景图片保存锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let directory = store.root().join("panel-background");
    fs::create_dir_all(&directory).map_err(|_| "无法准备背景图片目录")?;
    let root = store.root().canonicalize().map_err(|_| "运行目录不可用")?;
    if !directory.canonicalize().map_err(|_| "背景目录不可用")?.starts_with(&root) { return Err("背景目录不在运行目录内".into()); }
    let name = format!("{}.{}", Uuid::new_v4(), extension);
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(directory.join(&name)).map_err(|_| "无法保存背景图片副本")?;
    file.write_all(&bytes).and_then(|_| file.sync_all()).map_err(|_| "背景图片副本写入未完成")?;
    Ok(Some(PanelBackgroundCandidate { asset: format!("panel-background/{name}"), preview_data_url }))
}

fn validate_speech(draft: &SpeechAppearanceDraft) -> Result<(), String> {
    if !["soft", "rounded", "cloud", "thought", "note", "caption", "comic", "minimal", "pixel"].contains(&draft.style.as_str()) {
        return Err("气泡样式不正确".into());
    }
    if [&draft.fill, &draft.outline, &draft.color].iter().any(|color| color.len() != 7 || !color.starts_with('#') || !color[1..].bytes().all(|value| value.is_ascii_hexdigit())) {
        return Err("请输入完整的六位颜色代码".into());
    }
    if !draft.duration.is_finite() || !(1.5..=20.0).contains(&draft.duration) { return Err("气泡显示时长不正确".into()); }
    Ok(())
}

#[tauri::command]
pub fn preview_speech_appearance(app: AppHandle, state: State<'_, AppState>, pet_id: String, draft: SpeechAppearanceDraft) -> CommandResult<String> {
    validate_speech(&draft)?;
    let _guard = state.lock_io("气泡预览读取锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    if store.current_pet_id()? != pet_id { return Err("当前宠物已经切换，请重新预览".into()); }
    if !crate::windows::window_state(&app).pet_visible { return Err("请先显示桌宠，再预览气泡".into()); }
    let token = Uuid::new_v4().to_string();
    app.emit_to("speech", "speech-content", json!({"text":"我在这里，慢慢来就好。", "duration":draft.duration,
        "style":draft.style,"fill":draft.fill,"outline":draft.outline,"color":draft.color,"preview_token":token,"pet_id":pet_id}))
        .map_err(|_| "气泡预览暂时无法显示")?;
    Ok(token)
}

#[tauri::command]
pub fn cancel_speech_appearance_preview(app: AppHandle, token: String) -> CommandResult<()> {
    app.emit_to("speech", "speech-preview-cancelled", token).map_err(|_| "气泡预览未能关闭，请重试")?;
    Ok(())
}

pub fn apply_panel_pinned(app: &AppHandle, settings: &SettingsSummary) -> Result<(), String> {
    let panel = app.get_webview_window("main").ok_or("主面板窗口不可用")?;
    panel.set_always_on_top(settings.panel_pinned).map_err(|_| "主面板置顶状态未能更新".to_string())
}
