import { invoke } from "@tauri-apps/api/core";
import type {
  ArchivePetSummary,
  ArchiveDetail,
  AssetImportRequest,
  BackupRequest,
  BackupInspection,
  BackupSummary,
  ChatAppearance,
  ChatAppearancePatch,
  ChatRoleSkill,
  ChatSendRequest,
  ChatSendResult,
  ChatSnapshot,
  ChatHistoryQuery,
  ChatHistoryPage,
  CompanionSummary,
  CreatePetDraftInput,
  ImportedAsset,
  PetManifest,
  PetProfileInput,
  PetSetupStatus,
  PetSummary,
  ProviderSummary,
  ProviderDraftTestInput,
  ProviderTestResult,
  ProviderUpdateInput,
  QuickMenuModel,
  DueReminderNotice,
  ReminderFocusTarget,
  ReminderResolution,
  ReminderHistoryEvent,
  ResearchResult,
  RuntimeAsset,
  RuntimeSummary,
  RestoreSummary,
  SettingsPatch,
  SettingsSummary,
  StoryInput,
  StorySummary,
  TodoInput,
  TodoSummary,
  TodoUpdateInput,
  WindowState,
} from "../types/runtime";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export const isTauri = () =>
  typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);

const pets: PetSummary[] = [
  {
    id: "pet-20260520-112213",
    display_name: "胖久",
    species: "松狮犬",
    category_group: "real_animal",
    category: "dog",
    category_subtype: "chow_chow",
    category_detail: "松狮犬",
    description: "安静、黏人，会在桌边等主人回头。",
    status: "ready",
    action_pack_level: "basic",
    supported_action_count: 13,
    extension_action_count: 8,
    reference_image_count: 1,
    identity_asset: null,
    spritesheet_asset: null,
    identity_available: false,
    spritesheet_available: false,
  },
  {
    id: "danhuang",
    display_name: "蛋黄",
    species: "小狗",
    category_group: "real_animal",
    category: "dog",
    category_subtype: "small_dog",
    category_detail: "小型犬",
    description: "蛋黄桌宠的第一位家人。",
    status: "ready",
    action_pack_level: "full",
    supported_action_count: 19,
    extension_action_count: 0,
    reference_image_count: 1,
    identity_asset: null,
    spritesheet_asset: null,
    identity_available: false,
    spritesheet_available: false,
  },
];

const companion: CompanionSummary = {
  level: 5,
  title: "小尾巴跟着",
  xp: 286,
  current_level_xp: 36,
  next_level_xp: 400,
  total_seconds: 126000,
  hours: 35,
  streak_days: 7,
  interactions: 82,
  talks: 36,
  roams: 21,
  manual_actions: 25,
};

const defaultPreviewSettings: SettingsSummary = {
  scale: 0.5,
  opacity: 1,
  animation_speed: 0.7,
  always_on_top: true,
  keep_on_screen: true,
  lock_size_across_monitors: true,
  bubble_style: "thought",
  bubble_fill: "#fffaf0",
  bubble_outline: "#d59a4d",
  bubble_text: "#473629",
  bubble_duration: 5,
  talk_enabled: true,
  talk_interval: 120,
  talk_after_interaction_delay: 18,
  roam_enabled: true,
  roam_interval: 28,
  roam_speed: 115,
  roam_distance: 0.55,
  roam_units_version: 2,
  roam_distance_unit: "screen_fraction",
  roam_units_notice: "",
  roam_allow_center: false,
  roam_current_monitor_only: false,
  multi_monitor_roam: true,
  primary_monitor_edge_only: true,
  secondary_monitor_full_roam: true,
  drag_sensitivity: 0.85,
  inertia: 0.65,
  idle_action_interval: 35,
  panel_theme: "clear",
  panel_font: "default",
  panel_font_scale: 1,
  panel_corner: -1,
  panel_border: "soft",
  panel_background: "",
  panel_background_opacity: 0.24,
  settings_order: { groups: [], items: [] },
  panel_navigation: "top",
  panel_minimal: false,
  panel_advanced: false,
  panel_pinned: false,
  default_image_dir: "",
  default_upload_dir: "",
  default_export_dir: "",
  quick_menu_actions: [],
  position_x: null,
  position_y: null,
  ai_enabled: true,
  ai_fallback_enabled: true,
};

const settings: SettingsSummary = {
  ...defaultPreviewSettings,
  quick_menu_actions: ["waving", "jumping", "sleeping", "rolling"],
};

