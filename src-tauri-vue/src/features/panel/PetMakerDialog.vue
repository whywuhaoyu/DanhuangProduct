<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Check, CircleAlert, ImagePlus, LoaderCircle, Settings2, Sparkles, Upload, Wand2 } from "@lucide/vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import ModalDialog from "../../components/ModalDialog.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import AppSelect from "../../components/AppSelect.vue";
import SpriteStripPreview from "../../components/SpriteStripPreview.vue";
import AiSettingsDialog from "./AiSettingsDialog.vue";
import ActionImportDialog from "./ActionImportDialog.vue";
import { generationApi, type GenerationSettings, type GenerationTarget } from "../../api/generation";
import {
  petMakerApi,
  type PetMakerGoal,
  type PetMakerJob,
  type PetMakerProgressEvent,
  type PetMakerStep,
  type PetMakerStepPatch,
} from "../../api/petMaker";
import { materialToolsApi, type MaterialCandidate } from "../../api/materialTools";
import { isTauri, runtimeApi } from "../../api/runtime";
import type { CreatePetDraftInput, PetSummary, ProviderSummary } from "../../types/runtime";
import { toUserFacingError } from "../../composables/userError";
import { basicActionsFor, inferMaterialPresetFromDescription, materialPresets, presetFor } from "./materialPrompts";
import "./pet-maker.css";

const props = withDefaults(defineProps<{
  pet?: PetSummary | null;
  initialGoal?: PetMakerGoal;
  initialDescription?: string;
  initialTarget?: GenerationTarget;
  autoStart?: boolean;
}>(), { pet: null, initialGoal: "single_action", initialDescription: "", autoStart: false });

const emit = defineEmits<{
  close: [];
  changed: [];
  selectedPetChanged: [pet: PetSummary | null];
  dirtyChanged: [value: boolean];
  busyChanged: [value: boolean];
}>();

const studioMode = ref<"ai" | "manual">("ai");
const manualImportOpen = ref(false);
const manualActionId = ref("idle");
const customManualActionId = ref("custom:" + crypto.randomUUID().slice(0, 8));
const manualActionOptions = computed(() => [
  ...basics.value.map(b => ({ id: b.id, label: `${b.label}（${b.frames} 帧）` })),
  { id: customManualActionId.value, label: "自定义扩展动作" },
]);
function handleManualImportChanged() {
  if (manualActionId.value === customManualActionId.value) {
    customManualActionId.value = "custom:" + crypto.randomUUID().slice(0, 8);
    manualActionId.value = customManualActionId.value;
  }
  emit("changed");
}

const creating = ref(!props.pet);
const selectedPet = ref<PetSummary | null>(props.pet);
const createdPet = ref<PetSummary | null>(null);
const availablePets = ref<PetSummary[]>([]);
const actionGoal = ref<PetMakerGoal>(props.initialGoal);
const actionDescription = ref(props.pet ? props.initialDescription : "");
const creationDescription = ref(!props.pet ? props.initialDescription : "");
const description = computed({
  get: () => (creating.value ? creationDescription.value : actionDescription.value),
  set: value => {
    if (creating.value) creationDescription.value = value;
    else actionDescription.value = value;
  },
});

const newName = ref("");
const newPresetId = ref("auto");
const selectedBasicActions = ref<string[]>(["idle", "running-right", "running-left", "waving", "jumping"]);
const actionName = ref(props.initialTarget?.action_label || "");
const actionId = ref(props.initialTarget?.action_id || "custom:" + crypto.randomUUID());
const frames = ref(String(props.initialTarget?.frame_count || 6));

const activePet = computed(() => (creating.value ? createdPet.value : selectedPet.value));
const goal = computed<PetMakerGoal>(() => (creating.value ? "basic_pack" : actionGoal.value));
const effectivePresetId = computed(() =>
  newPresetId.value === "auto" ? inferMaterialPresetFromDescription(creationDescription.value) : newPresetId.value,
);
const effectivePreset = computed(() => materialPresets[effectivePresetId.value] || materialPresets.other);
const classification = computed(() => (activePet.value ? presetFor(activePet.value) : effectivePreset.value));
const creationPresetOptions = [
  { id: "auto", label: "按描述自动识别" },
  ...Object.entries(materialPresets).map(([id, preset]) => ({ id, label: `${preset.category_label} · ${preset.label}` })),
];
const frameOptions = Array.from({ length: 8 }, (_, index) => ({ id: String(index + 1), label: `${index + 1} 帧` }));
const basics = computed(() => (activePet.value ? basicActionsFor(activePet.value) : basicActionsFor({
  display_name: newName.value.trim() || "新朋友",
  species: effectivePreset.value.label,
  description: creationDescription.value.trim(),
  category_group: effectivePreset.value.group_id,
  category: effectivePreset.value.category,
  category_subtype: effectivePresetId.value,
  category_detail: effectivePreset.value.label,
})));
const fixedAction = computed(() => basics.value.find(action => action.id === actionId.value));

const configuration = ref<GenerationSettings | null>(null);
const textService = ref<ProviderSummary | null>(null);
const configLoading = ref(true);
const settingsOpen = ref(false);
const settingsTab = ref<"text" | "image" | "free">("text");
const settingsBusy = ref(false);
const settingsDirty = ref(false);
const makerScroll = ref<HTMLElement | null>(null);
let settingsReturnFocus: HTMLElement | null = null;
let settingsReturnScroll = 0;

const error = ref("");
const message = ref("");
const activity = ref<"" | "prepare" | "plan" | "load" | "stop" | "confirm" | "save" | "activate" | "photo-select" | "photo-save" | "photo-discard" | "identity-review" | "retry" | "edit-steps">("");
const photoCandidates = ref<MaterialCandidate[]>([]);
const selectedPhoto = ref("");
const photoSaved = ref(false);

const job = ref<PetMakerJob | null>(null);
const history = ref<PetMakerJob[]>([]);
const selectedHistory = ref("");
const runInFlight = ref(false);
const needsPreparation = ref(false);
const scopeConfirmOpen = ref(false);
const closeRequested = ref(false);
const pendingHistory = ref("");
const pendingModeSwitch = ref<boolean | null>(null);
const retryCandidate = ref<PetMakerStep | null>(null);
const resubmitRequested = ref(false);
const retryUnconfirmed = ref(false);
const readyForCompanion = ref(false);

// 本地可编辑步骤草稿（Step 2：规划与编辑）
const editablePrompts = ref<Record<string, { prompt: string; negative_prompt: string; enabled: boolean }>>({});

let alive = true;
let requestRevision = 0;
let unlistenProgress: UnlistenFn | null = null;

const running = computed(() => Boolean(runInFlight.value || job.value?.status === "running" || job.value?.status === "stopping"));
const busy = computed(() => Boolean(activity.value || running.value || settingsBusy.value));

const jobState = computed(() => {
  if (running.value) return "running";
  const current = job.value;
  if (!current) return "input";
  if (current.status === "planned") return "planned";
  if (current.status === "identity_review") return "identity-review";
  if (current.status === "review" || current.status === "committed") return "review";
  if (["failed", "stopped", "interrupted"].includes(current.status)) return "failed";
  if (current.status === "prepared" && (current.retry_step_id || current.steps.some(step => step.status === "completed"))) return "ready";
  return "input";
});

