<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { AppWindow, ArrowLeft, Check, Copy, Footprints, GripVertical, Image, MessageCircle, MessageSquare, Palette, PanelTop, PawPrint, RotateCcw, Scaling, Settings, ShieldCheck, Square, Star, Type } from "@lucide/vue";
import HomePage from "../features/panel/HomePage.vue";
import IdentityPage from "../features/panel/IdentityPage.vue";
import ArchivesPage from "../features/panel/ArchivesPage.vue";
import AiPage from "../features/panel/AiPage.vue";
import SettingsPage from "../features/panel/SettingsPage.vue";
import type { GenerationIntent } from "../api/generation";
import ChatExperience from "../features/chat/ChatExperience.vue";
import ReminderManager from "../features/reminders/ReminderManager.vue";

const StoriesPage = defineAsyncComponent(() => import("../features/panel/StoriesPage.vue"));
const OperationsPage = defineAsyncComponent(() => import("../features/panel/OperationsPage.vue"));
const ImageStudio = defineAsyncComponent(() => import("../features/panel/ImageStudio.vue"));
import ConfirmDialog from "../components/ConfirmDialog.vue";
import StitchWindowBar from "../components/StitchWindowBar.vue";
import StitchNav from "../components/StitchNav.vue";
import AppSelect from "../components/AppSelect.vue";
import { isTauri, runtimeApi } from "../api/runtime";
import { toUserFacingError } from "../composables/userError";
import { useRuntimeStore } from "../stores/runtime";
import type { PetSummary, ReminderFocusTarget, SettingsOrder, WindowState } from "../types/runtime";
import "../features/chat/minimal-mode.css";
import "../features/panel/settings-directory.css";
import "../features/panel/first-pet.css";
import { setMinimalWindowSize } from "../features/chat/minimal-window";

const store = useRuntimeStore();
const { runtime, manifest, currentPet, loading, error, manifestError } = store;
const firstPetInstalling = ref(false);
const firstPetError = ref("");
const byokGuide = ref(false);
const activePage = ref("home");
const minimalMode = ref(false);
const minimalModeBusy = ref(false);
const minimalModeMessage = ref("");
const minimalModeSizeWarning = ref(false);
let minimalRevision = 0;
let geometryRevision = 0;
let deferredGeometry: { minimal: boolean; explicitFull: boolean } | null = null;
let unlistenWindowFocus: UnlistenFn | null = null;
let unlistenWindowMoved: UnlistenFn | null = null;
let unlistenSettingsResize: UnlistenFn | null = null;
async function syncMinimalWindow(minimal: boolean, explicitFull = false) {
  const request = ++geometryRevision;
  try {
    const result = await setMinimalWindowSize(minimal, explicitFull);
    if (request === geometryRevision) {
      deferredGeometry = result.applied ? null : { minimal, explicitFull };
      const previousSizeWarning = minimalModeSizeWarning.value;
      minimalModeSizeWarning.value = result.insufficient;
      if (result.insufficient) minimalModeMessage.value = `当前显示器工作区不足以容纳${minimal ? "极简" : "完整"}模式的最低尺寸，请调整系统显示缩放或切换显示器。`;
      else if (result.clamped) minimalModeMessage.value = "窗口已按当前显示器工作区缩小，可再手动调整。";
      else if (previousSizeWarning) minimalModeMessage.value = "";
    }
  } catch {
    if (request === geometryRevision) {
      deferredGeometry = null;
      minimalModeMessage.value = "模式已切换，但窗口尺寸未能调整；可手动调整窗口后重试。";
    }
  }
}
const panelNavigation = computed(() => runtime.value?.settings.panel_navigation ?? "top");
const corePage = computed(() => activePage.value === "pet" && ["archives", "stories"].includes(petSection.value) ? "archives" : activePage.value);
const secondaryPageLabel = computed(() => {
  if (activePage.value === "operations") return "桌面互动";
  if (activePage.value === "pet") {
    if (petSection.value === "identity") return "宠物档案";
    if (petSection.value === "actions") return "动作与素材";
    if (petSection.value === "stories") return "宠物故事";
  }
  return "";
});
const chatVisited = ref(false);
watch(activePage, page => { if (page === "chat") chatVisited.value = true; }, { immediate: true });

const remindersVisited = ref(false);
const reminderView = ref<InstanceType<typeof ReminderManager> | null>(null);
const reminderFocusTarget = ref<ReminderFocusTarget | null>(null);
watch(activePage, (page) => { if (page === "reminders") remindersVisited.value = true; }, { immediate: true });
const chatView = ref<InstanceType<typeof ChatExperience> | null>(null);
function openChatSettings(section: "roles" | "appearance" | "refresh") {
  if (section === "roles") chatView.value?.openRoles();
  else if (section === "appearance") chatView.value?.openAppearance();
  else void chatView.value?.refresh();
}
const petSection = ref<"identity" | "actions" | "archives" | "stories">("identity");
const selectedProfilePet = ref<PetSummary | null>(null);
const selectedArchivePetId = ref("");
const titlebarPet = computed(() => {
  if (generationPet.value) return runtime.value?.pets.find(pet => pet.id === generationPet.value?.id) ?? null;
  if (activePage.value === "pet") {
    if (["identity", "actions"].includes(petSection.value)) return selectedProfilePet.value;
    if (petSection.value === "archives") return runtime.value?.pets.find(pet => pet.id === selectedArchivePetId.value) ?? null;
    if (petSection.value === "stories" && storyContext.value) return runtime.value?.pets.find(pet => pet.id === storyContext.value?.id) ?? null;
  }
  return currentPet.value;
});
const archivesActive = computed(() => activePage.value === "pet" && petSection.value === "archives");
const archivesVisited = ref(false);
const archivesView = ref<InstanceType<typeof ArchivesPage> | null>(null);
const memoryDirty = ref(false);
const memoryBusy = ref(false);
const pendingMemoryNavigation = ref<string | null>(null);
function discardMemoryAndContinue() {
  const page = pendingMemoryNavigation.value;
  pendingMemoryNavigation.value = null;
  archivesView.value?.discardMemoryDraft();
  memoryDirty.value = false;
  if (page) applyNavigation(page);
}
watch(archivesActive, value => { if (value) archivesVisited.value = true; }, { immediate: true });
const storyContext = ref<{ id: string; name: string; storyId?: string } | null>(null);
const storyViewKey = ref(0);
function manageArchiveStories(id: string, name: string, storyId?: string) {
  storyContext.value = { id, name, storyId };
  navigate("stories");
}
const settingsSection = ref<"appearance" | "behavior" | "patrol" | "ai" | "security" | "settings">("appearance");
type AiSettingsTab = "text" | "image" | "free";
// 返回保留进入设置前的工作区；宠物子页和故事上下文由现有状态继续持有。
const settingsReturnPage = ref("home");
let settingsReturnFocus: HTMLElement | null = null;
const windowState = ref<WindowState>({ pet_visible: true, panel_visible: true, chat_visible: false, reminder_visible: false });
const windowError = ref("");
const aiDirty = ref(false);
const aiChildModalOpen = ref(false);
const aiView = ref<InstanceType<typeof AiPage> | null>(null);
function bindAiView(instance: unknown) { aiView.value = instance as InstanceType<typeof AiPage> | null; }
const aiNavigationPending = ref(false);
const deferredNavigation = ref<string | null>(null);
type SettingsMode = "settings" | "appearance" | "behavior" | "patrol" | "security";
type SaveState = { kind: "saving" | "saved" | "error" | "dirty"; message: string };
const settingsViews = reactive<Partial<Record<SettingsMode, InstanceType<typeof SettingsPage> | null>>>({});
const settingsDirtyByMode = reactive<Partial<Record<SettingsMode, boolean>>>({});
const settingsBusyByMode = reactive<Partial<Record<SettingsMode, boolean>>>({});
const settingsStatusByMode = reactive<Partial<Record<SettingsMode, SaveState>>>({});
const settingsDirty = computed(() => Object.values(settingsDirtyByMode).some(Boolean));
const aiBusy = ref(false);
const settingsScroll = ref<HTMLElement | null>(null);
const settingsActiveId = ref("appearance");
const aiVisited = ref(false);
const securityVisited = ref(false);
let scrollFrame = 0;
let settingsJumpRevision = 0;
let settingsJumpPending = 0;
let initialSettingsTarget = "appearance";
const settingsFlushInFlight = ref(false);
const profileDirty = ref(false);
const generationPet = ref<{ id: string; name: string; intent?: GenerationIntent } | null>(null);
function openGeneration(petId: string, intent?: GenerationIntent) {
  const pet = runtime.value?.pets.find(item => item.id === petId);
  if (pet && !profileDirty.value && !formBusy.value) generationPet.value = { id: pet.id, name: pet.display_name, intent };
}
const otherFormBusy = ref(false);
const formBusy = computed({ get: () => otherFormBusy.value || aiBusy.value || Object.values(settingsBusyByMode).some(Boolean), set: value => { otherFormBusy.value = value; } });
const identityView = ref<InstanceType<typeof IdentityPage> | null>(null);
async function installStarterPet() {
  if (!isTauri() || firstPetInstalling.value || runtime.value?.pets.length !== 0) return;
  firstPetInstalling.value = true;
  formBusy.value = true;
  firstPetError.value = "";
  try {
    await invoke("install_starter_pet");
    await store.refresh();
  } catch (reason) {
    firstPetError.value = toUserFacingError(reason, "成品桌宠没有准备好，请重试。");
  } finally {
    firstPetInstalling.value = false;
    formBusy.value = false;
  }
}
function openByokSetup() {
  byokGuide.value = true;
  navigate("ai");
}
const pendingFormNavigation = ref<{ kind: "page" | "pet" | "settings"; value: string } | null>(null);
function discardFormAndContinue() {
  const pending = pendingFormNavigation.value;
  pendingFormNavigation.value = null;
  profileDirty.value = false;
  identityView.value?.restoreProfile();
  if (!pending) return;
  if (pending.kind === "settings") applySettingsItem(pending.value);
  else if (pending.kind === "pet") petSection.value = pending.value as typeof petSection.value;
  else applyNavigation(pending.value);
}

