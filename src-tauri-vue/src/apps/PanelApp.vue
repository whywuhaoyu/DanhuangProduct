<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { ArrowLeft } from "@lucide/vue";
import HomePage from "../features/panel/HomePage.vue";
import IdentityPage from "../features/panel/IdentityPage.vue";
import ArchivesPage from "../features/panel/ArchivesPage.vue";
import StoriesPage from "../features/panel/StoriesPage.vue";
import AiPage from "../features/panel/AiPage.vue";
import SettingsPage from "../features/panel/SettingsPage.vue";
import OperationsPage from "../features/panel/OperationsPage.vue";
import ChatExperience from "../features/chat/ChatExperience.vue";
import ReminderManager from "../features/reminders/ReminderManager.vue";
import ConfirmDialog from "../components/ConfirmDialog.vue";
import StitchWindowBar from "../components/StitchWindowBar.vue";
import StitchNav from "../components/StitchNav.vue";
import AppSelect from "../components/AppSelect.vue";
import { isTauri, runtimeApi } from "../api/runtime";
import { toUserFacingError } from "../composables/userError";
import { useRuntimeStore } from "../stores/runtime";
import type { WindowState } from "../types/runtime";

const store = useRuntimeStore();
const { runtime, manifest, currentPet, loading, error, manifestError } = store;
const activePage = ref("home");
const panelNavigation = computed(() => runtime.value?.settings.panel_navigation ?? "top");
const corePage = computed(() => activePage.value === "pet" && ["archives", "stories"].includes(petSection.value) ? "archives" : activePage.value);
const chatVisited = ref(false);
watch(activePage, page => { if (page === "chat") chatVisited.value = true; }, { immediate: true });

const remindersVisited = ref(false);
watch(activePage, (page) => { if (page === "reminders") remindersVisited.value = true; }, { immediate: true });
const chatView = ref<InstanceType<typeof ChatExperience> | null>(null);
function openChatSettings(section: "roles" | "appearance" | "refresh") {
  if (section === "roles") chatView.value?.openRoles();
  else if (section === "appearance") chatView.value?.openAppearance();
  else void chatView.value?.refresh();
}
const petSection = ref<"identity" | "actions" | "archives" | "stories">("identity");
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
const storyContext = ref<{ id: string; name: string } | null>(null);
function manageArchiveStories(id: string, name: string) {
  navigate("stories");
  storyContext.value = { id, name };
}
const settingsSection = ref<"appearance" | "behavior" | "patrol" | "ai" | "security" | "settings">("appearance");
const windowState = ref<WindowState>({ pet_visible: true, panel_visible: true, chat_visible: false, reminder_visible: false });
const windowError = ref("");
const aiDirty = ref(false);
const settingsDirty = ref(false);
const profileDirty = ref(false);
const formBusy = ref(false);
const identityView = ref<InstanceType<typeof IdentityPage> | null>(null);
const pendingFormNavigation = ref<{ kind: "page" | "pet" | "settings"; value: string } | null>(null);
function discardFormAndContinue() {
  const pending = pendingFormNavigation.value;
  pendingFormNavigation.value = null;
  settingsDirty.value = false; profileDirty.value = false;
  identityView.value?.restoreProfile();
  if (!pending) return;
  if (pending.kind === "settings") settingsSection.value = pending.value as typeof settingsSection.value;
  else if (pending.kind === "pet") petSection.value = pending.value as typeof petSection.value;
  else applyNavigation(pending.value);
}

const pendingNavigation = ref<{ kind: "page" | "settings"; value: string } | null>(null);
const storyDirty = ref(false);
const pendingStoryNavigation = ref<{ kind: "page" | "pet"; value: string } | null>(null);
let unlistenNavigate: UnlistenFn | null = null;
let unlistenWindowState: UnlistenFn | null = null;

const navPages = ["home", "chat", "reminders", "operations", "pet", "settings"];

