<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { BookOpen, Check, Download, Pause, Plus, RefreshCw, Search, Sparkles, Trash2 } from "@lucide/vue";
import AppSelect from "../../components/AppSelect.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import ModalDialog from "../../components/ModalDialog.vue";
import { isTauri } from "../../api/runtime";
import { listenMemoryChanges, memoryApi } from "../../api/memory";
import { toUserFacingError } from "../../composables/userError";
import type { MemoryCandidate, MemoryCategory, PetMemorySnapshot, SemanticMemory } from "../../types/memory";
import type { ArchiveDetail } from "../../types/runtime";
import "./memory.css";

const props = defineProps<{ petId: string; petName: string; active: boolean; archiveDetail: ArchiveDetail | null }>();
const emit = defineEmits<{ dirtyChanged: [value: boolean]; busyChanged: [value: boolean] }>();
type CandidateDraft = MemoryCandidate & { save: boolean };
const categories: { id: MemoryCategory; label: string }[] = [
  { id: "profile", label: "个人概况" }, { id: "preference", label: "偏好习惯" }, { id: "experience", label: "重要经历" },
];
const snapshot = ref<PetMemorySnapshot | null>(null);
const candidates = ref<CandidateDraft[]>([]);
const candidateBaseline = ref("");
const loading = ref(false);
const busy = ref("");
const error = ref("");
const notice = ref("");
const stale = ref(false);
const listenerError = ref(false);
const enableDialog = ref(false);
const reviewDialog = ref(false);
const editing = ref<SemanticMemory | null>(null);
const editBaseline = ref("");
const editRevision = ref<number | null>(null);
const creating = ref(false);
const createCategory = ref<MemoryCategory>("preference");
const createText = ref("");
const deletingMemory = ref<SemanticMemory | null>(null);
const memoryQuery = ref("");
const discardAction = ref<(() => void) | null>(null);
let requestRevision = 0;
let disposed = false;
let unlisten: (() => void) | null = null;
let refreshAfterBusy = false;
const preview = !isTauri();
const serializeCandidates = () => JSON.stringify(candidates.value.map(({ id, category, text, save }) => ({ id, category, text, save })));
const candidateDirty = computed(() => serializeCandidates() !== candidateBaseline.value && Boolean(snapshot.value));
const editDirty = computed(() => Boolean(editing.value && JSON.stringify(editing.value) !== editBaseline.value));
const createDirty = computed(() => Boolean(creating.value && createText.value.trim()));
const dirty = computed(() => candidateDirty.value || editDirty.value || createDirty.value);
const selectedCount = computed(() => candidates.value.filter(item => item.save).length);
const invalidSelection = computed(() => candidates.value.some(item => item.save && !item.text.trim()));
const confirmedCount = computed(() => snapshot.value?.memories.filter(item => item.enabled).length ?? 0);
const disabledCount = computed(() => snapshot.value?.memories.filter(item => !item.enabled).length ?? 0);
const memoryGroups = computed(() => {
  const kw = memoryQuery.value.trim().toLowerCase();
  return categories.map(category => ({ ...category,
    items: (snapshot.value?.memories ?? []).filter(memory =>
      memory.category === category.id && (!kw || memory.text.toLowerCase().includes(kw)),
    ),
  })).filter(group => group.items.length);
});
const extracting = computed(() => snapshot.value?.status === "extracting" || busy.value === "extract");
const reviewBatch = computed(() => snapshot.value?.status === "review" ? snapshot.value.pending_batch : null);
const actionLocked = computed(() => Boolean(busy.value) || loading.value || stale.value);
const currentArchive = computed(() => props.archiveDetail?.summary.pet.id === props.petId ? props.archiveDetail : null);
const progressLabel = computed(() => {
  if (!snapshot.value?.enabled) return "开启后，只整理新发生的对话";
  if (reviewBatch.value) return "审核后，下一次聊天或手动操作可继续整理";
  if (extracting.value) return "正在整理这批新对话…";
  return `已积累 ${snapshot.value.pending_turn_count} 轮新对话 · 满 ${snapshot.value.threshold} 轮自动整理`;
});

