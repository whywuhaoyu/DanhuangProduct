<script setup lang="ts">
import ColorField from "../../components/ColorField.vue";
import ModalDialog from "../../components/ModalDialog.vue";
import AppSelect from "../../components/AppSelect.vue";
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Check, FolderOpen, PanelBottom, PanelLeft, PanelTop, Play, RotateCcw, Square } from "@lucide/vue";
import DataManagementPanel from "./DataManagementPanel.vue";
import SettingsSlider from "./SettingsSlider.vue";
import { includeRoamUnitFields } from "./settingsPatch";
import { isTauri, runtimeApi } from "../../api/runtime";
import { appearanceApi } from "../../api/appearance";
import { bubbleStyles, bubblePalettes } from "../pet/bubbleAppearance";
import type { AppearanceDirectoryKind } from "../../types/appearance";
import { toUserFacingError } from "../../composables/userError";
import type { PanelNavigation, PanelTheme, SettingsPatch, SettingsSummary } from "../../types/runtime";
import "./appearance.css";
import "./secondary-workspaces.css";
import "./appearance-v4.css";
import "./settings-v4.css";

const props = defineProps<{
  mode: "behavior" | "patrol" | "appearance" | "security" | "settings";
  settings: SettingsSummary;
  notes?: string[];
  advanced?: boolean;
  continuous?: boolean;
  active?: boolean;
  sectionOrder?: string[];
}>();
const emit = defineEmits<{ saved: []; dirtyChanged: [value: boolean]; busyChanged: [value: boolean]; statusChanged: [value: { kind: "saving" | "saved" | "error" | "dirty"; message: string }] }>();
const draft = reactive<SettingsSummary>({ ...props.settings, quick_menu_actions: [...props.settings.quick_menu_actions] });
const cloneSetting = <T,>(value: T): T => JSON.parse(JSON.stringify(value)) as T;
const savedSettings = ref<SettingsSummary>(cloneSetting(props.settings));
const saving = ref(false);
const restoring = ref(false);
const autoSavePending = ref(false);
const saveFailed = ref(false);
const editingDirectory = ref<string | null>(null);
let saveTimer = 0;
let writingPatch: SettingsPatch | null = null;
let activeSave: Promise<void> | null = null;
let flushing = false;
const dataBusy = ref(false);
const choosingDirectory = ref(false);
const previewBusy = ref(false);
const previewToken = ref("");
const busy = computed(() => saving.value || restoring.value || dataBusy.value || choosingDirectory.value || previewBusy.value);
const navigationBusy = computed(() => busy.value || autoSavePending.value);
const blockingOperation = computed(() => restoring.value || dataBusy.value || choosingDirectory.value || previewBusy.value);
const defaultsScope = ref<DefaultsScope | null>(null);
let previewRevision = 0;
let previewExpiry = 0;
let disposed = false;
const appearanceListeners: UnlistenFn[] = [];
const message = ref("");
const messageIsError = ref(false);
const feedback = ref<HTMLElement | null>(null);
const appearanceSectionIds = ["settings-theme", "settings-navigation", "settings-font", "settings-corners", "settings-borders", "settings-background", "settings-pet-size", "settings-bubble"];
const appearanceSectionOrder = computed(() => [...new Set([...(props.sectionOrder ?? []).filter(id => appearanceSectionIds.includes(id)), ...appearanceSectionIds])]);
const colorOptions = [
  { key: "bubble_fill" as const, label: "填充" },
  { key: "bubble_outline" as const, label: "边线" },
  { key: "bubble_text" as const, label: "文字" },
];
const editingColor = ref<typeof colorOptions[number] | null>(null);
const colorDraft = ref("");
const colorEditor = ref<HTMLElement | null>(null);
const panelBackgroundPreview = ref("");
let backgroundPreviewRevision = 0;
async function loadPanelBackgroundPreview(path: string) {
  const revision = ++backgroundPreviewRevision;
  if (!path) { panelBackgroundPreview.value = ""; return; }
  try { const result = await runtimeApi.getRuntimeAsset(path); if (revision === backgroundPreviewRevision) panelBackgroundPreview.value = result.data_url; }
  catch { if (revision === backgroundPreviewRevision) panelBackgroundPreview.value = ""; }
}
watch([() => props.settings.panel_background, () => draft.panel_background], ([saved, current]) => {
  if (current === saved) void loadPanelBackgroundPreview(saved);
}, { immediate: true });
async function choosePanelBackground() {
  if (busy.value) return;
  choosingDirectory.value = true; message.value = ""; messageIsError.value = false;
  try {
    const result = await appearanceApi.choosePanelBackground();
    if (!disposed && result) { backgroundPreviewRevision++; draft.panel_background = result.asset; panelBackgroundPreview.value = result.preview_data_url; }
  } catch (reason) { if (!disposed) { message.value = toUserFacingError(reason, "背景图片未能选择，请重试。"); messageIsError.value = true; } }
  finally { choosingDirectory.value = false; }
}
function removePanelBackground() {
  if (busy.value) return;
  backgroundPreviewRevision++;
  draft.panel_background = "";
  panelBackgroundPreview.value = "";
}
function editColor(option: typeof colorOptions[number]) { editingColor.value = option; colorDraft.value = draft[option.key]; }
function applyCustomColor() {
  if (!editingColor.value || colorEditor.value?.querySelector('[aria-invalid="true"]')) return;
  draft[editingColor.value.key] = colorDraft.value;
  editingColor.value = null;
}
const directoryOptions: Array<{ key: "default_image_dir" | "default_upload_dir" | "default_export_dir"; kind: AppearanceDirectoryKind; label: string; help: string }> = [
  { key: "default_image_dir", kind: "image", label: "图片目录", help: "选择背景与宠物图片时的起始位置" },
  { key: "default_upload_dir", kind: "upload", label: "上传目录", help: "导入素材与选择生成参考图时的起始位置" },
  { key: "default_export_dir", kind: "export", label: "导出目录", help: "导出图片与个人备份时的起始位置" },
];
const activePalette = computed(() => bubblePalettes.find(item => item.fill === draft.bubble_fill.toLowerCase()
  && item.outline === draft.bubble_outline.toLowerCase() && item.text === draft.bubble_text.toLowerCase()));
