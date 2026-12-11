import { invoke, isTauri } from "@tauri-apps/api/core";

export interface LocalOllamaStatus {
  connected: boolean;
  version: string | null;
  models: string[];
  message: string;
}

export const ollamaSetup = {
  check: () => isTauri() ? invoke<LocalOllamaStatus>("check_local_ollama") : Promise.reject(new Error("请在桌面程序中检查本机服务。")),
  start: () => isTauri() ? invoke<string>("start_local_ollama") : Promise.reject(new Error("请在桌面程序中启动本机服务。")),
};
