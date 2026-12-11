use crate::models::{
    AssetImportRequest, BackupInspection, BackupRequest, BackupSummary, CreatePetDraftInput,
    ImportedAsset, PetFamilyFile, PetSetupStatus, RestoreSummary, StorySummary,
};
use crate::runtime::{
    atlas_action, clean_optional_text, clean_text, now_text, validate_pet_id, RuntimeStore, CELL_HEIGHT,
    CELL_WIDTH,
};
use image::{imageops, GenericImageView, ImageFormat, ImageReader, RgbaImage};
use rfd::FileDialog;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const FAMILY_FILE: &str = "pet-family.json";
const SETTINGS_FILE: &str = "desktop-pet-settings.json";
const TODOS_FILE: &str = "danhuang-todos.json";
const REMINDER_HISTORY_FILE: &str = "danhuang-reminder-history.json";
const BACKUP_DIR: &str = "backups";
const MAX_UPLOAD_BYTES: u64 = 15 * 1024 * 1024;
const MAX_IMAGE_PIXELS: u64 = 20_000_000;
const MAX_BACKUP_BYTES: u64 = 250 * 1024 * 1024;
const MAX_BACKUP_ENTRIES: usize = 2_048;
const MAX_JSON_BYTES: u64 = MAX_UPLOAD_BYTES;
const BASIC_ACTIONS: &[(&str, usize)] = &[
    ("idle", 6),
    ("running-right", 8),
    ("running-left", 8),
    ("waving", 4),
    ("jumping", 5),
];

struct DecodedImage {
    image: RgbaImage,
    width: u32,
    height: u32,
    mime_type: String,
    file_name: String,
    had_alpha: bool,
    cyan_key_removed: bool,
}

struct RestoreStaging {
    root: PathBuf,
}

impl RestoreStaging {
    fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for RestoreStaging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn create_pet_draft(
    store: &RuntimeStore,
    input: CreatePetDraftInput,
) -> Result<PetSetupStatus, String> {
    let display_name = clean_text(&input.display_name, 32, "请填写宠物名字")?;
    let species = clean_optional_text(&input.species, 40);
    let description = clean_optional_text(&input.description, 500);
    let category_group = clean_optional_text(&input.category_group, 40);
    let category = clean_optional_text(&input.category, 40);
    let category_subtype = clean_optional_text(&input.category_subtype, 60);
    let category_detail = clean_optional_text(&input.category_detail, 120);
    let id = format!("pet-{}", Uuid::new_v4().simple());
    validate_pet_id(&id)?;

    let mut family = family_value(store)?;
    let pets = family
        .get_mut("pets")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "宠物清单格式不正确".to_string())?;
    pets.push(json!({
        "id": id,
        "display_name": display_name,
        "species": if species.is_empty() { "未分类" } else { &species },
        "category_group": category_group,
        "category": category,
        "category_subtype": category_subtype,
        "category_detail": category_detail,
        "description": description,
        "status": "draft",
        "spritesheet": "",
        "identity_image": "",
        "reference_images": [],
        "action_pack_level": "basic",
        "supported_actions": [],
        "extension_assets": []
    }));
    family
        .as_object_mut()
        .expect("family root checked")
        .insert("updated_at".to_string(), Value::String(now_text()));
    store.write_value(FAMILY_FILE, &family)?;
    pet_setup_status(store, &id)
}

pub fn discard_pet_draft(store: &RuntimeStore, pet_id: &str) -> Result<(), String> {
    validate_pet_id(pet_id)?;
    let pet = store.pet_entry(pet_id)?;
    if pet.status != "draft" {
        return Err("只能丢弃尚未完成的宠物草稿".to_string());
    }
    if store.current_pet_id()? == pet_id {
        return Err("当前正在使用的宠物不能作为草稿丢弃".to_string());
    }

    let mut family = family_value(store)?;
    let pets = family
        .get_mut("pets")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "宠物清单格式不正确".to_string())?;
    let before = pets.len();
    pets.retain(|entry| entry.get("id").and_then(Value::as_str) != Some(pet_id));
    if pets.len() == before {
        return Err("没有找到这个宠物草稿".to_string());
    }

    let recovery_root = store
        .root()
        .join(BACKUP_DIR)
        .join("discarded-drafts")
        .join(format!("{}-{}", pet_id, Uuid::new_v4().simple()));
    let candidates = [
        (
            store.root().join("family").join(pet_id),
            recovery_root.join("family"),
        ),
        (
            store.root().join("pet-state").join(pet_id),
            recovery_root.join("pet-state"),
        ),
    ];
    let mut moved = Vec::new();
    for (source, destination) in candidates {
        if !source.exists() {
            continue;
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|_| "无法准备草稿恢复目录".to_string())?;
        }
        if fs::rename(&source, &destination).is_err() {
            for (original, backup) in moved.iter().rev() {
                let _ = fs::rename(backup, original);
            }
            return Err("无法安全丢弃宠物草稿，请稍后重试".to_string());
        }
        moved.push((source, destination));
    }

    family
        .as_object_mut()
        .expect("family root checked")
        .insert("updated_at".to_string(), Value::String(now_text()));
    if let Err(error) = store.write_value(FAMILY_FILE, &family) {
        for (original, backup) in moved.iter().rev() {
            let _ = fs::rename(backup, original);
        }
        return Err(error);
    }
    Ok(())
}

pub fn pet_setup_status(store: &RuntimeStore, pet_id: &str) -> Result<PetSetupStatus, String> {
    validate_pet_id(pet_id)?;
    let pet = store.pet_entry(pet_id)?;
    let root = store.root();
    let has_identity =
        !pet.identity_image.trim().is_empty() && root.join(&pet.identity_image).is_file();
    let existing_actions = if pet.status == "ready" { store.manifest(Some(pet_id))?.actions } else { Vec::new() };
    let completed_basic_actions: Vec<String> = BASIC_ACTIONS
        .iter()
        .filter_map(|(action_id, _)| {
            if pet.status == "draft" && pet.draft_action_exclusions.iter().any(|id| id.as_str() == *action_id) {
                return None;
            }
            let available = existing_actions.iter().any(|action| action.id == *action_id && action.playable && root.join(&action.asset_path).is_file())
                || basic_action_path(pet_id, action_id).is_some_and(|path| root.join(path).is_file());
            available.then(|| (*action_id).to_string())
        })
        .collect();
    let basic_action_count = completed_basic_actions.len();
    let ready_for_activation = (has_identity || pet.status == "ready")
        && basic_action_count == BASIC_ACTIONS.len()
        && !pet.spritesheet.trim().is_empty()
        && root.join(&pet.spritesheet).is_file();
    let qa_status = if ready_for_activation {
        "基础形象与五个动作已通过可播放检查".to_string()
    } else if has_identity {
        format!(
            "主形象已就绪，基础动作 {basic_action_count}/{}",
            BASIC_ACTIONS.len()
        )
    } else {
        "先添加主形象，再补齐五个基础动作".to_string()
    };
    Ok(PetSetupStatus {
        pet: store.pet_summary(&pet),
        has_identity,
        reference_count: pet.reference_images.len(),
        reference_images: pet.reference_images.clone(),
        revertible_basic_actions: existing_actions.iter()
            .filter(|action| action.can_revert_override)
            .map(|action| action.id.clone())
            .collect(),
        basic_action_count,
        completed_basic_actions,
        required_basic_action_count: BASIC_ACTIONS.len(),
        ready_for_activation,
        qa_status,
    })
}

pub fn unlink_pet_reference(
    store: &RuntimeStore,
    pet_id: &str,
    asset_path: &str,
) -> Result<PetSetupStatus, String> {
    validate_pet_id(pet_id)?;
    if asset_path.trim().is_empty() {
        return Err("请选择需要解除引用的参考图".to_string());
    }
    let pet = store.pet_entry(pet_id)?;
    if pet.reference_images.iter().any(|path| path == asset_path) {
        update_family_pet(store, pet_id, |entry| {
            let references = entry.get_mut("reference_images")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| "参考图数据格式不正确".to_string())?;
            references.retain(|item| item.as_str() != Some(asset_path));
            Ok(())
        })?;
    }
    // 只解除当前宠物引用，不删除图片，也不改其他宠物引用。
    pet_setup_status(store, pet_id)
}

pub fn unlink_pet_identity(store: &RuntimeStore, pet_id: &str) -> Result<PetSetupStatus, String> {
    validate_pet_id(pet_id)?;
    store.pet_entry(pet_id)?;
    update_family_pet(store, pet_id, |pet| {
        pet.insert("identity_image".to_string(), Value::String(String::new()));
        Ok(())
    })?;
    pet_setup_status(store, pet_id)
}

pub fn unlink_draft_action(store: &RuntimeStore, pet_id: &str, action_id: &str) -> Result<PetSetupStatus, String> {
    validate_pet_id(pet_id)?;
    let action_id = normalize_action_id(action_id)?;
    if store.pet_entry(pet_id)?.status != "draft" || basic_action_frames(&action_id).is_none() {
        return Err("只能撤回草稿中的基础动作；已完成宠物请使用动作恢复入口".to_string());
    }
    update_family_pet(store, pet_id, |pet| {
        let exclusions = pet.entry("draft_action_exclusions".to_string()).or_insert_with(|| json!([]))
            .as_array_mut().ok_or_else(|| "草稿动作记录格式不正确".to_string())?;
        if !exclusions.iter().any(|id| id.as_str() == Some(&action_id)) { exclusions.push(json!(action_id)); }
        if let Some(actions) = pet.get_mut("supported_actions").and_then(Value::as_array_mut) {
            actions.retain(|id| id.as_str() != Some(&action_id));
        }
        if let Some(assets) = pet.get_mut("extension_assets").and_then(Value::as_array_mut) {
            assets.retain(|asset| asset.get("id").and_then(Value::as_str) != Some(&action_id));
        }
        Ok(())
    })?;
    pet_setup_status(store, pet_id)
}

pub fn revert_basic_action_override(
    store: &RuntimeStore,
    pet_id: &str,
    action_id: &str,
) -> Result<PetSetupStatus, String> {
    validate_pet_id(pet_id)?;
    let pet = store.pet_entry(pet_id)?;
    if pet.status != "ready" || !BASIC_ACTIONS.iter().any(|(id, _)| *id == action_id) {
        return Err("只能恢复已完成宠物的五个基础动作".to_string());
    }
    if !pet.extension_assets.iter().any(|asset| asset.id == action_id) {
        return pet_setup_status(store, pet_id);
    }
    // 在修改引用前完整解码原图集，并确认这个动作每一帧均可用。
    store.validate_basic_action_atlas(&pet, action_id)?;
    update_family_pet(store, pet_id, |entry| {
        let extensions = entry.get_mut("extension_assets")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| "扩展动作数据格式不正确".to_string())?;
        extensions.retain(|asset| asset.get("id").and_then(Value::as_str) != Some(action_id));
        Ok(())
    })?;
    // supported_actions 和快捷菜单保持原样；覆盖素材保留在本地。
    pet_setup_status(store, pet_id)
}

pub fn unlink_extension_action(
    store: &RuntimeStore,
    pet_id: &str,
    action_id: &str,
) -> Result<PetSetupStatus, String> {
    validate_pet_id(pet_id)?;
    let action_id = normalize_action_id(action_id)?;
    if BASIC_ACTIONS.iter().any(|(id, _)| *id == action_id) || action_id == "running" {
        return Err("基础动作请使用恢复原图集，不能解除动作支持".to_string());
    }
    let pet = store.pet_entry(pet_id)?;
    let has_extension = pet.extension_assets.iter().any(|asset| asset.id == action_id);
    let restore_original = if has_extension { store.has_original_action(&pet, &action_id)? }
        else { pet.supported_actions.iter().any(|action| action == &action_id) };
    if has_extension {
        update_family_pet(store, pet_id, |entry| {
            entry.get_mut("extension_assets").and_then(Value::as_array_mut)
                .ok_or_else(|| "扩展动作数据格式不正确".to_string())?
                .retain(|asset| asset.get("id").and_then(Value::as_str) != Some(action_id.as_str()));
            if !restore_original {
                entry.get_mut("supported_actions").and_then(Value::as_array_mut)
                    .ok_or_else(|| "动作支持数据格式不正确".to_string())?
                    .retain(|action| action.as_str() != Some(action_id.as_str()));
            }
            Ok(())
        })?;
    }
    // 快捷项是全局设置，非当前宠物解除动作不能改变当前陪伴的同名快捷项。
    if !restore_original && store.current_pet_id()? == pet_id {
        let mut settings = store.settings_value()?;
        if let Some(actions) = settings.get_mut("quick_menu_actions").and_then(Value::as_array_mut) {
            actions.retain(|action| action.as_str() != Some(action_id.as_str()));
            store.write_value(SETTINGS_FILE, &settings)
                .map_err(|_| "动作引用已解除，但快捷菜单设置未保存，请重新读取后调整".to_string())?;
        }
    }
    // 仅更新登记；原动作条、主图集以及其他宠物引用全部保留。
    pet_setup_status(store, pet_id)
}

