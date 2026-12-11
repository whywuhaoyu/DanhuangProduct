//! 定向数据迁移：导出不含凭据，清理/恢复先快照、两次确认，并固定宠物与运行目录。
use crate::{
    commands::{emit_runtime_changed, AppState},
    content,
    lifecycle::CompanionClock,
    memory,
    models::CommandError,
    runtime::{now_text, validate_pet_id, RuntimeStore},
};
use chrono::Local;
use rfd::FileDialog;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

type Result<T> = std::result::Result<T, CommandError>;
const SETTINGS: &str = "desktop-pet-settings.json";
const SNAPSHOTS: &str = "data-snapshots";
const MAX_JSON: u64 = 15 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
pub struct SnapshotInfo {
    id: String,
    created_at: String,
    scope: String,
}
#[derive(Serialize)]
pub struct DataWorkspace {
    pet_id: String,
    pet_name: String,
    has_atlas: bool,
    latest_snapshot: Option<SnapshotInfo>,
}
#[derive(Serialize)]
pub struct DataChangePreview {
    token: String,
    pet_id: String,
    pet_name: String,
    kind: String,
    scope: String,
    fields: Vec<String>,
    warnings: Vec<String>,
}
#[derive(Serialize)]
pub struct DataResult {
    saved: bool,
    format: String,
}
#[derive(Serialize)]
pub struct DataChangeResult {
    message: String,
    snapshot_id: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Snapshot {
    version: u32,
    pet_id: String,
    info: SnapshotInfo,
    payload: Value,
}
struct Ticket {
    root: PathBuf,
    pet_id: String,
    kind: String,
    payload: Value,
    fingerprint: String,
    snapshot_fingerprint: String,
    data_revision: u64,
    approvals: u8,
    expires: Instant,
}
static TICKETS: OnceLock<Mutex<HashMap<String, Ticket>>> = OnceLock::new();
fn tickets() -> &'static Mutex<HashMap<String, Ticket>> {
    TICKETS.get_or_init(|| Mutex::new(HashMap::new()))
}
fn digest(value: &Value) -> String {
    format!("{:x}", Sha256::digest(value.to_string().as_bytes()))
}
fn root(store: &RuntimeStore) -> std::result::Result<PathBuf, String> {
    store
        .root()
        .canonicalize()
        .map_err(|_| "运行目录不可用".into())
}
fn pet_file(pet: &str, file: &str) -> String {
    format!("pet-state/{pet}/{file}")
}
fn read_optional(
    store: &RuntimeStore,
    pet: &str,
    file: &str,
    fallback: Value,
) -> std::result::Result<Value, String> {
    let relative = pet_file(pet, file);
    if store.root().join(&relative).is_file() {
        return store.read_value(&relative);
    }
    if pet == "danhuang" {
        let legacy = match file {
            "chat-memory.json" => "danhuang-chat-memory.json",
            "memory-summary.json" => "danhuang-memory-summary.json",
            "companion-state.json" => "companion-state.json",
            _ => "",
        };
        if !legacy.is_empty() && store.root().join(legacy).is_file() {
            return store.read_value(legacy);
        }
    }
    Ok(fallback)
}
fn empty_chat() -> Value {
    json!({"version":1,"messages":[],"mood_counts":{},"learned_phrases":[],"reply_count":0,"last_mood":"","updated_at":now_text()})
}
fn empty_summary() -> Value {
    json!({"version":1,"message_count":0,"mood_counts":{},"owner_profile":"","emotional_patterns":[],"preferences":[],"important_memories":[],"common_questions":[],"notes":[],"last_mood":"","updated_at":now_text()})
}
fn empty_companion() -> Value {
    let today = Local::now().date_naive().to_string();
    json!({"xp":0,"level":1,"created_date":today,"last_active_date":today,"streak_days":0,"total_seconds":0,"interactions":0,"talks":0,"roams":0,"manual_actions":0,"daily_bonus_dates":[],"last_saved_at":now_text()})
}
fn setting_label(key: &str) -> Option<&'static str> {
    Some(match key {
        "always_on_top" => "桌宠置顶",
        "keep_on_screen" => "保持在屏幕内",
        "lock_size_across_monitors" => "跨屏尺寸锁定",
        "talk_enabled" => "主动说话",
        "roam_enabled" => "自动巡游",
        "roam_allow_center" => "允许进入屏幕中央",
        "roam_current_monitor_only" => "只在当前屏幕巡游",
        "multi_monitor_roam" => "跨屏巡游",
        "primary_monitor_edge_only" => "主屏仅沿边巡游",
        "secondary_monitor_full_roam" => "副屏自由巡游",
        "panel_advanced" => "高级设置",
        "panel_pinned" => "主面板置顶",
        "scale" => "宠物大小",
        "opacity" => "宠物不透明度",
        "animation_speed" => "动画速度",
        "bubble_duration" => "气泡停留秒数",
        "talk_interval" => "主动说话间隔秒数",
        "talk_after_interaction_delay" => "互动后说话延迟",
        "roam_interval" => "巡游间隔",
        "drag_sensitivity" => "拖动灵敏度",
        "inertia" => "拖动惯性",
        "idle_action_interval" => "待机动作间隔",
        "panel_theme" => "界面主题",
        "panel_navigation" => "导航位置",
        "bubble_style" => "气泡样式",
        "bubble_fill" => "气泡填充色",
        "bubble_outline" => "气泡边框色",
        "bubble_text" => "气泡文字色",
        "roam_units_version" => "巡游单位版本",
        "roam_distance_unit" => "巡游距离单位",
        "roam_speed" => "巡游速度",
        "roam_distance" => "巡游距离",
        _ => return None,
    })
}
fn setting_display(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "未设置".into(),
        Some(Value::Bool(value)) => if *value { "开启" } else { "关闭" }.into(),
        Some(Value::String(value)) => match value.as_str() {
            "clear" => "晴空",
            "night" => "夜色",
            "dawn" => "晨曦",
            "garden" => "花园",
            "top" => "顶部",
            "left" => "左侧",
            "bottom" => "底部",
            "px" => "像素",
            "screen_fraction" => "屏幕比例",
            "soft" => "柔和",
            "rounded" => "圆角",
            "cloud" => "云朵",
            "thought" => "思考",
            "note" => "便签",
            "caption" => "字幕",
            "comic" => "漫画",
            "minimal" => "简洁",
            "pixel" => "像素",
            _ => value,
        }
        .to_string(),
        Some(value) => value.to_string(),
    }
}

