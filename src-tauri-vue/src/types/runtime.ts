export type PanelTheme = "dawn" | "clear" | "garden" | "night";
export type PanelNavigation = "top" | "left" | "bottom";
export type SettingsOrder = { groups: string[]; items: string[] };

export interface PetSummary {
  id: string;
  display_name: string;
  species: string;
  category_group: string;
  category: string;
  category_subtype: string;
  category_detail: string;
  description: string;
  status: string;
  action_pack_level: string;
  supported_action_count: number;
  extension_action_count: number;
  reference_image_count: number;
  identity_asset: string | null;
  spritesheet_asset: string | null;
  identity_available: boolean;
  spritesheet_available: boolean;
}

export interface SettingsSummary {
  scale: number;
  opacity: number;
  animation_speed: number;
  always_on_top: boolean;
  keep_on_screen: boolean;
  lock_size_across_monitors: boolean;
  bubble_style: string;
  bubble_fill: string;
  bubble_outline: string;
  bubble_text: string;
  bubble_duration: number;
  talk_enabled: boolean;
  talk_interval: number;
  talk_after_interaction_delay: number;
  roam_enabled: boolean;
  roam_interval: number;
  roam_speed: number;
  roam_distance: number;
  roam_units_version: number;
  roam_distance_unit: "screen_fraction" | "px" | "unknown";
  roam_units_notice: string;
  roam_allow_center: boolean;
  roam_current_monitor_only: boolean;
  multi_monitor_roam: boolean;
  primary_monitor_edge_only: boolean;
  secondary_monitor_full_roam: boolean;
  drag_sensitivity: number;
  inertia: number;
  idle_action_interval: number;
  panel_theme: PanelTheme;
  panel_navigation: PanelNavigation;
  panel_minimal: boolean;
  panel_font: "default" | "system" | "serif";
  panel_font_scale: number;
  panel_corner: number;
  panel_border: "clear" | "soft" | "none";
  panel_background: string;
  panel_background_opacity: number;
  settings_order: SettingsOrder;
  panel_advanced: boolean;
  panel_pinned: boolean;
  default_image_dir: string;
  default_upload_dir: string;
  default_export_dir: string;
  quick_menu_actions: string[];
  position_x: number | null;
  position_y: number | null;
  ai_enabled: boolean;
  ai_fallback_enabled: boolean;
}

export type SettingsPatch = Partial<Omit<SettingsSummary, "position_x" | "position_y" | "roam_units_notice">>;

export interface RuntimeChecks {
  settings_loaded: boolean;
  family_loaded: boolean;
  sensitive_fields_returned: boolean;
  notes: string[];
}

export interface CompanionSummary {
  level: number;
  title: string;
  xp: number;
  current_level_xp: number;
  next_level_xp: number;
  total_seconds: number;
  hours: number;
  streak_days: number;
  interactions: number;
  talks: number;
  roams: number;
  manual_actions: number;
}

export interface AiStatusSummary {
  enabled: boolean;
  fallback_enabled: boolean;
  active_provider_id: string;
  active_provider_name: string;
  model: string;
  key_configured: boolean;
  status_text: string;
}

export interface ReminderStats {
  open_count: number;
  today_count: number;
  overdue_count: number;
  important_count: number;
}

export interface RuntimeSummary {
  runtime_available: boolean;
  runtime_source: string;
  current_pet_id: string;
  pet_count: number;
  ready_pet_count: number;
  total_supported_actions: number;
  total_extension_assets: number;
  current_pet: PetSummary | null;
  pets: PetSummary[];
  settings: SettingsSummary;
  companion: CompanionSummary;
  ai: AiStatusSummary;
  reminders: ReminderStats;
  checks: RuntimeChecks;
}

export interface RuntimeAsset {
  path: string;
  mime_type: string;
  data_url: string;
}

export interface ActionSpec {
  id: string;
  label: string;
  source: "atlas" | "extension" | "movement" | "unknown";
  asset_path: string;
  row: number | null;
  frame_count: number;
  durations: number[];
  in_quick_menu: boolean;
  base_action: boolean;
  playable: boolean;
  can_revert_override: boolean;
}

