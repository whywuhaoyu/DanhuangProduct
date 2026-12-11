//! 安装原创首启桌宠。不继承正式数据或分享包的私有素材。
//! @author why

use crate::commands::{emit_runtime_changed, refresh_current_pet_manifest, AppState};
use crate::lifecycle::CompanionClock;
use crate::models::{CommandError, PetEntryFile, PetManifest};
use crate::runtime::{now_text, RuntimeStore};
use crate::windows;
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

const FAMILY_FILE: &str = "pet-family.json";
const ATLAS: &[u8] = include_bytes!("../../starter-assets/egg-companion.png");
const PORTRAIT: &[u8] = include_bytes!("../../starter-assets/egg-portrait.png");
const ACTIONS: &[&str] = &["idle", "running-right", "running-left", "waving", "jumping"];

fn write_new_asset(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "无法写入新的示例素材".to_string())?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "示例素材写入没有完成，请重试".to_string())
}

fn install(store: &RuntimeStore) -> Result<String, String> {
    let mut family = store.read_value(FAMILY_FILE)?;
    let pets = family
        .get("pets")
        .and_then(Value::as_array)
        .ok_or_else(|| "宠物清单格式不正确".to_string())?;
    if !pets.is_empty() || !store.current_pet_id()?.is_empty() {
        return Err("成品示例只能安装到空宠物库，请重新读取后继续使用已有宠物。".to_string());
    }
    let family = family.as_object_mut().ok_or("宠物清单格式不正确")?;

    let id = format!("pet-starter-{}", Uuid::new_v4().simple());
    let relative = format!("family/{id}");
    let root = store.root().canonicalize().map_err(|_| "运行目录暂时不可用")?;
    let family_dir = root.join("family");
    fs::create_dir_all(&family_dir).map_err(|_| "无法创建示例素材目录")?;
    let parent = family_dir.canonicalize().map_err(|_| "无法定位示例素材目录")?;
    if parent != family_dir {
        return Err("不允许从运行目录的链接位置写入示例素材".to_string());
    }
    let directory = parent.join(&id);
    fs::create_dir(&directory).map_err(|_| "无法创建唯一的示例素材目录")?;
    write_new_asset(&directory.join("spritesheet.png"), ATLAS)?;
    write_new_asset(&directory.join("identity.png"), PORTRAIT)?;

    let pet = json!({
        "id": id,
        "display_name": "小蛋黄",
        "species": "原创像素角色",
        "description": "程序自带的像素小伙伴，可离线陪伴。",
        "status": "ready",
        "spritesheet": format!("{relative}/spritesheet.png"),
        "identity_image": format!("{relative}/identity.png"),
        "action_pack_level": "basic",
        "supported_actions": ACTIONS,
    });
    let entry: PetEntryFile =
        serde_json::from_value(pet.clone()).map_err(|_| "示例档案格式不正确")?;
    for action in ACTIONS {
        store.validate_basic_action_atlas(&entry, action)?;
    }

    // 空库当前设置没有宠物 ID，读取器直接采用清单的 ID。素材完整后才一次提交，避免未完成草稿占住入口。
    family.insert("pets".to_string(), json!([pet]));
    family.insert("current_pet_id".to_string(), json!(id));
    family.insert("updated_at".to_string(), json!(now_text()));
    store.write_value(FAMILY_FILE, &Value::Object(family.clone()))?;
    Ok(id)
}

#[tauri::command]
pub fn install_starter_pet(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PetManifest, CommandError> {
    let _guard = state.lock_io("宠物写入锁暂时不可用")?;
    let store = RuntimeStore::locate(&app)?;
    app.state::<CompanionClock>().flush_locked(&store)?;
    let id = install(&store)?;
    state.invalidate_ai_configuration();
    app.state::<CompanionClock>().switched_locked(id.clone())?;
    refresh_current_pet_manifest(&app, &id)?;
    emit_runtime_changed(&app);
    let _ = app.emit("chat-changed", ());
    windows::show_window(&app, "pet", false)?;
    Ok(store.manifest(Some(&id))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_store(pets: Value) -> RuntimeStore {
        let root = std::env::temp_dir().join(format!("danhuang-starter-test-{}", Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        let store = RuntimeStore::for_test(root);
        store
            .write_value(FAMILY_FILE, &json!({ "pets": pets, "current_pet_id": "", "family_marker": "保留" }))
            .unwrap();
        store
            .write_value("desktop-pet-settings.json", &crate::content::default_clean_settings())
            .unwrap();
        store
    }

    #[test]
    fn starter_installs_once_with_five_playable_actions_and_keeps_settings() {
        let store = test_store(json!([]));
        let original_settings = store.settings_value().unwrap();
        let id = install(&store).unwrap();
        assert_eq!(store.current_pet_id().unwrap(), id);
        assert_eq!(store.settings_value().unwrap(), original_settings);
        let manifest = store.manifest(None).unwrap();
        assert_eq!(manifest.pet.display_name, "小蛋黄");
        for action in ACTIONS {
            assert!(manifest.actions.iter().any(|entry| entry.id == *action && entry.playable));
        }
        let family = store.read_value(FAMILY_FILE).unwrap();
        assert_eq!(family["family_marker"], "保留");
        assert!(install(&store).is_err());
        assert_eq!(store.read_value(FAMILY_FILE).unwrap(), family);
        assert_eq!(fs::read_dir(store.root().join("family")).unwrap().count(), 1);
    }

    #[test]
    fn starter_refuses_an_existing_pet_draft_without_writing_assets() {
        let store = test_store(json!([{ "id": "pet-draft", "status": "draft" }]));
        let original = store.read_value(FAMILY_FILE).unwrap();
        assert!(install(&store).is_err());
        assert_eq!(store.read_value(FAMILY_FILE).unwrap(), original);
        assert!(!store.root().join("family").exists());
    }
}
