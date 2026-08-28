<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Cloud, ListTodo, RefreshCw, Send, ShieldCheck } from "@lucide/vue";
import { isTauri, runtimeApi } from "../../api/runtime";
import type { ChatSnapshot } from "../../types/runtime";

withDefaults(defineProps<{ compact?: boolean }>(), { compact: false });

const snapshot = ref<ChatSnapshot | null>(null);
const text = ref("");
const loading = ref(false);
const error = ref("");
const messageList = ref<HTMLElement | null>(null);
let unlisten: UnlistenFn | null = null;

async function refresh() {
  try {
    snapshot.value = await runtimeApi.getChatSnapshot();
    await scrollToBottom();
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  }
}

async function send() {
  const content = text.value.trim();
  if (!content || loading.value) return;
  loading.value = true;
  error.value = "";
  text.value = "";
  try {
    const result = await runtimeApi.sendChatMessage(content);
    if (snapshot.value) {
      snapshot.value.messages.push(result.user_message, result.pet_message);
      if (result.reminder_created) snapshot.value.todo_count += 1;
    }
    if (result.fallback_reason) {
      error.value = `云端暂不可用，已切到本地陪伴：${result.fallback_reason}`;
    }
    await scrollToBottom();
  } catch (reason) {
    text.value = content;
    error.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    loading.value = false;
  }
}

async function scrollToBottom() {
  await nextTick();
  messageList.value?.scrollTo({ top: messageList.value.scrollHeight, behavior: "smooth" });
}

function formatTime(value: string) {
  const date = new Date(value);
  return Number.isNaN(date.getTime())
    ? value.slice(11, 16)
    : date.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" });
}

function handleComposerKey(event: KeyboardEvent) {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    void send();
  }
}

onMounted(async () => {
  await refresh();
  if (isTauri()) unlisten = await listen("chat-changed", refresh);
});

onBeforeUnmount(() => unlisten?.());
</script>

<template>
  <section class="chat-experience" :class="{ compact }">
    <header class="chat-statusbar">
      <div class="status-cluster">
        <span class="status-pill status-pill--sage">
          <ShieldCheck :size="13" />
          {{ snapshot?.role_skill ?? "温柔陪伴" }}
        </span>
        <span class="status-pill" :class="snapshot?.cloud_available ? 'status-pill--info' : 'status-pill--neutral'">
          <Cloud :size="13" />
          {{ snapshot?.cloud_available ? "云端可用" : "本地陪伴" }}
        </span>
        <span class="status-pill status-pill--neutral">
          <ListTodo :size="13" />
          {{ snapshot?.todo_count ?? 0 }} 项待办
        </span>
      </div>
      <button class="icon-button subtle" type="button" title="刷新对话" @click="refresh">
        <RefreshCw :size="16" />
      </button>
    </header>

    <div ref="messageList" class="chat-messages" aria-live="polite">
      <div v-if="!snapshot?.messages.length" class="empty-state compact-empty">
        <strong>还没有开始说话</strong>
        <span>写一句此刻想说的就好。</span>
      </div>
      <article
        v-for="message in snapshot?.messages"
        :key="message.id"
        class="chat-message"
        :class="message.role === 'owner' ? 'from-owner' : 'from-pet'"
      >
        <p>{{ message.content }}</p>
        <time>{{ formatTime(message.time) }}</time>
      </article>
      <div v-if="loading" class="typing-indicator" aria-label="桌宠正在回复">
        <i /><i /><i />
      </div>
    </div>

    <p v-if="error" class="inline-alert">{{ error }}</p>

    <form class="chat-composer" @submit.prevent="send">
      <textarea
        v-model="text"
        rows="2"
        maxlength="4000"
        :placeholder="`和${snapshot?.pet_name ?? '桌宠'}说一句...`"
        aria-label="聊天内容"
        @keydown="handleComposerKey"
      />
      <button class="button primary icon-only" type="submit" title="发送" :disabled="loading || !text.trim()">
        <Send :size="18" />
      </button>
    </form>
  </section>
</template>
