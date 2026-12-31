# StarCompany V2 全量 UI 重构架构规范 v1（Stage 4 跨模型综合版）

> **综合来源**：融合 Party A（`01_draft_party_a.md`）、Party B / Codex `gpt-6.3-astra`（`01_draft_codex.md`）两份盲写第一性原理草案，并以本地 Paperca 馆藏原文证据包（`02_evidence_pack.md`，12 部商业设计/可视化/游戏 UX 专著 + 11 篇高引 OA 论文 `[Full-Text Verified]`）对关键分歧完成裁决。

---

## 1. 跨模型对比矩阵（收敛、分歧与文献裁决）

| 架构维度 | Party A 盲稿 | Codex 盲稿 | Paperca 文献证据裁决 (`02_evidence_pack.md`) | 本版采用方案 |
|---|---|---|---|---|
| **顶层心智模型** | 常驻世界画布（`z:0`）+ 停靠指挥工作区 + 双态空间锚点 | 三正交状态轴 `Workspace{domain, focus, lens, history, pinned, viewport}` + `WorldHost` 永驻 | Munzner `[732]` p.156 *Eyes Beat Memory*；Endsley `[735]` p.124 全局 SA + 侧滑支持面板 | **融合**：`WorldHost` 常驻世界（Lord 星图；Corp 总坞⇄商路双锚点）+ `Workspace{domain, focus, lens, history, pinned, viewport}` 状态模型 |
| **前端构建栈** | 零构建原生 ESM + CSS `@layer` | 零构建原生 ESM + CSS `@layer`（**关键补充：旧 CSS 显式入 `@layer legacy`**） | Kholmatova `[738]` p.34 功能模式 vs 感知模式解耦 | **采纳 Codex 级联修正**：`@layer legacy, reset, tokens, themes, base, primitives, layout, domains, states;` + JSDoc/契约校验 |
| **顶栏 KPI 数量** | 4–5 枚可点击胶囊 + 迷你涨跌 | 3 项核心指标 | Johnson `[728]` p.125–126 工作记忆 `4 ± 1`（含多特征宜更克制） | **取 4 枚组块化 KPI 胶囊**（每枚 = 数值 + 走势/余量 = 1 个认知组块），全量来自后端，清除 `v2_client.js:822-836` 客户端汇总 |
| **导航域划分（Lord）** | 5+1（合并朝廷与思潮，行星独立） | 6 域（星图+行星归 `疆域`，`朝廷` 与 `思潮` 独立） | Chen `[682]` p.9 视图过载显增耗时；Johnson `4 ± 1` | **采纳 Codex 6 域**：`疆域 / 朝廷 / 思潮 / 军务 / 外交 / 财政`，统一 `planet/:id` + 5 透镜 |
| **导航域划分（Corp）** | 5+1（设计院独立全舞台，SLA 归产线） | 6 域（设计院归工程院，SLA 归合约；配底部非线性 `WorkContext` 路径条） | Lightbown `[733]` p.48 专业工具需大舞台与直达修复；Munzner `[732]` p.156 | **优化融合 6 域**：`总坞商路 / 工程研发 / 舰船设计院(全舞台) / 产线与船坞 / 合约与维保 / 财报与实业` + 底部非线性 `WorkContext` 路径条 + 右侧滑出 JIT 核价抽屉 |
| **右侧边栏与 1280px 适配** | 272px Outliner + 独立检查器，1280px 收起为 36px | 280–360px 上下分区（上 P0/P1/P2，下当前对象检查器），编辑态收起为 44px 态势轨 + 38px 底栏 | Chen `[682]` p.6 侧栏适配纵长面板；Endsley `[735]` p.124 全局 SA 常驻 | **采纳 Codex 上下分区 + 自适应宽度**：`300px`（1280–1599px）/ `336px`（≥1600px）；全舞台编辑时自动收折为 `44px` P0 常驻态势轨 |
| **DOM 更新与 `morphHtml` 边界** | `dirtySections` + `rAF` + 局部 slot `morphHtml` | 同上 + **指出 `dom_morph.js:60-105` 位置比对缺陷**：大表用 `Map<id,El>` 键控更新，Canvas/SVG/IME 置 morph 外 | Johnson `[728]` p.259–260 100ms 即时响应红线 | **全面采纳 Codex 渲染不变量**：`SeatStore` 顺序应用 patch + 脏段并集 + `rAF` 分级节流 + 键控表/外部 Canvas-SVG 边界 + IME 保护 |
| **Tooltip 锁定机制** | 220ms 预览 + 450ms 自动悬停锁定 + 最多 3 层 | 220ms 预览 + **点击/按键固定** + 160ms 父子移动宽限 + 最多 3 层（超深转检查器） | Springer `[714]` p.2, 8 渐进披露防压垮；Villareale `[702]` p.5–6 Why/Why-Not | **采纳 Codex 点击/快捷键固定为默认**（防扫过密集表格误锁），保留偏好开关支持可选 500ms 悬停自动锁定 |
| **告警与双人时钟** | P0/P1/P2 三级；P0 可触发降速 | P0/P1/P2 三级；**P0 绝不擅自发时钟暂停投票**，按稳定 id 去重 | Ruskin `[664]` p.10, 15, 23, 26 骚扰告警清零 + 同源合并；Endsley `[735]` p.43 | **采纳 Codex 权威时钟边界**：前端 P0 永不单方面暂停双人时钟，只承接服务端 12 类关键帧降速并高亮定位 |
| **视觉与暗色可读性** | 双主题 Token + 生态安全带 + Sparkline | 语义 Token + 实色正文承载层 + 形状/文字冗余编码 | Ware `[727]` p.56, 125, 135；Beier `[723]` p.26–28；Heer `[706]` p.8–9；Burns `[730]` p.107–108；Kao `[674]` p.9 | **全面合流**：双皮肤仅覆写感知 Token；正文禁细/窄/衬线体；24px 折线 & 12–18px 2-band 地平线图；生态安全带仪表；克制微反馈 |

