<script setup lang="ts">
import "./today.css";
import NumberField from "../../components/NumberField.vue";
import AppSelect from "../../components/AppSelect.vue";
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  BellRing,
  Check,
  ChevronDown,
  Clock3,
  EllipsisVertical,
  ExternalLink,
  History,
  Pencil,
  Pin,
  PinOff,
  Plus,
  RotateCcw,
  Search,
  Trash2,
} from "@lucide/vue";
import { runtimeApi, isTauri } from "../../api/runtime";
import { rectInBodyCoords } from "../../utils/viewportZoom";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import ModalDialog from "../../components/ModalDialog.vue";
import DateTimePicker from "../../components/DateTimePicker.vue";
import { pushToast } from "../../composables/feedback";
import { toUserFacingError } from "../../composables/userError";
import type { ReminderFocusTarget, ReminderHistoryEvent, TodoInput, TodoSummary } from "../../types/runtime";

const props = withDefaults(defineProps<{ compact?: boolean; active?: boolean; focusTarget?: ReminderFocusTarget | null }>(), { compact: false, active: true, focusTarget: null });
const emit = defineEmits<{ openPanel: []; focusFinished: [noticeId: string] }>();
const managerRoot = ref<HTMLElement | null>(null);

const categories = computed(() => [...new Set(["生活", "工作", "健康", "学习", "桌宠", "内容", "灵感", "纪念", "其他", ...todos.value.map(todo => todo.category).filter(Boolean)])]);
const priorities = ["低", "普通", "重要", "紧急"];
const repeats = [
  { id: "none", label: "不重复" },
  { id: "daily", label: "每天" },
  { id: "weekly", label: "每周" },
  { id: "monthly", label: "每月" },
  { id: "yearly", label: "每年" },
];

const todos = ref<TodoSummary[]>([]);
const history = ref<ReminderHistoryEvent[]>([]);
const filter = ref<"open" | "done" | "all" | "deleted">("open");
const query = ref("");
const categoryFilter = ref("all");
const focusFilter = ref("all");
const focusOptions = [{ id: "all", label: "全部范围" }, { id: "today", label: "今天" }, { id: "overdue", label: "逾期" }, { id: "important", label: "重要" }];
const composerId = `reminder-composer-${crypto.randomUUID()}`;
const editorId = `reminder-editor-${crypto.randomUUID()}`;
const showHistory = ref(false);
const historyLoading = ref(false);
const loading = ref(true);
const saving = ref(false);
const parsing = ref(false);
const parseText = ref("");
const editParseText = ref("");
const parseError = ref("");
const parseMessage = ref("");
let parseRevision = 0;
const busyTodoId = ref("");
const error = ref("");
const loadError = ref("");
const historyError = ref("");
const createError = ref("");
const editError = ref("");
const deleteError = ref("");
const creating = ref(false);
const discardCreate = ref(false);
const now = ref(Date.now());
const snoozingTodoId = ref("");
const snoozePopup = ref<HTMLElement | null>(null);
const snoozePosition = ref<Record<string, string>>({});
const snoozeMenuId = `reminder-snooze-${crypto.randomUUID()}`;
const snoozeMinutes = [10, 15, 30, 60, 1440];
const snoozingTodo = computed(() => todos.value.find(todo => todo.id === snoozingTodoId.value));
let snoozeTrigger: HTMLElement | null = null;
const expandedTodoId = ref("");
const editing = ref<TodoSummary | null>(null);
const editBaseline = ref("");
const discardEdit = ref(false);
const deleting = ref<TodoSummary | null>(null);
const form = reactive<TodoInput>({
  title: "",
  note: "",
  category: "生活",
  priority: "普通",
  due_at: "",
  repeat: "none",
  important_interval_minutes: 0,
  remind_once: true,
  source_request_id: crypto.randomUUID(),
});
const editForm = reactive<TodoInput>({ title: "", remind_once: false });
const nagOptions = [
  { id: "once", label: "仅提醒一次（不打扰）" },
  { id: "default", label: "每 5 分钟再次提醒" },
  { id: "custom", label: "自定义间隔（分钟）" },
];
const createNagMode = computed({
  get: () => form.remind_once ? "once" : Number(form.important_interval_minutes ?? 0) > 0 ? "custom" : "default",
  set: (mode: string) => {
    if (mode === "once") { form.remind_once = true; form.important_interval_minutes = 0; }
    else if (mode === "default") { form.remind_once = false; form.important_interval_minutes = 0; }
    else { form.remind_once = false; if (!Number(form.important_interval_minutes)) form.important_interval_minutes = 15; }
  },
});
const editNagMode = computed({
  get: () => editForm.remind_once ? "once" : Number(editForm.important_interval_minutes ?? 0) > 0 ? "custom" : "default",
  set: (mode: string) => {
    if (mode === "once") { editForm.remind_once = true; editForm.important_interval_minutes = 0; }
    else if (mode === "default") { editForm.remind_once = false; editForm.important_interval_minutes = 0; }
    else { editForm.remind_once = false; if (!Number(editForm.important_interval_minutes)) editForm.important_interval_minutes = 15; }
  },
});
let unlisten: UnlistenFn | null = null;
let minuteTimer: ReturnType<typeof setInterval> | undefined;
let disposed = false;
let loadRevision = 0;
let focusRevision = 0;

// 草稿和正在处理的提醒不能随进程退出丢弃。
const hasCreateDraft = computed(() => Boolean(form.title || form.note || form.due_at || parseText.value
  || form.category !== "生活" || form.priority !== "普通" || form.repeat !== "none" || !form.remind_once || Number(form.important_interval_minutes ?? 0) !== 0));
const hasExitWork = computed(() => Boolean(hasCreateDraft.value || creating.value || editing.value || deleting.value || discardEdit.value || saving.value || parsing.value || busyTodoId.value));
defineExpose({ hasExitWork, hasCreateDraft, reviewDraft });

