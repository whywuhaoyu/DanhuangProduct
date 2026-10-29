<script setup lang="ts">
import type { PanelNavigation } from "../types/runtime";
withDefaults(defineProps<{ active: string; desktopV4?: boolean; position?: PanelNavigation }>(), { desktopV4: false, position: "bottom" });
const emit = defineEmits<{ navigate: [page: string] }>();
const items = [
  { id: "home", label: "陪伴" },
  { id: "chat", label: "聊天" },
  { id: "reminders", label: "今天" },
  { id: "archives", label: "回忆" },
];
</script>
<template>
  <nav class="stitch-ui stitch-nav" :class="{ 'v4-nav': desktopV4 }" :data-position="position" aria-label="主要页面">
    <div class="stitch-nav-group">
      <button v-for="item in items" :key="item.id" type="button" :class="{ active: item.id === active }" :title="item.label" :aria-label="item.label" :aria-current="item.id === active ? 'page' : undefined" @click="emit('navigate', item.id)">
        <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <template v-if="item.id === 'home' && desktopV4"><circle cx="12" cy="12" r="9" /><circle cx="12" cy="12" r="3" /></template>
          <template v-else-if="item.id === 'home'"><circle cx="12" cy="8" r="2.5" /><circle cx="7" cy="11" r="2" /><circle cx="17" cy="11" r="2" /><path d="M12 14c-3 0-5 2-5 4.5 0 1 1.5 1.5 5 1.5s5-.5 5-1.5c0-2.5-2-4.5-5-4.5z" /></template>
          <path v-else-if="item.id === 'chat'" d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
          <template v-else-if="item.id === 'reminders'"><rect x="3" y="4" width="18" height="18" rx="2" /><path d="M16 2v4M8 2v4M3 10h18" /></template>
          <template v-else><path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20" /><path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z" /></template>
        </svg><span>{{ item.label }}</span>
      </button>
    </div>
  </nav>
</template>
