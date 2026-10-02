<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from "vue";
import { RefreshCw } from "@lucide/vue";
import ModalDialog from "../../components/ModalDialog.vue";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import type { StorySummary } from "../../types/runtime";
import "./secondary-workspaces.css";

const props = defineProps<{ story: StorySummary; petName: string; editable?: boolean }>();
const emit = defineEmits<{ close: []; edit: [] }>();
const urls = ref<Record<string, string>>({});
const errors = ref<Record<string, string>>({});
const pending = ref<Record<string, boolean>>({});
let revision = 0;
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
  <ModalDialog :title="story.title" :description="petName + ' · ' + (story.summary || '一起留下的故事')" wide @close="emit('close')">
    <article class="story-reader-document">
      <p>{{ story.content }}</p>
      <figure v-for="path in story.image_assets" :key="path">
        <img v-if="urls[path]" :src="urls[path]" alt="故事图片" @error="imageFailed(path)" />
        <div v-else class="s-state"><span :role="errors[path] ? 'alert' : 'status'">{{ errors[path] || '正在读取图片…' }}</span><button v-if="!pending[path]" class="s-button" type="button" @click="loadImage(path)"><RefreshCw :size="16" />重新读取图片</button></div>
      </figure>
      <aside v-if="story.role_prompt"><strong>陪伴角色边界</strong>{{ story.role_prompt }}</aside>
    </article>
    <template #footer><button v-if="editable" class="s-button" type="button" @click="emit('edit')">打开故事管理</button><button class="s-button" type="button" @click="emit('close')">收起</button></template>
  </ModalDialog>
</template>
