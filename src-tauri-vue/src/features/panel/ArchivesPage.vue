<script setup lang="ts">
import { onMounted, ref } from "vue";
import { Archive, Heart, MessageCircle } from "@lucide/vue";
import { runtimeApi } from "../../api/runtime";
import type { ArchivePetSummary } from "../../types/runtime";

const archives = ref<ArchivePetSummary[]>([]);
const loading = ref(true);
const error = ref("");

onMounted(async () => {
  try {
    archives.value = await runtimeApi.listArchives();
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    loading.value = false;
  }
});
</script>

<template>
  <div class="page-flow">
    <section class="content-section">
      <header class="section-heading"><div><span class="eyebrow">陪伴档案</span><h2>每位家人的相伴记录</h2></div><Archive :size="21" /></header>
      <p v-if="error" class="inline-alert">{{ error }}</p>
      <div v-if="loading" class="loading-state">正在整理档案...</div>
      <div v-else class="archive-grid">
        <article v-for="archive in archives" :key="archive.pet.id" class="archive-item">
          <header><div class="archive-avatar">{{ archive.pet.display_name.slice(0, 1) }}</div><div><strong>{{ archive.pet.display_name }}</strong><span>{{ archive.pet.species }} · Lv.{{ archive.companion.level }} {{ archive.companion.title }}</span></div></header>
          <div class="archive-metrics">
            <span><Heart :size="14" />{{ archive.companion.hours }} 小时</span>
            <span><MessageCircle :size="14" />{{ archive.chat_message_count }} 条对话</span>
            <span><Archive :size="14" />{{ archive.story_count }} 个故事</span>
          </div>
          <p v-if="archive.recent_messages.length">“{{ archive.recent_messages[archive.recent_messages.length - 1]?.content }}”</p>
          <p v-else class="muted-copy">还没有留下对话记录。</p>
        </article>
      </div>
    </section>
  </div>
</template>
