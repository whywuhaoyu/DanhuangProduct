<script setup lang="ts">
import ModalDialog from "../../components/ModalDialog.vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { AlarmClock, ArrowLeft, BookOpenCheck, CheckCircle2, Clock3, ExternalLink, ImageOff, ImagePlus, LoaderCircle, MessageCircle, RefreshCw, RotateCcw, Send } from "@lucide/vue";
import { isTauri, runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import { getChatDraft } from "./chatDrafts";
import type { ChatAppearance, ChatRoleSkill, ChatSnapshot, ResearchSource } from "../../types/runtime";
import "./chat-dialogs.css";

const props = withDefaults(defineProps<{ compact?: boolean; desktopV4?: boolean }>(), { compact: false, desktopV4: false });
const emit = defineEmits<{ navigate: [page: string] }>();
const snapshot = ref<ChatSnapshot | null>(null);
const snapshotLoading = ref(true);
const snapshotError = ref("");
const error = ref("");
const changingRole = ref(false);
const savingAppearance = ref(false);
const changingBackground = ref(false);
const showRoles = ref(false);
const showAppearance = ref(false);
const roleError = ref("");
const appearanceError = ref("");
const messageList = ref<HTMLElement | null>(null);
const composer = ref<HTMLTextAreaElement | null>(null);
const backgroundDataUrl = ref("");
const portrait = ref("");
const draft = computed(() => snapshot.value ? getChatDraft(snapshot.value.pet_id) : null);
const text = computed({ get: () => draft.value?.text ?? "", set: (value: string) => { if (draft.value) draft.value.text = value; } });
const loading = computed(() => draft.value?.sending ?? false);
const composerDisabled = computed(() => loading.value || snapshotLoading.value || !!snapshotError.value || !snapshot.value);
const activeRole = computed(() => snapshot.value?.role_skills.find((role) => role.id === snapshot.value?.role_skill_id) ?? null);
const chatStyle = computed(() => backgroundDataUrl.value ? {
  "--chat-background-image": `url("${backgroundDataUrl.value}")`,
  "--chat-background-opacity": String(snapshot.value?.chat_appearance.background_opacity ?? 0.26),
} : {});
let listeners: UnlistenFn[] = [];
let snapshotRequest = 0;
let backgroundRequest = 0;
let disposed = false;
let portraitPetId = "";

async function refresh() {
  const request = ++snapshotRequest;
  snapshotLoading.value = true;
  snapshotError.value = "";
  try {
    const next = await runtimeApi.getChatSnapshot();
    if (disposed || request !== snapshotRequest) return;
    if (snapshot.value?.pet_id !== next.pet_id) {
      error.value = "";
      showRoles.value = false;
      showAppearance.value = false;
      roleError.value = "";
      appearanceError.value = "";
    }
    snapshot.value = next;
    void loadPortrait(next.pet_id);
    await loadBackground(next.chat_appearance);
    if (request === snapshotRequest && !disposed) await scrollToBottom();
  } catch (reason) {
    if (!disposed && request === snapshotRequest) snapshotError.value = toUserFacingError(reason, "暂时无法读取对话内容，请重新读取。");
  } finally {
    if (!disposed && request === snapshotRequest) snapshotLoading.value = false;
  }
}

async function loadPortrait(petId: string) {
  if (portraitPetId === petId) return;
  portraitPetId = petId;
  portrait.value = "";
  try {
    const summary = await runtimeApi.getRuntimeSummary();
    const asset = summary.pets.find((pet) => pet.id === petId)?.identity_asset;
    if (!asset) return;
    const result = await runtimeApi.getRuntimeAsset(asset);
    if (!disposed && portraitPetId === petId) portrait.value = result.data_url;
  } catch {
    // 头像加载失败只显示中性对话图标，不用另一只宠物代替。
    if (portraitPetId === petId) portraitPetId = "";
  }
}

async function loadBackground(appearance: ChatAppearance) {
  const request = ++backgroundRequest;
  backgroundDataUrl.value = "";
  if (!appearance.background_asset) return;
  try {
    const asset = await runtimeApi.getRuntimeAsset(appearance.background_asset);
    if (!disposed && request === backgroundRequest) backgroundDataUrl.value = asset.data_url;
  } catch {
    if (!disposed && request === backgroundRequest) {
      if (showAppearance.value) appearanceError.value = "聊天背景暂时无法加载，请重新选择图片。";
      else error.value = "聊天背景暂时无法加载，已保留原有对话内容。";
    }
  }
}

async function send(retry = false) {
  const current = draft.value;
  const petId = snapshot.value?.pet_id;
  if (!current || !petId || composerDisabled.value) return;
  const content = (retry ? current.failedContent : current.text).trim();
  if (!content) return;
  // 同一内容的失败重试沿用请求标识；修改后的内容属于新消息。
  const requestId = current.failedRequestId && content === current.failedContent
    ? current.failedRequestId : crypto.randomUUID();
  current.sending = true;
  current.feedback = "";
  current.fallback = false;
  error.value = "";
  try {
    const result = await runtimeApi.sendChatMessage({ text: content, client_request_id: requestId });
    if (current.text.trim() === content) current.text = "";
    current.failedContent = "";
    current.failedRequestId = "";
    if (result.reminder_created) current.receipts[result.pet_message.id] = result.reminder_created;
    if (result.fallback_reason) {
      current.fallback = true;
      current.feedback = "云端暂时不可用，已获得本地回复；本条对话已保存。";
    }
    if (!disposed) await refresh();
  } catch (reason) {
    current.failedContent = content;
    current.failedRequestId = requestId;
    current.feedback = `${toUserFacingError(reason, "暂时没有取得发送结果。")} 内容已保留，可重新读取结果，或重试本条。`;
    if (!disposed && snapshot.value?.pet_id === petId) await refresh();
  } finally {
    current.sending = false;
    if (!disposed && snapshot.value?.pet_id === petId) void nextTick(() => composer.value?.focus());
  }
}

function openRoles() {
  if (composerDisabled.value || changingRole.value) return;
  roleError.value = "";
  showAppearance.value = false;
  showRoles.value = true;
}
function openAppearance() {
  if (composerDisabled.value || savingAppearance.value || changingBackground.value) return;
  appearanceError.value = "";
  showRoles.value = false;
  showAppearance.value = true;
}
defineExpose({ openRoles, openAppearance, refresh });

async function chooseRole(role: ChatRoleSkill) {
  const context = snapshot.value;
  if (!context || role.id === context.role_skill_id || changingRole.value) return;
  changingRole.value = true;
  roleError.value = "";
  try {
    const selected = await runtimeApi.setChatRoleSkill(role.id);
    if (snapshot.value?.pet_id !== context.pet_id || disposed) return;
    snapshot.value.role_skill_id = selected.id;
    snapshot.value.role_skill = selected.label;
    showRoles.value = false;
  } catch (reason) {
    if (snapshot.value?.pet_id === context.pet_id) roleError.value = toUserFacingError(reason, "角色没有切换成功，请重试。");
  } finally { changingRole.value = false; }
}

async function changeBackgroundOpacity(event: Event) {
  const input = event.target as HTMLInputElement;
  const opacity = Number(input.value);
  const petId = snapshot.value?.pet_id;
  if (!petId || savingAppearance.value || changingBackground.value || !Number.isFinite(opacity)) return;
  const dialog = props.desktopV4 ? input.closest<HTMLElement>("[role='dialog']") : null;
  // 禁用当前滑块前先承接焦点，避免保存期间 Tab 从 body 进入底下的页面。
  if (document.activeElement === input) dialog?.focus();
  savingAppearance.value = true;
  appearanceError.value = "";
  try {
    const appearance = await runtimeApi.updateChatAppearance({ background_opacity: opacity });
    if (snapshot.value?.pet_id === petId) snapshot.value.chat_appearance = appearance;
  } catch (reason) {
    if (snapshot.value?.pet_id === petId) appearanceError.value = toUserFacingError(reason, "聊天背景透明度没有保存，请重试。");
  } finally {
    savingAppearance.value = false;
    await nextTick();
    if (!disposed && showAppearance.value && snapshot.value?.pet_id === petId && input.isConnected && document.activeElement === dialog) input.focus();
  }
}

async function importBackground() {
  const petId = snapshot.value?.pet_id;
  if (!petId || changingBackground.value || savingAppearance.value) return;
  changingBackground.value = true;
  appearanceError.value = "";
  try {
    await runtimeApi.pickAndImportAssets({ pet_id: petId, kind: "chat_background" });
    if (snapshot.value?.pet_id !== petId || disposed) return;
    await refresh();
  } catch (reason) {
    if (snapshot.value?.pet_id === petId) appearanceError.value = toUserFacingError(reason, "聊天背景没有导入成功，请重试。");
  } finally { changingBackground.value = false; }
}

async function clearBackground() {
  const petId = snapshot.value?.pet_id;
  if (!petId || savingAppearance.value || changingBackground.value) return;
  savingAppearance.value = true;
  appearanceError.value = "";
  try {
    const appearance = await runtimeApi.updateChatAppearance({ clear_background: true });
    if (snapshot.value?.pet_id === petId) {
      snapshot.value.chat_appearance = appearance;
      backgroundRequest += 1;
      backgroundDataUrl.value = "";
    }
  } catch (reason) {
    if (snapshot.value?.pet_id === petId) appearanceError.value = toUserFacingError(reason, "聊天背景没有恢复默认，请重试。");
  } finally { savingAppearance.value = false; }
}

async function navigate(page: string) {
  try {
    if (props.compact && isTauri()) await runtimeApi.showPanelPage(page);
    else emit("navigate", page);
  } catch (reason) { error.value = toUserFacingError(reason, "暂时无法打开页面，请重试。"); }
}
async function openIndependentWindow() {
  try {
    if (isTauri()) await runtimeApi.showWindow("chat");
    else error.value = "独立窗口在桌面程序中打开；当前为浏览器预览。";
  }
  catch (reason) { error.value = toUserFacingError(reason, "独立聊天窗口没有打开，请重试。"); }
}
function insertReminder() {
  if (composerDisabled.value) return;
  if (!text.value.trim()) text.value = "提醒我 ";
  void nextTick(() => composer.value?.focus());
}
async function openSource(source: ResearchSource) {
  try {
    if (isTauri()) await openUrl(source.url);
    else window.open(source.url, "_blank", "noopener,noreferrer");
  } catch { error.value = "资料链接暂时无法打开，请稍后重试。"; }
}
async function scrollToBottom() {
  await nextTick();
  messageList.value?.scrollTo({ top: messageList.value.scrollHeight, behavior: "auto" });
}
function resizeComposer() {
  if (!props.desktopV4 || !composer.value) return;
  composer.value.style.height = "44px";
  composer.value.style.height = `${Math.min(composer.value.scrollHeight, 100)}px`;
}
function formatDate(value: string) {
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString("zh-CN", {
    year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit",
  });
}
function dayOf(value: string) { return value.slice(0, 10); }
function formatDateStamp(value: string) {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  if (date.toDateString() === new Date().toDateString()) {
    return `今天 ${date.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" })}`;
  }
  return formatDate(value);
}
function handleComposerKey(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) return;
  if (event.key === "Enter" && !event.shiftKey) { event.preventDefault(); void send(); }
}
watch(text, () => void nextTick(resizeComposer));

