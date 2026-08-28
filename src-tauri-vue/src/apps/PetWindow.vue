<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  availableMonitors,
  currentMonitor,
  getCurrentWindow,
  PhysicalPosition,
  primaryMonitor,
} from "@tauri-apps/api/window";
import SpritePlayer from "../components/SpritePlayer.vue";
import { isTauri, runtimeApi } from "../api/runtime";
import type { PetManifest, RuntimeSummary } from "../types/runtime";

const manifest = ref<PetManifest | null>(null);
const runtime = ref<RuntimeSummary | null>(null);
const actionId = ref("idle");
const speech = ref("");
const dragging = ref(false);
const roaming = ref(false);
const ready = ref(false);
const appWindow = getCurrentWindow();
const unlisteners: UnlistenFn[] = [];
let speechTimer = 0;
let talkTimer = 0;
let roamTimer = 0;
let idleTimer = 0;
let movementTimer = 0;
let roamToken = 0;
let lastInteractionAt = 0;
let previousPosition: PhysicalPosition | null = null;

const settings = computed(() => runtime.value?.settings);
const bubbleStyle = computed(() => ({
  "--bubble-fill": settings.value?.bubble_fill ?? "#fffaf0",
  "--bubble-outline": settings.value?.bubble_outline ?? "#d59a4d",
  "--bubble-text": settings.value?.bubble_text ?? "#473629",
}));

async function load() {
  const [summary, nextManifest] = await Promise.all([
    runtimeApi.getRuntimeSummary(),
    runtimeApi.getPetManifest(),
  ]);
  runtime.value = summary;
  manifest.value = nextManifest;
  actionId.value = "idle";
  ready.value = true;
  if (
    isTauri() &&
    summary.settings.position_x !== null &&
    summary.settings.position_y !== null
  ) {
    await appWindow.setPosition(
      new PhysicalPosition(summary.settings.position_x, summary.settings.position_y),
    );
  }
  scheduleTalk();
  scheduleRoam();
  scheduleIdleAction();
}

function showSpeech(text: string) {
  const clean = text.trim();
  if (!clean) return;
  speech.value = clean;
  window.clearTimeout(speechTimer);
  speechTimer = window.setTimeout(
    () => (speech.value = ""),
    (settings.value?.bubble_duration ?? 5) * 1000,
  );
}

function playAction(requested: string) {
  if (!manifest.value) return;
  let next = requested;
  if (requested === "running") next = "running-right";
  if (!manifest.value.actions.some((action) => action.id === next && action.playable)) {
    next = "idle";
  }
  actionId.value = next;
}

function finishAction(finished: string) {
  if (!["idle", "running-left", "running-right"].includes(finished)) {
    actionId.value = "idle";
  }
}

async function startDrag(event: PointerEvent) {
  if (event.button !== 0 || !isTauri() || roaming.value) return;
  roamToken += 1;
  dragging.value = true;
  lastInteractionAt = Date.now();
  scheduleTalk();
  try {
    previousPosition = await appWindow.outerPosition();
    await runtimeApi.recordInteraction("interaction");
    await appWindow.startDragging();
  } catch {
    dragging.value = false;
  }
}

async function finishDrag() {
  if (!dragging.value) return;
  dragging.value = false;
  window.clearTimeout(movementTimer);
  if (!roaming.value) actionId.value = "idle";
  await saveCurrentPosition().catch(() => undefined);
}

async function saveCurrentPosition() {
  if (!isTauri()) return;
  const position = await appWindow.outerPosition();
  const nextPosition = await keepPositionVisible(position);
  if (nextPosition.x !== position.x || nextPosition.y !== position.y) {
    await appWindow.setPosition(nextPosition);
  }
  await runtimeApi.savePetPosition(nextPosition.x, nextPosition.y);
}

async function keepPositionVisible(position: PhysicalPosition) {
  if (!settings.value?.keep_on_screen) return position;
  const [size, current, primary, monitors] = await Promise.all([
    appWindow.outerSize(),
    currentMonitor(),
    primaryMonitor(),
    availableMonitors(),
  ]);
  const target = monitors.find((monitor) => {
    const monitorPosition = monitor.position;
    const monitorSize = monitor.size;
    return position.x >= monitorPosition.x
      && position.x < monitorPosition.x + monitorSize.width
      && position.y >= monitorPosition.y
      && position.y < monitorPosition.y + monitorSize.height;
  }) ?? current ?? primary;
  if (!target) return position;

  const padding = 8;
  const minX = target.position.x + padding;
  const minY = target.position.y + padding;
  const maxX = Math.max(minX, target.position.x + target.size.width - size.width - padding);
  const maxY = Math.max(minY, target.position.y + target.size.height - size.height - padding);
  return new PhysicalPosition(
    Math.min(Math.max(position.x, minX), maxX),
    Math.min(Math.max(position.y, minY), maxY),
  );
}

