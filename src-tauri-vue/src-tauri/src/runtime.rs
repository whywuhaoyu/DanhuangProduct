use crate::models::{
    ActionSpec, AiStatusSummary, CompanionSummary, ExtensionAssetFile, PetEntryFile, PetFamilyFile,
    PetManifest, PetProfileInput, PetSummary, ReminderStats, RuntimeAsset, RuntimeChecks,
    RuntimeSummary, SettingsOrder, SettingsPatch, SettingsSummary,
};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use chrono::Local;
use image::{GenericImageView, ImageReader, RgbaImage};
use serde::de::DeserializeOwned;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

const PRODUCT_RUNTIME_RELATIVE: &str = "data-dev/current-runtime/danhuang";
const FAMILY_FILE: &str = "pet-family.json";
const SETTINGS_FILE: &str = "desktop-pet-settings.json";
const MAX_ASSET_BYTES: u64 = 15 * 1024 * 1024;
static INITIALIZE_RUNTIME_LOCK: Mutex<()> = Mutex::new(());
static MATERIAL_PRESETS: OnceLock<Value> = OnceLock::new();

pub const CELL_WIDTH: usize = 192;
pub const CELL_HEIGHT: usize = 208;
pub const ATLAS_COLUMNS: usize = 8;

#[cfg(test)]
#[derive(Debug)]
struct TestDirGuard(PathBuf);

#[cfg(test)]
impl Drop for TestDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, Clone)]
pub struct RuntimeStore {
    root: PathBuf,
    source_label: String,
    #[cfg(test)]
    _temp_guard: Option<std::sync::Arc<TestDirGuard>>,
}

impl RuntimeStore {
    #[cfg(test)]
    pub(crate) fn for_test(root: PathBuf) -> Self {
        Self { root, source_label: "隔离测试目录".to_string(), _temp_guard: None }
    }

