<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ChevronLeft, ChevronRight, Crosshair, Layers, Pause, Play } from "@lucide/vue";

type StageBackdrop = "checker" | "light" | "dark" | "desktop";

const props = withDefaults(defineProps<{
  src: string;
  width: number;
  height: number;
  frameCount: number;
  label: string;
  referenceSrc?: string;
  originalSrc?: string;
  durations?: number[];
  editableOffsets?: boolean;
  frameOffsets?: [number, number][];
}>(), {
  referenceSrc: "",
  originalSrc: "",
  durations: () => [],
  editableOffsets: false,
  frameOffsets: () => [],
});

const emit = defineEmits<{
  updateFrameOffset: [frameIndex: number, offset: [number, number]];
  updateFrameDuration: [frameIndex: number, ms: number];
}>();

const frame = ref(0);
const playing = ref(false);
const originalSize = ref(false);
const slow = ref(false);
const backdrop = ref<StageBackdrop>("checker");
const onionSkin = ref(false);
const showGuides = ref(true);
const localDurations = ref<number[]>([]);
const stage = ref<HTMLElement | null>(null);
const stageWidth = ref(280);
const loaded = ref(false);
const loadError = ref("");
let timer = 0;
let observer: ResizeObserver | undefined;

const backdropOptions: { id: StageBackdrop; label: string }[] = [
  { id: "checker", label: "棋盘格" },
  { id: "light", label: "浅灰" },
  { id: "dark", label: "纯黑" },
  { id: "desktop", label: "模拟桌面" },
];

const valid = computed(() =>
  Boolean(props.src) &&
  Number.isInteger(props.frameCount) &&
  props.frameCount >= 1 &&
  props.frameCount <= 16 &&
  Number.isFinite(props.width) &&
  props.width > 0 &&
  Number.isFinite(props.height) &&
  props.height > 0,
);
const cellWidth = computed(() => props.width / Math.max(1, props.frameCount));
const timed = computed(() =>
  props.durations.length === props.frameCount &&
  props.durations.every(value => Number.isFinite(value) && value > 0),
);
const durations = computed(() =>
  Array.from({ length: valid.value ? props.frameCount : 0 }, (_, index) => {
    const overridden = localDurations.value[index];
    if (Number.isFinite(overridden) && overridden > 0) return overridden;
    return timed.value ? props.durations[index] : 180;
  }),
);
const duration = computed(() => durations.value[frame.value] ?? 180);
const effectiveStageWidth = computed(() => (stageWidth.value > 32 ? stageWidth.value : 280));
const scale = computed(() =>
  originalSize.value
    ? 1
    : Math.min(1, Math.max(0.25, (effectiveStageWidth.value - 24) / cellWidth.value), 236 / props.height),
);
const sizeLabel = computed(() => `${Number(cellWidth.value.toFixed(2))} × ${props.height}`);
const imageStyle = computed(() => ({ "--strip-image": `url(${JSON.stringify(props.src)})` }));
const previousFrame = computed(() => (frame.value - 1 + props.frameCount) % Math.max(1, props.frameCount));
const currentOffset = computed<[number, number]>(() => props.frameOffsets[frame.value] ?? [0, 0]);