const bubblePreviewStyle = computed(() => ({ "--bubble-fill": draft.bubble_fill, "--bubble-outline": draft.bubble_outline, "--bubble-text": draft.bubble_text }));
function applyPalette(palette: typeof bubblePalettes[number]) {
  if (!busy.value) Object.assign(draft, { bubble_fill: palette.fill, bubble_outline: palette.outline, bubble_text: palette.text });
}
async function chooseDirectory(option: typeof directoryOptions[number]) {
  if (busy.value) return;
  choosingDirectory.value = true;
  message.value = "";
  try {
    const selected = await appearanceApi.chooseDirectory(option.kind);
    if (!disposed && selected !== null) draft[option.key] = selected;
  } catch (reason) { message.value = toUserFacingError(reason, "文件夹没有选择成功，请重试。"); messageIsError.value = true; }
  finally { choosingDirectory.value = false; }
}
async function stopPreview() {
  previewRevision++;
  window.clearTimeout(previewExpiry);
  const token = previewToken.value;
  if (token) await appearanceApi.cancelSpeechPreview(token);
  if (previewToken.value === token) previewToken.value = "";
}
async function togglePreview() {
  if (busy.value) return;
  previewBusy.value = true;
  message.value = "";
  messageIsError.value = false;
  try {
    if (previewToken.value) { await stopPreview(); return; }
    const request = ++previewRevision;
    const summary = await runtimeApi.getRuntimeSummary();
    if (disposed || request !== previewRevision || props.mode !== "appearance") return;
    const token = await appearanceApi.previewSpeech(summary.current_pet_id, {
      style: draft.bubble_style, fill: draft.bubble_fill, outline: draft.bubble_outline,
      color: draft.bubble_text, duration: draft.bubble_duration,
    });
    if (disposed || request !== previewRevision || props.mode !== "appearance") { await appearanceApi.cancelSpeechPreview(token); return; }
    previewToken.value = token;
    previewExpiry = window.setTimeout(() => { if (previewToken.value === token) previewToken.value = ""; }, draft.bubble_duration * 1000 + 250);
  } catch (reason) { if (!disposed) { message.value = toUserFacingError(reason, "气泡预览暂未完成。"); messageIsError.value = true; } }
  finally { previewBusy.value = false; }
}
function cancelPreviewOnLeave() {
  void stopPreview().catch(() => { console.warn("气泡预览未能主动取消，将按显示时长结束。"); });
}
watch(() => props.active, active => { if (active === false && props.mode === "appearance") cancelPreviewOnLeave(); });
const canonicalDefaults = ref<SettingsSummary | null>(null);
const defaultsOptions = {
  theme: { label: "界面配色", description: "将界面配色恢复为清透工作台。", keys: ["panel_theme"] as const, values: { panel_theme: "clear" } },
  navigation: { label: "导航位置", description: "将导航恢复到窗口顶部，保留设置目录的排列顺序。", keys: ["panel_navigation"] as const, values: { panel_navigation: "top" } },
  typography: { label: "字体与字号", description: "将普通窗口和弹窗的界面字体、字号恢复为默认字体和 100%。", keys: ["panel_font", "panel_font_scale"] as const, values: { panel_font: "default", panel_font_scale: 1 } },
  corners: { label: "界面圆角", description: "将普通窗口、弹窗和控件圆角恢复为各自的默认外观。", keys: ["panel_corner"] as const, values: { panel_corner: -1 } },
  borders: { label: "界面边框", description: "将普通窗口、弹窗和选项容器的边框恢复为柔和样式。", keys: ["panel_border"] as const, values: { panel_border: "soft" } },
  background: { label: "背景清晰度", description: "将背景清晰度恢复为 24%，保留已经选择的背景图片。", keys: ["panel_background_opacity"] as const, values: { panel_background_opacity: 0.24 } },
  "pet-size": { label: "桌宠尺寸与透明度", description: "将桌宠大小恢复为 50%，不透明度恢复为 100%。", keys: ["scale", "opacity"] as const, values: { scale: 0.5, opacity: 1 } },
  bubble: { label: "气泡外观", description: "将气泡造型、填充色、边线色、文字色和停留时长恢复为默认值。", keys: ["bubble_style", "bubble_fill", "bubble_outline", "bubble_text", "bubble_duration"] as const, values: { bubble_style: "thought", bubble_fill: "#fffaf0", bubble_outline: "#d59a4d", bubble_text: "#473629", bubble_duration: 5 } },
  behavior: { label: "陪伴行为", description: "恢复主动说话、说话间隔、互动后静默、待机动作间隔、动作速度、拖动反馈与惯性。", keys: ["talk_enabled", "talk_interval", "talk_after_interaction_delay", "idle_action_interval", "animation_speed", "drag_sensitivity", "inertia"] as const, values: { talk_enabled: true, talk_interval: 120, talk_after_interaction_delay: 18, idle_action_interval: 35, animation_speed: 0.7, drag_sensitivity: 0.85, inertia: 0.65 } },
  patrol: { label: "桌面巡游", description: "恢复自动巡游、巡游间隔、速度、距离和各显示器的活动范围规则。", keys: ["roam_enabled", "roam_interval", "roam_speed", "roam_distance", "roam_units_version", "roam_distance_unit", "roam_allow_center", "roam_current_monitor_only", "multi_monitor_roam", "primary_monitor_edge_only", "secondary_monitor_full_roam"] as const, values: { roam_enabled: true, roam_interval: 28, roam_speed: 115, roam_distance: 0.55, roam_units_version: 2, roam_distance_unit: "screen_fraction", roam_units_notice: "已填入默认巡游设置，将自动保存。", roam_allow_center: false, roam_current_monitor_only: false, multi_monitor_roam: true, primary_monitor_edge_only: true, secondary_monitor_full_roam: true } },
  settings: { label: "通用设置", description: "恢复主面板置顶、桌宠置顶、屏幕范围、跨屏大小和高级设置显示偏好，保留文件目录。", keys: ["always_on_top", "keep_on_screen", "lock_size_across_monitors", "panel_advanced", "panel_pinned"] as const, values: { always_on_top: true, keep_on_screen: true, lock_size_across_monitors: true, panel_advanced: false, panel_pinned: false } },
} satisfies Record<string, { label: string; description: string; keys: readonly (keyof SettingsSummary)[]; values: Partial<SettingsSummary> }>;
type DefaultsScope = keyof typeof defaultsOptions;
const defaultsOption = computed(() => defaultsScope.value ? defaultsOptions[defaultsScope.value] : null);

