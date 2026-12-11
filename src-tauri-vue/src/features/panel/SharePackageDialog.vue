<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref } from "vue";
import { LoaderCircle, Search } from "@lucide/vue";
import ModalDialog from "../../components/ModalDialog.vue";
import { sharePackageApi, type SharePackageOptions, type SharePackagePreview, type SharePackageResult } from "../../api/sharePackage";
import { toUserFacingError } from "../../composables/userError";
import "./share-package.css";

const emit = defineEmits<{ close: [] }>();
const options = ref<SharePackageOptions | null>(null);
const selected = reactive<Record<string, boolean>>({});
const identities = reactive<Record<string, boolean>>({});
const search = ref("");
const pending = ref<SharePackagePreview | null>(null);
const finalConfirm = ref(false);
const busy = ref("");
const error = ref("");
const status = ref("");
const exported = ref<SharePackageResult | null>(null);
let mounted = true;
const visiblePets = computed(() => (options.value?.pets || []).filter(pet => pet.display_name.toLocaleLowerCase().includes(search.value.trim().toLocaleLowerCase())));
const chosen = computed(() => (options.value?.pets || []).filter(pet => pet.selectable && selected[pet.pet_id]));
const identityCount = computed(() => chosen.value.filter(pet => identities[pet.pet_id] && pet.has_identity).length);
const summaryNames = computed(() => pending.value?.pets.map(pet => pet.display_name).join("、") || "");
const excludes = "参考照片、聊天、故事、角色提示词、陪伴记录、提醒、密钥、日志和本机目录";
function selectionChanged(petId: string) { if (!selected[petId]) identities[petId] = false; }
function selectAll(value: boolean) {
  for (const pet of options.value?.pets || []) {
    selected[pet.pet_id] = pet.selectable && value;
    if (!value) identities[pet.pet_id] = false;
  }
}
async function discard() {
  const token = pending.value?.token; pending.value = null; finalConfirm.value = false;
  if (token) await sharePackageApi.cancel(token).catch(() => {});
}
async function close() {
  if (busy.value) return;
  await discard(); emit("close");
}
async function back() {
  if (busy.value) return;
  await discard(); status.value = "已返回选择；再次制作需重新预览并完成两次确认。";
}
async function preview() {
  if (busy.value || !chosen.value.length || !options.value?.supported) return;
  busy.value = "preview"; error.value = ""; status.value = ""; exported.value = null;
  try {
    const prepared = await sharePackageApi.prepare(chosen.value.map(pet => ({ pet_id: pet.pet_id, include_identity: Boolean(identities[pet.pet_id] && pet.has_identity) })));
    if (!mounted) { await sharePackageApi.cancel(prepared.token).catch(() => {}); return; }
    pending.value = prepared;
  } catch (reason) { if (mounted) error.value = toUserFacingError(reason, "无法准备便携包，请检查宠物资料后重试。"); }
  finally { if (mounted) busy.value = ""; }
}
async function firstConfirmation() {
  const current = pending.value;
  if (!current || busy.value) return;
  busy.value = "confirm"; error.value = "";
  try { await sharePackageApi.confirm(current.token, 1); if (mounted) finalConfirm.value = true; }
  catch (reason) { if (mounted) { await discard(); error.value = toUserFacingError(reason, "确认已失效，请重新预览。"); } }
  finally { if (mounted) busy.value = ""; }
}
async function save() {
  const current = pending.value;
  if (!current || busy.value || !finalConfirm.value) return;
  busy.value = "export"; error.value = "";
  try {
    await sharePackageApi.confirm(current.token, 2);
    const result = await sharePackageApi.export(current.token);
    if (!mounted) return;
    exported.value = result.saved ? result : null;
    status.value = result.saved ? `已制作 ${result.pet_count} 只宠物的 Windows 便携包；尚未上传或验证接收方运行。` : "已取消保存，未创建便携包；再次制作需重新预览。";
    await discard();
  } catch (reason) { if (mounted) { await discard(); error.value = toUserFacingError(reason, "便携包没有制作完成，请重新预览。"); } }
  finally { if (mounted) busy.value = ""; }
}
function sizeLabel(bytes: number) { return `${(bytes / 1024 / 1024).toFixed(1)} MiB`; }
onMounted(async () => {
  busy.value = "load";
  try {
    const value = await sharePackageApi.options(); if (!mounted) return; options.value = value;
    const first = value.pets.find(pet => pet.selectable); if (first) selected[first.pet_id] = true;
  } catch (reason) { if (mounted) error.value = toUserFacingError(reason, "宠物列表无法读取。"); }
  finally { if (mounted) busy.value = ""; }
});
onBeforeUnmount(() => { mounted = false; if (pending.value) void sharePackageApi.cancel(pending.value.token).catch(() => {}); });
</script>

