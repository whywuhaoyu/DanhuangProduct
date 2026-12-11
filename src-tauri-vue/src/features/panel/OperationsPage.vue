<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { ArrowLeft, ArrowUp, Bell, Bug, Compass, Eye, EyeOff, Hand, Hourglass, Info, MessageCircle, Pause, Play, RotateCcw, Send, Square } from "@lucide/vue";
import { isTauri, runtimeApi } from "../../api/runtime";
import { petMotionApi, type PetMotionKind, type PetMotionState } from "../../api/petMotion";
import type { PetManifest, SettingsSummary } from "../../types/runtime";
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
const previewSelection = ref("idle");
const syncToDesktop = ref(true);
const motion = ref<PetMotionState | null>(null);
const motionSettings = ref<SettingsSummary | null>(null);
const listeners: UnlistenFn[] = [];
let disposed = false;
const moving = computed(() => motion.value && ["roam", "chase", "corner", "inertia"].includes(motion.value.mode));
const motionLabel = computed(() => !isTauri() ? "浏览器预览" : !motion.value ? "读取中" : !motion.value.visible ? "已隐藏"
  : ({ idle: "静止", roam: "巡游中", chase: "追逐中", corner: "角落停留", drag: "拖动中", "drag-pending": "拖动中", inertia: "惯性移动", action: "原地动作" }[motion.value.mode] ?? "静止"));
const roamDescription = computed(() => !motionSettings.value ? "正在读取巡游参数…" : motionSettings.value.roam_distance_unit === "unknown" ? motionSettings.value.roam_units_notice
  : "速度 " + Math.round(motionSettings.value.roam_speed) + " 像素/秒 · 单次距离 " + (motionSettings.value.roam_distance_unit === "px" ? Math.round(motionSettings.value.roam_distance) + " 像素" : Math.round(motionSettings.value.roam_distance * 100) + "% 屏宽"));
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
const currentActionSpec = computed(() => props.manifest.actions.find(item => item.id === previewAction.value) ?? null);
const previewLabel = computed(() => currentActionSpec.value?.label ?? "待机");
const previewSourceLabel = computed(() => {
  const spec = currentActionSpec.value;
  if (!spec) return "待机素材";
  return `${spec.source === "extension" ? "扩展动作" : "主图集"} · ${spec.frame_count} 帧`;
});
const actionIcons: Record<string, typeof Play> = { waving: Hand, jumping: ArrowUp, waiting: Hourglass, idle: Pause };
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
watch(manifestIdentity, () => { previewAction.value = "idle"; previewSelection.value = "idle"; visibleBounds.value = null; message.value = ""; spokenPhrase.value = ""; motion.value = null; void petMotionApi.requestState(); });
onBeforeUnmount(() => { disposed = true; listeners.forEach(stop => stop()); emit("busyChanged", false); });
async function refreshMotionSettings() { try { const summary = await runtimeApi.getRuntimeSummary(); if (!disposed) motionSettings.value = summary.settings; } catch { if (!disposed) { failed.value = true; message.value = "巡游参数暂未读取，请重试。"; } } }
onMounted(async () => {
  await refreshMotionSettings();
  if (!isTauri() || disposed) return;
  const stateListener = await listen<PetMotionState>("pet-motion-state", ({ payload }) => {
    if (payload.pet_id !== props.manifest.pet.id) return;
    motion.value = payload;
    if (payload.error) { failed.value = true; message.value = payload.error; }
  });
  const settingsListener = await listen("runtime-changed", () => void refreshMotionSettings());
  if (disposed) { stateListener(); settingsListener(); return; }
  listeners.push(stateListener, settingsListener);
  await petMotionApi.requestState();
});

async function execute(action: () => Promise<unknown>, success: string, failure: string) {
  if (busy.value) return;
  busy.value = true;
  const petId = props.manifest.pet.id;
  message.value = "";
  failed.value = false;
  try { await action(); if (!disposed && props.manifest.pet.id === petId) message.value = success; }
  catch (reason) { if (!disposed && props.manifest.pet.id === petId) { failed.value = true; message.value = toUserFacingError(reason, failure); } }
  finally { busy.value = false; }
}
function speak() {
  if (!phrase.value.trim()) return;
  void execute(async () => { const text = phrase.value.trim(); await runtimeApi.speak(text); spokenPhrase.value = text; phrase.value = ""; }, "已显示在桌宠气泡里", "没有发送成功，文字已保留，请重试。");
}
function play(id: string) {
  const resolved = id === "running" ? "running-right" : id;
  previewAction.value = resolved;
  previewSelection.value = id;
  if (!syncToDesktop.value) {
    message.value = `正在仅预览「${props.manifest.actions.find(item => item.id === id)?.label ?? id}」`;
    failed.value = false;
    return;
  }
  const petId = props.manifest.pet.id;
  void execute(async () => { await runtimeApi.playAction(id, petId); if (props.manifest.pet.id === petId) { previewAction.value = resolved; } }, "动作已同步到桌面桌宠", "动作没有播放，请重试。");
}
function togglePetVisibility() {
  const currentlyHidden = motion.value?.visible === false;
  if (currentlyHidden) {
    void execute(() => runtimeApi.showWindow("pet", false), "桌宠已显示", "桌宠没有显示，请重试。");
  } else {
    void execute(() => runtimeApi.hideWindow("pet"), "桌宠已隐藏", "桌宠没有隐藏，请重试。");
  }
}
function controlMotion(kind: PetMotionKind) { const petId = props.manifest.pet.id; void execute(() => petMotionApi.control(petId, kind), "桌面活动指令已发送，状态由桌宠窗口返回。", "桌面活动没有启动，请重试。"); }
</script>

