<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { X } from "@lucide/vue";

const props = withDefaults(defineProps<{
  title: string;
  description?: string;
  busy?: boolean;
  wide?: boolean;
}>(), {
  description: "",
  busy: false,
  wide: false,
});
const emit = defineEmits<{ close: [] }>();
const dialog = ref<HTMLElement | null>(null);
const closeButton = ref<HTMLButtonElement | null>(null);
const dialogId = `modal-${crypto.randomUUID()}`;
const previouslyFocused = document.activeElement instanceof HTMLElement ? document.activeElement : null;

function close() {
  if (!props.busy) emit("close");
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    event.preventDefault();
    close();
    return;
  }
  if (event.key !== "Tab" || !dialog.value) return;
  const focusable = Array.from(dialog.value.querySelectorAll<HTMLElement>(
    "button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), a[href], [tabindex]:not([tabindex='-1'])",
  ));
  if (!focusable.length) {
    event.preventDefault();
    dialog.value.focus();
    return;
  }
  const first = focusable[0];
  const last = focusable[focusable.length - 1];
  if (document.activeElement === dialog.value) {
    event.preventDefault();
    (event.shiftKey ? last : first).focus();
  } else if (event.shiftKey && document.activeElement === first) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault();
    first.focus();
  }
}

onMounted(() => void nextTick(() => closeButton.value?.focus()));
onBeforeUnmount(() => previouslyFocused?.focus());
</script>

<template>
  <Teleport to="body">
    <div class="modal-backdrop stitch-ui" v-bind="$attrs" role="presentation" @click.self="close">
      <section ref="dialog" class="modal-dialog" :class="{ wide }" tabindex="-1" role="dialog" aria-modal="true" :aria-labelledby="`${dialogId}-title`" :aria-describedby="description ? `${dialogId}-description` : undefined" @keydown="handleKeydown">
        <header class="modal-dialog-header">
          <div><h2 :id="`${dialogId}-title`"><slot name="title">{{ title }}</slot></h2><p v-if="description" :id="`${dialogId}-description`">{{ description }}</p></div>
          <button ref="closeButton" class="icon-button subtle" type="button" title="关闭" :disabled="busy" @click="close"><X :size="17" /></button>
        </header>
        <div class="modal-dialog-body"><slot /></div>
        <footer v-if="$slots.footer" class="modal-dialog-footer"><slot name="footer" /></footer>
      </section>
    </div>
  </Teleport>
</template>