export interface PetManifest {
  pet: PetSummary;
  cell_width: number;
  cell_height: number;
  atlas_columns: number;
  atlas_rows: number;
  actions: ActionSpec[];
}

export interface ChatMessage {
  id: string;
  role: "owner" | "pet" | string;
  content: string;
  time: string;
  source: string;
  status: string;
  sources: ResearchSource[];
}

export interface ResearchSource {
  label: string;
  url: string;
  snippet: string;
}

export interface ResearchResult {
  query: string;
  sources: ResearchSource[];
  status: string;
}

export interface ChatRoleSkill {
  id: string;
  label: string;
  short: string;
  best_for: string;
  boundary: string;
}

export interface ChatAppearance {
  background_asset: string | null;
  background_opacity: number;
}

export interface ChatAppearancePatch {
  background_opacity?: number;
  clear_background?: boolean;
}

export interface ChatSnapshot {
  pet_id: string;
  pet_name: string;
  messages: ChatMessage[];
  cloud_status: string;
  cloud_available: boolean;
  local_fallback_available: boolean;
  todo_count: number;
  role_skill_id: string;
  role_skill: string;
  role_skills: ChatRoleSkill[];
  chat_appearance: ChatAppearance;
}

export interface TodoSummary {
  id: string;
  title: string;
  note: string;
  category: string;
  priority: string;
  due_at: string;
  repeat: string;
  status: string;
  pinned: boolean;
  important_interval_minutes: number;
  remind_once?: boolean;
  snooze_until: string;
  created_at: string;
  updated_at: string;
  completed_at: string;
  deleted_at: string;
  last_reminded_at: string;
  remind_count: number;
}

export interface TodoInput {
  title: string;
  note?: string;
  category?: string;
  priority?: string;
  due_at?: string;
  repeat?: string;
  important_interval_minutes?: number;
  remind_once?: boolean;
  source_request_id?: string;
}

export interface TodoUpdateInput extends Partial<TodoInput> {
  id: string;
}

export interface ChatSendResult {
  user_message: ChatMessage;
  pet_message: ChatMessage;
  fallback_reason: string;
  reminder_created: TodoSummary | null;
  revision: number;
}

export interface ChatSendRequest {
  text: string;
  client_request_id: string;
  expected_pet_id: string;
  retry_of?: string;
}

export interface ReminderHistoryEvent {
  time: string;
  event_type: string;
  todo_id: string;
  title: string;
  category: string;
  priority: string;
  due_at: string;
  repeat: string;
  snooze_minutes: number | null;
}

export interface ProviderSummary {
  id: string;
  display_name: string;
  api_format: string;
  base_url: string;
  model: string;
  default_model: string;
  models: string[];
  enabled: boolean;
  active: boolean;
  key_configured: boolean;
  recommendation: string;
  diagnostic_hint: string;
}

export interface ProviderUpdateInput {
  provider_id: string;
  api_format?: "chat_completions" | "responses";
  base_url?: string;
  model?: string;
  enabled?: boolean;
  api_key?: string;
  clear_saved_key?: boolean;
  make_active?: boolean;
}

export interface ProviderDraftTestInput {
  provider_id: string;
  api_format?: "chat_completions" | "responses";
  base_url: string;
  model: string;
  api_key?: string;
  clear_saved_key?: boolean;
}

export interface ProviderTestResult {
  success: boolean;
  message: string;
  provider_id: string;
  model: string;
}

export interface StorySummary {
  id: string;
  story_type: string;
  title: string;
  content: string;
  summary: string;
  role_prompt: string;
  image_count: number;
  thumbnail_asset: string | null;
  image_assets: string[];
  created_at: string;
  updated_at: string;
  pinned: boolean;
}

export interface StoryInput {
  pet_id: string;
  story_id?: string;
  story_type?: string;
  title: string;
  content: string;
  summary?: string;
  role_prompt?: string;
  pinned?: boolean;
  image_assets?: string[];
}

