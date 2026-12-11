<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { CalendarDays, Check, ChevronLeft, ChevronRight, ChevronsLeft, ChevronsRight, Clock3, X } from "@lucide/vue";

const props = withDefaults(defineProps<{ modelValue?: string; disabled?: boolean; dateOnly?: boolean; label?: string }>(), {
  modelValue: "",
  disabled: false,
  dateOnly: false,
  label: "",
});
const timePresets = ["09:00", "14:00", "18:00", "21:00"];
const emit = defineEmits<{ "update:modelValue": [value: string] }>();
const weekdays = ["一", "二", "三", "四", "五", "六", "日"];
const weekNames = ["日", "一", "二", "三", "四", "五", "六"];
const dialogId = `date-time-${crypto.randomUUID()}`;
const dialog = ref<HTMLDialogElement | null>(null);
const hourInput = ref<HTMLInputElement | null>(null);
const minuteInput = ref<HTMLInputElement | null>(null);
const opened = ref(false);
const selectedDate = ref(new Date());
const viewYear = ref(selectedDate.value.getFullYear());
const viewMonth = ref(selectedDate.value.getMonth());
const focusedDate = ref(dateKey(selectedDate.value));
const todayKey = ref(dateKey(new Date()));
const hours = ref("09");
const minutes = ref("00");
const clearing = ref(false);
const error = ref("");
let previousFocus: HTMLElement | null = null;

function pad(value: number) {
  return String(value).padStart(2, "0");
}

