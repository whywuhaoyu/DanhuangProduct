<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  BellRing,
  Check,
  Clock3,
  Pencil,
  Pin,
  PinOff,
  Plus,
  RotateCcw,
  Trash2,
} from "@lucide/vue";
import { isTauri, runtimeApi } from "../../api/runtime";
import type { TodoInput, TodoSummary } from "../../types/runtime";

const props = withDefaults(defineProps<{ compact?: boolean }>(), { compact: false });

const todos = ref<TodoSummary[]>([]);
const filter = ref<"open" | "done" | "all">("open");
const title = ref("");
const dueAt = ref("");
const priority = ref("普通");
const category = ref("生活");
const saving = ref(false);
const error = ref("");
const editing = ref<TodoSummary | null>(null);
const editForm = ref<TodoInput>({ title: "" });
let unlisten: UnlistenFn | null = null;

const visibleTodos = computed(() =>
  todos.value.filter((todo) => filter.value === "all" || todo.status === filter.value),
);
const openCount = computed(() => todos.value.filter((todo) => todo.status === "open").length);
const importantCount = computed(
  () => todos.value.filter((todo) => todo.status === "open" && todo.priority === "重要").length,
);

async function refresh() {
  try {
    todos.value = await runtimeApi.listTodos();
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  }
}

async function create() {
  if (!title.value.trim()) return;
  saving.value = true;
  error.value = "";
  try {
    await runtimeApi.createTodo({
      title: title.value,
      due_at: dueAt.value,
      priority: priority.value,
      category: category.value,
      repeat: "none",
    });
    title.value = "";
    dueAt.value = "";
    await refresh();
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    saving.value = false;
  }
}

async function toggleStatus(todo: TodoSummary) {
  await runtimeApi.setTodoStatus(todo.id, todo.status === "open" ? "done" : "open");
  await refresh();
}

async function togglePin(todo: TodoSummary) {
  await runtimeApi.setTodoPinned(todo.id, !todo.pinned);
  await refresh();
}

async function snooze(todo: TodoSummary) {
  await runtimeApi.snoozeTodo(todo.id, 10);
  await refresh();
}

async function remove(todo: TodoSummary) {
  if (!window.confirm(`将“${todo.title}”移入已删除记录？`)) return;
  await runtimeApi.softDeleteTodo(todo.id);
  await refresh();
}

function startEdit(todo: TodoSummary) {
  editing.value = todo;
  editForm.value = {
    title: todo.title,
    note: todo.note,
    category: todo.category,
    priority: todo.priority,
    due_at: todo.due_at,
    repeat: todo.repeat,
    important_interval_minutes: todo.important_interval_minutes,
  };
}

async function saveEdit() {
  if (!editing.value || !editForm.value.title.trim()) return;
  await runtimeApi.updateTodo({ id: editing.value.id, ...editForm.value });
  editing.value = null;
  await refresh();
}

function formatDue(value: string) {
  if (!value) return "未设置时间";
  const date = new Date(value);
  return Number.isNaN(date.getTime())
    ? value.replace("T", " ")
    : date.toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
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
      <div>
        <span class="eyebrow">不用一直惦记</span>
        <h2>提醒</h2>
        <p>把下一件事写下来，合适的时候它会来提醒你。</p>
      </div>
      <div class="reminder-counters" aria-label="提醒概览">
        <span><strong>{{ openCount }}</strong>待处理</span>
        <span v-if="importantCount"><strong>{{ importantCount }}</strong>重要</span>
      </div>
    </header>

    <form class="reminder-composer" @submit.prevent="create">
      <div class="reminder-form-fields">
        <label class="field grow-field">
          <span>记住一件事</span>
          <input v-model="title" maxlength="120" placeholder="例如：下午三点给妈妈回电话" />
        </label>
        <label class="field">
          <span>什么时候提醒</span>
          <input v-model="dueAt" type="datetime-local" />
        </label>
        <label v-if="!props.compact" class="field small-field">
          <span>优先级</span>
          <select v-model="priority">
            <option>普通</option>
            <option>重要</option>
            <option>低</option>
          </select>
        </label>
      </div>
      <button class="button primary reminder-submit" type="submit" :disabled="saving || !title.trim()">
        <Plus :size="17" />添加提醒
      </button>
    </form>

    <div class="reminder-list-toolbar">
      <div class="segmented-control" aria-label="待办筛选">
        <button v-for="option in ['open', 'done', 'all'] as const" :key="option" type="button" :class="{ active: filter === option }" @click="filter = option">
          {{ option === "open" ? "待处理" : option === "done" ? "已完成" : "全部" }}
        </button>
      </div>
      <span>{{ visibleTodos.length }} 项{{ filter === "open" ? "待处理" : "记录" }}</span>
    </div>

    <p v-if="error" class="inline-alert">{{ error }}</p>

    <div class="todo-list">
      <div v-if="!visibleTodos.length" class="empty-state compact-empty">
        <BellRing :size="24" />
        <strong>{{ filter === "open" ? "现在没有未完成提醒" : "这里还没有记录" }}</strong>
      </div>
      <article v-for="todo in visibleTodos" :key="todo.id" class="todo-item" :class="{ completed: todo.status === 'done', important: todo.priority === '重要' }">
        <button class="todo-check" type="button" :title="todo.status === 'open' ? '标记完成' : '重新打开'" @click="toggleStatus(todo)">
          <Check v-if="todo.status === 'done'" :size="15" />
        </button>
        <div class="todo-content">
          <div class="todo-title-line">
            <strong :title="todo.title">{{ todo.title }}</strong>
            <span v-if="todo.priority === '重要'" class="status-pill status-pill--danger-soft">重要</span>
            <Pin v-if="todo.pinned" :size="13" />
          </div>
          <p v-if="todo.note">{{ todo.note }}</p>
          <span><Clock3 :size="13" />{{ formatDue(todo.snooze_until || todo.due_at) }} · {{ todo.category || "生活" }}</span>
        </div>
        <div class="todo-actions">
          <button type="button" :title="todo.pinned ? '取消置顶' : '置顶'" @click="togglePin(todo)">
            <PinOff v-if="todo.pinned" :size="15" /><Pin v-else :size="15" />
          </button>
          <button v-if="todo.status === 'open'" type="button" title="十分钟后提醒" @click="snooze(todo)">
            <RotateCcw :size="15" />
          </button>
          <button type="button" title="编辑" @click="startEdit(todo)"><Pencil :size="15" /></button>
          <button type="button" title="移入已删除记录" @click="remove(todo)"><Trash2 :size="15" /></button>
        </div>
      </article>
    </div>

    <div v-if="editing" class="modal-backdrop" @click.self="editing = null">
      <form class="modal" @submit.prevent="saveEdit">
        <header><strong>编辑提醒</strong><button type="button" @click="editing = null">取消</button></header>
        <label class="field"><span>提醒内容</span><input v-model="editForm.title" maxlength="120" /></label>
        <label class="field"><span>备注</span><textarea v-model="editForm.note" rows="4" maxlength="1200" /></label>
        <div class="form-row">
          <label class="field"><span>时间</span><input v-model="editForm.due_at" type="datetime-local" /></label>
          <label class="field"><span>优先级</span><select v-model="editForm.priority"><option>普通</option><option>重要</option><option>低</option></select></label>
        </div>
        <footer><button class="button primary" type="submit">保存修改</button></footer>
      </form>
    </div>
  </section>
</template>
