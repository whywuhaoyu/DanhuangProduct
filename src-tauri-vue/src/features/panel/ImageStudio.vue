<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ImagePlus, LoaderCircle, Sparkles } from "@lucide/vue";
import ModalDialog from "../../components/ModalDialog.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import AppSelect from "../../components/AppSelect.vue";
import NumberField from "../../components/NumberField.vue";
import SpriteStripPreview from "../../components/SpriteStripPreview.vue";
import AiSettingsDialog from "./AiSettingsDialog.vue";
import { runtimeApi } from "../../api/runtime";
import { basicActionsFor, basicMaterialActions, type MaterialPet } from "./materialPrompts";
import { generationApi, type GenerationCandidate, type GenerationPreparation, type GenerationReference, type GenerationStatus, type GenerationIntent, type GenerationTarget, type GenerationImportPreview, type GenerationPreferences } from "../../api/generation";
import { toUserFacingError } from "../../composables/userError";
import "./image-studio.css";

const props = defineProps<{ petId: string; petName: string; initialIntent?: GenerationIntent }>();
const emit = defineEmits<{ close: []; imported: []; busyChanged: [busy: boolean] }>();
const provider = ref<"local" | "modelscope">("local");
const target = ref<"identity" | "action">(props.initialIntent?.target ?? "identity");
const localUrl = ref("http://127.0.0.1:8188");
const localModel = ref("");
const cloudModel = ref("");
const savedSettings = ref<GenerationPreferences | null>(null);
const targetPet = ref<MaterialPet | null>(null);
const configOpen = ref(false);
const apiKey = ref("");
const status = ref<GenerationStatus | null>(null);
const reference = ref<GenerationReference | null>(null);
const prompt = ref(props.initialIntent?.prompt ?? "");
const actionId = ref(props.initialIntent?.actionId ?? "idle");
const actionLabel = ref(props.initialIntent?.actionLabel ?? "待机");
const frames = ref(props.initialIntent?.frames ?? 6);
const busy = ref(false);
const stage = ref("");
const message = ref("");
const error = ref("");
const candidate = ref<GenerationCandidate | null>(null);
const candidateTarget = computed(() => candidate.value?.target ?? null);
const importPreview = ref<GenerationImportPreview | null>(null);
const imported = ref(false);
const closing = ref(false);
const prepared = ref<GenerationPreparation | null>(null);
const confirmationStep = ref(0);
const confirmationToken = ref("");
const confirmUnknownSubmission = ref(false);
const snapshotPrompt = ref("");
const snapshotModel = ref("");
const snapshotReferencePreview = ref("");
const candidateReferencePreview = ref("");
const checks = ref<string[]>([]);
const normalize = ref(false);
const removeCyan = ref(false);
const locked = computed(() => busy.value || confirmationStep.value > 0 || configOpen.value);
const useCloudEditor = computed(() => target.value === "action" || reference.value !== null);
const targetError = computed(() => {
  if (Array.from(buildPrompt()).length > 8000) return "完整提示词（含画布规则）超过8000字，请缩短后再生成。";
  if (target.value !== "action") return "";
  if (provider.value === "modelscope" && !reference.value) return "云端动作需要选择同一角色的参考图。";
  if (!/^[A-Za-z0-9_:-]{1,80}$/.test(actionId.value.trim())) return "动作标识只能使用不超过 80 个英文、数字、短横线、下划线或冒号；动作名称可以使用中文。";
  const label = actionLabel.value.trim();
  if (!label || Array.from(label).length > 40 || /[\u0000-\u001f\u007f-\u009f]/.test(label)) return "请填写 1 到 40 字的动作名称，不要换行。";
  if (!Number.isInteger(frames.value) || frames.value < 1 || frames.value > 8) return "动作帧数必须为 1 到 8 的整数。";
  const required = basicFrameCounts[actionId.value.trim()];
  return required && frames.value !== required ? `这个基础动作需要 ${required} 帧。` : "";
});
const canGenerate = computed(() => !targetError.value && prompt.value.trim() && (provider.value === "local" ? status.value?.local_connected && localModel.value : status.value?.has_key && cloudModel.value.trim()));
const requiredChecks = computed(() => candidateTarget.value?.kind === "action" ? ["角色一致", "背景干净", "体量与接触点合理", "动作自然且首尾连贯"] : ["角色一致", "背景干净", "体量与接触点合理"]);
const canImport = computed(() => candidate.value && importPreview.value?.can_import && !imported.value && requiredChecks.value.every(c => checks.value.includes(c)));
const basicFrameCounts: Record<string, number> = { idle: 6, waving: 4, jumping: 5, "running-left": 8, "running-right": 8 };
const models = ["Qwen/Qwen-Image", "Qwen/Qwen-Image-Edit", "Tongyi-MAI/Z-Image-Turbo"];
const actions = computed(() => (targetPet.value ? basicActionsFor(targetPet.value) : basicMaterialActions).map(item => ({ id: item.id, label: item.label })));
const actionOptions = computed(() => actions.value.some(item => item.id === actionId.value) ? actions.value : [...actions.value, { id: actionId.value, label: actionLabel.value || "自定义动作" }]);
watch(actionId, value => { const found = actions.value.find(a => a.id === value); if (found) actionLabel.value = found.label; if (basicFrameCounts[value]) frames.value = basicFrameCounts[value]; });
watch(useCloudEditor, (editing) => {
  cloudModel.value = (editing ? savedSettings.value?.cloud_reference_model : savedSettings.value?.cloud_model) || "";
});
watch(localUrl, () => { if (status.value) status.value = { ...status.value, local_connected: false, checkpoints: [] }; });
watch(locked, value => emit("busyChanged", value), { flush: "sync" });
let alive = true;
let previewRevision = 0;
onBeforeUnmount(() => {
  alive = false; previewRevision += 1; apiKey.value = ""; emit("busyChanged", false);
  if (importPreview.value) void generationApi.discardPreview(importPreview.value.preview_id).catch(() => {});
});

