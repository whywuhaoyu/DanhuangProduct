<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { ArrowRight, Clock3, RefreshCw } from "@lucide/vue";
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
const currentAction = ref("idle");
const previewRevision = ref(0);
const now = ref(Date.now());
const visibleBounds = ref<{ x: number; y: number; width: number; height: number } | null>(null);
let unlisten: UnlistenFn | null = null;
let reminderRequest = 0;
let actionRequest = 0;
let clickTimer = 0;
let actionTimer = 0;
let clockTimer = 0;
let disposed = false;

const petName = computed(() => props.manifest.pet.display_name);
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
const spriteScale = computed(() => Math.min(170 / crop.value.width, 180 / crop.value.height));
const figureStyle = computed(() => ({ width: `${crop.value.width * spriteScale.value}px`, height: `${crop.value.height * spriteScale.value}px` }));
const spritePosition = computed(() => ({ left: `${-crop.value.x * spriteScale.value}px`, top: `${-crop.value.y * spriteScale.value}px` }));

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
  window.clearTimeout(clickTimer);
  window.clearTimeout(actionTimer);
  playing.value = false;
  visibleBounds.value = null;
  currentAction.value = idleAction.value;
  previewRevision.value += 1;
  actionError.value = "";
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
  disposed = true;
  reminderRequest += 1;
  actionRequest += 1;
  unlisten?.();
  window.clearTimeout(clickTimer);
  window.clearTimeout(actionTimer);
  window.clearInterval(clockTimer);
});
</script>

<template>
  <section class="stitch-home">
    <div class="sh-stage">
      <header class="sh-greeting">
        <h1>{{ greeting }}</h1>
        <p>{{ petVisible ? `${petName}的陪伴空间` : '桌宠已隐藏 · 这里是形象预览' }}</p>
      </header>

      <div class="sh-center">
        <div v-if="visibleBounds" class="sh-bubble" aria-hidden="true">我在，慢慢来。</div>
        <div v-if="playableActions.length" class="sh-pet" :style="figureStyle" :role="visibleBounds ? 'button' : undefined" :tabindex="visibleBounds ? 0 : undefined" :aria-label="`摸摸${petName}，双击开始聊天`" :aria-disabled="playing" @click="clickPet" @dblclick="chatWithPet" @keydown="petKeyboard">
          <div class="sh-sprite-position" :style="spritePosition">
            <SpritePlayer :key="`${manifest.pet.id}-${previewRevision}`" :manifest="manifest" :action-id="currentAction" :scale="spriteScale" :speed="runtime.settings.animation_speed" alpha-hit-test @shape="rememberVisibleBounds" @finished="currentAction !== idleAction && finishAction()" />
          </div>
        </div>
        <div v-else class="sh-missing" role="status"><strong>暂时没能显示{{ petName }}</strong><span>当前形象没有可播放素材</span></div>
        <div v-if="visibleBounds" class="sh-ground" aria-hidden="true" />
        <div class="sh-hints">
          <button v-if="visibleBounds" type="button" :disabled="playing" @click="playFriendlyAction">摸摸{{ petName }}</button>
          <template v-else><button type="button" @click="resetPreview"><RefreshCw :size="14" />重新读取</button><button type="button" @click="emit('navigate', 'identity')">管理素材</button></template>
        </div>
        <div v-if="actionError" class="sh-action-error" role="status"><span>{{ actionError }}</span><button type="button" @click="playFriendlyAction">重试</button><button type="button" @click="emit('navigate', 'actions')">管理动作</button></div>
      </div>

      <div class="sh-next" aria-label="下一件事">
        <template v-if="reminderError"><div class="sh-next-main" role="status"><Clock3 :size="15" /><span class="sh-reminder-error" :title="reminderError">事项暂未读取</span></div><button type="button" :disabled="reminderLoading" @click="loadUpcoming"><RefreshCw :size="14" />重试</button></template>
        <template v-else-if="reminderLoading"><div class="sh-next-main" role="status"><Clock3 :size="15" /><span>正在读取事项…</span></div></template>
        <template v-else-if="nextReminder"><div class="sh-next-main" :title="fullDue(nextReminder)"><Clock3 :size="15" /><span v-if="isOverdue" class="sh-overdue">已逾期</span><time class="sh-due" :datetime="effectiveDue(nextReminder)">{{ formatDue(effectiveDue(nextReminder)) }}</time><span class="sh-title">{{ nextReminder.title }}</span></div><button type="button" aria-label="到今天查看提醒详情" @click="emit('navigate', 'reminders')">查看<ArrowRight :size="14" /></button></template>
        <template v-else><div class="sh-next-main"><Clock3 :size="15" /><span>暂无定时事项</span></div><button type="button" @click="emit('navigate', 'reminders')">今天<ArrowRight :size="14" /></button></template>
      </div>
    </div>
  </section>
</template>

