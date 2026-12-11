<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref } from "vue";
import { LoaderCircle, Search } from "@lucide/vue";
import AppSelect from "../../components/AppSelect.vue";
import ModalDialog from "../../components/ModalDialog.vue";
import { defaultMacBuildConfig, macosBuildApi, type MacBuildConfig, type MacBuildOptions, type MacBuildPreview } from "../../api/macosBuild";
import type { SharePackageResult } from "../../api/sharePackage";
import { toUserFacingError } from "../../composables/userError";
import "./macos-build.css";

const emit = defineEmits<{ close: [] }>();
const options = ref<MacBuildOptions | null>(null);
const config = reactive<MacBuildConfig>(defaultMacBuildConfig());
const savedConfig = ref(JSON.stringify(defaultMacBuildConfig()));
const hasSaved = ref(false);
const selected = reactive<Record<string, boolean>>({});
const identities = reactive<Record<string, boolean>>({});
const search = ref("");
const step = ref<1 | 2 | 3>(1);
const pending = ref<MacBuildPreview | null>(null);
const finalConfirm = ref(false);
const discardConfirm = ref(false);
const busy = ref("");
const error = ref("");
const feedback = ref("");
const exported = ref<SharePackageResult | null>(null);
const fieldErrors = ref<Partial<Record<keyof MacBuildConfig, string>>>({});
const fieldPrefix = `mac-build-${crypto.randomUUID()}`;
let mounted = true;

const dirty = computed(() => JSON.stringify(config) !== savedConfig.value);
const configStatus = computed(() => dirty.value ? "当前配置有未保存更改" : hasSaved.value ? "当前配置已保存到本机" : "当前配置尚未保存到本机");
const visiblePets = computed(() => (options.value?.pets || []).filter(pet => pet.display_name.toLocaleLowerCase().includes(search.value.trim().toLocaleLowerCase())));
const chosen = computed(() => (options.value?.pets || []).filter(pet => pet.selectable && selected[pet.pet_id]));
const identityCount = computed(() => chosen.value.filter(pet => pet.has_identity && identities[pet.pet_id]).length);
const configComplete = computed(() => Boolean(config.repository.trim() && config.source_ref.trim() && config.workflow_file.trim()));
const canPreview = computed(() => options.value?.supported && hasSaved.value && !dirty.value && configComplete.value && chosen.value.length > 0);
const excludes = "聊天、故事、参考照片、角色、陪伴、提醒、凭据、日志和本机路径";
const primaryLabel = computed(() => busy.value === "preview" ? "正在核对…" : busy.value === "confirm" ? "正在确认…" : pending.value ? "范围正确，继续" : step.value === 1 ? "选择宠物" : "预览范围");