const wizardStep = computed<1 | 2 | 3 | 4>(() => {
  if (jobState.value === "review") return 4;
  if (jobState.value === "running" || jobState.value === "identity-review" || jobState.value === "failed" || jobState.value === "ready") return 3;
  if (jobState.value === "planned") return 2;
  return 1;
});

function inputSignature() {
  return JSON.stringify({
    creating: creating.value,
    goal: goal.value,
    pet: activePet.value?.id || "",
    description: description.value,
    name: newName.value,
    preset: newPresetId.value,
    selectedBasicActions: selectedBasicActions.value,
    actionName: actionName.value,
    actionId: actionId.value,
    frames: frames.value,
  });
}
const baseline = ref(inputSignature());
const dirty = computed(() => inputSignature() !== baseline.value || photoCandidates.value.length > 0);

const textReady = computed(() => Boolean(textService.value?.enabled && textService.value.base_url && textService.value.model && textService.value.key_configured));
const imageReady = computed(() => {
  const settings = configuration.value;
  if (!settings) return false;
  if (settings.preferences.provider === "local") {
    return Boolean(settings.preferences.local_model.trim() || settings.preferences.custom_workflow_json?.trim());
  }
  return Boolean(settings.has_key && (settings.preferences.cloud_model.trim() || settings.preferences.cloud_reference_model.trim()));
});
const aiAllReady = computed(() => textReady.value && imageReady.value);

const providerLabel = computed(() => (textService.value ? `${textService.value.display_name} · ${textService.value.model || "未选模型"}` : "未配置文字模型"));
const imageLabel = computed(() => {
  const pref = configuration.value?.preferences;
  if (!pref) return "未配置图像服务";
  if (pref.provider === "local") return `ComfyUI · ${pref.local_model || (pref.custom_workflow_json ? "自定义工作流" : "未选模型")}`;
  const providerName = pref.provider === "gemini" ? "Gemini" : pref.provider === "openai_compatible" ? "OpenAI 兼容" : "魔搭";
  return `${providerName} · ${pref.cloud_model || pref.cloud_reference_model || "未选模型"}`;
});

const configurationProblem = computed(() => {
  if (!textReady.value) return "请先配置并启用任意文字 AI 服务，用于规划提示词。";
  if (!imageReady.value) return "请先配置本机 ComfyUI 或云端图像生成服务。";
  return "";
});

const hasValidInput = computed(() =>
  Boolean(description.value.trim()) &&
  Array.from(description.value.trim()).length <= 1600 &&
  photoCandidates.value.length === 0 &&
  (creating.value || Boolean(activePet.value)) &&
  (!creating.value || selectedBasicActions.value.length > 0) &&
  (goal.value !== "single_action" || (Number(frames.value) >= 1 && Number(frames.value) <= 8)),
);

const candidateSteps = computed(() =>
  job.value?.steps.filter(step => step.enabled !== false && step.preview_url && ["completed", "committed"].includes(step.status)) || [],
);
const unprocessedSteps = computed(() =>
  job.value?.steps.filter(step => step.enabled !== false && step.original_preview_url && ["generated", "failed", "interrupted"].includes(step.status)) || [],
);
const canSave = computed(() => job.value?.status === "review" && !busy.value);
const taskCount = computed(() =>
  job.value?.image_request_count ??
  (job.value ? job.value.steps.filter(s => s.enabled !== false).length : creating.value ? selectedBasicActions.value.length + 1 : 1),
);
const submitUncertain = computed(() => job.value?.error_code === "cloud_submit_unconfirmed");
const progressPercent = computed(() => job.value?.progress_percent ?? 0);

const consentDescription = computed(() => {
  const current = job.value;
  if (!current) return "";
  const lines: string[] = [];
  if (current.text_destination) lines.push(`文字规划 → ${current.text_destination}（${current.model}），仅发送描述与形态规则，不附带照片或聊天记录。`);
  if (current.image_destination) {
    const refText = current.reference_kind === "photo" ? "已选参考照片" : current.reference_kind === "identity" ? "已确认的主形象" : current.reference_included ? "宠物现有参考图" : "不附带照片";
    lines.push(`图像生成 → ${current.image_destination}（最多 ${taskCount.value} 次请求，${refText}）。本次范围授权后，同会话主形象续做与单步重做免重复弹窗。`);
  }
  return lines.join(" ");
});

const currentStepLabel = computed(() =>
  job.value?.steps.find(step => step.step_id === job.value?.current_step)?.label || job.value?.message || "正在处理…",
);
const historyOptions = computed(() =>
  history.value.map(item => ({
    id: item.id,
    label: `${statusText(item.status)} · ${new Date(item.created_at).toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" })} · ${Array.from(item.description).slice(0, 12).join("")}`,
  })),
);

function statusText(status: string) {
  return ({
    prepared: "待规划",
    planned: "已规划",
    running: "生成中",
    stopping: "停止中",
    stopped: "已停止",
    failed: "需处理",
    identity_review: "主形象待确认",
    review: "待质检",
    committed: "已保存",
    interrupted: "已中断",
    pending: "待处理",
    generated: "待整理",
    completed: "已完成",
  } as Record<string, string>)[status] || status;
}

function reportError(reason: unknown, fallback: string) {
  error.value = toUserFacingError(reason, fallback);
}

function syncEditableFromJob(value: PetMakerJob) {
  const next: Record<string, { prompt: string; negative_prompt: string; enabled: boolean }> = {};
  for (const step of value.steps) {
    next[step.step_id] = {
      prompt: step.prompt || "",
      negative_prompt: step.negative_prompt || "",
      enabled: step.enabled !== false,
    };
  }
  editablePrompts.value = next;
}

function applyJob(value: PetMakerJob) {
  if (job.value?.id !== value.id) readyForCompanion.value = false;
  job.value = value;
  syncEditableFromJob(value);
}

async function readConfiguration() {
  configLoading.value = true;
  try {
    const [providers, image, runtime] = await Promise.all([
      runtimeApi.listProviders(),
      generationApi.settings(),
      runtimeApi.getRuntimeSummary(),
    ]);
    if (!alive) return;
    textService.value = providers.find(provider => provider.active) || null;
    configuration.value = image;
    availablePets.value = runtime.pets;
    if (!selectedPet.value) {
      selectedPet.value = runtime.pets.find(pet => pet.id === runtime.current_pet_id) || runtime.pets[0] || null;
    }
  } catch (reason) {
    if (alive) reportError(reason, "AI 配置暂时无法读取，请点击右上角胶囊检查。");
  } finally {
    if (alive) configLoading.value = false;
  }
}

async function loadHistory() {
  if (!activePet.value) { history.value = []; return; }
  const petId = activePet.value.id;
  try {
    const result = await petMakerApi.list(petId);
    if (alive && activePet.value?.id === petId) history.value = result;
  } catch { /* 忽略历史刷新失败，不影响当前表单 */ }
}

function openSettings(tab: "text" | "image" | "free" = "text") {
  if (busy.value) return;
  settingsReturnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  settingsReturnScroll = makerScroll.value?.scrollTop ?? 0;
  settingsTab.value = tab;
  settingsOpen.value = true;
}