async function restoreDefaults() {
  const option = defaultsOption.value;
  const scope = defaultsScope.value;
  if (busy.value || !option || !scope) return;
  let source = canonicalDefaults.value;
  if (!source) {
    try { source = await runtimeApi.getDefaultSettings(); canonicalDefaults.value = source; }
    catch { source = null; }
  }
  const nextValues: Partial<SettingsSummary> = { ...option.values };
  if (source) {
    for (const key of option.keys) (nextValues as Record<string, unknown>)[key] = source[key];
    if (scope === "patrol") nextValues.roam_units_notice = "已填入默认巡游设置，将自动保存。";
  }
  const changed = Object.entries(nextValues).some(([key, value]) => draft[key as keyof SettingsSummary] !== value);
  if (scope === "bubble") cancelPreviewOnLeave();
  Object.assign(draft, nextValues);
  defaultsScope.value = null;
  message.value = saveFailed.value ? `${option.label}默认值已填入，仍有未保存或冲突的修改，请检查后重试保存。` : changed ? `正在恢复${option.label}默认设置` : `${option.label}已是默认设置`;
  messageIsError.value = saveFailed.value;
}
function openDefaults(scope?: DefaultsScope) {
  if (!busy.value && props.mode !== "security") defaultsScope.value = scope ?? (props.mode === "appearance" ? "theme" : props.mode);
}
function focusStatus() {
  if (disposed || props.active === false) return;
  feedback.value?.scrollIntoView({ block: "nearest", behavior: "auto" });
  feedback.value?.focus({ preventScroll: true });
}
defineExpose({ openDefaults, flushPending, focusStatus });
watch(() => props.mode, () => { defaultsScope.value = null; cancelPreviewOnLeave(); });
onMounted(async () => {
  if (!isTauri()) return;
  const stop = await listen<{ panel_visible: boolean }>("window-state-changed", event => { if (!event.payload.panel_visible) cancelPreviewOnLeave(); });
  if (disposed) stop(); else appearanceListeners.push(stop);
});
onBeforeUnmount(() => { disposed = true; window.clearTimeout(saveTimer); cancelPreviewOnLeave(); appearanceListeners.forEach(stop => stop()); });

const themes: Array<{ id: PanelTheme; label: string }> = [
  { id: "clear", label: "清透工作台" },
  { id: "dawn", label: "晨光纸页" },
  { id: "garden", label: "窗边绿意" },
  { id: "night", label: "夜间陪伴" },
];
const navigationOptions = [
  { id: "top", label: "顶部导航", help: "菜单横向排列，留出更宽的内容区", icon: PanelTop },
  { id: "left", label: "左侧导航", help: "菜单沿左侧排列，分区更容易找到", icon: PanelLeft },
  { id: "bottom", label: "底部导航", help: "菜单放在窗口下方，方便就近切换", icon: PanelBottom },
] satisfies Array<{ id: PanelNavigation; label: string; help: string; icon: typeof PanelTop }>;
const borderOptions: Array<{ id: SettingsSummary["panel_border"]; label: string; help: string }> = [
  { id: "clear", label: "清晰", help: "细线分隔" },
  { id: "soft", label: "柔和", help: "浅线分隔" },
  { id: "none", label: "无容器边框", help: "以留白区分" },
];

const behaviorPresets = [
  { id: "quiet", label: "安静", values: { animation_speed: 0.5, drag_sensitivity: 0.55, inertia: 0.2, talk_interval: 90 } },
  { id: "daily", label: "日常", values: { animation_speed: 0.7, drag_sensitivity: 0.7, inertia: 0.4, talk_interval: 45 } },
  { id: "active", label: "活跃", values: { animation_speed: 0.95, drag_sensitivity: 0.95, inertia: 0.65, talk_interval: 25 } },
] as const;
const selectedBehaviorPreset = computed(() => behaviorPresets.find(preset =>
  Object.entries(preset.values).every(([key, value]) => Math.abs(draft[key as keyof typeof preset.values] - value) < 0.0001),
));

function applyBehaviorPreset(preset: typeof behaviorPresets[number]) {
  if (busy.value) return;
  // 四项节奏值作为同一批修改自动保存。
  Object.assign(draft, preset.values);
}

function formatDuration(seconds: number) {
  const total = Math.round(seconds * 10) / 10;
  const minutes = Math.floor(total / 60);
  const remainder = Math.round((total % 60) * 10) / 10;
  if (!minutes) return `${total}秒`;
  return remainder ? `${minutes}分${remainder}秒` : `${minutes}分钟`;
}

watch(
  () => props.settings,
  (settings) => {
    for (const key of Object.keys(settings) as Array<keyof SettingsSummary>) {
      if (writingPatch && key in writingPatch) continue;
      const before = savedSettings.value[key];
      const clean = JSON.stringify(draft[key]) === JSON.stringify(before);
      const value = cloneSetting(settings[key]);
      if (!clean && JSON.stringify(before) !== JSON.stringify(value) && JSON.stringify(draft[key]) !== JSON.stringify(value)) {
        saveFailed.value = true; messageIsError.value = true;
        message.value = "设置已在其他窗口更改，当前修改仍保留；确认后可保存你的修改。";
      }
      Object.assign(savedSettings.value, { [key]: value });
      if (clean) Object.assign(draft, { [key]: cloneSetting(value) });
    }
  },
  { deep: true },
);

function patchForMode(): SettingsPatch {
  if (props.mode === "behavior") {
    return {
      talk_enabled: draft.talk_enabled,
      talk_interval: draft.talk_interval,
      talk_after_interaction_delay: draft.talk_after_interaction_delay,
      idle_action_interval: draft.idle_action_interval,
      animation_speed: draft.animation_speed,
      drag_sensitivity: draft.drag_sensitivity,
      inertia: draft.inertia,
    };
  }
  if (props.mode === "patrol") {
    return {
      roam_enabled: draft.roam_enabled,
      roam_interval: draft.roam_interval,
      roam_speed: draft.roam_speed,
      roam_distance: draft.roam_distance,
      roam_units_version: draft.roam_units_version,
      roam_distance_unit: draft.roam_distance_unit,
      roam_allow_center: draft.roam_allow_center,
      roam_current_monitor_only: draft.roam_current_monitor_only,
      multi_monitor_roam: draft.multi_monitor_roam,
      primary_monitor_edge_only: draft.primary_monitor_edge_only,
      secondary_monitor_full_roam: draft.secondary_monitor_full_roam,
    };
  }
  if (props.mode === "appearance") {
    return {
      scale: draft.scale,
      opacity: draft.opacity,
      bubble_style: draft.bubble_style,
      bubble_fill: draft.bubble_fill,
      bubble_outline: draft.bubble_outline,
      bubble_text: draft.bubble_text,
      bubble_duration: draft.bubble_duration,
      panel_theme: draft.panel_theme,
      panel_navigation: draft.panel_navigation,
      panel_font: draft.panel_font,
      panel_font_scale: draft.panel_font_scale,
      panel_corner: draft.panel_corner,
      panel_border: draft.panel_border,
      panel_background: draft.panel_background,
      panel_background_opacity: draft.panel_background_opacity,
    };
  }
  if (props.mode === "security") {
    return { ai_enabled: draft.ai_enabled, ai_fallback_enabled: draft.ai_fallback_enabled };
  }
  return {
    always_on_top: draft.always_on_top,
    keep_on_screen: draft.keep_on_screen,
    lock_size_across_monitors: draft.lock_size_across_monitors,
    panel_advanced: draft.panel_advanced,
    panel_pinned: draft.panel_pinned,
    ...Object.fromEntries(directoryOptions.map(option => [option.key, draft[option.key]])),
  };
}

