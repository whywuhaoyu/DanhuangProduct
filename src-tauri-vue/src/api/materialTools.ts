import { invoke } from "@tauri-apps/api/core";
import { isTauri } from "./runtime";
import type { AssetImportRequest, ImportedAsset, PetSetupStatus } from "../types/runtime";

export interface ChromaKeyOptions {
  enabled: boolean;
  tolerance: number;
  despill: boolean;
  feather: boolean;
  clear_enclosed_holes: boolean;
  target_rgb?: [number, number, number] | null;
}

export interface ActionNormalizeOptions {
  chroma?: ChromaKeyOptions;
  upscale_small?: boolean;
  frame_count?: number;
  frame_offsets?: [number, number][];
}

export interface MaterialCandidate {
  ticket_id: string;
  file_name: string;
  kind: "identity" | "reference" | "action";
  action_id?: string;
  action_label?: string;
  width: number;
  height: number;
  preview_url: string;
  warnings: string[];
  normalized: boolean;
  frames: number;
}
export interface MaterialFrame { index: number; data_url: string; width: number; height: number; bottom?: number }
export interface MaterialNormalization { candidate: MaterialCandidate; frames: MaterialFrame[]; warnings: string[] }
export interface MaterialCommit { imported: ImportedAsset[]; failures: { ticket_id: string; message: string }[] }
export interface MaterialContactSheet { groups: { action_id: string; label: string; frames: MaterialFrame[] }[]; warnings: string[] }

function desktop() {
  if (!isTauri()) throw new Error("请在桌面软件中管理本地素材。");
}
export const materialToolsApi = {
  select(request: AssetImportRequest): Promise<MaterialCandidate[]> { desktop(); return invoke("select_material_candidates", { request }); },
  prepare(request: AssetImportRequest, paths: string[]): Promise<MaterialCandidate[]> { desktop(); return invoke("prepare_material_candidates", { request, paths }); },
  normalize(
    ticketId: string,
    rows: number,
    columns: number,
    removeCyan: boolean,
    options?: ActionNormalizeOptions,
  ): Promise<MaterialNormalization> {
    desktop();
    return invoke("preview_action_normalization", { ticketId, rows, columns, removeCyan, options });
  },
  commit(ticketIds: string[], reviewed: boolean): Promise<MaterialCommit> { desktop(); return invoke("commit_material_candidates", { ticketIds, reviewed }); },
  discard(ticketIds: string[]): Promise<void> { desktop(); return invoke("discard_material_candidates", { ticketIds }); },
  unlinkIdentity(petId: string): Promise<PetSetupStatus> { desktop(); return invoke("unlink_pet_identity", { petId }); },
  unlinkDraftAction(petId: string, actionId: string): Promise<PetSetupStatus> { desktop(); return invoke("unlink_draft_action", { petId, actionId }); },
  contactSheet(petId: string): Promise<MaterialContactSheet> { desktop(); return invoke("get_pet_contact_sheet", { petId }); },
  exportContactSheet(petId: string): Promise<{ saved: boolean }> { desktop(); return invoke("export_pet_contact_sheet", { petId }); },
};
