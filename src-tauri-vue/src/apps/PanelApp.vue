<script setup lang="ts">
import AppSelect from "../components/AppSelect.vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  Archive,
  Bell,
  BookOpen,
  Eye,
  EyeOff,
  Heart,
  Home,
  Image,
  LayoutGrid,
  Menu,
  MessageCircle,
  Palette,
  Play,
  RefreshCw,
  Settings2,
  X,
} from "@lucide/vue";
import HomePage from "../features/panel/HomePage.vue";
import IdentityPage from "../features/panel/IdentityPage.vue";
import ActionsPage from "../features/panel/ActionsPage.vue";
import ArchivesPage from "../features/panel/ArchivesPage.vue";
import StoriesPage from "../features/panel/StoriesPage.vue";
import AiPage from "../features/panel/AiPage.vue";
import SettingsPage from "../features/panel/SettingsPage.vue";
import OperationsPage from "../features/panel/OperationsPage.vue";
import ChatExperience from "../features/chat/ChatExperience.vue";
import ReminderManager from "../features/reminders/ReminderManager.vue";
import ConfirmDialog from "../components/ConfirmDialog.vue";
import { isTauri, runtimeApi } from "../api/runtime";
import { toUserFacingError } from "../composables/userError";
import { useRuntimeStore } from "../stores/runtime";
import type { PanelTheme, WindowState } from "../types/runtime";

const store = useRuntimeStore();
const { runtime, manifest, currentPet, loading, error, manifestError } = store;
const activePage = ref("home");
const petSection = ref<"identity" | "actions" | "archives" | "stories">("identity");
const settingsSection = ref<"appearance" | "behavior" | "patrol" | "ai" | "security" | "settings">("appearance");
const mobileNavOpen = ref(false);
const windowState = ref<WindowState>({ pet_visible: true, panel_visible: true, chat_visible: false, reminder_visible: false });
const windowBusy = ref(false);
const windowError = ref("");
const aiDirty = ref(false);
const settingsDirty = ref(false);
const profileDirty = ref(false);
const pendingFormNavigation = ref<{ kind: "page" | "pet" | "settings"; value: string } | null>(null);
function discardFormAndContinue() {
  const pending = pendingFormNavigation.value;
  pendingFormNavigation.value = null;
  settingsDirty.value = false; profileDirty.value = false;
  if (!pending) return;
  if (pending.kind === "settings") settingsSection.value = pending.value as typeof settingsSection.value;
  else if (pending.kind === "pet") petSection.value = pending.value as typeof petSection.value;
  else applyNavigation(pending.value);
}
watch([activePage, petSection, settingsSection], () => void nextTick(() => document.querySelector(".page-scroll")?.scrollTo({ top: 0 })));

const pendingNavigation = ref<{ kind: "page" | "settings"; value: string } | null>(null);
const storyDirty = ref(false);
const pendingStoryNavigation = ref<{ kind: "page" | "pet"; value: string } | null>(null);
let unlistenNavigate: UnlistenFn | null = null;
let unlistenWindowState: UnlistenFn | null = null;

const navItems = [
  { id: "home", label: "首页", icon: Home },
  { id: "chat", label: "对话", icon: MessageCircle },
  { id: "reminders", label: "提醒", icon: Bell },
  { id: "operations", label: "互动", icon: Play },
  { id: "pet", label: "宠物", icon: Image },
  { id: "settings", label: "设置", icon: Settings2 },
];

const petTabs = [
  { id: "identity" as const, label: "形象", icon: Image },
  { id: "actions" as const, label: "动作", icon: LayoutGrid },
  { id: "archives" as const, label: "档案", icon: Archive },
  { id: "stories" as const, label: "故事", icon: BookOpen },
];

const settingsTabs = [
  { id: "appearance" as const, label: "外观" },
  { id: "behavior" as const, label: "行为" },
  { id: "patrol" as const, label: "巡游" },
  { id: "ai" as const, label: "AI" },
  { id: "security" as const, label: "隐私与数据" },
  { id: "settings" as const, label: "通用" },
];

const pageMeta = computed(() => {
  const item = navItems.find((entry) => entry.id === activePage.value);
  const subtitles: Record<string, string> = {
    home: "看一眼它的状态，再继续你的事情",
    chat: `和${currentPet.value?.display_name ?? "桌宠"}说说话`,
    reminders: "把要记住的事交给它",
    operations: "让陪伴发生在恰当的时候",
    pet: "形象、动作、档案和真实故事都在这里",
    settings: "外观、行为、巡游、AI 与隐私设置",
  };
  return { title: item?.label ?? "首页", subtitle: subtitles[activePage.value] ?? "" };
});