const visibleTodos = computed(() => {
  const keyword = query.value.trim().toLocaleLowerCase("zh-CN");
  const start = new Date(now.value);
  start.setHours(0, 0, 0, 0);
  const end = new Date(start);
  end.setDate(end.getDate() + 1);
  return todos.value.filter((todo) => {
    if (filter.value === "deleted" && !todo.deleted_at) return false;
    if (filter.value !== "deleted" && todo.deleted_at) return false;
    if (filter.value !== "all" && filter.value !== "deleted" && todo.status !== filter.value) return false;
    if (categoryFilter.value !== "all" && todo.category !== categoryFilter.value) return false;
    const stamp = dueDate(todo)?.getTime();
    if (focusFilter.value === "today" && (stamp === undefined || stamp < start.getTime() || stamp >= end.getTime())) return false;
    if (focusFilter.value === "overdue" && (todo.status !== "open" || todo.deleted_at || stamp === undefined || stamp >= now.value)) return false;
    if (focusFilter.value === "important" && !["重要", "紧急"].includes(todo.priority)) return false;
    if (!keyword) return true;
    return `${todo.title} ${todo.note} ${todo.category} ${todo.priority}`.toLocaleLowerCase("zh-CN").includes(keyword);
  });
});
const openCount = computed(() => todos.value.filter((todo) => todo.status === "open" && !todo.deleted_at).length);

function parseLocalDateTime(value: string): Date | null {
  if (!value) return null;
  const normalized = value.trim().replace(/\//g, "-").replace(" ", "T");
  // 无时区的本地日期不能交给 Date 的纯日期 UTC 分支，也不接受自动进位的坏日期。
  const parts = /^(\d{4})-(\d{1,2})-(\d{1,2})(?:T(\d{1,2}):(\d{2})(?::(\d{2}))?)?$/.exec(normalized);
  if (parts) {
    const [, year, month, day, hour = "0", minute = "0", second = "0"] = parts;
    const date = new Date(0);
    date.setFullYear(Number(year), Number(month) - 1, Number(day));
    date.setHours(Number(hour), Number(minute), Number(second), 0);
    return date.getFullYear() === Number(year) && date.getMonth() === Number(month) - 1 && date.getDate() === Number(day)
      && date.getHours() === Number(hour) && date.getMinutes() === Number(minute) && date.getSeconds() === Number(second) ? date : null;
  }
  const date = new Date(normalized);
  return Number.isNaN(date.getTime()) ? null : date;
}

function dueDate(todo: TodoSummary) {
  return parseLocalDateTime(todo.snooze_until || todo.due_at);
}

const todayLabel = computed(() => new Date(now.value).toLocaleDateString("zh-CN", { month: "long", day: "numeric", weekday: "long" }));
const todoGroups = computed(() => {
  const start = new Date(now.value);
  start.setHours(0, 0, 0, 0);
  const end = new Date(start);
  end.setDate(end.getDate() + 1);
  const groups = [
    { id: "overdue", label: "逾期", items: [] as TodoSummary[] },
    { id: "today", label: "今天", items: [] as TodoSummary[] },
    { id: "upcoming", label: "接下来", items: [] as TodoSummary[] },
    { id: "earlier", label: "此前", items: [] as TodoSummary[] },
    { id: "untimed", label: "未定时间", items: [] as TodoSummary[] },
    { id: "unknown", label: "时间待确认", items: [] as TodoSummary[] },
  ];
  for (const todo of visibleTodos.value) {
    const date = dueDate(todo);
    const stamp = date?.getTime();
    const id = stamp === undefined ? (todo.snooze_until || todo.due_at ? "unknown" : "untimed")
      : todo.status === "open" && !todo.deleted_at && stamp < now.value ? "overdue"
      : stamp < start.getTime() ? "earlier"
      : stamp < end.getTime() ? "today" : "upcoming";
    groups.find(group => group.id === id)!.items.push(todo);
  }
  for (const group of groups) group.items.sort((a, b) => Number(b.pinned) - Number(a.pinned) || (dueDate(a)?.getTime() ?? Infinity) - (dueDate(b)?.getTime() ?? Infinity));
  return groups.filter(group => group.items.length);
});

function updateClock() { now.value = Date.now(); }
watch(() => props.active, active => { if (active) updateClock(); else { parseRevision++; parsing.value = false; closeSnooze(); } });

function closeSnooze(restoreFocus = false) {
  if (snoozePopup.value?.isConnected) {
    try {
      if (snoozePopup.value.matches(":popover-open")) snoozePopup.value.hidePopover();
    } catch { /* 忽略已关闭态 */ }
  }
  snoozingTodoId.value = "";
  if (restoreFocus && snoozeTrigger?.isConnected && !snoozeTrigger.hasAttribute("disabled")) snoozeTrigger.focus();
}

function placeSnooze() {
  if (!snoozingTodoId.value || !snoozeTrigger?.isConnected || !snoozePopup.value) return;
  const { zoom, rect, viewportWidth, viewportHeight } = rectInBodyCoords(snoozeTrigger);
  const rawScroll = snoozeTrigger.closest(props.compact ? ".todo-list" : ".today-content-scroll")?.getBoundingClientRect();
  const scroll = rawScroll ? { top: rawScroll.top / zoom, bottom: rawScroll.bottom / zoom } : null;
  if (rect.bottom <= 0 || rect.top >= viewportHeight || (scroll && (rect.bottom <= scroll.top || rect.top >= scroll.bottom))) { closeSnooze(); return; }
  const width = Math.min(190, viewportWidth - 24);
  const below = viewportHeight - rect.bottom - 12;
  const above = rect.top - 12;
  const up = below < 248 && above > below;
  snoozePosition.value = {
    left: `${Math.max(12, Math.min(rect.right - width, viewportWidth - width - 12))}px`,
    top: up ? "auto" : `${rect.bottom + 6}px`,
    bottom: up ? `${viewportHeight - rect.top + 6}px` : "auto",
    width: `${width}px`, maxHeight: `${Math.min(260, Math.max(38, (up ? above : below) - 6))}px`,
  };
}

async function toggleSnooze(todo: TodoSummary, event: Event) {
  if (busyTodoId.value || saving.value || !props.active || !(event.currentTarget instanceof HTMLElement)) return;
  if (snoozingTodoId.value === todo.id) { closeSnooze(true); return; }
  closeSnooze();
  snoozeTrigger = event.currentTarget;
  updateClock();
  snoozingTodoId.value = todo.id;
  await nextTick();
  if (snoozingTodoId.value !== todo.id || !snoozePopup.value || disposed || !props.active) return;
  placeSnooze();
  if (!snoozingTodoId.value) return;
  try {
    if (!snoozePopup.value.matches(":popover-open")) snoozePopup.value.showPopover();
  } catch { /* 兼容非 popover 环境 */ }
  snoozePopup.value.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
}

function snoozeOutside(event: PointerEvent) {
  if (!snoozingTodoId.value || !(event.target instanceof Node)) return;
  if (!snoozeTrigger?.contains(event.target) && !snoozePopup.value?.contains(event.target)) closeSnooze(true);
}

function snoozeKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") { event.preventDefault(); closeSnooze(true); }
  else if (event.key === "Tab") closeSnooze(true);
  else if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
    event.preventDefault();
    const options = Array.from(snoozePopup.value?.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)') ?? []);
    const index = options.indexOf(document.activeElement as HTMLElement);
    const next = event.key === "Home" ? 0 : event.key === "End" ? options.length - 1 : (index + (event.key === "ArrowUp" ? -1 : 1) + options.length) % options.length;
    options[next]?.focus();
  }
}

