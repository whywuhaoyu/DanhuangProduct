use serde::{Deserialize, Serialize};

fn null_string_default<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Serialize)]
pub struct CommandError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl CommandError {
    pub fn new(code: &str, message: impl Into<String>, retryable: bool) -> Self {
        let message = message.into();
        let safe_message = if contains_sensitive_error_detail(&message) {
            "操作没有完成，请重试。".to_string()
        } else {
            message
        };
        Self {
            code: code.to_string(),
            message: safe_message,
            retryable,
        }
    }
}

impl From<String> for CommandError {
    fn from(message: String) -> Self {
        let lower = message.to_lowercase();
        let (code, retryable) = if lower.contains("网络")
            || lower.contains("连接")
            || lower.contains("请求")
            || lower.contains("超时")
        {
            ("network_error", true)
        } else if lower.contains("锁")
            || lower.contains("任务没有完成")
            || lower.contains("暂时不可用")
        {
            ("busy", true)
        } else if lower.contains("不能为空")
            || lower.contains("不允许")
            || lower.contains("不正确")
            || lower.contains("只能")
            || lower.contains("超过")
            || lower.contains("缺少")
            || lower.contains("已失效")
            || lower.contains("已过期")
        {
            ("validation_error", false)
        } else {
            ("operation_failed", true)
        };
        Self::new(code, message, retryable)
    }
}

impl From<&str> for CommandError {
    fn from(message: &str) -> Self {
        Self::from(message.to_string())
    }
}

fn contains_sensitive_error_detail(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    message.contains(":\\")
        || message.contains(":/")
        || message.starts_with("\\\\")
        || lower.contains("/users/")
        || lower.contains("/home/")
        || lower.contains("/var/")
        || lower.contains("/tmp/")
        || lower.contains("panicked at")
        || lower.contains("stack trace")
        || lower.contains(".rs:")
}