async function closeSettings() {
  settingsOpen.value = false;
  settingsDirty.value = false;
  await nextTick();
  if (makerScroll.value) makerScroll.value.scrollTop = settingsReturnScroll;
  if (settingsReturnFocus?.isConnected) settingsReturnFocus.focus({ preventScroll: true });
  settingsReturnFocus = null;
  await readConfiguration();
}

function settingsChanged() {
  needsPreparation.value = true;
  scopeConfirmOpen.value = false;
  if (job.value?.status === "prepared") { job.value = null; selectedHistory.value = ""; }
  message.value = "模型配置已更新，当前描述和已有候选仍保留。";
}

function requestSwitchMode(create: boolean) {
  if (busy.value || creating.value === create) return;
  if (job.value && ["planned", "identity_review", "review", "failed"].includes(job.value.status)) {
    pendingModeSwitch.value = create;
    return;
  }
  applySwitchMode(create);
}

function applySwitchMode(create: boolean) {
  pendingModeSwitch.value = null;
  creating.value = create;
  requestRevision++;
  job.value = null;
  selectedHistory.value = "";
  error.value = "";
  message.value = "";
  needsPreparation.value = true;
  emit("selectedPetChanged", activePet.value);
  void loadHistory();
}

function changeAssociatedPet(id: string) {
  if (busy.value) return;
  const pet = availablePets.value.find(item => item.id === id);
  if (!pet || pet.id === selectedPet.value?.id) return;
  selectedPet.value = pet;
  requestRevision++;
  job.value = null;
  selectedHistory.value = "";
  needsPreparation.value = true;
  emit("selectedPetChanged", pet);
  void loadHistory();
}

function createProfile(): CreatePetDraftInput {
  const preset = effectivePreset.value;
  return {
    display_name: newName.value.trim() || "新朋友",
    species: preset.label,
    description: creationDescription.value.trim(),
    category_group: preset.group_id,
    category: preset.category,
    category_subtype: effectivePresetId.value,
    category_detail: preset.label,
  };
}

async function ensurePet() {
  if (!creating.value) {
    if (!selectedPet.value) throw new Error("请先选择关联宠物。");
    return selectedPet.value;
  }
  const profile = createProfile();
  if (!createdPet.value) {
    const setup = await runtimeApi.createPetDraft(profile);
    createdPet.value = setup.pet;
    emit("selectedPetChanged", setup.pet);
    emit("changed");
  } else {
    const current = createdPet.value;
    if (["display_name", "species", "description", "category_group", "category", "category_subtype", "category_detail"].some(key => current[key as keyof PetSummary] !== profile[key as keyof CreatePetDraftInput])) {
      createdPet.value = await runtimeApi.updatePetProfile({ pet_id: current.id, ...profile });
      emit("changed");
    }
  }
  if (!createdPet.value) throw new Error("宠物草稿没有准备好，请重试。");
  return createdPet.value;
}

async function choosePhoto() {
  if (!creating.value || busy.value) return;
  activity.value = "photo-select";
  error.value = "";
  message.value = "";
  const existedBefore = Boolean(createdPet.value);
  try {
    const pet = await ensurePet();
    const selected = await materialToolsApi.select({ pet_id: pet.id, kind: "reference" });
    if (!alive) {
      if (selected.length) void materialToolsApi.discard(selected.map(item => item.ticket_id)).catch(() => undefined);
      return;
    }
    if (!selected.length) {
      // 用户取消了文件选择且草稿是本次临时创建的：自动回收空草稿，避免残留“新朋友”僵尸条目。
      if (!existedBefore && createdPet.value) {
        const draftId = createdPet.value.id;
        createdPet.value = null;
        emit("selectedPetChanged", null);
        await runtimeApi.discardPetDraft(draftId).catch(() => undefined);
        emit("changed");
      }
      return;
    }
    if (photoCandidates.value.length) {
      void materialToolsApi.discard(photoCandidates.value.map(item => item.ticket_id)).catch(() => undefined);
    }
    photoCandidates.value = selected;
    selectedPhoto.value = selected[0]?.ticket_id || "";
    message.value = "已选参考图，可随时更换或确认使用。";
  } catch (reason) {
    if (alive) reportError(reason, "照片选择失败，请检查文件格式后重试。");
  } finally {
    if (alive) activity.value = "";
  }
}

async function discardPhotos() {
  if (busy.value || !photoCandidates.value.length) return;
  activity.value = "photo-discard";
  try {
    await materialToolsApi.discard(photoCandidates.value.map(item => item.ticket_id));
    photoCandidates.value = [];
    selectedPhoto.value = "";
    message.value = "已移除待选参考图，原文件不受影响。";
  } catch (reason) {
    if (alive) reportError(reason, "待选参考图未能移除。");
  } finally {
    if (alive) activity.value = "";
  }
}

async function savePhoto() {
  if (busy.value || !createdPet.value || !selectedPhoto.value) return;
  activity.value = "photo-save";
  error.value = "";
  const selectedId = selectedPhoto.value;
  try {
    const result = await materialToolsApi.commit([selectedId], true);
    if (!alive) return;
    const remaining = photoCandidates.value.filter(i => i.ticket_id !== selectedId).map(i => i.ticket_id);
    photoCandidates.value = [];
    selectedPhoto.value = "";
    if (remaining.length) void materialToolsApi.discard(remaining).catch(() => undefined);
    if (result.failures.length || !result.imported.length) {
      error.value = result.failures.map(i => i.message).join("；") || "参考图保存失败，请重试。";
      return;
    }
    photoSaved.value = true;
    emit("changed");
    createdPet.value = (await runtimeApi.getPetSetupStatus(createdPet.value.id)).pet;
    message.value = "参考图已就绪，随时可点击“更换参考图”更新。";
  } catch (reason) {
    if (alive) reportError(reason, "参考图保存失败。");
  } finally {
    if (alive) activity.value = "";
  }
}

function targetForRequest(): GenerationTarget | undefined {
  if (goal.value !== "single_action") return undefined;
  const concise = Array.from(description.value.trim().split(/[。！？\n]/)[0].replace(/\s+/g, " ")).slice(0, 16).join("");
  return {
    kind: "action",
    action_id: actionId.value,
    action_label: actionName.value.trim() || fixedAction.value?.label || concise || "自定义动作",
    frame_count: fixedAction.value?.frames || Number(frames.value),
  };
}

/** Step 1 -> Step 2：先只规划分镜提示词与负向词（2-3秒，可自由修改） */
async function planOnly() {
  if (busy.value || !hasValidInput.value) return;
  error.value = "";
  message.value = "";
  if (configurationProblem.value) {
    error.value = configurationProblem.value;
    openSettings(!textReady.value ? "text" : "image");
    return;
  }
  const revision = ++requestRevision;
  activity.value = "plan";
  try {
    const pet = await ensurePet();
    const prepared = await petMakerApi.prepare({
      pet_id: pet.id,
      goal: goal.value,
      description: description.value.trim(),
      target: targetForRequest(),
      selected_actions: creating.value ? selectedBasicActions.value : undefined,
    });
    if (!alive || revision !== requestRevision) return;
    applyJob(prepared);
    needsPreparation.value = false;
    baseline.value = inputSignature();
    selectedHistory.value = prepared.id;
    const planned = await petMakerApi.plan(prepared.id);
    if (!alive || revision !== requestRevision) return;
    applyJob(planned);
    message.value = "分镜提示词与负向词已生成！你可以直接微调文本和勾选动作，确认后再开始出图。";
    await loadHistory();
  } catch (reason) {
    if (alive && revision === requestRevision) reportError(reason, "规划提示词未完成，请检查文字 AI 配置后重试。");
  } finally {
    if (alive && revision === requestRevision) activity.value = "";
  }
}

