<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from "vue";
import AiPage from "./AiPage.vue";
import ModalDialog from "../../components/ModalDialog.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";

// 内嵌配置保留制作窗口和描述草稿，关闭只处理本弹层自己的未保存修改。
withDefaults(defineProps<{ initialTab?: "text" | "image" | "free" }>(), { initialTab: "text" });
const emit = defineEmits<{ close: []; busyChanged: [value: boolean]; dirtyChanged: [value: boolean]; changed: [] }>();
const dirty = ref(false), busy = ref(false), confirmDiscard = ref(false), childModalOpen = ref(false);
const aiView = ref<InstanceType<typeof AiPage> | null>(null);
let closing = false;
async function close() {
  if (busy.value || closing) return;
  closing = true;
  try {
    if (dirty.value && !(await aiView.value?.flushPending())) { confirmDiscard.value = true; return; }
    emit("close");
  } finally { closing = false; }
}
watch(dirty, value => emit("dirtyChanged", value), { flush: "sync" });
watch([busy, confirmDiscard], ([working, confirming]) => emit("busyChanged", working || confirming), { flush: "sync" });
onBeforeUnmount(() => { emit("dirtyChanged", false); emit("busyChanged", false); });
</script>

<template>
  <Teleport to="body">
    <div @keydown.stop>
      <ModalDialog class="ai-settings-modal" title="AI与模型" description="配置文本规划、图像生成与免费额度入口；制作草稿会保留" wide :busy="busy || confirmDiscard" :inert="confirmDiscard || childModalOpen" @close="close">
        <template #title><span class="ai-settings-title"><button class="s-button" type="button" :disabled="busy || confirmDiscard" @click="close">返回制作</button><span>AI与模型</span></span></template>
        <AiPage ref="aiView" :initial-tab="initialTab" @dirty-changed="dirty = $event" @busy-changed="busy = $event" @modal-open-changed="childModalOpen = $event" @changed="emit('changed')" />
      </ModalDialog>
      <ConfirmDialog v-if="confirmDiscard" class="ai-settings-child" title="放弃未保存的AI配置？" description="已保存的服务和制作窗口会保留，这次未保存的配置修改将放弃。" confirm-label="放弃并关闭" @cancel="confirmDiscard = false" @confirm="emit('close')" />
    </div>
  </Teleport>
</template>
