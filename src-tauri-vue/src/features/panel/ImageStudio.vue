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
import {
  generationApi,
  type GenerationCandidate,
  type GenerationImportPreview,
  type GenerationIntent,
  type GenerationPreferences,
  type GenerationPreparation,
  type GenerationReference,
  type GenerationStatus,
  type GenerationTarget,
  type ImageProviderId,
} from "../../api/generation";
import { toUserFacingError } from "../../composables/userError";
import "./image-studio.css";

const props = defineProps<{ petId: string; petName: string; initialIntent?: GenerationIntent }>();
const emit = defineEmits<{ close: []; imported: []; busyChanged: [busy: boolean] }>();

const DEFAULT_NEGATIVE = "text, watermark, grid lines, cell border, shadow, extra limbs, duplicate character, blurry, deformed";
const provider = ref<ImageProviderId>("local");
const target = ref<"identity" | "action">(props.initialIntent?.target ?? "identity");
const localUrl = ref("http://127.0.0.1:8188");
const localModel = ref("");
const cloudBaseUrl = ref("");
const cloudModel = ref("");
const customWorkflowJson = ref("");
const steps = ref(24);
const cfg = ref(7);
const denoise = ref(0.55);
const seedText = ref("");
const negativePrompt = ref(DEFAULT_NEGATIVE);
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
const errorCode = ref("");
const candidate = ref<GenerationCandidate | null>(null);
const candidateTarget = computed(() => candidate.value?.target ?? null);
const importPreview = ref<GenerationImportPreview | null>(null);
const imported = ref(false);
const closing = ref(false);
const prepared = ref<GenerationPreparation | null>(null);
const confirmationOpen = ref(false);
const confirmUnknownSubmission = ref(false);
const snapshotPrompt = ref("");
const snapshotModel = ref("");
const snapshotReferencePreview = ref("");
const candidateReferencePreview = ref("");
const normalize = ref(true);
const removeCyan = ref(true);

const providerOptions: { id: ImageProviderId; label: string }[] = [
  { id: "local", label: "本机 ComfyUI" },
  { id: "modelscope", label: "魔搭图像" },
  { id: "openai_compatible", label: "OpenAI 兼容" },
  { id: "gemini", label: "Gemini 生图" },
];

const recommendedModels = computed<string[]>(() => {
  const configured = [savedSettings.value?.cloud_model, savedSettings.value?.cloud_reference_model]
    .filter((m): m is string => Boolean(m && m.trim()));
  const suggestions = provider.value === "gemini"
    ? ["gemini-2.5-flash-image-preview", "gemini-2.0-flash-exp-image-generation"]
    : provider.value === "openai_compatible"
      ? ["gpt-image-1", "dall-e-3"]
      : ["Qwen/Qwen-Image", "Qwen/Qwen-Image-Edit", "Tongyi-MAI/Z-Image-Turbo"];
  return [...new Set([...configured, ...suggestions])];
});

const locked = computed(() => busy.value || confirmationOpen.value || configOpen.value);
const isCloud = computed(() => provider.value !== "local");
const useCloudEditor = computed(() => target.value === "action" || reference.value !== null);
const basicFrameCounts: Record<string, number> = { idle: 6, waving: 4, jumping: 5, "running-left": 8, "running-right": 8 };

function recommendedActionGrid(frameCount: number): { cols: number; rows: number; width: number; height: number } {
  if (frameCount <= 1) return { cols: 1, rows: 1, width: 512, height: 512 };
  if (frameCount === 2) return { cols: 2, rows: 1, width: 1024, height: 512 };
  if (frameCount <= 4) return { cols: 2, rows: 2, width: 1024, height: 1024 };
  if (frameCount <= 6) return { cols: 3, rows: 2, width: 1152, height: 768 };
  return { cols: 4, rows: 2, width: 1024, height: 512 };
}