onMounted(async () => {
  if (isTauri()) {
    try {
      const stop = await listen("chat-changed", refresh);
      if (disposed) { stop(); return; }
      listeners = [stop];
    } catch {
      if (!disposed) error.value = "对话自动更新暂时不可用，请从更多菜单重新读取。";
    }
  }
  if (!disposed) await refresh();
});
onBeforeUnmount(() => {
  disposed = true;
  snapshotRequest += 1;
  backgroundRequest += 1;
  listeners.forEach((stop) => stop());
});
</script>

<template>
  <section class="stitch-chat" :class="{ compact: props.compact, 'is-desktop-v4': props.desktopV4 }" :style="chatStyle">
    <div class="sc-workspace">
    <header class="sc-toolbar">
      <div class="sc-toolbar-left">
        <template v-if="!props.desktopV4"><button type="button" class="sc-back" @click="navigate('home')"><ArrowLeft :size="14" /><span>陪伴</span></button><span class="sc-divider" aria-hidden="true" /></template>
        <strong :title="`和${snapshot?.pet_name ?? '桌宠'}${props.desktopV4 ? '说说话' : '聊天'}`">和{{ snapshot?.pet_name ?? '桌宠' }}{{ props.desktopV4 ? '说说话' : '聊天' }}</strong>
      </div>
      <div class="sc-toolbar-right">
        <button type="button" title="历史记录" aria-label="查看聊天历史" @click="navigate('archives')"><Clock3 :size="16" /><span class="sc-tool-label">历史记录</span></button>
        <button v-if="!props.compact" type="button" title="独立窗口" aria-label="打开独立聊天窗口" @click="openIndependentWindow"><ExternalLink :size="16" /><span class="sc-tool-label">独立窗口</span></button>
      </div>
    </header>

    <ModalDialog v-if="showRoles" class="sc-settings-dialog sc-role-dialog" :class="{ 'is-desktop-v4': props.desktopV4 }" title="选择陪伴角色" description="选择适合此刻的聊天方式。" :busy="changingRole" @close="showRoles = false">
      <div class="sc-settings-content">
        <p v-if="roleError" class="sc-alert" role="alert">{{ roleError }}</p>
        <div class="sc-role-options" aria-label="陪伴角色">
          <button v-for="role in snapshot?.role_skills" :key="role.id" type="button" :class="{ selected: role.id === snapshot?.role_skill_id }" :aria-pressed="role.id === snapshot?.role_skill_id" :disabled="changingRole" @click="chooseRole(role)"><span><strong>{{ role.label }}</strong><small>{{ role.short }}</small></span><CheckCircle2 v-if="role.id === snapshot?.role_skill_id" :size="16" aria-hidden="true" /></button>
        </div>
        <p v-if="activeRole" class="sc-role-boundary">{{ activeRole.best_for }}。{{ activeRole.boundary }}</p>
      </div>
      <template #footer><span class="sc-settings-note">{{ changingRole ? "正在切换角色…" : "选择后立即生效" }}</span><button class="button ghost" type="button" :disabled="changingRole" @click="showRoles = false">关闭</button></template>
    </ModalDialog>
    <ModalDialog v-if="showAppearance" class="sc-settings-dialog sc-appearance-dialog" :class="{ 'is-desktop-v4': props.desktopV4 }" title="对话外观" description="只调整聊天背景。" :busy="savingAppearance || changingBackground" @close="showAppearance = false">
      <div class="sc-settings-content">
        <div class="sc-appearance-preview" aria-label="聊天背景效果预览">
          <div v-if="backgroundDataUrl" class="sc-appearance-image" :style="{ backgroundImage: `url(${backgroundDataUrl})`, opacity: snapshot?.chat_appearance.background_opacity ?? 0.26 }" aria-hidden="true" />
          <span class="sc-preview-caption">效果预览</span>
          <span class="sc-preview-message">今天想聊些什么？</span><span class="sc-preview-message owner">和你待一会儿</span>
        </div>
        <label class="sc-background-opacity"><span>背景透明度<output>{{ Math.round((snapshot?.chat_appearance.background_opacity ?? 0.26) * 100) }}%</output></span><input :value="snapshot?.chat_appearance.background_opacity ?? 0.26" aria-label="背景透明度" type="range" min="0.08" max="0.9" step="0.02" :disabled="savingAppearance || changingBackground" @change="changeBackgroundOpacity" /></label>
        <div class="sc-background-actions">
          <button class="button ghost" type="button" :disabled="savingAppearance || changingBackground" @click="importBackground"><LoaderCircle v-if="changingBackground" :size="16" /><ImagePlus v-else :size="16" />选择聊天背景</button>
          <button class="button ghost" type="button" :disabled="savingAppearance || changingBackground || !snapshot?.chat_appearance.background_asset" @click="clearBackground"><ImageOff :size="16" />恢复默认背景</button>
        </div>
        <p v-if="appearanceError" class="sc-alert" role="alert">{{ appearanceError }}</p>
      </div>
      <template #footer><span class="sc-settings-note">{{ changingBackground || savingAppearance ? "正在保存…" : "调整后立即保存" }}</span><button class="button primary" type="button" :disabled="savingAppearance || changingBackground" @click="showAppearance = false">完成</button></template>
    </ModalDialog>

    <div class="sc-conversation">
      <div v-if="backgroundDataUrl" class="sc-background" aria-hidden="true" />
      <div ref="messageList" class="sc-messages" role="log" aria-label="对话消息" :aria-busy="snapshotLoading">
        <div v-if="props.desktopV4 && snapshotLoading && !snapshot" class="sc-state" role="status"><LoaderCircle :size="32" /><strong>正在读取对话…</strong><p>正在读取历史记录与最新对话</p></div>
        <div v-else-if="props.desktopV4 && !snapshot && snapshotError" class="sc-state" role="status"><MessageCircle :size="32" /><strong>对话暂未读取</strong><p>{{ snapshotError }}</p><button type="button" class="sc-state-action" :disabled="snapshotLoading" @click="refresh">重新读取</button></div>
        <div v-else-if="props.desktopV4 && !snapshotLoading && !snapshotError && !snapshot?.messages.length" class="sc-state"><MessageCircle :size="32" /><strong>想说什么都可以。</strong><p>和{{ snapshot?.pet_name ?? '桌宠' }}聊聊天、记一个提醒，或者安静待一会儿。</p></div>
        <p v-else-if="snapshotLoading && !snapshot" class="sc-empty" role="status">正在读取对话…</p>
        <p v-else-if="!snapshotLoading && !snapshotError && !snapshot?.messages.length" class="sc-empty">还没有开始说话，写一句此刻想说的就好。</p>
        <template v-for="(message, index) in snapshot?.messages" :key="message.id">
          <time v-if="index === 0 || dayOf(message.time) !== dayOf(snapshot?.messages[index - 1]?.time ?? '')" class="sc-date" :datetime="message.time">{{ formatDateStamp(message.time) }}</time>
          <article class="sc-message" :class="message.role === 'owner' ? 'sc-owner' : 'sc-pet'" :title="formatDate(message.time)">
            <div v-if="message.role !== 'owner'" class="sc-avatar" :title="snapshot?.pet_name"><img v-if="portrait" :src="portrait" :alt="snapshot?.pet_name" @error="portrait = ''" /><MessageCircle v-else :size="16" aria-hidden="true" /></div>
            <div v-else-if="props.desktopV4" class="sc-avatar sc-owner-avatar" aria-label="我">我</div>
            <div class="sc-message-content">
              <p class="sc-bubble">{{ message.content }}</p>
              <div v-if="draft?.receipts[message.id]" class="sc-receipt">
                <div><span class="sc-receipt-title"><CheckCircle2 :size="14" />{{ props.desktopV4 ? '提醒已保存' : '已添加提醒' }}</span><span class="sc-muted sc-receipt-meta">{{ formatDate(draft.receipts[message.id]!.due_at) }} · {{ draft.receipts[message.id]!.title }}</span></div>
                <button type="button" aria-label="前往提醒管理" title="前往提醒管理" @click="navigate('reminders')">查看</button>
              </div>
              <div v-if="message.role !== 'owner' && message.sources.length" class="sc-sources">
                <button v-for="source in message.sources" :key="source.url" type="button" :title="source.url" @click="openSource(source)"><BookOpenCheck :size="13" /><span>{{ source.label }}：{{ source.snippet }}</span></button>
              </div>
            </div>
          </article>
        </template>
        <div v-if="loading && props.desktopV4" class="sc-pending" role="status"><div class="sc-avatar"><img v-if="portrait" :src="portrait" :alt="snapshot?.pet_name" @error="portrait = ''" /><MessageCircle v-else :size="16" aria-hidden="true" /></div><span>{{ snapshot?.pet_name ?? '桌宠' }}正在回复，内容已保留…</span></div>
        <p v-else-if="loading" class="sc-pending" role="status"><LoaderCircle :size="15" />正在回复，内容已保留…</p>
        <div v-if="props.desktopV4 && (error || draft?.feedback || (snapshotError && snapshot))" class="sc-feedback" :class="{ 'sc-feedback-local': draft?.fallback }" role="status">
          <span>{{ snapshotError || error || draft?.feedback }}</span>
          <div class="sc-feedback-actions"><button v-if="snapshotError || draft?.failedRequestId" type="button" :disabled="snapshotLoading || loading" @click="refresh"><RefreshCw :size="14" />重新读取</button><button v-if="draft?.failedRequestId" type="button" :disabled="composerDisabled" @click="send(true)"><RotateCcw :size="14" />重试本条</button><button v-if="draft?.fallback" type="button" @click="navigate('ai')">智能对话设置</button></div>
        </div>
      </div>
    </div>

    <div v-if="!props.desktopV4 && (snapshotError || error || draft?.feedback)" class="sc-feedback" role="status">
      <span>{{ snapshotError || error || draft?.feedback }}</span>
      <button v-if="snapshotError || draft?.failedRequestId" type="button" :disabled="snapshotLoading || loading" @click="refresh"><RefreshCw :size="14" />重新读取</button>
      <button v-if="draft?.failedRequestId" type="button" :disabled="composerDisabled" @click="send(true)"><RotateCcw :size="14" />重试本条</button>
      <button v-if="draft?.fallback" type="button" @click="navigate('ai')">智能对话</button>
    </div>
    <form class="sc-composer-section" @submit.prevent="send()">
      <div class="sc-composer-card">
        <div class="sc-input-row"><textarea ref="composer" v-model="text" rows="2" maxlength="4000" :placeholder="props.desktopV4 ? '说点什么…' : `和${snapshot?.pet_name ?? '桌宠'}说一句…`" aria-label="聊天内容" :disabled="composerDisabled" @input="resizeComposer" @keydown="handleComposerKey" /></div>
        <div class="sc-composer-footer">
          <div class="sc-composer-tools"><button class="sc-reminder-tool" type="button" title="填写提醒内容" aria-label="填写提醒内容" :disabled="composerDisabled" @click="insertReminder"><Clock3 v-if="props.desktopV4" :size="16" /><AlarmClock v-else :size="18" /></button><span class="sc-shortcut">{{ props.desktopV4 ? '按回车发送 · 换行请按上档键 + 回车' : '回车发送 · Shift + Enter换行' }}</span></div>
          <button class="sc-send" type="submit" :disabled="composerDisabled || !text.trim()"><span>{{ loading ? '回复中' : '发送' }}</span><Send :size="14" /></button>
        </div>
      </div>
    </form>
    </div>
  </section>
