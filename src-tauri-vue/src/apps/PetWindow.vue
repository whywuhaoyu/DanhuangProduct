<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { RefreshCw } from "@lucide/vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  availableMonitors,
  currentMonitor,
  getCurrentWindow,
  LogicalSize,
  PhysicalPosition,
  primaryMonitor,
  type Monitor,
  type PhysicalSize,
} from "@tauri-apps/api/window";
import SpritePlayer from "../components/SpritePlayer.vue";
import { isTauri, runtimeApi } from "../api/runtime";
import type { PetManifest, RuntimeSummary } from "../types/runtime";
import { monitorAllowsCenterRoam, planRoamPath, type RoamArea } from "../features/pet/roamPolicy";

type MotionMode = "idle" | "drag-pending" | "drag" | "inertia" | "roam" | "action";

interface BoundsContext {
  monitors: Monitor[];
  size: PhysicalSize;
}

interface DragSession {
  pointerId: number;
  startScreenX: number;
  startScreenY: number;
  lastScreenX: number;
  lastScreenY: number;
  startPosition: PhysicalPosition;
  scaleFactor: number;
  lastTick: number;
  velocityX: number;
  velocityY: number;
  intentX: number;
  direction: "left" | "right" | "center";
  lastDirectionChange: number;
  started: boolean;
}

const DRAG_THRESHOLD = 8;
const SCREEN_PADDING = 8;

const manifest = ref<PetManifest | null>(null);
const runtime = ref<RuntimeSummary | null>(null);
const actionId = ref("idle");
const petVisible = ref(true);
const shape = ref<Array<{ x: number; y: number; width: number; height: number }>>([]);
const ready = ref(false);
const loading = ref(true);
const loadError = ref("");
const motionMode = ref<MotionMode>("idle");
const appWindow = isTauri() ? getCurrentWindow() : null;
const unlisteners: UnlistenFn[] = [];

let sizing = Promise.resolve();
let wheelTimer = 0;
let pendingScale: number | null = null;
let talkTimer = 0;
let roamTimer = 0;
let idleTimer = 0;
let positionSaveTimer = 0;
let inertiaFrame = 0;
let motionToken = 0;
let roamSettingsRevision = 0;
let lastInteractionAt = 0;
let dragSession: DragSession | null = null;
let boundsContext: BoundsContext | null = null;
let lastKnownPosition: PhysicalPosition | null = null;
let pendingPosition: PhysicalPosition | null = null;
let positionWriteInFlight = false;
let clickTimer = 0;
let suppressClickUntil = 0;
let regionFrame = 0;
let regionObserver: ResizeObserver | null = null;
let regionElements: HTMLElement[] = [];
let lastRegionKey = "";
let regionRevision = 0;

function scheduleWindowRegions() {
  if (!isTauri()) return;
  window.cancelAnimationFrame(regionFrame);
  regionFrame = window.requestAnimationFrame(() => { void updateWindowRegions(); });
}

async function updateWindowRegions() {
  const revision = ++regionRevision;
  await nextTick();
  try {
    const scale = await desktopWindow().scaleFactor();
    if (revision !== regionRevision) return;
    const element = document.querySelector<HTMLElement>(".pet-hit-area, .pet-recovery, .pet-loading");
    if (!element) return;
    const rect = element.getBoundingClientRect();
    const logical = element.classList.contains("pet-hit-area") && shape.value.length
      ? shape.value : [{ x: 0, y: 0, width: rect.width, height: rect.height }];
    const regions = logical.map(part => ({
      x: Math.max(0, Math.floor((rect.left + part.x) * scale)),
      y: Math.max(0, Math.floor((rect.top + part.y) * scale)),
      width: Math.max(1, Math.ceil(part.width * scale)),
      height: Math.max(1, Math.ceil(part.height * scale)),
    }));
    if (regionElements[0] !== element) {
      regionObserver?.disconnect(); regionObserver?.observe(element); regionElements = [element];
    }
    const key = JSON.stringify(regions);
    if (key === lastRegionKey) return;
    await runtimeApi.setPetWindowRegions(regions);
    if (revision === regionRevision) lastRegionKey = key;
  } catch {
    // 保持原有拖动入口；后续布局或缩放变化时可以重新设置。
    lastRegionKey = "";
  }
}

