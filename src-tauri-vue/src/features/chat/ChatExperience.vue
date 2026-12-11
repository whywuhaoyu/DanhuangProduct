<script setup lang="ts">
import ModalDialog from "../../components/ModalDialog.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import SpritePlayer from "../../components/SpritePlayer.vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ArrowLeft, BookOpenCheck, Check, CheckCircle2, Clock3, Copy, ExternalLink, ImageOff, ImagePlus, LoaderCircle, MessageCircle, Palette, RefreshCw, RotateCcw, Send, Square, UserRound } from "@lucide/vue";
import { isTauri, runtimeApi } from "../../api/runtime";
import { appearanceApi } from "../../api/appearance";
import type { ChatBackgroundCandidate, ChatBackgroundEditor } from "../../types/appearance";
import { toUserFacingError } from "../../composables/userError";
import { discardChatExitDraft, getChatDraft, hasChatExitWork, listChatExitDrafts, type ChatExitDraft } from "./chatDrafts";
import type { ChatAppearance, ChatRoleSkill, ChatSnapshot, ResearchSource, PetManifest } from "../../types/runtime";
import "./chat-dialogs.css";

const props = withDefaults(defineProps<{ compact?: boolean; desktopV4?: boolean; minimal?: boolean }>(), { compact: false, desktopV4: false, minimal: false });
const emit = defineEmits<{ navigate: [page: string] }>();
const snapshot = ref<ChatSnapshot | null>(null);
const snapshotLoading = ref(true);
const snapshotSwitching = ref(false);
const snapshotError = ref("");
const error = ref("");
const chatModeLabel = computed(() => snapshot.value?.cloud_available ? "AI 对话已开启" : "内置陪伴 · AI 未就绪");
function replySourceLabel(source: string) {
  if (source === "ai:ollama" || source === "research-ai:ollama") return "Ollama AI";
  if (source.startsWith("research-ai:")) return "检索 AI";
  if (source.startsWith("ai:")) return "AI 回复";
  if (["local", "local-fallback"].includes(source)) return "内置陪伴";
  if (source.startsWith("local-")) return "本地工具";
  return "";
}
const changingRole = ref(false);
const savingAppearance = ref(false);
const changingBackground = ref(false);
const loadingAppearance = ref(false);
const appearanceDraft = ref<ChatBackgroundEditor | null>(null);
const appearanceSaved = ref<ChatBackgroundEditor | null>(null);
const backgroundTab = ref<"pet" | "local">("pet");
const appearanceBusy = computed(() => savingAppearance.value || changingBackground.value || loadingAppearance.value);
const appearanceDirty = computed(() => !!appearanceDraft.value && !!appearanceSaved.value && (
  appearanceDraft.value.background_asset !== appearanceSaved.value.background_asset
  || !!appearanceDraft.value.background_overridden !== !!appearanceSaved.value.background_overridden
  || appearanceDraft.value.background_opacity !== appearanceSaved.value.background_opacity
));
const backgroundCandidates = computed(() => (appearanceDraft.value?.candidates ?? []).filter(item => backgroundTab.value === "pet"
  ? item.kind === "identity" || item.kind === "reference" : item.kind === "local" || item.kind === "current"));
