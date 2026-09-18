# Tauri-Vue桌宠全量重构 开发记录

<!-- workflow:module-2026-09-16-全页面设计落地:start -->
## 2026-09-16 全页面设计落地

- 项目属性：个人项目
- 技术线：Vue、Tauri、Windows桌面
- Code Review：Approved
- 用户验证：PendingUserValidation

### 需求与边界
用户2026-09-16明确继续开发优化，承接全页面重设计方案。任务身份仍为TauriVue付费体验全量修复；本入口沿用既有单份开发记录名称，不重命名续接任务。

### 本次实现
将全页面设计接入实际应用，统一选择、颜色、数值和滑杆控件，调整14个内容页与独立窗口布局，保留原宠物和业务接口

- 修改类：AppSelect、ChatExperience、ColorField、NumberField、PanelApp、SettingsPage
- 修改文件：src-tauri-vue/src/api/runtime.ts、src-tauri-vue/src/apps/PanelApp.vue、src-tauri-vue/src/components/AppSelect.vue、src-tauri-vue/src/components/ColorField.vue、src-tauri-vue/src/components/NumberField.vue、src-tauri-vue/src/features/chat/ChatExperience.vue、src-tauri-vue/src/features/panel/ActionsPage.vue、src-tauri-vue/src/features/panel/AiPage.vue、src-tauri-vue/src/features/panel/HomePage.vue、src-tauri-vue/src/features/panel/IdentityPage.vue、src-tauri-vue/src/features/panel/OperationsPage.vue、src-tauri-vue/src/features/panel/PetSetupWizard.vue、src-tauri-vue/src/features/panel/SettingsPage.vue、src-tauri-vue/src/features/panel/StoriesPage.vue、src-tauri-vue/src/features/reminders/ReminderManager.vue、src-tauri-vue/src/main.ts、src-tauri-vue/src/styles.css、src-tauri-vue/src/workbench.css
- 兼容边界：未涉及场景保持原逻辑

### 接口与数据
无公开HTTP API及Tauri命令契约变化。

### 审查结论
独立审查Approved；三项P2（弹窗失败反馈、数值重复越界DOM、选择器可访问名称）全部修复并浏览器复验。workflow-review静态门禁仍为false：范围规则统计33个历史改动文件7864行并套用维护阈值，implementation规则要求main.ts/runtime.ts目的注释；未把独立审查通过等同于工具门禁全绿。

### 打包、部署与回滚
npm build含vue-tsc成功，最终tauri build生成exe/MSI/NSIS。浏览器14页920x640和620x520无横向溢出；四主题切换和3独立窗口检查完成；选择器Enter/Escape/Tab、颜色、数值及故障注入通过。真实exe启动PID25728，胖久及5只宠物保留，14页导航、日期/选择器、外观原值保存回读、独立聊天/提醒窗口验收完成。运行验证DPR=1。未重跑Rust专项检查（本轮无Rust改动），未做125/150%跨DPI、完整备份失败、安装版首次运行和完整安装包隐私扫描；不宣称可公开发布。源码基线qa/tauri-vue-20260916/source-before可用于本轮差异审查，未执行Git写入。

### 待用户验证
按最终回复中的人工验收清单执行。
<!-- workflow:module-2026-09-16-全页面设计落地:end -->

## 2026-09-08 续接修复与全页面设计 v1

- 文档状态：本轮修复已静态审查；日期控件已原生更新，全页面设计待评审与实施。
- 目标线别：Vue/Tauri 线，范围为 `src-tauri-vue`。
- 输入来源：当前任务的宠物加载、原形象、透明窗口遮挡、原生日期控件和全页面重设计反馈；已读取“vue桌宠功能重构”及原暂停记录。
- 本次目标：恢复真实宠物及可点击范围，完善已发现的状态问题；日期入口有明确设计，同时梳理全页面方案。

### 本次改动与完善点

