<INSTRUCTIONS>
项目中所有手写文本和源码文件必须使用 UTF-8（无 BOM）保存，禁止 ANSI、GBK、UTF-8 with BOM，避免中文乱码。

当前目录是蛋黄桌宠产品化工程根目录。所有归档、Vue/Tauri 产品代码、产品文档、QA 输出和打包产物优先放在这里：

- `archives/`：只读原型归档，不提交到代码仓库。
- `src-prototype/`：Python/Tk 历史原型，只读参考。
- `src-tauri-vue/`：当前 Vue 3 / Tauri 2 产品主线（用户于 2026-10-22 明确确认）。
- `docs/product/`：PRD、路线图、架构、UI、隐私、审计和执行追踪。
- `assets/`：产品化资产包，不直接混入运行期个人数据。
- `data-dev/`：本机开发数据，不进入公开包。
- `packages/`：安装包、导出包、构建产物，不提交到代码仓库。
- `qa/`：截图、contact sheet、动作验收记录。

安全规则：

- API Key、Token、DPAPI 加密内容、聊天、待办、提醒历史、陪伴状态、本机路径和日志不得进入公开包。
- 用户源图、纪念宠物照片和故事默认视为隐私资产；公开分享、上传生成或删除前必须二次确认。
- C 盘历史运行实例已同步到 `data-dev/current-runtime/danhuang/`；后续新增功能、UI 优化和试运行优先只在 E 盘本产品目录处理，不再以 C 盘为开发源。
- 当前产品主线为 Vue/Tauri；Tk 仅作只读参考，WPF 不作为后续同步目标。
- 所有运行验证使用 E 盘隔离目录并明确设置 `DANHUANG_RUNTIME_DIR`；构建和核心流程验收后生成 Windows 程序及安装包到 `packages/`。不覆盖正式运行实例。
- 本轮保留旧包，不清理历史产物；删除仍须精确核对路径并取得两次独立确认。未完成关键原生与真实 AI 验收的包只标为候选验收包。
</INSTRUCTIONS>
