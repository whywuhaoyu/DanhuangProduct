<script setup lang="ts">
import ColorField from "../../components/ColorField.vue";
import AppSelect from "../../components/AppSelect.vue";
import ModalDialog from "../../components/ModalDialog.vue";
import { computed, onBeforeUnmount, reactive, ref, watch } from "vue";
import { Check } from "@lucide/vue";
import DataManagementPanel from "./DataManagementPanel.vue";
import { runtimeApi } from "../../api/runtime";
import { toUserFacingError } from "../../composables/userError";
import type { PanelNavigation, PanelTheme, SettingsPatch, SettingsSummary } from "../../types/runtime";
import "./appearance.css";
import "./secondary-workspaces.css";
import "./appearance-v4.css";
import "./settings-v4.css";

const props = defineProps<{
  mode: "behavior" | "patrol" | "appearance" | "security" | "settings";
  settings: SettingsSummary;
  notes?: string[];
  advanced?: boolean;
}>();
const emit = defineEmits<{ saved: []; dirtyChanged: [value: boolean]; busyChanged: [value: boolean] }>();
const draft = reactive<SettingsSummary>({ ...props.settings, quick_menu_actions: [...props.settings.quick_menu_actions] });
const saving = ref(false);
const dataBusy = ref(false);
const busy = computed(() => saving.value || dataBusy.value);
const message = ref("");
const messageIsError = ref(false);
const colorOptions = [
  { key: "bubble_fill" as const, label: "填充" },
  { key: "bubble_outline" as const, label: "边线" },
  { key: "bubble_text" as const, label: "文字" },
];
const editingColor = ref<typeof colorOptions[number] | null>(null);

const themes: Array<{ id: PanelTheme; label: string }> = [
  { id: "clear", label: "清透工作台" },
  { id: "dawn", label: "晨光纸页" },
  { id: "garden", label: "窗边绿意" },
  { id: "night", label: "夜间陪伴" },
];
const navigationOptions: Array<{ id: PanelNavigation; label: string }> = [
  { id: "top", label: "顶部" }, { id: "left", label: "左侧" }, { id: "bottom", label: "底部" },
];

const behaviorPresets = [
  { id: "quiet", label: "安静", values: { animation_speed: 0.5, drag_sensitivity: 0.55, inertia: 0.2, talk_interval: 90 } },
  { id: "daily", label: "日常", values: { animation_speed: 0.7, drag_sensitivity: 0.7, inertia: 0.4, talk_interval: 45 } },
  { id: "active", label: "活跃", values: { animation_speed: 0.95, drag_sensitivity: 0.95, inertia: 0.65, talk_interval: 25 } },
] as const;
const selectedBehaviorPreset = computed(() => behaviorPresets.find(preset =>
  Object.entries(preset.values).every(([key, value]) => Math.abs(draft[key as keyof typeof preset.values] - value) < 0.0001),
));

function applyBehaviorPreset(preset: typeof behaviorPresets[number]) {
  if (busy.value) return;
  // Tk 的四项节奏值只写入当前草稿，仍由既有保存入口统一落盘。
  Object.assign(draft, preset.values);
}

