//! 本地与魔搭生图。候选始终独立保存，用户确认后才进入宠物素材导入链路。
use crate::commands::AppState;
use crate::content;
use crate::materials_tools;
use crate::models::{AssetImportRequest, CommandError, ImportedAsset};
use crate::runtime::{atlas_action, RuntimeStore, CELL_HEIGHT, CELL_WIDTH};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use image::{DynamicImage, ImageFormat, ImageReader, RgbaImage};
use reqwest::{Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};
use url::Url;
use uuid::Uuid;

const CLOUD_BASE: &str = "https://api-inference.modelscope.cn/";
const GEMINI_BASE: &str = "https://generativelanguage.googleapis.com/v1beta/";
const DEFAULT_OPENAI_IMAGE_BASE: &str = "https://api.openai.com/v1";

pub(crate) fn is_external_provider(provider: &str) -> bool {
    matches!(provider, "modelscope" | "openai_compatible" | "gemini")
}

pub(crate) fn provider_destination_label(provider: &str, cloud_base_url: &str) -> String {
    match provider {
        "modelscope" => "魔搭在线图像服务".to_string(),
        "openai_compatible" => {
            let trimmed = cloud_base_url.trim();
            if trimmed.is_empty() {
                "OpenAI 兼容图像服务".to_string()
            } else {
                format!("OpenAI 兼容图像服务（{trimmed}）")
            }
        }
        "gemini" => "Gemini 图像生成服务".to_string(),
        _ => "本机 ComfyUI".to_string(),
    }
}

/// 合理网格画幅 `(cols, rows, width, height)`：告别 6:1 极端宽条与 1:4 极端瘦格。
pub(crate) fn recommended_action_layout(frames: u32) -> (u32, u32, u32, u32) {
    match frames {
        0 | 1 => (1, 1, 512, 512),
        2 => (2, 1, 1024, 512),
        3 | 4 => (2, 2, 1024, 1024),
        5 | 6 => (3, 2, 1152, 768),
        _ => (4, 2, 1024, 512),
    }
}
const IMAGE_LIMIT: usize = 15 * 1024 * 1024;
const JSON_LIMIT: usize = 2 * 1024 * 1024;
const MAX_PIXELS: u64 = 20_000_000;
const REQUEST_LIFETIME: Duration = Duration::from_secs(600);
const CLOUD_LEDGER: &str = "modelscope-pending.json";
static REQUESTS: OnceLock<Mutex<HashMap<String, PreparedRequest>>> = OnceLock::new();
static PREVIEWS: OnceLock<Mutex<HashMap<String, PreparedCandidate>>> = OnceLock::new();
static GENERATING: AtomicBool = AtomicBool::new(false);
type CommandResult<T> = Result<T, CommandError>;

#[derive(Clone, Deserialize)]
pub struct GenerationInput {
    pub pet_id: String,
    pub target: GenerationTarget,
    pub provider: String,
    pub model: String,
    pub prompt: String,
    pub negative_prompt: Option<String>,
    pub reference_id: Option<String>,
    pub width: u32,
    pub height: u32,
    pub steps: Option<u32>,
    pub seed: Option<u32>,
    pub denoise: Option<f64>,
    pub local_url: Option<String>,
    #[serde(default)]
    pub cfg: Option<f64>,
    #[serde(default)]
    pub cloud_base_url: Option<String>,
    #[serde(default)]
    pub custom_workflow_json: Option<String>,
    #[serde(default)]
    pub grid_cols: Option<u32>,
    #[serde(default)]
    pub grid_rows: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct GenerationTarget {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_label: Option<String>,
    pub frame_count: u32,
}

#[derive(Serialize)]
pub struct GenerationStatus {
    pub has_key: bool,
    pub local_connected: bool,
    pub checkpoints: Vec<String>,
    pub message: String,
}

// 仅保存服务选择与模型名称；访问令牌继续留在系统凭据库。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GenerationPreferences {
    pub provider: String,
    pub local_url: String,
    pub local_model: String,
    pub cloud_model: String,
    pub cloud_reference_model: String,
    pub cloud_base_url: String,
    pub custom_workflow_json: String,
    pub default_steps: Option<u32>,
    pub default_cfg: Option<f64>,
    pub default_denoise: Option<f64>,
}

impl Default for GenerationPreferences {
    fn default() -> Self {
        Self {
            provider: "local".into(),
            local_url: "http://127.0.0.1:8188".into(),
            local_model: String::new(),
            cloud_model: String::new(),
            cloud_reference_model: String::new(),
            cloud_base_url: String::new(),
            custom_workflow_json: String::new(),
            default_steps: Some(24),
            default_cfg: Some(7.0),
            default_denoise: Some(0.55),
        }
    }
}

#[derive(Serialize)]
pub struct GenerationSettings {
    pub preferences: GenerationPreferences,
    pub has_key: bool,
}

#[tauri::command]
pub fn get_generation_defaults() -> GenerationPreferences { GenerationPreferences::default() }

#[derive(Serialize)]
pub struct KeyStatus {
    pub has_key: bool,
}

