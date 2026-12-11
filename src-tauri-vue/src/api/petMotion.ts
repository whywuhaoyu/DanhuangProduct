import { invoke } from "@tauri-apps/api/core";
import { emit, emitTo } from "@tauri-apps/api/event";
import { isTauri } from "./runtime";

export type PetMotionKind = "roam" | "chase" | "stop";
export interface PetMotionState { pet_id: string; mode: string; action_id: string; visible: boolean; error?: string }

export const petMotionApi = {
  async control(petId: string, kind: PetMotionKind): Promise<void> {
    if (!isTauri()) throw new Error("桌面实际移动需在桌面软件中验收；浏览器只提供界面预览。");
    await invoke("control_pet_motion", { petId, kind });
  },
  async hideSpeech(): Promise<void> {
    if (isTauri()) await invoke("hide_pet_speech");
  },
  async touch(petId: string): Promise<void> {
    if (isTauri()) await emitTo("pet", "pet-touch", { pet_id: petId });
  },
  async requestState(): Promise<void> {
    if (isTauri()) await emitTo("pet", "pet-motion-query", {});
  },
  async publish(state: PetMotionState): Promise<void> {
    if (isTauri()) await emit("pet-motion-state", state);
  },
};
