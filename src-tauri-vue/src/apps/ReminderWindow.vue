<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Clock3, Copy } from "@lucide/vue";
import DueReminderDialog from "../features/reminders/DueReminderDialog.vue";
import ReminderManager from "../features/reminders/ReminderManager.vue";
import { isTauri, runtimeApi } from "../api/runtime";
import { useRuntimeStore } from "../stores/runtime";
import { toUserFacingError } from "../composables/userError";
import { useSafeExit } from "../composables/safeExit";
import type { DueReminderNotice, ReminderResolution } from "../types/runtime";
import "../features/reminders/reminder-window.css";

const native = isTauri();
const store = useRuntimeStore();
const dueQueue = ref<DueReminderNotice[]>([]);
const dueNotice = computed(() => dueQueue.value[0] ?? null);
const dueTodo = computed(() => dueNotice.value?.todo ?? null);
const windowRoot = ref<HTMLElement | null>(null);
const reminderView = ref<InstanceType<typeof ReminderManager> | null>(null);
const presentationError = ref("");
const presentationBusy = ref(false);
const busy = ref("");
const openingPanel = ref(false);
const error = ref("");
const windowError = ref("");
const maximized = ref(false);
const windowBusy = computed(() => Boolean(busy.value) || openingPanel.value || presentationBusy.value);
useSafeExit(() => !!reminderView.value && !windowBusy.value && !reminderView.value.hasExitWork, () => { windowError.value = "请先处理提醒草稿或正在进行的提醒操作，再退出桌宠。"; });
const unlisteners: UnlistenFn[] = [];
let refreshRevision = 0;
let disposed = false;
let presentationRevision = 0;
let ackInFlight: { id: string; promise: Promise<boolean> } | null = null;
let detailsNoticeId = "";

const afterPaint = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));

async function acknowledgeRenderedNotice(notice: DueReminderNotice, revision: number) {
  presentationBusy.value = true;
  presentationError.value = "";
  const current = () => !disposed && revision === presentationRevision && dueNotice.value?.notice_id === notice.notice_id;
  try {
    await nextTick();
    await afterPaint();
    await afterPaint();
    if (!current() || !windowRoot.value?.querySelector(".reminder-due")?.getBoundingClientRect().height) return false;
    if (native) {
      const window = getCurrentWindow();
      if (!(await window.isVisible()) || await window.isMinimized() || !current()) return false;
    }
    const acknowledged = await runtimeApi.ackReminderPresented(notice.notice_id);
    if (!current()) return false;
    refreshRevision++; // 取消 ACK 之前发出的旧队列读回，避免把同一 notice 覆盖回未确认。
    dueQueue.value = dueQueue.value.map(item => item.notice_id === acknowledged.notice_id ? acknowledged : item);
    return true;
  } catch (reason) {
    if (current()) presentationError.value = toUserFacingError(reason, "本次展示记录没有保存，请重试后操作。");
    return false;
  } finally {
    if (current()) presentationBusy.value = false;
  }
}

function ensurePresented(): Promise<boolean> {
  const notice = dueNotice.value;
  if (!notice || disposed) return Promise.resolve(false);
  if (notice.acknowledged) return Promise.resolve(true);
  if (ackInFlight?.id === notice.notice_id) return ackInFlight.promise;
  const pending = { id: notice.notice_id, promise: acknowledgeRenderedNotice(notice, presentationRevision) };
  ackInFlight = pending;
  void pending.promise.finally(() => { if (ackInFlight === pending) ackInFlight = null; });
  return pending.promise;
}

watch(() => dueNotice.value?.notice_id, () => {
  presentationRevision++;
  presentationBusy.value = false;
  presentationError.value = "";
  error.value = "";
  void ensurePresented();
}, { flush: "post" });
watch(() => dueNotice.value?.acknowledged, acknowledged => { if (acknowledged) presentationError.value = ""; });

async function refreshDue() {
  const revision = ++refreshRevision;
  let items: DueReminderNotice[];
  try { items = await runtimeApi.getDueReminders(); }
  catch (reason) {
    if (disposed || revision !== refreshRevision) return false;
    throw reason;
  }
  if (disposed || revision !== refreshRevision) return false;
  dueQueue.value = items; // 顺序由服务端决定；重复提醒的新 notice 必须排在未展示项之后。
  if (detailsNoticeId && !items.some(item => item.notice_id === detailsNoticeId)) {
    detailsNoticeId = "";
    if (!items.length) await runtimeApi.hideWindow("reminder");
  }
  return true;
}

async function syncDue() {
  try {
    if (await refreshDue()) void ensurePresented();
  } catch (reason) {
    error.value = toUserFacingError(reason, "提醒暂时无法读取，请重试。");
  }
}