function stopTimer() { window.clearTimeout(timer); }
function schedule() {
  stopTimer();
  if (!playing.value || !loaded.value || !valid.value || props.frameCount < 2) return;
  timer = window.setTimeout(() => {
    frame.value = (frame.value + 1) % props.frameCount;
    schedule();
  }, Math.max(16, duration.value / (slow.value ? 0.3 : 1)));
}
function select(index: number) {
  if (!valid.value || !loaded.value) return;
  playing.value = false;
  frame.value = (index + props.frameCount) % props.frameCount;
}
function imageLoaded(event: Event) {
  const image = event.target as HTMLImageElement;
  if (image.naturalWidth !== props.width || image.naturalHeight !== props.height) {
    loaded.value = false;
    playing.value = false;
    loadError.value = "图片尺寸与预览信息不一致，请重新准备候选。";
    return;
  }
  loaded.value = true;
  loadError.value = "";
  schedule();
}
function imageFailed() {
  loaded.value = false;
  playing.value = false;
  loadError.value = "图片未能加载，请重新准备候选。";
}
function frameBox(index: number, factor: number) {
  return {
    width: `${cellWidth.value * factor}px`,
    height: `${props.height * factor}px`,
    backgroundPosition: `${-index * cellWidth.value * factor}px 0`,
    backgroundSize: `${props.width * factor}px ${props.height * factor}px`,
  };
}
function thumbnailScale() {
  return Math.min(60 / cellWidth.value, 64 / props.height);
}
function nudgeOffset(dx: number, dy: number) {
  const [x, y] = currentOffset.value;
  emit("updateFrameOffset", frame.value, [
    Math.max(-96, Math.min(96, x + dx)),
    Math.max(-96, Math.min(96, y + dy)),
  ]);
}
function updateDuration(event: Event) {
  const raw = Number((event.target as HTMLInputElement).value);
  if (!Number.isFinite(raw)) return;
  const clamped = Math.max(40, Math.min(1200, Math.round(raw)));
  const next = [...durations.value];
  next[frame.value] = clamped;
  localDurations.value = next;
  emit("updateFrameDuration", frame.value, clamped);
}

watch(() => [props.src, props.width, props.height, props.frameCount], () => {
  stopTimer();
  frame.value = 0;
  playing.value = false;
  loaded.value = false;
  loadError.value = "";
  localDurations.value = [];
}, { flush: "sync" });
watch([playing, slow, durations], schedule, { deep: true });
onMounted(() => {
  if (!stage.value) return;
  const initial = stage.value.clientWidth;
  if (initial > 32) stageWidth.value = initial;
  observer = new ResizeObserver(entries => {
    const nextWidth = entries[0]?.contentRect.width || 0;
    if (nextWidth > 32) stageWidth.value = nextWidth;
  });
  observer.observe(stage.value);
});
onBeforeUnmount(() => {
  stopTimer();
  observer?.disconnect();
});
</script>

