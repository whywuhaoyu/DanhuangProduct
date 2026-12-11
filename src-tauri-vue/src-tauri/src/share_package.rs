//! 本机 Windows 便携包：仅重建允许分享的字段，冻结源文件并核对两次确认。
use crate::{commands::AppState, models::{CommandError, PetEntryFile}, runtime::{atlas_action, validate_pet_id, RuntimeStore}};
use rfd::FileDialog;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::{HashMap, HashSet}, fs::{File, OpenOptions}, io::{Cursor, Read, Write}, path::{Path, PathBuf}, sync::{Mutex, OnceLock}, time::{Duration, Instant}};
use tauri::{AppHandle, State};
use uuid::Uuid;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

type Result<T> = std::result::Result<T, CommandError>;
const MAX_BYTES: u64 = 250 * 1024 * 1024;
const MAX_ENTRIES: usize = 2048;
pub(crate) const TTL: u64 = 600;
const EXE_NAME: &str = "app/danhuang-desktop-pet-tauri-vue.exe";

#[derive(Clone, Deserialize)]
pub struct SharePetSelection { pub pet_id: String, pub include_identity: bool }
#[derive(Serialize)]
pub struct SharePetOption { pet_id: String, display_name: String, status: String, action_count: usize, has_identity: bool, selectable: bool, reason: String }
#[derive(Serialize)]
pub struct SharePackageOptions { supported: bool, unavailable_reason: String, version: String, architecture: String, pets: Vec<SharePetOption> }
#[derive(Clone, Serialize)]
pub struct SharePetPreview { pub(crate) display_name: String, pub(crate) action_count: usize, pub(crate) includes_identity: bool }
#[derive(Serialize)]
pub struct SharePackagePreview { token: String, version: String, architecture: String, pet_count: usize, identity_count: usize, asset_count: usize, uncompressed_bytes: u64, pets: Vec<SharePetPreview>, warnings: Vec<String>, expires_seconds: u64 }
#[derive(Serialize, Default)]
pub struct SharePackageResult { pub(crate) saved: bool, pub(crate) file_name: Option<String>, pub(crate) byte_count: Option<u64>, pub(crate) sha256: Option<String>, pub(crate) pet_count: Option<usize> }
#[derive(Clone)]
pub(crate) struct Source { path: PathBuf, pub(crate) output: String, hash: String, pub(crate) size: u64 }
pub(crate) struct Plan { pub(crate) family: Value, pub(crate) sources: Vec<Source>, pub(crate) pets: Vec<SharePetPreview>, metadata_hash: String }
pub(crate) struct Ticket { root: PathBuf, selection: Vec<SharePetSelection>, plan: Plan, expires: Instant, approvals: u8 }
static TICKETS: OnceLock<Mutex<HashMap<String, Ticket>>> = OnceLock::new();
fn tickets() -> &'static Mutex<HashMap<String, Ticket>> { TICKETS.get_or_init(|| Mutex::new(HashMap::new())) }
pub(crate) fn sha(bytes: &[u8]) -> String { format!("{:x}", Sha256::digest(bytes)) }
pub(crate) fn root(store: &RuntimeStore) -> std::result::Result<PathBuf, String> { store.root().canonicalize().map_err(|_| "运行目录无法核对".into()) }
fn require_supported() -> std::result::Result<(), String> {
    if !cfg!(target_os = "windows") { return Err("此入口仅支持制作 Windows 便携包".into()); }
    if cfg!(debug_assertions) { return Err("请在正式构建的 Windows 程序中制作便携包，开发模式不导出程序".into()); }
    Ok(())
}
fn open_readonly(path: &Path) -> std::result::Result<File, String> {
    let mut options = OpenOptions::new(); options.read(true);
    #[cfg(windows)] { use std::os::windows::fs::OpenOptionsExt; options.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ); }
    options.open(path).map_err(|_| "待分享文件不可读取，请关闭占用后重新预览".into())
}
fn read_bounded(path: &Path) -> std::result::Result<Vec<u8>, String> {
    let file = open_readonly(path)?;
    if !file.metadata().map_err(|_| "待分享文件无法核对")?.is_file() { return Err("待分享素材必须是普通文件".into()); }
    let mut bytes = Vec::new(); file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|_| "待分享文件读取未完成")?;
    if bytes.len() as u64 > MAX_BYTES { return Err("所选文件超过便携包的 250 MiB 大小上限".into()); }
    Ok(bytes)
}
fn source_path(base: &Path, relative: &str) -> std::result::Result<PathBuf, String> {
    let normalized = relative.replace('\\', "/");
    if normalized.is_empty() || normalized.contains(':') || Path::new(&normalized).is_absolute() || normalized.split('/').any(|part| part.is_empty() || part == "." || part == "..") { return Err("所选素材不是有效的运行目录内相对路径".into()); }
    let path = base.join(normalized).canonicalize().map_err(|_| "所选宠物有素材缺失，请先在资料中修复")?;
    if !path.starts_with(base) || !path.is_file() { return Err("不允许分享运行目录之外的素材".into()); }
    Ok(path)
}
fn image_source(base: &Path, relative: &str, output_stem: &str, identity: bool) -> std::result::Result<(Source, u32, u32), String> {
    let path = source_path(base, relative)?;
    let ext = path.extension().and_then(|v| v.to_str()).unwrap_or("").to_ascii_lowercase();
    if !matches!(ext.as_str(), "png" | "webp") && !(identity && matches!(ext.as_str(), "jpg" | "jpeg")) { return Err("动作素材只能为 PNG/WebP，主图可为 PNG/WebP/JPG/JPEG".into()); }
    let bytes = read_bounded(&path)?;
    let format = image::guess_format(&bytes).map_err(|_| "所选素材无法识别为图片")?;
    if !matches!(format, image::ImageFormat::Png | image::ImageFormat::WebP) && !(identity && format == image::ImageFormat::Jpeg) { return Err("所选素材内容与支持的图片格式不符".into()); }
    let reader = image::ImageReader::with_format(Cursor::new(&bytes), format);
    let (width, height) = reader.into_dimensions().map_err(|_| "所选素材尺寸无法读取")?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 20_000_000 { return Err("所选素材尺寸无效或超过 2000 万像素".into()); }
    image::load_from_memory_with_format(&bytes, format).map_err(|_| "所选素材内容损坏，无法制作便携包")?;
    let actual_ext = match format { image::ImageFormat::Png => "png", image::ImageFormat::WebP => "webp", _ => "jpg" };
    Ok((Source { path, output: format!("{output_stem}.{actual_ext}"), hash: sha(&bytes), size: bytes.len() as u64 }, width, height))
}
fn public_pet(pet: &PetEntryFile, output_id: &str, atlas: &str, identity: &str, extensions: Vec<Value>) -> Value {
    // 名称和动作标签在预览中明确展示；不传播自由描述、旧 notes、角色或原目录名。
    json!({"id":output_id,"display_name":pet.display_name,"status":"ready","spritesheet":atlas,"identity_image":identity,
        "action_pack_level":if pet.id == "danhuang" || pet.action_pack_level == "full" { "full" } else { "basic" },
        "description":"","reference_images":[],"supported_actions":pet.supported_actions,"extension_assets":extensions})
}
fn safe_public_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
        && !value.contains('\\') && !value.contains('/') && !value.contains(":/")
}
// 两种本地准备包使用同一份素材白名单，Mac 准备不附带 Windows 程序。
pub(crate) fn build_runtime_plan(store: &RuntimeStore, selected: &[SharePetSelection]) -> std::result::Result<Plan, String> {
    if selected.is_empty() { return Err("请至少选择一只已完成的宠物".into()); }
    let base = root(store)?; let family = store.family()?; let mut seen = HashSet::new();
    let mut sources = Vec::new(); let mut public = Vec::new(); let mut preview = Vec::new(); let mut metadata = Vec::new();
    for (index, selection) in selected.iter().enumerate() {
        validate_pet_id(&selection.pet_id)?;
        if !seen.insert(&selection.pet_id) { return Err("不能重复选择同一只宠物".into()); }
        let pet = family.pets.iter().find(|pet| pet.id == selection.pet_id).ok_or("所选宠物已不存在，请重新选择")?;
        if pet.status != "ready" { return Err("只能分享基础动作已完成的宠物".into()); }
        if !safe_public_text(&pet.display_name, 120) { return Err("请先设置有效宠物名称，名称不能包含目录路径或控制字符".into()); }
        let out_id = format!("pet-{:03}", index + 1); let prefix = format!("runtime/family/{out_id}");
        let (atlas, width, height) = image_source(&base, &pet.spritesheet, &format!("{prefix}/atlas"), false)?;
        let rows = if pet.id == "danhuang" || pet.action_pack_level == "full" { 19 } else { 9 };
        if width != 1536 || height != rows * 208 { return Err("原图集尺寸与当前动作规格不一致，请先检查资料与动作".into()); }
        let atlas_path = atlas.output.trim_start_matches("runtime/").to_string(); sources.push(atlas);
        let mut action_ids = HashSet::new(); let mut extensions = Vec::new();
        for (extension_index, extension) in pet.extension_assets.iter().enumerate() {
            if !pet.supported_actions.contains(&extension.id) { continue; }
            if !safe_public_text(&extension.id, 160) || (!extension.label.is_empty() && !safe_public_text(&extension.label, 120)) { return Err("动作名称或标识包含无效字符，请先检查动作资料".into()); }
            if !action_ids.insert(extension.id.clone()) || extension.frames == 0 || extension.frames > 8 { return Err("登记动作重复或帧数无效，请先检查动作资料".into()); }
            let (source, w, h) = image_source(&base, &extension.strip, &format!("{prefix}/action-{:03}", extension_index + 1), false)?;
            if w != extension.frames as u32 * 192 || h != 208 { return Err("登记动作条尺寸与帧数不一致，请先检查动作资料".into()); }
            // 保留登记的原时序；播放器沿用原有归一规则，打包不重绘或重排帧。
            extensions.push(json!({"id":extension.id,"label":extension.label,"strip":source.output.trim_start_matches("runtime/"),"frames":extension.frames,"durations":extension.durations}));
            sources.push(source);
        }
        let mut supported = HashSet::new();
        for action in &pet.supported_actions {
            if !supported.insert(action) { return Err("宠物动作清单有重复项，请先整理".into()); }
            if !action_ids.contains(action) && atlas_action(action).is_none_or(|(row, _)| row >= rows as usize) { return Err("宠物包含无法播放的登记动作，请先检查资料".into()); }
        }
        for required in ["idle", "running-right", "running-left", "waving", "jumping"] {
            if !supported.contains(&required.to_string()) { return Err("所选宠物缺少五个基础动作，不能制作便携包".into()); }
        }
        let identity = if selection.include_identity {
            let (source, _, _) = image_source(&base, &pet.identity_image, &format!("{prefix}/identity"), true)?;
            let path = source.output.trim_start_matches("runtime/").to_string(); sources.push(source); path
        } else { String::new() };
        let value = public_pet(pet, &out_id, &atlas_path, &identity, extensions);
        metadata.push(json!({"source_pet_id":pet.id,"public":value,"spritesheet":pet.spritesheet,"identity":if selection.include_identity { &pet.identity_image } else { "" },"extensions":pet.extension_assets.iter().filter(|asset|pet.supported_actions.contains(&asset.id)).map(|asset|json!({"id":asset.id,"strip":asset.strip})).collect::<Vec<_>>()}));
        preview.push(SharePetPreview { display_name: pet.display_name.clone(), action_count: pet.supported_actions.len(), includes_identity: selection.include_identity }); public.push(value);
    }
    if sources.len() + 6 > MAX_ENTRIES || sources.iter().map(|s|s.size).sum::<u64>() > MAX_BYTES { return Err("所选素材超过便携包的 250 MiB 或 2048 文件上限，请减少所选宠物".into()); }
    Ok(Plan { family:json!({"current_pet_id":"pet-001","pets":public}), sources, pets:preview, metadata_hash:sha(&serde_json::to_vec(&metadata).map_err(|_| "宠物资料无法核对")?) })
}
fn build_plan(store: &RuntimeStore, selected: &[SharePetSelection], executable: &Path) -> std::result::Result<Plan, String> {
    let mut plan = build_runtime_plan(store, selected)?;
    let executable = executable.canonicalize().map_err(|_| "当前程序文件不可读取")?;
    let bytes = read_bounded(&executable)?;
    if !bytes.starts_with(b"MZ") { return Err("当前程序不是有效的 Windows 可执行文件".into()); }
    plan.sources.push(Source { path: executable, output: EXE_NAME.into(), hash: sha(&bytes), size: bytes.len() as u64 });
    if plan.sources.len() + 6 > MAX_ENTRIES || plan.sources.iter().map(|s|s.size).sum::<u64>() > MAX_BYTES { return Err("所选素材超过便携包的 250 MiB 或 2048 文件上限，请减少所选宠物".into()); }
    Ok(plan)
}
fn same_plan(previous: &Plan, current: &Plan) -> bool {
    previous.metadata_hash == current.metadata_hash && previous.sources.len() == current.sources.len() && previous.sources.iter().zip(&current.sources).all(|(a,b)| a.path == b.path && a.output == b.output && a.hash == b.hash && a.size == b.size)
}
pub(crate) fn safe_settings() -> Value { json!({"current_pet_id":"pet-001","scale":0.46,"opacity":1.0,"animation_speed":0.5,"always_on_top":true,"keep_on_screen":true,"lock_size_across_monitors":true,"talk_enabled":false,"roam_enabled":false,"roam_units_version":2,"roam_speed":115.0,"roam_distance":0.55,"roam_distance_unit":"screen_fraction","ai_enabled":false,"ai_fallback_enabled":true,"panel_theme":"clear","panel_navigation":"top","panel_pinned":false,"panel_advanced":false,"quick_menu_actions":[]}) }
pub(crate) fn approve(ticket: &mut Ticket, base: &Path, step: u8) -> std::result::Result<(), String> {
    if ticket.expires <= Instant::now() || ticket.root != base { return Err("预览已过期或运行目录已变化，请重新选择".into()); }
    if !(1..=2).contains(&step) || ticket.approvals + 1 != step { return Err("请按顺序完成两次范围确认".into()); }
    ticket.approvals = step; Ok(())
}