#[derive(Serialize)]
pub struct GenerationPreparation {
    pub request_id: String,
    pub external: bool,
    pub reference_included: bool,
    pub destination: String,
    pub expires_in_seconds: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
enum CloudSubmission {
    Uncertain,
    Pending { task_id: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudCapability {
    TextPlan,
    TextToImage,
    ReferenceEdit,
}

#[derive(Serialize)]
pub struct CloudCapabilityResult {
    message: String,
}

#[derive(Serialize)]
pub struct GenerationConfirmation {
    pub confirmation_token: String,
}

#[derive(Serialize, Deserialize)]
pub struct MaterialCandidate {
    pub id: String,
    pub pet_id: String,
    pub preview_url: String,
    pub width: u32,
    pub height: u32,
    pub has_transparency: bool,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<GenerationTarget>,
}

#[derive(Serialize, Deserialize)]
struct CandidateRecord {
    pet_id: String,
    provider: String,
    kind: String,
    #[serde(default)]
    target: Option<GenerationTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grid_cols: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grid_rows: Option<u32>,
}

#[derive(Serialize)]
pub struct GenerationImportPreview {
    pub preview_id: String,
    pub candidate_id: String,
    pub pet_id: String,
    pub target: GenerationTarget,
    pub preview_url: String,
    pub width: u32,
    pub height: u32,
    pub warnings: Vec<String>,
    pub can_import: bool,
    pub durations: Vec<u64>,
}

struct PreparedCandidate {
    ticket_id: String,
    candidate_id: String,
    pet_id: String,
    root: PathBuf,
    target: GenerationTarget,
    source_hash: [u8; 32],
    warnings: Vec<String>,
    can_import: bool,
    expires: Instant,
}

struct PreparedRequest {
    input: GenerationInput,
    root: PathBuf,
    expires: Instant,
    confirmation_token: Option<String>,
    configuration_revision: u64,
    credential_hash: Option<[u8; 32]>,
}

struct GenerationGuard;
impl Drop for GenerationGuard {
    fn drop(&mut self) {
        GENERATING.store(false, Ordering::SeqCst);
    }
}

fn requests() -> &'static Mutex<HashMap<String, PreparedRequest>> {
    REQUESTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn previews() -> &'static Mutex<HashMap<String, PreparedCandidate>> {
    PREVIEWS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn credential(store: &RuntimeStore) -> Result<keyring::Entry, String> {
    // 隔离验收目录使用自己的凭据项，不读取正式运行目录保存的 Token。
    let root = store.root().canonicalize().map_err(|_| "运行目录不可用".to_string())?;
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in root.to_string_lossy().as_bytes() {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
    }
    keyring::Entry::new("com.danhuang.desktoppet.generation", &format!("modelscope-{hash:016x}"))
        .map_err(|_| "系统凭据库暂时不可用".to_string())
}

fn read_key(store: &RuntimeStore) -> Result<Option<String>, String> {
    match credential(store)?.get_password() {
        Ok(key) => Ok((!key.trim().is_empty()).then_some(key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err("无法读取生图服务凭据，请检查系统凭据库".to_string()),
    }
}

fn local_base(value: Option<&str>) -> Result<Url, String> {
    let mut url = Url::parse(value.unwrap_or("http://127.0.0.1:8188"))
        .map_err(|_| "本地服务地址格式不正确".to_string())?;
    let local = matches!(url.host(), Some(url::Host::Ipv4(ip)) if ip.is_loopback())
        || matches!(url.host(), Some(url::Host::Ipv6(ip)) if ip.is_loopback());
    if !local || url.scheme() != "http" || !url.username().is_empty() || url.password().is_some()
        || url.query().is_some() || url.fragment().is_some() || !matches!(url.path(), "" | "/") {
        return Err("本地生图仅允许本机回环 IP 地址，请使用默认地址或 IPv6 回环地址".to_string());
    }
    url.set_path("/");
    Ok(url)
}

fn client(local: bool) -> Result<Client, String> {
    let mut builder = Client::builder().redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(45));
    if local { builder = builder.no_proxy(); }
    builder.build().map_err(|_| "无法初始化生图连接".to_string())
}

fn status_error(status: StatusCode) -> String {
    match status.as_u16() {
        401 | 403 => "生图服务拒绝访问，请检查 Token、账号实名认证及模型权限".to_string(),
        402 | 429 => "生图额度不足或请求过于频繁；已停止，不会切换付费服务".to_string(),
        404 => "模型或生图服务接口当前不可用，请核对模型与服务".to_string(),
        _ => format!("生图服务请求失败（HTTP {}），未更改当前宠物", status.as_u16()),
    }
}

async fn response_bytes(mut response: Response, limit: usize) -> Result<Vec<u8>, String> {
    if !response.status().is_success() { return Err(status_error(response.status())); }
    if response.content_length().is_some_and(|length| length > limit as u64) {
        return Err("生图服务返回内容超过安全上限".to_string());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "读取生图服务响应失败".to_string())? {
        if bytes.len().saturating_add(chunk.len()) > limit {
            return Err("生图服务返回内容超过安全上限".to_string());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn response_json(response: Response) -> Result<Value, String> {
    serde_json::from_slice(&response_bytes(response, JSON_LIMIT).await?)
        .map_err(|_| "生图服务返回了无法识别的数据".to_string())
}

async fn checkpoint_names(http: &Client, base: &Url) -> Result<Vec<String>, String> {
    let response = http.get(base.join("object_info/CheckpointLoaderSimple").map_err(|_| "本地地址无效".to_string())?)
        .send().await.map_err(|_| "无法连接本机 ComfyUI，请先启动本地服务".to_string())?;
    let value = response_json(response).await?;
    let names = value.pointer("/CheckpointLoaderSimple/input/required/ckpt_name/0")
        .and_then(Value::as_array).ok_or_else(|| "本地服务没有提供标准 checkpoint 模型列表".to_string())?;
    Ok(names.iter().filter_map(Value::as_str).filter(|name| name.len() <= 512)
        .take(200).map(str::to_string).collect())
}

fn validate_cloud_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let url = Url::parse(trimmed).map_err(|_| "云端图像服务地址格式不正确".to_string())?;
    let loopback = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
        None => false,
    };
    if (url.scheme() != "https" && !(url.scheme() == "http" && loopback))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("云端图像服务地址须使用 HTTPS（或本机回环地址），且不能包含查询参数或凭据".into());
    }
    Ok(trimmed.to_string())
}

fn validate_preferences(mut input: GenerationPreferences) -> Result<GenerationPreferences, String> {
    if !matches!(
        input.provider.as_str(),
        "local" | "modelscope" | "openai_compatible" | "gemini"
    ) {
        return Err("请选择受支持的图像服务（本机 ComfyUI / 魔搭 / OpenAI 兼容 / Gemini）".into());
    }
    input.local_url = local_base(Some(input.local_url.trim()))
        .map_err(|_| "本机 ComfyUI 地址无效，请切换到本机方式检查地址后再保存".to_string())?
        .to_string().trim_end_matches('/').to_string();
    input.cloud_base_url = validate_cloud_base_url(&input.cloud_base_url)?;
    input.custom_workflow_json = input.custom_workflow_json.trim().to_string();
    if !input.custom_workflow_json.is_empty() {
        if input.custom_workflow_json.len() > 256 * 1024 {
            return Err("自定义 ComfyUI Workflow JSON 过大（上限 256 KB）".into());
        }
        let parsed: Value = serde_json::from_str(&input.custom_workflow_json)
            .map_err(|_| "自定义 ComfyUI Workflow 不是合法的 JSON 格式".to_string())?;
        if !parsed.is_object() {
            return Err("自定义 ComfyUI Workflow 顶层必须是对象（API 格式导出 JSON）".into());
        }
    }
    if let Some(steps) = input.default_steps {
        if !(1..=80).contains(&steps) {
            return Err("默认采样步数需在 1 到 80 之间".into());
        }
    }
    if let Some(cfg) = input.default_cfg {
        if !cfg.is_finite() || !(1.0..=20.0).contains(&cfg) {
            return Err("默认 CFG 引导系数需在 1.0 到 20.0 之间".into());
        }
    }
    if let Some(denoise) = input.default_denoise {
        if !denoise.is_finite() || !(0.1..=1.0).contains(&denoise) {
            return Err("默认重绘幅度 denoise 需在 0.1 到 1.0 之间".into());
        }
    }
    for model in [&mut input.local_model, &mut input.cloud_model, &mut input.cloud_reference_model] {
        *model = model.trim().to_string();
        if model.len() > 256 || model.chars().any(char::is_control) { return Err("模型名称过长或含有不可用字符".into()); }
    }
    Ok(input)
}

pub(crate) fn read_generation_preferences(store: &RuntimeStore) -> Result<GenerationPreferences, String> {
    let path = store.root().join("image-generation-settings.json");
    if !path.exists() { return Ok(GenerationPreferences::default()); }
    let input = serde_json::from_value(store.read_value("image-generation-settings.json")?)
        .map_err(|_| "图像服务配置格式不正确，请检查后重新保存".to_string())?;
    validate_preferences(input)
}

pub(crate) fn generation_preferences_fingerprint(store: &RuntimeStore) -> Result<Value, String> {
    serde_json::to_value(read_generation_preferences(store)?).map_err(|_| "图像服务配置无法读取".into())
}

#[tauri::command]
pub fn get_generation_preferences(app: AppHandle, state: State<'_, AppState>) -> CommandResult<GenerationSettings> {
    let _guard = state.lock_io("图像服务配置读取暂时不可用")?;
    let store = RuntimeStore::locate(&app)?;
    Ok(GenerationSettings { preferences: read_generation_preferences(&store)?, has_key: read_key(&store)?.is_some() })
}

#[tauri::command]
pub fn save_generation_preferences(app: AppHandle, state: State<'_, AppState>, input: GenerationPreferences) -> CommandResult<GenerationSettings> {
    let preferences = validate_preferences(input)?;
    let _guard = state.lock_io("图像服务配置保存暂时不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let has_key = read_key(&store)?.is_some();
    store.write_value("image-generation-settings.json", &serde_json::to_value(&preferences).map_err(|_| "图像服务配置无法保存")?)?;
    state.invalidate_ai_configuration();
    state.invalidate_material_configuration();
    let _ = app.emit("generation-config-changed", ());
    Ok(GenerationSettings { preferences, has_key })
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct GenerationFields {
    pub provider: Option<String>,
    pub local_url: Option<String>,
    pub local_model: Option<String>,
    pub cloud_model: Option<String>,
    pub cloud_reference_model: Option<String>,
    pub cloud_base_url: Option<String>,
    pub custom_workflow_json: Option<String>,
    pub default_steps: Option<u32>,
    pub default_cfg: Option<f64>,
    pub default_denoise: Option<f64>,
}

fn patch_preferences(current: GenerationPreferences, patch: GenerationFields, expected: GenerationFields) -> Result<GenerationPreferences, String> {
    if patch.provider.as_ref().is_some_and(|_| expected.provider.as_ref() != Some(&current.provider))
        || patch.local_url.as_ref().is_some_and(|_| expected.local_url.as_ref() != Some(&current.local_url))
        || patch.local_model.as_ref().is_some_and(|_| expected.local_model.as_ref() != Some(&current.local_model))
        || patch.cloud_model.as_ref().is_some_and(|_| expected.cloud_model.as_ref() != Some(&current.cloud_model))
        || patch.cloud_reference_model.as_ref().is_some_and(|_| expected.cloud_reference_model.as_ref() != Some(&current.cloud_reference_model))
        || patch.cloud_base_url.as_ref().is_some_and(|_| expected.cloud_base_url.as_ref() != Some(&current.cloud_base_url))
        || patch.custom_workflow_json.as_ref().is_some_and(|_| expected.custom_workflow_json.as_ref() != Some(&current.custom_workflow_json)) {
        return Err("图像配置已在其他窗口更改，当前修改仍保留，请确认后重试".into());
    }
    validate_preferences(GenerationPreferences {
        provider: patch.provider.unwrap_or(current.provider),
        local_url: patch.local_url.unwrap_or(current.local_url),
        local_model: patch.local_model.unwrap_or(current.local_model),
        cloud_model: patch.cloud_model.unwrap_or(current.cloud_model),
        cloud_reference_model: patch.cloud_reference_model.unwrap_or(current.cloud_reference_model),
        cloud_base_url: patch.cloud_base_url.unwrap_or(current.cloud_base_url),
        custom_workflow_json: patch.custom_workflow_json.unwrap_or(current.custom_workflow_json),
        default_steps: patch.default_steps.or(current.default_steps),
        default_cfg: patch.default_cfg.or(current.default_cfg),
        default_denoise: patch.default_denoise.or(current.default_denoise),
    })
}

#[tauri::command]
pub fn patch_generation_preferences(app: AppHandle, state: State<'_, AppState>, patch: GenerationFields, expected: GenerationFields) -> CommandResult<GenerationSettings> {
    let _guard = state.lock_io("图像服务配置保存暂时不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let current = read_generation_preferences(&store)?;
    let preferences = patch_preferences(current.clone(), patch, expected)?;
    let has_key = read_key(&store)?.is_some();
    if preferences != current {
        store.write_value("image-generation-settings.json", &serde_json::to_value(&preferences).map_err(|_| "图像服务配置无法保存")?)?;
        state.invalidate_ai_configuration(); state.invalidate_material_configuration();
        let _ = app.emit("generation-config-changed", ());
    }
    Ok(GenerationSettings { preferences, has_key })
}

#[tauri::command]
pub async fn generation_status(app: AppHandle, local_url: Option<String>) -> CommandResult<GenerationStatus> {
    let store = RuntimeStore::locate(&app)?;
    let has_key = read_key(&store)?.is_some();
    let base = local_base(local_url.as_deref())?;
    match checkpoint_names(&client(true)?, &base).await {
        Ok(checkpoints) => Ok(GenerationStatus { has_key, local_connected: true,
            message: if checkpoints.is_empty() { "本地服务已连接，尚未找到标准 checkpoint 模型" } else { "本地服务已连接" }.to_string(), checkpoints }),
        Err(message) => Ok(GenerationStatus { has_key, local_connected: false, checkpoints: vec![], message }),
    }
}

#[tauri::command]
pub fn save_generation_key(app: AppHandle, state: State<'_, AppState>, api_key: String) -> CommandResult<KeyStatus> {
    let key = api_key.trim();
    if key.is_empty() || key.len() > 4096 || key.chars().any(char::is_control) {
        return Err("请输入有效的魔搭访问令牌".to_string().into());
    }
    let _guard = state.lock_io("图像服务凭据保存暂时不可用")?;
    credential(&RuntimeStore::locate(&app)?)?.set_password(key)
        .map_err(|_| "访问令牌未能保存到系统凭据库".to_string())?;
    state.invalidate_ai_configuration();
    state.invalidate_material_configuration();
    let _ = app.emit("generation-config-changed", ());
    Ok(KeyStatus { has_key: true })
}

#[tauri::command]
pub fn save_generation_key_checked(app: AppHandle, state: State<'_, AppState>, api_key: String, expected: GenerationPreferences) -> CommandResult<KeyStatus> {
    let key = api_key.trim();
    if key.is_empty() || key.len() > 4096 || key.chars().any(char::is_control) { return Err("请输入有效的魔搭访问令牌".to_string().into()); }
    let _guard = state.lock_io("图像服务凭据保存暂时不可用")?;
    let store = RuntimeStore::locate(&app)?;
    check_generation_credential_baseline(&read_generation_preferences(&store)?, &expected)?;
    credential(&store)?.set_password(key).map_err(|_| "访问令牌未能保存到系统凭据库".to_string())?;
    state.invalidate_ai_configuration(); state.invalidate_material_configuration();
    let _ = app.emit("generation-config-changed", ());
    Ok(KeyStatus { has_key: true })
}

fn check_generation_credential_baseline(current: &GenerationPreferences, expected: &GenerationPreferences) -> Result<(), String> {
    if current != expected { return Err("图像服务配置已在其他窗口更改，请重新核对后再保存令牌".into()); }
    Ok(())
}

#[tauri::command]
pub fn clear_generation_key(app: AppHandle, state: State<'_, AppState>) -> CommandResult<KeyStatus> {
    let _guard = state.lock_io("图像服务凭据清除暂时不可用")?;
    let store = RuntimeStore::locate(&app)?;
    match credential(&store)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {},
        Err(_) => return Err("访问令牌未能从系统凭据库清除".into()),
    }
    state.invalidate_ai_configuration();
    state.invalidate_material_configuration();
    let _ = app.emit("generation-config-changed", ());
    Ok(KeyStatus { has_key: false })
}

fn decode(bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.is_empty() || bytes.len() > IMAGE_LIMIT { return Err("图片必须在 1 B 到 15 MB 之间".to_string()); }
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()
        .map_err(|_| "无法识别图片格式".to_string())?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::WebP | ImageFormat::Jpeg)) {
        return Err("只支持 PNG、WebP 或 JPEG 图片".to_string());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(100 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| "图片无法解码或尺寸超过上限".to_string())?;
    if u64::from(image.width()) * u64::from(image.height()) > MAX_PIXELS {
        return Err("图片像素数量超过安全上限".to_string());
    }
    Ok(image.to_rgba8())
}

fn png_bytes(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut cursor = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image.clone()).write_to(&mut cursor, ImageFormat::Png)
        .map_err(|_| "无法保存生成图片".to_string())?;
    let bytes = cursor.into_inner();
    if bytes.len() > IMAGE_LIMIT { return Err("生成图片超过 15 MB，尚未导入".to_string()); }
    Ok(bytes)
}

pub(crate) fn local_action_size(frames: u32) -> (u32, u32) {
    ((frames * CELL_WIDTH as u32).max(256), 256)
}

// 动作参考用青底逐格引导；这只是模型输入，真正候选仍由模型生成。
// 主形象仍沿用原来的整张白底参考，不把白毛或浅色配饰当背景删除。
#[cfg(test)]
fn local_reference_png(bytes: &[u8], width: u32, height: u32, action_frames: Option<u32>) -> Result<Vec<u8>, String> {
    let count = action_frames.unwrap_or(1);
    local_reference_png_grid(bytes, width, height, action_frames, count, 1)
}

fn local_reference_png_grid(
    bytes: &[u8],
    width: u32,
    height: u32,
    action_frames: Option<u32>,
    cols: u32,
    rows: u32,
) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 1_572_864 {
        return Err("本机参考图的目标尺寸不正确".into());
    }
    let mut source = decode(bytes)?;
    if source.width() == 0 || source.height() == 0 { return Err("参考图没有可用尺寸".into()); }
    let count = action_frames.unwrap_or(1);
    let cols = cols.max(1);
    let rows = rows.max(1);
    if !(1..=8).contains(&count) || count > cols.saturating_mul(rows) || width < cols || height < rows {
        return Err("动作参考帧数或画布不正确".into());
    }
    if action_frames.is_some() {
        let (mut left, mut top, mut right, mut bottom) = (source.width(), source.height(), 0, 0);
        for (x, y, pixel) in source.enumerate_pixels_mut() {
            if pixel.0[3] < 8 { pixel.0[3] = 0; continue; }
            left = left.min(x); top = top.min(y); right = right.max(x + 1); bottom = bottom.max(y + 1);
        }
        if left >= right || top >= bottom { return Err("角色参考图没有可见主体，未开始生成动作".into()); }
        source = image::imageops::crop_imm(&source, left, top, right - left, bottom - top).to_image();
    }
    // 四周预留约 5%，图片保持原始宽高比，窄边至少保留一个像素。
    let cell_width = width / cols;
    let cell_height = height / rows;
    let max_width = (cell_width * 9 / 10).max(1);
    let max_height = (cell_height * 9 / 10).max(1);
    let (scaled_width, scaled_height) = if u64::from(source.width()) * u64::from(max_height)
        >= u64::from(source.height()) * u64::from(max_width) {
        (max_width, (u64::from(source.height()) * u64::from(max_width) / u64::from(source.width())).max(1) as u32)
    } else {
        ((u64::from(source.width()) * u64::from(max_height) / u64::from(source.height())).max(1) as u32, max_height)
    };
    let filter = if action_frames.is_some() { image::imageops::FilterType::Nearest } else { image::imageops::FilterType::Lanczos3 };
    let scaled = image::imageops::resize(&source, scaled_width, scaled_height, filter);
    let background = if action_frames.is_some() { [0, 255, 255, 255] } else { [255, 255, 255, 255] };
    let mut canvas = RgbaImage::from_pixel(width, height, image::Rgba(background));
    for index in 0..count {
        let col = index % cols;
        let row = index / cols;
        let left = width * col / cols;
        let right = width * (col + 1) / cols;
        let top = height * row / rows;
        let bottom = height * (row + 1) / rows;
        image::imageops::overlay(
            &mut canvas,
            &scaled,
            i64::from(left + (right - left - scaled_width) / 2),
            i64::from(top + (bottom - top - scaled_height) / 2),
        );
    }
    png_bytes(&canvas)
}

fn material_dir(store: &RuntimeStore) -> Result<PathBuf, String> {
    let root = store.root().canonicalize().map_err(|_| "运行目录不可用".to_string())?;
    let mut current = root.clone();
    for part in ["generation", "candidates"] {
        current.push(part);
        if !current.exists() {
            match fs::create_dir(&current) {
                Ok(()) => {},
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {},
                Err(_) => return Err("无法创建候选素材目录".to_string()),
            }
        }
        current = current.canonicalize().map_err(|_| "候选素材目录不可用".to_string())?;
        if !current.starts_with(&root) { return Err("候选素材目录越过运行目录边界".to_string()); }
    }
    Ok(current)
}

fn read_candidate(store: &RuntimeStore, id: &str, pet_id: &str, kind: &str) -> Result<PathBuf, String> {
    read_candidate_record(store, id, pet_id, kind).map(|(path, _)| path)
}

fn read_candidate_record(store: &RuntimeStore, id: &str, pet_id: &str, kind: &str) -> Result<(PathBuf, CandidateRecord), String> {
    if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) { return Err("候选素材标识不正确".to_string()); }
    let folder = material_dir(store)?;
    let metadata_path = folder.join(format!("{id}.json")).canonicalize().map_err(|_| "候选素材记录不存在".to_string())?;
    let path = folder.join(format!("{id}.png")).canonicalize().map_err(|_| "候选图片不存在".to_string())?;
    if !path.starts_with(&folder) || !metadata_path.starts_with(&folder) { return Err("候选素材越过目录边界".to_string()); }
    if fs::metadata(&metadata_path).map_err(|_| "候选素材记录不可用".to_string())?.len() > 4096 { return Err("候选素材记录不正确".to_string()); }
    let record: CandidateRecord = serde_json::from_slice(&fs::read(metadata_path).map_err(|_| "无法读取候选素材记录".to_string())?)
        .map_err(|_| "候选素材记录不正确".to_string())?;
    if record.pet_id != pet_id || record.kind != kind { return Err("候选素材不属于本次宠物或用途".to_string()); }
    Ok((path, record))
}

fn read_image(path: &Path) -> Result<Vec<u8>, String> {
    let size = fs::metadata(path).map_err(|_| "图片不存在".to_string())?.len();
    if size == 0 || size > IMAGE_LIMIT as u64 { return Err("图片大小超出允许范围".to_string()); }
    let mut bytes = Vec::new();
    fs::File::open(path).map_err(|_| "图片无法读取".to_string())?
        .take(IMAGE_LIMIT as u64 + 1).read_to_end(&mut bytes).map_err(|_| "图片无法读取".to_string())?;
    if bytes.is_empty() || bytes.len() > IMAGE_LIMIT { return Err("图片大小超出允许范围".to_string()); }
    Ok(bytes)
}

fn create_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    OpenOptions::new().write(true).create_new(true).open(path)
        .and_then(|mut file| file.write_all(bytes)).map_err(|_| "无法保存候选素材，原有文件已保留".to_string())
}

fn save_candidate(store: &RuntimeStore, pet_id: &str, provider: &str, kind: &str, image: &RgbaImage, target: Option<GenerationTarget>) -> Result<MaterialCandidate, String> {
    save_candidate_with_grid(store, pet_id, provider, kind, image, target, None, None)
}

#[allow(clippy::too_many_arguments)]
fn save_candidate_with_grid(
    store: &RuntimeStore,
    pet_id: &str,
    provider: &str,
    kind: &str,
    image: &RgbaImage,
    target: Option<GenerationTarget>,
    grid_cols: Option<u32>,
    grid_rows: Option<u32>,
) -> Result<MaterialCandidate, String> {
    let id = Uuid::new_v4().simple().to_string();
    let bytes = png_bytes(image)?;
    let folder = material_dir(store)?;
    create_file(&folder.join(format!("{id}.png")), &bytes)?;
    let record = CandidateRecord {
        pet_id: pet_id.to_string(),
        provider: provider.to_string(),
        kind: kind.to_string(),
        target: target.clone(),
        grid_cols,
        grid_rows,
    };
    create_file(&folder.join(format!("{id}.json")), &serde_json::to_vec(&record).map_err(|_| "无法记录候选素材".to_string())?)?;
    Ok(MaterialCandidate { id, pet_id: pet_id.to_string(), preview_url: format!("data:image/png;base64,{}", BASE64.encode(bytes)),
        width: image.width(), height: image.height(), has_transparency: image.pixels().any(|pixel| pixel.0[3] < 255), provider: provider.to_string(), target })
}

// 制作任务只从本宠登记资源或真实生成候选暂存参考，不接受任意前端路径。
pub(crate) fn maker_stage_reference(store: &RuntimeStore, pet_id: &str, relative: &str, atlas_cell: bool) -> Result<MaterialCandidate, String> {
    store.pet_entry(pet_id)?;
    let owned = store.existing_asset_relative(relative).ok_or_else(|| "主形象或参考图已不可用，请先检查素材".to_string())?;
    let mut image = decode(&read_image(&store.root().join(owned))?)?;
    if atlas_cell {
        if image.width() < CELL_WIDTH as u32 || image.height() < CELL_HEIGHT as u32 { return Err("原图集没有完整待机帧，不能作为主参考图".into()); }
        image = image::imageops::crop_imm(&image, 0, 0, CELL_WIDTH as u32, CELL_HEIGHT as u32).to_image();
    }
    save_candidate(store, pet_id, "local-file", "reference", &image, None)
}

pub(crate) fn maker_reference_from_generated(store: &RuntimeStore, pet_id: &str, candidate_id: &str) -> Result<MaterialCandidate, String> {
    let source = read_candidate(store, candidate_id, pet_id, "generated")?;
    let image = decode(&read_image(&source)?)?;
    save_candidate(store, pet_id, "generated-reference", "reference", &image, None)
}

pub(crate) fn maker_read_candidate(store: &RuntimeStore, pet_id: &str, candidate_id: &str) -> Result<MaterialCandidate, String> {
    let (path, record) = read_candidate_record(store, candidate_id, pet_id, "generated")?;
    let bytes = read_image(&path)?;
    let image = decode(&bytes)?;
    Ok(MaterialCandidate { id:candidate_id.into(), pet_id:pet_id.into(), provider:record.provider,
        preview_url:format!("data:image/png;base64,{}",BASE64.encode(bytes)), width:image.width(),height:image.height(),
        has_transparency:image.pixels().any(|p|p.0[3]<255), target:record.target })
}

pub(crate) fn maker_reference_preview(store: &RuntimeStore, pet_id: &str, reference_id: &str) -> Result<String, String> {
    let path = read_candidate(store, reference_id, pet_id, "reference")?;
    let image = decode(&read_image(&path)?)?;
    Ok(format!("data:image/png;base64,{}", BASE64.encode(png_bytes(&image)?)))
}

// 与 content 的动作登记规则一致：已有有效逐帧时长优先，其余使用标准动作或 180ms。
pub(crate) fn expected_target_durations(store: &RuntimeStore, pet_id: &str, target: &GenerationTarget) -> Result<Vec<u64>, String> {
    if target.kind != "action" { return Ok(Vec::new()); }
    validate_target(target)?;
    let pet = store.pet_entry(pet_id)?;
    let id = target.action_id.as_deref().ok_or("动作标识缺失")?;
    let count = target.frame_count as usize;
    if !(pet.status == "draft" && content::basic_action_path(pet_id, id).is_some()) {
        if let Some(existing) = pet.extension_assets.iter().find(|asset| asset.id == id)
            .filter(|asset| asset.durations.len() == count && asset.durations.iter().all(|duration| *duration > 0)) {
            return Ok(existing.durations.iter().map(|duration| (*duration).clamp(40, 1200)).collect());
        }
    }
    let standard = atlas_action(id).map(|(_, durations)| durations).unwrap_or_default();
    Ok((0..count).map(|index| standard.get(index).copied().unwrap_or(180)).collect())
}

pub(crate) fn maker_candidate_hash(store: &RuntimeStore, pet_id: &str, candidate_id: &str) -> Result<String, String> {
    let path = read_candidate(store,candidate_id,pet_id,"generated")?;
    Ok(format!("{:x}",Sha256::digest(read_image(&path)?)))
}

pub(crate) fn maker_reference_hash(store: &RuntimeStore, pet_id: &str, candidate_id: &str) -> Result<String, String> {
    let path = read_candidate(store, candidate_id, pet_id, "reference")?;
    Ok(format!("{:x}", Sha256::digest(read_image(&path)?)))
}

// 仅供制作账本对账读取真实像素；沿用候选及运行资产的路径、文件和解码上限。
pub(crate) fn maker_candidate_pixels(store: &RuntimeStore, pet_id: &str, candidate_id: &str) -> Result<RgbaImage, String> {
    let path = read_candidate(store, candidate_id, pet_id, "generated")?;
    decode(&read_image(&path)?)
}
pub(crate) fn maker_asset_pixels(store: &RuntimeStore, relative: &str) -> Result<RgbaImage, String> {
    let path = if let Some(path) = store.existing_asset_relative(relative) { path } else {
        // 草稿的独立基础行尚未登记为公开素材；仅对账本宠五条固定路径，不扩大公共读取白名单。
        let parts = relative.split('/').collect::<Vec<_>>();
        if parts.len() != 4 || parts[0] != "family" || parts[2] != "basic-actions" {
            return Err("待对账素材已不可用".into());
        }
        store.pet_entry(parts[1])?;
        let action = parts[3].strip_suffix(".png").ok_or_else(|| "待对账素材路径不正确".to_string())?;
        if content::basic_action_path(parts[1], action).as_deref() != Some(relative) {
            return Err("待对账素材不属于固定基础动作".into());
        }
        relative.to_string()
    };
    let root = store.root().canonicalize().map_err(|_| "运行目录不可用".to_string())?;
    let source = root.join(path).canonicalize().map_err(|_| "待对账素材已不可用".to_string())?;
    if !source.starts_with(&root) || !source.is_file() { return Err("待对账素材越过运行边界".into()); }
    decode(&read_image(&source)?)
}

// 保存既有规范化器返回的图像；这里不绘制、拼帧或替代AI图像。
pub(crate) fn maker_save_processed(store: &RuntimeStore, pet_id: &str, candidate_id: &str, preview_url: &str) -> Result<MaterialCandidate, String> {
    let (_, record) = read_candidate_record(store,candidate_id,pet_id,"generated")?;
    let encoded = preview_url.strip_prefix("data:image/png;base64,").ok_or_else(|| "整理预览格式不正确".to_string())?;
    if encoded.len()>IMAGE_LIMIT*2 { return Err("整理预览超过上限".into()); }
    let image = decode(&BASE64.decode(encoded).map_err(|_|"无法读取整理预览".to_string())?)?;
    save_candidate(store,pet_id,&record.provider,"generated",&image,record.target)
}

#[tauri::command]
pub async fn choose_generation_reference(app: AppHandle, state: State<'_, AppState>, pet_id: String) -> CommandResult<Option<MaterialCandidate>> {
    let store = RuntimeStore::locate(&app)?;
    store.pet_entry(&pet_id)?;
    let directory = content::dialog_directory(&store, "default_image_dir")?;
    let io_lock = state.io_lock_handle();
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<Option<MaterialCandidate>, String> {
        let selected = rfd::FileDialog::new().set_directory(directory).add_filter("宠物参考图", &["png", "webp", "jpg", "jpeg"]).pick_file();
        let Some(path) = selected else { return Ok(None); };
        let image = decode(&read_image(&path)?)?;
        let _guard = io_lock.lock().map_err(|_| "目录偏好保存锁不可用".to_string())?;
        store.pet_entry(&pet_id)?;
        content::remember_file_directory(&store, "default_image_dir", &path)?;
        save_candidate(&store, &pet_id, "local-file", "reference", &image, None).map(Some)
    }).await.map_err(|_| "选择参考图操作没有完成".to_string())?;
    Ok(result?)
}

