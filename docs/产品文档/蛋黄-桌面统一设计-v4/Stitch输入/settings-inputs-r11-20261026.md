在现有1b9380b2c8b9413e8ea6a3d17a0d65a0控件稿基础上做r11全局控件样本扩充，只改?spec=controls模式，AI产品页和其他分类不改。用户要求全局排查，不能只修AI/宠物两页。沿用r10已核对规范：外壳38高/10圆角/14px22px/400字重/单一1px主题边线，focus只改该边线，无outline/shadow；主题四套保留。
在控件样本增加4组真实通用组件：
1 图标搜索框，外层flex壳持1px边线/10圆角，左Search15，右input flex1宽0 minwidth0，无border/outline/shadow/background，focus-within整壳primary边色。placeholder“搜索提醒”。不要内层直角框。
2 数值步进器：减号button36、input type=number flex1、加号button36，只有外壳38高/10圆角1px边线，input和两button无内边框/outline/shadow。单个减号在min禁用不让整框变灰；整组disabled由input disabled决定。焦点任一子控件只改外壳边色，按钮键盘focus另可轻底色。
3 颜色值：左20px色样+可编辑颜色码input+确认15pxbutton，同一外壳38/10，内input无框。无效颜色时短提示“请输入六位颜色码”且外壳危险色，不新画内层框；8个预设色小按钮保留自身可辨识键盘焦点。
4 日期按钮：完整38/10叶子控件显示“2026年10月26日 15:30”，日历图标15。打开仅样例浮层，小时/分钟为两个独立38高10圆角输入各44宽，分别持有单层边线；不要把整个日历一起画focus框。日期方格/独立图标按钮保留各自键盘焦点，不应用到所有button。
多行框只统一边线、字重、圆角，不统一高度；宠物样本仍初始96可纵向resize，备注示例rows3，正文编辑样例无内边框（提示这是现有聊天/故事编辑区，焦点不添加整圈框）。
查询controlState新增search-focus/number-focus/color-focus/color-error/date-focus/time-focus，真实focus对应元素，且能滚动入视口；保留已有model/name/menu/disabled。disabled只能完整组件opacity.5一次，不让内input再叠到.25。长下拉候选min-height38而非固定高，长文字自然换行不越过下一项。全简体中文、中性虚构内容、不读个人图片/路径/凭据，不新增业务入口或伪报保存成功。
仅样本扩充，严禁更改r10其他已验证CSS/文字/结构。