function dateKey(date: Date) {
  return `${String(date.getFullYear()).padStart(4, "0")}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

function localDate(year: number, month: number, day: number) {
  const date = new Date(0);
  date.setFullYear(year, month, day);
  date.setHours(12, 0, 0, 0);
  return date;
}

function parseValue(value: string) {
  // 已有提醒允许斜杠日期或空格分隔，读取时保留其时间，确认后统一输出本地格式。
  const cleaned = value.trim().replace(/\//g, "-").replace(" ", "T");
  const normalized = props.dateOnly && /^\d{4}-\d{2}-\d{2}$/.test(cleaned) ? `${cleaned}T00:00` : cleaned;
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::\d{2})?$/.exec(normalized);
  if (!match) return null;
  const year = Number(match[1]);
  const month = Number(match[2]) - 1;
  const day = Number(match[3]);
  const hour = Number(match[4]);
  const minute = Number(match[5]);
  const date = localDate(year, month, day);
  if (year < 1 || year > 9999 || date.getFullYear() !== year || date.getMonth() !== month
    || date.getDate() !== day || hour > 23 || minute > 59) return null;
  date.setHours(hour, minute, 0, 0);
  return date;
}

function dateLabel(date: Date) {
  return `${date.getFullYear()}年${date.getMonth() + 1}月${date.getDate()}日 周${weekNames[date.getDay()]}`;
}

const valueLabel = computed(() => {
  const date = parseValue(props.modelValue);
  return date ? (props.dateOnly ? dateLabel(date) : `${dateLabel(date)} ${pad(date.getHours())}:${pad(date.getMinutes())}`) : (props.dateOnly ? "选择日期" : "选择日期和时间");
});
const monthLabel = computed(() => `${viewYear.value}年${viewMonth.value + 1}月`);
const previousMonthDisabled = computed(() => viewYear.value === 1 && viewMonth.value === 0);
const nextMonthDisabled = computed(() => viewYear.value === 9999 && viewMonth.value === 11);
const calendarRows = computed(() => {
  const first = localDate(viewYear.value, viewMonth.value, 1);
  const offset = (first.getDay() + 6) % 7;
  return Array.from({ length: 6 }, (_, row) => Array.from({ length: 7 }, (_, column) => {
    const date = localDate(viewYear.value, viewMonth.value, row * 7 + column + 1 - offset);
    return {
      date,
      key: dateKey(date),
      currentMonth: date.getMonth() === viewMonth.value && date.getFullYear() === viewYear.value,
      disabled: date.getFullYear() < 1 || date.getFullYear() > 9999,
    };
  }));
});

async function focusDay() {
  await nextTick();
  dialog.value?.querySelector<HTMLButtonElement>(`[data-date="${focusedDate.value}"]`)?.focus();
}

async function openPicker() {
  if (props.disabled || opened.value) return;
  previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const date = parseValue(props.modelValue) ?? new Date();
  todayKey.value = dateKey(new Date());
  selectedDate.value = date;
  viewYear.value = date.getFullYear();
  viewMonth.value = date.getMonth();
  focusedDate.value = dateKey(date);
  hours.value = pad(date.getHours());
  minutes.value = pad(date.getMinutes());
  clearing.value = false;
  error.value = props.modelValue && !parseValue(props.modelValue) ? "原日期无法识别，请重新选择。" : "";
  opened.value = true;
  await nextTick();
  if (!opened.value || props.disabled || !dialog.value) return;
  if (!dialog.value.open) dialog.value.showModal();
  await focusDay();
}

function cancel() {
  opened.value = false;
  dialog.value?.close();
}

function restoreFocus() {
  opened.value = false;
  const target = previousFocus;
  previousFocus = null;
  if (target?.isConnected && !target.matches(":disabled")) target.focus();
}

function chooseDate(date: Date) {
  if (date.getFullYear() < 1 || date.getFullYear() > 9999) return;
  selectedDate.value = date;
  viewYear.value = date.getFullYear();
  viewMonth.value = date.getMonth();
  focusedDate.value = dateKey(date);
  clearing.value = false;
  error.value = "";
  void focusDay();
}

function shiftedMonth(date: Date, delta: number) {
  const first = localDate(date.getFullYear(), date.getMonth() + delta, 1);
  const lastDay = localDate(first.getFullYear(), first.getMonth() + 1, 0).getDate();
  return localDate(first.getFullYear(), first.getMonth(), Math.min(date.getDate(), lastDay));
}

function changeMonth(delta: number) {
  const anchor = localDate(viewYear.value, viewMonth.value, 1);
  const target = shiftedMonth(anchor, delta);
  if (target.getFullYear() < 1 || target.getFullYear() > 9999) return;
  viewYear.value = target.getFullYear();
  viewMonth.value = target.getMonth();
  focusedDate.value = dateKey(target);
}

function handleDayKey(event: KeyboardEvent, date: Date) {
  let target: Date;
  if (event.key === "PageUp" || event.key === "PageDown") {
    target = shiftedMonth(date, event.key === "PageUp" ? -1 : 1);
  } else {
    const weekday = (date.getDay() + 6) % 7;
    const offsets: Record<string, number> = {
      ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7, Home: -weekday, End: 6 - weekday,
    };
    const offset = offsets[event.key];
    if (offset === undefined) return;
    target = localDate(date.getFullYear(), date.getMonth(), date.getDate() + offset);
  }
  event.preventDefault();
  if (target.getFullYear() < 1 || target.getFullYear() > 9999) return;
  viewYear.value = target.getFullYear();
  viewMonth.value = target.getMonth();
  focusedDate.value = dateKey(target);
  void focusDay();
}

function quickTime(preset: string) {
  const [h, m] = preset.split(":");
  if (!h || !m) return;
  hours.value = h;
  minutes.value = m;
  clearing.value = false;
  error.value = "";
}

function quickSelect(kind: "today" | "tomorrow" | "hour") {
  const now = new Date();
  const date = kind === "hour" ? new Date(now.getTime() + 60 * 60 * 1000)
    : localDate(now.getFullYear(), now.getMonth(), now.getDate() + (kind === "tomorrow" ? 1 : 0));
  chooseDate(date);
  if (kind === "hour") {
    hours.value = pad(date.getHours());
    minutes.value = pad(date.getMinutes());
  }
}

function validNumber(value: string, maximum: number) {
  return /^\d{1,2}$/.test(value) && Number(value) <= maximum;
}

function normalizeTime(part: "hours" | "minutes") {
  if (part === "hours" && validNumber(hours.value, 23)) hours.value = pad(Number(hours.value));
  if (part === "minutes" && validNumber(minutes.value, 59)) minutes.value = pad(Number(minutes.value));
}

function clearDraft() {
  clearing.value = true;
  error.value = "";
}

function confirm() {
  if (props.disabled) return;
  if (clearing.value) {
    emit("update:modelValue", "");
    cancel();
    return;
  }
  if (props.dateOnly) {
    emit("update:modelValue", dateKey(selectedDate.value));
    cancel();
    return;
  }
  if (!validNumber(hours.value, 23)) {
    error.value = "小时请填写 0～23 的整数。";
    hourInput.value?.focus();
    return;
  }
  if (!validNumber(minutes.value, 59)) {
    error.value = "分钟请填写 0～59 的整数。";
    minuteInput.value?.focus();
    return;
  }
  emit("update:modelValue", `${dateKey(selectedDate.value)}T${pad(Number(hours.value))}:${pad(Number(minutes.value))}`);
  cancel();
}

function handleDialogKey(event: KeyboardEvent) {
  if (event.key === "Escape") {
    event.preventDefault();
    cancel();
  }
}

function handleBackdrop(event: MouseEvent) {
  const element = dialog.value;
  if (!element || event.target !== element) return;
  const rect = element.getBoundingClientRect();
  if (event.clientX < rect.left || event.clientX > rect.right || event.clientY < rect.top || event.clientY > rect.bottom) cancel();
}

watch(() => props.disabled, (disabled) => { if (disabled && opened.value) cancel(); });
onBeforeUnmount(() => { dialog.value?.close(); previousFocus = null; });
</script>

<template>
  <button
    class="date-time-picker-trigger stitch-ui date-time-picker-stitch"
    type="button"
    data-testid="date-time-picker-trigger"
    :class="{ 'is-empty': !modelValue }"
    :disabled="disabled"
    :aria-label="label ? label + '：' + valueLabel : valueLabel"
    :title="valueLabel"
    aria-haspopup="dialog"
    :aria-expanded="opened"
    :aria-controls="dialogId"
    @click.stop="openPicker"
  >
    <CalendarDays :size="17" aria-hidden="true" /><span>{{ valueLabel }}</span><ChevronRight :size="14" aria-hidden="true" />
  </button>
  <Teleport to="body">
    <dialog
      :id="dialogId"
      ref="dialog"
      class="date-time-picker-dialog stitch-ui date-time-picker-stitch"
      data-testid="date-time-picker-dialog"
      :aria-labelledby="`${dialogId}-title`"
      :aria-describedby="`${dialogId}-help`"
      @cancel.prevent.stop="cancel"
      @close="restoreFocus"
      @keydown.stop="handleDialogKey"
      @click.stop="handleBackdrop"
    >
      <header class="date-time-picker-header">
        <div><h2 :id="`${dialogId}-title`">{{ dateOnly ? '选择日期' : '选择提醒时间' }}</h2><p :id="`${dialogId}-help`">{{ dateOnly ? '选好日期后，点击确认。' : '选好日期和时间后，点击确认。' }}</p></div>
        <button class="date-time-picker-icon" type="button" aria-label="取消选择日期和时间" @click="cancel"><X :size="17" /></button>
      </header>
      <div class="date-time-picker-body">
        <div class="date-time-picker-month">
          <div class="date-time-picker-month-nav">
            <button class="date-time-picker-icon" type="button" aria-label="上一年" :disabled="viewYear <= 1" @click="changeMonth(-12)"><ChevronsLeft :size="16" /></button>
            <button class="date-time-picker-icon" type="button" aria-label="上个月" :disabled="previousMonthDisabled" @click="changeMonth(-1)"><ChevronLeft :size="16" /></button>
          </div>
          <strong aria-live="polite">{{ monthLabel }}</strong>
          <div class="date-time-picker-month-nav">
            <button class="date-time-picker-icon" type="button" aria-label="下个月" :disabled="nextMonthDisabled" @click="changeMonth(1)"><ChevronRight :size="16" /></button>
            <button class="date-time-picker-icon" type="button" aria-label="下一年" :disabled="viewYear >= 9999" @click="changeMonth(12)"><ChevronsRight :size="16" /></button>
          </div>
        </div>
        <table class="date-time-picker-calendar" role="grid" :aria-label="`${monthLabel}日历`">
          <thead><tr><th v-for="day in weekdays" :key="day" scope="col" :aria-label="`星期${day}`">{{ day }}</th></tr></thead>
          <tbody>
            <tr v-for="(week, index) in calendarRows" :key="index">
              <td v-for="day in week" :key="day.key" :aria-selected="!clearing && day.key === dateKey(selectedDate)">
                <button
                  class="date-time-picker-day"
                  type="button"
                  :data-date="day.key"
                  :class="{ 'is-adjacent': !day.currentMonth, 'is-selected': !clearing && day.key === dateKey(selectedDate), 'is-today': day.key === todayKey }"
                  :tabindex="day.key === focusedDate ? 0 : -1"
                  :disabled="day.disabled"
                  :aria-label="`${dateLabel(day.date)}${day.key === todayKey ? '，今天' : ''}`"
                  :aria-current="day.key === todayKey ? 'date' : undefined"
                  @click="chooseDate(day.date)"
                  @focus="focusedDate = day.key"
                  @keydown="handleDayKey($event, day.date)"
                >{{ day.date.getDate() }}</button>
              </td>
            </tr>
          </tbody>
        </table>
        <div v-if="!dateOnly" class="date-time-picker-shortcuts" aria-label="快捷日期">
          <button type="button" @click="quickSelect('today')">今天</button><button type="button" @click="quickSelect('tomorrow')">明天</button><button type="button" @click="quickSelect('hour')"><Clock3 :size="12" />一小时后</button>
        </div>
        <div v-if="!dateOnly" class="date-time-picker-time">
          <span><Clock3 :size="15" aria-hidden="true" />时间 <small>24 小时制</small></span>
          <div class="date-time-picker-time-inputs">
            <label><span>小时</span><input ref="hourInput" v-model="hours" class="date-time-picker-hour" type="text" inputmode="numeric" autocomplete="off" maxlength="2" aria-label="小时，0到23" :disabled="clearing" :aria-invalid="Boolean(error) && !validNumber(hours, 23)" @input="error = ''" @blur="normalizeTime('hours')" /></label>
            <b aria-hidden="true">:</b>
            <label><span>分钟</span><input ref="minuteInput" v-model="minutes" class="date-time-picker-minute" type="text" inputmode="numeric" autocomplete="off" maxlength="2" aria-label="分钟，0到59" :disabled="clearing" :aria-invalid="Boolean(error) && !validNumber(minutes, 59)" @input="error = ''" @blur="normalizeTime('minutes')" /></label>
          </div>
        </div>
        <div v-if="!dateOnly" class="date-time-picker-presets" aria-label="常用时间">
          <button v-for="preset in timePresets" :key="preset" type="button" :class="{ active: !clearing && `${hours}:${minutes}` === preset }" @click="quickTime(preset)">{{ preset }}</button>
        </div>
        <p class="date-time-picker-selection" aria-live="polite">{{ clearing ? (dateOnly ? '确认后将不限制此日期。' : '确认后将不设置提醒时间。') : dateOnly ? dateLabel(selectedDate) : `${dateLabel(selectedDate)} ${hours}:${minutes}` }}</p>
        <p v-if="error" class="date-time-picker-error" role="alert">{{ error }}</p>
      </div>
      <footer class="date-time-picker-footer">
        <button class="date-time-picker-clear" type="button" :disabled="clearing" @click="clearDraft">{{ dateOnly ? '清除日期' : '清除时间' }}</button>
        <button class="date-time-picker-cancel" type="button" @click="cancel">取消</button>
        <button class="date-time-picker-confirm" type="button" :disabled="disabled" @click="confirm"><Check :size="15" />{{ clearing ? '确认清除' : '确认' }}</button>
      </footer>
    </dialog>
  </Teleport>
</template>

<style scoped>
.date-time-picker-stitch { --text: var(--s-text, #202126); --muted: var(--s-muted, #60646c); --border: var(--s-line, #e5e7eb); --surface: var(--s-surface, #fff); --surface-soft: var(--s-hover, #f5f6f8); --primary: var(--s-accent, #3565d8); --primary-hover: var(--s-accent-hover, #2954b8); --faint: var(--s-muted, #60646c); }
.date-time-picker-stitch .date-time-picker-day.is-selected, .date-time-picker-stitch .date-time-picker-footer .date-time-picker-confirm { color: var(--v4-on-primary, #fff); background: var(--s-send, #3565d8); border-color: var(--s-send, #3565d8); }
.date-time-picker-trigger { display: flex; width: 100%; height: 36px; align-items: center; gap: 8px; padding: 0 11px; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); color: var(--text); font: inherit; font-size: 14px; text-align: left; cursor: pointer; }
.date-time-picker-trigger > span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.date-time-picker-trigger > svg { flex-shrink: 0; color: var(--muted); }
.date-time-picker-trigger.is-empty { color: var(--muted); }
.date-time-picker-trigger:hover:not(:disabled) { border-color: var(--primary); }
.date-time-picker-trigger:disabled { opacity: .55; cursor: not-allowed; }
.date-time-picker-dialog { width: min(340px, calc(100vw - 24px)); max-width: none; max-height: calc(100dvh - 24px); margin: auto; padding: 0; overflow: hidden; border: 1px solid var(--border); border-radius: 10px; color: var(--text); background: var(--surface); font: inherit; box-shadow: 0 4px 16px rgb(0 0 0 / .08); }
.date-time-picker-dialog[open] { display: flex; flex-direction: column; }
.date-time-picker-dialog::backdrop { background: rgb(20 25 23 / .28); }
.date-time-picker-header { display: flex; flex-shrink: 0; align-items: center; justify-content: space-between; gap: 12px; padding: 12px 16px 10px; border-bottom: 1px solid var(--border); }
.date-time-picker-header h2 { margin: 0; font-size: 16px; font-weight: 600; line-height: 24px; }
.date-time-picker-header p { margin: 2px 0 0; color: var(--muted); font-size: 12px; line-height: 18px; }
.date-time-picker-body { min-height: 0; overflow-y: auto; overscroll-behavior: contain; padding: 10px 14px 12px; scrollbar-width: thin; }
.date-time-picker-month { display: flex; align-items: center; justify-content: space-between; margin-bottom: 5px; }
.date-time-picker-month-nav { display: inline-flex; align-items: center; gap: 2px; }
.date-time-picker-month strong { font-size: 14px; font-weight: 600; }
.date-time-picker-icon { display: grid; flex-shrink: 0; width: 32px; height: 32px; place-items: center; padding: 0; border: 0; border-radius: 8px; color: var(--muted); background: transparent; cursor: pointer; }
.date-time-picker-icon:hover:not(:disabled) { background: var(--surface-soft); color: var(--text); }
.date-time-picker-calendar { width: 100%; table-layout: fixed; border-collapse: separate; border-spacing: 2px; }
.date-time-picker-calendar th { height: 23px; padding: 0; color: var(--muted); font-size: 14px; font-weight: 500; text-align: center; }
.date-time-picker-calendar td { height: 36px; padding: 0; text-align: center; }
.date-time-picker-day { position: relative; display: block; width: 100%; height: 36px; padding: 0; border: 1px solid transparent; border-radius: 5px; background: transparent; color: var(--text); font: inherit; font-size: 14px; font-variant-numeric: tabular-nums; cursor: pointer; }
.date-time-picker-day.is-adjacent { color: var(--faint, var(--muted)); }
.date-time-picker-day:hover:not(:disabled) { background: var(--surface-soft); border-color: var(--border); }
.date-time-picker-day.is-today { border-color: var(--primary); }
.date-time-picker-day.is-selected, .date-time-picker-day.is-selected:hover { color: var(--surface); border-color: var(--primary); background: var(--primary); font-weight: 700; }
.date-time-picker-shortcuts { display: flex; gap: 6px; margin: 9px 0 10px; }
.date-time-picker-shortcuts button { display: inline-flex; height: 34px; min-height: 34px; align-items: center; justify-content: center; gap: 4px; padding: 0 9px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface-soft); color: var(--text); font: inherit; font-size: 13px; line-height: 20px; cursor: pointer; }
.date-time-picker-shortcuts button:hover { border-color: var(--primary); color: var(--primary); }
.date-time-picker-presets { display: flex; gap: 6px; margin-top: 8px; }
.date-time-picker-presets button { flex: 1; height: 30px; border: 1px solid var(--border); border-radius: 7px; background: var(--surface-soft); color: var(--text); font: inherit; font-size: 12px; font-variant-numeric: tabular-nums; cursor: pointer; }
.date-time-picker-presets button:hover, .date-time-picker-presets button.active { border-color: var(--primary); color: var(--primary); font-weight: 600; }
.date-time-picker-time { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding-top: 11px; border-top: 1px solid var(--border); }
.date-time-picker-time > span { display: flex; align-items: center; gap: 5px; font-size: 14px; }
.date-time-picker-time small { color: var(--muted); font-size: 14px; }
.date-time-picker-time-inputs { display: flex; align-items: center; gap: 6px; }
.date-time-picker-time-inputs label > span { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
.date-time-picker-time-inputs input { width: 44px; height: 36px; min-width: 0; padding: 3px; border: 1px solid var(--border); border-radius: 5px; background: var(--surface-soft); color: var(--text); font: inherit; font-size: 14px; font-variant-numeric: tabular-nums; text-align: center; }
.date-time-picker-time-inputs b { color: var(--muted); font-weight: 500; }
.date-time-picker-selection { margin: 10px 0 0; color: var(--muted); font-size: 14px; line-height: 1.6; }
.date-time-picker-error { margin: 8px 0 0; color: var(--danger); font-size: 14px; line-height: 1.6; }
.date-time-picker-footer { display: flex; flex-shrink: 0; align-items: center; gap: 7px; padding: 10px 14px; border-top: 1px solid var(--border); background: var(--surface); }
.date-time-picker-footer button { display: inline-flex; height: 36px; min-height: 36px; align-items: center; justify-content: center; gap: 5px; padding: 0 12px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); color: var(--text); font: inherit; font-size: 13px; line-height: 20px; cursor: pointer; }
.date-time-picker-footer .date-time-picker-clear { margin-right: auto; padding-left: 0; padding-right: 0; border-color: transparent; background: transparent; color: var(--muted); font-size: 14px; }
.date-time-picker-footer .date-time-picker-confirm { border-color: var(--primary); background: var(--primary); color: var(--surface); }
.date-time-picker-footer .date-time-picker-confirm:hover { border-color: var(--primary-hover); background: var(--primary-hover); }
.date-time-picker-dialog button:disabled, .date-time-picker-dialog input:disabled { opacity: .45; cursor: not-allowed; }
.date-time-picker-trigger:focus-visible, .date-time-picker-dialog button:focus-visible, .date-time-picker-dialog input:focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; }
.date-time-picker-dialog input[aria-invalid="true"] { border-color: var(--danger); }
@media (prefers-reduced-motion: no-preference) { .date-time-picker-trigger, .date-time-picker-day { transition: background-color .12s ease, border-color .12s ease; } }
</style>