const displayFactor = ref(1);
const renderScale = computed(() => (settings.value?.scale ?? 0.7) / (settings.value?.lock_size_across_monitors ? displayFactor.value : 1));
const settings = computed(() => runtime.value?.settings);
const dragging = computed(() => motionMode.value === "drag" || motionMode.value === "drag-pending");
const roaming = computed(() => motionMode.value === "roam");
const bubbleStyle = computed(() => ({
  "--bubble-fill": settings.value?.bubble_fill ?? "#fffaf0",
  "--bubble-outline": settings.value?.bubble_outline ?? "#d59a4d",
  "--bubble-text": settings.value?.bubble_text ?? "#473629",
}));

watch([manifest, ready, loading, loadError, shape, () => settings.value?.scale], scheduleWindowRegions, { flush: "post" });

function desktopWindow() {
  if (!appWindow) throw new Error("桌宠窗口只能在桌面软件中使用");
  return appWindow;
}

async function load() {
  ready.value = false;
  loading.value = true;
  loadError.value = "";
  try {
    const summary = await runtimeApi.getRuntimeSummary();
    runtime.value = summary;
    if (!summary.current_pet) {
      manifest.value = null;
      if (isTauri()) await runtimeApi.hideWindow("pet");
      return;
    }
    manifest.value = await runtimeApi.getPetManifest();
    actionId.value = "idle";
    ready.value = true;
    if (isTauri()) {
      await fitPetWindow();
      if (summary.settings.position_x !== null && summary.settings.position_y !== null) {
        await desktopWindow().setPosition(
          new PhysicalPosition(summary.settings.position_x, summary.settings.position_y),
        );
      }
      lastKnownPosition = await desktopWindow().outerPosition();
      await refreshBounds();
      await constrainCurrentWindow();
    }
    scheduleTalk();
    scheduleRoam();
    scheduleIdleAction();
  } catch {
    loadError.value = "宠物没有加载成功。点击这里重新加载。";
  } finally {
    loading.value = false;
  }
}

function showSpeech(text: string) {
  if (petVisible.value && text.trim()) void runtimeApi.showPetSpeech(text).catch(() => undefined);
}

function updateShape(regions: Array<{ x: number; y: number; width: number; height: number }>) {
  shape.value = regions;
}

function playAction(requested: string) {
  if (!manifest.value) return false;
  let next = requested;
  if (requested === "running") next = "running-right";
  if (!manifest.value.actions.some((action) => action.id === next && action.playable)) {
    next = "idle";
    actionId.value = next;
    return false;
  }
  actionId.value = next;
  return true;
}

function finishAction(finished: string) {
  if (
    motionMode.value === "action"
    && !["idle", "running-left", "running-right"].includes(finished)
  ) {
    if (finished === "chase-butterfly") void stopButterfly();
    motionMode.value = "idle";
    actionId.value = "idle";
  }
}

function stopMovement(next: MotionMode = "idle") {
  if (actionId.value === "chase-butterfly") void stopButterfly();
  motionToken += 1;
  window.cancelAnimationFrame(inertiaFrame);
  inertiaFrame = 0;
  dragSession = null;
  pendingPosition = null;
  motionMode.value = next;
}

async function stopButterfly() {
  if (!isTauri()) return;
  await runtimeApi.hideWindow("butterfly").catch(() => undefined);
}

async function startButterfly() {
  if (!isTauri()) return;
  const direction = Math.random() >= 0.5 ? "right" : "left";
  await runtimeApi.showButterfly(direction).catch(() => {
    showSpeech("蝴蝶暂时飞走了，下次再追吧。");
  });
}

async function refreshBounds() {
  if (!isTauri()) return null;
  const [monitors, size] = await Promise.all([availableMonitors(), desktopWindow().outerSize()]);
  boundsContext = { monitors, size };
  return boundsContext;
}

