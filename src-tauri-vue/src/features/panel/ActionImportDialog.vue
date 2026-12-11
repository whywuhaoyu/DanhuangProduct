<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Download, ImagePlus, RefreshCw } from "@lucide/vue";
import ModalDialog from "../../components/ModalDialog.vue";
import AppSelect from "../../components/AppSelect.vue";
import SpriteStripPreview from "../../components/SpriteStripPreview.vue";
import { materialToolsApi, type ActionNormalizeOptions, type MaterialCandidate, type MaterialContactSheet, type MaterialNormalization } from "../../api/materialTools";
import { useNativeImageDrop } from "../../composables/nativeImageDrop";
import { toUserFacingError } from "../../composables/userError";
import "./material-tools.css";

const props = defineProps<{ petId: string; actionId?: string; actionLabel?: string; initialPaths?: string[] }>();
const emit = defineEmits<{ close: []; changed: []; busyChanged: [busy: boolean] }>();
const candidate = ref<MaterialCandidate | null>(null);
const normalized = ref<MaterialNormalization | null>(null);
const sheet = ref<MaterialContactSheet | null>(null);
const rows = ref("1");
const columns = ref("8");
const removeCyan = ref("no");
const tolerance = ref(0.28);
const despill = ref(true);
const feather = ref(true);
const clearHoles = ref(false);
const upscaleSmall = ref(false);
const frameOffsets = ref<[number, number][]>([]);
const pending = ref(false);
const error = ref("");
const feedback = ref("");
const tab = ref<"preview" | "compare" | "sheet">("preview");
const target = ref<HTMLElement | null>(null);
let alive = true;
let autoRefreshTimer = 0;

const sheetOnly = computed(() => !props.actionId);
const request = computed(() => ({ pet_id: props.petId, kind: "action" as const, action_id: props.actionId, action_label: props.actionLabel }));
const choices = Array.from({ length: 16 }, (_, i) => ({ id: String(i + 1), label: String(i + 1) }));

function setPending(value: boolean) { pending.value = value; emit("busyChanged", value); }
function fail(reason: unknown) { error.value = toUserFacingError(reason, "素材操作没有完成，请重新读取后重试。"); }

function buildOptions(): ActionNormalizeOptions {
  const chromaEnabled = removeCyan.value === "yes";
  return {
    chroma: {
      enabled: chromaEnabled,
      tolerance: tolerance.value,
      despill: despill.value,
      feather: feather.value,
      clear_enclosed_holes: clearHoles.value,
      target_rgb: null,
    },
    upscale_small: upscaleSmall.value,
    frame_offsets: frameOffsets.value,
  };
}

async function normalize() {
  if (!candidate.value || pending.value) return;
  setPending(true);
  error.value = "";
  try {
    const result = await materialToolsApi.normalize(
      candidate.value.ticket_id,
      Number(rows.value),
      Number(columns.value),
      removeCyan.value === "yes",
      buildOptions(),
    );
    if (alive) normalized.value = result;
  } catch (reason) {
    normalized.value = null;
    fail(reason);
  } finally {
    if (alive) setPending(false);
  }
}

function scheduleAutoNormalize() {
  if (!candidate.value || sheetOnly.value) return;
  window.clearTimeout(autoRefreshTimer);
  autoRefreshTimer = window.setTimeout(() => {
    if (alive && candidate.value && !pending.value) void normalize();
  }, 180);
}

function handleFrameOffset(frameIndex: number, offset: [number, number]) {
  const next = [...frameOffsets.value];
  while (next.length <= frameIndex) next.push([0, 0]);
  next[frameIndex] = offset;
  frameOffsets.value = next;
  scheduleAutoNormalize();
}

async function choose(paths?: string[]) {
  if (pending.value || sheetOnly.value) return;
  setPending(true);
  error.value = "";
  feedback.value = "";
  try {
    const items = paths ? await materialToolsApi.prepare(request.value, paths) : await materialToolsApi.select(request.value);
    if (!alive) {
      if (items.length) void materialToolsApi.discard(items.map(x => x.ticket_id));
      return;
    }
    if (!items.length) return;
    if (candidate.value) await materialToolsApi.discard([candidate.value.ticket_id]);
    if (items.length > 1) await materialToolsApi.discard(items.slice(1).map(x => x.ticket_id));
    candidate.value = items[0];
    normalized.value = null;
    frameOffsets.value = [];
    columns.value = String(Math.min(16, Math.max(1, items[0].frames || 8)));
    rows.value = "1";
  } catch (reason) {
    fail(reason);
  } finally {
    if (alive) setPending(false);
  }
  if (alive && candidate.value) await normalize();
}

const { dragOver } = useNativeImageDrop({
  target,
  enabled: () => !pending.value && !sheetOnly.value,
  actionOnly: true,
  onDrop: choose,
  onError: message => { error.value = message; },
});