pub(crate) fn asset_dialog_directory_key(kind: &str) -> &'static str {
    if kind == "action" { "default_upload_dir" } else { "default_image_dir" }
}

pub(crate) fn dialog_directory(store: &RuntimeStore, key: &str) -> Result<PathBuf, String> {
    let settings = store.settings_value()?;
    let mut candidates = Vec::new();
    if let Some(value) = settings.get(key).and_then(Value::as_str).filter(|value| !value.trim().is_empty()) {
        candidates.push(PathBuf::from(value));
    }
    if key == "default_image_dir" {
        if let Some(value) = settings.get("default_upload_dir").and_then(Value::as_str).filter(|value| !value.trim().is_empty()) {
            candidates.push(PathBuf::from(value));
        }
    }
    if key == "default_export_dir" { candidates.push(store.root().join(BACKUP_DIR)); }
    candidates.push(store.root().to_path_buf());
    Ok(candidates.into_iter().find(|path| path.is_dir() && fs::read_dir(path).is_ok())
        .unwrap_or_else(|| store.root().to_path_buf()))
}

/// 调用方在原生窗口关闭后持有应用写锁；重新读取设置，只合并本次目录键。
pub(crate) fn remember_file_directory(store: &RuntimeStore, key: &str, file: &Path) -> Result<(), String> {
    if !matches!(key, "default_upload_dir" | "default_image_dir" | "default_export_dir") {
        return Err("不支持这种目录偏好".to_string());
    }
    let directory = file.parent().filter(|path| path.is_dir())
        .ok_or_else(|| "所选文件的目录不可用".to_string())?;
    let mut settings = store.settings_value()?;
    settings.as_object_mut().ok_or_else(|| "设置文件格式不正确".to_string())?
        .insert(key.to_string(), Value::String(directory.to_string_lossy().into_owned()));
    store.write_value(SETTINGS_FILE, &settings)
}

pub fn select_asset_files(
    store: &RuntimeStore,
    request: &AssetImportRequest,
) -> Result<Vec<PathBuf>, String> {
    validate_pet_id(&request.pet_id)?;
    let _ = store.pet_entry(&request.pet_id)?;
    let kind = request.kind.trim();
    if !matches!(
        kind,
        "identity" | "reference" | "action" | "story" | "story_draft" | "story_background" | "chat_background"
    ) {
        return Err("不支持这种素材类型".to_string());
    }
    if kind == "story" {
        let story_id = request.story_id.as_deref().unwrap_or_default();
        if story_id.trim().is_empty() || !story_exists(store, &request.pet_id, story_id)? {
            return Err("请先保存故事，再添加故事图片".to_string());
        }
    }
    let allowed_extensions: &[&str] = if kind == "action" {
        &["png", "webp"]
    } else {
        &["png", "webp", "jpg", "jpeg"]
    };
    let dialog = FileDialog::new().set_directory(dialog_directory(store, asset_dialog_directory_key(kind))?)
        .add_filter("图片", allowed_extensions);
    let selected: Vec<PathBuf> = if matches!(kind, "reference" | "story_draft") {
        dialog.pick_files().unwrap_or_default()
    } else {
        dialog.pick_file().into_iter().collect()
    };
    if selected.is_empty() {
        return Ok(Vec::new());
    }
    if !matches!(kind, "reference" | "story_draft") && selected.len() != 1 {
        return Err("一次只能导入一个文件".to_string());
    }
    Ok(selected)
}

pub fn import_asset_files(
    store: &RuntimeStore,
    request: &AssetImportRequest,
    selected: Vec<PathBuf>,
) -> Result<Vec<ImportedAsset>, String> {
    // 选择窗口打开期间不占写入锁；选定后重新确认宠物仍存在。
    store.pet_entry(&request.pet_id)?;
    if request.kind == "story" && !story_exists(store, &request.pet_id, request.story_id.as_deref().unwrap_or_default())? {
        return Err("故事已不存在，请重新打开故事后添加图片".to_string());
    }
    selected.into_iter().map(|path| import_selected_asset(store, request, &path)).collect()
}

pub fn delete_story(store: &RuntimeStore, pet_id: &str, story_id: &str) -> Result<(), String> {
    validate_pet_id(pet_id)?;
    let mut value = stories_value(store, pet_id)?;
    let entries = value
        .get_mut("entries")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "故事文件格式不正确".to_string())?;
    let before = entries.len();
    entries.retain(|entry| entry.get("id").and_then(Value::as_str) != Some(story_id));
    if entries.len() == before {
        return Err("没有找到这段故事".to_string());
    }
    value
        .as_object_mut()
        .expect("stories root checked")
        .insert("updated_at".to_string(), Value::String(now_text()));
    // 与Tk一致：删除故事只解除引用，图片可能仍被其他故事使用。
    crate::story_tools::refresh_local_summary(&mut value);
    store.write_value(&stories_relative(pet_id), &value)?;
    Ok(())
}

pub fn create_personal_backup(
    store: &RuntimeStore,
    request: BackupRequest,
) -> Result<BackupSummary, String> {
    let include_chats = request.include_chats.unwrap_or(true);
    let include_reminders = request.include_reminders.unwrap_or(true);
    let include_companion = request.include_companion.unwrap_or(true);
    let include_stories = request.include_stories.unwrap_or(true);
    let id = format!("backup-{}", Uuid::new_v4().simple());
    let created_at = now_text();
    let label = format!("个人备份 {}", created_at.replace(':', "-"));
    let mut includes = vec!["宠物形象与设置".to_string()];
    if include_chats {
        includes.push("聊天记录、长期记忆与外观".to_string());
    }
    if include_reminders {
        includes.push("提醒与历史".to_string());
    }
    if include_companion {
        includes.push("陪伴记录".to_string());
    }
    if include_stories {
        includes.push("故事与图片".to_string());
    }

    let family = family_value(store)?;
    let mut settings = store.settings_value()?;
    if let Some(object) = settings.as_object_mut() {
        object.remove("position_x");
        object.remove("position_y");
    }
    let runtime_paths = personal_backup_paths(
        store,
        include_chats,
        include_reminders,
        include_companion,
        include_stories,
    )?;
    ensure_backup_payload_size(store, &runtime_paths, &family, &settings)?;

    let byte_count =
        write_backup_archive(store, &id, "无法创建个人备份", |zip, options| {
            write_zip_json(
                zip,
                "backup-manifest.json",
                &json!({
                    "version": 1,
                    "kind": "personal-backup",
                    "id": id,
                    "created_at": created_at,
                    "includes": includes,
                }),
                options,
            )?;
            write_zip_json(zip, FAMILY_FILE, &family, options)?;
            write_zip_json(zip, SETTINGS_FILE, &settings, options)?;
            for path in &runtime_paths {
                write_zip_runtime_file(zip, store, path, options)?;
            }
            Ok(())
        })?;
    Ok(BackupSummary {
        id,
        label,
        kind: "personal-backup".to_string(),
        created_at,
        byte_count,
        includes,
    })
}

pub fn prepare_clean_runtime_template(store: &RuntimeStore) -> Result<BackupSummary, String> {
    let id = format!("template-{}", Uuid::new_v4().simple());
    let created_at = now_text();
    let includes = vec!["空运行目录配置".to_string(), "导入说明".to_string()];
    let byte_count = write_backup_archive(
        store,
        &id,
        "无法创建干净模板",
        |zip, options| {
            write_zip_json(
                zip,
                "backup-manifest.json",
                &json!({
                    "version": 1,
                    "kind": "clean-runtime-template",
                    "id": id,
                    "created_at": created_at,
                    "includes": includes,
                }),
                options,
            )?;
            write_zip_json(
                zip,
                FAMILY_FILE,
                &json!({"version": 1, "current_pet_id": "", "pets": []}),
                options,
            )?;
            write_zip_json(zip, SETTINGS_FILE, &default_clean_settings(), options)?;
            zip.start_file("README.txt", options)
                .map_err(|_| "无法写入干净模板".to_string())?;
            zip.write_all("这是不含任何个人图片、聊天、提醒、陪伴记录、密钥、绝对路径或日志的干净运行模板。解压后请先在蛋黄桌宠的“宠物”页面创建新的宠物。\n".as_bytes())
                .map_err(|_| "无法写入干净模板".to_string())?;
            Ok(())
        },
    )?;
    Ok(BackupSummary {
        id,
        label: "干净运行模板".to_string(),
        kind: "clean-runtime-template".to_string(),
        created_at,
        byte_count,
        includes,
    })
}

fn open_checked_backup(path: &Path) -> Result<(fs::File, String, u64), String> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // 检查、哈希和解包一直持有此句柄；Windows 上拒绝并发写入、替换和删除。
        options.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
    }
    let mut source = options.open(path).map_err(|_| "无法读取备份文件，请确认文件未被其他程序修改".to_string())?;
    let byte_count = source.metadata().map_err(|_| "无法读取备份文件".to_string())?.len();
    if byte_count > MAX_BACKUP_BYTES {
        return Err("备份文件超过恢复安全上限".to_string());
    }
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    let mut read_bytes = 0_u64;
    loop {
        let count = source.read(&mut buffer).map_err(|_| "备份内容无法读取".to_string())?;
        if count == 0 { break; }
        read_bytes += count as u64;
        if read_bytes > MAX_BACKUP_BYTES { return Err("备份文件超过恢复安全上限".to_string()); }
        digest.update(&buffer[..count]);
    }
    if read_bytes != byte_count { return Err("备份文件在读取时发生变化，请重新检查".to_string()); }
    source.seek(SeekFrom::Start(0)).map_err(|_| "备份文件无法读取".to_string())?;
    Ok((source, format!("{:x}", digest.finalize()), byte_count))
}

#[cfg(test)]
mod backup_restore_file_tests {
    use super::*;

    fn isolated_store() -> RuntimeStore {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/backup-restore-tests").join(Uuid::new_v4().simple().to_string());
        fs::create_dir_all(&root).unwrap();
        let store = RuntimeStore::for_test(root);
        store.write_value(SETTINGS_FILE, &default_clean_settings()).unwrap();
        store.write_value(FAMILY_FILE, &json!({"version":1,"current_pet_id":"","pets":[]})).unwrap();
        store
    }

    fn backup(store: &RuntimeStore) -> PathBuf {
        let result = create_personal_backup(store, BackupRequest {
            include_chats: Some(true), include_reminders: Some(true),
            include_companion: Some(true), include_stories: Some(true),
        }).unwrap();
        store.root().join(BACKUP_DIR).join(format!("{}.zip", result.id))
    }

