# StarCompany 全量 UI 重构硬化架构定稿（领主 Lord × 巨企 Corp）

> **流程审计**：`tri-party-design` (`standard` + `lit=local` + `review=on`) · Party A（Host）+ Party B（Codex `gpt-6.3-astra`，Wave 1 盲写 `effort=medium` + Wave 2 盲红队 `effort=high`）· 本地 Paperca 馆藏原文核验（12 部设计/可视化/游戏 UX 专著 + 11 篇高引 OA 论文 `[Full-Text Verified]`）。  
> **状态**：**已闭环双方全部 6 项独立 `BLOCKER`、9 项 `MAJOR`、3 项 `MINOR` 缺陷**，可直接作为 Phase 0–3 工程实施蓝图。

---

## 1. 红队审查闭环矩阵（Review Closure Matrix）

| ID (来源) | 严重度 | 缺陷核心 | 闭环状态 | 最终硬化方案（已集成至正文） |
|---|---|---|---|---|
| **B1 / BLOCKER-A1** (双命中) | **BLOCKER** | `projection.rs:6384` 与 `room.rs:173` 对 `ui_ext` 按整张顶层表粗粒度差分，日变动告警与 12 期历史混装会打爆 `100×` 带宽 | **Accepted & Fixed** | 改为在 `SeatView` 新增两个独立顶层 `#[serde(default)]` 强类型段：`hud_pulse`（高频 KPI+告警，`<1.5KB`）与 `history_series`（仅月末变更，日跳 **0 字节**）；实体级因果明细改为按需只读端点 `POST /api/v2/explain`，`sc-cli` 与 Web 共享强类型。 |
| **B2** (Codex) | **BLOCKER** | 全局 `swapDirtySet()` 在节流跳过后清空脏集，随后暂停会导致更新永久丢失；后台标签 `rAF` 暂停会卡死消费 | **Accepted & Fixed** | 废除全局脏集清空，改用**每段单调版本号 `sectionVersions` + 每消费者独立 `lastRenderedVersions` + 尾沿定时器**；仅成功绘制后推进消费者版本，切回/恢复可见/快照替换即触发版本核对；WS 状态合并与命令超时严格脱离 `rAF`。 |
| **B3** (Codex) | **BLOCKER** | 仅校验 `(sessionEpoch, entityId, draftRev)` 无法防御期间 CLI 占坞/月结/Lua 热重载造成的旧报价失效，且未逐端点核验原子锁价能力 | **Accepted & Fixed** | 源码核实 `StartShipBuild` 已原生支持 `expected_quote_hash`（`types.rs:4299`，失配返 `QuoteStale` 零副作用拒单），`AcceptOffer` 支持 `quote`；其余 5 个 `.preview` 均为只读参考预演。建立**逐端点契约表**（§3.3），草稿/依赖段/Lua 版本任一变动即标过期并要求重新报价确认。 |
| **B4** (Codex) | **BLOCKER** | `ship_cutaway_tabs_ui.js:19-26` 按 `role` 存状态，同席位切房存在同 ID 舰船污染与延迟回包串态风险 | **Accepted & Fixed** | 所有状态、缓存、历史、草稿、Tooltip、异步预览与 `WorldHost` 实例严格归属 **`(roomId, seat, sessionEpoch)`**；切房、切席、回滚或连接代际失效时**同步全量销毁**并递增 `sessionEpoch`；`WorldHost` 仅在同一有效会话内跨域保活。 |
| **B5** (Codex) | **BLOCKER** | 因果因子与安全带 DTO 缺少可绘制数值/量纲/阈值，迫使前端解析字符串或虚构阈值 | **Accepted & Fixed** | 后端投影显式提供 `unit`、`scale`、`composition_kind`、`value_num`、`bands`、`markers`、`availability`（§3.5）；前端只做纯屏幕坐标线性映射，不可用时隐藏图形，严禁虚构零值或前端外推预测。 |
| **M1 / BLOCKER-A2** (双命中) | **BLOCKER** | `1280×720` 下 48px 顶栏物理宽超 1,400px 必爆，且设计院左中右三栏与“最大双栏”自相矛盾 | **Accepted & Fixed** | P0 危机移出顶栏改为仅 `P0>0` 出现的 **28px 纤薄危机丝带** + 右栏收折 44px 常驻红菱形；`<1520px` 隐藏 KPI 行内微图、`<1440px` 收敛单步菜单，1280px 顶栏实算总宽 `<= 1,054px`；设计院 `<1600px` 严格双栏（中画布 + 右侧可切「部件库⇄遥测」单栏），`>=1600px` 展开三栏。 |
| **M2 / BLOCKER-A3** (双命中) | **BLOCKER** | 现有 3 套造船/改装模块后端模型与端点完全异构（16 宏格 `/ship_layout.preview` vs 60 立体格 `/ship_deck.preview` vs 现役改装 `/ship_refit.preview`） | **Accepted & Fixed** | 拆为薄壳 `ShipStudioShell`（只管导航/布局/生命周期）+ 4 个按 `modelKind` 显式路由的独立引擎（`MultiDeckEditor` / `MacroLayoutEditor` / `RefitEditor` / `LegacyBlueprintViewer`），每模块 `<600` 行，禁止跨模型自动迁移草稿。 |
| **M3** (Codex) | **MAJOR** | 稳定 `id` 无法区分危机“解除后再发”，也无法抑制无需干预的骚扰告警（如自动海战/短暂波动） | **Accepted & Fixed** | 后端 `alerts` 增补 `episode_id`、`intervention_required`、`severity`、`group_key`、`escalation_stage`、`handled_state`；区分持续态势与瞬态升级事件，取消未核验的硬编码 `<30日` 阈值，前端 P0 永不擅自投双人暂停票。 |
| **M4** (Codex) | **MAJOR** | 竣工仪式用 `dialog.showModal()` 会把 HUD、P0 与联机时钟锁成 inert 不可交互 | **Accepted & Fixed** | 竣工交付仪式改为**可关闭/可回看的非模态浮层**；仅极少数不可逆高危确认使用 `<dialog>`，且内部实时展示当前日期与目标有效性、状态失配自动禁用提交。 |
| **M5 / MAJOR-A4** (双命中) | **MAJOR** | HTML `<link>` 加载的旧 CSS 不在任何 `@layer` 内会压死新样式，且 `!important` 在分层中优先级反转，全局 `reset` 会伤及 V1 | **Accepted & Fixed** | `index.html` 对 V2 改为单一入口 `web/css/entry_v2.css`，首行声明 `@layer legacy, reset, tokens, themes, base, primitives, layout, domains, states;` 并用 `@import url(...) layer(legacy)` 装入旧表；审计清除旧表 `!important`；新 reset 与变量严格限定在 `.sc-v2-root` 作用域；每域强制单一事件委托所有者与对称 `dispose()`。 |
| **M6** (Codex) | **MAJOR** | Tooltip 同时塞入预览、导航、修复按钮违反 WAI-ARIA，且点击 KPI 同时跳域与固定解释冲突 | **Accepted & Fixed** | **彻底解耦**：① 普通悬停 Tooltip 严格只读无焦点（`220ms` 延迟，单层）；② 可交互因果解释改为独立 `?` 按钮/点击词条打开的**可聚焦非模态解释浮层 / 右侧检查器**（完整焦点管理与 `Esc` 归还）；修复按钮默认只做导航定位，涉及花钱/不可逆操作必须走正常确认流。 |
| **MAJOR-A5 & m3** (双命中) | **MAJOR** | `lord_tutorial.js` / `corp_tutorial.js` 与后端 `target_tab` 绑定旧标签 ID 与易失效 CSS 选择器 | **Accepted & Fixed** | 建立稳定 `data-tutorial-target` 注册表 + 旧 `target_tab` 别名兼容映射；聚焦前先自动路由并展开对应透镜/抽屉再等待挂载，挂载失败提供跳过与重播兜底。 |
| **MAJOR-A6 & 裁剪** (双命中) | **MAJOR** | 巨企“双锚点（船坞全景 ⇄ 商路图）”同时常驻既增加资源成本又与「产线与船坞」语义重复 | **Accepted & Fixed** | 双席位统一以**星海星图**作为唯一常驻 `WorldHost` 锚点；`corp_v2_scene.js` 回归「产线与船坞」顶部紧凑实景视窗，点击在建泊位联动右侧检查器，零重复入口。 |
| **MAJOR-A7** (Party A) | **MAJOR** | `Alt+←/→` 在 macOS/浏览器会触发页面后退把玩家踢出联机房 | **Accepted & Fixed** | 改用 `[` / `]` 做对象历史后退/前进，`\` 折叠右栏，`1–5` 倍速，`Space` 暂停/继续，`Esc` 逐层退栈；所有单键经 `isEditableTarget` + `ev.isComposing` 双重门控。 |
| **M7 & 裁剪项** (Codex) | **MAJOR** | 缺完整四阶段迁移合同、过度引入 2-band Horizon / 3 层自动锁 Tooltip / 爆炸图 / 全局 `pinned`；且 `node --check a.js b.js` 在 Node v24 静默漏检 | **Accepted & Fixed** | 收敛 MVP（首版删去 2-band Horizon、3 层自动锁安全三角、3D 爆炸图与全指标月度预测；`pinned` 限缩在蓝图与外交对比）；补齐四阶段基线→领主切片→巨企切片→全域收口门禁；语法门禁改为 `find web/js -name '*.js' -print0 \| xargs -0 -n1 node --check` + ESM 导入冒烟。 |
| **m1, m2 & 文献降级** (Codex) | **MINOR** | 历史栈缺 `subtab`；装饰 Hairline 与控件边界混用 `3:1`；Chen/Johnson/Heer 论文数值被过度包装为铁律 | **Accepted & Fixed** | 历史栈保存完整 `{ domain, subtab, focus, lens }`（实体删除回退父列表并提示）；对比度按文本 `>=4.5:1` / 控件与数据图形 `>=3:1` / 装饰线独立分类并在两套主题合成底色实测；4 KPI / 6 域 / 24px 明确标注为**文献启发的待实测设计假设**。 |

---

## 2. 统一目标架构（空间骨架、信息架构与双主题设计体系）

### 2.1 桌面空间骨架与响应式像素契约（`1280×720` – `2560×1440`）

```text
┌───────────────────────────────────────────────────────────────────────────────────────────────┐
│ [48px 顶栏态势带 Top Command Bar · z:30]                                                       │
│ [席位徽记·名称·连线 160px] | [4枚组块KPI 416~540px] | [日期·双方投票·倍速 310px] | [切席·菜单 120px] │
├───────┬──────────────────────────────────────────────────────────────────────┬────────────────┤
│ 64px  │ [可选 28px P0 紧急危机丝带 · 仅 P0>0 出现，不挤顶栏]                   │ 300–336px      │
│ 左侧  │ [34px 紧凑对象眉带：面包屑 / 观察透镜 Lens / 本域主操作]                │ (编辑态收为44px │
│ 6域   │──────────────────────────────────────────────────────────────────────│  P0菱形常驻)   │
│ 指挥  │                                                                      │ ┌────────────┐ │
│ 导轨  │          主舞台 Main Stage + 常驻世界 WorldHost (z:0 / z:10)          │ │P0 紧急阻断  │ │
│ (z:20)│  · 空间域：WorldHost 星图全屏直显（零 destroyMap 重建）                │ │P1 待决事项  │ │
│       │  · 政经/产线域：有界工作区（取消大 Hero 图，最大双栏 Master-Detail）   │ │P2 在途工单  │ │
│ [1]   │  · 工作室域：舰船设计院 / 3D星球（右栏自动收折 44px，                  │ ├────────────┤ │
│ [2]   │    <1600px 画布+单侧可切工具栏，>=1600px 三栏）                        │ │当前对象     │ │
│ [3]   │                                                                      │ │检查器 /     │ │
│ [4]   │                                                                      │ │因果解释面板 │ │
│ [5]   │                                                                      │ │(Inspector) │ │
│ [6]   │                                                                      │ └────────────┘ │
├───────┴──────────────────────────────────────────────────────────────────────┴────────────────┤
│ [34px 底栏 · z:20] [← → 对象历史 ([ / ])] | [巨企非线性任务路径 / 领主焦点快捷] | [📖 教学] [📜 编年] │
└───────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **`1280×720` 顶栏实算宽与折叠顺序**：
  - `1280px` 默认：`身份 160px + 4 KPI(紧凑主值+涨跌下划线 4×104=416px) + 时钟投票与倍速 310px + 切席与菜单 120px + 间距 48px = 1,054px <= 1,280px`（富裕 `226px` 零溢出）；
  - 优先保底序列（极窄或长国名时）：**P0 危机丝带（独立行永不挤） > 生效倍速与双方就绪暂停 > 4 主 KPI 主值 > 切席/菜单**；`<1520px` 隐藏顶栏 KPI 行内 24px Sparkline，`<1440px` 把 `+1日/+1月` 收进暂停态紧邻按钮，双人倍速不一致详情进时钟只读气泡。