function monitorForPosition(
  position: PhysicalPosition,
  size: PhysicalSize,
  monitors: Monitor[],
) {
  const centerX = position.x + size.width / 2;
  const centerY = position.y + size.height / 2;
  return monitors.find((monitor) => {
    const area = monitor.workArea;
    return centerX >= area.position.x
      && centerX < area.position.x + area.size.width
      && centerY >= area.position.y
      && centerY < area.position.y + area.size.height;
  }) ?? monitors.find((monitor) => {
    const area = monitor.workArea;
    return position.x < area.position.x + area.size.width
      && position.x + size.width > area.position.x
      && position.y < area.position.y + area.size.height
      && position.y + size.height > area.position.y;
  }) ?? monitors[0];
}

function constrainPosition(position: PhysicalPosition) {
  if (!settings.value?.keep_on_screen || !boundsContext?.monitors.length) return position;
  const target = monitorForPosition(position, boundsContext.size, boundsContext.monitors);
  if (!target) return position;
  const area = target.workArea;
  const minX = area.position.x + SCREEN_PADDING;
  const minY = area.position.y + SCREEN_PADDING;
  const maxX = Math.max(minX, area.position.x + area.size.width - boundsContext.size.width - SCREEN_PADDING);
  const maxY = Math.max(minY, area.position.y + area.size.height - boundsContext.size.height - SCREEN_PADDING);
  return new PhysicalPosition(
    Math.round(Math.min(Math.max(position.x, minX), maxX)),
    Math.round(Math.min(Math.max(position.y, minY), maxY)),
  );
}

function queuePosition(position: PhysicalPosition) {
  pendingPosition = constrainPosition(position);
  if (!positionWriteInFlight) void flushQueuedPosition();
}

async function flushQueuedPosition() {
  positionWriteInFlight = true;
  try {
    while (pendingPosition) {
      const next = pendingPosition;
      pendingPosition = null;
      await desktopWindow().setPosition(next);
      lastKnownPosition = next;
    }
  } catch {
    stopMovement();
  } finally {
    positionWriteInFlight = false;
    if (pendingPosition) void flushQueuedPosition();
  }
}

async function constrainCurrentWindow() {
  if (!isTauri()) return;
  await refreshBounds();
  const current = await desktopWindow().outerPosition();
  const bounded = constrainPosition(current);
  if (bounded.x !== current.x || bounded.y !== current.y) await desktopWindow().setPosition(bounded);
  lastKnownPosition = bounded;
}

async function saveCurrentPosition() {
  if (!isTauri()) return;
  await waitForQueuedPosition();
  await constrainCurrentWindow();
  const position = lastKnownPosition ?? await desktopWindow().outerPosition();
  await runtimeApi.savePetPosition(position.x, position.y);
}

async function waitForQueuedPosition() {
  if (pendingPosition && !positionWriteInFlight) await flushQueuedPosition();
  while (positionWriteInFlight) await delay(16);
}

function fitPetWindow() {
  sizing = sizing.catch(() => undefined).then(async () => {
    if (!isTauri() || !manifest.value) return;
    const pet = desktopWindow();
    displayFactor.value = await pet.scaleFactor();
    const scale = renderScale.value;
    const width = Math.ceil(manifest.value.cell_width * scale);
    const height = Math.ceil(manifest.value.cell_height * scale);
    await waitForQueuedPosition();
    const [oldSize, position, factor] = await Promise.all([pet.outerSize(), pet.outerPosition(), pet.scaleFactor()]);
    if (oldSize.width === Math.round(width * factor) && oldSize.height === Math.round(height * factor)) return;
    await pet.setSize(new LogicalSize(width, height));
    const size = await pet.outerSize();
    // Preserve the feet and horizontal center while scale or DPI changes.
    const dx = Math.round((oldSize.width - size.width) / 2);
    const dy = oldSize.height - size.height;
    lastKnownPosition = new PhysicalPosition(position.x + dx, position.y + dy);
    await pet.setPosition(lastKnownPosition);
    if (dragSession) {
      dragSession.startPosition = new PhysicalPosition(dragSession.startPosition.x + dx, dragSession.startPosition.y + dy);
    }
    lastRegionKey = "";
    await refreshBounds();
    scheduleWindowRegions();
  });
  return sizing;
}