// 显式白名单，不递归复制未知字段；自由文字、服务地址、目录、凭据和宠物选择不导出。
fn safe_settings(value: &Value) -> std::result::Result<Value, String> {
    let object = value.as_object().ok_or("配置中的设置必须为对象")?;
    let mut output = Map::new();
    for key in [
        "always_on_top",
        "keep_on_screen",
        "lock_size_across_monitors",
        "talk_enabled",
        "roam_enabled",
        "roam_allow_center",
        "roam_current_monitor_only",
        "multi_monitor_roam",
        "primary_monitor_edge_only",
        "secondary_monitor_full_roam",
        "panel_advanced",
        "panel_pinned",
    ] {
        if let Some(value) = object.get(key) {
            if !value.is_boolean() {
                return Err(format!("设置 {key} 必须为开关"));
            }
            output.insert(key.into(), value.clone());
        }
    }
    for (key, min, max) in [
        ("scale", 0.2, 1.5),
        ("opacity", 0.2, 1.0),
        ("animation_speed", 0.2, 3.0),
        ("bubble_duration", 1.5, 20.0),
        ("talk_interval", 15.0, 3600.0),
        ("talk_after_interaction_delay", 0.0, 120.0),
        ("roam_interval", 3.0, 600.0),
        ("drag_sensitivity", 0.2, 2.0),
        ("inertia", 0.0, 1.0),
        ("idle_action_interval", 3.0, 1200.0),
    ] {
        if let Some(value) = object.get(key) {
            let n = value
                .as_f64()
                .ok_or_else(|| format!("设置 {key} 必须为数字"))?;
            // 导入和安全导出沿用设置保存范围，保留 Tk 合法的 15 秒、3 秒及惯性 1。
            output.insert(key.into(), json!(n.clamp(min, max)));
        }
    }
    for (key, choices) in [
        ("panel_theme", &["clear", "night", "dawn", "garden"][..]),
        ("panel_navigation", &["top", "left", "bottom"][..]),
        (
            "bubble_style",
            &[
                "soft", "rounded", "cloud", "thought", "note", "caption", "comic", "minimal",
                "pixel",
            ][..],
        ),
    ] {
        if let Some(value) = object.get(key) {
            if !value.as_str().is_some_and(|s| choices.contains(&s)) {
                return Err(format!("设置 {key} 的选项不受支持"));
            }
            output.insert(key.into(), value.clone());
        }
    }
    for key in ["bubble_fill", "bubble_outline", "bubble_text"] {
        if let Some(value) = object.get(key) {
            let color = value.as_str().unwrap_or_default();
            if color.len() != 7
                || !color.starts_with('#')
                || !color[1..].chars().all(|c| c.is_ascii_hexdigit())
            {
                return Err(format!("设置 {key} 颜色格式不正确"));
            }
            output.insert(key.into(), value.clone());
        }
    }
    // 仅迁移已确认单位的巡游数值。旧单位由原巡游页面确认，不在导入时猜测。
    if object.get("roam_units_version").and_then(Value::as_u64) == Some(2) {
        let unit = object
            .get("roam_distance_unit")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let speed = object
            .get("roam_speed")
            .and_then(Value::as_f64)
            .unwrap_or(f64::NAN);
        let distance = object
            .get("roam_distance")
            .and_then(Value::as_f64)
            .unwrap_or(f64::NAN);
        if !["px", "screen_fraction"].contains(&unit)
            || !(45.0..=1400.0).contains(&speed)
            || !(if unit == "screen_fraction" {
                0.20..=0.95
            } else {
                30.0..=1200.0
            })
            .contains(&distance)
        {
            return Err("巡游数值或单位不正确，请先在巡游页确认后导出".into());
        }
        for key in [
            "roam_units_version",
            "roam_distance_unit",
            "roam_speed",
            "roam_distance",
        ] {
            output.insert(key.into(), object[key].clone());
        }
    }
    Ok(Value::Object(output))
}
fn safe_companion(value: &Value) -> std::result::Result<Value, String> {
    let object = value.as_object().ok_or("配置中的陪伴状态必须为对象")?;
    let mut output = empty_companion();
    for key in [
        "xp",
        "level",
        "streak_days",
        "total_seconds",
        "interactions",
        "talks",
        "roams",
        "manual_actions",
    ] {
        if let Some(value) = object.get(key) {
            if value.as_u64().is_none() {
                return Err(format!("陪伴字段 {key} 必须为非负整数"));
            }
            output[key] = value.clone();
        }
    }
    for key in ["created_date", "last_active_date"] {
        if let Some(value) = object.get(key) {
            let date = value.as_str().ok_or("陪伴日期格式不正确")?;
            chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
                .map_err(|_| "陪伴日期格式不正确")?;
            output[key] = value.clone();
        }
    }
    if let Some(value) = object.get("daily_bonus_dates") {
        let dates = value.as_array().ok_or("每日奖励记录格式不正确")?;
        if dates.len() > 366 {
            return Err("每日奖励记录过长".into());
        }
        for date in dates {
            chrono::NaiveDate::parse_from_str(
                date.as_str().ok_or("每日奖励日期格式不正确")?,
                "%Y-%m-%d",
            )
            .map_err(|_| "每日奖励日期格式不正确")?;
        }
        output["daily_bonus_dates"] = value.clone();
    }
    Ok(output)
}
fn read_json_path(path: &Path) -> std::result::Result<Value, String> {
    if fs::metadata(path).map_err(|_| "文件无法读取")?.len() > MAX_JSON {
        return Err("数据文件超过15 MB上限".into());
    }
    let bytes = fs::read(path).map_err(|_| "文件无法读取")?;
    serde_json::from_slice(&bytes).map_err(|_| "JSON文件格式不正确".into())
}
fn latest_snapshot(
    store: &RuntimeStore,
    pet: &str,
) -> std::result::Result<Option<Snapshot>, String> {
    let pointer = format!("{SNAPSHOTS}/latest-{pet}.json");
    if !store.root().join(&pointer).is_file() {
        return Ok(None);
    }
    let value = store.read_value(&pointer)?;
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .ok_or("快照索引格式不正确")?;
    Uuid::parse_str(id).map_err(|_| "快照标识不正确")?;
    let snapshot: Snapshot = serde_json::from_value(read_json_path(
        &store.root().join(format!("{SNAPSHOTS}/{id}.json")),
    )?)
    .map_err(|_| "快照内容格式不正确")?;
    if snapshot.version != 1 || snapshot.pet_id != pet || snapshot.info.id != id {
        return Err("快照与当前宠物不匹配".into());
    }
    validate_payload(&snapshot.payload)?;
    Ok(Some(snapshot))
}
fn validate_payload(payload: &Value) -> std::result::Result<(), String> {
    let object = payload.as_object().ok_or("数据范围格式不正确")?;
    if object.is_empty()
        || object
            .keys()
            .any(|key| !["settings", "companion", "chat", "legacy"].contains(&key.as_str()))
    {
        return Err("数据范围不受支持".into());
    }
    if let Some(settings) = object.get("settings") {
        let settings = settings.as_object().ok_or("设置快照格式不正确")?;
        if settings.keys().any(|key| setting_label(key).is_none()) {
            return Err("快照包含非白名单设置".into());
        }
        let present: Map<String, Value> = settings
            .iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        safe_settings(&Value::Object(present))?;
    }
    if let Some(companion) = object.get("companion") {
        safe_companion(companion)?;
    }
    if let Some(chat) = object.get("chat") {
        if !chat.is_object() || !chat.get("messages").is_some_and(Value::is_array) {
            return Err("聊天数据格式不正确".into());
        }
    }
    if object.get("legacy").is_some_and(|value| !value.is_object()) {
        return Err("旧摘要格式不正确".into());
    }
    Ok(())
}
fn before_payload(
    store: &RuntimeStore,
    pet: &str,
    target: &Value,
) -> std::result::Result<Value, String> {
    let mut payload = Map::new();
    if let Some(settings) = target.get("settings").and_then(Value::as_object) {
        let current = store.settings_value()?;
        payload.insert(
            "settings".into(),
            Value::Object(
                settings
                    .keys()
                    .map(|key| {
                        (
                            key.clone(),
                            current.get(key).cloned().unwrap_or(Value::Null),
                        )
                    })
                    .collect(),
            ),
        );
    }
    if target.get("companion").is_some() {
        payload.insert(
            "companion".into(),
            read_optional(store, pet, "companion-state.json", empty_companion())?,
        );
    }
    if target.get("chat").is_some() {
        payload.insert(
            "chat".into(),
            read_optional(store, pet, "chat-memory.json", empty_chat())?,
        );
    }
    if target.get("legacy").is_some() {
        payload.insert(
            "legacy".into(),
            read_optional(store, pet, "memory-summary.json", empty_summary())?,
        );
    }
    Ok(Value::Object(payload))
}
fn fingerprint(
    store: &RuntimeStore,
    pet: &str,
    target: &Value,
) -> std::result::Result<String, String> {
    let mut before = before_payload(store, pet, target)?;
    if let Some(companion) = before.get_mut("companion").and_then(Value::as_object_mut) {
        companion.remove("total_seconds");
        companion.remove("last_saved_at");
    }
    // 默认空值的时间戳只为首次写入服务，不能让未创建文件的预览自行过期。
    for key in ["chat", "legacy"] {
        if let Some(value) = before.get_mut(key).and_then(Value::as_object_mut) {
            value.remove("updated_at");
        }
    }
    Ok(digest(&before))
}
fn scope(payload: &Value) -> String {
    [
        ("settings", "白名单通用设置"),
        ("companion", "陪伴经验、等级、全部计数、时长及连续天数"),
        ("chat", "完整聊天与习惯词表"),
        ("legacy", "旧版聊天摘要"),
    ]
    .into_iter()
    .filter(|(key, _)| payload.get(*key).is_some())
    .map(|(_, label)| label)
    .collect::<Vec<_>>()
    .join("、")
}
fn save_snapshot(
    store: &RuntimeStore,
    pet: &str,
    payload: Value,
    update_latest: bool,
) -> std::result::Result<SnapshotInfo, String> {
    validate_payload(&payload)?;
    let info = SnapshotInfo {
        id: Uuid::new_v4().to_string(),
        created_at: now_text(),
        scope: scope(&payload),
    };
    let snapshot = Snapshot {
        version: 1,
        pet_id: pet.into(),
        info: info.clone(),
        payload,
    };
    let value = serde_json::to_value(snapshot).map_err(|_| "快照无法整理")?;
    if serde_json::to_vec_pretty(&value)
        .map_err(|_| "快照无法整理")?
        .len() as u64
        + 1
        > MAX_JSON
    {
        return Err("目标数据超过15 MB快照上限，未执行清理；请先导出个人备份".into());
    }
    store.write_value(&format!("{SNAPSHOTS}/{}.json", info.id), &value)?;
    if update_latest {
        store.write_value(
            &format!("{SNAPSHOTS}/latest-{pet}.json"),
            &json!({"id":info.id}),
        )?;
    }
    Ok(info)
}
fn apply_payload(
    store: &RuntimeStore,
    pet: &str,
    payload: &Value,
) -> std::result::Result<(), String> {
    validate_payload(payload)?;
    if payload.get("chat").is_some() || payload.get("legacy").is_some() {
        memory::cancel_pet_extraction(store, pet)?;
    }
    if let Some(settings) = payload.get("settings").and_then(Value::as_object) {
        let mut current = store.settings_value()?;
        let object = current.as_object_mut().ok_or("设置数据格式不正确")?;
        for (key, value) in settings {
            if value.is_null() {
                object.remove(key);
            } else {
                object.insert(key.clone(), value.clone());
            }
        }
        store.write_value(SETTINGS, &current)?;
    }
    for (key, file) in [
        ("companion", "companion-state.json"),
        ("chat", "chat-memory.json"),
        ("legacy", "memory-summary.json"),
    ] {
        if let Some(value) = payload.get(key) {
            store.write_value(&pet_file(pet, file), value)?;
        }
    }
    Ok(())
}
fn register(
    store: &RuntimeStore,
    state: &AppState,
    pet_id: &str,
    kind: &str,
    payload: Value,
    mut warnings: Vec<String>,
) -> std::result::Result<DataChangePreview, String> {
    validate_pet_id(pet_id)?;
    let pet = store.pet_entry(pet_id)?;
    if store.current_pet_id()? != pet_id {
        return Err("当前宠物已切换，请重新读取后操作".into());
    }
    validate_payload(&payload)?;
    let current_settings = store.settings_value()?;
    let fields = payload
        .get("settings")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(key, value)| {
                    format!(
                        "{}：{} → {}",
                        setting_label(key).unwrap_or("设置"),
                        setting_display(current_settings.get(key)),
                        setting_display(Some(value))
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let token = Uuid::new_v4().to_string();
    let snapshot_fingerprint = if kind == "restore_snapshot" {
        digest(&serde_json::to_value(latest_snapshot(store, pet_id)?).map_err(|_| "快照无法读取")?)
    } else {
        String::new()
    };
    let mut queue = tickets().lock().map_err(|_| "数据确认状态不可用")?;
    queue.retain(|_, ticket| ticket.expires > Instant::now());
    if queue.len() >= 16 {
        return Err("请先关闭其他数据操作确认窗口".into());
    }
    warnings.push("仅在本机处理；保留已确认语义记忆、故事、图片、提醒、凭据和其他宠物。".into());
    warnings.push(
        if kind == "restore_snapshot" {
            "将覆盖快照范围内此后产生的新数据；恢复前另存对应范围快照。"
        } else {
            "执行前自动保存对应范围快照；可以用“恢复最近快照”恢复。"
        }
        .into(),
    );
    let preview = DataChangePreview {
        token: token.clone(),
        pet_id: pet_id.into(),
        pet_name: pet.display_name,
        kind: kind.into(),
        scope: scope(&payload),
        fields,
        warnings,
    };
    queue.insert(
        token,
        Ticket {
            root: root(store)?,
            pet_id: pet_id.into(),
            kind: kind.into(),
            fingerprint: fingerprint(store, pet_id, &payload)?,
            snapshot_fingerprint,
            payload,
            data_revision: state.pet_data_revision(pet_id)?,
            approvals: 0,
            expires: Instant::now() + Duration::from_secs(600),
        },
    );
    Ok(preview)
}

#[tauri::command]
pub fn get_data_workspace(app: AppHandle, state: State<'_, AppState>) -> Result<DataWorkspace> {
    let _guard = state.lock_io("数据读取锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let pet_id = store.current_pet_id()?;
    if pet_id.is_empty() {
        return Ok(DataWorkspace {
            pet_id,
            pet_name: String::new(),
            has_atlas: false,
            latest_snapshot: None,
        });
    }
    let pet = store.pet_entry(&pet_id)?;
    Ok(DataWorkspace {
        has_atlas: atlas_path(&store, &pet_id).is_ok(),
        latest_snapshot: latest_snapshot(&store, &pet_id)?.map(|s| s.info),
        pet_id,
        pet_name: pet.display_name,
    })
}
fn atlas_path(store: &RuntimeStore, pet: &str) -> std::result::Result<PathBuf, String> {
    let pet = store.pet_entry(pet)?;
    let path = store
        .existing_asset_relative(&pet.spritesheet)
        .ok_or("当前宠物尚无已登记的原图集")?;
    if ![Some("png"), Some("webp")].contains(
        &Path::new(&path)
            .extension()
            .and_then(|v| v.to_str())
            .map(|v| {
                if v.eq_ignore_ascii_case("png") {
                    "png"
                } else if v.eq_ignore_ascii_case("webp") {
                    "webp"
                } else {
                    ""
                }
            }),
    ) {
        return Err("原图集必须是PNG或WebP图片".into());
    }
    Ok(store.root().join(path))
}
#[tauri::command]
pub async fn export_pet_data(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
    kind: String,
) -> Result<DataResult> {
    let (bytes, extension, directory, store) = {
        let _guard = state.lock_io("数据导出锁不可用")?;
        let store = RuntimeStore::locate(&app)?;
        store.pet_entry(&pet_id)?;
        let (bytes, extension) = match kind.as_str() {
            "configuration" => {
                app.state::<CompanionClock>().flush_locked(&store)?;
                let value = json!({"version":1,"kind":"danhuang-safe-configuration","exported_at":now_text(),"pet_id":pet_id,"settings":safe_settings(&store.settings_value()?)?,"companion":safe_companion(&read_optional(&store,&pet_id,"companion-state.json",empty_companion())?)?});
                (
                    serde_json::to_vec_pretty(&value).map_err(|_| "配置无法整理")?,
                    "json".to_string(),
                )
            }
            "chat" => {
                let value = json!({"version":1,"kind":"danhuang-chat-archive","exported_at":now_text(),"pet_id":pet_id,"chat_memory":read_optional(&store,&pet_id,"chat-memory.json",empty_chat())?,"memory_summary":read_optional(&store,&pet_id,"memory-summary.json",empty_summary())?});
                (
                    serde_json::to_vec_pretty(&value).map_err(|_| "聊天文档无法整理")?,
                    "json".to_string(),
                )
            }
            "atlas" => {
                let path = atlas_path(&store, &pet_id)?;
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("png")
                    .to_ascii_lowercase();
                (fs::read(path).map_err(|_| "原图集无法读取")?, ext)
            }
            _ => return Err("不支持这种导出类型".into()),
        };
        let directory = content::dialog_directory(&store, "default_export_dir")?;
        (bytes, extension, directory, store)
    };
    let lock = state.io_lock_handle();
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let name = format!(
            "{pet_id}-{kind}-{}.{}",
            Local::now().format("%Y%m%d-%H%M%S"),
            extension
        );
        let Some(path) = FileDialog::new()
            .set_directory(directory)
            .set_file_name(&name)
            .add_filter("导出文件", &[&extension])
            .save_file()
        else {
            return Ok::<_, String>(DataResult {
                saved: false,
                format: extension,
            });
        };
        let parent = path
            .parent()
            .ok_or("导出目录不可用")?
            .canonicalize()
            .map_err(|_| "导出目录不可用")?;
        if parent.starts_with(root(&store)?) {
            return Err("请导出到运行目录之外，避免覆盖原始数据或图集".into());
        }
        fs::write(&path, bytes).map_err(|_| "导出文件未能保存")?;
        let _guard = lock.lock().map_err(|_| "目录偏好保存锁不可用")?;
        content::remember_file_directory(&store, "default_export_dir", &path)?;
        Ok(DataResult {
            saved: true,
            format: extension,
        })
    })
    .await
    .map_err(|_| "导出任务未完成")??)
}
#[tauri::command]
pub async fn inspect_configuration_import(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
) -> Result<Option<DataChangePreview>> {
    let directory = {
        let _guard = state.lock_io("配置读取锁不可用")?;
        let store = RuntimeStore::locate(&app)?;
        store.pet_entry(&pet_id)?;
        content::dialog_directory(&store, "default_upload_dir")?
    };
    let path = tauri::async_runtime::spawn_blocking(move || {
        FileDialog::new()
            .set_directory(directory)
            .add_filter("配置JSON", &["json"])
            .pick_file()
    })
    .await
    .map_err(|_| "文件选择未完成")?;
    let Some(path) = path else {
        return Ok(None);
    };
    let value = read_json_path(&path)?;
    let settings = safe_settings(value.get("settings").ok_or("这个文件不是有效的蛋黄配置")?)?;
    if value
        .get("kind")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind != "danhuang-safe-configuration")
    {
        return Err("这个文件不是通用设置配置".into());
    }
    let mut payload = json!({"settings":settings});
    if let Some(companion) = value.get("companion") {
        payload["companion"] = safe_companion(companion)?;
    }
    let _guard = state.lock_io("配置检查锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let preview=register(&store,&state,&pet_id,"configuration",payload,vec!["通用设置影响整个应用；陪伴状态只应用到目标宠物。已排除密钥、目录路径、服务配置及未知字段。".into(),"旧版数值按当前设置的支持范围修正，预览显示实际应用值；旧巡游单位不会自动转换。".into()])?;
    if let Err(error) = content::remember_file_directory(&store, "default_upload_dir", &path) {
        if let Ok(mut queue) = tickets().lock() {
            queue.remove(&preview.token);
        }
        return Err(error.into());
    }
    Ok(Some(preview))
}
#[tauri::command]
pub fn prepare_pet_data_change(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
    kind: String,
) -> Result<DataChangePreview> {
    let _guard = state.lock_io("数据读取锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let payload = match kind.as_str() {
        "reset_companion" => json!({"companion":empty_companion()}),
        "clear_chat" => json!({"chat":empty_chat(),"legacy":empty_summary()}),
        "restore_snapshot" => {
            latest_snapshot(&store, &pet_id)?
                .ok_or("当前宠物没有可恢复的清理快照")?
                .payload
        }
        _ => return Err("不支持这种数据操作".into()),
    };
    Ok(register(&store, &state, &pet_id, &kind, payload, vec![])?)
}
#[tauri::command]
pub fn confirm_pet_data_change(
    app: AppHandle,
    state: State<'_, AppState>,
    token: String,
    step: u8,
) -> Result<()> {
    let _guard = state.lock_io("数据确认锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let mut queue = tickets().lock().map_err(|_| "数据确认状态不可用")?;
    let ticket = queue.get_mut(&token).ok_or("确认已失效，请重新预览")?;
    if ticket.root != root(&store)?
        || ticket.expires <= Instant::now()
        || store.current_pet_id()? != ticket.pet_id
        || step != ticket.approvals + 1
        || step > 2
    {
        return Err("确认已失效，请重新核对宠物与操作范围".into());
    }
    ticket.approvals = step;
    Ok(())
}
#[tauri::command]
pub fn cancel_pet_data_change(app: AppHandle, token: String) -> Result<()> {
    let store = RuntimeStore::locate(&app)?;
    let mut queue = tickets().lock().map_err(|_| "数据确认状态不可用")?;
    if queue
        .get(&token)
        .is_some_and(|ticket| root(&store).is_ok_and(|root| root == ticket.root))
    {
        queue.remove(&token);
    }
    Ok(())
}
#[tauri::command]
pub fn commit_pet_data_change(
    app: AppHandle,
    state: State<'_, AppState>,
    token: String,
) -> Result<DataChangeResult> {
    let ticket = tickets()
        .lock()
        .map_err(|_| "数据确认状态不可用")?
        .remove(&token)
        .ok_or("确认已失效，请重新预览")?;
    let _guard = state.lock_io("数据保存锁不可用")?;
    let store = RuntimeStore::locate(&app)?;
    if ticket.approvals != 2
        || ticket.root != root(&store)?
        || ticket.expires <= Instant::now()
        || store.current_pet_id()? != ticket.pet_id
        || state.pet_data_revision(&ticket.pet_id)? != ticket.data_revision
        || fingerprint(&store, &ticket.pet_id, &ticket.payload)? != ticket.fingerprint
    {
        return Err("宠物或目标数据已变化，未执行操作，请重新预览".into());
    }
    if ticket.kind == "restore_snapshot"
        && digest(
            &serde_json::to_value(latest_snapshot(&store, &ticket.pet_id)?)
                .map_err(|_| "快照无法读取")?,
        ) != ticket.snapshot_fingerprint
    {
        return Err("最近快照已变化，请重新预览".into());
    }
    let clock = app.state::<CompanionClock>();
    if ticket.payload.get("companion").is_some() {
        clock.flush_locked(&store)?;
    }
    let snapshot = save_snapshot(
        &store,
        &ticket.pet_id,
        before_payload(&store, &ticket.pet_id, &ticket.payload)?,
        ticket.kind != "restore_snapshot",
    )?;
    state.invalidate_pet_data(&ticket.pet_id)?;
    let applied = apply_payload(&store, &ticket.pet_id, &ticket.payload);
    if ticket.payload.get("companion").is_some() {
        clock.switched_locked(store.current_pet_id()?)?;
    }
    emit_runtime_changed(&app);
    let _ = app.emit("chat-changed", ());
    let _ = app.emit("pet-memory-changed", json!({"pet_id":ticket.pet_id}));
    applied.map_err(|_| "数据操作未全部完成；原数据快照已保留，请先恢复快照再重试")?;
    if ticket.payload.get("settings").is_some() {
        let settings = store.settings_summary()?;
        let _ = crate::windows::set_pet_always_on_top(&app, settings.always_on_top);
        let _ = crate::appearance::apply_panel_pinned(&app, &settings);
    }
    Ok(DataChangeResult {
        message: if ticket.kind == "restore_snapshot" {
            "已恢复快照中对应范围；其他数据未改动。"
        } else {
            "已完成定向操作，执行前快照已保存。"
        }
        .into(),
        snapshot_id: snapshot.id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn store() -> RuntimeStore {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/data-tools-tests")
            .join(Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let store = RuntimeStore::for_test(root);
        store.write_value("pet-family.json",&json!({"current_pet_id":"pet-a","pets":[{"id":"pet-a","display_name":"测试甲","status":"draft"},{"id":"pet-b","display_name":"测试乙","status":"draft"}]})).unwrap();
        store.write_value(SETTINGS,&json!({"current_pet_id":"pet-a","panel_theme":"clear","opacity":0.8,"ai_provider":"keep-provider","default_image_dir":"private-directory"})).unwrap();
        store
    }
    #[test]
    fn configuration_whitelist_excludes_secrets_paths_other_pets_and_unknowns() {
        let input = json!({"panel_theme":"night","opacity":0.9,"api_key":"dummy-key","default_image_dir":"private-directory","current_pet_id":"pet-b","providers":{"key":"dummy"},"notes":"private","roam_speed":1.2,"roam_distance":180});
        assert_eq!(
            safe_settings(&input).unwrap(),
            json!({"panel_theme":"night","opacity":0.9})
        );
        assert!(safe_settings(&json!({"opacity":"bad"})).is_err());
        assert_eq!(
            safe_settings(&json!({"talk_interval":15,"idle_action_interval":3,"inertia":1})).unwrap(),
            json!({"talk_interval":15.0,"idle_action_interval":3.0,"inertia":1.0})
        );
        assert!(safe_settings(&json!({"bubble_fill":"#GGGGGG"})).is_err());
        assert_eq!(safe_settings(&json!({"roam_units_version":2,"roam_distance_unit":"px","roam_speed":1200,"roam_distance":900})).unwrap()["roam_distance"],900);
        assert!(safe_settings(&json!({"roam_units_version":2,"roam_distance_unit":"px","roam_speed":1500,"roam_distance":900})).is_err());
        assert!(validate_payload(&json!({"settings":{"api_key":"dummy"}})).is_err());
        assert!(validate_payload(&json!({"settings":{"default_export_dir":null}})).is_err());
    }
    #[test]
    fn chat_clear_and_restore_preserve_confirmed_memory_other_pet_and_files() {
        let store = store();
        let original = json!({"version":1,"messages":[{"role":"owner","content":"fixture only"}],"learned_phrases":["fixture"]});
        let summary = json!({"version":1,"notes":["fixture summary"]});
        store
            .write_value(&pet_file("pet-a", "chat-memory.json"), &original)
            .unwrap();
        store
            .write_value(&pet_file("pet-a", "memory-summary.json"), &summary)
            .unwrap();
        let other = json!({"version":1,"messages":[{"role":"owner","content":"other fixture"}]});
        store
            .write_value(&pet_file("pet-b", "chat-memory.json"), &other)
            .unwrap();
        let confirmed = json!([{"id":"m1","category":"preference","text":"fixture memory","enabled":true,"created_at":"2026-10-30","updated_at":"2026-10-30"}]);
        let memory_state = json!({"version":1,"revision":3,"enabled":true,"excluded_turn_ids":["old"],"batch":{"id":"b","attempt_id":"a","session_id":"s","status":"extracting","created_at":"2026-10-30","turn_ids":["t"],"candidates":[]},"memories":confirmed,"processed_turn_count":9,"completed_batch_count":1,"completed_batch_ids":["done"],"last_error":"","updated_at":"2026-10-30"});
        store
            .write_value(&pet_file("pet-a", "memory-learning.json"), &memory_state)
            .unwrap();
        store
            .write_value(
                &pet_file("pet-a", "pet-stories.json"),
                &json!({"entries":[{"id":"story"}]}),
            )
            .unwrap();
        let target = json!({"chat":empty_chat(),"legacy":empty_summary()});
        save_snapshot(
            &store,
            "pet-a",
            before_payload(&store, "pet-a", &target).unwrap(),
            true,
        )
        .unwrap();
        apply_payload(&store, "pet-a", &target).unwrap();
        assert!(store
            .read_value(&pet_file("pet-a", "chat-memory.json"))
            .unwrap()["messages"]
            .as_array()
            .unwrap()
            .is_empty());
        let memory = store
            .read_value(&pet_file("pet-a", "memory-learning.json"))
            .unwrap();
        assert!(memory["batch"].is_null());
        assert_eq!(memory["memories"], confirmed);
        assert_eq!(memory["excluded_turn_ids"], json!(["old"]));
        assert_eq!(memory["processed_turn_count"], 9);
        assert_eq!(memory["revision"], 4);
        apply_payload(
            &store,
            "pet-a",
            &latest_snapshot(&store, "pet-a").unwrap().unwrap().payload,
        )
        .unwrap();
        assert_eq!(
            store
                .read_value(&pet_file("pet-a", "chat-memory.json"))
                .unwrap(),
            original
        );
        assert_eq!(
            store
                .read_value(&pet_file("pet-a", "memory-summary.json"))
                .unwrap(),
            summary
        );
        assert_eq!(
            store
                .read_value(&pet_file("pet-b", "chat-memory.json"))
                .unwrap(),
            other
        );
        assert_eq!(
            store
                .read_value(&pet_file("pet-a", "pet-stories.json"))
                .unwrap()["entries"][0]["id"],
            "story"
        );
        assert_eq!(
            store
                .read_value(&pet_file("pet-a", "memory-learning.json"))
                .unwrap(),
            memory
        );
    }
    #[test]
    fn companion_snapshot_roundtrip_resets_every_counter_and_streak_only() {
        let store = store();
        let mut original = empty_companion();
        for key in [
            "xp",
            "level",
            "total_seconds",
            "interactions",
            "talks",
            "roams",
            "manual_actions",
            "streak_days",
        ] {
            original[key] = json!(25);
        }
        original["future_counter"] = json!(9);
        store
            .write_value(&pet_file("pet-a", "companion-state.json"), &original)
            .unwrap();
        let target = json!({"companion":empty_companion()});
        save_snapshot(
            &store,
            "pet-a",
            before_payload(&store, "pet-a", &target).unwrap(),
            true,
        )
        .unwrap();
        apply_payload(&store, "pet-a", &target).unwrap();
        let cleared = store
            .read_value(&pet_file("pet-a", "companion-state.json"))
            .unwrap();
        for key in [
            "xp",
            "total_seconds",
            "interactions",
            "talks",
            "roams",
            "manual_actions",
            "streak_days",
        ] {
            assert_eq!(cleared[key], 0);
        }
        assert_eq!(cleared["level"], 1);
        assert!(cleared.get("future_counter").is_none());
        apply_payload(
            &store,
            "pet-a",
            &latest_snapshot(&store, "pet-a").unwrap().unwrap().payload,
        )
        .unwrap();
        assert_eq!(
            store
                .read_value(&pet_file("pet-a", "companion-state.json"))
                .unwrap(),
            original
        );
        assert!(latest_snapshot(&store, "pet-b").unwrap().is_none());
    }
    #[test]
    fn configuration_snapshot_restores_only_imported_keys() {
        let store = store();
        let target = json!({"settings":{"panel_theme":"night"}});
        save_snapshot(
            &store,
            "pet-a",
            before_payload(&store, "pet-a", &target).unwrap(),
            true,
        )
        .unwrap();
        apply_payload(&store, "pet-a", &target).unwrap();
        let mut current = store.settings_value().unwrap();
        current["opacity"] = json!(0.5);
        store.write_value(SETTINGS, &current).unwrap();
        apply_payload(
            &store,
            "pet-a",
            &latest_snapshot(&store, "pet-a").unwrap().unwrap().payload,
        )
        .unwrap();
        let current = store.settings_value().unwrap();
        assert_eq!(current["panel_theme"], "clear");
        assert_eq!(current["opacity"], 0.5);
        assert_eq!(current["ai_provider"], "keep-provider");
        assert_eq!(current["default_image_dir"], "private-directory");
    }
    #[test]
    fn fingerprint_allows_passive_seconds_but_rejects_new_interactions_and_chat() {
        let store = store();
        let companion = json!({"companion":empty_companion()});
        let before = fingerprint(&store, "pet-a", &companion).unwrap();
        let mut value = empty_companion();
        value["total_seconds"] = json!(30);
        store
            .write_value(&pet_file("pet-a", "companion-state.json"), &value)
            .unwrap();
        assert_eq!(before, fingerprint(&store, "pet-a", &companion).unwrap());
        value["interactions"] = json!(1);
        store
            .write_value(&pet_file("pet-a", "companion-state.json"), &value)
            .unwrap();
        assert_ne!(before, fingerprint(&store, "pet-a", &companion).unwrap());
        let chat = json!({"chat":empty_chat(),"legacy":empty_summary()});
        let before = fingerprint(&store, "pet-a", &chat).unwrap();
        let mut value = empty_chat();
        value["messages"] = json!([{"content":"fixture"}]);
        store
            .write_value(&pet_file("pet-a", "chat-memory.json"), &value)
            .unwrap();
        assert_ne!(before, fingerprint(&store, "pet-a", &chat).unwrap());
    }
    #[test]
    fn legacy_global_chat_is_shadowed_and_snapshot_keeps_its_effective_content() {
        let store = store();
        store
            .write_value(
                "pet-family.json",
                &json!({"current_pet_id":"danhuang","pets":[{"id":"danhuang"}]}),
            )
            .unwrap();
        let legacy = json!({"version":1,"messages":[{"content":"legacy fixture"}]});
        store
            .write_value("danhuang-chat-memory.json", &legacy)
            .unwrap();
        let target = json!({"chat":empty_chat(),"legacy":empty_summary()});
        let snapshot = before_payload(&store, "danhuang", &target).unwrap();
        assert_eq!(snapshot["chat"], legacy);
        apply_payload(&store, "danhuang", &target).unwrap();
        assert_eq!(
            store.read_value("danhuang-chat-memory.json").unwrap(),
            legacy
        );
        assert_eq!(
            read_optional(&store, "danhuang", "chat-memory.json", empty_chat()).unwrap()
                ["messages"],
            json!([])
        );
        apply_payload(&store, "danhuang", &snapshot).unwrap();
        assert_eq!(
            read_optional(&store, "danhuang", "chat-memory.json", empty_chat()).unwrap(),
            legacy
        );
    }
}