let currentPetId = pets[0].id;
let windowState: WindowState = {
  pet_visible: true,
  panel_visible: true,
  chat_visible: false,
  reminder_visible: false,
};
const chatRoles: ChatRoleSkill[] = [
  { id: "danhuang", label: "温柔陪伴", short: "安静听你说", best_for: "日常陪伴、情绪安放、轻松聊天", boundary: "不替代医疗、心理或法律专业意见。" },
  { id: "tech_mentor", label: "技术陪练", short: "一起拆开问题", best_for: "代码思路、排障步骤、学习计划", boundary: "不伪造运行结果，也不声称已经执行过未提供的操作。" },
  { id: "product_thinker", label: "产品思考", short: "看清取舍", best_for: "需求澄清、体验取舍、优先级判断", boundary: "关键前提要说清楚。" },
  { id: "knowledge_creator", label: "知识整理", short: "把线索理清", best_for: "笔记整理、提纲、学习复盘", boundary: "没有来源的事实要标明不确定。" },
  { id: "video_director", label: "内容策划", short: "把想法讲出来", best_for: "短视频、图文、表达结构", boundary: "不模仿具体创作者或公众人物。" },
  { id: "researcher", label: "资料助手", short: "只给可核对线索", best_for: "公开资料检索、来源梳理、事实核对", boundary: "联网仅在主人明确请求时进行。" },
  { id: "straight_coach", label: "直接建议", short: "说重点", best_for: "决策卡住、行动拖延、优先级取舍", boundary: "保持尊重，不替主人做最终决定。" },
  { id: "content_writer", label: "文字润色", short: "写得自然一些", best_for: "中文表达、改写、标题与消息草稿", boundary: "不代写虚假经历或需要署名负责的内容。" },
];
let activeChatRoleId = "danhuang";
let chatAppearance: ChatAppearance = { background_asset: null, background_opacity: 0.26 };
const initialMessages: ChatSnapshot["messages"] = [
  {
    id: "welcome",
    role: "pet",
    content: "主人，我在这里。今天想先做什么？",
    time: "2026-08-27T09:00:00",
    source: "local-fallback",
    status: "sent",
    sources: [],
  },
];
const previewChats = new Map<string, ChatSnapshot["messages"]>([[pets[0].id, initialMessages]]);
function previewMessages(petId = currentPetId) {
  if (!previewChats.has(petId)) previewChats.set(petId, []);
  return previewChats.get(petId)!;
}
let todos: TodoSummary[] = [
  {
    id: "mock-todo",
    title: "把桌宠窗口拖到顺手的位置",
    note: "完成后可以在行为页调整巡游范围。",
    category: "桌宠",
    priority: "普通",
    due_at: "2026-08-27T18:30",
    repeat: "none",
    status: "open",
    pinned: true,
    important_interval_minutes: 0,
    snooze_until: "",
    created_at: "2026-08-27T09:00:00",
    updated_at: "2026-08-27T09:00:00",
    completed_at: "",
    deleted_at: "",
    last_reminded_at: "",
    remind_count: 0,
  },
];
const providers: ProviderSummary[] = [
  {
    id: "deepseek",
    display_name: "DeepSeek",
    api_format: "chat_completions",
    base_url: "https://api.deepseek.com",
    model: "deepseek-chat",
    default_model: "deepseek-chat",
    models: ["deepseek-chat", "deepseek-reasoner"],
    enabled: true,
    active: true,
    key_configured: false,
    recommendation: "适合日常陪伴对话",
    diagnostic_hint: "请检查接口密钥、账户额度与接口地址。",
  },
  {
    id: "openai",
    display_name: "OpenAI",
    api_format: "responses",
    base_url: "https://api.openai.com/v1",
    model: "gpt-5-mini",
    default_model: "gpt-5-mini",
    models: ["gpt-5-mini"],
    enabled: true,
    active: false,
    key_configured: false,
    recommendation: "适合自然对话与复杂理解",
    diagnostic_hint: "请检查接口密钥、模型权限与接口地址。",
  },
];
const stories: StorySummary[] = [
  {
    id: "story-welcome",
    story_type: "story",
    title: "回到桌边的第一天",
    content: "胖久在屏幕边安静趴下，等主人忙完再回头。",
    summary: "胖久重新回到桌边，安静等待主人忙完。",
    role_prompt: "提到这段故事时保持安静、温柔，不添加未发生的细节。",
    image_count: 0,
    thumbnail_asset: null,
    image_assets: [],
    created_at: "2026-08-20T20:10:00",
    updated_at: "2026-08-20T20:10:00",
    pinned: true,
  },
];

