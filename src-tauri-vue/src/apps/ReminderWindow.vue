<script setup lang="ts">
import { BellRing, PanelRightOpen } from "@lucide/vue";
import ReminderManager from "../features/reminders/ReminderManager.vue";
import { runtimeApi } from "../api/runtime";
</script>

<template>
  <main class="utility-window reminder-window-app">
    <header class="utility-header">
      <div><BellRing :size="20" /><strong>提醒与待办</strong></div>
      <button class="icon-button subtle" type="button" title="在控制面板打开" @click="runtimeApi.showPanelPage('reminders')">
        <PanelRightOpen :size="16" />
      </button>
    </header>
    <ReminderManager compact />
  </main>
</template>