async function perform(label: string, operation: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true; stage.value = label; error.value = ""; message.value = "";
  try { await operation(); }
  catch (reason) { if (alive) error.value = toUserFacingError(reason, "操作没有完成，请检查配置后重试。"); }
  finally { if (alive) { busy.value = false; stage.value = ""; } }
}
function checkConnection() {
  return perform("检查连接中…", async () => {
    status.value = await generationApi.status(localUrl.value);
    if (!status.value.checkpoints.includes(localModel.value)) localModel.value = status.value.checkpoints[0] ?? "";
    message.value = status.value.message;
  });
}
async function readSavedSettings(initial = false) {
  const next = await generationApi.settings();
  if (!alive) return;
  const changed = JSON.stringify(next.preferences) !== JSON.stringify(savedSettings.value);
  if (initial || changed) {
    provider.value = next.preferences.provider; localUrl.value = next.preferences.local_url; localModel.value = next.preferences.local_model;
    cloudModel.value = useCloudEditor.value ? next.preferences.cloud_reference_model : next.preferences.cloud_model;
    savedSettings.value = { ...next.preferences };
    status.value = { has_key: next.has_key, local_connected: false, checkpoints: [], message: "尚未检查本机连接" };
  } else if (status.value) status.value = { ...status.value, has_key: next.has_key };
}
function currentConfiguration(): GenerationPreferences {
  const current = savedSettings.value || { provider: "local" as const, local_url: "http://127.0.0.1:8188", local_model: "", cloud_model: "", cloud_reference_model: "" };
  const result = { ...current, provider: provider.value, local_url: localUrl.value, local_model: localModel.value };
  if (useCloudEditor.value) result.cloud_reference_model = cloudModel.value;
  else result.cloud_model = cloudModel.value;
  return result;
}
const connectionDirty = computed(() => JSON.stringify(currentConfiguration()) !== JSON.stringify(savedSettings.value));
function saveConnection() { return perform("保存生成选择…", async () => {
  const result = await generationApi.saveSettings(currentConfiguration()); savedSettings.value = { ...result.preferences };
  if (status.value) status.value = { ...status.value, has_key: result.has_key };
  message.value = "服务与模型选择已保存到本机；没有自动提交生成。";
}); }
async function closeConfiguration() {
  configOpen.value = false;
  await perform("读取已保存的图像配置…", () => readSavedSettings(false));
}
function saveKey() {
  return perform("保存密钥中…", async () => {
    const saved = await generationApi.saveKey(apiKey.value.trim());
    apiKey.value = "";
    status.value = { has_key: saved.has_key, local_connected: status.value?.local_connected ?? false, checkpoints: status.value?.checkpoints ?? [], message: "" };
    message.value = "访问令牌已保存在本机凭据库。";
  });
}
function chooseReference() {
  return perform("选择参考图…", async () => { const value = await generationApi.chooseReference(props.petId); if (value) reference.value = value; });
}
function buildPrompt() {
  const subject = prompt.value.trim();
  return target.value === "action"
    ? `${subject}\n像素游戏角色动作条，动作：${actionLabel.value}。同一个角色，从左至右恰好 ${frames.value} 帧，单行等宽格，每格完整身体，各帧角色体量一致，接触地面时共用基线；跳跃、腾空帧保留真实高度，动作自然递进。纯青色 #00FFFF 背景，无文字、无边框、无投影。`
    : `${subject}\n像素游戏角色，单个完整身体，主体居中，脚底基线一致。纯青色 #00FFFF 背景，无文字、无边框、无投影。`;
}
async function loadImportPreview() {
  const current = candidate.value;
  if (!current) return;
  const revision = ++previewRevision;
  const previous = importPreview.value;
  importPreview.value = null; checks.value = [];
  if (previous) await generationApi.discardPreview(previous.preview_id);
  const result = await generationApi.preview(current.id, props.petId, current.target.kind === "action" && normalize.value, removeCyan.value);
  if (!alive || revision !== previewRevision || candidate.value?.id !== current.id) {
    await generationApi.discardPreview(result.preview_id);
    return;
  }
  if (result.pet_id !== props.petId || result.candidate_id !== current.id
    || result.target.kind !== current.target.kind || result.target.frame_count !== current.target.frame_count
    || result.target.action_id !== current.target.action_id || result.target.action_label !== current.target.action_label) {
    await generationApi.discardPreview(result.preview_id);
    throw new Error("预览与当前宠物或生成目标不一致，请重新检查。");
  }
  importPreview.value = result;
}
function refreshImportPreview() {
  if (locked.value || !candidate.value || imported.value) return;
  return perform("准备整理预览…", loadImportPreview);
}
async function generatePrepared() {
  if (!prepared.value) return;
  const task = prepared.value;
  const token = confirmationToken.value || undefined;
  const taskReference = snapshotReferencePreview.value;
  confirmationStep.value = 0;
  await perform("正在生成候选，完成后才能检验…", async () => {
    const result = await generationApi.generate(task.request_id, token, confirmUnknownSubmission.value);
    if (!alive) return;
    candidate.value = result; candidateReferencePreview.value = taskReference;
    checks.value = []; normalize.value = false; removeCyan.value = false; imported.value = false;
    message.value = "候选已保存。请检查原图，再选择整理方式；尺寸正确不代表角色或动作合格。";
    await loadImportPreview();
  });
  prepared.value = null; confirmationToken.value = ""; confirmUnknownSubmission.value = false;
}
async function startGeneration(retryUnconfirmed = false) {
  if (locked.value || !canGenerate.value) return;
  confirmUnknownSubmission.value = retryUnconfirmed;
  await perform("准备生成请求…", async () => {
    prepared.value = null;
    const intended: GenerationTarget = target.value === "action"
      ? { kind: "action", action_id: actionId.value.trim(), action_label: actionLabel.value.trim(), frame_count: frames.value }
      : { kind: "identity", frame_count: 1 };
    snapshotPrompt.value = buildPrompt(); snapshotModel.value = provider.value === "local" ? localModel.value : cloudModel.value.trim();
    snapshotReferencePreview.value = reference.value?.preview_url || "";
    prepared.value = await generationApi.prepare({ pet_id: props.petId, target: intended, provider: provider.value, model: snapshotModel.value,
      prompt: snapshotPrompt.value, reference_id: reference.value?.id,
      width: provider.value === "local" ? (target.value === "action" ? Math.max(256, frames.value * 192) : 512) : 1024,
      height: provider.value === "local" ? (target.value === "action" ? 256 : 512) : target.value === "action" ? 512 : 1024,
      steps: 20, denoise: provider.value === "local" && target.value === "action" ? .35 : .65, local_url: localUrl.value });
  });
  if (!prepared.value) return;
  if (prepared.value.external) confirmationStep.value = 1;
  else await generatePrepared();
}
async function confirmExternal() {
  if (!prepared.value || busy.value) return;
  if (confirmationStep.value === 1) {
    await perform("确认外发范围…", async () => { const result = await generationApi.confirm(prepared.value!.request_id); confirmationToken.value = result.confirmation_token; confirmationStep.value = 2; });
  } else await generatePrepared();
}
function cancelExternal() { confirmationStep.value = 0; prepared.value = null; confirmationToken.value = ""; confirmUnknownSubmission.value = false; }
function requestClose() {
  if (locked.value) return;
  if (prompt.value || apiKey.value || reference.value || connectionDirty.value || (candidate.value && !imported.value)) closing.value = true;
  else emit("close");
}
function importCandidate() {
  if (!candidate.value || !candidateTarget.value || !importPreview.value || !canImport.value) return;
  const c = candidate.value; const intent = candidateTarget.value; const preview = importPreview.value;
  return perform("导入素材中…", async () => {
    let assets: Awaited<ReturnType<typeof generationApi.import>>;
    try { assets = await generationApi.import(c.id, props.petId, preview.preview_id, true); }
    catch (reason) {
      // 失败后的确认已失效；仅重新准备本地预览，绝不重新提交模型请求。
      if (alive) { try { await loadImportPreview(); } catch { importPreview.value = null; checks.value = []; } }
      throw reason;
    }
    if (!alive) return;
    imported.value = true;
    message.value = intent.kind === "identity" ? "主形象已保存。桌面播放需要在动作页继续准备基础动作。" : "动作条已导入，请在互动页播放验收。";
    const warnings = [...new Set(assets.flatMap(asset => asset.warnings))];
    if (warnings.length) message.value += ` ${warnings.join(" ")}`;
    emit("imported");
  });
}
onMounted(() => void perform("读取本机配置…", async () => {
  const [settings, setup] = await Promise.all([generationApi.settings(), runtimeApi.getPetSetupStatus(props.petId)]);
  if (!alive) return;
  savedSettings.value = { ...settings.preferences }; provider.value = settings.preferences.provider;
  localUrl.value = settings.preferences.local_url; localModel.value = settings.preferences.local_model;
  cloudModel.value = useCloudEditor.value ? settings.preferences.cloud_reference_model : settings.preferences.cloud_model;
  status.value = { has_key: settings.has_key, local_connected: false, checkpoints: [], message: "尚未检查本机连接" };
  targetPet.value = setup.pet;
  if (!props.initialIntent?.actionLabel) actionLabel.value = actions.value.find(item => item.id === actionId.value)?.label || actionLabel.value;
}));
</script>

