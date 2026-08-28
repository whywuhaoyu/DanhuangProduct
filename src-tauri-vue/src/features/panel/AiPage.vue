<script setup lang="ts">
import { onMounted, ref } from "vue";
import { Check, Cloud, KeyRound, PlugZap, Save, ShieldCheck } from "@lucide/vue";
import { runtimeApi } from "../../api/runtime";
import type { ProviderSummary } from "../../types/runtime";

const providers = ref<ProviderSummary[]>([]);
const selectedId = ref("");
const baseUrl = ref("");
const model = ref("");
const apiKey = ref("");
const enabled = ref(true);
const message = ref("");
const messageKind = ref<"success" | "error">("success");
const testing = ref(false);
const saving = ref(false);

function select(provider: ProviderSummary) {
  selectedId.value = provider.id;
  baseUrl.value = provider.base_url;
  model.value = provider.model;
  apiKey.value = "";
  enabled.value = provider.enabled;
  message.value = "";
  messageKind.value = "success";
}

async function refresh() {
  try {
    providers.value = await runtimeApi.listProviders();
    const selected = providers.value.find((provider) => provider.id === selectedId.value)
      ?? providers.value.find((provider) => provider.active)
      ?? providers.value[0];
    if (selected) select(selected);
  } catch (reason) {
    messageKind.value = "error";
    message.value = reason instanceof Error ? reason.message : String(reason);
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
      api_key: apiKey.value || undefined,
      make_active: true,
    });
    apiKey.value = "";
    messageKind.value = "success";
    message.value = "配置已保存，接口密钥不会回显。";
  } catch (reason) {
    messageKind.value = "error";
    message.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    saving.value = false;
  }
}

async function test() {
  if (!selectedId.value || testing.value) return;
  testing.value = true;
  message.value = "";
  try {
    const result = await runtimeApi.testProvider(selectedId.value);
    messageKind.value = "success";
    message.value = result.message;
  } catch (reason) {
    messageKind.value = "error";
    message.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    testing.value = false;
  }
}

onMounted(refresh);
</script>

<template>
  <div class="ai-layout">
    <aside class="provider-list-pane">
      <header><span class="eyebrow">服务提供方</span><h2>选择陪聊模型</h2></header>
      <button v-for="provider in providers" :key="provider.id" type="button" :class="{ active: provider.id === selectedId }" @click="select(provider)">
        <div class="provider-icon"><Cloud :size="17" /></div>
        <div><strong>{{ provider.display_name }}</strong><span>{{ provider.model || provider.default_model }}</span></div>
        <Check v-if="provider.active" :size="16" />
      </button>
    </aside>
    <section v-if="selectedId" class="provider-editor-pane">
      <header class="section-heading"><div><span class="eyebrow">连接配置</span><h2>{{ providers.find((item) => item.id === selectedId)?.display_name }}</h2></div><ShieldCheck :size="21" /></header>
      <div class="security-note"><KeyRound :size="18" /><p><strong>密钥只在本机加密保存</strong><span>已有密钥不会回显，也不会进入聊天记录和日志。</span></p></div>
      <form class="provider-form" @submit.prevent="save">
        <label class="field"><span>接口地址</span><input v-model="baseUrl" inputmode="url" /></label>
        <label class="field"><span>模型</span><input v-model="model" list="provider-models" /><datalist id="provider-models"><option v-for="item in providers.find((provider) => provider.id === selectedId)?.models" :key="item" :value="item" /></datalist></label>
        <label class="field"><span>接口密钥</span><input v-model="apiKey" type="password" autocomplete="new-password" placeholder="留空表示保留已有密钥" /></label>
        <label class="switch-row"><span><strong>启用此服务</strong><small>关闭后不会发起云端请求</small></span><input v-model="enabled" type="checkbox" role="switch" /></label>
        <p v-if="message" class="inline-alert" :class="{ 'neutral-alert': messageKind === 'success' }">{{ message }}</p>
        <footer class="form-footer"><button class="button ghost" type="button" :disabled="testing || saving" @click="test"><PlugZap :size="16" />{{ testing ? '连接中' : '测试连接' }}</button><button class="button primary" type="submit" :disabled="saving || testing"><Save :size="16" />{{ saving ? '保存中' : '保存并设为当前' }}</button></footer>
      </form>
    </section>
  </div>
</template>
