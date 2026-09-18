<script setup lang="ts">
import { onBeforeUnmount, onMounted } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow, PhysicalPosition } from "@tauri-apps/api/window";
import butterflyStrip from "../assets/butterfly-strip.png";
import { isTauri, runtimeApi } from "../api/runtime";

interface ButterflyChasePayload {
  direction: "left" | "right";
}

const appWindow = isTauri() ? getCurrentWindow() : null;
let unlisten: UnlistenFn | null = null;
let frame = 0;
let motionToken = 0;
let pendingPosition: PhysicalPosition | null = null;
let writeInFlight = false;

function queuePosition(position: PhysicalPosition) {
  pendingPosition = position;
  if (!writeInFlight) void flushPosition();
}

async function flushPosition() {
  if (!appWindow) return;
  writeInFlight = true;
  try {
    while (pendingPosition) {
      const next = pendingPosition;
      pendingPosition = null;
      await appWindow.setPosition(next);
    }
  } finally {
    writeInFlight = false;
  }
}

async function animate(payload: ButterflyChasePayload) {
  if (!appWindow) return;
  const token = ++motionToken;
  window.cancelAnimationFrame(frame);
  const origin = await appWindow.outerPosition();
  const direction = payload.direction === "left" ? -1 : 1;
  const startedAt = performance.now();
  const duration = 2800;
  const tick = (now: number) => {
    if (token !== motionToken) return;
    const progress = Math.min(1, (now - startedAt) / duration);
    const drift = direction * 150 * progress;
    const flutter = Math.sin(progress * Math.PI * 5) * 16;
    const lift = -54 * Math.sin(progress * Math.PI);
    queuePosition(new PhysicalPosition(
      Math.round(origin.x + drift),
      Math.round(origin.y + lift + flutter),
    ));
    if (progress < 1) {
      frame = window.requestAnimationFrame(tick);
      return;
    }
    void runtimeApi.hideWindow("butterfly");
  };
  frame = window.requestAnimationFrame(tick);
}

onMounted(async () => {
  if (!isTauri()) return;
  unlisten = await listen<ButterflyChasePayload>("butterfly-chase", ({ payload }) => {
    void animate(payload);
  });
});

onBeforeUnmount(() => {
  motionToken += 1;
  window.cancelAnimationFrame(frame);
  unlisten?.();
});
</script>

<template>
  <main class="butterfly-surface" aria-hidden="true">
    <span class="butterfly-sprite" :style="{ backgroundImage: `url(${butterflyStrip})` }" />
  </main>
</template>
