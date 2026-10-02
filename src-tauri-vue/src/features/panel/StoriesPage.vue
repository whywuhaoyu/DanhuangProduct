<script setup lang="ts">
import AppSelect from "../../components/AppSelect.vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ArrowLeft, BookOpen, Eye, ImageOff, ImagePlus, List, LoaderCircle, Pin, Plus, Trash2 } from "@lucide/vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import StoryReader from "./StoryReader.vue";
import "./secondary-workspaces.css";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import type { StoryInput, StorySummary } from "../../types/runtime";

const props = defineProps<{ petId: string; petName: string }>();
const emit = defineEmits<{ dirtyChanged: [dirty: boolean]; busyChanged: [busy: boolean]; back: [] }>();
const stories = ref<StorySummary[]>([]);
const editing = ref<StorySummary | null>(null);
const reading = ref<StorySummary | null>(null);
const form = ref<StoryInput>(emptyForm());
const baseline = ref("");
const assetUrls = ref<Record<string, string>>({});
const assetErrors = ref<Record<string, string>>({});
const saving = ref(false);
const importing = ref(false);
const deleting = ref(false);
const loading = ref(true);
const showDeleteConfirm = ref(false);
const pendingSelection = ref<{ kind: "new" | "edit"; story?: StorySummary } | null>(null);
const error = ref("");
const feedback = ref("");
const listOpen = ref(false);
const listToggle = ref<HTMLButtonElement | null>(null);
const listPane = ref<HTMLElement | null>(null);
function closeList() { if (!listOpen.value) return; listOpen.value = false; void nextTick(() => listToggle.value?.focus()); }
async function toggleList() { if (listOpen.value) { closeList(); return; } listOpen.value = true; await nextTick(); (listPane.value?.querySelector<HTMLButtonElement>("button") ?? listPane.value)?.focus(); }
const busy = computed(() => saving.value || importing.value || deleting.value);
let revision = 0;

const dirty = computed(() => serializeForm(form.value) !== baseline.value);

function emptyForm(): StoryInput {
  return { pet_id: props.petId, title: "", content: "", summary: "", role_prompt: "", story_type: "story", pinned: false };
}

function serializeForm(value: StoryInput) {
  return JSON.stringify({
    story_id: value.story_id ?? "",
    story_type: value.story_type ?? "story",
    title: value.title,
    content: value.content,
    summary: value.summary ?? "",
    role_prompt: value.role_prompt ?? "",
    pinned: value.pinned ?? false,
  });
}

async function loadAsset(path: string) {
  assetErrors.value = { ...assetErrors.value, [path]: "" };
  try {
    const asset = await runtimeApi.getRuntimeAsset(path);
    assetUrls.value = { ...assetUrls.value, [path]: asset.data_url };
  } catch (reason) {
    assetErrors.value = { ...assetErrors.value, [path]: toUserFacingError(reason, "图片无法加载") };
  }
}

async function loadAssets(items: StorySummary[]) {
  const missing = [...new Set(items.flatMap((story) => story.image_assets).filter((path) => !assetUrls.value[path]))];
  await Promise.all(missing.map(loadAsset));
}

async function refresh() {
  const request = ++revision;
  const petId = props.petId;
  loading.value = true;
  error.value = "";
  try {
    const items = await runtimeApi.listStories(petId);
    if (request !== revision) return;
    stories.value = items;
    if (editing.value) {
      const updated = stories.value.find((story) => story.id === editing.value?.id) ?? null;
      editing.value = updated;
      if (updated && !dirty.value) applyEdit(updated);
      if (updated) await loadAssets([updated]);
      if (request !== revision) return;
    }
    if (reading.value) reading.value = stories.value.find((story) => story.id === reading.value?.id) ?? null;
  } catch (reason) {
    if (request === revision) error.value = toUserFacingError(reason, "故事暂时无法读取，请重试。");
  } finally {
    if (request === revision) loading.value = false;
  }
}

function applyNew() {
  editing.value = null;
  feedback.value = "";
  form.value = emptyForm();
  baseline.value = serializeForm(form.value);
  error.value = "";
}

function applyEdit(story: StorySummary) {
  editing.value = story;
  void loadAssets([story]);
  feedback.value = "";
  form.value = {
    pet_id: props.petId,
    story_id: story.id,
    story_type: story.story_type,
    title: story.title,
    content: story.content,
    summary: story.summary,
    role_prompt: story.role_prompt,
    pinned: story.pinned,
  };
  baseline.value = serializeForm(form.value);
  error.value = "";
}