---

## 2. 统一目标架构规范（Unified Architecture v1）

### 2.1 桌面空间骨架与图层 Z-Index 契约（1280×720 – 2560×1440）

```text
┌───────────────────────────────────────────────────────────────────────────────────────────────┐
│ [48px 顶栏态势带 Top Command Bar · z:30]                                                       │
│ [席位徽记·名称·连线] | [4枚组块KPI(值+趋势/余量)] | [P0危机条(常驻)] | [日期·投票·倍速·单步] | [切席·菜单] │
├───────┬──────────────────────────────────────────────────────────────────────┬────────────────┤
│ 64px  │ [对象路径 / 观察透镜 Lens / 对比固定 Pin · 36px 紧凑眉带]              │ 300–336px      │
│ 左侧  │──────────────────────────────────────────────────────────────────────│ (编辑态收为44px)│
│ 6域   │                                                                      │ ┌────────────┐ │
│ 指挥  │        主舞台 Main Stage + 常驻世界 WorldHost (z:0 / z:10)            │ │P0 紧急阻断  │ │
│ 导轨  │                                                                      │ │P1 待决事项  │ │
│ (z:20)│  · 空间域：WorldHost 全屏直显（Lord星图 | Corp总坞⇄商路）              │ │P2 在途工单  │ │
│       │  · 政经/产线域：有界工作区（取消大Hero图，首屏内容占高 >=78%）         │ ├────────────┤ │
│ [1]   │  · 工作室域：全舞台多甲板舰船设计院 / 3D星球深览（右栏自动收折44px）    │ │当前对象     │ │
│ [2]   │                                                                      │ │检查器 &     │ │
│ [3]   │                                                                      │ │滑出核价抽屉 │ │
│ [4]   │                                                                      │ │(Inspector) │ │
│ [5]   │                                                                      │ │因果·直达修复│ │
│ [6]   │                                                                      │ └────────────┘ │
├───────┴──────────────────────────────────────────────────────────────────────┴────────────────┤
│ [34px 底部态势路径栏 · z:20] [← → 对象历史] | [任务链/快速跳转] | [主操作提示] | [📖 教学] [📜 编年] │
└───────────────────────────────────────────────────────────────────────────────────────────────┘
```

**严格层级与尺寸契约**：
- **Z-Index 阶梯**：`--z-world: 0`（常驻地图/船坞） < `--z-stage: 10`（工作区与舞台工具） < `--z-chrome: 20`（左导轨、右栏、底栏） < `--z-hud: 30`（顶栏态势带） < `--z-drawer: 40`（编年抽屉、JIT 核价滑出层） < `--z-tip: 50`（悬停预览与固定解释栈） < `--z-toast: 60`（操作回执 Toast）。
- **原生 `<dialog>` 严格边界**：**严禁业务浏览界面使用模态 `<dialog>`**（彻底删除原有 `3D星球`、`贵族名册`、`证券大厅`、`国家银行`、`可工作人口` 5 个弹窗，全部纳入对应工作域或检查器）。原生 `<dialog>`（浏览器 Top Layer）仅保留给**不可逆高危确认**（如宣战、强拆地方船厂、接受共同败局/回滚确认）与**竣工交付仪式**，且其内部提示气泡挂载在对应 `<dialog>` 内部以避免被 Top Layer 遮盖。
- **1280×720 硬预算**：`主舞台宽 = 1280 - 64 - 300 = 916px`（进入全舞台舰船设计院/3D 星球时右栏自动收折为 `44px` P0 态势轨，主舞台扩至 `1172px`）；`主舞台高 = 720 - 48 - 34 = 638px`。工作区内部严禁出现三栏并排，最大双栏（Master-Detail），超宽屏（`>= 1920px`）增加对比列并限制说明正文行宽 `<= 68ch`。
- **空间锚点 `WorldHost` 永生保活**：星图 Canvas/SVG 实例（`galaxy_v2_map.js`）与巨企船坞全景（`corp_v2_scene.js`）在进入房间时挂载一次，切换至其他域时仅隐藏并暂停非可见帧动画（零 `destroyMap()`），镜头缩放、选中星系与图层过滤 100% 保留；原有 18 张场景原画退为“工作区顶部 40px 轻渐变眉带纹理”与“大厅/仪式/锚点背景”，根除巨型 Hero 占屏。