pub(crate) fn validate_target(target: &GenerationTarget) -> Result<(), String> {
    if target.kind == "identity" {
        if target.frame_count != 1 || target.action_id.is_some() || target.action_label.is_some() {
            return Err("主形象目标应为单张图片，不能包含动作标识或名称".to_string());
        }
        return Ok(());
    }
    if target.kind != "action" { return Err("请选择主形象或动作条作为生成目标".to_string()); }
    let id = target.action_id.as_deref().unwrap_or_default();
    if id.is_empty() || id.len() > 80 || !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':')) {
        return Err("动作标识只能使用不超过 80 个英文、数字、短横线、下划线或冒号；显示名称可以使用中文".to_string());
    }
    let label = target.action_label.as_deref().unwrap_or_default();
    if label.trim().is_empty() || label != label.trim() || label.chars().count() > 40 || label.chars().any(char::is_control) {
        return Err("请填写 1 到 40 字的动作名称，去掉首尾空白与换行".to_string());
    }
    if !(1..=8).contains(&target.frame_count) { return Err("动作帧数必须在 1 到 8 之间".to_string()); }
    if let Some((_, durations)) = atlas_action(id) {
        if target.frame_count as usize != durations.len() {
            return Err(format!("这个标准动作需要 {} 帧，请先调整生成目标", durations.len()));
        }
    }
    Ok(())
}

