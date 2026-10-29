# 蛋黄桌宠 Vue/Tauri 产品主线

更新日期：2026-10-26。当前源码版本为 **0.1.4**，本轮仍按候选验收管理，不代表已经正式安装或发布。Vue 3 / Tauri 2 是当前开发主线；`src-prototype/` 中的 Tk 版本只作行为与数据参考。

## 当前能力与界面

主面板提供陪伴、聊天、今天、回忆，以及宠物与素材、故事、设置和个人备份。Rust 负责本地数据读写和原生窗口能力；聊天、待办、记忆等按实际页面需要返回，凭据不会作为普通页面数据返回。

界面沿用现有 v4 配色、字体和控件规范。本轮参考 StudyDesk 的紧凑分组与表单行，将通用、桌宠行为、桌面巡游、智能对话、隐私与数据五类设置统一为局部滚动和固定保存栏；外观样板保留原有内容参数，智能对话保留独立的配置、测试和失败反馈。进入设置时隐藏最外层左主导航，保留设置分类；窄窗通过分类下拉切换。

行为页补齐 Tk 的安静、日常、活跃三种节奏预设，只调整动作速度、拖动反馈、惯性和说话间隔四项草稿，保存后生效。巡游采用“当前显示器限制 > 跨屏选择 > 主屏”的目标选择顺序，并修正主屏沿四边、范围变更和关闭时取消当前巡游的行为。已有 `0.8` 秒互动后静默值保留小数精度。自发 AI 话术、默认导出/上传/图片目录仍在后续范围。

## 窗口与运行数据

- `panel`：四个主入口、宠物管理与设置。
- `pet`：透明桌宠；`chat`、`reminder`：独立普通窗口。
- `speech`、`quick-menu`、`butterfly`：气泡、快捷菜单与动作辅助窗口。

运行验证必须显式选择 E 盘隔离目录，不覆盖正式实例。例如在本目录执行：

```powershell
$env:DANHUANG_RUNTIME_DIR = '<REPO_ROOT>\data-dev\qa-tk-settings-20261026\runtime'
npm run tauri dev
```

浏览器预览使用虚构数据，不能替代磁盘持久化、原生窗口或外部 AI 验收。个人图片、聊天、提醒、凭据、本机路径和日志不进入公开包。历史包和 Tk 原型保留。

## 使用与核对

- [设置操作与样板验收说明](../docs/产品文档/蛋黄-桌面统一设计-v4/三个样板验收说明.md)
- [Tk 功能对照与历史快照](../docs/产品文档/蛋黄-界面重设计-v2/Tk功能对照.md)
- [浏览器设置检查](../qa/tk-parity-settings-20261026/browser-settings-report.json)：48 个布局组合、13 项交互通过。
- [巡游纯策略检查](../qa/tk-parity-settings-20261026/roam-policy-report.json)：32 个策略组合、3840 个路径用例通过；不等于多屏原生运动验收。
- [隔离原生设置检查](../qa/tk-parity-settings-20261026/native-settings-report.json)：24 个布局组合、16 项交互通过；对应程序身份见报告。

本页统计来自主任务已生成的报告，不是文档编辑期间另行运行。最终候选主屏巡游4项及重启持久化已通过；用户整体视觉、物理中文输入法、多显示器和外部真实 AI 未据此确认，字体公开分发许可仍待核实。

<details>
<summary>初始 Spike 说明（历史快照，以下边界已由当前能力更新）</summary>

# 蛋黄桌宠 Tauri + Vue3 Spike

这是蛋黄桌宠前端化产品版的第一阶段 Spike，使用官方 Tauri 2 + Vue3 + TypeScript 模板生成，并替换为双窗口结构。

## 窗口

- `main`：控制面板窗口，承载首页、形象、动作、对话、提醒、安全和技术路线原型。
- `pet`：透明无边框桌宠窗口，默认置顶、跳过任务栏，可拖动和隐藏。

## 数据边界

Rust 命令只读 `data-dev/current-runtime/danhuang/` 中的 manifest/settings 摘要和白名单图片资源，不向前端返回 Key、Token、聊天、待办、提醒历史、本机路径或日志。

## 开发命令

```powershell
cd <REPO_ROOT>\src-tauri-vue
npm install
npm run type-check
npm run build
npm run tauri dev
```

## 当前边界

第一版不重做动作素材，继续复用当前 spritesheet/atlas。Live2D、Lottie、WebGL 和粒子 renderer 只在 UI 和文档中预留，不进入本轮实现。

</details>

<!-- global-input-controls-20261026:start -->
## 全局控件修订（0.1.4）

全局普通窗口的输入、组合、搜索、日期、数值和颜色控件共用forms-v4.css；透明桌宠与无边框正文编辑区保持原设计。最终控件检查为120浏览器/60原生，详见[验收汇总](../qa/input-controls-v4-20261026/global-validation-summary.json)。候选包位于packages/danhuang-vue-0.1.4-global-controls-20261026，未正式安装或发布。
<!-- global-input-controls-20261026:end -->