function categoryLabel(value: string) { return categories.find(item => item.id === value)?.label ?? (value || "历史记录"); }
function moodLabel(value: string) {
  return ({ quiet: "安静", happy: "开心", worried: "担心", caring: "关心" } as Record<string, string>)[value] ?? (value ? "其他已记录情绪" : "未记录");
}
function dateLabel(value: string) {
  const date = new Date(value);
  return !value || Number.isNaN(date.getTime()) ? "日期未记录" : date.toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
}
function resetCandidateDrafts() {
  candidates.value = (snapshot.value?.pending_batch?.candidates ?? []).map(item => ({ ...item, sources: item.sources.map(source => ({ ...source })), save: false }));
  candidateBaseline.value = serializeCandidates();
}
function acceptSnapshot(value: PetMemorySnapshot, reset = false) {
  if (value.pet_id !== props.petId) return;
  const sameBatch = reviewBatch.value?.id === (value.status === "review" ? value.pending_batch?.id : undefined);
  snapshot.value = value;
  if (reset || !sameBatch) resetCandidateDrafts();
  stale.value = false;
}
async function refresh(force = false) {
  if (disposed || !props.petId) return;
  if (busy.value) { refreshAfterBusy = true; return; }
  const request = ++requestRevision;
  const petId = props.petId;
  loading.value = true;
  error.value = "";
  try {
    const value = await memoryApi.get(petId);
    if (disposed || request !== requestRevision || petId !== props.petId) return;
    // 用户可能在读取期间开始编辑，保留已经输入的内容。
    if ((dirty.value || editing.value) && !force) {
      if (value.revision !== snapshot.value?.revision) stale.value = true;
      return;
    }
    acceptSnapshot(value, true);
  } catch (reason) {
    if (request === requestRevision && !disposed) error.value = toUserFacingError(reason, "陪伴记忆暂时无法读取，请重试。");
  } finally {
    if (request === requestRevision) loading.value = false;
  }
}
function discardDraft() {
  editing.value = null;
  editRevision.value = null;
  creating.value = false;
  createText.value = "";
  resetCandidateDrafts();
  discardAction.value = null;
  reviewDialog.value = false;
  enableDialog.value = false;
}
function requestRefresh() {
  if (dirty.value) discardAction.value = () => { discardDraft(); void refresh(true); };
  else { discardDraft(); void refresh(true); }
}
function confirmDiscard() {
  const action = discardAction.value;
  discardAction.value = null;
  action?.();
}
async function mutate(kind: string, action: (petId: string) => Promise<PetMemorySnapshot>, message: string) {
  if (!snapshot.value || busy.value) return;
  const petId = props.petId;
  const request = ++requestRevision;
  busy.value = kind;
  error.value = "";
  notice.value = "";
  try {
    const value = await action(petId);
    if (disposed || request !== requestRevision || petId !== props.petId) return;
    acceptSnapshot(value, kind === "review");
    if (kind === "edit") { editing.value = null; editRevision.value = null; }
    const resultMessage = kind === "extract"
      ? value.status === "failed" ? ""
        : value.status === "extracting" ? "这批对话仍在整理中，请稍候。"
          : value.status === "idle" ? "这批对话没有提取到新的记忆候选" : message
      : message;
    notice.value = resultMessage && preview ? `演示：${resultMessage}，未写入本机。` : resultMessage;
  } catch (reason) {
    if (request === requestRevision && !disposed) {
      error.value = toUserFacingError(reason, "这次操作没有完成，请重试。现有记忆已保留。");
      // 修订冲突要保留草稿，同时让用户知道需要先重新读取。
      if (error.value.includes("其他窗口") || error.value.includes("批次已更新")) stale.value = true;
    }
  } finally {
    if (request === requestRevision) busy.value = "";
    if (refreshAfterBusy && !disposed) {
      refreshAfterBusy = false;
      void refresh();
    }
  }
}
function requestToggle() {
  if (!snapshot.value || actionLocked.value) return;
  if (!snapshot.value.enabled) enableDialog.value = true;
  else void setEnabled(false);
}
async function setEnabled(enabled: boolean) {
  const revision = snapshot.value?.revision;
  if (revision === undefined) return;
  enableDialog.value = false;
  await mutate("toggle", petId => memoryApi.setEnabled(petId, enabled, revision), enabled ? "已开启 AI 记忆整理" : "已关闭自动整理，已确认记忆仍可用于聊天");
}
async function extract() {
  await mutate("extract", petId => memoryApi.extract(petId), "本批对话已整理完成");
}
async function review() {
  const state = snapshot.value;
  if (!state?.pending_batch || state.status !== "review" || invalidSelection.value) return;
  const input = { pet_id: props.petId, batch_id: state.pending_batch.id, expected_revision: state.revision,
    decisions: candidates.value.map(item => ({ candidate_id: item.id, save: item.save, category: item.category, text: item.text.trim() })) };
  reviewDialog.value = false;
  await mutate("review", () => memoryApi.review(input), selectedCount.value ? "已保存选中的记忆，其余候选已忽略" : "已忽略本批候选");
}
function editMemory(item: SemanticMemory) {
  if (!snapshot.value || actionLocked.value) return;
  editing.value = { ...item };
  editBaseline.value = JSON.stringify(editing.value);
  editRevision.value = snapshot.value.revision;
}
function closeEditor() {
  const close = () => { editing.value = null; editRevision.value = null; };
  if (editDirty.value) discardAction.value = close;
  else close();
}
async function saveMemory() {
  if (!editing.value?.text.trim() || !snapshot.value || editRevision.value === null || actionLocked.value) return;
  const item = { ...editing.value };
  const input = { pet_id: props.petId, memory_id: item.id, expected_revision: editRevision.value, category: item.category, text: item.text.trim(), enabled: item.enabled };
  await mutate("edit", () => memoryApi.update(input), "已更新这条记忆");
}
async function toggleMemory(item: SemanticMemory) {
  if (!snapshot.value) return;
  const input = { pet_id: props.petId, memory_id: item.id, expected_revision: snapshot.value.revision, category: item.category, text: item.text, enabled: !item.enabled };
  await mutate("memory-toggle", () => memoryApi.update(input), item.enabled ? "已停用这条记忆，后续聊天不再使用" : "已启用这条记忆");
}
function openCreateMemory() {
  if (!snapshot.value || actionLocked.value) return;
  createCategory.value = "preference";
  createText.value = "";
  creating.value = true;
}
async function createMemory() {
  if (!snapshot.value || !createText.value.trim() || actionLocked.value) return;
  const rev = snapshot.value.revision;
  const category = createCategory.value;
  const text = createText.value.trim();
  await mutate("create", petId => memoryApi.create({ pet_id: petId, expected_revision: rev, category, text }), "已添加这条记忆");
  if (!error.value) { creating.value = false; createText.value = ""; }
}
async function confirmDeleteMemory() {
  const target = deletingMemory.value;
  if (!target || !snapshot.value || actionLocked.value) return;
  const rev = snapshot.value.revision;
  deletingMemory.value = null;
  await mutate("delete", petId => memoryApi.delete({ pet_id: petId, memory_id: target.id, expected_revision: rev }), "已永久删除这条记忆");
}
async function exportMemory() {
  if (busy.value) return;
  if (preview) { notice.value = "演示模式不保存文件。桌面版会打开本机保存对话框。"; return; }
  const petId = props.petId;
  const request = ++requestRevision;
  busy.value = "export";
  error.value = "";
  notice.value = "";
  try {
    const result = await memoryApi.export(petId);
    if (request === requestRevision && petId === props.petId && result.saved) notice.value = "记忆已导出，仅包含已启用的确认记忆、学习统计和常用表达。";
  } catch (reason) {
    if (request === requestRevision) error.value = toUserFacingError(reason, "导出没有完成，原有记忆没有改动。");
  } finally {
    if (request === requestRevision) busy.value = "";
    if (refreshAfterBusy) { refreshAfterBusy = false; void refresh(); }
  }
}
function handleBeforeUnload(event: BeforeUnloadEvent) {
  if (dirty.value) { event.preventDefault(); event.returnValue = ""; }
}
watch(dirty, value => emit("dirtyChanged", value), { immediate: true });
watch(busy, value => emit("busyChanged", Boolean(value)), { immediate: true });
watch(() => props.petId, () => {
  requestRevision++;
  snapshot.value = null;
  candidates.value = [];
  candidateBaseline.value = "[]";
  editing.value = null;
  editRevision.value = null;
  error.value = "";
  notice.value = "";
  stale.value = false;
  void refresh(true);
});
watch(() => props.active, active => {
  if (active) void refresh();
  else { enableDialog.value = false; reviewDialog.value = false; }
});
onMounted(async () => {
  window.addEventListener("beforeunload", handleBeforeUnload);
  void refresh();
  try {
    const stop = await listenMemoryChanges(petId => {
      if (!petId || petId === props.petId) {
        if (props.active) void refresh();
        else stale.value = true;
      }
    });
    if (disposed) stop(); else unlisten = stop;
  } catch { listenerError.value = true; }
});
onBeforeUnmount(() => {
  disposed = true;
  requestRevision++;
  unlisten?.();
  window.removeEventListener("beforeunload", handleBeforeUnload);
  emit("dirtyChanged", false);
  emit("busyChanged", false);
});
defineExpose({ refresh: requestRefresh, discardDraft });
</script>