| 模块 | 实际涉及文件（相对 `src-tauri-vue`） | 关键改动 |
| --- | --- | --- |
| 首次运行 | `src-tauri/src/runtime.rs`、`src-tauri/src/features.rs`、`src/apps/PanelApp.vue`、`src/apps/PetWindow.vue` | 无运行数据时初始化空环境；未创建宠物时面板引导创建，隐藏空宠物窗口；不把空状态当作素材加载失败 |
| 桌宠与状态刷新 | `src/apps/PetWindow.vue`、`src/components/SpritePlayer.vue`、`src/features/panel/SettingsPage.vue` | 设置刷新只重启受影响计时器，拖动取消待触发单击；同路径素材更新失效缓存；刷新仅更新未编辑设置字段 |
| 提醒与对话 | `src-tauri/src/features.rs`、`src-tauri/src/commands.rs`、`src-tauri/src/lib.rs`、`src/api/runtime.ts`、`src/apps/ReminderWindow.vue`、`src/features/chat/ChatExperience.vue` | 重复完成保持幂等；到期队列刷新、窗口关闭延后失败可见；隔离旧宠物聊天响应，中文输入法确认不误发送 |
| 备份兼容 | `src-tauri/src/content.rs` | 收紧备份JSON结构校验，兼容旧默认宠物文件位置和已有素材目录；保持受控文件访问 |
| 透明命中区 | `src-tauri/Cargo.toml`、`src-tauri/src/models.rs`、`src-tauri/src/windows.rs`、`src-tauri/src/commands.rs`、`src-tauri/src/lib.rs`、`src/api/runtime.ts`、`src/apps/PetWindow.vue` | Windows原生窗口区域按宠物和可见气泡分别裁剪，随布局和DPI变化更新；避免透明空白阻挡控制面板 |
| 日期控件 | 新增 `src/components/DateTimePicker.vue`，修改 `src/features/reminders/ReminderManager.vue` | 新建和编辑共用自绘中文月历、快捷日期、24小时输入；确认/取消/清除草稿隔离；兼容旧空格/斜杠日期、首尾空白；嵌套Escape和矮窗滚动 |
| 全页面方案 | `docs/产品文档/蛋黄-全页面重设计-产品方案-v1.md`、同目录交互预览HTML（仓库根目录下） | 覆盖六导航、宠物与设置全部子页、创建流程及独立窗口；统一字号、布局、表单、弹层、反馈和四主题方向 |

原始五只宠物及素材均保留，当前为胖久。曾用于隔离新建流程验收的几何形象属于QA数据，已关闭其桌面实例并恢复原运行数据；不应把QA形象当作用户宠物或设计产物展示。

### 验证与未验证

- 静态：前后端独立审查已进行；日期控件发现的旧日期格式P2已修复并复核关闭。工作流聚合静态门禁受历史整树差异和注释规则影响仍为失败，不能写成全局门禁通过。
- 构建：日期控件最终版本 `npm --prefix src-tauri-vue run build` 通过，含 `vue-tsc --noEmit`。命中区修改后的 Rust 格式、严格Clippy及Tauri构建已通过；它们早于日期控件加入。
- 原生：空首次运行、隔离创建五动作导入与激活、恢复原宠物已验证；175% DPI下原生区域探测确认透明空白不命中、宠物中心命中，实际鼠标可切换“对话”“提醒”。证据：`qa/tauri-vue-20260908/hit-region-physical-result.json`。
- 日期浏览器交互：确认、取消保留原值、清除确认、非法时间拦截、编辑外层弹窗保留、420×360可达通过。源函数检查覆盖ISO/空格/斜杠/首尾空白及闰年无效日期。证据：`date-picker-browser-results.json`、`date-picker-compatibility-results.json`和两张日期截图。
- 设计预览：六主导航和全部子页逐页检查，14个实际内容页在920×640均无横向溢出；提醒/对话的内容、空态和错误态，三个独立窗口，嵌套日历，五步创建均可操作且无脚本异常。已补齐顶栏刷新/四主题入口及无到期时的独立提醒快速管理。提高浅色次要文字对比度，其在内容白、页面底色和浅分组底色上为4.81～5.43。证据：`design-preview-results.json`、`design-preview-interactions.json`、`design-preview-small-results.json`及`design-*.png`；不代表真实业务已接入。
- 原生日期：最初退出命令被自动审批拒绝，用户随后明确回复“允许重启当前蛋黄”。日期控件加入后的Tauri构建与两种安装包生成通过，按原E盘数据重启成功；真实WebView中日期浮层完整可见、Escape关闭、系统日期输入数量为0，胖久正常加载且保留五只宠物。证据：`date-picker-native-results.json`、`date-picker-native.png`。未在个人数据上创建/保存验收提醒。
- 未完成：全页面方案对应的应用代码落地；全部主题、125%/150% DPI、多屏拖动、托盘、提醒关闭失败路径、完整备份恢复失败场景及安装包隐私扫描。不能宣称付费体验全量验收完成。
- 没有新增自动化测试文件，没有Git写入，没有清理历史或QA数据。

