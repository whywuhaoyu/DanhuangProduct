<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { Heart } from "@lucide/vue";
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
  }>(),
  { scale: 0.7, speed: 1, opacity: 1, loop: false },
);

const emit = defineEmits<{ finished: [actionId: string] }>();
const assetCache = new Map<string, string>();
const assetUrl = ref("");
const frame = ref(0);
const loadError = ref("");
let frameTimer = 0;
let loadToken = 0;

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
  const token = ++loadToken;
  frame.value = 0;
  loadError.value = "";
  const path = action.value.asset_path;
  if (!path) {
    assetUrl.value = "";
    scheduleFrame();
    return;
  }
  const cached = assetCache.get(path);
  if (cached) {
    assetUrl.value = cached;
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
  scheduleFrame();
}

watch(
  () => [props.actionId, props.manifest.pet.id, props.speed],
  loadActionAsset,
  { immediate: true },
);

onBeforeUnmount(stopTimer);
</script>

<template>
  <div class="sprite-stage" :style="stageStyle" :title="loadError || action.label">
    <div v-if="assetUrl" class="sprite-frame" :style="spriteStyle" />
    <div v-else class="sprite-placeholder" aria-hidden="true">
      <Heart :size="52" />
      <strong>{{ manifest.pet.display_name.slice(0, 1) }}</strong>
    </div>
  </div>
</template>
