<script setup lang="ts">
import AppSelect from "../../components/AppSelect.vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Check, Cloud, KeyRound, PlugZap, Save, ShieldCheck, Trash2 } from "@lucide/vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import type { ProviderSummary } from "../../types/runtime";

interface ProviderBaseline {
  baseUrl: string;
  model: string;
  enabled: boolean;
}

const emit = defineEmits<{ dirtyChanged: [dirty: boolean] }>();
const providers = ref<ProviderSummary[]>([]);
const selectedId = ref("");
const baseUrl = ref("");
const model = ref("");
const apiKey = ref("");
const enabled = ref(true);
const clearSavedKey = ref(false);
const baseline = ref<ProviderBaseline | null>(null);
const message = ref("");
const messageKind = ref<"success" | "error">("success");
const testing = ref(false);
const saving = ref(false);
const loadingProviders = ref(true);
const pendingProvider = ref<ProviderSummary | null>(null);
const confirmClearKey = ref(false);

const selectedProvider = computed(() => providers.value.find((provider) => provider.id === selectedId.value) ?? null);
const dirty = computed(() => {
  if (!baseline.value) return false;
  return baseUrl.value !== baseline.value.baseUrl
    || model.value !== baseline.value.model
    || enabled.value !== baseline.value.enabled
    || Boolean(apiKey.value.trim())
    || clearSavedKey.value;
});

function applyProvider(provider: ProviderSummary) {
  selectedId.value = provider.id;
  baseUrl.value = provider.base_url;
  model.value = provider.model;
  apiKey.value = "";
  enabled.value = provider.enabled;
  clearSavedKey.value = false;
  baseline.value = { baseUrl: provider.base_url, model: provider.model, enabled: provider.enabled };
  message.value = "";
  messageKind.value = "success";
}

function requestProvider(provider: ProviderSummary) {
  if (provider.id === selectedId.value) return;
  if (dirty.value) {
    pendingProvider.value = provider;
    return;
  }
  applyProvider(provider);
}

function discardAndSwitch() {
  if (!pendingProvider.value) return;
  const provider = pendingProvider.value;
  pendingProvider.value = null;
  applyProvider(provider);
}

async function refresh() {
  loadingProviders.value = true;
  message.value = "";
  try {
    providers.value = await runtimeApi.listProviders();
    const selected = providers.value.find((provider) => provider.id === selectedId.value)
      ?? providers.value.find((provider) => provider.active)
      ?? providers.value[0];
    if (selected) applyProvider(selected);
  } catch (reason) {
    messageKind.value = "error";
    message.value = toUserFacingError(reason, "暂时无法读取 AI 服务配置，请重新打开此页。");
  } finally {
    loadingProviders.value = false;
  }
}

async function save() {
  if (!selectedId.value || saving.value) return;
  saving.value = true;
  message.value = "";
  try {
    providers.value = await runtimeApi.updateProvider({
      provider_id: selectedId.value,
      base_url: baseUrl.value,
      model: model.value,
      enabled: enabled.value,
      api_key: apiKey.value.trim() || undefined,
      clear_saved_key: clearSavedKey.value && !apiKey.value.trim(),
      make_active: true,
    });
    const saved = providers.value.find((provider) => provider.id === selectedId.value);
    if (saved) applyProvider(saved);
    messageKind.value = "success";
    message.value = "配置已保存，接口密钥只保存在系统凭据库中。";
  } catch (reason) {
    messageKind.value = "error";
    message.value = toUserFacingError(reason, "配置没有保存，请检查后重试。");
  } finally {
    saving.value = false;
  }
}

async function testDraft() {
  if (!selectedId.value || testing.value) return;
  testing.value = true;
  message.value = "";
  try {
    const result = await runtimeApi.testProviderDraft({
      provider_id: selectedId.value,
      base_url: baseUrl.value,
      model: model.value,
      api_key: apiKey.value.trim() || undefined,
      clear_saved_key: clearSavedKey.value,
    });
    messageKind.value = result.success ? "success" : "error";
    message.value = result.message;
  } catch (reason) {
    messageKind.value = "error";
    message.value = toUserFacingError(reason, "当前草稿配置连接失败，请检查地址、模型、密钥和额度。");
  } finally {
    testing.value = false;
  }
}

function markKeyForRemoval() {
  apiKey.value = "";
  clearSavedKey.value = true;
  confirmClearKey.value = false;
  messageKind.value = "success";
  message.value = "保存后会清除系统凭据库中的接口密钥。";
}

