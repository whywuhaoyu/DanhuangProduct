<script setup lang="ts">
import ColorField from "../../components/ColorField.vue";
import AppSelect from "../../components/AppSelect.vue";
import { computed, onBeforeUnmount, reactive, ref, watch } from "vue";
import { Check, Save, ShieldCheck } from "@lucide/vue";
import DataManagementPanel from "./DataManagementPanel.vue";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import type { PanelTheme, SettingsPatch, SettingsSummary } from "../../types/runtime";
import "./appearance.css";
import "./secondary-workspaces.css";

const props = defineProps<{
  mode: "behavior" | "patrol" | "appearance" | "security" | "settings";
  settings: SettingsSummary;
  notes?: string[];
  advanced?: boolean;
  variant?: "default" | "stitch";
}>();
const emit = defineEmits<{ saved: []; dirtyChanged: [value: boolean]; busyChanged: [value: boolean] }>();
const draft = reactive<SettingsSummary>({ ...props.settings, quick_menu_actions: [...props.settings.quick_menu_actions] });
const saving = ref(false);
const dataBusy = ref(false);
const busy = computed(() => saving.value || dataBusy.value);
const message = ref("");
const messageIsError = ref(false);

const themes: Array<{ id: PanelTheme; label: string; note: string }> = [
  { id: "dawn", label: "晨光纸页", note: "柔和暖白与蜂蜜棕" },
  { id: "clear", label: "清透工作台", note: "冷白、青灰与清晰边界" },
  { id: "garden", label: "窗边绿意", note: "鼠尾草绿与安静灰白" },
  { id: "night", label: "夜间陪伴", note: "深灰背景与低亮暖光" },
];

watch(
  () => props.settings,
  (settings, previousSettings) => {
    for (const key of Object.keys(settings) as Array<keyof SettingsSummary>) {
      if (JSON.stringify(draft[key]) !== JSON.stringify(previousSettings[key])) continue;
      const value = settings[key];
      Object.assign(draft, { [key]: Array.isArray(value) ? [...value] : value });
    }
  },
  { deep: true },
);

function patchForMode(): SettingsPatch {
  if (props.mode === "behavior") {
    return {
      talk_enabled: draft.talk_enabled,
      talk_interval: draft.talk_interval,
      talk_after_interaction_delay: draft.talk_after_interaction_delay,
      idle_action_interval: draft.idle_action_interval,
      animation_speed: draft.animation_speed,
    };
  }
  if (props.mode === "patrol") {
    return {
      roam_enabled: draft.roam_enabled,
      roam_interval: draft.roam_interval,
      roam_speed: draft.roam_speed,
      roam_distance: draft.roam_distance,
      roam_allow_center: draft.roam_allow_center,
      roam_current_monitor_only: draft.roam_current_monitor_only,
      multi_monitor_roam: draft.multi_monitor_roam,
      primary_monitor_edge_only: draft.primary_monitor_edge_only,
      secondary_monitor_full_roam: draft.secondary_monitor_full_roam,
    };
  }
  if (props.mode === "appearance") {
    return {
      scale: draft.scale,
      opacity: draft.opacity,
      bubble_style: draft.bubble_style,
      bubble_fill: draft.bubble_fill,
      bubble_outline: draft.bubble_outline,
      bubble_text: draft.bubble_text,
      bubble_duration: draft.bubble_duration,
      panel_theme: draft.panel_theme,
    };
  }
  if (props.mode === "security") {
    return { ai_enabled: draft.ai_enabled, ai_fallback_enabled: draft.ai_fallback_enabled };
  }
  return {
    always_on_top: draft.always_on_top,
    keep_on_screen: draft.keep_on_screen,
    lock_size_across_monitors: draft.lock_size_across_monitors,
    drag_sensitivity: draft.drag_sensitivity,
    inertia: draft.inertia,
    panel_advanced: draft.panel_advanced,
  };
}

const dirty = computed(() => Object.entries(patchForMode()).some(([key, value]) => JSON.stringify(value) !== JSON.stringify(props.settings[key as keyof SettingsSummary])));
watch(dirty, value => emit("dirtyChanged", value), { immediate: true });
watch(draft, () => { if (dirty.value && !messageIsError.value) message.value = ""; });
onBeforeUnmount(() => emit("dirtyChanged", false));
watch(busy, value => emit("busyChanged", value), { flush: "sync" });
onBeforeUnmount(() => emit("busyChanged", false));

function restoreSaved() {
  if (busy.value) return;
  Object.assign(draft, props.settings, { quick_menu_actions: [...props.settings.quick_menu_actions] });
  message.value = "已还原为保存的设置";
  messageIsError.value = false;
}