async function handleScaleChanged() {
  if (!isTauri()) return;
  await fitPetWindow();
  await constrainCurrentWindow();
  if (!dragSession) return;
  const [position, scaleFactor] = await Promise.all([desktopWindow().outerPosition(), desktopWindow().scaleFactor()]);
  lastKnownPosition = position;
  dragSession.startPosition = position;
  dragSession.startScreenX = dragSession.lastScreenX;
  dragSession.startScreenY = dragSession.lastScreenY;
  dragSession.scaleFactor = scaleFactor;
  dragSession.velocityX = 0; dragSession.velocityY = 0; dragSession.intentX = 0;
}

function resizeWithWheel(event: WheelEvent) {
  if (!event.ctrlKey || !settings.value) return;
  event.preventDefault();
  pendingScale = Math.min(1.5, Math.max(0.2, (pendingScale ?? settings.value.scale) + (event.deltaY < 0 ? 0.04 : -0.04)));
  runtime.value!.settings.scale = pendingScale;
  void fitPetWindow();
  window.clearTimeout(wheelTimer);
  wheelTimer = window.setTimeout(async () => {
    const scale = pendingScale;
    pendingScale = null;
    if (scale === null) return;
    try { await runtimeApi.updateSettings({ scale }); }
    catch { showSpeech("大小没有保存，请在外观设置中重试。"); }
  }, 220);
}

function updateDragDirection(session: DragSession, now: number, deltaX: number) {
  const sensitivity = Math.max(0.35, settings.value?.drag_sensitivity ?? 1);
  const enterThreshold = 180 / sensitivity;
  const exitThreshold = 90 / sensitivity;
  let target = session.direction;
  const directionSignal = Math.abs(deltaX) > Math.abs(session.intentX) ? deltaX : session.intentX;
  if (session.direction === "right") {
    if (session.velocityX < -enterThreshold || directionSignal < -1.8) target = "left";
    else if (Math.abs(session.velocityX) < exitThreshold) target = "center";
  } else if (session.direction === "left") {
    if (session.velocityX > enterThreshold || directionSignal > 1.8) target = "right";
    else if (Math.abs(session.velocityX) < exitThreshold) target = "center";
  } else if (session.velocityX > enterThreshold || directionSignal > 1.8) {
    target = "right";
  } else if (session.velocityX < -enterThreshold || directionSignal < -1.8) {
    target = "left";
  }

  if (target !== session.direction && now - session.lastDirectionChange >= 140) {
    session.direction = target;
    session.lastDirectionChange = now;
  }
  if (session.direction === "right") playAction("running-right");
  else if (session.direction === "left") playAction("running-left");
}

async function beginDrag(event: PointerEvent) {
  if (event.button !== 0 || !isTauri()) return;
  window.clearTimeout(clickTimer);
  stopMovement("drag-pending");
  const token = motionToken;
  const target = event.currentTarget as HTMLElement;
  target.setPointerCapture(event.pointerId);
  try {
    const [position, scaleFactor] = await Promise.all([
      desktopWindow().outerPosition(),
      desktopWindow().scaleFactor(),
      refreshBounds(),
    ]);
    if (token !== motionToken || motionMode.value !== "drag-pending") return;
    lastKnownPosition = position;
    dragSession = {
      pointerId: event.pointerId,
      startScreenX: event.screenX,
      startScreenY: event.screenY,
      lastScreenX: event.screenX,
      lastScreenY: event.screenY,
      startPosition: position,
      scaleFactor,
      lastTick: performance.now(),
      velocityX: 0,
      velocityY: 0,
      intentX: 0,
      direction: "center",
      lastDirectionChange: performance.now(),
      started: false,
    };
  } catch {
    stopMovement();
  }
}

