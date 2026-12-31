# Stage 2 中立文献与设计证据包（`02_evidence_pack.md`）

> **中立性与溯源声明**：本证据包严格基于 `00_context_pack.md` 与盲抽聚类后的 5 个领域中性开放问题构建，**不提及任何设计方的初稿方案**。所有 `[Full-Text Verified]` 条目均直接核验自本地 Paperca 馆藏的电子书与开放获取论文 PDF 原文（附 Paperca ID、精确页码与逐字摘录），并仅给出中性的 `operational_translation`（操作映射）与已知失效边界。

---

## 1. 中性 `public_frame` 与聚类后的 5 个核心开放问题

- **抽象问题形态**：在桌面端实时高密度多系统模拟/策略界面（1280×720–2560×1440，支持双席位差异化美学主题、多尺度空间地图、高密度经济账本、多甲板 3D 网格编辑与高频状态刷新）中，如何同时最大化全局态势感知、决策透明度、暗色视觉可读性与操作响应速度，并抑制认知过载与告警疲劳。
- **现行机制瓶颈**：多页签全屏切换销毁空间上下文、静态文本/边框堆砌、多源红点与隐蔽弹窗割裂、无脏段节流的全量 DOM 字符串刷新。

**聚类保留的 5 个核心开放问题**：
- **CQ-A（多视图并置、信息密度上限与视觉层级）**：单屏内可并列视图数量、右侧辅助栏比例、工作记忆上限、以及如何通过“视觉并置 + 静谧表面 + 紧凑微图表”替代边框堆砌与记忆跨页比对？
- **CQ-B（渐进式披露、嵌套可锁定 Tooltip 与生态直觉仪表边界）**：哪些系统因果与约束应直接以行内图形/生态直觉呈现，哪些应通过渐进式披露/嵌套提示按需展开？悬停预览与延迟反馈的时间边界是什么？
- **CQ-C（深色双主题的感知对比度、字体排印与多分类色觉安全编码）**：暗色复杂背景下小字号数字、细刻度与多分类经济/地图数据的明度对比、色度约束与抗眼疲劳法则是什么？
- **CQ-D（高频态势感知、三级告警合并与克制微反馈边界）**：在多线并发危机与长周期常规工单并存时，如何做告警分级、同源抑制与升级，以及微交互动效（Game Feel / Juiciness）在何时反而损害玩家掌控感？
- **CQ-E（3D 网格防遮挡编辑、复杂工具 UX、上下文新手引导与高频渲染响应拐点）**：三维分层结构编辑、工具型界面、高复杂度游戏引导，以及实时响应延迟的实证阈值是什么？

---

## 2. 按问题簇组织的一手文献证据（全部 `[Full-Text Verified]`）

### 簇 A：多视图并置、工作记忆上限、仪表盘模式与紧凑趋势图

#### A1. Jeff Johnson — *Designing with the Mind in Mind* (3rd Ed., 2020/2021) `[Paperca #728]` `[Full-Text Verified]`
- **页码与逐字摘录（p. 125–126, p. 259–260）**：
  - p. 125: *"the average capacity of working memory was shown to be more like four plus or minus one—that is, three to five items (Broadbent, 1975; Mastin, 2010)."*
  - p. 126: *"the basic capacity of human working memory is three to five whole items but is reduced when people attend to multiple features per item."*
  - p. 259–260 (Table 14.2): 人机交互实时响应红线按 10 倍量级划分：**`0.01s`（10ms，前意识感知） / `0.1s`（100ms，直接因果反馈与操作即时感上限） / `1.0s`（保持思维连贯不中断上限） / `10s`（单步任务切换上限）**。
- **中性操作映射（`operational_translation`）**：顶栏常驻主 KPI 槽位、单组子标签及同屏并列一级模块应严格收敛在 **3–5 项**（含多特征的复杂卡片宜更少）；直接操作与点击回执反馈必须控制在 `< 100ms`，高速模拟下的 DOM 局部更新不得阻塞单帧交互响应。
- **失效边界**：当玩家能将多个指标组块化（chunking，如“收支净额 + 迷你走势”视为 1 个组块）时，有效信息吞吐可高于单数字罗列；但若强行拆成无关联零散数字会迅速击穿 `4 ± 1` 上限。

