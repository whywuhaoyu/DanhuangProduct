<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from "vue";
import { ArrowRight, Check, ImagePlus, Info, Link2Off, LoaderCircle, RefreshCw, RotateCcw, Upload } from "@lucide/vue";
import PetCategoryFields from "./PetCategoryFields.vue";
import MaterialToolsDialog from "./MaterialToolsDialog.vue";
import PetMakerDialog from "./PetMakerDialog.vue";
import ActionImportDialog from "./ActionImportDialog.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import ModalDialog from "../../components/ModalDialog.vue";
import { runtimeApi } from "../../api/runtime";
import { materialsApi } from "../../api/materials";
import { toUserFacingError } from "../../composables/userError";
import type { CreatePetDraftInput, PetSetupStatus, PetSummary } from "../../types/runtime";
import { materialToolsApi, type MaterialCandidate } from "../../api/materialTools";
import type { GenerationIntent } from "../../api/generation";
import type { PetMakerGoal } from "../../api/petMaker";
import { basicActionsFor, basicMaterialActions, type MaterialAction } from "./materialPrompts";
import { useNativeImageDrop } from "../../composables/nativeImageDrop";
import type { MaterialTemplate } from "./materialPrompts";
import "./pet-setup.css";
import "./material-tools.css";

const props = defineProps<{ initialPetId?: string | null }>();
const emit = defineEmits<{ close: []; changed: []; selectedPetChanged: [pet: PetSummary | null]; dirtyChanged: [value: boolean]; busyChanged: [value: boolean]; generate: [petId: string, intent: GenerationIntent] }>();
const initialForm = (): CreatePetDraftInput => ({
  display_name: "", species: "", description: "",
  category_group: "real_animal", category: "canine", category_subtype: "small_dog", category_detail: "小型犬",
});
const form = reactive<CreatePetDraftInput>(initialForm());
const baseline = ref<CreatePetDraftInput>(initialForm());
const setup = ref<PetSetupStatus | null>(null);
const step = ref(1);
const pending = ref("");
const activity = ref<"" | "load" | "save" | "activate" | "refresh">("");
const loadError = ref("");
const error = ref("");
const feedback = ref("");
const needsRefresh = ref(false);
const closeRequested = ref(false);
const managingExisting = ref(false);
const referencePreviews = ref<Record<string, { url: string; failed: boolean }>>({});
const identityPreview = ref<{ url: string; failed: boolean }>({ url: "", failed: false });
const unlinkTarget = ref("");
const restoreTarget = ref("");
const materialError = ref("");
const candidates = ref<MaterialCandidate[]>([]);
const reviewed = ref(false);
const imageDrop = ref<HTMLElement|null>(null);
const referenceDrop = ref<HTMLElement|null>(null);
const toolsOpen = ref(false);
const toolsTemplate = ref<MaterialTemplate>("basic");
const identityUnlink = ref(false);
const contactOpen = ref(false);
const actionImport = ref<{id:string;label:string;paths?:string[]} | null>(null);
const draftUnlink = ref("");
const childBusy = ref(false);
const makerGoal = ref<PetMakerGoal|null>(null), makerDirty = ref(false), toolsDirty = ref(false);
watch(() => setup.value?.pet, pet => {if(!makerGoal.value&&!toolsOpen.value)emit("selectedPetChanged", pet ?? null);}, { immediate: true, flush: "sync" });
const dirty = computed(() => JSON.stringify(form) !== JSON.stringify(baseline.value) || candidates.value.length>0 || makerDirty.value || toolsDirty.value);
const busy = computed(() => Boolean(activity.value || pending.value));
const guardedBusy = computed(() => busy.value || childBusy.value || closeRequested.value || identityUnlink.value || Boolean(unlinkTarget.value || restoreTarget.value || draftUnlink.value));
const setupSteps = ["资料", "主形象", "参考图", "基础动作", "完成"] as const;
const basicActions = computed(() => basicActionsFor(setup.value?.pet || form));
const basicSummary = computed(() => basicActions.value.map(action => action.label).join("、"));
const actionProgress = computed(() => setup.value ? `${setup.value.basic_action_count}/${setup.value.required_basic_action_count}` : "0/5");
const title = computed(() => props.initialPetId ? managingExisting.value ? "管理素材" : "继续准备宠物" : "创建宠物");
const description = computed(() => setup.value ? `正在为${setup.value.pet.display_name}准备，已保存的资料和素材会保留` : "先给它一个名字，素材可以稍后补齐");
let requestVersion = 0;
let alive = true;
let referenceVersion = 0;
let identityVersion = 0;

