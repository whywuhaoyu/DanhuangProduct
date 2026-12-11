# 蛋黄桌宠 · 开发者速查（Vue 3 + Tauri 2）

本目录为蛋黄桌宠（DanhuangProduct）的当前桌面产品主线源码。用户使用手册请见仓库根目录 [README.md](../README.md)。

## 目录结构

- `src/`：Vue 3 + TypeScript 前端界面（桌宠透明窗、主面板、聊天窗、独立提醒窗、气泡与快捷菜单）。
- `src-tauri/`：Tauri 2 + Rust 桌面壳、Windows 托盘/窗口/多屏交互、本地持久化、凭据存储、AI 与素材工坊后端命令。
- `public/fonts/`：SIL OFL 1.1 开源字体子集与署名文本（见 [THIRD_PARTY_FONTS.md](public/fonts/THIRD_PARTY_FONTS.md)）。
- `starter-assets/`：内置成品桌宠「小蛋黄」离线素材包。
- `scripts/`：构建入口与仓库卫生检查脚本。
- `tests/`：前端单元测试。

## 环境要求

- Windows 10 / 11（x64）与 Microsoft Edge WebView2 Runtime
- Node.js 22+ 与 npm
- Rust MSVC 工具链（`x86_64-pc-windows-msvc`）

## 常用开发与验证命令

所有开发与运行调试均应设置隔离运行目录，避免写入正式运行数据：

```powershell
Set-Location src-tauri-vue
npm ci

# 1. 前端类型检查、单测与生产构建
npm run type-check
npm test
npm run build

# 2. 仓库卫生门禁（UTF-8 无 BOM / 零本机路径 / 单文件 <= 2MB）
npm run check:hygiene

# 3. Rust 静态检查与全量单元测试（写入系统临时目录并自动清理）
Set-Location src-tauri
cargo clippy --all-targets -- -D warnings
cargo test --locked

# 4. 启动隔离目录本地调试窗口
Set-Location ..
$env:DANHUANG_RUNTIME_DIR = (Resolve-Path ../data-dev/dev-runtime -ErrorAction SilentlyContinue) ?? (Join-Path (Resolve-Path ..) "data-dev/dev-runtime")
npm run tauri -- dev
```

## 自定义构建驱动（可选）

`scripts/personal-build.cjs` 默认直接调用标准 `vite` / `cargo` / `tauri`；如本机需要自定义构建包装器，可通过环境变量 `DANHUANG_BUILD_DRIVER` 指定驱动脚本路径，无需修改仓库代码。

## 相关文档

- [参与贡献与提交规范](../CONTRIBUTING.md)
- [安全与隐私策略](../SECURITY.md)
- [全量重构开发记录](../docs/开发记录/Tauri-Vue桌宠全量重构-开发记录.md)