const previewStoryLists = new Map<string, StorySummary[]>([[pets[0].id, stories]]);
function previewStories(petId: string) {
  if (!previewStoryLists.has(petId)) previewStoryLists.set(petId, []);
  return previewStoryLists.get(petId)!;
}

function currentPet() {
  return pets.find((pet) => pet.id === currentPetId) ?? pets[0];
}

function mockSummary(): RuntimeSummary {
  const openTodos = todos.filter((todo) => todo.status === "open" && !todo.deleted_at);
  return {
    runtime_available: false,
    runtime_source: "浏览器设计预览",
    current_pet_id: currentPetId,
    pet_count: pets.length,
    ready_pet_count: pets.filter((pet) => pet.status === "ready").length,
    total_supported_actions: pets.reduce((total, pet) => total + pet.supported_action_count, 0),
    total_extension_assets: pets.reduce((total, pet) => total + pet.extension_action_count, 0),
    current_pet: { ...currentPet() },
    pets: pets.map(pet => ({ ...pet })),
    settings: { ...settings, quick_menu_actions: [...settings.quick_menu_actions] },
    companion,
    ai: {
      enabled: settings.ai_enabled,
      fallback_enabled: settings.ai_fallback_enabled,
      active_provider_id: "deepseek",
      active_provider_name: "DeepSeek",
      model: "deepseek-chat",
      key_configured: false,
      status_text: "未配置云端接口密钥，当前使用本地陪伴",
    },
    reminders: {
      open_count: openTodos.length,
      today_count: openTodos.length,
      overdue_count: 0,
      important_count: openTodos.filter((todo) => todo.priority === "重要").length,
    },
    checks: {
      settings_loaded: false,
      family_loaded: false,
      sensitive_fields_returned: false,
      notes: ["浏览器只用于设计预览；桌宠窗口、托盘和本机数据在 Tauri 软件中运行。"],
    },
  };
}

function mockManifest(petId?: string): PetManifest {
  const action = (id: string, label: string, row: number, frames = 6) => ({
    id,
    label,
    source: "atlas" as const,
    asset_path: "",
    row,
    frame_count: frames,
    durations: Array.from({ length: frames }, () => 170),
    in_quick_menu: settings.quick_menu_actions.includes(id),
    base_action: ["idle", "running-right", "running-left", "waving", "jumping", "waiting"].includes(id),
    playable: true,
    can_revert_override: false,
  });
  return {
    pet: petId ? pets.find((pet) => pet.id === petId) ?? currentPet() : currentPet(),
    cell_width: 192,
    cell_height: 208,
    atlas_columns: 8,
    atlas_rows: 19,
    actions: [
      action("idle", "待机", 0),
      action("running-right", "向右跑", 1, 8),
      action("running-left", "向左跑", 2, 8),
      action("running", "跑动", 1, 8),
      action("waving", "挥爪", 3, 4),
      action("jumping", "跳一下", 4, 5),
      action("waiting", "等一下", 6),
      action("sleeping", "打个盹", 13, 8),
      action("rolling", "打个滚", 15, 8),
    ],
  };
}

function nowText() {
  return new Date().toISOString().slice(0, 19);
}