function referenceName(path: string) {
  return path.split(/[\\/]/).pop() || "参考图";
}

function requestUnlink(path: string) {
  if (busy.value) return;
  unlinkTarget.value = path;
  restoreTarget.value = "";
  materialError.value = "";
}

function requestRestore(actionId: string) {
  if (busy.value) return;
  restoreTarget.value = actionId;
  unlinkTarget.value = "";
  materialError.value = "";
}

async function confirmMaterialChange(kind: "reference" | "action") {
  const petId = setup.value?.pet.id;
  const target = kind === "reference" ? unlinkTarget.value : restoreTarget.value;
  if (!petId || !target || busy.value) return;
  const version = requestVersion;
  pending.value = `${kind === "reference" ? "unlink" : "restore"}-${target}`;
  materialError.value = "";
  error.value = "";
  feedback.value = "";
  try {
    const result = kind === "reference"
      ? await materialsApi.unlinkReference(petId, target)
      : await materialsApi.revertBasicAction(petId, target);
    if (!alive || version !== requestVersion || setup.value?.pet.id !== petId) return;
    setup.value = result;
    unlinkTarget.value = "";
    restoreTarget.value = "";
    needsRefresh.value = false;
    feedback.value = kind === "reference" ? "已解除参考图引用，图片文件仍保留在本地。" : "已恢复原图集，覆盖素材仍保留在本地。";
    emit("changed");
  } catch (reason) {
    if (alive && version === requestVersion) materialError.value = toUserFacingError(reason, kind === "reference" ? "参考图引用没有更新，请重试。" : "原图集没有恢复，当前覆盖保持不变。");
  } finally {
    if (alive && version === requestVersion) pending.value = "";
  }
}

function applyProfile(pet: PetSummary) {
  Object.assign(form, {
    display_name: pet.display_name, species: pet.species, description: pet.description,
    category_group: pet.category_group || "other", category: pet.category || "custom",
    category_subtype: pet.category_subtype || "other", category_detail: pet.category_detail || "未知/自定义",
  });
  baseline.value = { ...form };
}

async function loadSetup(petId: string) {
  const version = ++requestVersion;
  activity.value = "load";
  loadError.value = "";
  error.value = "";
  try {
    const result = await runtimeApi.getPetSetupStatus(petId);
    if (!alive || version !== requestVersion) return;
    setup.value = result;
    applyProfile(result.pet);
    managingExisting.value = result.pet.status === "ready";
    step.value = managingExisting.value ? 2 : result.ready_for_activation ? 5 : result.has_identity ? 3 : 2;
  } catch (reason) {
    if (alive && version === requestVersion) loadError.value = toUserFacingError(reason, "无法读取这个宠物，请重试。");
  } finally {
    if (alive && version === requestVersion) activity.value = "";
  }
}

async function createDraft() {
  if (busy.value || !form.display_name.trim() || loadError.value) return;
  activity.value = "save";
  error.value = "";
  feedback.value = "";
  const submitted = { ...form };
  let saved = false;
  try {
    if (setup.value) {
      const pet = await runtimeApi.updatePetProfile({ pet_id: setup.value.pet.id, ...submitted });
      if (!alive) return;
      setup.value = { ...setup.value, pet };
      applyProfile(pet);
      saved = true;
      setup.value = await runtimeApi.getPetSetupStatus(pet.id);
      feedback.value = "资料已保存。";
    } else {
      setup.value = await runtimeApi.createPetDraft(submitted);
      if (!alive) return;
      applyProfile(setup.value.pet);
      saved = true;
      feedback.value = "草稿已保存，接下来添加主形象。";
    }
    if (alive) { step.value = 2; needsRefresh.value = false; }
  } catch (reason) {
    if (alive) {
      error.value = toUserFacingError(reason, saved ? "资料已保存，但准备状态没有刷新，请重新读取。" : "资料没有保存成功，请重试。");
      if (saved) { needsRefresh.value = true; feedback.value = "资料已保存，准备状态需要重新读取。"; }
    }
  } finally {
    if (alive) { activity.value = ""; if (saved) emit("changed"); }
  }
}


async function activateAndClose() {
  if (!setup.value?.ready_for_activation || busy.value || needsRefresh.value) return;
  activity.value = "activate";
  error.value = "";
  try {
    await runtimeApi.switchPet(setup.value.pet.id);
    if (alive) { emit("changed"); emit("close"); }
  } catch (reason) {
    if (alive) error.value = toUserFacingError(reason, "宠物已经准备好，但切换没有完成，请重试。");
  } finally { if (alive) activity.value = ""; }
}