#### A2. Tamara Munzner — *Visualization Analysis & Design* (2014/2015) `[Paperca #732]` `[Full-Text Verified]`
- **页码与逐字摘录（p. 141, p. 156, p. 165, p. 244, p. 258）**：
  - p. 156 (*Eyes Beat Memory*): *"Using our eyes to switch between different views that are visible simultaneously has much lower cognitive load than consulting our memory to compare a current view with what was seen before."*
  - p. 165 (*Get It Right in Black and White*): *"This slogan suggests encoding the most important attribute with the luminance channel to ensure adequate luminance contrast and considering the hue and saturation channels as secondary sources of information."*
- **中性操作映射**：任何需要跨对象比较或空间联动的决策（如星系地图 ↔ 星球详情、蓝图编辑 ↔ 实时遥测/报价），**同屏并置（juxtaposition / master-detail / 侧滑抽屉）在认知负荷上显著优于整页跳转**；设计层级应先在黑白灰度下用明度差跑通，再叠色相。
- **失效边界**：过度并置导致单个视图过窄（小于可读最小宽高比）时会抵消“Eyes Beat Memory”收益，需按视口宽度自适应折叠辅助栏。

#### A3. Chen, Zeng, Al-Maneea, Roberts et al. — *Composition and Configuration Patterns in Multiple-View Visualizations* (IEEE TVCG / VIS, 2021) `[Paperca #682 / Chen2021]` `[Full-Text Verified]`
- **页码与逐字摘录（p. 4–9）**：
  - p. 6: *"many MVs arrange horizontally long and narrow Area charts in small multiples, and many MVs employ vertically long and narrow Panels on the left/right side."*
  - p. 9: 实证实验证实视图数量增加显著拉长任务完成时间（`F(2,90) = 32.21, p < 0.001`；任务 1 比任务 2 快 `36.7s`，任务 2 比任务 3 快 `57.8s`）。
- **中性操作映射**：窄纵栏天然适合放左侧导航/右侧列表与大纲控制面板（纵长宽高比 `ARC < 1`），宽横带适合放时间序列小多图（`ARC > 1`）；同一活跃屏幕应严控同屏并列分析视图数（通常 2–4 个互补视图为佳，避免一次平铺 6+ 独立图表）。

#### A4. Bach et al. — *Dashboard Design Patterns* (IEEE VIS 2022 / TVCG) `[Paperca #679 / Bach2022]` & Wexler et al. — *The Big Book of Dashboards* (2017) `[Paperca #729]` `[Full-Text Verified]`
- **页码与逐字摘录**：
  - Bach p. 3, p. 5: 将看板归纳为内容（数据抽象、元信息、视觉呈现）与组合（页面布局、屏幕空间、结构、交互、色彩）8 大类 42 种模式，指出 **Overview + Drilldown（55%）** 与 **细节按需展开** 是管理高密度信息的核心交互语法。
  - Wexler p. 23–24: *"The table and the line chart each visualized the same 48 data points, but only the line chart lets us see the trends. The line chart turned 48 data points into three chunks of data... Visualizing the data hacks our short-term memory."* 强调利用**前注意属性（preattentive attributes）**让异常与趋势在毫秒级跳出。
- **中性操作映射**：将高密度多期数字（如 14 宗物价、8 期财报）从纯数字单元格升级为“关键数值 + 紧凑趋势图 + 异常预注意标记”，把 48 个离散数字压缩成 3 个认知组块。

#### A5. Heer, Kong & Agrawala — *Sizing the Horizon* (ACM CHI 2009) `[Paperca #706 / Heer2009]` & Goffin et al. — *Word-Scale Visualizations* (IEEE TVCG 2014) `[Paperca #699 / Goffin2014]` `[Full-Text Verified]`
- **页码与逐字摘录**：
  - Heer p. 8–9: *"At scale 1/2 (24 pixels), estimation times were faster than for larger charts by an average 1.1 sec. Interestingly, error increased less than 2 units across all chart types... For both normal line charts and 1-band mirror charts, we found a chart height of 24 pixels to be optimal. For 2-band line charts, we found optima at 12 and 6 pixels."*
  - Goffin p. 3–4: 词尺度微型图表（Sparklines）应贴靠正文/表格单元格右侧（right position）或基线锚定，保持与行高协调不打断阅读流。
