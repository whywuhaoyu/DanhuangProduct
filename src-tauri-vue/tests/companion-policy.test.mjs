import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import ts from "typescript";

async function loadTs(relPath) {
  const source = await readFile(new URL(relPath, import.meta.url), "utf8");
  const js = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 },
  }).outputText;
  return import(`data:text/javascript;base64,${Buffer.from(js).toString("base64")}`);
}

const { chooseCompanionPhrase, idleActionCandidates } = await loadTs("../src/features/pet/companionPolicy.ts");
const { planRoamPath } = await loadTs("../src/features/pet/roamPolicy.ts");

// 1. 陪伴话术去重与时段边界
const first = chooseCompanionPhrase(9, 10, 5, 1, []);
assert.ok(typeof first === "string" && first.length > 0);
const second = chooseCompanionPhrase(9, 10, 5, 1, [first]);
assert.notEqual(second, first);
const lateNight = chooseCompanionPhrase(23, 90, 20, 4, []);
assert.ok(lateNight.length > 0);

// 2. 原地动作筛选排除移动类与不可播放动作
const candidates = idleActionCandidates(
  [
    { id: "idle", playable: true },
    { id: "running-left", playable: true },
    { id: "running-right", playable: true },
    { id: "waving", playable: true },
    { id: "jumping", playable: false },
  ],
  ["waving", "running-left", "jumping", "idle"],
);
assert.deepEqual(candidates, ["waving"]);

// 3. 巡游路径规划边界
const area = { left: 8, top: 8, right: 1800, bottom: 960 };
const path = planRoamPath({
  start: { x: 100, y: 500 },
  currentArea: area,
  targetArea: area,
  sameMonitor: true,
  currentAllowsCenter: false,
  targetAllowsCenter: false,
  distance: 400,
  destination: { x: 800, y: 500 },
});
assert.ok(Array.isArray(path) && path.length > 0);
for (const pt of path) {
  assert.ok(pt.x >= area.left && pt.x <= area.right);
  assert.ok(pt.y >= area.top && pt.y <= area.bottom);
}

console.log("陪伴话术去重、动作筛选与巡游路径边界测试全部通过。");
