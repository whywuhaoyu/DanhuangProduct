<script setup lang="ts">
import AppSelect from "../../components/AppSelect.vue";
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { Check, Pencil, Plus, RefreshCw, Trash2 } from "@lucide/vue";
import SpritePlayer from "../../components/SpritePlayer.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import PetSetupWizard from "./PetSetupWizard.vue";
import { categorySubtypes, categoryTypes, petCategoryGroups } from "./petCategories";
import { runtimeApi } from "../../api/runtime";
import { pushToast } from "../../composables/feedback";
import { toUserFacingError } from "../../composables/userError";
import type { PetManifest, PetProfileInput, PetSummary, RuntimeSummary } from "../../types/runtime";

const props = defineProps<{ runtime: RuntimeSummary; manifest: PetManifest | null }>();
const emit = defineEmits<{ switched: []; dirtyChanged: [value: boolean] }>();
const manifests = reactive<Record<string, PetManifest>>({});
const switching = ref("");
const saving = ref(false);
const message = ref("");
const setupOpen = ref(false);
const setupPetId = ref<string | null>(null);
const discardTarget = ref<PetSummary | null>(null);
const discarding = ref(false);
const manifestErrors = reactive<Record<string, string>>({});
const form = reactive<PetProfileInput>({
  pet_id: "", display_name: "", species: "", description: "",
  category_group: "other", category: "custom", category_subtype: "other", category_detail: "未知/自定义",
});

const baseline = ref<Record<string, unknown>>({});
const profileDirty = computed(() => Object.keys(baseline.value).some(key => (form as unknown as Record<string, unknown>)[key] !== baseline.value[key]));
const pendingPet = ref<PetSummary | null>(null);
function requestSwitch(pet: PetSummary) {
  if (profileDirty.value) pendingPet.value = pet;
  else void switchPet(pet);
}
async function discardAndSwitch() {
  const pet = pendingPet.value;
  pendingPet.value = null;
  if (pet) await switchPet(pet);
}
const readyPets = computed(() => props.runtime.pets.filter((pet) => pet.status === "ready"));
const draftPets = computed(() => props.runtime.pets.filter((pet) => pet.status === "draft"));
const typeOptions = computed(() => categoryTypes(form.category_group));
const subtypeOptions = computed(() => categorySubtypes(form.category));

function resetForm(pet: PetSummary | null) {
  if (!pet) return;
  Object.assign(form, {
    pet_id: pet.id,
    display_name: pet.display_name,
    species: pet.species,
    description: pet.description,
    category_group: pet.category_group || "other",
    category: pet.category || "custom",
    category_subtype: pet.category_subtype || "other",
    category_detail: pet.category_detail || "未知/自定义",
  });
  baseline.value = { ...form };
}

function changeGroup(value: string) {
  form.category_group = value;
  form.category = categoryTypes(form.category_group)[0]?.id ?? "custom";
  changeCategory();
}

function changeCategory(value?: string) {
  if (value !== undefined) form.category = value;
  const first = categorySubtypes(form.category)[0];
  form.category_subtype = first?.id ?? "other";
  form.category_detail = first?.label ?? "未知/自定义";
}

function changeSubtype(value: string) {
  form.category_subtype = value;
  form.category_detail = categorySubtypes(form.category).find((item) => item.id === form.category_subtype)?.label ?? "未知/自定义";
}

async function loadManifests() {
  for (const pet of readyPets.value) {
    try {
      manifestErrors[pet.id] = "";
      manifests[pet.id] = pet.id === props.manifest?.pet.id
        ? props.manifest
        : await runtimeApi.getPetManifest(pet.id);
    } catch (reason) {
      manifestErrors[pet.id] = toUserFacingError(reason, "素材无法加载");
    }
  }
}

async function retryManifest(pet: PetSummary) {
  manifestErrors[pet.id] = "";
  try {
    manifests[pet.id] = await runtimeApi.getPetManifest(pet.id);
  } catch (reason) {
    manifestErrors[pet.id] = toUserFacingError(reason, "素材仍然无法加载");
  }
}

async function switchPet(pet: PetSummary) {
  if (pet.id === props.runtime.current_pet_id) return;
  switching.value = pet.id;
  message.value = "";
  try {
    await runtimeApi.switchPet(pet.id);
    message.value = `已切换为${pet.display_name}`;
    emit("switched");
  } catch (reason) {
    message.value = toUserFacingError(reason, "宠物没有切换成功，请重试。");
  } finally {
    switching.value = "";
  }
}

async function confirmDiscard() {
  if (!discardTarget.value) return;
  discarding.value = true;
  try {
    await runtimeApi.discardPetDraft(discardTarget.value.id);
    pushToast(`已丢弃“${discardTarget.value.display_name}”草稿，素材已移入本地恢复区`, "success");
    discardTarget.value = null;
    emit("switched");
  } catch (reason) {
    pushToast(toUserFacingError(reason, "草稿未能丢弃，请重试"), "error");
  } finally {
    discarding.value = false;
  }
}

async function saveProfile() {
  saving.value = true;
  try {
    await runtimeApi.updatePetProfile({ ...form });
    baseline.value = { ...form };
    message.value = "档案已保存";
    emit("switched");
  } catch (reason) {
    message.value = toUserFacingError(reason, "档案没有保存成功，请重试。");
  } finally {
    saving.value = false;
  }
}

function openSetup(petId: string | null = null) {
  setupPetId.value = petId;
  setupOpen.value = true;
}

function closeSetup() {
  setupOpen.value = false;
  setupPetId.value = null;
}

