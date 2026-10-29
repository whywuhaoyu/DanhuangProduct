import type { SettingsSummary } from "../../types/runtime";

/**
 * 只处理巡游策略与边缘短路径，不参与拖拽和惯性。
 * @author why
 */
export interface RoamPoint { x: number; y: number }
export interface RoamArea { left: number; top: number; right: number; bottom: number }

type CenterSettings = Pick<SettingsSummary,
  "primary_monitor_edge_only" | "multi_monitor_roam" | "secondary_monitor_full_roam" | "roam_allow_center">;

/** 沿用 Tk 的屏幕策略优先级，不能用通用开关短路主屏限制。 */
export function monitorAllowsCenterRoam(settings: CenterSettings, isPrimary: boolean): boolean {
  if (isPrimary && settings.primary_monitor_edge_only) return false;
  if (!isPrimary && settings.multi_monitor_roam && settings.secondary_monitor_full_roam) return true;
  return settings.roam_allow_center;
}

interface RoamPlan {
  start: RoamPoint;
  currentArea: RoamArea;
  targetArea: RoamArea;
  sameMonitor: boolean;
  currentAllowsCenter: boolean;
  targetAllowsCenter: boolean;
  distance: number;
  destination: RoamPoint;
}

const distanceBetween = (a: RoamPoint, b: RoamPoint) => Math.hypot(b.x - a.x, b.y - a.y);
const clamp = (value: number, minimum: number, maximum: number) => Math.min(Math.max(value, minimum), maximum);

function nearestEdge(point: RoamPoint, area: RoamArea): RoamPoint {
  const x = clamp(point.x, area.left, area.right);
  const y = clamp(point.y, area.top, area.bottom);
  const candidates = [
    { x, y: area.top }, { x: area.right, y },
    { x, y: area.bottom }, { x: area.left, y },
  ];
  return candidates.reduce((nearest, candidate) =>
    distanceBetween(point, candidate) < distanceBetween(point, nearest) ? candidate : nearest);
}

function edgeCoordinate(point: RoamPoint, area: RoamArea): number {
  const width = area.right - area.left;
  const height = area.bottom - area.top;
  if (point.y === area.top) return point.x - area.left;
  if (point.x === area.right) return width + point.y - area.top;
  if (point.y === area.bottom) return width + height + area.right - point.x;
  return width * 2 + height + area.bottom - point.y;
}

function pointAtEdge(coordinate: number, area: RoamArea): RoamPoint {
  const width = area.right - area.left;
  const height = area.bottom - area.top;
  let remaining = coordinate % ((width + height) * 2);
  if (remaining <= width) return { x: area.left + remaining, y: area.top };
  remaining -= width;
  if (remaining <= height) return { x: area.right, y: area.top + remaining };
  remaining -= height;
  if (remaining <= width) return { x: area.right - remaining, y: area.bottom };
  return { x: area.left, y: area.bottom - (remaining - width) };
}

/** 按四边路径的长度截断，不能把边界目标向量缩短到屏幕中央。 */
function walkEdge(start: RoamPoint, area: RoamArea, distance: number, until?: RoamPoint): RoamPoint[] {
  const width = area.right - area.left;
  const height = area.bottom - area.top;
  const perimeter = (width + height) * 2;
  if (!perimeter) return [];
  const from = edgeCoordinate(start, area);
  const remaining = until ? (edgeCoordinate(until, area) - from + perimeter) % perimeter : perimeter;
  const end = from + Math.min(Math.max(0, distance), remaining);
  if (end === from) return [];
  const corners = [width, width + height, width * 2 + height, perimeter];
  const coordinates = [...new Set(corners.concat(corners.map(value => value + perimeter)))]
    .filter(value => value > from && value < end);
  return coordinates.concat(end).map(value => pointAtEdge(value, area));
}

function exitTowardTarget(start: RoamPoint, current: RoamArea, target: RoamArea): RoamPoint {
  const deltaX = (target.left + target.right - current.left - current.right) / 2;
  const deltaY = (target.top + target.bottom - current.top - current.bottom) / 2;
  if (Math.abs(deltaX) >= Math.abs(deltaY)) {
    return { x: deltaX < 0 ? current.left : current.right, y: clamp(start.y, current.top, current.bottom) };
  }
  return { x: clamp(start.x, current.left, current.right), y: deltaY < 0 ? current.top : current.bottom };
}

/** 只规划本次巡游的短路径；窗口写入、取消和动画仍由原运动链路处理。 */
export function planRoamPath(plan: RoamPlan): RoamPoint[] {
  const { start, currentArea, targetArea, sameMonitor, currentAllowsCenter, targetAllowsCenter, distance, destination } = plan;
  if (!currentAllowsCenter) {
    const edge = nearestEdge(start, currentArea);
    // 与 Tk 一致：回到最近边缘是独立一步，不受沿边行走距离截断。
    if (distanceBetween(start, edge) > 0) return [edge];
    if (sameMonitor) return walkEdge(edge, currentArea, distance);
    const exit = exitTowardTarget(edge, currentArea, targetArea);
    if (distanceBetween(edge, exit) > 0) return walkEdge(edge, currentArea, distance, exit);
  }
  if (!sameMonitor) {
    // 先从朝向目标屏的出口抵达入口，避免跨屏时切穿受限屏幕的中央。
    const entry = nearestEdge(start, targetArea);
    return targetAllowsCenter ? [entry, destination] : [entry];
  }
  const length = distanceBetween(start, destination);
  const ratio = length ? Math.min(1, Math.max(0, distance) / length) : 0;
  return [{ x: start.x + (destination.x - start.x) * ratio, y: start.y + (destination.y - start.y) * ratio }];
}
