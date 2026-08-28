<script setup lang="ts">
import PanelApp from "./apps/PanelApp.vue";
import PetWindow from "./apps/PetWindow.vue";
import QuickMenuWindow from "./apps/QuickMenuWindow.vue";
import ChatWindow from "./apps/ChatWindow.vue";
import ReminderWindow from "./apps/ReminderWindow.vue";

const params = new URLSearchParams(window.location.search);
const windowMode = params.get("window") ?? "panel";
</script>

<template>
  <PetWindow v-if="windowMode === 'pet'" />
  <QuickMenuWindow v-else-if="windowMode === 'quick-menu'" />
  <ChatWindow v-else-if="windowMode === 'chat'" />
  <ReminderWindow v-else-if="windowMode === 'reminder'" />
  <PanelApp v-else />
</template>
