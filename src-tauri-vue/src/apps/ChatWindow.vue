<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import ChatExperience from "../features/chat/ChatExperience.vue";
import StitchWindowBar from "../components/StitchWindowBar.vue";
import StitchNav from "../components/StitchNav.vue";
import { isTauri, runtimeApi } from "../api/runtime";
import { useRuntimeStore } from "../stores/runtime";
import { toUserFacingError } from "../composables/userError";
import { useSafeExit } from "../composables/safeExit";

const store = useRuntimeStore();
const navigation = computed(() => store.runtime.value?.settings.panel_navigation ?? "top");
const chatView = ref<InstanceType<typeof ChatExperience> | null>(null);
const navigationError = ref("");
const initialized = ref(false);
useSafeExit(() => initialized.value && !!chatView.value && !chatView.value.hasExitWork, () => {
  navigationError.value = "请先处理聊天草稿或正在进行的操作，再退出桌宠。";
  void chatView.value?.openExitDraftReview();
});
async function navigate(page: string) {
  if (page === "chat") return;
  navigationError.value = "";
  try {
    if (isTauri()) await runtimeApi.showPanelPage(page);
    else window.location.assign(`/?window=panel&page=${encodeURIComponent(page)}`);
  } catch (reason) { navigationError.value = toUserFacingError(reason, "页面没有打开，请重试。"); }
}
function openChatSettings(section: "roles" | "appearance" | "refresh") {
  if (section === "roles") chatView.value?.openRoles();
  else if (section === "appearance") chatView.value?.openAppearance();
  else void chatView.value?.refresh();
}
onMounted(async () => { try { await store.initialize(); initialized.value = true; } catch { navigationError.value = "聊天窗口尚未准备好，请重新打开后再退出。"; } });
onBeforeUnmount(() => store.dispose());
</script>

<template>
  <main class="stitch-ui stitch-chat-window desktop-v4">
    <StitchWindowBar :pet-name="store.currentPet.value?.display_name" :pet="store.currentPet.value" :manifest="store.manifest.value" chat desktop-v4 :navigation="navigation" active="chat" @navigate="navigate" @chat-settings="openChatSettings" />
    <div class="v4-body">
      <StitchNav v-if="navigation === 'left'" active="chat" desktop-v4 position="left" @navigate="navigate" />
      <ChatExperience ref="chatView" compact desktop-v4 @navigate="navigate" />
    </div>
    <p v-if="navigationError" class="stitch-navigation-error" role="alert">{{ navigationError }}</p>
    <StitchNav v-if="navigation === 'bottom'" active="chat" desktop-v4 position="bottom" @navigate="navigate" />
  </main>
</template>
