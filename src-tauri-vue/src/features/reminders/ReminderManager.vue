<script setup lang="ts">
import NumberField from "../../components/NumberField.vue";
import AppSelect from "../../components/AppSelect.vue";
import { computed, onBeforeUnmount, onMounted, reactive, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  BellRing,
  Check,
  ChevronDown,
  Clock3,
  History,
  Pencil,
  Pin,
  PinOff,
  Plus,
  RotateCcw,
  Search,
  Tag,
  Trash2,
  X,
} from "@lucide/vue";
import { runtimeApi, isTauri } from "../../api/runtime";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import ModalDialog from "../../components/ModalDialog.vue";
import DateTimePicker from "../../components/DateTimePicker.vue";
import { pushToast } from "../../composables/feedback";
import { toUserFacingError } from "../../composables/userError";
import type { ReminderHistoryEvent, TodoInput, TodoSummary } from "../../types/runtime";

const props = withDefaults(defineProps<{ compact?: boolean }>(), { compact: false });

const categories = ["生活", "工作", "健康", "学习", "桌宠", "其他"];
const repeats = [
  { id: "none", label: "不重复" },
  { id: "daily", label: "每天" },
  { id: "weekly", label: "每周" },
  { id: "monthly", label: "每月" },
];

const todos = ref<TodoSummary[]>([]);
const history = ref<ReminderHistoryEvent[]>([]);
const filter = ref<"open" | "done" | "all" | "deleted">("open");
const query = ref("");
const categoryFilter = ref("all");
const showDetails = ref(false);
const showHistory = ref(false);
const historyLoading = ref(false);
const loading = ref(true);
const saving = ref(false);
const busyTodoId = ref("");
const error = ref("");
const snoozingTodoId = ref("");
const editing = ref<TodoSummary | null>(null);
const deleting = ref<TodoSummary | null>(null);
const form = reactive<TodoInput>({
  title: "",
  note: "",
  category: "生活",
  priority: "普通",
  due_at: "",
  repeat: "none",
  important_interval_minutes: 0,
});
const editForm = reactive<TodoInput>({ title: "" });
let unlisten: UnlistenFn | null = null;

const visibleTodos = computed(() => {
  const keyword = query.value.trim().toLocaleLowerCase("zh-CN");
  return todos.value.filter((todo) => {
    if (filter.value === "deleted" && !todo.deleted_at) return false;
    if (filter.value !== "deleted" && todo.deleted_at) return false;
    if (filter.value !== "all" && filter.value !== "deleted" && todo.status !== filter.value) return false;
    if (categoryFilter.value !== "all" && todo.category !== categoryFilter.value) return false;
    if (!keyword) return true;
    return `${todo.title} ${todo.note} ${todo.category}`.toLocaleLowerCase("zh-CN").includes(keyword);
  });
});
const openCount = computed(() => todos.value.filter((todo) => todo.status === "open" && !todo.deleted_at).length);
const importantCount = computed(
  () => todos.value.filter((todo) => todo.status === "open" && !todo.deleted_at && todo.priority === "重要").length,
);

function normalizeImportantInterval(value: number | undefined) {
  const minutes = Number(value ?? 0);
  if (!Number.isFinite(minutes) || minutes <= 0) return 0;
  return Math.min(10080, Math.max(5, Math.round(minutes / 5) * 5));
}

async function refresh() {
  if (!todos.value.length) loading.value = true;
  try {
    todos.value = await runtimeApi.listTodos(true);
    if (showHistory.value) await refreshHistory();
  } catch (reason) {
    error.value = toUserFacingError(reason, "暂时无法读取提醒，请重新读取。");
  } finally {
    loading.value = false;
  }
}

async function refreshHistory() {
  historyLoading.value = true;
  try {
    history.value = await runtimeApi.getReminderHistory(100);
  } catch (reason) {
    error.value = toUserFacingError(reason, "提醒历史暂时无法读取，请稍后重试。");
  } finally {
    historyLoading.value = false;
  }
}

async function toggleHistory() {
  showHistory.value = !showHistory.value;
  if (showHistory.value) await refreshHistory();
}