</template>

<style scoped>
.stitch-chat { container-type: inline-size; display: flex; flex: 1; flex-direction: column; width: 100%; height: 100%; min-width: 0; min-height: 0; overflow: hidden; background: var(--s-surface, #fff); color: var(--s-text, #202126); font-size: 14px; line-height: 1.5; }
.sc-workspace { display: contents; }
.stitch-chat *, .stitch-chat *::before, .stitch-chat *::after { box-sizing: border-box; }
.stitch-chat button, .stitch-chat textarea, .stitch-chat input { font-family: inherit; font-size: 14px; line-height: 1.5; }
.stitch-chat button:not(:where(.sc-settings-dialog *)) { display: inline-flex; align-items: center; justify-content: center; gap: 5px; width: auto; min-width: 0; min-height: 0; margin: 0; padding: 4px 6px; border: 0; border-radius: 4px; box-shadow: none; color: var(--s-muted, #60646c); background: transparent; font-weight: 400; cursor: pointer; transition: background-color 100ms, color 100ms; }
.stitch-chat button:not(:where(.sc-settings-dialog *)):hover:not(:disabled) { color: var(--s-text, #202126); background: var(--s-owner-bubble, #f1f3f5); }
.stitch-chat button:disabled { opacity: .5; cursor: not-allowed; }
.stitch-chat button:focus-visible, .stitch-chat input:focus-visible { outline: 2px solid var(--s-accent, #3565d8); outline-offset: 2px; }
.stitch-chat p { margin: 0; }
.stitch-chat svg { flex-shrink: 0; }
.sc-toolbar { height: 40px; min-height: 40px; flex-shrink: 0; display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 0 14px; border-bottom: 1px solid var(--s-hairline, #f0f2f5); }
.sc-toolbar-left, .sc-toolbar-right { display: flex; align-items: center; min-width: 0; gap: 8px; }
.sc-toolbar-left strong { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 14px; font-weight: 600; }
.sc-toolbar-right { flex-shrink: 0; gap: 4px; }
.stitch-chat .sc-back { font-size: 13px; gap: 4px; }
.sc-toolbar button { height: 36px; flex-shrink: 0; }
.sc-toolbar-right button { min-width: 36px; }
.sc-divider { height: 12px; width: 1px; background: var(--s-line, #e5e7eb); flex-shrink: 0; }
.sc-tool-label { display: none; }
.sc-conversation { flex: 1; min-height: 0; position: relative; display: flex; overflow: hidden; }
.sc-background { position: absolute; inset: 0; background: var(--chat-background-image) center / cover; opacity: var(--chat-background-opacity, .26); pointer-events: none; }
.sc-messages { position: relative; flex: 1; min-width: 0; min-height: 0; overflow-y: auto; overscroll-behavior: contain; display: flex; flex-direction: column; gap: 12px; padding: 14px 20px 10px; }
.sc-date { align-self: center; color: var(--s-muted, #60646c); font-size: 12px; margin-bottom: 2px; }
.sc-message { display: flex; align-items: flex-start; gap: 8px; flex-shrink: 0; width: 100%; }
.sc-message-content { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; min-width: 0; max-width: calc(82% - 34px); }
.sc-owner { justify-content: flex-end; }
.sc-owner .sc-message-content { max-width: 80%; align-items: flex-end; }
.sc-avatar { display: flex; align-items: center; justify-content: center; width: 26px; height: 26px; margin-top: 2px; border: 1px solid var(--s-line, #e5e7eb); border-radius: 50%; background: var(--s-surface, #fff); color: var(--s-muted, #60646c); overflow: hidden; flex-shrink: 0; }
.sc-avatar img { width: 18px; height: 18px; object-fit: contain; }
.sc-bubble { white-space: pre-wrap; overflow-wrap: anywhere; border: 1px solid var(--s-line, #e5e7eb); border-radius: 8px; padding: 8px 12px; background: var(--s-pet-bubble, #fafafb); color: var(--s-text, #202126); font-size: 14px; line-height: 1.5; }
.sc-owner .sc-bubble { background: var(--s-owner-bubble, #f1f3f5); }
.sc-receipt { display: flex; align-items: center; gap: 8px; max-width: 100%; padding: 6px 10px; border: 1px solid var(--s-line, #e5e7eb); border-radius: 6px; background: var(--s-surface, #fff); font-size: 13px; }
.sc-receipt > div { display: flex; flex-direction: column; min-width: 0; overflow-wrap: anywhere; }
.sc-receipt-title { display: flex; gap: 6px; align-items: center; font-weight: 500; }
.sc-receipt-meta { font-size: 12px; margin-left: 20px; }
.sc-receipt button { align-self: stretch; min-width: 36px; min-height: 36px; border-left: 1px solid var(--s-line, #e5e7eb); border-radius: 0; padding: 0 8px; font-size: 12px; flex-shrink: 0; }
.sc-muted, .sc-empty, .sc-pending { color: var(--s-muted, #60646c); }
.sc-empty { padding: 12px 0; text-align: center; }
.sc-pending { display: flex; align-items: center; gap: 8px; font-size: 13px; }
.sc-sources { display: flex; flex-direction: column; gap: 4px; }
.sc-sources button { justify-content: flex-start; align-items: flex-start; text-align: left; font-size: 12px; overflow-wrap: anywhere; }
.sc-feedback { display: flex; align-items: center; flex-wrap: wrap; gap: 4px 8px; flex-shrink: 0; max-height: 96px; overflow-y: auto; padding: 6px 20px; color: var(--s-muted, #60646c); font-size: 13px; }
.sc-feedback span { overflow-wrap: anywhere; }
.sc-feedback button { color: var(--s-accent, #3565d8); font-size: 13px; min-height: 32px; }
.sc-composer-section { padding: 0 20px 10px; margin: 0; flex-shrink: 0; }
.sc-composer-card { display: flex; flex-direction: column; padding: 8px 12px; border: 1px solid var(--s-line, #e5e7eb); border-radius: 8px; background: var(--s-composer, #fff); box-shadow: 0 1px 2px rgb(0 0 0 / 2%); }
.sc-composer-card:focus-within { border-color: var(--s-accent, #3565d8); }
.sc-input-row { width: 100%; margin-bottom: 4px; }
.stitch-chat textarea { display: inline-block; vertical-align: baseline; width: 100%; height: 44px; min-height: 44px; max-height: 120px; margin: 0; padding: 0; border: 0; border-radius: 0; outline: 0; resize: none; box-shadow: none; background: transparent; color: var(--s-text, #202126); font-size: 14px; line-height: 1.5; }
.stitch-chat textarea::placeholder { color: var(--s-muted, #60646c); opacity: 1; }
.sc-composer-footer { display: flex; align-items: center; justify-content: space-between; gap: 8px; height: 36px; }
.sc-composer-tools { display: flex; align-items: center; min-width: 0; gap: 8px; }
.stitch-chat .sc-reminder-tool { width: 36px; height: 36px; padding: 0; border-radius: 6px; flex-shrink: 0; }
.stitch-chat .sc-reminder-tool:hover:not(:disabled) { background: var(--s-hover, #f5f6f8); }
.sc-shortcut { color: var(--s-muted, #60646c); font-size: 12px; white-space: nowrap; }
.stitch-chat .sc-send { height: 36px; padding: 0 14px; border-radius: 6px; background: var(--s-send, #3565d8); color: var(--s-send-text, #fff); font-size: 14px; font-weight: 500; gap: 6px; flex-shrink: 0; }
.stitch-chat .sc-send:hover:not(:disabled) { background: var(--s-send-hover, #2954b8); color: var(--s-send-text, #fff); }
.sc-alert { color: var(--s-text, #202126); border-left: 2px solid var(--s-accent, #3565d8); padding-left: 10px; }
@container (min-width: 760px) {
  .sc-toolbar { padding: 0 24px; }
  .sc-toolbar-left { gap: 12px; }
  .stitch-chat .sc-back { font-size: 14px; }
  .sc-toolbar-right { gap: 16px; }
  .sc-toolbar-right button { font-size: 13px; }
  .sc-tool-label { display: inline; }
  .sc-messages { padding: 20px 48px 12px; gap: 16px; }
  .sc-message { gap: 10px; }
  .sc-message-content { max-width: calc(68% - 38px); gap: 8px; }
  .sc-owner .sc-message-content { max-width: 68%; }
  .sc-avatar { width: 28px; height: 28px; }
  .sc-avatar img { width: 20px; height: 20px; }
  .sc-bubble { padding: 9px 14px; }
  .sc-composer-section { padding: 0 48px 12px; }
  .sc-composer-card { padding: 10px 14px 8px; }
  .sc-composer-tools { gap: 12px; }
  .stitch-chat .sc-send { padding-inline: 16px; }
  .sc-receipt > div { flex-direction: row; flex-wrap: wrap; align-items: center; gap: 8px; }
  .sc-receipt-meta { margin-left: 0; font-size: 13px; }
  .sc-feedback { padding-inline: 48px; }
}
@container (max-width: 440px) { .sc-shortcut { white-space: normal; font-size: 11px; } }
@media (prefers-reduced-motion: reduce) { .stitch-chat button { transition: none; } }
</style>
<style scoped src="./chat-v4.css" />
