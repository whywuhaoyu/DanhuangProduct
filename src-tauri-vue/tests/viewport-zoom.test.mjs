import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import ts from "typescript";

const source = await readFile(new URL("../src/utils/viewportZoom.ts", import.meta.url), "utf8");
const js = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 },
}).outputText;
const { getBodyZoom, rectInBodyCoords } = await import(
  `data:text/javascript;base64,${Buffer.from(js).toString("base64")}`
);

// 1. 非浏览器环境默认返回 1
assert.equal(getBodyZoom(), 1);

// 2. 模拟 Chromium body zoom = 1.4，验证 rect 与视口尺寸统一除回 body 坐标系
globalThis.window = { innerWidth: 894, innerHeight: 547 };
globalThis.document = { body: {} };
globalThis.getComputedStyle = () => ({ zoom: "1.4" });

assert.equal(getBodyZoom(), 1.4);
const fakeEl = {
  getBoundingClientRect: () => ({ left: 280, right: 532, top: 168, bottom: 221.2, width: 252, height: 53.2 }),
};
const metrics = rectInBodyCoords(fakeEl);
assert.ok(Math.abs(metrics.rect.left - 200) < 0.01);
assert.ok(Math.abs(metrics.rect.width - 180) < 0.01);
assert.ok(Math.abs(metrics.viewportWidth - 894 / 1.4) < 0.01);
assert.ok(Math.abs(metrics.viewportHeight - 547 / 1.4) < 0.01);

// 3. 异常 zoom 值（0 / NaN / 负数）安全回退为 1
globalThis.getComputedStyle = () => ({ zoom: "0" });
assert.equal(getBodyZoom(), 1);
globalThis.getComputedStyle = () => ({ zoom: "normal" });
assert.equal(getBodyZoom(), 1);

console.log("body CSS zoom 浮层坐标换算与异常回退测试全部通过。");
