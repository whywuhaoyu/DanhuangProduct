<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ImageOff, ImagePlus, Upload } from "@lucide/vue";
import ModalDialog from "../../components/ModalDialog.vue";
import { storyToolsApi } from "../../api/storyTools";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import { useNativeImageDrop } from "../../composables/nativeImageDrop";
import "./story-tools.css";
const props = defineProps<{ petId: string; petName: string }>();
const emit = defineEmits<{ close: []; saved: [asset: string]; dirtyChanged: [value: boolean]; busyChanged: [value: boolean] }>();
const petId = props.petId;
const target = ref<HTMLElement | null>(null);
const initial = ref(""); const selected = ref(""); const mainAsset = ref(""); const image = ref("");
const loading = ref(true); const busy = ref(false); const error = ref(""); let mounted = true; let imageRevision = 0;
const changed = computed(() => selected.value !== initial.value);
watch(changed, value => emit("dirtyChanged", value), { immediate: true });
watch([busy, loading], ([a,b]) => emit("busyChanged", a || b), { immediate: true });
async function preview(asset: string) {
  selected.value = asset; image.value = ""; const request = ++imageRevision;
  if (!asset) return;
  try { const result = await runtimeApi.getRuntimeAsset(asset); if (mounted && request === imageRevision) image.value = result.data_url; }
  catch (reason) { if (mounted && request === imageRevision) error.value = toUserFacingError(reason, "写作背景无法预览"); }
}
async function load() {
  try { const [workspace, setup] = await Promise.all([storyToolsApi.get(petId), runtimeApi.getPetSetupStatus(petId)]); if (!mounted) return; initial.value = workspace.background_asset; mainAsset.value = setup.pet.identity_asset || ""; await preview(workspace.background_asset); }
  catch (reason) { if (mounted) error.value = toUserFacingError(reason, "写作背景无法读取"); }
  finally { if (mounted) loading.value = false; }
}
async function choose(paths?: string[]) {
  if (busy.value || loading.value) return;
  busy.value = true; error.value = "";
  try { const assets = paths ? await storyToolsApi.drop(petId, paths, true) : await storyToolsApi.choose(petId, true); if (mounted && assets[0]) await preview(assets[0].asset_path); }
  catch (reason) { if (mounted) error.value = toUserFacingError(reason, "背景图片未导入"); }
  finally { if (mounted) busy.value = false; }
}
const { dragOver } = useNativeImageDrop({ target, enabled: () => !busy.value && !loading.value, onDrop: choose, onError: message => { error.value = message; } });
async function save() {
  if (busy.value || !changed.value) return; busy.value = true; error.value = "";
  try { await storyToolsApi.saveBackground(petId, selected.value); if (mounted) { emit("saved", selected.value); emit("close"); } }
  catch (reason) { if (mounted) error.value = toUserFacingError(reason, "背景没有保存，请重试"); }
  finally { if (mounted) busy.value = false; }
}
onMounted(load);
onBeforeUnmount(() => { mounted = false; imageRevision++; emit("dirtyChanged", false); emit("busyChanged", false); });
</script>
<template>
  <ModalDialog class="story-background-dialog" title="写作背景" :description="`只影响${petName}的写作界面`" :busy="busy" @close="emit('close')">
    <p class="story-background-note">侧栏显示背景缩略图，正文保持暖色纯底。</p>
    <div v-if="loading" class="s-state" role="status">正在读取背景…</div>
    <div v-else class="story-background-fields">
      <div class="story-background-label"><strong>背景图片来源</strong><span>PNG / JPG / WebP</span></div>
      <div ref="target" class="story-background-drop" :class="{ 'is-dragging': dragOver }"><Upload :size="24" /><span>拖拽图片到此处放置</span><small>或使用下方按钮选取本地素材</small></div>
      <div class="story-background-actions"><button class="button ghost" type="button" :disabled="busy || !mainAsset" @click="preview(mainAsset)">使用宠物主图</button><button class="button ghost" type="button" :disabled="busy" @click="choose()"><ImagePlus :size="16" />选择本机图片</button><button class="button ghost" type="button" :disabled="busy || !selected" @click="preview('')">清空背景</button></div>
      <div class="story-background-preview"><img v-if="image" :src="image" alt="当前选择的写作背景" /><ImageOff v-else :size="28" /><div><strong>本机图片预览</strong><span>{{ selected ? selected.split('/').pop() : '未选择图片（使用默认纯色）' }}</span></div><small>{{ changed ? '待保存' : '无改动' }}</small></div>
    </div>
    <p v-if="error" class="inline-alert" role="alert">{{ error }}</p>
    <template #footer><button class="button ghost" type="button" :disabled="busy" @click="emit('close')">取消</button><button class="button primary" type="button" :disabled="busy || loading || !changed" @click="save">应用并保存</button></template>
  </ModalDialog>
</template>