const settingsTabs = [
  { id: "settings" as const, label: "通用" },
  { id: "appearance" as const, label: "外观" },
  { id: "behavior" as const, label: "桌宠行为" },
  { id: "patrol" as const, label: "桌面巡游" },
  { id: "ai" as const, label: "智能对话" },
  { id: "security" as const, label: "隐私与数据" },
];
const settingsPageCopy = {
  settings: { title: "通用设置", description: "调整桌宠窗口、边界与操作偏好" },
  appearance: { title: "外观设置", description: "调整界面和桌宠的显示方式" },
  behavior: { title: "桌宠行为设置", description: "配置日常节奏、说话间隔与拖动反馈" },
  patrol: { title: "桌面巡游设置", description: "设置巡游节奏和屏幕活动范围" },
  ai: { title: "智能对话设置", description: "配置对话服务、模型与连接" },
  security: { title: "隐私与数据设置", description: "管理云端使用与本机数据备份" },
};

function applyNavigation(page: string) {
  if (page === "stories") storyContext.value = null;
  const petPages = new Set(["identity", "actions", "archives", "stories"]);
  const settingPages = new Set(["appearance", "behavior", "patrol", "ai", "security"]);
  if (petPages.has(page)) {
    petSection.value = page as typeof petSection.value;
    activePage.value = "pet";
  } else if (settingPages.has(page)) {
    settingsSection.value = page as typeof settingsSection.value;
    activePage.value = "settings";
  } else if (navPages.includes(page)) {
    activePage.value = page;
  } else {
    activePage.value = "home";
  }

}

function navigate(page: string) {
  if (formBusy.value || memoryBusy.value) return;
  if (archivesActive.value && memoryDirty.value && page !== "archives") {
    pendingMemoryNavigation.value = page; return;
  }
  // 重复打开故事入口时保留当前档案与草稿，避免退回正在陪伴的宠物。
  if (page === "stories" && activePage.value === "pet" && petSection.value === "stories") return;
  if ((activePage.value === "settings" && settingsDirty.value && page !== "settings" && page !== settingsSection.value)
    || (activePage.value === "pet" && profileDirty.value && page !== "pet" && page !== "identity")) {
    pendingFormNavigation.value = { kind: "page", value: page }; return;
  }
  if (activePage.value === "pet" && petSection.value === "stories" && storyDirty.value && page !== "pet" && page !== "stories") {
    pendingStoryNavigation.value = { kind: "page", value: page };
    return;
  }
  if (activePage.value === "settings" && settingsSection.value === "ai" && aiDirty.value && page !== "settings" && page !== "ai") {
    pendingNavigation.value = { kind: "page", value: page };
    return;
  }
  applyNavigation(page);
}

function selectSettingsSection(section: typeof settingsSection.value) {
  if (formBusy.value) return;
  if (section === settingsSection.value) return;
  if (settingsDirty.value) { pendingFormNavigation.value = { kind: "settings", value: section }; return; }
  if (settingsSection.value === "ai" && aiDirty.value) {
    pendingNavigation.value = { kind: "settings", value: section };
    return;
  }
  settingsSection.value = section;
}

function discardAiDraftAndContinue() {
  const pending = pendingNavigation.value;
  if (!pending) return;
  pendingNavigation.value = null;
  aiDirty.value = false;
  if (pending.kind === "settings") settingsSection.value = pending.value as typeof settingsSection.value;
  else applyNavigation(pending.value);
}

function discardStoryDraftAndContinue() {
  const pending = pendingStoryNavigation.value;
  if (!pending) return;
  pendingStoryNavigation.value = null;
  storyDirty.value = false;
  if (pending.kind === "pet") petSection.value = pending.value as typeof petSection.value;
  else applyNavigation(pending.value);
}

