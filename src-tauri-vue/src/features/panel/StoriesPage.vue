<script setup lang="ts">
import AppSelect from "../../components/AppSelect.vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ArrowLeft, BookOpen, Eye, ImageOff, ImagePlus, List, LoaderCircle, Pin, Plus, Trash2, Image, UserRound, Search, IndentIncrease, IndentDecrease, Bold, Heading2, Quote, Clock3 } from "@lucide/vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import StoryReader from "./StoryReader.vue";
import StoryContextDialog from "./StoryContextDialog.vue";
import StoryBackgroundDialog from "./StoryBackgroundDialog.vue";
import StoryThumbnail from "./StoryThumbnail.vue";
import { storyToolsApi } from "../../api/storyTools";
import { useNativeImageDrop } from "../../composables/nativeImageDrop";
import "./secondary-workspaces.css";
import "./story-tools.css";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import type { StoryInput, StorySummary } from "../../types/runtime";

const props = defineProps<{ petId: string; petName: string; initialStoryId?: string }>();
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
const bodyInput = ref<HTMLTextAreaElement | null>(null);
const attachmentTarget = ref<HTMLElement | null>(null);
const search = ref(""); const folded = ref(new Set<string>());
const selectedImage = ref(""); const selectedCharacters = ref(0);
const showContext = ref(false); const showBackground = ref(false);
const toolDirty = ref(false); const toolBusy = ref(false); const writingBackground = ref("");
function closeList() { if (!listOpen.value) return; listOpen.value = false; void nextTick(() => listToggle.value?.focus()); }
async function toggleList() { if (listOpen.value) { closeList(); return; } listOpen.value = true; await nextTick(); (listPane.value?.querySelector<HTMLButtonElement>("button") ?? listPane.value)?.focus(); }
const busy = computed(() => saving.value || importing.value || deleting.value || toolBusy.value);
let revision = 0;

