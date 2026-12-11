<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { BookOpen, CalendarDays, ChevronLeft, ChevronRight, ExternalLink, MessageCircle, RefreshCw, Search, X } from "@lucide/vue";
import { openUrl } from "@tauri-apps/plugin-opener";
import AppSelect from "../../components/AppSelect.vue";
import DateTimePicker from "../../components/DateTimePicker.vue";
import PetBrandAvatar from "../../components/PetBrandAvatar.vue";
import StoryReader from "./StoryReader.vue";
import ModalDialog from "../../components/ModalDialog.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import MemoryWorkspace from "./MemoryWorkspace.vue";
import { isTauri, runtimeApi } from "../../api/runtime";
import { listenMemoryChanges } from "../../api/memory";
import { toUserFacingError } from "../../composables/userError";
import type { ArchiveDetail, ArchivePetSummary, ChatHistoryPage, StorySummary } from "../../types/runtime";
import "./recall.css";

const props = defineProps<{ currentPetId: string; active: boolean }>();
const emit = defineEmits<{ manageStories: [petId: string, petName: string, storyId?: string]; selectedPetChanged: [petId: string]; dirtyChanged: [value: boolean]; busyChanged: [value: boolean] }>();
const archives = ref<ArchivePetSummary[]>([]);
const selectedId = ref(props.currentPetId);
watch(selectedId, petId => emit("selectedPetChanged", petId), { immediate: true, flush: "sync" });
const selectedArchivePet = computed(() => archives.value.find(item => item.pet.id === selectedId.value)?.pet ?? null);
const petName = computed(() => selectedArchivePet.value?.display_name ?? "桌宠");
const chatKeyword = ref("");
let keywordTimer = 0;
const tab = ref<"messages" | "stories" | "memory">("messages");
const tabs = [{ id: "messages" as const, label: "对话记录" }, { id: "memory" as const, label: "AI 记忆" }, { id: "stories" as const, label: "故事" }];
const petsLoading = ref(false);
const petsError = ref("");
const loading = ref(false);
const error = ref("");
const history = ref<ChatHistoryPage | null>(null);
const detail = ref<ArchiveDetail | null>(null);
const stories = ref<StorySummary[]>([]);
const reading = ref<StorySummary | null>(null);
const scroller = ref<HTMLElement | null>(null);
const start = ref("");
const end = ref("");
const draftStart = ref("");
const draftEnd = ref("");
const rangeOpen = ref(false);
const rangeError = ref("");
const rangeToday = ref(new Date());
const memoryView = ref<InstanceType<typeof MemoryWorkspace> | null>(null);
const memoryDirty = ref(false);
const memoryBusy = ref(false);
const pendingMemoryNavigation = ref<(() => void) | null>(null);
function rangeDateLabel(value: string) {
  const [year, month, day] = value.split("-").map(Number);
  return `${year}年${month}月${day}日`;
}
function rangeSummary(from: string, to: string) {
  if (!from && !to) return "全部日期";
  if (from && from === to) return rangeDateLabel(from);
  if (!from) return `${rangeDateLabel(to)}及以前`;
  if (!to) return `${rangeDateLabel(from)}起`;
  return `${rangeDateLabel(from)} — ${rangeDateLabel(to)}`;
}
const rangeLabel = computed(() => rangeSummary(start.value, end.value));
const draftRangeLabel = computed(() => rangeSummary(draftStart.value, draftEnd.value));
const rangePresets = [{ id: "today", label: "今天" }, { id: "week", label: "最近7天" }, { id: "month", label: "本月" }, { id: "all", label: "全部日期" }] as const;
type RangePreset = typeof rangePresets[number]["id"];
function localDateKey(date: Date) {
  return `${String(date.getFullYear()).padStart(4, "0")}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}
function presetBounds(preset: RangePreset) {
  const today = rangeToday.value;
  const to = localDateKey(today);
  if (preset === "all") return { from: "", to: "" };
  if (preset === "today") return { from: to, to };
  const from = new Date(today.getFullYear(), today.getMonth(), preset === "month" ? 1 : today.getDate() - 6, 12);
  return { from: localDateKey(from), to };
}
const selectedRangePreset = computed(() => rangePresets.find(preset => {
  const bounds = presetBounds(preset.id);
  return bounds.from === draftStart.value && bounds.to === draftEnd.value;
})?.id);
let revision = 0;
let petsRevision = 0;
let requestedPage = 1;
let requestedFresh = false;
let unlistenChanges: (() => void) | null = null;
let disposed = false;

function memoryDirtyChanged(value: boolean) { memoryDirty.value = value; emit("dirtyChanged", value); }
function memoryBusyChanged(value: boolean) { memoryBusy.value = value; emit("busyChanged", value); }
function discardMemoryDraft() { memoryView.value?.discardDraft(); memoryDirtyChanged(false); }
function protectMemoryNavigation(action: () => void) {
  if (memoryBusy.value) return;
  if (memoryDirty.value) { pendingMemoryNavigation.value = action; return; }
  action();
}
function continueMemoryNavigation() {
  const action = pendingMemoryNavigation.value;
  pendingMemoryNavigation.value = null;
  discardMemoryDraft();
  action?.();
}
function refreshContent() {
  if (petsError.value) { void loadPets(true); return; }
  if (tab.value === "memory") memoryView.value?.refresh();
  void loadContent(1, true);
}
defineExpose({ discardMemoryDraft });

async function loadPets(initial = false) {
  const request = ++petsRevision;
  petsLoading.value = true;
  petsError.value = "";
  try {
    const items = await runtimeApi.listArchives();
    if (request !== petsRevision) return;
    archives.value = items;
    const missing = !items.some(item => item.pet.id === selectedId.value);
    if (missing) {
      selectedId.value = items[0]?.pet.id ?? "";
      clearPetContent();
    }
    if (initial || missing) await loadContent(1, true);
  } catch (reason) {
    if (request === petsRevision) petsError.value = toUserFacingError(reason, "宠物档案暂时无法读取，请重试。");
  } finally {
    if (request === petsRevision) petsLoading.value = false;
  }
}
async function loadContent(page = 1, fresh = false, preserveScroll = false) {
  const request = ++revision;
  const petId = selectedId.value;
  const currentTab = tab.value;
  const scrollTop = scroller.value?.scrollTop ?? 0;
  error.value = "";
  if (!petId) { history.value = null; detail.value = null; stories.value = []; loading.value = false; return; }
  loading.value = true;
  requestedPage = page;
  requestedFresh = fresh;
  try {
    if (currentTab === "messages") {
      const result = await runtimeApi.queryChatHistory({ pet_id: petId, start_date: start.value || undefined,
        end_date: end.value || undefined, keyword: chatKeyword.value.trim() || undefined, page, page_size: 25,
        snapshot_pairs: fresh ? undefined : history.value?.snapshot_pairs });
      if (request !== revision) return;
      history.value = result;
    } else if (currentTab === "stories") {
      const result = await runtimeApi.listStories(petId);
      if (request !== revision) return;
      stories.value = result;
    } else {
      const result = await runtimeApi.getArchiveDetail(petId);
      if (request !== revision) return;
      detail.value = result;
    }
    await nextTick();
    if (request === revision) scroller.value?.scrollTo({ top: preserveScroll ? scrollTop : 0 });
  } catch (reason) {
    if (request === revision) error.value = toUserFacingError(reason, "记录暂时无法读取，请重试。原记录没有改动。");
  } finally {
    if (request === revision) loading.value = false;
  }
}
function clearPetContent() {
  history.value = null;
  detail.value = null;
  stories.value = [];
  reading.value = null;
}
function selectPet(id: string) {
  if (selectedId.value === id) return;
  protectMemoryNavigation(() => {
    selectedId.value = id;
    clearPetContent();
    void loadContent(1, true);
  });
}
function selectTab(value: typeof tab.value) {
  if (value === tab.value) return;
  protectMemoryNavigation(() => {
    tab.value = value;
    void loadContent(value === "messages" ? history.value?.page ?? 1 : 1);
  });
}
function openRange() {
  draftStart.value = start.value; draftEnd.value = end.value;
  rangeToday.value = new Date();
  rangeError.value = ""; rangeOpen.value = true;
}
function chooseRangePreset(preset: RangePreset) {
  rangeToday.value = new Date();
  const bounds = presetBounds(preset);
  draftStart.value = bounds.from;
  draftEnd.value = bounds.to;
}
watch([draftStart, draftEnd], () => { rangeError.value = ""; });
function applyRange(clear = false) {
  if (!clear && draftStart.value && draftEnd.value && draftStart.value > draftEnd.value) {
    rangeError.value = "结束日期不能早于开始日期。"; return;
  }
  start.value = clear ? "" : draftStart.value;
  end.value = clear ? "" : draftEnd.value;
  rangeOpen.value = false;
  history.value = null;
  void loadContent(1, true);
}
function dateLabel(value: string, time = false) {
  const date = new Date(value);
  if (!value || Number.isNaN(date.getTime())) return "日期未记录";
  return date.toLocaleString("zh-CN", time
    ? { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" }
    : { year: "numeric", month: "long", day: "numeric" });
}
function scheduleKeywordSearch() {
  window.clearTimeout(keywordTimer);
  keywordTimer = window.setTimeout(() => {
    history.value = null;
    void loadContent(1, true);
  }, 260);
}
function clearKeyword() {
  chatKeyword.value = "";
  history.value = null;
  void loadContent(1, true);
}
function editReadingStory() {
  const id = reading.value?.id;
  reading.value = null;
  emit("manageStories", selectedId.value, petName.value, id);
}
async function openSourceUrl(url: string) {
  if (!/^https?:\/\//i.test(url)) return;
  try {
    if (isTauri()) await openUrl(url);
    else window.open(url, "_blank", "noopener,noreferrer");
  } catch {
    error.value = "外部链接暂时无法打开，请稍后重试。";
  }
}
watch(() => props.active, active => {
  if (!active) { rangeOpen.value = false; reading.value = null; }
  else { void loadPets(); void loadContent(tab.value === "messages" ? (history.value?.page ?? 1) : 1, true, true); }
});
onMounted(async () => {
  void loadPets(true);
  try {
    const stop = await listenMemoryChanges(petId => {
      if (props.active && (!petId || petId === selectedId.value)) {
        void loadContent(tab.value === "messages" ? history.value?.page ?? 1 : 1, true, true);
      }
    });
    if (disposed) stop(); else unlistenChanges = stop;
  } catch { /* 页面重新进入和手动刷新仍可重新读取；记忆组件会显示自动刷新提示。 */ }
});
onBeforeUnmount(() => { disposed = true; window.clearTimeout(keywordTimer); revision++; petsRevision++; unlistenChanges?.(); });
</script>

<template>
  <section class="recall-workspace" aria-label="回忆工作区">
    <header class="recall-heading">
      <div class="recall-identity"><h1>回忆</h1><AppSelect variant="stitch" :model-value="selectedId" :options="archives.map(item => ({ id: item.pet.id, label: item.pet.display_name }))" label="查看宠物" :disabled="petsLoading || memoryBusy || !archives.length" @update:model-value="selectPet" /><span class="recall-hint">查看记录不会切换当前桌宠</span></div>
    </header>
    <div class="recall-toolbar">
      <nav class="recall-tabs" aria-label="回忆内容"><button v-for="item in tabs" :key="item.id" type="button" :disabled="memoryBusy" :class="{ active: tab === item.id }" :aria-current="tab === item.id ? 'page' : undefined" @click="selectTab(item.id)">{{ item.label }}</button></nav>
      <div class="recall-toolbar-actions">
        <template v-if="tab === 'messages'">
          <label class="recall-search-box"><Search :size="14" aria-hidden="true" /><input v-model="chatKeyword" type="text" placeholder="搜索对话内容…" aria-label="搜索对话内容" :disabled="!selectedId" @input="scheduleKeywordSearch" /><button v-if="chatKeyword" type="button" aria-label="清除搜索词" @click="clearKeyword"><X :size="13" /></button></label>
          <button class="recall-button recall-range" type="button" :disabled="!selectedId" aria-haspopup="dialog" :aria-expanded="rangeOpen" :title="`按日期查看：${rangeLabel}`" @click="openRange"><CalendarDays :size="16" /><span>{{ rangeLabel }}</span></button><button v-if="start || end" class="recall-button recall-ghost" type="button" @click="applyRange(true)">清除筛选</button>
        </template>
        <button v-else-if="tab === 'stories'" class="recall-button" type="button" :disabled="!selectedId" @click="emit('manageStories', selectedId, petName)">管理{{ petName }}的故事</button>
        <span v-else class="recall-note">记忆由你确认，也可以随时编辑或停用</span>
        <button class="recall-button recall-refresh" type="button" aria-label="刷新记录" title="重新读取最新记录" :disabled="loading || petsLoading || memoryBusy" @click="refreshContent"><RefreshCw :size="16" /></button>
      </div>
    </div>
    <div v-if="petsError" class="recall-alert" role="alert"><span>{{ petsError }}</span><button class="recall-button" type="button" :disabled="petsLoading" @click="loadPets(true)">重新读取档案</button></div>
    <div v-if="error" class="recall-alert" role="alert"><span>{{ error }}</span><button class="recall-button" type="button" @click="loadContent(requestedPage, requestedFresh)">重试</button></div>
    <div ref="scroller" class="recall-scroll" :aria-busy="loading || petsLoading">
      <div v-if="(loading && tab !== 'memory') || (petsLoading && !archives.length)" class="recall-state" role="status">正在读取记录…</div>
      <div v-else-if="!selectedId && !petsError" class="recall-state"><BookOpen :size="24" /><strong>还没有陪伴档案</strong><span>创建宠物后，聊天和故事会留在这里。</span></div>
      <template v-else-if="tab === 'messages' && history?.pet_id === selectedId">
        <div v-if="!history.messages.length" class="recall-state"><MessageCircle :size="24" /><strong>{{ chatKeyword.trim() ? '没有匹配的对话记录' : start || end ? '这段时间没有对话' : '还没有聊天记录' }}</strong><button v-if="chatKeyword.trim()" class="recall-button" type="button" @click="clearKeyword">清除搜索词</button><button v-else-if="start || end" class="recall-button" type="button" @click="applyRange(true)">查看全部日期</button><span v-else>和它说过的话会保存在这里。</span></div>
        <div v-else class="recall-messages">
          <template v-for="(message, index) in history.messages" :key="message.id">
            <p v-if="index === 0 || dateLabel(message.time) !== dateLabel(history.messages[index - 1].time)" class="recall-day">{{ dateLabel(message.time) }}</p>
            <article class="recall-message" :class="message.role === 'owner' ? 'owner' : 'pet'" :data-message-id="message.id">
              <span class="recall-avatar" :title="message.role === 'owner' ? '我' : petName"><span v-if="message.role === 'owner'">我</span><PetBrandAvatar v-else :pet="selectedArchivePet" /></span>
              <div class="recall-message-body"><div class="recall-message-author"><span>{{ message.role === 'owner' ? '我' : petName }}</span><time :datetime="message.time">{{ dateLabel(message.time, true) }}</time></div><div class="recall-bubble"><p>{{ message.content }}</p><div v-if="message.sources.length" class="recall-sources"><button v-for="source in message.sources" :key="source.url" type="button" class="recall-source-link" :title="source.url" @click="openSourceUrl(source.url)"><ExternalLink :size="12" aria-hidden="true" /><span>{{ source.label }}</span></button></div></div></div>
            </article>
          </template>
        </div>
      </template>
      <template v-else-if="tab === 'stories' && !error">
        <div v-if="!stories.length" class="recall-state"><BookOpen :size="24" /><strong>还没有故事</strong><span>从管理故事入口记下你们的日常。</span></div>
        <div v-else class="recall-story-list"><button v-for="story in stories" :key="story.id" type="button" @click="reading = story"><div><strong>{{ story.title.trim() || '未命名手记' }}</strong><p>{{ story.summary || story.content }}</p><time>{{ dateLabel(story.updated_at) }}<span v-if="story.image_count"> · {{ story.image_count }} 张图片</span></time></div><ChevronRight :size="16" /></button></div>
      </template>
      <MemoryWorkspace v-else-if="tab === 'memory' && selectedId" ref="memoryView" :pet-id="selectedId" :pet-name="petName" :active="active" :archive-detail="detail" @dirty-changed="memoryDirtyChanged" @busy-changed="memoryBusyChanged" />
    </div>
    <footer v-if="tab === 'messages'" class="recall-pagination"><span aria-live="polite">{{ history ? '第 ' + history.page + ' / ' + history.total_pages + ' 页 · 共 ' + history.total_messages + ' 条消息' : '对话记录' }}</span><div><button class="recall-button" type="button" :disabled="loading || !history || history.page <= 1" @click="loadContent((history?.page ?? 1) - 1)"><ChevronLeft :size="15" />上一页</button><button class="recall-button" type="button" :disabled="loading || !history || history.page >= history.total_pages" @click="loadContent((history?.page ?? 1) + 1)">下一页<ChevronRight :size="15" /></button></div></footer>
    <ModalDialog v-if="rangeOpen && active" class="recall-range-modal" title="按日期查看对话" description="选择常用范围，或自定义起止日期。起止日均包含在范围内，留空表示不限。" @close="rangeOpen = false">
      <div class="recall-range-presets" role="group" aria-label="常用日期范围"><button v-for="preset in rangePresets" :key="preset.id" class="recall-button" type="button" :aria-pressed="selectedRangePreset === preset.id" @click="chooseRangePreset(preset.id)">{{ preset.label }}</button></div>
      <div class="recall-date-fields"><label>开始日期<DateTimePicker v-model="draftStart" date-only label="开始日期" /></label><label>结束日期<DateTimePicker v-model="draftEnd" date-only label="结束日期" /></label></div>
      <p class="recall-range-summary" aria-live="polite">查询范围：{{ draftRangeLabel }}</p>
      <p v-if="rangeError" class="recall-range-error" role="alert">{{ rangeError }}</p>
      <template #footer><button class="recall-button" type="button" @click="rangeOpen = false">取消</button><button class="recall-button recall-primary" type="button" @click="applyRange()">应用筛选</button></template>
    </ModalDialog>
    <StoryReader v-if="reading && active" :story="reading" :pet-name="petName" editable @close="reading = null" @edit="editReadingStory" />
    <ConfirmDialog v-if="pendingMemoryNavigation && active" title="放弃未保存的记忆修改？" description="切换后，尚未保存的候选选择或文字修改不会保留。已保存的记忆不受影响。" confirm-label="放弃并切换" @cancel="pendingMemoryNavigation = null" @confirm="continueMemoryNavigation" />
  </section>
</template>
