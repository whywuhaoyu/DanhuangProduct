<script setup lang="ts">
import type { PanelNavigation } from "../types/runtime";
import { BookHeart, CalendarDays, MessageCircle, PawPrint } from "@lucide/vue";
withDefaults(defineProps<{ active: string; desktopV4?: boolean; position?: PanelNavigation }>(), { desktopV4: false, position: "bottom" });
const emit = defineEmits<{ navigate: [page: string] }>();
const items = [
  { id: "home", label: "陪伴", icon: PawPrint },
  { id: "chat", label: "聊天", icon: MessageCircle },
  { id: "reminders", label: "今天", icon: CalendarDays },
  { id: "archives", label: "回忆", icon: BookHeart },
];
</script>
<template>
  <nav class="stitch-ui stitch-nav" :class="{ 'v4-nav': desktopV4 }" :data-position="position" aria-label="主要页面">
    <div class="stitch-nav-group">
      <button v-for="item in items" :key="item.id" type="button" :class="{ active: item.id === active }" :title="item.label" :aria-label="item.label" :aria-current="item.id === active ? 'page' : undefined" @click="emit('navigate', item.id)">
        <component :is="item.icon" :size="17" :stroke-width="1.8" aria-hidden="true" /><span>{{ item.label }}</span>
      </button>
    </div>
  </nav>
</template>