fn validate_input(store: &RuntimeStore, input: &GenerationInput) -> Result<(), String> {
    store.pet_entry(&input.pet_id)?;
    validate_target(&input.target)?;
    if !matches!(
        input.provider.as_str(),
        "local" | "modelscope" | "openai_compatible" | "gemini"
    ) {
        return Err("请选择受支持的生图服务".to_string());
    }
    if input.prompt.trim().is_empty() || input.prompt.chars().count() > 8000
        || input.negative_prompt.as_deref().unwrap_or_default().chars().count() >= 4000 {
        return Err("请填写不超过 8000 字的提示词，负向提示词应少于 4000 字".to_string());
    }
    if input.model.trim().is_empty() || input.model.len() > 512 || input.model.chars().any(char::is_control) {
        return Err("请选择有效的生图模型".to_string());
    }
    if !(256..=1536).contains(&input.width) || !(256..=1536).contains(&input.height)
        || !input.width.is_multiple_of(64) || !input.height.is_multiple_of(64)
        || u64::from(input.width) * u64::from(input.height) > 1_572_864 {
        return Err("生成尺寸需为 256 到 1536 的 64 倍数，总像素不超过 1572864".to_string());
    }
    if input.provider == "local" && input.target.kind == "action" {
        let legacy = local_action_size(input.target.frame_count);
        let (_, _, rec_w, rec_h) = recommended_action_layout(input.target.frame_count);
        if (input.width, input.height) != legacy && (input.width, input.height) != (rec_w, rec_h) {
            return Err(format!(
                "本机 {} 帧动作请使用推荐网格画布 {}×{}（或标准 {}×{}）",
                input.target.frame_count, rec_w, rec_h, legacy.0, legacy.1
            ));
        }
        if input.target.frame_count > 1 && input.reference_id.is_none() {
            return Err("本机多帧动作需要唯一角色参考图，请先选择参考图或生成主形象".into());
        }
    }
    let default_denoise = if input.target.kind == "action" { 0.55 } else { 0.65 };
    if !(1..=80).contains(&input.steps.unwrap_or(24)) || input.seed.unwrap_or(0) > i32::MAX as u32
        || !input.denoise.unwrap_or(default_denoise).is_finite() || !(0.1..=1.0).contains(&input.denoise.unwrap_or(default_denoise))
        || !input.cfg.unwrap_or(7.0).is_finite() || !(1.0..=20.0).contains(&input.cfg.unwrap_or(7.0)) {
        return Err("生成参数超出允许范围".to_string());
    }
    if input.provider == "local" { local_base(input.local_url.as_deref())?; }
    if input.provider == "modelscope" {
        validate_cloud_model_id(&input.model)?;
        if input.model == "Tongyi-MAI/Z-Image-Turbo" && (input.width < 512 || input.height < 512) {
            return Err("此模型的生成宽高不能小于 512".to_string());
        }
    }
    if input.provider == "openai_compatible" {
        if let Some(base) = input.cloud_base_url.as_deref() {
            validate_cloud_base_url(base)?;
        }
    }
    if let Some(id) = input.reference_id.as_deref() {
        decode(&read_image(&read_candidate(store, id, &input.pet_id, "reference")?)?)?;
    }
    Ok(())
}

fn validate_cloud_model_id(model: &str) -> Result<(), String> {
    let parts: Vec<&str> = model.split('/').collect();
    if model.len() > 160 || parts.len() != 2 || parts.iter().any(|part| part.is_empty()
        || !part.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))) {
        return Err("请输入魔搭模型页提供的 作者/模型名 格式，不能包含空格".to_string());
    }
    Ok(())
}

#[tauri::command]
pub async fn prepare_material_generation(app: AppHandle, input: GenerationInput) -> CommandResult<GenerationPreparation> {
    let state = app.state::<AppState>();
    let store = RuntimeStore::locate(&app)?;
    let external = is_external_provider(&input.provider);
    let (revision, credential_hash, destination) = {
        let _guard = state.lock_io("生图请求准备暂时不可用")?;
        validate_input(&store, &input)?;
        let hash = if external {
            let key = read_key(&store)?.ok_or_else(|| "请先保存云端图像服务访问令牌".to_string())?;
            Some(Sha256::digest(key.as_bytes()).into())
        } else { None };
        let destination = match input.provider.as_str() {
            "modelscope" => CLOUD_BASE.to_string(),
            "gemini" => GEMINI_BASE.to_string(),
            "openai_compatible" => input
                .cloud_base_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(DEFAULT_OPENAI_IMAGE_BASE)
                .to_string(),
            _ => local_base(input.local_url.as_deref())?.to_string(),
        };
        (state.material_configuration_revision(), hash, destination)
    };
    let has_custom_workflow = input
        .custom_workflow_json
        .as_deref()
        .is_some_and(|raw| !raw.trim().is_empty());
    if !external && !has_custom_workflow && !checkpoint_names(&client(true)?, &local_base(input.local_url.as_deref())?).await?.contains(&input.model) {
        return Err("所选 checkpoint 已不可用，请刷新本地模型列表".to_string().into());
    }
    let result = GenerationPreparation {
        request_id: Uuid::new_v4().simple().to_string(),
        external,
        reference_included: input.reference_id.is_some(),
        destination,
        expires_in_seconds: REQUEST_LIFETIME.as_secs(),
    };
    let _guard = state.lock_io("生图请求准备暂时不可用")?;
    if state.material_configuration_revision() != revision {
        return Err("模型配置或访问令牌已更改，请重新准备生成请求".into());
    }
    if let Some(expected) = credential_hash {
        let current = read_key(&store)?.ok_or_else(|| "访问令牌已清除，请重新准备生成请求".to_string())?;
        let actual: [u8; 32] = Sha256::digest(current.as_bytes()).into();
        if expected != actual { return Err("访问令牌已更改，请重新准备生成请求".into()); }
    }
    let mut pending = requests().lock().map_err(|_| "生图请求暂时不可用".to_string())?;
    pending.retain(|_, request| request.expires > Instant::now());
    if pending.len() >= 32 { return Err("待确认请求较多，请稍后重试".to_string().into()); }
    pending.insert(result.request_id.clone(), PreparedRequest { input, root: store.root().canonicalize().map_err(|_| "运行目录不可用".to_string())?,
        expires: Instant::now() + REQUEST_LIFETIME, confirmation_token: None,
        configuration_revision: revision, credential_hash });
    Ok(result)
}

#[tauri::command]
pub fn confirm_material_generation(app: AppHandle, request_id: String) -> CommandResult<GenerationConfirmation> {
    let root = RuntimeStore::locate(&app)?.root().canonicalize().map_err(|_| "运行目录不可用".to_string())?;
    let mut pending = requests().lock().map_err(|_| "生图请求暂时不可用".to_string())?;
    let request = pending.get_mut(&request_id).filter(|request| request.expires > Instant::now() && request.root == root)
        .ok_or_else(|| "生成请求已过期，请重新准备".to_string())?;
    if !is_external_provider(&request.input.provider) || request.confirmation_token.is_some() {
        return Err("此请求不需要确认或已经完成第一步确认".to_string().into());
    }
    let token = Uuid::new_v4().simple().to_string();
    request.confirmation_token = Some(token.clone());
    Ok(GenerationConfirmation { confirmation_token: token })
}

#[tauri::command]
pub async fn generate_material(app: AppHandle, request_id: String, confirmation_token: Option<String>, retry_unconfirmed: Option<bool>) -> CommandResult<MaterialCandidate> {
    let (candidate, fingerprint) = generate_material_tracked(app.clone(), request_id, confirmation_token, retry_unconfirmed).await?;
    if fingerprint.is_some() {
        let store = RuntimeStore::locate(&app)?;
        complete_cloud_submission(&store, &app.state::<AppState>(), fingerprint.as_deref())?;
    }
    Ok(candidate)
}

