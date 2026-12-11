<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { Download, ImagePlus, RefreshCw } from "@lucide/vue";
import ModalDialog from "../../components/ModalDialog.vue";
import AppSelect from "../../components/AppSelect.vue";
import { materialToolsApi, type MaterialCandidate, type MaterialContactSheet, type MaterialNormalization } from "../../api/materialTools";
import { useNativeImageDrop } from "../../composables/nativeImageDrop";
import { toUserFacingError } from "../../composables/userError";
import "./material-tools.css";

const props = defineProps<{ petId: string; actionId?: string; actionLabel?: string; initialPaths?: string[] }>();
const emit = defineEmits<{ close: []; changed: []; busyChanged: [busy: boolean] }>();
const candidate = ref<MaterialCandidate | null>(null);
const normalized = ref<MaterialNormalization | null>(null);
const sheet = ref<MaterialContactSheet | null>(null);
const rows = ref("1"), columns = ref("8"), removeCyan = ref("no"), reviewed = ref(false);
const pending = ref(false), error = ref(""), feedback = ref(""), tab = ref("compare");
const target = ref<HTMLElement | null>(null);
let alive = true;
const sheetOnly = computed(() => !props.actionId);
const request = computed(() => ({ pet_id: props.petId, kind: "action" as const, action_id: props.actionId, action_label: props.actionLabel }));
const choices = Array.from({length:8}, (_,i) => ({ id: String(i+1), label: String(i+1) }));
function setPending(value: boolean) { pending.value = value; emit("busyChanged", value); }
function fail(reason: unknown) { error.value = toUserFacingError(reason, "素材操作没有完成，请重新读取后重试。"); }
async function normalize() {
  if (!candidate.value || pending.value) return;
  setPending(true); error.value = ""; reviewed.value = false;
  try { const result = await materialToolsApi.normalize(candidate.value.ticket_id, Number(rows.value), Number(columns.value), removeCyan.value === "yes"); if(alive) normalized.value = result; }
  catch(reason) { normalized.value = null; fail(reason); }
  finally { if(alive) setPending(false); }
}
async function choose(paths?: string[]) {
  if(pending.value || sheetOnly.value) return;
  setPending(true); error.value=""; feedback.value="";
  try {
    const items = paths ? await materialToolsApi.prepare(request.value,paths) : await materialToolsApi.select(request.value);
    if (!alive) { if(items.length) void materialToolsApi.discard(items.map(x=>x.ticket_id)); return; }
    if (!items.length) return;
    if(candidate.value) await materialToolsApi.discard([candidate.value.ticket_id]);
    if(items.length > 1) await materialToolsApi.discard(items.slice(1).map(x=>x.ticket_id));
    candidate.value = items[0]; normalized.value=null; reviewed.value=false;
    columns.value=String(items[0].frames || 8); rows.value="1";
  } catch(reason) { fail(reason); }
  finally { if(alive) setPending(false); }
  if(alive && candidate.value) await normalize();
}
const { dragOver } = useNativeImageDrop({ target, enabled:()=>!pending.value && !sheetOnly.value, actionOnly:true, onDrop:choose, onError: message=>error.value=message });
async function commit() {
  if(!candidate.value || !normalized.value || !reviewed.value || pending.value) return;
  setPending(true); error.value="";
  try {
    const result=await materialToolsApi.commit([candidate.value.ticket_id],true);
    if(!alive) return;
    if(result.imported.length) { candidate.value=null; emit("changed"); emit("close"); }
    else { normalized.value=null; reviewed.value=false; error.value=(result.failures.map(x=>x.message).join("；") || "没有素材导入。") + " 请重新选择素材。"; }
  } catch(reason) { fail(reason); }
  finally { if(alive) setPending(false); }
}
async function loadSheet() {
  if(pending.value) return;
  setPending(true); error.value="";
  try { const result=await materialToolsApi.contactSheet(props.petId); if(alive) sheet.value=result; }
  catch(reason){fail(reason);}finally{if(alive)setPending(false);}
}
async function exportSheet() {
  if(pending.value) return;
  setPending(true); error.value="";
  try { const result=await materialToolsApi.exportContactSheet(props.petId); if(alive)feedback.value=result.saved?"联系表已导出为 PNG。":"未选择保存位置。"; }
  catch(reason){fail(reason);}finally{if(alive)setPending(false);}
}
onMounted(()=>{ if(sheetOnly.value) {tab.value="sheet";void loadSheet();} else if(props.initialPaths?.length) void choose(props.initialPaths); });
onBeforeUnmount(()=>{ alive=false; emit("busyChanged",false); if(candidate.value) void materialToolsApi.discard([candidate.value.ticket_id]).catch(()=>{}); });
</script>
<template>
  <ModalDialog class="material-dialog material-normalize" :title="sheetOnly ? '逐帧联系表' : '动作条导入检查'" :busy="pending" wide @close="emit('close')">
    <div ref="target" class="material-normalize-body" :class="{ 'material-drop-active': dragOver }">
      <p v-if="error" class="material-error" role="alert">{{ error }}</p><p v-if="feedback" class="material-note" role="status">{{ feedback }}</p>
      <div v-if="!sheetOnly" class="material-config">
        <div class="material-config-target" :title="`${actionLabel || actionId} · ${candidate?.frames || '待选择'} 帧`"><span>目标动作</span><strong>{{ actionLabel || actionId }}</strong><small v-if="candidate">{{ candidate.frames }} 帧</small></div>
        <label><span>网格行数</span><AppSelect variant="stitch" label="网格行数" v-model="rows" :disabled="pending || !candidate" :options="choices" @update:model-value="normalized=null; reviewed=false" /></label>
        <label><span>网格列数</span><AppSelect variant="stitch" label="网格列数" v-model="columns" :disabled="pending || !candidate" :options="choices" @update:model-value="normalized=null; reviewed=false" /></label>
        <label><span>色彩通道</span><AppSelect variant="stitch" label="色彩通道" v-model="removeCyan" :disabled="pending || !candidate" :options="[{id:'no',label:'保留透明背景'},{id:'yes',label:'去除纯青色背景'}]" @update:model-value="normalized=null; reviewed=false" /></label>
        <button class="pet-button" :disabled="pending" @click="choose()"><ImagePlus :size="16" />{{candidate?'重新选择':'选择动作条'}}</button><button class="pet-button" :disabled="pending || !candidate" @click="normalize"><RefreshCw :size="16" />重新预览</button>
        <p>仅支持 PNG / WebP，也可拖入此区域。转换仅处理候选副本，原图保留；照片和主形象不应用此动作分格。</p>
      </div>
      <nav class="material-view-tabs" aria-label="预览方式"><div><button v-if="!sheetOnly" class="pet-button" :class="{active:tab==='compare'}" @click="tab='compare'">处理前后</button><button class="pet-button" :class="{active:tab==='sheet'}" @click="tab='sheet'">逐帧联系表</button></div><button v-if="sheetOnly" class="pet-button" :disabled="pending || !sheet?.groups.length" @click="exportSheet"><Download :size="16" />导出 PNG</button></nav>
      <div v-if="candidate && tab==='compare'" class="material-compare"><section><h3>处理前 · {{ candidate.width }}×{{ candidate.height }}</h3><div class="material-checker"><img :src="candidate.preview_url" alt="导入前的动作原图" /></div></section><section><h3>标准化预览 · 每帧 192×208</h3><div class="material-checker"><img v-if="normalized" :src="normalized.candidate.preview_url" alt="标准化后的候选动作条" /><span v-else>修改网格后请重新预览</span></div></section></div>
      <template v-if="tab==='sheet'"><section v-if="normalized" class="material-frame-group"><h3>{{ actionLabel }} · {{ normalized.frames.length }} 帧</h3><div class="material-frames"><figure v-for="frame in normalized.frames" :key="frame.index"><figcaption>第 {{ frame.index+1 }} 帧</figcaption><img :src="frame.data_url" :alt="`第 ${frame.index+1} 帧`" /></figure></div></section><section v-for="group in sheet?.groups || []" :key="group.action_id" class="material-frame-group"><h3>{{group.label}} · {{group.frames.length}} 帧</h3><div class="material-frames"><figure v-for="frame in group.frames" :key="frame.index"><figcaption>第 {{frame.index+1}} 帧</figcaption><img :src="frame.data_url" :alt="`${group.label}第 ${frame.index+1} 帧`" /></figure></div></section></template>
      <p v-if="!candidate && !sheetOnly" class="material-empty">选择或拖入动作条，检查分格结果后再导入。</p><p v-if="sheetOnly && !pending && !sheet?.groups.length" class="material-empty">暂无可展示的动作帧。</p>
      <ul v-if="normalized?.warnings.length || sheet?.warnings.length" class="material-warnings"><li v-for="warning in normalized?.warnings || sheet?.warnings" :key="warning">{{warning}}</li></ul>
      <p class="material-note">每帧整理为 192×208；整组共用缩放和坐标平移，保留帧间位移与跳跃高度。尺寸检查不能代替美术验收。</p>
      <label v-if="normalized && !sheetOnly" class="material-review-check"><input v-model="reviewed" type="checkbox" :disabled="pending" /><span>已逐帧确认身份、体量、基线与动作连贯性，同意导入候选。</span></label>
    </div>
    <template #footer><span class="material-note">{{sheetOnly?'PNG 按上方动作顺序逐行排列，名称请参照页面。':'本次仅处理所选宠物；原文件保留。'}}</span><div><button class="pet-button" :disabled="pending" @click="emit('close')">{{sheetOnly?'关闭':'取消'}}</button><button v-if="!sheetOnly" class="pet-button primary" :disabled="pending || !normalized || !reviewed" @click="commit">{{pending?'处理中…':'确认导入并替换'}}</button></div></template>
  </ModalDialog>
</template>