async function create() {
  if (!form.title?.trim() || saving.value) return;
  saving.value = true;
  error.value = "";
  try {
    form.important_interval_minutes = normalizeImportantInterval(form.important_interval_minutes);
    await runtimeApi.createTodo({
      title: form.title,
      note: form.note ?? "",
      due_at: form.due_at ?? "",
      priority: form.priority ?? "普通",
      category: form.category ?? "生活",
      repeat: form.repeat ?? "none",
      important_interval_minutes: Number(form.important_interval_minutes ?? 0),
    });
    resetForm();
    await refresh();
    pushToast("提醒已保存，它会在合适的时候出现。", "success");
  } catch (reason) {
    error.value = toUserFacingError(reason, "提醒没有保存，请检查内容后重试。");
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
  showDetails.value = false;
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
  void withTodoBusy(
    todo,
    () => runtimeApi.setTodoStatus(todo.id, todo.status === "open" ? "done" : "open").then(() => undefined),
    todo.status === "open" ? "已标记为完成。" : "提醒已重新打开。",
  );
}

function togglePin(todo: TodoSummary) {
  void withTodoBusy(
    todo,
    () => runtimeApi.setTodoPinned(todo.id, !todo.pinned).then(() => undefined),
    todo.pinned ? "已取消置顶。" : "已置顶这条提醒。",
  );
}

function snooze(todo: TodoSummary, minutes: number) {
  void withTodoBusy(
    todo,
    () => runtimeApi.snoozeTodo(todo.id, minutes).then(() => undefined),
    `已延后 ${minutes} 分钟。`,
  );
  snoozingTodoId.value = "";
}

function restore(todo: TodoSummary) {
  void withTodoBusy(
    todo,
    () => runtimeApi.restoreTodo(todo.id).then(() => undefined),
    "提醒已恢复。",
  );
}

function startEdit(todo: TodoSummary) {
  editing.value = todo;
  Object.assign(editForm, {
    title: todo.title,
    note: todo.note,
    category: todo.category,
    priority: todo.priority,
    due_at: todo.due_at,
    repeat: todo.repeat,
    important_interval_minutes: todo.important_interval_minutes,
  });
}

async function saveEdit() {
  if (!editing.value || !editForm.title?.trim() || saving.value) return;
  saving.value = true;
  error.value = "";
  try {
    editForm.important_interval_minutes = normalizeImportantInterval(editForm.important_interval_minutes);
    await runtimeApi.updateTodo({
      id: editing.value.id,
      title: editForm.title,
      note: editForm.note,
      category: editForm.category,
      priority: editForm.priority,
      due_at: editForm.due_at,
      repeat: editForm.repeat,
      important_interval_minutes: Number(editForm.important_interval_minutes ?? 0),
    });
    editing.value = null;
    await refresh();
    pushToast("提醒已更新。", "success");
  } catch (reason) {
    error.value = toUserFacingError(reason, "修改没有保存，请重试。");
  } finally {
    saving.value = false;
  }
}

async function confirmDelete() {
  if (!deleting.value || saving.value) return;
  const todo = deleting.value;
  saving.value = true;
  try {
    await runtimeApi.softDeleteTodo(todo.id);
    deleting.value = null;
    await refresh();
    pushToast("已移入已删除记录。", "success");
  } catch (reason) {
    error.value = toUserFacingError(reason, "删除操作没有完成，请重试。");
  } finally {
    saving.value = false;
  }
}

function formatDue(value: string) {
  if (!value) return "未设置时间";
  const date = new Date(value);
  return Number.isNaN(date.getTime())
    ? value.replace("T", " ")
    : date.toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

function repeatLabel(repeat: string) {
  return repeats.find((item) => item.id === repeat)?.label ?? "不重复";
}

function historyLabel(type: string) {
  return ({ created: "新建", edited: "修改", updated: "修改", completed: "完成", reopened: "重新打开", snoozed: "延后", deleted: "删除", restored: "恢复" } as Record<string, string>)[type] ?? type;
}

onMounted(async () => {
  await refresh();
  if (isTauri()) unlisten = await listen("reminders-changed", refresh);
});

onBeforeUnmount(() => unlisten?.());
</script>

<template>
  <section class="reminder-manager" :class="{ compact: props.compact }">
    <header v-if="!props.compact" class="reminder-intro">
      <span class="reminder-caption">安排好时间，专心做眼前的事</span>
      <div class="reminder-counters" aria-label="提醒概览">
        <span><strong>{{ openCount }}</strong>待处理</span>
        <span v-if="importantCount"><strong>{{ importantCount }}</strong>重要</span>
      </div>
    </header>

    <form class="reminder-composer" @submit.prevent="create">
      <div class="reminder-form-fields">
        <label class="field grow-field">
          <span>记住一件事</span>
          <input v-model="form.title" maxlength="120" placeholder="例如：下午三点给妈妈回电话" :disabled="saving" />
        </label>
        <div class="field reminder-time-field">
          <span>什么时候提醒</span>
          <DateTimePicker v-model="form.due_at" :disabled="saving" />
        </div>
        <label class="field small-field">
          <span>优先级</span>
          <AppSelect label="优先级" v-model="form.priority" :disabled="saving" :options="[{ id: '普通', label: '普通' }, { id: '重要', label: '重要' }, { id: '低', label: '低' }]" />
        </label>
      </div>
      <div class="reminder-composer-actions">
        <button class="button ghost" type="button" :aria-expanded="showDetails" @click="showDetails = !showDetails"><ChevronDown :size="16" />{{ showDetails ? "收起详情" : "补充详情" }}</button>
        <button class="button primary reminder-submit" type="submit" :disabled="saving || !form.title?.trim()"><Plus :size="17" />{{ saving ? "保存中..." : "添加提醒" }}</button>
      </div>
      <div v-if="showDetails" class="reminder-detail-fields">
        <label class="field"><span>分类</span><AppSelect label="分类" v-model="form.category" :options="categories" /></label>
        <label class="field"><span>重复</span><AppSelect label="重复" v-model="form.repeat" :options="repeats" /></label>
        <div class="field"><span>重要重复（分钟，0 关闭）</span><NumberField v-model="form.important_interval_minutes" :min="0" :max="10080" :step="5" :disabled="saving" label="重要重复间隔" @blur="form.important_interval_minutes = normalizeImportantInterval(form.important_interval_minutes)" /></div>
        <label class="field reminder-note-field"><span>备注</span><input v-model="form.note" maxlength="1200" placeholder="补充地点、联系人或要带的东西" /></label>
      </div>
    </form>

    <div class="reminder-list-toolbar">
      <div class="segmented-control" aria-label="待办筛选">
        <button v-for="option in ['open', 'done', 'all', 'deleted'] as const" :key="option" type="button" :class="{ active: filter === option }" @click="filter = option">{{ option === "open" ? "待处理" : option === "done" ? "已完成" : option === "deleted" ? "已删除" : "全部" }}</button>
      </div>
      <label class="reminder-search"><Search :size="15" /><input v-model="query" maxlength="120" placeholder="搜索提醒" /></label>
      <label class="reminder-category-filter"><Tag :size="15" /><AppSelect v-model="categoryFilter" label="按分类筛选" :options="['全部分类', ...categories].map((label, i) => ({ id: i ? label : 'all', label }))" /></label>
      <button class="button ghost history-toggle" type="button" :class="{ active: showHistory }" @click="toggleHistory"><History :size="16" />{{ showHistory ? "收起历史" : "查看历史" }}</button>
    </div>

    <p v-if="error" class="inline-alert">{{ error }}</p>

    <div class="todo-list">
      <div v-if="loading" class="loading-state">正在读取提醒...</div>
      <div v-else-if="!visibleTodos.length" class="empty-state compact-empty">
        <BellRing :size="24" />
        <strong>{{ filter === "open" ? "现在没有未完成提醒" : "这里还没有记录" }}</strong>
        <span>{{ query ? "换一个关键词试试。" : "需要的时候随时记下一件事。" }}</span>
      </div>
      <article v-for="todo in visibleTodos" :key="todo.id" class="todo-item" :class="{ completed: todo.status === 'done', important: todo.priority === '重要' }">
        <button v-if="!todo.deleted_at" class="todo-check" type="button" :title="todo.status === 'open' ? '标记完成' : '重新打开'" :disabled="busyTodoId === todo.id" @click="toggleStatus(todo)"><Check v-if="todo.status === 'done'" :size="15" /></button>
        <span v-else class="todo-check deleted"><Trash2 :size="14" /></span>
        <div class="todo-content">
          <div class="todo-title-line"><strong :title="todo.title">{{ todo.title }}</strong><span v-if="todo.priority === '重要'" class="status-pill status-pill--danger-soft">重要</span><Pin v-if="todo.pinned" :size="13" /></div>
          <p v-if="todo.note">{{ todo.note }}</p>
          <span class="todo-metadata"><Clock3 :size="13" />{{ formatDue(todo.snooze_until || todo.due_at) }}<i />{{ todo.category || "生活" }}<i />{{ repeatLabel(todo.repeat) }}</span>
        </div>
        <div v-if="!todo.deleted_at" class="todo-actions">
          <button type="button" :title="todo.pinned ? '取消置顶' : '置顶'" :disabled="busyTodoId === todo.id" @click="togglePin(todo)"><PinOff v-if="todo.pinned" :size="15" /><Pin v-else :size="15" /></button>
          <button v-if="todo.status === 'open'" type="button" title="稍后提醒" :disabled="busyTodoId === todo.id" @click="snoozingTodoId = snoozingTodoId === todo.id ? '' : todo.id"><RotateCcw :size="15" /></button>
          <button type="button" title="编辑" :disabled="busyTodoId === todo.id" @click="startEdit(todo)"><Pencil :size="15" /></button>
          <button type="button" title="移入已删除记录" :disabled="busyTodoId === todo.id" @click="deleting = todo"><Trash2 :size="15" /></button>
        </div>
        <div v-else class="todo-actions"><button type="button" title="恢复提醒" :disabled="busyTodoId === todo.id" @click="restore(todo)"><RotateCcw :size="15" /></button></div>
        <div v-if="snoozingTodoId === todo.id" class="todo-snooze-options"><span>延后多久？</span><button v-for="minutes in [10, 30, 60]" :key="minutes" type="button" @click="snooze(todo, minutes)">{{ minutes }} 分钟</button><button type="button" title="关闭" @click="snoozingTodoId = ''"><X :size="14" /></button></div>
      </article>
    </div>

    <section v-if="showHistory" class="reminder-history" aria-label="提醒历史">
      <header><div><History :size="17" /><strong>提醒历史</strong></div><button class="icon-button subtle" type="button" title="刷新历史" :disabled="historyLoading" @click="refreshHistory"><RotateCcw :size="15" /></button></header>
      <div v-if="historyLoading" class="loading-state">正在读取历史...</div>
      <div v-else-if="!history.length" class="empty-state compact-empty"><History :size="22" /><span>这里会留下新建、完成、延后和删除的记录。</span></div>
      <ol v-else><li v-for="event in history" :key="`${event.time}-${event.todo_id}-${event.event_type}`"><time>{{ formatDue(event.time) }}</time><strong>{{ historyLabel(event.event_type) }}</strong><span>{{ event.title }}</span></li></ol>
    </section>

    <ModalDialog v-if="editing" title="编辑提醒" description="修改后会立即同步到桌宠。" :busy="saving" @close="editing = null">
      <form class="reminder-edit-modal" @submit.prevent="saveEdit">
        <label class="field"><span>提醒内容</span><input v-model="editForm.title" maxlength="120" /></label>
        <label class="field"><span>备注</span><textarea v-model="editForm.note" rows="3" maxlength="1200" /></label>
        <div class="form-row"><div class="field"><span>时间</span><DateTimePicker v-model="editForm.due_at" :disabled="saving" /></div><label class="field"><span>优先级</span><AppSelect label="优先级" v-model="editForm.priority" :options="[{ id: '普通', label: '普通' }, { id: '重要', label: '重要' }, { id: '低', label: '低' }]" /></label></div>
        <div class="form-row"><label class="field"><span>分类</span><AppSelect label="分类" v-model="editForm.category" :options="categories" /></label><label class="field"><span>重复</span><AppSelect label="重复" v-model="editForm.repeat" :options="repeats" /></label></div>
        <div class="field"><span>重要重复（分钟，0 关闭）</span><NumberField v-model="editForm.important_interval_minutes" :min="0" :max="10080" :step="5" :disabled="saving" label="重要重复间隔" @blur="editForm.important_interval_minutes = normalizeImportantInterval(editForm.important_interval_minutes)" /></div>
        <footer><button class="button ghost" type="button" :disabled="saving" @click="editing = null">取消</button><button class="button primary" type="submit" :disabled="saving || !editForm.title?.trim()">{{ saving ? "保存中..." : "保存修改" }}</button></footer>
      </form>
    </ModalDialog>

    <ConfirmDialog v-if="deleting" title="移入已删除记录？" :description="`“${deleting.title}”不会出现在日常列表中，提醒历史会保留这次操作。`" confirm-label="移入记录" danger :busy="saving" @cancel="deleting = null" @confirm="confirmDelete" />
  </section>
</template>
