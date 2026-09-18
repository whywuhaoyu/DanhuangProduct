<script setup lang="ts">
import { computed } from "vue";
import { AlarmClock, Check, Clock3, ExternalLink, X } from "@lucide/vue";
import type { TodoSummary } from "../../types/runtime";

const props = defineProps<{ todo: TodoSummary; busy?: string; error?: string }>();
const emit = defineEmits<{
  complete: [];
  snooze: [minutes: number];
  openPanel: [];
  close: [];
}>();

const dueText = computed(() => {
  const value = props.todo.snooze_until || props.todo.due_at;
  if (!value) return "现在提醒";
  const date = new Date(value);
  return Number.isNaN(date.getTime())
    ? value.replace("T", " ")
    : date.toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
});

function repeatLabel(value: string) {
  return ({ daily: "每天", weekly: "每周", monthly: "每月" } as Record<string, string>)[value] ?? "不重复";
}
</script>

<template>
  <section class="due-reminder-dialog" aria-live="assertive">
    <header>
      <div class="due-reminder-icon"><AlarmClock :size="20" /></div>
      <div>
        <span class="eyebrow">该记得这件事了</span>
        <h1>{{ todo.title }}</h1>
      </div>
      <button class="icon-button subtle" type="button" title="10 分钟后提醒" aria-label="10 分钟后提醒" :disabled="Boolean(busy)" @click="emit('close')">
        <X :size="17" />
      </button>
    </header>
    <p v-if="todo.note" class="due-reminder-note">{{ todo.note }}</p>
    <div class="due-reminder-meta">
      <span><Clock3 :size="14" />{{ dueText }}</span>
      <span>{{ todo.category || "生活" }}</span>
      <span v-if="todo.priority === '重要'" class="status-pill status-pill--danger-soft">重要</span>
      <span v-if="todo.repeat !== 'none'" class="status-pill status-pill--info">{{ repeatLabel(todo.repeat) }}</span>
      <span class="status-pill status-pill--neutral">第 {{ todo.remind_count + 1 }} 次提醒</span>
    </div>
    <p v-if="error" class="inline-alert">{{ error }}</p>
    <footer class="due-reminder-actions">
      <button class="button primary" type="button" :disabled="Boolean(busy)" @click="emit('complete')">
        <Check :size="16" />{{ busy === 'complete' ? "处理中" : "完成" }}
      </button>
      <div class="button-row" aria-label="稍后提醒">
        <button v-for="minutes in [10, 30, 60]" :key="minutes" class="button ghost" type="button" :disabled="Boolean(busy)" @click="emit('snooze', minutes)">
          {{ busy === `snooze_${minutes}` ? "处理中" : `${minutes} 分钟后` }}
        </button>
      </div>
      <button class="button ghost" type="button" :disabled="Boolean(busy)" @click="emit('openPanel')">
        <ExternalLink :size="16" />查看提醒
      </button>
    </footer>
  </section>
</template>
