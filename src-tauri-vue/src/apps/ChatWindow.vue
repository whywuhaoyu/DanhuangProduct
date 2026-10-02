<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import ChatExperience from "../features/chat/ChatExperience.vue";
import StitchWindowBar from "../components/StitchWindowBar.vue";
import StitchNav from "../components/StitchNav.vue";
import { isTauri, runtimeApi } from "../api/runtime";
import { useRuntimeStore } from "../stores/runtime";
import { toUserFacingError } from "../composables/userError";

const store = useRuntimeStore();
const chatView = ref<InstanceType<typeof ChatExperience> | null>(null);
const navigationError = ref("");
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
onMounted(() => store.initialize());
onBeforeUnmount(() => store.dispose());
</script>

<template>
  <main class="stitch-ui stitch-chat-window">
    <StitchWindowBar :pet-name="store.currentPet.value?.display_name" chat @navigate="navigate" @chat-settings="openChatSettings" />
    <ChatExperience ref="chatView" compact @navigate="navigate" />
    <p v-if="navigationError" class="stitch-navigation-error" role="alert">{{ navigationError }}</p>
    <StitchNav active="chat" @navigate="navigate" />
  </main>
</template>