### 2.2 三正交工作区状态模型（采自 Codex）
```js
WorkspaceState = {
  role: 'lord' | 'corp',
  domain: string,                    // 6 个一级领域之一
  subtabByDomain: Record<string, string>, // 记忆各领域最近二级视角
  focus: { kind, id } | null,        // 当前聚焦对象（system/planet/fleet/ship/house/polity/bp/order/vendor）
  lens: string | null,               // 当前观察透镜（如 planet: orbit|surface|district|economy|rule）
  history: Array<{ domain, focus, lens }>, // 后退/前进栈（上限 30，支持 Alt+← / Alt+→）
  historyIdx: number,
  pinned: { kind, id } | null,       // 固定对照对象（跨蓝图/跨星球/跨国对比）
  drawer: null | 'chronicle' | 'jit_quote' | 'tutorial_detail',
  rightCollapsed: boolean,           // 1280px 编辑态自动收折为 44px
  viewport: { mapCam, deckLayer },   // 持久化相机与甲板层索引
}
```
核心交互律：**选对象不强切域、切透镜不丢对象、从告警点击直达对应 `{ domain, focus, lens }` 并在 `WorldHost` 同步高亮位置**。

### 2.3 太空领主 (`Seat::Lord`) 完整信息架构（6 域 + 4 顶栏 KPI）

- **顶栏 4 枚组块化 KPI（全部由后端投影，悬停出结构化因果拆解，点击直达对应域）**：
  1. `皇家国库`（余额 + 本月预计净变 + 24px 迷你趋势线）→ 跳 `财政金融`
  2. `可工作人口`（总数 + 加权年化增速%，由后端直接提供）→ 跳 `财政金融 → 人口民生`
  3. `军力与舰队`（在役战舰/编队 + 总兵员 + 战时告警点）→ 跳 `军务战区`
  4. `直辖负载`（`used/limit` 生态进度条，超限立即变琥珀/红）→ 跳 `疆域 → 治理透镜`
- **左侧 6 大主域**：

| # | 一级域 | 二级工作区 / 观察透镜 | 彻底收编的历史碎入口与核心交互 |
|---|---|---|---|
| 1 | **星海疆域** | **模式 A**：常驻全屏星图（5 互斥主图层：`势力 / 治理 / 跳数税衰 / 战区封锁 / 资源商路` + 选中航线叠加）<br>**模式 B**：主从双栏行星总表与建设（点击任意星系/星球进入统一地址 `planet/:id`，通过 5 透镜切换：`轨道概览 orbit` · `3D地貌 surface` · `区划基建 district` · `11行业经济 economy` · `治理与矿权 rule`） | 合并原“地图内联星球 + 顶栏 3D 星球弹窗 + 行星建设标签”三套入口；取消 `destroyMap()`；右侧检查器内嵌直达修复按钮（如直辖超限 → 一键分封贵族 / 委派总督）。 |
| 2 | **皇家朝廷** | ① `内廷王座与议会`（王座内阁、1A 议会法案表决与党鞭态势） ② `封臣、贵族名册与审计`（世袭家族、总督留存率滑块、反腐审计、远洋行商皇状） ③ `叛乱监控与地方船厂`（四支柱地下同盟预警、地方船厂监管） | 吸收顶栏隐藏的 `帝国贵族名册` 弹窗；所有贵族肖像与家族立场统一在朝廷域闭环管理。 |
| 3 | **社科思潮** | ① `四层主体思想`（思想框架设计器、政令颁布） ② `社科院调研与试点`（调研团派驻、评估试点进度） ③ `皇家商议厅与飞升`（商议厅模块组装、文明飞升里程碑） | 保留独立大舞台承载 `lord_institution_ui.js` 与 `lord_society_ui.js`，彻底改用统一 Token 消除 `.ie-*`/`.sc-*` 视觉割裂。 |
| 4 | **军务战区** | ① `皇家舰队与平战运营`（舰队集结调度、中大型舰和平期 7 模式与 4 局势预设） ② `单舰剖面与改装`（复用共享 `ShipWorkspace({mode:'inspect'|'refit'})`） ③ `陆军、跳帮与单兵战甲`（自然人兵员池、6 战区登星、曜髓战甲） ④ `军购招标与路演展厅`（发布 RFQ 招标、3 轮蓝图路演议价、蓝图库） | 打通“买船→配兵→平战运营→战损剖面改装”全军务链；复用共享舰船工作台，避免在 `lord_ui` 里维护第二套剖面 UI。 |
| 5 | **列强外交** | ① `星区列强矩阵`（主从双栏：7 国国力对比条/外交状态/威胁均势/互市 `TradePact`） ② `星海危机与残骸情报`（噬星虫潮三幕破译进度、敌国矛/盾残骸克制倍率） ③ `深空野生势力`（4 大野生阵营态势与打捞） | 清晰呈现多极外交与虫潮联防，方便战时一键比对敌舰克制倍率并跳转军购/改装。 |
| 6 | **财政金融** | ① `国库收支与税关`（SFC 现金流瀑布条、人头税、11 行业税率矩阵、关税） ② `人口民生与增速拆解`（吸收原顶栏人口 `<dialog>`，展示全星人口入池/退龄/移民因子条） ③ `银行、证券与巨企宪章`（吸收原 `国家银行` 与 `证券大厅` 弹窗 + 巨企托管/分红/宪章谈判） ④ `14 宗商品物价`（统一共享 `MarketPricesTable` + 12 期紧凑地平线图/Sparkline） | 彻底清空顶栏金融隐藏菜单；财税、人口、银行、证券、物价全部一屏可检、一键溯源。 |

