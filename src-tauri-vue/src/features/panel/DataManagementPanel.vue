<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Download, FolderOpen, LoaderCircle, PackageCheck, RotateCcw, ShieldCheck } from "@lucide/vue";
import AppSelect from "../../components/AppSelect.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";

const SharePackageDialog = defineAsyncComponent(() => import("./SharePackageDialog.vue"));
const MacBuildDialog = defineAsyncComponent(() => import("./MacBuildDialog.vue"));
import { isTauri, runtimeApi } from "../../api/runtime";
import { dataToolsApi, type DataChangeKind, type DataChangePreview, type DataWorkspace } from "../../api/dataTools";
import { memoryApi } from "../../api/memory";
import { toUserFacingError } from "../../composables/userError";
import { pushToast } from "../../composables/feedback";
import type { BackupInspection, BackupRequest, BackupSummary } from "../../types/runtime";
import "./data-management.css";

const emit = defineEmits<{ busyChanged: [busy: boolean] }>();
const includes = reactive<Required<BackupRequest>>({
  include_chats: true,
  include_reminders: true,
  include_companion: true,
  include_stories: true,
});
const busyAction = ref("");
const workspace = ref<DataWorkspace | null>(null);
const loading = ref(true);
const pendingChange = ref<DataChangePreview | null>(null);
const confirmStep = ref(1);
const restoreStep = ref(1);
const memoryScope = ref("chat");
const showRestoreConfirm = ref(false);
const showSharePackage = ref(false);
const showMacBuild = ref(false);
const showDevTools = import.meta.env.DEV;
let mounted = true;
let loadRevision = 0;
let stopRuntime: UnlistenFn | null = null;
const busy = computed(() => Boolean(busyAction.value) || loading.value);
const blocked = computed(() => busy.value || Boolean(pendingChange.value) || showRestoreConfirm.value || showSharePackage.value || showMacBuild.value);
const petReady = computed(() => Boolean(workspace.value?.pet_id));
watch(blocked, value => emit("busyChanged", value), { flush: "sync" });
const result = ref("");
const error = ref("");
const restoreInspection = ref<BackupInspection | null>(null);
const changeTitles: Record<string, string> = { configuration: "导入通用配置", reset_companion: "重置陪伴数据", clear_chat: "清空聊天与旧摘要", restore_snapshot: "恢复最近快照" };