const pendingNavigation = ref<{ kind: "page" | "settings"; value: string } | null>(null);
const storyDirty = ref(false);
const pendingStoryNavigation = ref<{ kind: "page" | "pet"; value: string } | null>(null);
let unlistenNavigate: UnlistenFn | null = null;
let unlistenWindowState: UnlistenFn | null = null;
let unlistenReminderFocus: UnlistenFn | null = null;
let unlistenPrepareExit: UnlistenFn | null = null;
let unlistenCancelExit: UnlistenFn | null = null;
let unlistenSafeExitError: UnlistenFn | null = null;
let exitListenersDisposed = false;
let exitListenerRetry: ReturnType<typeof setTimeout> | undefined;
const exitPreparing = ref(false);
const exitFeedback = ref("");
const openChatExitReviewPending = ref(false);
let exitRequestId: string | null = null;
const exitPendingNavigation = ref<string | null>(null);
let exitRevocationInFlight = false;
let exitCancellationReceived = false;
let exitCheckInProgress = false;
let applicationReady = false;

function finishExitCancellation() {
  exitRequestId = null;
  exitPreparing.value = false;
  exitCancellationReceived = false;
  const page = exitPendingNavigation.value;
  if (page) {
    exitFeedback.value = "收到新的页面请求，已取消退出。";
    // 先调用 navigate，让提醒定位始终有一个守卫持有。
    navigate(page);
    exitPendingNavigation.value = null;
  } else if (activePage.value === "chat" && chatView.value?.hasExitWork) {
    // 取消事件可能先于退出应答返回；解冻后仍需让用户查看未完成的聊天。
    openChatExitReview();
  }
}

function openChatExitReview() {
  if (activePage.value === "chat") {
    if (chatView.value?.hasDialog) exitFeedback.value = "请先完成或关闭当前聊天设置。";
    else void chatView.value?.openExitDraftReview();
    return;
  }
  if (orderDialogOpen.value || formBusy.value || memoryBusy.value || generationPet.value) {
    exitFeedback.value = "请先完成当前操作，再查看聊天草稿。";
    return;
  }
  openChatExitReviewPending.value = true;
  navigate("chat");
}

async function openReminderExitReview() {
  navigate("reminders");
  await nextTick();
  if (activePage.value === "reminders") reminderView.value?.reviewDraft();
}

watch(activePage, async page => {
  if (page !== "chat" || !openChatExitReviewPending.value) return;
  openChatExitReviewPending.value = false;
  await nextTick();
  openChatExitReview();
});

async function prepareAppExit(requestId: string) {
  if (!requestId) return;
  if (exitPreparing.value || !applicationReady || !runtime.value) {
    exitFeedback.value = "还有未完成的操作或窗口尚未就绪，程序没有退出。";
    await invoke("respond_safe_exit", { requestId, ready: false }).catch(() => {});
    return;
  }
  exitRequestId = requestId;
  exitPreparing.value = true;
  exitCheckInProgress = true;
  exitFeedback.value = "";
  try {
  await nextTick();
  const active = () => exitRequestId === requestId && !exitCancellationReceived;
  const hasDialog = () => Array.from(document.querySelectorAll<HTMLElement>('[role="dialog"], [role="alertdialog"]')).some(dialog => dialog.getClientRects().length > 0);
  const hasOtherWork = () => Boolean(profileDirty.value || storyDirty.value || memoryDirty.value || generationPet.value || orderDialogOpen.value || orderBusy.value
    || formBusy.value || memoryBusy.value || settingsFlushInFlight.value || aiNavigationPending.value || pendingFormNavigation.value || pendingMemoryNavigation.value
    || pendingNavigation.value || pendingStoryNavigation.value || deferredNavigation.value || chatView.value?.hasExitWork || reminderView.value?.hasExitWork || hasDialog());
  let blocked = hasOtherWork();
  try {
    if (!blocked) {
      for (const mode of Object.keys(settingsViews) as SettingsMode[]) {
        const view = settingsViews[mode];
        if (view && !await view.flushPending()) { blocked = true; break; }
        if (!active()) return;
      }
    }
    if (!blocked && aiView.value && !await aiView.value.flushPending()) blocked = true;
  } catch { blocked = true; }
  if (!active()) return;
  if (!blocked) { await nextTick(); blocked = hasOtherWork() || settingsDirty.value || aiDirty.value; }
  if (blocked) exitFeedback.value = "还有未保存的内容或正在进行的操作，请处理后再退出。";
  try { await invoke("respond_safe_exit", { requestId, ready: !blocked }); }
  catch { blocked = true; exitFeedback.value = "暂时无法确认退出状态，请稍后重试。"; }
  if (blocked && (active() || exitRequestId === null)) {
    if (active()) { exitPreparing.value = false; exitRequestId = null; }
    if (activePage.value === "chat" && chatView.value?.hasExitWork) openChatExitReview();
  }
  } finally {
    exitCheckInProgress = false;
    if (exitRequestId === requestId && exitCancellationReceived && !exitRevocationInFlight) finishExitCancellation();
  }
}

function finishReminderFocus(noticeId: string) {
  if (reminderFocusTarget.value?.notice_id === noticeId) reminderFocusTarget.value = null;
}

function focusReminder(target: ReminderFocusTarget) {
  if (!target.notice_id || !target.todo_id) return;
  reminderFocusTarget.value = target;
  navigate("reminders");
  if (activePage.value !== "reminders" && !exitPendingNavigation.value && !deferredNavigation.value && !settingsFlushInFlight.value && !aiNavigationPending.value && !pendingMemoryNavigation.value && !pendingFormNavigation.value
    && !pendingStoryNavigation.value && !pendingNavigation.value) {
    reminderFocusTarget.value = null; // 正在保存等守卫阻止导航时，不留下会意外消费通知的旧定位。
  }
}

