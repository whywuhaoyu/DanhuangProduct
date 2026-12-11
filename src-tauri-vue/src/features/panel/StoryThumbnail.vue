<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ImageOff, LoaderCircle } from "@lucide/vue";
import { runtimeApi } from "../../api/runtime";

const props = defineProps<{ asset: string | null }>();
const element = ref<HTMLElement | null>(null);
const preview = ref("");
const failed = ref(!props.asset);
const loading = ref(false);
let observer: IntersectionObserver | null = null;
let visible = false;
let revision = 0;

async function loadVisibleImage() {
  if (!visible || !props.asset || preview.value || loading.value || failed.value) return;
  const request = ++revision;
  const asset = props.asset;
  loading.value = true;
  const image = new Image();
  try {
    const result = await runtimeApi.getRuntimeAsset(asset);
    if (request !== revision || !visible) return;
    image.src = result.data_url;
    await image.decode();
    if (request !== revision || !visible) return;
    const ratio = Math.min(1, 116 / image.naturalWidth, 92 / image.naturalHeight);
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(image.naturalWidth * ratio));
    canvas.height = Math.max(1, Math.round(image.naturalHeight * ratio));
    const context = canvas.getContext("2d");
    if (!context) throw new Error("缩略图无法显示");
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    preview.value = canvas.toDataURL("image/png");
  } catch {
    if (request === revision) failed.value = true;
  } finally {
    // 篇目只保留小预览，不在整个故事列表缓存原始照片。
    image.src = "";
    if (request === revision) loading.value = false;
  }
}

watch(() => props.asset, () => {
  revision++;
  preview.value = "";
  failed.value = !props.asset;
  loading.value = false;
  void loadVisibleImage();
});
onMounted(() => {
  observer = new IntersectionObserver(entries => {
    visible = entries.some(entry => entry.isIntersecting);
    if (visible) void loadVisibleImage();
  });
  if (element.value) observer.observe(element.value);
});
onBeforeUnmount(() => { revision++; observer?.disconnect(); });
</script>

<template>
  <span ref="element" class="story-entry-thumbnail" :title="failed ? '篇目首图无法读取，打开故事后可重新读取附件' : '篇目关联首图'">
    <img v-if="preview" :src="preview" alt="篇目关联首图" />
    <ImageOff v-else-if="failed" :size="20" aria-label="篇目首图无法读取" />
    <LoaderCircle v-else :size="18" :class="{ spinning: loading }" aria-label="篇目首图等待加载" />
  </span>
</template>
