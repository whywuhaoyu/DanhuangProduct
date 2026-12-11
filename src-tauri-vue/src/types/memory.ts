export type MemoryCategory = "profile" | "preference" | "experience";

export interface MemorySource { turn_id: string; text: string; time: string }
export interface MemoryCandidate {
  id: string;
  category: MemoryCategory;
  text: string;
  sources: MemorySource[];
}
export interface SemanticMemory {
  id: string;
  category: MemoryCategory;
  text: string;
  enabled: boolean;
  created_at: string;
  updated_at: string;
}
export interface PetMemorySnapshot {
  pet_id: string;
  revision: number;
  enabled: boolean;
  status: "idle" | "extracting" | "review" | "failed";
  pending_turn_count: number;
  threshold: number;
  last_error: string;
  updated_at: string;
  stats: { processed_turn_count: number; completed_batch_count: number };
  pending_batch: null | { id: string; created_at: string; turn_count: number; candidates: MemoryCandidate[] };
  memories: SemanticMemory[];
  legacy_memories: { category: string; text: string }[];
  learned_phrases: string[];
}
export interface MemoryReviewInput {
  pet_id: string;
  batch_id: string;
  expected_revision: number;
  decisions: { candidate_id: string; save: boolean; category: MemoryCategory; text: string }[];
}
export interface MemoryUpdateInput {
  pet_id: string;
  memory_id: string;
  expected_revision: number;
  category: MemoryCategory;
  text: string;
  enabled: boolean;
}

export interface MemoryCreateInput {
  pet_id: string;
  expected_revision: number;
  category: MemoryCategory;
  text: string;
}

export interface MemoryDeleteInput {
  pet_id: string;
  memory_id: string;
  expected_revision: number;
}
