<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from "vue";
import { ArrowLeft, Check, ImagePlus, Pause, Play, Plus, RotateCcw, Sparkles, Star, Trash2 } from "@lucide/vue";
import SpritePlayer from "../../components/SpritePlayer.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import PetSetupWizard from "./PetSetupWizard.vue";
import PetCategoryFields from "./PetCategoryFields.vue";
import PetPicker from "./PetPicker.vue";
import MaterialToolsDialog from "./MaterialToolsDialog.vue";
import ActionImportDialog from "./ActionImportDialog.vue";
import PetMakerDialog from "./PetMakerDialog.vue";
import type { PetMakerGoal } from "../../api/petMaker";
import type { GenerationIntent } from "../../api/generation";
import { runtimeApi } from "../../api/runtime";
import { materialsApi } from "../../api/materials";
import { toUserFacingError } from "../../composables/userError";
import type { PetManifest, PetProfileInput, PetSummary, RuntimeSummary } from "../../types/runtime";
import "./pet-manager.css";
import "./material-tools.css";

const props = defineProps<{ runtime: RuntimeSummary; manifest: PetManifest | null; initialTab?: string; initialPetId?: string }>();
const emit = defineEmits<{ switched: []; selectedPetChanged: [pet: PetSummary | null]; dirtyChanged: [value: boolean]; busyChanged: [value: boolean]; navigate: [page: string]; generate: [petId: string, intent?: GenerationIntent] }>();
const toolsOpen = ref(false);
const toolsDirty = ref(false);
const makerOpen = ref<{pet:PetSummary|null;goal:PetMakerGoal}|null>(null);
const makerBusy = ref(false), makerDirty = ref(false);
const actionImport = ref<{ id: string; label: string } | null>(null);
const contactOpen = ref(false);
const identityUrl = ref("");
let identityRequest = 0;
const fixedQuickActions = new Set(["waving", "running", "jumping", "waiting"]);
const selectedId = ref((props.initialPetId && props.runtime.pets.some(pet => pet.id === props.initialPetId) ? props.initialPetId : "") || props.runtime.current_pet_id || props.runtime.pets[0]?.id || "");
const selectedPet = computed(() => props.runtime.pets.find(pet => pet.id === selectedId.value) ?? null);
const tab = ref(props.initialTab === "actions" ? "actions" : "profile");
const preview = ref<PetManifest | null>(null);
const loading = ref(false);
const assetError = ref("");
const message = ref("");
const messageIsError = ref(false);
const saving = ref(false);
const switching = ref(false);
const importing = ref(false);
const discarding = ref(false);
const quickSaving = ref(false);
const restoring = ref(false);
const restoreAction = ref<{ petId: string; id: string; label: string; operation: "restore" | "unlink" } | null>(null);
const restoreActionError = ref("");
const setupBusy = ref(false);
const setupDirty = ref(false);
const busy = computed(() => saving.value || switching.value || importing.value || discarding.value || quickSaving.value || setupBusy.value || restoring.value || makerBusy.value);
const setupOpen = ref(false);
watch(selectedPet, pet => { if (!setupOpen.value && !makerOpen.value && !toolsOpen.value) emit("selectedPetChanged", pet); }, { immediate: true, flush: "sync" });
const setupPetId = ref<string | null>(null);
const discardTarget = ref<PetSummary | null>(null);
const discardError = ref("");
watch(discardTarget, () => { discardError.value = ""; });
const pendingPet = ref<PetSummary | null>(null);
const resetRequested = ref(false);
const previewAction = ref("idle");
const playing = ref(false);
const previewKey = ref(0);
const customActionLabel = ref("");
const form = reactive<PetProfileInput>({
  pet_id: "", display_name: "", species: "", description: "",
  category_group: "other", category: "custom", category_subtype: "other", category_detail: "未知/自定义",
});
const baseline = ref<PetProfileInput>({ ...form });
const profileDirty = computed(() => JSON.stringify(form) !== JSON.stringify(baseline.value));
const pageDirty = computed(() => profileDirty.value || setupDirty.value || toolsDirty.value || makerDirty.value);
const selectedAction = computed(() => preview.value?.actions.find(action => action.id === previewAction.value));
function spriteAction(actionId: string) {
  // “跑一小段”与桌宠播放一致，始终使用向右跑素材。
  return actionId === "running" ? "running-right" : actionId;
}
const previewScale = computed(() => preview.value ? Math.min(160 / preview.value.cell_width, 172 / preview.value.cell_height, 1) : 1);
const isCompanion = computed(() => selectedId.value === props.runtime.current_pet_id);
let manifestRequest = 0;