onMounted(async () => {
  const requestedPage = new URLSearchParams(window.location.search).get("page");
  if (requestedPage) applyNavigation(requestedPage);
  await store.initialize();
  try {
    windowState.value = await runtimeApi.getWindowState();
  } catch (reason) {
    windowError.value = toUserFacingError(reason, "窗口状态暂时无法读取。");
  }
  if (isTauri()) {
    unlistenNavigate = await listen<string>("navigate-page", ({ payload }) => navigate(payload));
    unlistenWindowState = await listen<WindowState>("window-state-changed", ({ payload }) => {
      windowState.value = payload;
    });
  }
});

onBeforeUnmount(() => {
  unlistenNavigate?.();
  unlistenWindowState?.();
  store.dispose();
});
</script>

<template>
  <div class="stitch-panel-frame stitch-ui desktop-v4" :data-navigation="panelNavigation" :data-active-page="activePage">
    <StitchWindowBar :pet-name="currentPet?.display_name" :chat="activePage === 'chat'" desktop-v4 :navigation="panelNavigation" :active="corePage" @navigate="navigate" @chat-settings="openChatSettings" />
    <div class="v4-body">
    <StitchNav v-if="panelNavigation === 'left' && activePage !== 'settings'" :active="corePage" desktop-v4 position="left" @navigate="navigate" />
    <main class="stitch-workspace">
      <ChatExperience v-if="chatVisited" v-show="activePage === 'chat'" ref="chatView" desktop-v4 @navigate="navigate" />
      <template v-if="activePage === 'home'">
        <div v-if="loading && !runtime" class="stitch-page-state" role="status">正在读取陪伴状态…</div>
        <div v-else-if="!runtime" class="stitch-page-state" role="alert"><strong>暂时无法读取陪伴状态</strong><p>{{ error }}</p><button type="button" @click="store.refresh">重新读取</button></div>
        <HomePage v-else-if="manifest" :runtime="runtime" :manifest="manifest" :pet-visible="windowState.pet_visible" @navigate="navigate" />
        <div v-else-if="!runtime.current_pet" class="stitch-page-state"><strong>迎接你的第一只桌宠</strong><p>从宠物资料和形象开始，也可以恢复已有备份。</p><button type="button" @click="navigate('pet')">创建宠物</button><button type="button" @click="navigate('security')">恢复备份</button></div>
        <div v-else class="stitch-page-state" role="alert"><strong>宠物形象暂时没有加载出来</strong><p>{{ manifestError }}</p><button type="button" @click="store.refresh">重新读取素材</button><button type="button" @click="navigate('pet')">管理宠物</button></div>
      </template>
      <ReminderManager v-if="remindersVisited" v-show="activePage === 'reminders'" :active="activePage === 'reminders'" />
      <template v-if="activePage === 'pet' && ['identity', 'actions'].includes(petSection)">
        <IdentityPage v-if="runtime" ref="identityView" :runtime="runtime" :manifest="manifest" :initial-tab="petSection" @switched="store.refresh" @dirty-changed="profileDirty = $event" @busy-changed="formBusy = $event" @navigate="navigate" />
        <div v-else class="stitch-page-state" :role="loading ? 'status' : 'alert'"><p>{{ loading ? '正在读取宠物资料…' : error }}</p><button v-if="!loading" type="button" @click="store.refresh">重新读取</button></div>
      </template>
      <section v-if="activePage === 'settings'" class="stitch-settings-workspace v4-settings" :class="{ 'is-appearance': settingsSection === 'appearance' }">
        <header class="v4-settings-heading"><button type="button" :disabled="formBusy" @click="navigate('home')"><ArrowLeft :size="14" />返回陪伴</button><div><h1>{{ settingsPageCopy[settingsSection].title }}</h1><p>{{ settingsPageCopy[settingsSection].description }}</p></div></header>
        <div class="v4-settings-body">
        <nav class="v4-settings-categories" aria-label="设置分类"><button v-for="tab in settingsTabs" :key="tab.id" type="button" :disabled="formBusy" :class="{ active: settingsSection === tab.id }" :aria-current="settingsSection === tab.id ? 'page' : undefined" @click="selectSettingsSection(tab.id)">{{ tab.label }}</button></nav>
        <div class="v4-settings-content">
        <div class="v4-settings-compact"><AppSelect label="设置分类" variant="stitch" :model-value="settingsSection" :options="settingsTabs" :disabled="formBusy" @update:model-value="selectSettingsSection($event as typeof settingsSection)" /></div>
        <AiPage v-if="settingsSection === 'ai'" @dirty-changed="aiDirty = $event" @busy-changed="formBusy = $event" />
        <SettingsPage v-else-if="runtime" :key="settingsSection" :mode="settingsSection" :settings="runtime.settings" :advanced="runtime.settings.panel_advanced" :notes="settingsSection === 'security' ? runtime.checks.notes : undefined" @dirty-changed="settingsDirty = $event" @busy-changed="formBusy = $event" @saved="store.refresh" />
        <div v-else class="stitch-page-state" :role="loading ? 'status' : 'alert'"><p>{{ loading ? '正在读取设置…' : error }}</p><button v-if="!loading" type="button" @click="store.refresh">重新读取</button></div>
        </div>
        </div>
      </section>
      <ArchivesPage v-if="archivesVisited && runtime" ref="archivesView" v-show="archivesActive" :current-pet-id="runtime.current_pet_id" :active="archivesActive" @manage-stories="manageArchiveStories" @dirty-changed="memoryDirty = $event" @busy-changed="memoryBusy = $event" />
      <template v-if="activePage === 'pet' && petSection === 'stories'">
        <StoriesPage v-if="runtime" :pet-id="storyContext?.id ?? runtime.current_pet_id" :pet-name="storyContext?.name ?? currentPet?.display_name ?? '桌宠'" @dirty-changed="storyDirty = $event" @busy-changed="formBusy = $event" @back="navigate('archives')" />
        <div v-else class="stitch-page-state" role="status">正在读取故事…</div>
      </template>
      <template v-if="activePage === 'operations'">
        <OperationsPage v-if="manifest" :manifest="manifest" @navigate="navigate" @busy-changed="formBusy = $event" />
        <div v-else class="stitch-page-state" :role="loading ? 'status' : 'alert'"><p>{{ loading ? '正在读取动作…' : manifestError || '还没有可用的动作素材' }}</p><button type="button" @click="navigate('pet')">管理宠物</button><button v-if="!loading" type="button" @click="store.refresh">重新读取素材</button></div>
      </template>
    </main>
    </div>
    <StitchNav v-if="panelNavigation === 'bottom'" :active="corePage" desktop-v4 position="bottom" @navigate="navigate" />