### 2.4 国家垄断巨企 (`Seat::Corp`) 完整信息架构（6 域 + 4 顶栏 KPI + 非线性底部路径）

- **顶栏 4 枚组块化 KPI（全部由后端投影）**：
  1. `公司现金 / c_safe`（余额 + 相对 `c_safe` 安全垫生态进度条，破线变红）→ 跳 `财报与实业`
  2. `船坞泊位负载`（3 级船坞在建/总泊位 + 7 车间瓶颈告警指示）→ 跳 `产线与船坞`
  3. `活跃商机与交付`（开放 RFQ + 待议价路演 + 在途交付批）→ 跳 `合约与维保`
  4. `月度 SLA 净毛利`（SLA 营收 − 零件维保支出净额 + 迷你走势，亏损/托管高亮）→ 跳 `合约与维保 → 在役SLA`
- **左侧 6 大主域**：

| # | 一级域 | 二级工作区 / 观察透镜 | 彻底收编的历史碎入口与核心交互 |
|---|---|---|---|
| 1 | **总坞与商路** | **双态常驻世界锚点**：顶栏一键切换 `轨道船坞实时全景`（3 级船坞实景 + 7 车间负荷脉冲） ⇄ `星区商路与矿脉图`（矿脉资源、矿权拍卖、自采矿区、在途商船队） | 建立巨企专属空间锚点，消除开局纯表格感；商路图与矿权拍卖无缝同屏定位。 |
| 2 | **工程研发** | ① `七大领域专注与 FoM`（预算分配堆叠条 + 实时展示组织专注度天花板 `Gen.2–Gen.6` 阈值线 + 母国民间创新气候） ② `物理探针与台架试车`（Q30 拟合曲线、试车台点火与 Duane 可靠性爬坡、单兵战甲研造） ③ `专利交易所与 10 部件商`（专利买卖/授权、15%–45% 参股共生面板、战时断供告警） | 把“专注度稀释 vs 民间留白 → 部件商突破 → 试车成熟”变成一条直觉可见的技术流。 |
| 3 | **舰船设计院** | **全舞台共享 `ShipWorkspace({mode:'design'})`**（右栏自动收折 44px）：左栏（底盘尺度 1–4 层 + 宏块/部件库 + 历史蓝图）；中栏（多甲板剖面 SVG + 幽灵轮廓 + 爆炸分层预览 + 供电/散热连通高亮）；右栏（Rust `/api/v2/ship_deck.preview` 实时遥测生态安全带 + 底部 CTA `保存并向领主路演` / `呼出右侧 JIT 核价抽屉`） | **彻底统一** `corp_lego_ui.js`（作为装配工具）、`ship_multideck_designer_ui.js`（主编辑视图）与 `ship_cutaway_tabs_ui.js`（观察/改装模式）；旧槽位 `bpDraft` 经只读兼容适配器保留，未验证无损前绝不自动强迁；在设计院内直接侧滑核价不跳页！ |
| 4 | **产线与船坞** | ① `三级总装船坞`（小/中/大型+泰坦独立泳道、在建进度、JIT 锁料 PO `收/途/待` 进度条、封存/复工） ② `七大组件车间`（专精流水线/柔性工坊/OEM 切换、FIFO 排期泳道、学习曲线折扣） | 任意域点击“核价/排产”只唤出**右侧滑出 JIT 核价抽屉（`drawer: 'jit_quote'`）**，锁 `quote_hash` 确认后直接入坞，彻底消灭强制跳页与滚屏失焦！ |
| 5 | **合约与维保** | ① `军购招标与路演议价`（领主 RFQ 竞标、我方原型舰 3 轮路演议价、62% 原型海试跟踪） ② `行商、勘探与地方竞品`（贵族远洋行商定制单、勘探局造船单、地方船厂竞争动态） ③ `在役舰队 SLA 与改装大修`（全舰队 SLA 收益 vs 部件商维保成本毛利表、MEL 欠维保凸折损告警、非龙骨轮改 vs 干坞大改差量报价 → 一键进 `ShipWorkspace({mode:'refit'})`） | 将“卖船前端”与“百年维保大修现金牛”收归统一商业全生命周期，且与底部非线性的 `WorkContext` 路径双向联动。 |
| 6 | **财报与实业** | ① `穿透损益与 c_safe 护栏`（近 8 期财报 + 24px 走势图、`c_safe` 生态安全带仪表、应付分红/托管状态、经营信条） ② `银行、证券与帝国宪章`（吸收原顶栏 `银行` 与 `证券大厅` 弹窗 + 帝国宪章谈判） ③ `国内实业并购、舰城与 14 宗物价`（国内企业股权并购、舰城运维、统一 `MarketPricesTable`） | 消灭顶栏金融隐藏菜单；现金安全垫、分红红线与市场料价同域可视，防资金链断裂。 |