    #[test]
    fn panel_background_is_in_backup_and_missing_reference_is_rejected() {
        let store = isolated_store();
        let relative = format!("panel-background/{}.png", Uuid::new_v4());
        let file = store.root().join(&relative);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([250, 240, 210, 255])).save(&file).unwrap();
        let original = fs::read(&file).unwrap();
        let mut settings = store.settings_value().unwrap();
        settings["panel_background"] = json!(relative);
        store.write_value(SETTINGS_FILE, &settings).unwrap();
        let path = backup(&store);
        let (source, _, _) = open_checked_backup(&path).unwrap();
        let mut archive = ZipArchive::new(source).unwrap();
        let (_, entries) = inspect_backup_archive(&mut archive).unwrap();
        assert!(entries.contains(&relative));
        let mut copied = Vec::new();
        archive.by_name(&relative).unwrap().read_to_end(&mut copied).unwrap();
        assert_eq!(copied, original);
        validate_staged_restore(store.root(), &entries).unwrap();
        settings["panel_background"] = json!(format!("panel-background/{}.png", Uuid::new_v4()));
        store.write_value(SETTINGS_FILE, &settings).unwrap();
        assert!(validate_staged_restore(store.root(), &entries).is_err());
        assert!(!is_restorable_path("panel-background/not-a-uuid.png"));
        assert!(!is_restorable_path("panel-background/../../desktop-pet-settings.json"));
        assert_eq!(fs::read(&file).unwrap(), original);
        // 测试运行目录和 ZIP 均保留，供检查；不删除用户或测试文件。
    }

    #[test]
    fn replacement_of_inspected_zip_is_rejected_without_runtime_writes() {
        let store = isolated_store();
        let path = backup(&store);
        let (preview, inspected_path, fingerprint) = inspect_personal_backup_path(&path).unwrap();
        assert_eq!(preview.file_count, 2);
        let mut changed = store.settings_value().unwrap();
        changed["scale"] = json!(0.93);
        store.write_value(SETTINGS_FILE, &changed).unwrap();
        let other = backup(&store);
        fs::copy(&other, &path).unwrap();
        let before = fs::read(store.root().join(SETTINGS_FILE)).unwrap();
        let before_files = fs::read_dir(store.root().join(BACKUP_DIR)).unwrap().count();
        let error = restore_personal_backup(&store, &inspected_path, Some(&fingerprint)).unwrap_err();
        assert!(error.contains("检查后已变化"));
        assert_eq!(fs::read(store.root().join(SETTINGS_FILE)).unwrap(), before);
        assert_eq!(fs::read_dir(store.root().join(BACKUP_DIR)).unwrap().count(), before_files);
        let (_, _, replacement_fingerprint) = inspect_personal_backup_path(&path).unwrap();
        assert_ne!(replacement_fingerprint, fingerprint);
        // 仅保留本测试隔离的空宠物运行目录与两个 ZIP，便于复核；不创建宠物图片。
    }

    #[cfg(windows)]
    #[test]
    fn checked_handle_prevents_concurrent_writers() {
        let store = isolated_store();
        let path = backup(&store);
        let (source, fingerprint, count) = open_checked_backup(&path).unwrap();
        assert_eq!(count, fs::metadata(&path).unwrap().len());
        assert_eq!(fingerprint.len(), 64);
        assert!(fs::OpenOptions::new().write(true).open(&path).is_err());
        let mut archive = ZipArchive::new(source).unwrap();
        assert!(inspect_backup_archive(&mut archive).is_ok());
        assert!(fs::OpenOptions::new().write(true).open(&path).is_err());
        drop(archive);
        assert!(fs::OpenOptions::new().write(true).open(&path).is_ok());
    }
}

pub fn inspect_personal_backup(
    store: &RuntimeStore,
) -> Result<(BackupInspection, PathBuf, String), String> {
    let Some(path) = FileDialog::new()
        .set_directory(dialog_directory(store, "default_upload_dir")?)
        .add_filter("蛋黄桌宠备份", &["zip"])
        .pick_file()
    else {
        return Err("未选择备份文件".to_string());
    };
    inspect_personal_backup_path(&path)
}

fn inspect_personal_backup_path(path: &Path) -> Result<(BackupInspection, PathBuf, String), String> {
    let path = path.canonicalize().map_err(|_| "无法读取备份文件".to_string())?;
    let (source, fingerprint, byte_count) = open_checked_backup(&path)?;
    let mut archive = ZipArchive::new(source).map_err(|_| "备份文件格式不正确".to_string())?;
    let (manifest, entries) = inspect_backup_archive(&mut archive)?;
    let includes = manifest
        .get("includes")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let created_at = manifest
        .get("created_at")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    Ok((
        BackupInspection {
            token: String::new(),
            label: "蛋黄桌宠个人备份".to_string(),
            created_at,
            file_count: entries.len(),
            byte_count,
            includes,
            warnings: vec![
                "恢复会覆盖备份中包含的同名数据".to_string(),
                "执行前会自动创建当前数据的完整个人备份".to_string(),
            ],
        },
        path,
        fingerprint,
    ))
}

pub fn restore_personal_backup(
    store: &RuntimeStore,
    path: &Path,
    expected_fingerprint: Option<&str>,
) -> Result<RestoreSummary, String> {
    let (source, fingerprint, _) = open_checked_backup(path)?;
    if expected_fingerprint.is_some_and(|expected| expected != fingerprint) {
        return Err("备份文件在检查后已变化，未执行恢复，请重新检查并确认".to_string());
    }
    let mut archive = ZipArchive::new(source).map_err(|_| "备份文件格式不正确".to_string())?;
    let (manifest, entries) = inspect_backup_archive(&mut archive)?;

    let staging = RestoreStaging::new(
        store
            .root()
            .join(BACKUP_DIR)
            .join(format!("restore-staging-{}", Uuid::new_v4().simple())),
    );
    for name in &entries {
        let mut entry = archive
            .by_name(name)
            .map_err(|_| "备份文件无法读取".to_string())?;
        let destination = staging.path().join(name);
        if !destination.starts_with(staging.path()) {
            return Err("备份文件路径不安全".to_string());
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|_| "无法准备恢复目录".to_string())?;
        }
        let mut output =
            fs::File::create(&destination).map_err(|_| "无法准备恢复目录".to_string())?;
        std::io::copy(&mut entry, &mut output).map_err(|_| "备份内容写入失败".to_string())?;
    }
    validate_staged_restore(staging.path(), &entries)?;
    let _pre_restore = create_personal_backup(
        store,
        BackupRequest {
            include_chats: Some(true),
            include_reminders: Some(true),
            include_companion: Some(true),
            include_stories: Some(true),
        },
    )?;
    for name in &entries {
        let source = staging.path().join(name);
        store.replace_runtime_file(name, &source)?;
    }
    let restored_sections = manifest
        .get("includes")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Ok(RestoreSummary {
        restored_files: entries.len(),
        restored_sections,
    })
}

fn inspect_backup_archive(
    archive: &mut ZipArchive<fs::File>,
) -> Result<(Value, Vec<String>), String> {
    let manifest = read_zip_json(archive, "backup-manifest.json")?;
    if manifest.get("kind").and_then(Value::as_str) != Some("personal-backup") {
        return Err("只能恢复由蛋黄桌宠创建的个人备份".to_string());
    }
    let mut entries = Vec::new();
    let mut entry_names = HashSet::new();
    let mut total = 0_u64;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|_| "备份文件无法读取".to_string())?;
        let name = entry.name().replace('\\', "/");
        if name == "backup-manifest.json" || name == "README.txt" {
            continue;
        }
        if !is_restorable_path(&name) {
            return Err("备份中包含不允许恢复的文件".to_string());
        }
        if !entry_names.insert(name.clone()) {
            return Err("备份中存在重复文件，无法安全恢复".to_string());
        }
        if entries.len() >= MAX_BACKUP_ENTRIES {
            return Err("备份文件数量超过恢复安全上限".to_string());
        }
        total = total.saturating_add(entry.size());
        if total > MAX_BACKUP_BYTES {
            return Err("备份内容超过恢复安全上限".to_string());
        }
        entries.push(name);
    }
    if !entries.iter().any(|name| name == FAMILY_FILE)
        || !entries.iter().any(|name| name == SETTINGS_FILE)
    {
        return Err("备份缺少运行目录的必要文件".to_string());
    }
    Ok((manifest, entries))
}

pub fn reveal_backup_folder(store: &RuntimeStore) -> Result<(), String> {
    let folder = store.root().join(BACKUP_DIR);
    fs::create_dir_all(&folder).map_err(|_| "无法打开备份目录".to_string())?;
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("explorer.exe");
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    command
        .arg(folder)
        .spawn()
        .map_err(|_| "无法打开备份目录".to_string())?;
    Ok(())
}

fn import_selected_asset(
    store: &RuntimeStore,
    request: &AssetImportRequest,
    source: &Path,
) -> Result<ImportedAsset, String> {
    let kind = request.kind.as_str();
    let decoded = decode_image(source, kind)?;
    let pet_id = request.pet_id.as_str();
    let mut warnings = Vec::new();
    if !decoded.had_alpha && matches!(kind, "identity" | "action") {
        warnings
            .push("源图没有透明通道，已按透明色键规则处理；建议使用透明 PNG 或 WebP。".to_string());
    }
    if decoded.cyan_key_removed {
        warnings.push("已移除常见青色背景。".to_string());
    }

    let (asset_path, action_id) = match kind {
        "identity" => {
            let path = format!("family/{pet_id}/identity-{}.png", Uuid::new_v4().simple());
            save_png(store, &path, &decoded.image)?;
            update_identity_asset(store, pet_id, &path)?;
            (path, String::new())
        }
        "reference" => {
            let path = format!("family/{pet_id}/references/{}.png", Uuid::new_v4().simple());
            save_png(store, &path, &decoded.image)?;
            append_reference_asset(store, pet_id, &path)?;
            (path, String::new())
        }
        "action" => {
            let action_id = normalize_action_id(request.action_id.as_deref().unwrap_or_default())?;
            let expected_frames = basic_action_frames(&action_id);
            let frame_count = validate_action_strip(&decoded.image, expected_frames)?;
            warnings.extend(crate::materials_tools::imported_action_quality_warnings(store, request, &decoded.image, frame_count));
            // 已有宠物仅覆盖指定动作，绝不重建或降级原完整图集。
            let existing_pet = store.pet_entry(pet_id)?.status == "ready";
            let path = if expected_frames.is_some() && !existing_pet {
                basic_action_path(pet_id, &action_id).expect("basic action path is defined")
            } else {
                format!(
                    "family/{pet_id}/extensions/{}-{}.png",
                    safe_file_component(&action_id), Uuid::new_v4().simple()
                )
            };
            save_png(store, &path, &decoded.image)?;
            if expected_frames.is_some() && !existing_pet {
                update_basic_action_asset(store, pet_id, &action_id)?;
                if !try_finalize_basic_atlas(store, pet_id)? {
                    warnings.push(format!("动作已通过 {frame_count} 帧检查，补齐五个基础动作后会自动合成可播放精灵图。"));
                }
            } else {
                let label =
                    clean_optional_text(request.action_label.as_deref().unwrap_or(&action_id), 40);
                update_extension_action_asset(
                    store,
                    pet_id,
                    &action_id,
                    &label,
                    &path,
                    frame_count,
                )?;
            }
            (path, action_id)
        }
        "story" => {
            let story_id = request.story_id.as_deref().unwrap_or_default();
            let path = format!(
                "pet-state/{pet_id}/story-assets/{}-{}.png",
                safe_file_component(story_id),
                Uuid::new_v4().simple()
            );
            save_png(store, &path, &decoded.image)?;
            append_story_image(store, pet_id, story_id, &path)?;
            (path, String::new())
        }
        "story_draft" | "story_background" => {
            let directory = if kind == "story_background" { "story-backgrounds" } else { "story-assets" };
            let path = format!("pet-state/{pet_id}/{directory}/{}.png", Uuid::new_v4().simple());
            save_png(store, &path, &decoded.image)?;
            (path, String::new())
        }
        "chat_background" => {
            let path = format!(
                "pet-state/{pet_id}/chat-background/{}.png",
                Uuid::new_v4().simple()
            );
            save_png(store, &path, &decoded.image)?;
            update_chat_background(store, pet_id, &path)?;
            (path, String::new())
        }
        _ => return Err("不支持这种素材类型".to_string()),
    };
    Ok(ImportedAsset {
        resource_id: format!("asset-{}", Uuid::new_v4().simple()),
        asset_path,
        file_name: decoded.file_name,
        mime_type: decoded.mime_type,
        width: decoded.width,
        height: decoded.height,
        qa_status: "已通过格式、大小、尺寸和透明规则检查".to_string(),
        warnings,
        action_id,
    })
}