- **Z-Index 与模态契约**：`--z-world: 0` < `--z-stage: 10` < `--z-chrome: 20` < `--z-hud: 30` < `--z-drawer: 40`（编年、JIT 核价滑出层、可聚焦因果解释浮层） < `--z-tip: 50`（只读 Tooltip 与教学高亮） < `--z-toast: 60`（操作回执与非模态竣工仪式）。
  - 彻底删除旧版 5 个业务浏览 `<dialog>`（`3D星球`、`贵族名册`、`证券大厅`、`国家银行`、`可工作人口`）；竣工交付仪式改非模态可回看通知；`<dialog>` 仅用于极少数不可逆高危确认，且内部实时展示日期与目标有效性、不自动投暂停票。

### 2.2 三正交工作区状态模型与完整会话生命周期
```js
SessionScope = { roomId, seat, sessionEpoch } // 切房/切席/回滚/代际失效立即递增并全量销毁旧态

WorkspaceState = {
  domain,                                   // 6 个一级域
  subtabByDomain: Record<string, string>,   // 记忆各域最近二级页
  focus: { kind, id } | null,               // 当前对象（含 kind 防跨类 ID 撞车）
  lens: string | null,                      // 当前观察透镜
  history: Array<{ domain, subtab, focus, lens }>, // 完整可解析路由栈，支持 [ / ] 切换
  historyIdx: number,
  drawer: null | 'chronicle' | 'jit_quote' | 'explain_panel',
  rightCollapsed: boolean,                  // 工作室模式自动收折为 44px P0 态势轨
  viewport: { mapCam, deckLayer },          // 仅在同一 SessionScope 内持久化
}
```
*(说明：局部双对象对比 `pinned` 仅在「蓝图/改装对比」与「列强外交对比」按需实现，不作全局强制负担。)*

