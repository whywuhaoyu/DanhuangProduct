<script setup lang="ts">
import { defineAsyncComponent } from "vue";
import { useSafeExit } from "./composables/safeExit";

const PanelApp = defineAsyncComponent(() => import("./apps/PanelApp.vue"));
const SpeechWindow = defineAsyncComponent(() => import("./apps/SpeechWindow.vue"));
const PetWindow = defineAsyncComponent(() => import("./apps/PetWindow.vue"));
const QuickMenuWindow = defineAsyncComponent(() => import("./apps/QuickMenuWindow.vue"));
const ChatWindow = defineAsyncComponent(() => import("./apps/ChatWindow.vue"));
const ReminderWindow = defineAsyncComponent(() => import("./apps/ReminderWindow.vue"));
const ButterflyWindow = defineAsyncComponent(() => import("./apps/ButterflyWindow.vue"));
const FeedbackHost = defineAsyncComponent(() => import("./components/FeedbackHost.vue"));

const params = new URLSearchParams(window.location.search);
const windowMode = params.get("window") ?? "panel";

document.documentElement.dataset.window = windowMode;
document.body.dataset.window = windowMode;
// 气泡与蝴蝶窗口没有用户草稿；仍需冻结并应答退出握手。
if (windowMode === "speech" || windowMode === "butterfly") useSafeExit(() => true, () => {});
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
