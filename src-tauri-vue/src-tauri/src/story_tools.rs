//! 故事编辑、整宠摘要与写作背景；候选不覆盖已保存内容，外发需要两步确认。
use crate::{
    commands::AppState,
    content, features,
    models::{AssetImportRequest, CommandError, ImportedAsset},
    runtime::{now_text, validate_pet_id, RuntimeStore},
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{hash_map::DefaultHasher, HashMap},
    hash::{Hash, Hasher},
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tauri::{AppHandle, State};
use uuid::Uuid;

type Result<T> = std::result::Result<T, CommandError>;
fn story_path(pet_id: &str) -> String {
    format!("pet-state/{pet_id}/pet-stories.json")
}
fn background_path(pet_id: &str) -> String {
    format!("pet-state/{pet_id}/story-editor-settings.json")
}
fn read_root(store: &RuntimeStore, pet_id: &str) -> std::result::Result<Value, String> {
    validate_pet_id(pet_id)?;
    store.pet_entry(pet_id)?;
    let path = story_path(pet_id);
    let value = if store.root().join(&path).is_file() {
        store.read_value(&path)?
    } else {
        json!({"version":1,"entries":[]})
    };
    if !value.is_object() || !value.get("entries").is_some_and(Value::is_array) {
        return Err("故事文件格式不正确，请先检查个人备份".into());
    }
    Ok(value)
}
fn revision(value: &Value) -> String {
    let mut hash = DefaultHasher::new();
    value.to_string().hash(&mut hash);
    format!("{:016x}", hash.finish())
}
fn limit(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}
fn text<'a>(root: &'a Value, key: &str) -> &'a str {
    root.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub(crate) fn validate_story_images(
    store: &RuntimeStore,
    pet_id: &str,
    images: &[String],
) -> std::result::Result<(), String> {
    if images.len() > 50 {
        return Err("一条故事最多保留50张图片".into());
    }
    let pet = store.pet_entry(pet_id)?;
    for path in images {
        let owned = path.starts_with(&format!("pet-state/{pet_id}/story-assets/"))
            || path.starts_with(&format!("pet-state/{pet_id}/story-images/"));
        let registered = path == &pet.identity_image || pet.reference_images.contains(path);
        // 编辑旧故事时也保留原有登记的共享引用，但不允许新建跨宠物引用。
        let existing = read_root(store, pet_id)?
            .get("entries")
            .and_then(Value::as_array)
            .is_some_and(|entries| {
                entries.iter().any(|entry| {
                    entry
                        .get("image_refs")
                        .and_then(Value::as_array)
                        .is_some_and(|refs| refs.iter().any(|item| item.as_str() == Some(path)))
                })
            });
        if !(owned || registered || existing) {
            return Err("图片不属于当前宠物的故事素材".into());
        }
        store.runtime_asset(path)?;
    }
    Ok(())
}

