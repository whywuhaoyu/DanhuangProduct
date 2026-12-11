<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { ImageOff, RefreshCw } from "@lucide/vue";
import { runtimeApi } from "../api/runtime";
import type { ActionSpec, PetManifest } from "../types/runtime";

const props = withDefaults(
  defineProps<{
    manifest: PetManifest;
    actionId: string;
    scale?: number;
    speed?: number;
    opacity?: number;
    loop?: boolean;
    alphaHitTest?: boolean;
  }>(),
  { scale: 0.7, speed: 1, opacity: 1, loop: false, alphaHitTest: false },
);

type HitRegion = { x: number; y: number; width: number; height: number };
const emit = defineEmits<{ finished: [actionId: string]; shape: [regions: HitRegion[]] }>();
const decodedAssets = new Map<string, HTMLImageElement>();
const shapeCache = new Map<string, HitRegion[]>();
const HIT_BLOCK = 6;
let shapeRevision = 0;

function computeCoarseRegions(image: HTMLImageElement, frameIndex: number, row: number, cellW: number, cellH: number, scale: number): HitRegion[] {
  const width = Math.max(1, Math.ceil(cellW * scale));
  const height = Math.max(1, Math.ceil(cellH * scale));
  const cols = Math.max(1, Math.ceil(width / HIT_BLOCK));
  const rows = Math.max(1, Math.ceil(height / HIT_BLOCK));
  const canvas = document.createElement("canvas");
  canvas.width = cols;
  canvas.height = rows;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) return [{ x: 0, y: 0, width, height }];
  context.imageSmoothingEnabled = false;
  context.drawImage(image, frameIndex * cellW, row * cellH, cellW, cellH, 0, 0, cols, rows);
  const pixels = context.getImageData(0, 0, cols, rows).data;
  const regions: HitRegion[] = [];
  let previous = new Map<string, HitRegion>();
  for (let r = 0; r < rows; r++) {
    const current = new Map<string, HitRegion>();
    for (let c = 0; c < cols;) {
      if (pixels[(r * cols + c) * 4 + 3] < 16) { c++; continue; }
      const start = c++;
      while (c < cols && pixels[(r * cols + c) * 4 + 3] >= 16) c++;
      const rx = start * HIT_BLOCK;
      const rw = Math.min(width - rx, (c - start) * HIT_BLOCK);
      const ry = r * HIT_BLOCK;
      const rh = Math.min(height - ry, HIT_BLOCK);
      const key = `${rx}:${rw}`;
      const old = previous.get(key);
      if (old) {
        old.height = Math.min(height - old.y, old.height + rh);
        current.set(key, old);
      } else {
        const region = { x: rx, y: ry, width: rw, height: rh };
        regions.push(region);
        current.set(key, region);
      }
    }
    previous = current;
  }
  return regions.length ? regions : [{ x: 0, y: 0, width, height }];
}

async function updateShape() {
  if (!props.alphaHitTest || !assetUrl.value) return;
  const revision = ++shapeRevision;
  const url = assetUrl.value;
  const row = action.value.row ?? 0;
  const qScale = Math.round(props.scale * 50) / 50;
  const cacheKey = `${url}|${action.value.id}|${row}|${frame.value}|${qScale}`;
  const cached = shapeCache.get(cacheKey);
  if (cached) {
    emit("shape", cached);
    return;
  }
  let image = decodedAssets.get(url);
  try {
    if (!image) {
      image = new Image();
      image.src = url;
      await image.decode();
      decodedAssets.set(url, image);
    }
    if (revision !== shapeRevision) return;
    const regions = computeCoarseRegions(
      image,
      frame.value,
      row,
      props.manifest.cell_width,
      props.manifest.cell_height,
      props.scale,
    );
    if (shapeCache.size > 400) shapeCache.clear();
    shapeCache.set(cacheKey, regions);
    emit("shape", regions);
  } catch {
    emit("shape", [{
      x: 0,
      y: 0,
      width: Math.ceil(props.manifest.cell_width * props.scale),
      height: Math.ceil(props.manifest.cell_height * props.scale),
    }]);
  }
}

const assetCache = new Map<string, string>();
const assetUrl = ref("");
const frame = ref(0);
const loadError = ref("");
const loading = ref(false);
let frameTimer = 0;
let loadToken = 0;
let assetManifest: PetManifest | null = null;