fn decode_image(path: &Path, kind: &str) -> Result<DecodedImage, String> {
    let metadata = fs::metadata(path).map_err(|_| "无法读取所选图片".to_string())?;
    if metadata.len() == 0 || metadata.len() > MAX_UPLOAD_BYTES {
        return Err("图片大小必须在 1 B 到 15 MB 之间".to_string());
    }
    let reader = ImageReader::open(path)
        .map_err(|_| "无法读取所选图片".to_string())?
        .with_guessed_format()
        .map_err(|_| "无法识别图片格式".to_string())?;
    let format = reader
        .format()
        .ok_or_else(|| "无法识别图片格式".to_string())?;
    if kind == "action" && !matches!(format, ImageFormat::Png | ImageFormat::WebP) {
        return Err("动作条只支持 PNG 或 WebP 格式".to_string());
    }
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return Err("只支持 PNG、WebP、JPG 或 JPEG 图片".to_string());
    }
    let image = reader
        .decode()
        .map_err(|_| "图片内容无法解析".to_string())?;
    let width = image.width();
    let height = image.height();
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err("图片尺寸不在允许范围内".to_string());
    }
    let had_alpha = image.color().has_alpha();
    let mut rgba = image.to_rgba8();
    // 已有透明通道的素材可能包含正常的青色细节，不应再套用旧色键规则。
    let cyan_key_removed = if had_alpha || !matches!(kind, "identity" | "action") {
        false
    } else {
        remove_cyan_key(&mut rgba)
    };
    let file_name = path
        .file_name()
        .and_then(|item| item.to_str())
        .map(safe_file_component)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "图片".to_string());
    Ok(DecodedImage {
        image: rgba,
        width,
        height,
        mime_type: "image/png".to_string(),
        file_name,
        had_alpha,
        cyan_key_removed,
    })
}

fn remove_cyan_key(image: &mut RgbaImage) -> bool {
    let mut changed = false;
    for pixel in image.pixels_mut() {
        let [red, green, blue, _] = pixel.0;
        if red < 90 && green > 180 && blue > 180 {
            pixel.0[3] = 0;
            changed = true;
        }
    }
    changed
}

fn validate_action_strip(
    image: &RgbaImage,
    expected_frames: Option<usize>,
) -> Result<usize, String> {
    let width = image.width() as usize;
    let height = image.height() as usize;
    if height != CELL_HEIGHT || width < CELL_WIDTH || !width.is_multiple_of(CELL_WIDTH) {
        return Err(format!(
            "动作条必须是横向精灵条，每帧 {}x{} 像素",
            CELL_WIDTH, CELL_HEIGHT
        ));
    }
    let frames = width / CELL_WIDTH;
    if frames > 8 {
        return Err("动作条最多支持 8 帧".to_string());
    }
    if let Some(expected) = expected_frames {
        if frames != expected {
            return Err(format!(
                "这个基础动作需要 {expected} 帧，当前是 {frames} 帧"
            ));
        }
    }
    for index in 0..frames {
        let left = (index * CELL_WIDTH) as u32;
        let has_content = image
            .view(left, 0, CELL_WIDTH as u32, CELL_HEIGHT as u32)
            .pixels()
            .any(|(_, _, pixel)| pixel.0[3] > 0);
        if !has_content {
            return Err(format!("动作条第 {} 帧为空", index + 1));
        }
    }
    Ok(frames)
}

fn update_identity_asset(
    store: &RuntimeStore,
    pet_id: &str,
    asset_path: &str,
) -> Result<(), String> {
    update_family_pet(store, pet_id, |pet| {
        pet.insert(
            "identity_image".to_string(),
            Value::String(asset_path.to_string()),
        );
        Ok(())
    })
}

fn append_reference_asset(
    store: &RuntimeStore,
    pet_id: &str,
    asset_path: &str,
) -> Result<(), String> {
    update_family_pet(store, pet_id, |pet| {
        let references = pet
            .entry("reference_images".to_string())
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .ok_or_else(|| "参考图数据格式不正确".to_string())?;
        if !references
            .iter()
            .any(|item| item.as_str() == Some(asset_path))
        {
            references.push(Value::String(asset_path.to_string()));
        }
        Ok(())
    })
}

fn update_basic_action_asset(
    store: &RuntimeStore,
    pet_id: &str,
    action_id: &str,
) -> Result<(), String> {
    update_family_pet(store, pet_id, |pet| {
        let actions = pet
            .entry("supported_actions".to_string())
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .ok_or_else(|| "动作数据格式不正确".to_string())?;
        if !actions.iter().any(|item| item.as_str() == Some(action_id)) {
            actions.push(Value::String(action_id.to_string()));
        }
        if let Some(exclusions) = pet.get_mut("draft_action_exclusions").and_then(Value::as_array_mut) {
            exclusions.retain(|id| id.as_str() != Some(action_id));
        }
        pet.insert(
            "action_pack_level".to_string(),
            Value::String("basic".to_string()),
        );
        Ok(())
    })
}

fn update_extension_action_asset(
    store: &RuntimeStore,
    pet_id: &str,
    action_id: &str,
    label: &str,
    asset_path: &str,
    frame_count: usize,
) -> Result<(), String> {
    let display_label = if label.trim().is_empty() {
        crate::runtime::action_label_for_pet(&store.pet_entry(pet_id)?, action_id)
    } else {
        label.to_string()
    };
    update_family_pet(store, pet_id, |pet| {
        let actions = pet
            .entry("supported_actions".to_string())
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .ok_or_else(|| "动作数据格式不正确".to_string())?;
        if !actions.iter().any(|item| item.as_str() == Some(action_id)) {
            actions.push(Value::String(action_id.to_string()));
        }
        let extension_assets = pet
            .entry("extension_assets".to_string())
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .ok_or_else(|| "扩展动作数据格式不正确".to_string())?;
        let durations = extension_assets.iter()
            .find(|asset| asset.get("id").and_then(Value::as_str) == Some(action_id))
            .and_then(|asset| asset.get("durations").and_then(Value::as_array))
            .filter(|values| values.len() == frame_count && values.iter().all(|value| value.as_u64().is_some_and(|duration| duration > 0)))
            .map(|values| values.iter().filter_map(Value::as_u64).collect::<Vec<_>>())
            .unwrap_or_else(|| {
                let standard = atlas_action(action_id).map(|(_, durations)| durations).unwrap_or_default();
                (0..frame_count).map(|index| standard.get(index).copied().unwrap_or(180)).collect()
            });
        let payload = json!({
            "id": action_id,
            "label": display_label,
            "strip": asset_path,
            "frames": frame_count,
            "durations": durations
        });
        if let Some(existing) = extension_assets
            .iter_mut()
            .find(|item| item.get("id").and_then(Value::as_str) == Some(action_id))
        {
            *existing = payload;
        } else {
            extension_assets.push(payload);
        }
        Ok(())
    })
}

fn try_finalize_basic_atlas(store: &RuntimeStore, pet_id: &str) -> Result<bool, String> {
    let root = store.root();
    let pet = store.pet_entry(pet_id)?;
    if !BASIC_ACTIONS.iter().all(|(action_id, _)| {
        !(pet.status == "draft" && pet.draft_action_exclusions.iter().any(|id| id.as_str() == *action_id))
            && basic_action_path(pet_id, action_id)
            .map(|path| root.join(path).is_file())
            .unwrap_or(false)
    }) {
        return Ok(false);
    }
    let mut atlas = RgbaImage::new(
        (CELL_WIDTH * 8) as u32,
        (CELL_HEIGHT * BASIC_ACTIONS.len()) as u32,
    );
    for (row, (action_id, _)) in BASIC_ACTIONS.iter().enumerate() {
        let path =
            root.join(basic_action_path(pet_id, action_id).expect("basic action path is defined"));
        let strip = image::open(path)
            .map_err(|_| "无法重新读取已导入的动作条".to_string())?
            .to_rgba8();
        imageops::overlay(&mut atlas, &strip, 0, (row * CELL_HEIGHT) as i64);
    }
    let sprite_path = format!("family/{pet_id}/spritesheet.png");
    save_png(store, &sprite_path, &atlas)?;
    update_family_pet(store, pet_id, |pet| {
        pet.insert(
            "spritesheet".to_string(),
            Value::String(sprite_path.clone()),
        );
        pet.insert("status".to_string(), Value::String("ready".to_string()));
        pet.insert(
            "action_pack_level".to_string(),
            Value::String("basic".to_string()),
        );
        Ok(())
    })?;
    Ok(true)
}

fn update_chat_background(
    store: &RuntimeStore,
    pet_id: &str,
    asset_path: &str,
) -> Result<(), String> {
    let relative = format!("pet-state/{pet_id}/chat-ui-settings.json");
    let mut value = if store.root().join(&relative).is_file() {
        store.read_value(&relative)?
    } else {
        json!({"version": 1, "background_opacity": 0.26})
    };
    let object = value
        .as_object_mut()
        .ok_or_else(|| "聊天外观数据格式不正确".to_string())?;
    object.insert(
        "background_image".to_string(),
        Value::String(asset_path.to_string()),
    );
    object.insert("updated_at".to_string(), Value::String(now_text()));
    store.write_value(&relative, &value)
}

fn append_story_image(
    store: &RuntimeStore,
    pet_id: &str,
    story_id: &str,
    asset_path: &str,
) -> Result<(), String> {
    let mut value = stories_value(store, pet_id)?;
    let story = value
        .get_mut("entries")
        .and_then(Value::as_array_mut)
        .and_then(|entries| {
            entries
                .iter_mut()
                .find(|entry| entry.get("id").and_then(Value::as_str) == Some(story_id))
        })
        .ok_or_else(|| "没有找到这段故事".to_string())?;
    let object = story
        .as_object_mut()
        .ok_or_else(|| "故事条目格式不正确".to_string())?;
    let images = object
        .entry("image_refs".to_string())
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or_else(|| "故事图片数据格式不正确".to_string())?;
    images.push(Value::String(asset_path.to_string()));
    object.insert("updated_at".to_string(), Value::String(now_text()));
    store.write_value(&stories_relative(pet_id), &value)
}

fn update_family_pet(
    store: &RuntimeStore,
    pet_id: &str,
    update: impl FnOnce(&mut Map<String, Value>) -> Result<(), String>,
) -> Result<(), String> {
    let mut family = family_value(store)?;
    let pet = family
        .get_mut("pets")
        .and_then(Value::as_array_mut)
        .and_then(|pets| {
            pets.iter_mut()
                .find(|pet| pet.get("id").and_then(Value::as_str) == Some(pet_id))
        })
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "没有找到这个宠物档案".to_string())?;
    update(pet)?;
    family
        .as_object_mut()
        .expect("family root checked")
        .insert("updated_at".to_string(), Value::String(now_text()));
    store.write_value(FAMILY_FILE, &family)
}

fn family_value(store: &RuntimeStore) -> Result<Value, String> {
    store.read_value(FAMILY_FILE)
}

fn stories_value(store: &RuntimeStore, pet_id: &str) -> Result<Value, String> {
    let relative = stories_relative(pet_id);
    if store.root().join(&relative).is_file() {
        store.read_value(&relative)
    } else {
        Ok(json!({"version": 1, "entries": [], "updated_at": now_text()}))
    }
}

fn story_exists(store: &RuntimeStore, pet_id: &str, story_id: &str) -> Result<bool, String> {
    Ok(stories_value(store, pet_id)?
        .get("entries")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .any(|entry| entry.get("id").and_then(Value::as_str) == Some(story_id))
        })
        .unwrap_or(false))
}

fn stories_relative(pet_id: &str) -> String {
    format!("pet-state/{pet_id}/pet-stories.json")
}

pub(crate) fn basic_action_path(pet_id: &str, action_id: &str) -> Option<String> {
    basic_action_frames(action_id).map(|_| format!("family/{pet_id}/basic-actions/{action_id}.png"))
}

