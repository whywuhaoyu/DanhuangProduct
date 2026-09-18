<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  Bell,
  EyeOff,
  Heart,
  LayoutGrid,
  MessageCircle,
  PanelRightOpen,
  Play,
  Power,
} from "@lucide/vue";
import { isTauri, runtimeApi } from "../api/runtime";
import { toUserFacingError } from "../composables/userError";
import type { QuickMenuItem, QuickMenuModel } from "../types/runtime";

const model = ref<QuickMenuModel | null>(null);
const error = ref("");
const busyItem = ref("");
let unlistenFocus: UnlistenFn | null = null;

function iconFor(item: QuickMenuItem) {
  if (item.command === "action") return Play;
  if (item.command === "chat") return MessageCircle;
  if (item.command === "page" && item.page === "reminders") return Bell;
  if (item.command === "page") return LayoutGrid;
  if (item.command === "panel") return PanelRightOpen;
  if (item.command === "hide") return EyeOff;
  if (item.command === "quit") return Power;
  return Heart;
}

async function refresh() {
  try {
    model.value = await runtimeApi.getQuickMenu();
  } catch (reason) {
    error.value = toUserFacingError(reason, "快捷菜单暂时无法加载，请稍后重试");
  }
}

async function hide() {
  await runtimeApi.hideWindow("quick-menu");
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
      if (!payload) void hide();
      else void refresh();
    });
  }
});

onBeforeUnmount(() => unlistenFocus?.());
</script>

<template>
  <main class="quick-menu-surface" @contextmenu.prevent>
    <header v-if="model" class="quick-menu-header">
      <div class="quick-avatar"><Heart :size="18" /></div>
      <div>
        <strong>{{ model.pet.display_name }}</strong>
        <span>Lv.{{ model.companion.level }} · {{ model.companion.title }}</span>
      </div>
    </header>
    <p v-if="error" class="inline-alert">{{ error }}</p>
    <section v-for="section in model?.sections.filter((item) => item.items.length)" :key="section.id" class="quick-menu-section">
      <p>{{ section.label }}</p>
      <button
        v-for="item in section.items"
        :key="item.id"
        type="button"
        :class="{ danger: item.variant === 'danger' }"
        :disabled="!item.enabled || Boolean(busyItem)"
        :aria-busy="busyItem === item.id"
        @click="run(item)"
      >
        <component :is="iconFor(item)" :size="16" />
        <span>{{ item.label }}</span>
      </button>
    </section>
    <button v-if="model?.hidden_extension_count" class="quick-more" type="button" :disabled="Boolean(busyItem)" @click="openMore">
      还有 {{ model.hidden_extension_count }} 个动作
    </button>
  </main>
</template>