impl Ticket {
    pub(crate) fn new(store: &RuntimeStore, selection: Vec<SharePetSelection>, plan: Plan) -> std::result::Result<Self, String> {
        Ok(Self { root:root(store)?, selection, plan, expires:Instant::now()+Duration::from_secs(TTL), approvals:0 })
    }
    pub(crate) fn is_live(&self) -> bool { self.expires > Instant::now() }
    pub(crate) fn runtime_root(&self) -> &Path { &self.root }
    pub(crate) fn selection(&self) -> &[SharePetSelection] { &self.selection }
    pub(crate) fn check(&self, store: &RuntimeStore) -> std::result::Result<(), String> {
        if self.approvals != 2 || !self.is_live() || self.root != root(store)? { return Err("请重新预览并完成两次确认".into()); }
        Ok(())
    }
    // 调用方持同一运行目录的 IO 锁；保存框返回后必须再次核对票据和每个源文件。
    pub(crate) fn read_frozen_sources(&self, store: &RuntimeStore, current: &Plan) -> std::result::Result<Vec<Vec<u8>>, String> {
        self.check(store)?;
        if !same_plan(&self.plan, current) { return Err("宠物资料或素材在预览后已变化，请重新核对范围".into()); }
        current.sources.iter().map(|source| { let bytes=read_bounded(&source.path)?; if sha(&bytes) != source.hash { return Err("源文件在读取时已变化，请重新预览".into()); } Ok(bytes) }).collect()
    }
}