const targetError = computed(() => {
  if (Array.from(buildPrompt()).length > 8000) return "完整提示词超过 8000 字，请缩短后再生成。";
  if (target.value !== "action") return "";
  if (isCloud.value && !reference.value) return "云端动作建议先选择同一角色的参考图，以保证身份一致。";
  if (!/^[A-Za-z0-9_:-]{1,80}$/.test(actionId.value.trim())) return "动作标识只能使用不超过 80 个英文、数字、短横线、下划线或冒号；动作名称可以使用中文。";
  const label = actionLabel.value.trim();
  if (!label || Array.from(label).length > 40 || /[\u0000-\u001f\u007f-\u009f]/.test(label)) return "请填写 1 到 40 字的动作名称，不要换行。";
  if (!Number.isInteger(frames.value) || frames.value < 1 || frames.value > 8) return "动作帧数必须为 1 到 8 的整数。";
  const required = basicFrameCounts[actionId.value.trim()];
  return required && frames.value !== required ? `这个基础动作需要 ${required} 帧。` : "";
});

const canGenerate = computed(() =>
  !targetError.value &&
  Boolean(prompt.value.trim()) &&
  (provider.value === "local"
    ? Boolean(customWorkflowJson.value.trim() || (status.value?.local_connected && localModel.value))
    : Boolean(status.value?.has_key && cloudModel.value.trim())),
);
const canImport = computed(() => Boolean(candidate.value && importPreview.value?.can_import && !imported.value));
const actions = computed(() => (targetPet.value ? basicActionsFor(targetPet.value) : basicMaterialActions).map(item => ({ id: item.id, label: item.label })));
const actionOptions = computed(() => actions.value.some(item => item.id === actionId.value) ? actions.value : [...actions.value, { id: actionId.value, label: actionLabel.value || "自定义动作" }]);

watch(actionId, value => {
  const found = actions.value.find(a => a.id === value);
  if (found) actionLabel.value = found.label;
  if (basicFrameCounts[value]) frames.value = basicFrameCounts[value];
});
watch(useCloudEditor, (editing) => {
  const nextModel = (editing ? savedSettings.value?.cloud_reference_model : savedSettings.value?.cloud_model) || "";
  if (nextModel) cloudModel.value = nextModel;
});
watch(localUrl, (next, prev) => {
  if (prev && next !== prev && status.value) status.value = { ...status.value, local_connected: false, checkpoints: [] };
});
watch(locked, value => emit("busyChanged", value), { flush: "sync" });

let alive = true;
let previewRevision = 0;

onBeforeUnmount(() => {
  alive = false;
  previewRevision += 1;
  apiKey.value = "";
  emit("busyChanged", false);
  if (importPreview.value) void generationApi.discardPreview(importPreview.value.preview_id).catch(() => {});
});

function extractErrorCode(reason: unknown): string {
  if (reason && typeof reason === "object" && "code" in reason && typeof (reason as { code?: unknown }).code === "string") {
    return (reason as { code: string }).code;
  }
  return "";
}

async function perform(label: string, operation: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  stage.value = label;
  error.value = "";
  errorCode.value = "";
  message.value = "";
  try {
    await operation();
  } catch (reason) {
    if (alive) {
      errorCode.value = extractErrorCode(reason);
      error.value = toUserFacingError(reason, "操作没有完成，请检查配置后重试。");
    }
  } finally {
    if (alive) {
      busy.value = false;
      stage.value = "";
    }
  }
}

async function probeLocalConnection(silent = false) {
  try {
    const checked = await generationApi.status(localUrl.value);
    if (!alive) return;
    status.value = checked;
    if (checked.checkpoints.length && !checked.checkpoints.includes(localModel.value)) {
      localModel.value = checked.checkpoints[0] ?? "";
    }
    if (!silent) message.value = checked.message;
  } catch (reason) {
    if (!silent && alive) error.value = toUserFacingError(reason, "无法连接本机 ComfyUI。");
  }
}

function checkConnection() {
  return perform("检查本机连接…", () => probeLocalConnection(false));
}