async function refreshStatus() {
  if (!setup.value || busy.value) return;
  activity.value = "refresh";
  try {
    const result = await runtimeApi.getPetSetupStatus(setup.value.pet.id);
    if (!alive) return;
    setup.value = result;
    needsRefresh.value = false;
    error.value = "";
    feedback.value = "已重新读取保存状态。";
    emit("changed");
  } catch (reason) {
    if (alive) error.value = toUserFacingError(reason, "保存状态暂时无法读取，请稍后重试。");
  } finally { if (alive) activity.value = ""; }
}

async function chooseImages(kind: "identity" | "reference", paths?: string[]) {
  if (!setup.value || busy.value) return;
  pending.value = kind; error.value = ""; feedback.value = "";
  try {
    const request = { pet_id: setup.value.pet.id, kind };
    const selected = paths ? await materialToolsApi.prepare(request, paths) : await materialToolsApi.select(request);
    if (!alive) { if(selected.length) void materialToolsApi.discard(selected.map(item=>item.ticket_id)); return; }
    if (!selected.length) return;
    if (kind === "identity") {
      const old = candidates.value.filter(item=>item.kind==='identity');
      if(old.length) await materialToolsApi.discard(old.map(item=>item.ticket_id));
      candidates.value = candidates.value.filter(item=>item.kind!=='identity');
    }
    candidates.value.push(...selected); reviewed.value = false;
    feedback.value = "已加入待选清单，请检查后确认导入。";
  } catch(reason) { if(alive) error.value=toUserFacingError(reason,"文件没有加入待选清单，请重试。"); }
  finally { if(alive) pending.value=""; }
}
function importIdentity() { void chooseImages("identity"); }
function importReferences() { void chooseImages("reference"); }
function importAction(action: MaterialAction, paths?: string[]) { actionImport.value={id:action.id,label:action.label,paths}; }
const identityDrag = useNativeImageDrop({target:imageDrop,enabled:()=>step.value===2&&!guardedBusy.value&&!toolsOpen.value&&!actionImport.value,onDrop:paths=>chooseImages('identity',paths),onError:message=>error.value=message});
const referenceDrag = useNativeImageDrop({target:referenceDrop,enabled:()=>step.value===3&&!guardedBusy.value&&!toolsOpen.value&&!actionImport.value,onDrop:paths=>chooseImages('reference',paths),onError:message=>error.value=message});
const actionDropTargets = basicMaterialActions.map(()=>ref<HTMLElement|null>(null));
const actionDrag = basicMaterialActions.map((_,index)=>useNativeImageDrop({target:actionDropTargets[index],actionOnly:true,enabled:()=>step.value===4&&!guardedBusy.value&&!actionImport.value&&!contactOpen.value&&!toolsOpen.value&&!makerGoal.value,onDrop:paths=>{importAction(basicActions.value[index],paths);},onError:message=>error.value=message}));
function stepComplete(index:number) {
  return index===0 ? Boolean(setup.value) : index===1 ? Boolean(setup.value?.has_identity) : index===2 ? Boolean(setup.value?.reference_count) : index===3 ? setup.value?.basic_action_count===5 : Boolean(setup.value?.ready_for_activation);
}
async function removeCandidate(item:MaterialCandidate) {
  if(busy.value)return;pending.value='remove-candidate';
  try{await materialToolsApi.discard([item.ticket_id]); candidates.value=candidates.value.filter(c=>c.ticket_id!==item.ticket_id); reviewed.value=false;}
  catch(reason){error.value=toUserFacingError(reason,'待选项未移除，请重试。');}finally{if(alive)pending.value='';}
}
async function commitCandidates() {
  if(busy.value||!reviewed.value||!candidates.value.length||!setup.value)return;
  pending.value='commit';error.value='';feedback.value='';
  try {
    const result=await materialToolsApi.commit(candidates.value.map(item=>item.ticket_id),true);
    if(!alive)return;
    candidates.value=[];reviewed.value=false;
    if(result.failures.length){error.value=result.failures.map(item=>item.message).join('；');await materialToolsApi.discard(result.failures.map(item=>item.ticket_id));}
    feedback.value=`已保存 ${result.imported.length} 项素材${result.failures.length?'；未成功项请重新选择。':'。'}`;
    if(result.imported.length)emit('changed');
    setup.value=await runtimeApi.getPetSetupStatus(setup.value.pet.id);needsRefresh.value=false;
  } catch(reason) {error.value=toUserFacingError(reason,'素材未全部导入，请重新读取状态。');needsRefresh.value=true;}
  finally{if(alive)pending.value='';}
}
async function childChanged() {
  if(!setup.value)return;emit('changed');
  try{setup.value=await runtimeApi.getPetSetupStatus(setup.value.pet.id);needsRefresh.value=false;if(makerGoal.value&&setup.value.ready_for_activation)step.value=5;}
  catch(reason){error.value=toUserFacingError(reason,'素材已变更，请重新读取状态。');needsRefresh.value=true;}
}
function openMaker(goal:PetMakerGoal){if(!setup.value||guardedBusy.value||dirty.value)return;makerGoal.value=goal;}
async function unlinkDraftAction() {
  if(!setup.value||!draftUnlink.value||busy.value)return;pending.value='unlink-draft';materialError.value='';
  try{setup.value=await materialToolsApi.unlinkDraftAction(setup.value.pet.id,draftUnlink.value);draftUnlink.value='';emit('changed');feedback.value='已解除草稿动作引用，文件仍保留本地。';}
  catch(reason){materialError.value=toUserFacingError(reason,'草稿动作引用未解除，请重试。');}finally{if(alive)pending.value='';}
}
function generateFromTools(intent:GenerationIntent) { if(setup.value){toolsOpen.value=false;emit('generate',setup.value.pet.id,intent);} }
function openPrompts(template:MaterialTemplate) { toolsTemplate.value=template;toolsOpen.value=true; }
async function unlinkIdentity() {
  if(!setup.value||busy.value)return;pending.value='unlink-identity';materialError.value='';
  try{setup.value=await materialToolsApi.unlinkIdentity(setup.value.pet.id);identityUnlink.value=false;emit('changed');feedback.value='已解除主形象引用，原文件保留。已就绪宠物继续使用自己的原图集。';}
  catch(reason){materialError.value=toUserFacingError(reason,'主形象引用未解除，请重试。');}finally{if(alive)pending.value='';}
}
function changeStep(next: number) {
  if (busy.value) return;
  if (next > 1 && !setup.value) return;
  if (candidates.value.length) { error.value = "请先确认导入或移除待选素材，再切换步骤。"; return; }
  error.value = "";
  feedback.value = "";
  unlinkTarget.value = "";
  restoreTarget.value = "";
  materialError.value = "";
  step.value = next;
}
function close() {
  if (guardedBusy.value) return;
  if (dirty.value) { closeRequested.value = true; return; }
  emit("close");
}
function discardAndClose() {
  Object.assign(form, baseline.value);
  closeRequested.value = false;
  emit("close");
}