function applyNavigation(page: string) {
  const petPages = new Set(["identity", "actions", "archives", "stories"]);
  const settingPages = new Set(["appearance", "behavior", "patrol", "ai", "security"]);
  if (petPages.has(page)) {
    petSection.value = page as typeof petSection.value;
    activePage.value = "pet";
  } else if (settingPages.has(page)) {
    settingsSection.value = page as typeof settingsSection.value;
    activePage.value = "settings";
  } else if (navItems.some((item) => item.id === page)) {
    activePage.value = page;
  } else {
    activePage.value = "home";
  }
  mobileNavOpen.value = false;
  document.querySelector(".page-scroll")?.scrollTo({ top: 0 });
}

function navigate(page: string) {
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

function selectPetSection(section: typeof petSection.value) {
  if (section === petSection.value) return;
  if (profileDirty.value) { pendingFormNavigation.value = { kind: "pet", value: section }; return; }
  if (petSection.value === "stories" && storyDirty.value) {
    pendingStoryNavigation.value = { kind: "pet", value: section };
    return;
  }
  petSection.value = section;
}

function selectSettingsSection(section: typeof settingsSection.value) {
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

async function changeTheme(value: string) {
  const theme = value as PanelTheme;
  windowError.value = "";
  try {
    await store.updateSettings({ panel_theme: theme });
  } catch (reason) {
    windowError.value = toUserFacingError(reason, "页面背景没有切换成功，请重试。");
  }
}

async function togglePetWindow() {
  if (windowBusy.value) return;
  windowBusy.value = true;
  windowError.value = "";
  try {
    if (windowState.value.pet_visible) await runtimeApi.hideWindow("pet");
    else await runtimeApi.showWindow("pet", false);
    windowState.value = await runtimeApi.getWindowState();
  } catch {
    windowError.value = "桌宠窗口状态没有切换成功，请重试。";
  } finally {
    windowBusy.value = false;
  }
}

onMounted(async () => {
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
  <main class="panel-shell" :class="{ 'mobile-nav-open': mobileNavOpen }">
    <aside class="panel-sidebar">
      <header class="product-brand">
        <div class="brand-symbol"><Heart :size="21" /></div>
        <div><strong>蛋黄桌宠</strong><span>{{ currentPet?.display_name ?? "安静陪伴" }}</span></div>
        <button class="mobile-close" type="button" title="关闭导航" @click="mobileNavOpen = false"><X :size="18" /></button>
      </header>
      <nav class="panel-nav" aria-label="控制面板导航">
        <p>工作台</p>
        <button v-for="item in navItems" :key="item.id" type="button" :class="{ active: activePage === item.id }" :aria-current="activePage === item.id ? 'page' : undefined" @click="navigate(item.id)">
          <component :is="item.icon" :size="17" /><span>{{ item.label }}</span>
        </button>
      </nav>
      <footer class="sidebar-footer">
        <span class="runtime-indicator"><i :class="runtime?.runtime_available ? 'online' : 'preview'" />{{ runtime?.runtime_available ? '陪伴已就绪' : '预览模式' }}</span>
        <small>{{ runtime?.runtime_available ? "运行数据已连接" : "当前展示预览数据" }}</small>
      </footer>
    </aside>
    <button v-if="mobileNavOpen" class="nav-scrim" type="button" aria-label="关闭导航" @click="mobileNavOpen = false" />

    <section class="panel-workspace">
      <header class="panel-topbar">
        <button class="mobile-menu-button" type="button" title="打开导航" @click="mobileNavOpen = true"><Menu :size="19" /></button>
        <div class="page-heading"><h1>{{ pageMeta.title }}</h1><p>{{ pageMeta.subtitle }}</p></div>
        <div class="topbar-tools">
          <label class="theme-select" title="切换页面背景"><Palette :size="16" /><AppSelect :model-value="runtime?.settings.panel_theme ?? 'clear'" label="页面背景" @update:model-value="changeTheme" :options="[{ id: 'dawn', label: '晨光纸页' }, { id: 'clear', label: '清透工作台' }, { id: 'garden', label: '窗边绿意' }, { id: 'night', label: '夜间陪伴' }]" /></label>
          <button class="icon-button subtle" type="button" title="刷新数据" @click="store.refresh"><RefreshCw :size="17" /></button>
          <button class="button ghost pet-visibility-toggle" type="button" :disabled="windowBusy || !currentPet" :title="!currentPet ? '请先创建宠物' : windowState.pet_visible ? '隐藏桌宠' : '显示桌宠'" @click="togglePetWindow">
            <EyeOff v-if="windowState.pet_visible" :size="16" />
            <Eye v-else :size="16" />
            <span>{{ windowBusy ? "处理中" : windowState.pet_visible ? "隐藏桌宠" : "显示桌宠" }}</span>
          </button>
        </div>
      </header>

      <section class="page-scroll">
        <div v-if="loading && !runtime" class="loading-state full-page-loading">正在连接桌宠运行数据...</div>
        <div v-else-if="!runtime" class="fatal-state"><strong>控制面板暂时无法读取运行数据</strong><p>{{ error }}</p><button class="button primary" type="button" @click="store.refresh">重新读取</button></div>
        <template v-else>
          <p v-if="windowError" class="inline-alert workspace-alert">{{ windowError }}</p>
          <HomePage v-if="activePage === 'home' && manifest" :runtime="runtime" :manifest="manifest" :pet-visible="windowState.pet_visible" @navigate="navigate" />
          <div v-else-if="activePage === 'home' && !runtime.current_pet" class="empty-state"><strong>创建你的第一只桌宠</strong><p>先填写宠物资料并导入形象，也可以到设置中恢复个人备份。</p><button class="button primary" type="button" @click="navigate('pet')">创建桌宠</button></div>
          <div v-else-if="activePage === 'home'" class="fatal-state scoped-error"><strong>当前宠物素材暂时无法读取</strong><p>{{ manifestError }}</p><button class="button primary" type="button" @click="store.refresh">重新读取素材</button></div>
          <ChatExperience v-else-if="activePage === 'chat'" />
          <ReminderManager v-else-if="activePage === 'reminders'" />
          <OperationsPage v-else-if="activePage === 'operations' && manifest" :manifest="manifest" />
          <div v-else-if="activePage === 'operations'" class="fatal-state scoped-error"><strong>动作素材暂时无法读取</strong><p>{{ manifestError }}</p><button class="button primary" type="button" @click="store.refresh">重新读取素材</button></div>
          <template v-else-if="activePage === 'pet'">
            <nav class="panel-subnav" aria-label="宠物内容">
              <button v-for="tab in petTabs" :key="tab.id" type="button" :class="{ active: petSection === tab.id }" :aria-current="petSection === tab.id ? 'page' : undefined" @click="selectPetSection(tab.id)"><component :is="tab.icon" :size="15" />{{ tab.label }}</button>
            </nav>
            <IdentityPage v-if="petSection === 'identity'" :runtime="runtime" :manifest="manifest" @switched="store.refresh" @dirty-changed="profileDirty = $event" />
            <ActionsPage v-else-if="petSection === 'actions' && manifest" :runtime="runtime" :manifest="manifest" @settings-changed="store.refresh" />
            <ArchivesPage v-else-if="petSection === 'archives'" />
            <StoriesPage v-else-if="petSection === 'stories'" :pet-id="runtime.current_pet_id" :pet-name="currentPet?.display_name ?? '桌宠'" @dirty-changed="storyDirty = $event" />
            <div v-else class="fatal-state scoped-error"><strong>宠物素材暂时无法读取</strong><p>{{ manifestError }}</p><button class="button primary" type="button" @click="store.refresh">重新读取素材</button></div>
          </template>
          <template v-else-if="activePage === 'settings'">
            <nav class="panel-subnav" aria-label="设置分类">
              <button v-for="tab in settingsTabs" :key="tab.id" type="button" :class="{ active: settingsSection === tab.id }" :aria-current="settingsSection === tab.id ? 'page' : undefined" @click="selectSettingsSection(tab.id)">{{ tab.label }}</button>
            </nav>
            <AiPage v-if="settingsSection === 'ai'" @dirty-changed="aiDirty = $event" />
            <SettingsPage v-else :key="settingsSection" @dirty-changed="settingsDirty = $event" :mode="settingsSection" :settings="runtime.settings" :notes="settingsSection === 'security' ? runtime.checks.notes : undefined" :advanced="runtime.settings.panel_advanced" @saved="store.refresh" />
          </template>
        </template>
      </section>
    </section>
    <ConfirmDialog v-if="pendingFormNavigation" title="放弃未保存的修改？" description="离开当前页面后，尚未保存的设置或宠物资料不会保留。" confirm-label="放弃并离开" @cancel="pendingFormNavigation = null" @confirm="discardFormAndContinue" />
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
  </main>
</template>
