<script setup lang="ts">
import {
  Bell,
  ChevronRight,
  Heart,
  MessageCircle,
  PanelRightOpen,
  Play,
  Sparkles,
} from "@lucide/vue";
import SpritePlayer from "../../components/SpritePlayer.vue";
import { runtimeApi } from "../../api/runtime";
import type { PetManifest, RuntimeSummary } from "../../types/runtime";

defineProps<{ runtime: RuntimeSummary; manifest: PetManifest }>();
const emit = defineEmits<{ navigate: [page: string] }>();
</script>

<template>
  <div class="dashboard-grid">
    <section class="welcome-band">
      <div class="welcome-copy">
        <span class="eyebrow">今天也在桌边</span>
        <h2>{{ runtime.current_pet?.display_name }}正在陪着你</h2>
        <p>{{ runtime.current_pet?.description || "它会安静待着，也会在你需要时回应。" }}</p>
        <div class="button-row">
          <button class="button primary" type="button" @click="runtimeApi.showChatWindow()">
            <MessageCircle :size="17" />说说话
          </button>
          <button class="button ghost" type="button" @click="runtimeApi.showWindow('pet', false)">
            <PanelRightOpen :size="17" />显示桌宠
          </button>
        </div>
      </div>
      <div class="welcome-pet" aria-hidden="true">
        <SpritePlayer :manifest="manifest" action-id="idle" :scale="0.74" :speed="runtime.settings.animation_speed" loop />
      </div>
    </section>

    <section class="metric-strip">
      <div><Heart :size="18" /><span>陪伴等级</span><strong>Lv.{{ runtime.companion.level }}</strong><small>{{ runtime.companion.title }}</small></div>
      <div><Sparkles :size="18" /><span>相伴时间</span><strong>{{ runtime.companion.hours }}h</strong><small>连续 {{ runtime.companion.streak_days }} 天</small></div>
      <div><Bell :size="18" /><span>待办提醒</span><strong>{{ runtime.reminders.open_count }}</strong><small>{{ runtime.reminders.today_count }} 项在今天</small></div>
      <div><Play :size="18" /><span>可用动作</span><strong>{{ manifest.actions.filter((item) => item.playable).length }}</strong><small>{{ runtime.total_extension_assets }} 个扩展动作</small></div>
    </section>

    <section class="content-section quick-entry-section">
      <header class="section-heading"><div><span class="eyebrow">常用入口</span><h3>接下来做什么</h3></div></header>
      <div class="entry-grid">
        <button type="button" @click="emit('navigate', 'chat')"><MessageCircle :size="19" /><div><strong>继续对话</strong><span>{{ runtime.ai.status_text }}</span></div><ChevronRight :size="17" /></button>
        <button type="button" @click="emit('navigate', 'reminders')"><Bell :size="19" /><div><strong>安排提醒</strong><span>{{ runtime.reminders.overdue_count ? `${runtime.reminders.overdue_count} 项已到时间` : "没有逾期提醒" }}</span></div><ChevronRight :size="17" /></button>
        <button type="button" @click="emit('navigate', 'actions')"><Play :size="19" /><div><strong>和它互动</strong><span>播放动作或调整右键菜单</span></div><ChevronRight :size="17" /></button>
        <button type="button" @click="emit('navigate', 'identity')"><Heart :size="19" /><div><strong>家人形象</strong><span>{{ runtime.ready_pet_count }} 个形象可以切换</span></div><ChevronRight :size="17" /></button>
      </div>
    </section>

    <section class="content-section quiet-status-section">
      <header class="section-heading"><div><span class="eyebrow">运行状态</span><h3>现在一切如何</h3></div></header>
      <div class="status-summary-list">
        <p><span class="status-dot success" />运行镜像已连接<strong>{{ runtime.runtime_source }}</strong></p>
        <p><span class="status-dot" :class="runtime.settings.roam_enabled ? 'success' : 'muted'" />桌面巡游<strong>{{ runtime.settings.roam_enabled ? '已开启' : '已关闭' }}</strong></p>
        <p><span class="status-dot" :class="runtime.ai.key_configured ? 'success' : 'warning'" />陪伴对话<strong>{{ runtime.ai.key_configured ? runtime.ai.active_provider_name : '本地模式' }}</strong></p>
      </div>
    </section>
  </div>
</template>
