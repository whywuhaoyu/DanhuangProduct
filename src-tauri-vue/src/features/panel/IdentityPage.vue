<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { Check, Pencil, RefreshCw } from "@lucide/vue";
import SpritePlayer from "../../components/SpritePlayer.vue";
import { runtimeApi } from "../../api/runtime";
import type { PetManifest, PetProfileInput, PetSummary, RuntimeSummary } from "../../types/runtime";

const props = defineProps<{ runtime: RuntimeSummary; manifest: PetManifest }>();
const emit = defineEmits<{ switched: [] }>();
const manifests = reactive<Record<string, PetManifest>>({});
const switching = ref("");
const saving = ref(false);
const message = ref("");
const form = reactive<PetProfileInput>({ pet_id: "", display_name: "", species: "", description: "" });

const readyPets = computed(() => props.runtime.pets.filter((pet) => pet.status === "ready"));

function resetForm(pet: PetSummary | null) {
  if (!pet) return;
  Object.assign(form, {
    pet_id: pet.id,
    display_name: pet.display_name,
    species: pet.species,
    description: pet.description,
  });
}

async function loadManifests() {
  for (const pet of readyPets.value) {
    try {
      manifests[pet.id] = pet.id === props.manifest.pet.id
        ? props.manifest
        : await runtimeApi.getPetManifest(pet.id);
    } catch {
      // A single incomplete pet does not block the family list.
    }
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
    message.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    switching.value = "";
  }
}

async function saveProfile() {
  saving.value = true;
  try {
    await runtimeApi.updatePetProfile({ ...form });
    message.value = "档案已保存";
    emit("switched");
  } catch (reason) {
    message.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    saving.value = false;
  }
}

watch(() => props.runtime.current_pet, resetForm, { immediate: true });
watch(() => props.manifest.pet.id, loadManifests);
onMounted(loadManifests);
</script>

<template>
  <div class="page-flow identity-page">
    <section class="content-section">
      <header class="section-heading">
        <div><span class="eyebrow">家人形象</span><h2>选择今天陪你的它</h2></div>
        <span class="status-pill status-pill--sage">{{ readyPets.length }} 个可用</span>
      </header>
      <div class="pet-family-grid">
        <article v-for="pet in readyPets" :key="pet.id" class="pet-family-item" :class="{ current: pet.id === runtime.current_pet_id }">
          <div class="family-sprite">
            <SpritePlayer v-if="manifests[pet.id]" :manifest="manifests[pet.id]" action-id="idle" :scale="0.48" loop />
            <span v-else>{{ pet.display_name.slice(0, 1) }}</span>
          </div>
          <div class="family-copy"><strong>{{ pet.display_name }}</strong><span>{{ pet.species }} · {{ pet.supported_action_count }} 个动作</span></div>
          <button v-if="pet.id !== runtime.current_pet_id" class="button ghost" type="button" :disabled="switching === pet.id" @click="switchPet(pet)">
            <RefreshCw :size="15" />{{ switching === pet.id ? "切换中" : "切换" }}
          </button>
          <span v-else class="current-mark"><Check :size="15" />当前陪伴</span>
        </article>
      </div>
    </section>

    <section class="content-section profile-editor">
      <header class="section-heading"><div><span class="eyebrow">当前档案</span><h2>它在产品里的名字和故事</h2></div><Pencil :size="20" /></header>
      <form class="profile-form" @submit.prevent="saveProfile">
        <div class="form-row">
          <label class="field"><span>名字</span><input v-model="form.display_name" maxlength="32" /></label>
          <label class="field"><span>种类</span><input v-model="form.species" maxlength="40" /></label>
        </div>
        <label class="field"><span>一句介绍</span><textarea v-model="form.description" rows="4" maxlength="500" /></label>
        <footer class="form-footer">
          <span>{{ message }}</span>
          <button class="button primary" type="submit" :disabled="saving">{{ saving ? "保存中" : "保存档案" }}</button>
        </footer>
      </form>
    </section>
  </div>
</template>
