<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ChevronLeft, ChevronRight, Pause, Play } from "@lucide/vue";

const props = withDefaults(defineProps<{
  src: string; width: number; height: number; frameCount: number;
  label: string; referenceSrc?: string; originalSrc?: string; durations?: number[];
}>(), { referenceSrc: "", originalSrc: "", durations: () => [] });

const frame = ref(0), playing = ref(false), originalSize = ref(false), slow = ref(false);
const stage = ref<HTMLElement | null>(null), stageWidth = ref(0), loaded = ref(false), loadError = ref("");
let timer = 0, observer: ResizeObserver | undefined;
const valid = computed(() => Boolean(props.src) && Number.isInteger(props.frameCount) && props.frameCount >= 1 && props.frameCount <= 8 && Number.isFinite(props.width) && props.width > 0 && Number.isFinite(props.height) && props.height > 0);
const cellWidth = computed(() => props.width / Math.max(1, props.frameCount));
const timed = computed(() => props.durations.length === props.frameCount && props.durations.every(value => Number.isFinite(value) && value > 0));
const durations = computed(() => Array.from({ length: valid.value ? props.frameCount : 0 }, (_, index) => timed.value ? props.durations[index] : 180));
const duration = computed(() => durations.value[frame.value] ?? 180);
const scale = computed(() => originalSize.value ? 1 : Math.min(1, Math.max(1, stageWidth.value - 24) / cellWidth.value, 236 / props.height));
const sizeLabel = computed(() => `${Number(cellWidth.value.toFixed(2))} × ${props.height}`);
const imageStyle = computed(() => ({ "--strip-image": `url(${JSON.stringify(props.src)})` }));

function stopTimer() { window.clearTimeout(timer); }
function schedule() {
  stopTimer();
  if (!playing.value || !loaded.value || !valid.value || props.frameCount < 2) return;
  timer = window.setTimeout(() => {
    frame.value = (frame.value + 1) % props.frameCount;
    schedule();
  }, Math.max(16, duration.value / (slow.value ? .3 : 1)));
}
function select(index: number) { if (!valid.value || !loaded.value) return; playing.value = false; frame.value = (index + props.frameCount) % props.frameCount; }
function imageLoaded(event: Event) {
  const image = event.target as HTMLImageElement;
  if (image.naturalWidth !== props.width || image.naturalHeight !== props.height) {
    loaded.value = false; playing.value = false; loadError.value = "图片尺寸与预览信息不一致，请重新准备候选。";
    return;
  }
  loaded.value = true; loadError.value = ""; schedule();
}
function imageFailed() { loaded.value = false; playing.value = false; loadError.value = "图片未能加载，请重新准备候选。"; }
function frameBox(index: number, factor: number) {
  return {
    width: `${cellWidth.value * factor}px`, height: `${props.height * factor}px`,
    backgroundPosition: `${-index * cellWidth.value * factor}px 0`,
    backgroundSize: `${props.width * factor}px ${props.height * factor}px`,
  };
}
function thumbnailScale() { return Math.min(60 / cellWidth.value, 64 / props.height); }
watch(() => [props.src, props.width, props.height, props.frameCount], () => {
  stopTimer(); frame.value = 0; playing.value = false; loaded.value = false; loadError.value = "";
}, { flush: "sync" });
watch([playing, slow, () => props.durations], schedule, { deep: true });
onMounted(() => {
  if (!stage.value) return;
  observer = new ResizeObserver(entries => { stageWidth.value = entries[0]?.contentRect.width || 0; });
  observer.observe(stage.value);
});
onBeforeUnmount(() => { stopTimer(); observer?.disconnect(); });
</script>