const dirty = computed(() => Object.entries(patchForMode()).some(([key, value]) => JSON.stringify(value) !== JSON.stringify(savedSettings.value[key as keyof SettingsSummary])));
const navigationDirty = computed(() => dirty.value || saving.value || autoSavePending.value);
watch(navigationDirty, value => emit("dirtyChanged", value), { immediate: true, flush: "sync" });
watch(dirty, value => { if (!value && !saving.value && saveFailed.value) { saveFailed.value = false; messageIsError.value = false; message.value = "已恢复为当前保存的设置"; } });
watch(draft, () => { if (dirty.value && !messageIsError.value) message.value = ""; });
onBeforeUnmount(() => emit("dirtyChanged", false));
watch(blockingOperation, value => emit("busyChanged", value), { flush: "sync" });
onBeforeUnmount(() => emit("busyChanged", false));

function updateSaved(settings: SettingsSummary, submitted: SettingsPatch, submittedApplied = true) {
  for (const key of Object.keys(settings) as Array<keyof SettingsSummary>) {
    const before = savedSettings.value[key];
    const fieldWasSubmitted = Object.prototype.hasOwnProperty.call(submitted, key);
    const submittedValue = submitted[key as keyof SettingsPatch];
    const unchanged = (!fieldWasSubmitted || submittedApplied) && JSON.stringify(draft[key]) === JSON.stringify(fieldWasSubmitted ? submittedValue : before);
    const value = cloneSetting(settings[key]);
    if (!fieldWasSubmitted && !unchanged && JSON.stringify(before) !== JSON.stringify(value) && JSON.stringify(draft[key]) !== JSON.stringify(value)) {
      saveFailed.value = true; messageIsError.value = true;
      message.value = "设置已在其他窗口更改，当前修改仍保留；确认后可保存你的修改。";
    }
    Object.assign(savedSettings.value, { [key]: value });
    if (unchanged) Object.assign(draft, { [key]: cloneSetting(value) });
  }
}
function changedPatch(): SettingsPatch {
  const current = patchForMode();
  const changed = Object.fromEntries(Object.entries(current).filter(([key, value]) =>
    key !== editingDirectory.value && JSON.stringify(value) !== JSON.stringify(savedSettings.value[key as keyof SettingsSummary]))) as SettingsPatch;
  return includeRoamUnitFields(changed, current);
}
function scheduleSave() {
  window.clearTimeout(saveTimer);
  autoSavePending.value = false;
  if (disposed || flushing || saveFailed.value || restoring.value || saving.value || dataBusy.value || choosingDirectory.value || previewBusy.value || !Object.keys(changedPatch()).length) return;
  autoSavePending.value = true;
  saveTimer = window.setTimeout(() => { autoSavePending.value = false; void startSave(); }, 550);
}
function startSave(): Promise<void> {
  if (activeSave) return activeSave;
  activeSave = save().finally(() => { activeSave = null; });
  return activeSave;
}
async function save() {
  if (restoring.value || saving.value || dataBusy.value || choosingDirectory.value || previewBusy.value) return;
  const patch = changedPatch();
  if (!Object.keys(patch).length) return;
  const expected = Object.fromEntries(Object.keys(patch).map(key => [key, cloneSetting(savedSettings.value[key as keyof SettingsSummary])])) as SettingsPatch;
  saving.value = true;
  writingPatch = patch;
  message.value = "";
  messageIsError.value = false;
  try {
    await stopPreview();
    const result = await runtimeApi.updateSettings(patch, expected);
    updateSaved(result, patch);
    if (!saveFailed.value) message.value = "设置已自动保存";
    emit("saved");
  } catch (reason) {
    // 应用窗口状态可能在写盘后失败；回读真实设置后再说明结果。
    try {
      const summary = await runtimeApi.getRuntimeSummary();
      const written = Object.entries(patch).every(([key, value]) => JSON.stringify(summary.settings[key as keyof SettingsSummary]) === JSON.stringify(value));
      updateSaved(summary.settings, patch, written);
      if (!written) saveFailed.value = true;
      message.value = written ? "设置已保存，但窗口状态未能同步，请检查窗口显示。" : toUserFacingError(reason, "设置未能保存，修改仍保留，请重试。");
      messageIsError.value = true;
      emit("saved");
    } catch {
      saveFailed.value = true; messageIsError.value = true;
      message.value = "暂时无法确认保存状态，修改仍保留，请重试。";
    }
  } finally {
    writingPatch = null;
    saving.value = false;
    if (!saveFailed.value) scheduleSave();
  }
}
function retrySave() { if (busy.value || flushing) return; saveFailed.value = false; messageIsError.value = false; void startSave(); }
async function restoreSaved() {
  if (busy.value || flushing) return;
  window.clearTimeout(saveTimer); autoSavePending.value = false;
  restoring.value = true;
  try {
    await stopPreview();
    const summary = await runtimeApi.getRuntimeSummary();
    if (disposed) return;
    for (const key of Object.keys(patchForMode()) as Array<keyof SettingsSummary>) {
      Object.assign(savedSettings.value, { [key]: cloneSetting(summary.settings[key]) });
      Object.assign(draft, { [key]: cloneSetting(summary.settings[key]) });
    }
    editingDirectory.value = null;
    saveFailed.value = false; messageIsError.value = false;
    message.value = "已还原本次修改，使用当前已保存的设置。";
    emit("saved");
    await nextTick();
  } catch (reason) {
    saveFailed.value = true; messageIsError.value = true;
    message.value = toUserFacingError(reason, "暂时无法读取已保存的设置，当前修改仍保留，请重试还原。");
  } finally { restoring.value = false; }
}
async function flushPending(): Promise<boolean> {
  if (restoring.value || dataBusy.value || choosingDirectory.value || previewBusy.value || saveFailed.value) return false;
  flushing = true;
  window.clearTimeout(saveTimer); autoSavePending.value = false; editingDirectory.value = null;
  try {
    if (activeSave) await activeSave;
    while (!disposed && !saveFailed.value && dirty.value && Object.keys(changedPatch()).length) await startSave();
    return !dirty.value && !saveFailed.value;
  } finally { flushing = false; if (!saveFailed.value && dirty.value) scheduleSave(); }
}
watch(() => JSON.stringify(patchForMode()), scheduleSave);
watch([dataBusy, choosingDirectory, previewBusy, editingDirectory], scheduleSave);
watch([saving, autoSavePending, dirty, message, messageIsError, saveFailed], () => {
  const kind = messageIsError.value || saveFailed.value ? "error" : saving.value || autoSavePending.value ? "saving" : dirty.value ? "dirty" : "saved";
  emit("statusChanged", { kind, message: message.value || (kind === "saving" ? "正在自动保存…" : kind === "dirty" ? "修改尚未保存" : "更改自动保存") });
}, { immediate: true, flush: "post" });
</script>