const draftBackgroundUrl = computed(() => appearanceDraft.value?.candidates.find(item => item.asset === appearanceDraft.value?.background_asset)?.preview_data_url ?? "");
const draftBackgroundStyle = computed(() => draftBackgroundUrl.value ? {
  backgroundImage: `url(${draftBackgroundUrl.value})`, opacity: appearanceDraft.value?.background_opacity,
} : !appearanceDraft.value?.background_overridden ? {
  backgroundImage: "var(--panel-background-image, none)", opacity: "var(--panel-background-opacity, 24%)",
} : {});
const backgroundOpacityMax = computed(() => Math.max(0.45, appearanceSaved.value?.background_opacity ?? 0.45));
const showRoles = ref(false);
const showAppearance = ref(false);
const roleError = ref("");
const appearanceError = ref("");
const appearanceAlert = ref<HTMLElement | null>(null);
const messageList = ref<HTMLElement | null>(null);
const composer = ref<HTMLTextAreaElement | null>(null);
const backgroundDataUrl = ref("");
const backgroundOverridden = ref(false);
const portrait = ref("");
const portraitManifest = ref<PetManifest | null>(null);
const draft = computed(() => snapshot.value ? getChatDraft(snapshot.value.pet_id) : null);
const text = computed({ get: () => draft.value?.text ?? "", set: (value: string) => { if (draft.value) draft.value.text = value; } });
const loading = computed(() => draft.value?.sending ?? false);
const streamingText = ref("");
const activeStreamId = ref("");
const copiedMessageId = ref("");
const composerDisabled = computed(() => loading.value || snapshotSwitching.value || !!snapshotError.value || !snapshot.value);
const activeRole = computed(() => snapshot.value?.role_skills.find((role) => role.id === snapshot.value?.role_skill_id) ?? null);
const chatStyle = computed(() => backgroundDataUrl.value ? {
  "--chat-background-image": `url("${backgroundDataUrl.value}")`,
  "--chat-background-opacity": String(snapshot.value?.chat_appearance.background_opacity ?? 0.26),
} : backgroundOverridden.value ? { "--chat-background-image": "none" } : {});
let listeners: UnlistenFn[] = [];
let snapshotRequest = 0;
let backgroundRequest = 0;
let appearanceRequest = 0;
let disposed = false;
let portraitKey = "";
let portraitRequest = 0;
let followLatestRequested = false;

async function refresh(followLatest = false) {
  const request = ++snapshotRequest;
  followLatestRequested ||= followLatest;
  snapshotLoading.value = true;
  try {
    const next = await runtimeApi.getChatSnapshot();
    if (disposed || request !== snapshotRequest) return;
    if (snapshot.value?.pet_id !== next.pet_id) {
      snapshotSwitching.value = true;
      portraitRequest++;
      portraitKey = "";
      portrait.value = "";
      portraitManifest.value = null;
      appearanceRequest++;
      error.value = "";
      showRoles.value = false;
      showAppearance.value = false;
      roleError.value = "";
      appearanceError.value = "";
      appearanceDraft.value = null;
      appearanceSaved.value = null;
      backgroundOverridden.value = false;
      loadingAppearance.value = false;
    }
    // 新编辑接口保留旧透明度零值；聊天快照的旧兼容夹取不再覆盖背景实际配置。
    try {
      const background = await appearanceApi.getChatBackgroundEditor(next.pet_id, false);
      next.chat_appearance = { background_asset: background.background_asset, background_opacity: background.background_opacity };
      if (!disposed && request === snapshotRequest) backgroundOverridden.value = !!background.background_overridden;
    } catch (reason) {
      if (!disposed && request === snapshotRequest) error.value = toUserFacingError(reason, "背景设置暂时无法读取，对话内容已保留。");
    }
    if (disposed || request !== snapshotRequest) return;
    const changedPet = snapshot.value?.pet_id !== next.pet_id;
    const list = messageList.value;
    const scrollTop = list?.scrollTop ?? 0;
    const follow = followLatestRequested || changedPet || !list || list.scrollHeight - list.clientHeight - scrollTop < 80;
    snapshot.value = next;
    snapshotError.value = "";
    void loadPortrait(next.pet_id);
    await nextTick();
    if (disposed || request !== snapshotRequest) return;
    if (follow) messageList.value?.scrollTo({ top: messageList.value.scrollHeight, behavior: "auto" });
    else if (messageList.value) messageList.value.scrollTop = scrollTop;
    followLatestRequested = false;
    await loadBackground(next.chat_appearance);
  } catch (reason) {
    if (!disposed && request === snapshotRequest) snapshotError.value = toUserFacingError(reason, "暂时无法读取对话内容，请重新读取。");
  } finally {
    if (!disposed && request === snapshotRequest) { snapshotLoading.value = false; snapshotSwitching.value = false; }
  }
}