#[derive(Debug, Clone, Deserialize)]
pub struct PetFamilyFile {
    #[serde(default)]
    pub current_pet_id: String,
    #[serde(default)]
    pub pets: Vec<PetEntryFile>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PetEntryFile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub species: String,
    #[serde(default)]
    pub category_group: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub category_subtype: String,
    #[serde(default)]
    pub category_detail: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub spritesheet: String,
    #[serde(default, deserialize_with = "null_string_default")]
    pub identity_image: String,
    #[serde(default)]
    pub action_pack_level: String,
    #[serde(default)]
    pub reference_images: Vec<String>,
    #[serde(default)]
    pub supported_actions: Vec<String>,
    #[serde(default)]
    pub draft_action_exclusions: Vec<String>,
    #[serde(default)]
    pub extension_assets: Vec<ExtensionAssetFile>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExtensionAssetFile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub strip: String,
    #[serde(default)]
    pub frames: usize,
    #[serde(default)]
    pub durations: Vec<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeSummary {
    pub runtime_available: bool,
    pub runtime_source: String,
    pub current_pet_id: String,
    pub pet_count: usize,
    pub ready_pet_count: usize,
    pub total_supported_actions: usize,
    pub total_extension_assets: usize,
    pub current_pet: Option<PetSummary>,
    pub pets: Vec<PetSummary>,
    pub settings: SettingsSummary,
    pub companion: CompanionSummary,
    pub ai: AiStatusSummary,
    pub reminders: ReminderStats,
    pub checks: RuntimeChecks,
}

#[derive(Debug, Clone, Serialize)]
pub struct PetSummary {
    pub id: String,
    pub display_name: String,
    pub species: String,
    pub category_group: String,
    pub category: String,
    pub category_subtype: String,
    pub category_detail: String,
    pub description: String,
    pub status: String,
    pub action_pack_level: String,
    pub supported_action_count: usize,
    pub extension_action_count: usize,
    pub reference_image_count: usize,
    pub identity_asset: Option<String>,
    pub spritesheet_asset: Option<String>,
    pub identity_available: bool,
    pub spritesheet_available: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SettingsOrder {
    pub groups: Vec<String>,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SettingsSummary {
    pub scale: f64,
    pub opacity: f64,
    pub animation_speed: f64,
    pub always_on_top: bool,
    pub keep_on_screen: bool,
    pub lock_size_across_monitors: bool,
    pub bubble_style: String,
    pub bubble_fill: String,
    pub bubble_outline: String,
    pub bubble_text: String,
    pub bubble_duration: f64,
    pub talk_enabled: bool,
    pub talk_interval: f64,
    pub talk_after_interaction_delay: f64,
    pub roam_enabled: bool,
    pub roam_interval: f64,
    pub roam_speed: f64,
    pub roam_distance: f64,
    pub roam_units_version: u32,
    pub roam_distance_unit: String,
    pub roam_units_notice: String,
    pub roam_allow_center: bool,
    pub roam_current_monitor_only: bool,
    pub multi_monitor_roam: bool,
    pub primary_monitor_edge_only: bool,
    pub secondary_monitor_full_roam: bool,
    pub drag_sensitivity: f64,
    pub inertia: f64,
    pub idle_action_interval: f64,
    pub panel_theme: String,
    pub panel_navigation: String,
    pub panel_minimal: bool,
    pub panel_font: String,
    pub panel_font_scale: f64,
    pub panel_corner: f64,
    pub panel_border: String,
    pub panel_background: String,
    pub panel_background_opacity: f64,
    pub settings_order: SettingsOrder,
    pub panel_advanced: bool,
    pub panel_pinned: bool,
    pub default_image_dir: String,
    pub default_upload_dir: String,
    pub default_export_dir: String,
    pub quick_menu_actions: Vec<String>,
    pub position_x: Option<i32>,
    pub position_y: Option<i32>,
    pub ai_enabled: bool,
    pub ai_fallback_enabled: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SettingsPatch {
    pub scale: Option<f64>,
    pub opacity: Option<f64>,
    pub animation_speed: Option<f64>,
    pub always_on_top: Option<bool>,
    pub keep_on_screen: Option<bool>,
    pub lock_size_across_monitors: Option<bool>,
    pub bubble_style: Option<String>,
    pub bubble_fill: Option<String>,
    pub bubble_outline: Option<String>,
    pub bubble_text: Option<String>,
    pub bubble_duration: Option<f64>,
    pub talk_enabled: Option<bool>,
    pub talk_interval: Option<f64>,
    pub talk_after_interaction_delay: Option<f64>,
    pub roam_enabled: Option<bool>,
    pub roam_interval: Option<f64>,
    pub roam_speed: Option<f64>,
    pub roam_distance: Option<f64>,
    pub roam_units_version: Option<u32>,
    pub roam_distance_unit: Option<String>,
    pub roam_allow_center: Option<bool>,
    pub roam_current_monitor_only: Option<bool>,
    pub multi_monitor_roam: Option<bool>,
    pub primary_monitor_edge_only: Option<bool>,
    pub secondary_monitor_full_roam: Option<bool>,
    pub drag_sensitivity: Option<f64>,
    pub inertia: Option<f64>,
    pub idle_action_interval: Option<f64>,
    pub panel_theme: Option<String>,
    pub panel_navigation: Option<String>,
    pub panel_minimal: Option<bool>,
    pub panel_font: Option<String>,
    pub panel_font_scale: Option<f64>,
    pub panel_corner: Option<f64>,
    pub panel_border: Option<String>,
    pub panel_background: Option<String>,
    pub panel_background_opacity: Option<f64>,
    pub settings_order: Option<SettingsOrder>,
    pub panel_advanced: Option<bool>,
    pub panel_pinned: Option<bool>,
    pub default_image_dir: Option<String>,
    pub default_upload_dir: Option<String>,
    pub default_export_dir: Option<String>,
    pub quick_menu_actions: Option<Vec<String>>,
    pub ai_enabled: Option<bool>,
    pub ai_fallback_enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeChecks {
    pub settings_loaded: bool,
    pub family_loaded: bool,
    pub sensitive_fields_returned: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeAsset {
    pub path: String,
    pub mime_type: String,
    pub data_url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActionSpec {
    pub id: String,
    pub label: String,
    pub source: String,
    pub asset_path: String,
    pub row: Option<usize>,
    pub frame_count: usize,
    pub durations: Vec<u64>,
    pub in_quick_menu: bool,
    pub base_action: bool,
    pub playable: bool,
    pub can_revert_override: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PetManifest {
    pub pet: PetSummary,
    pub cell_width: usize,
    pub cell_height: usize,
    pub atlas_columns: usize,
    pub atlas_rows: usize,
    pub actions: Vec<ActionSpec>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompanionSummary {
    pub level: u64,
    pub title: String,
    pub xp: u64,
    pub current_level_xp: u64,
    pub next_level_xp: u64,
    pub total_seconds: u64,
    pub hours: f64,
    pub streak_days: u64,
    pub interactions: u64,
    pub talks: u64,
    pub roams: u64,
    pub manual_actions: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiStatusSummary {
    pub enabled: bool,
    pub fallback_enabled: bool,
    pub active_provider_id: String,
    pub active_provider_name: String,
    pub model: String,
    pub key_configured: bool,
    pub status_text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReminderStats {
    pub open_count: usize,
    pub today_count: usize,
    pub overdue_count: usize,
    pub important_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    pub time: String,
    pub source: String,
    pub status: String,
    pub sources: Vec<ResearchSource>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResearchSource {
    pub label: String,
    pub url: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResearchResult {
    pub query: String,
    pub sources: Vec<ResearchSource>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatRoleSkill {
    pub id: String,
    pub label: String,
    pub short: String,
    pub best_for: String,
    pub boundary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatAppearance {
    pub background_asset: Option<String>,
    pub background_opacity: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChatAppearancePatch {
    pub background_opacity: Option<f64>,
    pub clear_background: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatSnapshot {
    pub pet_id: String,
    pub pet_name: String,
    pub messages: Vec<ChatMessage>,
    pub cloud_status: String,
    pub cloud_available: bool,
    pub local_fallback_available: bool,
    pub todo_count: usize,
    pub role_skill_id: String,
    pub role_skill: String,
    pub role_skills: Vec<ChatRoleSkill>,
    pub chat_appearance: ChatAppearance,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatSendResult {
    pub user_message: ChatMessage,
    pub pet_message: ChatMessage,
    pub fallback_reason: String,
    pub reminder_created: Option<TodoSummary>,
    pub revision: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatSendRequest {
    pub text: String,
    pub client_request_id: String,
    pub expected_pet_id: String,
    #[serde(default)]
    pub retry_of: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TodoSummary {
    pub id: String,
    pub title: String,
    pub note: String,
    pub category: String,
    pub priority: String,
    pub due_at: String,
    pub repeat: String,
    pub status: String,
    pub pinned: bool,
    pub important_interval_minutes: u64,
    #[serde(default)]
    pub remind_once: bool,
    pub snooze_until: String,
    pub created_at: String,
    pub updated_at: String,
    pub completed_at: String,
    pub deleted_at: String,
    pub last_reminded_at: String,
    pub remind_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodoInput {
    pub title: String,
    pub note: Option<String>,
    pub category: Option<String>,
    pub priority: Option<String>,
    pub due_at: Option<String>,
    pub repeat: Option<String>,
    pub important_interval_minutes: Option<u64>,
    #[serde(default)]
    pub remind_once: Option<bool>,
    #[serde(default)]
    pub source_request_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TodoUpdateInput {
    pub id: String,
    pub title: Option<String>,
    pub note: Option<String>,
    pub category: Option<String>,
    pub priority: Option<String>,
    pub due_at: Option<String>,
    pub repeat: Option<String>,
    pub important_interval_minutes: Option<u64>,
    #[serde(default)]
    pub remind_once: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReminderHistoryEvent {
    pub time: String,
    pub event_type: String,
    pub todo_id: String,
    pub title: String,
    pub category: String,
    pub priority: String,
    pub due_at: String,
    pub repeat: String,
    pub snooze_minutes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderSummary {
    pub id: String,
    pub display_name: String,
    pub api_format: String,
    pub base_url: String,
    pub model: String,
    pub default_model: String,
    pub models: Vec<String>,
    pub enabled: bool,
    pub active: bool,
    pub key_configured: bool,
    pub recommendation: String,
    pub diagnostic_hint: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProviderUpdateInput {
    pub provider_id: String,
    pub api_format: Option<String>,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub enabled: Option<bool>,
    pub api_key: Option<String>,
    pub clear_saved_key: Option<bool>,
    pub make_active: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProviderDraftTestInput {
    pub provider_id: String,
    pub api_format: Option<String>,
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
    pub clear_saved_key: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderTestResult {
    pub success: bool,
    pub message: String,
    pub provider_id: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchivePetSummary {
    pub pet: PetSummary,
    pub companion: CompanionSummary,
    pub chat_message_count: usize,
    pub story_count: usize,
    pub recent_messages: Vec<ChatMessage>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchiveMonthSummary {
    pub month: String,
    pub message_count: usize,
    pub active_dates: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMemoryDetail {
    pub reply_count: u64,
    pub last_mood: String,
    pub learned_phrases: Vec<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchiveDetail {
    pub summary: ArchivePetSummary,
    pub messages: Vec<ChatMessage>,
    pub months: Vec<ArchiveMonthSummary>,
    pub memory: ChatMemoryDetail,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatHistoryQuery {
    pub pet_id: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    #[serde(default)]
    pub keyword: Option<String>,
    pub page: usize,
    pub page_size: usize,
    pub snapshot_pairs: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatHistoryPage {
    pub pet_id: String,
    pub messages: Vec<ChatMessage>,
    pub page: usize,
    pub page_size: usize,
    pub total_pages: usize,
    pub total_messages: usize,
    pub snapshot_pairs: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct StorySummary {
    pub id: String,
    pub story_type: String,
    pub title: String,
    pub content: String,
    pub summary: String,
    pub role_prompt: String,
    pub image_count: usize,
    pub thumbnail_asset: Option<String>,
    pub image_assets: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
    pub pinned: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StoryInput {
    pub pet_id: String,
    pub story_id: Option<String>,
    pub story_type: Option<String>,
    pub title: String,
    pub content: String,
    pub summary: Option<String>,
    pub role_prompt: Option<String>,
    pub pinned: Option<bool>,
    pub image_assets: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetImportRequest {
    pub pet_id: String,
    pub kind: String,
    pub action_id: Option<String>,
    pub action_label: Option<String>,
    pub story_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportedAsset {
    pub resource_id: String,
    pub asset_path: String,
    pub file_name: String,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
    pub qa_status: String,
    pub warnings: Vec<String>,
    pub action_id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreatePetDraftInput {
    pub display_name: String,
    pub species: String,
    pub description: String,
    #[serde(default)]
    pub category_group: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub category_subtype: String,
    #[serde(default)]
    pub category_detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PetSetupStatus {
    pub pet: PetSummary,
    pub has_identity: bool,
    pub reference_count: usize,
    pub reference_images: Vec<String>,
    pub revertible_basic_actions: Vec<String>,
    pub basic_action_count: usize,
    pub completed_basic_actions: Vec<String>,
    pub required_basic_action_count: usize,
    pub ready_for_activation: bool,
    pub qa_status: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BackupRequest {
    pub include_chats: Option<bool>,
    pub include_reminders: Option<bool>,
    pub include_companion: Option<bool>,
    pub include_stories: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupSummary {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub created_at: String,
    pub byte_count: u64,
    pub includes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupInspection {
    pub token: String,
    pub label: String,
    pub created_at: String,
    pub file_count: usize,
    pub byte_count: u64,
    pub includes: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreSummary {
    pub restored_files: usize,
    pub restored_sections: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PetProfileInput {
    pub pet_id: String,
    pub display_name: String,
    pub species: String,
    pub description: String,
    #[serde(default)]
    pub category_group: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub category_subtype: String,
    #[serde(default)]
    pub category_detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuickMenuItem {
    pub id: String,
    pub label: String,
    pub command: String,
    pub action_id: String,
    pub page: String,
    pub enabled: bool,
    pub variant: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuickMenuSection {
    pub id: String,
    pub label: String,
    pub items: Vec<QuickMenuItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuickMenuModel {
    pub pet: PetSummary,
    pub companion: CompanionSummary,
    pub sections: Vec<QuickMenuSection>,
    pub hidden_extension_count: usize,
    pub hidden_extension_items: Vec<QuickMenuItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DueReminderBatch {
    pub items: Vec<DueReminderNotice>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DueReminderNotice {
    pub notice_id: String,
    pub todo: TodoSummary,
    pub acknowledged: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReminderFocusTarget {
    pub notice_id: String,
    pub todo_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowState {
    pub pet_visible: bool,
    pub panel_visible: bool,
    pub chat_visible: bool,
    pub reminder_visible: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PetWindowRegion {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}
