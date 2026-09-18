<script setup lang="ts">
import ModalDialog from "../../components/ModalDialog.vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  BookOpenCheck,
  CheckSquare,
  ChevronDown,
  Clock3,
  Cloud,
  ImageOff,
  ImagePlus,
  ListTodo,
  LoaderCircle,
  RefreshCw,
  RotateCcw,
  Send,
  ShieldCheck,
  Sparkles,
} from "@lucide/vue";
import { isTauri, runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import type { ChatAppearance, ChatRoleSkill, ChatSnapshot, ResearchSource } from "../../types/runtime";

const props = withDefaults(defineProps<{ compact?: boolean }>(), { compact: false });

const snapshot = ref<ChatSnapshot | null>(null);
const text = ref("");
const loading = ref(false);
const snapshotLoading = ref(true);
const changingRole = ref(false);
const savingAppearance = ref(false);
const changingBackground = ref(false);
const error = ref("");
const lastFailedContent = ref("");
const lastFailedRequestId = ref("");
const showRoles = ref(false);
const showAppearance = ref(false);
const roleError = ref("");
const appearanceError = ref("");
const messageList = ref<HTMLElement | null>(null);
const composer = ref<HTMLTextAreaElement | null>(null);
const backgroundDataUrl = ref("");
let unlisten: UnlistenFn | null = null;
let snapshotRequest = 0;
let backgroundRequest = 0;
let chatContextVersion = 0;

const activeRole = computed(() =>
  snapshot.value?.role_skills.find((role) => role.id === snapshot.value?.role_skill_id) ?? null,
);
const hasOnlyWelcomeMessage = computed(() => {
  const messages = snapshot.value?.messages ?? [];
  return messages.length === 1 && messages[0]?.role !== "owner";
});
const chatStyle = computed(() => {
  if (!backgroundDataUrl.value) return {};
  return {
    "--chat-background-image": `url("${backgroundDataUrl.value}")`,
    "--chat-background-opacity": String(snapshot.value?.chat_appearance.background_opacity ?? 0.26),
  };
});

async function refresh() {
  const request = ++snapshotRequest;
  snapshotLoading.value = true;
  try {
    const next = await runtimeApi.getChatSnapshot();
    if (request !== snapshotRequest) return;
    if (snapshot.value && snapshot.value.pet_id !== next.pet_id) {
      chatContextVersion += 1;
      lastFailedContent.value = "";
      lastFailedRequestId.value = "";
      error.value = "";
      showRoles.value = false;
    }
    snapshot.value = next;
    await loadBackground(next.chat_appearance);
    if (request === snapshotRequest) await scrollToBottom();
  } catch (reason) {
    if (request === snapshotRequest) {
      error.value = toUserFacingError(reason, "暂时无法读取对话内容，请重新读取。");
    }
  } finally {
    if (request === snapshotRequest) snapshotLoading.value = false;
  }
}

async function loadBackground(appearance: ChatAppearance) {
  const request = ++backgroundRequest;
  backgroundDataUrl.value = "";
  if (!appearance.background_asset) return;
  try {
    const asset = await runtimeApi.getRuntimeAsset(appearance.background_asset);
    if (request === backgroundRequest) backgroundDataUrl.value = asset.data_url;
  } catch {
    if (request === backgroundRequest) {
      if (showAppearance.value) appearanceError.value = "聊天背景暂时无法加载，请重新选择图片。";
      else error.value = "聊天背景暂时无法加载，已保留原有对话内容。";
    }
  }
}

async function send(requestId: string = crypto.randomUUID()) {
  const content = text.value.trim();
  if (!content || loading.value || snapshotLoading.value || !snapshot.value) return;
  const contextVersion = chatContextVersion;
  loading.value = true;
  error.value = "";
  text.value = "";
  try {
    const result = await runtimeApi.sendChatMessage({ text: content, client_request_id: requestId });
    await refresh();
    if (contextVersion !== chatContextVersion) return;
    if (result.fallback_reason) {
      error.value = "云端暂时不可用，已经切换为本地陪伴；本条对话仍已保存。";
    }
    lastFailedContent.value = "";
    lastFailedRequestId.value = "";
  } catch (reason) {
    if (contextVersion !== chatContextVersion) return;
    text.value = content;
    lastFailedContent.value = content;
    lastFailedRequestId.value = requestId;
    error.value = toUserFacingError(reason, "这条消息没有发出，请重试。");
  } finally {
    loading.value = false;
  }
}

function submitMessage() {
  void send();
}

async function chooseRole(role: ChatRoleSkill) {
  if (!snapshot.value || role.id === snapshot.value.role_skill_id || changingRole.value) return;
  changingRole.value = true;
  roleError.value = "";
  try {
    const selected = await runtimeApi.setChatRoleSkill(role.id);
    snapshot.value.role_skill_id = selected.id;
    snapshot.value.role_skill = selected.label;
    showRoles.value = false;
  } catch (reason) {
    roleError.value = toUserFacingError(reason, "角色没有切换成功，请重试。");
  } finally {
    changingRole.value = false;
  }
}

async function changeBackgroundOpacity(event: Event) {
  const opacity = Number((event.target as HTMLInputElement).value);
  if (!snapshot.value || savingAppearance.value || !Number.isFinite(opacity)) return;
  savingAppearance.value = true;
  appearanceError.value = "";
  try {
    snapshot.value.chat_appearance = await runtimeApi.updateChatAppearance({ background_opacity: opacity });
  } catch (reason) {
    appearanceError.value = toUserFacingError(reason, "聊天背景透明度没有保存，请重试。");
  } finally {
    savingAppearance.value = false;
  }
}

async function importBackground() {
  if (!snapshot.value || changingBackground.value) return;
  changingBackground.value = true;
  appearanceError.value = "";
  try {
    await runtimeApi.pickAndImportAssets({ pet_id: snapshot.value.pet_id, kind: "chat_background" });
    snapshot.value.chat_appearance = await runtimeApi.getChatAppearance();
    await loadBackground(snapshot.value.chat_appearance);
  } catch (reason) {
    appearanceError.value = toUserFacingError(reason, "聊天背景没有导入成功，请重试。");
  } finally {
    changingBackground.value = false;
  }
}

async function clearBackground() {
  if (!snapshot.value || savingAppearance.value) return;
  savingAppearance.value = true;
  appearanceError.value = "";
  try {
    snapshot.value.chat_appearance = await runtimeApi.updateChatAppearance({ clear_background: true });
    backgroundDataUrl.value = "";
  } catch (reason) {
    appearanceError.value = toUserFacingError(reason, "聊天背景没有恢复默认，请重试。");
  } finally {
    savingAppearance.value = false;
  }
}

function setQuickText(value: string) {
  if (loading.value) return;
  text.value = value;
  void nextTick(() => composer.value?.focus());
}

async function openSource(source: ResearchSource) {
  try {
    if (isTauri()) {
      await openUrl(source.url);
    } else {
      window.open(source.url, "_blank", "noopener,noreferrer");
    }
  } catch {
    error.value = "资料链接暂时无法打开，请稍后重试。";
  }
}

async function retryLastMessage() {
  if (!lastFailedContent.value || loading.value) return;
  text.value = lastFailedContent.value;
  await send(lastFailedRequestId.value || crypto.randomUUID());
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

function sourceLabel(source: string) {
  if (source.startsWith("research-ai:")) return "资料整理";
  if (source.startsWith("ai:")) return "云端回复";
  if (source === "local-research") return "公开资料";
  if (source === "local-reminder") return "已记入提醒";
  if (source === "local-todo") return "本地待办";
  if (source === "local-time") return "本地时间";
  return "本地陪伴";
}

function handleComposerKey(event: KeyboardEvent) {
  if (event.isComposing) return;
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    void send();
  }
}

onMounted(async () => {
  if (isTauri()) unlisten = await listen("chat-changed", refresh);
  await refresh();
});

onBeforeUnmount(() => unlisten?.());
</script>

<template>
  <section class="chat-experience" :class="{ compact: props.compact }" :style="chatStyle">
    <header class="chat-statusbar">
      <div class="status-cluster">
        <button
          class="status-pill status-pill--sage role-trigger"
          type="button"
          :aria-expanded="showRoles"
          title="切换陪伴角色"
          :disabled="snapshotLoading || !snapshot"
          @click="roleError = ''; showRoles = !showRoles"
        >
          <ShieldCheck :size="13" />
          {{ snapshot?.role_skill ?? "温柔陪伴" }}
          <ChevronDown :size="13" />
        </button>
        <span class="status-pill" :class="snapshot?.cloud_available ? 'status-pill--info' : 'status-pill--neutral'">
          <Cloud :size="13" />
          {{ snapshot?.cloud_available ? "云端可用" : "本地陪伴" }}
        </span>
        <span class="status-pill status-pill--neutral">
          <ListTodo :size="13" />
          {{ snapshot?.todo_count ?? 0 }} 项待办
        </span>
      </div>
      <div class="chat-status-tools">
        <button v-if="!props.compact" class="icon-button subtle" type="button" title="对话外观" @click="appearanceError = ''; showAppearance = true"><ImagePlus :size="16" /></button>
        <button class="icon-button subtle" type="button" title="刷新对话" :disabled="loading || snapshotLoading" @click="refresh">
          <LoaderCircle v-if="snapshotLoading" class="spinning" :size="16" />
          <RefreshCw v-else :size="16" />
        </button>
      </div>
    </header>

    <ModalDialog v-if="showRoles" title="选择陪伴角色" :busy="changingRole" @close="showRoles = false"><p v-if="roleError" class="inline-alert" role="alert">{{ roleError }}</p><section class="chat-role-picker" aria-label="选择陪伴角色">
      <button
        v-for="role in snapshot?.role_skills"
        :key="role.id"
        type="button"
        class="chat-role-option"
        :class="{ active: role.id === snapshot?.role_skill_id }"
        :disabled="changingRole"
        @click="chooseRole(role)"
      >
        <strong>{{ role.label }}</strong>
        <span>{{ role.short }}</span>
      </button>
      <p v-if="activeRole" class="chat-role-boundary">{{ activeRole.best_for }}。{{ activeRole.boundary }}</p>
    </section></ModalDialog>
    <ModalDialog v-if="showAppearance" title="对话外观" description="调整聊天背景，不影响桌宠形象。" :busy="savingAppearance || changingBackground" @close="showAppearance = false"><div class="chat-appearance-options"><p v-if="appearanceError" class="inline-alert" role="alert">{{ appearanceError }}</p>
        <label class="chat-opacity" title="聊天背景透明度">
          <span>背景透明度</span>
          <input
            :value="snapshot?.chat_appearance.background_opacity ?? 0.26"
            type="range"
            min="0.08"
            max="0.9"
            step="0.02"
            :disabled="savingAppearance || changingBackground"
            @change="changeBackgroundOpacity"
          />
        </label>
        <button class="button ghost" type="button" title="选择聊天背景" :disabled="savingAppearance || changingBackground" @click="importBackground">
          <LoaderCircle v-if="changingBackground" class="spinning" :size="16" />
          <ImagePlus v-else :size="16" />选择聊天背景
        </button>
        <button v-if="snapshot?.chat_appearance.background_asset" class="button ghost" type="button" title="恢复默认聊天背景" :disabled="savingAppearance || changingBackground" @click="clearBackground"><ImageOff :size="16" />恢复默认背景</button>
<p>可选择背景图片、调整透明度，或恢复默认背景。</p></div></ModalDialog>

    <div ref="messageList" class="chat-messages" :class="{ 'chat-messages--welcome': hasOnlyWelcomeMessage }" aria-live="polite">
      <div v-if="snapshotLoading" class="loading-state">正在读取对话...</div>
      <div v-else-if="!snapshot?.messages.length" class="empty-state compact-empty">
        <Sparkles :size="22" />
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
        <footer class="chat-message-meta">
          <time><Clock3 :size="12" />{{ formatTime(message.time) }}</time>
          <span v-if="message.role !== 'owner'">{{ sourceLabel(message.source) }}</span>
        </footer>
        <div v-if="message.role !== 'owner' && message.sources.length" class="chat-source-list">
          <button v-for="source in message.sources" :key="source.url" type="button" :title="source.url" @click="openSource(source)">
            <BookOpenCheck :size="13" />{{ source.label }}：{{ source.snippet }}
          </button>
        </div>
      </article>
      <div v-if="loading" class="typing-indicator" aria-label="桌宠正在回复">
        <i /><i /><i />
      </div>
    </div>

    <div v-if="error" class="chat-feedback" role="status">
      <span>{{ error }}</span>
      <button v-if="lastFailedContent" type="button" @click="retryLastMessage"><RotateCcw :size="14" />重试</button>
    </div>

    <div class="chat-quick-actions" aria-label="对话快捷工具">
      <button type="button" title="填入查资料请求，发送后才会联网" :disabled="loading || snapshotLoading || !snapshot" @click="setQuickText('查一下 ')">
        <BookOpenCheck :size="15" /><span>查资料</span>
      </button>
      <button type="button" title="查看本地待办" :disabled="loading || snapshotLoading || !snapshot" @click="setQuickText('看看待办')">
        <CheckSquare :size="15" /><span>看看待办</span>
      </button>
      <button type="button" title="询问当前时间" :disabled="loading || snapshotLoading || !snapshot" @click="setQuickText('现在几点')">
        <Clock3 :size="15" /><span>现在几点</span>
      </button>
      <button type="button" title="填入提醒内容" :disabled="loading || snapshotLoading || !snapshot" @click="setQuickText('提醒我 ')">
        <ListTodo :size="15" /><span>记个提醒</span>
      </button>
    </div>

    <form class="chat-composer" @submit.prevent="submitMessage">
      <textarea
        ref="composer"
        v-model="text"
        rows="2"
        maxlength="4000"
        :placeholder="`和${snapshot?.pet_name ?? '桌宠'}说一句...`"
        aria-label="聊天内容"
        :disabled="loading || snapshotLoading || !snapshot"
        @keydown="handleComposerKey"
      />
      <button class="button primary icon-only" type="submit" title="发送" :disabled="loading || snapshotLoading || !snapshot || !text.trim()">
        <Send :size="18" />
      </button>
    </form>
  </section>
</template>