### 2.3 太空领主 (`Seat::Lord`) 6 域完整信息架构
- **顶栏 4 枚组块 KPI**（待 Phase 0/1 实测验证；全部由 `SeatView.hud_pulse` 后端直出，彻底删除 `v2_client.js:822-836` 客户端汇总）：
  1. `皇家国库`（余额 + 月净收支；`>=1520px` 附 24px 12 月折线）
  2. `可工作人口`（总数 + 后端加权年化增速%）
  3. `军力与舰队`（在役战舰/编队 + 后端汇总总兵员）
  4. `直辖负载`（`used/limit` 生态进度条，超限高亮）
- **6 大主域**：
  1. **星海疆域 (`territory`)**：常驻星图（5 互斥主图层：`势力 / 治理 / 跳数税衰 / 战区封锁 / 资源商路`）+ 统一行星地址 `planet/:id` 与 5 透镜（`orbit 轨道` · `surface 3D地貌` · `district 区划基建` · `economy 11行业` · `rule 治理与矿权`）+ 可切换行星总表。彻底合并原 3 套星球入口。
  2. **皇家朝廷 (`court`)**：① `内廷与议会`（王座内阁、1A 议会法案与党鞭） ② `封臣、贵族名册与审计`（吸收原贵族弹窗；总督留存滑块、反腐审计、远洋行商皇状） ③ `叛乱监控与地方船厂`。
  3. **社科思潮 (`doctrine`)**：① `四层主体思想与政令` ② `社科院调研与试点` ③ `皇家商议厅与文明飞升`（将 `lord_institution_ui.js` / `lord_society_ui.js` 纳入统一 Token，保留独立大舞台）。
  4. **军务战区 (`warroom`)**：① `皇家舰队与和平7模式`（编队、4 局势预设） ② `单舰剖面与改装`（进入共享 `ShipStudioShell` → `RefitEditor`） ③ `陆军、跳帮与单兵战甲` ④ `军购招标与路演展厅`（RFQ、3 轮议价、蓝图库）。
  5. **列强外交 (`diplomacy`)**：① `多极列强矩阵`（主从双栏 + 局部双国对比 + `TradePact`） ② `虫潮危机与残骸克制情报` ③ `深空野生势力`。
  6. **财政金融 (`finance`)**：① `国库收支与税关`（SFC 现金流分栏、人头税、11 行业税率、关税） ② `人口民生拆解`（吸收原人口弹窗） ③ `银行、证券与巨企宪章`（吸收原银行/证券弹窗） ④ `14 宗商品物价`（共享 `market_prices.js`）。