<template>
  <Teleport to="body">
  <ModalDialog class="share-package-dialog" :inert="finalConfirm || undefined" :title="pending ? '核对便携包范围' : '制作 Windows 便携包'" description="把选定宠物和当前程序放入一个本机 ZIP。" :busy="Boolean(busy)" wide @close="close">
    <div class="share-package-body">
      <p class="share-package-note">解压后通过启动入口运行；接收方须安装 WebView2 Runtime。</p>
      <p v-if="busy === 'load'" class="share-package-feedback" role="status"><LoaderCircle :size="16" class="spin" />正在读取宠物列表…</p>
      <template v-else-if="!pending">
        <p v-if="options && !options.supported" class="share-package-note" role="status">{{ options.unavailable_reason }}</p>
        <section class="share-package-selection">
          <header><h3>选择宠物</h3><span>共 {{ options?.pets.length || 0 }} 只</span></header>
          <div class="share-package-search"><label><Search :size="17" /><input v-model="search" type="search" placeholder="搜索名称…" aria-label="搜索宠物名称" :disabled="Boolean(busy)" /></label><button type="button" class="button ghost" :disabled="Boolean(busy) || !options?.pets.some(pet => pet.selectable)" @click="selectAll(true)">全选可用</button><button type="button" class="button ghost" :disabled="Boolean(busy) || !chosen.length" @click="selectAll(false)">清空</button></div>
          <div class="share-package-pets" :inert="Boolean(busy) || undefined">
            <div v-for="pet in visiblePets" :key="pet.pet_id" class="share-package-pet" :class="{ unavailable: !pet.selectable }">
              <label class="share-package-pet-select"><input v-model="selected[pet.pet_id]" type="checkbox" :disabled="!pet.selectable || Boolean(busy)" @change="selectionChanged(pet.pet_id)" /><strong :title="pet.display_name">{{ pet.display_name }}</strong><span class="share-package-badge">{{ pet.selectable ? `${pet.action_count} 个动作` : pet.reason }}</span><span v-if="pet.has_identity" class="share-package-badge">有主图</span></label>
              <label v-if="pet.selectable && pet.has_identity" class="share-package-identity"><input v-model="identities[pet.pet_id]" type="checkbox" :disabled="!selected[pet.pet_id] || Boolean(busy)" />附带主图</label><span v-else class="share-package-muted">{{ pet.selectable ? '无主图' : '不可包含' }}</span>
            </div>
            <p v-if="!visiblePets.length" class="share-package-empty">{{ options?.pets.length ? '没有匹配的宠物' : '暂无宠物，请先创建并完成基础动作。' }}</p>
          </div>
        </section>
      </template>
      <template v-else>
        <section class="share-package-selection">
          <header><h3>{{ pending.version }} · Windows {{ pending.architecture }}</h3><span>{{ pending.pet_count }} 只宠物</span></header>
          <p>原素材 {{ pending.asset_count }} 个 · 程序与素材共 {{ sizeLabel(pending.uncompressed_bytes) }}（压缩前）</p>
          <div class="share-package-preview-list"><div v-for="(pet, index) in pending.pets" :key="index"><span><strong>{{ pet.display_name }}</strong><small>{{ pet.action_count }} 个动作</small></span><span>{{ pet.includes_identity ? '包含主图 1 张' : '不含主图' }}</span></div></div>
          <p>范围预览有效期 {{ Math.floor(pending.expires_seconds / 60) }} 分钟。资料或文件变化后需重新核对。</p>
        </section>
        <p v-if="pending.identity_count" class="share-package-warning">本包将包含 {{ pending.identity_count }} 张主图；主图可能是真实照片，请确认愿意分享。</p>
        <ul class="share-package-warnings"><li v-for="warning in pending.warnings" :key="warning">{{ warning }}</li></ul>
      </template>
      <div class="share-package-scope"><p><strong>默认包含</strong><span>程序、原图集与已登记动作条、宠物名称与动作标签、安全默认设置、启动入口与说明</span></p><p><strong>默认排除</strong><span>{{ excludes }}</span></p><p class="share-package-muted">主图仅按勾选项包含；全部文件只写到所选本机位置，不自动上传。分类和自由描述不复制。</p></div>
      <p v-if="status" class="share-package-feedback" role="status">{{ status }}</p>
      <div v-if="exported" class="share-package-receipt"><strong>{{ exported.file_name }}</strong><span>{{ sizeLabel(exported.byte_count || 0) }}</span><p>SHA-256：{{ exported.sha256 }}</p></div>
      <p v-if="error" class="share-package-error" role="alert">{{ error }}</p>
    </div>
    <template #footer><span class="share-package-counter">已选 {{ pending?.pet_count ?? chosen.length }} 只 · 主图 {{ pending?.identity_count ?? identityCount }} 张</span><div><button type="button" class="button ghost" :disabled="Boolean(busy)" @click="pending ? back() : close()">{{ pending ? '返回修改' : '取消' }}</button><button type="button" class="button primary" :disabled="Boolean(busy) || (!pending && (!chosen.length || !options?.supported))" @click="pending ? firstConfirmation() : preview()"><LoaderCircle v-if="busy && busy !== 'load'" :size="16" class="spin" />{{ busy === 'preview' ? '正在核对…' : pending ? '范围正确，继续' : '预览范围' }}</button></div></template>
  </ModalDialog>
  <ModalDialog v-if="finalConfirm && pending" class="share-package-final" title="确认制作此便携包？" description="再次核对选定宠物和主图范围。" :busy="Boolean(busy)" @close="back">
    <div class="share-package-final-body"><div class="share-package-selection"><p><strong>已选宠物：</strong>{{ summaryNames }}</p><p><strong>附带主图：</strong>{{ pending.identity_count }} 张{{ pending.identity_count ? '（主图可能是真实照片，请确认愿意分享）' : '（未附带主图）' }}</p><p class="share-package-muted">全部排除：{{ excludes }}。</p></div><p>确认后选择本机保存位置；取消文件选择不会生成包。素材如果发生变化，需要重新核对。</p><p class="share-package-warning">本次只新建便携包 ZIP，不覆盖已有文件。返回修改将重置批准状态。</p></div>
    <template #footer><button type="button" class="button ghost" :disabled="Boolean(busy)" @click="back">返回修改</button><button type="button" class="button primary" :disabled="Boolean(busy)" @click="save"><LoaderCircle v-if="busy" :size="16" class="spin" />{{ busy === 'export' ? '正在处理…' : '确认并选择保存位置' }}</button></template>
  </ModalDialog>
  </Teleport>
</template>
