<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isTauri, runtimeApi } from "../api/runtime";

interface SpeechContent { text: string; duration: number; style: string; fill: string; outline: string; color: string }
const content = ref<SpeechContent | null>(null);
const bubble = ref<HTMLElement | null>(null);
const below = ref(false);
const styles = computed(() => ({ "--bubble-fill": content.value?.fill, "--bubble-outline": content.value?.outline, "--bubble-text": content.value?.color }));
let timer = 0;
let revision = 0;
const unlisteners: UnlistenFn[] = [];

async function clear() {
  revision++;
  window.clearTimeout(timer);
  content.value = null;
  if (isTauri()) await runtimeApi.hideWindow("speech");
}
async function show(value: SpeechContent) {
  const token = ++revision;
  window.clearTimeout(timer);
  content.value = value;
  await nextTick();
  if (token !== revision || !bubble.value) return;
  try {
    // A separate non-interactive window follows the pet without enlarging its hit area.
    await runtimeApi.placeSpeechBubble(Math.ceil(bubble.value.offsetWidth + 12), Math.ceil(bubble.value.offsetHeight + 15));
    if (token !== revision) {
      if (!content.value) await runtimeApi.hideWindow("speech");
      return;
    }
    timer = window.setTimeout(() => void clear(), Math.max(1500, value.duration * 1000));
  } catch { content.value = null; }
}
onMounted(async () => {
  if (!isTauri()) return;
  unlisteners.push(await listen<SpeechContent>("speech-content", event => void show(event.payload)));
  unlisteners.push(await listen<boolean>("speech-placement", event => { below.value = event.payload; }));
  unlisteners.push(await listen<{ pet_visible: boolean }>("window-state-changed", event => {
    if (!event.payload.pet_visible && content.value) void clear();
  }));
});
onBeforeUnmount(() => { revision++; window.clearTimeout(timer); unlisteners.forEach(fn => fn()); });
</script>

<template>
  <main class="speech-window" :class="[`bubble-${content?.style ?? 'thought'}`, { below }]" :style="styles">
    <div v-if="content" ref="bubble" class="pet-speech" aria-live="polite"><span>{{ content.text }}</span><i aria-hidden="true" /></div>
  </main>
</template>

<style scoped>
.speech-window { padding: 6px; width: max-content; }
.speech-window .pet-speech { position: relative; top: auto; left: auto; transform: none; max-width: 268px; max-height: 440px; margin: 0; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", sans-serif; font-size: 14px; line-height: 21px; background: var(--bubble-fill); box-shadow: none; }
.speech-window .pet-speech > span { display: block; max-height: 396px; overflow: auto; }
.speech-window.below { padding-top: 12px; }
.speech-window.below .pet-speech > i { top: -6px; bottom: auto; transform: rotate(225deg); }
</style>
