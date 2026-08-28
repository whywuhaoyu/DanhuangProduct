<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  Archive,
  Bell,
  BookOpen,
  Bot,
  Eye,
  EyeOff,
  Footprints,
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
  ShieldCheck,
  Sparkles,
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
import { isTauri, runtimeApi } from "../api/runtime";
import { useRuntimeStore } from "../stores/runtime";
import type { PanelTheme } from "../types/runtime";

const store = useRuntimeStore();
const { runtime, manifest, currentPet, loading, error } = store;
const activePage = ref("home");
const mobileNavOpen = ref(false);
let unlistenNavigate: UnlistenFn | null = null;

const navGroups = [
  {
    label: "日常",
    items: [
      { id: "home", label: "首页", icon: Home },
      { id: "chat", label: "对话", icon: MessageCircle },
      { id: "reminders", label: "提醒", icon: Bell },
      { id: "operations", label: "操作", icon: Play },
    ],
  },
  {
    label: "宠物资产",
    items: [
      { id: "identity", label: "形象", icon: Image },
      { id: "archives", label: "档案", icon: Archive },
      { id: "stories", label: "故事", icon: BookOpen },
      { id: "actions", label: "动作", icon: LayoutGrid },
    ],
  },
  {
    label: "智能与行为",
    items: [
      { id: "ai", label: "AI", icon: Bot },
      { id: "behavior", label: "行为", icon: Sparkles },
      { id: "patrol", label: "巡逻", icon: Footprints },
    ],
  },
  {
    label: "偏好",
    items: [
      { id: "appearance", label: "外观", icon: Palette },
      { id: "security", label: "安全", icon: ShieldCheck },
      { id: "settings", label: "设置", icon: Settings2 },
    ],
  },
];

const pageMeta = computed(() => {
  const item = navGroups.flatMap((group) => group.items).find((entry) => entry.id === activePage.value);
  const subtitles: Record<string, string> = {
    home: "看一眼它的状态，再继续你的事情",
    chat: `和${currentPet.value?.display_name ?? "桌宠"}说说话`,
    reminders: "把要记住的事交给它",
    operations: "和它互动，调整桌面状态",
    identity: "管理今天陪你的家人形象",
    archives: "查看每位家人的陪伴记录",
    stories: "保存真实发生的片段",
    actions: "预览动作并整理右键菜单",
    ai: "选择并配置陪聊服务",
    behavior: "调整主动说话和动作节奏",
    patrol: "控制桌面移动范围与多屏行为",
    appearance: "调整页面氛围与气泡样式",
    security: "管理云端使用与本地数据边界",
    settings: "调整窗口和操作偏好",
  };
  return { title: item?.label ?? "首页", subtitle: subtitles[activePage.value] ?? "" };
});

function navigate(page: string) {
  activePage.value = page;
  mobileNavOpen.value = false;
  document.querySelector(".page-scroll")?.scrollTo({ top: 0 });
}

async function changeTheme(event: Event) {
  const theme = (event.target as HTMLSelectElement).value as PanelTheme;
  await store.updateSettings({ panel_theme: theme });
}

onMounted(async () => {
  await store.initialize();
  if (isTauri()) {
    unlistenNavigate = await listen<string>("navigate-page", ({ payload }) => navigate(payload));
  }
});

onBeforeUnmount(() => {
  unlistenNavigate?.();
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
      <nav class="panel-nav">
        <section v-for="group in navGroups" :key="group.label">
          <p>{{ group.label }}</p>
          <button v-for="item in group.items" :key="item.id" type="button" :class="{ active: activePage === item.id }" @click="navigate(item.id)">
            <component :is="item.icon" :size="17" /><span>{{ item.label }}</span>
          </button>
        </section>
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
          <label class="theme-select" title="切换页面背景"><Palette :size="16" /><select :value="runtime?.settings.panel_theme ?? 'clear'" aria-label="页面背景" @change="changeTheme"><option value="dawn">晨光纸页</option><option value="clear">清透工作台</option><option value="garden">窗边绿意</option><option value="night">夜间陪伴</option></select></label>
          <button class="icon-button subtle" type="button" title="刷新数据" @click="store.refresh"><RefreshCw :size="17" /></button>
          <button class="icon-button subtle" type="button" title="隐藏桌宠" @click="runtimeApi.hideWindow('pet')"><EyeOff :size="17" /></button>
          <button class="button primary" type="button" @click="runtimeApi.showWindow('pet', false)"><Eye :size="16" />显示桌宠</button>
        </div>
      </header>

      <section class="page-scroll">
        <div v-if="loading && !runtime" class="loading-state full-page-loading">正在连接桌宠运行数据...</div>
        <div v-else-if="error && (!runtime || !manifest)" class="fatal-state"><strong>控制面板暂时无法读取运行数据</strong><p>{{ error }}</p><button class="button primary" type="button" @click="store.refresh">重新读取</button></div>
        <template v-else-if="runtime && manifest">
          <HomePage v-if="activePage === 'home'" :runtime="runtime" :manifest="manifest" @navigate="navigate" />
          <ChatExperience v-else-if="activePage === 'chat'" />
          <ReminderManager v-else-if="activePage === 'reminders'" />
          <OperationsPage v-else-if="activePage === 'operations'" :manifest="manifest" />
          <IdentityPage v-else-if="activePage === 'identity'" :runtime="runtime" :manifest="manifest" @switched="store.refresh" />
          <ArchivesPage v-else-if="activePage === 'archives'" />
          <StoriesPage v-else-if="activePage === 'stories'" :pet-id="runtime.current_pet_id" :pet-name="currentPet?.display_name ?? '桌宠'" />
          <ActionsPage v-else-if="activePage === 'actions'" :runtime="runtime" :manifest="manifest" @settings-changed="store.refresh" />
          <AiPage v-else-if="activePage === 'ai'" />
          <SettingsPage v-else-if="activePage === 'behavior'" mode="behavior" :settings="runtime.settings" @saved="store.refresh" />
          <SettingsPage v-else-if="activePage === 'patrol'" mode="patrol" :settings="runtime.settings" @saved="store.refresh" />
          <SettingsPage v-else-if="activePage === 'appearance'" mode="appearance" :settings="runtime.settings" @saved="store.refresh" />
          <SettingsPage v-else-if="activePage === 'security'" mode="security" :settings="runtime.settings" :notes="runtime.checks.notes" @saved="store.refresh" />
          <SettingsPage v-else mode="settings" :settings="runtime.settings" @saved="store.refresh" />
        </template>
      </section>
    </section>
  </main>
</template>
