<script setup lang="ts">
import { MessageCircle, PanelRightOpen } from "@lucide/vue";
import ChatExperience from "../features/chat/ChatExperience.vue";
import { runtimeApi } from "../api/runtime";
</script>

<template>
  <main class="utility-window chat-window-app">
    <header class="utility-header">
      <div><MessageCircle :size="20" /><strong>说说话</strong></div>
      <button class="button ghost" type="button" @click="runtimeApi.showPanelPage('chat')">
        <PanelRightOpen :size="16" />控制面板
      </button>
    </header>
    <ChatExperience compact />
  </main>
</template>
