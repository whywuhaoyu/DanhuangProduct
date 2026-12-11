export interface ChatBackgroundCandidate {
  pet_id: string;
  asset: string;
  label: string;
  kind: "identity" | "reference" | "current" | "local";
  preview_data_url: string;
}

export interface ChatBackgroundEditor {
  pet_id: string;
  background_asset: string | null;
  background_overridden?: boolean;
  background_opacity: number;
  candidates: ChatBackgroundCandidate[];
}

export interface SpeechAppearanceDraft {
  style: string;
  fill: string;
  outline: string;
  color: string;
  duration: number;
}

export type AppearanceDirectoryKind = "image" | "upload" | "export";