async function commit() {
  if (!candidate.value || !normalized.value || pending.value) return;
  setPending(true);
  error.value = "";
  try {
    const result = await materialToolsApi.commit([candidate.value.ticket_id], true);
    if (!alive) return;
    if (result.imported.length) {
      candidate.value = null;
      emit("changed");
      emit("close");
    } else {
      normalized.value = null;
      error.value = (result.failures.map(x => x.message).join("；") || "没有素材导入。") + " 请重新选择素材。";
    }
  } catch (reason) {
    fail(reason);
  } finally {
    if (alive) setPending(false);
  }
}

async function loadSheet() {
  if (pending.value) return;
  setPending(true);
  error.value = "";
  try {
    const result = await materialToolsApi.contactSheet(props.petId);
    if (alive) sheet.value = result;
  } catch (reason) {
    fail(reason);
  } finally {
    if (alive) setPending(false);
  }
}

async function exportSheet() {
  if (pending.value) return;
  setPending(true);
  error.value = "";
  try {
    const result = await materialToolsApi.exportContactSheet(props.petId);
    if (alive) feedback.value = result.saved ? "联系表已导出为 PNG。" : "未选择保存位置。";
  } catch (reason) {
    fail(reason);
  } finally {
    if (alive) setPending(false);
  }
}

watch([rows, columns, removeCyan, tolerance, despill, feather, clearHoles, upscaleSmall], scheduleAutoNormalize);

onMounted(() => {
  if (sheetOnly.value) {
    tab.value = "sheet";
    void loadSheet();
  } else if (props.initialPaths?.length) {
    void choose(props.initialPaths);
  }
});

onBeforeUnmount(() => {
  alive = false;
  window.clearTimeout(autoRefreshTimer);
  emit("busyChanged", false);
  if (candidate.value) void materialToolsApi.discard([candidate.value.ticket_id]).catch(() => {});
});
</script>