function snoozeTime(minutes: number) {
  const time = new Date(now.value + minutes * 60_000).toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit", hour12: false });
  return minutes === 1440 ? `次日 ${time}` : time;
}

watch(snoozingTodoId, id => {
  if (id) {
    document.addEventListener("pointerdown", snoozeOutside, true);
    window.addEventListener("resize", placeSnooze);
    document.addEventListener("scroll", placeSnooze, true);
  } else {
    document.removeEventListener("pointerdown", snoozeOutside, true);
    window.removeEventListener("resize", placeSnooze);
    document.removeEventListener("scroll", placeSnooze, true);
  }
});
watch(todos, () => {
  if (snoozingTodoId.value && (!snoozingTodo.value || snoozingTodo.value.status !== "open" || snoozingTodo.value.deleted_at)) closeSnooze(true);
});

function startCreate() { parseError.value = ""; parseMessage.value = ""; creating.value = true; }
function closeCreate() {
  if (saving.value || parsing.value) return;
  if (hasCreateDraft.value) {
    discardCreate.value = true;
    return;
  }
  creating.value = false;
}
function keepCreateDraftAndClose() {
  discardCreate.value = false;
  creating.value = false;
}
function reviewDraft() {
  if (hasCreateDraft.value && !editing.value && !deleting.value && !saving.value && !parsing.value) startCreate();
}
function confirmDiscardCreate() {
  if (saving.value || parsing.value) return;
  resetForm();
  createError.value = "";
  discardCreate.value = false;
  creating.value = false;
}
function parseDraftKey(event: KeyboardEvent, mode: "create" | "edit") {
  if (event.key !== "Enter" || event.isComposing || event.keyCode === 229) return;
  event.preventDefault();
  void parseDraft(mode);
}
async function parseDraft(mode: "create" | "edit") {
  const text = (mode === "create" ? parseText.value : editParseText.value).trim();
  if (!text || saving.value || parsing.value) return;
  const request = ++parseRevision;
  const editingId = mode === "edit" ? editing.value?.id : null;
  parsing.value = true;
  parseError.value = ""; parseMessage.value = "";
  try {
    const parsed = await runtimeApi.previewReminder(text);
    if (request !== parseRevision || !props.active || (mode === "edit" ? editing.value?.id !== editingId : !creating.value)) return;
    Object.assign(mode === "create" ? form : editForm, { title: parsed.title, due_at: parsed.due_at ?? "", category: parsed.category ?? "生活", priority: parsed.priority ?? "普通", repeat: parsed.repeat ?? "none", important_interval_minutes: parsed.important_interval_minutes ?? 0 });
    parseMessage.value = "已填入下方字段，请核对后再保存。备注会保留。";
  } catch (reason) {
    if (request === parseRevision) parseError.value = toUserFacingError(reason, "没有识别到明确时间，请手动选择。");
  } finally { if (request === parseRevision) parsing.value = false; }
}

function normalizeImportantInterval(value: number | undefined) {
  const minutes = Number(value ?? 0);
  if (!Number.isFinite(minutes) || minutes <= 0) return 0;
  return Math.min(10080, Math.max(5, Math.round(minutes / 5) * 5));
}

async function refresh() {
  const revision = ++loadRevision;
  if (!todos.value.length) loading.value = true;
  loadError.value = "";
  try {
    const items = await runtimeApi.listTodos(true);
    if (disposed || revision !== loadRevision) return false;
    todos.value = items;
    if (showHistory.value) await refreshHistory();
    return true;
  } catch (reason) {
    if (!disposed && revision === loadRevision) loadError.value = toUserFacingError(reason, "暂时无法读取提醒，请重新读取。");
    return false;
  } finally {
    if (!disposed && revision === loadRevision) loading.value = false;
  }
}

