<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import ModalDialog from "../../components/ModalDialog.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import { storyToolsApi, type StoryCandidate, type StoryGenerationPreview, type StoryWorkspace } from "../../api/storyTools";
import { toUserFacingError } from "../../composables/userError";
import "./story-tools.css";
const props = defineProps<{ petId: string; petName: string }>();
const emit = defineEmits<{ close: []; saved: []; dirtyChanged: [value: boolean]; busyChanged: [value: boolean] }>();
const petId = props.petId;
const workspace = ref<StoryWorkspace | null>(null);
const tab = ref<"summary" | "role">("summary");
const summary = ref(""); const role = ref(""); const source = ref("manual");
const loading = ref(true); const busy = ref(false); const error = ref(""); const discard = ref(false);
const candidates = ref<{ summary: StoryCandidate | null; role: StoryCandidate | null }>({ summary: null, role: null });
const activeCandidate = computed(() => candidates.value[tab.value]);
const preview = ref<StoryGenerationPreview | null>(null); const confirmStep = ref(0);
let requestKind: "summary" | "role" = "summary"; let mounted = true;
const contentDirty = computed(() => Boolean(workspace.value && (
  summary.value !== workspace.value.prompt_summary
  || role.value !== workspace.value.role_prompt
)));
const hasPendingCandidate = computed(() => candidates.value.summary !== null || candidates.value.role !== null);
const dirty = computed(() => contentDirty.value || hasPendingCandidate.value);
watch(dirty, value => emit("dirtyChanged", value), { immediate: true });
watch([busy, loading], ([a,b]) => emit("busyChanged", a || b), { immediate: true });
async function load() {
  loading.value = true; error.value = "";
  try { const result = await storyToolsApi.get(petId); if (!mounted) return; workspace.value = result; summary.value = result.prompt_summary; role.value = result.role_prompt; source.value = result.summary_source || "manual"; }
  catch (reason) { if (mounted) error.value = toUserFacingError(reason, "摘要暂时无法读取"); }
  finally { if (mounted) loading.value = false; }
}
function close() { if (busy.value) return; if (dirty.value) discard.value = true; else emit("close"); }
async function save() {
  if (!workspace.value || busy.value || !contentDirty.value) return;
  busy.value = true; error.value = "";
  try { await storyToolsApi.save(petId, workspace.value.revision, summary.value, role.value, source.value); if (mounted) { emit("saved"); emit("close"); } }
  catch (reason) { if (mounted) error.value = toUserFacingError(reason, "摘要没有保存，请重试"); }
  finally { if (mounted) busy.value = false; }
}
async function local() {
  if (busy.value || loading.value) return;
  const kind = tab.value; busy.value = true; error.value = "";
  try { const result = await storyToolsApi.local(petId, kind); if (mounted) candidates.value = { ...candidates.value, [kind]: result }; }
  catch (reason) { if (mounted) error.value = toUserFacingError(reason, "本地整理未完成"); }
  finally { if (mounted) busy.value = false; }
}
async function prepare() {
  if (!workspace.value?.ai_available || busy.value) return;
  busy.value = true; error.value = ""; requestKind = tab.value;
  try { const result = await storyToolsApi.prepare(petId, requestKind); if (mounted) { preview.value = result; confirmStep.value = 1; } else await storyToolsApi.cancel(result.token); }
  catch (reason) { if (mounted) error.value = toUserFacingError(reason, "无法准备AI整理，请检查当前服务"); }
  finally { if (mounted) busy.value = false; }
}
async function cancelGeneration() {
  if (busy.value) return;
  const pending = preview.value; preview.value = null; confirmStep.value = 0;
  if (pending) { try { await storyToolsApi.cancel(pending.token); } catch { /* 未外发的预览也会自动过期。 */ } }
}
async function confirmGeneration() {
  if (!preview.value || busy.value) return;
  const pending = preview.value; busy.value = true; error.value = "";
  try {
    await storyToolsApi.confirm(pending.token, confirmStep.value);
    if (confirmStep.value === 1) { confirmStep.value = 2; return; }
    preview.value = null; confirmStep.value = 0;
    const result = await storyToolsApi.generate(pending.token);
    if (mounted) candidates.value = { ...candidates.value, [requestKind]: result };
  } catch (reason) { if (mounted) { preview.value = null; confirmStep.value = 0; error.value = toUserFacingError(reason, "AI整理没有完成，可改用本地整理"); } }
  finally { if (mounted) busy.value = false; }
}
function adopt() {
  const current = activeCandidate.value;
  if (!current) return;
  if (tab.value === "summary") { summary.value = current.text; source.value = current.source; }
  else role.value = current.text;
  candidates.value = { ...candidates.value, [tab.value]: null };
}
function dismissCandidate() {
  candidates.value = { ...candidates.value, [tab.value]: null };
}
onMounted(load);
onBeforeUnmount(() => { mounted = false; const pending = preview.value; if (pending) void storyToolsApi.cancel(pending.token).catch(() => {}); emit("dirtyChanged", false); emit("busyChanged", false); });
</script>
<template>
  <ModalDialog class="story-context-dialog" title="故事摘要与角色" :description="`${petName} · 整只宠物的故事汇总，本机保存`" :busy="busy" @close="close" @keydown.ctrl.s.prevent.stop="save">
    <div v-if="loading" class="s-state" role="status">正在读取摘要…</div>
    <div v-else-if="workspace" class="story-context-body">
      <div class="story-context-tabs" role="group" aria-label="摘要类型"><button type="button" :aria-pressed="tab === 'summary'" :disabled="busy" @click="tab = 'summary'">故事摘要</button><button type="button" :aria-pressed="tab === 'role'" :disabled="busy" @click="tab = 'role'">角色提示词</button></div>
      <div class="story-context-actions"><span>{{ workspace.summary_updated_at ? `最近整理：${workspace.summary_updated_at}` : '尚未整理' }} · {{ ({ local: '本地整理', ai: 'AI整理', manual: '手工编辑' } as Record<string,string>)[source] || '未记录来源' }}</span><button class="button ghost" type="button" :disabled="busy" @click="local">{{ tab === 'summary' ? '重新本地整理' : '本地生成草稿' }}</button><button class="button ghost" type="button" :disabled="busy || !workspace.ai_available" @click="prepare">{{ tab === 'summary' ? '使用当前AI整理' : '使用当前AI生成' }}</button></div>
      <p v-if="!workspace.ai_available" class="story-tool-note">AI 尚未配置，本地整理仍可使用。</p>
      <label class="field" v-if="tab === 'summary'"><span>整只宠物的故事摘要</span><textarea v-model="summary" rows="7" maxlength="12000" :disabled="busy" placeholder="先写下故事，或手动补充一段摘要" @input="source = 'manual'" /></label>
      <label class="field" v-else><span>聊天使用的角色提示词</span><textarea v-model="role" rows="7" maxlength="12000" :disabled="busy" placeholder="描述它怎样说话、怎样提起已记录的故事" /></label>
      <p class="story-tool-note">保存后，聊天会使用这里的摘要与角色。生成结果先进入候选，采用后仍需保存；取消会保留原内容。</p>
      <section v-if="activeCandidate" class="story-context-candidate"><strong>{{ tab === 'summary' ? '摘要候选' : '角色候选' }} · {{ activeCandidate.source === 'ai' ? 'AI整理' : '本地整理' }}</strong><textarea :value="activeCandidate.text" readonly rows="5" aria-label="候选正文" /><div><button class="button ghost" type="button" @click="dismissCandidate">舍弃候选</button><button class="button primary" type="button" @click="adopt">采用并填入草稿</button></div></section>
    </div>
    <p v-if="error" class="inline-alert" role="alert">{{ error }}<button v-if="!workspace" class="button ghost" type="button" @click="load">重新读取</button></p>
    <template #footer><span role="status">{{ busy ? '处理中…' : contentDirty ? '有未保存修改' : hasPendingCandidate ? '有未采用的候选，请先采用或舍弃' : '没有未保存修改' }}</span><div class="story-tool-footer"><button class="button ghost" type="button" :disabled="busy" @click="close">取消</button><button class="button primary" type="button" :disabled="busy || !contentDirty" @click="save">保存</button></div></template>
  </ModalDialog>
  <ConfirmDialog v-if="discard" title="放弃摘要修改？" description="当前摘要和角色提示词的修改尚未保存。" confirm-label="放弃并关闭" @cancel="discard = false" @confirm="emit('close')" />
  <ConfirmDialog v-if="preview" :title="confirmStep === 1 ? '核对发送范围' : '确认向当前AI发送故事文字？'" :description="`${petName}：${preview.scope} 共${preview.story_count}条、约${preview.character_count}字。服务：${preview.provider_name}，模型：${preview.model}。${confirmStep === 2 ? '发送后由当前服务处理，继续会发出真实请求。' : '此步骤只确认范围，尚未发送。'}`" :confirm-label="confirmStep === 1 ? '范围正确，继续' : '确认发送并整理'" :busy="busy" @cancel="cancelGeneration" @confirm="confirmGeneration" />
</template>
