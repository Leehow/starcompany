# Shared Context Pack: StarCompany 领主社会科学、活体主体思想生态、封建核心-边缘秩序与工业品扩展设计

> **Stage 0 Factual Context Pack** — 严格基于当前 StarCompany 源码与已验证工程基线编写，无外部文献或预设框架锚定。

---

## 1. Problem Statement & Target Scenario

### 1.1 双席位体验失衡（当前核心痛点）
StarCompany 是一款**双席位非对称星际大战略 × 硬核造船工业与宏观经济模拟引擎**（标准 7 文明 × 100 星系，慢节奏 `1x = 1s/day`，30 天/月，360 天/年）：
- **特许造船巨企 (`Seat::Corp`)** 已经拥有高密度、强因果、零桌游感的连续玩法闭环：深空探针观测未知过程化高能物理曲面 → `Q30 i128 LDLᵀ` 经验拟合 → 台架试车磨 Duane 可靠性 → 三维多甲板（1–4 层 `6/18/36/60` 格）质心/重力/供电/散热约束积木造船 → 路演议价与 `62%` 原型海试 → 7 大车间 × 3 级船台零囤货 JIT 锁料排产 → 专利交易与双层在役 SLA 维保。
- **太空领主 (`Seat::Lord`)** 虽然已具备扎实的底层宏观经济与政治实体骨架（8 行业独立企业注水出清、直辖距离衰减 × 世袭贵族 × 流官总督、贵族地产与企业股权、民生购买力与战争疲劳、四支柱地下同盟叛乱与 `1A` 议会共和宪政、21 兵种陆战/跳帮、百万人口太空移动舰城、虫潮与四大野生阵营），但在平时缺少一套与公司研发/造船**节奏对等、持续有高价值决策、且通过逻辑因果推动**的社会与政治经济玩法。领主调完税率和分封后容易进入漫长等待期。

### 1.2 用户明确提出的核心设计诉求（必须全部正面回应）
1. **彻底拒绝桌游式走格子与硬编码 Buff/Debuff 卡**：
   - 不允许做“攒社会点数 → 点科技树格子 → 装备写死的 `+15% 科研 / -10% 稳定` 思潮卡”。
   - 所有经济繁荣、科技突破、社会动荡、阶层抵制与传播受阻，必须从**底层人群、企业、贵族、商品供需与账本逻辑**自然推演出来。
2. **多层次、宽容量的“活体主体思想生态” + 民众自然演进与领主引导**：
   - 主体思想采用分层次结构（如信仰/世界观、文化/求知风尚、政治意识形态、治理政令等不同时间尺度层次）。
   - **每层插槽容量必须足够大/可充分扩展**，绝不锁死在 1–2 个窄槽，以支撑中后期文明向极端方向长期堆叠演进，并**为后续「机械/合成飞升、基因/血肉飞升、灵能/心智飞升等极端文明飞升路线」预留清晰的相变接口与数据结构**（注意：玩家可见文案必须 100% 留在 StarCompany 原创世界观内，严禁出现任何外部游戏名称）。
   - **绝大多数深层插槽属于民众在现实物质与社会处境中自然发展的产物**；领主不是全能上帝手摆所有卡片，而是**影响者、园丁与舵手**——通过改变物质土壤、资助催化、试点实验、打补丁/嫁接或政令抑制，把社会生态往自己期望的方向推动。
3. **对标公司研发的「帝国社会科学院」实证循环 + 人类玩家零心算抉择**：
   - 领主的社会研究院包含**调研（Survey）→ 理论假设（Hypothesis）→ 试点社会实验（Pilot Experiment）→ 推广/改良/嫁接（Rollout / Patch）**。
   - 同一个社会模块在**当前社会背景下**到底产生正向收益还是负向反噬、会被哪些阶层抵制、会不会因缺条件/缺物资根本传不出去，必须在前期研发假设与试点实验阶段以**清晰直观的正向/负向/受阻提示**直接呈现给人类玩家——**绝不逼玩家自己拿计算器算暗箱公式，让玩家聚焦在清晰透明的战略取舍与抉择上**。