fn local_summary(root: &Value) -> String {
    let mut entries: Vec<_> = root
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    entries.sort_by(|a, b| {
        b.get("pinned")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            .cmp(&a.get("pinned").and_then(Value::as_bool).unwrap_or(false))
            .then_with(|| text(b, "updated_at").cmp(text(a, "updated_at")))
    });
    entries
        .into_iter()
        .take(5)
        .map(|entry| {
            let title = text(entry, "title");
            let body = limit(text(entry, "content"), 160);
            if title.is_empty() {
                body
            } else {
                format!("{title}：{body}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn refresh_local_summary(root: &mut Value) {
    // 手写摘要由用户维护，自动整理不覆盖它。
    if text(root, "summary_source") == "manual" {
        return;
    }
    root["prompt_summary"] = json!(local_summary(&root));
    root["summary_updated_at"] = json!(now_text());
    root["summary_source"] = json!("local");
}

#[derive(Serialize)]
pub struct StoryWorkspace {
    pet_id: String,
    revision: String,
    prompt_summary: String,
    role_prompt: String,
    summary_updated_at: String,
    summary_source: String,
    role_prompt_updated_at: String,
    background_asset: String,
    ai_available: bool,
}
#[tauri::command]
pub fn get_story_workspace(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
) -> Result<StoryWorkspace> {
    let _guard = state.lock_io("故事读取锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let root = read_root(&store, &pet_id)?;
    let background = if store.root().join(background_path(&pet_id)).is_file() {
        store.read_value(&background_path(&pet_id))?
    } else {
        json!({})
    };
    Ok(StoryWorkspace {
        pet_id,
        revision: revision(&root),
        prompt_summary: text(&root, "prompt_summary").into(),
        role_prompt: text(&root, "role_prompt").into(),
        summary_updated_at: text(&root, "summary_updated_at").into(),
        summary_source: text(&root, "summary_source").into(),
        role_prompt_updated_at: text(&root, "role_prompt_updated_at").into(),
        background_asset: text(&background, "background_image").into(),
        ai_available: features::memory_provider_context(&store).is_ok(),
    })
}
#[tauri::command]
pub fn save_story_context(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
    expected_revision: String,
    prompt_summary: String,
    role_prompt: String,
    summary_source: String,
) -> Result<()> {
    let _guard = state.lock_io("故事保存锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let mut root = read_root(&store, &pet_id)?;
    if revision(&root) != expected_revision {
        return Err("故事已变化，请重新读取后保存摘要".to_string().into());
    }
    if prompt_summary.chars().count() > 12000 || role_prompt.chars().count() > 12000 {
        return Err("摘要或角色提示词超过12000字".to_string().into());
    }
    root["prompt_summary"] = json!(prompt_summary.trim());
    root["role_prompt"] = json!(role_prompt.trim());
    root["summary_source"] = json!(if matches!(summary_source.as_str(), "local" | "ai") {
        &summary_source
    } else {
        "manual"
    });
    root["summary_updated_at"] = json!(now_text());
    root["role_prompt_updated_at"] = json!(now_text());
    root["updated_at"] = json!(now_text());
    Ok(store.write_value(&story_path(&pet_id), &root)?)
}

#[derive(Serialize)]
pub struct StoryCandidate {
    pub text: String,
    source: String,
}
#[tauri::command]
pub fn generate_local_story_context(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
    kind: String,
) -> Result<StoryCandidate> {
    let _guard = state.lock_io("故事读取锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let root = read_root(&store, &pet_id)?;
    let pet = store.pet_entry(&pet_id)?;
    let summary = local_summary(&root);
    let result = match kind.as_str() {
        "summary" => summary,
        "role" => format!("你是{}，{}。用亲近、自然的中文陪伴主人。只依据以下已经记录的故事，不编造经历；不确定时直说。\n{}", pet.display_name, pet.species, summary),
        _ => return Err("请选择故事摘要或角色提示词".to_string().into()),
    };
    Ok(StoryCandidate {
        text: result,
        source: "local".into(),
    })
}

#[tauri::command]
pub fn save_story_background(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
    asset: String,
) -> Result<()> {
    let _guard = state.lock_io("写作背景保存锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let pet = store.pet_entry(&pet_id)?;
    if !asset.is_empty() {
        if !asset.starts_with(&format!("pet-state/{pet_id}/story-backgrounds/"))
            && asset != pet.identity_image
            && !pet.reference_images.contains(&asset)
        {
            return Err("请选择当前宠物的写作背景".to_string().into());
        }
        store.runtime_asset(&asset)?;
    }
    let path = background_path(&pet_id);
    let mut value = if store.root().join(&path).is_file() {
        store.read_value(&path)?
    } else {
        json!({"version":1,"background_opacity":0.16})
    };
    if !value.is_object() {
        return Err("写作背景设置格式不正确".to_string().into());
    }
    value["background_image"] = json!(asset);
    Ok(store.write_value(&path, &value)?)
}

#[tauri::command]
pub async fn choose_story_assets(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
    background: bool,
) -> Result<Vec<ImportedAsset>> {
    let store = RuntimeStore::locate(&app)?;
    let request = AssetImportRequest {
        pet_id,
        kind: if background {
            "story_background"
        } else {
            "story_draft"
        }
        .into(),
        action_id: None,
        action_label: None,
        story_id: None,
    };
    let lock = state.io_lock_handle();
    // 文件选择期间不持写入锁，取消不写任何故事或背景设置。
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let selected = content::select_asset_files(&store, &request)?;
        if selected.is_empty() {
            return Ok::<_, String>(Vec::new());
        }
        let _guard = lock
            .lock()
            .map_err(|_| "故事图片导入锁不可用".to_string())?;
        content::remember_file_directory(&store, "default_image_dir", &selected[0])?;
        content::import_asset_files(&store, &request, selected)
    })
    .await
    .map_err(|_| "故事图片导入未完成".to_string())??)
}

#[tauri::command]
pub async fn import_story_drop(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
    paths: Vec<String>,
    background: bool,
) -> Result<Vec<ImportedAsset>> {
    if paths.is_empty() || paths.len() > if background { 1 } else { 10 } {
        return Err("背景一次选择1张，故事一次最多添加10张图片"
            .to_string()
            .into());
    }
    let store = RuntimeStore::locate(&app)?;
    store.pet_entry(&pet_id)?;
    let request = AssetImportRequest {
        pet_id,
        kind: if background {
            "story_background"
        } else {
            "story_draft"
        }
        .into(),
        action_id: None,
        action_label: None,
        story_id: None,
    };
    let lock = state.io_lock_handle();
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let _guard = lock
            .lock()
            .map_err(|_| "故事图片导入锁不可用".to_string())?;
        let selected = paths.into_iter().map(PathBuf::from).collect();
        content::import_asset_files(&store, &request, selected)
    })
    .await
    .map_err(|_| "故事图片导入未完成".to_string())??)
}

struct PendingGeneration {
    root: PathBuf,
    pet_id: String,
    story: Value,
    configuration: Value,
    kind: String,
    approvals: u8,
    expires: Instant,
}
static GENERATIONS: OnceLock<Mutex<HashMap<String, PendingGeneration>>> = OnceLock::new();
fn generations() -> &'static Mutex<HashMap<String, PendingGeneration>> {
    GENERATIONS.get_or_init(|| Mutex::new(HashMap::new()))
}
#[derive(Serialize)]
pub struct StoryGenerationPreview {
    token: String,
    pet_id: String,
    story_count: usize,
    character_count: usize,
    scope: String,
    provider_name: String,
    model: String,
}
#[tauri::command]
pub fn prepare_story_generation(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
    kind: String,
) -> Result<StoryGenerationPreview> {
    if !matches!(kind.as_str(), "summary" | "role") {
        return Err("请选择故事摘要或角色提示词".to_string().into());
    }
    let _guard = state.lock_io("故事读取锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    features::memory_provider_context(&store)?;
    let service = features::ai_status(&store)?;
    let story = read_root(&store, &pet_id)?;
    let count = story
        .get("entries")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let prompt = source_prompt(&store, &pet_id, &story)?;
    let token = Uuid::new_v4().simple().to_string();
    let mut queue = generations()
        .lock()
        .map_err(|_| "故事生成状态不可用".to_string())?;
    queue.retain(|_, request| request.expires > Instant::now());
    if queue.len() >= 8 {
        return Err("请先关闭其他故事生成预览".to_string().into());
    }
    queue.insert(
        token.clone(),
        PendingGeneration {
            root: store
                .root()
                .canonicalize()
                .map_err(|_| "运行目录不可用".to_string())?,
            pet_id: pet_id.clone(),
            story,
            configuration: features::memory_ai_configuration(&store)?,
            kind,
            approvals: 0,
            expires: Instant::now() + Duration::from_secs(600),
        },
    );
    Ok(StoryGenerationPreview { token, pet_id, story_count: count.min(8), character_count: prompt.chars().count(), scope: "当前宠物的名称、分类与置顶/最近故事文字（最多8条，每条360字，总计4200字）；不发送图片或其他宠物资料。".into(), provider_name: service.active_provider_name, model: service.model })
}
#[tauri::command]
pub fn confirm_story_generation(app: AppHandle, token: String, step: u8) -> Result<()> {
    let store = RuntimeStore::locate(&app)?;
    let mut queue = generations()
        .lock()
        .map_err(|_| "故事生成状态不可用".to_string())?;
    let request = queue.get_mut(&token).ok_or("故事生成预览已失效")?;
    if request.root
        != store
            .root()
            .canonicalize()
            .map_err(|_| "运行目录不可用".to_string())?
        || request.expires <= Instant::now()
        || step != request.approvals + 1
        || step > 2
    {
        return Err("确认步骤已失效，请重新预览发送范围".to_string().into());
    }
    request.approvals = step;
    Ok(())
}
#[tauri::command]
pub fn cancel_story_generation(app: AppHandle, token: String) -> Result<()> {
    let store = RuntimeStore::locate(&app)?;
    let root = store
        .root()
        .canonicalize()
        .map_err(|_| "运行目录不可用".to_string())?;
    let mut queue = generations()
        .lock()
        .map_err(|_| "故事生成状态不可用".to_string())?;
    if queue
        .get(&token)
        .is_some_and(|request| request.root == root)
    {
        queue.remove(&token);
    }
    Ok(())
}
fn source_prompt(
    store: &RuntimeStore,
    pet_id: &str,
    story: &Value,
) -> std::result::Result<String, String> {
    let pet = store.pet_entry(pet_id)?;
    let mut entries: Vec<_> = story
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    entries.sort_by(|a, b| {
        b.get("pinned")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            .cmp(&a.get("pinned").and_then(Value::as_bool).unwrap_or(false))
            .then_with(|| text(b, "updated_at").cmp(text(a, "updated_at")))
    });
    let stories = entries
        .into_iter()
        .take(8)
        .map(|entry| {
            format!(
                "{}：{}",
                text(entry, "title"),
                limit(text(entry, "content"), 360)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(limit(
        &format!(
            "宠物：{}；分类：{}。\n故事资料：\n{}",
            pet.display_name, pet.species, stories
        ),
        4200,
    ))
}
#[tauri::command]
pub async fn generate_story_context(
    app: AppHandle,
    state: State<'_, AppState>,
    token: String,
) -> Result<StoryCandidate> {
    let request = generations()
        .lock()
        .map_err(|_| "故事生成状态不可用".to_string())?
        .remove(&token)
        .ok_or("故事生成预览已失效")?;
    let (context, prompt) = {
        let _guard = state.lock_io("故事读取锁不可用")?;
        let store = RuntimeStore::locate(&app)?;
        if request.approvals != 2
            || request.expires <= Instant::now()
            || request.root
                != store
                    .root()
                    .canonicalize()
                    .map_err(|_| "运行目录不可用".to_string())?
            || read_root(&store, &request.pet_id)? != request.story
            || features::memory_ai_configuration(&store)? != request.configuration
        {
            return Err("故事或AI配置已变化，请重新预览和确认".to_string().into());
        }
        (
            features::memory_provider_context(&store)?,
            source_prompt(&store, &request.pet_id, &request.story)?,
        )
    };
    let result = features::story_ai_response(context, &prompt, request.kind == "role").await?;
    let _guard = state.lock_io("故事读取锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    if read_root(&store, &request.pet_id)? != request.story
        || features::memory_ai_configuration(&store)? != request.configuration
    {
        return Err("生成期间故事或AI配置已变化，未改动已保存内容"
            .to_string()
            .into());
    }
    Ok(StoryCandidate {
        text: limit(&result, 12000),
        source: "ai".into(),
    })
}
