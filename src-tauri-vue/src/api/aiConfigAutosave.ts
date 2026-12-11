import { invoke } from "@tauri-apps/api/core";
import type { ProviderSummary } from "../types/runtime";
import type { GenerationPreferences, GenerationSettings } from "./generation";

export type ProviderFields = Partial<Pick<ProviderSummary, "base_url" | "api_format" | "model" | "enabled">>;
export type CompanionFields = { auto_talk_use_ai?: boolean; fallback_enabled?: boolean };
export const aiConfigAutosave = {
  providerDefaults: (providerId: string) => invoke<ProviderFields>("get_ai_provider_defaults", { providerId }),
  imageDefaults: () => invoke<GenerationPreferences>("get_generation_defaults"),
  provider: (providerId: string, patch: ProviderFields, expected: ProviderFields) =>
    invoke<ProviderSummary[]>("patch_ai_provider", { providerId, patch, expected }),
  commitProvider: (providerId: string, expected: ProviderFields, apiKey: string | undefined, clearSavedKey: boolean, makeActive: boolean) =>
    invoke<ProviderSummary[]>("commit_ai_provider_explicit", { providerId, expected, apiKey, clearSavedKey, makeActive }),
  companion: (providerId: string, patch: CompanionFields, expected: CompanionFields) =>
    invoke<{ auto_talk_use_ai: boolean; fallback_enabled: boolean }>("patch_ai_companion_preferences", { providerId, patch, expected }),
  image: (patch: Partial<GenerationPreferences>, expected: Partial<GenerationPreferences>) =>
    invoke<GenerationSettings>("patch_generation_preferences", { patch, expected }),
  saveImageKey: (apiKey: string, expected: GenerationPreferences) =>
    invoke<{ has_key: boolean }>("save_generation_key_checked", { apiKey, expected }),
};
