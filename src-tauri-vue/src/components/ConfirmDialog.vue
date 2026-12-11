<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { AlertTriangle, X } from "@lucide/vue";

const emit = defineEmits<{ confirm: []; cancel: [] }>();
const dialog = ref<HTMLElement | null>(null);
const cancelButton = ref<HTMLButtonElement | null>(null);
const dialogId = `confirm-${crypto.randomUUID()}`;
const previouslyFocused = document.activeElement instanceof HTMLElement ? document.activeElement : null;

function cancel() {
  if (!props.busy) emit("cancel");
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    event.preventDefault();
    cancel();
    return;
  }
  if (event.key !== "Tab" || !dialog.value) return;
  const focusable = Array.from(dialog.value.querySelectorAll<HTMLElement>(
    "button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex='-1'])",
  ));
  if (!focusable.length) return;
  const first = focusable[0];
  const last = focusable[focusable.length - 1];
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault();
    first.focus();
  }
}

const props = withDefaults(defineProps<{
  title: string;
  description: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
  busy?: boolean;
}>(), {
  confirmLabel: "确认",
  cancelLabel: "取消",
  danger: false,
  busy: false,
});

onMounted(() => void nextTick(() => cancelButton.value?.focus()));
onBeforeUnmount(() => previouslyFocused?.focus());
</script>

<template>
  <Teleport to="body">
    <div class="modal-backdrop stitch-ui" v-bind="$attrs" role="presentation" @click.self="cancel">
      <section ref="dialog" class="confirm-dialog" role="alertdialog" aria-modal="true" :aria-labelledby="`${dialogId}-title`" :aria-describedby="`${dialogId}-description`" @keydown="handleKeydown">
        <header>
          <span class="confirm-dialog-icon" :class="{ danger }"><AlertTriangle :size="20" /></span>
          <div><h2 :id="`${dialogId}-title`">{{ title }}</h2><p :id="`${dialogId}-description`">{{ description }}</p></div>
          <button class="icon-button subtle" type="button" title="取消" :disabled="busy" @click="cancel"><X :size="17" /></button>
        </header>
        <div v-if="$slots.default" class="confirm-dialog-body"><slot /></div>
        <footer>
          <button ref="cancelButton" class="button ghost" type="button" :disabled="busy" @click="cancel">{{ cancelLabel }}</button>
          <button class="button" :class="danger ? 'danger' : 'primary'" type="button" :disabled="busy" @click="$emit('confirm')">{{ busy ? "处理中..." : confirmLabel }}</button>
        </footer>
      </section>
    </div>
  </Teleport>
</template>
