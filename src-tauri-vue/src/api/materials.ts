import { invoke } from "@tauri-apps/api/core";
import { isTauri } from "./runtime";
import type { PetSetupStatus } from "../types/runtime";

export const materialsApi = {
  async unlinkReference(petId: string, assetPath: string): Promise<PetSetupStatus> {
    if (!isTauri()) throw new Error("请在桌面软件中解除参考图引用。");
    return invoke("unlink_pet_reference", { petId, assetPath });
  },
  async revertBasicAction(petId: string, actionId: string): Promise<PetSetupStatus> {
    if (!isTauri()) throw new Error("请在桌面软件中恢复原图集。");
    return invoke("revert_basic_action_override", { petId, actionId });
  },
  async unlinkExtensionAction(petId: string, actionId: string): Promise<PetSetupStatus> {
    if (!isTauri()) throw new Error("请在桌面软件中解除动作引用。");
    return invoke("unlink_extension_action", { petId, actionId });
  },
};
