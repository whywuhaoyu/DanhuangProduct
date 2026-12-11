<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { UserRound } from "@lucide/vue";
import ModalDialog from "../../components/ModalDialog.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import PetCategoryFields from "./PetCategoryFields.vue";
import type { MaterialPet } from "./materialPrompts";
import { aiToolsApi, type PetClassification, type PetRole } from "../../api/aiTools";
import type { PetSummary } from "../../types/runtime";
import { toUserFacingError } from "../../composables/userError";
import "./ai-workspace.css";
import "./material-tools.css";

const props = defineProps<{ pet: PetSummary; currentPetId: string }>();
const emit = defineEmits<{ close: []; saved: []; dirtyChanged: [value: boolean]; busyChanged: [value: boolean] }>();
// 弹窗始终绑定打开时的宠物；保存时后端再次核对当前宠物。
const target = { ...props.pet };
const originalClassification: PetClassification = {
  category_group: target.category_group, category: target.category,
  category_subtype: target.category_subtype, category_detail: target.category_detail,
};
const classification = reactive<PetClassification>({ ...originalClassification });
const categoryModel = computed(() => ({ display_name: target.display_name, species: target.species, description: target.description, ...classification }));
const inferredClassification = computed(() => !classification.category_group && !classification.category && !classification.category_subtype);
function updateClassification(value: Partial<MaterialPet>) {
  for (const key of ["category_group", "category", "category_subtype", "category_detail"] as const) {
    if (typeof value[key] === "string") classification[key] = value[key];
  }
}
const draft = reactive<PetRole>({ pet_id: target.id, relationship: "", role_profile: "", background: "", personality: "", speech_style: "" });
const baseline = ref("");
const loading = ref(true);
const saving = ref(false);
const error = ref("");
const confirmDiscard = ref(false);
const classificationDirty = computed(() => JSON.stringify(classification) !== JSON.stringify(originalClassification));
const dirty = computed(() => !!baseline.value && (JSON.stringify(draft) !== baseline.value || classificationDirty.value));
const targetChanged = computed(() => props.currentPetId !== target.id);
const fields = [
  { id: "role_profile", label: "角色定位", placeholder: "描述它在你身边的角色" },
  { id: "background", label: "背景与经历", placeholder: "只填写你愿意用于陪伴对话的背景" },
  { id: "personality", label: "性格", placeholder: "例如：安静、好奇、有耐心" },
  { id: "speech_style", label: "说话方式", placeholder: "例如：简短、自然，不频繁追问" },
] as const;

async function load() {
  loading.value = true; error.value = "";
  try { Object.assign(draft, await aiToolsApi.role(target.id)); baseline.value = JSON.stringify(draft); }
  catch (reason) { error.value = toUserFacingError(reason, "角色资料读取失败，请重试。"); }
  finally { loading.value = false; }
}
function close() { if (saving.value) return; if (dirty.value) confirmDiscard.value = true; else emit("close"); }
async function save() {
  if (saving.value || loading.value || !baseline.value || !dirty.value || targetChanged.value) return;
  saving.value = true; error.value = "";
  try {
    await aiToolsApi.saveRole({
      ...draft,
      expected_role: JSON.parse(baseline.value) as PetRole,
      ...(classificationDirty.value ? { classification_change: { expected: { ...originalClassification }, value: { ...classification } } } : {}),
    });
    emit("saved"); emit("close");
  }
  catch (reason) { error.value = toUserFacingError(reason, "角色资料没有保存，请检查后重试。"); }
  finally { saving.value = false; }
}
onMounted(load);
watch(dirty, value => emit("dirtyChanged", value), { immediate: true });
watch([saving, confirmDiscard], ([working, confirming]) => emit("busyChanged", working || confirming), { flush: "sync" });
onBeforeUnmount(() => { emit("dirtyChanged", false); emit("busyChanged", false); });
</script>

<template>
  <ModalDialog class="pet-role-modal ai-settings-child" :title="`编辑角色资料（${target.display_name}）`" :busy="saving || confirmDiscard" :inert="confirmDiscard" @close="close">
    <template #title><span class="pet-role-title"><UserRound :size="20" />编辑角色资料（{{ target.display_name }}）</span></template>
    <p v-if="loading" class="ai-state" role="status">正在读取角色资料…</p>
    <template v-else>
      <p v-if="targetChanged" class="ai-inline-error" role="alert">当前宠物已切换，{{ target.display_name }}的草稿已保留。切回后可以保存；关闭时仍会确认是否放弃修改。</p>
      <p v-if="error" class="ai-inline-error" role="alert">{{ error }}</p>
      <button v-if="!baseline" class="s-button" type="button" @click="load">重新读取</button>
      <fieldset v-else class="pet-role-fields" :disabled="saving">
        <label>宠物名字<input :value="target.display_name" readonly /></label>
        <section class="pet-role-category" aria-label="宠物分类">
          <p class="ai-help">选择宠物资料中使用的分类；修改会同步到宠物资料与动作规则。</p>
          <p v-if="inferredClassification" class="ai-help">尚未保存分类，下方为根据宠物资料推测的选项；请选择并保存后生效。</p>
          <PetCategoryFields :model="categoryModel" :disabled="saving || targetChanged" @change="updateClassification" />
        </section>
        <label>和主人的关系<textarea v-model="draft.relationship" maxlength="2400" rows="2" placeholder="描述你和它的关系" /></label>
        <label v-for="field in fields" :key="field.id">{{ field.label }}<textarea v-model="draft[field.id]" :placeholder="field.placeholder" maxlength="2400" rows="3" /></label>
        <p class="ai-help">保存到本机，仅对{{ target.display_name }}生效；开启 AI 聊天后，这些资料会用于当前服务的对话上下文。</p>
      </fieldset>
    </template>
    <template #footer><span class="ai-role-status" role="status">{{ saving ? '正在保存…' : dirty ? '有未保存修改' : '' }}</span><button class="s-button" type="button" :disabled="saving" @click="close">取消</button><button class="s-button primary" type="button" :disabled="saving || loading || !dirty || targetChanged" @click="save">{{ saving ? '保存中' : '保存角色资料' }}</button></template>
  </ModalDialog>
  <ConfirmDialog v-if="confirmDiscard" class="ai-settings-grandchild" title="放弃未保存的角色资料？" :description="`关闭后，${target.display_name}的这次修改不会保存。`" confirm-label="放弃修改" @cancel="confirmDiscard = false" @confirm="emit('close')" />
</template>