function requestNew() {
  if (busy.value) return;
  closeList();
  if (dirty.value) pendingSelection.value = { kind: "new" };
  else applyNew();
}

function requestEdit(story: StorySummary) {
  if (busy.value) return;
  closeList();
  if (story.id === editing.value?.id) return;
  if (dirty.value) pendingSelection.value = { kind: "edit", story };
  else applyEdit(story);
}

function discardAndContinue() {
  const pending = pendingSelection.value;
  pendingSelection.value = null;
  if (pending?.kind === "edit" && pending.story) applyEdit(pending.story);
  else applyNew();
}

async function save() {
  if (busy.value || !props.petId || !form.value.title.trim() || !form.value.content.trim()) return;
  saving.value = true;
  error.value = "";
  try {
    const saved = await runtimeApi.upsertStory({ ...form.value, pet_id: props.petId });
    editing.value = saved;
    applyEdit(saved);
    await refresh();
  } catch (reason) {
    error.value = toUserFacingError(reason, "故事没有保存成功，请重试。");
  } finally {
    saving.value = false;
  }
}

async function addImage() {
  if (!editing.value || busy.value) return;
  importing.value = true;
  error.value = "";
  try {
    await runtimeApi.pickAndImportAssets({ pet_id: props.petId, kind: "story", story_id: editing.value.id });
    await refresh();
  } catch (reason) {
    error.value = toUserFacingError(reason, "故事图片没有导入成功，请重试。");
  } finally {
    importing.value = false;
  }
}

async function deleteCurrentStory() {
  if (!editing.value || busy.value) return;
  deleting.value = true;
  error.value = "";
  try {
    await runtimeApi.deleteStory(props.petId, editing.value.id);
    showDeleteConfirm.value = false;
    applyNew();
    await refresh();
  } catch (reason) {
    error.value = toUserFacingError(reason, "故事没有删除成功，请重试。");
  } finally {
    deleting.value = false;
  }
}

watch(dirty, (value) => emit("dirtyChanged", value), { immediate: true });
watch(() => props.petId, async () => { applyNew(); assetUrls.value = {}; assetErrors.value = {}; await refresh(); });
onMounted(async () => { applyNew(); await refresh(); });
watch(busy, value => emit("busyChanged", value), { flush: "sync" });
onBeforeUnmount(() => { revision++; emit("dirtyChanged", false); emit("busyChanged", false); });
function storyDate(story: StorySummary) {
  const date = new Date(story.updated_at || story.created_at);
  return Number.isNaN(date.getTime()) ? "" : date.toLocaleDateString("zh-CN", { month: "numeric", day: "numeric" });
}
function restoreDraft() { if (busy.value) return; if (editing.value) applyEdit(editing.value); else applyNew(); }
</script>