### 2.4 国家垄断巨企 (`Seat::Corp`) 6 域完整信息架构
- **顶栏 4 枚组块 KPI**（全部由 `SeatView.hud_pulse` 后端直出）：
  1. `公司现金 / c_safe`（现金 + 相对 `c_safe` 安全带生态进度条）
  2. `船坞泊位负载`（3 级船坞在建/总泊位 + 车间瓶颈指示）
  3. `活跃商机与交付`（开放 RFQ + 待议价路演 + 在途交付批）
  4. `月度 SLA 净毛利`（SLA 营收 − 零件维保净额 + 托管警示）
- **6 大主域**：
  1. **星区商路 (`starmap`)**：与领主共享同一 `WorldHost` 常驻星图锚点（矿脉分布、矿权拍卖、自采矿区、自营商船队航线）。
  2. **工程研发 (`engineering`)**：① `七大领域专注与 FoM`（预算占比条 + 后端下发专注度天花板 `Gen.2–Gen.6` 刻度 + 民间创新气候） ② `物理探针与台架试车`（Q30 拟合曲线、试车台与 Duane 曲线、单兵战甲研造） ③ `专利交易所与 10 部件商`（15%–45% 参股共生面板 + 断供告警）。
  3. **舰船设计院 (`ship_studio`)**：全舞台共享 `ShipStudioShell`（右栏自动收折 44px；`<1600px` 画布 + 右侧可切「部件库⇄遥测」单栏，`>=1600px` 三栏）按蓝图 `modelKind` 分发至 `MultiDeckEditor`（主推 1–4 层立体甲板，当前甲板实体化 + 非截获点击的幽灵外层轮廓 + 深核格直达） / `MacroLayoutEditor`（宏块兼容模式） / `LegacyBlueprintViewer`（旧槽位只读兼容）；底部直接发起 `向领主路演` 或唤出**右侧滑出 JIT 核价抽屉（不跳页）**。
  4. **船坞与产线 (`production`)**：顶部嵌入紧凑 `corp_v2_scene.js` 实景干船坞视窗（点击在建船直接选中至右侧检查器）+ ① `三级总装船坞泳道`（JIT 锁料 PO `收/途/待` 进度与封存/复工） ② `七大组件车间泳道`（专精/柔性/OEM 模式与 FIFO 排期）。
  5. **合约与维保 (`contracts`)**：① `军购招标与路演议价`（领主 RFQ、3 轮议价、62% 原型海试） ② `行商、勘探与地方竞品` ③ `在役舰队 SLA 与改装大修`（SLA 净毛利表、MEL 维保折损、非龙骨轮改 vs 干坞大改差量报价 → 一键进 `ShipStudioShell/RefitEditor`）。
  6. **财报与实业 (`finance`)**：① `穿透损益与 c_safe 护栏`（近 8 期损益 + 24px 走势图、`c_safe` 生态仪表、应付分红/托管、经营信条） ② `银行、证券与帝国宪章`（吸收原金融弹窗） ③ `国内实业并购、舰城与 14 宗物价`。
