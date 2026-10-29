<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy } from "@lucide/vue";
import DueReminderDialog from "../features/reminders/DueReminderDialog.vue";
import ReminderManager from "../features/reminders/ReminderManager.vue";
import { isTauri, runtimeApi } from "../api/runtime";
import { useRuntimeStore } from "../stores/runtime";
import { toUserFacingError } from "../composables/userError";
import type { TodoSummary } from "../types/runtime";
import "../features/reminders/reminder-window.css";

const native = isTauri();
const store = useRuntimeStore();
const dueQueue = ref<TodoSummary[]>([]);
const dueTodo = computed(() => dueQueue.value[0] ?? null);
const busy = ref("");
const openingPanel = ref(false);
const error = ref("");
const windowError = ref("");
const maximized = ref(false);
const unlisteners: UnlistenFn[] = [];
let refreshRevision = 0;
let disposed = false;

async function refreshDue() {
  const revision = ++refreshRevision;
  const items = await runtimeApi.getDueReminders();
  if (disposed || revision !== refreshRevision) return false;
  const remaining = new Map(items.map((todo) => [todo.id, todo]));
  const queue: TodoSummary[] = [];
  for (const todo of dueQueue.value) {
    const updated = remaining.get(todo.id);
    if (updated) queue.push(updated);
    remaining.delete(todo.id);
  }
  dueQueue.value = [...queue, ...remaining.values()];
  return true;
}

async function syncDue() {
  try {
    await refreshDue();
  } catch (reason) {
    error.value = toUserFacingError(reason, "提醒暂时无法读取，请重试。");
  }
}

async function resolveDue(action: "complete" | "snooze_10" | "snooze_30" | "snooze_60", hideWhenEmpty = true) {
  if (!dueTodo.value || busy.value) return false;
  const todoId = dueTodo.value.id;
  busy.value = action;
  error.value = "";
  try {
    await runtimeApi.resolveDueReminder(todoId, action);
  } catch (reason) {
    error.value = toUserFacingError(reason, "提醒状态没有保存，请重试。");
    busy.value = "";
    return false;
  }
  dueQueue.value = dueQueue.value.filter((todo) => todo.id !== todoId);
  try {
    const refreshed = await refreshDue();
    if (hideWhenEmpty && refreshed && !dueQueue.value.length) {
      try {
        await runtimeApi.hideWindow("reminder");
      } catch (reason) {
        error.value = toUserFacingError(reason, "提醒已保存，但窗口暂时无法隐藏。可以再次关闭窗口。");
      }
    }
  } catch (reason) {
    error.value = `提醒已${action === "complete" ? "完成" : "延后"}，但列表暂时无法刷新。${toUserFacingError(reason, "请重新读取提醒。")}`;
  } finally {
    busy.value = "";
  }
  return true;
}

async function closeWindow() {
  if (busy.value || openingPanel.value) return;
  if (dueTodo.value) {
    await resolveDue("snooze_10");
    return;
  }
  try {
    if (!(await refreshDue())) return;
    if (dueTodo.value) await resolveDue("snooze_10");
    else await runtimeApi.hideWindow("reminder");
  } catch (reason) {
    error.value = toUserFacingError(reason, "提醒窗口暂时无法关闭，请重试。");
  }
}

async function openPanel() {
  if (busy.value || openingPanel.value) return;
  openingPanel.value = true;
  error.value = "";
  try {
    if (dueTodo.value && !(await resolveDue("snooze_10", false))) return;
    if (native) await runtimeApi.showPanelPage("reminders");
    else window.location.assign("/?window=panel&page=reminders");
    // 先确认主面板已打开；打开失败时，当前窗口仍保留错误和操作入口。
    if (!dueQueue.value.length && !error.value) {
      try { await runtimeApi.hideWindow("reminder"); }
      catch (reason) { error.value = toUserFacingError(reason, "提醒页面已打开，但当前窗口暂时无法隐藏。"); }
    }
  } catch (reason) {
    error.value = toUserFacingError(reason, "提醒页面没有打开，请在此窗口继续操作。");
  } finally {
    openingPanel.value = false;
  }
}

