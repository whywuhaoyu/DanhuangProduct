<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  Bell,
  EyeOff,
  PawPrint,
  LayoutGrid,
  MessageCircle,
  PanelRightOpen,
  Play,
  Power,
  LoaderCircle,
  RotateCw,
} from "@lucide/vue";
import { isTauri, runtimeApi } from "../api/runtime";
import { toUserFacingError } from "../composables/userError";
import type { QuickMenuItem, QuickMenuModel } from "../types/runtime";
import "./quick-menu.css";

const model = ref<QuickMenuModel | null>(null);
const error = ref("");
const busyItem = ref("");
const loading = ref(false);
const menu = ref<HTMLElement | null>(null);
let unlistenFocus: UnlistenFn | null = null;
let refreshRevision = 0;

function iconFor(item: QuickMenuItem) {
  if (item.command === "action") return Play;
  if (item.command === "chat") return MessageCircle;
  if (item.command === "page" && item.page === "reminders") return Bell;
  if (item.command === "page") return LayoutGrid;
  if (item.command === "panel") return PanelRightOpen;
  if (item.command === "hide") return EyeOff;
  if (item.command === "quit") return Power;
  return PawPrint;
}

async function refresh() {
  const revision = ++refreshRevision;
  loading.value = !model.value;
  try {
    const [menuResult, summaryResult] = await Promise.allSettled([
      runtimeApi.getQuickMenu(), runtimeApi.getRuntimeSummary(),
    ]);
    if (revision !== refreshRevision) return;
    if (summaryResult.status === "fulfilled") document.documentElement.dataset.theme = summaryResult.value.settings.panel_theme;
    if (menuResult.status === "rejected") throw menuResult.reason;
    model.value = menuResult.value;
    error.value = "";
    await nextTick();
    if (!menu.value?.contains(document.activeElement)) focusItem(0);
  } catch (reason) {
    if (revision !== refreshRevision) return;
    error.value = toUserFacingError(reason, "快捷菜单暂时无法加载，请稍后重试");
  } finally {
    if (revision === refreshRevision) loading.value = false;
  }
}

async function hide() {
  await runtimeApi.hideWindow("quick-menu");
}

function enabledItems() {
  return Array.from(menu.value?.querySelectorAll<HTMLButtonElement>('button[role="menuitem"]:not(:disabled)') ?? []);
}

function focusItem(index: number) {
  const items = enabledItems();
  if (items.length) items[(index + items.length) % items.length]?.focus();
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    event.preventDefault();
    if (!busyItem.value) void hide().catch(reason => { error.value = toUserFacingError(reason, "菜单没有收起，请重试"); });
    return;
  }
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
  event.preventDefault();
  const items = enabledItems();
  const index = items.findIndex(item => item === document.activeElement);
  if (event.key === "Home") focusItem(0);
  else if (event.key === "End") focusItem(items.length - 1);
  else focusItem(index + (event.key === "ArrowDown" ? 1 : -1));
}

async function run(item: QuickMenuItem) {
  if (!item.enabled || busyItem.value) return;
  busyItem.value = item.id;
  error.value = "";
  try {
    if (item.command === "action") await runtimeApi.playAction(item.action_id);
    else if (item.command === "page") await runtimeApi.showPanelPage(item.page);
    else if (item.command === "chat") await runtimeApi.showChatWindow();
    else if (item.command === "panel") await runtimeApi.showWindow("main");
    else if (item.command === "hide") await runtimeApi.hideWindow("pet");
    else if (item.command === "quit") {
      await runtimeApi.quitApp();
      return;
    }
    await hide();
  } catch (reason) {
    error.value = toUserFacingError(reason, "操作没有完成，请重试");
  } finally {
    busyItem.value = "";
  }
}

async function openMore() {
  if (busyItem.value) return;
  busyItem.value = "more";
  error.value = "";
  try {
    await runtimeApi.showPanelPage("actions");
    await hide();
  } catch (reason) {
    error.value = toUserFacingError(reason, "动作页面暂时无法打开");
  } finally {
    busyItem.value = "";
  }
}

onMounted(async () => {
  await refresh();
  if (isTauri()) {
    unlistenFocus = await getCurrentWindow().onFocusChanged(({ payload }) => {
      if (!payload) void hide().catch(reason => { error.value = toUserFacingError(reason, "菜单没有收起，请重试"); });
      else void refresh();
    });
  }
});

onBeforeUnmount(() => { refreshRevision++; unlistenFocus?.(); });
</script>

<template>
  <main ref="menu" class="stitch-ui quick-menu-surface" role="menu" aria-label="桌宠快捷菜单" @contextmenu.prevent @keydown="onKeydown">
    <header v-if="model" class="quick-menu-header">
      <div class="quick-menu-avatar"><PawPrint :size="20" /></div>
      <div>
        <strong>{{ model.pet.display_name }}</strong>
        <span>第 {{ model.companion.level }} 级 · {{ model.companion.title }}</span>
      </div>
    </header>
    <p v-if="loading" class="quick-menu-state" role="status"><LoaderCircle :size="16" class="quick-menu-spinner" />正在读取菜单…</p>
    <div v-if="error" class="quick-menu-error" role="alert"><p>{{ error }}</p><button v-if="!model" type="button" role="menuitem" :disabled="loading" @click="refresh"><RotateCw :size="16" />重新加载</button></div>
    <section v-for="section in model?.sections.filter((item) => item.items.length)" :key="section.id" class="quick-menu-section" role="group" :aria-label="section.label">
      <p>{{ section.label }}</p>
      <button
        v-for="item in section.items"
        :key="item.id"
        type="button"
        role="menuitem"
        :class="{ danger: item.variant === 'danger' }"
        :disabled="!item.enabled || Boolean(busyItem)"
        :aria-busy="busyItem === item.id"
        @click="run(item)"
      >
        <component :is="iconFor(item)" :size="16" />
        <span>{{ item.label }}</span>
        <LoaderCircle v-if="busyItem === item.id" :size="14" class="quick-menu-spinner quick-menu-pending" />
      </button>
    </section>
    <button v-if="model?.hidden_extension_count" class="quick-more" type="button" role="menuitem" :disabled="Boolean(busyItem)" @click="openMore">
      <Play :size="16" />更多动作 · {{ model.hidden_extension_count }} 个
    </button>
  </main>
</template>