async function persistStepEdits(): Promise<boolean> {
  if (!job.value) return false;
  const patches: PetMakerStepPatch[] = job.value.steps.map(step => {
    const edited = editablePrompts.value[step.step_id];
    return {
      step_id: step.step_id,
      prompt: edited?.prompt ?? step.prompt,
      negative_prompt: edited?.negative_prompt ?? step.negative_prompt ?? "",
      enabled: edited?.enabled ?? (step.enabled !== false),
    };
  });
  activity.value = "edit-steps";
  try {
    const updated = await petMakerApi.updateSteps(job.value.id, patches);
    if (alive) applyJob(updated);
    return true;
  } catch (reason) {
    if (alive) reportError(reason, "保存提示词修改失败，请检查内容长度与至少勾选一项步骤。");
    return false;
  } finally {
    if (alive) activity.value = "";
  }
}

/** Step 2/1 -> Step 3：开始生成（整个制作会话最多 1 次范围确认） */
async function start(resubmit = false) {
  if (busy.value) return;
  error.value = "";
  message.value = "";
  if (configurationProblem.value) {
    error.value = configurationProblem.value;
    openSettings(!textReady.value ? "text" : "image");
    return;
  }
  if (job.value && jobState.value === "planned") {
    const ok = await persistStepEdits();
    if (!ok || !job.value) return;
    continuePrepared(resubmit);
    return;
  }
  if (!hasValidInput.value) return;
  const revision = ++requestRevision;
  activity.value = "prepare";
  try {
    if (!job.value || needsPreparation.value || dirty.value || job.value.status === "committed") {
      const pet = await ensurePet();
      const next = await petMakerApi.prepare({
        pet_id: pet.id,
        goal: goal.value,
        description: description.value.trim(),
        target: targetForRequest(),
        selected_actions: creating.value ? selectedBasicActions.value : undefined,
      });
      if (!alive || revision !== requestRevision) return;
      applyJob(next);
      needsPreparation.value = false;
      baseline.value = inputSignature();
      selectedHistory.value = next.id;
      await loadHistory();
    }
    if (!job.value || !alive || revision !== requestRevision) return;
    continuePrepared(resubmit);
  } catch (reason) {
    if (alive && revision === requestRevision) reportError(reason, "制作尚未开始，请检查配置或输入。");
  } finally {
    if (alive && revision === requestRevision) activity.value = "";
  }
}

function continuePrepared(resubmit = false) {
  if (!job.value) return;
  retryUnconfirmed.value = resubmit;
  const needsScope = job.value.required_confirmations > 0 &&
    !job.value.session_scope_authorized &&
    job.value.completed_confirmations < job.value.required_confirmations;
  if (needsScope) scopeConfirmOpen.value = true;
  else void runJob();
}

async function confirmScopeAndRun() {
  if (!job.value || activity.value) return;
  activity.value = "confirm";
  error.value = "";
  try {
    applyJob(await petMakerApi.confirmScope(job.value.id));
    scopeConfirmOpen.value = false;
    void runJob();
  } catch (reason) {
    if (alive) reportError(reason, "范围授权未完成，尚未发起请求。");
  } finally {
    if (alive) activity.value = "";
  }
}

function canRetryStep(step: PetMakerStep) {
  const current = job.value;
  if (!current || current.steps.some(item => item.status === "committed")) return false;
  if (step.target.kind === "identity") {
    return current.status === "identity_review" &&
      !current.steps.some(item => item.target.kind === "action" && (item.preview_url || item.original_preview_url));
  }
  return ["review", "failed", "stopped", "interrupted"].includes(current.status);
}

async function acceptIdentity() {
  if (busy.value || job.value?.status !== "identity_review") return;
  const id = job.value.id;
  activity.value = "identity-review";
  error.value = "";
  try {
    const next = await petMakerApi.acceptIdentity(id);
    if (!alive || job.value?.id !== id) return;
    applyJob(next);
    continuePrepared();
  } catch (reason) {
    if (alive) reportError(reason, "主形象确认失败，尚未开始生成动作。");
  } finally {
    if (alive) activity.value = "";
  }
}

async function retryStep() {
  const selected = retryCandidate.value;
  const current = job.value;
  if (busy.value || !selected || !current || !canRetryStep(selected)) return;
  activity.value = "retry";
  error.value = "";
  try {
    const next = await petMakerApi.retryStep(current.id, selected.step_id);
    if (!alive || job.value?.id !== current.id) return;
    retryCandidate.value = null;
    applyJob(next);
    continuePrepared();
  } catch (reason) {
    if (alive) { retryCandidate.value = null; reportError(reason, "未能准备重做，已有候选仍保留。"); }
  } finally {
    if (alive) activity.value = "";
  }
}

function confirmResubmit() {
  resubmitRequested.value = false;
  void start(true);
}

async function runJob() {
  const id = job.value?.id;
  if (!id || runInFlight.value) return;
  runInFlight.value = true;
  error.value = "";
  const resubmit = retryUnconfirmed.value;
  retryUnconfirmed.value = false;
  try {
    const result = await petMakerApi.run(id, resubmit || undefined);
    if (alive && job.value?.id === id) applyJob(result);
  } catch (reason) {
    if (alive && job.value?.id === id) {
      reportError(reason, "本次制作未完成，已有结果保留在本机。");
      try { applyJob(await petMakerApi.get(id)); } catch { /* 保留原错误 */ }
    }
  } finally {
    if (alive) { runInFlight.value = false; await loadHistory(); }
  }
}

async function stop() {
  if (!job.value || activity.value || job.value.status === "stopping") return;
  activity.value = "stop";
  error.value = "";
  try { applyJob(await petMakerApi.stop(job.value.id)); }
  catch (reason) { reportError(reason, "停止请求未确认，请等待当前步骤返回。"); }
  finally { if (alive) activity.value = ""; }
}

async function loadJob(id: string) {
  if (!id || busy.value) return;
  if (dirty.value) { pendingHistory.value = id; return; }
  await applyHistory(id);
}

async function applyHistory(id: string) {
  activity.value = "load";
  error.value = "";
  pendingHistory.value = "";
  readyForCompanion.value = false;
  try {
    const next = await petMakerApi.get(id);
    if (!alive) return;
    applyJob(next);
    description.value = next.description;
    if (!creating.value) actionGoal.value = next.goal;
    const target = next.goal === "single_action" ? next.steps.find(step => step.target.kind === "action")?.target : undefined;
    if (target) {
      actionId.value = target.action_id || actionId.value;
      actionName.value = target.action_label || "";
      frames.value = String(target.frame_count);
    }
    selectedHistory.value = next.id;
    needsPreparation.value = false;
    baseline.value = inputSignature();
    if (next.status === "committed") {
      const setup = await runtimeApi.getPetSetupStatus(next.pet_id);
      if (alive && job.value?.id === next.id) readyForCompanion.value = setup.ready_for_activation;
    }
  } catch (reason) {
    if (alive) reportError(reason, "制作记录暂时无法打开。");
  } finally {
    if (alive) activity.value = "";
  }
}

