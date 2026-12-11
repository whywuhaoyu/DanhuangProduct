<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AlertCircle, ExternalLink, Image, MessageSquare, PlugZap, RefreshCw, Star, Trash2, UserRound, Wallet, X } from "@lucide/vue";
import AppSelect from "../../components/AppSelect.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import PetRoleDialog from "./PetRoleDialog.vue";
import { runtimeApi } from "../../api/runtime";
import type { PetSummary } from "../../types/runtime";
import { aiToolsApi, type AiResource, type AiToolsStatus, type ModelProbeResult, type ProviderModelsResult, type QuotaResult } from "../../api/aiTools";
import { generationApi, type GenerationPreferences, type GenerationStatus } from "../../api/generation";
import { aiConfigAutosave, type ProviderFields, type CompanionFields } from "../../api/aiConfigAutosave";
import { ollamaSetup, type LocalOllamaStatus } from "../../api/ollamaSetup";
import { toUserFacingError } from "../../composables/userError";
import type { ProviderSummary } from "../../types/runtime";
import "./secondary-workspaces.css";
import "./settings-v4.css";
import "./ai-workspace.css";

type AiTab = "text" | "image" | "free";
type ApiFormat = "chat_completions" | "responses";
type CloudCapability = "text_plan" | "text_to_image" | "reference_edit";
const props = withDefaults(defineProps<{ initialTab?: AiTab; tab?: AiTab; hideTabs?: boolean; continuous?: boolean; sectionOrder?: string[]; onboarding?: boolean }>(), { initialTab: "text", hideTabs: false, continuous: false, onboarding: false });
const emit = defineEmits<{ dirtyChanged: [dirty: boolean]; busyChanged: [busy: boolean]; modalOpenChanged: [open: boolean]; changed: []; 'update:tab': [tab: AiTab]; sectionRequested: [section: AiTab]; usageSettingsRequested: []; chatRequested: []; startMaker: [] }>();
const cloudCapabilityLabels: Record<CloudCapability, string> = {
  text_plan: "文字规划", text_to_image: "文生图", reference_edit: "参考图编辑",
};
const imageCapabilities = ["text_to_image", "reference_edit"] as const;
const cloudProbeResults = reactive<Partial<Record<CloudCapability, { success: boolean; message: string; unconfirmed?: boolean }>>>({});
const pendingCloudProbe = ref<{ kind: CloudCapability; fingerprint: string; reviewed: boolean; retryUnconfirmed: boolean } | null>(null);
const activeCloudProbe = ref<CloudCapability | null>(null);
const sectionTabs: AiTab[] = ["text", "image", "free"];
const orderedSections = computed(() => {
  const requested = props.continuous ? props.sectionOrder ?? [] : [];
  const ordered = requested.map(id => sectionTabs.find(section => id === `settings-ai-${section}`)).filter((section): section is AiTab => Boolean(section));
  return [...new Set([...ordered, ...sectionTabs])];
});
const formId = `ai-config-${crypto.randomUUID()}`;
const fieldId = (name: string) => `${formId}-${name}`;
const tab = ref<AiTab>(props.tab ?? props.initialTab);
const providers = ref<ProviderSummary[]>([]);
const selectedId = ref("");
const baseUrl = ref("");
const apiFormat = ref<ApiFormat>("chat_completions");
const model = ref("");
const apiKey = ref("");
const enabled = ref(true);
const clearSavedKey = ref(false);
const baseline = ref<{ baseUrl: string; apiFormat: ApiFormat; model: string; enabled: boolean } | null>(null);
const discovered = ref<ProviderModelsResult | null>(null);
const pendingProvider = ref<ProviderSummary | null>(null);
const confirmClearKey = ref(false);
const confirmClearImageKey = ref(false);
const confirmDefaults = ref<"text" | "image" | null>(null);
const tools = ref<AiToolsStatus | null>(null);
const aiDialogueEnabled = ref<boolean | null>(null);
const togglingAiDialogue = ref(false);
const autoTalk = ref(false);
const fallback = ref(true);

async function toggleAiDialogue(event: Event) {
  const checked = (event.target as HTMLInputElement).checked;
  if (togglingAiDialogue.value) return;
  togglingAiDialogue.value = true;
  const previous = aiDialogueEnabled.value;
  aiDialogueEnabled.value = checked;
  try {
    await runtimeApi.updateSettings({ ai_enabled: checked });
    messageKind.value = "success";
    message.value = checked ? "已开启 AI 对话，现在可以和桌宠聊天了。" : "已关闭 AI 对话，将仅使用内置陪伴。";
    emit("changed");
  } catch (reason) {
    aiDialogueEnabled.value = previous;
    reportError(reason, "AI 对话开关没有保存，请重试。");
  } finally {
    togglingAiDialogue.value = false;
  }
}
const quota = ref<QuotaResult | null>(null);
const probe = ref<ModelProbeResult | null>(null);
const roleOpen = ref(false);
const roleDirty = ref(false);
const roleBusy = ref(false);
const pendingImageResource = ref<AiResource | null>(null);
const childModalOpen = computed(() => Boolean(roleOpen.value || pendingProvider.value || pendingImageResource.value || confirmClearKey.value || confirmClearImageKey.value || confirmDefaults.value || pendingCloudProbe.value));
const roleTarget = ref<PetSummary | null>(null);
const rolePet = ref<PetSummary | null>(null);
const resources = ref<AiResource[]>([]);
const resourceFilter = ref<"all" | "text" | "image" | "local">("all");
const image = ref<GenerationPreferences>({ provider: "local", local_url: "http://127.0.0.1:8188", local_model: "", cloud_model: "", cloud_reference_model: "" });
const imageBaseline = ref("");
const imageKey = ref("");
const imageHasKey = ref(false);
const imageStatus = ref<GenerationStatus | null>(null);
const ollamaStatus = ref<LocalOllamaStatus | null>(null);
const message = ref("");
const messageKind = ref<"success" | "error">("success");
const loading = ref(true);
const imageLoading = ref(true);
const resourcesLoading = ref(true);
const resourcesError = ref(false);
const toolsLoading = ref(true);
const toolsError = ref(false);
const activity = ref("");
const aiCenter = ref<HTMLElement | null>(null);
const autoSaving = ref(false);
const autoPending = ref(false);
const autoError = ref("");
const credentialConflict = ref<"text" | "image" | null>(null);
const editingField = ref(false);
let autoTimer = 0;
let autoWork: Promise<void> | null = null;
let disposed = false;
let providersRequest = false;
let imageRequest = false;
let resourcesRequest = false;
let toolsRequest = false;
let toolsRevision = 0;
let modelRevision = 0;
let unlisten: (() => void) | null = null;
let unlistenGeneration: (() => void) | null = null;
let initialLoad: Promise<unknown> = Promise.resolve();
const busy = computed(() => Boolean(activity.value) || roleBusy.value);
const selectedProvider = computed(() => providers.value.find(provider => provider.id === selectedId.value) ?? null);
const preferencesDirty = computed(() => Boolean(tools.value) && (autoTalk.value !== tools.value?.auto_talk_use_ai || fallback.value !== tools.value?.fallback_enabled));
const providerDirty = computed(() => Boolean(baseline.value) && (baseUrl.value !== baseline.value?.baseUrl || apiFormat.value !== baseline.value?.apiFormat || model.value !== baseline.value?.model || enabled.value !== baseline.value?.enabled));
const secretTextDirty = computed(() => Boolean(apiKey.value.trim()) || clearSavedKey.value);
const serviceDirty = computed(() => providerDirty.value || secretTextDirty.value);
const textDirty = computed(() => serviceDirty.value || preferencesDirty.value);
const imageConfigDirty = computed(() => Boolean(imageBaseline.value) && JSON.stringify(image.value) !== imageBaseline.value);
const imageDirty = computed(() => imageConfigDirty.value || Boolean(imageKey.value.trim()));
const dirty = computed(() => textDirty.value || imageDirty.value || roleDirty.value || autoPending.value || autoSaving.value);
const toolsBlocked = computed(() => busy.value || textDirty.value || !tools.value || tools.value.provider_id !== selectedId.value);
const keyless = computed(() => {
  try {
    const url = new URL(baseUrl.value), parts = url.hostname.split(".");
    const loopback = ["localhost", "[::1]"].includes(url.hostname) || (parts.length === 4 && parts[0] === "127" && parts.every(part => /^\d+$/.test(part) && Number(part) <= 255));
    return selectedId.value === "ollama" && url.protocol === "http:" && !url.username && !url.password && !url.search && !url.hash && loopback;
  } catch { return false; }
});
const canActivate = computed(() => enabled.value && Boolean(baseUrl.value.trim() && model.value.trim()) && (keyless.value || Boolean(apiKey.value.trim()) || Boolean(selectedProvider.value?.key_configured && !clearSavedKey.value)));
const modelOptions = computed(() => {
  const options = new Map<string, string>((selectedProvider.value?.models ?? []).map(id => [id, selectedId.value === "ollama" ? id + " · 未核实是否已安装" : id]));
  for (const option of discovered.value?.models ?? []) options.set(option.id, option.id + " · " + option.cost_label);
  if (selectedId.value === "ollama" && usesDefaultOllama.value) for (const id of ollamaStatus.value?.models ?? []) options.set(id, id + " · 已安装");
  return [...options].map(([id, label]) => ({ id, label }));
});
const usesDefaultOllama = computed(() => {
  try { const url = new URL(baseUrl.value); return url.protocol === "http:" && ["127.0.0.1", "localhost"].includes(url.hostname) && url.port === "11434" && url.pathname.replace(/\/+$/, "") === "/v1" && !url.username && !url.password && !url.search && !url.hash; }
  catch { return false; }
});
const filteredResources = computed(() => resources.value.filter(resource => resourceFilter.value === "all" || (resourceFilter.value === "local" ? resource.category === "本机算力" : resource.scope === resourceFilter.value)));
const currentText = computed(() => providers.value.find(provider => provider.active));
const textProbeConfigured = computed(() => Boolean(currentText.value?.enabled && currentText.value.model && currentText.value.base_url && (currentText.value.key_configured || currentText.value.id === "ollama")));
const isCloudImageProvider = computed(() => image.value.provider !== "local");
const canStartByokMaker = computed(() => !busy.value && !autoSaving.value && !autoPending.value && !autoError.value
  && !credentialConflict.value && !serviceDirty.value && !imageDirty.value && textProbeConfigured.value
  && (image.value.provider === "local"
    ? Boolean(image.value.local_model.trim() || image.value.custom_workflow_json?.trim())
    : imageHasKey.value && Boolean(image.value.cloud_model.trim() || image.value.cloud_reference_model.trim())));
