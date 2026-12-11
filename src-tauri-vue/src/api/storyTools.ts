import { invoke } from "@tauri-apps/api/core";
import { isTauri, runtimeApi } from "./runtime";
import type { ImportedAsset } from "../types/runtime";

export interface StoryWorkspace {
  pet_id: string; revision: string; prompt_summary: string; role_prompt: string;
  summary_updated_at: string; summary_source: string; role_prompt_updated_at: string;
  background_asset: string; ai_available: boolean;
}
export interface StoryCandidate { text: string; source: "local" | "ai" }
export interface StoryGenerationPreview { token: string; pet_id: string; story_count: number; character_count: number; scope: string; provider_name: string; model: string }
const previews = new Map<string, StoryWorkspace>();
function preview(petId: string): StoryWorkspace {
  if (!previews.has(petId)) previews.set(petId, { pet_id: petId, revision: "0", prompt_summary: "", role_prompt: "", summary_updated_at: "", summary_source: "", role_prompt_updated_at: "", background_asset: "", ai_available: false });
  return { ...previews.get(petId)! };
}
export const storyToolsApi = {
  get: (petId: string): Promise<StoryWorkspace> => isTauri() ? invoke("get_story_workspace", { petId }) : Promise.resolve(preview(petId)),
  save: async (petId: string, expectedRevision: string, promptSummary: string, rolePrompt: string, summarySource: string): Promise<void> => {
    if (isTauri()) return invoke("save_story_context", { petId, expectedRevision, promptSummary, rolePrompt, summarySource });
    const old = preview(petId); if (old.revision !== expectedRevision) throw new Error("故事已变化，请重新读取");
    previews.set(petId, { ...old, revision: String(Number(old.revision) + 1), prompt_summary: promptSummary, role_prompt: rolePrompt, summary_source: summarySource, summary_updated_at: new Date().toISOString() });
  },
  local: async (petId: string, kind: "summary" | "role"): Promise<StoryCandidate> => {
    if (isTauri()) return invoke("generate_local_story_context", { petId, kind });
    const items = await runtimeApi.listStories(petId);
    const summary = items.slice(0, 5).map(story => `${story.title}：${story.content.slice(0, 160)}`).join("\n");
    return { text: kind === "summary" ? summary : `用自然、亲近的中文陪伴主人。只根据已记录故事，不编造经历。\n${summary}`, source: "local" };
  },
  choose: (petId: string, background = false): Promise<ImportedAsset[]> => isTauri() ? invoke("choose_story_assets", { petId, background }) : Promise.reject(new Error("请在桌面程序中选择本机图片")),
  drop: (petId: string, paths: string[], background = false): Promise<ImportedAsset[]> => invoke("import_story_drop", { petId, paths, background }),
  saveBackground: async (petId: string, asset: string): Promise<void> => {
    if (isTauri()) return invoke("save_story_background", { petId, asset });
    previews.set(petId, { ...preview(petId), background_asset: asset });
  },
  prepare: (petId: string, kind: "summary" | "role"): Promise<StoryGenerationPreview> => invoke("prepare_story_generation", { petId, kind }),
  confirm: (token: string, step: number): Promise<void> => invoke("confirm_story_generation", { token, step }),
  cancel: (token: string): Promise<void> => invoke("cancel_story_generation", { token }),
  generate: (token: string): Promise<StoryCandidate> => invoke("generate_story_context", { token }),
};
