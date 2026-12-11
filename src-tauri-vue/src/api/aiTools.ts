import { invoke } from "@tauri-apps/api/core";
import type { GenerationTarget } from "./generation";

export interface PetPromptPlanInput { pet_id: string; goal: "identity" | "basic_pack" | "single_action"; description: string; target?: GenerationTarget }
export interface PetPromptPlan {
  plan_id: string; pet_id: string; provider_id: string; model: string;
  steps: { step_id: string; target: GenerationTarget; prompt: string; reference_source: "none" | "canonical_identity" }[];
}

export interface PetRole {
  pet_id: string;
  relationship: string;
  role_profile: string;
  background: string;
  personality: string;
  speech_style: string;
}

export interface PetClassification {
  category_group: string;
  category: string;
  category_subtype: string;
  category_detail: string;
}

export type PetRoleUpdate = PetRole & {
  classification_change?: { expected: PetClassification; value: PetClassification };
  expected_role?: Omit<PetRole, "pet_id">;
};

export interface AiToolsStatus {
  pet_id: string;
  pet_name: string;
  provider_id: string;
  model: string;
  auto_talk_use_ai: boolean;
  fallback_enabled: boolean;
  quota_supported: boolean;
  console_url: string | null;
}

export interface QuotaResult {
  provider_id: string;
  queried_at: string;
  amounts: { currency: string; remaining: string; granted: string | null; topped_up: string | null }[];
}

export interface ModelProbeResult {
  provider_id: string;
  configured_model: string;
  response_model: string | null;
  answer: string;
}

export interface AiResource {
  id: string; provider_id: string; title: string; scope: "text" | "image";
  category: string; summary: string; conditions: string;
  official_url: string; account_url: string; checked_at: string;
}
export interface ProviderModelsInput { provider_id: string; base_url?: string; api_format?: "chat_completions" | "responses"; api_key?: string; clear_saved_key?: boolean }
export interface ProviderModelsResult { provider_id: string; checked_at: string; models: { id: string; cost_label: string; free: boolean }[] }

export const aiToolsApi = {
  models: (input: ProviderModelsInput) => invoke<ProviderModelsResult>("list_provider_models", { input }),
  resources: () => invoke<AiResource[]>("list_ai_resources"),
  openResource: (resourceId: string, kind: "rules" | "account") => invoke<void>("open_ai_resource", { resourceId, kind }),
  planMaterials: (input: PetPromptPlanInput) => invoke<PetPromptPlan>("plan_pet_materials", { input }),
  status: () => invoke<AiToolsStatus>("get_ai_tools_status"),
  preferences: (providerId: string, autoTalkUseAi: boolean, fallbackEnabled: boolean) =>
    invoke<AiToolsStatus>("update_ai_companion_preferences", { providerId, autoTalkUseAi, fallbackEnabled }),
  role: (petId: string) => invoke<PetRole>("get_pet_role", { petId }),
  saveRole: (input: PetRoleUpdate) => invoke<PetRole>("update_pet_role", { input }),
  quota: (providerId: string) => invoke<QuotaResult>("query_ai_quota", { providerId }),
  probe: (providerId: string) => invoke<ModelProbeResult>("probe_ai_model", { providerId }),
  console: (providerId: string) => invoke<void>("open_ai_console", { providerId }),
};