async function save() {
  if (busy.value) return;
  saving.value = true;
  message.value = "";
  messageIsError.value = false;
  try {
    await runtimeApi.updateSettings(patchForMode());
    message.value = "设置已保存";
    emit("saved");
  } catch (reason) {
    message.value = toUserFacingError(reason, "设置没有保存，请稍后重试。");
    messageIsError.value = true;
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <form class="settings-form page-flow" :class="{ 'appearance-stitch': variant === 'stitch' }" :data-settings-mode="mode" :aria-busy="busy" @submit.prevent="save">
    <div class="settings-fields" :inert="saving || undefined">
    <section v-if="mode === 'behavior'" class="content-section">
      <header class="section-heading"><div><span class="eyebrow">互动节奏</span><h2>它什么时候开口、什么时候活动</h2></div></header>
      <label class="switch-row"><span><strong>偶尔主动说话</strong><small>关闭后仍可双击互动和打开对话</small></span><input v-model="draft.talk_enabled" type="checkbox" role="switch" /></label>
      <div class="range-grid">
        <label class="range-field"><span>主动说话间隔</span><input v-model.number="draft.talk_interval" type="range" min="20" max="1800" step="20" /><output>{{ Math.round(draft.talk_interval / 60) }} 分钟</output></label>
        <label class="range-field"><span>空闲动作间隔</span><input v-model.number="draft.idle_action_interval" type="range" min="5" max="300" step="5" /><output>{{ Math.round(draft.idle_action_interval) }} 秒</output></label>
        <label class="range-field"><span>动作速度</span><input v-model.number="draft.animation_speed" type="range" min="0.2" max="3" step="0.1" /><output>{{ draft.animation_speed.toFixed(1) }}×</output></label>
        <label class="range-field"><span>互动后静默</span><input v-model.number="draft.talk_after_interaction_delay" type="range" min="0" max="120" step="5" /><output>{{ Math.round(draft.talk_after_interaction_delay) }} 秒</output></label>
      </div>
    </section>

    <section v-else-if="mode === 'patrol'" class="content-section">
      <header class="section-heading"><div><span class="eyebrow">桌面巡游</span><h2>控制活动范围和多屏行为</h2></div></header>
      <label class="switch-row"><span><strong>允许自动巡游</strong><small>拖动桌宠时会立即停止当前巡游</small></span><input v-model="draft.roam_enabled" type="checkbox" role="switch" /></label>
      <div class="range-grid">
        <label class="range-field"><span>巡游间隔</span><input v-model.number="draft.roam_interval" type="range" min="3" max="180" step="1" /><output>{{ Math.round(draft.roam_interval) }} 秒</output></label>
        <label class="range-field"><span>移动速度</span><input v-model.number="draft.roam_speed" type="range" min="0.5" max="12" step="0.1" /><output>{{ draft.roam_speed.toFixed(1) }}</output></label>
        <label class="range-field"><span>单次距离</span><input v-model.number="draft.roam_distance" type="range" min="30" max="900" step="10" /><output>{{ Math.round(draft.roam_distance) }} px</output></label>
      </div>
      <div class="settings-list">
        <label class="check-row"><input v-model="draft.roam_allow_center" type="checkbox" /><span>允许走到屏幕中央区域</span></label>
      </div>
      <div v-if="advanced" class="settings-list advanced-settings">
        <label class="check-row"><input v-model="draft.multi_monitor_roam" type="checkbox" /><span>允许跨显示器巡游</span></label>
        <label class="check-row"><input v-model="draft.roam_current_monitor_only" type="checkbox" /><span>始终限制在当前显示器</span></label>
        <label class="check-row"><input v-model="draft.primary_monitor_edge_only" type="checkbox" /><span>主屏只沿边缘活动</span></label>
        <label class="check-row"><input v-model="draft.secondary_monitor_full_roam" type="checkbox" /><span>副屏允许完整区域活动</span></label>
      </div>
      <p v-else class="settings-helper">多显示器和边缘巡游属于高级选项，可在“通用”中打开“显示高级设置”后调整。</p>
    </section>

    <template v-else-if="mode === 'appearance'">
      <section class="content-section">
        <header class="section-heading"><h2>界面主题</h2></header>
        <div v-if="variant === 'stitch'" class="appearance-label"><strong>配色方案</strong><p>保存后应用到控制面板，保留原来的四种主题配置。</p></div>
        <div class="theme-picker">
          <button v-for="theme in themes" :key="theme.id" type="button" :aria-label="theme.label" :aria-pressed="draft.panel_theme === theme.id" :class="[`theme-${theme.id}`, { active: draft.panel_theme === theme.id }]" @click="draft.panel_theme = theme.id">
            <i aria-hidden="true" /><span><strong>{{ theme.label }}</strong><small v-if="variant !== 'stitch'">{{ theme.note }}</small><Check v-if="draft.panel_theme === theme.id" :size="16" /></span>
          </button>
        </div>
      </section>
      <section class="content-section">
        <header class="section-heading"><h2>桌宠形态与显示</h2></header>
        <div class="range-grid">
          <label class="range-field"><span>桌宠大小</span><input v-model.number="draft.scale" type="range" min="0.2" max="1.5" step="0.02" /><output>{{ Math.round(draft.scale * 100) }}%</output></label>
          <label class="range-field"><span>桌宠透明度</span><input v-model.number="draft.opacity" type="range" min="0.2" max="1" step="0.02" /><output>{{ Math.round(draft.opacity * 100) }}%</output></label>
          <label class="range-field"><span>气泡停留</span><input v-model.number="draft.bubble_duration" type="range" min="1.5" max="20" step="0.5" /><output>{{ draft.bubble_duration.toFixed(1) }} 秒</output></label>
        </div>
        <div class="bubble-design-preview" aria-label="气泡样式预览"><div class="bubble-preview-copy" :data-style="draft.bubble_style" :style="{ backgroundColor: draft.bubble_fill, borderColor: draft.bubble_outline, color: draft.bubble_text }">我在这里，慢慢来就好。</div><span>气泡预览 · 保存后生效</span></div>
        <div class="form-row bubble-controls">
          <label class="field"><span>气泡样式</span><AppSelect label="气泡样式" :variant="variant" v-model="draft.bubble_style" :options="[{ id: 'thought', label: '想法气泡' }, { id: 'rounded', label: '圆角对白' }, { id: 'comic', label: '漫画对白' }, { id: 'minimal', label: '极简' }, { id: 'pixel', label: '像素' }, { id: 'cloud', label: '云朵' }]" /></label>
          <div class="color-field"><span>填充</span><ColorField v-model="draft.bubble_fill" label="填充" /></div>
          <div class="color-field"><span>边线</span><ColorField v-model="draft.bubble_outline" label="边线" /></div>
          <div class="color-field"><span>文字</span><ColorField v-model="draft.bubble_text" label="文字" /></div>
        </div>
      </section>
    </template>

    <section v-else-if="mode === 'security'" class="content-section">
      <header class="section-heading"><div><span class="eyebrow">隐私与本地数据</span><h2>清楚知道哪些内容会被使用</h2></div><ShieldCheck :size="22" /></header>
      <div class="security-facts">
        <p v-for="note in notes" :key="note"><Check :size="16" /><span>{{ note }}</span></p>
      </div>
      <label class="switch-row"><span><strong>允许云端 AI 对话</strong><small>只有主动发送消息时才会调用当前服务</small></span><input v-model="draft.ai_enabled" type="checkbox" role="switch" /></label>
      <label class="switch-row"><span><strong>云端失败时使用本地陪伴</strong><small>不会把失败请求重复发送给其他服务</small></span><input v-model="draft.ai_fallback_enabled" type="checkbox" role="switch" /></label>
      <DataManagementPanel @busy-changed="dataBusy = $event" />
    </section>

    <section v-else class="content-section">
      <header class="section-heading"><div><span class="eyebrow">窗口与操作</span><h2>常用桌面设置</h2></div></header>
      <div class="settings-list">
        <label class="switch-row"><span><strong>桌宠始终置顶</strong><small>保持在普通应用窗口上方</small></span><input v-model="draft.always_on_top" type="checkbox" role="switch" /></label>
        <label class="switch-row"><span><strong>限制在屏幕可见范围</strong><small>拖动和巡游都不会把桌宠留在屏幕外</small></span><input v-model="draft.keep_on_screen" type="checkbox" role="switch" /></label>
        <label class="switch-row"><span><strong>跨屏保持相同大小</strong><small>开启后保持相同像素大小，关闭后跟随显示器缩放</small></span><input v-model="draft.lock_size_across_monitors" type="checkbox" role="switch" /></label>
        <label class="switch-row"><span><strong>显示高级设置</strong><small>在相关页面展示更多细节选项</small></span><input v-model="draft.panel_advanced" type="checkbox" role="switch" /></label>
      </div>
      <div class="range-grid">
        <label class="range-field"><span>拖动灵敏度</span><input v-model.number="draft.drag_sensitivity" type="range" min="0.2" max="2" step="0.1" /><output>{{ draft.drag_sensitivity.toFixed(1) }}</output></label>
        <label class="range-field"><span>移动惯性</span><input v-model.number="draft.inertia" type="range" min="0" max="0.96" step="0.02" /><output>{{ draft.inertia.toFixed(2) }}</output></label>
      </div>
    </section>

    </div>
    <footer class="sticky-form-actions"><span :class="{ 'message-error': messageIsError }" :role="messageIsError ? 'alert' : 'status'">{{ message || (dirty ? "有未保存修改" : "已保存") }}</span><div class="appearance-footer-actions"><button v-if="variant === 'stitch'" class="button ghost" type="button" :disabled="busy || !dirty" @click="restoreSaved">还原修改</button><button class="button primary" type="submit" :disabled="busy"><Save v-if="variant !== 'stitch'" :size="16" />{{ saving ? "保存中" : "保存设置" }}</button></div></footer>
  </form>
</template>
