import { nextTick, onBeforeUnmount, onMounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isTauri } from "../api/runtime";

/** 每个窗口冻结后检查自身未保存状态，取消时只解冻匹配的请求。 */
export function useSafeExit(check: () => boolean | Promise<boolean>, blocked: () => void, hooks: { freeze?: () => void; thaw?: () => void } = {}) {
  let request = "";
  let disposed = false;
  let checking = false;
  let canceled = false;
  let retryTimer: ReturnType<typeof setTimeout> | undefined;
  const unlisteners: UnlistenFn[] = [];
  const release = () => { request = ""; canceled = false; document.body.inert = false; hooks.thaw?.(); };
  const register = async () => {
    let cancel: UnlistenFn | undefined;
    try {
    cancel = await listen<{ requestId: string }>("cancel-app-exit", ({ payload }) => {
      if (request !== payload.requestId) return;
      canceled = true;
      // 正在进行的本机保存必须先收尾，否则解冻后可能覆盖用户的新操作。
      if (!checking) release();
    });
    if (disposed) { cancel(); return; }
    const prepare = await listen<{ requestId: string }>("prepare-app-exit", async ({ payload }) => {
      if (request || !payload.requestId) return;
      request = payload.requestId;
      document.body.inert = true;
      checking = true;
      let ready = false;
      try { hooks.freeze?.(); await nextTick(); ready = !disposed && !canceled && await check(); } catch { ready = false; }
      checking = false;
      if (disposed) return;
      if (canceled) { release(); return; }
      if (request !== payload.requestId) return;
      if (!ready) blocked();
      try { await invoke("respond_safe_exit", { requestId: payload.requestId, ready }); }
      catch {
        if (request === payload.requestId) { release(); blocked(); }
      }
    });
    if (disposed) { prepare(); cancel(); return; }
    unlisteners.push(cancel, prepare);
    } catch {
      cancel?.();
      // 监听可能暂时失败；不能强退，后台重试使下一次退出可恢复。
      if (!disposed) retryTimer = setTimeout(() => { void register(); }, 2000);
    }
  };
  onMounted(() => { if (isTauri()) void register(); });
  onBeforeUnmount(() => {
    disposed = true;
    if (retryTimer) clearTimeout(retryTimer);
    if (request) void invoke("respond_safe_exit", { requestId: request, ready: false }).catch(() => {});
    unlisteners.forEach(stop => stop());
    document.body.inert = false;
  });
}