<template>
  <form class="settings-form page-flow appearance-stitch settings-v4" :class="{ 'appearance-v4': mode === 'appearance', 'settings-continuous': continuous }" :data-settings-mode="mode" :aria-busy="navigationBusy" @submit.prevent="retrySave">
    <div class="settings-fields" :inert="restoring">
    <template v-if="mode === 'behavior'">
      <section class="content-section">
        <header class="section-heading"><h2>节奏预设</h2><button v-if="continuous" class="settings-defaults-button" type="button" aria-label="恢复陪伴行为默认设置" :disabled="busy" @click="openDefaults('behavior')"><RotateCcw :size="14" aria-hidden="true" />恢复默认</button><span v-else>{{ selectedBehaviorPreset ? `当前：${selectedBehaviorPreset.label}预设` : '当前：自定义' }}</span></header>
        <p class="settings-helper">选择预设将同步调整动作速度、拖动反馈、惯性与说话间隔，并自动保存。</p>
        <div class="behavior-presets" role="group" aria-label="节奏预设"><button v-for="preset in behaviorPresets" :key="preset.id" type="button" :disabled="busy" :aria-pressed="selectedBehaviorPreset?.id === preset.id" :class="{ active: selectedBehaviorPreset?.id === preset.id }" @click="applyBehaviorPreset(preset)">{{ preset.label }}</button></div>
      </section>
      <section class="content-section">
        <header class="section-heading"><h2>主动陪伴</h2><span>安排主动说话与互动后的静默时间</span></header>
        <label class="switch-row"><span><strong>主动说话</strong><small>空闲时偶尔弹出陪伴短句，关闭后仍可主动聊天和互动</small></span><input v-model="draft.talk_enabled" type="checkbox" role="switch" /></label>
        <fieldset class="settings-control-group" :disabled="!draft.talk_enabled">
          <SettingsSlider v-model="draft.talk_interval" label="说话间隔" aria-label="主动说话间隔" help="主动说话之间的最短间隔" :display="formatDuration(draft.talk_interval)" :min="15" :max="3600" :step="5" min-label="15秒" max-label="60分" />
          <SettingsSlider v-model="draft.talk_after_interaction_delay" label="互动后静默" help="点击或拖动后暂时不主动说话" :display="formatDuration(draft.talk_after_interaction_delay)" :min="0" :max="120" :step="0.1" min-label="0秒" max-label="120秒" />
        </fieldset>
      </section>
      <section class="content-section">
        <header class="section-heading"><h2>动作与拖动</h2><span>拖动位置始终跟随鼠标</span></header>
        <div class="settings-control-group">
          <SettingsSlider v-model="draft.idle_action_interval" label="空闲动作切换" aria-label="空闲动作间隔" help="空闲时切换可用动作的时间周期" :display="formatDuration(draft.idle_action_interval)" :min="3" :max="1200" :step="1" min-label="3秒" max-label="20分" />
          <SettingsSlider v-model="draft.animation_speed" label="动画播放速度" aria-label="动作速度" help="调整桌宠动作的播放节奏" :display="draft.animation_speed.toFixed(2) + '×'" :min="0.2" :max="3" :step="0.05" />
          <SettingsSlider v-model="draft.drag_sensitivity" label="拖动灵敏度" help="调整拖动动作与释放时的反馈" :display="draft.drag_sensitivity.toFixed(2)" :min="0.2" :max="2" :step="0.05" />
          <SettingsSlider v-model="draft.inertia" label="释放惯性" aria-label="移动惯性" help="松开鼠标后的滑行动量" :display="draft.inertia.toFixed(2)" :min="0" :max="1" :step="0.01" />
        </div>
      </section>
    </template>

    <template v-else-if="mode === 'patrol'">
      <div v-if="draft.roam_units_notice" class="s-feedback" :role="draft.roam_distance_unit === 'unknown' ? 'alert' : 'status'">
        <p>{{ draft.roam_units_notice }}</p>
        <template v-if="draft.roam_distance_unit === 'unknown'"><button class="s-button" type="button" @click="Object.assign(draft, { roam_speed: 115, roam_distance: 0.55, roam_distance_unit: 'screen_fraction', roam_units_version: 2, roam_units_notice: '已选择 Tk 默认值：115 像素/秒、55% 屏幕宽度，保存后生效。' })">选择 Tk 默认速度与距离</button></template>
      </div>
      <section class="content-section">
        <header class="section-heading"><h2>活动节奏</h2><button v-if="continuous" class="settings-defaults-button" type="button" aria-label="恢复桌面巡游默认设置" :disabled="busy" @click="openDefaults('patrol')"><RotateCcw :size="14" aria-hidden="true" />恢复默认</button><span v-else>保存时重新安排巡游</span></header>
        <label class="switch-row"><span><strong>允许自动巡游</strong><small>保存后停止旧巡游并按新规则重排，拖动时立即停止</small></span><input v-model="draft.roam_enabled" type="checkbox" role="switch" /></label>
        <fieldset v-if="draft.roam_distance_unit !== 'unknown'" class="settings-control-group">
          <SettingsSlider v-model="draft.roam_interval" label="巡游间隔" help="两次巡游之间的等待时间" :display="formatDuration(draft.roam_interval)" :min="3" :max="600" :step="1" min-label="3秒" max-label="10分" />
          <SettingsSlider v-model="draft.roam_speed" label="移动速度" aria-label="巡游速度" help="自动巡游与手动巡游均使用此速度" :display="Math.round(draft.roam_speed) + ' 像素/秒'" :min="45" :max="1400" :step="1" min-label="45" max-label="1400" />
          <SettingsSlider v-model="draft.roam_distance" label="单次距离" aria-label="单次巡游距离" :help="draft.roam_distance_unit === 'px' ? '保留旧配置的像素距离' : '按当前屏幕工作区宽度计算'" :display="draft.roam_distance_unit === 'px' ? Math.round(draft.roam_distance) + ' 像素' : Math.round(draft.roam_distance * 100) + '% 屏宽'" :min="draft.roam_distance_unit === 'px' ? 30 : 0.2" :max="draft.roam_distance_unit === 'px' ? 1200 : 0.95" :step="draft.roam_distance_unit === 'px' ? 10 : 0.01" :min-label="draft.roam_distance_unit === 'px' ? '30 像素' : '20%'" :max-label="draft.roam_distance_unit === 'px' ? '1200 像素' : '95%'" />
        </fieldset>
      </section>
      <section class="content-section">
        <header class="section-heading"><h2>活动范围</h2><span>按显示器分别约束活动区域</span></header>
        <fieldset class="settings-control-group" :disabled="draft.roam_distance_unit === 'unknown'">
          <label class="switch-row"><span><strong>允许走到屏幕中央</strong><small>{{ draft.primary_monitor_edge_only ? '主屏沿边规则已开启；主屏仍沿边活动，关闭下方限制后可进入中央' : '未单独限制的显示器使用此设置' }}</small></span><input v-model="draft.roam_allow_center" type="checkbox" role="switch" /></label>
          <label class="switch-row"><span><strong>主屏只沿边缘活动</strong><small>开启后主屏不进入中央，副屏使用各自规则</small></span><input v-model="draft.primary_monitor_edge_only" type="checkbox" role="switch" /></label>
          <template v-if="advanced">
            <label class="switch-row"><span><strong>始终限制在当前显示器</strong><small>优先于跨屏选项，只在桌宠当前所在屏幕活动</small></span><input v-model="draft.roam_current_monitor_only" type="checkbox" role="switch" /></label>
            <label class="switch-row"><span><strong>允许跨显示器巡游</strong><small>{{ draft.roam_current_monitor_only ? '已限制当前显示器，跨屏选择暂不生效；原选择保留' : '关闭后留在桌宠当前所在屏幕，手动拖动仍可跨屏' }}</small></span><input v-model="draft.multi_monitor_roam" type="checkbox" role="switch" :disabled="draft.roam_current_monitor_only" /></label>
            <label class="switch-row"><span><strong>副屏允许完整区域活动</strong><small>{{ draft.multi_monitor_roam ? '副屏使用完整区域；限制当前屏不改变该屏的区域规则' : '多屏策略关闭，副屏沿用通用中央设置；原选择保留' }}</small></span><input v-model="draft.secondary_monitor_full_roam" type="checkbox" role="switch" :disabled="!draft.multi_monitor_roam" /></label>
          </template>
        </fieldset>
        <p class="settings-helper">巡游规则用于自动巡游和“巡游一下”；手动拖动可跨屏，左右跑动和追蝴蝶留在当前屏。</p>
        <p v-if="!advanced" class="settings-helper">在“通用”中打开“显示高级设置”，可调整多屏与沿边规则。</p>
      </section>
    </template>

    <template v-else-if="mode === 'appearance'">
      <template v-for="sectionId in appearanceSectionOrder" :key="sectionId">
      <section v-if="sectionId === 'settings-theme'" id="settings-theme" class="appearance-fold" aria-labelledby="appearance-theme-heading">
        <header class="appearance-section-heading"><h2 id="appearance-theme-heading">界面配色</h2><button class="settings-defaults-button" type="button" aria-label="恢复界面配色默认设置" :disabled="busy" @click="openDefaults('theme')"><RotateCcw :size="14" aria-hidden="true" />恢复默认</button></header>
        <div class="appearance-fold-content">
        <p class="settings-helper">按环境光线选择配色，更改后自动保存。</p>
        <div class="theme-picker">
          <button v-for="theme in themes" :key="theme.id" type="button" :aria-label="theme.label" :aria-pressed="draft.panel_theme === theme.id" :class="[`theme-${theme.id}`, { active: draft.panel_theme === theme.id }]" @click="draft.panel_theme = theme.id">
            <i aria-hidden="true" /><span><strong>{{ theme.label }}</strong><Check v-if="draft.panel_theme === theme.id" :size="16" /></span>
          </button>
        </div>
        </div>
      </section>
      <section v-else-if="sectionId === 'settings-navigation'" id="settings-navigation" class="content-section">
        <header class="section-heading"><h2>导航位置</h2><button class="settings-defaults-button" type="button" aria-label="恢复导航位置默认设置" :disabled="busy" @click="openDefaults('navigation')"><RotateCcw :size="14" aria-hidden="true" />恢复默认</button></header>
        <p class="settings-helper">选择菜单在窗口中的位置，更改后自动保存。</p>
        <div class="v4-navigation-picker" role="group" aria-label="导航位置"><button v-for="option in navigationOptions" :key="option.id" type="button" :disabled="busy" :aria-pressed="draft.panel_navigation === option.id" :class="{ active: draft.panel_navigation === option.id }" @click="draft.panel_navigation = option.id"><component :is="option.icon" class="navigation-layout-icon" :size="28" aria-hidden="true" /><strong>{{ option.label }}</strong><span>{{ option.help }}</span><Check v-if="draft.panel_navigation === option.id" class="navigation-layout-selected" :size="16" aria-hidden="true" /></button></div>
      </section>
      <section v-else-if="sectionId === 'settings-font'" id="settings-font" class="content-section panel-typography" aria-labelledby="panel-typography-heading">
        <header class="section-heading"><h2 id="panel-typography-heading">字体与字号</h2><button class="settings-defaults-button" type="button" aria-label="恢复字体与字号默认设置" :disabled="busy" @click="openDefaults('typography')"><RotateCcw :size="14" aria-hidden="true" />恢复默认</button></header>
        <p class="settings-helper">普通窗口和弹窗中的文字统一跟随此设置。</p>
        <div class="panel-custom-field"><span class="field-label" id="panel-font-label">界面字体</span><AppSelect id="panel-font-select" v-model="draft.panel_font" variant="stitch" label="界面字体" :options="[{ id: 'default', label: '思源黑体（内置开源）' }, { id: 'system', label: 'Windows 系统字体' }, { id: 'serif', label: '衬线宋体' }]" /></div>
        <SettingsSlider v-model="draft.panel_font_scale" label="界面字号缩放" aria-label="界面字号" help="调整窗口和弹窗文字，不改变桌宠大小；可使用方向键微调。" :display="Math.round(draft.panel_font_scale * 100) + '%'" :min="0.8" :max="1.4" :step="0.05" min-label="80%" max-label="140%" />
      </section>
      <section v-else-if="sectionId === 'settings-corners'" id="settings-corners" class="content-section panel-corners" aria-labelledby="panel-corners-heading">
        <header class="section-heading"><h2 id="panel-corners-heading">界面圆角</h2><button class="settings-defaults-button" type="button" aria-label="恢复界面圆角默认设置" :disabled="busy" @click="openDefaults('corners')"><RotateCcw :size="14" aria-hidden="true" />恢复默认</button></header>
        <p class="settings-helper">普通窗口、弹窗与控件统一调整；头像、开关和气泡造型保持原有形状。</p>
        <div class="panel-corner-options" role="group" aria-label="容器圆角预设"><button v-for="corner in [{ value: -1, label: '跟随原样' }, { value: 0, label: '直角' }, { value: 8, label: '小圆角' }, { value: 12, label: '12 像素' }, { value: 18, label: '大圆角' }]" :key="corner.value" type="button" :class="{ active: draft.panel_corner === corner.value }" :aria-pressed="draft.panel_corner === corner.value" @click="draft.panel_corner = corner.value">{{ corner.label }}</button></div>
        <SettingsSlider v-model="draft.panel_corner" label="自定义圆角" aria-label="容器圆角数值" :display="draft.panel_corner < 0 ? '跟随原样' : draft.panel_corner + ' px'" :min="-1" :max="32" :step="1" min-label="跟随原样" max-label="32 px" />
      </section>
      <section v-else-if="sectionId === 'settings-borders'" id="settings-borders" class="content-section panel-borders" aria-labelledby="panel-borders-heading">
        <header class="section-heading"><h2 id="panel-borders-heading">界面边框</h2><button class="settings-defaults-button" type="button" aria-label="恢复界面边框默认设置" :disabled="busy" @click="openDefaults('borders')"><RotateCcw :size="14" aria-hidden="true" />恢复默认</button></header>
        <p class="settings-helper">普通窗口、弹窗和选项容器统一调整；输入框、选中状态与键盘焦点保持清晰。</p>
        <div class="panel-border-options" role="group" aria-label="容器边框样式">
          <button v-for="border in borderOptions" :key="border.id" type="button" :class="{ active: draft.panel_border === border.id }" :aria-pressed="draft.panel_border === border.id" @click="draft.panel_border = border.id">
            <span class="panel-border-option-title">{{ border.label }}<Check v-if="draft.panel_border === border.id" :size="16" aria-hidden="true" /></span>
            <small>{{ border.help }}</small><i class="panel-border-sample" :data-border="border.id" aria-hidden="true"><i /><i /></i>
          </button>
        </div>
      </section>
      <section v-else-if="sectionId === 'settings-background'" id="settings-background" class="content-section panel-background-settings" aria-labelledby="panel-background-heading">
        <header class="section-heading"><h2 id="panel-background-heading">工作台背景</h2><button class="settings-defaults-button" type="button" aria-label="恢复背景清晰度默认设置" :disabled="busy" @click="openDefaults('background')"><RotateCcw :size="14" aria-hidden="true" />恢复默认</button></header>
        <div class="panel-background-preview"><img v-if="panelBackgroundPreview" :src="panelBackgroundPreview" alt="当前选择的工作台背景预览" /><span v-else>尚未选择背景图片</span></div>
        <div class="panel-background-actions"><button class="s-button" type="button" :disabled="busy" @click="choosePanelBackground">选择图片</button><button class="s-button" type="button" :disabled="busy || !draft.panel_background" @click="removePanelBackground">移除背景</button></div>
        <SettingsSlider v-model="draft.panel_background_opacity" label="背景清晰度" aria-label="工作台背景清晰度" help="0% 隐藏背景，100% 显示原图。" :display="Math.round(draft.panel_background_opacity * 100) + '%'" :min="0" :max="1" :step="0.01" min-label="0%" max-label="100%" />
        <p class="settings-helper">图片完整显示，空余区域沿用主题底色。支持 PNG、JPG、WebP，不超过 15 MB；选择时保存本地副本，原图不变。</p>
      </section>
      <section v-else-if="sectionId === 'settings-pet-size'" id="settings-pet-size" class="appearance-fold" aria-labelledby="appearance-size-heading">
        <header class="appearance-section-heading"><h2 id="appearance-size-heading">桌宠尺寸与透明度</h2><button class="settings-defaults-button" type="button" aria-label="恢复桌宠尺寸与透明度默认设置" :disabled="busy" @click="openDefaults('pet-size')"><RotateCcw :size="14" aria-hidden="true" />恢复默认</button></header>
        <div class="appearance-fold-content">
        <div class="range-grid">
          <SettingsSlider v-model="draft.scale" label="桌宠大小" help="在桌面占用的相对缩放" :display="Math.round(draft.scale * 100) + '%'" :min="0.2" :max="1.5" :step="0.02" min-label="20%" max-label="150%" />
          <SettingsSlider v-model="draft.opacity" label="桌宠透明度" help="实时调整桌宠形象的不透明度" :display="Math.round(draft.opacity * 100) + '%'" :min="0.2" :max="1" :step="0.02" min-label="20%" max-label="100%" />
        </div>
        </div>
      </section>
      <section v-else-if="sectionId === 'settings-bubble'" id="settings-bubble" class="content-section">
        <header class="section-heading"><h2>气泡外观</h2><button class="settings-defaults-button" type="button" aria-label="恢复气泡外观默认设置" :disabled="busy" @click="openDefaults('bubble')"><RotateCcw :size="14" aria-hidden="true" />恢复默认</button></header>
        <p class="settings-helper">调整桌面提示、闲聊与提醒的气泡造型、配色和停留时间。</p>
        <div class="bubble-style-picker" role="group" aria-label="选择气泡造型（9种可选）">
          <button v-for="style in bubbleStyles" :key="style.id" type="button" :disabled="busy" :aria-pressed="draft.bubble_style === style.id" @click="draft.bubble_style = style.id"><i class="bubble-style-symbol" :data-style="style.id" aria-hidden="true" /><span>{{ style.label }}</span><Check v-if="draft.bubble_style === style.id" :size="16" /></button>
        </div>
        <div class="bubble-palette-heading"><strong>预设配色</strong><span>{{ activePalette?.label ?? '自定义' }}</span></div>
        <div class="bubble-palette-picker" role="group" aria-label="气泡预设配色"><button v-for="palette in bubblePalettes" :key="palette.id" type="button" :disabled="busy" :aria-label="palette.label" :aria-pressed="activePalette?.id === palette.id" @click="applyPalette(palette)"><i :style="{ background: palette.fill, borderColor: palette.outline, color: palette.text }" aria-hidden="true">字</i><span>{{ palette.label }}</span></button></div>
        <div class="bubble-colors"><button v-for="option in colorOptions" :key="option.key" class="button ghost" type="button" :disabled="busy" :aria-label="`编辑${option.label}颜色`" @click="editColor(option)"><i :style="{ background: draft[option.key] }" aria-hidden="true" /><span>{{ option.label }}色</span><code>{{ draft[option.key] }}</code></button></div>
        <SettingsSlider v-model="draft.bubble_duration" label="气泡停留" aria-label="气泡停留时长" help="显示后自动收起" :display="draft.bubble_duration.toFixed(1) + '秒'" :min="1.5" :max="20" :step="0.5" min-label="1.5秒" max-label="20秒" />
        <div class="bubble-design-preview" aria-label="气泡样式预览"><div class="bubble-preview-copy" :data-style="draft.bubble_style" :style="bubblePreviewStyle">我在这里，慢慢来就好。</div><span>文字每 28 毫秒逐字显示；减少动态效果时直接显示整句。</span>
          <button class="button ghost" type="button" :disabled="busy" @click="togglePreview"><Square v-if="previewToken" :size="16" /><Play v-else :size="16" />{{ previewToken ? '停止桌面预览' : previewBusy ? '正在预览…' : '在桌宠旁预览' }}</button>
        </div>
      </section>
      </template>
    </template>

    <template v-else-if="mode === 'security'">
      <section class="content-section">
        <header class="section-heading"><h2>AI 使用</h2><span>选择是否使用当前文本服务</span></header>
        <label class="switch-row"><span><strong>允许 AI 对话</strong><small>聊天和已开启的 AI 记忆整理会调用当前文本服务，支持本机或在线服务</small></span><input v-model="draft.ai_enabled" type="checkbox" role="switch" /></label>
        <label class="switch-row"><span><strong>AI 失败时使用本地陪伴</strong><small>使用内置规则回复，不会把失败请求重复发送给其他服务</small></span><input v-model="draft.ai_fallback_enabled" type="checkbox" role="switch" /></label>
        <div v-if="notes?.length" class="security-facts"><p v-for="note in notes" :key="note"><Check :size="16" /><span>{{ note }}</span></p></div>
      </section>
      <DataManagementPanel class="content-section settings-backup-section" @busy-changed="dataBusy = $event" />
      <p class="settings-helper settings-data-note">备份与恢复独立执行；本页其他修改会自动保存。</p>
    </template>

    <template v-else>
      <section class="content-section">
        <header class="section-heading"><h2>窗口行为</h2><button v-if="continuous" class="settings-defaults-button" type="button" aria-label="恢复通用设置默认值" :disabled="busy" @click="openDefaults('settings')"><RotateCcw :size="14" aria-hidden="true" />恢复默认</button><span v-else>桌宠在桌面上的呈现方式</span></header>
        <label class="switch-row"><span><strong>主控制台置顶</strong><small>主面板显示在其他普通窗口上方</small></span><input v-model="draft.panel_pinned" type="checkbox" role="switch" /></label>
        <label class="switch-row"><span><strong>桌宠始终置顶</strong><small>保持在普通应用窗口上方</small></span><input v-model="draft.always_on_top" type="checkbox" role="switch" /></label>
        <label class="switch-row"><span><strong>限制在屏幕可见范围</strong><small>拖动和巡游都不会把桌宠留在屏幕外</small></span><input v-model="draft.keep_on_screen" type="checkbox" role="switch" /></label>
        <label class="switch-row"><span><strong>跨屏保持相同大小</strong><small>开启后保持相同像素大小，关闭后跟随显示器缩放</small></span><input v-model="draft.lock_size_across_monitors" type="checkbox" role="switch" /></label>
      </section>
      <section class="content-section">
        <header class="section-heading"><h2>操作偏好</h2><span>按需展开更多选项</span></header>
        <label class="switch-row"><span><strong>显示高级设置</strong><small>在“桌面巡游”中展示多屏与沿边规则</small></span><input v-model="draft.panel_advanced" type="checkbox" role="switch" /></label>
      </section>
      <section class="content-section">
        <header class="section-heading"><h2>默认文件目录</h2><span>留空时自动使用默认位置</span></header>
        <div v-for="option in directoryOptions" :key="option.key" class="settings-directory-row"><label :for="`directory-${option.kind}`">{{ option.label }}</label><div><input :id="`directory-${option.kind}`" v-model="draft[option.key]" :aria-label="option.label" placeholder="自动选择默认位置" :disabled="busy" spellcheck="false" @focus="editingDirectory = option.key" @blur="editingDirectory = null; scheduleSave()" /><button class="button ghost" type="button" :disabled="busy" :aria-label="`选择${option.label}`" @click="chooseDirectory(option)"><FolderOpen :size="16" />选择</button></div><small>{{ option.help }}</small></div>
      </section>
    </template>

    </div>
    <footer v-show="!continuous || saveFailed || messageIsError" ref="feedback" class="sticky-form-actions settings-recovery-footer" tabindex="-1"><span :class="{ 'message-error': messageIsError }" :role="messageIsError ? 'alert' : 'status'">{{ message || (saving || autoSavePending ? '正在自动保存…' : dirty ? '修改尚未保存' : '设置已自动保存') }}</span><div v-if="saveFailed" class="settings-recovery-actions"><button v-if="dirty" class="button ghost" type="button" :disabled="busy" @click="retrySave">保存我的修改并重试</button><button class="button ghost" type="button" :disabled="busy" @click="restoreSaved">{{ restoring ? '正在读取…' : '还原本次修改' }}</button></div></footer>
    <ModalDialog v-if="defaultsOption" :title="`恢复${defaultsOption.label}默认设置？`" description="确认后自动保存，请核对下面的恢复范围。" :busy="busy" @close="defaultsScope = null"><p>{{ defaultsOption.description }}</p><p>其他设置、宠物资料与已保存的图片会保留。</p><template #footer><button class="button ghost" type="button" :disabled="busy" @click="defaultsScope = null">取消</button><button class="button primary" type="button" :disabled="busy" @click="restoreDefaults">恢复默认</button></template></ModalDialog>
    <ModalDialog v-if="editingColor" :title="`调整${editingColor.label}颜色`" description="输入六位颜色码，确认后应用到外观草稿。" @close="editingColor = null"><div ref="colorEditor"><ColorField v-model="colorDraft" :label="editingColor.label" /></div><template #footer><button class="button ghost" type="button" @click="editingColor = null">取消</button><button class="button primary" type="button" @click="applyCustomColor">应用颜色</button></template></ModalDialog>
  </form>
</template>