- **底部非线性任务路径栏（34px）**：`部件 → 试车 → 蓝图 → 路演/报价 → 备料 → 排产 → 交付 → 维保`，由 `WorkContext = { componentId?, blueprintId?, orderId?, shipId?, opId? }` 驱动，允许从 RFQ 招标或老船大修任意节点反向切入，绝不假设单向线性流程。

### 2.5 功能模式共享 × 感知皮肤隔离的 CSS `@layer` 与模块化架构
- **单一 CSS 入口 `web/css/entry_v2.css`**（彻底杜绝未分层 `<link>` 压死新规则与 `!important` 反转）：
  ```css
  @layer legacy, reset, tokens, themes, base, primitives, layout, domains, states;
  @import url("./imperial.css") layer(legacy);
  @import url("./corp_v2.css") layer(legacy);
  @import url("./lord_institution.css") layer(legacy);
  @import url("./vanguard_wargear.css") layer(legacy);
  /* 逐域迁完即删除对应 legacy @import 与旧表内全部 !important */
  ```
- **作用域与暗色可读性硬标准**（受 Ware `[727]` / Beier `[723]` / Karunathilaka `[670]` / Munzner `[732]` 启发）：
  - 新 `reset` 与 Token 严格挂载在 `.sc-v2-root`，零污染 V1；
  - 表面以 4 档低饱和深色明度阶差（避开 `#000` 纯黑光晕与高饱和纯蓝/纯红像差重影）替代满屏霓虹发光边框；
  - 正文与 11–13px 数据表禁用细体（`<400`）、压缩窄体与衬线体，统一高 x-height 无衬线 + `font-variant-numeric: tabular-nums`；领主衬线体（`--font-display`）仅限 `>=16px` 标题与印章；
  - 对比度分四类实测（在两套主题真实合成底色上）：正文 `>= 4.5:1`、数据图形与必要控件边界 `>= 3:1`、纯装饰 Hairline 独立控低不抢焦点、状态色一律叠加形状/文字冗余（`⚠ / ▲ / ✓ / ●`）。
- **零构建原生 ESM 模块地图**：
  ```text
  web/js/
    v2_client.js                       # 薄启动/连接协调器（大厅 + WS/HTTP + 会话生命周期管理）
    v2/
      runtime/
        store.js                       # SeatStore：顺序应用 patch、每段单调版本号 sectionVersions
        scheduler.js                   # 分级调度：每消费者 lastRenderedVersions + 尾沿刷新（脱离 rAF 消费）
        commands.js                    # SeatCommand 生命周期(idle/pending/accepted/rejected/unknown) + 预览新鲜度契约
      shell/
        workspace.js                   # WorkspaceState、完整历史栈、统一快捷键([/] \ 1-5 Space Esc)与输入门控
        hud.js                         # 48px 顶栏 + 28px 按需 P0 危机丝带 + 双人时钟
        world_host.js                  # 单一星图常驻宿主（严格绑定 SessionScope）
        outliner.js                    # 300–336px 右栏上下分区 + 44px 收折态势轨
        bottom_bar.js                  # 34px 底栏（历史、巨企 WorkContext 路径、教学/编年）
        tutorial_bridge.js             # 稳定 data-tutorial-target 注册表 + 旧 target_tab 别名兼容
      ui/
        tooltip.js                     # 只读无焦点悬停 Tooltip（220ms 单层）
        explain_panel.js               # 可聚焦非模态因果解释浮层/检查器（按需拉取 /api/v2/explain）
        primitives.js                  # 静谧卡片、分段 Tab、生态安全带仪表、KPI 胶囊、Inline Fix 导航按钮
        keyed_table.js                 # 面向高频排序/编辑大表的 Map<entityId, Element> 键控更新器
        viz.js                         # 24px 迷你折线图、水平堆叠因子条、现金流分栏条（MVP 砍掉 2-band Horizon）
      shared/
        ship_studio_shell.js           # 薄壳（<300行）：布局、选船/选蓝图、遥测栏、右侧滑出 JIT 抽屉
        ship_multideck_engine.js       # /api/v2/ship_deck.preview（1–4层 6/18/36/60格）
        ship_macroblock_engine.js      # /api/v2/ship_layout.preview（6/9/12/16宏格兼容）
        ship_cutaway_inspector.js      # /api/v2/ship_refit.preview（现役单舰战损/跳帮/舰城/换装，按席位隔离）
        ship_legacy_viewer.js          # 旧 bpDraft 只读兼容适配器（禁自动迁移）
        market_prices.js               # 14宗商品共享行情表（分类分组+图标+12期普通迷你折线）
        finance_hall.js                # 共享银行/证券/宪章视图（取代旧 dialog）
      lord/                            # territory.js, court.js, doctrine.js, warroom.js, diplomacy.js, finance.js
      corp/                            # starmap.js, engineering.js, production.js, contracts.js, finance.js, jit_drawer.js
      legacy/                          # lord_adapter.js, corp_adapter.js（单委托所有者 + 对称 dispose() + 按域 feature flag）
  ```