4. **封建政权的核心-边缘阳谋（首都集权 × 贵族总督自愿合谋 × 外围原料/血汗星球）**：
   - 封建领主能通过政令与利益架构，把高利润核心/高等级产业集中在首都（零直辖距离衰减、攫取高额税利、限制贵族/总督独立工业与军工反叛能力），同时把外围星球塑造成廉价原料产地或血汗工厂；
   - **关键约束**：必须用**让所有相关权力者（贵族、总督）按自身利益算账后心甘情愿配合**的逻辑机制实现（贵族与总督比起自己星球的老百姓更在意自己家族/私产账户的收益），而不是靠硬编码强行加好感；同时这个体系也必须自然伴生真实的逻辑代价与弱点（不存在完美社会形态）。
5. **工业品与商品类别扩展（重点评估：要不要加入「武器/军械」与「机械/工业设备」，以及配合不同社会构建的民生/社会工业品）**：
   - 评估应该新增哪些工业品/社会品及其对应产业，使不同社会形态与未来飞升路线依托完全不同的真实产业链运作（没有完美社会，只有最适合当下地理与局势的形态）；
   - **特别重点讨论并给出明确结论**：要不要加入**武器（Weapons / Armaments）**和**机械（Machinery / Industrial Equipment）**？它们如何与现有 21 兵种陆战/跳帮、治安镇压/叛乱武装、企业 CapEx 扩产、少人富矿星自动化以及社会思想演化咬合？
6. **7 大文明按自然禀赋与领主偏好自然分化 + 高自洽 AI**：
   - 银河 7 国（`empire_0..empire_6`）应根据各自的星图地理拓扑、行星资源禀赋、地缘威胁与王朝偏好，通过同一套逻辑自然演化出截然不同的社会形态与产业链；
   - 每个 AI 国家必须能从自己的社会形态中演进出**最契合、逻辑自洽的模块组合、税政关税、产业分工与政治架构**（封建集权 vs 议会共和），不出现自相矛盾的愚蠢自爆。

---

## 2. Measured Baseline & Verified Codebase Facts

### 2.1 现有经济、商品与行业基线
- **商品目录（`data/v2/economy/macro_and_sectors.json`）**：当前共 **10 种商品**：
  - 4 种基础原料：`minerals`（基础矿物）、`energy`（能源电池）、`food`（战略粮食）、`rare_gas`（稀有星云气）。
  - 4 种军工/重工中间品：`alloys`（星舰合金）、`armor_plate`（舰用装甲板）、`composites`（复合材料）、`superconductors`（超导元件）。
  - 2 种民用消费品：`consumer_goods`（民用消费品）、`luxury_goods`（贵族奢侈品）。
- **行业与独立企业（`FirmSector` in `crates/sc-core/src/v2/types.rs`、`corporate_market.rs`、`planetary.rs`）**：
  - 当前每颗运营星球有 **8 个行业** 的独立 `DomesticFirm`（各有真实 SFC 账本账户 `AccountId::DomesticFirm(firm.id)`）：`Mining`、`EnergyGrid`、`AgriFood`、`RareGas`、`HeavyAlloy`（产 `alloys`+`armor_plate`）、`HiTech`（产 `composites`+`superconductors`）、`LightConsumer`（产 `consumer_goods`）、`LuxuryAtelier`（产 `luxury_goods`）。
  - 市场出清采用纯整数有限步注水空间竞争（`execute_domestic_fill_cached`），开局国内闭环，签 `TradePact` 后接入含跨跳运费与双边关税的星际行情。
  - **陆军装备与企业 CapEx 现状**：
    - `ground_warfare.rs` 中 21 兵种招募批次 BOM（`batch_bom`）目前直接消耗 `alloys / armor_plate / superconductors / rare_gas`，没有独立的陆战武器/军械工业品；
    - `macro_and_sectors.json` 中各行业扩产/维护 `capex_materials_per_100cr` 目前直接消耗 `minerals / alloys / composites / superconductors / armor_plate`，没有独立的机械/工业设备品。
  - **民生基线与骚乱状态机（`policy.rs`、`macro_and_sectors.json`）**：
    - `Households(PolityId)` 当前按 `food / energy / consumer_goods / minerals` 篮子消费（+ 奢华消费税基准），真实购买力下降（`purchasing_power_loss_bp`）与战损（`monthly_casualties`）驱动 `fatigue_bp`、`support_bp`、`youth_cohorts` 生育队列与 `Calm -> Warning -> Strike -> Sabotage -> Rebellion` 状态机。
  - **星球人口结构（`PlanetNode` & `PlanetPopPool`）**：
    - `1 POP = PERSONS_PER_POP = 100_000` 自然人，`LABOR_PERSONS_PER_UNIT = 10_000`，`MILITARY_PERSON_QUANTUM = 1_000`。
    - 当前人口池区分民事/训练/预备役/舰员/陆军，但民事人口尚未按识字率/技能分层（如普通依附劳工 vs 识字技工/工程师/市民）。