- **巨企底部非线性任务路径栏（34px，采自 Codex）**：
  `部件 → 试车 → 蓝图 → 路演/报价 → 备料 → 排产 → 交付 → 维保`
  维护 `WorkContext = { componentId?, blueprintId?, orderId?, shipId?, opId? }`，允许从任意 RFQ 招标、既有老船大修或单一部件反向切入中途节点，不强绑线性状态机。

### 2.5 双席位“功能模式共享 × 感知皮肤隔离”CSS 与代码架构（基于 Kholmatova `[738]` p.34）

**CSS `@layer` 严格级联顺序（解决新旧混跑优先级陷阱）**：
```css
@layer legacy, reset, tokens, themes, base, primitives, layout, domains, states;
```
- 旧样式（`app.css`, `imperial.css`, `corp_v2.css`, `lord_institution.css`, `vanguard_wargear.css` 等）在迁移期统一通过 `@import url(...) layer(legacy);` 引入最低优先级层，确保任何新组件规则无需 `!important` 即可 100% 胜出；旧模块迁完即删对应旧规则。
- **暗色可读性与色彩纪律（基于 Ware `[727]` / Beier `[723]` / Karunathilaka `[670]` / Munzner `[732]`）**：
  1. **明度分层替代发光边框**：表面按 4 档明度阶差（`--bg-0` 深空底不取纯黑 `#000` 而是 `#0a0c14` / `#090e16`，减轻暗底光晕 halation；`--bg-1` 工作区；`--bg-2` 静谧卡片；`--bg-3` 悬停/表头），卡片默认仅用 `1px` 低对比 Hairline（`rgba(..., 0.14)`），严禁满屏霓虹发光边框（Shedroff `[742]` p.61）。
  2. **字形与排版硬规则**：正文与 11–13px 密集数据表**严禁使用细体（`< 400`）、压缩窄体或衬线体**，统一高 x-height 无衬线体 + `font-variant-numeric: tabular-nums` 右对齐等宽数字；领主衬线体（`--font-display`）仅限 `>= 16px` 标题与印章装饰。
  3. **阵营色与状态语义色严格正交**：
     - 领主皮肤（`[data-role="lord"]`）：暗绒紫黑底（`#0d0a14`）+ 哑光古铜金主强调（`#d8b15e`）+ 绯红蜡封纹饰；
     - 巨企皮肤（`[data-role="corp"]`）：深空冷钢底（`#081018`）+ 降饱和精密青主强调（`#58c4f6`，避开高饱和纯蓝引起的色差重影）+ 工业琥珀辅强调；
     - 状态语义色（两席位统一，且必配形状/图标冗余）：正常绿（`✓`）、警戒琥珀（`▲`）、致命红（`⚠`，**仅留给 P0 危机与硬越界**）、信息青（`●`）。正文对比度 `>= 4.5:1`（目标 APCA `Lc >= 60`），图形/边框/大数字 `>= 3:1`。
  4. **静态内联样式零容忍**：所有布局与色值迁入 `primitives.css` 语义类，动态数值仅通过 `<progress>`、SVG 属性或受控 CSS 变量（如 `--pct: 64%`）注入。

