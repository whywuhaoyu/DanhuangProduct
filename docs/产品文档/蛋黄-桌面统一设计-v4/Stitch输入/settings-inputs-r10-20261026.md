对351c22a72df74259893f6313bf206219做唯一r10修订，禁止重写/改动其他结构、文字与CSS。r9宽窗方向已通过，620原稿模型框200宽但input189+arrow36实际溢出225。请在现有CSS相关原规则原位精确修正：
1 .custom-combobox input[type="text"] 原规则加入width:0; min-width:0; flex:1 1 0%; 保持height36/padding/无边框焦点。确保200外框内input162+arrow36=198，不溢出。
2 .custom-combobox-btn 原规则加入flex:0 0 36px。
3 .category-pane > .section-card + .section-card {margin-top:16px;}。r9不应丢掉已有分区16px间距。
4 .custom-dropdown-item.active 不加粗，font-weight:400（选中用勾）；不修改其他字体。
仅以上原位修复，保持920/620、四主题和真实focus查询参数，禁止引入新设计、数据或假业务。不要改变宠物资料textarea可调整高度的产品含义：样本96高作为初始高度，resize:vertical。输出完整原稿。