function moveDrag(event: PointerEvent) {
  const session = dragSession;
  if (!session || event.pointerId !== session.pointerId || motionMode.value === "idle") return;
  const rawTotalX = (event.screenX - session.startScreenX) * session.scaleFactor;
  const rawTotalY = (event.screenY - session.startScreenY) * session.scaleFactor;
  const threshold = DRAG_THRESHOLD * session.scaleFactor;
  if (!session.started && rawTotalX * rawTotalX + rawTotalY * rawTotalY < threshold * threshold) return;
  const now = performance.now();
  if (!session.started) {
    session.started = true;
    motionMode.value = "drag";
    lastInteractionAt = Date.now();
    scheduleTalk();
    void runtimeApi.recordInteraction("interaction").catch(() => undefined);
  }

  const deltaX = (event.screenX - session.lastScreenX) * session.scaleFactor;
  const deltaY = (event.screenY - session.lastScreenY) * session.scaleFactor;
  const dt = Math.max(16, now - session.lastTick) / 1000;
  const sensitivity = settings.value?.drag_sensitivity ?? 1;
  const rawVelocityX = (deltaX / dt) * sensitivity;
  const rawVelocityY = (deltaY / dt) * sensitivity;
  session.velocityX = rawVelocityX * 0.3 + session.velocityX * 0.7;
  session.velocityY = rawVelocityY * 0.3 + session.velocityY * 0.7;
  session.intentX = Math.max(-18, Math.min(18, session.intentX * 0.72 + deltaX));
  session.lastScreenX = event.screenX;
  session.lastScreenY = event.screenY;
  session.lastTick = now;
  updateDragDirection(session, now, deltaX);

  // 按住时保持抓取点，灵敏度仅影响动作和松手惯性，不能缩放鼠标位移。
  queuePosition(new PhysicalPosition(
    session.startPosition.x + Math.round(rawTotalX),
    session.startPosition.y + Math.round(rawTotalY),
  ));
}

async function finishDrag(event?: PointerEvent) {
  const session = dragSession;
  if (event && session && event.pointerId !== session.pointerId) return;
  if (event) {
    const target = event.currentTarget as HTMLElement;
    if (target.hasPointerCapture(event.pointerId)) target.releasePointerCapture(event.pointerId);
  }
  if (!session) {
    if (motionMode.value === "drag-pending") stopMovement();
    return;
  }
  dragSession = null;
  if (!session.started) {
    stopMovement();
    return;
  }
  suppressClickUntil = Date.now() + 320;

  const inertia = settings.value?.inertia ?? 0;
  const speed = Math.abs(session.velocityX) + Math.abs(session.velocityY);
  if (speed > 700 && inertia > 0.05) {
    startInertia(session.velocityX, session.velocityY, inertia);
  } else {
    stopMovement();
    actionId.value = "idle";
  }
  await saveCurrentPosition().catch(() => undefined);
}

function startInertia(initialVelocityX: number, initialVelocityY: number, inertia: number) {
  stopMovement("inertia");
  const token = motionToken;
  const startedAt = performance.now();
  let previousTick = startedAt;
  let velocityX = initialVelocityX;
  let velocityY = initialVelocityY;
  const tick = (now: number) => {
    if (token !== motionToken || motionMode.value !== "inertia") return;
    const dt = Math.max(16, now - previousTick);
    previousTick = now;
    const position = lastKnownPosition;
    if (!position || now - startedAt >= 450 * inertia) {
      stopMovement();
      actionId.value = "idle";
      void saveCurrentPosition().catch(() => undefined);
      return;
    }
    queuePosition(new PhysicalPosition(
      Math.round(position.x + velocityX * (dt / 1000) * inertia),
      Math.round(position.y + velocityY * (dt / 1000) * inertia),
    ));
    const damping = 1 - (0.16 + 0.08 * (1 - inertia));
    velocityX *= damping;
    velocityY *= damping;
    if (velocityX > 60) playAction("running-right");
    else if (velocityX < -60) playAction("running-left");
    else actionId.value = "idle";
    if (Math.abs(velocityX) + Math.abs(velocityY) < 90) {
      stopMovement();
      actionId.value = "idle";
      void saveCurrentPosition().catch(() => undefined);
      return;
    }
    inertiaFrame = window.requestAnimationFrame(tick);
  };
  inertiaFrame = window.requestAnimationFrame(tick);
}

async function openQuickMenu(event: MouseEvent) {
  event.preventDefault();
  if (!isTauri()) return;
  await runtimeApi.showQuickMenu(event.screenX, event.screenY).catch(() => undefined);
}

async function petDoubleClick() {
  window.clearTimeout(clickTimer);
  if (Date.now() < suppressClickUntil) return;
  lastInteractionAt = Date.now();
  scheduleTalk();
  await runtimeApi.showChatWindow().catch(() => {
    showSpeech("对话窗口暂时没有打开，请从右键菜单重试。");
  });
}

