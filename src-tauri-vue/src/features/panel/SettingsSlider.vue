<script setup lang="ts">
const props = withDefaults(defineProps<{
  modelValue: number;
  label: string;
  help?: string;
  display: string;
  min: number;
  max: number;
  step: number;
  minLabel?: string;
  maxLabel?: string;
  ariaLabel?: string;
  disabled?: boolean;
}>(), { disabled: false });

const emit = defineEmits<{ "update:modelValue": [value: number] }>();
const id = `settings-slider-${crypto.randomUUID()}`;

function update(event: Event) {
  if (props.disabled) return;
  const val = Number((event.target as HTMLInputElement).value);
  if (Number.isFinite(val)) {
    emit("update:modelValue", Math.min(props.max, Math.max(props.min, val)));
  }
}
</script>

<template>
  <div class="settings-slider-field" :class="{ 'is-disabled': disabled }">
    <div class="settings-slider-heading">
      <label :for="id">{{ label }}</label>
      <strong>{{ display }}</strong>
    </div>
    <div class="settings-slider-track">
      <span>{{ minLabel ?? min }}</span>
      <input
        :id="id"
        type="range"
        :value="modelValue"
        :min="min"
        :max="max"
        :step="step"
        :disabled="disabled"
        :aria-label="ariaLabel || label"
        :aria-valuetext="display"
        :aria-describedby="help ? `${id}-help` : undefined"
        @input="update"
      />
      <span>{{ maxLabel ?? max }}</span>
    </div>
    <small v-if="help" :id="`${id}-help`" class="settings-slider-help">{{ help }}</small>
  </div>
</template>
