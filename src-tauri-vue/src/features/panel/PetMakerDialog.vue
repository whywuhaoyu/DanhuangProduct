<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Check, CircleAlert, ImagePlus, LoaderCircle, Settings2, Sparkles } from "@lucide/vue";
import ModalDialog from "../../components/ModalDialog.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import AppSelect from "../../components/AppSelect.vue";
import SpriteStripPreview from "../../components/SpriteStripPreview.vue";
import AiSettingsDialog from "./AiSettingsDialog.vue";
import { generationApi, type GenerationSettings, type GenerationTarget } from "../../api/generation";
import { petMakerApi, type PetMakerGoal, type PetMakerJob, type PetMakerStep } from "../../api/petMaker";
import { materialToolsApi, type MaterialCandidate } from "../../api/materialTools";
import { runtimeApi } from "../../api/runtime";
import type { CreatePetDraftInput, PetSummary, ProviderSummary } from "../../types/runtime";
import { toUserFacingError } from "../../composables/userError";
import { basicActionsFor, inferMaterialPresetFromDescription, materialPresets, presetFor } from "./materialPrompts";
import "./pet-maker.css";

const props = withDefaults(defineProps<{
  pet?: PetSummary | null; initialGoal?: PetMakerGoal; initialDescription?: string;
  initialTarget?: GenerationTarget; autoStart?: boolean;
}>(), { pet: null, initialGoal: "single_action", initialDescription: "", autoStart: false });
const emit = defineEmits<{ close: []; changed: []; selectedPetChanged: [pet: PetSummary | null]; dirtyChanged: [value: boolean]; busyChanged: [value: boolean] }>();
const creating = ref(!props.pet);
const selectedPet = ref<PetSummary | null>(props.pet);
const createdPet = ref<PetSummary | null>(null);
const availablePets = ref<PetSummary[]>([]);
const actionGoal = ref<PetMakerGoal>(props.initialGoal);
const actionDescription = ref(props.pet ? props.initialDescription : "");
const creationDescription = ref(!props.pet ? props.initialDescription : "");
const description = computed({ get: () => creating.value ? creationDescription.value : actionDescription.value, set: value => { if (creating.value) creationDescription.value = value; else actionDescription.value = value; } });
const newName = ref("");
const newPresetId = ref("auto");
const actionName = ref(props.initialTarget?.action_label || "");
const actionId = ref(props.initialTarget?.action_id || "custom:" + crypto.randomUUID());
const frames = ref(String(props.initialTarget?.frame_count || 8));
const activePet = computed(() => creating.value ? createdPet.value : selectedPet.value);
const goal = computed<PetMakerGoal>(() => creating.value ? "basic_pack" : actionGoal.value);
const effectivePresetId = computed(() => newPresetId.value === "auto" ? inferMaterialPresetFromDescription(creationDescription.value) : newPresetId.value);
const effectivePreset = computed(() => materialPresets[effectivePresetId.value] || materialPresets.other);
const classification = computed(() => activePet.value ? presetFor(activePet.value) : effectivePreset.value);
const creationPresetOptions = [{ id: "auto", label: "按描述自动识别" }, ...Object.entries(materialPresets).map(([id, preset]) => ({ id, label: `${preset.category_label} · ${preset.label}` }))];
const frameOptions = Array.from({ length: 8 }, (_, index) => ({ id: String(index + 1), label: `${index + 1} 帧` }));
const basics = computed(() => activePet.value ? basicActionsFor(activePet.value) : []);
const fixedAction = computed(() => basics.value.find(action => action.id === actionId.value));
const configuration = ref<GenerationSettings | null>(null);
const textService = ref<ProviderSummary | null>(null);
const configLoading = ref(true);
const settingsOpen = ref(false), settingsTab = ref<"text" | "image" | "free">("text"), settingsBusy = ref(false), settingsDirty = ref(false);
const makerScroll = ref<HTMLElement | null>(null);
let settingsReturnFocus: HTMLElement | null = null, settingsReturnScroll = 0;
const error = ref(""), message = ref(""), progressError = ref("");
const activity = ref<"" | "prepare" | "load" | "stop" | "confirm" | "save" | "activate" | "photo-select" | "photo-save" | "photo-discard" | "identity-review" | "retry">("");
const photoCandidates = ref<MaterialCandidate[]>([]), selectedPhoto = ref("");
const photoSaved = ref(false), photoNeedsReview = ref(false);
const job = ref<PetMakerJob | null>(null), history = ref<PetMakerJob[]>([]);
const selectedHistory = ref("");
const runInFlight = ref(false), needsPreparation = ref(false);
const consentStep = ref(0), closeRequested = ref(false), pendingHistory = ref("");
const retryCandidate = ref<PetMakerStep | null>(null), resubmitRequested = ref(false);
const retryUnconfirmed = ref(false);
const reviewed = ref<string[]>([]), reviewChecks = ["角色一致", "背景干净", "体量与接触点合理", "动作自然且首尾连贯"];
const readyForCompanion = ref(false);
let alive = true, requestRevision = 0, pollTimer = 0, previousPreview = "";
const running = computed(() => Boolean(runInFlight.value || job.value?.status === "running" || job.value?.status === "stopping"));
const busy = computed(() => Boolean(activity.value || running.value || settingsBusy.value));
const jobState = computed(() => {
  if (running.value) return "running";
  const current = job.value;
  if (!current) return "input";
  if (current.status === "identity_review") return "identity-review";
  if (current.status === "review" || current.status === "committed") return "review";
  if (["failed", "stopped", "interrupted"].includes(current.status)) return "failed";
  if (current.status === "prepared" && (current.retry_step_id || current.steps.some(step => step.status === "completed"))) return "ready";
  return "input";
});
function inputSignature() { return JSON.stringify({ creating: creating.value, goal: goal.value, pet: activePet.value?.id || "", description: description.value, name: newName.value, preset: newPresetId.value, actionName: actionName.value, actionId: actionId.value, frames: frames.value }); }
const baseline = ref(inputSignature());
const dirty = computed(() => inputSignature() !== baseline.value || photoCandidates.value.length > 0);
const providerLabel = computed(() => textService.value ? `${textService.value.display_name} · ${textService.value.model || "未选模型"}` : "尚未配置");
const imageLabel = computed(() => {
  const preferences = configuration.value?.preferences;
  if (!preferences) return "尚未配置";
  if (preferences.provider === "local") return `本机 ComfyUI · ${preferences.local_model || "未选模型"}`;
  return `魔搭 · 文生图 ${preferences.cloud_model || "未选模型"} / 参考图 ${preferences.cloud_reference_model || "未选模型"}`;
});
const configurationProblem = computed(() => {
  if (!textService.value?.enabled || !textService.value.base_url || !textService.value.model || !textService.value.key_configured) return "请先配置并选用文字 AI 服务，用于整理动作与提示词。";
  const settings = configuration.value;
  if (!settings) return "请先配置图像生成服务。";
  if (settings.preferences.provider === "local" && !settings.preferences.local_model.trim()) return "请先选择本机已安装的图像模型。";
  if (settings.preferences.provider === "modelscope" && !settings.has_key) return "请先配置魔搭图像服务令牌。具体模型会按本次制作内容检查。";
  return "";
});
const hasValidInput = computed(() => Boolean(description.value.trim()) && Array.from(description.value.trim()).length <= 1600 && photoCandidates.value.length === 0 && !photoNeedsReview.value && (creating.value || Boolean(activePet.value)) && (goal.value !== "single_action" || (Number(frames.value) >= 1 && Number(frames.value) <= 8)));
const candidateSteps = computed(() => job.value?.steps.filter(step => step.preview_url && ["completed", "committed"].includes(step.status)) || []);
const unprocessedSteps = computed(() => job.value?.steps.filter(step => step.original_preview_url && ["generated", "failed", "interrupted"].includes(step.status)) || []);
const canSave = computed(() => job.value?.status === "review" && reviewChecks.every(item => reviewed.value.includes(item)) && !busy.value);
const taskCount = computed(() => job.value?.image_request_count ?? (job.value ? job.value.steps.length : goal.value === "basic_pack" ? 6 : 1));
const submitUncertain = computed(() => Boolean(job.value?.error.includes("上次魔搭提交结果不明确")));
const consentDescription = computed(() => {
  const current = job.value;
  if (!current) return "";
  const statements: string[] = [];
  if (current.text_destination) statements.push(`文字规划发往 ${current.text_destination}（${current.model}），包含本次描述、动作名称与帧数，不发送照片或聊天记录。`);
  if (current.image_destination) {
    const reference = current.reference_kind === "photo" ? "你选的参考照片"
      : current.reference_kind === "identity" ? "已确认的主形象"
      : current.reference_included ? "宠物现有参考图" : "";
    statements.push(`图像发往${current.image_destination}，最多 ${taskCount.value} 次图像请求。会发送包含角色外观的提示词${reference ? `和${reference}` : "，不附带照片"}。`);
  }
  return statements.join(" ");
});
const currentStepLabel = computed(() => job.value?.steps.find(step => step.step_id === job.value?.current_step)?.label || job.value?.message || "正在整理提示词");
const historyOptions = computed(() => history.value.map(item => ({ id: item.id, label: `${statusText(item.status)} · ${new Date(item.created_at).toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" })} · ${Array.from(item.description).slice(0, 12).join("")}` })));
function statusText(status: string) { return ({ prepared: "待开始", running: "制作中", stopping: "正在停止", stopped: "已停止", failed: "需要处理", identity_review: "主形象待确认", review: "待验收", committed: "已保存", interrupted: "上次中断", pending: "待制作", generated: "已生成，待整理", completed: "已完成" } as Record<string, string>)[status] || status; }
function reportError(reason: unknown, fallback: string) { error.value = toUserFacingError(reason, fallback); }
function applyJob(value: PetMakerJob) {
  const signature = value.id + value.steps.map(step => `${step.step_id}:${step.status}:${step.preview_url}`).join("|");
  if (signature !== previousPreview) { reviewed.value = []; previousPreview = signature; }
  if (job.value?.id !== value.id) readyForCompanion.value = false;
  job.value = value;
}
async function readConfiguration() {
  configLoading.value = true;
  try {
    const [providers, image, runtime] = await Promise.all([runtimeApi.listProviders(), generationApi.settings(), runtimeApi.getRuntimeSummary()]);
    if (!alive) return;
    textService.value = providers.find(provider => provider.active) || null;
    configuration.value = image; availablePets.value = runtime.pets;
    if (!selectedPet.value) selectedPet.value = runtime.pets.find(pet => pet.id === runtime.current_pet_id) || runtime.pets[0] || null;
  } catch (reason) { if (alive) reportError(reason, "AI 配置暂时无法读取，请打开配置页检查。"); }
  finally { if (alive) configLoading.value = false; }
}
async function loadHistory() {
  if (!activePet.value) { history.value = []; return; }
  const petId = activePet.value.id;
  try { const result = await petMakerApi.list(petId); if (alive && activePet.value?.id === petId) history.value = result; }
  catch (reason) { if (alive) reportError(reason, "上次制作记录暂时无法读取，本次输入仍保留。"); }
}
function openSettings(tab: "text" | "image" | "free" = "text") {
  if (busy.value) return;
  settingsReturnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  settingsReturnScroll = makerScroll.value?.scrollTop ?? 0;
  settingsTab.value = tab; settingsOpen.value = true;
}
async function closeSettings() {
  settingsOpen.value = false; settingsDirty.value = false;
  await nextTick();
  if (makerScroll.value) makerScroll.value.scrollTop = settingsReturnScroll;
  if (settingsReturnFocus?.isConnected) settingsReturnFocus.focus({ preventScroll: true });
  settingsReturnFocus = null;
  await readConfiguration();
}
function settingsChanged() {
  needsPreparation.value = true; consentStep.value = 0;
  if (job.value?.status === "prepared") { job.value = null; selectedHistory.value = ""; }
  message.value = "模型配置已更新。本次描述与已有候选仍保留；若重新制作，已完成的部分可能再次生成并消耗额度。";
}
function switchMode(create: boolean) {
  if (busy.value || creating.value === create) return;
  creating.value = create; requestRevision++; job.value = null; selectedHistory.value = ""; reviewed.value = []; error.value = ""; message.value = ""; needsPreparation.value = true;
  emit("selectedPetChanged",activePet.value);
  void loadHistory();
}
function changeAssociatedPet(id: string) {
  if (busy.value) return;
  const pet = availablePets.value.find(item => item.id === id);
  if (!pet || pet.id === selectedPet.value?.id) return;
  selectedPet.value = pet; requestRevision++; job.value = null; reviewed.value = []; selectedHistory.value = ""; needsPreparation.value = true;
  emit("selectedPetChanged",pet);
  message.value = "关联宠物已更换，本次动作描述保留；此前任务结果仍保存在原宠物的制作记录中。";
  void loadHistory();
}
function createProfile(): CreatePetDraftInput {
  const preset = effectivePreset.value;
  return { display_name: newName.value.trim() || "新朋友", species: preset.label, description: creationDescription.value.trim(), category_group: preset.group_id, category: preset.category, category_subtype: effectivePresetId.value, category_detail: preset.label };
}
async function ensurePet() {
  if (!creating.value) { if (!selectedPet.value) throw new Error("请先选择关联宠物。"); return selectedPet.value; }
  const profile = createProfile();
  if (!createdPet.value) {
    const setup = await runtimeApi.createPetDraft(profile);
    createdPet.value = setup.pet; emit("selectedPetChanged", setup.pet); emit("changed");
  } else {
    const current = createdPet.value;
    if (["display_name", "species", "description", "category_group", "category", "category_subtype", "category_detail"].some(key => current[key as keyof PetSummary] !== profile[key as keyof CreatePetDraftInput])) {
      createdPet.value = await runtimeApi.updatePetProfile({ pet_id: current.id, ...profile }); emit("changed");
    }
  }
  if (!createdPet.value) throw new Error("宠物草稿没有准备好，请重新读取后继续。");
  return createdPet.value;
}
async function choosePhoto() {
  if (!creating.value || busy.value || photoSaved.value || photoNeedsReview.value || photoCandidates.value.length) return;
  activity.value = "photo-select"; error.value = ""; message.value = "";
  try {
    // 素材导入票据必须绑定已登记的宠物；创建草稿不会启动 AI 或上传图片。
    const pet = await ensurePet();
    const selected = await materialToolsApi.select({ pet_id: pet.id, kind: "reference" });
    if (!alive) { if (selected.length) void materialToolsApi.discard(selected.map(item => item.ticket_id)).catch(() => undefined); return; }
    photoCandidates.value = selected;
    selectedPhoto.value = selected.length === 1 ? selected[0].ticket_id : "";
    if (selected.length) message.value = "请检查并选择一张照片，确认后用于本次制作参考。";
    else message.value = "没有选择照片；宠物草稿与当前输入仍保留。";
  } catch (reason) { if (alive) reportError(reason, "照片没有加入待选，请检查文件后重试。宠物草稿与输入仍保留。"); }
  finally { if (alive) activity.value = ""; }
}
async function discardPhotos() {
  if (busy.value || !photoCandidates.value.length) return;
  activity.value = "photo-discard"; error.value = "";
  try {
    await materialToolsApi.discard(photoCandidates.value.map(item => item.ticket_id));
    photoCandidates.value = []; selectedPhoto.value = ""; message.value = "已移除待选照片，原文件不受影响。";
  } catch (reason) { if (alive) reportError(reason, "待选照片没有移除，请重试。"); }
  finally { if (alive) activity.value = ""; }
}
async function savePhoto() {
  if (busy.value || !createdPet.value || !selectedPhoto.value) return;
  activity.value = "photo-save"; error.value = ""; message.value = "";
  const selectedId = selectedPhoto.value, petId = createdPet.value.id, beforeCount = createdPet.value.reference_image_count;
  try {
    const result = await materialToolsApi.commit([selectedId], true);
    if (!alive) return;
    photoCandidates.value = photoCandidates.value.filter(item => item.ticket_id !== selectedId); selectedPhoto.value = "";
    if (result.failures.length || !result.imported.length) {
      if (!(await reconcilePhotoFailure(petId, beforeCount))) error.value = result.failures.map(item => item.message).join("；") || "照片没有保存，请重新选择。";
      return;
    }
    photoSaved.value = true; emit("changed");
    const remaining = photoCandidates.value.map(item => item.ticket_id);
    photoCandidates.value = [];
    if (remaining.length) void materialToolsApi.discard(remaining).catch(() => undefined);
    message.value = "参考照片已保存到本机，制作主形象时会使用它；云端发送前仍需确认。";
    try { createdPet.value = (await runtimeApi.getPetSetupStatus(petId)).pet; }
    catch { message.value += " 宠物状态暂时无法刷新，开始制作前会重新核对。"; }
  } catch (reason) {
    if (alive && !(await reconcilePhotoFailure(petId, beforeCount))) reportError(reason, "照片没有确认保存，请检查后重试；已输入的资料仍保留。");
  }
  finally { if (alive) activity.value = ""; }
}
async function reconcilePhotoFailure(petId: string, beforeCount: number): Promise<boolean> {
  try {
    const setup = await runtimeApi.getPetSetupStatus(petId);
    if (setup.reference_count === beforeCount) return false;
  } catch { /* 无法确认是否已写入时，不自动重复导入。 */ }
  const pending = photoCandidates.value.map(item => item.ticket_id);
  photoCandidates.value = []; selectedPhoto.value = ""; photoNeedsReview.value = true;
  if (pending.length) void materialToolsApi.discard(pending).catch(() => undefined);
  error.value = "照片保存状态无法确认。草稿和原文件已保留，请关闭后在宠物管理的参考图中检查，再继续制作。";
  return true;
}
function targetForRequest(): GenerationTarget | undefined {
  if (goal.value !== "single_action") return undefined;
  const concise = Array.from(description.value.trim().split(/[。！？\n]/)[0].replace(/\s+/g, " ")).slice(0, 16).join("");
  return { kind: "action", action_id: actionId.value, action_label: actionName.value.trim() || fixedAction.value?.label || concise || "自定义动作", frame_count: fixedAction.value?.frames || Number(frames.value) };
}
async function start(resubmit = false) {
  if (busy.value || !hasValidInput.value) return;
  error.value = ""; message.value = "";
  if (needsPreparation.value && job.value && ["failed", "stopped", "interrupted"].includes(job.value.status)) {
    error.value = "模型配置已更改，无法继续原任务。请先返回修改，再决定是否重新制作；已完成部分可能再次生成并消耗额度。";
    return;
  }
  if (configurationProblem.value) { error.value = configurationProblem.value; openSettings(!textService.value?.key_configured || !textService.value?.enabled ? "text" : "image"); return; }
  const revision = ++requestRevision; activity.value = "prepare";
  try {
    if (!job.value || needsPreparation.value || dirty.value || job.value.status === "committed") {
      const pet = await ensurePet();
      const next = await petMakerApi.prepare({ pet_id: pet.id, goal: goal.value, description: description.value.trim(), target: targetForRequest() });
      if (!alive || revision !== requestRevision) return;
      applyJob(next); needsPreparation.value = false; baseline.value = inputSignature(); selectedHistory.value = next.id; await loadHistory();
    }
    if (!job.value || !alive || revision !== requestRevision) return;
    continuePrepared(resubmit);
  } catch (reason) { if (alive && revision === requestRevision) reportError(reason, "制作尚未开始，请检查配置或输入。本次描述仍保留。"); }
  finally { if (alive && revision === requestRevision) activity.value = ""; }
}
function continuePrepared(resubmit = false) {
  if (!job.value) return;
  retryUnconfirmed.value = resubmit;
  if (job.value.required_confirmations > job.value.completed_confirmations) {
    consentStep.value = job.value.completed_confirmations + 1;
  } else void runJob();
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
  activity.value = "identity-review"; error.value = "";
  try {
    const next = await petMakerApi.acceptIdentity(id);
    if (!alive || job.value?.id !== id) return;
    applyJob(next); continuePrepared();
  } catch (reason) {
    if (alive) reportError(reason, "主形象确认失败，尚未开始生成动作。");
  } finally { if (alive) activity.value = ""; }
}
async function retryStep() {
  const selected = retryCandidate.value, current = job.value;
  if (busy.value || !selected || !current || !canRetryStep(selected)) return;
  activity.value = "retry"; error.value = "";
  try {
    const next = await petMakerApi.retryStep(current.id, selected.step_id);
    if (!alive || job.value?.id !== current.id) return;
    retryCandidate.value = null;
    applyJob(next); continuePrepared();
  } catch (reason) {
    if (alive) { retryCandidate.value = null; reportError(reason, "未能准备重做，已有候选仍保留。"); }
  } finally { if (alive) activity.value = ""; }
}
function confirmResubmit() {
  resubmitRequested.value = false;
  void start(true);
}
function cancelExternal() {
  consentStep.value = 0;
  retryUnconfirmed.value = false;
}
async function confirmExternal() {
  if (!job.value || activity.value) return;
  activity.value = "confirm"; error.value = "";
  try {
    applyJob(await petMakerApi.confirm(job.value.id));
    if (!alive) return;
    if (job.value.required_confirmations > job.value.completed_confirmations) consentStep.value = job.value.completed_confirmations + 1;
    else { consentStep.value = 0; void runJob(); }
  } catch (reason) { if (alive) reportError(reason, "确认没有完成，尚未开始新的制作请求。"); }
  finally { if (alive) activity.value = ""; }
}
function startPolling(id: string) {
  window.clearTimeout(pollTimer);
  const awaitingResult = () => { const current = job.value; return Boolean(alive && current && current.id === id && (runInFlight.value || ["running", "stopping"].includes(current.status))); };
  const poll = async () => {
    if (!awaitingResult()) return;
    try { const latest = await petMakerApi.get(id); if (awaitingResult()) { applyJob(latest); progressError.value = ""; } }
    catch (reason) { if (awaitingResult()) progressError.value = toUserFacingError(reason, "进度暂时无法读取，已完成结果不会自动重新生成。"); }
    if (awaitingResult()) pollTimer = window.setTimeout(poll, 650);
  };
  pollTimer = window.setTimeout(poll, 250);
}
async function runJob() {
  const id = job.value?.id;
  if (!id || runInFlight.value) return;
  runInFlight.value = true; error.value = ""; progressError.value = ""; reviewed.value = []; startPolling(id);
  const resubmit = retryUnconfirmed.value;
  retryUnconfirmed.value = false;
  try { const result = await petMakerApi.run(id, resubmit || undefined); if (alive && job.value?.id === id) { applyJob(result); progressError.value = ""; } }
  catch (reason) {
    if (alive && job.value?.id === id) {
      reportError(reason, "本次制作未完成，已有结果保留在本机。继续未完成步骤可能再次使用额度。");
      try { applyJob(await petMakerApi.get(id)); } catch { /* 原始失败提示与用户输入继续保留。 */ }
    }
  } finally {
    window.clearTimeout(pollTimer); if (alive) { runInFlight.value = false; await loadHistory(); }
  }
}
async function stop() {
  if (!job.value || activity.value || job.value.status === "stopping") return;
  activity.value = "stop"; error.value = "";
  try { applyJob(await petMakerApi.stop(job.value.id)); }
  catch (reason) { reportError(reason, "停止请求未确认，请等待当前步骤返回，避免重复发起。"); }
  finally { if (alive) activity.value = ""; }
}
async function loadJob(id: string) {
  if (!id || busy.value) return;
  if (dirty.value) { pendingHistory.value = id; return; }
  await applyHistory(id);
}
async function applyHistory(id: string) {
  activity.value = "load"; error.value = ""; pendingHistory.value = ""; readyForCompanion.value = false;
  try {
    const next = await petMakerApi.get(id);
    if (!alive) return;
    applyJob(next); description.value = next.description; if (!creating.value) actionGoal.value = next.goal;
    const target = next.goal === "single_action" ? next.steps.find(step => step.target.kind === "action")?.target : undefined;
    if (target) { actionId.value = target.action_id || actionId.value; actionName.value = target.action_label || ""; frames.value = String(target.frame_count); }
    selectedHistory.value = next.id; needsPreparation.value = false; baseline.value = inputSignature();
    if (["running", "stopping"].includes(next.status)) startPolling(next.id);
    if (next.status === "committed") {
      const setup = await runtimeApi.getPetSetupStatus(next.pet_id);
      if (!alive || job.value?.id !== next.id) return;
      readyForCompanion.value = setup.ready_for_activation;
    }
  } catch (reason) { if (alive) reportError(reason, "这次制作记录暂时无法打开，当前输入仍保留。"); }
  finally { if (alive) activity.value = ""; }
}
async function save() {
  if (!job.value || !canSave.value) return;
  activity.value = "save"; error.value = "";
  let committed = false;
  try {
    applyJob(await petMakerApi.commit(job.value.id, true));
    committed = true; message.value = "素材已保存到这只宠物，当前桌面陪伴没有自动切换。"; emit("changed");
    const setup = await runtimeApi.getPetSetupStatus(job.value.pet_id);
    if (!alive) return;
    if (creating.value) createdPet.value = setup.pet; else selectedPet.value = setup.pet;
    readyForCompanion.value = setup.ready_for_activation; baseline.value = inputSignature();
    await loadHistory();
  } catch (reason) {
    reportError(reason, committed ? "素材已保存，但准备状态暂时无法读取，请回宠物管理刷新。" : "素材未全部保存，已有结果保留，请检查后重试。");
    try { if (job.value) applyJob(await petMakerApi.get(job.value.id)); } catch { /* 保留实际保存错误。 */ }
  } finally { if (alive) activity.value = ""; }
}
async function activate() {
  if (!job.value || !readyForCompanion.value || busy.value) return;
  activity.value = "activate"; error.value = "";
  try { await runtimeApi.switchPet(job.value.pet_id); emit("changed"); emit("close"); }
  catch (reason) { reportError(reason, "素材已保存，但切换陪伴没有完成，请重试。"); }
  finally { if (alive) activity.value = ""; }
}
function editInput() { if (busy.value) return; job.value = null; reviewed.value = []; needsPreparation.value = true; message.value = "此前制作结果仍保留在本机；修改后开始会准备新任务。"; }
function close() { if (busy.value) return; if (dirty.value || settingsDirty.value) { closeRequested.value = true; return; } emit("close"); }
function discardAndClose() { closeRequested.value = false; emit("close"); }
watch(dirty, value => emit("dirtyChanged", value), { immediate: true, flush: "sync" });
watch(busy, value => emit("busyChanged", value), { immediate: true, flush: "sync" });
onMounted(async () => {
  emit("selectedPetChanged",activePet.value);
  await readConfiguration(); await loadHistory();
  if (alive && props.autoStart && hasValidInput.value) await start();
});
onBeforeUnmount(() => {
  alive = false; requestRevision++; window.clearTimeout(pollTimer);
  if (photoCandidates.value.length) void materialToolsApi.discard(photoCandidates.value.map(item => item.ticket_id)).catch(() => undefined);
  if (job.value && running.value) void petMakerApi.stop(job.value.id).catch(() => undefined);
  emit("dirtyChanged", false); emit("busyChanged", false);
});
</script>

