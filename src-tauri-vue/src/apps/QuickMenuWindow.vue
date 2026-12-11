<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { ArrowLeft, Bell, Bot, Check, EyeOff, Hand, LayoutGrid, LoaderCircle, MessageCircle, PanelRightOpen, PawPrint, Play, Plus, Power, RotateCw, X } from "@lucide/vue";
import { isTauri, runtimeApi } from "../api/runtime";
import { petMotionApi } from "../api/petMotion";
import { toUserFacingError } from "../composables/userError";
import { useSafeExit } from "../composables/safeExit";
import { applyAppearanceSettings } from "../stores/runtime";
import PetBrandAvatar from "../components/PetBrandAvatar.vue";
import type { QuickMenuItem, QuickMenuModel, PetSummary } from "../types/runtime";
import "./quick-menu.css";

const model = ref<QuickMenuModel | null>(null);
const pets = ref<PetSummary[]>([]);
const error = ref("");
const busyItem = ref("");
let requestingExit = false;
useSafeExit(() => !busyItem.value || requestingExit, () => { error.value = "请先完成当前快捷操作，再退出桌宠。"; });
const loading = ref(false);
const menu = ref<HTMLElement | null>(null);
const view = ref<"main" | "pets" | "more">("main");
const mainSections = computed(() => model.value?.sections.filter(item => ["common", "actions", "favorites"].includes(item.id)) ?? []);
const petChoices = computed(() => {
  const currentId = model.value?.pet.id;
  const sorted = [...pets.value].sort((a, b) => (a.id === currentId ? -1 : b.id === currentId ? 1 : 0));
  return sorted.slice(0, 8);
});
const unlisteners: UnlistenFn[] = [];
let refreshRevision = 0;
let disposed = false;

function iconFor(item: QuickMenuItem) {
  if (item.command === "action") return Play;
  if (item.command === "chat") return MessageCircle;
  if (item.page === "reminders") return Bell;
  if (item.page === "ai") return Bot;
  if (item.command === "panel") return PanelRightOpen;
  if (item.command === "touch") return Hand;
  if (item.command === "hide" || item.command === "speech") return EyeOff;
  if (item.command === "quit") return Power;
  if (item.command === "pets") return PawPrint;
  return LayoutGrid;
}

async function isMenuVisible(): Promise<boolean> {
  if (!isTauri()) return true;
  try { return await getCurrentWindow().isVisible(); } catch { return false; }
}

async function refresh(reset = false) {
  if (!reset && !(await isMenuVisible())) return;
  const revision = ++refreshRevision;
  loading.value = !model.value;
  if (reset) view.value = "main";
  try {
    const [next, summary] = await Promise.all([runtimeApi.getQuickMenu(), runtimeApi.getRuntimeSummary()]);
    if (disposed || revision !== refreshRevision) return;
    model.value = next;
    pets.value = summary.pets;
    applyAppearanceSettings(summary.settings);
    error.value = "";
    await nextTick();
    if (!menu.value?.contains(document.activeElement)) focusItem(0);
  } catch (reason) {
    if (revision === refreshRevision) error.value = toUserFacingError(reason, "快捷菜单暂时无法加载，请重试。");
  } finally {
    if (revision === refreshRevision) loading.value = false;
  }
}

async function hide() {
  if (isTauri()) await runtimeApi.hideWindow("quick-menu");
}

function showError(reason: unknown) { error.value = toUserFacingError(reason, "操作没有完成，请重试。"); }
function enabledItems() { return Array.from(menu.value?.querySelectorAll<HTMLButtonElement>('button[role="menuitem"]:not(:disabled)') ?? []); }
function focusItem(index: number) { const items = enabledItems(); if (items.length) items[(index + items.length) % items.length]?.focus(); }
async function showView(next: typeof view.value) { view.value = next; error.value = ""; await nextTick(); focusItem(0); }

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    event.preventDefault();
    if (busyItem.value) return;
    if (view.value !== "main") void showView("main");
    else void hide().catch(showError);
    return;
  }
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
  event.preventDefault();
  const items = enabledItems();
  const index = items.findIndex(item => item === document.activeElement);
  focusItem(event.key === "Home" ? 0 : event.key === "End" ? items.length - 1 : index + (event.key === "ArrowDown" ? 1 : -1));
}

