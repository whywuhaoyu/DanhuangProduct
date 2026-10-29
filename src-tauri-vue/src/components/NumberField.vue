<script setup lang="ts">
import { Minus, Plus } from "@lucide/vue";
const props = withDefaults(defineProps<{ modelValue?: number; min?: number; max?: number; step?: number; disabled?: boolean; label?: string }>(), { modelValue: 0, min: 0, max: 10080, step: 5, disabled: false, label: "数值" });
const emit = defineEmits<{ "update:modelValue": [value: number]; blur: [] }>();
function set(value: number) {
  if (!props.disabled) emit("update:modelValue", Math.min(props.max, Math.max(props.min, Number.isFinite(value) ? value : props.min)));
}
function input(event: Event) {
  const field = event.target as HTMLInputElement;
  const value = Math.min(props.max, Math.max(props.min, Number.isFinite(field.valueAsNumber) ? field.valueAsNumber : props.min));
  field.value = String(value);
  set(value);
}
</script>
<template>
  <div class="number-field stitch-ui">
    <button type="button" :disabled="disabled || modelValue <= min" :aria-label="`减少${label}`" @click="set(modelValue - step)"><Minus :size="14" /></button>
    <input type="number" :value="modelValue" :min="min" :max="max" :step="step" :disabled="disabled" :aria-label="label" @input="input" @blur="emit('blur')" @keydown.enter.prevent />
    <button type="button" :disabled="disabled || modelValue >= max" :aria-label="`增加${label}`" @click="set(modelValue + step)"><Plus :size="14" /></button>
  </div>
</template>