async function loadWorkspace() {
  const revision = ++loadRevision;
  try {
    const current = await dataToolsApi.workspace();
    if (!mounted || revision !== loadRevision) return;
    if (pendingChange.value && pendingChange.value.pet_id !== current.pet_id) {
      const token = pendingChange.value.token; pendingChange.value = null;
      void dataToolsApi.cancel(token).catch(() => {});
      error.value = "当前宠物已切换，原操作已取消，请重新核对范围。";
    }
    workspace.value = current;
  } catch (reason) { if (mounted && revision === loadRevision) error.value = toUserFacingError(reason, "当前宠物数据状态无法读取。"); }
  finally { if (mounted && revision === loadRevision) loading.value = false; }
}
async function exportData(kind: "configuration" | "chat" | "atlas" | "memory") {
  if (blocked.value || !workspace.value?.pet_id) return;
  const petId = workspace.value.pet_id;
  busyAction.value = kind; error.value = ""; result.value = "";
  try {
    const exported = kind === "memory" ? await memoryApi.export(petId) : await dataToolsApi.export(petId, kind);
    if (mounted) result.value = exported.saved ? ({ configuration: "通用配置已导出，未包含密钥和目录路径。", chat: "完整聊天与旧摘要已导出为 JSON 文本，未包含其他宠物。", atlas: "已复制当前登记的 PNG/WebP 原图集，未重绘、未附带参考照。", memory: "已确认语义记忆已导出，未包含聊天全文和待审核候选。" })[kind] : "已取消导出，未创建文件。";
  } catch (reason) { if (mounted) error.value = toUserFacingError(reason, "导出没有完成，请重试。"); }
  finally { if (mounted) busyAction.value = ""; }
}
async function prepareChange(kind: DataChangeKind | "configuration") {
  if (blocked.value || !workspace.value?.pet_id) return;
  const petId = workspace.value.pet_id;
  busyAction.value = "prepare"; error.value = ""; result.value = "";
  try {
    const preview = kind === "configuration" ? await dataToolsApi.inspectConfiguration(petId) : await dataToolsApi.prepare(petId, kind);
    if (!mounted || workspace.value?.pet_id !== petId) { if (preview) await dataToolsApi.cancel(preview.token); return; }
    pendingChange.value = preview; confirmStep.value = 1;
  } catch (reason) { if (mounted) error.value = toUserFacingError(reason, "无法准备数据操作，请重新读取。"); }
  finally { if (mounted) busyAction.value = ""; }
}
async function closeChange() {
  if (busyAction.value) return;
  const preview = pendingChange.value; pendingChange.value = null;
  if (preview) { try { await dataToolsApi.cancel(preview.token); } catch { /* 未执行的票据也会自动到期。 */ } }
}
async function confirmChange() {
  const preview = pendingChange.value;
  if (!preview || busyAction.value) return;
  busyAction.value = "change"; error.value = "";
  try {
    await dataToolsApi.confirm(preview.token, confirmStep.value);
    if (confirmStep.value === 1) { confirmStep.value = 2; return; }
    const changed = await dataToolsApi.commit(preview.token);
    if (mounted) { result.value = changed.message; pendingChange.value = null; await loadWorkspace(); }
  } catch (reason) { if (mounted) { pendingChange.value = null; error.value = toUserFacingError(reason, "操作未完成，请检查快照后再重试。"); await loadWorkspace(); } }
  finally { if (mounted) busyAction.value = ""; }
}
onMounted(async () => {
  await loadWorkspace();
  if (isTauri()) { const stop = await listen("runtime-changed", () => void loadWorkspace()); if (mounted) stopRuntime = stop; else stop(); }
});
onBeforeUnmount(() => {
  mounted = false; loadRevision++; stopRuntime?.();
  if (pendingChange.value) void dataToolsApi.cancel(pendingChange.value.token).catch(() => {});
  if (restoreInspection.value) void runtimeApi.cancelPersonalBackupRestore(restoreInspection.value.token).catch(() => {});
  emit("busyChanged", false);
});

function describeBackup(summary: BackupSummary) {
  const size = summary.byte_count > 0 ? `${Math.max(1, Math.ceil(summary.byte_count / 1024))} KB` : "预览未写入文件";
  return `${summary.label}已准备好，${size}。`;
}

async function createBackup() {
  if (busyAction.value) return;
  busyAction.value = "backup";
  error.value = "";
  result.value = "";
  try {
    const summary = await runtimeApi.createPersonalBackup({ ...includes });
    result.value = describeBackup(summary);
    pushToast("个人备份已完成", "success");
  } catch (reason) {
    error.value = toUserFacingError(reason, "个人备份没有完成，请重试。");
  } finally {
    busyAction.value = "";
  }
}

async function createTemplate() {
  if (busyAction.value) return;
  busyAction.value = "template";
  error.value = "";
  result.value = "";
  try {
    const summary = await runtimeApi.prepareCleanRuntimeTemplate();
    result.value = describeBackup(summary);
    pushToast("干净运行模板已准备好", "success");
  } catch (reason) {
    error.value = toUserFacingError(reason, "干净运行模板没有完成，请重试。");
  } finally {
    busyAction.value = "";
  }
}