function resetForm(pet: PetSummary) {
  Object.assign(form, {
    pet_id: pet.id, display_name: pet.display_name, species: pet.species, description: pet.description,
    category_group: pet.category_group || "other", category: pet.category || "custom",
    category_subtype: pet.category_subtype || "other", category_detail: pet.category_detail || "未知/自定义",
  });
  baseline.value = { ...form };
}
function reportError(reason: unknown, fallback: string) {
  message.value = toUserFacingError(reason, fallback);
  messageIsError.value = true;
}
function selectPet(pet: PetSummary) {
  if (busy.value || pet.id === selectedId.value) return;
  if (profileDirty.value) { pendingPet.value = pet; return; }
  selectedId.value = pet.id;
}
function discardAndSelect() {
  if (pendingPet.value) selectedId.value = pendingPet.value.id;
  pendingPet.value = null;
}
function restoreProfile() {
  Object.assign(form, baseline.value);
  resetRequested.value = false;
  message.value = "";
  // 父页面确认放弃修改后，同时关闭向导；已经保存的素材不做撤回。
  if (setupOpen.value) closeSetup();
  if (makerOpen.value) closeMaker();
  if (toolsOpen.value) { toolsOpen.value = false; toolsDirty.value = false; }
}
async function loadPreview() {
  const request = ++manifestRequest;
  const pet = selectedPet.value;
  preview.value = null;
  assetError.value = "";
  playing.value = false;
  previewAction.value = "idle";
  if (!pet || pet.status !== "ready") { loading.value = false; return; }
  loading.value = true;
  try {
    const result = await runtimeApi.getPetManifest(pet.id);
    if (request === manifestRequest) preview.value = result;
  } catch (reason) {
    if (request === manifestRequest) assetError.value = toUserFacingError(reason, "形象暂时无法加载，请重试。");
  } finally {
    if (request === manifestRequest) loading.value = false;
  }
}
async function saveProfile() {
  if (busy.value || !selectedPet.value) return;
  saving.value = true;
  message.value = "";
  messageIsError.value = false;
  const submitted = { ...form };
  try {
    const saved = await runtimeApi.updatePetProfile(submitted);
    resetForm(saved);
    message.value = "资料已保存";
    emit("switched");
  } catch (reason) { reportError(reason, "资料没有保存，请重试。"); }
  finally { saving.value = false; }
}
async function activatePet() {
  const pet = selectedPet.value;
  if (!pet || pet.status !== "ready" || busy.value || isCompanion.value) return;
  switching.value = true;
  message.value = "";
  messageIsError.value = false;
  try {
    await runtimeApi.switchPet(pet.id);
    message.value = profileDirty.value ? "已切换陪伴；资料修改仍需单独保存" : "已切换陪伴";
    emit("switched");
  } catch (reason) { reportError(reason, "没有切换陪伴，请重试。"); }
  finally { switching.value = false; }
}
function playPreview(actionId: string) {
  previewAction.value = actionId;
  previewKey.value++;
  playing.value = true;
}
function importAction(actionId?: string) {
  const pet = selectedPet.value;
  if (!pet || busy.value) return;
  if (actionId === "running") {
    message.value = "跑一小段使用向右跑素材，请在“向右跑”中替换。";
    messageIsError.value = true;
    return;
  }
  const action = preview.value?.actions.find(item => item.id === actionId);
  actionImport.value = { id: actionId || "custom:" + crypto.randomUUID(), label: action?.label || customActionLabel.value.trim() || "自定义动作" };
}
async function toggleQuickAction(actionId: string) {
  if (!isCompanion.value || busy.value || fixedQuickActions.has(actionId)) return;
  quickSaving.value = true;
  message.value = "";
  messageIsError.value = false;
  try {
    const ids = new Set(props.runtime.settings.quick_menu_actions.filter(id => !fixedQuickActions.has(id)));
    if (ids.has(actionId)) ids.delete(actionId); else ids.add(actionId);
    await runtimeApi.updateSettings({ quick_menu_actions: [...ids] });
    message.value = "桌宠右键菜单已更新";
    emit("switched");
  } catch (reason) { reportError(reason, "右键菜单没有更新，请重试。"); }
  finally { quickSaving.value = false; }
}
function requestActionRestore(actionId: string, label: string, operation: "restore" | "unlink" = "restore") {
  if (busy.value) return;
  restoreAction.value = { petId: selectedId.value, id: actionId, label, operation };
  restoreActionError.value = "";
}
async function confirmActionRestore() {
  const target = restoreAction.value;
  if (!target || busy.value) return;
  restoring.value = true;
  restoreActionError.value = "";
  try {
    if (target.operation === "unlink") await materialsApi.unlinkExtensionAction(target.petId, target.id);
    else await materialsApi.revertBasicAction(target.petId, target.id);
    if (selectedId.value !== target.petId) return;
    restoreAction.value = null;
    await loadPreview();
    message.value = assetError.value ? `${target.label}素材引用已更新，预览状态请重新读取`
      : target.operation === "unlink" && !preview.value?.actions.some(action => action.id === target.id)
        ? `${target.label}已解除动作引用，图片仍保留在本地`
        : `${target.label}已恢复原图集，覆盖素材仍保留在本地`;
    messageIsError.value = false;
    emit("switched");
  } catch (reason) {
    if (selectedId.value === target.petId) restoreActionError.value = toUserFacingError(reason, target.operation === "unlink" ? "动作引用未能更新，请重新读取后重试。" : "原图集没有恢复，当前覆盖保持不变。");
  } finally { restoring.value = false; }
}
function openSetup(petId: string | null = null) {
  if (busy.value) return;
  setupPetId.value = petId;
  setupOpen.value = true;
}
function closeSetup() {
  setupOpen.value = false;
  emit("selectedPetChanged", selectedPet.value);
  setupDirty.value = false;
  setupBusy.value = false;
}
function openMaker(create=false) {
  if(busy.value||pageDirty.value||(!create&&!selectedPet.value))return;
  makerOpen.value={pet:create?null:selectedPet.value,goal:create||selectedPet.value?.status==='draft'?'basic_pack':'single_action'};
}
function closeMaker() {
  makerOpen.value=null;makerDirty.value=false;makerBusy.value=false;
  emit("selectedPetChanged",selectedPet.value);
}
async function confirmDiscard() {
  const pet = discardTarget.value;
  if (!pet || busy.value) return;
  discarding.value = true;
  try {
    await runtimeApi.discardPetDraft(pet.id);
    discardTarget.value = null;
    message.value = "草稿已丢弃，素材保留在本地恢复区";
    messageIsError.value = false;
    emit("switched");
  } catch (reason) { discardError.value = toUserFacingError(reason, "草稿没有丢弃，请重试。"); }
  finally { discarding.value = false; }
}
function refreshFamily() {
  void loadPreview();
  emit("switched");
}
function openTools() { if (!busy.value && !pageDirty.value && selectedPet.value) toolsOpen.value = true; }
function closeTools() { toolsOpen.value=false;toolsDirty.value=false;emit("selectedPetChanged",selectedPet.value); }
function generateFromTools(intent: GenerationIntent) { closeTools(); emit("generate", selectedId.value, intent); }
watch(selectedPet, async pet => {
  const version = ++identityRequest;
  identityUrl.value = "";
  if (!pet?.identity_asset) return;
  try { const asset = await runtimeApi.getRuntimeAsset(pet.identity_asset); if(version === identityRequest) identityUrl.value = asset.data_url; }
  catch { /* 原图集待机仍作为已准备宠物的可用预览。 */ }
}, { immediate: true });
watch(selectedPet, (pet, previous) => {
  if (!pet) {
    selectedId.value = props.runtime.current_pet_id || props.runtime.pets[0]?.id || "";
    if (!selectedId.value) { baseline.value = { ...form }; preview.value = null; }
    return;
  }
  if (pet.id !== previous?.id) {
    restoreAction.value = null;
    restoreActionError.value = "";
    resetForm(pet);
    message.value = "";
    void loadPreview();
  } else if (!saving.value) {
    const unsaved = Object.fromEntries(Object.entries(form).filter(([key, value]) => value !== baseline.value[key as keyof PetProfileInput]));
    resetForm(pet);
    Object.assign(form, unsaved);
  }
}, { immediate: true });
watch(() => props.manifest, () => { if (selectedPet.value?.status === "ready") void loadPreview(); });
watch(() => props.initialTab, value => { tab.value = value === "actions" ? "actions" : "profile"; });
watch(pageDirty, value => emit("dirtyChanged", value), { immediate: true, flush: "sync" });
watch(form, () => { if (profileDirty.value && !messageIsError.value) message.value = ""; });
watch(() => busy.value || Boolean(restoreAction.value), value => emit("busyChanged", value), { flush: "sync" });
onBeforeUnmount(() => { manifestRequest++; identityRequest++; emit("dirtyChanged", false); emit("busyChanged", false); });
defineExpose({ restoreProfile, openCreate: () => openMaker(true) });
</script>

