import { invoke } from "@tauri-apps/api/core";
import { isTauri, runtimeApi } from "./runtime";

export interface DataSnapshotInfo { id: string; created_at: string; scope: string }
export interface DataWorkspace { pet_id: string; pet_name: string; has_atlas: boolean; latest_snapshot: DataSnapshotInfo | null }
export type DataChangeKind = "reset_companion" | "clear_chat" | "restore_snapshot";
export interface DataChangePreview { token: string; pet_id: string; pet_name: string; kind: DataChangeKind | "configuration"; scope: string; fields: string[]; warnings: string[] }
export interface DataExportResult { saved: boolean; format: string }
export interface DataChangeResult { message: string; snapshot_id: string }
function desktop<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri()) return Promise.reject(new Error("请在桌面程序中执行本机数据操作；浏览器预览不会读写个人文件。"));
  return invoke(command, args);
}
export const dataToolsApi = {
  async workspace(): Promise<DataWorkspace> {
    if (isTauri()) return invoke("get_data_workspace");
    const summary = await runtimeApi.getRuntimeSummary();
    const pet = summary.pets.find(item => item.id === summary.current_pet_id);
    return { pet_id: summary.current_pet_id, pet_name: pet?.display_name || "", has_atlas: Boolean(pet?.spritesheet_available), latest_snapshot: null };
  },
  export: (petId: string, kind: "configuration" | "chat" | "atlas"): Promise<DataExportResult> => desktop("export_pet_data", { petId, kind }),
  inspectConfiguration: (petId: string): Promise<DataChangePreview | null> => desktop("inspect_configuration_import", { petId }),
  prepare: (petId: string, kind: DataChangeKind): Promise<DataChangePreview> => desktop("prepare_pet_data_change", { petId, kind }),
  confirm: (token: string, step: number): Promise<void> => desktop("confirm_pet_data_change", { token, step }),
  commit: (token: string): Promise<DataChangeResult> => desktop("commit_pet_data_change", { token }),
  cancel: (token: string): Promise<void> => desktop("cancel_pet_data_change", { token }),
};
