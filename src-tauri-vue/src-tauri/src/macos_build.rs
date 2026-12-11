//! Mac 本地构建准备：复用分享素材白名单，不接触凭据，不调用远端服务。
use crate::{commands::AppState, models::CommandError, runtime::RuntimeStore, share_package::{self, Plan, SharePackageResult, SharePetOption, SharePetPreview, SharePetSelection, Ticket}};
use rfd::FileDialog;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::HashMap, fs::{self, OpenOptions}, io::{Cursor, Write}, path::PathBuf, sync::{Mutex, OnceLock}};
use tauri::{AppHandle, State};
use uuid::Uuid;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

type Result<T> = std::result::Result<T, CommandError>;
const CONFIG_FILE: &str = "macos-build-settings.json";
const CONFIG_LIMIT: u64 = 16 * 1024;
const PROJECT_PATH: &str = "src-tauri-vue";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MacBuildConfig {
    repository: String,
    source_ref: String,
    workflow_file: String,
    architecture: String,
    secret_name: String,
}
impl Default for MacBuildConfig {
    fn default() -> Self { Self { repository:String::new(), source_ref:"main".into(), workflow_file:"build-macos-app.yml".into(), architecture:"aarch64".into(), secret_name:String::new() } }
}
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct SavedConfig { revision: String, config: MacBuildConfig }
impl Default for SavedConfig {
    fn default() -> Self { Self { revision:String::new(), config:MacBuildConfig::default() } }
}
#[derive(Serialize)]
pub struct MacBuildOptions { supported: bool, unavailable_reason: String, config: MacBuildConfig, has_saved: bool, pets: Vec<SharePetOption>, version: String, verification: String, project_path: String }
#[derive(Serialize)]
pub struct MacBuildPreview { token: String, config: MacBuildConfig, pet_count: usize, identity_count: usize, asset_count: usize, uncompressed_bytes: u64, pets: Vec<SharePetPreview>, output_files: Vec<String>, warnings: Vec<String>, expires_seconds: u64 }
struct MacTicket { material: Ticket, saved: SavedConfig }
static TICKETS: OnceLock<Mutex<HashMap<String, MacTicket>>> = OnceLock::new();
fn tickets() -> &'static Mutex<HashMap<String, MacTicket>> { TICKETS.get_or_init(|| Mutex::new(HashMap::new())) }