function petSingleClick() {
  if (Date.now() < suppressClickUntil) return;
  window.clearTimeout(clickTimer);
  clickTimer = window.setTimeout(() => {
    if (motionMode.value !== "idle") return;
    lastInteractionAt = Date.now();
    scheduleTalk();
    showSpeech("主人，我在这里。");
    motionMode.value = "action";
    if (!playAction("waving") && !playAction("waiting")) stopMovement();
    void runtimeApi.recordInteraction("interaction").catch(() => undefined);
  }, 220);
}

function petKeyboard(event: KeyboardEvent) {
  if (event.key !== "Enter" && event.key !== " ") return;
  event.preventDefault();
  petSingleClick();
}

function scheduleTalk() {
  window.clearTimeout(talkTimer);
  if (!petVisible.value || !settings.value?.talk_enabled) return;
  const interval = Math.max(20, settings.value.talk_interval) * 1000;
  const quietPeriod = Math.max(0, settings.value.talk_after_interaction_delay) * 1000;
  const quietRemaining = Math.max(0, quietPeriod - (Date.now() - lastInteractionAt));
  talkTimer = window.setTimeout(() => {
    if (motionMode.value === "idle" && Date.now() - lastInteractionAt >= quietPeriod) {
      const phrases = [
        "主人，记得喝口水。",
        "我在桌边，不会打扰你。",
        "肩膀放松一点吧。",
        "做完这一小段就休息一下。",
      ];
      showSpeech(phrases[Math.floor(Math.random() * phrases.length)]);
    }
    scheduleTalk();
  }, Math.max(interval, quietRemaining));
}

function scheduleIdleAction() {
  window.clearTimeout(idleTimer);
  if (!petVisible.value) return;
  const delay = Math.max(5, settings.value?.idle_action_interval ?? 45) * 1000;
  idleTimer = window.setTimeout(() => {
    if (motionMode.value === "idle" && manifest.value) {
      const candidates = manifest.value.actions.filter(
        (action) => action.playable
          && !action.id.startsWith("running")
          && !["idle", "failed", "crying", "angry"].includes(action.id),
      );
      if (candidates.length) {
        motionMode.value = "action";
        playAction(candidates[Math.floor(Math.random() * candidates.length)].id);
      }
    }
    scheduleIdleAction();
  }, delay);
}

function scheduleRoam() {
  window.clearTimeout(roamTimer);
  if (!petVisible.value || !settings.value?.roam_enabled || !isTauri()) return;
  roamTimer = window.setTimeout(async () => {
    await roamOnce().catch(() => undefined);
    scheduleRoam();
  }, Math.max(3, settings.value.roam_interval) * 1000);
}

