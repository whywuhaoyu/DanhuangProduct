import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isTauri } from "./runtime";
import type { MemoryCandidate, MemoryCreateInput, MemoryDeleteInput, MemoryReviewInput, MemoryUpdateInput, PetMemorySnapshot } from "../types/memory";

// 浏览器使用虚构、仅留在当前页面内存里的演示内容，不读写本机数据。
const previews = new Map<string, PetMemorySnapshot>();
const copy = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;
function demoCandidates(): MemoryCandidate[] {
  return [
    { id: "demo-candidate-1", category: "preference", text: "喜欢在周末清晨散步。", sources: [{ turn_id: "demo-turn-1", text: "我喜欢周末早上出门走走，那时候很安静。", time: "2026-10-22T08:00:00+08:00" }] },
    { id: "demo-candidate-2", category: "profile", text: "正在学习做简单的家常菜。", sources: [{ turn_id: "demo-turn-2", text: "我最近在学做家常菜，先从番茄炒蛋开始。", time: "2026-10-22T09:00:00+08:00" }] },
    { id: "demo-candidate-3", category: "experience", text: "和朋友一起完成了一次海边徒步。", sources: [{ turn_id: "demo-turn-3", text: "上周和朋友走完了海边步道，是一次难忘的徒步。", time: "2026-10-22T10:00:00+08:00" }] },
  ];
}
function preview(petId: string) {
  if (!previews.has(petId)) {
    const scenario = new URLSearchParams(window.location.search).get("memoryPreview");
    const now = new Date().toISOString();
    const reviewing = scenario === "review";
    previews.set(petId, {
      pet_id: petId, revision: 0, enabled: Boolean(scenario && scenario !== "empty"),
      status: reviewing ? "review" : scenario === "failed" ? "failed" : "idle",
      pending_turn_count: scenario === "learning" ? 9 : reviewing ? 0 : 3,
      threshold: 10, last_error: scenario === "failed" ? "演示：AI 服务暂时没有返回可用结果，请重试。" : "",
      updated_at: now, stats: { processed_turn_count: reviewing ? 10 : 0, completed_batch_count: reviewing ? 1 : 0 },
      pending_batch: reviewing ? { id: "demo-batch-1", created_at: now, turn_count: 10, candidates: demoCandidates() } : null,
      memories: scenario === "empty" ? [] : [{ id: "demo-memory-1", category: "preference", text: "喜欢舒缓的轻音乐。", enabled: true, created_at: now, updated_at: now }],
      legacy_memories: [{ category: "preference", text: "喜欢和桌宠分享今天的小事。" }], learned_phrases: ["慢慢来", "今天也辛苦了"],
    });
  }
  return previews.get(petId)!;
}
function expectRevision(state: PetMemorySnapshot, revision: number) {
  if (state.revision !== revision) throw new Error("记忆已在其他窗口更新，请刷新后重试。");
}
function changed(state: PetMemorySnapshot) {
  state.revision++;
  state.updated_at = new Date().toISOString();
  return copy(state);
}

export const memoryApi = {
  async get(petId: string): Promise<PetMemorySnapshot> {
    return isTauri() ? invoke("get_pet_memory", { petId }) : copy(preview(petId));
  },
  async setEnabled(petId: string, enabled: boolean, expectedRevision: number): Promise<PetMemorySnapshot> {
    if (isTauri()) return invoke("set_pet_memory_enabled", { petId, enabled, expectedRevision });
    const state = preview(petId);
    expectRevision(state, expectedRevision);
    state.enabled = enabled;
    state.last_error = "";
    state.status = state.pending_batch ? "review" : "idle";
    // 演示数据固定提供三轮新对话，让浏览器可以检查审核界面。
    state.pending_turn_count = enabled ? 3 : 0;
    return changed(state);
  },
  async extract(petId: string): Promise<PetMemorySnapshot> {
    if (isTauri()) return invoke("extract_pet_memory", { petId });
    const state = preview(petId);
    if (!state.enabled) throw new Error("请先开启 AI 记忆整理。");
    if (state.pending_batch) throw new Error("请先审核当前候选。");
    if (!state.pending_turn_count) throw new Error("还没有可整理的新对话。");
    state.pending_batch = { id: `demo-batch-${state.revision + 1}`, created_at: new Date().toISOString(), turn_count: state.pending_turn_count, candidates: demoCandidates() };
    state.stats.processed_turn_count += state.pending_turn_count;
    state.stats.completed_batch_count++;
    state.pending_turn_count = 0;
    state.status = "review";
    state.last_error = "";
    return changed(state);
  },
  async review(input: MemoryReviewInput): Promise<PetMemorySnapshot> {
    if (isTauri()) return invoke("review_pet_memory", { input });
    const state = preview(input.pet_id);
    expectRevision(state, input.expected_revision);
    if (state.pending_batch?.id !== input.batch_id) throw new Error("候选批次已更新，请刷新后重试。");
    for (const decision of input.decisions) {
      if (!decision.save) continue;
      const now = new Date().toISOString();
      state.memories.push({ id: `${input.batch_id}-${decision.candidate_id}`, category: decision.category, text: decision.text.trim(), enabled: true, created_at: now, updated_at: now });
    }
    state.pending_batch = null;
    state.status = "idle";
    return changed(state);
  },
  async update(input: MemoryUpdateInput): Promise<PetMemorySnapshot> {
    if (isTauri()) return invoke("update_pet_memory", { input });
    const state = preview(input.pet_id);
    expectRevision(state, input.expected_revision);
    const item = state.memories.find(memory => memory.id === input.memory_id);
    if (!item) throw new Error("这条记忆已不存在，请刷新后重试。");
    Object.assign(item, { category: input.category, text: input.text.trim(), enabled: input.enabled, updated_at: new Date().toISOString() });
    return changed(state);
  },
  async create(input: MemoryCreateInput): Promise<PetMemorySnapshot> {
    if (isTauri()) return invoke("create_pet_memory", { input });
    const state = preview(input.pet_id);
    expectRevision(state, input.expected_revision);
    const now = new Date().toISOString();
    state.memories.push({ id: `manual-${crypto.randomUUID()}`, category: input.category, text: input.text.trim(), enabled: true, created_at: now, updated_at: now });
    return changed(state);
  },
  async delete(input: MemoryDeleteInput): Promise<PetMemorySnapshot> {
    if (isTauri()) return invoke("delete_pet_memory", { input });
    const state = preview(input.pet_id);
    expectRevision(state, input.expected_revision);
    state.memories = state.memories.filter(memory => memory.id !== input.memory_id);
    return changed(state);
  },
  async export(petId: string): Promise<{ saved: boolean }> {
    return isTauri() ? invoke("export_pet_memory", { petId }) : { saved: false };
  },
};

export async function listenMemoryChanges(callback: (petId?: string) => void): Promise<UnlistenFn> {
  if (!isTauri()) return () => {};
  const stops: UnlistenFn[] = [];
  try {
    stops.push(await listen<{ pet_id: string }>("pet-memory-changed", event => callback(event.payload.pet_id)));
    stops.push(await listen("chat-changed", () => callback()));
    return () => stops.forEach(stop => stop());
  } catch (error) {
    stops.forEach(stop => stop());
    throw error;
  }
}
