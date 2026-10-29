<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from "vue";
import { ArrowRight, Check, ImagePlus, Info, Link2Off, LoaderCircle, RefreshCw, RotateCcw, Upload } from "@lucide/vue";
import AppSelect from "../../components/AppSelect.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import ModalDialog from "../../components/ModalDialog.vue";
import { runtimeApi } from "../../api/runtime";
import { materialsApi } from "../../api/materials";
import { toUserFacingError } from "../../composables/userError";
import type { AssetImportRequest, CreatePetDraftInput, PetSetupStatus, PetSummary } from "../../types/runtime";
import { categorySubtypes, categoryTypes, petCategoryGroups } from "./petCategories";
import "./pet-setup.css";

const props = defineProps<{ initialPetId?: string | null }>();
const emit = defineEmits<{ close: []; changed: []; dirtyChanged: [value: boolean]; busyChanged: [value: boolean] }>();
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
const unlinkTarget = ref("");
const restoreTarget = ref("");
const materialError = ref("");
const dirty = computed(() => JSON.stringify(form) !== JSON.stringify(baseline.value));
const busy = computed(() => Boolean(activity.value || pending.value));
const guardedBusy = computed(() => busy.value || closeRequested.value || Boolean(unlinkTarget.value || restoreTarget.value));
const setupSteps = ["资料", "主形象", "参考图", "基础动作", "完成"] as const;
const basicActions = [
  { id: "idle", label: "待机", frames: "6 帧" },
  { id: "running-right", label: "向右跑", frames: "8 帧" },
  { id: "running-left", label: "向左跑", frames: "8 帧" },
  { id: "waving", label: "挥爪", frames: "4 帧" },
  { id: "jumping", label: "跳一下", frames: "5 帧" },
] as const;
const actionProgress = computed(() => setup.value ? `${setup.value.basic_action_count}/${setup.value.required_basic_action_count}` : "0/5");
const typeOptions = computed(() => {
  const options = categoryTypes(form.category_group);
  return options.some(item => item.id === form.category) ? options : [{ id: form.category, label: form.species || "已保存的类别" }, ...options];
});
const subtypeOptions = computed(() => {
  const options = categorySubtypes(form.category);
  return options.some(item => item.id === form.category_subtype) ? options : [{ id: form.category_subtype, label: form.category_detail || "已保存的细分" }, ...options];
});
const title = computed(() => props.initialPetId ? managingExisting.value ? "管理素材" : "继续准备宠物" : "创建宠物");
const description = computed(() => setup.value ? `正在为${setup.value.pet.display_name}准备，已保存的资料和素材会保留` : "先给它一个名字，素材可以稍后补齐");
let requestVersion = 0;
let alive = true;
let referenceVersion = 0;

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

