import { reactive } from "vue";

export type ToastTone = "success" | "error" | "info";

export interface ToastItem {
  id: number;
  tone: ToastTone;
  message: string;
}

const state = reactive<{ toasts: ToastItem[] }>({ toasts: [] });
let nextId = 1;

export function useFeedback() {
  return state;
}

export function pushToast(message: string, tone: ToastTone = "info", duration = 3600) {
  const item: ToastItem = { id: nextId++, tone, message };
  state.toasts.push(item);
  window.setTimeout(() => dismissToast(item.id), duration);
  return item.id;
}

export function dismissToast(id: number) {
  const index = state.toasts.findIndex((item) => item.id === id);
  if (index >= 0) state.toasts.splice(index, 1);
}
