<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { ChevronDown, Crosshair, Ellipsis, Copy, Settings, X } from "@lucide/vue";
import { isTauri, runtimeApi } from "../api/runtime";
import { toUserFacingError } from "../composables/userError";
import StitchNav from "./StitchNav.vue";
import PetBrandAvatar from "./PetBrandAvatar.vue";
import type { PanelNavigation, PetSummary, PetManifest } from "../types/runtime";

withDefaults(defineProps<{ petName?: string; pet?: PetSummary | null; manifest?: PetManifest | null; chat?: boolean; desktopV4?: boolean; navigation?: PanelNavigation; active?: string; secondaryLabel?: string; minimal?: boolean; minimalPreferred?: boolean; modeBusy?: boolean }>(), { petName: "未选宠物", chat: false, desktopV4: false, navigation: "top", active: "home", secondaryLabel: "", minimal: false, minimalPreferred: false, modeBusy: false });
const emit = defineEmits<{ navigate: [page: string]; chatSettings: [section: "roles" | "appearance" | "refresh"] }>();
const native = isTauri();
const maximized = ref(false);
const menuOpen = ref(false);
const moreButton = ref<HTMLButtonElement | null>(null);
const menu = ref<HTMLElement | null>(null);
const titlebar = ref<HTMLElement | null>(null);
const error = ref("");
const recovering = ref(false);
let unlistenResize: UnlistenFn | undefined;
let disposed = false;

async function windowAction(action: "minimize" | "maximize" | "close" | "drag") {
  if (!native) return;
  error.value = "";
  try {
    const window = getCurrentWindow();
    if (action === "minimize") await window.minimize();
    else if (action === "close") await window.close();
    else if (action === "drag") await window.startDragging();
    else { await window.toggleMaximize(); maximized.value = await window.isMaximized(); }
  } catch (reason) { error.value = toUserFacingError(reason, "窗口操作没有完成，请重试。"); }
}

function drag(event: MouseEvent) {
  if (event.button === 0 && event.detail === 1 && !(event.target as HTMLElement).closest("button")) void windowAction("drag");
}

async function recoverPet() {
  if (recovering.value) return;
  recovering.value = true;
  error.value = "";
  try { await runtimeApi.showWindow("pet", false); }
  catch (reason) { error.value = toUserFacingError(reason, "桌宠没有找回，请重试。"); }
  finally { recovering.value = false; }
}

function closeMenu(restoreFocus = true) {
  menuOpen.value = false;
  if (restoreFocus) moreButton.value?.focus();
}
async function toggleMenu() {
  if (menuOpen.value) { closeMenu(); return; }
  menuOpen.value = true;
  await nextTick();
  menu.value?.querySelector<HTMLButtonElement>("button")?.focus();
}
function navigate(page: string) { closeMenu(); emit("navigate", page); }
function openSettings() { closeMenu(false); emit("navigate", "settings"); }
function chatSettings(section: "roles" | "appearance" | "refresh") { closeMenu(); emit("chatSettings", section); }
function outside(event: PointerEvent) {
  if (menuOpen.value && !titlebar.value?.contains(event.target as Node)) closeMenu(false);
}
function menuKey(event: KeyboardEvent) {
  if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); closeMenu(); return; }
  if (event.key === "Tab") { closeMenu(false); return; }
  const buttons = Array.from(menu.value?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? []);
  const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
  const target = event.key === "ArrowDown" ? (index + 1) % buttons.length : event.key === "ArrowUp" ? (index + buttons.length - 1) % buttons.length : event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1 : -1;
  if (target >= 0) { event.preventDefault(); buttons[target]?.focus(); }
}

onMounted(async () => {
  document.addEventListener("pointerdown", outside);
  if (!native) return;
  try {
    const window = getCurrentWindow();
    maximized.value = await window.isMaximized();
    unlistenResize = await window.onResized(() => { void window.isMaximized().then(value => { maximized.value = value; }).catch(() => {}); });
    if (disposed) unlistenResize();
  } catch (reason) { error.value = toUserFacingError(reason, "窗口状态暂时无法读取。"); }
});
onBeforeUnmount(() => { disposed = true; unlistenResize?.(); document.removeEventListener("pointerdown", outside); });
</script>