### 2.2 现有封建治理、贵族资产、议会叛乱与创新气候基线
- **封建/总督/直辖治理（`governance.rs`）**：
  - 直辖星球受首都跳数距离衰减 $E(d, u)$；远星可委任流官总督（`Governor`，有隐藏 `greed_bp`、`ability_bp`、任期、私产账户 `AccountId::GovernorEstate(CharId)`）或分封世袭贵族（`NobleHouse`，有独立账户 `AccountId::NobleHouse(HouseId)`、`due_bp` 上贡比例、`stance` 忠诚态、可建地方船厂 `RegionalShipyard` 或变产缴皇状出海成为远洋行商 `VoyagerDynasty`）。
- **现有贵族股权与资本市场基础（`patrimony.rs`、`dynasty.rs`、`exchange.rs`）**：
  - `patrimony.rs` 已实现封地贵族用留存现金购买**本封地星球** `DomesticFirm` 剩余股权并按月领取分红（但目前 `landed()` 严格限制为只能投本封地且仅限玩家政权）；
  - `dynasty.rs` 已实现跨星地契份额（`parcels`）与首都宫廷政治影响力（`influence_bp`，受距首都跳数衰减）；
  - `exchange.rs` 已实现未受封首都世家与造船巨企股权/包税权交易。
- **叛乱与 `1A` 议会共和（`rebellion_regime.rs`）**：
  - 贵族/总督怨恨达标可组建四支柱 `UndergroundPact` 发起裂土独立或篡位内战；也可触发 `PeacePetition` 与无缝转制 `ParliamentaryRepublic`（按星分配议席 + `IndustrialBloc` 产业党团 + 宣战/税改/军费/船厂法案党鞭表决）。
- **民间创新气候与公司研发耦合（`patent_ecosystem.rs`）**：
  - 已存在 `PolityPrivateInnovationClimate`（含 `effective_tax_bp`、`social_development_bp`、`basic_science_foundation_bp`、`private_capital_index_bp`、`private_rd_efficiency_bp`、`corp_forced_broad_rd`），直接连接国家税政/发展度与 10 家独立上游部件商（`ComponentVendor`）及母国特许巨企的研发效率与专精边界。

### 2.3 性能与多核运行基线（Apple M1 Max, `RAYON_NUM_THREADS=6`）
- 100 年（`36,000` 天）7 文明 × 7 巨企 + 虫潮 + 四大野生阵营全量压测：`164.96s`（普通日 `P50 = 1.990ms`、`P95 = 3.199ms`，月结 `P50 = 71.889ms`，`DailyLuaCalls == 0`，`sys / real < 0.20`）。
- 400 年（`144,000` 天）长程压测：`655.78s`，全程 `0 mCr` 资金漂移、`0` 人口漂移、无二次方膨胀。

---

## 3. Hard Requirements & Explicit Non-Goals

