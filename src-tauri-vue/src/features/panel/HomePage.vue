<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { ArrowRight, Clock3, ImageOff, RefreshCw } from "@lucide/vue";
import SpritePlayer from "../../components/SpritePlayer.vue";
import { isTauri, runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import type { PetManifest, RuntimeSummary, TodoSummary } from "../../types/runtime";

const props = defineProps<{ runtime: RuntimeSummary; manifest: PetManifest; petVisible: boolean }>();
const emit = defineEmits<{ navigate: [page: string] }>();
const reminders = ref<TodoSummary[]>([]);
const reminderLoading = ref(true);
const reminderError = ref("");
const actionError = ref("");
const playing = ref(false);
const recovering = ref(false);
const currentAction = ref("idle");
const previewRevision = ref(0);
const now = ref(Date.now());
const visibleBounds = ref<{ x: number; y: number; width: number; height: number } | null>(null);
const spriteLoadTimedOut = ref(false);
let unlisten: UnlistenFn | null = null;
let reminderRequest = 0;
let actionRequest = 0;
let recoveryRequest = 0;
let clickTimer = 0;
let actionTimer = 0;
let spriteGraceTimer = 0;
let clockTimer = 0;
let disposed = false;

const petName = computed(() => props.manifest.pet.display_name);
const companion = computed(() => props.runtime.companion);
const xpProgress = computed(() => {
  const next = Math.max(1, companion.value.next_level_xp || 100);
  return Math.min(100, Math.max(0, Math.round((companion.value.current_level_xp / next) * 100)));
});
const aiReady = computed(() => Boolean(props.runtime.settings.ai_enabled && props.runtime.ai.enabled && (props.runtime.ai.key_configured || props.runtime.ai.active_provider_id === "ollama")));
const playableActions = computed(() => props.manifest.actions.filter((action) => action.playable));
const idleAction = computed(() => playableActions.value.find((action) => action.id === "idle")?.id ?? playableActions.value[0]?.id ?? "idle");
const friendlyAction = computed(() => {
  for (const id of ["waving", "waiting", "jumping"]) {
    if (playableActions.value.some((action) => action.id === id)) return id;
  }
  return playableActions.value.find((action) => !["idle", "sleeping", "running", "running-left", "running-right"].includes(action.id))?.id;
});
const greeting = computed(() => {
  const hour = new Date(now.value).getHours();
  return hour < 6 ? "夜深了" : hour < 12 ? "上午好" : hour < 18 ? "下午好" : "晚上好";
});
const manifestIdentity = computed(() => JSON.stringify([
  props.manifest.pet.id, props.manifest.cell_width, props.manifest.cell_height,
  props.manifest.actions.map((action) => [action.id, action.asset_path, action.row, action.frame_count, action.playable]),
]));
const crop = computed(() => visibleBounds.value ?? { x: 0, y: 0, width: Math.max(1, props.manifest.cell_width), height: Math.max(1, props.manifest.cell_height) });
const compactPreview = ref(window.innerWidth <= 680);
function updatePreviewSize() { compactPreview.value = window.innerWidth <= 680; }
const previewSize = computed(() => compactPreview.value ? { width: 110, height: 124 } : { width: 140, height: 156 });
const spriteScale = computed(() => Math.min(previewSize.value.width / crop.value.width, previewSize.value.height / crop.value.height));
const figureStyle = computed(() => ({ width: `${previewSize.value.width}px`, height: `${previewSize.value.height}px` }));
const spritePosition = computed(() => ({
  left: `${(previewSize.value.width - crop.value.width * spriteScale.value) / 2 - crop.value.x * spriteScale.value}px`,
  top: `${(previewSize.value.height - crop.value.height * spriteScale.value) / 2 - crop.value.y * spriteScale.value}px`,
}));

function effectiveDue(todo: TodoSummary) { return todo.snooze_until || todo.due_at; }
const nextReminder = computed(() => reminders.value
  .filter((todo) => todo.status === "open" && !todo.deleted_at && !!effectiveDue(todo) && Number.isFinite(new Date(effectiveDue(todo)).getTime()))
  .slice()
  .sort((left, right) => new Date(effectiveDue(left)).getTime() - new Date(effectiveDue(right)).getTime())[0] ?? null);
const isOverdue = computed(() => !!nextReminder.value && new Date(effectiveDue(nextReminder.value)).getTime() < now.value);

async function loadUpcoming() {
  const request = ++reminderRequest;
  reminderLoading.value = true;
  reminderError.value = "";
  try {
    const result = await runtimeApi.listTodos(true);
    if (!disposed && request === reminderRequest) reminders.value = result;
  } catch (reason) {
    if (!disposed && request === reminderRequest) reminderError.value = toUserFacingError(reason, "事项暂时无法读取，请重试。");
  } finally {
    if (!disposed && request === reminderRequest) reminderLoading.value = false;
  }
}

function rememberVisibleBounds(regions: Array<{ x: number; y: number; width: number; height: number }>) {
  if (visibleBounds.value || currentAction.value !== idleAction.value || !regions.length) return;
  window.clearTimeout(spriteGraceTimer);
  spriteLoadTimedOut.value = false;
  const left = Math.min(...regions.map((region) => region.x));
  const top = Math.min(...regions.map((region) => region.y));
  const right = Math.max(...regions.map((region) => region.x + region.width));
  const bottom = Math.max(...regions.map((region) => region.y + region.height));
  const scale = spriteScale.value;
  // 沿用 SpritePlayer 的 alpha 命中数据，只测初始待机帧；动作期间不随帧改变布局。
  visibleBounds.value = { x: left / scale, y: top / scale, width: Math.max(1, (right - left) / scale), height: Math.max(1, (bottom - top) / scale) };
}

async function playFriendlyAction() {
  window.clearTimeout(clickTimer);
  if (playing.value || !visibleBounds.value) return;
  const actionId = friendlyAction.value;
  if (!actionId) {
    actionError.value = "当前形象还没有短互动动作，可以到素材管理中添加。";
    return;
  }
  const petId = props.manifest.pet.id;
  const request = ++actionRequest;
  playing.value = true;
  actionError.value = "";
  try {
    await runtimeApi.playAction(actionId);
    if (disposed || request !== actionRequest || props.manifest.pet.id !== petId) return;
    currentAction.value = actionId;
    previewRevision.value += 1;
    // 防止损坏素材没有结束回调时，一直锁住互动入口。
    actionTimer = window.setTimeout(finishAction, 12000);
  } catch (reason) {
    if (!disposed && request === actionRequest && props.manifest.pet.id === petId) {
      playing.value = false;
      actionError.value = toUserFacingError(reason, "动作暂时没有播放，请重试。");
    }
  }
}
function finishAction() {
  window.clearTimeout(actionTimer);
  playing.value = false;
  currentAction.value = idleAction.value;
}
async function recoverPet() {
  if (recovering.value) return;
  const petId = props.manifest.pet.id;
  const request = ++recoveryRequest;
  recovering.value = true;
  actionError.value = "";
  try {
    await runtimeApi.showWindow("pet", false);
  } catch (reason) {
    if (!disposed && request === recoveryRequest && props.manifest.pet.id === petId) {
      actionError.value = toUserFacingError(reason, "桌宠没有找回，请重试。");
    }
  } finally {
    if (!disposed && request === recoveryRequest && props.manifest.pet.id === petId) recovering.value = false;
  }
}
function clickPet(event: MouseEvent) {
  if ((event.target as HTMLElement).closest("button")) return;
  window.clearTimeout(clickTimer);
  if (event.detail > 1) return;
  clickTimer = window.setTimeout(() => void playFriendlyAction(), 300);
}
function chatWithPet(event?: MouseEvent) {
  if (event && (event.target as HTMLElement).closest("button")) return;
  window.clearTimeout(clickTimer);
  emit("navigate", "chat");
}
function petKeyboard(event: KeyboardEvent) {
  if (event.target !== event.currentTarget || event.repeat || (event.key !== "Enter" && event.key !== " ")) return;
  event.preventDefault();
  void playFriendlyAction();
}
function resetPreview() {
  actionRequest += 1;
  recoveryRequest += 1;
  window.clearTimeout(clickTimer);
  window.clearTimeout(actionTimer);
  window.clearTimeout(spriteGraceTimer);
  playing.value = false;
  recovering.value = false;
  visibleBounds.value = null;
  spriteLoadTimedOut.value = false;
  currentAction.value = idleAction.value;
  previewRevision.value += 1;
  actionError.value = "";
  if (playableActions.value.length) {
    spriteGraceTimer = window.setTimeout(() => {
      if (!disposed && !visibleBounds.value) spriteLoadTimedOut.value = true;
    }, 1500);
  }
}
function formatDue(value: string) {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "时间待确认";
  const current = new Date(now.value);
  const tomorrow = new Date(current.getFullYear(), current.getMonth(), current.getDate() + 1);
  const time = date.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" });
  if (date.toDateString() === current.toDateString()) return `今天 ${time}`;
  if (date.toDateString() === tomorrow.toDateString()) return `明天 ${time}`;
  return `${date.toLocaleDateString("zh-CN", { ...(date.getFullYear() !== current.getFullYear() ? { year: "numeric" as const } : {}), month: "numeric", day: "numeric" })} ${time}`;
}
function fullDue(todo: TodoSummary) {
  return `${todo.title} · ${new Date(effectiveDue(todo)).toLocaleString("zh-CN", { year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit" })}`;
}

watch(manifestIdentity, resetPreview, { immediate: true });
onMounted(async () => {
  window.addEventListener("resize", updatePreviewSize);
  clockTimer = window.setInterval(() => { now.value = Date.now(); }, 30000);
  if (isTauri()) {
    try {
      const stop = await listen("reminders-changed", loadUpcoming);
      if (disposed) { stop(); return; }
      unlisten = stop;
    } catch {
      reminderError.value = "事项自动更新暂不可用，可以重新读取。";
      reminderLoading.value = false;
      return;
    }
  }
  if (!disposed) await loadUpcoming();
});
onBeforeUnmount(() => {
  window.removeEventListener("resize", updatePreviewSize);
  disposed = true;
  reminderRequest += 1;
  actionRequest += 1;
  recoveryRequest += 1;
  unlisten?.();
  window.clearTimeout(clickTimer);
  window.clearTimeout(actionTimer);
  window.clearTimeout(spriteGraceTimer);
  window.clearInterval(clockTimer);
});
</script>

<template>
  <section class="stitch-home">
    <header class="sh-greeting">
      <div class="sh-greeting-title">
        <h1>{{ greeting }}</h1>
        <p :title="`${petName}在这里`">{{ petName }}在这里</p>
      </div>
      <div class="sh-status-strip">
        <div class="sh-level-pill" :title="`当前经验 ${companion.current_level_xp}/${companion.next_level_xp} · 累计陪伴 ${companion.hours} 小时 · 互动 ${companion.interactions} 次`">
          <strong>Lv.{{ companion.level }} {{ companion.title }}</strong>
          <span class="sh-xp-track" aria-hidden="true"><i :style="{ width: xpProgress + '%' }" /></span>
          <small>{{ companion.hours }}h · {{ companion.interactions }}次互动</small>
        </div>
        <button class="sh-ai-pill" :class="{ ready: aiReady }" type="button" :title="aiReady ? `AI 已就绪（${runtime.ai.active_provider_name}）` : '点击前往配置 AI 对话'" @click="emit('navigate', 'ai')">
          <i aria-hidden="true" />{{ aiReady ? `AI 就绪 · ${runtime.ai.active_provider_name}` : '内置陪伴' }}
        </button>
      </div>
    </header>

    <section class="sh-stage" aria-label="陪伴互动空间">
      <div class="sh-center">
        <div v-if="playableActions.length" class="sh-cluster">
          <div v-if="visibleBounds" class="sh-bubble" aria-live="polite">{{ petVisible ? '今天也陪你慢慢来。' : '桌宠已隐藏 · 这里是形象预览' }}</div>
          <div class="sh-pet" :style="figureStyle" :role="visibleBounds ? 'button' : undefined" :tabindex="visibleBounds ? 0 : undefined" :aria-label="`摸摸${petName}，双击开始聊天`" :aria-disabled="playing" @click="clickPet" @dblclick="chatWithPet" @keydown="petKeyboard">
            <div class="sh-sprite-position" :style="spritePosition">
              <SpritePlayer :key="`${manifest.pet.id}-${previewRevision}`" :manifest="manifest" :action-id="currentAction" :scale="spriteScale" :speed="runtime.settings.animation_speed" alpha-hit-test @shape="rememberVisibleBounds" @finished="currentAction !== idleAction && finishAction()" />
            </div>
          </div>
          <template v-if="visibleBounds">
            <button v-if="petVisible" class="sh-primary" type="button" :aria-label="`摸摸${petName}`" :disabled="playing" @click="playFriendlyAction">{{ playing ? '正在互动…' : '摸摸' }}</button>
            <button v-else class="sh-primary" type="button" :disabled="recovering" @click="recoverPet">{{ recovering ? '正在找回…' : '找回桌宠' }}</button>
            <p class="sh-hint">{{ petVisible ? '点两下，和它聊聊' : '点击可恢复浮窗在屏幕上的实时陪伴' }}</p>
          </template>
          <div v-else-if="spriteLoadTimedOut" class="sh-recovery-actions"><button class="sh-secondary" type="button" @click="resetPreview"><RefreshCw :size="16" />重新读取</button><button class="sh-secondary" type="button" @click="emit('navigate', 'identity')">管理素材</button></div>
          <p v-else class="sh-hint" role="status">正在准备{{ petName }}的形象…</p>
        </div>
        <div v-else class="sh-missing" role="status">
          <span class="sh-state-icon"><ImageOff :size="22" aria-hidden="true" /></span>
          <strong>暂时没能显示{{ petName }}</strong>
          <p>当前形象没有可播放素材，可尝试重新读取或管理素材。</p>
          <div class="sh-recovery-actions"><button class="sh-primary" type="button" @click="resetPreview">重新读取</button><button class="sh-secondary" type="button" @click="emit('navigate', 'identity')">管理素材</button></div>
        </div>
        <div v-if="actionError" class="sh-action-error" role="status"><span>{{ actionError }}</span><button class="sh-secondary" type="button" :disabled="playing || recovering" @click="petVisible ? playFriendlyAction() : recoverPet()">重试</button><button class="sh-secondary" type="button" @click="emit('navigate', 'actions')">管理动作</button></div>
      </div>

      <footer class="sh-next" aria-label="下一个定时事项">
        <template v-if="reminderError"><div class="sh-next-main" role="status"><Clock3 :size="16" /><span class="sh-reminder-error" :title="reminderError">事项暂未读取</span></div><button type="button" :disabled="reminderLoading" @click="loadUpcoming"><RefreshCw :size="14" />重试</button></template>
        <template v-else-if="reminderLoading"><div class="sh-next-main" role="status"><Clock3 :size="16" /><span>正在读取事项…</span></div></template>
        <template v-else-if="nextReminder"><div class="sh-next-main" :title="fullDue(nextReminder)"><Clock3 :size="16" /><span v-if="isOverdue" class="sh-overdue">已逾期</span><time class="sh-due" :datetime="effectiveDue(nextReminder)">{{ formatDue(effectiveDue(nextReminder)) }}</time><span class="sh-title">{{ nextReminder.title }}</span></div><button type="button" aria-label="到今天查看提醒详情" @click="emit('navigate', 'reminders')">查看<ArrowRight :size="14" /></button></template>
        <template v-else><div class="sh-next-main"><Clock3 :size="16" /><span>暂无定时事项</span></div><button type="button" @click="emit('navigate', 'reminders')">今天<ArrowRight :size="14" /></button></template>
      </footer>
    </section>
  </section>
</template>

<style scoped>
.stitch-home { display: flex; flex: 1; flex-direction: column; width: 100%; height: 100%; min-width: 0; min-height: 0; gap: 12px; padding: 24px; overflow: hidden; background: var(--v4-page, #fff); color: var(--v4-text, #191919); font-size: 14px; line-height: 22px; letter-spacing: 0; }
.stitch-home *, .stitch-home *::before, .stitch-home *::after { box-sizing: border-box; }
.stitch-home button { display: inline-flex; align-items: center; justify-content: center; flex-shrink: 0; gap: 6px; height: 38px; min-height: 38px; margin: 0; padding: 0 12px; border: 0; border-radius: 10px; background: transparent; box-shadow: none; color: var(--v4-text, #191919); font: inherit; font-weight: 600; letter-spacing: 0; cursor: pointer; transition: background-color 150ms, opacity 150ms; }
.stitch-home button:hover:not(:disabled) { background: var(--v4-hover, #dddfe2); }
.stitch-home button:disabled { cursor: default; opacity: .6; }
.stitch-home button:focus-visible, .sh-pet:focus-visible { outline: 2px solid var(--v4-focus, var(--v4-primary, #111)); outline-offset: 2px; }
.stitch-home svg { flex-shrink: 0; }
.sh-greeting { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; flex-shrink: 0; gap: 8px 12px; min-width: 0; }
.sh-greeting-title { display: flex; align-items: baseline; gap: 10px; min-width: 0; }
.sh-greeting h1 { flex-shrink: 0; margin: 0; font-size: 22px; font-weight: 700; line-height: 30px; letter-spacing: 0; }
.sh-greeting p { min-width: 0; max-width: 240px; margin: 0; overflow: hidden; color: var(--v4-muted, #65676b); font-size: 14px; line-height: 22px; text-overflow: ellipsis; white-space: nowrap; }
.sh-status-strip { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
.sh-level-pill { display: inline-flex; align-items: center; gap: 8px; height: 32px; padding: 0 10px; border: 1px solid var(--v4-line, #d8e0e7); border-radius: 999px; background: var(--v4-control, #fff); font-size: 12px; color: var(--v4-text, #25313d); }
.sh-level-pill strong { font-weight: 600; white-space: nowrap; }
.sh-level-pill small { color: var(--v4-muted, #5f6d7b); font-size: 11px; white-space: nowrap; }
.sh-xp-track { width: 44px; height: 5px; border-radius: 999px; background: var(--v4-surface, #edf1f5); overflow: hidden; flex: none; }
.sh-xp-track i { display: block; height: 100%; border-radius: inherit; background: var(--v4-primary, #536b78); transition: width 240ms ease; }
.stitch-home .sh-ai-pill { height: 32px; min-height: 32px; padding: 0 10px; border: 1px solid var(--v4-line, #d8e0e7); border-radius: 999px; background: var(--v4-control, #fff); font-size: 12px; font-weight: 500; color: var(--v4-muted, #5f6d7b); }
.stitch-home .sh-ai-pill i { width: 7px; height: 7px; border-radius: 50%; background: var(--v4-muted, #5f6d7b); }
.stitch-home .sh-ai-pill.ready { color: var(--dn-success, #2d7a4f); border-color: color-mix(in srgb, var(--dn-success, #2d7a4f) 35%, var(--v4-line, #d8e0e7)); }
.stitch-home .sh-ai-pill.ready i { background: var(--dn-success, #2d7a4f); }
.sh-stage { display: flex; flex: 1; flex-direction: column; min-width: 0; min-height: 0; position: relative; overflow: hidden; border-radius: 18px; background: var(--v4-surface, #e7e8ea); }
.sh-center { display: flex; flex: 1; flex-direction: column; align-items: center; min-width: 0; min-height: 0; padding: 16px 20px; overflow-y: auto; }
.sh-cluster { display: flex; flex-direction: column; align-items: center; flex-shrink: 0; gap: 12px; width: 100%; max-width: 440px; margin: auto; }
.sh-bubble { position: relative; flex-shrink: 0; max-width: 340px; padding: 8px 16px; border: 1px solid rgb(0 0 0 / 4%); border-radius: 10px; box-shadow: 0 1px 3px rgb(0 0 0 / 4%); background: var(--v4-control, #fff); color: var(--v4-text, #191919); font-weight: 400; text-align: center; overflow-wrap: anywhere; }
.sh-bubble::after { position: absolute; bottom: -6px; left: 50%; width: 0; height: 0; content: ''; border-left: 6px solid transparent; border-right: 6px solid transparent; border-top: 6px solid var(--v4-control, #fff); transform: translateX(-50%); pointer-events: none; }
.sh-pet { position: relative; flex-shrink: 0; cursor: pointer; border-radius: 10px; }
.stitch-home, .sh-center { scrollbar-width: none; }
.stitch-home::-webkit-scrollbar, .sh-center::-webkit-scrollbar { display: none; }
.sh-sprite-position { position: absolute; }
.sh-pet :deep(.sprite-frame) { image-rendering: pixelated; pointer-events: none; }
.sh-pet :deep(.sprite-stage) { pointer-events: none; }
.sh-pet :deep(.sprite-recovery) { pointer-events: auto; width: 100%; height: 100%; min-height: 38px; padding: 12px; font: inherit; color: var(--v4-muted, #65676b); background: var(--v4-control, #fff); white-space: normal; }
.stitch-home .sh-primary { padding: 0 20px; background: var(--v4-primary, #111); color: var(--v4-on-primary, #fff); }
.stitch-home .sh-primary:hover:not(:disabled) { background: var(--v4-primary, #111); opacity: .9; }
.stitch-home .sh-primary:active:not(:disabled) { opacity: .8; }
.stitch-home .sh-secondary { padding: 0 16px; border: 1px solid var(--v4-line, #d9d9d9); background: var(--v4-control, #fff); }
.sh-hint { max-width: 100%; margin: 0; color: var(--v4-muted, #65676b); font-size: 12px; line-height: 18px; text-align: center; }
.sh-recovery-actions { display: flex; align-items: center; justify-content: center; flex-wrap: wrap; gap: 8px; max-width: 100%; }
.sh-missing { display: flex; flex-direction: column; align-items: center; flex-shrink: 0; gap: 12px; width: 100%; max-width: 360px; margin: auto; text-align: center; }
.sh-state-icon { display: flex; align-items: center; justify-content: center; width: 44px; height: 44px; border: 1px solid var(--v4-line, #d9d9d9); border-radius: 50%; background: var(--v4-control, #fff); }
.sh-missing strong { max-width: 100%; font-size: 16px; line-height: 24px; font-weight: 700; overflow-wrap: anywhere; }
.sh-missing p { margin: 0; color: var(--v4-muted, #65676b); }
.sh-missing .sh-recovery-actions { margin-top: 4px; }
.sh-action-error { display: flex; align-items: center; justify-content: center; flex-shrink: 0; flex-wrap: wrap; gap: 8px; width: 100%; max-width: 440px; margin-top: 12px; color: var(--v4-muted, #65676b); }
.sh-action-error span { width: 100%; text-align: center; overflow-wrap: anywhere; }
.sh-next { display: flex; align-items: center; justify-content: space-between; flex-shrink: 0; gap: 12px; height: 52px; min-height: 52px; padding: 0 16px; border-top: 1px solid rgb(0 0 0 / 5%); background: var(--v4-surface, #e7e8ea); color: var(--v4-muted, #65676b); }
.sh-next-main { display: flex; align-items: center; min-width: 0; gap: 8px; overflow: hidden; }
.sh-next .sh-due { flex-shrink: 0; color: var(--v4-text, #191919); font-weight: 600; white-space: nowrap; }
.sh-title { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sh-overdue { flex-shrink: 0; font-weight: 600; white-space: nowrap; color: var(--dn-danger, #c43d3d); }
@media (max-width: 680px) {
  .stitch-home { padding: 16px; }
}
@media (prefers-reduced-motion: reduce) { .stitch-home button { transition: none; } }
</style>
