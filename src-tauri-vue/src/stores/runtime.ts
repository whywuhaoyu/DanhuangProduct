import { computed, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isTauri, runtimeApi } from "../api/runtime";
import type { PetManifest, RuntimeSummary, SettingsPatch } from "../types/runtime";

const runtime = ref<RuntimeSummary | null>(null);
const manifest = ref<PetManifest | null>(null);
const loading = ref(false);
const error = ref("");
let initialized = false;
let listeners: UnlistenFn[] = [];

async function refresh() {
  loading.value = true;
  error.value = "";
  try {
    const [summary, nextManifest] = await Promise.all([
      runtimeApi.getRuntimeSummary(),
      runtimeApi.getPetManifest(),
    ]);
    runtime.value = summary;
    manifest.value = nextManifest;
    document.documentElement.dataset.theme = summary.settings.panel_theme;
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    loading.value = false;
  }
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
  manifest.value = await runtimeApi.switchPet(petId);
  await refresh();
}

function dispose() {
  listeners.forEach((unlisten) => unlisten());
  listeners = [];
  initialized = false;
}

export function useRuntimeStore() {
  return {
    runtime,
    manifest,
    loading,
    error,
    currentPet: computed(() => runtime.value?.current_pet ?? null),
    readyPets: computed(() => runtime.value?.pets.filter((pet) => pet.status === "ready") ?? []),
    initialize,
    refresh,
    updateSettings,
    switchPet,
    dispose,
  };
}