watch([pendingMemoryNavigation, pendingFormNavigation, pendingStoryNavigation, pendingNavigation, activePage, settingsFlushInFlight, aiNavigationPending, deferredNavigation, exitPendingNavigation], () => {
  if (activePage.value !== "reminders" && !exitPendingNavigation.value && !deferredNavigation.value && !settingsFlushInFlight.value && !aiNavigationPending.value && !pendingMemoryNavigation.value && !pendingFormNavigation.value
    && !pendingStoryNavigation.value && !pendingNavigation.value) reminderFocusTarget.value = null;
});

const navPages = ["home", "chat", "reminders", "operations", "pet", "settings"];

const defaultSettingsGroups = [
  { id: "display", label: "界面与外观", items: [
    { id: "appearance", label: "整体风格与配色", section: "appearance", icon: Palette },
    { id: "appearance-navigation", label: "工作台布局", section: "appearance", icon: PanelTop },
    { id: "appearance-font", label: "字体大小与字体", section: "appearance", icon: Type },
    { id: "appearance-corners", label: "圆角外观", section: "appearance", icon: AppWindow },
    { id: "appearance-border", label: "容器边框", section: "appearance", icon: Square },
    { id: "appearance-background", label: "自定义背景", section: "appearance", icon: Image },
    { id: "appearance-pet-size", label: "桌宠尺寸与透明度", section: "appearance", icon: Scaling },
    { id: "appearance-bubble", label: "说话气泡", section: "appearance", icon: MessageCircle },
  ] },
  { id: "pet", label: "桌宠与行为", items: [
    { id: "settings", label: "通用设置", section: "settings", icon: Settings },
    { id: "behavior", label: "桌宠行为", section: "behavior", icon: PawPrint },
    { id: "patrol", label: "桌面巡游", section: "patrol", icon: Footprints },
  ] },
  { id: "ai", label: "AI 与模型", items: [
    { id: "ai-text", label: "文字模型", section: "ai", icon: MessageSquare },
    { id: "ai-image", label: "图像生成", section: "ai", icon: Image },
    { id: "ai-free", label: "免费资源", section: "ai", icon: Star },
  ] },
  { id: "data", label: "数据与安全", items: [
    { id: "security", label: "隐私与数据", section: "security", icon: ShieldCheck },
  ] },
];
function orderByIds<T extends { id: string }>(items: T[], ids: string[]) {
  const positions = new Map(ids.map((id, index) => [id, index]));
  return [...items].sort((left, right) => (positions.get(left.id) ?? Number.MAX_SAFE_INTEGER) - (positions.get(right.id) ?? Number.MAX_SAFE_INTEGER));
}
const orderDraft = ref<SettingsOrder | null>(null);
const settingsGroups = computed(() => {
  const order = orderDraft.value ?? runtime.value?.settings.settings_order ?? { groups: [], items: [] };
  // 旧版没有“桌宠与行为”分组；升级后把它放在外观组后，保留其余旧顺序。
  const groups = [...order.groups];
  if (groups.includes("display") && !groups.includes("pet")) groups.splice(groups.indexOf("display") + 1, 0, "pet");
  return orderByIds(defaultSettingsGroups, groups).map(group => ({ ...group, items: orderByIds(group.items, order.items) }));
});
const settingsTabs = computed(() => settingsGroups.value.flatMap(group => group.items));
const activeSettingsGroup = computed(() => settingsGroups.value.find(group => group.items.some(item => item.id === settingsActiveId.value)) ?? settingsGroups.value[0]);
const settingsGroupDescriptions: Record<string, string> = {
  display: "字体、配色和普通窗口的显示方式。",
  pet: "桌宠的窗口、互动与活动习惯。",
  ai: "配置对话与图像服务，查看可用资源。",
  data: "云端使用权限、本机目录和备份恢复。",
};
const orderDialogOpen = ref(false);
const orderBusy = ref(false);
const orderError = ref("");
const orderAnnouncement = ref("");
type OrderTarget = { kind: "group" | "item"; id: string; groupId?: string };
const draggingOrder = ref<OrderTarget | null>(null);
function beginSettingsOrder() {
  if (formBusy.value || aiChildModalOpen.value || exitPreparing.value || !runtime.value || orderDialogOpen.value) return;
  orderError.value = ""; orderAnnouncement.value = "拖动手柄调整顺序，也可聚焦手柄后按上下方向键。";
  orderDialogOpen.value = true;
  void nextTick(() => document.querySelector<HTMLElement>("[data-order-handle]")?.focus());
}
function focusOrderHandle(target: OrderTarget) {
  void nextTick(() => document.querySelector<HTMLElement>(`[data-order-handle="${target.kind}-${target.id}"]`)?.focus({ preventScroll: true }));
}
function moveSettingsOrder(target: OrderTarget, direction: -1 | 1) {
  if (orderBusy.value || !orderDialogOpen.value) return;
  const groups = settingsGroups.value.map(group => ({ ...group, items: [...group.items] }));
  const rows = target.kind === "group" ? groups : groups.find(group => group.id === target.groupId)?.items;
  if (!rows) return;
  const index = rows.findIndex(row => row.id === target.id), next = index + direction;
  if (index < 0 || next < 0 || next >= rows.length) return;
  [rows[index], rows[next]] = [rows[next], rows[index]];
  void saveSettingsOrder({ groups: groups.map(group => group.id), items: groups.flatMap(group => group.items.map(item => item.id)) }, target);
}
function startSettingsOrderDrag(event: DragEvent, target: OrderTarget) {
  if (orderBusy.value) { event.preventDefault(); return; }
  draggingOrder.value = target;
  if (event.dataTransfer) { event.dataTransfer.effectAllowed = "move"; event.dataTransfer.setData("text/plain", target.id); }
}
function dropSettingsOrder(target: OrderTarget) {
  const from = draggingOrder.value; draggingOrder.value = null;
  if (!from || from.kind !== target.kind || from.groupId !== target.groupId || from.id === target.id || orderBusy.value) return;
  const groups = settingsGroups.value;
  const rows = from.kind === "group" ? groups.map(group => group.id) : groups.find(group => group.id === from.groupId)?.items.map(item => item.id);
  if (!rows) return;
  const index = rows.indexOf(from.id), destination = rows.indexOf(target.id);
  if (index < 0 || destination < 0) return;
  const [moved] = rows.splice(index, 1);
  rows.splice(destination, 0, moved);
  void saveSettingsOrder({ groups: from.kind === "group" ? rows : groups.map(group => group.id), items: groups.flatMap(group => from.kind === "item" && group.id === from.groupId ? rows : group.items.map(item => item.id)) }, from);
}
function finishSettingsOrder() {
  if (orderBusy.value || orderError.value) return;
  orderDraft.value = null; orderDialogOpen.value = false; draggingOrder.value = null;
  void nextTick(() => {
    void jumpToSettings(settingsActiveId.value);
    Array.from(document.querySelectorAll<HTMLElement>(".settings-order-open")).find(button => button.getClientRects().length > 0)?.focus({ preventScroll: true });
  });
}
async function saveSettingsOrder(order: SettingsOrder, focus?: OrderTarget) {
  if (orderBusy.value) return;
  orderDraft.value = order; orderBusy.value = true; orderError.value = "";
  try { await store.updateSettings({ settings_order: order }); orderDraft.value = null; orderAnnouncement.value = "目录顺序已保存，右侧内容已同步。"; }
  catch (reason) { orderError.value = toUserFacingError(reason, "目录顺序未保存，请重试。"); }
  finally { orderBusy.value = false; if (focus) focusOrderHandle(focus); }
}
const selectedSettingsItem = computed(() => settingsActiveId.value);
const settingsModeLabels: Record<SettingsMode, string> = { appearance: "外观设置", settings: "通用设置", behavior: "桌宠行为", patrol: "桌面巡游", security: "隐私与数据" };
const failedSettings = computed(() => {
  const entry = (Object.entries(settingsStatusByMode) as Array<[SettingsMode, SaveState | undefined]>).find(([, value]) => value?.kind === "error");
  return entry ? { mode: entry[0], message: entry[1]?.message || "设置未保存，请检查后重试" } : null;
});
const settingsStatus = computed(() => {
  const values = Object.values(settingsStatusByMode);
  const failed = failedSettings.value;
  if (failed) return `${settingsModeLabels[failed.mode]}：${failed.message}`;
  if (aiDirty.value) return "AI 配置有未完成的修改";
  if (values.some(value => value?.kind === "saving")) return "正在保存设置…";
  if (values.some(value => value?.kind === "dirty")) return "设置修改尚未保存";
  return "更改自动保存";
});
const settingsStatusIsError = computed(() => Boolean(failedSettings.value));
const settingsWindowMaximized = ref(false);
async function settingsWindowAction(action: "minimize" | "maximize" | "close" | "drag") {
  if (!isTauri()) return;
  try {
    const window = getCurrentWindow();
    if (action === "minimize") await window.minimize();
    else if (action === "maximize") { await window.toggleMaximize(); settingsWindowMaximized.value = await window.isMaximized(); }
    else if (action === "close") await window.close();
    else await window.startDragging();
  } catch (reason) { windowError.value = toUserFacingError(reason, "窗口操作没有完成，请重试。"); }
}
function settingsTitleDrag(event: MouseEvent) {
  if (event.button === 0 && event.detail === 1 && !(event.target as HTMLElement).closest("button")) void settingsWindowAction("drag");
}
function bindSettingsView(mode: SettingsMode, instance: unknown) {
  settingsViews[mode] = instance as InstanceType<typeof SettingsPage> | null;
}
const settingsAnchors: Record<string, string> = {
  appearance: "settings-theme", "appearance-navigation": "settings-navigation", "appearance-font": "settings-font",
  "appearance-corners": "settings-corners", "appearance-border": "settings-borders", "appearance-background": "settings-background",
  "appearance-pet-size": "settings-pet-size", "appearance-bubble": "settings-bubble", settings: "settings-general",
  behavior: "settings-behavior", patrol: "settings-patrol", security: "settings-security", "ai-text": "settings-ai-text", "ai-image": "settings-ai-image", "ai-free": "settings-ai-free",
};
function settingsGroupOrderStyle(groupId: string) {
  const ids = settingsGroups.value.find(group => group.id === groupId)?.items.map(item => item.id) ?? [];
  return Object.fromEntries(ids.map((id, index) => [`--setting-order-${settingsAnchors[id]}`, String(index)]));
}
function settingsGroupSectionOrder(groupId: string) {
  return settingsGroups.value.find(group => group.id === groupId)?.items.map(item => settingsAnchors[item.id]) ?? [];
}
function revealSettingsDirectoryItem() {
  const directory = document.querySelector<HTMLElement>(".v4-settings-categories");
  const selected = directory?.querySelector<HTMLElement>('[aria-current="location"]');
  if (!directory || !selected || !directory.getClientRects().length) return;
  const viewport = directory.getBoundingClientRect(), item = selected.getBoundingClientRect();
  if (item.top < viewport.top) directory.scrollTop -= viewport.top - item.top;
  else if (item.bottom > viewport.bottom) directory.scrollTop += item.bottom - viewport.bottom;
}
watch(settingsActiveId, revealSettingsDirectoryItem, { flush: "post" });
function settingsStickyInset() {
  return activeSettingsGroup.value.id === "ai" ? document.querySelector<HTMLElement>('[data-settings-group-page="ai"] .ai-center-feedback')?.offsetHeight ?? 0 : 0;
}
function trackSettingsScroll() {
  if (scrollFrame) cancelAnimationFrame(scrollFrame);
  const groupId = activeSettingsGroup.value.id;
  scrollFrame = requestAnimationFrame(() => {
    scrollFrame = 0;
    const scroller = settingsScroll.value;
    if (!scroller || activePage.value !== "settings" || activeSettingsGroup.value.id !== groupId || orderDialogOpen.value || settingsJumpPending) return;
    const top = scroller.getBoundingClientRect().top + settingsStickyInset();
    const entries = activeSettingsGroup.value.items
      .map(item => ({ item, node: document.getElementById(settingsAnchors[item.id]) }))
      .filter((entry): entry is { item: typeof settingsTabs.value[number]; node: HTMLElement } => Boolean(entry.node?.getClientRects().length))
      .sort((a, b) => a.node.getBoundingClientRect().top - b.node.getBoundingClientRect().top);
    const current = entries.find(entry => entry.node.getBoundingClientRect().bottom > top + 80) ?? entries[entries.length - 1];
    if (current) { settingsActiveId.value = current.item.id; settingsSection.value = current.item.section as typeof settingsSection.value; }
  });
}
async function jumpToSettings(id: string) {
  const item = settingsTabs.value.find(option => option.id === id);
  if (!item) return;
  const revision = ++settingsJumpRevision;
  settingsJumpPending = revision;
  if (scrollFrame) { cancelAnimationFrame(scrollFrame); scrollFrame = 0; }
  settingsActiveId.value = id;
  settingsSection.value = item.section as typeof settingsSection.value;
  if (item.section === "ai") aiVisited.value = true;
  if (item.section === "security") securityVisited.value = true;
  try {
    await nextTick();
    const view = aiView.value;
    if (item.section === "ai") {
      await view?.whenReady();
      await nextTick();
      // 新表单的字号由全局观察器在下一帧校正，等布局稳定后再计算锚点。
      await new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
    }
    if (revision !== settingsJumpRevision || activePage.value !== "settings" || settingsActiveId.value !== id || (item.section === "ai" && view !== aiView.value)) return;
    if (activeSettingsGroup.value.items[0]?.id === id && settingsScroll.value) settingsScroll.value.scrollTop = 0;
    else {
      document.getElementById(settingsAnchors[id])?.scrollIntoView({ block: "start", behavior: "auto" });
      if (settingsScroll.value) settingsScroll.value.scrollTop = Math.max(0, settingsScroll.value.scrollTop - settingsStickyInset());
    }
    revealSettingsDirectoryItem();
  } finally { if (settingsJumpPending === revision) settingsJumpPending = 0; }
}

