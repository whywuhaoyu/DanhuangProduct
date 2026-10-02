<script setup lang="ts">
import { onBeforeUnmount, reactive, ref, watch } from "vue";
import { Download, FolderOpen, LoaderCircle, PackageCheck, RotateCcw } from "@lucide/vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import { pushToast } from "../../composables/feedback";
import type { BackupInspection, BackupRequest, BackupSummary } from "../../types/runtime";

const emit = defineEmits<{ busyChanged: [busy: boolean] }>();
const includes = reactive<Required<BackupRequest>>({
  include_chats: true,
  include_reminders: true,
  include_companion: true,
  include_stories: true,
});
const busyAction = ref("");
watch(busyAction, value => emit("busyChanged", Boolean(value)), { flush: "sync" });
onBeforeUnmount(() => emit("busyChanged", false));
const result = ref("");
const error = ref("");
const showRestoreConfirm = ref(false);
const restoreInspection = ref<BackupInspection | null>(null);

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
    restoreInspection.value = await runtimeApi.inspectPersonalBackup();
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
  busyAction.value = "restore";
  error.value = "";
  result.value = "";
  try {
    const summary = await runtimeApi.restorePersonalBackup(restoreInspection.value.token);
    result.value = `已恢复 ${summary.restored_files} 项文件${summary.restored_sections.length ? `：${summary.restored_sections.join("、")}` : "。"}`;
    showRestoreConfirm.value = false;
    restoreInspection.value = null;
    pushToast("个人备份已恢复", "success");
  } catch (reason) {
    const message = toUserFacingError(reason, "备份没有恢复，请确认文件来自蛋黄桌宠。");
    if (message === "未选择备份文件") {
      showRestoreConfirm.value = false;
      restoreInspection.value = null;
      return;
    }
    error.value = message;
  } finally {
    busyAction.value = "";
  }
}

function closeRestoreInspection() {
  if (busyAction.value === "restore") return;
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
  <section class="data-management" aria-label="个人数据管理">
    <header><div><span class="eyebrow">个人数据</span><h3>备份、恢复与干净模板</h3></div><PackageCheck :size="20" /></header>
    <div class="backup-options" :inert="Boolean(busyAction) || undefined">
      <label class="check-row"><input v-model="includes.include_chats" type="checkbox" /><span>聊天记录与外观</span></label>
      <label class="check-row"><input v-model="includes.include_reminders" type="checkbox" /><span>提醒与历史</span></label>
      <label class="check-row"><input v-model="includes.include_companion" type="checkbox" /><span>陪伴记录</span></label>
      <label class="check-row"><input v-model="includes.include_stories" type="checkbox" /><span>故事与图片</span></label>
    </div>
    <div class="data-action-row">
      <button class="button primary" type="button" :disabled="Boolean(busyAction)" @click="createBackup"><LoaderCircle v-if="busyAction === 'backup'" class="spinning" :size="16" /><Download v-else :size="16" />{{ busyAction === "backup" ? "备份中" : "创建个人备份" }}</button>
      <button class="button ghost" type="button" :disabled="Boolean(busyAction)" @click="createTemplate"><LoaderCircle v-if="busyAction === 'template'" class="spinning" :size="16" /><PackageCheck v-else :size="16" />{{ busyAction === "template" ? "准备中" : "准备干净模板" }}</button>
      <button class="icon-button subtle" type="button" title="打开备份目录" :disabled="Boolean(busyAction)" @click="openFolder"><LoaderCircle v-if="busyAction === 'folder'" class="spinning" :size="16" /><FolderOpen v-else :size="16" /></button>
    </div>
    <div class="data-restore-row"><span>先检查备份包含的内容，再确认恢复。</span><button class="button ghost" type="button" :disabled="Boolean(busyAction)" @click="inspectBackup"><LoaderCircle v-if="busyAction === 'inspect'" class="spinning" :size="16" /><RotateCcw v-else :size="16" />{{ busyAction === "inspect" ? "检查中" : "检查并恢复" }}</button></div>
    <p v-if="result" class="inline-success">{{ result }}</p>
    <p v-if="error" class="inline-alert">{{ error }}</p>
    <ConfirmDialog v-if="showRestoreConfirm && restoreInspection" title="恢复这个个人备份？" description="已完成格式、路径、体积和必要文件检查。请核对范围后再执行。" confirm-label="确认恢复" danger :busy="busyAction === 'restore'" @cancel="closeRestoreInspection" @confirm="restoreBackup">
      <dl class="restore-inspection-meta"><div><dt>创建时间</dt><dd>{{ restoreInspection.created_at || "未记录" }}</dd></div><div><dt>文件数量</dt><dd>{{ restoreInspection.file_count }} 个</dd></div><div><dt>文件大小</dt><dd>{{ Math.max(1, Math.ceil(restoreInspection.byte_count / 1024)) }} KB</dd></div></dl>
      <div class="restore-scope"><strong>包含内容</strong><span v-for="item in restoreInspection.includes" :key="item">{{ item }}</span></div>
      <ul class="restore-warning-list"><li v-for="warning in restoreInspection.warnings" :key="warning">{{ warning }}</li></ul>
    </ConfirmDialog>
  </section>
</template>