async function retryPresentation() {
  await syncDue();
  if (await ensurePresented()) {
    try { if (native) await emit("reminders-changed"); }
    catch (reason) { error.value = toUserFacingError(reason, "展示记录已保存，但其他窗口暂未刷新，可手动重新读取历史。"); }
  }
}

async function resolveDue(action: ReminderResolution, hideWhenEmpty = true) {
  if (!dueNotice.value || busy.value) return false;
  const notice = dueNotice.value;
  if (!(await ensurePresented()) || dueNotice.value?.notice_id !== notice.notice_id) return false;
  busy.value = action;
  error.value = "";
  try {
    await runtimeApi.resolveDueReminder(notice.todo.id, notice.notice_id, action);
  } catch (reason) {
    error.value = toUserFacingError(reason, "提醒状态没有保存，请重试。");
    busy.value = "";
    return false;
  }
  dueQueue.value = dueQueue.value.filter(item => item.notice_id !== notice.notice_id);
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
    const notice = dueNotice.value;
    if (notice) {
      if (!(await ensurePresented()) || dueNotice.value?.notice_id !== notice.notice_id) return;
      detailsNoticeId = notice.notice_id;
      await runtimeApi.openReminderDetails(notice.notice_id);
    } else {
      if (native) await runtimeApi.showPanelPage("reminders");
      else window.location.assign("/?window=panel&page=reminders");
    }
  } catch (reason) {
    detailsNoticeId = "";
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
  if (![10, 15, 30, 60, 1440].includes(minutes)) return;
  const action = `snooze_${minutes}` as ReminderResolution;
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
      void ensurePresented();
    }));
    retainListener(await current.onFocusChanged(({ payload }) => { if (payload) void ensurePresented(); }));
  } catch (reason) {
    windowError.value = toUserFacingError(reason, "提醒窗口状态暂时无法读取。");
  }
  if (!disposed) await syncDue();
});

onBeforeUnmount(() => {
  disposed = true;
  presentationRevision++;
  refreshRevision += 1;
  unlisteners.forEach((unlisten) => unlisten());
  store.dispose();
});
</script>

<template>
  <main ref="windowRoot" class="stitch-ui stitch-reminder-window" :class="{ 'has-due-reminder': dueTodo }">
    <header class="reminder-titlebar">
      <div class="reminder-title-drag" @mousedown="drag" @dblclick="windowAction('maximize')">
        <Clock3 v-if="dueTodo" :size="15" :stroke-width="1.8" />
        <span>{{ dueTodo ? "到时间了" : "提醒" }}</span>
      </div>
      <div class="reminder-system-buttons">
        <button type="button" title="最小化" aria-label="最小化" :disabled="!native || windowBusy" @click="windowAction('minimize')"><svg width="11" height="1" viewBox="0 0 11 1" fill="currentColor" aria-hidden="true"><rect width="11" height="1" /></svg></button>
        <button type="button" :title="maximized ? '还原' : '最大化'" :aria-label="maximized ? '还原' : '最大化'" :disabled="!native || windowBusy" @click="windowAction('maximize')"><Copy v-if="maximized" :size="11" :stroke-width="1" /><svg v-else width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" aria-hidden="true"><rect x=".5" y=".5" width="9" height="9" /></svg></button>
        <button class="reminder-window-close" type="button" :title="dueTodo ? '关闭并延后10分钟' : '关闭并隐藏'" :aria-label="dueTodo ? '关闭并延后10分钟' : '关闭并隐藏'" :disabled="!native || windowBusy" @click="windowAction('close')"><svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1.2" aria-hidden="true"><path d="m1 1 8 8M9 1 1 9" /></svg></button>
      </div>
    </header>
    <p v-if="windowError" class="reminder-window-feedback" role="alert">{{ windowError }} <button v-if="reminderView?.hasCreateDraft && !dueTodo" class="s-button" type="button" :disabled="windowBusy" @click="reminderView?.reviewDraft()">查看提醒草稿</button></p>
    <DueReminderDialog
      v-if="dueTodo"
      :todo="dueTodo"
      :busy="busy || (openingPanel ? 'open-panel' : '') || (!dueNotice?.acknowledged ? 'presentation' : '')"
      :error="error || presentationError"
      :acknowledged="dueNotice?.acknowledged ?? false"
      :retry-presentation="Boolean(presentationError)"
      :presentation-busy="presentationBusy"
      :remaining="Math.max(0, dueQueue.length - 1)"
      @complete="resolveDue('complete')"
      @snooze="snoozeDue"
      @open-panel="openPanel"
      @retry="retryPresentation"
    />
    <div v-show="!dueTodo" class="reminder-list-host">
      <p v-if="error" class="reminder-window-feedback" role="alert">{{ error }}</p>
      <ReminderManager ref="reminderView" compact :active="!dueTodo" @open-panel="openPanel" />
    </div>
  </main>
</template>