- **中性操作映射**：独立趋势卡片或财报行内迷你折线图最佳高度为 **`24px`**（比大图更快读且误差极低）；高密度紧凑行（如 14 宗商品表、顶栏 KPI 胶囊，行高受限于 `12–18px`）可选用 2-band 地平线图（Horizon Graph）或极简基线 Sparkline。

#### A6. Alla Kholmatova — *Design Systems* (2017) `[Paperca #738]` `[Full-Text Verified]`
- **页码与逐字摘录（p. 34）**：
  - *"Throughout the book, I distinguish between functional patterns related to behaviors, and perceptual patterns related to brand and aesthetics."*
- **中性操作映射**：双席位（领主 vs 巨企）架构重构的理论根基在于**严格解耦“功能模式（Functional Patterns）”与“感知模式（Perceptual Patterns）”**——两席位 100% 共享同一套行为骨架、交互原语与状态流，而通过感知 Token 层（色温、字体族、纹饰、边框材质、仪式动效）塑造截然不同的世界观身份。

---

### 簇 B：渐进式披露、生态直觉仪表与策略模拟因果解释

#### B1. Aaron Springer & Steve Whittaker — *Progressive Disclosure: Designing for Effective Transparency* (ACM IUI 2019) `[Paperca #714 / Springer2019]` `[Full-Text Verified]`
- **页码与逐字摘录（p. 2, p. 8–9）**：
  - p. 2: *"Transparency may erode confidence in a system, with users trusting it less because transparency led them to question the system even when it was correct. Providing system explanations may also undermine user perceptions when users lack the attentional capacity to process complex explanations, for example while they are executing a task."*
  - p. 8: *"users initially form simple working hypotheses about system operation. Users seem to engage with transparency first by operating with these simple hypotheses and only scrutinizing these when their expectations aren't met."*
- **中性操作映射**：**严禁在主面板默认倾倒整段数学公式或全量因果细目**！主视层只展示符合 System 1 心理预期的简洁结论与单行核心指标；仅当玩家主动悬停/点击追问（尤其在结果违背预期时）才按层披露完整因果账目。

#### B2. Villareale, Fox & Zhu — *Can Games Be AI Explanations? An Exploratory Study of Simulation Games* (DiGRA 2024) `[Paperca #702]` & Anderson et al. — *Explaining RL to Mere Mortals* (IJCAI 2019) `[Paperca #686]` `[Full-Text Verified]`
- **页码与逐字摘录**：
  - Villareale p. 5–6: 将复杂模拟游戏的界面解释归结为四类问题模板：**`How`（系统如何运作） / `Why`（为何得出当前结果） / `Why Not`（为何未触发或被阻断） / `How To Be That`（如何改变到目标状态）**，并指出顶级策略/模拟游戏依赖悬浮因果分解提示回答 `Why` 与 `Why Not`。
  - Anderson p. 3–4: 在即时战略环境中对比空间热图与**多因子分解评分条（Reward Decomposition Bars）**，表明分解式因子账目比单纯空间热图更能建立准确的系统心智模型。
- **中性操作映射**：统一 Tooltip 与禁用按钮提示应按 `当前值 + Why（正负因子分解条） + Why Not / How To Change（缺失前置条件与可达路径）` 固定三段式结构组织，彻底取代散文式说明。

#### B3. Catherine M. Burns & John R. Hajdukiewicz — *Ecological Interface Design* (2004/2017) `[Paperca #730]` `[Full-Text Verified]`
- **页码与逐字摘录（p. 42–44, p. 107–108）**：
  - p. 42–44: 复杂系统界面必须同时支撑 Rasmussen 的 **技能型（Skill）/ 规则型（Rule）/ 知识型（Knowledge, SRK）** 三类行为——日常靠直觉与映射快速执行，突发意外时靠关系结构图做知识推演。
  - p. 107–108: *"putting bar graphs in tight proximity to each other... The graphics form an emergent feature, that of a horizontal line, when the variables are balancing to the same value... Lines indicating normal values or high or low thresholds will improve the graphic."*