<template>
  <ModalDialog class="image-studio" title="生成素材工作区" :description="`为${petName}生成候选，再检查并导入`" wide :busy="locked || closing" @close="requestClose">
    <div class="studio-layout">
      <div class="studio-fields" :inert="locked || undefined">
        <section class="studio-provider"><div class="studio-connection-row"><h3>生成服务与模型</h3><button class="s-button" type="button" @click="configOpen = true">AI与模型</button></div><p class="s-note">当前选择已从本机配置读取。文本规划、图像模型和免费额度入口可在配置中统一查看。</p><button class="s-button" type="button" :disabled="!connectionDirty" @click="saveConnection">保存本页服务选择</button></section>
        <div><h3>生成方式</h3><div class="studio-segments"><button type="button" :class="{ active: provider === 'local' }" :aria-pressed="provider === 'local'" @click="provider = 'local'">本机 ComfyUI</button><button type="button" :class="{ active: provider === 'modelscope' }" :aria-pressed="provider === 'modelscope'" @click="provider = 'modelscope'">魔搭图像服务</button></div></div>
        <div><h3>生成目标</h3><div class="studio-segments"><button type="button" :class="{ active: target === 'identity' }" :aria-pressed="target === 'identity'" @click="target = 'identity'">主像素形象</button><button type="button" :class="{ active: target === 'action' }" :aria-pressed="target === 'action'" @click="target = 'action'">动作条</button></div><p class="s-note">主形象用于档案与参考；桌面动画需要另外准备动作。</p></div>
        <section v-if="provider === 'local'" class="studio-provider">
          <div class="studio-connection-row">
          <label class="s-field"><span>本机服务地址</span><input v-model="localUrl" aria-label="本机服务地址" placeholder="http://127.0.0.1:8188" /></label>
          <button class="s-button" type="button" @click="checkConnection">检查连接</button>
          </div>
          <p class="s-note" role="status">{{ status?.local_connected ? '服务已连接' : '请先启动本机 ComfyUI，再检查连接。' }}</p>
          <label class="s-field"><span>已装模型</span><AppSelect v-model="localModel" variant="stitch" label="已装模型" :options="status?.checkpoints ?? []" :disabled="!status?.local_connected" placeholder="检查连接后选择" /></label>
          <p class="s-note">当前标准流程适配 SD1.5；生成质量及角色一致性需人工检查。无需按次付费，使用本机算力。</p>
        </section>
        <section v-else class="studio-provider">
          <label class="s-field"><span>访问令牌 · {{ status?.has_key ? '已配置' : '未配置' }}</span><input v-model="apiKey" type="password" autocomplete="off" aria-label="魔搭访问令牌" placeholder="留空使用已保存密钥" /></label><button class="s-button" type="button" :disabled="!apiKey.trim()" @click="saveKey">保存密钥</button>
          <label class="s-field"><span>{{ useCloudEditor ? '参考图编辑模型' : '文生图模型' }}</span><AppSelect v-model="cloudModel" variant="stitch" editable :label="useCloudEditor ? '参考图编辑模型' : '文生图模型'" :options="models" /></label>
          <p class="s-note">需注册并完成官方实名认证。模型与免费配额以账号当日权限为准，额度不足即停止，不自动切换收费服务。</p>
          <a href="https://www.modelscope.cn/docs/model-service/API-Inference/intro" target="_blank" rel="noreferrer">查看官方接入说明</a>
        </section>
        <section><h3>{{ provider === 'modelscope' && target === 'action' ? '角色参考图（必选）' : '参考图（可选）' }}</h3><div v-if="reference" class="studio-reference"><img :src="reference.preview_url" alt="所选参考图" /><span>{{ reference.width }} × {{ reference.height }}</span><button class="s-button quiet" type="button" @click="reference = null">移除</button></div><button class="s-button" type="button" @click="chooseReference"><ImagePlus :size="16" />选择参考图</button><p class="s-note">先在本机读取；在线发送前需要两次确认。给云端主形象添加参考图时，会改用参考图编辑模型。</p></section>
        <div v-if="target === 'action'" class="studio-provider"><label class="s-field"><span>动作类型</span><AppSelect v-model="actionId" variant="stitch" label="动作类型" :options="actionOptions" /></label><label class="s-field"><span>动作名称</span><input v-model="actionLabel" maxlength="40" aria-label="动作名称" /></label><div class="s-field"><span>帧数（1–8）</span><NumberField v-model="frames" :min="1" :max="8" :step="1" :disabled="Boolean(basicFrameCounts[actionId])" label="生成帧数" /><small v-if="basicFrameCounts[actionId]">基础动作固定为 {{ frames }} 帧，与现有图集规格保持一致。</small></div></div>
        <label class="s-field"><span>描述角色与动作</span><textarea v-model="prompt" rows="4" maxlength="8000" placeholder="例如：保留主形象，按当前体态向左移动两步，然后回头。" /><small>完整提示词（含附加画布规则）最多8000字，不会静默截断。</small></label>
      </div>
      <aside class="studio-review">
        <h3>候选检验</h3>
        <template v-if="candidate && candidateTarget?.kind === 'action'">
          <p class="s-note">{{ importPreview ? '当前候选：按下方选项准备的导入预览' : '原始候选：尚未准备导入预览' }}</p>
          <SpriteStripPreview :src="importPreview?.preview_url || candidate.preview_url" :width="importPreview?.width || candidate.width" :height="importPreview?.height || candidate.height" :frame-count="candidateTarget.frame_count" :durations="importPreview?.durations" :reference-src="candidateReferencePreview" :original-src="candidate.preview_url" :label="candidateTarget.action_label || '动作条'" />
        </template>
        <div v-else class="studio-preview"><img v-if="candidate" :src="importPreview?.preview_url || candidate.preview_url" :alt="importPreview ? '按当前整理选项准备的导入预览' : '模型生成的候选原图'" /><template v-else><ImagePlus :size="28" /><strong>暂无候选素材</strong><span>先配置生成参数</span></template></div>
        <p class="s-note">{{ candidate ? `原图 ${candidate.width} × ${candidate.height} · ${candidate.has_transparency ? '含透明像素' : '尚无透明背景'}；目标：${candidateTarget?.kind === 'action' ? candidateTarget.action_label : '主形象'}${importPreview ? `；当前预览 ${importPreview.width} × ${importPreview.height}` : '；尚未准备导入预览'}` : '主形象保留原尺寸；动作条目标为每格 192 × 208，透明背景' }}</p>
        <section class="studio-provider" :aria-disabled="locked || !candidate || imported" :inert="locked || !candidate || imported || undefined"><h3>导入前整理</h3><label v-if="candidateTarget?.kind === 'action'" class="check-row"><input v-model="normalize" type="checkbox" :disabled="locked || !candidate || imported" @change="refreshImportPreview" /><span>按 {{ candidateTarget.frame_count }} 格统一等比缩放至每格 192 × 208，保留帧间位移与接触点变化</span></label><label class="check-row"><input v-model="removeCyan" type="checkbox" :disabled="locked || !candidate || imported" @change="refreshImportPreview" /><span>移除纯青色背景（角色青色细节也可能受影响）</span></label><p class="s-note">原始候选保留。主形象保留原尺寸；动作条统一缩放，不逐帧强制贴底。更改选项后请重新检查当前预览。{{ importPreview?.warnings.join(' ') }}</p></section>
        <section class="studio-provider" :aria-disabled="locked || !importPreview?.can_import || imported" :inert="locked || !importPreview?.can_import || imported || undefined"><h3>人工验收</h3><label v-for="item in requiredChecks" :key="item" class="check-row"><input v-model="checks" type="checkbox" :value="item" :disabled="locked || !importPreview?.can_import || imported" /><span>{{ item }}</span></label></section>
        <p class="s-note">请求超时不代表远端停止生成。再次提交可能消耗另一份额度。</p>
      </aside>
    </div>
    <p v-if="error || targetError" class="s-feedback error" role="alert">{{ error || targetError }}</p><p v-if="message" class="s-feedback" role="status">{{ message }}</p>
    <template #footer><span class="studio-status" role="status">{{ stage || `当前宠物：${petName}` }}</span><button v-if="provider === 'modelscope' && error.includes('上次魔搭提交结果不明确')" class="s-button" type="button" :disabled="locked || !canGenerate" @click="startGeneration(true)">核对后重新提交</button><button class="s-button primary" type="button" :disabled="locked || !canGenerate" @click="startGeneration()"><LoaderCircle v-if="busy" class="spinning" :size="16" /><Sparkles v-else :size="16" />生成候选</button><button class="s-button" type="button" :disabled="locked || !canImport" @click="importCandidate">{{ candidateTarget?.kind === 'action' ? '导入动作条' : '保存为主形象' }}</button></template>
  </ModalDialog>
  <AiSettingsDialog v-if="configOpen" initial-tab="image" @close="closeConfiguration" />
  <ConfirmDialog v-if="closing" title="关闭生成工作区？" description="本次未保存的提示词、服务选择和令牌会放弃；已保存配置和候选原图保留。" confirm-label="关闭工作区" @cancel="closing = false" @confirm="emit('close')" />
  <ConfirmDialog v-if="confirmationStep" :title="confirmationStep === 1 ? '确认发送到魔搭社区？' : '再次确认生成请求？'" :description="confirmUnknownSubmission ? '请确认你已在魔搭核对上次任务。若没有可查询的任务 ID，确认后将重新提交，可能再次消耗额度。' : '已有可查询的任务会继续查询；新提交最多使用一次图像请求，可能消耗平台额度。'" :confirm-label="confirmationStep === 1 ? '确认发送范围' : confirmUnknownSubmission ? '已核对，确认提交' : '确认并继续'" :busy="busy" @cancel="cancelExternal" @confirm="confirmExternal"><div class="studio-consent"><p>接收方：{{ prepared?.destination }}</p><p>模型：{{ snapshotModel }}</p><p>参考图：{{ prepared?.reference_included ? '新提交会发送所选图片' : '不发送图片' }}</p><p class="studio-consent-prompt">{{ snapshotPrompt }}</p></div></ConfirmDialog>
</template>