<template>
  <section class="secondary-workspace story-workspace" aria-label="故事工作区">
    <header class="secondary-heading">
      <button class="s-button quiet" type="button" :disabled="busy" @click="emit('back')"><ArrowLeft :size="16" />回忆</button>
      <h1>故事</h1><span>{{ petName }}的记录</span>
      <button ref="listToggle" class="s-button story-index-toggle" type="button" :disabled="busy" :aria-expanded="listOpen" @click="toggleList" @keydown.esc.stop="closeList"><List :size="16" />篇目</button>
      <div class="story-document-tools">
        <button class="s-button" type="button" :disabled="busy || !petId" @click="requestNew"><Plus :size="16" />写故事</button>
        <button class="s-button quiet" type="button" :disabled="busy || !editing" title="保存故事后可添加图片" aria-label="添加图片" @click="addImage"><ImagePlus :size="16" /><span>添加图片</span></button>
        <button class="s-button quiet" type="button" :disabled="busy || !editing" title="阅读已保存内容" aria-label="阅读已保存内容" @click="reading = editing"><Eye :size="16" /><span>阅读已保存内容</span></button>
        <button class="s-button quiet danger" type="button" :disabled="busy || !editing" title="删除这段故事" aria-label="删除这段故事" @click="showDeleteConfirm = true"><Trash2 :size="16" /></button>
      </div>
    </header>
    <div v-if="!petId" class="s-state"><BookOpen :size="24" /><strong>还没有宠物档案</strong><span>创建宠物后，就可以记下你们的故事。</span></div>
    <div v-else class="story-work-area">
      <aside ref="listPane" tabindex="-1" class="story-index" :class="{ open: listOpen }" aria-label="故事篇目" @keydown.esc.stop.prevent="closeList">
        <p class="story-index-count">全部故事 · {{ stories.length }} 篇</p>
        <div v-if="loading" class="s-state" role="status">正在读取故事…</div>
        <div v-else-if="!stories.length && !error" class="s-state"><BookOpen :size="24" /><span>还没有故事，从一件小事开始。</span></div>
        <button v-for="story in stories" :key="story.id" class="story-entry" type="button" :disabled="busy" :class="{ active: editing?.id === story.id }" :aria-current="editing?.id === story.id ? 'true' : undefined" @click="requestEdit(story)">
          <div><div class="story-entry-heading"><strong>{{ story.title }}</strong><time :datetime="story.updated_at || story.created_at">{{ storyDate(story) }}</time></div><span>{{ story.summary || story.content }}</span></div><Pin v-if="story.pinned" :size="14" />
        </button>
      </aside>
      <form class="story-editor" :aria-busy="busy" @submit.prevent="save">
        <div class="story-editor-scroll" :inert="busy || undefined">
          <div v-if="error" class="s-feedback error" role="alert">{{ error }} <button class="s-button quiet" type="button" @click="refresh">重新读取</button></div>
          <div class="story-title-row">
            <input v-model="form.title" class="story-title-input" aria-label="故事标题" maxlength="120" placeholder="给这段回忆起个名字" />
            <div class="s-field story-type"><AppSelect variant="stitch" label="记录类型" v-model="form.story_type" :options="[{ id: 'story', label: '故事' }, { id: 'diary', label: '日记' }, { id: 'miss', label: '想念' }]" /></div>
          </div>
          <textarea v-model="form.content" class="story-body-input" aria-label="记录正文" maxlength="20000" placeholder="写下和它一起度过的片刻…" />
          <details class="story-options">
            <summary>补充信息<span>{{ [form.summary && '摘要', form.role_prompt && '角色提示词', form.pinned && '已置顶'].filter(Boolean).join(' · ') || '摘要、角色提示词与置顶' }}</span></summary>
            <div class="story-options-fields">
              <label class="s-field"><span>故事摘要</span><textarea v-model="form.summary" rows="2" maxlength="500" placeholder="一两句话，记住这一天" /></label>
              <label class="s-field"><span>角色提示词</span><textarea v-model="form.role_prompt" rows="3" maxlength="1000" placeholder="希望它怎样提起这段故事" /></label>
              <label class="check-row"><input v-model="form.pinned" type="checkbox" /><span>置顶这段记录</span></label>
            </div>
          </details>
          <div v-if="editing?.image_assets.length" class="story-attachments" aria-label="故事图片">
            <template v-for="path in editing.image_assets" :key="path"><img v-if="assetUrls[path]" :src="assetUrls[path]" alt="故事图片" @error="delete assetUrls[path]; assetErrors[path] = '图片无法显示'" /><button v-else class="s-button" type="button" @click="loadAsset(path)"><ImageOff :size="16" />{{ assetErrors[path] || '重新读取图片' }}</button></template>
          </div>
        </div>
        <footer class="s-form-footer"><span role="status">{{ importing ? '正在导入图片…' : dirty ? '有未保存修改' : feedback || (editing ? '已保存' : '写下第一句话吧') }}</span><div class="s-footer-actions"><button class="s-button" type="button" :disabled="busy || !dirty" @click="restoreDraft">还原修改</button><button class="s-button primary" type="submit" :disabled="busy || !dirty || !form.title.trim() || !form.content.trim()"><LoaderCircle v-if="saving" class="spinning" :size="16" />{{ saving ? '保存中' : '保存故事' }}</button></div></footer>
      </form>
    </div>
    <StoryReader v-if="reading" :story="reading" :pet-name="petName" @close="reading = null" />
    <ConfirmDialog v-if="pendingSelection" title="放弃未保存的故事修改？" description="切换故事后，当前标题、摘要、正文和角色提示词修改不会保留。" confirm-label="放弃并继续" @cancel="pendingSelection = null" @confirm="discardAndContinue" />
    <ConfirmDialog v-if="showDeleteConfirm" title="删除这段故事？" description="故事正文和已导入的关联图片都会从当前宠物的私有数据中移除。" confirm-label="删除故事" danger :busy="deleting" @cancel="showDeleteConfirm = false" @confirm="deleteCurrentStory" />
  </section>
</template>
