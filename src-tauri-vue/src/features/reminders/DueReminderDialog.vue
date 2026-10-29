<script setup lang="ts">
import { computed } from "vue";
import { AlarmClock, ExternalLink } from "@lucide/vue";
import type { TodoSummary } from "../../types/runtime";

const props = defineProps<{ todo: TodoSummary; busy?: string; error?: string; remaining?: number }>();
const emit = defineEmits<{
  complete: [];
  snooze: [minutes: number];
  openPanel: [];
}>();

const dueText = computed(() => {
  const value = props.todo.snooze_until || props.todo.due_at;
  if (!value) return "现在提醒";
  const date = new Date(value);
  return Number.isNaN(date.getTime())
    ? value.replace("T", " ")
    : date.toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false });
});

function repeatLabel(value: string) {
  return ({ daily: "每天", weekly: "每周", monthly: "每月" } as Record<string, string>)[value] ?? "不重复";
}
</script>

<template>
  <section class="reminder-due" aria-live="polite" aria-labelledby="due-reminder-title">
    <div class="reminder-due-content">
      <p class="reminder-due-time"><span><AlarmClock :size="15" /></span>{{ dueText }}</p>
      <h1 id="due-reminder-title">{{ todo.title }}</h1>
      <p v-if="todo.note" class="reminder-due-note">{{ todo.note }}</p>
      <div class="reminder-due-meta"><span>{{ todo.category || "生活" }}</span><span v-if="todo.priority === '重要'" class="reminder-due-important">重要</span><span v-if="todo.repeat !== 'none'">{{ repeatLabel(todo.repeat) }}</span><span>第 {{ todo.remind_count + 1 }} 次提醒</span></div>
      <p v-if="remaining" class="reminder-due-queue">还有 {{ remaining }} 条提醒等待处理</p>
      <button class="reminder-due-link" type="button" :disabled="Boolean(busy)" @click="emit('openPanel')"><ExternalLink :size="14" />查看提醒</button>
    </div>
    <footer class="reminder-due-footer">
      <p v-if="error" class="reminder-due-error" role="alert">{{ error }}</p>
      <button class="reminder-due-complete" type="button" :disabled="Boolean(busy)" @click="emit('complete')">{{ busy === 'complete' ? "正在保存" : "完成" }}</button>
      <div class="reminder-due-hint"><span>稍后提醒</span><span>关闭窗口会延后 10 分钟</span></div>
      <div class="reminder-due-snooze" aria-label="稍后提醒"><button v-for="minutes in [10, 30, 60]" :key="minutes" type="button" :disabled="Boolean(busy)" @click="emit('snooze', minutes)">{{ busy === `snooze_${minutes}` ? "正在保存" : minutes === 60 ? "1 小时" : `${minutes} 分钟` }}</button></div>
    </footer>
  </section>
</template>
