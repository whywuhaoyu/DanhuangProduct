import { execFileSync } from "node:child_process";
import { readFileSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, "..", "..");

const MAX_FILE_BYTES = 2 * 1024 * 1024;
const TEXT_EXTENSIONS = new Set([
  ".ts", ".tsx", ".js", ".mjs", ".cjs", ".vue", ".css", ".html", ".json",
  ".rs", ".toml", ".md", ".yml", ".yaml", ".txt", ".svg", ".ps1", ".bat", ".cmd",
  ".gitattributes", ".gitignore", ".editorconfig", ".gitmessage",
]);
const HARDCODED_PATH_RE = /([A-Za-z]:(?:\\|\/){1,2}(?:ProgrammingAlgorithm|Users|10_AI|Software|我的工作资料))/;
const SELF_ALLOWLIST = new Set([
  "src-tauri-vue/scripts/repo-hygiene-check.mjs",
  "CONTRIBUTING.md",
]);

function getTrackedFiles() {
  const output = execFileSync("git", ["-C", repoRoot, "ls-files", "-z"], { encoding: "buffer" });
  return output.toString("utf8").split("\0").filter(Boolean);
}

const files = getTrackedFiles();
const errors = [];

for (const rel of files) {
  const full = path.join(repoRoot, rel);
  let st;
  try {
    st = statSync(full);
  } catch {
    continue;
  }
  if (!st.isFile()) continue;

  if (st.size > MAX_FILE_BYTES) {
    errors.push(`[SIZE > 2MB] ${rel} (${(st.size / (1024 * 1024)).toFixed(2)} MB)`);
  }

  const ext = path.extname(rel).toLowerCase();
  const base = path.basename(rel).toLowerCase();
  if (ext === ".woff2") {
    const header = readFileSync(full).subarray(0, 4).toString("ascii");
    if (header !== "wOF2") {
      errors.push(`[INVALID WOFF2] ${rel} (magic=${JSON.stringify(header)})`);
    }
    continue;
  }
  if (!TEXT_EXTENSIONS.has(ext) && !TEXT_EXTENSIONS.has(base)) continue;

  const buf = readFileSync(full);
  if (buf.length >= 3 && buf[0] === 0xef && buf[1] === 0xbb && buf[2] === 0xbf) {
    errors.push(`[UTF-8 BOM] ${rel}`);
  }

  if (SELF_ALLOWLIST.has(rel)) continue;
  const text = buf.toString("utf8");
  const lines = text.split(/\r?\n/);
  for (let i = 0; i < lines.length; i += 1) {
    const match = lines[i].match(HARDCODED_PATH_RE);
    if (match) {
      errors.push(`[LOCAL PATH] ${rel}:${i + 1} -> ${match[1]}`);
      break;
    }
  }
}

if (errors.length > 0) {
  console.error(`Repository hygiene check FAILED (${errors.length} issue(s)):`);
  for (const err of errors) {
    console.error(`  - ${err}`);
  }
  process.exit(1);
}

console.log(`Repository hygiene check PASSED (${files.length} tracked files checked).`);
