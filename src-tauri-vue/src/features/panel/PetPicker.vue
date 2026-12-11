<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { Check, ChevronDown, Search, X } from "@lucide/vue";
import PetBrandAvatar from "../../components/PetBrandAvatar.vue";
import { rectInBodyCoords } from "../../utils/viewportZoom";
import type { PetSummary } from "../../types/runtime";
import "./pet-picker.css";

const props = withDefaults(defineProps<{ pets: PetSummary[]; modelValue: string; companionId: string; disabled?: boolean }>(), { disabled: false });
const emit = defineEmits<{ select: [pet: PetSummary] }>();
const trigger = ref<HTMLButtonElement | null>(null);
const popup = ref<HTMLElement | null>(null);
const search = ref<HTMLInputElement | null>(null);
const list = ref<HTMLElement | null>(null);
const opened = ref(false);
const query = ref("");
const position = ref<Record<string, string>>({});
const listHeight = ref("280px");
const popupId = `pet-picker-${crypto.randomUUID()}`;
const selected = computed(() => props.pets.find(pet => pet.id === props.modelValue));
function status(pet: PetSummary) { return pet.id === props.companionId ? "正在陪伴" : pet.status === "ready" ? "已就绪" : "待补素材"; }
const filtered = computed(() => {
  const words = query.value.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean);
  return props.pets.filter(pet => {
    const text = `${pet.display_name} ${pet.species} ${pet.status} ${status(pet)} ${pet.status === "draft" ? "草稿" : ""}`.toLocaleLowerCase();
    return words.every(word => text.includes(word));
  });
});
function close(restore = false) {
  if (popup.value?.isConnected) {
    try {
      if (popup.value.matches(":popover-open")) popup.value.hidePopover();
    } catch { /* 忽略已关闭或非 popover 环境 */ }
  }
  opened.value = false;
  if (restore && trigger.value?.isConnected && !props.disabled) trigger.value.focus();
}
function place() {
  if (!opened.value || !trigger.value) return;
  const { rect, viewportWidth, viewportHeight } = rectInBodyCoords(trigger.value);
  const width = Math.min(360, viewportWidth - 32);
  const below = viewportHeight - rect.bottom - 22;
  const above = rect.top - 22;
  const up = below < 210 && above > below;
  const height = Math.min(400, Math.max(140, up ? above : below), viewportHeight - 32);
  position.value = {
    left: `${Math.max(16, Math.min(rect.left, viewportWidth - width - 16))}px`,
    top: up ? "auto" : `${rect.bottom + 6}px`,
    bottom: up ? `${viewportHeight - rect.top + 6}px` : "auto",
    width: `${width}px`, maxHeight: `${height}px`,
  };
  listHeight.value = `${Math.min(280, Math.max(38, height - 102))}px`;
}
function options() { return Array.from(list.value?.querySelectorAll<HTMLButtonElement>('[role="option"]') || []); }
function revealSelected() { list.value?.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" }); }
async function open() {
  if (props.disabled || !props.pets.length) return;
  if (opened.value) { close(true); return; }
  query.value = "";
  opened.value = true;
  await nextTick();
  if (!opened.value || !popup.value) return;
  place();
  await nextTick();
  if (!opened.value || !popup.value) return;
  try {
    if (!popup.value.matches(":popover-open")) popup.value.showPopover();
  } catch { /* 兼容非 popover 环境 */ }
  search.value?.focus({ preventScroll: true });
  revealSelected();
}
function select(pet: PetSummary) {
  if (props.disabled) return;
  // 只请求父组件选择；由原有 selectPet 保留资料未保存确认。
  close(true);
  emit("select", pet);
}
async function clearSearch() { query.value = ""; await nextTick(); search.value?.focus(); }
function keydown(event: KeyboardEvent) {
  if (event.key === "Escape") { event.preventDefault(); close(true); return; }
  if (event.key === "Tab") { close(true); return; }
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
  // 搜索框的 Home/End 保留编辑光标语义；列表内 Home/End 跳到首尾。
  if (event.target === search.value && ["Home", "End"].includes(event.key)) return;
  event.preventDefault();
  const rows = options();
  if (!rows.length) return;
  const index = rows.indexOf(document.activeElement as HTMLButtonElement);
  const next = event.key === "Home" ? 0 : event.key === "End" ? rows.length - 1
    : index < 0 ? (event.key === "ArrowUp" ? rows.length - 1 : 0)
    : (index + (event.key === "ArrowUp" ? -1 : 1) + rows.length) % rows.length;
  rows[next]?.focus({ preventScroll: true });
  rows[next]?.scrollIntoView({ block: "nearest" });
}
function outside(event: PointerEvent) {
  if (opened.value && event.target instanceof Node && !trigger.value?.contains(event.target) && !popup.value?.contains(event.target)) close();
}
function stopListening() {
  document.removeEventListener("pointerdown", outside, true);
  window.removeEventListener("resize", place);
  document.removeEventListener("scroll", place, true);
}
watch(opened, active => {
  if (active) {
    document.addEventListener("pointerdown", outside, true);
    window.addEventListener("resize", place);
    document.addEventListener("scroll", place, true);
  } else stopListening();
});
watch(() => props.disabled, disabled => { if (disabled) close(); });
watch(() => props.pets.length, count => { if (!count) close(); });
onBeforeUnmount(() => { close(); stopListening(); });
</script>

<template>
  <div class="pet-picker">
    <button ref="trigger" class="pet-picker-trigger" type="button" :disabled="disabled || !pets.length" :aria-label="`选择查看的宠物：${selected?.display_name || '暂无宠物'}`" aria-haspopup="dialog" :aria-expanded="opened" :aria-controls="popupId" @click.stop="open" @keydown.down.prevent.stop="open" @keydown.up.prevent.stop="open">
      <PetBrandAvatar v-if="selected" :pet="selected" /><span class="pet-picker-label">查看宠物</span><span class="pet-picker-name">{{ selected?.display_name || '暂无宠物' }}</span><ChevronDown :size="16" :class="{ expanded: opened }" />
    </button>
    <span class="pet-picker-count">共 {{ pets.length }} 只</span>
    <Teleport to="body">
      <div :id="popupId" ref="popup" class="pet-picker-popup stitch-ui" popover="manual" role="dialog" aria-label="选择查看的宠物" :style="position" @keydown.stop="keydown" @click.stop>
        <div class="pet-picker-search-wrap"><Search :size="16" /><input ref="search" v-model="query" class="pet-picker-search" type="text" aria-label="搜索宠物" placeholder="搜索名字、种类或状态" autocomplete="off" :aria-controls="`${popupId}-list`" /><button v-if="query" class="pet-picker-clear" type="button" aria-label="清除搜索" @click="clearSearch"><X :size="16" /></button></div>
        <div :id="`${popupId}-list`" ref="list" class="pet-picker-list" role="listbox" aria-label="宠物列表" :style="{ maxHeight: listHeight }">
          <button v-for="pet in filtered" :key="pet.id" class="pet-picker-option" type="button" role="option" tabindex="-1" :aria-selected="pet.id === modelValue" :aria-label="`${pet.display_name}，${pet.species || '未填写种类'}，${status(pet)}`" :title="`${pet.display_name} · ${pet.species || '未填写种类'}`" @click="select(pet)">
            <PetBrandAvatar :pet="pet" /><span class="pet-picker-option-name">{{ pet.display_name }}</span><span class="pet-picker-species">{{ pet.species }}</span><span class="pet-picker-status" :class="{ companion: pet.id === companionId, draft: pet.status !== 'ready' }">{{ status(pet) }}</span><Check v-if="pet.id === modelValue" :size="16" /><span v-else class="pet-picker-check-space" aria-hidden="true" />
          </button>
        </div>
        <div v-if="!filtered.length" class="pet-picker-empty" role="status"><span>未找到匹配宠物</span><button class="pet-picker-reset" type="button" @click="clearSearch">清除搜索</button></div>
        <p class="pet-picker-footer" role="status">{{ query.trim() ? `找到 ${filtered.length} 只 / 共 ${pets.length} 只` : `共 ${pets.length} 只` }} · 仅切换查看，不改变桌面陪伴</p>
      </div>
    </Teleport>
  </div>
</template>