const dirty = computed(() => serializeForm(form.value) !== baseline.value);
const groupedStories = computed(() => {
  const groups = new Map<string, StorySummary[]>();
  for (const story of stories.value) {
    if (search.value && !`${story.title}\n${story.content}`.toLowerCase().includes(search.value.toLowerCase())) continue;
    const date = new Date(story.created_at);
    const key = Number.isNaN(date.getTime()) ? "" : `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
    if (!groups.has(key)) groups.set(key, []); groups.get(key)!.push(story);
  }
  return [...groups].sort(([left], [right]) => right.localeCompare(left)).map(([key, items]) => ({
    label: key ? `${Number(key.slice(0, 4))}年${Number(key.slice(5, 7))}月${Number(key.slice(8, 10))}日` : "日期未记录",
    items,
  }));
});
const textStatistics = computed(() => ({
  characters: Array.from(form.value.content.replace(/\s+/g, "")).length,
  paragraphs: form.value.content.split(/\r\n|[\n\r\u2028\u2029]/).filter(line => line.trim()).length,
  lines: form.value.content.split("\n").length,
}));
function toggleGroup(label: string) { const next = new Set(folded.value); if (next.has(label)) next.delete(label); else next.add(label); folded.value = next; }

function emptyForm(): StoryInput {
  return { pet_id: props.petId, title: "", content: "", summary: "", role_prompt: "", story_type: "story", pinned: false, image_assets: [] };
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
    image_assets: value.image_assets ?? [],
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
    } else if (props.initialStoryId && !dirty.value) {
      const target = stories.value.find((story) => story.id === props.initialStoryId);
      if (target) {
        applyEdit(target);
        await loadAssets([target]);
        if (request !== revision) return;
      }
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
  selectedImage.value = ""; selectedCharacters.value = 0;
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
    image_assets: [...story.image_assets],
  };
  baseline.value = serializeForm(form.value);
  error.value = "";
  selectedImage.value = story.image_assets[0] || ""; selectedCharacters.value = 0;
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
  if (busy.value || !dirty.value || !props.petId || (!form.value.title.trim() && !form.value.content.trim())) return;
  saving.value = true;
  error.value = "";
  const petId = props.petId;
  try {
    const saved = await runtimeApi.upsertStory({ ...form.value, pet_id: petId });
    if (petId !== props.petId) return;
    editing.value = saved;
    applyEdit(saved);
    await refresh();
  } catch (reason) {
    error.value = toUserFacingError(reason, "故事没有保存成功，请重试。");
  } finally {
    saving.value = false;
  }
}

async function addImage(paths?: string[]) {
  if (busy.value || !props.petId) return;
  importing.value = true;
  error.value = "";
  const petId = props.petId;
  try {
    const assets = paths ? await storyToolsApi.drop(petId, paths) : await storyToolsApi.choose(petId);
    if (petId !== props.petId) return;
    form.value.image_assets = [...new Set([...(form.value.image_assets || []), ...assets.map(asset => asset.asset_path)])];
    selectedImage.value = assets[0]?.asset_path || selectedImage.value;
    await Promise.all(assets.map(asset => loadAsset(asset.asset_path)));
  } catch (reason) {
    error.value = toUserFacingError(reason, "故事图片没有导入成功，请重试。");
  } finally {
    importing.value = false;
  }
}

const { dragOver } = useNativeImageDrop({ target: attachmentTarget, enabled: () => !busy.value && !showContext.value && !showBackground.value, onDrop: addImage, onError: message => { error.value = message; } });
function removeImage() {
  if (!selectedImage.value || busy.value) return;
  const path = selectedImage.value;
  form.value.image_assets = (form.value.image_assets || []).filter(asset => asset !== path);
  form.value.content = form.value.content.split(`[[图片:${path.split('/').pop()}]]`).join("");
  selectedImage.value = form.value.image_assets[0] || "";
}
function updateSelection() { const input = bodyInput.value; selectedCharacters.value = input ? Array.from(form.value.content.slice(input.selectionStart, input.selectionEnd)).length : 0; }
async function replaceSelection(replacement: string, start?: number, end?: number, caret?: number) {
  const input = bodyInput.value; if (!input || busy.value) return;
  const from = start ?? input.selectionStart; const to = end ?? input.selectionEnd;
  form.value.content = `${form.value.content.slice(0, from)}${replacement}${form.value.content.slice(to)}`;
  await nextTick(); input.focus(); const cursor = caret ?? from + replacement.length; input.setSelectionRange(cursor, cursor); updateSelection();
}
function editText(kind: "indent" | "outdent" | "list" | "bold" | "image" | "heading" | "quote" | "time") {
  const input = bodyInput.value; if (!input || busy.value) return;
  const start = input.selectionStart; const end = input.selectionEnd;
  if (kind === "image") { if (selectedImage.value) void replaceSelection(`[[图片:${selectedImage.value.split('/').pop()}]]`); return; }
  if (kind === "bold") { void replaceSelection(`**${form.value.content.slice(start, end) || '文字'}**`); return; }
  if (kind === "time") {
    const now = new Date(); const pad = (value: number) => String(value).padStart(2, "0");
    const caret = input.selectionDirection === "backward" ? start : end;
    void replaceSelection(`${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())} ${pad(now.getHours())}:${pad(now.getMinutes())}`, caret, caret);
    return;
  }
  if (kind === "heading") {
    const caret = input.selectionDirection === "backward" ? start : end;
    const from = form.value.content.lastIndexOf("\n", caret - 1) + 1;
    if (!form.value.content.slice(from).startsWith("## ")) void replaceSelection("## ", from, from, caret + 3);
    else input.focus();
    return;
  }
  const from = form.value.content.lastIndexOf("\n", start - 1) + 1;
  if (kind === "quote") {
    const selectedEnd = end > start && form.value.content[end - 1] === "\n" ? end - 1 : end;
    const nextLine = form.value.content.indexOf("\n", selectedEnd);
    const to = nextLine < 0 ? form.value.content.length : nextLine;
    const changed = form.value.content.slice(from, to).split("\n").map(line => line.startsWith("> ") ? line : `> ${line}`).join("\n");
    void replaceSelection(changed, from, to);
    return;
  }
  const to = end > start && form.value.content[end - 1] === "\n" ? end - 1 : end;
  const lines = form.value.content.slice(from, to).split("\n");
  const changed = lines.map(line => kind === "indent" ? `  ${line}` : kind === "list" ? `- ${line}` : line.replace(/^(?: {1,2}|\t)/, "")).join("\n");
  void replaceSelection(changed, from, to);
}
function handleEditorKey(event: KeyboardEvent) {
  if (event.key === "Tab") { event.preventDefault(); editText(event.shiftKey ? "outdent" : "indent"); }
  else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "b") { event.preventDefault(); editText("bold"); }
  else if (event.key === "Enter") {
    const input = bodyInput.value; if (!input) return;
    const line = form.value.content.slice(0, input.selectionStart).split("\n").pop() || "";
    const indent = line.match(/^\s*/)?.[0] || "";
    if (indent) { event.preventDefault(); void replaceSelection(`\n${indent}`); }
  }
}
async function refreshWritingBackground() {
  const petId = props.petId;
  try { const workspace = await storyToolsApi.get(petId); if (petId !== props.petId) return; writingBackground.value = workspace.background_asset; if (workspace.background_asset) await loadAsset(workspace.background_asset); }
  catch (reason) { if (petId === props.petId) error.value = toUserFacingError(reason, "写作背景无法读取"); }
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

watch([dirty, toolDirty], ([a,b]) => emit("dirtyChanged", a || b), { immediate: true });
watch(() => props.petId, async () => { applyNew(); showContext.value = false; showBackground.value = false; assetUrls.value = {}; assetErrors.value = {}; writingBackground.value = ""; await Promise.all([refresh(), refreshWritingBackground()]); });
onMounted(async () => { applyNew(); await Promise.all([refresh(), refreshWritingBackground()]); });
watch(busy, value => emit("busyChanged", value), { flush: "sync" });
onBeforeUnmount(() => { revision++; emit("dirtyChanged", false); emit("busyChanged", false); });
function storyTime(story: StorySummary) {
  const date = new Date(story.created_at);
  return Number.isNaN(date.getTime()) ? "时间未记录" : `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`;
}
function restoreDraft() { if (busy.value) return; if (editing.value) applyEdit(editing.value); else applyNew(); }
</script>

<template>
  <section class="secondary-workspace story-workspace" :class="{ 'has-writing-background': Boolean(writingBackground) }" aria-label="故事工作区" @keydown.ctrl.s.prevent.stop="!showContext && !showBackground && save()">
    <header class="secondary-heading">
      <button class="s-button story-back" type="button" :disabled="busy" @click="emit('back')"><ArrowLeft :size="16" />回忆</button>
      <div class="story-heading-copy"><h1>故事手记</h1><span>{{ petName }}的记录</span></div>
      <button ref="listToggle" class="s-button story-index-toggle" type="button" :disabled="busy" :aria-expanded="listOpen" @click="toggleList" @keydown.esc.stop="closeList"><List :size="16" />篇目</button>
      <div class="story-document-tools">
        <button class="s-button quiet" type="button" :disabled="busy || !petId" title="故事摘要与角色" aria-label="故事摘要与角色" @click="showContext = true"><UserRound :size="16" /><span>摘要与角色</span></button>
        <button class="s-button quiet" type="button" :disabled="busy || !petId" title="写作背景" aria-label="写作背景" @click="showBackground = true"><Image :size="16" /><span>写作背景</span></button>
        <button class="s-button quiet" type="button" :disabled="busy || !petId" title="写故事" aria-label="写故事" @click="requestNew"><Plus :size="16" /><span>写故事</span></button>
        <button class="s-button quiet" type="button" :disabled="busy || !editing" title="阅读已保存内容" aria-label="阅读已保存内容" @click="reading = editing"><Eye :size="16" /><span>阅读已保存内容</span></button>
        <button class="s-button quiet danger" type="button" :disabled="busy || !editing" title="删除这段故事" aria-label="删除这段故事" @click="showDeleteConfirm = true"><Trash2 :size="16" /></button>
      </div>
    </header>
    <div v-if="!petId" class="s-state"><BookOpen :size="24" /><strong>还没有宠物档案</strong><span>创建宠物后，就可以记下你们的故事。</span></div>
    <div v-else class="story-work-area">
      <aside ref="listPane" tabindex="-1" class="story-index" :class="{ open: listOpen }" aria-label="故事篇目" @keydown.esc.stop.prevent="closeList">
        <div class="story-search"><Search :size="15" /><input v-model="search" aria-label="搜索故事" placeholder="搜索故事标题或正文" /></div>
        <div v-if="writingBackground" class="story-writing-thumbnail"><img v-if="assetUrls[writingBackground]" :src="assetUrls[writingBackground]" alt="写作背景" /><button v-else class="s-button" type="button" @click="loadAsset(writingBackground)"><ImageOff :size="16" />重新读取背景</button></div>
        <p class="story-index-count">全部故事 · {{ stories.length }} 篇</p>
        <div v-if="loading" class="s-state" role="status">正在读取故事…</div>
        <div v-else-if="!stories.length && !error" class="s-state"><BookOpen :size="24" /><span>还没有故事，从一件小事开始。</span></div>
        <section v-for="group in groupedStories" :key="group.label" class="story-date-group"><button class="story-group-toggle" type="button" :aria-expanded="!folded.has(group.label)" @click="toggleGroup(group.label)">{{ folded.has(group.label) ? '›' : '⌄' }} {{ group.label }}<small>{{ group.items.length }}篇</small></button>
          <div v-show="!folded.has(group.label)"><button v-for="story in group.items" :key="`${petId}:${story.id}`" class="story-entry" type="button" :disabled="busy" :class="{ active: editing?.id === story.id }" :aria-current="editing?.id === story.id ? 'true' : undefined" @click="requestEdit(story)"><StoryThumbnail v-if="story.image_count > 0" :asset="story.thumbnail_asset" /><div><div class="story-entry-heading"><strong>{{ story.title || story.content.slice(0, 18) || '未命名故事' }}</strong><Pin v-if="story.pinned" :size="14" /></div><span class="story-entry-meta" :title="`${story.created_at} · ${story.image_count}张图片`"><time :datetime="story.created_at">{{ storyTime(story) }}</time> · {{ ({ story: '故事', diary: '日记', miss: '想念' } as Record<string,string>)[story.story_type] || '故事' }} · {{ story.image_count }}图</span></div></button></div>
        </section><p v-if="search && !groupedStories.length" class="story-tool-note">没有找到匹配的故事</p>
      </aside>
      <form class="story-editor" :aria-busy="busy" @submit.prevent="save">
        <div class="story-editor-scroll" :inert="busy || undefined">
          <div v-if="error" class="s-feedback error" role="alert">{{ error }} <button class="s-button quiet" type="button" @click="refresh">重新读取</button></div>
          <div class="story-title-row">
            <input v-model="form.title" class="story-title-input" aria-label="故事标题" maxlength="120" placeholder="标题或正文任意填写一项" />
          </div>
          <div class="story-edit-meta"><div class="s-field story-type"><AppSelect variant="stitch" label="记录类型" v-model="form.story_type" :options="[{ id: 'story', label: '故事' }, { id: 'diary', label: '日记' }, { id: 'miss', label: '想念' }]" /></div><time v-if="editing">保存于 {{ editing.updated_at || editing.created_at }}</time><span v-else>当前草稿仅保留在此窗口</span><label class="check-row"><input v-model="form.pinned" type="checkbox" /><span>置顶</span></label></div>
          <div class="story-plain-tools" role="toolbar" aria-label="纯文本编辑工具"><button type="button" title="缩进（Tab）" aria-label="缩进" @mousedown.prevent @click="editText('indent')"><IndentIncrease :size="16" /></button><button type="button" title="取消缩进（Shift+Tab）" aria-label="取消缩进" @mousedown.prevent @click="editText('outdent')"><IndentDecrease :size="16" /></button><button type="button" title="在当前行添加标题标记" aria-label="添加标题标记" @mousedown.prevent @click="editText('heading')"><Heading2 :size="16" /></button><button type="button" title="添加加粗标记（Ctrl+B）" aria-label="添加加粗标记" @mousedown.prevent @click="editText('bold')"><Bold :size="16" /></button><button type="button" title="添加列表标记" aria-label="添加列表标记" @mousedown.prevent @click="editText('list')"><List :size="16" /></button><button type="button" title="为选中行添加引用标记" aria-label="添加引用标记" @mousedown.prevent @click="editText('quote')"><Quote :size="16" /></button><button type="button" title="在光标处插入本机当前时间" aria-label="插入时间" @mousedown.prevent @click="editText('time')"><Clock3 :size="16" /></button><button type="button" :disabled="!selectedImage" title="插入选中图片的纯文本标记" aria-label="插入图片标记" @mousedown.prevent @click="editText('image')"><ImagePlus :size="16" />插入图片标记</button></div>
          <div class="story-body-surface"><textarea ref="bodyInput" v-model="form.content" class="story-body-input" aria-label="记录正文" maxlength="20000" placeholder="写下和它一起度过的片刻…" @keydown="handleEditorKey" @select="updateSelection" @keyup="updateSelection" @click="updateSelection" />
          <div class="story-text-statistics"><span>字数（不含空白） {{ textStatistics.characters }} · 段落 {{ textStatistics.paragraphs }} · 行数 {{ textStatistics.lines }} · 已选 {{ selectedCharacters }}</span><details><summary>纯文本快捷键</summary>Tab 缩进 · Shift+Tab 取消缩进 · Ctrl+B 加粗标记 · Ctrl+S 保存；标题、引用、图片与加粗使用可读文字标记。段落按非空文本行计数。</details></div></div>
          <details class="story-options">
            <summary>补充信息<span>{{ [form.summary && '摘要', form.role_prompt && '角色提示词', form.pinned && '已置顶'].filter(Boolean).join(' · ') || '摘要、角色提示词与置顶' }}</span></summary>
            <div class="story-options-fields">
              <label class="s-field"><span>故事摘要</span><textarea v-model="form.summary" rows="2" maxlength="500" placeholder="一两句话，记住这一天" /></label>
              <label class="s-field"><span>角色提示词</span><textarea v-model="form.role_prompt" rows="3" maxlength="1000" placeholder="希望它怎样提起这段故事" /></label>
            </div>
          </details>
          <section ref="attachmentTarget" class="story-attachment-section" :class="{ 'is-dragging': dragOver }" aria-label="故事图片"><header><strong>附件图片（{{ form.image_assets?.length || 0 }}）</strong><button class="s-button quiet" type="button" :disabled="busy || !selectedImage" @click="removeImage">解除引用</button></header><p class="story-tool-note">可拖入图片，解除引用后原文件保留在本机。新故事可先添加图片再保存。</p><div class="story-attachments"><button v-for="path in form.image_assets || []" :key="path" class="story-image-choice" type="button" :aria-pressed="selectedImage === path" :aria-label="`选择图片 ${path.split('/').pop()}`" @click="selectedImage = path"><img v-if="assetUrls[path]" :src="assetUrls[path]" alt="故事图片" @error="delete assetUrls[path]; assetErrors[path] = '图片无法显示'" /><ImageOff v-else :size="24" /></button><button class="s-button" type="button" :disabled="busy" @click="addImage()"><ImagePlus :size="16" />添加图片</button><button v-if="selectedImage && assetErrors[selectedImage]" class="s-button" type="button" @click="loadAsset(selectedImage)">重新读取图片</button></div></section>
        </div>
        <footer class="s-form-footer"><span role="status">{{ petName }} · {{ importing ? '正在导入图片…' : dirty ? '有未保存修改' : feedback || (editing ? '已保存' : '写下第一句话吧') }}</span><div class="s-footer-actions"><button class="s-button" type="button" :disabled="busy || !dirty" @click="restoreDraft">还原修改</button><button class="s-button primary" type="submit" :disabled="busy || !dirty || (!form.title.trim() && !form.content.trim())"><LoaderCircle v-if="saving" class="spinning" :size="16" />{{ saving ? '保存中' : '保存故事' }}</button></div></footer>
      </form>
    </div>
    <StoryReader v-if="reading" :story="reading" :pet-name="petName" @close="reading = null" />
    <StoryContextDialog v-if="showContext" :key="petId" :pet-id="petId" :pet-name="petName" @close="showContext = false" @saved="refresh" @dirty-changed="toolDirty = $event" @busy-changed="toolBusy = $event" />
    <StoryBackgroundDialog v-if="showBackground" :key="petId" :pet-id="petId" :pet-name="petName" @close="showBackground = false" @saved="refreshWritingBackground" @dirty-changed="toolDirty = $event" @busy-changed="toolBusy = $event" />
    <ConfirmDialog v-if="pendingSelection" title="放弃未保存的故事修改？" description="切换故事后，当前标题、摘要、正文和角色提示词修改不会保留。" confirm-label="放弃并继续" @cancel="pendingSelection = null" @confirm="discardAndContinue" />
    <ConfirmDialog v-if="showDeleteConfirm" title="删除这段故事？" :description="`将移除“${editing?.title || '未命名故事'}”这条记录，已导入的图片文件仍保留在本地。`" confirm-label="删除故事" danger :busy="deleting" @cancel="showDeleteConfirm = false" @confirm="deleteCurrentStory" />
  </section>
</template>
