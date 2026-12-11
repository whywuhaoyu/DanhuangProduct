import { invoke } from "@tauri-apps/api/core";
import { isTauri, runtimeApi } from "./runtime";

export interface SharePetSelection { pet_id: string; include_identity: boolean }
export interface SharePetOption { pet_id: string; display_name: string; status: string; action_count: number; has_identity: boolean; selectable: boolean; reason: string }
export interface SharePackageOptions { supported: boolean; unavailable_reason: string; version: string; architecture: string; pets: SharePetOption[] }
export interface SharePetPreview { display_name: string; action_count: number; includes_identity: boolean }
export interface SharePackagePreview { token: string; version: string; architecture: string; pet_count: number; identity_count: number; asset_count: number; uncompressed_bytes: number; pets: SharePetPreview[]; warnings: string[]; expires_seconds: number }
export interface SharePackageResult { saved: boolean; file_name: string | null; byte_count: number | null; sha256: string | null; pet_count: number | null }
function desktop<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri()) return Promise.reject(new Error("请在正式构建的 Windows 桌面程序中制作便携包；浏览器预览不会生成文件。"));
  return invoke(command, args);
}
export const sharePackageApi = {
  async options(): Promise<SharePackageOptions> {
    if (isTauri()) return invoke("get_share_package_options");
    const summary = await runtimeApi.getRuntimeSummary();
    return { supported: false, unavailable_reason: "浏览器仅展示选择界面。请在正式构建的 Windows 桌面程序中预览并制作便携包。", version: "", architecture: "", pets: summary.pets.map(pet => ({ pet_id: pet.id, display_name: pet.display_name, status: pet.status, action_count: pet.supported_action_count, has_identity: Boolean(pet.identity_asset), selectable: pet.status === "ready", reason: pet.status === "ready" ? "" : "基础动作未完成" })) };
  },
  prepare: (pets: SharePetSelection[]): Promise<SharePackagePreview> => desktop("prepare_share_package", { pets }),
  confirm: (token: string, step: number): Promise<void> => desktop("confirm_share_package", { token, step }),
  cancel: (token: string): Promise<void> => desktop("cancel_share_package", { token }),
  export: (token: string): Promise<SharePackageResult> => desktop("export_share_package", { token }),
};