watch(() => props.initialPetId, petId => {
  requestVersion++;
  setup.value = null;
  Object.assign(form, initialForm());
  baseline.value = { ...form };
  loadError.value = "";
  error.value = "";
  feedback.value = "";
  needsRefresh.value = false;
  managingExisting.value = false;
  unlinkTarget.value = "";
  restoreTarget.value = "";
  materialError.value = "";
  pending.value = "";
  makerGoal.value = null;makerDirty.value = false;toolsDirty.value = false;
  step.value = 1;
  if (petId) void loadSetup(petId);
}, { immediate: true });
watch(() => setup.value?.reference_images, async paths => {
  const version = ++referenceVersion;
  referencePreviews.value = {};
  await Promise.all((paths ?? []).map(async path => {
    try {
      const asset = await runtimeApi.getRuntimeAsset(path);
      if (alive && version === referenceVersion) referencePreviews.value[path] = { url: asset.data_url, failed: false };
    } catch {
      if (alive && version === referenceVersion) referencePreviews.value[path] = { url: "", failed: true };
    }
  }));
}, { immediate: true });
watch(() => setup.value?.pet, async pet => {
  const version = ++identityVersion;
  identityPreview.value = { url: "", failed: false };
  // 主形象覆盖时文件名不变，以新读取的资料触发刷新。
  const path = pet?.identity_asset;
  if (!path) return;
  try {
    const asset = await runtimeApi.getRuntimeAsset(path);
    if (alive && version === identityVersion) identityPreview.value = { url: asset.data_url, failed: false };
  } catch {
    if (alive && version === identityVersion) identityPreview.value = { url: "", failed: true };
  }
}, { immediate: true });
watch(dirty, value => emit("dirtyChanged", value), { immediate: true, flush: "sync" });
watch(guardedBusy, value => emit("busyChanged", value), { immediate: true, flush: "sync" });
onBeforeUnmount(() => { alive = false; requestVersion++; referenceVersion++; identityVersion++; if(candidates.value.length) void materialToolsApi.discard(candidates.value.map(item=>item.ticket_id)).catch(()=>{}); emit("dirtyChanged", false); emit("busyChanged", false); });
</script>