<template>
  <section class="stitch-pet-manager" :aria-busy="busy">
    <header class="pet-manager-heading">
      <div><button class="pet-back" type="button" :disabled="busy" @click="emit('navigate', 'home')"><ArrowLeft :size="16" />陪伴</button><div class="pet-heading-copy"><h1>宠物管理</h1><p>管理资料、形象与动作</p></div></div>
      <div class="pet-heading-actions"><button class="pet-button" type="button" :disabled="busy || pageDirty || !selectedPet" :title="pageDirty ? '先保存资料再管理素材' : '图片、分类提示词与待补动作'" @click="openTools"><ImagePlus :size="16" />图片与提示词</button><button class="pet-button" type="button" :disabled="busy || pageDirty || !selectedPet" :title="pageDirty ? '先保存资料再制作' : '描述动作后自动规划、生成并整理候选'" @click="openMaker()"><Sparkles :size="16" />AI制作</button><button class="pet-button" type="button" :disabled="busy || pageDirty" @click="openSetup()">手动准备</button><button class="pet-button primary" type="button" :disabled="busy || pageDirty" @click="openMaker(true)"><Plus :size="16" />创建宠物</button></div>
      <details class="pet-heading-tools"><summary class="pet-button">素材工具</summary><div><button class="pet-button" :disabled="busy || pageDirty || !selectedPet" @click="openTools">图片与提示词</button><button class="pet-button" :disabled="busy || pageDirty || !selectedPet" @click="openMaker()">AI制作</button><button class="pet-button" :disabled="busy || pageDirty" @click="openMaker(true)">创建宠物</button><button class="pet-button" :disabled="busy || pageDirty || !selectedPet" @click="emit('generate',selectedId)">手动生成素材</button><button class="pet-button" :disabled="busy || pageDirty" @click="openSetup()">手动准备素材</button></div></details>
    </header>
    <div class="pet-manager-controls">
      <PetPicker :pets="runtime.pets" :model-value="selectedId" :companion-id="runtime.current_pet_id" :disabled="busy" @select="selectPet" />
      <nav v-if="selectedPet" class="pet-editor-tabs" aria-label="宠物管理内容">
        <button type="button" :class="{ active: tab === 'profile' }" :aria-pressed="tab === 'profile'" @click="tab = 'profile'">资料</button>
        <button type="button" :class="{ active: tab === 'actions' }" :aria-pressed="tab === 'actions'" @click="tab = 'actions'">形象与动作</button>
      </nav>
    </div>
    <div v-if="!selectedPet" class="pet-empty"><h2>迎接第一位桌面伙伴</h2><p>从名字和形象开始，未完成的准备会保留为草稿。</p><button class="pet-button primary" type="button" @click="openMaker(true)">创建宠物</button></div>
    <template v-else>
      <div class="pet-manager-scroll">
        <div v-if="tab === 'profile'" class="pet-profile-layout">
          <form id="pet-profile-form" class="pet-profile-form" @submit.prevent="saveProfile">
            <fieldset :disabled="busy">
              <div class="pet-form-row">
                <label><span>名字<small>{{ form.display_name.length }} / 32</small></span><input v-model="form.display_name" maxlength="32" required autocomplete="off" /></label>
                <label><span>种类<small>{{ form.species.length }} / 40</small></span><input v-model="form.species" maxlength="40" /></label>
              </div>
              <PetCategoryFields :model="form" :disabled="busy" @change="Object.assign(form,$event)" />
              <label><span>一句介绍<small>{{ form.description.length }} / 500</small></span><textarea v-model="form.description" rows="4" maxlength="500" placeholder="写下它的性格或你们的故事" /></label>
            </fieldset>
            <p class="pet-profile-note">资料保存在本机，保存后供陪伴和对话使用。</p>
          </form>
          <aside class="pet-profile-preview" aria-label="所选宠物形象">
            <header class="pet-preview-heading"><strong>{{identityUrl ? '主像素形象' : '原图集待机预览'}}</strong><span>{{selectedPet.display_name}}</span></header>
            <div class="pet-preview-stage">
              <img v-if="identityUrl" class="pet-identity-image" :src="identityUrl" :alt="selectedPet.display_name+'的主形象'" />
              <SpritePlayer v-else-if="preview" :key="selectedId" :manifest="preview" action-id="idle" :scale="previewScale" />
              <span v-else-if="loading" role="status">正在读取形象…</span>
              <div v-else-if="assetError" role="alert"><p>{{ assetError }}</p><button class="pet-button" type="button" @click="loadPreview">重新读取</button></div>
              <span v-else>形象还在准备中</span>
            </div>
            <div class="pet-preview-footer">
              <div class="pet-preview-status"><span>陪伴状态</span><span v-if="isCompanion" class="pet-companion-state"><Check :size="14" />正在陪伴</span><button v-else-if="selectedPet.status === 'ready'" class="pet-button" type="button" :disabled="busy" @click="activatePet">{{ switching ? "切换中…" : "让它陪伴" }}</button><span v-else>素材待补齐</span></div>
              <div v-if="selectedPet.status !== 'ready'" class="pet-draft-actions"><button class="pet-button" type="button" :disabled="busy" @click="openSetup(selectedId)">继续准备</button><button class="pet-button danger" type="button" :disabled="busy" @click="discardTarget = selectedPet"><Trash2 :size="14" />丢弃草稿</button></div>
              <p class="pet-material-note">{{identityUrl?'主形象用于档案展示与生成参考。':'没有主图时显示这只宠物原图集的待机动作；没有可用图集时继续待补。'}}</p><button class="pet-button" type="button" :disabled="busy||pageDirty" @click="openTools">管理素材<span v-if="selectedPet.reference_image_count"> · {{ selectedPet.reference_image_count }} 张参考图</span></button>
            </div>
          </aside>
        </div>
        <template v-else>
          <div v-if="selectedPet.status !== 'ready'" class="pet-empty"><h2>形象还在准备中</h2><p>继续准备主形象和动作，完成后即可开始陪伴。</p><button class="pet-button" type="button" @click="openSetup(selectedId)">继续准备</button></div>
          <div v-else-if="loading" class="pet-empty" role="status">正在读取动作素材…</div>
          <div v-else-if="assetError" class="pet-empty" role="alert"><p>{{ assetError }}</p><button class="pet-button" type="button" @click="loadPreview">重新读取</button></div>
          <div v-else-if="preview" class="pet-action-layout">
            <section class="pet-action-preview">
              <div class="pet-preview-stage"><SpritePlayer :key="selectedId + ':' + previewKey" :manifest="preview" :action-id="playing ? spriteAction(previewAction) : 'idle'" :scale="previewScale" :loop="playing" :speed="runtime.settings.animation_speed" /></div>
              <div class="pet-action-copy"><div class="pet-action-title"><div><h2>{{ selectedPet.display_name }}</h2><span>正在预览 · {{ playing ? selectedAction?.label : "待机" }}</span></div><button class="pet-button" type="button" @click="playing ? playing = false : playPreview(previewAction)"><Pause v-if="playing" :size="14" /><Play v-else :size="14" />{{ playing ? "停止预览" : "播放预览" }}</button></div><p>预览只在这里播放，桌面陪伴保持原样。</p><p>{{ preview.actions.filter(action => action.playable).length }} 个可播放动作 · {{ isCompanion ? "正在陪伴" : "尚未切换陪伴" }}</p></div>
            </section>
            <div class="pet-action-library">
            <div class="pet-action-list-heading"><div><strong>动作素材</strong><span>{{ preview.actions.length }} 项 · PNG / WebP</span></div><button class="pet-button" type="button" :disabled="busy" @click="openSetup(selectedId)">管理素材</button></div>
            <ul class="pet-action-list">
              <li v-for="action in preview.actions" :key="action.id" :class="{ selected: playing && previewAction === action.id }">
                <button class="pet-action-play" type="button" :disabled="!action.playable" :aria-label="'预览' + action.label" @click="playPreview(action.id)"><Play :size="16" /></button>
                <div class="pet-action-meta"><strong>{{ action.label }}<span class="pet-action-frames">{{ action.frame_count }} 帧</span></strong><span>{{ !action.playable ? "素材未就绪" : action.id === 'running' ? "使用向右跑素材，请在向右跑中替换" : action.source === 'extension' ? "已保存的扩展素材" : "来自原图集" }}</span></div>
                <div v-if="action.id !== 'running'" class="pet-action-controls"><button class="pet-button" type="button" :disabled="busy" @click="importAction(action.id)">{{ importing ? "导入中…" : "替换素材" }}</button><button v-if="action.can_revert_override" class="pet-button" type="button" :disabled="busy" @click="requestActionRestore(action.id, action.label)"><RotateCcw :size="14" />恢复原图集</button><button v-else-if="action.source === 'extension' && !['idle', 'running-right', 'running-left', 'waving', 'jumping'].includes(action.id)" class="pet-button" type="button" :disabled="busy" @click="requestActionRestore(action.id, action.label, 'unlink')">解除引用</button></div>
                <button class="pet-action-favorite" type="button" :disabled="busy || !isCompanion || !action.playable || fixedQuickActions.has(action.id)" :aria-pressed="(fixedQuickActions.has(action.id)||runtime.settings.quick_menu_actions.includes(action.id)) && isCompanion" :aria-label="(fixedQuickActions.has(action.id)?'固定基础动作：':runtime.settings.quick_menu_actions.includes(action.id) ? '从右键菜单移除' : '加入右键菜单') + action.label" :title="fixedQuickActions.has(action.id)?'基础动作固定显示':isCompanion ? '扩展收藏前4项直接显示，其余放入更多' : '切换为当前陪伴后可设置右键菜单'" @click="toggleQuickAction(action.id)"><Check v-if="(fixedQuickActions.has(action.id)||runtime.settings.quick_menu_actions.includes(action.id)) && isCompanion" :size="16" /><Star v-else :size="16" /></button>
              </li>
            </ul>
            <form class="pet-action-import" @submit.prevent="importAction()"><label><span>扩展动作名称</span><input v-model="customActionLabel" :disabled="busy" maxlength="40" placeholder="例如：伸个懒腰" /></label><button class="pet-button" type="submit" :disabled="busy"><ImagePlus :size="16" />导入动作条</button></form>
            </div>
          </div>
        </template>
      </div>
      <footer class="pet-manager-footer">
        <span :class="{ 'pet-error': messageIsError }" :role="messageIsError ? 'alert' : 'status'">{{ message || (profileDirty ? "有未保存的资料修改" : "资料已保存") }}</span>
        <div><button class="pet-button" type="button" :disabled="busy || !profileDirty" @click="resetRequested = true">还原修改</button><button class="pet-button primary" type="submit" form="pet-profile-form" :disabled="busy || !profileDirty || tab !== 'profile'">{{ saving ? "保存中…" : "保存资料" }}</button></div>
      </footer>
    </template>
    <ConfirmDialog v-if="pendingPet" title="放弃未保存的资料？" description="查看另一只宠物前，请先保存或放弃当前修改。不会切换桌面陪伴。" confirm-label="放弃并查看" @cancel="pendingPet = null" @confirm="discardAndSelect" />
    <ConfirmDialog v-if="resetRequested" title="还原资料修改？" description="恢复为最近保存的资料，当前未保存修改将被放弃。" confirm-label="还原修改" @cancel="resetRequested = false" @confirm="restoreProfile" />
    <ConfirmDialog v-if="restoreAction" :title="restoreAction.operation === 'unlink' ? '解除这项动作引用？' : '恢复原图集中的动作？'" :description="restoreAction.operation === 'unlink' ? `将解除“${restoreAction.label}”的扩展素材引用。原图集有完整动作时恢复原动作，否则从可播放动作中移除。` : `将“${restoreAction.label}”恢复为原图集中的动作帧。`" :confirm-label="restoreAction.operation === 'unlink' ? '解除引用' : '恢复原图集'" :busy="restoring" @cancel="restoreAction = null" @confirm="confirmActionRestore"><p class="pet-material-note">{{ restoreAction.operation === 'unlink' ? '图片文件仍保留在本地，可以重新导入；其他宠物不受影响。' : '当前覆盖素材仍保留在本地，动作支持和右键菜单设置保持不变。' }}</p><p v-if="restoreActionError" class="pet-error" role="alert">{{ restoreActionError }}</p></ConfirmDialog>
    <PetSetupWizard v-if="setupOpen" :initial-pet-id="setupPetId" @close="closeSetup" @changed="refreshFamily" @selected-pet-changed="emit('selectedPetChanged', $event)" @dirty-changed="setupDirty = $event" @busy-changed="setupBusy = $event" @generate="(petId,intent)=>{closeSetup();emit('generate',petId,intent)}" />
    <MaterialToolsDialog v-if="toolsOpen&&selectedPet" :pet="selectedPet" @close="closeTools" @changed="refreshFamily" @generate="generateFromTools" @busy-changed="importing=$event" @dirty-changed="toolsDirty=$event" @selected-pet-changed="emit('selectedPetChanged',$event)" />
    <PetMakerDialog v-if="makerOpen" :pet="makerOpen.pet" :initial-goal="makerOpen.goal" @close="closeMaker" @changed="refreshFamily" @selected-pet-changed="emit('selectedPetChanged',$event)" @busy-changed="makerBusy=$event" @dirty-changed="makerDirty=$event" />
    <ActionImportDialog v-if="actionImport||contactOpen" :pet-id="selectedId" :action-id="actionImport?.id" :action-label="actionImport?.label" @close="actionImport=null;contactOpen=false" @changed="refreshFamily" @busy-changed="importing=$event" />
    <ConfirmDialog v-if="discardTarget" title="丢弃宠物草稿" :description="'将移除“' + discardTarget.display_name + '”草稿，素材会保留在本地恢复区。'" confirm-label="丢弃草稿" danger :busy="discarding" @cancel="discardTarget = null" @confirm="confirmDiscard"><p v-if="discardError" class="pet-error" role="alert">{{ discardError }}</p></ConfirmDialog>
  </section>
</template>