pub(crate) async fn generate_material_tracked(app: AppHandle, request_id: String, confirmation_token: Option<String>, retry_unconfirmed: Option<bool>) -> CommandResult<(MaterialCandidate, Option<String>)> {
    let state = app.state::<AppState>();
    let store = RuntimeStore::locate(&app)?;
    let root = store.root().canonicalize().map_err(|_| "运行目录不可用".to_string())?;
    GENERATING.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .map_err(|_| "已有一项生图任务正在处理，请等待完成".to_string())?;
    let _generation_guard = GenerationGuard;
    // 配置版本校验与凭据读取在同一锁内，确定本次请求使用已确认的账户。
    let (input, key, revision) = {
        let _guard = state.lock_io("生图请求检查暂时不可用")?;
        let mut pending = requests().lock().map_err(|_| "生图请求暂时不可用".to_string())?;
        let request = pending.get(&request_id).filter(|request| request.expires > Instant::now() && request.root == root)
            .ok_or_else(|| "生成请求已过期，请重新准备".to_string())?;
        if is_external_provider(&request.input.provider) && (request.confirmation_token.is_none() || request.confirmation_token != confirmation_token) {
            return Err("外发生成尚未完成确认，未发送任何图片或提示词".to_string().into());
        }
        if request.configuration_revision != state.material_configuration_revision() {
            return Err("模型配置或访问令牌已更改，请重新准备并确认生成请求".into());
        }
        let key = if is_external_provider(&request.input.provider) {
            let key = read_key(&store)?.ok_or_else(|| "访问令牌已清除，请重新准备生成请求".to_string())?;
            let actual: [u8; 32] = Sha256::digest(key.as_bytes()).into();
            if request.credential_hash != Some(actual) { return Err("访问令牌已更改，请重新准备并确认生成请求".into()); }
            Some(key)
        } else { None };
        let request = pending.remove(&request_id).ok_or_else(|| "生成请求已失效".to_string())?;
        validate_input(&store, &request.input)?;
        (request.input, key, request.configuration_revision)
    };
    let (bytes, cloud_fingerprint) = match input.provider.as_str() {
        "local" => (generate_local(&store, &input).await?, None),
        "openai_compatible" => {
            let key = key.as_deref().ok_or("访问令牌不可用")?;
            (run_openai_compatible_image(&store, &input, key).await?, None)
        }
        "gemini" => {
            let key = key.as_deref().ok_or("访问令牌不可用")?;
            (run_gemini_image(&store, &input, key).await?, None)
        }
        _ => {
            let key = key.as_deref().ok_or("访问令牌不可用")?;
            let body = cloud_body(&store, &input)?;
            let scope = format!("material:{}:{}:{}", input.pet_id, input.target.kind, input.target.action_id.as_deref().unwrap_or_default());
            let fingerprint = cloud_fingerprint(key, &scope, &body)?;
            let bytes = run_cloud_image(&store, &fingerprint, &body, key, &state, revision, retry_unconfirmed.unwrap_or(false)).await.map_err(cloud_command_error)?;
            (bytes, Some(fingerprint))
        }
    };
    let image = decode(&bytes)?;
    store.pet_entry(&input.pet_id)?;
    let (grid_cols, grid_rows) = if input.target.kind == "action" {
        (input.grid_cols, input.grid_rows)
    } else {
        (None, None)
    };
    let candidate = save_candidate_with_grid(
        &store,
        &input.pet_id,
        &input.provider,
        "generated",
        &image,
        Some(input.target),
        grid_cols,
        grid_rows,
    )?;
    Ok((candidate, cloud_fingerprint))
}

#[allow(clippy::too_many_arguments)]
fn inject_custom_workflow_placeholders(
    value: &mut Value,
    prompt: &str,
    negative: &str,
    seed: u32,
    steps: u32,
    cfg: f64,
    denoise: f64,
    width: u32,
    height: u32,
    model: &str,
    reference_name: &str,
) {
    match value {
        Value::String(s) => {
            if s == "{{SEED}}" { *value = json!(seed); return; }
            if s == "{{STEPS}}" { *value = json!(steps); return; }
            if s == "{{CFG}}" { *value = json!(cfg); return; }
            if s == "{{DENOISE}}" { *value = json!(denoise); return; }
            if s == "{{WIDTH}}" { *value = json!(width); return; }
            if s == "{{HEIGHT}}" { *value = json!(height); return; }
            let replaced = s
                .replace("{{PROMPT}}", prompt)
                .replace("{{NEGATIVE_PROMPT}}", negative)
                .replace("{{MODEL}}", model)
                .replace("{{REFERENCE_IMAGE}}", reference_name)
                .replace("{{SEED}}", &seed.to_string())
                .replace("{{STEPS}}", &steps.to_string())
                .replace("{{CFG}}", &cfg.to_string())
                .replace("{{DENOISE}}", &denoise.to_string())
                .replace("{{WIDTH}}", &width.to_string())
                .replace("{{HEIGHT}}", &height.to_string());
            *s = replaced;
        }
        Value::Array(items) => {
            for item in items {
                inject_custom_workflow_placeholders(item, prompt, negative, seed, steps, cfg, denoise, width, height, model, reference_name);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                inject_custom_workflow_placeholders(item, prompt, negative, seed, steps, cfg, denoise, width, height, model, reference_name);
            }
        }
        _ => {}
    }
}

fn first_comfy_output_image(task: &Value) -> Option<&Value> {
    if let Some(img) = task.pointer("/outputs/7/images/0") {
        return Some(img);
    }
    let outputs = task.get("outputs")?.as_object()?;
    for node in outputs.values() {
        if let Some(img) = node.get("images").and_then(Value::as_array).and_then(|arr| arr.first()) {
            return Some(img);
        }
    }
    None
}

async fn generate_local(store: &RuntimeStore, input: &GenerationInput) -> Result<Vec<u8>, String> {
    let base = local_base(input.local_url.as_deref())?;
    let http = client(true)?;
    let custom_raw = input.custom_workflow_json.as_deref().map(str::trim).unwrap_or("");
    if custom_raw.is_empty() && !checkpoint_names(&http, &base).await?.contains(&input.model) {
        return Err("所选 checkpoint 已不可用，请刷新本地模型列表".to_string());
    }
    // 本机 SD1.5 / CLIP 严格控制 77-token 预算，绝不再追加 100 词冗长英文导致主体词被截断。
    let prompt = input.prompt.trim().to_string();
    let negative = input
        .negative_prompt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(crate::ai_tools::DEFAULT_NEGATIVE_PROMPT)
        .to_string();
    let seed = input.seed.unwrap_or_else(|| (Uuid::new_v4().as_u128() as u32) & 0x7fffffff);
    let steps = input.steps.unwrap_or(24);
    let cfg = input.cfg.unwrap_or(7.0);
    let denoise = input.denoise.unwrap_or(if input.target.kind == "action" { 0.55 } else { 0.65 });

    let mut uploaded_reference_name = String::new();
    if let Some(reference_id) = input.reference_id.as_deref() {
        let original = read_image(&read_candidate(store, reference_id, &input.pet_id, "reference")?)?;
        let (cols, rows) = if input.target.kind == "action" {
            let (rec_c, rec_r, rec_w, rec_h) = recommended_action_layout(input.target.frame_count);
            if let (Some(c), Some(r)) = (input.grid_cols, input.grid_rows) {
                (c, r)
            } else if (input.width, input.height) == (rec_w, rec_h) {
                (rec_c, rec_r)
            } else {
                (input.target.frame_count, 1)
            }
        } else {
            (1, 1)
        };
        let bytes = local_reference_png_grid(
            &original,
            input.width,
            input.height,
            (input.target.kind == "action").then_some(input.target.frame_count),
            cols,
            rows,
        )?;
        let part = reqwest::multipart::Part::bytes(bytes).file_name(format!("danhuang-{}.png", Uuid::new_v4().simple()))
            .mime_str("image/png").map_err(|_| "无法准备参考图".to_string())?;
        let response = http.post(base.join("upload/image").map_err(|_| "本地地址无效".to_string())?)
            .multipart(reqwest::multipart::Form::new().part("image", part).text("type", "input").text("overwrite", "false"))
            .send().await.map_err(|_| "参考图未能发送到本机 ComfyUI".to_string())?;
        let uploaded = response_json(response).await?;
        let filename = uploaded.get("name").and_then(Value::as_str).filter(|name| !name.contains(['/', '\\']) && name.len() < 256)
            .ok_or_else(|| "本地服务未返回参考图标识".to_string())?;
        let subfolder = uploaded.get("subfolder").and_then(Value::as_str).unwrap_or("");
        if !subfolder.is_empty() { return Err("本地服务返回了非预期的参考图目录".to_string()); }
        uploaded_reference_name = filename.to_string();
    }

    let workflow = if !custom_raw.is_empty() {
        let mut custom: Value = serde_json::from_str(custom_raw)
            .map_err(|_| "自定义 ComfyUI Workflow JSON 无法解析".to_string())?;
        inject_custom_workflow_placeholders(
            &mut custom,
            &prompt,
            &negative,
            seed,
            steps,
            cfg,
            denoise,
            input.width,
            input.height,
            &input.model,
            &uploaded_reference_name,
        );
        custom
    } else {
        let mut standard = json!({
            "1": {"class_type":"CheckpointLoaderSimple", "inputs":{"ckpt_name":input.model}},
            "2": {"class_type":"CLIPTextEncode", "inputs":{"clip":["1",1],"text":prompt}},
            "3": {"class_type":"CLIPTextEncode", "inputs":{"clip":["1",1],"text":negative}},
            "4": {"class_type":"EmptyLatentImage", "inputs":{"width":input.width,"height":input.height,"batch_size":1}},
            "5": {"class_type":"KSampler", "inputs":{"model":["1",0],"positive":["2",0],"negative":["3",0],"latent_image":["4",0],
                "seed":seed,"steps":steps,"cfg":cfg,"sampler_name":"euler","scheduler":"normal","denoise":1.0}},
            "6": {"class_type":"VAEDecode", "inputs":{"samples":["5",0],"vae":["1",2]}},
            "7": {"class_type":"SaveImage", "inputs":{"images":["6",0],"filename_prefix":"DanhuangCandidate"}}
        });
        if !uploaded_reference_name.is_empty() {
            standard["8"] = json!({"class_type":"LoadImage","inputs":{"image":uploaded_reference_name}});
            standard["9"] = json!({"class_type":"ImageScale","inputs":{"image":["8",0],"upscale_method":"lanczos","width":input.width,"height":input.height,"crop":"disabled"}});
            standard["4"] = json!({"class_type":"VAEEncode","inputs":{"pixels":["9",0],"vae":["1",2]}});
            standard["5"]["inputs"]["denoise"] = json!(denoise);
        }
        standard
    };
    let response = http.post(base.join("prompt").map_err(|_| "本地地址无效".to_string())?).json(&json!({"prompt":workflow}))
        .send().await.map_err(|_| "无法提交本地生成任务；服务可能已接收，请检查本地队列后再重试".to_string())?;
    let submitted = response_json(response).await?;
    let id = safe_task_id(submitted.get("prompt_id").and_then(Value::as_str))?;
    let deadline = Instant::now() + Duration::from_secs(600);
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let response = http.get(base.join(&format!("history/{id}")).map_err(|_| "本地地址无效".to_string())?).send().await
            .map_err(|_| "读取本地生成进度失败；任务可能仍在运行，请检查 ComfyUI".to_string())?;
        let history = response_json(response).await?;
        let Some(task) = history.get(&id) else { continue; };
        if task.pointer("/status/status_str").and_then(Value::as_str) == Some("error") { return Err("本地生成失败，请检查 ComfyUI 的模型与显存状态".to_string()); }
        if let Some(image) = first_comfy_output_image(task) {
            let filename = image.get("filename").and_then(Value::as_str).ok_or_else(|| "生成结果缺少图片标识".to_string())?;
            let subfolder = image.get("subfolder").and_then(Value::as_str).unwrap_or("");
            let kind = image.get("type").and_then(Value::as_str).unwrap_or("output");
            if filename.len() > 256 || filename.contains(['/', '\\']) || subfolder.len() > 512 || subfolder.contains("..") || kind != "output" {
                return Err("本地生成结果的图片标识无效".to_string());
            }
            let response = http.get(base.join("view").map_err(|_| "本地地址无效".to_string())?)
                .query(&[("filename", filename), ("subfolder", subfolder), ("type", kind)]).send().await
                .map_err(|_| "无法读取本地生成图片".to_string())?;
            return response_bytes(response, IMAGE_LIMIT).await;
        }
    }
    Err("等待本地生成超过 10 分钟；任务可能仍在 ComfyUI 队列中，请检查后再重试".to_string())
}

async fn run_openai_compatible_image(store: &RuntimeStore, input: &GenerationInput, key: &str) -> Result<Vec<u8>, String> {
    let ref_bytes = if let Some(ref_id) = input.reference_id.as_deref() {
        Some(read_image(&read_candidate(store, ref_id, &input.pet_id, "reference")?)?)
    } else {
        None
    };
    run_openai_compatible_image_with_bytes(input, key, ref_bytes).await
}

