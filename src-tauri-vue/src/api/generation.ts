/** 素材生成、多云端/本机 ComfyUI 服务与候选导入的原生命令契约。 */
import { invoke } from "@tauri-apps/api/core";
import type { ImportedAsset } from "../types/runtime";

export type ImageProviderId = "local" | "modelscope" | "openai_compatible" | "gemini";

export interface GenerationIntent {
  prompt: string;
  target: "identity" | "action";
  actionId?: string;
  actionLabel?: string;
  frames?: number;
}

export interface GenerationStatus {
  has_key: boolean;
  local_connected: boolean;
  checkpoints: string[];
  message: string;
}

export interface GenerationPreferences {
  provider: ImageProviderId;
  local_url: string;
  local_model: string;
  cloud_model: string;
  cloud_reference_model: string;
  cloud_base_url?: string;
  custom_workflow_json?: string;
  default_steps?: number;
  default_cfg?: number;
  default_denoise?: number;
}

export interface GenerationSettings {
  preferences: GenerationPreferences;
  has_key: boolean;
}

export interface GenerationReference {
  id: string;
  preview_url: string;
  width: number;
  height: number;
}

export interface GenerationTarget {
  kind: "identity" | "action";
  action_id?: string;
  action_label?: string;
  frame_count: number;
}

export interface GenerationCandidate extends GenerationReference {
  pet_id: string;
  has_transparency: boolean;
  provider: string;
  target: GenerationTarget;
}

export interface GenerationImportPreview {
  preview_id: string;
  candidate_id: string;
  pet_id: string;
  target: GenerationTarget;
  preview_url: string;
  width: number;
  height: number;
  durations?: number[];
  warnings: string[];
  can_import: boolean;
}

export interface GenerationInput {
  pet_id: string;
  target: GenerationTarget;
  provider: ImageProviderId;
  model: string;
  prompt: string;
  reference_id?: string;
  negative_prompt?: string;
  width: number;
  height: number;
  steps?: number;
  seed?: number;
  denoise?: number;
  cfg?: number;
  local_url?: string;
  cloud_base_url?: string;
  custom_workflow_json?: string;
  grid_cols?: number;
  grid_rows?: number;
}

export interface GenerationPreparation {
  request_id: string;
  external: boolean;
  reference_included: boolean;
  destination: string;
  expires_in_seconds: number;
}

export type CloudCapability = "text_plan" | "text_to_image" | "reference_edit";

export const generationApi = {
  settings: () => invoke<GenerationSettings>("get_generation_preferences"),
  saveSettings: (input: GenerationPreferences) => invoke<GenerationSettings>("save_generation_preferences", { input }),
  status: (localUrl?: string) => invoke<GenerationStatus>("generation_status", { localUrl }),
  saveKey: (apiKey: string) => invoke<{ has_key: boolean }>("save_generation_key", { apiKey }),
  clearKey: () => invoke<{ has_key: boolean }>("clear_generation_key"),
  chooseReference: (petId: string) => invoke<GenerationReference | null>("choose_generation_reference", { petId }),
  prepare: (input: GenerationInput) => invoke<GenerationPreparation>("prepare_material_generation", { input }),
  confirm: (requestId: string) => invoke<{ confirmation_token: string }>("confirm_material_generation", { requestId }),
  generate: (requestId: string, confirmationToken?: string, retryUnconfirmed?: boolean) =>
    invoke<GenerationCandidate>("generate_material", { requestId, confirmationToken, retryUnconfirmed }),
  probeCloudCapability: (kind: CloudCapability, retryUnconfirmed?: boolean) =>
    invoke<{ message: string }>("probe_cloud_capability", { kind, confirmed: true, retryUnconfirmed }),
  preview: (candidateId: string, petId: string, normalize: boolean, removeCyanBackground: boolean) =>
    invoke<GenerationImportPreview>("preview_generated_material", { candidateId, petId, normalize, removeCyanBackground }),
  discardPreview: (previewId: string) => invoke<void>("discard_generation_preview", { previewId }),
  import: (candidateId: string, petId: string, previewId: string, reviewed: boolean) =>
    invoke<ImportedAsset[]>("import_generated_material", { candidateId, petId, previewId, reviewed }),
};
