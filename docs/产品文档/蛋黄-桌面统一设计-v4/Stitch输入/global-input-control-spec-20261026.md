在蛋黄现有项目中增加一张“普通窗口通用输入控件规范”独立规范页，仅作为设计验收板，不是生产导航页面。沿用现有v4，参考已交付StudyDesk/ToolDesk，白底/浅灰分区/黑色细线聚焦；不设计新风格、不复制设置总稿。请生成短而完整可运行HTML/CSS（每个样本使用真实focus-within，不用说明代替样式），所有可见文案简体中文，仅虚构内容。
920×640时两列，每列宽280，620×520时单列可纵向滚动；固定14px/22px字体400，中英文字体Montserrat+Alibaba PuHuiTi，提供本地@font-face /fonts/Alibaba-PuHuiTi-Medium.ttf、/fonts/Montserrat-Regular.otf。白页#fff、分区#e7e8ea、控件#fff、线#d9d9d9、正文#191919、聚焦#111、弱字#65676b。?theme=night对应#1a1b1e/#2a2d32/#33373d/#555b65/#f1f2f4/#e5e8ed/#b3b8c1。
样本6组，每组默认与真实聚焦状态（通过locator.focus即可，不必自动脚本）：
1 文本/密钥/备注：input38高10圆角1px边线padding0 12，textarea初始76高可纵向调整；值字体400。聚焦仅改同一1px边色primary，outline:none;box-shadow:none。
2 只读下拉与可输入模型：只读button38/10带15px箭头。可输入模型外div38/10持border1px，input flex:1 1 0%;width:0;min-width:0;height36;border0;outline0;shadow none;background transparent；箭头button flex0 0 36px、高36同样无内框。focus-within完整外壳改边色。不能右侧溢出。
3 图标搜索：外壳display:flex;gap8;padding0 12;height38;box-sizing:border-box;border1px/r10；Search svg15×15 flex0 0 15；input flex1;width0;minwidth0;height36;border0;outline0;shadow none;padding0;background transparent，焦点只改变外框。placeholder搜索提醒。
4 数值步进器：外壳38/10，减/加按钮36，中间number input flex1 width0 minwidth0 height36 border0/outline0/shadow none，focus-within整外框primary。min时减按钮disabled只减号变淡，不把整组变淡。
5 颜色码：外壳38/10，18px色块+flex输入+确认36button，内input0框，同外壳focus；无效值通过input aria-invalid=true把外壳改#c44545，短提示请输入六位颜色码。色板小按钮保留键盘outline。
6 日期与小时分钟：完整日期按钮38/10（不必生成大日历），下方两input各44宽38高10圆角文字居中，分别持边框focus。旁边一个“正文编辑区”textarea无边框/outline/shadow，和普通备注区别，提示聊天/故事原有无边框编辑保留。
全页input/textarea/button font继承400；不要对所有button清焦点，只有组合内操作无独立框，色板/独立图标有焦点。所有交互只修改预览，不写文件不接网络、不伪报保存成功。所有组件一次完整CSS定义，避免缺类样式或未定义onclick函数；使用纯CSS为主，无菜单脚本可用原生details演示。