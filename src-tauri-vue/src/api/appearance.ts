import { invoke } from "@tauri-apps/api/core";
import { isTauri, runtimeApi } from "./runtime";
import type { AppearanceDirectoryKind, ChatBackgroundCandidate, ChatBackgroundEditor, SpeechAppearanceDraft } from "../types/appearance";

const previewBackgrounds = new Map<string, ChatBackgroundEditor>();

export const appearanceApi = {
  choosePanelBackground: (): Promise<{ asset: string; preview_data_url: string } | null> => isTauri() ? invoke("choose_panel_background") : Promise.reject(new Error("请在桌面程序中选择本机图片")),
  async getChatBackgroundEditor(petId: string, includeCandidates = true): Promise<ChatBackgroundEditor> {
    if (isTauri()) return invoke("get_chat_background_editor", { petId, includeCandidates });
    const cached = previewBackgrounds.get(petId);
    if (cached) return structuredClone(cached);
    const chat = await runtimeApi.getChatSnapshot();
    const summary = await runtimeApi.getRuntimeSummary();
    const pet = summary.pets.find(item => item.id === petId);
    const candidates: ChatBackgroundCandidate[] = [];
    if (pet?.identity_asset) {
      try {
        const asset = await runtimeApi.getRuntimeAsset(pet.identity_asset);
        candidates.push({ pet_id: petId, asset: pet.identity_asset, label: "主像素图", kind: "identity", preview_data_url: asset.data_url });
      } catch { /* 浏览器预览缺图时保留空态。 */ }
    }
    return { pet_id: petId, background_asset: chat.pet_id === petId ? chat.chat_appearance.background_asset : null,
      background_overridden: !!(chat.pet_id === petId && chat.chat_appearance.background_asset),
      background_opacity: chat.pet_id === petId ? chat.chat_appearance.background_opacity : 0.16, candidates };
  },
  async chooseChatBackground(petId: string): Promise<ChatBackgroundCandidate | null> {
    if (!isTauri()) throw new Error("请在桌面程序中选择本机图片。");
    return invoke("choose_chat_background", { petId });
  },
  async saveChatBackgroundEditor(petId: string, backgroundAsset: string | null, backgroundOpacity: number): Promise<ChatBackgroundEditor> {
    if (isTauri()) return invoke("save_chat_background_editor", { petId, backgroundAsset, backgroundOpacity });
    const editor = await this.getChatBackgroundEditor(petId);
    Object.assign(editor, { background_asset: backgroundAsset, background_overridden: true, background_opacity: backgroundOpacity });
    previewBackgrounds.set(petId, structuredClone(editor));
    return editor;
  },
  async chooseDirectory(kind: AppearanceDirectoryKind): Promise<string | null> {
    if (!isTauri()) throw new Error("请在桌面程序中选择文件夹。");
    return invoke("choose_appearance_directory", { kind });
  },
  async previewSpeech(petId: string, draft: SpeechAppearanceDraft): Promise<string> {
    if (!isTauri()) throw new Error("真实气泡预览需要在桌面程序中使用。");
    return invoke("preview_speech_appearance", { petId, draft });
  },
  async cancelSpeechPreview(token: string): Promise<void> {
    if (isTauri()) await invoke("cancel_speech_appearance_preview", { token });
  },
};
