import { invoke } from "@tauri-apps/api/core";
import { isTauri, runtimeApi } from "./runtime";
import type { SharePackageResult, SharePetOption, SharePetPreview, SharePetSelection } from "./sharePackage";

export interface MacBuildConfig {
  repository: string;
  source_ref: string;
  workflow_file: string;
  architecture: "aarch64" | "x86_64";
  secret_name: string;
}
export interface MacBuildOptions {
  supported: boolean;
  unavailable_reason: string;
  config: MacBuildConfig;
  has_saved: boolean;
  pets: SharePetOption[];
  version: string;
  verification: "not_checked";
  project_path: string;
}
export interface MacBuildPreview {
  token: string;
  config: MacBuildConfig;
  pet_count: number;
  identity_count: number;
  asset_count: number;
  uncompressed_bytes: number;
  pets: SharePetPreview[];
  output_files: string[];
  warnings: string[];
  expires_seconds: number;
}
export function defaultMacBuildConfig(): MacBuildConfig {
  return { repository: "", source_ref: "main", workflow_file: "build-macos-app.yml", architecture: "aarch64", secret_name: "" };
}
function desktop<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri()) return Promise.reject(new Error("请在桌面程序中保存配置和导出本地准备包；浏览器预览不会创建文件。"));
  return invoke(command, args);
}
export const macosBuildApi = {
  async options(): Promise<MacBuildOptions> {
    if (isTauri()) return invoke("get_macos_build_options");
    const summary = await runtimeApi.getRuntimeSummary();
    return {
      supported: false, unavailable_reason: "浏览器仅展示界面；保存配置与本地导出需在桌面程序中完成。",
      config: defaultMacBuildConfig(), has_saved: false, version: "", verification: "not_checked", project_path: "src-tauri-vue",
      pets: summary.pets.map(pet => ({ pet_id: pet.id, display_name: pet.display_name, status: pet.status, action_count: pet.supported_action_count, has_identity: Boolean(pet.identity_asset), selectable: pet.status === "ready", reason: pet.status === "ready" ? "" : "基础动作未完成" })),
    };
  },
  saveConfig: (config: MacBuildConfig): Promise<MacBuildConfig> => desktop("save_macos_build_config", { config }),
  prepare: (config: MacBuildConfig, pets: SharePetSelection[]): Promise<MacBuildPreview> => desktop("prepare_macos_build", { config, pets }),
  confirm: (token: string, step: number): Promise<void> => desktop("confirm_macos_build", { token, step }),
  cancel: (token: string): Promise<void> => desktop("cancel_macos_build", { token }),
  export: (token: string): Promise<SharePackageResult> => desktop("export_macos_build", { token }),
};