### 风险与续接

- 本轮完整修复及设计方案须在同一任务续接文档原位记录；保护历史脏状态及来源未确认的根目录 `src/`。
- 备份恢复仍是逐文件原子替换，不是整个备份的全局事务。
- 最新设计只用于评审，所有预览操作仅更新示例态，不连接个人数据。
- 全页面改造不得给透明宠物套用普通面板背景，也不得重置当前形象、窗口位置或已保存设置。
- 用户先要求当前小点结束后暂停，随后要求全页面重设计；本轮先完成全页方案和可查看预览，后续实施深度等待用户选择。

可复用经验：先用真实窗口和截图确认问题；原生命中区验证需使用对应DPI上下文；设计覆盖应列出全部页面和共享控件；数据兼容、浏览器验证、原生验证分别记录。

提交描述建议：修复桌宠透明区域遮挡和提醒日期选择，补全全页面重设计方案。

<!-- workflow:module-控制面板视觉与提醒体验:start -->
## 控制面板视觉与提醒体验

- 项目属性：个人项目
- 技术线：Vue、Tauri、桌面端
- Code Review：Approved
- 用户验证：PendingUserValidation

### 需求与边界
页面应简约、优雅、中文清晰，提醒页在小窗口可滚动且不拥挤；保留现有功能。

### 本次实现
重构控制面板的文字、导航、控件和提醒体验，减少后台式边框与卡片堆叠；保持已有提醒操作和运行时接口不变。

- 修改类：PanelApp、ReminderManager、styles
- 修改文件：src-tauri-vue/src/apps/PanelApp.vue、src-tauri-vue/src/features/reminders/ReminderManager.vue、src-tauri-vue/src/styles.css
- 兼容边界：仅调整 Vue 控制面板展示结构与样式；提醒创建、编辑、完成、置顶、稍后提醒、软删除及运行时 API 保持原逻辑。

### 接口与数据
本模块无新增或变更运行时接口。

### 审查结论
静态审查未发现本轮改动造成的数据语义变化或交互阻断。工作流静态门禁受既有 12 个修改文件、4770 行历史变更及 42 个未跟踪文件影响而未通过，不代表本轮三个文件存在格式或逻辑错误。

### 打包、部署与回滚
遵循用户自验约束，本轮未执行 type-check、构建、启动、截图、打包或 Git 写操作。

### 待用户验证
按最终回复中的人工验收清单执行。
<!-- workflow:module-控制面板视觉与提醒体验:end -->

<!-- workflow:module-桌宠互动语义与拖动稳定性:start -->
## 桌宠互动语义与拖动稳定性

- 项目属性：个人项目
- 技术线：Vue、Tauri、桌面端
- Code Review：Approved
- 用户验证：PendingUserValidation

### 需求与边界
继续审查并优化 Vue 桌宠互动，重点解决拖动、跑动和日常互动体验，并迁移 Tk 已有设置语义。

### 本次实现
修复桌宠拖动结束状态，并按 Tk 的实际语义恢复互动后静默设置：双击即时回应，自动搭话在静默期后恢复。

- 修改类：PetWindow、RuntimeStore、SettingsPage
- 修改文件：src-tauri-vue/src-tauri/src/runtime.rs、src-tauri-vue/src/api/runtime.ts、src-tauri-vue/src/apps/PetWindow.vue、src-tauri-vue/src/features/panel/SettingsPage.vue
- 兼容边界：不修改运行镜像数据格式、Tauri 命令名称或桌宠动作资源；仅调整前端互动时序与设置范围。

### 接口与数据
本模块无新增或变更命令接口。

### 审查结论
前端构建、类型检查、Rust 格式、Clippy 严格模式和 cargo check 均通过。实施策略门禁将 TypeScript 文件误按 JavaDoc 规则检查而失败，未发现本轮逻辑或格式阻断问题。

### 打包、部署与回滚
本轮未启动窗口、未打包或发布；保留 .playwright-cli 本机截图目录且未纳入提交。

