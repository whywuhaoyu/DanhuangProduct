<script setup lang="ts">
import PanelApp from "./apps/PanelApp.vue";
import SpeechWindow from "./apps/SpeechWindow.vue";
import PetWindow from "./apps/PetWindow.vue";
import QuickMenuWindow from "./apps/QuickMenuWindow.vue";
import ChatWindow from "./apps/ChatWindow.vue";
import ReminderWindow from "./apps/ReminderWindow.vue";
import ButterflyWindow from "./apps/ButterflyWindow.vue";
import FeedbackHost from "./components/FeedbackHost.vue";

const params = new URLSearchParams(window.location.search);
const windowMode = params.get("window") ?? "panel";

document.documentElement.dataset.window = windowMode;
document.body.dataset.window = windowMode;
</script>

<template>
  <PetWindow v-if="windowMode === 'pet'" />
  <SpeechWindow v-else-if="windowMode === 'speech'" />
  <QuickMenuWindow v-else-if="windowMode === 'quick-menu'" />
  <ChatWindow v-else-if="windowMode === 'chat'" />
  <ReminderWindow v-else-if="windowMode === 'reminder'" />
  <ButterflyWindow v-else-if="windowMode === 'butterfly'" />
  <PanelApp v-else />
  <FeedbackHost v-if="!['pet', 'quick-menu', 'butterfly', 'speech'].includes(windowMode)" />
</template>
