<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { BookOpen, Pencil, Pin, Plus } from "@lucide/vue";
import { runtimeApi } from "../../api/runtime";
import type { StoryInput, StorySummary } from "../../types/runtime";

const props = defineProps<{ petId: string; petName: string }>();
const stories = ref<StorySummary[]>([]);
const editing = ref<StorySummary | null>(null);
const form = ref<StoryInput>({ pet_id: props.petId, title: "", content: "", story_type: "story", pinned: false });
const error = ref("");

async function refresh() {
  stories.value = await runtimeApi.listStories(props.petId);
}

function newStory() {
  editing.value = null;
  form.value = { pet_id: props.petId, title: "", content: "", story_type: "story", pinned: false };
}

function editStory(story: StorySummary) {
  editing.value = story;
  form.value = {
    pet_id: props.petId,
    story_id: story.id,
    story_type: story.story_type,
    title: story.title,
    content: story.content,
    pinned: story.pinned,
  };
}

async function save() {
  try {
    await runtimeApi.upsertStory({ ...form.value, pet_id: props.petId });
    newStory();
    await refresh();
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  }
}

watch(() => props.petId, async () => { newStory(); await refresh(); });
onMounted(refresh);
</script>

<template>
  <div class="stories-layout">
    <section class="story-list-pane">
      <header class="section-heading"><div><span class="eyebrow">{{ petName }}的故事</span><h2>记住值得留下的片段</h2></div><button class="button ghost" type="button" @click="newStory"><Plus :size="16" />新故事</button></header>
      <div v-if="!stories.length" class="empty-state"><BookOpen :size="28" /><strong>还没有故事</strong><span>从一件真实发生的小事开始记录。</span></div>
      <div class="story-list">
        <button v-for="story in stories" :key="story.id" type="button" :class="{ active: editing?.id === story.id }" @click="editStory(story)">
          <div><strong>{{ story.title }}</strong><span>{{ story.content.slice(0, 72) }}</span></div><Pin v-if="story.pinned" :size="14" />
        </button>
      </div>
    </section>
    <section class="story-editor-pane">
      <header class="section-heading"><div><span class="eyebrow">{{ editing ? '编辑记录' : '写一段新记录' }}</span><h2>{{ editing?.title || '故事、日记或想念' }}</h2></div><Pencil :size="20" /></header>
      <form class="story-form" @submit.prevent="save">
        <div class="form-row">
          <label class="field grow-field"><span>标题</span><input v-model="form.title" maxlength="120" /></label>
          <label class="field small-field"><span>类型</span><select v-model="form.story_type"><option value="story">故事</option><option value="diary">日记</option><option value="miss">想念</option></select></label>
        </div>
        <label class="field story-content-field"><span>内容</span><textarea v-model="form.content" rows="12" maxlength="20000" placeholder="写下真实发生的事..." /></label>
        <label class="check-row"><input v-model="form.pinned" type="checkbox" /><span>置顶这段记录</span></label>
        <p v-if="error" class="inline-alert">{{ error }}</p>
        <footer><button class="button primary" type="submit" :disabled="!form.title.trim() || !form.content.trim()">保存故事</button></footer>
      </form>
    </section>
  </div>
</template>
