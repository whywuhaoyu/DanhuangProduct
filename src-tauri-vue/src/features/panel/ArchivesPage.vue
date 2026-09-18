<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import { Archive, CalendarDays, Heart, ImageOff, MessageCircle, RefreshCw } from "@lucide/vue";
import ModalDialog from "../../components/ModalDialog.vue";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import type { ArchiveDetail, ArchivePetSummary } from "../../types/runtime";

const archives = ref<ArchivePetSummary[]>([]);
const portraits = reactive<Record<string, string>>({});
const portraitErrors = reactive<Record<string, string>>({});
const loading = ref(true);
const error = ref("");
const detail = ref<ArchiveDetail | null>(null);
const detailLoading = ref("");
const detailError = ref("");
const detailTab = ref<"calendar" | "messages" | "memory">("calendar");

async function loadPortrait(archive: ArchivePetSummary) {
  const asset = archive.pet.identity_asset;
  if (!asset) {
    portraitErrors[archive.pet.id] = "还没有主形象";
    return;
  }
  portraitErrors[archive.pet.id] = "";
  try {
    portraits[archive.pet.id] = (await runtimeApi.getRuntimeAsset(asset)).data_url;
  } catch (reason) {
    portraitErrors[archive.pet.id] = toUserFacingError(reason, "主形象无法加载");
  }
}

async function loadArchives() {
  loading.value = true;
  error.value = "";
  try {
    archives.value = await runtimeApi.listArchives();
    await Promise.all(archives.value.map(loadPortrait));
  } catch (reason) {
    error.value = toUserFacingError(reason, "陪伴档案暂时无法读取，请重试。");
  } finally {
    loading.value = false;
  }
}

async function openDetail(archive: ArchivePetSummary) {
  detailLoading.value = archive.pet.id;
  detailError.value = "";
  try {
    detail.value = await runtimeApi.getArchiveDetail(archive.pet.id);
    detailTab.value = "calendar";
  } catch (reason) {
    detailError.value = toUserFacingError(reason, "这份档案暂时无法打开，请重试。");
  } finally {
    detailLoading.value = "";
  }
}

function formatTime(value: string) {
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

function moodLabel(value: string) {
  return ({ quiet: "安静", happy: "开心", worried: "担心", caring: "关心" } as Record<string, string>)[value] ?? "平静";
}

onMounted(loadArchives);
</script>

<template>
  <div class="page-flow">
    <section class="content-section">
      <header class="section-heading"><div><span class="eyebrow">陪伴档案</span><h2>每位家人的相伴记录</h2></div><button class="icon-button subtle" type="button" title="刷新档案" :disabled="loading" @click="loadArchives"><RefreshCw :size="17" /></button></header>
      <p v-if="error" class="inline-alert">{{ error }}</p>
      <p v-if="detailError" class="inline-alert">{{ detailError }}</p>
      <div v-if="loading" class="loading-state">正在整理档案...</div>
      <div v-else-if="!archives.length" class="empty-state compact-empty"><Archive :size="22" /><strong>还没有陪伴档案</strong><span>创建宠物并开始互动后会在这里积累记录。</span></div>
      <div v-else class="archive-grid">
        <article v-for="archive in archives" :key="archive.pet.id" class="archive-item">
          <header>
            <div class="archive-portrait">
              <img v-if="portraits[archive.pet.id]" :src="portraits[archive.pet.id]" :alt="`${archive.pet.display_name}的主形象`" />
              <button v-else type="button" :title="portraitErrors[archive.pet.id]" @click="loadPortrait(archive)"><ImageOff :size="18" /><span>{{ portraitErrors[archive.pet.id] || "加载形象" }}</span></button>
            </div>
            <div><strong>{{ archive.pet.display_name }}</strong><span>{{ archive.pet.category_detail || archive.pet.species }} · Lv.{{ archive.companion.level }} {{ archive.companion.title }}</span></div>
          </header>
          <div class="archive-metrics">
            <span><Heart :size="14" />{{ archive.companion.hours }} 小时</span>
            <span><MessageCircle :size="14" />{{ archive.chat_message_count }} 条对话</span>
            <span><Archive :size="14" />{{ archive.story_count }} 个故事</span>
          </div>
          <p v-if="archive.recent_messages.length">“{{ archive.recent_messages[archive.recent_messages.length - 1]?.content }}”</p>
          <p v-else class="muted-copy">还没有留下对话记录。</p>
          <button class="button ghost archive-open" type="button" :disabled="detailLoading === archive.pet.id" @click="openDetail(archive)">{{ detailLoading === archive.pet.id ? "读取中" : "查看完整档案" }}</button>
        </article>
      </div>
    </section>

    <ModalDialog v-if="detail" :title="`${detail.summary.pet.display_name}的陪伴档案`" :description="`累计 ${detail.summary.companion.hours} 小时，${detail.summary.chat_message_count} 条对话`" wide @close="detail = null">
      <nav class="panel-subnav archive-detail-tabs" aria-label="档案详情">
        <button type="button" :class="{ active: detailTab === 'calendar' }" @click="detailTab = 'calendar'"><CalendarDays :size="15" />月份与日期</button>
        <button type="button" :class="{ active: detailTab === 'messages' }" @click="detailTab = 'messages'"><MessageCircle :size="15" />聊天详情</button>
        <button type="button" :class="{ active: detailTab === 'memory' }" @click="detailTab = 'memory'"><Heart :size="15" />陪伴记忆</button>
      </nav>
      <section v-if="detailTab === 'calendar'" class="archive-month-list">
        <div v-if="!detail.months.length" class="empty-state compact-empty"><CalendarDays :size="20" /><strong>还没有按日期积累的对话</strong></div>
        <article v-for="month in detail.months" :key="month.month"><header><strong>{{ month.month }}</strong><span>{{ month.message_count }} 条消息</span></header><div><time v-for="date in month.active_dates" :key="date">{{ date }}</time></div></article>
      </section>
      <section v-else-if="detailTab === 'messages'" class="archive-message-list">
        <div v-if="!detail.messages.length" class="empty-state compact-empty"><MessageCircle :size="20" /><strong>还没有聊天记录</strong></div>
        <article v-for="message in detail.messages" :key="message.id" :class="message.role === 'owner' ? 'owner' : 'pet'"><header><strong>{{ message.role === "owner" ? "主人" : detail.summary.pet.display_name }}</strong><time>{{ formatTime(message.time) }}</time></header><p>{{ message.content }}</p></article>
      </section>
      <section v-else class="archive-memory-detail">
        <dl><div><dt>累计回复</dt><dd>{{ detail.memory.reply_count }} 次</dd></div><div><dt>最近情绪</dt><dd>{{ moodLabel(detail.memory.last_mood) }}</dd></div><div><dt>最近更新</dt><dd>{{ formatTime(detail.memory.updated_at) || "未记录" }}</dd></div></dl>
        <div><strong>记住的表达</strong><p v-if="!detail.memory.learned_phrases.length" class="muted-copy">还没有形成稳定的常用表达。</p><span v-for="phrase in detail.memory.learned_phrases" :key="phrase">{{ phrase }}</span></div>
      </section>
    </ModalDialog>
  </div>
</template>
