import { computed, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isTauri, runtimeApi } from "../api/runtime";
import { toUserFacingError } from "../composables/userError";
import type { PetManifest, RuntimeSummary, SettingsPatch } from "../types/runtime";

const runtime = ref<RuntimeSummary | null>(null);
const manifest = ref<PetManifest | null>(null);
const loading = ref(false);
const runtimeError = ref("");
const manifestError = ref("");
let initialized = false;
let listeners: UnlistenFn[] = [];
let refreshRevision = 0;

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
    document.documentElement.dataset.theme = summary.settings.panel_theme;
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
  document.documentElement.dataset.theme = settings.panel_theme;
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