    #[cfg(test)]
    pub(crate) fn temp_test(label: &str) -> Self {
        let root = std::env::temp_dir()
            .join("danhuang-unit-tests")
            .join(format!("{label}-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&root).expect("应能创建系统临时隔离测试目录");
        Self {
            root: root.clone(),
            source_label: "隔离测试目录".to_string(),
            _temp_guard: Some(std::sync::Arc::new(TestDirGuard(root))),
        }
    }

    fn initialize_empty_root(root: &Path, invalid_message: &str) -> Result<(), String> {
        let _guard = INITIALIZE_RUNTIME_LOCK
            .lock()
            .map_err(|_| "首次运行初始化暂时不可用".to_string())?;
        if is_runtime_root(root) {
            return Ok(());
        }
        if root.exists() {
            let is_empty = fs::read_dir(root)
                .map(|mut entries| entries.next().is_none())
                .unwrap_or(false);
            if !is_empty {
                return Err(invalid_message.to_string());
            }
        } else {
            fs::create_dir_all(root).map_err(|_| "无法创建首次运行目录，请检查路径权限后重试".to_string())?;
        }
        write_json_file(
            &root.join(SETTINGS_FILE),
            &crate::content::default_clean_settings(),
        )?;
        write_json_file(
            &root.join(FAMILY_FILE),
            &json!({"version": 1, "current_pet_id": "", "pets": []}),
        )?;
        Ok(())
    }

    pub fn locate(app: &AppHandle) -> Result<Self, String> {
        if let Ok(configured) = std::env::var("DANHUANG_RUNTIME_DIR") {
            let trimmed = configured.trim();
            if !trimmed.is_empty() {
                let path = PathBuf::from(trimmed);
                if !is_runtime_root(&path) {
                    Self::initialize_empty_root(
                        &path,
                        "指定的运行目录缺少必要文件，请检查 DANHUANG_RUNTIME_DIR。",
                    )?;
                }
                return Ok(Self {
                    root: path,
                    source_label: "自定义运行目录".to_string(),
                    #[cfg(test)]
                    _temp_guard: None,
                });
            }
        }

        if let Ok(app_data) = app.path().app_data_dir() {
            let path = app_data.join("runtime");
            if is_runtime_root(&path) {
                return Ok(Self {
                    root: path,
                    source_label: "本机应用数据".to_string(),
                    #[cfg(test)]
                    _temp_guard: None,
                });
            }
        }

        let search_roots = [
            std::env::current_exe()
                .ok()
                .and_then(|path| path.parent().map(Path::to_path_buf)),
            std::env::current_dir().ok(),
        ];
        for search_root in search_roots.into_iter().flatten() {
            let mut cursor = Some(search_root.as_path());
            for _ in 0..8 {
                if let Some(path) = cursor {
                    let direct = path.join(PRODUCT_RUNTIME_RELATIVE);
                    if is_runtime_root(&direct) {
                        return Ok(Self {
                            root: direct,
                            source_label: "项目运行镜像".to_string(),
                            #[cfg(test)]
                            _temp_guard: None,
                        });
                    }
                    if is_runtime_root(path) {
                        return Ok(Self {
                            root: path.to_path_buf(),
                            source_label: "当前运行目录".to_string(),
                            #[cfg(test)]
                            _temp_guard: None,
                        });
                    }
                    cursor = path.parent();
                }
            }
        }

        let app_data = app
            .path()
            .app_data_dir()
            .map_err(|_| "无法确定本机应用数据目录".to_string())?;
        let root = app_data.join("runtime");
        Self::initialize_empty_root(
            &root,
            "本机运行目录缺少必要文件，请检查原有数据后重试。",
        )?;
        Ok(Self {
            root,
            source_label: "本机应用数据".to_string(),
            #[cfg(test)]
            _temp_guard: None,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn replace_runtime_file(&self, relative: &str, source: &Path) -> Result<(), String> {
        let relative = safe_runtime_relative_path(relative)?;
        let target = self.root.join(relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|_| "无法准备恢复目录".to_string())?;
        }

        let temporary = target.with_extension(format!("restore.tmp-{}", Uuid::new_v4().simple()));
        let copy_result = (|| {
            let mut input = fs::File::open(source).map_err(|_| "无法读取恢复内容".to_string())?;
            let mut output =
                fs::File::create(&temporary).map_err(|_| "无法准备恢复文件".to_string())?;
            std::io::copy(&mut input, &mut output).map_err(|_| "无法写入恢复内容".to_string())?;
            output
                .sync_all()
                .map_err(|_| "无法同步恢复内容".to_string())?;
            drop(output);
            replace_file(&temporary, &target).map_err(|_| "无法替换恢复内容".to_string())
        })();
        if copy_result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        copy_result
    }

    pub fn read_json<T: DeserializeOwned>(&self, relative: &str) -> Result<T, String> {
        read_json_file(&self.root.join(relative))
    }

    pub fn read_value(&self, relative: &str) -> Result<Value, String> {
        self.read_json(relative)
    }

    pub fn write_value(&self, relative: &str, value: &Value) -> Result<(), String> {
        write_json_file(&self.root.join(relative), value)
    }

    pub fn family(&self) -> Result<PetFamilyFile, String> {
        let mut family = self.read_value(FAMILY_FILE)?;
        if let Some(pets) = family.get_mut("pets").and_then(Value::as_array_mut) {
            for pet in pets {
                if pet.get("description").is_none_or(Value::is_null) {
                    if let Some(notes) = pet.get("notes").and_then(Value::as_str).map(str::to_owned) {
                        if let Some(object) = pet.as_object_mut() {
                            object.insert("description".to_string(), Value::String(notes));
                        }
                    }
                }
                // Tk 早期主图只登记在参考图中；显式空串是用户解除，不能再自动复活。
                if pet.get("identity_image").is_none_or(Value::is_null) {
                    let identity = pet.get("reference_images").and_then(Value::as_array)
                        .into_iter().flatten().filter_map(Value::as_str)
                        .filter_map(|path| normalized_relative_path(path).ok())
                        .find(|path| {
                            let reference = path.to_ascii_lowercase();
                            let image = matches!(Path::new(path).extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif");
                            if !image || !(reference.contains("identity") || reference.contains("canonical")) { return false; }
                            let Ok(root) = self.root.canonicalize() else { return false; };
                            root.join(path).canonicalize().is_ok_and(|target| target.starts_with(&root) && target.is_file())
                        }).unwrap_or_default();
                    if let Some(object) = pet.as_object_mut() {
                        object.insert("identity_image".to_string(), Value::String(identity));
                    }
                }
            }
        }
        serde_json::from_value(family).map_err(|_| "宠物清单格式不正确".to_string())
    }

    pub fn settings_value(&self) -> Result<Value, String> {
        self.read_value(SETTINGS_FILE)
    }

    pub fn current_pet_id(&self) -> Result<String, String> {
        let family = self.family()?;
        let settings = self.settings_value()?;
        let settings_pet = string_value(&settings, "current_pet_id", "");
        if settings_pet.is_empty() {
            Ok(family.current_pet_id)
        } else {
            Ok(settings_pet)
        }
    }

    pub fn pet_entry(&self, pet_id: &str) -> Result<PetEntryFile, String> {
        validate_pet_id(pet_id)?;
        self.family()?
            .pets
            .into_iter()
            .find(|pet| pet.id == pet_id)
            .ok_or_else(|| "没有找到这个宠物档案".to_string())
    }

    pub fn current_pet_entry(&self) -> Result<PetEntryFile, String> {
        let pet_id = self.current_pet_id()?;
        self.pet_entry(&pet_id)
    }

    pub fn pet_summary(&self, pet: &PetEntryFile) -> PetSummary {
        let identity_asset = normalized_relative_path(&pet.identity_image).ok();
        let spritesheet_asset = normalized_relative_path(&pet.spritesheet).ok();

        PetSummary {
            id: pet.id.clone(),
            display_name: pet.display_name.clone(),
            species: pet.species.clone(),
            category_group: pet.category_group.clone(),
            category: pet.category.clone(),
            category_subtype: pet.category_subtype.clone(),
            category_detail: pet.category_detail.clone(),
            description: pet.description.clone().unwrap_or_default(),
            status: pet.status.clone(),
            action_pack_level: pet.action_pack_level.clone(),
            supported_action_count: pet.supported_actions.len(),
            extension_action_count: pet
                .extension_assets
                .iter()
                .map(|item| item.id.as_str())
                .collect::<HashSet<_>>()
                .len(),
            reference_image_count: pet.reference_images.len(),
            identity_available: identity_asset
                .as_deref()
                .map(|path| self.root.join(path).is_file())
                .unwrap_or(false),
            spritesheet_available: spritesheet_asset
                .as_deref()
                .map(|path| self.root.join(path).is_file())
                .unwrap_or(false),
            identity_asset,
            spritesheet_asset,
        }
    }

    pub fn settings_summary(&self) -> Result<SettingsSummary, String> {
        let settings = self.settings_value()?;
        let defaults = default_settings_summary();
        let roam = read_roam_units(&settings);
        Ok(SettingsSummary {
            scale: number_value(&settings, "scale", defaults.scale).clamp(0.2, 1.5),
            opacity: number_value(&settings, "opacity", defaults.opacity).clamp(0.2, 1.0),
            animation_speed: number_value(&settings, "animation_speed", defaults.animation_speed).clamp(0.2, 3.0),
            always_on_top: bool_value(&settings, "always_on_top", defaults.always_on_top),
            keep_on_screen: bool_value(&settings, "keep_on_screen", defaults.keep_on_screen),
            lock_size_across_monitors: bool_value(&settings, "lock_size_across_monitors", defaults.lock_size_across_monitors),
            bubble_style: string_value(&settings, "bubble_style", &defaults.bubble_style),
            bubble_fill: color_value(&settings, "bubble_fill", &defaults.bubble_fill),
            bubble_outline: color_value(&settings, "bubble_outline", &defaults.bubble_outline),
            bubble_text: color_value(&settings, "bubble_text", &defaults.bubble_text),
            bubble_duration: number_value(&settings, "bubble_duration", defaults.bubble_duration).clamp(1.5, 20.0),
            talk_enabled: bool_value(&settings, "talk_enabled", defaults.talk_enabled),
            talk_interval: number_value(&settings, "talk_interval", defaults.talk_interval).clamp(15.0, 3600.0),
            talk_after_interaction_delay: number_value(
                &settings,
                "talk_after_interaction_delay",
                defaults.talk_after_interaction_delay,
            )
            .clamp(0.0, 120.0),
            roam_enabled: bool_value(&settings, "roam_enabled", defaults.roam_enabled),
            roam_interval: number_value(&settings, "roam_interval", defaults.roam_interval).clamp(3.0, 600.0),
            roam_speed: roam.speed,
            roam_distance: roam.distance,
            roam_units_version: if roam.unit == "unknown" { 0 } else { 2 },
            roam_distance_unit: roam.unit.into(),
            roam_units_notice: roam.notice.into(),
            roam_allow_center: bool_value(&settings, "roam_allow_center", defaults.roam_allow_center),
            roam_current_monitor_only: bool_value(&settings, "roam_current_monitor_only", defaults.roam_current_monitor_only),
            multi_monitor_roam: bool_value(&settings, "multi_monitor_roam", defaults.multi_monitor_roam),
            primary_monitor_edge_only: bool_value(&settings, "primary_monitor_edge_only", defaults.primary_monitor_edge_only),
            secondary_monitor_full_roam: bool_value(&settings, "secondary_monitor_full_roam", defaults.secondary_monitor_full_roam),
            drag_sensitivity: number_value(&settings, "drag_sensitivity", defaults.drag_sensitivity).clamp(0.2, 2.0),
            inertia: number_value(&settings, "inertia", defaults.inertia).clamp(0.0, 1.0),
            idle_action_interval: number_value(&settings, "idle_action_interval", defaults.idle_action_interval)
                .clamp(3.0, 1200.0),
            panel_theme: string_value(&settings, "panel_theme", &defaults.panel_theme),
            panel_navigation: match string_value(&settings, "panel_navigation", &defaults.panel_navigation).as_str() {
                "left" => "left".to_string(),
                "bottom" => "bottom".to_string(),
                _ => "top".to_string(),
            },
            panel_minimal: bool_value(&settings, "panel_minimal", defaults.panel_minimal),
            panel_font: match string_value(&settings, "panel_font", &defaults.panel_font).as_str() {
                "system" => "system", "serif" => "serif", _ => "default",
            }.to_string(),
            panel_font_scale: number_value(&settings, "panel_font_scale", defaults.panel_font_scale).clamp(0.8, 1.4),
            panel_corner: number_value(&settings, "panel_corner", defaults.panel_corner).clamp(-1.0, 32.0),
            panel_border: match string_value(&settings, "panel_border", &defaults.panel_border).as_str() {
                "clear" => "clear", "none" => "none", _ => "soft",
            }.to_string(),
            panel_background: string_value(&settings, "panel_background", &defaults.panel_background),
            panel_background_opacity: number_value(&settings, "panel_background_opacity", defaults.panel_background_opacity).clamp(0.0, 1.0),
            settings_order: settings.get("settings_order").and_then(|value| serde_json::from_value(value.clone()).ok()).filter(valid_settings_order).unwrap_or_default(),
            panel_advanced: bool_value(&settings, "panel_advanced", defaults.panel_advanced),
            panel_pinned: bool_value(&settings, "panel_pinned", defaults.panel_pinned),
            default_image_dir: string_value(&settings, "default_image_dir", &defaults.default_image_dir),
            default_upload_dir: string_value(&settings, "default_upload_dir", &defaults.default_upload_dir),
            default_export_dir: string_value(&settings, "default_export_dir", &defaults.default_export_dir),
            quick_menu_actions: string_array(&settings, "quick_menu_actions"),
            position_x: integer_value(&settings, "position_x"),
            position_y: integer_value(&settings, "position_y"),
            ai_enabled: bool_value(&settings, "ai_enabled", defaults.ai_enabled),
            ai_fallback_enabled: bool_value(&settings, "ai_fallback_enabled", defaults.ai_fallback_enabled),
        })
    }

    pub fn summary(
        &self,
        ai: AiStatusSummary,
        reminders: ReminderStats,
    ) -> Result<RuntimeSummary, String> {
        let family = self.family()?;
        let settings = self.settings_summary()?;
        let current_pet_id = self.current_pet_id()?;
        let pets: Vec<PetSummary> = family
            .pets
            .iter()
            .map(|pet| self.pet_summary(pet))
            .collect();
        let current_pet = pets.iter().find(|pet| pet.id == current_pet_id).cloned();
        let companion = if current_pet_id.is_empty() {
            companion_summary_from_value(&default_companion_value())
        } else {
            self.companion_summary(&current_pet_id)?
        };

        Ok(RuntimeSummary {
            runtime_available: true,
            runtime_source: self.source_label.clone(),
            current_pet_id,
            pet_count: pets.len(),
            ready_pet_count: pets.iter().filter(|pet| pet.status == "ready").count(),
            total_supported_actions: family
                .pets
                .iter()
                .map(|pet| pet.supported_actions.len())
                .sum(),
            total_extension_assets: family
                .pets
                .iter()
                .map(|pet| pet.extension_assets.len())
                .sum(),
            current_pet,
            pets,
            settings,
            companion,
            ai,
            reminders,
            checks: RuntimeChecks {
                settings_loaded: self.root.join(SETTINGS_FILE).is_file(),
                family_loaded: self.root.join(FAMILY_FILE).is_file(),
                sensitive_fields_returned: false,
                notes: vec![
                    "宠物、聊天、提醒和设置只通过受控 Rust 命令访问".to_string(),
                    "接口密钥不回显，也不会写入日志或公开包".to_string(),
                    "运行数据保存在当前选定的本机目录".to_string(),
                ],
            },
        })
    }

    pub fn manifest(&self, pet_id: Option<&str>) -> Result<PetManifest, String> {
        let pet = match pet_id {
            Some(id) if !id.trim().is_empty() => self.pet_entry(id)?,
            _ => self.current_pet_entry()?,
        };
        let settings = self.settings_summary()?;
        let quick_actions: HashSet<&str> = settings
            .quick_menu_actions
            .iter()
            .map(String::as_str)
            .collect();
        let mut seen = HashSet::new();
        let mut actions = Vec::new();
        let revertible_actions = self.revertible_basic_actions(&pet);
        // Tk 只拒绝存在质量问题的登记追逐覆盖，原图集帧仍保留，且不改动登记素材。
        let chase_fallback = crate::materials_tools::chase_extension_requires_fallback(self, &pet);
        let mut playback_pet = pet.clone();
        if chase_fallback {
            playback_pet.extension_assets.retain(|asset| asset.id != "chase-butterfly");
        }

        for action_id in &pet.supported_actions {
            if !seen.insert(action_id.clone()) {
                continue;
            }
            let mut action = action_spec(&playback_pet, action_id, &quick_actions);
            if chase_fallback && action_id == "chase-butterfly"
                && !self.has_original_action(&pet, action_id).unwrap_or(false) {
                action = action_spec(&playback_pet, "running-right", &quick_actions);
                action.id = action_id.clone();
                action.label = action_label_for_pet(&pet, action_id);
                action.in_quick_menu = quick_actions.contains(action_id.as_str());
                action.base_action = false;
                action.playable &= pet.supported_actions.iter().any(|id| id == "running-right")
                    && (action.source == "extension" || self.has_original_action(&pet, "running-right").unwrap_or(false));
            }
            action.can_revert_override = revertible_actions.iter().any(|id| id == action_id);
            actions.push(action);
        }

        if !seen.contains("running")
            && seen.contains("running-right")
            && seen.contains("running-left")
        {
            actions.push(ActionSpec {
                id: "running".to_string(),
                label: action_label_for_pet(&pet, "running"),
                source: "movement".to_string(),
                asset_path: pet.spritesheet.clone(),
                row: None,
                frame_count: 8,
                durations: vec![58, 54, 50, 54, 58, 50, 54, 68],
                in_quick_menu: quick_actions.contains("running"),
                base_action: true,
                playable: true,
                can_revert_override: false,
            });
        }

        let atlas_rows = if pet.action_pack_level == "full" || pet.id == "danhuang" {
            19
        } else {
            9
        };

        Ok(PetManifest {
            pet: self.pet_summary(&pet),
            cell_width: CELL_WIDTH,
            cell_height: CELL_HEIGHT,
            atlas_columns: ATLAS_COLUMNS,
            atlas_rows,
            actions,
        })
    }

    pub fn validate_basic_action_atlas(
        &self,
        pet: &PetEntryFile,
        action_id: &str,
    ) -> Result<(), String> {
        if pet.status != "ready" || !is_revertible_basic_action(action_id) {
            return Err("只能恢复已完成宠物的五个基础动作".to_string());
        }
        let atlas = self.decode_basic_atlas(pet)?;
        if !atlas_contains_action(&atlas, action_id) {
            return Err("原图集缺少完整动作帧，当前覆盖已保留".to_string());
        }
        Ok(())
    }

    pub(crate) fn has_original_action(&self, pet: &PetEntryFile, action_id: &str) -> Result<bool, String> {
        if pet.spritesheet.trim().is_empty() { return Ok(false); }
        if atlas_action(action_id).is_none() { return Ok(false); }
        // 已知动作要核对真实原图集；无法读取时保留覆盖，不能当成“没有原动作”。
        Ok(atlas_contains_action(&self.decode_basic_atlas(pet)?, action_id))
    }

    fn revertible_basic_actions(&self, pet: &PetEntryFile) -> Vec<String> {
        if pet.status != "ready"
            || !pet.extension_assets.iter().any(|asset| is_revertible_basic_action(&asset.id))
        {
            return Vec::new();
        }
        let Ok(atlas) = self.decode_basic_atlas(pet) else { return Vec::new(); };
        pet.extension_assets.iter()
            .filter(|asset| is_revertible_basic_action(&asset.id) && atlas_contains_action(&atlas, &asset.id))
            .map(|asset| asset.id.clone())
            .collect()
    }

    fn decode_basic_atlas(&self, pet: &PetEntryFile) -> Result<RgbaImage, String> {
        let relative = normalized_relative_path(&pet.spritesheet)
            .map_err(|_| "原图集路径不可用，当前覆盖已保留".to_string())?;
        let root = self.root.canonicalize()
            .map_err(|_| "原图集无法读取，当前覆盖已保留".to_string())?;
        let path = root.join(relative).canonicalize()
            .map_err(|_| "原图集无法读取，当前覆盖已保留".to_string())?;
        if !path.starts_with(&root) {
            return Err("原图集不在运行目录内，当前覆盖已保留".to_string());
        }
        let metadata = fs::metadata(&path)
            .map_err(|_| "原图集无法读取，当前覆盖已保留".to_string())?;
        if metadata.len() > MAX_ASSET_BYTES {
            return Err("原图集过大，当前覆盖已保留".to_string());
        }
        let reader = ImageReader::open(path)
            .and_then(|reader| reader.with_guessed_format())
            .map_err(|_| "原图集无法读取，当前覆盖已保留".to_string())?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some((CELL_WIDTH * ATLAS_COLUMNS) as u32);
        limits.max_image_height = Some((CELL_HEIGHT * 32) as u32);
        let mut reader = reader;
        reader.limits(limits);
        reader.decode().map(|image| image.to_rgba8())
            .map_err(|_| "原图集无法解码，当前覆盖已保留".to_string())
    }

    pub fn runtime_asset(&self, asset_path: &str) -> Result<RuntimeAsset, String> {
        let normalized = normalized_relative_path(asset_path)?;
        let allowed = self.allowed_assets()?;
        if !allowed.contains(&normalized) && !self.is_owned_story_asset(&normalized)? {
            return Err("该资源不在当前宠物清单的预览白名单内".to_string());
        }

        let runtime_root = self
            .root
            .canonicalize()
            .map_err(|err| format!("运行目录不可用: {err}"))?;
        let asset = runtime_root.join(&normalized);
        let canonical = asset
            .canonicalize()
            .map_err(|_| format!("资源不存在: {normalized}"))?;
        if !canonical.starts_with(&runtime_root) {
            return Err("资源越过运行目录边界".to_string());
        }

        let metadata = fs::metadata(&canonical).map_err(|err| err.to_string())?;
        if metadata.len() > MAX_ASSET_BYTES {
            return Err("资源过大，不适合桌宠窗口直接加载".to_string());
        }

        let bytes = fs::read(&canonical).map_err(|err| err.to_string())?;
        let mime = mime_type(&normalized).to_string();
        Ok(RuntimeAsset {
            path: normalized,
            mime_type: mime.clone(),
            data_url: format!("data:{mime};base64,{}", BASE64.encode(bytes)),
        })
    }

    pub fn existing_asset_relative(&self, asset_path: &str) -> Option<String> {
        let normalized = normalized_relative_path(asset_path).ok()?;
        if !self.allowed_assets().ok()?.contains(&normalized) && !self.is_owned_story_asset(&normalized).ok()? {
            return None;
        }
        let root = self.root.canonicalize().ok()?;
        let candidate = root.join(&normalized).canonicalize().ok()?;
        if candidate.starts_with(&root) && candidate.is_file() {
            Some(normalized)
        } else {
            None
        }
    }

    // 尚未保存的写作图片也需要预览；只允许已登记宠物的专用图片目录。
    // 文件读取仍经过 canonicalize 和运行目录边界检查，不暴露任意本机路径。
    fn is_owned_story_asset(&self, relative: &str) -> Result<bool, String> {
        let parts = relative.split('/').collect::<Vec<_>>();
        if parts.len() != 4 || parts[0] != "pet-state"
            || !matches!(parts[2], "story-assets" | "story-backgrounds")
            || !parts[3].to_ascii_lowercase().ends_with(".png") {
            return Ok(false);
        }
        Ok(self.family()?.pets.iter().any(|pet| pet.id == parts[1]))
    }

    pub fn update_settings(&self, patch: SettingsPatch) -> Result<SettingsSummary, String> {
        let mut settings = self.settings_value()?;
        let previous_roam = read_roam_units(&settings);
        let object = settings
            .as_object_mut()
            .ok_or_else(|| "设置文件格式不正确".to_string())?;

        set_number(object, "scale", patch.scale, 0.2, 1.5);
        set_number(object, "opacity", patch.opacity, 0.2, 1.0);
        set_number(object, "animation_speed", patch.animation_speed, 0.2, 3.0);
        set_bool(object, "always_on_top", patch.always_on_top);
        set_bool(object, "keep_on_screen", patch.keep_on_screen);
        set_bool(
            object,
            "lock_size_across_monitors",
            patch.lock_size_across_monitors,
        );
        set_choice(
            object,
            "bubble_style",
            patch.bubble_style,
            &["soft", "rounded", "cloud", "thought", "note", "caption", "comic", "minimal", "pixel"],
        )?;
        set_color(object, "bubble_fill", patch.bubble_fill)?;
        set_color(object, "bubble_outline", patch.bubble_outline)?;
        set_color(object, "bubble_text", patch.bubble_text)?;
        set_number(object, "bubble_duration", patch.bubble_duration, 1.5, 20.0);
        set_bool(object, "talk_enabled", patch.talk_enabled);
        set_number(object, "talk_interval", patch.talk_interval, 15.0, 3600.0);
        set_number(
            object,
            "talk_after_interaction_delay",
            patch.talk_after_interaction_delay,
            0.0,
            120.0,
        );
        set_bool(object, "roam_enabled", patch.roam_enabled);
        set_number(object, "roam_interval", patch.roam_interval, 3.0, 600.0);
        if patch.roam_speed.is_some() || patch.roam_distance.is_some() || patch.roam_distance_unit.is_some() || patch.roam_units_version.is_some() {
            let version = patch.roam_units_version.ok_or("请在巡游设置中确认速度和距离单位后保存")?;
            let unit = patch.roam_distance_unit.as_deref().unwrap_or(previous_roam.unit);
            let speed = patch.roam_speed.unwrap_or(previous_roam.speed);
            let distance = patch.roam_distance.unwrap_or(previous_roam.distance);
            if version != 2 || !valid_roam_units(speed, distance, unit) {
                return Err("巡游单位或数值不正确，请重新选择速度和距离后保存".into());
            }
            object.insert("roam_speed".into(), json!(speed));
            object.insert("roam_distance".into(), json!(distance));
            object.insert("roam_distance_unit".into(), json!(unit));
            object.insert("roam_units_version".into(), json!(2));
        }
        set_bool(object, "roam_allow_center", patch.roam_allow_center);
        set_bool(
            object,
            "roam_current_monitor_only",
            patch.roam_current_monitor_only,
        );
        set_bool(object, "multi_monitor_roam", patch.multi_monitor_roam);
        set_bool(
            object,
            "primary_monitor_edge_only",
            patch.primary_monitor_edge_only,
        );
        set_bool(
            object,
            "secondary_monitor_full_roam",
            patch.secondary_monitor_full_roam,
        );
        set_number(object, "drag_sensitivity", patch.drag_sensitivity, 0.2, 2.0);
        set_number(object, "inertia", patch.inertia, 0.0, 1.0);
        set_number(
            object,
            "idle_action_interval",
            patch.idle_action_interval,
            3.0,
            1200.0,
        );
        set_choice(
            object,
            "panel_theme",
            patch.panel_theme,
            &["dawn", "clear", "garden", "night"],
        )?;
        set_bool(object, "panel_advanced", patch.panel_advanced);
        set_bool(object, "panel_pinned", patch.panel_pinned);
        for (key, value) in [
            ("default_image_dir", patch.default_image_dir),
            ("default_upload_dir", patch.default_upload_dir),
            ("default_export_dir", patch.default_export_dir),
        ] {
            if let Some(value) = value {
                let value = value.trim();
                if value.len() > 4096 || value.chars().any(char::is_control) {
                    return Err("目录路径不正确，请重新选择".to_string());
                }
                if !value.is_empty() && (!Path::new(value).is_dir() || fs::read_dir(value).is_err()) {
                    return Err("所填目录不可用，请重新选择或留空使用默认位置".to_string());
                }
                object.insert(key.to_string(), Value::String(value.to_string()));
            }
        }
        set_choice(
            object,
            "panel_navigation",
            patch.panel_navigation,
            &["top", "left", "bottom"],
        )?;
        set_bool(object, "panel_minimal", patch.panel_minimal);
        set_choice(object, "panel_font", patch.panel_font, &["default", "system", "serif"])?;
        set_number(object, "panel_font_scale", patch.panel_font_scale, 0.8, 1.4);
        set_number(object, "panel_corner", patch.panel_corner, -1.0, 32.0);
        set_choice(object, "panel_border", patch.panel_border, &["clear", "soft", "none"])?;
        set_number(object, "panel_background_opacity", patch.panel_background_opacity, 0.0, 1.0);
        if let Some(background) = patch.panel_background {
            if !background.is_empty() {
                let normalized = normalized_relative_path(&background)?;
                if !normalized.starts_with("panel-background/") || normalized.split('/').count() != 2 {
                    return Err("背景图片路径不正确，请重新选择".into());
                }
                let root = self.root.canonicalize().map_err(|_| "运行目录不可用")?;
                let file = root.join(&normalized).canonicalize().map_err(|_| "背景图片不可用，请重新选择")?;
                if !file.starts_with(&root) || !file.is_file() { return Err("背景图片不在运行目录中".into()); }
                if fs::metadata(&file).map_err(|_| "背景图片不可读取")?.len() > MAX_ASSET_BYTES { return Err("工作台背景图片不能超过 15 MB".into()); }
                crate::appearance::image_bytes(&file)?;
            }
            object.insert("panel_background".into(), Value::String(background));
        }
        if let Some(order) = patch.settings_order {
            if !valid_settings_order(&order) { return Err("设置目录顺序不正确，请重新调整".into()); }
            object.insert("settings_order".into(), serde_json::to_value(order).map_err(|_| "设置目录顺序无法保存")?);
        }
        set_bool(object, "ai_enabled", patch.ai_enabled);
        set_bool(object, "ai_fallback_enabled", patch.ai_fallback_enabled);
        if let Some(actions) = patch.quick_menu_actions {
            let pet = self.current_pet_entry()?;
            let mut supported: HashSet<String> = pet.supported_actions.into_iter().collect();
            if supported.contains("running-left") && supported.contains("running-right") {
                supported.insert("running".to_string());
            }
            let mut seen = HashSet::new();
            let filtered: Vec<Value> = actions
                .into_iter()
                .filter(|action| supported.contains(action) && !["waving", "running", "jumping", "waiting"].contains(&action.as_str()) && seen.insert(action.clone()))
                .map(Value::String)
                .collect();
            object.insert("quick_menu_actions".to_string(), Value::Array(filtered));
        }

        write_json_file(&self.root.join(SETTINGS_FILE), &settings)?;
        self.settings_summary()
    }

    pub fn set_chat_role_skill(&self, role_id: &str) -> Result<(), String> {
        let mut settings = self.settings_value()?;
        let object = settings
            .as_object_mut()
            .ok_or_else(|| "设置文件格式不正确".to_string())?;
        object.insert(
            "ai_chat_role_skill".to_string(),
            Value::String(role_id.to_string()),
        );
        write_json_file(&self.root.join(SETTINGS_FILE), &settings)
    }

    pub fn save_pet_position(&self, x: i32, y: i32) -> Result<(), String> {
        let mut settings = self.settings_value()?;
        let object = settings
            .as_object_mut()
            .ok_or_else(|| "设置文件格式不正确".to_string())?;
        object.insert("position_x".to_string(), json!(x));
        object.insert("position_y".to_string(), json!(y));
        write_json_file(&self.root.join(SETTINGS_FILE), &settings)
    }

    pub fn switch_pet(&self, pet_id: &str) -> Result<PetManifest, String> {
        validate_pet_id(pet_id)?;
        let pet = self.pet_entry(pet_id)?;
        if pet.status != "ready" || pet.spritesheet.trim().is_empty() {
            return Err("这个形象还没有准备好可播放的动作".to_string());
        }

        let mut family = self.read_value(FAMILY_FILE)?;
        let family_object = family
            .as_object_mut()
            .ok_or_else(|| "宠物清单格式不正确".to_string())?;
        family_object.insert(
            "current_pet_id".to_string(),
            Value::String(pet_id.to_string()),
        );

        let mut settings = self.settings_value()?;
        let settings_object = settings
            .as_object_mut()
            .ok_or_else(|| "设置文件格式不正确".to_string())?;
        settings_object.insert(
            "current_pet_id".to_string(),
            Value::String(pet_id.to_string()),
        );

        write_json_file(&self.root.join(FAMILY_FILE), &family)?;
        write_json_file(&self.root.join(SETTINGS_FILE), &settings)?;
        self.manifest(Some(pet_id))
    }

    pub fn update_pet_profile(&self, input: PetProfileInput) -> Result<PetSummary, String> {
        validate_pet_id(&input.pet_id)?;
        let display_name = clean_text(&input.display_name, 32, "宠物名字不能为空")?;
        let species = clean_optional_text(&input.species, 40);
        let description = clean_optional_text(&input.description, 500);
        let category_group = clean_optional_text(&input.category_group, 40);
        let category = clean_optional_text(&input.category, 40);
        let category_subtype = clean_optional_text(&input.category_subtype, 60);
        let category_detail = clean_optional_text(&input.category_detail, 120);
        let mut family = self.read_value(FAMILY_FILE)?;
        let pets = family
            .get_mut("pets")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| "宠物清单格式不正确".to_string())?;
        let pet = pets
            .iter_mut()
            .find(|item| item.get("id").and_then(Value::as_str) == Some(input.pet_id.as_str()))
            .ok_or_else(|| "没有找到这个宠物档案".to_string())?;
        let object = pet
            .as_object_mut()
            .ok_or_else(|| "宠物档案格式不正确".to_string())?;
        object.insert("display_name".to_string(), Value::String(display_name));
        object.insert("species".to_string(), Value::String(species));
        object.insert("description".to_string(), Value::String(description));
        object.insert("category_group".to_string(), Value::String(category_group));
        object.insert("category".to_string(), Value::String(category));
        object.insert(
            "category_subtype".to_string(),
            Value::String(category_subtype),
        );
        object.insert(
            "category_detail".to_string(),
            Value::String(category_detail),
        );
        write_json_file(&self.root.join(FAMILY_FILE), &family)?;
        let updated = self.pet_entry(&input.pet_id)?;
        Ok(self.pet_summary(&updated))
    }

    pub fn companion_summary(&self, pet_id: &str) -> Result<CompanionSummary, String> {
        validate_pet_id(pet_id)?;
        let value = self.companion_value(pet_id)?;
        Ok(companion_summary_from_value(&value))
    }

    pub fn record_interaction(&self, pet_id: &str, kind: &str) -> Result<CompanionSummary, String> {
        validate_pet_id(pet_id)?;
        let path = format!("pet-state/{pet_id}/companion-state.json");
        let mut value = self.companion_value(pet_id)?;
        apply_daily_companion_bonus(&mut value);
        let object = value
            .as_object_mut()
            .ok_or_else(|| "陪伴状态格式不正确".to_string())?;
        let (counter, xp_gain) = match kind {
            "chat" => ("talks", 4_u64),
            "talk" => ("talks", 1_u64),
            "roam" => ("roams", 1_u64),
            "manual_action" => ("manual_actions", 2_u64),
            _ => ("interactions", 2_u64),
        };
        let current_counter = object.get(counter).and_then(value_as_u64).unwrap_or(0);
        let current_xp = object.get("xp").and_then(value_as_u64).unwrap_or(0);
        object.insert(counter.to_string(), json!(current_counter.saturating_add(1)));
        if kind == "chat" {
            let interactions = object.get("interactions").and_then(value_as_u64).unwrap_or(0);
            object.insert("interactions".to_string(), json!(interactions.saturating_add(1)));
        }
        let updated_xp = current_xp.saturating_add(xp_gain);
        object.insert("xp".to_string(), json!(updated_xp));
        object.insert(
            "level".to_string(),
            json!(level_for_xp(updated_xp).0),
        );
        // 日期由每日奖励逻辑统一维护，避免时钟倒退覆盖最后陪伴日后重复领奖。
        object.insert("last_saved_at".to_string(), Value::String(now_text()));
        write_json_file(&self.root.join(path), &value)?;
        Ok(companion_summary_from_value(&value))
    }

    pub fn add_companion_seconds(&self, pet_id: &str, seconds: u64) -> Result<(), String> {
        validate_pet_id(pet_id)?;
        let path = format!("pet-state/{pet_id}/companion-state.json");
        let mut value = self.companion_value(pet_id)?;
        apply_daily_companion_bonus(&mut value);
        let object = value
            .as_object_mut()
            .ok_or_else(|| "陪伴状态格式不正确".to_string())?;
        let total = object
            .get("total_seconds")
            .and_then(value_as_u64)
            .unwrap_or(0);
        object.insert("total_seconds".to_string(), json!(total.saturating_add(seconds)));
        object.insert("last_saved_at".to_string(), Value::String(now_text()));
        write_json_file(&self.root.join(path), &value)
    }

    fn companion_value(&self, pet_id: &str) -> Result<Value, String> {
        let path = self
            .root
            .join("pet-state")
            .join(pet_id)
            .join("companion-state.json");
        if path.is_file() {
            return read_json_file(&path);
        }
        if pet_id == "danhuang" {
            let legacy = self.root.join("companion-state.json");
            if legacy.is_file() {
                return read_json_file(&legacy);
            }
        }
        Ok(default_companion_value())
    }

    fn allowed_assets(&self) -> Result<HashSet<String>, String> {
        let family = self.family()?;
        let mut allowed = HashSet::new();
        if let Ok(settings) = self.settings_value() {
            if let Ok(path) = normalized_relative_path(&string_value(&settings, "panel_background", "")) {
                if path.starts_with("panel-background/") && path.split('/').count() == 2 { allowed.insert(path); }
            }
        }
        for pet in family.pets {
            for candidate in [pet.identity_image, pet.spritesheet] {
                if let Ok(path) = normalized_relative_path(&candidate) {
                    allowed.insert(path);
                }
            }
            for candidate in pet.reference_images {
                if let Ok(path) = normalized_relative_path(&candidate) {
                    allowed.insert(path);
                }
            }
            for asset in pet.extension_assets {
                if let Ok(path) = normalized_relative_path(&asset.strip) {
                    allowed.insert(path);
                }
            }
            let chat_ui = format!("pet-state/{}/chat-ui-settings.json", pet.id);
            if let Ok(value) = self.read_value(&chat_ui) {
                if let Ok(path) =
                    normalized_relative_path(&string_value(&value, "background_image", ""))
                {
                    allowed.insert(path);
                }
            }
            let stories = format!("pet-state/{}/pet-stories.json", pet.id);
            let editor = format!("pet-state/{}/story-editor-settings.json", pet.id);
            if let Ok(value) = self.read_value(&editor) {
                if let Ok(path) = normalized_relative_path(&string_value(&value, "background_image", "")) {
                    allowed.insert(path);
                }
            }
            if let Ok(value) = self.read_value(&stories) {
                if let Some(entries) = value.get("entries").and_then(Value::as_array) {
                    for entry in entries {
                        for candidate in string_array(entry, "image_refs") {
                            if let Ok(path) = normalized_relative_path(&candidate) {
                                allowed.insert(path);
                            }
                        }
                    }
                }
            }
        }
        Ok(allowed)
    }
}

fn valid_settings_order(order: &SettingsOrder) -> bool {
    fn valid(values: &[String], allowed: &[&str]) -> bool {
        let mut seen = HashSet::new();
        values.iter().all(|value| allowed.contains(&value.as_str()) && seen.insert(value))
    }
    valid(&order.groups, &["display", "pet", "ai", "data"]) && valid(&order.items,
        &["settings", "appearance", "appearance-navigation", "appearance-font", "appearance-corners", "appearance-border", "appearance-background", "appearance-pet-size", "appearance-bubble", "behavior", "patrol", "ai-text", "ai-image", "ai-free", "security"])
}

#[cfg(test)]
mod settings_order_tests {
    use super::*;

    #[test]
    fn accepts_partial_order_and_rejects_unknown_or_duplicate_ids() {
        assert!(valid_settings_order(&SettingsOrder { groups: vec!["ai".into(), "display".into()], items: vec!["ai-image".into(), "ai-text".into()] }));
        assert!(valid_settings_order(&SettingsOrder::default()));
        assert!(!valid_settings_order(&SettingsOrder { groups: vec!["ai".into(), "ai".into()], items: vec![] }));
        assert!(!valid_settings_order(&SettingsOrder { groups: vec![], items: vec!["unknown".into()] }));
    }
}

fn is_runtime_root(path: &Path) -> bool {
    path.join(FAMILY_FILE).is_file() && path.join(SETTINGS_FILE).is_file()
}

fn read_json_file<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let raw =
        fs::read_to_string(path).map_err(|err| format!("读取失败 {}: {err}", path.display()))?;
    serde_json::from_str(&raw).map_err(|err| format!("JSON 解析失败 {}: {err}", path.display()))
}

fn write_json_file(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("创建数据目录失败: {err}"))?;
    }
    let bytes =
        serde_json::to_vec_pretty(value).map_err(|err| format!("JSON 序列化失败: {err}"))?;
    let temp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    {
        let mut file =
            fs::File::create(&temp).map_err(|err| format!("创建临时数据文件失败: {err}"))?;
        file.write_all(&bytes)
            .map_err(|err| format!("写入临时数据文件失败: {err}"))?;
        file.write_all(b"\n")
            .map_err(|err| format!("写入换行失败: {err}"))?;
        file.sync_all()
            .map_err(|err| format!("同步数据文件失败: {err}"))?;
    }
    replace_file(&temp, path).map_err(|err| format!("保存数据文件失败: {err}"))?;
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn replace_file(temp: &Path, target: &Path) -> std::io::Result<()> {
    fs::rename(temp, target)
}

#[cfg(windows)]
pub(crate) fn replace_file(temp: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;

    if !target.exists() {
        return fs::rename(temp, target);
    }

    let target_wide: Vec<u16> = target
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let temp_wide: Vec<u16> = temp
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let replaced = unsafe {
        ReplaceFileW(
            target_wide.as_ptr(),
            temp_wide.as_ptr(),
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if replaced == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn normalized_relative_path(path: &str) -> Result<String, String> {
    let normalized = path.replace('\\', "/").trim().to_string();
    if normalized.is_empty()
        || normalized.contains(':')
        || normalized.starts_with('/')
        || normalized.starts_with('~')
    {
        return Err("只允许运行目录内的相对资源路径".to_string());
    }
    if Path::new(&normalized).components().any(|part| {
        matches!(
            part,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return Err("资源路径不能越过运行目录".to_string());
    }
    let extension = Path::new(&normalized)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp") {
        return Err("该资源格式不允许预览".to_string());
    }
    Ok(normalized)
}

fn safe_runtime_relative_path(path: &str) -> Result<String, String> {
    let normalized = path.replace('\\', "/").trim().to_string();
    if normalized.is_empty()
        || normalized.contains(':')
        || normalized.starts_with('/')
        || normalized.starts_with('~')
        || Path::new(&normalized)
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("恢复路径不安全".to_string());
    }
    Ok(normalized)
}

fn mime_type(path: &str) -> &'static str {
    match Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

fn action_spec(pet: &PetEntryFile, action_id: &str, quick_actions: &HashSet<&str>) -> ActionSpec {
    let extension = pet
        .extension_assets
        .iter()
        .find(|asset| asset.id == action_id);
    let base_action = matches!(
        action_id,
        "idle" | "running-right" | "running-left" | "running" | "waving" | "jumping" | "waiting"
    );

    if let Some(asset) = extension {
        let frame_count = asset.frames.clamp(1, 16);
        return ActionSpec {
            id: action_id.to_string(),
            label: if asset.label.trim().is_empty() {
                action_label_for_pet(pet, action_id)
            } else {
                asset.label.clone()
            },
            source: "extension".to_string(),
            asset_path: asset.strip.clone(),
            row: None,
            frame_count,
            durations: normalized_durations(asset, frame_count),
            in_quick_menu: quick_actions.contains(action_id),
            base_action,
            playable: !asset.strip.trim().is_empty(),
            can_revert_override: false,
        };
    }

    if let Some((row, durations)) = atlas_action(action_id) {
        return ActionSpec {
            id: action_id.to_string(),
            label: action_label_for_pet(pet, action_id),
            source: "atlas".to_string(),
            asset_path: pet.spritesheet.clone(),
            row: Some(row),
            frame_count: durations.len(),
            durations,
            in_quick_menu: quick_actions.contains(action_id),
            base_action,
            playable: !pet.spritesheet.trim().is_empty(),
            can_revert_override: false,
        };
    }

    ActionSpec {
        id: action_id.to_string(),
        label: action_label_for_pet(pet, action_id),
        source: "unknown".to_string(),
        asset_path: String::new(),
        row: None,
        frame_count: 1,
        durations: vec![300],
        in_quick_menu: quick_actions.contains(action_id),
        base_action,
        playable: false,
        can_revert_override: false,
    }
}

fn is_revertible_basic_action(action_id: &str) -> bool {
    matches!(action_id, "idle" | "running-right" | "running-left" | "waving" | "jumping")
}

fn atlas_contains_action(atlas: &RgbaImage, action_id: &str) -> bool {
    let Some((row, durations)) = atlas_action(action_id) else { return false; };
    if atlas.width() < (durations.len() * CELL_WIDTH) as u32
        || atlas.height() < ((row + 1) * CELL_HEIGHT) as u32
    {
        return false;
    }
    (0..durations.len()).all(|frame| atlas
        .view((frame * CELL_WIDTH) as u32, (row * CELL_HEIGHT) as u32, CELL_WIDTH as u32, CELL_HEIGHT as u32)
        .pixels().any(|(_, _, pixel)| pixel.0[3] > 0))
}

fn normalized_durations(asset: &ExtensionAssetFile, frame_count: usize) -> Vec<u64> {
    let mut durations: Vec<u64> = asset
        .durations
        .iter()
        .copied()
        .take(frame_count)
        .map(|value| value.clamp(40, 1200))
        .collect();
    while durations.len() < frame_count {
        durations.push(180);
    }
    durations
}

pub(crate) fn atlas_action(action_id: &str) -> Option<(usize, Vec<u64>)> {
    let result = match action_id {
        "idle" => (0, vec![260, 150, 150, 170, 170, 320]),
        "running-right" => (1, vec![58, 54, 50, 54, 58, 50, 54, 68]),
        "running-left" => (2, vec![58, 54, 50, 54, 58, 50, 54, 68]),
        "waving" => (3, vec![170, 120, 120, 220]),
        "jumping" => (4, vec![80, 75, 90, 95, 140]),
        "failed" => (5, vec![120, 100, 120, 140, 160, 180, 180, 260]),
        "waiting" => (6, vec![220, 180, 180, 220, 180, 260]),
        "running" => (7, vec![62, 58, 54, 58, 62, 74]),
        "review" => (8, vec![210, 190, 220, 190, 190, 260]),
        "standing" => (9, vec![240, 220, 260, 220, 280, 220, 240, 320]),
        "tongue" => (10, vec![140, 140, 150, 150, 150, 150, 160, 220]),
        "lying" => (11, vec![190, 190, 230, 260, 260, 300, 300, 360]),
        "stretching" => (12, vec![130, 140, 150, 170, 190, 180, 170, 230]),
        "sleeping" => (13, vec![420, 480, 460, 520, 480, 540, 500, 560]),
        "sniffing" => (14, vec![130, 130, 140, 150, 170, 170, 160, 220]),
        "rolling" => (15, vec![120, 110, 110, 115, 115, 110, 120, 180]),
        "crying" => (16, vec![220, 200, 210, 230, 250, 230, 210, 300]),
        "chase-butterfly" => (17, vec![72, 66, 62, 66, 72, 66, 62, 88]),
        "angry" => (18, vec![130, 110, 130, 110, 170, 140, 140, 240]),
        _ => return None,
    };
    Some(result)
}

/// 与素材工具共用形态目录；只读取分类，不改变已登记素材和固定槽位。
pub(crate) fn material_preset_for_pet(pet: &PetEntryFile) -> &'static Value {
    let data = MATERIAL_PRESETS.get_or_init(|| serde_json::from_str(include_str!("../../src/features/panel/petMaterialPresets.json")).unwrap_or(Value::Null));
    let presets = &data["presets"];
    for id in [&pet.category_subtype, &pet.category] {
        if let Some(preset) = presets.get(id.as_str()) { return preset; }
        if let Some(preset) = data["aliases"].get(id.as_str()).and_then(Value::as_str).and_then(|alias| presets.get(alias)) { return preset; }
    }
    let description = pet.description.as_deref().unwrap_or("");
    let text = format!("{} {} {} {} {}", pet.display_name, pet.species, pet.category, pet.category_detail, description).to_lowercase();
    if let Some(rules) = data["inferenceRules"].as_array() {
        for rule in rules {
            let Some(id) = rule.get(0).and_then(Value::as_str) else { continue; };
            let matches = rule.get(1).and_then(Value::as_array).is_some_and(|words| words.iter().filter_map(Value::as_str).any(|word| text.contains(&word.to_lowercase())));
            if matches {
                if let Some(preset) = presets.get(id).or_else(|| data["aliases"].get(id).and_then(Value::as_str).and_then(|alias| presets.get(alias))) { return preset; }
            }
        }
    }
    &presets["other"]
}

pub(crate) fn action_label_for_pet(pet: &PetEntryFile, action_id: &str) -> String {
    let index = match action_id { "idle" => Some(0), "running-right" => Some(1), "running-left" => Some(2), "waving" => Some(3), "jumping" => Some(4), _ => None };
    if let Some(label) = index.and_then(|index| material_preset_for_pet(pet)["base_labels"].get(index)).and_then(Value::as_str).filter(|label| !label.trim().is_empty()) { return label.to_string(); }
    if action_id == "running" {
        return match material_preset_for_pet(pet)["movement"].as_str() { Some(movement) if movement.contains("漂") => "漂动一小段", Some(movement) if movement.contains("走") => "走一小段", _ => "移动一小段" }.to_string();
    }
    action_label(action_id)
}

pub fn action_label(action_id: &str) -> String {
    if let Some(value) = action_id.strip_prefix("custom:") {
        return value.replace('-', " ");
    }

    match action_id {
        "idle" => "待机",
        "running-right" => "向右跑",
        "running-left" => "向左跑",
        "waving" => "挥爪",
        "jumping" => "跳一下",
        "waiting" => "等一下",
        "review" => "陪我一会",
        "failed" => "委屈一下",
        "running" => "跑一小段",
        "standing" => "站一会",
        "tongue" => "吐舌头",
        "lying" => "卧倒",
        "stretching" => "伸懒腰",
        "sleeping" => "打个盹",
        "sniffing" => "闻一闻",
        "rolling" => "打个滚",
        "crying" => "哭一下",
        "chase-butterfly" => "追蝴蝶",
        "angry" => "生气一下",
        value => value,
    }
    .to_string()
}

#[cfg(test)]
mod material_action_label_tests {
    use super::*;

    fn pet(subtype: &str) -> PetEntryFile {
        serde_json::from_value(json!({"id":"qa-label-only","category_subtype":subtype})).unwrap()
    }

    #[test]
    fn material_labels_follow_human_bird_and_floating_bodies_without_changing_slots() {
        assert_eq!(action_label_for_pet(&pet("q_character"), "waving"), "招手");
        assert_eq!(action_label_for_pet(&pet("q_character"), "running-right"), "向右走");
        assert_eq!(action_label_for_pet(&pet("small_flying_bird"), "waving"), "拍翅");
        assert_eq!(action_label_for_pet(&pet("ghost"), "running-left"), "向左漂动");
        assert_eq!(action_label_for_pet(&pet("ghost"), "jumping"), "上浮一下");
        for (id, row, frames) in [("idle",0,6),("running-right",1,8),("running-left",2,8),("waving",3,4),("jumping",4,5)] {
            let (actual_row, durations) = atlas_action(id).unwrap();
            assert_eq!((actual_row, durations.len()), (row, frames));
        }
    }

    #[test]
    fn material_labels_preserve_saved_extension_names_and_infer_unclassified_pet() {
        let custom: PetEntryFile = serde_json::from_value(json!({"id":"qa-label-only","category_subtype":"q_character","extension_assets":[{"id":"waving","label":"向主人问好","strip":"qa.png","frames":4}]})).unwrap();
        assert_eq!(action_spec(&custom, "waving", &HashSet::new()).label, "向主人问好");
        let ghost: PetEntryFile = serde_json::from_value(json!({"id":"qa-label-only","description":"一只白色幽灵"})).unwrap();
        assert_eq!(action_label_for_pet(&ghost, "waving"), "挥手");
    }
}

fn apply_daily_companion_bonus(value: &mut Value) {
    let today = Local::now().date_naive();
    let today_text = today.to_string();
    let Some(object) = value.as_object_mut() else { return; };
    let already_awarded = object.get("daily_bonus_dates").and_then(Value::as_array)
        .is_some_and(|dates| dates.iter().any(|date| date.as_str() == Some(&today_text)));
    if already_awarded { return; }
    let last_date = object.get("last_active_date").and_then(Value::as_str)
        .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok());
    // 系统日期倒退不再次发放奖励，也不重置连续陪伴。
    if last_date.is_some_and(|date| date > today) { return; }
    let streak = if last_date == today.pred_opt() {
        object.get("streak_days").and_then(Value::as_u64).unwrap_or(0).saturating_add(1)
    } else if last_date == Some(today) {
        object.get("streak_days").and_then(Value::as_u64).unwrap_or(1).max(1)
    } else { 1 };
    let bonus = 10 + match streak { 3 => 10, 7 => 25, _ => 0 };
    let xp = object.get("xp").and_then(Value::as_u64).unwrap_or(0).saturating_add(bonus);
    object.insert("xp".to_string(), json!(xp));
    object.insert("level".to_string(), json!(level_for_xp(xp).0));
    object.insert("streak_days".to_string(), json!(streak));
    object.insert("last_active_date".to_string(), json!(today_text));
    let mut dates = object.get("daily_bonus_dates").and_then(Value::as_array).cloned().unwrap_or_default();
    dates.push(json!(today_text));
    if dates.len() > 30 { dates.drain(..dates.len() - 30); }
    object.insert("daily_bonus_dates".to_string(), json!(dates));
}

fn default_companion_value() -> Value {
    json!({
        "xp": 0,
        "level": 1,
        "created_date": Local::now().format("%Y-%m-%d").to_string(),
        "last_active_date": Local::now().format("%Y-%m-%d").to_string(),
        "streak_days": 0,
        "total_seconds": 0,
        "interactions": 0,
        "talks": 0,
        "roams": 0,
        "manual_actions": 0,
        "daily_bonus_dates": [],
        "last_saved_at": now_text()
    })
}

fn companion_summary_from_value(value: &Value) -> CompanionSummary {
    let xp = value.get("xp").and_then(value_as_u64).unwrap_or(0);
    let (level, title, current_level_xp, next_level_xp) = level_for_xp(xp);
    let total_seconds = value
        .get("total_seconds")
        .and_then(value_as_u64)
        .unwrap_or(0);
    CompanionSummary {
        level,
        title,
        xp,
        current_level_xp,
        next_level_xp,
        total_seconds,
        hours: (total_seconds as f64 / 3600.0 * 10.0).round() / 10.0,
        streak_days: value.get("streak_days").and_then(value_as_u64).unwrap_or(0),
        interactions: value
            .get("interactions")
            .and_then(value_as_u64)
            .unwrap_or(0),
        talks: value.get("talks").and_then(value_as_u64).unwrap_or(0),
        roams: value.get("roams").and_then(value_as_u64).unwrap_or(0),
        manual_actions: value
            .get("manual_actions")
            .and_then(value_as_u64)
            .unwrap_or(0),
    }
}

fn level_for_xp(xp: u64) -> (u64, String, u64, u64) {
    const LEVELS: &[(u64, &str, u64)] = &[
        (1, "回到身边", 0),
        (2, "认得气味", 30),
        (3, "桌边趴着", 80),
        (4, "等你回头", 150),
        (5, "小尾巴跟着", 250),
        (6, "守着主人", 400),
        (7, "安静陪伴", 600),
        (8, "家里的位置", 850),
        (9, "一直都在", 1150),
        (10, "家人", 1500),
    ];
    let mut current = LEVELS[0];
    for level in LEVELS {
        if xp >= level.2 {
            current = *level;
        } else {
            break;
        }
    }
    let mut next = LEVELS
        .iter()
        .find(|level| level.0 > current.0)
        .map(|level| level.2)
        .unwrap_or(current.2);
    if current.0 == 10 {
        const PERMANENT_NAMES: &[&str] = &[
            "一直陪着", "熟悉脚步", "守着灯光", "回家的路", "小窝常在", "晚风同行", "不离不散", "永远家人", "安稳守候", "岁月同行",
            "靠近一点", "灯下小窝", "回忆发光", "每晚都在", "尾巴轻摇", "家门常开", "心里有位", "温柔长住", "一起长久", "不会走远",
        ];
        let mut step = 350_u64;
        for level in 11..=9999 {
            next = current.2.saturating_add(step);
            if xp < next { break; }
            current = (level, PERMANENT_NAMES[((level - 11) as usize) % PERMANENT_NAMES.len()], next);
            step = ((step as f64 * 1.08) as u64 + 20).min(2400);
        }
        if current.0 == 9999 { next = current.2; }
    }
    (current.0, current.1.to_string(), current.2, next)
}

fn set_number(object: &mut Map<String, Value>, key: &str, value: Option<f64>, min: f64, max: f64) {
    if let Some(value) = value {
        object.insert(key.to_string(), json!(value.clamp(min, max)));
    }
}

fn set_bool(object: &mut Map<String, Value>, key: &str, value: Option<bool>) {
    if let Some(value) = value {
        object.insert(key.to_string(), Value::Bool(value));
    }
}

fn set_choice(
    object: &mut Map<String, Value>,
    key: &str,
    value: Option<String>,
    allowed: &[&str],
) -> Result<(), String> {
    if let Some(value) = value {
        if !allowed.contains(&value.as_str()) {
            return Err(format!("{key} 不是允许的选项"));
        }
        object.insert(key.to_string(), Value::String(value));
    }
    Ok(())
}

fn set_color(
    object: &mut Map<String, Value>,
    key: &str,
    value: Option<String>,
) -> Result<(), String> {
    if let Some(value) = value {
        if !is_hex_color(&value) {
            return Err(format!("{key} 需要使用 #RRGGBB 颜色"));
        }
        object.insert(key.to_string(), Value::String(value.to_ascii_uppercase()));
    }
    Ok(())
}

fn is_hex_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value
            .chars()
            .skip(1)
            .all(|character| character.is_ascii_hexdigit())
}

struct RoamUnitValues {
    speed: f64,
    distance: f64,
    unit: &'static str,
    notice: &'static str,
}

fn valid_roam_units(speed: f64, distance: f64, unit: &str) -> bool {
    speed.is_finite() && distance.is_finite() && (45.0..=1400.0).contains(&speed)
        && match unit {
            "screen_fraction" => (0.20..=0.95).contains(&distance),
            "px" => (30.0..=1200.0).contains(&distance),
            _ => false,
        }
}

pub fn default_settings_summary() -> SettingsSummary {
    SettingsSummary {
        scale: 0.5,
        opacity: 1.0,
        animation_speed: 0.7,
        always_on_top: true,
        keep_on_screen: true,
        lock_size_across_monitors: true,
        bubble_style: "thought".to_string(),
        bubble_fill: "#fffaf0".to_string(),
        bubble_outline: "#d59a4d".to_string(),
        bubble_text: "#473629".to_string(),
        bubble_duration: 5.0,
        talk_enabled: true,
        talk_interval: 120.0,
        talk_after_interaction_delay: 18.0,
        roam_enabled: true,
        roam_interval: 28.0,
        roam_speed: 115.0,
        roam_distance: 0.55,
        roam_units_version: 2,
        roam_distance_unit: "screen_fraction".to_string(),
        roam_units_notice: String::new(),
        roam_allow_center: false,
        roam_current_monitor_only: false,
        multi_monitor_roam: true,
        primary_monitor_edge_only: true,
        secondary_monitor_full_roam: true,
        drag_sensitivity: 0.85,
        inertia: 0.65,
        idle_action_interval: 35.0,
        panel_theme: "clear".to_string(),
        panel_navigation: "top".to_string(),
        panel_minimal: false,
        panel_font: "default".to_string(),
        panel_font_scale: 1.0,
        panel_corner: -1.0,
        panel_border: "soft".to_string(),
        panel_background: String::new(),
        panel_background_opacity: 0.24,
        settings_order: crate::models::SettingsOrder::default(),
        panel_advanced: false,
        panel_pinned: false,
        default_image_dir: String::new(),
        default_upload_dir: String::new(),
        default_export_dir: String::new(),
        quick_menu_actions: Vec::new(),
        position_x: None,
        position_y: None,
        ai_enabled: true,
        ai_fallback_enabled: true,
    }
}

// 只解释旧配置，不在读取时回写；保存巡游设置时才写入明确的 v2 单位。
fn read_roam_units(value: &Value) -> RoamUnitValues {
    let speed = value.get("roam_speed").and_then(Value::as_f64);
    let distance = value.get("roam_distance").and_then(Value::as_f64);
    if value.get("roam_speed").is_none() && value.get("roam_distance").is_none() && value.get("roam_units_version").is_none() && value.get("roam_distance_unit").is_none() {
        return RoamUnitValues { speed: 115.0, distance: 0.55, unit: "screen_fraction", notice: "" };
    }
    let raw_speed = speed.unwrap_or(115.0);
    let raw_distance = distance.unwrap_or(0.55);
    if value.get("roam_units_version").and_then(Value::as_u64) == Some(2) {
        let unit = value.get("roam_distance_unit").and_then(Value::as_str).unwrap_or("");
        if speed.is_some() && distance.is_some() && valid_roam_units(raw_speed, raw_distance, unit) {
            return RoamUnitValues { speed: raw_speed, distance: raw_distance,
                unit: if unit == "px" { "px" } else { "screen_fraction" }, notice: "" };
        }
    } else if value.get("roam_units_version").is_none() && value.get("roam_distance_unit").is_none() && speed.is_some() && distance.is_some() {
        if (45.0..=260.0).contains(&raw_speed) && (0.20..=0.95).contains(&raw_distance) {
            return RoamUnitValues { speed: raw_speed, distance: raw_distance, unit: "screen_fraction",
                notice: "已识别旧 Tk 设置：速度为像素/秒，距离为屏幕宽度比例；保存后记录明确单位。" };
        }
        if (0.5..=12.0).contains(&raw_speed) && (30.0..=1200.0).contains(&raw_distance) {
            return RoamUnitValues { speed: raw_speed * 3.0 / 0.028, distance: raw_distance, unit: "px",
                notice: "已识别旧 Vue 设置：按每 28 毫秒移动速度值 × 3 换算为像素/秒，原像素距离保留；保存后记录明确单位。" };
        }
    }
    RoamUnitValues { speed: raw_speed, distance: raw_distance, unit: "unknown",
        notice: "旧巡游设置的单位无法确认，原值已保留。请重新选择速度和距离并保存；确认前不会开始巡游。" }
}

#[cfg(test)]
mod roam_unit_migration_tests {
    use super::*;
    #[test]
    fn patrol_individual_changes_and_unknown_units_are_checked() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/roam-unit-patch-tests").join(Uuid::new_v4().simple().to_string());
        fs::create_dir_all(&root).unwrap();
        let store = RuntimeStore::for_test(root);
        store.write_value(SETTINGS_FILE, &json!({"roam_speed":115,"roam_distance":0.55,"roam_units_version":2,"roam_distance_unit":"screen_fraction"})).unwrap();
        let update = |speed, distance, version, unit: &str| SettingsPatch {
            roam_speed: Some(speed), roam_distance: Some(distance), roam_units_version: Some(version),
            roam_distance_unit: Some(unit.into()), ..SettingsPatch::default()
        };
        let result = store.update_settings(update(120.0, 0.55, 2, "screen_fraction")).unwrap();
        assert_eq!((result.roam_speed, result.roam_distance), (120.0, 0.55));
        let result = store.update_settings(update(120.0, 0.6, 2, "screen_fraction")).unwrap();
        assert_eq!((result.roam_speed, result.roam_distance), (120.0, 0.6));
        let old = json!({"roam_speed":15,"roam_distance":7000});
        store.write_value(SETTINGS_FILE, &old).unwrap();
        assert!(store.update_settings(update(15.0, 7000.0, 0, "unknown")).is_err());
        assert_eq!(store.settings_value().unwrap(), old);
    }
    #[test]
    fn tk_values_keep_screen_fraction_and_speed() {
        let old = json!({"roam_speed":115,"roam_distance":0.55});
        let value = read_roam_units(&old);
        assert_eq!((value.speed, value.distance, value.unit), (115.0, 0.55, "screen_fraction"));
        assert!(old.get("roam_units_version").is_none());
    }
    #[test]
    fn vue_values_convert_once_and_keep_pixel_distance() {
        let value = read_roam_units(&json!({"roam_speed":2.4,"roam_distance":180}));
        assert!((value.speed - 257.1428571428571).abs() < 0.00001);
        assert_eq!((value.distance, value.unit), (180.0, "px"));
        let saved = read_roam_units(&json!({"roam_speed":value.speed,"roam_distance":value.distance,"roam_units_version":2,"roam_distance_unit":value.unit}));
        assert_eq!(saved.speed, value.speed);
        assert!(saved.notice.is_empty());
    }
    #[test]
    fn unknown_units_do_not_clamp_or_guess() {
        for data in [json!({"roam_speed":15,"roam_distance":7000}), json!({"roam_speed":115,"roam_distance":0.55,"roam_units_version":3}), json!({"roam_speed":115,"roam_distance":0.55,"roam_distance_unit":"unknown-format"})] {
            let value = read_roam_units(&data);
            assert_eq!(value.unit, "unknown");
            assert_eq!(value.speed, data["roam_speed"].as_f64().unwrap());
            assert_eq!(value.distance, data["roam_distance"].as_f64().unwrap());
            assert!(!value.notice.is_empty());
        }
    }
    #[test]
    fn missing_half_of_legacy_pair_is_not_assumed_tk() {
        assert_eq!(read_roam_units(&json!({"roam_speed":115})).unit, "unknown");
        assert_eq!(read_roam_units(&json!({"roam_speed":"bad","roam_distance":null})).unit, "unknown");
        assert_eq!(read_roam_units(&json!({})).unit, "screen_fraction");
    }
}

fn number_value(value: &Value, key: &str, default: f64) -> f64 {
    value
        .get(key)
        .and_then(|item| item.as_f64().or_else(|| item.as_str()?.parse::<f64>().ok()))
        .unwrap_or(default)
}

fn bool_value(value: &Value, key: &str, default: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn string_value(value: &Value, key: &str, default: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or(default)
        .to_string()
}

fn color_value(value: &Value, key: &str, default: &str) -> String {
    let candidate = string_value(value, key, default);
    if is_hex_color(&candidate) {
        candidate
    } else {
        default.to_string()
    }
}

fn string_array(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn integer_value(value: &Value, key: &str) -> Option<i32> {
    value
        .get(key)
        .and_then(|item| item.as_i64().or_else(|| item.as_str()?.parse::<i64>().ok()))
        .and_then(|item| i32::try_from(item).ok())
}

fn value_as_u64(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_i64().and_then(|item| u64::try_from(item).ok()))
        .or_else(|| value.as_str()?.parse::<u64>().ok())
}

pub fn now_text() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

pub fn clean_text(value: &str, max_chars: usize, empty_message: &str) -> Result<String, String> {
    let clean = value.trim();
    if clean.is_empty() {
        return Err(empty_message.to_string());
    }
    Ok(clean.chars().take(max_chars).collect())
}

pub fn clean_optional_text(value: &str, max_chars: usize) -> String {
    value.trim().chars().take(max_chars).collect()
}

pub fn validate_pet_id(pet_id: &str) -> Result<(), String> {
    if pet_id.is_empty()
        || pet_id.len() > 80
        || !pet_id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err("宠物 ID 不合法".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod long_term_companion_tests {
    use super::*;

    #[test]
    fn growth_continues_after_ten_with_tk_thresholds_and_titles() {
        assert_eq!(level_for_xp(1499), (9, "一直都在".into(), 1150, 1500));
        assert_eq!(level_for_xp(1500), (10, "家人".into(), 1500, 1850));
        assert_eq!(level_for_xp(1849).0, 10);
        assert_eq!(level_for_xp(1850), (11, "一直陪着".into(), 1850, 2248));
        assert_eq!(level_for_xp(2248), (12, "熟悉脚步".into(), 2248, 2697));
        let last = level_for_xp(u64::MAX);
        assert_eq!(last.0, 9999);
        assert_eq!(last.2, last.3);
    }

    #[test]
    fn successful_chat_records_one_interaction_and_four_xp_without_changing_other_pet() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/companion-growth-tests").join(Uuid::new_v4().simple().to_string());
        fs::create_dir_all(&root).unwrap();
        let store = RuntimeStore::for_test(root);
        let today = Local::now().date_naive().to_string();
        let seed = json!({"xp":1848,"level":10,"last_active_date":today,"daily_bonus_dates":[today],"interactions":3,"talks":4});
        store.write_value("pet-state/pet-a/companion-state.json", &seed).unwrap();
        store.write_value("pet-state/pet-b/companion-state.json", &seed).unwrap();
        let before = fs::read(store.root().join("pet-state/pet-b/companion-state.json")).unwrap();
        let updated = store.record_interaction("pet-a", "chat").unwrap();
        assert_eq!(updated.xp, 1852);
        assert_eq!(updated.level, 11);
        assert_eq!(updated.interactions, 4);
        assert_eq!(updated.talks, 5);
        assert_eq!(fs::read(store.root().join("pet-state/pet-b/companion-state.json")).unwrap(), before);
    }
}

#[cfg(test)]
mod tk_settings_compat_tests {
    use super::*;

    #[test]
    fn tk_lower_intervals_and_full_inertia_survive_read_save_and_reload() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/tk-settings-compat-tests")
            .join(Uuid::new_v4().simple().to_string());
        fs::create_dir_all(&root).unwrap();
        let store = RuntimeStore::for_test(root);
        for idle in [3.0, 4.0] {
            let seed = json!({"talk_interval":15.0,"idle_action_interval":idle,"inertia":1.0,
                "panel_theme":"garden","scale":0.8,"roam_speed":115.0,"roam_distance":0.55});
            store.write_value(SETTINGS_FILE, &seed).unwrap();
            let bytes = fs::read(store.root().join(SETTINGS_FILE)).unwrap();
            let read = store.settings_summary().unwrap();
            assert_eq!((read.talk_interval, read.idle_action_interval, read.inertia), (15.0, idle, 1.0));
            assert_eq!(fs::read(store.root().join(SETTINGS_FILE)).unwrap(), bytes);
            store.update_settings(SettingsPatch { talk_interval: Some(15.0), idle_action_interval: Some(idle),
                inertia: Some(1.0), ..SettingsPatch::default() }).unwrap();
            let reloaded = RuntimeStore::for_test(store.root().to_path_buf());
            assert_eq!(reloaded.settings_value().unwrap(), seed);
            let read = reloaded.settings_summary().unwrap();
            assert_eq!((read.talk_interval, read.idle_action_interval, read.inertia), (15.0, idle, 1.0));
        }
        let bounded = store.update_settings(SettingsPatch { talk_interval: Some(1.0), idle_action_interval: Some(1.0),
            inertia: Some(2.0), ..SettingsPatch::default() }).unwrap();
        assert_eq!((bounded.talk_interval, bounded.idle_action_interval, bounded.inertia), (15.0, 3.0, 1.0));
    }
}

#[cfg(test)]
mod navigation_v4_tests {
    use super::*;

    fn navigation_v4_store(settings: Value) -> RuntimeStore {
        let store = RuntimeStore::temp_test("navigation-v4");
        store
            .write_value(SETTINGS_FILE, &settings)
            .expect("应能写入虚构测试设置");
        store
    }

    #[test]
    fn navigation_v4_old_settings_default_top_without_rewriting_theme() {
        for theme in ["clear", "dawn", "garden", "night"] {
            let store = navigation_v4_store(json!({"panel_theme": theme}));
            let before = fs::read(store.root().join(SETTINGS_FILE)).unwrap();
            let summary = store.settings_summary().unwrap();
            assert_eq!(summary.panel_navigation, "top");
            assert_eq!(summary.panel_theme, theme);
            assert_eq!(fs::read(store.root().join(SETTINGS_FILE)).unwrap(), before);
            assert!(store.settings_value().unwrap().get("panel_navigation").is_none());
        }
    }

    #[test]
    fn panel_border_defaults_and_persists_without_overwriting_other_settings() {
        let store = navigation_v4_store(json!({"panel_theme": "garden", "fixture_marker": "keep"}));
        let before = fs::read(store.root().join(SETTINGS_FILE)).unwrap();
        assert_eq!(store.settings_summary().unwrap().panel_border, "soft");
        assert_eq!(fs::read(store.root().join(SETTINGS_FILE)).unwrap(), before);
        for value in ["clear", "soft", "none"] {
            store.update_settings(SettingsPatch { panel_border: Some(value.into()), ..SettingsPatch::default() }).unwrap();
            let reloaded = RuntimeStore::for_test(store.root().to_path_buf());
            assert_eq!(reloaded.settings_summary().unwrap().panel_border, value);
            assert_eq!(reloaded.settings_summary().unwrap().panel_theme, "garden");
            assert_eq!(reloaded.settings_value().unwrap()["fixture_marker"], json!("keep"));
        }
        let before_invalid = fs::read(store.root().join(SETTINGS_FILE)).unwrap();
        assert!(store.update_settings(SettingsPatch { panel_border: Some("invalid".into()), ..SettingsPatch::default() }).is_err());
        assert_eq!(fs::read(store.root().join(SETTINGS_FILE)).unwrap(), before_invalid);
    }

    #[test]
    fn navigation_v4_valid_positions_persist_across_store_recreation() {
        let store = navigation_v4_store(json!({
            "panel_theme": "garden", "fixture_marker": "navigation-only"
        }));
        for position in ["top", "left", "bottom", "top"] {
            let updated = store
                .update_settings(SettingsPatch {
                    panel_navigation: Some(position.to_string()),
                    ..SettingsPatch::default()
                })
                .unwrap();
            assert_eq!(updated.panel_navigation, position);
            assert_eq!(updated.panel_theme, "garden");

            let reloaded = RuntimeStore::for_test(store.root().to_path_buf());
            let persisted = reloaded.settings_value().unwrap();
            assert_eq!(persisted["panel_navigation"], json!(position));
            assert_eq!(persisted["fixture_marker"], json!("navigation-only"));
            let summary = reloaded.settings_summary().unwrap();
            assert_eq!(summary.panel_navigation, position);
            assert_eq!(summary.panel_theme, "garden");
        }
    }

    #[test]
    fn minimal_mode_defaults_off_and_persists_without_changing_other_settings() {
        let store = navigation_v4_store(json!({"panel_theme":"garden", "talk_enabled":false, "fixture_marker":"keep"}));
        assert!(!store.settings_summary().unwrap().panel_minimal);
        for enabled in [true, false, true] {
            store.update_settings(SettingsPatch { panel_minimal: Some(enabled), ..SettingsPatch::default() }).unwrap();
            let reread = RuntimeStore::for_test(store.root().to_path_buf());
            let summary = reread.settings_summary().unwrap();
            assert_eq!(summary.panel_minimal, enabled);
            assert_eq!(summary.panel_theme, "garden");
            assert!(!summary.talk_enabled);
            assert_eq!(reread.settings_value().unwrap()["fixture_marker"], json!("keep"));
        }
    }

    #[test]
    fn navigation_v4_invalid_position_never_commits_partial_settings() {
        let store = navigation_v4_store(json!({
            "panel_navigation": "left", "panel_theme": "dawn", "opacity": 0.8
        }));
        let before = fs::read(store.root().join(SETTINGS_FILE)).unwrap();
        for invalid in ["right", "TOP", "", " left ", "../bottom"] {
            let result = store.update_settings(SettingsPatch {
                panel_navigation: Some(invalid.to_string()),
                panel_theme: Some("night".to_string()),
                opacity: Some(0.5),
                ..SettingsPatch::default()
            });
            assert!(result.is_err(), "不应接受导航值: {invalid:?}");
            assert_eq!(fs::read(store.root().join(SETTINGS_FILE)).unwrap(), before);

            let reloaded = RuntimeStore::for_test(store.root().to_path_buf());
            let summary = reloaded.settings_summary().unwrap();
            assert_eq!(summary.panel_navigation, "left");
            assert_eq!(summary.panel_theme, "dawn");
            assert_eq!(summary.opacity, 0.8);
        }
    }

    #[test]
    fn empty_runtime_root_initializes_cleanly_while_non_empty_invalid_dir_is_rejected() {
        let base = RuntimeStore::temp_test("init-empty");
        let fresh = base.root().join("fresh-custom-dir");
        RuntimeStore::initialize_empty_root(&fresh, "invalid").unwrap();
        assert!(is_runtime_root(&fresh));
        let initialized = RuntimeStore::for_test(fresh);
        let summary = initialized.settings_summary().unwrap();
        assert_eq!(summary.panel_theme, "clear");
        assert_eq!(summary.roam_units_version, 2);

        let non_empty = base.root().join("non-empty-dir");
        fs::create_dir_all(&non_empty).unwrap();
        fs::write(non_empty.join("foreign.txt"), b"keep").unwrap();
        let err = RuntimeStore::initialize_empty_root(&non_empty, "目录缺少必要文件").unwrap_err();
        assert_eq!(err, "目录缺少必要文件");
        assert!(!non_empty.join(SETTINGS_FILE).exists());
    }
}