async fn run_openai_compatible_image_with_bytes(input: &GenerationInput, key: &str, reference_bytes: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let base_raw = input
        .cloud_base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_OPENAI_IMAGE_BASE);
    let base = validate_cloud_base_url(base_raw)?;
    let http = client(false)?;
    let size = format!("{}x{}", input.width, input.height);
    let response = if let Some(bytes) = reference_bytes {
        let part = reqwest::multipart::Part::bytes(bytes)
            .file_name("reference.png")
            .mime_str("image/png")
            .map_err(|_| "无法准备参考图上传".to_string())?;
        let form = reqwest::multipart::Form::new()
            .text("model", input.model.clone())
            .text("prompt", input.prompt.clone())
            .text("size", size)
            .text("response_format", "b64_json")
            .part("image", part);
        http.post(format!("{base}/images/edits"))
            .bearer_auth(key)
            .multipart(form)
            .send()
            .await
            .map_err(|_| "无法连接 OpenAI 兼容图像编辑服务".to_string())?
    } else {
        let body = json!({
            "model": input.model,
            "prompt": input.prompt,
            "size": size,
            "n": 1,
            "response_format": "b64_json",
        });
        http.post(format!("{base}/images/generations"))
            .bearer_auth(key)
            .json(&body)
            .send()
            .await
            .map_err(|_| "无法连接 OpenAI 兼容生图服务".to_string())?
    };
    let payload = response_json(response).await?;
    let item = payload
        .pointer("/data/0")
        .ok_or_else(|| "图像服务未返回有效图片数据".to_string())?;
    if let Some(b64) = item.get("b64_json").and_then(Value::as_str) {
        return BASE64
            .decode(b64)
            .map_err(|_| "图像服务返回的 Base64 图片数据无法解码".to_string());
    }
    if let Some(image_url) = item.get("url").and_then(Value::as_str) {
        let parsed = Url::parse(image_url).map_err(|_| "图像下载地址无效".to_string())?;
        if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
            return Err("图像下载地址仅允许安全的 HTTPS 地址".to_string());
        }
        let downloaded = http
            .get(parsed)
            .send()
            .await
            .map_err(|_| "无法下载生成的图片".to_string())?;
        return response_bytes(downloaded, IMAGE_LIMIT).await;
    }
    Err("图像服务响应中缺少 b64_json 或图片地址".to_string())
}

async fn run_gemini_image(store: &RuntimeStore, input: &GenerationInput, key: &str) -> Result<Vec<u8>, String> {
    let ref_bytes = if let Some(ref_id) = input.reference_id.as_deref() {
        Some(read_image(&read_candidate(store, ref_id, &input.pet_id, "reference")?)?)
    } else {
        None
    };
    run_gemini_image_with_bytes(input, key, ref_bytes).await
}

async fn run_gemini_image_with_bytes(input: &GenerationInput, key: &str, reference_bytes: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let model = input.model.trim().trim_start_matches("models/");
    if model.is_empty() || model.contains(['/', '\\', '?', '#', ' ']) {
        return Err("请输入有效的 Gemini 图像模型名称".to_string());
    }
    let http = client(false)?;
    let mut parts = vec![json!({ "text": input.prompt })];
    if let Some(bytes) = reference_bytes {
        parts.push(json!({
            "inlineData": {
                "mimeType": "image/png",
                "data": BASE64.encode(bytes),
            }
        }));
    }
    let body = json!({
        "contents": [{ "role": "user", "parts": parts }],
        "generationConfig": { "responseModalities": ["IMAGE", "TEXT"] }
    });
    let endpoint = format!("{GEMINI_BASE}models/{model}:generateContent");
    let response = http
        .post(endpoint)
        .header("x-goog-api-key", key)
        .json(&body)
        .send()
        .await
        .map_err(|_| "无法连接 Gemini 图像生成服务".to_string())?;
    let payload = response_json(response).await?;
    let response_parts = payload
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .ok_or_else(|| "Gemini 未返回图像内容，请检查模型是否支持生图".to_string())?;
    for part in response_parts {
        let data = part
            .pointer("/inlineData/data")
            .or_else(|| part.pointer("/inline_data/data"))
            .and_then(Value::as_str);
        if let Some(b64) = data {
            return BASE64
                .decode(b64)
                .map_err(|_| "Gemini 返回的图像数据无法解码".to_string());
        }
    }
    Err("Gemini 响应中未包含生成的图像数据".to_string())
}

fn safe_task_id(value: Option<&str>) -> Result<String, String> {
    let id = value.ok_or_else(|| "生图服务未返回任务标识".to_string())?;
    if id.is_empty() || id.len() > 128 || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')) {
        return Err("生图服务返回了无效任务标识".to_string());
    }
    Ok(id.to_string())
}

fn cloud_body(store: &RuntimeStore, input: &GenerationInput) -> Result<Value, String> {
    let mut body = json!({"model":input.model,"prompt":input.prompt,"size":format!("{}x{}",input.width,input.height),"steps":input.steps.unwrap_or(20)});
    if let Some(seed) = input.seed { body["seed"] = json!(seed); }
    if let Some(negative) = &input.negative_prompt { if !negative.trim().is_empty() { body["negative_prompt"] = json!(negative); } }
    if let Some(id) = input.reference_id.as_deref() {
        let bytes = read_image(&read_candidate(store, id, &input.pet_id, "reference")?)?;
        body["image_url"] = json!([format!("data:image/png;base64,{}", BASE64.encode(bytes))]);
    }
    Ok(body)
}

fn cloud_fingerprint(key: &str, scope: &str, body: &Value) -> Result<String, String> {
    let mut hash = Sha256::new();
    hash.update(Sha256::digest(key.as_bytes()));
    hash.update(scope.as_bytes());
    hash.update(serde_json::to_vec(body).map_err(|_| "魔搭请求无法编码")?);
    Ok(format!("{:x}", hash.finalize()))
}

fn read_cloud_ledger(store: &RuntimeStore) -> Result<HashMap<String, CloudSubmission>, String> {
    if !store.root().join(CLOUD_LEDGER).exists() {
        return Ok(HashMap::new());
    }
    serde_json::from_value(store.read_value(CLOUD_LEDGER)?)
        .map_err(|_| "魔搭待查询记录损坏，未提交新请求".into())
}

fn write_cloud_ledger(store: &RuntimeStore, ledger: &HashMap<String, CloudSubmission>) -> Result<(), String> {
    let value = serde_json::to_value(ledger).map_err(|_| "魔搭待查询记录无法保存")?;
    store.write_value(CLOUD_LEDGER, &value)
}

fn update_cloud_ledger(store: &RuntimeStore, state: &AppState, fingerprint: &str, value: Option<CloudSubmission>) -> Result<(), String> {
    let _guard = state.lock_io("魔搭任务记录暂时不可用")?;
    let mut ledger = read_cloud_ledger(store)?;
    if let Some(value) = value { ledger.insert(fingerprint.to_string(), value); }
    else { ledger.remove(fingerprint); }
    write_cloud_ledger(store, &ledger)
}

pub(crate) fn complete_cloud_submission(store: &RuntimeStore, state: &AppState, fingerprint: Option<&str>) -> Result<(), String> {
    if let Some(fingerprint) = fingerprint {
        update_cloud_ledger(store, state, fingerprint, None)?;
    }
    Ok(())
}

fn cloud_resume_task(record: Option<&CloudSubmission>, retry_unconfirmed: bool) -> Result<Option<String>, String> {
    match record {
        Some(CloudSubmission::Pending { task_id }) => Ok(Some(safe_task_id(Some(task_id))?)),
        Some(CloudSubmission::Uncertain) if !retry_unconfirmed => Err(
            "上次魔搭提交结果不明确，无法查询原任务。请先在魔搭核对，再决定是否重新提交。".into()
        ),
        _ => Ok(None),
    }
}

fn cloud_command_error(error: String) -> CommandError {
    if error.starts_with("上次魔搭提交结果不明确") {
        CommandError::new("cloud_submit_unconfirmed", error, false)
    } else {
        error.into()
    }
}

async fn run_cloud_image(store: &RuntimeStore, fingerprint: &str, body: &Value, key: &str, state: &AppState, revision: u64, retry_unconfirmed: bool) -> Result<Vec<u8>, String> {
    let http = client(false)?;
    let previous_id = {
        let _guard = state.lock_io("魔搭任务记录暂时不可用")?;
        if state.material_configuration_revision() != revision {
            return Err("模型配置或访问令牌已更改，请重新准备并确认生成请求".into());
        }
        let mut ledger = read_cloud_ledger(store)?;
        let id = cloud_resume_task(ledger.get(fingerprint), retry_unconfirmed)?;
        if id.is_none() {
            if !ledger.contains_key(fingerprint) && ledger.len() >= 256 {
                return Err("待核对的魔搭任务过多，请先查询已有任务".into());
            }
            // 写入先于 POST。网络断开或退出后，未知提交不会偷偷重发。
            ledger.insert(fingerprint.to_string(), CloudSubmission::Uncertain);
            write_cloud_ledger(store, &ledger)?;
        }
        id
    };
    let id = if let Some(id) = previous_id { id } else {
        let response = http.post(format!("{CLOUD_BASE}v1/images/generations")).bearer_auth(key)
            .header("X-ModelScope-Async-Mode", "true").json(body).send().await
            .map_err(|_| "上次魔搭提交结果不明确，请先在魔搭核对账号任务，再决定是否重新提交。".to_string())?;
        if matches!(response.status().as_u16(), 400 | 401 | 402 | 403 | 404 | 422 | 429) {
            update_cloud_ledger(store, state, fingerprint, None)?;
            return Err(status_error(response.status()));
        }
        let submitted = response_json(response).await.map_err(|_| "上次魔搭提交结果不明确，未得到可查询的任务。请先在魔搭核对。")?;
        let id = safe_task_id(submitted.get("task_id").and_then(Value::as_str))
            .map_err(|_| "上次魔搭提交结果不明确，未得到可查询的任务。请先在魔搭核对。")?;
        update_cloud_ledger(store, state, fingerprint, Some(CloudSubmission::Pending { task_id: id.clone() }))?;
        id
    };
    let deadline = Instant::now() + Duration::from_secs(300);
    while Instant::now() < deadline {
        let response = http.get(format!("{CLOUD_BASE}v1/tasks/{id}")).bearer_auth(key)
            .header("X-ModelScope-Task-Type", "image_generation").send().await
            .map_err(|_| "读取魔搭生成进度失败；已保留原任务，继续时仅查询，不会重新提交".to_string())?;
        if response.status() == StatusCode::NOT_FOUND {
            update_cloud_ledger(store, state, fingerprint, Some(CloudSubmission::Uncertain))?;
            return Err("上次魔搭提交结果不明确，原任务号已查不到。请先在魔搭核对，再决定是否重新提交。".into());
        }
        let status = response_json(response).await?;
        match status.get("task_status").and_then(Value::as_str) {
            Some("SUCCEED") => {
                let image_url = status.pointer("/output_images/0").and_then(Value::as_str)
                    .ok_or_else(|| "魔搭任务完成，但没有返回图片".to_string())?;
                let url = Url::parse(image_url).map_err(|_| "生成图片地址不正确".to_string())?;
                let host = url.host_str().unwrap_or_default();
                if url.scheme() != "https" || url.port_or_known_default() != Some(443)
                    || !url.username().is_empty() || url.password().is_some()
                    || !(host == "modelscope.cn" || host.ends_with(".modelscope.cn") || host.ends_with(".aliyuncs.com")) {
                    return Err("生成图片地址不在魔搭受支持的下载域名中，未下载".to_string());
                }
                // 图片下载不带 Authorization，且禁止跳转，避免密钥泄露到存储域名。
                let response = http.get(url).send().await.map_err(|_| "无法下载魔搭生成图片".to_string())?;
                return response_bytes(response, IMAGE_LIMIT).await;
            }
            Some("FAILED" | "CANCELED" | "CANCELLED") => {
                update_cloud_ledger(store, state, fingerprint, None)?;
                return Err("魔搭生成失败或已取消；请检查模型权限、输入要求和额度".into());
            }
            Some("PENDING" | "RUNNING" | "QUEUED" | "PROCESSING") => tokio::time::sleep(Duration::from_secs(5)).await,
            _ => return Err("魔搭返回了无法识别的任务状态，已停止轮询".to_string()),
        }
    }
    Err("等待魔搭生成超过 5 分钟；已保留原任务，继续时仅查询，不会重新提交".into())
}

fn has_reference_probe_edit(image: &RgbaImage) -> bool {
    // 只接受能看出中央圆形由橙变蓝的结果，避免把原样返回当作编辑成功。
    let (width, height) = (image.width(), image.height());
    let (mut blue, mut total) = (0_u64, 0_u64);
    for y in height / 3..height * 2 / 3 {
        for x in width / 3..width * 2 / 3 {
            let [r, g, b, alpha] = image.get_pixel(x, y).0;
            total += 1;
            if alpha >= 128 && b >= 80 && b.saturating_sub(g) >= 28 && b.saturating_sub(r) >= 48 {
                blue += 1;
            }
        }
    }
    total > 0 && blue * 4 >= total
}

