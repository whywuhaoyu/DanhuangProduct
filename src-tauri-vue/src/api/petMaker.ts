/** 内置制作任务：真实分步状态、图片外发确认及人工候选验收。@author why */
import { invoke } from "@tauri-apps/api/core";
import type { GenerationTarget } from "./generation";

export type PetMakerGoal = "identity" | "basic_pack" | "single_action";
export type PetMakerStatus = "prepared" | "running" | "stopping" | "stopped" | "failed" | "identity_review" | "review" | "committed" | "interrupted";
export type PetMakerStepStatus = "pending" | "running" | "generated" | "completed" | "committed" | "failed" | "interrupted";
export interface PetMakerInput { pet_id: string; goal: PetMakerGoal; description: string; target?: GenerationTarget }
export interface PetMakerStep {
  step_id: string; label: string; status: PetMakerStepStatus; target: GenerationTarget;
  prompt: string; preview_url: string; original_preview_url?: string; durations?: number[];
  width: number; height: number; warnings: string[]; error: string;
}
export interface PetMakerJob {
  id: string; pet_id: string; goal: PetMakerGoal; description: string; status: PetMakerStatus;
  steps: PetMakerStep[]; current_step: string; error: string; message: string;
  provider_id: string; model: string; image_provider: string; image_model: string;
  external: boolean; reference_included: boolean; reference_preview_url?: string;
  image_request_count?: number; text_destination?: string | null; image_destination?: string | null;
  retry_step_id?: string | null; reference_kind?: "identity" | "photo" | "existing" | null;
  required_confirmations: number; completed_confirmations: number;
  expires_in_seconds: number; created_at: string; updated_at: string;
}
export const petMakerApi = {
  prepare: (input: PetMakerInput) => invoke<PetMakerJob>("prepare_pet_maker", { input }),
  confirm: (jobId: string) => invoke<PetMakerJob>("confirm_pet_maker", { jobId }),
  run: (jobId: string, retryUnconfirmed?: boolean) => invoke<PetMakerJob>("run_pet_maker", { jobId, retryUnconfirmed }),
  acceptIdentity: (jobId: string) => invoke<PetMakerJob>("accept_pet_maker_identity", { jobId }),
  retryStep: (jobId: string, stepId: string) => invoke<PetMakerJob>("retry_pet_maker_step", { jobId, stepId }),
  stop: (jobId: string) => invoke<PetMakerJob>("stop_pet_maker", { jobId }),
  get: (jobId: string) => invoke<PetMakerJob>("get_pet_maker", { jobId }),
  list: (petId: string) => invoke<PetMakerJob[]>("list_pet_makers", { petId }),
  commit: (jobId: string, reviewed: boolean) => invoke<PetMakerJob>("commit_pet_maker", { jobId, reviewed }),
};