async function readSavedSettings(initial = false) {
  const next = await generationApi.settings();
  if (!alive) return;
  const changed = JSON.stringify(next.preferences) !== JSON.stringify(savedSettings.value);
  if (initial || changed) {
    provider.value = next.preferences.provider;
    localUrl.value = next.preferences.local_url;
    localModel.value = next.preferences.local_model;
    cloudBaseUrl.value = next.preferences.cloud_base_url || "";
    customWorkflowJson.value = next.preferences.custom_workflow_json || "";
    steps.value = next.preferences.default_steps ?? 24;
    cfg.value = next.preferences.default_cfg ?? 7;
    denoise.value = next.preferences.default_denoise ?? 0.55;
    cloudModel.value = (useCloudEditor.value ? next.preferences.cloud_reference_model : next.preferences.cloud_model) || next.preferences.cloud_model;
    savedSettings.value = { ...next.preferences };
    status.value = {
      has_key: next.has_key,
      local_connected: status.value?.local_connected ?? false,
      checkpoints: status.value?.checkpoints ?? [],
      message: status.value?.message || "可点击检查本机连接",
    };
  } else if (status.value) {
    status.value = { ...status.value, has_key: next.has_key };
  }
}

function currentConfiguration(): GenerationPreferences {
  const current = savedSettings.value || {
    provider: "local" as ImageProviderId,
    local_url: "http://127.0.0.1:8188",
    local_model: "",
    cloud_model: "",
    cloud_reference_model: "",
    cloud_base_url: "",
    custom_workflow_json: "",
    default_steps: 24,
    default_cfg: 7,
    default_denoise: 0.55,
  };
  const result: GenerationPreferences = {
    ...current,
    provider: provider.value,
    local_url: localUrl.value,
    local_model: localModel.value,
    cloud_base_url: cloudBaseUrl.value.trim(),
    custom_workflow_json: customWorkflowJson.value.trim(),
    default_steps: steps.value,
    default_cfg: cfg.value,
    default_denoise: denoise.value,
  };
  if (useCloudEditor.value) result.cloud_reference_model = cloudModel.value.trim();
  else result.cloud_model = cloudModel.value.trim();
  return result;
}

const connectionDirty = computed(() => JSON.stringify(currentConfiguration()) !== JSON.stringify(savedSettings.value));

function saveConnection() {
  return perform("保存生成配置…", async () => {
    const result = await generationApi.saveSettings(currentConfiguration());
    savedSettings.value = { ...result.preferences };
    if (status.value) status.value = { ...status.value, has_key: result.has_key };
    message.value = "图像服务与高级参数已保存到本机。";
  });
}

async function closeConfiguration() {
  configOpen.value = false;
  await perform("读取已保存的图像配置…", () => readSavedSettings(false));
}

function saveKey() {
  return perform("保存密钥中…", async () => {
    const saved = await generationApi.saveKey(apiKey.value.trim());
    apiKey.value = "";
    status.value = {
      has_key: saved.has_key,
      local_connected: status.value?.local_connected ?? false,
      checkpoints: status.value?.checkpoints ?? [],
      message: status.value?.message ?? "",
    };
    message.value = "访问令牌已加密保存至 Windows 凭据管理器。";
  });
}

function chooseReference() {
  return perform("选择参考图…", async () => {
    const value = await generationApi.chooseReference(props.petId);
    if (value) reference.value = value;
  });
}

function buildPrompt() {
  const subject = prompt.value.trim();
  if (provider.value === "local") {
    // 本机 SD1.5 / CLIP 严格避免叠加中文长句导致 77-token 截断
    return subject;
  }
  const grid = recommendedActionGrid(frames.value);
  return target.value === "action"
    ? `${subject}\n像素角色动作网格（${grid.cols}列×${grid.rows}行，共 ${frames.value} 帧，画布 ${grid.width}×${grid.height}），动作：${actionLabel.value}。同一角色体量一致、动作递进自然，纯青色 #00FFFF 背景，无文字、无格线、无阴影。`
    : `${subject}\n像素角色全身主形象，主体居中留边，纯青色 #00FFFF 背景，无文字、无边框、无投影。`;
}