function applyNavigation(page: string) {
  if (page === "minimal" || page === "full") { void changeMinimalMode(page === "minimal"); return; }
  // 外部显式打开提醒或管理页时暂时展开，不改变用户保存的模式偏好。
  if (minimalModeBusy.value || (minimalMode.value && page !== "chat")) minimalRevision++;
  if (minimalMode.value && page !== "chat") { minimalMode.value = false; void syncMinimalWindow(false); }
  if (page === "stories") storyContext.value = null;
  const petPages = new Set(["identity", "actions", "archives", "stories", "create-first-pet"]);
  const settingPages = new Set(["appearance", "behavior", "patrol", "ai", "security"]);
  const enteringSettings = (page === "settings" || settingPages.has(page)) && activePage.value !== "settings";
  const returningFromSettings = activePage.value === "settings" && page === settingsReturnPage.value;
  if (enteringSettings) {
    settingsReturnPage.value = activePage.value;
    const focused = document.activeElement;
    settingsReturnFocus = focused instanceof HTMLElement && focused.matches(".stitch-settings") ? focused : null;
    initialSettingsTarget = page === "settings" ? "appearance" : page === "ai" ? "ai-text" : page;
    settingsActiveId.value = initialSettingsTarget;
    aiVisited.value = false; securityVisited.value = false;
    for (const key of Object.keys(settingsStatusByMode) as SettingsMode[]) delete settingsStatusByMode[key];
  }
  if (petPages.has(page)) {
    petSection.value = page === "create-first-pet" ? "identity" : page as typeof petSection.value;
    activePage.value = "pet";
    if (page === "create-first-pet") void nextTick(() => identityView.value?.openCreate());
  } else if (settingPages.has(page)) {
    settingsSection.value = page as typeof settingsSection.value;
    activePage.value = "settings";
  } else if (navPages.includes(page)) {
    activePage.value = page;
  } else {
    activePage.value = "home";
  }
  if (enteringSettings && runtime.value) void nextTick(() => jumpToSettings(initialSettingsTarget));
  else if (activePage.value === "settings" && settingPages.has(page)) void nextTick(() => jumpToSettings(page === "ai" ? "ai-text" : page));
  if (returningFromSettings && settingsReturnFocus) {
    const target = settingsReturnFocus;
    settingsReturnFocus = null;
    void nextTick(() => { if (target.isConnected) target.focus(); else document.querySelector<HTMLElement>(".stitch-settings")?.focus(); });
  }
}

