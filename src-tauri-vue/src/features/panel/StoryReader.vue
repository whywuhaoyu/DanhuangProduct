<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { RefreshCw } from "@lucide/vue";
import ModalDialog from "../../components/ModalDialog.vue";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import { parseStoryMarkdown } from "./storyMarkdown";
import type { StorySummary } from "../../types/runtime";
import "./secondary-workspaces.css";

const props = defineProps<{ story: StorySummary; petName: string; editable?: boolean }>();
const emit = defineEmits<{ close: []; edit: [] }>();
const urls = ref<Record<string, string>>({});
const errors = ref<Record<string, string>>({});
const pending = ref<Record<string, boolean>>({});
let revision = 0;

const parsed = computed(() => parseStoryMarkdown(props.story.content || "", props.story.image_assets));
const remainingAssets = computed(() =>
  props.story.image_assets.filter((path) => !parsed.value.usedAssets.has(path)),
);
const displayTitle = computed(() => props.story.title.trim() || "未命名手记");

async function loadImage(path: string, request = revision) {
  if (pending.value[path]) return;
  pending.value[path] = true;
  errors.value[path] = "";
  try {
    const asset = await runtimeApi.getRuntimeAsset(path);
    if (request === revision) urls.value[path] = asset.data_url;
  } catch (reason) {
    if (request === revision) errors.value[path] = toUserFacingError(reason, "图片暂时无法读取");
  } finally {
    if (request === revision) pending.value[path] = false;
  }
}
function imageFailed(path: string) {
  delete urls.value[path];
  errors.value[path] = "图片无法显示，请重新读取。";
}
watch(() => props.story, story => {
  revision++;
  urls.value = {}; errors.value = {}; pending.value = {};
  for (const path of story.image_assets) void loadImage(path);
}, { immediate: true });
onBeforeUnmount(() => revision++);
</script>

<template>
  <ModalDialog :title="displayTitle" :description="petName + ' · ' + (story.summary || '一起留下的故事')" wide @close="emit('close')">
    <article class="story-reader-document">
      <template v-for="(block, index) in parsed.blocks" :key="index">
        <h2 v-if="block.kind === 'heading' && block.level === 2" class="story-md-h2">
          <template v-for="(token, ti) in block.tokens" :key="ti">
            <strong v-if="token.kind === 'bold'">{{ token.text }}</strong>
            <em v-else-if="token.kind === 'italic'">{{ token.text }}</em>
            <code v-else-if="token.kind === 'code'">{{ token.text }}</code>
            <template v-else>{{ token.text }}</template>
          </template>
        </h2>
        <h3 v-else-if="block.kind === 'heading' && block.level === 3" class="story-md-h3">
          <template v-for="(token, ti) in block.tokens" :key="ti">
            <strong v-if="token.kind === 'bold'">{{ token.text }}</strong>
            <em v-else-if="token.kind === 'italic'">{{ token.text }}</em>
            <code v-else-if="token.kind === 'code'">{{ token.text }}</code>
            <template v-else>{{ token.text }}</template>
          </template>
        </h3>
        <blockquote v-else-if="block.kind === 'quote'" class="story-md-quote">
          <p v-for="(line, li) in block.lines" :key="li">
            <template v-for="(token, ti) in line" :key="ti">
              <strong v-if="token.kind === 'bold'">{{ token.text }}</strong>
              <em v-else-if="token.kind === 'italic'">{{ token.text }}</em>
              <code v-else-if="token.kind === 'code'">{{ token.text }}</code>
              <template v-else>{{ token.text }}</template>
            </template>
          </p>
        </blockquote>
        <ul v-else-if="block.kind === 'list'" class="story-md-list">
          <li v-for="(item, li) in block.items" :key="li">
            <template v-for="(token, ti) in item" :key="ti">
              <strong v-if="token.kind === 'bold'">{{ token.text }}</strong>
              <em v-else-if="token.kind === 'italic'">{{ token.text }}</em>
              <code v-else-if="token.kind === 'code'">{{ token.text }}</code>
              <template v-else>{{ token.text }}</template>
            </template>
          </li>
        </ul>
        <figure v-else-if="block.kind === 'image'">
          <template v-if="block.assetPath">
            <img v-if="urls[block.assetPath]" :src="urls[block.assetPath]" :alt="block.filename" @error="imageFailed(block.assetPath)" />
            <div v-else class="s-state"><span :role="errors[block.assetPath] ? 'alert' : 'status'">{{ errors[block.assetPath] || '正在读取图片…' }}</span><button v-if="!pending[block.assetPath]" class="s-button" type="button" @click="loadImage(block.assetPath)"><RefreshCw :size="16" />重新读取图片</button></div>
          </template>
          <figcaption v-else class="story-md-missing">图片「{{ block.filename }}」未关联附件</figcaption>
        </figure>
        <p v-else>
          <template v-for="(token, ti) in block.tokens" :key="ti">
            <strong v-if="token.kind === 'bold'">{{ token.text }}</strong>
            <em v-else-if="token.kind === 'italic'">{{ token.text }}</em>
            <code v-else-if="token.kind === 'code'">{{ token.text }}</code>
            <template v-else>{{ token.text }}</template>
          </template>
        </p>
      </template>
      <figure v-for="path in remainingAssets" :key="path">
        <img v-if="urls[path]" :src="urls[path]" alt="故事图片" @error="imageFailed(path)" />
        <div v-else class="s-state"><span :role="errors[path] ? 'alert' : 'status'">{{ errors[path] || '正在读取图片…' }}</span><button v-if="!pending[path]" class="s-button" type="button" @click="loadImage(path)"><RefreshCw :size="16" />重新读取图片</button></div>
      </figure>
      <aside v-if="story.role_prompt"><strong>陪伴角色边界</strong>{{ story.role_prompt }}</aside>
    </article>
    <template #footer><button v-if="editable" class="s-button" type="button" @click="emit('edit')">打开故事管理</button><button class="s-button" type="button" @click="emit('close')">收起</button></template>
  </ModalDialog>
</template>

<style scoped>
.story-md-h2 { font-size: 18px; line-height: 1.4; margin: 14px 0 6px; font-weight: 700; }
.story-md-h3 { font-size: 15px; line-height: 1.45; margin: 12px 0 4px; font-weight: 600; }
.story-md-quote { margin: 10px 0; padding: 8px 14px; border-left: 3px solid var(--v4-primary, #536b78); background: var(--v4-surface, #edf1f5); border-radius: 0 8px 8px 0; color: var(--v4-muted, #5f6d7b); }
.story-md-quote p { margin: 2px 0; }
.story-md-list { margin: 8px 0; padding-left: 20px; display: flex; flex-direction: column; gap: 4px; }
.story-md-missing { font-size: 12px; color: var(--v4-muted, #5f6d7b); padding: 8px 12px; border: 1px dashed var(--v4-line, #d8e0e7); border-radius: 8px; }
.story-reader-document code { padding: 1px 5px; border-radius: 4px; background: var(--v4-surface, #edf1f5); font-size: 0.92em; }
</style>
