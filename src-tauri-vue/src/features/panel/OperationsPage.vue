<script setup lang="ts">
import { ref } from "vue";
import { Bell, Eye, EyeOff, MessageCircle, Play, Send } from "@lucide/vue";
import { runtimeApi } from "../../api/runtime";
import type { PetManifest } from "../../types/runtime";
import SpritePlayer from "../../components/SpritePlayer.vue";
import { toUserFacingError } from "../../composables/userError";

defineProps<{ manifest: PetManifest }>();
const phrase = ref("");
const message = ref("");
const previewAction = ref("idle");

async function speak() {
  if (!phrase.value.trim()) return;
  try {
    await runtimeApi.speak(phrase.value);
    phrase.value = "";
    message.value = "已让桌宠说出这句话";
  } catch (reason) {
    message.value = toUserFacingError(reason, "没有发送成功，请重试");
  }
}

async function play(actionId: string) {
  try {
    await runtimeApi.playAction(actionId);
    previewAction.value = actionId === "running" ? "running-right" : actionId;
    message.value = "动作已发送到桌宠窗口";
  } catch (reason) {
    message.value = toUserFacingError(reason, "动作没有播放，请重试");
  }
}
</script>

<template>
  <div class="operations-layout">
    <aside class="content-section interaction-preview"><span class="eyebrow">一起待一会儿</span><h2>{{ manifest.pet.display_name }}</h2><SpritePlayer :manifest="manifest" :action-id="previewAction" :scale="0.6" :loop="previewAction === 'idle'" @finished="previewAction = 'idle'" /><p>点击右侧动作，桌宠会同步回应。</p></aside>
    <div class="page-flow">
    <section class="content-section">
      <header class="section-heading"><div><span class="eyebrow">快速互动</span><h2>马上让它回应</h2></div><Play :size="21" /></header>
      <div class="command-grid">
        <button v-for="action in manifest.actions.filter((item) => item.playable).slice(0, 8)" :key="action.id" type="button" @click="play(action.id)"><Play :size="17" /><span>{{ action.label }}</span></button>
      </div>
    </section>
    <section class="content-section">
      <header class="section-heading"><div><span class="eyebrow">说一句</span><h2>把文字显示在桌宠气泡里</h2></div><MessageCircle :size="21" /></header>
      <form class="phrase-form" @submit.prevent="speak"><input v-model="phrase" maxlength="180" placeholder="想让它说什么？" /><button class="button primary icon-only" type="submit" title="发送到桌宠"><Send :size="17" /></button></form>
      <p v-if="message" class="form-message" role="status">{{ message }}</p>
    </section>
    <section class="content-section">
      <header class="section-heading"><div><span class="eyebrow">窗口</span><h2>显示需要的入口</h2></div></header>
      <div class="command-grid window-command-grid">
        <button type="button" @click="runtimeApi.showWindow('pet', false)"><Eye :size="17" /><span>显示桌宠</span></button>
        <button type="button" @click="runtimeApi.hideWindow('pet')"><EyeOff :size="17" /><span>隐藏桌宠</span></button>
        <button type="button" @click="runtimeApi.showChatWindow()"><MessageCircle :size="17" /><span>独立对话</span></button>
        <button type="button" @click="runtimeApi.showReminderWindow()"><Bell :size="17" /><span>提醒窗口</span></button>
      </div>
    </section>
    </div>
  </div>
</template>
