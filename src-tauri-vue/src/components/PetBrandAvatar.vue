<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from "vue";
import { runtimeApi } from "../api/runtime";
import type { PetManifest, PetSummary } from "../types/runtime";

const props = defineProps<{ pet?: PetSummary | null; manifest?: PetManifest | null }>();
const imageUrl = ref("");
const source = ref("brand");
let revision = 0;

async function load() {
  const request = ++revision;
  imageUrl.value = "";
  source.value = "brand";
  const pet = props.pet;
  if (!pet) return;
  try {
    let manifest: PetManifest | null = props.manifest?.pet.id === pet.id ? props.manifest : null;
    if (!manifest) {
      try { manifest = await runtimeApi.getPetManifest(pet.id); }
      catch { /* 素材未齐的草稿可以继续尝试已登记的主形象。 */ }
    }
    const action = manifest?.actions.find(item => item.id === "idle" && item.playable)
      ?? manifest?.actions.find(item => item.id === "standing" && item.playable);
    const path = action?.asset_path ?? pet.identity_asset;
    if (!path || request !== revision) return;
    const asset = await runtimeApi.getRuntimeAsset(path);
    const image = new Image();
    image.src = asset.data_url;
    await image.decode();
    if (request !== revision) return;
    const width = action && manifest ? manifest.cell_width : image.naturalWidth;
    const height = action && manifest ? manifest.cell_height : image.naturalHeight;
    const row = action?.row ?? 0;
    if (width <= 0 || height <= 0 || width * height > 16_777_216
      || image.naturalWidth < width || image.naturalHeight < (row + 1) * height) return;
    const frame = document.createElement("canvas");
    frame.width = width; frame.height = height;
    const context = frame.getContext("2d", { willReadFrequently: true });
    if (!context) return;
    context.drawImage(image, 0, row * height, width, height, 0, 0, width, height);
    const pixels = context.getImageData(0, 0, width, height).data;
    let left = width, top = height, right = -1, bottom = -1;
    for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) {
      if (pixels[(y * width + x) * 4 + 3] < 24) continue;
      left = Math.min(left, x); top = Math.min(top, y);
      right = Math.max(right, x); bottom = Math.max(bottom, y);
    }
    if (right < left || bottom < top) return;
    const canvas = document.createElement("canvas");
    // 保留足够的源像素供高 DPI 标题栏显示，视觉尺寸仍由样式控制。
    const outputSize = 128;
    canvas.width = outputSize; canvas.height = outputSize;
    const target = canvas.getContext("2d");
    if (!target) return;
    const contentWidth = right - left + 1, contentHeight = bottom - top + 1;
    const scale = Math.min((outputSize - 8) / contentWidth, (outputSize - 8) / contentHeight);
    const drawnWidth = Math.max(1, Math.round(contentWidth * scale));
    const drawnHeight = Math.max(1, Math.round(contentHeight * scale));
    target.imageSmoothingEnabled = false;
    target.drawImage(frame, left, top, contentWidth, contentHeight,
      Math.floor((outputSize - drawnWidth) / 2), Math.floor((outputSize - drawnHeight) / 2), drawnWidth, drawnHeight);
    if (request !== revision) return;
    imageUrl.value = canvas.toDataURL("image/png");
    source.value = action ? action.id : "identity";
  } catch { /* 缺图、读图失败或被取消时显示同一个品牌标识。 */ }
}
watch(() => [props.pet, props.manifest], load, { immediate: true, flush: "sync" });
onBeforeUnmount(() => { revision++; });
</script>

<template>
  <span class="pet-brand-avatar" :data-pet-id="pet?.id || ''" :data-source="source" aria-hidden="true">
    <img :src="imageUrl || '/brand/danhuang-app.png'" :class="{ 'is-pixel-pet': Boolean(imageUrl) }" alt="" width="32" height="32" draggable="false" />
  </span>
</template>

<style scoped>
.pet-brand-avatar { display: inline-flex; flex: 0 0 32px; width: 32px; height: 32px; align-items: center; justify-content: center; background: transparent; }
.pet-brand-avatar img { display: block; width: 32px; height: 32px; object-fit: contain; pointer-events: none; }
.pet-brand-avatar img.is-pixel-pet { image-rendering: pixelated; }
</style>