<template>
  <div class="pet-setup-scope">
    <ModalDialog class="pet-setup-modal" :inert="closeRequested || Boolean(unlinkTarget || restoreTarget || draftUnlink || identityUnlink || toolsOpen || actionImport || contactOpen || makerGoal)" :title="title" :description="description" :busy="guardedBusy" @close="close">
      <ol class="pet-setup-steps" aria-label="创建步骤">
        <li v-for="(item, index) in setupSteps" :key="item" :class="{ active: step === index + 1, complete: stepComplete(index) }" :aria-current="step === index + 1 ? 'step' : undefined">
          <button type="button" :disabled="busy || (!setup&&index>0)" @click="changeStep(index+1)"><i><Check v-if="stepComplete(index)&&step!==index+1" :size="14" /><template v-else>{{ index + 1 }}</template></i><span>{{ item }}</span></button>
        </li>
      </ol>
      <div class="pet-setup-content">
        <div v-if="activity === 'load'" class="pet-setup-state" role="status"><LoaderCircle class="spinning" :size="22" /><strong>正在读取宠物资料</strong><p>读取完成后会回到准备进度。</p></div>
        <div v-else-if="loadError" class="pet-setup-state" role="alert"><Info :size="24" /><strong>宠物资料暂时无法读取</strong><p>{{ loadError }}</p><button class="pet-setup-button" type="button" @click="initialPetId && loadSetup(initialPetId)"><RefreshCw :size="16" />重新读取</button></div>
        <template v-else>
          <div v-if="error || feedback" class="pet-setup-feedback" :class="{ error }" :role="error ? 'alert' : 'status'"><p v-if="error">{{ error }}</p><p v-if="feedback">{{ feedback }}</p><button v-if="needsRefresh" class="pet-setup-button" type="button" :disabled="busy" @click="refreshStatus"><RefreshCw :size="14" />重新读取状态</button></div>
          <form v-if="step === 1" id="pet-setup-profile" class="pet-setup-form" @submit.prevent="createDraft">
            <fieldset :disabled="busy">
              <div class="pet-setup-fields">
                <label class="pet-setup-field"><span>名字 <b aria-hidden="true">*</b></span><input v-model="form.display_name" maxlength="32" required autocomplete="off" placeholder="例如：团团、蛋黄" /></label>
                <label class="pet-setup-field"><span>种类 <small>选填</small></span><input v-model="form.species" maxlength="40" placeholder="例如：小狗、小猫、小鸟" /></label>
              </div>
              <PetCategoryFields :model="form" :disabled="busy" @change="Object.assign(form,$event)" />
              <label class="pet-setup-field"><span>个性介绍 <small>选填</small></span><textarea v-model="form.description" rows="3" maxlength="500" placeholder="写一点它的习惯或性格，例如：性格温和安静，喜欢在桌角晒太阳打瞌睡。" /></label>
              <p class="pet-setup-note"><Info :size="16" /><span>先保存草稿，主形象和动作可以稍后补齐。准备完成后，由你选择是否开始陪伴。</span></p>
            </fieldset>
          </form>
          <section v-else-if="step === 2 && setup" ref="imageDrop" class="pet-setup-stage" :class="{'material-drop-active':identityDrag.dragOver.value}">
            <header><h3>准备主形象</h3><p>选择一张清晰的图片，作为这只宠物的主形象。</p></header>
            <div class="pet-setup-identity-preview" aria-label="已保存的主形象"><img v-if="identityPreview.url" :src="identityPreview.url" :alt="setup.pet.display_name + '的主形象'" /><span v-else-if="identityPreview.failed || (setup.has_identity && !setup.pet.identity_asset)" role="status">预览暂时无法读取，已保存的图片仍保留。</span><span v-else-if="setup.has_identity" role="status">正在读取已保存的主形象…</span><span v-else><ImagePlus :size="28" />选择本地图片后在这里预览</span></div>
            <div class="pet-setup-material-row"><span class="pet-setup-material-icon"><ImagePlus :size="24" /></span><div><strong>{{ setup.has_identity ? "主形象已保存" : "还没有主形象" }}</strong><p>{{ setup.has_identity ? "可以继续，也可以选择另一张图片" : "支持 PNG、WebP、JPG 或 JPEG，最大 15 MB" }}</p></div><button class="pet-setup-button" :class="{ primary: !setup.has_identity }" type="button" :disabled="busy" @click="importIdentity"><LoaderCircle v-if="pending === 'identity'" class="spinning" :size="16" /><Upload v-else :size="16" />{{ pending === "identity" ? "导入中…" : setup.has_identity ? "替换主形象" : "选择图片" }}</button></div>
            <p class="pet-setup-caption">支持拖入图片。主图可稍后补充；可以先继续保存参考照片，独立主图不会替代完整动作图集。</p>
            <div class="pet-setup-material-tools"><button class="pet-setup-button" :disabled="busy||dirty" @click="openMaker('identity')">AI制作主形象</button><button class="pet-setup-button" :disabled="busy||dirty" @click="openPrompts('identity')">制作主形象提示词</button><button class="pet-setup-button" :disabled="busy||!setup.has_identity" @click="identityUnlink=true;materialError=''">解除主形象引用</button></div>
          </section>
          <section v-else-if="step === 3 && setup" ref="referenceDrop" class="pet-setup-stage" :class="{'material-drop-active':referenceDrag.dragOver.value}">
            <header><h3>添加参考图 <small>选填</small></h3><p>可以先拖入真实照片保存草稿，主形象与动作稍后补齐。</p></header>
            <div class="pet-setup-material-row"><span class="pet-setup-material-icon"><ImagePlus :size="24" /></span><div><strong>{{ setup.reference_count ? `已保存 ${setup.reference_count} 张参考图` : "还没有参考图" }}</strong><p>支持一次选择多张，每张最大 15 MB</p></div><button class="pet-setup-button" type="button" :disabled="busy" @click="importReferences"><LoaderCircle v-if="pending === 'reference'" class="spinning" :size="16" /><ImagePlus v-else :size="16" />{{ pending === "reference" ? "导入中…" : "添加参考图" }}</button></div>
            <ul v-if="setup.reference_images?.length" class="pet-reference-list" aria-label="已保存的参考图">
              <li v-for="path in setup.reference_images" :key="path">
                <div class="pet-reference-preview"><img v-if="referencePreviews[path]?.url" :src="referencePreviews[path].url" :alt="referenceName(path)" /><ImagePlus v-else-if="referencePreviews[path]?.failed" :size="20" /><LoaderCircle v-else class="spinning" :size="18" /></div>
                <div class="pet-reference-name"><strong>{{ referenceName(path) }}</strong><span>{{ referencePreviews[path]?.failed ? "缩略图无法读取，仍可解除引用" : "仅用于参考，保存在本地" }}</span></div>
                <button class="pet-setup-button" type="button" :disabled="busy" @click="requestUnlink(path)"><Link2Off :size="14" />解除引用</button>
              </li>
            </ul>
            <p class="pet-setup-caption">参考图不会替换主形象，也不影响宠物是否可以开始陪伴。</p>
          </section>
          <section v-else-if="step === 4 && setup" class="pet-setup-stage">
            <header class="pet-setup-action-heading"><div><h3>准备基础动作</h3><p>选择横向动作条，单帧 192×208 像素。</p></div><span>{{ actionProgress }} 已就绪</span></header>
            <ul class="pet-setup-action-list"><li v-for="(action,index) in basicActions" :key="action.id" :ref="el=>{actionDropTargets[index].value=el as HTMLElement|null}" :class="{'material-drop-active':actionDrag[index].dragOver.value}"><span class="pet-setup-action-state" :class="{ ready: setup.completed_basic_actions.includes(action.id) }"><Check v-if="setup.completed_basic_actions.includes(action.id)" :size="16" /><Upload v-else :size="16" /></span><div class="pet-setup-action-copy"><strong>{{ action.label }}</strong><span>{{ action.frames }} 帧 · {{ setup.completed_basic_actions.includes(action.id) ? "已就绪" : "待导入" }}</span></div><div class="pet-setup-action-controls"><button class="pet-setup-button" type="button" :disabled="busy" @click="importAction(action)"><LoaderCircle v-if="pending === `action-${action.id}`" class="spinning" :size="16" />{{ pending === `action-${action.id}` ? "导入中…" : setup.completed_basic_actions.includes(action.id) ? "替换动作" : "选择动作条" }}</button><button v-if="setup.pet.status=== 'draft' &amp;&amp; setup.completed_basic_actions.includes(action.id)" class="pet-setup-button" :disabled="busy" @click="draftUnlink=action.id;materialError=''">解除引用</button><button v-if="setup.revertible_basic_actions?.includes(action.id)" class="pet-setup-button" type="button" :disabled="busy" @click="requestRestore(action.id)"><RotateCcw :size="14" />恢复原图集</button></div></li></ul>
            <p class="pet-setup-caption">仅支持 PNG 或 WebP。可拖入对应动作卡，分格预览并人工确认后才导入。</p><div class="pet-setup-material-tools"><button class="pet-setup-button" :disabled="busy" @click="contactOpen=true">查看逐帧联系表</button><button class="pet-setup-button" :disabled="busy||dirty||setup.basic_action_count===5" @click="openMaker('basic_pack')">AI一键补齐</button><button class="pet-setup-button" :disabled="busy||dirty" @click="openPrompts('basic')">制作动作提示词</button></div>
          </section>
          <section v-else-if="setup" class="pet-setup-stage pet-setup-complete">
            <header><h3>素材核验与启用条件</h3><p>{{setup.pet.display_name}} · {{ setup.qa_status }}</p></header>
            <div class="pet-setup-summary-rule"><strong>5 条基础动作齐全并合成可播放图集后可以开始陪伴；独立主形象可稍后补充。</strong><p>已就绪宠物没有主图时，沿用这只宠物原图集的待机帧。</p></div>
            <div class="pet-setup-summary-cards"><section :class="{ready:setup.has_identity}"><header><h4>主像素形象</h4><span>{{setup.has_identity?'已保存':'待补充'}}</span></header><p>{{setup.has_identity?'已登记主形象，供档案展示与生成参考。':'尚未配置独立主图，不阻止已就绪图集播放，可以稍后补充。'}}</p></section><section :class="{ready:setup.ready_for_activation}"><header><h4>基础动作条</h4><span>{{actionProgress}} 项就绪</span></header><p>{{setup.ready_for_activation?'五条基础动作和图集已通过可播放检查。':'补齐'+basicSummary+'后，继续检查图集状态。'}}</p></section><section :class="{ready:setup.reference_count>0}"><header><h4>生活参考照片</h4><span>{{setup.reference_count}} 张已保存</span></header><p>参考照片仅保存在本机。对外生成时仍需确认上传。</p></section></div>
            <div class="pet-setup-summary-next"><p>{{setup.ready_for_activation?'素材已经就绪，可以选择开始陪伴。':'可先保存草稿，稍后补齐素材。'}}</p><div class="pet-setup-material-tools"><button class="pet-setup-button" :disabled="busy" @click="contactOpen=true">查看逐帧联系表</button><button class="pet-setup-button" :disabled="busy||dirty" @click="openPrompts('guide')">制作教学</button></div></div>
          </section>
        </template>
        <section v-if="candidates.length" class="material-panel pet-setup-candidates"><header><h3>本次待导入 {{candidates.length}} 项</h3><button class="pet-setup-button" :disabled="busy||!reviewed" @click="commitCandidates">确认导入</button></header><ul class="material-image-list"><li v-for="item in candidates" :key="item.ticket_id"><div class="material-thumbnail material-checker"><img :src="item.preview_url" alt="待选素材预览" /></div><div><strong>{{item.file_name}}</strong><small>{{item.kind==='identity'?'主形象':'参考照片'}} · {{item.width}}×{{item.height}}</small><p v-for="warning in item.warnings" :key="warning">{{warning}}</p></div><button class="pet-setup-button" :disabled="busy" @click="removeCandidate(item)">移除待选</button></li></ul><label class="material-review-check"><input v-model="reviewed" type="checkbox" :disabled="busy" /><span>已检查候选素材，同意导入，原文件保留。</span></label></section>
      </div>
      <template #footer>
        <button class="pet-setup-button" type="button" :disabled="busy" @click="step > 1 && !loadError ? changeStep(step - 1) : close()">{{ step > 1 && !loadError ? "上一步" : "取消" }}</button>
        <div class="pet-setup-footer-actions"><button v-if="setup&&step>1&&step<5" class="pet-setup-button" :disabled="busy" @click="close">{{managingExisting?'保存并关闭':'保存为待补草稿'}}</button><span class="pet-setup-step-count">第 {{ step }} / 5 步</span>
          <template v-if="!loadError && activity !== 'load'">
            <button v-if="step === 1" class="pet-setup-button primary" type="submit" form="pet-setup-profile" :disabled="busy || !form.display_name.trim()">{{ activity === "save" ? "保存中…" : setup ? "保存并继续" : "创建并继续" }}<ArrowRight :size="16" /></button>
            <button v-else-if="step === 2" class="pet-setup-button primary" type="button" :disabled="busy || needsRefresh" @click="changeStep(3)">{{setup?.has_identity?'继续':'先添加参考照片'}}<ArrowRight :size="16" /></button>
            <button v-else-if="step === 3" class="pet-setup-button primary" type="button" :disabled="busy || needsRefresh" @click="changeStep(4)">继续<ArrowRight :size="16" /></button>
            <button v-else-if="step === 4" class="pet-setup-button primary" type="button" :disabled="busy || needsRefresh" @click="changeStep(5)">检查完成<ArrowRight :size="16" /></button>
            <template v-else><button class="pet-setup-button" type="button" :disabled="busy" @click="close">{{ managingExisting ? "完成" : "稍后切换" }}</button><button class="pet-setup-button primary" type="button" :disabled="busy || needsRefresh || !setup?.ready_for_activation" @click="activateAndClose">{{ activity === "activate" ? "切换中…" : "开始陪伴" }}</button></template>
          </template>
        </div>
      </template>
    </ModalDialog>
    <ConfirmDialog v-if="unlinkTarget" title="解除这张参考图的引用？" :description="`从当前宠物的参考图列表中移除“${referenceName(unlinkTarget)}”。`" confirm-label="解除引用" :busy="busy" @cancel="unlinkTarget = ''" @confirm="confirmMaterialChange('reference')"><p class="pet-setup-confirm-note">图片文件仍保留在本地，其他宠物的参考图不受影响。</p><p v-if="materialError" class="pet-material-error" role="alert">{{ materialError }}</p></ConfirmDialog>
    <ConfirmDialog v-if="restoreTarget" title="恢复原图集中的动作？" :description="`将“${basicActions.find(action => action.id === restoreTarget)?.label || '这个动作'}”恢复为原图集中的动作帧。`" confirm-label="恢复原图集" :busy="busy" @cancel="restoreTarget = ''" @confirm="confirmMaterialChange('action')"><p class="pet-setup-confirm-note">当前覆盖素材仍保留在本地，动作支持和右键菜单设置保持不变。</p><p v-if="materialError" class="pet-material-error" role="alert">{{ materialError }}</p></ConfirmDialog>
    <ConfirmDialog v-if="closeRequested" title="放弃未保存的资料？" description="本次输入还没有保存。已保存的宠物草稿和素材会继续保留。" confirm-label="放弃并关闭" @cancel="closeRequested = false" @confirm="discardAndClose" />
    <ConfirmDialog v-if="draftUnlink" title="解除草稿动作引用？" :description="`将解除“${basicActions.find(item=>item.id===draftUnlink)?.label}”的草稿引用，文件仍保留；重新导入后才计为已就绪。`" confirm-label="解除引用" :busy="busy" @cancel="draftUnlink=''" @confirm="unlinkDraftAction"><p v-if="materialError" class="pet-material-error">{{materialError}}</p></ConfirmDialog>
    <ConfirmDialog v-if="identityUnlink" title="解除主形象引用？" :description="`解除“${setup?.pet.display_name}”的主形象引用。图片文件仍保留本地，可重新导入。`" confirm-label="解除引用" :busy="busy" @cancel="identityUnlink=false" @confirm="unlinkIdentity"><p v-if="materialError" class="pet-material-error">{{materialError}}</p></ConfirmDialog>
    <MaterialToolsDialog v-if="toolsOpen&&setup" :pet="setup.pet" initial-tab="prompts" :initial-template="toolsTemplate" @close="toolsOpen=false;toolsDirty=false;emit('selectedPetChanged',setup.pet)" @changed="childChanged" @generate="generateFromTools" @busy-changed="childBusy=$event" @dirty-changed="toolsDirty=$event" @selected-pet-changed="emit('selectedPetChanged',$event)" />
    <ActionImportDialog v-if="(actionImport||contactOpen)&&setup" :pet-id="setup.pet.id" :action-id="actionImport?.id" :action-label="actionImport?.label" :initial-paths="actionImport?.paths" @close="actionImport=null;contactOpen=false" @changed="childChanged" @busy-changed="childBusy=$event" />
    <PetMakerDialog v-if="makerGoal&&setup" :pet="setup.pet" :initial-goal="makerGoal" :initial-description="makerGoal==='identity'?'按当前形态制作主像素形象，保留角色的体态、配色和外观特征。':'按当前形态补齐未完成的基础动作，保持同一个主形象，动作自然连贯。'" auto-start @close="makerGoal=null;makerDirty=false;emit('selectedPetChanged',setup.pet)" @changed="childChanged" @busy-changed="childBusy=$event" @dirty-changed="makerDirty=$event" @selected-pet-changed="emit('selectedPetChanged',$event)" />
  </div>
</template>