fn basic_action_frames(action_id: &str) -> Option<usize> {
    BASIC_ACTIONS
        .iter()
        .find(|(id, _)| *id == action_id)
        .map(|(_, frames)| *frames)
}

fn normalize_action_id(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 80 {
        return Err("请填写动作标识".to_string());
    }
    if !value
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | ':'))
    {
        return Err("动作标识只能使用英文、数字、短横线、下划线或冒号".to_string());
    }
    Ok(value.to_string())
}

fn safe_file_component(value: &str) -> String {
    let result: String = value
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
        .take(96)
        .collect();
    if result.is_empty() {
        "asset".to_string()
    } else {
        result
    }
}

fn save_png(store: &RuntimeStore, relative: &str, image: &RgbaImage) -> Result<(), String> {
    let destination = store.root().join(relative);
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|_| "无法准备素材目录".to_string())?;
    }
    let temporary = destination.with_extension(format!("tmp-{}", Uuid::new_v4().simple()));
    image
        .save_with_format(&temporary, ImageFormat::Png)
        .map_err(|_| "无法保存已检查的图片".to_string())?;
    let replace_result = store.replace_runtime_file(relative, &temporary);
    let _ = fs::remove_file(temporary);
    replace_result.map_err(|_| "无法保存已检查的图片".to_string())
}

fn backup_path(store: &RuntimeStore, id: &str) -> Result<PathBuf, String> {
    let folder = store.root().join(BACKUP_DIR);
    fs::create_dir_all(&folder).map_err(|_| "无法准备备份目录".to_string())?;
    Ok(folder.join(format!("{id}.zip")))
}

fn write_backup_archive(
    store: &RuntimeStore,
    id: &str,
    create_error: &str,
    write_contents: impl FnOnce(&mut ZipWriter<fs::File>, SimpleFileOptions) -> Result<(), String>,
) -> Result<u64, String> {
    let backup_path = backup_path(store, id)?;
    let temporary = backup_path.with_extension(format!("zip.tmp-{}", Uuid::new_v4().simple()));
    let relative = format!("{BACKUP_DIR}/{id}.zip");
    let result = (|| {
        let file = fs::File::create(&temporary).map_err(|_| create_error.to_string())?;
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        write_contents(&mut zip, options)?;
        let file = zip.finish().map_err(|_| "无法完成备份文件".to_string())?;
        file.sync_all()
            .map_err(|_| "无法同步备份文件".to_string())?;
        store.replace_runtime_file(&relative, &temporary)?;
        fs::metadata(&backup_path)
            .map(|metadata| metadata.len())
            .map_err(|_| "无法读取备份文件".to_string())
    })();
    let _ = fs::remove_file(temporary);
    result
}

fn write_zip_json(
    zip: &mut ZipWriter<fs::File>,
    path: &str,
    value: &Value,
    options: SimpleFileOptions,
) -> Result<(), String> {
    zip.start_file(path, options)
        .map_err(|_| "无法写入备份文件".to_string())?;
    let bytes = serde_json::to_vec_pretty(value).map_err(|_| "无法整理备份数据".to_string())?;
    zip.write_all(&bytes)
        .map_err(|_| "无法写入备份文件".to_string())?;
    zip.write_all(b"\n")
        .map_err(|_| "无法写入备份文件".to_string())
}

fn write_zip_runtime_file(
    zip: &mut ZipWriter<fs::File>,
    store: &RuntimeStore,
    relative: &str,
    options: SimpleFileOptions,
) -> Result<(), String> {
    let source = store.root().join(backup_source_relative(store, relative));
    if !source.is_file() {
        return Ok(());
    }
    let metadata = fs::metadata(&source).map_err(|_| "无法读取备份内容".to_string())?;
    if metadata.len() > MAX_UPLOAD_BYTES {
        return Err("单个备份素材超过安全大小上限".to_string());
    }
    zip.start_file(relative, options)
        .map_err(|_| "无法写入备份文件".to_string())?;
    let mut input = fs::File::open(source).map_err(|_| "无法读取备份内容".to_string())?;
    std::io::copy(&mut input, zip).map_err(|_| "无法写入备份文件".to_string())?;
    Ok(())
}

fn personal_backup_paths(
    store: &RuntimeStore,
    include_chats: bool,
    include_reminders: bool,
    include_companion: bool,
    include_stories: bool,
) -> Result<Vec<String>, String> {
    let mut paths = BTreeSet::new();
    paths.extend(backup_asset_paths(store, include_stories, include_chats)?);
    let settings = store.settings_value()?;
    if let Some(background) = settings.get("panel_background").and_then(Value::as_str).filter(|value| !value.is_empty()) {
        if !is_panel_background_path(background) || store.runtime_asset(background).is_err() {
            return Err("工作台背景图片不可读取，请重新选择后再备份".into());
        }
        crate::appearance::image_bytes(&store.root().join(background)).map_err(|_| "工作台背景图片不可读取，请重新选择后再备份")?;
        paths.insert(background.to_string());
    }
    for pet in store.family()?.pets {
        if include_chats {
            paths.insert(format!("pet-state/{}/chat-memory.json", pet.id));
            paths.insert(format!("pet-state/{}/memory-summary.json", pet.id));
            paths.insert(format!("pet-state/{}/memory-learning.json", pet.id));
            paths.insert(format!("pet-state/{}/chat-ui-settings.json", pet.id));
        }
        if include_companion {
            paths.insert(format!("pet-state/{}/companion-state.json", pet.id));
        }
        if include_stories {
            paths.insert(format!("pet-state/{}/pet-stories.json", pet.id));
            paths.insert(format!("pet-state/{}/story-editor-settings.json", pet.id));
        }
    }
    if include_reminders {
        paths.insert(TODOS_FILE.to_string());
        paths.insert(REMINDER_HISTORY_FILE.to_string());
    }
    Ok(paths
        .into_iter()
        .filter(|path| {
            store
                .root()
                .join(backup_source_relative(store, path))
                .is_file()
        })
        .collect())
}

fn backup_source_relative<'a>(store: &RuntimeStore, relative: &'a str) -> &'a str {
    if store.root().join(relative).is_file() {
        return relative;
    }
    // 与运行期相同：仅蛋黄的旧全局记录可作为按宠物隔离记录的来源。
    match relative {
        "pet-state/danhuang/chat-memory.json" => "danhuang-chat-memory.json",
        "pet-state/danhuang/memory-summary.json" => "danhuang-memory-summary.json",
        "pet-state/danhuang/companion-state.json" => "companion-state.json",
        _ => relative,
    }
}

fn ensure_backup_payload_size(
    store: &RuntimeStore,
    paths: &[String],
    family: &Value,
    settings: &Value,
) -> Result<(), String> {
    let family_bytes = serde_json::to_vec(family).map_err(|_| "无法整理备份数据".to_string())?;
    let settings_bytes =
        serde_json::to_vec(settings).map_err(|_| "无法整理备份数据".to_string())?;
    let mut total = (family_bytes.len() + settings_bytes.len()) as u64;
    for relative in paths {
        let metadata = fs::metadata(store.root().join(backup_source_relative(store, relative)))
            .map_err(|_| "无法读取备份内容".to_string())?;
        if metadata.len() > MAX_UPLOAD_BYTES {
            return Err("单个备份素材超过安全大小上限".to_string());
        }
        total = total
            .checked_add(metadata.len())
            .ok_or_else(|| "备份内容超过安全大小上限".to_string())?;
        if total > MAX_BACKUP_BYTES {
            return Err("所选内容超过个人备份安全上限，请减少图片或记录后重试".to_string());
        }
    }
    Ok(())
}

fn backup_asset_paths(
    store: &RuntimeStore,
    include_stories: bool,
    include_chat_appearance: bool,
) -> Result<Vec<String>, String> {
    let family = store.family()?;
    let mut paths = HashSet::new();
    for pet in family.pets {
        for asset in [pet.identity_image, pet.spritesheet] {
            if is_asset_path(&asset) {
                paths.insert(asset);
            }
        }
        for asset in pet.reference_images {
            if is_asset_path(&asset) {
                paths.insert(asset);
            }
        }
        for asset in pet.extension_assets {
            if is_asset_path(&asset.strip) {
                paths.insert(asset.strip);
            }
        }
        for (action_id, _) in BASIC_ACTIONS {
            if let Some(path) = basic_action_path(&pet.id, action_id) {
                if store.root().join(&path).is_file() {
                    paths.insert(path);
                }
            }
        }
        if include_chat_appearance {
            let chat_ui = format!("pet-state/{}/chat-ui-settings.json", pet.id);
            if let Ok(value) = store.read_value(&chat_ui) {
                let background = value
                    .get("background_image")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if is_asset_path(background) {
                    paths.insert(background.to_string());
                }
            }
        }
        if include_stories {
            let editor_settings = format!("pet-state/{}/story-editor-settings.json", pet.id);
            if let Ok(value) = store.read_value(&editor_settings) {
                if let Some(background) = value.get("background_image").and_then(Value::as_str) {
                    if is_asset_path(background) {
                        paths.insert(background.to_string());
                    }
                }
            }
            let stories = stories_value(store, &pet.id)?;
            if let Some(entries) = stories.get("entries").and_then(Value::as_array) {
                for entry in entries {
                    for image in entry
                        .get("image_refs")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        if is_asset_path(image) {
                            paths.insert(image.to_string());
                        }
                    }
                }
            }
        }
    }
    if paths.iter().any(|path| !is_restorable_path(path)) {
        return Err("已登记素材的目录不支持备份恢复，请先重新导入该素材".to_string());
    }
    Ok(paths.into_iter().collect())
}

// 新旧Tk/Vue图片目录共用白名单，导出、检查与恢复必须接受同一组路径。
fn is_pet_state_asset_tail(tail: &str) -> bool {
    ["story-assets/", "story-images/", "chat-background/", "chat-backgrounds/", "story-backgrounds/"]
        .iter()
        .any(|directory| tail.starts_with(directory))
        && is_asset_path(tail)
}

fn is_panel_background_path(path: &str) -> bool {
    let Some(name) = path.strip_prefix("panel-background/") else { return false; };
    if name.contains('/') || name.contains('\\') || !is_asset_path(path) { return false; }
    let Some(stem) = Path::new(name).file_stem().and_then(|value| value.to_str()) else { return false; };
    Uuid::parse_str(stem).is_ok()
}

fn is_asset_path(value: &str) -> bool {
    let normalized = value.replace('\\', "/");
    if normalized.is_empty()
        || normalized.starts_with('/')
        || normalized.contains("..")
        || normalized.contains(':')
        || Path::new(&normalized)
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return false;
    }
    matches!(
        Path::new(&normalized)
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "png" | "jpg" | "jpeg" | "webp"
    )
}

fn read_zip_json(archive: &mut ZipArchive<fs::File>, name: &str) -> Result<Value, String> {
    let mut file = archive
        .by_name(name)
        .map_err(|_| "备份缺少说明文件".to_string())?;
    if file.size() > MAX_JSON_BYTES {
        return Err("备份说明超过安全大小上限".to_string());
    }
    let mut raw = String::new();
    file.read_to_string(&mut raw)
        .map_err(|_| "备份说明无法读取".to_string())?;
    serde_json::from_str(&raw).map_err(|_| "备份说明格式不正确".to_string())
}

fn is_restorable_path(path: &str) -> bool {
    if path.contains("..") || path.starts_with('/') || path.contains(':') {
        return false;
    }
    if Path::new(path)
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return false;
    }
    if matches!(
        path,
        FAMILY_FILE | SETTINGS_FILE | TODOS_FILE | REMINDER_HISTORY_FILE
    ) {
        return true;
    }
    if path == "spritesheet.webp"
        || path.starts_with("references/")
        || path.starts_with("family/")
        || path.starts_with("family-references/")
    {
        return is_asset_path(path);
    }
    if path.starts_with("panel-background/") { return is_panel_background_path(path); }
    let Some(relative) = path.strip_prefix("pet-state/") else {
        return false;
    };
    let Some((pet_id, tail)) = relative.split_once('/') else {
        return false;
    };
    if validate_pet_id(pet_id).is_err() {
        return false;
    }
    matches!(tail, "memory-summary.json" | "memory-learning.json" | "chat-memory.json"
        | "companion-state.json" | "chat-ui-settings.json" | "pet-stories.json"
        | "story-editor-settings.json") || is_pet_state_asset_tail(tail)
}