watch([activePage, () => Boolean(runtime.value)], ([page, ready], [previousPage, wasReady]) => {
  if (page === "settings" && ready && (previousPage !== "settings" || !wasReady)) void nextTick(() => jumpToSettings(initialSettingsTarget));
});

async function changeMinimalMode(next: boolean) {
  if (minimalModeBusy.value || !runtime.value) return;
  if (activePage.value === "chat" && chatView.value?.hasDialog) {
    minimalModeMessage.value = "请先完成或关闭当前聊天设置。"; return;
  }
  const request = ++minimalRevision;
  minimalModeBusy.value = true; minimalModeMessage.value = "";
  try {
    await store.updateSettings({ panel_minimal: next });
  } catch (reason) {
    // 窗口状态应用可能在设置写盘后失败，先回读确认实际保存结果。
    try {
      const summary = await runtimeApi.getRuntimeSummary();
      if (summary.settings.panel_minimal !== next) throw reason;
      await store.refresh();
      minimalModeMessage.value = "模式已保存，但窗口状态未能同步，请检查窗口显示。";
    } catch {
      minimalModeMessage.value = toUserFacingError(reason, "模式没有保存，请重试。"); return;
    }
  } finally { minimalModeBusy.value = false; }
  if (request !== minimalRevision) return;
  minimalMode.value = next;
  if (next) activePage.value = "chat";
  void syncMinimalWindow(next, !next);
}

async function flushSettingsBeforeNavigation(target: { kind: "page" | "settings"; value: string }) {
  if (settingsFlushInFlight.value) return;
  settingsFlushInFlight.value = true;
  try {
    for (const mode of Object.keys(settingsViews) as SettingsMode[]) {
      const view = settingsViews[mode];
      if (view && settingsDirtyByMode[mode] && !await view.flushPending()) {
        if (target.value === "chat") openChatExitReviewPending.value = false;
        await jumpToSettings(mode === "appearance" ? "appearance" : mode);
        return;
      }
    }
    await nextTick();
    if (activePage.value !== "settings") return;
    if (target.kind === "page") navigate(target.value); else selectSettingsItem(target.value);
  } finally { settingsFlushInFlight.value = false; }
}

async function flushAiBeforeNavigation(target: { kind: "page" | "settings"; value: string }) {
  if (aiNavigationPending.value || !aiView.value) return;
  const view = aiView.value;
  aiNavigationPending.value = true;
  try {
    const saved = await view.flushPending();
    await nextTick();
    if (view !== aiView.value || activePage.value !== "settings") return;
    if (!saved) { pendingNavigation.value = target; return; }
    if (target.kind === "page") navigate(target.value); else selectSettingsItem(target.value);
  } finally { aiNavigationPending.value = false; }
}

function navigate(page: string) {
  if (page !== "chat") openChatExitReviewPending.value = false;
  if (exitPreparing.value && exitRequestId) {
    if (page === "reminders" || exitPendingNavigation.value !== "reminders") exitPendingNavigation.value = page;
    if (!exitRevocationInFlight) {
      const requestId = exitRequestId;
      exitRevocationInFlight = true;
      void invoke("respond_safe_exit", { requestId, ready: false }).then(() => {
        exitRevocationInFlight = false;
        if (exitRequestId === requestId) {
          exitCancellationReceived = true;
          if (!exitCheckInProgress) finishExitCancellation();
        }
      }).catch(() => {
        exitRevocationInFlight = false;
        if (exitRequestId === requestId && exitCancellationReceived && !exitCheckInProgress) finishExitCancellation();
      });
    }
    return;
  }
  // AI 子弹层由 Teleport 显示在更高层；先等待它关闭，再处理外部提醒或导航。
  if (activePage.value === "settings" && aiChildModalOpen.value && page !== "settings") {
    if (page === "reminders" || deferredNavigation.value !== "reminders") deferredNavigation.value = page;
    if (page === "chat" && deferredNavigation.value !== "chat") openChatExitReviewPending.value = false;
    return;
  }
  if (orderDialogOpen.value || formBusy.value || memoryBusy.value || generationPet.value) return;
  if (activePage.value === "settings" && ["settings", "appearance", "behavior", "patrol", "ai", "security"].includes(page)) { applyNavigation(page); return; }
  if (archivesActive.value && memoryDirty.value && page !== "archives") {
    pendingMemoryNavigation.value = page; return;
  }
  // 重复打开故事入口时保留当前档案与草稿，避免退回正在陪伴的宠物。
  if (page === "stories" && activePage.value === "pet" && petSection.value === "stories") return;
  if (activePage.value === "settings" && settingsDirty.value && page !== "settings") {
    void flushSettingsBeforeNavigation({ kind: "page", value: page }); return;
  }
  if (activePage.value === "pet" && profileDirty.value && page !== "pet" && page !== "identity") {
    pendingFormNavigation.value = { kind: "page", value: page }; return;
  }
  if (activePage.value === "pet" && petSection.value === "stories" && storyDirty.value && page !== "pet" && page !== "stories") {
    pendingStoryNavigation.value = { kind: "page", value: page };
    return;
  }
  if (activePage.value === "settings" && aiDirty.value && page !== "settings") {
    void flushAiBeforeNavigation({ kind: "page", value: page });
    return;
  }
  applyNavigation(page);
}

watch([aiChildModalOpen, formBusy, memoryBusy, generationPet, orderDialogOpen, exitPreparing], () => {
  if (!deferredNavigation.value || aiChildModalOpen.value || formBusy.value || memoryBusy.value || generationPet.value || orderDialogOpen.value || exitPreparing.value) return;
  void nextTick(() => {
    if (!deferredNavigation.value || aiChildModalOpen.value || formBusy.value || memoryBusy.value || generationPet.value || orderDialogOpen.value || exitPreparing.value || !applicationReady) return;
    const page = deferredNavigation.value;
    deferredNavigation.value = null;
    navigate(page);
  });
}, { flush: "post" });

function applySettingsItem(id: string) {
  const item = settingsTabs.value.find(option => option.id === id);
  if (!item) return;
  void jumpToSettings(id);
}

function requestAiSection(tab: AiSettingsTab) {
  if (activePage.value !== "settings" || activeSettingsGroup.value.id !== "ai" || aiChildModalOpen.value || orderDialogOpen.value || exitPreparing.value) return;
  void jumpToSettings(`ai-${tab}`);
}
function selectSettingsGroup(id: string) {
  const group = settingsGroups.value.find(option => option.id === id);
  if (!group) return;
  selectSettingsItem(group.items.find(item => item.id === settingsActiveId.value)?.id ?? group.items[0]?.id ?? "");
}

function selectSettingsItem(id: string) {
  if (formBusy.value || orderDialogOpen.value || aiChildModalOpen.value || exitPreparing.value || settingsFlushInFlight.value || aiNavigationPending.value) return;
  const item = settingsTabs.value.find(option => option.id === id);
  if (!item) return;
  // 同屏目录仅滚动或切换同一 AI 实例的页签，不卸载设置草稿。
  applySettingsItem(id);
}
async function showFailedSettings() {
  const failed = failedSettings.value;
  if (!failed || formBusy.value || orderDialogOpen.value || aiChildModalOpen.value || exitPreparing.value || settingsFlushInFlight.value || aiNavigationPending.value) return;
  const revision = settingsJumpRevision + 1;
  await jumpToSettings(failed.mode);
  if (revision !== settingsJumpRevision || activePage.value !== "settings" || settingsActiveId.value !== failed.mode || settingsStatusByMode[failed.mode]?.kind !== "error") return;
  settingsViews[failed.mode]?.focusStatus();
}

function discardAiDraftAndContinue() {
  const pending = pendingNavigation.value;
  if (!pending) return;
  pendingNavigation.value = null;
  aiDirty.value = false;
  if (pending.kind === "settings") applySettingsItem(pending.value);
  else applyNavigation(pending.value);
}