async function save(andActivate = false) {
  if (!job.value || !canSave.value) return;
  activity.value = "save";
  error.value = "";
  try {
    applyJob(await petMakerApi.commit(job.value.id, true));
    emit("changed");
    const setup = await runtimeApi.getPetSetupStatus(job.value.pet_id);
    if (!alive) return;
    if (creating.value) createdPet.value = setup.pet;
    else selectedPet.value = setup.pet;
    readyForCompanion.value = setup.ready_for_activation;
    baseline.value = inputSignature();
    await loadHistory();
    if (andActivate && setup.ready_for_activation) {
      await runtimeApi.switchPet(job.value.pet_id);
      emit("changed");
      emit("close");
      return;
    }
    message.value = setup.ready_for_activation
      ? "素材已保存！可以随时点击“让它陪伴”切换上桌。"
      : "素材已保存到伙伴库（补齐全部基础动作后即可上桌陪伴）。";
  } catch (reason) {
    reportError(reason, "素材未全部保存，已有候选保留，请检查后重试。");
    try { if (job.value) applyJob(await petMakerApi.get(job.value.id)); } catch { /* 保留错误 */ }
  } finally {
    if (alive) activity.value = "";
  }
}

async function activate() {
  if (!job.value || !readyForCompanion.value || busy.value) return;
  activity.value = "activate";
  error.value = "";
  try {
    await runtimeApi.switchPet(job.value.pet_id);
    emit("changed");
    emit("close");
  } catch (reason) {
    reportError(reason, "切换陪伴未完成，请重试。");
  } finally {
    if (alive) activity.value = "";
  }
}

function editInput() {
  if (busy.value) return;
  job.value = null;
  needsPreparation.value = true;
  message.value = "此前制作结果已保留在历史记录中；修改设定后可重新规划。";
}

function close() {
  if (busy.value) return;
  if (dirty.value || settingsDirty.value) { closeRequested.value = true; return; }
  emit("close");
}

function discardAndClose() {
  closeRequested.value = false;
  emit("close");
}

function handleProgressEvent(payload: PetMakerProgressEvent) {
  if (!alive || !job.value || payload.job_id !== job.value.id) return;
  job.value.status = payload.status;
  job.value.current_step = payload.current_step;
  job.value.progress_percent = payload.progress_percent;
  job.value.message = payload.message;
  job.value.error = payload.error;
  job.value.error_code = payload.error_code;
  job.value.planned = payload.planned;
  for (const s of payload.steps) {
    const target = job.value.steps.find(item => item.step_id === s.step_id);
    if (target) {
      target.status = s.status;
      target.enabled = s.enabled;
      target.error = s.error;
    }
  }
  // 仅在出现可预览节点（单步完成/待审核/规划完成）时按需读取一次预览，绝不做 650ms 轮询
  if (["planned", "identity_review", "review", "committed"].includes(payload.status)) {
    void petMakerApi.get(payload.job_id).then(latest => {
      if (alive && job.value?.id === payload.job_id) applyJob(latest);
    }).catch(() => undefined);
  }
}

watch(dirty, value => emit("dirtyChanged", value), { immediate: true, flush: "sync" });
watch(busy, value => emit("busyChanged", value), { immediate: true, flush: "sync" });

onMounted(async () => {
  emit("selectedPetChanged", activePet.value);
  if (isTauri()) {
    unlistenProgress = await listen<PetMakerProgressEvent>("pet-maker-progress", event => {
      handleProgressEvent(event.payload);
    });
  }
  await readConfiguration();
  await loadHistory();
  if (alive && props.autoStart && hasValidInput.value) await planOnly();
});

onBeforeUnmount(() => {
  alive = false;
  requestRevision++;
  unlistenProgress?.();
  if (photoCandidates.value.length) void materialToolsApi.discard(photoCandidates.value.map(item => item.ticket_id)).catch(() => undefined);
  if (job.value && running.value) void petMakerApi.stop(job.value.id).catch(() => undefined);
  emit("dirtyChanged", false);
  emit("busyChanged", false);
});
</script>

