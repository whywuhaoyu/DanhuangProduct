<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from "vue";
import { ArrowLeft, Check, ImagePlus, Pause, Play, Plus, RotateCcw, Star, Trash2 } from "@lucide/vue";
import AppSelect from "../../components/AppSelect.vue";
import SpritePlayer from "../../components/SpritePlayer.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import PetSetupWizard from "./PetSetupWizard.vue";
import { categorySubtypes, categoryTypes, petCategoryGroups } from "./petCategories";
import { runtimeApi } from "../../api/runtime";
import { materialsApi } from "../../api/materials";
import { toUserFacingError } from "../../composables/userError";
import type { PetManifest, PetProfileInput, PetSummary, RuntimeSummary } from "../../types/runtime";
import "./pet-manager.css";

const props = defineProps<{ runtime: RuntimeSummary; manifest: PetManifest | null; initialTab?: string }>();
const emit = defineEmits<{ switched: []; dirtyChanged: [value: boolean]; busyChanged: [value: boolean]; navigate: [page: string] }>();
const selectedId = ref(props.runtime.current_pet_id || props.runtime.pets[0]?.id || "");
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
const restoreAction = ref<{ petId: string; id: string; label: string } | null>(null);
const restoreActionError = ref("");
const setupBusy = ref(false);
const setupDirty = ref(false);
const busy = computed(() => saving.value || switching.value || importing.value || discarding.value || quickSaving.value || setupBusy.value || restoring.value);
const setupOpen = ref(false);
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
const pageDirty = computed(() => profileDirty.value || setupDirty.value);
const typeOptions = computed(() => {
  const options = categoryTypes(form.category_group);
  return options.some(item => item.id === form.category) ? options
    : [{ id: form.category, label: selectedPet.value?.species || "已保存的类别" }, ...options];
});
const subtypeOptions = computed(() => {
  const options = categorySubtypes(form.category);
  return options.some(item => item.id === form.category_subtype) ? options
    : [{ id: form.category_subtype, label: form.category_detail || "已保存的细分" }, ...options];
});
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
async function importAction(actionId?: string) {
  const pet = selectedPet.value;
  if (!pet || busy.value) return;
  if (actionId === "running") {
    message.value = "跑一小段使用向右跑素材，请在“向右跑”中替换。";
    messageIsError.value = true;
    return;
  }
  importing.value = true;
  message.value = "";
  messageIsError.value = false;
  try {
    const action = preview.value?.actions.find(item => item.id === actionId);
    const label = action?.label || customActionLabel.value.trim() || "自定义动作";
    const assets = await runtimeApi.pickAndImportAssets({
      pet_id: pet.id, kind: "action", action_id: actionId || "custom-" + Date.now(), action_label: label,
    });
    if (assets.length) {
      message.value = label + "素材已保存";
      customActionLabel.value = "";
      await loadPreview();
      emit("switched");
    } else message.value = "未选择文件，原素材保持不变";
  } catch (reason) { reportError(reason, "素材没有替换成功，原素材仍保留。"); }
  finally { importing.value = false; }
}
async function toggleQuickAction(actionId: string) {
  if (!isCompanion.value || busy.value) return;
  quickSaving.value = true;
  message.value = "";
  messageIsError.value = false;
  try {
    const ids = new Set(props.runtime.settings.quick_menu_actions);
    if (ids.has(actionId)) ids.delete(actionId); else ids.add(actionId);
    await runtimeApi.updateSettings({ quick_menu_actions: [...ids] });
    message.value = "桌宠右键菜单已更新";
    emit("switched");
  } catch (reason) { reportError(reason, "右键菜单没有更新，请重试。"); }
  finally { quickSaving.value = false; }
}
function requestActionRestore(actionId: string, label: string) {
  if (busy.value) return;
  restoreAction.value = { petId: selectedId.value, id: actionId, label };
  restoreActionError.value = "";
}
async function confirmActionRestore() {
  const target = restoreAction.value;
  if (!target || busy.value) return;
  restoring.value = true;
  restoreActionError.value = "";
  try {
    await materialsApi.revertBasicAction(target.petId, target.id);
    if (selectedId.value !== target.petId) return;
    restoreAction.value = null;
    message.value = `${target.label}已恢复原图集，覆盖素材仍保留在本地`;
    messageIsError.value = false;
    await loadPreview();
    emit("switched");
  } catch (reason) {
    if (selectedId.value === target.petId) restoreActionError.value = toUserFacingError(reason, "原图集没有恢复，当前覆盖保持不变。");
  } finally { restoring.value = false; }
}
function openSetup(petId: string | null = null) {
  if (busy.value) return;
  setupPetId.value = petId;
  setupOpen.value = true;
}
function closeSetup() {
  setupOpen.value = false;
  setupDirty.value = false;
  setupBusy.value = false;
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
onBeforeUnmount(() => { manifestRequest++; emit("dirtyChanged", false); emit("busyChanged", false); });
defineExpose({ restoreProfile });
</script>

<template>
  <section class="stitch-pet-manager" :aria-busy="busy">
    <header class="pet-manager-heading">
      <div><button class="pet-back" type="button" :disabled="busy" @click="emit('navigate', 'home')"><ArrowLeft :size="16" />陪伴</button><h1>宠物管理</h1></div>
      <button class="pet-button" type="button" :disabled="busy" @click="openSetup()"><Plus :size="16" />创建宠物</button>
    </header>
    <nav class="pet-family-strip" aria-label="选择查看的宠物">
      <button v-for="pet in runtime.pets" :key="pet.id" type="button" :disabled="busy" :class="{ selected: pet.id === selectedId }" :aria-pressed="pet.id === selectedId" @click="selectPet(pet)">
        <span>{{ pet.display_name }}</span><small v-if="pet.id === runtime.current_pet_id">正在陪伴</small><small v-else-if="pet.status === 'draft'" class="pet-draft-tag">草稿</small>
      </button>
      <span class="pet-selection-hint">查看资料不会切换陪伴</span>
    </nav>
    <div v-if="!selectedPet" class="pet-empty"><h2>迎接第一位桌面伙伴</h2><p>从名字和形象开始，未完成的准备会保留为草稿。</p><button class="pet-button primary" type="button" @click="openSetup()">创建宠物</button></div>
    <template v-else>
      <nav class="pet-editor-tabs" aria-label="宠物管理内容">
        <button type="button" :class="{ active: tab === 'profile' }" :aria-pressed="tab === 'profile'" @click="tab = 'profile'">资料</button>
        <button type="button" :class="{ active: tab === 'actions' }" :aria-pressed="tab === 'actions'" @click="tab = 'actions'">形象与动作</button>
        <button class="pet-material-link" type="button" :disabled="busy" @click="openSetup(selectedId)">管理素材<span v-if="selectedPet.reference_image_count"> · {{ selectedPet.reference_image_count }} 张参考图</span></button>
      </nav>
      <div class="pet-manager-scroll">
        <div v-if="tab === 'profile'" class="pet-profile-layout">
          <form id="pet-profile-form" class="pet-profile-form" @submit.prevent="saveProfile">
            <fieldset :disabled="busy">
              <div class="pet-form-row">
                <label><span>名字</span><input v-model="form.display_name" maxlength="32" required autocomplete="off" /></label>
                <label><span>种类</span><input v-model="form.species" maxlength="40" /></label>
              </div>
              <div class="pet-form-row pet-category-row">
                <label><span>大类</span><AppSelect variant="stitch" label="大类" :disabled="busy" :model-value="form.category_group" :options="petCategoryGroups" @update:model-value="changeGroup" /></label>
                <label><span>类别</span><AppSelect variant="stitch" label="类别" :disabled="busy" :model-value="form.category" :options="typeOptions" @update:model-value="changeCategory" /></label>
                <label><span>细分</span><AppSelect variant="stitch" label="细分" :disabled="busy" :model-value="form.category_subtype" :options="subtypeOptions" @update:model-value="changeSubtype" /></label>
              </div>
              <label><span>一句介绍</span><textarea v-model="form.description" rows="4" maxlength="500" placeholder="写下它的性格或你们的故事" /></label>
            </fieldset>
          </form>
          <aside class="pet-profile-preview" aria-label="所选宠物形象">
            <span>正在查看 · {{ selectedPet.display_name }}</span>
            <div class="pet-preview-stage">
              <SpritePlayer v-if="preview" :key="selectedId" :manifest="preview" action-id="idle" :scale="previewScale" />
              <span v-else-if="loading" role="status">正在读取形象…</span>
              <div v-else-if="assetError" role="alert"><p>{{ assetError }}</p><button class="pet-button" type="button" @click="loadPreview">重新读取</button></div>
              <span v-else>形象还在准备中</span>
            </div>
            <span v-if="isCompanion" class="pet-companion-state"><Check :size="14" />正在陪伴</span>
            <button v-else-if="selectedPet.status === 'ready'" class="pet-button" type="button" :disabled="busy" @click="activatePet">{{ switching ? "切换中…" : "让它陪伴" }}</button>
            <div v-else class="pet-draft-actions"><button class="pet-button" type="button" :disabled="busy" @click="openSetup(selectedId)">继续准备</button><button class="pet-button danger" type="button" :disabled="busy" @click="discardTarget = selectedPet"><Trash2 :size="14" />丢弃草稿</button></div>
          </aside>
        </div>
        <template v-else>
          <div v-if="selectedPet.status !== 'ready'" class="pet-empty"><h2>形象还在准备中</h2><p>继续准备主形象和动作，完成后即可开始陪伴。</p><button class="pet-button" type="button" @click="openSetup(selectedId)">继续准备</button></div>
          <div v-else-if="loading" class="pet-empty" role="status">正在读取动作素材…</div>
          <div v-else-if="assetError" class="pet-empty" role="alert"><p>{{ assetError }}</p><button class="pet-button" type="button" @click="loadPreview">重新读取</button></div>
          <template v-else-if="preview">
            <section class="pet-action-preview">
              <div class="pet-preview-stage"><SpritePlayer :key="selectedId + ':' + previewKey" :manifest="preview" :action-id="playing ? spriteAction(previewAction) : 'idle'" :scale="previewScale" :loop="playing" :speed="runtime.settings.animation_speed" /></div>
              <div class="pet-action-copy"><div class="pet-action-title"><div><h2>{{ selectedPet.display_name }}</h2><span>正在预览 · {{ playing ? selectedAction?.label : "待机" }}</span></div><button class="pet-button" type="button" @click="playing ? playing = false : playPreview(previewAction)"><Pause v-if="playing" :size="14" /><Play v-else :size="14" />{{ playing ? "停止预览" : "播放预览" }}</button></div><p>预览只在这里播放，桌面陪伴保持原样。</p><p>{{ preview.actions.filter(action => action.playable).length }} 个可播放动作 · {{ isCompanion ? "正在陪伴" : "尚未切换陪伴" }}</p></div>
            </section>
            <div class="pet-action-list-heading"><span>动作素材清单（{{ preview.actions.length }} 项）</span><button class="pet-button" type="button" :disabled="busy" @click="openSetup(selectedId)">管理全部素材</button></div>
            <ul class="pet-action-list">
              <li v-for="action in preview.actions" :key="action.id" :class="{ selected: playing && previewAction === action.id }">
                <div class="pet-action-thumbnail" aria-hidden="true" inert><SpritePlayer v-if="action.asset_path" :manifest="preview" :action-id="spriteAction(action.id)" :scale="Math.min(40 / preview.cell_width, 40 / preview.cell_height)" /><Play v-else :size="16" /></div>
                <button class="pet-action-play" type="button" :disabled="!action.playable" :aria-label="'预览' + action.label" @click="playPreview(action.id)"><Play :size="16" /></button>
                <div class="pet-action-meta"><strong>{{ action.label }}<small>{{ action.id === 'running' ? "使用向右跑素材，请在向右跑中替换" : action.source === 'extension' ? "已保存的扩展素材" : "来自原图集" }}</small></strong><span>{{ action.frame_count }} 帧 · {{ action.playable ? "可播放" : "素材未就绪" }}</span></div>
                <div v-if="action.id !== 'running'" class="pet-action-controls"><button class="pet-button" type="button" :disabled="busy" @click="importAction(action.id)">{{ importing ? "导入中…" : "替换素材" }}</button><button v-if="action.can_revert_override" class="pet-button" type="button" :disabled="busy" @click="requestActionRestore(action.id, action.label)"><RotateCcw :size="14" />恢复原图集</button></div>
                <button class="pet-action-favorite" type="button" :disabled="busy || !isCompanion || !action.playable" :aria-label="(runtime.settings.quick_menu_actions.includes(action.id) ? '从右键菜单移除' : '加入右键菜单') + action.label" :title="isCompanion ? '桌宠右键菜单' : '切换为当前陪伴后可设置右键菜单'" @click="toggleQuickAction(action.id)"><Check v-if="runtime.settings.quick_menu_actions.includes(action.id) && isCompanion" :size="16" /><Star v-else :size="16" /></button>
              </li>
            </ul>
            <form class="pet-action-import" @submit.prevent="importAction()"><label><span>扩展动作名称</span><input v-model="customActionLabel" :disabled="busy" maxlength="40" placeholder="例如：伸个懒腰" /></label><button class="pet-button" type="submit" :disabled="busy"><ImagePlus :size="16" />导入动作条</button></form>
          </template>
        </template>
      </div>
      <footer class="pet-manager-footer">
        <span :class="{ 'pet-error': messageIsError }" :role="messageIsError ? 'alert' : 'status'">{{ message || (profileDirty ? "有未保存的资料修改" : "资料已保存") }}</span>
        <div><button class="pet-button" type="button" :disabled="busy || !profileDirty" @click="resetRequested = true">还原修改</button><button class="pet-button primary" type="submit" form="pet-profile-form" :disabled="busy || !profileDirty || tab !== 'profile'">{{ saving ? "保存中…" : "保存资料" }}</button></div>
      </footer>
    </template>
    <ConfirmDialog v-if="pendingPet" title="放弃未保存的资料？" description="查看另一只宠物前，请先保存或放弃当前修改。不会切换桌面陪伴。" confirm-label="放弃并查看" @cancel="pendingPet = null" @confirm="discardAndSelect" />
    <ConfirmDialog v-if="resetRequested" title="还原资料修改？" description="恢复为最近保存的资料，当前未保存修改将被放弃。" confirm-label="还原修改" @cancel="resetRequested = false" @confirm="restoreProfile" />
    <ConfirmDialog v-if="restoreAction" title="恢复原图集中的动作？" :description="`将“${restoreAction.label}”恢复为原图集中的动作帧。`" confirm-label="恢复原图集" :busy="restoring" @cancel="restoreAction = null" @confirm="confirmActionRestore"><p class="pet-material-note">当前覆盖素材仍保留在本地，动作支持和右键菜单设置保持不变。</p><p v-if="restoreActionError" class="pet-error" role="alert">{{ restoreActionError }}</p></ConfirmDialog>
    <PetSetupWizard v-if="setupOpen" :initial-pet-id="setupPetId" @close="closeSetup" @changed="refreshFamily" @dirty-changed="setupDirty = $event" @busy-changed="setupBusy = $event" />
    <ConfirmDialog v-if="discardTarget" title="丢弃宠物草稿" :description="'将移除“' + discardTarget.display_name + '”草稿，素材会保留在本地恢复区。'" confirm-label="丢弃草稿" danger :busy="discarding" @cancel="discardTarget = null" @confirm="confirmDiscard"><p v-if="discardError" class="pet-error" role="alert">{{ discardError }}</p></ConfirmDialog>
  </section>
</template>