export const runtimeApi = {
  async getRuntimeSummary(): Promise<RuntimeSummary> {
    return isTauri() ? invoke("get_runtime_summary") : mockSummary();
  },
  async getDefaultSettings(): Promise<SettingsSummary> {
    return isTauri() ? invoke("get_default_settings") : { ...defaultPreviewSettings, quick_menu_actions: [] };
  },
  async getPetManifest(petId?: string): Promise<PetManifest> {
    return isTauri() ? invoke("get_pet_manifest", { petId: petId || null }) : mockManifest(petId);
  },
  async getRuntimeAsset(assetPath: string): Promise<RuntimeAsset> {
    if (!isTauri()) throw new Error("浏览器设计预览不读取本机宠物图片");
    return invoke("get_runtime_asset", { assetPath });
  },
  async updateSettings(patch: SettingsPatch, expected?: SettingsPatch): Promise<SettingsSummary> {
    if (isTauri()) return invoke("update_runtime_settings", { patch, expected });
    if (expected && Object.entries(patch).some(([key, value]) => value !== undefined && JSON.stringify(settings[key as keyof SettingsSummary]) !== JSON.stringify(expected[key as keyof SettingsPatch]))) {
      throw { code: "settings_conflict", message: "设置已在其他窗口更改，当前修改仍保留；确认后可保存你的修改。", retryable: true };
    }
    Object.assign(settings, patch);
    return { ...settings };
  },
  async savePetPosition(x: number, y: number): Promise<void> {
    if (isTauri()) await invoke("save_pet_position", { x, y });
  },
  async placeDraggedPet(x: number, y: number, width: number, height: number): Promise<boolean> {
    return invoke("place_dragged_pet", { x, y, width, height });
  },
  async switchPet(petId: string): Promise<PetManifest> {
    if (isTauri()) return invoke("switch_pet", { petId });
    currentPetId = petId;
    return mockManifest();
  },
  async updatePetProfile(input: PetProfileInput): Promise<PetSummary> {
    if (isTauri()) return invoke("update_pet_profile", { input });
    const pet = pets.find((item) => item.id === input.pet_id) ?? pets[0];
    Object.assign(pet, {
      display_name: input.display_name,
      species: input.species,
      description: input.description,
      category_group: input.category_group,
      category: input.category,
      category_subtype: input.category_subtype,
      category_detail: input.category_detail,
    });
    return pet;
  },
  async recordInteraction(kind: string, petId?: string): Promise<CompanionSummary> {
    if (isTauri()) return invoke("record_pet_interaction", { kind, petId });
    companion.interactions += 1;
    if (kind === "talk") companion.talks += 1;
    if (kind === "roam") companion.roams += 1;
    if (kind === "manual_action") companion.manual_actions += 1;
    return companion;
  },
  async playAction(actionId: string, petId?: string): Promise<void> {
    if (isTauri()) await invoke("play_pet_action", { actionId, petId });
  },
  async speak(text: string): Promise<void> {
    if (isTauri()) await invoke("speak_pet_phrase", { text });
  },
  async getQuickMenu(): Promise<QuickMenuModel> {
    if (isTauri()) return invoke("get_quick_menu_model");
    const item = (id: string, label: string, command: string, page = "", action_id = "") => ({ id, label, command, page, action_id, enabled: true, variant: "default" });
    const fixed = ["waving", "running", "jumping", "waiting"];
    const manifest = mockManifest();
    const extras = manifest.actions.filter(action => action.playable && settings.quick_menu_actions.includes(action.id) && !fixed.includes(action.id))
      .map(action => item("action-" + action.id, action.label, "action", "", action.id));
    return {
      pet: currentPet(), companion, hidden_extension_count: Math.max(0, extras.length - 4), hidden_extension_items: extras.slice(4),
      sections: [
        { id: "common", label: "常用", items: [
          item("chat", "说说话", "chat"), item("panel", "控制面板", "panel"), item("reminders", "提醒与待办", "page", "reminders"),
          item("ai", "AI 设置", "page", "ai"), item("pets", "切换宠物", "pets"), item("touch", "摸摸", "touch"),
        ] },
        { id: "actions", label: "基础动作", items: fixed.map(id => {
          const action = manifest.actions.find(action => action.id === id);
          return { ...item("action-" + id, action?.label ?? id, "action", "", id), enabled: !!action?.playable };
        }) },
        { id: "favorites", label: "扩展动作", items: extras.slice(0, 4) },
      ],
    };
  },
  async getChatSnapshot(): Promise<ChatSnapshot> {
    if (isTauri()) return invoke("get_chat_snapshot");
    return {
      pet_id: currentPetId,
      pet_name: currentPet().display_name,
      messages: [...previewMessages()],
      cloud_status: "未配置云端接口密钥，当前使用本地陪伴",
      cloud_available: false,
      local_fallback_available: true,
      todo_count: todos.filter((todo) => todo.status === "open").length,
      role_skill_id: activeChatRoleId,
      role_skill: chatRoles.find((item) => item.id === activeChatRoleId)?.label ?? "温柔陪伴",
      role_skills: chatRoles,
      chat_appearance: { ...chatAppearance },
    };
  },
  async listChatRoleSkills(): Promise<ChatRoleSkill[]> {
    return isTauri() ? invoke("list_chat_role_skills") : chatRoles;
  },
  async setChatRoleSkill(roleId: string): Promise<ChatRoleSkill> {
    if (isTauri()) return invoke("set_chat_role_skill", { roleId });
    const role = chatRoles.find((item) => item.id === roleId);
    if (!role) throw new Error("没有找到这个陪伴角色");
    activeChatRoleId = role.id;
    return role;
  },
  async getChatAppearance(): Promise<ChatAppearance> {
    return isTauri() ? invoke("get_chat_appearance") : { ...chatAppearance };
  },
  async updateChatAppearance(patch: ChatAppearancePatch): Promise<ChatAppearance> {
    if (isTauri()) return invoke("update_chat_appearance", { patch });
    chatAppearance = {
      ...chatAppearance,
      background_opacity: patch.background_opacity ?? chatAppearance.background_opacity,
      background_asset: patch.clear_background ? null : chatAppearance.background_asset,
    };
    return { ...chatAppearance };
  },
  async searchKnowledge(query: string): Promise<ResearchResult> {
    if (isTauri()) return invoke("search_knowledge", { query });
    return {
      query,
      sources: [],
      status: "浏览器预览不会联网查询；请在桌面软件中使用查资料。",
    };
  },
  async sendChatMessage(request: ChatSendRequest): Promise<ChatSendResult> {
    if (isTauri()) return invoke("send_chat_message", { request });
    const userMessage = { id: crypto.randomUUID(), role: "owner", content: request.text, time: nowText(), source: "owner", status: "sent", sources: [] };
    const petMessage = { id: crypto.randomUUID(), role: "pet", content: `我听见了，主人。${request.text.length > 18 ? "慢慢来，我会陪着你。" : "我在这里陪你。"}`, time: nowText(), source: "local-fallback", status: "sent", sources: [] };
    const messages = previewMessages();
    messages.push(userMessage, petMessage);
    return { user_message: userMessage, pet_message: petMessage, fallback_reason: "", reminder_created: null, revision: messages.length / 2 };
  },
  async sendChatMessageStream(request: ChatSendRequest): Promise<ChatSendResult> {
    if (isTauri()) return invoke("send_chat_message_stream", { request });
    return runtimeApi.sendChatMessage(request);
  },
  async cancelChatStream(requestId: string): Promise<boolean> {
    if (isTauri()) return invoke("cancel_chat_stream", { requestId });
    return false;
  },
  async listTodos(includeDeleted = false): Promise<TodoSummary[]> {
    return isTauri()
      ? invoke("list_todos", { includeDeleted })
      : todos.filter((todo) => includeDeleted || !todo.deleted_at);
  },
  async previewReminder(text: string): Promise<TodoInput> {
    if (isTauri()) return invoke("preview_reminder", { text });
    throw new Error("自然语言解析需要在桌面程序中使用；当前预览可手动填写提醒。");
  },
  async getDueReminders(): Promise<DueReminderNotice[]> {
    if (isTauri()) return invoke("get_due_reminders");
    return [];
  },
  async ackReminderPresented(noticeId: string): Promise<DueReminderNotice> {
    if (isTauri()) return invoke("ack_reminder_presented", { noticeId });
    throw new Error("展示确认需要在桌面提醒窗口中使用。");
  },
  async openReminderDetails(noticeId: string): Promise<ReminderFocusTarget> {
    if (isTauri()) return invoke("open_reminder_details", { noticeId });
    throw new Error("提醒定位需要在桌面程序中使用。");
  },
  async confirmReminderDetailsOpened(noticeId: string): Promise<void> {
    if (isTauri()) return invoke("confirm_reminder_details_opened", { noticeId });
    throw new Error("提醒定位确认需要在桌面程序中使用。");
  },
  async createTodo(input: TodoInput): Promise<TodoSummary> {
    if (isTauri()) return invoke("create_todo", { input });
    const todo: TodoSummary = {
      id: crypto.randomUUID(), title: input.title, note: input.note ?? "", category: input.category ?? "生活",
      priority: input.priority ?? "普通", due_at: input.due_at ?? "", repeat: input.repeat ?? "none", status: "open",
      pinned: false, important_interval_minutes: input.important_interval_minutes ?? 0, remind_once: input.remind_once ?? false, snooze_until: "", created_at: nowText(),
      updated_at: nowText(), completed_at: "", deleted_at: "", last_reminded_at: "", remind_count: 0,
    };
    todos = [todo, ...todos];
    return todo;
  },
  async updateTodo(input: TodoUpdateInput): Promise<TodoSummary> {
    if (isTauri()) return invoke("update_todo", { input });
    const todo = todos.find((item) => item.id === input.id)!;
    Object.assign(todo, input, { updated_at: nowText() });
    return todo;
  },
  async setTodoStatus(todoId: string, status: "open" | "done"): Promise<TodoSummary> {
    if (isTauri()) return invoke("set_todo_status", { todoId, status });
    const todo = todos.find((item) => item.id === todoId)!;
    todo.status = status;
    todo.completed_at = status === "done" ? nowText() : "";
    return todo;
  },
  async setTodoPinned(todoId: string, pinned: boolean): Promise<TodoSummary> {
    if (isTauri()) return invoke("set_todo_pinned", { todoId, pinned });
    const todo = todos.find((item) => item.id === todoId)!;
    todo.pinned = pinned;
    return todo;
  },
  async snoozeTodo(todoId: string, minutes: number): Promise<TodoSummary> {
    if (isTauri()) return invoke("snooze_todo", { todoId, minutes });
    return todos.find((item) => item.id === todoId)!;
  },
  async softDeleteTodo(todoId: string): Promise<TodoSummary> {
    if (isTauri()) return invoke("soft_delete_todo", { todoId });
    const todo = todos.find((item) => item.id === todoId)!;
    todo.deleted_at = nowText();
    return todo;
  },
  async restoreTodo(todoId: string): Promise<TodoSummary> {
    if (isTauri()) return invoke("restore_todo", { todoId });
    const todo = todos.find((item) => item.id === todoId)!;
    todo.deleted_at = "";
    return todo;
  },
  async resolveDueReminder(todoId: string, noticeId: string, action: ReminderResolution): Promise<TodoSummary> {
    if (isTauri()) return invoke("resolve_due_reminder", { todoId, noticeId, action });
    const todo = todos.find((item) => item.id === todoId)!;
    if (action === "complete") {
      todo.status = "done";
      todo.completed_at = nowText();
    } else {
      const minutes = Number(action.slice(7)) || 10;
      todo.snooze_until = new Date(Date.now() + minutes * 60_000).toISOString().slice(0, 16);
    }
    return todo;
  },
  async getReminderHistory(limit = 80): Promise<ReminderHistoryEvent[]> {
    if (isTauri()) return invoke("get_reminder_history", { limit });
    return [];
  },
  async listProviders(): Promise<ProviderSummary[]> {
    return isTauri() ? invoke("list_providers") : providers;
  },
  async updateProvider(input: ProviderUpdateInput): Promise<ProviderSummary[]> {
    if (isTauri()) return invoke("update_provider", { input });
    const provider = providers.find((item) => item.id === input.provider_id);
    if (provider) Object.assign(provider, input);
    return providers;
  },
  async testProvider(providerId: string): Promise<ProviderTestResult> {
    if (isTauri()) return invoke("test_provider", { providerId });
    return { success: false, message: "浏览器预览不会连接真实 AI 服务。", provider_id: providerId, model: "" };
  },
  async testProviderDraft(input: ProviderDraftTestInput): Promise<ProviderTestResult> {
    if (isTauri()) return invoke("test_provider_draft", { input });
    return { success: false, message: "浏览器预览不会连接真实 AI 服务。", provider_id: input.provider_id, model: input.model };
  },
  async listArchives(): Promise<ArchivePetSummary[]> {
    if (isTauri()) return invoke("list_archives");
    return pets.map((pet) => ({ pet, companion, chat_message_count: previewMessages(pet.id).length, story_count: previewStories(pet.id).length, recent_messages: previewMessages(pet.id).slice(-4) }));
  },
  async getArchiveDetail(petId: string): Promise<ArchiveDetail> {
    if (isTauri()) return invoke("get_archive_detail", { petId });
    const pet = pets.find((item) => item.id === petId);
    if (!pet) throw new Error("没有找到这份陪伴档案");
    const messages = previewMessages(petId);
    const stories = previewStories(petId);
    const summary: ArchivePetSummary = { pet, companion, chat_message_count: messages.length, story_count: stories.length, recent_messages: messages.slice(-8) };
    return {
      summary,
      messages: [...messages],
      months: [{ month: nowText().slice(0, 7), message_count: messages.length, active_dates: [nowText().slice(0, 10)] }],
      memory: { reply_count: Math.floor(messages.length / 2), last_mood: "quiet", learned_phrases: [], updated_at: nowText() },
    };
  },
  async queryChatHistory(query: ChatHistoryQuery): Promise<ChatHistoryPage> {
    if (isTauri()) return invoke("query_chat_history", { query });
    if (!pets.some(pet => pet.id === query.pet_id)) throw new Error("没有找到这份陪伴档案");
    const pairs: ChatSnapshot["messages"][] = [];
    for (const message of previewMessages(query.pet_id)) {
      const last = pairs[pairs.length - 1];
      if (message.role === "pet" && last?.[last.length - 1]?.role === "owner") last.push(message);
      else pairs.push([message]);
    }
    const snapshot = query.snapshot_pairs ?? pairs.length;
    if (snapshot > pairs.length) throw new Error("聊天记录已变化，请刷新后重新查询");
    const kw = query.keyword?.trim().toLowerCase() ?? "";
    const filtered = pairs.slice(0, snapshot).filter(pair => {
      const date = pair[0].time.slice(0, 10);
      const inRange = (!query.start_date || date >= query.start_date) && (!query.end_date || date <= query.end_date);
      const inKeyword = !kw || pair.some(msg => msg.content.toLowerCase().includes(kw));
      return inRange && inKeyword;
    });
    const totalPages = Math.max(1, Math.ceil(filtered.length / query.page_size));
    const page = Math.min(query.page, totalPages);
    const end = Math.max(0, filtered.length - (page - 1) * query.page_size);
    return { pet_id: query.pet_id, messages: filtered.slice(Math.max(0, end - query.page_size), end).flat(),
      page, page_size: query.page_size, total_pages: totalPages,
      total_messages: filtered.reduce((count, pair) => count + pair.length, 0), snapshot_pairs: snapshot };
  },
  async listStories(petId: string): Promise<StorySummary[]> {
    return isTauri() ? invoke("list_stories", { petId }) : [...previewStories(petId)];
  },
  async upsertStory(input: StoryInput): Promise<StorySummary> {
    if (isTauri()) return invoke("upsert_story", { input });
    const stories = previewStories(input.pet_id);
    const story = stories.find((item) => item.id === input.story_id) ?? {
      id: crypto.randomUUID(), story_type: input.story_type ?? "story", title: input.title, content: input.content,
      summary: input.summary ?? "", role_prompt: input.role_prompt ?? "",
      image_count: 0, thumbnail_asset: null, image_assets: [], created_at: nowText(), updated_at: nowText(), pinned: input.pinned ?? false,
    };
    Object.assign(story, { title: input.title, content: input.content, summary: input.summary ?? "", role_prompt: input.role_prompt ?? "", story_type: input.story_type ?? "story", pinned: input.pinned ?? false, updated_at: nowText() });
    if (!stories.includes(story)) stories.unshift(story);
    return story;
  },
  async createPetDraft(input: CreatePetDraftInput): Promise<PetSetupStatus> {
    if (isTauri()) return invoke("create_pet_draft", { input });
    const pet: PetSummary = {
      id: `preview-${crypto.randomUUID()}`,
      display_name: input.display_name.trim() || "新家人",
      species: input.species.trim() || "未分类",
      category_group: input.category_group,
      category: input.category,
      category_subtype: input.category_subtype,
      category_detail: input.category_detail,
      description: input.description.trim(),
      status: "draft",
      action_pack_level: "basic",
      supported_action_count: 0,
      extension_action_count: 0,
      reference_image_count: 0,
      identity_asset: null,
      spritesheet_asset: null,
      identity_available: false,
      spritesheet_available: false,
    };
    pets.push(pet);
    return {
      pet,
      has_identity: false,
      reference_count: 0,
      reference_images: [],
      revertible_basic_actions: [],
      basic_action_count: 0,
      completed_basic_actions: [],
      required_basic_action_count: 5,
      ready_for_activation: false,
      qa_status: "浏览器预览不能读取本机素材；请在桌面软件中继续准备。",
    };
  },
  async discardPetDraft(petId: string): Promise<void> {
    if (isTauri()) {
      await invoke("discard_pet_draft", { petId });
      return;
    }
    const index = pets.findIndex((pet) => pet.id === petId && pet.status === "draft");
    if (index < 0) throw new Error("只能丢弃尚未完成的宠物草稿");
    if (pets[index].id === currentPetId) throw new Error("当前正在使用的宠物不能作为草稿丢弃");
    pets.splice(index, 1);
  },
  async getPetSetupStatus(petId: string): Promise<PetSetupStatus> {
    if (isTauri()) return invoke("get_pet_setup_status", { petId });
    const pet = pets.find((item) => item.id === petId);
    if (!pet) throw new Error("没有找到这个宠物草稿");
    return {
      pet,
      has_identity: pet.identity_available,
      reference_count: pet.reference_image_count,
      reference_images: [],
      revertible_basic_actions: [],
      basic_action_count: 0,
      completed_basic_actions: [],
      required_basic_action_count: 5,
      ready_for_activation: false,
      qa_status: "浏览器预览不能检查本机动作素材。",
    };
  },
  async pickAndImportAssets(request: AssetImportRequest): Promise<ImportedAsset[]> {
    if (isTauri()) return invoke("pick_and_import_assets", { request });
    throw new Error("浏览器设计预览不能访问本机素材，请在桌面软件中导入。");
  },
  async deleteStory(petId: string, storyId: string): Promise<void> {
    if (isTauri()) {
      await invoke("delete_story", { petId, storyId });
      return;
    }
    const stories = previewStories(petId);
    const index = stories.findIndex((item) => item.id === storyId);
    if (index >= 0) stories.splice(index, 1);
  },
  async createPersonalBackup(request: BackupRequest): Promise<BackupSummary> {
    if (isTauri()) return invoke("create_personal_backup", { request });
    throw new Error("浏览器设计预览不写入本机备份，请在桌面软件中执行。");
  },
  async prepareCleanRuntimeTemplate(): Promise<BackupSummary> {
    if (isTauri()) return invoke("prepare_clean_runtime_template");
    throw new Error("浏览器设计预览不生成干净模板，请在桌面软件中执行。");
  },
  async inspectPersonalBackup(): Promise<BackupInspection> {
    if (isTauri()) return invoke("inspect_personal_backup");
    return {
      token: "preview-restore",
      label: "预览个人备份",
      created_at: nowText(),
      file_count: 12,
      byte_count: 84_000,
      includes: ["宠物形象与设置", "聊天记录与外观", "提醒与历史"],
      warnings: ["浏览器预览不会读取或恢复真实文件"],
    };
  },
  async restorePersonalBackup(token: string): Promise<RestoreSummary> {
    if (isTauri()) return invoke("restore_personal_backup", { token });
    throw new Error("浏览器设计预览不能恢复本机备份。");
  },
  async confirmPersonalBackupRestore(token: string, step: 1 | 2): Promise<void> {
    if (isTauri()) return invoke("confirm_personal_backup_restore", { token, step });
    throw new Error("浏览器设计预览不能确认本机备份恢复。");
  },
  async cancelPersonalBackupRestore(token: string): Promise<void> {
    if (isTauri()) await invoke("cancel_personal_backup_restore", { token });
  },
  async revealBackupFolder(): Promise<void> {
    if (isTauri()) {
      await invoke("reveal_backup_folder");
      return;
    }
    throw new Error("浏览器设计预览不打开本机目录，请在桌面软件中执行。");
  },
  async revealExportFolder(): Promise<void> {
    if (isTauri()) {
      await invoke("reveal_export_folder");
      return;
    }
    throw new Error("浏览器设计预览不打开本机目录，请在桌面软件中执行。");
  },
  async showWindow(label: string, focus = true): Promise<void> {
    if (isTauri()) {
      await invoke("show_window", { label, focus });
      return;
    }
    if (label === "pet") windowState.pet_visible = true;
  },
  async hideWindow(label: string): Promise<void> {
    if (isTauri()) {
      await invoke("hide_window", { label });
      return;
    }
    if (label === "pet") windowState.pet_visible = false;
  },
  async getWindowState(): Promise<WindowState> {
    return isTauri() ? invoke("get_window_state") : { ...windowState };
  },
  // 主动话术携带宠物标识；气泡实际展示后才确认并累计陪伴计数。
  async showPetSpeech(text: string, autoPetId?: string, manualPetId?: string, targetPetId?: string): Promise<void> {
    if (isTauri()) await invoke("show_pet_speech", { text, autoPetId, manualPetId, targetPetId });
  },
  async confirmAutoTalk(requestId: string): Promise<void> {
    if (isTauri()) await invoke("confirm_auto_talk", { requestId });
  },
  async placeSpeechBubble(width: number, height: number, petId?: string, requestId?: string): Promise<void> {
    if (isTauri()) await invoke("place_speech_bubble", { width, height, petId, requestId });
  },
  async setPetWindowRegions(regions: Array<{ x: number; y: number; width: number; height: number }>): Promise<void> {
    if (isTauri()) await invoke("set_pet_window_regions", { regions });
  },
  async showPanelPage(page: string): Promise<void> {
    if (isTauri()) await invoke("show_panel_page", { page });
  },
  async showChatWindow(): Promise<void> {
    if (isTauri()) await invoke("show_chat_window");
  },
  async showReminderWindow(): Promise<void> {
    if (isTauri()) await invoke("show_reminder_window");
  },
  async showButterfly(direction: "left" | "right"): Promise<void> {
    if (isTauri()) await invoke("show_butterfly", { direction });
  },
  async showQuickMenu(screenX: number, screenY: number): Promise<void> {
    if (isTauri()) await invoke("show_quick_menu", { screenX, screenY });
  },
  async setPetAlwaysOnTop(enabled: boolean): Promise<void> {
    if (isTauri()) await invoke("set_pet_always_on_top", { enabled });
  },
  async quitApp(): Promise<void> {
    if (isTauri()) await invoke("quit_app");
  },
};