<style scoped>
.stitch-home { container-type: inline-size; display: flex; flex: 1; width: 100%; height: 100%; min-width: 0; min-height: 0; background: var(--s-surface, #fff); color: var(--s-text, #202126); font-size: 14px; line-height: 1.5; }
.stitch-home *, .stitch-home *::before, .stitch-home *::after { box-sizing: border-box; }
.stitch-home button { display: inline-flex; align-items: center; justify-content: center; gap: 4px; margin: 0; padding: 3px 10px; min-height: 28px; border: 0; border-radius: 4px; background: transparent; box-shadow: none; color: var(--s-muted, #60646c); font: inherit; font-size: 14px; cursor: pointer; transition: background-color 100ms, color 100ms; }
.stitch-home button:hover:not(:disabled) { background: var(--s-hover, #f5f6f8); color: var(--s-text, #202126); }
.stitch-home button:disabled { cursor: default; opacity: .6; }
.stitch-home button:focus-visible, .sh-pet:focus-visible { outline: 2px solid var(--s-accent, #3565d8); outline-offset: 4px; }
.stitch-home svg { flex-shrink: 0; }
.sh-stage { display: flex; flex: 1; flex-direction: column; justify-content: space-between; min-width: 0; min-height: 0; padding: 16px 24px 8px; overflow: auto; }
.sh-greeting { flex-shrink: 0; }
.sh-greeting h1 { margin: 0 0 2px; font-size: 20px; font-weight: 600; line-height: 1.25; letter-spacing: -.2px; }
.sh-greeting p { margin: 0; color: var(--s-muted, #60646c); font-size: 13px; }
.sh-center { display: flex; flex: 1; flex-direction: column; justify-content: center; align-items: center; min-height: 270px; position: relative; margin-top: -6px; padding: 12px 0; }
.sh-bubble { position: relative; z-index: 1; flex-shrink: 0; margin-bottom: 15px; padding: 5px 12px; border: 1px solid var(--s-line, #e5e7eb); border-radius: 8px; box-shadow: 0 2px 6px rgb(0 0 0 / 4%); background: var(--s-composer, #fff); color: var(--s-text, #202126); font-size: 14px; font-weight: 500; white-space: nowrap; }
.sh-bubble::before, .sh-bubble::after { position: absolute; top: 100%; left: 50%; content: ''; border: solid transparent; transform: translateX(-50%); pointer-events: none; }
.sh-bubble::before { border-width: 6px; border-top-color: var(--s-line, #e5e7eb); }
.sh-bubble::after { border-width: 5px; border-top-color: var(--s-composer, #fff); }
.sh-pet { position: relative; flex-shrink: 0; cursor: pointer; border-radius: 6px; }
.sh-sprite-position { position: absolute; }
.sh-pet :deep(.sprite-frame) { image-rendering: auto; pointer-events: none; }
.sh-pet :deep(.sprite-stage) { pointer-events: none; }
.sh-pet :deep(.sprite-recovery) { pointer-events: auto; min-height: 36px; font: inherit; font-size: 14px; color: var(--s-muted, #60646c); background: transparent; }
.sh-ground { display: none; width: 240px; height: 1px; flex-shrink: 0; background: linear-gradient(90deg, transparent, var(--s-line, #e5e7eb), transparent); }
.sh-hints { display: flex; justify-content: center; align-items: center; gap: 4px; margin-top: 8px; flex-shrink: 0; }
.sh-missing { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; width: 240px; height: 180px; color: var(--s-muted, #60646c); text-align: center; }
.sh-action-error { display: flex; align-items: center; justify-content: center; flex-wrap: wrap; gap: 4px; max-width: 100%; margin-top: 6px; font-size: 13px; color: var(--s-muted, #60646c); }
.sh-action-error span { overflow-wrap: anywhere; }
.sh-action-error button { font-size: 13px; }
.sh-next { display: flex; align-items: center; justify-content: space-between; gap: 12px; height: 36px; min-height: 36px; flex-shrink: 0; border-top: 1px solid var(--s-hairline, #f0f2f5); padding: 0 4px; color: var(--s-muted, #60646c); font-size: 14px; }
.sh-next-main { display: flex; align-items: center; min-width: 0; gap: 8px; }
.sh-next .sh-due { color: var(--s-text, #202126); font-weight: 500; white-space: nowrap; flex-shrink: 0; }
.sh-title { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sh-overdue { white-space: nowrap; font-size: 12px; color: var(--s-text, #202126); }
.stitch-home .sh-next button { flex-shrink: 0; min-height: 32px; padding: 3px 6px; font-size: 14px; }
@container (min-width: 760px) {
  .sh-stage { padding: 24px 32px 12px; }
  .sh-greeting h1 { margin-bottom: 4px; font-size: 22px; letter-spacing: -.3px; }
  .sh-bubble { padding: 6px 14px; }
  .sh-ground { display: block; }
  .sh-next { height: 38px; min-height: 38px; }
}
@media (prefers-reduced-motion: reduce) { .stitch-home button { transition: none; } }
</style>