async function drag(event: PointerEvent) {
  if (event.button !== 0 || (event.target as HTMLElement).closest("button") || !isTauri()) return;
  try { await getCurrentWindow().startDragging(); } catch (reason) { showError(reason); }
}

async function run(item: QuickMenuItem) {
  if (!item.enabled || busyItem.value || !model.value) return;
  if (item.command === "pets") { await showView("pets"); return; }
  const petId = model.value.pet.id;
  busyItem.value = item.id;
  error.value = "";
  try {
    if (item.command === "action") await runtimeApi.playAction(item.action_id, petId);
    else if (item.command === "page") await runtimeApi.showPanelPage(item.page);
    else if (item.command === "chat") await runtimeApi.showChatWindow();
    else if (item.command === "panel") await runtimeApi.showWindow("main");
    else if (item.command === "touch") await petMotionApi.touch(petId);
    else if (item.command === "speech") await petMotionApi.hideSpeech();
    else if (item.command === "hide") await runtimeApi.hideWindow("pet");
    else if (item.command === "quit") { requestingExit = true; await invoke("request_safe_exit"); return; }
    await hide();
  } catch (reason) {
    showError(reason);
  } finally {
    requestingExit = false;
    busyItem.value = "";
  }
}

async function switchPet(pet: PetSummary) {
  if (busyItem.value || pet.status !== "ready") return;
  busyItem.value = pet.id;
  error.value = "";
  try {
    await runtimeApi.switchPet(pet.id);
    await hide();
  } catch (reason) {
    showError(reason);
  } finally {
    busyItem.value = "";
  }
}

function pageItem(page: string, label: string): QuickMenuItem { return { id: page, label, command: "page", page, action_id: "", enabled: true, variant: "default" }; }
function windowItem(command: string): QuickMenuItem { return { id: command, label: command, command, page: "", action_id: "", enabled: true, variant: "default" }; }

onMounted(async () => {
  if (!isTauri()) {
    await refresh(true);
    return;
  }
  unlisteners.push(await getCurrentWindow().onFocusChanged(({ payload }) => {
    if (!payload) void hide().catch(showError);
  }));
  unlisteners.push(await listen("quick-menu-opened", () => void refresh(true)));
  unlisteners.push(await listen("pet-manifest-changed", () => void refresh(false)));
  unlisteners.push(await listen("runtime-changed", () => void refresh(false)));
  // 懒创建窗口首次打开时，quick-menu-opened 事件可能早于监听挂载；挂载后立即主动拉取一次避免空白菜单。
  if (!disposed) await refresh(true);
});

onBeforeUnmount(() => {
  disposed = true;
  refreshRevision++;
  unlisteners.forEach(stop => stop());
});
</script>

