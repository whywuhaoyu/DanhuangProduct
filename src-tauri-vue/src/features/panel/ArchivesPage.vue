<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { BookOpen, CalendarDays, ChevronLeft, ChevronRight, MessageCircle, RefreshCw } from "@lucide/vue";
import AppSelect from "../../components/AppSelect.vue";
import DateTimePicker from "../../components/DateTimePicker.vue";
import StoryReader from "./StoryReader.vue";
import ModalDialog from "../../components/ModalDialog.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import MemoryWorkspace from "./MemoryWorkspace.vue";
import { runtimeApi } from "../../api/runtime";
import { listenMemoryChanges } from "../../api/memory";
import { toUserFacingError } from "../../composables/userError";
import type { ArchiveDetail, ArchivePetSummary, ChatHistoryPage, StorySummary } from "../../types/runtime";
import "./recall.css";

const props = defineProps<{ currentPetId: string; active: boolean }>();
const emit = defineEmits<{ manageStories: [petId: string, petName: string]; dirtyChanged: [value: boolean]; busyChanged: [value: boolean] }>();
const archives = ref<ArchivePetSummary[]>([]);
const selectedId = ref(props.currentPetId);
const petName = computed(() => archives.value.find(item => item.pet.id === selectedId.value)?.pet.display_name ?? "桌宠");
const tab = ref<"messages" | "stories" | "memory">("messages");
const tabs = [{ id: "messages" as const, label: "对话记录" }, { id: "stories" as const, label: "故事" }, { id: "memory" as const, label: "陪伴记忆" }];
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
const memoryView = ref<InstanceType<typeof MemoryWorkspace> | null>(null);
const memoryDirty = ref(false);
const memoryBusy = ref(false);
const pendingMemoryNavigation = ref<(() => void) | null>(null);
const rangeLabel = computed(() => start.value || end.value ? (start.value || "不限起始") + " — " + (end.value || "不限结束") : "全部日期");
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
        end_date: end.value || undefined, page, page_size: 25,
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
  rangeError.value = ""; rangeOpen.value = true;
}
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
watch(() => props.active, active => {
  if (!active) { rangeOpen.value = false; reading.value = null; }
  else { void loadPets(); void loadContent(1, true); }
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
onBeforeUnmount(() => { disposed = true; revision++; petsRevision++; unlistenChanges?.(); });
</script>

<template>
  <section class="recall-workspace" aria-label="回忆工作区">
    <header class="recall-heading">
      <div class="recall-identity"><h1>回忆</h1><AppSelect variant="stitch" :model-value="selectedId" :options="archives.map(item => ({ id: item.pet.id, label: item.pet.display_name }))" label="查看宠物" :disabled="petsLoading || memoryBusy || !archives.length" @update:model-value="selectPet" /><span class="recall-hint">查看记录不会切换当前桌宠</span></div>
      <nav class="recall-tabs" aria-label="回忆内容"><button v-for="item in tabs" :key="item.id" type="button" :disabled="memoryBusy" :class="{ active: tab === item.id }" :aria-current="tab === item.id ? 'page' : undefined" @click="selectTab(item.id)">{{ item.label }}</button></nav>
    </header>
    <div class="recall-toolbar">
      <template v-if="tab === 'messages'"><button class="recall-button recall-range" type="button" :disabled="!selectedId" @click="openRange"><CalendarDays :size="16" /><span>{{ rangeLabel }}</span></button><button v-if="start || end" class="recall-button recall-ghost" type="button" @click="applyRange(true)">清除筛选</button></template>
      <button v-else-if="tab === 'stories'" class="recall-button" type="button" :disabled="!selectedId" @click="emit('manageStories', selectedId, petName)">管理{{ petName }}的故事</button>
      <span v-else class="recall-note">记忆由你确认，也可以随时编辑或停用</span>
      <button class="recall-button recall-refresh" type="button" aria-label="刷新记录" title="重新读取最新记录" :disabled="loading || petsLoading || memoryBusy" @click="refreshContent"><RefreshCw :size="16" /></button>
    </div>
    <div v-if="petsError" class="recall-alert" role="alert"><span>{{ petsError }}</span><button class="recall-button" type="button" :disabled="petsLoading" @click="loadPets(true)">重新读取档案</button></div>
    <div v-if="error" class="recall-alert" role="alert"><span>{{ error }}</span><button class="recall-button" type="button" @click="loadContent(requestedPage, requestedFresh)">重试</button></div>
    <div ref="scroller" class="recall-scroll" :aria-busy="loading || petsLoading">
      <div v-if="(loading && tab !== 'memory') || (petsLoading && !archives.length)" class="recall-state" role="status">正在读取记录…</div>
      <div v-else-if="!selectedId && !petsError" class="recall-state"><BookOpen :size="24" /><strong>还没有陪伴档案</strong><span>创建宠物后，聊天和故事会留在这里。</span></div>
      <template v-else-if="tab === 'messages' && history?.pet_id === selectedId">
        <div v-if="!history.messages.length" class="recall-state"><MessageCircle :size="24" /><strong>{{ start || end ? '这段时间没有对话' : '还没有聊天记录' }}</strong><button v-if="start || end" class="recall-button" type="button" @click="applyRange(true)">查看全部日期</button><span v-else>和它说过的话会保存在这里。</span></div>
        <div v-else class="recall-messages">
          <template v-for="(message, index) in history.messages" :key="message.id">
            <p v-if="index === 0 || dateLabel(message.time) !== dateLabel(history.messages[index - 1].time)" class="recall-day">{{ dateLabel(message.time) }}</p>
            <article class="recall-message" :class="message.role === 'owner' ? 'owner' : 'pet'" :data-message-id="message.id">
              <span v-if="message.role !== 'owner'" class="recall-avatar" :title="petName"><MessageCircle :size="13" /></span>
              <div class="recall-bubble"><span class="recall-sr-only">{{ message.role === 'owner' ? '我' : petName }}：</span><p>{{ message.content }}</p><time :datetime="message.time">{{ dateLabel(message.time, true) }}</time><div v-if="message.sources.length" class="recall-sources"><a v-for="source in message.sources" :key="source.url" :href="/^https?:\/\//i.test(source.url) ? source.url : undefined" target="_blank" rel="noopener noreferrer">{{ source.label }}</a></div></div>
            </article>
          </template>
        </div>
      </template>
      <template v-else-if="tab === 'stories' && !error">
        <div v-if="!stories.length" class="recall-state"><BookOpen :size="24" /><strong>还没有故事</strong><span>从管理故事入口记下你们的日常。</span></div>
        <div v-else class="recall-story-list"><button v-for="story in stories" :key="story.id" type="button" @click="reading = story"><div><strong>{{ story.title }}</strong><p>{{ story.summary || story.content }}</p><time>{{ dateLabel(story.updated_at) }}<span v-if="story.image_count"> · {{ story.image_count }} 张图片</span></time></div><ChevronRight :size="16" /></button></div>
      </template>
      <MemoryWorkspace v-else-if="tab === 'memory' && selectedId" ref="memoryView" :pet-id="selectedId" :pet-name="petName" :active="active" :archive-detail="detail" @dirty-changed="memoryDirtyChanged" @busy-changed="memoryBusyChanged" />
    </div>
    <footer v-if="tab === 'messages'" class="recall-pagination"><span aria-live="polite">{{ history ? '第 ' + history.page + ' / ' + history.total_pages + ' 页 · 共 ' + history.total_messages + ' 条消息' : '对话记录' }}</span><div><button class="recall-button" type="button" :disabled="loading || !history || history.page <= 1" @click="loadContent((history?.page ?? 1) - 1)"><ChevronLeft :size="15" />上一页</button><button class="recall-button" type="button" :disabled="loading || !history || history.page >= history.total_pages" @click="loadContent((history?.page ?? 1) + 1)">下一页<ChevronRight :size="15" /></button></div></footer>
    <ModalDialog v-if="rangeOpen && active" title="按日期查看对话" description="开始和结束日期都包含在查询范围内，留空表示不限。" @close="rangeOpen = false">
      <div class="recall-date-fields"><label>开始日期<DateTimePicker v-model="draftStart" date-only variant="stitch" label="开始日期" /></label><label>结束日期<DateTimePicker v-model="draftEnd" date-only variant="stitch" label="结束日期" /></label></div><p v-if="rangeError" class="recall-alert" role="alert">{{ rangeError }}</p>
      <template #footer><button class="recall-button" type="button" @click="rangeOpen = false">取消</button><button class="recall-button recall-primary" type="button" @click="applyRange()">查看记录</button></template>
    </ModalDialog>
    <StoryReader v-if="reading && active" :story="reading" :pet-name="petName" editable @close="reading = null" @edit="reading = null; emit('manageStories', selectedId, petName)" />
    <ConfirmDialog v-if="pendingMemoryNavigation && active" title="放弃未保存的记忆修改？" description="切换后，尚未保存的候选选择或文字修改不会保留。已保存的记忆不受影响。" confirm-label="放弃并切换" @cancel="pendingMemoryNavigation = null" @confirm="continueMemoryNavigation" />
  </section>
</template>