**模块化零构建 JS 目录契约**：
```text
web/js/
  v2_client.js                 # 薄启动/连接协调器（大厅 + WS/HTTP + 重连 + 路由引导）
  v2/
    runtime/
      store.js                 # SeatStore：顺序应用 WS patch、dirtySections 并集、切席全清
      scheduler.js             # 分级 rAF 调度（时钟/地图60Hz；活动面板100ms高速节流；低优图表5Hz）
      commands.js              # SeatCommand 派发状态机(idle/pending/accepted/rejected/unknown) + 预览 draftRev/AbortController
    shell/
      workspace.js             # WorkspaceState 三轴状态机、历史栈、键盘快捷键
      hud.js                   # 48px 顶栏态势带（4组块KPI + P0危机条 + 双人时钟投票）
      world_host.js            # 常驻地图与船坞全景保活宿主（零重建）
      outliner.js              # 300–336px 右侧上下分区（P0/P1/P2 + 对象检查器 + 44px 收折轨）
      bottom_bar.js            # 34px 底部历史导航、巨企 WorkContext 路径条与编年入口
    ui/
      tooltip.js               # 220ms 预览 + 点击/Alt 固定 + 160ms 移动宽限 + 3层防环因果栈
      primitives.js            # 共享静谧卡片、分段 Tab、生态安全带仪表、KPI 胶囊、Inline Fix 提示
      keyed_table.js           # 基于 Map<entityId, Element> 的键控表格引擎（解决 dom_morph 位置替换痛点）
      viz.js                   # 24px 迷你折线图、12–18px 2-band 地平线图、堆叠贡献条、现金流瀑布条
    shared/
      ship_workspace.js        # 统一 ShipWorkspace({mode:'design'|'inspect'|'refit'})：多甲板剖视/幽灵轮廓/爆炸图 + 宏块装配
      market_prices.js         # 14宗商品共享行情表（分类分组+图标+12期紧凑地平线图）
      finance_hall.js          # 共享国家银行、证券大厅与宪章谈判视图（取代旧 dialog）
    lord/                      # territory.js, court.js, doctrine.js, warroom.js, diplomacy.js, finance.js
    corp/                      # anchor.js, engineering.js, production.js, contracts.js, finance.js, jit_drawer.js
    legacy/                    # lord_adapter.js, corp_adapter.js（渐进切片迁移适配器，按域 feature flag 回退）
```

---

## 3. 核心交互机制、渲染与后端契约

### 3.1 高性能零闪烁渲染管线与 `dom_morph.js` 边界纪律
1. **状态严格顺序合并、绘制按脏段合并**（采自 Codex）：
   - 每条 WS `patch` 必须按到达顺序立即应用至 `SeatStore`：$S_n = P_n(\cdots P_1(S_0))$，$D = \bigcup_i \text{keys}(P_i.\text{sections})$，绝不丢弃任何状态跳变；`cmd_ack`、`【CLI同步】` 通知与瞬态事件逐条消费。
   - `scheduler.js` 在单次 `requestAnimationFrame` 内按层级调度：
     - **Tier 0（实时 ≤ 16ms）**：日期进度条、双人时钟按钮、用户点击与 `cmd_ack` 立即刷新、`WorldHost` 可见层；
     - **Tier 1（中频，高速 `speed >= 4` 下节流 `100ms`）**：当前激活工作区、顶栏 4 KPI、右侧 Outliner 与检查器（仅当 `panel.deps ∩ D ≠ ∅` 才调用 `update()`）；
     - **Tier 2（低频 `200ms / 5Hz`）**：Sparkline / 趋势图表与非关键统计条。
2. **绕开 `dom_morph.js` 位置比对与整棵 SVG 替换缺陷**：
   - 高频变动或可排序数据表（行星总表、14 宗商品、复式账本、在役舰队 SLA）使用 `keyed_table.js`（`Map<entityId, tr>` 按 ID 复用 DOM 行并仅更新变化叶节点文本/属性），排序或编辑时固定活跃行与滚动锚点。
   - Canvas、多甲板 SVG 画布（静态骨架 / 模块 / 选中高亮 / 预览四层分离 `<g>`）与活跃表单输入区独立挂载于 `morphHtml` 边界之外；监听 `compositionstart` / `compositionend` 保护中文输入法组合态，草稿按 `(roomId, seat, entityId, field)` 存内存。
3. **异步预览与切席隔离不变量**：
   - 调用 `/api/v2/*.preview` 或 `/api/v2/order.quote` 均附带递增 `draftRev` 与 `AbortController`；回包仅当 `(sessionEpoch, entityId, draftRev)` 三者全匹配才提交 UI；切换席位或房间时立即递增 `sessionEpoch`，清空 Store、Tooltip 栈、草稿和所有挂起回调。
   - 命令状态机 `idle → pending(nonce) → accepted | rejected | unknown`；断线时挂起命令转 `unknown`，重连后拉取快照核对状态，**严禁自动盲目重发**；UI 绝不乐观篡改经济余额。

### 3.2 生态直觉仪表 × 因果拆解 Tooltip × 主动修复（综合 Burns / Villareale / Springer / Lightbown）
- **什么直接画在主视层（Level 2/3 SA，Burns `[730]` + Endsley `[735]`）**：
  - 凡存在硬阈值/平衡约束的指标，直接在卡片/检查器顶部画 14px **生态安全带仪表**（绿区 / 警戒黄区 / 红线刻度 + 当前游标 + 下月预测虚线块）：`c_safe` 现金安全垫、直辖领地负载、舰船电力与散热平衡、MEL 维保覆盖率、7 车间瓶颈负载、星区物价波动。
  - 凡多期趋势（国库/现金/14 宗商品/8 期财报），行内右侧锚定 **`24px` 折线图**或 **`12–18px` 2-band 地平线图**（Heer `[706]` p.8–9）。