async function loadPortrait(petId: string) {
  const request = ++portraitRequest;
  try {
    const summary = await runtimeApi.getRuntimeSummary();
    if (disposed || request !== portraitRequest || snapshot.value?.pet_id !== petId) return;
    const asset = summary.pets.find((pet) => pet.id === petId)?.identity_asset;
    const key = `${petId}:${asset ?? ""}`;
    if (portraitKey === key) return;
    portrait.value = "";
    portraitManifest.value = null;
    if (asset) {
      try {
        const result = await runtimeApi.getRuntimeAsset(asset);
        if (!disposed && request === portraitRequest && snapshot.value?.pet_id === petId) { portrait.value = result.data_url; portraitKey = key; }
        return;
      } catch { /* 无效主图仍可使用该宠物原动作图集。 */ }
    }
    const original = await runtimeApi.getPetManifest(petId);
    if (!disposed && request === portraitRequest && snapshot.value?.pet_id === petId) {
      portraitManifest.value = original;
      portraitKey = key;
    }
  } catch {
    if (request === portraitRequest) { portraitKey = ""; portrait.value = ""; portraitManifest.value = null; }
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

async function copyMessage(messageId: string, content: string) {
  try {
    await navigator.clipboard.writeText(content);
    copiedMessageId.value = messageId;
    window.setTimeout(() => { if (copiedMessageId.value === messageId) copiedMessageId.value = ""; }, 1800);
  } catch {
    error.value = "复制失败，请手动选中文字复制。";
  }
}

function retryFromMessage(index: number) {
  const list = snapshot.value?.messages;
  if (!list || composerDisabled.value || !draft.value) return;
  let ownerContent = "";
  for (let i = index; i >= 0; i--) {
    if (list[i]?.role === "owner") { ownerContent = list[i]!.content; break; }
  }
  if (!ownerContent.trim()) return;
  draft.value.text = ownerContent;
  void send(false);
}

async function stopGenerating() {
  if (!activeStreamId.value) return;
  await runtimeApi.cancelChatStream(activeStreamId.value).catch(() => false);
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
  streamingText.value = "";
  activeStreamId.value = requestId;
  try {
    const result = await runtimeApi.sendChatMessageStream({ text: content, client_request_id: requestId, expected_pet_id: petId });
    if (current.text.trim() === content) current.text = "";
    current.failedContent = "";
    current.failedRequestId = "";
    if (result.reminder_created) current.receipts[result.pet_message.id] = result.reminder_created;
    if (result.fallback_reason) {
      current.fallback = true;
      const localResult = ["local", "local-fallback"].includes(result.pet_message.source) ? "内置陪伴" : "本地结果";
      current.feedback = `AI 服务未能提供回复，本条使用${localResult}。${toUserFacingError(result.fallback_reason, "请检查当前服务配置。")}`;
    } else if (result.pet_message.source === "local-fallback" && snapshot.value?.cloud_available) {
      current.fallback = true;
      current.feedback = "本条使用内置陪伴回复，请检查当前 AI 服务配置。对话已保存。";
    }
    if (!disposed) await refresh(true);
  } catch (reason) {
    const msg = toUserFacingError(reason, "暂时没有取得发送结果。");
    if (msg.includes("已停止生成")) {
      current.feedback = "已停止本次生成，输入框内容已保留。";
    } else {
      current.failedContent = content;
      current.failedRequestId = requestId;
      const feedback = `${msg} 内容已保留，可重新读取结果，或重试本条。`;
      current.feedback = feedback;
      if (!disposed && snapshot.value?.pet_id !== petId) error.value = `${feedback} 原宠物的草稿仍保留，可切回查看。`;
    }
    if (!disposed && snapshot.value?.pet_id === petId) await refresh();
  } finally {
    if (activeStreamId.value === requestId) {
      activeStreamId.value = "";
      streamingText.value = "";
    }
    current.sending = false;
    if (!disposed && snapshot.value?.pet_id === petId) void nextTick(() => composer.value?.focus());
  }
}

function openRoles() {
  if (composerDisabled.value || changingRole.value || appearanceBusy.value) return;
  roleError.value = "";
  closeAppearance();
  showRoles.value = true;
}
async function openAppearance() {
  if (composerDisabled.value || appearanceBusy.value || !snapshot.value) return;
  const petId = snapshot.value.pet_id;
  const request = ++appearanceRequest;
  appearanceError.value = "";
  showRoles.value = false;
  showAppearance.value = true;
  appearanceDraft.value = null;
  appearanceSaved.value = null;
  loadingAppearance.value = true;
  try {
    const editor = await appearanceApi.getChatBackgroundEditor(petId);
    if (disposed || request !== appearanceRequest || snapshot.value?.pet_id !== petId || !showAppearance.value) return;
    appearanceDraft.value = structuredClone(editor);
    appearanceSaved.value = structuredClone(editor);
    const selected = editor.candidates.find(item => item.asset === editor.background_asset);
    backgroundTab.value = selected && ["current", "local"].includes(selected.kind) ? "local" : "pet";
  } catch (reason) {
    if (!disposed && request === appearanceRequest) appearanceError.value = toUserFacingError(reason, "聊天背景暂时无法读取，请重新打开。");
  } finally { if (request === appearanceRequest) loadingAppearance.value = false; }
}

function closeAppearance() {
  if (savingAppearance.value || changingBackground.value) return;
  appearanceRequest++;
  loadingAppearance.value = false;
  showAppearance.value = false;
  appearanceDraft.value = null;
  appearanceSaved.value = null;
}
const hasDialog = computed(() => showRoles.value || showAppearance.value);
const showExitDrafts = ref(false);
const exitDraftError = ref("");
const exitDraftNames = ref<Record<string, string>>({});
const exitDrafts = computed(() => listChatExitDrafts());
const discardExitDraft = ref<ChatExitDraft | null>(null);
const hasExitWork = computed(() => hasChatExitWork() || hasDialog.value || showExitDrafts.value || changingRole.value || appearanceBusy.value || appearanceDirty.value);
async function openExitDraftReview() {
  if (hasDialog.value || !hasChatExitWork()) return;
  exitDraftError.value = ""; showExitDrafts.value = true;
  try {
    const summary = await runtimeApi.getRuntimeSummary();
    if (!disposed) exitDraftNames.value = Object.fromEntries(summary.pets.map(pet => [pet.id, pet.display_name]));
  } catch { if (!disposed) exitDraftError.value = "宠物名称暂时无法读取，草稿仍保留。"; }
}
function confirmDiscardExitDraft() {
  const expected = discardExitDraft.value;
  if (!expected) return;
  discardExitDraft.value = null;
  if (!discardChatExitDraft(expected)) exitDraftError.value = "草稿已变化或正在发送，请重新查看后再操作。";
}
defineExpose({ openRoles, openAppearance, refresh, hasDialog, hasExitWork, openExitDraftReview });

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

function chooseBackground(candidate: ChatBackgroundCandidate) {
  if (appearanceBusy.value || !appearanceDraft.value || candidate.pet_id !== appearanceDraft.value.pet_id) return;
  appearanceDraft.value.background_asset = candidate.asset;
  appearanceDraft.value.background_overridden = true;
  appearanceError.value = "";
}

async function importBackground() {
  const petId = appearanceDraft.value?.pet_id;
  if (!petId || appearanceBusy.value) return;
  const request = appearanceRequest;
  changingBackground.value = true;
  appearanceError.value = "";
  try {
    const candidate = await appearanceApi.chooseChatBackground(petId);
    if (!candidate || snapshot.value?.pet_id !== petId || disposed || request !== appearanceRequest || !appearanceDraft.value) return;
    appearanceDraft.value.candidates.push(candidate);
    appearanceDraft.value.background_asset = candidate.asset;
    appearanceDraft.value.background_overridden = true;
    backgroundTab.value = "local";
  } catch (reason) {
    if (snapshot.value?.pet_id === petId) appearanceError.value = toUserFacingError(reason, "聊天背景没有导入成功，请重试。");
  } finally { changingBackground.value = false; }
}

function clearBackground() {
  if (appearanceBusy.value || !appearanceDraft.value) return;
  appearanceDraft.value.background_asset = null;
  appearanceDraft.value.background_overridden = true;
  appearanceError.value = "";
}

async function saveBackground() {
  if (appearanceBusy.value || !appearanceDirty.value || !appearanceDraft.value) return;
  const context = { pet_id: appearanceDraft.value.pet_id, background_asset: appearanceDraft.value.background_asset, background_opacity: appearanceDraft.value.background_opacity };
  const request = appearanceRequest;
  savingAppearance.value = true;
  appearanceError.value = "";
  try {
    const result = await appearanceApi.saveChatBackgroundEditor(context.pet_id, context.background_asset, context.background_opacity);
    if (disposed || request !== appearanceRequest || snapshot.value?.pet_id !== context.pet_id) return;
    snapshot.value.chat_appearance = { background_asset: result.background_asset, background_opacity: result.background_opacity };
    backgroundOverridden.value = !!result.background_overridden;
    appearanceSaved.value = structuredClone(result);
    await loadBackground(snapshot.value.chat_appearance);
    showAppearance.value = false;
  } catch (reason) {
    if (!disposed && request === appearanceRequest) appearanceError.value = toUserFacingError(reason, "聊天背景没有保存，当前选择已保留。");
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
function resizeComposer() {
  if (!props.desktopV4 || !composer.value) return;
  composer.value.style.height = "48px";
  composer.value.style.height = `${Math.min(composer.value.scrollHeight, 120)}px`;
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
watch(appearanceError, value => { if (value) void nextTick(() => appearanceAlert.value?.scrollIntoView({ block: "nearest" })); });

onMounted(async () => {
  if (isTauri()) {
    try {
      for (const event of ["chat-changed", "runtime-changed"]) {
        const stop = await listen(event, () => refresh());
        if (disposed) { stop(); return; }
        listeners.push(stop);
      }
      const stopStream = await listen<{ request_id: string; pet_id: string; delta: string; done: boolean }>("chat-stream-delta", ({ payload }) => {
        if (disposed || payload.request_id !== activeStreamId.value || payload.pet_id !== snapshot.value?.pet_id) return;
        if (payload.delta) {
          streamingText.value += payload.delta;
          void nextTick(() => {
            if (messageList.value) messageList.value.scrollTop = messageList.value.scrollHeight;
          });
        }
      });
      if (disposed) { stopStream(); return; }
      listeners.push(stopStream);
    } catch {
      if (!disposed) error.value = "对话自动更新暂时不可用，请从更多菜单重新读取。";
    }
  }
  if (!disposed) await refresh(true);
});
onBeforeUnmount(() => {
  disposed = true;
  snapshotRequest += 1;
  backgroundRequest += 1;
  appearanceRequest += 1;
  listeners.forEach((stop) => stop());
});
</script>

<template>
  <section class="stitch-chat" :class="{ compact: props.compact, 'is-desktop-v4': props.desktopV4, 'is-minimal-chat': props.minimal }" :style="chatStyle">
    <div class="sc-workspace">
    <header class="sc-toolbar">
      <div class="sc-toolbar-left">
        <template v-if="!props.desktopV4"><button type="button" class="sc-back" @click="navigate('home')"><ArrowLeft :size="14" /><span>陪伴</span></button><span class="sc-divider" aria-hidden="true" /></template>
        <strong :title="`和${snapshot?.pet_name ?? '桌宠'}${props.desktopV4 ? '说说话' : '聊天'}`">和{{ snapshot?.pet_name ?? '桌宠' }}{{ props.desktopV4 ? '说说话' : '聊天' }}</strong>
        <button v-if="snapshot" class="sc-mode-status" type="button" :title="`${snapshot.cloud_status}；在智能对话设置中核对服务与AI对话开关`" @click="navigate('ai')">{{ chatModeLabel }}</button>
      </div>
      <div class="sc-toolbar-right">
        <button type="button" title="陪伴角色" aria-label="切换陪伴角色" :disabled="composerDisabled" @click="openRoles"><UserRound :size="15" /><span class="sc-tool-label">{{ activeRole?.label || '角色' }}</span></button>
        <button type="button" title="聊天背景" aria-label="设置聊天背景" :disabled="composerDisabled" @click="openAppearance"><Palette :size="15" /><span class="sc-tool-label">背景</span></button>
        <button type="button" title="历史记录" aria-label="查看聊天历史" @click="navigate('archives')"><Clock3 :size="15" /><span class="sc-tool-label">历史记录</span></button>
        <button v-if="!props.compact" type="button" title="独立窗口" aria-label="打开独立聊天窗口" @click="openIndependentWindow"><ExternalLink :size="15" /><span class="sc-tool-label">独立窗口</span></button>
      </div>
    </header>

    <ModalDialog v-if="showExitDrafts" class="sc-settings-dialog sc-exit-drafts" :class="{ 'is-desktop-v4': props.desktopV4 }" title="查看未完成的聊天" description="以下内容只保留在当前窗口；可以先复制，或逐项确认放弃。" :inert="!!discardExitDraft" @close="showExitDrafts = false">
      <p v-if="exitDraftError" class="sc-alert" role="alert">{{ exitDraftError }}</p>
      <p v-if="!exitDrafts.length">当前窗口已没有未发送或待重试的聊天内容。</p>
      <section v-for="item in exitDrafts" :key="item.petId" class="sc-exit-draft">
        <strong>{{ exitDraftNames[item.petId] || `宠物 ${item.petId}` }}</strong>
        <p v-if="item.text.trim()"><small>未发送内容</small><span>{{ item.text }}</span></p>
        <p v-if="item.failedContent && item.failedContent !== item.text"><small>待重试内容</small><span>{{ item.failedContent }}</span></p>
        <p v-if="item.sending" role="status">正在发送，请等待完成。</p>
        <button class="button ghost" type="button" :disabled="item.sending" @click="discardExitDraft = { ...item }">放弃这只宠物的草稿</button>
      </section>
      <template #footer><button class="button ghost" type="button" @click="showExitDrafts = false">关闭</button></template>
    </ModalDialog>
    <ConfirmDialog v-if="discardExitDraft" title="放弃这只宠物的聊天草稿？" description="未发送和待重试内容将从当前窗口移除；已保存的聊天记录不会改变。" confirm-label="放弃草稿" danger @cancel="discardExitDraft = null" @confirm="confirmDiscardExitDraft" />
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
    <ModalDialog v-if="showAppearance" class="sc-settings-dialog sc-appearance-dialog" :class="{ 'is-desktop-v4': props.desktopV4 }" title="聊天背景" description="为当前宠物选择聊天背景。" :busy="savingAppearance || changingBackground" @close="closeAppearance">
      <div class="sc-settings-content">
        <p v-if="loadingAppearance" role="status">正在读取可用图片…</p>
        <template v-if="appearanceDraft">
        <div class="sc-background-tabs" role="group" aria-label="背景来源"><button type="button" :aria-pressed="backgroundTab === 'pet'" :disabled="appearanceBusy" @click="backgroundTab = 'pet'">宠物图片</button><button type="button" :aria-pressed="backgroundTab === 'local'" :disabled="appearanceBusy" @click="backgroundTab = 'local'">本地图片</button></div>
        <div class="sc-preview-heading"><strong>效果预览</strong><span>{{ appearanceDraft.background_asset ? '图片背景' : appearanceDraft.background_overridden ? '不使用图片背景' : '跟随工作台背景' }}</span></div>
        <div class="sc-appearance-preview" aria-label="聊天背景效果预览">
          <div v-if="draftBackgroundUrl || !appearanceDraft.background_overridden" class="sc-appearance-image" :style="draftBackgroundStyle" aria-hidden="true" />
          <span class="sc-preview-message">今天想聊些什么？</span><span class="sc-preview-message owner">和你待一会儿</span>
        </div>
        <div class="sc-background-candidates" aria-label="可用背景图片">
          <button v-for="candidate in backgroundCandidates" :key="candidate.asset" type="button" :aria-pressed="appearanceDraft.background_asset === candidate.asset" :disabled="appearanceBusy" @click="chooseBackground(candidate)"><img :src="candidate.preview_data_url" :alt="candidate.label" /><span>{{ candidate.label }}</span><CheckCircle2 v-if="appearanceDraft.background_asset === candidate.asset" :size="16" /></button>
          <template v-if="backgroundTab === 'pet'"><button v-if="!backgroundCandidates.some(item => item.kind === 'identity')" type="button" disabled>暂未设置主图</button><button v-if="!backgroundCandidates.some(item => item.kind === 'reference')" type="button" disabled>暂无参考照片</button></template>
          <p v-else-if="!backgroundCandidates.length" class="sc-settings-note">还没有本地背景，选择一张图片试试。</p>
        </div>
        <label class="sc-background-opacity"><span>背景可见度<output>{{ Math.round(appearanceDraft.background_opacity * 100) }}%</output></span><input v-model.number="appearanceDraft.background_opacity" aria-label="背景可见度" type="range" min="0" :max="backgroundOpacityMax" step="0.01" :disabled="appearanceBusy" /></label>
        <div class="sc-background-actions">
          <button class="button ghost" type="button" :disabled="appearanceBusy" @click="importBackground"><LoaderCircle v-if="changingBackground" :size="16" /><ImagePlus v-else :size="16" />从本机选择</button>
          <button class="button ghost" type="button" :aria-pressed="!!appearanceDraft.background_overridden && !appearanceDraft.background_asset" :disabled="appearanceBusy" @click="clearBackground"><CheckCircle2 v-if="appearanceDraft.background_overridden && !appearanceDraft.background_asset" :size="16" /><ImageOff v-else :size="16" />不使用背景</button>
        </div>
        <p class="sc-settings-note">支持 PNG、JPG、WebP；图片仅保存在本机。选择后点击保存才应用。</p>
        </template>
        <p v-if="appearanceError" ref="appearanceAlert" class="sc-alert" role="alert">{{ appearanceError }}</p>
      </div>
      <template #footer><span class="sc-settings-note">{{ changingBackground ? "正在读取本机图片…" : savingAppearance ? "正在保存…" : appearanceDirty ? "有未保存的调整" : "当前设置已保存" }}</span><button class="button ghost" type="button" :disabled="savingAppearance || changingBackground" @click="closeAppearance">取消</button><button class="button primary" type="button" :disabled="appearanceBusy || !appearanceDirty" @click="saveBackground">保存背景</button></template>
    </ModalDialog>

    <div class="sc-conversation">
      <div v-if="backgroundDataUrl" class="sc-background" aria-hidden="true" />
      <div ref="messageList" class="sc-messages" role="log" aria-label="对话消息" :aria-busy="snapshotLoading">
        <div v-if="snapshotLoading && !snapshot" class="sc-state" role="status"><LoaderCircle :size="32" /><strong>正在读取对话…</strong><p>正在读取历史记录与最新对话</p></div>
        <div v-else-if="!snapshot && snapshotError" class="sc-state" role="status"><MessageCircle :size="32" /><strong>对话暂未读取</strong><p>{{ snapshotError }}</p><button type="button" class="sc-state-action" :disabled="snapshotLoading" @click="refresh()">重新读取</button></div>
        <div v-else-if="!snapshotLoading && !snapshotError && !snapshot?.messages.length" class="sc-state"><MessageCircle :size="32" /><strong>想说什么都可以。</strong><p>和{{ snapshot?.pet_name ?? '桌宠' }}聊聊天、记一个提醒，或者安静待一会儿。</p></div>
        <template v-for="(message, index) in snapshot?.messages" :key="message.id">
          <time v-if="index === 0 || dayOf(message.time) !== dayOf(snapshot?.messages[index - 1]?.time ?? '')" class="sc-date" :datetime="message.time">{{ formatDateStamp(message.time) }}</time>
          <article class="sc-message" :class="message.role === 'owner' ? 'sc-owner' : 'sc-pet'" :title="formatDate(message.time)">
            <div v-if="message.role !== 'owner'" class="sc-avatar" :title="snapshot?.pet_name"><img v-if="portrait" :src="portrait" :alt="snapshot?.pet_name" @error="portrait = ''" /><SpritePlayer v-else-if="portraitManifest" :manifest="portraitManifest" action-id="idle" :scale="28 / Math.max(portraitManifest.cell_width, portraitManifest.cell_height)" :loop="true" /><MessageCircle v-else :size="16" aria-hidden="true" /></div>
            <div v-else-if="props.desktopV4" class="sc-avatar sc-owner-avatar" aria-label="我">我</div>
            <div class="sc-message-content">
              <span v-if="message.role !== 'owner' && replySourceLabel(message.source)" class="sc-reply-source">{{ replySourceLabel(message.source) }}</span>
              <p class="sc-bubble">{{ message.content }}</p>
              <div class="sc-message-actions">
                <button type="button" :title="copiedMessageId === message.id ? '已复制' : '复制内容'" @click="copyMessage(message.id, message.content)"><Check v-if="copiedMessageId === message.id" :size="12" /><Copy v-else :size="12" /><span>{{ copiedMessageId === message.id ? '已复制' : '复制' }}</span></button>
                <button v-if="message.role !== 'owner'" type="button" title="重新生成回复" :disabled="composerDisabled" @click="retryFromMessage(index)"><RotateCcw :size="12" /><span>重试</span></button>
              </div>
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
        <article v-if="loading && streamingText" class="sc-message sc-pet sc-streaming" aria-live="polite">
          <div class="sc-avatar" :title="snapshot?.pet_name"><img v-if="portrait" :src="portrait" :alt="snapshot?.pet_name" @error="portrait = ''" /><SpritePlayer v-else-if="portraitManifest" :manifest="portraitManifest" action-id="idle" :scale="28 / Math.max(portraitManifest.cell_width, portraitManifest.cell_height)" :loop="true" /><MessageCircle v-else :size="16" aria-hidden="true" /></div>
          <div class="sc-message-content">
            <span class="sc-reply-source">正在生成…</span>
            <p class="sc-bubble">{{ streamingText }}<span class="sc-stream-cursor" aria-hidden="true" /></p>
          </div>
        </article>
        <div v-else-if="loading" class="sc-pending" role="status"><div class="sc-avatar"><img v-if="portrait" :src="portrait" :alt="snapshot?.pet_name" @error="portrait = ''" /><SpritePlayer v-else-if="portraitManifest" :manifest="portraitManifest" action-id="idle" :scale="28 / Math.max(portraitManifest.cell_width, portraitManifest.cell_height)" :loop="true" /><MessageCircle v-else :size="16" aria-hidden="true" /></div><span>{{ snapshot?.pet_name ?? '桌宠' }}正在思考回复…</span></div>
        <div v-if="error || draft?.feedback || (snapshotError && snapshot)" class="sc-feedback" :class="{ 'sc-feedback-local': draft?.fallback }" role="status">
          <span>{{ snapshotError || error || draft?.feedback }}</span>
          <div class="sc-feedback-actions"><button v-if="snapshotError || draft?.failedRequestId" type="button" :disabled="snapshotLoading || loading" @click="refresh()"><RefreshCw :size="14" />重新读取</button><button v-if="draft?.failedRequestId" type="button" :disabled="composerDisabled" @click="send(true)"><RotateCcw :size="14" />重试本条</button><button v-if="draft?.fallback" type="button" @click="navigate('ai')">智能对话设置</button></div>
        </div>
      </div>
    </div>
    </div>
    <form class="sc-composer-section" @submit.prevent="send()">
      <div class="sc-composer-card">
        <div class="sc-input-row"><textarea ref="composer" v-model="text" rows="2" maxlength="4000" placeholder="说点什么…" aria-label="聊天内容" :disabled="composerDisabled" @input="resizeComposer" @keydown="handleComposerKey" /></div>
        <div class="sc-composer-footer">
          <div class="sc-composer-tools"><button class="sc-reminder-tool" type="button" title="填写提醒内容" aria-label="填写提醒内容" :disabled="composerDisabled" @click="insertReminder"><Clock3 :size="16" /></button><span class="sc-shortcut">Enter 发送 · Shift+Enter 换行</span></div>
          <button v-if="loading && activeStreamId" class="sc-stop" type="button" @click="stopGenerating"><Square :size="13" /><span>停止生成</span></button>
          <button v-else class="sc-send" type="submit" :disabled="composerDisabled || !text.trim()"><span>{{ loading ? '回复中' : '发送' }}</span><Send :size="14" /></button>
        </div>
      </div>
    </form>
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
.sc-background { position: absolute; inset: 0; background: var(--chat-background-image) center / contain no-repeat; opacity: var(--chat-background-opacity, .26); pointer-events: none; }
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
.stitch-chat .sc-stop { height: 36px; padding: 0 14px; border-radius: 6px; border: 1px solid var(--dn-danger, #c43d3d); color: var(--dn-danger, #c43d3d); background: transparent; font-size: 13px; font-weight: 500; gap: 6px; flex-shrink: 0; }
.stitch-chat .sc-stop:hover { background: color-mix(in srgb, var(--dn-danger, #c43d3d) 10%, transparent); color: var(--dn-danger, #c43d3d); }
.sc-message-actions { display: inline-flex; gap: 4px; opacity: 0; transition: opacity 140ms ease; }
.sc-message:hover .sc-message-actions, .sc-message:focus-within .sc-message-actions { opacity: 1; }
.stitch-chat .sc-message-actions button { padding: 2px 6px; font-size: 11px; color: var(--s-muted, #60646c); border-radius: 4px; }
.sc-stream-cursor { display: inline-block; width: 6px; height: 14px; margin-left: 3px; vertical-align: -2px; background: var(--s-accent, #536b78); border-radius: 1px; animation: sc-blink 900ms steps(2) infinite; }
@keyframes sc-blink { 0%, 100% { opacity: 1; } 50% { opacity: 0; } }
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
