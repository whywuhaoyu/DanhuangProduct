<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  Bell,
  CalendarClock,
  CheckCircle2,
  Heart,
  MessageCircle,
  Play,
  RefreshCw,
  Sparkles,
} from "@lucide/vue";
import SpritePlayer from "../../components/SpritePlayer.vue";
import { isTauri, runtimeApi } from "../../api/runtime";
import { pushToast } from "../../composables/feedback";
import { toUserFacingError } from "../../composables/userError";
import type { PetManifest, RuntimeSummary, TodoSummary } from "../../types/runtime";

const props = defineProps<{ runtime: RuntimeSummary; manifest: PetManifest; petVisible: boolean }>();
const emit = defineEmits<{ navigate: [page: string] }>();
const upcoming = ref<TodoSummary[]>([]);
const reminderLoading = ref(false);
const reminderError = ref("");
let unlisten: UnlistenFn | null = null;

const playableActions = computed(() => props.manifest.actions.filter((action) => action.playable));
const waveAction = computed(() => playableActions.value.find((action) => action.id === "waving")?.id ?? playableActions.value[0]?.id);
const activeReminderCount = computed(() => props.runtime.reminders.open_count + props.runtime.reminders.overdue_count);

async function loadUpcoming() {
  reminderLoading.value = true;
  reminderError.value = "";
  try {
    upcoming.value = (await runtimeApi.listTodos(true))
      .filter((todo) => todo.status === "open" && !todo.deleted_at)
      .sort((left, right) => Number(right.pinned) - Number(left.pinned) || left.due_at.localeCompare(right.due_at))
      .slice(0, 3);
  } catch (reason) {
    reminderError.value = toUserFacingError(reason, "最近提醒暂时无法读取");
  } finally {
    reminderLoading.value = false;
  }
}

async function playFriendlyAction() {
  if (!waveAction.value) {
    pushToast("当前形象还没有可播放的互动动作", "info");
    return;
  }
  try {
    await runtimeApi.playAction(waveAction.value);
  } catch (reason) {
    pushToast(toUserFacingError(reason, "动作没有播放，请重试"), "error");
  }
}

function formatDue(value: string) {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value || "未设置时间";
  return date.toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

onMounted(async () => {
  await loadUpcoming();
  if (isTauri()) unlisten = await listen("reminders-changed", loadUpcoming);
});
onBeforeUnmount(() => unlisten?.());
</script>

<template>
  <div class="home-overview">
    <section class="content-section home-companion">
      <header class="section-heading home-section-heading">
        <div><span class="eyebrow">当前陪伴</span><h2>{{ runtime.current_pet?.display_name }}</h2></div>
        <span class="status-pill" :class="petVisible ? 'status-pill--sage' : 'status-pill--neutral'"><i v-if="petVisible" class="status-dot success" />{{ petVisible ? "正在桌边" : "桌宠已隐藏" }}</span>
      </header>
      <div class="home-companion-body">
        <div class="home-pet-stage" aria-label="当前宠物动作预览">
          <SpritePlayer :manifest="manifest" action-id="idle" :scale="0.56" :speed="runtime.settings.animation_speed" loop />
        </div>
        <div class="home-pet-copy">
          <p>{{ runtime.current_pet?.description || "它会安静待着，也会在你需要时回应。" }}</p>
          <dl class="home-metrics">
            <div><dt>陪伴等级</dt><dd>Lv.{{ runtime.companion.level }} · {{ runtime.companion.title }}</dd></div>
            <div><dt>相伴时间</dt><dd>{{ runtime.companion.hours }} 小时 · 连续 {{ runtime.companion.streak_days }} 天</dd></div>
            <div><dt>可用动作</dt><dd>{{ playableActions.length }} 个 · {{ runtime.total_extension_assets }} 个扩展</dd></div>
          </dl>
          <div class="button-row home-primary-actions">
            <button class="button primary" type="button" @click="runtimeApi.showChatWindow()"><MessageCircle :size="16" />独立对话</button>
            <button class="button ghost" type="button" @click="playFriendlyAction"><Heart :size="16" />摸摸它</button>
          </div>
        </div>
      </div>
    </section>

    <section class="content-section home-status">
      <header class="section-heading home-section-heading"><div><span class="eyebrow">今日状态</span><h2>需要留意的事</h2></div></header>
      <div class="home-status-list">
        <button type="button" @click="emit('navigate', 'reminders')"><Bell :size="17" /><span><strong>{{ activeReminderCount }} 项提醒待处理</strong><small>{{ runtime.reminders.today_count }} 项安排在今天</small></span></button>
        <button type="button" @click="emit('navigate', 'ai')"><Sparkles :size="17" /><span><strong>{{ runtime.ai.key_configured ? runtime.ai.active_provider_name : "本地陪伴可用" }}</strong><small>{{ runtime.ai.status_text }}</small></span></button>
        <button type="button" @click="emit('navigate', 'patrol')"><Play :size="17" /><span><strong>桌面巡游{{ runtime.settings.roam_enabled ? "已开启" : "已关闭" }}</strong><small>{{ runtime.settings.roam_enabled ? "会在空闲时偶尔走动" : "只在你主动互动时行动" }}</small></span></button>
      </div>
    </section>

    <section class="content-section home-reminders">
      <header class="section-heading home-section-heading">
        <div><span class="eyebrow">最近提醒</span><h2>接下来三件事</h2></div>
        <button class="icon-button subtle" type="button" title="刷新提醒" :disabled="reminderLoading" @click="loadUpcoming"><RefreshCw :size="16" /></button>
      </header>
      <p v-if="reminderError" class="inline-alert home-inline-error">{{ reminderError }}</p>
      <div v-else-if="reminderLoading" class="home-loading">正在读取提醒...</div>
      <div v-else-if="!upcoming.length" class="home-empty"><CheckCircle2 :size="20" /><span><strong>现在没有待处理提醒</strong><small>可以先专心做手上的事。</small></span></div>
      <button v-for="todo in upcoming" :key="todo.id" class="home-reminder-row" type="button" @click="emit('navigate', 'reminders')">
        <CalendarClock :size="16" />
        <span><strong>{{ todo.title }}</strong><small>{{ formatDue(todo.due_at) }} · {{ todo.category || "日常" }}</small></span>
        <i v-if="todo.priority === 'important'" class="priority-mark">重要</i>
      </button>
      <button class="text-link home-reminder-link" type="button" @click="emit('navigate', 'reminders')">查看全部提醒</button>
    </section>

    <section class="content-section home-shortcuts">
      <header class="section-heading home-section-heading"><div><span class="eyebrow">常用互动</span><h2>直接开始</h2></div></header>
      <div class="home-shortcut-grid">
        <button type="button" @click="emit('navigate', 'chat')"><MessageCircle :size="17" /><span>在面板对话</span></button>
        <button type="button" @click="emit('navigate', 'reminders')"><Bell :size="17" /><span>记个提醒</span></button>
        <button type="button" @click="emit('navigate', 'actions')"><Play :size="17" /><span>选择动作</span></button>
        <button type="button" @click="emit('navigate', 'identity')"><Heart :size="17" /><span>管理宠物</span></button>
      </div>
    </section>
  </div>
</template>