async function roamOnce() {
  if (!settings.value?.roam_enabled || motionMode.value !== "idle") return;
  const token = ++motionToken;
  const settingsRevision = roamSettingsRevision;
  const [position, current, primary, context] = await Promise.all([
    desktopWindow().outerPosition(),
    currentMonitor(),
    primaryMonitor(),
    refreshBounds(),
  ]);
  if (token !== motionToken || settingsRevision !== roamSettingsRevision
    || !settings.value?.roam_enabled || !current || !context?.monitors.length) return;
  lastKnownPosition = position;
  const policy = settings.value;
  const sameMonitor = (left: Monitor, right: Monitor) => left.position.x === right.position.x
    && left.position.y === right.position.y && left.size.width === right.size.width && left.size.height === right.size.height;
  const primaryTarget = primary ?? context.monitors[0];
  // “只在当前屏”优先；关闭跨屏时回到主屏，与 Tk 的屏幕集合保持一致。
  const targetMonitor = policy.roam_current_monitor_only ? current : policy.multi_monitor_roam
    ? context.monitors[Math.floor(Math.random() * context.monitors.length)] : primaryTarget;
  const areaFor = (monitor: Monitor): RoamArea => {
    const area = monitor.workArea;
    const left = area.position.x + SCREEN_PADDING;
    const top = area.position.y + SCREEN_PADDING;
    return {
      left, top,
      right: Math.max(left, area.position.x + area.size.width - context.size.width - SCREEN_PADDING),
      bottom: Math.max(top, area.position.y + area.size.height - context.size.height - SCREEN_PADDING),
    };
  };
  const targetArea = areaFor(targetMonitor);
  const currentAllowsCenter = monitorAllowsCenterRoam(policy, sameMonitor(current, primaryTarget));
  const targetAllowsCenter = monitorAllowsCenterRoam(policy, sameMonitor(targetMonitor, primaryTarget));
  const path = planRoamPath({
    start: position, currentArea: areaFor(current), targetArea,
    sameMonitor: sameMonitor(current, targetMonitor), currentAllowsCenter, targetAllowsCenter,
    distance: policy.roam_distance,
    destination: { x: randomBetween(targetArea.left, targetArea.right), y: randomBetween(targetArea.top, targetArea.bottom) },
  });
  let previous = { x: position.x, y: position.y };
  const totalDistance = path.reduce((total, point) => {
    const segment = Math.hypot(point.x - previous.x, point.y - previous.y);
    previous = point;
    return total + segment;
  }, 0);
  if (totalDistance < 1 || (totalDistance < 10 && currentAllowsCenter && targetAllowsCenter)) return;
  motionMode.value = "roam";
  const frameBudget = Math.min(180, Math.max(10, Math.ceil(totalDistance / Math.max(3, policy.roam_speed * 3))));
  let from = { x: position.x, y: position.y };
  for (const target of path) {
    const distance = Math.hypot(target.x - from.x, target.y - from.y);
    if (!distance) continue;
    playAction(target.x < from.x ? "running-left" : "running-right");
    const steps = Math.max(1, Math.ceil(frameBudget * distance / totalDistance));
    for (let step = 1; step <= steps; step += 1) {
      if (token !== motionToken || motionMode.value !== "roam") return;
      const progress = step / steps;
      const eased = progress * (2 - progress);
      queuePosition(new PhysicalPosition(
        Math.round(from.x + (target.x - from.x) * eased),
        Math.round(from.y + (target.y - from.y) * eased),
      ));
      await delay(28);
    }
    from = target;
  }
  if (token !== motionToken) return;
  motionMode.value = "idle";
  actionId.value = "idle";
  await runtimeApi.recordInteraction("roam").catch(() => undefined);
  await saveCurrentPosition().catch(() => undefined);
}

function handleMoved(position: PhysicalPosition) {
  lastKnownPosition = position;
  if (["drag", "inertia", "roam"].includes(motionMode.value)) return;
  window.clearTimeout(positionSaveTimer);
  positionSaveTimer = window.setTimeout(() => {
    void saveCurrentPosition().catch(() => undefined);
  }, 320);
}

function randomBetween(minimum: number, maximum: number) {
  return Math.round(minimum + Math.random() * Math.max(0, maximum - minimum));
}

function delay(milliseconds: number) {
  return new Promise((resolve) => window.setTimeout(resolve, milliseconds));
}

