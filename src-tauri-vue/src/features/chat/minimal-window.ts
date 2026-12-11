import { currentMonitor, getCurrentWindow, LogicalSize, PhysicalPosition } from "@tauri-apps/api/window";
import { isTauri } from "../../api/runtime";

type FullWindowSnapshot = { width: number; height: number; maximized: boolean };
let fullWindow: FullWindowSnapshot | null = null;
let sequence = 0;
let running: Promise<void> = Promise.resolve();
// 仅在确认实际处于完整窗口时采集快照；失败时保留旧快照，避免把窄窗误当完整尺寸。
let geometry: "full" | "minimal" | "uncertain" = "full";

async function waitForMaximized(expected: boolean) {
  const window = getCurrentWindow();
  for (let attempt = 0; attempt < 20; attempt++) {
    if (await window.isMaximized() === expected) return;
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  throw new Error("窗口最大化状态未能更新");
}

async function keepOnCurrentScreen() {
  const window = getCurrentWindow();
  const [monitor, position, size] = await Promise.all([currentMonitor(), window.outerPosition(), window.outerSize()]);
  if (!monitor) throw new Error("无法读取当前显示器工作区");
  const { position: origin, size: work } = monitor.workArea;
  const x = Math.max(origin.x, Math.min(position.x, origin.x + work.width - size.width));
  const y = Math.max(origin.y, Math.min(position.y, origin.y + work.height - size.height));
  if (x !== position.x || y !== position.y) await window.setPosition(new PhysicalPosition(x, y));
}

/** Returns false if the window is minimized/hidden and resizing should wait for focus. */
export function setMinimalWindowSize(minimal: boolean, explicitFull = false): Promise<{ applied: boolean; clamped: boolean; insufficient: boolean }> {
  if (!isTauri()) return Promise.resolve({ applied: true, clamped: false, insufficient: false });
  const revision = ++sequence;
  let applied = false;
  let clamped = false;
  let insufficient = false;
  const task = running.catch(() => {}).then(async () => {
    if (revision !== sequence) return;
    const window = getCurrentWindow();
    if (await window.isMinimized() || !await window.isVisible()) return;
    if (minimal) {
      if (geometry === "minimal") {
        const monitor = await currentMonitor();
        if (!monitor || !(monitor.scaleFactor > 0)) throw new Error("无法读取当前显示器工作区");
        insufficient = monitor.workArea.size.width / monitor.scaleFactor < 420 || monitor.workArea.size.height / monitor.scaleFactor < 520;
        applied = true; return;
      }
      const maximized = await window.isMaximized();
      try {
        if (maximized) { await window.toggleMaximize(); await waitForMaximized(false); }
        if (geometry === "full") {
          const [size, factor] = await Promise.all([window.innerSize(), window.scaleFactor()]);
          if (!(factor > 0 && size.width > 0 && size.height > 0)) throw new Error("无法读取原窗口尺寸");
          fullWindow = { width: size.width / factor, height: size.height / factor, maximized };
        }
        if (!fullWindow) throw new Error("原窗口尺寸尚未确认");
        await window.setMinSize(new LogicalSize(420, 520));
        const monitor = await currentMonitor();
        if (!monitor || !(monitor.scaleFactor > 0)) throw new Error("无法读取当前显示器工作区");
        insufficient = monitor.workArea.size.width / monitor.scaleFactor < 420 || monitor.workArea.size.height / monitor.scaleFactor < 520;
        const minimalHeight = Math.min(600, Math.max(520, monitor.workArea.size.height / monitor.scaleFactor));
        clamped = minimalHeight < 600;
        await window.setSize(new LogicalSize(420, minimalHeight));
        await keepOnCurrentScreen();
        geometry = "minimal"; applied = true;
      } catch (error) {
        // 保留原尺寸供重试；尽力恢复完整窗口最小尺寸和窗口大小。
        let restored = true;
        await window.setMinSize(new LogicalSize(620, 520)).catch(() => { restored = false; });
        if (fullWindow) await window.setSize(new LogicalSize(fullWindow.width, fullWindow.height)).catch(() => { restored = false; });
        if (maximized && !await window.isMaximized().catch(() => false)) await window.toggleMaximize().catch(() => { restored = false; });
        geometry = restored ? "full" : "uncertain";
        throw error;
      }
    } else {
      try {
        const monitor = await currentMonitor();
        if (!monitor || !(monitor.scaleFactor > 0)) throw new Error("无法读取当前显示器工作区");
        insufficient = monitor.workArea.size.width / monitor.scaleFactor < 620 || monitor.workArea.size.height / monitor.scaleFactor < 520;
        await window.setMinSize(new LogicalSize(620, 520));
        if (fullWindow && geometry !== "full") {
          const width = Math.min(fullWindow.width, Math.max(620, monitor.workArea.size.width / monitor.scaleFactor));
          const height = Math.min(fullWindow.height, Math.max(520, monitor.workArea.size.height / monitor.scaleFactor));
          clamped = width < fullWindow.width || height < fullWindow.height;
          await window.setSize(new LogicalSize(width, height));
          if (fullWindow.maximized && !await window.isMaximized()) { await window.toggleMaximize(); await waitForMaximized(true); }
          else if (!fullWindow.maximized) await keepOnCurrentScreen();
        }
        geometry = "full"; applied = true;
        if (explicitFull) fullWindow = null;
      } catch (error) { geometry = "uncertain"; throw error; }
    }
  });
  running = task;
  return task.then(() => ({ applied, clamped, insufficient }));
}
