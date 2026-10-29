<script setup lang="ts">
import { ref, watch } from "vue";
import { Check } from "@lucide/vue";
const props = defineProps<{ modelValue: string; label: string }>();
const emit = defineEmits<{ "update:modelValue": [value: string] }>();
const draft = ref(props.modelValue);
const error = ref("");
const colors = ["#fffaf0", "#ffffff", "#e8f0e9", "#e5eef3", "#efd9c0", "#d59a4d", "#473629", "#27302b"];
watch(() => props.modelValue, value => { draft.value = value; error.value = ""; });
function apply(value: string) {
  const normalized = value.trim();
  if (!/^#[0-9a-f]{6}$/i.test(normalized)) { error.value = "请输入六位颜色码，如 #fffaf0"; return; }
  error.value = "";
  draft.value = normalized;
  emit("update:modelValue", normalized);
}
</script>
<template>
  <div class="color-editor stitch-ui">
    <div class="color-value"><span class="color-sample" :style="{ backgroundColor: modelValue }" /><input v-model="draft" :aria-label="`${label}颜色码`" maxlength="7" spellcheck="false" :aria-invalid="Boolean(error)" @change="apply(draft)" @keydown.enter.prevent="apply(draft)" /><button type="button" :aria-label="`应用${label}颜色`" @click="apply(draft)"><Check :size="15" /></button></div>
    <div class="color-presets" :aria-label="`${label}预设颜色`"><button v-for="color in colors" :key="color" type="button" :aria-label="`${label} ${color}`" :aria-pressed="color.toLowerCase() === modelValue.toLowerCase()" @click="apply(color)"><span :style="{ backgroundColor: color }" aria-hidden="true" /></button></div>
    <span v-if="error" class="color-error" role="alert">{{ error }}</span>
  </div>
</template>
