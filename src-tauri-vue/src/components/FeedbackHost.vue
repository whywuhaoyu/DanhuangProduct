<script setup lang="ts">
import { CircleAlert, CircleCheck, Info, X } from "@lucide/vue";
import { dismissToast, pauseToast, resumeToast, useFeedback } from "../composables/feedback";

const feedback = useFeedback();

function iconFor(tone: string) {
  if (tone === "success") return CircleCheck;
  if (tone === "error") return CircleAlert;
  return Info;
}
</script>

<template>
  <aside class="toast-host stitch-ui" aria-live="polite" aria-atomic="true">
    <div
      v-for="toast in feedback.toasts"
      :key="toast.id"
      class="toast-item"
      :class="`toast-${toast.tone}`"
      @mouseenter="pauseToast(toast.id)"
      @mouseleave="resumeToast(toast.id)"
    >
      <component :is="iconFor(toast.tone)" :size="18" />
      <span>{{ toast.message }}</span>
      <button type="button" title="关闭提示" aria-label="关闭提示" @click="dismissToast(toast.id)"><X :size="16" /></button>
    </div>
  </aside>
</template>