async function loadImportPreview() {
  const current = candidate.value;
  if (!current) return;
  const revision = ++previewRevision;
  const previous = importPreview.value;
  importPreview.value = null;
  if (previous) await generationApi.discardPreview(previous.preview_id);
  const result = await generationApi.preview(
    current.id,
    props.petId,
    current.target.kind === "action" && normalize.value,
    removeCyan.value,
  );
  if (!alive || revision !== previewRevision || candidate.value?.id !== current.id) {
    await generationApi.discardPreview(result.preview_id);
    return;
  }
  importPreview.value = result;
}

function refreshImportPreview() {
  if (locked.value || !candidate.value || imported.value) return;
  return perform("准备整理预览…", loadImportPreview);
}

async function generatePrepared(token?: string) {
  if (!prepared.value) return;
  const task = prepared.value;
  const taskReference = snapshotReferencePreview.value;
  confirmationOpen.value = false;
  await perform("正在生成候选并整理预览…", async () => {
    const result = await generationApi.generate(task.request_id, token, confirmUnknownSubmission.value);
    if (!alive) return;
    candidate.value = result;
    candidateReferencePreview.value = taskReference;
    normalize.value = result.target.kind === "action";
    removeCyan.value = true;
    imported.value = false;
    message.value = "候选已生成并完成自动抠图对齐，请在右侧质检台检查后导入。";
    await loadImportPreview();
  });
  prepared.value = null;
  confirmUnknownSubmission.value = false;
}

async function startGeneration(retryUnconfirmed = false) {
  if (locked.value || !canGenerate.value) return;
  confirmUnknownSubmission.value = retryUnconfirmed;
  await perform("准备生成请求…", async () => {
    prepared.value = null;
    const intended: GenerationTarget = target.value === "action"
      ? { kind: "action", action_id: actionId.value.trim(), action_label: actionLabel.value.trim(), frame_count: frames.value }
      : { kind: "identity", frame_count: 1 };
    const grid = target.value === "action" ? recommendedActionGrid(frames.value) : { cols: 1, rows: 1, width: 512, height: 512 };
    snapshotPrompt.value = buildPrompt();
    snapshotModel.value = provider.value === "local" ? (localModel.value || "custom-workflow") : cloudModel.value.trim();
    snapshotReferencePreview.value = reference.value?.preview_url || "";
    const parsedSeed = seedText.value.trim() ? Number(seedText.value.trim()) : undefined;
    prepared.value = await generationApi.prepare({
      pet_id: props.petId,
      target: intended,
      provider: provider.value,
      model: snapshotModel.value,
      prompt: snapshotPrompt.value,
      negative_prompt: negativePrompt.value.trim() || DEFAULT_NEGATIVE,
      reference_id: reference.value?.id,
      width: grid.width,
      height: grid.height,
      steps: steps.value,
      cfg: cfg.value,
      denoise: denoise.value,
      seed: Number.isInteger(parsedSeed) && parsedSeed! >= 0 ? parsedSeed : undefined,
      local_url: localUrl.value,
      cloud_base_url: cloudBaseUrl.value.trim() || undefined,
      custom_workflow_json: customWorkflowJson.value.trim() || undefined,
      grid_cols: grid.cols,
      grid_rows: grid.rows,
    });
  });
  if (!prepared.value) return;
  if (prepared.value.external) confirmationOpen.value = true;
  else await generatePrepared();
}

async function confirmAndGenerate() {
  if (!prepared.value || busy.value) return;
  let token = "";
  await perform("确认发送并启动生成…", async () => {
    const confirmed = await generationApi.confirm(prepared.value!.request_id);
    token = confirmed.confirmation_token;
  });
  if (token) await generatePrepared(token);
}

function cancelExternal() {
  confirmationOpen.value = false;
  prepared.value = null;
  confirmUnknownSubmission.value = false;
}

function requestClose() {
  if (locked.value) return;
  if (prompt.value || apiKey.value || reference.value || connectionDirty.value || (candidate.value && !imported.value)) closing.value = true;
  else emit("close");
}