function markMovement(position: PhysicalPosition) {
  if (previousPosition) {
    const delta = position.x - previousPosition.x;
    if (Math.abs(delta) > 1) playAction(delta < 0 ? "running-left" : "running-right");
  }
  previousPosition = position;
  window.clearTimeout(movementTimer);
  movementTimer = window.setTimeout(async () => {
    if (!roaming.value) actionId.value = "idle";
    dragging.value = false;
    await saveCurrentPosition().catch(() => undefined);
  }, 220);
}

async function openQuickMenu(event: MouseEvent) {
  event.preventDefault();
  if (!isTauri()) return;
  await runtimeApi.showQuickMenu(event.screenX, event.screenY);
}

async function petDoubleClick() {
  const name = manifest.value?.pet.display_name ?? "我";
  const phrases = [
    `好呀，${name}在这里。`,
    "主人，我听见你啦。",
    "忙累了就停一会儿，我陪你。",
    "今天也想跟在主人旁边。",
  ];
  lastInteractionAt = Date.now();
  scheduleTalk();
  showSpeech(phrases[Math.floor(Math.random() * phrases.length)]);
  playAction("waving");
  await runtimeApi.recordInteraction("talk").catch(() => undefined);
}

function scheduleTalk() {
  window.clearTimeout(talkTimer);
  if (!settings.value?.talk_enabled) return;
  const interval = Math.max(20, settings.value.talk_interval) * 1000;
  const quietPeriod = Math.max(0, settings.value.talk_after_interaction_delay) * 1000;
  const quietRemaining = Math.max(0, quietPeriod - (Date.now() - lastInteractionAt));
  talkTimer = window.setTimeout(() => {
    if (!dragging.value && !roaming.value && Date.now() - lastInteractionAt >= quietPeriod) {
      const phrases = [
        "主人，记得喝口水。",
        "我在桌边，不会打扰你。",
        "肩膀放松一点吧。",
        "做完这一小段就休息一下。",
      ];
      showSpeech(phrases[Math.floor(Math.random() * phrases.length)]);
    }
    scheduleTalk();
  }, Math.max(interval, quietRemaining));
}

function scheduleIdleAction() {
  window.clearTimeout(idleTimer);
  const delay = Math.max(5, settings.value?.idle_action_interval ?? 45) * 1000;
  idleTimer = window.setTimeout(() => {
    if (!dragging.value && !roaming.value && manifest.value) {
      const candidates = manifest.value.actions.filter(
        (action) =>
          action.playable &&
          !action.id.startsWith("running") &&
          !["idle", "failed", "crying", "angry"].includes(action.id),
      );
      if (candidates.length) {
        playAction(candidates[Math.floor(Math.random() * candidates.length)].id);
      }
    }
    scheduleIdleAction();
  }, delay);
}

function scheduleRoam() {
  window.clearTimeout(roamTimer);
  if (!settings.value?.roam_enabled || !isTauri()) return;
  roamTimer = window.setTimeout(async () => {
    await roamOnce().catch(() => undefined);
    scheduleRoam();
  }, Math.max(3, settings.value.roam_interval) * 1000);
}

