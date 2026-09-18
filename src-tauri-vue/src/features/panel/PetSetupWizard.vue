<script setup lang="ts">
import AppSelect from "../../components/AppSelect.vue";
import { computed, reactive, ref, watch } from "vue";
import { Check, ImagePlus, LoaderCircle, Plus, Upload } from "@lucide/vue";
import ModalDialog from "../../components/ModalDialog.vue";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import type { AssetImportRequest, CreatePetDraftInput, PetSetupStatus } from "../../types/runtime";
import { categorySubtypes, categoryTypes, petCategoryGroups } from "./petCategories";

const props = defineProps<{ initialPetId?: string | null }>();
const emit = defineEmits<{ close: []; changed: [] }>();

const form = reactive<CreatePetDraftInput>({
  display_name: "", species: "", description: "",
  category_group: "real_animal", category: "canine", category_subtype: "small_dog", category_detail: "小型犬",
});
const setup = ref<PetSetupStatus | null>(null);
const step = ref(1);
const pending = ref("");
const loading = ref(false);
const error = ref("");
const feedback = ref("");

const basicActions = [
  { id: "idle", label: "待机", frames: "6 帧" },
  { id: "running-right", label: "向右跑", frames: "8 帧" },
  { id: "running-left", label: "向左跑", frames: "8 帧" },
  { id: "waving", label: "挥爪", frames: "4 帧" },
  { id: "jumping", label: "跳一下", frames: "5 帧" },
] as const;

const managingExisting = ref(false);
const setupSteps = ["资料", "主形象", "参考图", "基础动作", "完成"] as const;

const actionProgress = computed(() =>
  setup.value ? `${setup.value.basic_action_count}/${setup.value.required_basic_action_count}` : "0/5",
);
const typeOptions = computed(() => categoryTypes(form.category_group));
const subtypeOptions = computed(() => categorySubtypes(form.category));

async function loadSetup(petId: string) {
  loading.value = true;
  error.value = "";
  try {
    setup.value = await runtimeApi.getPetSetupStatus(petId);
    form.display_name = setup.value.pet.display_name;
    form.species = setup.value.pet.species;
    form.description = setup.value.pet.description;
    form.category_group = setup.value.pet.category_group || "other";
    form.category = setup.value.pet.category || "custom";
    form.category_subtype = setup.value.pet.category_subtype || "other";
    form.category_detail = setup.value.pet.category_detail || "未知/自定义";
    managingExisting.value = setup.value.pet.status === "ready";
    step.value = managingExisting.value ? 2 : setup.value.ready_for_activation ? 5 : setup.value.has_identity ? 3 : 2;
  } catch (reason) {
    error.value = toUserFacingError(reason, "无法读取这个宠物草稿。");
  } finally {
    loading.value = false;
  }
}