### 待用户验证
按最终回复中的人工验收清单执行。
<!-- workflow:module-桌宠互动语义与拖动稳定性:end -->

<!-- workflow:module-桌宠可见范围保护:start -->
## 桌宠可见范围保护

- 项目属性：个人项目
- 技术线：Vue、Tauri、桌面端
- Code Review：Approved
- 用户验证：PendingUserValidation

### 需求与边界
继续审查并优化 Vue 桌宠互动，重点解决拖动、跑动和日常互动体验。

### 本次实现
将限制在屏幕可见范围接入桌宠拖动后的真实位置保存，避免宠物落在显示器外。

- 修改类：PetWindow
- 修改文件：src-tauri-vue/src/apps/PetWindow.vue
- 兼容边界：不改动巡游策略、窗口命令和运行镜像数据格式；仅在拖动结束的保存位置前执行边界收敛。

### 接口与数据
本模块无新增或变更命令接口。

### 审查结论
前端生产构建和类型检查通过；最小范围静态门禁通过。审查未发现关闭开关、无显示器信息或小尺寸显示器下的阻断问题。

### 打包、部署与回滚
本轮未启动窗口、未打包或发布；保留 .playwright-cli 本机截图目录且未纳入提交。

### 待用户验证
按最终回复中的人工验收清单执行。
<!-- workflow:module-桌宠可见范围保护:end -->

<!-- workflow:module-2026-09-16-桌宠窗口与气泡贴合修复:start -->
## 2026-09-16 桌宠窗口与气泡贴合修复

- 项目属性：个人项目
- 技术线：Vue、Tauri、Windows桌面
- Code Review：Approved
- 用户验证：PendingUserValidation

### 需求与边界
承接当前Vue/Tauri任务，修复桌宠隐藏及大透明范围、气泡远离宠物、提醒小窗拥挤，继续迁移Tk已有功能并从付费用户角度审查。当前更换宠物以实时选择为准，不强制恢复胖久；Tk代码只读。

### 本次实现
修复桌宠窗口范围和气泡距离，完善提醒布局及数据保护

- 修改类：commands、content、features、PanelApp、PetSetupWizard、PetWindow、SpeechWindow、SpritePlayer、windows
- 修改文件：src-tauri-vue/src-tauri/capabilities/default.json、src-tauri-vue/src-tauri/src/commands.rs、src-tauri-vue/src-tauri/src/content.rs、src-tauri-vue/src-tauri/src/features.rs、src-tauri-vue/src-tauri/src/lib.rs、src-tauri-vue/src-tauri/src/windows.rs、src-tauri-vue/src-tauri/tauri.conf.json、src-tauri-vue/src/api/runtime.ts、src-tauri-vue/src/App.vue、src-tauri-vue/src/apps/PanelApp.vue、src-tauri-vue/src/apps/PetWindow.vue、src-tauri-vue/src/apps/SpeechWindow.vue、src-tauri-vue/src/components/SpritePlayer.vue、src-tauri-vue/src/features/panel/HomePage.vue、src-tauri-vue/src/features/panel/IdentityPage.vue、src-tauri-vue/src/features/panel/PetSetupWizard.vue、src-tauri-vue/src/features/panel/SettingsPage.vue、src-tauri-vue/src/styles.css
- 兼容边界：未涉及场景保持原逻辑

### 接口与数据
新增内部Tauri show_pet_speech/place_speech_bubble及speech辅助窗；素材导入命令参数不变，改异步选择与锁内写入；无公开HTTP API变化。

### 审查结论
主审本轮代码Approved，独立审查ApprovedWithRisks（仅代码审查允许交接，不等于原生素材导入或付费发布通过）。独立审查ApprovedWithRisks；完整动作覆盖、素材管理步骤和DPI开关阻断项已修；文件选择移出主线程及写锁已复核。workflow-review仍false：全仓33个历史脏文件8283行超维护阈值，runtime.ts目的注释规则未满足，不能称门禁全绿。

### 打包、部署与回滚
前端type-check/build与Rust cargo check通过，最终tauri build产出exe/MSI/NSIS；最终真实实例PID33692连接E盘原运行数据。原生测得104x113窗口、1px气泡窗间距，175%DPI约105x114；alpha区域角落不属于窗口且WindowFromPoint穿透，100%/175%跨屏、气泡跟随/上下切换、隐藏恢复、Ctrl滚轮、草稿保护、管理素材步骤、560x620提醒及完整日期弹窗通过。隔离501对聊天追加后502对且第一条保留，备份含已有长期记忆。素材自动文件选择未完成，成功导入/取消端到端及完整备份恢复仍待验证；未发送真实云端聊天，未验安装包首次运行/隐私扫描，不作为付费发布完成。未执行Git写入。

