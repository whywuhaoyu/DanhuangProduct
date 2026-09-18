<script setup lang="ts">
import { computed, ref } from "vue";
import { Check, ImagePlus, LoaderCircle, MousePointer2, Play, Star } from "@lucide/vue";
import SpritePlayer from "../../components/SpritePlayer.vue";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import type { PetManifest, RuntimeSummary } from "../../types/runtime";

const props = defineProps<{ runtime: RuntimeSummary; manifest: PetManifest }>();
const emit = defineEmits<{ settingsChanged: [] }>();
const previewAction = ref("idle");
const savingAction = ref("");
const importing = ref(false);
const customActionLabel = ref("");
const importMessage = ref("");
const playingAction = ref("");
const actionError = ref("");
const playableActions = computed(() => props.manifest.actions.filter((action) => action.playable));
const selectedQuickActionIds = computed(() => new Set(props.runtime.settings.quick_menu_actions));
const selectedQuickActionCount = computed(
  () => playableActions.value.filter((action) => selectedQuickActionIds.value.has(action.id)).length,
);

async function play(actionId: string) {
  if (playingAction.value) return;
  playingAction.value = actionId;
  actionError.value = "";
  previewAction.value = actionId === "running" ? "running-right" : actionId;
  try {
    await runtimeApi.playAction(actionId);
  } catch (reason) {
    previewAction.value = "idle";
    actionError.value = toUserFacingError(reason, "动作没有播放，请重试。");
  } finally {
    playingAction.value = "";
  }
}

async function toggleQuickAction(actionId: string) {
  if (savingAction.value) return;
  savingAction.value = actionId;
  actionError.value = "";
  const selected = new Set(props.runtime.settings.quick_menu_actions);
  if (selected.has(actionId)) selected.delete(actionId);
  else selected.add(actionId);
  try {
    await runtimeApi.updateSettings({ quick_menu_actions: [...selected] });
    emit("settingsChanged");
  } catch (reason) {
    actionError.value = toUserFacingError(reason, "右键菜单没有更新，请重试。");
  } finally {
    savingAction.value = "";
  }
}

async function importCustomAction() {
  if (importing.value) return;
  importing.value = true;
  importMessage.value = "";
  try {
    const label = customActionLabel.value.trim() || "自定义动作";
    const [asset] = await runtimeApi.pickAndImportAssets({
      pet_id: props.manifest.pet.id,
      kind: "action",
      action_id: `custom-${Date.now()}`,
      action_label: label,
    });
    customActionLabel.value = "";
    importMessage.value = asset ? `${label}已导入，${asset.qa_status}` : "未选择动作条，动作库没有变化。";
    emit("settingsChanged");
  } catch (reason) {
    importMessage.value = toUserFacingError(reason, "动作没有导入成功，请重试。");
  } finally {
    importing.value = false;
  }
}
</script>

<template>
  <div class="actions-layout">
    <aside class="action-preview-pane">
      <span class="eyebrow">实时预览</span>
      <h2>{{ manifest.actions.find((item) => item.id === previewAction)?.label ?? "待机" }}</h2>
      <div class="action-preview-stage">
        <SpritePlayer :manifest="manifest" :action-id="previewAction" :scale="0.82" :speed="runtime.settings.animation_speed" :loop="previewAction === 'idle' || previewAction.startsWith('running')" @finished="previewAction = 'idle'" />
      </div>
      <div class="preview-meta">
        <span><Play :size="14" />{{ playableActions.length }} 个可播放动作</span>
        <span><MousePointer2 :size="14" />右键菜单已选 {{ selectedQuickActionCount }} 个</span>
      </div>
    </aside>

    <section class="action-library">
      <header class="section-heading"><div><span class="eyebrow">动作库</span><h2>点击动作立即让桌宠播放</h2></div></header>
      <details class="secondary-details action-import-details"><summary>导入扩展动作</summary>
      <form class="action-import-row" @submit.prevent="importCustomAction">
        <label class="field"><span>扩展动作名称</span><input v-model="customActionLabel" maxlength="40" placeholder="例如：伸个懒腰" /></label>
        <button class="button ghost" type="submit" :disabled="importing"><LoaderCircle v-if="importing" class="spinning" :size="16" /><ImagePlus v-else :size="16" />{{ importing ? "导入中" : "导入动作条" }}</button>
      </form></details>
      <p v-if="importMessage" class="inline-alert" :class="{ 'inline-success': !importMessage.includes('没有') && !importMessage.includes('失败') && !importMessage.includes('请重试') }">{{ importMessage }}</p>
      <p v-if="actionError" class="inline-alert">{{ actionError }}</p>
      <div class="action-library-grid">
        <article v-for="action in playableActions" :key="action.id" class="action-item" :class="{ selected: previewAction === action.id }">
          <button class="action-play-button" type="button" :disabled="Boolean(playingAction)" @click="play(action.id)">
            <Play :size="17" />
            <span><strong>{{ action.label }}</strong><small>{{ action.source === 'extension' ? '扩展动作' : action.base_action ? '基础动作' : '完整动作包' }}</small></span>
          </button>
          <button class="favorite-button" type="button" :title="selectedQuickActionIds.has(action.id) ? '从右键菜单移除' : '加入右键菜单'" :disabled="savingAction === action.id" @click="toggleQuickAction(action.id)">
            <Check v-if="selectedQuickActionIds.has(action.id)" :size="16" />
            <Star v-else :size="16" />
          </button>
        </article>
      </div>
    </section>
  </div>
</template>