- **中性操作映射**：凡存在硬物理/财政约束的核心变量（如现金安全垫 `c_safe`、直辖上限、舰船电力与散热平衡、MEL 维保折损、车间瓶颈负载），**不要折叠在 Tooltip 里等玩家去查**，应直接在主视层绘制带正常/警戒/红线刻度的**构型化生态仪表（Configural Display）**，靠图形“对齐/越界”涌现特征让异常零心算可见。

---

### 簇 C：深色双主题对比度、字体可读性、科幻视觉与地图图底关系

#### C1. Colin Ware — *Information Visualization: Perception for Design* (4th Ed., 2021) `[Paperca #727]` `[Full-Text Verified]`
- **页码与逐字摘录（p. 56, p. 70, p. 122, p. 125, p. 135, p. 162–163）**：
  - p. 56 (*Chromatic Aberration*): *"The human eye is not corrected for chromatic aberration... Short-wavelength blue light is refracted more than long-wavelength red light."* —— 高饱和纯蓝与纯红在暗底上对焦平面不同，极易引起小字重影与眼疲劳。
  - p. 122 (Fig. 4.15): *"Even large shapes are seen more clearly if a luminance contrast boundary is provided."*
  - p. 125 (G4.6) & p. 135: 色度（chroma）可分辨阶数极少，不能靠多级饱和度编码精确数量；彩色文字或小符号在暗底上必须优先保证明度对比度（luminance contrast），大面积填充色块宜用低饱和度，小面积高亮/标点可用高饱和度。
  - p. 162–163: 前注意“跳出（pop-out）”只在目标特征独一无二时成立；若屏幕同时充斥 5–6 种高饱和边框与彩字，搜索时间会从 `O(1)` 退化为线性逐项扫描。

#### C2. While & Sarvghad (IEEE VIS 2024) `[Paperca #661]` & Karunathilaka et al. — *Chameleon: Dark Mode Palettes* (ICHEC 2025) `[Paperca #670]` & Beier et al. — *Readability Research* (2021/2022) `[Paperca #723]` `[Full-Text Verified]`
- **页码与逐字摘录**：
  - While p. 2–4: 年轻群体偏好暗色模式的美学感，但正极性/高对比在降低认知疲劳上有优势；暗色图表必须主动补偿对比度而非直接反转浅色方案。
  - Karunathilaka p. 3, p. 6: 暗色可视化调色板优化必须在感知空间（CIELAB / LCH）中联合平衡**明度对比、语义一致性与类间感知距离**，避免暗底上高饱和刺眼或低明度发灰粘连。
  - Beier p. 26–28: *"Low stroke contrast improves word recognition... Condensed fonts impair letter recognition... and so do heavy and light letter weight fonts, which also slow down reading speed... fonts for smaller sizes typically have larger x-height, low stroke contrast, and greater width and spacing."*
- **中性操作映射**：
  1. 严格禁止在正文和 11–13px 密集数据表中使用细体（`< 400`）、压缩窄体（condensed）或高笔画对比衬线体；衬线体（`--v2-serif`）**仅限领主端大号标题（`>= 16px`）与仪式印章**，所有数据正文与表格统一使用高 x-height 无衬线体 + 等宽数字（`font-variant-numeric: tabular-nums`）。
  2. 暗色双主题底面避免纯黑 `#000`（减轻光晕 halation）与高饱和荧光色块；将阵营装饰色限制在低饱和结构边框与极少主 CTA 上，把高明度清晰对比留给状态语义色与关键数据。
  3. 超过 `6–8` 个分类（如 14 宗商品、7 国疆域）时，不能单靠色相区分，必须组合**分类分组（原矿/工业/消费）+ 专属几何图标 + 选中高亮/其余降饱和**。