const action = computed<ActionSpec>(() => {
  const requested = props.manifest.actions.find(item => item.id === props.actionId && item.playable);
  return (
    requested ??
    props.manifest.actions.find(item => item.id === "idle" && item.playable) ??
    props.manifest.actions[0]
  );
});

const stageStyle = computed(() => ({
  width: `${props.manifest.cell_width * props.scale}px`,
  height: `${props.manifest.cell_height * props.scale}px`,
  opacity: String(props.opacity),
}));

const spriteStyle = computed(() => {
  const row = action.value.row ?? 0;
  return {
    width: `${props.manifest.cell_width}px`,
    height: `${props.manifest.cell_height}px`,
    backgroundImage: assetUrl.value ? `url("${assetUrl.value}")` : "none",
    backgroundPosition: `${-frame.value * props.manifest.cell_width}px ${-row * props.manifest.cell_height}px`,
    transform: `scale(${props.scale})`,
  };
});

const recoveryLabel = computed(() => {
  if (loadError.value) return "素材未加载，点击重试";
  if (!action.value.asset_path) return "当前动作没有可播放素材";
  return "正在读取素材…";
});

function stopTimer() {
  window.clearTimeout(frameTimer);
}

function scheduleFrame() {
  stopTimer();
  const current = action.value;
  const duration = current.durations[frame.value] ?? current.durations[0] ?? 180;
  frameTimer = window.setTimeout(() => {
    const next = frame.value + 1;
    if (next >= Math.max(1, current.frame_count)) {
      if (!props.loop && !isContinuousAction(current.id)) {
        // 非循环动作停在末帧先通知宿主切换，彻底消除末帧闪回第 0 帧
        emit("finished", current.id);
        return;
      }
      frame.value = 0;
      emit("finished", current.id);
    } else {
      frame.value = next;
    }
    scheduleFrame();
  }, Math.max(34, duration / Math.max(0.2, props.speed)));
}

function isContinuousAction(actionId: string) {
  return ["idle", "running", "running-left", "running-right"].includes(actionId);
}

async function loadActionAsset() {
  stopTimer();
  const token = ++loadToken;
  if (assetManifest !== props.manifest) {
    assetCache.clear();
    decodedAssets.clear();
    shapeCache.clear();
    assetManifest = props.manifest;
  }
  frame.value = 0;
  loadError.value = "";
  loading.value = true;
  const path = action.value.asset_path;
  if (!path) {
    assetUrl.value = "";
    loading.value = false;
    scheduleFrame();
    return;
  }
  const cached = assetCache.get(path);
  if (cached) {
    assetUrl.value = cached;
    loading.value = false;
    scheduleFrame();
    return;
  }
  try {
    const asset = await runtimeApi.getRuntimeAsset(path);
    if (token !== loadToken) return;
    assetCache.set(path, asset.data_url);
    assetUrl.value = asset.data_url;
  } catch (reason) {
    if (token !== loadToken) return;
    assetUrl.value = "";
    loadError.value = reason instanceof Error ? reason.message : String(reason);
  }
  if (token === loadToken) {
    loading.value = false;
    scheduleFrame();
  }
}

watch(() => [props.actionId, props.manifest], loadActionAsset, { immediate: true });
watch(() => props.speed, () => {
  if (!loading.value) scheduleFrame();
});
watch(() => [assetUrl.value, frame.value, props.scale, action.value], updateShape, { flush: "post" });
onBeforeUnmount(() => { shapeRevision++; loadToken++; stopTimer(); });
</script>

<template>
  <div
    class="sprite-stage"
    :style="stageStyle"
    :aria-label="`${manifest.pet.display_name} - ${action.label}`"
  >
    <div v-if="assetUrl" class="sprite-canvas" :style="spriteStyle" />
    <button
      v-else
      class="sprite-fallback"
      type="button"
      :title="loadError || recoveryLabel"
      @click="loadActionAsset"
    >
      <ImageOff v-if="loadError" :size="18" />
      <RefreshCw v-else :size="18" :class="{ spinning: loading }" />
      <span>{{ recoveryLabel }}</span>
    </button>
  </div>
</template>