<template>
  <ModalDialog class="material-dialog material-normalize" :title="sheetOnly ? '逐帧联系表' : '动作条导入与质检'" :busy="pending" wide @close="emit('close')">
    <div ref="target" class="material-normalize-body" :class="{ 'material-drop-active': dragOver }">
      <p v-if="error" class="material-error" role="alert">{{ error }}</p>
      <p v-if="feedback" class="material-note" role="status">{{ feedback }}</p>
      <div v-if="!sheetOnly" class="material-config">
        <div class="material-config-target" :title="`${actionLabel || actionId} · ${candidate?.frames || '待选择'} 帧`">
          <span>目标动作</span>
          <strong>{{ actionLabel || actionId }}</strong>
          <small v-if="candidate">{{ normalized?.candidate.frames || candidate.frames }} 帧</small>
        </div>
        <div class="material-select-field">
          <span>网格行数</span>
          <AppSelect variant="stitch" label="网格行数" v-model="rows" :disabled="pending || !candidate" :options="choices" />
        </div>
        <div class="material-select-field">
          <span>网格列数（上限 16）</span>
          <AppSelect variant="stitch" label="网格列数" v-model="columns" :disabled="pending || !candidate" :options="choices" />
        </div>
        <div class="material-select-field">
          <span>去底方式</span>
          <AppSelect variant="stitch" label="去底方式" v-model="removeCyan" :disabled="pending || !candidate" :options="[{ id: 'no', label: '保留原有透明底' }, { id: 'yes', label: '智能青幕抠图 + 去溢色' }]" />
        </div>
        <button class="pet-button" type="button" :disabled="pending" @click="choose()"><ImagePlus :size="16" />{{ candidate ? '更换动作条' : '选择动作条' }}</button>
        <button class="pet-button" type="button" :disabled="pending || !candidate" @click="normalize"><RefreshCw :size="16" />刷新预览</button>
        <div v-if="candidate" class="material-chroma-bar">
          <label v-if="removeCyan === 'yes'" class="material-inline-control">
            <span>抠图容差 {{ Math.round(tolerance * 100) }}%</span>
            <input v-model.number="tolerance" type="range" min="0.08" max="0.55" step="0.02" :disabled="pending" />
          </label>
          <label v-if="removeCyan === 'yes'" class="material-inline-check"><input v-model="despill" type="checkbox" :disabled="pending" /><span>去青色溢色</span></label>
          <label v-if="removeCyan === 'yes'" class="material-inline-check"><input v-model="feather" type="checkbox" :disabled="pending" /><span>边缘柔化</span></label>
          <label v-if="removeCyan === 'yes'" class="material-inline-check"><input v-model="clearHoles" type="checkbox" :disabled="pending" /><span>清除臂间封闭空洞</span></label>
          <label class="material-inline-check"><input v-model="upscaleSmall" type="checkbox" :disabled="pending" /><span>小图等比放大对齐体量</span></label>
        </div>
        <p>支持 PNG / WebP，拖入区域自动切分并实时播放预览；修改行列或抠图选项后自动刷新，原文件保持不变。</p>
      </div>

      <nav class="material-view-tabs" aria-label="预览方式">
        <div>
          <button v-if="!sheetOnly" class="pet-button" type="button" :class="{ active: tab === 'preview' }" @click="tab = 'preview'">动画质检台</button>
          <button v-if="!sheetOnly" class="pet-button" type="button" :class="{ active: tab === 'compare' }" @click="tab = 'compare'">处理前后</button>
          <button class="pet-button" type="button" :class="{ active: tab === 'sheet' }" @click="tab = 'sheet'">逐帧联系表</button>
        </div>
        <button v-if="sheetOnly" class="pet-button" type="button" :disabled="pending || !sheet?.groups.length" @click="exportSheet"><Download :size="16" />导出 PNG</button>
      </nav>

      <SpriteStripPreview
        v-if="candidate && normalized && tab === 'preview'"
        :src="normalized.candidate.preview_url"
        :width="normalized.candidate.width"
        :height="normalized.candidate.height"
        :frame-count="normalized.candidate.frames"
        :original-src="candidate.preview_url"
        :label="actionLabel || actionId || '动作条'"
        editable-offsets
        :frame-offsets="frameOffsets"
        @update-frame-offset="handleFrameOffset"
      />

      <div v-if="candidate && tab === 'compare'" class="material-compare">
        <section>
          <h3>处理前 · {{ candidate.width }}×{{ candidate.height }}</h3>
          <div class="material-checker"><img :src="candidate.preview_url" alt="导入前的动作原图" /></div>
        </section>
        <section>
          <h3>标准化预览 · 每帧 192×208</h3>
          <div class="material-checker">
            <img v-if="normalized" :src="normalized.candidate.preview_url" alt="标准化后的候选动作条" />
            <span v-else>正在刷新预览…</span>
          </div>
        </section>
      </div>

      <template v-if="tab === 'sheet'">
        <section v-if="normalized" class="material-frame-group">
          <h3>{{ actionLabel }} · {{ normalized.frames.length }} 帧</h3>
          <div class="material-frames">
            <figure v-for="frame in normalized.frames" :key="frame.index">
              <figcaption>第 {{ frame.index + 1 }} 帧</figcaption>
              <img :src="frame.data_url" :alt="`第 ${frame.index + 1} 帧`" />
            </figure>
          </div>
        </section>
        <section v-for="group in sheet?.groups || []" :key="group.action_id" class="material-frame-group">
          <h3>{{ group.label }} · {{ group.frames.length }} 帧</h3>
          <div class="material-frames">
            <figure v-for="frame in group.frames" :key="frame.index">
              <figcaption>第 {{ frame.index + 1 }} 帧</figcaption>
              <img :src="frame.data_url" :alt="`${group.label}第 ${frame.index + 1} 帧`" />
            </figure>
          </div>
        </section>
      </template>

      <p v-if="!candidate && !sheetOnly" class="material-empty">选择或拖入动作条，可直接在质检台播放动画、开启洋葱皮和调整逐帧位置。</p>
      <p v-if="sheetOnly && !pending && !sheet?.groups.length" class="material-empty">暂无可展示的动作帧。</p>
      <ul v-if="normalized?.warnings.length || sheet?.warnings.length" class="material-warnings">
        <li v-for="warning in normalized?.warnings || sheet?.warnings" :key="warning">{{ warning }}</li>
      </ul>
    </div>
    <template #footer>
      <span class="material-note">{{ sheetOnly ? 'PNG 按上方动作顺序逐行排列。' : '每帧统一规范为 192×208，原文件保持不变。' }}</span>
      <div>
        <button class="pet-button" type="button" :disabled="pending" @click="emit('close')">{{ sheetOnly ? '关闭' : '取消' }}</button>
        <button v-if="!sheetOnly" class="pet-button primary" type="button" :disabled="pending || !normalized" @click="commit">{{ pending ? '处理中…' : '确认导入并替换' }}</button>
      </div>
    </template>
  </ModalDialog>
</template>

<style scoped>
.material-select-field { display: flex; flex-direction: column; gap: 4px; min-width: 112px; }
.material-select-field > span { font-size: 12px; color: var(--v4-muted); }
.material-chroma-bar { grid-column: 1 / -1; display: flex; flex-wrap: wrap; align-items: center; gap: 10px 16px; padding-top: 6px; border-top: 1px dashed var(--v4-line); }
.material-inline-control, .material-inline-check { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; color: var(--v4-text); }
</style>