async function focusRequestedReminder() {
  const target = props.focusTarget;
  const revision = ++focusRevision;
  if (!target || !props.active || props.compact || disposed) return;
  const current = () => !disposed && revision === focusRevision && props.active && props.focusTarget === target;
  try {
    if (editing.value || creating.value || deleting.value || saving.value || parsing.value || busyTodoId.value) {
      throw new Error("请先处理当前提醒草稿或操作，再从提醒窗口重新打开；原提醒仍保留。");
    }
    if (!(await refresh())) throw new Error(loadError.value || "提醒列表未完成读取，请重新打开这条提醒。");
    if (!current()) return;
    const todo = todos.value.find(item => item.id === target.todo_id);
    if (!todo || todo.deleted_at || todo.status !== "open") throw new Error("这条提醒已经变化，请返回提醒窗口重新读取。");
    filter.value = "open"; query.value = ""; categoryFilter.value = "all"; focusFilter.value = "all";
    showHistory.value = false; expandedTodoId.value = todo.id;
    await nextTick();
    await new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
    if (!current()) return;
    const row = Array.from(managerRoot.value?.querySelectorAll<HTMLElement>("[data-reminder-id]") ?? [])
      .find(element => element.dataset.reminderId === target.todo_id);
    if (!row || !row.getBoundingClientRect().height) throw new Error("没有定位到提醒行，原提醒仍保留，请重试。");
    row.scrollIntoView({ block: "center" });
    row.focus({ preventScroll: true });
    if (!current()) return;
    if (document.activeElement !== row) throw new Error("提醒行未取得焦点，原提醒仍保留，请重试。");
    await runtimeApi.confirmReminderDetailsOpened(target.notice_id);
    if (current()) emit("focusFinished", target.notice_id);
  } catch (reason) {
    if (current()) {
      error.value = toUserFacingError(reason, "提醒定位没有完成，原提醒仍保留。");
      emit("focusFinished", target.notice_id);
    }
  }
}

watch(() => [props.focusTarget, props.active] as const, () => { void focusRequestedReminder(); }, { flush: "post" });

async function refreshHistory() {
  historyLoading.value = true;
  historyError.value = "";
  try {
    history.value = await runtimeApi.getReminderHistory(100);
  } catch (reason) {
    historyError.value = toUserFacingError(reason, "提醒历史暂时无法读取，请稍后重试。");
  } finally {
    historyLoading.value = false;
  }
}

async function toggleHistory() {
  showHistory.value = !showHistory.value;
  if (showHistory.value) await refreshHistory();
}

async function create() {
  if (!form.title?.trim() || saving.value || parsing.value) return;
  saving.value = true;
  error.value = "";
  createError.value = "";
  try {
    form.important_interval_minutes = form.remind_once ? 0 : normalizeImportantInterval(form.important_interval_minutes);
    await runtimeApi.createTodo({
      title: form.title,
      note: form.note ?? "",
      due_at: form.due_at ?? "",
      priority: form.priority ?? "普通",
      category: form.category ?? "生活",
      repeat: form.repeat ?? "none",
      important_interval_minutes: Number(form.important_interval_minutes ?? 0),
      remind_once: Boolean(form.remind_once),
      source_request_id: form.source_request_id,
    });
    resetForm();
    creating.value = false;
    await refresh();
    pushToast("提醒已保存，它会在合适的时候出现。", "success");
  } catch (reason) {
    createError.value = toUserFacingError(reason, "提醒没有保存，请检查内容后重试。");
  } finally {
    saving.value = false;
  }
}

function resetForm() {
  form.title = "";
  form.note = "";
  form.due_at = "";
  form.priority = "普通";
  form.category = "生活";
  form.repeat = "none";
  form.important_interval_minutes = 0;
  form.remind_once = true;
  form.source_request_id = crypto.randomUUID();
  parseText.value = ""; parseMessage.value = ""; parseError.value = "";
}

async function withTodoBusy(todo: TodoSummary, action: () => Promise<void>, successMessage: string) {
  if (busyTodoId.value) return;
  busyTodoId.value = todo.id;
  error.value = "";
  try {
    await action();
    await refresh();
    pushToast(successMessage, "success");
  } catch (reason) {
    error.value = toUserFacingError(reason, "操作没有完成，请重试。");
  } finally {
    busyTodoId.value = "";
  }
}

function toggleStatus(todo: TodoSummary) {
  const completingRecurring = todo.status === "open" && todo.repeat !== "none";
  void withTodoBusy(
    todo,
    () => runtimeApi.setTodoStatus(todo.id, todo.status === "open" ? "done" : "open").then(() => undefined),
    completingRecurring ? "已完成本次，下一次重复提醒已自动排期。" : todo.status === "open" ? "已标记为完成。" : "提醒已重新打开。",
  );
}

function togglePin(todo: TodoSummary) {
  void withTodoBusy(
    todo,
    () => runtimeApi.setTodoPinned(todo.id, !todo.pinned).then(() => undefined),
    todo.pinned ? "已取消置顶。" : "已置顶这条提醒。",
  );
}

async function snooze(todo: TodoSummary, minutes: number) {
  if (!snoozeMinutes.includes(minutes) || busyTodoId.value || saving.value || !props.active) return;
  await withTodoBusy(
    todo,
    () => runtimeApi.snoozeTodo(todo.id, minutes).then(() => undefined),
    `已延后 ${minutes} 分钟。`,
  );
  await nextTick();
  if (snoozingTodoId.value === todo.id) closeSnooze(true);
}

function restore(todo: TodoSummary) {
  void withTodoBusy(
    todo,
    () => runtimeApi.restoreTodo(todo.id).then(() => undefined),
    "提醒已恢复。",
  );
}

