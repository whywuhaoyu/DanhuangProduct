import { onBeforeUnmount, onMounted, ref, watchEffect, type Ref } from "vue";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { isTauri } from "../api/runtime";

interface NativeImageDropOptions {
  target: Ref<HTMLElement | null>;
  enabled: () => boolean;
  actionOnly?: boolean;
  onDrop: (paths: string[]) => void | Promise<void>;
  onError?: (message: string) => void;
}

/** 原生文件拖放只把命中区域的路径交给本机导入校验，不读取或上传文件。 */
export function useNativeImageDrop(options: NativeImageDropOptions) {
  const dragOver = ref(false);
  let alive = true;
  let dropping = false;
  let unlisten: UnlistenFn | undefined;

  function hit(position: { x: number; y: number }) {
    const target = options.target.value;
    if (!alive || dropping || !options.enabled() || !target?.isConnected) return false;
    // Tauri 的 DragDropEvent.position 为 PhysicalPosition，DOM 命中使用 CSS 像素。
    const scale = window.devicePixelRatio || 1;
    const element = document.elementFromPoint(position.x / scale, position.y / scale);
    return Boolean(element && target.contains(element));
  }

  watchEffect(() => {
    if (!options.enabled()) dragOver.value = false;
  });

  onMounted(async () => {
    if (!isTauri()) return;
    try {
      const stop = await getCurrentWebview().onDragDropEvent(async ({ payload }) => {
        if (payload.type === "leave") { dragOver.value = false; return; }
        if (payload.type !== "drop") { dragOver.value = hit(payload.position); return; }
        const accepted = hit(payload.position);
        dragOver.value = false;
        if (!accepted) return;
        const paths = [...new Set(payload.paths)];
        const allowed = options.actionOnly ? /\.(png|webp)$/i : /\.(png|webp|jpe?g)$/i;
        if (!paths.length || paths.some(path => !allowed.test(path))) {
          options.onError?.(options.actionOnly ? "动作条只能拖入 PNG 或 WebP 图片。" : "请只拖入 PNG、WebP、JPG 或 JPEG 图片。");
          return;
        }
        dropping = true;
        try { await options.onDrop(paths); }
        catch { if (alive) options.onError?.("拖入图片没有完成，请重新选择文件后重试。"); }
        finally { dropping = false; }
      });
      if (alive) unlisten = stop;
      else stop();
    } catch {
      if (alive) options.onError?.("暂时无法接收拖入图片，仍可使用选择图片按钮。");
    }
  });

  onBeforeUnmount(() => {
    alive = false;
    dragOver.value = false;
    unlisten?.();
  });

  return { dragOver };
}
