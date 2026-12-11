<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow, PhysicalPosition } from "@tauri-apps/api/window";
import butterflyStrip from "../assets/butterfly-strip.png";
import { isTauri } from "../api/runtime";

const direction = ref("right");
const appWindow = isTauri() ? getCurrentWindow() : null;
let unlisten: UnlistenFn | null = null;
let pendingPosition: PhysicalPosition | null = null;
let writing = false;
let disposed = false;
let area: { left: number; top: number; right: number; bottom: number } | null = null;

async function flushPosition() {
  if (!appWindow || writing) return;
  writing = true;
  try {
    while (pendingPosition && !disposed) {
      const next = pendingPosition; pendingPosition = null;
      const size = await appWindow.outerSize();
      const bounded = area ? new PhysicalPosition(Math.max(area.left, Math.min(next.x, area.right - size.width)), Math.max(area.top, Math.min(next.y, area.bottom - size.height))) : next;
      if (!disposed) await appWindow.setPosition(bounded);
    }
  } catch { console.warn("蝴蝶位置暂未更新。"); pendingPosition = null; }
  finally { writing = false; }
}
onMounted(async () => {
  if (!isTauri()) return;
  const stop = await listen<{ x: number; y: number; direction: string; area: { left: number; top: number; right: number; bottom: number } }>("butterfly-follow", ({ payload }) => {
    if (!Number.isFinite(payload.x) || !Number.isFinite(payload.y)) return;
    direction.value = payload.direction;
    area = payload.area;
    pendingPosition = new PhysicalPosition(Math.round(payload.x), Math.round(payload.y));
    void flushPosition();
  });
  if (disposed) stop(); else unlisten = stop;
});
onBeforeUnmount(() => { disposed = true; pendingPosition = null; unlisten?.(); });
</script>

<template>
  <main class="butterfly-surface" aria-hidden="true">
    <span class="butterfly-sprite" :style="{ backgroundImage: `url(${butterflyStrip})`, transform: direction === 'left' ? 'scaleX(-1)' : undefined }" />
  </main>
</template>
