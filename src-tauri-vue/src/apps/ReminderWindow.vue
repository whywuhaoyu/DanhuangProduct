<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { BellRing, PanelRightOpen } from "@lucide/vue";
import DueReminderDialog from "../features/reminders/DueReminderDialog.vue";
import ReminderManager from "../features/reminders/ReminderManager.vue";
import { isTauri, runtimeApi } from "../api/runtime";
import { toUserFacingError } from "../composables/userError";
import type { TodoSummary } from "../types/runtime";

const dueQueue = ref<TodoSummary[]>([]);
const dueTodo = computed(() => dueQueue.value[0] ?? null);
const busy = ref("");
const error = ref("");
const unlisteners: UnlistenFn[] = [];
let refreshRevision = 0;

async function refreshDue() {
  const revision = ++refreshRevision;
  const items = await runtimeApi.getDueReminders();
  if (revision !== refreshRevision) return false;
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

async function resolveDue(action: "complete" | "snooze_10" | "snooze_30" | "snooze_60") {
  if (!dueTodo.value || busy.value) return false;
  const todoId = dueTodo.value.id;
  busy.value = action;
  error.value = "";
  try {
    await runtimeApi.resolveDueReminder(todoId, action);
    dueQueue.value = dueQueue.value.filter((todo) => todo.id !== todoId);
    const refreshed = await refreshDue();
    if (refreshed && !dueQueue.value.length) await runtimeApi.hideWindow("reminder");
    return true;
  } catch (reason) {
    error.value = toUserFacingError(reason, "提醒状态没有保存，请重试。");
    return false;
  } finally {
    busy.value = "";
  }
}

async function closeWindow() {
  if (busy.value) return;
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
  if (dueTodo.value && !(await resolveDue("snooze_10"))) return;
  try {
    await runtimeApi.showPanelPage("reminders");
  } catch (reason) {
    error.value = toUserFacingError(reason, "提醒页面没有打开，请重试。");
  }
}

async function snoozeDue(minutes: number) {
  const action = `snooze_${minutes}` as "snooze_10" | "snooze_30" | "snooze_60";
  await resolveDue(action);
}

onMounted(async () => {
  if (!isTauri()) return;
  unlisteners.push(await listen("due-reminders", syncDue));
  unlisteners.push(await listen("reminders-changed", syncDue));
  unlisteners.push(await listen("reminder-close-requested", closeWindow));
  await syncDue();
});

onBeforeUnmount(() => {
  refreshRevision += 1;
  unlisteners.forEach((unlisten) => unlisten());
});
</script>

<template>
  <main class="utility-window reminder-window-app" :class="{ 'has-due-reminder': dueTodo }">
    <header class="utility-header">
      <div><BellRing :size="20" /><strong>提醒与待办</strong></div>
      <button class="icon-button subtle" type="button" title="在控制面板打开" @click="openPanel">
        <PanelRightOpen :size="16" />
      </button>
    </header>
    <DueReminderDialog
      v-if="dueTodo"
      :todo="dueTodo"
      :busy="busy"
      :error="error"
      @complete="resolveDue('complete')"
      @snooze="snoozeDue"
      @open-panel="openPanel"
      @close="resolveDue('snooze_10')"
    />
    <template v-else>
      <p v-if="error" class="inline-alert">{{ error }}</p>
      <ReminderManager compact />
    </template>
  </main>
</template>
