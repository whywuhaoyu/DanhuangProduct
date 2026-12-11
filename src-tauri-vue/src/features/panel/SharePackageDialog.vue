<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref } from "vue";
import { Check, Copy, FolderOpen, LoaderCircle, Search } from "@lucide/vue";
import ModalDialog from "../../components/ModalDialog.vue";
import { sharePackageApi, type SharePackageOptions, type SharePackagePreview, type SharePackageResult } from "../../api/sharePackage";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import "./share-package.css";

const emit = defineEmits<{ close: [] }>();
const options = ref<SharePackageOptions | null>(null);
const selected = reactive<Record<string, boolean>>({});
const identities = reactive<Record<string, boolean>>({});
const search = ref("");
const pending = ref<SharePackagePreview | null>(null);
const scopeChecked = ref(false);
const busy = ref("");
const error = ref("");
const status = ref("");
const exported = ref<SharePackageResult | null>(null);
const copiedSha = ref(false);
let mounted = true;

const visiblePets = computed(() => (options.value?.pets || []).filter(pet => pet.display_name.toLocaleLowerCase().includes(search.value.trim().toLocaleLowerCase())));
const chosen = computed(() => (options.value?.pets || []).filter(pet => pet.selectable && selected[pet.pet_id]));
const identityCount = computed(() => chosen.value.filter(pet => identities[pet.pet_id] && pet.has_identity).length);
const excludes = "参考照片、聊天、故事、角色提示词、陪伴记录、提醒、密钥、日志和本机目录";

