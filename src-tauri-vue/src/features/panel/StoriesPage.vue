<script setup lang="ts">
import AppSelect from "../../components/AppSelect.vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { BookOpen, Eye, ImageOff, ImagePlus, LoaderCircle, Pencil, Pin, Plus, RefreshCw, Trash2 } from "@lucide/vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import ModalDialog from "../../components/ModalDialog.vue";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import type { StoryInput, StorySummary } from "../../types/runtime";

const props = defineProps<{ petId: string; petName: string }>();
const emit = defineEmits<{ dirtyChanged: [dirty: boolean] }>();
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
  loading.value = true;
  error.value = "";
  try {
    stories.value = await runtimeApi.listStories(props.petId);
    await loadAssets(stories.value);
    if (editing.value) {
      const updated = stories.value.find((story) => story.id === editing.value?.id) ?? null;
      editing.value = updated;
      if (updated && !dirty.value) applyEdit(updated);
    }
    if (reading.value) reading.value = stories.value.find((story) => story.id === reading.value?.id) ?? null;
  } catch (reason) {
    error.value = toUserFacingError(reason, "故事暂时无法读取，请重新打开此页面。");
  } finally {
    loading.value = false;
  }
}

function applyNew() {
  editing.value = null;
  form.value = emptyForm();
  baseline.value = serializeForm(form.value);
  error.value = "";
}

function applyEdit(story: StorySummary) {
  editing.value = story;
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
  if (dirty.value) pendingSelection.value = { kind: "new" };
  else applyNew();
}

function requestEdit(story: StorySummary) {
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
  if (saving.value) return;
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
  if (!editing.value || importing.value) return;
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
  if (!editing.value || deleting.value) return;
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
onBeforeUnmount(() => emit("dirtyChanged", false));
</script>

<template>
  <div class="stories-layout">
    <section class="story-list-pane">
      <header class="section-heading"><div><span class="eyebrow">{{ petName }}的故事</span><h2>故事列表</h2></div><button class="button ghost" type="button" @click="requestNew"><Plus :size="16" />新故事</button></header>
      <p v-if="error" class="inline-alert">{{ error }}</p>
      <div v-if="loading" class="loading-state">正在读取故事...</div>
      <div v-else-if="!stories.length" class="empty-state"><BookOpen :size="28" /><strong>还没有故事</strong><span>从一件真实发生的小事开始记录。</span></div>
      <div v-else class="story-list">
        <button v-for="story in stories" :key="story.id" type="button" :class="{ active: editing?.id === story.id }" @click="requestEdit(story)">
          <div><strong>{{ story.title }}</strong><span>{{ story.summary || story.content.slice(0, 72) }}</span></div><span class="story-list-status"><Pin v-if="story.pinned" :size="14" /><small v-if="story.image_count">{{ story.image_count }} 图</small></span>
        </button>
      </div>
    </section>
    <section class="story-editor-pane">
      <header class="section-heading">
        <div><span class="eyebrow">{{ editing ? "编辑记录" : "写一段新记录" }}</span><h2>{{ editing?.title || "故事、日记或想念" }}</h2></div>
        <div class="story-editor-actions">
          <button v-if="editing" class="icon-button subtle" type="button" title="阅读故事" @click="reading = editing"><Eye :size="16" /></button>
          <button class="icon-button subtle" type="button" title="添加故事图片" :disabled="!editing || importing" @click="addImage"><LoaderCircle v-if="importing" class="spinning" :size="16" /><ImagePlus v-else :size="16" /></button>
          <button v-if="editing" class="icon-button subtle danger-icon" type="button" title="删除这段故事" :disabled="deleting" @click="showDeleteConfirm = true"><Trash2 :size="16" /></button>
          <Pencil :size="20" />
        </div>
      </header>
      <form class="story-form" @submit.prevent="save">
        <div class="form-row">
          <label class="field grow-field"><span>标题</span><input v-model="form.title" maxlength="120" /></label>
          <label class="field small-field"><span>类型</span><AppSelect label="类型" v-model="form.story_type" :options="[{ id: 'story', label: '故事' }, { id: 'diary', label: '日记' }, { id: 'miss', label: '想念' }]" /></label>
        </div>
        <label class="field"><span>故事摘要</span><textarea v-model="form.summary" rows="2" maxlength="500" placeholder="用一两句话概括真实发生的事" /></label>
        <label class="field story-content-field"><span>内容</span><textarea v-model="form.content" rows="9" maxlength="20000" placeholder="写下真实发生的事..." /></label>
        <details class="secondary-details"><summary>角色提示词与置顶</summary><label class="field"><span>角色提示词</span><textarea v-model="form.role_prompt" rows="3" maxlength="1000" placeholder="例如：提到这段故事时保持温柔，不补写没有发生的细节" /></label>
        <label class="check-row"><input v-model="form.pinned" type="checkbox" /><span>置顶这段记录</span></label></details>
        <div v-if="editing?.image_assets.length" class="story-image-strip" aria-label="故事图片">
          <template v-for="path in editing.image_assets" :key="path"><img v-if="assetUrls[path]" :src="assetUrls[path]" alt="故事图片" /><button v-else class="story-image-error" type="button" :title="assetErrors[path]" @click="loadAsset(path)"><ImageOff :size="18" /><span>{{ assetErrors[path] || "重新加载" }}</span></button></template>
        </div>
        <footer><span v-if="dirty" class="unsaved-indicator">有未保存修改</span><button class="button primary" type="submit" :disabled="saving || !dirty || !form.title.trim() || !form.content.trim()"><LoaderCircle v-if="saving" class="spinning" :size="16" />{{ saving ? "保存中" : "保存故事" }}</button></footer>
      </form>
    </section>
    <ModalDialog v-if="reading" :title="reading.title" :description="reading.summary || `${petName}的真实故事`" wide @close="reading = null">
      <article class="story-reader">
        <div v-if="reading.image_assets.length" class="story-reader-images"><template v-for="path in reading.image_assets" :key="path"><img v-if="assetUrls[path]" :src="assetUrls[path]" alt="故事图片" /><button v-else type="button" @click="loadAsset(path)"><RefreshCw :size="17" />{{ assetErrors[path] || "重新加载图片" }}</button></template></div>
        <p>{{ reading.content }}</p>
        <aside v-if="reading.role_prompt"><strong>陪伴角色边界</strong><span>{{ reading.role_prompt }}</span></aside>
      </article>
    </ModalDialog>
    <ConfirmDialog v-if="pendingSelection" title="放弃未保存的故事修改？" description="切换故事后，当前标题、摘要、正文和角色提示词修改不会保留。" confirm-label="放弃并继续" @cancel="pendingSelection = null" @confirm="discardAndContinue" />
    <ConfirmDialog v-if="showDeleteConfirm" title="删除这段故事？" description="故事正文和已导入的关联图片都会从当前宠物的私有数据中移除。" confirm-label="删除故事" danger :busy="deleting" @cancel="showDeleteConfirm = false" @confirm="deleteCurrentStory" />
  </div>
</template>
