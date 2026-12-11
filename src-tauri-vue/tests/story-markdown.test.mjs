import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import ts from "typescript";

const source = await readFile(new URL("../src/features/panel/storyMarkdown.ts", import.meta.url), "utf8");
const js = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 },
}).outputText;
const { parseStoryMarkdown, parseInlineMarkdown } = await import(
  `data:text/javascript;base64,${Buffer.from(js).toString("base64")}`
);

// 1. 标题、引用、列表、行内样式与图片标记
const sample = [
  "## 公园午后",
  "",
  "今天带着 **蛋黄** 去散步，还写了 `hello` 和 *微风*。",
  "> 第一行引用",
  "> 第二行引用",
  "- 买零食",
  "- 追蝴蝶",
  "[[图片:park.png]]",
  "最后一句 [[图片:missing.jpg]] 结尾。",
].join("\r\n");

const { blocks, usedAssets } = parseStoryMarkdown(sample, ["stories/pet-1/park.png", "stories/pet-1/extra.png"]);
assert.equal(blocks[0].kind, "heading");
assert.equal(blocks[0].level, 2);
assert.equal(blocks[1].kind, "paragraph");
assert.ok(blocks[1].tokens.some((t) => t.kind === "bold" && t.text === "蛋黄"));
assert.ok(blocks[1].tokens.some((t) => t.kind === "code" && t.text === "hello"));
assert.ok(blocks[1].tokens.some((t) => t.kind === "italic" && t.text === "微风"));
assert.equal(blocks[2].kind, "quote");
assert.equal(blocks[2].lines.length, 2);
assert.equal(blocks[3].kind, "list");
assert.equal(blocks[3].items.length, 2);
assert.equal(blocks[4].kind, "image");
assert.equal(blocks[4].assetPath, "stories/pet-1/park.png");
assert.ok(usedAssets.has("stories/pet-1/park.png"));
assert.ok(!usedAssets.has("stories/pet-1/extra.png"));
assert.ok(blocks.some((b) => b.kind === "image" && b.filename === "missing.jpg" && b.assetPath === null));

// 2. XSS 载荷保持纯文本 token，不生成可执行 HTML
const xss = parseInlineMarkdown('<script>alert("xss")</script> **安全**');
assert.equal(xss[0].kind, "text");
assert.equal(xss[0].text, '<script>alert("xss")</script> ');
assert.equal(xss[1].kind, "bold");
assert.equal(xss[1].text, "安全");

// 3. 空内容边界
const empty = parseStoryMarkdown("   \n\r\n  ", []);
assert.equal(empty.blocks.length, 0);
assert.equal(empty.usedAssets.size, 0);

console.log("故事 Markdown AST 渲染、内联图片关联与 XSS 隔离测试全部通过。");
