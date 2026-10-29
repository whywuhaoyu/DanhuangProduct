继续修订59f583274e89477b8853d10c99168a69为r6。保留r5真实功能、颜色、字体、五类设置和旧外观。只修复与既有v4共用外壳的精确几何差异，必须在HTML完成且可直接渲染，不以说明替代。
1 .category-pane > .section-card + .section-card { margin-top:16px }，现在分区粘连。
2 把现有.mobile-category-select-wrap节点移到.settings-header之后、.settings-body之前。<=680px显示，高50px（padding:12px 16px 0，子select满宽38px）。宽窗隐藏。窄窗页头padding 0 16px，仍64px。不要放在页头右侧挤标题。main padding16，card padding16，sidebar隐藏，slider宽200。宽窗sidebar152、mainpadding24；不要改外观内部规范。
3 窄窗顶栏绝不竖排文字：header-left/right/nav min-width:0;flex-shrink:0;white-space:nowrap。<=800px topNavItems .nav-item span隐藏（保留图标和中文title/aria-label）。<=680px品牌span和brand-divider隐藏；pet-name不换行ellipsis。顶栏56、窗控保持可点。
4 真正实现导航预览：applyCurrentNav最后覆盖函数，body设置data-nav。top只显示#topNavItems；left在设置页隐藏全局最左栏，也隐藏顶栏四个业务导航；bottom隐藏顶栏业务导航并显示固定56px四入口底栏（复制四图标+中文title，置于settings-footer之后参与flex布局）。布局切换不能让header/64页头/56保存栏被压缩。为top/left/bottom提供中文提示。初始化和setNavPosition调用函数。
5 pageMeta说明改成实际产品文案：behavior 配置日常节奏、说话间隔与拖动反馈；patrol 设置巡游节奏和屏幕活动范围；ai 配置对话服务、模型与连接；privacy 管理云端使用与本机数据备份。
6 behSilenceRange步长0.1，默认0.8，formatSeconds保留最多一位小数，如0.8秒、1分0.8秒、1分30秒；值框高度38、圆角10、min-width68且允许内容变宽。
7 清理虚构成功提示：demo所有alert统一写“设计预览：此操作需在本机程序完成”，不显示假版本v4.0.2、不谎报保存/找回/导出成功。保留真实状态布局。
请直接输出修正后完整HTML，并保留主题四套差异、56/64/152/56、标题22/30、正文14/22、控件38/10。