<template>
  <div class="pet-maker-scope">
    <ModalDialog
      v-show="!settingsOpen && !manualImportOpen"
      class="pet-maker-dialog"
      title="宠灵工坊"
      description="规划可编辑提示词 · 合理网格生图 · 智能去底质检 · 一键陪伴"
      wide
      :busy="busy"
      :inert="settingsOpen || manualImportOpen || Boolean(scopeConfirmOpen || closeRequested || pendingHistory || retryCandidate || resubmitRequested || pendingModeSwitch !== null)"
      @close="close"
    >
      <div class="studio-top-strip">
        <div class="pet-maker-modes" role="tablist" aria-label="工坊工作模式">
          <button type="button" role="tab" :aria-selected="studioMode === 'ai' && creating" :class="{ active: studioMode === 'ai' && creating }" :disabled="busy" @click="studioMode = 'ai'; requestSwitchMode(true)">AI 制作新伙伴</button>
          <button type="button" role="tab" :aria-selected="studioMode === 'ai' && !creating" :class="{ active: studioMode === 'ai' && !creating }" :disabled="busy" @click="studioMode = 'ai'; requestSwitchMode(false)">AI 扩展动作条</button>
          <button type="button" role="tab" :aria-selected="studioMode === 'manual'" :class="{ active: studioMode === 'manual' }" :disabled="busy" @click="studioMode = 'manual'">手动导入动作条</button>
        </div>
        <button type="button" class="ai-ready-pill" :class="{ ready: aiAllReady }" :disabled="busy || configLoading" @click="openSettings(textReady ? 'image' : 'text')">
          <i class="pill-dot" aria-hidden="true" />
          <span>{{ configLoading ? '检查 AI 服务…' : aiAllReady ? 'AI 就绪' : '待配置 AI' }}</span>
          <Settings2 :size="14" />
        </button>
      </div>

      <ol v-if="studioMode === 'ai'" class="studio-stepper" aria-label="制作流程步骤">
        <li :class="{ current: wizardStep === 1, done: wizardStep > 1 }"><span>1</span>设定与参考图</li>
        <li :class="{ current: wizardStep === 2, done: wizardStep > 2 }"><span>2</span>规划与编辑</li>
        <li :class="{ current: wizardStep === 3, done: wizardStep > 3 }"><span>3</span>生成与抠图</li>
        <li :class="{ current: wizardStep === 4 }"><span>4</span>质检与陪伴</li>
      </ol>

      <div ref="makerScroll" class="pet-maker-scroll" :data-maker-state="jobState">
        <p v-if="error" class="pet-maker-error" role="alert"><CircleAlert :size="16" />{{ error }}</p>
        <p v-if="message" class="pet-maker-note" role="status">{{ message }}</p>

        <!-- 手动导入动作条模式 -->
        <section v-if="studioMode === 'manual'" class="studio-manual-panel">
          <div class="pet-maker-info">
            <div>
              <strong>目标伙伴：{{ activePet?.display_name || '请先选择伙伴' }}</strong>
              <p>直接导入现成 PNG / WebP 动作条，支持最高 16 列网格切分、智能去青底、洋葱皮叠影与逐帧位置微调。</p>
            </div>
            <AppSelect
              variant="stitch"
              label="目标伙伴"
              :model-value="selectedPet?.id || ''"
              :options="availablePets.map(pet => ({ id: pet.id, label: pet.display_name }))"
              @update:model-value="changeAssociatedPet"
            />
          </div>
          <div v-if="activePet" class="studio-manual-actions">
            <div class="pet-maker-field">
              <span>选择要导入或替换的动作槽位</span>
              <AppSelect
                variant="stitch"
                label="目标动作槽位"
                v-model="manualActionId"
                :options="manualActionOptions"
              />
            </div>
            <button class="pet-maker-button primary" type="button" @click="manualImportOpen = true">
              <Upload :size="16" />打开动作条导入与质检台
            </button>
          </div>
        </section>

        <!-- AI 创作模式 Step 1：设定与参考图 -->
        <template v-else-if="jobState === 'input'">
          <div v-if="historyOptions.length" class="pet-maker-history">
            <div>
              <span>恢复已有制作任务</span>
              <AppSelect variant="stitch" label="已有制作记录" :model-value="selectedHistory" :options="historyOptions" placeholder="选择上次任务" :disabled="busy" @update:model-value="loadJob" />
            </div>
          </div>

          <template v-if="!creating">
            <section class="pet-maker-info">
              <div>
                <strong>当前伙伴：{{ selectedPet?.display_name || '请先选择' }}</strong>
                <span class="pet-maker-tag">{{ classification.category_label }}</span>
                <p>{{ classification.label }}</p>
              </div>
              <AppSelect variant="stitch" label="关联宠物" :model-value="selectedPet?.id || ''" :options="availablePets.map(pet => ({ id: pet.id, label: pet.display_name }))" :disabled="busy" @update:model-value="changeAssociatedPet" />
            </section>
            <div v-if="goal === 'single_action'" class="pet-maker-form-row">
              <label class="pet-maker-field"><span>动作名称（选填）</span><input v-model="actionName" maxlength="40" placeholder="例如：轻轻点头" /></label>
              <div class="pet-maker-field"><span>规划帧数</span><AppSelect variant="stitch" label="规划帧数" v-model="frames" :options="frameOptions" :disabled="Boolean(fixedAction)" /></div>
            </div>
          </template>
          <template v-else>
            <div class="pet-maker-form-row">
              <label class="pet-maker-field"><span>伙伴名字（选填）</span><input v-model="newName" maxlength="32" placeholder="未填写时命名为“新朋友”" /></label>
              <div class="pet-maker-field"><span>基本形态</span><AppSelect variant="stitch" label="新宠物基本形态" v-model="newPresetId" :options="creationPresetOptions" /></div>
            </div>
            <section class="studio-action-checklist" aria-label="勾选要制作的基础动作">
              <span>本次要制作的动作（默认先确认主形象，再按勾选生成）</span>
              <div class="studio-action-chips">
                <label v-for="act in basics" :key="act.id" class="studio-chip">
                  <input v-model="selectedBasicActions" type="checkbox" :value="act.id" />
                  <span>{{ act.label }}（{{ act.frames }}帧）</span>
                </label>
              </div>
            </section>
          </template>

          <label class="pet-maker-field pet-maker-description">
            <span>{{ creating ? '外形、配色与陪伴感觉' : goal === 'identity' ? '主形象要求' : '动作细节描述' }} <b>*</b><small>{{ Array.from(description).length }} / 1600</small></span>
            <textarea v-model="description" maxlength="1600" :placeholder="creating ? '例如：奶油色圆脸小狗，戴棕色小领巾，表情温和安静，像素风格' : '例如：先歪头眨眼，再轻轻挥爪两次，最后回到站立待机'" />
          </label>

          <section v-if="creating" class="pet-maker-field" aria-label="参考照片">
            <div class="pet-maker-info">
              <div>
                <strong>参考图片（选填，支持即选即换）</strong>
                <p>{{ photoSaved ? '已绑定参考图，制作主形象时自动使用；随时可点右侧更换。' : '选图不提前污染主面板，确认后仅保存在本机。' }}</p>
              </div>
              <button class="pet-maker-button" type="button" :disabled="busy" @click="choosePhoto">
                <ImagePlus :size="16" />{{ activity === 'photo-select' ? '选择中…' : photoSaved ? '更换参考图' : '选择参考图' }}
              </button>
            </div>
            <template v-if="photoCandidates.length">
              <label v-for="item in photoCandidates" :key="item.ticket_id" class="pet-maker-info pet-maker-photo-choice">
                <input v-model="selectedPhoto" type="radio" name="pet-maker-reference" :value="item.ticket_id" :disabled="busy" />
                <span class="pet-maker-loop pet-maker-checker"><img :src="item.preview_url" :alt="item.file_name" /></span>
                <span><strong>{{ item.file_name }}</strong><small>{{ item.width }} × {{ item.height }}</small></span>
              </label>
              <div class="pet-maker-footer-actions">
                <button class="pet-maker-button" type="button" :disabled="busy" @click="discardPhotos">移除</button>
                <button class="pet-maker-button primary" type="button" :disabled="busy || !selectedPhoto" @click="savePhoto">确认使用此参考图</button>
              </div>
            </template>
          </section>

          <section class="pet-maker-info pet-maker-services">
            <div>
              <strong>当前引擎</strong>
              <p>文本规划：{{ providerLabel }} ｜ 图像生成：{{ imageLabel }}</p>
            </div>
            <button class="pet-maker-button" type="button" :disabled="busy || configLoading" @click="openSettings('text')"><Settings2 :size="16" />切换模型</button>
          </section>
        </template>

        <!-- AI 创作模式 Step 2：规划与可编辑 Prompt -->
        <template v-else-if="jobState === 'planned' && job">
          <section class="pet-maker-task-summary">
            <div>
              <strong>分镜提示词已就绪 · 可自由修改后再出图</strong>
              <p>本机 ComfyUI 自动输出 77-token 精炼英文与负向词；云端动作自动使用合理方格画幅，彻底告别角色缩水。</p>
            </div>
            <span>{{ job.steps.filter(s => editablePrompts[s.step_id]?.enabled !== false).length }} / {{ job.steps.length }} 项启用</span>
          </section>
          <div class="studio-prompt-editor-list">
            <section v-for="step in job.steps" :key="step.step_id" class="studio-prompt-card" :class="{ muted: editablePrompts[step.step_id]?.enabled === false }">
              <header>
                <label class="studio-chip">
                  <input v-if="editablePrompts[step.step_id]" v-model="editablePrompts[step.step_id].enabled" type="checkbox" :disabled="step.step_id === 'identity'" />
                  <strong>{{ step.label }}</strong>
                  <small>{{ step.target.kind === 'identity' ? '512×512 主形象' : `${step.target.frame_count} 帧动作网格` }}</small>
                </label>
                <span class="pet-maker-tag">{{ statusText(step.status) }}</span>
              </header>
              <template v-if="editablePrompts[step.step_id] && editablePrompts[step.step_id].enabled">
                <label class="pet-maker-field">
                  <span>正向提示词（可直接修改）</span>
                  <textarea v-model="editablePrompts[step.step_id].prompt" rows="3" maxlength="6000" />
                </label>
                <label class="pet-maker-field">
                  <span>负向提示词（Negative Prompt）</span>
                  <input v-model="editablePrompts[step.step_id].negative_prompt" maxlength="3000" />
                </label>
              </template>
            </section>
          </div>
        </template>

        <!-- AI 创作模式 Step 3 & Step 4：生成进度与专业质检台 -->
        <template v-else-if="job">
          <section class="pet-maker-task-summary">
            <div>
              <strong>{{ jobState === 'running' ? currentStepLabel : job.status === 'committed' ? '素材已保存到伙伴库' : jobState === 'identity-review' ? '主形象已生成 · 满意后继续动作' : jobState === 'review' ? '全部候选已整理完毕 · 质检台' : '制作已暂停，已完成候选均保留' }}</strong>
              <p>{{ job.message }}</p>
            </div>
            <span>{{ progressPercent }}%</span>
          </section>
          <div v-if="jobState === 'running'" class="studio-progress-bar" role="progressbar" :aria-valuenow="progressPercent" aria-valuemin="0" aria-valuemax="100">
            <div class="studio-progress-fill" :style="{ width: `${Math.max(6, progressPercent)}%` }" />
          </div>

          <ol class="pet-maker-steps" aria-label="步骤状态">
            <li v-for="step in job.steps.filter(s => s.enabled !== false)" :key="step.step_id" :class="{ active: step.status === 'running', complete: ['completed', 'committed'].includes(step.status) }">
              <span class="pet-maker-step-icon">
                <Check v-if="['completed', 'committed'].includes(step.status)" :size="15" />
                <LoaderCircle v-else-if="step.status === 'running'" class="spinning" :size="15" />
                <span v-else>·</span>
              </span>
              <div><strong>{{ step.label }}</strong><small v-if="step.error">{{ step.error }}</small></div>
              <span>{{ statusText(step.status) }}</span>
            </li>
          </ol>

          <section v-if="jobState === 'failed'" class="pet-maker-error">
            <CircleAlert :size="16" />
            <div>
              <strong>{{ job.error || error || '制作已停止，已完成结果均已保留' }}</strong>
              <p v-if="submitUncertain">上次云端提交结果不明确，请先核对平台任务记录后再决定是否重新提交。</p>
            </div>
          </section>

          <section v-for="step in unprocessedSteps" :key="`original-${step.step_id}`" class="pet-maker-advanced pet-maker-unprocessed">
            <h3>{{ step.label }} · 原始生成图</h3>
            <div class="pet-maker-checker"><img :src="step.original_preview_url" :alt="`${step.label}原图`" /></div>
            <button v-if="canRetryStep(step)" class="pet-maker-button" type="button" :disabled="busy" @click="retryCandidate = step">只重做这一步</button>
          </section>

          <div v-if="candidateSteps.length" class="pet-maker-candidates">
            <section v-for="step in candidateSteps" :key="step.step_id" class="pet-maker-candidate">
              <div class="pet-maker-candidate-heading">
                <h4>{{ step.label }}</h4>
                <div class="studio-quality-badges">
                  <span v-for="badge in (step.quality_badges || [])" :key="badge" class="quality-badge" :class="{ warn: badge.includes('待核') || badge.includes('偏弱') || badge.includes('复核') }">{{ badge }}</span>
                </div>
                <button v-if="canRetryStep(step)" class="pet-maker-button" type="button" :disabled="busy" @click="retryCandidate = step">{{ step.target.kind === 'identity' ? '重做主形象' : '重做此动作' }}</button>
              </div>
              <SpriteStripPreview
                v-if="step.target.kind === 'action'"
                :src="step.preview_url"
                :width="step.width"
                :height="step.height"
                :frame-count="step.target.frame_count"
                :durations="step.durations"
                :reference-src="job.reference_preview_url"
                :original-src="step.original_preview_url"
                :label="step.label"
              />
              <div v-else class="pet-maker-review-row">
                <div class="pet-maker-checker pet-maker-loop"><img :src="step.preview_url" alt="主形象候选" /></div>
                <div class="pet-maker-candidate-copy"><p>{{ step.width }} × {{ step.height }} · 主形象基准</p></div>
              </div>
              <div v-if="step.warnings.length" class="pet-maker-candidate-copy">
                <p v-for="(warning, index) in step.warnings" :key="index" class="pet-maker-warning">{{ warning }}</p>
              </div>
            </section>
          </div>
        </template>
      </div>

      <template #footer>
        <span class="pet-maker-footer-note">
          {{ studioMode === 'manual' ? '本地导入完全离线，原图保留不变' : jobState === 'running' ? '正在实时推送进度，可随时停止后续步骤' : jobState === 'planned' ? '修改完提示词后即可一键出图' : jobState === 'identity-review' ? '主形象满意后将自动作为后续动作唯一身份参考' : jobState === 'review' ? '系统已完成自动质检，确认无误即可一键陪伴' : `本次最多 ${taskCount} 次图像请求` }}
        </span>
        <div class="pet-maker-footer-actions">
          <template v-if="studioMode === 'manual'">
            <button class="pet-maker-button" type="button" @click="close">关闭</button>
          </template>
          <template v-else-if="jobState === 'running'">
            <button class="pet-maker-button danger" type="button" :disabled="Boolean(activity) || job?.status === 'stopping'" @click="stop">{{ job?.status === 'stopping' ? '等待当前步完成…' : '停止后续步骤' }}</button>
          </template>
          <template v-else-if="jobState === 'planned'">
            <button class="pet-maker-button" type="button" :disabled="busy" @click="editInput">返回修改设定</button>
            <button class="pet-maker-button primary" type="button" :disabled="busy" @click="start()"><Sparkles :size="16" />按此提示词开始生成</button>
          </template>
          <template v-else-if="jobState === 'identity-review'">
            <button class="pet-maker-button" type="button" :disabled="busy" @click="close">稍后继续</button>
            <button class="pet-maker-button primary" type="button" :disabled="busy" @click="acceptIdentity">主形象满意，继续生成动作</button>
          </template>
          <template v-else-if="jobState === 'review'">
            <button class="pet-maker-button" type="button" :disabled="busy" @click="job?.status === 'committed' ? close() : editInput()">{{ job?.status === 'committed' ? '关闭' : '返回调整' }}</button>
            <button v-if="job?.status !== 'committed'" class="pet-maker-button" type="button" :disabled="!canSave" @click="save(false)">仅保存到伙伴库</button>
            <button v-if="job?.status === 'committed' && readyForCompanion" class="pet-maker-button primary" type="button" :disabled="busy" @click="activate">立即陪伴</button>
            <button v-else-if="job?.status !== 'committed'" class="pet-maker-button primary" type="button" :disabled="!canSave" @click="save(true)">{{ activity === 'save' ? '保存中…' : '保存并立即陪伴' }}</button>
          </template>
          <template v-else-if="jobState === 'failed'">
            <button class="pet-maker-button" type="button" :disabled="busy" @click="editInput">返回修改</button>
            <button v-if="submitUncertain" class="pet-maker-button primary" type="button" :disabled="busy" @click="resubmitRequested = true">核对后重新提交</button>
            <button v-else class="pet-maker-button primary" type="button" :disabled="busy" @click="start()">继续未完成步骤</button>
          </template>
          <template v-else>
            <button class="pet-maker-button" type="button" :disabled="busy" @click="close">取消</button>
            <button class="pet-maker-button" type="button" :disabled="busy || configLoading || !hasValidInput" @click="planOnly"><Wand2 :size="16" />{{ activity === 'plan' ? '规划中…' : '先规划可编辑提示词' }}</button>
            <button class="pet-maker-button primary" type="button" :disabled="busy || configLoading || !hasValidInput" @click="start()"><LoaderCircle v-if="activity === 'prepare'" class="spinning" :size="16" /><Sparkles v-else :size="16" />{{ jobState === 'ready' ? '继续制作' : '一键规划并生成' }}</button>
          </template>
        </div>
      </template>
    </ModalDialog>

    <ConfirmDialog
      v-if="scopeConfirmOpen && job"
      title="确认本次制作范围（单次会话授权）"
      :description="consentDescription"
      confirm-label="确认范围并开始生成"
      :busy="activity === 'confirm'"
      @confirm="confirmScopeAndRun"
      @cancel="scopeConfirmOpen = false; retryUnconfirmed = false"
    >
      <p class="pet-maker-note">本次授权仅覆盖当前制作会话与所选模型；生成结果经右侧质检台确认后才会写入本地伙伴。</p>
      <p v-if="error" class="pet-maker-error" role="alert">{{ error }}</p>
    </ConfirmDialog>
    <ConfirmDialog v-if="retryCandidate" title="重做这项素材？" :description="`只重新生成「${retryCandidate.label}」，其余候选和原图均完整保留。`" confirm-label="重做此项" :busy="activity === 'retry'" @confirm="retryStep" @cancel="retryCandidate = null" />
    <ConfirmDialog v-if="resubmitRequested" title="确认重新提交云端请求？" description="上一次提交可能已在平台执行，请核对任务记录后再决定重新提交。" confirm-label="已核对，继续" @confirm="confirmResubmit" @cancel="resubmitRequested = false" />
    <ConfirmDialog v-if="closeRequested" title="放弃尚未保存的输入？" description="已生成的制作候选和历史记录会保留在本机，未保存的描述输入将被放弃。" confirm-label="放弃并关闭" @cancel="closeRequested = false" @confirm="discardAndClose" />
    <ConfirmDialog v-if="pendingHistory" title="切换到已有制作记录？" description="当前未提交输入将被该记录替换，已有候选不丢失。" confirm-label="切换记录" @cancel="pendingHistory = ''" @confirm="applyHistory(pendingHistory)" />
    <ConfirmDialog v-if="pendingModeSwitch !== null" title="切换制作模式？" description="当前已有规划或生成中的任务记录仍保存在历史中，稍后可随时恢复。" confirm-label="确认切换" @cancel="pendingModeSwitch = null" @confirm="applySwitchMode(pendingModeSwitch!)" />
    <AiSettingsDialog v-if="settingsOpen" :initial-tab="settingsTab" @close="closeSettings" @changed="settingsChanged" @busy-changed="settingsBusy = $event" @dirty-changed="settingsDirty = $event" />
    <ActionImportDialog v-if="manualImportOpen && activePet" :pet-id="activePet.id" :action-id="manualActionId" :action-label="basics.find(b => b.id === manualActionId)?.label || '自定义动作'" @close="manualImportOpen = false" @changed="handleManualImportChanged" />
  </div>