function startEdit(todo: TodoSummary) {
  editParseText.value = ""; parseError.value = ""; parseMessage.value = "";
  editError.value = "";
  discardEdit.value = false;
  editing.value = todo;
  Object.assign(editForm, {
    title: todo.title,
    note: todo.note,
    category: todo.category,
    priority: todo.priority,
    due_at: todo.due_at,
    repeat: todo.repeat,
    important_interval_minutes: todo.important_interval_minutes,
    remind_once: Boolean(todo.remind_once),
  });
  editBaseline.value = JSON.stringify(editForm);
}

function closeEdit() {
  if (saving.value || parsing.value) return;
  if (JSON.stringify(editForm) !== editBaseline.value) {
    discardEdit.value = true;
    return;
  }
  editing.value = null;
}

function confirmDiscardEdit() {
  if (saving.value) return;
  discardEdit.value = false;
  editing.value = null;
}

async function saveEdit() {
  if (!editing.value || !editForm.title?.trim() || saving.value || parsing.value) return;
  saving.value = true;
  error.value = "";
  editError.value = "";
  try {
    editForm.important_interval_minutes = editForm.remind_once ? 0 : normalizeImportantInterval(editForm.important_interval_minutes);
    await runtimeApi.updateTodo({
      id: editing.value.id,
      title: editForm.title,
      note: editForm.note,
      category: editForm.category,
      priority: editForm.priority,
      due_at: editForm.due_at,
      repeat: editForm.repeat,
      important_interval_minutes: Number(editForm.important_interval_minutes ?? 0),
      remind_once: Boolean(editForm.remind_once),
    });
    editing.value = null;
    await refresh();
    pushToast("提醒已更新。", "success");
  } catch (reason) {
    editError.value = toUserFacingError(reason, "修改没有保存，请重试。");
  } finally {
    saving.value = false;
  }
}

async function confirmDelete() {
  if (!deleting.value || saving.value) return;
  const todo = deleting.value;
  saving.value = true;
  deleteError.value = "";
  try {
    await runtimeApi.softDeleteTodo(todo.id);
    deleting.value = null;
    await refresh();
    pushToast("已移入已删除记录。", "success");
  } catch (reason) {
    deleteError.value = toUserFacingError(reason, "删除操作没有完成，请重试。");
  } finally {
    saving.value = false;
  }
}