function importCandidate() {
  if (!candidate.value || !candidateTarget.value || !importPreview.value || !canImport.value) return;
  const c = candidate.value;
  const intent = candidateTarget.value;
  const preview = importPreview.value;
  return perform("导入素材中…", async () => {
    try {
      const assets = await generationApi.import(c.id, props.petId, preview.preview_id, true);
      if (!alive) return;
      imported.value = true;
      message.value = intent.kind === "identity" ? "主形象已保存。" : "动作条已导入，可在桌宠互动页播放体验。";
      const warnings = [...new Set(assets.flatMap(asset => asset.warnings))];
      if (warnings.length) message.value += ` ${warnings.join(" ")}`;
      emit("imported");
    } catch (reason) {
      if (alive) {
        try { await loadImportPreview(); } catch { importPreview.value = null; }
      }
      throw reason;
    }
  });
}

onMounted(() => void perform("读取本机配置…", async () => {
  const [settings, setup] = await Promise.all([generationApi.settings(), runtimeApi.getPetSetupStatus(props.petId)]);
  if (!alive) return;
  savedSettings.value = { ...settings.preferences };
  provider.value = settings.preferences.provider;
  localUrl.value = settings.preferences.local_url;
  localModel.value = settings.preferences.local_model;
  cloudBaseUrl.value = settings.preferences.cloud_base_url || "";
  customWorkflowJson.value = settings.preferences.custom_workflow_json || "";
  steps.value = settings.preferences.default_steps ?? 24;
  cfg.value = settings.preferences.default_cfg ?? 7;
  denoise.value = settings.preferences.default_denoise ?? 0.55;
  cloudModel.value = (useCloudEditor.value ? settings.preferences.cloud_reference_model : settings.preferences.cloud_model) || settings.preferences.cloud_model;
  status.value = { has_key: settings.has_key, local_connected: false, checkpoints: [], message: "尚未检查本机连接" };
  targetPet.value = setup.pet;
  if (!props.initialIntent?.actionLabel) actionLabel.value = actions.value.find(item => item.id === actionId.value)?.label || actionLabel.value;
  if (provider.value === "local") await probeLocalConnection(true);
}));
</script>