async function inspectBackup() {
  if (busyAction.value) return;
  busyAction.value = "inspect";
  error.value = "";
  result.value = "";
  try {
    const inspection = await runtimeApi.inspectPersonalBackup();
    if (!mounted) { await runtimeApi.cancelPersonalBackupRestore(inspection.token); return; }
    restoreInspection.value = inspection;
    restoreStep.value = 1;
    showRestoreConfirm.value = true;
  } catch (reason) {
    const message = toUserFacingError(reason, "备份检查没有完成，请确认文件来自蛋黄桌宠。");
    if (message !== "未选择备份文件") error.value = message;
  } finally {
    busyAction.value = "";
  }
}

async function restoreBackup() {
  if (!restoreInspection.value || busyAction.value) return;
  const inspection = restoreInspection.value;
  busyAction.value = "restore";
  error.value = "";
  result.value = "";
  try {
    await runtimeApi.confirmPersonalBackupRestore(inspection.token, restoreStep.value === 1 ? 1 : 2);
    if (!mounted) { await runtimeApi.cancelPersonalBackupRestore(inspection.token); return; }
    if (restoreStep.value === 1) { restoreStep.value = 2; return; }
    const summary = await runtimeApi.restorePersonalBackup(inspection.token);
    if (!mounted) return;
    result.value = `已恢复 ${summary.restored_files} 项文件${summary.restored_sections.length ? `：${summary.restored_sections.join("、")}` : "。"}`;
    showRestoreConfirm.value = false;
    restoreInspection.value = null;
    pushToast("个人备份已恢复", "success");
  } catch (reason) {
    void runtimeApi.cancelPersonalBackupRestore(inspection.token).catch(() => {});
    if (!mounted) return;
    showRestoreConfirm.value = false;
    restoreInspection.value = null;
    const message = toUserFacingError(reason, "备份没有恢复，请确认文件来自蛋黄桌宠。");
    if (message === "未选择备份文件") {
      return;
    }
    error.value = message;
  } finally {
    busyAction.value = "";
  }
}

function closeRestoreInspection() {
  if (busyAction.value === "restore") return;
  if (restoreInspection.value) void runtimeApi.cancelPersonalBackupRestore(restoreInspection.value.token).catch(() => {});
  showRestoreConfirm.value = false;
  restoreInspection.value = null;
}

async function openFolder() {
  if (busyAction.value) return;
  busyAction.value = "folder";
  error.value = "";
  result.value = "";
  try {
    await runtimeApi.revealBackupFolder();
    pushToast("已打开备份目录", "info");
  } catch (reason) {
    error.value = toUserFacingError(reason, "备份目录暂时无法打开。");
  } finally {
    busyAction.value = "";
  }
}
</script>