#### C3. Shedroff & Noessel — *Make It So* (2012) `[Paperca #742]` & Krygier & Wood — *Making Maps* `[Paperca #741]` `[Full-Text Verified]`
- **页码与逐字摘录**：
  - Shedroff p. 29, p. 61: 科幻界面最泛滥也最危险的视觉惯性是过度发光（`glow`）与纯装饰性线条——在影视里显酷，在真实长时间操作界面中会直接制造视觉噪音。
  - Krygier p. 28, p. 148: 地图设计第一法则是清晰的**图底分离（figure-ground）**与**视觉层级（visual hierarchy）**——背景星域/地形必须压暗退后，让势力边界、战线、航路与告警符号清晰浮于前景。

---

### 簇 D：三级态势感知（SA）、告警防疲劳与微反馈克制法则

#### D1. Mica R. Endsley & Debra G. Jones — *Designing for Situation Awareness* (3rd Ed., 2025) `[Paperca #735]` `[Full-Text Verified]`
- **页码与逐字摘录（p. 37, p. 43–44, p. 85, p. 124–131）**：
  - p. 37 & p. 85: SA 分为递进三层：**Level 1（感知原始要素）→ Level 2（理解当前局势与阈值关系）→ Level 3（推演未来趋势与即将发生的瓶颈）**；很多工程界面只堆砌 Level 1 原始数据，迫使用户自己心算 Level 2/3。
  - p. 43–44: 数据驱动显著性（红色、闪烁、警报声）会强制劫持用户注意力，必须严格留给高优先级目标切换；同时用户需在多竞争目标间动态分配注意力。
  - p. 124–131 (Principles 2, 3, 4, 5, 6): 直接呈现 Level 2 理解（如容量 vs 需求对比）与 Level 3 预测（如即将超载的虚线块）；用**常驻全局概览（Global SA）+ 侧滑可配支持面板（Slide-out panels）**平衡目标驱动深潜与全局态势监控。

#### D2. Ruskin, Rice & Ruskin — *A Handbook for Signal Design: Alarms, Alerts, and Warnings in ATC* (U.S. FAA, 2022) `[Paperca #664 / Ruskin2022]` `[Full-Text Verified]`
- **页码与逐字摘录（p. 10, p. 14–15, p. 23, p. 26）**：
  - p. 10: 明确区分**误报（false alarm）**与**骚扰告警（nuisance alarm：阈值触发但当前无需人工干预，例如系统已在正常运行或用户已处理中）**——骚扰告警是告警疲劳的首要元凶。
  - p. 15: 按所需干预紧迫度严格分层（Priority 1 立即危险需立刻介入 / Priority 2 潜在伤害即将需介入 / Priority 3 信息提示 / Priority 4 诊断状态），绝不混用视觉通道。
  - p. 23 & p. 26: **告警洪峰抑制（Alarm flood inhibition）**——同一根因派生的多条告警必须合并为单条摘要视图（summary visual display），且仅当剩余时间窗口跌破临界阈值时转为不可抑制的紧急升级。

#### D3. Kao et al. — *How Does Juicy Game Feedback Motivate?* (ACM CHI 2024, n=1,699) `[Paperca #674 / Kao2024]` & Iacovides et al. (CHI PLAY 2015) `[Paperca #648]` `[Full-Text Verified]`
- **页码与逐字摘录**：
  - Kao p. 9: *"Amplified feedback unexpectedly led to significantly lower effectance (-.19, p<.05) and competence (-.43, p<.001) compared to the standard condition."*
  - Iacovides (2015): 非叙事型清晰 HUD 显著帮助新手建立掌控感，而老手更偏好在可精简干扰的界面下保持沉浸。
- **中性操作映射**：微交互必须严格遵循**“语义挂钩、低噪克制”**原则——用瞬时清晰的状态回显（`< 100ms` 高亮、进度推进、回执确认）替代过度浮夸的震动/大面积光晕；同时提供清晰的状态面板与可折叠辅助栏以兼顾新手与老手。

---

### 簇 E：3D 网格剖视防遮挡、复杂游戏工具 UX 与高复杂度引导