<ConfirmDialog v-if="pendingFormNavigation" title="放弃未保存的修改？" description="离开当前页面后，尚未保存的设置或宠物资料不会保留。" confirm-label="放弃并离开" @cancel="pendingFormNavigation = null" @confirm="discardFormAndContinue" />
    <ConfirmDialog v-if="pendingMemoryNavigation" title="放弃未保存的记忆修改？" description="已保存的记忆会保留，当前候选或编辑内容的修改不会保存。" confirm-label="放弃并离开" @cancel="pendingMemoryNavigation = null" @confirm="discardMemoryAndContinue" />
    <ConfirmDialog
      v-if="pendingNavigation"
      title="放弃未保存的 AI 配置？"
      description="离开此页后，当前接口地址、模型或密钥修改不会保留。"
      confirm-label="放弃并离开"
      @cancel="pendingNavigation = null"
      @confirm="discardAiDraftAndContinue"
    />
    <ConfirmDialog
      v-if="pendingStoryNavigation"
      title="放弃未保存的故事修改？"
      description="离开故事页后，当前标题、摘要、正文和角色提示词修改不会保留。"
      confirm-label="放弃并离开"
      @cancel="pendingStoryNavigation = null"
      @confirm="discardStoryDraftAndContinue"
    />
  </div>
</template>