function discardStoryDraftAndContinue() {
  const pending = pendingStoryNavigation.value;
  if (!pending) return;
  pendingStoryNavigation.value = null;
  // 明确放弃时销毁旧编辑实例；只有没有草稿的设置切换才保留故事视图。
  storyViewKey.value++;
  storyDirty.value = false;
  if (pending.kind === "pet") petSection.value = pending.value as typeof petSection.value;
  else applyNavigation(pending.value);
}

async function registerExitListeners() {
  let cancel: UnlistenFn | undefined;
  let error: UnlistenFn | undefined;
  let prepare: UnlistenFn | undefined;
  try {
      cancel = await listen<{ requestId: string }>("cancel-app-exit", ({ payload }) => {
        if (payload.requestId !== exitRequestId) return;
        if (exitRevocationInFlight || exitCheckInProgress) exitCancellationReceived = true;
        else finishExitCancellation();
      });
      if (exitListenersDisposed) { cancel(); return; }
      error = await listen<string>("safe-exit-error", ({ payload }) => {
        exitFeedback.value = payload || "有未完成的操作，程序没有退出。请处理后重试。";
      });
      if (exitListenersDisposed) { error(); cancel(); return; }
      prepare = await listen<{ requestId: string }>("prepare-app-exit", ({ payload }) => { void prepareAppExit(payload.requestId); });
      if (exitListenersDisposed) { prepare(); error(); cancel(); return; }
      unlistenCancelExit = cancel;
      unlistenSafeExitError = error;
      unlistenPrepareExit = prepare;
      if (exitFeedback.value === "安全退出状态暂不可用，请稍后重试。") exitFeedback.value = "";
  } catch {
    prepare?.(); error?.(); cancel?.();
    if (!exitListenersDisposed) {
      exitFeedback.value = "安全退出状态暂不可用，请稍后重试。";
      exitListenerRetry = setTimeout(() => { void registerExitListeners(); }, 2000);
    }
  }
}

onMounted(async () => {
  if (isTauri()) void registerExitListeners();
  const requestedPage = new URLSearchParams(window.location.search).get("page");
  if (requestedPage) applyNavigation(requestedPage);
  await store.initialize();
  applicationReady = true;
  if (!requestedPage && runtime.value?.settings.panel_minimal) {
    minimalMode.value = true;
    activePage.value = "chat";
    void syncMinimalWindow(true);
  }
  try {
    windowState.value = await runtimeApi.getWindowState();
  } catch (reason) {
    windowError.value = toUserFacingError(reason, "窗口状态暂时无法读取。");
  }
  if (isTauri()) {
    try {
      const window = getCurrentWindow();
      settingsWindowMaximized.value = await window.isMaximized();
      unlistenSettingsResize = await window.onResized(() => { void window.isMaximized().then(value => { settingsWindowMaximized.value = value; }).catch(() => {}); });
      unlistenWindowFocus = await window.onFocusChanged(({ payload: focused }) => {
        if (focused && deferredGeometry) void syncMinimalWindow(deferredGeometry.minimal, deferredGeometry.explicitFull);
      });
      unlistenWindowMoved = await window.onMoved(() => { if (minimalMode.value) void syncMinimalWindow(true); });
      if (deferredGeometry && await window.isFocused()) void syncMinimalWindow(deferredGeometry.minimal, deferredGeometry.explicitFull);
    } catch { minimalModeMessage.value = "窗口焦点状态不可用，尺寸可能需要手动调整。"; }
    unlistenNavigate = await listen<string>("navigate-page", ({ payload }) => navigate(payload));
    unlistenReminderFocus = await listen<ReminderFocusTarget>("focus-reminder", ({ payload }) => focusReminder(payload));
    unlistenWindowState = await listen<WindowState>("window-state-changed", ({ payload }) => {
      windowState.value = payload;
    });
  }
});

onBeforeUnmount(() => {
  applicationReady = false;
  exitListenersDisposed = true;
  if (exitListenerRetry) clearTimeout(exitListenerRetry);
  unlistenPrepareExit?.();
  unlistenCancelExit?.();
  unlistenSafeExitError?.();
  if (scrollFrame) cancelAnimationFrame(scrollFrame);
  unlistenNavigate?.();
  unlistenWindowState?.();
  unlistenReminderFocus?.();
  unlistenWindowFocus?.();
  unlistenWindowMoved?.();
  unlistenSettingsResize?.();
  store.dispose();
});
</script>

