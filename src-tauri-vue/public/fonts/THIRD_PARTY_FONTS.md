# 蛋黄桌宠（Danhuang）第三方字体与署名说明

本应用同时提供**内置 SIL OFL 开源离线字体子集**与**纯 Windows 系统字体栈**两种方案，可在「设置 → 外观与布局 → 界面字体」中随时切换，所有页面均无需联网加载外部字体。

## 内置开源字体清单

| 字体文件 | 字体名称与版本 | 版权与许可证 | 完整条款 |
| --- | --- | --- | --- |
| `NotoSansSC-Regular.woff2`、`NotoSansSC-Bold.woff2` | Noto Sans SC（v2.04，400/700 静态子集，覆盖 ASCII、中文标点、GB2312 一级 3755 常用简体汉字及界面全量用字） | Copyright © 2014–2021 Adobe（保留字名 `Source`，本衍生子集不使用保留字名）；SIL Open Font License 1.1 | [NOTO-SANS-SC-OFL.txt](NOTO-SANS-SC-OFL.txt) |
| `Montserrat-Regular.otf`、`Montserrat-Bold.otf` | Montserrat（Regular / Bold） | Copyright 2011–2016 The Montserrat Project Authors；SIL Open Font License 1.1 | [MONTSERRAT-OFL.txt](MONTSERRAT-OFL.txt) |

## 系统字体栈方案

- **Windows 系统字体（`system`）**：优先使用 `"Segoe UI Variable", "Segoe UI", "Microsoft YaHei UI", "Microsoft YaHei", sans-serif`，零额外字体加载开销。
- **内置开源字体（`default` / `noto_sans`）**：优先使用 `Montserrat, "Noto Sans SC", "Microsoft YaHei UI", "Microsoft YaHei", sans-serif`，未命中子集的生僻字自动平滑回退至系统字体。
- **衬线字体（`serif`）**：优先使用 `"Songti SC", "SimSun", Georgia, serif`。

## 变更说明

- 已移除早期体积约 18.00 MiB 且缺少完整随附许可文本的 `Alibaba-PuHuiTi-*.ttf`，替换为 SIL OFL 1.1 开源子集化真 WOFF2 `NotoSansSC-*.woff2`（单文件约 0.7 MB）并与 Windows 系统字体栈并行集成。