### 待用户验证
按最终回复中的人工验收清单执行。
<!-- workflow:module-2026-09-16-桌宠窗口与气泡贴合修复:end -->

## 2026-09-16 第二版 Stitch 首页探索与暂停

文档状态：已暂停，设计方向未通过用户评审。目标线别：Vue/Tauri 设计；本阶段没有修改业务源码或真实运行数据，Tk 只读。版本：v2。输入来源：用户确认的三套首页选型计划，以及最新反馈“现在设计出来的还是在原有框架上，我不太满意”。

- 本次已做：在既有私有 Stitch 项目中建立第二版设计系统，生成并归档 A「轻盈双栏」及 C「极简工作台」原稿；记录设计输入和 Tk 功能差异。目录为 `docs/产品文档/蛋黄-界面重设计-v2/`、`qa/stitch-redesign-20260916/`。
- 实际结果：当前设计仍沿用既有导航与分栏思路，未达到用户要求的整体重构。三套选型阶段没有完成，也没有选定方向。四页动效原型、全页面生产改造和本轮 Tk 功能补齐均未开始。
- B 状态：首次生成连接失败，没有返回 screen 编号；回查列表为空。随后以 A 为依据发起沉浸布局变体，收到暂停后终止工具执行。远端是否继续生成无法确认，恢复时先只读查询，不直接重复生成。
- 已执行检查：A 本地 920×640 渲染与截图，无页面错误、外链或脚本；C 原稿本地渲染，无记录到的页面错误，但依赖外部 Tailwind 与图标字体。独立审查只覆盖 A 和两份文档，已纠正“Tk 配置恢复等同全量个人备份”的不准确描述。字号与次按钮偏小仍未调整。
- 未完成资料：`三套首页对比.html` 只是比较页草稿，缺 B 和部分配套截图，不作为完整交付链接；三案文字、占位形象与控件尺寸未统一。原稿留作探索证据。
- Tk 剩余差异：文件选择成功/取消和覆盖后重启播放、完整备份恢复及中途失败、历史分页与日期查询、持续情绪/表达学习/摘要更新、可读记忆与独立导出、参考图移除及动作覆盖撤回。详见本次 `Tk功能对照.md`。
- 暂停边界：收到用户要求后停止生成、审查、验证和实现，只记录交接。没有应用构建、打包、重启或 Git 写入；原有脏改动和运行数据保留。
- 准确续接：等待用户明确恢复后，先重新探索信息架构、导航、页面构图与内容组织，不从旧侧栏/双栏模板继续换肤，也不默认让用户从已不满意的方案中选。新方向确认后再做四页原型，之后扩展全部页面。已完成的桌宠窗口、透明命中和独立气泡修复不要重做。
- 可复用经验：先验证构图是否真正脱离旧框架，再细化字号、颜色和控件；漂亮说明和生成成功不代表设计方向获得认可。

提交描述建议：`归档第二版首页探索与Tk功能差异并记录暂停续接`

## 2026-09-18 白与墨首轮设计交付

用户恢复并要求实施《窗边日常》计划。实际Stitch生成后，用户否定大面积灰绿、柔光房间和生成奶油小狗，明确选白底墨黑、少量冷蓝；对白与墨首稿反馈“很简约，不杂乱，好多了”。新选择覆盖原灰绿视觉，不改陪伴/聊天/今天/回忆结构和Tk承接范围。