<template>
  <section class="secondary-workspace operations-workspace" aria-label="互动工作区">
    <header class="secondary-heading"><button class="s-button quiet" type="button" :disabled="busy" @click="emit('navigate', 'home')"><ArrowLeft :size="16" />陪伴</button><h1>互动</h1><span>和{{ manifest.pet.display_name }}待一会儿</span><button class="s-button quiet heading-action" type="button" :disabled="busy" @click="emit('navigate', 'actions')">管理素材</button></header>
    <div class="operations-scroll">
      <section class="interaction-stage" aria-label="宠物与动作">
        <header class="interaction-stage-heading">
          <h2>动作舞台 <small>{{ syncToDesktop ? '同步桌面' : '仅预览' }}</small></h2>
          <div class="segmented-control" role="group" aria-label="播放模式">
            <button type="button" :class="{ active: !syncToDesktop }" :aria-pressed="!syncToDesktop" @click="syncToDesktop = false">仅预览</button>
            <button type="button" :class="{ active: syncToDesktop }" :aria-pressed="syncToDesktop" @click="syncToDesktop = true">同步桌面</button>
          </div>
        </header>
        <div class="interaction-preview-center">
        <p class="interaction-caption" :class="{ spoken: spokenPhrase }">{{ spokenPhrase || '选一个动作，和它打个招呼。' }}</p>
        <div class="interaction-pet-space"><div class="interaction-pet" :style="figureStyle"><SpritePlayer class="interaction-sprite" :style="spritePosition" :manifest="manifest" :action-id="previewAction" :scale="previewScale" :alpha-hit-test="true" :loop="previewAction === 'idle'" @shape="rememberVisibleBounds" @finished="previewAction = 'idle'" /></div></div>
        </div>
        <footer class="interaction-stage-footer"><span>当前动作：{{ previewLabel }}</span><span>{{ previewSourceLabel }}</span></footer>
        <div class="interaction-preview-controls"><AppSelect v-model="previewSelection" variant="stitch" :options="playableActions" label="选择动作" :disabled="busy" /><button class="s-button primary" type="button" :disabled="busy" @click="play(previewSelection)"><Play :size="15" />{{ syncToDesktop ? '同步播放' : '预览播放' }}</button><button class="s-button" type="button" :disabled="busy" @click="play('idle')"><RotateCcw :size="15" />回到静止</button></div>
      </section>
      <div class="interaction-controls">
      <section class="interaction-motion" aria-label="桌面活动">
        <header><h2>桌面活动 <small>实际移动</small></h2><span class="motion-status" role="status">当前状态：{{ motionLabel }}</span></header>
        <div class="interaction-motion-buttons"><button class="s-button" type="button" :disabled="busy" @click="controlMotion('roam')"><Compass :size="16" />巡游一下</button><button class="s-button" type="button" :disabled="busy" @click="controlMotion('chase')"><Bug :size="16" />追蝴蝶</button><button class="s-button" type="button" :disabled="busy || !moving" @click="controlMotion('stop')"><Square :size="16" />停止移动</button></div>
        <p class="motion-hint"><Info :size="15" />拖动桌宠、切换形象或隐藏桌宠会立即停止。</p>
        <p class="s-note">{{ roamDescription }}</p><p class="s-note">角落停留仅播放当前宠物已有的嗅闻、站立或吐舌动作。</p>
      </section>
      <section class="interaction-action-section" aria-label="播放动作">
        <h2>即时动作</h2><p class="s-note">选择动作，在桌面上和它互动。</p>
        <div class="interaction-actions"><button v-for="action in actions" :key="action.id" class="s-button" :class="{ active: previewAction === (action.id === 'running' ? 'running-right' : action.id) }" :aria-pressed="previewAction === (action.id === 'running' ? 'running-right' : action.id)" type="button" :disabled="busy" @click="play(action.id)"><component :is="actionIcons[action.id] || Play" :size="16" />{{ action.label }}</button></div>
        <div v-if="moreActions.length" class="s-field interaction-more"><span>更多动作</span><AppSelect variant="stitch" model-value="" :options="moreActions" :disabled="busy" label="更多动作" placeholder="选择更多动作…" @update:model-value="play" /></div>
        <p v-if="!actions.length" class="s-note">还没有可以播放的动作。</p>
      </section>
      <section class="interaction-speech"><h2>说话气泡</h2><form @submit.prevent="speak"><label class="s-field"><span>自定义对白</span><input v-model="phrase" :disabled="busy" aria-label="让宠物说的话" maxlength="180" placeholder="输入想让它说的话…" /></label><button class="s-button primary" type="submit" :disabled="busy || !phrase.trim()"><Send :size="16" />显示气泡</button></form></section>
      <p v-if="message" class="s-feedback" :class="{ error: failed }" :role="failed ? 'alert' : 'status'">{{ message }}</p>
      </div>
    </div>
      <div class="interaction-windows" aria-label="桌面窗口">
        <button class="s-button quiet" type="button" :disabled="busy" @click="togglePetVisibility"><Eye v-if="motion?.visible === false" :size="16" /><EyeOff v-else :size="16" />{{ motion?.visible === false ? '显示桌宠' : '隐藏桌宠' }}</button>
        <button class="s-button quiet" type="button" :disabled="busy" @click="execute(() => runtimeApi.showChatWindow(), '独立对话已打开', '对话窗口暂时无法打开。')"><MessageCircle :size="16" />独立对话</button>
        <button class="s-button quiet" type="button" :disabled="busy" @click="execute(() => runtimeApi.showReminderWindow(), '提醒窗口已打开', '提醒窗口暂时无法打开。')"><Bell :size="16" />独立提醒</button>
      </div>
  </section>
</template>
