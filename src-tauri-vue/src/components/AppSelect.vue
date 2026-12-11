<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { Check, ChevronDown } from "@lucide/vue";
import { rectInBodyCoords } from "../utils/viewportZoom";

const props = withDefaults(defineProps<{
  modelValue?: string;
  options: Array<string | { id: string; label: string }>;
  disabled?: boolean;
  label?: string;
  placeholder?: string;
  editable?: boolean;
  variant?: "default" | "stitch";
}>(), { modelValue: "", disabled: false, label: "", placeholder: "请选择", editable: false, variant: "default" });

const emit = defineEmits<{ "update:modelValue": [value: string] }>();
const root = ref<HTMLElement | null>(null);
const trigger = ref<HTMLElement | null>(null);
const popup = ref<HTMLElement | null>(null);
const opened = ref(false);
const filterQuery = ref("");
const listId = `choice-${crypto.randomUUID()}`;
const position = ref<Record<string, string>>({});

const items = computed(() => props.options.map(item => (typeof item === "string" ? { id: item, label: item } : item)));
const visibleItems = computed(() => {
  if (!props.editable) return items.value;
  const q = filterQuery.value.trim().toLowerCase();
  if (!q) return items.value;
  const filtered = items.value.filter(item => item.label.toLowerCase().includes(q) || item.id.toLowerCase().includes(q));
  return filtered.length ? filtered : items.value;
});
const selectedLabel = computed(() => items.value.find(item => item.id === props.modelValue)?.label || props.modelValue || props.placeholder);

function close(restore = false) {
  if (popup.value) {
    try {
      if (popup.value.matches(":popover-open")) popup.value.hidePopover();
    } catch { /* 忽略不支持或已关闭态 */ }
  }
  opened.value = false;
  filterQuery.value = "";
  if (restore && trigger.value?.isConnected && !props.disabled) trigger.value.focus();
}

function place() {
  if (!opened.value || !root.value || !popup.value) return;
  const { rect, viewportWidth, viewportHeight } = rectInBodyCoords(root.value);
  const width = Math.min(Math.max(rect.width, 180), viewportWidth - 24);
  const below = viewportHeight - rect.bottom - 12;
  const above = rect.top - 12;
  const up = below < 180 && above > below;
  const height = Math.min(280, Math.max(60, up ? above : below));
  position.value = {
    left: `${Math.max(12, Math.min(rect.left, viewportWidth - width - 12))}px`,
    top: up ? "auto" : `${rect.bottom + 4}px`,
    bottom: up ? `${viewportHeight - rect.top + 4}px` : "auto",
    width: `${width}px`,
    maxHeight: `${height}px`,
  };
}

async function open() {
  if (props.disabled) return;
  if (opened.value) { close(true); return; }
  opened.value = true;
  await nextTick();
  if (!opened.value || !popup.value) return;
  place();
  try {
    if (!popup.value.matches(":popover-open")) popup.value.showPopover();
  } catch { /* 兼容非 popover 环境 */ }
  if (!props.editable) {
    (popup.value.querySelector<HTMLElement>('[aria-selected="true"]') || popup.value.querySelector<HTMLElement>('[role="option"]') || popup.value).focus();
  }
}

function onEditableInput(event: Event) {
  const val = (event.target as HTMLInputElement).value;
  filterQuery.value = val;
  emit("update:modelValue", val);
  if (!opened.value && items.value.length) void open();
}

function select(value: string) {
  if (props.disabled) return;
  emit("update:modelValue", value);
  close(true);
}

function keydown(event: KeyboardEvent) {
  if (event.key === "Escape") { event.preventDefault(); close(true); }
  else if (event.key === "Tab") { close(true); }
  else if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
    event.preventDefault();
    const buttons = Array.from(popup.value?.querySelectorAll<HTMLElement>('[role="option"]') || []);
    if (!buttons.length) return;
    const index = buttons.indexOf(document.activeElement as HTMLElement);
    const next = event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1 : (index + (event.key === "ArrowUp" ? -1 : 1) + buttons.length) % buttons.length;
    buttons[next]?.focus();
  }
}

function outside(event: PointerEvent) {
  if (!opened.value || !(event.target instanceof Node)) return;
  if (!root.value?.contains(event.target) && !popup.value?.contains(event.target)) close();
}

watch(opened, active => {
  if (active) {
    document.addEventListener("pointerdown", outside, true);
    window.addEventListener("resize", place);
    document.addEventListener("scroll", place, true);
  } else {
    document.removeEventListener("pointerdown", outside, true);
    window.removeEventListener("resize", place);
    document.removeEventListener("scroll", place, true);
  }
});
watch(() => props.disabled, disabled => { if (disabled) close(); });
onBeforeUnmount(() => {
  close();
  document.removeEventListener("pointerdown", outside, true);
  window.removeEventListener("resize", place);
  document.removeEventListener("scroll", place, true);
});
</script>

<template>
  <div ref="root" class="app-select stitch-ui" :class="{ 'is-disabled': disabled, 'is-editable': editable }">
    <input
      v-if="editable"
      :value="modelValue"
      :disabled="disabled"
      :aria-label="label || '输入或选择'"
      :placeholder="placeholder"
      @input="onEditableInput"
      @keydown.down.prevent.stop="open"
    />
    <button
      ref="trigger"
      class="choice-trigger"
      type="button"
      :disabled="disabled"
      :aria-label="label ? `${label}：${selectedLabel}` : selectedLabel"
      aria-haspopup="listbox"
      :aria-expanded="opened"
      :aria-controls="listId"
      @click.stop="open"
      @keydown.down.prevent.stop="open"
      @keydown.up.prevent.stop="open"
    >
      <span v-if="!editable">{{ selectedLabel }}</span><ChevronDown :size="15" />
    </button>
    <Teleport to="body">
      <div :id="listId" ref="popup" class="choice-popup stitch-ui" popover="manual" role="listbox" :aria-label="label || '可选项'" tabindex="-1" :style="position" @keydown.stop="keydown" @click.stop>
        <button v-for="item in visibleItems" :key="item.id" type="button" role="option" tabindex="-1" :aria-selected="item.id === modelValue" @click="select(item.id)">
          <span>{{ item.label }}</span><Check v-if="item.id === modelValue" :size="15" />
        </button>
        <p v-if="!visibleItems.length" class="choice-empty">暂无可选项{{ editable ? '，可直接输入' : '' }}</p>
      </div>
    </Teleport>
  </div>
</template>