---

## 3. 核心数据流、交互不变量与后端权威契约

### 3.1 版本化消费者渲染管线（根治丢帧、背景停摆与 `dom_morph` 盲区）
1. **消费与绘制彻底解耦**：
   - WS 收到 `patch` 时，**直接在 `onmessage` 中按到达顺序立即合并状态并递增段版本号**（绝不依赖后台可能暂停的 `rAF`）：
     ```js
     onPatch(msg) {
       applyInWireOrder(store, msg);                  // S_n = P_n(...P_1(S_0))
       for (const key of msg.dirty_sections || Object.keys(msg.sections || {})) {
         store.bumpVersion(key);                      // 单调递增，永不清空
       }
       consumeTransientEvents(msg.events);            // 逐条处理 cmd_ack / 【CLI同步】 / 瞬态升级事件
       scheduler.notifyChanged();                     // 触发前景 rAF + 高速尾沿 timer
     }
     ```
   - 每个可见消费者 `panel` 声明依赖段集合 `deps` 并维护私有 `lastRenderedVersions: Map<section, number>`；仅当 $\exists k \in \text{deps}: \text{store.version}(k) > \text{panel.lastRendered}(k)$ 才渲染，且**仅在绘制成功完成后**写回 `panel.lastRendered(k) = store.version(k)`。
   - **尾沿刷新保证**：高速运行（`speed >= 4`）下 Tier 1（工作区/KPI/Outliner）采用 `100ms` 节流并必挂尾沿 `setTimeout`；即使第 20ms 收到更新后立即暂停，第 100ms 尾沿仍 гарантировано 补绘；切回隐藏面板、恢复窗口可见性或收到全量快照立即比对版本号刷新。
2. **局部边界与输入零打断**：
   - 排序/编辑中的高频大表（行星表、在役舰队 SLA、账本）由 `keyed_table.js` 按 `entityId` 复用行并只改叶节点（规避 `dom_morph.js:60-105` 位置替换），编辑期间冻结行序与滚动锚点；
   - Canvas、多甲板 SVG（静态骨架/模块/选中/预览四 `<g>` 分层，幽灵外层 `pointer-events: none` 不截获点击）与表单输入区位于 `morphHtml` 边界外，叠加 `compositionstart/end` 中文输入法保护与按 `(roomId, seat, sessionEpoch, kind, id, field)` 隔离的内存草稿。

### 3.2 权威预览、交易报价与命令一致性契约（逐端点实证表）

| 端点 / 通道 | 用途与模式 | 依赖权威状态版本 | 过期判定与交易提交规则 |
|---|---|---|---|
| `POST /api/v2/order.quote` | 船坞 JIT 锁料核价 | `day`, `lua_revision`, `markets`, `corp` | 服务端返回绑定 `quote_hash`；提交 `StartShipBuild { expected_quote_hash }` 时服务端原子校验，失配返回 `QuoteStale` 零副作用拒绝；前端若检测到上述依赖段版本变化，立即标灰提交按钮并提示「行情/泊位已变，点击刷新报价」。 |
| `SeatCommand::AcceptOffer` | 证券大厅股权/税收权交易 | `fiscal`, `day` | 绑定服务端 `quote` 标识；依赖段变化自动标过期强制重选。 |
| `POST /api/v2/ship_deck.preview` | 多甲板 1–4 层设计预演 | `draftRev`, `lua_revision`, `patent_ecosystem` | 只读参考预演；每次编辑递增 `draftRev` 并 `AbortController` 取消前次请求；仅 `(sessionEpoch, entityId, draftRev)` 匹配才渲染；提交 `DesignMultiDeckBlueprint` 由后端规则最终复验。 |
| `POST /api/v2/ship_layout.preview` | 宏块蓝图预演 | `draftRev`, `lua_revision`, `corp` | 同上（只读参考，独立于多甲板模型，严禁混用草稿）。 |
| `POST /api/v2/ship_refit.preview` | 现役单舰进港改装差量预演 | `draftRev`, `day`, `military`, `corp` | 同上；提交 `RefitShipInteriorFitOut` 由后端实时校验港口未封锁与余额。 |
| `POST /api/v2/component.preview` & `/blueprint.preview` | 部件原型与旧蓝图预演 | `draftRev`, `lua_revision`, `corp` | 同上（只读参考，受 `sessionEpoch` 隔离）。 |
| `POST /api/v2/explain` *(新增只读)* | 任意实体/指标因果明细按需查询 | `day`, `seat`（鉴权隔离） | 按 `(sessionEpoch, kind, id, day)` 短缓存；只返回当前席位有权看到的因子，严禁残差反推对方机密。 |

- **命令生命周期**：`idle → pending(nonce) → accepted | rejected | unknown`；断线时挂起命令置 `unknown`，重连核对快照后提示用户确认，**绝不盲目自动重发**；UI 严禁乐观修改金钱/库存余额；`【CLI同步】` 事件单独标识来源，不触发本地重发。