fn validate_staged_restore(staging: &Path, entries: &[String]) -> Result<(), String> {
    let family: Value = read_json_file(staging.join(FAMILY_FILE))?;
    let settings: Value = read_json_file(staging.join(SETTINGS_FILE))?;
    if !settings.is_object() {
        return Err("备份中的核心数据格式不正确".to_string());
    }
    if let Some(background) = settings.get("panel_background").and_then(Value::as_str).filter(|value| !value.is_empty()) {
        if !is_panel_background_path(background) { return Err("备份中的工作台背景路径不正确".into()); }
        validate_backup_asset(staging, background)?;
    }
    let parsed_family: PetFamilyFile =
        serde_json::from_value(family).map_err(|_| "备份中的宠物清单格式不正确".to_string())?;
    let mut pet_ids = HashSet::new();
    for pet in &parsed_family.pets {
        validate_pet_id(&pet.id).map_err(|_| "备份中的宠物标识不正确".to_string())?;
        if !pet_ids.insert(pet.id.clone()) {
            return Err("备份中的宠物标识重复".to_string());
        }
        validate_backup_asset(staging, &pet.identity_image)?;
        validate_backup_asset(staging, &pet.spritesheet)?;
        for reference in &pet.reference_images {
            validate_backup_asset(staging, reference)?;
        }
        for extension in &pet.extension_assets {
            normalize_action_id(&extension.id)
                .map_err(|_| "备份中的扩展动作标识不正确".to_string())?;
            validate_backup_asset(staging, &extension.strip)?;
        }
    }
    if !parsed_family.current_pet_id.trim().is_empty()
        && !pet_ids.contains(&parsed_family.current_pet_id)
    {
        return Err("备份中的当前宠物不在宠物清单内".to_string());
    }
    if let Some(current_pet_id) = settings.get("current_pet_id").and_then(Value::as_str) {
        if !current_pet_id.trim().is_empty() && !pet_ids.contains(current_pet_id) {
            return Err("备份中的当前宠物设置不正确".to_string());
        }
    }

    for name in entries {
        if is_panel_background_path(name) { validate_backup_asset(staging, name)?; continue; }
        if matches!(name.as_str(), TODOS_FILE | REMINDER_HISTORY_FILE) {
            validate_backup_json(staging, name)?;
            continue;
        }
        let Some(relative) = name.strip_prefix("pet-state/") else {
            continue;
        };
        let Some((pet_id, tail)) = relative.split_once('/') else {
            return Err("备份中的宠物状态路径不正确".to_string());
        };
        if !pet_ids.contains(pet_id) {
            return Err("备份中存在不属于宠物清单的状态数据".to_string());
        }
        match tail {
            "chat-memory.json" | "memory-summary.json" | "memory-learning.json" | "companion-state.json" => {
                validate_backup_json(staging, name)?;
            }
            "chat-ui-settings.json" | "story-editor-settings.json" => {
                let value = validate_backup_json(staging, name)?;
                if let Some(path) = value.get("background_image").and_then(Value::as_str) {
                    validate_backup_asset(staging, path)?;
                }
            }
            "pet-stories.json" => {
                let value = validate_backup_json(staging, name)?;
                validate_story_image_references(staging, &value)?;
            }
            _ if is_pet_state_asset_tail(tail) => {
                validate_backup_asset(staging, name)?;
            }
            _ => return Err("备份中的宠物状态文件不允许恢复".to_string()),
        }
    }
    Ok(())
}

fn validate_backup_json(staging: &Path, relative: &str) -> Result<Value, String> {
    let value = read_json_file(staging.join(relative))?;
    if !value.is_object() {
        return Err("备份中的状态数据格式不正确".to_string());
    }
    if relative.rsplit('/').next() == Some("memory-learning.json") {
        crate::memory::validate_backup_value(&value)?;
    }
    let array_field = match relative.rsplit('/').next().unwrap_or(relative) {
        TODOS_FILE => Some("items"),
        REMINDER_HISTORY_FILE => Some("events"),
        "chat-memory.json" => Some("messages"),
        "pet-stories.json" => Some("entries"),
        _ => None,
    };
    if let Some(field) = array_field {
        let entries = value
            .get(field)
            .and_then(Value::as_array)
            .ok_or_else(|| "备份中的记录列表格式不正确".to_string())?;
        if entries.iter().any(|entry| !entry.is_object()) {
            return Err("备份中的记录项目格式不正确".to_string());
        }
    }
    Ok(value)
}

fn validate_story_image_references(staging: &Path, value: &Value) -> Result<(), String> {
    let entries = value
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(|| "备份中的故事数据格式不正确".to_string())?;
    for story in entries {
        let Some(images_value) = story.get("image_refs") else {
            continue;
        };
        let images = images_value
            .as_array()
            .ok_or_else(|| "备份中的故事图片数据格式不正确".to_string())?;
        for image in images {
            let path = image
                .as_str()
                .ok_or_else(|| "备份中的故事图片数据格式不正确".to_string())?;
            validate_backup_asset(staging, path)?;
        }
    }
    Ok(())
}

fn validate_backup_asset(staging: &Path, path: &str) -> Result<(), String> {
    if path.trim().is_empty() {
        return Ok(());
    }
    if !is_asset_path(path) {
        return Err("备份中的素材路径不安全".to_string());
    }
    let root = staging
        .canonicalize()
        .map_err(|_| "恢复暂存目录不可用".to_string())?;
    let candidate = root
        .join(path)
        .canonicalize()
        .map_err(|_| "备份缺少被引用的素材".to_string())?;
    if !candidate.starts_with(&root) || !candidate.is_file() {
        return Err("备份中的素材路径越过恢复目录".to_string());
    }
    let metadata = fs::metadata(&candidate).map_err(|_| "备份中的素材无法读取".to_string())?;
    if metadata.len() > MAX_UPLOAD_BYTES {
        return Err("备份中的单个素材超过安全大小上限".to_string());
    }
    let reader = ImageReader::open(&candidate)
        .map_err(|_| "备份中的素材无法读取".to_string())?
        .with_guessed_format()
        .map_err(|_| "备份中的素材格式不正确".to_string())?;
    let format = reader
        .format()
        .ok_or_else(|| "备份中的素材格式不正确".to_string())?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return Err("备份中的素材格式不受支持".to_string());
    }
    let (width, height) = reader
        .into_dimensions()
        .map_err(|_| "备份中的素材无法解析".to_string())?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err("备份中的素材尺寸超过安全上限".to_string());
    }
    Ok(())
}

fn read_json_file(path: PathBuf) -> Result<Value, String> {
    let metadata = fs::metadata(&path).map_err(|_| "备份中的 JSON 无法读取".to_string())?;
    if metadata.len() > MAX_JSON_BYTES {
        return Err("备份中的 JSON 超过安全大小上限".to_string());
    }
    let raw = fs::read_to_string(path).map_err(|_| "备份中的 JSON 无法读取".to_string())?;
    serde_json::from_str(&raw).map_err(|_| "备份中的 JSON 格式不正确".to_string())
}

pub(crate) fn default_clean_settings() -> Value {
    json!({
        "version": 1,
        "current_pet_id": "",
        "scale": 0.46,
        "opacity": 1.0,
        "animation_speed": 0.5,
        "always_on_top": true,
        "keep_on_screen": true,
        "lock_size_across_monitors": true,
        "bubble_style": "thought",
        "bubble_fill": "#fffaf0",
        "bubble_outline": "#d59a4d",
        "bubble_text": "#473629",
        "bubble_duration": 5.0,
        "talk_enabled": true,
        "talk_interval": 180.0,
        "talk_after_interaction_delay": 0.8,
        "roam_enabled": true,
        "roam_interval": 22.0,
        "roam_speed": 2.4,
        "roam_distance": 180.0,
        "roam_allow_center": false,
        "roam_current_monitor_only": false,
        "multi_monitor_roam": true,
        "primary_monitor_edge_only": true,
        "secondary_monitor_full_roam": true,
        "drag_sensitivity": 0.9,
        "inertia": 0.72,
        "idle_action_interval": 45.0,
        "panel_theme": "clear",
        "panel_advanced": false,
        "quick_menu_actions": [],
        "ai_enabled": true,
        "ai_fallback_enabled": true
    })
}