watch(apiKey, (value) => {
  if (value.trim()) clearSavedKey.value = false;
});
watch(dirty, (value) => emit("dirtyChanged", value), { immediate: true });

onMounted(refresh);
onBeforeUnmount(() => emit("dirtyChanged", false));
</script>

<template>
  <div class="ai-layout">
    <aside class="provider-list-pane">
      <header><span class="eyebrow">服务提供方</span><h2>选择陪聊模型</h2></header>
      <div v-if="loadingProviders" class="loading-state compact-loading">正在读取 AI 服务...</div>
      <div v-else-if="!providers.length" class="empty-state compact-empty">
        <strong>AI 服务暂时不可用</strong>
        <span>{{ message || "没有读取到可配置的服务。" }}</span>
        <button class="button ghost" type="button" @click="refresh">重新读取</button>
      </div>
      <button v-for="provider in providers" :key="provider.id" type="button" :class="{ active: provider.id === selectedId }" @click="requestProvider(provider)">
        <div class="provider-icon"><Cloud :size="17" /></div>
        <div><strong>{{ provider.display_name }}</strong><span>{{ provider.model || provider.default_model }}</span></div>
        <Check v-if="provider.active" :size="16" />
      </button>
    </aside>
    <section v-if="selectedId" class="provider-editor-pane">
      <header class="section-heading">
        <div><span class="eyebrow">连接配置</span><h2>{{ selectedProvider?.display_name }}</h2></div>
        <span class="status-pill" :class="selectedProvider?.key_configured && !clearSavedKey ? 'status-pill--sage' : 'status-pill--neutral'">
          <ShieldCheck :size="14" />{{ clearSavedKey ? "待清除密钥" : selectedProvider?.key_configured ? "密钥已保存" : "未配置密钥" }}
        </span>
      </header>
      <div class="security-note"><KeyRound :size="18" /><p><strong>密钥交给系统凭据库</strong><span>应用只读取是否已配置，不回显明文，也不写入 JSON、日志或备份。</span></p></div>
      <form class="provider-form" @submit.prevent="save">
        <label class="field"><span>接口地址</span><input v-model="baseUrl" inputmode="url" autocomplete="url" /></label>
        <label class="field"><span>模型</span><AppSelect v-model="model" :options="selectedProvider?.models ?? []" editable label="模型" placeholder="输入或选择模型" /></label>
        <label class="field"><span>替换接口密钥</span><input v-model="apiKey" type="password" autocomplete="new-password" :placeholder="selectedProvider?.key_configured ? '输入新密钥，保存后替换' : '输入接口密钥'" /></label>
        <div v-if="selectedProvider?.key_configured && !clearSavedKey" class="key-actions">
          <button class="button ghost danger-text" type="button" :disabled="saving || testing" @click="confirmClearKey = true"><Trash2 :size="15" />清除已保存密钥</button>
        </div>
        <label class="switch-row"><span><strong>启用此服务</strong><small>关闭后不会发起云端请求</small></span><input v-model="enabled" type="checkbox" role="switch" /></label>
        <p v-if="message" class="inline-alert" :class="{ 'neutral-alert': messageKind === 'success' }">{{ message }}</p>
        <footer class="form-footer">
          <span v-if="dirty" class="unsaved-indicator">有未保存修改</span>
          <button class="button ghost" type="button" :disabled="testing || saving" @click="testDraft"><PlugZap :size="16" />{{ testing ? "连接中" : "测试当前草稿" }}</button>
          <button class="button primary" type="submit" :disabled="saving || testing || !dirty"><Save :size="16" />{{ saving ? "保存中" : "保存并设为当前" }}</button>
        </footer>
      </form>
    </section>
    <ConfirmDialog
      v-if="pendingProvider"
      title="放弃未保存的 AI 配置？"
      :description="`切换到${pendingProvider.display_name}后，当前地址、模型或密钥修改不会保留。`"
      confirm-label="放弃并切换"
      @cancel="pendingProvider = null"
      @confirm="discardAndSwitch"
    />
    <ConfirmDialog
      v-if="confirmClearKey"
      title="清除接口密钥？"
      description="保存配置后，此服务的密钥会从系统凭据库删除。之后只能使用本地陪伴，直到重新配置。"
      confirm-label="确认清除"
      danger
      @cancel="confirmClearKey = false"
      @confirm="markKeyForRemoval"
    />
  </div>
</template>