pub(crate) fn pet_options(store: &RuntimeStore) -> std::result::Result<Vec<SharePetOption>, String> {
    Ok(store.family()?.pets.into_iter().map(|pet| { let selectable = pet.status == "ready" && !pet.spritesheet.is_empty(); SharePetOption {pet_id:pet.id, display_name:pet.display_name, status:pet.status, action_count:pet.supported_actions.len(), has_identity:!pet.identity_image.is_empty(), selectable, reason:if selectable { String::new() } else { "基础动作未完成".into() }} }).collect())
}

#[tauri::command]
pub fn get_share_package_options(app: AppHandle, state: State<'_, AppState>) -> Result<SharePackageOptions> {
    let _guard = state.lock_io("分享资料读取锁不可用")?; let store = RuntimeStore::locate(&app)?;
    let unavailable_reason = require_supported().err().unwrap_or_default();
    let pets = pet_options(&store)?;
    Ok(SharePackageOptions { supported:unavailable_reason.is_empty(), unavailable_reason, version:env!("CARGO_PKG_VERSION").into(), architecture:std::env::consts::ARCH.into(), pets })
}
#[tauri::command]
pub async fn prepare_share_package(app: AppHandle, state: State<'_, AppState>, pets: Vec<SharePetSelection>) -> Result<SharePackagePreview> {
    require_supported()?; let lock = state.io_lock_handle();
    tauri::async_runtime::spawn_blocking(move || prepare_locked(&app, &lock, pets)).await.map_err(|_| CommandError::from("分享预览任务未完成"))?
}
fn prepare_locked(app: &AppHandle, lock: &Mutex<()>, pets: Vec<SharePetSelection>) -> Result<SharePackagePreview> {
    let _guard = lock.lock().map_err(|_| "分享资料读取锁不可用")?; let store = RuntimeStore::locate(app)?;
    let plan = build_plan(&store, &pets, &std::env::current_exe().map_err(|_| "当前程序不可读取")?)?;
    let token = Uuid::new_v4().simple().to_string();
    let preview = SharePackagePreview { token:token.clone(), version:env!("CARGO_PKG_VERSION").into(), architecture:std::env::consts::ARCH.into(), pet_count:plan.pets.len(), identity_count:plan.pets.iter().filter(|p|p.includes_identity).count(), asset_count:plan.sources.len()-1, uncompressed_bytes:plan.sources.iter().map(|s|s.size).sum(), pets:plan.pets.clone(), warnings:vec!["便携包只保存到本机，不会自动上传。接收方须已安装 WebView2 Runtime。".into(), "包含宠物名称和动作标签；主图仅按勾选项包含。请核对名称与素材是否适合分享。".into(), "聊天、故事、参考照片、角色、陪伴、提醒、凭据、日志和本机目录均不包含；接收方从全新记录开始。".into(), "AI 默认关闭且不复制服务配置；同一 Windows 账号日后主动启用同服务时，可能识别系统中已有密钥。运行目录不隔离系统凭据库。".into()], expires_seconds:TTL };
    let mut pending = tickets().lock().map_err(|_| "分享确认锁不可用")?; pending.retain(|_,t|t.expires > Instant::now());
    if pending.len() >= 8 { return Err("待确认便携包过多，请关闭已有预览后再试".into()); }
    pending.insert(token, Ticket::new(&store, pets, plan)?); Ok(preview)
}
#[tauri::command]
pub fn confirm_share_package(app: AppHandle, state: State<'_, AppState>, token: String, step: u8) -> Result<()> {
    let _guard = state.lock_io("分享确认锁不可用")?; let store = RuntimeStore::locate(&app)?; let base = root(&store)?;
    let mut pending = tickets().lock().map_err(|_| "分享确认锁不可用")?;
    let ticket = pending.get_mut(&token).ok_or("分享预览已失效，请重新选择")?;
    if let Err(error) = approve(ticket, &base, step) { pending.remove(&token); return Err(error.into()); } Ok(())
}
#[tauri::command]
pub fn cancel_share_package(token: String) -> Result<()> { tickets().lock().map_err(|_| "分享确认锁不可用")?.remove(&token); Ok(()) }