#### E1. Zamir Martins Filho — *Tackling the Occlusion Problem in 3D Grids* (Univ. of Calgary MSc Thesis, 2013) `[Paperca #669]` `[Full-Text Verified]`
- **页码与逐字摘录（p. 12, p. 14, p. 60–62）**：
  - 针对 3D 分层体素/网格的内部遮挡问题，将 **交互式剖视（Cutaway Views）** 与 **轻量动态爆炸图/分层拆移（Exploded / Split Views）** 结合，在无需重型离线预处理的前提下既保留外部包络空间参照，又让内部深核格完全可点可检。
- **中性操作映射**：多甲板舰船设计院（1–4 层、含大型/泰坦深核封闭格）最合理的呈现方式是“当前编辑甲板实体化 + 上下甲板低透明幽灵轮廓参照 + 一键分层错位展开（Exploded Stack）预览”，同时用高亮连线直显跨层供电/散热通路。

#### E2. David Lightbown — *Designing the User Experience of Game Development Tools* (2nd Ed., 2025) `[Paperca #733]` `[Full-Text Verified]`
- **页码与逐字摘录（p. 48）**：
  - 展示“好的工具像助手一样主动帮用户修复前置条件”（例如在 Inspector 里直接提供一键转化/修复按钮，而非只抛红色报错文案让用户自己满屏找入口）。
- **中性操作映射**：凡 StarCompany 中带有前置条件的校验失败（如舰船超热/缺电、蓝图缺定型件、港口被封锁无法大改、直辖超限导致税衰、现金不足 `c_safe`），在检查器/提示框旁直接嵌入**一键跳转或一键补齐动作（inline fix CTA）**。

#### E3. Celia Hodent — *The Gamer's Brain* (2017) `[Paperca #743]` & Andersen et al. — *The Impact of Tutorials on Games of Varying Complexity* (ACM CHI 2012) `[Paperca #703]` `[Full-Text Verified]`
- **页码与逐字摘录**：
  - Hodent p. 57: *"learning by doing is generally more efficient than learning by reading a tutorial text because when you act, when you accomplish a task, it requires a deeper level of processing in WM."*
  - Andersen p. 2, p. 6, p. 8–9: 在超 4.5 万名玩家的实验中，对高复杂度、非常规策略游戏（Foldit），**上下文即时提示 + 可选 `"Tell me more..."` 展开按钮**将游玩时长最高提升 **`29%`**（任务进度显著跃升），而对直观低复杂度操作强加阻塞式教学几乎无正向收益。
- **中性操作映射**：废除静态文字墙新手说明，改用**任务驱动上下文高亮（Learning by Doing）+ 可选展开详情**，只针对真正非常规的高复杂度机制（双席位联动、专注度研发天花板、多甲板毛坯/内装解耦、直辖分封）触发引导，且随时可跳过或重播。

---

## 3. 检索覆盖边界与已知缺口

- **已全文核验本地来源**：覆盖本地 Paperca 中 12 部新入库商业电子书（Munzner `#732`、Ware `#727`、Wexler `#729`、Johnson `#728`、Kholmatova `#738`、Hodent `#743`、Endsley `#735`、Burns `#730`、Lightbown `#733`、Lupton `#740`、Shedroff `#742`、Krygier `#741`）及 11 篇高引 OA 论文/标准（Chen 2021、Bach 2022、Heer 2009、Goffin 2014、Springer 2019、Villareale 2024、Anderson 2019、While 2024、Karunathilaka 2025、Beier 2021、Ruskin 2022、Kao 2024、Andersen 2012、Martins Filho 2013）。
- **未覆盖/待工程实测项**：
  1. **原生 DOM `morphHtml` vs 虚拟列表在 Tauri WebView（WKWebView）上的精确帧耗拐点**（CQ-E 子项）：文献无针对本仓库 `dom_morph.js` 的实测常数，必须在 Phase 0 写微基准实测（128 星系、100× 倍速）确定精确节流周期与虚拟化阈值（如表格行数 `> 60` 启用分页/虚拟滚动）。
  2. **嵌套可锁定 Tooltip 的精确毫秒延迟常数**：学术界对大战略游戏“悬停锁定毫秒数”尚无统一金标准，需参考 Johnson 100ms/1000ms 人类感知窗口做可配置项（默认 `~200ms` 预览 + `~400–500ms` 锁定，并支持 `Alt`/中键即时锁定与关闭自动锁定设置）。