function formatDuration(seconds: number) {
  const total = Math.round(seconds * 10) / 10;
  const minutes = Math.floor(total / 60);
  const remainder = Math.round((total % 60) * 10) / 10;
  if (!minutes) return `${total}秒`;
  return remainder ? `${minutes}分${remainder}秒` : `${minutes}分钟`;
}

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
      drag_sensitivity: draft.drag_sensitivity,
      inertia: draft.inertia,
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
      panel_navigation: draft.panel_navigation,
    };
  }
  if (props.mode === "security") {
    return { ai_enabled: draft.ai_enabled, ai_fallback_enabled: draft.ai_fallback_enabled };
  }
  return {
    always_on_top: draft.always_on_top,
    keep_on_screen: draft.keep_on_screen,
    lock_size_across_monitors: draft.lock_size_across_monitors,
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
  if (busy.value || !dirty.value) return;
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
  <form class="settings-form page-flow appearance-stitch settings-v4" :class="{ 'appearance-v4': mode === 'appearance' }" :data-settings-mode="mode" :aria-busy="busy" @submit.prevent="save">
    <div class="settings-fields" :inert="saving || undefined">
    <template v-if="mode === 'behavior'">
      <section class="content-section">
        <header class="section-heading"><h2>节奏预设</h2><span>{{ selectedBehaviorPreset ? `当前：${selectedBehaviorPreset.label}预设` : '当前：自定义' }}</span></header>
        <p class="settings-helper">选择预设将同步调整动作速度、拖动反馈、惯性与说话间隔草稿，点击底部“保存设置”后正式生效。</p>
        <div class="behavior-presets" role="group" aria-label="节奏预设"><button v-for="preset in behaviorPresets" :key="preset.id" type="button" :disabled="busy" :aria-pressed="selectedBehaviorPreset?.id === preset.id" :class="{ active: selectedBehaviorPreset?.id === preset.id }" @click="applyBehaviorPreset(preset)">{{ preset.label }}</button></div>
      </section>
      <section class="content-section">
        <header class="section-heading"><h2>主动陪伴</h2><span>安排主动说话与互动后的静默时间</span></header>
        <label class="switch-row"><span><strong>主动说话</strong><small>空闲时偶尔弹出陪伴短句，关闭后仍可主动聊天和互动</small></span><input v-model="draft.talk_enabled" type="checkbox" role="switch" /></label>
        <fieldset class="settings-control-group" :disabled="!draft.talk_enabled">
          <label class="range-field"><span>说话间隔<small>主动说话之间的最短间隔</small></span><span class="settings-range-control"><input v-model.number="draft.talk_interval" aria-label="主动说话间隔" :aria-valuetext="formatDuration(draft.talk_interval)" type="range" min="20" max="3600" step="5" /><output>{{ formatDuration(draft.talk_interval) }}</output></span></label>
          <label class="range-field"><span>互动后静默<small>点击或拖动后暂时不主动说话</small></span><span class="settings-range-control"><input v-model.number="draft.talk_after_interaction_delay" aria-label="互动后静默" :aria-valuetext="formatDuration(draft.talk_after_interaction_delay)" type="range" min="0" max="120" step="0.1" /><output>{{ formatDuration(draft.talk_after_interaction_delay) }}</output></span></label>
        </fieldset>
      </section>
      <section class="content-section">
        <header class="section-heading"><h2>动作与拖动</h2><span>拖动位置始终跟随鼠标</span></header>
        <div class="settings-control-group">
          <label class="range-field"><span>空闲动作切换<small>空闲时切换可用动作的时间周期</small></span><span class="settings-range-control"><input v-model.number="draft.idle_action_interval" aria-label="空闲动作间隔" :aria-valuetext="formatDuration(draft.idle_action_interval)" type="range" min="5" max="1200" step="5" /><output>{{ formatDuration(draft.idle_action_interval) }}</output></span></label>
          <label class="range-field"><span>动画播放速度<small>调整桌宠动作的播放节奏</small></span><span class="settings-range-control"><input v-model.number="draft.animation_speed" aria-label="动作速度" type="range" min="0.2" max="3" step="0.05" /><output>{{ draft.animation_speed.toFixed(2) }}×</output></span></label>
          <label class="range-field"><span>拖动灵敏度<small>调整拖动动作与释放时的反馈</small></span><span class="settings-range-control"><input v-model.number="draft.drag_sensitivity" aria-label="拖动灵敏度" type="range" min="0.2" max="2" step="0.05" /><output>{{ draft.drag_sensitivity.toFixed(2) }}</output></span></label>
          <label class="range-field"><span>释放惯性<small>松开鼠标后的滑行动量</small></span><span class="settings-range-control"><input v-model.number="draft.inertia" aria-label="移动惯性" type="range" min="0" max="0.96" step="0.01" /><output>{{ draft.inertia.toFixed(2) }}</output></span></label>
        </div>
      </section>
    </template>

    <template v-else-if="mode === 'patrol'">
      <section class="content-section">
        <header class="section-heading"><h2>活动节奏</h2><span>保存时重新安排巡游</span></header>
        <label class="switch-row"><span><strong>允许自动巡游</strong><small>保存后停止旧巡游并按新规则重排，拖动时立即停止</small></span><input v-model="draft.roam_enabled" type="checkbox" role="switch" /></label>
        <fieldset class="settings-control-group" :disabled="!draft.roam_enabled">
          <label class="range-field"><span>巡游间隔<small>两次巡游之间的等待时间</small></span><span class="settings-range-control"><input v-model.number="draft.roam_interval" aria-label="巡游间隔" :aria-valuetext="formatDuration(draft.roam_interval)" type="range" min="3" max="600" step="1" /><output>{{ formatDuration(draft.roam_interval) }}</output></span></label>
          <label class="range-field"><span>移动速度<small>调整巡游的移动节奏</small></span><span class="settings-range-control"><input v-model.number="draft.roam_speed" aria-label="巡游速度" type="range" min="0.5" max="12" step="0.1" /><output>{{ draft.roam_speed.toFixed(1) }}</output></span></label>
          <label class="range-field"><span>单次距离<small>每次沿路线活动的距离</small></span><span class="settings-range-control"><input v-model.number="draft.roam_distance" aria-label="单次巡游距离" type="range" min="30" max="1200" step="10" /><output>{{ Math.round(draft.roam_distance) }}px</output></span></label>
        </fieldset>
      </section>
      <section class="content-section">
        <header class="section-heading"><h2>活动范围</h2><span>按显示器分别约束活动区域</span></header>
        <fieldset class="settings-control-group" :disabled="!draft.roam_enabled">
          <label class="switch-row"><span><strong>允许走到屏幕中央</strong><small>其他屏幕规则未指定时使用此设置</small></span><input v-model="draft.roam_allow_center" type="checkbox" role="switch" /></label>
          <template v-if="advanced">
            <label class="switch-row"><span><strong>始终限制在当前显示器</strong><small>优先于跨屏选项，只在桌宠当前所在屏幕活动</small></span><input v-model="draft.roam_current_monitor_only" type="checkbox" role="switch" /></label>
            <label class="switch-row"><span><strong>允许跨显示器巡游</strong><small>未限制当前显示器时，可在多个屏幕间活动</small></span><input v-model="draft.multi_monitor_roam" type="checkbox" role="switch" /></label>
            <label class="switch-row"><span><strong>主屏只沿边缘活动</strong><small>优先于通用中央设置，减少遮挡主屏内容</small></span><input v-model="draft.primary_monitor_edge_only" type="checkbox" role="switch" /></label>
            <label class="switch-row"><span><strong>副屏允许完整区域活动</strong><small>仅在允许跨屏时覆盖通用中央设置</small></span><input v-model="draft.secondary_monitor_full_roam" type="checkbox" role="switch" /></label>
          </template>
        </fieldset>
        <p v-if="!advanced" class="settings-helper">在“通用”中打开“显示高级设置”，可调整多屏与沿边规则。</p>
      </section>
    </template>

    <template v-else-if="mode === 'appearance'">
      <section class="content-section">
        <header class="section-heading"><h2>界面配色</h2><span>按环境光线选择</span></header>
        <div class="theme-picker">
          <button v-for="theme in themes" :key="theme.id" type="button" :aria-label="theme.label" :aria-pressed="draft.panel_theme === theme.id" :class="[`theme-${theme.id}`, { active: draft.panel_theme === theme.id }]" @click="draft.panel_theme = theme.id">
            <i aria-hidden="true" /><span><strong>{{ theme.label }}</strong><Check v-if="draft.panel_theme === theme.id" :size="16" /></span>
          </button>
        </div>
      </section>
      <section class="content-section">
        <header class="section-heading"><h2>导航位置</h2><span>保存后生效，下次打开保持</span></header>
        <div class="v4-navigation-picker" role="group" aria-label="导航位置"><button v-for="option in navigationOptions" :key="option.id" type="button" :aria-pressed="draft.panel_navigation === option.id" :class="{ active: draft.panel_navigation === option.id }" @click="draft.panel_navigation = option.id">{{ option.label }}</button></div>
      </section>
      <section class="content-section">
        <header class="section-heading"><h2>桌宠显示</h2><span>独立于主界面显示属性</span></header>
        <div class="range-grid">
          <label class="range-field"><span>桌宠大小<small>在桌面占用的相对缩放</small></span><input v-model.number="draft.scale" type="range" min="0.2" max="1.5" step="0.02" /><output>{{ Math.round(draft.scale * 100) }}%</output></label>
          <label class="range-field"><span>桌宠透明度<small>非悬停静歇时的通透度</small></span><input v-model.number="draft.opacity" type="range" min="0.2" max="1" step="0.02" /><output>{{ Math.round(draft.opacity * 100) }}%</output></label>
          <label class="range-field"><span>气泡停留<small>桌面提醒与说话消失前时长</small></span><input v-model.number="draft.bubble_duration" type="range" min="1.5" max="20" step="0.5" /><output>{{ draft.bubble_duration.toFixed(1) }}秒</output></label>
        </div>
      </section>
      <section class="content-section">
        <header class="section-heading"><h2>气泡外观</h2><span>桌面提示与闲聊气泡定制</span></header>
        <div class="bubble-design-preview" aria-label="气泡样式预览"><div class="bubble-preview-copy" :data-style="draft.bubble_style" :style="{ backgroundColor: draft.bubble_fill, borderColor: draft.bubble_outline, color: draft.bubble_text }">我在这里，慢慢来就好。</div><span>效果预览</span></div>
        <div class="v4-bubble-config">
          <AppSelect label="气泡样式" variant="stitch" v-model="draft.bubble_style" :options="[{ id: 'thought', label: '想法气泡' }, { id: 'rounded', label: '圆角对白' }, { id: 'comic', label: '漫画对白' }, { id: 'minimal', label: '极简' }, { id: 'pixel', label: '像素' }, { id: 'cloud', label: '云朵' }]" />
          <div class="v4-color-entries" aria-label="气泡三色入口"><button v-for="option in colorOptions" :key="option.key" type="button" :aria-label="`编辑${option.label}颜色`" @click="editingColor = option"><i :style="{ backgroundColor: draft[option.key] }" aria-hidden="true" />{{ option.label }}</button></div>
        </div>
      </section>
    </template>

    <template v-else-if="mode === 'security'">
      <section class="content-section">
        <header class="section-heading"><h2>云端使用</h2><span>按需选择云端与本地陪伴</span></header>
        <label class="switch-row"><span><strong>允许云端 AI 对话</strong><small>聊天和已开启的 AI 记忆整理会调用当前服务</small></span><input v-model="draft.ai_enabled" type="checkbox" role="switch" /></label>
        <label class="switch-row"><span><strong>云端失败时使用本地陪伴</strong><small>使用内置规则回复，不会把失败请求重复发送给其他服务</small></span><input v-model="draft.ai_fallback_enabled" type="checkbox" role="switch" /></label>
        <div v-if="notes?.length" class="security-facts"><p v-for="note in notes" :key="note"><Check :size="16" /><span>{{ note }}</span></p></div>
      </section>
      <DataManagementPanel class="content-section settings-backup-section" @busy-changed="dataBusy = $event" />
      <p class="settings-helper settings-data-note">备份与恢复会独立执行，不需要点击底部“保存设置”。</p>
    </template>

    <template v-else>
      <section class="content-section">
        <header class="section-heading"><h2>窗口行为</h2><span>桌宠在桌面上的呈现方式</span></header>
        <label class="switch-row"><span><strong>桌宠始终置顶</strong><small>保持在普通应用窗口上方</small></span><input v-model="draft.always_on_top" type="checkbox" role="switch" /></label>
        <label class="switch-row"><span><strong>限制在屏幕可见范围</strong><small>拖动和巡游都不会把桌宠留在屏幕外</small></span><input v-model="draft.keep_on_screen" type="checkbox" role="switch" /></label>
        <label class="switch-row"><span><strong>跨屏保持相同大小</strong><small>开启后保持相同像素大小，关闭后跟随显示器缩放</small></span><input v-model="draft.lock_size_across_monitors" type="checkbox" role="switch" /></label>
      </section>
      <section class="content-section">
        <header class="section-heading"><h2>操作偏好</h2><span>按需展开更多选项</span></header>
        <label class="switch-row"><span><strong>显示高级设置</strong><small>在“桌面巡游”中展示多屏与沿边规则</small></span><input v-model="draft.panel_advanced" type="checkbox" role="switch" /></label>
      </section>
    </template>

    </div>
    <footer class="sticky-form-actions"><span :class="{ 'message-error': messageIsError }" :role="messageIsError ? 'alert' : 'status'">{{ message || (dirty ? "有未保存修改" : "已是最新设置") }}</span><div class="appearance-footer-actions"><button class="button ghost" type="button" :disabled="busy || !dirty" @click="restoreSaved">还原修改</button><button class="button primary" type="submit" :disabled="busy || !dirty">{{ saving ? "保存中" : "保存设置" }}</button></div></footer>
    <ModalDialog v-if="editingColor" :title="`${editingColor.label}颜色`" @close="editingColor = null"><ColorField v-model="draft[editingColor.key]" :label="editingColor.label" /></ModalDialog>
  </form>
</template>
