import { invoke } from "@tauri-apps/api/core";

export interface CompanionSpeechRequest {
  pet_id: string;
  reason: "scheduled" | "startup" | "switch";
  hour: number;
  companion_minutes: number;
  quiet_minutes: number;
  recent_phrases: string[];
}

export interface CompanionSpeechResult {
  pet_id: string;
  text: string;
  source: "local" | "ai" | "local_fallback";
  action_id?: string;
  mood: string;
}

// null 表示宠物或配置已变化；调用者直接丢弃，不重试、不展示。
export function companionSpeech(request: CompanionSpeechRequest) {
  return invoke<CompanionSpeechResult | null>("companion_speech", { request });
}