export interface AssetImportRequest {
  pet_id: string;
  kind: "identity" | "reference" | "action" | "story" | "story_draft" | "story_background" | "chat_background";
  action_id?: string;
  action_label?: string;
  story_id?: string;
}

export interface ImportedAsset {
  resource_id: string;
  asset_path: string;
  file_name: string;
  mime_type: string;
  width: number;
  height: number;
  qa_status: string;
  warnings: string[];
  action_id: string;
}

export interface CreatePetDraftInput {
  display_name: string;
  species: string;
  description: string;
  category_group: string;
  category: string;
  category_subtype: string;
  category_detail: string;
}

export interface PetSetupStatus {
  pet: PetSummary;
  has_identity: boolean;
  reference_count: number;
  reference_images: string[];
  revertible_basic_actions: string[];
  basic_action_count: number;
  completed_basic_actions: string[];
  required_basic_action_count: number;
  ready_for_activation: boolean;
  qa_status: string;
}

export interface BackupRequest {
  include_chats?: boolean;
  include_reminders?: boolean;
  include_companion?: boolean;
  include_stories?: boolean;
}

export interface BackupSummary {
  id: string;
  label: string;
  kind: string;
  created_at: string;
  byte_count: number;
  includes: string[];
}

export interface BackupInspection {
  token: string;
  label: string;
  created_at: string;
  file_count: number;
  byte_count: number;
  includes: string[];
  warnings: string[];
}

export interface RestoreSummary {
  restored_files: number;
  restored_sections: string[];
}

export interface ArchivePetSummary {
  pet: PetSummary;
  companion: CompanionSummary;
  chat_message_count: number;
  story_count: number;
  recent_messages: ChatMessage[];
}

export interface ArchiveMonthSummary {
  month: string;
  message_count: number;
  active_dates: string[];
}

export interface ChatMemoryDetail {
  reply_count: number;
  last_mood: string;
  learned_phrases: string[];
  updated_at: string;
}

export interface ArchiveDetail {
  summary: ArchivePetSummary;
  messages: ChatMessage[];
  months: ArchiveMonthSummary[];
  memory: ChatMemoryDetail;
}

export interface ChatHistoryQuery {
  pet_id: string;
  start_date?: string;
  end_date?: string;
  keyword?: string;
  page: number;
  page_size: number;
  snapshot_pairs?: number;
}

export interface ChatHistoryPage {
  pet_id: string;
  messages: ChatMessage[];
  page: number;
  page_size: number;
  total_pages: number;
  total_messages: number;
  snapshot_pairs: number;
}

export interface PetProfileInput {
  pet_id: string;
  display_name: string;
  species: string;
  description: string;
  category_group: string;
  category: string;
  category_subtype: string;
  category_detail: string;
}

export interface QuickMenuItem {
  id: string;
  label: string;
  command: string;
  action_id: string;
  page: string;
  enabled: boolean;
  variant: string;
}

export interface QuickMenuSection {
  id: string;
  label: string;
  items: QuickMenuItem[];
}

export interface QuickMenuModel {
  pet: PetSummary;
  companion: CompanionSummary;
  sections: QuickMenuSection[];
  hidden_extension_count: number;
  hidden_extension_items: QuickMenuItem[];
}

export interface DueReminderBatch {
  items: DueReminderNotice[];
}

export interface DueReminderNotice {
  notice_id: string;
  todo: TodoSummary;
  acknowledged: boolean;
}

export interface ReminderFocusTarget {
  notice_id: string;
  todo_id: string;
}

export type ReminderResolution = "complete" | "snooze_10" | "snooze_15" | "snooze_30" | "snooze_60" | "snooze_1440";

export interface WindowState {
  pet_visible: boolean;
  panel_visible: boolean;
  chat_visible: boolean;
  reminder_visible: boolean;
}
export interface CommandError {
  code: string;
  message: string;
  retryable: boolean;
}