### 3.3 后端强类型增量投影契约（拆段防重传 + 完备可绘制数值）
在 `SeatView`（`crates/sc-core/src/v2/projection.rs`）上新增两个独立顶层 `#[serde(default)]` 字段，并在 `diff_seat_views` 与 `extract_dirty_sections` 中**分别注册独立脏段键**（旧客户端/存档 100% 向后兼容；`sc-cli state` 直接复用编译期强类型）：

1. **高频轻量段 `hud_pulse`（`< 1.5KB`，仅内容变化时下发）**：
   - `kpis: Vec<ViewHudKpi>`（4 枚权威指标：`id`, `label`, `value_text`, `delta_text`, `tone`, `gauge: Option<ViewGaugeSpec>`, `explain_ref: Option<ExplainRef>`, `route_target`）——彻底取代 `v2_client.js:822-836` 的客户端人口/兵员/税计算。
   - `alerts: Vec<ViewAlertItem>`：`{ id, episode_id, severity: P0|P1, intervention_required: bool, group_key, escalation_stage: u8, handled_state, title, due_day: Option<u64>, target: ViewRouteTarget, explain_ref }`。
     - **P0** 仅限 `severity == P0 && intervention_required == true`（同 `group_key` 由后端合并为单条摘要；已处置/无需干预不占 P0；危机解除后再发递增 `episode_id` 重新触发）；**P1** 为待决事项；**P2** 直接复用现有 `SeatView.timed_ops`（永不打红点）。
     - 瞬态升级提醒随 WS `events` 逐条送达，保证 `100×` 倍速不漏跨窗升级。
2. **低频月末段 `history_series`（严格仅在 `day % 30 == 0` 月结更新，普通日跳 0 字节传输）**：
   - 仅保留顶栏 4 KPI（12 期）、14 宗星区商品均价（12 期）、巨企损益与 SLA 毛利（8 期）的紧凑 `[day, value_num]` 整数序列 + `unit` + `availability`。
3. **可绘制图形数值规范 `ViewGaugeSpec` & `ViewExplainResponse`（消灭隐藏前端数学）**：
   ```json
   {
     "availability": "ok",
     "unit": "Cr",
     "scale": { "min": 0, "max": 200000 },
     "value_num": 118500,
     "composition_kind": "constraint",
     "bands": [
       { "from": 0, "to": 68000, "tone": "danger" },
       { "from": 68000, "to": 100000, "tone": "warn" },
       { "from": 100000, "to": 200000, "tone": "good" }
     ],
     "markers": [{ "value": 100000, "label": "c_safe" }],
     "factors": [
       { "label": "6月固定运维", "value_num": 42000, "display": "42.0k Cr", "tone": "neutral" },
       { "label": "研发安全备付", "value_num": 26000, "display": "26.0k Cr", "tone": "neutral" }
     ],
     "fix_route": { "domain": "finance", "subtab": "filings", "focus": null, "lens": null }
   }
   ```
   - `availability != "ok"` 时直接隐藏对应图表/安全带，**严禁虚构零值、解析 `%` 字符串或前端线性外推预测**。

### 3.4 只读 Tooltip × 交互式解释面板 × 克制微反馈
- **只读 Tooltip（`ui/tooltip.js`，WAI-ARIA Tooltip 规范）**：纯只读、无内部按钮、无焦点捕获、`220ms` 悬停触发、仅单层，展示简明定义或 2–3 行关键摘要。
- **交互式因果解释面板（`ui/explain_panel.js`）**：点击任意指标旁的 `?` 按钮或可解释词条时打开可聚焦非模态浮层（或展开至右侧检查器），调用 `POST /api/v2/explain` 展示 `Why` 因子条 + `Why Not` 缺失前置条件 + **纯导航型修复定位按钮**（跳往目标操作位，涉及扣钱或不可逆操作必须走正常操作确认）；完整支持键盘焦点流、`Esc` 关闭并归还焦点至触发元素、锚点消失自动清理。
- **克制微反馈（Kao CHI '24 `[674]` p.9）**：禁止炫目屏震、大面积霓虹闪烁与无关粒子，限定在 `<100ms` 按压回执、`300ms` 柔和数值明度变化与非模态落印提示。

---

## 4. MVP 裁剪边界与四阶段增量迁移合同

### 4.1 MVP 明确延迟/裁剪项（控制复杂度、防止拼盘）
- **首版延后**：2-band 地平线图（先用标准 24px 普通迷你折线 + 数值）、3 层自动悬停锁定 Tooltip（先做单层只读 Tooltip + 可聚焦解释面板）、3D 爆炸视图与跨层能源连线（先保当前甲板编辑 + 非截获幽灵轮廓 + 深核格直达）、全局跨页 `pinned` 对比（仅做蓝图与外交局部对比）、前端月度预测虚线块（待后端有权威预测字段再启用）。

### 4.2 四阶段垂直切片迁移与量化验收门禁