async function windowAction(action: "minimize" | "maximize" | "close" | "drag") {
  if (!native) return;
  windowError.value = "";
  try {
    const current = getCurrentWindow();
    if (action === "close") await current.close();
    else if (action === "minimize") await current.minimize();
    else if (action === "drag") await current.startDragging();
    else {
      await current.toggleMaximize();
      maximized.value = await current.isMaximized();
    }
  } catch (reason) {
    windowError.value = toUserFacingError(reason, "窗口操作没有完成，请重试。");
  }
}

function drag(event: MouseEvent) {
  if (event.button === 0 && event.detail === 1) void windowAction("drag");
}

async function snoozeDue(minutes: number) {
  if (openingPanel.value) return;
  const action = `snooze_${minutes}` as "snooze_10" | "snooze_30" | "snooze_60";
  await resolveDue(action);
}

function retainListener(unlisten: UnlistenFn) {
  if (disposed) unlisten();
  else unlisteners.push(unlisten);
}

onMounted(async () => {
  void store.initialize().catch(reason => {
    windowError.value = toUserFacingError(reason, "窗口主题暂时无法读取。");
  }).finally(() => { if (disposed) store.dispose(); });
  if (!native) return;
  try {
    retainListener(await listen("reminder-close-requested", closeWindow));
    retainListener(await listen("due-reminders", syncDue));
    retainListener(await listen("reminders-changed", syncDue));
    const current = getCurrentWindow();
    maximized.value = await current.isMaximized();
    retainListener(await current.onResized(() => {
      void current.isMaximized().then(value => { maximized.value = value; }).catch(() => {});
    }));
  } catch (reason) {
    windowError.value = toUserFacingError(reason, "提醒窗口状态暂时无法读取。");
  }
  if (!disposed) await syncDue();
});

onBeforeUnmount(() => {
  disposed = true;
  refreshRevision += 1;
  unlisteners.forEach((unlisten) => unlisten());
  store.dispose();
});
</script>

<template>
  <main class="stitch-ui stitch-reminder-window" :class="{ 'has-due-reminder': dueTodo }">
    <header class="reminder-titlebar">
      <div class="reminder-title-drag" @mousedown="drag" @dblclick="windowAction('maximize')">
        <span>{{ dueTodo ? "到时间了" : "提醒" }}</span>
      </div>
      <div class="reminder-system-buttons">
        <button type="button" title="最小化" aria-label="最小化" :disabled="!native" @click="windowAction('minimize')"><svg width="11" height="1" viewBox="0 0 11 1" fill="currentColor" aria-hidden="true"><rect width="11" height="1" /></svg></button>
        <button type="button" :title="maximized ? '还原' : '最大化'" :aria-label="maximized ? '还原' : '最大化'" :disabled="!native" @click="windowAction('maximize')"><Copy v-if="maximized" :size="11" :stroke-width="1" /><svg v-else width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" aria-hidden="true"><rect x=".5" y=".5" width="9" height="9" /></svg></button>
        <button class="reminder-window-close" type="button" :title="dueTodo ? '关闭并延后10分钟' : '关闭并隐藏'" :aria-label="dueTodo ? '关闭并延后10分钟' : '关闭并隐藏'" :disabled="!native || Boolean(busy) || openingPanel" @click="windowAction('close')"><svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1.2" aria-hidden="true"><path d="m1 1 8 8M9 1 1 9" /></svg></button>
      </div>
    </header>
    <p v-if="windowError" class="reminder-window-feedback" role="alert">{{ windowError }}</p>
    <DueReminderDialog
      v-if="dueTodo"
      :todo="dueTodo"
      :busy="busy || (openingPanel ? 'open-panel' : '')"
      :error="error"
      :remaining="Math.max(0, dueQueue.length - 1)"
      @complete="resolveDue('complete')"
      @snooze="snoozeDue"
      @open-panel="openPanel"
    />
    <div v-show="!dueTodo" class="reminder-list-host">
      <p v-if="error" class="reminder-window-feedback" role="alert">{{ error }}</p>
      <ReminderManager compact :active="!dueTodo" @open-panel="openPanel" />
    </div>
  </main>
</template>