- 交付：`docs/产品文档/蛋黄-窗边日常-v3/首稿图册.html`及8张配套Stitch视图（两页×两尺寸×浅夜）、设计输入、索引、调研与功能承接。原稿和修订历史保留，图册只指向当前稿。
- 本地真实宠物：`data-dev/ui-design-20260918/白与墨-本地视觉预览.html`，零外链，只引用原胖久图片，页面/尺寸/主题可切；业务按钮仅说明用途，示例聊天提醒与真实数据隔离。
- 视觉修复：聊天改为textarea、双40px标题层与更清楚辅助字；修正小窗裸图片URL及脚部裁切。Stitch占位气泡仍有偏远残留，本地按原图alpha可见边界定位，未声称精确渲染通过。
- 审查：主任务截图/源码核对、独立静态审查；本地UTF8无BOM、相对图片存在、无网络/存储调用、脚本语法检查成功；修正预览聊天工具条47px需求为40px。阶段源码基线50文件无变化。
- 验证边界：本地file浏览器URL策略阻断，未绕过，未做本地渲染/交互截图；未运行应用构建、测试套件、原生启动/重启、打包、数据验证或Git写入。当前为设计交付，不是生产UI完成或付费发布通过。
- 后续：以原胖久视觉稿继续今天、宠物管理（含外观）四页原型；确认后做其余界面及Tk历史分页、持续记忆/导出、素材引用移除/动作撤回，素材导入与备份完整恢复仍待独立验收。
- 原开发续接已原位更新，PauseCount保留3；用户本次未要求暂停。旧灰绿变体等待已终止，远端状态未知，不能自动重试。

提交描述建议：`归档白与墨设计稿和调研承接，保留原宠物本地视觉预览`

## 2026-09-18 付费视角设计审查与状态修订

用户要求按第一性原理和对抗性审查优化当前设计；此前明确要求提交项目改动。颜色继续采用已认可的白底墨黑和少量冷蓝，不将颜色认可扩大为功能验收。

- 核心判断：设计要让用户找得到自己的宠物、看得懂聊天与提醒是否生效、失败后能继续、长期内容有归属。需要补的是状态与任务入口，而非更多装饰或卡片。
- 独立审查确认五项：P1聊天成功/失败/本地降级结果不完整；P1本地稿缺少找回桌宠与素材失败就近恢复；P2提醒缺日期语义；P2角色与背景入口未落定；P2身份管理和切换陪伴含义混用。均属于设计遗漏或已有业务未映射，不宣称生产出现了新回归。
- 实际修订：更新v3设计输入中的事实、假设、不变量、状态契约及反证验收；更新调研与功能承接的付费发布边界、查看入口、图册说明和索引。状态原型仅在data-dev本机目录演示，不连接业务、不上传真实宠物素材。首轮Stitch图继续作为配色与构图参考，异常状态以补充规格和本地稿为准。
- 本轮未修改生产Vue/Rust或Tk，50个生产文件与设计阶段基线哈希一致。全仓git diff --check未报空白错误；静态证据不代表渲染、数据或原生行为通过。
- workflow-review已执行，通用自动规则未全通过：全仓历史33个修改文件/8342行超维护阈值，3个历史新增TS文件缺作者注释。不批量改动历史源码以满足通用规则；独立审查和当前设计静态复核单独记录。
- 用户手工查看：打开data-dev/ui-design-20260918/白与墨-本地视觉预览.html，比较两尺寸/浅夜，检查隐藏与素材失败、聊天等待/失败/降级/提醒未保存、五类事项及两个菜单；确认普通用户能指出结果与下一步。该文件和原宠物素材不进仓库，克隆后本机链接不可用。
- 未执行：本轮应用构建、测试套件、启动重启、原生窗口/多屏/透明命中、实际聊天与数据保存、素材导入/完整备份恢复和打包。浏览器本地file策略曾阻断，未绕过，未把源码推算写成实测。
- 继续边界：两页交互修订后进入今天、宠物管理与外观四页原型；确认再批量迁移。历史分页/日期、持续记忆/独立导出、参考图解除引用/动作撤回仍待开发与隔离验收。
- 提交范围：经只读核查，项目源码、依赖锁定与正式设计资料可一并本地归档；浏览器调试输出、误落位src副本、运行数据、私人图片及构建产物排除。此次本地提交不等于付费发布，无推送。

本轮收尾：本地稿已具备聊天5态、桌宠3态、事项5态及两个菜单；提醒未保存明确进入今天补充，不重发整条聊天；原型仍只模拟。node --check、UTF8/无BOM、ID/引用检查通过，未验证实际渲染。独立检查全部23张归档PNG未见私人素材；首批四页与四个导航场景的措辞已统一。人工静态审查通过，设计/原生验收保留风险；通用自动门禁失败原因如上。按用户授权只提交声明的108个项目文件，不推送；本机原型及原宠物素材继续保留在忽略目录。