- **什么折叠进统一因果 Tooltip（Springer `[714]` + Villareale `[702]` + Anderson `[686]`）**：
  - 主面板彻底删除大段公式说明文字；凡带因果计算的指标/禁用按钮，统一通过 `data-explain-key` 挂载三段式因果卡：`① 当前总值与状态 → ② Why：正负因子分解水平条（右对齐等宽数字）→ ③ Why Not / How To Change：缺失前置条件 + 一键修复跳转按钮（Lightbown [733] p.48）`。
  - 触发状态机：`Idle → HoverPending(220ms) → Preview → Pinned(点击/Alt/中键固定，可选设置开启500ms自动锁定) → Child(160ms安全移动宽限，最大深度3层，>3层自动转右侧检查器)`；`Esc` 逐层弹出。
- **克制微反馈（Kao CHI '24 `[674]` p.9）**：
  - 严格禁止浮夸屏震、大面积霓虹闪烁与无关粒子（实证会降低掌控感 `-0.43`）；所有微动效限定在 `< 100ms` 即时按压态、按钮回执脉动、下单/签单简洁印章落印与数值变化 `300ms` 轻明度过渡。

### 3.3 三级告警与防疲劳契约（基于 Ruskin FAA `[664]` + Endsley `[735]`）
| 等级 | 语义与来源 | 视觉通道（色 + 形 + 文冗余） | 去重、合并与升级规则 |
|---|---|---|---|
| **P0 紧急阻断** | 服务端判定致命/立即介入危机（托管、叛乱最后通牒/爆发、虫潮破界、正在跳帮/海战、断供违约 `< 30` 日、现金破 `c_safe`） | 顶栏 P0 危机条 + 右栏顶格红底菱形 `⚠`（即使右栏收折 44px 仍常驻可见） | 按稳定 `alert.id` 去重；同根因派生多告警合并为 1 条摘要（如“3 艘舰缺合金停工”）；**前端绝不擅自暂停双人时钟**（服从服务端关键帧降速） |
| **P1 待决事项** | 需要玩家决策的活跃事项（未报价 RFQ、待议价路演、待签宪章、待表决议会法案、直辖超限、原型机 `needs_iteration`、零激活研发） | 左侧导轨琥珀计数角标 + 右栏 P1 折叠区琥珀三角 `▲`（按到期剩余天数排序） | 已读不等于已解决；剩余期限逼近阈值自动升级提示一次；点击直达 `{ domain, focus, lens }` |
| **P2 常规在途** | 全部 `SeatView.timed_ops`（勘探、殖民、建船、改装、探针、审计）与正常排产 | 右栏 P2 中性青/灰进度条（**严禁出现在导轨红点或顶栏红警！**） | 显示百分比、剩余天数与公平退费 `✕ 取消` 按钮，彻底清零原 `shipyardJobs.length` 骚扰红点 |

### 3.4 最小向后兼容 `SeatView` / `ui_ext` 增量契约（严格零前端数学 + 零隐私泄漏）
在现有 `SeatView.ui_ext`（Rust/Lua 席位隔离投影）中新增版本化只读段 `ui_ext["decision_v1"]`（旧存档/缺段自动优雅降级，隐藏对应微图/拆解入口而不报错）：
```json
{
  "hud_summary": {
    "pop_annual_growth_bp": 42,
    "total_military_persons": 148000,
    "monthly_net_cashflow": 312000,
    "c_safe_ratio_bp": 11850
  },
  "metrics": {
    "lord.tax_eff.planet_0": {
      "value": "68.0%",
      "as_of_day": 1420,
      "series": [[1080, 7400], [1110, 7100], [1420, 6800]],
      "factors": [
        { "label": "基础直辖税效", "display": "100.0%", "tone": "neutral" },
        { "label": "首都 3 跳衰减", "display": "-24.0%", "tone": "bad", "ref": "concept.hop_decay" },
        { "label": "已审计贪腐嫌疑", "display": "-8.0%", "tone": "bad" }
      ],
      "fix_action": { "label": "委派总督或分封贵族", "route": { "domain": "territory", "focus": { "kind": "planet", "id": "planet_0" }, "lens": "rule" } }
    }
  },
  "alerts": [
    {
      "id": "over_domain:empire_0",
      "level": 1,
      "group_key": "governance_domain",
      "title": "直辖领地超限 (4/2)",
      "due_day": null,
      "target": { "domain": "territory", "focus": { "kind": "planet", "id": "planet_3" }, "lens": "rule" },
      "explain_key": "lord.over_domain"
    }
  ]
}
```
**隐私与带宽硬护栏**：
1. 全部因子由 Rust/Lua 依据当前 `Seat` 权限生成；**严禁通过“总值 − 已公开因子 = 残差”反推对方机密**（如未授 `audit_right` 时，领主端绝不下发可反算巨企 `bom_cost_paid` 的拆分因子；未过 1 月审计延迟时，绝不下发总督贪腐因子）。
2. `series` 严格上限 **12 期**且**仅在月末结算变更**（日跳期间 `ui_ext` 不重传未变历史数组，确保普通日 WS 增量零膨胀）。
3. `sc-cli state` 复用同一份 `ui_ext["decision_v1"].alerts` 与 `hud_summary`，保证 Web UI 与无头 CLI 100% 同源告警与 KPI。