function refreshFamily() {
  emit("switched");
}

watch(() => props.runtime.current_pet, pet => {
  if (!pet) return;
  if (pet.id !== form.pet_id) { resetForm(pet); return; }
  const unsaved = Object.fromEntries(Object.entries(form).filter(([key, value]) => value !== baseline.value[key]));
  resetForm(pet);
  Object.assign(form, unsaved);
}, { immediate: true });
watch(profileDirty, value => emit("dirtyChanged", value), { immediate: true });
onBeforeUnmount(() => emit("dirtyChanged", false));
watch(() => props.manifest?.pet.id, loadManifests);
onMounted(loadManifests);
</script>

<template>
  <div class="page-flow identity-page">
    <section class="content-section">
      <header class="section-heading">
        <div><span class="eyebrow">家人形象</span><h2>选择今天陪你的它</h2></div>
        <div class="section-actions"><span class="status-pill status-pill--sage">{{ readyPets.length }} 个可用</span><button class="button primary" type="button" @click="openSetup()"><Plus :size="16" />创建宠物</button></div>
      </header>
      <div v-if="!readyPets.length && !draftPets.length" class="empty-state compact-empty">
        <strong>还没有桌面伙伴</strong>
        <span>创建第一位宠物后，形象和动作会保存在它自己的数据目录。</span>
        <button class="button primary" type="button" @click="openSetup()"><Plus :size="16" />创建宠物</button>
      </div>
      <div class="pet-family-grid">
        <article v-for="pet in readyPets" :key="pet.id" class="pet-family-item" :class="{ current: pet.id === runtime.current_pet_id }">
          <div class="family-sprite">
            <SpritePlayer v-if="manifests[pet.id]" :manifest="manifests[pet.id]" action-id="idle" :scale="0.48" loop />
            <button v-else class="asset-retry" type="button" @click="retryManifest(pet)">
              <RefreshCw :size="15" /><span>{{ manifestErrors[pet.id] || "加载素材" }}</span>
            </button>
          </div>
          <div class="family-copy"><strong>{{ pet.display_name }}</strong><span>{{ pet.category_detail || pet.species }} · {{ pet.supported_action_count }} 个动作</span></div>
          <button v-if="pet.id !== runtime.current_pet_id" class="button ghost" type="button" :disabled="switching === pet.id" @click="requestSwitch(pet)">
            <RefreshCw :size="15" />{{ switching === pet.id ? "切换中" : "切换" }}
          </button>
          <span v-else class="current-mark"><Check :size="15" />当前陪伴</span>
          <button class="button ghost" type="button" @click="openSetup(pet.id)">管理素材</button>
        </article>
      </div>
      <div v-if="draftPets.length" class="draft-pet-list">
        <article v-for="pet in draftPets" :key="pet.id" class="draft-pet-item">
          <div><strong>{{ pet.display_name }}</strong><span>{{ pet.species }} · 还在准备素材</span></div>
          <div class="draft-pet-actions">
            <button class="button ghost" type="button" @click="openSetup(pet.id)">继续准备</button>
            <button class="icon-button danger" type="button" title="丢弃草稿" :aria-label="`丢弃${pet.display_name}草稿`" @click="discardTarget = pet"><Trash2 :size="16" /></button>
          </div>
        </article>
      </div>
    </section>

    <section v-if="runtime.current_pet" class="content-section profile-editor">
      <header class="section-heading"><div><span class="eyebrow">当前档案</span><h2>它在产品里的名字和故事</h2></div><Pencil :size="20" /></header>
      <form class="profile-form" @submit.prevent="saveProfile">
        <div class="form-row">
          <label class="field"><span>名字</span><input v-model="form.display_name" maxlength="32" /></label>
          <label class="field"><span>种类</span><input v-model="form.species" maxlength="40" /></label>
        </div>
        <div class="form-row category-row">
          <label class="field"><span>大类</span><AppSelect label="大类" :model-value="form.category_group" @update:model-value="changeGroup" :options="petCategoryGroups" /></label>
          <label class="field"><span>类别</span><AppSelect label="类别" :model-value="form.category" @update:model-value="changeCategory" :options="typeOptions" /></label>
          <label class="field"><span>细分</span><AppSelect label="细分" :model-value="form.category_subtype" @update:model-value="changeSubtype" :options="subtypeOptions" /></label>
        </div>
        <label class="field"><span>一句介绍</span><textarea v-model="form.description" rows="4" maxlength="500" /></label>
        <footer class="form-footer">
          <span>{{ message || (profileDirty ? "有未保存修改" : "") }}</span>
          <button class="button primary" type="submit" :disabled="saving">{{ saving ? "保存中" : "保存档案" }}</button>
        </footer>
      </form>
    </section>
    <ConfirmDialog v-if="pendingPet" title="放弃未保存的宠物资料？" description="切换宠物后，当前资料修改不会保留。" confirm-label="放弃并切换" @cancel="pendingPet = null" @confirm="discardAndSwitch" />
    <PetSetupWizard v-if="setupOpen" :initial-pet-id="setupPetId" @close="closeSetup" @changed="refreshFamily" />
    <ConfirmDialog
      v-if="discardTarget"
      title="丢弃宠物草稿"
      :description="`将从宠物列表移除“${discardTarget.display_name}”。已导入素材会移入本地恢复区，不会影响现有宠物。`"
      confirm-label="丢弃草稿"
      danger
      :busy="discarding"
      @cancel="discardTarget = null"
      @confirm="confirmDiscard"
    />
  </div>
</template>