<template>
  <div class="stitch-panel-frame stitch-ui desktop-v4" :class="{ 'is-minimal': minimalMode }" :data-navigation="panelNavigation" :data-active-page="activePage" :inert="exitPreparing || undefined">
    <StitchWindowBar v-if="activePage !== 'settings'" :pet-name="titlebarPet?.display_name" :pet="titlebarPet" :manifest="manifest?.pet.id === titlebarPet?.id ? manifest : null" :chat="activePage === 'chat'" :minimal="minimalMode" :minimal-preferred="runtime?.settings.panel_minimal" :mode-busy="minimalModeBusy" desktop-v4 :navigation="panelNavigation" :active="corePage" :secondary-label="secondaryPageLabel" @navigate="navigate" @chat-settings="openChatSettings" />
    <div v-if="minimalModeMessage" class="minimal-mode-feedback" role="status"><button v-if="minimalModeSizeWarning && !minimalMode" type="button" @click="navigate('minimal')">返回极简模式</button><span>{{ minimalModeMessage }}</span><button type="button" @click="minimalModeMessage = ''">关闭</button></div>
    <div v-if="exitFeedback" class="minimal-mode-feedback" role="alert"><span>{{ exitFeedback }}</span><button v-if="chatView?.hasExitWork && activePage !== 'chat'" type="button" @click="openChatExitReview">查看聊天草稿</button><button v-if="reminderView?.hasCreateDraft" type="button" :disabled="exitPreparing" @click="openReminderExitReview">查看提醒草稿</button><button type="button" @click="exitFeedback = ''; openChatExitReviewPending = false">关闭</button></div>
    <div class="v4-body">
    <StitchNav v-if="!minimalMode && panelNavigation === 'left' && activePage !== 'settings'" :active="corePage" desktop-v4 position="left" @navigate="navigate" />
    <main class="stitch-workspace">
      <ChatExperience v-if="chatVisited" v-show="activePage === 'chat'" ref="chatView" desktop-v4 :minimal="minimalMode" @navigate="navigate" />
      <template v-if="activePage === 'home'">
        <div v-if="loading && !runtime" class="stitch-page-state" role="status">正在读取陪伴状态…</div>
        <div v-else-if="!runtime" class="stitch-page-state" role="alert"><strong>暂时无法读取陪伴状态</strong><p>{{ error }}</p><button type="button" @click="store.refresh">重新读取</button></div>
        <HomePage v-else-if="manifest" :runtime="runtime" :manifest="manifest" :pet-visible="windowState.pet_visible" @navigate="navigate" />
        <section v-else-if="!runtime.current_pet && runtime.pets.length === 0" class="first-pet" aria-labelledby="first-pet-title" :aria-busy="firstPetInstalling">
          <div class="first-pet-heading">
            <h1 id="first-pet-title">迎接你的第一只桌宠</h1>
            <p>可以直接开始陪伴，也可以配置自己的云端服务来制作。</p>
          </div>
          <div class="first-pet-options">
            <section class="first-pet-option">
              <PawPrint :size="22" aria-hidden="true" />
              <h2>离线陪伴</h2>
              <p>从原创示例开始，待机、左右移动、挥爪和跳跃都已备好。</p>
              <button class="first-pet-primary" type="button" :disabled="formBusy || !isTauri()" @click="installStarterPet">{{ firstPetInstalling ? "正在准备桌宠…" : "先用成品桌宠" }}</button>
            </section>
            <section class="first-pet-option">
              <Image :size="22" aria-hidden="true" />
              <h2>云端制作</h2>
              <p>配置通义千问和魔搭账号的凭据，即可准备云端制作，无需安装本机模型。</p>
              <button type="button" :disabled="formBusy" @click="openByokSetup">用自己的密钥制作</button>
            </section>
          </div>
          <p v-if="firstPetError" class="first-pet-error" role="alert">{{ firstPetError }}</p>
          <div class="first-pet-utilities">
            <button type="button" :disabled="formBusy" @click="navigate('pet')">导入或管理素材</button>
            <button type="button" :disabled="formBusy" @click="navigate('security')">恢复备份</button>
          </div>
        </section>
        <div v-else-if="!runtime.current_pet" class="stitch-page-state"><strong>继续准备你的桌宠</strong><p>选择已有宠物或继续准备草稿。</p><button type="button" @click="navigate('pet')">管理宠物</button><button type="button" @click="navigate('security')">恢复备份</button></div>
        <div v-else class="stitch-page-state" role="alert"><strong>宠物形象暂时没有加载出来</strong><p>{{ manifestError }}</p><button type="button" @click="store.refresh">重新读取素材</button><button type="button" @click="navigate('pet')">管理宠物</button></div>
      </template>
      <ReminderManager v-if="remindersVisited" v-show="activePage === 'reminders'" ref="reminderView" :active="activePage === 'reminders'" :focus-target="reminderFocusTarget" @focus-finished="finishReminderFocus" />
      <template v-if="activePage === 'pet' && ['identity', 'actions'].includes(petSection)">
        <IdentityPage v-if="runtime" ref="identityView" :runtime="runtime" :manifest="manifest" :initial-tab="petSection" :initial-pet-id="selectedProfilePet?.id" @selected-pet-changed="selectedProfilePet = $event" @switched="store.refresh" @dirty-changed="profileDirty = $event" @busy-changed="formBusy = $event" @navigate="navigate" @generate="openGeneration" />
        <div v-else class="stitch-page-state" :role="loading ? 'status' : 'alert'"><p>{{ loading ? '正在读取宠物资料…' : error }}</p><button v-if="!loading" type="button" @click="store.refresh">重新读取</button></div>
      </template>
      <section v-if="activePage === 'settings'" class="stitch-settings-workspace v4-settings is-continuous">
        <header class="v4-settings-heading" @mousedown="settingsTitleDrag" @dblclick.self="settingsWindowAction('maximize')">
          <button type="button" :disabled="formBusy" @click="navigate(settingsReturnPage)"><ArrowLeft :size="14" />返回</button>
          <strong>设置</strong>
          <span class="settings-save-state" :class="{ 'is-error': settingsStatusIsError }" :role="settingsStatusIsError ? 'alert' : 'status'" :title="settingsStatus"><Check v-if="!settingsStatusIsError" :size="14" />{{ settingsStatus }}</span>
          <button v-if="failedSettings" class="settings-status-action" type="button" :disabled="formBusy || orderDialogOpen || aiChildModalOpen || exitPreparing || settingsFlushInFlight || aiNavigationPending" :aria-label="`查看并处理${settingsModeLabels[failedSettings.mode]}的问题`" @click="showFailedSettings">查看处理</button>
          <div class="settings-window-controls">
            <button type="button" title="最小化" aria-label="最小化" :disabled="!isTauri()" @click="settingsWindowAction('minimize')"><svg width="11" height="1" viewBox="0 0 11 1" fill="currentColor" aria-hidden="true"><rect width="11" height="1" /></svg></button>
            <button type="button" :title="settingsWindowMaximized ? '还原' : '最大化'" :aria-label="settingsWindowMaximized ? '还原' : '最大化'" :disabled="!isTauri()" @click="settingsWindowAction('maximize')"><Copy v-if="settingsWindowMaximized" :size="11" :stroke-width="1" /><svg v-else width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1" aria-hidden="true"><rect x="0.5" y="0.5" width="9" height="9" /></svg></button>
            <button class="settings-window-close" type="button" title="关闭并隐藏" aria-label="关闭并隐藏" :disabled="!isTauri()" @click="settingsWindowAction('close')"><svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1.2" aria-hidden="true"><path d="m1 1 8 8M9 1 1 9" /></svg></button>
          </div>
        </header>
        <div class="v4-settings-body" :class="{ 'is-ordering': orderDialogOpen }">
          <aside class="v4-settings-directory">
            <div class="settings-directory-title"><h1>设置中心</h1><p>按你的习惯安排工作台。</p></div>
            <nav class="v4-settings-categories" :class="{ 'is-ordering': orderDialogOpen }" aria-label="设置目录">
              <div v-for="group in settingsGroups" :key="group.id" class="v4-settings-group">
                <div class="settings-group-order-heading" @dragover.prevent @drop.prevent.stop="dropSettingsOrder({ kind: 'group', id: group.id })">
                  <button v-if="orderDialogOpen" class="settings-order-handle" type="button" :data-order-handle="`group-${group.id}`" :disabled="orderBusy" :draggable="!orderBusy" :aria-label="`调整${group.label}分组顺序`" aria-describedby="settings-order-help" aria-keyshortcuts="ArrowUp ArrowDown" @dragstart="startSettingsOrderDrag($event, { kind: 'group', id: group.id })" @dragend="draggingOrder = null" @keydown.up.prevent.stop="moveSettingsOrder({ kind: 'group', id: group.id }, -1)" @keydown.down.prevent.stop="moveSettingsOrder({ kind: 'group', id: group.id }, 1)"><GripVertical :size="15" aria-hidden="true" /></button>
                  <button class="settings-category-link" type="button" :class="{ 'is-current-group': activeSettingsGroup.id === group.id }" :aria-label="`打开${group.label}`" :aria-current="activeSettingsGroup.id === group.id ? 'true' : undefined" :disabled="formBusy || orderDialogOpen || aiChildModalOpen || exitPreparing" @click="selectSettingsGroup(group.id)">{{ group.label }}</button>
                </div>
                <div v-for="item in group.items" :key="item.id" class="settings-directory-row" @dragover.prevent @drop.prevent.stop="dropSettingsOrder({ kind: 'item', id: item.id, groupId: group.id })">
                  <button v-if="orderDialogOpen" class="settings-order-handle" type="button" :data-order-handle="`item-${item.id}`" :disabled="orderBusy" :draggable="!orderBusy" :aria-label="`调整${item.label}顺序`" aria-describedby="settings-order-help" aria-keyshortcuts="ArrowUp ArrowDown" @dragstart="startSettingsOrderDrag($event, { kind: 'item', id: item.id, groupId: group.id })" @dragend="draggingOrder = null" @keydown.up.prevent.stop="moveSettingsOrder({ kind: 'item', id: item.id, groupId: group.id }, -1)" @keydown.down.prevent.stop="moveSettingsOrder({ kind: 'item', id: item.id, groupId: group.id }, 1)"><GripVertical :size="15" aria-hidden="true" /></button>
                  <button class="settings-directory-link" type="button" :disabled="formBusy || orderDialogOpen || aiChildModalOpen || exitPreparing" :class="{ active: selectedSettingsItem === item.id }" :aria-current="selectedSettingsItem === item.id ? 'location' : undefined" @click="selectSettingsItem(item.id)"><component :is="item.icon" :size="16" aria-hidden="true" /><span>{{ item.label }}</span></button>
                </div>
              </div>
            </nav>
            <div v-if="orderDialogOpen" class="settings-order-toolbar">
              <p id="settings-order-help">拖动手柄，或用上下方向键调整。更改自动保存。</p>
              <p v-if="orderError" class="settings-order-error" role="alert">{{ orderError }}</p>
              <div v-if="orderError" class="settings-order-recovery"><button type="button" :disabled="orderBusy || !orderDraft" @click="orderDraft && saveSettingsOrder(orderDraft)">重试保存</button><button type="button" :disabled="orderBusy" @click="orderDraft = null; orderError = ''; orderAnnouncement = '已撤销未保存的顺序';">撤销未保存调整</button></div>
              <div class="settings-order-toolbar-actions"><button class="settings-order-reset" type="button" :disabled="orderBusy" @click="saveSettingsOrder({ groups: defaultSettingsGroups.map(group => group.id), items: defaultSettingsGroups.flatMap(group => group.items.map(item => item.id)) })"><RotateCcw :size="13" aria-hidden="true" />恢复默认</button><button class="settings-order-done" type="button" :disabled="orderBusy || Boolean(orderError)" @click="finishSettingsOrder"><Check :size="14" aria-hidden="true" />{{ orderBusy ? '正在保存…' : '完成' }}</button></div>
            </div>
            <button v-else class="settings-order-open" type="button" :disabled="formBusy || !runtime" @click="beginSettingsOrder"><GripVertical :size="14" aria-hidden="true" />调整顺序</button>
            <span class="settings-order-announcement" role="status">{{ orderAnnouncement }}</span>
          </aside>
          <div class="v4-settings-content">
            <div class="v4-settings-compact"><AppSelect label="设置分类" variant="stitch" :model-value="selectedSettingsItem" :options="settingsTabs" :disabled="formBusy || orderDialogOpen || aiChildModalOpen || exitPreparing" @update:model-value="selectSettingsItem" /><button class="settings-order-open is-compact" type="button" :disabled="formBusy || aiChildModalOpen || exitPreparing || !runtime" @click="beginSettingsOrder"><GripVertical :size="14" aria-hidden="true" />调整顺序</button></div>
            <div v-if="runtime" ref="settingsScroll" class="v4-settings-scroll" @scroll.passive="trackSettingsScroll">
              <section v-for="group in settingsGroups" v-show="activeSettingsGroup.id === group.id" :key="group.id" class="settings-category-page" :data-settings-group-page="group.id" :aria-labelledby="`settings-category-${group.id}`">
                <header class="settings-category-page-heading"><h2 :id="`settings-category-${group.id}`">{{ group.label }}</h2><p>{{ settingsGroupDescriptions[group.id] }}</p></header>
                <SettingsPage v-if="group.id === 'display'" :ref="instance => bindSettingsView('appearance', instance)" :style="settingsGroupOrderStyle('display')" :section-order="settingsGroupSectionOrder('display')" mode="appearance" continuous :active="activePage === 'settings' && activeSettingsGroup.id === 'display'" :settings="runtime.settings" :advanced="runtime.settings.panel_advanced" @dirty-changed="settingsDirtyByMode.appearance = $event" @busy-changed="settingsBusyByMode.appearance = $event" @status-changed="settingsStatusByMode.appearance = $event" @saved="store.refresh" />
                <template v-else-if="group.id === 'pet'">
                  <div v-for="item in group.items" :id="settingsAnchors[item.id]" :key="item.id" class="settings-continuous-group">
                    <SettingsPage :ref="instance => bindSettingsView(item.id as SettingsMode, instance)" :mode="item.id as SettingsMode" continuous :active="activePage === 'settings' && activeSettingsGroup.id === 'pet'" :settings="runtime.settings" :advanced="runtime.settings.panel_advanced" @dirty-changed="settingsDirtyByMode[item.id as SettingsMode] = $event" @busy-changed="settingsBusyByMode[item.id as SettingsMode] = $event" @status-changed="settingsStatusByMode[item.id as SettingsMode] = $event" @saved="store.refresh" />
                  </div>
                </template>
                <div v-else-if="group.id === 'ai'" id="settings-ai" class="settings-continuous-group settings-ai-group">
                  <AiPage v-if="aiVisited" :ref="bindAiView" :style="settingsGroupOrderStyle('ai')" :section-order="settingsGroupSectionOrder('ai')" :onboarding="byokGuide && runtime.pets.length === 0" continuous hide-tabs @section-requested="requestAiSection" @usage-settings-requested="selectSettingsItem('security')" @chat-requested="navigate('chat')" @start-maker="navigate('create-first-pet')" @dirty-changed="aiDirty = $event" @busy-changed="aiBusy = $event" @modal-open-changed="aiChildModalOpen = $event" />
                  <button v-else class="settings-load-section" type="button" @click="aiVisited = true">打开 AI 与模型设置</button>
                </div>
                <div v-else-if="group.id === 'data'" id="settings-security" class="settings-continuous-group">
                  <SettingsPage v-if="securityVisited" :ref="instance => bindSettingsView('security', instance)" mode="security" continuous :active="activePage === 'settings' && activeSettingsGroup.id === 'data'" :settings="runtime.settings" :advanced="runtime.settings.panel_advanced" :notes="runtime.checks.notes" @dirty-changed="settingsDirtyByMode.security = $event" @busy-changed="settingsBusyByMode.security = $event" @status-changed="settingsStatusByMode.security = $event" @saved="store.refresh" />
                  <button v-else class="settings-load-section" type="button" @click="securityVisited = true">打开隐私与数据设置</button>
                </div>
              </section>
            </div>
            <div v-else class="stitch-page-state" :role="loading ? 'status' : 'alert'"><p>{{ loading ? '正在读取设置…' : error }}</p><button v-if="!loading" type="button" @click="store.refresh">重新读取</button></div>
          </div>
        </div>
      </section>
      <ArchivesPage v-if="archivesVisited && runtime" ref="archivesView" v-show="archivesActive" :current-pet-id="runtime.current_pet_id" :active="archivesActive" @selected-pet-changed="selectedArchivePetId = $event" @manage-stories="manageArchiveStories" @dirty-changed="memoryDirty = $event" @busy-changed="memoryBusy = $event" />
      <template v-if="petSection === 'stories' && (activePage === 'pet' || (activePage === 'settings' && settingsReturnPage === 'pet'))">
        <StoriesPage v-if="runtime" :key="storyViewKey" v-show="activePage === 'pet'" :pet-id="storyContext?.id ?? runtime.current_pet_id" :pet-name="storyContext?.name ?? currentPet?.display_name ?? '桌宠'" :initial-story-id="storyContext?.storyId" @dirty-changed="storyDirty = $event" @busy-changed="formBusy = $event" @back="navigate('archives')" />
        <div v-else v-show="activePage === 'pet'" class="stitch-page-state" role="status">正在读取故事…</div>
      </template>
      <template v-if="activePage === 'operations'">
        <OperationsPage v-if="manifest" :manifest="manifest" @navigate="navigate" @busy-changed="formBusy = $event" />
        <div v-else class="stitch-page-state" :role="loading ? 'status' : 'alert'"><p>{{ loading ? '正在读取动作…' : manifestError || '还没有可用的动作素材' }}</p><button type="button" @click="navigate('pet')">管理宠物</button><button v-if="!loading" type="button" @click="store.refresh">重新读取素材</button></div>
      </template>
    </main>
    </div>
    <StitchNav v-if="!minimalMode && panelNavigation === 'bottom' && activePage !== 'settings'" :active="corePage" desktop-v4 position="bottom" @navigate="navigate" />
    <ImageStudio v-if="generationPet" :pet-id="generationPet.id" :pet-name="generationPet.name" :initial-intent="generationPet.intent" @close="generationPet = null" @imported="store.refresh" @busy-changed="formBusy = $event" />