onMounted(async () => {
  if (isTauri()) {
    regionObserver = new ResizeObserver(scheduleWindowRegions);
    window.addEventListener("resize", scheduleWindowRegions);
  }
  await load();
  if (!isTauri()) return;
  unlisteners.push(
    await desktopWindow().onMoved(({ payload }) => handleMoved(payload)),
    await desktopWindow().onScaleChanged(async () => {
      await handleScaleChanged();
      scheduleWindowRegions();
    }),
    await listen<{ pet_visible: boolean }>("window-state-changed", ({ payload }) => {
      if (petVisible.value === payload.pet_visible) return;
      petVisible.value = payload.pet_visible;
      if (!payload.pet_visible) stopMovement();
      scheduleTalk(); scheduleRoam(); scheduleIdleAction();
    }),
    await listen("pet-shown", () => { lastRegionKey = ""; scheduleWindowRegions(); void constrainCurrentWindow(); }),
    await listen<{ actionId: string }>("pet-action", ({ payload }) => {
      const persistent = ["idle", "running", "running-left", "running-right"].includes(payload.actionId);
      stopMovement(persistent ? "idle" : "action");
      if (!playAction(payload.actionId)) stopMovement();
      else if (payload.actionId === "chase-butterfly") void startButterfly();
    }),
    await listen<{ text: string }>("pet-speech", ({ payload }) => showSpeech(payload.text)),
    await listen<PetManifest>("pet-manifest-changed", ({ payload }) => {
      void stopButterfly();
      shape.value = [];
      manifest.value = payload;
      void fitPetWindow().then(constrainCurrentWindow);
      ready.value = true;
      loadError.value = "";
      actionId.value = "idle";
      stopMovement();
      scheduleTalk();
      scheduleRoam();
      scheduleIdleAction();
    }),
    await listen("runtime-changed", async () => {
      const nextRuntime = await runtimeApi.getRuntimeSummary();
      const previousSettings = runtime.value?.settings;
      runtime.value = nextRuntime;
      const roamKeys = ["roam_enabled", "roam_interval", "roam_speed", "roam_distance", "roam_allow_center",
        "roam_current_monitor_only", "multi_monitor_roam", "primary_monitor_edge_only", "secondary_monitor_full_roam"] as const;
      const roamSettingsChanged = roamKeys.some(key => previousSettings?.[key] !== nextRuntime.settings[key]);
      if (roamSettingsChanged) {
        // 独立版本同时作废等待 IPC 的旧初始化，不打断拖拽、惯性和手动动作。
        roamSettingsRevision += 1;
        if (motionMode.value === "roam") stopMovement();
      }
      if (previousSettings?.scale !== nextRuntime.settings.scale
        || previousSettings?.lock_size_across_monitors !== nextRuntime.settings.lock_size_across_monitors) await fitPetWindow();
      await constrainCurrentWindow();
      if (previousSettings?.talk_enabled !== nextRuntime.settings.talk_enabled
        || previousSettings?.talk_interval !== nextRuntime.settings.talk_interval
        || previousSettings?.talk_after_interaction_delay !== nextRuntime.settings.talk_after_interaction_delay) {
        scheduleTalk();
      }
      if (roamSettingsChanged) scheduleRoam();
      if (previousSettings?.idle_action_interval !== nextRuntime.settings.idle_action_interval) {
        scheduleIdleAction();
      }
    }),
  );
});

onBeforeUnmount(() => {
  regionRevision += 1;
  window.cancelAnimationFrame(regionFrame);
  regionObserver?.disconnect();
  window.removeEventListener("resize", scheduleWindowRegions);
  void stopButterfly();
  stopMovement();
  [wheelTimer, talkTimer, roamTimer, idleTimer, positionSaveTimer, clickTimer].forEach(window.clearTimeout);
  unlisteners.forEach((unlisten) => unlisten());
});
</script>

<template>
  <main
    class="pet-surface"
    :class="[`bubble-${settings?.bubble_style ?? 'thought'}`, { moving: dragging || roaming || motionMode === 'inertia' }]"
    :style="bubbleStyle"
    @contextmenu="openQuickMenu"
    @wheel="resizeWithWheel"
  >
    <div
      v-if="manifest && ready"
      class="pet-hit-area"
      role="button"
      tabindex="0"
      :aria-label="`拖动${manifest.pet.display_name}，单击互动，双击打开对话，右键打开菜单`"
      @pointerdown="beginDrag"
      @pointermove="moveDrag"
      @pointerup="finishDrag"
      @pointercancel="finishDrag"
      @click.stop="petSingleClick"
      @dblclick.stop="petDoubleClick"
      @keydown="petKeyboard"
    >
      <SpritePlayer
        :manifest="manifest"
        :action-id="actionId"
        :scale="renderScale"
        :speed="settings?.animation_speed ?? 1"
        :opacity="settings?.opacity ?? 1"
        :loop="actionId === 'idle' || actionId.startsWith('running')"
        alpha-hit-test
        @shape="updateShape"
        @finished="finishAction"
      />
    </div>
    <button v-else-if="!loading && loadError" class="pet-recovery" type="button" @click="load">
      <RefreshCw :size="15" aria-hidden="true" />
      <span>{{ loadError }}</span>
    </button>
    <span v-else-if="loading" class="pet-loading" aria-live="polite">正在加载宠物…</span>
  </main>
</template>