<template>
  <section class="memory-workspace" aria-label="陪伴记忆" :aria-busy="loading || Boolean(busy)">
    <p v-if="preview" class="memory-demo" role="note">浏览器演示 · 以下为虚构内容，操作仅在当前页面有效，不读取或保存本机记忆。</p>
    <div v-if="error" class="memory-banner memory-error" role="alert"><span>{{ error }}</span><button class="recall-button" type="button" :disabled="Boolean(busy)" @click="requestRefresh">重新读取</button></div>
    <p v-if="notice" class="memory-banner" role="status">{{ notice }}</p>
    <div v-if="stale" class="memory-banner" role="status"><span>已有新记录，当前编辑已保留。重新读取将放弃未保存的修改。</span><button class="recall-button" type="button" :disabled="Boolean(busy)" @click="requestRefresh">重新读取</button></div>
    <p v-if="listenerError" class="memory-banner">自动刷新暂时不可用，可用右上角刷新按钮重新读取。</p>
    <div v-if="loading && !snapshot" class="recall-state" role="status">正在读取陪伴记忆…</div>
    <template v-else-if="snapshot">
      <header class="memory-intro"><div><h2>和{{ petName }}的陪伴记忆</h2></div><button class="recall-button" type="button" :disabled="actionLocked" @click="exportMemory"><Download :size="15" />{{ busy === 'export' ? '导出中…' : '导出记忆' }}</button></header>

      <section class="memory-learning" aria-labelledby="memory-learning-title">
        <div class="memory-learning-heading"><span class="memory-icon"><Sparkles :size="18" /></span><div><h3 id="memory-learning-title">AI 记忆整理 <span class="memory-state-pill" :class="{ enabled: snapshot.enabled }">{{ snapshot.enabled ? '已开启' : '未开启' }}</span></h3><p>仅整理开启后的新对话，不补读之前或关闭期间的聊天。</p></div><button class="memory-switch" type="button" role="switch" :aria-checked="snapshot.enabled" aria-label="AI 记忆整理" :disabled="actionLocked" @click="requestToggle"><span /></button></div>
        <p class="memory-privacy">整理时，会额外将待整理的新对话发送给当前配置的 AI 服务。候选经你确认后，才会用于聊天。</p>
        <div class="memory-learning-footer"><div><p class="memory-progress"><Pause v-if="reviewBatch" :size="14" /><RefreshCw v-else-if="extracting" :size="14" class="memory-spinning" /><span>{{ progressLabel }}</span></p><span v-if="snapshot.enabled && !reviewBatch && !extracting" class="memory-progress-track" aria-hidden="true"><i :style="{ width: `${Math.min(100, snapshot.pending_turn_count / Math.max(1, snapshot.threshold) * 100)}%` }" /></span></div><button class="recall-button" type="button" :disabled="actionLocked || !snapshot.enabled || Boolean(reviewBatch) || extracting || (snapshot.pending_turn_count === 0 && snapshot.status !== 'failed')" @click="extract">{{ extracting ? '整理中…' : snapshot.status === 'failed' ? '重试整理' : '整理新对话' }}</button></div>
        <div v-if="snapshot.status === 'failed'" class="memory-inline-error" role="alert"><strong>这次整理没有完成</strong><p>{{ snapshot.last_error || '请检查 AI 配置后手动重试。已有记忆没有改动。' }}</p><span>失败后不会自动重复发送，点击“重试整理”再试一次。</span></div>
      </section>

      <section v-if="reviewBatch" class="memory-review" aria-labelledby="memory-review-title">
        <div class="memory-section-heading"><div><h3 id="memory-review-title">待你确认 <span class="memory-count">{{ candidates.length }}</span></h3><p>来自 {{ reviewBatch.turn_count }} 轮新对话 · {{ dateLabel(reviewBatch.created_at) }}</p></div><span v-if="candidateDirty" class="memory-unsaved">有未保存的选择或修改</span><span v-else class="memory-muted">确认前不会用于聊天</span></div>
        <p class="memory-review-help">核对内容和来源，再勾选想留下的记忆。未勾选的候选会在提交时忽略。</p>
        <article v-for="candidate in candidates" :key="candidate.id" class="memory-candidate" :class="{ selected: candidate.save }">
          <label class="memory-candidate-check"><input v-model="candidate.save" type="checkbox" :disabled="actionLocked" :aria-label="`保存候选：${candidate.text}`" /><span class="memory-check-mark"><Check :size="12" /></span></label>
          <div class="memory-candidate-body"><div class="memory-candidate-top"><AppSelect v-model="candidate.category" variant="stitch" :options="categories" label="记忆分类" :disabled="actionLocked" /><span class="memory-muted">可修改内容</span></div><textarea v-model="candidate.text" rows="2" maxlength="300" :disabled="actionLocked" :aria-label="`${categoryLabel(candidate.category)}候选内容`" /><details class="memory-sources"><summary>查看来源依据 · {{ candidate.sources.length }} 处</summary><blockquote v-for="source in candidate.sources" :key="source.turn_id"><p>{{ source.text }}</p><time>{{ dateLabel(source.time) }} · 我说的话</time></blockquote></details></div>
        </article>
        <div class="memory-review-footer"><span>已选 {{ selectedCount }} 条 · 将忽略 {{ candidates.length - selectedCount }} 条</span><button class="recall-button recall-primary" type="button" :disabled="actionLocked || invalidSelection" @click="reviewDialog = true">{{ selectedCount ? `保存 ${selectedCount} 条记忆` : '忽略本批候选' }}</button></div>
        <p v-if="invalidSelection" class="memory-inline-error" role="alert">已选中的记忆内容不能为空。</p>
      </section>

      <section class="memory-confirmed" aria-labelledby="memory-confirmed-title">
        <div class="memory-section-heading">
          <div><h3 id="memory-confirmed-title">已确认的记忆 <span class="memory-count">{{ confirmedCount }}</span></h3><p>启用中的记忆会用于后续聊天。{{ disabledCount ? `另有 ${disabledCount} 条已停用。` : '' }}</p></div>
          <div class="memory-confirmed-tools">
            <label v-if="snapshot.memories.length" class="memory-search"><Search :size="14" aria-hidden="true" /><input v-model="memoryQuery" type="text" placeholder="搜索记忆…" aria-label="搜索已确认记忆" /></label>
            <button class="recall-button" type="button" :disabled="actionLocked" @click="openCreateMemory"><Plus :size="14" />手动新增</button>
          </div>
        </div>
        <div v-if="!snapshot.memories.length" class="memory-empty"><BookOpen :size="21" /><div><strong>还没有确认过的记忆</strong><p>你可以手动新增，或开启 AI 自动整理后审核留下。</p></div></div>
        <div v-else-if="!memoryGroups.length" class="memory-empty"><Search :size="20" /><div><strong>没有匹配的记忆</strong><p>换个关键词试试。</p></div></div>
        <section v-for="group in memoryGroups" :key="group.id" class="memory-group" :aria-label="group.label">
          <h4>{{ group.label }}</h4>
          <article v-for="memory in group.items" :key="memory.id" class="memory-saved-row" :class="{ inactive: !memory.enabled }">
            <div><p>{{ memory.text }}</p><span v-if="!memory.enabled" class="memory-muted">已停用</span></div>
            <div class="memory-row-actions"><button class="recall-button recall-ghost" type="button" :disabled="actionLocked" @click="editMemory(memory)">编辑</button><button class="recall-button recall-ghost" type="button" :disabled="actionLocked" @click="toggleMemory(memory)">{{ memory.enabled ? '停用' : '启用' }}</button><button class="recall-button recall-ghost danger" type="button" :disabled="actionLocked" title="删除这条记忆" aria-label="删除这条记忆" @click="deletingMemory = memory"><Trash2 :size="14" /></button></div>
          </article>
        </section>
      </section>

      <details class="memory-history">
        <summary>历史记忆与陪伴记录 <span class="memory-muted">保留原有使用方式，不会重新提炼</span></summary>
        <dl class="memory-stats"><div><dt>累计陪伴</dt><dd>{{ currentArchive?.summary.companion.hours ?? '—' }} <small>小时</small></dd></div><div><dt>累计回复</dt><dd>{{ currentArchive?.memory.reply_count ?? '—' }} <small>次</small></dd></div><div><dt>已整理对话</dt><dd>{{ snapshot.stats.processed_turn_count }} <small>轮</small></dd></div><div><dt>整理批次</dt><dd>{{ snapshot.stats.completed_batch_count }} <small>批</small></dd></div></dl>
        <p v-if="currentArchive" class="memory-muted">最近情绪：{{ moodLabel(currentArchive.memory.last_mood) }} · 最近记录：{{ dateLabel(currentArchive.memory.updated_at) }}</p>
        <ul v-if="snapshot.legacy_memories.length" class="memory-legacy-list"><li v-for="(memory, index) in snapshot.legacy_memories" :key="index"><span>{{ categoryLabel(memory.category) }}</span>{{ memory.text }}</li></ul>
        <details class="memory-phrases"><summary>记住的表达 <span>{{ snapshot.learned_phrases.length }}</span></summary><p v-if="!snapshot.learned_phrases.length" class="memory-muted">还没有保存的常用表达。</p><ul v-else><li v-for="(phrase, index) in snapshot.learned_phrases" :key="index">{{ phrase }}</li></ul></details>
        <details v-if="currentArchive?.months.length" class="memory-phrases"><summary>按月查看相伴日期</summary><div v-for="month in currentArchive.months" :key="month.month"><strong>{{ month.month }}</strong><p class="memory-muted">{{ month.active_dates.join(' · ') }}</p></div></details>
      </details>
      <p class="memory-export-note">导出仅包含所选宠物已确认且启用的记忆、学习统计和常用表达，不包含完整聊天、待审候选或来源原文。</p>
    </template>

    <ConfirmDialog v-if="enableDialog && active" title="开启 AI 记忆整理？" :description="`开启后，会将和${petName}新发生的对话额外发送给当前配置的 AI 服务，生成记忆候选。每满 ${snapshot?.threshold ?? 10} 轮自动整理，也可以手动整理；候选只有经你确认后才会用于聊天。`" confirm-label="开启并从新对话开始" @cancel="enableDialog = false" @confirm="setEnabled(true)"><p class="memory-dialog-note">过去的聊天及关闭期间的聊天不会补读。你可以随时关闭；关闭整理不会停用已确认的记忆。</p></ConfirmDialog>
    <ModalDialog v-if="creating && active" title="手动新增陪伴记忆" description="直接记录希望宠物记住的偏好或经历，会用于后续对话。" :busy="Boolean(busy)" @close="creating = false">
      <div class="memory-edit-fields">
        <div class="field"><span>记忆分类</span><AppSelect v-model="createCategory" variant="stitch" :options="categories" label="记忆分类" :disabled="actionLocked" /></div>
        <label>记忆内容<textarea v-model="createText" rows="3" maxlength="300" placeholder="例如：喜欢晚上喝热牛奶，不喜欢太晚熬夜" :disabled="actionLocked" /></label>
      </div>
      <template #footer><button class="recall-button" type="button" :disabled="Boolean(busy)" @click="creating = false">取消</button><button class="recall-button recall-primary" type="button" :disabled="actionLocked || !createText.trim()" @click="createMemory">{{ busy === 'create' ? '正在添加…' : '保存记忆' }}</button></template>
    </ModalDialog>
    <ConfirmDialog v-if="deletingMemory && active" title="永久删除这条记忆？" :description="`删除后将不再保留「${deletingMemory.text.slice(0, 60)}」，后续聊天也不会再引用。`" confirm-label="确认删除" danger :busy="Boolean(busy)" @cancel="deletingMemory = null" @confirm="confirmDeleteMemory" />
    <ConfirmDialog v-if="reviewDialog && active" :title="selectedCount ? '保存选中的记忆？' : '忽略这批候选？'" :description="`将保存 ${selectedCount} 条记忆，并忽略其余 ${candidates.length - selectedCount} 条候选。保存的记忆会用于和${petName}之后的聊天。`" :confirm-label="selectedCount ? '确认保存' : '确认忽略'" @cancel="reviewDialog = false" @confirm="review" />
    <ModalDialog v-if="editing && active" title="编辑这条记忆" description="修改后会用于之后的聊天；停用后仍保留在列表中。" :busy="Boolean(busy)" @close="closeEditor"><div class="memory-edit-fields"><div class="field"><span>记忆分类</span><AppSelect v-model="editing.category" variant="stitch" :options="categories" label="记忆分类" :disabled="actionLocked" /></div><label>记忆内容<textarea v-model="editing.text" rows="4" maxlength="300" :disabled="actionLocked" /></label><label class="memory-edit-enabled"><input v-model="editing.enabled" type="checkbox" :disabled="actionLocked" />用于后续聊天</label><p v-if="stale" class="memory-inline-error">记忆已更新。当前编辑已保留，请关闭编辑框并重新读取后再修改。</p><p v-if="error" class="memory-inline-error" role="alert">{{ error }}</p></div><template #footer><button class="recall-button" type="button" :disabled="Boolean(busy)" @click="closeEditor">取消</button><button class="recall-button recall-primary" type="button" :disabled="actionLocked || !editing.text.trim() || !editDirty" @click="saveMemory">{{ busy === 'edit' ? '保存中…' : '保存修改' }}</button></template></ModalDialog>
    <ConfirmDialog v-if="discardAction && active" title="放弃未保存的修改？" description="尚未保存的候选选择或文字修改不会保留，已保存的记忆不受影响。" confirm-label="放弃修改" @cancel="discardAction = null" @confirm="confirmDiscard" />
  </section>
</template>