<template>
  <div class="pet-maker-scope">
    <ModalDialog v-show="!settingsOpen" class="pet-maker-dialog" title="AI制作" description="描述你的想法，完成后预览再保存" wide :busy="busy" :inert="settingsOpen || Boolean(consentStep || closeRequested || pendingHistory)" @close="close">
      <div class="pet-maker-modes" role="tablist" aria-label="AI制作模式">
        <button type="button" role="tab" :aria-selected="!creating" :class="{ active: !creating }" :disabled="busy || Boolean(photoCandidates.length)" @click="switchMode(false)">制作动作条</button>
        <button type="button" role="tab" :aria-selected="creating" :class="{ active: creating }" :disabled="busy || Boolean(photoCandidates.length)" @click="switchMode(true)">创建宠物</button>
      </div>
      <div ref="makerScroll" class="pet-maker-scroll" :data-maker-state="jobState">
        <p v-if="error" class="pet-maker-error" role="alert"><CircleAlert :size="16" />{{ error }}</p>
        <p v-if="message" class="pet-maker-note" role="status">{{ message }}</p>
        <p v-if="progressError" class="pet-maker-note" role="status">{{ progressError }}</p>
        <template v-if="jobState === 'input'">
          <div v-if="historyOptions.length" class="pet-maker-history"><label><span>继续已有制作</span><AppSelect variant="stitch" label="已有制作记录" :model-value="selectedHistory" :options="historyOptions" placeholder="选择上次任务" :disabled="busy" @update:model-value="loadJob" /></label><p>读取已保存的结果，成功步骤不会重新生成。</p></div>
          <template v-if="!creating">
            <section class="pet-maker-info"><div><strong>当前宠物：{{ selectedPet?.display_name || '请先选择' }}</strong><span class="pet-maker-tag">{{ classification.category_label }}</span><p>{{ classification.label }} · {{ basics.map(action => action.label).join('、') }}</p></div><AppSelect variant="stitch" label="关联宠物" :model-value="selectedPet?.id || ''" :options="availablePets.map(pet => ({ id: pet.id, label: pet.display_name }))" :disabled="busy" @update:model-value="changeAssociatedPet" /></section>
            <div v-if="goal === 'single_action'" class="pet-maker-form-row"><label class="pet-maker-field"><span>动作名称（选填）</span><input v-model="actionName" maxlength="40" placeholder="例如：轻轻点头" /><small>未填写时按描述简短命名</small></label><label class="pet-maker-field"><span>规划帧数</span><AppSelect variant="stitch" label="规划帧数" v-model="frames" :options="frameOptions" :disabled="Boolean(fixedAction)" /><small>{{ fixedAction ? '基础动作保持原图集帧数' : '单动作支持 1 至 8 帧' }}</small></label></div>
          </template>
          <div v-else class="pet-maker-form-row"><label class="pet-maker-field"><span>宠物名字（选填）</span><input v-model="newName" maxlength="32" placeholder="未填写时命名为“新朋友”" /><small>创建后可在资料中修改</small></label><label class="pet-maker-field"><span>基本形态</span><AppSelect variant="stitch" label="新宠物基本形态" v-model="newPresetId" :options="creationPresetOptions" /><small>{{ effectivePreset.category_label }} · {{ effectivePreset.label }}</small></label></div>
          <label class="pet-maker-field pet-maker-description"><span>{{ creating ? '宠物外形与性格特征' : goal === 'identity' ? '主形象要求' : '动作细节描述' }} <b>*</b><small>{{ Array.from(description).length }} / 1600</small></span><textarea v-model="description" maxlength="1600" :placeholder="creating ? '描述它的颜色、外形、体态和陪伴感觉，例如一位穿黄色卫衣、安静爱笑的Q版女孩' : '例如先歪头想一想，再点两下头，最后回到站立，动作轻柔可循环'" /><small>{{ creating ? '自动制作主像素形象与五条按形态适配的基础动作' : '自动整理完整提示词、生成图像、规范化并准备候选预览' }}</small></label>
          <section v-if="creating" class="pet-maker-field" aria-label="参考照片">
            <div class="pet-maker-info"><div><strong>参考照片（选填）</strong><p>{{ photoNeedsReview ? '请先到宠物管理检查参考照片的保存状态。' : photoSaved ? '已保存一张参考照片，制作主形象时会使用。如需更换，可在宠物管理的参考图中操作。' : '选择照片时会先保存宠物草稿；原照片保留在本机。' }}</p><small>从待选照片中确认一张；云端发送前仍需两次确认。</small></div><button class="pet-maker-button" type="button" :disabled="busy || photoSaved || photoNeedsReview || Boolean(photoCandidates.length)" @click="choosePhoto"><ImagePlus :size="16" />{{ activity === 'photo-select' ? '选择中…' : photoSaved ? '已添加照片' : '选择照片' }}</button></div>
            <template v-if="photoCandidates.length"><p class="pet-maker-note">请选择一张作为参考，检查后点击确认导入；也可以移除待选后直接描述制作。</p><label v-for="item in photoCandidates" :key="item.ticket_id" class="pet-maker-info pet-maker-photo-choice"><input v-model="selectedPhoto" type="radio" name="pet-maker-reference" :value="item.ticket_id" :disabled="busy" /><span class="pet-maker-loop pet-maker-checker"><img :src="item.preview_url" :alt="`参考照片预览：${item.file_name}`" /></span><span><strong>{{ item.file_name }}</strong><small>{{ item.width }} × {{ item.height }}</small><small v-for="warning in item.warnings" :key="warning">{{ warning }}</small></span></label><div class="pet-maker-footer-actions"><button class="pet-maker-button" type="button" :disabled="busy" @click="discardPhotos">移除待选</button><button class="pet-maker-button" type="button" :disabled="busy || !selectedPhoto" @click="savePhoto">{{ activity === 'photo-save' ? '保存中…' : '确认导入照片' }}</button></div></template>
          </section>
          <section class="pet-maker-info pet-maker-services"><div><strong>服务摘要</strong><p>文字规划：{{ providerLabel }}</p><p>图像生成：{{ imageLabel }}</p><small>文字规划使用本次描述和形态规则；图像提示词还包含角色名称、类别与外观细节。云端图片外发前需要确认。</small></div><button class="pet-maker-button" type="button" :disabled="busy || configLoading" @click="openSettings('text')"><Settings2 :size="16" />配置AI</button></section>
          <p v-if="configurationProblem && !configLoading" class="pet-maker-note">{{ configurationProblem }} <button class="pet-maker-inline" type="button" @click="openSettings('free')">寻找免费额度</button></p>
          <details class="pet-maker-advanced"><summary>高级说明与人工制作</summary><p>固定图集槽位保持兼容，动作名称与运动方式按形态适配。提示词将在文字规划后显示实际使用内容，修改描述后重新准备任务。</p><p>新宠最多 6 次图像请求，动作条为 1 次图像请求，另需文字规划。免费权限和剩余额度以所选账户为准。</p><p>云端不支持参考图的模型不能用于逐行动作制作；不会自动换成收费模型或以重复图片补齐动作。</p></details>
        </template>
        <template v-else-if="job">
          <section class="pet-maker-task-summary"><div><strong>{{ jobState === 'running' ? currentStepLabel : job.status === 'committed' ? '素材已保存' : jobState === 'identity-review' ? '先确认主形象' : jobState === 'ready' ? '准备继续制作' : jobState === 'review' ? '制作完成，请逐项验收' : '本次制作需要处理' }}</strong><p>{{ jobState === 'failed' && unprocessedSteps.length ? '生成原图已保留，尚未整理成可保存的素材。请先查看原图与错误提示。' : job.message }}</p></div><span>{{ job.steps.filter(step => ['completed', 'committed'].includes(step.status)).length }} / {{ job.steps.length }} 项</span></section>
          <ol class="pet-maker-steps" aria-label="制作进度"><li v-for="step in job.steps" :key="step.step_id" :class="{ active: step.status === 'running', complete: ['completed', 'committed'].includes(step.status) }"><span class="pet-maker-step-icon"><Check v-if="['completed', 'committed'].includes(step.status)" :size="15" /><LoaderCircle v-else-if="step.status === 'running'" class="spinning" :size="15" /><span v-else>·</span></span><div><strong>{{ step.label }}</strong><small v-if="step.error">{{ step.error }}</small></div><span>{{ statusText(step.status) }}</span></li></ol>
          <p v-if="jobState === 'running'" class="pet-maker-note">停止后不再发起后续步骤；已发送的请求可能继续完成，结果会保留。</p>
          <section v-if="jobState === 'failed'" class="pet-maker-error"><CircleAlert :size="16" /><div><strong>{{ job.error || error || '制作已停止，已有结果保留' }}</strong><p v-if="submitUncertain">请在魔搭账单或任务记录中核对。这次提交可能仍在处理；确认重新提交可能消耗另一份额度。</p><p v-else-if="unprocessedSteps.length">继续时会用已有原图再次整理。若原图内容或分格有误，可只重做这条动作。</p><p v-else>继续时会优先查询此前能找回的远端任务，已有成功候选会保留。</p></div></section>
          <section v-for="step in unprocessedSteps" :key="`original-${step.step_id}`" class="pet-maker-advanced pet-maker-unprocessed">
            <h3>{{ step.label }} · 未整理原图</h3>
            <p class="pet-maker-note">{{ step.width }} × {{ step.height }} · 仅供检查，尚未加入可保存候选。</p>
            <div class="pet-maker-checker"><img :src="step.original_preview_url" :alt="`${step.label}生成原图，尚未整理完成`" /></div>
            <button v-if="canRetryStep(step)" class="pet-maker-button" type="button" :disabled="busy" @click="retryCandidate = step">只重做这条动作</button>
          </section>
          <div v-if="candidateSteps.length" class="pet-maker-candidates">
            <header><h3>候选与逐帧预览</h3><span class="pet-maker-note">逐帧查看后，再按导入节奏检查循环</span></header>
            <section v-for="step in candidateSteps" :key="step.step_id" class="pet-maker-candidate">
              <div class="pet-maker-candidate-heading"><h4>{{ step.label }}</h4><button v-if="canRetryStep(step)" class="pet-maker-button" type="button" :disabled="busy" @click="retryCandidate = step">{{ step.target.kind === 'identity' ? '重做主形象' : '只重做这条动作' }}</button></div>
              <SpriteStripPreview v-if="step.target.kind === 'action'" :src="step.preview_url" :width="step.width" :height="step.height" :frame-count="step.target.frame_count" :durations="step.durations" :reference-src="job.reference_preview_url" :original-src="step.original_preview_url" :label="step.label" />
              <div v-else class="pet-maker-review-row"><div class="pet-maker-checker pet-maker-loop"><img :src="step.preview_url" alt="主形象候选" /></div><div class="pet-maker-candidate-copy"><p>{{ step.width }} × {{ step.height }} · 主形象原尺寸</p></div></div>
              <div class="pet-maker-candidate-copy"><p v-for="(warning, index) in step.warnings" :key="index" class="pet-maker-warning">{{ warning }}</p><p>尺寸与透明检查不能代替角色一致、动作连贯的人工验收。</p></div>
            </section>
          </div>
          <section v-if="jobState === 'review' && job.status !== 'committed'" class="pet-maker-review-checks"><h3>质量自检与人工确认</h3><label v-for="item in reviewChecks" :key="item"><input v-model="reviewed" type="checkbox" :value="item" :disabled="busy" /><span>{{ item }}</span></label></section>
          <details class="pet-maker-advanced"><summary>查看实际使用的完整提示词</summary><section v-for="step in job.steps.filter(step => step.prompt)" :key="step.step_id" class="pet-maker-field"><span>{{ step.label }}</span><textarea :value="step.prompt" readonly spellcheck="false" :aria-label="`${step.label}实际提示词`" /><small>这是本次实际执行内容。调整要求请返回修改并重新准备，不会静默改变已完成结果。</small></section></details>
        </template>
      </div>
      <template #footer>
        <span class="pet-maker-footer-note">{{ jobState === 'running' ? '当前请求返回后停止才会生效' : jobState === 'identity-review' ? '确认后，所有后续动作共用这张图' : jobState === 'review' ? '保存后登记本地，不自动切换陪伴' : jobState === 'failed' ? '已有结果保留在本机' : `本轮最多 ${taskCount} 次图像请求` }}</span>
        <div class="pet-maker-footer-actions">
          <template v-if="jobState === 'running'">
            <button class="pet-maker-button danger" type="button" :disabled="Boolean(activity) || job?.status === 'stopping'" @click="stop">{{ job?.status === 'stopping' ? '等待当前步骤返回…' : '停止后续步骤' }}</button>
          </template>
          <template v-else-if="jobState === 'identity-review'">
            <button class="pet-maker-button" type="button" :disabled="busy" @click="close">稍后继续</button>
            <button class="pet-maker-button primary" type="button" :disabled="busy" @click="acceptIdentity">确认主形象并继续</button>
          </template>
          <template v-else-if="jobState === 'review'">
            <button class="pet-maker-button" type="button" :disabled="busy" @click="job?.status === 'committed' ? close() : editInput()">{{ job?.status === 'committed' ? '完成' : '返回修改' }}</button>
            <button v-if="job?.status === 'committed' && readyForCompanion" class="pet-maker-button primary" type="button" :disabled="busy" @click="activate">让它陪伴</button>
            <button v-else-if="job?.status !== 'committed'" class="pet-maker-button primary" type="button" :disabled="!canSave" @click="save">{{ activity === 'save' ? '保存中…' : '保存素材' }}</button>
          </template>
          <template v-else-if="jobState === 'failed'">
            <button class="pet-maker-button" type="button" :disabled="busy" @click="editInput">返回修改</button>
            <button v-if="submitUncertain" class="pet-maker-button primary" type="button" :disabled="busy || configLoading" @click="resubmitRequested = true">核对后重新提交</button>
            <button v-else class="pet-maker-button primary" type="button" :disabled="busy || configLoading" @click="start()">继续未完成步骤</button>
          </template>
          <template v-else>
            <button class="pet-maker-button" type="button" :disabled="busy" @click="close">稍后继续</button>
            <button class="pet-maker-button primary" type="button" :disabled="busy || configLoading || !hasValidInput" @click="start()"><LoaderCircle v-if="activity === 'prepare'" class="spinning" :size="16" /><Sparkles v-else :size="16" />{{ activity === 'prepare' ? '准备中…' : jobState === 'ready' ? '继续制作' : '开始制作' }}</button>
          </template>
        </div>
      </template>
    </ModalDialog>
    <ConfirmDialog v-if="consentStep && job" :key="consentStep" :title="consentStep === 1 ? '确认本次云端制作范围' : '最终确认发送并制作'" :description="consentDescription" :confirm-label="consentStep === 1 ? '已核对，继续确认' : '确认发送并制作'" :busy="activity === 'confirm'" @confirm="confirmExternal" @cancel="cancelExternal"><p v-if="job.text_destination" class="pet-maker-note">将发送的描述：{{ job.description }}</p><p class="pet-maker-note">{{ consentStep }} / {{ job.required_confirmations }} 次确认。可能消耗所选账户额度；免费权限以平台为准，不自动转收费服务。生成成功后仍需人工预览并保存。</p><p v-if="error" class="pet-maker-error" role="alert">{{ error }}</p></ConfirmDialog>
    <ConfirmDialog v-if="retryCandidate" title="重做这项素材？" :description="`只重新生成「${retryCandidate.label}」。其余候选和以前的原图均保留。`" confirm-label="只重做这项" :busy="activity === 'retry'" @confirm="retryStep" @cancel="retryCandidate = null" />
    <ConfirmDialog v-if="resubmitRequested" title="确认重新提交魔搭请求？" description="上一次提交可能已经在魔搭运行或扣除额度。请先在魔搭检查账单或任务记录。重新提交需要重新确认，可能会使用另一份额度。" confirm-label="已核对，继续" @confirm="confirmResubmit" @cancel="resubmitRequested = false" />
    <ConfirmDialog v-if="closeRequested" title="放弃尚未保存的输入？" description="已准备的制作任务、候选和宠物草稿会继续保留。当前未提交的描述修改将被放弃。" confirm-label="放弃输入并关闭" @cancel="closeRequested = false" @confirm="discardAndClose" />
    <ConfirmDialog v-if="pendingHistory" title="切换到已有制作记录？" description="当前未提交的输入会被已有任务描述替换。已经生成的结果不会删除。" confirm-label="切换记录" @cancel="pendingHistory = ''" @confirm="applyHistory(pendingHistory)" />
    <AiSettingsDialog v-if="settingsOpen" :initial-tab="settingsTab" @close="closeSettings" @changed="settingsChanged" @busy-changed="settingsBusy = $event" @dirty-changed="settingsDirty = $event" />
  </div>
</template>

<style scoped>
.pet-maker-field .pet-maker-photo-choice > input[type="radio"] { width: 16px; height: 16px; min-height: 16px; flex: none; }
.pet-maker-photo-choice > span:last-child { min-width: 0; flex: 1; overflow-wrap: anywhere; }
.pet-maker-photo-choice small { display: block; }
.pet-maker-unprocessed > .pet-maker-checker { margin-top: 10px; }
.pet-maker-unprocessed img { display: block; max-width: 100%; height: auto; image-rendering: pixelated; }
</style>
