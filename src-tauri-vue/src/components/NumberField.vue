<script setup lang="ts">
import { ref, watch } from "vue";
import { Minus, Plus } from "@lucide/vue";

const props = withDefaults(defineProps<{
  modelValue?: number;
  min?: number;
  max?: number;
  step?: number;
  disabled?: boolean;
  label?: string;
}>(), { modelValue: 0, min: 0, max: 10080, step: 5, disabled: false, label: "数值" });

const emit = defineEmits<{ "update:modelValue": [value: number]; blur: [] }>();
const draft = ref(String(props.modelValue));

watch(() => props.modelValue, value => {
  if (Number(draft.value) !== value || draft.value.trim() === "") {
    draft.value = String(value);
  }
});

function clamp(value: number) {
  const safe = Number.isFinite(value) ? value : props.min;
  return Math.min(props.max, Math.max(props.min, safe));
}

function set(value: number) {
  if (props.disabled) return;
  const clamped = clamp(value);
  draft.value = String(clamped);
  emit("update:modelValue", clamped);
}

function onInput(event: Event) {
  const raw = (event.target as HTMLInputElement).value;
  draft.value = raw;
  if (raw.trim() === "" || raw === "-" || raw.endsWith(".")) return;
  const parsed = Number(raw);
  if (Number.isFinite(parsed) && parsed >= props.min && parsed <= props.max) {
    emit("update:modelValue", parsed);
  }
}

function commitDraft(triggerBlur = false) {
  const parsed = Number(draft.value.trim());
  set(Number.isFinite(parsed) && draft.value.trim() !== "" ? parsed : props.modelValue);
  if (triggerBlur) emit("blur");
}
</script>

<template>
  <div class="number-field stitch-ui">
    <button type="button" :disabled="disabled || modelValue <= min" :aria-label="`减少${label}`" @click="set(modelValue - step)"><Minus :size="14" /></button>
    <input
      type="text"
      inputmode="decimal"
      :value="draft"
      :disabled="disabled"
      :aria-label="label"
      @input="onInput"
      @blur="commitDraft(true)"
      @keydown.enter.prevent="commitDraft(false)"
    />
    <button type="button" :disabled="disabled || modelValue >= max" :aria-label="`增加${label}`" @click="set(modelValue + step)"><Plus :size="14" /></button>
  </div>
</template>