function selectionChanged(petId: string) { if (!selected[petId]) identities[petId] = false; }
function selectAll(value: boolean) {
  for (const pet of options.value?.pets || []) {
    selected[pet.pet_id] = pet.selectable && value;
    if (!value) identities[pet.pet_id] = false;
  }
}
async function discard() {
  const token = pending.value?.token; pending.value = null; scopeChecked.value = false;
  if (token) await sharePackageApi.cancel(token).catch(() => {});
}
async function close() {
  if (busy.value) return;
  await discard(); emit("close");
}
async function back() {
  if (busy.value) return;
  await discard(); status.value = "已返回选择，可重新勾选宠物后预览。";
}
async function preview() {
  if (busy.value || !chosen.value.length || !options.value?.supported) return;
  busy.value = "preview"; error.value = ""; status.value = ""; exported.value = null; scopeChecked.value = false;
  try {
    const prepared = await sharePackageApi.prepare(chosen.value.map(pet => ({ pet_id: pet.pet_id, include_identity: Boolean(identities[pet.pet_id] && pet.has_identity) })));
    if (!mounted) { await sharePackageApi.cancel(prepared.token).catch(() => {}); return; }
    pending.value = prepared;
  } catch (reason) { if (mounted) error.value = toUserFacingError(reason, "无法准备便携包，请检查宠物资料后重试。"); }
  finally { if (mounted) busy.value = ""; }
}
async function save() {
  const current = pending.value;
  if (!current || busy.value || !scopeChecked.value) return;
  busy.value = "export"; error.value = "";
  try {
    await sharePackageApi.confirm(current.token, 1);
    await sharePackageApi.confirm(current.token, 2);
    const result = await sharePackageApi.export(current.token);
    if (!mounted) return;
    exported.value = result.saved ? result : null;
    status.value = result.saved ? `已制作 ${result.pet_count} 只宠物的 Windows 便携包。` : "已取消保存，未创建便携包。";
    await discard();
  } catch (reason) { if (mounted) { await discard(); error.value = toUserFacingError(reason, "便携包没有制作完成，请重新预览。"); } }
  finally { if (mounted) busy.value = ""; }
}
function sizeLabel(bytes: number) {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 KB";
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}
async function copySha() {
  if (!exported.value?.sha256) return;
  try {
    await navigator.clipboard.writeText(exported.value.sha256);
    copiedSha.value = true;
    window.setTimeout(() => { copiedSha.value = false; }, 1800);
  } catch {
    error.value = "SHA-256 复制失败，请手动选中复制。";
  }
}
async function openExportDir() {
  try { await runtimeApi.revealExportFolder(); }
  catch (reason) { error.value = toUserFacingError(reason, "导出目录暂时无法打开。"); }
}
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
  <ModalDialog class="share-package-dialog" :title="pending ? '核对并导出 Windows 便携包' : '制作 Windows 便携包'" description="将选定宠物与当前程序打包为独立本机 ZIP。" :busy="Boolean(busy)" wide @close="close">
    <div class="share-package-body">
      <p class="share-package-note">解压后通过启动入口运行；接收方需安装 WebView2 Runtime。</p>
      <p v-if="busy === 'load'" class="share-package-feedback" role="status"><LoaderCircle :size="16" class="spin" />正在读取宠物列表…</p>
      <template v-else-if="!pending">
        <p v-if="options && !options.supported" class="share-package-note" role="status">{{ options.unavailable_reason }}</p>
        <section class="share-package-selection">
          <header><h3>1. 选择要分享的宠物</h3><span>共 {{ options?.pets.length || 0 }} 只</span></header>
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
          <header><h3>2. 核对打包范围 · {{ pending.version }} ({{ pending.architecture }})</h3><span>{{ pending.pet_count }} 只宠物</span></header>
          <p>原素材 {{ pending.asset_count }} 个 · 压缩前体积约 {{ sizeLabel(pending.uncompressed_bytes) }}</p>
          <div class="share-package-preview-list"><div v-for="(pet, index) in pending.pets" :key="index"><span><strong>{{ pet.display_name }}</strong><small>{{ pet.action_count }} 个动作</small></span><span>{{ pet.includes_identity ? '包含主图 1 张' : '不含主图' }}</span></div></div>
          <p class="share-package-muted">预览有效期 {{ Math.floor(pending.expires_seconds / 60) }} 分钟；仅新建本机 ZIP，不覆盖已有文件。</p>
        </section>
        <p v-if="pending.identity_count" class="share-package-warning">本包将包含 {{ pending.identity_count }} 张主图；主图可能是真实照片，请确认愿意分享。</p>
        <ul v-if="pending.warnings.length" class="share-package-warnings"><li v-for="warning in pending.warnings" :key="warning">{{ warning }}</li></ul>
        <label class="check-row"><input v-model="scopeChecked" type="checkbox" :disabled="Boolean(busy)" /><span>我已核对以上宠物和隐私排除范围，确认在本地生成便携包 ZIP</span></label>
      </template>
      <div class="share-package-scope"><p><strong>包含</strong><span>程序、原图集与已登记动作条、宠物名称、安全默认设置与启动说明</span></p><p><strong>排除</strong><span>{{ excludes }}</span></p></div>
      <p v-if="status" class="share-package-feedback" role="status">{{ status }}</p>
      <div v-if="exported" class="share-package-receipt">
        <strong>{{ exported.file_name }}</strong><span>{{ sizeLabel(exported.byte_count || 0) }}</span>
        <p>SHA-256：<code>{{ exported.sha256 }}</code></p>
        <div class="share-package-receipt-actions">
          <button type="button" class="button ghost" @click="copySha"><Check v-if="copiedSha" :size="14" /><Copy v-else :size="14" />{{ copiedSha ? '已复制 SHA-256' : '复制 SHA-256' }}</button>
          <button type="button" class="button ghost" @click="openExportDir"><FolderOpen :size="14" />打开所在目录</button>
        </div>
      </div>
      <p v-if="error" class="share-package-error" role="alert">{{ error }}</p>
    </div>
    <template #footer>
      <span class="share-package-counter">已选 {{ pending?.pet_count ?? chosen.length }} 只 · 主图 {{ pending?.identity_count ?? identityCount }} 张</span>
      <div>
        <button type="button" class="button ghost" :disabled="Boolean(busy)" @click="pending ? back() : close()">{{ pending ? '返回修改' : '关闭' }}</button>
        <button v-if="!pending" type="button" class="button primary" :disabled="Boolean(busy) || !chosen.length || !options?.supported" @click="preview"><LoaderCircle v-if="busy === 'preview'" :size="16" class="spin" />{{ busy === 'preview' ? '正在核对…' : '下一步：核对范围' }}</button>
        <button v-else type="button" class="button primary" :disabled="Boolean(busy) || !scopeChecked" @click="save"><LoaderCircle v-if="busy === 'export'" :size="16" class="spin" />{{ busy === 'export' ? '正在打包…' : '确认并选择保存位置' }}</button>
      </div>
    </template>
  </ModalDialog>
</template>
