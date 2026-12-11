<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { RefreshCw } from "@lucide/vue";
import { emitTo, listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  availableMonitors,
  currentMonitor,
  cursorPosition,
  getCurrentWindow,
  LogicalSize,
  PhysicalPosition,
  PhysicalSize,
  primaryMonitor,
  type Monitor,
} from "@tauri-apps/api/window";
import SpritePlayer from "../components/SpritePlayer.vue";
import { isTauri, runtimeApi } from "../api/runtime";
import { petMotionApi } from "../api/petMotion";
import { companionSpeech, type CompanionSpeechRequest } from "../api/companion";
import type { PetManifest, RuntimeSummary } from "../types/runtime";
import { monitorAllowsCenterRoam, planRoamPath, type RoamArea } from "../features/pet/roamPolicy";
import { chooseCompanionPhrase, idleActionCandidates } from "../features/pet/companionPolicy";
import { useSafeExit } from "../composables/safeExit";

type MotionMode = "idle" | "drag-pending" | "drag" | "inertia" | "roam" | "chase" | "corner" | "action";

interface BoundsContext {
  monitors: Monitor[];
  size: PhysicalSize;
}

interface DragSession {
  startCursor: PhysicalPosition;
  lastCursor: PhysicalPosition;
  grabX: number;
  grabY: number;
  threshold: number;
  physicalScale: number;
  size: PhysicalSize;
  finishing: boolean;
  releaseCursor: PhysicalPosition | null;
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
const windowsPlacement = typeof navigator !== "undefined" && /Windows/.test(navigator.userAgent);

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
let scaleWriteInFlight = false;
let positionSaveInFlight = 0;
let talkTimer = 0;
let companionSessionStarted = performance.now();
const recentPhrases = new Map<string, string[]>();
let roamTimer = 0;
let idleTimer = 0;
let positionSaveTimer = 0;
let inertiaFrame = 0;
let dragFrame = 0;
let motionToken = 0;
let completedRunningCycles = 0;
let roamSettingsRevision = 0;
let lastInteractionAt = performance.now();
let dragPointerId: number | null = null;
let dragSession: DragSession | null = null;
let boundsContext: BoundsContext | null = null;
let lastKnownPosition: PhysicalPosition | null = null;
let pendingPosition: { position: PhysicalPosition; dragSize?: PhysicalSize } | null = null;
let positionWriteInFlight = false;
let clickTimer = 0;
let suppressClickUntil = 0;
let regionFrame = 0;
let regionObserver: ResizeObserver | null = null;
let regionElements: HTMLElement[] = [];
let lastRegionKey = "";
let regionRevision = 0;
let disposed = false;
let companionRequest = 0;
let companionWorkInFlight = 0;
let butterflyTransition: Promise<void> = Promise.resolve();

useSafeExit(async () => {
  if (!dragging.value && motionMode.value !== "idle") stopMovement("idle");
  if (loading.value || dragging.value || scaleWriteInFlight || positionSaveInFlight || companionWorkInFlight) return false;
  // 无宠物或素材读取失败但加载已结束时，没有位置/缩放草稿要写入。
  if (!ready.value) return pendingScale === null && !pendingPosition && !positionWriteInFlight;
  window.clearTimeout(wheelTimer);
  const scale = pendingScale;
  if (scale !== null) {
    scaleWriteInFlight = true;
    try { await runtimeApi.updateSettings({ scale }); if (pendingScale === scale) pendingScale = null; }
    catch { return false; }
    finally { scaleWriteInFlight = false; }
  }
  try { await sizing; await saveCurrentPosition(true); return true; }
  catch { return false; }
}, () => { showSpeech("请先松开桌宠，再退出程序。"); }, {
  freeze: () => {
    [talkTimer, roamTimer, idleTimer, clickTimer, positionSaveTimer].forEach(window.clearTimeout);
    if (!dragging.value && motionMode.value !== "idle") stopMovement("idle");
  },
  thaw: () => { if (!disposed) { scheduleTalk(); scheduleIdleAction(); scheduleRoam(); if (lastKnownPosition && motionMode.value === "idle") handleMoved(lastKnownPosition); } },
});

function publishMotion(error?: string) {
  const petId = manifest.value?.pet.id;
  if (petId) void petMotionApi.publish({ pet_id: petId, mode: motionMode.value, action_id: actionId.value, visible: petVisible.value, error }).catch(() => console.warn("桌面活动状态暂未送达。"));
}
watch([motionMode, actionId, petVisible], () => publishMotion());

function scheduleWindowRegions() {
  if (!isTauri()) return;
  window.cancelAnimationFrame(regionFrame);
  regionFrame = window.requestAnimationFrame(() => { void updateWindowRegions(); });
}

async function updateWindowRegions() {
  const revision = ++regionRevision;
  await nextTick();
  try {
    const scale = windowsPlacement ? webviewFactor.value : await desktopWindow().scaleFactor();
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
const webviewFactor = ref(typeof window === "undefined" ? 1 : (window.devicePixelRatio || 1));
const heldRenderScale = ref<number | null>(null);
const renderScale = computed(() => {
  const factor = displayFactor.value;
  const physicalScale = heldRenderScale.value
    ?? (settings.value?.scale ?? 0.7) * (settings.value?.lock_size_across_monitors ? 1 : factor);
  return physicalScale / (windowsPlacement ? webviewFactor.value : factor);
});
let resolutionQuery: MediaQueryList | undefined;

function watchWebviewResolution() {
  // WebView2 can switch raster scale while the native window still belongs to the previous screen.
  const factor = window.devicePixelRatio || 1;
  if (resolutionQuery && factor === webviewFactor.value) return;
  webviewFactor.value = factor;
  resolutionQuery?.removeEventListener("change", watchWebviewResolution);
  resolutionQuery = window.matchMedia(`(resolution: ${factor}dppx)`);
  resolutionQuery.addEventListener("change", watchWebviewResolution);
  scheduleWindowRegions();
}

function handleViewportResize() {
  if (windowsPlacement) watchWebviewResolution();
  scheduleWindowRegions();
}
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
    void requestCompanion("startup");
  } catch {
    loadError.value = "宠物没有加载成功。点击这里重新加载。";
  } finally {
    loading.value = false;
  }
}

function showSpeech(text: string, targetPetId?: string) {
  if (petVisible.value && text.trim()) void runtimeApi.showPetSpeech(text, undefined, undefined, targetPetId).catch(() => console.warn("气泡暂未显示。"));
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
  if (["running-left", "running-right"].includes(finished) && finished === actionId.value) completedRunningCycles += 1;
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
  if (motionMode.value === "chase" || actionId.value === "chase-butterfly") void stopButterfly();
  motionToken += 1;
  window.cancelAnimationFrame(inertiaFrame);
  inertiaFrame = 0;
  window.cancelAnimationFrame(dragFrame);
  dragFrame = 0;
  const restoreSize = heldRenderScale.value !== null;
  dragPointerId = null;
  dragSession = null;
  heldRenderScale.value = null;
  pendingPosition = null;
  motionMode.value = next;
  if (next === "idle") actionId.value = "idle";
  if (restoreSize && !disposed) void fitPetWindow().then(constrainCurrentWindow).catch(motionFailure);
}

async function stopButterfly() {
  if (!isTauri()) return;
  const hide = butterflyTransition.then(() => runtimeApi.hideWindow("butterfly"));
  butterflyTransition = hide.catch(() => console.warn("蝴蝶窗口暂未隐藏。"));
  await butterflyTransition;
}

async function startButterfly(direction: "left" | "right") {
  if (!isTauri()) return;
  const show = butterflyTransition.then(() => runtimeApi.showButterfly(direction));
  butterflyTransition = show.catch(() => undefined);
  await show;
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

function fitsVisibleDesktop(position: PhysicalPosition, { monitors, size }: BoundsContext) {
  const left = position.x - SCREEN_PADDING;
  const top = position.y - SCREEN_PADDING;
  const right = position.x + size.width + SCREEN_PADDING;
  const bottom = position.y + size.height + SCREEN_PADDING;
  const areas = monitors.map(({ workArea: { position, size } }) => ({
    left: position.x,
    top: position.y,
    right: position.x + size.width,
    bottom: position.y + size.height,
  }));
  // Check the union of work areas without treating gaps between offset monitors as visible.
  const edges = [left, right, ...areas.flatMap((area) => [area.left, area.right])
    .filter((edge) => edge > left && edge < right)].sort((a, b) => a - b);
  return edges.slice(1).every((edge, index) => {
    if (edge === edges[index]) return true;
    let covered = top;
    for (const area of areas.filter((area) => area.left <= edges[index] && area.right >= edge)
      .sort((a, b) => a.top - b.top)) {
      if (area.top > covered) break;
      covered = Math.max(covered, area.bottom);
      if (covered >= bottom) return true;
    }
    return false;
  });
}

function queuePosition(position: PhysicalPosition, dragSize?: PhysicalSize) {
  if (document.body.inert) return;
  pendingPosition = { position: dragSize ? position : constrainPosition(position), dragSize };
  if (!positionWriteInFlight) void flushQueuedPosition();
}

async function flushQueuedPosition() {
  positionWriteInFlight = true;
  try {
    while (pendingPosition) {
      const { position, dragSize } = pendingPosition;
      pendingPosition = null;
      if (!dragSize || !windowsPlacement ||
        !await runtimeApi.placeDraggedPet(position.x, position.y, dragSize.width, dragSize.height)) {
        await desktopWindow().setPosition(position);
      }
      lastKnownPosition = position;
    }
  } catch {
    stopMovement();
    publishMotion("桌宠位置暂未更新，本次移动已停止。");
  } finally {
    positionWriteInFlight = false;
    if (pendingPosition) void flushQueuedPosition();
  }
}

async function constrainCurrentWindow() {
  if (!isTauri() || dragging.value) return;
  const bounds = await refreshBounds();
  const current = await desktopWindow().outerPosition();
  if (dragging.value) return;
  const bounded = bounds && fitsVisibleDesktop(current, bounds) ? current : constrainPosition(current);
  if (bounded.x !== current.x || bounded.y !== current.y) await desktopWindow().setPosition(bounded);
  lastKnownPosition = bounded;
}

async function saveCurrentPosition(forExit = false) {
  if (!isTauri() || (document.body.inert && !forExit)) return;
  positionSaveInFlight++;
  try {
    await waitForQueuedPosition();
    await constrainCurrentWindow();
    const position = lastKnownPosition ?? await desktopWindow().outerPosition();
    await runtimeApi.savePetPosition(position.x, position.y);
  } finally { positionSaveInFlight--; }
}

async function waitForQueuedPosition() {
  if (pendingPosition && !positionWriteInFlight) await flushQueuedPosition();
  while (positionWriteInFlight) await delay(16);
}

function fitPetWindow() {
  sizing = sizing.catch(() => undefined).then(async () => {
    if (!isTauri() || !manifest.value) return;
    const pet = desktopWindow();
    await waitForQueuedPosition();
    const [oldSize, position, factor] = await Promise.all([pet.outerSize(), pet.outerPosition(), pet.scaleFactor()]);
    if (!manifest.value) return;
    displayFactor.value = factor;
    const session = dragSession;
    const heldSize = session?.started && !session.releaseCursor ? session.size : null;
    const scale = (settings.value?.scale ?? 0.7) / (settings.value?.lock_size_across_monitors ? factor : 1);
    const width = Math.ceil(manifest.value.cell_width * scale);
    const height = Math.ceil(manifest.value.cell_height * scale);
    const targetSize = heldSize ?? new PhysicalSize(Math.round(width * factor), Math.round(height * factor));
    const changed = oldSize.width !== targetSize.width || oldSize.height !== targetSize.height;
    if (!changed && !session?.started) return;
    if (session?.started && windowsPlacement) {
      // Apply the new DPI size and anchor in one native move, including on release.
      queuePosition(positionAtGrab(session, session.releaseCursor ?? session.lastCursor, targetSize), targetSize);
      await waitForQueuedPosition();
    } else {
      if (changed) await pet.setSize(heldSize ?? new LogicalSize(width, height));
      const size = changed ? await pet.outerSize() : oldSize;
      if (session?.started && dragSession === session) {
        queuePosition(positionAtGrab(session, session.releaseCursor ?? session.lastCursor, size), size);
        await waitForQueuedPosition();
      } else if (changed && !dragging.value && dragSession === session) {
        // Outside a drag, keep the feet and horizontal center in place.
        lastKnownPosition = new PhysicalPosition(
          position.x + Math.round((oldSize.width - size.width) / 2),
          position.y + oldSize.height - size.height,
        );
        await pet.setPosition(lastKnownPosition);
      }
    }
    if (session?.releaseCursor && dragSession === session) heldRenderScale.value = null;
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
}

function resizeWithWheel(event: WheelEvent) {
  if (document.body.inert || !event.ctrlKey || !settings.value) return;
  event.preventDefault();
  pendingScale = Math.min(1.5, Math.max(0.2, (pendingScale ?? settings.value.scale) + (event.deltaY < 0 ? 0.04 : -0.04)));
  runtime.value!.settings.scale = pendingScale;
  void fitPetWindow();
  window.clearTimeout(wheelTimer);
  wheelTimer = window.setTimeout(async () => {
    const scale = pendingScale;
    pendingScale = null;
    if (scale === null) return;
    scaleWriteInFlight = true;
    try {
      await runtimeApi.updateSettings({ scale });
      showSpeech(`桌宠大小已调至 ${Math.round(scale * 100)}%`, manifest.value?.pet.id);
    }
    catch { if (pendingScale === null) pendingScale = scale; showSpeech("大小没有保存，请在外观设置中重试。"); }
    finally { scaleWriteInFlight = false; }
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
  if (event.button !== 0 || !event.isPrimary || document.body.inert || !isTauri() || dragging.value) return;
  window.clearTimeout(clickTimer);
  window.clearTimeout(positionSaveTimer);
  stopMovement("drag-pending");
  const token = motionToken;
  const target = event.currentTarget as HTMLElement;
  const factor = window.devicePixelRatio;
  const grabX = event.clientX * factor;
  const grabY = event.clientY * factor;
  const physicalScale = renderScale.value * factor;
  try {
    target.setPointerCapture(event.pointerId);
    dragPointerId = event.pointerId;
    const [position, size] = await Promise.all([desktopWindow().outerPosition(), desktopWindow().outerSize()]);
    if (token !== motionToken || motionMode.value !== "drag-pending") return;
    const cursor = new PhysicalPosition(position.x + grabX, position.y + grabY);
    const session: DragSession = {
      startCursor: cursor,
      lastCursor: cursor,
      grabX,
      grabY,
      threshold: DRAG_THRESHOLD * factor,
      physicalScale,
      size,
      finishing: false,
      releaseCursor: null,
      lastTick: performance.now(),
      velocityX: 0,
      velocityY: 0,
      intentX: 0,
      direction: "center",
      lastDirectionChange: performance.now(),
      started: false,
    };
    dragSession = session;
    followDrag(session);
  } catch {
    if (token === motionToken) stopMovement();
  }
}

function positionAtGrab(session: DragSession, cursor: PhysicalPosition, size = session.size) {
  return new PhysicalPosition(
    Math.round(cursor.x - session.grabX * size.width / session.size.width),
    Math.round(cursor.y - session.grabY * size.height / session.size.height),
  );
}

function followDrag(session: DragSession) {
  dragFrame = window.requestAnimationFrame(async () => {
    try {
      if (windowsPlacement) watchWebviewResolution();
      const cursor = await cursorPosition();
      if (dragSession !== session || session.finishing) return;
      moveDrag(session, cursor);
      followDrag(session);
    } catch {
      if (dragSession === session && !session.finishing) stopMovement();
    }
  });
}

function moveDrag(session: DragSession, cursor: PhysicalPosition) {
  if (!session.started && Math.hypot(cursor.x - session.startCursor.x, cursor.y - session.startCursor.y) < session.threshold) return;
  const now = performance.now();
  if (!session.started) {
    session.started = true;
    heldRenderScale.value = session.physicalScale;
    motionMode.value = "drag";
    window.clearTimeout(clickTimer);
    lastInteractionAt = performance.now();
    scheduleTalk();
    void runtimeApi.recordInteraction("interaction", manifest.value?.pet.id).catch(() => console.warn("互动次数未保存。"));
  }

  const deltaX = cursor.x - session.lastCursor.x;
  const deltaY = cursor.y - session.lastCursor.y;
  if (!deltaX && !deltaY) return;
  const dt = Math.max(16, now - session.lastTick) / 1000;
  const sensitivity = settings.value?.drag_sensitivity ?? 1;
  const rawVelocityX = (deltaX / dt) * sensitivity;
  const rawVelocityY = (deltaY / dt) * sensitivity;
  session.velocityX = rawVelocityX * 0.3 + session.velocityX * 0.7;
  session.velocityY = rawVelocityY * 0.3 + session.velocityY * 0.7;
  session.intentX = Math.max(-18, Math.min(18, session.intentX * 0.72 + deltaX));
  session.lastCursor = cursor;
  session.lastTick = now;
  updateDragDirection(session, now, deltaX);

  // 鼠标按住时允许窗口跨在接缝上，屏幕范围约束在松手后恢复。
  queuePosition(positionAtGrab(session, cursor), session.size);
}

async function finishDrag(event: PointerEvent) {
  const session = dragSession;
  if (event.pointerId !== dragPointerId || session?.finishing) return;
  if (session) session.finishing = true;
  const target = event.currentTarget as HTMLElement;
  if (target.hasPointerCapture(event.pointerId)) target.releasePointerCapture(event.pointerId);
  if (!session) {
    if (motionMode.value === "drag-pending") stopMovement();
    return;
  }
  window.cancelAnimationFrame(dragFrame);
  if (session.started) suppressClickUntil = Date.now() + 320;
  const cancelled = event.type !== "pointerup";
  const cursor = cancelled ? session.lastCursor : await cursorPosition().catch(() => session.lastCursor);
  if (dragSession !== session) return;
  moveDrag(session, cursor);
  if (!session.started) {
    stopMovement();
    return;
  }
  suppressClickUntil = Date.now() + 320;
  const inertia = settings.value?.inertia ?? 0;
  const speed = Math.abs(session.velocityX) + Math.abs(session.velocityY);
  const shouldStartInertia = !cancelled && performance.now() - session.lastTick < 100 && speed > 700 && inertia > 0.05;
  session.releaseCursor = cursor;
  await fitPetWindow().catch(() => undefined);
  await waitForQueuedPosition();
  if (dragSession !== session) return;

  if (shouldStartInertia) {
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
  lastInteractionAt = performance.now();
  scheduleTalk();
  await runtimeApi.showChatWindow().catch(() => {
    showSpeech("对话窗口暂时没有打开，请从右键菜单重试。");
  });
}

function petSingleClick() {
  if (document.body.inert || Date.now() < suppressClickUntil) return;
  window.clearTimeout(clickTimer);
  clickTimer = window.setTimeout(() => {
    if (motionMode.value !== "idle") return;
    lastInteractionAt = performance.now();
    scheduleTalk();
    const petId = manifest.value?.pet.id ?? "";
    const recent = recentPhrases.get(petId) ?? [];
    const phrase = chooseCompanionPhrase(
      new Date().getHours(),
      (performance.now() - companionSessionStarted) / 60000,
      (performance.now() - lastInteractionAt) / 60000,
      runtime.value?.companion.level ?? 1,
      recent,
    );
    if (petId) recentPhrases.set(petId, [...recent, phrase].slice(-8));
    showSpeech(phrase, petId || undefined);
    motionMode.value = "action";
    if (!playAction("waving") && !playAction("waiting")) stopMovement();
    companionWorkInFlight++;
    void runtimeApi.recordInteraction("interaction", manifest.value?.pet.id).catch(() => console.warn("互动次数未保存。")).finally(() => { companionWorkInFlight--; });
  }, 220);
}

function petKeyboard(event: KeyboardEvent) {
  if (event.key !== "Enter" && event.key !== " ") return;
  event.preventDefault();
  petSingleClick();
}

async function touchPet() {
  const petId = manifest.value?.pet.id;
  if (document.body.inert || !petId || !petVisible.value || dragging.value) return;
  stopMovement();
  const token = motionToken;
  lastInteractionAt = performance.now();
  scheduleTalk();
  const recent = recentPhrases.get(petId) ?? [];
  const phrase = chooseCompanionPhrase(new Date().getHours(), (performance.now() - companionSessionStarted) / 60000, 0, runtime.value?.companion.level ?? 1, recent);
  const current = () => !disposed && token === motionToken && petId === manifest.value?.pet.id && petVisible.value;
  companionWorkInFlight++;
  try {
    await runtimeApi.recordInteraction("interaction", petId);
    if (!current()) return;
    await runtimeApi.showPetSpeech(phrase, undefined, petId);
    if (!current() || !manifest.value) return;
    recentPhrases.set(petId, [...recent, phrase].slice(-8));
    if (Math.random() < 0.22) {
      const choices = idleActionCandidates(manifest.value.actions, ["waving", "waiting", "review", "failed", "jumping"]);
      if (choices.length) { motionMode.value = "action"; if (!playAction(choices[Math.floor(Math.random() * choices.length)]!)) stopMovement(); }
    }
  } catch { if (current()) publishMotion("摸摸互动没有完成，请重试；未展示的话术不会累计说话次数。"); }
  finally { companionWorkInFlight--; }
}

async function requestCompanion(reason: CompanionSpeechRequest["reason"]) {
  const petId = manifest.value?.pet.id;
  if (document.body.inert || !isTauri() || !petId || !petVisible.value || !settings.value?.talk_enabled || motionMode.value !== "idle") return;
  const request = ++companionRequest;
  const token = motionToken;
  const interaction = lastInteractionAt;
  const recent = recentPhrases.get(petId) ?? [];
  companionWorkInFlight++;
  try {
    const result = await companionSpeech({
      pet_id: petId, reason, hour: new Date().getHours(),
      companion_minutes: (performance.now() - companionSessionStarted) / 60000,
      quiet_minutes: (performance.now() - interaction) / 60000, recent_phrases: recent,
    });
    if (!result || disposed || request !== companionRequest || token !== motionToken || interaction !== lastInteractionAt
      || manifest.value?.pet.id !== petId || result.pet_id !== petId || !petVisible.value
      || !settings.value?.talk_enabled || motionMode.value !== "idle") return;
    if (reason === "scheduled" && performance.now() - interaction < settings.value.talk_after_interaction_delay * 1000) return;
    await runtimeApi.showPetSpeech(result.text, petId);
    recentPhrases.set(petId, [...recent, result.text].slice(-8));
    if (disposed || request !== companionRequest || token !== motionToken || petId !== manifest.value?.pet.id || !petVisible.value) return;
    // 只使用当前宠物确有的原地动作；移动类只能经桌面活动入口发起。
    if (result.action_id && idleActionCandidates(manifest.value.actions, [result.action_id]).includes(result.action_id)) {
      motionMode.value = "action";
      if (!playAction(result.action_id)) stopMovement();
    }
  } catch { console.warn("主动陪伴话术没有送达，本次未记录说话次数。"); }
  finally { companionWorkInFlight--; }
}

function scheduleTalk() {
  window.clearTimeout(talkTimer);
  if (document.body.inert || !petVisible.value || !settings.value?.talk_enabled) return;
  const interval = Math.max(15, settings.value.talk_interval) * 1000;
  const quietPeriod = Math.max(0, settings.value.talk_after_interaction_delay) * 1000;
  const quietRemaining = Math.max(0, quietPeriod - (performance.now() - lastInteractionAt));
  talkTimer = window.setTimeout(async () => {
    if (motionMode.value === "idle" && performance.now() - lastInteractionAt >= quietPeriod) await requestCompanion("scheduled");
    if (!disposed) scheduleTalk();
  }, Math.max(interval, quietRemaining));
}

function scheduleIdleAction() {
  window.clearTimeout(idleTimer);
  if (document.body.inert || !petVisible.value) return;
  const delay = Math.max(3, settings.value?.idle_action_interval ?? 45) * 1000;
  idleTimer = window.setTimeout(() => {
    if (motionMode.value === "idle" && manifest.value) {
      const candidates = idleActionCandidates(manifest.value.actions,
        ["waiting", "waving", "jumping", "review", "failed", ...(settings.value?.quick_menu_actions ?? [])]);
      if (candidates.length) {
        motionMode.value = "action";
        if (!playAction(candidates[Math.floor(Math.random() * candidates.length)]!)) stopMovement();
      }
    }
    scheduleIdleAction();
  }, delay);
}

function scheduleRoam() {
  window.clearTimeout(roamTimer);
  if (document.body.inert || !petVisible.value || !settings.value?.roam_enabled || settings.value.roam_distance_unit === "unknown" || !isTauri()) return;
  roamTimer = window.setTimeout(async () => {
    await roamOnce().catch(motionFailure);
    scheduleRoam();
  }, Math.max(3, settings.value.roam_interval) * 1000);
}

function directionalRunTarget(start: { x: number; y: number }, area: RoamArea, distance: number, direction: "left" | "right") {
  const available = direction === "left" ? Math.max(0, start.x - area.left) : Math.max(0, area.right - start.x);
  const travel = Math.min(distance, available);
  return { x: start.x + (direction === "left" ? -travel : travel), y: start.y };
}

async function roamOnce(forced = false, chase = false, requestedDirection?: "left" | "right") {
  if (document.body.inert || !isTauri() || !petVisible.value || !settings.value || (!forced && (!settings.value.roam_enabled || motionMode.value !== "idle"))) return;
  if (dragging.value) throw new Error("正在拖动桌宠，请松开后再试。");
  const policy = settings.value;
  if (policy.roam_distance_unit === "unknown" || policy.roam_units_version !== 2) throw new Error("请先在巡游设置中确认速度和距离单位。");
  if (!manifest.value?.actions.some(action => action.playable && action.id.startsWith("running-"))) throw new Error("当前宠物还没有可用的跑动动作。");
  if (requestedDirection && !manifest.value.actions.some(action => action.playable && action.id === `running-${requestedDirection}`)) throw new Error("当前宠物还没有这个方向的跑动动作。");
  stopMovement(chase ? "chase" : "roam");
  const token = motionToken;
  const petId = manifest.value.pet.id;
  const settingsRevision = roamSettingsRevision;
  const active = () => !disposed && token === motionToken && petId === manifest.value?.pet.id && petVisible.value && settingsRevision === roamSettingsRevision;
  try {
    await waitForQueuedPosition();
    const [position, current, primary, context] = await Promise.all([
      desktopWindow().outerPosition(), currentMonitor(), primaryMonitor(), refreshBounds(),
    ]);
    if (!active() || !current || !context?.monitors.length) return;
    lastKnownPosition = position;
    const sameMonitor = (left: Monitor, right: Monitor) => left.position.x === right.position.x
      && left.position.y === right.position.y && left.size.width === right.size.width && left.size.height === right.size.height;
    const primaryTarget = primary ?? context.monitors[0]!;
    const targetMonitor = requestedDirection || chase || policy.roam_current_monitor_only ? current : policy.multi_monitor_roam
      ? context.monitors[Math.floor(Math.random() * context.monitors.length)]! : current;
    const areaFor = (monitor: Monitor): RoamArea => {
      const area = monitor.workArea;
      const left = area.position.x + SCREEN_PADDING, top = area.position.y + SCREEN_PADDING;
      return { left, top, right: Math.max(left, area.position.x + area.size.width - context.size.width - SCREEN_PADDING),
        bottom: Math.max(top, area.position.y + area.size.height - context.size.height - SCREEN_PADDING) };
    };
    const targetArea = areaFor(targetMonitor), currentArea = areaFor(current);
    const direction = requestedDirection ?? (currentArea.right - position.x >= position.x - currentArea.left ? "right" : "left");
    const chaseDistance = Math.min(520, Math.max(260, current.workArea.size.width * 0.28));
    const distance = policy.roam_distance_unit === "screen_fraction" ? policy.roam_distance * current.workArea.size.width : policy.roam_distance;
    // 显式左右跑动只走当前屏幕内的水平短路径，不交给沿边巡游重新选方向。
    const path = requestedDirection ? [directionalRunTarget(position, currentArea, distance, requestedDirection)] : chase ? [{
      x: Math.min(currentArea.right, Math.max(currentArea.left, position.x + (direction === "right" ? chaseDistance : -chaseDistance))),
      y: Math.min(currentArea.bottom, Math.max(currentArea.top, position.y + [-36, -22, 18, 30][Math.floor(Math.random() * 4)]!)),
    }] : planRoamPath({
      start: position, currentArea, targetArea, sameMonitor: sameMonitor(current, targetMonitor),
      currentAllowsCenter: monitorAllowsCenterRoam(policy, sameMonitor(current, primaryTarget)),
      targetAllowsCenter: monitorAllowsCenterRoam(policy, sameMonitor(targetMonitor, primaryTarget)), distance,
      destination: { x: randomBetween(targetArea.left, targetArea.right), y: randomBetween(targetArea.top, targetArea.bottom) },
    });
    if (chase) { await startButterfly(direction); if (!active()) return; }
    let from = { x: position.x, y: position.y };
    for (const target of path) {
      if (!active()) return;
      const segment = Math.hypot(target.x - from.x, target.y - from.y);
      if (segment < 1 && !requestedDirection) continue;
      const running = requestedDirection ? `running-${requestedDirection}` : target.x < from.x ? "running-left" : "running-right";
      // 同动作可能正播放到半程；等两个 finished 保证新请求后至少完整播放一轮。
      const completeBy = completedRunningCycles + (actionId.value === running ? 2 : 1);
      if (!playAction(chase && running === "running-right" ? "chase-butterfly" : running)) playAction(running);
      let traveled = 0, tickAt = performance.now();
      while (traveled < segment) {
        await delay(28);
        if (!active()) return;
        const now = performance.now();
        // 实际时间步进；挂起后不一次跳过整段屏幕。
        traveled = Math.min(segment, traveled + policy.roam_speed * Math.min(0.1, (now - tickAt) / 1000));
        tickAt = now;
        const progress = traveled / segment;
        const point = new PhysicalPosition(Math.round(from.x + (target.x - from.x) * progress), Math.round(from.y + (target.y - from.y) * progress));
        queuePosition(point);
        await waitForQueuedPosition();
        if (!active()) return;
        if (chase) await emitTo("butterfly", "butterfly-follow", {
          x: point.x + (direction === "right" ? context.size.width - 20 : -20),
          y: point.y + Math.round(18 + Math.sin(now / 170) * 12), direction,
          area: { left: current.workArea.position.x, top: current.workArea.position.y,
            right: current.workArea.position.x + current.workArea.size.width, bottom: current.workArea.position.y + current.workArea.size.height },
        });
      }
      if (requestedDirection) {
        while (active() && completedRunningCycles < completeBy) await delay(28);
        if (!active()) return;
      }
      from = target;
      if (!chase && !requestedDirection && (nearCorner(target, currentArea) || nearCorner(target, targetArea))) {
        const cornerAction = ["sniffing", "standing", "tongue"].find(id => manifest.value?.actions.some(action => action.id === id && action.playable));
        if (cornerAction) {
          motionMode.value = "corner"; playAction(cornerAction);
          await delay(randomBetween(700, 1400));
          if (!active()) return;
          motionMode.value = "roam";
        }
      }
    }
    if (!active()) return;
    await saveCurrentPosition();
    if (!active()) return;
    await runtimeApi.recordInteraction("roam", petId);
  } finally {
    if (token === motionToken) { stopMovement(); await stopButterfly(); scheduleRoam(); }
  }
}

function nearCorner(point: { x: number; y: number }, area: RoamArea) {
  return Math.min(Math.abs(point.x - area.left), Math.abs(point.x - area.right)) <= 6
    && Math.min(Math.abs(point.y - area.top), Math.abs(point.y - area.bottom)) <= 6;
}

function motionFailure(reason: unknown) {
  const message = reason instanceof Error ? reason.message : "桌面活动没有完成，请重试。";
  publishMotion(message);
}

function handleMoved(position: PhysicalPosition) {
  lastKnownPosition = position;
  if (dragging.value || ["inertia", "roam", "chase", "corner"].includes(motionMode.value)) return;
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
    window.addEventListener("resize", handleViewportResize);
    if (windowsPlacement) watchWebviewResolution();
  }
  await load();
  if (!isTauri()) return;
  unlisteners.push(
    await desktopWindow().onMoved(({ payload }) => handleMoved(payload)),
    await desktopWindow().onScaleChanged(async ({ payload }) => {
      displayFactor.value = payload.scaleFactor;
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
    await listen("pet-motion-query", () => publishMotion()),
    await listen<{ pet_id: string; kind: string }>("pet-motion-control", ({ payload }) => {
      if (payload.pet_id !== manifest.value?.pet.id) return;
      lastInteractionAt = performance.now(); scheduleTalk();
      if (payload.kind === "stop") { stopMovement(); void saveCurrentPosition().catch(motionFailure); }
      else void roamOnce(true, payload.kind === "chase").catch(motionFailure);
    }),
    await listen<{ pet_id: string }>("pet-touch", ({ payload }) => {
      if (payload.pet_id !== manifest.value?.pet.id || !petVisible.value) return;
      void touchPet();
    }),
    await listen<{ actionId: string; pet_id?: string }>("pet-action", ({ payload }) => {
      if (payload.pet_id && payload.pet_id !== manifest.value?.pet.id) return;
      lastInteractionAt = performance.now();
      scheduleTalk();
      if (["running", "running-left", "running-right", "chase-butterfly"].includes(payload.actionId)) {
        const direction = payload.actionId === "running-left" ? "left" : payload.actionId === "running-right" ? "right" : undefined;
        void roamOnce(true, payload.actionId === "chase-butterfly", direction).catch(motionFailure); return;
      }
      stopMovement(payload.actionId === "idle" ? "idle" : "action");
      if (!playAction(payload.actionId)) stopMovement();
    }),
    await listen<{ text: string; pet_id?: string; action_id?: string }>("pet-speech", ({ payload }) => {
      if (payload.pet_id && payload.pet_id !== manifest.value?.pet.id) return;
      lastInteractionAt = performance.now();
      scheduleTalk();
      showSpeech(payload.text, payload.pet_id);
      if (payload.action_id && petVisible.value && motionMode.value === "idle" && manifest.value
        && idleActionCandidates(manifest.value.actions, [payload.action_id]).includes(payload.action_id)) {
        motionMode.value = "action";
        if (!playAction(payload.action_id)) stopMovement();
      }
    }),
    await listen<{ pet_id: string; level: number; title: string }>("pet-level-up", ({ payload }) => {
      if (payload.pet_id !== manifest.value?.pet.id || !petVisible.value) return;
      if (!Number.isSafeInteger(payload.level) || payload.level < 1 || !payload.title) return;
      showSpeech(`我升级了：Lv${payload.level} ${payload.title}。`, payload.pet_id);
    }),
    await listen<PetManifest>("pet-manifest-changed", ({ payload }) => {
      const switched = manifest.value?.pet.id !== payload.pet.id;
      if (switched) {
        companionSessionStarted = performance.now();
        lastInteractionAt = companionSessionStarted;
      }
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
      if (switched) void requestCompanion("switch");
    }),
    await listen("runtime-changed", async () => {
      const nextRuntime = await runtimeApi.getRuntimeSummary();
      const previousSettings = runtime.value?.settings;
      runtime.value = nextRuntime;
      const roamKeys = ["roam_enabled", "roam_interval", "roam_speed", "roam_distance", "roam_distance_unit", "roam_units_version", "roam_allow_center",
        "roam_current_monitor_only", "multi_monitor_roam", "primary_monitor_edge_only", "secondary_monitor_full_roam"] as const;
      const roamSettingsChanged = roamKeys.some(key => previousSettings?.[key] !== nextRuntime.settings[key]);
      if (roamSettingsChanged) {
        // 独立版本同时作废等待 IPC 的旧初始化，不打断拖拽、惯性和手动动作。
        roamSettingsRevision += 1;
        if (["roam", "chase", "corner"].includes(motionMode.value)) stopMovement();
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
  disposed = true;
  companionRequest++;
  regionRevision += 1;
  window.cancelAnimationFrame(regionFrame);
  regionObserver?.disconnect();
  window.removeEventListener("resize", handleViewportResize);
  resolutionQuery?.removeEventListener("change", watchWebviewResolution);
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
      @pointerup="finishDrag"
      @pointercancel="finishDrag"
      @lostpointercapture="finishDrag"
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
        :loop="actionId === 'idle' || actionId.startsWith('running') || motionMode === 'chase'"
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