---

## 4. 关键决策日志（Decision Log）

1. **为什么保留零构建原生 ESM + CSS `@layer`，而不迁移 React/Vite？**
   - 保持本仓库 Rust + `node --check web/js/*.js` + Tauri 零构建极速迭代优势；真实瓶颈是单体架构、缺乏脏段调度与 `dom_morph.js` 被误用于大表/SVG，而非缺少虚拟 DOM 框架。
2. **为什么选 `6` 域对称导航 + `4` 枚顶栏 KPI，而不是 3 KPI 或 8 域？**
   - 依据 Johnson `[728]` p.125–126（工作记忆 `4 ± 1`）与 Chen `[682]` p.9（视图增多拉长任务时间），4 枚组块 KPI 能在不挤爆 1280px 顶栏的前提下覆盖经济/人口或产线/军事或商机/约束红线四维；6 域把领主 `社科思潮` 和巨企全舞台 `舰船设计院` 独立出充足空间。
3. **为什么默认“点击/按键固定 Tooltip”而非“悬停 450ms 自动锁定”？**
   - 高密度策略数据表与星图上鼠标频繁划过指标，默认自动锁定容易黏住遮挡点击；点击/`Alt`/中键锁定 + 160ms 移动安全三角宽限（并给喜欢自动锁定的老玩家留一个设置开关）最兼顾新手与速通老手。
4. **为什么旧 `bpDraft` 造船数据不自动迁移到新多甲板格式？**
   - 采纳 Codex 谨慎边界：不同蓝图底层数据契约（旧槽位 vs 宏块 vs 多甲板）存在语义差异，未证明 100% 无损转换前由只读/兼容适配器承接历史存档，新造蓝图统一走 `ShipWorkspace`。
5. **为什么首个垂直切片选领主“直辖超限 → 星图定位 → 行星治理 → 分封/委任 → 因果解释”？**
   - 单条 30 秒真实决策链即可闭环验证全部新基建：`WorldHost` 永驻、三轴 `Workspace`、`ui_ext` 告警与因果 Tooltip、键控局部更新、`SeatCommand` 同步与 `sc-cli` 一致性。

---

## 5. 待 Stage 5 红队猛攻的已知开放风险

1. **`ui_ext["decision_v1"]` 增量传输与 `diff_seat_views` 粒度风险**：当前 `SeatView` 脏段差分以整个 `"ui_ext"` 为粒度——如果某条日跳变化的 `alert` 与 12 期 `series` 放在同一个 `"ui_ext"` key 下，日跳告警变动是否会连带把所有 12 期历史曲线重新序列化下发？
2. **共享 `ShipWorkspace` 统一 4 套现有造船/改装模块的实际复杂度风险**：`corp_lego_ui.js`（1,550 行）、`ship_multideck_designer_ui.js`（762 行）、`ship_cutaway_tabs_ui.js`（1,772 行）与旧 `bpDraft` 背后对应的后端命令与预览端点并不完全相同（`design_macro_block_blueprint` vs `design_multi_deck_blueprint` vs `refit_ship_interior_fit_out`），强行合进一个组件是否会变成新的 3,000 行巨石？
3. **1280×720 顶栏 4 KPI + P0 危机条 + 双人时钟投票 + 倍速段 + 菜单的真实像素宽度溢出风险**：在 1280px 宽屏下，如果双人在线（带双方倍速投票、速度不一致提示胶囊、5 个倍速按钮、`+1日/+1月`、4 枚带 24px Sparkline 的 KPI 和 P0 危机条），48px 单行顶栏是否已经物理算爆？
4. **双席位新手引导（`lord_tutorial.js` / `corp_tutorial.js`）在新壳下的定位与防失步风险**：新壳有右栏收折、侧滑抽屉和透镜切换，现有基于 CSS 选择器高亮的 `tutorialSpotlight` 极易在迁移期指空或被 `z-index` 遮挡。
5. **渐进迁移期的 `legacy_adapter` 双轨共存与事件委托冲突风险**：在 Phase 1–2 期间，新外壳与尚未拆完的旧 `lord_ui.js` / `corp_v2_ui.js` 子页面混跑，如何防止全局键盘快捷键、旧样式 `.v2-*` 命名冲突与重复 WebSocket 渲染？