function probeFingerprint(kind: CloudCapability) {
  if (kind === "text_plan") {
    const service = currentText.value;
    return JSON.stringify([service?.id, service?.base_url, service?.api_format, service?.model, service?.enabled, service?.key_configured]);
  }
  return JSON.stringify([image.value.provider, imageHasKey.value, kind === "text_to_image" ? image.value.cloud_model : image.value.cloud_reference_model]);
}
function probeAvailable(kind: CloudCapability) {
  if (!isTauri() || busy.value || autoSaving.value || autoPending.value || Boolean(autoError.value) || Boolean(credentialConflict.value)) return false;
  if (kind === "text_plan") return textProbeConfigured.value && !serviceDirty.value;
  return isCloudImageProvider.value && imageHasKey.value && !imageDirty.value
    && Boolean((kind === "text_to_image" ? image.value.cloud_model : image.value.cloud_reference_model || image.value.cloud_model).trim());
}
function requestCloudProbe(kind: CloudCapability) {
  if (probeAvailable(kind)) pendingCloudProbe.value = {
    kind,
    fingerprint: probeFingerprint(kind),
    reviewed: true,
    retryUnconfirmed: cloudProbeResults[kind]?.unconfirmed === true,
  };
}
function cloudProbeText(kind: CloudCapability) {
  if (activeCloudProbe.value === kind) return "正在验证…";
  const result = cloudProbeResults[kind];
  if (result) return `${result.success ? "已通过" : "未通过"} · ${result.message}`;
  if (kind === "text_plan") return textProbeConfigured.value
    ? "尚未验证" : "请先配置并启用任意文字 AI 服务。";
  if (!imageHasKey.value) return "请先保存云端图像服务访问令牌。";
  const model = kind === "text_to_image" ? image.value.cloud_model : image.value.cloud_reference_model || image.value.cloud_model;
  if (!model.trim()) return `请先填写${cloudCapabilityLabels[kind]}模型。`;
  return "尚未验证";
}
const probeConfirmation = computed(() => {
  const pending = pendingCloudProbe.value;
  let textDestination = "已保存的服务";
  try { textDestination = new URL(currentText.value?.base_url ?? "").origin; } catch { /* 未配置时按钮不会打开此对话框。 */ }
  const explanation = pending?.kind === "text_plan"
    ? `向 ${textDestination} 的 ${currentText.value?.model ?? "已保存模型"} 发送一条合成测试提示，检查能否返回制作计划。请求可能消耗你的账户额度。`
    : pending?.kind === "reference_edit"
      ? "向魔搭发送程序自带的测试图和一条编辑提示，检查指定编辑模型。不会发送你的照片、宠物资料或对话。请求可能消耗你的账户额度。"
      : "向魔搭发送一条测试提示，检查指定模型能否返回图片。不会发送照片或宠物资料。请求可能消耗你的账户额度。";
  return pending?.retryUnconfirmed
    ? "请先在魔搭核对上次任务和用量。确认后将重新提交一次测试，可能再次消耗额度。" + explanation
    : explanation;
});
async function confirmCloudProbe() {
  const pending = pendingCloudProbe.value;
  if (!pending || busy.value) return;
  const { kind, fingerprint } = pending;
  if (!probeAvailable(kind) || fingerprint !== probeFingerprint(kind)) {
    pendingCloudProbe.value = null;
    cloudProbeResults[kind] = { success: false, message: "配置已变化，请保存后重新确认测试。" };
    return;
  }
  if (!pending.reviewed) {
    pendingCloudProbe.value = { ...pending, reviewed: true };
    return;
  }
  pendingCloudProbe.value = null;
  activeCloudProbe.value = kind;
  delete cloudProbeResults[kind];
  try {
    await perform(`正在验证${cloudCapabilityLabels[kind]}…`, async () => {
      try {
        const result = pending.retryUnconfirmed
          ? await generationApi.probeCloudCapability(kind, true)
          : await generationApi.probeCloudCapability(kind);
        if (!disposed && fingerprint === probeFingerprint(kind)) cloudProbeResults[kind] = { success: true, message: result.message };
      } catch (reason) {
        if (!disposed && fingerprint === probeFingerprint(kind)) {
          const unconfirmed = typeof reason === "object" && reason !== null && "code" in reason && reason.code === "cloud_submit_unconfirmed";
          cloudProbeResults[kind] = {
            success: false,
            unconfirmed,
            message: feedbackText(reason, `${cloudCapabilityLabels[kind]}没有验证通过，请核对模型权限和额度。`),
          };
        }
      }
    });
  } finally {
    activeCloudProbe.value = null;
  }
}
for (const kind of ["text_plan", ...imageCapabilities] as const) {
  watch(() => probeFingerprint(kind), () => { delete cloudProbeResults[kind]; });
}
const textCredentialNotice = computed(() => secretTextDirty.value
  ? (clearSavedKey.value ? "清除密钥的修改尚未保存，请点击“保存密钥”。" : "新密钥尚未保存，请点击“保存密钥”。") : "");
const imageCredentialNotice = computed(() => imageKey.value.trim() ? "新令牌尚未保存，请点击“保存令牌”。" : "");
const credentialNotice = computed(() => props.continuous
  ? (textCredentialNotice.value || imageCredentialNotice.value ? "密钥或令牌尚未保存，请在对应设置中确认保存。" : "")
  : tab.value === "text" ? textCredentialNotice.value : tab.value === "image" ? imageCredentialNotice.value : "");
