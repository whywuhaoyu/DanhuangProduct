use crate::models::{
    AssetImportRequest, BackupInspection, BackupRequest, BackupSummary, CreatePetDraftInput,
    ImportedAsset, PetFamilyFile, PetSetupStatus, RestoreSummary, StorySummary,
};
use crate::runtime::{
    clean_optional_text, clean_text, now_text, validate_pet_id, RuntimeStore, CELL_HEIGHT,
    CELL_WIDTH,
};
use image::{imageops, GenericImageView, ImageFormat, ImageReader, RgbaImage};
use rfd::FileDialog;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{Read, Write};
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

pub fn select_asset_files(
    store: &RuntimeStore,
    request: &AssetImportRequest,
) -> Result<Vec<PathBuf>, String> {
    validate_pet_id(&request.pet_id)?;
    let _ = store.pet_entry(&request.pet_id)?;
    let kind = request.kind.trim();
    if !matches!(
        kind,
        "identity" | "reference" | "action" | "story" | "chat_background"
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
    let dialog = FileDialog::new().add_filter("图片", allowed_extensions);
    let selected: Vec<PathBuf> = if kind == "reference" {
        dialog.pick_files().unwrap_or_default()
    } else {
        dialog.pick_file().into_iter().collect()
    };
    if selected.is_empty() {
        return Ok(Vec::new());
    }
    if kind != "reference" && selected.len() != 1 {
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
    let owned_asset_prefix = format!("pet-state/{pet_id}/story-assets/");
    let removable_assets: Vec<String> = entries
        .iter()
        .find(|entry| entry.get("id").and_then(Value::as_str) == Some(story_id))
        .and_then(|story| story.get("image_refs").and_then(Value::as_array))
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|path| path.starts_with(&owned_asset_prefix) && is_asset_path(path))
        .map(str::to_string)
        .collect();
    let before = entries.len();
    entries.retain(|entry| entry.get("id").and_then(Value::as_str) != Some(story_id));
    if entries.len() == before {
        return Err("没有找到这段故事".to_string());
    }
    value
        .as_object_mut()
        .expect("stories root checked")
        .insert("updated_at".to_string(), Value::String(now_text()));
    store.write_value(&stories_relative(pet_id), &value)?;
    let root = store.root().canonicalize().ok();
    for relative in removable_assets {
        let Some(root) = root.as_ref() else {
            break;
        };
        let target = root.join(relative);
        if let Ok(canonical) = target.canonicalize() {
            if canonical.starts_with(root) {
                let _ = fs::remove_file(canonical);
            }
        }
    }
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

pub fn inspect_personal_backup(
    _store: &RuntimeStore,
) -> Result<(BackupInspection, PathBuf), String> {
    let Some(path) = FileDialog::new()
        .add_filter("蛋黄桌宠备份", &["zip"])
        .pick_file()
    else {
        return Err("未选择备份文件".to_string());
    };
    let byte_count = fs::metadata(&path)
        .map_err(|_| "无法读取备份文件".to_string())?
        .len();
    if byte_count > MAX_BACKUP_BYTES {
        return Err("备份文件超过恢复安全上限".to_string());
    }
    let source = fs::File::open(&path).map_err(|_| "无法读取备份文件".to_string())?;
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
    ))
}