async function roamOnce() {
  if (!settings.value || dragging.value || roaming.value) return;
  const token = ++roamToken;
  const [position, size, current, primary, monitors] = await Promise.all([
    appWindow.outerPosition(),
    appWindow.outerSize(),
    currentMonitor(),
    primaryMonitor(),
    availableMonitors(),
  ]);
  if (!current || !monitors.length) return;
  const canChangeMonitor =
    settings.value.multi_monitor_roam && !settings.value.roam_current_monitor_only;
  const targetMonitor = canChangeMonitor
    ? monitors[Math.floor(Math.random() * monitors.length)]
    : current;
  const padding = 8;
  const minX = targetMonitor.position.x + padding;
  const maxX = Math.max(minX, targetMonitor.position.x + targetMonitor.size.width - size.width - padding);
  const minY = targetMonitor.position.y + padding;
  const maxY = Math.max(minY, targetMonitor.position.y + targetMonitor.size.height - size.height - padding);
  const isPrimary = primary?.name === targetMonitor.name;
  const edgeOnly =
    !settings.value.roam_allow_center &&
    ((isPrimary && settings.value.primary_monitor_edge_only) ||
      (!isPrimary && !settings.value.secondary_monitor_full_roam));
  let targetX = edgeOnly
    ? Math.random() > 0.5
      ? minX
      : maxX
    : randomBetween(minX, maxX);
  let targetY = randomBetween(minY, maxY);

  if (targetMonitor.name === current.name) {
    const limit = settings.value.roam_distance;
    const dx = targetX - position.x;
    const dy = targetY - position.y;
    const distance = Math.hypot(dx, dy);
    if (distance > limit) {
      targetX = Math.round(position.x + (dx / distance) * limit);
      targetY = Math.round(position.y + (dy / distance) * limit);
    }
  }

  const distance = Math.hypot(targetX - position.x, targetY - position.y);
  if (distance < 10) return;
  const steps = Math.min(
    180,
    Math.max(10, Math.ceil(distance / Math.max(3, settings.value.roam_speed * 3))),
  );
  roaming.value = true;
  playAction(targetX < position.x ? "running-left" : "running-right");
  for (let step = 1; step <= steps; step += 1) {
    if (token !== roamToken || dragging.value) break;
    const progress = step / steps;
    const eased = progress * (2 - progress);
    const x = Math.round(position.x + (targetX - position.x) * eased);
    const y = Math.round(position.y + (targetY - position.y) * eased);
    await appWindow.setPosition(new PhysicalPosition(x, y));
    await delay(28);
  }
  roaming.value = false;
  actionId.value = "idle";
  if (token === roamToken) {
    await runtimeApi.recordInteraction("roam").catch(() => undefined);
    await saveCurrentPosition();
  }
}

function randomBetween(minimum: number, maximum: number) {
  return Math.round(minimum + Math.random() * Math.max(0, maximum - minimum));
}

function delay(milliseconds: number) {
  return new Promise((resolve) => window.setTimeout(resolve, milliseconds));
}

onMounted(async () => {
  await load();
  if (!isTauri()) return;
  unlisteners.push(
    await appWindow.onMoved(({ payload }) => markMovement(payload)),
    await listen<{ actionId: string }>("pet-action", ({ payload }) => playAction(payload.actionId)),
    await listen<{ text: string }>("pet-speech", ({ payload }) => showSpeech(payload.text)),
    await listen<PetManifest>("pet-manifest-changed", ({ payload }) => {
      manifest.value = payload;
      actionId.value = "idle";
    }),
    await listen("runtime-changed", async () => {
      runtime.value = await runtimeApi.getRuntimeSummary();
      scheduleTalk();
      scheduleRoam();
      scheduleIdleAction();
    }),
  );
});

onBeforeUnmount(() => {
  roamToken += 1;
  [speechTimer, talkTimer, roamTimer, idleTimer, movementTimer].forEach(window.clearTimeout);
  unlisteners.forEach((unlisten) => unlisten());
});
</script>

<template>
  <main
    class="pet-surface"
    :class="[`bubble-${settings?.bubble_style ?? 'thought'}`, { moving: dragging || roaming }]"
    :style="bubbleStyle"
    @contextmenu="openQuickMenu"
  >
    <div v-if="speech" class="pet-speech" aria-live="polite">
      {{ speech }}
      <i aria-hidden="true" />
    </div>
    <button
      v-if="manifest && ready"
      class="pet-hit-area"
      type="button"
      :aria-label="`拖动${manifest.pet.display_name}，双击互动，右键打开菜单`"
      @pointerdown="startDrag"
      @pointerup="finishDrag"
      @pointercancel="finishDrag"
      @dblclick.stop="petDoubleClick"
    >
      <SpritePlayer
        :manifest="manifest"
        :action-id="actionId"
        :scale="settings?.scale ?? 0.7"
        :speed="settings?.animation_speed ?? 1"
        :opacity="settings?.opacity ?? 1"
        :loop="actionId === 'idle' || actionId.startsWith('running')"
        @finished="finishAction"
      />
    </button>
  </main>
</template>