pub fn story_summary_from_value(store: &RuntimeStore, value: &Value) -> StorySummary {
    let registered_images = value.get("image_refs").and_then(Value::as_array);
    let thumbnail_asset = registered_images.and_then(|images| images.first())
        .and_then(Value::as_str).and_then(|path| store.existing_asset_relative(path));
    let image_count = registered_images.into_iter().flatten().filter(|image| image.is_string()).count();
    let image_assets = registered_images
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|path| store.existing_asset_relative(path))
        .collect::<Vec<_>>();
    StorySummary {
        id: value
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        story_type: value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("story")
            .to_string(),
        title: value
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("未命名故事")
            .to_string(),
        content: value
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        summary: value
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        role_prompt: value
            .get("role_prompt")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        image_count,
        thumbnail_asset,
        image_assets,
        created_at: value
            .get("created_at")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        updated_at: value
            .get("updated_at")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        pinned: value
            .get("pinned")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

#[cfg(test)]
mod tk_material_compat_tests {
    use super::*;
    use crate::models::PetProfileInput;

    fn fixture() -> RuntimeStore {
        let store = RuntimeStore::temp_test("material-compat");
        fs::create_dir_all(store.root().join("family/qa-pet/basic")).unwrap();
        store.write_value(FAMILY_FILE, &json!({"current_pet_id":"qa-pet","pets":[{
            "id":"qa-pet","display_name":"虚构资料样本","status":"draft","notes":"旧说明样本","unknown_marker":"应保留",
            "supported_actions":["idle","running-right","running-left","waving","jumping"],"extension_assets":[]
        }]})).unwrap();
        store.write_value(SETTINGS_FILE, &json!({})).unwrap();
        store
    }

    #[test]
    fn tk_material_notes_fallback_is_read_only_and_explicit_description_wins() {
        let store = fixture();
        let before = fs::read(store.root().join(FAMILY_FILE)).unwrap();
        let pet = store.pet_entry("qa-pet").unwrap();
        assert_eq!(store.pet_summary(&pet).description, "旧说明样本");
        assert_eq!(fs::read(store.root().join(FAMILY_FILE)).unwrap(), before);
        for (description, expected) in [(Value::Null, "旧说明样本"), (json!(""), ""), (json!("新版说明"), "新版说明")] {
            update_family_pet(&store, "qa-pet", |pet| { pet.insert("description".into(), description); Ok(()) }).unwrap();
            assert_eq!(store.pet_summary(&store.pet_entry("qa-pet").unwrap()).description, expected);
        }
        let updated = store.update_pet_profile(PetProfileInput { pet_id:"qa-pet".into(), display_name:"虚构资料样本".into(), species:"猫".into(), description:String::new(), category_group:String::new(), category:String::new(), category_subtype:String::new(), category_detail:String::new() }).unwrap();
        assert_eq!(updated.description, "");
        let saved = store.read_value(FAMILY_FILE).unwrap();
        assert_eq!(saved["pets"][0]["notes"], "旧说明样本");
        assert_eq!(saved["pets"][0]["unknown_marker"], "应保留");
        assert_eq!(store.pet_summary(&store.pet_entry("qa-pet").unwrap()).description, "");
    }

    #[test]
    fn story_thumbnail_keeps_first_registered_reference_and_does_not_expose_bad_paths() {
        let store = fixture();
        let valid = "pet-state/qa-pet/story-assets/valid.png";
        fs::create_dir_all(store.root().join("pet-state/qa-pet/story-assets")).unwrap();
        fs::write(store.root().join(valid), b"registered path test fixture").unwrap();
        let missing = "pet-state/qa-pet/story-assets/missing.png";
        for first in [json!(missing), Value::Null, json!("C:\\private\\photo.png"), json!("../private.png")] {
            let value = json!({"image_refs":[first, valid]});
            let original = value.clone();
            let summary = story_summary_from_value(&store, &value);
            assert_eq!(summary.thumbnail_asset, None);
            assert_eq!(summary.image_assets, vec![valid]);
            assert_eq!(summary.image_count, if value["image_refs"][0].is_string() { 2 } else { 1 });
            let response = serde_json::to_string(&summary).unwrap();
            assert!(!response.contains("private") && !response.contains("missing.png"));
            assert_eq!(value, original);
        }
        let good = story_summary_from_value(&store, &json!({"image_refs":[valid, missing]}));
        assert_eq!(good.thumbnail_asset.as_deref(), Some(valid));
        assert_eq!(good.image_count, 2);
        let empty = story_summary_from_value(&store, &json!({"image_refs":[]}));
        assert_eq!(empty.thumbnail_asset, None);
        assert_eq!(empty.image_count, 0);
    }

    #[test]
    fn tk_material_legacy_identity_fallback_is_registered_and_read_only() {
        let store = fixture();
        let valid = "family/qa-pet/Canonical/portrait.png";
        fs::create_dir_all(store.root().join("family/qa-pet/Canonical")).unwrap();
        fs::write(store.root().join(valid), b"asset path test fixture").unwrap();
        fs::write(store.root().join("family/qa-pet/identity.txt"), b"not an image").unwrap();
        let outside = store.root().parent().unwrap().join(format!("identity-{}.png", Uuid::new_v4()));
        fs::write(&outside, b"outside test fixture").unwrap();
        update_family_pet(&store, "qa-pet", |pet| {
            pet.insert("reference_images".into(), json!([outside.to_string_lossy(), "../identity-outside.png", "family/qa-pet/identity-missing.png", "family/qa-pet/identity.txt", valid.replace('/', "\\")])); Ok(())
        }).unwrap();
        let before = fs::read(store.root().join(FAMILY_FILE)).unwrap();
        assert_eq!(store.pet_entry("qa-pet").unwrap().identity_image, valid);
        assert_eq!(fs::read(store.root().join(FAMILY_FILE)).unwrap(), before);
        for (identity, expected) in [(Value::Null, valid), (json!(""), ""), (json!("family/qa-pet/explicit.png"), "family/qa-pet/explicit.png")] {
            update_family_pet(&store, "qa-pet", |pet| { pet.insert("identity_image".into(), identity); Ok(()) }).unwrap();
            assert_eq!(store.pet_entry("qa-pet").unwrap().identity_image, expected);
        }
    }

    #[test]
    fn tk_material_extension_preserves_valid_timing_and_uses_known_defaults() {
        let store = fixture();
        update_extension_action_asset(&store, "qa-pet", "sleeping", "睡觉", "family/qa-pet/sleeping.png", 3).unwrap();
        assert_eq!(store.pet_entry("qa-pet").unwrap().extension_assets[0].durations, vec![420,480,460]);
        update_family_pet(&store, "qa-pet", |pet| { pet["extension_assets"][0]["durations"] = json!([777,888,999]); Ok(()) }).unwrap();
        update_extension_action_asset(&store, "qa-pet", "sleeping", "睡觉", "family/qa-pet/sleeping-new.png", 3).unwrap();
        assert_eq!(store.pet_entry("qa-pet").unwrap().extension_assets[0].durations, vec![777,888,999]);
        update_extension_action_asset(&store, "qa-pet", "sleeping", "睡觉", "family/qa-pet/sleeping-new.png", 2).unwrap();
        assert_eq!(store.pet_entry("qa-pet").unwrap().extension_assets[0].durations, vec![420,480]);
        update_family_pet(&store, "qa-pet", |pet| { pet["extension_assets"][0]["durations"] = json!([0,99]); Ok(()) }).unwrap();
        update_extension_action_asset(&store, "qa-pet", "sleeping", "睡觉", "family/qa-pet/sleeping-new.png", 2).unwrap();
        assert_eq!(store.pet_entry("qa-pet").unwrap().extension_assets[0].durations, vec![420,480]);
        update_extension_action_asset(&store, "qa-pet", "custom:qa", "自定义测试", "family/qa-pet/custom.png", 2).unwrap();
        assert_eq!(store.pet_entry("qa-pet").unwrap().extension_assets[1].durations, vec![180,180]);
    }

    #[test]
    fn tk_material_draft_exclusion_blocks_old_files_until_explicit_reimport() {
        let store = fixture();
        for (action_id, frames) in BASIC_ACTIONS {
            let path = store.root().join(basic_action_path("qa-pet", action_id).unwrap());
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            // 仅为解码/状态流的像素测试夹具，不作为宠物外观验收。
            RgbaImage::from_pixel((CELL_WIDTH * frames) as u32, CELL_HEIGHT as u32, image::Rgba([1,2,3,255])).save(path).unwrap();
        }
        assert_eq!(pet_setup_status(&store, "qa-pet").unwrap().basic_action_count, 5);
        update_family_pet(&store, "qa-pet", |pet| { pet.insert("draft_action_exclusions".into(), json!(["idle","custom:keep"])); Ok(()) }).unwrap();
        let idle_path = store.root().join(basic_action_path("qa-pet", "idle").unwrap());
        let original = fs::read(&idle_path).unwrap();
        assert_eq!(pet_setup_status(&store, "qa-pet").unwrap().basic_action_count, 4);
        assert!(!try_finalize_basic_atlas(&store, "qa-pet").unwrap());
        assert!(!store.root().join("family/qa-pet/spritesheet.png").exists());
        assert_eq!(fs::read(&idle_path).unwrap(), original);
        update_basic_action_asset(&store, "qa-pet", "idle").unwrap();
        assert_eq!(store.pet_entry("qa-pet").unwrap().draft_action_exclusions, vec!["custom:keep"]);
        assert_eq!(pet_setup_status(&store, "qa-pet").unwrap().basic_action_count, 5);
        assert!(try_finalize_basic_atlas(&store, "qa-pet").unwrap());
        update_family_pet(&store, "qa-pet", |pet| { pet.insert("draft_action_exclusions".into(), json!(["idle"])); Ok(()) }).unwrap();
        assert_eq!(pet_setup_status(&store, "qa-pet").unwrap().basic_action_count, 5);
        assert_eq!(fs::read(&idle_path).unwrap(), original);
    }
}

#[cfg(test)]
mod material_tests {
    use super::*;

    fn isolated_store() -> RuntimeStore {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/material-tests")
            .join(Uuid::new_v4().simple().to_string());
        fs::create_dir_all(root.join("family/pet-a")).unwrap();
        let store = RuntimeStore::for_test(root);
        let mut settings = default_clean_settings();
        settings["quick_menu_actions"] = json!(["idle", "waving"]);
        store.write_value(SETTINGS_FILE, &settings).unwrap();
        store.write_value(FAMILY_FILE, &json!({
            "version": 1, "current_pet_id": "pet-a", "pets": [
                { "id": "pet-a", "status": "ready", "display_name": "测试伙伴",
                  "spritesheet": "family/pet-a/atlas.png", "action_pack_level": "basic",
                  "reference_images": ["family/pet-a/reference.png"],
                  "supported_actions": ["idle", "running-right", "running-left", "waving", "jumping"],
                  "extension_assets": [{ "id": "idle", "strip": "family/pet-a/override.png", "frames": 6 }] },
                { "id": "pet-b", "status": "draft", "reference_images": ["family/pet-a/reference.png"] }
            ]
        })).unwrap();
        RgbaImage::from_pixel((CELL_WIDTH * 8) as u32, (CELL_HEIGHT * 5) as u32, image::Rgba([20, 40, 60, 255]))
            .save(store.root().join("family/pet-a/atlas.png")).unwrap();
        RgbaImage::from_pixel((CELL_WIDTH * 6) as u32, CELL_HEIGHT as u32, image::Rgba([90, 70, 30, 255]))
            .save(store.root().join("family/pet-a/override.png")).unwrap();
        RgbaImage::from_pixel(2, 2, image::Rgba([80, 80, 80, 255]))
            .save(store.root().join("family/pet-a/reference.png")).unwrap();
        store
    }

    #[test]
    fn unlink_is_idempotent_and_keeps_file_and_other_pet() {
        let store = isolated_store();
        let path = "family/pet-a/reference.png";
        let original = fs::read(store.root().join(path)).unwrap();
        assert_eq!(unlink_pet_reference(&store, "pet-a", path).unwrap().reference_count, 0);
        assert_eq!(unlink_pet_reference(&store, "pet-a", path).unwrap().reference_count, 0);
        assert_eq!(fs::read(store.root().join(path)).unwrap(), original);
        assert_eq!(store.pet_entry("pet-b").unwrap().reference_images, vec![path]);
    }

    #[test]
    fn restore_keeps_supported_actions_menu_and_cover_file_after_reload() {
        let store = isolated_store();
        let before = store.pet_entry("pet-a").unwrap();
        let settings = fs::read(store.root().join(SETTINGS_FILE)).unwrap();
        let cover = fs::read(store.root().join("family/pet-a/override.png")).unwrap();
        assert!(store.manifest(Some("pet-a")).unwrap().actions.iter()
            .any(|action| action.id == "idle" && action.can_revert_override));
        let result = revert_basic_action_override(&store, "pet-a", "idle").unwrap();
        assert!(!result.revertible_basic_actions.contains(&"idle".to_string()));
        revert_basic_action_override(&store, "pet-a", "idle").unwrap();
        let reloaded = RuntimeStore::for_test(store.root().to_path_buf());
        assert_eq!(reloaded.pet_entry("pet-a").unwrap().supported_actions, before.supported_actions);
        assert!(reloaded.manifest(Some("pet-a")).unwrap().actions.iter()
            .any(|action| action.id == "idle" && action.source == "atlas" && action.playable));
        assert_eq!(fs::read(store.root().join(SETTINGS_FILE)).unwrap(), settings);
        assert_eq!(fs::read(store.root().join("family/pet-a/override.png")).unwrap(), cover);
    }

    #[test]
    fn invalid_or_incomplete_atlas_does_not_change_override() {
        let store = isolated_store();
        let original = fs::read(store.root().join(FAMILY_FILE)).unwrap();
        let path = store.root().join("family/pet-a/atlas.png");
        fs::write(&path, b"not an image").unwrap();
        assert!(revert_basic_action_override(&store, "pet-a", "idle").is_err());
        RgbaImage::from_pixel((CELL_WIDTH * 5) as u32, CELL_HEIGHT as u32, image::Rgba([1, 1, 1, 255]))
            .save(&path).unwrap();
        assert!(revert_basic_action_override(&store, "pet-a", "idle").is_err());
        RgbaImage::new((CELL_WIDTH * 8) as u32, (CELL_HEIGHT * 5) as u32).save(&path).unwrap();
        assert!(revert_basic_action_override(&store, "pet-a", "idle").is_err());
        assert!(revert_basic_action_override(&store, "pet-a", "running").is_err());
        assert!(revert_basic_action_override(&store, "pet-b", "idle").is_err());
        assert_eq!(fs::read(store.root().join(FAMILY_FILE)).unwrap(), original);
        assert!(!store.manifest(Some("pet-a")).unwrap().actions.iter().any(|action| action.can_revert_override));
    }

    #[test]
    fn personal_backup_includes_learning_only_with_chats() {
        let store = isolated_store();
        let relative = "pet-state/pet-a/memory-learning.json";
        store.write_value(relative, &json!({ "version": 1 })).unwrap();
        assert!(personal_backup_paths(&store, true, false, false, false).unwrap().contains(&relative.to_string()));
        assert!(!personal_backup_paths(&store, false, false, false, false).unwrap().contains(&relative.to_string()));
    }

    #[test]
    fn story_photo_keeps_cyan_and_optional_title_or_body_preserves_manual_summary() {
        let store = isolated_store();
        let photo = store.root().join("cyan-photo.png");
        image::RgbImage::from_pixel(2, 2, image::Rgb([0, 255, 255])).save(&photo).unwrap();
        for kind in ["reference", "story", "story_draft", "story_background", "chat_background"] {
            let decoded = decode_image(&photo, kind).unwrap();
            assert_eq!(decoded.image.get_pixel(0, 0).0, [0, 255, 255, 255]);
            assert!(!decoded.cyan_key_removed);
        }
        assert_eq!(decode_image(&photo, "identity").unwrap().image.get_pixel(0, 0).0[3], 0);
        let draft_image = "pet-state/pet-a/story-assets/unsaved.png";
        let draft_background = "pet-state/pet-a/story-backgrounds/unsaved.png";
        for path in [draft_image, draft_background] {
            let target = store.root().join(path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::copy(&photo, target).unwrap();
            assert!(store.runtime_asset(path).unwrap().data_url.starts_with("data:image/png"));
        }
        let legacy_background = "pet-state/pet-a/story-backgrounds/legacy.webp";
        image::RgbImage::from_pixel(2, 2, image::Rgb([0, 255, 255]))
            .save(store.root().join(legacy_background)).unwrap();
        store.write_value("pet-state/pet-a/story-editor-settings.json",
            &json!({"background_image": legacy_background})).unwrap();
        assert!(store.runtime_asset(legacy_background).unwrap().data_url.starts_with("data:image/webp"));
        assert!(store.runtime_asset("pet-state/unknown/story-assets/unsaved.png").is_err());
        let make_input = |title: &str, content: &str| crate::models::StoryInput {
            pet_id: "pet-a".into(), story_id: None, story_type: Some("diary".into()),
            title: title.into(), content: content.into(), summary: None, role_prompt: None,
            pinned: Some(false), image_assets: Some(vec!["family/pet-a/reference.png".into()]),
        };
        assert!(crate::features::upsert_story(&store, make_input("", "")).is_err());
        let title_only = crate::features::upsert_story(&store, make_input("只有标题", "")).unwrap();
        assert_eq!(title_only.title, "只有标题");
        assert!(title_only.content.is_empty());
        let path = "pet-state/pet-a/pet-stories.json";
        let mut root = store.read_value(path).unwrap();
        root["prompt_summary"] = json!("手写摘要不可覆盖"); root["summary_source"] = json!("manual");
        store.write_value(path, &root).unwrap();
        let body_only = crate::features::upsert_story(&store, make_input("", "只有正文")).unwrap();
        assert_eq!(body_only.content, "只有正文");
        assert_eq!(store.read_value(path).unwrap()["prompt_summary"], "手写摘要不可覆盖");
        let mut other = make_input("跨宠图片", "不应保存");
        other.image_assets = Some(vec!["pet-state/pet-b/story-assets/not-owned.png".into()]);
        let before = fs::read(store.root().join(path)).unwrap();
        assert!(crate::features::upsert_story(&store, other).is_err());
        assert_eq!(fs::read(store.root().join(path)).unwrap(), before);
    }

    #[test]
    fn personal_backup_round_trip_restores_memory_assets_stories_todos_and_rejects_invalid_memory() {
        let store = isolated_store();
        let memory_path = "pet-state/pet-a/memory-learning.json";
        let memory = json!({
            "version": 1, "revision": 7, "enabled": true,
            "excluded_turn_ids": ["seed-turn"], "batch": null,
            "memories": [{ "id": "confirmed-tea", "category": "preference", "text": "喜欢喝茶",
                "enabled": true, "created_at": "2026-10-22T10:00:00", "updated_at": "2026-10-22T10:00:00" }],
            "processed_turn_count": 1, "completed_batch_count": 1,
            "completed_batch_ids": ["seed-batch"], "last_error": "", "updated_at": "2026-10-22T10:00:00"
        });
        store.write_value(memory_path, &memory).unwrap();
        store.write_value("pet-state/pet-a/chat-memory.json", &json!({
            "version": 1, "messages": [{ "request_id": "seed-turn", "user": "我喜欢喝茶", "reply": "我们慢慢聊" }],
            "learned_phrases": ["你好"], "reply_count": 1
        })).unwrap();
        store.write_value("pet-state/pet-a/memory-summary.json", &json!({ "preferences": ["散步"] })).unwrap();
        let legacy_chat_image = "pet-state/pet-a/chat-backgrounds/old.png";
        let legacy_story_image = "pet-state/pet-a/story-images/old.png";
        let story_background = "pet-state/pet-a/story-backgrounds/old.png";
        let current_chat_image = "pet-state/pet-a/chat-background/current.png";
        let current_story_image = "pet-state/pet-a/story-assets/shared.png";
        for path in [legacy_chat_image, legacy_story_image, story_background, current_chat_image, current_story_image] {
            let destination = store.root().join(path);
            fs::create_dir_all(destination.parent().unwrap()).unwrap();
            fs::copy(store.root().join("family/pet-a/reference.png"), destination).unwrap();
        }
        store.write_value("pet-state/pet-a/chat-ui-settings.json", &json!({"background_image": legacy_chat_image})).unwrap();
        store.write_value("pet-state/pet-b/chat-ui-settings.json", &json!({"background_image": current_chat_image})).unwrap();
        store.write_value("pet-state/pet-a/story-editor-settings.json", &json!({"background_image": story_background, "background_opacity": 0.16})).unwrap();
        let story_path = "pet-state/pet-a/pet-stories.json";
        store.write_value(story_path, &json!({ "version": 1, "entries": [{
            "id": "story-tea", "title": "喝茶的一天", "content": "一起安静读书。",
            "image_refs": ["family/pet-a/reference.png", legacy_story_image, current_story_image]
        }] })).unwrap();
        store.write_value("pet-state/pet-b/pet-stories.json", &json!({"entries": [{"id": "shared", "image_refs": [current_story_image]}]})).unwrap();
        let without_optional = personal_backup_paths(&store, false, false, false, false).unwrap();
        assert!(!without_optional.iter().any(|path| path.contains("/chat-background") || path.contains("/story-") || path.ends_with("story-editor-settings.json")));
        assert!(!is_restorable_path("pet-state/pet-a/unknown/photo.png"));
        assert!(!is_restorable_path("pet-state/pet-a/story-images/../../outside.png"));
        assert!(!is_restorable_path("pet-state/pet-a/nested/chat-memory.json"));
        store.write_value(TODOS_FILE, &json!({ "version": 1, "items": [{
            "id": "todo-reading", "title": "读一页书", "status": "open"
        }] })).unwrap();
        store.write_value(REMINDER_HISTORY_FILE, &json!({ "version": 1, "events": [{
            "id": "event-created", "todo_id": "todo-reading", "action": "created"
        }] })).unwrap();
        store.write_value("pet-state/pet-a/companion-state.json", &json!({ "version": 1, "companion_seconds": 3600 })).unwrap();

        let expected_paths = [
            FAMILY_FILE, memory_path, "pet-state/pet-a/chat-memory.json",
            "pet-state/pet-a/memory-summary.json", story_path, TODOS_FILE, REMINDER_HISTORY_FILE,
            "pet-state/pet-a/companion-state.json", "family/pet-a/atlas.png",
            "family/pet-a/override.png", "family/pet-a/reference.png",
            legacy_chat_image, legacy_story_image, story_background, current_chat_image, current_story_image,
            "pet-state/pet-a/chat-ui-settings.json", "pet-state/pet-b/chat-ui-settings.json",
            "pet-state/pet-a/story-editor-settings.json", "pet-state/pet-b/pet-stories.json",
        ];
        let before: Vec<_> = expected_paths.iter().map(|path| (*path, fs::read(store.root().join(path)).unwrap())).collect();
        let backup = create_personal_backup(&store, BackupRequest {
            include_chats: Some(true), include_reminders: Some(true),
            include_companion: Some(true), include_stories: Some(true),
        }).unwrap();
        let backup_path = store.root().join(BACKUP_DIR).join(format!("{}.zip", backup.id));
        let mut archive = ZipArchive::new(fs::File::open(&backup_path).unwrap()).unwrap();
        for path in expected_paths { assert!(archive.by_name(path).is_ok(), "备份遗漏 {path}"); }
        assert!(archive.by_name("danhuang-ai-providers.json").is_err());
        let archive_entry_count = archive.len() - 1;
        drop(archive);

        // 修改真实隔离文件及引用，再通过正式恢复函数恢复整个 ZIP。
        unlink_pet_reference(&store, "pet-a", "family/pet-a/reference.png").unwrap();
        revert_basic_action_override(&store, "pet-a", "idle").unwrap();
        crate::memory::update(&store, crate::memory::MemoryUpdateInput {
            pet_id: "pet-a".into(), memory_id: "confirmed-tea".into(), expected_revision: 7,
            category: crate::memory::MemoryCategory::Preference, text: "临时修改".into(), enabled: false,
        }).unwrap();
        delete_story(&store, "pet-a", "story-tea").unwrap();
        for path in [legacy_story_image, current_story_image] {
            assert!(store.root().join(path).is_file(), "删除故事不应删除图片");
        }
        assert_eq!(stories_value(&store, "pet-b").unwrap()["entries"][0]["image_refs"][0], current_story_image);
        store.write_value(TODOS_FILE, &json!({ "version": 1, "items": [] })).unwrap();
        RgbaImage::from_pixel(2, 2, image::Rgba([2, 3, 4, 255]))
            .save(store.root().join("family/pet-a/reference.png")).unwrap();

        let (_, _, fingerprint) = inspect_personal_backup_path(&backup_path).unwrap();
        let restored = restore_personal_backup(&store, &backup_path, Some(&fingerprint)).unwrap();
        assert_eq!(restored.restored_files, archive_entry_count);
        for (path, bytes) in &before { assert_eq!(fs::read(store.root().join(path)).unwrap(), *bytes, "恢复内容不同: {path}"); }
        let reloaded = RuntimeStore::for_test(store.root().to_path_buf());
        let snapshot = crate::memory::snapshot(&reloaded, "pet-a").unwrap();
        assert_eq!(snapshot.memories.len(), 1);
        assert_eq!(snapshot.memories[0].text, "喜欢喝茶");
        assert!(snapshot.memories[0].enabled);
        assert!(crate::memory::prompt_context(&reloaded, "pet-a").unwrap().contains("喜欢喝茶"));
        assert_eq!(reloaded.pet_entry("pet-a").unwrap().reference_images, vec!["family/pet-a/reference.png"]);
        assert!(reloaded.manifest(Some("pet-a")).unwrap().actions.iter().any(|action| action.id == "idle" && action.can_revert_override));
        assert!(fs::read_dir(store.root().join(BACKUP_DIR)).unwrap().filter_map(Result::ok)
            .filter(|entry| entry.path().extension().and_then(|extension| extension.to_str()) == Some("zip")).count() >= 2);

        // ZIP 仍是正常个人备份，仅把新记忆类别改坏；必须在替换任何运行文件前拒绝。
        let invalid_id = format!("backup-invalid-memory-{}", Uuid::new_v4().simple());
        let mut invalid_memory = memory.clone();
        invalid_memory["memories"][0]["category"] = json!("unsupported-category");
        write_backup_archive(&store, &invalid_id, "无法创建测试备份", |zip, options| {
            let mut source = ZipArchive::new(fs::File::open(&backup_path).unwrap()).unwrap();
            for index in 0..source.len() {
                let mut entry = source.by_index(index).unwrap();
                let name = entry.name().to_string();
                if name == memory_path {
                    write_zip_json(zip, &name, &invalid_memory, options)?;
                } else {
                    zip.start_file(&name, options).unwrap();
                    std::io::copy(&mut entry, zip).unwrap();
                }
            }
            Ok(())
        }).unwrap();
        let invalid_path = store.root().join(BACKUP_DIR).join(format!("{invalid_id}.zip"));
        let error = restore_personal_backup(&store, &invalid_path, None).unwrap_err();
        assert!(error.contains("陪伴记忆文件格式不正确"));
        for (path, bytes) in &before { assert_eq!(fs::read(store.root().join(path)).unwrap(), *bytes, "拒绝非法备份后发生修改: {path}"); }
        assert!(backup_path.is_file());
        assert!(invalid_path.is_file());
        // 保留隔离运行目录、有效备份、恢复前自动备份和非法备份，供后续检查。
    }
}
