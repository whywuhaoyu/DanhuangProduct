import { computed, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isTauri, runtimeApi } from "../api/runtime";
import { toUserFacingError } from "../composables/userError";
import type { PetManifest, RuntimeSummary, SettingsPatch } from "../types/runtime";
import "../features/panel/panel-customization.css";

const runtime = ref<RuntimeSummary | null>(null);
const manifest = ref<PetManifest | null>(null);
const loading = ref(false);
const runtimeError = ref("");
const manifestError = ref("");
let initialized = false;
let listeners: UnlistenFn[] = [];
let refreshRevision = 0;
let backgroundRevision = 0;
const appearanceWindows = new Set(["panel", "chat", "reminder", "quick-menu"]);

function hasGlobalAppearance() {
  return appearanceWindows.has(document.documentElement.dataset.window ?? "panel");
}

export function applyAppearanceSettings(settings: RuntimeSummary["settings"]) {
  const root = document.documentElement;
  root.dataset.theme = settings.panel_theme;
  if (!hasGlobalAppearance()) return;
  root.style.setProperty(
    "--v4-font",
    settings.panel_font === "system"
      ? '"Segoe UI Variable", "Segoe UI", "Microsoft YaHei UI", "Microsoft YaHei", sans-serif'
      : settings.panel_font === "serif"
        ? '"Songti SC", "SimSun", Georgia, serif'
        : 'Montserrat, "Noto Sans SC", "Microsoft YaHei UI", "Microsoft YaHei", sans-serif',
  );
  root.style.setProperty("--panel-font-scale", String(settings.panel_font_scale));
  root.dataset.panelFontScale = settings.panel_font_scale === 1 ? "default" : "custom";
  root.style.setProperty("--panel-corner", `${settings.panel_corner}px`);
  root.dataset.panelCorner = settings.panel_corner < 0 ? "default" : "custom";
  root.dataset.panelBorder = settings.panel_border;
  root.style.setProperty("--panel-background-opacity", String(Math.round(settings.panel_background_opacity * 100)) + "%");
  const revision = ++backgroundRevision;
  if (!settings.panel_background) { root.style.removeProperty("--panel-background-image"); delete root.dataset.panelBackground; return; }
  void runtimeApi.getRuntimeAsset(settings.panel_background).then(asset => {
    if (revision !== backgroundRevision) return;
    root.style.setProperty("--panel-background-image", `url("${asset.data_url}")`);
    root.dataset.panelBackground = "true";
  }).catch(() => { if (revision === backgroundRevision) { root.style.removeProperty("--panel-background-image"); delete root.dataset.panelBackground; } });
}

async function refresh() {
  const request = ++refreshRevision;
  loading.value = true;
  const [summaryResult, manifestResult] = await Promise.allSettled([
    runtimeApi.getRuntimeSummary(),
    runtimeApi.getPetManifest(),
  ]);
  if (request !== refreshRevision) return;
  if (summaryResult.status === "fulfilled") {
    const summary = summaryResult.value;
    runtime.value = summary;
    runtimeError.value = "";
    applyAppearanceSettings(summary.settings);
    if (!summary.current_pet) {
      manifest.value = null;
      manifestError.value = "";
    } else if (manifestResult.status === "fulfilled" && manifestResult.value.pet.id === summary.current_pet_id) {
      manifest.value = manifestResult.value;
      manifestError.value = "";
    } else {
      // 两份快照可能跨越一次切宠；不能把上一只宠物的素材配给新身份。
      manifest.value = null;
      manifestError.value = manifestResult.status === "rejected"
        ? toUserFacingError(manifestResult.reason, "当前宠物素材暂时无法读取。")
        : "宠物已切换，素材尚未刷新，请重新读取。";
    }
  } else {
    runtimeError.value = toUserFacingError(summaryResult.reason, "运行数据暂时无法读取。");
  }
  loading.value = false;
}

async function initialize() {
  if (!initialized) {
    initialized = true;
    if (isTauri()) {
      listeners = await Promise.all([
        listen("runtime-changed", refresh),
        listen("companion-tick", () => {
          if (document.visibilityState === "visible") void refresh();
        }),
        listen("reminders-changed", refresh),
        listen("pet-manifest-changed", refresh),
      ]);
    }
  }
  await refresh();
}

async function updateSettings(patch: SettingsPatch) {
  const settings = await runtimeApi.updateSettings(patch);
  if (runtime.value) runtime.value.settings = settings;
  applyAppearanceSettings(settings);
  return settings;
}

async function switchPet(petId: string) {
  await runtimeApi.switchPet(petId);
  await refresh();
}

function dispose() {
  refreshRevision++;
  listeners.forEach((unlisten) => unlisten());
  listeners = [];
  initialized = false;
}

export function useRuntimeStore() {
  return {
    runtime,
    manifest,
    loading,
    error: computed(() => runtimeError.value || manifestError.value),
    runtimeError,
    manifestError,
    currentPet: computed(() => runtime.value?.current_pet ?? null),
    readyPets: computed(() => runtime.value?.pets.filter((pet) => pet.status === "ready") ?? []),
    initialize,
    refresh,
    updateSettings,
    switchPet,
    dispose,
  };
}
