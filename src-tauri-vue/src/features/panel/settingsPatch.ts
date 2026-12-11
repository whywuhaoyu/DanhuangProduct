import type { SettingsPatch } from "../../types/runtime";

// 后端会将巡游速度、距离及单位作为一个整体写入；CAS 也须覆盖整个组合。
export function includeRoamUnitFields(changed: SettingsPatch, current: SettingsPatch): SettingsPatch {
  const keys = ["roam_speed", "roam_distance", "roam_units_version", "roam_distance_unit"] as const;
  if (keys.some(key => Object.prototype.hasOwnProperty.call(changed, key))) {
    for (const key of keys) Object.assign(changed, { [key]: current[key] });
  }
  return changed;
}
