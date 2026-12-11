<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isTauri, runtimeApi } from "../api/runtime";

interface SpeechContent { text: string; duration: number; style: string; fill: string; outline: string; color: string; request_id?: string; preview_token?: string; pet_id?: string }
const content = ref<SpeechContent | null>(null);
const displayedText = ref("");
const bubble = ref<HTMLElement | null>(null);
const below = ref(false);
const styles = computed(() => ({ "--bubble-fill": content.value?.fill, "--bubble-outline": content.value?.outline, "--bubble-text": content.value?.color }));
let timer = 0;
let typewriter = 0;
let revision = 0;
let showRequest = 0;
let acceptedShowRequest = 0;
let expiresAt = 0;
let previousSpeech: { value: SpeechContent; expiresAt: number } | null = null;
let disposed = false;
const unlisteners: UnlistenFn[] = [];

async function clear() {
  acceptedShowRequest = ++showRequest;
  revision++;
  window.clearTimeout(timer);
  window.clearTimeout(typewriter);
  previousSpeech = null;
  content.value = null;
  displayedText.value = "";
  if (isTauri()) try { await runtimeApi.hideWindow("speech"); } catch { console.warn("气泡窗口暂未隐藏。"); }
}
async function finishPreview(previewToken: string) {
  if (content.value?.preview_token !== previewToken) return;
  const previous = previousSpeech;
  previousSpeech = null;
  if (previous && previous.expiresAt > Date.now()) {
    await show({ ...previous.value, request_id: undefined, duration: (previous.expiresAt - Date.now()) / 1000 }, true);
  } else await clear();
}
function startTypewriter(text: string, token: number, restore: boolean) {
  window.clearTimeout(typewriter);
  if (restore || window.matchMedia("(prefers-reduced-motion: reduce)").matches) { displayedText.value = text; return; }
  const characters = Array.from(text);
  let count = 0;
  const tick = () => {
    if (token !== revision || disposed) return;
    displayedText.value = characters.slice(0, ++count).join("");
    if (count < characters.length) typewriter = window.setTimeout(tick, 28);
  };
  tick();
}
async function show(value: SpeechContent, restore = false) {
  if (disposed) return;
  const request = ++showRequest;
  if (value.pet_id && isTauri()) {
    try {
      const summary = await runtimeApi.getRuntimeSummary();
      if (summary.current_pet_id !== value.pet_id) return;
    } catch {
      console.warn("当前宠物暂时无法确认，本次气泡未显示。");
      return;
    }
  }
  // 无效旧事件不能使正在等待核对的新气泡失效；只有已接受的展示或清理才推进界限。
  if (disposed || request < acceptedShowRequest) return;
  acceptedShowRequest = request;
  if (value.preview_token) {
    if (!content.value?.preview_token) previousSpeech = content.value && expiresAt > Date.now()
      ? { value: { ...content.value }, expiresAt } : null;
  } else previousSpeech = null;
  const token = ++revision;
  window.clearTimeout(timer);
  window.clearTimeout(typewriter);
  content.value = value;
  displayedText.value = restore ? value.text : "";
  await nextTick();
  if (token !== revision || !bubble.value) return;
  try {
    // A separate non-interactive window follows the pet without enlarging its hit area.
    await runtimeApi.placeSpeechBubble(Math.ceil(bubble.value.offsetWidth + 12), Math.ceil(bubble.value.offsetHeight + 15), value.pet_id, restore ? undefined : value.request_id);
    if (token !== revision) {
      if (!content.value) await runtimeApi.hideWindow("speech");
      return;
    }
    expiresAt = Date.now() + (restore ? Math.max(0, value.duration * 1000) : Math.max(1500, value.duration * 1000));
    timer = window.setTimeout(() => void (value.preview_token ? finishPreview(value.preview_token) : clear()), expiresAt - Date.now());
    startTypewriter(value.text, token, restore);
  } catch {
    if (token === revision) {
      if (value.preview_token) await finishPreview(value.preview_token);
      else await clear();
    }
    console.warn("陪伴气泡暂未显示，本次未记录说话次数。");
    return;
  }
  // 计数失败不能清空已经显示的气泡，也不能清空后来收到的新气泡。
  if (!restore && value.request_id && !value.preview_token && token === revision) {
    try { await runtimeApi.confirmAutoTalk(value.request_id); }
    catch { console.warn("陪伴气泡已显示，但说话次数没有保存。"); }
  }
}
onMounted(async () => {
  if (!isTauri()) return;
  unlisteners.push(await listen<SpeechContent>("speech-content", event => void show(event.payload)));
  unlisteners.push(await listen<boolean>("speech-placement", event => { below.value = event.payload; }));
  unlisteners.push(await listen<string>("speech-preview-cancelled", event => void finishPreview(event.payload)));
  unlisteners.push(await listen("speech-dismissed", () => void clear()));
  unlisteners.push(await listen("runtime-changed", async () => {
    const shown = content.value;
    if (!shown?.pet_id) return;
    try {
      const summary = await runtimeApi.getRuntimeSummary();
      if (content.value === shown && summary.current_pet_id !== shown.pet_id) await clear();
    } catch { if (content.value === shown && shown.preview_token) await clear(); }
  }));
  unlisteners.push(await listen<{ pet_visible: boolean }>("window-state-changed", event => {
    if (!event.payload.pet_visible) void clear();
  }));
});
onBeforeUnmount(() => { disposed = true; acceptedShowRequest = ++showRequest; revision++; window.clearTimeout(timer); window.clearTimeout(typewriter); previousSpeech = null; unlisteners.forEach(fn => fn()); });
</script>