function changeGroup(value: string) {
  form.category_group = value;
  changeCategory(categoryTypes(value)[0]?.id ?? "custom");
}
function changeCategory(value: string) {
  form.category = value;
  const first = categorySubtypes(value)[0];
  form.category_subtype = first?.id ?? "other";
  form.category_detail = first?.label ?? "未知/自定义";
}
function changeSubtype(value: string) {
  form.category_subtype = value;
  form.category_detail = subtypeOptions.value.find(item => item.id === value)?.label ?? "未知/自定义";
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

async function importAsset(request: AssetImportRequest, key: string) {
  if (!setup.value || busy.value) return;
  pending.value = key;
  error.value = "";
  feedback.value = "";
  let imported = false;
  try {
    const assets = await runtimeApi.pickAndImportAssets(request);
    if (!alive) return;
    imported = assets.length > 0;
    const result = await runtimeApi.getPetSetupStatus(request.pet_id);
    if (!alive) return;
    setup.value = result;
    needsRefresh.value = false;
    feedback.value = imported
      ? `素材已保存。${assets.flatMap(asset => asset.warnings).filter((warning, index, all) => all.indexOf(warning) === index).join(" ")}`
      : "未选择文件，已保存的素材保持不变。";
    if (result.ready_for_activation && !managingExisting.value) step.value = 5;
    emit("changed");
  } catch (reason) {
    if (!alive) return;
    error.value = toUserFacingError(reason, imported ? "素材已导入，但准备状态没有刷新。" : "导入没有全部完成，请检查文件后重试。");
    // 多文件导入可能部分成功，错误后重新读取已保存状态，不承诺回滚。
    try {
      const result = await runtimeApi.getPetSetupStatus(request.pet_id);
      if (!alive) return;
      setup.value = result;
      needsRefresh.value = false;
      feedback.value = "已重新读取当前状态，导入成功的素材会保留。";
      emit("changed");
    } catch {
      if (alive) { needsRefresh.value = true; feedback.value = "当前保存状态还未确认，请重新读取。"; }
    }
  } finally { if (alive) pending.value = ""; }
}

function importIdentity() {
  if (setup.value) void importAsset({ pet_id: setup.value.pet.id, kind: "identity" }, "identity");
}
function importReferences() {
  if (setup.value) void importAsset({ pet_id: setup.value.pet.id, kind: "reference" }, "reference");
}
function importAction(action: (typeof basicActions)[number]) {
  if (setup.value) void importAsset({ pet_id: setup.value.pet.id, kind: "action", action_id: action.id, action_label: action.label }, `action-${action.id}`);
}
function changeStep(next: number) {
  if (busy.value) return;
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
watch(dirty, value => emit("dirtyChanged", value), { immediate: true, flush: "sync" });
watch(guardedBusy, value => emit("busyChanged", value), { immediate: true, flush: "sync" });
onBeforeUnmount(() => { alive = false; requestVersion++; referenceVersion++; emit("dirtyChanged", false); emit("busyChanged", false); });
</script>

<template>
  <div class="pet-setup-scope">
    <ModalDialog class="pet-setup-modal" :inert="closeRequested || Boolean(unlinkTarget || restoreTarget)" :title="title" :description="description" :busy="guardedBusy" @close="close">
      <ol class="pet-setup-steps" aria-label="创建步骤">
        <li v-for="(item, index) in setupSteps" :key="item" :class="{ active: step === index + 1, complete: step > index + 1 }" :aria-current="step === index + 1 ? 'step' : undefined">
          <i><Check v-if="step > index + 1" :size="14" /><template v-else>{{ index + 1 }}</template></i><span>{{ item }}</span>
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
              <div class="pet-setup-category"><span id="pet-setup-category-label">分类</span><div class="pet-setup-category-fields" role="group" aria-labelledby="pet-setup-category-label">
                <AppSelect variant="stitch" label="大类" :disabled="busy" :model-value="form.category_group" :options="petCategoryGroups" @update:model-value="changeGroup" />
                <AppSelect variant="stitch" label="类别" :disabled="busy" :model-value="form.category" :options="typeOptions" @update:model-value="changeCategory" />
                <AppSelect variant="stitch" label="细分" :disabled="busy" :model-value="form.category_subtype" :options="subtypeOptions" @update:model-value="changeSubtype" />
              </div><p class="pet-setup-caption">用于整理宠物资料，之后可以修改</p></div>
              <label class="pet-setup-field"><span>个性介绍 <small>选填</small></span><textarea v-model="form.description" rows="3" maxlength="500" placeholder="写一点它的习惯或性格，例如：性格温和安静，喜欢在桌角晒太阳打瞌睡。" /></label>
              <p class="pet-setup-note"><Info :size="16" /><span>先保存草稿，主形象和动作可以稍后补齐。准备完成后，由你选择是否开始陪伴。</span></p>
            </fieldset>
          </form>
          <section v-else-if="step === 2 && setup" class="pet-setup-stage">
            <header><h3>准备主形象</h3><p>选择一张清晰的图片，作为这只宠物的主形象。</p></header>
            <div class="pet-setup-material-row"><span class="pet-setup-material-icon"><ImagePlus :size="24" /></span><div><strong>{{ setup.has_identity ? "主形象已保存" : "还没有主形象" }}</strong><p>{{ setup.has_identity ? "可以继续，也可以选择另一张图片" : "支持 PNG、WebP、JPG 或 JPEG，最大 15 MB" }}</p></div><button class="pet-setup-button" :class="{ primary: !setup.has_identity }" type="button" :disabled="busy" @click="importIdentity"><LoaderCircle v-if="pending === 'identity'" class="spinning" :size="16" /><Upload v-else :size="16" />{{ pending === "identity" ? "导入中…" : setup.has_identity ? "替换主形象" : "选择图片" }}</button></div>
            <p class="pet-setup-caption">图片只保存在本地。建议使用背景透明、轮廓完整的图片。</p>
          </section>
          <section v-else-if="step === 3 && setup" class="pet-setup-stage">
            <header><h3>添加参考图 <small>选填</small></h3><p>保留它不同角度的样子，也可以稍后补充。</p></header>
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
            <ul class="pet-setup-action-list"><li v-for="action in basicActions" :key="action.id"><span class="pet-setup-action-state" :class="{ ready: setup.completed_basic_actions.includes(action.id) }"><Check v-if="setup.completed_basic_actions.includes(action.id)" :size="16" /><Upload v-else :size="16" /></span><div class="pet-setup-action-copy"><strong>{{ action.label }}</strong><span>{{ action.frames }} · {{ setup.completed_basic_actions.includes(action.id) ? "已就绪" : "待导入" }}</span></div><div class="pet-setup-action-controls"><button class="pet-setup-button" type="button" :disabled="busy" @click="importAction(action)"><LoaderCircle v-if="pending === `action-${action.id}`" class="spinning" :size="16" />{{ pending === `action-${action.id}` ? "导入中…" : setup.completed_basic_actions.includes(action.id) ? "替换动作" : "选择动作条" }}</button><button v-if="setup.revertible_basic_actions?.includes(action.id)" class="pet-setup-button" type="button" :disabled="busy" @click="requestRestore(action.id)"><RotateCcw :size="14" />恢复原图集</button></div></li></ul>
            <p class="pet-setup-caption">仅支持 PNG 或 WebP。补齐五个基础动作后即可进入完成检查。</p>
          </section>
          <section v-else-if="setup" class="pet-setup-stage pet-setup-complete">
            <span class="pet-setup-complete-mark"><Check v-if="setup.ready_for_activation" :size="28" /><Info v-else :size="28" /></span><header><h3>{{ setup.ready_for_activation ? "准备好了，随时开始陪伴" : "还有素材需要准备" }}</h3><p>{{ setup.qa_status }}</p></header>
            <dl class="pet-setup-summary"><div><dt>宠物</dt><dd>{{ setup.pet.display_name }}</dd></div><div><dt>基础动作</dt><dd>{{ actionProgress }} 已就绪</dd></div><div><dt>参考图</dt><dd>{{ setup.reference_count }} 张</dd></div></dl><p class="pet-setup-caption">关闭向导会保留已保存的资料和素材，当前陪伴保持原样。</p>
          </section>
        </template>
      </div>
      <template #footer>
        <button class="pet-setup-button" type="button" :disabled="busy" @click="step > 1 && !loadError ? changeStep(step - 1) : close()">{{ step > 1 && !loadError ? "上一步" : "取消" }}</button>
        <div class="pet-setup-footer-actions"><span class="pet-setup-step-count">第 {{ step }} / 5 步</span>
          <template v-if="!loadError && activity !== 'load'">
            <button v-if="step === 1" class="pet-setup-button primary" type="submit" form="pet-setup-profile" :disabled="busy || !form.display_name.trim()">{{ activity === "save" ? "保存中…" : setup ? "保存并继续" : "创建并继续" }}<ArrowRight :size="16" /></button>
            <button v-else-if="step === 2" class="pet-setup-button primary" type="button" :disabled="busy || needsRefresh || (!setup?.has_identity && !managingExisting)" @click="changeStep(3)">继续<ArrowRight :size="16" /></button>
            <button v-else-if="step === 3" class="pet-setup-button primary" type="button" :disabled="busy || needsRefresh" @click="changeStep(4)">继续<ArrowRight :size="16" /></button>
            <button v-else-if="step === 4" class="pet-setup-button primary" type="button" :disabled="busy || needsRefresh || !setup?.ready_for_activation" @click="changeStep(5)">检查完成<ArrowRight :size="16" /></button>
            <template v-else><button class="pet-setup-button" type="button" :disabled="busy" @click="close">{{ managingExisting ? "完成" : "稍后切换" }}</button><button class="pet-setup-button primary" type="button" :disabled="busy || needsRefresh || !setup?.ready_for_activation" @click="activateAndClose">{{ activity === "activate" ? "切换中…" : "开始陪伴" }}</button></template>
          </template>
        </div>
      </template>
    </ModalDialog>
    <ConfirmDialog v-if="unlinkTarget" title="解除这张参考图的引用？" :description="`从当前宠物的参考图列表中移除“${referenceName(unlinkTarget)}”。`" confirm-label="解除引用" :busy="busy" @cancel="unlinkTarget = ''" @confirm="confirmMaterialChange('reference')"><p class="pet-setup-confirm-note">图片文件仍保留在本地，其他宠物的参考图不受影响。</p><p v-if="materialError" class="pet-material-error" role="alert">{{ materialError }}</p></ConfirmDialog>
    <ConfirmDialog v-if="restoreTarget" title="恢复原图集中的动作？" :description="`将“${basicActions.find(action => action.id === restoreTarget)?.label || '这个动作'}”恢复为原图集中的动作帧。`" confirm-label="恢复原图集" :busy="busy" @cancel="restoreTarget = ''" @confirm="confirmMaterialChange('action')"><p class="pet-setup-confirm-note">当前覆盖素材仍保留在本地，动作支持和右键菜单设置保持不变。</p><p v-if="materialError" class="pet-material-error" role="alert">{{ materialError }}</p></ConfirmDialog>
    <ConfirmDialog v-if="closeRequested" title="放弃未保存的资料？" description="本次输入还没有保存。已保存的宠物草稿和素材会继续保留。" confirm-label="放弃并关闭" @cancel="closeRequested = false" @confirm="discardAndClose" />
  </div>
</template>
