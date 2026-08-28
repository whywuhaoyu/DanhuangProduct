export type PanelTheme = "dawn" | "clear" | "garden" | "night";

export interface PetSummary {
  id: string;
  display_name: string;
  species: string;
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
  roam_allow_center: boolean;
  roam_current_monitor_only: boolean;
  multi_monitor_roam: boolean;
  primary_monitor_edge_only: boolean;
  secondary_monitor_full_roam: boolean;
  drag_sensitivity: number;
  inertia: number;
  idle_action_interval: number;
  panel_theme: PanelTheme;
  panel_advanced: boolean;
  quick_menu_actions: string[];
  position_x: number | null;
  position_y: number | null;
  ai_enabled: boolean;
  ai_fallback_enabled: boolean;
}

export type SettingsPatch = Partial<Omit<SettingsSummary, "position_x" | "position_y">>;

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
}

export interface ChatSnapshot {
  pet_id: string;
  pet_name: string;
  messages: ChatMessage[];
  cloud_status: string;
  cloud_available: boolean;
  local_fallback_available: boolean;
  todo_count: number;
  role_skill: string;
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
}

export interface TodoUpdateInput extends Partial<TodoInput> {
  id: string;
}

export interface ChatSendResult {
  user_message: ChatMessage;
  pet_message: ChatMessage;
  fallback_reason: string;
  reminder_created: TodoSummary | null;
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
  base_url?: string;
  model?: string;
  enabled?: boolean;
  api_key?: string;
  clear_saved_key?: boolean;
  make_active?: boolean;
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
  image_count: number;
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
  pinned?: boolean;
}

export interface ArchivePetSummary {
  pet: PetSummary;
  companion: CompanionSummary;
  chat_message_count: number;
  story_count: number;
  recent_messages: ChatMessage[];
}

export interface PetProfileInput {
  pet_id: string;
  display_name: string;
  species: string;
  description: string;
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
}

export interface DueReminderPayload {
  todo: TodoSummary;
}