<template>
  <ModalDialog class="image-studio" title="生成素材工作区" :description="`为${petName}生成主形象或动作条，实时在质检台检查并导入`" wide :busy="locked || closing" @close="requestClose">
    <div class="studio-layout">
      <div class="studio-fields" :inert="locked || undefined">
        <section class="studio-provider">
          <div class="studio-connection-row">
            <h3>图像生成服务</h3>
            <button class="s-button" type="button" @click="configOpen = true">AI 与模型设置</button>
          </div>
          <div class="studio-segments">
            <button v-for="opt in providerOptions" :key="opt.id" type="button" :class="{ active: provider === opt.id }" :aria-pressed="provider === opt.id" @click="provider = opt.id">{{ opt.label }}</button>
          </div>
          <button class="s-button" type="button" :disabled="!connectionDirty" @click="saveConnection">保存服务与高级参数</button>
        </section>

        <div>
          <h3>生成目标</h3>
          <div class="studio-segments">
            <button type="button" :class="{ active: target === 'identity' }" :aria-pressed="target === 'identity'" @click="target = 'identity'">主像素形象</button>
            <button type="button" :class="{ active: target === 'action' }" :aria-pressed="target === 'action'" @click="target = 'action'">动作网格条</button>
          </div>
        </div>

        <section v-if="provider === 'local'" class="studio-provider">
          <div class="studio-connection-row">
            <label class="s-field"><span>本机 ComfyUI 地址</span><input v-model="localUrl" aria-label="本机服务地址" placeholder="http://127.0.0.1:8188" /></label>
            <button class="s-button" type="button" @click="checkConnection">检查连接</button>
          </div>
          <p class="s-note" role="status">{{ status?.local_connected ? `服务已连接（${status.checkpoints.length} 个模型）` : '请启动本机 ComfyUI 后检查连接，或直接导入自定义 Workflow JSON。' }}</p>
          <div class="s-field"><span>已装 Checkpoint</span><AppSelect v-model="localModel" variant="stitch" label="已装模型" :options="status?.checkpoints ?? []" :disabled="!status?.local_connected" placeholder="检查连接后选择" /></div>
        </section>

        <section v-else class="studio-provider">
          <label v-if="provider === 'openai_compatible'" class="s-field">
            <span>兼容接口 Base URL（HTTPS）</span>
            <input v-model="cloudBaseUrl" placeholder="https://api.openai.com/v1" />
          </label>
          <label class="s-field"><span>访问令牌 · {{ status?.has_key ? '已保存' : '未配置' }}</span><input v-model="apiKey" type="password" autocomplete="off" aria-label="云端图像访问令牌" placeholder="留空继续使用已保存密钥" /></label>
          <button class="s-button" type="button" :disabled="!apiKey.trim()" @click="saveKey">保存密钥</button>
          <div class="s-field">
            <span>{{ useCloudEditor ? '参考图编辑模型（支持自由输入）' : '文生图模型（支持自由输入）' }}</span>
            <AppSelect v-model="cloudModel" variant="stitch" editable :label="useCloudEditor ? '参考图编辑模型' : '文生图模型'" :options="recommendedModels" />
          </div>
        </section>

        <section>
          <h3>{{ isCloud && target === 'action' ? '角色参考图（强烈建议）' : '参考图（可选）' }}</h3>
          <div v-if="reference" class="studio-reference"><img :src="reference.preview_url" alt="所选参考图" /><span>{{ reference.width }} × {{ reference.height }}</span><button class="s-button quiet" type="button" @click="reference = null">移除</button></div>
          <button class="s-button" type="button" @click="chooseReference"><ImagePlus :size="16" />{{ reference ? '更换参考图' : '选择参考图' }}</button>
        </section>

        <div v-if="target === 'action'" class="studio-provider">
          <div class="s-field"><span>动作类型</span><AppSelect v-model="actionId" variant="stitch" label="动作类型" :options="actionOptions" /></div>
          <label class="s-field"><span>动作名称</span><input v-model="actionLabel" maxlength="40" aria-label="动作名称" /></label>
          <div class="s-field"><span>帧数（自动按 2×2 / 3×2 / 4×2 合理方格生成）</span><NumberField v-model="frames" :min="1" :max="8" :step="1" :disabled="Boolean(basicFrameCounts[actionId])" label="生成帧数" /></div>
        </div>

        <label class="s-field">
          <span>{{ provider === 'local' ? '正向提示词（本机推荐 40-65 词英文标签）' : '正向提示词' }}</span>
          <textarea v-model="prompt" rows="4" maxlength="8000" :placeholder="provider === 'local' ? 'chibi golden puppy mascot, pixel art sprite, solid cyan background, warm yellow fur...' : '例如：保持主形象不变，向左轻快小跑后停下回望。'" />
        </label>

        <details class="studio-provider">
          <summary>高级参数（负向词 / Steps / CFG / Denoise / Seed / 自定义 ComfyUI Workflow）</summary>
          <label class="s-field"><span>负向提示词（Negative Prompt）</span><textarea v-model="negativePrompt" rows="2" maxlength="3900" /></label>
          <div class="studio-connection-row">
            <label class="s-field"><span>Steps</span><NumberField v-model="steps" :min="1" :max="80" :step="1" label="采样步数" /></label>
            <label class="s-field"><span>CFG</span><NumberField v-model="cfg" :min="1" :max="20" :step="0.5" label="引导系数" /></label>
            <label class="s-field"><span>Denoise</span><NumberField v-model="denoise" :min="0.1" :max="1" :step="0.05" label="重绘幅度" /></label>
            <label class="s-field"><span>Seed（留空随机）</span><input v-model="seedText" placeholder="随机" /></label>
          </div>
          <label v-if="provider === 'local'" class="s-field">
            <span>自定义 ComfyUI Workflow API JSON（可选，支持占位符 &#123;&#123;PROMPT&#125;&#125; / &#123;&#123;NEGATIVE_PROMPT&#125;&#125; / &#123;&#123;SEED&#125;&#125; / &#123;&#123;REFERENCE_IMAGE&#125;&#125;）</span>
            <textarea v-model="customWorkflowJson" rows="4" placeholder="留空使用内置标准流程；可粘贴 Flux / SDXL / IP-Adapter API 导出 JSON" />
          </label>
        </details>
      </div>

      <aside class="studio-review">
        <h3>候选质检台</h3>
        <template v-if="candidate && candidateTarget?.kind === 'action'">
          <SpriteStripPreview
            :src="importPreview?.preview_url || candidate.preview_url"
            :width="importPreview?.width || candidate.width"
            :height="importPreview?.height || candidate.height"
            :frame-count="candidateTarget.frame_count"
            :durations="importPreview?.durations"
            :reference-src="candidateReferencePreview"
            :original-src="candidate.preview_url"
            :label="candidateTarget.action_label || '动作条'"
          />
        </template>
        <div v-else class="studio-preview">
          <img v-if="candidate" :src="importPreview?.preview_url || candidate.preview_url" alt="生成的候选预览" />
          <template v-else><ImagePlus :size="28" /><strong>暂无候选素材</strong><span>填写提示词后点击下方生成</span></template>
        </div>
        <section class="studio-provider" :aria-disabled="locked || !candidate || imported" :inert="locked || !candidate || imported || undefined">
          <h3>整理选项</h3>
          <label v-if="candidateTarget?.kind === 'action'" class="check-row"><input v-model="normalize" type="checkbox" :disabled="locked || !candidate || imported" @change="refreshImportPreview" /><span>按网格切分并等比对齐标准 192×208 体量与脚底基线</span></label>
          <label class="check-row"><input v-model="removeCyan" type="checkbox" :disabled="locked || !candidate || imported" @change="refreshImportPreview" /><span>HSV 智能去青底 + Chroma Despill 消除青色毛边</span></label>
          <p v-if="importPreview?.warnings.length" class="s-note">{{ importPreview.warnings.join(' ') }}</p>
        </section>
      </aside>
    </div>
    <p v-if="error || targetError" class="s-feedback error" role="alert">{{ error || targetError }}</p>
    <p v-if="message" class="s-feedback" role="status">{{ message }}</p>
    <template #footer>
      <span class="studio-status" role="status">{{ stage || `当前宠物：${petName}` }}</span>
      <button v-if="errorCode === 'cloud_submit_unconfirmed'" class="s-button" type="button" :disabled="locked || !canGenerate" @click="startGeneration(true)">核对后重新提交</button>
      <button class="s-button primary" type="button" :disabled="locked || !canGenerate" @click="startGeneration()"><LoaderCircle v-if="busy" class="spinning" :size="16" /><Sparkles v-else :size="16" />生成候选</button>
      <button class="s-button" type="button" :disabled="locked || !canImport" @click="importCandidate">{{ candidateTarget?.kind === 'action' ? '导入动作条' : '保存为主形象' }}</button>
    </template>
  </ModalDialog>
  <AiSettingsDialog v-if="configOpen" initial-tab="image" @close="closeConfiguration" />
  <ConfirmDialog v-if="closing" title="关闭生成工作区？" description="本次未保存的提示词和令牌输入将放弃；已保存配置和候选原图保留。" confirm-label="关闭工作区" @cancel="closing = false" @confirm="emit('close')" />
  <ConfirmDialog
    v-if="confirmationOpen && prepared"
    title="确认本次云端图像请求"
    :description="confirmUnknownSubmission ? '请确认已在平台核对上次任务记录，继续可能消耗新额度。' : '将向所选云端图像服务发送本次提示词与参考图（如有），确认后开始生成。'"
    confirm-label="确认发送并生成"
    :busy="busy"
    @cancel="cancelExternal"
    @confirm="confirmAndGenerate"
  >
    <div class="studio-consent">
      <p>目标服务：{{ prepared.destination }}</p>
      <p>模型：{{ snapshotModel }}</p>
      <p>参考图：{{ prepared.reference_included ? '附带本次参考图' : '不附带图片' }}</p>
    </div>
  </ConfirmDialog>
</template>
