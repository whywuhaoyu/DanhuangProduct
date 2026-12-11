/**
 * 当 body 应用了 CSS `zoom`（界面字号缩放）时，Chromium 返回的
 * `getBoundingClientRect()` 与 `window.innerWidth/innerHeight` 为视口缩放后像素，
 * 而挂载在 `body` 下的 `<Teleport to="body">` 浮层会再次乘以 `body` 的 `zoom`。
 * 统一除以有效缩放倍率可确保下拉框与菜单在任意 80%–140% 缩放下精准对齐触发器。
 */
export function getBodyZoom(): number {
  if (typeof window === "undefined" || typeof document === "undefined" || !document.body) {
    return 1;
  }
  const raw = Number.parseFloat(getComputedStyle(document.body).zoom || "1");
  return Number.isFinite(raw) && raw > 0 ? raw : 1;
}

export interface ZoomedViewportMetrics {
  zoom: number;
  viewportWidth: number;
  viewportHeight: number;
  rect: {
    left: number;
    right: number;
    top: number;
    bottom: number;
    width: number;
    height: number;
  };
}

export function rectInBodyCoords(element: Element): ZoomedViewportMetrics {
  const zoom = getBodyZoom();
  const raw = element.getBoundingClientRect();
  return {
    zoom,
    viewportWidth: window.innerWidth / zoom,
    viewportHeight: window.innerHeight / zoom,
    rect: {
      left: raw.left / zoom,
      right: raw.right / zoom,
      top: raw.top / zoom,
      bottom: raw.bottom / zoom,
      width: raw.width / zoom,
      height: raw.height / zoom,
    },
  };
}
