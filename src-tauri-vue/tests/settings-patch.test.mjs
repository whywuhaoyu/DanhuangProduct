import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import ts from "typescript";

const source = await readFile(new URL("../src/features/panel/settingsPatch.ts", import.meta.url), "utf8");
const js = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 } }).outputText;
const { includeRoamUnitFields } = await import(`data:text/javascript;base64,${Buffer.from(js).toString("base64")}`);
const saved = { roam_speed: 115, roam_distance: 0.55, roam_units_version: 2, roam_distance_unit: "screen_fraction" };
for (const [field, value] of [["roam_speed", 120], ["roam_distance", 0.6]]) {
  const current = { ...saved, [field]: value };
  const patch = includeRoamUnitFields({ [field]: value }, current);
  assert.deepEqual(patch, current);
  const expected = Object.fromEntries(Object.keys(patch).map(key => [key, saved[key]]));
  assert.deepEqual(expected, saved);
}
const unknown = { roam_speed: 12, roam_distance: 4000, roam_units_version: 0, roam_distance_unit: "unknown" };
assert.deepEqual(includeRoamUnitFields({ roam_speed: 12 }, unknown), unknown);
assert.deepEqual(includeRoamUnitFields({ roam_enabled: true }, unknown), { roam_enabled: true });
console.log("巡游组合字段与 CAS 基线检查通过；未知单位未被伪装为有效单位。");
