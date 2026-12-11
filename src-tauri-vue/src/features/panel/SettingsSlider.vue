<script setup lang="ts">
defineProps<{ modelValue: number; label: string; help?: string; display: string; min: number; max: number; step: number; minLabel?: string; maxLabel?: string; ariaLabel?: string }>();
const emit = defineEmits<{ "update:modelValue": [value: number] }>();
const id = `settings-slider-${crypto.randomUUID()}`;
function update(event: Event) { emit("update:modelValue", Number((event.target as HTMLInputElement).value)); }
</script>

<template>
  <div class="settings-slider-field">
    <div class="settings-slider-heading"><label :for="id">{{ label }}</label><strong>{{ display }}</strong></div>
    <div class="settings-slider-track"><span>{{ minLabel ?? min }}</span><input :id="id" type="range" :value="modelValue" :min="min" :max="max" :step="step" :aria-label="ariaLabel || label" :aria-valuetext="display" :aria-describedby="help ? `${id}-help` : undefined" @input="update" /><span>{{ maxLabel ?? max }}</span></div>
    <small v-if="help" :id="`${id}-help`" class="settings-slider-help">{{ help }}</small>
  </div>
</template>