async function createDraft() {
  if (loading.value) return;
  loading.value = true;
  error.value = "";
  try {
    if (setup.value) {
      await runtimeApi.updatePetProfile({ pet_id: setup.value.pet.id, ...form });
      setup.value = await runtimeApi.getPetSetupStatus(setup.value.pet.id);
      feedback.value = "资料已更新。";
    } else {
      setup.value = await runtimeApi.createPetDraft({ ...form });
      feedback.value = "草稿已创建，接下来添加主形象。";
    }
    step.value = 2;
    emit("changed");
  } catch (reason) {
    error.value = toUserFacingError(reason, "宠物草稿没有创建成功，请重试。");
  } finally {
    loading.value = false;
  }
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

async function activateAndClose() {
  if (!setup.value?.ready_for_activation || loading.value) return;
  loading.value = true;
  error.value = "";
  try {
    await runtimeApi.switchPet(setup.value.pet.id);
    emit("changed");
    emit("close");
  } catch (reason) {
    error.value = toUserFacingError(reason, "宠物已经准备好，但切换没有完成，请重试。");
  } finally {
    loading.value = false;
  }
}

async function importAsset(request: AssetImportRequest, key: string) {
  if (!setup.value || pending.value) return;
  pending.value = key;
  error.value = "";
  feedback.value = "";
  try {
    const assets = await runtimeApi.pickAndImportAssets(request);
    const first = assets[0];
    feedback.value = first
      ? `${first.qa_status}${first.warnings.length ? ` ${first.warnings.join(" ")}` : ""}`
      : "未选择素材，草稿没有变化。";
    setup.value = await runtimeApi.getPetSetupStatus(setup.value.pet.id);
    if (setup.value.ready_for_activation && !managingExisting.value) step.value = 5;
    emit("changed");
  } catch (reason) {
    error.value = toUserFacingError(reason, "素材没有导入成功，请检查文件后重试。");
  } finally {
    pending.value = "";
  }
}

function importIdentity() {
  if (!setup.value) return;
  void importAsset({ pet_id: setup.value.pet.id, kind: "identity" }, "identity");
}

function importReferences() {
  if (!setup.value) return;
  void importAsset({ pet_id: setup.value.pet.id, kind: "reference" }, "reference");
}

function importAction(action: (typeof basicActions)[number]) {
  if (!setup.value) return;
  void importAsset(
    { pet_id: setup.value.pet.id, kind: "action", action_id: action.id },
    `action-${action.id}`,
  );
}

function close() {
  if (!loading.value && !pending.value) emit("close");
}

watch(
  () => props.initialPetId,
  (petId) => {
    setup.value = null;
    error.value = "";
    feedback.value = "";
    step.value = 1;
    if (petId) void loadSetup(petId);
  },
  { immediate: true },
);
</script>

<template>
  <ModalDialog :title="setup?.pet.display_name || '让新的家人来到桌面'" description="五步完成资料、形象、参考图、基础动作与播放检查" :busy="loading || Boolean(pending)" wide @close="close">

      <ol class="setup-stepper" aria-label="创建步骤">
        <li v-for="(item, index) in setupSteps" :key="item" :class="{ active: step === index + 1, complete: step > index + 1 }">
          <i>{{ step > index + 1 ? "✓" : index + 1 }}</i><span>{{ item }}</span>
        </li>
      </ol>

      <p v-if="error" class="inline-alert">{{ error }}</p>
      <p v-else-if="feedback" class="inline-success">{{ feedback }}</p>

      <section v-if="loading" class="setup-loading"><LoaderCircle :size="20" />正在读取草稿...</section>

      <form v-else-if="step === 1" class="setup-form" @submit.prevent="createDraft">
        <label class="field"><span>名字</span><input v-model="form.display_name" maxlength="32" placeholder="例如：蛋黄" autofocus /></label>
        <div class="form-row">
          <label class="field"><span>种类</span><input v-model="form.species" maxlength="40" placeholder="例如：小狗" /></label>
          <span class="setup-field-note">以后可在档案里修改</span>
        </div>
        <div class="form-row category-row">
          <label class="field"><span>大类</span><AppSelect label="大类" :model-value="form.category_group" @update:model-value="changeGroup" :options="petCategoryGroups" /></label>
          <label class="field"><span>类别</span><AppSelect label="类别" :model-value="form.category" @update:model-value="changeCategory" :options="typeOptions" /></label>
          <label class="field"><span>细分</span><AppSelect label="细分" :model-value="form.category_subtype" @update:model-value="changeSubtype" :options="subtypeOptions" /></label>
        </div>
        <label class="field"><span>一句介绍</span><textarea v-model="form.description" rows="4" maxlength="500" placeholder="写下它的性格或来历" /></label>
        <footer class="setup-footer"><button class="button primary" type="submit" :disabled="!form.display_name.trim() || loading"><Plus :size="16" />{{ setup ? "保存并继续" : "创建草稿" }}</button></footer>
      </form>

      <section v-else-if="step === 2 && setup" class="setup-stage">
        <div class="setup-stage-copy"><strong>主形象</strong><span>{{ setup.has_identity ? "已通过图片检查" : "还没有主形象" }}</span></div>
        <button class="button primary" type="button" :disabled="Boolean(pending)" @click="importIdentity"><Upload :size="16" />{{ pending === "identity" ? "导入中" : setup.has_identity ? "替换主形象" : "选择主形象" }}</button>
        <footer class="setup-footer"><button class="button ghost" type="button" @click="step = 1">上一步</button><button class="button primary" type="button" :disabled="!setup.has_identity && !managingExisting" @click="step = 3">继续</button></footer>
      </section>

      <section v-else-if="step === 3 && setup" class="setup-stage">
        <div class="setup-stage-copy"><strong>参考图</strong><span>已添加 {{ setup.reference_count }} 张</span></div>
        <button class="button ghost" type="button" :disabled="Boolean(pending)" @click="importReferences"><ImagePlus :size="16" />{{ pending === "reference" ? "导入中" : "添加参考图" }}</button>
        <footer class="setup-footer"><button class="button ghost" type="button" @click="step = 2">上一步</button><button class="button primary" type="button" @click="step = 4">继续</button></footer>
      </section>

      <section v-else-if="step === 4 && setup" class="setup-stage">
        <div class="setup-stage-copy"><strong>五个基础动作</strong><span>已通过 {{ actionProgress }} 项</span></div>
        <div class="setup-action-grid">
          <button v-for="action in basicActions" :key="action.id" type="button" :disabled="Boolean(pending)" @click="importAction(action)">
            <span><strong>{{ action.label }}</strong><small>{{ action.frames }}</small></span>
            <LoaderCircle v-if="pending === `action-${action.id}`" class="spinning" :size="17" />
            <Check v-else-if="setup.completed_basic_actions.includes(action.id)" :size="17" />
            <Upload v-else :size="16" />
          </button>
        </div>
        <p class="setup-hint">动作条：PNG 或 WebP，单帧 192×208 像素。</p>
        <footer class="setup-footer"><button class="button ghost" type="button" @click="step = 3">上一步</button><button class="button primary" type="button" :disabled="!setup.ready_for_activation" @click="step = 5">检查完成</button></footer>
      </section>

      <section v-else-if="setup" class="setup-stage setup-complete">
        <span class="setup-complete-mark"><Check :size="25" /></span>
        <div class="setup-stage-copy"><strong>可以开始陪伴了</strong><span>{{ setup.qa_status }}</span></div>
        <footer class="setup-footer"><button class="button ghost" type="button" @click="step = 4">返回调整</button><button class="button ghost" type="button" @click="close">{{ managingExisting ? "完成" : "稍后切换" }}</button><button class="button primary" type="button" @click="activateAndClose"><Check :size="16" />立即开始陪伴</button></footer>
      </section>
  </ModalDialog>
</template>
