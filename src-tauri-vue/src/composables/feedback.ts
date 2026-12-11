import { reactive } from "vue";

export type ToastTone = "success" | "error" | "info";

export interface ToastItem {
  id: number;
  tone: ToastTone;
  message: string;
  persistent: boolean;
}

const MAX_TOASTS = 3;
const state = reactive<{ toasts: ToastItem[] }>({ toasts: [] });
const timers = new Map<number, number>();
let nextId = 1;

export function useFeedback() {
  return state;
}

function scheduleDismiss(id: number, duration: number) {
  const existing = timers.get(id);
  if (existing !== undefined) window.clearTimeout(existing);
  const timer = window.setTimeout(() => dismissToast(id), duration);
  timers.set(id, timer);
}

export function pauseToast(id: number) {
  const existing = timers.get(id);
  if (existing !== undefined) {
    window.clearTimeout(existing);
    timers.delete(id);
  }
}

export function resumeToast(id: number, duration = 2600) {
  const item = state.toasts.find(t => t.id === id);
  if (!item || item.persistent) return;
  scheduleDismiss(id, duration);
}

export function pushToast(message: string, tone: ToastTone = "info", duration?: number) {
  const trimmed = message.trim();
  if (!trimmed) return 0;
  // 去重：相同文案与级别不重复堆叠
  const duplicate = state.toasts.find(t => t.tone === tone && t.message === trimmed);
  if (duplicate) {
    if (!duplicate.persistent) scheduleDismiss(duplicate.id, duration ?? 3600);
    return duplicate.id;
  }
  while (state.toasts.length >= MAX_TOASTS) {
    const oldest = state.toasts[0];
    if (oldest) dismissToast(oldest.id);
    else break;
  }
  const persistent = tone === "error" && duration === undefined;
  const item: ToastItem = { id: nextId++, tone, message: trimmed, persistent };
  state.toasts.push(item);
  if (!persistent) {
    scheduleDismiss(item.id, duration ?? 3600);
  }
  return item.id;
}

export function dismissToast(id: number) {
  const existing = timers.get(id);
  if (existing !== undefined) {
    window.clearTimeout(existing);
    timers.delete(id);
  }
  const index = state.toasts.findIndex(item => item.id === id);
  if (index >= 0) state.toasts.splice(index, 1);
}