<template>
  <section class="backup-workspace" aria-label="个人数据管理">
    <section class="data-settings-card">
    <header><h3>个人备份与恢复</h3><p>个人 ZIP 备份包含所选范围，保存在本机；恢复前先检查。</p></header>
    <div class="backup-includes" :inert="Boolean(busyAction) || undefined">
      <label class="check-row"><input v-model="includes.include_chats" type="checkbox" :disabled="blocked" /><span>聊天记忆与外观</span></label>
      <label class="check-row"><input v-model="includes.include_reminders" type="checkbox" :disabled="blocked" /><span>提醒历史</span></label>
      <label class="check-row"><input v-model="includes.include_companion" type="checkbox" :disabled="blocked" /><span>陪伴状态</span></label>
      <label class="check-row"><input v-model="includes.include_stories" type="checkbox" :disabled="blocked" /><span>故事图片</span></label>
    </div>
    <div class="backup-actions">
      <button class="button primary" type="button" :disabled="blocked" @click="createBackup"><LoaderCircle v-if="busyAction === 'backup'" class="spinning" :size="16" /><Download v-else :size="16" />{{ busyAction === "backup" ? "备份中" : "创建个人备份 ZIP" }}</button>
      <button class="button ghost" type="button" :disabled="blocked" @click="inspectBackup"><LoaderCircle v-if="busyAction === 'inspect'" class="spinning" :size="16" /><RotateCcw v-else :size="16" />检查并恢复备份</button>
      <button class="button ghost" type="button" :disabled="blocked" @click="openFolder"><FolderOpen :size="16" />打开备份目录</button>
    </div>
    <div class="data-setting-row"><div><strong>轻量通用设置配置（JSON）</strong><p>安全设置与当前宠物的陪伴状态；不含密钥、服务地址、目录路径或其他宠物。</p></div><div class="data-row-actions"><button class="button ghost" type="button" :disabled="blocked || !petReady" @click="exportData('configuration')">导出配置</button><button class="button ghost" type="button" :disabled="blocked || !petReady" @click="prepareChange('configuration')">导入并预览</button></div></div>
    <div class="data-setting-row"><div><strong>当前宠物记忆导出{{ workspace?.pet_name ? `（${workspace.pet_name}）` : '' }}</strong><p>完整聊天与旧摘要导出为 JSON 文本；语义记忆仅导出已经确认的内容。</p></div><div class="data-row-actions data-memory-actions"><AppSelect variant="stitch" label="记忆导出范围" v-model="memoryScope" :disabled="blocked" :options="[{ id: 'chat', label: '完整聊天与旧摘要' }, { id: 'memory', label: '已确认语义记忆' }]" /><button class="button ghost" type="button" :disabled="blocked || !petReady" @click="exportData(memoryScope === 'memory' ? 'memory' : 'chat')">导出记忆文档</button></div></div>
    <div class="data-setting-row"><div><strong>当前宠物原图集素材</strong><p>仅复制当前登记的单张 PNG / WebP 原图，不带参考照片，不重绘图集。</p></div><button class="button ghost" type="button" :disabled="blocked || !workspace?.has_atlas" @click="exportData('atlas')">导出素材图集</button></div>
    </section>
    <section class="data-settings-card"><header><h3>分享与便携包制作</h3><p>干净模板不含宠物资料；Windows 便携包可带所选宠物的原动作素材和当前程序。</p></header>
      <div class="data-setting-row"><div><strong>干净运行模板</strong><p>保留现有模板入口。模板不含宠物照片、故事、聊天、密钥和本机路径。</p></div><button class="button ghost" type="button" :disabled="blocked" @click="createTemplate"><PackageCheck :size="16" />准备干净模板</button></div>
      <div class="data-setting-row"><div><strong>Windows 便携包</strong><p>选择已完成宠物，核对范围后制作本机 ZIP；主图单独勾选，接收方需 WebView2 Runtime。</p></div><button class="button ghost" type="button" :disabled="blocked" @click="showSharePackage = true">制作便携包</button></div>
      <div v-if="showDevTools" class="data-setting-row"><div><strong>Mac 本地构建准备（开发模式）</strong><p>保存本地配置，准备工作流模板与所选宠物输入；未联网核验，不上传素材。</p></div><button class="button ghost" type="button" :disabled="blocked" @click="showMacBuild = true">准备 Mac 构建文件</button></div>
      <p class="data-security-note"><ShieldCheck :size="16" />私人故事与照片不进入干净模板；公开分享前需单独核对。</p>
    </section>
    <section class="data-settings-card data-danger-card"><header><h3>单宠重置与快照恢复</h3><p>{{ loading ? '正在读取当前宠物…' : workspace?.pet_name ? `当前目标：${workspace.pet_name}。执行前会保存对应范围快照，操作需两次确认。` : '尚无当前宠物，创建或启用宠物后可用。' }}</p></header>
      <div class="data-setting-row"><div><strong>重置陪伴成长数据</strong><p>等级回到 1，经验、全部互动计数、时长及连续天数清零；保留聊天、记忆、故事和图片。</p></div><button class="button ghost data-danger-button" type="button" :disabled="blocked || !petReady" @click="prepareChange('reset_companion')">重置陪伴数据</button></div>
      <div class="data-setting-row"><div><strong>清空聊天与旧摘要</strong><p>清空完整聊天、习惯词表及旧摘要，取消未完成记忆提炼；保留已确认语义记忆、陪伴成长和其他宠物。</p></div><button class="button ghost data-danger-button" type="button" :disabled="blocked || !petReady" @click="prepareChange('clear_chat')">清空聊天记录</button></div>
      <div class="data-setting-row"><div><strong>恢复最近一次清理快照</strong><p>{{ workspace?.latest_snapshot ? `最近快照：${workspace.pet_name} · ${workspace.latest_snapshot.created_at} · ${workspace.latest_snapshot.scope}` : '当前宠物尚无可恢复快照。' }}</p><p>仅恢复快照范围，会覆盖该范围内此后产生的新数据；其余模块不受影响。</p></div><button class="button ghost" type="button" :disabled="blocked || !workspace?.latest_snapshot" @click="prepareChange('restore_snapshot')">恢复最近快照</button></div>
    </section>
    <p v-if="result" class="inline-success" role="status">{{ result }}</p>
    <p v-if="error && !showRestoreConfirm && !pendingChange" class="inline-alert" role="alert">{{ error }}</p>
    <SharePackageDialog v-if="showSharePackage" @close="showSharePackage = false" />
    <MacBuildDialog v-if="showMacBuild" @close="showMacBuild = false" />
    <ConfirmDialog v-if="pendingChange" :key="`${pendingChange.token}-${confirmStep}`" class="data-change-dialog" :title="`${changeTitles[pendingChange.kind]} · ${confirmStep === 1 ? '核对范围' : '最终确认'}`" :description="`目标宠物：${pendingChange.pet_name}。${confirmStep === 1 ? '本次仅处理以下范围，目前尚未执行。' : '继续将创建本机快照，并覆盖所列目标范围。'}`" :confirm-label="confirmStep === 1 ? '范围正确，继续' : '确认并执行'" danger :busy="Boolean(busyAction)" @cancel="closeChange" @confirm="confirmChange">
      <div class="backup-scope"><strong>操作范围</strong><p>{{ pendingChange.scope }}</p></div><div v-if="pendingChange.fields.length" class="backup-scope"><strong>将应用的设置</strong><ul><li v-for="field in pendingChange.fields" :key="field">{{ field }}</li></ul></div><ul class="backup-warnings"><li v-for="warning in pendingChange.warnings" :key="warning">{{ warning }}</li></ul>
    </ConfirmDialog>
    <ConfirmDialog v-if="showRestoreConfirm && restoreInspection" :key="restoreStep" class="backup-restore-dialog" :title="restoreStep === 1 ? '恢复个人备份 · 核对范围' : '恢复个人备份 · 最终确认'" description="备份已完成检查。恢复将覆盖对应的当前数据，执行前会自动创建当前数据的个人备份。" :confirm-label="restoreStep === 1 ? '范围正确，继续' : '确认恢复'" danger :busy="busyAction === 'restore'" @cancel="closeRestoreInspection" @confirm="restoreBackup">
      <dl class="backup-metadata"><div><dt>创建时间</dt><dd>{{ restoreInspection.created_at || "未记录" }}</dd></div><div><dt>文件数量</dt><dd>{{ restoreInspection.file_count }} 个</dd></div><div><dt>文件大小</dt><dd>{{ Math.max(1, Math.ceil(restoreInspection.byte_count / 1024)) }} KB</dd></div></dl>
      <div class="backup-scope"><strong>包含内容</strong><ul><li v-for="item in restoreInspection.includes" :key="item"><PackageCheck :size="16" aria-hidden="true" />{{ item }}</li></ul></div>
      <ul v-if="restoreInspection.warnings.length" class="backup-warnings"><li v-for="warning in restoreInspection.warnings" :key="warning">{{ warning }}</li></ul>
      <p v-if="error" class="inline-alert" role="alert">{{ error }}</p>
    </ConfirmDialog>
  </section>
</template>
