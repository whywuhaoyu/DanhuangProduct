# 参与贡献与开发约定

欢迎为蛋黄桌宠（DanhuangProduct）提交问题反馈、文档改进、界面体验优化或代码 Pull Request。

## 本地开发环境

- Windows 10 / 11（64 位 x64）
- PowerShell 7（`pwsh`）
- Node.js 22+ 与 npm
- Rust MSVC 工具链（`x86_64-pc-windows-msvc`）
- Microsoft Edge WebView2 Runtime

## 构建与自检

提交代码前请在 `src-tauri-vue/` 目录确认以下检查全部通过：

```powershell
Set-Location src-tauri-vue

# 1. 前端类型检查与测试
npm run type-check
npm test

# 2. 前端生产打包
npm run build

# 3. Rust 格式、静态检查与全量单元测试
Set-Location src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
```

开发运行请务必设置隔离运行目录，避免影响本机正式数据：

```powershell
$env:DANHUANG_RUNTIME_DIR = (Resolve-Path ./data-dev/dev-runtime).Path
```

## 代码与文件规范

- 所有手写文本与源码文件必须使用 **UTF-8（无 BOM）** 与 **LF** 换行（`.bat` / `.cmd` / `.ps1` 使用 CRLF）。
- 禁止提交 API Key、个人照片、聊天/手记/提醒记录、本机绝对路径（如 `C:\Users\...`、`E:\...`、`F:\...`）或单文件超过 2 MB 的临时构建/设计过程稿。
- 涉及桌面透明窗口、多屏拖拽、高 DPI、气泡、右键菜单或主面板交互的改动，须在真实 Windows 窗口环境下核对效果，并在 PR 中明确区分静态检查、单测与实机验收层级。
- 产品与版本迭代文档遵循 `docs/` 中文 5 栏目录规范（`产品文档 / 操作指南 / 技术文档 / 开发记录 / 发布打包`）。

## 中文提交说明规范

仓库已内置 `.gitmessage` 模板，建议启用：

```powershell
git config --local commit.template .gitmessage
```

- **格式**：`<type>(<scope>): <一句话说明改动，动词开头，建议 ≤ 36 汉字>`
- **类型**：`feat` | `fix` | `refactor` | `perf` | `ui` | `docs` | `test` | `build` | `ci` | `chore` | `release`
- **作用域**：`pet` | `panel` | `chat` | `reminders` | `stories` | `memory` | `ai` | `pet-maker` | `data` | `appearance` | `lifecycle` | `build` | `repo`
- **示例**：
  - 推荐：`feat(pet-maker): 拆分规划与生图阶段并支持编辑提示词`
  - 推荐：`fix(pet): 使用 Win32 指针物理坐标修正高 DPI 右键菜单定位`
  - 避免：`update: 改了一堆东西和界面优化`