| 阶段 | 可独立交付的工程内容 | 硬退出验收门禁（每阶段均需浏览器 + Tauri 双端复核） |
|---|---|---|
| **Phase 0：基线与地基** | ① 登记现有双席位全量入口、命令与旧教学锚点映射表；② 落地 `entry_v2.css`（`@layer legacy` 包裹旧表并清零阻断级 `!important`）与 `.sc-v2-root` Token；③ 落地 `store.js`（版本化段消费）、`scheduler.js`、`commands.js`、后端 `hud_pulse` + `history_series` 独立脏段与 `POST /api/v2/explain`；④ 采录 128 星系 / `100×` / 双人联机 10 分钟性能与 WS 流量基线。 | • 连续 100 普通日跳中 `history_series` 传输次数 **= 0**；<br>• 10,000 次 WS patch 回放与顺序参考实现逐字段一致，回执遗漏 **= 0**，跨席隐私差分泄露 **= 0**；<br>• `find web/js -name '*.js' -print0 \| xargs -0 -n1 node --check` 零错误 + ESM 导入冒烟全绿；<br>• `cargo test --release --workspace` & `sc-cli mod-check` 100% 通过。 |
| **Phase 1：新指挥壳 + 领主端首个垂直切片** | ① 落地新顶栏（4 KPI + 28px 按需 P0 丝带 + 统一时钟）、6 域左导轨、右栏（P0/P1/P2 + 检查器 + 44px 收折轨）、34px 底栏与单一常驻 `WorldHost`；② 垂直打通领主核心决策链：**`直辖超限 P1 告警 → 星图定位 → 统一 planet/:id 五透镜治理 → 分封/委派总督 → 交互式因果解释`**；③ 未迁移域经 `legacy/lord_adapter.js` 隔离挂载（单一事件委托 + 对称 `dispose()` + 按域回退开关）。 | • 连续 100 次跨域切换地图实例重建次数 **= 0**；<br>• 同席位跨房切换（含同 ID 实体延迟回包测试）污染次数 **= 0**；<br>• P0/P1 告警定位不超过 2 次点击；常规在建工单红点数 **= 0**；<br>• `1280×720` 至 `2560×1440` 五档分辨率零横向溢出；<br>• 领主切片命令与 `sc-cli` 同房实时同步 100% 通过。 |
| **Phase 2：巨企端核心工业闭环 + 共享舰船工作室** | ① 垂直打通巨企闭环：**`工程研发(FoM) → ShipStudioShell(MultiDeck/Macro/Refit/Legacy 四引擎) → 合约路演/RFQ → 右侧滑出 JIT 核价抽屉(quote_hash 校验) → 船坞与 7 车间(含紧凑 corp_v2_scene) → 在役 SLA 维保`** + 底部非线性 `WorkContext` 路径条；② 同步交付领主财政/银行/证券/人口与军务单舰改装共享接入。 | • 预览乱序、报价过期（CLI 并发占坞/月结/Lua 热重载）、断线重连 `unknown` 态下错误提交与越权显示 **= 0**；<br>• 巨企相邻工业阶段跳转 `<= 1` 次导航且核价不丢设计院上下文；<br>• 连续编辑、排序与中文 IME 输入期非预期焦点丢失、草稿覆盖、滚动复位 **= 0**；<br>• 已迁移模块内联 `style="..."` 减少 `>= 70%`。 |
| **Phase 3：全域收口、教学迁移与旧债清零** | ① 迁移剩余域（领主朝廷/思潮/外交、巨企并购/财报、单兵战甲、野生势力/虫潮）；② 迁移双席位新手引导至 `data-tutorial-target`（支持自动展开/跳过/重播）；③ 隔离旧 V1 单人入口（如独立 `legacy_v1.html`），删除 `legacy` 适配器、旧重复弹窗与废弃旧 CSS 规则。 | • V2 静态内联 `style="..."` **= 0**，隐藏业务 `<dialog>` **= 0**，旧命令与教学入口覆盖率 **100%**；<br>• 目标基线设备交互反馈 `P95 < 100ms`、60Hz 单帧 UI 主线程 `P95 <= 8ms`（月结单独统计 P99，在 Phase 0 基线上实测校验）；<br>• 两套主题正文对比度 `>= 4.5:1`、控件/数据图形 `>= 3:1` 实测达标；<br>• 全量 `cargo test`、100y/400y 基准（若触及 Rust 投影性能）、`sc-cli mod-check` 与双人联机 E2E 回归全部绿灯。 |

---

## 5. 保留的少数派观察与实测待定项

1. **文献启发常数需在 Phase 0/1 实机微调**：4 枚顶栏 KPI、右栏 `300–336px` 占宽与 `24px` 折线图高度均属于文献启发假设而非绝对定律，Phase 0/1 需在真实中文界面字体（`PingFang SC / Noto Sans SC`）与 1280px 实机截屏中复核微调。
2. **后台标签 `rAF` 节流与跨引擎 WebView 差异**：Tauri 在 macOS（WKWebView）、Windows（WebView2）与 Linux（WebKitGTK）上的字体渲染与 SVG 重绘性能有差异，Phase 0 基线采样需保留原生 `morphHtml` vs 局部 `morphHtml` vs 键控叶节点更新三组实测对照，再定最终表格更新阈值。
3. **无未闭环高影响分歧**：双方在核心方向、MVP 裁剪、数据拆段、状态生命周期与四阶段门禁上已达成完全一致。