</template>

<style scoped>
.studio-top-strip { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; padding: 0 0 10px; border-bottom: 1px solid var(--v4-line); }
.ai-ready-pill { display: inline-flex; align-items: center; gap: 6px; min-height: 32px; padding: 4px 10px; border: 1px solid var(--v4-line); border-radius: 999px; background: var(--v4-surface); color: var(--v4-text); font-size: 12px; cursor: pointer; }
.ai-ready-pill .pill-dot { width: 8px; height: 8px; border-radius: 50%; background: #d97706; }
.ai-ready-pill.ready .pill-dot { background: #16a34a; }
.studio-stepper { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 8px; list-style: none; margin: 10px 0 0; padding: 0; font-size: 12px; color: var(--v4-muted); }
.studio-stepper li { display: flex; align-items: center; gap: 6px; padding: 6px 8px; border-radius: 8px; background: var(--v4-surface); }
.studio-stepper li > span { width: 18px; height: 18px; border-radius: 50%; display: inline-flex; align-items: center; justify-content: center; background: var(--v4-line); color: var(--v4-text); font-weight: 600; font-size: 11px; flex: none; }
.studio-stepper li.current { background: var(--v4-control); border: 1px solid var(--v4-primary); color: var(--v4-text); font-weight: 600; }
.studio-stepper li.current > span, .studio-stepper li.done > span { background: var(--v4-primary); color: var(--v4-on-primary); }
.studio-action-checklist { display: flex; flex-direction: column; gap: 8px; padding: 10px 12px; border: 1px solid var(--v4-line); border-radius: 10px; background: var(--v4-surface); font-size: 13px; }
.studio-action-chips { display: flex; flex-wrap: wrap; gap: 8px; }
.studio-chip { display: inline-flex; align-items: center; gap: 6px; padding: 4px 10px; border: 1px solid var(--v4-line); border-radius: 999px; background: var(--v4-control); font-size: 12px; cursor: pointer; }
.studio-prompt-editor-list { display: flex; flex-direction: column; gap: 12px; }
.studio-prompt-card { display: flex; flex-direction: column; gap: 8px; padding: 12px; border: 1px solid var(--v4-line); border-radius: 12px; background: var(--v4-control); }
.studio-prompt-card.muted { opacity: 0.6; }
.studio-prompt-card > header { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.studio-progress-bar { height: 6px; width: 100%; border-radius: 999px; background: var(--v4-surface); overflow: hidden; }
.studio-progress-fill { height: 100%; background: var(--v4-primary); transition: width 0.25s ease; }
.studio-quality-badges { display: flex; flex-wrap: wrap; gap: 6px; margin-right: auto; margin-left: 8px; }
.quality-badge { display: inline-flex; align-items: center; padding: 2px 8px; border-radius: 999px; background: rgb(22 163 74 / 12%); color: #15803d; font-size: 11px; font-weight: 600; }
.quality-badge.warn { background: rgb(217 119 6 / 14%); color: #b45309; }
.studio-manual-panel { display: flex; flex-direction: column; gap: 14px; }
.studio-manual-actions { display: flex; align-items: flex-end; gap: 12px; flex-wrap: wrap; }
.pet-maker-field .pet-maker-photo-choice > input[type="radio"] { width: 16px; height: 16px; min-height: 16px; flex: none; }
.pet-maker-photo-choice > span:last-child { min-width: 0; flex: 1; overflow-wrap: anywhere; }
.pet-maker-photo-choice small { display: block; }
.pet-maker-unprocessed > .pet-maker-checker { margin-top: 10px; }
.pet-maker-unprocessed img { display: block; max-width: 100%; height: auto; image-rendering: pixelated; }
</style>