<template>
  <section class="strip-review" :style="imageStyle" :aria-label="`${label}逐帧质检台`">
    <div class="strip-review-compare">
      <section class="strip-review-reference">
        <p class="strip-review-heading" role="heading" aria-level="5">本次角色参考</p>
        <div class="strip-review-reference-image" :class="`bg-${backdrop}`">
          <img v-if="referenceSrc" :src="referenceSrc" alt="本次生成实际使用的角色参考图" />
          <p v-else>本次任务未提供可预览的参考图</p>
        </div>
        <p>对照外观、配色与身体比例</p>
      </section>
      <section class="strip-review-current">
        <header>
          <p class="strip-review-heading" role="heading" aria-level="5">第 {{ frame + 1 }} 帧 / 共 {{ frameCount }} 帧</p>
          <span>{{ sizeLabel }} 像素</span>
        </header>
        <div class="strip-review-toolbar" role="toolbar" aria-label="质检底色与辅助线">
          <div class="strip-review-backdrops" role="group" aria-label="预览底色">
            <button
              v-for="item in backdropOptions"
              :key="item.id"
              type="button"
              :aria-pressed="backdrop === item.id"
              @click="backdrop = item.id"
            >
              {{ item.label }}
            </button>
          </div>
          <div class="strip-review-overlays">
            <button
              type="button"
              :disabled="frameCount < 2"
              :aria-pressed="onionSkin"
              title="半透明叠显上一帧，检查动作连贯与重心漂移"
              @click="onionSkin = !onionSkin"
            >
              <Layers :size="15" />洋葱皮
            </button>
            <button
              type="button"
              :aria-pressed="showGuides"
              title="显示 206px 脚底基线与水平中轴参考线"
              @click="showGuides = !showGuides"
            >
              <Crosshair :size="15" />基线参考
            </button>
          </div>
        </div>
        <div
          ref="stage"
          class="strip-review-stage"
          :class="[`bg-${backdrop}`, { 'original-size': originalSize }]"
          tabindex="0"
          :aria-label="`${label}当前帧，可用左右方向键逐帧查看`"
          @keydown.left.prevent="select(frame - 1)"
          @keydown.right.prevent="select(frame + 1)"
        >
          <div v-if="valid" class="strip-review-stage-frame" :style="{ width: `${cellWidth * scale}px`, height: `${props.height * scale}px` }">
            <div
              v-if="onionSkin && frameCount > 1"
              class="strip-review-frame strip-review-onion"
              :style="frameBox(previousFrame, scale)"
              aria-hidden="true"
            />
            <div class="strip-review-frame" :style="frameBox(frame, scale)" role="img" :aria-label="`${label}第${frame + 1}帧`" />
            <div v-if="showGuides" class="strip-review-guides" aria-hidden="true">
              <span class="guide-axis-x" />
              <span class="guide-baseline" :style="{ bottom: `${Math.max(0, (props.height - 206) * scale)}px` }" />
            </div>
          </div>
          <p v-else>候选帧信息不完整，暂时无法逐帧查看。</p>
          <img v-if="valid" :key="`${width}:${height}:${frameCount}`" class="strip-review-probe" :src="src" alt="" @load="imageLoaded" @error="imageFailed" />
        </div>
        <p v-if="loadError" class="strip-review-error" role="alert">{{ loadError }}</p>
        <div class="strip-review-controls">
          <div class="strip-review-transport" role="group" aria-label="播放与逐帧控制">
            <button type="button" :disabled="!loaded || !valid || frameCount < 2" aria-label="上一帧" @click="select(frame - 1)"><ChevronLeft :size="16" /><span>上一帧</span></button>
            <button type="button" class="strip-review-play" :disabled="!loaded || !valid || frameCount < 2" :aria-pressed="playing" @click="playing = !playing"><Pause v-if="playing" :size="16" /><Play v-else :size="16" />{{ playing ? '暂停' : '播放' }}</button>
            <button type="button" :disabled="!loaded || !valid || frameCount < 2" aria-label="下一帧" @click="select(frame + 1)"><span>下一帧</span><ChevronRight :size="16" /></button>
          </div>
          <div class="strip-review-options" role="group" aria-label="查看尺寸与速度">
            <button type="button" :aria-pressed="originalSize" @click="originalSize = !originalSize">{{ originalSize ? '原尺寸 1:1' : '适应查看' }}</button>
            <button type="button" :aria-pressed="slow" @click="slow = !slow">{{ slow ? '慢速 0.3×' : '原速 1×' }}</button>
          </div>
        </div>
        <div class="strip-review-micro-bar">
          <p class="strip-review-timing">{{ timed ? '预计导入时序' : '默认节奏' }} · 当前帧 {{ duration }} ms{{ slow ? ' · 慢速预览' : '' }}</p>
          <div v-if="editableOffsets" class="strip-review-nudge" aria-label="当前帧位置与时长微调">
            <span>偏移 ({{ currentOffset[0] }}, {{ currentOffset[1] }})</span>
            <button type="button" aria-label="左移2像素" @click="nudgeOffset(-2, 0)">←</button>
            <button type="button" aria-label="右移2像素" @click="nudgeOffset(2, 0)">→</button>
            <button type="button" aria-label="上移2像素" @click="nudgeOffset(0, -2)">↑</button>
            <button type="button" aria-label="下移2像素" @click="nudgeOffset(0, 2)">↓</button>
            <label class="strip-review-ms"><span>时长</span><input type="number" :value="duration" min="40" max="1200" step="10" @change="updateDuration" /><span>ms</span></label>
          </div>
        </div>
      </section>
    </div>
    <div v-if="valid" class="strip-review-sequence">
      <header><p class="strip-review-heading" role="heading" aria-level="5">动作序列</p><span>点击任意帧暂停检查</span></header>
      <div class="strip-review-thumbnails" role="group" aria-label="逐帧选择">
        <button v-for="index in frameCount" :key="index" type="button" :aria-label="`查看第${index}帧`" :aria-pressed="frame === index - 1" :disabled="!loaded" @click="select(index - 1)">
          <span class="strip-review-thumb-image" :class="`bg-${backdrop}`"><span class="strip-review-frame" :style="frameBox(index - 1, thumbnailScale())" /></span>
          <span>第 {{ index }} 帧</span>
        </button>
      </div>
    </div>
    <details v-if="originalSrc" class="strip-review-original"><summary>查看原始生成整图</summary><p>这是模型返回的原图；上方显示当前整理后候选。</p><div :class="`bg-${backdrop}`"><img :src="originalSrc" :alt="`${label}模型返回的原始整图`" /></div></details>
  </section>
