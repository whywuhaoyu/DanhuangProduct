<script setup lang="ts">
import { computed } from "vue";
import { CalendarDays, CircleAlert } from "@lucide/vue";
import type { TodoSummary } from "../../types/runtime";

const props = defineProps<{ todo: TodoSummary; busy?: string; error?: string; remaining?: number; acknowledged?: boolean; retryPresentation?: boolean; presentationBusy?: boolean }>();
const emit = defineEmits<{
  complete: [];
  snooze: [minutes: number];
  openPanel: [];
  retry: [];
}>();

const dueText = computed(() => {
  const value = props.todo.snooze_until || props.todo.due_at;
  if (!value) return "现在提醒";
  const date = new Date(value);
  return Number.isNaN(date.getTime())
    ? value.replace("T", " ")
    : `${date.toLocaleDateString("zh-CN", { month: "long", day: "numeric" })} ${date.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit", hour12: false })}`;
});

function repeatLabel(value: string) {
  return ({ daily: "每天", weekly: "每周", monthly: "每月", yearly: "每年" } as Record<string, string>)[value] ?? "不重复";
}
</script>

<template>
  <section class="reminder-due" aria-live="polite" aria-labelledby="due-reminder-title">
    <div class="reminder-due-content">
      <div v-if="error" class="reminder-due-error" role="alert">
        <span class="reminder-due-error-copy"><CircleAlert :size="16" />{{ error }}</span>
        <button v-if="retryPresentation" class="reminder-due-retry" type="button" :disabled="presentationBusy" @click="emit('retry')">{{ presentationBusy ? "正在保存" : "重试保存记录" }}</button>
      </div>
      <section class="reminder-due-headline">
        <p class="reminder-due-time"><CalendarDays :size="14" :stroke-width="1.6" />{{ dueText }}</p>
        <h1 id="due-reminder-title">{{ todo.title }}</h1>
        <div class="reminder-due-meta"><span>{{ todo.category || "生活" }}</span><span v-if="['重要', '紧急'].includes(todo.priority)" class="reminder-due-important">{{ todo.priority }}</span><span v-if="todo.repeat !== 'none'">{{ repeatLabel(todo.repeat) }}</span><span>{{ acknowledged ? `第${todo.remind_count}次提醒` : "正在确认展示" }}</span><span>{{ todo.remind_once ? "仅到点提醒一次" : todo.important_interval_minutes > 0 ? `每${todo.important_interval_minutes}分钟再次提醒` : "默认每5分钟再次提醒" }}</span></div>
      </section>
      <section v-if="todo.note" class="reminder-due-note-card"><p class="reminder-due-note">{{ todo.note }}</p></section>
      <section class="reminder-due-secondary">
        <p class="reminder-due-queue"><i aria-hidden="true" />{{ remaining ? `还有 ${remaining} 条提醒等待处理` : "当前只有这条提醒" }}</p>
        <button class="reminder-due-link" type="button" :disabled="Boolean(busy)" @click="emit('openPanel')">查看这条提醒</button>
      </section>
    </div>
    <footer class="reminder-due-footer">
      <button class="reminder-due-complete" type="button" :disabled="Boolean(busy)" @click="emit('complete')">{{ busy === 'complete' ? "正在保存" : todo.repeat !== 'none' ? "完成本次" : "完成" }}</button>
      <div class="reminder-due-hint"><span>稍后提醒</span><span>关闭窗口仅暂时收起，不会改动提醒时间</span></div>
      <div class="reminder-due-snooze" aria-label="稍后提醒"><button v-for="minutes in [10, 15, 30, 60, 1440]" :key="minutes" :class="{ 'reminder-due-tomorrow': minutes === 1440 }" type="button" :disabled="Boolean(busy)" @click="emit('snooze', minutes)">{{ busy === `snooze_${minutes}` ? "正在保存" : minutes === 1440 ? "明天 (24小时后)" : minutes === 60 ? "1小时" : `${minutes}分钟` }}</button></div>
    </footer>
  </section>
</template>