#[tauri::command]
pub async fn probe_cloud_capability(app: AppHandle, state: State<'_, AppState>, kind: CloudCapability, confirmed: bool, retry_unconfirmed: Option<bool>) -> CommandResult<CloudCapabilityResult> {
    if !confirmed { return Err("请确认本次测试的发送内容与用量".into()); }
    let store = RuntimeStore::locate(&app)?;
    if matches!(kind, CloudCapability::TextPlan) {
        let message = crate::ai_tools::probe_qwen_material_plan(&store, &state).await?;
        return Ok(CloudCapabilityResult { message });
    }
    let editing = matches!(kind, CloudCapability::ReferenceEdit);
    let (preferences, model, key, revision) = {
        let _guard = state.lock_io("图像能力测试准备暂时不可用")?;
        let preferences = read_generation_preferences(&store)?;
        if !is_external_provider(&preferences.provider) { return Err("请先选择并保存云端图像服务设置".into()); }
        let model = if editing { preferences.cloud_reference_model.clone() } else { preferences.cloud_model.clone() };
        if preferences.provider == "modelscope" {
            validate_cloud_model_id(&model)?;
        } else if model.trim().is_empty() {
            return Err("请先填写云端图像模型名称".into());
        }
        let key = read_key(&store)?.ok_or("请先保存云端图像服务访问令牌")?;
        (preferences, model, key, state.material_configuration_revision())
    };
    GENERATING.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .map_err(|_| "已有一项生图任务正在处理，请等待完成")?;
    let _generation_guard = GenerationGuard;
    let prompt_text = if editing {
        "Keep the circle exactly in place. Change only the orange fill to saturated royal blue (#2458D4), keeping the cyan background."
    } else {
        "Draw one orange circle in the centre of a solid cyan background. Simple pixel art, no text."
    };
    let synthetic_reference_bytes = if editing {
        let reference = RgbaImage::from_fn(256, 256, |x, y| {
            let (dx, dy) = (x as i32 - 128, y as i32 - 128);
            image::Rgba(if dx * dx + dy * dy <= 64 * 64 { [239, 146, 48, 255] } else { [0, 210, 218, 255] })
        });
        Some(png_bytes(&reference)?)
    } else {
        None
    };
    let bytes = if preferences.provider == "modelscope" {
        let mut body = json!({"model": model, "size":"512x512", "steps":20, "prompt": prompt_text});
        if let Some(ref ref_bytes) = synthetic_reference_bytes {
            body["image_url"] = json!([format!("data:image/png;base64,{}", BASE64.encode(ref_bytes))]);
        }
        let scope = if editing { "diagnostic:reference-edit" } else { "diagnostic:text-to-image" };
        let fingerprint = cloud_fingerprint(&key, scope, &body)?;
        let bytes = run_cloud_image(&store, &fingerprint, &body, &key, &state, revision, retry_unconfirmed.unwrap_or(false)).await.map_err(cloud_command_error)?;
        update_cloud_ledger(&store, &state, &fingerprint, None)?;
        bytes
    } else {
        let probe_input = GenerationInput {
            pet_id: String::new(),
            target: GenerationTarget { kind: "identity".into(), action_id: None, action_label: None, frame_count: 1 },
            provider: preferences.provider.clone(),
            model: model.clone(),
            prompt: prompt_text.into(),
            negative_prompt: None,
            reference_id: None,
            width: 512,
            height: 512,
            steps: Some(20),
            seed: None,
            denoise: None,
            local_url: None,
            cfg: None,
            cloud_base_url: (!preferences.cloud_base_url.is_empty()).then_some(preferences.cloud_base_url.clone()),
            custom_workflow_json: None,
            grid_cols: None,
            grid_rows: None,
        };
        if preferences.provider == "gemini" {
            run_gemini_image_with_bytes(&probe_input, &key, synthetic_reference_bytes).await?
        } else {
            run_openai_compatible_image_with_bytes(&probe_input, &key, synthetic_reference_bytes).await?
        }
    };
    let image = decode(&bytes)?;
    if editing && !has_reference_probe_edit(&image) {
        return Err("服务返回了图片，但合成测试的橙色圆未明显变蓝，参考图编辑尚未验证。请检查所选编辑模型。".into());
    }
    if revision != state.material_configuration_revision() {
        return Err("图像服务设置已经改变，请按新设置重新检查".into());
    }
    let capability = if editing { "参考图编辑请求" } else { "文生图请求" };
    let provider_label = match preferences.provider.as_str() {
        "gemini" => "Gemini 图像服务",
        "openai_compatible" => "OpenAI 兼容图像服务",
        _ => "魔搭",
    };
    Ok(CloudCapabilityResult {
        message: format!("{provider_label}{capability}完成，返回可读取的 {}×{} 测试图。此次验证只覆盖合成样例。", image.width(), image.height()),
    })
}

#[tauri::command]
pub fn preview_generated_material(
    app: AppHandle, state: State<'_, AppState>, candidate_id: String, pet_id: String,
    normalize: bool, remove_cyan_background: bool,
) -> CommandResult<GenerationImportPreview> {
    let store = RuntimeStore::locate(&app)?;
    let io_lock = state.io_lock_handle();
    // 不向前台暴露底层材料票据，防止其它材料命令改变已确认的整理结果。
    let preview_id = Uuid::new_v4().simple().to_string();
    let (root, target, durations, source_hash, mut candidate, mut warnings, grid_cols, grid_rows) = {
        let _guard = state.lock_io("素材预览暂时不可用")?;
        store.pet_entry(&pet_id)?;
        let root = store.root().canonicalize().map_err(|_| "运行目录不可用".to_string())?;
        let (path, record) = read_candidate_record(&store, &candidate_id, &pet_id, "generated")?;
        let target = record.target.ok_or_else(|| "旧候选没有记录生成目标，请从素材管理中手动选择原图导入".to_string())?;
        validate_target(&target)?;
        let durations = expected_target_durations(&store, &pet_id, &target)?;
        if normalize && target.kind != "action" {
            return Err("主形象保留生成原尺寸；按帧规范化仅用于动作条".to_string().into());
        }
        // 新预览使同一原图的旧确认失效；只释放内存票据，不删除候选原图。
        let mut registry = previews().lock().map_err(|_| "生成候选暂时不可用".to_string())?;
        let mut discarded = Vec::new();
        registry.retain(|_, preview| {
            let keep = preview.expires > Instant::now()
                && !(preview.root == root && preview.candidate_id == candidate_id && preview.pet_id == pet_id);
            if !keep { discarded.push(preview.ticket_id.clone()); }
            keep
        });
        materials_tools::discard_material_candidates(discarded)?;
        if registry.len() >= 32 { return Err("待检查候选较多，请先关闭其它生成工作区".to_string().into()); }
        drop(registry);

        let bytes = read_image(&path)?;
        let source_hash: [u8; 32] = Sha256::digest(&bytes).into();
        let mut warnings = Vec::new();
        let source = if remove_cyan_background && !normalize {
            // 仅去青色时保持原尺寸与位置，并应用 HSV 联合去背与青边溢色中和。
            let mut image = decode(&bytes)?;
            materials_tools::remove_chroma_key_background(
                &mut image,
                &materials_tools::ChromaKeyOptions {
                    enabled: true,
                    tolerance: 0.28,
                    despill: true,
                    feather: true,
                    clear_enclosed_holes: false,
                    target_rgb: None,
                },
            )?;
            warnings.push(materials_tools::CYAN_REVIEW_WARNING.to_string());
            let prepared = save_candidate(&store, &pet_id, "prepared", "prepared", &image, Some(target.clone()))?;
            read_candidate(&store, &prepared.id, &pet_id, "prepared")?
        } else { path };
        let request = AssetImportRequest { pet_id: pet_id.clone(), kind: target.kind.clone(),
            action_id: target.action_id.clone(), action_label: target.action_label.clone(), story_id: None };
        // 生成导入预览需要真尺寸，不能沿用材料列表的 1024px 缩略图。
        // 特别是 6/8 帧标准条仍按 192px 步进，缩略图会让后帧错位或空白。
        let full_preview_url = if !normalize {
            Some(format!("data:image/png;base64,{}", BASE64.encode(png_bytes(&decode(&read_image(&source)?)?)?)))
        } else { None };
        let mut candidate = materials_tools::prepare(&store, request, vec![source])?.pop()
            .ok_or_else(|| "未能准备生成候选，请重新选择整理方式".to_string())?;
        if let Some(url) = full_preview_url { candidate.preview_url = url; }
        previews().lock().map_err(|_| "生成候选暂时不可用".to_string())?.insert(preview_id.clone(),
            PreparedCandidate { ticket_id: candidate.ticket_id.clone(), candidate_id: candidate_id.clone(), pet_id: pet_id.clone(), root: root.clone(),
                target: target.clone(), source_hash, warnings: Vec::new(), can_import: false,
                expires: Instant::now() + REQUEST_LIFETIME });
        (root, target, durations, source_hash, candidate, warnings, record.grid_cols, record.grid_rows)
    };
    if normalize {
        let cols = grid_cols.unwrap_or(target.frame_count);
        let rows = grid_rows.unwrap_or(1);
        let norm_options = materials_tools::ActionNormalizeOptions {
            chroma: Some(materials_tools::ChromaKeyOptions {
                enabled: remove_cyan_background,
                tolerance: 0.28,
                despill: true,
                feather: true,
                clear_enclosed_holes: false,
                target_rgb: None,
            }),
            upscale_small: true,
            frame_count: Some(target.frame_count),
            frame_offsets: Vec::new(),
        };
        match materials_tools::preview_action_normalization(
            app,
            state,
            candidate.ticket_id.clone(),
            rows,
            cols,
            remove_cyan_background,
            Some(norm_options),
        ) {
            Ok(result) => candidate = result.candidate,
            Err(error) => {
                if let Ok(mut registry) = previews().lock() { registry.remove(&preview_id); }
                let _ = materials_tools::discard_material_candidates(vec![candidate.ticket_id]);
                return Err(error);
            }
        }
    }
    warnings.extend(candidate.warnings.clone());
    let can_import = target.kind == "identity"
        || (candidate.width == CELL_WIDTH as u32 * target.frame_count && candidate.height == CELL_HEIGHT as u32);
    if !can_import {
        warnings.push(format!("当前图片不是 {} 帧的 192×208 动作条，请先勾选按帧规范化，再检查整理后的预览。", target.frame_count));
    }
    let result = GenerationImportPreview { preview_id: preview_id.clone(), candidate_id: candidate_id.clone(),
        pet_id: pet_id.clone(), target: target.clone(), preview_url: candidate.preview_url,
        width: candidate.width, height: candidate.height, warnings: warnings.clone(), can_import, durations };
    let _guard = io_lock.lock().map_err(|_| "素材预览暂时不可用".to_string())?;
    let mut registry = previews().lock().map_err(|_| "生成候选暂时不可用".to_string())?;
    let Some(preview) = registry.get_mut(&preview_id).filter(|preview| preview.root == root
        && preview.candidate_id == candidate_id && preview.pet_id == pet_id && preview.target == target
        && preview.source_hash == source_hash) else {
        let _ = materials_tools::discard_material_candidates(vec![candidate.ticket_id]);
        return Err("整理选项已变化，请检查最新预览".to_string().into());
    };
    preview.warnings = warnings;
    preview.can_import = can_import;
    Ok(result)
}

