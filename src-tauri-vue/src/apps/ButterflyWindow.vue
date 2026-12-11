<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow, PhysicalPosition } from "@tauri-apps/api/window";
import butterflyStrip from "../assets/butterfly-strip.webp";
import { isTauri } from "../api/runtime";

const BUTTERFLY_SIZE = 96;
const initialDirection = new URLSearchParams(window.location.search).get("dir") === "left" ? "left" : "right";
const direction = ref(initialDirection);
const appWindow = isTauri() ? getCurrentWindow() : null;
const unlisteners: UnlistenFn[] = [];
let pendingPosition: PhysicalPosition | null = null;
let writing = false;
let disposed = false;
let cachedWidth = BUTTERFLY_SIZE;
let cachedHeight = BUTTERFLY_SIZE;
let area: { left: number; top: number; right: number; bottom: number } | null = null;

async function flushPosition() {
  if (!appWindow || writing) return;
  writing = true;
  try {
    while (pendingPosition && !disposed) {
      const next = pendingPosition;
      pendingPosition = null;
      const bounded = area
        ? new PhysicalPosition(
            Math.max(area.left, Math.min(next.x, area.right - cachedWidth)),
            Math.max(area.top, Math.min(next.y, area.bottom - cachedHeight)),
          )
        : next;
      if (!disposed) await appWindow.setPosition(bounded);
    }
  } catch {
    console.warn("蝴蝶位置暂未更新。");
    pendingPosition = null;
  } finally {
    writing = false;
  }
}

onMounted(async () => {
  if (!isTauri() || !appWindow) return;
  try {
    const size = await appWindow.outerSize();
    if (size.width > 0 && size.height > 0) {
      cachedWidth = size.width;
      cachedHeight = size.height;
    }
  } catch { /* 使用默认 96×96 */ }
  unlisteners.push(
    await listen<{ direction?: string }>("butterfly-chase", ({ payload }) => {
      if (payload?.direction === "left" || payload?.direction === "right") {
        direction.value = payload.direction;
      }
    }),
  );
  unlisteners.push(
    await listen<{ x: number; y: number; direction: string; area: { left: number; top: number; right: number; bottom: number } }>(
      "butterfly-follow",
      ({ payload }) => {
        if (!Number.isFinite(payload.x) || !Number.isFinite(payload.y)) return;
        direction.value = payload.direction;
        area = payload.area;
        pendingPosition = new PhysicalPosition(Math.round(payload.x), Math.round(payload.y));
        void flushPosition();
      },
    ),
  );
});

onBeforeUnmount(() => {
  disposed = true;
  pendingPosition = null;
  unlisteners.forEach(stop => stop());
});
</script>

<template>
  <main class="butterfly-surface" aria-hidden="true">
    <span class="butterfly-sprite" :style="{ backgroundImage: `url(${butterflyStrip})`, transform: direction === 'left' ? 'scaleX(-1)' : undefined }" />
  </main>
</template>
