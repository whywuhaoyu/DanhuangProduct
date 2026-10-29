# DanhuangProduct

蛋黄桌宠产品化工程，当前以 **Vue 3 + Tauri 2** 为主线。用户于 2026-10-22 确认继续完善 Vue 版本；Tk 保留为只读参考。

## 当前状态

- 已有陪伴、聊天、今天、回忆四个主页面，支持多宠物、故事、提醒、设置、备份和桌面多窗口。
- 第九阶段补齐按宠物启用的 AI 记忆提炼、人工候选审核、编辑停用与独立 JSON 导出，以及参考图解除引用和基础动作恢复。
- 桌面界面以用户确认的 v4 Stitch 稿为基准，参考 ToolDesk、StudyDesk 的配色、字体、布局与控件质感；透明桌宠保留独立样式。
- 版本 0.1.1 的验收范围、剩余限制及包摘要见 [第九阶段实现与验收](docs/产品文档/蛋黄-窗边日常-v3/第九阶段/实现范围与验收.md)。构建成功不代表全部功能或人工视觉验收完成。
- 2026-10-23 用户以“按这版开发三个样板”确认 v4 原稿；共享外壳、三种导航、四主题及陪伴、聊天、外观设置三个真实 Vue 样板已接入。设计见 [v4 设计总览](docs/产品文档/蛋黄-桌面统一设计-v4/设计总览.html)，真实界面对照见 [逐页对照](qa/desktop-samples-v4-20261023/逐页对照.html)，验收操作见 [三个样板验收说明](docs/产品文档/蛋黄-桌面统一设计-v4/三个样板验收说明.md)。0.1.2 只作候选验收，三个样板经用户确认后再推广其他页面。

## 开发与运行

生产源码位于 `src-tauri-vue/`，本机运行数据位于 `data-dev/`，验收证据位于 `qa/`，分发产物位于 `packages/`。个人照片、故事、聊天、待办、密钥、日志和完整本机路径不得进入公开包。

开发预览：

```powershell
Set-Location <REPO_ROOT>\src-tauri-vue
npm run dev
```

浏览器预览使用虚构数据，不能替代 Tauri 原生验收。运行 Windows 程序时，明确选择隔离目录：

```powershell
$env:DANHUANG_RUNTIME_DIR = '<REPO_ROOT>\data-dev\qa-desktop-v4-20261023\runtime'
& '<REPO_ROOT>\packages\danhuang-vue-0.1.2-v4-samples-20261023\danhuang-desktop-pet-tauri-vue.exe'
```

该目录只含虚构验收数据。正式运行实例和 Tk 镜像不随本轮开发替换；旧安装包保留。没有执行 Git 暂存、提交或推送。

## 入口文档

- 产品需求：[docs/product/蛋黄桌宠产品需求.md](docs/product/蛋黄桌宠产品需求.md)
- 路线图：[docs/product/产品路线图.md](docs/product/产品路线图.md)
- 目标架构：[docs/product/目标架构.md](docs/product/目标架构.md)
- UI 重构：[docs/product/UI重构规格.md](docs/product/UI重构规格.md)
- 目录治理：[docs/product/目录治理.md](docs/product/目录治理.md)
- Git 分支维护：[docs/product/蛋黄GitHub分支维护方案_20260703.md](docs/product/蛋黄GitHub分支维护方案_20260703.md)
- Vue 版本跨电脑推送：[docs/product/Vue版本跨电脑推送操作文档_20260703.md](docs/product/Vue版本跨电脑推送操作文档_20260703.md)
- 隐私和商业化：[docs/product/隐私和商业化设计.md](docs/product/隐私和商业化设计.md)
- 执行追踪：[docs/product/执行追踪.md](docs/product/执行追踪.md)