// 字段会进入 YAML 字面量，因此只接受这些字段各自需要的字符；不接收任意命令。
fn validate_config(mut config: MacBuildConfig, complete: bool) -> std::result::Result<MacBuildConfig, String> {
    config.repository = config.repository.trim().into(); config.source_ref = config.source_ref.trim().into();
    config.workflow_file = config.workflow_file.trim().into(); config.secret_name = config.secret_name.trim().into();
    if complete && (config.repository.is_empty() || config.source_ref.is_empty() || config.workflow_file.is_empty()) { return Err("请填写源码仓库、源码引用和 Workflow 文件名，再保存到本机".into()); }
    if !config.repository.is_empty() {
        let parts: Vec<_> = config.repository.split('/').collect();
        if parts.len() != 2 || parts[0].is_empty() || parts[0].len() > 39 || parts[0].starts_with('-') || parts[0].ends_with('-') || !parts[0].bytes().all(|b|b.is_ascii_alphanumeric() || b == b'-') || parts[1].is_empty() || parts[1].len() > 100 || matches!(parts[1], "." | "..") || !parts[1].bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_'|b'.')) { return Err("源码仓库请填写 owner/repo，不要填写网址或本机目录".into()); }
    }
    if !config.source_ref.is_empty() && (config.source_ref.len() > 200 || !config.source_ref.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_'|b'.'|b'/')) || config.source_ref.starts_with(|c: char| matches!(c, '-' | '.' | '/')) || config.source_ref.ends_with(|c: char| matches!(c, '.' | '/')) || config.source_ref.contains("..") || config.source_ref.contains("//") || config.source_ref.split('/').any(|part| part.starts_with('.') || part.ends_with(".lock"))) { return Err("源码引用只能填写有效分支、标签或提交 SHA，不能含脚本或路径跳转".into()); }
    if !config.workflow_file.is_empty() && (config.workflow_file.len() > 100 || !config.workflow_file.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_'|b'.')) || config.workflow_file.starts_with(|c: char| matches!(c, '-' | '.')) || !(config.workflow_file.ends_with(".yml") || config.workflow_file.ends_with(".yaml"))) { return Err("Workflow 请填写 .yml 或 .yaml 文件名，不要填写目录".into()); }
    if !matches!(config.architecture.as_str(), "aarch64" | "x86_64") { return Err("请选择 Apple Silicon 或 Intel 架构".into()); }
    if !config.secret_name.is_empty() && (config.secret_name.len() > 100 || !config.secret_name.bytes().all(|b|b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') || config.secret_name.as_bytes()[0].is_ascii_digit() || config.secret_name.starts_with("GITHUB_") || config.secret_name.starts_with("GHP_") || config.secret_name.starts_with("GHO_") || config.secret_name.starts_with("GHS_")) { return Err("Secret 仅填写大写变量名，可含数字和下划线，不能以数字或 GITHUB_ 开头；不要填写 Token 值".into()); }
    Ok(config)
}

fn config_path(store: &RuntimeStore) -> std::result::Result<PathBuf, String> {
    let base = share_package::root(store)?; let path = base.join(CONFIG_FILE);
    if path.exists() {
        let canonical = path.canonicalize().map_err(|_| "本地构建配置不可读取")?;
        let metadata = fs::metadata(&canonical).map_err(|_| "本地构建配置不可读取")?;
        if !canonical.starts_with(&base) || !metadata.is_file() || metadata.len() > CONFIG_LIMIT { return Err("本地构建配置位置或大小无效，请检查配置文件".into()); }
    }
    Ok(path)
}
fn load_saved(store: &RuntimeStore) -> std::result::Result<SavedConfig, String> {
    let path = config_path(store)?;
    if !path.exists() { return Ok(SavedConfig::default()); }
    let saved: SavedConfig = serde_json::from_slice(&fs::read(path).map_err(|_| "本地构建配置不可读取")?).map_err(|_| "本地构建配置格式无效，请检查配置文件")?;
    if saved.revision.len() > 64 || validate_config(saved.config.clone(), false)? != saved.config { return Err("本地构建配置字段无效，请重新保存".into()); }
    Ok(saved)
}
fn check_config(ticket: &MacTicket, store: &RuntimeStore) -> std::result::Result<(), String> {
    if load_saved(store)? != ticket.saved { return Err("本地构建配置在预览后已变化，请重新核对范围".into()); }
    Ok(())
}

#[tauri::command]
pub fn get_macos_build_options(app: AppHandle, state: State<'_, AppState>) -> Result<MacBuildOptions> {
    let _guard = state.lock_io("Mac 准备配置读取锁不可用")?; let store = RuntimeStore::locate(&app)?;
    let saved = load_saved(&store)?;
    Ok(MacBuildOptions { supported:true, unavailable_reason:String::new(), has_saved:!saved.revision.is_empty(), config:saved.config, pets:share_package::pet_options(&store)?, version:env!("CARGO_PKG_VERSION").into(), verification:"not_checked".into(), project_path:PROJECT_PATH.into() })
}
#[tauri::command]
pub fn save_macos_build_config(app: AppHandle, state: State<'_, AppState>, config: MacBuildConfig) -> Result<MacBuildConfig> {
    let config = validate_config(config, false)?;
    let _guard = state.lock_io("Mac 准备配置保存锁不可用")?; let store = RuntimeStore::locate(&app)?; config_path(&store)?;
    let saved = SavedConfig { revision:Uuid::new_v4().simple().to_string(), config:config.clone() };
    store.write_value(CONFIG_FILE, &serde_json::to_value(saved).map_err(|_| "本地构建配置无法编码")?).map_err(|_| "本地构建配置保存未完成")?;
    Ok(config)
}
#[tauri::command]
pub async fn prepare_macos_build(app: AppHandle, state: State<'_, AppState>, config: MacBuildConfig, pets: Vec<SharePetSelection>) -> Result<MacBuildPreview> {
    let config = validate_config(config, true)?; let lock = state.io_lock_handle();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = lock.lock().map_err(|_| "Mac 准备素材读取锁不可用")?; let store = RuntimeStore::locate(&app)?; let saved = load_saved(&store)?;
        if saved.revision.is_empty() || saved.config != config { return Err(CommandError::from("请先保存当前构建配置，再预览素材范围")); }
        let plan = share_package::build_runtime_plan(&store, &pets)?; let token = Uuid::new_v4().simple().to_string();
        let preview = MacBuildPreview { token:token.clone(), config:config.clone(), pet_count:plan.pets.len(), identity_count:plan.pets.iter().filter(|pet|pet.includes_identity).count(), asset_count:plan.sources.len(), uncompressed_bytes:plan.sources.iter().map(|source|source.size).sum(), pets:plan.pets.clone(), output_files:output_names(&config), warnings:vec!["仅生成本机准备 ZIP；不含 Windows 程序、项目源码或 Mac 程序。".into(), "Workflow 只构建通用 Tauri 应用，宠物 runtime-input.zip 留在本机，不进入源码仓库或构建任务。".into(), "包含宠物名称、动作标签和原动作图片；主图仅按明确勾选包含，图片保留原字节及其原有元数据。".into(), "聊天、故事、参考照片、角色、陪伴、提醒、密钥、日志和本机目录均排除，AI 默认关闭。".into(), "仓库、源码引用、Secret 名称和 Actions 权限均未联网核验。签名、公证及真实 Mac 验收尚未完成。".into()], expires_seconds:share_package::TTL };
        let ticket = MacTicket { material:Ticket::new(&store, pets, plan)?, saved };
        let mut pending = tickets().lock().map_err(|_| "Mac 准备确认锁不可用")?; pending.retain(|_,ticket|ticket.material.is_live());
        if pending.len() >= 8 { return Err(CommandError::from("待确认准备包过多，请关闭已有预览后再试")); }
        pending.insert(token, ticket); Ok(preview)
    }).await.map_err(|_| CommandError::from("Mac 本地准备预览任务未完成"))?
}
#[tauri::command]
pub fn confirm_macos_build(app: AppHandle, state: State<'_, AppState>, token: String, step: u8) -> Result<()> {
    let _guard = state.lock_io("Mac 准备确认锁不可用")?; let store = RuntimeStore::locate(&app)?; let base = share_package::root(&store)?;
    let mut pending = tickets().lock().map_err(|_| "Mac 准备确认锁不可用")?;
    let ticket = pending.get_mut(&token).ok_or("Mac 准备预览已失效，请重新选择")?;
    let result = check_config(ticket, &store).and_then(|_| share_package::approve(&mut ticket.material, &base, step));
    if let Err(reason) = result { pending.remove(&token); return Err(reason.into()); } Ok(())
}
#[tauri::command]
pub fn cancel_macos_build(token: String) -> Result<()> { tickets().lock().map_err(|_| "Mac 准备确认锁不可用")?.remove(&token); Ok(()) }

fn output_names(config: &MacBuildConfig) -> Vec<String> { vec![format!(".github/workflows/{}",config.workflow_file), "README-MACOS-BUILD.md".into(), "build-plan.json".into(), "runtime-input.zip".into(), "manifest.sha256.txt".into()] }
fn target(config: &MacBuildConfig) -> &'static str { if config.architecture == "aarch64" { "aarch64-apple-darwin" } else { "x86_64-apple-darwin" } }

// 此模板只检出用户明确填写的源码；不会引用准备包中的宠物输入文件。
fn workflow(config: &MacBuildConfig) -> String {
    let runner = if config.architecture == "aarch64" { "macos-15" } else { "macos-15-intel" };
    let credential = if config.secret_name.is_empty() { "${{ github.token }}".into() } else { format!("${{{{ secrets.{} }}}}", config.secret_name) };
    let template = r#"name: Build generic Danhuang macOS app
on:
  workflow_dispatch:
permissions:
  contents: read
jobs:
  build:
    runs-on: __RUNNER__
    timeout-minutes: 60
    steps:
      - name: Check out application source only
        uses: actions/checkout@v7
        with:
          repository: '__REPOSITORY__'
          ref: '__REF__'
          token: __CREDENTIAL__
          persist-credentials: false
      - uses: actions/setup-node@v7
        with:
          node-version: '24'
          package-manager-cache: false
      - uses: dtolnay/rust-toolchain@stable
        with:
          targets: __TARGET__
      - name: Install locked frontend dependencies
        working-directory: src-tauri-vue
        run: npm ci
      - name: Build generic app without personal runtime
        working-directory: src-tauri-vue
        run: npm run tauri -- build --target __TARGET__ --bundles app --features tauri/macos-private-api --config '{"app":{"macOSPrivateApi":true}}' -- --locked
      - name: Archive app with executable permissions
        shell: bash
        run: |
          set -euo pipefail
          app_dir='src-tauri-vue/src-tauri/target/__TARGET__/release/bundle/macos'
          test -d "$app_dir/蛋黄桌宠.app"
          mkdir -p macos-output
          tar -czf 'macos-output/Danhuang-macOS-__TARGET__.tar.gz' -C "$app_dir" '蛋黄桌宠.app'
          git rev-parse HEAD > macos-output/source-commit.txt
          printf '%s\n' '__TARGET__' > macos-output/target.txt
          (cd macos-output && shasum -a 256 'Danhuang-macOS-__TARGET__.tar.gz' source-commit.txt target.txt > SHA256SUMS.txt)
      - name: Keep only generic app artifact
        uses: actions/upload-artifact@v7
        with:
          name: Danhuang-macOS-__TARGET__
          path: |
            macos-output/Danhuang-macOS-__TARGET__.tar.gz
            macos-output/source-commit.txt
            macos-output/target.txt
            macos-output/SHA256SUMS.txt
          if-no-files-found: error
          retention-days: 7
"#;
    template.replace("__RUNNER__",runner).replace("__REPOSITORY__",&config.repository).replace("__REF__",&config.source_ref).replace("__CREDENTIAL__",&credential).replace("__TARGET__",target(config))
}
fn json_bytes(value: &Value) -> std::result::Result<Vec<u8>, String> { serde_json::to_vec_pretty(value).map_err(|_| "Mac 准备资料无法编码".into()) }
fn zip_entries(entries: Vec<(String, Vec<u8>)>) -> std::result::Result<Vec<u8>, String> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new())); let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, bytes) in entries { zip.start_file(name,options).map_err(|_| "Mac 准备包压缩未完成")?; zip.write_all(&bytes).map_err(|_| "Mac 准备包压缩未完成")?; }
    Ok(zip.finish().map_err(|_| "Mac 准备包压缩未完成")?.into_inner())
}
fn readme(config: &MacBuildConfig) -> String {
    format!(r#"# Mac 本地构建准备包

这是本地准备文件，不是 Mac 安装包或已构建的程序。没有联网核验、上传、dispatch 或运行构建。模板核对日期：2026-10-31。

## 包内范围

- `.github/workflows/{workflow_file}`：只构建通用 Tauri 应用的 Workflow 模板。
- `runtime-input.zip`：所选宠物的原动作图集、登记动作条、安全默认设置；主图仅按两次确认的勾选范围包含。
- `build-plan.json`：本地配置、素材范围、逐文件摘要；`manifest.sha256.txt` 核对本准备包中的其他文件。
- 不含 Windows EXE、Vue/Rust 源码、Mac 程序。宠物素材是个人本地输入，不能把整个准备 ZIP 上传到源码库、Release 或 Actions。

runtime 输入只重建允许字段，不复制聊天、故事、参考照片、角色、陪伴、提醒、凭据、日志或来源电脑路径。图片保留原字节与原有元数据，包含主图时请自行确认是否适合分享。AI、主动聊天、漫游默认关闭；系统凭据库和继承的环境变量并不按 runtime 目录隔离，日后启用 AI 时可能使用同账号已有配置。不要传播使用后的个人 runtime。

## 还需要真实外部条件

1. 本次填写源码仓库 `{repository}`、引用 `{source_ref}`，二者尚未联网核验。源码必须包含 `src-tauri-vue`、package-lock.json、Cargo.lock、完整图标资源；不要将本机 data-dev、私图或密钥提交到源码库。为可重复构建，建议填写固定提交 SHA。
2. 用户自行检查模板后，将**单独的 Workflow 文件**放到目标 Actions 仓库的默认分支 `.github/workflows/` 下。该文件必须实际存在默认分支且声明 workflow_dispatch；当前应用不会创建仓库或提交文件。
3. 需要 Actions 权限、可用的 `{runner}` runner 和相应额度；是否收费以账号实际额度为准。模板只要求 contents: read，不发布 Release。私有跨仓库检出需要用户在 GitHub 设置有必要读取权限的 Secret，当前 Secret 名称为 `{secret}`，准备包不保存或读取它的值。留空时使用工作流内建 GITHUB_TOKEN，仅保证其自身仓库权限，不保证能读取其他私有仓库。
4. 在 GitHub 手动运行模板。它用 Node.js 24、Rust stable、锁定的 npm/Cargo 依赖构建 `{target}` 的 `.app`，通过 tar 保留可执行权限，上传的 artifact 只含通用程序和来源提交/SHA说明，完全不读取本机 runtime-input.zip。
5. 模板启用本项目透明窗口所需的 macOS private API 构建特性。当前未配置 Developer ID 签名或 Apple 公证，不宣称可正式分发或可通过 Gatekeeper。实际 macOS 窗口透明命中、菜单、数据目录和权限仍需真机验收；Windows 验收不能替代。

## 取得真实 Mac 产物后在本机组合

先下载并核对 artifact 的来源提交、架构和 SHA256SUMS.txt，再在 Mac 上解开 tar.gz；不要在未核对来源的程序上运行个人数据。将本准备包的 runtime-input.zip 解压到新的、可写的本机目录，会得到 runtime 子目录。程序和素材在这一步才在本机组合，宠物输入无需提交到 GitHub。

启动程序时显式设置 DANHUANG_RUNTIME_DIR 为该 runtime 的绝对路径，再运行 `.app/Contents/MacOS/danhuang-desktop-pet-tauri-vue`。直接双击 `.app` 不会自动选择此本地输入目录。这里不提供已经验证的 Mac 启动脚本，也不更改系统安全设置。

正常退出请右键桌宠打开快捷菜单，选择“退出桌宠”，或使用系统托盘的退出菜单。主面板的关闭按钮只隐藏面板。

## 官方依据

- Tauri GitHub 构建：https://v2.tauri.app/distribute/pipelines/github/
- macOS 应用包：https://v2.tauri.app/distribute/macos-application-bundle/
- Actions 手动运行：https://docs.github.com/en/actions/how-tos/manage-workflow-runs/manually-run-a-workflow
- GitHub runner：https://docs.github.com/en/actions/reference/runners/github-hosted-runners
- checkout / setup-node / upload-artifact：https://github.com/actions/checkout 、https://github.com/actions/setup-node 、https://github.com/actions/upload-artifact
"#,workflow_file=config.workflow_file,repository=config.repository,source_ref=config.source_ref,runner=if config.architecture=="aarch64"{"macos-15"}else{"macos-15-intel"},secret=if config.secret_name.is_empty(){"未指定，使用内建 GITHUB_TOKEN"}else{&config.secret_name},target=target(config))
}
fn archive(config: &MacBuildConfig, plan: &Plan, source_bytes: Vec<Vec<u8>>) -> std::result::Result<Vec<u8>, String> {
    if source_bytes.len() != plan.sources.len() { return Err("素材数量已变化，请重新预览".into()); }
    let mut runtime: Vec<(String,Vec<u8>)> = plan.sources.iter().zip(source_bytes).map(|(source,bytes)|(source.output.clone(),bytes)).collect();
    runtime.push(("runtime/pet-family.json".into(),json_bytes(&plan.family)?)); runtime.push(("runtime/desktop-pet-settings.json".into(),json_bytes(&share_package::safe_settings())?));
    let runtime_manifest = json!({"format_version":1,"kind":"danhuang-local-runtime-input","pets":plan.pets,"files":runtime.iter().map(|(name,bytes)|json!({"path":name,"bytes":bytes.len(),"sha256":share_package::sha(bytes)})).collect::<Vec<_>>()});
    runtime.push(("runtime-input-manifest.json".into(),json_bytes(&runtime_manifest)?));
    let mut entries = vec![(format!(".github/workflows/{}",config.workflow_file),workflow(config).into_bytes()),("README-MACOS-BUILD.md".into(),readme(config).into_bytes()),("runtime-input.zip".into(),zip_entries(runtime)?)];
    let build_plan = json!({"format_version":1,"kind":"danhuang-macos-local-preparation","app_version":env!("CARGO_PKG_VERSION"),"config":config,"target":target(config),"project_path":PROJECT_PATH,"verification":"not_checked","macos_program_included":false,"remote_actions_performed":false,"runtime_upload_allowed":false,"runtime":runtime_manifest,"files":entries.iter().map(|(name,bytes)|json!({"path":name,"bytes":bytes.len(),"sha256":share_package::sha(bytes)})).collect::<Vec<_>>()});
    entries.push(("build-plan.json".into(),json_bytes(&build_plan)?));
    let sums = entries.iter().map(|(name,bytes)|format!("{}  {}\n",share_package::sha(bytes),name)).collect::<String>();
    entries.push(("manifest.sha256.txt".into(),sums.into_bytes())); zip_entries(entries)
}

#[tauri::command]
pub async fn export_macos_build(app: AppHandle, state: State<'_, AppState>, token: String) -> Result<SharePackageResult> {
    // 提取即消费；文件框取消、源变化和保存失败都要求重新预览。
    let ticket = { let _guard = state.lock_io("Mac 准备确认锁不可用")?; let store = RuntimeStore::locate(&app)?;
        let ticket = tickets().lock().map_err(|_| "Mac 准备确认锁不可用")?.remove(&token).ok_or("Mac 准备预览已失效，请重新选择")?;
        ticket.material.check(&store)?; check_config(&ticket,&store)?; ticket };
    let lock = state.io_lock_handle();
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = FileDialog::new().set_file_name(format!("Danhuang-Mac-Preparation-{}.zip",chrono::Local::now().format("%Y%m%d-%H%M%S"))).add_filter("Mac 本地准备 ZIP", &["zip"]).save_file() else { return Ok::<_,String>(SharePackageResult::default()); };
        let parent = path.parent().ok_or("保存目录不可用")?.canonicalize().map_err(|_| "保存目录不可用")?;
        if parent.starts_with(ticket.material.runtime_root()) || path.extension().and_then(|value|value.to_str()).is_none_or(|value| !value.eq_ignore_ascii_case("zip")) { return Err("请在运行目录之外选择一个新的 ZIP 文件名".into()); }
        let (plan, bytes) = { let _guard = lock.lock().map_err(|_| "Mac 准备素材读取锁不可用")?; let store = RuntimeStore::locate(&app)?;
            ticket.material.check(&store)?; check_config(&ticket,&store)?;
            let current = share_package::build_runtime_plan(&store,ticket.material.selection())?;
            let bytes = ticket.material.read_frozen_sources(&store,&current)?; (current,bytes) };
        let pet_count = plan.pets.len(); let bytes = archive(&ticket.saved.config,&plan,bytes)?; let hash = share_package::sha(&bytes); let byte_count = bytes.len() as u64;
        let destination = parent.join(path.file_name().ok_or("保存文件名不可用")?);
        let mut output = OpenOptions::new().write(true).create_new(true).open(destination).map_err(|_| "无法创建新 ZIP；请使用尚不存在的文件名并确认目录可写")?;
        output.write_all(&bytes).and_then(|_|output.sync_all()).map_err(|_| "准备包未能完整保存，请勿使用该不完整文件；重新选择新文件名再试")?;
        Ok(SharePackageResult { saved:true, file_name:path.file_name().map(|name|name.to_string_lossy().into_owned()), byte_count:Some(byte_count), sha256:Some(hash), pet_count:Some(pet_count) })
    }).await.map_err(|_| "Mac 本地准备任务未完成")??)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    fn config() -> MacBuildConfig { MacBuildConfig { repository:"example/danhuang".into(), ..MacBuildConfig::default() } }
    fn fixture() -> (RuntimeStore, Vec<SharePetSelection>) {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/macos-build-tests").join(Uuid::new_v4().to_string());
        fs::create_dir_all(base.join("family/private-pet")).unwrap();
        image::RgbaImage::from_pixel(1536,1872,image::Rgba([20,40,60,255])).save(base.join("family/private-pet/atlas.png")).unwrap();
        let store = RuntimeStore::for_test(base);
        store.write_value("pet-family.json",&json!({"current_pet_id":"private-pet","pets":[{"id":"private-pet","display_name":"素材测试宠","status":"ready","spritesheet":"family/private-pet/atlas.png","supported_actions":["idle","running-right","running-left","waving","jumping"],"description":"PRIVATE_DESCRIPTION","notes":"PRIVATE_NOTES","reference_images":["PRIVATE_PHOTO"],"secret":"PRIVATE_CREDENTIAL"}]})).unwrap();
        let saved = SavedConfig { revision:"revision-one".into(), config:config() };
        store.write_value(CONFIG_FILE,&serde_json::to_value(saved).unwrap()).unwrap();
        (store,vec![SharePetSelection { pet_id:"private-pet".into(),include_identity:false }])
    }
    #[test]
    fn macos_config_is_local_field_only_and_rejects_script_injection() {
        assert!(validate_config(MacBuildConfig::default(),false).is_ok());
        assert!(validate_config(MacBuildConfig::default(),true).is_err());
        for bad in ["https://github.com/owner/repo", "owner/repo'", "../repo", "owner/repo\nrun: evil"] { let mut value=config();value.repository=bad.into();assert!(validate_config(value,true).is_err()); }
        for bad in ["${{ secrets.TOKEN }}", "main'; echo evil", "a/../b", "a.lock/b"] { let mut value=config();value.source_ref=bad.into();assert!(validate_config(value,true).is_err()); }
        for bad in ["../a.yml","a.yaml\nrun: bad"] { let mut value=config();value.workflow_file=bad.into();assert!(validate_config(value,true).is_err()); }
        for bad in ["ghp_PRIVATE","GITHUB_TOKEN","TOKEN=value", "${{ secrets.A }}"] { let mut value=config();value.secret_name=bad.into();assert!(validate_config(value,true).is_err()); }
        let mut value=config();value.secret_name="MACOS_SOURCE_READ".into();value.source_ref="release/1.0".into();assert!(validate_config(value,true).is_ok());
    }
    #[test]
    fn macos_workflow_builds_generic_app_and_never_uploads_runtime() {
        for architecture in ["aarch64","x86_64"] {
            let mut value=config();value.architecture=architecture.into();let yaml=workflow(&value);
            assert!(yaml.contains("workflow_dispatch:"));assert!(yaml.contains("contents: read"));assert!(yaml.contains("persist-credentials: false"));assert!(yaml.contains("-- --locked"));
            assert!(yaml.contains("--bundles app"));assert!(yaml.contains(target(&value)));assert!(yaml.contains("path: |\n            macos-output/Danhuang-macOS-"));assert!(yaml.contains("tar -czf"));
            assert!(!yaml.contains("path: macos-output/\n"));assert!(!yaml.contains("*.tar.gz"));
            for forbidden in ["runtime-input", "DANHUANG_RUNTIME_DIR", "releaseId", "release_id", "contents: write", "curl ", "gh ", "PRIVATE_"] { assert!(!yaml.contains(forbidden),"{forbidden}"); }
        }
        let mut value=config();value.secret_name="MACOS_SOURCE_READ".into();assert!(workflow(&value).contains("${{ secrets.MACOS_SOURCE_READ }}"));
    }
    #[test]
    fn macos_preparation_reuses_runtime_whitelist_and_original_bytes() {
        let (store,selection)=fixture();let plan=share_package::build_runtime_plan(&store,&selection).unwrap();
        let mut ticket=Ticket::new(&store,selection,plan).unwrap();let root=share_package::root(&store).unwrap();share_package::approve(&mut ticket,&root,1).unwrap();share_package::approve(&mut ticket,&root,2).unwrap();
        let current=share_package::build_runtime_plan(&store,ticket.selection()).unwrap();let source_bytes=ticket.read_frozen_sources(&store,&current).unwrap();
        let bytes=archive(&config(),&current,source_bytes).unwrap();let mut zip=zip::ZipArchive::new(Cursor::new(bytes)).unwrap();assert_eq!(zip.len(),5);
        for name in zip.file_names() { assert!(!name.ends_with(".exe") && !name.ends_with(".rs") && !name.ends_with(".vue")); }
        let mut runtime_zip=Vec::new();zip.by_name("runtime-input.zip").unwrap().read_to_end(&mut runtime_zip).unwrap();let mut runtime=zip::ZipArchive::new(Cursor::new(runtime_zip)).unwrap();
        let mut family=String::new();runtime.by_name("runtime/pet-family.json").unwrap().read_to_string(&mut family).unwrap();
        for forbidden in ["PRIVATE_","private-pet","notes","secret","reference_images\":[\"PRIVATE"] { assert!(!family.contains(forbidden)); }
        let mut atlas=Vec::new();runtime.by_name("runtime/family/pet-001/atlas.png").unwrap().read_to_end(&mut atlas).unwrap();assert_eq!(atlas,fs::read(store.root().join("family/private-pet/atlas.png")).unwrap());
        let mut settings=String::new();runtime.by_name("runtime/desktop-pet-settings.json").unwrap().read_to_string(&mut settings).unwrap();let settings:Value=serde_json::from_str(&settings).unwrap();assert_eq!(settings["ai_enabled"],false);
        let mut manifest=String::new();zip.by_name("build-plan.json").unwrap().read_to_string(&mut manifest).unwrap();let manifest:Value=serde_json::from_str(&manifest).unwrap();assert_eq!(manifest["verification"],"not_checked");assert_eq!(manifest["macos_program_included"],false);
    }
    #[test]
    fn macos_preview_rejects_config_revision_changes_and_missing_approvals() {
        let (store,selection)=fixture();let plan=share_package::build_runtime_plan(&store,&selection).unwrap();
        let ticket=MacTicket { material:Ticket::new(&store,selection,plan).unwrap(), saved:load_saved(&store).unwrap() };
        assert!(ticket.material.check(&store).is_err());assert!(check_config(&ticket,&store).is_ok());
        let changed=SavedConfig { revision:"revision-two".into(),config:ticket.saved.config.clone() };store.write_value(CONFIG_FILE,&serde_json::to_value(changed).unwrap()).unwrap();assert!(check_config(&ticket,&store).is_err());
    }
}
