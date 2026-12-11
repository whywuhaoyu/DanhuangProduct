<script setup lang="ts">
import { computed, ref } from "vue";
import AppSelect from "../../components/AppSelect.vue";
import { categorySubtypes, categoryTypes, petCategoryGroups } from "./petCategories";
import { materialPresets, materialPresetId, presetFor, searchMaterialPresets, type MaterialPet } from "./materialPrompts";
const props = defineProps<{ model: MaterialPet; disabled?: boolean }>();
const emit = defineEmits<{ change: [value: Partial<MaterialPet>] }>();
const search = ref("");
const preset = computed(() => presetFor(props.model));
const matches = computed(() => search.value.trim() ? searchMaterialPresets(search.value) : []);
const types = computed(() => categoryTypes(preset.value.group_id));
const subtypes = computed(() => categorySubtypes(preset.value.category));
function selectSubtype(id: string) {
  const next = materialPresets[id];
  if (!next) return;
  // 分类标签可以跟随选择，自由补充的特征不能被分类切换覆盖。
  const detail = !props.model.category_detail.trim() || props.model.category_detail === preset.value.label ? next.label : props.model.category_detail;
  emit("change", { category_group: next.group_id, category: next.category, category_subtype: id, category_detail: detail });
  search.value = "";
}
function selectCategory(id: string) { selectSubtype(categorySubtypes(id)[0]?.id || "other"); }
</script>
<template>
  <div class="pet-material-category">
    <span class="pet-material-field-title">外观形态分类 <small>大组 / 类别 / 细分</small></span>
    <div class="pet-material-category-row">
      <AppSelect variant="stitch" label="外观大组" :disabled="disabled" :model-value="preset.group_id" :options="petCategoryGroups" @update:model-value="selectCategory(categoryTypes($event)[0]?.id || 'custom')" />
      <AppSelect variant="stitch" label="外观类别" :disabled="disabled" :model-value="preset.category" :options="types" @update:model-value="selectCategory" />
      <AppSelect variant="stitch" label="外观细分" :disabled="disabled" :model-value="materialPresetId(model)" :options="subtypes" @update:model-value="selectSubtype" />
    </div>
    <label><span>搜索细分名称或示例</span><input v-model="search" :disabled="disabled" placeholder="例如：垂耳、鹦鹉、机器人" autocomplete="off" /></label>
    <div v-if="search.trim()" class="pet-material-category-results" aria-label="分类搜索结果"><button v-for="item in matches" :key="item.id" class="pet-button" type="button" :disabled="disabled" :title="item.description" @click="selectSubtype(item.id)">{{ item.label }}<span>{{ item.description }}</span></button><p v-if="!matches.length">没有匹配分类，可以保留当前分类并填写自定义特征。</p></div>
    <label><span>细分特征补充 <small>自由输入不会随分类重置</small></span><input :value="model.category_detail" :disabled="disabled" maxlength="120" placeholder="颜色、花纹、耳朵、尾巴或配饰" @input="emit('change', { category_detail: ($event.target as HTMLInputElement).value })" /></label>
    <div class="pet-material-category-summary"><strong>体态与运动简述</strong><p>{{ preset.body_profile }}；{{ preset.movement }}</p></div>
  </div>
</template>