const LAUNCH_PS1: &str = r#"$ErrorActionPreference = 'Stop'
try {
    $packageRoot = $PSScriptRoot
    $program = Join-Path $packageRoot 'app\danhuang-desktop-pet-tauri-vue.exe'
    $runtime = Join-Path $packageRoot 'runtime'
    if (!(Test-Path -LiteralPath $program -PathType Leaf) -or !(Test-Path -LiteralPath (Join-Path $runtime 'pet-family.json') -PathType Leaf)) { throw 'Extract the entire ZIP before starting.' }
    $env:DANHUANG_RUNTIME_DIR = $runtime
    $env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $packageRoot 'webview'
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $null
    Start-Process -FilePath $program -WorkingDirectory $packageRoot -WindowStyle Hidden
} catch {
    Add-Type -AssemblyName PresentationFramework
    [System.Windows.MessageBox]::Show('Unable to start. Extract the entire ZIP to a writable folder and install Microsoft Edge WebView2 Runtime. See the included guide.', 'Danhuang portable package') | Out-Null
}
"#;
const LAUNCH_CMD: &str = "@echo off\r\npowershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"%~dp0Start-Danhuang.ps1\"\r\n";
fn archive(plan: &Plan, source_bytes: Vec<Vec<u8>>) -> std::result::Result<Vec<u8>, String> {
    if source_bytes.len() != plan.sources.len() { return Err("便携包源文件数量变化，请重新预览".into()); }
    let mut entries: Vec<(String, Vec<u8>)> = plan.sources.iter().zip(source_bytes).map(|(s,b)|(s.output.clone(),b)).collect();
    let json_bytes = |value:&Value| serde_json::to_vec_pretty(value).map_err(|_| "便携包资料无法编码".to_string());
    entries.push(("runtime/pet-family.json".into(), json_bytes(&plan.family)?)); entries.push(("runtime/desktop-pet-settings.json".into(), json_bytes(&safe_settings())?));
    entries.push(("Start-Danhuang.ps1".into(), LAUNCH_PS1.as_bytes().to_vec())); entries.push(("Start-Danhuang.cmd".into(), LAUNCH_CMD.as_bytes().to_vec()));
    let manifest = json!({"format_version":1,"kind":"danhuang-windows-portable","app_version":env!("CARGO_PKG_VERSION"),"architecture":std::env::consts::ARCH,"webview2_required":true,"pets":plan.pets,"files":entries.iter().map(|(name,bytes)|json!({"path":name,"bytes":bytes.len(),"sha256":sha(bytes)})).collect::<Vec<_>>()});
    entries.push(("package-manifest.json".into(), json_bytes(&manifest)?));
    entries.push(("使用说明.md".into(), format!("# 蛋黄 Windows 便携包\n\n版本 {}，架构 {}。这是便携程序包，不是安装包。\n\n1. 将整个 ZIP 解压到可写的独立目录，不能直接在 ZIP 内运行。\n2. 接收方需已安装 Microsoft Edge WebView2 Runtime。官方说明：https://learn.microsoft.com/microsoft-edge/webview2/concepts/distribution\n3. 双击 Start-Danhuang.cmd。请一直通过此入口启动；直接运行 app 下 EXE 不会设置本包的隔离运行目录。\n4. 本包的后续个人记录保存在 runtime，网页缓存保存在 webview。不会结束或覆盖其他正在运行的桌宠实例。\n5. 正常退出请右键桌宠选择“退出桌宠”，或使用系统托盘的退出菜单；主面板关闭按钮仅隐藏面板。\n\n本包只含所选宠物名称、动作标签、原动作图集和登记动作条；主图仅按制作时的明确勾选包含。动作图片未经重绘或缩放。分类与自由描述不复制，聊天、故事、参考照片、角色、成长、提醒、凭据、日志和来源电脑目录均未复制。接收方从全新记录开始，主动聊天、漫游和 AI 默认关闭，可自行开启。请勿把接收后的 runtime 当作干净分享包继续传播。\n\n本包不复制 AI 服务配置或密钥。系统凭据库按 Windows 账号共享：日后主动启用相同服务时，可能识别该账号已有的接口密钥；独立运行目录不等于系统凭据隔离。\n\npackage-manifest.json 提供程序和运行素材的 SHA-256 清单。此包不会自动上传素材，不内置 AI 引擎或模型。\n",env!("CARGO_PKG_VERSION"),std::env::consts::ARCH).into_bytes()));
    let mut zip = ZipWriter::new(Cursor::new(Vec::new())); let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, bytes) in entries { zip.start_file(name, options).map_err(|_| "便携包压缩未完成")?; zip.write_all(&bytes).map_err(|_| "便携包压缩未完成")?; }
    Ok(zip.finish().map_err(|_| "便携包压缩未完成")?.into_inner())
}
#[tauri::command]
pub async fn export_share_package(app: AppHandle, state: State<'_, AppState>, token: String) -> Result<SharePackageResult> {
    require_supported()?;
    let ticket = { let _guard = state.lock_io("分享确认锁不可用")?; let store = RuntimeStore::locate(&app)?;
        let ticket = tickets().lock().map_err(|_| "分享确认锁不可用")?.remove(&token).ok_or("分享预览已失效，请重新选择")?;
        ticket.check(&store)?; ticket };
    let lock = state.io_lock_handle();
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = FileDialog::new().set_file_name(format!("Danhuang-Windows-Portable-{}.zip",chrono::Local::now().format("%Y%m%d-%H%M%S"))).add_filter("Windows 便携包 ZIP", &["zip"]).save_file() else { return Ok::<_,String>(SharePackageResult::default()); };
        let parent = path.parent().ok_or("保存目录不可用")?.canonicalize().map_err(|_| "保存目录不可用")?;
        if parent.starts_with(&ticket.root) || path.extension().and_then(|v|v.to_str()).is_none_or(|v| !v.eq_ignore_ascii_case("zip")) { return Err("请在运行目录之外选择一个新的 ZIP 文件名".into()); }
        let (plan, bytes) = { let _guard = lock.lock().map_err(|_| "分享资料读取锁不可用")?; let store = RuntimeStore::locate(&app)?;
            if root(&store)? != ticket.root || ticket.expires <= Instant::now() { return Err("运行目录已变化或预览已过期，请重新确认".into()); }
            let current = build_plan(&store, &ticket.selection, &std::env::current_exe().map_err(|_| "当前程序不可读取")?)?;
            let bytes = ticket.read_frozen_sources(&store, &current)?; (current,bytes) };
        let pet_count = plan.pets.len(); let bytes = archive(&plan,bytes)?; let hash = sha(&bytes); let byte_count = bytes.len() as u64;
        // create_new 防止保存对话框之后覆盖既有文件；取消和预检失败完全不创建产物。
        let destination = parent.join(path.file_name().ok_or("保存文件名不可用")?);
        let mut output = OpenOptions::new().write(true).create_new(true).open(&destination).map_err(|_| "无法创建新 ZIP；请使用尚不存在的文件名并确认目录可写")?;
        output.write_all(&bytes).and_then(|_|output.sync_all()).map_err(|_| "便携包未能完整保存，请勿分发该不完整文件；重新选择新文件名再试")?;
        Ok(SharePackageResult { saved:true, file_name:path.file_name().map(|n|n.to_string_lossy().into_owned()), byte_count:Some(byte_count), sha256:Some(hash), pet_count:Some(pet_count) })
    }).await.map_err(|_| "便携包制作任务未完成")??)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn fixture() -> (RuntimeStore, PathBuf, Vec<SharePetSelection>) {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/share-package-tests").join(Uuid::new_v4().to_string());
        fs::create_dir_all(base.join("family/private-source")).unwrap();
        image::RgbaImage::from_pixel(1536, 1872, image::Rgba([19,31,41,255])).save(base.join("family/private-source/atlas.png")).unwrap();
        image::RgbaImage::from_pixel(48, 48, image::Rgba([20,40,60,255])).save(base.join("family/private-source/photo.png")).unwrap();
        let exe = base.join("fixture.exe"); fs::write(&exe,b"MZsynthetic unit-test executable; not runnable").unwrap();
        let store = RuntimeStore::for_test(base);
        store.write_value("pet-family.json",&json!({"current_pet_id":"private-id","pets":[{"id":"private-id","display_name":"测试宠物","status":"ready","spritesheet":"family/private-source/atlas.png","identity_image":"family/private-source/photo.png","supported_actions":["idle","running-right","running-left","waving","jumping"],"description":"PRIVATE_DESCRIPTION","notes":"PRIVATE_NOTES","secret_field":"PRIVATE_TOKEN","reference_images":["PRIVATE_REFERENCE"],"category_detail":"PRIVATE_CATEGORY"}]})).unwrap();
        (store,exe,vec![SharePetSelection{pet_id:"private-id".into(),include_identity:false}])
    }
    #[test]
    fn portable_rebuild_excludes_private_fields_and_keeps_original_bytes() {
        let (store,exe,selection)=fixture(); let plan=build_plan(&store,&selection,&exe).unwrap();
        let bytes=plan.sources.iter().map(|source|read_bounded(&source.path).unwrap()).collect();
        let archive_bytes=archive(&plan,bytes).unwrap(); let mut zip=zip::ZipArchive::new(Cursor::new(archive_bytes)).unwrap();
        let mut family=String::new(); zip.by_name("runtime/pet-family.json").unwrap().read_to_string(&mut family).unwrap();
        for forbidden in ["PRIVATE_","private-id","private-source","notes","secret_field","category_detail"] { assert!(!family.contains(forbidden),"{forbidden}"); }
        assert!(!zip.file_names().any(|name|name.contains("identity")));
        let mut original=Vec::new(); zip.by_name("runtime/family/pet-001/atlas.png").unwrap().read_to_end(&mut original).unwrap();
        assert_eq!(original,fs::read(store.root().join("family/private-source/atlas.png")).unwrap());
        let mut settings=String::new(); zip.by_name("runtime/desktop-pet-settings.json").unwrap().read_to_string(&mut settings).unwrap();
        let settings:Value=serde_json::from_str(&settings).unwrap(); assert_eq!(settings["ai_enabled"],false); assert_eq!(settings["talk_enabled"],false); assert_eq!(settings["roam_units_version"],2);
    }
    #[test]
    fn portable_identity_requires_explicit_selection() {
        let (store,exe,mut selection)=fixture(); selection[0].include_identity=true;
        let plan=build_plan(&store,&selection,&exe).unwrap(); assert!(plan.sources.iter().any(|source|source.output.ends_with("identity.png")));
        assert_eq!(plan.family["pets"][0]["reference_images"],json!([])); assert_eq!(plan.pets[0].includes_identity,true);
    }
    #[test]
    fn portable_preserves_full_atlas_and_extension_timing_after_id_remap() {
        let (store,exe,_)=fixture();
        image::RgbaImage::from_pixel(1536,3952,image::Rgba([20,30,40,255])).save(store.root().join("family/private-source/atlas.png")).unwrap();
        image::RgbaImage::from_pixel(384,208,image::Rgba([23,45,67,255])).save(store.root().join("family/private-source/custom.png")).unwrap();
        let mut family=store.read_value("pet-family.json").unwrap();family["pets"][0]["id"]=json!("danhuang");family["pets"][0]["supported_actions"].as_array_mut().unwrap().push(json!("custom:wave"));
        family["pets"][0]["extension_assets"]=json!([{"id":"custom:wave","label":"挥爪","strip":"family/private-source/custom.png","frames":2,"durations":[87,143]}]);store.write_value("pet-family.json",&family).unwrap();
        let plan=build_plan(&store,&[SharePetSelection{pet_id:"danhuang".into(),include_identity:false}],&exe).unwrap();
        assert_eq!(plan.family["pets"][0]["id"],"pet-001");assert_eq!(plan.family["pets"][0]["action_pack_level"],"full");assert_eq!(plan.family["pets"][0]["extension_assets"][0]["durations"],json!([87,143]));
        let source=plan.sources.iter().find(|source|source.output.ends_with("action-001.png")).unwrap();assert_eq!(source.hash,sha(&fs::read(store.root().join("family/private-source/custom.png")).unwrap()));
    }
    #[test]
    fn portable_plan_detects_name_and_program_change() {
        let (store,exe,selection)=fixture(); let first=build_plan(&store,&selection,&exe).unwrap();
        let mut family=store.read_value("pet-family.json").unwrap(); family["pets"][0]["display_name"]=json!("名称已变"); store.write_value("pet-family.json",&family).unwrap();
        let changed=build_plan(&store,&selection,&exe).unwrap(); assert!(!same_plan(&first,&changed));
        fs::write(&exe,b"MZchanged synthetic executable").unwrap(); assert!(!same_plan(&changed,&build_plan(&store,&selection,&exe).unwrap()));
    }
    #[test]
    fn portable_approval_requires_order_root_and_expiry() {
        let (store,exe,selection)=fixture(); let base=root(&store).unwrap();
        let mut ticket=Ticket{root:base.clone(),plan:build_plan(&store,&selection,&exe).unwrap(),selection,approvals:0,expires:Instant::now()+Duration::from_secs(60)};
        assert!(approve(&mut ticket,&base,2).is_err()); assert_eq!(ticket.approvals,0);
        assert!(approve(&mut ticket,&base.join("another"),1).is_err());
        approve(&mut ticket,&base,1).unwrap(); assert!(approve(&mut ticket,&base,1).is_err()); approve(&mut ticket,&base,2).unwrap();
        ticket.expires=Instant::now(); assert!(approve(&mut ticket,&base,2).is_err());
    }
    #[test]
    fn portable_rejects_paths_drafts_and_incomplete_actions() {
        let (store,exe,selection)=fixture(); let base=root(&store).unwrap();
        for path in ["../outside.png","C:\\private.png","family//atlas.png","/outside.png"] { assert!(source_path(&base,path).is_err()); }
        let mut family=store.read_value("pet-family.json").unwrap(); family["pets"][0]["status"]=json!("draft"); store.write_value("pet-family.json",&family).unwrap(); assert!(build_plan(&store,&selection,&exe).is_err());
        family["pets"][0]["status"]=json!("ready"); family["pets"][0]["supported_actions"]=json!(["idle"]); store.write_value("pet-family.json",&family).unwrap(); assert!(build_plan(&store,&selection,&exe).is_err());
    }
    #[test]
    fn portable_launcher_isolates_runtime_and_never_kills_or_uploads() {
        assert!(LAUNCH_PS1.contains("DANHUANG_RUNTIME_DIR")); assert!(LAUNCH_PS1.contains("WEBVIEW2_USER_DATA_FOLDER")); assert!(LAUNCH_PS1.contains("-WindowStyle Hidden"));
        for prohibited in ["Stop-Process","taskkill","Invoke-WebRequest","Remove-Item","Set-ExecutionPolicy"] { assert!(!LAUNCH_PS1.contains(prohibited)); }
        assert!(LAUNCH_PS1.is_ascii()); assert!(LAUNCH_CMD.is_ascii());
    }
}