pub fn restore_personal_backup(
    store: &RuntimeStore,
    path: &Path,
) -> Result<RestoreSummary, String> {
    let source = fs::File::open(path).map_err(|_| "无法读取备份文件".to_string())?;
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
    if !decoded.had_alpha && kind != "reference" {
        warnings
            .push("源图没有透明通道，已按透明色键规则处理；建议使用透明 PNG 或 WebP。".to_string());
    }
    if decoded.cyan_key_removed {
        warnings.push("已移除常见青色背景。".to_string());
    }

    let (asset_path, action_id) = match kind {
        "identity" => {
            let path = format!("family/{pet_id}/identity-base.png");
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
            // 已有宠物仅覆盖指定动作，绝不重建或降级原完整图集。
            let existing_pet = store.pet_entry(pet_id)?.status == "ready";
            let path = if expected_frames.is_some() && !existing_pet {
                basic_action_path(pet_id, &action_id).expect("basic action path is defined")
            } else {
                format!(
                    "family/{pet_id}/extensions/{}.png",
                    safe_file_component(&action_id)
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
    let cyan_key_removed = if had_alpha {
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
        let payload = json!({
            "id": action_id,
            "label": if label.is_empty() { action_label(action_id) } else { label.to_string() },
            "strip": asset_path,
            "frames": frame_count,
            "durations": vec![180_u64; frame_count]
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
    if !BASIC_ACTIONS.iter().all(|(action_id, _)| {
        basic_action_path(pet_id, action_id)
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

fn basic_action_path(pet_id: &str, action_id: &str) -> Option<String> {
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

fn action_label(action_id: &str) -> String {
    match action_id {
        "idle" => "待机",
        "running-right" => "向右跑",
        "running-left" => "向左跑",
        "waving" => "挥爪",
        "jumping" => "跳一下",
        _ => "自定义动作",
    }
    .to_string()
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
    Ok(paths.into_iter().collect())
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
    if !path.starts_with("pet-state/") {
        return false;
    }
    if path.ends_with("/memory-summary.json")
        || path.ends_with("/memory-learning.json")
        || path.ends_with("/chat-memory.json")
        || path.ends_with("/companion-state.json")
        || path.ends_with("/chat-ui-settings.json")
        || path.ends_with("/pet-stories.json")
    {
        return true;
    }
    (path.contains("/story-assets/") || path.contains("/chat-background/")) && is_asset_path(path)
}

fn validate_staged_restore(staging: &Path, entries: &[String]) -> Result<(), String> {
    let family: Value = read_json_file(staging.join(FAMILY_FILE))?;
    let settings: Value = read_json_file(staging.join(SETTINGS_FILE))?;
    if !settings.is_object() {
        return Err("备份中的核心数据格式不正确".to_string());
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
            "chat-ui-settings.json" => {
                let value = validate_backup_json(staging, name)?;
                if let Some(path) = value.get("background_image").and_then(Value::as_str) {
                    validate_backup_asset(staging, path)?;
                }
            }
            "pet-stories.json" => {
                let value = validate_backup_json(staging, name)?;
                validate_story_image_references(staging, &value)?;
            }
            _ if tail.starts_with("story-assets/") || tail.starts_with("chat-background/") => {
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
    let image_assets = value
        .get("image_refs")
        .and_then(Value::as_array)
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
        image_count: image_assets.len(),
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
        let story_path = "pet-state/pet-a/pet-stories.json";
        store.write_value(story_path, &json!({ "version": 1, "entries": [{
            "id": "story-tea", "title": "喝茶的一天", "content": "一起安静读书。",
            "image_refs": ["family/pet-a/reference.png"]
        }] })).unwrap();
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
        store.write_value(story_path, &json!({ "version": 1, "entries": [] })).unwrap();
        store.write_value(TODOS_FILE, &json!({ "version": 1, "items": [] })).unwrap();
        RgbaImage::from_pixel(2, 2, image::Rgba([2, 3, 4, 255]))
            .save(store.root().join("family/pet-a/reference.png")).unwrap();

        let restored = restore_personal_backup(&store, &backup_path).unwrap();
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
        let error = restore_personal_backup(&store, &invalid_path).unwrap_err();
        assert!(error.contains("陪伴记忆文件格式不正确"));
        for (path, bytes) in &before { assert_eq!(fs::read(store.root().join(path)).unwrap(), *bytes, "拒绝非法备份后发生修改: {path}"); }
        assert!(backup_path.is_file());
        assert!(invalid_path.is_file());
        // 保留隔离运行目录、有效备份、恢复前自动备份和非法备份，供后续检查。
    }
}