<ConfirmDialog v-if="pendingFormNavigation" title="放弃未保存的修改？" description="离开当前页面后，尚未保存的设置或宠物资料不会保留。" confirm-label="放弃并离开" @cancel="pendingFormNavigation = null; openChatExitReviewPending = false" @confirm="discardFormAndContinue" />
    <ConfirmDialog v-if="pendingMemoryNavigation" title="放弃未保存的记忆修改？" description="已保存的记忆会保留，当前候选或编辑内容的修改不会保存。" confirm-label="放弃并离开" @cancel="pendingMemoryNavigation = null; openChatExitReviewPending = false" @confirm="discardMemoryAndContinue" />
    <ConfirmDialog
      v-if="pendingNavigation"
      title="放弃未保存的 AI 配置？"
      description="离开此页后，当前接口地址、模型或密钥修改不会保留。"
      confirm-label="放弃并离开"
      @cancel="pendingNavigation = null; openChatExitReviewPending = false"
      @confirm="discardAiDraftAndContinue"
    />
    <ConfirmDialog
      v-if="pendingStoryNavigation"
      title="放弃未保存的故事修改？"
      description="离开故事页后，当前标题、摘要、正文和角色提示词修改不会保留。"
      confirm-label="放弃并离开"
      @cancel="pendingStoryNavigation = null; openChatExitReviewPending = false"
      @confirm="discardStoryDraftAndContinue"
    />
  </div>
</template>