### 3.1 不可违背的工程铁律
1. **100% 纯整数确定性多核 Rust**：`crates/sc-core/src/v2/` 内 `0` 处 `f32/f64`、`0` 处 `HashMap/HashSet`、`0` 处非确定性随机源；统一用 `Milli(i64)` / `i128` / `bp` 与有序 `BTreeMap`/`BTreeSet`；Rayon 并行遵循“只读快照并行求值 → 排序 Key 主线程提交”，确保 `RAYON_NUM_THREADS=1` 与 `6` 比特级一致。
2. **100% SFC 闭环双账本守恒（I1–I4）与 `OriginCohort` 自然人守恒**：`seal()` 后严禁通过 `External` 凭空造币/毁币；首都辛迪加股权分红、学院调研/实验补贴、新工业品交易、劳保/典籍消耗等每一笔钱都必须有精确的转出账户与转入账户；人口分层/转化/迁徙必须与 `PlanetPopPool` 严格守恒。
3. **三层解耦 + 严格 `DailyLuaCalls == 0`**：
   - Layer 1 (`data/v2/**/*.json`)：全部参数、商品配方、思潮模块定义、传播/抵制/相变阈值（纯整数 JSON）；
   - Layer 2 (`scripts/v2/**/*.lua`)：全部社会涌现规则、实验推演公式、贵族自利 NPV 计算、AI 社会演化策略（高频日级查表启动一次性烘培入 Rust LUT，月结与命令/预览调用常驻 Lua VM）；
   - Layer 3 (`crates/sc-core/src/v2/`)：仅放状态容器、账本守恒、多核调度、图传播算子与协议；必须提供**热重载覆盖证明单测**（改 JSON/Lua 即改运行结果，不重编 Rust）。
4. **单一权威接口与零前端计算**：全部操作收口于 `SeatCommand`（`schema_catalog()` 穷举同步），全部显示投影由 `SeatView`（含 `diff_seat_views` 脏段登记）统一提供给 Web UI（`morphHtml` 无闪烁）与 `sc-cli`；预演/实验预测走只读 Rust 预览端点，前端零玩法数学。
5. **严格 `vtruth` 零作弊隔离**：AI 严禁读取隐藏真值、随机种子或未经调研/实验验证的未来隐藏状态；所有 AI 走同一套 `SeatCommand` 与实验反馈闭环。
6. **防数值/复利爆炸 & 性能红线**：严禁“读历史状态再乘系数写回”的无界复利；新增系统的日级开销须接近 `O(1)`（月结为主，日级仅推进实验倒计时与轻量状态），100 年压测总墙钟增幅可控（目标 `< +15%`）且无随年份二次方实体膨胀。
7. **纯原创世界观文案**：严禁任何外部游戏专有名词出现在玩家可见文本中。

### 3.2 Explicit Non-Goals（本期明确不做）
- 本期**不直接实装完整后期飞升事件链/终局超能力**（如全员变机器人立绘改造、星球改造灵能风暴技能等），但**必须把能自然长出并触发机械/基因/灵能等飞升路线的宽容量数据结构、思潮标签簇与相变触发钩子（`AscensionSignal` / `PhaseTransitionHook`）一次性设计预留干净**，避免未来返工重写。
- 本期不做独立玩家可操控的“第三席位（如独立教皇/封臣玩家）”，但贵族与总督行为算法须保持对称洁净。
- 本期不把普通日循环改成重度逐人模拟（Agent-based per-person），仍保持行星级聚合阶层/份额纯整数动力学。

---

## 4. Required Deliverables from Each Designer

请严格从第一性原理出发，覆盖以下 6 项交付物（重点把**商品扩展（含武器与机械的取舍与完整配方链路）、活体四层思想生态数学模型、社会科学院调研/假设/试点/嫁接机制、凡尔赛首都集权 SFC 账本闭环、人类零心算 UX 预览与 7 国自洽演化 AI** 落到可编码实现的精度）：
1. **核心论点与边界裁剪**（含对“是否加入武器与机械”的明确裁决与逻辑论证 + 明确拒绝做什么以控制复杂度与防市场碎片化）
2. **整体架构与模块契约**（ASCII/Mermaid 结构图、三层 JSON/Lua/Rust 边界、精确 `SeatCommand` / `SeatView` / Preview 接口与月结插入时序）
3. **核心算法、数据结构与正确性不变量**（商品矩阵与市场出清联动、人口技能/识字分层守恒、四层活体思潮图谱与渗透率/抵制/嫁接动力学、社会实验沙盒算法、凡尔赛辛迪加优先股 SFC 账本流、7 国 AI 演化方程、飞升相变接口）
4. **关键风险、边界陷阱与逃生舱**（至少 5 个具体失效场景及精确缓解/回退方案：如经济死锁、AI 精神分裂、百年性能劣化、数值复利爆炸、人类玩家信息过载）
5. **待进一步核验的开放问题**（3–5 个最值得在下一阶段重点验证或压测校准的关键边界）
6. **MVP 优先的分阶段落地路线与可量化验收指标**（Phase 0/1/2/3 及硬指标门槛）