<template>
  <main ref="menu" class="stitch-ui quick-menu-surface" role="menu" aria-label="桌宠快捷菜单" @contextmenu.prevent @keydown="onKeydown">
    <header class="quick-menu-header" @pointerdown="drag">
      <div class="quick-menu-avatar">
        <PetBrandAvatar v-if="model?.pet" :pet="model.pet" :size="30" />
        <PawPrint v-else :size="20" />
      </div>
      <div class="quick-menu-heading">
        <strong>{{ model?.pet.display_name ?? '桌宠菜单' }}</strong>
        <span v-if="model">第 {{ model.companion.level }} 级 · {{ model.companion.title }}</span>
      </div>
      <button type="button" class="quick-menu-close" aria-label="收起菜单" @click="hide().catch(showError)"><X :size="18" /></button>
    </header>
    <div class="quick-menu-scroll">
      <p v-if="loading" class="quick-menu-state" role="status"><LoaderCircle :size="16" class="quick-menu-spinner" />正在读取菜单…</p>
      <div v-if="error" class="quick-menu-error" role="alert"><p>{{ error }}</p><button v-if="!model" type="button" role="menuitem" :disabled="loading" @click="refresh(true)"><RotateCw :size="16" />重新加载</button></div>
      <template v-if="view === 'main'">
        <section v-for="section in mainSections" :key="section.id" class="quick-menu-section" role="group" :aria-label="section.label">
          <div class="quick-menu-section-heading">
            <span>{{ section.id === 'actions' ? '基础动作' : section.id === 'favorites' ? '扩展动作' : section.label }}</span>
          </div>
          <div class="quick-menu-grid">
            <button v-for="item in section.items" :key="item.id" type="button" role="menuitem" :disabled="!item.enabled || !!busyItem" :aria-busy="busyItem === item.id" @click="run(item)">
              <component :is="iconFor(item)" :size="16" /><span>{{ item.label }}</span>
            </button>
          </div>
          <button v-if="section.id === 'favorites' && !section.items.length" class="quick-menu-empty" type="button" role="menuitem" :disabled="!!busyItem" @click="run(pageItem('actions', '添加扩展动作'))"><Plus :size="16" />添加扩展动作</button>
        </section>
        <button v-if="model?.hidden_extension_count" class="quick-menu-more" type="button" role="menuitem" :disabled="!!busyItem" @click="showView('more')"><Play :size="16" />更多动作 · {{ model.hidden_extension_count }} 个</button>
        <button class="quick-menu-hide" type="button" role="menuitem" :disabled="!!busyItem" @click="run(windowItem('hide'))"><EyeOff :size="16" />暂时隐藏桌宠</button>
      </template>
      <template v-else>
        <button class="quick-menu-back" type="button" role="menuitem" :disabled="!!busyItem" @click="showView('main')"><ArrowLeft :size="16" />{{ view === 'pets' ? '切换伙伴' : '更多动作' }}</button>
        <div v-if="view === 'pets'" class="quick-menu-list">
          <button v-for="pet in petChoices" :key="pet.id" type="button" role="menuitem" :disabled="!!busyItem || pet.status !== 'ready'" @click="switchPet(pet)">
            <PetBrandAvatar :pet="pet" :size="20" />
            <span>{{ pet.display_name }}</span>
            <Check v-if="pet.id === model?.pet.id" :size="15" />
            <small v-else-if="pet.status !== 'ready'">待补素材</small>
          </button>
          <button type="button" role="menuitem" :disabled="!!busyItem" @click="run(pageItem('identity', '管理宠物'))"><LayoutGrid :size="16" />管理全部伙伴</button>
        </div>
        <div v-else class="quick-menu-list">
          <button v-for="item in model?.hidden_extension_items" :key="item.id" type="button" role="menuitem" :disabled="!!busyItem || !item.enabled" @click="run(item)"><Play :size="16" />{{ item.label }}</button>
          <button type="button" role="menuitem" :disabled="!!busyItem" @click="run(pageItem('actions', '管理动作'))"><LayoutGrid :size="16" />管理全部动作</button>
        </div>
      </template>
      <p class="quick-menu-hint">拖动顶部移动 · 点击空白或按 Esc 收起</p>
    </div>
    <footer class="quick-menu-footer">
      <button type="button" role="menuitem" :disabled="!!busyItem" @click="run(windowItem('speech'))"><EyeOff :size="16" />隐藏气泡</button>
      <button class="danger" type="button" role="menuitem" :disabled="!!busyItem" @click="run(windowItem('quit'))"><Power :size="16" />安全退出</button>
    </footer>
  </main>
</template>
