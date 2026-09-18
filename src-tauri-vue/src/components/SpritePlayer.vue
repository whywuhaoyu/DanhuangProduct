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
let shapeRevision = 0;

async function updateShape() {
  if (!props.alphaHitTest || !assetUrl.value) return;
  const revision = ++shapeRevision;
  const url = assetUrl.value;
  let image = decodedAssets.get(url);
  try {
    if (!image) {
      image = new Image();
      image.src = url;
      await image.decode();
      decodedAssets.set(url, image);
    }
    if (revision !== shapeRevision) return;
    const width = Math.max(1, Math.ceil(props.manifest.cell_width * props.scale));
    const height = Math.max(1, Math.ceil(props.manifest.cell_height * props.scale));
    const canvas = document.createElement("canvas");
    canvas.width = width; canvas.height = height;
    const context = canvas.getContext("2d", { willReadFrequently: true });
    if (!context) return;
    context.drawImage(image, frame.value * props.manifest.cell_width, (action.value.row ?? 0) * props.manifest.cell_height, props.manifest.cell_width, props.manifest.cell_height, 0, 0, width, height);
    const pixels = context.getImageData(0, 0, width, height).data;
    const regions: HitRegion[] = [];
    let previous = new Map<string, HitRegion>();
    for (let y = 0; y < height; y++) {
      const current = new Map<string, HitRegion>();
      for (let x = 0; x < width;) {
        if (pixels[(y * width + x) * 4 + 3] < 24) { x++; continue; }
        const start = x++;
        while (x < width && pixels[(y * width + x) * 4 + 3] >= 24) x++;
        const key = `${start}:${x - start}`;
        const old = previous.get(key);
        const region = old ?? { x: start, y, width: x - start, height: 0 };
        region.height++;
        if (!old) regions.push(region);
        current.set(key, region);
      }
      previous = current;
    }
    // Blank or corrupt frames keep a reachable recovery area instead of disappearing.
    emit("shape", regions.length ? regions : [{ x: 0, y: 0, width, height }]);
  } catch {
    emit("shape", [{ x: 0, y: 0, width: Math.ceil(props.manifest.cell_width * props.scale), height: Math.ceil(props.manifest.cell_height * props.scale) }]);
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
  const requested = props.manifest.actions.find(
    (item) => item.id === props.actionId && item.playable,
  );
  return (
    requested ??
    props.manifest.actions.find((item) => item.id === "idle" && item.playable) ??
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
      frame.value = 0;
      emit("finished", current.id);
      if (!props.loop && !isContinuousAction(current.id)) return;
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

watch(
  () => [props.actionId, props.manifest, props.speed],
  loadActionAsset,
  { immediate: true },
);

watch(() => [assetUrl.value, frame.value, props.scale, action.value], updateShape, { flush: "post" });
onBeforeUnmount(() => { shapeRevision++; loadToken++; stopTimer(); });
</script>

<template>
  <div
    class="sprite-stage"
    :style="stageStyle"
    :title="loadError ? '素材未加载，可点击重试' : action.label"
  >
    <div v-if="assetUrl" class="sprite-frame" :style="spriteStyle" />
    <button
      v-else
      class="sprite-recovery"
      type="button"
      :disabled="loading || !action.asset_path"
      :aria-label="recoveryLabel"
      @click="loadActionAsset"
    >
      <ImageOff :size="22" aria-hidden="true" />
      <span>{{ recoveryLabel }}</span>
      <RefreshCw v-if="loadError" :size="14" aria-hidden="true" />
    </button>
  </div>
</template>
