<div align="center">

<img src="src-tauri-vue/public/brand/danhuang-app.png" alt="蛋黄桌宠品牌图标" width="96" height="96" />

# 蛋黄桌宠 Danhuang

**安静陪伴、本地优先的 Windows 桌面伙伴**

桌面透明桌宠 · 多伙伴切换 · AI 对话与可控记忆 · 日常提醒 · 故事手记 · 宠灵工坊 · 便携分享包

[![CI](https://github.com/whywuhaoyu/DanhuangProduct/actions/workflows/ci.yml/badge.svg)](https://github.com/whywuhaoyu/DanhuangProduct/actions/workflows/ci.yml)
[![Version](https://img.shields.io/badge/version-v0.1.5-536b78?style=flat-square)](https://github.com/whywuhaoyu/DanhuangProduct/releases)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-3565d8?style=flat-square)](https://github.com/whywuhaoyu/DanhuangProduct/releases)
[![License](https://img.shields.io/badge/license-GPL--3.0--only-5d6b4e?style=flat-square)](LICENSE)

[软件简介](#1-软件简介) · [适用人群](#2-适用人群) · [安装启动](#3-安装启动) · [核心功能](#4-核心功能) · [配置说明](#5-配置说明) · [数据与隐私](#6-数据与隐私) · [常见问题](#7-常见问题) · [更新记录](CHANGELOG.md)

<br />
<img src="docs/assets/settings-preview.png" alt="蛋黄桌宠设置中心（清透工作台主题）" width="760" />
<br />
<sub>实机设置中心预览：清透工作台主题 · 支持晨光纸页 / 窗边绿意 / 夜间陪伴与顶 / 左 / 底导航布局</sub>

</div>

---

## 1. 软件简介

**蛋黄桌宠（Danhuang）** 是基于 **Vue 3 + Tauri 2 + Rust** 打造的 Windows 桌面伙伴软件。程序内置成品桌宠「小蛋黄」，无需注册账号或配置模型即可离线陪伴；也支持按需接入本机 Ollama 或自有大模型 API，提供角色化对话、人工审核长期记忆、自然语言日程提醒与自定义桌宠素材制作。所有数据默认保存在用户本机，API Key 写入 Windows 凭据管理器，零后台遥测。

## 2. 适用人群

- 希望在办公或学习时拥有安静、低打扰桌面陪伴与轻量提醒的 Windows 用户；
- 希望接入本机 Ollama 或自有大模型，且坚持每条记忆可控、数据留在本地的隐私敏感用户；
- 希望导入像素动作条，或借助 ComfyUI / 云端图像模型制作专属桌面伙伴的创作者。

## 3. 安装启动

- **运行环境**：Windows 10 / 11（64 位 x64）与 Microsoft Edge WebView2 Runtime。
- **获取与启动**：前往 [Releases](https://github.com/whywuhaoyu/DanhuangProduct/releases) 下载安装程序（NSIS）或便携 ZIP（建议核对 `SHA256SUMS.txt`）；便携包须完整解压后运行。首次打开可点击「先用成品桌宠」立即体验内置小蛋黄。
- **常用交互**：左键拖动（跨屏 / 惯性）｜单击互动｜双击开启聊天｜右键唤出快捷菜单｜`Ctrl + 滚轮` 缩放｜系统托盘唤起主面板或安全退出。

## 4. 核心功能

- **多伙伴透明桌宠**：多宠物切换、自动巡游、追蝴蝶、多屏沿边、多种气泡造型与陪伴等级成长。
- **对话与可控 AI 记忆**：离线可用本地陪伴；接入模型后支持流式角色化聊天与按宠启用的 AI 记忆整理（候选经人工勾选后才生效，支持新增、编辑、停用、删除与导出）。
- **今天与日程提醒**：多优先级与日/周/月/年重复规则，支持自然语言快速建立、独立到期提醒窗与稍后提醒（重复事项仅完成当期并自动推进至下期）。
- **回忆与故事手记**：按日期与关键词回顾聊天历史；支持图文 Markdown 手记与独立写作背景，可提炼为宠物摘要与角色边界。
- **宠灵工坊与便携分享**：统一工作台支持主形象与 192×208 动作条导入、智能抠图去溢色与洋葱皮质检，可选对接本机 ComfyUI 或云端图像生成；支持导出已剔除隐私数据的 Windows 便携分享包。
- **外观与布局定制**：清透 / 晨光 / 绿意 / 夜间 4 套主题、顶/左/底导航切换、内置开源思源黑体与 Windows 系统字体双选、极简聊天窗与设置目录排序。

## 5. 配置说明

- **AI 对话（可选）**：打开 **设置 → AI 与模型 → 文字模型**，填入本机 Ollama（`http://127.0.0.1:11434`）或兼容服务地址与模型并测试连接，在顶部开启「允许 AI 对话」即可使用。
- **图像生成（可选）**：在 **设置 → AI 与模型 → 图像生成** 连接已启动的本机 ComfyUI（支持自定义 Workflow JSON，程序不内置模型权重），或配置兼容的云端图像服务（OpenAI-Compatible / Gemini / 魔搭）访问令牌与模型。
- **当前能力边界**：本机生成连续动作的效果依赖所选模型权重与人工复核；部分多屏混合 DPI、全屏游戏覆盖与 macOS 适配仍在持续完善中。

## 6. 数据与隐私

- 宠物资料、聊天记录、手记与提醒均保存在 Windows 本机应用数据目录（开发与测试可通过环境变量 `DANHUANG_RUNTIME_DIR` 指定隔离目录）。
- API Key 仅写入 Windows 凭据管理器（keyring / DPAPI），绝不进入配置文件、日志、个人备份或便携分享包。
- **设置 → 数据与安全** 提供个人 ZIP 备份预览恢复、安全配置导入与记录导出；敏感与破坏性操作均需显式确认。

## 7. 常见问题

- **不配置 AI 能正常使用吗？** 可以，桌宠陪伴、巡游互动、提醒、手记与手动导入素材均完全离线可用。
- **退出时提示还有未完成操作怎么办？** 软件会保护未保存的提醒或资料草稿，保存或放弃对应草稿后即可正常退出。
- **导出便携分享包会泄露聊天或密钥吗？** 不会，分享包默认排除聊天、手记、参考照、人设、提醒、密钥与日志，并在导出前提供清单复核。

## 8. 卸载与升级

- **升级**：建议先在「设置 → 数据与安全」导出个人 ZIP 备份，通过系统托盘完全退出旧版后再覆盖安装。
- **卸载**：可通过 Windows「设置 → 应用」卸载安装版，或直接删除便携包目录；如需彻底清除本机数据，请手动移除应用数据目录并在 Windows 凭据管理器中删除相关条目。

## 9. 更多文档与开发参与

- [开发者本地运行与目录说明](src-tauri-vue/README.md) · [参与贡献](CONTRIBUTING.md) · [安全与隐私策略](SECURITY.md) · [更新记录](CHANGELOG.md)
- [字体与第三方署名](src-tauri-vue/public/fonts/THIRD_PARTY_FONTS.md) · [产品需求](docs/product/蛋黄桌宠产品需求.md) · [目标架构](docs/product/目标架构.md) · [许可证 (GPL-3.0-only)](LICENSE)
