<script setup lang="ts">
import AppSelect from "../../components/AppSelect.vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { PlugZap, ShieldCheck, Trash2 } from "@lucide/vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import "./secondary-workspaces.css";
import "./settings-v4.css";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import type { ProviderSummary } from "../../types/runtime";

interface ProviderBaseline {
  baseUrl: string;
  model: string;
  enabled: boolean;
}

const emit = defineEmits<{ dirtyChanged: [dirty: boolean]; busyChanged: [busy: boolean] }>();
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
const busy = computed(() => saving.value || testing.value);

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
  if (busy.value || provider.id === selectedId.value) return;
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
  if (!selectedId.value || busy.value || (!dirty.value && selectedProvider.value?.active)) return;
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
    message.value = "设置已保存。";
  } catch (reason) {
    messageKind.value = "error";
    message.value = toUserFacingError(reason, "配置没有保存，请检查后重试。");
  } finally {
    saving.value = false;
  }
}

function restoreDraft() {
  if (busy.value || !selectedProvider.value) return;
  // 还原只清理编辑草稿，不写入服务配置或系统凭据库。
  applyProvider(selectedProvider.value);
  messageKind.value = "success";
  message.value = "已还原为保存的配置。";
}

async function testDraft() {
  if (!selectedId.value || busy.value) return;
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
watch([baseUrl, model, apiKey, enabled, clearSavedKey], () => {
  if (dirty.value && messageKind.value === "success") message.value = "";
});

onMounted(refresh);
watch(busy, value => emit("busyChanged", value), { flush: "sync" });
onBeforeUnmount(() => { emit("dirtyChanged", false); emit("busyChanged", false); });
function selectProvider(id: string) { const provider = providers.value.find(item => item.id === id); if (provider) requestProvider(provider); }
</script>

<template>
  <div class="provider-workspace settings-v4 provider-settings-v4">
    <div v-if="loadingProviders" class="s-state" role="status">正在读取服务配置…</div>
    <div v-else-if="!providers.length" class="s-state" role="alert"><strong>暂时无法读取服务</strong><span>{{ message || '没有读取到可配置的服务。' }}</span><button class="s-button" type="button" @click="refresh">重新读取</button></div>
    <form v-else-if="selectedId" class="provider-workspace provider-settings-form" :aria-busy="busy" @submit.prevent="save">
      <div class="settings-fields" :inert="busy || undefined">
        <section class="content-section">
          <header class="section-heading"><h2>服务配置</h2><span>连接当前使用的对话服务</span></header>
          <div class="provider-setting-row"><div class="provider-row-copy"><strong>服务提供方</strong><small>{{ selectedProvider?.active ? '当前使用' : '保存后设为当前' }}</small></div><div class="provider-row-control"><AppSelect variant="stitch" :model-value="selectedId" :options="providers.map(p => ({ id: p.id, label: p.display_name }))" label="服务提供方" @update:model-value="selectProvider" /></div></div>
          <div class="provider-setting-row"><div class="provider-row-copy"><strong>模型</strong><small>选择或输入服务支持的模型名称</small></div><div class="provider-row-control"><AppSelect variant="stitch" v-model="model" :options="selectedProvider?.models ?? []" editable label="模型" placeholder="输入或选择模型" /></div></div>
          <label class="provider-setting-row"><span class="provider-row-copy"><strong>接口地址</strong><small>使用服务提供方给出的兼容接口地址</small></span><span class="provider-row-control"><input v-model="baseUrl" aria-label="接口地址" inputmode="url" autocomplete="url" /></span></label>
        </section>
        <section class="content-section">
          <header class="section-heading"><h2>密钥与启用</h2><span>已保存的密钥不回显明文</span></header>
          <div class="provider-setting-row"><label class="provider-row-copy" for="provider-api-key"><strong>替换接口密钥</strong><small>{{ apiKey.trim() ? '新密钥将在保存后生效' : clearSavedKey ? '保存后清除密钥' : selectedProvider?.key_configured ? '密钥已存入本机凭据库' : '尚未配置接口密钥' }}</small></label><div class="provider-row-control provider-key-control"><input id="provider-api-key" v-model="apiKey" aria-label="替换接口密钥" type="password" autocomplete="new-password" :placeholder="selectedProvider?.key_configured ? '留空保留已保存密钥' : '输入接口密钥'" /><button v-if="selectedProvider?.key_configured && !clearSavedKey" class="s-button quiet danger" type="button" @click="confirmClearKey = true"><Trash2 :size="15" />清除密钥</button></div></div>
          <label class="switch-row"><span><strong>启用此服务</strong><small>保存后生效，对话同时遵循隐私设置中的云端开关</small></span><input v-model="enabled" type="checkbox" role="switch" /></label>
          <p class="settings-helper"><ShieldCheck :size="14" />测试使用当前草稿，不会自动保存；密钥只在保存后替换或清除。</p>
        </section>
      </div>
      <footer class="s-form-footer"><span :class="{ 'message-error': messageKind === 'error' && message && !busy }" :role="messageKind === 'error' && message && !busy ? 'alert' : 'status'">{{ saving ? '正在保存设置…' : testing ? '正在测试当前草稿…' : message || (dirty ? '有未保存修改' : selectedProvider?.active ? '设置已保存' : '此服务尚未设为当前') }}</span><div class="s-footer-actions"><button class="s-button" type="button" :disabled="busy" @click="testDraft"><PlugZap :size="16" />{{ testing ? '连接中' : '测试连接' }}</button><button class="s-button" type="button" :disabled="busy || !dirty" @click="restoreDraft">还原修改</button><button class="s-button primary" type="submit" :disabled="busy || (!dirty && selectedProvider?.active)">{{ saving ? '保存中' : '保存并设为当前' }}</button></div></footer>
    </form>
    <footer v-if="loadingProviders || !providers.length || !selectedId" class="s-form-footer"><span role="status">{{ loadingProviders ? '正在读取服务配置…' : '暂时无法保存服务配置' }}</span><div class="s-footer-actions"><button class="s-button" type="button" disabled>测试连接</button><button class="s-button" type="button" disabled>还原修改</button><button class="s-button primary" type="button" disabled>保存并设为当前</button></div></footer>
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