function formatDue(value: string) {
  if (!value) return "未设置时间";
  const date = parseLocalDateTime(value);
  return !date
    ? value.replace("T", " ")
    : date.toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

function formatStitchDue(todo: TodoSummary) {
  const value = todo.snooze_until || todo.due_at;
  if (!value) return "未设置时间";
  const date = dueDate(todo);
  if (!date) return `时间待确认：${value}`;
  const today = new Date(now.value);
  const tomorrow = new Date(today);
  tomorrow.setDate(tomorrow.getDate() + 1);
  const sameDay = (a: Date, b: Date) => a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
  const day = sameDay(date, today) ? "今天" : sameDay(date, tomorrow) ? "明天" : date.toLocaleDateString("zh-CN", { year: date.getFullYear() !== today.getFullYear() ? "numeric" : undefined, month: "numeric", day: "numeric" });
  return `${day} ${date.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit", hour12: false })}`;
}

function repeatLabel(repeat: string) {
  return repeats.find((item) => item.id === repeat)?.label ?? `原重复规则：${repeat}`;
}

function historyLabel(type: string) {
  return ({ created: "新建", add: "新建", edited: "修改", edit: "修改", updated: "修改", completed: "完成", complete: "完成", reopened: "重新打开", reopen: "重新打开", snoozed: "延后", snooze: "延后", deleted: "删除", delete: "删除", restored: "恢复", restore: "恢复", remind: "到时提醒", repeat_create: "重复生成", pinned: "置顶", unpinned: "取消置顶" } as Record<string, string>)[type] ?? type;
}

onMounted(async () => {
  minuteTimer = setInterval(updateClock, 60_000);
  window.addEventListener("focus", updateClock);
  if (isTauri()) {
    try {
      const stop = await listen("reminders-changed", refresh);
      if (disposed) { stop(); return; }
      unlisten = stop;
    } catch (reason) {
      error.value = toUserFacingError(reason, "提醒自动刷新暂不可用，可重新读取列表。");
    }
  }
  if (disposed) return;
  if (props.focusTarget && props.active) await focusRequestedReminder();
  else await refresh();
});

onBeforeUnmount(() => {
  disposed = true; parseRevision++; loadRevision++; focusRevision++; closeSnooze(); unlisten?.(); clearInterval(minuteTimer); window.removeEventListener("focus", updateClock);
  document.removeEventListener("pointerdown", snoozeOutside, true); window.removeEventListener("resize", placeSnooze); document.removeEventListener("scroll", placeSnooze, true);
});
</script>

<template>
  <section ref="managerRoot" class="reminder-manager stitch-ui stitch-today" :class="{ compact: props.compact }">
    <header class="today-heading">
      <div><h1>{{ compact ? "今天" : "提醒" }}</h1><span>{{ todayLabel }}</span></div>
      <button class="today-create" type="button" :disabled="saving || parsing || !active" @click="startCreate"><Plus :size="16" />{{ hasCreateDraft ? "继续草稿" : compact ? "新增" : "新建提醒" }}</button>
    </header>
    <ModalDialog :class="{ 'reminder-sheet': !compact }" v-if="active && creating" title="新建提醒" :busy="saving || parsing || discardCreate" :inert="discardCreate" @close="closeCreate">
    <template #title><span class="reminder-dialog-title"><BellRing :size="20" />新建提醒</span></template>
    <form :id="composerId" class="reminder-composer" @submit.prevent="create">
      <section class="reminder-parse"><label :for="`${composerId}-parse`">自然语言快速识别</label><div><input :id="`${composerId}-parse`" v-model="parseText" :disabled="saving || parsing || !active" maxlength="512" placeholder="例如：30分钟后喝水" @keydown="parseDraftKey($event, 'create')" /><button class="button ghost" type="button" :disabled="saving || parsing || !parseText.trim()" @click="parseDraft('create')">{{ parsing ? "解析中…" : "快速解析" }}</button></div><p :class="{ error: parseError }" :role="parseError ? 'alert' : 'status'">{{ parseError || parseMessage || '解析只填表，不自动保存。' }}</p></section>
      <div class="reminder-form-fields">
        <label class="field grow-field">
          <span>提醒标题</span>
          <input v-model="form.title" maxlength="120" placeholder="例如：下午三点给妈妈回电话" :disabled="saving || parsing || !active" />
        </label>
        <label class="field grow-field"><span>备注说明（选填）</span><textarea v-model="form.note" :disabled="saving || parsing || !active" rows="3" maxlength="1200" placeholder="补充地点、联系人或要带的东西" /></label>
        <div class="field reminder-time-field">
          <span>提醒时间</span>
          <DateTimePicker v-model="form.due_at" :disabled="saving || parsing || !active" />
        </div>
        <div class="field"><span>优先级</span><div class="reminder-priorities" role="group" aria-label="优先级"><button v-for="priority in priorities" :key="priority" type="button" :class="{ active: form.priority === priority, urgent: priority === '紧急' }" :aria-pressed="form.priority === priority" :disabled="saving || parsing || !active" @click="form.priority = priority">{{ priority }}</button></div></div>
      </div>
      <div class="field"><span>所属分类</span><AppSelect variant="stitch" :disabled="saving || parsing || !active" label="分类" v-model="form.category" :options="categories" /></div>
      <div class="reminder-detail-fields">
        <div class="field"><span>重复周期</span><AppSelect variant="stitch" :disabled="saving || parsing || !active" label="重复" v-model="form.repeat" :options="repeats" /></div>
        <div class="field"><span>到点后再次提醒</span><AppSelect variant="stitch" :disabled="saving || parsing || !active" label="再次提醒方式" v-model="createNagMode" :options="nagOptions" /></div>
      </div>
      <div v-if="createNagMode === 'custom'" class="field"><span>自定义再次提醒间隔（分钟）</span><NumberField v-model="form.important_interval_minutes" :min="5" :max="10080" :step="5" :disabled="saving || parsing || !active" label="自定义再次提醒间隔" @blur="form.important_interval_minutes = normalizeImportantInterval(form.important_interval_minutes)" /></div>
      <p class="reminder-field-hint">{{ createNagMode === 'once' ? '到点仅提醒一次，不反复弹窗打扰。' : createNagMode === 'default' ? '到点未处理时每 5 分钟再次提醒，直到完成或延后。' : `到点未处理时每 ${form.important_interval_minutes || 15} 分钟再次提醒。` }}</p>
      <p v-if="createError" class="inline-alert" role="alert">{{ createError }}</p>
    </form>
    <template #footer><span class="reminder-draft-status">{{ hasCreateDraft ? '有未保存的草稿' : '填写后点击保存提醒' }}</span><button class="button ghost" type="button" :disabled="saving || parsing || !active" @click="closeCreate">取消</button><button class="button primary" type="submit" :form="composerId" :disabled="saving || parsing || !active || !form.title?.trim()">{{ saving ? "保存中…" : "保存提醒" }}</button></template>
    </ModalDialog>

    <div class="reminder-list-toolbar">
      <div class="segmented-control" aria-label="待办筛选">
        <button v-for="option in ['open', 'all', 'done', 'deleted'] as const" :key="option" type="button" :class="{ active: filter === option }" :aria-pressed="filter === option" @click="filter = option">{{ option === "open" ? "待处理" : option === "done" ? "已完成" : option === "deleted" ? "已删除" : "全部" }}<span v-if="option === 'open'">{{ openCount }}</span></button>
      </div>
      <label class="reminder-search"><Search :size="15" /><input v-model="query" aria-label="搜索提醒" maxlength="120" placeholder="搜索提醒" /></label>
      <div class="reminder-category-filter"><AppSelect variant="stitch" :disabled="!active" v-model="categoryFilter" label="按分类筛选" :options="['全部分类', ...categories].map((label, i) => ({ id: i ? label : 'all', label }))" /></div>
      <div class="reminder-focus-filter"><AppSelect variant="stitch" :disabled="!active" v-model="focusFilter" label="按范围筛选" :options="focusOptions" /></div>
      <button v-if="!compact" class="button ghost history-toggle" type="button" :class="{ active: showHistory }" :title="showHistory ? '收起历史' : '查看历史'" :aria-label="showHistory ? '收起历史' : '查看历史'" :aria-expanded="showHistory" @click="toggleHistory"><History :size="16" /></button>
    </div>

    <div class="today-content-scroll">
    <p v-if="error" class="inline-alert" role="alert">{{ error }}</p>
    <div v-if="loadError" class="inline-alert" role="alert"><span>{{ loadError }}</span><button class="button ghost" type="button" @click="refresh">重新读取</button></div>

    <div class="todo-list" v-show="!(compact && showHistory)">
      <div v-if="loading" class="loading-state">正在读取提醒...</div>
      <div v-else-if="!visibleTodos.length && !loadError" class="empty-state compact-empty">
        <BellRing :size="24" />
        <strong>{{ query || categoryFilter !== "all" || focusFilter !== "all" ? "没有符合条件的提醒" : filter === "open" ? "现在没有未完成提醒" : "这里还没有记录" }}</strong>
        <span>{{ query || categoryFilter !== "all" || focusFilter !== "all" ? "调整筛选条件或关键词试试。" : "需要的时候随时记下一件事。" }}</span>
      </div>
      <section v-for="group in todoGroups" :key="group.id" class="today-group" :class="{ 'is-overdue': group.id === 'overdue' }" :aria-label="group.label || undefined">
      <h2 class="today-group-title">{{ group.label }}<span>{{ group.items.length }} 项</span></h2>
      <article v-for="todo in group.items" :key="todo.id" :data-reminder-id="todo.id" tabindex="-1" class="todo-item" :class="{ completed: todo.status === 'done', important: ['重要', '紧急'].includes(todo.priority) }">
        <button v-if="!todo.deleted_at" class="todo-check" type="button" :title="todo.status === 'open' ? (todo.repeat !== 'none' ? '完成本次' : '标记完成') : '重新打开'" :aria-label="`${todo.status === 'open' ? (todo.repeat !== 'none' ? '完成本次' : '标记完成') : '重新打开'}：${todo.title}`" :disabled="Boolean(busyTodoId)" @click="toggleStatus(todo)"><Check v-if="todo.status === 'done'" :size="15" /></button>
        <span v-else class="todo-check deleted"><Trash2 :size="14" /></span>
        <time v-if="!compact" class="today-time" :title="(todo.snooze_until || todo.due_at).replace('T', ' ')">{{ formatStitchDue(todo) }}<small v-if="group.id === 'overdue'">已逾期</small><small v-else-if="todo.deleted_at">已删除</small><small v-else-if="todo.status === 'done'">已完成</small></time>
        <div class="todo-content">
          <div class="todo-title-line"><strong :title="todo.title">{{ todo.title }}</strong><span v-if="['重要', '紧急'].includes(todo.priority)" class="status-pill status-pill--danger-soft">{{ todo.priority }}</span><Pin v-if="todo.pinned" :size="13" /></div>
          <p v-if="todo.note">{{ todo.note }}</p>
          <span class="todo-metadata"><template v-if="compact"><time :class="{ 'today-time': group.id === 'overdue' }">{{ formatStitchDue(todo) }}</time><i /></template>{{ todo.category || "生活" }}<i />{{ repeatLabel(todo.repeat) }}</span>
        </div>
        <button v-if="compact && !todo.deleted_at" class="reminder-item-more" type="button" :aria-label="`更多操作：${todo.title}`" :aria-expanded="expandedTodoId === todo.id" @click="expandedTodoId = expandedTodoId === todo.id ? '' : todo.id"><EllipsisVertical :size="16" /></button>
        <div v-if="!todo.deleted_at && (!compact || expandedTodoId === todo.id)" class="todo-actions" @keydown.esc.stop="expandedTodoId = ''">
          <button type="button" :title="todo.pinned ? '取消置顶' : '置顶'" :aria-label="todo.pinned ? '取消置顶' : '置顶'" :disabled="Boolean(busyTodoId)" @click="togglePin(todo)"><PinOff v-if="todo.pinned" :size="15" /><Pin v-else :size="15" /></button>
          <button v-if="todo.status === 'open'" class="todo-snooze-trigger" type="button" title="稍后提醒" :aria-label="`稍后提醒：${todo.title}`" aria-haspopup="menu" :aria-expanded="snoozingTodoId === todo.id" :aria-controls="snoozeMenuId" :disabled="Boolean(busyTodoId) || saving || !active" @click="toggleSnooze(todo, $event)" @keydown.down.prevent.stop="toggleSnooze(todo, $event)"><Clock3 :size="14" /><span>稍后提醒</span><ChevronDown :size="12" /></button>
          <button type="button" title="编辑" aria-label="编辑提醒" :disabled="Boolean(busyTodoId)" @click="startEdit(todo)"><Pencil :size="15" /></button>
          <button type="button" title="移入已删除记录" aria-label="移入已删除记录" :disabled="Boolean(busyTodoId)" @click="deleteError = ''; deleting = todo"><Trash2 :size="15" /></button>
        </div>
        <div v-else-if="todo.deleted_at" class="todo-actions"><button type="button" title="恢复提醒" :disabled="busyTodoId === todo.id" @click="restore(todo)"><RotateCcw :size="15" /></button></div>
      </article>
      </section>
    </div>

    <section v-if="showHistory" class="reminder-history" aria-label="提醒历史">
      <header><div><History :size="17" /><strong>提醒历史</strong></div><button class="icon-button subtle" type="button" title="刷新历史" :disabled="historyLoading" @click="refreshHistory"><RotateCcw :size="15" /></button></header>
      <div v-if="historyLoading" class="loading-state">正在读取历史...</div>
      <p v-else-if="historyError" class="inline-alert" role="alert">{{ historyError }}</p>
      <div v-else-if="!history.length" class="empty-state compact-empty"><History :size="22" /><span>这里会留下新建、完成、延后和删除的记录。</span></div>
      <template v-else><p class="reminder-history-summary">最近 {{ history.length }} 条 · 最新记录 {{ formatDue(history[0].time) }}</p><ol><li v-for="(event, index) in history" :key="`${event.time}-${event.todo_id}-${event.event_type}-${index}`"><time>{{ formatDue(event.time) }}</time><strong>{{ historyLabel(event.event_type) }}</strong><div><span>{{ event.title }}</span><p class="reminder-history-details">{{ event.category || '未记录分类' }} · {{ event.priority || '未记录级别' }} · {{ formatDue(event.due_at) }} · {{ repeatLabel(event.repeat) }}<template v-if="event.snooze_minutes != null"> · 延后 {{ event.snooze_minutes }} 分钟</template></p></div></li></ol></template>
    </section>

    </div>
    <footer v-if="compact" class="reminder-window-footer"><button type="button" @click="emit('openPanel')"><ExternalLink :size="14" />在主面板打开</button><button type="button" :aria-expanded="showHistory" @click="toggleHistory"><History :size="14" />{{ showHistory ? "返回事项" : "触发历史" }}</button></footer>

    <Teleport to="body">
      <div :id="snoozeMenuId" ref="snoozePopup" class="todo-snooze-options stitch-ui" popover="manual" role="menu" :aria-label="`稍后提醒：${snoozingTodo?.title ?? ''}`" tabindex="-1" :style="snoozePosition" @keydown.stop="snoozeKeydown" @click.stop>
        <div class="todo-snooze-caption">选择稍后提醒时长</div>
        <button v-for="minutes in snoozeMinutes" :key="minutes" type="button" role="menuitem" tabindex="-1" :disabled="Boolean(busyTodoId) || saving || !active || !snoozingTodo" @click="snoozingTodo && snooze(snoozingTodo, minutes)"><span>{{ minutes === 1440 ? '明天' : minutes === 60 ? '1小时' : `${minutes}分钟` }}</span><span class="todo-snooze-time">{{ minutes === 1440 ? '24小时后' : snoozeTime(minutes) }}</span></button>
      </div>
    </Teleport>

    <ModalDialog :class="{ 'reminder-sheet': !compact }" v-if="active && editing" title="编辑提醒" :busy="saving || parsing" @close="closeEdit">
      <template #title><span class="reminder-dialog-title"><BellRing :size="20" />编辑提醒</span></template>
      <form :id="editorId" class="reminder-edit-modal" @submit.prevent="saveEdit">
        <section class="reminder-parse"><label :for="`${editorId}-parse`">自然语言快速识别</label><div><input :id="`${editorId}-parse`" v-model="editParseText" :disabled="saving || parsing || !active" maxlength="512" placeholder="例如：明天下午三点复习" @keydown="parseDraftKey($event, 'edit')" /><button class="button ghost" type="button" :disabled="saving || parsing || !editParseText.trim()" @click="parseDraft('edit')">{{ parsing ? "解析中…" : "快速解析" }}</button></div><p :class="{ error: parseError }" :role="parseError ? 'alert' : 'status'">{{ parseError || parseMessage || '解析会更新提醒字段，核对后再保存。' }}</p></section>
        <label class="field"><span>提醒标题</span><input v-model="editForm.title" :disabled="saving || parsing || !active" maxlength="120" /></label>
        <label class="field"><span>备注说明（选填）</span><textarea v-model="editForm.note" :disabled="saving || parsing || !active" rows="3" maxlength="1200" /></label>
        <div class="form-row"><div class="field"><span>时间</span><DateTimePicker v-model="editForm.due_at" :disabled="saving || parsing || !active" /></div><div class="field"><span>优先级</span><div class="reminder-priorities" role="group" aria-label="优先级"><button v-for="priority in priorities" :key="priority" type="button" :class="{ active: editForm.priority === priority, urgent: priority === '紧急' }" :aria-pressed="editForm.priority === priority" :disabled="saving || parsing || !active" @click="editForm.priority = priority">{{ priority }}</button></div></div></div>
        <div class="field"><span>所属分类</span><AppSelect variant="stitch" :disabled="saving || parsing || !active" label="分类" v-model="editForm.category" :options="categories" /></div>
        <div class="reminder-detail-fields"><div class="field"><span>重复周期</span><AppSelect variant="stitch" :disabled="saving || parsing || !active" label="重复" v-model="editForm.repeat" :options="repeats" /></div><div class="field"><span>到点后再次提醒</span><AppSelect variant="stitch" :disabled="saving || parsing || !active" label="再次提醒方式" v-model="editNagMode" :options="nagOptions" /></div></div>
        <div v-if="editNagMode === 'custom'" class="field"><span>自定义再次提醒间隔（分钟）</span><NumberField v-model="editForm.important_interval_minutes" :min="5" :max="10080" :step="5" :disabled="saving || parsing || !active" label="自定义再次提醒间隔" @blur="editForm.important_interval_minutes = normalizeImportantInterval(editForm.important_interval_minutes)" /></div>
        <p class="reminder-field-hint">{{ editNagMode === 'once' ? '到点仅提醒一次，不反复弹窗打扰。' : editNagMode === 'default' ? '到点未处理时每 5 分钟再次提醒，直到完成或延后。' : `到点未处理时每 ${editForm.important_interval_minutes || 15} 分钟再次提醒。` }}</p>
        <p v-if="editError" class="inline-alert" role="alert">{{ editError }}</p>
      </form>
      <template #footer><button class="button ghost" type="button" :disabled="saving || parsing || !active" @click="closeEdit">取消</button><button class="button primary" type="submit" :form="editorId" :disabled="saving || parsing || !active || !editForm.title?.trim()">{{ saving ? "保存中…" : "保存修改" }}</button></template>
    </ModalDialog>

    <ConfirmDialog v-if="active && creating && discardCreate" title="如何处理这份提醒草稿？" description="关闭前你可以选择放弃并清空输入，或保留草稿稍后继续编辑。" confirm-label="放弃并清空" cancel-label="保留草稿并关闭" :busy="saving || parsing" @cancel="keepCreateDraftAndClose" @confirm="confirmDiscardCreate" />

    <ConfirmDialog v-if="active && editing && discardEdit" title="放弃未保存的提醒修改？" description="关闭编辑后，这次修改不会保留；已保存的提醒不受影响。" confirm-label="放弃修改" :busy="saving" @cancel="discardEdit = false" @confirm="confirmDiscardEdit" />

    <ConfirmDialog v-if="active && deleting" title="移入已删除记录？" :description="`“${deleting.title}”不会出现在日常列表中，提醒历史会保留这次操作。`" confirm-label="移入记录" danger :busy="saving" @cancel="deleting = null" @confirm="confirmDelete"><p v-if="deleteError" class="inline-alert" role="alert">{{ deleteError }}</p></ConfirmDialog>
  </section>
</template>