<template>
  <header ref="titlebar" class="stitch-ui stitch-titlebar" :class="{ 'v4-titlebar': desktopV4 }" @mousedown.self="drag" @dblclick.self="windowAction('maximize')">
    <div class="stitch-title-drag" @mousedown="drag" @dblclick.self="windowAction('maximize')">
      <span v-if="minimal" class="v4-brand"><PetBrandAvatar :pet="pet" :manifest="manifest" /></span><button v-else class="v4-brand" type="button" :title="pet ? pet.display_name + ' · 返回陪伴' : '返回陪伴'" aria-label="返回陪伴" @click="navigate('home')"><PetBrandAvatar :pet="pet" :manifest="manifest" /></button><i class="v4-brand-divider" aria-hidden="true" />
      <span v-if="minimal" class="minimal-pet-name">{{ petName }}</span><button v-else class="stitch-identity" type="button" title="查看和管理宠物" @click="navigate('identity')"><span>{{ petName }}</span><ChevronDown :size="12" /></button>
      <span v-if="!minimal && secondaryLabel" class="v4-secondary-crumb" aria-label="当前二级页面">/ {{ secondaryLabel }}</span>
    </div>
    <StitchNav v-if="desktopV4 && !minimal && navigation === 'top'" :active="active" desktop-v4 position="top" @navigate="navigate" />
    <div class="stitch-title-tools">
      <button v-if="minimal" class="minimal-return" type="button" :disabled="modeBusy" @click="navigate('full')">返回完整模式</button>
      <template v-else><button class="stitch-recover" type="button" :disabled="recovering || !native" :title="native ? '找回桌宠' : '找回桌宠（桌面程序中可用）'" aria-label="找回桌宠" @click="recoverPet"><Crosshair :size="16" /><span>找回桌宠</span></button>
      <span class="stitch-more-anchor">
        <button ref="moreButton" class="stitch-more" type="button" title="更多" aria-label="更多" aria-haspopup="menu" :aria-expanded="menuOpen" @click="toggleMenu"><Ellipsis :size="16" /></button>
        <div v-if="menuOpen" ref="menu" class="stitch-window-menu" role="menu" aria-label="更多操作" @keydown="menuKey">
          <template v-if="chat">
            <button role="menuitem" type="button" @click="chatSettings('roles')">聊天角色</button>
            <button role="menuitem" type="button" @click="chatSettings('appearance')">聊天背景</button>
            <button role="menuitem" type="button" @click="chatSettings('refresh')">刷新聊天</button>
            <hr />
          </template>
          <button role="menuitem" type="button" @click="navigate('operations')">互动</button>
          <button role="menuitem" type="button" @click="navigate('actions')">动作素材</button>
          <button role="menuitem" type="button" @click="navigate('stories')">宠物故事</button>
          <button v-if="desktopV4" role="menuitem" type="button" :disabled="modeBusy" @click="navigate('minimal')">切换极简模式</button>
          <button v-if="desktopV4 && minimalPreferred" role="menuitem" type="button" :disabled="modeBusy" @click="navigate('full')">保持完整模式</button>
        </div>
      </span>
      <button class="stitch-settings" type="button" title="设置" aria-label="设置" @click="openSettings"><Settings :size="16" /></button></template>
      <div class="stitch-system-buttons">
        <button type="button" title="最小化" aria-label="最小化" :disabled="!native" @click="windowAction('minimize')"><svg width="11" height="1" viewBox="0 0 11 1" fill="currentColor" aria-hidden="true"><rect width="11" height="1" /></svg></button>
        <button type="button" :title="maximized ? '还原' : '最大化'" :aria-label="maximized ? '还原' : '最大化'" :disabled="!native" @click="windowAction('maximize')"><Copy v-if="maximized" :size="11" :stroke-width="1" /><svg v-else width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1" aria-hidden="true"><rect x="0.5" y="0.5" width="9" height="9" /></svg></button>
        <button class="stitch-close" type="button" title="关闭并隐藏" aria-label="关闭并隐藏" :disabled="!native" @click="windowAction('close')"><svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1.2" aria-hidden="true"><path d="m1 1 8 8M9 1 1 9" /></svg></button>
      </div>
    </div>
    <div v-if="error" class="stitch-window-error" role="alert"><span>{{ error }}</span><button type="button" aria-label="关闭提示" @click="error = ''"><X :size="14" /></button></div>
  </header>
</template>
