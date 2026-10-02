<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { ArrowLeft, Bell, Eye, EyeOff, MessageCircle, Play } from "@lucide/vue";
import { runtimeApi } from "../../api/runtime";
import type { PetManifest } from "../../types/runtime";
import SpritePlayer from "../../components/SpritePlayer.vue";
import AppSelect from "../../components/AppSelect.vue";
import { toUserFacingError } from "../../composables/userError";
import "./secondary-workspaces.css";

const props = defineProps<{ manifest: PetManifest }>();
const emit = defineEmits<{ navigate: [page: string]; busyChanged: [busy: boolean] }>();
const phrase = ref("");
const message = ref("");
const failed = ref(false);
const busy = ref(false);
const previewAction = ref("idle");
const previewRevision = ref(0);
const spokenPhrase = ref("");
const visibleBounds = ref<{ x: number; y: number; width: number; height: number } | null>(null);
const manifestIdentity = computed(() => JSON.stringify([
  props.manifest.pet.id, props.manifest.cell_width, props.manifest.cell_height,
  props.manifest.actions.map(action => [action.id, action.asset_path, action.row, action.frame_count, action.playable]),
]));
const crop = computed(() => visibleBounds.value ?? { x: 0, y: 0, width: Math.max(1, props.manifest.cell_width), height: Math.max(1, props.manifest.cell_height) });
const previewScale = computed(() => Math.min(170 / crop.value.width, 180 / crop.value.height));
const figureStyle = computed(() => ({ width: `${crop.value.width * previewScale.value}px`, height: `${crop.value.height * previewScale.value}px` }));
const spritePosition = computed(() => ({ left: `${-crop.value.x * previewScale.value}px`, top: `${-crop.value.y * previewScale.value}px` }));
function rememberVisibleBounds(regions: Array<{ x: number; y: number; width: number; height: number }>) {
  if (visibleBounds.value || previewAction.value !== "idle" || !regions.length) return;
  const left = Math.min(...regions.map(region => region.x));
  const top = Math.min(...regions.map(region => region.y));
  const right = Math.max(...regions.map(region => region.x + region.width));
  const bottom = Math.max(...regions.map(region => region.y + region.height));
  const scale = previewScale.value;
  // 只测初始待机帧的可见像素；播放动作时保持尺寸和布局稳定。
  visibleBounds.value = { x: left / scale, y: top / scale, width: Math.max(1, (right - left) / scale), height: Math.max(1, (bottom - top) / scale) };
}
const playableActions = computed(() => props.manifest.actions.filter(item => item.playable));
const actions = computed(() => {
  const playable = playableActions.value;
  const favorites = ["waving", "jumping", "waiting", "idle"];
  return [
    ...favorites.flatMap(id => { const action = playable.find(item => item.id === id); return action ? [action] : []; }),
    ...playable.filter(item => !favorites.includes(item.id)),
  ].slice(0, 4);
});
const moreActions = computed(() => playableActions.value.filter(item => !actions.value.some(action => action.id === item.id)));
watch(busy, value => emit("busyChanged", value), { flush: "sync" });
watch(manifestIdentity, () => { previewAction.value = "idle"; previewRevision.value++; visibleBounds.value = null; message.value = ""; spokenPhrase.value = ""; });
onBeforeUnmount(() => emit("busyChanged", false));

async function execute(action: () => Promise<unknown>, success: string, failure: string) {
  if (busy.value) return;
  busy.value = true;
  message.value = "";
  failed.value = false;
  try { await action(); message.value = success; }
  catch (reason) { failed.value = true; message.value = toUserFacingError(reason, failure); }
  finally { busy.value = false; }
}
function speak() {
  if (!phrase.value.trim()) return;
  void execute(async () => { const text = phrase.value.trim(); await runtimeApi.speak(text); spokenPhrase.value = text; phrase.value = ""; }, "已显示在桌宠气泡里", "没有发送成功，文字已保留，请重试。");
}
function play(id: string) {
  void execute(async () => { await runtimeApi.playAction(id); previewAction.value = id === "running" ? "running-right" : id; previewRevision.value++; }, "动作已发送到桌宠窗口", "动作没有播放，请重试。");
}
</script>

<template>
  <section class="secondary-workspace operations-workspace" aria-label="互动工作区">
    <header class="secondary-heading"><button class="s-button quiet" type="button" :disabled="busy" @click="emit('navigate', 'home')"><ArrowLeft :size="16" />陪伴</button><h1>互动</h1><span>和{{ manifest.pet.display_name }}待一会儿</span><button class="s-button quiet heading-action" type="button" :disabled="busy" @click="emit('navigate', 'actions')">管理素材</button></header>
    <div class="operations-scroll">
      <section class="interaction-stage" aria-label="宠物与动作">
        <p class="interaction-caption" :class="{ spoken: spokenPhrase }">{{ spokenPhrase || '选一个动作，和它打个招呼。' }}</p>
        <div class="interaction-pet-space"><div class="interaction-pet" :style="figureStyle"><SpritePlayer :key="previewRevision" class="interaction-sprite" :style="spritePosition" :manifest="manifest" :action-id="previewAction" :scale="previewScale" :alpha-hit-test="true" :loop="previewAction === 'idle'" @shape="rememberVisibleBounds" @finished="previewAction = 'idle'" /></div></div>
        <div class="interaction-actions"><button v-for="action in actions" :key="action.id" class="s-button" :class="{ active: previewAction === (action.id === 'running' ? 'running-right' : action.id) }" type="button" :disabled="busy" @click="play(action.id)"><Play :size="15" />{{ action.label }}</button><div v-if="moreActions.length" class="s-field interaction-more"><AppSelect variant="stitch" model-value="" :options="moreActions" :disabled="busy" label="更多动作" placeholder="更多动作" @update:model-value="play" /></div></div>
        <p v-if="!actions.length" class="s-note">还没有可以播放的动作。</p>
      </section>
      <section class="interaction-speech"><form @submit.prevent="speak"><label class="s-field"><input v-model="phrase" :disabled="busy" aria-label="让宠物说的话" maxlength="180" placeholder="让它说一句话…" /></label><button class="s-button primary" type="submit" :disabled="busy || !phrase.trim()">显示气泡</button></form></section>
      <p v-if="message" class="s-feedback" :class="{ error: failed }" :role="failed ? 'alert' : 'status'">{{ message }}</p>
      <div class="interaction-windows" aria-label="桌面窗口">
        <button class="s-button quiet" type="button" :disabled="busy" @click="execute(() => runtimeApi.showWindow('pet', false), '桌宠已显示', '桌宠没有显示，请重试。')"><Eye :size="16" />显示桌宠</button>
        <button class="s-button quiet" type="button" :disabled="busy" @click="execute(() => runtimeApi.hideWindow('pet'), '桌宠已隐藏', '桌宠没有隐藏，请重试。')"><EyeOff :size="16" />隐藏桌宠</button>
        <button class="s-button quiet" type="button" :disabled="busy" @click="execute(() => runtimeApi.showChatWindow(), '独立对话已打开', '对话窗口暂时无法打开。')"><MessageCircle :size="16" />独立对话</button>
        <button class="s-button quiet" type="button" :disabled="busy" @click="execute(() => runtimeApi.showReminderWindow(), '提醒窗口已打开', '提醒窗口暂时无法打开。')"><Bell :size="16" />独立提醒</button>
      </div>
    </div>
  </section>
</template>