const feedbackIsError = computed(() => Boolean(autoError.value || (!activity.value && messageKind.value === "error" && message.value)));
const visibleFeedback = computed(() => autoError.value || activity.value || (messageKind.value === "error" ? message.value : "") || credentialNotice.value || message.value);
const footerText = computed(() => autoError.value || activity.value || (messageKind.value === "error" ? message.value : "") || credentialNotice.value || (autoSaving.value || autoPending.value ? "正在自动保存…" : "") || message.value || (tab.value === "free" ? "免费额度与模型权限以各平台最新官方说明为准" : tab.value === "image" && !imageBaseline.value ? (imageLoading.value ? "正在读取图像配置" : "图像配置尚未读取") : tab.value === "text" && !baseline.value ? (loading.value ? "正在读取文本服务配置" : "文本服务配置尚未读取") : (tab.value === "image" ? imageDirty.value : textDirty.value) ? "有未保存修改" : "当前配置已保存在本机"));
function feedbackText(reason: unknown, fallbackText: string) {
  const raw = toUserFacingError(reason, fallbackText);
  if ((apiKey.value.trim() && raw.includes(apiKey.value.trim())) || (imageKey.value.trim() && raw.includes(imageKey.value.trim())) || /https?:\/\//i.test(raw)) return fallbackText;
  if (/HTTP\s*400/i.test(raw)) return "服务没有接受请求。请确认模型名称和接口格式与服务一致后重试。";
  if (/HTTP\s*(401|403)/i.test(raw)) return "服务拒绝访问。请检查密钥及模型使用权限。";
  if (/HTTP\s*404/i.test(raw)) return "没有找到服务或模型。请核对服务地址、接口格式和模型名称。";
  if (/HTTP\s*429/i.test(raw)) return "请求过于频繁或账户额度不足，请稍后重试并核对服务方额度。";
  if (/HTTP\s*5\d\d/i.test(raw)) return "服务暂时不可用，请稍后重试。";
  if (/连接失败|无法连接|连接超时|请求超时/i.test(raw)) return "暂时无法连接服务。请检查服务是否运行，以及地址和网络是否正确。";
  return raw;
}
function reportError(reason: unknown, fallbackText: string) { messageKind.value = "error"; message.value = feedbackText(reason, fallbackText); }
const hasAutomaticChanges = () => providerDirty.value || preferencesDirty.value || imageConfigDirty.value;
function scheduleAutomaticSave() {
  window.clearTimeout(autoTimer); autoPending.value = false;
  if (disposed || autoError.value || autoSaving.value || busy.value || editingField.value || !hasAutomaticChanges()) return;
  autoPending.value = true;
  autoTimer = window.setTimeout(() => { autoPending.value = false; void startAutomaticSave(); }, 650);
}
function startAutomaticSave(): Promise<void> {
  if (autoWork) return autoWork;
  autoWork = saveAutomaticChanges().finally(() => { autoWork = null; });
  return autoWork;
}
async function saveAutomaticChanges() {
  if (disposed || autoError.value || autoSaving.value || busy.value) return;
  autoSaving.value = true;
  try {
    while (!disposed && !autoError.value && hasAutomaticChanges() && !editingField.value) {
      if (providerDirty.value && baseline.value && selectedId.value) {
        const id = selectedId.value, saved = { ...baseline.value };
        const snapshot = { baseUrl: baseUrl.value, apiFormat: apiFormat.value, model: model.value, enabled: enabled.value };
        const patch: ProviderFields = {}, expected: ProviderFields = {};
        if (snapshot.baseUrl !== saved.baseUrl) { patch.base_url = snapshot.baseUrl; expected.base_url = saved.baseUrl; }
        if (snapshot.apiFormat !== saved.apiFormat) { patch.api_format = snapshot.apiFormat; expected.api_format = saved.apiFormat; }
        if (snapshot.model !== saved.model) { patch.model = snapshot.model; expected.model = saved.model; }
        if (snapshot.enabled !== saved.enabled) { patch.enabled = snapshot.enabled; expected.enabled = saved.enabled; }
        const result = await aiConfigAutosave.provider(id, patch, expected);
        if (disposed || selectedId.value !== id) return;
        providers.value = result;
        const current = result.find(item => item.id === id);
        if (!current) throw new Error("保存后无法读取当前服务，请重试。");
        if (baseUrl.value === snapshot.baseUrl && (patch.base_url !== undefined || snapshot.baseUrl === saved.baseUrl)) baseUrl.value = current.base_url;
        if (apiFormat.value === snapshot.apiFormat && (patch.api_format !== undefined || snapshot.apiFormat === saved.apiFormat)) apiFormat.value = current.api_format === "responses" ? "responses" : "chat_completions";
        if (model.value === snapshot.model && (patch.model !== undefined || snapshot.model === saved.model)) model.value = current.model;
        if (enabled.value === snapshot.enabled && (patch.enabled !== undefined || snapshot.enabled === saved.enabled)) enabled.value = current.enabled;
        baseline.value = { baseUrl: current.base_url, apiFormat: current.api_format === "responses" ? "responses" : "chat_completions", model: current.model, enabled: current.enabled };
        emit("changed");
      } else if (preferencesDirty.value && tools.value) {
        const original = { auto: tools.value.auto_talk_use_ai, fallback: tools.value.fallback_enabled, id: tools.value.provider_id };
        const snapshot = { auto: autoTalk.value, fallback: fallback.value };
        const patch: CompanionFields = {}, expected: CompanionFields = {};
        if (snapshot.auto !== original.auto) { patch.auto_talk_use_ai = snapshot.auto; expected.auto_talk_use_ai = original.auto; }
        if (snapshot.fallback !== original.fallback) { patch.fallback_enabled = snapshot.fallback; expected.fallback_enabled = original.fallback; }
        const result = await aiConfigAutosave.companion(original.id, patch, expected);
        if (disposed || tools.value?.provider_id !== original.id) return;
        if (autoTalk.value === snapshot.auto) autoTalk.value = result.auto_talk_use_ai;
        if (fallback.value === snapshot.fallback) fallback.value = result.fallback_enabled;
        tools.value = { ...tools.value, auto_talk_use_ai: result.auto_talk_use_ai, fallback_enabled: result.fallback_enabled };
        emit("changed");
      } else if (imageConfigDirty.value && imageBaseline.value) {
        const saved = JSON.parse(imageBaseline.value) as GenerationPreferences;
        const snapshot = { ...image.value }, patch: Partial<GenerationPreferences> = {}, expected: Partial<GenerationPreferences> = {};
        for (const key of ["provider", "local_url", "local_model", "cloud_model", "cloud_reference_model"] as const) {
          if (snapshot[key] !== saved[key]) { Object.assign(patch, { [key]: snapshot[key] }); Object.assign(expected, { [key]: saved[key] }); }
        }
        const result = await aiConfigAutosave.image(patch, expected);
        if (disposed) return;
        const merged = { ...image.value };
        for (const key of ["provider", "local_url", "local_model", "cloud_model", "cloud_reference_model"] as const) {
          if (image.value[key] === snapshot[key] && (patch[key] !== undefined || snapshot[key] === saved[key])) Object.assign(merged, { [key]: result.preferences[key] });
        }
        image.value = merged; imageBaseline.value = JSON.stringify(result.preferences); imageHasKey.value = result.has_key;
        emit("changed");
      } else break;
    }
    if (!disposed && !autoError.value && !hasAutomaticChanges()) { messageKind.value = "success"; message.value = "配置已自动保存；当前服务没有自动切换。"; }
  } catch (reason) {
    if (!disposed) { autoError.value = feedbackText(reason, "自动保存未完成，修改仍保留，请重试。"); messageKind.value = "error"; }
  } finally { autoSaving.value = false; if (!autoError.value) scheduleAutomaticSave(); }
}
async function flushAutomatic(): Promise<boolean> {
  window.clearTimeout(autoTimer); autoPending.value = false; editingField.value = false;
  if (autoError.value) return false;
  if (autoWork) await autoWork;
  while (!disposed && !autoError.value && !busy.value && !editingField.value && hasAutomaticChanges()) {
    const before = JSON.stringify([baseUrl.value, apiFormat.value, model.value, enabled.value, autoTalk.value, fallback.value, image.value, baseline.value, tools.value?.auto_talk_use_ai, tools.value?.fallback_enabled, imageBaseline.value]);
    await startAutomaticSave();
    const after = JSON.stringify([baseUrl.value, apiFormat.value, model.value, enabled.value, autoTalk.value, fallback.value, image.value, baseline.value, tools.value?.auto_talk_use_ai, tools.value?.fallback_enabled, imageBaseline.value]);
    if (before === after && hasAutomaticChanges()) break;
  }
  return !autoError.value && !hasAutomaticChanges() && !autoSaving.value;
}
async function flushPending(): Promise<boolean> {
  return await flushAutomatic() && !secretTextDirty.value && !imageKey.value.trim() && !roleDirty.value;
}
defineExpose({ flushPending, whenReady: () => initialLoad });
function isTextField(element: Element | null): boolean {
  return element instanceof HTMLTextAreaElement || (element instanceof HTMLInputElement && !["checkbox", "radio", "range", "button", "submit"].includes(element.type));
}
function fieldFocused(event: FocusEvent) { if (event.target instanceof Element && isTextField(event.target)) editingField.value = true; }
function fieldBlurred(event: FocusEvent) {
  if (!(event.target instanceof Element) || !isTextField(event.target)) return;
  window.setTimeout(() => {
    const current = document.activeElement;
    editingField.value = Boolean(aiCenter.value?.contains(current) && isTextField(current));
    if (!editingField.value) scheduleAutomaticSave();
  }, 0);
}
async function retryAutomaticSave() {
  if (busy.value || autoSaving.value) return;
  if (credentialConflict.value) { autoError.value = "配置在其他窗口发生变化，请先放弃未保存的凭据并重新核对配置。"; return; }
  try {
    // 用户明确选择重试后，保留本地修改并以最新配置为新基线；未修改字段跟随最新值。
    if (baseline.value && selectedId.value && providerDirty.value) {
      const old = { ...baseline.value }, latest = await runtimeApi.listProviders();
      const current = latest.find(item => item.id === selectedId.value);
      if (!current) throw new Error("没有找到这个 AI 服务，请重新读取。");
      if (secretTextDirty.value && (current.base_url !== old.baseUrl || current.api_format !== old.apiFormat || current.model !== old.model || current.enabled !== old.enabled)) {
        credentialConflict.value = "text"; autoError.value = "服务配置已在其他窗口更改；请放弃本次修改并重新核对地址。"; return;
      }
      if (baseUrl.value === old.baseUrl) baseUrl.value = current.base_url;
      if (apiFormat.value === old.apiFormat) apiFormat.value = current.api_format === "responses" ? "responses" : "chat_completions";
      if (model.value === old.model) model.value = current.model;
      if (enabled.value === old.enabled) enabled.value = current.enabled;
      baseline.value = { baseUrl: current.base_url, apiFormat: current.api_format === "responses" ? "responses" : "chat_completions", model: current.model, enabled: current.enabled };
      providers.value = latest;
    }
    if (preferencesDirty.value && tools.value) {
      const old = { ...tools.value }, latest = await aiToolsApi.status();
      if (latest.provider_id !== old.provider_id) throw new Error("当前服务已变化，请先确认使用的服务。");
      if (autoTalk.value === old.auto_talk_use_ai) autoTalk.value = latest.auto_talk_use_ai;
      if (fallback.value === old.fallback_enabled) fallback.value = latest.fallback_enabled;
      tools.value = latest;
    }
    if (imageConfigDirty.value && imageBaseline.value) {
      const old = JSON.parse(imageBaseline.value) as GenerationPreferences, latest = await generationApi.settings();
      if (imageKey.value.trim() && JSON.stringify(latest.preferences) !== imageBaseline.value) {
        credentialConflict.value = "image"; autoError.value = "图像配置已在其他窗口更改；请放弃本次修改并重新核对服务。"; return;
      }
      const merged = { ...image.value };
      for (const key of ["provider", "local_url", "local_model", "cloud_model", "cloud_reference_model"] as const) {
        if (image.value[key] === old[key]) Object.assign(merged, { [key]: latest.preferences[key] });
      }
      image.value = merged; imageBaseline.value = JSON.stringify(latest.preferences); imageHasKey.value = latest.has_key;
    }
    autoError.value = ""; message.value = ""; editingField.value = false;
    await startAutomaticSave();
  } catch (reason) { autoError.value = feedbackText(reason, "无法重新读取配置，当前修改仍保留。"); }
}
function applyPreferences() { autoTalk.value = tools.value?.auto_talk_use_ai ?? false; fallback.value = tools.value?.fallback_enabled ?? true; }
function statusLabel(provider: ProviderSummary) {
  if (!provider.enabled) return "已停用";
  if (provider.active) return "当前使用";
  return provider.base_url && provider.model && provider.key_configured ? "已配置" : "未配置";
}
async function perform(label: string, operation: () => Promise<void>) {
  if (busy.value || credentialConflict.value) return;
  if ((autoWork || autoPending.value || hasAutomaticChanges()) && !await flushAutomatic()) return;
  activity.value = label; message.value = ""; messageKind.value = "success";
  try { await operation(); } catch (reason) { if (!disposed) reportError(reason, "操作没有完成，请保留当前配置后重试。"); }
  finally { activity.value = ""; }
}
async function refreshTools() {
  const revision = ++toolsRevision;
  const [next, runtime] = await Promise.all([aiToolsApi.status(), runtimeApi.getRuntimeSummary()]);
  if (disposed || revision !== toolsRevision) return;
  aiDialogueEnabled.value = runtime.settings.ai_enabled;
  const keepPreferences = preferencesDirty.value;
  const previous = tools.value;
  if (tools.value?.provider_id !== next.provider_id || tools.value?.model !== next.model) { quota.value = null; probe.value = null; }
  // 本地有草稿时保留旧基线；CAS 必须能发现尚未送达 UI 的跨窗口修改。
  if (keepPreferences && previous && previous.provider_id !== next.provider_id) {
    autoError.value = "当前服务已在其他窗口切换，陪伴设置草稿仍保留，请先核对当前服务。";
    tools.value = previous;
  } else tools.value = keepPreferences && previous
    ? { ...next, auto_talk_use_ai: previous.auto_talk_use_ai, fallback_enabled: previous.fallback_enabled } : next;
  rolePet.value = runtime.current_pet?.id === next.pet_id ? runtime.current_pet : null;
  if (!keepPreferences) applyPreferences();
}
function applyProvider(provider: ProviderSummary) {
  selectedId.value = provider.id; baseUrl.value = provider.base_url; model.value = provider.model;
  apiFormat.value = provider.api_format === "responses" ? "responses" : "chat_completions";
  enabled.value = provider.enabled; apiKey.value = ""; clearSavedKey.value = false;
  baseline.value = { baseUrl: baseUrl.value, apiFormat: apiFormat.value, model: model.value, enabled: enabled.value };
  discovered.value = null; modelRevision += 1; quota.value = null; probe.value = null; applyPreferences(); message.value = "";
}
async function requestProvider(provider: ProviderSummary) {
  if (busy.value || provider.id === selectedId.value) return;
  if ((providerDirty.value || preferencesDirty.value || autoPending.value || autoSaving.value || imageConfigDirty.value) && !await flushAutomatic()) return;
  if (textDirty.value) pendingProvider.value = provider; else applyProvider(provider);
}
function selectProvider(id: string) { const provider = providers.value.find(item => item.id === id); if (provider) void requestProvider(provider); }
function requestSection(section: AiTab) {
  if (props.continuous) emit("sectionRequested", section);
  else tab.value = section;
}
function selectTab(id: string) { if (!busy.value && (id === "text" || id === "image" || id === "free")) requestSection(id); }
function selectResourceFilter(id: string) { if (id === "all" || id === "text" || id === "image" || id === "local") resourceFilter.value = id; }
function discardAndSwitch() {
  const next = pendingProvider.value; pendingProvider.value = null;
  if (next) { applyProvider(next); messageKind.value = "success"; message.value = "已选择服务；模型沿用该服务的已保存配置，请核对模型价格和账户限制。"; }
}
async function loadImage() {
  const settings = await generationApi.settings();
  if (disposed) return;
  image.value = { ...settings.preferences }; imageBaseline.value = JSON.stringify(settings.preferences);
  imageHasKey.value = settings.has_key; imageKey.value = ""; imageStatus.value = null;
}
async function refreshProviders() {
  if (providersRequest || disposed) return;
  providersRequest = true;
  loading.value = true; message.value = "";
  try {
    const next = await runtimeApi.listProviders();
    if (disposed) return;
    providers.value = next;
    const selected = providers.value.find(provider => provider.id === selectedId.value) ?? providers.value.find(provider => provider.active) ?? providers.value[0];
    if (selected) applyProvider(selected);
  } catch (reason) { if (!disposed) reportError(reason, "暂时无法读取服务配置，请重新读取。"); }
  finally { providersRequest = false; if (!disposed) loading.value = false; }
}
async function refreshImage() {
  // 只加载尚未取得基线的配置，避免重读覆盖用户草稿。
  if (imageRequest || imageBaseline.value || disposed) return;
  imageRequest = true;
  imageLoading.value = true;
  try { await loadImage(); }
  catch (reason) { if (!disposed) reportError(reason, "暂时无法读取图像配置，请重新读取。"); }
  finally { imageRequest = false; if (!disposed) imageLoading.value = false; }
}
async function refreshExternalProviders() {
  if (busy.value || autoSaving.value || !baseline.value || (providerDirty.value && !secretTextDirty.value) || (editingField.value && !secretTextDirty.value)) return;
  const id = selectedId.value;
  try {
    const next = await runtimeApi.listProviders();
    if (disposed || id !== selectedId.value || autoSaving.value || !baseline.value) return;
    const current = next.find(item => item.id === id); if (!current) return;
    if (secretTextDirty.value && (current.base_url !== baseline.value.baseUrl || current.api_format !== baseline.value.apiFormat || current.model !== baseline.value.model || current.enabled !== baseline.value.enabled)) {
      credentialConflict.value = "text"; autoError.value = "服务配置已在其他窗口更改；未保存的密钥仍保留，请放弃本次修改并重新核对地址。"; return;
    }
    if (providerDirty.value || editingField.value) return;
    providers.value = next;
    baseUrl.value = current.base_url; apiFormat.value = current.api_format === "responses" ? "responses" : "chat_completions";
    model.value = current.model; enabled.value = current.enabled;
    baseline.value = { baseUrl: baseUrl.value, apiFormat: apiFormat.value, model: model.value, enabled: enabled.value };
  } catch { /* 后台刷新失败不覆盖已显示的配置。 */ }
}
async function refreshExternalImage() {
  if (busy.value || autoSaving.value || !imageBaseline.value || (imageConfigDirty.value && !imageKey.value.trim()) || (editingField.value && !imageKey.value.trim())) return;
  try {
    const next = await generationApi.settings();
    if (disposed || autoSaving.value || !imageBaseline.value) return;
    if (imageKey.value.trim() && JSON.stringify(next.preferences) !== imageBaseline.value) {
      credentialConflict.value = "image"; autoError.value = "图像服务配置已在其他窗口更改；未保存的令牌仍保留，请放弃本次修改并重新核对服务。"; return;
    }
    if (imageConfigDirty.value || editingField.value) return;
    image.value = { ...next.preferences }; imageBaseline.value = JSON.stringify(next.preferences); imageHasKey.value = next.has_key;
  } catch { /* 后台刷新失败不覆盖已有草稿。 */ }
}
async function refreshResources() {
  if (resourcesRequest || disposed) return;
  resourcesRequest = true;
  resourcesLoading.value = true; resourcesError.value = false;
  try { const result = await aiToolsApi.resources(); if (!disposed) resources.value = result; }
  catch { if (!disposed) resourcesError.value = true; }
  finally { resourcesRequest = false; if (!disposed) resourcesLoading.value = false; }
}
async function loadTools() {
  if (toolsRequest || disposed) return;
  toolsRequest = true;
  toolsLoading.value = true; toolsError.value = false;
  try { await refreshTools(); }
  catch { if (!disposed) toolsError.value = true; }
  finally { toolsRequest = false; if (!disposed) toolsLoading.value = false; }
}
async function saveText(makeActive = false) {
  if (!selectedProvider.value || credentialConflict.value || (makeActive && !canActivate.value)) return;
  return perform(makeActive ? "正在保存并切换当前服务…" : "正在保存文本配置…", async () => {
    try {
      if (!baseline.value) throw new Error("请先读取并核对服务配置。");
      if (selectedId.value === currentText.value?.id || makeActive) delete cloudProbeResults.text_plan;
      const expected = { base_url: baseline.value.baseUrl, api_format: baseline.value.apiFormat, model: baseline.value.model, enabled: baseline.value.enabled };
      providers.value = await aiConfigAutosave.commitProvider(selectedId.value, expected, apiKey.value.trim() || undefined, clearSavedKey.value && !apiKey.value.trim(), makeActive);
      const saved = providers.value.find(provider => provider.id === selectedId.value); if (saved) applyProvider(saved);
      await refreshTools();
      messageKind.value = "success"; message.value = makeActive ? "已设为当前文本服务。" : "密钥状态已更新；当前服务没有切换。";
    } catch (reason) {
      if (/其他窗口更改/.test(toUserFacingError(reason, ""))) { credentialConflict.value = "text"; autoError.value = "服务配置已在其他窗口更改；请放弃本次修改并重新核对地址。"; return; }
      throw new Error("密钥或服务状态可能已部分更新，请重新读取并核对后重试。" + feedbackText(reason, ""));
    } finally { emit("changed"); }
  });
}
function restoreText() { if (!busy.value && !autoSaving.value && selectedProvider.value) { const conflicted = credentialConflict.value === "text"; credentialConflict.value = null; autoError.value = ""; applyProvider(selectedProvider.value); messageKind.value = "success"; message.value = "已还原文本配置草稿。"; if (conflicted) void refreshProviders(); else scheduleAutomaticSave(); } }
async function fetchModels() {
  if (!selectedId.value) return;
  const revision = ++modelRevision;
  const providerId = selectedId.value;
  return perform("正在获取可用模型…", async () => {
    const result = await aiToolsApi.models({ provider_id: providerId, api_format: apiFormat.value, base_url: baseUrl.value, api_key: apiKey.value.trim() || undefined, clear_saved_key: clearSavedKey.value });
    if (disposed || revision !== modelRevision || providerId !== selectedId.value) return;
    discovered.value = result; message.value = "已获取" + result.models.length + "个模型；没有自动选择、保存或切换。";
  });
}
function testDraft() {
  if (!selectedId.value) return;
  return perform("正在检查当前文本草稿…", async () => {
    const result = await runtimeApi.testProviderDraft({ provider_id: selectedId.value, api_format: apiFormat.value, base_url: baseUrl.value, model: model.value, api_key: apiKey.value.trim() || undefined, clear_saved_key: clearSavedKey.value });
    if (!disposed) { messageKind.value = result.success ? "success" : "error"; message.value = result.success ? result.message : feedbackText(result.message, "连接没有完成，请检查设置后重试。"); }
  });
}
function checkOllama() {
  return perform("正在检查本机 Ollama…", async () => {
    const status = await ollamaSetup.check();
    if (disposed || selectedId.value !== "ollama") return;
    ollamaStatus.value = status;
    messageKind.value = status.connected ? "success" : "error";
    message.value = status.message;
  });
}
function startOllama() {
  return perform("正在请求启动本机 Ollama…", async () => {
    const result = await ollamaSetup.start();
    if (disposed || selectedId.value !== "ollama") return;
    ollamaStatus.value = null;
    message.value = result;
  });
}
function useDefaultOllama() {
  baseUrl.value = "http://127.0.0.1:11434/v1";
  apiFormat.value = "chat_completions";
  messageKind.value = "success";
  message.value = "已填入本机默认地址，配置会自动保存；请核对模型，当前服务不会自动切换。";
}
function openRole() { if (tools.value?.pet_id && rolePet.value?.id === tools.value.pet_id) { roleTarget.value = { ...rolePet.value }; roleOpen.value = true; } }
async function roleSaved() {
  messageKind.value = "success"; message.value = "角色资料已保存。"; emit("changed");
  // 保存时 runtime-changed 可能因弹窗处于 busy 而被跳过，重新取得真实分类后才允许再次打开。
  rolePet.value = null;
  try { await refreshTools(); toolsError.value = false; }
  catch { if (!disposed) { messageKind.value = "error"; message.value = "角色资料已保存，但宠物资料刷新失败，请重新读取陪伴设置。"; toolsError.value = true; } }
}
function runTool(kind: "quota" | "probe" | "console") {
  if (toolsBlocked.value) return;
  const id = selectedId.value;
  return perform(kind === "quota" ? "正在查询当前余额…" : kind === "probe" ? "正在诊断当前模型…" : "正在打开官方平台…", async () => {
    if (kind === "quota") quota.value = await aiToolsApi.quota(id);
    if (kind === "probe") probe.value = await aiToolsApi.probe(id);
    if (kind === "console") await aiToolsApi.console(id);
  });
}
function markKeyForRemoval() { apiKey.value = ""; clearSavedKey.value = true; confirmClearKey.value = false; }
function clearImageKey() {
  return perform("正在清除本机图像令牌…", async () => {
    await generationApi.clearKey();
    imageHasKey.value = false; imageStatus.value = null; confirmClearImageKey.value = false;
    message.value = "已清除本机保存的魔搭令牌；输入框中的未保存内容没有改变。";
    emit("changed");
  });
}
function saveImage() {
  if (!imageBaseline.value || !imageKey.value.trim() || credentialConflict.value) return;
  return perform("正在保存图像配置…", async () => {
    try { await aiConfigAutosave.saveImageKey(imageKey.value.trim(), JSON.parse(imageBaseline.value) as GenerationPreferences); }
    catch (reason) {
      if (/其他窗口更改/.test(toUserFacingError(reason, ""))) { credentialConflict.value = "image"; autoError.value = "图像配置已在其他窗口更改；请放弃本次修改并重新核对服务。"; return; }
      throw reason;
    }
    imageKey.value = ""; imageHasKey.value = true;
    for (const kind of imageCapabilities) delete cloudProbeResults[kind];
    message.value = "图像服务令牌已保存；没有自动提交生图。"; emit("changed");
  });
}
function checkImage() {
  return perform(image.value.provider === "local" ? "正在检查本机图像服务…" : "正在读取图像凭据状态…", async () => {
    if (image.value.provider === "local") {
      imageStatus.value = await generationApi.status(image.value.local_url);
      if (!imageStatus.value.local_connected) throw new Error(imageStatus.value.message);
      message.value = imageStatus.value.message;
    } else {
      const result = await generationApi.settings(); imageHasKey.value = result.has_key;
      message.value = result.has_key ? "本机已保存魔搭令牌；模型权限和实际额度仍需到官方平台核实。" : "尚未保存魔搭令牌，请填写后保存。";
    }
  });
}
function restoreImage() { if (!busy.value && !autoSaving.value && imageBaseline.value) { const conflicted = credentialConflict.value === "image"; credentialConflict.value = null; autoError.value = ""; image.value = JSON.parse(imageBaseline.value); imageKey.value = ""; imageStatus.value = null; messageKind.value = "success"; message.value = "已还原图像配置草稿。"; if (conflicted) void refreshExternalImage(); else scheduleAutomaticSave(); } }
async function fillResource(resource: AiResource) {
  if (busy.value) return;
  if (resource.scope === "text") {
    const provider = providers.value.find(item => item.id === resource.provider_id);
    if (!provider) { messageKind.value = "error"; message.value = "没有找到对应的文本服务，请先检查服务目录。"; return; }
    requestSection("text");
    const waitingForConfirmation = provider.id !== selectedId.value && textDirty.value;
    await requestProvider(provider);
    if (!waitingForConfirmation) {
      messageKind.value = "success";
      message.value = "已选择服务；模型未自动更改。使用免费额度前，请手动选择免费模型并核对价格及账户限制。";
    }
  }
  else {
    requestSection("image");
    if (!imageBaseline.value || imageLoading.value) { messageKind.value = "error"; message.value = "请先读取图像配置，再选择生成方式。"; return; }
    const next = resource.provider_id === "local" ? "local" : "modelscope";
    if (image.value.provider !== next) { pendingImageResource.value = resource; return; }
    message.value = "当前已选择此图像服务；请核对模型与可用额度。";
  }
}
function confirmImageResource() {
  const resource = pendingImageResource.value; pendingImageResource.value = null;
  if (!resource) return;
  image.value.provider = resource.provider_id === "local" ? "local" : "modelscope";
  imageStatus.value = null;
  message.value = "已选择图像服务，配置将自动保存；制作前仍会确认发送范围及可能产生的费用。";
}
function restoreServiceDefaults() {
  const target = confirmDefaults.value; confirmDefaults.value = null;
  if (!target) return;
  return perform("正在读取默认配置…", async () => {
    if (target === "text") {
      const id = selectedId.value, preset = await aiConfigAutosave.providerDefaults(id);
      if (disposed || id !== selectedId.value) return;
      if (preset.base_url === undefined || (preset.api_format !== "responses" && preset.api_format !== "chat_completions") || preset.model === undefined || preset.enabled === undefined) throw new Error("当前服务没有完整默认配置。");
      baseUrl.value = preset.base_url; apiFormat.value = preset.api_format; model.value = preset.model; enabled.value = preset.enabled;
      message.value = "已恢复服务默认字段，将自动保存；密钥和当前服务选择不变。";
    } else {
      const preset = await aiConfigAutosave.imageDefaults();
      if (disposed) return;
      image.value = { ...preset }; imageStatus.value = null;
      message.value = "已恢复图像默认字段，将自动保存；系统中的令牌不变。";
    }
    messageKind.value = "success";
  });
}
function openResource(resource: AiResource, kind: "rules" | "account") { return perform("正在打开官方资料…", () => aiToolsApi.openResource(resource.id, kind)); }
watch(apiKey, value => { if (value.trim()) clearSavedKey.value = false; });
watch([apiKey, imageKey, clearSavedKey], () => { if (messageKind.value === "success") message.value = ""; }, { flush: "sync" });
watch([baseUrl, apiFormat, apiKey, clearSavedKey], () => { modelRevision += 1; discovered.value = null; });
watch(() => image.value.local_url, () => { imageStatus.value = null; });
watch(() => [baseUrl.value, apiFormat.value, model.value, enabled.value, autoTalk.value, fallback.value,
  image.value.provider, image.value.local_url, image.value.local_model, image.value.cloud_model, image.value.cloud_reference_model], scheduleAutomaticSave, { flush: "post" });
watch(busy, value => { if (!value) scheduleAutomaticSave(); });
watch(dirty, value => emit("dirtyChanged", value), { immediate: true, flush: "sync" });
watch(busy, value => emit("busyChanged", value), { immediate: true, flush: "sync" });
watch(childModalOpen, value => emit("modalOpenChanged", value), { immediate: true, flush: "sync" });
watch(() => props.tab, value => { if (!props.continuous && value && value !== tab.value) tab.value = value; });
watch(tab, value => { if (props.continuous) return; if (props.tab !== undefined && value !== props.tab) emit("update:tab", value); message.value = ""; messageKind.value = "success"; }, { flush: "sync" });
onMounted(async () => {
  const loads = initialLoad = Promise.all([refreshProviders(), loadTools(), refreshImage(), refreshResources()]);
  if (isTauri() && !disposed) {
    try {
      const stop = await listen("runtime-changed", () => { if (!busy.value) { void refreshTools().catch(() => {}); void refreshExternalProviders(); } });
      if (disposed) stop(); else unlisten = stop;
      const stopGeneration = await listen("generation-config-changed", () => { void refreshExternalImage(); });
      if (disposed) stopGeneration(); else unlistenGeneration = stopGeneration;
    } catch { /* 监听不可用时仍保留各项本机配置。 */ }
  }
  await loads;
});
onBeforeUnmount(() => { disposed = true; window.clearTimeout(autoTimer); unlisten?.(); unlistenGeneration?.(); apiKey.value = ""; imageKey.value = ""; emit("dirtyChanged", false); emit("busyChanged", false); emit("modalOpenChanged", false); });
</script>

<template>
  <div ref="aiCenter" class="provider-workspace settings-v4 ai-service-workspace ai-center" :class="{ 'is-continuous': continuous }" :aria-busy="busy || autoSaving" :inert="childModalOpen" @focusin="fieldFocused" @focusout="fieldBlurred">
    <nav v-if="!continuous && !hideTabs" class="ai-center-tabs" role="tablist" aria-label="AI配置分类">
      <button v-for="item in [{ id: 'text', label: '对话与提示词', icon: MessageSquare }, { id: 'image', label: '图像生成', icon: Image }, { id: 'free', label: '免费额度', icon: Star }]" :key="item.id" class="ai-center-tab" type="button" role="tab" :aria-selected="tab === item.id" :class="{ active: tab === item.id }" :disabled="busy" @click="selectTab(item.id)"><component :is="item.icon" :size="16" aria-hidden="true" />{{ item.label }}</button>
    </nav>
    <div v-if="visibleFeedback" class="ai-center-feedback" :class="{ 'is-error': feedbackIsError }" :role="feedbackIsError ? 'alert' : 'status'"><AlertCircle v-if="feedbackIsError" :size="16" aria-hidden="true" /><span>{{ visibleFeedback }}</span><button v-if="message && !activity && !autoError && !credentialNotice" type="button" aria-label="关闭提示" @click="message = ''"><X :size="16" /></button><div v-if="continuous && autoError" class="ai-feedback-actions"><button v-if="!credentialConflict" class="s-button" type="button" :disabled="busy || autoSaving" @click="retryAutomaticSave">用我的修改重试</button><button v-if="textDirty" class="s-button quiet" type="button" :disabled="busy" @click="requestSection('text')">查看文字配置修改</button><button v-if="imageDirty" class="s-button quiet" type="button" :disabled="busy" @click="requestSection('image')">查看图像配置修改</button></div></div>
    <div class="ai-center-scroll">
      <template v-for="section in orderedSections" :key="section">
      <section v-if="section === 'text' && (continuous || tab === 'text')" :id="continuous ? 'settings-ai-text' : undefined" class="ai-center-panel ai-text-section" :role="continuous ? 'region' : 'tabpanel'" aria-label="对话与提示词">
        <header v-if="continuous" class="ai-page-section-heading"><div><h2>文字模型</h2><p>配置聊天与提示词服务。普通字段自动保存，密钥需要单独确认。</p></div></header>
        <section class="ai-center-section ai-master-toggle" aria-label="AI 总开关">
          <label class="switch-row">
            <span>
              <strong>允许 AI 对话与提示词规划</strong>
              <small>{{ aiDialogueEnabled ? '已开启，聊天与宠灵工坊将调用当前文本服务（本机或在线）。' : '当前已关闭；聊天仅使用内置离线陪伴。' }}</small>
            </span>
            <input :checked="Boolean(aiDialogueEnabled)" :disabled="togglingAiDialogue || aiDialogueEnabled === null" type="checkbox" role="switch" @change="toggleAiDialogue" />
          </label>
        </section>
        <p v-if="loading" class="s-state" role="status">正在读取文本服务配置…</p>
        <div v-else-if="providers.length" class="ai-center-text-layout">
          <section class="ai-provider-picker" aria-label="文本服务选择">
            <div v-if="onboarding" class="ai-cloud-guide">
              <h3>用自己的密钥制作</h3>
              <p>选择并保存任意文字服务（如 DeepSeek、通义千问、OpenAI 或本机 Ollama）并设为当前，接着配置图像生成服务即可开始制作。</p>
              <div class="ai-cloud-actions"><button class="s-button" type="button" :disabled="busy" @click="requestSection('image')">前往图像设置</button></div>
            </div>
            <div class="ai-provider-picker-heading"><div><h3>正在编辑的服务</h3><p v-if="!continuous" class="ai-help">保存备用服务不会切换当前使用的服务。</p></div><div v-if="!continuous" class="ai-provider-current"><span>当前使用</span><strong>{{ currentText?.display_name || '未选择服务' }}</strong><small>{{ currentText?.model || '模型未填写' }}</small></div></div>
            <AppSelect variant="stitch" :model-value="selectedId" :options="providers.map(provider => ({ id: provider.id, label: provider.display_name + ' · ' + statusLabel(provider) }))" label="服务提供方" :disabled="busy" @update:model-value="selectProvider" />
            <p v-if="continuous" class="ai-provider-summary"><span>当前使用：</span><strong>{{ currentText?.display_name || '未选择服务' }}</strong><span>· {{ currentText?.model || '模型未填写' }}</span><small>备用配置自动保存，使用时请先设为当前。</small></p>
          </section>
          <fieldset class="ai-provider-editor" :disabled="busy">
            <section class="ai-center-section">
              <header class="ai-center-section-head"><div><h3>服务连接 · {{ selectedProvider?.display_name || '文本服务' }}</h3><p class="ai-help">检查连接会发送短请求，并可能消耗服务额度。</p></div><button class="s-button" type="button" @click="testDraft"><PlugZap :size="16" />检查连接</button></header>
              <div class="ai-fields-grid">
                <label class="ai-form-field" :for="fieldId('base')"><span>服务地址</span><input :id="fieldId('base')" v-model="baseUrl" aria-label="接口地址" autocomplete="url" inputmode="url" /></label>
                <div class="ai-form-field"><span>接口格式</span><AppSelect v-model="apiFormat" variant="stitch" label="接口格式" :options="[{ id: 'chat_completions', label: '兼容对话接口' }, { id: 'responses', label: '响应接口' }]" /></div>
                <div class="ai-form-field ai-field-wide"><span>指定模型</span><div class="ai-model-control"><AppSelect v-model="model" variant="stitch" editable label="模型" :options="modelOptions" placeholder="输入或获取可用模型" /><button class="s-button" type="button" @click="fetchModels"><RefreshCw :size="15" />获取可用模型</button></div><p class="ai-help">{{ discovered ? '仅官方免费标识或目录价格确认为零时标注免费，其余价格未核实。获取目录不会自动选择模型。' : selectedProvider?.recommendation || '费用及可用性请在官方平台核实。' }}</p></div>
                <div class="ai-form-field ai-field-wide"><label :for="fieldId('key')">接口密钥</label><div class="ai-key-row"><input :id="fieldId('key')" v-model="apiKey" aria-label="替换接口密钥" type="password" autocomplete="new-password" :disabled="keyless" :placeholder="keyless ? '本机Ollama无需密钥' : selectedProvider?.key_configured ? '留空保留已保存密钥' : '输入服务方密钥'" /><button v-if="continuous && secretTextDirty" class="s-button" type="button" :disabled="busy || loading || autoSaving || !!credentialConflict" @click="saveText(false)">保存密钥</button><button v-if="selectedProvider?.key_configured && !keyless && !clearSavedKey" class="s-button quiet" type="button" @click="confirmClearKey = true"><Trash2 :size="15" />清除</button></div><p v-if="continuous && textCredentialNotice" class="ai-credential-notice" role="status">{{ textCredentialNotice }}</p><p v-else class="ai-help">{{ keyless ? '真正的本机Ollama地址无需密钥，不读取旧系统密钥。' : clearSavedKey ? '保存后清除已保存密钥。' : selectedProvider?.key_configured ? '已保存到系统凭据库，不回显内容。' : '尚未配置密钥；填写后需要点击保存密钥。' }}</p></div>
                <p v-if="selectedProvider?.diagnostic_hint" class="ai-help ai-field-wide">{{ selectedProvider.diagnostic_hint }}</p>
              </div>
              <label class="switch-row"><span><strong>启用此服务</strong><small>保存后生效；保存备用服务不会切换当前服务。</small></span><input v-model="enabled" type="checkbox" role="switch" /></label>
              <p class="ai-help">获取模型只读取目录，不会自动选择、保存或切换模型。</p>
              <div v-if="continuous" class="ai-section-actions"><div class="ai-section-secondary"><button class="s-button quiet" type="button" :disabled="busy || autoSaving || !!autoError || textDirty || !baseline" @click="confirmDefaults = 'text'">恢复服务默认</button><button v-if="textDirty && (autoError || secretTextDirty)" class="s-button" type="button" :disabled="busy || autoSaving" @click="restoreText">{{ credentialConflict === 'text' ? '放弃修改并重新读取' : '还原修改' }}</button></div><button class="s-button primary" type="button" :disabled="busy || loading || autoSaving || !!autoError || !!credentialConflict || !canActivate || (selectedProvider?.active && !secretTextDirty)" @click="saveText(true)">设为当前</button></div>
            </section>
            <section class="ai-center-section ai-cloud-checks" aria-label="文字能力验证">
              <div class="ai-cloud-check">
                <div><h3>文字规划验证</h3><p class="ai-help">使用已保存的当前文字服务（{{ currentText?.display_name || '未选择' }}），检查返回的制作计划能否被宠灵工坊读取。</p></div>
                <button class="s-button" type="button" :disabled="!probeAvailable('text_plan')" @click="requestCloudProbe('text_plan')">验证文字规划</button>
                <p class="ai-cloud-result" :class="{ 'is-error': cloudProbeResults.text_plan?.success === false }" aria-live="polite">{{ cloudProbeText("text_plan") }}</p>
              </div>
            </section>
            <div v-if="continuous" class="ai-chat-entry">
              <div><strong>{{ toolsError ? 'AI 状态暂不可用' : aiDialogueEnabled ? '准备就绪，可以开始聊天' : 'AI 对话当前关闭' }}</strong><p class="ai-help">{{ toolsError ? '请重新读取状态。' : aiDialogueEnabled ? `当前文本服务：${currentText?.display_name || '未选择'} · ${currentText?.model || '未选模型'}` : '可在上方一键开启「允许 AI 对话」。' }}</p></div>
              <div class="ai-chat-actions"><button v-if="toolsError" class="s-button" type="button" :disabled="busy || autoSaving || toolsLoading" @click="loadTools">重新读取状态</button><button class="s-button" type="button" :disabled="busy || autoSaving || toolsLoading || toolsError || !aiDialogueEnabled" @click="emit('chatRequested')">打开聊天</button></div>
            </div>
            <section v-if="selectedId === 'ollama'" class="ollama-setup" :aria-labelledby="fieldId('ollama-heading')">
              <header><div><h3 :id="fieldId('ollama-heading')">本机 Ollama 启用指引</h3><p>使用已安装的服务和模型，不会下载模型或更改存放目录。</p></div><span class="ollama-status">{{ ollamaStatus ? (ollamaStatus.connected ? '上次检查：服务已响应' : '上次检查：尚未连接') : '未检查' }}</span></header>
              <ol>
                <li><span class="ollama-step-number">1</span><div><strong>检查服务</strong><p>检查本机默认服务；未运行时可启动已安装的 Ollama。</p><div class="ollama-actions"><button class="s-button" type="button" :disabled="busy" @click="checkOllama"><PlugZap :size="16" />检查本机服务</button><button class="s-button quiet" type="button" :disabled="busy || Boolean(ollamaStatus?.connected)" @click="startOllama">启动已安装的 Ollama</button></div></div></li>
                <li><span class="ollama-step-number">2</span><div><strong>核对地址与模型</strong><p>{{ ollamaStatus?.connected ? `已读取 ${ollamaStatus.models.length} 个本机模型，请在上方选择。` : '检查成功后，在上方选择已安装的模型。' }}</p><button v-if="!usesDefaultOllama" class="s-button" type="button" :disabled="busy" @click="useDefaultOllama">填入本机默认地址</button></div></li>
                <li><span class="ollama-step-number">3</span><div><strong>确认当前服务</strong><p>核对上方配置后，点击“设为当前”。保存备用服务不会自动切换或开始对话。</p></div></li>
              </ol>
              <p v-if="!usesDefaultOllama" class="ollama-hint">当前填写的不是本机默认地址。“检查本机服务”只检查默认服务；当前地址请用“检查连接”核实。</p>
            </section>
            <section class="ai-center-section ai-secondary-section">
              <header class="ai-center-section-head"><div><h3>角色与主动陪伴</h3><p class="ai-help">当前陪伴宠物：{{ tools?.pet_name || '暂无' }}；这些设置不修改正在制作的新宠物。</p></div><button class="s-button" type="button" :disabled="!tools?.pet_id || rolePet?.id !== tools.pet_id" @click="openRole"><UserRound :size="16" />编辑角色资料</button></header>
              <p v-if="toolsLoading" class="ai-help" role="status">正在读取陪伴设置…</p><div v-else-if="toolsError" class="s-state" role="alert">暂时无法读取陪伴设置。<button class="s-button" type="button" @click="loadTools">重新读取陪伴设置</button></div>
              <label class="switch-row"><span><strong>主动说话使用当前AI服务</strong><small>仅控制定时主动说话；聊天还需在“隐私与数据”开启“允许AI对话”。</small></span><input v-model="autoTalk" :disabled="!tools || !selectedProvider?.active" type="checkbox" role="switch" /></label>
              <label class="switch-row"><span><strong>连接失败时使用本地回复</strong><small>关闭后不会在 AI 连接失败时补出本地回复。</small></span><input v-model="fallback" :disabled="!tools || !selectedProvider?.active" type="checkbox" role="switch" /></label>
            </section>
            <section class="ai-center-section ai-secondary-section">
              <header class="ai-center-section-head"><h3>额度与诊断</h3><span class="ai-help">只操作已保存的当前服务</span></header>
              <div class="ai-tool-actions"><button class="s-button" type="button" :disabled="toolsBlocked || !tools?.quota_supported" @click="runTool('quota')"><Wallet :size="16" />查询当前余额</button><button class="s-button" type="button" :disabled="toolsBlocked || !tools?.console_url" @click="runTool('console')"><ExternalLink :size="16" />官方控制台</button><button class="s-button" type="button" :disabled="toolsBlocked || !selectedProvider?.key_configured" @click="runTool('probe')">询问模型</button></div>
              <p class="ai-help">余额接口未覆盖的服务显示未知，请到官方查看；模型自述不能证明真实型号。</p>
              <div v-if="quota" class="ai-result"><p class="ai-help">查询时间：{{ quota.queried_at }}</p><dl v-for="amount in quota.amounts" :key="amount.currency"><dt>账户余额（{{ amount.currency }}）</dt><dd>{{ amount.remaining }}</dd><template v-if="amount.granted !== null"><dt>其中赠送金</dt><dd>{{ amount.granted }}</dd></template></dl></div>
              <div v-if="probe" class="ai-result"><dl><dt>配置模型</dt><dd>{{ probe.configured_model }}</dd><dt>响应模型</dt><dd>{{ probe.response_model || '接口未提供' }}</dd><dt>模型回答</dt><dd>{{ probe.answer }}</dd></dl></div>
            </section>
          </fieldset>
        </div>
        <div v-else class="s-state" role="alert"><strong>暂时无法读取服务配置</strong><button class="s-button" type="button" :disabled="busy" @click="refreshProviders">重新读取</button></div>
      </section>
      <section v-if="section === 'image' && (continuous || tab === 'image')" :id="continuous ? 'settings-ai-image' : undefined" class="ai-center-panel ai-image-section" :role="continuous ? 'region' : 'tabpanel'" aria-label="图像生成">
        <header v-if="continuous" class="ai-page-section-heading"><div><h2>图像生成</h2><p>选择制作素材所用的服务。连接与模型自动保存，令牌需要单独确认。</p></div></header>
        <p v-if="imageLoading" class="s-state" role="status">正在读取图像配置…</p><div v-else-if="!imageBaseline" class="s-state" role="alert"><strong>暂时无法读取图像配置，请重新读取后再编辑。</strong><button class="s-button" type="button" :disabled="busy" @click="refreshImage">重新读取图像配置</button></div>
        <fieldset class="ai-center-section" :disabled="busy || imageLoading || !imageBaseline">
          <header class="ai-center-section-head"><div><h3>图像生成方式</h3><p class="ai-help">选择本机服务或在线服务，用于后续制作素材。</p></div><span class="ai-help">{{ imageStatus?.local_connected && image.provider === 'local' ? '本机连接已检查' : '未提交生成任务' }}</span></header>
          <div class="ai-image-mode">
            <button class="s-button" type="button" :class="{ primary: image.provider === 'local' }" :aria-pressed="image.provider === 'local'" @click="image.provider = 'local'; imageStatus = null">本机 ComfyUI</button>
            <button class="s-button" type="button" :class="{ primary: image.provider === 'modelscope' }" :aria-pressed="image.provider === 'modelscope'" @click="image.provider = 'modelscope'; imageStatus = null">魔搭 ModelScope</button>
            <button class="s-button" type="button" :class="{ primary: image.provider === 'openai_compatible' }" :aria-pressed="image.provider === 'openai_compatible'" @click="image.provider = 'openai_compatible'; imageStatus = null">OpenAI 兼容生图</button>
            <button class="s-button" type="button" :class="{ primary: image.provider === 'gemini' }" :aria-pressed="image.provider === 'gemini'" @click="image.provider = 'gemini'; imageStatus = null">Google Gemini</button>
          </div>
          <p class="ai-service-description">{{ image.provider === 'local' ? '使用本机 ComfyUI 与已安装模型，支持自定义 Flux/SDXL 工作流 JSON。' : '使用云端图像 API，开始制作前会单次确认发送范围与服务方。' }}</p>
        </fieldset>
        <fieldset class="ai-center-section" :disabled="busy || imageLoading || !imageBaseline">
          <header class="ai-center-section-head"><div><h3>{{ image.provider === 'local' ? '本机连接与模型' : '访问凭据与模型' }}</h3><p class="ai-help">{{ image.provider === 'local' ? '检查连接后可选择已安装模型。' : '令牌保存在系统凭据库，模型权限和费用请向官方核实。' }}</p></div><button class="s-button" type="button" @click="checkImage"><PlugZap :size="16" />{{ image.provider === 'local' ? '检查本机连接' : '检查本机凭据状态' }}</button></header>
          <div class="ai-fields-grid">
            <template v-if="image.provider === 'local'"><label class="ai-form-field" :for="fieldId('image-local')"><span>本机服务地址</span><input :id="fieldId('image-local')" v-model="image.local_url" aria-label="本机服务地址" /></label><div class="ai-form-field"><span>已安装模型</span><AppSelect v-model="image.local_model" variant="stitch" editable label="本机图像模型" :options="imageStatus?.checkpoints ?? []" placeholder="检查服务后选择模型" /></div></template>
            <template v-else><div class="ai-form-field ai-field-wide"><label :for="fieldId('image-token')">{{ image.provider === 'gemini' ? 'Gemini 访问密钥' : image.provider === 'openai_compatible' ? '兼容图像服务密钥' : '魔搭访问令牌' }}</label><div class="ai-key-row"><input :id="fieldId('image-token')" v-model="imageKey" :aria-label="image.provider === 'gemini' ? 'Gemini 访问密钥' : image.provider === 'openai_compatible' ? '兼容图像服务密钥' : '魔搭访问令牌'" type="password" autocomplete="new-password" :placeholder="imageHasKey ? '留空保留已保存令牌' : '输入云端图像服务访问令牌'" /><button v-if="continuous && imageKey.trim()" class="s-button primary" type="button" :disabled="busy || imageLoading || autoSaving || !!credentialConflict || !imageBaseline" @click="saveImage">保存令牌</button><button v-if="imageHasKey" class="s-button quiet" type="button" @click="message = ''; confirmClearImageKey = true">清除已保存令牌</button></div><p class="ai-help">{{ imageHasKey ? '已配置本机凭据，不回显内容。' : '尚未保存令牌；填写后需要点击保存令牌。' }}</p></div><label class="ai-form-field" :for="fieldId('image-text-model')"><span>文生图模型</span><input :id="fieldId('image-text-model')" v-model="image.cloud_model" aria-label="文生图模型" placeholder="从官方平台复制完整模型名称" /></label><label class="ai-form-field" :for="fieldId('image-reference-model')"><span>参考图编辑模型</span><input :id="fieldId('image-reference-model')" v-model="image.cloud_reference_model" aria-label="参考图编辑模型" placeholder="选择支持参考图的编辑模型" /></label><p class="ai-help ai-field-wide">无参考图的主形象使用文生图模型；使用照片或制作动作需要参考图编辑模型。免费额度、权限及可用模型请到官方核实。</p></template>
          </div>
          <div v-if="continuous && imageCredentialNotice" class="ai-pending-credential"><p class="ai-credential-notice" role="status">{{ imageCredentialNotice }}</p><button v-if="image.provider === 'local'" class="s-button primary" type="button" :disabled="busy || imageLoading || autoSaving || !!credentialConflict || !imageBaseline" @click="saveImage">保存令牌</button></div>
          <div class="ai-tool-actions"><button class="s-button" type="button" @click="requestSection('free')"><ExternalLink :size="16" />免费额度与官方入口</button></div>
          <p class="ai-help">打开本页仅离线读取已保存选择；不会先等待本机连接。开始制作前会显示发送范围及所用服务。</p>
          <div v-if="continuous" class="ai-section-actions"><div class="ai-section-secondary"><button class="s-button quiet" type="button" :disabled="busy || autoSaving || !!autoError || imageDirty || !imageBaseline" @click="confirmDefaults = 'image'">恢复图像默认</button><button v-if="imageDirty && (autoError || imageKey.trim())" class="s-button" type="button" :disabled="busy || autoSaving" @click="restoreImage">{{ credentialConflict === 'image' ? '放弃修改并重新读取' : '还原修改' }}</button></div><span class="ai-help">地址与模型自动保存，不会自动提交生成。</span></div>
        </fieldset>
        <section v-if="image.provider === 'modelscope'" class="ai-center-section ai-cloud-checks" aria-label="魔搭图像能力验证">
          <div v-for="kind in imageCapabilities" :key="kind" class="ai-cloud-check">
            <div><h3>{{ cloudCapabilityLabels[kind] }}</h3><p class="ai-help">{{ kind === "text_to_image" ? "用已保存的文生图模型检查能否返回图片。" : "用程序自带的测试图检查编辑能力，无需选择照片。" }}</p></div>
            <button class="s-button" type="button" :disabled="!probeAvailable(kind)" :aria-label="cloudProbeResults[kind]?.unconfirmed ? `核对后重新提交${cloudCapabilityLabels[kind]}测试` : `验证${cloudCapabilityLabels[kind]}`" @click="requestCloudProbe(kind)">{{ cloudProbeResults[kind]?.unconfirmed ? "核对后重新提交" : `验证${cloudCapabilityLabels[kind]}` }}</button>
            <p class="ai-cloud-result" :class="{ 'is-error': cloudProbeResults[kind]?.success === false }" aria-live="polite">{{ cloudProbeText(kind) }}</p>
          </div>
          <div v-if="onboarding" class="ai-cloud-actions"><button class="s-button primary" type="button" :disabled="!canStartByokMaker" @click="emit('startMaker')">开始 AI 制作</button><span class="ai-help">建议先通过三项验证。</span></div>
        </section>
      </section>
      <section v-if="section === 'free' && (continuous || tab === 'free')" :id="continuous ? 'settings-ai-free' : undefined" class="ai-center-panel ai-free-section" :role="continuous ? 'region' : 'tabpanel'" aria-label="免费额度">
        <header v-if="continuous" class="ai-page-section-heading"><div><h2>免费资源</h2><p>查看官方规则和使用条件，再决定使用哪项服务。</p></div></header>
        <p class="ai-free-intro">以下是官方入口与使用条件，不代表你的实际余额。免费模型、账户体验额度和本机算力分开列出。</p>
        <p v-if="resourcesLoading" class="s-state" role="status">正在读取免费资源…</p><div v-else-if="resourcesError" class="s-state" role="alert">暂时无法读取免费资源。<button class="s-button" type="button" :disabled="busy" @click="refreshResources">重新读取免费资源</button></div>
        <div class="ai-free-filters"><button v-for="item in [{ id: 'all', label: '全部' }, { id: 'text', label: '文字规划' }, { id: 'image', label: '图像生成' }, { id: 'local', label: '本机算力' }]" :key="item.id" class="s-button" type="button" :class="{ active: resourceFilter === item.id }" :aria-pressed="resourceFilter === item.id" :disabled="busy" @click="selectResourceFilter(item.id)">{{ item.label }}</button></div>
        <div class="ai-resource-list"><article v-for="resource in filteredResources" :key="resource.id" class="ai-resource-row"><div><h3>{{ resource.title }}</h3><span class="ai-resource-badge">{{ resource.category }} · {{ resource.scope === 'text' ? '文字规划' : '图像生成' }}</span></div><div><p>{{ resource.summary }}</p><p class="ai-help">{{ resource.conditions }}</p><small class="ai-help">核对日期：{{ resource.checked_at }}</small></div><div class="ai-resource-actions"><button class="s-button" type="button" :aria-label="`${resource.title}：填入配置`" :disabled="busy" @click="fillResource(resource)">填入配置</button><button class="s-button quiet" type="button" :aria-label="`${resource.title}：官方规则`" :disabled="busy" @click="openResource(resource, 'rules')">官方规则</button><button class="s-button quiet" type="button" :aria-label="`${resource.title}：打开官方平台`" :disabled="busy" @click="openResource(resource, 'account')">打开官方平台</button></div></article><p v-if="!resourcesLoading && !resourcesError && !filteredResources.length" class="s-state">暂时没有匹配资料，请检查本机资料目录。</p></div>
        <div v-if="continuous" class="ai-section-actions"><p class="ai-help">规则以服务方当前说明为准；本页不代表你的可用额度。</p><button class="s-button" type="button" :disabled="busy" @click="requestSection('text')">返回文字模型</button></div>
      </section>
      </template>
    </div>
    <footer v-if="!continuous" class="s-form-footer ai-center-footer">
      <span :class="{ 'message-error': feedbackIsError }" :role="feedbackIsError ? 'alert' : 'status'">{{ footerText }}</span>
      <div class="s-footer-actions">
        <button v-if="autoError && !credentialConflict" class="s-button" type="button" :disabled="busy || autoSaving" @click="retryAutomaticSave">用我的修改重试</button>
        <template v-if="tab === 'text'">
          <button class="s-button" type="button" :disabled="busy || autoSaving || !!autoError || textDirty || !baseline" @click="confirmDefaults = 'text'">恢复服务默认</button>
          <button v-if="textDirty && (autoError || secretTextDirty)" class="s-button" type="button" :disabled="busy || autoSaving" @click="restoreText">{{ credentialConflict === 'text' ? '放弃修改并重新读取' : '还原修改' }}</button>
          <button v-if="secretTextDirty" class="s-button" type="button" :disabled="busy || loading || autoSaving || !!credentialConflict" @click="saveText(false)">保存密钥</button>
          <button class="s-button primary" type="button" :disabled="busy || loading || autoSaving || !!autoError || !!credentialConflict || !canActivate || (selectedProvider?.active && !secretTextDirty)" @click="saveText(true)">设为当前</button>
        </template>
        <template v-else-if="tab === 'image'">
          <button class="s-button" type="button" :disabled="busy || autoSaving || !!autoError || imageDirty || !imageBaseline" @click="confirmDefaults = 'image'">恢复图像默认</button>
          <button v-if="imageDirty && (autoError || imageKey.trim())" class="s-button" type="button" :disabled="busy || autoSaving" @click="restoreImage">{{ credentialConflict === 'image' ? '放弃修改并重新读取' : '还原修改' }}</button>
          <button v-if="imageKey.trim()" class="s-button primary" type="button" :disabled="busy || imageLoading || autoSaving || !!credentialConflict || !imageBaseline" @click="saveImage">保存令牌</button>
        </template>
        <button v-else class="s-button" type="button" :disabled="busy" @click="requestSection('text')">返回服务配置</button>
      </div>
    </footer>
    <PetRoleDialog v-if="roleOpen && roleTarget" :pet="roleTarget" :current-pet-id="tools?.pet_id ?? ''" @close="roleOpen = false" @saved="roleSaved" @dirty-changed="roleDirty = $event" @busy-changed="roleBusy = $event" />
    <ConfirmDialog v-if="pendingImageResource" class="ai-settings-child" title="切换图像生成服务？" :description="pendingImageResource.provider_id === 'local' ? '确认后会自动保存为本机图像服务。制作前仍会展示所用服务及发送范围。' : '确认后会自动保存为在线图像服务，使用时可能消耗账户额度；制作前仍会确认发送范围。'" confirm-label="确认切换" @cancel="pendingImageResource = null" @confirm="confirmImageResource" />
    <ConfirmDialog v-if="confirmDefaults" class="ai-settings-child" :title="confirmDefaults === 'text' ? '恢复当前服务的默认配置？' : '恢复图像生成默认配置？'" :description="confirmDefaults === 'text' ? '将恢复这个服务的地址、接口格式、推荐默认模型和启用状态。密钥与当前服务选择不变。' : '将切回本机图像服务并恢复默认地址、清空模型选择；已保存的令牌保留，制作前仍会确认发送范围。'" confirm-label="恢复默认" @cancel="confirmDefaults = null" @confirm="restoreServiceDefaults" />
    <ConfirmDialog v-if="pendingProvider" class="ai-settings-child" title="放弃未保存的文本配置？" :description="'切换到' + pendingProvider.display_name + '后，当前地址、模型或密钥修改不会保留。图像配置草稿仍保留。'" confirm-label="放弃并切换" @cancel="pendingProvider = null" @confirm="discardAndSwitch" />
    <ConfirmDialog v-if="confirmClearKey" class="ai-settings-child" title="清除接口密钥？" description="保存后从系统凭据库清除该服务的密钥；清除前仍可取消。" confirm-label="确认清除" danger @cancel="confirmClearKey = false" @confirm="markKeyForRemoval" />
    <ConfirmDialog v-if="confirmClearImageKey" class="ai-settings-child" :title="image.provider === 'gemini' ? '清除 Gemini 图像密钥？' : image.provider === 'openai_compatible' ? '清除兼容图像服务密钥？' : '清除魔搭访问令牌？'" description="确认后立即从当前运行目录对应的系统凭据中清除已保存令牌；不会更改输入框里尚未保存的内容。" confirm-label="清除令牌" danger :busy="busy" @cancel="confirmClearImageKey = false" @confirm="clearImageKey"><p v-if="message && messageKind === 'error'" class="ai-inline-error" role="alert">{{ message }}</p></ConfirmDialog>
    <ConfirmDialog v-if="pendingCloudProbe" :key="`${pendingCloudProbe.kind}-${pendingCloudProbe.reviewed}`" class="ai-settings-child" :title="`${pendingCloudProbe.retryUnconfirmed ? '重新提交' : '验证'}${cloudCapabilityLabels[pendingCloudProbe.kind]}？`" :description="probeConfirmation" :confirm-label="!pendingCloudProbe.reviewed ? '核对发送内容' : pendingCloudProbe.retryUnconfirmed ? '已核对，重新提交' : '确认发送测试'" @cancel="pendingCloudProbe = null" @confirm="confirmCloudProbe" />
  </div>
</template>