function normalized(): MacBuildConfig {
  return { repository: config.repository.trim(), source_ref: config.source_ref.trim(), workflow_file: config.workflow_file.trim(), architecture: config.architecture, secret_name: config.secret_name.trim() };
}
function validate(complete: boolean) {
  const current = normalized();
  const invalid: Partial<Record<keyof MacBuildConfig, string>> = {};
  if (current.repository && !/^[A-Za-z0-9](?:[A-Za-z0-9-]{0,37}[A-Za-z0-9])?\/[A-Za-z0-9_.-]{1,100}$/.test(current.repository)) invalid.repository = "请填写 owner/repo，不要填写网址或本机目录。";
  if ([".", ".."].includes(current.repository.split("/")[1] || "")) invalid.repository = "请填写有效仓库名称。";
  if (current.source_ref && (current.source_ref.length > 200 || !/^[A-Za-z0-9_][A-Za-z0-9_./-]*$/.test(current.source_ref) || /[./]$|\.\.|\/\//.test(current.source_ref) || current.source_ref.split("/").some(part => part.startsWith(".") || part.endsWith(".lock")))) invalid.source_ref = "请填写分支、标签或提交 SHA，不要填写脚本或路径跳转。";
  if (current.workflow_file && (current.workflow_file.length > 100 || !/^[A-Za-z0-9_][A-Za-z0-9_.-]*\.ya?ml$/.test(current.workflow_file))) invalid.workflow_file = "仅填写 .yml 或 .yaml 文件名，不含目录。";
  if (current.secret_name && (current.secret_name.length > 100 || !/^[A-Z_][A-Z0-9_]*$/.test(current.secret_name) || /^(GITHUB_|GHP_|GHO_|GHS_)/.test(current.secret_name))) invalid.secret_name = "只填大写变量名，可含数字和下划线；不要填写 Token 值或 GITHUB_ 名称。";
  if (complete) {
    if (!current.repository) invalid.repository = "请填写源码仓库。";
    if (!current.source_ref) invalid.source_ref = "请填写源码引用。";
    if (!current.workflow_file) invalid.workflow_file = "请填写工作流文件名。";
  }
  fieldErrors.value = invalid;
  return Object.keys(invalid).length === 0;
}
function clearFieldError(field: keyof MacBuildConfig) { delete fieldErrors.value[field]; error.value = ""; exported.value = null; }
function updateArchitecture(value: string) {
  if (value === "aarch64" || value === "x86_64") config.architecture = value;
  clearFieldError("architecture");
}
function selectionChanged(petId: string) { if (!selected[petId]) identities[petId] = false; exported.value = null; }
function selectAll(value: boolean) {
  for (const pet of options.value?.pets || []) {
    selected[pet.pet_id] = pet.selectable && value;
    if (!value) identities[pet.pet_id] = false;
  }
  exported.value = null;
}
async function discardPreview() {
  const token = pending.value?.token;
  pending.value = null; finalConfirm.value = false;
  if (token) await macosBuildApi.cancel(token).catch(() => {});
}
async function close() {
  if (busy.value) return;
  if (dirty.value) { discardConfirm.value = true; return; }
  await discardPreview(); emit("close");
}
async function abandonAndClose() { discardConfirm.value = false; await discardPreview(); emit("close"); }
async function changeStep(next: 1 | 2 | 3) {
  if (busy.value) return;
  if (next === 3) { if (!pending.value) await preview(); return; }
  if (pending.value) await discardPreview();
  step.value = next; error.value = "";
}
async function backToSelection() {
  if (busy.value) return;
  await discardPreview(); step.value = 2;
  feedback.value = "已返回素材选择；再次导出需重新预览并确认。";
}
async function saveConfig() {
  if (busy.value || !options.value?.supported || !validate(false)) return;
  busy.value = "save"; error.value = ""; feedback.value = "";
  try {
    const saved = await macosBuildApi.saveConfig(normalized());
    if (!mounted) return;
    Object.assign(config, saved); savedConfig.value = JSON.stringify(saved); hasSaved.value = true;
    feedback.value = "配置已保存到本机；仓库、源码引用与 Secret 名称尚未联网核验。";
  } catch (reason) { if (mounted) error.value = toUserFacingError(reason, "配置保存未完成。"); }
  finally { if (mounted) busy.value = ""; }
}
async function preview() {
  if (busy.value || !options.value?.supported) return;
  if (!validate(true)) { step.value = 1; return; }
  if (!hasSaved.value || dirty.value) { step.value = 1; error.value = "请先保存当前配置，再预览范围。"; return; }
  if (!chosen.value.length) { step.value = 2; error.value = "请至少选择一只基础动作已完成的宠物。"; return; }
  busy.value = "preview"; error.value = ""; feedback.value = ""; exported.value = null;
  try {
    const value = await macosBuildApi.prepare(normalized(), chosen.value.map(pet => ({ pet_id: pet.pet_id, include_identity: Boolean(pet.has_identity && identities[pet.pet_id]) })));
    if (!mounted) { await macosBuildApi.cancel(value.token).catch(() => {}); return; }
    pending.value = value; step.value = 3;
  } catch (reason) { if (mounted) error.value = toUserFacingError(reason, "本地准备范围无法核对，请检查配置和素材。"); }
  finally { if (mounted) busy.value = ""; }
}
async function firstConfirmation() {
  const current = pending.value;
  if (!current || busy.value) return;
  busy.value = "confirm"; error.value = "";
  try { await macosBuildApi.confirm(current.token, 1); if (mounted) finalConfirm.value = true; }
  catch (reason) { if (mounted) { await discardPreview(); step.value = 2; error.value = toUserFacingError(reason, "预览已失效，请重新核对。"); } }
  finally { if (mounted) busy.value = ""; }
}
async function savePackage() {
  const current = pending.value;
  if (!current || !finalConfirm.value || busy.value) return;
  busy.value = "export"; error.value = "";
  try {
    await macosBuildApi.confirm(current.token, 2);
    const value = await macosBuildApi.export(current.token);
    if (!mounted) return;
    exported.value = value.saved ? value : null;
    feedback.value = value.saved ? "本地准备包已保存，尚未生成 Mac 程序。" : "已取消，未生成文件；再次导出需重新预览。";
    await discardPreview(); step.value = 2;
  } catch (reason) { if (mounted) { await discardPreview(); step.value = 2; error.value = toUserFacingError(reason, "本地准备包未能保存，请重新预览。"); } }
  finally { if (mounted) busy.value = ""; }
}
async function primaryAction() {
  if (pending.value) await firstConfirmation();
  else if (step.value === 1) await changeStep(2);
  else await preview();
}
function sizeLabel(bytes: number) { return `${(bytes / 1024 / 1024).toFixed(1)} MiB`; }
function architectureLabel(value: string) { return value === "aarch64" ? "Apple Silicon（arm64）" : "Intel（x64）"; }
onMounted(async () => {
  busy.value = "load";
  try {
    const value = await macosBuildApi.options(); if (!mounted) return;
    options.value = value; Object.assign(config, value.config); savedConfig.value = JSON.stringify(value.config); hasSaved.value = value.has_saved;
    const first = value.pets.find(pet => pet.selectable); if (first) selected[first.pet_id] = true;
  } catch (reason) { if (mounted) error.value = toUserFacingError(reason, "本地构建配置无法读取。"); }
  finally { if (mounted) busy.value = ""; }
});
onBeforeUnmount(() => { mounted = false; if (pending.value) void macosBuildApi.cancel(pending.value.token).catch(() => {}); });
</script>

<template>
  <Teleport to="body">
    <ModalDialog class="mac-build-dialog" :inert="finalConfirm || discardConfirm || undefined" title="Mac 本地构建准备" description="仅本机准备 · 未联网核验 · 尚无 Mac 程序" :busy="Boolean(busy)" wide @close="close">
      <div class="mac-build-workspace">
        <nav class="mac-build-steps" aria-label="本地构建准备步骤">
          <button v-for="(label, index) in ['构建配置', '宠物素材', '核对与导出']" :key="label" type="button" :class="{ active: step === index + 1 }" :aria-current="step === index + 1 ? 'step' : undefined" :disabled="Boolean(busy) || (index === 2 && !pending && !canPreview)" @click="changeStep((index + 1) as 1 | 2 | 3)"><span>{{ index + 1 }}</span>{{ label }}</button>
        </nav>
        <div class="mac-build-scroll">
          <p class="mac-build-notice">只准备本机文件。工作流构建通用 Tauri 应用，宠物素材留在本机；取得真实 Mac 程序后，再手动组合。</p>
          <p v-if="busy === 'load'" class="mac-build-feedback" role="status"><LoaderCircle :size="16" class="spin" />正在读取本地配置与宠物…</p>
          <p v-if="options && !options.supported" class="mac-build-notice" role="status">{{ options.unavailable_reason }}</p>
          <section v-if="step === 1" class="mac-build-config" :inert="Boolean(busy) || undefined">
            <div class="mac-build-form-grid">
              <div class="mac-build-field full-width"><label :for="`${fieldPrefix}-repo`">源码仓库（GitHub）</label><input :id="`${fieldPrefix}-repo`" v-model="config.repository" type="text" placeholder="owner/repo" maxlength="140" :aria-invalid="Boolean(fieldErrors.repository)" :aria-describedby="`${fieldPrefix}-repo-help`" :disabled="Boolean(busy)" @input="clearFieldError('repository')" /><p :id="`${fieldPrefix}-repo-help`" :class="{ 'field-error': fieldErrors.repository }">{{ fieldErrors.repository || '填写 owner/repo；不会联网检查仓库是否存在。' }}</p></div>
              <div class="mac-build-field"><label :for="`${fieldPrefix}-ref`">源码引用</label><input :id="`${fieldPrefix}-ref`" v-model="config.source_ref" type="text" placeholder="main" maxlength="200" :aria-invalid="Boolean(fieldErrors.source_ref)" :aria-describedby="`${fieldPrefix}-ref-help`" :disabled="Boolean(busy)" @input="clearFieldError('source_ref')" /><p :id="`${fieldPrefix}-ref-help`" :class="{ 'field-error': fieldErrors.source_ref }">{{ fieldErrors.source_ref || '分支、标签或提交 SHA；建议固定提交 SHA。' }}</p></div>
              <div class="mac-build-field"><label :for="`${fieldPrefix}-workflow`">工作流文件名</label><input :id="`${fieldPrefix}-workflow`" v-model="config.workflow_file" type="text" placeholder="build-macos-app.yml" maxlength="100" :aria-invalid="Boolean(fieldErrors.workflow_file)" :aria-describedby="`${fieldPrefix}-workflow-help`" :disabled="Boolean(busy)" @input="clearFieldError('workflow_file')" /><p :id="`${fieldPrefix}-workflow-help`" :class="{ 'field-error': fieldErrors.workflow_file }">{{ fieldErrors.workflow_file || '仅填写 .yml 或 .yaml 文件名，不含目录。' }}</p></div>
              <div class="mac-build-field"><span>目标架构</span><AppSelect variant="stitch" label="Mac 目标架构" :model-value="config.architecture" :disabled="Boolean(busy)" :options="[{ id: 'aarch64', label: 'Apple Silicon（arm64）' }, { id: 'x86_64', label: 'Intel（x64）' }]" @update:model-value="updateArchitecture" /><p>按芯片分别构建；不生成通用架构包。</p></div>
              <div class="mac-build-field"><label :for="`${fieldPrefix}-secret`">GitHub Secret 变量名（可选）</label><input :id="`${fieldPrefix}-secret`" v-model="config.secret_name" type="text" placeholder="例如 MACOS_SOURCE_READ" maxlength="100" autocomplete="off" spellcheck="false" :aria-invalid="Boolean(fieldErrors.secret_name)" :aria-describedby="`${fieldPrefix}-secret-help`" :disabled="Boolean(busy)" @input="clearFieldError('secret_name')" /><p :id="`${fieldPrefix}-secret-help`" :class="{ 'field-error': fieldErrors.secret_name }">{{ fieldErrors.secret_name || '只填名称，不填 Token；留空使用工作流内建 GITHUB_TOKEN。' }}</p></div>
            </div>
            <p class="mac-build-info">源码子目录固定为 {{ options?.project_path || 'src-tauri-vue' }}。配置只保存在本机，实际仓库、权限和构建结果需另行核验。</p>
            <div class="mac-build-save-row"><span role="status">{{ configStatus }}</span><button type="button" class="button ghost" :disabled="Boolean(busy) || !options?.supported || (hasSaved && !dirty)" @click="saveConfig"><LoaderCircle v-if="busy === 'save'" :size="16" class="spin" />{{ busy === 'save' ? '正在保存…' : '保存到本机' }}</button></div>
          </section>
          <section v-else-if="step === 2" class="mac-build-assets">
            <div class="mac-build-search"><label><Search :size="17" /><input v-model="search" type="search" placeholder="搜索宠物名称…" aria-label="搜索准备包宠物" :disabled="Boolean(busy)" /></label><button type="button" class="button ghost" :disabled="Boolean(busy) || !options?.pets.some(pet => pet.selectable)" @click="selectAll(true)">全选可用</button><button type="button" class="button ghost" :disabled="Boolean(busy) || !chosen.length" @click="selectAll(false)">清空选择</button></div>
            <div class="mac-build-pets" :inert="Boolean(busy) || undefined">
              <div v-for="pet in visiblePets" :key="pet.pet_id" class="mac-build-pet" :class="{ unavailable: !pet.selectable }"><label class="mac-build-pet-choice"><input v-model="selected[pet.pet_id]" type="checkbox" :disabled="!pet.selectable || Boolean(busy)" @change="selectionChanged(pet.pet_id)" /><strong :title="pet.display_name">{{ pet.display_name }}</strong><span class="mac-build-badge">{{ pet.selectable ? `${pet.action_count} 个动作` : pet.reason }}</span></label><label class="mac-build-identity"><input v-model="identities[pet.pet_id]" type="checkbox" :disabled="!pet.selectable || !pet.has_identity || !selected[pet.pet_id] || Boolean(busy)" />{{ pet.has_identity ? '附带主图' : '无主图' }}</label></div>
              <p v-if="!visiblePets.length" class="mac-build-empty">{{ options?.pets.length ? '没有匹配的宠物。' : '暂无宠物，请先完成宠物的基础动作。' }}</p>
            </div>
            <p class="mac-build-info">主图默认排除。仅包含所选宠物名称、动作标签、原图集和已登记动作条；图片保持原字节。</p>
            <p class="mac-build-muted">排除：{{ excludes }}。AI 默认关闭。</p>
            <p v-if="!hasSaved || dirty || !configComplete" class="mac-build-feedback">请返回构建配置，填完必填项并保存到本机后预览。</p>
          </section>
          <section v-else-if="pending" class="mac-build-review">
            <dl class="mac-build-specs"><div><dt>源码仓库</dt><dd>{{ pending.config.repository }}</dd></div><div><dt>源码引用</dt><dd>{{ pending.config.source_ref }}（未联网核验）</dd></div><div><dt>目标架构</dt><dd>{{ architectureLabel(pending.config.architecture) }}</dd></div><div><dt>素材范围</dt><dd>{{ pending.pet_count }} 只宠物 · {{ pending.asset_count }} 个原素材 · 主图 {{ pending.identity_count }} 张</dd></div></dl>
            <div class="mac-build-preview-pets"><div v-for="(pet, index) in pending.pets" :key="index"><strong>{{ pet.display_name }}</strong><span>{{ pet.action_count }} 个动作 · {{ pet.includes_identity ? '包含主图' : '不含主图' }}</span></div></div>
            <div class="mac-build-files"><strong>预计输出文件</strong><span v-for="file in pending.output_files" :key="file">{{ file }}</span></div>
            <p class="mac-build-muted">原素材共 {{ sizeLabel(pending.uncompressed_bytes) }}，为压缩前大小。范围有效期 {{ Math.floor(pending.expires_seconds / 60) }} 分钟，配置或素材变化后需重新核对。</p>
            <p v-if="pending.identity_count" class="mac-build-warning">将包含 {{ pending.identity_count }} 张主图；主图可能是真实照片，请再次确认范围。</p>
            <ul class="mac-build-warnings"><li v-for="warning in pending.warnings" :key="warning">{{ warning }}</li></ul>
          </section>
          <p v-if="feedback" class="mac-build-feedback" role="status">{{ feedback }}</p>
          <div v-if="exported" class="mac-build-receipt"><strong>{{ exported.file_name }}</strong><span>{{ sizeLabel(exported.byte_count || 0) }}</span><p>SHA-256：{{ exported.sha256 }}</p><p>后续需真实 Mac 构建和原生验收；此文件不是 Mac 程序。</p></div>
          <p v-if="error" class="mac-build-error" role="alert">{{ error }}</p>
        </div>
      </div>
      <template #footer><span class="mac-build-count">已选 {{ pending?.pet_count ?? chosen.length }} 只 · 主图 {{ pending?.identity_count ?? identityCount }} 张</span><div class="mac-build-footer-buttons"><button type="button" class="button ghost" :disabled="Boolean(busy)" @click="pending ? backToSelection() : close()">{{ pending ? '返回修改' : '关闭' }}</button><button type="button" class="button primary" :disabled="Boolean(busy) || (step === 2 && !canPreview)" @click="primaryAction"><LoaderCircle v-if="busy === 'preview' || busy === 'confirm'" :size="16" class="spin" />{{ primaryLabel }}</button></div></template>
    </ModalDialog>
    <ModalDialog v-if="finalConfirm && pending" class="mac-build-confirm" title="确认本地导出" description="只准备本机文件，没有构建或上传。" :busy="Boolean(busy)" @close="backToSelection">
      <div class="mac-build-confirm-body"><div class="mac-build-facts"><p><strong>宠物：</strong>{{ pending.pets.map(pet => pet.display_name).join('、') }}</p><p><strong>主图：</strong>{{ pending.identity_count }} 张{{ pending.identity_count ? '（可能是真实照片）' : '（未附带）' }}</p><p><strong>排除：</strong>{{ excludes }}。</p></div><p>导出 Workflow、说明、摘要清单和本机 runtime 输入；包内没有 Windows EXE、项目源码或 Mac 程序。</p><p>确认后选择新 ZIP 文件名。取消不生成文件，已有文件不会覆盖。</p></div>
      <template #footer><button type="button" class="button ghost" :disabled="Boolean(busy)" @click="backToSelection">返回修改</button><button type="button" class="button primary" :disabled="Boolean(busy)" @click="savePackage"><LoaderCircle v-if="busy" :size="16" class="spin" />{{ busy === 'export' ? '正在保存…' : '确认并选择保存位置' }}</button></template>
    </ModalDialog>
    <ModalDialog v-if="discardConfirm" class="mac-build-confirm" title="放弃未保存更改？" description="已保存到本机的配置会保留。" @close="discardConfirm = false"><div class="mac-build-confirm-body"><p>当前表单的更改尚未保存。关闭会放弃这些更改，并取消本次范围预览。</p></div><template #footer><button type="button" class="button ghost" @click="discardConfirm = false">继续编辑</button><button type="button" class="button primary" @click="abandonAndClose">放弃并关闭</button></template></ModalDialog>
  </Teleport>
</template>