<template>
  <main class="speech-window" :class="[`bubble-${content?.style ?? 'thought'}`, { below }]" :style="styles">
    <div v-if="content" ref="bubble" class="pet-speech" :aria-label="content.text" aria-live="polite"><span class="speech-copy" aria-hidden="true"><span class="speech-measure">{{ content.text }}</span><span>{{ displayedText }}</span></span><i aria-hidden="true" /></div>
  </main>
</template>

<style scoped>
.speech-window { padding: 6px; width: max-content; }
.speech-window .pet-speech { position: relative; top: auto; left: auto; transform: none; max-width: 268px; max-height: 440px; margin: 0; padding: 12px 16px; border: 1px solid var(--bubble-outline); border-radius: 10px; color: var(--bubble-text); font-family: var(--dn-font, var(--v4-font, "Segoe UI", "Microsoft YaHei UI", sans-serif)); font-size: 14px; line-height: 22px; background: var(--bubble-fill); box-shadow: none; }
.speech-window .pet-speech > .speech-copy { display: grid; max-height: 396px; overflow: hidden; white-space: pre-wrap; overflow-wrap: anywhere; }
.speech-copy > span { grid-area: 1 / 1; }
.speech-measure { visibility: hidden; }
.speech-window.bubble-rounded .pet-speech { border-radius: 24px; }
.speech-window.bubble-cloud .pet-speech { border-radius: 28px 24px 30px 20px; border-width: 2px; }
.speech-window.bubble-thought .pet-speech { border-radius: 26px; padding: 12px 18px; }
.speech-window.bubble-thought .pet-speech > i { border-radius: 50%; width: 7px; height: 7px; bottom: -10px; transform: none; border: 1px solid var(--bubble-outline); background: var(--bubble-fill); box-shadow: 7px 6px 0 -1px var(--bubble-fill), 7px 6px 0 0 var(--bubble-outline); }
.speech-window.bubble-note .pet-speech { border-radius: 2px 2px 16px 2px; box-shadow: 2px 2px 0 var(--bubble-outline); }
.speech-window.bubble-caption .pet-speech { border-radius: 4px; border-width: 0 0 0 5px; }
.speech-window.bubble-comic .pet-speech { border-width: 2px; border-radius: 14px 8px 14px 4px; font-weight: 600; }
.speech-window.bubble-minimal .pet-speech { border-radius: 4px; padding: 8px 12px; }
.speech-window.bubble-pixel .pet-speech { border-radius: 0; border-width: 2px; box-shadow: 3px 3px 0 var(--bubble-outline); }
.speech-window:is(.bubble-note, .bubble-caption, .bubble-minimal, .bubble-pixel) .pet-speech > i { display: none; }
.speech-window.below { padding-top: 12px; }
.speech-window.below .pet-speech > i { top: -6px; bottom: auto; transform: rotate(225deg); }
</style>