<template>
  <section class="strip-review" :style="imageStyle" :aria-label="`${label}逐帧审查`">
    <div class="strip-review-compare">
      <section class="strip-review-reference">
        <p class="strip-review-heading" role="heading" aria-level="5">本次角色参考</p>
        <div class="strip-review-reference-image strip-review-checker">
          <img v-if="referenceSrc" :src="referenceSrc" alt="本次生成实际使用的角色参考图" />
          <p v-else>本次任务未提供可预览的参考图</p>
        </div>
        <p>对照外观、配色与身体比例</p>
      </section>
      <section class="strip-review-current">
        <header><p class="strip-review-heading" role="heading" aria-level="5">第 {{ frame + 1 }} 帧 / 共 {{ frameCount }} 帧</p><span>{{ sizeLabel }} 像素</span></header>
        <div ref="stage" class="strip-review-stage strip-review-checker" :class="{ 'original-size': originalSize }" tabindex="0" :aria-label="`${label}当前帧，可用左右方向键逐帧查看`" @keydown.left.prevent="select(frame - 1)" @keydown.right.prevent="select(frame + 1)">
          <div v-if="valid" class="strip-review-frame" :style="frameBox(frame, scale)" role="img" :aria-label="`${label}第${frame + 1}帧`" />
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
        <p class="strip-review-timing">{{ timed ? '预计导入时序' : '默认节奏' }} · 当前帧 {{ duration }} 毫秒{{ slow ? ' · 慢速仅用于检查' : '' }}</p>
      </section>
    </div>
    <div v-if="valid" class="strip-review-sequence">
      <header><p class="strip-review-heading" role="heading" aria-level="5">动作序列</p><span>点击任意帧暂停检查</span></header>
      <div class="strip-review-thumbnails" role="group" aria-label="逐帧选择">
        <button v-for="index in frameCount" :key="index" type="button" :aria-label="`查看第${index}帧`" :aria-pressed="frame === index - 1" :disabled="!loaded" @click="select(index - 1)">
          <span class="strip-review-thumb-image strip-review-checker"><span class="strip-review-frame" :style="frameBox(index - 1, thumbnailScale())" /></span>
          <span>第 {{ index }} 帧</span>
        </button>
      </div>
    </div>
    <details v-if="originalSrc" class="strip-review-original"><summary>查看原始生成整图</summary><p>这是模型返回的原图；上方显示当前候选，整理后请重新检查。</p><div class="strip-review-checker"><img :src="originalSrc" :alt="`${label}模型返回的原始整图`" /></div></details>
  </section>
</template>

<style scoped>
.strip-review { min-width: 0; display: flex; flex-direction: column; gap: 16px; color: var(--v4-text); font: 400 14px/22px var(--v4-font); container-type: inline-size; }
.strip-review *, .strip-review *::before, .strip-review *::after { box-sizing: border-box; }
.strip-review p { margin: 0; }
.strip-review p.strip-review-heading { font: 600 14px/22px var(--v4-font); color: var(--v4-text); }
.strip-review p, .strip-review header > span { color: var(--v4-muted); font-size: 12px; line-height: 18px; overflow-wrap: anywhere; }
.strip-review-compare { display: grid; grid-template-columns: minmax(120px, .7fr) minmax(0, 2fr); gap: 16px; }
.strip-review-reference, .strip-review-current { min-width: 0; display: flex; flex-direction: column; gap: 10px; }
.strip-review-checker { background-color: var(--v4-control); background-image: repeating-conic-gradient(var(--v4-line) 0% 25%, transparent 0% 50%); background-size: 16px 16px; }
.strip-review-reference-image { min-height: 160px; flex: 1; display: flex; align-items: center; justify-content: center; padding: 12px; border: 1px solid var(--ui-container-line, var(--v4-line)); border-radius: var(--v4-control-radius); overflow: hidden; }
.strip-review-reference-image img { display: block; width: 100%; max-height: 208px; object-fit: contain; image-rendering: pixelated; }
.strip-review-current > header, .strip-review-sequence > header { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 4px 12px; }
.strip-review-stage { position: relative; min-width: 0; min-height: 236px; display: flex; align-items: center; justify-content: center; padding: 12px; border: 1px solid var(--ui-container-line, var(--v4-line)); border-radius: var(--v4-control-radius); overflow: auto; }
.strip-review-stage.original-size { max-height: 320px; justify-content: safe center; align-items: safe center; }
.strip-review-frame { display: block; flex: none; background-image: var(--strip-image); background-repeat: no-repeat; image-rendering: pixelated; }
.strip-review-probe { position: absolute; width: 1px; height: 1px; opacity: 0; pointer-events: none; }
.strip-review-controls, .strip-review-transport, .strip-review-options { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; min-width: 0; }
.strip-review-controls { justify-content: space-between; }
.strip-review button { min-width: 38px; min-height: 38px; display: inline-flex; align-items: center; justify-content: center; gap: 4px; padding: 7px 10px; border: 1px solid var(--v4-line); border-radius: var(--v4-control-radius); background: var(--v4-control); color: var(--v4-text); font: inherit; cursor: pointer; }
.strip-review button:hover:not(:disabled) { background: var(--v4-hover); }
.strip-review button:disabled { opacity: .5; cursor: default; }
.strip-review button[aria-pressed="true"] { border-color: var(--v4-primary); background: var(--v4-surface); }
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
.strip-review p.strip-review-error { color: var(--s-danger); }
@container (max-width: 460px) { .strip-review-compare { grid-template-columns: minmax(0, 1fr); } .strip-review-reference-image { min-height: 112px; max-height: 140px; } .strip-review-reference-image img { max-height: 116px; } }
</style>