</template>

<style scoped>
.strip-review { min-width: 0; display: flex; flex-direction: column; gap: 14px; color: var(--v4-text); font: 400 14px/22px var(--v4-font); container-type: inline-size; }
.strip-review *, .strip-review *::before, .strip-review *::after { box-sizing: border-box; }
.strip-review p { margin: 0; }
.strip-review p.strip-review-heading { font: 600 14px/22px var(--v4-font); color: var(--v4-text); }
.strip-review p, .strip-review header > span { color: var(--v4-muted); font-size: 12px; line-height: 18px; overflow-wrap: anywhere; }
.strip-review-compare { display: grid; grid-template-columns: minmax(120px, .7fr) minmax(0, 2fr); gap: 16px; }
.strip-review-reference, .strip-review-current { min-width: 0; display: flex; flex-direction: column; gap: 10px; }
.bg-checker { background-color: var(--v4-control); background-image: repeating-conic-gradient(var(--v4-line) 0% 25%, transparent 0% 50%); background-size: 16px 16px; }
.bg-light { background: #e8ecf0; }
.bg-dark { background: #14171c; }
.bg-desktop { background: linear-gradient(135deg, #2b4360 0%, #4b6f86 48%, #c9a787 100%); }
.strip-review-toolbar { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 8px; }
.strip-review-backdrops, .strip-review-overlays { display: flex; flex-wrap: wrap; gap: 6px; }
.strip-review-toolbar button { min-height: 30px; min-width: 0; padding: 3px 9px; font-size: 12px; line-height: 18px; }
.strip-review-reference-image { min-height: 160px; flex: 1; display: flex; align-items: center; justify-content: center; padding: 12px; border: 1px solid var(--ui-container-line, var(--v4-line)); border-radius: var(--v4-control-radius); overflow: hidden; }
.strip-review-reference-image img { display: block; width: 100%; max-height: 208px; object-fit: contain; image-rendering: pixelated; }
.strip-review-current > header, .strip-review-sequence > header { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 4px 12px; }
.strip-review-stage { position: relative; min-width: 0; min-height: 236px; display: flex; align-items: center; justify-content: center; padding: 12px; border: 1px solid var(--ui-container-line, var(--v4-line)); border-radius: var(--v4-control-radius); overflow: auto; }
.strip-review-stage.original-size { max-height: 320px; justify-content: safe center; align-items: safe center; }
.strip-review-stage-frame { position: relative; flex: none; }
.strip-review-frame { display: block; flex: none; background-image: var(--strip-image); background-repeat: no-repeat; image-rendering: pixelated; }
.strip-review-onion { position: absolute; inset: 0; opacity: 0.3; filter: hue-rotate(175deg) saturate(1.2); pointer-events: none; }
.strip-review-guides { position: absolute; inset: 0; pointer-events: none; }
.guide-axis-x { position: absolute; top: 0; bottom: 0; left: 50%; width: 1px; background: rgb(224 90 71 / 55%); }
.guide-baseline { position: absolute; left: 0; right: 0; height: 1px; background: rgb(42 157 143 / 85%); box-shadow: 0 0 0 1px rgb(255 255 255 / 35%); }
.strip-review-probe { position: absolute; width: 1px; height: 1px; opacity: 0; pointer-events: none; }
.strip-review-controls, .strip-review-transport, .strip-review-options { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; min-width: 0; }
.strip-review-controls { justify-content: space-between; }
.strip-review-micro-bar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; }
.strip-review-nudge { display: inline-flex; flex-wrap: wrap; align-items: center; gap: 4px; font-size: 12px; color: var(--v4-muted); }
.strip-review-nudge button { min-width: 28px; min-height: 28px; padding: 0 6px; font-size: 12px; }
.strip-review-ms { display: inline-flex; align-items: center; gap: 4px; margin-left: 4px; }
.strip-review-ms input { width: 64px; height: 28px; padding: 0 6px; border: 1px solid var(--v4-line); border-radius: 6px; background: var(--v4-control); color: var(--v4-text); font-size: 12px; }
.strip-review button { min-width: 38px; min-height: 38px; display: inline-flex; align-items: center; justify-content: center; gap: 4px; padding: 7px 10px; border: 1px solid var(--v4-line); border-radius: var(--v4-control-radius); background: var(--v4-control); color: var(--v4-text); font: inherit; cursor: pointer; }
.strip-review button:hover:not(:disabled) { background: var(--v4-hover); }
.strip-review button:disabled { opacity: .5; cursor: default; }
.strip-review button[aria-pressed="true"] { border-color: var(--v4-primary); background: var(--v4-surface); font-weight: 600; }
.strip-review button.strip-review-play { background: var(--v4-primary); color: var(--v4-on-primary); border-color: var(--v4-primary); }
.strip-review button:focus-visible, .strip-review-stage:focus-visible, .strip-review-original summary:focus-visible { outline: 2px solid var(--v4-primary); outline-offset: 2px; }
.strip-review-thumbnails { display: grid; grid-template-columns: repeat(auto-fit, minmax(72px, 1fr)); gap: 8px; margin-top: 10px; }
.strip-review-thumbnails > button { min-width: 0; flex-direction: column; padding: 6px; gap: 6px; font-size: 12px; line-height: 18px; }
.strip-review-thumb-image { width: 100%; min-height: 68px; display: flex; align-items: center; justify-content: center; overflow: hidden; border-radius: 4px; }
.strip-review-original { min-width: 0; border-top: 1px solid var(--v4-line); padding-top: 10px; }
.strip-review-original summary { min-height: 38px; align-content: center; cursor: pointer; }
.strip-review-original p { margin: 4px 0 10px; }
.strip-review-original > div { overflow: auto; max-height: 320px; border: 1px solid var(--ui-container-line, var(--v4-line)); border-radius: var(--v4-control-radius); padding: 10px; }
.strip-review :is(.strip-review-thumb-image) { border-radius: min(4px, var(--v4-control-radius)); }
:global(:root[data-panel-corner="custom"] .strip-review :is(.strip-review-reference-image, .strip-review-stage, .strip-review-original > div)) { border-radius: var(--panel-corner); }
.strip-review-original img { display: block; max-width: 100%; max-height: 300px; margin: 0 auto; object-fit: contain; image-rendering: pixelated; }
.strip-review p.strip-review-error { color: var(--dn-danger, #c84630); }
@container (max-width: 460px) { .strip-review-compare { grid-template-columns: minmax(0, 1fr); } .strip-review-reference-image { min-height: 112px; max-height: 140px; } .strip-review-reference-image img { max-height: 116px; } }
</style>
