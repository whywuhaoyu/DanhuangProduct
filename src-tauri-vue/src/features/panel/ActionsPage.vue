<script setup lang="ts">
import { computed, ref } from "vue";
import { Check, MousePointer2, Play, Star } from "@lucide/vue";
import SpritePlayer from "../../components/SpritePlayer.vue";
import { runtimeApi } from "../../api/runtime";
import type { PetManifest, RuntimeSummary } from "../../types/runtime";

const props = defineProps<{ runtime: RuntimeSummary; manifest: PetManifest }>();
const emit = defineEmits<{ settingsChanged: [] }>();
const previewAction = ref("idle");
const savingAction = ref("");
const playableActions = computed(() => props.manifest.actions.filter((action) => action.playable));

async function play(actionId: string) {
  previewAction.value = actionId === "running" ? "running-right" : actionId;
  await runtimeApi.playAction(actionId);
}

async function toggleQuickAction(actionId: string) {
  savingAction.value = actionId;
  const selected = new Set(props.runtime.settings.quick_menu_actions);
  if (selected.has(actionId)) selected.delete(actionId);
  else selected.add(actionId);
  await runtimeApi.updateSettings({ quick_menu_actions: [...selected] });
  savingAction.value = "";
  emit("settingsChanged");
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
        <span><MousePointer2 :size="14" />右键菜单已选 {{ runtime.settings.quick_menu_actions.length }} 个</span>
      </div>
    </aside>

    <section class="action-library">
      <header class="section-heading"><div><span class="eyebrow">动作库</span><h2>点击动作立即让桌宠播放</h2></div></header>
      <div class="action-library-grid">
        <article v-for="action in playableActions" :key="action.id" class="action-item" :class="{ selected: previewAction === action.id }">
          <button class="action-play-button" type="button" @click="play(action.id)">
            <Play :size="17" />
            <span><strong>{{ action.label }}</strong><small>{{ action.source === 'extension' ? '扩展动作' : action.base_action ? '基础动作' : '完整动作包' }}</small></span>
          </button>
          <button class="favorite-button" type="button" :title="action.in_quick_menu ? '从右键菜单移除' : '加入右键菜单'" :disabled="savingAction === action.id" @click="toggleQuickAction(action.id)">
            <Check v-if="runtime.settings.quick_menu_actions.includes(action.id)" :size="16" />
            <Star v-else :size="16" />
          </button>
        </article>
      </div>
    </section>
  </div>
</template>