#[tauri::command]
pub fn discard_generation_preview(app: AppHandle, preview_id: String) -> CommandResult<()> {
    let root = RuntimeStore::locate(&app)?.root().canonicalize().map_err(|_| "运行目录不可用".to_string())?;
    let mut registry = previews().lock().map_err(|_| "生成候选暂时不可用".to_string())?;
    if registry.get(&preview_id).is_some_and(|preview| preview.root == root) {
        if let Some(preview) = registry.remove(&preview_id) {
            materials_tools::discard_material_candidates(vec![preview.ticket_id])?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn import_generated_material(
    app: AppHandle, state: State<'_, AppState>, candidate_id: String, pet_id: String,
    preview_id: String, reviewed: bool,
) -> CommandResult<Vec<ImportedAsset>> {
    if !reviewed { return Err("请先检查当前预览并明确确认导入".to_string().into()); }
    let store = RuntimeStore::locate(&app)?;
    let _guard = state.lock_io("素材导入暂时不可用")?;
    store.pet_entry(&pet_id)?;
    let root = store.root().canonicalize().map_err(|_| "运行目录不可用".to_string())?;
    let (path, record) = read_candidate_record(&store, &candidate_id, &pet_id, "generated")?;
    let target = record.target.ok_or_else(|| "候选没有记录生成目标，请从素材管理中手动选择原图导入".to_string())?;
    validate_target(&target)?;
    let mut registry = previews().lock().map_err(|_| "生成候选暂时不可用".to_string())?;
    let preview = registry.get(&preview_id).filter(|preview| preview.expires > Instant::now()
        && preview.root == root && preview.pet_id == pet_id && preview.candidate_id == candidate_id
        && preview.target == target).ok_or_else(|| "预览已失效或不属于此宠物和生成目标，请重新检查".to_string())?;
    if !preview.can_import { return Err("请先规范化动作条并检查预览，再确认导入".to_string().into()); }
    let source_hash: [u8; 32] = Sha256::digest(read_image(&path)?).into();
    if source_hash != preview.source_hash { return Err("候选原图在预览后发生变化，请重新检查".to_string().into()); }
    let preview = registry.remove(&preview_id).expect("预览已在同一锁内校验");
    let result = materials_tools::commit(&store, vec![preview.ticket_id.clone()], true);
    // commit 前置失败尚未消费材料票据时也释放，避免错误后残留可复用确认。
    let _ = materials_tools::discard_material_candidates(vec![preview.ticket_id.clone()]);
    let result = result?;
    if result.imported.is_empty() {
        let message = result.failures.into_iter().map(|failure| failure.message).collect::<Vec<_>>().join("；");
        return Err(if message.is_empty() { "没有素材导入，请重新检查候选".to_string() } else { message }.into());
    }
    let mut imported = result.imported;
    for asset in &mut imported {
        for warning in &preview.warnings {
            if !asset.warnings.contains(warning) { asset.warnings.push(warning.clone()); }
        }
    }
    let _ = app.emit("runtime-changed", ());
    if store.current_pet_id()? == pet_id {
        if let Ok(manifest) = store.manifest(Some(&pet_id)) {
            let _ = app.emit_to("pet", "pet-manifest-changed", &manifest);
            let _ = app.emit_to("quick-menu", "pet-manifest-changed", &manifest);
        }
    }
    Ok(imported)
}

#[cfg(test)]
mod generation_target_tests {
    use super::*;

    #[test]
    fn tracked_cloud_request_resumes_known_id_and_requires_decision_for_unknown_submission() {
        let pending = CloudSubmission::Pending { task_id: "saved-task-1".into() };
        assert_eq!(cloud_resume_task(Some(&pending), false).unwrap().as_deref(), Some("saved-task-1"));
        assert_eq!(cloud_resume_task(Some(&pending), true).unwrap().as_deref(), Some("saved-task-1"));
        assert!(cloud_resume_task(Some(&CloudSubmission::Uncertain), false).unwrap_err().contains("上次魔搭提交结果不明确"));
        assert_eq!(cloud_resume_task(Some(&CloudSubmission::Uncertain), true).unwrap(), None);
        let body = json!({"model":"org/test","prompt":"synthetic"});
        let a = cloud_fingerprint("fixture-key", "material:example:idle", &body).unwrap();
        assert_eq!(a, cloud_fingerprint("fixture-key", "material:example:idle", &body).unwrap());
        assert_ne!(a, cloud_fingerprint("different-fixture-key", "material:example:idle", &body).unwrap());
        assert_ne!(a, cloud_fingerprint("fixture-key", "material:example:idle", &json!({"seed":2})).unwrap());
    }

    #[test]
    fn reference_probe_distinguishes_expected_edit_from_original_and_cyan_background() {
        assert!(!has_reference_probe_edit(&RgbaImage::from_pixel(8, 8, image::Rgba([239, 146, 48, 255]))));
        assert!(!has_reference_probe_edit(&RgbaImage::from_pixel(8, 8, image::Rgba([0, 210, 218, 255]))));
        assert!(has_reference_probe_edit(&RgbaImage::from_pixel(8, 8, image::Rgba([36, 88, 212, 255]))));
    }

    #[test]
    fn generation_action_reference_uses_cyan_cells_keeps_white_fur_and_ignores_alpha_noise() {
        let mut reference = RgbaImage::new(200, 200);
        for y in 80..120 {
            for x in 85..115 { reference.put_pixel(x, y, image::Rgba([255, 255, 255, 255])); }
        }
        reference.put_pixel(0, 0, image::Rgba([80, 90, 100, 7]));
        let bytes = png_bytes(&reference).unwrap();
        let action = decode(&local_reference_png(&bytes, 384, 256, Some(2)).unwrap()).unwrap();
        assert_eq!(action.get_pixel(0, 0).0, [0, 255, 255, 255]);
        assert_eq!(action.get_pixel(192, 0).0, [0, 255, 255, 255]);
        assert_eq!(action.get_pixel(96, 128).0, [255, 255, 255, 255]);
        assert_eq!(action.get_pixel(288, 128).0, [255, 255, 255, 255]);
        // 主体应填满约 90% 格宽；不可见边缘散点不能把参考主体缩小。
        assert!(action.rows().nth(128).unwrap().take(192).filter(|pixel| pixel.0 == [255, 255, 255, 255]).count() > 160);
        assert!(action.pixels().all(|pixel| pixel.0[3] == 255));
        let identity = decode(&local_reference_png(&bytes, 512, 512, None).unwrap()).unwrap();
        assert_eq!(identity.get_pixel(511, 511).0, [255, 255, 255, 255]);
        assert_eq!(decode(&bytes).unwrap(), reference);
    }

    #[test]
    fn generation_local_action_canvas_matches_all_valid_frame_counts() {
        for frames in 1..=8 {
            let (width, height) = local_action_size(frames);
            assert_eq!(width % 64, 0);
            assert_eq!(height % 64, 0);
            assert!(width >= frames * CELL_WIDTH as u32);
            assert!((256..=1536).contains(&width));
        }
        assert!(local_reference_png(&png_bytes(&RgbaImage::new(20, 20)).unwrap(), 384, 256, Some(2)).unwrap_err().contains("没有可见主体"));
    }

    #[test]
    fn generation_field_cas_preserves_other_changes_and_rejects_stale_values() {
        let current = GenerationPreferences { local_model: "new-model".into(), ..GenerationPreferences::default() };
        let result = patch_preferences(current.clone(), GenerationFields { cloud_model: Some("new-cloud".into()), ..Default::default() },
            GenerationFields { cloud_model: Some("".into()), local_model: Some("stale-model".into()), ..Default::default() }).unwrap();
        assert_eq!(result.local_model, "new-model"); assert_eq!(result.cloud_model, "new-cloud");
        assert!(patch_preferences(current, GenerationFields { local_model: Some("overwrite".into()), ..Default::default() },
            GenerationFields { local_model: Some("stale-model".into()), ..Default::default() }).is_err());
    }

    #[test]
    fn generation_credential_rejects_any_configuration_change() {
        let expected = GenerationPreferences::default();
        assert!(check_generation_credential_baseline(&expected, &expected).is_ok());
        let current = GenerationPreferences { cloud_model: "other-model".into(), ..expected.clone() };
        assert!(check_generation_credential_baseline(&current, &expected).is_err());
    }

    #[test]
    fn generation_preferences_are_secret_free_and_only_allow_local_comfy_urls() {
        let input: GenerationPreferences = serde_json::from_value(json!({"provider":"modelscope","api_key":"ignored-private-value","local_url":"http://127.0.0.1:8188","cloud_model":"Qwen/example","cloud_reference_model":"Qwen/example-edit"})).unwrap();
        let saved = serde_json::to_value(validate_preferences(input).unwrap()).unwrap();
        assert!(saved.get("api_key").is_none());
        assert_eq!(saved["cloud_reference_model"], "Qwen/example-edit");
        let invalid = GenerationPreferences { local_url: "http://127.0.0.1.evil.invalid:8188".into(), ..Default::default() };
        assert!(validate_preferences(invalid).is_err());
        let invalid = GenerationPreferences { cloud_model: "model\nname".into(), ..Default::default() };
        assert!(validate_preferences(invalid).is_err());
    }

    fn action(id: &str, frames: u32) -> GenerationTarget {
        GenerationTarget { kind: "action".to_string(), action_id: Some(id.to_string()),
            action_label: Some("轻轻点头".to_string()), frame_count: frames }
    }

    #[test]
    fn chinese_display_name_accepts_ascii_id_but_not_chinese_internal_id() {
        assert!(validate_target(&action("custom:0d0bf379-e058-4ea1-8a29-e9c4b640d05c", 4)).is_ok());
        assert!(validate_target(&action("custom:轻轻点头", 4)).is_err());
        assert!(validate_target(&action("../idle", 4)).is_err());
    }

    #[test]
    fn standard_action_frames_and_custom_bounds_are_checked_before_generation() {
        for (id, frames) in [("idle", 6), ("waving", 4), ("jumping", 5), ("running-left", 8), ("chase-butterfly", 8)] {
            assert!(validate_target(&action(id, frames)).is_ok(), "{id}");
            assert!(validate_target(&action(id, 1)).is_err(), "{id}");
        }
        for frames in [0, 9] { assert!(validate_target(&action("custom:qa", frames)).is_err()); }
        for frames in [1, 8] { assert!(validate_target(&action("custom:qa", frames)).is_ok()); }
        let mut target = action("custom:qa", 4);
        target.action_label = Some("\n".to_string());
        assert!(validate_target(&target).is_err());
    }

    #[test]
    fn identity_target_cannot_carry_an_action_or_multiple_frames() {
        let mut target = GenerationTarget { kind: "identity".to_string(), action_id: None,
            action_label: None, frame_count: 1 };
        assert!(validate_target(&target).is_ok());
        target.action_id = Some("idle".to_string());
        assert!(validate_target(&target).is_err());
        target.action_id = None;
        target.frame_count = 6;
        assert!(validate_target(&target).is_err());
    }

    #[test]
    fn recommended_grid_eliminates_extreme_aspect_ratios_and_supports_custom_workflow() {
        for frames in 1..=8 {
            let (cols, rows, w, h) = recommended_action_layout(frames);
            assert!(cols * rows >= frames);
            let cell_w = w as f64 / cols as f64;
            let cell_h = h as f64 / rows as f64;
            let ratio = (cell_w / cell_h).max(cell_h / cell_w);
            assert!(ratio <= 1.25, "frame {frames} cell ratio too extreme: {ratio}");
        }
        let mut wf = json!({
            "1": {"inputs": {"text": "{{PROMPT}}", "neg": "{{NEGATIVE_PROMPT}}", "seed": "{{SEED}}", "steps": "{{STEPS}}", "cfg": "{{CFG}}", "denoise": "{{DENOISE}}", "img": "{{REFERENCE_IMAGE}}"}}
        });
        inject_custom_workflow_placeholders(&mut wf, "cute dog", "blurry", 42, 24, 6.5, 0.55, 1024, 1024, "flux.safetensors", "ref.png");
        assert_eq!(wf["1"]["inputs"]["text"], "cute dog");
        assert_eq!(wf["1"]["inputs"]["seed"], 42);
        assert_eq!(wf["1"]["inputs"]["cfg"], 6.5);
        assert_eq!(wf["1"]["inputs"]["img"], "ref.png");

        let prefs = GenerationPreferences {
            provider: "openai_compatible".into(),
            cloud_base_url: "https://api.example.com/v1/".into(),
            ..Default::default()
        };
        let validated = validate_preferences(prefs).unwrap();
        assert_eq!(validated.cloud_base_url, "https://api.example.com/v1");
        assert!(is_external_provider("openai_compatible"));
        assert!(is_external_provider("gemini"));
    }
}
